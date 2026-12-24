// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

use super::{S, blocking, long, started};
use crate::error::Result;
use crate::service::analysis::{self, FileCount};
use crate::service::checks::{self, Live, Report};
use crate::service::find::{self, Hit, Query, Replaced};
use crate::service::memory::{self, Fill, Filled, Match};
use crate::service::projects::{self, Draft, Project};
use crate::service::segments::{self, Bulk, Loaded, Outcome, Save};
use crate::service::{Progress, mt, sample};
use tauri::ipc::Channel;
use twinphrase_engine::inline::Seg;

#[tauri::command]
pub async fn projects(app: S<'_>) -> Result<Vec<Project>> {
    blocking(&app, projects::list).await
}
#[tauri::command]
pub async fn project(app: S<'_>, id: i64) -> Result<Project> {
    blocking(&app, move |a| projects::get(a, id)).await
}
#[tauri::command]
pub async fn create_project(app: S<'_>, draft: Draft) -> Result<i64> {
    blocking(&app, move |a| projects::create(a, &draft, false)).await
}
#[tauri::command]
pub async fn update_project(app: S<'_>, id: i64, draft: Draft) -> Result<()> {
    blocking(&app, move |a| projects::update(a, id, &draft)).await
}
#[tauri::command]
pub async fn archive_project(app: S<'_>, id: i64, on: bool) -> Result<()> {
    blocking(&app, move |a| projects::archive(a, id, on)).await
}
#[tauri::command]
pub async fn delete_project(app: S<'_>, id: i64) -> Result<()> {
    blocking(&app, move |a| projects::delete(a, id)).await
}
#[tauri::command]
pub async fn sample_project(app: S<'_>) -> Result<i64> {
    blocking(&app, sample::create).await
}
/// Marks a project as the one in use and gets its memories ready.
#[tauri::command]
pub async fn open_project(app: S<'_>, id: i64) -> Result<()> {
    blocking(&app, move |a| {
        projects::opened(a, id)?;
        memory::warm(a, id)
    })
    .await
}
#[tauri::command]
pub async fn default_memory(app: S<'_>, src: String, tgt: String, name: String) -> Result<i64> {
    blocking(&app, move |a| projects::default_memory(a, &src, &tgt, &name)).await
}
#[tauri::command]
pub async fn export_project_tmx(app: S<'_>, id: i64, path: String) -> Result<usize> {
    blocking(&app, move |a| projects::to_tmx(a, id, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn load_file(app: S<'_>, file: i64) -> Result<Loaded> {
    blocking(&app, move |a| segments::load(a, file)).await
}
#[tauri::command]
pub async fn save_segment(app: S<'_>, save: Save) -> Result<Outcome> {
    blocking(&app, move |a| segments::save(a, save)).await
}
#[tauri::command]
pub async fn bulk_segments(app: S<'_>, ids: Vec<i64>, what: Bulk) -> Result<Outcome> {
    blocking(&app, move |a| segments::bulk(a, ids, what)).await
}
#[tauri::command]
pub async fn comment_segment(app: S<'_>, id: i64, text: String) -> Result<Outcome> {
    blocking(&app, move |a| segments::comment(a, id, &text)).await
}
#[tauri::command]
pub async fn split_segment(app: S<'_>, id: i64, at: usize, target_at: Option<usize>) -> Result<Outcome> {
    blocking(&app, move |a| segments::split(a, id, at, target_at)).await
}
#[tauri::command]
pub async fn join_segment(app: S<'_>, id: i64) -> Result<Outcome> {
    blocking(&app, move |a| segments::join(a, id)).await
}
#[tauri::command]
pub async fn undo(app: S<'_>, project: i64, again: bool) -> Result<Outcome> {
    blocking(&app, move |a| segments::undo(a, project, again)).await
}
#[tauri::command]
pub async fn find_text(app: S<'_>, project: i64, file: Option<i64>, query: Query) -> Result<Vec<Hit>> {
    blocking(&app, move |a| find::find(a, project, file, &query)).await
}
#[tauri::command]
pub async fn replace_text(app: S<'_>, project: i64, file: Option<i64>, only: Option<i64>, query: Query, with: String) -> Result<Replaced> {
    blocking(&app, move |a| find::replace(a, project, file, only, &query, &with)).await
}
#[tauri::command]
pub async fn fill(app: S<'_>, project: i64, file: Option<i64>, options: Fill, job: u32, events: Channel<Progress>) -> Result<Filled> {
    let j = std::sync::Arc::new(started(&app, job, events));
    let (k, with_mt) = (j.clone(), options.mt);
    let out = async {
        let (mut done, left) = blocking(&app, move |a| memory::fill(a, project, file, &options, &k)).await?;
        if with_mt && !left.is_empty() {
            let (o, n) = mt::fill(&app, project, file, left, &j).await?;
            done.from_mt = n;
            done.left -= n;
            done.outcome = o;
        }
        Ok(done)
    }
    .await;
    app.end(job);
    out
}
#[tauri::command]
pub async fn matches(app: S<'_>, segment: i64) -> Result<Vec<Match>> {
    blocking(&app, move |a| memory::matches(a, segment)).await
}
#[tauri::command]
pub async fn mt_suggest(app: S<'_>, segment: i64) -> Result<Seg> {
    mt::suggest(&app, segment).await
}
#[tauri::command]
pub async fn live_check(app: S<'_>, segment: i64, target: Seg) -> Result<Live> {
    blocking(&app, move |a| checks::live(a, segment, &target)).await
}
#[tauri::command]
pub async fn run_checks(app: S<'_>, project: i64, file: Option<i64>, job: u32, events: Channel<Progress>) -> Result<Report> {
    long(&app, job, events, move |a, j| checks::run(a, project, file, j)).await
}
#[tauri::command]
pub async fn ignore_issue(app: S<'_>, segment: i64, message: String, on: bool) -> Result<()> {
    blocking(&app, move |a| checks::ignore(a, segment, &message, on)).await
}
#[tauri::command]
pub async fn export_checks(app: S<'_>, project: i64, path: String) -> Result<usize> {
    blocking(&app, move |a| checks::export(a, project, &a.files.check(&path)?)).await
}
#[tauri::command]
pub async fn analyse(app: S<'_>, project: i64, job: u32, events: Channel<Progress>) -> Result<Vec<FileCount>> {
    long(&app, job, events, move |a, j| analysis::run(a, project, j)).await
}
#[tauri::command]
pub async fn export_analysis(app: S<'_>, project: i64, path: String, counts: Vec<FileCount>) -> Result<()> {
    blocking(&app, move |a| analysis::export(a, project, &a.files.check(&path)?, &counts)).await
}
