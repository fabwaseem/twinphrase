// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! XLIFF 1.2 and the SDLXLIFF files that Trados Studio makes from it.
use super::{Codes, Done, Extract, Format, Get, Merged, Options, State, Unit, fixes_warning};
use crate::encoding::{Decoded, decode, named, numeric_reference};
use crate::error::{Error, Result};
use crate::inline::{Inline, Kind, Seg, has_letters, tidy};
use crate::xml::{Dom, Id, R, Splice, What, escape, local};
use std::collections::HashMap;

pub fn version(bytes: &[u8]) -> Result<Format> {
    let d = open(bytes)?;
    let dom = Dom::parse(&d.text)?;
    let root = dom.root();
    if dom.local(root) != "xliff" {
        return Err(Error::damaged("XLIFF", format!("It starts with <{}>", dom.name(root))));
    }
    match dom.attr(root, "version").as_deref() {
        Some(v) if v.starts_with("2.") => Ok(Format::Xliff2),
        Some("1.0" | "1.1" | "1.2") | None => Ok(if d.text[..d.text.floor_char_boundary(4000)].contains("sdl.com/FileTypes/SdlXliff") { Format::Sdlxliff } else { Format::Xliff }),
        Some(v) => Err(Error::new(format!("This file uses XLIFF {v}, which Twinphrase does not know."), "Ask for a version 1.2 or 2.0 file.")),
    }
}

pub fn open(bytes: &[u8]) -> Result<Decoded> {
    let mut d = decode(bytes, |h| named(h.split("?>").next().unwrap_or(""), "encoding"));
    if d.guessed {
        // Such a file breaks the XML rules. Written as UTF-8, as XML expects, it follows them.
        d.encoding = encoding_rs::UTF_8;
    }
    if d.text.trim().is_empty() {
        return Err(Error::damaged("XLIFF", "It is empty"));
    }
    Ok(d)
}

/// The state of a unit that is on its way into the file, if it differs from what is there.
pub fn changed(u: &Unit, new: Option<Done>) -> Option<Done> {
    let new = new.filter(|d| d.state != State::New)?;
    match &u.target {
        Some((old, state)) if tidy(old.clone()) == tidy(new.body.clone()) && *state == new.state => None,
        _ => Some(new),
    }
}

/// Reads inline markup. Codes that a translation shares with its source get the same number.
pub struct InlineReader<'d, 'a> {
    pub dom: &'d Dom<'a>,
    pub codes: Codes,
    /// Which source codes a key such as `g 5` names, in order.
    known: HashMap<String, Vec<u32>>,
    pub names: &'d HashMap<String, String>,
    pub keep_space: bool,
}

impl<'d, 'a> InlineReader<'d, 'a> {
    pub fn new(dom: &'d Dom<'a>, names: &'d HashMap<String, String>, keep_space: bool) -> Self {
        Self { dom, codes: Codes::new(), known: HashMap::new(), names, keep_space }
    }

    pub fn source(&mut self, id: Id) -> Seg {
        let mut out = vec![];
        self.read(id, None, &mut out);
        self.pair_halves(&mut out);
        tidy(out)
    }
    /// A translation of what `source` read.
    pub fn target(&mut self, id: Id) -> Seg {
        let mut free = self.known.clone();
        let mut out = vec![];
        self.read(id, Some(&mut free), &mut out);
        tidy(out)
    }

    fn key(&self, id: Id) -> String {
        let d = self.dom;
        let a = |n: &str| d.attr(id, n);
        match d.local(id) {
            "bpt" | "ept" | "bx" | "ex" => format!("half {} {}", d.local(id), a("rid").or_else(|| a("id")).unwrap_or_default()),
            "sc" | "sm" => format!("half {} {}", d.local(id), a("id").unwrap_or_default()),
            "ec" | "em" => format!("half {} {}", d.local(id), a("startRef").or_else(|| a("id")).unwrap_or_default()),
            n => format!("{n} {}", a("id").or_else(|| a("mid")).unwrap_or_default()),
        }
    }

    fn label(&self, id: Id) -> (String, String) {
        let d = self.dom;
        let a = |n: &str| d.attr(id, n).filter(|s| !s.trim().is_empty());
        let title = d.raw(id);
        let title = if d.text_of(id).len() > 60 || title.len() > 400 { &d.text[d.open_tag(id)] } else { title };
        let named = a("id").and_then(|i| self.names.get(&i).cloned());
        let shown = a("equiv-text").or_else(|| a("equiv")).or_else(|| a("equivStart")).or_else(|| a("disp")).or_else(|| a("dispStart"));
        let inner = matches!(d.local(id), "ph" | "bpt" | "ept" | "it").then(|| d.text_of(id)).filter(|s| !s.trim().is_empty());
        let kind = a("ctype").or_else(|| a("type")).map(|c| c.trim_start_matches("x-").to_string());
        let label = named.or(shown).or(inner).or(kind).or_else(|| a("id")).unwrap_or_else(|| d.local(id).into());
        (super::shorten(&label, 24), super::shorten(title, 300))
    }

    fn number(&mut self, id: Id, kinds: &[(Kind, R)], free: &mut Option<&mut HashMap<String, Vec<u32>>>) -> u32 {
        let key = self.key(id);
        if let Some(f) = free {
            let list = f.entry(key.clone()).or_default();
            if !list.is_empty() {
                let n = list.remove(0);
                if kinds.iter().all(|(k, _)| self.codes.raw.contains_key(&(n, *k))) {
                    return n;
                }
            }
        }
        let (label, title) = self.label(id);
        let n = self.codes.add(&label, &title);
        for (k, r) in kinds {
            self.codes.raw.insert((n, *k), self.dom.text[r.clone()].into());
        }
        if free.is_none() {
            self.known.entry(key).or_default().push(n);
        }
        n
    }

    fn read(&mut self, id: Id, mut free: Option<&mut HashMap<String, Vec<u32>>>, out: &mut Seg) {
        let d = self.dom;
        let kids: Vec<Id> = d.kids(id).collect();
        for k in kids {
            match d.what(k) {
                What::Text | What::CData => out.push(Inline::Text(self.space(d.decoded(k)))),
                What::Other => {}
                What::Element => {
                    let kind = d.attr(k, "mtype").unwrap_or_default();
                    let opaque = matches!(kind.as_str(), "protected" | "x-sdl-deleted") || d.attr(k, "translate").as_deref() == Some("no");
                    let holds_text = matches!(d.local(k), "g" | "pc" | "mrk") && !opaque && !d.is_empty_tag(k);
                    if holds_text {
                        let n = self.number(k, &[(Kind::Open, d.open_tag(k)), (Kind::Close, d.close_tag(k))], &mut free);
                        out.push(Inline::Tag(n, Kind::Open));
                        self.read(k, free.as_deref_mut(), out);
                        out.push(Inline::Tag(n, Kind::Close));
                    } else {
                        let n = self.number(k, &[(Kind::Single, d.range(k))], &mut free);
                        out.push(Inline::Tag(n, Kind::Single));
                    }
                }
            }
        }
    }

    /// A line break followed by an indent is how the file is laid out, not part of the text.
    fn space(&self, s: String) -> String {
        if self.keep_space || !s.contains('\n') {
            return s;
        }
        let mut out = String::new();
        for (i, l) in s.split('\n').enumerate() {
            if i > 0 {
                if l.starts_with("  ") || l.starts_with('\t') {
                    out.truncate(out.trim_end().len());
                    out.push(' ');
                    out.push_str(l.trim_start());
                    continue;
                }
                out.push('\n');
            }
            out.push_str(l);
        }
        out
    }

    /// `<bpt id="1">…<ept id="1">` is shown as one pair, though the file has two codes.
    fn pair_halves(&mut self, seg: &mut Seg) {
        let halves: Vec<(String, u32)> = self.known.iter().filter(|(k, v)| k.starts_with("half ") && v.len() == 1).map(|(k, v)| (k.clone(), v[0])).collect();
        for (key, open) in &halves {
            let mut p = key.split(' ').skip(1);
            let (name, id) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
            let end = match name {
                "bpt" => "ept",
                "bx" => "ex",
                "sc" => "ec",
                "sm" => "em",
                _ => continue,
            };
            let end_key = format!("half {end} {id}");
            let Some((_, close)) = halves.iter().find(|h| h.0 == end_key) else { continue };
            let at = |n: u32| seg.iter().position(|i| *i == Inline::Tag(n, Kind::Single));
            let (Some(a), Some(b)) = (at(*open), at(*close)) else { continue };
            if a > b {
                continue;
            }
            seg[a] = Inline::Tag(*open, Kind::Open);
            seg[b] = Inline::Tag(*open, Kind::Close);
            let (x, y) = (self.codes.raw.remove(&(*open, Kind::Single)), self.codes.raw.remove(&(*close, Kind::Single)));
            self.codes.raw.insert((*open, Kind::Open), x.unwrap_or_default());
            self.codes.raw.insert((*open, Kind::Close), y.unwrap_or_default());
            self.codes.tags.retain(|t| t.n != *close);
            self.pairs(key, &end_key, *open);
        }
    }
    fn pairs(&mut self, a: &str, b: &str, n: u32) {
        self.known.insert(a.into(), vec![n]);
        self.known.insert(b.into(), vec![n]);
    }

    /// Reads a translation whose halves were paired in the source.
    pub fn target_paired(&mut self, id: Id) -> Seg {
        let raw = self.codes.raw.clone();
        let paired: HashMap<String, (u32, Kind)> = self.known.iter().filter(|(k, _)| k.starts_with("half ")).filter_map(|(k, v)| {
            let n = *v.first()?;
            if !raw.contains_key(&(n, Kind::Open)) {
                return None;
            }
            let first = k.split(' ').nth(1)?;
            Some((k.clone(), (n, if matches!(first, "bpt" | "bx" | "sc" | "sm") { Kind::Open } else { Kind::Close })))
        }).collect();
        if paired.is_empty() {
            return self.target(id);
        }
        // Give the halves their own numbers while reading, then put the shared one back.
        let mut own: HashMap<u32, (u32, Kind)> = HashMap::new();
        for (i, (k, (n, kind))) in paired.iter().enumerate() {
            let m = 1_000_000 + i as u32;
            own.insert(m, (*n, *kind));
            self.codes.raw.insert((m, Kind::Single), String::new());
            self.known.insert(k.clone(), vec![m]);
        }
        let mut seg = self.target(id);
        for i in &mut seg {
            if let Inline::Tag(m, _) = i && let Some((n, k)) = own.get(m) {
                *i = Inline::Tag(*n, *k);
            }
        }
        for (k, (n, _)) in paired {
            self.known.insert(k, vec![n]);
        }
        self.codes.raw.retain(|(n, _), _| *n < 1_000_000);
        seg
    }
}

/// Whether white space counts, looking outward from an element.
pub fn keeps_space(d: &Dom, id: Id) -> bool {
    let mut at = Some(id);
    while let Some(i) = at {
        if let Some((_, r)) = d.attrs(i).find(|(n, _)| *n == "xml:space") {
            return &d.text[r] == "preserve";
        }
        at = d.parent(i);
    }
    false
}

struct Entry {
    unit: Unit,
    codes: Codes,
}
/// A `trans-unit` and the entries inside it.
struct Group {
    source: Id,
    seg_source: Option<Id>,
    target: Option<Id>,
    /// First entry, and one `mrk` id for each if the unit has sentences.
    first: usize,
    mids: Vec<(String, Id)>,
    /// `sdl:seg` elements by id.
    states: HashMap<String, Id>,
}
struct Read {
    entries: Vec<Entry>,
    groups: Vec<Group>,
}

/// Trados writes the sentence number "1 a" as "1_x0020_a" in one place and plainly in the other.
fn state_of(states: &HashMap<String, Id>, mid: &str) -> Option<Id> {
    states.get(mid).or_else(|| states.get(&mid.replace("_x0020_", " "))).copied()
}

fn confirmed(state: &str) -> State {
    match state {
        "translated" | "final" | "signed-off" | "Translated" | "ApprovedTranslation" | "ApprovedSignOff" => State::Confirmed,
        _ => State::Draft,
    }
}

/// Trados names its codes at the top of the file.
fn tag_names(d: &Dom) -> HashMap<String, String> {
    d.all()
        .filter(|t| d.name(*t) == "tag" && d.parent(*t).is_some_and(|p| d.local(p) == "tag-defs"))
        .filter_map(|t| {
            let c = d.els(t).next()?;
            let name = d.attr(c, "name").or_else(|| Some(d.text_of(c)))?;
            Some((d.attr(t, "id")?, if name == "cf" { "format".into() } else { super::shorten(&name, 20) }))
        })
        .collect()
}

fn read(d: &Dom) -> Read {
    let names = tag_names(d);
    let mut r = Read { entries: vec![], groups: vec![] };
    for tu in d.all().filter(|t| d.what(*t) == What::Element && d.local(*t) == "trans-unit") {
        let mut up = Some(tu);
        let mut off = false;
        while let Some(u) = up {
            match d.attr_range(u, "translate").map(|r| &d.text[r]) {
                Some("no") => {
                    off = true;
                    break;
                }
                Some("yes") => break,
                _ => up = d.parent(u),
            }
        }
        let Some(source) = d.child(tu, "source") else { continue };
        if off {
            continue;
        }
        let (seg_source, target) = (d.child(tu, "seg-source"), d.child(tu, "target"));
        let space = keeps_space(d, tu);
        let sentences = |id: Id| -> Vec<(String, Id)> { d.below(id).filter(|m| d.local(*m) == "mrk" && d.attr(*m, "mtype").as_deref() == Some("seg")).map(|m| (d.attr(m, "mid").unwrap_or_default(), m)).collect() };
        let mids = seg_source.map(sentences).unwrap_or_default();
        let theirs: HashMap<String, Id> = target.map(sentences).unwrap_or_default().into_iter().collect();
        let states: HashMap<String, Id> = d.child(tu, "seg-defs").map(|s| d.els(s).filter_map(|g| Some((d.attr(g, "id")?, g))).collect()).unwrap_or_default();
        let key = d.attr(tu, "resname").or_else(|| d.attr(tu, "id")).unwrap_or_default();
        let note = d.els(tu).filter(|n| d.local(*n) == "note").map(|n| d.text_of(n)).collect::<Vec<_>>().join("\n");
        let max_len = d.attr(tu, "maxwidth").filter(|_| d.attr(tu, "size-unit").as_deref() == Some("char")).and_then(|w| w.parse().ok());
        let first = r.entries.len();
        let list: Vec<(Option<String>, Id)> = if mids.is_empty() { vec![(None, source)] } else { mids.iter().map(|(m, i)| (Some(m.clone()), *i)).collect() };
        for (mid, src) in list {
            let mut reader = InlineReader::new(d, &names, space);
            let body = reader.source(src);
            let holder = match &mid {
                Some(m) => theirs.get(m).copied(),
                None => target,
            };
            let sdl = mid.as_ref().and_then(|m| state_of(&states, m));
            let mut unit = Unit { key: key.clone(), body, note: note.clone(), max_len, ..Unit::default() };
            if let Some(t) = holder.filter(|t| !d.is_empty_tag(*t)) {
                let t_seg = reader.target_paired(t);
                if !crate::inline::is_blank(&t_seg) {
                    let state = match sdl {
                        Some(s) => d.attr(s, "conf").map_or(State::Draft, |c| confirmed(&c)),
                        None if d.attr(tu, "approved").as_deref() == Some("yes") => State::Confirmed,
                        None => target.and_then(|t| d.attr(t, "state")).map_or(State::Draft, |s| confirmed(&s)),
                    };
                    unit.target = Some((t_seg, state));
                }
            }
            unit.locked = sdl.is_some_and(|s| d.attr(s, "locked").as_deref() == Some("true"));
            unit.tags = reader.codes.tags.clone();
            r.entries.push(Entry { unit, codes: reader.codes });
        }
        r.groups.push(Group { source, seg_source, target, first, mids, states });
    }
    r
}

pub fn languages(bytes: &[u8]) -> Option<(String, String)> {
    let d = open(bytes).ok()?;
    let dom = Dom::parse(&d.text).ok()?;
    let root = dom.root();
    if let Some(s) = dom.attr(root, "srcLang") {
        return Some((s, dom.attr(root, "trgLang").unwrap_or_default()));
    }
    let f = dom.child(root, "file")?;
    Some((dom.attr(f, "source-language")?, dom.attr(f, "target-language").unwrap_or_default()))
}

pub fn extract(bytes: &[u8], _: &Options) -> Result<Extract> {
    let d = open(bytes)?;
    let dom = Dom::parse(&d.text)?;
    let r = read(&dom);
    let mut e = Extract { units: r.entries.into_iter().map(|e| e.unit).collect(), ..Extract::default() };
    hide_empty(&mut e.units);
    Ok(e)
}

/// Entries without a single letter or digit are nothing to translate.
pub fn hide_empty(units: &mut [Unit]) {
    for u in units {
        if !has_letters(&u.body) {
            u.locked = true;
        }
    }
}

pub fn merge(bytes: &[u8], o: &Options, get: &Get) -> Result<Merged> {
    let dec = open(bytes)?;
    let d = Dom::parse(&dec.text)?;
    let r = read(&d);
    let mut fixes = 0;
    let mut edits: Vec<(R, String)> = vec![];
    for g in &r.groups {
        let n = g.mids.len().max(1);
        let new: Vec<Option<Done>> = (0..n).map(|i| if r.entries[g.first + i].unit.locked { None } else { changed(&r.entries[g.first + i].unit, get(g.first + i)) }).collect();
        if new.iter().all(Option::is_none) {
            continue;
        }
        let mut words = |i: usize| new[i].as_ref().map(|t| {
            let e = &r.entries[g.first + i];
            let mut source = e.unit.body.clone();
            // Codes only the old translation had may stay if the new one still has them.
            source.extend(crate::inline::tags(&t.body).into_iter().filter(|(n, k)| e.codes.raw.contains_key(&(*n, *k)) && !crate::inline::tags(&e.unit.body).contains(&(*n, *k))).map(|(n, k)| Inline::Tag(n, k)));
            let (seg, f) = crate::inline::fit(&t.body, &source, &|_| false);
            fixes += f;
            e.codes.write(&seg, escape)
        });
        let ready = (0..n).all(|i| !has_letters(&r.entries[g.first + i].unit.body) || new[i].as_ref().map_or_else(|| r.entries[g.first + i].unit.target.as_ref().is_some_and(|t| t.1 == State::Confirmed), |t| t.state == State::Confirmed));
        let state = if ready { "translated" } else { "needs-review-translation" };
        if g.mids.is_empty() {
            let Some(text) = words(0) else { continue };
            write_target(&d, g, &text, Some(state), &mut edits);
            continue;
        }
        let theirs: HashMap<String, Id> = g.target.map(|t| d.below(t).filter(|m| d.attr(*m, "mtype").as_deref() == Some("seg")).map(|m| (d.attr(m, "mid").unwrap_or_default(), m)).collect()).unwrap_or_default();
        let set = |id: Id, text: String| -> (R, String) {
            if d.is_empty_tag(id) {
                let r = d.range(id);
                (r.clone(), format!("{}>{text}</{}>", d.text[r].trim_end_matches("/>").trim_end(), d.name(id)))
            } else {
                (d.inner(id), text)
            }
        };
        if g.mids.iter().all(|(m, _)| theirs.contains_key(m)) {
            for (i, (m, _)) in g.mids.iter().enumerate() {
                if let (Some(t), Some(id)) = (words(i), theirs.get(m)) {
                    edits.push(set(*id, t));
                }
            }
            if g.states.is_empty() && let Some(t) = g.target {
                let r = d.open_tag(t);
                let raw = &d.text[r.clone()];
                let tag = super::office::set_attr(&format!("{}/>", &raw[..raw.len() - 1]), "state", state);
                edits.push((r, format!("{}>", &tag[..tag.len() - 2])));
            }
        } else if let Some(seg) = g.seg_source {
            // The translation is laid out like the source, sentence by sentence.
            let mut inner: Vec<(R, String)> = vec![];
            for (i, (m, id)) in g.mids.iter().enumerate() {
                let old = theirs.get(m).map(|t| d.text[d.inner(*t)].to_string()).unwrap_or_default();
                inner.push(set(*id, words(i).unwrap_or(old)));
            }
            let s = Splice { text: d.text, parts: inner.iter().map(|e| e.0.clone()).collect() };
            let all = s.run(&|i, _| Some(inner[i].1.clone()));
            // `run` writes the whole file; only the stretch inside `seg-source` is wanted.
            let r = d.inner(seg);
            let grown = all.len() - (d.text.len() - r.end) - r.start;
            write_target(&d, g, &all[r.start..r.start + grown], g.states.is_empty().then_some(state), &mut edits);
        }
        for (i, (m, _)) in g.mids.iter().enumerate() {
            let (Some(t), Some(id)) = (&new[i], state_of(&g.states, m)) else { continue };
            let r = d.open_tag(id);
            let raw = &d.text[r.clone()];
            let closed = raw.ends_with("/>");
            let mut tag = if closed { raw.to_string() } else { format!("{}/>", &raw[..raw.len() - 1]) };
            tag = super::office::set_attr(&tag, "conf", if t.state == State::Confirmed { "Translated" } else { "Draft" });
            tag = super::office::set_attr(&tag, "origin", "interactive");
            tag = drop_attrs(&tag, &["percent", "origin-system", "struct-match", "text-match"]);
            edits.push((r, if closed { tag } else { format!("{}>", &tag[..tag.len() - 2]) }));
        }
    }
    if !edits.is_empty() {
        for f in d.all().filter(|f| d.local(*f) == "file" && d.parent(*f) == Some(d.root())) {
            if d.attr(f, "target-language").is_none_or(|l| l.trim().is_empty()) {
                let r = d.open_tag(f);
                let raw = &d.text[r.clone()];
                let tag = super::office::set_attr(&format!("{}/>", &raw[..raw.len() - 1]), "target-language", &o.tgt);
                edits.push((r, format!("{}>", &tag[..tag.len() - 2])));
            }
        }
    }
    finish(&dec, bytes, edits, fixes)
}

pub fn drop_attrs(tag: &str, names: &[&str]) -> String {
    let Ok(d) = Dom::parse(tag) else { return tag.into() };
    let mut out = tag.to_string();
    let mut cut: Vec<R> = d.attrs(d.root()).filter(|(n, _)| names.contains(&local(n))).map(|(n, r)| {
        let start = tag[..r.start].rfind(n).unwrap_or(r.start);
        let space = tag[..start].trim_end().len();
        space..r.end + 1
    }).collect();
    cut.sort_by_key(|r| std::cmp::Reverse(r.start));
    for r in cut {
        out.replace_range(r, "");
    }
    out
}

fn write_target(d: &Dom, g: &Group, text: &str, state: Option<&str>, edits: &mut Vec<(R, String)>) {
    match g.target {
        Some(t) => {
            let r = d.range(t);
            let raw = &d.text[d.open_tag(t)];
            let mut tag = if raw.ends_with("/>") { raw.to_string() } else { format!("{}/>", &raw[..raw.len() - 1]) };
            if let Some(s) = state {
                tag = super::office::set_attr(&tag, "state", s);
                tag = drop_attrs(&tag, &["state-qualifier"]);
            }
            edits.push((r, format!("{}>{text}</{}>", tag.trim_end_matches("/>").trim_end(), d.name(t))));
        }
        None => {
            let after = g.seg_source.unwrap_or(g.source);
            let name = d.name(g.source);
            let tag = name.replace("source", "target");
            let state = state.map(|s| format!(" state=\"{s}\"")).unwrap_or_default();
            let end = d.range(after).end;
            edits.push((end..end, format!("{}<{tag}{state}>{text}</{tag}>", indent_before(d.text, d.range(g.source).start))));
        }
    }
}

/// The line break and indent in front of an element, to give its new neighbour the same.
pub fn indent_before(text: &str, at: usize) -> &str {
    &text[text[..at].trim_end().len()..at]
}

pub fn finish(dec: &Decoded, original: &[u8], mut edits: Vec<(R, String)>, fixes: usize) -> Result<Merged> {
    if edits.is_empty() {
        return Ok(Merged { bytes: original.to_vec(), warnings: vec![] });
    }
    edits.sort_by_key(|(r, _)| (r.start, usize::MAX - r.end));
    let s = Splice { text: &dec.text, parts: edits.iter().map(|e| e.0.clone()).collect() };
    let out = s.run(&|i, _| Some(edits[i].1.clone()));
    // Never hand over a file that would not open again.
    Dom::parse(&out)?;
    Ok(Merged { bytes: dec.encode(&out, Some(numeric_reference)).0, warnings: fixes_warning(fixes).into_iter().collect() })
}
