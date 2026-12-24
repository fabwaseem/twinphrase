// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! The Windows spell checker. Its objects stay on one thread, which answers questions.
use super::SystemSpeller;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use windows::Win32::Foundation::S_OK;
use windows::Win32::Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IEnumString};
use windows::core::{HSTRING, PWSTR, Result};

enum Ask {
    Languages(Sender<Vec<String>>),
    Check(String, String, Sender<Vec<(usize, usize)>>),
    Suggest(String, String, Sender<Vec<String>>),
}

#[derive(Default)]
pub struct WindowsSpeller(Mutex<Option<Sender<Ask>>>);

struct Desk {
    factory: ISpellCheckerFactory,
    open: HashMap<String, Option<ISpellChecker>>,
}
fn strings(list: &IEnumString) -> Vec<String> {
    let mut out = vec![];
    loop {
        let mut one = [PWSTR::null()];
        // SAFETY: `one` has room for the single string asked for, and Windows hands over
        // its memory, which is freed once and only after it was copied.
        unsafe {
            if list.Next(&mut one, None) != S_OK || one[0].is_null() {
                return out;
            }
            out.push(one[0].to_string().unwrap_or_default());
            CoTaskMemFree(Some(one[0].0.cast()));
        }
    }
}
impl Desk {
    fn new() -> Result<Self> {
        // SAFETY: plain COM calls on a thread that only this file uses.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            Ok(Self { factory: CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER)?, open: HashMap::new() })
        }
    }
    fn languages(&self) -> Vec<String> {
        // SAFETY: the factory is alive as long as `self`.
        unsafe { self.factory.SupportedLanguages() }.map(|l| strings(&l)).unwrap_or_default()
    }
    fn checker(&mut self, lang: &str) -> Option<&ISpellChecker> {
        let f = &self.factory;
        self.open
            .entry(lang.to_string())
            // SAFETY: as above; a language that is not installed gives an error, not a crash.
            .or_insert_with(|| unsafe { f.CreateSpellChecker(&HSTRING::from(lang)) }.ok())
            .as_ref()
    }
    fn check(&mut self, lang: &str, text: &str) -> Vec<(usize, usize)> {
        let mut out = vec![];
        let Some(c) = self.checker(lang) else { return out };
        // SAFETY: the interfaces are owned by this loop and the text outlives the call.
        unsafe {
            let Ok(list) = c.Check(&HSTRING::from(text)) else { return out };
            let mut e = None;
            while list.Next(&mut e) == S_OK {
                let Some(x) = e.take() else { break };
                if let (Ok(a), Ok(n)) = (x.StartIndex(), x.Length()) {
                    out.push((a as usize, (a + n) as usize));
                }
            }
        }
        out
    }
    fn suggest(&mut self, lang: &str, word: &str) -> Vec<String> {
        let Some(c) = self.checker(lang) else { return vec![] };
        // SAFETY: as above.
        let mut l = unsafe { c.Suggest(&HSTRING::from(word)) }.map(|l| strings(&l)).unwrap_or_default();
        l.retain(|s| s != word);
        l
    }
}

impl WindowsSpeller {
    fn ask<T>(&self, make: impl FnOnce(Sender<T>) -> Ask) -> Option<T> {
        let mut slot = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let desk = slot.get_or_insert_with(|| {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let Ok(mut d) = Desk::new() else { return };
                for a in rx {
                    match a {
                        Ask::Languages(r) => drop(r.send(d.languages())),
                        Ask::Check(l, t, r) => drop(r.send(d.check(&l, &t))),
                        Ask::Suggest(l, w, r) => drop(r.send(d.suggest(&l, &w))),
                    }
                }
            });
            tx
        });
        let (tx, rx) = channel();
        let sent = desk.send(make(tx));
        if sent.is_err() {
            *slot = None; // a new thread next time
            return None;
        }
        drop(slot);
        rx.recv_timeout(std::time::Duration::from_secs(5)).ok()
    }
}
impl SystemSpeller for WindowsSpeller {
    fn languages(&self) -> Vec<String> {
        self.ask(Ask::Languages).unwrap_or_default()
    }
    fn check(&self, lang: &str, text: &str) -> Vec<(usize, usize)> {
        self.ask(|r| Ask::Check(lang.into(), text.into(), r)).unwrap_or_default()
    }
    fn suggest(&self, lang: &str, word: &str) -> Vec<String> {
        self.ask(|r| Ask::Suggest(lang.into(), word.into(), r)).unwrap_or_default()
    }
}
