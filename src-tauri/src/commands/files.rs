// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

use super::library::opened;
use super::{S, blocking, long};
use crate::error::{AppError, Result};
use crate::service::Progress;
use crate::service::files::{self, Exported, Found, Preview};
use std::path::PathBuf;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::{DialogExt, FileDialogBuilder, FilePath};
use tauri_plugin_opener::OpenerExt;
use twinphrase_engine::formats::EXTENSIONS;

/// In debug builds a test can name the next files by writing their paths, one per line, into
/// the file that `TWINPHRASE_TEST_PICK` points to, because a script cannot use a Windows dialog.
fn test_pick() -> Option<Vec<PathBuf>> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let text = std::fs::read_to_string(std::env::var_os("TWINPHRASE_TEST_PICK")?).ok()?;
    Some(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).collect())
}

fn filters(kind: &str) -> &'static [(&'static str, &'static [&'static str])] {
    match kind {
        "document" | "documents" => &[("Files to translate", EXTENSIONS)],
        "tmx" => &[("Translation memories", &["tmx"])],
        "terms" => &[("Term bases", &["tbx", "csv", "tsv", "xml", "txt"])],
        "tbx" => &[("TBX term base", &["tbx"]), ("CSV table", &["csv"])],
        "csv" => &[("CSV table", &["csv"])],
        "quote" => &[("Page to print or send", &["html"]), ("CSV table", &["csv"])],
        "report" => &[("Page to print or send", &["html"])],
        "dictionary" => &[("Hunspell dictionaries", &["dic"])],
        "zip" => &[("Twinphrase backups", &["zip"])],
        _ => &[("All files", &["*"])],
    }
}
enum Want {
    Open,
    Folder,
    Save(String),
}
async fn choose(app: &S<'_>, handle: &AppHandle, kind: &str, want: Want) -> Result<Vec<String>> {
    let picked = match test_pick() {
        Some(p) => p,
        None => {
            let mut d: FileDialogBuilder<_> = handle.dialog().file();
            if let Some(w) = handle.get_webview_window("main") {
                d = d.set_parent(&w);
            }
            for (label, ext) in filters(kind) {
                d = d.add_filter(*label, ext);
            }
            let (tx, rx) = tokio::sync::oneshot::channel::<Vec<FilePath>>();
            let one = |tx: tokio::sync::oneshot::Sender<Vec<FilePath>>| move |p: Option<FilePath>| drop(tx.send(p.into_iter().collect()));
            match want {
                Want::Open if kind == "documents" => d.pick_files(move |p| drop(tx.send(p.unwrap_or_default()))),
                Want::Open => d.pick_file(one(tx)),
                Want::Folder => d.pick_folder(one(tx)),
                Want::Save(n) => {
                    // The suggested extension decides the filter, so a DOCX stays a DOCX.
                    let ext = n.rsplit_once('.').map(|e| e.1.to_string()).unwrap_or_default();
                    let d = if filters(kind)[0].1 == ["*"] && !ext.is_empty() { d.add_filter(ext.to_uppercase(), &[&ext]) } else { d };
                    d.set_file_name(n).save_file(one(tx));
                }
            }
            let chosen = rx.await.map_err(|e| AppError::internal("The file window closed unexpectedly.").detail(e))?;
            chosen.into_iter().filter_map(|p| p.into_path().ok()).collect()
        }
    };
    picked.iter().for_each(|p| app.files.add(p));
    Ok(picked.into_iter().map(|p| p.display().to_string()).collect())
}

#[tauri::command]
pub async fn pick_open(app: S<'_>, handle: AppHandle, kind: String) -> Result<Vec<String>> {
    choose(&app, &handle, &kind, Want::Open).await
}
#[tauri::command]
pub async fn pick_folder(app: S<'_>, handle: AppHandle) -> Result<Option<String>> {
    Ok(choose(&app, &handle, "", Want::Folder).await?.into_iter().next())
}
#[tauri::command]
pub async fn pick_save(app: S<'_>, handle: AppHandle, kind: String, name: String) -> Result<Option<String>> {
    Ok(choose(&app, &handle, &kind, Want::Save(name)).await?.into_iter().next())
}
#[tauri::command]
pub async fn inspect_files(app: S<'_>, paths: Vec<String>) -> Result<Vec<Found>> {
    blocking(&app, move |a| files::inspect(a, &paths)).await
}
#[tauri::command]
pub async fn add_file(app: S<'_>, project: i64, path: String) -> Result<i64> {
    blocking(&app, move |a| files::add(a, project, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn remove_file(app: S<'_>, file: i64) -> Result<()> {
    blocking(&app, move |a| files::remove(a, file)).await
}
#[tauri::command]
pub async fn file_preview(app: S<'_>, file: i64) -> Result<Preview> {
    blocking(&app, move |a| files::preview(a, file)).await
}
#[tauri::command]
pub async fn export_file(app: S<'_>, file: i64, path: String) -> Result<Exported> {
    blocking(&app, move |a| files::export(a, file, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn export_all(app: S<'_>, project: i64, folder: String, job: u32, events: Channel<Progress>) -> Result<Vec<Exported>> {
    long(&app, job, events, move |a, j| files::export_all(a, project, &a.files.check(&folder)?, j)).await
}
#[tauri::command]
pub async fn reveal_file(app: S<'_>, handle: AppHandle, path: String) -> Result<()> {
    let p = app.files.check(&path)?;
    opened(handle.opener().reveal_item_in_dir(p))
}
