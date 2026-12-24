// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Drives the services as the commands do, with a data folder of its own.
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use twinphrase_engine::inline::{Inline, Seg, plain};
use twinphrase_lib::db;
use twinphrase_lib::service::memory::Fill;
use twinphrase_lib::service::projects::{Draft, UsedMemory};
use twinphrase_lib::service::segments::{self, Bulk, CONFIRMED, DRAFT, NEW, Save};
use twinphrase_lib::service::{App, Job, analysis, backup, checks, files, memory, mt, pairing, projects, review, revision, sample, termbase};

/// A folder that goes away with the test.
struct Box_(PathBuf);
impl Drop for Box_ {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn folder() -> Box_ {
    static N: AtomicU32 = AtomicU32::new(0);
    let d = std::env::temp_dir().join(format!("twinphrase-test-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    Box_(d)
}
fn open(f: &Box_) -> App {
    App::open(f.0.clone(), "Twinphrase (tests)").unwrap()
}
fn draft(app: &App, name: &str) -> Draft {
    let m = memory::create(app, &format!("{name} memory"), "en-GB", "de-DE").unwrap();
    let t = termbase::create(app, &format!("{name} terms"), "en-GB", "de-DE").unwrap();
    Draft { name: name.into(), client: "Client".into(), src: "en-GB".into(), tgt: "de-DE".into(), due: None, mt: false, memories: vec![UsedMemory { id: m, writes: true, penalty: 0 }], termbases: vec![t] }
}
fn save(app: &App, id: i64, text: &str, confirm: bool) -> segments::Outcome {
    segments::save(app, Save { id, target: vec![Inline::Text(text.into())], origin: None, score: None, confirm }).unwrap()
}
fn all(app: &App, file: i64) -> Vec<segments::Segment> {
    segments::load(app, file).unwrap().segments
}
const TEXT: &str = "Press the red button. Wait 10 seconds.\n\nPress the red button.\n\nWait 25 seconds.\n";

#[test]
fn write_confirm_reuse_and_undo() {
    let dir = folder();
    let app = open(&dir);
    let d = draft(&app, "First");
    let p = projects::create(&app, &d, false).unwrap();
    let f = files::add_bytes(&app, p, "note.txt", "", TEXT.as_bytes()).unwrap();
    let s = all(&app, f);
    assert_eq!(s.iter().map(|x| plain(&x.source)).collect::<Vec<_>>(), ["Press the red button.", "Wait 10 seconds.", "Press the red button.", "Wait 25 seconds."]);

    // Confirming fills the same sentence elsewhere as a draft, and the memory learns it.
    save(&app, s[0].id, "Drücken Sie die rote Taste.", true);
    let now = all(&app, f);
    assert_eq!((now[0].status, now[2].status, now[2].origin.as_str()), (CONFIRMED, DRAFT, "same"));
    save(&app, s[1].id, "Warten Sie 10 Sekunden.", true);
    let m = memory::matches(&app, s[3].id).unwrap();
    assert_eq!(plain(&m[0].target), "Warten Sie 25 Sekunden.", "the number is adjusted");
    assert!(m[0].numbers && m[0].score < 100);

    // Undo takes back the segment, its copies and the memory unit in one step.
    segments::undo(&app, p, false).unwrap();
    segments::undo(&app, p, false).unwrap();
    assert!(all(&app, f).iter().all(|x| x.status == NEW));
    assert!(memory::matches(&app, s[2].id).unwrap().is_empty());
    segments::undo(&app, p, true).unwrap();
    assert_eq!(all(&app, f)[2].status, DRAFT);
    assert_eq!(memory::matches(&app, s[2].id).unwrap()[0].score, 100);

    // The export has the translation where the source was, and the layout untouched.
    save(&app, s[1].id, "Warten Sie 10 Sekunden.", true);
    let (bytes, info) = files::build(&app, f).unwrap();
    assert_eq!(String::from_utf8(bytes).unwrap(), "Drücken Sie die rote Taste. Warten Sie 10 Sekunden.\n\nDrücken Sie die rote Taste.\n\nWait 25 seconds.\n");
    assert_eq!((info.untranslated, info.drafts), (1, 1));
}

#[test]
fn data_of_an_older_version_is_brought_along() {
    let dir = folder();
    let path = dir.0.join("twinphrase.db");
    let file = {
        let app = open(&dir);
        let p = projects::create(&app, &draft(&app, "Old"), false).unwrap();
        let f = files::add_bytes(&app, p, "note.txt", "", TEXT.as_bytes()).unwrap();
        save(&app, all(&app, f)[0].id, "Drücken Sie die rote Taste.", true);
        f
    };
    // As the first version left it.
    let c = rusqlite::Connection::open(&path).unwrap();
    c.execute_batch("PRAGMA foreign_keys=OFF; DROP TABLE was; DROP INDEX file_newer; ALTER TABLE file DROP COLUMN newer; PRAGMA user_version=1;").unwrap();
    drop(c);
    let app = open(&dir);
    assert_eq!(all(&app, file)[0].status, CONFIRMED);
    let new = dir.0.join("note 2.txt");
    std::fs::write(&new, TEXT.replace("red", "green")).unwrap();
    app.files.add(&new);
    revision::compare(&app, file, &new, &Job::quiet()).unwrap();
    assert!(dir.0.join("before-update.db").exists());
    drop(app);

    // Data from the future is left alone, and a damaged file is reported.
    let c = rusqlite::Connection::open(&path).unwrap();
    c.pragma_update(None, "user_version", 99).unwrap();
    drop(c);
    let Err(e) = App::open(dir.0.clone(), "Twinphrase (tests)") else { panic!("opened data of a newer version") };
    assert!(e.message.contains("newer version"));
    std::fs::write(&path, vec![7u8; 40_000]).unwrap();
    let Err(e) = App::open(dir.0.clone(), "Twinphrase (tests)") else { panic!("opened a damaged file") };
    assert!(e.message.contains("damaged") && e.hint.is_some(), "{e:?}");
    assert_eq!(std::fs::read(&path).unwrap(), vec![7u8; 40_000], "the damaged file is not touched");
}

#[test]
fn split_join_find_and_bulk() {
    let dir = folder();
    let app = open(&dir);
    let d = draft(&app, "Second");
    let p = projects::create(&app, &d, false).unwrap();
    let f = files::add_bytes(&app, p, "note.txt", "", TEXT.as_bytes()).unwrap();
    let s = all(&app, f);
    segments::join(&app, s[0].id).unwrap();
    let j = all(&app, f);
    assert_eq!((j.len(), plain(&j[0].source)), (3, "Press the red button. Wait 10 seconds.".into()));
    segments::split(&app, j[0].id, 6, None).unwrap();
    let c = all(&app, f);
    assert_eq!((plain(&c[0].source), plain(&c[1].source)), ("Press".into(), "the red button. Wait 10 seconds.".into()));
    // Whatever the segments look like, the file is put together from the same text.
    segments::bulk(&app, c.iter().map(|x| x.id).collect(), Bulk::CopySource).unwrap();
    assert_eq!(files::build(&app, f).unwrap().0, TEXT.as_bytes());
    segments::undo(&app, p, false).unwrap();
    segments::undo(&app, p, false).unwrap();
    segments::undo(&app, p, false).unwrap();
    assert_eq!(all(&app, f).iter().map(|x| plain(&x.source)).collect::<Vec<_>>(), s.iter().map(|x| plain(&x.source)).collect::<Vec<_>>());
    // A join across paragraphs would tear the file apart.
    assert!(segments::join(&app, all(&app, f)[1].id).is_err());
}

#[test]
fn fill_count_check_and_backup() {
    let (dir, out) = (folder(), folder());
    let app = open(&dir);
    let d = draft(&app, "Third");
    let p = projects::create(&app, &d, false).unwrap();
    memory::add_plain(&app, d.memories[0].id, &[("Press the red button.".into(), "Drücken Sie die rote Taste.".into()), ("Wait 11 seconds.".into(), "Warten Sie 11 Sekunden.".into())]).unwrap();
    let f = files::add_bytes(&app, p, "note.txt", "", TEXT.as_bytes()).unwrap();

    let counts = analysis::run(&app, p, &Job::quiet()).unwrap();
    let bands: Vec<i64> = counts[0].bands.iter().map(|b| b.words as i64).collect();
    assert_eq!(bands.iter().sum::<i64>(), 14, "{bands:?}");
    assert_eq!(bands[1] + bands[0] + bands[2], 8, "exact and repeated: {bands:?}");
    analysis::export(&app, p, &out.0.join("quote.csv"), &counts).unwrap();
    analysis::export(&app, p, &out.0.join("quote.html"), &counts).unwrap();

    let (r, left) = memory::fill(&app, p, None, &Fill { least: 75, confirm_exact: true, replace_drafts: false, mt: false }, &Job::quiet()).unwrap();
    assert_eq!((r.from_memory, left.len()), (4, 0));
    let s = all(&app, f);
    assert_eq!((s[0].status, s[1].status), (CONFIRMED, DRAFT));

    // A wrong number is found, can be ignored, and is found again when it changes.
    save(&app, s[1].id, "Warten Sie 12 Sekunden", false);
    let wrong = checks::run(&app, p, None, &Job::quiet()).unwrap();
    let mine: Vec<_> = wrong.findings.iter().filter(|x| x.segment == s[1].id).collect();
    assert!(mine.len() >= 2, "number and full stop: {mine:?}");
    checks::ignore(&app, s[1].id, &mine[0].message, true).unwrap();
    assert!(checks::run(&app, p, None, &Job::quiet()).unwrap().findings.iter().any(|x| x.ignored));
    assert!(checks::export(&app, p, &out.0.join("checks.csv")).unwrap() >= 2);

    // Everything goes into one file and comes back from it.
    let zip = out.0.join("all.zip");
    let mut set = app.settings().unwrap();
    set.mt_on = true;
    app.save_settings(&set).unwrap();
    backup::export(&app, &zip).unwrap();
    projects::delete(&app, p).unwrap();
    assert!(projects::list(&app).unwrap().is_empty());
    backup::restore(&app, &zip).unwrap();
    drop(app);
    backup::finish_restore(&dir.0).unwrap();
    let app = open(&dir);
    assert!(!app.settings().unwrap().mt_on, "a backup does not switch on machine translation");
    assert_eq!(projects::list(&app).unwrap()[0].name, "Third");
    assert_eq!(all(&app, f).len(), 4);
    std::fs::write(&zip, b"not a backup").unwrap();
    assert!(backup::restore(&app, &zip).is_err());
}

#[test]
fn exchange_with_other_programs() {
    let (dir, out) = (folder(), folder());
    let app = open(&dir);
    let d = draft(&app, "Fourth");
    let m = d.memories[0].id;
    let base = d.termbases[0];
    memory::add_plain(&app, m, &[("One & <two>".into(), "Eins & <zwei>".into()), ("Three".into(), "Drei".into())]).unwrap();
    let tmx = out.0.join("m.tmx");
    assert_eq!(memory::export(&app, m, &tmx, &Job::quiet()).unwrap(), 2);
    let other = memory::create(&app, "Other", "en-US", "de-DE").unwrap();
    let r = memory::import(&app, other, &tmx, &Job::quiet()).unwrap();
    assert_eq!((r.added, r.known), (2, 0));
    assert_eq!(memory::import(&app, other, &tmx, &Job::quiet()).unwrap().added, 0);
    let hits = memory::search(&app, &[other], "zwei", "both", 0, 10).unwrap();
    assert_eq!(plain(&hits[0].source), "One & <two>");

    let csv = out.0.join("t.csv");
    std::fs::write(&csv, "en-GB;de-DE;forbidden\nbutton;Taste;Knopf\nvalve;Ventil;\n").unwrap();
    termbase::import(&app, base, &csv).unwrap();
    let tbx = out.0.join("t.tbx");
    assert_eq!(termbase::export(&app, base, &tbx).unwrap(), 2);
    let again = termbase::create(&app, "Again", "en-GB", "de-DE").unwrap();
    assert_eq!(termbase::import(&app, again, &tbx).unwrap().added, 2);
    let p = projects::create(&app, &d, false).unwrap();
    let src: Seg = vec![Inline::Text("Press the button.".into())];
    let links = termbase::links(&app, p, &src, &vec![Inline::Text("Drücken Sie die Taste.".into())]).unwrap();
    assert!(links.iter().any(|l| l.kind == "term" && l.source == Some((10, 16)) && l.target == Some((16, 21))), "{links:?}");
}

#[test]
fn many_projects_and_old_licence_data() {
    let dir = folder();
    let app = open(&dir);
    // Written by versions that were sold. It means nothing now.
    db::set_setting(&app.db(), "licence", Some("TP1.old.key")).unwrap();
    db::set_setting(&app.db(), "trial", Some("1")).unwrap();
    let d = draft(&app, "One");
    let p = projects::create(&app, &d, false).unwrap();
    let many: Vec<(String, String)> = (0..5000).map(|i| (format!("Sentence number {i} here"), format!("Satz {i}"))).collect();
    memory::add_plain(&app, d.memories[0].id, &many).unwrap();
    let f = files::add_bytes(&app, p, "note.txt", "", TEXT.as_bytes()).unwrap();
    projects::archive(&app, p, true).unwrap();
    projects::create(&app, &Draft { name: "Two".into(), ..d }, false).unwrap();
    projects::archive(&app, p, false).unwrap();
    save(&app, all(&app, f)[1].id, "Warten Sie 10 Sekunden.", true);
    let c = app.read();
    assert_eq!(c.query_row("SELECT COUNT(*) FROM entry", [], |r| r.get::<_, i64>(0)).unwrap(), 5001);
}

#[test]
fn the_sample_shows_every_strength() {
    let dir = folder();
    let app = open(&dir);
    let p = projects::get(&app, sample::create(&app).unwrap()).unwrap();
    assert!(p.sample && p.files.len() == 4);
    let docx = &p.files[0];
    assert!(docx.confirmed > 0 && docx.drafts > 0 && docx.segments > docx.confirmed + docx.drafts, "{docx:?}");
    let kinds: Vec<_> = checks::run(&app, p.id, None, &Job::quiet()).unwrap().findings.into_iter().map(|f| serde_json::to_string(&f.check).unwrap()).collect();
    for k in ["\"numbers\"", "\"forbidden\""] {
        assert!(kinds.iter().any(|x| x == k), "{kinds:?}");
    }
    for f in &p.files {
        assert!(!files::build(&app, f.id).unwrap().0.is_empty());
        files::preview(&app, f.id).unwrap();
    }
    // It does not take the place of the free project.
    projects::create(&app, &draft(&app, "Mine"), false).unwrap();
}

fn kinds(x: &revision::Comparison) -> [usize; 6] {
    x.counts.map(|c| c.segments)
}
#[test]
fn a_new_version_keeps_what_still_holds() {
    let (dir, out) = (folder(), folder());
    let app = open(&dir);
    let d = draft(&app, "Update");
    let p = projects::create(&app, &d, false).unwrap();
    let v1 = "<h1>Pump</h1><p>Switch off the <b>pump</b>. Wait 10 minutes.</p><p>Remove the cover. Clean the filter with warm water.</p><p>Call us at any time.</p><p>Thank you.</p>";
    let v2 = "<h1>Pump</h1><p>Thank you.</p><p>Switch off the <b>pump</b>. Wait 15 minutes.</p><p>Wear gloves and glasses at all times.</p><p>Remove the cover. Clean the filter with warm water.</p><p>Tighten the <i>screws</i>.</p>";
    let f = files::add_bytes(&app, p, "guide.html", "", v1.as_bytes()).unwrap();
    // The translator joined two sentences by hand and left a comment.
    let s = all(&app, f);
    let cover = s.iter().find(|x| plain(&x.source) == "Remove the cover.").unwrap().id;
    segments::join(&app, cover).unwrap();
    segments::comment(&app, cover, "Ask about the filter").unwrap();
    for s in all(&app, f) {
        let t = match plain(&s.source).as_str() {
            "Switch off the pump." => r#"["Schalten Sie die ",[1,"o"],"Pumpe",[1,"c"]," aus."]"#.into(),
            "Wait 10 minutes." => r#"["Warten Sie 10 Minuten."]"#.to_string(),
            x => serde_json::to_string(&vec![format!("DE {x}")]).unwrap(),
        };
        segments::save(&app, Save { id: s.id, target: serde_json::from_str(&t).unwrap(), origin: None, score: None, confirm: true }).unwrap();
    }
    let path = out.0.join("guide v2.html");
    std::fs::write(&path, v2).unwrap();
    let x = revision::compare(&app, f, &path, &Job::quiet()).unwrap();
    assert_eq!(kinds(&x), [3, 1, 0, 1, 2, 1], "{:#?}", x.rows);
    assert_eq!(x.bands.iter().map(|b| b.words).sum::<usize>(), 29);
    assert_eq!(all(&app, f).len(), 6, "comparing changes nothing");
    revision::report(&app, f, &path, &out.0.join("changes.html"), true, &Job::quiet()).unwrap();
    let html = std::fs::read_to_string(out.0.join("changes.html")).unwrap();
    assert!(html.contains("<ins>15</ins>") && html.contains("<del>10</del>"), "{html}");

    let g = revision::apply(&app, f, &path).unwrap();
    let now = all(&app, g);
    let by = |t: &str| now.iter().find(|s| plain(&s.source) == t).unwrap_or_else(|| panic!("{t}"));
    let joined = by("Remove the cover. Clean the filter with warm water.");
    assert_eq!((joined.status, joined.comment.as_str()), (CONFIRMED, "Ask about the filter"));
    assert_eq!(serde_json::to_string(&by("Switch off the pump.").target).unwrap(), r#"["Schalten Sie die ",[1,"o"],"Pumpe",[1,"c"]," aus."]"#);
    let wait = by("Wait 15 minutes.");
    assert_eq!((plain(&wait.target).as_str(), wait.status, wait.origin.as_str()), ("Warten Sie 15 Minuten.", DRAFT, "rev"));
    assert_eq!(by("Tighten the screws.").status, NEW);
    let l = projects::get(&app, p).unwrap();
    assert!(l.files.len() == 1 && l.files[0].updated && l.files[0].name == "guide v2.html");
    let was = segments::load(&app, g).unwrap().was;
    assert_eq!(was[&wait.id].diff.len(), 4);
    let text = String::from_utf8(files::build(&app, g).unwrap().0).unwrap();
    assert!(text.contains("Warten Sie 15 Minuten.") && text.contains("Tighten the <i>screws</i>"), "{text}");
    // The version before can come back with everything in it.
    assert!(revision::apply(&app, f, &path).is_err());
    assert_eq!(revision::revert(&app, g).unwrap(), f);
    assert!(all(&app, f).iter().all(|s| s.status == CONFIRMED));
    assert!(revision::revert(&app, f).is_err());
}

#[test]
fn corrections_come_back() {
    let (dir, out) = (folder(), folder());
    let app = open(&dir);
    let d = draft(&app, "Review");
    let p = projects::create(&app, &d, false).unwrap();
    let f = files::add_bytes(&app, p, "guide.html", "", b"<h1>Pump</h1><p>Switch off the <b>pump</b>. Wait 10 minutes.</p><p>Call us.</p>").unwrap();
    for (s, t) in all(&app, f).into_iter().zip([r#"["Pumpe"]"#, r#"["Schalten Sie die ",[1,"o"],"Pumpe",[1,"c"]," aus."]"#, r#"["Warten Sie 10 Minuten."]"#, r#"["Rufen Sie uns an."]"#]) {
        segments::save(&app, Save { id: s.id, target: serde_json::from_str(t).unwrap(), origin: None, score: None, confirm: true }).unwrap();
    }
    let sent = String::from_utf8(files::build(&app, f).unwrap().0).unwrap();
    let path = out.0.join("back.html");
    std::fs::write(&path, &sent).unwrap();
    assert!(review::compare(&app, f, &path).unwrap().list.is_empty());
    std::fs::write(&path, sent.replace(">Pumpe</b> aus.", ">Wasserpumpe</b> vollständig aus.").replace("Rufen Sie uns an.", "Unser Service hilft gern.").replace("</h1>", "</h1><p>Noch ein Absatz.</p>")).unwrap();
    let r = review::compare(&app, f, &path).unwrap();
    assert_eq!(r.list.iter().map(|c| c.number).collect::<Vec<_>>(), [2, 4], "{r:#?}");
    assert_eq!(serde_json::to_string(&r.list[0].after).unwrap(), r#"["Schalten Sie die ",[1,"o"],"Wasserpumpe",[1,"c"]," vollständig aus."]"#);
    assert_eq!(r.extra, ["Noch ein Absatz."]);
    let take = r.list.iter().map(|c| review::Accepted { segment: c.segment, target: c.after.clone() }).collect();
    assert_eq!(review::apply(&app, f, take).unwrap().changed.len(), 2);
    assert_eq!(all(&app, f)[3].origin, "review");
    // The memory learned the new wording, and forgets it again with undo.
    let word = || plain(&memory::matches(&app, all(&app, f)[3].id).unwrap()[0].target);
    assert_eq!(word(), "Unser Service hilft gern.");
    segments::undo(&app, p, false).unwrap();
    assert_eq!(word(), "Rufen Sie uns an.");
    std::fs::write(&path, "<p>Something else entirely, about whales.</p><p>And dolphins.</p><p>And the sea.</p><p>And more</p><p>And more fish</p><p>And birds</p>").unwrap();
    assert!(review::compare(&app, f, &path).is_err());
}

#[test]
fn translated_documents_become_drafts_or_memory() {
    let (dir, out) = (folder(), folder());
    let app = open(&dir);
    let d = draft(&app, "Pairs");
    let p = projects::create(&app, &d, false).unwrap();
    let (a, b) = (out.0.join("en.html"), out.0.join("de.html"));
    std::fs::write(&a, "<h1>Quick start</h1><p>Press the <b>button</b> for 3 seconds. The light turns green.</p><p>Do not open the housing.</p><p>Service: 0800 123</p>").unwrap();
    std::fs::write(&b, "<h1>Schnellstart</h1><p>Drücken Sie die <b>Taste</b> 3 Sekunden lang. Das Licht wird grün.</p><p>Service: 0800 123</p>").unwrap();
    let r = pairing::read(&a, Some(&b), "en-GB", "de-DE").unwrap();
    assert_eq!(r.iter().map(|p| plain(&p.source)).collect::<Vec<_>>(), ["Quick start", "Press the button for 3 seconds.", "The light turns green.", "Service: 0800 123"], "{r:#?}");
    assert!(r[1].sure && !r[3].sure);
    let f = files::add(&app, p, &a).unwrap();
    let t = pairing::take(&app, f, &b, true).unwrap();
    assert_eq!((t.filled, t.missing), (4, 1));
    let s = all(&app, f);
    assert_eq!((s[1].status, s[1].origin.as_str()), (DRAFT, "mt"));
    assert_eq!(serde_json::to_string(&s[1].target).unwrap(), r#"["Drücken Sie die ",[1,"o"],"Taste",[1,"c"]," 3 Sekunden lang."]"#);
    assert!(memory::matches(&app, s[1].id).unwrap().is_empty(), "drafts stay out of memories");
    segments::undo(&app, p, false).unwrap();
    assert!(all(&app, f).iter().all(|s| s.status == NEW));
    let m = d.memories[0].id;
    memory::add_pairs(&app, m, r).unwrap();
    assert_eq!(plain(&memory::matches(&app, s[2].id).unwrap()[0].target), "Das Licht wird grün.");
}

/// Answers like LibreTranslate on this PC. Each request is handed to `answer`.
fn stand_in(answer: impl Fn(&str) -> (u16, String) + Send + 'static) -> String {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            let mut got = vec![];
            let mut buf = [0; 4096];
            loop {
                let n = s.read(&mut buf).unwrap_or(0);
                got.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&got);
                if let Some((head, body)) = text.split_once("\r\n\r\n") {
                    let len: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
                    if body.len() >= len {
                        let (code, body) = answer(body);
                        let _ = write!(s, "HTTP/1.1 {code} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                        break;
                    }
                }
                if n == 0 {
                    break;
                }
            }
        }
    });
    url
}

#[test]
fn machine_translation_asks_first() {
    let dir = folder();
    let app = open(&dir);
    let mut d = draft(&app, "Machine");
    let p = projects::create(&app, &d, false).unwrap();
    let f = files::add_bytes(&app, p, "page.html", "", b"<p>Press <b>Go</b> now.</p><p>Wait.</p>").unwrap();
    let s = all(&app, f);
    let run = |app: &App| tokio::runtime::Runtime::new().unwrap().block_on(mt::suggest(app, s[0].id));
    let url = stand_in(|body| {
        let v: serde_json::Value = serde_json::from_str(body).unwrap();
        let t: Vec<String> = v["q"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().replace("Press", "Drücken").replace("now", "jetzt")).collect();
        (200, serde_json::json!({ "translatedText": t }).to_string())
    });
    let mut set = app.settings().unwrap();
    set.mt_provider = "libretranslate".into();
    set.mt_url = url;
    app.save_settings(&set).unwrap();
    assert!(run(&app).is_err(), "off");
    set.mt_on = true;
    app.save_settings(&set).unwrap();
    assert!(run(&app).is_err(), "not allowed in the project");
    d.mt = true;
    projects::update(&app, p, &d).unwrap();
    let got = run(&app).unwrap();
    assert_eq!(serde_json::to_string(&got).unwrap(), r#"["Drücken ",[1,"o"],"Go",[1,"c"]," jetzt."]"#);
    let (r, left) = memory::fill(&app, p, None, &Fill { least: 75, confirm_exact: false, replace_drafts: false, mt: true }, &Job::quiet()).unwrap();
    assert_eq!(r.from_memory, 0);
    let (_, n) = tokio::runtime::Runtime::new().unwrap().block_on(mt::fill(&app, p, None, left, &Job::quiet())).unwrap();
    assert_eq!(n, 2);
    let now = all(&app, f);
    assert_eq!((now[0].status, now[0].origin.as_str()), (DRAFT, "mt"));
    // It stays marked after editing, and until somebody confirms it no memory has it.
    save(&app, s[1].id, "Warten!", false);
    assert_eq!(all(&app, f)[1].origin, "mt edited");
    assert!(memory::matches(&app, s[1].id).unwrap().is_empty());

    for (code, word) in [(403, "refused"), (429, "pause"), (500, "problem")] {
        set.mt_url = stand_in(move |_| (code, "{}".into()));
        app.save_settings(&set).unwrap();
        let e = run(&app).unwrap_err();
        assert!(e.message.contains(word), "{}", e.message);
    }
    set.mt_url = "http://example.com".into();
    app.save_settings(&set).unwrap();
    assert!(run(&app).is_err(), "plain http to another computer");
}

/// `cargo test --release -- --ignored`: the size the app promises to stay quick at.
#[test]
#[ignore = "takes a minute"]
fn half_a_million_units() {
    let dir = folder();
    let app = open(&dir);
    let d = draft(&app, "Big");
    let w = ["valve", "pump", "filter", "cover", "screw", "handle", "motor", "switch", "cable", "sensor", "display", "housing", "gasket", "lever", "spring", "bearing", "remove", "replace", "clean", "tighten", "check", "open", "close", "carefully", "slowly", "again", "before", "after", "every", "first", "second", "third"];
    let word = |n: usize| w[n % w.len()];
    let mut out = std::io::BufWriter::new(std::fs::File::create(dir.0.join("big.tmx")).unwrap());
    write!(out, r#"<?xml version="1.0"?><tmx version="1.4"><header creationtool="t" creationtoolversion="1" segtype="sentence" o-tmf="t" adminlang="en" srclang="en-GB" datatype="plaintext"/><body>"#).unwrap();
    for i in 0..500_000usize {
        let s = format!("{} the {} {} and {} the {} {} number {i}", word(i), word(i / 7), word(i / 31), word(i / 3), word(i / 101), word(i / 997));
        write!(out, "<tu><tuv xml:lang=\"en-GB\"><seg>{s}</seg></tuv><tuv xml:lang=\"de-DE\"><seg>Satz {i} {s}</seg></tuv></tu>").unwrap();
    }
    write!(out, "</body></tmx>").unwrap();
    drop(out);
    let time = |name: &str, f: &mut dyn FnMut()| {
        let t = std::time::Instant::now();
        f();
        println!("{name}: {:.0?}", t.elapsed());
        t.elapsed()
    };
    let m = d.memories[0].id;
    time("import", &mut || assert_eq!(memory::import(&app, m, &dir.0.join("big.tmx"), &Job::quiet()).unwrap().added, 500_000));
    let p = projects::create(&app, &d, false).unwrap();
    // Unit 4711 with another word at the end of its first half.
    let near = {
        let i = 4711usize;
        format!("{} the {} gearbox and {} the {} {} number {i}", word(i), word(i / 7), word(i / 3), word(i / 101), word(i / 997))
    };
    let f = files::add_bytes(&app, p, "note.txt", "", near.as_bytes()).unwrap();
    let s = all(&app, f)[0].id;
    memory::matches(&app, s).unwrap();
    let t = time("match", &mut || {
        let m = memory::matches(&app, s).unwrap();
        assert!(m.iter().any(|m| plain(&m.target).starts_with("Satz 4711 ")), "{:?}", m.iter().map(|m| (m.score, plain(&m.target))).collect::<Vec<_>>());
    });
    assert!(t.as_millis() < 300);
    for q in ["gasket", "Satz 4711", "\"pump valve\"", "nothing like this", "ca"] {
        let t = time(q, &mut || drop(memory::search(&app, &[m], q, "both", 0, 60).unwrap()));
        assert!(t.as_millis() < 1500, "{q}");
    }
    drop(app);
    let app = open(&dir);
    time("index after a restart", &mut || memory::warm(&app, p).unwrap());
}
