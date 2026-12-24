// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Matching against 500,000 stored sentences. Run with `cargo test --release --test speed -- --nocapture`.
#![allow(clippy::unwrap_used)]
use rand::{RngExt, SeedableRng, rngs::StdRng};
use std::time::Instant;
use twinphrase_engine::{inline::text, tm};

/// Sentences with the uneven word use of real language: a few words are everywhere, most are rare.
fn sentence(r: &mut StdRng, words: &[String]) -> String {
    let n = 4 + (r.random::<f64>().powi(2) * 32.0) as usize;
    let mut s: Vec<&str> = (0..n).map(|_| words[((words.len() as f64).powf(r.random::<f64>()) - 1.0) as usize].as_str()).collect();
    if n > 9 {
        s[n / 2] = ",";
    }
    s.join(" ") + "."
}

#[test]
fn half_a_million_units() {
    let mut r = StdRng::seed_from_u64(7);
    let syllables = ["ka", "to", "ri", "men", "sol", "va", "ne", "di", "lor", "ba", "que", "sti", "un", "per", "ga", "mo"];
    let words: Vec<String> = (0..60_000).map(|_| (0..r.random_range(1..5)).map(|_| syllables[r.random_range(0..16)]).collect()).collect();
    let all: Vec<String> = (0..500_000).map(|_| sentence(&mut r, &words)).collect();
    let t = Instant::now();
    let mut x = tm::Index::default();
    for (i, s) in all.iter().enumerate() {
        x.add(i as i64, s);
    }
    x.shrink();
    println!("index of {} built in {:?}, {} MB", x.len(), t.elapsed(), x.bytes() >> 20);

    let (mut times, mut missed, mut asked) = (vec![], 0, 0);
    for _ in 0..1500 {
        let i = r.random_range(0..all.len());
        let mut w: Vec<String> = all[i].split(' ').map(Into::into).collect();
        // Change up to a fifth of the words.
        for _ in 0..=w.len() / 6 {
            let k = r.random_range(0..w.len());
            w[k] = words[r.random_range(0..words.len())].clone();
        }
        let q = w.join(" ");
        let t = Instant::now();
        let hits = x.find(&q, 0.7, 10);
        let scored: Vec<_> = hits.iter().map(|h| (h.id, tm::score(&text(&*q), &text(&*all[h.id as usize])))).collect();
        times.push(t.elapsed());
        if tm::score(&text(&*q), &text(&*all[i])) >= 70 {
            asked += 1;
            missed += usize::from(!scored.iter().any(|h| h.0 == i as i64));
        }
    }
    times.sort();
    println!("lookup: median {:?}, 95 % under {:?}, slowest {:?}; {missed} of {asked} matches missed", times[750], times[1425], times[1499]);
    assert!(missed * 100 <= asked, "too many matches missed");
    if !cfg!(debug_assertions) {
        assert!(times[1425].as_millis() < 60);
    }
}
