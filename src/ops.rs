//! Line and text operations (Edit menu).

use crate::document::Document;

fn line_range(doc: &Document, l0: usize, l1: usize) -> (usize, usize) {
    (doc.line_start(l0), doc.line_end(l1))
}

pub fn duplicate(doc: &mut Document) {
    if doc.has_selection() {
        let (a, b) = doc.selection();
        let t = doc.selected_text();
        doc.transaction(|d| d.replace_range(b, b, &t));
        doc.select(b, b + (b - a));
        return;
    }
    let l = doc.line_of(doc.cursor);
    let (s, e) = line_range(doc, l, l);
    let text = format!("\n{}", doc.rope.slice(s..e));
    let off = doc.cursor - s;
    doc.transaction(|d| d.replace_range(e, e, &text));
    let p = doc.line_start(l + 1) + off;
    doc.set_cursor(p, false);
}

pub fn delete_lines(doc: &mut Document) {
    let (l0, l1) = doc.selected_lines();
    let n = doc.rope.len_lines();
    let s = doc.line_start(l0);
    let (a, b) = if l1 + 1 < n {
        (s, doc.line_start(l1 + 1))
    } else if l0 > 0 {
        (doc.line_end(l0 - 1), doc.len_chars())
    } else {
        (0, doc.len_chars())
    };
    doc.transaction(|d| d.replace_range(a, b, ""));
    let line = l0.min(doc.rope.len_lines().saturating_sub(1));
    let p = doc.line_start(line);
    doc.set_cursor(p, false);
}

pub fn move_lines(doc: &mut Document, up: bool) {
    let (l0, l1) = doc.selected_lines();
    let n = doc.rope.len_lines();
    if (up && l0 == 0) || (!up && l1 + 1 >= n) {
        return;
    }
    let (anchor, cursor) = (doc.anchor, doc.cursor);
    let block_s = doc.line_start(l0);
    let block_e = doc.line_end(l1);
    let block: String = doc.rope.slice(block_s..block_e).to_string();
    if up {
        let prev_s = doc.line_start(l0 - 1);
        let prev: String = doc.rope.slice(prev_s..doc.line_end(l0 - 1)).to_string();
        let shift = prev.chars().count() + 1;
        doc.transaction(|d| d.replace_range(prev_s, block_e, &format!("{block}\n{prev}")));
        doc.select(anchor - shift, cursor - shift);
    } else {
        let next_e = doc.line_end(l1 + 1);
        let next: String = doc.rope.slice(doc.line_start(l1 + 1)..next_e).to_string();
        let shift = next.chars().count() + 1;
        doc.transaction(|d| d.replace_range(block_s, next_e, &format!("{next}\n{block}")));
        doc.select(anchor + shift, cursor + shift);
    }
}

/// Toggle line comments (or a block comment when the language has no line comment).
pub fn toggle_comment(doc: &mut Document) {
    let (line_tok, block_tok) = crate::highlight::comment_tokens(doc.hl.syntax.as_deref());
    let (l0, l1) = doc.selected_lines();
    if let Some(tok) = line_tok {
        let tok_trim = tok.trim_end().to_string();
        // Comment out unless every non-blank line is already commented.
        let all_commented = (l0..=l1).all(|l| {
            let t: String = doc.rope.slice(doc.line_start(l)..doc.line_end(l)).to_string();
            t.trim().is_empty() || t.trim_start().starts_with(&tok_trim)
        });
        let min_indent = (l0..=l1)
            .filter_map(|l| {
                let t: String = doc.rope.slice(doc.line_start(l)..doc.line_end(l)).to_string();
                (!t.trim().is_empty()).then(|| t.chars().take_while(|c| *c == ' ' || *c == '\t').count())
            })
            .min()
            .unwrap_or(0);
        doc.transaction(|d| {
            for l in (l0..=l1).rev() {
                let s = d.line_start(l);
                let t: String = d.rope.slice(s..d.line_end(l)).to_string();
                if t.trim().is_empty() {
                    continue;
                }
                if all_commented {
                    let lead = t.chars().take_while(|c| *c == ' ' || *c == '\t').count();
                    let rest: String = t.chars().skip(lead).collect();
                    let n = if rest.starts_with(&tok) { tok.chars().count() } else { tok_trim.chars().count() };
                    d.replace_range(s + lead, s + lead + n, "");
                } else {
                    let tok = if tok.ends_with(' ') { tok.clone() } else { format!("{tok} ") };
                    d.replace_range(s + min_indent, s + min_indent, &tok);
                }
            }
        });
        let (s, e) = (doc.line_start(l0), doc.line_end(l1));
        if l0 != l1 || doc.has_selection() {
            doc.select(s, e);
        } else {
            let p = doc.cursor.min(e);
            doc.set_cursor(p, false);
        }
    } else if let Some((open, close)) = block_tok {
        let (a, b) = if doc.has_selection() { doc.selection() } else { line_range(doc, l0, l1) };
        let t: String = doc.rope.slice(a..b).to_string();
        let trimmed = t.trim();
        if trimmed.starts_with(&open) && trimmed.ends_with(&close) && trimmed.len() >= open.len() + close.len() {
            let lead = t.len() - t.trim_start().len();
            let inner = &trimmed[open.len()..trimmed.len() - close.len()];
            let inner = inner.strip_prefix(' ').unwrap_or(inner);
            let inner = inner.strip_suffix(' ').unwrap_or(inner);
            let new = format!("{}{}{}", &t[..lead], inner, &t[lead + trimmed.len()..]);
            doc.transaction(|d| d.replace_range(a, b, &new));
            doc.select(a, a + new.chars().count());
        } else {
            let new = format!("{open} {t} {close}");
            doc.transaction(|d| d.replace_range(a, b, &new));
            doc.select(a, a + new.chars().count());
        }
    }
}

/// Apply a text transform to the selection (or the word at the cursor).
pub fn transform(doc: &mut Document, f: impl Fn(&str) -> String) {
    let (a, b) = if doc.has_selection() { doc.selection() } else { doc.word_at(doc.cursor) };
    if a == b {
        return;
    }
    let t: String = doc.rope.slice(a..b).to_string();
    let new = f(&t);
    if new == t {
        return;
    }
    let (anchor, cursor) = (doc.anchor, doc.cursor);
    doc.transaction(|d| d.replace_range(a, b, &new));
    if new.chars().count() == t.chars().count() {
        doc.select(anchor, cursor);
    } else {
        doc.select(a, a + new.chars().count());
    }
}

pub fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

/// Apply a function to whole lines in the selection (or the whole document).
pub fn transform_lines(doc: &mut Document, whole_doc_if_no_selection: bool, f: impl Fn(Vec<String>) -> Vec<String>) {
    let (l0, l1) = if doc.has_selection() || !whole_doc_if_no_selection {
        doc.selected_lines()
    } else {
        (0, doc.rope.len_lines().saturating_sub(1))
    };
    let (s, e) = line_range(doc, l0, l1);
    let text: String = doc.rope.slice(s..e).to_string();
    let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let new = f(lines).join("\n");
    if new == text {
        return;
    }
    doc.transaction(|d| d.replace_range(s, e, &new));
    doc.select(s, s + new.chars().count());
}

pub fn trim_trailing(doc: &mut Document) {
    let cursor = doc.cursor;
    let n = doc.rope.len_lines();
    let mut edits = Vec::new();
    for l in 0..n {
        let s = doc.line_start(l);
        let e = doc.line_end(l);
        let mut k = e;
        while k > s && doc.char_at(k - 1).is_some_and(|c| c == ' ' || c == '\t') {
            k -= 1;
        }
        if k < e {
            edits.push((k, e));
        }
    }
    if edits.is_empty() {
        return;
    }
    doc.transaction(|d| {
        for &(a, b) in edits.iter().rev() {
            d.replace_range(a, b, "");
        }
    });
    let p = cursor.min(doc.len_chars());
    doc.set_cursor(p, false);
}

pub fn join_lines(doc: &mut Document) {
    let (l0, mut l1) = doc.selected_lines();
    if l1 == l0 {
        l1 = (l0 + 1).min(doc.rope.len_lines().saturating_sub(1));
    }
    if l1 == l0 {
        return;
    }
    let (s, e) = line_range(doc, l0, l1);
    let text: String = doc.rope.slice(s..e).to_string();
    let joined = text
        .split('\n')
        .enumerate()
        .map(|(i, l)| if i == 0 { l.trim_end().to_string() } else { l.trim().to_string() })
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    doc.transaction(|d| d.replace_range(s, e, &joined));
    doc.set_cursor(s + joined.chars().count(), false);
}

pub fn tabs_to_spaces(doc: &mut Document, tab: usize) {
    let text = doc.rope.to_string();
    let mut out = String::with_capacity(text.len());
    let mut col = 0;
    for c in text.chars() {
        match c {
            '\t' => {
                let n = tab - col % tab;
                out.extend(std::iter::repeat_n(' ', n));
                col += n;
            }
            '\n' => {
                out.push(c);
                col = 0;
            }
            _ => {
                out.push(c);
                col += 1;
            }
        }
    }
    replace_all_text(doc, &text, out);
}

pub fn leading_spaces_to_tabs(doc: &mut Document, tab: usize) {
    let text = doc.rope.to_string();
    let out = text
        .split('\n')
        .map(|l| {
            let lead = l.chars().take_while(|c| *c == ' ').count();
            format!("{}{}{}", "\t".repeat(lead / tab), " ".repeat(lead % tab), &l[lead..])
        })
        .collect::<Vec<_>>()
        .join("\n");
    replace_all_text(doc, &text, out);
}

fn replace_all_text(doc: &mut Document, old: &str, new: String) {
    if old == new {
        return;
    }
    let cursor = doc.cursor;
    let len = doc.len_chars();
    doc.transaction(|d| d.replace_range(0, len, &new));
    let p = cursor.min(doc.len_chars());
    doc.set_cursor(p, false);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(t: &str) -> Document {
        Document::from_text(t.into(), None, "t".into())
    }

    #[test]
    fn duplicate_and_undo() {
        let mut d = doc("one\ntwo");
        duplicate(&mut d);
        assert_eq!(d.rope.to_string(), "one\none\ntwo");
        assert!(d.is_dirty());
        d.undo();
        assert_eq!(d.rope.to_string(), "one\ntwo");
        assert!(!d.is_dirty());
    }

    #[test]
    fn move_down_up() {
        let mut d = doc("a\nb\nc");
        move_lines(&mut d, false);
        assert_eq!(d.rope.to_string(), "b\na\nc");
        move_lines(&mut d, true);
        assert_eq!(d.rope.to_string(), "a\nb\nc");
    }

    #[test]
    fn delete_last_line() {
        let mut d = doc("a\nb");
        d.set_cursor(3, false);
        delete_lines(&mut d);
        assert_eq!(d.rope.to_string(), "a");
    }

    #[test]
    fn typing_groups_and_save_state() {
        let mut d = doc("");
        d.type_text("h");
        d.type_text("i");
        d.mark_saved();
        assert!(!d.is_dirty());
        d.type_text("!");
        assert!(d.is_dirty());
        d.undo();
        assert_eq!(d.rope.to_string(), "hi");
        assert!(!d.is_dirty());
        d.undo();
        assert_eq!(d.rope.to_string(), "");
        d.redo();
        d.redo();
        assert_eq!(d.rope.to_string(), "hi!");
    }

    #[test]
    fn titlecase() {
        assert_eq!(title_case("hello wORLD-foo"), "Hello World-Foo");
    }
}
