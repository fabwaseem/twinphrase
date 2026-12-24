// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

pub mod commands;
pub mod db;
pub mod error;
pub mod platform;
pub mod service;
pub mod update;

use platform::{Platform, WindowChrome};
use service::{App, backup};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{DragDropEvent, Manager, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
use tauri_plugin_window_state::StateFlags;

fn custom_dir() -> Option<PathBuf> {
    std::env::var_os("TWINPHRASE_DATA_DIR").filter(|d| !d.is_empty()).and_then(|d| std::path::absolute(d).ok())
}
/// The window's place is kept beside the other data. The plugin joins this to the usual
/// folder, and an absolute path replaces it.
fn window_file() -> String {
    custom_dir().map_or_else(|| ".window-state.json".into(), |d| d.join("window-state.json").to_string_lossy().into_owned())
}
/// The usual data folder, or the one named in `TWINPHRASE_DATA_DIR`, which keeps its keys
/// under a separate name in the vault.
pub fn home(app: &tauri::AppHandle) -> tauri::Result<(PathBuf, &'static str)> {
    match custom_dir() {
        Some(d) => Ok((d, "Twinphrase (custom folder)")),
        _ => Ok((app.path().app_data_dir()?, "Twinphrase")),
    }
}

fn start(home: &std::path::Path, vault: &str) -> error::Result<App> {
    std::fs::create_dir_all(home)?;
    let dir = backup::location(home).map_err(|missing| {
        error::AppError::input("Your data folder cannot be found.")
            .hint(format!("Connect the drive it is on, then start Twinphrase again. To go back to the usual folder, delete location.txt in {}.", home.display()))
            .detail(format!("Folder: {}", missing.display()))
    })?;
    backup::finish_restore(&dir)?;
    App::open(dir, vault)
}

pub fn run() {
    tracing_subscriber::fmt().with_max_level(tracing::Level::WARN).with_writer(std::io::stderr).init();
    let built = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.show();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_window_state::Builder::new().with_filename(window_file()).with_state_flags(StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED).build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::Builder::new().open_js_links_on_click(false).build())
        .on_window_event(|w, e| {
            // Files dropped on the window are the user's own choice, like files from a dialog.
            if let WindowEvent::DragDrop(DragDropEvent::Drop { paths, .. }) = e
                && let Some(app) = w.try_state::<Arc<App>>()
            {
                paths.iter().for_each(|p| app.files.add(p));
            }
        })
        .setup(|app| {
            if update::ENABLED {
                app.handle().plugin(tauri_plugin_updater::Builder::new().pubkey(update::PUBLIC_KEY).build())?;
            }
            let (dir, vault) = home(app.handle())?;
            match start(&dir, vault) {
                Ok(state) => {
                    app.manage(Arc::new(state));
                }
                Err(e) => {
                    // The window is useless without its data, so say why and stop.
                    app.dialog()
                        .message(format!("{}\n{}\n\n{}", e.message, e.hint.unwrap_or_default(), e.detail.unwrap_or_default()))
                        .title("Twinphrase cannot start")
                        .kind(MessageDialogKind::Error)
                        .blocking_show();
                    std::process::exit(1);
                }
            }
            if let Some(w) = app.get_webview_window("main") {
                Platform::attach(&w);
            }
            Ok(())
        })
        .invoke_handler(commands::handler())
        .run(tauri::generate_context!());
    if let Err(e) = built {
        tracing::error!("Twinphrase stopped: {e}");
        std::process::exit(1);
    }
}
