// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Word documents: the body, headers, footers, notes, text boxes, charts and diagrams.
use super::office::{Family, Part, insert_ordered};
use super::zipped::{Package, Relation, picture, relations};
use super::{Extract, Get, Merged, Options, fixes_warning};
use crate::error::{Error, Result};
use crate::inline::plain;
use crate::xml::{Dom, Id, escape, escape_attr};
use std::cell::Cell;
use std::collections::HashMap;

/// The parts that hold text, in reading order.
fn parts(p: &mut Package) -> Result<Vec<String>> {
    let root = relations(p, "")?;
    let main = root.values().find(|r| r.kind == "officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "word/document.xml".into());
    if p.bytes(&main)?.is_none() {
        return Err(Error::damaged("Word", "The main document is missing"));
    }
    let mut rest: Vec<Relation> = relations(p, &main)?.into_values().filter(|r| !r.external).collect();
    let rank = |k: &str| ["header", "footer", "footnotes", "endnotes", "diagramData", "diagramDrawing", "chart"].iter().position(|x| *x == k);
    rest.retain(|r| rank(&r.kind).is_some());
    rest.sort_by_key(|r| (rank(&r.kind), r.target.len(), r.target.clone()));
    let mut out = vec![main];
    for r in rest {
        if !out.contains(&r.target) && p.bytes(&r.target)?.is_some() {
            out.push(r.target);
        }
    }
    Ok(out)
}

fn place(name: &str) -> &'static str {
    let f = name.rsplit('/').next().unwrap_or(name);
    if f.starts_with("header") {
        "Header"
    } else if f.starts_with("footer") {
        "Footer"
    } else if f.starts_with("footnotes") {
        "Footnote"
    } else if f.starts_with("endnotes") {
        "Endnote"
    } else if name.contains("diagrams/") {
        "Diagram"
    } else if name.contains("charts/") {
        "Chart"
    } else {
        ""
    }
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let mut p = Package::open(bytes, "Word")?;
    let mut e = Extract::default();
    let styles = Styles::read(&mut p)?;
    let mut lists = Lists::read(&mut p)?;
    let mut html = String::new();
    for name in parts(&mut p)? {
        let text = p.text(&name)?.unwrap_or_default();
        let mut part = Part::parse(&text)?;
        let first = e.units.len();
        for (i, u) in part.units.iter_mut().enumerate() {
            u.same_as = u.same_as.map(|s| s + first);
            u.key = place(&name).into();
            let node = part.paras[i].node;
            if part.paras[i].family == Family::Word && u.key.is_empty() {
                let (id, title) = styles.of(&part.dom, node);
                u.key = title;
                u.css = format!("{}{}", styles.css(&id), u.css);
            }
        }
        if name.contains("diagrams/drawing") {
            repeat_known(&e.units, &mut part.units);
        }
        let rels = relations(&mut p, &name)?;
        let mut v = View { part: &part, first, styles: &styles, lists: &mut lists, rels: &rels, package: &mut p, e: &mut e, out: String::new() };
        let place = place(&name);
        if place != "Diagram" && place != "Chart" {
            v.blocks(part.dom.root());
            if !v.out.is_empty() {
                html.push_str(&format!("<div class=\"part {}\">{}</div>", place.to_lowercase(), v.out));
            }
        } else {
            for i in (0..part.units.len()).filter(|i| part.units[*i].same_as.is_none()) {
                html.push_str(&format!("<p class=\"aside\"><tp-u data-u=\"{}\"></tp-u></p>", first + i));
            }
        }
        e.units.append(&mut part.units);
    }
    e.preview = format!("<div class=\"page\">{html}</div>");
    Ok(e)
}

/// A diagram's drawing repeats the words of its data.
pub fn repeat_known(known: &[super::Unit], units: &mut [super::Unit]) {
    let map: HashMap<String, usize> = known.iter().enumerate().rev().map(|(i, u)| (plain(&u.body), i)).collect();
    for u in units {
        if let Some(i) = map.get(&plain(&u.body)) && known[*i].body == u.body {
            u.same_as = Some(known[*i].same_as.unwrap_or(*i));
        }
    }
}

pub fn merge(bytes: &[u8], o: &Options, get: &Get) -> Result<Merged> {
    let mut p = Package::open(bytes, "Word")?;
    let mut changed = HashMap::new();
    let fixes = Cell::new(0);
    let mut known: Vec<super::Unit> = vec![];
    for name in parts(&mut p)? {
        let text = p.text(&name)?.unwrap_or_default();
        let mut part = Part::parse(&text)?;
        let first = known.len();
        if name.contains("diagrams/drawing") {
            repeat_known(&known, &mut part.units);
        } else {
            for u in &mut part.units {
                u.same_as = u.same_as.map(|s| s + first);
            }
        }
        known.extend(part.units.iter().cloned());
        // Everything below counts from the start of the file.
        for u in &mut part.units {
            u.same_as = None;
        }
        let units = &known;
        let extra = if o.rtl() { mirrored_tables(&part.dom) } else { vec![] };
        if let Some(t) = part.write(o, &extra, &|i| get(units[first + i].same_as.unwrap_or(first + i)), &fixes) {
            changed.insert(real_name(&p, &name), t);
        }
    }
    Ok(Merged { bytes: p.with(&changed)?, warnings: fixes_warning(fixes.get()).into_iter().collect() })
}

/// The part's name exactly as the package spells it.
pub fn real_name(p: &Package, name: &str) -> String {
    p.names().into_iter().find(|n| n.trim_start_matches('/').eq_ignore_ascii_case(name)).unwrap_or_else(|| name.into())
}

/// Tables run from right to left in right-to-left languages.
fn mirrored_tables(d: &Dom) -> Vec<(crate::xml::R, String)> {
    let mut out = vec![];
    for t in d.all().filter(|t| d.local(*t) == "tbl") {
        let Some(props) = d.child(t, "tblPr") else { continue };
        let name = d.name(props);
        let prefix = name.strip_suffix("tblPr").unwrap_or("");
        let new = insert_ordered(Some(d.raw(props).into()), name, &format!("<{prefix}bidiVisual/>"), prefix, &["tblStyle", "tblpPr", "tblOverlap"]);
        out.push((d.range(props), new));
    }
    out
}

struct Styles {
    css: HashMap<String, (String, Option<String>, String)>,
    default: String,
}
impl Styles {
    fn read(p: &mut Package) -> Result<Self> {
        let mut s = Self { css: HashMap::new(), default: String::new() };
        let Some(t) = p.text("word/styles.xml")? else { return Ok(s) };
        let Ok(d) = Dom::parse(&t) else { return Ok(s) };
        for st in d.els(d.root()).filter(|k| d.local(*k) == "style") {
            let id = d.attr(st, "styleId").unwrap_or_default();
            if d.attr(st, "type").as_deref() != Some("paragraph") {
                continue;
            }
            if d.attr(st, "default").is_some_and(|v| v == "1" || v == "true") {
                s.default.clone_from(&id);
            }
            let val = |n: &str| d.child(st, n).and_then(|k| d.attr(k, "val"));
            let mut css = d.child(st, "rPr").map(|r| super::office::css(&d, r)).unwrap_or_default();
            css.push_str(&block_css(&d, d.child(st, "pPr")));
            s.css.insert(id, (css, val("basedOn"), val("name").unwrap_or_default()));
        }
        Ok(s)
    }
    fn of(&self, d: &Dom, p: Id) -> (String, String) {
        let id = d.path(p, &["pPr", "pStyle"]).and_then(|s| d.attr(s, "val")).unwrap_or_else(|| self.default.clone());
        let title = self.css.get(&id).map(|s| s.2.clone()).filter(|n| !n.eq_ignore_ascii_case("normal")).unwrap_or_default();
        (id, title)
    }
    fn css(&self, id: &str) -> String {
        let mut chain = vec![];
        let mut at = Some(id.to_string());
        while let Some(s) = at.and_then(|i| self.css.get(&i)).filter(|_| chain.len() < 12) {
            chain.push(s.0.clone());
            at = s.1.clone();
        }
        chain.reverse();
        chain.concat()
    }
}

fn block_css(d: &Dom, props: Option<Id>) -> String {
    let Some(p) = props else { return String::new() };
    let mut css = String::new();
    match d.child(p, "jc").and_then(|j| d.attr(j, "val")).as_deref() {
        Some("center") => css.push_str("text-align:center;"),
        Some("right" | "end") => css.push_str("text-align:end;"),
        Some("both") => css.push_str("text-align:justify;"),
        _ => {}
    }
    let twips = |v: Option<String>| v.and_then(|v| v.parse::<f32>().ok()).map(|v| v / 20.0);
    if let Some(s) = d.child(p, "spacing") {
        if let Some(v) = twips(d.attr(s, "before")) {
            css.push_str(&format!("margin-top:{v}pt;"));
        }
        if let Some(v) = twips(d.attr(s, "after")) {
            css.push_str(&format!("margin-bottom:{v}pt;"));
        }
    }
    if let Some(v) = d.child(p, "ind").and_then(|i| twips(d.attr(i, "left").or_else(|| d.attr(i, "start")))) {
        css.push_str(&format!("margin-inline-start:{}pt;", v.clamp(0.0, 200.0)));
    }
    css
}

/// Numbers and bullets, close enough to recognise a list.
#[derive(Default)]
struct Lists {
    /// List number to its levels: (format, text).
    levels: HashMap<String, Vec<(String, String)>>,
    counts: HashMap<(String, usize), u32>,
}
impl Lists {
    fn read(p: &mut Package) -> Result<Self> {
        let mut l = Self::default();
        let Some(t) = p.text("word/numbering.xml")? else { return Ok(l) };
        let Ok(d) = Dom::parse(&t) else { return Ok(l) };
        let mut kinds: HashMap<String, Vec<(String, String)>> = HashMap::new();
        for a in d.els(d.root()) {
            if d.local(a) == "abstractNum" {
                let val = |lv, n: &str| d.child(lv, n).and_then(|k| d.attr(k, "val")).unwrap_or_default();
                let v = d.els(a).filter(|k| d.local(*k) == "lvl").map(|lv| (val(lv, "numFmt"), val(lv, "lvlText"))).collect();
                kinds.insert(d.attr(a, "abstractNumId").unwrap_or_default(), v);
            } else if d.local(a) == "num" && let Some(k) = d.child(a, "abstractNumId").and_then(|k| d.attr(k, "val")).and_then(|k| kinds.get(&k)) {
                l.levels.insert(d.attr(a, "numId").unwrap_or_default(), k.clone());
            }
        }
        Ok(l)
    }
    fn mark(&mut self, d: &Dom, p: Id) -> Option<String> {
        let n = d.path(p, &["pPr", "numPr"])?;
        let id = d.attr(d.child(n, "numId")?, "val")?;
        let level: usize = d.child(n, "ilvl").and_then(|l| d.attr(l, "val")).and_then(|v| v.parse().ok()).unwrap_or(0);
        let levels = self.levels.get(&id)?.clone();
        let (kind, text) = levels.get(level)?;
        if kind == "bullet" {
            return Some("•".into());
        }
        *self.counts.entry((id.clone(), level)).or_insert(0) += 1;
        for deeper in level + 1..9 {
            self.counts.remove(&(id.clone(), deeper));
        }
        let mut out = text.clone();
        for (l, lv) in levels.iter().enumerate().take(level + 1) {
            let n = self.counts.get(&(id.clone(), l)).copied().unwrap_or(1);
            out = out.replace(&format!("%{}", l + 1), &number(n, &lv.0));
        }
        Some(out)
    }
}
fn number(n: u32, kind: &str) -> String {
    let letter = |a: u8| char::from(a + ((n.max(1) - 1) % 26) as u8).to_string();
    match kind {
        "lowerLetter" => letter(b'a'),
        "upperLetter" => letter(b'A'),
        "lowerRoman" | "upperRoman" => {
            let mut n = n;
            let mut s = String::new();
            for (v, r) in [(100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
                while n >= v {
                    s.push_str(r);
                    n -= v;
                }
            }
            if kind == "upperRoman" { s.to_uppercase() } else { s }
        }
        _ => n.to_string(),
    }
}

struct View<'v, 'a, 'b> {
    part: &'v Part<'a>,
    first: usize,
    styles: &'v Styles,
    lists: &'v mut Lists,
    rels: &'v HashMap<String, Relation>,
    package: &'v mut Package<'b>,
    e: &'v mut Extract,
    out: String,
}

impl View<'_, '_, '_> {
    fn blocks(&mut self, id: Id) {
        let d = &self.part.dom;
        let kids: Vec<Id> = d.els(id).collect();
        for k in kids {
            match d.local(k) {
                "p" => self.paragraph(k),
                "tbl" => {
                    self.out.push_str("<table>");
                    for row in d.els(k).filter(|r| d.local(*r) == "tr") {
                        self.out.push_str("<tr>");
                        for cell in d.els(row).filter(|c| d.local(*c) == "tc") {
                            let props = d.child(cell, "tcPr");
                            let get = |n: &str, a: &str| props.and_then(|p| d.child(p, n)).and_then(|x| d.attr(x, a));
                            if props.and_then(|p| d.child(p, "vMerge")).is_some_and(|m| d.attr(m, "val").as_deref() != Some("restart")) {
                                self.out.push_str("<td class=\"merged\">");
                            } else {
                                let span: u32 = get("gridSpan", "val").and_then(|v| v.parse().ok()).unwrap_or(1);
                                let fill = get("shd", "fill").filter(|f| f.len() == 6 && f.chars().all(|c| c.is_ascii_hexdigit())).map(|f| format!(" style=\"background:#{f}\"")).unwrap_or_default();
                                self.out.push_str(&format!("<td colspan=\"{}\"{fill}>", span.clamp(1, 60)));
                            }
                            self.blocks(cell);
                            self.out.push_str("</td>");
                        }
                        self.out.push_str("</tr>");
                    }
                    self.out.push_str("</table>");
                }
                "pPr" | "sectPr" | "tcPr" => {}
                _ => self.blocks(k),
            }
        }
    }

    fn paragraph(&mut self, p: Id) {
        let d = &self.part.dom;
        let (style, _) = self.styles.of(d, p);
        let css = format!("{}{}", self.styles.css(&style), block_css(d, d.child(p, "pPr")));
        let mark = self.lists.mark(d, p);
        self.out.push_str(&format!("<p style=\"{}\">", escape_attr(&css)));
        if let Some(m) = mark {
            self.out.push_str(&format!("<span class=\"mark\">{}</span>", escape(&m)));
        }
        // Pictures are shown at the start of their paragraph. The words follow.
        let shapes: Vec<Id> = d.below(p).filter(|k| matches!(d.local(*k), "blip" | "imagedata" | "txbxContent")).collect();
        for k in shapes {
            if d.local(k) == "txbxContent" {
                let mut up = d.parent(k);
                let mut twin = false;
                while let Some(u) = up.filter(|u| *u != p) {
                    twin |= d.local(u) == "Fallback";
                    up = d.parent(u);
                }
                if !twin {
                    self.out.push_str("<span class=\"box\">");
                    self.blocks(k);
                    self.out.push_str("</span>");
                }
                continue;
            }
            let id = d.attr(k, "embed").or_else(|| d.attr(k, "id"));
            if let Some(src) = id.and_then(|i| self.rels.get(&i)).filter(|r| !r.external).and_then(|r| picture(self.package, &r.target)) {
                self.out.push_str(&format!("<img alt=\"\" src=\"{src}\">"));
            }
        }
        match self.part.by_node.get(&p) {
            Some(u) => {
                self.out.push_str(&format!("<tp-u data-u=\"{}\"></tp-u>", self.first + u));
                self.e.pictures.entry(self.first + u).or_default();
            }
            None => {
                let t: String = d.els(p).filter(|k| d.local(*k) == "r").map(|k| d.els(k).filter(|t| d.local(*t) == "t").map(|t| d.text_of(t)).collect::<String>()).collect();
                self.out.push_str(&escape(&t));
            }
        }
        self.out.push_str("</p>");
    }
}
