// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The client or a proofreader changed the delivered file. Their corrections come back into the
//! project and its memory, so that the next job does not repeat the old wording.
use super::segments::{self, CONFIRMED, Edit, Outcome, Segment};
use super::{App, files, memory, projects};
use crate::error::{AppError, ErrorKind, Result};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use twinphrase_engine::align::{Lean, follow, retag, versions};
use twinphrase_engine::formats::{self, Extract, Format, Options};
use twinphrase_engine::inline::{self, Seg, plain};
use twinphrase_engine::tm::{Piece, differences};

#[derive(Debug, Clone, Serialize)]
pub struct Correction {
    pub segment: i64,
    pub number: usize,
    pub source: String,
    pub before: String,
    pub after: Seg,
    pub diff: Vec<Piece>,
}
#[derive(Debug, Serialize)]
pub struct Corrections {
    pub name: String,
    pub list: Vec<Correction>,
    /// Segments that were compared.
    pub compared: usize,
    /// Passages of the edited file that belong to no segment.
    pub extra: Vec<String>,
    /// Segments whose text is gone from the edited file.
    pub gone: usize,
}

/// The text of each passage of a translated file. Bilingual files say it themselves.
fn texts(f: Format, x: &Extract) -> Vec<Option<String>> {
    x.units.iter().map(|u| {
        if u.same_as.is_some() {
            return None;
        }
        if f.bilingual() { Some(u.target.as_ref().map(|t| plain(&t.0)).unwrap_or_default()) } else { Some(plain(&u.body)) }
    }).collect()
}

pub fn compare(app: &App, file: i64, path: &Path) -> Result<Corrections> {
    let edited = files::read(path)?;
    let name = files::name_of(path);
    let (format, project, segs) = {
        let c = app.read();
        let (f, p): (String, i64) = c.query_row("SELECT format,project_id FROM file WHERE id=?", [file], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or_else(|| AppError::gone("file"))?;
        (serde_json::from_value::<Format>(f.into())?, p, segments::of_file(&c, file)?)
    };
    let theirs = Format::detect(&name, &edited)?;
    if theirs != format {
        return Err(AppError::new(ErrorKind::File, "The corrected file is in another format than the one you delivered.").hint("Ask for the corrected file itself, such as the Word document you sent, not a PDF or a copy in another format."));
    }
    let p = projects::get(app, project)?;
    let o = Options::new(&p.src, &p.tgt);
    let (mine, _) = files::build(app, file)?;
    let (mine, theirs) = (formats::extract(format, &mine, &o)?, formats::extract(format, &edited, &o)?);
    let (a, b) = (texts(format, &mine), texts(format, &theirs));

    // Which passage of the edited file stands for which of ours.
    let keys = |x: &Extract| x.units.iter().map(|u| u.key.clone()).collect::<Vec<_>>();
    let (ka, kb) = (keys(&mine), keys(&theirs));
    let keyed = (format.bilingual() || matches!(format, Format::Json | Format::Xlsx)) && ka.iter().all(|k| !k.is_empty()) && ka.iter().collect::<HashSet<_>>().len() == ka.len();
    let mut found: HashMap<usize, usize> = HashMap::new();
    if keyed {
        let at: HashMap<&String, usize> = kb.iter().enumerate().map(|(i, k)| (k, i)).collect();
        found.extend(ka.iter().enumerate().filter_map(|(i, k)| Some((i, *at.get(k)?))));
    } else if format.bilingual() && ka.len() == kb.len() {
        found.extend((0..ka.len()).map(|i| (i, i)));
    } else {
        let (ia, ib): (Vec<usize>, Vec<usize>) = ((0..a.len()).filter(|i| a[*i].is_some()).collect(), (0..b.len()).filter(|i| b[*i].is_some()).collect());
        let text = |l: &[Option<String>], i: &[usize]| i.iter().map(|i| l[*i].clone().unwrap_or_default()).collect::<Vec<_>>();
        let (x, y) = (text(&a, &ia), text(&b, &ib));
        let v = versions(&x.iter().map(String::as_str).collect::<Vec<_>>(), &y.iter().map(String::as_str).collect::<Vec<_>>(), true);
        for (j, f) in v.iter().enumerate() {
            if let Some(i) = f.old {
                found.entry(ia[i]).or_insert(ib[j]);
            }
        }
    }
    if found.len() * 2 < a.iter().flatten().count().min(b.iter().flatten().count()) {
        return Err(AppError::new(ErrorKind::File, "This does not look like a corrected copy of this file.").hint("Choose the file that you delivered and that came back with changes."));
    }

    let mut units: BTreeMap<usize, Vec<(usize, &Segment)>> = BTreeMap::new();
    segs.iter().enumerate().for_each(|(i, s)| units.entry(s.unit as usize).or_default().push((i, s)));
    let mut out = Corrections { name, list: vec![], compared: 0, extra: vec![], gone: 0 };
    for (u, l) in units {
        // What is not translated yet stands in the file as source text.
        let shown = |s: &Segment| if s.target.is_empty() { s.source.clone() } else { s.target.clone() };
        let Some(new) = found.get(&u).and_then(|j| b[*j].as_ref()) else {
            out.gone += l.len();
            continue;
        };
        out.compared += l.len();
        let (mut whole, mut cuts) = (String::new(), vec![]);
        for (k, (_, s)) in l.iter().enumerate() {
            if k > 0 {
                cuts.push((whole.len(), Lean::Sentence));
            }
            whole += &format!("{}{}{}", s.pre, plain(&shown(s)), s.post);
        }
        if whole.trim() == new.trim() {
            continue;
        }
        let mut at = follow(&whole, new, &cuts);
        at.push(new.len());
        let mut from = 0;
        for ((i, s), to) in l.into_iter().zip(at) {
            let part = new[from..to.max(from)].trim();
            from = to.max(from);
            let old = shown(s);
            let before = plain(&old);
            if s.locked || part == before.trim() {
                continue;
            }
            if part.is_empty() {
                out.gone += 1;
                continue;
            }
            out.list.push(Correction { segment: s.id, number: i + 1, source: plain(&s.source), diff: differences(&before, part), before, after: retag(&old, part) });
        }
    }
    let used: HashSet<usize> = found.values().copied().collect();
    out.extra = b.iter().enumerate().filter(|(j, _)| !used.contains(j)).filter_map(|(_, t)| t.clone()).filter(|t| inline::has_letters(&inline::text(t.as_str()))).take(200).collect();
    Ok(out)
}

#[derive(Debug, Deserialize)]
pub struct Accepted {
    pub segment: i64,
    pub target: Seg,
}
/// Takes over the corrections the translator agrees with, in one step that can be undone.
pub fn apply(app: &App, file: i64, list: Vec<Accepted>) -> Result<Outcome> {
    let author = app.settings()?.author;
    let mut e = Edit::new("Corrections");
    let mut entries = vec![];
    let project = {
        let c = app.db();
        let project = segments::project_of(&c, file)?;
        for a in list {
            let s = segments::get(&c, a.segment)?;
            let target = segments::clean(a.target);
            if s.file != file || s.locked || inline::is_blank(&target) {
                continue;
            }
            entries.extend(memory::entries_for(&c, project, &s, &target, segments::neighbours(&c, &s)?, &author)?);
            let new = Segment { target, status: CONFIRMED, origin: "review".into(), score: 0, ..s.clone() };
            e.swap(s, new);
        }
        project
    };
    e.save(app, project, Some(file), entries)
}
