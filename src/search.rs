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
        let mut pat = if self.regex { line_ends(&self.text) } else { regex::escape(&self.text) };
        if self.whole_word {
            // A word goes on where there are letters on both sides. At a sign,
            // as in `$total`, it always ends.
            let edge = r"(?:\b{start-half}|\b{end-half})";
            // As in the expression, also an accent belongs to a word.
            let word = Regex::new(r"\w").unwrap();
            let sign = |c: Option<char>| c.is_some_and(|c| !word.is_match(c.encode_utf8(&mut [0; 4])));
            let (a, b) = if self.regex {
                (edge, edge)
            } else {
                (if sign(self.text.chars().next()) { "" } else { r"\b" }, if sign(self.text.chars().next_back()) { "" } else { r"\b" })
            };
            pat = format!("{a}(?:{pat}){b}");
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

/// The matches, or only those in a part of the text, as if it began and ended
/// there; but what is around it still counts for `^` or a whole word.
fn all_in<'t>(re: &'t Regex, text: &'t str, within: Option<(usize, usize)>) -> impl Iterator<Item = regex::Captures<'t>> {
    let (mut at, to) = within.unwrap_or((0, text.len()));
    let mut last = usize::MAX;
    std::iter::from_fn(move || {
        loop {
            if at > to {
                return None;
            }
            let mut c = re.captures_at(text, at)?;
            let mut m = c.get(0).unwrap();
            if m.end() > to {
                if m.start() >= to {
                    return None;
                }
                // It goes on behind the part: as much of it as there is.
                c = re.captures_at(&text[..to], at)?;
                m = c.get(0).unwrap();
            }
            let next = |p: usize| p + text[p..].chars().next().map_or(1, char::len_utf8);
            if m.is_empty() {
                // Not right behind the last one, as `find_iter` does it.
                at = next(m.end());
                if m.end() == last || m.end() > text.len() {
                    continue;
                }
            } else {
                at = m.end();
            }
            last = m.end();
            return Some(c);
        }
    })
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
    key: Option<(u64, u64, Query, Option<(usize, usize)>)>,
}

const MAX_MATCHES: usize = 200_000;

impl SearchState {
    pub fn new(query: Query, replace: String) -> SearchState {
        SearchState { query, replace, ..Default::default() }
    }

    /// Recompute matches if the query or the text changed.
    pub fn refresh(&mut self, doc: &Document) {
        let key = (doc.id, doc.revision, self.query.clone(), doc.search_in);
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
        let within = doc.search_in.map(|(a, b)| (doc.rope.char_to_byte(a), doc.rope.char_to_byte(b)));
        let whole = within.is_none().then(|| re.find_iter(&text)).into_iter().flatten();
        let part = within.is_some().then(|| all_in(&re, &text, within).map(|c| c.get(0).unwrap())).into_iter().flatten();
        for m in whole.chain(part) {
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
        let repl = groups(&unescape(&self.replace), &re);
        let mut out = String::new();
        let (from, to) = (doc.rope.char_to_byte(m.0), doc.rope.char_to_byte(m.1));
        let caps = re.captures_at(&text, from).filter(|c| c.get(0).is_some_and(|x| x.end() == to));
        // It ends where the part that is searched does.
        if let Some(caps) = caps.or_else(|| re.captures_at(&text[..to], from)) {
            caps.expand(&repl, &mut out);
        }
        out
    }
}

/// What a match with these groups becomes, for the preview.
pub fn preview(query: &Query, with: &str) -> impl Fn(&[Option<String>]) -> String + use<> {
    let re = query.build().ok().flatten().filter(|_| query.regex);
    let with = match &re {
        Some(re) => groups(&unescape(with), re),
        None => with.to_string(),
    };
    move |g| {
        let Some(re) = &re else { return with.clone() };
        let (mut out, mut rest) = (String::new(), with.as_str());
        while let Some(p) = rest.find('$') {
            out.push_str(&rest[..p]);
            rest = &rest[p + 1..];
            if let Some(r) = rest.strip_prefix('$') {
                (out, rest) = (out + "$", r);
            } else if let Some((n, r)) = rest.strip_prefix('{').and_then(|r| r.split_once('}')) {
                let i = n.parse().ok().or_else(|| re.capture_names().position(|x| x == Some(n))).unwrap_or(usize::MAX);
                out.push_str(g.get(i).and_then(|g| g.as_deref()).unwrap_or(""));
                rest = r;
            }
        }
        out + rest
    }
}

/// Every line ends with `\n` here, so `\r\n` in a pattern means that.
fn line_ends(pat: &str) -> String {
    let (mut out, mut rest, mut class) = (String::new(), pat, false);
    while let Some(c) = rest.chars().next() {
        if let Some(r) = rest.strip_prefix(r"\r\n").filter(|_| !class) {
            out.push_str(r"\n");
            rest = r;
            // It is about the `\n` alone, and there is a line break without it too.
            let many = match r.chars().next() {
                Some('?' | '*') => 1,
                Some('{') if r[1..].starts_with(|c: char| c == '0') => r.find('}').map_or(0, |e| e + 1),
                _ => 0,
            };
            if many > 0 {
                rest = &r[many..];
                rest = rest.strip_prefix(['?', '+']).unwrap_or(rest);
            }
            continue;
        }
        let n = if c == '\\' { 1 + rest[1..].chars().next().map_or(0, char::len_utf8) } else { c.len_utf8() };
        class = if class { c != ']' } else { c == '[' };
        out.push_str(&rest[..n]);
        rest = &rest[n..];
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('r') => {
                    out.push('\n');
                    if it.as_str().starts_with(r"\n") {
                        it.nth(1);
                    }
                }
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

/// Prepare a replacement for `expand`. `$1_a` means group 1 and `_a`, but
/// `expand` looks for a group named `1_a`: put braces around numbers. As in other
/// editors, `$12` is group 1 and a 2 if there are fewer than 12 groups. A group
/// that does not exist is text, such as the `$total` of a script.
fn groups(repl: &str, re: &Regex) -> String {
    let exists = |g: &str| match g.parse::<usize>() {
        Ok(n) => n < re.captures_len(),
        Err(_) => re.capture_names().flatten().any(|n| n == g),
    };
    let mut out = String::with_capacity(repl.len() + 8);
    let mut rest = repl;
    while let Some(p) = rest.find('$') {
        out.push_str(&rest[..p]);
        rest = &rest[p + 1..];
        if let Some(r) = rest.strip_prefix('$') {
            out.push_str("$$");
            rest = r;
            continue;
        }
        let braced = rest.strip_prefix('{').and_then(|r| r.split_once('}')).map(|(g, _)| (g, g.len() + 2));
        let word = &rest[..rest.bytes().take_while(|b| b.is_ascii_alphanumeric() || *b == b'_').count()];
        let digits = word.bytes().take_while(u8::is_ascii_digit).count();
        let found = match braced {
            Some((g, len)) => exists(g).then_some((g, len)),
            None if digits > 0 => (1..=digits.min(4)).rev().map(|k| (&word[..k], k)).find(|(g, _)| exists(g)),
            None => exists(word).then_some((word, word.len())),
        };
        if let Some((g, len)) = found {
            out.push_str("${");
            out.push_str(g);
            out.push('}');
            rest = &rest[len..];
        } else {
            out.push_str("$$");
        }
    }
    out.push_str(rest);
    out
}

/// Replace every match as one undo step. Returns the number replaced.
pub fn replace_all(state: &mut SearchState, doc: &mut Document) -> usize {
    if doc.locked() {
        return 0;
    }
    let Ok(Some(re)) = state.query.build() else { return 0 };
    let regex = state.query.regex;
    let repl = if regex { groups(&unescape(&state.replace), &re) } else { state.replace.clone() };
    let text = doc.rope.to_string();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    let mut n = 0;
    // The cursor stays at the same text: its byte in the old and the new text.
    let at = doc.rope.char_to_byte(doc.cursor);
    let mut new_at = None;
    // One by one, so that cursors, bookmarks and folds stay where they are.
    let mut edits = Vec::new();
    // A byte of the text and the char that is.
    let mut seen = (0, 0);
    let mut char_at = |b: usize| {
        seen = (b, seen.1 + text[seen.0..b].chars().count());
        seen.1
    };
    let within = doc.search_in.map(|(a, b)| (doc.rope.char_to_byte(a), doc.rope.char_to_byte(b)));
    let whole = within.is_none().then(|| re.captures_iter(&text)).into_iter().flatten();
    let part = within.is_some().then(|| all_in(&re, &text, within)).into_iter().flatten();
    for caps in whole.chain(part) {
        let m = caps.get(0).unwrap();
        if m.is_empty() {
            // Not highlighted as matches either.
            continue;
        }
        if new_at.is_none() && at <= m.start() {
            new_at = Some(out.len() + at - last);
        }
        out.push_str(&text[last..m.start()]);
        let from = out.len();
        if regex {
            caps.expand(&repl, &mut out);
        } else {
            out.push_str(&repl);
        }
        edits.push((char_at(m.start()), char_at(m.end()), out[from..].to_string()));
        last = m.end();
        if new_at.is_none() && at < last {
            new_at = Some(out.len());
        }
        n += 1;
    }
    if n == 0 {
        return 0;
    }
    let new_at = new_at.unwrap_or_else(|| out.len() + at - last);
    out.push_str(&text[last..]);
    doc.transaction(|d| d.replace_ranges(edits));
    let p = out[..new_at].chars().count();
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
