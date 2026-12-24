// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Taking everything along: one ZIP with the data file and the dictionaries, putting one
//! back, and moving the data folder.
use super::{App, files};
use crate::db;
use crate::error::{AppError, Result};
use rusqlite::Connection;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

const DATA: &str = "twinphrase.db";
/// Waits beside the data file until the next start.
const WAITING: &str = "restore.db";
const OLD: &str = "before-restore.db";
const MOVED: &str = "location.txt";

fn zipped(e: zip::result::ZipError) -> AppError {
    AppError::input("This is not a Twinphrase backup.").hint("Choose a ZIP file made with Export everything.").detail(e)
}
/// A complete copy of the data file, also while the app is in use. Keys and the licence of
/// machine translation services are not in it, because they live in Windows.
fn copy(app: &App, to: &Path) -> Result<()> {
    let _ = std::fs::remove_file(to);
    db::connect(&app.dir.join(DATA))?.execute("VACUUM INTO ?", [to.to_string_lossy()])?;
    Ok(())
}

pub fn export(app: &App, path: &Path) -> Result<u64> {
    let temp = app.dir.join("export.db");
    copy(app, &temp)?;
    let part = files::part_name(path);
    let done = (|| -> Result<()> {
        let mut z = zip::ZipWriter::new(std::fs::File::create(&part)?);
        let o = SimpleFileOptions::default().large_file(true);
        let mut add = |name: &str, from: &Path| -> Result<()> {
            z.start_file(name, o).map_err(zipped)?;
            std::io::copy(&mut std::fs::File::open(from)?, &mut z)?;
            Ok(())
        };
        add(DATA, &temp)?;
        for e in std::fs::read_dir(app.dir.join("dictionaries")).into_iter().flatten().flatten() {
            add(&format!("dictionaries/{}", e.file_name().to_string_lossy()), &e.path())?;
        }
        z.start_file("READ ME.txt", o).map_err(zipped)?;
        z.write_all(b"A backup of Twinphrase. To use it, open Settings, Data, and choose Restore a backup.\r\ntwinphrase.db is an SQLite database, so other programs can read it too.\r\n")?;
        z.finish().map_err(zipped)?;
        Ok(())
    })();
    let _ = std::fs::remove_file(&temp);
    if let Err(e) = done {
        let _ = std::fs::remove_file(&part);
        return Err(e);
    }
    std::fs::rename(&part, path)?;
    Ok(std::fs::metadata(path)?.len())
}

/// Checks a backup and lays it ready. It takes the place of the data at the next start.
pub fn restore(app: &App, path: &Path) -> Result<()> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(path)?).map_err(zipped)?;
    let temp = app.dir.join("incoming.db");
    let checked = (|| -> Result<()> {
        std::io::copy(&mut z.by_name(DATA).map_err(zipped)?, &mut std::fs::File::create(&temp)?)?;
        let odd = |e: rusqlite::Error| AppError::input("The data in this backup is damaged.").hint("Try an older backup. Nothing was changed.").detail(e);
        let c = Connection::open(&temp).map_err(odd)?;
        let ok: String = c.query_row("PRAGMA quick_check", [], |r| r.get(0)).map_err(odd)?;
        let projects = c.query_row("SELECT COUNT(*) FROM project", [], |r| r.get::<_, i64>(0)).map_err(odd);
        if ok != "ok" || projects.is_err() {
            return Err(AppError::input("The data in this backup is damaged.").hint("Try an older backup. Nothing was changed."));
        }
        drop(c);
        let c = db::open(&temp)?;
        // A backup may come from somebody else. It must not decide where texts and keys are sent.
        if let Some(mut s) = db::setting(&c, "settings")?.and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            && let Some(o) = s.as_object_mut()
        {
            o.insert("mtOn".into(), false.into());
            db::set_setting(&c, "settings", Some(&s.to_string()))?;
        }
        Ok(())
    })();
    for s in ["incoming.db-wal", "incoming.db-shm"] {
        let _ = std::fs::remove_file(app.dir.join(s));
    }
    if let Err(e) = checked {
        let _ = std::fs::remove_file(&temp);
        return Err(e);
    }
    let folder = app.dir.join("dictionaries");
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(zipped)?;
        let name = f.name().map_err(zipped)?.to_string();
        // Only plain names of dictionary files, never a path that leads elsewhere.
        let Some(n) = name.strip_prefix("dictionaries/").filter(|n| (n.ends_with(".dic") || n.ends_with(".aff")) && n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) && !n.contains("..")) else { continue };
        let mut b = vec![];
        f.by_ref().take(64 << 20).read_to_end(&mut b)?;
        std::fs::create_dir_all(&folder)?;
        std::fs::write(folder.join(n), b)?;
    }
    std::fs::rename(&temp, app.dir.join(WAITING))?;
    Ok(())
}

/// Called before the data file is opened. The data that was there stays as `before-restore.db`.
pub fn finish_restore(dir: &Path) -> Result<()> {
    let waiting = dir.join(WAITING);
    if !waiting.exists() {
        return Ok(());
    }
    let now = dir.join(DATA);
    if now.exists() {
        // Bring what is still in the write-ahead log into the file before it is moved.
        if let Ok(c) = Connection::open(&now) {
            let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
        }
        std::fs::rename(&now, dir.join(OLD))?;
    }
    for s in ["twinphrase.db-wal", "twinphrase.db-shm"] {
        let _ = std::fs::remove_file(dir.join(s));
    }
    std::fs::rename(waiting, now)?;
    Ok(())
}

/// Copies the data to another folder and uses it from the next start. The old copy stays.
pub fn move_to(app: &App, home: &Path, folder: &Path) -> Result<()> {
    if folder == app.dir {
        return Err(AppError::input("Your data is already in that folder."));
    }
    if !folder.join(DATA).exists() {
        copy(app, &folder.join(DATA))?;
        for e in std::fs::read_dir(app.dir.join("dictionaries")).into_iter().flatten().flatten() {
            std::fs::create_dir_all(folder.join("dictionaries"))?;
            std::fs::copy(e.path(), folder.join("dictionaries").join(e.file_name()))?;
        }
    }
    files::write_whole(&home.join(MOVED), folder.to_string_lossy().as_bytes())
}
/// Where the data is, if the user moved it and that folder is still there.
pub fn location(home: &Path) -> std::result::Result<PathBuf, PathBuf> {
    match std::fs::read_to_string(home.join(MOVED)) {
        Ok(p) if !p.trim().is_empty() => {
            let p = PathBuf::from(p.trim());
            if p.join(DATA).exists() { Ok(p) } else { Err(p) }
        }
        _ => Ok(home.to_path_buf()),
    }
}
