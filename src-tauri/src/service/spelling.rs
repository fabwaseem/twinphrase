// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Spell checking: the languages Windows knows, and Hunspell dictionaries the user adds.
use super::{App, lock};
use crate::error::{AppError, Result};
use crate::platform::{Speller as System, SystemSpeller};
use serde::Serialize;
use spellbook::Dictionary;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use twinphrase_engine::segment::primary;
use twinphrase_engine::{inline, words};

pub struct Speller {
    dir: PathBuf,
    system: System,
    open: Mutex<HashMap<String, Arc<Dictionary>>>,
}
#[derive(Debug, Serialize)]
pub struct Languages {
    pub windows: Vec<String>,
    pub added: Vec<String>,
}

/// The best of the languages there are: the same variant, or else the same language.
fn best(list: &[String], lang: &str) -> Option<String> {
    let same = |a: &String| a.replace('_', "-").eq_ignore_ascii_case(lang);
    let near = |a: &&String| primary(a).eq_ignore_ascii_case(primary(lang)) && !twinphrase_engine::formats::is_east_asian(lang);
    list.iter().find(|a| same(a)).or_else(|| list.iter().find(near)).cloned()
}

impl Speller {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir, system: System::default(), open: Mutex::default() }
    }
    fn added(&self) -> Vec<String> {
        let mut l: Vec<String> = std::fs::read_dir(&self.dir).into_iter().flatten().flatten().filter_map(|e| Some(e.file_name().to_string_lossy().strip_suffix(".dic")?.to_string())).collect();
        l.sort();
        l
    }
    pub fn languages(&self) -> Languages {
        let mut windows = self.system.languages();
        windows.sort();
        Languages { windows, added: self.added() }
    }
    fn dictionary(&self, name: &str) -> Option<Arc<Dictionary>> {
        if let Some(d) = lock(&self.open).get(name) {
            return Some(d.clone());
        }
        let d = Arc::new(read(&self.dir.join(format!("{name}.aff")), &self.dir.join(format!("{name}.dic"))).ok()?);
        lock(&self.open).insert(name.into(), d.clone());
        Some(d)
    }
    /// A dictionary the user added goes before the one from Windows.
    fn pick(&self, lang: &str) -> Option<(Option<Arc<Dictionary>>, String)> {
        if let Some(n) = best(&self.added(), lang) {
            return Some((self.dictionary(&n), n));
        }
        best(&self.system.languages(), lang).map(|n| (None, n))
    }
}

fn read(aff: &Path, dic: &Path) -> Result<Dictionary> {
    let text = |p: &Path| -> Result<Vec<u8>> { Ok(std::fs::read(p)?) };
    let (a, d) = (text(aff)?, text(dic)?);
    // Older dictionaries name their encoding in the affix file.
    let named = String::from_utf8_lossy(&a).lines().find_map(|l| l.strip_prefix("SET ").map(|s| s.trim().to_string()));
    let plain = |b: &[u8]| twinphrase_engine::encoding::decode(b, |_| named.clone()).text;
    Dictionary::new(&plain(&a), &plain(&d)).map_err(|e| AppError::input("This is not a Hunspell dictionary that Twinphrase can read.").hint("Choose the .dic file that has an .aff file of the same name beside it.").detail(e))
}

#[derive(Debug, Serialize)]
pub struct Spelling {
    /// False when there is no dictionary for the language.
    pub available: bool,
    pub wrong: Vec<(usize, usize)>,
}
pub fn check(app: &App, lang: &str, text: &str) -> Result<Spelling> {
    let Some((own, name)) = app.speller.pick(lang) else { return Ok(Spelling { available: false, wrong: vec![] }) };
    let mut wrong = match own {
        Some(d) => {
            let mut out = vec![];
            for w in words::split(text) {
                let skip = !w.letters || w.text.chars().any(|c| c.is_numeric()) || !w.text.chars().any(char::is_alphabetic);
                let plain = w.text.replace('’', "'");
                // "l’eau" is right if its parts are.
                if skip || d.check(&plain) || plain.split_once('\'').is_some_and(|(a, b)| (d.check(a) || d.check(&format!("{a}'"))) && d.check(b)) {
                    continue;
                }
                out.push((inline::byte_to_utf16(text, w.at), inline::byte_to_utf16(text, w.at + w.text.len())));
            }
            out
        }
        None => app.speller.system.check(&name, text),
    };
    if !wrong.is_empty() {
        let units: Vec<u16> = text.encode_utf16().collect();
        let c = app.read();
        let mut st = c.prepare_cached("SELECT 1 FROM word WHERE lang=? AND word=?")?;
        let l = primary(lang).to_lowercase();
        let mut keep = vec![];
        for r in wrong {
            let w = units.get(r.0..r.1).map(String::from_utf16_lossy).unwrap_or_default();
            // Web addresses and codes such as "X-200" are not words.
            if !w.chars().any(|c| c.is_numeric()) && !st.exists([l.as_str(), w.as_str()])? {
                keep.push(r);
            }
        }
        wrong = keep;
    }
    Ok(Spelling { available: true, wrong })
}
pub fn suggest(app: &App, lang: &str, word: &str) -> Vec<String> {
    let mut out = match app.speller.pick(lang) {
        Some((Some(d), _)) => {
            let mut l = vec![];
            d.suggest(word, &mut l);
            l
        }
        Some((None, n)) => app.speller.system.suggest(&n, word),
        None => vec![],
    };
    out.truncate(7);
    out
}
pub fn learn(app: &App, lang: &str, word: &str, on: bool) -> Result<()> {
    let (l, w) = (primary(lang).to_lowercase(), word.trim());
    let c = app.db();
    if on { c.execute("INSERT OR IGNORE INTO word VALUES(?,?)", [&l, w])? } else { c.execute("DELETE FROM word WHERE lang=? AND word=?", [&l, w])? };
    Ok(())
}
pub fn learned(app: &App) -> Result<Vec<(String, String)>> {
    Ok(app.read().prepare("SELECT lang,word FROM word ORDER BY lang,word")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
}
/// Copies a dictionary into the data folder. Its name says the language, as in `de_AT.dic`.
pub fn add(app: &App, dic: &Path) -> Result<String> {
    let aff = dic.with_extension("aff");
    if !dic.extension().is_some_and(|e| e.eq_ignore_ascii_case("dic")) || !aff.exists() {
        return Err(AppError::input("The dictionary is not complete.").hint("Choose the .dic file that has an .aff file of the same name beside it."));
    }
    let name = dic.file_stem().unwrap_or_default().to_string_lossy().replace('_', "-");
    let lang: String = name.split('-').take(2).collect::<Vec<_>>().join("-");
    if !(2..=3).contains(&primary(&lang).len()) || !lang.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(AppError::input("The name of this file does not say which language it is for.").hint("Rename both files to the language, such as de_AT.dic and de_AT.aff, then add them again."));
    }
    read(&aff, dic)?;
    std::fs::create_dir_all(&app.speller.dir)?;
    std::fs::copy(&aff, app.speller.dir.join(format!("{lang}.aff")))?;
    std::fs::copy(dic, app.speller.dir.join(format!("{lang}.dic")))?;
    lock(&app.speller.open).remove(&lang);
    Ok(lang)
}
pub fn remove(app: &App, lang: &str) -> Result<()> {
    if !app.speller.added().iter().any(|l| l == lang) {
        return Err(AppError::gone("dictionary"));
    }
    std::fs::remove_file(app.speller.dir.join(format!("{lang}.dic")))?;
    std::fs::remove_file(app.speller.dir.join(format!("{lang}.aff")))?;
    lock(&app.speller.open).remove(lang);
    Ok(())
}
