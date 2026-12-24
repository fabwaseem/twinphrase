// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! JSON language files. Only the characters of a string value ever change.
use super::placeholders;
use super::{Codes, Extract, Get, Merged, Options, Unit, fixes_warning};
use crate::encoding::{Decoded, decode};
use crate::error::{Error, Result};
use crate::inline::has_letters;
use crate::xml::{R, Splice};

struct Reader<'a> {
    s: &'a str,
    at: usize,
    found: Vec<(String, R)>,
}

impl Reader<'_> {
    fn bad<T>(&self, why: &str) -> Result<T> {
        let line = self.s[..self.at.min(self.s.len())].matches('\n').count() + 1;
        Err(Error::damaged("JSON", format!("{why} on line {line}")))
    }
    fn space(&mut self) {
        loop {
            while self.s.as_bytes().get(self.at).is_some_and(u8::is_ascii_whitespace) {
                self.at += 1;
            }
            // Comments are not JSON, but many tools allow them.
            let rest = &self.s[self.at..];
            let end = if rest.starts_with("//") { rest.find('\n') } else if rest.starts_with("/*") { rest.find("*/").map(|e| e + 2) } else { return };
            self.at = end.map_or(self.s.len(), |e| self.at + e);
        }
    }
    fn next(&mut self) -> Option<u8> {
        self.space();
        self.s.as_bytes().get(self.at).copied()
    }
    /// The range between the quotes.
    fn string(&mut self) -> Result<R> {
        let b = self.s.as_bytes();
        let start = self.at + 1;
        let mut i = start;
        loop {
            match b.get(i) {
                Some(b'\\') => i += 2,
                Some(b'"') => break,
                Some(b'\n') | None => return self.bad("A string is not closed"),
                _ => i += 1,
            }
        }
        self.at = i + 1;
        Ok(start..i)
    }
    fn value(&mut self, path: &str, depth: usize) -> Result<()> {
        if depth > 200 {
            return self.bad("Too many levels");
        }
        match self.next() {
            Some(b'"') => {
                let r = self.string()?;
                self.found.push((path.into(), r));
            }
            Some(open @ (b'{' | b'[')) => {
                self.at += 1;
                let close = if open == b'{' { b'}' } else { b']' };
                let mut n = 0;
                if self.next() == Some(close) {
                    self.at += 1;
                    return Ok(());
                }
                loop {
                    let name = if open == b'{' {
                        if self.next() != Some(b'"') {
                            return self.bad("A name is expected");
                        }
                        let r = self.string()?;
                        let k = unquote(&self.s[r])?;
                        if self.next() != Some(b':') {
                            return self.bad("A colon is missing");
                        }
                        self.at += 1;
                        k
                    } else {
                        n += 1;
                        (n - 1).to_string()
                    };
                    let inner = if path.is_empty() { name } else { format!("{path}.{name}") };
                    self.value(&inner, depth + 1)?;
                    match self.next() {
                        Some(b',') => {
                            self.at += 1;
                            if self.next() == Some(close) {
                                self.at += 1;
                                break;
                            }
                        }
                        Some(c) if c == close => {
                            self.at += 1;
                            break;
                        }
                        _ => return self.bad("A comma or bracket is missing"),
                    }
                }
            }
            Some(c) if c == b'-' || c.is_ascii_alphanumeric() => {
                let start = self.at;
                while self.s.as_bytes().get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) {
                    self.at += 1;
                }
                if serde_json::from_str::<serde_json::Value>(&self.s[start..self.at]).is_err() {
                    return self.bad("A value is not valid");
                }
            }
            _ => return self.bad("A value is missing"),
        }
        Ok(())
    }
}

fn unquote(raw: &str) -> Result<String> {
    serde_json::from_str(&format!("\"{raw}\"")).map_err(|e| Error::damaged("JSON", e))
}

fn quote(s: &str, raw_before: &str) -> String {
    let q = serde_json::to_string(s).unwrap_or_default();
    let mut q = q[1..q.len() - 1].to_string();
    // Files that write "\/" or "\u00e9" go on doing so.
    if raw_before.contains("\\/") {
        q = q.replace('/', "\\/");
    }
    if raw_before.contains("\\u") && raw_before.is_ascii() {
        q = q.chars().map(|c| if c.is_ascii() { c.to_string() } else { c.encode_utf16(&mut [0; 2]).iter().map(|u| format!("\\u{u:04x}")).collect() }).collect();
    }
    q
}

struct Entry {
    at: R,
    unit: Unit,
    codes: Codes,
}

fn read(bytes: &[u8]) -> Result<(Decoded, Vec<Entry>)> {
    let d = decode(bytes, |_| None);
    let mut r = Reader { s: &d.text, at: 0, found: vec![] };
    r.value("", 0)?;
    if r.next().is_some() {
        return r.bad("There is something after the end");
    }
    let mut out = vec![];
    for (key, at) in r.found {
        let (seg, codes) = placeholders::read(&unquote(&d.text[at.clone()])?);
        let u = Unit { split: true, tags: codes.tags.clone(), ..Unit::new(key, seg) }.hoisted();
        if has_letters(&u.body) {
            out.push(Entry { at, unit: u, codes });
        }
    }
    Ok((d, out))
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let (_, e) = read(bytes)?;
    Ok(Extract { units: e.into_iter().map(|e| e.unit).collect(), ..Extract::default() })
}

pub fn merge(bytes: &[u8], _: &Options, get: &Get) -> Result<Merged> {
    let (d, e) = read(bytes)?;
    let mut fixes = 0;
    let ascii_file = d.text.contains("\\u");
    let done: Vec<Option<String>> = e
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let t = get(i)?;
            let words = e.codes.write(&e.unit.complete(&t.body, &mut fixes), |t| t.into());
            let before = if ascii_file && d.text.is_ascii() { &d.text } else { &d.text[e.at.clone()] };
            Some(quote(&words, before))
        })
        .collect();
    let s = Splice { text: &d.text, parts: e.iter().map(|e| e.at.clone()).collect() };
    let out = s.run(&|i, _| done[i].clone());
    let (bytes, moved) = d.encode(&out, None);
    let mut warnings: Vec<String> = fixes_warning(fixes).into_iter().collect();
    if moved {
        warnings.push(super::moved_to_utf8(d.encoding.name()));
    }
    Ok(Merged { bytes, warnings })
}
