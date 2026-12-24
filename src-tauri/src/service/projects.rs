// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Projects: a language pair, files, and the memories and term bases in use.
use super::memory::{self, language, name_of};
use super::{App, lock, now};
use crate::error::Result;
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileInfo {
    pub id: i64,
    pub name: String,
    pub format: String,
    pub segments: i64,
    pub confirmed: i64,
    pub drafts: i64,
    pub words: i64,
    pub confirmed_words: i64,
    pub warnings: Vec<String>,
    /// It replaced an earlier version, which can come back.
    pub updated: bool,
    pub added: i64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UsedMemory {
    pub id: i64,
    pub writes: bool,
    pub penalty: i64,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub client: String,
    pub src: String,
    pub tgt: String,
    pub due: Option<i64>,
    pub archived: bool,
    pub sample: bool,
    /// The user allowed this project's text to go to a machine translation service.
    pub mt: bool,
    pub created: i64,
    pub opened: i64,
    pub files: Vec<FileInfo>,
    pub memories: Vec<UsedMemory>,
    pub termbases: Vec<i64>,
}

pub fn list(app: &App) -> Result<Vec<Project>> {
    let c = app.read();
    let ids: Vec<i64> = c.prepare_cached("SELECT id FROM project ORDER BY archived,opened DESC")?.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    ids.into_iter().map(|i| one(&c, i)).collect()
}
pub fn get(app: &App, id: i64) -> Result<Project> {
    one(&app.read(), id)
}
fn one(c: &Connection, id: i64) -> Result<Project> {
    let mut p = c.prepare_cached("SELECT id,name,client,src,tgt,due,archived,sample,mt,created,opened FROM project WHERE id=?")?.query_row([id], |r| {
        Ok(Project { id: r.get(0)?, name: r.get(1)?, client: r.get(2)?, src: r.get(3)?, tgt: r.get(4)?, due: r.get(5)?, archived: r.get(6)?, sample: r.get(7)?, mt: r.get(8)?, created: r.get(9)?, opened: r.get(10)?, files: vec![], memories: vec![], termbases: vec![] })
    }).map_err(|e| if e == rusqlite::Error::QueryReturnedNoRows { crate::error::AppError::gone("project") } else { e.into() })?;
    p.files = c.prepare_cached("SELECT f.id,f.name,f.format,COUNT(s.id),COALESCE(SUM(s.status=2),0),COALESCE(SUM(s.status=1),0),COALESCE(SUM(s.words),0),COALESCE(SUM(CASE s.status WHEN 2 THEN s.words END),0),f.warnings,(SELECT COUNT(*) FROM file o WHERE o.newer=f.id),f.added FROM file f LEFT JOIN segment s ON s.file_id=f.id WHERE f.project_id=? AND f.newer IS NULL GROUP BY f.id ORDER BY f.id")?
        .query_map([id], |r| Ok(FileInfo { id: r.get(0)?, name: r.get(1)?, format: r.get(2)?, segments: r.get(3)?, confirmed: r.get(4)?, drafts: r.get(5)?, words: r.get(6)?, confirmed_words: r.get(7)?, warnings: serde_json::from_str(&r.get::<_, String>(8)?).unwrap_or_default(), updated: r.get::<_, i64>(9)? > 0, added: r.get(10)? }))?
        .collect::<rusqlite::Result<_>>()?;
    p.memories = c.prepare_cached("SELECT memory_id,writes,penalty FROM project_memory WHERE project_id=?")?.query_map([id], |r| Ok(UsedMemory { id: r.get(0)?, writes: r.get(1)?, penalty: r.get(2)? }))?.collect::<rusqlite::Result<_>>()?;
    p.termbases = c.prepare_cached("SELECT termbase_id FROM project_termbase WHERE project_id=?")?.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    Ok(p)
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub name: String,
    pub client: String,
    pub src: String,
    pub tgt: String,
    pub due: Option<i64>,
    pub mt: bool,
    pub memories: Vec<UsedMemory>,
    pub termbases: Vec<i64>,
}

pub fn create(app: &App, d: &Draft, sample: bool) -> Result<i64> {
    let mut c = app.db();
    let t = c.transaction()?;
    t.execute("INSERT INTO project(name,client,src,tgt,due,sample,mt,created,opened) VALUES(?,?,?,?,?,?,?,?,?)", params![name_of(&d.name)?, d.client.trim(), language(&d.src)?, language(&d.tgt)?, d.due, sample, d.mt, now(), now()])?;
    let id = t.last_insert_rowid();
    link(&t, id, d)?;
    t.commit()?;
    Ok(id)
}
fn link(t: &Connection, id: i64, d: &Draft) -> Result<()> {
    t.execute("DELETE FROM project_memory WHERE project_id=?", [id])?;
    t.execute("DELETE FROM project_termbase WHERE project_id=?", [id])?;
    for m in &d.memories {
        t.execute("INSERT OR IGNORE INTO project_memory VALUES(?,?,?,?)", params![id, m.id, m.writes, m.penalty.clamp(0, 30)])?;
    }
    for b in &d.termbases {
        t.execute("INSERT OR IGNORE INTO project_termbase VALUES(?,?)", params![id, b])?;
    }
    Ok(())
}
/// The languages stay as they were, because the files were read with them.
pub fn update(app: &App, id: i64, d: &Draft) -> Result<()> {
    let mut c = app.db();
    let t = c.transaction()?;
    t.execute("UPDATE project SET name=?,client=?,due=?,mt=? WHERE id=?", params![name_of(&d.name)?, d.client.trim(), d.due, d.mt, id])?;
    link(&t, id, d)?;
    Ok(t.commit()?)
}
pub fn archive(app: &App, id: i64, on: bool) -> Result<()> {
    app.db().execute("UPDATE project SET archived=? WHERE id=?", params![on, id])?;
    Ok(())
}
pub fn delete(app: &App, id: i64) -> Result<()> {
    app.db().execute("DELETE FROM project WHERE id=?", [id])?;
    lock(&app.history).remove(&id);
    Ok(())
}
pub fn opened(app: &App, id: i64) -> Result<()> {
    app.db().execute("UPDATE project SET opened=? WHERE id=?", params![now(), id])?;
    Ok(())
}
/// Everything confirmed in a project, as a memory of its own to hand to the client.
pub fn to_tmx(app: &App, id: i64, path: &std::path::Path) -> Result<usize> {
    let p = get(app, id)?;
    let c = app.read();
    let part = super::files::part_name(path);
    let mut w = twinphrase_engine::tmx::Writer::new(std::io::BufWriter::new(std::fs::File::create(&part)?), &p.src, &p.tgt)?;
    let mut n = 0;
    for f in &p.files {
        for s in super::segments::of_file(&c, f.id)?.into_iter().filter(|s| s.status == super::segments::CONFIRMED) {
            let (source, target) = twinphrase_engine::tmx::stored(&s.source, &s.target);
            w.add(&twinphrase_engine::tmx::Entry { source, target, changed: Some(s.changed), by: String::new(), note: String::new() })?;
            n += 1;
        }
    }
    w.finish()?;
    std::fs::rename(&part, path)?;
    Ok(n)
}
/// The memory for a language pair, made when there is none.
pub fn default_memory(app: &App, src: &str, tgt: &str, name: &str) -> Result<i64> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if let Some(m) = memory::list(app)?.into_iter().find(|m| !m.sample && same(&m.src, src) && same(&m.tgt, tgt)) {
        return Ok(m.id);
    }
    memory::create(app, name, src, tgt)
}
