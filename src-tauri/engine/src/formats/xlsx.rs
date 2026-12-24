// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Excel workbooks. Words live in one shared list, so a text used in ten cells is translated
//! once. Names that formulas depend on are left alone, because changing them breaks the sheet.
use super::docx::real_name;
use super::office::{Part, set_attr};
use super::zipped::{Package, relations};
use super::{Done, Extract, Get, Merged, Options, Unit, fixes_warning};
use crate::error::{Error, Result};
use crate::inline::plain;
use crate::xml::{Dom, Id, R, escape};
use std::cell::Cell;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone)]
struct Slot {
    part: usize,
    unit: usize,
}
struct Sheet {
    name: String,
    part: usize,
    /// (row, column, value to show, unit)
    cells: Vec<(u32, u32, String, Option<usize>)>,
    tables: Vec<Table>,
}
struct Table {
    part: String,
    /// For each column, its name and the unit in its header cell.
    columns: Vec<(String, Option<usize>)>,
}
struct Book {
    parts: Vec<(String, String)>,
    /// In reading order. Several cells may share one.
    units: Vec<Unit>,
    slots: Vec<Slot>,
    sheets: Vec<Sheet>,
    warnings: Vec<String>,
}

fn cell_ref(r: &str) -> Option<(u32, u32)> {
    let letters = r.trim_start_matches('$');
    let n = letters.find(|c: char| !c.is_ascii_alphabetic())?;
    let col = letters[..n].bytes().fold(0u32, |c, b| c * 26 + u32::from(b.to_ascii_uppercase() - b'A') + 1);
    Some((letters[n..].trim_start_matches('$').parse().ok()?, col))
}
fn column_name(mut c: u32) -> String {
    let mut s = String::new();
    while c > 0 {
        s.insert(0, char::from(b'A' + ((c - 1) % 26) as u8));
        c = (c - 1) / 26;
    }
    s
}

fn load(p: &mut Package) -> Result<Book> {
    let root = relations(p, "")?;
    let main = root.values().find(|r| r.kind == "officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "xl/workbook.xml".into());
    let text = p.text(&main)?.ok_or_else(|| Error::damaged("Excel", "The workbook part is missing"))?;
    let rels = relations(p, &main)?;
    let d = Dom::parse(&text)?;
    let mut b = Book { parts: vec![], units: vec![], slots: vec![], sheets: vec![], warnings: vec![] };
    let mut formulas = String::new();
    if let Some(names) = d.child(d.root(), "definedNames") {
        formulas.push_str(&d.text_of(names));
    }

    // Names of pivot fields must keep matching the headings they were built from.
    let mut fixed: HashSet<String> = HashSet::new();
    for r in rels.values().filter(|r| r.kind == "pivotCacheDefinition") {
        if let Some(t) = p.text(&r.target)? {
            let d = Dom::parse(&t)?;
            fixed.extend(d.all().filter(|f| d.local(*f) == "cacheField").filter_map(|f| d.attr(f, "name")));
        }
    }

    // Shared strings are part 0. Their units are filled in as cells use them.
    let shared = rels.values().find(|r| r.kind == "sharedStrings").map(|r| r.target.clone());
    let shared_text = match &shared {
        Some(s) => p.text(s)?.unwrap_or_default(),
        None => String::new(),
    };
    let mut strings: Vec<(Option<usize>, String)> = vec![];
    let mut shared_units = vec![];
    if !shared_text.is_empty() {
        let part = Part::parse(&shared_text)?;
        let d = &part.dom;
        for si in d.els(d.root()).filter(|k| d.local(*k) == "si") {
            let words = d.els(si).filter(|k| d.local(*k) != "rPh").map(|k| if d.local(k) == "t" { d.text_of(k) } else { d.child(k, "t").map(|t| d.text_of(t)).unwrap_or_default() }).collect();
            strings.push((part.by_node.get(&si).copied(), words));
        }
        shared_units = part.units;
    }
    b.parts.push((shared.unwrap_or_default(), shared_text));
    let mut used: HashMap<usize, usize> = HashMap::new();

    let mut list = vec![];
    if let Some(sheets) = d.child(d.root(), "sheets") {
        for s in d.els(sheets) {
            let id = d.attrs(s).find(|(n, _)| n.ends_with(":id")).map(|(_, r)| text[r].to_string());
            if let Some(r) = id.and_then(|i| rels.get(&i)).filter(|r| r.kind == "worksheet") {
                list.push((d.attr(s, "name").unwrap_or_default(), r.target.clone()));
            }
        }
    }
    for (name, target) in list {
        let Some(text) = p.text(&target)? else { continue };
        let mut sheet = Sheet { name, part: b.parts.len(), cells: vec![], tables: vec![] };
        let mut at: HashMap<(u32, u32), usize> = HashMap::new();
        {
            let part = Part::parse(&text)?;
            let d = &part.dom;
            let (mut row, mut col) = (0, 0);
            for id in d.all() {
                match d.local(id) {
                    "row" => {
                        row = d.attr(id, "r").and_then(|r| r.parse().ok()).unwrap_or(row + 1);
                        col = 0;
                    }
                    "c" => {
                        (row, col) = d.attr(id, "r").and_then(|r| cell_ref(&r)).unwrap_or((row, col + 1));
                        let value = d.child(id, "v").map(|v| d.text_of(v)).unwrap_or_default();
                        let kind = d.attr(id, "t").unwrap_or_default();
                        let (show, unit) = if kind == "s" {
                            match value.trim().parse::<usize>().ok().and_then(|i| strings.get(i)) {
                                Some((Some(u), words)) => (words.clone(), Some((0, *u))),
                                Some((None, words)) => (words.clone(), None),
                                None => (String::new(), None),
                            }
                        } else if let Some(is) = d.child(id, "is") {
                            (d.text_of(is), part.by_node.get(&is).map(|u| (sheet.part, *u)))
                        } else {
                            (value, None)
                        };
                        let unit = unit.map(|(p, u)| {
                            let known = if p == 0 { used.get(&u).copied() } else { None };
                            known.unwrap_or_else(|| {
                                let mut unit = if p == 0 { shared_units[u].clone() } else { part.units[u].clone() };
                                unit.key = format!("{}!{}{row}", sheet.name, column_name(col));
                                b.units.push(unit);
                                b.slots.push(Slot { part: p, unit: u });
                                if p == 0 {
                                    used.insert(u, b.units.len() - 1);
                                }
                                b.units.len() - 1
                            })
                        });
                        if let Some(u) = unit {
                            at.insert((row, col), u);
                        }
                        if !show.is_empty() {
                            sheet.cells.push((row, col, show, unit));
                        }
                    }
                    "f" => {
                        formulas.push_str(&d.text_of(id));
                        formulas.push('\n');
                    }
                    _ => {}
                }
            }
        }
        b.parts.push((target.clone(), text));
        let mut inner: Vec<_> = relations(p, &target)?.into_values().collect();
        inner.sort_by_key(|r| (r.kind.clone(), r.target.clone()));
        let threaded = inner.iter().any(|r| r.kind == "threadedComment");
        for r in &inner {
            match r.kind.as_str() {
                "table" => {
                    let Some(t) = p.text(&r.target)? else { continue };
                    let d = Dom::parse(&t)?;
                    let root = d.root();
                    let start = d.attr(root, "ref").and_then(|r| cell_ref(r.split(':').next().unwrap_or("")));
                    let header = d.attr(root, "headerRowCount").as_deref() != Some("0");
                    let mut columns = vec![];
                    if let (Some((row, col)), Some(cols), true) = (start, d.child(root, "tableColumns"), header) {
                        for (i, c) in d.els(cols).enumerate() {
                            columns.push((d.attr(c, "name").unwrap_or_default(), at.get(&(row, col + i as u32)).copied()));
                        }
                    }
                    formulas.push_str(&d.all().filter(|k| d.local(*k).ends_with("Formula")).map(|k| d.text_of(k) + "\n").collect::<String>());
                    sheet.tables.push(Table { part: r.target.clone(), columns });
                }
                "drawing" | "comments" if r.kind == "drawing" || !threaded => {
                    let mut names = vec![(r.target.clone(), if r.kind == "drawing" { "shape" } else { "comment" })];
                    if r.kind == "drawing" {
                        let mut charts: Vec<_> = relations(p, &r.target)?.into_values().filter(|c| c.kind == "chart").map(|c| (c.target, "chart")).collect();
                        charts.sort();
                        names.extend(charts);
                    }
                    for (name, what) in names {
                        let Some(t) = p.text(&name)? else { continue };
                        let units = Part::parse(&t)?.units;
                        let first = b.units.len();
                        for (i, mut u) in units.into_iter().enumerate() {
                            u.key = format!("{}, {what}", sheet.name);
                            u.same_as = u.same_as.map(|s| s + first);
                            b.units.push(u);
                            b.slots.push(Slot { part: b.parts.len(), unit: i });
                        }
                        b.parts.push((name, t));
                    }
                }
                _ => {}
            }
        }
        b.sheets.push(sheet);
    }

    // A formula names a table column by its heading.
    let lower = formulas.to_lowercase();
    let mut kept = vec![];
    for t in b.sheets.iter().flat_map(|s| &s.tables) {
        for (name, unit) in &t.columns {
            if unit.is_some() && lower.contains(&format!("[{}]", name.to_lowercase())) {
                fixed.insert(name.clone());
            }
        }
    }
    let headings: HashSet<usize> = b.sheets.iter().flat_map(|s| &s.tables).flat_map(|t| &t.columns).filter_map(|c| c.1).collect();
    for (i, u) in b.units.iter_mut().enumerate() {
        let words = plain(&u.body);
        if fixed.contains(words.trim()) && (b.slots[i].part == 0 || headings.contains(&i)) {
            u.locked = true;
            u.note = "Formulas or a pivot table use this name, so it stays as it is.".into();
            kept.push(words);
        }
    }
    if !kept.is_empty() {
        b.warnings.push(format!("{} column heading{} used by formulas or pivot tables and will not be changed: {}.", kept.len(), if kept.len() == 1 { " is" } else { "s are" }, super::shorten(&kept.join(", "), 160)));
    }
    Ok(b)
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let mut p = Package::open(bytes, "Excel")?;
    let b = load(&mut p)?;
    let mut html = String::from("<div class=\"sheets\">");
    for s in &b.sheets {
        html.push_str(&format!("<h2>{}</h2>", escape(&s.name)));
        let cells: Vec<_> = s.cells.iter().filter(|c| c.0 <= 400 && c.1 <= 40).collect();
        let columns = cells.iter().map(|c| c.1).max().unwrap_or(0);
        html.push_str("<table class=\"grid\"><tr><th></th>");
        (1..=columns).for_each(|c| html.push_str(&format!("<th>{}</th>", column_name(c))));
        html.push_str("</tr>");
        let mut i = 0;
        while i < cells.len() {
            let row = cells[i].0;
            html.push_str(&format!("<tr><th>{row}</th>"));
            let mut col = 1;
            while i < cells.len() && cells[i].0 == row {
                let (_, c, show, unit) = cells[i];
                while col < *c {
                    html.push_str("<td></td>");
                    col += 1;
                }
                match unit {
                    Some(u) => html.push_str(&format!("<td><tp-u data-u=\"{u}\"></tp-u></td>")),
                    None => html.push_str(&format!("<td>{}</td>", escape(&super::shorten(show, 200)))),
                }
                col = c + 1;
                i += 1;
            }
            html.push_str("</tr>");
        }
        html.push_str("</table>");
        for (i, u) in b.units.iter().enumerate() {
            if u.key.starts_with(&format!("{}, ", s.name)) && u.same_as.is_none() {
                html.push_str(&format!("<p class=\"aside\"><tp-u data-u=\"{i}\"></tp-u></p>"));
            }
        }
        if s.cells.iter().any(|c| c.0 > 400 || c.1 > 40) {
            html.push_str("<p class=\"more\">The preview shows the first 400 rows and 40 columns.</p>");
        }
    }
    Ok(Extract { units: b.units, preview: html + "</div>", warnings: b.warnings, ..Extract::default() })
}

pub fn merge(bytes: &[u8], o: &Options, get: &Get) -> Result<Merged> {
    let mut p = Package::open(bytes, "Excel")?;
    let b = load(&mut p)?;
    let mut warnings = vec![];
    let mut done: Vec<Option<Done>> = b.units.iter().enumerate().map(|(i, u)| if u.locked { None } else { get(u.same_as.unwrap_or(i)) }).collect();

    // Two columns of a table cannot have the same heading.
    let words = |done: &[Option<Done>], u: usize| {
        let mut n = 0;
        done[u].as_ref().map(|d| plain(&b.units[u].complete(&d.body, &mut n)))
    };
    let mut clashes = vec![];
    for t in b.sheets.iter().flat_map(|s| &s.tables) {
        loop {
            let mut seen: HashMap<String, usize> = HashMap::new();
            let mut undo = None;
            for (i, (name, unit)) in t.columns.iter().enumerate() {
                let new = unit.and_then(|u| words(&done, u)).unwrap_or_else(|| name.clone());
                if let Some(first) = seen.insert(new.trim().to_lowercase(), i) {
                    undo = [i, first].into_iter().filter_map(|c| t.columns[c].1).find(|u| done[*u].is_some());
                    clashes.push(new);
                    break;
                }
                if new.trim().is_empty() {
                    undo = *unit;
                    break;
                }
            }
            match undo {
                Some(u) => done[u] = None,
                None => break,
            }
        }
    }
    if !clashes.is_empty() {
        warnings.push(format!("Two columns of one table had the same translated heading, which Excel does not allow, so one kept its original: {}.", super::shorten(&clashes.join(", "), 120)));
    }

    let mut changed = HashMap::new();
    let fixes = Cell::new(0);
    let sheet_parts: HashSet<usize> = b.sheets.iter().map(|s| s.part).collect();
    for (i, (name, text)) in b.parts.iter().enumerate().filter(|(_, p)| !p.1.is_empty()) {
        let here: HashMap<usize, usize> = b.slots.iter().enumerate().filter(|(_, s)| s.part == i).map(|(u, s)| (s.unit, u)).collect();
        let part = Part::parse(text)?;
        let extra = if o.rtl() && sheet_parts.contains(&i) { from_the_right(&part.dom) } else { vec![] };
        let look = |u: usize| here.get(&u).and_then(|u| done[*u].clone());
        if let Some(t) = part.write(o, &extra, &look, &fixes) {
            changed.insert(real_name(&p, name), t);
        }
    }
    for t in b.sheets.iter().flat_map(|s| &s.tables) {
        let Some(text) = p.text(&t.part)? else { continue };
        if let Some(new) = rename_columns(&text, t, &b.units, &|u| words(&done, u))? {
            changed.insert(real_name(&p, &t.part), new);
        }
    }
    warnings.extend(fixes_warning(fixes.get()));
    Ok(Merged { bytes: p.with(&changed)?, warnings })
}

fn from_the_right(d: &Dom) -> Vec<(R, String)> {
    d.all()
        .filter(|v| d.local(*v) == "sheetView")
        .map(|v: Id| {
            let r = d.open_tag(v);
            let raw = &d.text[r.clone()];
            let closed = if raw.ends_with("/>") { raw.to_string() } else { format!("{}/>", &raw[..raw.len() - 1]) };
            let new = set_attr(&closed, "rightToLeft", "1");
            (r, if raw.ends_with("/>") { new } else { format!("{}>", &new[..new.len() - 2]) })
        })
        .collect()
}

fn rename_columns(text: &str, t: &Table, units: &[Unit], words: &dyn Fn(usize) -> Option<String>) -> Result<Option<String>> {
    let d = Dom::parse(text)?;
    let Some(cols) = d.child(d.root(), "tableColumns") else { return Ok(None) };
    // The total row repeats its label here too.
    let by_source: HashMap<String, String> = (0..units.len()).filter_map(|u| Some((plain(&units[u].body), words(u)?))).collect();
    let mut edits: Vec<(R, String)> = vec![];
    for (c, (_, unit)) in d.els(cols).zip(&t.columns) {
        if let (Some(r), Some(new)) = (d.attr_range(c, "name"), unit.and_then(words)) {
            edits.push((r, crate::xml::escape_attr(&new).replace("&#10;", "_x000a_")));
        }
        if let Some(r) = d.attr_range(c, "totalsRowLabel") && let Some(new) = d.attr(c, "totalsRowLabel").and_then(|l| by_source.get(&l)) {
            edits.push((r, crate::xml::escape_attr(new)));
        }
    }
    if edits.is_empty() {
        return Ok(None);
    }
    edits.sort_by_key(|e| e.0.start);
    let mut out = String::new();
    let mut at = 0;
    for (r, new) in edits {
        out.push_str(&text[at..r.start]);
        out.push_str(&new);
        at = r.end;
    }
    out.push_str(&text[at..]);
    Ok(Some(out))
}
