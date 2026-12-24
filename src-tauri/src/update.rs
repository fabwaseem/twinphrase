// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Updates stay off until the owner fills in both constants. See the README.
use crate::error::{AppError, ErrorKind, Result};
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::UpdaterExt;

/// Where release information is published, such as `https://…/latest.json`.
const ENDPOINT: &str = "";
/// The public half of the key made by `tauri signer generate`.
pub const PUBLIC_KEY: &str = "";
pub const ENABLED: bool = !ENDPOINT.is_empty() && !PUBLIC_KEY.is_empty();

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Update {
    pub version: String,
    pub notes: Option<String>,
}

fn failed(e: impl std::fmt::Display) -> AppError {
    AppError::new(ErrorKind::Network, "Twinphrase could not check for updates.")
        .hint("Check your internet connection and try again.")
        .detail(e)
}

async fn find(app: &AppHandle) -> Result<Option<tauri_plugin_updater::Update>> {
    if !ENABLED {
        return Ok(None);
    }
    let url = ENDPOINT.parse().map_err(failed)?;
    let updater = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(failed)?
        .build()
        .map_err(failed)?;
    updater.check().await.map_err(failed)
}

pub async fn check(app: &AppHandle) -> Result<Option<Update>> {
    Ok(find(app).await?.map(|u| Update {
        version: u.version,
        notes: u.body,
    }))
}

pub async fn install(app: &AppHandle) -> Result<()> {
    if let Some(u) = find(app).await? {
        u.download_and_install(|_, _| {}, || {})
            .await
            .map_err(failed)?;
    }
    Ok(())
}
