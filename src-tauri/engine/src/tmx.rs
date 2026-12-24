// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! TMX translation memories, read piece by piece so that their size does not matter.
use crate::error::{Error, Result};
use crate::inline::{Inline, Kind, Seg, is_blank, renumber_with, tags, tidy};
use crate::segment::primary;
use crate::xml::{Dom, Id, What, escape, escape_attr};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    pub source: Seg,
    pub target: Seg,
    pub changed: Option<i64>,
    pub by: String,
    pub note: String,
}

fn same_language(a: &str, b: &str) -> u8 {
    let n = |s: &str| s.replace('_', "-").to_lowercase();
    if n(a) == n(b) { 2 } else { u8::from(primary(&n(a)) == primary(&n(b))) }
}

/// A reader that turns any encoding into UTF-8.
fn utf8(mut r: impl Read + 'static) -> Result<Box<dyn BufRead>> {
    let mut head = vec![0; 1024];
    let mut n = 0;
    while n < head.len() {
        match r.read(&mut head[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) => return Err(Error::damaged("TMX", e)),
        }
    }
    head.truncate(n);
    let first = String::from_utf8_lossy(&head).into_owned();
    let label = crate::encoding::named(first.split("?>").next().unwrap_or(""), "encoding").and_then(|l| encoding_rs::Encoding::for_label(l.as_bytes()));
    // The byte order mark, if there is one, wins over the label.
    let two = matches!(head.get(..4), Some([b'<', 0, _, 0])).then_some(encoding_rs::UTF_16LE);
    let label = two.or(label.filter(|l| *l != encoding_rs::UTF_16LE && *l != encoding_rs::UTF_16BE));
    let all = std::io::Cursor::new(head).chain(r);
    Ok(Box::new(BufReader::with_capacity(1 << 20, encoding_rs_io::DecodeReaderBytesBuilder::new().encoding(label).build(all))))
}

/// Which languages a file holds, from its first few hundred entries.
pub fn languages(r: impl Read + 'static) -> Result<Vec<String>> {
    let mut out: Vec<String> = vec![];
    let mut n = 0;
    each_unit(utf8(r)?, &mut |d| {
        for v in d.els(d.root()).filter(|v| d.local(*v) == "tuv") {
            if let Some(l) = d.attr(v, "lang") && !out.contains(&l) {
                out.push(l);
            }
        }
        n += 1;
        Ok(n < 300)
    })?;
    Ok(out)
}

fn each_unit(mut r: Box<dyn BufRead>, f: &mut dyn FnMut(&Dom) -> Result<bool>) -> Result<()> {
    let mut buf: Vec<u8> = vec![];
    let mut seen_tmx = false;
    let mut chunk = vec![0; 1 << 18];
    let mut ended = false;
    loop {
        if !ended {
            let n = r.read(&mut chunk).map_err(|e| Error::damaged("TMX", e))?;
            ended = n == 0;
            buf.extend_from_slice(&chunk[..n]);
        }
        let keep = buf.len() - buf.iter().rev().take(4).take_while(|b| **b >= 0x80).count();
        let text = match std::str::from_utf8(&buf[..if ended { buf.len() } else { keep }]) {
            Ok(t) => t,
            Err(e) if !ended && e.error_len().is_none() => std::str::from_utf8(&buf[..e.valid_up_to()]).unwrap_or(""),
            Err(e) => return Err(Error::damaged("TMX", e)),
        };
        seen_tmx |= text.contains("<tmx");
        let mut at = 0;
        while let Some(s) = start_of_unit(text, at) {
            let Some(e) = text[s..].find("</tu>") else { break };
            let d = Dom::parse(&text[s..s + e + 5])?;
            if !f(&d)? {
                return Ok(());
            }
            at = s + e + 5;
        }
        if ended {
            if start_of_unit(text, at).is_some() {
                return Err(Error::damaged("TMX", "The file ends in the middle of an entry"));
            }
            break;
        }
        buf.drain(..at);
    }
    if !seen_tmx {
        return Err(Error::damaged("TMX", "There is no <tmx> in it"));
    }
    Ok(())
}

fn start_of_unit(t: &str, mut at: usize) -> Option<usize> {
    while let Some(i) = t[at..].find("<tu") {
        let s = at + i;
        match t.as_bytes().get(s + 3) {
            Some(c) if c.is_ascii_whitespace() || *c == b'>' => return Some(s),
            _ => at = s + 3,
        }
    }
    None
}

/// Calls `f` for every entry that has both languages. `f` returns false to stop.
pub fn read(r: impl Read + 'static, src: &str, tgt: &str, f: &mut dyn FnMut(Entry) -> Result<bool>) -> Result<()> {
    each_unit(utf8(r)?, &mut |d| {
        let tu = d.root();
        let best = |lang: &str| d.els(tu).filter(|v| d.local(*v) == "tuv").map(|v| (same_language(&d.attr(v, "lang").unwrap_or_default(), lang), v)).filter(|(s, _)| *s > 0).max_by_key(|(s, v)| (*s, std::cmp::Reverse(*v))).map(|x| x.1);
        let (Some(a), Some(b)) = (best(src), best(tgt)) else { return Ok(true) };
        let (Some(sa), Some(sb)) = (d.child(a, "seg"), d.child(b, "seg")) else { return Ok(true) };
        let mut names = HashMap::new();
        let (source, target) = (tidy(inline(d, sa, &mut names)), tidy(inline(d, sb, &mut names)));
        if a == b || is_blank(&source) || is_blank(&target) {
            return Ok(true);
        }
        let when = |id: Id| d.attr(id, "changedate").or_else(|| d.attr(id, "creationdate")).and_then(|t| crate::time::read(&t));
        let who = |id: Id| d.attr(id, "changeid").or_else(|| d.attr(id, "creationid"));
        let note = d.els(tu).find(|n| d.local(*n) == "note").map(|n| d.text_of(n)).unwrap_or_default();
        let (source, target) = stored(&source, &target);
        f(Entry { source, target, changed: when(b).or_else(|| when(tu)), by: who(b).or_else(|| who(tu)).unwrap_or_default(), note })
    })
}

/// Numbers the tags from 1 by their place in the source, and drops tags only the translation has.
pub fn stored(source: &[Inline], target: &[Inline]) -> (Seg, Seg) {
    let mut map = HashMap::new();
    let s = renumber_with(source, &mut map);
    let t = target.iter().filter_map(|i| match i {
        Inline::Tag(n, k) => map.get(n).map(|m| Inline::Tag(*m, *k)),
        i => Some(i.clone()),
    }).collect();
    (s, tidy(t))
}

fn inline(d: &Dom, id: Id, names: &mut HashMap<String, u32>) -> Seg {
    let mut out = vec![];
    let mut seen: HashMap<String, u32> = HashMap::new();
    walk(d, id, names, &mut seen, &mut out);
    out
}
fn walk(d: &Dom, id: Id, names: &mut HashMap<String, u32>, seen: &mut HashMap<String, u32>, out: &mut Seg) {
    let kids: Vec<Id> = d.kids(id).collect();
    for k in kids {
        match d.what(k) {
            What::Text | What::CData => out.push(Inline::Text(d.decoded(k))),
            What::Other => {}
            What::Element => {
                let name = d.local(k);
                let number = |key: String, names: &mut HashMap<String, u32>| {
                    let next = names.len() as u32 + 1;
                    *names.entry(key).or_insert(next)
                };
                // Codes without a number of their own are told apart by their order.
                let nth = |seen: &mut HashMap<String, u32>, what: &str| {
                    let c = seen.entry(what.into()).or_insert(0);
                    *c += 1;
                    format!("{what} no {c}")
                };
                match name {
                    "bpt" | "ept" => {
                        let n = number(format!("pair {}", d.attr(k, "i").unwrap_or_default()), names);
                        out.push(Inline::Tag(n, if name == "bpt" { Kind::Open } else { Kind::Close }));
                    }
                    "hi" => {
                        let key = d.attr(k, "x").map(|x| format!("hi {x}")).unwrap_or_else(|| nth(seen, "hi"));
                        let n = number(key, names);
                        out.push(Inline::Tag(n, Kind::Open));
                        walk(d, k, names, seen, out);
                        out.push(Inline::Tag(n, Kind::Close));
                    }
                    _ => {
                        let key = d.attr(k, "x").map(|x| format!("ph {x}")).unwrap_or_else(|| nth(seen, "ph"));
                        out.push(Inline::Tag(number(key, names), Kind::Single));
                    }
                }
            }
        }
    }
}

/// Fits the tags of a stored translation to the text it is offered for.
pub fn fit_tags(now: &[Inline], stored_source: &[Inline], stored_target: &[Inline]) -> Seg {
    let firsts = |s: &[Inline]| tags(s).into_iter().filter(|t| t.1 != Kind::Close).collect::<Vec<_>>();
    let (a, b) = (firsts(now), firsts(stored_source));
    let mut map = HashMap::new();
    let mut free = a;
    for (n, k) in b {
        if let Some(i) = free.iter().position(|f| f.1 == k) {
            map.insert(n, free.remove(i).0);
        }
    }
    tidy(stored_target.iter().filter_map(|i| match i {
        Inline::Tag(n, k) => map.get(n).map(|m| Inline::Tag(*m, *k)),
        i => Some(i.clone()),
    }).collect())
}

pub struct Writer<W: Write> {
    w: W,
    src: String,
    tgt: String,
}
impl<W: Write> Writer<W> {
    pub fn new(mut w: W, src: &str, tgt: &str) -> std::io::Result<Self> {
        write!(w, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE tmx SYSTEM \"tmx14.dtd\">\n<tmx version=\"1.4\">\n<header creationtool=\"Twinphrase\" creationtoolversion=\"1.0\" segtype=\"sentence\" o-tmf=\"Twinphrase\" adminlang=\"en\" srclang=\"{}\" datatype=\"unknown\"/>\n<body>\n", escape_attr(src))?;
        Ok(Self { w, src: escape_attr(src), tgt: escape_attr(tgt) })
    }
    pub fn add(&mut self, e: &Entry) -> std::io::Result<()> {
        let date = e.changed.map(|c| format!(" changedate=\"{}\"", crate::time::write(c))).unwrap_or_default();
        let by = if e.by.is_empty() { String::new() } else { format!(" changeid=\"{}\"", escape_attr(&e.by)) };
        let note = if e.note.is_empty() { String::new() } else { format!("<note>{}</note>", escape(&e.note)) };
        writeln!(self.w, "<tu{date}{by}>{note}<tuv xml:lang=\"{}\"><seg>{}</seg></tuv><tuv xml:lang=\"{}\"><seg>{}</seg></tuv></tu>", self.src, seg(&e.source), self.tgt, seg(&e.target))
    }
    pub fn finish(mut self) -> std::io::Result<W> {
        self.w.write_all(b"</body>\n</tmx>\n")?;
        self.w.flush()?;
        Ok(self.w)
    }
}
fn seg(s: &[Inline]) -> String {
    let all = tags(s);
    s.iter().map(|i| match i {
        Inline::Text(t) => escape(t),
        Inline::Tag(n, Kind::Open) if all.contains(&(*n, Kind::Close)) => format!("<bpt i=\"{n}\" x=\"{n}\"/>"),
        Inline::Tag(n, Kind::Close) if all.contains(&(*n, Kind::Open)) => format!("<ept i=\"{n}\"/>"),
        Inline::Tag(n, Kind::Single) => format!("<ph x=\"{n}\"/>"),
        Inline::Tag(n, k) => format!("<it x=\"{n}\" pos=\"{}\"/>", if *k == Kind::Open { "begin" } else { "end" }),
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    fn t(s: &str) -> Inline {
        Inline::Text(s.into())
    }

    #[test]
    fn what_is_written_reads_back() {
        let e = vec![
            Entry { source: vec![t("A & "), Inline::Tag(1, Kind::Open), t("b"), Inline::Tag(1, Kind::Close), Inline::Tag(2, Kind::Single)], target: vec![Inline::Tag(2, Kind::Single), Inline::Tag(1, Kind::Open), t("ü <"), Inline::Tag(1, Kind::Close)], changed: Some(1_700_000_000_000), by: "Ada \"L\"".into(), note: "n".into() },
            Entry { source: vec![t("日本")], target: vec![t("Japan")], ..Entry::default() },
        ];
        let mut w = Writer::new(vec![], "de-DE", "en-GB").unwrap();
        e.iter().for_each(|e| w.add(e).unwrap());
        let out = w.finish().unwrap();
        let utf16: Vec<u8> = std::iter::once(0xFEFF).chain(String::from_utf8(out.clone()).unwrap().encode_utf16()).flat_map(u16::to_le_bytes).collect();
        for bytes in [out, utf16] {
            let mut got = vec![];
            read(Cursor::new(bytes.clone()), "de", "en-GB", &mut |e| { got.push(e); Ok(true) }).unwrap();
            assert_eq!(got, e);
            assert_eq!(languages(Cursor::new(bytes)).unwrap(), ["de-DE", "en-GB"]);
        }
        assert!(read(Cursor::new(b"<x/>"), "de", "en", &mut |_| Ok(true)).is_err());
        assert!(read(Cursor::new(b"<tmx><tu><tuv"), "de", "en", &mut |_| Ok(true)).is_err());
    }
    #[test]
    fn tags_move_to_the_text_at_hand() {
        let now = [Inline::Tag(7, Kind::Open), t("Go"), Inline::Tag(7, Kind::Close)];
        let src = [Inline::Tag(1, Kind::Open), t("Go"), Inline::Tag(1, Kind::Close), Inline::Tag(2, Kind::Single)];
        let tgt = [t("Los "), Inline::Tag(1, Kind::Open), t("!"), Inline::Tag(1, Kind::Close), Inline::Tag(2, Kind::Single)];
        assert_eq!(fit_tags(&now, &src, &tgt), [t("Los "), Inline::Tag(7, Kind::Open), t("!"), Inline::Tag(7, Kind::Close)]);
    }
}
