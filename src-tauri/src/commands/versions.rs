// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! New versions from the client, corrected deliveries, and documents translated elsewhere.
use super::{S, blocking, long};
use crate::error::Result;
use crate::service::Progress;
use crate::service::memory::{self, Added};
use crate::service::pairing::{self, Pair, Taken};
use crate::service::review::{self, Accepted, Corrections};
use crate::service::revision::{self, Comparison};
use crate::service::segments::Outcome;
use tauri::ipc::Channel;

#[tauri::command]
pub async fn compare_version(app: S<'_>, file: i64, path: String, job: u32, events: Channel<Progress>) -> Result<Comparison> {
    long(&app, job, events, move |a, j| revision::compare(a, file, &a.files.check(&path)?, j)).await
}
#[tauri::command]
pub async fn apply_version(app: S<'_>, file: i64, path: String) -> Result<i64> {
    blocking(&app, move |a| revision::apply(a, file, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn revert_version(app: S<'_>, file: i64) -> Result<i64> {
    blocking(&app, move |a| revision::revert(a, file)).await
}
#[tauri::command]
pub async fn version_report(app: S<'_>, file: i64, path: String, to: String, price: bool, job: u32, events: Channel<Progress>) -> Result<()> {
    long(&app, job, events, move |a, j| revision::report(a, file, &a.files.check(&path)?, &a.files.check(&to)?, price, j)).await
}
#[tauri::command]
pub async fn compare_corrections(app: S<'_>, file: i64, path: String) -> Result<Corrections> {
    blocking(&app, move |a| review::compare(a, file, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn apply_corrections(app: S<'_>, file: i64, list: Vec<Accepted>) -> Result<Outcome> {
    blocking(&app, move |a| review::apply(a, file, list)).await
}
#[tauri::command]
pub async fn read_pairs(app: S<'_>, source: String, target: Option<String>, src: String, tgt: String) -> Result<Vec<Pair>> {
    blocking(&app, move |a| {
        let target = target.map(|t| a.files.check(&t)).transpose()?;
        pairing::read(&a.files.check(&source)?, target.as_deref(), &src, &tgt)
    })
    .await
}
#[tauri::command]
pub async fn add_pairs(app: S<'_>, memory: i64, pairs: Vec<Pair>) -> Result<Added> {
    blocking(&app, move |a| memory::add_pairs(a, memory, pairs)).await
}
#[tauri::command]
pub async fn take_translation(app: S<'_>, file: i64, path: String, machine: bool) -> Result<Taken> {
    blocking(&app, move |a| pairing::take(a, file, &a.files.check(&path)?, machine)).await
}
