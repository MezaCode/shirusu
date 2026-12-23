//! Brackets and quotes that close themselves, and the indentation after them.

use crate::document::Document;
use crate::editor::{EditorConfig, matching_at};

fn closer(c: char) -> Option<char> {
    Some(match c {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '"' | '\'' | '`' => c,
        _ => return None,
    })
}

/// Whether this quote comes in pairs in this kind of file.
fn quotes(doc: &Document, c: char) -> bool {
    let Some(lang) = doc.hl.syntax.as_deref() else { return false };
    match c {
        '\'' => !["Markdown", "Rust", "Lisp", "Clojure", "Scheme", "Haskell", "OCaml", "LaTeX", "TeX", "Diff", "Log"].iter().any(|l| lang.contains(l)),
        _ => !["LaTeX", "TeX", "Diff", "Log"].contains(&lang),
    }
}

/// The end of the line before `p`, at most 2000 characters.
fn before(doc: &Document, p: usize) -> String {
    doc.rope.slice(doc.line_start_of(p).max(p.saturating_sub(2000))..p).to_string()
}

fn indent_of(s: &str) -> &str {
    &s[..s.len() - s.trim_start_matches([' ', '\t']).len()]
}

/// Whether a quote `c` at the end of this line closes one. Those in a string of
/// another kind do not count for what comes after it.
fn within(doc: &Document, line: &str, c: char) -> bool {
    let mut open: Option<char> = None;
    let mut odd = false;
    let mut chars = line.chars();
    while let Some(x) = chars.next() {
        match open {
            _ if x == '\\' => _ = chars.next(),
            Some(o) if x == o => (open, odd) = (None, false),
            // In another string they come in pairs again.
            Some(_) => odd ^= x == c,
            None if matches!(x, '"' | '\'' | '`') && quotes(doc, x) => (open, odd) = (Some(x), false),
            None => {}
        }
    }
    open == Some(c) || odd
}

/// Whether `'` at `p`, behind this text, belongs to a word: in a comment, in the
/// text of a page, and after what no string can follow.
fn apostrophe(doc: &mut Document, p: usize, line: &str) -> bool {
    if line.ends_with([')', ']', '}', '`']) {
        return true;
    }
    let lang = doc.hl.syntax.as_deref().unwrap_or("");
    if ["HTML", "XML", "Vue", "Svelte"].iter().any(|l| lang.contains(l)) {
        return !line.trim_end().ends_with(['=', '(', '[', '{', ',', ':', '+']);
    }
    let l = doc.line_of(p);
    let soon = std::time::Instant::now() + std::time::Duration::from_millis(5);
    let at = (doc.rope.char_to_byte(p) - doc.rope.line_to_byte(l)) as u32;
    let spans = doc.hl.spans(&doc.rope, l, l + 1, soon).0;
    spans.into_iter().flatten().next().is_some_and(|s| s.iter().any(|s| s.start < at && at <= s.end && s.role == crate::theme::Role::Comment as u8))
}

/// Type a text. Returns nothing special: it always ends up in the document.
pub fn typed(doc: &mut Document, cfg: &EditorConfig, text: &str) {
    let mut chars = text.chars();
    let (Some(c), None) = (chars.next(), chars.next()) else { return doc.type_text(text) };
    if doc.overwrite || doc.locked() {
        return doc.type_text(text);
    }
    let (a, b) = doc.selection();
    let next = doc.char_at(b);
    if cfg.auto_close {
        // Typing the closing one that is there already.
        if a == b && next == Some(c) && doc.closers.contains(&a) {
            doc.closers.retain(|p| *p != a);
            doc.step_over();
            return;
        }
        if let Some(end) = closer(c) {
            let quote = end == c;
            if a < b && (!quote || quotes(doc, c)) {
                doc.surround(&c.to_string(), &end.to_string());
                return;
            }
            let room = next.is_none_or(|n| n.is_whitespace() || ")]},;:.>".contains(n));
            let line = before(doc, a);
            // After a word it is an apostrophe, or ends a string.
            let fits = !quote || quotes(doc, c) && !line.chars().next_back().is_some_and(|p| p.is_alphanumeric() || p == c || p == '\\') && !within(doc, &line, c) && !(c == '\'' && apostrophe(doc, a, &line));
            if a == b && room && fits {
                doc.type_pair(&format!("{c}{end}"), 1);
                return;
            }
        }
    }
    if a < b {
        // Together with its place it is one step.
        return doc.transaction(|d| put(d, cfg, c, text));
    }
    put(doc, cfg, c, text);
}

fn put(doc: &mut Document, cfg: &EditorConfig, c: char, text: &str) {
    doc.type_text(text);
    // A closing bracket at the start of a line goes below what it closes.
    if cfg.auto_indent && matches!(c, '}' | ']' | ')') && doc.hl.syntax.is_some() {
        let p = doc.cursor - 1;
        let line = before(doc, p);
        if line.trim().is_empty() {
            if let Some((open, _)) = matching_at(doc, p).filter(|m| m.0 != p) {
                let head = before(doc, open);
                let want = indent_of(&head).to_string();
                if want != line && doc.line_of(open) != doc.line_of(p) {
                    doc.replace_before(p - line.chars().count(), p, &want);
                }
            }
        }
    }
}

pub fn newline(doc: &mut Document, cfg: &EditorConfig, unit: &str) {
    let lang = doc.hl.syntax.clone().unwrap_or_default();
    if cfg.auto_indent && crate::markdown::is_markdown(doc) && crate::mdwrite::newline(doc) {
        return;
    }
    if !cfg.auto_indent || lang.is_empty() || lang == "Markdown" {
        return doc.newline(cfg.auto_indent);
    }
    let (a, b) = doc.selection();
    let line = before(doc, a);
    let end = line.trim_end().chars().next_back();
    let deeper = matches!(end, Some('{' | '[' | '(')) || end == Some(':') && lang == "Python" && !line.trim_start().starts_with('#');
    if !deeper {
        return doc.newline(true);
    }
    let indent = indent_of(&line).to_string();
    let closed = end.and_then(closer).is_some_and(|c| doc.char_at(b) == Some(c));
    let tail = if closed { format!("\n{indent}") } else { String::new() };
    doc.type_block(&format!("\n{indent}{unit}{tail}"), tail.chars().count());
}

/// Backspace between two brackets that came together takes both.
pub fn backspace(doc: &mut Document) -> bool {
    let p = doc.cursor;
    if doc.has_selection() || p == 0 || doc.locked() || !doc.closers.contains(&p) {
        return false;
    }
    let (Some(o), Some(c)) = (doc.char_at(p - 1), doc.char_at(p)) else { return false };
    if closer(o) != Some(c) {
        return false;
    }
    doc.transaction(|d| d.replace_range(p - 1, p + 1, ""));
    doc.set_cursor(p - 1, false);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(lang: Option<&str>, t: &str) -> Document {
        let p = t.find('|').unwrap();
        let mut d = Document::from_text(t.replace('|', ""), None, "t".into());
        d.hl.set_syntax(lang.map(str::to_string));
        d.set_cursor(t[..p].chars().count(), false);
        d
    }
    fn shown(d: &Document) -> String {
        let mut s: Vec<char> = d.rope.chars().collect();
        s.insert(d.cursor, '|');
        s.into_iter().collect()
    }
    fn go(lang: Option<&str>, t: &str, keys: &str) -> String {
        let mut d = doc(lang, t);
        let cfg = EditorConfig::default();
        for k in keys.chars() {
            match k {
                '\n' => newline(&mut d, &cfg, "    "),
                '\u{8}' => {
                    if !backspace(&mut d) {
                        d.backspace(false, 4, true);
                    }
                }
                k => typed(&mut d, &cfg, &k.to_string()),
            }
        }
        shown(&d)
    }

    #[test]
    fn pairs() {
        let js = Some("JavaScript");
        assert_eq!(go(js, "|", "f(x)"), "f(x)|");
        assert_eq!(go(js, "|", "f(\"a\")"), "f(\"a\")|");
        assert_eq!(go(js, "|", "([{"), "([{|}])");
        assert_eq!(go(js, "|", "([\u{8}"), "(|)");
        assert_eq!(go(js, "|word", "("), "(|word");
        assert_eq!(go(js, "it|", "'s"), "it's|");
        // A bracket that was there before is not typed over.
        assert_eq!(go(js, "f(|)", ")"), "f()|)");
        assert_eq!(go(js, "\"abc|", "\""), "\"abc\"|");
        assert_eq!(go(Some("Rust"), "&|", "'a"), "&'a|");
        assert_eq!(go(None, "|", "\"a"), "\"a|");
        assert_eq!(go(None, "|", "(a)"), "(a)|");
        assert_eq!(go(Some("Markdown"), "|", "```"), "```|");
        // Moving away and coming back somewhere else.
        let mut d = doc(js, "|");
        let cfg = EditorConfig::default();
        typed(&mut d, &cfg, "(");
        d.set_cursor(0, false);
        typed(&mut d, &cfg, "x");
        d.set_cursor(2, false);
        typed(&mut d, &cfg, ")");
        assert_eq!(shown(&d), "x()|");
        // Around a selection.
        let mut d = doc(js, "one| two");
        d.select(0, 3);
        typed(&mut d, &cfg, "(");
        assert_eq!((d.rope.to_string().as_str(), d.selected_text().as_str()), ("(one) two", "one"));
        assert!(d.undo());
        assert_eq!((d.rope.to_string().as_str(), d.selected_text().as_str()), ("one two", "one"));
    }

    #[test]
    fn lines() {
        let js = Some("JavaScript");
        assert_eq!(go(js, "|", "f {\n"), "f {\n    |\n}");
        assert_eq!(go(js, "  if (a) {|", "\nb"), "  if (a) {\n      b|");
        assert_eq!(go(js, "  if (a) {\n      b;\n      |", "}"), "  if (a) {\n      b;\n  }|");
        assert_eq!(go(Some("Python"), "def f():|", "\nx"), "def f():\n    x|");
        assert_eq!(go(js, "a:|", "\nx"), "a:\nx|");
        assert_eq!(go(None, "  a (|", "\nx"), "  a (\n  x|");
        assert_eq!(go(Some("Markdown"), "a [|", "\nx"), "a [\nx|");
    }

    #[test]
    fn undone_in_steps() {
        let mut d = doc(Some("JavaScript"), "|");
        let cfg = EditorConfig::default();
        for c in ["f", "(", "a", ")"] {
            typed(&mut d, &cfg, c);
        }
        newline(&mut d, &cfg, "    ");
        while d.undo() {}
        assert_eq!(shown(&d), "|");
        while d.redo() {}
        assert_eq!(d.rope.to_string(), "f(a)\n");
    }
}
