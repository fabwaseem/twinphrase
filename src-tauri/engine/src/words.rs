// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Cutting text into words, the same way everywhere: for matching, terms, checks and counts.
use rust_stemmers::{Algorithm, Stemmer};
use unicode_normalization::UnicodeNormalization;
use unicode_segmentation::UnicodeSegmentation;

/// Scripts written without spaces are compared letter by letter.
pub fn is_wide(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF | 0x31F0..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF66..=0xFF9F | 0x20000..=0x3FFFF
        | 0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word<'a> {
    /// Byte position in the text.
    pub at: usize,
    pub text: &'a str,
    /// A word or number, not a mark.
    pub letters: bool,
}

/// Words, numbers and punctuation marks, without white space.
pub fn split(s: &str) -> Vec<Word<'_>> {
    let mut out = Vec::with_capacity(s.len() / 5 + 1);
    for (at, w) in s.split_word_bound_indices() {
        if w.chars().all(|c| c.is_whitespace() || c == '\u{200B}') {
            continue;
        }
        if w.chars().any(is_wide) {
            for (i, g) in w.grapheme_indices(true) {
                out.push(Word { at: at + i, text: g, letters: g.chars().any(char::is_alphanumeric) });
            }
        } else {
            out.push(Word { at, text: w, letters: w.chars().any(char::is_alphanumeric) });
        }
    }
    out
}

/// Letters compared without case and width.
pub fn fold(s: &str) -> String {
    if s.is_ascii() { s.to_ascii_lowercase() } else { s.nfkc().flat_map(char::to_lowercase).collect() }
}

pub struct Stems(Option<Stemmer>);
impl Stems {
    pub fn new(lang: &str) -> Self {
        let a = match crate::segment::primary(lang) {
            "ar" => Algorithm::Arabic,
            "da" => Algorithm::Danish,
            "nl" => Algorithm::Dutch,
            "en" => Algorithm::English,
            "fi" => Algorithm::Finnish,
            "fr" => Algorithm::French,
            "de" => Algorithm::German,
            "el" => Algorithm::Greek,
            "hu" => Algorithm::Hungarian,
            "it" => Algorithm::Italian,
            "no" | "nb" | "nn" => Algorithm::Norwegian,
            "pt" => Algorithm::Portuguese,
            "ro" => Algorithm::Romanian,
            "ru" => Algorithm::Russian,
            "es" => Algorithm::Spanish,
            "sv" => Algorithm::Swedish,
            "ta" => Algorithm::Tamil,
            "tr" => Algorithm::Turkish,
            _ => return Self(None),
        };
        Self(Some(Stemmer::create(a)))
    }
    pub fn stem(&self, word: &str) -> String {
        let w = fold(word);
        match &self.0 {
            // Short words and codes such as "HDMI2" have no endings to take off.
            Some(s) if w.chars().count() > 3 && w.chars().all(char::is_alphabetic) => s.stem(&w).into_owned(),
            _ => w,
        }
    }
}

/// How many words a customer pays for. Languages without spaces count characters.
pub fn count(s: &str) -> usize {
    split(s).iter().filter(|w| w.letters).count()
}

/// Small letters without accents, for putting headings in order.
pub fn bare(s: &str) -> String {
    use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};
    let s: String = s.nfd().filter(|c| !is_combining_mark(*c)).collect::<String>().nfc().flat_map(char::to_lowercase).collect();
    s.trim_start_matches(|c: char| !c.is_alphanumeric()).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_in_many_scripts() {
        let w = |s| split(s).iter().map(|w| w.text.to_string()).collect::<Vec<_>>();
        assert_eq!(w("It's 3.50 €, l’eau!"), ["It's", "3.50", "€", ",", "l’eau", "!"]);
        assert_eq!(w("日本語テスト"), ["日", "本", "語", "テ", "ス", "ト"]);
        assert_eq!(w("مرحبا بالعالم"), ["مرحبا", "بالعالم"]);
        assert_eq!(count("One, two — three 4."), 4);
        assert_eq!(count("これは5本。"), 5);
        assert_eq!(fold("ＡＢＣ Straße"), "abc straße");
    }
    #[test]
    fn stems() {
        let de = Stems::new("de-DE");
        assert_eq!(de.stem("Verträge"), de.stem("Vertrages"));
        assert_eq!(Stems::new("ja").stem("契約"), "契約");
    }
}
