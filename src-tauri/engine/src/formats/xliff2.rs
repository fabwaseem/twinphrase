// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! XLIFF 2.0 and 2.1.
use super::xliff::{InlineReader, changed, drop_attrs, finish, hide_empty, indent_before, keeps_space, open};
use super::{Codes, Extract, Get, Merged, Options, State, Unit};
use crate::error::Result;
use crate::inline::{Inline, fit, is_blank, tags};
use crate::xml::{Dom, Id, R, What, escape};
use std::collections::HashMap;

struct Entry {
    segment: Id,
    source: Id,
    target: Option<Id>,
    unit: Unit,
    codes: Codes,
}

fn read(d: &Dom) -> Vec<Entry> {
    let names = HashMap::new();
    let mut out = vec![];
    for u in d.all().filter(|u| d.what(*u) == What::Element && d.local(*u) == "unit") {
        let mut up = Some(u);
        let mut off = false;
        while let Some(x) = up {
            match d.attr(x, "translate").as_deref() {
                Some("no") => {
                    off = true;
                    break;
                }
                Some("yes") => break,
                _ => up = d.parent(x),
            }
        }
        if off {
            continue;
        }
        let note = d.child(u, "notes").map(|n| d.els(n).map(|n| d.text_of(n)).collect::<Vec<_>>().join("\n")).unwrap_or_default();
        let key = d.attr(u, "name").or_else(|| d.attr(u, "id")).unwrap_or_default();
        for s in d.els(u).filter(|s| d.local(*s) == "segment") {
            let Some(source) = d.child(s, "source") else { continue };
            let target = d.child(s, "target");
            let mut r = InlineReader::new(d, &names, keeps_space(d, source));
            let body = r.source(source);
            let mut unit = Unit { key: key.clone(), body, note: note.clone(), ..Unit::default() };
            if let Some(t) = target.filter(|t| !d.is_empty_tag(*t)) {
                let seg = r.target_paired(t);
                if !is_blank(&seg) {
                    let state = match d.attr(s, "state").as_deref() {
                        Some("translated" | "reviewed" | "final") => State::Confirmed,
                        _ => State::Draft,
                    };
                    unit.target = Some((seg, state));
                }
            }
            unit.tags = r.codes.tags.clone();
            out.push(Entry { segment: s, source, target, unit, codes: r.codes });
        }
    }
    out
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let d = open(bytes)?;
    let dom = Dom::parse(&d.text)?;
    let mut units: Vec<Unit> = read(&dom).into_iter().map(|e| e.unit).collect();
    hide_empty(&mut units);
    Ok(Extract { units, ..Extract::default() })
}

pub fn merge(bytes: &[u8], o: &Options, get: &Get) -> Result<Merged> {
    let dec = open(bytes)?;
    let d = Dom::parse(&dec.text)?;
    let mut edits: Vec<(R, String)> = vec![];
    let mut fixes = 0;
    for (i, e) in read(&d).iter().enumerate() {
        let Some(new) = changed(&e.unit, get(i)) else { continue };
        let mut source = e.unit.body.clone();
        source.extend(tags(&new.body).into_iter().filter(|(n, k)| e.codes.raw.contains_key(&(*n, *k)) && !tags(&e.unit.body).contains(&(*n, *k))).map(|(n, k)| Inline::Tag(n, k)));
        let (seg, f) = fit(&new.body, &source, &|_| false);
        fixes += f;
        let text = e.codes.write(&seg, escape);
        match e.target {
            Some(t) if d.is_empty_tag(t) => {
                let r = d.range(t);
                edits.push((r.clone(), format!("{}>{text}</{}>", d.text[r].trim_end_matches("/>").trim_end(), d.name(t))));
            }
            Some(t) => edits.push((d.inner(t), text)),
            None => {
                let end = d.range(e.source).end;
                let tag = d.name(e.source).replace("source", "target");
                edits.push((end..end, format!("{}<{tag}>{text}</{tag}>", indent_before(d.text, d.range(e.source).start))));
            }
        }
        let r = d.open_tag(e.segment);
        let raw = &d.text[r.clone()];
        let mut tag = format!("{}/>", &raw[..raw.len() - 1]);
        tag = super::office::set_attr(&tag, "state", if new.state == State::Confirmed { "translated" } else { "initial" });
        // A finer state of another program no longer says anything true.
        tag = drop_attrs(&tag, &["subState"]);
        edits.push((r, format!("{}>", &tag[..tag.len() - 2])));
    }
    let root = d.root();
    if !edits.is_empty() && d.attr(root, "trgLang").is_none_or(|l| l.trim().is_empty()) {
        let r = d.open_tag(root);
        let raw = &d.text[r.clone()];
        let tag = super::office::set_attr(&format!("{}/>", &raw[..raw.len() - 1]), "trgLang", &o.tgt);
        edits.push((r, format!("{}>", &tag[..tag.len() - 2])));
    }
    finish(&dec, bytes, edits, fixes)
}
