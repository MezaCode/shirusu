//! Find and replace.

use crate::document::Document;
use regex::{Regex, RegexBuilder};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub text: String,
    pub case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

impl Query {
    pub fn build(&self) -> Result<Option<Regex>, String> {
        if self.text.is_empty() {
            return Ok(None);
        }
        let mut pat = if self.regex { self.text.clone() } else { regex::escape(&self.text) };
        if self.whole_word {
            pat = format!(r"\b(?:{pat})\b");
        }
        RegexBuilder::new(&pat)
            .case_insensitive(!self.case)
            .multi_line(true)
            .size_limit(1 << 24)
            .build()
            .map(Some)
            .map_err(|e| e.to_string().lines().last().unwrap_or("invalid pattern").trim().to_string())
    }
}

/// Cached matches for one document state.
#[derive(Default)]
pub struct SearchState {
    pub query: Query,
    pub replace: String,
    pub matches: Vec<(usize, usize)>,
    pub error: Option<String>,
    /// Hit the match limit.
    pub truncated: bool,
    key: Option<(u64, u64, Query)>,
}

const MAX_MATCHES: usize = 200_000;

impl SearchState {
    /// Recompute matches if the query or the text changed.
    pub fn refresh(&mut self, doc: &Document) {
        let key = (doc.id, doc.revision, self.query.clone());
        if self.key.as_ref() == Some(&key) {
            return;
        }
        self.key = Some(key);
        self.matches.clear();
        self.truncated = false;
        self.error = None;
        let re = match self.query.build() {
            Ok(Some(re)) => re,
            Ok(None) => return,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let text = doc.rope.to_string();
        // Convert byte offsets to char offsets incrementally.
        let mut last_byte = 0usize;
        let mut last_char = 0usize;
        for m in re.find_iter(&text) {
            if m.start() == m.end() && self.query.regex {
                // Skip empty matches (e.g. `^`), they cannot be highlighted.
                continue;
            }
            last_char += text[last_byte..m.start()].chars().count();
            last_byte = m.start();
            let len = text[m.start()..m.end()].chars().count();
            self.matches.push((last_char, last_char + len));
            if self.matches.len() >= MAX_MATCHES {
                self.truncated = true;
                break;
            }
        }
    }

    pub fn invalidate(&mut self) {
        self.key = None;
    }

    /// Index of the match at the current selection, if any.
    pub fn current(&self, doc: &Document) -> Option<usize> {
        let (a, b) = doc.selection();
        self.matches.binary_search(&(a, b)).ok()
    }

    pub fn next_from(&self, pos: usize, forward: bool, wrap: bool) -> Option<usize> {
        if self.matches.is_empty() {
            return None;
        }
        if forward {
            let i = self.matches.partition_point(|m| m.0 < pos);
            if i < self.matches.len() {
                Some(i)
            } else if wrap {
                Some(0)
            } else {
                None
            }
        } else {
            let i = self.matches.partition_point(|m| m.1 <= pos && m.0 < pos);
            if i > 0 {
                Some(i - 1)
            } else if wrap {
                Some(self.matches.len() - 1)
            } else {
                None
            }
        }
    }

    /// Replacement text for a match (expands `$1` in regex mode).
    pub fn replacement_for(&self, doc: &Document, m: (usize, usize)) -> String {
        if !self.query.regex {
            return self.replace.clone();
        }
        let Ok(Some(re)) = self.query.build() else { return self.replace.clone() };
        // Match inside the whole text: `\b`, `^` or `$` depend on what is around.
        let text = doc.rope.to_string();
        let repl = unescape(&self.replace);
        let mut out = String::new();
        if let Some(caps) = re.captures_at(&text, doc.rope.char_to_byte(m.0)) {
            caps.expand(&repl, &mut out);
        }
        out
    }
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('\\') => out.push('\\'),
                Some(o) => {
                    out.push('\\');
                    out.push(o);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Replace every match as one undo step. Returns the number replaced.
pub fn replace_all(state: &mut SearchState, doc: &mut Document) -> usize {
    if doc.locked() {
        return 0;
    }
    let Ok(Some(re)) = state.query.build() else { return 0 };
    let regex = state.query.regex;
    let repl = if regex { unescape(&state.replace) } else { state.replace.clone() };
    let text = doc.rope.to_string();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut n = 0;
    for caps in re.captures_iter(&text) {
        let m = caps.get(0).unwrap();
        if m.is_empty() {
            // Not highlighted as matches either.
            continue;
        }
        out.push_str(&text[last..m.start()]);
        if regex {
            caps.expand(&repl, &mut out);
        } else {
            out.push_str(&repl);
        }
        last = m.end();
        n += 1;
    }
    if n == 0 {
        return 0;
    }
    out.push_str(&text[last..]);
    let cursor = doc.cursor;
    let len = doc.len_chars();
    doc.transaction(|d| d.replace_range(0, len, &out));
    let p = cursor.min(doc.len_chars());
    doc.set_cursor(p, false);
    state.invalidate();
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_and_replace_all() {
        let mut d = Document::from_text("Foo foo föo foo".into(), None, "t".into());
        let mut s = SearchState { query: Query { text: "foo".into(), case: false, whole_word: true, regex: false }, ..Default::default() };
        s.refresh(&d);
        assert_eq!(s.matches, vec![(0, 3), (4, 7), (12, 15)]);
        s.replace = "bär".into();
        assert_eq!(replace_all(&mut s, &mut d), 3);
        assert_eq!(d.rope.to_string(), "bär bär föo bär");
        d.undo();
        assert_eq!(d.rope.to_string(), "Foo foo föo foo");
    }

    #[test]
    fn regex_groups() {
        let mut d = Document::from_text("a=1\nb=2".into(), None, "t".into());
        let mut s = SearchState {
            query: Query { text: r"^(\w)=(\d)$".into(), case: true, whole_word: false, regex: true },
            replace: "$2:$1".into(),
            ..Default::default()
        };
        replace_all(&mut s, &mut d);
        assert_eq!(d.rope.to_string(), "1:a\n2:b");
    }

    #[test]
    fn regex_replace_sees_the_surroundings() {
        let mut d = Document::from_text("foobar foo".into(), None, "t".into());
        let mut s = SearchState {
            query: Query { text: r"(foo)\B".into(), case: true, whole_word: false, regex: true },
            replace: "<$1>".into(),
            ..Default::default()
        };
        s.refresh(&d);
        assert_eq!(s.replacement_for(&d, s.matches[0]), "<foo>");
        assert_eq!(replace_all(&mut s, &mut d), 1);
        assert_eq!(d.rope.to_string(), "<foo>bar foo");
    }

    #[test]
    fn many_replacements_are_quick_and_complete() {
        let mut d = Document::from_text("ab ".repeat(250_000), None, "t".into());
        let mut s = SearchState { query: Query { text: "a(b)".into(), case: true, whole_word: false, regex: true }, replace: "$1".into(), ..Default::default() };
        let t0 = std::time::Instant::now();
        assert_eq!(replace_all(&mut s, &mut d), 250_000);
        assert!(t0.elapsed().as_secs() < 10);
        assert_eq!(d.len_chars(), 500_000);
    }
}
