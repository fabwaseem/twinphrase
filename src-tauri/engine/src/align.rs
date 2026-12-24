// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Lines up two versions of a text, or a text and its translation.
use crate::inline::{Inline, Kind, Seg, plain, text, tidy};
use crate::tm::{Index, differences, score};
use crate::words::fold;
use std::collections::HashMap;
use std::ops::Range;

/// Where one passage of the new version comes from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct From {
    pub old: Option<usize>,
    /// 100 is the same text.
    pub score: u8,
    /// It stood somewhere else before, or it is a second copy.
    pub moved: bool,
}

/// Finds the old passage for each new one. Equal passages in the same order come first, then
/// passages that moved, then ones that were reworded. With `by_place`, what is left between two
/// equal neighbours is paired by its position, however much it was rewritten.
pub fn versions(old: &[&str], new: &[&str], by_place: bool) -> Vec<From> {
    let trimmed = |l: &[&str]| -> Vec<String> { l.iter().map(|s| s.trim().to_string()).collect() };
    let (old, new) = (trimmed(old), trimmed(new));
    let mut out = vec![From::default(); new.len()];
    let mut used = vec![false; old.len()];
    let mut pairs = vec![];
    anchors(&old, &new, 0..old.len(), 0..new.len(), &mut pairs);
    for (o, n) in pairs {
        out[n] = From { old: Some(o), score: 100, moved: false };
        used[o] = true;
    }
    // The stretch of the old text that each open passage lies in.
    let mut room = vec![(0, old.len()); new.len()];
    let mut from = 0;
    for n in 0..new.len() {
        match out[n].old {
            Some(o) => from = o + 1,
            None => room[n].0 = from,
        }
    }
    let mut to = old.len();
    for n in (0..new.len()).rev() {
        match out[n].old {
            Some(o) => to = o,
            None => room[n].1 = to,
        }
    }
    let mut places: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, s) in old.iter().enumerate() {
        places.entry(s).or_default().push(i);
    }
    for n in 0..new.len() {
        if out[n].old.is_none() && !new[n].is_empty() && let Some(l) = places.get(new[n].as_str()) {
            let o = l.iter().copied().find(|o| !used[*o]).unwrap_or(l[0]);
            used[o] = true;
            out[n] = From { old: Some(o), score: 100, moved: true };
        }
    }
    let mut index = Index::default();
    for (i, s) in old.iter().enumerate().filter(|(i, s)| !used[*i] && !s.is_empty()) {
        index.add(i as i64, s);
    }
    let mut offers = vec![];
    for n in (0..new.len()).filter(|n| out[*n].old.is_none() && !new[*n].is_empty()) {
        let now = text(new[n].as_str());
        for h in index.find(&new[n], 0.45, 12) {
            let o = h.id as usize;
            let s = score(&now, &text(old[o].as_str())).min(99);
            let here = (room[n].0..room[n].1).contains(&o);
            if s >= if here { 50 } else { 75 } {
                offers.push((s + if here { 15 } else { 0 }, n, o, s, here));
            }
        }
    }
    // Best first; of two equal ones the nearer.
    offers.sort_by_key(|&(rank, n, o, ..)| (std::cmp::Reverse(rank), n.abs_diff(o), n));
    for (_, n, o, s, here) in offers {
        if out[n].old.is_none() && !used[o] {
            used[o] = true;
            out[n] = From { old: Some(o), score: s, moved: !here };
        }
    }
    if by_place {
        let mut n = 0;
        while n < new.len() {
            if out[n].old.is_some() {
                n += 1;
                continue;
            }
            let end = (n..new.len()).find(|i| out[*i].old.is_some()).unwrap_or(new.len());
            let a = if n > 0 { out[n - 1].old.map_or(0, |o| o + 1) } else { 0 };
            let b = if end < new.len() { out[end].old.unwrap_or(old.len()) } else { old.len() };
            let free: Vec<usize> = (a..b.max(a)).filter(|o| !used[*o]).collect();
            if free.len() == end - n {
                for (i, o) in (n..end).zip(free) {
                    used[o] = true;
                    out[i] = From { old: Some(o), score: 0, moved: false };
                }
            }
            n = end;
        }
    }
    out
}

/// Equal passages in the same order: the ends first, then those that occur once on each side.
fn anchors(old: &[String], new: &[String], mut a: Range<usize>, mut b: Range<usize>, out: &mut Vec<(usize, usize)>) {
    while !a.is_empty() && !b.is_empty() && old[a.start] == new[b.start] {
        out.push((a.start, b.start));
        a.start += 1;
        b.start += 1;
    }
    while !a.is_empty() && !b.is_empty() && old[a.end - 1] == new[b.end - 1] {
        a.end -= 1;
        b.end -= 1;
        out.push((a.end, b.end));
    }
    if a.is_empty() || b.is_empty() {
        return;
    }
    let mut seen: HashMap<&str, (usize, usize, usize, usize)> = HashMap::new();
    for i in a.clone() {
        let e = seen.entry(&old[i]).or_default();
        (e.0, e.1) = (e.0 + 1, i);
    }
    for i in b.clone() {
        if let Some(e) = seen.get_mut(new[i].as_str()) {
            (e.2, e.3) = (e.2 + 1, i);
        }
    }
    let mut once: Vec<(usize, usize)> = seen.values().filter(|e| e.0 == 1 && e.2 == 1).map(|e| (e.1, e.3)).collect();
    once.sort_unstable();
    let chain = rising(&once);
    if chain.is_empty() {
        lcs(old, new, a, b, out);
        return;
    }
    let (mut x, mut y) = (a.start, b.start);
    for (o, n) in chain {
        anchors(old, new, x..o, y..n, out);
        out.push((o, n));
        (x, y) = (o + 1, n + 1);
    }
    anchors(old, new, x..a.end, y..b.end, out);
}

/// The longest run of pairs that rises on both sides.
fn rising(pairs: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut ends: Vec<usize> = vec![];
    let mut back = vec![usize::MAX; pairs.len()];
    for (i, p) in pairs.iter().enumerate() {
        let at = ends.partition_point(|e| pairs[*e].1 < p.1);
        if at > 0 {
            back[i] = ends[at - 1];
        }
        if at == ends.len() { ends.push(i) } else { ends[at] = i }
    }
    let mut out = vec![];
    let mut i = ends.last().copied().unwrap_or(usize::MAX);
    while i != usize::MAX {
        out.push(pairs[i]);
        i = back[i];
    }
    out.reverse();
    out
}

fn lcs(old: &[String], new: &[String], a: Range<usize>, b: Range<usize>, out: &mut Vec<(usize, usize)>) {
    let (m, n) = (a.len(), b.len());
    // Only passages repeated many times get here in numbers; those still find each other later.
    if m * n > 4_000_000 {
        return;
    }
    let at = |i: usize, j: usize| i * (n + 1) + j;
    let mut t = vec![0u32; (m + 1) * (n + 1)];
    for i in (0..m).rev() {
        for j in (0..n).rev() {
            t[at(i, j)] = if old[a.start + i] == new[b.start + j] { t[at(i + 1, j + 1)] + 1 } else { t[at(i + 1, j)].max(t[at(i, j + 1)]) };
        }
    }
    let (mut i, mut j) = (0, 0);
    while i < m && j < n {
        if old[a.start + i] == new[b.start + j] {
            out.push((a.start + i, b.start + j));
            i += 1;
            j += 1;
        } else if t[at(i + 1, j)] >= t[at(i, j + 1)] {
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// Which side of new words a position belongs to when they were put in exactly there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lean {
    Before,
    After,
    /// Behind them only if they end a sentence.
    Sentence,
}

/// Follows positions (in bytes) of a text into its edited version.
pub fn follow(old: &str, new: &str, at: &[(usize, Lean)]) -> Vec<usize> {
    let pieces = differences(old, new);
    let ends = |s: &str| s.trim_end().ends_with(['.', '!', '?', ':', '…', '。', '！', '？', '؟', '।', '»', '”', '"', ')']);
    at.iter().map(|&(p, lean)| {
        let (mut x, mut y) = (0, 0);
        for (k, d) in pieces.iter().enumerate() {
            let len = d.text.len();
            match d.kind {
                '=' => {
                    if p < x + len || (p == x + len && k + 1 == pieces.len()) {
                        return y + (p - x);
                    }
                    if p == x + len {
                        // The next piece decides.
                        let next = &pieces[k + 1];
                        return match (next.kind, lean) {
                            ('+', Lean::After) => y + len + next.text.len(),
                            ('+', Lean::Sentence) if ends(&next.text) => y + len + next.text.len(),
                            _ => y + len,
                        };
                    }
                    x += len;
                    y += len;
                }
                '-' => {
                    let came = pieces.get(k + 1).filter(|n| n.kind == '+').map_or(0, |n| n.text.len());
                    if p <= x {
                        return y;
                    }
                    if p <= x + len {
                        // Inside of what was replaced: behind the replacement at its end, else in proportion.
                        return if p == x + len { y + came } else { boundary(new, y + came * (p - x) / len) };
                    }
                    x += len;
                }
                _ => {
                    if p == x && k == 0 && lean == Lean::Before {
                        return 0;
                    }
                    y += len;
                }
            }
        }
        new.len()
    }).collect()
}
fn boundary(s: &str, mut at: usize) -> usize {
    at = at.min(s.len());
    while !s.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// Gives an edited text the tags of the text it was made from.
pub fn retag(old: &[Inline], new: &str) -> Seg {
    let before = plain(old);
    let mut at = 0;
    let mut tags = vec![];
    for i in old {
        match i {
            Inline::Text(t) => at += t.len(),
            Inline::Tag(n, k) => tags.push((*n, *k, at)),
        }
    }
    let places: Vec<_> = tags.iter().map(|t| (t.2, if t.1 == Kind::Open { Lean::After } else { Lean::Before })).collect();
    let mut out = vec![];
    let mut done = 0;
    for ((n, k, _), p) in tags.iter().zip(follow(&before, new, &places)) {
        let p = p.max(done);
        out.push(Inline::Text(new[done..p].into()));
        out.push(Inline::Tag(*n, *k));
        done = p;
    }
    out.push(Inline::Text(new[done..].into()));
    tidy(out)
}

/// Passages of a text and the passages that translate them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bead {
    pub src: Range<usize>,
    pub tgt: Range<usize>,
    /// Lengths and numbers agree. Others deserve a look.
    pub sure: bool,
}

/// What looks alike in both languages: numbers, names and codes, and the first letters of longer
/// words, which related languages often share.
fn marks(s: &str) -> (Vec<String>, Vec<String>) {
    let (mut hard, mut soft) = (vec![], vec![]);
    for w in s.split(|c: char| c.is_whitespace() || "()[]«»“”\"„’'-/".contains(c)) {
        let w = w.trim_matches(|c: char| !c.is_alphanumeric());
        if w.chars().any(|c| c.is_ascii_digit()) {
            hard.push(w.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase());
        } else if w.chars().count() > 2 && w.is_ascii() && w.chars().skip(1).any(char::is_uppercase) {
            hard.push(fold(w));
        } else if w.chars().count() > 3 {
            soft.push(fold(w).chars().take(4).collect());
        }
    }
    (hard, soft)
}

/// How many sentences seem to end in a passage.
fn stops(s: &str) -> usize {
    let c: Vec<char> = s.trim_end().chars().collect();
    c.iter().enumerate().filter(|(i, x)| match x {
        '。' | '！' | '？' => true,
        '.' | '!' | '?' | '؟' | '।' => c.get(i + 1).is_none_or(|n| n.is_whitespace()),
        _ => false,
    }).count()
}

struct Side {
    /// Running totals, so that the length of any stretch is one subtraction.
    len: Vec<f64>,
    stops: Vec<usize>,
    hard: Vec<Vec<u32>>,
    soft: Vec<Vec<u32>>,
}
impl Side {
    fn new(l: &[&str], ids: &mut HashMap<String, u32>) -> Self {
        let mut s = Self { len: vec![0.0], stops: vec![0], hard: vec![], soft: vec![] };
        for t in l {
            s.len.push(s.len[s.len.len() - 1] + t.chars().filter(|c| !c.is_whitespace()).count().max(1) as f64);
            s.stops.push(s.stops[s.stops.len() - 1] + stops(t));
            let (hard, soft) = marks(t);
            let mut own = |l: Vec<String>| {
                let mut v: Vec<u32> = l.into_iter().map(|w| { let n = ids.len() as u32; *ids.entry(w).or_insert(n) }).collect();
                v.sort_unstable();
                v.dedup();
                v
            };
            s.hard.push(own(hard));
            s.soft.push(own(soft));
        }
        s
    }
    fn length(&self, r: &Range<usize>) -> f64 {
        self.len[r.end] - self.len[r.start]
    }
}
/// How many marks both stretches have, and how many only one of them has.
fn shared(a: &[Vec<u32>], b: &[Vec<u32>]) -> (usize, usize) {
    let (x, y) = (a.iter().map(Vec::len).sum::<usize>(), b.iter().map(Vec::len).sum::<usize>());
    if x == 0 || y == 0 {
        return (0, x + y);
    }
    let both = a.iter().flatten().filter(|m| b.iter().any(|l| l.binary_search(m).is_ok())).count();
    (both, (x + y).saturating_sub(2 * both))
}

/// Aligns a text with its translation by the lengths of the passages (Gale and Church) and by what
/// looks alike in both. A pair is sure only if hardly any other alignment comes close.
/// Translators rarely join `paragraphs`, but often sentences.
pub fn pairs(src: &[&str], tgt: &[&str], paragraphs: bool) -> Vec<Bead> {
    let (m, n) = (src.len(), tgt.len());
    if m == 0 || n == 0 {
        return if m + n == 0 { vec![] } else { vec![Bead { src: 0..m, tgt: 0..n, sure: false }] };
    }
    let mut ids = HashMap::new();
    let (a, b) = (Side::new(src, &mut ids), Side::new(tgt, &mut ids));
    let ratio = (b.len[n] / a.len[m]).clamp(0.2, 5.0);
    let joined = if paragraphs { 3.0 } else { 0.0 };
    let cost = |i: Range<usize>, j: Range<usize>| -> f64 {
        let prior: f64 = match (i.len(), j.len()) {
            (1, 1) => 0.1,
            (0, _) | (_, 0) => 4.6,
            (1, 2) | (2, 1) => 2.4 + joined,
            _ => 4.5 + joined,
        };
        let (x, y) = (a.length(&i), b.length(&j));
        if i.is_empty() || j.is_empty() {
            // Leaving out a long passage is less likely than a short one.
            return prior + ((x * ratio + y) / 60.0).min(4.0);
        }
        let ends = (a.stops[i.end] - a.stops[i.start]).abs_diff(b.stops[j.end] - b.stops[j.start]).min(4) as f64;
        let z = (y - x * ratio) / (6.8 * (x * ratio + y) / 2.0 * ratio.sqrt()).sqrt();
        let (both, alone) = shared(&a.hard[i.clone()], &b.hard[j.clone()]);
        let (alike, _) = shared(&a.soft[i], &b.soft[j]);
        prior + 2.8 * ends + (z * z / 2.0).min(20.0) - 1.5 * both.min(4) as f64 + 0.8 * alone.min(4) as f64 - 0.8 * alike.min(4) as f64
    };
    let band = 60 + m.abs_diff(n) + m.max(n) / 50;
    let wide = 2 * band + 1;
    let low = |i: usize| (i * n / m).saturating_sub(band);
    const STEPS: [(usize, usize); 6] = [(1, 1), (1, 0), (0, 1), (2, 1), (1, 2), (2, 2)];
    let slot = |i: usize, j: usize| (i <= m && j <= n && j >= low(i) && j - low(i) < wide).then(|| i * wide + j - low(i));
    let row = |i: usize| low(i)..=(low(i) + wide - 1).min(n);
    // Sum over all alignments up to a point, and from it to the end, as negative logarithms.
    let add = |x: f64, y: f64| if x.is_infinite() { y } else if y.is_infinite() { x } else { x.min(y) - (-(x - y).abs()).exp().ln_1p() };
    let mut best = vec![f64::INFINITY; (m + 1) * wide];
    let mut from = vec![u8::MAX; (m + 1) * wide];
    let mut ahead = vec![f64::INFINITY; (m + 1) * wide];
    let mut after = vec![f64::INFINITY; (m + 1) * wide];
    let mut costs = vec![f32::INFINITY; (m + 1) * wide * STEPS.len()];
    if let Some(s) = slot(0, 0) {
        (best[s], ahead[s]) = (0.0, 0.0);
    }
    for i in 0..=m {
        for j in row(i) {
            let Some(here) = slot(i, j).filter(|_| (i, j) != (0, 0)) else { continue };
            for (k, (x, y)) in STEPS.iter().enumerate() {
                if *x > i || *y > j {
                    continue;
                }
                let Some(p) = slot(i - x, j - y).filter(|p| best[*p].is_finite()) else { continue };
                let c = cost(i - x..i, j - y..j);
                costs[here * STEPS.len() + k] = c as f32;
                ahead[here] = add(ahead[here], ahead[p] + c);
                if best[p] + c < best[here] {
                    best[here] = best[p] + c;
                    from[here] = k as u8;
                }
            }
        }
    }
    let end = slot(m, n);
    if let Some(s) = end {
        after[s] = 0.0;
    }
    for i in (0..=m).rev() {
        for j in row(i).rev() {
            let Some(here) = slot(i, j).filter(|h| after[*h].is_finite()) else { continue };
            for (k, (x, y)) in STEPS.iter().enumerate() {
                let c = costs[here * STEPS.len() + k];
                if c.is_finite() && let Some(p) = slot(i - x, j - y) {
                    after[p] = add(after[p], after[here] + f64::from(c));
                }
            }
        }
    }
    let total = end.map_or(f64::INFINITY, |s| ahead[s]);
    let (mut i, mut j) = (m, n);
    let mut out = vec![];
    while (i, j) != (0, 0) {
        let Some((here, k)) = slot(i, j).map(|s| (s, from[s] as usize)).filter(|x| x.1 < STEPS.len()) else {
            // Outside of the band: the rest stays together, marked as unsure.
            out.push(Bead { src: 0..i, tgt: 0..j, sure: false });
            break;
        };
        let (x, y) = STEPS[k];
        let (s, t) = (i - x..i, j - y..j);
        let share = slot(s.start, t.start).map_or(0.0, |p| (total - ahead[p] - f64::from(costs[here * STEPS.len() + k]) - after[here]).exp());
        let sure = x > 0 && y > 0 && share > 0.8 && {
            let near = (b.length(&t) + 8.0) / (a.length(&s) * ratio + 8.0);
            let (both, alone) = shared(&a.hard[s.clone()], &b.hard[t.clone()]);
            alone == 0 && (both > 0 || (0.5..2.0).contains(&near))
        };
        out.push(Bead { src: s, tgt: t, sure });
        (i, j) = (i - x, j - y);
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(old: &[&str], new: &[&str]) -> Vec<(Option<usize>, u8, bool)> {
        versions(old, new, false).iter().map(|f| (f.old, f.score, f.moved)).collect()
    }
    #[test]
    fn finds_what_stayed_moved_and_changed() {
        let old = ["Read this first.", "Switch off the pump before you clean it.", "Wait 10 minutes.", "Remove the cover.", "Let it cool.", "Open the valve.", "Call us.", "Keep this guide.", "Version 3"];
        let new = ["Read this first.", "Call us.", "Switch off the main pump before you clean it.", "Wait 15 minutes.", "Wear gloves at all times.", "Remove the cover.", "Let it cool.", "Open the valve.", "Remove the cover.", "Keep this guide.", "Version 3"];
        let r = of(&old, &new);
        assert_eq!(r[0], (Some(0), 100, false));
        assert_eq!((r[1].0, r[1].1, r[1].2), (Some(6), 100, true));
        assert!(r[2].0 == Some(1) && (75..100).contains(&r[2].1) && !r[2].2, "{r:?}");
        assert!(r[3].0 == Some(2) && !r[3].2, "{r:?}");
        assert_eq!(r[4].0, None);
        assert_eq!((r[5].0, r[8].0), (Some(3), Some(3)));
        assert_eq!(of(&[], &["a"]), [(None, 0, false)]);
        assert_eq!(of(&["a"], &[]), []);
    }
    #[test]
    fn a_long_text_with_many_repeats() {
        let old: Vec<String> = (0..12_000).map(|i| if i % 3 == 0 { "Note".into() } else { format!("Sentence {i} about part {}", i * 7 % 1000) }).collect();
        let mut new = old.clone();
        new.remove(5000);
        new.insert(200, "Something nobody wrote before about whales".into());
        new[9001] = format!("{} and more", new[9001]);
        let (o, n): (Vec<&str>, Vec<&str>) = (old.iter().map(String::as_str).collect(), new.iter().map(String::as_str).collect());
        let t = std::time::Instant::now();
        let r = versions(&o, &n, false);
        assert!(r[200].old.is_none());
        assert_eq!(r.iter().filter(|f| f.score == 100 && !f.moved).count(), 11_998);
        assert!(t.elapsed().as_secs() < 5, "{:?}", t.elapsed());
    }
    #[test]
    fn rewritten_passages_pair_by_place() {
        let r = versions(&["Eins.", "Alt und lang.", "Drei."], &["Eins.", "Völlig neu geschrieben!", "Drei."], true);
        assert_eq!(r[1].old, Some(1));
        // With one more than before, nobody knows which is which.
        let r = versions(&["Eins.", "Alt.", "Drei."], &["Eins.", "Neu!", "Auch?", "Drei."], true);
        assert_eq!((r[1].old, r[2].old), (None, None));
    }
    #[test]
    fn positions_and_tags_follow_an_edit() {
        let old = "Schalten Sie die Pumpe aus. Warten Sie.";
        let cut = old.find("Warten").unwrap();
        let new = "Schalten Sie die Pumpe bitte ganz aus. Warten Sie kurz.";
        assert_eq!(follow(old, new, &[(cut, Lean::Sentence)]), [new.find("Warten").unwrap()]);
        let j = |s: &str| serde_json::from_str::<Seg>(s).unwrap();
        let s = |s: &Seg| serde_json::to_string(s).unwrap();
        assert_eq!(s(&retag(&j(r#"["Die ",[1,"o"],"Pumpe",[1,"c"]," aus"]"#), "Die Wasserpumpe jetzt aus")), r#"["Die ",[1,"o"],"Wasserpumpe",[1,"c"]," jetzt aus"]"#);
        assert_eq!(s(&retag(&j(r#"[[1,"o"],"Halt",[1,"c"]]"#), "Halt!")), r#"[[1,"o"],"Halt",[1,"c"],"!"]"#);
        assert_eq!(s(&retag(&j(r#"["Grün ",[2,"s"],"ß"]"#), "ö")).matches("[2").count(), 1);
    }
    #[test]
    fn a_text_and_its_translation() {
        let en = ["Quick start", "Press the button for 3 seconds. The light turns green.", "Do not open the housing.", "Service: 0800 123", "Never clean the machine with water, because water damages the electronics."];
        let de = ["Schnellstart", "Drücken Sie die Taste 3 Sekunden lang.", "Das Licht wird grün.", "Öffnen Sie nicht das Gehäuse.", "Service: 0800 123", "Reinigen Sie die Maschine nie mit Wasser, denn Wasser beschädigt die Elektronik."];
        let b = pairs(&en, &de, false);
        let shape: Vec<_> = b.iter().map(|b| (b.src.clone(), b.tgt.clone())).collect();
        assert_eq!(shape, [(0..1, 0..1), (1..2, 1..3), (2..3, 3..4), (3..4, 4..5), (4..5, 5..6)]);
        assert!(b.iter().all(|b| b.sure), "{b:?}");
        // A sentence the translation left out.
        let b = pairs(&en, &["Schnellstart", "Drücken Sie die Taste 3 Sekunden lang. Das Licht wird grün.", "Service: 0800 123", "Reinigen Sie die Maschine nie mit Wasser, denn Wasser beschädigt die Elektronik."], true);
        assert!(b.iter().any(|b| b.src == (2..3) && b.tgt.is_empty()), "{b:?}");
    }
    #[test]
    fn says_when_it_is_only_guessing() {
        // Two sentences of the same length and one translation: nothing tells which one it is.
        let b = pairs(&["Descale the boiler every 3 months.", "Never use salt water.", "Close the lid."], &["Entkalken Sie den Kessel alle 3 Monate.", "Schließen Sie den Deckel."], true);
        assert!(b[0].sure && b[1..].iter().all(|b| !b.sure), "{b:?}");
        // A shared word settles it.
        let b = pairs(&["Descale the boiler every 3 months.", "Never use salt water.", "Close the filter."], &["Entkalken Sie den Kessel alle 3 Monate.", "Schließen Sie den Filter."], true);
        assert!(b[2].src == (2..3) && b[2].tgt == (1..2), "{b:?}");
        assert_eq!(pairs(&["a"], &[], true), [Bead { src: 0..1, tgt: 0..0, sure: false }]);
    }
    #[test]
    fn a_whole_book_is_quick() {
        let a: Vec<String> = (0..8000).map(|i| format!("This is sentence number {i} {} of a very long book.", "and more ".repeat(i * 7 % 5))).collect();
        let mut b: Vec<String> = (0..8000).map(|i| format!("Dies ist der Satz Nummer {i} {} in einem langen Buch.", "und mehr ".repeat(i * 7 % 5))).collect();
        b.remove(4000);
        let (x, y): (Vec<&str>, Vec<&str>) = (a.iter().map(String::as_str).collect(), b.iter().map(String::as_str).collect());
        let t = std::time::Instant::now();
        let r = pairs(&x, &y, false);
        assert_eq!(r.iter().filter(|b| b.sure).count(), 7999);
        assert!(t.elapsed().as_secs() < 30, "{:?}", t.elapsed());
    }
}
