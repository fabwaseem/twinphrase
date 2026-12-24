// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Paragraphs made of runs, as Word, PowerPoint and Excel all store them.
//!
//! A run carries its formatting with it, so formatting becomes a pair of tags only where it
//! differs from the paragraph's main formatting. Links and other containers become pairs
//! too. Pictures, fields and marks become single tags that hold their original code.
use super::{Done, Get, Options, Unit, is_east_asian};
use crate::error::Result;
use crate::inline::{Inline, Kind, Seg, TagInfo, has_letters};
use crate::xml::{Dom, Id, R, Splice, What, escape, escape_attr, prefix_for};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    Word,
    /// Shapes in any of the three programs, and all of PowerPoint.
    Drawing,
    Sheet,
}

#[derive(Debug, Clone, Default)]
struct Format {
    raw: Option<R>,
    css: String,
    label: String,
}

/// Code that a single tag stands for.
#[derive(Debug, Clone)]
enum Piece {
    /// Complete elements at paragraph level.
    Whole(R),
    /// Part of a run, which needs a run of its own around it.
    InRun { fmt: usize, code: R },
}

#[derive(Debug, Clone)]
enum Code {
    Format(usize),
    Wrap { open: R, close: R, fmt: usize },
    Single(Vec<Piece>),
}

#[derive(Debug, Clone, PartialEq)]
enum Field {
    No,
    Begin,
    Middle,
    End,
}

#[derive(Debug, Clone)]
enum Node {
    Text { fmt: usize, text: String, from: Piece },
    Leaf { pieces: Vec<Piece>, field: Field, instr: String, label: String },
    Wrap { open: R, close: R, kids: Vec<Node>, label: String, title: String },
}

/// One translatable paragraph and how to write it back.
pub struct Para {
    pub family: Family,
    pub node: Id,
    /// Everything between the paragraph's own properties and its end.
    content: R,
    props: Option<R>,
    formats: Vec<Format>,
    base: usize,
    codes: Vec<Code>,
    /// Elements that must stay after the text.
    tail: Option<R>,
}

pub struct Part<'a> {
    pub dom: Dom<'a>,
    word: Option<String>,
    drawing: Option<String>,
    sheet: Option<String>,
    pub paras: Vec<Para>,
    pub units: Vec<Unit>,
    /// Which paragraph element belongs to which unit.
    pub by_node: HashMap<Id, usize>,
}

const WORD: &[&str] = &["/wordprocessingml/2006/main", "/ooxml/wordprocessingml/main"];
const DRAWING: &[&str] = &["/drawingml/2006/main", "/ooxml/drawingml/main"];
const SHEET: &[&str] = &["/spreadsheetml/2006/main", "/ooxml/spreadsheetml/main"];

impl<'a> Part<'a> {
    pub fn parse(text: &'a str) -> Result<Self> {
        let dom = Dom::parse(text)?;
        let mut part = Self {
            word: prefix_for(text, WORD),
            drawing: prefix_for(text, DRAWING),
            sheet: prefix_for(text, SHEET),
            dom,
            paras: vec![],
            units: vec![],
            by_node: HashMap::new(),
        };
        part.read();
        Ok(part)
    }

    fn is(&self, prefix: &Option<String>, id: Id, local: &str) -> bool {
        prefix.as_ref().is_some_and(|p| self.dom.name(id).strip_prefix(p.as_str()) == Some(local))
    }

    fn read(&mut self) {
        for id in self.dom.all() {
            if self.dom.what(id) != What::Element {
                continue;
            }
            let family = if self.is(&self.word, id, "p") {
                Family::Word
            } else if self.is(&self.drawing, id, "p") {
                Family::Drawing
            } else if ["si", "is", "text"].iter().any(|n| self.is(&self.sheet, id, n)) {
                Family::Sheet
            } else {
                continue;
            };
            if let Some((para, unit)) = self.paragraph(id, family) {
                self.by_node.insert(id, self.units.len());
                self.paras.push(para);
                self.units.push(unit);
            }
        }
        self.pair_fallbacks();
    }

    /// Shapes are stored twice, once for programs that do not know the newer form.
    fn pair_fallbacks(&mut self) {
        for id in self.dom.all() {
            if self.dom.local(id) != "AlternateContent" {
                continue;
            }
            let (Some(a), Some(b)) = (self.dom.child(id, "Choice"), self.dom.child(id, "Fallback")) else { continue };
            let find = |of| self.dom.below(of).filter_map(|n| self.by_node.get(&n).copied()).collect::<Vec<_>>();
            let (first, second) = (find(a), find(b));
            let mut next = first.iter();
            for s in second {
                let words = crate::inline::plain(&self.units[s].body);
                if let Some(f) = next.find(|f| crate::inline::plain(&self.units[**f].body) == words)
                    && crate::inline::tags(&self.units[*f].body).len() == crate::inline::tags(&self.units[s].body).len()
                {
                    let f = self.units[*f].same_as.unwrap_or(*f);
                    self.units[s].same_as = Some(f);
                }
            }
        }
    }

    fn paragraph(&self, id: Id, family: Family) -> Option<(Para, Unit)> {
        if self.dom.is_empty_tag(id) {
            return None;
        }
        let mut props = None;
        let mut tail: Option<R> = None;
        let mut kids = vec![];
        for k in self.dom.els(id) {
            match (family, self.dom.local(k)) {
                (Family::Word | Family::Drawing, "pPr") if props.is_none() && kids.is_empty() => props = Some(self.dom.range(k)),
                (Family::Drawing, "endParaRPr") | (Family::Sheet, "phoneticPr") => tail = Some(self.dom.range(k)),
                (Family::Sheet, "rPh") => {}
                _ => kids.push(k),
            }
        }
        let mut b = Builder { part: self, family, formats: vec![], index: HashMap::new(), gone: vec![] };
        let nodes = settle(b.nodes(&kids));
        if !nodes.iter().any(visible) {
            return None;
        }
        let base = main_format(&nodes).unwrap_or(0);
        let mut w = Writer { formats: &b.formats, tags: vec![], codes: vec![] };
        let mut body = vec![];
        w.write(&nodes, base, &mut body);
        let (tags, codes) = (w.tags, w.codes);
        let mut unit = Unit::new("", body).hoisted();
        if !has_letters(&unit.body) {
            return None;
        }
        unit.tags = tags;
        unit.css = b.formats.get(base).map(|f| f.css.clone()).unwrap_or_default();
        let inner = self.dom.inner(id);
        let content = props.as_ref().map_or(inner.start, |p| p.end)..inner.end;
        Some((Para { family, node: id, content, props, formats: b.formats, base, codes, tail }, unit))
    }

    /// The part with translations in it. `extra` replaces other stretches of the file.
    pub fn write(&self, o: &Options, extra: &[(R, String)], get: &Get, fixes: &std::cell::Cell<usize>) -> Option<String> {
        let mut parts: Vec<(R, Option<usize>, usize)> = vec![];
        let mut any = !extra.is_empty();
        for (i, p) in self.paras.iter().enumerate() {
            let from = p.props.as_ref().map_or(p.content.start, |r| r.start);
            parts.push((from..p.content.end, Some(i), 0));
        }
        for (i, (r, _)) in extra.iter().enumerate() {
            parts.push((r.clone(), None, i));
        }
        let done: Vec<Option<Done>> = (0..self.units.len()).map(|i| get(self.units[i].same_as.unwrap_or(i))).collect();
        any |= done.iter().any(Option::is_some);
        if !any {
            return None;
        }
        parts.sort_by_key(|(r, ..)| (r.start, usize::MAX - r.end));
        let s = Splice { text: self.dom.text, parts: parts.iter().map(|p| p.0.clone()).collect() };
        Some(s.run(&|i, original| {
            let (_, para, extra_at) = &parts[i];
            let Some(at) = para else { return Some(extra[*extra_at].1.clone()) };
            let (p, u) = (&self.paras[*at], &self.units[*at]);
            let done = done[*at].as_ref()?;
            let mut n = 0;
            let all = u.complete(&done.body, &mut n);
            fixes.set(fixes.get() + n);
            let mut out = Output { part: self, para: p, o, original, out: String::new() };
            out.props();
            out.content(&all);
            Some(out.out)
        }))
    }
}

fn visible(n: &Node) -> bool {
    match n {
        Node::Text { text, .. } => text.chars().any(char::is_alphanumeric),
        Node::Leaf { .. } => false,
        Node::Wrap { kids, .. } => kids.iter().any(visible),
    }
}

/// The formatting most of the text has.
fn main_format(nodes: &[Node]) -> Option<usize> {
    let mut size: Vec<(usize, usize)> = vec![];
    let mut add = |f: usize, n: usize| match size.iter_mut().find(|s| s.0 == f) {
        Some(s) => s.1 += n,
        None => size.push((f, n)),
    };
    for n in nodes {
        if let Node::Text { fmt, text, .. } = n {
            add(*fmt, text.chars().filter(|c| !c.is_whitespace()).count());
        }
    }
    if size.iter().all(|s| s.1 == 0) {
        return nodes.iter().find_map(|n| match n {
            Node::Wrap { kids, .. } => main_format(kids),
            _ => None,
        }).or(size.first().map(|s| s.0));
    }
    let most = size.iter().map(|s| s.1).max()?;
    size.iter().find(|s| s.1 == most).map(|s| s.0)
}

struct Builder<'p, 'a> {
    part: &'p Part<'a>,
    family: Family,
    formats: Vec<Format>,
    index: HashMap<String, usize>,
    /// Ids of bookmarks that only remember the cursor.
    gone: Vec<String>,
}

impl Builder<'_, '_> {
    fn format(&mut self, props: Option<Id>) -> usize {
        let d = &self.part.dom;
        let key = props.map_or(String::new(), |p| match self.family {
            // Language and proofing marks are not formatting.
            Family::Word => d.els(p).filter(|k| !matches!(d.local(*k), "lang" | "noProof" | "rPrChange")).map(|k| d.raw(k)).collect(),
            Family::Drawing => {
                let a: String = d.attrs(p).filter(|(n, _)| !matches!(*n, "lang" | "altLang" | "dirty" | "err" | "noProof" | "smtClean" | "smtId" | "bmk")).map(|(n, r)| format!("{n}={} ", &d.text[r])).collect();
                a + &d.text[d.inner(p)]
            }
            Family::Sheet => d.text[d.inner(p)].into(),
        });
        if let Some(i) = self.index.get(&key) {
            return *i;
        }
        let (css, label) = props.map_or_else(Default::default, |p| look(d, p, self.family));
        self.formats.push(Format { raw: props.map(|p| d.range(p)), css, label });
        self.index.insert(key, self.formats.len() - 1);
        self.formats.len() - 1
    }

    fn nodes(&mut self, ids: &[Id]) -> Vec<Node> {
        let mut out = vec![];
        for id in ids {
            self.node(*id, &mut out);
        }
        out
    }

    fn leaf(&self, id: Id, label: &str) -> Node {
        Node::Leaf { pieces: vec![Piece::Whole(self.part.dom.range(id))], field: Field::No, instr: String::new(), label: label.into() }
    }

    fn wrap(&mut self, id: Id, inside: Id, label: &str, title: String, out: &mut Vec<Node>) {
        let d = &self.part.dom;
        let (whole, inner) = (d.range(id), d.inner(inside));
        let ids: Vec<Id> = d.els(inside).collect();
        let kids = settle(self.nodes(&ids));
        if kids.iter().any(visible) {
            out.push(Node::Wrap { open: whole.start..inner.start, close: inner.end..whole.end, kids, label: label.into(), title });
        } else {
            out.push(self.leaf(id, label));
        }
    }

    fn node(&mut self, id: Id, out: &mut Vec<Node>) {
        let d = &self.part.dom;
        let name = d.local(id);
        match (self.family, name) {
            (Family::Word | Family::Drawing | Family::Sheet, "r") => self.run(id, out),
            (Family::Sheet, "t") => {
                let fmt = self.format(None);
                out.push(Node::Text { fmt, text: self.words(id), from: Piece::Whole(d.range(id)) });
            }
            (Family::Word, "proofErr") => {}
            (Family::Word, "bookmarkStart") if d.attr(id, "name").as_deref() == Some("_GoBack") => {
                self.gone.extend(d.attr(id, "id"));
            }
            (Family::Word, "bookmarkEnd") if d.attr(id, "id").is_some_and(|i| self.gone.contains(&i)) => {}
            (Family::Word, "hyperlink") => {
                let title = d.attr(id, "tooltip").or_else(|| d.attr(id, "anchor")).unwrap_or_default();
                self.wrap(id, id, "link", title, out);
            }
            (Family::Word, "ins" | "moveTo") => self.wrap(id, id, "inserted", "Tracked insertion".into(), out),
            (Family::Word, "smartTag" | "customXml" | "dir" | "bdo") => self.wrap(id, id, "marked", String::new(), out),
            (Family::Word, "sdt") => {
                let bound = d.child(id, "sdtPr").is_some_and(|p| d.els(p).any(|k| matches!(d.local(k), "dataBinding" | "dropDownList" | "comboBox" | "date" | "checkbox" | "picture")));
                match d.child(id, "sdtContent") {
                    Some(c) if !bound && !d.is_empty_tag(c) => self.wrap(id, c, "control", "Content control".into(), out),
                    _ => out.push(self.leaf(id, "control")),
                }
            }
            (Family::Word, "fldSimple") => {
                let instr = d.attr(id, "instr").unwrap_or_default();
                if instr.trim_start().to_uppercase().starts_with("HYPERLINK") {
                    self.wrap(id, id, "link", instr, out);
                } else {
                    out.push(self.leaf(id, &field_label(&instr)));
                }
            }
            (_, name) => {
                let label = match name {
                    "del" | "moveFrom" => "deleted",
                    "bookmarkStart" | "bookmarkEnd" => "bookmark",
                    "commentRangeStart" | "commentRangeEnd" => "comment",
                    "oMath" | "oMathPara" | "m" => "formula",
                    "br" => "line break",
                    "fld" => "field",
                    "AlternateContent" => "shape",
                    n => n,
                }
                .to_string();
                out.push(self.leaf(id, &label));
            }
        }
    }

    fn words(&self, t: Id) -> String {
        // Line ends inside a text element are ordinary spaces to Word, but Excel keeps them.
        let s = self.part.dom.text_of(t);
        if self.family == Family::Sheet { s.replace("_x000D_", "").replace("\r\n", "\n") } else { s.replace(['\n', '\r'], " ") }
    }

    fn run(&mut self, id: Id, out: &mut Vec<Node>) {
        let d = &self.part.dom;
        let props = d.child(id, "rPr");
        let fmt = self.format(props);
        let kids: Vec<Id> = d.els(id).filter(|k| Some(*k) != props && d.local(*k) != "lastRenderedPageBreak").collect();
        let alone = kids.len() == 1;
        for k in kids {
            let from = if alone { Piece::Whole(d.range(id)) } else { Piece::InRun { fmt, code: d.range(k) } };
            let mut leaf = |label: &str, field: Field, instr: String| out.push(Node::Leaf { pieces: vec![from.clone()], field, instr, label: label.into() });
            match d.local(k) {
                "t" if d.name(k).len() == d.name(id).len() => out.push(Node::Text { fmt, text: self.words(k), from }),
                "noBreakHyphen" => out.push(Node::Text { fmt, text: "\u{2011}".into(), from }),
                "softHyphen" => out.push(Node::Text { fmt, text: "\u{AD}".into(), from }),
                "fldChar" => {
                    let f = match d.attr(k, "fldCharType").as_deref() {
                        Some("begin") => Field::Begin,
                        Some("separate") => Field::Middle,
                        Some("end") => Field::End,
                        _ => Field::No,
                    };
                    leaf("field", f, String::new());
                }
                "instrText" => leaf("field", Field::No, d.text_of(k)),
                n => {
                    let label = match n {
                        "tab" | "ptab" => "tab",
                        "br" | "cr" => match d.attr(k, "type").as_deref() {
                            Some("page") => "page break",
                            Some("column") => "column break",
                            _ => "line break",
                        },
                        "drawing" | "pict" | "object" | "AlternateContent" => "picture",
                        "footnoteReference" | "endnoteReference" | "footnoteRef" | "endnoteRef" => "note",
                        "commentReference" | "annotationRef" => "comment",
                        "sym" => "symbol",
                        "delText" => "deleted",
                        "pgNum" => "page number",
                        n => n,
                    };
                    leaf(label, Field::No, String::new());
                }
            }
        }
    }
}

fn field_label(instr: &str) -> String {
    match instr.split_whitespace().next().unwrap_or("").to_uppercase().as_str() {
        "PAGE" | "PAGEREF" => "page number",
        "NUMPAGES" | "SECTIONPAGES" => "page count",
        "REF" | "STYLEREF" | "NOTEREF" => "cross-reference",
        "SEQ" => "number",
        "DATE" | "TIME" | "CREATEDATE" | "SAVEDATE" => "date",
        "MERGEFIELD" => "merge field",
        "HYPERLINK" => "link",
        "TOC" => "contents",
        _ => "field",
    }
    .into()
}

fn pieces_of(n: &Node) -> Vec<Piece> {
    match n {
        Node::Text { from, .. } => vec![from.clone()],
        Node::Leaf { pieces, .. } => pieces.clone(),
        Node::Wrap { open, close, .. } => vec![Piece::Whole(open.start..close.end)],
    }
}

/// Folds each field into one tag, and tags that touch into one.
fn settle(nodes: Vec<Node>) -> Vec<Node> {
    let mut out: Vec<Node> = vec![];
    let mut i = 0;
    while i < nodes.len() {
        let Node::Leaf { field: Field::Begin, .. } = &nodes[i] else {
            join(&mut out, nodes[i].clone());
            i += 1;
            continue;
        };
        let (mut depth, mut middle, mut end, mut instr) = (0, None, None, String::new());
        for (j, n) in nodes.iter().enumerate().skip(i) {
            let Node::Leaf { field, instr: s, .. } = n else { continue };
            match field {
                Field::Begin => depth += 1,
                Field::Middle if depth == 1 => middle = Some(j),
                Field::End => {
                    depth -= 1;
                    if depth == 0 {
                        end = Some(j);
                        break;
                    }
                }
                _ if depth == 1 && middle.is_none() => instr.push_str(s),
                _ => {}
            }
        }
        let label = field_label(&instr);
        let last = match (label == "link", middle, end) {
            // The words of a link are text; only its code is not.
            (true, Some(m), _) => m,
            (_, _, Some(e)) => e,
            // The field goes on in the next paragraph, as a table of contents does.
            (_, Some(m), None) => m,
            _ => i,
        };
        let pieces = nodes[i..=last].iter().flat_map(pieces_of).collect();
        join(&mut out, Node::Leaf { pieces, field: Field::No, instr: String::new(), label });
        i = last + 1;
    }
    out
}

fn join(out: &mut Vec<Node>, n: Node) {
    if matches!(&n, Node::Text { text, .. } if text.is_empty()) {
        return;
    }
    if let (Some(Node::Leaf { pieces, label, .. }), Node::Leaf { pieces: more, label: l2, .. }) = (out.last_mut(), &n) {
        for p in more {
            match (pieces.last_mut(), p) {
                (Some(Piece::Whole(a)), Piece::Whole(b)) if a.end == b.start => a.end = b.end,
                (Some(Piece::InRun { fmt: f1, code: a }), Piece::InRun { fmt: f2, code: b }) if f1 == f2 && a.end == b.start => a.end = b.end,
                (_, p) => pieces.push(p.clone()),
            }
        }
        if !label.split(", ").any(|l| l == l2) {
            *label = format!("{label}, {l2}");
        }
        return;
    }
    out.push(n);
}

struct Writer<'f> {
    formats: &'f [Format],
    tags: Vec<TagInfo>,
    codes: Vec<Code>,
}

impl Writer<'_> {
    fn add(&mut self, label: &str, title: &str, css: &str, optional: bool, code: Code) -> u32 {
        let n = self.tags.len() as u32 + 1;
        self.tags.push(TagInfo { n, label: label.into(), title: title.into(), css: css.into(), optional });
        self.codes.push(code);
        n
    }
    fn write(&mut self, nodes: &[Node], base: usize, out: &mut Seg) {
        let mut open: Option<(u32, usize)> = None;
        for (i, n) in nodes.iter().enumerate() {
            match n {
                Node::Text { fmt, text, .. } => {
                    let current = open.map_or(base, |o| o.1);
                    // A space has no look of its own unless something is drawn on it.
                    let drawn = |f: usize| self.formats[f].css.contains("text-decoration") || self.formats[f].css.contains("background");
                    let plain_space = text.trim().is_empty() && !drawn(*fmt) && !drawn(current);
                    if *fmt != current && !plain_space {
                        if let Some((n, _)) = open.take() {
                            out.push(Inline::Tag(n, Kind::Close));
                        }
                        if *fmt != base {
                            let f = &self.formats[*fmt];
                            let (label, css) = (f.label.clone(), f.css.clone());
                            let n = self.add(&label, "", &css, true, Code::Format(*fmt));
                            out.push(Inline::Tag(n, Kind::Open));
                            open = Some((n, *fmt));
                        }
                    }
                    out.push(Inline::Text(text.clone()));
                }
                Node::Leaf { pieces, label, .. } => {
                    let goes_on = matches!((open, nodes.get(i + 1)), (Some((_, f)), Some(Node::Text { fmt, .. })) if f == *fmt);
                    if !goes_on && let Some((n, _)) = open.take() {
                        out.push(Inline::Tag(n, Kind::Close));
                    }
                    let n = self.add(label, "", "", false, Code::Single(pieces.clone()));
                    out.push(Inline::Tag(n, Kind::Single));
                }
                Node::Wrap { open: o, close, kids, label, title } => {
                    if let Some((n, _)) = open.take() {
                        out.push(Inline::Tag(n, Kind::Close));
                    }
                    let fmt = main_format(kids).unwrap_or(base);
                    let css = if fmt == base { String::new() } else { self.formats[fmt].css.clone() };
                    let css = if label == "link" { format!("{css}text-decoration:underline;") } else { css };
                    let n = self.add(label, title, &css, false, Code::Wrap { open: o.clone(), close: close.clone(), fmt });
                    out.push(Inline::Tag(n, Kind::Open));
                    self.write(kids, fmt, out);
                    out.push(Inline::Tag(n, Kind::Close));
                }
            }
        }
        if let Some((n, _)) = open {
            out.push(Inline::Tag(n, Kind::Close));
        }
    }
}

struct Output<'w, 'a> {
    part: &'w Part<'a>,
    para: &'w Para,
    o: &'w Options,
    original: &'w dyn Fn(R) -> String,
    out: String,
}

impl Output<'_, '_> {
    fn prefix(&self) -> &str {
        let p = match self.para.family {
            Family::Word => &self.part.word,
            Family::Drawing => &self.part.drawing,
            Family::Sheet => &self.part.sheet,
        };
        p.as_deref().unwrap_or("")
    }

    /// Paragraph properties, with the reading direction set for right-to-left languages.
    fn props(&mut self) {
        let raw = self.para.props.clone().map(|r| (self.original)(r));
        let p = self.prefix().to_string();
        let out = match (self.para.family, self.o.rtl()) {
            (Family::Word, true) => Some(insert_ordered(raw, &format!("{p}pPr"), &format!("<{p}bidi/>"), &p, PPR_BEFORE_BIDI)),
            (Family::Drawing, true) => Some(match raw {
                Some(r) => set_attr(&set_attr(&r, "rtl", "1"), "algn", if attr_in(&r, "algn").as_deref() == Some("ctr") { "ctr" } else { "r" }),
                None => format!("<{p}pPr algn=\"r\" rtl=\"1\"/>"),
            }),
            _ => raw,
        };
        self.out.push_str(&out.unwrap_or_default());
    }

    fn content(&mut self, seg: &[Inline]) {
        let simple = self.para.family == Family::Sheet && self.para.formats[self.para.base].raw.is_none() && seg.iter().all(|i| matches!(i, Inline::Text(_)));
        if simple {
            let p = self.prefix().to_string();
            self.out.push_str(&format!("<{p}t xml:space=\"preserve\">{}</{p}t>", escape(&crate::inline::plain(seg))));
        } else {
            let mut fmt = self.para.base;
            let mut stack = vec![];
            for i in seg {
                match i {
                    Inline::Text(t) => self.text(fmt, t),
                    Inline::Tag(n, k) => {
                        let Some(code) = self.para.codes.get(*n as usize - 1) else { continue };
                        match (code.clone(), k) {
                            (Code::Format(f), Kind::Open) => {
                                stack.push(fmt);
                                fmt = f;
                            }
                            (Code::Wrap { open, fmt: f, .. }, Kind::Open) => {
                                stack.push(fmt);
                                fmt = f;
                                self.out.push_str(&(self.original)(open));
                            }
                            (Code::Single(pieces), _) => pieces.iter().for_each(|p| self.piece(p)),
                            (Code::Wrap { close, .. }, Kind::Close) => {
                                fmt = stack.pop().unwrap_or(self.para.base);
                                self.out.push_str(&(self.original)(close));
                            }
                            (_, _) => fmt = stack.pop().unwrap_or(self.para.base),
                        }
                    }
                }
            }
        }
        if let Some(t) = &self.para.tail {
            self.out.push_str(&(self.original)(t.clone()));
        }
    }

    fn piece(&mut self, p: &Piece) {
        match p {
            Piece::Whole(r) => self.out.push_str(&(self.original)(r.clone())),
            Piece::InRun { fmt, code } => {
                let p = self.prefix().to_string();
                let props = self.run_props(*fmt, &p).unwrap_or_default();
                let code = (self.original)(code.clone());
                self.out.push_str(&format!("<{p}r>{props}{code}</{p}r>"));
            }
        }
    }

    /// Formatting as the file has it, without the record of who changed it when: that record
    /// has a number that may appear only once.
    fn run_props(&self, fmt: usize, p: &str) -> Option<String> {
        let raw = self.part.dom.text[self.para.formats[fmt].raw.clone()?].to_string();
        Some(match element(&raw, &format!("{p}rPrChange")) {
            Some(r) => format!("{}{}", &raw[..r.start], &raw[r.end..]),
            None => raw,
        })
    }

    fn text(&mut self, fmt: usize, t: &str) {
        let p = self.prefix().to_string();
        let raw = self.run_props(fmt, &p);
        match self.para.family {
            Family::Sheet => {
                let props = raw.unwrap_or_default();
                self.out.push_str(&format!("<{p}r>{props}<{p}t xml:space=\"preserve\">{}</{p}t></{p}r>", escape(t)));
            }
            Family::Drawing => {
                let lang = &self.o.tgt;
                let props = raw.map_or_else(|| format!("<{p}rPr lang=\"{}\"/>", escape_attr(lang)), |r| set_attr(&r, "lang", lang));
                for (i, line) in t.split('\n').enumerate() {
                    if i > 0 {
                        self.out.push_str(&format!("<{p}br>{props}</{p}br>"));
                    }
                    if !line.is_empty() {
                        self.out.push_str(&format!("<{p}r>{props}<{p}t>{}</{p}t></{p}r>", escape(line)));
                    }
                }
            }
            Family::Word => {
                let props = self.word_props(raw, &p);
                let mut body = String::new();
                let mut words = String::new();
                let flush = |words: &mut String, body: &mut String| {
                    if !words.is_empty() {
                        body.push_str(&format!("<{p}t xml:space=\"preserve\">{}</{p}t>", escape(words)));
                        words.clear();
                    }
                };
                for c in t.chars() {
                    let code = match c {
                        '\n' => "br",
                        '\t' => "tab",
                        '\u{2011}' => "noBreakHyphen",
                        '\u{AD}' => "softHyphen",
                        c => {
                            words.push(c);
                            continue;
                        }
                    };
                    flush(&mut words, &mut body);
                    body.push_str(&format!("<{p}{code}/>"));
                }
                flush(&mut words, &mut body);
                if !body.is_empty() {
                    self.out.push_str(&format!("<{p}r>{props}{body}</{p}r>"));
                }
            }
        }
    }

    /// Run properties with the new language, so that Word checks spelling in the right one.
    fn word_props(&self, raw: Option<String>, p: &str) -> String {
        let tag = escape_attr(&self.o.tgt);
        let rtl = self.o.rtl();
        let mut raw = raw;
        if rtl {
            raw = Some(insert_ordered(raw, &format!("{p}rPr"), &format!("<{p}rtl/>"), p, RPR_BEFORE_RTL));
            // Right-to-left text takes its weight, slant and size from separate settings.
            for (from, to) in [("b", "bCs"), ("i", "iCs"), ("sz", "szCs")] {
                let r = raw.clone().unwrap_or_default();
                if let Some(e) = element(&r, &format!("{p}{from}")).filter(|_| element(&r, &format!("{p}{to}")).is_none()) {
                    let copy = r[e.clone()].replacen(&format!("<{p}{from}"), &format!("<{p}{to}"), 1);
                    raw = Some(format!("{}{copy}{}", &r[..e.end], &r[e.end..]));
                }
            }
        }
        let attr = if rtl { "bidi" } else if is_east_asian(&self.o.tgt) { "eastAsia" } else { "val" };
        let r = raw.unwrap_or_default();
        if let Some(e) = element(&r, &format!("{p}lang")) {
            let new = set_attr(&r[e.clone()], &format!("{p}{attr}"), &self.o.tgt);
            return format!("{}{new}{}", &r[..e.start], &r[e.end..]);
        }
        insert_ordered(Some(r).filter(|r| !r.is_empty()), &format!("{p}rPr"), &format!("<{p}lang {p}{attr}=\"{tag}\"/>"), p, RPR_BEFORE_LANG)
    }
}

pub const PPR_BEFORE_BIDI: &[&str] = &["pStyle", "keepNext", "keepLines", "pageBreakBefore", "framePr", "widowControl", "numPr", "suppressLineNumbers", "pBdr", "shd", "tabs", "suppressAutoHyphens", "kinsoku", "wordWrap", "overflowPunct", "topLinePunct", "autoSpaceDE", "autoSpaceDN"];
const RPR_BEFORE_RTL: &[&str] = &["ins", "del", "moveFrom", "moveTo", "rStyle", "rFonts", "b", "bCs", "i", "iCs", "caps", "smallCaps", "strike", "dstrike", "outline", "shadow", "emboss", "imprint", "noProof", "snapToGrid", "vanish", "webHidden", "color", "spacing", "w", "kern", "position", "sz", "szCs", "highlight", "u", "effect", "bdr", "shd", "fitText", "vertAlign"];
const RPR_BEFORE_LANG: &[&str] = &["ins", "del", "moveFrom", "moveTo", "rStyle", "rFonts", "b", "bCs", "i", "iCs", "caps", "smallCaps", "strike", "dstrike", "outline", "shadow", "emboss", "imprint", "noProof", "snapToGrid", "vanish", "webHidden", "color", "spacing", "w", "kern", "position", "sz", "szCs", "highlight", "u", "effect", "bdr", "shd", "fitText", "vertAlign", "rtl", "cs", "em"];

/// Puts an element into a list of properties after the ones the standard wants before it.
pub fn insert_ordered(raw: Option<String>, holder: &str, new: &str, prefix: &str, before: &[&str]) -> String {
    let Some(raw) = raw else { return format!("<{holder}>{new}</{holder}>") };
    let name = new.trim_start_matches('<').split([' ', '/', '>']).next().unwrap_or("").to_string();
    let Ok(d) = Dom::parse(&raw) else { return raw };
    let root = d.root();
    if let Some(old) = d.els(root).find(|k| d.name(*k) == name) {
        let r = d.range(old);
        return format!("{}{new}{}", &raw[..r.start], &raw[r.end..]);
    }
    if d.is_empty_tag(root) {
        let open = raw.trim_end().trim_end_matches("/>").trim_end();
        return format!("{open}>{new}</{holder}>");
    }
    let at = d.els(root).take_while(|k| d.name(*k).strip_prefix(prefix).is_some_and(|n| before.contains(&n))).last().map_or(d.inner(root).start, |k| d.range(k).end);
    format!("{}{new}{}", &raw[..at], &raw[at..])
}

/// The first element of that name in a scrap of XML.
fn element(raw: &str, name: &str) -> Option<R> {
    let d = Dom::parse(raw).ok()?;
    d.els(d.root()).find(|k| d.name(*k) == name).map(|k| d.range(k))
}
fn attr_in(raw: &str, name: &str) -> Option<String> {
    let d = Dom::parse(raw).ok()?;
    d.attrs(d.root()).find(|(n, _)| *n == name).map(|(_, r)| raw[r].to_string())
}
/// Sets an attribute on the outermost element of a scrap of XML.
pub fn set_attr(raw: &str, name: &str, value: &str) -> String {
    let Ok(d) = Dom::parse(raw) else { return raw.into() };
    let root = d.root();
    let v = escape_attr(value);
    if let Some((_, r)) = d.attrs(root).find(|(n, _)| *n == name) {
        return format!("{}{v}{}", &raw[..r.start], &raw[r.end..]);
    }
    let at = d.range(root).start + 1 + d.name(root).len();
    format!("{} {name}=\"{v}\"{}", &raw[..at], &raw[at..])
}

/// How run properties look, in CSS and in a word or two for the tag.
fn look(d: &Dom, props: Id, family: Family) -> (String, String) {
    let mut css = String::new();
    let mut words: Vec<&str> = vec![];
    let on = |k: Id| !matches!(d.attr(k, "val").as_deref(), Some("0" | "false" | "none" | "off"));
    let hex = |v: &str| v.len() == 6 && v.chars().all(|c| c.is_ascii_hexdigit());
    if family == Family::Drawing {
        let a = |n: &str| d.attr(props, n).unwrap_or_default();
        if matches!(a("b").as_str(), "1" | "true") {
            css.push_str("font-weight:bold;");
            words.push("bold");
        }
        if matches!(a("i").as_str(), "1" | "true") {
            css.push_str("font-style:italic;");
            words.push("italic");
        }
        if !matches!(a("u").as_str(), "" | "none") {
            css.push_str("text-decoration:underline;");
            words.push("underline");
        }
        if let Ok(b) = a("baseline").parse::<i32>() && b != 0 {
            css.push_str(if b > 0 { "vertical-align:super;font-size:smaller;" } else { "vertical-align:sub;font-size:smaller;" });
            words.push(if b > 0 { "superscript" } else { "subscript" });
        }
        if let Ok(s) = a("sz").parse::<f32>() {
            css.push_str(&format!("font-size:{}pt;", s / 100.0));
            words.push("size");
        }
        if d.child(props, "hlinkClick").is_some() {
            css.push_str("text-decoration:underline;");
            words.push("link");
        }
        if let Some(c) = d.path(props, &["solidFill", "srgbClr"]).and_then(|c| d.attr(c, "val")).filter(|c| hex(c)) {
            css.push_str(&format!("color:#{c};"));
            words.push("colour");
        }
    } else {
        for k in d.els(props) {
            let v = d.attr(k, "val").unwrap_or_default();
            match d.local(k) {
                "b" if on(k) => {
                    css.push_str("font-weight:bold;");
                    words.push("bold");
                }
                "i" if on(k) => {
                    css.push_str("font-style:italic;");
                    words.push("italic");
                }
                "u" if on(k) => {
                    css.push_str("text-decoration:underline;");
                    words.push("underline");
                }
                "strike" | "dstrike" if on(k) => {
                    css.push_str("text-decoration:line-through;");
                    words.push("struck");
                }
                "caps" if on(k) => css.push_str("text-transform:uppercase;"),
                "smallCaps" if on(k) => {
                    css.push_str("font-variant:small-caps;");
                    words.push("small caps");
                }
                "vertAlign" if v == "superscript" => {
                    css.push_str("vertical-align:super;font-size:smaller;");
                    words.push("superscript");
                }
                "vertAlign" if v == "subscript" => {
                    css.push_str("vertical-align:sub;font-size:smaller;");
                    words.push("subscript");
                }
                "sz" => {
                    if let Ok(s) = v.parse::<f32>() {
                        css.push_str(&format!("font-size:{}pt;", if family == Family::Word { s / 2.0 } else { s }));
                        words.push("size");
                    }
                }
                "color" => {
                    let c = if family == Family::Word { v } else { d.attr(k, "rgb").unwrap_or_default().chars().skip(2).collect() };
                    if hex(&c) {
                        css.push_str(&format!("color:#{c};"));
                        words.push("colour");
                    }
                }
                "highlight" if v.chars().all(|c| c.is_ascii_alphabetic()) => {
                    css.push_str(&format!("background:{};", v.to_lowercase()));
                    words.push("highlight");
                }
                "shd" => {
                    if let Some(f) = d.attr(k, "fill").filter(|f| hex(f)) {
                        css.push_str(&format!("background:#{f};"));
                    }
                }
                "rStyle" => words.push("style"),
                "rFonts" | "rFont" => words.push("font"),
                _ => {}
            }
        }
    }
    words.dedup();
    // The strongest one or two words are enough on a tag.
    let label = if words.is_empty() { "format".into() } else { words.iter().take(2).copied().collect::<Vec<_>>().join(" ") };
    (css, label)
}

/// The look of run properties in a style sheet.
pub fn css(d: &Dom, props: Id) -> String {
    look(d, props, Family::Word).0
}
