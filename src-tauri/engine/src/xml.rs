// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! An XML reader that remembers where everything was. Files are never rebuilt from a tree:
//! translations are spliced into the original text, so all else stays byte for byte.
use crate::error::{Error, Result};
use std::ops::Range;

pub type R = Range<usize>;
pub type Id = usize;
const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum What {
    Element,
    Text,
    CData,
    /// Comments, processing instructions and the document type.
    Other,
}

#[derive(Debug, Clone)]
struct Node {
    what: What,
    start: u32,
    end: u32,
    /// For elements: the content between the tags. Empty for `<a/>`.
    inner: (u32, u32),
    name_end: u32,
    parent: u32,
    first: u32,
    next: u32,
}

pub struct Dom<'a> {
    pub text: &'a str,
    nodes: Vec<Node>,
}

fn bad(text: &str, at: usize, why: &str) -> Error {
    let line = text.get(..at).map_or(0, |t| t.matches('\n').count() + 1);
    Error::damaged("XML", format!("{why} (line {line})"))
}

impl<'a> Dom<'a> {
    pub fn parse(text: &'a str) -> Result<Self> {
        if text.len() >= NONE as usize {
            return Err(Error::new("This file is larger than 4 GB.", "Split it into smaller files."));
        }
        let b = text.as_bytes();
        let mut nodes = vec![Node { what: What::Element, start: 0, end: text.len() as u32, inner: (0, text.len() as u32), name_end: 0, parent: NONE, first: NONE, next: NONE }];
        let mut stack: Vec<usize> = vec![0];
        let mut last: Vec<u32> = vec![NONE];
        let mut i = 0;
        let add = |nodes: &mut Vec<Node>, stack: &[usize], last: &mut [u32], mut n: Node| -> usize {
            let id = nodes.len();
            let (Some(p), Some(l)) = (stack.last(), last.last_mut()) else { return id };
            n.parent = *p as u32;
            if *l == NONE {
                nodes[*p].first = id as u32;
            } else {
                nodes[*l as usize].next = id as u32;
            }
            *l = id as u32;
            nodes.push(n);
            id
        };
        let node = |what, start: usize, end: usize| Node { what, start: start as u32, end: end as u32, inner: (end as u32, end as u32), name_end: 0, parent: NONE, first: NONE, next: NONE };
        while i < b.len() {
            if b[i] != b'<' {
                let end = memchr(b'<', &b[i..]).map_or(b.len(), |n| i + n);
                add(&mut nodes, &stack, &mut last, node(What::Text, i, end));
                i = end;
                continue;
            }
            let rest = &text[i..];
            let until = |mark: &str, from: usize| rest.get(from..).and_then(|r| r.find(mark)).map(|n| i + from + n + mark.len()).ok_or_else(|| bad(text, i, "Something is opened and never closed"));
            if rest.starts_with("<!--") {
                let end = until("-->", 4)?;
                add(&mut nodes, &stack, &mut last, node(What::Other, i, end));
                i = end;
            } else if rest.starts_with("<![CDATA[") {
                let end = until("]]>", 9)?;
                add(&mut nodes, &stack, &mut last, node(What::CData, i, end));
                i = end;
            } else if rest.starts_with("<?") {
                let end = until("?>", 2)?;
                add(&mut nodes, &stack, &mut last, node(What::Other, i, end));
                i = end;
            } else if rest.starts_with("<!") {
                let mut depth = 0;
                let mut j = i;
                loop {
                    match b.get(j) {
                        Some(b'[') => depth += 1,
                        Some(b']') => depth -= 1,
                        Some(b'>') if depth <= 0 => break,
                        None => return Err(bad(text, i, "The document type is not closed")),
                        _ => {}
                    }
                    j += 1;
                }
                add(&mut nodes, &stack, &mut last, node(What::Other, i, j + 1));
                i = j + 1;
            } else if rest.starts_with("</") {
                let end = until(">", 2)?;
                let name = text[i + 2..end - 1].trim_end();
                let open = if stack.len() > 1 { stack.pop() } else { None };
                last.pop();
                let Some(open) = open else { return Err(bad(text, i, "An end tag has no start tag")) };
                let n = &mut nodes[open];
                if &text[n.start as usize + 1..n.name_end as usize] != name {
                    return Err(bad(text, i, &format!("</{name}> does not match")));
                }
                n.inner.1 = i as u32;
                n.end = end as u32;
                i = end;
            } else {
                let mut j = i + 1;
                while b.get(j).is_some_and(|c| !c.is_ascii_whitespace() && !b"/>".contains(c)) {
                    j += 1;
                }
                let name_end = j;
                if name_end == i + 1 {
                    return Err(bad(text, i, "A tag has no name"));
                }
                loop {
                    match b.get(j) {
                        Some(q @ (b'"' | b'\'')) => {
                            j += 1 + memchr(*q, &b[j + 1..]).ok_or_else(|| bad(text, i, "An attribute is not closed"))? + 1;
                        }
                        Some(b'>') => break,
                        Some(b'<') | None => return Err(bad(text, i, "A tag is not closed")),
                        _ => j += 1,
                    }
                }
                let empty = b[j - 1] == b'/';
                let mut n = node(What::Element, i, j + 1);
                n.name_end = name_end as u32;
                let id = add(&mut nodes, &stack, &mut last, n);
                if !empty {
                    if stack.len() > 1000 {
                        return Err(bad(text, i, "Tags are nested more than 1,000 deep"));
                    }
                    stack.push(id);
                    last.push(NONE);
                }
                i = j + 1;
            }
        }
        if stack.len() > 1 {
            return Err(bad(text, text.len(), "The file ends too early"));
        }
        if !nodes.iter().skip(1).any(|n| n.what == What::Element) {
            return Err(bad(text, 0, "There is no XML in it"));
        }
        Ok(Self { text, nodes })
    }

    fn opt(n: u32) -> Option<Id> {
        (n != NONE).then_some(n as usize)
    }
    pub fn all(&self) -> impl Iterator<Item = Id> + use<'a> {
        1..self.nodes.len()
    }
    /// The outermost element.
    pub fn root(&self) -> Id {
        self.kids(0).find(|k| self.what(*k) == What::Element).unwrap_or(0)
    }
    pub fn what(&self, id: Id) -> What {
        self.nodes[id].what
    }
    pub fn kids(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        std::iter::successors(Self::opt(self.nodes[id].first), |n| Self::opt(self.nodes[*n].next))
    }
    pub fn els(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        self.kids(id).filter(|k| self.what(*k) == What::Element)
    }
    pub fn parent(&self, id: Id) -> Option<Id> {
        Self::opt(self.nodes[id].parent)
    }
    pub fn range(&self, id: Id) -> R {
        let n = &self.nodes[id];
        n.start as usize..n.end as usize
    }
    pub fn inner(&self, id: Id) -> R {
        let n = &self.nodes[id];
        n.inner.0 as usize..n.inner.1 as usize
    }
    pub fn raw(&self, id: Id) -> &'a str {
        &self.text[self.range(id)]
    }
    /// The start tag, such as `<a b="c">`.
    pub fn open_tag(&self, id: Id) -> R {
        let n = &self.nodes[id];
        n.start as usize..n.inner.0 as usize
    }
    pub fn close_tag(&self, id: Id) -> R {
        let n = &self.nodes[id];
        n.inner.1 as usize..n.end as usize
    }
    pub fn is_empty_tag(&self, id: Id) -> bool {
        let n = &self.nodes[id];
        n.inner.0 == n.end
    }
    pub fn name(&self, id: Id) -> &'a str {
        let n = &self.nodes[id];
        if n.what != What::Element || id == 0 { "" } else { &self.text[n.start as usize + 1..n.name_end as usize] }
    }
    pub fn local(&self, id: Id) -> &'a str {
        local(self.name(id))
    }
    pub fn child(&self, id: Id, name: &str) -> Option<Id> {
        self.els(id).find(|k| self.local(*k) == name)
    }
    pub fn path(&self, id: Id, names: &[&str]) -> Option<Id> {
        names.iter().try_fold(id, |id, n| self.child(id, n))
    }
    /// Every element inside, in document order.
    pub fn below(&self, id: Id) -> impl Iterator<Item = Id> + '_ {
        let end = self.nodes[id].end;
        (id + 1..self.nodes.len()).take_while(move |n| self.nodes[*n].start < end).filter(|n| self.what(*n) == What::Element)
    }
    pub fn attrs(&self, id: Id) -> Attrs<'a> {
        let n = &self.nodes[id];
        let end = if id == 0 || n.what != What::Element { n.name_end } else if n.inner.0 == n.end { n.end - 2 } else { n.inner.0 - 1 };
        Attrs { text: self.text, at: n.name_end as usize, end: (end as usize).max(n.name_end as usize) }
    }
    /// Where the value of an attribute is, without its quotes. The prefix is ignored unless asked for.
    pub fn attr_range(&self, id: Id, name: &str) -> Option<R> {
        self.attrs(id).find(|(n, _)| *n == name || (!name.contains(':') && local(n) == name)).map(|(_, r)| r)
    }
    pub fn attr(&self, id: Id, name: &str) -> Option<String> {
        self.attr_range(id, name).map(|r| unescape(&self.text[r]))
    }
    /// All text inside, decoded.
    pub fn text_of(&self, id: Id) -> String {
        let end = self.nodes[id].end;
        let mut s = String::new();
        for n in (id..self.nodes.len()).take_while(|n| *n == id || self.nodes[*n].start < end) {
            s.push_str(&self.decoded(n));
        }
        s
    }
    /// The text of one text or CDATA node.
    pub fn decoded(&self, id: Id) -> String {
        match self.what(id) {
            What::Text => unescape(self.raw(id)),
            What::CData => self.raw(id)[9..self.raw(id).len() - 3].into(),
            _ => String::new(),
        }
    }
}

pub fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn memchr(c: u8, b: &[u8]) -> Option<usize> {
    b.iter().position(|x| *x == c)
}

pub struct Attrs<'a> {
    text: &'a str,
    at: usize,
    end: usize,
}
impl<'a> Iterator for Attrs<'a> {
    type Item = (&'a str, R);
    fn next(&mut self) -> Option<Self::Item> {
        let b = self.text.as_bytes();
        while self.at < self.end && b[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
        let s = self.at;
        while self.at < self.end && b[self.at] != b'=' && !b[self.at].is_ascii_whitespace() {
            self.at += 1;
        }
        let name = &self.text[s..self.at];
        while self.at < self.end && b[self.at] != b'"' && b[self.at] != b'\'' {
            self.at += 1;
        }
        if self.at >= self.end || name.is_empty() {
            return None;
        }
        let q = b[self.at];
        let from = self.at + 1;
        let to = from + memchr(q, &b[from..])?;
        self.at = to + 1;
        Some((name, from..to))
    }
}

/// Decodes the five XML names and character numbers. Anything else stays as written.
pub fn unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.into();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|e| *e < 14);
        let c = end.and_then(|e| char_for(&rest[1..e]));
        match (c, end) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}
fn char_for(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        _ => {
            let n = name.strip_prefix('#')?;
            let v = match n.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok()?,
                None => n.parse().ok()?,
            };
            char::from_u32(v)?
        }
    })
}

/// For text between tags. Characters XML cannot hold at all are dropped.
pub fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\t' | '\n' => out.push(c),
            '\r' => out.push_str("&#13;"),
            c if (c as u32) < 32 || c == '\u{FFFE}' || c == '\u{FFFF}' => {}
            c => out.push(c),
        }
    }
    out
}
pub fn escape_attr(s: &str) -> String {
    escape(s).replace('"', "&quot;").replace('\n', "&#10;").replace('\t', "&#9;")
}

/// Replaces parts of a text. Parts may lie inside each other; `make` gets a way to write out
/// a stretch of the original with the parts inside it already replaced.
pub struct Splice<'a> {
    pub text: &'a str,
    /// Sorted by start, longer first.
    pub parts: Vec<R>,
}
type Make<'m> = dyn Fn(usize, &dyn Fn(R) -> String) -> Option<String> + 'm;
impl Splice<'_> {
    pub fn run(&self, make: &Make) -> String {
        self.write(0..self.text.len(), 0, make)
    }
    fn write(&self, r: R, from: usize, make: &Make) -> String {
        let mut out = String::new();
        let mut at = r.start;
        let mut i = from.max(self.parts.partition_point(|p| p.start < r.start));
        while let Some(p) = self.parts.get(i) {
            if p.start >= r.end && !(p.start == r.end && p.is_empty() && r.end == self.text.len()) {
                break;
            }
            if p.start < at || p.end > r.end {
                i += 1;
                continue;
            }
            out.push_str(&self.text[at..p.start]);
            match make(i, &|r| self.write(r, i + 1, make)) {
                Some(s) => out.push_str(&s),
                None => out.push_str(&self.write(p.clone(), i + 1, make)),
            }
            at = p.end;
            i += 1;
        }
        out.push_str(&self.text[at..r.end]);
        out
    }
}

/// The first prefix bound to a namespace whose address ends with `suffix`, with its colon.
pub fn prefix_for(text: &str, suffixes: &[&str]) -> Option<String> {
    let mut at = 0;
    while let Some(i) = text[at..].find("xmlns") {
        let s = at + i + 5;
        at = s;
        let rest = &text[s..text.floor_char_boundary(s + 300)];
        let Some(eq) = rest.find('=') else { continue };
        let name = rest[..eq].trim();
        let Some(q) = rest[eq + 1..].trim_start().chars().next().filter(|c| "\"'".contains(*c)) else { continue };
        let Some(v) = rest[eq + 1..].trim_start()[1..].split(q).next() else { continue };
        if suffixes.iter().any(|x| v.ends_with(x)) {
            return Some(name.strip_prefix(':').map_or(String::new(), |p| format!("{p}:")));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    const X: &str = "<?xml version=\"1.0\"?>\n<!DOCTYPE a [<!ENTITY x \"y>\">]><w:a x='1 > 0' b=\"&quot;q\"><!-- <b> --><b/>t &amp; <c>u</c><![CDATA[<z>]]></w:a>\n";

    #[test]
    fn positions_cover_the_text() {
        let d = Dom::parse(X).unwrap();
        let a = d.root();
        assert_eq!(d.name(a), "w:a");
        assert_eq!(d.attr(a, "x").as_deref(), Some("1 > 0"));
        assert_eq!(d.attr(a, "b").as_deref(), Some("\"q"));
        assert_eq!(d.text_of(a), "t & u<z>");
        let c = d.child(a, "c").unwrap();
        assert_eq!((d.raw(c), &X[d.inner(c)]), ("<c>u</c>", "u"));
        assert!(d.is_empty_tag(d.child(a, "b").unwrap()));
    }
    #[test]
    fn broken_files_are_refused() {
        for s in ["", "plain", "<a>", "<a></b>", "</a>", "<a b='></a>", "<a><b></a></b>", "<a", "<!-- x"] {
            assert!(Dom::parse(s).is_err(), "{s}");
        }
    }
    #[test]
    fn splice_handles_parts_inside_parts() {
        let s = Splice { text: "0123456789", parts: vec![1..8, 3..5, 9..9] };
        assert_eq!(s.run(&|_, _| None), "0123456789");
        assert_eq!(s.run(&|i, w| match i { 0 => Some(format!("[{}]", w(2..7))), 1 => Some("x".into()), _ => Some("+".into()) }), "0[2x56]8+9");
        assert_eq!(s.run(&|i, _| (i == 1).then(|| "x".into())), "012x56789");
    }
    #[test]
    fn prefixes() {
        assert_eq!(prefix_for("<a xmlns:q='http://x/main'>", &["/main"]).as_deref(), Some("q:"));
        assert_eq!(prefix_for("<a xmlns=\"http://x/main\">", &["/main"]).as_deref(), Some(""));
        assert_eq!(prefix_for("<a>", &["/main"]), None);
    }
}
