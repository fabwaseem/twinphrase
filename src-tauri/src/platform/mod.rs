// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Code that depends on the operating system, behind traits. Only Windows is built and
//! tested; the fallback exists so the rest of the app stays portable.
#[cfg(windows)]
mod spelling;
#[cfg(windows)]
mod windows;

/// What the custom title bar needs from the system.
pub trait WindowChrome {
    /// Connects the drawn maximise button to the system's own window features.
    fn attach(window: &tauri::WebviewWindow);
}
/// The spell checker that comes with the system. Positions are in UTF-16 units.
pub trait SystemSpeller {
    fn languages(&self) -> Vec<String>;
    fn check(&self, lang: &str, text: &str) -> Vec<(usize, usize)>;
    fn suggest(&self, lang: &str, word: &str) -> Vec<String>;
}

#[cfg(windows)]
pub use {spelling::WindowsSpeller as Speller, windows::Windows as Platform};

#[cfg(not(windows))]
pub struct Platform;
#[cfg(not(windows))]
impl WindowChrome for Platform {
    fn attach(_: &tauri::WebviewWindow) {}
}
#[cfg(not(windows))]
#[derive(Default)]
pub struct Speller;
#[cfg(not(windows))]
impl SystemSpeller for Speller {
    fn languages(&self) -> Vec<String> {
        vec![]
    }
    fn check(&self, _: &str, _: &str) -> Vec<(usize, usize)> {
        vec![]
    }
    fn suggest(&self, _: &str, _: &str) -> Vec<String> {
        vec![]
    }
}
