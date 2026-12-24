// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Quality checks for one segment while typing, and for a whole project before delivery.
use super::segments::{self, Segment};
use super::termbase::{self, Bases, Link, LinkState};
use super::{App, Job, Settings};
use crate::error::Result;
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use twinphrase_engine::inline::{Seg, plain};
use twinphrase_engine::qa::{self, Check, Issue, Item};
use twinphrase_engine::terms::csv_line;

struct Pair {
    src: String,
    tgt: String,
}
fn slice(s: &str, r: (usize, usize)) -> String {
    String::from_utf16_lossy(&s.encode_utf16().skip(r.0).take(r.1 - r.0).collect::<Vec<_>>())
}

fn one(p: &Pair, bases: &Bases, set: &Settings, source: &Seg, target: &Seg, max_len: Option<u32>) -> (Vec<Issue>, Vec<Link>) {
    let mut out = qa::check(&Item { source, target, src: &p.src, tgt: &p.tgt, max_len, longest: set.longest.clamp(101, 1000) });
    let links = bases.links(source, target);
    if !out.iter().any(|i| i.check == Check::Missing) {
        let (s, t) = (plain(source), plain(target));
        for l in links.iter().filter(|l| l.kind == "term") {
            let best = l.offer.first().map(|o| format!(" Use “{o}”.")).unwrap_or_default();
            match (l.state, l.source, l.target) {
                (LinkState::Forbidden, _, Some(at)) => out.push(Issue { check: Check::Forbidden, message: format!("“{}” is a forbidden term.{best}", slice(&t, at)), at: Some(at) }),
                (LinkState::Missing, Some(at), _) => out.push(Issue { check: Check::Terms, message: format!("“{}” should be translated as “{}”.", slice(&s, at), l.offer.join("” or “")), at: None }),
                _ => {}
            }
        }
    }
    out.retain(|i| set.checks.contains(&i.check));
    (out, links)
}

fn max_len(c: &Connection, s: &Segment) -> Result<Option<u32>> {
    // A limit is for the whole text, so it says nothing about one sentence of several.
    Ok(c.prepare_cached("SELECT max_len FROM unit WHERE file_id=?1 AND idx=?2 AND (SELECT COUNT(*) FROM segment WHERE file_id=?1 AND unit=?2)=1")?.query_row([s.file, s.unit], |r| r.get(0)).or_else(|e| if e == rusqlite::Error::QueryReturnedNoRows { Ok(None) } else { Err(e) })?)
}
fn ignored(c: &Connection, id: i64) -> Result<HashSet<String>> {
    Ok(c.prepare_cached("SELECT message FROM ignored WHERE segment_id=?")?.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?)
}

#[derive(Debug, Serialize)]
pub struct Live {
    pub issues: Vec<Issue>,
    pub links: Vec<Link>,
}
/// What there is to say about a translation as it is being typed.
pub fn live(app: &App, segment: i64, target: &Seg) -> Result<Live> {
    let set = app.settings()?;
    let c = app.read();
    let s = segments::get(&c, segment)?;
    let project = segments::project_of(&c, s.file)?;
    let (src, tgt) = super::files::languages(&c, project)?;
    let bases = termbase::of_project(app, &c, project)?;
    let (mut issues, links) = one(&Pair { src, tgt }, &bases, &set, &s.source, target, max_len(&c, &s)?);
    let off = ignored(&c, segment)?;
    issues.retain(|i| !off.contains(&i.message));
    if target.is_empty() {
        issues.clear();
    }
    Ok(Live { issues, links })
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub segment: i64,
    pub file: i64,
    /// The row number the grid shows.
    pub number: usize,
    pub source: String,
    pub target: String,
    pub check: Check,
    pub serious: bool,
    pub message: String,
    pub ignored: bool,
}
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub findings: Vec<Finding>,
    pub checked: usize,
}

pub fn run(app: &App, project: i64, file: Option<i64>, job: &Job) -> Result<Report> {
    let set = app.settings()?;
    let c = crate::db::connect(&app.dir.join("twinphrase.db"))?;
    let (src, tgt) = super::files::languages(&c, project)?;
    let p = Pair { src, tgt };
    let bases = termbase::of_project(app, &c, project)?;
    let ids: Vec<i64> = c.prepare("SELECT id FROM file WHERE project_id=? AND newer IS NULL ORDER BY name COLLATE NOCASE")?.query_map([project], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
    let mut all = vec![];
    for f in &ids {
        all.extend(segments::of_file(&c, *f)?.into_iter().enumerate().map(|(n, s)| (n + 1, s)));
    }
    let twice: HashMap<i64, Vec<String>> = if set.checks.contains(&Check::Consistency) {
        let list: Vec<(i64, String, String)> = all.iter().filter(|(_, s)| !s.target.is_empty()).map(|(_, s)| (s.id, plain(&s.source), plain(&s.target))).collect();
        qa::consistency(&list).into_iter().fold(HashMap::new(), |mut m, (i, t)| { m.entry(i).or_insert_with(Vec::new).push(t); m })
    } else {
        HashMap::new()
    };
    let mut out = Report { findings: vec![], checked: 0 };
    let total = all.len();
    for (i, (number, s)) in all.into_iter().enumerate() {
        if i % 200 == 0 {
            job.step(i, total)?;
        }
        if file.is_some_and(|f| f != s.file) {
            continue;
        }
        out.checked += 1;
        let (mut issues, _) = one(&p, &bases, &set, &s.source, &s.target, max_len(&c, &s)?);
        issues.extend(twice.get(&s.id).into_iter().flatten().map(|m| Issue { check: Check::Consistency, message: m.clone(), at: None }));
        if issues.is_empty() {
            continue;
        }
        let off = ignored(&c, s.id)?;
        for x in issues {
            out.findings.push(Finding { segment: s.id, file: s.file, number, source: plain(&s.source), target: plain(&s.target), serious: x.check.serious(), ignored: off.contains(&x.message), check: x.check, message: x.message });
        }
    }
    Ok(out)
}

pub fn ignore(app: &App, segment: i64, message: &str, on: bool) -> Result<()> {
    let c = app.db();
    if on { c.execute("INSERT OR IGNORE INTO ignored VALUES(?,?)", params![segment, message])? } else { c.execute("DELETE FROM ignored WHERE segment_id=? AND message=?", params![segment, message])? };
    Ok(())
}

pub fn export(app: &App, project: i64, path: &Path) -> Result<usize> {
    let r = run(app, project, None, &Job::quiet())?;
    let names: HashMap<i64, String> = super::projects::get(app, project)?.files.into_iter().map(|f| (f.id, f.name)).collect();
    let mut o = String::from("\u{FEFF}") + &csv_line(&["file", "segment", "check", "problem", "ignored", "source", "translation"]);
    for f in &r.findings {
        let kind = serde_json::to_value(f.check)?;
        o.push_str(&csv_line(&[names.get(&f.file).map_or("", |n| n), &f.number.to_string(), kind.as_str().unwrap_or(""), &f.message, if f.ignored { "yes" } else { "" }, &f.source, &f.target]));
    }
    super::files::write_whole(path, o.as_bytes())?;
    Ok(r.findings.len())
}
