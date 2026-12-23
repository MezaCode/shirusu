//! Help with writing Markdown: lists that go on, bold and italic, links, the
//! headings of a file.

use crate::document::Document;

/// Whether a line opens or closes a code block, given the one that is open.
pub fn fence(line: &str, open: Option<(char, usize)>) -> Option<Option<(char, usize)>> {
    let t = line.trim_start_matches([' ', '>']);
    let c = t.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let n = t.chars().take_while(|x| *x == c).count();
    let rest = &t[n..];
    match open {
        None if n >= 3 && !(c == '`' && rest.contains('`')) => Some(Some((c, n))),
        Some((o, m)) if o == c && n >= m && rest.trim().is_empty() => Some(None),
        _ => None,
    }
}

/// Code blocks, as far as the text was read for them.
#[derive(Clone, Default)]
pub struct Fences {
    /// The line asked about last: the next one is often a little further down.
    last: (usize, Option<(char, usize)>),
    /// What is open before each `EVERY`th line.
    known: Vec<Option<(char, usize)>>,
}

impl Fences {
    const EVERY: usize = 256;

    /// The text changed from this line on.
    pub fn forget(&mut self, line: usize) {
        if line < self.last.0 {
            self.last = Default::default();
        }
        self.known.truncate(line / Self::EVERY + 1);
    }
}

/// Whether this line is in a code block.
pub fn in_code(doc: &Document, line: usize) -> bool {
    let mut f = doc.fences.borrow_mut();
    if f.known.is_empty() {
        f.known.push(None);
    }
    let k = (line / Fences::EVERY).min(f.known.len() - 1);
    let mut from = (k * Fences::EVERY, f.known[k]);
    if f.last.0 <= line && f.last.0 > from.0 {
        from = f.last;
    }
    let (mut l, mut open) = from;
    while l < line {
        open = crate::marks::fence_after(&doc.rope, l, open);
        l += 1;
        if l == f.known.len() * Fences::EVERY {
            f.known.push(open);
        }
    }
    f.last = (line, open);
    open.is_some()
}

/// The part of a line before its text (`  > - [x] `), and what the next line
/// begins with. `None`: neither a list nor a quote.
fn marker(line: &str) -> Option<(usize, String)> {
    let mut at = 0;
    let mut next = String::new();
    let mut any = false;
    let blanks = |s: &str| s.len() - s.trim_start_matches([' ', '\t']).len();
    loop {
        let n = blanks(&line[at..]);
        next += &line[at..at + n];
        at += n;
        if !line[at..].starts_with('>') {
            break;
        }
        next.push('>');
        at += 1;
        any = true;
    }
    let rest = &line[at..];
    // A line across the page is no list.
    let rule = ['-', '*', '_'].iter().any(|c| rest.chars().filter(|x| x == c).count() >= 3 && rest.chars().all(|x| x == *c || x.is_whitespace()));
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let item = if rule {
        None
    } else if rest.starts_with(['-', '*', '+']) {
        Some((1, rest[..1].to_string()))
    } else if (1..=9).contains(&digits) && rest[digits..].starts_with(['.', ')']) {
        let n: u64 = rest[..digits].parse().unwrap_or(0);
        Some((digits + 1, format!("{}{}", n + 1, &rest[digits..digits + 1])))
    } else {
        None
    };
    if let Some((n, text)) = item {
        let gap = blanks(&rest[n..]);
        if gap > 0 {
            next += &text;
            next += &rest[n..n + gap];
            at += n + gap;
            any = true;
            let b = line[at..].as_bytes();
            if b.len() >= 3 && b[0] == b'[' && matches!(b[1], b' ' | b'x' | b'X') && b[2] == b']' && (b.len() == 3 || b[3] == b' ') {
                next += "[ ] ";
                at += b.len().min(4);
            }
        }
    }
    any.then_some((at, next))
}

/// Enter in a list or quote: the next line goes on with it, and an empty item
/// ends it. False: nothing of the kind here.
pub fn newline(doc: &mut Document) -> bool {
    if doc.has_selection() || doc.locked() {
        return false;
    }
    let l = doc.line_of(doc.cursor);
    let (start, end) = (doc.line_start(l), doc.line_end(l));
    if end - start > 100_000 {
        return false;
    }
    let line = doc.rope.slice(start..end).to_string();
    let Some((n, next)) = marker(&line) else { return false };
    let text = start + line[..n].chars().count();
    if doc.cursor < text || in_code(doc, l) {
        return false;
    }
    if line[n..].trim().is_empty() {
        doc.transaction(|d| d.replace_range(start, end, ""));
        doc.set_cursor(start, false);
    } else {
        doc.type_block(&format!("\n{next}"), 0);
    }
    true
}

/// Whether the cursor is where the text of a list item begins: Tab moves the
/// item there.
pub fn at_item(doc: &Document) -> bool {
    let start = doc.line_start_of(doc.cursor);
    if doc.has_selection() || doc.cursor - start > 200 {
        return false;
    }
    let before = doc.rope.slice(start..doc.cursor).to_string();
    let t = before.trim_start();
    !t.is_empty() && !t.starts_with('>') && marker(&before).is_some_and(|(n, _)| n == before.len()) && !in_code(doc, doc.line_of(doc.cursor))
}

/// A letter or sign that the page shows, or something that cannot be parted,
/// such as code.
struct Shown {
    at: (usize, usize),
    text: String,
    /// It has the style that is asked for, and the other one.
    on: bool,
    other: bool,
    blank: bool,
    word: bool,
    line: usize,
    /// The parts it is in, from the outside.
    path: std::rc::Rc<Vec<usize>>,
    /// Where the innermost thing it is in begins, bold and links too; whether
    /// it is plain text there.
    home: (usize, usize),
    plain: bool,
}

/// What Markdown makes of a text. All places are chars.
#[derive(Default)]
struct Page {
    shown: Vec<Shown>,
    /// Where the style that is asked for begins and ends, with its signs.
    styled: Vec<(usize, usize)>,
    /// All other parts, such as links and list items: start, end, how many are
    /// shown in it, and whether signs may go around it.
    parts: Vec<(usize, usize, usize, bool)>,
    /// Code by its indentation.
    indented: Vec<(usize, usize)>,
}

/// `defs`: what stands for the links and notes that are defined elsewhere.
fn page(text: &str, defs: &str, bold: bool) -> Page {
    use pulldown_cmark::{Event, LinkType, Parser, Tag};
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Style,
        Other,
        /// Signs may go around it and into it, or only into it.
        Inline,
        Link,
        Block,
        /// Nothing can be changed in it.
        Whole,
        Hidden,
    }
    let mut out = Page::default();
    let mut open: Vec<Kind> = Vec::new();
    let mut homes: Vec<(usize, usize)> = Vec::new();
    let mut homes_seen = 0;
    let mut path = std::rc::Rc::new(Vec::new());
    let mut line = 0;
    let mut seen = (0, 0);
    let mut char_at = |b: usize| {
        seen = (b, if b >= seen.0 { seen.1 + text[seen.0..b].chars().count() } else { seen.1 - text[b..seen.0].chars().count() });
        seen.1
    };
    let full = format!("{defs}{text}");
    // Text without a break, as the page searches it for tags and addresses:
    // where each sign of it is in `shown`.
    let (mut run, mut from): (String, Vec<(usize, usize)>) = Default::default();
    let mut joined: Vec<(usize, usize, bool)> = Vec::new();
    let mut quote = 0;
    let mut callout = false;
    for (e, bytes) in Parser::new_ext(&full, crate::mddom::options()).into_offset_iter() {
        if bytes.start < defs.len() {
            continue;
        }
        let bytes = bytes.start - defs.len()..bytes.end - defs.len();
        if !matches!(e, Event::Text(_) | Event::SoftBreak) && !run.is_empty() {
            let block_ends = matches!(e, Event::End(pulldown_cmark::TagEnd::Paragraph | pulldown_cmark::TagEnd::Item));
            for (a, b, gone) in crate::mddom::known(&run, std::mem::take(&mut callout), block_ends) {
                let i = from.partition_point(|x| x.0 < a);
                let j = from.partition_point(|x| x.0 < b);
                if i < j {
                    joined.push((from[i].1, from[j - 1].1, gone));
                }
            }
            run.clear();
            from.clear();
        }
        match &e {
            Event::Start(Tag::BlockQuote(_)) => quote = 1,
            Event::Start(Tag::Paragraph) if quote == 1 => {
                quote = 0;
                callout = true;
            }
            // The line break after a title is no end of the text.
            Event::Text(_) | Event::SoftBreak => {}
            _ => (quote, callout) = (0, false),
        }
        let at = (char_at(bytes.start), char_at(bytes.end));
        let has = |k: Kind| open.contains(&k);
        let closed = has(Kind::Whole) || has(Kind::Hidden);
        let linked = has(Kind::Link);
        let mut show = |at, text: &str, blank, word, path: &std::rc::Rc<Vec<usize>>| {
            out.shown.push(Shown { at, text: text.into(), on: open.contains(&Kind::Style), other: open.contains(&Kind::Other), blank, word, line, path: path.clone(), home: homes.last().copied().unwrap_or_default(), plain: !linked && !word || !linked && text.chars().count() == 1 });
        };
        match e {
            Event::Start(t) => {
                if matches!(t, Tag::CodeBlock(pulldown_cmark::CodeBlockKind::Indented)) {
                    out.indented.push(at);
                }
                let kind = match t {
                    Tag::Strong if bold => Kind::Style,
                    Tag::Emphasis if !bold => Kind::Style,
                    Tag::Strong | Tag::Emphasis => Kind::Other,
                    Tag::Strikethrough => Kind::Inline,
                    Tag::Link { link_type: LinkType::Inline | LinkType::Reference, .. } => Kind::Link,
                    // Their text is also their address.
                    Tag::Link { .. } | Tag::Image { .. } => Kind::Whole,
                    Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_) => Kind::Hidden,
                    _ => Kind::Block,
                };
                if kind == Kind::Whole && !closed {
                    show(at, &text[bytes], false, true, &path);
                }
                match kind {
                    Kind::Style => out.styled.push(at),
                    _ => {
                        out.parts.push((at.0, at.1, 0, kind != Kind::Block));
                        std::rc::Rc::make_mut(&mut path).push(out.parts.len() - 1);
                    }
                }
                open.push(kind);
                homes_seen += 1;
                homes.push((homes_seen, at.0));
            }
            Event::End(_) => {
                homes.pop();
                if open.pop().is_some_and(|k| k != Kind::Style) {
                    std::rc::Rc::make_mut(&mut path).pop();
                }
            }
            _ if closed => {}
            Event::Text(t) if text[bytes.clone()] == *t => {
                // The sign that makes a star a star belongs to it.
                let escaped = usize::from(text[..bytes.start].ends_with('\\') && t.starts_with(|c: char| c.is_ascii_punctuation()));
                for (i, (k, c)) in t.char_indices().enumerate() {
                    if !linked {
                        from.push((run.len() + k, 0));
                    }
                    show((at.0 + i - if i == 0 { escaped } else { 0 }, at.0 + i + 1), c.encode_utf8(&mut [0; 4]), c.is_whitespace(), c.is_alphanumeric(), &path);
                }
                if !linked {
                    let n = t.chars().count();
                    let k = from.len() - n;
                    let first = out.shown.len() - n;
                    from[k..].iter_mut().enumerate().for_each(|(i, x)| x.1 = first + i);
                    run.push_str(&t);
                }
            }
            Event::Text(t) => {
                show(at, &text[bytes], false, false, &path);
                if !linked {
                    from.push((run.len(), out.shown.len() - 1));
                    run.push_str(&t);
                }
            }
            Event::InlineHtml(_) => show(at, &text[bytes], false, false, &path),
            Event::Code(_) | Event::InlineMath(_) | Event::DisplayMath(_) | Event::FootnoteReference(_) => show(at, &text[bytes], false, true, &path),
            Event::SoftBreak | Event::HardBreak => {
                line += 1;
                if matches!(e, Event::SoftBreak) && !run.is_empty() {
                    run.push('\n');
                }
            }
            _ => {}
        }
    }
    // A tag or an address is one thing, and a name nothing that is shown.
    if !joined.is_empty() {
        let mut next = joined.into_iter().peekable();
        let old = std::mem::take(&mut out.shown);
        for (i, s) in old.into_iter().enumerate() {
            while next.next_if(|j| j.1 < i).is_some() {}
            match next.peek() {
                Some(&(a, _, gone)) if a <= i => {
                    if gone {
                    } else if a == i {
                        out.shown.push(Shown { word: true, blank: false, ..s });
                    } else if let Some(l) = out.shown.last_mut() {
                        l.at.1 = s.at.1;
                        l.text += &s.text;
                    }
                }
                _ => out.shown.push(s),
            }
        }
    }
    highlights(&mut out);
    for s in &out.shown {
        s.path.iter().for_each(|&p| out.parts[p].2 += 1);
    }
    out
}

/// `==words==` is a part as `~~words~~` is: its signs are not shown. The same
/// rules as in `mddom::marks`.
fn highlights(page: &mut Page) {
    let eq = |s: &Shown| s.plain && s.text == "=";
    if !page.shown.iter().any(eq) {
        return;
    }
    let shown = &page.shown;
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    let mut open: std::collections::HashMap<usize, usize> = Default::default();
    let mut i = 0;
    while i < shown.len() {
        if !eq(&shown[i]) {
            i += 1;
            continue;
        }
        let home = shown[i].home;
        let goes_on = |k: usize| shown.get(k).is_some_and(|s| s.home == home && s.line == shown[i].line && s.at.0 == shown[k - 1].at.1);
        let mut j = i + 1;
        while goes_on(j) && eq(&shown[j]) {
            j += 1;
        }
        if j == i + 2 {
            let opens = match shown.get(j) {
                Some(s) if s.home == home => s.line == shown[i].line && !(s.blank && s.at.0 == shown[j - 1].at.1),
                _ => true,
            };
            let closes = i > 0 && shown[i - 1].at.0 >= home.1 && shown[i - 1].line == shown[i].line && !shown[i - 1].blank;
            match open.get(&home.0).copied() {
                Some(o) if closes && i > o + 2 => {
                    pairs.push((o, i));
                    open.remove(&home.0);
                }
                None if opens => drop(open.insert(home.0, i)),
                _ => {}
            }
        }
        i = j;
    }
    pairs.sort_unstable();
    let mut gone = vec![false; page.shown.len()];
    for (o, c) in pairs {
        let deep = page.shown[o].path.len();
        page.parts.push((page.shown[o].at.0, page.shown[c + 1].at.1, 0, true));
        let id = page.parts.len() - 1;
        for s in &mut page.shown[o + 2..c] {
            std::rc::Rc::make_mut(&mut s.path).insert(deep, id);
        }
        [o, o + 1, c, c + 1].into_iter().for_each(|k| gone[k] = true);
    }
    let mut gone = gone.into_iter();
    page.shown.retain(|_| !gone.next().unwrap());
}

/// Where signs go so that all of `list` has the style. A part that is only
/// partly in it is gone into. `tight` 1: from word to word, 2: also inside of
/// links and the like.
fn around(page: &Page, list: &[&Shown], deep: usize, tight: usize, out: &mut Vec<(usize, usize)>) {
    // From the first to the last thing that is not blank.
    let mut run: Option<(usize, usize)> = None;
    let mut i = 0;
    while i < list.len() {
        let s = list[i];
        let mut n = 1;
        let mut add = |at: (usize, usize)| run = Some((run.map_or(at.0, |r| r.0), at.1));
        match s.path.get(deep) {
            None if s.word || !s.blank && tight == 0 => add(s.at),
            None => {}
            Some(id) => {
                n = list[i..].iter().take_while(|s| s.path.get(deep) == Some(id)).count();
                let (a, b, all, inline) = page.parts[*id];
                if inline && n == all && tight < 2 {
                    add((a, b));
                } else {
                    out.extend(run.take());
                    around(page, &list[i..i + n], deep + 1, tight, out);
                }
            }
        }
        i += n;
    }
    out.extend(run);
}

/// The lines that decide how these are read: up to an empty line, or to one
/// that belongs to nothing before it.
fn paragraph(doc: &Document, names: &Names, l0: usize, l1: usize) -> (usize, usize) {
    let top = names.front(doc).min(l0);
    let line = |l: usize| doc.rope.line(l).chars().take(200).collect::<String>();
    let empty = |l: usize| line(l).trim().is_empty();
    let (mut a, mut b) = (l0, l1);
    while a > top && (!empty(a - 1) || line(a).starts_with([' ', '\t'])) {
        a -= 1;
    }
    // From top to bottom: going up, each line would be asked for from far above.
    a = (a..l0).filter(|&l| in_code(doc, l)).last().map_or(a, |l| l + 1);
    while b + 1 < doc.rope.len_lines() && !empty(b + 1) {
        b += 1;
    }
    // Half of a comment is none.
    for p in names.apart(doc) {
        if p.0 >= top && p.0 < a && a <= p.1 {
            a = p.0;
        }
        if p.0 <= b && b < p.1 {
            b = p.1;
        }
    }
    (doc.line_start(a), doc.line_end(b))
}

/// What is looked up in the whole file only once.
#[derive(Default)]
struct Names {
    /// The names of links and notes that it defines, `bare` and as written.
    defined: std::cell::OnceCell<Vec<(String, String)>>,
    /// Lines that are left alone: the properties at the top, and HTML and
    /// comments that go on after an empty line.
    apart: std::cell::OnceCell<Vec<(usize, usize)>>,
    /// How much was read to do a selection by halves, in chars.
    read: std::cell::Cell<usize>,
    /// Something was left as it is because it took too long.
    stopped: std::cell::Cell<bool>,
}

/// So much is read at most for one press. Each half is read with all of its
/// paragraph, so a long text without empty lines would take minutes.
const MOST_READ: usize = 600_000;

impl Names {
    fn new() -> Self {
        Self::default()
    }

    fn apart(&self, doc: &Document) -> &[(usize, usize)] {
        self.apart.get_or_init(|| {
            use pulldown_cmark::{Event, Parser, Tag};
            let mut out = Vec::new();
            let top = doc.rope.line(0).chars().take(5).collect::<String>().trim_end() == "---";
            let goes_on = regex::Regex::new(r"(?i)<(!--|pre|script|style|textarea)").unwrap();
            let html = doc.rope.lines().any(|l| l.chars().find(|c| !" >".contains(*c)) == Some('<') && goes_on.is_match(&l.chars().take(200).collect::<String>()));
            let hidden = doc.rope.lines().any(|l| l.chars().find(|c| !c.is_whitespace()) == Some('%') && l.chars().take(1000).collect::<String>().trim_start().starts_with("%%"));
            if !top && !html && !hidden {
                return out;
            }
            let text = doc.rope.to_string();
            let mut from = 0;
            if top {
                let (props, body) = crate::markdown::front_matter(&text);
                if !props.is_empty() {
                    from = text.len() - body.len();
                    out.push((0, doc.rope.byte_to_line(from - 1)));
                }
            }
            if html {
                for (e, at) in Parser::new_ext(&text[from..], crate::mddom::options()).into_offset_iter() {
                    let t = &text[from..][at.clone()];
                    if matches!(e, Event::Start(Tag::HtmlBlock)) && t.trim_end().lines().any(|l| l.trim().is_empty()) {
                        let line = |b: usize| doc.rope.byte_to_line(from + b);
                        out.push((line(at.start), line(at.start + t.trim_end().len())));
                    }
                }
            }
            if hidden {
                // %% comments %% over several lines, as `mddom` takes them.
                let first = doc.rope.byte_to_line(from);
                let mut began = None;
                for (i, l) in text.split('\n').enumerate().skip(first).filter(|l| l.1.contains("%%")) {
                    match began.take() {
                        Some(b) if (b..i).any(|k| doc.rope.line(k).chars().all(char::is_whitespace)) => out.push((b, i)),
                        Some(_) => {}
                        None if l.trim().starts_with("%%") && l.matches("%%").count() == 1 && !in_code(doc, i) => began = Some(i),
                        None => {}
                    }
                }
                out.sort_unstable();
            }
            out
        })
    }

    /// The first line after the properties.
    fn front(&self, doc: &Document) -> usize {
        self.apart(doc).first().filter(|p| p.0 == 0 && doc.rope.line(0).char(0) == '-').map_or(0, |p| p.1 + 1)
    }

    fn alone(&self, doc: &Document, l0: usize, l1: usize) -> bool {
        self.apart(doc).iter().any(|p| p.0 <= l0 && l1 <= p.1)
    }
}

/// The definitions of the links and notes that this text may name, to be put
/// before it. One too many does no harm, as the file has it; without one that is
/// used its link is taken for text, and so is every page it is compared with.
/// So names are compared without all that Markdown may leave out or change in
/// them: blanks, line breaks, the signs of a quote, `\`, and case.
/// They stand before the text because its end may be in the middle of code.
fn definitions(doc: &Document, names: &Names, text: &str) -> String {
    if !text.contains('[') {
        return String::new();
    }
    let all = names.defined.get_or_init(|| crate::mddom::defined(&doc.rope.to_string()).into_iter().map(|n| (bare(&format!("[{n}]")), n)).collect());
    if all.is_empty() {
        return String::new();
    }
    let text = bare(text);
    let (notes, links): (Vec<&str>, Vec<&str>) = all.iter().filter(|n| text.contains(&n.0)).map(|n| n.1.as_str()).partition(|n| n.starts_with('^'));
    let mut out: String = notes.iter().chain(&links).map(|n| format!("[{n}]: x\n\n")).collect();
    if !notes.is_empty() {
        // Text that is indented would go on with the last note.
        out += "[shirusu-end]: x\n\n";
    }
    out
}

fn bare(s: &str) -> String {
    // Three times: `ß`, `ẞ` and `SS` are one to Markdown.
    let kept = s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '>' | '\\'));
    kept.flat_map(char::to_lowercase).flat_map(char::to_uppercase).flat_map(char::to_lowercase).collect()
}

/// What is chosen: from, to, the cursor; whether it is selected, in one line.
#[derive(Clone, Copy)]
struct Choice {
    a: usize,
    b: usize,
    cursor: usize,
    selected: bool,
    one_line: bool,
}

enum Did {
    /// Nothing of it is shown on the page. Those in code by indentation.
    Hidden(Vec<usize>),
    /// It cannot be done (for all of them at once). Whether the first was to
    /// lose it.
    Not(bool),
    /// Edits from top to bottom, anchor and cursor of each, and those of which
    /// nothing is shown that are in code by indentation.
    Done(Vec<(usize, usize, String)>, Vec<(usize, usize)>, Vec<usize>),
}

/// Make the selection or the word bold or italic, or take that away if all of
/// it is. What it is now, and what it becomes, is only what the page shows:
/// stars that are text there stay as they are.
pub fn toggle(doc: &mut Document, sign: &str) {
    toggle_with(doc, sign, &Names::new());
}

fn toggle_with(doc: &mut Document, sign: &str, names: &Names) {
    if doc.locked() {
        return;
    }
    let Some(mut c) = choice(doc, doc.anchor, doc.cursor) else {
        return signs(doc, sign, names);
    };
    let (mut l0, l1) = doc.lines_between(c.a, c.b);
    // It begins behind what is left alone: properties, HTML, code.
    while l0 <= l1 {
        match names.apart(doc).iter().find(|p| p.0 <= l0 && l0 <= p.1) {
            Some(p) => l0 = p.1 + 1,
            None if in_code(doc, l0) => l0 += 1,
            None => break,
        }
    }
    if l0 > l1 {
        return;
    }
    c.a = c.a.max(doc.line_start(l0));
    let part = paragraph(doc, names, l0, l1);
    match one(doc, sign, names, part, c, None, usize::MAX) {
        Did::Hidden(l) if !l.is_empty() => {
            // Code by its indentation only: as if the line were a text of its own.
            let (s, e) = (doc.line_start(l0), doc.line_end(l0));
            let s = (s..e).find(|&p| !doc.char_at(p).is_some_and(char::is_whitespace)).unwrap_or(e);
            if l0 == l1 && s < c.b {
                one(doc, sign, names, (s, e), c, None, usize::MAX);
            }
        }
        // Not all of it at once: as much of it as can be done.
        Did::Not(away) if l0 < l1 => {
            let (mut a, len) = (c.a, doc.len_chars());
            let (anchor, cursor) = (doc.anchor, doc.cursor);
            let was = doc.revision;
            doc.transaction(|d| by_lines(d, sign, names, &mut a, c.b, (l0, l1), away));
            // All that can have it has it: take it away.
            if doc.revision == was && !away && !names.stopped.get() {
                doc.transaction(|d| by_lines(d, sign, names, &mut a, c.b, (l0, l1), true));
            }
            let b = c.b + doc.len_chars() - len;
            if anchor < cursor { doc.select(a, b) } else { doc.select(b, a) }
        }
        _ => {}
    }
}

fn between_blanks(doc: &Document, p: usize) -> bool {
    let blank = |c: Option<char>| c.is_none_or(|c| c.is_whitespace() || c == '|');
    blank(doc.char_at(p)) && (p == 0 || blank(doc.char_at(p - 1)))
}

/// At a cursor that is at no word: signs to type between.
fn signs(doc: &mut Document, sign: &str, names: &Names) {
    let l = doc.line_of(doc.cursor);
    // Those of the last press, with nothing between them.
    let (p, n) = (doc.cursor, sign.len());
    let stars = |at: &dyn Fn(usize) -> Option<usize>| (0..4).take_while(|&i| at(i).and_then(|p| doc.char_at(p)) == Some('*')).count();
    let (x, y) = (stars(&|i| p.checked_sub(i + 1)), stars(&|i| Some(p + i)));
    let edge = |c: Option<char>| !c.is_some_and(|c| c.is_alphanumeric() || c == '*');
    if x == y && (x == n || x == 3) && edge(p.checked_sub(x + 1).and_then(|p| doc.char_at(p))) && edge(doc.char_at(p + y)) && !in_code(doc, l) && !names.alone(doc, l, l) {
        doc.transaction(|d| d.replace_range(p - n, p + n, ""));
        return doc.set_cursor(p - n, false);
    }
    if !names.alone(doc, l, l) && !separates(doc, l) {
        doc.type_block(&format!("{sign}{sign}"), sign.chars().count());
    }
}

/// The line `|---|:-:|` between the heading of a table and its rows.
fn separates(doc: &Document, l: usize) -> bool {
    let line = |l: usize| doc.rope.line(l).chars().take(2000).collect::<String>();
    let t = line(l);
    let t = t.trim_start_matches([' ', '>', '\t']).trim_end();
    l > 0 && t.contains('|') && t.contains('-') && t.chars().all(|c| "|-: \t".contains(c)) && line(l - 1).contains('|')
}

/// One choice in this part of the text.
fn one(doc: &mut Document, sign: &str, names: &Names, part: (usize, usize), c: Choice, away: Option<bool>, most: usize) -> Did {
    let text = doc.rope.slice(part.0..part.1).to_string();
    let did = restyle(&text, &definitions(doc, names, &text), sign, &[c.within(part.0)], away, most);
    if let Did::Done(edits, at, _) = &did {
        doc.transaction(|d| edits.iter().rev().for_each(|e| d.replace_range(e.0 + part.0, e.1 + part.0, &e.2)));
        let (x, y) = (at[0].0 + part.0, at[0].1 + part.0);
        if x == y { doc.set_cursor(x, false) } else { doc.select(x, y) }
    }
    did
}

/// The lines of a selection by halves, the last first, so that what is above
/// stays where it is.
fn by_lines(d: &mut Document, sign: &str, names: &Names, a: &mut usize, b: usize, (l0, l1): (usize, usize), away: bool) {
    let c = Choice { a: d.line_start(l0).max(*a), b: d.line_end(l1).min(b), cursor: 0, selected: true, one_line: l0 == l1 };
    if c.a >= c.b || in_code(d, l0) && l0 == l1 {
        return;
    }
    if names.read.get() > MOST_READ {
        return names.stopped.set(true);
    }
    if !in_code(d, l0) {
        let part = paragraph(d, names, l0, l1);
        let text = d.rope.slice(part.0..part.1).to_string();
        names.read.set(names.read.get() + part.1 - part.0);
        match restyle(&text, &definitions(d, names, &text), sign, &[c.within(part.0)], Some(away), if l0 < l1 { 1 } else { usize::MAX }) {
            Did::Done(edits, ..) => {
                for e in edits.iter().rev() {
                    let (x, y) = (e.0 + part.0, e.1 + part.0);
                    d.replace_range(x, y, &e.2);
                    if x < *a {
                        *a = *a + e.2.len() - (y - x);
                    }
                }
                return;
            }
            Did::Not(_) if l0 < l1 => {
                let k = part.0;
                if let Some(edits) = line_by_line(&text, &definitions(d, names, &text), sign.len(), (c.a - k, c.b - k), away) {
                    for e in edits.iter().rev() {
                        d.replace_range(e.0 + k, e.1 + k, e.2);
                        if e.0 + k < *a {
                            *a = *a + e.2.len() - (e.1 - e.0);
                        }
                    }
                    return;
                }
            }
            _ => return,
        }
    }
    let m = (l0 + l1) / 2;
    by_lines(d, sign, names, a, b, (m + 1, l1), away);
    by_lines(d, sign, names, a, b, (l0, m), away);
}

impl Choice {
    fn within(self, from: usize) -> Choice {
        Choice { a: self.a.max(from) - from, b: self.b - from, cursor: self.cursor.max(from) - from, ..self }
    }
}

/// `None`: a cursor that is at no word.
fn choice(doc: &Document, anchor: usize, cursor: usize) -> Option<Choice> {
    let selected = anchor != cursor;
    let (a, b) = if selected { (anchor.min(cursor), anchor.max(cursor)) } else { doc.word_at(cursor) };
    if !selected && !(a..b).any(|p| doc.char_at(p).is_some_and(char::is_alphanumeric)) {
        return None;
    }
    let (l0, l1) = doc.lines_between(a, b);
    Some(Choice { a, b, cursor, selected, one_line: l0 == l1 })
}

/// The same at every cursor. Those in one paragraph are done together.
/// False: some of it was not tried, as that would take too long.
pub fn toggle_all(doc: &mut Document, sign: &str) -> bool {
    let names = Names::new();
    if doc.extra.is_empty() || doc.locked() {
        toggle_with(doc, sign, &names);
        return !names.stopped.get();
    }
    doc.at_all(|d, n| {
        let mut i = 0;
        while i < n {
            // As many as are in the paragraph of the first.
            let mut j = i + 1;
            let (mut words, mut bare) = (vec![i], Vec::new());
            let c = d.each_at(i);
            if let Some(c) = choice(d, c.0, c.1)
                && let (l0, l1) = d.lines_between(c.a, c.b)
                && !in_code(d, l0)
                && !names.alone(d, l0, l1)
                && l0 >= names.front(d)
            {
                let end = paragraph(d, &names, l0, l1).1;
                let mut l = l1;
                while j < n {
                    let c = d.each_at(j);
                    match choice(d, c.0, c.1) {
                        // At no word: signs are put in there, before the rest is read.
                        // Beside a sign it may be at a word once that is gone.
                        None if c.1 <= end && between_blanks(d, c.1) => bare.push(j),
                        Some(c) if c.b <= end => {
                            let (l0, l1) = d.lines_between(c.a, c.b);
                            if (l..=l0).any(|l| in_code(d, l)) {
                                break;
                            }
                            l = l1;
                            words.push(j);
                        }
                        _ => break,
                    }
                    j += 1;
                }
            }
            bare.into_iter().for_each(|k| d.at_one(k, |d| signs(d, sign, &names)));
            together(d, sign, &names, &words);
            i = j;
        }
    });
    !names.stopped.get()
}

/// For these cursors, which are in one paragraph.
fn together(d: &mut Document, sign: &str, names: &Names, which: &[usize]) {
    if let [k] = which {
        return d.at_one(*k, |d| toggle_with(d, sign, names));
    }
    let list: Vec<Choice> = which.iter().filter_map(|&k| choice(d, d.each_at(k).0, d.each_at(k).1)).collect();
    if list.len() == which.len() {
        let l0 = d.line_of(list[0].a);
        let l1 = d.lines_between(list[0].a, list[list.len() - 1].b).1;
        let (from, to) = paragraph(d, names, l0, l1);
        let text = d.rope.slice(from..to).to_string();
        let rel: Vec<Choice> = list.iter().map(|c| c.within(from)).collect();
        let later = match restyle(&text, &definitions(d, names, &text), sign, &rel, None, 1) {
            Did::Done(edits, at, later) => {
                d.replace_ranges(edits.into_iter().map(|e| (e.0 + from, e.1 + from, e.2)).collect());
                at.into_iter().zip(which).for_each(|(p, &k)| d.set_each(k, p.0 + from, p.1 + from));
                Some(later)
            }
            Did::Hidden(later) => Some(later),
            Did::Not(_) => None,
        };
        if let Some(later) = later {
            return later.into_iter().for_each(|k| d.at_one(which[k], |d| toggle_with(d, sign, names)));
        }
    }
    // One of them is in the way: halves.
    let (x, y) = which.split_at(which.len() / 2);
    together(d, sign, names, x);
    together(d, sign, names, y);
}

/// How signs can be set: underscores, how tight (as in `around`), and whether
/// also those right beside it are set anew.
type Way = (bool, usize, bool);
const WAYS: [Way; 12] = [
    (false, 0, false), (false, 1, false), (false, 0, true), (false, 1, true),
    (true, 0, false), (true, 1, false), (true, 0, true), (true, 1, true),
    (false, 2, false), (true, 2, false), (false, 2, true), (true, 2, true),
];

/// Start, end, new text; and whether it opens.
type Change = (usize, usize, &'static str, bool);

/// The changes that give the style to all in `ends` that shall have it.
fn changes(now: &Page, want: &[bool], ends: &[(usize, usize)], n: usize, (under, tight, beside): Way) -> Vec<Change> {
    let sign = &if under { "__" } else { "**" }[..n];
    // The signs of all that is changed are set anew; if there is no other way,
    // also those right beside it. Then come the pieces that shall have it, each
    // in one line.
    // Two in one thing that cannot be parted are one.
    let mut zones: Vec<(usize, usize)> = Vec::new();
    for z in ends {
        match zones.last_mut() {
            Some(l) if z.0 < l.1 => l.1 = l.1.max(z.1),
            _ => zones.push(*z),
        }
    }
    let mut signs = vec![false; now.styled.len()];
    loop {
        let mut more = false;
        for (s, taken) in now.styled.iter().zip(&mut signs).filter(|(_, t)| !**t) {
            let i = zones.partition_point(|z| if beside { z.1 < s.0 } else { z.1 <= s.0 });
            let j = zones.partition_point(|z| if beside { z.0 <= s.1 } else { z.0 < s.1 });
            if i < j {
                *taken = true;
                more = true;
                let z = (zones[i].0.min(s.0), zones[j - 1].1.max(s.1));
                zones.splice(i..j, [z]);
            }
        }
        if !more {
            break;
        }
    }
    let mut pieces: Vec<Vec<&Shown>> = Vec::new();
    for z in &zones {
        let i = now.shown.partition_point(|s| s.at.1 <= z.0);
        let j = now.shown.partition_point(|s| s.at.0 < z.1).max(i);
        let inside: Vec<(&Shown, bool)> = now.shown[i..j].iter().zip(want[i..j].iter().copied()).collect();
        pieces.extend(inside.chunk_by(|x, y| x.1 == y.1 && x.0.line == y.0.line).filter(|c| c[0].1).map(|c| c.iter().map(|s| s.0).collect::<Vec<_>>()));
    }
    let mut pairs = Vec::new();
    pieces.iter().for_each(|p| around(now, p, 0, tight, &mut pairs));
    let mut edits: Vec<Change> = Vec::new();
    let mut new_ones: std::collections::HashSet<(usize, usize)> = pairs.iter().copied().collect();
    for s in now.styled.iter().zip(&signs).filter(|s| *s.1).map(|s| s.0) {
        // Those that would be put in again stay.
        if !new_ones.remove(&(s.0 + n, s.1 - n)) {
            edits.extend([(s.0, s.0 + n, "", true), (s.1 - n, s.1, "", false)]);
        }
    }
    edits.extend(pairs.iter().filter(|p| new_ones.contains(p)).flat_map(|p| [(p.0, p.0, sign, true), (p.1, p.1, sign, false)]));
    // Where one ends and another begins: first the end.
    edits.sort_by_key(|e| (e.0, e.1, e.3));
    edits
}

/// The text after these, and how far each char goes.
fn changed(old: &[char], edits: &[Change]) -> (String, Vec<isize>) {
    let (mut new, mut at, mut by) = (String::with_capacity(old.len() + 64), 0, 0isize);
    let mut moved = vec![0; old.len()];
    for e in edits {
        new.extend(&old[at..e.0]);
        moved[at..e.0].fill(by);
        new.push_str(e.2);
        by += e.2.len() as isize - (e.1 - e.0) as isize;
        at = e.1;
    }
    new.extend(&old[at..]);
    moved[at..].fill(by);
    (new, moved)
}

/// The same for the lines of a selection from `a` to `b`, where not all can be
/// done at once: each line in its own way, and those that cannot be done stay as
/// they are. One reading tells which lines came out wrong; they go on to the
/// next way, so it takes no more readings than there are ways. `None`: it did
/// not come to an end so.
fn line_by_line(text: &str, defs: &str, n: usize, (a, b): (usize, usize), away: bool) -> Option<Vec<Change>> {
    let now = page(text, defs, n == 2);
    let old: Vec<char> = text.chars().collect();
    let starts: Vec<usize> = std::iter::once(0).chain(old.iter().enumerate().filter(|c| *c.1 == '\n').map(|c| c.0 + 1)).collect();
    let line = |p: usize| starts.partition_point(|s| *s <= p) - 1;
    let of: Vec<usize> = now.shown.iter().map(|s| line(s.at.0)).collect();
    let chosen: Vec<bool> = now.shown.iter().map(|s| s.at.1 > a && s.at.0 < b).collect();
    // What of each line is chosen, and how it is tried.
    let mut ends: Vec<Option<(usize, usize)>> = vec![None; starts.len()];
    for (i, s) in now.shown.iter().enumerate().filter(|(i, s)| chosen[*i] && !s.blank) {
        let e = ends[of[i]].get_or_insert(s.at);
        e.1 = s.at.1;
    }
    let mut way: Vec<usize> = ends.iter().map(|e| if e.is_some() { 0 } else { WAYS.len() }).collect();
    let frame = crate::mddom::frame(&format!("{defs}{text}"));
    // What was read last, and which lines were wrong: often another way sets the
    // same signs, above all where the style is taken away.
    let mut last: Option<(Vec<Change>, Vec<bool>, std::collections::BTreeSet<usize>)> = None;
    for _ in 0..2 * WAYS.len() {
        let want: Vec<bool> = now.shown.iter().enumerate().map(|(i, s)| if chosen[i] && way[of[i]] < WAYS.len() { !away } else { s.on }).collect();
        let mut edits: Vec<Change> = Vec::new();
        for (k, w) in WAYS.into_iter().enumerate() {
            let zones: Vec<(usize, usize)> = ends.iter().zip(&way).filter(|e| *e.1 == k).filter_map(|e| *e.0).collect();
            if !zones.is_empty() {
                edits.extend(changes(&now, &want, &zones, n, w));
            }
        }
        // Signs around two lines were named for both.
        edits.sort_by_key(|e| (e.0, e.1, e.3));
        edits.dedup();
        if edits.windows(2).any(|e| e[0].1 > e[1].0) {
            return None;
        }
        let wrong = match &last {
            Some(l) if l.0 == edits && l.1 == want => l.2.clone(),
            _ => {
                let (new, moved) = changed(&old, &edits);
                let then = page(&new, defs, n == 2);
                let mut wrong = std::collections::BTreeSet::new();
                let mut j = 0;
                // No line break comes or goes.
                let new_starts: Vec<usize> = new.chars().enumerate().filter(|c| c.1 == '\n').map(|c| c.0).collect();
                let new_line = |p: usize| new_starts.partition_point(|s| *s < p);
                for (i, s) in now.shown.iter().enumerate() {
                    let at = s.at.0 as isize + moved[s.at.0];
                    while then.shown.get(j).is_some_and(|t| (t.at.0 as isize) < at) {
                        wrong.insert(new_line(then.shown[j].at.0));
                        j += 1;
                    }
                    match then.shown.get(j).filter(|t| t.at.0 as isize == at) {
                        Some(t) => {
                            j += 1;
                            if t.text != s.text || t.other != s.other || t.on != want[i] && s.word { wrong.insert(of[i]); }
                        }
                        None => _ = wrong.insert(of[i]),
                    }
                }
                then.shown[j..].iter().for_each(|t| _ = wrong.insert(new_line(t.at.0)));
                if wrong.is_empty() {
                    return (crate::mddom::frame(&format!("{defs}{new}")) == frame).then_some(edits);
                }
                last = Some((edits, want, wrong.clone()));
                wrong
            }
        };
        let mut more = false;
        for l in wrong {
            if way[l] < WAYS.len() {
                way[l] += 1;
                more = true;
            }
        }
        if !more {
            return None;
        }
    }
    None
}

/// What to change so that all in `list` gets the style, or loses it.
/// `force`: whether it is taken away; `most`: how many ways are tried.
fn restyle(text: &str, defs: &str, sign: &str, list: &[Choice], force: Option<bool>, most: usize) -> Did {
    let n = sign.len();
    let now = page(text, defs, n == 2);
    let mut want: Vec<bool> = now.shown.iter().map(|s| s.on).collect();
    // The first and the last place of each, and all in order.
    let mut ends: Vec<Option<(usize, usize)>> = Vec::new();
    let mut later = Vec::new();
    let mut first_away = None;
    for (k, c) in list.iter().enumerate() {
        let i = now.shown.partition_point(|s| s.at.1 <= c.a);
        let j = now.shown.partition_point(|s| s.at.0 < c.b).max(i);
        let part = &now.shown[i..j];
        let mut full = part.iter().filter(|s| !s.blank);
        let Some(first) = full.next() else {
            // It stays as it is; the others are done.
            ends.push(None);
            if now.indented.iter().any(|x| x.0 <= c.b && c.a <= x.1) {
                later.push(k);
            }
            continue;
        };
        ends.push(Some((first.at.0, full.next_back().unwrap_or(first).at.1)));
        let full = || part.iter().filter(|s| !s.blank);
        let away = if full().any(|s| s.word) { full().filter(|s| s.word).all(|s| s.on) } else { full().all(|s| s.on) };
        let away = force.unwrap_or(away);
        first_away.get_or_insert(away);
        want[i..j].fill(!away);
    }
    let Some(first_away) = first_away else { return Did::Hidden(later) };
    let old: Vec<char> = text.chars().collect();
    let frame = crate::mddom::frame(&format!("{defs}{text}"));
    // The page has the last word.
    let zones: Vec<(usize, usize)> = ends.iter().flatten().copied().collect();
    let mut tried: Vec<Vec<Change>> = Vec::new();
    for way in WAYS.into_iter().take(most) {
        let edits = changes(&now, &want, &zones, n, way);
        if tried.contains(&edits) {
            continue;
        }
        let (new, moved) = changed(&old, &edits);
        let then = page(&new, defs, n == 2);
        let right = then.shown.len() == now.shown.len() && then.shown.iter().zip(&now.shown).zip(&want).all(|((x, y), on)| x.text == y.text && x.at.0 as isize == y.at.0 as isize + moved[y.at.0] && x.other == y.other && (x.on == *on || !x.word));
        if !right || crate::mddom::frame(&format!("{defs}{new}")) != frame {
            tried.push(edits);
            continue;
        }
        // Where a place goes, and whether it is behind signs put in right there.
        let go = |p: usize, opening: bool, closing: bool| {
            edits.iter().take_while(|e| e.0 <= p).fold(p, |to, e| {
                let before = e.0 < p || e.0 == p && if e.3 { opening } else { closing };
                to + if before { e.2.len() } else { 0 } - (e.1.min(p).max(e.0) - e.0)
            })
        };
        let at = list.iter().zip(&ends).map(|(c, ends)| {
            let Some((lo, hi)) = *ends else {
                let (a, b) = if c.selected { (c.a, c.b) } else { (c.cursor, c.cursor) };
                return (go(a, true, true), go(b, a == b, a == b));
            };
            if !c.selected {
                let p = c.cursor.clamp(lo, hi);
                let p = go(p, p < hi, p < hi);
                (p, p)
            } else if c.one_line {
                (go(lo, true, true), go(hi, false, false))
            } else {
                (go(c.a, false, true), go(c.b, false, true))
            }
        });
        let at = at.collect();
        return Did::Done(edits.iter().map(|e| (e.0, e.1, e.2.to_string())).collect(), at, later);
    }
    Did::Not(first_away)
}

/// The web address a place is in or at the edge of.
fn address_at(doc: &Document, p: usize) -> Option<(usize, usize)> {
    let s = doc.line_start_of(p).max(p.saturating_sub(2000));
    let line: String = doc.rope.slice(s..doc.line_end_of(p).min(p + 2000)).to_string();
    let at = line.char_indices().nth(p - s).map_or(line.len(), |c| c.0);
    let begin = ADDRESSES.iter().filter_map(|a| line[..line.floor_char_boundary(at + a.len())].rfind(a).filter(|i| *i <= at)).max()?;
    let rest = &line[begin..];
    let end = rest.find(|c: char| c.is_whitespace() || "<>\"`|".contains(c)).unwrap_or(rest.len());
    let mut url = &rest[..end];
    // A full stop, or a bracket that was opened before it, is not part of it.
    while let Some(c) = url.chars().next_back() {
        let opened = |o: char, c: char| url.matches(o).count() >= url.matches(c).count();
        if ".,;:!?*'".contains(c) || c == ')' && !opened('(', ')') || c == ']' && !opened('[', ']') {
            url = &url[..url.len() - c.len_utf8()];
        } else {
            break;
        }
    }
    (at <= begin + url.len()).then(|| {
        let a = s + line[..begin].chars().count();
        (a, a + url.chars().count())
    })
}

const ADDRESSES: [&str; 3] = ["http://", "https://", "mailto:"];

/// Make a link of the selection or the word; an address becomes its target.
pub fn link(doc: &mut Document) {
    if doc.locked() {
        return;
    }
    let selected = doc.has_selection();
    let around = if selected { None } else { address_at(doc, doc.cursor) };
    let (mut a, mut b) = if selected { doc.selection() } else { around.unwrap_or_else(|| doc.word_at(doc.cursor)) };
    if around.is_some() && a > 1 && doc.char_at(a - 1) == Some('(') && doc.char_at(a - 2) == Some(']') {
        return; // It is one already.
    }
    let space = |p: usize| doc.char_at(p).is_some_and(char::is_whitespace);
    while a < b && space(a) {
        a += 1;
    }
    while a < b && space(b - 1) {
        b -= 1;
    }
    let t = doc.rope.slice(a..b).to_string();
    let address = !t.contains(char::is_whitespace) && ADDRESSES.iter().any(|p| t.starts_with(p));
    if t.is_empty() && selected {
        return;
    }
    if t.is_empty() || !selected && !t.chars().any(char::is_alphanumeric) {
        return doc.type_block("[]()", 3);
    }
    let new = if address { format!("[]({t})") } else { format!("[{t}]()") };
    let back = if address { new.chars().count() - 1 } else { 1 };
    doc.transaction(|d| d.replace_range(a, b, &new));
    doc.set_cursor(a + new.chars().count() - back, false);
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    pub level: usize,
    pub text: String,
    pub line: usize,
}

pub fn headings(doc: &Document) -> Vec<Heading> {
    let mut out = Vec::new();
    let mut open = None;
    let mut last = String::new();
    // The part with properties at the top, as in the reading view.
    let front = if doc.rope.len_lines() > 1 && doc.rope.line(0).chars().take(5).collect::<String>().trim_end() == "---" {
        let text = doc.rope.to_string();
        let (props, body) = crate::markdown::front_matter(&text);
        if props.is_empty() { 0 } else { text[..text.len() - body.len()].matches('\n').count() }
    } else {
        0
    };
    let plain = |s: &str| {
        let t = s.trim().trim_end_matches('#').trim();
        t.chars().filter(|c| !matches!(c, '*' | '`')).collect::<String>()
    };
    for (i, l) in doc.rope.lines().enumerate() {
        if i < front {
            continue;
        }
        let line: String = l.chars().take(500).collect();
        let line = line.trim_end();
        if let Some(f) = fence(line, open) {
            open = f;
            last.clear();
            continue;
        }
        if open.is_some() {
            continue;
        }
        let t = line.trim_start();
        let deep = line.len() - t.len() > 3;
        let n = t.bytes().take_while(|b| *b == b'#').count();
        let under = !t.is_empty() && (t.bytes().all(|b| b == b'=') || t.bytes().all(|b| b == b'-'));
        if !deep && (1..=6).contains(&n) && (t.len() == n || t[n..].starts_with([' ', '\t'])) {
            out.push(Heading { level: n, text: plain(&t[n..]), line: i });
            last.clear();
        } else if !deep && under && !last.is_empty() {
            out.push(Heading { level: if t.starts_with('=') { 1 } else { 2 }, text: plain(&last), line: i - 1 });
            last.clear();
        } else if deep || marker(line).is_some() || t.starts_with('|') {
            last.clear();
        } else {
            last = t.to_string();
        }
    }
    out
}

/// Signs without a letter or digit are no words.
pub fn words(text: impl Iterator<Item = char>) -> usize {
    let (mut n, mut counted) = (0, false);
    for c in text {
        if c.is_whitespace() {
            counted = false;
        } else if !counted && c.is_alphanumeric() {
            counted = true;
            n += 1;
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(t: &str) -> Document {
        let (a, b) = (t.find('|').unwrap(), t.rfind('|').unwrap());
        let mut d = Document::from_text(t.replace('|', ""), None, "t".into());
        let n = |i: usize| t[..i].replace('|', "").chars().count();
        d.select(n(a), n(b));
        d
    }
    fn shown(d: &Document) -> String {
        let mut s: Vec<char> = d.rope.chars().collect();
        s.insert(d.cursor, '|');
        if d.anchor != d.cursor {
            s.insert(if d.anchor < d.cursor { d.anchor } else { d.anchor + 1 }, '|');
        }
        s.into_iter().collect()
    }

    #[test]
    fn lists_go_on() {
        for (from, to) in [
            ("- a|", "- a\n- |"),
            ("  * é|b", "  * é\n  * |b"),
            ("9. a|", "9. a\n10. |"),
            ("1) a|", "1) a\n2) |"),
            ("- [x] done|", "- [x] done\n- [ ] |"),
            ("> said|", "> said\n> |"),
            ("> - a|", "> - a\n> - |"),
            // An empty one ends the list.
            ("- a\n- |", "- a\n|"),
            ("- a\n- [ ] |\nb", "- a\n|\nb"),
            ("> a\n> |", "> a\n|"),
        ] {
            let mut d = doc(from);
            assert!(newline(&mut d), "{from}");
            assert_eq!(shown(&d), to, "{from}");
            assert!(d.undo());
            assert_eq!(d.rope.to_string(), from.replace('|', ""));
        }
        for no in ["a|", "|- a", "-|", "---|", "- - -|", "* * *|", "2026.|", "-a|", "**b**|", "```\n- a|\n```", "~~~\n> a|", "#|", "1234567890. a|"] {
            let mut d = doc(no);
            assert!(!newline(&mut d), "{no}");
        }
        assert!(newline(&mut doc("```\nx\n```\n- a|")));
        assert!(at_item(&doc("- |")) && at_item(&doc("  1. |a")) && at_item(&doc("- [ ] |")));
        assert!(!at_item(&doc("- a|")) && !at_item(&doc("|- a")) && !at_item(&doc("> |")) && !at_item(&doc("|")));
    }

    #[test]
    fn bold_and_italic() {
        for (sign, from, to) in [
            ("**", "a wo|rd b", "a **wo|rd** b"),
            ("**", "a **wo|rd** b", "a wo|rd b"),
            ("**", "|a b |c", "**|a b|** c"),
            ("**", "**|a b|** c", "|a b| c"),
            ("**", "|**a b**| c", "|a b| c"),
            ("**", "a | b", "a **|** b"),
            ("**", "|", "**|**"),
            ("*", "**|a|**", "***|a|***"),
            ("*", "***|a|***", "**|a|**"),
            ("*", "*|a|*", "|a|"),
            ("**", "*|é|*", "***|é|***"),
            ("**", "|- a\n\n- b\nc|", "|- **a**\n\n- **b**\n**c**|"),
        ] {
            let mut d = doc(from);
            let before = d.rope.to_string();
            toggle(&mut d, sign);
            assert_eq!(shown(&d), to, "{from}");
            assert!(d.undo());
            assert_eq!(d.rope.to_string(), before);
        }
    }

    #[test]
    fn links() {
        for (from, to) in [
            ("a |b c| d", "a [b c](|) d"),
            ("se|e", "[see](|)"),
            ("|https://a.b/c|", "[|](https://a.b/c)"),
            ("a |", "a [|]()"),
            ("(see https://a.b/|c).", "(see [|](https://a.b/c))."),
            ("|https://a.b/(c) d", "[|](https://a.b/(c)) d"),
            ("[x](https://a.|b)", "[x](https://a.|b)"),
            ("https://a.b so|me", "https://a.b [some](|)"),
        ] {
            let mut d = doc(from);
            link(&mut d);
            assert_eq!(shown(&d), to, "{from}");
        }
    }

    #[test]
    fn headings_of_a_file() {
        let d = Document::from_text("---\ntitle: x\n---\n# One **b** #\ntext\n## `Two`\n```\n# no\n```\nThree\n---\n\n---\n- a\n---\n#no\n    # no\n\nFour\n====\n######\n".into(), None, "t".into());
        let h: Vec<(usize, String, usize)> = headings(&d).into_iter().map(|h| (h.level, h.text, h.line)).collect();
        let w = |a: usize, b: &str, c: usize| (a, b.to_string(), c);
        assert_eq!(h, [w(1, "One b", 3), w(2, "Two", 5), w(2, "Three", 9), w(1, "Four", 18), w(6, "", 20)]);
        assert_eq!(words("# Don't stop — *now*, é 12\n\n- x".chars()), 6);
    }
}
