// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! What Twinphrase knows about translation, without a window or a database.
#![warn(clippy::unwrap_used, clippy::expect_used)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
pub mod align;
pub mod encoding;
pub mod error;
pub mod formats;
pub mod inline;
pub mod qa;
pub mod segment;
pub mod terms;
pub mod time;
pub mod tm;
pub mod tmx;
pub mod words;
pub mod xml;
