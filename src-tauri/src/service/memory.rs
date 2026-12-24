// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Translation memories.
use super::segments::{self, DRAFT, Edit, Outcome, Segment};
use super::{App, Job, lock, now};
use crate::error::{AppError, ErrorKind, Result};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, RwLock};
use twinphrase_engine::inline::{self, Seg, hash, plain};
use twinphrase_engine::tm::{Index, Piece, adapt_numbers, differences, score};
use twinphrase_engine::tmx::{self, fit_tags, stored};
use twinphrase_engine::words::fold;

type Shared = Arc<RwLock<Index>>;
/// The searchable form of each memory in use. Made when first needed.
#[derive(Default)]
pub struct Indexes(Mutex<HashMap<i64, Arc<Mutex<Option<Shared>>>>>);

impl Indexes {
    fn slot(&self, id: i64) -> Arc<Mutex<Option<Shared>>> {
        lock(&self.0).entry(id).or_default().clone()
    }
    pub fn forget(&self, id: i64) {
        lock(&self.0).remove(&id);
    }
    /// The index if it is there already.
    fn ready(&self, id: i64) -> Option<Shared> {
        lock(&self.slot(id)).clone()
    }
}

pub fn index(app: &App, id: i64) -> Result<Shared> {
    let slot = app.indexes.slot(id);
    let mut slot = lock(&slot);
    if let Some(i) = &*slot {
        return Ok(i.clone());
    }
    let mut x = Index::default();
    // A connection of its own: half a million rows would hold up everything else.
    let c = crate::db::connect(&app.dir.join("twinphrase.db"))?;
    let mut q = c.prepare("SELECT id,source FROM entry WHERE memory_id=?")?;
    let mut rows = q.query([id])?;
    while let Some(r) = rows.next()? {
        let seg: Seg = serde_json::from_str(r.get_ref(1)?.as_str().map_err(rusqlite::Error::from)?)?;
        x.add(r.get(0)?, &plain(&seg));
    }
    x.shrink();
    let x = Arc::new(RwLock::new(x));
    *slot = Some(x.clone());
    Ok(x)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub memory: i64,
    pub source: Seg,
    pub target: Seg,
    pub prev: i64,
    pub next: i64,
    pub changed: i64,
    pub by: String,
    pub note: String,
}
const COLUMNS: &str = "id,memory_id,source,target,prev,next,changed,by,note";
fn from_row(r: &Row) -> rusqlite::Result<Entry> {
    let seg = |i| -> rusqlite::Result<Seg> { Ok(serde_json::from_str(r.get_ref(i)?.as_str()?).unwrap_or_default()) };
    Ok(Entry { id: r.get(0)?, memory: r.get(1)?, source: seg(2)?, target: seg(3)?, prev: r.get(4)?, next: r.get(5)?, changed: r.get(6)?, by: r.get(7)?, note: r.get(8)? })
}
fn look(s: &Seg, t: &Seg) -> String {
    format!("{}\n{}", fold(&plain(s)).replace('\n', " "), fold(&plain(t)))
}
fn put(c: &Connection, e: &Entry) -> Result<()> {
    c.prepare_cached("INSERT OR REPLACE INTO entry(id,memory_id,source,target,look,hash,prev,next,changed,by,note) VALUES(?,?,?,?,?,?,?,?,?,?,?)")?
        .execute(params![e.id, e.memory, serde_json::to_string(&e.source)?, serde_json::to_string(&e.target)?, look(&e.source, &e.target), hash(&e.source), e.prev, e.next, e.changed, e.by, e.note])?;
    Ok(())
}
fn next_id(c: &Connection) -> Result<i64> {
    // `rowid` tables hand out the highest id again after a delete, which undo must not meet.
    let n: i64 = c.query_row("SELECT COALESCE(MAX(id),0) FROM entry", [], |r| r.get(0))?;
    let kept: i64 = crate::db::setting(c, "last entry")?.and_then(|s| s.parse().ok()).unwrap_or(0);
    let id = n.max(kept) + 1;
    crate::db::set_setting(c, "last entry", Some(&id.to_string()))?;
    Ok(id)
}

/// An entry to store when a segment is confirmed.
pub struct NewEntry {
    memory: i64,
    source: Seg,
    target: Seg,
    around: (i64, i64),
    by: String,
}
/// What happened to one row, for undo.
pub struct Written {
    before: Option<Entry>,
    after: Entry,
}

pub fn entries_for(c: &Connection, project: i64, s: &Segment, target: &Seg, around: (i64, i64), by: &str) -> Result<Vec<NewEntry>> {
    let ids: Vec<i64> = c.prepare_cached("SELECT memory_id FROM project_memory WHERE project_id=? AND writes=1")?.query_map([project], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let (source, target) = stored(&s.source, target);
    Ok(ids.into_iter().map(|memory| NewEntry { memory, source: source.clone(), target: target.clone(), around, by: by.into() }).collect())
}

/// Stores entries.
pub fn write(c: &Connection, list: Vec<NewEntry>) -> Result<Vec<Written>> {
    let mut out = vec![];
    if list.is_empty() {
        return Ok(out);
    }
    for n in list {
        let near: Vec<Entry> = c.prepare_cached(&format!("SELECT {COLUMNS} FROM entry WHERE memory_id=? AND hash=?"))?.query_map(params![n.memory, hash(&n.source)], from_row)?.collect::<rusqlite::Result<_>>()?;
        // The same sentence in the same place is corrected; elsewhere it may differ.
        let old = near.iter().find(|e| e.source == n.source && (e.prev, e.next) == n.around).or_else(|| near.iter().find(|e| e.source == n.source && e.target == n.target)).cloned();
        let after = Entry { id: match &old { Some(o) => o.id, None => next_id(c)? }, memory: n.memory, source: n.source, target: n.target, prev: n.around.0, next: n.around.1, changed: now(), by: n.by, note: old.as_ref().map(|o| o.note.clone()).unwrap_or_default() };
        put(c, &after)?;
        out.push(Written { before: old, after });
    }
    Ok(out)
}

pub fn replay(c: &Connection, list: &[Written], again: bool) -> Result<()> {
    for w in list {
        match (again, &w.before) {
            (true, _) => put(c, &w.after)?,
            (false, Some(b)) => put(c, b)?,
            (false, None) => {
                c.execute("DELETE FROM entry WHERE id=?", [w.after.id])?;
            }
        }
    }
    Ok(())
}
pub fn index_written(app: &App, list: &[Written], undone: bool) {
    for w in list {
        if let Some(x) = app.indexes.ready(w.after.memory) {
            let mut x = x.write().unwrap_or_else(|e| e.into_inner());
            match (&w.before, undone) {
                (None, true) => x.remove(w.after.id),
                _ => x.add(w.after.id, &plain(&w.after.source)),
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub id: i64,
    pub name: String,
    pub src: String,
    pub tgt: String,
    pub entries: i64,
    pub projects: i64,
    pub sample: bool,
}
pub fn list(app: &App) -> Result<Vec<Memory>> {
    let c = app.read();
    Ok(c.prepare_cached("SELECT id,name,src,tgt,(SELECT COUNT(*) FROM entry WHERE memory_id=memory.id),(SELECT COUNT(*) FROM project_memory WHERE memory_id=memory.id),sample FROM memory ORDER BY name COLLATE NOCASE")?
        .query_map([], |r| Ok(Memory { id: r.get(0)?, name: r.get(1)?, src: r.get(2)?, tgt: r.get(3)?, entries: r.get(4)?, projects: r.get(5)?, sample: r.get(6)? }))?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn name_of(s: &str) -> Result<String> {
    let s = s.trim();
    if s.is_empty() {
        return Err(AppError::input("Give it a name first."));
    }
    Ok(s.chars().filter(|c| !c.is_control()).take(200).collect())
}
pub fn language(s: &str) -> Result<String> {
    let s = s.trim().replace('_', "-");
    let ok = (2..=20).contains(&s.len()) && s.split('-').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric()));
    if ok { Ok(s) } else { Err(AppError::input("Choose a language first.")) }
}
pub fn create(app: &App, name: &str, src: &str, tgt: &str) -> Result<i64> {
    let c = app.db();
    c.execute("INSERT INTO memory(name,src,tgt,created) VALUES(?,?,?,?)", params![name_of(name)?, language(src)?, language(tgt)?, now()])?;
    Ok(c.last_insert_rowid())
}
pub fn rename(app: &App, id: i64, name: &str) -> Result<()> {
    app.db().execute("UPDATE memory SET name=? WHERE id=?", params![name_of(name)?, id])?;
    Ok(())
}
pub fn delete(app: &App, id: i64) -> Result<()> {
    let mut c = app.db();
    let t = c.transaction()?;
    t.execute("DELETE FROM entry WHERE memory_id=?", [id])?;
    t.execute("DELETE FROM memory WHERE id=?", [id])?;
    t.commit()?;
    app.indexes.forget(id);
    Ok(())
}

pub fn languages(app: &App, id: i64) -> Result<(String, String, String)> {
    app.read().query_row("SELECT src,tgt,name FROM memory WHERE id=?", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional()?.ok_or_else(|| AppError::gone("memory"))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Imported {
    pub added: u64,
    pub known: u64,
}
pub fn import(app: &App, id: i64, path: &Path, job: &Job) -> Result<Imported> {
    let (src, tgt, _) = languages(app, id)?;
    let size = std::fs::metadata(path)?.len() as usize;
    let mut out = Imported { added: 0, known: 0 };
    let mut batch: Vec<Entry> = vec![];
    let count = Counted { file: std::fs::File::open(path)?, read: Arc::default() };
    let read = count.read.clone();
    let mut problem: Option<AppError> = None;
    let store = |batch: &mut Vec<Entry>, out: &mut Imported| -> Result<()> {
        // Short transactions, so that work in the editor goes on during a long import.
        let mut c = app.db();
        let t = c.transaction()?;
        let mut next = next_id(&t)?;
        for mut e in batch.drain(..) {
            let (s, g) = (serde_json::to_string(&e.source)?, serde_json::to_string(&e.target)?);
            let known = t.prepare_cached("SELECT 1 FROM entry WHERE memory_id=? AND hash=? AND source=? AND target=?")?.exists(params![id, hash(&e.source), s, g])?;
            if known {
                out.known += 1;
                continue;
            }
            e.id = next;
            next += 1;
            put(&t, &e)?;
            out.added += 1;
        }
        crate::db::set_setting(&t, "last entry", Some(&next.to_string()))?;
        t.commit()?;
        Ok(())
    };
    let result = tmx::read(count, &src, &tgt, &mut |e| {
        batch.push(Entry { id: 0, memory: id, source: e.source, target: e.target, prev: 0, next: 0, changed: e.changed.unwrap_or_else(now), by: e.by, note: e.note });
        if batch.len() >= 4000 {
            let step = store(&mut batch, &mut out).and_then(|()| job.step(read.load(std::sync::atomic::Ordering::Relaxed) as usize, size));
            if let Err(e) = step {
                problem = Some(e);
                return Ok(false);
            }
        }
        Ok(true)
    });
    app.indexes.forget(id);
    if let Some(p) = problem {
        return Err(if p.kind == ErrorKind::Cancelled { AppError::new(ErrorKind::Cancelled, format!("Import stopped. {} units were added.", out.added)) } else { p });
    }
    result?;
    store(&mut batch, &mut out)?;
    if out.added + out.known == 0 {
        let found = tmx::languages(std::fs::File::open(path)?)?;
        return Err(AppError::input(format!("This file has nothing for {src} to {tgt}.")).hint(format!("It holds: {}. Import it into a memory with those languages.", found.join(", "))));
    }
    Ok(out)
}
struct Counted {
    file: std::fs::File,
    read: Arc<std::sync::atomic::AtomicU64>,
}
impl std::io::Read for Counted {
    fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
        let n = self.file.read(b)?;
        self.read.fetch_add(n as u64, std::sync::atomic::Ordering::Relaxed);
        Ok(n)
    }
}

pub fn export(app: &App, id: i64, path: &Path, job: &Job) -> Result<u64> {
    let (src, tgt, _) = languages(app, id)?;
    let c = crate::db::connect(&app.dir.join("twinphrase.db"))?;
    let total: i64 = c.query_row("SELECT COUNT(*) FROM entry WHERE memory_id=?", [id], |r| r.get(0))?;
    let part = super::files::part_name(path);
    let mut w = tmx::Writer::new(std::io::BufWriter::new(std::fs::File::create(&part)?), &src, &tgt)?;
    let mut n = 0;
    let mut go = || -> Result<()> {
        let mut q = c.prepare(&format!("SELECT {COLUMNS} FROM entry WHERE memory_id=? ORDER BY id"))?;
        let mut rows = q.query([id])?;
        while let Some(r) = rows.next()? {
            let e = from_row(r)?;
            w.add(&tmx::Entry { source: e.source, target: e.target, changed: Some(e.changed), by: e.by, note: e.note })?;
            n += 1;
            if n % 5000 == 0 {
                job.step(n as usize, total as usize)?;
            }
        }
        Ok(())
    };
    let done = go();
    let ended = w.finish().map(|_| ()).map_err(AppError::from);
    if let Err(e) = done.and(ended) {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, path)?;
    Ok(n)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub entry: i64,
    pub memory: String,
    /// 101 is the same sentence in the same place.
    pub score: u8,
    pub source: Seg,
    pub target: Seg,
    pub diff: Vec<Piece>,
    pub changed: i64,
    pub by: String,
    /// Only numbers differed, and they were swapped in the translation.
    pub numbers: bool,
}

/// The memories of a project: (id, name, penalty).
pub fn of_project(c: &Connection, project: i64) -> Result<Vec<(i64, String, i64)>> {
    Ok(c.prepare_cached("SELECT m.id,m.name,p.penalty FROM project_memory p JOIN memory m ON m.id=p.memory_id WHERE p.project_id=? ORDER BY p.writes DESC,m.name")?
        .query_map([project], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?)
}

pub fn find(app: &App, c: &Connection, memories: &[(i64, String, i64)], source: &Seg, around: (i64, i64), least: u8, max: usize) -> Result<Vec<Match>> {
    let text = plain(source);
    let text = text.trim();
    let mut out: Vec<Match> = vec![];
    for (id, name, penalty) in memories {
        let x = index(app, *id)?;
        let hits = x.read().unwrap_or_else(|e| e.into_inner()).find(text, f32::from(least) / 100.0, max * 2);
        for h in hits {
            let Some(e) = c.prepare_cached(&format!("SELECT {COLUMNS} FROM entry WHERE id=?"))?.query_row([h.id], from_row).optional()? else { continue };
            let mut s = score(source, &e.source);
            let mut target = fit_tags(source, &e.source, &e.target);
            let mut numbers = false;
            if s == 100 && around != (0, 0) && (e.prev, e.next) == around {
                s = 101;
            }
            if s < 99 && inline::tags(source).is_empty() && let Some(t) = adapt_numbers(text, &plain(&e.source), &plain(&e.target)) {
                target = inline::text(t);
                s = 99;
                numbers = true;
            }
            let s = s.saturating_sub(*penalty as u8);
            if s < least {
                continue;
            }
            let diff = if s >= 100 { vec![] } else { differences(&plain(&e.source), text) };
            out.push(Match { entry: e.id, memory: name.clone(), score: s, source: e.source, target, diff, changed: e.changed, by: e.by, numbers });
        }
    }
    out.sort_by(|a, b| b.score.cmp(&a.score).then(b.changed.cmp(&a.changed)));
    let mut seen = std::collections::HashSet::new();
    out.retain(|m| seen.insert((m.target.clone(), plain(&m.source))));
    out.truncate(max);
    Ok(out)
}

pub fn matches(app: &App, segment: i64) -> Result<Vec<Match>> {
    let least = app.settings()?.least_match.clamp(30, 100);
    let c = app.read();
    let s = segments::get(&c, segment)?;
    let project = segments::project_of(&c, s.file)?;
    find(app, &c, &of_project(&c, project)?, &s.source, segments::neighbours(&c, &s)?, least, 8)
}

/// Loads a project's memories before they are asked for.
pub fn warm(app: &App, project: i64) -> Result<()> {
    let list = of_project(&app.read(), project)?;
    list.into_iter().try_for_each(|m| index(app, m.0).map(|_| ()))
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row1 {
    pub id: i64,
    pub memory: String,
    pub source: Seg,
    pub target: Seg,
    pub changed: i64,
    pub by: String,
    pub note: String,
}
/// Looks for a stretch of text in both languages, or lists the newest entries.
pub fn search(app: &App, memories: &[i64], query: &str, side: &str, offset: i64, limit: i64) -> Result<Vec<Row1>> {
    let q = fold(query.trim());
    let c = crate::db::connect(&app.dir.join("twinphrase.db"))?;
    let ids = memories.iter().map(i64::to_string).collect::<Vec<_>>().join(",");
    let part = match side {
        "source" => "substr(look,1,instr(look,char(10)))",
        "target" => "substr(look,instr(look,char(10)))",
        _ => "look",
    };
    // Every word must be there; words in quotes must stand together.
    let mut needles: Vec<String> = vec![];
    for (i, p) in q.split('"').enumerate() {
        if i % 2 == 1 { needles.push(p.into()) } else { needles.extend(p.split_whitespace().map(Into::into)) }
    }
    needles.retain(|n| !n.is_empty());
    let test: String = (0..needles.len()).map(|i| format!(" AND instr({part},?{})>0", i + 3)).collect();
    // The plus and CROSS JOIN make SQLite walk from the newest entry and stop early. By the index
    // of the memory it would read and sort every entry first.
    let sql = format!("SELECT e.id,m.name,e.source,e.target,e.changed,e.by,e.note FROM entry e CROSS JOIN memory m ON m.id=e.memory_id WHERE +e.memory_id IN ({ids}){test} ORDER BY e.id DESC LIMIT ?1 OFFSET ?2");
    let mut args: Vec<Box<dyn rusqlite::ToSql>> = vec![Box::new(limit.clamp(1, 500)), Box::new(offset.max(0))];
    args.extend(needles.into_iter().map(|n| Box::new(n) as Box<dyn rusqlite::ToSql>));
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map(rusqlite::params_from_iter(args), |r| {
        let seg = |i| -> rusqlite::Result<Seg> { Ok(serde_json::from_str(r.get_ref(i)?.as_str()?).unwrap_or_default()) };
        Ok(Row1 { id: r.get(0)?, memory: r.get(1)?, source: seg(2)?, target: seg(3)?, changed: r.get(4)?, by: r.get(5)?, note: r.get(6)? })
    })?.collect::<rusqlite::Result<_>>()?;
    Ok(rows)
}

pub fn edit_entry(app: &App, id: i64, target: Seg) -> Result<()> {
    let c = app.db();
    let e = c.query_row(&format!("SELECT {COLUMNS} FROM entry WHERE id=?"), [id], from_row).optional()?.ok_or_else(|| AppError::gone("entry"))?;
    if inline::is_blank(&target) {
        return Err(AppError::input("An entry needs a translation.").hint("Delete the entry if it is not wanted."));
    }
    put(&c, &Entry { target, changed: now(), ..e })
}
pub fn delete_entries(app: &App, ids: &[i64]) -> Result<()> {
    let mut c = app.db();
    let t = c.transaction()?;
    for id in ids {
        let m: Option<i64> = t.query_row("DELETE FROM entry WHERE id=? RETURNING memory_id", [id], |r| r.get(0)).optional()?;
        if let Some(x) = m.and_then(|m| app.indexes.ready(m)) {
            x.write().unwrap_or_else(|e| e.into_inner()).remove(*id);
        }
    }
    t.commit()?;
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fill {
    pub least: u8,
    pub confirm_exact: bool,
    pub replace_drafts: bool,
    pub mt: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Filled {
    pub outcome: Outcome,
    pub from_memory: usize,
    pub from_mt: usize,
    pub left: usize,
}

/// Fills empty segments from the memories of the project. Machine translation, if asked for,
/// follows for what is left.
pub fn fill(app: &App, project: i64, file: Option<i64>, o: &Fill, job: &Job) -> Result<(Filled, Vec<Segment>)> {
    let author = app.settings()?.author;
    let c = crate::db::connect(&app.dir.join("twinphrase.db"))?;
    let memories = of_project(&c, project)?;
    let files: Vec<i64> = match file {
        Some(f) => vec![f],
        None => c.prepare("SELECT id FROM file WHERE project_id=? AND newer IS NULL ORDER BY id")?.query_map([project], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?,
    };
    let mut todo = vec![];
    for f in files {
        let all = segments::of_file(&c, f)?;
        for (i, s) in all.iter().enumerate() {
            if !s.locked && (s.status == segments::NEW || (o.replace_drafts && s.status == DRAFT)) {
                let around = (if i > 0 { all[i - 1].hash } else { 0 }, all.get(i + 1).map_or(0, |n| n.hash));
                todo.push((s.clone(), around));
            }
        }
    }
    let total = todo.len();
    let mut e = Edit::new("Fill from memory");
    let (mut left, mut entries) = (vec![], vec![]);
    let least = o.least.clamp(50, 101);
    for (i, (s, around)) in todo.into_iter().enumerate() {
        if i % 20 == 0 {
            job.step(i, total)?;
        }
        match find(app, &c, &memories, &s.source, around, least.min(100), 2)?.into_iter().find(|m| m.score >= least) {
            Some(m) => {
                let exact = m.score >= 100 && o.confirm_exact;
                if exact {
                    entries.extend(entries_for(&c, project, &s, &m.target, around, &author)?);
                }
                let new = Segment { target: m.target, status: if exact { segments::CONFIRMED } else { DRAFT }, origin: "tm".into(), score: i64::from(m.score), ..s.clone() };
                e.swap(s, new);
            }
            None => left.push(s),
        }
    }
    let from_memory = e.len();
    // The screen reloads the file afterwards, so the changes need not travel.
    let mut outcome = e.save(app, project, file, entries)?;
    outcome.changed.clear();
    Ok((Filled { outcome, from_memory, from_mt: 0, left: left.len() }, left))
}

#[derive(Debug, Serialize)]
pub struct Added {
    pub added: usize,
}
/// Adds pairs that the user looked through.
pub fn add_pairs(app: &App, id: i64, pairs: Vec<super::pairing::Pair>) -> Result<Added> {
    languages(app, id)?;
    let by = app.settings()?.author;
    let list = pairs.into_iter().filter(|p| !inline::is_blank(&p.source) && !inline::is_blank(&p.target)).map(|p| {
        let (source, target) = twinphrase_engine::tmx::stored(&p.source, &p.target);
        NewEntry { memory: id, source, target, around: (0, 0), by: by.clone() }
    }).collect();
    let mut c = app.db();
    let t = c.transaction()?;
    let written = write(&t, list)?;
    t.commit()?;
    drop(c);
    index_written(app, &written, false);
    Ok(Added { added: written.len() })
}

/// Adds plain sentence pairs, as the sample does.
pub fn add_plain(app: &App, id: i64, pairs: &[(String, String)]) -> Result<()> {
    let mut c = app.db();
    let t = c.transaction()?;
    for (s, g) in pairs {
        let e = Entry { id: next_id(&t)?, memory: id, source: inline::text(s.clone()), target: inline::text(g.clone()), prev: 0, next: 0, changed: now(), by: "Velora (sample)".into(), note: String::new() };
        put(&t, &e)?;
    }
    t.commit()?;
    drop(c);
    app.indexes.forget(id);
    Ok(())
}
