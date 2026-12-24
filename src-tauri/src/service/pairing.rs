// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Documents that were translated before, or by a machine: sentence by sentence they become a
//! memory, or drafts in a project that can be checked and corrected.
use super::segments::{self, DRAFT, Edit, NEW, Outcome, Segment};
use super::{App, files, projects};
use crate::error::{AppError, ErrorKind, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use twinphrase_engine::align::pairs;
use twinphrase_engine::formats::{self, Extract, Format, Options};
use twinphrase_engine::inline::{self, Seg, plain};
use twinphrase_engine::segment;
use twinphrase_engine::tmx::fit_tags;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Pair {
    pub source: Seg,
    pub target: Seg,
    pub sure: bool,
}

struct Doc {
    keys: Vec<String>,
    units: Vec<Seg>,
    /// Ready pairs of a bilingual file.
    ready: Vec<Pair>,
}
fn open(path: &Path, src: &str, tgt: &str) -> Result<Doc> {
    let bytes = files::read(path)?;
    let f = Format::detect(&files::name_of(path), &bytes)?;
    let x: Extract = formats::extract(f, &bytes, &Options::new(src, tgt))?;
    let mut d = Doc { keys: vec![], units: vec![], ready: vec![] };
    for u in x.units.into_iter().filter(|u| u.same_as.is_none()) {
        if !inline::has_letters(&u.body) {
            continue;
        }
        if let Some((t, _)) = u.target.filter(|t| f.bilingual() && inline::has_letters(&t.0)) {
            d.ready.push(Pair { source: inline::trim(u.body.clone()).1, target: inline::trim(t).1, sure: true });
        }
        d.keys.push(u.key);
        d.units.push(u.body);
    }
    if d.units.is_empty() {
        return Err(AppError::new(ErrorKind::File, format!("There is no text in {}.", files::name_of(path))).hint("Check that it is the right file. Text inside pictures cannot be read."));
    }
    Ok(d)
}

fn join(l: &[Seg], lang: &str) -> Seg {
    let gap = if formats::is_east_asian(lang) { "" } else { " " };
    let mut out = vec![];
    for (i, s) in l.iter().enumerate() {
        if i > 0 {
            out.push(inline::Inline::Text(gap.into()));
        }
        out.extend(s.iter().cloned());
    }
    inline::tidy(out)
}
fn sentences(l: &[Seg], lang: &str) -> Vec<Seg> {
    l.iter().flat_map(|u| segment::split(u, lang, &[])).map(|s| s.body).filter(|s| !inline::is_blank(s)).collect()
}
fn strs(l: &[Seg]) -> Vec<String> {
    l.iter().map(|s| plain(s)).collect()
}
/// Which passages of `b` translate which of `a`: by their names where files have them, else by length.
fn beads(ka: &[String], a: &[Seg], kb: &[String], b: &[Seg]) -> Vec<(std::ops::Range<usize>, std::ops::Range<usize>, bool)> {
    let unique = |k: &[String]| k.iter().all(|x| !x.is_empty()) && k.iter().collect::<HashSet<_>>().len() == k.len();
    if unique(ka) && unique(kb) {
        let at: HashMap<&String, usize> = kb.iter().enumerate().map(|(i, k)| (k, i)).collect();
        let hits = ka.iter().filter(|k| at.contains_key(k)).count();
        if hits * 10 >= ka.len() * 7 {
            return ka.iter().enumerate().filter_map(|(i, k)| at.get(k).map(|j| (i..i + 1, *j..*j + 1, true))).collect();
        }
    }
    let (x, y) = (strs(a), strs(b));
    pairs(&x.iter().map(String::as_str).collect::<Vec<_>>(), &y.iter().map(String::as_str).collect::<Vec<_>>(), true).into_iter().map(|b| (b.src, b.tgt, b.sure)).collect()
}

/// Lines up a document with its translation.
pub fn read(source: &Path, target: Option<&Path>, src: &str, tgt: &str) -> Result<Vec<Pair>> {
    let a = open(source, src, tgt)?;
    let Some(target) = target else {
        if a.ready.is_empty() {
            return Err(AppError::input("This file has only one language.").hint("Choose the translated document too."));
        }
        return Ok(a.ready);
    };
    let b = open(target, tgt, src)?;
    let mut out = vec![];
    for (i, j, sure) in beads(&a.keys, &a.units, &b.keys, &b.units) {
        let (x, y) = (sentences(&a.units[i], src), sentences(&b.units[j], tgt));
        if x.is_empty() || y.is_empty() {
            continue;
        }
        let (p, q) = (strs(&x), strs(&y));
        for b in pairs(&p.iter().map(String::as_str).collect::<Vec<_>>(), &q.iter().map(String::as_str).collect::<Vec<_>>(), false) {
            if b.src.is_empty() || b.tgt.is_empty() {
                continue;
            }
            let source = inline::renumbered(&join(&x[b.src], src));
            let t = inline::renumbered(&join(&y[b.tgt], tgt));
            let same = plain(&source).trim() == plain(&t).trim();
            // Tags of two files have nothing to do with each other unless their shape agrees.
            let target = if inline::tags(&t).len() == inline::tags(&source).len() { fit_tags(&source, &t, &t) } else { inline::text(plain(&t)) };
            let source = if inline::tags(&target).len() == inline::tags(&source).len() { source } else { inline::text(plain(&source)) };
            out.push(Pair { source, target, sure: sure && b.sure && !same });
        }
    }
    if out.is_empty() {
        return Err(AppError::new(ErrorKind::File, "These two documents could not be lined up.").hint("Check that the second one is the translation of the first."));
    }
    Ok(out)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    pub outcome: Outcome,
    pub filled: usize,
    /// Sentences the translation leaves out.
    pub missing: usize,
    /// Filled, but lengths or numbers disagree.
    pub unsure: usize,
}

/// Fills the segments of a file with a translation that exists already, always as drafts.
pub fn take(app: &App, file: i64, path: &Path, machine: bool) -> Result<Taken> {
    let (project, segs) = {
        let c = app.read();
        (segments::project_of(&c, file)?, segments::of_file(&c, file)?)
    };
    let p = projects::get(app, project)?;
    let doc = open(path, &p.tgt, &p.src)?;
    let mut units: BTreeMap<i64, Vec<&Segment>> = BTreeMap::new();
    segs.iter().for_each(|s| units.entry(s.unit).or_default().push(s));
    let names: HashMap<i64, String> = app.read().prepare("SELECT idx,key FROM unit WHERE file_id=?")?.query_map([file], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let keys: Vec<String> = units.keys().map(|k| names.get(k).cloned().unwrap_or_default()).collect();
    let units: Vec<Vec<&Segment>> = units.into_values().collect();
    let bodies: Vec<Seg> = units.iter().map(|l| join(&l.iter().map(|s| s.source.clone()).collect::<Vec<_>>(), &p.src)).collect();
    let mut e = Edit::new("Take over translation");
    let (mut unsure, mut missing) = (0, 0);
    let origin = if machine { "mt" } else { "file" };
    for (i, j, sure) in beads(&keys, &bodies, &doc.keys, &doc.units) {
        let l: Vec<&Segment> = units[i].iter().flatten().copied().collect();
        let y = sentences(&doc.units[j], &p.tgt);
        let (x, q) = (l.iter().map(|s| plain(&s.source)).collect::<Vec<_>>(), strs(&y));
        for b in pairs(&x.iter().map(String::as_str).collect::<Vec<_>>(), &q.iter().map(String::as_str).collect::<Vec<_>>(), false) {
            if b.src.is_empty() {
                continue;
            }
            if b.tgt.is_empty() {
                missing += b.src.len();
                continue;
            }
            // One translated sentence for two of the source goes to the first of them.
            let s = l[b.src.start];
            missing += b.src.len() - 1;
            if s.locked || s.status != NEW {
                continue;
            }
            let t = inline::renumbered(&join(&y[b.tgt], &p.tgt));
            let firsts = |s: &Seg| inline::tags(s).len();
            let target = if firsts(&t) == firsts(&s.source) { fit_tags(&s.source, &t, &t) } else { inline::text(plain(&t)) };
            let good = sure && b.sure && b.src.len() == 1;
            unsure += usize::from(!good);
            let comment = if good || !s.comment.is_empty() { s.comment.clone() } else { "Compare with the source: this sentence may belong to another one.".into() };
            e.swap(s.clone(), Segment { target, status: DRAFT, origin: origin.into(), score: 0, comment, ..s.clone() });
        }
    }
    let filled = e.len();
    if filled == 0 {
        return Err(AppError::input("Nothing could be taken over from this document.").hint("Only segments without a translation are filled. Check too that this is the translation of the same document."));
    }
    let mut outcome = e.save(app, project, Some(file), vec![])?;
    outcome.changed.clear();
    Ok(Taken { outcome, filled, missing, unsure })
}
