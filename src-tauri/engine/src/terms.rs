// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Term bases: finding terms in running text, whatever their endings, and exchanging them.
use crate::error::{Error, Result};
use crate::segment::primary;
use crate::words::{Stems, fold, split};
use crate::xml::{Dom, Id, escape, escape_attr};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    #[default]
    Preferred,
    Allowed,
    Forbidden,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Term {
    pub lang: String,
    pub text: String,
    pub status: Status,
    pub pos: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Concept {
    pub id: i64,
    pub terms: Vec<Term>,
    pub definition: String,
    pub domain: String,
    pub note: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Found {
    /// What was given to `add`.
    pub term: usize,
    /// UTF-16 positions in the text.
    pub from: usize,
    pub to: usize,
}

/// A term by its number, its stems, and the exact spelling if that matters.
type Entry = (usize, Vec<String>, Option<String>);

/// Looks up many terms at once.
pub struct Finder {
    stems: Stems,
    by_first: HashMap<String, Vec<Entry>>,
}
impl Finder {
    pub fn new(lang: &str) -> Self {
        Self { stems: Stems::new(lang), by_first: HashMap::new() }
    }
    pub fn add(&mut self, term: usize, text: &str) {
        let words: Vec<String> = split(text).iter().map(|w| self.stems.stem(w.text)).collect();
        // Abbreviations such as "IT" must not match "it".
        let letters = text.chars().filter(|c| c.is_alphabetic()).count();
        let exact = (letters > 0 && letters < 5 && text.chars().all(|c| !c.is_lowercase()) && text.chars().any(char::is_uppercase)).then(|| text.trim().to_string());
        if let Some(f) = words.first() {
            self.by_first.entry(f.clone()).or_default().push((term, words, exact));
        }
    }
    pub fn find(&self, text: &str) -> Vec<Found> {
        let words = split(text);
        let stems: Vec<String> = words.iter().map(|w| self.stems.stem(w.text)).collect();
        let mut out: Vec<Found> = vec![];
        // UTF-16 positions grow with the text, so they are counted along the way.
        let mut units = vec![];
        let (mut at, mut n) = (0, 0);
        for w in &words {
            n += text[at..w.at].encode_utf16().count();
            let len = w.text.encode_utf16().count();
            units.push((n, n + len));
            n += len;
            at = w.at + w.text.len();
        }
        for i in 0..words.len() {
            for (term, want, exact) in self.by_first.get(&stems[i]).into_iter().flatten() {
                let end = i + want.len();
                if end > words.len() || stems[i..end] != want[..] {
                    continue;
                }
                let (a, b) = (words[i].at, words[end - 1].at + words[end - 1].text.len());
                if exact.as_ref().is_none_or(|e| *e == text[a..b]) {
                    out.push(Found { term: *term, from: units[i].0, to: units[end - 1].1 });
                }
            }
        }
        // "hard disk drive" hides "disk".
        let all = out.clone();
        out.retain(|f| !all.iter().any(|g| g.from <= f.from && g.to >= f.to && g.to - g.from > f.to - f.from));
        out.sort_by_key(|f| (f.from, f.to));
        out
    }
}

fn status_of(s: &str) -> Status {
    let s = s.to_lowercase();
    if ["deprecated", "superseded", "forbidden", "not recommended", "obsolete", "do not use", "blacklist"].iter().any(|w| s.contains(w)) {
        Status::Forbidden
    } else if ["admitted", "allowed", "alternative", "legal"].iter().any(|w| s.contains(w)) {
        Status::Allowed
    } else {
        Status::Preferred
    }
}

pub fn read_tbx(bytes: &[u8]) -> Result<Vec<Concept>> {
    let text = crate::encoding::decode(bytes, |h| crate::encoding::named(h.split("?>").next().unwrap_or(""), "encoding")).text;
    let d = Dom::parse(&text)?;
    if !matches!(d.local(d.root()), "tbx" | "martif" | "TBX") {
        return Err(Error::damaged("TBX", format!("It starts with <{}>", d.name(d.root()))));
    }
    let mut out = vec![];
    for e in d.all().filter(|e| matches!(d.local(*e), "conceptEntry" | "termEntry")) {
        let mut c = Concept::default();
        // Two ways of writing the same thing: <descrip type="definition"> and <basic:definition>.
        let kind = |k: Id| d.attr(k, "type").unwrap_or_else(|| d.local(k).into());
        let describe = |c: &mut Concept, k: Id| match kind(k).as_str() {
            "definition" if c.definition.is_empty() => c.definition = d.text_of(k).trim().into(),
            "subjectField" if c.domain.is_empty() => c.domain = d.text_of(k).trim().into(),
            "note" if c.note.is_empty() => c.note = d.text_of(k).trim().into(),
            _ => {}
        };
        for k in d.below(e) {
            match d.local(k) {
                "descrip" | "note" | "definition" | "subjectField" => describe(&mut c, k),
                "langSec" | "langSet" => {
                    let lang = d.attr(k, "lang").unwrap_or_default();
                    for t in d.below(k).filter(|t| d.local(*t) == "term") {
                        let words = d.text_of(t).trim().to_string();
                        let mut term = Term { lang: lang.clone(), text: words, ..Term::default() };
                        if let Some(p) = d.parent(t) {
                            let holder = if d.local(p) == "termGrp" { d.parent(p).unwrap_or(p) } else { p };
                            for n in d.below(holder) {
                                match kind(n).as_str() {
                                    "administrativeStatus" | "normativeAuthorization" => term.status = status_of(&d.text_of(n)),
                                    "partOfSpeech" => term.pos = d.text_of(n).trim().into(),
                                    _ => {}
                                }
                            }
                        }
                        if !term.text.is_empty() {
                            c.terms.push(term);
                        }
                    }
                }
                _ => {}
            }
        }
        if !c.terms.is_empty() {
            out.push(c);
        }
    }
    Ok(out)
}

pub fn write_tbx(list: &[Concept]) -> String {
    let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<tbx type=\"TBX-Basic\" style=\"dca\" xml:lang=\"en\" xmlns=\"urn:iso:std:iso:30042:ed-2\">\n<tbxHeader><fileDesc><sourceDesc><p>Exported from Twinphrase</p></sourceDesc></fileDesc></tbxHeader>\n<text><body>\n");
    for (i, c) in list.iter().enumerate() {
        o.push_str(&format!("<conceptEntry id=\"c{}\">", i + 1));
        if !c.domain.is_empty() {
            o.push_str(&format!("<descrip type=\"subjectField\">{}</descrip>", escape(&c.domain)));
        }
        if !c.definition.is_empty() {
            o.push_str(&format!("<descrip type=\"definition\">{}</descrip>", escape(&c.definition)));
        }
        if !c.note.is_empty() {
            o.push_str(&format!("<note>{}</note>", escape(&c.note)));
        }
        let mut langs: Vec<&str> = vec![];
        for t in &c.terms {
            if !langs.contains(&t.lang.as_str()) {
                langs.push(&t.lang);
            }
        }
        for l in langs {
            o.push_str(&format!("<langSec xml:lang=\"{}\">", escape_attr(l)));
            for t in c.terms.iter().filter(|t| t.lang == l) {
                let status = match t.status {
                    Status::Preferred => "preferredTerm-admn-sts",
                    Status::Allowed => "admittedTerm-admn-sts",
                    Status::Forbidden => "deprecatedTerm-admn-sts",
                };
                let pos = if t.pos.is_empty() { String::new() } else { format!("<termNote type=\"partOfSpeech\">{}</termNote>", escape(&t.pos)) };
                o.push_str(&format!("<termSec><term>{}</term>{pos}<termNote type=\"administrativeStatus\">{status}</termNote></termSec>", escape(&t.text)));
            }
            o.push_str("</langSec>");
        }
        o.push_str("</conceptEntry>\n");
    }
    o + "</body></text>\n</tbx>\n"
}

/// Rows and cells, with the separator the file seems to use.
pub fn rows(text: &str) -> Vec<Vec<String>> {
    let first = text.lines().next().unwrap_or("");
    let sep = ['\t', ';', ','].into_iter().max_by_key(|s| first.matches(*s).count()).unwrap_or(',');
    let mut out = vec![];
    let (mut row, mut cell, mut quoted) = (vec![], String::new(), false);
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                cell.push('"');
                it.next();
            }
            '"' if quoted => quoted = false,
            '"' if cell.is_empty() => quoted = true,
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted && it.peek() == Some(&'\n') => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                out.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        out.push(row);
    }
    out.retain(|r| r.iter().any(|c| !c.trim().is_empty()));
    out
}

/// Two columns are enough. Headings, if there are any, may name more. A cell may hold
/// several terms separated by `|`.
pub fn read_csv(bytes: &[u8], src: &str, tgt: &str) -> Result<Vec<Concept>> {
    let text = crate::encoding::decode(bytes, |_| None).text;
    let rows = rows(&text);
    let Some(head) = rows.first() else {
        return Err(Error::new("This file has no rows.", "Use one row for each term, with the source term first and the translation second."));
    };
    let names: Vec<String> = head.iter().map(|h| fold(h.trim())).collect();
    let find = |list: &[&str]| names.iter().position(|n| list.contains(&n.as_str()));
    let lang = |l: &str| names.iter().position(|n| *n == l.to_lowercase() || *n == primary(l));
    let a = find(&["source", "source term", "term", "src"]).or_else(|| lang(src));
    let b = find(&["target", "target term", "translation", "tgt"]).or_else(|| lang(tgt));
    let titled = a.is_some() && b.is_some();
    let (a, b) = if titled { (a.unwrap_or(0), b.unwrap_or(1)) } else { (0, 1) };
    let get = |list: &[&str]| if titled { find(list) } else { None };
    let (status, pos, definition, domain, note, bad) = (get(&["status"]), get(&["pos", "part of speech"]), get(&["definition"]), get(&["domain", "subject"]), get(&["note", "notes", "comment"]), get(&["forbidden", "forbidden translation"]));
    let mut out = vec![];
    for r in rows.iter().skip(usize::from(titled)) {
        let cell = |i: Option<usize>| i.and_then(|i| r.get(i)).map(|s| s.trim().to_string()).unwrap_or_default();
        let st = status_of(&cell(status));
        let mut terms = vec![];
        for (i, l, s) in [(Some(a), src, Status::Preferred), (Some(b), tgt, st), (bad, tgt, Status::Forbidden)] {
            let mut first = true;
            for t in cell(i).split('|').map(str::trim).filter(|t| !t.is_empty()) {
                let s = if first || s == Status::Forbidden { s } else { Status::Allowed };
                terms.push(Term { lang: l.into(), text: t.into(), status: s, pos: cell(pos) });
                first = false;
            }
        }
        if terms.iter().any(|t| t.lang == src) && terms.len() > 1 {
            out.push(Concept { id: 0, terms, definition: cell(definition), domain: cell(domain), note: cell(note) });
        }
    }
    if out.is_empty() {
        return Err(Error::new("No terms were found in this file.", "Use one row for each term, with the source term first and the translation second."));
    }
    Ok(out)
}

pub fn csv_line(cells: &[&str]) -> String {
    cells.iter().map(|c| {
        // A cell that starts like a formula must not run when a spreadsheet opens it.
        let c = if c.starts_with(['=', '+', '-', '@']) && c.len() > 1 && c.parse::<f64>().is_err() { format!("'{c}") } else { (*c).to_string() };
        if c.contains(['"', ',', '\n', '\r', ';']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c }
    }).collect::<Vec<_>>().join(",") + "\r\n"
}

pub fn write_csv(list: &[Concept], src: &str, tgt: &str) -> String {
    let mut o = String::from("\u{FEFF}") + &csv_line(&["source", "target", "forbidden", "pos", "definition", "domain", "note"]);
    for c in list {
        let all = |l: &str, bad: bool| c.terms.iter().filter(|t| t.lang == l && (t.status == Status::Forbidden) == bad).map(|t| t.text.as_str()).collect::<Vec<_>>().join("|");
        let pos = c.terms.iter().find(|t| !t.pos.is_empty()).map(|t| t.pos.as_str()).unwrap_or("");
        o.push_str(&csv_line(&[&all(src, false), &all(tgt, false), &all(tgt, true), pos, &c.definition, &c.domain, &c.note]));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Vec<Concept> {
        let t = |l: &str, s: &str, st| Term { lang: l.into(), text: s.into(), status: st, pos: "noun".into() };
        vec![Concept { id: 0, terms: vec![t("en", "hard disk, \"HDD\"", Status::Preferred), t("de", "Festplatte", Status::Preferred), t("de", "Harddisk", Status::Forbidden)], definition: "Keeps data & more".into(), domain: "IT".into(), note: String::new() }]
    }
    #[test]
    fn exchange_files_read_back() {
        assert_eq!(read_tbx(write_tbx(&sample()).as_bytes()).unwrap(), sample());
        assert_eq!(read_csv(write_csv(&sample(), "en", "de").as_bytes(), "en", "de").unwrap(), sample());
        let old = br#"<martif type="TBX"><text><body><termEntry id="1"><descripGrp><descrip type="definition">D</descrip></descripGrp><langSet xml:lang="en"><ntig><termGrp><term>cat</term><termNote type="partOfSpeech">noun</termNote></termGrp></ntig></langSet><langSet xml:lang="fr"><tig><term>chat</term><termNote type="administrativeStatus">deprecatedTerm-admn-sts</termNote></tig></langSet></termEntry></body></text></martif>"#;
        let c = read_tbx(old).unwrap();
        assert_eq!((c[0].terms[0].pos.as_str(), c[0].terms[1].status, c[0].definition.as_str()), ("noun", Status::Forbidden, "D"));
        assert_eq!(read_csv("Haus;house\nBaum;tree".as_bytes(), "de", "en").unwrap().len(), 2);
        assert!(read_csv(b"", "de", "en").is_err() && read_tbx(b"<a/>").is_err());
    }
    #[test]
    fn finds_terms_with_endings() {
        let mut f = Finder::new("en-US");
        for (i, t) in ["hard disk", "disk", "IT", "contract"].iter().enumerate() {
            f.add(i, t);
        }
        let hit = f.find("😀 It has two hard disks, one IT disk and Contracts.");
        assert_eq!(hit.iter().map(|h| h.term).collect::<Vec<_>>(), [0, 2, 1, 3]);
        assert_eq!((hit[0].from, hit[0].to), (14, 24));
        let mut f = Finder::new("ja");
        f.add(0, "契約書");
        assert_eq!(f.find("この契約書は").first().map(|h| (h.from, h.to)), Some((2, 5)));
    }
    #[test]
    fn formulas_do_not_run() {
        assert_eq!(csv_line(&["=1+1", "-5", "a"]), "'=1+1,-5,a\r\n");
    }
}
