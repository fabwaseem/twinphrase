// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! What the app can do, without a window. Commands call these functions and nothing else.
pub mod analysis;
pub mod backup;
pub mod checks;
pub mod files;
pub mod find;
pub mod memory;
pub mod mt;
pub mod pairing;
pub mod projects;
pub mod review;
pub mod revision;
pub mod sample;
pub mod segments;
pub mod spelling;
pub mod termbase;
pub mod vault;

use crate::db;
use crate::error::{AppError, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};


pub struct App {
    pub dir: PathBuf,
    writer: Mutex<Connection>,
    reader: Mutex<Connection>,
    pub vault: vault::Vault,
    pub indexes: memory::Indexes,
    pub finders: Mutex<HashMap<i64, Arc<termbase::Finders>>>,
    pub history: Mutex<HashMap<i64, segments::History>>,
    jobs: Mutex<HashMap<u32, Arc<AtomicBool>>>,
    pub speller: spelling::Speller,
    pub files: files::Approved,
    pub http: reqwest::Client,
}

pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// A panic elsewhere must not lock the user out of their work.
pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// How far a long piece of work has come.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}
/// Reports progress and learns whether the user has stopped the work.
pub struct Job {
    stop: Arc<AtomicBool>,
    tell: Box<dyn Fn(Progress) + Send + Sync>,
}
impl Job {
    pub fn quiet() -> Self {
        Self {
            stop: Arc::default(),
            tell: Box::new(|_| {}),
        }
    }
    pub fn step(&self, done: usize, total: usize) -> Result<()> {
        if self.stop.load(Ordering::Relaxed) {
            return Err(AppError::cancelled());
        }
        (self.tell)(Progress {
            done: done as u64,
            total: total as u64,
        });
        Ok(())
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

impl App {
    pub fn open(dir: PathBuf, vault: &str) -> Result<Self> {
        let path = dir.join("twinphrase.db");
        let writer = db::open(&path)?;
        let reader = db::connect(&path)?;
        let http = reqwest::Client::builder()
            .user_agent("Twinphrase")
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(60))
            .build()
            .map_err(|e| AppError::internal("The network could not be set up.").detail(e))?;
        Ok(Self {
            speller: spelling::Speller::new(dir.join("dictionaries")),
            files: files::Approved::default(),
            dir,
            writer: Mutex::new(writer),
            reader: Mutex::new(reader),
            vault: vault::Vault::new(vault),
            indexes: memory::Indexes::default(),
            finders: Mutex::default(),
            history: Mutex::default(),
            jobs: Mutex::default(),
            http,
        })
    }
    pub fn db(&self) -> MutexGuard<'_, Connection> {
        lock(&self.writer)
    }
    /// For long reads, so that saving a segment never waits for them.
    pub fn read(&self) -> MutexGuard<'_, Connection> {
        lock(&self.reader)
    }

    pub fn job(&self, id: u32, tell: impl Fn(Progress) + Send + Sync + 'static) -> Job {
        let stop = Arc::new(AtomicBool::new(false));
        lock(&self.jobs).insert(id, stop.clone());
        Job {
            stop,
            tell: Box::new(tell),
        }
    }
    pub fn stop(&self, id: u32) {
        if let Some(j) = lock(&self.jobs).get(&id) {
            j.store(true, Ordering::Relaxed);
        }
    }
    pub fn end(&self, id: u32) {
        lock(&self.jobs).remove(&id);
    }

}

/// Choices the user makes in Settings, kept as one JSON value. Missing ones get these defaults.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub theme: String,
    /// Text size of the segment grid, in pixels.
    pub text_size: u32,
    /// Matches below this are not shown.
    pub least_match: u8,
    /// Fill in the best match when a segment is opened, if it is at least this good. 0 is off.
    pub insert_match: u8,
    pub propagate: bool,
    /// Go to the next segment that still needs work, not simply the next one.
    pub skip_confirmed: bool,
    /// Written into memories as the author.
    pub author: String,
    pub checks: Vec<twinphrase_engine::qa::Check>,
    pub longest: u32,
    pub spelling: bool,
    /// Abbreviations that do not end a sentence, one per line.
    pub abbreviations: String,
    pub rate: f64,
    pub currency: String,
    /// Percent of the full rate for each match level, in the order of `analysis::BANDS`.
    pub discounts: Vec<u32>,
    /// The least to charge for a job, however small.
    pub minimum: f64,
    pub mt_on: bool,
    pub mt_provider: String,
    pub mt_url: String,
    pub mt_region: String,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            text_size: 15,
            least_match: 70,
            insert_match: 100,
            propagate: true,
            skip_confirmed: true,
            author: String::new(),
            checks: twinphrase_engine::qa::Check::ALL.into(),
            longest: 200,
            spelling: true,
            abbreviations: String::new(),
            rate: 0.1,
            currency: "EUR".into(),
            discounts: vec![0, 25, 30, 50, 60, 80, 100, 100],
            minimum: 0.0,
            mt_on: false,
            mt_provider: "deepl".into(),
            mt_url: String::new(),
            mt_region: String::new(),
        }
    }
}
impl App {
    pub fn settings(&self) -> Result<Settings> {
        let text = db::setting(&self.db(), "settings")?;
        Ok(text
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default())
    }
    pub fn save_settings(&self, s: &Settings) -> Result<()> {
        db::set_setting(&self.db(), "settings", Some(&serde_json::to_string(s)?))
    }
}
