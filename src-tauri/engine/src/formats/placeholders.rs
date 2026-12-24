// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Variables and simple markup inside the strings of a program, such as `%s`, `{name}` and
//! `<b>`. They become tags, so they cannot be mistyped.
use super::Codes;
use crate::inline::{Inline, Kind, Seg, text};
use regex::Regex;
use std::sync::LazyLock;

#[allow(clippy::unwrap_used)]
static CODE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"</?[A-Za-z][A-Za-z0-9-]*(?:\s[^<>]*)?/?>",          // markup
        r"|\{\{[^{}]*\}\}|\$\{[^{}]+\}|#\{[^{}]+\}",          // {{name}} ${name} #{name}
        r"|\{[A-Za-z0-9_.\-]*(?::[^{}\s]*)?\}",               // {0} {name} {x:.2f}
        r"|%\([A-Za-z0-9_]+\)[-+ 0#']*\d*(?:\.\d+)?[diouxXeEfFgGcrs]", // %(name)s
        r"|%\d+\$[-+0#']*\d*(?:\.\d+)?(?:hh|h|ll|l|L|q|j|z|t)?[diouxXeEfFgGcrsp@]", // %1$s
        r"|%[-+0#']*\d*(?:\.\d+)?(?:hh|h|ll|l|L|q|j|z|t)?[diouxXeEfFgGcrsp@]\b", // %s %d %.2f
        r"|%@|\$t\([^()]*\)"
    ))
    .unwrap()
});

/// Messages with their own grammar, such as `{n, plural, one {# file} other {# files}}`, are
/// left as text, because translating them means changing that grammar.
fn has_grammar(s: &str) -> bool {
    s.contains(", plural,") || s.contains(", select,") || s.contains(", selectordinal,") || s.contains(",plural,") || s.contains(",select,")
}

pub fn read(s: &str) -> (Seg, Codes) {
    let mut codes = Codes::new();
    if has_grammar(s) {
        return (text(s), codes);
    }
    let mut out: Seg = vec![];
    let mut open: Vec<(String, u32)> = vec![];
    let mut at = 0;
    for m in CODE.find_iter(s) {
        // A percentage such as "50% off" is not a variable, and "%%" is a plain sign.
        if m.as_str().starts_with('%') && s[..m.start()].ends_with('%') {
            continue;
        }
        out.push(Inline::Text(s[at..m.start()].into()));
        at = m.end();
        let raw = m.as_str();
        let name: String = raw.trim_start_matches(['<', '/']).chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
        if raw.starts_with("</") {
            if let Some(i) = open.iter().rposition(|o| o.0 == name) {
                let (_, n) = open.remove(i);
                codes.raw.insert((n, Kind::Close), raw.into());
                out.push(Inline::Tag(n, Kind::Close));
                continue;
            }
        } else if raw.starts_with('<') && !raw.ends_with("/>") && s[at..].contains(&format!("</{name}")) {
            let n = codes.add(&name, raw);
            codes.raw.insert((n, Kind::Open), raw.into());
            out.push(Inline::Tag(n, Kind::Open));
            open.push((name, n));
            continue;
        }
        let n = codes.add(&super::shorten(raw, 24), raw);
        codes.raw.insert((n, Kind::Single), raw.into());
        out.push(Inline::Tag(n, Kind::Single));
    }
    out.push(Inline::Text(s[at..].into()));
    // An opening tag that never closed is a single tag after all.
    for (_, n) in open {
        if let Some(raw) = codes.raw.remove(&(n, Kind::Open)) {
            codes.raw.insert((n, Kind::Single), raw);
        }
        for i in &mut out {
            if *i == Inline::Tag(n, Kind::Open) {
                *i = Inline::Tag(n, Kind::Single);
            }
        }
    }
    (crate::inline::tidy(out), codes)
}

/// Reads a translation, giving its codes the numbers they have in the source.
pub fn read_like(s: &str, source: &Codes) -> Seg {
    let (seg, own) = read(s);
    let mut used = std::collections::HashSet::new();
    let mut map = std::collections::HashMap::new();
    seg.into_iter()
        .map(|i| match i {
            Inline::Tag(n, k) => {
                let raw = own.raw.get(&(n, k)).cloned().unwrap_or_default();
                let known = if k == Kind::Close { map.get(&n).copied() } else { source.tags.iter().map(|t| t.n).find(|m| !used.contains(m) && source.raw.get(&(*m, k)) == Some(&raw)) };
                match known {
                    Some(m) => {
                        used.insert(m);
                        map.insert(n, m);
                        Inline::Tag(m, k)
                    }
                    None => Inline::Text(raw),
                }
            }
            i => i,
        })
        .fold(vec![], |mut v, i| {
            v.push(i);
            v
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_codes_and_writes_them_back() {
        for (s, n) in [
            ("Hello {name}, you have %d <b>new</b> files in %(dir)s", 4),
            ("50% off, 100%", 0),
            ("100%% of %1$s", 1),
            ("{{user.name}} ${x} {0} {x:.2f} <br/> <br>", 6),
            ("a < b and c > d", 0),
            ("{n, plural, one {# file} other {# files}}", 0),
            ("<a href=\"x\">one <i>two</i></a>", 2),
        ] {
            let (seg, codes) = read(s);
            assert_eq!(codes.tags.len(), n, "{s}");
            assert_eq!(codes.write(&seg, |t| t.into()), s);
            assert_eq!(read_like(s, &codes), seg);
        }
    }
}
