// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Problems with a file, in words the user can act on.
#[derive(Debug, Clone, thiserror::Error, PartialEq)]
#[error("{message}")]
pub struct Error {
    pub message: String,
    pub hint: String,
    pub detail: Option<String>,
}
pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn new(message: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            hint: hint.into(),
            detail: None,
        }
    }
    pub fn detail(mut self, d: impl std::fmt::Display) -> Self {
        self.detail = Some(d.to_string());
        self
    }
    /// The file does not follow its own format.
    pub fn damaged(what: &str, detail: impl std::fmt::Display) -> Self {
        Self::new(
            format!("This is not a readable {what} file, or it is damaged."),
            "Open it in the program that made it, save it again, and add the new copy.",
        )
        .detail(detail)
    }
}
