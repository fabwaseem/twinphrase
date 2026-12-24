// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Counting words by how much of them the memories already know, for quotes and invoices.
use super::segments;
use super::{App, Job, memory};
use crate::error::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use twinphrase_engine::inline::plain;
use twinphrase_engine::terms::csv_line;
use twinphrase_engine::words;
use twinphrase_engine::xml::escape;

pub const BANDS: [&str; 8] = ["In context", "Repetitions", "100 %", "95 to 99 %", "85 to 94 %", "75 to 84 %", "50 to 74 %", "New"];

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct Count {
    pub segments: usize,
    pub words: usize,
    pub characters: usize,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileCount {
    pub id: i64,
    pub name: String,
    pub bands: [Count; 8],
    pub locked: Count,
}
pub(super) fn band(score: u8) -> usize {
    match score {
        101.. => 0,
        100 => 2,
        95..=99 => 3,
        85..=94 => 4,
        75..=84 => 5,
        50..=74 => 6,
        _ => 7,
    }
}

pub fn run(app: &App, project: i64, job: &Job) -> Result<Vec<FileCount>> {
    let path = app.dir.join("twinphrase.db");
    let c = crate::db::connect(&path)?;
    let memories = memory::of_project(&c, project)?;
    for m in &memories {
        memory::index(app, m.0)?;
        job.step(0, 1)?;
    }
    let mut seen = HashSet::new();
    let mut out = vec![];
    // (file, source, hashes around, is a repetition, locked)
    let mut todo = vec![];
    for f in super::projects::get(app, project)?.files {
        let all = segments::of_file(&c, f.id)?;
        for (i, s) in all.iter().enumerate() {
            let around = (if i > 0 { all[i - 1].hash } else { 0 }, all.get(i + 1).map_or(0, |n| n.hash));
            todo.push((out.len(), s.source.clone(), around, !seen.insert(s.hash), s.locked));
        }
        out.push(FileCount { id: f.id, name: f.name, bands: Default::default(), locked: Count::default() });
    }
    let (next, total) = (AtomicUsize::new(0), todo.len());
    let workers = std::thread::available_parallelism().map_or(2, |n| (n.get() / 2).clamp(1, 4));
    let parts: Vec<Result<Vec<(usize, usize, Count)>>> = std::thread::scope(|sc| {
        let hands: Vec<_> = (0..workers).map(|_| sc.spawn(|| {
            let c = crate::db::connect(&path)?;
            let mut mine = vec![];
            loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some((file, source, around, again, locked)) = todo.get(i) else { return Ok(mine) };
                if i % 50 == 0 {
                    job.step(i, total)?;
                }
                let text = plain(source);
                let count = Count { segments: 1, words: words::count(&text), characters: text.chars().filter(|c| !c.is_whitespace()).count() };
                let b = if *locked {
                    8
                } else {
                    let best = memory::find(app, &c, &memories, source, *around, 50, 1)?.first().map_or(0, |m| m.score);
                    // Inside the document a repeated sentence costs less than a fuzzy match.
                    if best < 100 && *again { 1 } else { band(best) }
                };
                mine.push((*file, b, count));
            }
        })).collect();
        hands.into_iter().map(|h| h.join().unwrap_or_else(|_| Err(crate::error::AppError::internal("The count stopped unexpectedly.")))).collect()
    });
    for p in parts {
        for (f, b, n) in p? {
            let t = if b == 8 { &mut out[f].locked } else { &mut out[f].bands[b] };
            t.segments += n.segments;
            t.words += n.words;
            t.characters += n.characters;
        }
    }
    Ok(out)
}

/// The count as a CSV file for a spreadsheet, or as a page to print or send.
pub fn export(app: &App, project: i64, path: &Path, counts: &[FileCount]) -> Result<()> {
    let set = app.settings()?;
    let p = super::projects::get(app, project)?;
    let sum = |i: usize| counts.iter().fold(Count::default(), |a, f| { let b = f.bands[i]; Count { segments: a.segments + b.segments, words: a.words + b.words, characters: a.characters + b.characters } });
    let pay = |i: usize| set.rate * f64::from(set.discounts.get(i).copied().unwrap_or(100)) / 100.0;
    let sums: f64 = (0..8).map(|i| pay(i) * sum(i).words as f64).sum();
    let total = if sums > 0.0 { sums.max(set.minimum) } else { 0.0 };
    let least = if total > sums { format!("<tr><td>Smallest fee</td><td></td><td></td><td></td><td>{:.2}</td></tr>", set.minimum) } else { String::new() };
    let text = if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv")) {
        let mut o = String::from("\u{FEFF}") + &csv_line(&["file", "match", "segments", "words", "characters", "rate", "amount"]);
        for f in counts {
            for (i, b) in f.bands.iter().enumerate() {
                o.push_str(&csv_line(&[&f.name, BANDS[i], &b.segments.to_string(), &b.words.to_string(), &b.characters.to_string(), &format!("{:.4}", pay(i)), &format!("{:.2}", pay(i) * b.words as f64)]));
            }
        }
        if total > sums {
            o.push_str(&csv_line(&["", "Smallest fee", "", "", "", "", &format!("{:.2}", set.minimum)]));
        }
        o
    } else {
        let rows: String = (0..8).map(|i| { let b = sum(i); format!("<tr><td>{}</td><td>{}</td><td>{}</td><td>{:.4}</td><td>{:.2}</td></tr>", BANDS[i], b.segments, b.words, pay(i), pay(i) * b.words as f64) }).collect();
        let files: String = counts.iter().map(|f| format!("<li>{} ({} words)</li>", escape(&f.name), f.bands.iter().map(|b| b.words).sum::<usize>())).collect();
        let words: usize = (0..8).map(|i| sum(i).words).sum();
        let client = if p.client.is_empty() { String::new() } else { format!("<p>For {}</p>", escape(&p.client)) };
        format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>{n}</title><style>body{{font:15px/1.5 'Noto Sans','Segoe UI',sans-serif;max-width:44rem;margin:3rem auto;padding:0 1.5rem;color:#1a1c20}}h1{{font-size:1.6rem;margin:0}}table{{border-collapse:collapse;width:100%;margin:1.5rem 0;font-variant-numeric:tabular-nums}}td,th{{padding:.4rem .5rem;border-bottom:1px solid #d8d9d4;text-align:right}}td:first-child,th:first-child{{text-align:left}}tfoot td{{font-weight:600;border-bottom:0;border-top:2px solid #1a1c20}}</style><h1>{n}</h1>{client}<p>{} to {}</p><ul>{files}</ul><table><thead><tr><th>Match</th><th>Segments</th><th>Words</th><th>Rate per word</th><th>Amount ({cur})</th></tr></thead><tbody>{rows}{least}</tbody><tfoot><tr><td>Total</td><td></td><td>{words}</td><td></td><td>{total:.2}</td></tr></tfoot></table></html>", escape(&p.src), escape(&p.tgt), n = escape(&p.name), cur = escape(&set.currency))
    };
    super::files::write_whole(path, text.as_bytes())
}
