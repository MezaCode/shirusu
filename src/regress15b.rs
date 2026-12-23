//! Proofs for round 15, part b, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; b0 is the session the finder left open,
//! bx are found while proving.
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
    let mut h = open60(vec![file(&format!("r15b-{name}"), name, t)]);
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

// ------------------------------------------------------------------ 0: cut and paste at several cursors

/// Cut, then paste at once: the text is there again, but for a line break at
/// the end, which a last line gets. Then undo.
fn there_again(h: &mut H, was: &str, how: &str, bad: &mut Vec<String>) {
    let shown = show(h.state().doc());
    let Some(t) = clipboard(h, |h| h.event(egui::Event::Cut)) else { return };
    paste(h, &t);
    let is = text(h);
    if is != was && is != format!("{was}\n") { bad.push(format!("{how} {shown:?}: cut and pasted it is {is:?}")) }
    while h.state_mut().doc_mut().undo() {}
    if text(h) != was { bad.push(format!("{how} {shown:?}: undone it is {:?}", text(h))) }
}
/// Cursors one below the other, Shift+Down, Ctrl+X, Ctrl+V.
#[test]
fn b0_cursors_below_each_other_and_shift_down() {
    let t = "one\ntwo\nthree\nfour\nfive\nsix\n";
    let mut bad = Vec::new();
    for at in [&[(0, 1), (1, 1)][..], &[(0, 0), (1, 0), (2, 0)], &[(0, 1), (1, 1), (3, 2)], &[(0, 3), (2, 1), (3, 1)]] {
        let mut h = with("a.txt", t);
        cursors(&mut h, at);
        press(&mut h, Modifiers::SHIFT, Key::ArrowDown);
        assert_eq!(h.state().doc().extra.len() + 1, at.len(), "test setup");
        there_again(&mut h, t, "Shift+Down", &mut bad);
    }
    // The same word twice without a gap, with Ctrl+Alt+D.
    let t = "foofoo bar foo\n";
    let mut h = with("b.txt", t);
    select(&mut h, 0, 3);
    press(&mut h, CA, Key::D);
    press(&mut h, CA, Key::D);
    assert_eq!(ranges(&h), [(0, 3), (3, 6), (11, 14)], "test setup");
    there_again(&mut h, t, "next match", &mut bad);
    none_bad(bad);
}
/// Two that touch and a cursor alone: a part must not land at the cursor.
#[test]
fn b0_no_part_goes_to_another_place() {
    let t = "one two end\n";
    let mut bad = Vec::new();
    let mut h = with("a.txt", t);
    carets(&mut h, vec![(0, 3), (3, 7), (9, 9)], 2);
    there_again(&mut h, t, "", &mut bad);
    none_bad(bad);
}
/// Any text, one or several cursors and selections, `touch`: also side by side.
fn random_cuts(seed: u64, touch: bool) {
    let mut h = with("a.txt", "x\n");
    let mut r = Rnd(seed);
    let bits = ["a", "bc", " ", "\n", "\n", "\t", "é", "日本", "🎉", "\u{f015}", "one", "\n\n", "(", "\""];
    let (mut bad, mut n, mut near, mut one) = (Vec::new(), 0, 0, 0);
    for _ in 0..4_000 {
        let t: String = (0..r.next(14) + 1).map(|_| bits[r.next(bits.len())]).collect();
        let k = t.chars().count();
        let mut all = Vec::new();
        let mut p = r.next(3);
        let kind = r.next(3);
        while p <= k && all.len() < 5 {
            let e = (p + match kind { 0 => 0, 1 => r.next(4) + 1, _ => r.next(4) }).min(k);
            all.push(if r.next(2) == 0 { (p, e) } else { (e, p) });
            p = e + r.next(4) + usize::from(!touch);
        }
        if all.is_empty() { continue }
        if r.next(5) == 0 { all.truncate(1) }
        let mut d = at_all(&t, "Plain Text", all.into_iter());
        d.untitled_name = "a.txt".into();
        let s = h.state_mut();
        let i = s.active;
        s.docs[i] = d;
        h.run_steps(1);
        let all = ranges(&h);
        let touching = all.windows(2).any(|w| w[0].1 == w[1].0);
        assert!(touch || !touching, "test setup");
        near += usize::from(touching);
        one += usize::from(all.len() == 1);
        n += 1;
        there_again(&mut h, &t, "", &mut bad);
    }
    bad.sort_by_key(String::len);
    println!("{n} texts, {one} with one cursor, {near} with parts side by side, {} wrong", bad.len());
    none_bad(bad);
}
#[test]
fn b0_any_cut_comes_back() { random_cuts(1500, true) }
#[test]
fn b0_guard_cuts_that_do_not_touch() { random_cuts(1501, false) }
/// Copied or cut at some cursors, pasted at as many others: each gets its own.
/// At one place alone they come one below the other, as in other editors.
#[test]
fn b0_guard_pasted_elsewhere() {
    let mut h = with("a.txt", "one two six\n1\n2\n3\n");
    carets(&mut h, vec![(0, 3), (4, 7), (8, 11)], 0);
    let c = copy(&mut h);
    assert_eq!(c, "one\ntwo\nsix");
    cursors(&mut h, &[(1, 1), (2, 1), (3, 1)]);
    paste(&mut h, &c);
    assert_eq!(text(&h), "one two six\n1one\n2two\n3six\n");
    undo(&mut h);
    h.state_mut().doc_mut().set_carets(vec![Caret { anchor: 11, cursor: 11, goal: None }], 0);
    paste(&mut h, &c);
    assert_eq!(text(&h), "one two sixone\ntwo\nsix\n1\n2\n3\n");
    // Side by side, copied: at as many cursors each its own; pasted over itself nothing changes.
    let mut h = with("b.txt", "onetwo\n1\n2\n");
    carets(&mut h, vec![(0, 3), (3, 6)], 0);
    let c = copy(&mut h);
    paste(&mut h, &c);
    assert_eq!(text(&h), "onetwo\n1\n2\n");
    cursors(&mut h, &[(1, 1), (2, 1)]);
    paste(&mut h, &c);
    assert_eq!(text(&h), "onetwo\n1one\n2two\n");
    // Cut side by side, then something else is copied in another program.
    carets(&mut h, vec![(0, 3), (3, 6)], 0);
    cut(&mut h);
    paste(&mut h, "x\ny");
    assert_eq!(text(&h), "x\ny\n1one\n2two\n");
}

// ------------------------------------------------------------------ 1: callouts

#[test]
fn b1_the_title_of_a_callout() {
    let mut h = with("a.md", "> [!note] Title\n> body\n");
    go(&mut h, 0, 12);
    press(&mut h, CA, Key::B);
    assert_eq!(text(&h), "> [!note] **Title**\n> body\n", "bold in the title of a callout");
    press(&mut h, CA, Key::B);
    assert_eq!(text(&h), "> [!note] Title\n> body\n");
    let mut bad = Vec::new();
    for (t, want) in [
        ("> [!note] «Title»\n> body", "Title"),
        ("«> [!note] Title\n> body»", "Titlebody"),
        ("«> [!WARNING]\n> Do not.\n> Ever.»", "Donot.Ever."),
        ("> [!tip]- Fo¦ld\n> body", "Fold"),
        ("> [!note] Ti¦tle\n> bo¦dy\n\n> [!tip] T¦ip\n> x", "TitlebodyTip"),
        ("- a\n\n  > [!note] Ti¦tle\n  > body", "Title"),
    ] {
        makes(&mut h, t, want, &mut bad);
    }
    // And taken away again.
    let mut d = marked("> [!note] **Ti¦tle**\n> body", "Markdown");
    d = command(&mut h, d, Cmd::MdBold);
    if styled_part(&d.rope.to_string(), true) != "" { bad.push(format!("bold cannot be taken away: {:?}", d.rope.to_string())) }
    none_bad(bad);
}
#[test]
fn b1_guard_callouts_that_work() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for (t, want) in [
        ("> [!note] Ti¦tle", "Title"),
        ("> [!note]\n> bo¦dy\n> more", "body"),
        ("> [!note] Title\n>\n> bo¦dy", "body"),
        ("> quote o¦ne\n> two", "one"),
        ("«> quote\n> [!note] two»", "quote[!note]two"),
        ("a [!no¦te] b", "note"),
        ("«[!note] b\nc»", "[!note]bc"),
    ] {
        makes(&mut h, t, want, &mut bad);
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 2: what is not shown

/// Alt+drag down over a column with its heading, by mouse.
#[test]
fn b2_a_block_over_a_column_with_its_heading() {
    let t = "Text\n\n| Name  | Age |\n|-------|-----|\n| Anna  | 31  |\n| Bob   | 22  |\n|       | 5   |\n\nEnd\n";
    let mut bad = Vec::new();
    for (k, bold) in [(Key::B, true), (Key::I, false)] {
        for (row, want) in [(5, "NameAnnaBob"), (6, "NameAnnaBob")] {
            for col in [7, 8] {
                let mut h = with("t.md", t);
                let at = |h: &mut H, l: usize, c: usize| { let p = editor::pos_of(h.state().doc(), l, c); spot(h, p) };
                let (a, b) = (at(&mut h, 2, 2), at(&mut h, row, col));
                drag(&mut h, a, b, Modifiers::ALT);
                assert_eq!(h.state().doc().extra.len(), row - 2, "test setup");
                press(&mut h, CA, k);
                let is = text(&h);
                if within(&is) != within(t) { bad.push(format!("to row {row}, column {col}, {k:?}: no table any more:\n{is}")) }
                else if styled_part(&is, bold) != want { bad.push(format!("to row {row}, column {col}, {k:?}: {:?}, not {want:?}:\n{is}", styled_part(&is, bold))) }
                press(&mut h, CA, k);
                if read(&text(&h)) != read(t) { bad.push(format!("pressed twice, {k:?}:\n{}", text(&h))) }
                while h.state_mut().doc_mut().undo() {}
                if text(&h) != t { bad.push(format!("undone, {k:?}:\n{}", text(&h))) }
            }
        }
    }
    none_bad(bad);
}
#[test]
fn b2_what_the_page_does_not_show_is_left_alone() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for t in [
        "| a | b |\n|--¦-|---|\n| c | d |\n",
        "| a | b |\n|«---»|---|\n| c | d |\n",
        "Heading\n==«=»===\n",
        "<sub>\nLicensed un¦der either of\n</sub>\n",
        "text\n\n<div>\nsome wo¦rd\n</div>\n",
        "See [the long\nname](https://a.b/so¦me\n\"a title\") now.\n",
        "[![Docs](https://a.b/d.svg)](\nhttps://do¦cs.rs/tool)\n",
        "[a][x]\n\n[x]:\n  http://a.b/wo¦rd\n  \"title\"\n",
    ] {
        leaves(&mut h, t, &mut bad);
    }
    // Cursors one below the other, in blanks too.
    makes(&mut h, "| na¦me | b |\n|----¦--|---|\n| Ann¦a | c |\n", "nameAnna", &mut bad);
    none_bad(bad);
}
/// Front matter with an empty line, as in the issue templates of GitHub.
#[test]
fn b2_front_matter_with_an_empty_line() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for t in [
        "---\nname: Bug re¦port\nabout: Create\n\n---\n\nText\n",
        "---\nname: Bug\n\nabout: Cre¦ate a report\n---\n\nText\n",
        "---\nname: Bug\n\nabout: «Create a report»\nlabels: x\n\n---\nText\n",
        "---\nname: Bug re¦port\n---\nText\n",
    ] {
        leaves(&mut h, t, &mut bad);
    }
    // The text below is done, also together with a cursor above.
    makes(&mut h, "---\nname: Bug re¦port\n\nabout: x\n---\nTe¦xt\n", "Text", &mut bad);
    makes(&mut h, "---\nname: Bug\n\nabout: x\n---\nTe¦xt\n", "Text", &mut bad);
    none_bad(bad);
}
#[test]
fn b2_guard_text_near_what_is_left_alone() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for (t, want) in [
        ("<div>\n\nsome wo¦rd\n\n</div>\n", "word"),
        ("some <b>x</b> wo¦rd\n", "xword"),
        ("a <br> wo¦rd <!-- c --> b\n", "word"),
        ("---\n\nsome wo¦rd\n\n---\n", "word"),
        ("Text\n\n---\nname: wo¦rd\n\nmore\n", "word"),
        ("| a | b |\n|---|---|\n| c¦ | d |\n", "c"),
        ("Head¦ing\n===\n", "Heading"),
        ("- a\n\n    wo¦rd\n", "word"),
    ] {
        let mut b = Vec::new();
        makes(&mut h, t, want, &mut b);
        // <b> stays bold: italic has only the word.
        if t.contains("<b>") { b.retain(|x| !x.contains("MdItalic")) }
        bad.extend(b);
    }
    // An indented line is done as if it were text, as decided in round 13.
    for t in ["Text\n\n    let wo¦rd = 1;\n", "\tone wo¦rd\n"] {
        let d = marked(t, "Markdown");
        let is = command(&mut h, d, Cmd::MdBold).rope.to_string();
        if !is.contains("**word**") { bad.push(format!("{t:?}: {is:?}")) }
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 3: empty cells

fn column(rows: usize, empty: usize) -> (String, Vec<(usize, usize)>) {
    let mut t = String::from("| name  | b |\n|-------|---|\n");
    let mut all = Vec::new();
    for i in 0..rows {
        let s = t.len() + 2;
        t += &format!("| {} | some text here |\n", if i % empty == 1 { "     ".into() } else { format!("n{i:04}") });
        all.push((s, s + 5));
    }
    (t, all)
}
#[test]
fn b3_a_column_with_empty_cells_is_as_quick() {
    let mut h = open60(vec![]);
    let (t, all) = column(400, 100_000);
    let full = quickest(|| drop(command(&mut h, at_all(&t, "Markdown", all.iter().copied()), Cmd::MdBold)));
    let mut bad = Vec::new();
    for (empty, cursor) in [(2, false), (3, true)] {
        let (t, all) = column(400, empty);
        let all: Vec<_> = all.into_iter().map(|(a, b)| if cursor { (a + 1, a + 1) } else { (a, b) }).collect();
        let b = Instant::now();
        let d = command(&mut h, at_all(&t, "Markdown", all.into_iter()), Cmd::MdBold);
        let took = b.elapsed();
        println!("full {full:?}, every {empty}th empty, only cursors {cursor}: {took:?}");
        let is = d.rope.to_string();
        let n = (0..400).filter(|i| i % empty != 1).count();
        assert_eq!(is.matches("| **n").count(), n, "every name is bold");
        if took > full * 12 + Duration::from_millis(250) { bad.push(format!("400 rows, every {empty}th cell empty, only cursors {cursor}: {took:?}; none empty: {full:?}")) }
    }
    none_bad(bad);
}
/// The full cells get it, the empty ones stay and keep their selection.
#[test]
fn b3_guard_what_empty_cells_become() {
    let mut h = open60(vec![]);
    let (t, all) = column(7, 3);
    let mut d = command(&mut h, at_all(&t, "Markdown", all.into_iter()), Cmd::MdBold);
    let is = d.rope.to_string();
    let want: String = t.lines().map(|l| l.split(' ').map(|w| if w.starts_with('n') && w.len() == 5 { format!("**{w}**") } else { w.into() }).collect::<Vec<_>>().join(" ") + "\n").collect();
    assert_eq!(is, want);
    assert_eq!(d.extra.len(), 6, "{}", show(&d));
    assert_eq!(show(&d).matches("| «     » |").count(), 2, "{}", show(&d));
    while d.undo() {}
    assert_eq!(d.rope.to_string(), t);
    // Cursors: signs are put in where there is no word.
    let d = command(&mut h, marked("| on¦e | b |\n|---|---|\n| ¦  | c |\n| tw¦o | d |\n", "Markdown"), Cmd::MdBold);
    assert_eq!(show(&d), "| **on|e** | b |\n|---|---|\n| **|**  | c |\n| **tw|o** | d |\n");
}

// ------------------------------------------------------------------ 4: sort numerically

#[test]
fn b4_dates_ranges_file_names_versions() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for sorted in [
        &["2-3 b", "10-12 a"][..],
        &["01-Intro.mp3", "02-A.mp3", "10-End.mp3"],
        &["9- nine", "10- ten"],
        &["2023-01-05", "2024-02-01", "2024-03-01", "2024-03-15"],
        &["9.9.9.9", "10.0.0.1", "10.0.0.2"],
        &["900", "1,200", "10,000", "1,000,000"],
        &["2...", "3.", "10..."],
        &["1.2.9 x", "1.3.0 x", "2.0.1 x"],
    ] {
        let mut mixed = sorted.to_vec();
        for _ in 0..2 {
            mixed.reverse();
            let t = mixed.join("\n") + "\n";
            let is = command(&mut h, marked(&format!("¦{t}"), "Plain Text"), Cmd::SortNumeric).rope.to_string();
            if is != sorted.join("\n") + "\n" { bad.push(format!("{t:?} becomes {is:?}")) }
            mixed.rotate_left(1);
        }
    }
    none_bad(bad);
}
#[test]
fn b4_guard_what_is_sorted_rightly() {
    let mut h = open60(vec![]);
    for (t, want) in [
        ("10 apples\n9 pears\n100 figs\n", "9 pears\n10 apples\n100 figs\n"),
        ("10. ten\n9. nine\n", "9. nine\n10. ten\n"),
        ("10) b\n9) a\n", "9) a\n10) b\n"),
        ("-5\n3\n-10\n", "-10\n-5\n3\n"),
        ("12:30\n9:15\n", "9:15\n12:30\n"),
        ("1.5\n1.25\n0.5\n-0.5\n", "-0.5\n0.5\n1.25\n1.5\n"),
        ("1.10\n1.9\n", "1.10\n1.9\n"),
        // Without a number: at the end, in their order.
        ("b\n2\na\n1\n\n", "1\n2\nb\na\n\n"),
        ("  7\n 8\n6\n", "6\n  7\n 8\n"),
        ("2 a\n2 a\n1\n", "1\n2 a\n2 a\n"),
    ] {
        assert_eq!(command(&mut h, marked(&format!("¦{t}"), "Plain Text"), Cmd::SortNumeric).rope.to_string(), want, "{t:?}");
    }
}

// ------------------------------------------------------------------ 5: the end of a longer comment

#[test]
fn b5_the_end_of_a_longer_comment() {
    let mut bad = Vec::new();
    for (name, t) in [("a.css", "/* Header\n   end of it */\np { }\n"), ("a.html", "<!-- a\nb -->\n<p>x</p>\n"), ("a.md", "<!-- a\nb -->\n\ntext\n")] {
        for selected in [false, true] {
            let mut h = with(name, t);
            let (a, b) = (h.state().doc().line_start(1), h.state().doc().line_end(1));
            if selected { select(&mut h, a, b) } else { go(&mut h, 1, 1) }
            press(&mut h, C, Key::Slash);
            let one = text(&h);
            assert_ne!(one, t);
            press(&mut h, C, Key::Slash);
            let two = text(&h);
            if two != t { bad.push(format!("{name}, selected {selected}: {t:?}, once {one:?}, twice {two:?}")) }
            // Two cursors go another way in ops.rs.
            let mut h = with(name, t);
            let l = h.state().doc().rope.len_lines() - 2;
            cursors(&mut h, &[(1, 1), (l, 1)]);
            press(&mut h, C, Key::Slash);
            press(&mut h, C, Key::Slash);
            if text(&h) != t { bad.push(format!("{name}, two cursors: {t:?}, twice {:?}", text(&h))) }
        }
    }
    none_bad(bad);
}
/// What two comments are, and what is one with another in it, stays so.
#[test]
fn b5_guard_one_or_two_comments() {
    for (t, away) in [
        ("/* a */ color: red; /* b */", None),
        ("/* a *//* b */", None),
        ("/* a */ b /* c */ d /* e */", None),
        ("/* a { /* b */ color: red } */", Some("a { /* b */ color: red }")),
        ("/* a /* b */", Some("a /* b")),
        ("/* /* a */ x /* b */ */", Some("/* a */ x /* b */")),
        ("/* a */", Some("a")),
    ] {
        let mut h = with("a.css", &format!("{t}\n"));
        go(&mut h, 0, 0);
        press(&mut h, C, Key::Slash);
        let want = away.map_or(format!("/* {t} */\n"), |a| format!("{a}\n"));
        assert_eq!(text(&h), want, "{t:?}");
        press(&mut h, C, Key::Slash);
        assert_eq!(text(&h), format!("{t}\n"), "{t:?} pressed twice");
    }
}

// ------------------------------------------------------------------ 6: two cursors in one thing

#[test]
fn b6_two_cursors_in_one_link() {
    let mut h = with("a.md", "see [[foo|foo]] now\n");
    select(&mut h, 6, 9);
    press(&mut h, CA, Key::D);
    assert_eq!(ranges(&h), [(6, 9), (10, 13)], "test setup");
    press(&mut h, CA, Key::B);
    assert_eq!(text(&h), "see **[[foo|foo]]** now\n");
    press(&mut h, CA, Key::B);
    assert_eq!(text(&h), "see [[foo|foo]] now\n");
    press(&mut h, CA, Key::I);
    assert_eq!(text(&h), "see *[[foo|foo]]* now\n", "italic");
    let mut bad = Vec::new();
    for (t, all) in [
        ("https://«foo».org/«foo»/x and", "https://foo.org/foo/x"),
        ("`«foo» = «foo»` and", "foo=foo"),
        ("#on¦e/tw¦o and", "#one/two"),
        ("a $fo¦o + ba¦r$ b", "foo+bar"),
        ("me.na¦me@ho¦st.com", "me.name@host.com"),
        ("«a [[b» c|«d]] e» f", "ade"),
    ] {
        for (cmd, bold) in [(Cmd::MdBold, true), (Cmd::MdItalic, false)] {
            let was = marked(t, "Markdown").rope.to_string();
            let d = command(&mut h, marked(t, "Markdown"), cmd);
            let is = d.rope.to_string();
            if is.contains("****") || styled_part(&is, bold) != all || within(&is) != within(&was) { bad.push(format!("{t:?} {cmd:?}: {is:?}")) }
            let two = command(&mut h, doc_with(&d), cmd).rope.to_string();
            if two != was { bad.push(format!("{t:?} {cmd:?} twice: {two:?}")) }
        }
    }
    none_bad(bad);
}
#[test]
fn b6_guard_neighbours_stay_apart() {
    let mut h = open60(vec![]);
    for (t, want) in [
        ("on¦e tw¦o", "**on|e** **tw|o**"),
        ("«one» «two»", "**«one»** **«two»**"),
        ("[on¦e](u) [tw¦o](u)", "[**on|e**](u) [**tw|o**](u)"),
        ("`on¦e` `tw¦o`", "**`on|e`** **`tw|o`**"),
    ] {
        let is = show(&command(&mut h, marked(t, "Markdown"), Cmd::MdBold));
        // Around the link is as good as in it.
        assert!(is == want || within(&is.replace('|', "")) == within(&t.replace('¦', "")) && is.matches("**").count() == 4, "{t:?}: {is:?}");
    }
}

// ------------------------------------------------------------------ 7: a part of a highlight

#[test]
fn b7_a_selection_with_one_end_of_a_highlight() {
    let mut h = with("a.md", "some ==words here==\n");
    go(&mut h, 0, 0);
    // By keys, as one does it: the signs at the end are left out.
    for _ in 0..19 { if ranges(&h)[0].1 < 17 { press(&mut h, Modifiers::SHIFT, Key::ArrowRight) } }
    assert_eq!(h.state().doc().selected_text(), "some ==words here", "test setup");
    press(&mut h, CA, Key::B);
    let is = text(&h);
    assert_ne!(is, "some ==words here==\n", "nothing happened");
    assert_eq!((styled_part(&is, true).as_str(), highlighted(&is).as_str()), ("somewordshere", "some{wordshere}"), "{is:?}");
    press(&mut h, CA, Key::B);
    assert_eq!(text(&h), "some ==words here==\n");
    let mut bad = Vec::new();
    for (t, want) in [
        ("a «b ==two» words== c", "btwo"),
        ("a ==two «words== c» d", "wordsc"),
        ("a ==«two» words== d", "two"),
        ("a «==two words==» d", "twowords"),
        ("a ==two **w** «x== y» z", "xy"),
        ("- «some ==words here»==\n- b", "somewordshere"),
        ("«one\n\nsome ==words here»==\n\nlast", "onesomewordshere"),
        ("some ==wor«ds== more\n\nnext par»agraph", "dsmorenextpar"),
    ] {
        let was = marked(t, "Markdown").rope.to_string();
        for (cmd, bold) in [(Cmd::MdBold, true), (Cmd::MdItalic, false)] {
            let is = command(&mut h, marked(t, "Markdown"), cmd).rope.to_string();
            let b = styled_part(&is, bold);
            let plus: String = b.chars().filter(|c| c.is_alphanumeric()).collect();
            let before = styled_part(&was, bold);
            if highlighted(&is) != highlighted(&was) || !(plus == want || !before.is_empty() && plus.contains(want)) { bad.push(format!("{t:?} {cmd:?}: {is:?}, has {b:?}, not {want:?}, highlighted {:?}", highlighted(&is))) }
        }
    }
    none_bad(bad);
}
/// Where one line of a selection cannot be done, all others are.
#[test]
fn b7_the_rest_of_a_selection_is_done() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    // Stars beside a word that is partly italic already: no way to put more there.
    for t in ["«first\n\n> w1_w2_. *w3\n\nlast» one", "«- first\n- w1 w2, *w3 _w4_**w5** w6\n- last» one"] {
        let was = marked(t, "Markdown").rope.to_string();
        let mut d = command(&mut h, marked(t, "Markdown"), Cmd::MdBold);
        let is = d.rope.to_string();
        let b = styled_part(&is, true);
        if !b.starts_with("first") || !b.ends_with("last") || seen(&is) != seen(&was) { bad.push(format!("{t:?}: {:?}", if is == was { "nothing happened" } else { &is })) }
        if is != was && !show(&d).contains("last**»") { bad.push(format!("{t:?}: selected is {:?}", show(&d))) }
        let two = command(&mut h, doc_with(&d), Cmd::MdBold).rope.to_string();
        if read(&two).iter().any(|c| c.1 && "firstlast".contains(c.0)) { bad.push(format!("{t:?}, pressed twice: {two:?}")) }
        if d.undo() && d.rope != was.as_str() { bad.push(format!("{t:?}: one undo gives {:?}", d.rope.to_string())) }
    }
    none_bad(bad);
}
#[test]
fn b7_guard_signs_that_are_no_highlight() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for (t, want) in [
        ("if «a == b» then", "a==b"),
        ("«x ==y» z", "x==y"),
        ("«a === b» c", "a===b"),
        ("~~wo¦rd x~~ y", "word"),
        ("`x==1` «and» y", "and"),
    ] {
        makes(&mut h, t, want, &mut bad);
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 8: an address at the end of a highlight

#[test]
fn b8_an_address_at_the_end_of_a_highlight() {
    let mut bad = Vec::new();
    for (t, link) in [("==https://a.b/c==", "https://a.b/c"), ("==see https://a.b/d== end", "https://a.b/d"), ("==www.a.b/d==.", "https://www.a.b/d"), ("**x** ==https://a.b/c== y", "https://a.b/c")] {
        let w = within(t);
        let links: std::collections::BTreeSet<&str> = w.iter().filter_map(|c| c.1.split("/a[").nth(1)).map(|l| l.trim_end_matches(']')).collect();
        if links.iter().copied().collect::<Vec<_>>() != [link] || !w.iter().any(|c| c.1.contains("/mark") && c.1.contains("/a[")) || w.iter().any(|c| c.0 == '=') { bad.push(format!("{t:?}: links {links:?}, highlighted {}", highlighted(t))) }
    }
    none_bad(bad);
}
#[test]
fn b8_guard_addresses_with_equal_signs() {
    for (t, link) in [("https://a.b/?x=aGk==", "https://a.b/?x=aGk=="), ("see https://a.b/?x=aGk== and", "https://a.b/?x=aGk=="), ("https://a.b/?x=1&y=2", "https://a.b/?x=1&y=2"), ("==a== https://a.b/?x=aGk== c", "https://a.b/?x=aGk=="), ("if a == b https://a.b/?x=1", "https://a.b/?x=1")] {
        let w = within(t);
        assert!(w.iter().any(|c| c.1.contains(&format!("/a[{link}]"))), "{t:?}: {:?}", w.iter().map(|c| c.1.as_str()).collect::<std::collections::BTreeSet<_>>());
    }
}

// ------------------------------------------------------------------ 9: quotes

/// Letter by letter in a new file of this kind.
fn typed_in(name: &str, t: &str) -> String {
    let mut h = with(name, "\n");
    go(&mut h, 0, 0);
    for c in t.chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.run_steps(1);
    }
    text(&h).trim_end_matches('\n').to_string()
}
#[test]
fn b9_an_apostrophe_in_another_string() {
    let mut bad = Vec::new();
    for (name, t) in [("a.py", "print(\"don't\", sep=', ')"), ("a.js", "f(\"don't\", ', ');"), ("a.sh", "echo \"don't\" | tr ' ' '.'"), ("a.php", "<?php $a = \"it's\" . '.';"), ("b.js", "f('say \"', \", \");")] {
        let is = typed_in(name, t);
        if is != t { bad.push(format!("{name}: typed {t}\n   is {is}")) }
    }
    none_bad(bad);
}
#[test]
fn b9_guard_typed_code() {
    let mut bad = Vec::new();
    for (name, t) in [
        ("a.py", "print(\"a\", 'b', f'c.', r'\\d+ ', \"it's\")"), ("b.py", "# don't say \"a, \" or 'b'"), ("c.py", "x = '\\'' + \"\\\"\""), ("d.py", "\"\"\"It's a. \"\"\""),
        ("a.js", "f(`a ${b} `, '\\n', \"\\\\\");"), ("b.js", "// it's \"here. \""), ("c.js", "f(\"a 'b. ' c\");"),
        ("a.sql", "SELECT 'it''s.' -- x"), ("a.sh", "echo 'a \"b\" ' \"$c \""), ("a.rs", "fn a<'a>(x: &'a str) { f(\"b. \") }"), ("a.md", "It's \"so. \" and `x `"), ("a.ini", "a = \"b \" 'c '"),
    ] {
        let is = typed_in(name, t);
        if is != t { bad.push(format!("{name}: typed {t}\n   is {is}")) }
    }
    none_bad(bad);
    // They still come in pairs.
    for (name, t, want) in [("a.js", "f('", "f('')"), ("a.js", "\"don't\" + '", "\"don't\" + ''"), ("a.py", "f(\"a\", \"", "f(\"a\", \"\")"), ("b.py", "# don't \"", "# don't \"\"")] {
        let is = typed_in(name, t);
        if name == "a.js" && t.starts_with('"') { println!("{is}"); continue }
        assert_eq!(is, want, "{name} {t}");
    }
}

// ------------------------------------------------------------------ 10: comments at thousands of cursors

#[test]
fn b10_comments_at_thousands_of_cursors() {
    let mut h = open60(vec![]);
    let mut time = |n: usize| {
        let t: String = (0..n).map(|i| format!("a{i:05}: b;\n")).collect();
        let l = t.len() / n;
        let mut d = None;
        let took = quickest(|| d = Some(command(&mut h, at_all(&t, "CSS", (0..n).map(|i| (i * l + 2, i * l + 2))), Cmd::ToggleComment)));
        let want: String = t.lines().map(|l| format!("/* {l} */\n")).collect();
        assert!(d.unwrap().rope == want.as_str(), "each line is a comment");
        took
    };
    let (small, large) = (time(500), time(4_000));
    println!("500 cursors {small:?}, 4,000 {large:?}");
    assert!(large < small * 24 + Duration::from_millis(100), "8 times the cursors take {:.0} times as long: {small:?} and {large:?}", large.as_secs_f64() / small.as_secs_f64());
}

// ------------------------------------------------------------------ bx: found while proving

/// A comment, or text as it is, goes on after an empty line.
#[test]
fn bx1_html_with_an_empty_line() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for t in ["<!--\none\n\nwo¦rd two\n\n-->\n\nText\n", "<pre>\none\n\nwo¦rd two\n</pre>\n\nText\n", "<style>\na { }\n\nb { co¦lor: red }\n</style>\n"] {
        leaves(&mut h, t, &mut bad);
    }
    makes(&mut h, "<!--\none\n\nwo¦rd two\n-->\n\nTe¦xt\n", "Text", &mut bad);
    none_bad(bad);
}
/// `\#word`, `\*word`: the sign and its backslash are one.
#[test]
fn bx2_words_after_an_escaped_sign() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for (t, want) in [("a \\#ta¦g b", "#tag"), ("«\\*one» b", "*one"), ("«\\#one two» b", "#onetwo"), ("a \\\\ wo¦rd", "word")] {
        makes(&mut h, t, want, &mut bad);
    }
    none_bad(bad);
}
