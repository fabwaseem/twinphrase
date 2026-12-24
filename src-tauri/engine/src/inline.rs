// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Text with inline tags. A tag is only a number and a kind here; what it stands for is
//! kept by the file format that made it.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Kind {
    #[serde(rename = "o")]
    Open,
    #[serde(rename = "c")]
    Close,
    #[serde(rename = "s")]
    Single,
}

/// Written as JSON: `["Click ",[1,"o"],"Save",[1,"c"]]`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Inline {
    Text(String),
    Tag(u32, Kind),
}
use Inline::{Tag, Text};

pub type Seg = Vec<Inline>;

/// What the user sees of a tag.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct TagInfo {
    pub n: u32,
    pub label: String,
    /// The longer description or original code.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub title: String,
    /// How text inside the pair looks, for the preview.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub css: String,
    /// Formatting that may be left out without losing content.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub optional: bool,
}

pub fn text(s: impl Into<String>) -> Seg {
    let s = s.into();
    if s.is_empty() { vec![] } else { vec![Text(s)] }
}

pub fn plain(seg: &[Inline]) -> String {
    let mut out = String::new();
    for i in seg {
        if let Text(t) = i {
            out.push_str(t);
        }
    }
    out
}

pub fn has_letters(seg: &[Inline]) -> bool {
    seg.iter()
        .any(|i| matches!(i, Text(t) if t.chars().any(char::is_alphanumeric)))
}

pub fn is_blank(seg: &[Inline]) -> bool {
    seg.iter()
        .all(|i| matches!(i, Text(t) if t.trim().is_empty()))
}

/// Joins neighbouring texts and drops empty ones.
pub fn tidy(seg: Seg) -> Seg {
    let mut out: Seg = Vec::with_capacity(seg.len());
    for i in seg {
        match (out.last_mut(), i) {
            (_, Text(t)) if t.is_empty() => {}
            (Some(Text(a)), Text(b)) => a.push_str(&b),
            (_, i) => out.push(i),
        }
    }
    out
}

/// The same text with tags renumbered from 1 in order, so that a match does not depend on
/// where in a file the segment came from.
pub fn renumbered(seg: &[Inline]) -> Seg {
    let mut map = HashMap::new();
    renumber_with(seg, &mut map)
}
pub fn renumber_with(seg: &[Inline], map: &mut HashMap<u32, u32>) -> Seg {
    seg.iter()
        .map(|i| match i {
            Text(t) => Text(t.clone()),
            Tag(n, k) => {
                let next = map.len() as u32 + 1;
                Tag(*map.entry(*n).or_insert(next), *k)
            }
        })
        .collect()
}

/// FNV-1a, because stored hashes must not change between builds.
pub fn hash_str(s: &str) -> i64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h as i64
}
/// Identifies a source text, ignoring its tags.
pub fn hash(seg: &[Inline]) -> i64 {
    hash_str(plain(seg).trim())
}

pub fn tags(seg: &[Inline]) -> Vec<(u32, Kind)> {
    seg.iter()
        .filter_map(|i| match i {
            Tag(n, k) => Some((*n, *k)),
            Text(_) => None,
        })
        .collect()
}

/// Makes a translation safe to write: every tag the source has, once, properly nested, and
/// no others. Says how many tags had to be moved, added or removed.
pub fn fit(target: &[Inline], source: &[Inline], optional: &dyn Fn(u32) -> bool) -> (Seg, usize) {
    let want: HashSet<_> = tags(source).into_iter().collect();
    let mut seen = HashSet::new();
    let mut fixes = 0;
    let mut kept: Seg = vec![];
    for i in target {
        match i {
            Tag(n, k) if !want.contains(&(*n, *k)) || !seen.insert((*n, *k)) => fixes += 1,
            i => kept.push(i.clone()),
        }
    }
    let pair = |n: u32| want.contains(&(n, Kind::Open)) && want.contains(&(n, Kind::Close));
    let crossed = crossing(source);
    // Half of a pair: put the other half at the nearest end.
    for (n, k) in tags(source) {
        if seen.contains(&(n, k)) {
            continue;
        }
        match k {
            Kind::Single => {
                kept.push(Tag(n, k));
                fixes += 1;
            }
            Kind::Open if pair(n) => {
                if seen.contains(&(n, Kind::Close)) {
                    kept.insert(0, Tag(n, Kind::Open));
                    fixes += 1;
                } else if !optional(n) {
                    kept.push(Tag(n, Kind::Open));
                    kept.push(Tag(n, Kind::Close));
                    seen.insert((n, Kind::Close));
                    fixes += 1;
                } else {
                    seen.insert((n, Kind::Close));
                }
            }
            // An unpaired half in the source stays an unpaired half.
            Kind::Open => {
                kept.push(Tag(n, k));
                fixes += 1;
            }
            Kind::Close => {
                kept.push(Tag(n, k));
                fixes += 1;
            }
        }
        seen.insert((n, k));
    }
    // Nesting. A close that arrives early also closes what was opened after its partner.
    let mut out: Seg = vec![];
    let mut stack: Vec<u32> = vec![];
    let mut done = HashSet::new();
    for i in kept {
        match i {
            Tag(n, Kind::Open) if pair(n) && !crossed.contains(&n) => {
                if done.contains(&n) {
                    continue;
                }
                if stack.contains(&n) {
                    // The close came first, so the two changed places.
                    fixes += 1;
                    close(n, &mut stack, &mut done, &mut out);
                } else {
                    stack.push(n);
                    out.push(Tag(n, Kind::Open));
                }
            }
            Tag(n, Kind::Close) if pair(n) && !crossed.contains(&n) => {
                if done.contains(&n) {
                    fixes += 1;
                } else if stack.contains(&n) {
                    close(n, &mut stack, &mut done, &mut out);
                } else {
                    stack.push(n);
                    out.push(Tag(n, Kind::Open));
                }
            }
            i => out.push(i),
        }
    }
    while let Some(n) = stack.last().copied() {
        fixes += 1;
        close(n, &mut stack, &mut done, &mut out);
    }
    (tidy(out), fixes)
}

/// Pairs that already cross each other in the source, as some formats allow.
fn crossing(source: &[Inline]) -> HashSet<u32> {
    let (mut stack, mut out): (Vec<u32>, _) = (vec![], HashSet::new());
    for (n, k) in tags(source) {
        match k {
            Kind::Open => stack.push(n),
            Kind::Close => {
                if let Some(p) = stack.iter().position(|s| *s == n) {
                    if p + 1 != stack.len() {
                        out.extend(&stack[p..]);
                    }
                    stack.remove(p);
                }
            }
            Kind::Single => {}
        }
    }
    out
}

fn close(n: u32, stack: &mut Vec<u32>, done: &mut HashSet<u32>, out: &mut Seg) {
    while let Some(top) = stack.pop() {
        out.push(Tag(top, Kind::Close));
        done.insert(top);
        if top == n {
            break;
        }
    }
}

/// Moves tags that surround the whole text out of the translator's way.
pub fn hoist(body: Seg) -> (Seg, Seg, Seg) {
    let (mut lead, mut trail) = (vec![], vec![]);
    let mut body: std::collections::VecDeque<_> = tidy(body).into();
    loop {
        match (body.front(), body.back()) {
            (Some(Tag(_, Kind::Single)), _) => lead.extend(body.pop_front()),
            (_, Some(Tag(_, Kind::Single))) => trail.extend(body.pop_back()),
            (Some(Tag(a, Kind::Open)), Some(Tag(b, Kind::Close))) if a == b => {
                lead.extend(body.pop_front());
                trail.extend(body.pop_back());
            }
            // Blank text outside the outermost tags is not worth translating either.
            (Some(Text(t)), Some(_)) if t.trim().is_empty() && body.len() > 1 => {
                lead.extend(body.pop_front());
            }
            (Some(_), Some(Text(t))) if t.trim().is_empty() && body.len() > 1 => {
                trail.extend(body.pop_back());
            }
            _ => break,
        }
    }
    trail.reverse();
    (lead, body.into(), trail)
}

/// Cuts at a position counted in UTF-16 units of the plain text. Tags at the cut go left if
/// they close something and right otherwise.
pub fn split_at(seg: &[Inline], at: usize) -> (Seg, Seg) {
    let (mut a, mut b) = (vec![], vec![]);
    let mut left = at;
    let mut cut = at == 0;
    for i in seg {
        match i {
            Text(t) if !cut => {
                let len = t.encode_utf16().count();
                if len < left {
                    left -= len;
                    a.push(i.clone());
                } else {
                    let byte = utf16_to_byte(t, left);
                    a.push(Text(t[..byte].into()));
                    b.push(Text(t[byte..].into()));
                    cut = true;
                }
            }
            Tag(_, Kind::Close) if cut && plain(&b).is_empty() => a.push(i.clone()),
            i => if cut { &mut b } else { &mut a }.push(i.clone()),
        }
    }
    (tidy(a), tidy(b))
}

pub fn utf16_to_byte(s: &str, at: usize) -> usize {
    let mut n = 0;
    for (i, c) in s.char_indices() {
        if n >= at {
            return i;
        }
        n += c.len_utf16();
    }
    s.len()
}
pub fn byte_to_utf16(s: &str, at: usize) -> usize {
    s[..at].encode_utf16().count()
}

/// Moves white space at both ends out: the part before, the core, and the part after.
pub fn trim(seg: Seg) -> (String, Seg, String) {
    let mut seg = tidy(seg);
    let (mut pre, mut post) = (String::new(), String::new());
    if let Some(Text(t)) = seg.first_mut() {
        let core = t.trim_start().len();
        pre = t[..t.len() - core].into();
        *t = t[t.len() - core..].into();
    }
    if let Some(Text(t)) = seg.last_mut() {
        let core = t.trim_end().len();
        post = t[core..].into();
        t.truncate(core);
    }
    (pre, tidy(seg), post)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Kind::*;
    fn t(s: &str) -> Inline {
        Text(s.into())
    }
    fn none(_: u32) -> bool {
        false
    }

    #[test]
    fn json_shape_is_compact() {
        let s = vec![t("Click "), Tag(1, Open), t("Save"), Tag(1, Close)];
        let j = serde_json::to_string(&s).unwrap();
        assert_eq!(j, r#"["Click ",[1,"o"],"Save",[1,"c"]]"#);
        assert_eq!(serde_json::from_str::<Seg>(&j).unwrap(), s);
    }

    #[test]
    fn fit_repairs_every_kind_of_tag_damage() {
        let src = vec![Tag(1, Open), t("a"), Tag(2, Open), t("b"), Tag(2, Close), Tag(1, Close), Tag(3, Single)];
        let ok = |s: &Seg| {
            let mut stack = vec![];
            let mut count = HashMap::new();
            for (n, k) in tags(s) {
                *count.entry((n, k)).or_insert(0) += 1;
                match k {
                    Open => stack.push(n),
                    Close => assert_eq!(stack.pop(), Some(n), "{s:?}"),
                    Single => {}
                }
            }
            assert!(stack.is_empty());
            assert!(count.values().all(|c| *c == 1), "{s:?}");
            assert_eq!(count.len(), 5, "{s:?}");
        };
        // Intact text is not touched.
        assert_eq!(fit(&src, &src, &none), (src.clone(), 0));
        let all = tags(&src);
        // Every order of the five tags, and every subset, comes out valid.
        let mut perms = vec![vec![]];
        for _ in 0..5 {
            perms = perms.into_iter().flat_map(|p: Vec<usize>| (0..5).filter(|i| !p.contains(i)).map(|i| { let mut q = p.clone(); q.push(i); q }).collect::<Vec<_>>()).collect();
        }
        for p in perms {
            for keep in 0..=5 {
                let mut s = vec![t("x")];
                for i in p.iter().take(keep) {
                    s.push(Tag(all[*i].0, all[*i].1));
                    s.push(t("y"));
                }
                let (f, _) = fit(&s, &src, &none);
                ok(&f);
                assert_eq!(plain(&f), plain(&s));
            }
        }
        let junk = vec![Tag(9, Single), Tag(3, Single), Tag(3, Single), t("z")];
        ok(&fit(&junk, &src, &none).0);
        // Formatting that is simply left out stays out.
        assert_eq!(fit(&text("z"), &[Tag(1, Open), t("a"), Tag(1, Close)], &|_| true), (text("z"), 0));
    }

    #[test]
    fn hoist_takes_only_the_outside() {
        let (a, b, c) = hoist(vec![Tag(1, Single), Tag(2, Open), t("Hi "), Tag(3, Open), t("x"), Tag(3, Close), Tag(2, Close), Tag(4, Single)]);
        assert_eq!(a, vec![Tag(1, Single), Tag(2, Open)]);
        assert_eq!(b.len(), 4);
        assert_eq!(c, vec![Tag(2, Close), Tag(4, Single)]);
        let (a, b, c) = hoist(vec![Tag(1, Open), t("a"), Tag(1, Close), t("b"), Tag(2, Open), t("c"), Tag(2, Close)]);
        assert!(a.is_empty() && c.is_empty() && b.len() == 7);
    }

    #[test]
    fn split_counts_utf16_and_keeps_tags() {
        let s = vec![t("a😀"), Tag(1, Open), t("bc"), Tag(1, Close), t("d")];
        let (a, b) = split_at(&s, 3);
        assert_eq!(plain(&a), "a😀");
        assert_eq!(b[0], Tag(1, Open));
        let (a, b) = split_at(&s, 5);
        assert_eq!((plain(&a).as_str(), plain(&b).as_str()), ("a😀bc", "d"));
        assert_eq!(tags(&a).len(), 2);
    }
}
