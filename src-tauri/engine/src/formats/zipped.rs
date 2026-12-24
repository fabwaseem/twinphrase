// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Office files are ZIP packages. Parts that do not change are copied without unpacking.
use crate::error::{Error, Result};
use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use zip::{ZipArchive, ZipWriter};

pub struct Package<'a> {
    zip: ZipArchive<Cursor<&'a [u8]>>,
    what: &'static str,
}

/// More than any real document, and a stop for files made to fill the memory.
const LARGEST_PART: u64 = 256 << 20;

impl<'a> Package<'a> {
    pub fn open(bytes: &'a [u8], what: &'static str) -> Result<Self> {
        let zip = ZipArchive::new(Cursor::new(bytes)).map_err(|e| Error::damaged(what, e))?;
        Ok(Self { zip, what })
    }
    pub fn names(&self) -> Vec<String> {
        self.zip.file_names().flatten().map(|n| n.to_string()).collect()
    }
    pub fn bytes(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        let real = self.names().into_iter().find(|n| n.trim_start_matches('/').eq_ignore_ascii_case(name));
        let Some(real) = real else { return Ok(None) };
        let what = self.what;
        let f = self.zip.by_name(&real).map_err(|e| Error::damaged(what, e))?;
        if f.encrypted() {
            return Err(Error::new("This file is protected with a password.", "Remove the password in the program that made it, then add it again."));
        }
        let mut v = Vec::new();
        let n = f.take(LARGEST_PART).read_to_end(&mut v).map_err(|e| Error::damaged(what, e))?;
        if n as u64 == LARGEST_PART {
            return Err(Error::damaged(what, "One part is over 256 MB"));
        }
        Ok(Some(v))
    }
    pub fn text(&mut self, name: &str) -> Result<Option<String>> {
        Ok(self.bytes(name)?.map(|b| crate::encoding::decode(&b, |h| crate::encoding::named(h, "encoding")).text))
    }
    /// A copy with some parts replaced. Everything else is copied as it is, in the same order.
    pub fn with(&mut self, changed: &HashMap<String, String>) -> Result<Vec<u8>> {
        let what = self.what;
        let fail = |e: zip::result::ZipError| Error::damaged(what, e);
        let mut out = ZipWriter::new(Cursor::new(Vec::new()));
        for i in 0..self.zip.len() {
            let f = self.zip.by_index_raw(i).map_err(fail)?;
            let name = f.name().map_err(fail)?.to_string();
            match changed.get(&name) {
                Some(t) => {
                    let o = f.options();
                    drop(f);
                    out.start_file(name, o).map_err(fail)?;
                    // The part is written as UTF-8, whatever it was before.
                    out.write_all(declare_utf8(t).as_bytes()).map_err(|e| Error::damaged(what, e))?;
                }
                None => out.raw_copy_file(f).map_err(fail)?,
            }
        }
        Ok(out.finish().map_err(fail)?.into_inner())
    }
}

fn declare_utf8(t: &str) -> std::borrow::Cow<'_, str> {
    let head = t.split("?>").next().unwrap_or("");
    match crate::encoding::named(head, "encoding") {
        Some(e) if head.starts_with("<?xml") && !e.eq_ignore_ascii_case("utf-8") => t.replacen(&e, "UTF-8", 1).into(),
        _ => t.into(),
    }
}

/// The relationships of a part: id to (type, target path inside the package). Links to the
/// web keep their address and are marked.
pub fn relations(p: &mut Package, part: &str) -> Result<HashMap<String, Relation>> {
    let (dir, file) = part.rsplit_once('/').unwrap_or(("", part));
    let rels = format!("{}{}_rels/{file}.rels", dir, if dir.is_empty() { "" } else { "/" });
    let mut out = HashMap::new();
    let Some(t) = p.text(&rels)? else { return Ok(out) };
    let d = crate::xml::Dom::parse(&t)?;
    for r in d.els(d.root()) {
        let (Some(id), Some(target)) = (d.attr(r, "Id"), d.attr(r, "Target")) else { continue };
        let external = d.attr(r, "TargetMode").is_some_and(|m| m == "External");
        let kind = d.attr(r, "Type").unwrap_or_default().rsplit('/').next().unwrap_or("").to_string();
        let target = if external { target } else { resolve(dir, &target) };
        out.insert(id, Relation { kind, target, external });
    }
    Ok(out)
}
#[derive(Debug, Clone)]
pub struct Relation {
    pub kind: String,
    pub target: String,
    pub external: bool,
}

fn resolve(dir: &str, target: &str) -> String {
    if let Some(t) = target.strip_prefix('/') {
        return t.into();
    }
    let mut at: Vec<&str> = dir.split('/').filter(|s| !s.is_empty()).collect();
    for s in target.split('/') {
        match s {
            ".." => {
                at.pop();
            }
            "." | "" => {}
            s => at.push(s),
        }
    }
    at.join("/")
}

/// A small picture as a `data:` address, for the preview.
pub fn picture(p: &mut Package, path: &str) -> Option<String> {
    use base64::Engine;
    let kind = match path.rsplit('.').next()?.to_lowercase().as_str() {
        "png" => "png",
        "jpg" | "jpeg" => "jpeg",
        "gif" => "gif",
        "webp" => "webp",
        _ => return None,
    };
    let b = p.bytes(path).ok()??;
    (b.len() < 3_000_000).then(|| format!("data:image/{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(b)))
}
