// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Cutting paragraphs into sentences.
use crate::inline::{Inline, Seg, plain, split_at, trim, byte_to_utf16};

/// One sentence with the white space that was around it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sentence {
    pub pre: String,
    pub body: Seg,
    pub post: String,
}

const COMMON: &str = "etc vs approx dept est fig figs no nos vol vols pp ed eds inc ltd corp co jr sr st dr prof mr mrs ms";
fn abbreviations(lang: &str) -> &'static str {
    match lang {
        "en" => "mr mrs ms messrs dr prof rev hon gen col capt lt sgt gov sen rep pres jan feb mar apr jun jul aug sep sept oct nov dec e.g i.e cf ca al viz min max tel ext ave blvd rd a.m p.m u.s u.k",
        "de" => "z.b d.h u.a o.ä u.ä bzw ca evtl ggf inkl exkl nr str tel abs art aufl bd bspw dipl.-ing dr.-ing geb gem hrsg i.d.r i.v.m m.e max min mind mio mrd o.g s.o s.u sog std stk u.u usw vgl v.a z.t z.zt jan feb mär apr aug sept okt nov dez hr fr",
        "fr" => "m mm mme mlle mlles dr pr p.ex env chap éd n° tél janv févr avr juil sept oct nov déc art bd cf c.-à-d",
        "es" => "sr sra srta sres dr dra d dña prof ud uds vd vds p.ej pág págs núm tel av avda c art cía ee.uu ene feb mar abr jun jul ago sept oct nov dic",
        "it" => "sig sigg sig.ra sig.na dott dott.ssa prof ing avv arch geom pag pagg es ecc tel art cfr n s.p.a s.r.l gen feb mar apr mag giu lug ago set ott nov dic",
        "pt" => "sr sra dr dra prof profa exa av pág págs tel art ex núm n.º jan fev mar abr jun jul ago set out nov dez ltda",
        "nl" => "dhr mevr mw dr prof ing ir bijv d.w.z enz evt incl excl m.b.t o.a t.a.v t.o.v z.g.a.n blz nr tel ca jan feb mrt apr jun jul aug sep okt nov dec",
        "pl" => "np itp itd tzw tj m.in ul al pl dr hab inż mgr prof ks św godz min tel nr str r w ok wg zob por",
        "ru" => "г гг т.е т.д т.п т.к ул д кв стр рис табл см им проф акад руб коп тыс млн млрд тел",
        "sv" => "t.ex bl.a dvs d.v.s osv o.s.v m.m m.fl s.k resp ca kl nr tel",
        "da" | "no" | "nb" => "f.eks bl.a dvs osv mv m.m m.fl ca kl nr tlf",
        "cs" | "sk" => "např tj tzv atd apod č str ul tel mj resp ing mgr dr",
        _ => "",
    }
}

fn closing(c: char) -> bool {
    "\"'”’»›)]}“‘«‹」』）】》〉".contains(c)
}
fn opening(c: char) -> bool {
    "\"'“‘«‹([{¿¡„‚「『（【《〈-–—•".contains(c)
}

/// Byte positions after which a new sentence starts. White space belongs to the sentence before.
fn breaks(s: &str, lang: &str, extra: &[String]) -> Vec<usize> {
    let known = abbreviations(lang);
    let chars: Vec<(usize, char)> = s.char_indices().collect();
    let mut out = vec![];
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        let wide = "。！？｡".contains(c);
        let danda = "।॥۔؟።".contains(c);
        if !(wide || danda || ".!?…".contains(c)) {
            i += 1;
            continue;
        }
        let stop = i;
        let mut j = i + 1;
        while j < chars.len() && ("。！？｡.!?…؟".contains(chars[j].1) || closing(chars[j].1)) {
            j += 1;
        }
        let mut k = j;
        while k < chars.len() && chars[k].1.is_whitespace() {
            k += 1;
        }
        i = j.max(stop + 1);
        if k >= chars.len() {
            break;
        }
        if wide {
            out.push(chars[k].0);
            continue;
        }
        if k == j {
            continue;
        }
        // The next sentence must look like one.
        let next = chars[k..].iter().map(|c| c.1).find(|c| !opening(*c) && !c.is_whitespace());
        let Some(next) = next else { continue };
        if next.is_lowercase() && !danda {
            continue;
        }
        if c == '.' && j == stop + 1 {
            let from = chars[..stop].iter().rposition(|c| c.1.is_whitespace() || (opening(c.1) && c.1 != '-')).map_or(0, |p| p + 1);
            let word: String = chars[from..stop].iter().map(|c| c.1).collect::<String>().to_lowercase();
            let mut letters = word.chars();
            let single = matches!((letters.next(), letters.next()), (Some(a), None) if a.is_alphabetic());
            let listed = known.split(' ').chain(COMMON.split(' ')).any(|a| a == word) || extra.iter().any(|a| a.trim_end_matches('.').to_lowercase() == word);
            // "No. 5" and "3. Oktober" go on; "in 2024. The" does not.
            let ordinal = word.chars().all(|c| c.is_ascii_digit()) && (word.len() <= 2 || from == 0) && matches!(lang, "de" | "da" | "no" | "nb" | "cs" | "sk" | "pl" | "hu" | "fi" | "et" | "hr" | "sl" | "sr" | "tr");
            let list_number = from == 0 && word.chars().all(|c| c.is_ascii_digit());
            if !word.is_empty() && (single || listed || ordinal || list_number) {
                continue;
            }
        }
        out.push(chars[k].0);
    }
    out
}

pub fn split(seg: &[Inline], lang: &str, extra: &[String]) -> Vec<Sentence> {
    let whole = plain(seg);
    let mut rest: Seg = seg.to_vec();
    let mut parts = vec![];
    let mut done = 0;
    for b in breaks(&whole, primary(lang), extra) {
        let at = byte_to_utf16(&whole[done..], b - done);
        let (a, r) = split_at(&rest, at);
        parts.push(a);
        rest = r;
        done = b;
    }
    parts.push(rest);
    // A part without words joins the one before it.
    let mut merged: Vec<Seg> = vec![];
    for p in parts {
        let wordless = !crate::inline::has_letters(&p);
        match merged.last_mut() {
            Some(m) if wordless => m.extend(p),
            _ => merged.push(p),
        }
    }
    merged.into_iter().map(|p| { let (pre, body, post) = trim(p); Sentence { pre, body, post } }).collect()
}

/// `pt-BR` becomes `pt`.
pub fn primary(lang: &str) -> &str {
    lang.split(['-', '_']).next().unwrap_or(lang)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inline::{Kind, text, tidy};
    fn cut(s: &str, lang: &str) -> Vec<String> {
        split(&text(s), lang, &["Abk".into()]).into_iter().map(|p| plain(&p.body)).collect()
    }
    #[test]
    fn sentences() {
        assert_eq!(cut("Dr. Smith paid $3.50. He left at 5 p.m. on Monday! \"Why?\" she asked. No. 5 is e.g. here.", "en").len(), 4);
        assert_eq!(cut("Am 3. Oktober kam z. B. Herr Dr. Weiß. Danach ging er.", "de").len(), 2);
        assert_eq!(cut("これは文です。次の文です！「はい。」終わり", "ja"), ["これは文です。", "次の文です！", "「はい。」", "終わり"]);
        assert_eq!(cut("هل هذا سؤال؟ نعم.", "ar").len(), 2);
        assert_eq!(cut("यह एक वाक्य है। यह दूसरा है।", "hi").len(), 2);
        assert_eq!(cut("Siehe Abk. Hier.", "de").len(), 1);
        assert_eq!(cut("Wait... what? OK", "en").len(), 2);
        assert_eq!(cut("1. Open the door", "en").len(), 1);
        assert_eq!(cut("version 2.0.1 Released", "en").len(), 1);
    }
    #[test]
    fn nothing_is_lost() {
        use Inline::*;
        let s = vec![Text("  One. ".into()), Tag(1, Kind::Open), Text("Two.".into()), Tag(1, Kind::Close), Text("  Three. ".into()), Tag(2, Kind::Single), Text(" !".into())];
        let parts = split(&s, "en", &[]);
        assert_eq!(parts.len(), 3);
        let mut all: Seg = vec![];
        for p in parts {
            all.push(Text(p.pre));
            all.extend(p.body);
            all.push(Text(p.post));
        }
        assert_eq!(tidy(all), s);
    }
}
