//! Proofs for round 17, part b, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; bx are found while proving.
//! Run each in its own process: they share one session folder per process.
use super::feat_files::{click, open60};
use super::regress2::{C, H, N, file};
use super::ui_tests::{press, text};
use super::*;
use crate::document::{Caret, Document};

const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

// ------------------------------------------------------------------ helpers

/// The window with one file, the keyboard in its text.
fn with(name: &str, t: &str) -> H {
    let mut h = open60(vec![file(&format!("r17b-{name}"), name, t)]);
    h.state_mut().settings.editor.insert_spaces = true;
    h.state_mut().settings.editor.tab_width = 4;
    let id = h.state().editor.id();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(3);
    assert!(text(&h) == t && h.state().editor_has_focus(&h.ctx), "test setup");
    h
}
fn event(h: &mut H, e: egui::Event) {
    h.event(e);
    h.run_steps(2);
}
fn go(h: &mut H, line: usize, col: usize) {
    let d = h.state_mut().doc_mut();
    let p = editor::pos_of(d, line, col);
    d.set_cursor(p, false);
    h.run_steps(2);
}
fn select(h: &mut H, a: usize, b: usize) {
    h.state_mut().doc_mut().select(a, b);
    h.run_steps(2);
}
fn carets(h: &mut H, all: Vec<(usize, usize)>, main: usize) {
    let n = all.len();
    h.state_mut().doc_mut().set_carets(all.into_iter().map(|(a, c)| Caret { anchor: a, cursor: c, goal: None }).collect(), main);
    h.run_steps(2);
    assert_eq!(h.state().doc().extra.len() + 1, n, "test setup");
}
/// Cursors at these places (line, column), the last one the main one.
fn cursors(h: &mut H, at: &[(usize, usize)]) {
    let all = at.iter().map(|&(l, c)| editor::pos_of(h.state().doc(), l, c)).map(|p| (p, p)).collect();
    carets(h, all, at.len() - 1);
}
fn line(h: &H) -> usize {
    h.state().doc().line_of(h.state().doc().cursor)
}
fn bookmark(h: &mut H, l: usize) {
    go(h, l, 0);
    press(h, C, Key::F2);
    assert!(h.state().doc().bookmarks.contains(&l), "test setup");
}
fn marks(h: &H) -> Vec<usize> {
    h.state().doc().bookmarks.clone()
}
fn undo(h: &mut H) {
    press(h, C, Key::Z);
}
/// With the bar open: these words, and the button.
fn replace_all(h: &mut H, find: &str, with: &str) {
    if !h.state().replace_open {
        press(h, C, Key::H);
    }
    h.state_mut().search.query.text = find.into();
    h.run_steps(2);
    h.state_mut().search.replace = with.into();
    h.run_steps(1);
    click(h, "Replace All");
}
/// What the clipboard is given by this.
fn clipboard(h: &mut H, f: impl Fn(&mut H)) -> Option<String> {
    f(h);
    let mut last = None;
    for _ in 0..3 {
        h.run_steps(1);
        for c in &h.output().platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                last = Some(t.clone());
            }
        }
    }
    last
}
struct Rnd(u64);
impl Rnd {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
}


fn focus(h: &mut H) {
    let id = h.state().editor.id();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(3);
    assert!(h.state().editor_has_focus(&h.ctx), "test setup");
}
fn ranges(h: &H) -> Vec<(usize, usize)> {
    h.state().doc().carets().0.iter().map(Caret::range).collect()
}
fn copy(h: &mut H) -> String {
    clipboard(h, |h| h.event(egui::Event::Copy)).expect("nothing was copied")
}
fn cut(h: &mut H) -> String {
    clipboard(h, |h| h.event(egui::Event::Cut)).expect("nothing was cut")
}
fn paste(h: &mut H, t: &str) {
    event(h, egui::Event::Paste(t.into()));
}
fn record(h: &mut H, f: impl FnOnce(&mut H)) {
    press(h, CS, Key::R);
    assert!(h.state().recording.is_some(), "test setup");
    f(h);
    press(h, CS, Key::R);
    assert!(h.state().recording.is_none() && !h.state().last_macro.is_empty(), "test setup");
}
/// Where a place of the text is in the window.
fn spot(h: &mut H, p: usize) -> egui::Pos2 {
    h.state_mut().doc_mut().set_cursor(p, false);
    h.run_steps(3);
    h.state().editor.cursor_at.expect("test setup").center()
}
fn mouse(h: &mut H, p: egui::Pos2, down: Option<bool>, m: Modifiers) {
    h.event(egui::Event::ModifiersChanged(m));
    h.event(egui::Event::PointerMoved(p));
    if let Some(pressed) = down {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: m });
    }
    h.run_steps(1);
}
fn drag(h: &mut H, a: egui::Pos2, b: egui::Pos2, m: Modifiers) {
    h.run_steps(40);
    mouse(h, a, Some(true), m);
    for i in 1..=6 {
        mouse(h, a + (b - a) * (i as f32 / 6.0), None, m);
    }
    mouse(h, b, Some(false), m);
    mouse(h, b, None, N);
    h.run_steps(2);
}
fn doc_of(t: &str, lang: &str) -> Document {
    let mut d = Document::from_text(t.into(), None, "t".into());
    d.hl.set_syntax(Some(lang.into()));
    d
}
/// The text with all cursors: `|`, and `«` `»` around what is selected.
fn show(d: &Document) -> String {
    let mut marks: Vec<(usize, char)> = Vec::new();
    for c in d.carets().0 {
        let (a, b) = c.range();
        if a == b { marks.push((a, '|')) } else { marks.extend([(a, '«'), (b, '»')]) }
    }
    let mut out: Vec<char> = d.rope.chars().collect();
    for (p, c) in marks.into_iter().rev() {
        out.insert(p, c);
    }
    out.into_iter().collect()
}
fn toast(h: &H) -> String {
    h.state().toast.as_ref().map_or(String::new(), |t| t.0.clone())
}

/// Every letter and sign on the page (no blanks), whether bold and italic.
fn read(t: &str) -> Vec<(char, bool, bool)> {
    fn walk(n: &crate::mddom::Node, b: bool, i: bool, out: &mut Vec<(char, bool, bool)>) {
        match n {
            crate::mddom::Node::Text(t) => out.extend(t.chars().filter(|c| !c.is_whitespace()).map(|c| (c, b, i))),
            crate::mddom::Node::El(e) => {
                let (b, i) = (b || matches!(e.tag.as_str(), "strong" | "b"), i || matches!(e.tag.as_str(), "em" | "i"));
                e.kids.iter().for_each(|k| walk(k, b, i, out));
            }
        }
    }
    let mut out = Vec::new();
    crate::mddom::parse(t).iter().for_each(|n| walk(n, false, false, &mut out));
    out
}
fn seen(t: &str) -> String {
    read(t).iter().map(|c| c.0).collect()
}
/// What is bold and what is italic, to be read by people.
fn styled(t: &str) -> String {
    let mut out = String::new();
    for (c, b, i) in read(t) {
        out.push(c);
        if b { out.push('\u{332}') }
        if i { out.push('\u{338}') }
    }
    out
}
/// The words `w12` in it: bold and italic, if all of it is.
fn words_of(t: &str) -> std::collections::BTreeMap<String, (bool, bool)> {
    let r = read(t);
    let (mut out, mut i) = (std::collections::BTreeMap::new(), 0);
    while i < r.len() {
        if r[i].0 != 'w' { i += 1; continue; }
        let n = 1 + r[i + 1..].iter().take_while(|c| c.0.is_ascii_digit()).count();
        let all = &r[i..i + n];
        out.insert(all.iter().map(|c| c.0).collect(), (all.iter().all(|c| c.1), all.iter().all(|c| c.2)));
        i += n;
    }
    out
}
fn both_sides(name: &str, t: &str, line: usize, col: usize) -> H {
    let mut h = with(name, t);
    press(&mut h, CA, Key::V);
    press(&mut h, N, Key::F8);
    go(&mut h, line, col);
    h.run_steps(5);
    press(&mut h, N, Key::F8);
    h.run_steps(3);
    assert!(h.state().doc().other_view.is_some(), "test setup");
    h
}
struct Made { t: String, words: usize, glued: bool }
/// Any Markdown: words, stars that are signs or text, links, code, lists.
fn made(r: &mut Rnd) -> Made {
    let (mut t, mut k, mut glued) = (String::new(), 0, false);
    let mut word = |r: &mut Rnd| { k += 1; let _ = r; format!("w{k}") };
    let lines = [1, 1, 1, 2, 3][r.next(5)];
    for l in 0..lines {
        if l > 0 { t += ["\n", "\n", "\n\n"][r.next(3)]; }
        t += ["", "", "", "", "- ", "1. ", "> ", "## "][r.next(8)];
        for i in 0..r.next(6) + 1 {
            if i > 0 { let g = [" ", " ", " ", "", ", ", " - ", ". "][r.next(7)]; glued |= g.is_empty(); t += g; }
            match r.next(17) {
                0..=4 => t += &word(r),
                5 => t += &format!("**{}**", word(r)),
                6 => t += &format!("*{}*", word(r)),
                7 => t += &format!("***{}***", word(r)),
                8 => { let (a, b, c) = (word(r), word(r), word(r)); t += &[format!("**{a} *{b}* {c}**"), format!("*{a} **{b}** {c}*"), format!("**{a} {b} {c}**"), format!("*{a} {b}* {c}")][r.next(4)]; }
                9 => { glued = true; let w = word(r); t += &[format!("*{w}"), format!("**{w}"), format!("{w}*"), format!("{w}**")][r.next(4)]; }
                10 => { glued = true; t += ["*", "**", "\\*", "***"][r.next(4)] }
                11 => { let (a, b) = (word(r), word(r)); t += &[format!("[{a}](u)"), format!("[{a} {b}](u)"), format!("[**{a}** {b}](u)"), format!("**[{a}](u)**")][r.next(4)]; }
                12 => t += &format!("`{}`", word(r)),
                13 => t += &format!("({})", word(r)),
                14 => t += &format!("\"{}\"", word(r)),
                15 => t += &format!("_{}_", word(r)),
                _ => t += &format!("~~{}~~", word(r)),
            }
        }
    }
    Made { t, words: k, glued }
}
/// `¦` cursors, « » selections
fn marked(t: &str, lang: &str) -> Document {
    let mut out = String::new();
    let (mut all, mut n, mut from) = (Vec::new(), 0, 0);
    for c in t.chars() {
        match c {
            '¦' => all.push((n, n)),
            '«' => from = n,
            '»' => all.push((from, n)),
            c => { out.push(c); n += 1 }
        }
    }
    let mut d = doc_of(&out, lang);
    let k = all.len() - 1;
    d.set_carets(all.into_iter().map(|(a, c)| Caret { anchor: a, cursor: c, goal: None }).collect(), k);
    d
}

/// Bold (`**`) or italic at each cursor, one after the other.
fn one_by_one(d: &mut Document, sign: &str) {
    d.one_per_word();
    d.at_each(false, |d, _| crate::mdwrite::toggle(d, sign));
}
/// Every letter with what it is in on the page (links with their address, tags,
/// highlights), but for bold and italic.
fn within(t: &str) -> Vec<(char, String)> {
    fn walk(n: &crate::mddom::Node, at: &str, out: &mut Vec<(char, String)>) {
        match n {
            crate::mddom::Node::Text(t) => out.extend(t.chars().filter(|c| !c.is_whitespace()).map(|c| (c, at.to_string()))),
            crate::mddom::Node::El(e) => {
                let mut to = at.to_string();
                if !matches!(e.tag.as_str(), "strong" | "b" | "em" | "i") {
                    let own: Vec<&str> = e.attrs.iter().filter(|a| ["href", "src", "id", "type"].contains(&a.0.as_str())).map(|a| a.1.as_str()).collect();
                    to += &format!("/{}[{}]", e.tag, own.join(" "));
                }
                e.kids.iter().for_each(|k| walk(k, &to, out));
            }
        }
    }
    let mut out = Vec::new();
    crate::mddom::parse(t).iter().for_each(|n| walk(n, "", &mut out));
    out
}

/// The command, as the menu gives it, but without drawing.
fn command(h: &mut H, d: Document, c: Cmd) -> Document {
    let ctx = h.ctx.clone();
    let s = h.state_mut();
    let i = s.active;
    let old = std::mem::replace(&mut s.docs[i], d);
    s.run(&ctx, c);
    std::mem::replace(&mut s.docs[i], old)
}
fn at_all(t: &str, lang: &str, all: impl Iterator<Item = (usize, usize)>) -> Document {
    let mut d = doc_of(t, lang);
    d.set_carets(all.map(|(a, c)| Caret { anchor: a, cursor: c, goal: None }).collect(), 0);
    d
}
/// The quickest of three, so that a busy computer does not count.
fn quickest(mut f: impl FnMut()) -> Duration {
    (0..3).map(|_| { let t = Instant::now(); f(); t.elapsed() }).min().unwrap()
}
/// What is highlighted, in { }.
fn highlighted(t: &str) -> String {
    let mut out = String::new();
    let mut on = false;
    for (c, at) in within(t) {
        let now = at.contains("/mark");
        if now != on { out.push(if now { '{' } else { '}' }) }
        on = now;
        out.push(c);
    }
    if on { out.push('}') }
    out
}

/// What of the page is bold (or italic) after the command, letter by letter.
fn styled_part(t: &str, bold: bool) -> String {
    read(t).iter().filter(|c| if bold { c.1 } else { c.2 }).map(|c| c.0).collect()
}
/// Both commands at these cursors: `want` is bold then, all else on the page is
/// as it was, the second press takes it back, and so does undo.
fn makes(h: &mut H, t: &str, want: &str, bad: &mut Vec<String>) {
    for (cmd, bold) in [(Cmd::MdBold, true), (Cmd::MdItalic, false)] {
        let d = marked(t, "Markdown");
        let was = d.rope.to_string();
        let mut d = command(h, d, cmd);
        let one = d.rope.to_string();
        if within(&one) != within(&was) {
            bad.push(format!("{t:?} {cmd:?}: {one:?} changes what else the page shows"));
        } else if styled_part(&one, bold) != want {
            bad.push(format!("{t:?} {cmd:?}: {:?} has {:?}, not {want:?}", if one == was { "nothing happened," } else { &one }, styled_part(&one, bold)));
        } else {
            let two = command(h, doc_with(&d), cmd).rope.to_string();
            if read(&two) != read(&was) { bad.push(format!("{t:?} {cmd:?} pressed twice: {two:?}")) }
        }
        while d.undo() {}
        if d.rope != was.as_str() { bad.push(format!("{t:?} {cmd:?} undone: {:?}", d.rope.to_string())) }
    }
}
/// The same text and cursors, without a history.
fn doc_with(d: &Document) -> Document {
    let mut out = doc_of(&d.rope.to_string(), "Markdown");
    let (all, main) = d.carets();
    out.set_carets(all, main);
    out
}
/// Neither command changes anything.
fn leaves(h: &mut H, t: &str, bad: &mut Vec<String>) {
    for cmd in [Cmd::MdBold, Cmd::MdItalic] {
        let d = marked(t, "Markdown");
        let was = d.rope.to_string();
        let one = command(h, d, cmd).rope.to_string();
        if one != was { bad.push(format!("{t:?} {cmd:?}: {one:?}, but nothing there can be made so")) }
    }
}
fn none_bad(bad: Vec<String>) {
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad[..bad.len().min(25)].join("\n"));
}
fn typed_in(name: &str, t: &str) -> String {
    let mut h = with(name, "\n");
    go(&mut h, 0, 0);
    for c in t.chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.run_steps(1);
    }
    text(&h).trim_end_matches('\n').to_string()
}
fn run(h: &mut H, c: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, c);
    h.run_steps(3);
}

/// A key, and what the window does with it.
fn key(h: &mut H, m: Modifiers, k: Key) {
    press(h, m, k);
    h.run_steps(2);
}
/// The document with its cursors.
fn now(h: &H) -> String {
    show(h.state().doc())
}
fn check(bad: &mut Vec<String>, what: &str, is: &str, want: &str) {
    if is != want { bad.push(format!("{what}:\n   is     {is:?}\n   should {want:?}")) }
}

/// Bold and italic by the command, twice, and undo: all else on the page stays
/// (links with their address too), some of it is styled, and it comes back.
fn keeps(h: &mut H, what: &str, t: &str, bad: &mut Vec<String>) {
    for (cmd, bold) in [(Cmd::MdBold, true), (Cmd::MdItalic, false)] {
        let d = marked(t, "Markdown");
        let was = d.rope.to_string();
        let mut d = command(h, d, cmd);
        let one = d.rope.to_string();
        if within(&one) != within(&was) {
            bad.push(format!("{what}, {cmd:?}: {t:?} became {one:?}, and the page shows {:?} instead of {:?}", links(&one), links(&was)));
        } else if styled_part(&one, bold).is_empty() {
            bad.push(format!("{what}, {cmd:?}: {t:?}: nothing got the style: {one:?}"));
        } else {
            let two = command(h, doc_with(&d), cmd).rope.to_string();
            if read(&two) != read(&was) { bad.push(format!("{what}, {cmd:?} twice: {t:?} became {two:?}")) }
        }
        while d.undo() {}
        if d.rope != was.as_str() { bad.push(format!("{what}, {cmd:?} undone: {:?}", d.rope.to_string())) }
    }
}
/// The page, with what is in a link, an image or a note in { }.
fn links(t: &str) -> String {
    let (mut out, mut on) = (String::new(), false);
    for (c, at) in within(t) {
        let now = at.contains("href") || at.contains("/a[") || at.contains("/img") || at.contains("/sup");
        if now != on { out.push(if now { '{' } else { '}' }) }
        on = now;
        out.push(c);
    }
    if on { out.push('}') }
    out
}

// ------------------------------------------------------------------ 1: names that are not written letter by letter as they are defined

const DEF: &str = "\n\n[user guide]: https://x.y/guide\n";
#[test]
fn b1_a_name_over_two_lines() {
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    for (what, t) in [
        ("both lines", "«Please read the [user\nguide] first.»"),
        ("a word of the name", "Please read the [us¦er\nguide] first."),
        ("up to the first line", "Please «read the [user»\nguide] first."),
        ("with a text of its own", "«Please read [the text][user\nguide] first.»"),
        ("a word of the text", "Please read [the te¦xt][user\nguide] first."),
        ("in a quote", "«> Please read the [user\n> guide] first.»"),
        ("in a list", "«- Please read the [user\n  guide] first.»"),
        ("in a quote in a list", "«- > Please read [this][user\n  > guide] first.»"),
        ("two cursors", "Ple¦ase read the [us¦er\nguide] first."),
    ] {
        keeps(&mut h, what, &format!("{t}{DEF}"), &mut bad);
    }
    none_bad(bad);
}
#[test]
fn b1_names_written_otherwise() {
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    for (what, t) in [
        ("several blanks", "«Read [the text][user   guide] first.»\n\n[user guide]: https://x.y\n"),
        ("several blanks in the definition", "«Read [the text][user guide] first.»\n\n[user   guide]: https://x.y\n"),
        ("blanks at the ends", "«Read [the text][ user guide ] first.»\n\n[user guide]: https://x.y\n"),
        ("a tab", "«Read [the text][user\tguide] first.»\n\n[user guide]: https://x.y\n"),
        ("other case", "«Read [the text][Straße É] first.»\n\n[STRASSE é]: https://x.y\n"),
        ("the definition over two lines", "«Read [the te»xt][user guide] first.\n\n[user guide]:\n  https://x.y\n  \"Title\"\n"),
        ("the name in the definition over two lines", "«Read [the te»xt][user guide] first.\n\n[user\nguide]: https://x.y\n"),
        ("brackets in the name", "«Read [the te»xt][a\\]b \\[c] first.\n\n[a\\]b \\[c]: https://x.y\n"),
        ("an image", "«Read ![the text][user\nguide] first.»\n\n[user guide]: https://x.y/a.png\n"),
        ("an image in a link", "«Read [![the text][a\npic]][user\nguide] first.»\n\n[user guide]: https://x.y\n[a pic]: https://x.y/a.png\n"),
        ("in a table", "| a | b |\n|---|---|\n| «one [the te»xt][x\\|y] | c |\n\n[x|y]: https://x.y\n"),
        ("defined in a quote", "«Read [the te»xt][ug] first.\n\n> [ug]: https://x.y\n"),
        ("defined in a list", "«Read [the te»xt][ug] first.\n\n- a\n\n  [ug]: https://x.y\n"),
        ("defined in a list item", "«Read [the te»xt][ug] first.\n\n- [ug]: https://x.y\n"),
        ("defined above", "[user guide]: https://x.y\n\nwords\n\n«Read [the te»xt][user\nguide] first."),
        ("defined above in a quote", "> [ug]: https://x.y\n\nwords\n\n«Read [the te»xt][ug] first."),
        ("a note", "«Read this[^n] first.»\n\n[^n]: the note\n"),
        ("a note defined in a quote", "«Read this[^n] first.»\n\n> [^n]: the note\n"),
        ("a note, other case", "«Read this[^Note] first.»\n\n[^nOTE]: the note\n"),
        ("a long file", &format!("«Read [the te»xt][user\nguide] first.\n\n{}\n[user guide]: https://x.y\n", "some words\n\n".repeat(500))),
    ] {
        keeps(&mut h, what, t, &mut bad);
    }
    none_bad(bad);
}
/// What only looks like a definition defines nothing: the brackets are text.
#[test]
fn b1_guard_no_definition() {
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    for (what, t) in [
        ("none at all", "«Read the [user\nguide] first.»\n"),
        ("another name", "«Read the [user\nguide] first.»\n\n[userguide]: https://x.y\n"),
        ("one in code", "«Read [the te»xt][ug] first.\n\n```\n[ug]: https://x.y\n```\n"),
        ("one with nothing behind it", "«Read [the te»xt][ug] first.\n\n[ug]:\n\nwords\n"),
        ("one in a line of text", "«Read [the te»xt][ug] first.\n\nwords\n[ug]: https://x.y\n"),
        ("in its own part", "«Read [the te»xt][ug] first.»\n[ug]: https://x.y\n"),
        ("the names in one line", "«Read [the te»xt][ug] and [ug] and ![a][ug] first.\n\n[ug]: https://x.y\n"),
        ("a note", "«Read this[^n] first.»\n\n[^n]: the note\n    more of it\n"),
        ("behind properties", "---\na: b\n---\n«Read [the text][ug] first.»\n\n[ug]: https://x.y\n"),
        ("a line at the top", "---\n«Read [the text][ug] first.»\n\n[ug]: https://x.y\n"),
        ("the top is indented", "  «Read [the text][ug] this[^n] first.»\n\n[^n]: x\n\n[ug]: https://x.y\n"),
    ] {
        keeps(&mut h, what, t, &mut bad);
    }
    none_bad(bad);
}
/// Any mix of names, definitions and choices.
#[test]
fn b1_any_names() {
    let mut r = Rnd(171);
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    let names = ["user guide", "ug", "User Guide", "a\\]b", "1.2.3", "`code x`", "é è", "^n", "^other note"];
    for _ in 0..1500 {
        let mut defs: Vec<String> = Vec::new();
        for n in names {
            if r.next(3) > 0 {
                let d = if n.starts_with('^') { format!("[{n}]: a note") } else { [format!("[{n}]: https://x.y/{}", defs.len()), format!("[{n}]:\n  https://x.y/{}", defs.len())][r.next(2)].clone() };
                let front = ["", "", "", "> ", "- "][r.next(5)];
                defs.push(d.lines().enumerate().map(|(i, l)| format!("{}{l}\n", if front == "- " && i > 0 { "  " } else { front })).collect());
            }
        }
        let front = ["", "", "> ", "- "][r.next(4)];
        let next = if front == "- " { "  " } else { front };
        let mut t = front.to_string();
        for i in 0..r.next(5) + 2 {
            if i > 0 { t += " " }
            let n = names[r.next(names.len())];
            let n = if n.starts_with('^') { n.to_string() } else { n.replacen(' ', &[" ".to_string(), "  ".into(), format!("\n{next}"), format!(" \n{next}")][r.next(4)], 1) };
            t += &match r.next(6) {
                0 => "words".to_string(),
                1 => "more words".to_string(),
                _ if n.starts_with('^') => format!("said[{n}]"),
                2 => format!("[{n}]"),
                3 => format!("[{n}][]"),
                4 => format!("![pic]{}", format!("[{n}]")),
                _ => format!("[some text][{n}]"),
            };
        }
        let above = r.next(3) == 0;
        let d = defs.join("\n");
        let code = if r.next(4) == 0 { "\n\n```\nls\n\ncd\n```" } else { "" };
        let from = if above { d.chars().count() + 7 } else { 0 };
        let len = t.chars().count();
        let all = if above { format!("{d}\ntext\n\n{t}{code}\n") } else { format!("{t}{code}\n\n{d}") };
        let a = from + r.next(len);
        let b = if !code.is_empty() && r.next(2) == 0 { from + len + 7 + r.next(3) } else { (a + r.next(len) + 1).min(from + len) };
        for sign in ["**", "*"] {
            let mut d = doc_of(&all, "Markdown");
            d.select(a, b);
            crate::mdwrite::toggle(&mut d, sign);
            let one = d.rope.to_string();
            if within(&one) != within(&all) { bad.push(format!("{all:?} {a}..{b} {sign}: {one:?}")) }
        }
    }
    h.run_steps(1);
    none_bad(bad);
}

// ------------------------------------------------------------------ 2: the selection ends in a block with an empty line in it

#[test]
fn b2_ends_in_a_block_with_an_empty_line() {
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    for (what, t) in [
        ("code", "See [the «user guide][ug] for more.\n\n```sh\nls»\n\ncd\n```\n\n[ug]: https://x.y\n"),
        ("code with ~", "See [the «user guide][ug] for more.\n\n~~~~\nls»\n\ncd\n~~~~\n\n[ug]: https://x.y\n"),
        ("code in a list", "- See [the «user guide][ug] for more.\n\n  ```sh\n  ls»\n\n  cd\n  ```\n\n[ug]: https://x.y\n"),
        ("a comment", "See [the «user guide][ug] for more.\n\n<!-- one»\n\ntwo -->\n\n[ug]: https://x.y\n"),
        ("pre", "See [the «user guide][ug] for more.\n\n<pre>\none»\n\ntwo\n</pre>\n\n[ug]: https://x.y\n"),
        ("math", "See [the «user guide][ug] for more.\n\n$$\none»\n\ntwo\n$$\n\n[ug]: https://x.y\n"),
        ("a hidden part", "See [the «user guide][ug] for more.\n\n%%\none»\n\ntwo\n%%\n\n[ug]: https://x.y\n"),
        ("a note", "See th«is[^n] for more.\n\n```sh\nls»\n\ncd\n```\n\n[^n]: words\n"),
    ] {
        keeps(&mut h, what, t, &mut bad);
    }
    none_bad(bad);
}
#[test]
fn b2_guard_ends_behind_or_before() {
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    for (what, t) in [
        ("behind it", "See [the «user guide][ug] for more.\n\n```sh\nls\n\ncd\n```»\n\n[ug]: https://x.y\n"),
        ("before it", "See [the «user guide][ug] for more.»\n\n```sh\nls\n\ncd\n```\n\n[ug]: https://x.y\n"),
        ("no empty line in it", "See [the «user guide][ug] for more.\n\n```sh\nls»\ncd\n```\n\n[ug]: https://x.y\n"),
    ] {
        keeps(&mut h, what, t, &mut bad);
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 3: between stars where bold is left alone

#[test]
fn b3_stars_where_bold_is_left_alone() {
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    for t in ["---\npassword: \"**¦**\"\n---\ntext\n", "---\npassword: \"***¦***\"\n---\n", "<!-- one\n\n\"**¦**\"\n\ntwo -->\n", "<pre>\none\n\n\"**¦**\"\n</pre>\n"] {
        leaves(&mut h, t, &mut bad);
    }
    // Several cursors: one there, one in the text.
    let d = command(&mut h, marked("---\npassword: \"**¦**\"\n---\nte¦xt\n", "Markdown"), Cmd::MdBold);
    check(&mut bad, "one there, one in the text", &d.rope.to_string(), "---\npassword: \"****\"\n---\n**text**\n");
    none_bad(bad);
}
#[test]
fn b3_guard_pressed_twice() {
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    for t in ["a ¦ b\n", "---\na: b\n---\na ¦ b\n", "<!-- one\n\ntwo -->\n\na ¦ b\n"] {
        for c in [Cmd::MdBold, Cmd::MdItalic] {
            let d = command(&mut h, marked(t, "Markdown"), c);
            if d.rope.to_string() == t.replace('¦', "") { bad.push(format!("{t:?} {c:?}: nothing happened")) }
            let d = command(&mut h, d, c);
            check(&mut bad, "twice", &show(&d), &t.replace('¦', "|"));
        }
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 4: a long text without empty lines

fn mixed(n: usize, lines: &[&str]) -> String {
    let mut r = Rnd(5);
    (0..n).map(|_| lines[r.next(lines.len())].to_string() + "\n").collect()
}
const ROWS: [&str; 2] = ["| a | b* | **c** |", "path/*.rs and **/*.md"];
/// Against the time that the page itself takes, so that the computer counts little.
#[test]
fn b4_a_long_text_without_empty_lines() {
    let mut bad = Vec::new();
    let mut h = with("a.md", "x\n");
    for (name, n, lines) in [("rows and paths", 5000, &ROWS[..]), ("all kinds", 5000, &[ROWS[0], ROWS[1], "- see *.rs and **/*.md", "- cost 5* and 6*", "> a* b", "> *c d", "- a *b* c", "some words", "  more 2*3", "**e** f", "`x` *.rs", "[a](u) *b", "1. **x* y"][..])] {
        let t = mixed(n, lines);
        let page = quickest(|| drop(crate::mddom::parse(&t)));
        let mut d = doc_of(&t, "Markdown");
        d.select(0, d.len_chars());
        for press in 1..=2 {
            h.state_mut().toast = None;
            let before = d.rope.to_string();
            let s = Instant::now();
            d = command(&mut h, d, Cmd::MdItalic);
            let took = s.elapsed();
            println!("{name} press {press}: {took:?}, page {page:?}, {}x; {} letters italic, {:?}", took.as_micros() / page.as_micros(), styled_part(&d.rope.to_string(), false).len(), toast(&h));
            if took > page * 300 && took > Duration::from_secs(2) { bad.push(format!("{name}, {n} lines, press {press}: {took:?}; to read the page once takes {page:?}")) }
            if within(&d.rope.to_string()) != within(&t) { bad.push(format!("{name}, press {press}: the page changed")) }
            // What is left as it is has to be said.
            if press == 2 && !styled_part(&d.rope.to_string(), false).is_empty() && toast(&h).is_empty() { bad.push(format!("{name}: some of it is still italic, and nothing is said")) }
            if d.rope != before.as_str() {
                assert!(d.undo());
                assert!(d.rope == before.as_str(), "not undone in one step");
                assert!(d.redo());
            }
        }
    }
    none_bad(bad);
}
/// The message is only for what was not tried.
#[test]
fn b4_guard_no_message() {
    let mut h = with("a.md", "x\n");
    let words = "some words and *more* of them\n".repeat(5000);
    for t in [&words, "a *b* c\n\nd **e**\n", &mixed(100, &ROWS)] {
        let mut d = doc_of(t, "Markdown");
        d.select(0, d.len_chars());
        for c in [Cmd::MdItalic, Cmd::MdItalic, Cmd::MdBold] {
            h.state_mut().toast = None;
            d = command(&mut h, d, c);
            assert_eq!(toast(&h), "");
        }
    }
    // Long, but it is all done.
    let t = mixed(33_000, &ROWS);
    let mut d = doc_of(&t, "Markdown");
    d.select(0, d.len_chars());
    let d = command(&mut h, d, Cmd::MdItalic);
    assert!(d.rope != t.as_str() && toast(&h).is_empty(), "{:?}", toast(&h));
}
#[test]
fn b4_guard_short_ones_are_done() {
    let t = mixed(30, &ROWS);
    let mut d = doc_of(&t, "Markdown");
    d.select(0, d.len_chars());
    let was = within(&t);
    for _ in 0..4 {
        crate::mdwrite::toggle(&mut d, "*");
        assert!(within(&d.rope.to_string()) == was, "the page changed: {}", d.rope);
    }
    while d.undo() {}
    assert_eq!(d.rope.to_string(), t);
}

// ------------------------------------------------------------------ new

/// Selections that end or begin in the middle of a %% comment %%.
#[test]
fn bx1_half_of_a_comment() {
    let mut h = with("a.md", "x\n");
    let mut bad = Vec::new();
    for (what, t) in [
        ("ends in it", "«words\n\n%%\none»\n\ntwo\n%%\n\nend\n"),
        ("ends in it, no empty line before", "«words\n%%\none»\n\ntwo\n%%\n\nend\n"),
        ("begins in it", "%%\none\n\n«two\n%%\n\nend»\n"),
        ("around it", "«words\n\n%%\none\n\ntwo\n%%\n\nend»\n"),
        ("code with it", "«words\n\n```\n%%\n```\n\nmore\n\n%%\n\nend»\n"),
    ] {
        keeps(&mut h, what, t, &mut bad);
    }
    leaves(&mut h, "%%\none\n\n«two»\n%%\n\nend\n", &mut bad);
    leaves(&mut h, "%%\none\n\n¦two\n%%\n\nend\n", &mut bad);
    none_bad(bad);
}

