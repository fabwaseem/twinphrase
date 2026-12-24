// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

use serde::Serialize;

/// Every failure the user can see: a plain sentence, what to do next, and the raw detail.
#[derive(Debug, Clone, Serialize, thiserror::Error)]
#[serde(rename_all = "camelCase")]
#[error("{message}")]
pub struct AppError {
    pub kind: ErrorKind,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ErrorKind {
    Cancelled,
    File,
    Input,
    Io,
    Vault,
    Network,
    Internal,
}

pub type Result<T> = std::result::Result<T, AppError>;

impl AppError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
            hint: None,
            detail: None,
        }
    }
    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
    pub fn detail(mut self, detail: impl std::fmt::Display) -> Self {
        self.detail = Some(detail.to_string());
        self
    }
    pub fn input(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Input, message)
    }
    pub fn internal(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Internal, message)
            .hint("Try again. If it keeps happening, restart Twinphrase.")
    }
    pub fn cancelled() -> Self {
        Self::new(ErrorKind::Cancelled, "Stopped.")
    }
    pub fn gone(what: &str) -> Self {
        Self::input(format!("That {what} no longer exists."))
            .hint("Go back to the list and open it again.")
    }
}

impl From<twinphrase_engine::error::Error> for AppError {
    fn from(e: twinphrase_engine::error::Error) -> Self {
        Self {
            kind: ErrorKind::File,
            message: e.message,
            hint: Some(e.hint),
            detail: e.detail,
        }
    }
}

impl From<std::io::Error> for AppError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind as K;
        let (message, hint) = match e.kind() {
            K::NotFound => (
                "That file or folder does not exist.",
                "Check the path and try again.",
            ),
            K::PermissionDenied => (
                "Windows refused access to that file.",
                "Close other programs that have it open, or choose a different folder.",
            ),
            K::StorageFull => ("The disk is full.", "Free some space, then try again."),
            _ => (
                "A file could not be read or written.",
                "Close other programs that have it open and check that the drive is available.",
            ),
        };
        Self::new(ErrorKind::Io, message).hint(hint).detail(e)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(e: rusqlite::Error) -> Self {
        Self::internal("Twinphrase could not read or write its own data file.").detail(e)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(e: serde_json::Error) -> Self {
        Self::internal("Stored data could not be read.").detail(e)
    }
}
