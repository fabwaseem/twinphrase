// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Segments: loading, editing, confirming, splitting, joining, and undoing all of it.
use super::memory::{self, NewEntry};
use super::{App, lock, now};
use crate::error::{AppError, Result};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use twinphrase_engine::inline::{self, Inline, Seg, TagInfo};
use twinphrase_engine::tmx::fit_tags;

pub const NEW: i64 = 0;
pub const DRAFT: i64 = 1;
pub const CONFIRMED: i64 = 2;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub id: i64,
    #[serde(skip)]
    pub file: i64,
    pub unit: i64,
    pub sub: i64,
    pub source: Seg,
    pub target: Seg,
    pub status: i64,
    /// Where the translation came from: `file`, `tm`, `mt`, `same`, `you`, or nothing.
    pub origin: String,
    pub score: i64,
    #[serde(skip)]
    pub pre: String,
    #[serde(skip)]
    pub post: String,
    #[serde(skip)]
    pub hash: i64,
    pub locked: bool,
    pub comment: String,
    pub changed: i64,
    pub words: i64,
}

pub fn words(s: &Seg) -> i64 {
    twinphrase_engine::words::count(&inline::plain(s)) as i64
}

pub const COLUMNS: &str = "id,file_id,unit,sub,source,target,status,origin,score,pre,post,hash,locked,comment,changed,words";

fn json<T: serde::de::DeserializeOwned>(r: &Row, i: usize) -> rusqlite::Result<T> {
    let s = r.get_ref(i)?.as_str().map_err(rusqlite::Error::from)?;
    serde_json::from_str(s).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(i, rusqlite::types::Type::Text, Box::new(e))
    })
}
pub fn from_row(r: &Row) -> rusqlite::Result<Segment> {
    Ok(Segment {
        id: r.get(0)?,
        file: r.get(1)?,
        unit: r.get(2)?,
        sub: r.get(3)?,
        source: json(r, 4)?,
        target: json(r, 5)?,
        status: r.get(6)?,
        origin: r.get(7)?,
        score: r.get(8)?,
        pre: r.get(9)?,
        post: r.get(10)?,
        hash: r.get(11)?,
        locked: r.get(12)?,
        comment: r.get(13)?,
        changed: r.get(14)?,
        words: r.get(15)?,
    })
}
pub fn get(c: &Connection, id: i64) -> Result<Segment> {
    c.prepare_cached(&format!("SELECT {COLUMNS} FROM segment WHERE id=?"))?
        .query_row([id], from_row)
        .optional()?
        .ok_or_else(|| AppError::gone("segment"))
}
pub fn of_file(c: &Connection, file: i64) -> Result<Vec<Segment>> {
    Ok(c.prepare_cached(&format!(
        "SELECT {COLUMNS} FROM segment WHERE file_id=? ORDER BY unit,sub"
    ))?
    .query_map([file], from_row)?
    .collect::<rusqlite::Result<_>>()?)
}
pub fn put(c: &Connection, s: &Segment) -> Result<()> {
    c.prepare_cached(&format!(
        "INSERT INTO segment({COLUMNS}) VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)
         ON CONFLICT(id) DO UPDATE SET unit=excluded.unit,sub=excluded.sub,source=excluded.source,target=excluded.target,status=excluded.status,
         origin=excluded.origin,score=excluded.score,pre=excluded.pre,post=excluded.post,hash=excluded.hash,comment=excluded.comment,changed=excluded.changed,words=excluded.words"
    ))?
    .execute(params![
        s.id, s.file, s.unit, s.sub, serde_json::to_string(&s.source)?, serde_json::to_string(&s.target)?, s.status, s.origin,
        s.score, s.pre, s.post, s.hash, s.locked, s.comment, s.changed, s.words
    ])?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitInfo {
    pub idx: i64,
    pub key: String,
    pub tags: Vec<TagInfo>,
    pub note: String,
    pub max_len: Option<i64>,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    pub segments: Vec<Segment>,
    pub units: Vec<UnitInfo>,
    /// Segments whose source occurs more than once in this file.
    pub repeated: Vec<i64>,
    /// What changed since the last version of the file, by segment.
    pub was: HashMap<i64, super::revision::Was>,
}

pub fn load(app: &App, file: i64) -> Result<Loaded> {
    let c = app.read();
    let segments = of_file(&c, file)?;
    let units = c
        .prepare_cached("SELECT idx,key,tags,note,max_len FROM unit WHERE file_id=? ORDER BY idx")?
        .query_map([file], |r| {
            Ok(UnitInfo {
                idx: r.get(0)?,
                key: r.get(1)?,
                tags: json(r, 2)?,
                note: r.get(3)?,
                max_len: r.get(4)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    let mut n: HashMap<i64, u32> = HashMap::new();
    segments.iter().for_each(|s| *n.entry(s.hash).or_default() += 1);
    let repeated = segments.iter().filter(|s| n[&s.hash] > 1).map(|s| s.id).collect();
    let was = super::revision::was(&c, file)?;
    Ok(Loaded { segments, units, repeated, was })
}

/// One change that can be taken back.
#[derive(Default)]
pub struct Change {
    pub label: String,
    before: Vec<Segment>,
    after: Vec<Segment>,
    entries: Vec<memory::Written>,
}
impl Change {
    fn typing(&self) -> bool {
        self.label == "Edit" && self.after.len() == 1 && self.entries.is_empty()
    }
}
#[derive(Default)]
pub struct History {
    undo: Vec<Change>,
    redo: Vec<Change>,
}

/// What the screen has to update after a change.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub changed: Vec<Segment>,
    pub removed: Vec<i64>,
    /// The number of segments this touched in other files.
    pub elsewhere: usize,
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub file: Option<i64>,
}

/// Collects edits, then writes and remembers them together.
pub struct Edit {
    change: Change,
}
impl Edit {
    pub fn new(label: impl Into<String>) -> Self {
        Self { change: Change { label: label.into(), ..Change::default() } }
    }
    pub fn swap(&mut self, before: Segment, mut after: Segment) {
        after.changed = now();
        self.change.before.push(before);
        self.change.after.push(after);
    }
    pub fn len(&self) -> usize {
        self.change.after.len()
    }
    pub fn is_empty(&self) -> bool {
        self.change.after.is_empty() && self.change.before.is_empty()
    }
    pub fn save(mut self, app: &App, project: i64, file: Option<i64>, entries: Vec<NewEntry>) -> Result<Outcome> {
        if self.is_empty() && entries.is_empty() {
            return Ok(Outcome { file, ..outcome(app, project) });
        }
        let mut c = app.db();
        let t = c.transaction()?;
        write(&t, &self.change.before, &self.change.after)?;
        let written = memory::write(&t, entries)?;
        t.commit()?;
        drop(c);
        memory::index_written(app, &written, false);
        self.change.entries = written;
        let mut out = Outcome { file, ..Outcome::default() };
        split_by_file(&self.change.after, file, &mut out);
        out.removed = self.change.before.iter().map(|b| b.id).filter(|i| !self.change.after.iter().any(|a| a.id == *i)).collect();
        let mut h = lock(&app.history);
        let h = h.entry(project).or_default();
        h.redo.clear();
        // Typing in one segment is one step back, not one for every pause.
        match h.undo.last_mut() {
            Some(l) if l.typing() && self.change.typing() && l.after[0].id == self.change.after[0].id && self.change.after[0].changed - l.after[0].changed < 60_000 => l.after = self.change.after,
            _ => h.undo.push(self.change),
        }
        if h.undo.len() > 200 {
            h.undo.remove(0);
        }
        out.undo = h.undo.last().map(|c| c.label.clone());
        Ok(out)
    }
}

fn split_by_file(list: &[Segment], file: Option<i64>, out: &mut Outcome) {
    for s in list {
        if file.is_none_or(|f| f == s.file) {
            out.changed.push(s.clone());
        } else {
            out.elsewhere += 1;
        }
    }
}

fn write(c: &Connection, before: &[Segment], after: &[Segment]) -> Result<()> {
    for b in before.iter().filter(|b| !after.iter().any(|a| a.id == b.id)) {
        c.execute("DELETE FROM segment WHERE id=?", [b.id])?;
    }
    after.iter().try_for_each(|a| put(c, a))
}

pub fn outcome(app: &App, project: i64) -> Outcome {
    let h = lock(&app.history);
    let h = h.get(&project);
    Outcome {
        undo: h.and_then(|h| h.undo.last()).map(|c| c.label.clone()),
        redo: h.and_then(|h| h.redo.last()).map(|c| c.label.clone()),
        ..Outcome::default()
    }
}

/// Undo, or redo if `again`.
pub fn undo(app: &App, project: i64, again: bool) -> Result<Outcome> {
    let mut all = lock(&app.history);
    let h = all.entry(project).or_default();
    let Some(ch) = (if again { h.redo.pop() } else { h.undo.pop() }) else {
        return Ok(Outcome::default());
    };
    let (from, to) = if again { (&ch.before, &ch.after) } else { (&ch.after, &ch.before) };
    let mut c = app.db();
    let t = c.transaction()?;
    write(&t, from, to)?;
    memory::replay(&t, &ch.entries, again)?;
    t.commit()?;
    drop(c);
    memory::index_written(app, &ch.entries, !again);
    let file = to.first().or(from.first()).map(|s| s.file);
    let mut out = Outcome { file, ..Outcome::default() };
    split_by_file(to, file, &mut out);
    out.removed = from.iter().map(|b| b.id).filter(|i| !to.iter().any(|a| a.id == *i)).collect();
    if again { h.undo.push(ch) } else { h.redo.push(ch) }
    out.undo = h.undo.last().map(|c| c.label.clone());
    out.redo = h.redo.last().map(|c| c.label.clone());
    Ok(out)
}

pub fn project_of(c: &Connection, file: i64) -> Result<i64> {
    c.query_row("SELECT project_id FROM file WHERE id=?", [file], |r| r.get(0))
        .optional()?
        .ok_or_else(|| AppError::gone("file"))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Save {
    pub id: i64,
    pub target: Seg,
    /// Set when a match or machine translation was put in.
    pub origin: Option<String>,
    pub score: Option<i64>,
    pub confirm: bool,
}

fn open(s: &Segment) -> Result<()> {
    if s.locked {
        return Err(AppError::input("This segment is locked in the original file.").hint("Ask your client to unlock it if it needs to change."));
    }
    Ok(())
}

/// Text without control characters, tidied.
pub(super) fn clean(t: Seg) -> Seg {
    inline::tidy(t.into_iter().map(|i| match i {
        Inline::Text(t) => Inline::Text(t.chars().filter(|c| *c == '\n' || *c == '\t' || !c.is_control()).collect()),
        i => i,
    }).collect())
}

fn changed_origin(old: &Segment, new: &Save, target: &Seg) -> (String, i64) {
    match &new.origin {
        Some(o) => (o.clone(), new.score.unwrap_or(0)),
        None if *target == old.target => (old.origin.clone(), old.score),
        // Machine translation stays marked after editing, so that it can always be found.
        None if old.origin.starts_with("mt") => ("mt edited".into(), 0),
        None => ("you".into(), 0),
    }
}

pub fn save(app: &App, s: Save) -> Result<Outcome> {
    let settings = app.settings()?;
    let (old, project, around) = {
        let c = app.db();
        let old = get(&c, s.id)?;
        let p = project_of(&c, old.file)?;
        (old.clone(), p, neighbours(&c, &old)?)
    };
    open(&old)?;
    let target = clean(s.target.clone());
    let blank = inline::is_blank(&target) && inline::tags(&target).is_empty();
    if s.confirm && blank {
        return Err(AppError::input("There is nothing to confirm yet.").hint("Type a translation first, or copy the source with Ctrl+Insert."));
    }
    let (origin, score) = changed_origin(&old, &s, &target);
    let status = if s.confirm {
        CONFIRMED
    } else if blank {
        NEW
    } else if target == old.target && s.origin.is_none() {
        old.status
    } else {
        DRAFT
    };
    let new = Segment { target: if blank { vec![] } else { target.clone() }, status, origin: if blank { String::new() } else { origin }, score, ..old.clone() };
    if new == old && !s.confirm {
        return Ok(Outcome { file: Some(old.file), ..outcome(app, project) });
    }
    let mut e = Edit::new(if s.confirm { "Confirm" } else { "Edit" });
    let file = old.file;
    let mut entries = vec![];
    if s.confirm {
        let c = app.db();
        entries = memory::entries_for(&c, project, &old, &target, around, &settings.author)?;
        if settings.propagate {
            propagate(&c, project, &old, &target, &mut e)?;
        }
    }
    e.swap(old, new);
    e.save(app, project, Some(file), entries)
}

/// Hashes of the sentences before and after, which tell apart a sentence used in two places.
pub fn neighbours(c: &Connection, s: &Segment) -> Result<(i64, i64)> {
    let one = |sql: &str| -> Result<i64> { Ok(c.prepare_cached(sql)?.query_row(params![s.file, s.unit, s.sub], |r| r.get(0)).optional()?.unwrap_or(0)) };
    Ok((
        one("SELECT hash FROM segment WHERE file_id=?1 AND (unit,sub)<(?2,?3) ORDER BY unit DESC,sub DESC LIMIT 1")?,
        one("SELECT hash FROM segment WHERE file_id=?1 AND (unit,sub)>(?2,?3) ORDER BY unit,sub LIMIT 1")?,
    ))
}

/// Gives the same translation to the same sentence elsewhere, as a draft.
fn propagate(c: &Connection, project: i64, from: &Segment, target: &Seg, e: &mut Edit) -> Result<()> {
    let list: Vec<Segment> = c
        .prepare_cached(&format!("SELECT {COLUMNS} FROM segment WHERE hash=? AND id<>? AND status<>2 AND locked=0 AND file_id IN (SELECT id FROM file WHERE project_id=? AND newer IS NULL)"))?
        .query_map(params![from.hash, from.id, project], from_row)?
        .collect::<rusqlite::Result<_>>()?;
    for s in list {
        if inline::plain(&s.source) != inline::plain(&from.source) || !(s.status == NEW || s.origin == "same") {
            continue;
        }
        let (stored_source, stored_target) = twinphrase_engine::tmx::stored(&from.source, target);
        let new = Segment { target: fit_tags(&s.source, &stored_source, &stored_target), status: DRAFT, origin: "same".into(), score: 100, ..s.clone() };
        if new != s {
            e.swap(s, new);
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bulk {
    CopySource,
    Clear,
    Confirm,
    Unconfirm,
}

pub fn bulk(app: &App, ids: Vec<i64>, what: Bulk) -> Result<Outcome> {
    let settings = app.settings()?;
    let mut e = Edit::new(match what {
        Bulk::CopySource => "Copy source",
        Bulk::Clear => "Clear translation",
        Bulk::Confirm => "Confirm",
        Bulk::Unconfirm => "Mark as draft",
    });
    let mut entries = vec![];
    let (mut project, mut file) = (0, None);
    {
        let c = app.db();
        for id in ids {
            let s = get(&c, id)?;
            project = project_of(&c, s.file)?;
            file = Some(s.file);
            if s.locked {
                continue;
            }
            let mut n = s.clone();
            match what {
                Bulk::CopySource => {
                    n.target = s.source.clone();
                    n.status = DRAFT;
                    n.origin = "you".into();
                    n.score = 0;
                }
                Bulk::Clear => {
                    n.target = vec![];
                    n.status = NEW;
                    n.origin = String::new();
                    n.score = 0;
                }
                Bulk::Confirm if !s.target.is_empty() => {
                    n.status = CONFIRMED;
                    entries.extend(memory::entries_for(&c, project, &s, &s.target, neighbours(&c, &s)?, &settings.author)?);
                }
                Bulk::Unconfirm if s.status == CONFIRMED => n.status = DRAFT,
                _ => {}
            }
            if n != s {
                e.swap(s, n);
            }
        }
    }
    e.save(app, project, file, entries)
}

pub fn comment(app: &App, id: i64, text: &str) -> Result<Outcome> {
    let c = app.db();
    let s = get(&c, id)?;
    let p = project_of(&c, s.file)?;
    drop(c);
    let mut e = Edit::new("Comment");
    let file = s.file;
    e.swap(s.clone(), Segment { comment: text.trim().into(), ..s });
    e.save(app, p, Some(file), vec![])
}

fn same_unit(c: &Connection, s: &Segment) -> Result<Vec<Segment>> {
    Ok(c.prepare_cached(&format!("SELECT {COLUMNS} FROM segment WHERE file_id=? AND unit=? ORDER BY sub"))?
        .query_map([s.file, s.unit], from_row)?
        .collect::<rusqlite::Result<_>>()?)
}
pub fn next_id(c: &Connection) -> Result<i64> {
    // Ids of removed segments may still be in the history, so they are never used again.
    let n: i64 = c.query_row("SELECT COALESCE(MAX(id),0) FROM segment", [], |r| r.get(0))?;
    let kept: i64 = crate::db::setting(c, "last segment")?.and_then(|s| s.parse().ok()).unwrap_or(0);
    let id = n.max(kept) + 1;
    crate::db::set_setting(c, "last segment", Some(&id.to_string()))?;
    Ok(id)
}

/// Cuts a segment in two at a position in its source. The translation goes with the first part
/// unless a position in it is given too.
pub fn split(app: &App, id: i64, at: usize, target_at: Option<usize>) -> Result<Outcome> {
    let c = app.db();
    let s = get(&c, id)?;
    open(&s)?;
    let p = project_of(&c, s.file)?;
    let (a, b) = inline::split_at(&s.source, at);
    let ((a0, a1, a2), (b0, b1, b2)) = (inline::trim(a), inline::trim(b));
    if inline::is_blank(&a1) || inline::is_blank(&b1) {
        return Err(AppError::input("There is no text on one side of the cursor.").hint("Click in the source where the second part should begin, then split."));
    }
    let (ta, tb) = match target_at {
        Some(t) if !s.target.is_empty() => inline::split_at(&s.target, t),
        _ => (s.target.clone(), vec![]),
    };
    let half = |t: Seg| {
        let t = inline::trim(t).1;
        let st = if t.is_empty() { NEW } else { DRAFT };
        (t, st)
    };
    let ((ta, sa), (tb, sb)) = (half(ta), half(tb));
    let mut e = Edit::new("Split");
    let first = Segment { hash: inline::hash(&a1), words: words(&a1), source: a1, target: ta, status: sa, pre: s.pre.clone() + &a0, post: a2, score: 0, ..s.clone() };
    let second = Segment { id: next_id(&c)?, sub: s.sub + 1, hash: inline::hash(&b1), words: words(&b1), source: b1, target: tb, status: sb, pre: b0, post: b2 + &s.post, score: 0, origin: String::new(), comment: String::new(), ..s.clone() };
    for o in same_unit(&c, &s)?.into_iter().filter(|o| o.sub > s.sub) {
        let moved = Segment { sub: o.sub + 1, ..o.clone() };
        e.swap(o, moved);
    }
    let file = s.file;
    e.swap(s, first);
    e.change.after.push(second);
    drop(c);
    e.save(app, p, Some(file), vec![])
}

/// Joins a segment with the one after it. Only sentences of one paragraph can be joined.
pub fn join(app: &App, id: i64) -> Result<Outcome> {
    let c = app.db();
    let s = get(&c, id)?;
    open(&s)?;
    let p = project_of(&c, s.file)?;
    let rest: Vec<Segment> = same_unit(&c, &s)?.into_iter().filter(|o| o.sub > s.sub).collect();
    drop(c);
    let Some(n) = rest.first().cloned() else {
        return Err(AppError::input("The next segment belongs to another paragraph.").hint("Only sentences of the same paragraph can be joined, because the file keeps its paragraphs."));
    };
    let glue = |a: &Seg, b: &Seg, gap: String| {
        let mut v = a.clone();
        v.push(Inline::Text(gap));
        v.extend(b.iter().cloned());
        inline::tidy(v)
    };
    let gap = format!("{}{}", s.post, n.pre);
    let source = glue(&s.source, &n.source, gap.clone());
    let target = match (s.target.is_empty(), n.target.is_empty()) {
        (true, true) => vec![],
        (false, true) => s.target.clone(),
        (true, false) => n.target.clone(),
        _ => glue(&s.target, &n.target, gap),
    };
    let comment = [s.comment.as_str(), n.comment.as_str()].into_iter().filter(|c| !c.is_empty()).collect::<Vec<_>>().join("\n");
    let one = Segment { hash: inline::hash(&source), words: words(&source), status: if target.is_empty() { NEW } else { DRAFT }, source, target, post: n.post.clone(), score: 0, comment, ..s.clone() };
    let mut e = Edit::new("Join");
    let file = s.file;
    e.swap(s, one);
    e.change.before.push(n);
    for o in rest.into_iter().skip(1) {
        let moved = Segment { sub: o.sub - 1, ..o.clone() };
        e.swap(o, moved);
    }
    e.save(app, p, Some(file), vec![])
}
