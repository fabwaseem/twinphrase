// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! A small, clearly labelled project, so that the app shows its worth in the first minute.
use super::projects::{self, Draft, UsedMemory};
use super::segments::{self, CONFIRMED, DRAFT, Segment};
use super::{App, files, now};
use crate::error::Result;
use rusqlite::params;
use serde::Deserialize;
use std::collections::HashMap;
use twinphrase_engine::inline::{self, Inline, Kind, Seg};
use twinphrase_engine::terms::{Concept, Status, Term};

const SRC: &str = "en-GB";
const TGT: &str = "fr-FR";
/// A finished leaflet and the version the client sent later, to show what an update does.
const LEAFLET: (&str, &[u8]) = ("Velora care leaflet.docx", include_bytes!("../../sample/Velora care leaflet.docx"));
const LEAFLET_2: (&str, &[u8]) = ("Velora care leaflet v2.docx", include_bytes!("../../sample/Velora care leaflet v2.docx"));
const FILES: [(&str, &[u8]); 3] = [
    ("Velora One quick start.docx", include_bytes!("../../sample/Velora One quick start.docx")),
    ("Velora app.json", include_bytes!("../../sample/Velora app.json")),
    ("Velora One film.srt", include_bytes!("../../sample/Velora One film.srt")),
];

#[derive(Deserialize)]
struct Data {
    done: HashMap<String, String>,
    drafts: HashMap<String, String>,
    leaflet: HashMap<String, String>,
    memory: Vec<(String, String)>,
    terms: Vec<[String; 5]>,
}

/// `Fill the <1>tank</1>` as text and tags.
fn marked(s: &str) -> Seg {
    let mut out = vec![];
    for (i, part) in s.split(['<', '>']).enumerate() {
        match part.strip_prefix('/').map(str::parse::<u32>) {
            _ if i % 2 == 0 => out.push(Inline::Text(part.into())),
            Some(Ok(n)) => out.push(Inline::Tag(n, Kind::Close)),
            _ => out.push(Inline::Tag(part.parse().unwrap_or(1), Kind::Open)),
        }
    }
    inline::tidy(out)
}
fn written(s: &Seg) -> String {
    s.iter().map(|i| match i {
        Inline::Text(t) => t.clone(),
        Inline::Tag(n, Kind::Close) => format!("</{n}>"),
        Inline::Tag(n, _) => format!("<{n}>"),
    }).collect()
}

pub fn create(app: &App) -> Result<i64> {
    if let Some(p) = projects::list(app)?.into_iter().find(|p| p.sample) {
        projects::archive(app, p.id, false)?;
        return Ok(p.id);
    }
    let data: Data = serde_json::from_str(include_str!("../../sample/data.json"))?;
    let (memory, base) = {
        let mut c = app.db();
        let t = c.transaction()?;
        // Left over if only the sample project was deleted.
        t.execute_batch("DELETE FROM entry WHERE memory_id IN (SELECT id FROM memory WHERE sample=1); DELETE FROM memory WHERE sample=1; DELETE FROM termbase WHERE sample=1;")?;
        t.execute("INSERT INTO memory(name,src,tgt,sample,created) VALUES('Velora (sample)',?,?,1,?)", params![SRC, TGT, now()])?;
        let m = t.last_insert_rowid();
        t.execute("INSERT INTO termbase(name,src,tgt,sample,created) VALUES('Velora terms (sample)',?,?,1,?)", params![SRC, TGT, now()])?;
        let b = t.last_insert_rowid();
        t.commit()?;
        (m, b)
    };
    super::memory::add_plain(app, memory, &data.memory)?;
    for [src, good, bad, domain, definition] in data.terms {
        let mut terms = vec![Term { lang: SRC.into(), text: src, ..Term::default() }];
        for (list, forbidden) in [(&good, false), (&bad, true)] {
            for (i, t) in list.split('|').filter(|t| !t.is_empty()).enumerate() {
                terms.push(Term { lang: TGT.into(), text: t.into(), status: if forbidden { Status::Forbidden } else if i == 0 { Status::Preferred } else { Status::Allowed }, pos: String::new() });
            }
        }
        super::termbase::save(app, base, Concept { id: 0, terms, definition, domain, note: String::new() })?;
    }
    let project = projects::create(app, &Draft { name: "Velora One launch (sample)".into(), client: "Velora".into(), src: SRC.into(), tgt: TGT.into(), due: Some(now() + 9 * 86_400_000), mt: false, memories: vec![UsedMemory { id: memory, writes: true, penalty: 0 }], termbases: vec![base] }, true)?;
    for (name, bytes) in FILES {
        let f = files::add_bytes(app, project, name, "", bytes)?;
        let c = app.db();
        for s in segments::of_file(&c, f)? {
            let key = written(&s.source);
            let (text, status) = match (data.done.get(&key), data.drafts.get(&key)) {
                (Some(t), _) => (t, CONFIRMED),
                (_, Some(t)) => (t, DRAFT),
                _ => continue,
            };
            segments::put(&c, &Segment { target: marked(text), status, origin: "you".into(), ..s })?;
        }
    }
    let leaflet = files::add_bytes(app, project, LEAFLET.0, "", LEAFLET.1)?;
    {
        let c = app.db();
        for s in segments::of_file(&c, leaflet)? {
            if let Some(t) = data.leaflet.get(&written(&s.source)) {
                segments::put(&c, &Segment { target: marked(t), status: CONFIRMED, origin: "you".into(), ..s })?;
            }
        }
    }
    super::revision::apply_bytes(app, leaflet, LEAFLET_2.0, "", LEAFLET_2.1)?;
    Ok(project)
}
