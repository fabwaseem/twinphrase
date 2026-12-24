// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! SRT and WebVTT. A subtitle is one entry; its line breaks are part of the text and its
//! number and times are never touched.
use super::placeholders;
use super::{Codes, Extract, Get, Merged, Options, Unit, fixes_warning};
use crate::encoding::{Decoded, decode};
use crate::error::{Error, Result};
use crate::inline::{Inline, Kind, Seg, has_letters};
use crate::xml::{R, Splice, escape};
use regex::Regex;
use std::sync::LazyLock;

#[allow(clippy::unwrap_used)]
static TIME: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\s*((?:\d+:)?\d{1,2}:\d{2}[,.]\d{1,3})\s*-->\s*((?:\d+:)?\d{1,2}:\d{2}[,.]\d{1,3})").unwrap());
#[allow(clippy::unwrap_used)]
static POSITION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\\[^{}]*\}").unwrap());

struct Cue {
    at: R,
    time: String,
    unit: Unit,
    codes: Codes,
}

fn seconds(t: &str) -> f64 {
    t.replace(',', ".").split(':').fold(0.0, |s, p| s * 60.0 + p.parse::<f64>().unwrap_or(0.0))
}

fn read(bytes: &[u8]) -> Result<(Decoded, Vec<Cue>)> {
    let d = decode(bytes, |_| None);
    let mut lines: Vec<R> = vec![];
    let mut at = 0;
    for l in d.text.split_inclusive('\n') {
        lines.push(at..at + l.trim_end_matches(['\r', '\n']).len());
        at += l.len();
    }
    let mut cues = vec![];
    let mut i = 0;
    while i < lines.len() {
        let Some(m) = TIME.captures(&d.text[lines[i].clone()]) else {
            i += 1;
            continue;
        };
        let (from, to) = (m[1].to_string(), m[2].to_string());
        let first = i + 1;
        let mut last = first;
        while last < lines.len() && !d.text[lines[last].clone()].trim().is_empty() {
            last += 1;
        }
        i = last;
        if first >= last {
            continue;
        }
        let r = lines[first].start..lines[last - 1].end;
        let words = d.text[r.clone()].replace("\r\n", "\n");
        let (seg, codes) = tags(&words);
        let mut u = Unit { split: false, tags: codes.tags.clone(), ..Unit::new(format!("{from} to {to}"), seg) }.hoisted();
        let time = seconds(&to) - seconds(&from);
        if time > 0.0 {
            u.note = format!("Shown for {time:.1} s");
            // Seventeen characters a second is the usual limit for comfortable reading.
            u.max_len = Some((time * 17.0).ceil().max(8.0) as u32);
        }
        if has_letters(&u.body) {
            cues.push(Cue { at: r, time: from, unit: u, codes });
        }
    }
    if cues.is_empty() && !d.text.trim().is_empty() && !d.text.starts_with("WEBVTT") && !d.text.contains("-->") {
        return Err(Error::damaged("subtitle", "No times were found"));
    }
    Ok((d, cues))
}

/// `<i>` pairs come from the shared reader; `{\an8}` positions are added to it.
fn tags(s: &str) -> (Seg, Codes) {
    let (seg, mut codes) = placeholders::read(s);
    let mut out = vec![];
    for i in seg {
        let Inline::Text(t) = i else {
            out.push(i);
            continue;
        };
        let mut at = 0;
        for m in POSITION.find_iter(&t) {
            out.push(Inline::Text(t[at..m.start()].into()));
            let n = codes.add("position", m.as_str());
            codes.raw.insert((n, Kind::Single), m.as_str().into());
            out.push(Inline::Tag(n, Kind::Single));
            at = m.end();
        }
        out.push(Inline::Text(t[at..].into()));
    }
    (out, codes)
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let (_, cues) = read(bytes)?;
    let mut html = String::from("<div class=\"cues\">");
    for (i, c) in cues.iter().enumerate() {
        html.push_str(&format!("<section><small>{}</small><p><tp-u data-u=\"{i}\"></tp-u></p></section>", escape(&c.time)));
    }
    Ok(Extract { units: cues.into_iter().map(|c| c.unit).collect(), preview: html + "</div>", ..Extract::default() })
}

pub fn merge(bytes: &[u8], _: &Options, get: &Get) -> Result<Merged> {
    let (d, cues) = read(bytes)?;
    let mut fixes = 0;
    let done: Vec<Option<String>> = cues
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let t = get(i)?;
            let ending = if d.text[c.at.start..].split('\n').next().is_some_and(|l| l.ends_with('\r')) || d.text.contains("\r\n") { "\r\n" } else { "\n" };
            let words = c.codes.write(&c.unit.complete(&t.body, &mut fixes), |t| t.into());
            // An empty line would end the subtitle early.
            Some(words.split('\n').map(str::trim_end).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(ending))
        })
        .collect();
    let s = Splice { text: &d.text, parts: cues.iter().map(|c| c.at.clone()).collect() };
    let out = s.run(&|i, _| done[i].clone());
    let (bytes, moved) = d.encode(&out, None);
    let mut warnings: Vec<String> = fixes_warning(fixes).into_iter().collect();
    if moved {
        warnings.push(super::moved_to_utf8(d.encoding.name()));
    }
    Ok(Merged { bytes, warnings })
}
