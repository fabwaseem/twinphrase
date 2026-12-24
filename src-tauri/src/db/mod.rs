// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The data file. Everything lives in one SQLite database in the data folder.
use crate::error::{AppError, Result};
use rusqlite::{Connection, OptionalExtension, params};
use std::path::Path;
use std::time::Duration;

/// Each step runs once. Never change a step that has shipped; add a new one.
const STEPS: &[&str] = &["
CREATE TABLE setting(key TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID;
CREATE TABLE project(
    id INTEGER PRIMARY KEY, name TEXT NOT NULL, client TEXT NOT NULL DEFAULT '', src TEXT NOT NULL, tgt TEXT NOT NULL,
    due INTEGER, archived INTEGER NOT NULL DEFAULT 0, sample INTEGER NOT NULL DEFAULT 0, mt INTEGER NOT NULL DEFAULT 0,
    created INTEGER NOT NULL, opened INTEGER NOT NULL);
CREATE TABLE file(
    id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL REFERENCES project ON DELETE CASCADE, name TEXT NOT NULL,
    format TEXT NOT NULL, folder TEXT NOT NULL, bytes BLOB NOT NULL, preview TEXT NOT NULL, warnings TEXT NOT NULL, added INTEGER NOT NULL);
CREATE INDEX file_project ON file(project_id);
CREATE TABLE unit(
    file_id INTEGER NOT NULL REFERENCES file ON DELETE CASCADE, idx INTEGER NOT NULL, key TEXT NOT NULL, tags TEXT NOT NULL,
    note TEXT NOT NULL, max_len INTEGER, css TEXT NOT NULL, PRIMARY KEY(file_id, idx)) WITHOUT ROWID;
CREATE TABLE segment(
    id INTEGER PRIMARY KEY, file_id INTEGER NOT NULL REFERENCES file ON DELETE CASCADE, unit INTEGER NOT NULL, sub INTEGER NOT NULL,
    source TEXT NOT NULL, target TEXT NOT NULL, status INTEGER NOT NULL, origin TEXT NOT NULL, score INTEGER NOT NULL,
    pre TEXT NOT NULL, post TEXT NOT NULL, hash INTEGER NOT NULL, locked INTEGER NOT NULL, comment TEXT NOT NULL, changed INTEGER NOT NULL, words INTEGER NOT NULL);
CREATE INDEX segment_file ON segment(file_id, unit, sub);
CREATE INDEX segment_hash ON segment(hash);
CREATE TABLE ignored(segment_id INTEGER NOT NULL REFERENCES segment ON DELETE CASCADE, message TEXT NOT NULL, PRIMARY KEY(segment_id, message)) WITHOUT ROWID;
CREATE TABLE memory(id INTEGER PRIMARY KEY, name TEXT NOT NULL, src TEXT NOT NULL, tgt TEXT NOT NULL, sample INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL);
CREATE TABLE entry(
    id INTEGER PRIMARY KEY, memory_id INTEGER NOT NULL, source TEXT NOT NULL, target TEXT NOT NULL, look TEXT NOT NULL,
    hash INTEGER NOT NULL, prev INTEGER NOT NULL, next INTEGER NOT NULL, changed INTEGER NOT NULL, by TEXT NOT NULL, note TEXT NOT NULL);
CREATE INDEX entry_hash ON entry(memory_id, hash);
CREATE TABLE project_memory(project_id INTEGER NOT NULL REFERENCES project ON DELETE CASCADE, memory_id INTEGER NOT NULL REFERENCES memory ON DELETE CASCADE,
    writes INTEGER NOT NULL, penalty INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(project_id, memory_id)) WITHOUT ROWID;
CREATE TABLE termbase(id INTEGER PRIMARY KEY, name TEXT NOT NULL, src TEXT NOT NULL, tgt TEXT NOT NULL, sample INTEGER NOT NULL DEFAULT 0, created INTEGER NOT NULL);
CREATE TABLE concept(id INTEGER PRIMARY KEY, termbase_id INTEGER NOT NULL REFERENCES termbase ON DELETE CASCADE,
    definition TEXT NOT NULL, domain TEXT NOT NULL, note TEXT NOT NULL, terms TEXT NOT NULL, head TEXT NOT NULL, look TEXT NOT NULL, changed INTEGER NOT NULL);
CREATE INDEX concept_head ON concept(termbase_id, head);
CREATE TABLE project_termbase(project_id INTEGER NOT NULL REFERENCES project ON DELETE CASCADE, termbase_id INTEGER NOT NULL REFERENCES termbase ON DELETE CASCADE,
    PRIMARY KEY(project_id, termbase_id)) WITHOUT ROWID;
CREATE TABLE word(lang TEXT NOT NULL, word TEXT NOT NULL, PRIMARY KEY(lang, word)) WITHOUT ROWID;
", "
-- A file that was replaced by a newer version points to it, and stays out of sight.
ALTER TABLE file ADD COLUMN newer INTEGER REFERENCES file ON DELETE CASCADE;
CREATE INDEX file_newer ON file(newer);
CREATE TABLE was(
    segment_id INTEGER PRIMARY KEY REFERENCES segment ON DELETE CASCADE, kind TEXT NOT NULL, source TEXT NOT NULL, target TEXT NOT NULL, score INTEGER NOT NULL);
"];

pub fn open(path: &Path) -> Result<Connection> {
    upgrade(path).map_err(|e| {
        let what = e.detail.as_deref().unwrap_or_default();
        if !["not a database", "malformed"].iter().any(|w| what.contains(w)) {
            return e;
        }
        AppError::input("Your data file is damaged.")
            .hint(format!(
                "Nothing was changed. Rename {}, start Twinphrase again, and restore your last export under Settings, Data.",
                path.display()
            ))
            .detail(what)
    })
}
fn upgrade(path: &Path) -> Result<Connection> {
    let mut c = connect(path)?;
    let at: usize = c.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? as usize;
    if at > STEPS.len() {
        return Err(AppError::input(
            "This data was made by a newer version of Twinphrase.",
        )
        .hint("Install the latest version, then open it again."));
    }
    if at > 0 && at < STEPS.len() {
        // A copy of the data as it was, in case the update goes wrong.
        let copy = path.with_file_name("before-update.db");
        if copy.exists() {
            std::fs::remove_file(&copy)?;
        }
        c.execute("VACUUM INTO ?", [copy.to_string_lossy()])?;
    }
    for (i, step) in STEPS.iter().enumerate().skip(at) {
        let t = c.transaction()?;
        t.execute_batch(step)?;
        t.pragma_update(None, "user_version", i as i64 + 1)?;
        t.commit()?;
    }
    Ok(c)
}

/// One more connection to a file that is already up to date.
pub fn connect(path: &Path) -> Result<Connection> {
    let c = Connection::open(path)?;
    c.busy_timeout(Duration::from_secs(20))?;
    c.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA foreign_keys=ON; PRAGMA cache_size=-32000; PRAGMA temp_store=MEMORY; PRAGMA trusted_schema=OFF;")?;
    c.set_prepared_statement_cache_capacity(64);
    Ok(c)
}

pub fn setting(c: &Connection, key: &str) -> Result<Option<String>> {
    Ok(c.query_row("SELECT value FROM setting WHERE key=?", [key], |r| r.get(0))
        .optional()?)
}
pub fn set_setting(c: &Connection, key: &str, value: Option<&str>) -> Result<()> {
    match value {
        Some(v) => c.execute(
            "INSERT INTO setting VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value",
            params![key, v],
        )?,
        None => c.execute("DELETE FROM setting WHERE key=?", [key])?,
    };
    Ok(())
}
