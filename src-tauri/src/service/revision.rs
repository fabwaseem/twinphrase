// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The client sent a new version of a file: everything that still holds comes along, and only
//! the rest is work, with a price that can be explained.
use super::analysis::{BANDS, Count};
use super::segments::{self, CONFIRMED, DRAFT, NEW, Segment};
use super::{App, Job, files, lock, memory, projects};
use crate::error::{AppError, Result};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use twinphrase_engine::align::versions;
use twinphrase_engine::inline::{self, Seg, plain, tags};
use twinphrase_engine::tm::{Piece, adapt_numbers, differences};
use twinphrase_engine::tmx::{fit_tags, stored};
use twinphrase_engine::xml::escape;

/// What happened to a passage since the last version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Same,
    Moved,
    /// The words are the same, the formatting is not.
    Format,
    Changed,
    New,
    Removed,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Row {
    /// Its place in the new version, or in the old one if it was removed.
    pub number: usize,
    pub kind: Kind,
    /// How much of the old sentence is left, or how good the best memory match is.
    pub score: u8,
    pub words: usize,
    pub before: String,
    pub after: String,
    /// The translation that was brought over.
    pub target: String,
    pub diff: Vec<Piece>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comparison {
    pub old_name: String,
    pub name: String,
    /// Everything but what stayed the same, in the order of the new version.
    pub rows: Vec<Row>,
    /// Same, moved, format, changed, new, removed.
    pub counts: [Count; 6],
    /// Words of the new version for each match level, as in a quote.
    pub bands: [Count; 8],
    pub warnings: Vec<String>,
}

struct Carried {
    seg: Segment,
    kind: Kind,
    score: u8,
    from: Option<usize>,
}

fn unit_text(l: &[&Segment]) -> String {
    l.iter().map(|s| format!("{}{}{}", s.pre, plain(&s.source), s.post)).collect()
}
fn by_unit(all: &[Segment]) -> BTreeMap<i64, Vec<&Segment>> {
    let mut m: BTreeMap<i64, Vec<&Segment>> = BTreeMap::new();
    all.iter().for_each(|s| m.entry(s.unit).or_default().push(s));
    m
}

/// Sentences the translator split or joined by hand keep that shape where the paragraph is the same.
fn reshape(c: &Connection, old: &[Segment], new: Vec<Segment>) -> Result<Vec<Segment>> {
    let (a, b) = (by_unit(old), by_unit(&new));
    let (a, b): (Vec<_>, Vec<_>) = (a.into_values().collect(), b.into_values().collect());
    let (x, y): (Vec<String>, Vec<String>) = (a.iter().map(|l| unit_text(l)).collect(), b.iter().map(|l| unit_text(l)).collect());
    let links = versions(&x.iter().map(String::as_str).collect::<Vec<_>>(), &y.iter().map(String::as_str).collect::<Vec<_>>(), false);
    let mut out = Vec::with_capacity(new.len());
    let marks = |l: &[&Segment]| l.iter().flat_map(|s| tags(&s.source)).collect::<Vec<_>>();
    for (l, link) in b.iter().zip(links) {
        let same = link.old.filter(|_| link.score == 100).map(|o| &a[o]).filter(|o| {
            o.iter().map(|s| s.hash).ne(l.iter().map(|s| s.hash)) && marks(o) == marks(l)
        });
        let Some(o) = same else {
            out.extend(l.iter().map(|s| (*s).clone()));
            continue;
        };
        for s in l {
            c.execute("DELETE FROM segment WHERE id=?", [s.id])?;
        }
        for (k, s) in o.iter().enumerate() {
            let s = Segment { id: segments::next_id(c)?, file: l[0].file, unit: l[0].unit, sub: k as i64, target: vec![], status: NEW, origin: String::new(), score: 0, comment: String::new(), locked: l[0].locked, ..(*s).clone() };
            segments::put(c, &s)?;
            out.push(s);
        }
    }
    Ok(out)
}

fn carry(old: &[Segment], new: Vec<Segment>) -> Vec<Carried> {
    let (x, y): (Vec<String>, Vec<String>) = (old.iter().map(|s| plain(&s.source)).collect(), new.iter().map(|s| plain(&s.source)).collect());
    let links = versions(&x.iter().map(String::as_str).collect::<Vec<_>>(), &y.iter().map(String::as_str).collect::<Vec<_>>(), false);
    let shape = |s: &Seg| tags(&inline::renumbered(s));
    new.into_iter().zip(links).map(|(n, l)| {
        let Some((i, o)) = l.old.map(|i| (i, &old[i])) else {
            return Carried { seg: n, kind: Kind::New, score: 0, from: None };
        };
        let mut seg = Segment { comment: if n.comment.is_empty() { o.comment.clone() } else { n.comment.clone() }, ..n.clone() };
        let kind = match () {
            () if l.score < 100 => Kind::Changed,
            () if shape(&n.source) != shape(&o.source) => Kind::Format,
            () if l.moved => Kind::Moved,
            () => Kind::Same,
        };
        // A bilingual file may bring a translation the client approved, which then counts.
        let theirs = n.status == CONFIRMED || (!n.target.is_empty() && o.target.is_empty());
        if !(n.locked || theirs || o.target.is_empty()) {
            let (s, t) = stored(&o.source, &o.target);
            seg.origin = o.origin.clone();
            seg.score = o.score;
            seg.status = o.status;
            if l.score == 100 {
                seg.target = if tags(&n.source) == tags(&o.source) { o.target.clone() } else { fit_tags(&n.source, &s, &t) };
                if kind == Kind::Format {
                    seg.status = DRAFT;
                }
            } else {
                let numbers = tags(&n.source).is_empty().then(|| adapt_numbers(plain(&n.source).trim(), &plain(&o.source), &plain(&o.target))).flatten();
                seg.target = numbers.map_or_else(|| fit_tags(&n.source, &s, &t), inline::text);
                seg.status = DRAFT;
                seg.origin = "rev".into();
                seg.score = i64::from(l.score);
            }
        }
        Carried { seg, kind, score: l.score, from: Some(i) }
    }).collect()
}

fn row(number: usize, x: &Carried, old: &[Segment], best: u8) -> Row {
    let after = plain(&x.seg.source);
    let before = x.from.map(|i| plain(&old[i].source)).unwrap_or_default();
    let diff = if x.kind == Kind::Changed { differences(&before, &after) } else { vec![] };
    Row { number, kind: x.kind, score: if x.kind == Kind::New { best } else { x.score }, words: x.seg.words as usize, before, after, target: plain(&x.seg.target), diff }
}

struct Old {
    project: i64,
    name: String,
    folder: String,
    segs: Vec<Segment>,
}
fn old(c: &Connection, file: i64) -> Result<Old> {
    let (project, name, folder, newer): (i64, String, String, Option<i64>) = c.query_row("SELECT project_id,name,folder,newer FROM file WHERE id=?", [file], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))).optional()?.ok_or_else(|| AppError::gone("file"))?;
    if newer.is_some() {
        return Err(AppError::input("This file was replaced by a newer version already.").hint("Open the project again to see its current files."));
    }
    Ok(Old { project, name, folder, segs: segments::of_file(c, file)? })
}

/// Lays the new version over the old one inside a transaction. The caller keeps it or not.
fn lay(c: &Connection, o: &Old, name: &str, folder: &str, bytes: &[u8], ready: files::Ready) -> Result<(i64, Vec<Carried>)> {
    let id = files::store(c, o.project, name, folder, bytes, ready)?;
    let new = reshape(c, &o.segs, segments::of_file(c, id)?)?;
    Ok((id, carry(&o.segs, new)))
}

/// What a new version would change, without changing anything.
pub fn compare(app: &App, file: i64, path: &Path, job: &Job) -> Result<Comparison> {
    let bytes = files::read(path)?;
    let name = files::name_of(path);
    let o = old(&app.read(), file)?;
    let ready = files::prepare(app, o.project, &name, &bytes)?;
    job.step(1, 4)?;
    let (carried, warnings) = {
        let mut c = app.db();
        let t = c.transaction()?;
        let (id, list) = lay(&t, &o, &name, "", &bytes, ready)?;
        let w: String = t.query_row("SELECT warnings FROM file WHERE id=?", [id], |r| r.get(0))?;
        t.rollback()?;
        (list, serde_json::from_str(&w).unwrap_or_default())
    };
    job.step(2, 4)?;
    let c = crate::db::connect(&app.dir.join("twinphrase.db"))?;
    let memories = memory::of_project(&c, o.project)?;
    let mut out = Comparison { old_name: o.name.clone(), name, rows: vec![], counts: Default::default(), bands: Default::default(), warnings };
    let add = |t: &mut Count, s: &Segment| {
        t.segments += 1;
        t.words += s.words as usize;
        t.characters += plain(&s.source).chars().filter(|c| !c.is_whitespace()).count();
    };
    let mut seen = HashSet::new();
    let open = carried.iter().filter(|x| matches!(x.kind, Kind::New | Kind::Changed)).count().max(1);
    let mut done = 0;
    for (i, x) in carried.iter().enumerate() {
        let again = !seen.insert(x.seg.hash);
        add(&mut out.counts[x.kind as usize], &x.seg);
        let mut best = 0;
        let band = if matches!(x.kind, Kind::New | Kind::Changed) {
            done += 1;
            if done % 20 == 0 {
                job.step(2 * open + done, 4 * open)?;
            }
            best = memory::find(app, &c, &memories, &x.seg.source, (0, 0), 50, 1)?.first().map_or(0, |m| m.score.min(100));
            if again { 1 } else { super::analysis::band(best.max(x.score)) }
        } else {
            match x.kind {
                Kind::Same => 0,
                Kind::Format => 3,
                _ => 2,
            }
        };
        if !x.seg.locked {
            add(&mut out.bands[band], &x.seg);
        }
        if x.kind != Kind::Same {
            out.rows.push(row(i + 1, x, &o.segs, best));
        }
    }
    let kept: HashSet<usize> = carried.iter().filter_map(|x| x.from).collect();
    // A removed passage is listed where it used to be.
    let mut at = 0;
    let place: HashMap<usize, usize> = carried.iter().enumerate().filter_map(|(i, x)| Some((x.from.filter(|_| x.kind != Kind::Moved)?, i + 1))).collect();
    for (i, s) in o.segs.iter().enumerate() {
        if let Some(p) = place.get(&i) {
            at = *p;
        } else if !kept.contains(&i) {
            add(&mut out.counts[Kind::Removed as usize], s);
            let pos = out.rows.iter().position(|r| r.kind != Kind::Removed && r.number > at).unwrap_or(out.rows.len());
            out.rows.insert(pos, Row { number: i + 1, kind: Kind::Removed, score: 0, words: s.words as usize, before: plain(&s.source), after: String::new(), target: plain(&s.target), diff: vec![] });
        }
    }
    Ok(out)
}

/// Puts the new version in the place of the old one, which is kept and can come back.
pub fn apply(app: &App, file: i64, path: &Path) -> Result<i64> {
    let folder = path.parent().map(|p| p.display().to_string()).unwrap_or_default();
    apply_bytes(app, file, &files::name_of(path), &folder, &files::read(path)?)
}
pub fn apply_bytes(app: &App, file: i64, name: &str, folder: &str, bytes: &[u8]) -> Result<i64> {
    let o = old(&app.read(), file)?;
    let ready = files::prepare(app, o.project, name, bytes)?;
    let mut c = app.db();
    let t = c.transaction()?;
    let folder = if folder.is_empty() { &o.folder } else { folder };
    let (id, list) = lay(&t, &o, name, folder, bytes, ready)?;
    for x in &list {
        segments::put(&t, &x.seg)?;
        if x.kind != Kind::Same {
            let from = x.from.map(|i| &o.segs[i]);
            t.prepare_cached("INSERT INTO was(segment_id,kind,source,target,score) VALUES(?,?,?,?,?)")?.execute(params![
                x.seg.id, serde_json::to_value(x.kind)?.as_str(), serde_json::to_string(&from.map(|f| &f.source).unwrap_or(&vec![]))?, serde_json::to_string(&from.map(|f| &f.target).unwrap_or(&vec![]))?, x.score
            ])?;
        }
    }
    t.execute("UPDATE file SET newer=? WHERE id=?", [id, file])?;
    // Steps back would lead into the version that is gone from view.
    t.commit()?;
    drop(c);
    lock(&app.history).remove(&o.project);
    Ok(id)
}

/// Brings back the version before this one. The newer one is dropped with what was done in it.
pub fn revert(app: &App, file: i64) -> Result<i64> {
    let project = segments::project_of(&app.read(), file)?;
    let mut c = app.db();
    let t = c.transaction()?;
    let before: i64 = t.query_row("SELECT id FROM file WHERE newer=? ORDER BY id DESC LIMIT 1", [file], |r| r.get(0)).optional()?.ok_or_else(|| AppError::input("There is no earlier version of this file."))?;
    t.execute("UPDATE file SET newer=NULL WHERE id=?", [before])?;
    t.execute("DELETE FROM file WHERE id=?", [file])?;
    t.commit()?;
    drop(c);
    lock(&app.history).remove(&project);
    Ok(before)
}

/// What a segment was in the version before.
#[derive(Debug, Clone, Serialize)]
pub struct Was {
    pub kind: Kind,
    pub source: Seg,
    pub target: Seg,
    pub score: i64,
    pub diff: Vec<Piece>,
}
pub fn was(c: &Connection, file: i64) -> Result<HashMap<i64, Was>> {
    let rows = c.prepare_cached("SELECT w.segment_id,w.kind,w.source,w.target,w.score,s.source FROM was w JOIN segment s ON s.id=w.segment_id WHERE s.file_id=?")?
        .query_map([file], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?)))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    rows.into_iter().map(|(id, kind, s, t, score, now)| {
        let (source, target, now): (Seg, Seg, Seg) = (serde_json::from_str(&s)?, serde_json::from_str(&t)?, serde_json::from_str(&now)?);
        let kind = serde_json::from_value(kind.into())?;
        let diff = if kind == Kind::Changed { differences(&plain(&source), &plain(&now)) } else { vec![] };
        Ok((id, Was { kind, source, target, score, diff }))
    }).collect()
}

/// A page for the client: every change side by side, and how the price comes about.
pub fn report(app: &App, file: i64, path: &Path, to: &Path, price: bool, job: &Job) -> Result<()> {
    let project = segments::project_of(&app.read(), file)?;
    let p = projects::get(app, project)?;
    let x = compare(app, file, path, job)?;
    let set = app.settings()?;
    let marked = |d: &[Piece], keep: char| -> String {
        d.iter().filter(|p| p.kind == '=' || p.kind == keep).map(|p| match p.kind { '=' => escape(&p.text), '-' => format!("<del>{}</del>", escape(&p.text)), _ => format!("<ins>{}</ins>", escape(&p.text)) }).collect()
    };
    let word = |k: Kind| match k { Kind::New => "New", Kind::Changed => "Changed", Kind::Moved => "Moved", Kind::Format => "Formatting", Kind::Removed => "Removed", Kind::Same => "Same" };
    let rows: String = x.rows.iter().filter(|r| r.kind != Kind::Moved).map(|r| {
        let (a, b) = match r.kind {
            Kind::Changed => (marked(&r.diff, '-'), marked(&r.diff, '+')),
            Kind::Removed => (format!("<del>{}</del>", escape(&r.before)), String::new()),
            Kind::New => (String::new(), format!("<ins>{}</ins>", escape(&r.after))),
            _ => (escape(&r.before), escape(&r.after)),
        };
        format!("<tr><td>{}<br><small>{}</small></td><td>{a}</td><td>{b}</td></tr>", word(r.kind), if r.kind == Kind::Removed { format!("was {}", r.number) } else { r.number.to_string() })
    }).collect();
    let words = |i: usize| x.counts[i].words;
    let total: usize = x.bands.iter().map(|b| b.words).sum();
    let money = if price {
        let pay = |i: usize| set.rate * f64::from(set.discounts.get(i).copied().unwrap_or(100)) / 100.0;
        let sum: f64 = (0..8).map(|i| pay(i) * x.bands[i].words as f64).sum();
        let lines: String = (0..8).filter(|i| x.bands[*i].words > 0).map(|i| format!("<tr><td>{}</td><td>{}</td><td>{:.4}</td><td>{:.2}</td></tr>", if i == 0 { "Unchanged" } else { BANDS[i] }, x.bands[i].words, pay(i), pay(i) * x.bands[i].words as f64)).collect();
        let least = if sum > 0.0 && sum < set.minimum { format!("<tr><td>Smallest fee</td><td></td><td></td><td>{:.2}</td></tr>", set.minimum) } else { String::new() };
        format!("<h2>Price</h2><table class=\"n\"><thead><tr><th>Match</th><th>Words</th><th>Rate per word</th><th>Amount ({cur})</th></tr></thead><tbody>{lines}{least}</tbody><tfoot><tr><td>Total</td><td>{total}</td><td></td><td>{:.2}</td></tr></tfoot></table>", if sum > 0.0 { sum.max(set.minimum) } else { 0.0 }, cur = escape(&set.currency))
    } else {
        String::new()
    };
    let client = if p.client.is_empty() { String::new() } else { format!("<p>For {}</p>", escape(&p.client)) };
    let html = format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><title>Changes in {n}</title><style>body{{font:14px/1.5 'Noto Sans','Segoe UI',sans-serif;max-width:60rem;margin:3rem auto;padding:0 1.5rem;color:#1a1c20}}h1{{font-size:1.5rem;margin:0}}h2{{font-size:1.1rem;margin:2.2rem 0 .4rem}}table{{border-collapse:collapse;width:100%;font-variant-numeric:tabular-nums}}td,th{{padding:.45rem .6rem .45rem 0;border-bottom:1px solid #d8d9d4;text-align:left;vertical-align:top}}.n td:not(:first-child),.n th:not(:first-child){{text-align:right}}.c td:first-child{{width:6rem}}.c td{{width:calc(50% - 3rem)}}tfoot td{{font-weight:600;border-bottom:0;border-top:2px solid #1a1c20}}small{{color:#5c5f66}}del{{background:#f3e3df}}ins{{background:#e3ecdf;text-decoration:none;font-weight:600}}@media print{{body{{margin:0;max-width:none}}tr{{break-inside:avoid}}}}</style><h1>Changes in {n}</h1>{client}<p>Compared with {o}, {src} to {tgt}. Of {total} words, {same} are unchanged, {moved} only moved, {changed} are in sentences that changed, and {new} are in new sentences. Sentences with {removed} words were removed.</p>{money}<h2>What changed</h2><table class=\"c\"><thead><tr><th></th><th>Before</th><th>Now</th></tr></thead><tbody>{rows}</tbody></table></html>",
        n = escape(&x.name), o = if x.name == x.old_name { "the earlier version".into() } else { escape(&x.old_name) }, src = escape(&p.src), tgt = escape(&p.tgt), same = words(0), moved = words(1), changed = words(2) + words(3), new = words(4), removed = words(5));
    files::write_whole(to, html.as_bytes())
}
