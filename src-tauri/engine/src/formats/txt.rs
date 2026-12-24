// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Plain text. Each line is a paragraph. Line ends and indents stay as they are.
use super::{Extract, Get, Merged, Options, Unit, fixes_warning};
use crate::encoding::{Decoded, decode};
use crate::error::Result;
use crate::inline::{has_letters, plain, text};
use crate::xml::{R, Splice};

fn read(bytes: &[u8]) -> (Decoded, Vec<(R, Unit)>) {
    let d = decode(bytes, |_| None);
    let mut out = vec![];
    let mut at = 0;
    for line in d.text.split_inclusive('\n') {
        let start = at + (line.len() - line.trim_start().len());
        let end = at + line.trim_end().len();
        at += line.len();
        if start < end {
            let u = Unit::new("", text(&d.text[start..end]));
            if has_letters(&u.body) {
                out.push((start..end, u));
            }
        }
    }
    (d, out)
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let (d, units) = read(bytes);
    let mut html = String::from("<div class=\"plain\">");
    let mut at = 0;
    for (i, (r, _)) in units.iter().enumerate() {
        html.push_str(&crate::xml::escape(&d.text[at..r.start].replace('\r', "")));
        html.push_str(&format!("<tp-u data-u=\"{i}\"></tp-u>"));
        at = r.end;
    }
    html.push_str(&crate::xml::escape(&d.text[at..].replace('\r', "")));
    Ok(Extract { units: units.into_iter().map(|u| u.1).collect(), preview: html + "</div>", ..Extract::default() })
}

pub fn merge(bytes: &[u8], _: &Options, get: &Get) -> Result<Merged> {
    let (d, units) = read(bytes);
    let mut fixes = 0;
    let done: Vec<Option<String>> = units.iter().enumerate().map(|(i, (_, u))| get(i).map(|t| plain(&u.complete(&t.body, &mut fixes)))).collect();
    let s = Splice { text: &d.text, parts: units.iter().map(|u| u.0.clone()).collect() };
    let out = s.run(&|i, _| done[i].clone());
    let (bytes, moved) = d.encode(&out, None);
    let mut warnings: Vec<String> = fixes_warning(fixes).into_iter().collect();
    if moved {
        warnings.push(super::moved_to_utf8(d.encoding.name()));
    }
    Ok(Merged { bytes, warnings })
}
