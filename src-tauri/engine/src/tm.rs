// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Finding similar sentences among half a million.
//!
//! Every stored source is a row of word numbers in memory; its text stays in the database.
//! A sentence that is at least 70 % the same must share at least one of the rarest words of
//! the one being looked up, so only the short lists behind those words are ever read.
use crate::inline::{Inline, plain};
use crate::words::{fold, split};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Default)]
pub struct Index {
    /// Word to its number.
    words: HashMap<Box<str>, u32>,
    /// For each word, the rows it is in. A row appears once.
    lists: Vec<Vec<u32>>,
    /// All rows one after another.
    rows: Vec<u32>,
    /// Where each row starts, and its database id.
    starts: Vec<(u32, i64)>,
    by_id: HashMap<i64, u32>,
    gone: usize,
}

const GONE: i64 = i64::MIN;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Hit {
    pub id: i64,
    /// Shared words, 0 to 1.
    pub score: f32,
}

impl Index {
    pub fn len(&self) -> usize {
        self.starts.len() - self.gone
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn row(&self, i: u32) -> &[u32] {
        let i = i as usize;
        let end = self.starts.get(i + 1).map_or(self.rows.len(), |s| s.0 as usize);
        &self.rows[self.starts[i].0 as usize..end]
    }

    /// `text` is the plain source text.
    pub fn add(&mut self, id: i64, text: &str) {
        self.remove(id);
        let row = self.starts.len() as u32;
        self.starts.push((self.rows.len() as u32, id));
        self.by_id.insert(id, row);
        for w in split(text) {
            let f = fold(w.text);
            let n = match self.words.get(f.as_str()) {
                Some(n) => *n,
                None => {
                    let n = self.lists.len() as u32;
                    self.words.insert(f.into(), n);
                    self.lists.push(vec![]);
                    n
                }
            };
            self.rows.push(n);
            let list = &mut self.lists[n as usize];
            if list.last() != Some(&row) {
                list.push(row);
            }
        }
    }

    pub fn remove(&mut self, id: i64) {
        if let Some(r) = self.by_id.remove(&id) {
            self.starts[r as usize].1 = GONE;
            self.gone += 1;
        }
    }

    pub fn shrink(&mut self) {
        self.rows.shrink_to_fit();
        self.starts.shrink_to_fit();
        self.lists.iter_mut().for_each(Vec::shrink_to_fit);
    }

    pub fn bytes(&self) -> usize {
        self.rows.capacity() * 4 + self.starts.capacity() * 16 + self.by_id.capacity() * 17 + self.lists.iter().map(|l| l.capacity() * 4 + 24).sum::<usize>() + self.words.capacity() * 48
    }

    /// Stored sentences at least as similar as `least`, best first.
    pub fn find(&self, text: &str, least: f32, max: usize) -> Vec<Hit> {
        let query: Vec<u32> = split(text).iter().map(|w| self.words.get(fold(w.text).as_str()).copied().unwrap_or(u32::MAX)).collect();
        let n = query.len();
        if n == 0 {
            return vec![];
        }
        // Words counted with how often they occur, rarest list first.
        let mut unique: Vec<(u32, u16)> = vec![];
        for w in &query {
            match unique.iter_mut().find(|u| u.0 == *w) {
                Some(u) => u.1 += 1,
                None => unique.push((*w, 1)),
            }
        }
        unique.sort_by_key(|u| self.lists.get(u.0 as usize).map_or(0, Vec::len));
        // With `need` words in common, one of the first n - need + 1 must be among them.
        // A changed word may still be nearly the same, so a little less is asked for here.
        let floor = (least - 0.12).max(0.2);
        let need = ((n as f32 * floor).ceil() as usize).max(1);
        let mut budget = n - need + 1;
        let mut found: Vec<u32> = vec![];
        for (w, times) in &unique {
            if budget == 0 {
                break;
            }
            if let Some(l) = self.lists.get(*w as usize) {
                found.extend_from_slice(l);
            }
            budget = budget.saturating_sub(*times as usize);
        }
        found.sort_unstable();
        found.dedup();
        let (short, long) = ((n as f32 * floor).floor() as usize, (n as f32 / floor).ceil() as usize);
        let mut counts: HashMap<u32, i32> = HashMap::with_capacity(unique.len());
        let mut close: Vec<(u32, f32)> = vec![];
        for r in found {
            if self.starts[r as usize].1 == GONE {
                continue;
            }
            let row = self.row(r);
            if row.len() < short || row.len() > long {
                continue;
            }
            counts.clear();
            counts.extend(unique.iter().map(|u| (u.0, i32::from(u.1))));
            let mut shared = 0;
            for w in row {
                if let Some(c) = counts.get_mut(w) && *c > 0 {
                    *c -= 1;
                    shared += 1;
                }
            }
            let s = shared as f32 / n.max(row.len()) as f32;
            if s >= floor {
                close.push((r, s));
            }
        }
        // Order matters too, but it costs more, so only the best are looked at closely.
        close.sort_by(|a, b| b.1.total_cmp(&a.1));
        close.truncate((max * 12).max(150));
        let mut hits: Vec<Hit> = close.into_iter().map(|(r, _)| Hit { id: self.starts[r as usize].1, score: like(&query, self.row(r)) }).filter(|h| h.score >= floor).collect();
        hits.sort_by(|a, b| b.score.total_cmp(&a.score).then(b.id.cmp(&a.id)));
        hits.truncate(max);
        hits
    }
}

fn like(a: &[u32], b: &[u32]) -> f32 {
    let mut row: Vec<u32> = (0..=b.len() as u32).collect();
    for (i, x) in a.iter().enumerate() {
        let mut left = i as u32;
        row[0] = i as u32 + 1;
        for (j, y) in b.iter().enumerate() {
            let cost = left + u32::from(x != y);
            left = row[j + 1];
            row[j + 1] = cost.min(left + 1).min(row[j] + 1);
        }
    }
    1.0 - row[b.len()] as f32 / a.len().max(b.len()).max(1) as f32
}

/// Similarity of two words, by letters.
fn letters(a: &str, b: &str) -> f32 {
    let a: Vec<u32> = a.chars().map(|c| c as u32).collect();
    let b: Vec<u32> = b.chars().map(|c| c as u32).collect();
    like(&a, &b)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Piece {
    /// `=` in both, `-` only in the memory, `+` only in the text now.
    pub kind: char,
    pub text: String,
}

/// The percentage shown to the user, from the real texts. 100 means the same text and tags.
pub fn score(now: &[Inline], stored: &[Inline]) -> u8 {
    let (a, b) = (plain(now), plain(stored));
    if a.trim() == b.trim() {
        let tags = |s: &[Inline]| crate::inline::tags(&crate::inline::renumbered(s));
        return if tags(now) == tags(stored) { 100 } else { 99 };
    }
    let (x, y) = (split(&a), split(&b));
    let (m, n) = (x.len(), y.len());
    if m == 0 || n == 0 {
        return 0;
    }
    // Words weigh by length, up to a point, and a word with another ending is half a match.
    let weight = |w: &str, letters: bool| if letters { (w.chars().count() as f32).clamp(2.0, 8.0) } else { 1.0 };
    let xs: Vec<(String, f32)> = x.iter().map(|w| (fold(w.text), weight(w.text, w.letters))).collect();
    let ys: Vec<(String, f32)> = y.iter().map(|w| (fold(w.text), weight(w.text, w.letters))).collect();
    let mut row: Vec<f32> = std::iter::once(0.0).chain(ys.iter().scan(0.0, |s, w| { *s += w.1; Some(*s) })).collect();
    for (wx, cx) in &xs {
        let mut left = row[0];
        row[0] += cx;
        for (j, (wy, cy)) in ys.iter().enumerate() {
            let swap = if wx == wy { 0.0 } else {
                let near = letters(wx, wy);
                cx.max(*cy) * if near > 0.6 { 1.0 - near / 2.0 } else { 1.0 }
            };
            let cost = left + swap;
            left = row[j + 1];
            row[j + 1] = cost.min(left + cx).min(row[j] + cy);
        }
    }
    let all: f32 = xs.iter().map(|w| w.1).sum::<f32>().max(ys.iter().map(|w| w.1).sum());
    let s = (1.0 - row[n] / all) * 100.0;
    // Differences in case or spacing are still differences.
    (s.round() as u8).min(99)
}

/// What changed between a stored source and the one being translated.
pub fn differences(stored: &str, now: &str) -> Vec<Piece> {
    let (a, b) = (chunks(stored), chunks(now));
    let (m, n) = (a.len(), b.len());
    let mut t = vec![0u32; (m + 1) * (n + 1)];
    let at = |i: usize, j: usize| i * (n + 1) + j;
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            t[at(i, j)] = if a[i] == b[j] { t[at(i + 1, j + 1)] + 1 } else { t[at(i + 1, j)].max(t[at(i, j + 1)]) };
        }
    }
    let mut out: Vec<Piece> = vec![];
    let mut add = |kind: char, s: &str| {
        // A change is shown as all that went, then all that came.
        let from = out.iter().rposition(|p| p.kind == '=').map_or(0, |p| p + 1);
        if kind == '=' {
            match out.last_mut() {
                Some(p) if p.kind == '=' => p.text.push_str(s),
                _ => out.push(Piece { kind, text: s.into() }),
            }
        } else if let Some(p) = out[from..].iter_mut().find(|p| p.kind == kind) {
            p.text.push_str(s);
        } else {
            let at = if kind == '-' { from } else { out.len() };
            out.insert(at, Piece { kind, text: s.into() });
        }
    };
    let (mut i, mut j) = (0, 0);
    while i < m || j < n {
        if i < m && j < n && a[i] == b[j] {
            add('=', a[i]);
            i += 1;
            j += 1;
        } else if j == n || (i < m && t[at(i + 1, j)] >= t[at(i, j + 1)]) {
            add('-', a[i]);
            i += 1;
        } else {
            add('+', b[j]);
            j += 1;
        }
    }
    out
}

/// Words and the gaps between them, so that nothing is lost.
fn chunks(s: &str) -> Vec<&str> {
    let mut out = vec![];
    let mut at = 0;
    for w in split(s) {
        if at < w.at {
            out.push(&s[at..w.at]);
        }
        out.push(w.text);
        at = w.at + w.text.len();
    }
    if at < s.len() {
        out.push(&s[at..]);
    }
    out
}

/// Swaps numbers when they are all that changed: "Page 3" to "Page 4". Only if each old
/// number stands in the translation exactly as often as in the source.
pub fn adapt_numbers(now: &str, stored: &str, target: &str) -> Option<String> {
    let num = |s: &str| split(s).iter().filter(|w| w.text.chars().all(|c| c.is_ascii_digit() || ".,".contains(c)) && w.letters).map(|w| w.text.to_string()).collect::<Vec<_>>();
    let shape = |s: &str| split(s).iter().map(|w| if w.text.starts_with(|c: char| c.is_ascii_digit()) { "0".into() } else { w.text.to_string() }).collect::<Vec<_>>();
    if shape(now) != shape(stored) {
        return None;
    }
    let (a, b) = (num(now), num(stored));
    if a.len() != b.len() || a == b {
        return None;
    }
    let mut out = String::new();
    let mut at = 0;
    let mut used = 0;
    for w in split(target) {
        out.push_str(&target[at..w.at]);
        at = w.at + w.text.len();
        match b.iter().position(|n| n == w.text) {
            Some(i) if b.iter().filter(|n| **n == b[i]).count() == 1 => {
                out.push_str(&a[i]);
                used += 1;
            }
            Some(_) => return None,
            None => out.push_str(w.text),
        }
    }
    out.push_str(&target[at..]);
    (used == b.len()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inline::{Kind, text};

    #[test]
    fn finds_what_a_translator_would_expect() {
        let mut x = Index::default();
        let all = ["Press the red button to stop the machine.", "Press the green button to start the machine.", "The machine is cleaned once a week.", "Stop.", "日本語の文章を翻訳します。"];
        for (i, s) in all.iter().enumerate() {
            x.add(i as i64, s);
        }
        let hits = x.find("Press the red button to start the machine.", 0.7, 5);
        assert_eq!(hits.len(), 2);
        assert!(x.find("Something else entirely", 0.7, 5).is_empty());
        assert_eq!(x.find("日本語の文書を翻訳します。", 0.7, 5)[0].id, 4);
        assert_eq!(x.find("stop.", 0.7, 5)[0].id, 3);
        x.remove(3);
        assert!(x.find("Stop.", 0.7, 5).is_empty());
        x.add(1, "New text here");
        assert_eq!((x.len(), x.find("New text here", 0.9, 5)[0].id), (4, 1));
    }
    #[test]
    fn scores_make_sense() {
        let s = |a: &str, b: &str| score(&text(a), &text(b));
        assert_eq!(s("Open the door.", "Open the door."), 100);
        assert_eq!(s("Open the door.", "open the door."), 99);
        let one = s("Press the red button to stop the machine.", "Press the green button to stop the machine.");
        assert!((80..95).contains(&one), "{one}");
        assert!(s("Open the doors.", "Open the door.") > s("Open the window.", "Open the door."));
        assert!(s("Cats sleep.", "The contract ends in May.") < 30);
        let tagged = vec![Inline::Tag(4, Kind::Single), Inline::Text("Open the door.".into())];
        assert_eq!(score(&tagged, &text("Open the door.")), 99);
        let other = vec![Inline::Tag(9, Kind::Single), Inline::Text("Open the door.".into())];
        assert_eq!(score(&tagged, &other), 100);
    }
    #[test]
    fn differences_rebuild_both_texts() {
        for (a, b) in [("The red  button.", "The big green button!"), ("", "x"), ("a b c", "c b a"), ("同じ文", "違う文")] {
            let d = differences(a, b);
            let side = |k: char| d.iter().filter(|p| p.kind != k).map(|p| p.text.as_str()).collect::<String>();
            assert_eq!((side('+').as_str(), side('-').as_str()), (a, b));
        }
    }
    #[test]
    fn numbers() {
        assert_eq!(adapt_numbers("Page 4 of 20", "Page 3 of 10", "Seite 3 von 10").as_deref(), Some("Seite 4 von 20"));
        assert_eq!(adapt_numbers("Page 4", "Page 3", "Seite drei"), None);
        assert_eq!(adapt_numbers("Room 4", "Page 3", "Seite 3"), None);
        assert_eq!(adapt_numbers("1 to 5", "2 to 2", "2 bis 2"), None);
    }
}
