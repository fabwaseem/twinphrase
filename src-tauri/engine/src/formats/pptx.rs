// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! PowerPoint: slides in the order they are shown, their notes, charts and diagrams.
use super::docx::{real_name, repeat_known};
use super::office::Part;
use super::zipped::{Package, Relation, picture, relations};
use super::{Extract, Get, Merged, Options, Unit, fixes_warning};
use crate::error::{Error, Result};
use crate::xml::{Dom, Id, escape_attr};
use std::cell::Cell;
use std::collections::HashMap;

/// (part, what to call it, slide number)
fn parts(p: &mut Package) -> Result<Vec<(String, String, usize)>> {
    let root = relations(p, "")?;
    let main = root.values().find(|r| r.kind == "officeDocument").map(|r| r.target.clone()).unwrap_or_else(|| "ppt/presentation.xml".into());
    let text = p.text(&main)?.ok_or_else(|| Error::damaged("PowerPoint", "The presentation part is missing"))?;
    let d = Dom::parse(&text)?;
    let rels = relations(p, &main)?;
    let mut out: Vec<(String, String, usize)> = vec![];
    let Some(list) = d.child(d.root(), "sldIdLst") else { return Ok(out) };
    for (i, s) in d.els(list).enumerate() {
        let id = d.attrs(s).find(|(n, _)| n.contains(':') && n.ends_with(":id")).map(|(_, r)| text[r].to_string());
        let Some(slide) = id.and_then(|i| rels.get(&i)).map(|r| r.target.clone()) else { continue };
        if p.bytes(&slide)?.is_none() || out.iter().any(|o| o.0 == slide) {
            continue;
        }
        let n = i + 1;
        out.push((slide.clone(), format!("Slide {n}"), n));
        let mut inner: Vec<Relation> = relations(p, &slide)?.into_values().collect();
        let rank = |k: &str| ["diagramData", "diagramDrawing", "chart", "notesSlide"].iter().position(|x| *x == k);
        inner.retain(|r| rank(&r.kind).is_some());
        inner.sort_by_key(|r| (rank(&r.kind), r.target.clone()));
        for r in inner {
            if p.bytes(&r.target)?.is_some() && !out.iter().any(|o| o.0 == r.target) {
                let what = match r.kind.as_str() {
                    "notesSlide" => "notes",
                    "chart" => "chart",
                    _ => "diagram",
                };
                out.push((r.target, format!("Slide {n}, {what}"), n));
            }
        }
    }
    Ok(out)
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let mut p = Package::open(bytes, "PowerPoint")?;
    let mut e = Extract::default();
    let size = p.text("ppt/presentation.xml")?.and_then(|t| {
        let d = Dom::parse(&t).ok()?;
        let s = d.child(d.root(), "sldSz")?;
        Some((d.attr(s, "cx")?.parse::<f64>().ok()?, d.attr(s, "cy")?.parse::<f64>().ok()?))
    });
    let (w, h) = size.filter(|s| s.0 > 0.0 && s.1 > 0.0).unwrap_or((9_144_000.0, 6_858_000.0));
    let mut html = String::new();
    for (name, title, n) in parts(&mut p)? {
        let text = p.text(&name)?.unwrap_or_default();
        let mut part = Part::parse(&text)?;
        let first = e.units.len();
        for u in &mut part.units {
            u.same_as = u.same_as.map(|s| s + first);
            u.key.clone_from(&title);
        }
        if name.contains("diagrams/drawing") {
            repeat_known(&e.units, &mut part.units);
        }
        let rels = relations(&mut p, &name)?;
        if title == format!("Slide {n}") {
            let layout = rels.values().find(|r| r.kind == "slideLayout").map(|r| r.target.clone());
            let places = match layout {
                Some(l) => placeholders(&mut p, &l)?,
                None => HashMap::new(),
            };
            html.push_str(&format!("<div class=\"slide\" style=\"aspect-ratio:{w}/{h}\"><small>{n}</small>"));
            shapes(&part, part.dom.root(), first, (w, h), &places, &rels, &mut p, &mut html);
            html.push_str("</div>");
        } else {
            for i in (0..part.units.len()).filter(|i| part.units[*i].same_as.is_none()) {
                html.push_str(&format!("<p class=\"aside\"><tp-u data-u=\"{}\"></tp-u></p>", first + i));
            }
        }
        e.units.append(&mut part.units);
    }
    e.preview = format!("<div class=\"slides\">{html}</div>");
    Ok(e)
}

type Place = (f64, f64, f64, f64);
fn position(d: &Dom, shape: Id) -> Option<Place> {
    let x = d.path(shape, &["spPr", "xfrm"]).or_else(|| d.child(shape, "xfrm"))?;
    let (o, s) = (d.child(x, "off")?, d.child(x, "ext")?);
    let v = |id, n: &str| d.attr(id, n)?.parse::<f64>().ok();
    Some((v(o, "x")?, v(o, "y")?, v(s, "cx")?, v(s, "cy")?))
}
fn holder(d: &Dom, shape: Id) -> Option<String> {
    let ph = d.path(shape, &["nvSpPr", "nvPr", "ph"])?;
    Some(match d.attr(ph, "type").as_deref() {
        Some("title" | "ctrTitle") => "title".into(),
        Some(t) => t.into(),
        None => d.attr(ph, "idx").unwrap_or_default(),
    })
}
/// Where the layout, and behind it the master, puts each placeholder.
fn placeholders(p: &mut Package, layout: &str) -> Result<HashMap<String, Place>> {
    let mut out = HashMap::new();
    let master = relations(p, layout)?.into_values().find(|r| r.kind == "slideMaster").map(|r| r.target);
    for name in master.into_iter().chain([layout.to_string()]) {
        let Some(t) = p.text(&name)? else { continue };
        let Ok(d) = Dom::parse(&t) else { continue };
        for s in d.all().filter(|s| d.local(*s) == "sp") {
            if let (Some(h), Some(at)) = (holder(&d, s), position(&d, s)) {
                out.insert(h, at);
            }
        }
    }
    Ok(out)
}

#[allow(clippy::too_many_arguments)]
fn shapes(part: &Part, id: Id, first: usize, size: (f64, f64), places: &HashMap<String, Place>, rels: &HashMap<String, Relation>, p: &mut Package, out: &mut String) {
    let d = &part.dom;
    let kids: Vec<Id> = d.els(id).collect();
    for k in kids {
        if !matches!(d.local(k), "sp" | "pic" | "graphicFrame") {
            if d.local(k) != "Fallback" {
                shapes(part, k, first, size, places, rels, p, out);
            }
            continue;
        }
        let title = holder(d, k).as_deref() == Some("title");
        let at = position(d, k).or_else(|| places.get(&holder(d, k)?).copied()).unwrap_or(if title { (0.05, 0.05, 0.9, 0.18) } else { (0.05, 0.28, 0.9, 0.66) });
        let part_of = |v: f64, all: f64| if v.abs() <= 1.0 && v != 0.0 { v * 100.0 } else { v / all * 100.0 };
        let style = format!("left:{:.2}%;top:{:.2}%;width:{:.2}%;min-height:{:.2}%", part_of(at.0, size.0), part_of(at.1, size.1), part_of(at.2, size.0), part_of(at.3, size.1));
        let mut inner = String::new();
        if d.local(k) == "pic" {
            if let Some(src) = d.below(k).find(|b| d.local(*b) == "blip").and_then(|b| d.attr(b, "embed")).and_then(|i| rels.get(&i)).and_then(|r| picture(p, &r.target)) {
                inner = format!("<img alt=\"\" src=\"{src}\">");
            }
        } else if let Some(t) = d.below(k).find(|t| d.local(*t) == "tbl") {
            inner.push_str("<table>");
            for row in d.els(t).filter(|r| d.local(*r) == "tr") {
                inner.push_str("<tr>");
                for cell in d.els(row).filter(|c| d.local(*c) == "tc") {
                    inner.push_str("<td>");
                    paragraphs(part, cell, first, &mut inner);
                    inner.push_str("</td>");
                }
                inner.push_str("</tr>");
            }
            inner.push_str("</table>");
        } else {
            paragraphs(part, k, first, &mut inner);
        }
        if !inner.is_empty() {
            out.push_str(&format!("<div class=\"shape{}\" style=\"{style}\">{inner}</div>", if title { " title" } else { "" }));
        }
    }
}

fn paragraphs(part: &Part, id: Id, first: usize, out: &mut String) {
    let d = &part.dom;
    for q in d.below(id).filter(|q| d.local(*q) == "p") {
        if let Some(u) = part.by_node.get(&q) {
            let level: u32 = d.child(q, "pPr").and_then(|p| d.attr(p, "lvl")).and_then(|v| v.parse().ok()).unwrap_or(0);
            let centre = d.child(q, "pPr").and_then(|p| d.attr(p, "algn")).as_deref() == Some("ctr");
            let css = format!("margin-inline-start:{}em;{}", level * 2, if centre { "text-align:center" } else { "" });
            out.push_str(&format!("<p style=\"{}\"><tp-u data-u=\"{}\"></tp-u></p>", escape_attr(&css), first + u));
        }
    }
}

pub fn merge(bytes: &[u8], o: &Options, get: &Get) -> Result<Merged> {
    let mut p = Package::open(bytes, "PowerPoint")?;
    let mut changed = HashMap::new();
    let fixes = Cell::new(0);
    let mut known: Vec<Unit> = vec![];
    for (name, ..) in parts(&mut p)? {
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
        for u in &mut part.units {
            u.same_as = None;
        }
        let units = &known;
        if let Some(t) = part.write(o, &[], &|i| get(units[first + i].same_as.unwrap_or(first + i)), &fixes) {
            changed.insert(real_name(&p, &name), t);
        }
    }
    Ok(Merged { bytes: p.with(&changed)?, warnings: fixes_warning(fixes.get()).into_iter().collect() })
}
