// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum

//! Find and replace across a file or a project.
use super::App;
use super::segments::{self, DRAFT, Edit, Outcome, Segment};
use crate::error::{AppError, Result};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use twinphrase_engine::inline::{Inline, Seg, plain, tidy};

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Query {
    pub text: String,
    /// `source` or `target`.
    pub side: String,
    pub regex: bool,
    pub case: bool,
    pub whole: bool,
}
impl Query {
    fn compile(&self) -> Result<Regex> {
        if self.text.is_empty() {
            return Err(AppError::input("Type what to look for."));
        }
        let mut p = if self.regex { self.text.clone() } else { regex::escape(&self.text) };
        if self.whole {
            p = format!(r"\b(?:{p})\b");
        }
        RegexBuilder::new(&p).case_insensitive(!self.case).size_limit(1 << 22).build().map_err(|e| AppError::input("This pattern is not a valid regular expression.").hint("Check the brackets, or turn off regular expressions to search for the text as it is.").detail(e))
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hit {
    pub segment: i64,
    pub file: i64,
    pub count: usize,
}

fn files(app: &App, project: i64, file: Option<i64>) -> Result<Vec<i64>> {
    match file {
        Some(f) => Ok(vec![f]),
        None => Ok(app.read().prepare_cached("SELECT id FROM file WHERE project_id=? AND newer IS NULL ORDER BY name COLLATE NOCASE")?.query_map([project], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?),
    }
}

pub fn find(app: &App, project: i64, file: Option<i64>, q: &Query) -> Result<Vec<Hit>> {
    let re = q.compile()?;
    let mut out = vec![];
    for f in files(app, project, file)? {
        for s in segments::of_file(&app.read(), f)? {
            let text = plain(if q.side == "source" { &s.source } else { &s.target });
            let count = re.find_iter(&text).filter(|m| !m.is_empty()).count();
            if count > 0 {
                out.push(Hit { segment: s.id, file: f, count });
            }
        }
    }
    Ok(out)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Replaced {
    pub outcome: Outcome,
    pub count: usize,
    pub segments: usize,
    pub locked: usize,
}

/// Replaces in translations. Tags stay where they are, even inside a match. Confirmed
/// segments become drafts, because nobody has read the new text yet.
pub fn replace(app: &App, project: i64, file: Option<i64>, only: Option<i64>, q: &Query, with: &str) -> Result<Replaced> {
    let re = q.compile()?;
    let (mut e, mut count, mut locked) = (Edit::new("Replace"), 0, 0);
    for f in files(app, project, file)? {
        let list = segments::of_file(&app.read(), f)?;
        for s in list.into_iter().filter(|s| only.is_none_or(|o| o == s.id)) {
            let (target, n) = in_segment(&s.target, &re, with, q.regex);
            if n == 0 {
                continue;
            }
            if s.locked {
                locked += 1;
                continue;
            }
            count += n;
            let origin = if s.origin.starts_with("mt") { "mt edited" } else { "you" }.to_string();
            let new = Segment { target, status: DRAFT, origin, score: 0, ..s.clone() };
            e.swap(s, new);
        }
    }
    let segments = e.len();
    Ok(Replaced { outcome: e.save(app, project, file, vec![])?, count, segments, locked })
}

fn in_segment(seg: &Seg, re: &Regex, with: &str, groups: bool) -> (Seg, usize) {
    let text = plain(seg);
    let mut hits = vec![];
    for c in re.captures_iter(&text) {
        let Some(m) = c.get(0).filter(|m| !m.is_empty()) else { continue };
        let mut new = String::new();
        if groups { c.expand(with, &mut new) } else { new.push_str(with) }
        hits.push((m.start(), m.end(), new));
    }
    if hits.is_empty() {
        return (seg.clone(), 0);
    }
    let mut at = 0;
    let out = seg.iter().map(|i| match i {
        Inline::Text(t) => {
            let (from, to) = (at, at + t.len());
            at = to;
            let mut o = String::new();
            let mut done = from;
            for (a, b, new) in &hits {
                let (x, y) = ((*a).max(from), (*b).min(to));
                if x >= y {
                    continue;
                }
                o.push_str(&text[done..x]);
                // A match cut by a tag puts its new text in the first piece.
                if *a >= from {
                    o.push_str(new);
                }
                done = y;
            }
            o.push_str(&text[done..to]);
            Inline::Text(o)
        }
        t => t.clone(),
    }).collect();
    (tidy(out), hits.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tags_survive_a_replacement() {
        let seg: Seg = serde_json::from_str(r#"["The red ",[1,"o"],"wine",[1,"c"]," and red wine"]"#).unwrap();
        let q = |t: &str, regex| Query { text: t.into(), side: "target".into(), regex, case: false, whole: true }.compile().unwrap();
        let (s, n) = in_segment(&seg, &q("RED wine", false), "$1 Rotwein", false);
        assert_eq!((serde_json::to_string(&s).unwrap().as_str(), n), (r#"["The $1 Rotwein",[1,"o"],[1,"c"]," and $1 Rotwein"]"#, 2));
        let (s, _) = in_segment(&seg, &q("(red) (wine)", true), "$2 $1", true);
        assert_eq!(plain(&s), "The wine red and wine red");
        assert_eq!(in_segment(&seg, &q("in", false), "x", false).1, 0);
    }
}
