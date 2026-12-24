// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

use super::{S, blocking, long};
use crate::error::Result;
use crate::service::Progress;
use crate::service::memory::{self, Memory, Row1};
use crate::service::termbase::{self, Page, Termbase};
use tauri::ipc::Channel;
use twinphrase_engine::inline::Seg;
use twinphrase_engine::terms::Concept;

#[tauri::command]
pub async fn memories(app: S<'_>) -> Result<Vec<Memory>> {
    blocking(&app, memory::list).await
}
#[tauri::command]
pub async fn create_memory(app: S<'_>, name: String, src: String, tgt: String) -> Result<i64> {
    blocking(&app, move |a| memory::create(a, &name, &src, &tgt)).await
}
#[tauri::command]
pub async fn rename_memory(app: S<'_>, id: i64, name: String) -> Result<()> {
    blocking(&app, move |a| memory::rename(a, id, &name)).await
}
#[tauri::command]
pub async fn delete_memory(app: S<'_>, id: i64) -> Result<()> {
    blocking(&app, move |a| memory::delete(a, id)).await
}
#[tauri::command]
pub async fn import_tmx(app: S<'_>, id: i64, path: String, job: u32, events: Channel<Progress>) -> Result<memory::Imported> {
    long(&app, job, events, move |a, j| memory::import(a, id, &a.files.check(&path)?, j)).await
}
#[tauri::command]
pub async fn export_tmx(app: S<'_>, id: i64, path: String, job: u32, events: Channel<Progress>) -> Result<u64> {
    long(&app, job, events, move |a, j| memory::export(a, id, &a.files.check(&path)?, j)).await
}
/// `project` looks in every memory of a project, `memory` in one.
#[tauri::command]
pub async fn search_memory(app: S<'_>, project: Option<i64>, memory: Option<i64>, query: String, side: String, offset: i64, limit: i64) -> Result<Vec<Row1>> {
    blocking(&app, move |a| {
        let ids = match (memory, project) {
            (Some(m), _) => vec![m],
            (_, Some(p)) => memory::of_project(&a.read(), p)?.into_iter().map(|m| m.0).collect(),
            _ => vec![],
        };
        memory::search(a, &ids, &query, &side, offset, limit)
    })
    .await
}
#[tauri::command]
pub async fn edit_entry(app: S<'_>, id: i64, target: Seg) -> Result<()> {
    blocking(&app, move |a| memory::edit_entry(a, id, target)).await
}
#[tauri::command]
pub async fn delete_entries(app: S<'_>, ids: Vec<i64>) -> Result<()> {
    blocking(&app, move |a| memory::delete_entries(a, &ids)).await
}
#[tauri::command]
pub async fn termbases(app: S<'_>) -> Result<Vec<Termbase>> {
    blocking(&app, termbase::list).await
}
#[tauri::command]
pub async fn create_termbase(app: S<'_>, name: String, src: String, tgt: String) -> Result<i64> {
    blocking(&app, move |a| termbase::create(a, &name, &src, &tgt)).await
}
#[tauri::command]
pub async fn rename_termbase(app: S<'_>, id: i64, name: String) -> Result<()> {
    blocking(&app, move |a| termbase::rename(a, id, &name)).await
}
#[tauri::command]
pub async fn delete_termbase(app: S<'_>, id: i64) -> Result<()> {
    blocking(&app, move |a| termbase::delete(a, id)).await
}
#[tauri::command]
pub async fn concepts(app: S<'_>, base: i64, query: String, offset: i64, limit: i64) -> Result<Page> {
    blocking(&app, move |a| termbase::page(a, base, &query, offset, limit)).await
}
#[tauri::command]
pub async fn save_concept(app: S<'_>, base: i64, concept: Concept) -> Result<i64> {
    blocking(&app, move |a| termbase::save(a, base, concept)).await
}
#[tauri::command]
pub async fn delete_concepts(app: S<'_>, base: i64, ids: Vec<i64>) -> Result<()> {
    blocking(&app, move |a| termbase::delete_concepts(a, base, &ids)).await
}
#[tauri::command]
pub async fn import_terms(app: S<'_>, base: i64, path: String) -> Result<termbase::Imported> {
    blocking(&app, move |a| termbase::import(a, base, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn export_terms(app: S<'_>, base: i64, path: String) -> Result<usize> {
    blocking(&app, move |a| termbase::export(a, base, &a.files.check(&path)?)).await
}
