// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Thin bridges from the page to `service`. Nothing here makes decisions.
mod files;
mod library;
mod project;
mod resources;
mod versions;

use crate::error::{AppError, Result};
use crate::service::{App, Job, Progress};
use std::sync::Arc;
use tauri::State;
use tauri::ipc::{Channel, Invoke};

pub type S<'a> = State<'a, Arc<App>>;

/// Runs work that reads disks or loops over many rows away from the async threads.
async fn blocking<T: Send + 'static>(app: &S<'_>, f: impl FnOnce(&App) -> Result<T> + Send + 'static) -> Result<T> {
    let app = app.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f(&app)).await.map_err(|e| AppError::internal("Twinphrase hit an unexpected problem.").detail(e))?
}
fn started(app: &S<'_>, id: u32, events: Channel<Progress>) -> Job {
    app.job(id, move |p| {
        let _ = events.send(p);
    })
}
/// The same for work that reports progress and can be stopped.
async fn long<T: Send + 'static>(app: &S<'_>, id: u32, events: Channel<Progress>, f: impl FnOnce(&App, &Job) -> Result<T> + Send + 'static) -> Result<T> {
    let job = started(app, id, events);
    let out = blocking(app, move |a| f(a, &job)).await;
    app.end(id);
    out
}

pub fn handler() -> impl Fn(Invoke) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        library::bootstrap,
        library::save_settings,
        library::save_ui,
        library::open_page,
        library::open_notices,
        library::open_data_folder,
        library::check_update,
        library::install_update,
        library::restart,
        library::export_data,
        library::restore_data,
        library::move_data,
        library::stop_job,
        library::mt_status,
        library::set_mt_key,
        library::mt_test,
        library::spelling_languages,
        library::add_dictionary,
        library::remove_dictionary,
        library::learned_words,
        library::learn_word,
        library::spell,
        library::spell_suggest,
        versions::compare_version,
        versions::apply_version,
        versions::revert_version,
        versions::version_report,
        versions::compare_corrections,
        versions::apply_corrections,
        versions::read_pairs,
        versions::add_pairs,
        versions::take_translation,
        files::pick_open,
        files::pick_folder,
        files::pick_save,
        files::inspect_files,
        files::add_file,
        files::remove_file,
        files::file_preview,
        files::export_file,
        files::export_all,
        files::reveal_file,
        project::projects,
        project::project,
        project::create_project,
        project::update_project,
        project::archive_project,
        project::delete_project,
        project::sample_project,
        project::open_project,
        project::default_memory,
        project::export_project_tmx,
        project::load_file,
        project::save_segment,
        project::bulk_segments,
        project::comment_segment,
        project::split_segment,
        project::join_segment,
        project::undo,
        project::find_text,
        project::replace_text,
        project::fill,
        project::matches,
        project::mt_suggest,
        project::live_check,
        project::run_checks,
        project::ignore_issue,
        project::export_checks,
        project::analyse,
        project::export_analysis,
        resources::memories,
        resources::create_memory,
        resources::rename_memory,
        resources::delete_memory,
        resources::import_tmx,
        resources::export_tmx,
        resources::search_memory,
        resources::edit_entry,
        resources::delete_entries,
        resources::termbases,
        resources::create_termbase,
        resources::rename_termbase,
        resources::delete_termbase,
        resources::concepts,
        resources::save_concept,
        resources::delete_concepts,
        resources::import_terms,
        resources::export_terms,
    ]
}
