// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Files made to do harm, or broken on the way: they may be refused, but never crash the app,
//! fill the memory or bring a script into the preview.
use std::io::{Cursor, Write};
use std::time::{Duration, Instant};
use twinphrase_engine::formats::{self, Format, Options};
use zip::write::SimpleFileOptions;

fn read(f: Format, b: &[u8]) -> Option<formats::Extract> {
    formats::extract(f, b, &Options::new("en-US", "fr-FR")).ok()
}
fn package(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (n, b) in parts {
        z.start_file(*n, SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}
fn word(document: &[u8]) -> Vec<u8> {
    package(&[
        ("[Content_Types].xml", br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#),
        ("_rels/.rels", br#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="r1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#),
        ("word/document.xml", document),
    ])
}
const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

#[test]
fn a_small_file_that_unpacks_to_gigabytes() {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    z.start_file("word/document.xml", SimpleFileOptions::default()).unwrap();
    let chunk = vec![b' '; 1 << 20];
    for _ in 0..600 {
        z.write_all(&chunk).unwrap();
    }
    let b = z.finish().unwrap().into_inner();
    assert!(b.len() < 2 << 20);
    let t = Instant::now();
    assert!(read(Format::Docx, &b).is_none());
    assert!(t.elapsed() < Duration::from_secs(60));
}

#[test]
fn endless_nesting() {
    let n = 100_000;
    let deep = |a: &str, b: &str| format!("{}x{}", a.repeat(n), b.repeat(n));
    let mut slow = vec![];
    let mut go = |what: &str, f: Format, b: &[u8]| {
        let t = Instant::now();
        read(f, b);
        eprintln!("{what}: {:?}", t.elapsed());
        if t.elapsed() > Duration::from_secs(20) {
            slow.push(what.to_string());
        }
    };
    go("html blocks", Format::Html, deep("<div>", "</div>").as_bytes());
    go("html inline", Format::Html, deep("<b>", "</b>").as_bytes());
    go("json lists", Format::Json, deep("[", "]").as_bytes());
    go("json objects", Format::Json, "{\"a\":".repeat(n).as_bytes());
    let body = |x: String| word(format!("<w:document {W}><w:body>{x}</w:body></w:document>").as_bytes());
    go("word controls", Format::Docx, &body(deep("<w:sdt><w:sdtContent>", "</w:sdtContent></w:sdt>")));
    go("word tables", Format::Docx, &body(deep("<w:tbl><w:tr><w:tc>", "</w:tc></w:tr></w:tbl>")));
    for (f, head) in [
        (Format::Xliff, r#"<xliff version="1.2"><file source-language="en"><body><trans-unit id="1"><source>"#),
        (Format::Xliff2, r#"<xliff version="2.0" srcLang="en"><file id="f"><unit id="1"><segment><source>"#),
    ] {
        go("xliff g", f, format!("{head}{}", deep("<g id=\"1\">", "</g>")).as_bytes());
        go("xliff pc", f, format!("{head}{}", deep("<pc id=\"1\">", "</pc>")).as_bytes());
    }
    assert!(slow.is_empty(), "{slow:?}");
}

#[test]
fn entities_are_not_expanded_or_fetched() {
    let secret = std::env::temp_dir().join("twinphrase-secret-test.txt");
    std::fs::write(&secret, "TOPSECRET").unwrap();
    let body = |doctype: &str, text: &str| {
        format!(r#"<?xml version="1.0"?>{doctype}<xliff version="1.2"><file source-language="en" target-language="fr"><body><trans-unit id="1"><source>Hi {text}</source></trans-unit></body></file></xliff>"#)
    };
    let bomb = body(
        r#"<!DOCTYPE x [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;"><!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;">]>"#,
        "&d;",
    );
    let path = secret.display().to_string().replace('\\', "/");
    let steal = body(&format!(r#"<!DOCTYPE x [<!ENTITY s SYSTEM "file:///{path}">]>"#), "&s;");
    for b in [bomb, steal] {
        if let Some(e) = read(Format::Xliff, b.as_bytes()) {
            let all = format!("{:?}{}", e.units, e.preview);
            assert!(all.len() < 5_000 && !all.contains("TOPSECRET"));
        }
    }
    std::fs::remove_file(secret).unwrap();
}

#[test]
fn no_script_reaches_the_preview() {
    let page = r#"<html><body onload="evil()"><script>evil()</script><img src=x onerror=evil()><svg onload=evil()><script>evil()</script></svg>
        <a href="javascript:evil()">Link</a><iframe src="https://evil.test"></iframe><object data="x"></object><style>@import url(https://evil.test)</style>
        <p style="background:url(https://evil.test/a.png)" ONCLICK='evil()'>Text</p>
        <style onload="evil()">p{color:red;background:u\72l(//evil.test/b)} @\69mport "//evil.test";</style><i style="background:&#117;rl(//evil.test/c)">x</i><meta http-equiv="refresh" content="0;url=https://evil.test">
        <base href="https://evil.test/"><form action="https://evil.test"><button formaction="javascript:evil()">Go</button></form></body></html>"#;
    let office = format!(
        r#"<w:document {W}><w:body><w:p><w:pPr><w:pStyle w:val="&quot;&gt;&lt;script&gt;evil()"/></w:pPr><w:r><w:rPr><w:color w:val="red&quot; onclick=&quot;evil()"/></w:rPr><w:t>&lt;script&gt;evil()&lt;/script&gt;</w:t></w:r></w:p></w:body></w:document>"#
    );
    for e in [read(Format::Html, page.as_bytes()).unwrap(), read(Format::Docx, &word(office.as_bytes())).unwrap()] {
        assert!(!e.units.is_empty() && (e.preview.contains("color:red") || !e.preview.contains("<style")));
        let p = e.preview.to_lowercase();
        for bad in ["<script", "onload", "onerror", "onclick", "javascript:", "url(", "@import", "<iframe", "<object", "<base", "http-equiv", "<svg", "action="] {
            assert!(!p.contains(bad), "{bad} in {p}");
        }
    }
}

/// Small numbers that look random but are the same in every run.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
}

/// Cut off at many places and with bytes changed: an error is fine, a panic is not.
#[test]
fn damaged_files_are_refused_politely() {
    let mut dice = Dice(0x2545_f491_4f6c_dd1d);
    let mut all: Vec<(Format, Vec<u8>)> = vec![
        (Format::Html, b"<html lang=en><p>Save <b>your</b> work.<ul><li>One<li>Two</ul><!-- x -->".to_vec()),
        (Format::Json, br#"{"a":"Save {n} files","b":["One","T\u00e9"],"c":{"d":null}}"#.to_vec()),
        (Format::Po, b"msgid \"\"\nmsgstr \"Language: fr\\n\"\n\n#, fuzzy\nmsgctxt \"m\"\nmsgid \"One %d\"\nmsgid_plural \"Many %d\"\nmsgstr[0] \"\"\nmsgstr[1] \"\"\n".to_vec()),
        (Format::Srt, b"1\n00:00:01,000 --> 00:00:02,000\n<i>Hello</i>\n\n2\n00:00:03,000 --> 00:00:04,000\nBye\n".to_vec()),
        (Format::Txt, "One.\r\n\r\nTwo é.".into()),
        (Format::Xliff, br#"<xliff version="1.2"><file source-language="en" target-language="fr"><body><trans-unit id="1"><source>Hi <g id="1">you</g></source><target state="new">Oui</target></trans-unit></body></file></xliff>"#.to_vec()),
        (Format::Xliff2, br#"<xliff xmlns="urn:oasis:names:tc:xliff:document:2.0" version="2.0" srcLang="en" trgLang="fr"><file id="f"><unit id="1"><segment><source>Hi <pc id="1">you</pc></source></segment></unit></file></xliff>"#.to_vec()),
    ];
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../sample")).unwrap().flatten() {
        let name = f.file_name().to_string_lossy().into_owned();
        let b = std::fs::read(f.path()).unwrap();
        if let (false, Ok(k)) = (name.ends_with(".json"), Format::detect(&name, &b)) {
            all.push((k, b));
        }
    }
    let mut seen = 0;
    let mut try_it = |k: Format, b: &[u8]| {
        seen += 1;
        read(k, b);
        formats::language(k, b);
    };
    for (k, b) in &all {
        for i in 0..150 {
            try_it(*k, &b[..dice.roll(b.len())]);
            let mut c = b.clone();
            for _ in 0..=i % 6 {
                let (at, any) = (dice.roll(c.len()), dice.roll(256) as u8);
                c[at] = [b'<', b'>', b'"', b'&', 0, 0xff, b'{', b'\n', any][dice.roll(9)];
            }
            try_it(*k, &c);
        }
        // Damage inside a sound package reaches further than a damaged package.
        if matches!(k, Format::Docx | Format::Xlsx | Format::Pptx) {
            let mut p = formats::zipped::Package::open(b, "Office").unwrap();
            let parts: Vec<(String, Vec<u8>)> = p.names().into_iter().filter_map(|n| p.bytes(&n).unwrap().map(|b| (n, b))).collect();
            for _ in 0..200 {
                let mut p = parts.clone();
                let part = dice.roll(p.len());
                if p[part].1.is_empty() {
                    continue;
                }
                for _ in 0..3 {
                    let at = dice.roll(p[part].1.len());
                    p[part].1[at] = b"<>\"&9-/"[dice.roll(7)];
                }
                let list: Vec<(&str, &[u8])> = p.iter().map(|(n, v)| (n.as_str(), v.as_slice())).collect();
                try_it(*k, &package(&list));
            }
        }
    }
    assert!(seen > 2_000, "{seen}");
}
