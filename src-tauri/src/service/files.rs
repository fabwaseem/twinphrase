// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Files of a project: adding them, and writing them back out translated.
use super::segments::{self, CONFIRMED, DRAFT, NEW, Segment};
use super::{App, Job, lock, now};
use crate::error::{AppError, ErrorKind, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use twinphrase_engine::formats::{self, Done, EXTENSIONS, Extract, Format, Options, State};
use twinphrase_engine::inline::{self, Inline, Seg};
use twinphrase_engine::segment;

/// The page may only name files that the user picked in a Windows dialog or dropped on the window.
#[derive(Default)]
pub struct Approved(Mutex<HashSet<PathBuf>>);
impl Approved {
    pub fn add(&self, path: &Path) {
        lock(&self.0).insert(path.to_path_buf());
    }
    pub fn check(&self, path: &str) -> Result<PathBuf> {
        let p = PathBuf::from(path);
        let list = lock(&self.0);
        // A chosen folder covers what is directly in it.
        if list.contains(&p) || p.parent().is_some_and(|d| list.contains(d)) {
            return Ok(p);
        }
        Err(AppError::input("Twinphrase has not been given access to that file.").hint("Choose the file again."))
    }
}

pub fn part_name(path: &Path) -> PathBuf {
    let mut n = path.file_name().unwrap_or_default().to_os_string();
    n.push(".part");
    path.with_file_name(n)
}
/// The old file stays until the new one is complete.
pub fn write_whole(path: &Path, bytes: &[u8]) -> Result<()> {
    let part = part_name(path);
    let done = std::fs::write(&part, bytes).and_then(|()| std::fs::rename(&part, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    Ok(done?)
}

const LARGEST: u64 = 300 << 20;
pub(super) fn read(path: &Path) -> Result<Vec<u8>> {
    if std::fs::metadata(path)?.len() > LARGEST {
        return Err(AppError::new(ErrorKind::File, "This file is larger than 300 MB.").hint("Split it into smaller files first."));
    }
    Ok(std::fs::read(path)?)
}
pub(super) fn name_of(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub path: String,
    pub name: String,
    pub size: u64,
    pub format: Option<Format>,
    pub src: String,
    pub tgt: String,
    pub problem: Option<AppError>,
}
/// Looks at files before a project is made. Folders give the files in them that can be read.
pub fn inspect(app: &App, paths: &[String]) -> Result<Vec<Found>> {
    let mut list = vec![];
    for p in paths {
        let p = app.files.check(p)?;
        if p.is_dir() { walk(&p, 0, &mut list) } else { list.push(p) }
    }
    Ok(list.into_iter().map(|p| {
        app.files.add(&p);
        let mut f = Found { path: p.display().to_string(), name: name_of(&p), size: 0, format: None, src: String::new(), tgt: String::new(), problem: None };
        match read(&p).and_then(|b| Ok((Format::detect(&f.name, &b)?, b))) {
            Ok((format, b)) => {
                f.size = b.len() as u64;
                f.format = Some(format);
                match format {
                    Format::Xliff | Format::Xliff2 | Format::Sdlxliff => (f.src, f.tgt) = formats::xliff::languages(&b).unwrap_or_default(),
                    Format::Po => f.tgt = formats::po::language(&b).unwrap_or_default(),
                    _ => f.src = formats::language(format, &b).unwrap_or_default(),
                }
            }
            Err(e) => f.problem = Some(e),
        }
        f
    }).collect())
}
fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(d) = std::fs::read_dir(dir) else { return };
    let mut all: Vec<PathBuf> = d.flatten().map(|e| e.path()).collect();
    all.sort();
    for p in all {
        if out.len() >= 1000 {
            return;
        }
        let name = name_of(&p);
        if p.is_dir() && depth < 5 && !p.is_symlink() {
            walk(&p, depth + 1, out);
        } else if !name.starts_with("~$") && p.extension().is_some_and(|e| EXTENSIONS.contains(&e.to_string_lossy().to_lowercase().as_str())) {
            out.push(p);
        }
    }
}

/// Tags before, tags after.
type Wrap = (Seg, Seg);
/// What the preview needs besides the segments.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Preview {
    pub html: String,
    pub pictures: HashMap<usize, HashMap<u32, String>>,
    /// Text without letters, which has no segment.
    pub fixed: HashMap<usize, Seg>,
    pub wrap: HashMap<usize, Wrap>,
    pub same: HashMap<usize, usize>,
    /// Spaces around the sentences: unit, then one (before, after) for each.
    #[serde(default)]
    pub gaps: HashMap<i64, Vec<(String, String)>>,
    #[serde(default)]
    pub css: HashMap<i64, String>,
}

pub fn languages(c: &Connection, project: i64) -> Result<(String, String)> {
    c.query_row("SELECT src,tgt FROM project WHERE id=?", [project], |r| Ok((r.get(0)?, r.get(1)?))).optional()?.ok_or_else(|| AppError::gone("project"))
}

pub fn add(app: &App, project: i64, path: &Path) -> Result<i64> {
    let bytes = read(path)?;
    let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
    add_bytes(app, project, &name_of(path), &folder, &bytes)
}

pub fn add_bytes(app: &App, project: i64, name: &str, folder: &str, bytes: &[u8]) -> Result<i64> {
    let ready = prepare(app, project, name, bytes)?;
    let mut c = app.db();
    let t = c.transaction()?;
    let id = store(&t, project, name, folder, bytes, ready)?;
    t.commit()?;
    Ok(id)
}

/// A file that was read and fits the project, before it is stored.
pub(super) struct Ready {
    format: Format,
    x: Extract,
    src: String,
    extra: Vec<String>,
}
pub(super) fn prepare(app: &App, project: i64, name: &str, bytes: &[u8]) -> Result<Ready> {
    let (src, tgt) = languages(&app.read(), project)?;
    let extra: Vec<String> = app.settings()?.abbreviations.lines().map(|l| l.trim().trim_end_matches('.').to_lowercase()).filter(|l| !l.is_empty()).collect();
    let format = Format::detect(name, bytes)?;
    if format.bilingual() {
        fits(format, bytes, &src, &tgt)?;
    }
    let x = formats::extract(format, bytes, &Options::new(&src, &tgt))?;
    if x.units.iter().all(|u| !inline::has_letters(&u.body)) {
        return Err(AppError::new(ErrorKind::File, "There is no text to translate in this file.").hint("Check that it is the right file. Text inside pictures cannot be read."));
    }
    Ok(Ready { format, x, src, extra })
}

/// A bilingual file for another language pair would be written back with the wrong labels.
fn fits(f: Format, bytes: &[u8], src: &str, tgt: &str) -> Result<()> {
    let (a, b) = if f == Format::Po { (String::new(), formats::po::language(bytes).unwrap_or_default()) } else { formats::xliff::languages(bytes).unwrap_or_default() };
    let differs = |x: &str, y: &str| !x.is_empty() && !segment::primary(x).eq_ignore_ascii_case(segment::primary(y));
    if differs(&a, src) || differs(&b, tgt) {
        let named = [a, b].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" to ");
        return Err(AppError::new(ErrorKind::File, format!("This file is for {named}, and the project is {src} to {tgt}.")).hint("Make a project with the languages of the file, then add it there."));
    }
    Ok(())
}

pub(super) fn store(c: &Connection, project: i64, name: &str, folder: &str, bytes: &[u8], r: Ready) -> Result<i64> {
    let Ready { format, x, src, extra } = r;
    let mut p = Preview { html: x.preview, pictures: x.pictures, ..Preview::default() };
    let kind = serde_json::to_value(format)?;
    c.execute("INSERT INTO file(project_id,name,format,folder,bytes,preview,warnings,added) VALUES(?,?,?,?,?,'',?,?)", params![project, name, kind.as_str(), folder, bytes, serde_json::to_string(&x.warnings)?, now()])?;
    let file = c.last_insert_rowid();
    let mut put_unit = c.prepare("INSERT INTO unit(file_id,idx,key,tags,note,max_len,css) VALUES(?,?,?,?,?,?,?)")?;
    let mut id = segments::next_id(c)? - 1;
    for (i, u) in x.units.into_iter().enumerate() {
        let n = i as i64;
        if let Some(o) = u.same_as {
            p.same.insert(i, o);
            continue;
        }
        put_unit.execute(params![file, n, u.key, serde_json::to_string(&u.tags)?, u.note, u.max_len, u.css])?;
        if !u.lead.is_empty() || !u.trail.is_empty() {
            p.wrap.insert(i, (u.lead.clone(), u.trail.clone()));
        }
        let letters = inline::has_letters(&u.body);
        if !letters && !(format.bilingual() && !inline::is_blank(&u.body)) {
            p.fixed.insert(i, u.body);
            continue;
        }
        let whole = !u.split || u.target.is_some();
        let parts = if whole {
            let (pre, body, post) = inline::trim(u.body);
            vec![segment::Sentence { pre, body, post }]
        } else {
            segment::split(&u.body, &src, &extra)
        };
        for (k, s) in parts.into_iter().enumerate() {
            id += 1;
            let (mut target, mut status, mut origin) = (vec![], NEW, "");
            if let Some((t, state)) = u.target.as_ref().filter(|t| !inline::is_blank(&t.0) || !inline::tags(&t.0).is_empty()) {
                target = inline::trim(t.clone()).1;
                status = if *state == State::Confirmed { CONFIRMED } else { DRAFT };
                origin = "file";
            } else if !letters {
                // Numbers in a client's bilingual file still need a target.
                (target, status, origin) = (s.body.clone(), DRAFT, "same");
            }
            let words = segments::words(&s.body);
            segments::put(c, &Segment { id, file, unit: n, sub: k as i64, hash: inline::hash(&s.body), source: s.body, target, status, origin: origin.into(), score: 0, pre: s.pre, post: s.post, locked: u.locked, comment: String::new(), changed: now(), words })?;
        }
    }
    crate::db::set_setting(c, "last segment", Some(&id.to_string()))?;
    c.execute("UPDATE file SET preview=? WHERE id=?", params![serde_json::to_string(&p)?, file])?;
    Ok(file)
}

pub fn remove(app: &App, file: i64) -> Result<()> {
    let project = segments::project_of(&app.read(), file)?;
    app.db().execute("DELETE FROM file WHERE id=?", [file])?;
    // Undo steps may point into the removed file.
    lock(&app.history).remove(&project);
    Ok(())
}

pub fn preview(app: &App, file: i64) -> Result<Preview> {
    let c = app.read();
    let text: String = c.query_row("SELECT preview FROM file WHERE id=?", [file], |r| r.get(0)).optional()?.ok_or_else(|| AppError::gone("file"))?;
    let mut p: Preview = serde_json::from_str(&text)?;
    let mut q = c.prepare("SELECT unit,pre,post FROM segment WHERE file_id=? ORDER BY unit,sub")?;
    let mut rows = q.query([file])?;
    while let Some(r) = rows.next()? {
        p.gaps.entry(r.get(0)?).or_default().push((r.get(1)?, r.get(2)?));
    }
    p.css = c.prepare("SELECT idx,css FROM unit WHERE file_id=? AND css<>''")?.query_map([file], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(p)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exported {
    pub path: String,
    pub segments: usize,
    pub untranslated: usize,
    pub drafts: usize,
    pub warnings: Vec<String>,
}

/// `Manual.docx` for French of France becomes `Manual_fr-FR.docx`.
pub fn translated_name(name: &str, tgt: &str) -> String {
    match name.rsplit_once('.') {
        Some((a, b)) if !a.is_empty() => format!("{a}_{tgt}.{b}"),
        _ => format!("{name}_{tgt}"),
    }
}

/// Makes the translated file. What has no translation yet keeps its source text.
pub fn build(app: &App, file: i64) -> Result<(Vec<u8>, Exported)> {
    let (bytes, format, name, project, segs) = {
        let c = app.read();
        let row: (Vec<u8>, String, String, i64) = c.query_row("SELECT bytes,format,name,project_id FROM file WHERE id=?", [file], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?.ok_or_else(|| AppError::gone("file"))?;
        (row.0, row.1, row.2, row.3, segments::of_file(&c, file)?)
    };
    let format: Format = serde_json::from_value(format.into())?;
    let (src, tgt) = languages(&app.read(), project)?;
    let o = Options::new(&src, &tgt);
    let mut out = Exported { path: String::new(), segments: segs.len(), untranslated: segs.iter().filter(|s| s.target.is_empty()).count(), drafts: segs.iter().filter(|s| s.status == DRAFT).count(), warnings: vec![] };
    let mut units: BTreeMap<usize, Vec<&Segment>> = BTreeMap::new();
    for s in &segs {
        units.entry(s.unit as usize).or_default().push(s);
    }
    let asian = formats::is_east_asian(&tgt);
    let done: HashMap<usize, Done> = units.into_iter().filter(|(_, l)| l.iter().any(|s| !s.target.is_empty())).map(|(i, l)| {
        let mut body = vec![];
        for (k, s) in l.iter().enumerate() {
            // Chinese and Japanese put no space between sentences.
            let gap = |g: &str, inner: bool| if inner && asian && !s.target.is_empty() && g == " " { String::new() } else { g.to_string() };
            body.push(Inline::Text(gap(&s.pre, k > 0)));
            body.extend(if s.target.is_empty() { s.source.clone() } else { s.target.clone() });
            body.push(Inline::Text(gap(&s.post, k + 1 < l.len())));
        }
        let state = if l.iter().all(|s| s.status == CONFIRMED) { State::Confirmed } else { State::Draft };
        (i, Done { body: inline::tidy(body), state })
    }).collect();
    let merged = formats::merge(format, &bytes, &o, &|i| done.get(&i).cloned())?;
    out.warnings = merged.warnings;
    // Open the result the way a customer would, before it can replace anything.
    let again = formats::extract(format, &merged.bytes, &o).map_err(|e| AppError::new(ErrorKind::File, format!("The translated copy of {name} could not be read back, so it was not saved.")).hint("Your translation is safe. Run the checks and look at tags that are missing or crossed.").detail(e.message))?;
    let before = formats::extract(format, &bytes, &o)?;
    if again.units.len() < before.units.len() {
        out.warnings.push(format!("The translated file has {} passages and the original has {}. Compare the two before you deliver.", again.units.len(), before.units.len()));
    }
    out.path = translated_name(&name, &tgt);
    Ok((merged.bytes, out))
}

pub fn export(app: &App, file: i64, path: &Path) -> Result<Exported> {
    let (bytes, mut e) = build(app, file)?;
    write_whole(path, &bytes)?;
    e.path = path.display().to_string();
    Ok(e)
}

/// Writes every file of a project into a folder. Files already there are not replaced.
pub fn export_all(app: &App, project: i64, folder: &Path, job: &Job) -> Result<Vec<Exported>> {
    let ids: Vec<i64> = app.read().prepare("SELECT id FROM file WHERE project_id=? AND newer IS NULL ORDER BY name")?.query_map([project], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut out = vec![];
    for (i, id) in ids.iter().enumerate() {
        job.step(i, ids.len())?;
        let (bytes, mut e) = build(app, *id)?;
        let path = free_name(folder, &e.path);
        write_whole(&path, &bytes)?;
        e.path = path.display().to_string();
        out.push(e);
    }
    Ok(out)
}
pub fn free_name(folder: &Path, name: &str) -> PathBuf {
    let (a, b) = name.rsplit_once('.').map_or((name, String::new()), |(a, b)| (a, format!(".{b}")));
    (1..).map(|n| folder.join(if n == 1 { name.to_string() } else { format!("{a} ({n}){b}") })).find(|p| !p.exists()).unwrap_or_else(|| folder.join(name))
}
