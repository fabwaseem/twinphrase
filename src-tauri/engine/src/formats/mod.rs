// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! File formats. Each one reads a file into units of translatable text and writes a copy of
//! the original file with translations spliced in. Units come out in the same order every
//! time, so the original file is all that has to be kept.
pub mod docx;
pub mod html;
pub mod json;
pub mod office;
pub mod placeholders;
pub mod po;
pub mod pptx;
pub mod subtitles;
pub mod txt;
pub mod xliff;
pub mod xliff2;
pub mod xlsx;
pub mod zipped;

use crate::error::{Error, Result};
use crate::inline::{Inline, Kind, Seg, TagInfo, fit, hoist, tidy};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    #[default]
    New,
    Draft,
    Confirmed,
}

#[derive(Debug, Clone, Default)]
pub struct Unit {
    /// Names the text inside its file: a JSON path, a cell, a message context.
    pub key: String,
    pub body: Seg,
    /// Tags around the text that the translator never sees.
    pub lead: Seg,
    pub trail: Seg,
    pub tags: Vec<TagInfo>,
    /// A translation the file already had.
    pub target: Option<(Seg, State)>,
    /// Paragraph text is cut into sentences. Entries of bilingual files are not.
    pub split: bool,
    pub locked: bool,
    pub note: String,
    pub max_len: Option<u32>,
    /// Paragraph formatting for the preview.
    pub css: String,
    /// The same text stored twice in the file. It gets the translation of the other one.
    pub same_as: Option<usize>,
}

impl Unit {
    pub fn new(key: impl Into<String>, body: Seg) -> Self {
        Self { key: key.into(), body: tidy(body), split: true, ..Self::default() }
    }
    pub fn hoisted(mut self) -> Self {
        let (a, b, c) = hoist(std::mem::take(&mut self.body));
        (self.lead, self.body, self.trail) = (a, b, c);
        self
    }
    pub fn optional(&self, n: u32) -> bool {
        self.tags.iter().any(|t| t.n == n && t.optional)
    }
    /// The full content to write, with the hidden tags back in place.
    pub fn complete(&self, body: &[Inline], fixes: &mut usize) -> Seg {
        let (body, n) = fit(body, &self.body, &|n| self.optional(n));
        *fixes += n;
        let mut all = self.lead.clone();
        all.extend(body);
        all.extend(self.trail.iter().cloned());
        all
    }
}

#[derive(Debug, Clone, Default)]
pub struct Extract {
    pub units: Vec<Unit>,
    /// A safe HTML page. `<tp-u data-u="5"></tp-u>` marks where unit 5 goes.
    pub preview: String,
    /// What a tag without text looks like in the preview, by unit and tag number.
    pub pictures: HashMap<usize, HashMap<u32, String>>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub src: String,
    pub tgt: String,
}
impl Options {
    pub fn new(src: &str, tgt: &str) -> Self {
        Self { src: src.into(), tgt: tgt.into() }
    }
    pub fn rtl(&self) -> bool {
        is_rtl(&self.tgt)
    }
}
pub fn is_rtl(lang: &str) -> bool {
    matches!(crate::segment::primary(lang), "ar" | "he" | "iw" | "fa" | "ur" | "ps" | "sd" | "ug" | "yi" | "ckb" | "dv")
}
pub fn is_east_asian(lang: &str) -> bool {
    matches!(crate::segment::primary(lang), "ja" | "zh" | "ko" | "yue")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Done {
    pub body: Seg,
    pub state: State,
}
/// The translation of a unit, or nothing if it has none yet.
pub type Get<'a> = dyn Fn(usize) -> Option<Done> + 'a;

#[derive(Debug, Default)]
pub struct Merged {
    pub bytes: Vec<u8>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Docx,
    Xlsx,
    Pptx,
    Html,
    Txt,
    Srt,
    Vtt,
    Po,
    Json,
    Xliff,
    Xliff2,
    Sdlxliff,
}

pub const EXTENSIONS: &[&str] = &["docx", "docm", "xlsx", "xlsm", "pptx", "pptm", "html", "htm", "xhtml", "txt", "srt", "vtt", "po", "pot", "json", "xlf", "xliff", "sdlxliff"];

impl Format {
    pub fn detect(name: &str, bytes: &[u8]) -> Result<Self> {
        let ext = name.rsplit('.').next().unwrap_or("").to_lowercase();
        let zip = bytes.starts_with(b"PK");
        let old = bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]);
        if old && matches!(ext.as_str(), "docx" | "xlsx" | "pptx" | "docm" | "xlsm" | "pptm") {
            return Err(Error::new("This file is protected with a password.", "Open it in Office, remove the password under File, Info, and add it again."));
        }
        let office = |f, what: &str| if zip { Ok(f) } else { Err(Error::damaged(what, "It is not a ZIP package")) };
        match ext.as_str() {
            "docx" | "docm" => office(Self::Docx, "Word"),
            "xlsx" | "xlsm" => office(Self::Xlsx, "Excel"),
            "pptx" | "pptm" => office(Self::Pptx, "PowerPoint"),
            "html" | "htm" | "xhtml" => Ok(Self::Html),
            "txt" => Ok(Self::Txt),
            "srt" => Ok(Self::Srt),
            "vtt" => Ok(Self::Vtt),
            "po" | "pot" => Ok(Self::Po),
            "json" => Ok(Self::Json),
            "sdlxliff" => Ok(Self::Sdlxliff),
            "xlf" | "xliff" => xliff::version(bytes),
            "doc" | "xls" | "ppt" | "rtf" | "odt" => Err(Error::new(format!("Twinphrase cannot read .{ext} files."), "Open the file in Word, Excel or PowerPoint and save it as .docx, .xlsx or .pptx.")),
            _ => Err(Error::new(format!("Twinphrase cannot read .{ext} files."), "Add DOCX, XLSX, PPTX, HTML, TXT, SRT, VTT, PO, JSON, XLIFF or SDLXLIFF files.")),
        }
    }
    /// The file carries both languages.
    pub fn bilingual(self) -> bool {
        matches!(self, Self::Po | Self::Xliff | Self::Xliff2 | Self::Sdlxliff)
    }
}

/// The language a document says it is written in, or nothing.
pub fn language(f: Format, bytes: &[u8]) -> Option<String> {
    let after = |text: &str, mark: &str| -> Option<String> {
        let rest = &text[text.find(mark)? + mark.len()..];
        let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
        let code = rest[1..].split(quote).next()?;
        (code.len() < 20 && code.chars().next()?.is_ascii_alphabetic() && code.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')).then(|| code.to_string())
    };
    match f {
        Format::Html => {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(4096)]).to_lowercase();
            let tag = &head[head.find("<html")?..];
            after(&tag[..tag.find('>')?], " lang=")
        }
        Format::Docx => {
            let styles = zipped::Package::open(bytes, "Word").ok()?.text("word/styles.xml").ok()??;
            let lang = &styles[styles.find("<w:lang ")?..];
            after(&lang[..lang.find('>')?], "w:val=")
        }
        Format::Pptx => after(&zipped::Package::open(bytes, "PowerPoint").ok()?.text("ppt/slides/slide1.xml").ok()??, " lang="),
        _ => None,
    }
}

pub fn extract(f: Format, bytes: &[u8], o: &Options) -> Result<Extract> {
    let mut e = match f {
        Format::Docx => docx::extract(bytes, o),
        Format::Xlsx => xlsx::extract(bytes, o),
        Format::Pptx => pptx::extract(bytes, o),
        Format::Html => html::extract(bytes, o),
        Format::Txt => txt::extract(bytes, o),
        Format::Srt | Format::Vtt => subtitles::extract(bytes, o),
        Format::Po => po::extract(bytes, o),
        Format::Json => json::extract(bytes, o),
        Format::Xliff | Format::Sdlxliff => xliff::extract(bytes, o),
        Format::Xliff2 => xliff2::extract(bytes, o),
    }?;
    if e.preview.is_empty() {
        e.preview = list_preview(&e.units);
    }
    Ok(e)
}

pub fn merge(f: Format, bytes: &[u8], o: &Options, get: &Get) -> Result<Merged> {
    match f {
        Format::Docx => docx::merge(bytes, o, get),
        Format::Xlsx => xlsx::merge(bytes, o, get),
        Format::Pptx => pptx::merge(bytes, o, get),
        Format::Html => html::merge(bytes, o, get),
        Format::Txt => txt::merge(bytes, o, get),
        Format::Srt | Format::Vtt => subtitles::merge(bytes, o, get),
        Format::Po => po::merge(bytes, o, get),
        Format::Json => json::merge(bytes, o, get),
        Format::Xliff | Format::Sdlxliff => xliff::merge(bytes, o, get),
        Format::Xliff2 => xliff2::merge(bytes, o, get),
    }
}

pub fn fixes_warning(n: usize) -> Option<String> {
    (n > 0).then(|| format!("{n} tag{} missing or misplaced and put right in the exported file. Run the checks to see where.", if n == 1 { " was" } else { "s were" }))
}

/// For files with no page of their own: the entries one under another.
fn list_preview(units: &[Unit]) -> String {
    let mut h = String::from("<div class=\"entries\">");
    for (i, u) in units.iter().enumerate() {
        h.push_str(&format!("<section><small>{}</small><p><tp-u data-u=\"{i}\"></tp-u></p></section>", crate::xml::escape(&u.key)));
    }
    h + "</div>"
}

/// Tags that stand for a stretch of code, for formats where text and code are mixed.
pub struct Codes {
    pub tags: Vec<TagInfo>,
    pub raw: HashMap<(u32, Kind), String>,
}
impl Codes {
    pub fn new() -> Self {
        Self { tags: vec![], raw: HashMap::new() }
    }
    pub fn add(&mut self, label: &str, title: &str) -> u32 {
        let n = self.tags.len() as u32 + 1;
        self.tags.push(TagInfo { n, label: label.into(), title: title.into(), ..TagInfo::default() });
        n
    }
    pub fn write(&self, seg: &[Inline], text: impl Fn(&str) -> String) -> String {
        seg.iter()
            .map(|i| match i {
                Inline::Text(t) => text(t),
                Inline::Tag(n, k) => self.raw.get(&(*n, *k)).cloned().unwrap_or_default(),
            })
            .collect()
    }
}
impl Default for Codes {
    fn default() -> Self {
        Self::new()
    }
}

pub fn shorten(s: &str, max: usize) -> String {
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.chars().count() <= max { s } else { s.chars().take(max - 1).chain(['…']).collect() }
}

pub fn moved_to_utf8(from: &str) -> String {
    format!("The original encoding ({from}) cannot hold every letter of the translation, so the file was saved as UTF-8.")
}

#[cfg(test)]
mod language_tests {
    use super::Format;
    #[test]
    fn documents_say_their_language() {
        assert_eq!(super::language(Format::Html, b"<!DOCTYPE html>\n<HTML class=x lang='de-AT'><p>Hallo").as_deref(), Some("de-at"));
        assert_eq!(super::language(Format::Html, "<html><p lang=\"fr\">é".as_bytes()), None);
        assert_eq!(super::language(Format::Docx, include_bytes!("../../../sample/Velora One quick start.docx")).as_deref(), Some("en-US"));
        assert_eq!(super::language(Format::Docx, b"no"), None);
    }
}
