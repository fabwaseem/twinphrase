// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Gettext PO files and POT templates.
use super::placeholders::{read as read_codes, read_like};
use super::xliff::changed;
use super::{Codes, Done, Extract, Get, Merged, Options, State, Unit, fixes_warning};
use crate::encoding::{Decoded, decode, named};
use crate::error::{Error, Result};
use crate::inline::{Seg, has_letters, plain, tidy, trim};
use crate::segment::primary;
use crate::xml::{R, Splice};

#[derive(Default)]
struct Message {
    context: Option<String>,
    id: String,
    plural: Option<String>,
    /// Existing translations by plural form.
    str: Vec<String>,
    notes: Vec<String>,
    places: String,
    flags: Option<R>,
    fuzzy: bool,
    /// `#| msgid`, the source before it changed.
    previous: Option<R>,
    /// All `msgstr` lines.
    at: R,
}

fn unquote(s: &str) -> Option<String> {
    let s = s.trim();
    let s = s.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next()? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            c @ ('"' | '\\') => out.push(c),
            c => {
                out.push('\\');
                out.push(c);
            }
        }
    }
    Some(out)
}

fn quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c => o.push(c),
        }
    }
    o + "\""
}

/// One string the way gettext writes it: long texts and texts with several lines are spread out.
fn entry(keyword: &str, s: &str, nl: &str) -> String {
    let lines: Vec<&str> = s.split_inclusive('\n').collect();
    if lines.len() < 2 && keyword.len() + s.chars().count() < 76 {
        return format!("{keyword} {}", quote(s));
    }
    let mut out = format!("{keyword} \"\"");
    for l in lines {
        let mut row = String::new();
        for word in l.split_inclusive(' ') {
            if !row.is_empty() && row.chars().count() + word.chars().count() > 76 {
                out.push_str(nl);
                out.push_str(&quote(&row));
                row.clear();
            }
            row.push_str(word);
        }
        out.push_str(nl);
        out.push_str(&quote(&row));
    }
    out
}

fn messages(text: &str) -> Result<Vec<Message>> {
    #[derive(PartialEq, Clone, Copy)]
    enum At {
        None,
        Context,
        Id,
        Plural,
        Str(usize),
    }
    let mut out = vec![];
    let mut m = Message::default();
    let mut at = At::None;
    let mut pos = 0;
    for (n, line) in text.split_inclusive('\n').enumerate() {
        let start = pos;
        pos += line.len();
        let end = start + line.trim_end().len();
        let l = line.trim();
        let bad = |why: &str| Error::damaged("PO", format!("{why} on line {}", n + 1));
        let ended = |at: At| matches!(at, At::Str(_));
        if l.is_empty() || l.starts_with("#~") {
            if ended(at) {
                out.push(std::mem::take(&mut m));
            }
            if l.starts_with("#~") {
                m = Message::default();
            }
            at = At::None;
            continue;
        }
        if let Some(c) = l.strip_prefix('#') {
            if ended(at) {
                out.push(std::mem::take(&mut m));
                at = At::None;
            }
            match c.chars().next() {
                Some(',') => {
                    m.flags = Some(start..pos);
                    m.fuzzy = c[1..].split(',').any(|f| f.trim() == "fuzzy");
                }
                Some(':') => m.places.push_str(&c[1..]),
                Some('|') => m.previous = Some(m.previous.as_ref().map_or(start, |r| r.start)..pos),
                Some('.') => m.notes.push(c[1..].trim().into()),
                _ if !c.trim().is_empty() => m.notes.push(c.trim().into()),
                _ => {}
            }
            continue;
        }
        let (word, rest) = match l.find('"') {
            Some(0) => ("", l),
            Some(i) => (l[..i].trim(), &l[i..]),
            None => return Err(bad("A quote is missing")),
        };
        let s = unquote(rest).ok_or_else(|| bad("A string is not closed"))?;
        match word {
            "" => {}
            "msgctxt" | "msgid" if ended(at) => {
                out.push(std::mem::take(&mut m));
                at = if word == "msgid" { At::Id } else { At::Context };
            }
            "msgctxt" => at = At::Context,
            "msgid" => at = At::Id,
            "msgid_plural" => at = At::Plural,
            w if w.starts_with("msgstr") => {
                let i = w[6..].trim_matches(['[', ']']);
                let i = if i.is_empty() { 0 } else { i.parse::<usize>().ok().filter(|i| *i < 10).ok_or_else(|| bad("A plural number is wrong"))? };
                if !ended(at) {
                    m.at = start..end;
                }
                at = At::Str(i);
                m.str.resize(m.str.len().max(i + 1), String::new());
            }
            _ => return Err(bad("An unknown word stands")),
        }
        match at {
            At::Context => m.context.get_or_insert_default().push_str(&s),
            At::Id => m.id.push_str(&s),
            At::Plural => m.plural.get_or_insert_default().push_str(&s),
            At::Str(i) => {
                m.str[i].push_str(&s);
                m.at.end = end;
            }
            At::None => return Err(bad("A string stands alone")),
        }
    }
    if matches!(at, At::Str(_)) {
        out.push(m);
    }
    if out.is_empty() && !text.trim().is_empty() {
        return Err(Error::damaged("PO", "No messages were found"));
    }
    Ok(out)
}

fn plural_rule(lang: &str) -> &'static str {
    match primary(lang) {
        "ja" | "zh" | "ko" | "vi" | "th" | "id" | "ms" | "lo" => "nplurals=1; plural=0;",
        "fr" => "nplurals=2; plural=(n > 1);",
        "pt" if lang.eq_ignore_ascii_case("pt-br") || lang.eq_ignore_ascii_case("pt_br") => "nplurals=2; plural=(n > 1);",
        "ru" | "uk" | "be" | "sr" | "hr" | "bs" => "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);",
        "pl" => "nplurals=3; plural=(n==1 ? 0 : n%10>=2 && n%10<=4 && (n%100<10 || n%100>=20) ? 1 : 2);",
        "cs" | "sk" => "nplurals=3; plural=(n==1) ? 0 : (n>=2 && n<=4) ? 1 : 2;",
        "lt" => "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n%10>=2 && (n%100<10 || n%100>=20) ? 1 : 2);",
        "lv" => "nplurals=3; plural=(n%10==1 && n%100!=11 ? 0 : n != 0 ? 1 : 2);",
        "ro" => "nplurals=3; plural=(n==1 ? 0 : (n==0 || (n%100 > 0 && n%100 < 20)) ? 1 : 2);",
        "sl" => "nplurals=4; plural=(n%100==1 ? 0 : n%100==2 ? 1 : n%100==3 || n%100==4 ? 2 : 3);",
        "ga" => "nplurals=5; plural=n==1 ? 0 : n==2 ? 1 : n<7 ? 2 : n<11 ? 3 : 4;",
        "ar" => "nplurals=6; plural=n==0 ? 0 : n==1 ? 1 : n==2 ? 2 : n%100>=3 && n%100<=10 ? 3 : n%100>=11 ? 4 : 5;",
        _ => "nplurals=2; plural=(n != 1);",
    }
}
fn count_in(rule: &str) -> Option<usize> {
    let at = rule.find("nplurals")?;
    rule[at + 8..].trim_start_matches([' ', '=']).chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok().filter(|n| (1..=9).contains(n))
}

struct Entry {
    message: usize,
    form: usize,
    unit: Unit,
    codes: Codes,
    /// White space around the source, which the translation must repeat.
    ends: (String, String),
}
struct Read {
    dec: Decoded,
    messages: Vec<Message>,
    entries: Vec<Entry>,
    forms: usize,
}

fn read(bytes: &[u8], o: &Options) -> Result<Read> {
    let dec = decode(bytes, |h| named(h, "charset").filter(|c| c != "CHARSET"));
    let messages = messages(&dec.text)?;
    let header = messages.iter().find(|m| m.id.is_empty() && m.context.is_none());
    let forms = header.and_then(|h| h.str.first()).and_then(|h| count_in(h)).unwrap_or_else(|| count_in(plural_rule(&o.tgt)).unwrap_or(2));
    let mut entries = vec![];
    for (i, m) in messages.iter().enumerate().filter(|(_, m)| !m.id.is_empty()) {
        let n = if m.plural.is_some() { forms } else { 1 };
        for form in 0..n {
            let words = if form == 0 { &m.id } else { m.plural.as_ref().unwrap_or(&m.id) };
            let (seg, codes) = read_codes(words);
            let (pre, body, post) = trim(seg);
            let mut key = m.context.clone().unwrap_or_default();
            if n > 1 {
                key = format!("{key}{}plural form {} of {n}", if key.is_empty() { "" } else { ", " }, form + 1);
            }
            let mut unit = Unit { key, body, tags: codes.tags.clone(), note: m.notes.join("\n"), ..Unit::default() };
            if unit.note.is_empty() {
                unit.note = m.places.trim().into();
            }
            if let Some(t) = m.str.get(form).filter(|t| !t.trim().is_empty()) {
                let (_, t, _) = trim(tidy(read_like(t, &codes)));
                unit.target = Some((t, if m.fuzzy { State::Draft } else { State::Confirmed }));
            }
            unit.locked = !has_letters(&unit.body) && unit.tags.is_empty();
            entries.push(Entry { message: i, form, unit, codes, ends: (pre, post) });
        }
    }
    Ok(Read { dec, messages, entries, forms })
}

pub fn extract(bytes: &[u8], o: &Options) -> Result<Extract> {
    let r = read(bytes, o)?;
    Ok(Extract { units: r.entries.into_iter().map(|e| e.unit).collect(), ..Extract::default() })
}

pub fn language(bytes: &[u8]) -> Option<String> {
    let d = decode(bytes, |h| named(h, "charset"));
    let m = messages(&d.text).ok()?;
    let h = m.first().filter(|m| m.id.is_empty())?.str.first()?.clone();
    h.lines().find_map(|l| l.strip_prefix("Language:")).map(|l| l.trim().replace('_', "-")).filter(|l| !l.is_empty())
}

pub fn merge(bytes: &[u8], o: &Options, get: &Get) -> Result<Merged> {
    let r = read(bytes, o)?;
    let text = &r.dec.text;
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut fixes = 0;
    let mut edits: Vec<(R, String)> = vec![];
    let mut at = 0;
    while at < r.entries.len() {
        let i = r.entries[at].message;
        let m = &r.messages[i];
        let group: Vec<&Entry> = r.entries[at..].iter().take_while(|e| e.message == i).collect();
        let new: Vec<Option<Done>> = (0..group.len()).map(|k| changed(&group[k].unit, get(at + k))).collect();
        at += group.len();
        if new.iter().all(Option::is_none) {
            continue;
        }
        let strings: Vec<String> = group
            .iter()
            .zip(&new)
            .map(|(e, t)| match t {
                Some(t) => {
                    let mut seg: Seg = crate::inline::text(e.ends.0.clone());
                    seg.extend(e.unit.complete(&t.body, &mut fixes));
                    seg.extend(crate::inline::text(e.ends.1.clone()));
                    e.codes.write(&seg, |t| t.into())
                }
                None => m.str.get(e.form).cloned().unwrap_or_default(),
            })
            .collect();
        let body: Vec<String> = strings.iter().enumerate().map(|(k, s)| entry(&if m.plural.is_some() { format!("msgstr[{k}]") } else { "msgstr".into() }, s, nl)).collect();
        edits.push((m.at.clone(), body.join(nl)));
        let draft = group.iter().zip(&new).any(|(e, t)| t.as_ref().map_or(e.unit.target.as_ref().is_some_and(|t| t.1 == State::Draft), |t| t.state == State::Draft));
        match (&m.flags, m.fuzzy, draft) {
            (Some(f), true, false) => {
                let rest: Vec<&str> = text[f.clone()].trim().trim_start_matches('#').split(',').map(str::trim).filter(|x| !x.is_empty() && *x != "fuzzy").collect();
                edits.push((f.clone(), if rest.is_empty() { String::new() } else { format!("#, {}{nl}", rest.join(", ")) }));
                if let Some(p) = &m.previous {
                    edits.push((p.clone(), String::new()));
                }
            }
            (Some(f), false, true) => {
                let rest = text[f.clone()].trim().trim_start_matches(['#', ',']).trim();
                edits.push((f.clone(), format!("#, fuzzy, {rest}{nl}")));
            }
            (None, _, true) => {
                let start = text[..m.at.start].rfind("msgid ").unwrap_or(m.at.start);
                let start = if m.context.is_some() { text[..start].rfind("msgctxt ").unwrap_or(start) } else { start };
                edits.push((start..start, format!("#, fuzzy{nl}")));
            }
            _ => {}
        }
    }
    if !edits.is_empty()
        && let Some(h) = r.messages.iter().find(|m| m.id.is_empty() && m.context.is_none())
        && let Some(s) = h.str.first()
        && let Some(new) = header(s, o, r.forms)
    {
        edits.push((h.at.clone(), entry("msgstr", &new, nl)));
        // A template's header is marked fuzzy until somebody fills it in.
        if h.fuzzy && let Some(f) = &h.flags {
            edits.push((f.clone(), String::new()));
        }
    }
    edits.sort_by_key(|(r, _)| (r.start, usize::MAX - r.end));
    let s = Splice { text, parts: edits.iter().map(|e| e.0.clone()).collect() };
    let mut out = s.run(&|i, _| Some(edits[i].1.clone()));
    let (mut bytes, moved) = r.dec.encode(&out, None);
    let mut warnings: Vec<String> = fixes_warning(fixes).into_iter().collect();
    if moved {
        // The header has to name the encoding the file is really in.
        if let Some(old) = named(&out, "charset") {
            out = out.replacen(&format!("charset={old}"), "charset=UTF-8", 1);
        }
        bytes = out.into_bytes();
        warnings.push(super::moved_to_utf8(r.dec.encoding.name()));
    }
    Ok(Merged { bytes, warnings })
}

/// Fills in what a template leaves open. Nothing if the header is already complete.
fn header(old: &str, o: &Options, forms: usize) -> Option<String> {
    let mut lines: Vec<String> = old.lines().map(Into::into).collect();
    let lang = o.tgt.replace('-', "_");
    let mut any = false;
    let mut set = |name: &str, value: String, open: &dyn Fn(&str) -> bool| match lines.iter_mut().find(|l| l.starts_with(name)) {
        Some(l) if open(l[name.len()..].trim()) => {
            *l = format!("{name} {value}");
            any = true;
        }
        Some(_) => {}
        None => {
            lines.push(format!("{name} {value}"));
            any = true;
        }
    };
    set("Language:", lang, &str::is_empty);
    let rule = plural_rule(&o.tgt);
    if count_in(rule) == Some(forms) {
        set("Plural-Forms:", rule.into(), &|v| v.is_empty() || v.contains("INTEGER") || v.contains("EXPRESSION"));
    }
    for l in &mut lines {
        if l.contains("charset=CHARSET") {
            *l = l.replace("charset=CHARSET", "charset=UTF-8");
            any = true;
        }
    }
    any.then(|| lines.join("\n") + "\n")
}

/// For checks elsewhere: the words of a segment as they would be stored.
pub fn words(seg: &Seg, codes: &Codes) -> String {
    if codes.tags.is_empty() { plain(seg) } else { codes.write(seg, |t| t.into()) }
}
