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

/// Copies above these lines, so that the cursors go on in the lower ones.
pub fn duplicate_each(doc: &mut Document, l0: usize, l1: usize) {
    let (s, e) = line_range(doc, l0, l1);
    let text = format!("{}\n", doc.rope.slice(s..e));
    doc.replace_range(s, s, &text);
}

pub fn delete_lines(doc: &mut Document) {
    let (l0, l1) = doc.selected_lines();
    doc.transaction(|d| delete(d, l0, l1));
    let line = l0.min(doc.rope.len_lines().saturating_sub(1));
    let p = doc.line_start(line);
    doc.set_cursor(p, false);
}

pub fn delete(doc: &mut Document, l0: usize, l1: usize) {
    let s = doc.line_start(l0);
    let (a, b) = if l1 + 1 < doc.rope.len_lines() {
        (s, doc.line_start(l1 + 1))
    } else if l0 > 0 {
        (doc.line_end(l0 - 1), doc.len_chars())
    } else {
        (0, doc.len_chars())
    };
    doc.replace_range(a, b, "");
}

pub fn move_lines(doc: &mut Document, up: bool) {
    let (l0, l1) = doc.selected_lines();
    let (anchor, cursor) = (doc.anchor, doc.cursor);
    let mut by = None;
    doc.transaction(|d| by = shove(d, l0, l1, up));
    match by {
        Some(n) if up => doc.select(anchor - n, cursor - n),
        Some(n) => doc.select(anchor + n, cursor + n),
        None => {}
    }
}

/// Every part with a cursor in it up or down, as one undo step.
pub fn move_each(doc: &mut Document, up: bool) {
    let mut lines = doc.caret_lines(true);
    if up {
        // From the top: `at_lines` begins at the end.
        lines.reverse();
    }
    doc.at_lines(&lines, |d, l0, l1| _ = shove(d, l0, l1, up));
}

/// The neighbour goes to the other side: what belongs to the lines stays with
/// them. Returns how many characters that is.
fn shove(doc: &mut Document, l0: usize, l1: usize, up: bool) -> Option<usize> {
    if up && l0 == 0 || !up && l1 + 1 >= doc.rope.len_lines() {
        return None;
    }
    let mut marks = doc.bookmarks.clone();
    let other = if up { l0 - 1 } else { l1 + 1 };
    for l in &mut marks {
        if *l == other {
            *l = if up { l1 } else { l0 };
        } else if (l0..=l1).contains(l) {
            *l = if up { *l - 1 } else { *l + 1 };
        }
    }
    marks.sort_unstable();
    let (s, e) = line_range(doc, other, other);
    let text = doc.rope.slice(s..e).to_string();
    let n = e - s + 1;
    if up {
        doc.replace_range(s, e + 1, "");
        // Before the line break, a cursor at the end of the lines would go along.
        let end = doc.line_end(l1 - 1);
        if end < doc.len_chars() {
            doc.replace_range(end + 1, end + 1, &format!("{text}\n"));
        } else {
            doc.replace_range(end, end, &format!("\n{text}"));
            doc.pull_back(end + n, end);
        }
    } else {
        doc.replace_range(s - 1, e, "");
        let at = doc.line_start(l0);
        doc.replace_range(at, at, &format!("{text}\n"));
    }
    doc.bookmarks = marks;
    Some(n)
}

/// Where a position goes when the chars `a..b` are replaced by `n` others.
pub fn moved(p: usize, a: usize, b: usize, n: usize) -> usize {
    if p >= b { p - (b - a) + n } else { p.min(a + n) }
}

/// Toggle line comments (or a block comment when the language has no line comment).
pub fn toggle_comment(doc: &mut Document) {
    let (l0, l1) = doc.selected_lines();
    comment(doc, l0, l1);
}

/// Whether all of it is one comment, and not two with something between them.
fn one_comment(t: &str, open: &str, close: &str) -> bool {
    if t.len() < open.len() + close.len() || !t.starts_with(open) || !t.ends_with(close) {
        return false;
    }
    let (mut at, end, mut deep) = (open.len(), t.len() - close.len(), 1);
    while at < end {
        if t[at..].starts_with(close) {
            deep -= 1;
            if deep == 0 {
                // The end of a longer comment may have been put in one.
                return !t[at + close.len()..end].contains(open);
            }
            at += close.len();
        } else if t[at..].starts_with(open) {
            deep += 1;
            at += open.len();
        } else {
            at += t[at..].chars().next().map_or(1, char::len_utf8);
        }
    }
    true
}

/// The same with several cursors. In a language with only signs around a
/// comment, what is selected is one, and so is the line of a cursor.
pub fn comment_each(doc: &mut Document) {
    let (line, block) = crate::highlight::comment_tokens(doc.hl.syntax.as_deref());
    if line.is_some() {
        // Each line with a cursor once.
        let lines = doc.caret_lines(false);
        return doc.at_lines(&lines, comment);
    }
    let Some((open, close)) = block.filter(|_| !doc.locked()) else { return };
    let done = |t: &String| one_comment(t, &open, &close);
    let carets = doc.carets().0;
    // Without the white space at both ends. Selected white space is no part.
    let core = |(a, b): (usize, usize)| {
        let t = doc.rope.slice(a..b).to_string();
        let lead = t.chars().take_while(|c| c.is_whitespace()).count();
        (a + lead, a + lead + t.trim().chars().count())
    };
    let mut parts: Vec<(usize, usize)> = carets.iter().filter(|c| c.anchor != c.cursor).map(|c| core(c.range())).filter(|p| p.0 < p.1).collect();
    // From top to bottom, as the cursors are.
    let taken: Vec<(usize, usize)> = parts.iter().map(|p| (doc.line_of(p.0), doc.line_of(p.1))).collect();
    let bare: Vec<(usize, usize)> = carets.iter().filter(|c| c.anchor == c.cursor).map(|c| (doc.line_of(c.cursor), c.cursor)).collect();
    for same in bare.chunk_by(|x, y| x.0 == y.0) {
        let l = same[0].0;
        let k = taken.partition_point(|t| t.1 < l);
        if taken.get(k).is_none_or(|t| t.0 > l) {
            let (a, b) = line_range(doc, l, l);
            let p = core((a, b));
            // Cursors may be in the blanks at the end; in an empty line the
            // signs go around the first.
            let b = same.iter().map(|c| c.1).fold(p.1, usize::max);
            parts.push(if p.0 == p.1 { (same[0].1, same[0].1) } else if done(&doc.rope.slice(p.0..p.1).to_string()) { p } else { (p.0, b) });
        }
    }
    parts.sort_unstable();
    let size = |s: &str| s.chars().count();
    let text: Vec<String> = parts.iter().map(|p| doc.rope.slice(p.0..p.1).to_string()).collect();
    // All are commented out, unless they all are already.
    let away = text.iter().all(done);
    // From top to bottom; and whether it is a sign that opens.
    let mut edits: Vec<(usize, usize, String, bool)> = Vec::new();
    for (&(a, b), t) in parts.iter().zip(&text) {
        if away {
            let inner = &t[open.len()..t.len() - close.len()];
            let l = size(&open) + inner.starts_with(' ') as usize;
            let r = size(&close) + (inner.len() > 1 && inner.ends_with(' ')) as usize;
            edits.extend([(a, a + l, String::new(), true), (b - r, b, String::new(), false)]);
        } else if !done(t) {
            edits.extend([(a, a, format!("{open} "), true), (b, b, format!(" {close}"), false)]);
        }
    }
    // One rule for all places: a cursor is inside of signs that are put in
    // right there, a selection around them.
    let mut by = vec![0isize];
    edits.iter().for_each(|e| by.push(by[by.len() - 1] + size(&e.2) as isize - (e.1 - e.0) as isize));
    let go = |p: usize, selected: bool| {
        // Those wholly before it count as one.
        let k = edits.partition_point(|e| e.1 < p);
        let from = p.checked_add_signed(by[k]).unwrap_or(0);
        edits[k..].iter().take_while(|e| e.0 <= p).fold(from, |to, (a, b, new, opens)| {
            let before = *a < p || *a == p && *opens != selected;
            to + if before { size(new) } else { 0 } - ((*b).min(p).max(*a) - a)
        })
    };
    let after = carets.iter().map(|c| {
        let s = c.anchor != c.cursor;
        crate::document::Caret { anchor: go(c.anchor, s), cursor: go(c.cursor, s), goal: None }
    });
    let after = after.collect();
    if !edits.is_empty() {
        doc.edit_with_carets(edits.into_iter().map(|e| (e.0, e.1, e.2)).collect(), after);
    }
}

pub fn comment(doc: &mut Document, l0: usize, l1: usize) {
    let (mut line_tok, block_tok) = crate::highlight::comment_tokens(doc.hl.syntax.as_deref());
    if doc.hl.syntax.as_deref() == Some("INI")
        && let Some(p) = &doc.path
    {
        // Windows files take `;` only; units, .desktop and .conf files take `#`.
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if !["ini", "inf", "reg", "lng", "url"].contains(&ext.as_str()) {
            line_tok = Some("#".into());
        }
    }
    if let Some(tok) = line_tok {
        let tok_trim = tok.trim_end().to_string();
        // How long the sign at the start of this text is, and whether a space
        // follows. REM may have any case, but REMOTE is another word.
        let sign = |t: &str| -> Option<(usize, bool)> {
            let head = t.get(..tok_trim.len())?;
            let rest = &t[tok_trim.len()..];
            let word = tok.ends_with(' ');
            let same = head == tok_trim || word && head.eq_ignore_ascii_case(&tok_trim);
            let ends = !word || !rest.starts_with(|c: char| !c.is_whitespace());
            (same && ends).then(|| (tok_trim.chars().count(), rest.starts_with(' ')))
        };
        // Comment out unless every non-blank line is already commented.
        let all_commented = (l0..=l1).all(|l| {
            let t: String = doc.rope.slice(doc.line_start(l)..doc.line_end(l)).to_string();
            t.trim().is_empty() || sign(t.trim_start()).is_some()
        });
        // The space after the sign is ours, unless one line has none.
        let spaced = (l0..=l1).all(|l| {
            let t: String = doc.rope.slice(doc.line_start(l)..doc.line_end(l)).to_string();
            sign(t.trim()).is_none_or(|(n, space)| space || t.trim().chars().count() == n)
        });
        let min_indent = (l0..=l1)
            .filter_map(|l| {
                let t: String = doc.rope.slice(doc.line_start(l)..doc.line_end(l)).to_string();
                (!t.trim().is_empty()).then(|| t.chars().take_while(|c| *c == ' ' || *c == '\t').count())
            })
            .min()
            .unwrap_or(0);
        let mut p = doc.cursor;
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
                    let n = sign(&rest).map_or(0, |(n, space)| n + (space && spaced) as usize);
                    d.replace_range(s + lead, s + lead + n, "");
                    p = moved(p, s + lead, s + lead + n, 0);
                } else {
                    let tok = if tok.ends_with(' ') { tok.clone() } else { format!("{tok} ") };
                    d.replace_range(s + min_indent, s + min_indent, &tok);
                    p = moved(p, s + min_indent, s + min_indent, tok.chars().count());
                }
            }
        });
        let (s, e) = (doc.line_start(l0), doc.line_end(l1));
        if l0 != l1 || doc.has_selection() {
            doc.select(s, e);
        } else {
            doc.set_cursor(p, false);
        }
    } else if let Some((open, close)) = block_tok {
        let (a, b) = if doc.has_selection() { doc.selection() } else { line_range(doc, l0, l1) };
        let t: String = doc.rope.slice(a..b).to_string();
        let trimmed = t.trim();
        let selected = doc.has_selection();
        let mut p = doc.cursor;
        let len;
        if one_comment(trimmed, &open, &close) {
            let lead = t.len() - t.trim_start().len();
            let inner = &trimmed[open.len()..trimmed.len() - close.len()];
            let inner = inner.strip_prefix(' ').unwrap_or(inner);
            let inner = inner.strip_suffix(' ').unwrap_or(inner);
            let new = format!("{}{}{}", &t[..lead], inner, &t[lead + trimmed.len()..]);
            let from = a + t[..lead].chars().count();
            let head = inner.as_ptr() as usize - trimmed.as_ptr() as usize;
            let (i, k) = (from + trimmed[..head].chars().count(), from + trimmed[..head + inner.len()].chars().count());
            let to = from + trimmed.chars().count();
            doc.transaction(|d| {
                d.replace_range(k, to, "");
                d.replace_range(from, i, "");
            });
            len = new.chars().count();
            let start = a + t[..lead].chars().count();
            let sign = trimmed.chars().count() - trimmed[open.len()..].trim_start_matches(' ').chars().count();
            p = moved(p, start, start + sign.min(open.chars().count() + 1), 0).min(start + inner.chars().count());
        } else {
            let new = format!("{open} {t} {close}");
            doc.transaction(|d| {
                d.replace_range(b, b, &format!(" {close}"));
                d.replace_range(a, a, &format!("{open} "));
            });
            len = new.chars().count();
            p = moved(p, a, a, open.chars().count() + 1);
        }
        if selected {
            doc.select(a, a + len);
        } else {
            doc.set_cursor(p, false);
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
    if anchor == cursor {
        // Behind the same letter: some become two.
        let before: String = t.chars().take(cursor - a).collect();
        doc.set_cursor(a + f(&before).chars().count().min(new.chars().count()), false);
    } else if new.chars().count() == t.chars().count() {
        doc.select(anchor, cursor);
    } else {
        doc.select(a, a + new.chars().count());
    }
}

/// The same at every cursor. A word with several in it is changed once.
pub fn transform_all(doc: &mut Document, f: impl Fn(&str) -> String) {
    if doc.extra.is_empty() {
        return transform(doc, f);
    }
    let all = doc.carets().0;
    let mut parts: Vec<(usize, usize)> = all.iter().map(|c| if c.anchor == c.cursor { doc.word_at(c.cursor) } else { c.range() }).collect();
    parts.sort_unstable();
    let mut joined: Vec<(usize, usize)> = Vec::new();
    for p in parts.into_iter().filter(|p| p.0 < p.1) {
        match joined.last_mut() {
            Some(l) if p.0 < l.1 => l.1 = l.1.max(p.1),
            _ => joined.push(p),
        }
    }
    let size = |s: &str| s.chars().count();
    let text: Vec<(String, String)> = joined.iter().map(|p| doc.rope.slice(p.0..p.1).to_string()).map(|t| (f(&t), t)).collect();
    let mut sums = vec![0isize];
    for (p, (new, _)) in joined.iter().zip(&text) {
        sums.push(sums.last().unwrap() + size(new) as isize - (p.1 - p.0) as isize);
    }
    // Behind the same letter: some become two.
    let go = |p: usize| {
        let i = joined.partition_point(|x| x.1 <= p);
        let inside = joined.get(i).filter(|x| x.0 < p).map(|x| {
            let before: String = text[i].1.chars().take(p - x.0).collect();
            size(&f(&before)).min(size(&text[i].0)) as isize - (p - x.0) as isize
        });
        (p as isize + sums[i] + inside.unwrap_or(0)) as usize
    };
    let after = all.iter().map(|c| crate::document::Caret { anchor: go(c.anchor), cursor: go(c.cursor), goal: None }).collect();
    let edits: Vec<_> = joined.iter().zip(&text).filter(|(_, t)| t.0 != t.1).map(|(p, t)| (p.0, p.1, t.0.clone())).collect();
    if !edits.is_empty() {
        doc.edit_with_carets(edits, after);
    }
}

pub fn title_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    let mut cs = s.chars().peekable();
    while let Some(c) = cs.next() {
        // `don't`, and accents that are chars of their own.
        let inside = matches!(c, '\'' | '\u{2019}') && cs.peek().is_some_and(|n| n.is_alphanumeric()) || unicode_width::UnicodeWidthChar::width(c) == Some(0);
        if !start && inside {
            out.push(c);
        } else if c.is_alphanumeric() {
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
        // The end of the last line is not one more, empty line.
        let n = doc.rope.len_lines();
        let open = n > 1 && doc.rope.line(n - 1).len_chars() == 0;
        (0, n - 1 - open as usize)
    };
    let (s, e) = line_range(doc, l0, l1);
    let text: String = doc.rope.slice(s..e).to_string();
    let lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let new = f(lines).join("\n");
    if new == text {
        return;
    }
    // With everything selected, the next key would replace it all.
    let selected = doc.has_selection();
    let line = doc.line_of(doc.cursor);
    let col = doc.cursor - doc.line_start(line);
    // Lines in another order are no lines that were added or removed.
    let sorted = new.matches('\n').count() == text.matches('\n').count();
    doc.transaction(|d| if sorted { d.replace_range(s, e, &new) } else { swap(d, s, e, &new) });
    if selected {
        doc.select(s, s + new.chars().count());
    } else {
        let p = crate::editor::pos_of(doc, line, col);
        doc.set_cursor(p, false);
    }
}

/// A whole number of any length: without zeros in front, the longer is the greater.
type Digits = (usize, String);

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Number {
    Below(std::cmp::Reverse<(Digits, String)>),
    Above((Digits, String)),
}

fn whole(s: &str) -> Digits {
    let s = s.trim_start_matches('0');
    (s.len(), s.into())
}

fn digits(s: &str) -> usize {
    s.bytes().take_while(u8::is_ascii_digit).count()
}

/// Whether a number begins this line and is below zero, and the line from its
/// first digit on: `-5`, `+5`, `$5`, `-$5`, `€ 5`, `.5`.
fn number_at(line: &str) -> Option<(bool, &str)> {
    let money = |t: &'_ str| t.strip_prefix(|c| matches!(c, '$' | '£' | '¥' | '¢' | '\u{20a0}'..='\u{20cf}')).map_or(t.len(), |t| t.strip_prefix(' ').unwrap_or(t).len());
    let t = line.trim();
    let t = &t[t.len() - money(t)..];
    let below = t.starts_with(['-', '\u{2212}']);
    let t = t.strip_prefix(['-', '+', '\u{2212}']).unwrap_or(t);
    let t = &t[t.len() - money(t)..];
    (digits(t.strip_prefix('.').unwrap_or(t)) > 0).then_some((below, t))
}

/// The digits a number begins with, and those behind each comma: `1,200,000`.
fn groups(t: &str) -> Vec<&str> {
    let mut out = vec![&t[..digits(t)]];
    let mut at = out[0].len();
    while at > 0 && t[at..].starts_with(',') && digits(&t[at + 1..]) > 0 {
        let n = digits(&t[at + 1..]);
        out.push(&t[at + 1..at + 1 + n]);
        at += 1 + n;
    }
    out
}

/// By the number each line begins with; if it is the same, by the rest, with the
/// numbers in it as numbers. Lines without one come last, as they are.
///
/// What a comma or a dot means is decided once for all of the lines: commas are
/// for thousands if none of them can only be one between columns; dots are for
/// parts (1.9 before 1.10) if one line has two of them or is `1. a heading`.
pub fn by_number(lines: Vec<String>) -> Vec<String> {
    let all = || lines.iter().filter_map(|l| number_at(l)).map(|n| n.1);
    let thousands = all().all(|t| {
        let g = groups(t);
        let rest = &t[g.iter().map(|g| g.len() + 1).sum::<usize>() - 1..];
        let rest = rest.strip_prefix('.').map_or(rest, |r| &r[digits(r)..]);
        let column = rest.starts_with(',') && !rest[1..].starts_with(char::is_whitespace);
        g.len() == 1 || g[0].len() <= 3 && !g[0].starts_with('0') && g[1..].iter().all(|g| g.len() == 3) && !column
    });
    let parts = all().any(|t| {
        let n = digits(t);
        let m = digits(t[n..].strip_prefix('.').unwrap_or(""));
        n > 0 && if m > 0 { digits(t[n + 1 + m..].strip_prefix('.').unwrap_or("")) > 0 } else { t[n..].starts_with(". ") }
    });
    let key = |l: &String| {
        let (below, t) = number_at(l)?;
        let g = groups(t);
        let g = if thousands { &g[..] } else { &g[..1] };
        let mut t = &t[g.iter().map(|g| g.len() + 1).sum::<usize>() - 1..];
        let mut more = Vec::new();
        while let Some(r) = t.strip_prefix('.').filter(|r| digits(r) > 0 && (parts || more.is_empty())) {
            more.push(&r[..digits(r)]);
            t = &r[digits(r)..];
        }
        let fraction = if parts { "" } else { more.pop().unwrap_or("").trim_end_matches('0') };
        let n = (whole(&g.concat()), fraction.to_string());
        let n = if below && (n.0.0 > 0 || !n.1.is_empty()) { Number::Below(std::cmp::Reverse(n)) } else { Number::Above(n) };
        let mut rest = Vec::new();
        while !t.is_empty() {
            let a = t.find(|c: char| c.is_ascii_digit()).unwrap_or(t.len());
            let n = digits(&t[a..]);
            rest.push((t[..a].to_string(), whole(&t[a..a + n])));
            t = &t[a + n..];
        }
        Some((n, more.into_iter().map(whole).collect::<Vec<_>>(), rest))
    };
    let mut keyed: Vec<_> = lines.iter().map(|l| key(l)).zip(&lines).collect();
    keyed.sort_by(|a, b| a.0.is_none().cmp(&b.0.is_none()).then_with(|| a.0.cmp(&b.0)));
    keyed.into_iter().map(|k| k.1.clone()).collect()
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
    // From the last to the first, so that each still has its old place.
    let p = edits.iter().rev().fold(cursor, |p, &(a, b)| moved(p, a, b, 0));
    doc.set_cursor(p, false);
}

pub fn join_lines(doc: &mut Document) {
    let (l0, l1) = doc.selected_lines();
    let mut end = None;
    doc.transaction(|d| end = join(d, l0, l1));
    if let Some(p) = end {
        doc.set_cursor(p, false);
    }
}

/// One line of these, or of this one and the next. Returns where it ends.
pub fn join(doc: &mut Document, l0: usize, mut l1: usize) -> Option<usize> {
    if l1 == l0 {
        l1 = (l0 + 1).min(doc.rope.len_lines().saturating_sub(1));
    }
    if l1 == l0 {
        return None;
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
    swap(doc, s, e, &joined);
    Some(s + joined.chars().count())
}

/// Replace a part of the text by one that is partly the same, changing only
/// what differs, so that cursors, bookmarks and folds stay where they belong.
pub fn swap(doc: &mut Document, a: usize, b: usize, new: &str) {
    let old = doc.rope.slice(a..b).to_string();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    if !respace(a, &old, new, &mut edits) {
        by_lines(a, &old, new, &mut edits);
    }
    doc.replace_ranges(edits);
}

/// The edits if only white space differs. `false`: more does.
fn respace(start: usize, old: &str, new: &str, edits: &mut Vec<(usize, usize, String)>) -> bool {
    let had = edits.len();
    let (mut x, mut y, mut at) = (old, new, start);
    loop {
        let run = |s: &str| s.len() - s.trim_start().len();
        let (p, q) = (&x[..run(x)], &y[..run(y)]);
        let n = p.chars().count();
        if p != q {
            // Only the part that differs, so that what is at the edges stays.
            let head = p.chars().zip(q.chars()).take_while(|(a, b)| a == b).count();
            let most = n.min(q.chars().count()) - head;
            let tail = p.chars().rev().zip(q.chars().rev()).take_while(|(a, b)| a == b).count().min(most);
            let to = q.chars().count() - tail;
            edits.push((at + head, at + n - tail, q.chars().skip(head).take(to - head).collect()));
        }
        at += n;
        (x, y) = (&x[p.len()..], &y[q.len()..]);
        match (x.chars().next(), y.chars().next()) {
            (None, None) => return true,
            (Some(c), Some(d)) if c == d => {
                (x, y) = (&x[c.len_utf8()..], &y[c.len_utf8()..]);
                at += 1;
            }
            _ => {
                edits.truncate(had);
                return false;
            }
        }
    }
}

/// The edits by comparing lines. Those that are the same but for white space
/// are found again a little further down.
fn by_lines(start: usize, old: &str, new: &str, edits: &mut Vec<(usize, usize, String)>) {
    use std::hash::{DefaultHasher, Hash, Hasher};
    // Without white space; 0 for an empty line.
    let keys = |lines: &[&str]| -> Vec<u64> {
        let key = |l: &&str| {
            let mut h = DefaultHasher::new();
            l.chars().filter(|c| !c.is_whitespace()).for_each(|c| c.hash(&mut h));
            h.finish().max(1)
        };
        lines.iter().map(|l| if l.trim().is_empty() { 0 } else { key(l) }).collect()
    };
    let (old, new): (Vec<&str>, Vec<&str>) = (old.split_inclusive('\n').collect(), new.split_inclusive('\n').collect());
    let (x, y) = (keys(&old), keys(&new));
    let (mut i, mut j, mut at) = (0, 0, start);
    // Lines that have no counterpart yet: where they begin in both.
    let mut open = (0, 0, start);
    let close = |edits: &mut Vec<_>, open: (usize, usize, usize), i: usize, j: usize, at: usize| {
        if open.0 < i || open.1 < j {
            edits.push((open.2, at, new[open.1..j].concat()));
        }
    };
    while i < x.len() && j < y.len() {
        const FAR: usize = 60;
        let near = |d: usize| (0..=d).map(move |k| (d - k, k)).find(|&(p, q)| x.get(i + p).is_some_and(|a| Some(a) == y.get(j + q) && (*a != 0 || d == 0)));
        let Some((p, q)) = (0..FAR).find_map(near) else {
            at += old[i].chars().count();
            (i, j) = (i + 1, j + 1);
            continue;
        };
        at += old[i..i + p].iter().map(|l| l.chars().count()).sum::<usize>();
        (i, j) = (i + p, j + q);
        close(edits, open, i, j, at);
        if !respace(at, old[i], new[j], edits) {
            edits.push((at, at + old[i].chars().count(), new[j].into()));
        }
        at += old[i].chars().count();
        (i, j) = (i + 1, j + 1);
        open = (i, j, at);
    }
    at += old[i.min(old.len())..].iter().map(|l| l.chars().count()).sum::<usize>();
    close(edits, open, old.len(), new.len(), at);
}

pub fn tabs_to_spaces(doc: &mut Document, tab: usize) {
    replace_all_text(doc, |t| spaced(t, tab));
}

fn spaced(text: &str, tab: usize) -> String {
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
                col += crate::editor::char_cols(c, col, tab);
            }
        }
    }
    out
}

pub fn leading_spaces_to_tabs(doc: &mut Document, tab: usize) {
    let tabbed = |text: &str| {
        text.split('\n').map(|l| {
            let lead = l.chars().take_while(|c| *c == ' ').count();
            format!("{}{}{}", "\t".repeat(lead / tab), " ".repeat(lead % tab), &l[lead..])
        })
        .collect::<Vec<_>>()
        .join("\n")
    };
    replace_all_text(doc, tabbed);
}

/// Change the whole text. The cursor stays where the text before it ends.
fn replace_all_text(doc: &mut Document, f: impl Fn(&str) -> String) {
    let old = doc.rope.to_string();
    let new = f(&old);
    if old == new {
        return;
    }
    let before = doc.rope.slice(..doc.cursor).to_string();
    let p = f(&before).chars().count();
    let len = doc.len_chars();
    doc.transaction(|d| swap(d, 0, len, &new));
    doc.set_cursor(p.min(doc.len_chars()), false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn swapped_in_small_edits() {
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 33) % n
        };
        for _ in 0..4000 {
            let parts = ["a", "b é", "\n", "\n", "\n\n", "  ", "\t", "{", "}", "x;"];
            let mut any = |n: u64| (0..next(n)).map(|_| parts[next(10) as usize]).collect::<Vec<_>>();
            let old = any(14);
            let mut new = old.clone();
            for _ in 0..3 {
                let extra = any(3);
                let at = extra.len().min(new.len());
                new.splice(at..at, extra);
            }
            let (old, new) = (old.concat(), new.concat());
            let mut d = doc(&format!("<{old}>"));
            let n = d.len_chars();
            d.bookmarks = vec![0];
            d.transaction(|d| swap(d, 1, n - 1, &new));
            assert_eq!(d.rope, format!("<{new}>").as_str(), "{old:?}");
            assert!(old == new || d.undo());
            assert_eq!(d.rope, format!("<{old}>").as_str());
        }
        // Lines are found again.
        let mut e = Vec::new();
        by_lines(0, "a\nb\nc\n", "a\nx\n  b\nc,\n", &mut e);
        assert_eq!(e, [(2, 2, "x\n".to_string()), (2, 2, "  ".into()), (4, 6, "c,\n".into())]);
    }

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
