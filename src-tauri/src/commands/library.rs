// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

use super::{S, blocking};
use crate::error::{AppError, Result};
use crate::service::{Settings, backup, mt, spelling};
use crate::{db, update};
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_opener::OpenerExt;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    version: String,
    data_dir: String,
    settings: Settings,
    ui: Option<String>,
    updates_enabled: bool,
}
#[tauri::command]
pub async fn bootstrap(app: S<'_>, handle: AppHandle) -> Result<Bootstrap> {
    let version = handle.package_info().version.to_string();
    blocking(&app, move |a| {
        // Taken one after another: inside the struct each lock would be held until its end.
        let ui = db::setting(&a.db(), "ui")?;
        Ok(Bootstrap {
            version,
            data_dir: a.dir.display().to_string(),
            settings: a.settings()?,
            ui,
            updates_enabled: update::ENABLED,
        })
    })
    .await
}
#[tauri::command]
pub async fn save_settings(app: S<'_>, settings: Settings) -> Result<()> {
    blocking(&app, move |a| a.save_settings(&settings)).await
}
/// Sizes of panes, last positions and the like, which only the page understands.
#[tauri::command]
pub async fn save_ui(app: S<'_>, value: String) -> Result<()> {
    blocking(&app, move |a| db::set_setting(&a.db(), "ui", Some(&value))).await
}
pub fn opened(r: std::result::Result<(), tauri_plugin_opener::Error>) -> Result<()> {
    r.map_err(|e| AppError::internal("Windows could not open that.").detail(e))
}
/// The two pages the About screen links to.
#[tauri::command]
pub async fn open_page(handle: AppHandle, source: bool) -> Result<()> {
    let url = if source { "https://github.com/fabwaseem/twinphrase" } else { "https://fabwaseem.com/" };
    opened(handle.opener().open_url(url, None::<&str>))
}
/// The licences of the libraries and fonts inside, in the usual text program.
#[tauri::command]
pub async fn open_notices(handle: AppHandle) -> Result<()> {
    use tauri::{Manager, path::BaseDirectory};
    let path = handle.path().resolve("THIRD-PARTY-NOTICES.txt", BaseDirectory::Resource).map_err(|e| AppError::internal("Windows did not name the program folder.").detail(e))?;
    if !path.exists() {
        return Err(AppError::input("The licence texts are missing.").hint("Install Twinphrase again to bring them back."));
    }
    opened(handle.opener().open_path(path.to_string_lossy(), None::<&str>))
}
#[tauri::command]
pub async fn open_data_folder(app: S<'_>, handle: AppHandle) -> Result<()> {
    opened(handle.opener().reveal_item_in_dir(app.dir.join("twinphrase.db")))
}
#[tauri::command]
pub async fn check_update(handle: AppHandle) -> Result<Option<update::Update>> {
    update::check(&handle).await
}
#[tauri::command]
pub async fn install_update(handle: AppHandle) -> Result<()> {
    update::install(&handle).await
}
#[tauri::command]
pub async fn restart(handle: AppHandle) {
    handle.request_restart();
}
#[tauri::command]
pub async fn export_data(app: S<'_>, path: String) -> Result<u64> {
    blocking(&app, move |a| backup::export(a, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn restore_data(app: S<'_>, path: String) -> Result<()> {
    blocking(&app, move |a| backup::restore(a, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn move_data(app: S<'_>, handle: AppHandle, folder: String) -> Result<()> {
    let (home, _) = crate::home(&handle).map_err(|e| AppError::internal("Windows did not name the data folder.").detail(e))?;
    blocking(&app, move |a| backup::move_to(a, &home, &a.files.check(&folder)?)).await
}
#[tauri::command]
pub async fn stop_job(app: S<'_>, id: u32) -> Result<()> {
    app.stop(id);
    Ok(())
}
#[tauri::command]
pub async fn mt_status(app: S<'_>) -> Result<mt::Status> {
    blocking(&app, mt::status).await
}
#[tauri::command]
pub async fn set_mt_key(app: S<'_>, provider: String, key: String) -> Result<()> {
    blocking(&app, move |a| mt::set_key(a, &provider, &key)).await
}
#[tauri::command]
pub async fn mt_test(app: S<'_>) -> Result<String> {
    mt::test(&app).await
}
#[tauri::command]
pub async fn spelling_languages(app: S<'_>) -> Result<spelling::Languages> {
    blocking(&app, |a| Ok(a.speller.languages())).await
}
#[tauri::command]
pub async fn add_dictionary(app: S<'_>, path: String) -> Result<String> {
    blocking(&app, move |a| spelling::add(a, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn remove_dictionary(app: S<'_>, lang: String) -> Result<()> {
    blocking(&app, move |a| spelling::remove(a, &lang)).await
}
#[tauri::command]
pub async fn learned_words(app: S<'_>) -> Result<Vec<(String, String)>> {
    blocking(&app, spelling::learned).await
}
#[tauri::command]
pub async fn learn_word(app: S<'_>, lang: String, word: String, on: bool) -> Result<()> {
    blocking(&app, move |a| spelling::learn(a, &lang, &word, on)).await
}
#[tauri::command]
pub async fn spell(app: S<'_>, lang: String, text: String) -> Result<spelling::Spelling> {
    blocking(&app, move |a| spelling::check(a, &lang, &text)).await
}
#[tauri::command]
pub async fn spell_suggest(app: S<'_>, lang: String, word: String) -> Result<Vec<String>> {
    blocking(&app, move |a| Ok(spelling::suggest(a, &lang, &word))).await
}
