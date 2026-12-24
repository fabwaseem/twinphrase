// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Quality checks on one segment. Consistency needs the whole project and is checked there.
use crate::inline::{Inline, Kind, byte_to_utf16, is_blank, plain, tags};
use crate::segment::primary;
use crate::words::{fold, split};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Check {
    Missing,
    Tags,
    Numbers,
    Punctuation,
    Spacing,
    Terms,
    Forbidden,
    Consistency,
    Length,
    Copied,
    Repeated,
    Codes,
}
impl Check {
    pub const ALL: [Self; 12] = [Self::Missing, Self::Tags, Self::Numbers, Self::Codes, Self::Terms, Self::Forbidden, Self::Consistency, Self::Punctuation, Self::Spacing, Self::Repeated, Self::Copied, Self::Length];
    /// Things that make a translation wrong, not just untidy.
    pub fn serious(self) -> bool {
        matches!(self, Self::Missing | Self::Tags | Self::Numbers | Self::Forbidden | Self::Codes)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub check: Check,
    pub message: String,
    /// Where in the translation, in UTF-16 units.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<(usize, usize)>,
}

pub struct Item<'a> {
    pub source: &'a [Inline],
    pub target: &'a [Inline],
    pub src: &'a str,
    pub tgt: &'a str,
    pub max_len: Option<u32>,
    /// Longest translation, in percent of the source.
    pub longest: u32,
}

#[allow(clippy::unwrap_used)]
static NUMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d{1,3}(?:[ \u{A0}\u{202F}\u{2009}.,'’٬]\d{3})+(?:[.,٫]\d+)?\b|\d+(?:[.,٫]\d+)*").unwrap());
#[allow(clippy::unwrap_used)]
static ADDRESS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\b(?:https?://|www\.)[^\s<>()]+[^\s<>().,;:!?]|[\w.+-]+@[\w-]+\.[\w.-]*\w").unwrap());
#[allow(clippy::unwrap_used)]
static VARIABLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{[^{}]+\}\}|\$\{[^{}]+\}|\{[A-Za-z0-9_.]+\}|%\d*\$?[sdif@]\b|%\([a-z_]+\)[sd]").unwrap());

/// `1,234.50`, `1.234,50` and `1 234,50` are the same number; `3.5` and `35` are not.
fn number(s: &str) -> String {
    let s: String = s.chars().map(|c| c.to_digit(10).and_then(|d| char::from_digit(d, 10)).or_else(|| unicode_digit(c)).unwrap_or(c)).collect();
    let parts: Vec<&str> = s.split(|c: char| !c.is_ascii_digit()).collect();
    match parts.split_last() {
        Some((last, rest)) if !rest.is_empty() && last.len() != 3 => format!("{}.{last}", rest.concat()),
        _ => parts.concat(),
    }
}
fn unicode_digit(c: char) -> Option<char> {
    let c = c as u32;
    [0x660, 0x6F0, 0x966, 0x9E6, 0xE50, 0xFF10].iter().find(|z| (**z..**z + 10).contains(&c)).and_then(|z| char::from_digit(c - z, 10))
}
fn numbers(s: &str) -> Vec<(String, usize, usize, String)> {
    NUMBER.find_iter(s).map(|m| (number(m.as_str()), m.start(), m.end(), m.as_str().to_string())).collect()
}

/// The value of each number with its UTF-16 position.
pub fn numbers_at(s: &str) -> Vec<(String, usize, usize)> {
    numbers(s).into_iter().map(|(v, a, b, _)| (v, byte_to_utf16(s, a), byte_to_utf16(s, b))).collect()
}

fn ending(s: &str, lang: &str) -> Option<char> {
    let c = s.trim_end().trim_end_matches(['"', '\'', '”', '’', '»', '«', '“', '」', '』', ')', '）', ' ', '\u{A0}']).chars().last()?;
    Some(match c {
        '.' | '。' | '।' | '۔' | '｡' | '։' => '.',
        '?' | '？' | '؟' => '?',
        ';' if primary(lang) == "el" => '?',
        '!' | '！' => '!',
        ':' | '：' => ':',
        ';' | '；' | '؛' => ';',
        '…' => '…',
        ',' | '，' | '、' | '،' => ',',
        _ => return None,
    })
}

pub fn check(i: &Item) -> Vec<Issue> {
    let mut out: Vec<Issue> = vec![];
    let (a, b) = (plain(i.source), plain(i.target));
    let mut add = |check, message: String, at: Option<(usize, usize)>| {
        // Positions are found in bytes.
        let at = at.map(|(x, y)| (b[..x].encode_utf16().count(), b[..y].encode_utf16().count()));
        out.push(Issue { check, message, at });
    };
    if is_blank(i.target) && tags(i.target).is_empty() {
        add(Check::Missing, "There is no translation.".into(), None);
        return out;
    }

    // Tags
    let (s, t) = (tags(i.source), tags(i.target));
    let count = |v: &[(u32, Kind)]| v.iter().fold(HashMap::new(), |mut m, x| { *m.entry(*x).or_insert(0) += 1; m });
    let (cs, ct) = (count(&s), count(&t));
    let list = |v: Vec<u32>| { let mut v = v; v.sort_unstable(); v.dedup(); v.iter().map(u32::to_string).collect::<Vec<_>>().join(", ") };
    let gone: Vec<u32> = cs.keys().filter(|k| !ct.contains_key(k)).map(|k| k.0).collect();
    let extra: Vec<u32> = ct.iter().filter(|(k, n)| cs.get(k).is_none_or(|m| *n > m)).map(|(k, _)| k.0).collect();
    if !gone.is_empty() {
        add(Check::Tags, format!("Tag {} is missing.", list(gone)), None);
    }
    if !extra.is_empty() {
        add(Check::Tags, format!("Tag {} does not belong here.", list(extra)), None);
    }
    let mut stack = vec![];
    let nested = |v: &[(u32, Kind)], stack: &mut Vec<u32>| {
        stack.clear();
        v.iter().all(|(n, k)| match k {
            Kind::Open => { stack.push(*n); true }
            Kind::Close => !stack.contains(n) && !v.contains(&(*n, Kind::Open)) || stack.pop() == Some(*n),
            Kind::Single => true,
        })
    };
    if nested(&s, &mut stack) && !nested(&t, &mut stack) {
        add(Check::Tags, "Tags cross each other or close before they open.".into(), None);
    }

    // Numbers
    let digits = |s: &str| numbers(&ADDRESS.replace_all(&VARIABLE.replace_all(s, " "), " "));
    let (na, mut nb) = (digits(&a), numbers(&b));
    let in_address = |x: usize, y: usize| ADDRESS.find_iter(&b).chain(VARIABLE.find_iter(&b)).any(|m| m.start() <= x && m.end() >= y);
    nb.retain(|n| !in_address(n.1, n.2));
    let mut gone = vec![];
    for n in &na {
        match nb.iter().position(|m| m.0 == n.0) {
            Some(p) => {
                nb.remove(p);
            }
            None => gone.push(n.3.clone()),
        }
    }
    if !gone.is_empty() {
        add(Check::Numbers, format!("{} from the source is missing or different.", gone.join(", ")), None);
    }
    for n in nb {
        add(Check::Numbers, format!("{} is not in the source.", n.3), Some((n.1, n.2)));
    }

    // Addresses and variables
    let codes = |s: &str| ADDRESS.find_iter(s).chain(VARIABLE.find_iter(s)).map(|m| m.as_str().to_string()).collect::<Vec<_>>();
    let mut left = codes(&b);
    for c in codes(&a) {
        match left.iter().position(|x| *x == c) {
            Some(p) => {
                left.remove(p);
            }
            None => add(Check::Codes, format!("{} is missing or changed.", crate::formats::shorten(&c, 60)), None),
        }
    }

    // Punctuation
    if !matches!(primary(i.tgt), "th" | "lo" | "km" | "my") && !matches!(primary(i.src), "th" | "lo" | "km" | "my") {
        let (x, y) = (ending(&a, i.src), ending(&b, i.tgt));
        if x != y {
            let name = |c: Option<char>| c.map_or("no punctuation".to_string(), |c| format!("“{c}”"));
            add(Check::Punctuation, format!("The source ends with {}, the translation with {}.", name(x), name(y)), None);
        }
    }
    for (o, c) in [('(', ')'), ('[', ']'), ('{', '}'), ('（', '）'), ('「', '」'), ('“', '”'), ('«', '»')] {
        let n = |s: &str, c: char| s.matches(c).count();
        let even = |s: &str| n(s, o) == n(s, c);
        if even(&a) && !even(&b) && !(o == '“' && primary(i.tgt) == "de") && !(o == '«' && primary(i.tgt) == "de") {
            add(Check::Punctuation, format!("{o} and {c} do not pair up."), None);
        }
    }

    // Spacing
    if let Some(p) = b.find("  ").filter(|_| !a.contains("  ")) {
        add(Check::Spacing, "There are two spaces in a row.".into(), Some((p, p + 2)));
    }
    if b.starts_with(char::is_whitespace) != a.starts_with(char::is_whitespace) || b.ends_with(char::is_whitespace) != a.ends_with(char::is_whitespace) {
        add(Check::Spacing, "The space at the start or end differs from the source.".into(), None);
    }
    if primary(i.tgt) != "fr" {
        for w in [" ,", " .", " ;", " !", " ?"] {
            if let Some(p) = b.match_indices(w).map(|m| m.0).find(|p| b[p + 2..].chars().next().is_none_or(char::is_whitespace)).filter(|_| !a.contains(w)) {
                add(Check::Spacing, format!("There is a space before “{}”.", w.trim()), Some((p, p + 2)));
            }
        }
    }

    // Repeated words
    let words = split(&b);
    let source_words = split(&a);
    // "bevor Sie sie reinigen" is right in German, so capitals count, except in the first word.
    let twice = |i: usize, p: &[crate::words::Word]| {
        let long = p[0].letters && p[0].text.chars().count() > 1 && !p[0].text.chars().any(|c| c.is_ascii_digit());
        long && (p[0].text == p[1].text || (i == 0 && fold(p[0].text) == fold(p[1].text)))
    };
    let doubled = |w: &[crate::words::Word]| w.windows(2).enumerate().filter(|(i, p)| twice(*i, p)).count();
    if doubled(&words) > doubled(&source_words) && let Some((_, p)) = words.windows(2).enumerate().find(|(i, p)| twice(*i, p)) {
        add(Check::Repeated, format!("“{}” stands twice in a row.", p[0].text), Some((p[0].at, p[1].at + p[1].text.len())));
    }

    // The source left as it was
    let letters = |s: &[crate::words::Word]| s.iter().filter(|w| w.text.chars().any(char::is_alphabetic)).count();
    if a.trim() == b.trim() && letters(&source_words) > 2 && primary(i.src) != primary(i.tgt) {
        add(Check::Copied, "The translation is the same as the source.".into(), None);
    }

    // Length
    let len = |s: &str| s.chars().filter(|c| *c != '\n').count();
    let (la, lb) = (len(&a), len(&b));
    if let Some(m) = i.max_len.filter(|m| lb > *m as usize) {
        add(Check::Length, format!("{lb} characters, and {m} are allowed."), None);
    } else if la > 20 && lb * 100 > la * i.longest as usize {
        add(Check::Length, format!("{} % of the length of the source.", lb * 100 / la), None);
    }
    out
}

/// Same source with other translations, or one translation for different sources.
/// Takes (id, source, translation) and gives the ids with what is wrong.
pub fn consistency(all: &[(i64, String, String)]) -> Vec<(i64, String)> {
    let mut by_source: HashMap<String, Vec<usize>> = HashMap::new();
    let mut by_target: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, (_, s, t)) in all.iter().enumerate() {
        by_source.entry(fold(s.trim())).or_default().push(i);
        by_target.entry(fold(t.trim())).or_default().push(i);
    }
    let mut out = vec![];
    for list in by_source.values() {
        let kinds: HashSet<&str> = list.iter().map(|i| all[*i].2.trim()).collect();
        if kinds.len() > 1 {
            for i in list {
                let other = list.iter().map(|j| all[*j].2.trim()).find(|t| *t != all[*i].2.trim()).unwrap_or("");
                out.push((all[*i].0, format!("The same source is also translated as “{}”.", crate::formats::shorten(other, 70))));
            }
        }
    }
    for list in by_target.values() {
        let kinds: HashSet<String> = list.iter().map(|i| fold(all[*i].1.trim())).collect();
        if kinds.len() > 1 && split(&all[list[0]].2).len() > 2 {
            for i in list {
                let other = list.iter().map(|j| all[*j].1.trim()).find(|t| fold(t) != fold(all[*i].1.trim())).unwrap_or("");
                out.push((all[*i].0, format!("The same translation is used for “{}”.", crate::formats::shorten(other, 70))));
            }
        }
    }
    out.sort();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inline::text;
    fn run(a: &str, b: &str) -> Vec<Check> {
        let (s, t) = (text(a), text(b));
        let mut v: Vec<Check> = check(&Item { source: &s, target: &t, src: "en", tgt: "de", max_len: None, longest: 200 }).into_iter().map(|i| i.check).collect();
        v.dedup();
        v
    }
    #[test]
    fn good_translations_pass() {
        for (a, b) in [
            ("It costs $1,234.50 (net).", "Es kostet 1.234,50 $ (netto)."),
            ("See https://a.com/x1 or mail me@b.org.", "Siehe https://a.com/x1 oder me@b.org."),
            ("Hello {name}, 3 files", "Hallo {name}, 3 Dateien"),
            ("Why? 5 000 people.", "Warum? 5000 Personen."),
        ] {
            assert_eq!(run(a, b), [], "{b}");
        }
    }
    #[test]
    fn mistakes_are_found() {
        for (a, b, c) in [
            ("Pay 35 euros.", "3,5 Euro zahlen.", Check::Numbers),
            ("One day.", "Ein  Tag.", Check::Spacing),
            ("One day.", "Ein Tag", Check::Punctuation),
            ("One (big) day.", "Ein (großer Tag.", Check::Punctuation),
            ("In the house.", "Im im Haus.", Check::Repeated),
            ("Leave this open please.", "Leave this open please.", Check::Copied),
            ("Hello {name}", "Hallo {nome}", Check::Codes),
            ("A short sentence here.", "Ein Satz, der sehr viel länger ist, als er sein sollte, nur weil es geht.", Check::Length),
            ("Hi.", " ", Check::Missing),
        ] {
            assert!(run(a, b).contains(&c), "{b}: {:?}", run(a, b));
        }
    }
    #[test]
    fn tags_are_checked() {
        use Inline::Tag;
        let s = vec![Tag(1, Kind::Open), Inline::Text("a".into()), Tag(1, Kind::Close), Tag(2, Kind::Single)];
        let go = |t: Vec<Inline>| check(&Item { source: &s, target: &t, src: "en", tgt: "de", max_len: None, longest: 200 }).len();
        assert_eq!(go(s.clone()), 0);
        assert_eq!(go(vec![Inline::Text("a".into()), Tag(2, Kind::Single)]), 1);
        assert_eq!(go(vec![Tag(1, Kind::Close), Inline::Text("a".into()), Tag(1, Kind::Open), Tag(2, Kind::Single)]), 1);
        assert_eq!(go(vec![Tag(1, Kind::Open), Inline::Text("a".into()), Tag(2, Kind::Single)]), 1);
    }
    #[test]
    fn consistency_both_ways() {
        let v = |i, a: &str, b: &str| (i, a.to_string(), b.to_string());
        assert_eq!(consistency(&[v(1, "Save", "Speichern"), v(2, "Save", "Sichern"), v(3, "Open", "Öffnen")]).len(), 2);
        assert_eq!(consistency(&[v(1, "Turn it on", "Schalten Sie es ein"), v(2, "Turn it off", "Schalten Sie es ein")]).len(), 2);
    }
}
