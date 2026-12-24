// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Round trips over real files from Apache POI and Okapi. They are downloaded into
//! `.fixtures/ext`, not shipped; without them these tests do nothing.
#![allow(clippy::unwrap_used)]
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use twinphrase_engine::formats::{self, Done, Format, Options, State};
use twinphrase_engine::inline::{Inline, Seg, plain, tags};

fn walk(dir: &Path, ext: &[&str], out: &mut Vec<PathBuf>) {
    let Ok(list) = std::fs::read_dir(dir) else { return };
    for e in list.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, ext, out);
        } else if p.extension().is_some_and(|x| ext.iter().any(|e| x.eq_ignore_ascii_case(e))) {
            out.push(p);
        }
    }
}
fn files(ext: &[&str]) -> Vec<PathBuf> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.fixtures/ext");
    let mut v = vec![];
    walk(&root.join("poi"), ext, &mut v);
    walk(&root.join("okapi"), ext, &mut v);
    v.sort();
    v
}

/// The parts of a package, or the whole file as one part.
fn parts(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    if !bytes.starts_with(b"PK") {
        out.insert(String::new(), bytes.to_vec());
        return out;
    }
    let Ok(mut z) = zip::ZipArchive::new(Cursor::new(bytes)) else {
        out.insert(String::new(), bytes.to_vec());
        return out;
    };
    for i in 0..z.len() {
        let Ok(mut f) = z.by_index(i) else { continue };
        let mut v = vec![];
        // A damaged part that is not text is copied as it is.
        let _ = f.read_to_end(&mut v);
        let name = f.name().unwrap().to_string();
        out.insert(name, v);
    }
    out
}

fn pseudo(s: &Seg) -> Seg {
    let mut first = true;
    s.iter()
        .map(|i| match i {
            Inline::Text(t) => {
                let mut x: String = t.chars().map(|c| match c { 'a' => 'á', 'e' => 'é', 'o' => 'ö', 'n' => 'ñ', c => c }).collect();
                // As long as before, so that the main formatting stays the same one.
                if first && let Some((i, c)) = x.char_indices().find(|c| c.1.is_alphanumeric()) {
                    let new = char::from_u32(0x410 + c as u32 % 64).unwrap();
                    x.replace_range(i..i + c.len_utf8(), new.encode_utf8(&mut [0; 4]));
                    first = false;
                }
                Inline::Text(x)
            }
            i => i.clone(),
        })
        .collect()
}

fn check(path: &Path) -> Result<Option<usize>, String> {
    let bytes = std::fs::read(path).unwrap();
    let name = path.file_name().unwrap().to_string_lossy();
    // A refusal in plain words is a fine answer for a broken file.
    let refuse = |e: twinphrase_engine::error::Error| {
        if std::env::var_os("SHOW_REFUSED").is_some() {
            println!("refused {name}: {} {}", e.message, e.detail.unwrap_or_default());
        }
        Ok(None)
    };
    let f = match Format::detect(&name, &bytes) {
        Ok(f) => f,
        Err(e) => return refuse(e),
    };
    let o = Options::new("en-US", "fr-FR");
    let e = match formats::extract(f, &bytes, &o) {
        Ok(e) => e,
        Err(e) => return refuse(e),
    };
    let same = formats::merge(f, &bytes, &o, &|_| None).map_err(|e| format!("untouched: {e} {:?}", e.detail))?;
    if parts(&same.bytes) != parts(&bytes) {
        return Err("changes without a translation".into());
    }
    let give = |i: usize| (!e.units[i].locked).then(|| Done { body: pseudo(&e.units[i].body), state: State::Confirmed });
    let out = formats::merge(f, &bytes, &o, &give).map_err(|e| format!("translated: {e} {:?}", e.detail))?;
    if let Some(dir) = std::env::var_os("KEEP_IN") {
        for (sub, b) in [("before", &bytes), ("after", &out.bytes)] {
            let d = Path::new(&dir).join(format!("{f:?}").to_lowercase()).join(sub);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(&*name), b).unwrap();
        }
    }
    let again = formats::extract(f, &out.bytes, &o).map_err(|e| format!("reread: {e} {:?}", e.detail))?;
    if again.units.len() != e.units.len() {
        return Err(format!("{} units became {}", e.units.len(), again.units.len()));
    }
    for (i, (a, b)) in e.units.iter().zip(&again.units).enumerate() {
        if a.locked {
            continue;
        }
        let want = pseudo(&e.units[a.same_as.unwrap_or(i)].body);
        let got = if f.bilingual() {
            if a.body != b.body {
                return Err(format!("unit {i}: the source changed\n  {:?}\n  {:?}", a.body, b.body));
            }
            match &b.target {
                Some((t, State::Confirmed)) => t.clone(),
                t => return Err(format!("unit {i}: no confirmed target {t:?}, wanted {want:?}")),
            }
        } else {
            b.body.clone()
        };
        // Characters XML cannot hold are dropped on purpose.
        let words = |s: &Seg| plain(s).trim_end().replace('\u{8}', "");
        if words(&got) != words(&want) || tags(&got) != tags(&want) {
            return Err(format!("unit {i}:\n  want {want:?}\n  got  {got:?}"));
        }
        if a.tags.len() != b.tags.len() && !f.bilingual() {
            return Err(format!("unit {i}: {} tags became {}", a.tags.len(), b.tags.len()));
        }
    }
    if !f.bilingual() {
        // Putting the source back must give the same file as translating into the source did.
        let back = |bytes: &[u8]| formats::merge(f, bytes, &o, &|i| (!e.units[i].locked).then(|| Done { body: e.units[e.units[i].same_as.unwrap_or(i)].body.clone(), state: State::Confirmed })).map(|m| parts(&m.bytes));
        let (a, b) = (back(&bytes).unwrap(), back(&out.bytes).unwrap());
        // The language of a run is set on purpose.
        let plain_runs = |v: &[u8]| String::from_utf8_lossy(v).replace("<w:lang w:val=\"fr-FR\"/>", "").replace("<w:rPr></w:rPr>", "");
        for (k, v) in &a {
            if plain_runs(&b[k]) != plain_runs(v) {
                let (x, y) = (plain_runs(v), plain_runs(&b[k]));
                let at = x.bytes().zip(y.bytes()).position(|(a, b)| a != b).unwrap_or(0);
                let cut = |s: &str| s[s.floor_char_boundary(at.saturating_sub(120))..s.floor_char_boundary(at + 120)].to_string();
                return Err(format!("{k} differs beyond its words\n  {}\n  {}", cut(&x), cut(&y)));
            }
        }
    }
    Ok(Some(e.units.len()))
}

fn run(ext: &[&str]) {
    let list = files(ext);
    let bad = Mutex::new(vec![]);
    let (next, done, refused, units) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    std::thread::scope(|s| {
        for _ in 0..3 {
            s.spawn(|| {
                while let Some(p) = list.get(next.fetch_add(1, Ordering::Relaxed)) {
                    match std::panic::catch_unwind(|| check(p)) {
                        Ok(Ok(Some(n))) => {
                            done.fetch_add(1, Ordering::Relaxed);
                            units.fetch_add(n, Ordering::Relaxed);
                        }
                        Ok(Ok(None)) => {
                            refused.fetch_add(1, Ordering::Relaxed);
                        }
                        Ok(Err(e)) => bad.lock().unwrap().push(format!("{}: {e}", p.display())),
                        Err(_) => bad.lock().unwrap().push(format!("{}: PANIC", p.display())),
                    }
                }
            });
        }
    });
    let bad = bad.into_inner().unwrap();
    println!("{ext:?}: {} files, {} round trips with {} units, {} refused, {} wrong", list.len(), done.into_inner(), units.into_inner(), refused.into_inner(), bad.len());
    assert!(bad.is_empty(), "\n{}", bad.iter().take(5).map(|b| b.replace(env!("CARGO_MANIFEST_DIR"), "").chars().take(700).collect::<String>()).collect::<Vec<_>>().join("\n"));
}

#[test]
fn docx() {
    run(&["docx", "docm"]);
}
#[test]
fn xlsx() {
    run(&["xlsx", "xlsm"]);
}
#[test]
fn pptx() {
    run(&["pptx", "pptm"]);
}
#[test]
fn sdlxliff() {
    run(&["sdlxliff"]);
}
#[test]
fn xliff() {
    run(&["xlf", "xliff"]);
}
#[test]
fn html() {
    run(&["html", "htm", "xhtml"]);
}
#[test]
fn po() {
    run(&["po", "pot"]);
}
#[test]
fn json() {
    run(&["json"]);
}
#[test]
fn subtitles_and_text() {
    run(&["srt", "vtt", "txt"]);
}

#[test]
fn tmx() {
    use twinphrase_engine::tmx;
    let (mut ok, mut units, mut refused) = (0, 0, 0);
    for p in files(&["tmx"]) {
        let Ok(langs) = tmx::languages(std::fs::File::open(&p).unwrap()) else {
            refused += 1;
            continue;
        };
        if langs.len() < 2 {
            continue;
        }
        let go = |r: Box<dyn Read>| {
            let mut v = vec![];
            tmx::read(r, &langs[0], &langs[1], &mut |e| {
                v.push(e);
                Ok(true)
            })
            .map(|()| v)
        };
        let Ok(a) = go(Box::new(std::fs::File::open(&p).unwrap())) else {
            refused += 1;
            continue;
        };
        let mut w = tmx::Writer::new(vec![], &langs[0], &langs[1]).unwrap();
        a.iter().for_each(|e| w.add(e).unwrap());
        let b = go(Box::new(Cursor::new(w.finish().unwrap()))).unwrap();
        for (x, y) in a.iter().zip(&b) {
            assert_eq!((plain(&x.source), plain(&x.target), tags(&x.source).len()), (plain(&y.source), plain(&y.target), tags(&y.source).len()), "{}", p.display());
        }
        assert_eq!(a.len(), b.len());
        ok += 1;
        units += a.len();
    }
    println!("tmx: {ok} memories read, written and read again with {units} units, {refused} refused");
}
