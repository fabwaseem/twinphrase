// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! HTML and XHTML pages, read without ever rebuilding them.
use super::{Codes, Extract, Get, Merged, Options, Unit, fixes_warning};
use crate::encoding::{Decoded, decode, named, numeric_reference};
use crate::error::Result;
use crate::inline::{Inline, Kind, Seg, has_letters, tidy};
use crate::xml::{R, Splice};
use std::collections::HashMap;

#[derive(Debug, Clone)]
enum Tok {
    Text(R),
    /// `raw` text elements, such as scripts, are one token from start to end.
    Open { at: R, name: String, empty: bool },
    Close { at: R, name: String },
    Other(R),
}

const RAW: &[&str] = &["script", "style", "svg", "math", "iframe", "object", "noembed", "xmp"];
const VOID: &[&str] = &["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
/// Everything else breaks the text into paragraphs.
const INLINE: &[&str] = &["a", "abbr", "acronym", "b", "bdi", "bdo", "big", "br", "cite", "code", "data", "del", "dfn", "em", "font", "i", "img", "ins", "kbd", "label", "mark", "nobr", "output", "q", "rp", "rt", "ruby", "s", "samp", "small", "span", "strike", "strong", "sub", "sup", "time", "tt", "u", "var", "wbr", "blink", "applet", "map", "area", "input", "button", "picture", "audio", "video", "canvas", "script", "svg", "math", "iframe", "object", "embed"];

/// Finds the end of a tag, stepping over quoted values.
fn tag_end(b: &[u8], mut i: usize) -> Option<usize> {
    let mut quote = None;
    let mut after_equals = false;
    while let Some(&c) = b.get(i) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if (c == b'"' || c == b'\'') && after_equals => quote = Some(c),
            None if c == b'>' => return Some(i + 1),
            None => {}
        }
        if !c.is_ascii_whitespace() {
            after_equals = c == b'=';
        }
        i += 1;
    }
    None
}

fn find_close(s: &str, from: usize, name: &str) -> usize {
    let b = s.as_bytes();
    let mut i = from;
    while let Some(p) = s[i..].find("</") {
        let at = i + p + 2;
        if b.get(at..at + name.len()).is_some_and(|n| n.eq_ignore_ascii_case(name.as_bytes())) && b.get(at + name.len()).is_none_or(|c| !c.is_ascii_alphanumeric()) {
            return tag_end(b, at).unwrap_or(s.len());
        }
        i = at;
    }
    s.len()
}

fn tokens(s: &str) -> Vec<Tok> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = 0;
    let mut text = 0;
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        let rest = &s[i..];
        let next = b.get(i + 1).copied().unwrap_or(b' ');
        let end = if rest.starts_with("<!--") {
            rest.find("-->").map_or(s.len(), |e| i + e + 3)
        } else if rest.starts_with("<![CDATA[") {
            rest.find("]]>").map_or(s.len(), |e| i + e + 3)
        } else if next == b'?' {
            rest.find("?>").map(|e| i + e + 2).or_else(|| rest.find('>').map(|e| i + e + 1)).unwrap_or(s.len())
        } else if next == b'%' {
            rest.find("%>").map_or(s.len(), |e| i + e + 2)
        } else if next == b'!' {
            rest.find('>').map_or(s.len(), |e| i + e + 1)
        } else if next.is_ascii_alphabetic() || (next == b'/' && b.get(i + 2).is_some_and(u8::is_ascii_alphabetic)) {
            match tag_end(b, i + 1) {
                Some(e) => e,
                None => break,
            }
        } else {
            i += 1;
            continue;
        };
        if text < i {
            out.push(Tok::Text(text..i));
        }
        let closing = next == b'/';
        if next.is_ascii_alphabetic() || closing {
            let from = i + 1 + usize::from(closing);
            let name: String = s[from..].chars().take_while(|c| !c.is_whitespace() && *c != '>' && *c != '/').collect::<String>().to_ascii_lowercase();
            if closing {
                out.push(Tok::Close { at: i..end, name });
            } else {
                let self_closed = b[end - 2] == b'/';
                if RAW.contains(&name.as_str()) && !self_closed {
                    let e = find_close(s, end, &name);
                    out.push(Tok::Open { at: i..e, name, empty: true });
                    i = e;
                    text = e;
                    continue;
                }
                let empty = self_closed || VOID.contains(&name.as_str());
                out.push(Tok::Open { at: i..end, name, empty });
            }
        } else {
            out.push(Tok::Other(i..end));
        }
        i = end;
        text = end;
    }
    if text < b.len() {
        out.push(Tok::Text(text..b.len()));
    }
    out
}

/// Name, value range and whether the value has quotes.
fn attributes(s: &str, tag: &R) -> Vec<(String, R, bool)> {
    let b = s.as_bytes();
    let mut out = vec![];
    let mut i = tag.start + 1;
    while i < tag.end && !b[i].is_ascii_whitespace() && b[i] != b'>' {
        i += 1;
    }
    while i < tag.end {
        while i < tag.end && (b[i].is_ascii_whitespace() || b[i] == b'/') {
            i += 1;
        }
        let n = i;
        while i < tag.end && !b[i].is_ascii_whitespace() && !b"=>/".contains(&b[i]) {
            i += 1;
        }
        if n == i {
            break;
        }
        let name = s[n..i].to_ascii_lowercase();
        while i < tag.end && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= tag.end || b[i] != b'=' {
            out.push((name, i..i, true));
            continue;
        }
        i += 1;
        while i < tag.end && b[i].is_ascii_whitespace() {
            i += 1;
        }
        if i < tag.end && (b[i] == b'"' || b[i] == b'\'') {
            let q = b[i];
            let v = i + 1;
            i = v;
            while i < tag.end && b[i] != q {
                i += 1;
            }
            out.push((name, v..i, true));
            i += 1;
        } else {
            let v = i;
            while i < tag.end && !b[i].is_ascii_whitespace() && b[i] != b'>' {
                i += 1;
            }
            out.push((name, v..i, false));
        }
    }
    out
}

enum Slot {
    Text { raw: HashMap<(u32, Kind), R> },
    Attribute { quoted: bool },
}
struct Entry {
    at: R,
    unit: Unit,
    slot: Slot,
}

struct Reader<'a> {
    s: &'a str,
    out: Vec<Entry>,
    run: Vec<Tok>,
    exact: usize,
}

fn css(name: &str) -> &'static str {
    match name {
        "b" | "strong" => "font-weight:bold;",
        "i" | "em" | "cite" | "dfn" | "var" => "font-style:italic;",
        "u" | "ins" | "a" => "text-decoration:underline;",
        "s" | "strike" | "del" => "text-decoration:line-through;",
        "sup" => "vertical-align:super;font-size:smaller;",
        "sub" => "vertical-align:sub;font-size:smaller;",
        "code" | "kbd" | "samp" | "tt" => "font-family:monospace;",
        "small" => "font-size:smaller;",
        "mark" => "background:#fe8;",
        _ => "",
    }
}

fn range_of(t: &Tok) -> R {
    match t {
        Tok::Text(r) | Tok::Other(r) => r.clone(),
        Tok::Open { at, .. } | Tok::Close { at, .. } => at.clone(),
    }
}

impl Reader<'_> {
    fn flush(&mut self) {
        let run = std::mem::take(&mut self.run);
        let blank = |t: &Tok| matches!(t, Tok::Text(r) if self.s[r.clone()].trim().is_empty());
        let (Some(a), Some(b)) = (run.iter().position(|t| !blank(t)), run.iter().rposition(|t| !blank(t))) else { return };
        let run = &run[a..=b];
        if !run.iter().any(|t| matches!(t, Tok::Text(r) if htmlize::unescape(&self.s[r.clone()]).chars().any(char::is_alphanumeric))) {
            return;
        }
        let exact = self.exact > 0;
        let mut start = range_of(&run[0]).start;
        let mut end = range_of(&run[run.len() - 1]).end;
        if let Tok::Text(r) = &run[0] {
            start = r.end - self.s[r.clone()].trim_start().len();
        }
        if let Tok::Text(r) = &run[run.len() - 1] {
            end = r.start + self.s[r.clone()].trim_end().len();
        }
        let mut codes = Codes::new();
        let mut raw = HashMap::new();
        let mut seg: Seg = vec![];
        let mut open: Vec<(String, u32, usize)> = vec![];
        for t in run {
            let r = range_of(t);
            match t {
                Tok::Text(r) => {
                    let r = r.start.max(start)..r.end.min(end);
                    let words = htmlize::unescape(&self.s[r]).into_owned();
                    seg.push(Inline::Text(if exact { words.replace("\r\n", "\n") } else { squeeze(&words) }));
                }
                Tok::Open { name, empty: false, .. } => {
                    let n = codes.add(name, &super::shorten(&self.s[r.clone()], 200));
                    if let Some(t) = codes.tags.last_mut() {
                        t.css = css(name).into();
                    }
                    open.push((name.clone(), n, seg.len()));
                    raw.insert((n, Kind::Open), r);
                    seg.push(Inline::Tag(n, Kind::Open));
                }
                Tok::Close { name, .. } if open.iter().any(|o| o.0 == *name) => {
                    // Tags left open inside this one were never closed. They stand alone.
                    while let Some((other, n, at)) = open.pop() {
                        if other == *name {
                            raw.insert((n, Kind::Close), r);
                            seg.push(Inline::Tag(n, Kind::Close));
                            break;
                        }
                        alone(&mut raw, &mut seg, n, at);
                    }
                }
                Tok::Open { name, .. } | Tok::Close { name, .. } => {
                    let n = codes.add(if name == "br" { "line break" } else { name }, &super::shorten(&self.s[r.clone()], 200));
                    raw.insert((n, Kind::Single), r);
                    seg.push(Inline::Tag(n, Kind::Single));
                }
                Tok::Other(_) => {
                    let n = codes.add("comment", &super::shorten(&self.s[r.clone()], 200));
                    raw.insert((n, Kind::Single), r);
                    seg.push(Inline::Tag(n, Kind::Single));
                }
            }
        }
        for (_, n, at) in open {
            alone(&mut raw, &mut seg, n, at);
        }
        let unit = Unit { tags: codes.tags.clone(), ..Unit::new("", seg) }.hoisted();
        self.out.push(Entry { at: start..end, unit, slot: Slot::Text { raw } });
    }

    fn attribute(&mut self, tag: &R, name: &str) {
        let all = attributes(self.s, tag);
        let value = |n: &str| all.iter().find(|a| a.0 == n).map(|a| self.s[a.1.clone()].to_ascii_lowercase()).unwrap_or_default();
        let mut add = |i: usize, key: String| {
            let (_, r, quoted) = &all[i];
            let words = htmlize::unescape_attribute(&self.s[r.clone()]).into_owned();
            let unit = Unit { split: false, ..Unit::new(key, crate::inline::text(words)) };
            if has_letters(&unit.body) {
                self.out.push(Entry { at: r.clone(), unit, slot: Slot::Attribute { quoted: *quoted } });
            }
        };
        for (i, (n, ..)) in all.iter().enumerate() {
            let wanted = match n.as_str() {
                "alt" | "title" | "placeholder" | "aria-label" | "aria-description" | "aria-roledescription" | "aria-valuetext" => true,
                "label" => matches!(name, "option" | "optgroup" | "track"),
                "summary" => name == "table",
                "value" => name == "input" && matches!(value("type").as_str(), "submit" | "button" | "reset"),
                "content" => name == "meta" && (matches!(value("name").as_str(), "description" | "keywords" | "title" | "twitter:title" | "twitter:description" | "twitter:image:alt") || matches!(value("property").as_str(), "og:title" | "og:description" | "og:image:alt")),
                _ => false,
            };
            if wanted {
                add(i, format!("{name} {n}"));
            }
        }
    }
}

fn alone(raw: &mut HashMap<(u32, Kind), R>, seg: &mut Seg, n: u32, at: usize) {
    if let Some(r) = raw.remove(&(n, Kind::Open)) {
        raw.insert((n, Kind::Single), r);
    }
    seg[at] = Inline::Tag(n, Kind::Single);
}

/// Runs of ordinary white space show as one space in a page.
fn squeeze(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut space = false;
    for c in s.chars() {
        if matches!(c, ' ' | '\n' | '\r' | '\t' | '\u{c}') {
            space = true;
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
    }
    if space {
        out.push(' ');
    }
    out
}

fn read(s: &str) -> (Vec<Tok>, Vec<Entry>) {
    let toks = tokens(s);
    let mut r = Reader { s, out: vec![], run: vec![], exact: 0 };
    // Elements marked as not to be translated, and how deep we are in them.
    let mut skip: Option<(String, usize)> = None;
    for t in &toks {
        if let Some((name, depth)) = &mut skip {
            match t {
                Tok::Open { name: n, empty: false, .. } if n == name => *depth += 1,
                Tok::Close { name: n, .. } if n == name => *depth -= 1,
                _ => {}
            }
            let ended = *depth == 0;
            r.run.push(Tok::Other(range_of(t)));
            if ended {
                skip = None;
            }
            continue;
        }
        if let Tok::Open { at, name, empty } = t {
            let all = attributes(s, at);
            let has = |n: &str, v: &str| all.iter().any(|a| a.0 == n && s[a.1.clone()].split_ascii_whitespace().any(|x| x.eq_ignore_ascii_case(v)));
            if !empty && (has("translate", "no") || has("class", "notranslate")) && name != "html" && name != "body" {
                if !INLINE.contains(&name.as_str()) {
                    r.flush();
                }
                r.run.push(Tok::Other(at.clone()));
                skip = Some((name.clone(), 1));
                continue;
            }
            if !RAW.contains(&name.as_str()) {
                r.attribute(at, name);
            }
        }
        match t {
            Tok::Open { name, empty, .. } if !INLINE.contains(&name.as_str()) => {
                r.flush();
                if !empty && (name == "pre" || name == "textarea") {
                    r.exact += 1;
                }
            }
            Tok::Close { name, .. } if !INLINE.contains(&name.as_str()) => {
                r.flush();
                if name == "pre" || name == "textarea" {
                    r.exact = r.exact.saturating_sub(1);
                }
            }
            t => r.run.push(t.clone()),
        }
    }
    r.flush();
    let mut out = r.out;
    out.sort_by_key(|e| (e.at.start, usize::MAX - e.at.end));
    (toks, out)
}

fn open(bytes: &[u8]) -> Decoded {
    decode(bytes, |h| named(h, "charset").or_else(|| h.starts_with("<?xml").then(|| named(h.split("?>").next().unwrap_or(""), "encoding")).flatten()))
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let d = open(bytes);
    let (toks, entries) = read(&d.text);
    let preview = page(&d.text, &toks, &entries);
    Ok(Extract { units: entries.into_iter().map(|e| e.unit).collect(), preview, ..Extract::default() })
}

pub fn merge(bytes: &[u8], o: &Options, get: &Get) -> Result<Merged> {
    let d = open(bytes);
    let s = &d.text;
    let (toks, entries) = read(s);
    let mut fixes = 0;
    let done: Vec<Option<Seg>> = entries.iter().enumerate().map(|(i, e)| get(i).map(|t| tidy(e.unit.complete(&t.body, &mut fixes)))).collect();
    let mut parts: Vec<(R, Option<usize>)> = entries.iter().enumerate().map(|(i, e)| (e.at.clone(), Some(i))).collect();
    if done.iter().any(Option::is_some) {
        parts.extend(toks.iter().filter_map(|t| match t {
            Tok::Open { at, name, .. } if name == "html" => Some((at.clone(), None)),
            _ => None,
        }));
    }
    parts.sort_by_key(|p| (p.0.start, usize::MAX - p.0.end));
    let xhtml = s.trim_start().starts_with("<?xml") || s[..s.floor_char_boundary(600)].contains("//DTD XHTML");
    let hard_space = if xhtml { "&#160;" } else { "&nbsp;" };
    let names_spaces = s.contains(hard_space) || !s.contains('\u{A0}');
    let write = |t: &str| {
        let t = t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        if names_spaces { t.replace('\u{A0}', hard_space) } else { t }
    };
    let splice = Splice { text: s, parts: parts.iter().map(|p| p.0.clone()).collect() };
    let out = splice.run(&|i, original| {
        let Some(e) = parts[i].1 else { return Some(root_tag(original(parts[i].0.clone()), o, xhtml)) };
        let seg = done[e].as_ref()?;
        Some(match &entries[e].slot {
            Slot::Attribute { quoted } => {
                let v = write(&crate::inline::plain(seg)).replace('"', "&quot;").replace('\'', "&#39;");
                if *quoted { v } else { format!("\"{v}\"") }
            }
            Slot::Text { raw } => seg
                .iter()
                .map(|i| match i {
                    Inline::Text(t) => write(t),
                    Inline::Tag(n, k) => raw.get(&(*n, *k)).map(|r| original(r.clone())).unwrap_or_default(),
                })
                .collect(),
        })
    });
    Ok(Merged { bytes: d.encode(&out, Some(numeric_reference)).0, warnings: fixes_warning(fixes).into_iter().collect() })
}

/// `<html lang="en">` with the language and direction of the translation.
fn root_tag(mut tag: String, o: &Options, xhtml: bool) -> String {
    let set = |tag: &mut String, name: &str, value: &str, add: bool| {
        let all = attributes(tag, &(0..tag.len()));
        match all.iter().find(|a| a.0 == name) {
            Some((_, r, quoted)) => tag.replace_range(r.clone(), &if *quoted { value.to_string() } else { format!("\"{value}\"") }),
            None if add => tag.insert_str(5, &format!(" {name}=\"{value}\"")),
            None => {}
        }
    };
    set(&mut tag, "xml:lang", &o.tgt, false);
    set(&mut tag, "dir", if o.rtl() { "rtl" } else { "ltr" }, o.rtl());
    set(&mut tag, "lang", &o.tgt, !xhtml);
    tag
}

/// The page without anything that runs, loads or submits.
fn page(s: &str, toks: &[Tok], entries: &[Entry]) -> String {
    const DROP: &[&str] = &["script", "iframe", "object", "embed", "link", "base", "meta", "applet", "noscript", "frame", "frameset"];
    let mut out = String::new();
    let texts: Vec<(usize, &Entry)> = entries.iter().enumerate().filter(|(_, e)| matches!(e.slot, Slot::Text { .. })).collect();
    let mut next = 0;
    let mut until = 0;
    for t in toks {
        let r = range_of(t);
        while next < texts.len() && texts[next].1.at.end <= r.start {
            next += 1;
        }
        if r.start < until {
            continue;
        }
        if let Some((i, e)) = texts.get(next).filter(|(_, e)| e.at.start < r.end && e.at.end > r.start) {
            out.push_str(&format!("<tp-u data-u=\"{i}\"></tp-u>"));
            until = e.at.end;
            continue;
        }
        match t {
            Tok::Text(r) => out.push_str(&s[r.clone()]),
            Tok::Close { name, .. } if !DROP.contains(&name.as_str()) => out.push_str(&format!("</{name}>")),
            Tok::Open { at, name, .. } if name == "style" => {
                // The attributes of the element stay behind, and the sheet cannot end it early.
                let whole = &s[at.clone()];
                let sheet = whole.find('>').map_or("", |i| &whole[i + 1..]);
                let sheet = sheet.rfind("</").map_or(sheet, |i| &sheet[..i]);
                out.push_str(&format!("<style>{}</style>", quiet_css(sheet).replace("</", "< /")));
            }
            Tok::Open { at, name, .. } if !DROP.contains(&name.as_str()) && !matches!(name.as_str(), "svg" | "math") => {
                out.push_str(&format!("<{name}"));
                for (n, v, _) in attributes(s, at) {
                    let val = &s[v];
                    let ok = matches!(n.as_str(), "class" | "id" | "style" | "dir" | "colspan" | "rowspan" | "width" | "height" | "align" | "valign" | "bgcolor" | "border" | "cellpadding" | "cellspacing" | "start" | "type" | "color" | "size" | "face") || (n == "src" && val.starts_with("data:image/"));
                    if ok && n == "style" {
                        let css = quiet_css(&unescape_text(val));
                        out.push_str(&format!(" style=\"{}\"", css.replace('&', "&amp;").replace('"', "&quot;")));
                    } else if ok {
                        out.push_str(&format!(" {n}=\"{}\"", val.replace('"', "&quot;")));
                    }
                }
                out.push('>');
            }
            _ => {}
        }
    }
    out
}

/// Style that cannot ask anybody for anything: a page must not learn that it was opened here.
fn quiet_css(css: &str) -> String {
    use regex::{Captures, Regex};
    use std::sync::LazyLock;
    // An escape can hide the letters of a word that is looked for below.
    static ESCAPE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"\\(?:([0-9A-Fa-f]{1,6})\s?|(.))").ok());
    static ASKS: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new(r"(?i)@import|\b(?:url|src|image|image-set|-webkit-image-set)\s*\(").ok());
    let (Some(escape), Some(asks)) = (ESCAPE.as_ref(), ASKS.as_ref()) else { return String::new() };
    let plain = escape.replace_all(css, |c: &Captures| {
        let code = c.get(1).and_then(|h| u32::from_str_radix(h.as_str(), 16).ok()).and_then(char::from_u32);
        code.or_else(|| c.get(2)?.as_str().chars().next()).filter(|c| !matches!(c, '"' | '\'' | '<' | '\\')).map(String::from).unwrap_or_default()
    });
    asks.replace_all(&plain, "none(").into_owned()
}

/// Text without entities, for answers from translation services.
pub fn unescape_text(s: &str) -> String {
    htmlize::unescape(s).into_owned()
}
