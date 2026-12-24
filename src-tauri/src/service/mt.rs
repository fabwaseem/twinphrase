// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Machine translation with the user's own key. Off until the user turns it on, and then
//! only for projects where they allowed it.
use super::segments::{self, DRAFT, Edit, Outcome, Segment};
use super::{App, Job};
use crate::error::{AppError, ErrorKind, Result};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use twinphrase_engine::inline::{self, Inline, Kind, Seg, tags};
use twinphrase_engine::segment::primary;
use twinphrase_engine::formats::html::unescape_text as unescape;
use twinphrase_engine::xml::escape;

pub const PROVIDERS: [&str; 4] = ["deepl", "google", "microsoft", "libretranslate"];

#[derive(Debug, Serialize)]
pub struct Status {
    /// Which services have a saved key.
    pub keys: Vec<&'static str>,
}
pub fn status(app: &App) -> Result<Status> {
    let mut keys = vec![];
    for p in PROVIDERS {
        if app.vault.get(&format!("mt {p}"))?.is_some() {
            keys.push(p);
        }
    }
    Ok(Status { keys })
}
pub fn set_key(app: &App, provider: &str, key: &str) -> Result<()> {
    if !PROVIDERS.contains(&provider) {
        return Err(AppError::input("That service is not known."));
    }
    app.vault.set(&format!("mt {provider}"), key.trim())
}

/// Tags travel as `span` elements, which every service keeps in place.
fn write(seg: &Seg) -> String {
    let all = tags(seg);
    // Only pairs that open and close inside each other can be elements.
    let mut paired = std::collections::HashSet::new();
    let mut stack = vec![];
    for (n, k) in &all {
        match k {
            Kind::Open => stack.push(*n),
            Kind::Close if stack.last() == Some(n) => {
                stack.pop();
                paired.insert(*n);
            }
            _ => {}
        }
    }
    seg.iter().map(|i| match i {
        Inline::Text(t) => escape(t),
        Inline::Tag(n, Kind::Open) if paired.contains(n) => format!("<span id=\"g{n}\">"),
        Inline::Tag(n, Kind::Close) if paired.contains(n) => "</span>".into(),
        Inline::Tag(n, k) => format!("<span id=\"{}{n}\"></span>", match k { Kind::Open => 'o', Kind::Close => 'c', Kind::Single => 's' }),
    }).collect()
}
fn read(mut s: &str, source: &Seg) -> Seg {
    let mut out = vec![];
    let mut stack = vec![];
    while let Some(a) = s.find('<') {
        out.push(Inline::Text(unescape(&s[..a])));
        let Some(b) = s[a..].find('>') else { s = ""; break };
        let tag = &s[a + 1..a + b];
        if tag.starts_with('/') {
            if let Some(Some(n)) = stack.pop() {
                out.push(Inline::Tag(n, Kind::Close));
            }
        } else {
            let id = tag.split_once("id=").map(|x| x.1.trim_start_matches(['"', '\'']).chars().take_while(char::is_ascii_alphanumeric).collect::<String>()).unwrap_or_default();
            let n: Option<u32> = id.get(1..).and_then(|n| n.parse().ok());
            let kind = match id.chars().next() { Some('g' | 'o') => Kind::Open, Some('c') => Kind::Close, _ => Kind::Single };
            if let Some(n) = n {
                out.push(Inline::Tag(n, kind));
            }
            if !tag.ends_with('/') {
                stack.push(n.filter(|_| id.starts_with('g')));
            }
        }
        s = &s[a + b + 1..];
    }
    out.push(Inline::Text(unescape(s)));
    inline::fit(&inline::trim(inline::tidy(out)).1, source, &|_| false).0
}

struct Service {
    provider: String,
    key: String,
    base: String,
    region: String,
}

/// Debug builds can point the services at a stand-in on this PC, so tests never need a key.
fn stand_in() -> Option<String> {
    if !cfg!(debug_assertions) {
        return None;
    }
    std::env::var("TWINPHRASE_MT_BASE").ok().filter(|u| u.starts_with("http://127.0.0.1:"))
}

fn service(app: &App) -> Result<Service> {
    let s = app.settings()?;
    if !s.mt_on {
        return Err(AppError::input("Machine translation is turned off.").hint("Turn it on in Settings, under Machine translation."));
    }
    let provider = s.mt_provider;
    let key = app.vault.get(&format!("mt {provider}"))?.map(|k| k.to_string()).unwrap_or_default();
    if key.is_empty() && provider != "libretranslate" {
        return Err(AppError::input("There is no key for this machine translation service.").hint("Add your own key in Settings, under Machine translation."));
    }
    let base = match (stand_in(), provider.as_str()) {
        (Some(b), _) => b,
        (_, "deepl") if key.ends_with(":fx") => "https://api-free.deepl.com".into(),
        (_, "deepl") => "https://api.deepl.com".into(),
        (_, "google") => "https://translation.googleapis.com".into(),
        (_, "microsoft") => "https://api.cognitive.microsofttranslator.com".into(),
        _ => {
            let u = s.mt_url.trim().trim_end_matches('/').to_string();
            let host = reqwest::Url::parse(&u).ok().and_then(|u| Some((u.scheme().to_string(), u.host_str()?.to_string())));
            match host {
                Some((sch, _)) if sch == "https" => u,
                Some((sch, h)) if sch == "http" && (h == "localhost" || h == "127.0.0.1" || h == "[::1]") => u,
                _ => return Err(AppError::input("The address of the LibreTranslate server is not usable.").hint("Give an address that starts with https://. Plain http:// works only for a server on this PC.")),
            }
        }
    };
    Ok(Service { provider, key, base, region: s.mt_region })
}

fn code(provider: &str, lang: &str, source: bool) -> String {
    let p = primary(lang).to_lowercase();
    let up = lang.to_uppercase();
    match provider {
        // DeepL knows variants only for the target.
        "deepl" if source => p.to_uppercase(),
        "deepl" => match (p.as_str(), up.as_str()) {
            ("en", "EN-US") => "EN-US".into(),
            ("en", _) => "EN-GB".into(),
            ("pt", "PT-BR") => "PT-BR".into(),
            ("pt", _) => "PT-PT".into(),
            ("zh", "ZH-TW" | "ZH-HK" | "ZH-HANT") => "ZH-HANT".into(),
            ("zh", _) => "ZH-HANS".into(),
            _ => p.to_uppercase(),
        },
        "google" if p == "zh" => if matches!(up.as_str(), "ZH-TW" | "ZH-HK" | "ZH-HANT") { "zh-TW".into() } else { "zh-CN".into() },
        "microsoft" | "libretranslate" if p == "zh" => if matches!(up.as_str(), "ZH-TW" | "ZH-HK" | "ZH-HANT") { "zh-Hant".into() } else { "zh-Hans".into() },
        "microsoft" if up == "PT-PT" => "pt-pt".into(),
        "microsoft" if up == "FR-CA" => "fr-ca".into(),
        _ => p,
    }
}

impl Service {
    async fn call(&self, http: &reqwest::Client, src: &str, tgt: &str, texts: &[String]) -> Result<Vec<String>> {
        let (from, to) = (code(&self.provider, src, true), code(&self.provider, tgt, false));
        let b = &self.base;
        let req = match self.provider.as_str() {
            "deepl" => http.post(format!("{b}/v2/translate")).header("Authorization", format!("DeepL-Auth-Key {}", self.key)).json(&json!({"text": texts, "source_lang": from, "target_lang": to, "tag_handling": "xml"})),
            "google" => http.post(format!("{b}/language/translate/v2")).header("X-goog-api-key", &self.key).json(&json!({"q": texts, "source": from, "target": to, "format": "html"})),
            "microsoft" => {
                let r = http.post(format!("{b}/translate?api-version=3.0&from={from}&to={to}&textType=html")).header("Ocp-Apim-Subscription-Key", &self.key);
                let r = if self.region.trim().is_empty() { r } else { r.header("Ocp-Apim-Subscription-Region", self.region.trim()) };
                r.json(&texts.iter().map(|t| json!({"Text": t})).collect::<Vec<_>>())
            }
            _ => http.post(format!("{b}/translate")).json(&json!({"q": texts, "source": from, "target": to, "format": "html", "api_key": self.key})),
        };
        let res = req.send().await.map_err(|e| AppError::new(ErrorKind::Network, "The machine translation service could not be reached.").hint("Check your internet connection. The rest of Twinphrase works without it.").detail(e.without_url()))?;
        let status = res.status().as_u16();
        let body = res.text().await.unwrap_or_default();
        if status >= 300 {
            let (m, h) = match status {
                401 | 403 => ("The machine translation service refused your key.", "Check the key in Settings, and that it belongs to the service you chose."),
                429 => ("The machine translation service asks for a pause.", "Wait a minute, then try again."),
                456 => ("Your plan with the machine translation service is used up.", "Wait for the next billing period, or raise the limit with the service."),
                400 | 404 => ("The machine translation service did not accept this request.", "It may not offer this language pair. Try another service."),
                _ => ("The machine translation service has a problem.", "Try again in a few minutes."),
            };
            return Err(AppError::new(ErrorKind::Network, m).hint(h).detail(format!("HTTP {status}: {}", body.chars().take(300).collect::<String>())));
        }
        let odd = || AppError::new(ErrorKind::Network, "The machine translation service sent an answer that could not be read.").hint("Try again. If it keeps happening, choose another service.");
        let v: Value = serde_json::from_str(&body).map_err(|e| odd().detail(e))?;
        let list = |v: &Value, key: &str| v.as_array().map(|a| a.iter().filter_map(|x| x[key].as_str().map(str::to_string)).collect::<Vec<_>>());
        let out = match self.provider.as_str() {
            "deepl" => list(&v["translations"], "text"),
            "google" => list(&v["data"]["translations"], "translatedText"),
            "microsoft" => v.as_array().map(|a| a.iter().filter_map(|x| x["translations"][0]["text"].as_str().map(str::to_string)).collect()),
            _ => v["translatedText"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()),
        };
        out.filter(|o| o.len() == texts.len()).ok_or_else(odd)
    }
}

fn allowed(app: &App, project: i64) -> Result<(String, String)> {
    let p = super::projects::get(app, project)?;
    if !p.mt {
        return Err(AppError::input("Machine translation is not allowed in this project.").hint("Check your agreement with the client, then allow it in the project's settings."));
    }
    Ok((p.src, p.tgt))
}

/// Sends one fixed sentence to see whether the key works. No text of the user leaves the PC.
pub async fn test(app: &App) -> Result<String> {
    let out = service(app)?.call(&app.http, "en-GB", "fr-FR", &["This key works.".into()]).await?;
    Ok(unescape(&out[0]))
}

/// A suggestion for one segment.
pub async fn suggest(app: &App, segment: i64) -> Result<Seg> {
    let (s, project) = {
        let c = app.read();
        let s = segments::get(&c, segment)?;
        let p = segments::project_of(&c, s.file)?;
        (s, p)
    };
    let (src, tgt) = allowed(app, project)?;
    let out = service(app)?.call(&app.http, &src, &tgt, &[write(&s.source)]).await?;
    Ok(read(&out[0], &s.source))
}

/// Fills segments that the memories left empty. What arrived before a failure is kept.
pub async fn fill(app: &App, project: i64, file: Option<i64>, left: Vec<Segment>, job: &Job) -> Result<(Outcome, usize)> {
    let (src, tgt) = allowed(app, project)?;
    let sv = service(app)?;
    let mut unique: Vec<&Segment> = vec![];
    let mut seen: HashMap<String, usize> = HashMap::new();
    let keys: Vec<usize> = left.iter().map(|s| *seen.entry(write(&s.source)).or_insert_with(|| { unique.push(s); unique.len() - 1 })).collect();
    let mut got: Vec<Option<String>> = vec![None; unique.len()];
    let mut failed = None;
    let mut at = 0;
    while at < unique.len() {
        let mut end = at;
        let mut size = 0;
        while end < unique.len() && end - at < 40 && (end == at || size < 8000) {
            size += write(&unique[end].source).len();
            end += 1;
        }
        let texts: Vec<String> = unique[at..end].iter().map(|s| write(&s.source)).collect();
        let step = match job.step(at, unique.len()) {
            Ok(()) => sv.call(&app.http, &src, &tgt, &texts).await,
            Err(e) => Err(e),
        };
        match step {
            Ok(t) => t.into_iter().enumerate().for_each(|(i, t)| got[at + i] = Some(t)),
            Err(e) => {
                failed = Some(e);
                break;
            }
        }
        at = end;
    }
    let mut e = Edit::new("Machine translation");
    for (s, k) in left.iter().zip(keys) {
        if let Some(t) = &got[k] {
            let target = read(t, &s.source);
            if !target.is_empty() {
                e.swap(s.clone(), Segment { target, status: DRAFT, origin: "mt".into(), score: 0, ..s.clone() });
            }
        }
    }
    let n = e.len();
    let mut out = e.save(app, project, file, vec![])?;
    out.changed.clear();
    match failed {
        Some(f) if n == 0 => Err(f),
        Some(f) => Err(AppError { message: format!("{} {n} segments were filled before that.", f.message), ..f }),
        None => Ok((out, n)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_travel_and_return() {
        for t in [r#"["Press ",[1,"o"],"A < B",[2,"s"],[1,"c"]," & go"]"#, r#"[[1,"c"],"x",[2,"o"]]"#, r#"[[1,"o"],"a",[2,"o"],"b",[1,"c"],"c",[2,"c"]]"#] {
            let seg: Seg = serde_json::from_str(t).unwrap();
            assert_eq!(read(&write(&seg), &seg), seg, "{t}");
        }
        // Services move, drop and invent tags.
        let seg: Seg = serde_json::from_str(r#"["Press ",[1,"o"],"Go",[1,"c"]]"#).unwrap();
        let back = read("<b>Los</b> <span id='g1'>dr&uuml;cken</span>", &seg);
        assert_eq!(serde_json::to_string(&back).unwrap(), r#"["Los ",[1,"o"],"drücken",[1,"c"]]"#);
        assert_eq!(tags(&read("Los", &seg)).len(), 2);
        assert_eq!((code("deepl", "pt", false), code("deepl", "en-GB", true), code("google", "zh-Hant", false)), ("PT-PT".into(), "EN".into(), "zh-TW".into()));
    }
}
