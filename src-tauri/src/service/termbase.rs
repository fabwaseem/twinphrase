// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Term bases, and the threads between a source and its translation.
use super::memory::{language, name_of};
use super::{App, lock, now};
use crate::error::{AppError, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use twinphrase_engine::inline::{Seg, plain};
use twinphrase_engine::qa::numbers_at;
use twinphrase_engine::segment::primary;
use twinphrase_engine::terms::{self, Concept, Finder, Status};
use twinphrase_engine::words::fold;

/// One term base, ready for looking up.
pub struct Finders {
    concepts: Vec<Concept>,
    /// Which concept and which of its terms a number stands for.
    flat: Vec<(usize, usize)>,
    langs: HashMap<String, Finder>,
}

fn load(c: &Connection, id: i64) -> Result<Vec<Concept>> {
    Ok(c.prepare_cached("SELECT id,terms,definition,domain,note FROM concept WHERE termbase_id=? ORDER BY head,id")?
        .query_map([id], |r| Ok(Concept { id: r.get(0)?, terms: serde_json::from_str(r.get_ref(1)?.as_str()?).unwrap_or_default(), definition: r.get(2)?, domain: r.get(3)?, note: r.get(4)? }))?
        .collect::<rusqlite::Result<_>>()?)
}
fn finders(app: &App, c: &Connection, id: i64) -> Result<Arc<Finders>> {
    if let Some(f) = lock(&app.finders).get(&id) {
        return Ok(f.clone());
    }
    let concepts = load(c, id)?;
    let (mut flat, mut langs) = (vec![], HashMap::new());
    for (i, c) in concepts.iter().enumerate() {
        for (j, t) in c.terms.iter().enumerate() {
            let l = primary(&t.lang).to_lowercase();
            langs.entry(l.clone()).or_insert_with(|| Finder::new(&l)).add(flat.len(), &t.text);
            flat.push((i, j));
        }
    }
    let f = Arc::new(Finders { concepts, flat, langs });
    lock(&app.finders).insert(id, f.clone());
    Ok(f)
}
fn changed(app: &App, id: i64) {
    lock(&app.finders).remove(&id);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkState {
    /// The translation has the right term or number.
    Found,
    Missing,
    Forbidden,
}
/// Ties a stretch of the source to a stretch of the translation.
#[derive(Debug, Clone, Serialize)]
pub struct Link {
    pub kind: &'static str,
    pub state: LinkState,
    pub source: Option<(usize, usize)>,
    pub target: Option<(usize, usize)>,
    pub concept: Option<i64>,
    /// Translations to offer, best first.
    pub offer: Vec<String>,
    pub domain: String,
    pub definition: String,
    pub note: String,
}

pub struct Bases {
    list: Vec<Arc<Finders>>,
    src: String,
    tgt: String,
}
pub fn of_project(app: &App, c: &Connection, project: i64) -> Result<Bases> {
    let (src, tgt) = super::files::languages(c, project)?;
    let ids: Vec<i64> = c.prepare_cached("SELECT termbase_id FROM project_termbase WHERE project_id=?")?.query_map([project], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let list = ids.into_iter().map(|i| finders(app, c, i)).collect::<Result<_>>()?;
    Ok(Bases { list, src: primary(&src).to_lowercase(), tgt: primary(&tgt).to_lowercase() })
}

fn covers(a: (usize, usize), b: (usize, usize)) -> bool {
    a.0 <= b.0 && a.1 >= b.1 && a != b
}

impl Bases {
    pub fn links(&self, source: &Seg, target: &Seg) -> Vec<Link> {
        let (s, t) = (plain(source), plain(target));
        let mut out = vec![];
        let mut taken: Vec<(usize, usize)> = vec![];
        for b in &self.list {
            let find = |l: &str, text: &str| -> Vec<(usize, usize, (usize, usize))> { b.langs.get(l).map(|f| f.find(text).into_iter().map(|x| (b.flat[x.term].0, b.flat[x.term].1, (x.from, x.to))).collect()).unwrap_or_default() };
            let (inn, outt) = (find(&self.src, &s), find(&self.tgt, &t));
            for (ci, _, at) in &inn {
                if inn.iter().any(|o| covers(o.2, *at)) {
                    continue; // "hard disk drive" wins over "disk"
                }
                let c = &b.concepts[*ci];
                let wanted = |st: Status| c.terms.iter().filter(move |x| x.status == st && primary(&x.lang).eq_ignore_ascii_case(&self.tgt)).map(|x| x.text.clone());
                let offer: Vec<String> = wanted(Status::Preferred).chain(wanted(Status::Allowed)).collect();
                let free = |ok: bool| outt.iter().find(|(ci2, ti, to)| ci2 == ci && (c.terms[*ti].status != Status::Forbidden) == ok && !taken.contains(to));
                let (state, to) = if let Some(f) = free(true) { (LinkState::Found, Some(f.2)) } else if let Some(f) = free(false) { (LinkState::Forbidden, Some(f.2)) } else { (LinkState::Missing, None) };
                if offer.is_empty() && state != LinkState::Forbidden {
                    continue; // nothing to compare with
                }
                taken.extend(to);
                out.push(Link { kind: "term", state, source: Some(*at), target: to, concept: Some(c.id), offer, domain: c.domain.clone(), definition: c.definition.clone(), note: c.note.clone() });
            }
            // A forbidden word is wrong wherever it stands, unless it is part of a good term.
            for (ci, ti, at) in &outt {
                let c = &b.concepts[*ci];
                if c.terms[*ti].status == Status::Forbidden && !taken.contains(at) && !outt.iter().any(|(c2, t2, o)| covers(*o, *at) && b.concepts[*c2].terms[*t2].status != Status::Forbidden) {
                    taken.push(*at);
                    let offer = c.terms.iter().filter(|x| x.status == Status::Preferred && primary(&x.lang).eq_ignore_ascii_case(&self.tgt)).map(|x| x.text.clone()).collect();
                    out.push(Link { kind: "term", state: LinkState::Forbidden, source: None, target: Some(*at), concept: Some(c.id), offer, domain: c.domain.clone(), definition: c.definition.clone(), note: c.note.clone() });
                }
            }
        }
        let mut left = numbers_at(&t);
        let clear = |r: (usize, usize), side: bool| !out.iter().any(|l: &Link| (if side { l.source } else { l.target }).is_some_and(|o| o.0 < r.1 && r.0 < o.1));
        let mut more = vec![];
        for (v, a, b) in numbers_at(&s) {
            let at = left.iter().position(|x| x.0 == v).map(|i| left.remove(i)).map(|x| (x.1, x.2));
            if !clear((a, b), true) || at.is_some_and(|x| !clear(x, false)) {
                continue;
            }
            more.push(Link { kind: "number", state: if at.is_some() { LinkState::Found } else { LinkState::Missing }, source: Some((a, b)), target: at, concept: None, offer: vec![], domain: String::new(), definition: String::new(), note: String::new() });
        }
        out.extend(more);
        out.sort_by_key(|l| (l.source.map_or(usize::MAX, |s| s.0), l.target.map_or(usize::MAX, |s| s.0)));
        out
    }
}

pub fn links(app: &App, project: i64, source: &Seg, target: &Seg) -> Result<Vec<Link>> {
    Ok(of_project(app, &app.read(), project)?.links(source, target))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Termbase {
    pub id: i64,
    pub name: String,
    pub src: String,
    pub tgt: String,
    pub concepts: i64,
    pub projects: i64,
    pub sample: bool,
}
pub fn list(app: &App) -> Result<Vec<Termbase>> {
    Ok(app.read().prepare_cached("SELECT id,name,src,tgt,(SELECT COUNT(*) FROM concept WHERE termbase_id=termbase.id),(SELECT COUNT(*) FROM project_termbase WHERE termbase_id=termbase.id),sample FROM termbase ORDER BY name COLLATE NOCASE")?
        .query_map([], |r| Ok(Termbase { id: r.get(0)?, name: r.get(1)?, src: r.get(2)?, tgt: r.get(3)?, concepts: r.get(4)?, projects: r.get(5)?, sample: r.get(6)? }))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn create(app: &App, name: &str, src: &str, tgt: &str) -> Result<i64> {
    let c = app.db();
    c.execute("INSERT INTO termbase(name,src,tgt,created) VALUES(?,?,?,?)", params![name_of(name)?, language(src)?, language(tgt)?, now()])?;
    Ok(c.last_insert_rowid())
}
pub fn rename(app: &App, id: i64, name: &str) -> Result<()> {
    app.db().execute("UPDATE termbase SET name=? WHERE id=?", params![name_of(name)?, id])?;
    Ok(())
}
pub fn delete(app: &App, id: i64) -> Result<()> {
    app.db().execute("DELETE FROM termbase WHERE id=?", [id])?;
    changed(app, id);
    Ok(())
}
pub fn languages(app: &App, id: i64) -> Result<(String, String, String)> {
    app.read().query_row("SELECT src,tgt,name FROM termbase WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or_else(|| AppError::gone("term base"))
}

/// The heading a concept is filed under: no accents, no case.
fn head(c: &Concept, src: &str) -> String {
    let t = c.terms.iter().find(|t| primary(&t.lang).eq_ignore_ascii_case(primary(src)) && t.status != Status::Forbidden).or(c.terms.first());
    twinphrase_engine::words::bare(t.map_or("", |t| &t.text))
}
fn put(c: &Connection, base: i64, src: &str, x: &Concept) -> Result<i64> {
    let look: String = x.terms.iter().map(|t| fold(&t.text)).chain([fold(&x.definition), fold(&x.domain), fold(&x.note)]).collect::<Vec<_>>().join("\n");
    let id = (x.id > 0).then_some(x.id);
    c.prepare_cached("INSERT INTO concept(id,termbase_id,definition,domain,note,terms,head,look,changed) VALUES(?,?,?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET definition=excluded.definition,domain=excluded.domain,note=excluded.note,terms=excluded.terms,head=excluded.head,look=excluded.look,changed=excluded.changed")?
        .execute(params![id, base, x.definition.trim(), x.domain.trim(), x.note.trim(), serde_json::to_string(&x.terms)?, head(x, src), look, now()])?;
    Ok(id.unwrap_or_else(|| c.last_insert_rowid()))
}
pub fn save(app: &App, base: i64, mut x: Concept) -> Result<i64> {
    let (src, tgt, _) = languages(app, base)?;
    x.terms.iter_mut().for_each(|t| t.text = t.text.split_whitespace().collect::<Vec<_>>().join(" "));
    x.terms.retain(|t| !t.text.is_empty());
    let has = |l: &str| x.terms.iter().any(|t| primary(&t.lang).eq_ignore_ascii_case(primary(l)));
    if !has(&src) || !has(&tgt) {
        return Err(AppError::input("A term needs the source word and at least one translation.").hint("Fill in both languages. A translation may be a forbidden one."));
    }
    let id = put(&app.db(), base, &src, &x)?;
    changed(app, base);
    Ok(id)
}
pub fn delete_concepts(app: &App, base: i64, ids: &[i64]) -> Result<()> {
    let mut c = app.db();
    let t = c.transaction()?;
    for i in ids {
        t.execute("DELETE FROM concept WHERE id=? AND termbase_id=?", [*i, base])?;
    }
    t.commit()?;
    drop(c);
    changed(app, base);
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct Page {
    pub total: i64,
    /// First letters and how many concepts come before each.
    pub letters: Vec<(String, i64)>,
    pub concepts: Vec<Concept>,
}
pub fn page(app: &App, base: i64, query: &str, offset: i64, limit: i64) -> Result<Page> {
    let c = app.read();
    let q = fold(query.trim());
    let mut letters: Vec<(String, i64)> = vec![];
    let mut total = 0;
    let mut st = c.prepare_cached("SELECT substr(head,1,1),COUNT(*) FROM concept WHERE termbase_id=?1 AND instr(look,?2)>0 GROUP BY 1 ORDER BY 1")?;
    for r in st.query_map(params![base, q], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))? {
        let (l, n) = r?;
        letters.push((l.to_uppercase(), total));
        total += n;
    }
    let concepts = c.prepare_cached("SELECT id,terms,definition,domain,note FROM concept WHERE termbase_id=?1 AND instr(look,?2)>0 ORDER BY head,id LIMIT ?3 OFFSET ?4")?
        .query_map(params![base, q, limit.clamp(1, 500), offset.max(0)], |r| Ok(Concept { id: r.get(0)?, terms: serde_json::from_str(r.get_ref(1)?.as_str()?).unwrap_or_default(), definition: r.get(2)?, domain: r.get(3)?, note: r.get(4)? }))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(Page { total, letters, concepts })
}

#[derive(Debug, Serialize)]
pub struct Imported {
    pub added: usize,
    pub known: usize,
    pub skipped: usize,
}
pub fn import(app: &App, base: i64, path: &Path) -> Result<Imported> {
    let (src, tgt, _) = languages(app, base)?;
    let bytes = std::fs::read(path)?;
    let csv = path.extension().is_some_and(|e| ["csv", "tsv", "txt"].contains(&e.to_string_lossy().to_lowercase().as_str()));
    let list = if csv { terms::read_csv(&bytes, &src, &tgt)? } else { terms::read_tbx(&bytes)? };
    let mut c = app.db();
    let key = |x: &Concept| x.terms.iter().map(|t| (primary(&t.lang).to_lowercase(), t.text.clone(), t.status as u8)).collect::<std::collections::BTreeSet<_>>();
    let mut have: std::collections::HashSet<_> = load(&c, base)?.iter().map(key).collect();
    let t = c.transaction()?;
    let mut out = Imported { added: 0, known: 0, skipped: 0 };
    for x in list {
        let has = |l: &str| x.terms.iter().any(|t| primary(&t.lang).eq_ignore_ascii_case(primary(l)));
        if !has(&src) || !has(&tgt) {
            out.skipped += 1;
        } else if !have.insert(key(&x)) {
            out.known += 1;
        } else {
            put(&t, base, &src, &Concept { id: 0, ..x })?;
            out.added += 1;
        }
    }
    t.commit()?;
    drop(c);
    changed(app, base);
    if out.added + out.known == 0 {
        return Err(AppError::input(format!("This file has no terms in both {src} and {tgt}.")).hint("Import it into a term base with the languages of the file."));
    }
    Ok(out)
}
pub fn export(app: &App, base: i64, path: &Path) -> Result<usize> {
    let (src, tgt, _) = languages(app, base)?;
    let list = load(&app.read(), base)?;
    let csv = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"));
    // The languages of a CSV column are those of the term base, whatever the variant.
    let text = if csv {
        let same: Vec<Concept> = list.iter().cloned().map(|mut c| {
            for t in &mut c.terms {
                if primary(&t.lang).eq_ignore_ascii_case(primary(&src)) { t.lang.clone_from(&src) } else if primary(&t.lang).eq_ignore_ascii_case(primary(&tgt)) { t.lang.clone_from(&tgt) }
            }
            c
        }).collect();
        terms::write_csv(&same, &src, &tgt)
    } else {
        terms::write_tbx(&list)
    };
    super::files::write_whole(path, text.as_bytes())?;
    Ok(list.len())
}
