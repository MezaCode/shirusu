//! Proofs for round 16, part b, driven through the real window (headless).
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
    let mut h = open60(vec![file(&format!("r16b-{name}"), name, t)]);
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

// ------------------------------------------------------------------ 1: a line copied without a selection

const FOUR: &str = "first line\nsecond line\nthird line\nlast";
#[test]
fn b1_one_cursor() {
    let mut bad = Vec::new();
    let mut h = with("a.txt", FOUR);
    let start = |t: &str, l: usize, c: usize| {
        let mut h = with(&format!("{l}-{c}.txt"), t);
        go(&mut h, l, c);
        h
    };
    // Ctrl+C, Ctrl+V: the quick way to double a line.
    go(&mut h, 0, 3);
    let t = copy(&mut h);
    paste(&mut h, &t);
    check(&mut bad, "copied and pasted at once", &now(&h), "first line\nfir|st line\nsecond line\nthird line\nlast");
    paste(&mut h, &t);
    check(&mut bad, "pasted twice", &now(&h), "first line\nfirst line\nfir|st line\nsecond line\nthird line\nlast");
    undo(&mut h);
    undo(&mut h);
    check(&mut bad, "both undone", &now(&h), "fir|st line\nsecond line\nthird line\nlast");
    key(&mut h, N, Key::ArrowDown);
    paste(&mut h, &t);
    check(&mut bad, "copied, Down, pasted", &now(&h), "first line\nfirst line\nsec|ond line\nthird line\nlast");
    // Cut, and pasted into a word, at the end of a line, and in the last line.
    for (l, c, want) in [(1, 5, "second line\nfirst line\nthird| line\nlast"), (0, 11, "first line\nsecond line|\nthird line\nlast"), (2, 2, "second line\nthird line\nfirst line\nla|st"), (2, 4, "second line\nthird line\nfirst line\nlast|")] {
        let mut h = start(FOUR, 0, 2);
        let t = cut(&mut h);
        go(&mut h, l, c);
        paste(&mut h, &t);
        check(&mut bad, &format!("cut, pasted at line {l} column {c}"), &now(&h), want);
    }
    // The last line, which has no line break.
    let mut h = start(FOUR, 3, 2);
    let t = copy(&mut h);
    paste(&mut h, &t);
    check(&mut bad, "the last line doubled", &now(&h), "first line\nsecond line\nthird line\nlast\nla|st");
    go(&mut h, 0, 4);
    paste(&mut h, &t);
    check(&mut bad, "the last line, pasted in the first", &now(&h), "last\nfirs|t line\nsecond line\nthird line\nlast\nlast");
    none_bad(bad);
}
#[test]
fn b1_several_cursors() {
    let mut bad = Vec::new();
    let cases: [(&[(usize, usize)], bool, &[(usize, usize)], &str); 6] = [
        (&[(0, 3), (2, 3)], false, &[(0, 3), (2, 3)], "one 1\none| 1\ntwo 2\nsix 3\nsix| 3\nten 4\n"),
        (&[(0, 3), (1, 3)], false, &[(0, 3), (1, 3)], "one 1\none| 1\ntwo 2\ntwo| 2\nsix 3\nten 4\n"),
        // Pasted at one cursor: all of them above its line.
        (&[(0, 3), (2, 3)], false, &[(3, 2)], "one 1\ntwo 2\nsix 3\none 1\nsix 3\nte|n 4\n"),
        // One line at several.
        (&[(0, 3)], false, &[(1, 1), (3, 2)], "one 1\none 1\nt|wo 2\nsix 3\none 1\nte|n 4\n"),
        (&[(0, 3), (2, 3)], true, &[(0, 2), (1, 5)], "one 1\ntw|o 2\nsix 3\nten 4|\n"),
        // Neighbours are one part.
        (&[(0, 1), (1, 1), (3, 1)], true, &[(0, 2), (1, 0)], "one 1\ntwo 2\nsi|x 3\nten 4\n|"),
    ];
    for (i, (from, cuts, to, want)) in cases.into_iter().enumerate() {
        let mut h = with(&format!("{i}.txt"), "one 1\ntwo 2\nsix 3\nten 4\n");
        cursors(&mut h, from);
        let t = if cuts { cut(&mut h) } else { copy(&mut h) };
        cursors(&mut h, to);
        paste(&mut h, &t);
        check(&mut bad, &format!("lines of {from:?} {} and pasted at {to:?}", if cuts { "cut" } else { "copied" }), &now(&h), want);
        if h.state().doc().can_undo() { undo(&mut h) }
        if cuts { undo(&mut h) }
        check(&mut bad, &format!("{from:?} {to:?} undone"), &text(&h), "one 1\ntwo 2\nsix 3\nten 4\n");
    }
    none_bad(bad);
}
/// Any lines at any cursors: every line stays whole, and all cursors at their letter.
#[test]
fn b1_any_lines() {
    let mut r = Rnd(161);
    let mut bad = Vec::new();
    let mut h = with("a.txt", "x\n");
    for _ in 0..600 {
        let n = r.next(6) + 1;
        let mut t = (0..n).map(|i| "abcdef"[i..i + 1].repeat(r.next(5))).collect::<Vec<_>>().join("\n");
        if r.next(2) == 0 { t.push('\n') }
        let d = doc_of(&t, "Plain Text");
        let i = h.state().active;
        h.state_mut().docs[i] = d;
        let some = |h: &mut H, r: &mut Rnd| {
            let len = h.state().doc().len_chars();
            let at: Vec<Caret> = (0..r.next(3) + 1).map(|_| r.next(len + 1)).map(|p| Caret { anchor: p, cursor: p, goal: None }).collect();
            h.state_mut().doc_mut().set_carets(at, 0);
        };
        some(&mut h, &mut r);
        let was = now(&h);
        let cuts = r.next(2) == 0;
        // Lines with a cursor, and how they lie together.
        let lines = h.state().doc().caret_lines(true);
        let get = |h: &H, l: usize| h.state().doc().rope.line(l).to_string().trim_end_matches('\n').to_string() + "\n";
        let parts: Vec<Vec<String>> = lines.iter().map(|&(a, b)| (a..=b).map(|l| get(&h, l)).collect()).collect();
        let clip = if cuts { cut(&mut h) } else { copy(&mut h) };
        let all = parts.concat();
        if clip != all.concat() { bad.push(format!("{was:?}: copied {clip:?}")) }
        some(&mut h, &mut r);
        let before = now(&h);
        let at: Vec<usize> = h.state().doc().caret_lines(false).iter().map(|l| l.0).collect();
        let each: Vec<String> = if at.len() == all.len() { all } else if at.len() == parts.len() { parts.iter().map(|p| p.concat()).collect() } else { vec![clip.clone(); at.len()] };
        let mut want = String::new();
        for (l, s) in before.split_inclusive('\n').chain(before.ends_with('\n').then_some("")).chain(before.is_empty().then_some("")).enumerate() {
            if let Some(k) = at.iter().position(|x| *x == l) { want += &each[k] }
            want += s;
        }
        paste(&mut h, &clip);
        check(&mut bad, &format!("{was:?} {}, pasted at {before:?}", if cuts { "cut" } else { "copied" }), &now(&h), &want);
    }
    none_bad(bad);
}
#[test]
fn b1_with_word_wrap() {
    let long = "some words that go on ".repeat(30);
    let t = format!("short\n{long}\nend\n");
    let mut h = with("a.txt", &t);
    h.state_mut().settings.editor.word_wrap = true;
    go(&mut h, 0, 2);
    let c = copy(&mut h);
    go(&mut h, 1, 400);
    h.run_steps(5);
    paste(&mut h, &c);
    let mut want = format!("short\nshort\n{long}\nend\n");
    want.insert(12 + 400, '|');
    assert_eq!(now(&h), want, "the line goes above the whole line, not above a row of it");
}
#[test]
fn b1_in_a_macro() {
    let mut bad = Vec::new();
    let t = "one 1\ntwo 2\nsix 3\nten 4\n";
    let mut h = with("a.txt", t);
    go(&mut h, 0, 2);
    record(&mut h, |h| {
        let t = copy(h);
        paste(h, &t);
        key(h, N, Key::ArrowDown);
    });
    check(&mut bad, "recorded", &now(&h), "one 1\none 1\ntw|o 2\nsix 3\nten 4\n");
    run(&mut h, Cmd::PlayMacro);
    check(&mut bad, "played", &now(&h), "one 1\none 1\ntwo 2\ntwo 2\nsi|x 3\nten 4\n");
    // Copied before the recording began; played when something else is in the clipboard.
    let mut h = with("b.txt", t);
    go(&mut h, 0, 2);
    let c = copy(&mut h);
    go(&mut h, 1, 2);
    record(&mut h, |h| {
        paste(h, &c);
        key(h, N, Key::ArrowDown);
    });
    check(&mut bad, "recorded, copied before", &now(&h), "one 1\none 1\ntwo 2\nsi|x 3\nten 4\n");
    select(&mut h, 0, 3);
    copy(&mut h);
    go(&mut h, 3, 2);
    run(&mut h, Cmd::PlayMacro);
    check(&mut bad, "played, copied before", &now(&h), "one 1\none 1\ntwo 2\none 1\nsix 3\nte|n 4\n");
    none_bad(bad);
}
/// What is no such line goes in at the cursor, or takes the place of what is selected.
#[test]
fn b1_guard_other_pastes() {
    let mut bad = Vec::new();
    let mut h = with("a.txt", FOUR);
    go(&mut h, 0, 3);
    let t = copy(&mut h);
    // Something is selected.
    select(&mut h, 11, 17);
    paste(&mut h, &t);
    check(&mut bad, "over a selected word", &text(&h), "first line\nfirst line\n line\nthird line\nlast");
    undo(&mut h);
    // Another program copied something else in between, also with a line break.
    go(&mut h, 1, 3);
    paste(&mut h, "from outside\n");
    check(&mut bad, "text from outside", &now(&h), "first line\nsecfrom outside\n|ond line\nthird line\nlast");
    undo(&mut h);
    paste(&mut h, "first line");
    check(&mut bad, "the same words from outside, no line break", &now(&h), "first line\nsecfirst line|ond line\nthird line\nlast");
    undo(&mut h);
    // The whole line selected and copied: the same text, but it was selected.
    select(&mut h, 0, 11);
    let s = copy(&mut h);
    assert_eq!(s, t, "test setup");
    go(&mut h, 1, 3);
    paste(&mut h, &s);
    check(&mut bad, "a line that was selected", &now(&h), "first line\nsecfirst line\n|ond line\nthird line\nlast");
    undo(&mut h);
    // At the start of a line.
    go(&mut h, 0, 3);
    let t = copy(&mut h);
    go(&mut h, 2, 0);
    paste(&mut h, &t);
    check(&mut bad, "at the start of a line", &text(&h), "first line\nsecond line\nfirst line\nthird line\nlast");
    // Read-only.
    let was = text(&h);
    h.state_mut().doc_mut().read_only = true;
    paste(&mut h, &t);
    check(&mut bad, "read-only", &text(&h), &was);
    none_bad(bad);
}
#[test]
fn b1_guard_in_a_field() {
    let mut h = with("a.txt", FOUR);
    go(&mut h, 0, 3);
    let t = copy(&mut h);
    press(&mut h, C, Key::F);
    h.state_mut().search.query.text = String::new();
    h.run_steps(3);
    for c in "ab".chars() { event(&mut h, egui::Event::Text(c.to_string())) }
    key(&mut h, N, Key::ArrowLeft);
    paste(&mut h, &t);
    assert_eq!(text(&h), FOUR);
    let q = h.state().search.query.text.clone();
    assert!(q.starts_with("afirst line") && q.ends_with('b'), "in a field it goes in at the cursor: {q:?}");
}
/// Copy the line, Ctrl+F, Ctrl+V, Enter: that line is to be found.
#[test]
fn bx1_a_copied_line_in_the_find_field() {
    let mut h = with("a.txt", "first line\nsecond line\nfirst line\n");
    go(&mut h, 0, 3);
    let t = copy(&mut h);
    press(&mut h, C, Key::F);
    h.state_mut().search.query.text = String::new();
    h.run_steps(3);
    paste(&mut h, &t);
    key(&mut h, N, Key::Enter);
    let q = h.state().search.query.text.clone();
    let found = h.state().doc().selected_text();
    assert!(found.starts_with("first line"), "a line was copied and pasted into Find: the field has {q:?}, and nothing is found");
}

// ------------------------------------------------------------------ 2 and 4: Sort Lines Numerically

/// Each list is given in the right order; from others it has to come back to it.
fn sorts(lists: &[&[&str]]) {
    let mut h = open60(vec![]);
    let mut r = Rnd(7);
    let mut bad = Vec::new();
    for sorted in lists {
        let want = sorted.join("\n") + "\n";
        for k in 0..8 {
            let mut v = sorted.to_vec();
            if k == 0 { v.reverse() } else { for i in (1..v.len()).rev() { v.swap(i, r.next(i + 1)) } }
            let t = v.join("\n") + "\n";
            let is = command(&mut h, marked(&format!("¦{t}"), "Plain Text"), Cmd::SortNumeric).rope.to_string();
            if is != want {
                bad.push(format!("{t:?}\n   becomes {is:?}\n   not     {want:?}"));
                break;
            }
        }
    }
    none_bad(bad);
}
#[test]
fn b2_a_comma_between_columns() {
    sorts(&[
        &["1,250,Chair", "2,99,Lamp", "3,120,Table", "10,45,Mug"],
        &["1,20,3", "1,100,200", "2,5,5"],
        &["1,2024,x", "2,123,y", "12,7,z"],
        &["1,250,", "2,99,", "3,120,"],
        &["0,250", "1,30", "2,100"],
        &["7,120.50,a", "8,3.25,b", "9,100.00,c", "10,1.00,d"],
        &["998,100", "999,200", "1000,300"],
    ]);
}
#[test]
fn b2_guard_thousands() {
    sorts(&[
        &["900", "1,200", "10,000", "1,000,000"],
        &["999.99", "1,234.56", "12,000"],
        &["2 b", "1,000 a", "1,500, about", "2,000."],
        &["-1,200", "-900", "5", "1,100"],
        // Cannot be told apart: the order is the same.
        &["1,200", "2,150", "3,100"],
        &["1,250,300", "2,100,200", "10,100,100"],
    ]);
}
#[test]
fn b4_headings_versions_addresses() {
    sorts(&[
        &["1. Intro", "1.1 Goals", "1.1.1 Scope", "1.2 Terms", "1.10 More", "2 Setup", "2.1 Tools", "2.1.1 Rust"],
        &["1.2", "1.2.1", "1.2.2", "1.2.10", "1.3"],
        &["9.9.9.9", "10.0.0.1", "10.0.0.2", "10.0.0.10", "10.0.1.1"],
        &["0.9.1 old", "0.10.0 old", "1.0 new", "1.0.1 new"],
    ]);
}
#[test]
fn b4_no_digit_before_the_dot() {
    sorts(&[&["-1", "-.5", "-.25", ".25", "0.3", ".5", "1"]]);
}
#[test]
fn b4_money_and_plus() {
    sorts(&[
        &["$5", "$20", "$100"],
        &["-$20", "-$3", "$5", "$1,200.50"],
        &["€5", "€20", "€100"],
        &["£ 5", "£ 20", "£ 100"],
        &["-2", "1", "+3", "+10"],
        &["\u{2212}10", "\u{2212}5", "3"],
    ]);
}
#[test]
fn b4_ids_of_any_length() {
    sorts(&[
        &["12", "1339000000000000001", "1339000000000000002", "1339000000000000003"],
        &["9007199254740992", "9007199254740993", "9007199254740994"],
        &["1766480000000000100 a", "1766480000000000200 c", "1766480000000000300 b"],
        &["-123456789012345678901234567890123456789012", "-123456789012345678901234567890123456789011", "5", "123456789012345678901234567890123456789011", "123456789012345678901234567890123456789012"],
        // In what comes behind it too.
        &["1 id 340282366920938463463374607431768211457", "1 id 340282366920938463463374607431768211458"],
    ]);
}
#[test]
fn b4_guard_numbers() {
    sorts(&[
        &["-0.5", "0.5", "1.10", "1.25", "1.5", "1.9"],
        &["5%", "12.5%", "50%", "100%"],
        &["9:05", "9:30", "10:00", "12:15"],
        &["2024-02-01", "2024-03-01", "2024-03-15", "2025-01-01"],
        &["2-3 b", "10-12 a"],
        &["1st", "2nd", "10th"],
        &["5 a", "5 b", "5 c"],
        &["5 €", "20 €", "100 €"],
        &["2)", "3)", "10)"],
    ]);
    let mut h = open60(vec![]);
    // Equal ones keep their order, and so do lines without a number, at the end.
    for (t, want) in [("b\n2\na\n1\n\n", "1\n2\nb\na\n\n"), ("7\n007\n07\n1\n", "1\n7\n007\n07\n"), ("- 3\n- 1\n2\n", "2\n- 3\n- 1\n"), ("id,price\n2,100\n10,250\n1,999\n", "1,999\n2,100\n10,250\nid,price\n")] {
        assert_eq!(command(&mut h, marked(&format!("¦{t}"), "Plain Text"), Cmd::SortNumeric).rope.to_string(), want, "{t:?}");
    }
}
/// From any order of the lines the same comes out: only so is it an order.
#[test]
fn b4_any_lines_have_one_order() {
    let mut h = open60(vec![]);
    let mut r = Rnd(99);
    let mut bad = Vec::new();
    for _ in 0..1500 {
        let num = |r: &mut Rnd| match r.next(4) { 0 => r.next(4) + 1, 1 => r.next(30) + 1, 2 => r.next(900) + 100, _ => (1usize << 60) + r.next(5) };
        // No zero at the end: 1.50 is 1.5.
        let num = |r: &mut Rnd| { let n = num(r); if n % 10 == 0 { n + 1 } else { n }.to_string() };
        let mut v: Vec<String> = (0..r.next(8) + 2).map(|_| {
            let mut s = ["", "", "", "-", "$", "-€"][r.next(6)].to_string();
            if r.next(9) > 0 { s += &num(&mut r) } else { s += "." }
            if s.ends_with('.') { s += &format!("{}", r.next(9) + 1) }
            for _ in 0..r.next(4) { s += [".", ",", "-", " ", ", ", " a", ":"][r.next(7)]; s += &num(&mut r) }
            s
        }).collect();
        // The same but for the money sign is equal: it keeps its order.
        let bare = |s: &String| s.replace(['$', '€'], "");
        v.sort_by_key(bare);
        v.dedup_by_key(|s| bare(s));
        let mut out: Option<String> = None;
        for _ in 0..3 {
            for i in (1..v.len()).rev() { v.swap(i, r.next(i + 1)) }
            let is = command(&mut h, marked(&format!("¦{}\n", v.join("\n")), "Plain Text"), Cmd::SortNumeric).rope.to_string();
            match &out {
                Some(o) if *o != is => { bad.push(format!("{o:?}\n   or {is:?}")); break }
                _ => out = Some(is),
            }
        }
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 3: lines that cannot be done

const HARD: [&str; 4] = ["- foo_ and *bar", "- size_ is set by *ptr", "- (see data_) *important", "- some w1_w2_. *w3 text"];
#[test]
fn b3_a_long_list_with_lines_that_cannot_be_done() {
    let mut bad = Vec::new();
    let mut h = with("a.md", "x\n");
    for (what, n, every) in [("all of them hard", 400, 1), ("one in 40 hard", 800, 40)] {
        for cmd in [Cmd::MdBold, Cmd::MdItalic] {
            let lines: Vec<&str> = (0..n).map(|i| if i % every == 0 { HARD[i / every % 4] } else { "- an item with words" }).collect();
            let t = lines.join("\n") + "\n";
            let mut d = doc_of(&t, "Markdown");
            d.select(0, t.chars().count());
            let t0 = Instant::now();
            let mut d = command(&mut h, d, cmd);
            let ms = t0.elapsed().as_millis();
            println!("{what} {cmd:?} {ms} ms");
            if ms > 3000 { bad.push(format!("{n} lines, {what}, {cmd:?}: {ms} ms")) }
            let is = d.rope.to_string();
            let sign = if cmd == Cmd::MdBold { "**" } else { "*" };
            let want: String = lines.iter().map(|l| if HARD.contains(l) { format!("{l}\n") } else { format!("- {sign}{}{sign}\n", &l[2..]) }).collect();
            if is != want { bad.push(format!("{what} {cmd:?}: the lines that can be done are not all done, or others are: {:?}", is.chars().take(200).collect::<String>())) }
            if is != t { d.undo(); }
            if d.rope != t.as_str() { bad.push(format!("{what} {cmd:?}: undo")) }
        }
    }
    none_bad(bad);
}
/// All lines that can be done are; each may need other signs.
#[test]
fn b3_guard_each_line_that_can_be_done() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for (t, want) in [
        ("«- foo_ and *bar\n- one\n- two» x\n", "- foo_ and *bar\n- **one**\n- **two** x\n"),
        ("«one\nfoo_ and *bar\ntwo»\n", "**one**\nfoo_ and *bar\n**two**\n"),
        ("«# one\n\nfoo_ and *bar\n\n> two\n\n| a | d |\n|---|---|\n| b | c |»\n", "# **one**\n\nfoo_ and *bar\n\n> **two**\n\n| **a** | **d** |\n|---|---|\n| **b** | **c** |\n"),
        ("«- `a` *.md, *.txt x\n- foo_ and *bar\n- end»\n", "- __`a` *.md, *.txt x__\n- foo_ and *bar\n- **end**\n"),
    ] {
        let d = command(&mut h, marked(t, "Markdown"), Cmd::MdBold);
        let is = d.rope.to_string();
        if styled(&is) != styled(want) { bad.push(format!("{t:?}\n   is     {is:?}\n   should {want:?}")) }
        let two = command(&mut h, doc_with(&d), Cmd::MdBold).rope.to_string();
        if read(&two) != read(&marked(t, "Markdown").rope.to_string()) { bad.push(format!("{t:?} pressed twice: {two:?}")) }
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 5: apostrophes

#[test]
fn b5_an_apostrophe_after_a_sign_or_before_a_year() {
    let mut bad = Vec::new();
    for (name, t) in [
        ("a.js", "// the value of f(x)'s result"), ("a.dart", "/// The [button]'s highlight."), ("a.py", "# `name`'s value"), ("a.sh", "# the $(date)'s value"),
        ("a.c", "/* f()'s result */"), ("b.js", "// in the '90s"), ("a.html", "<p>the <b>cat</b>'s tail</p>"), ("b.html", "<p>In the '90s it was</p>"), ("a.yaml", "a: 1 # the (old)'s"),
    ] {
        check(&mut bad, name, &typed_in(name, t), t);
    }
    none_bad(bad);
}
#[test]
fn b5_guard_quotes_in_code() {
    let mut bad = Vec::new();
    // They still come in pairs.
    for (name, t, want) in [
        ("a.js", "f('", "f('')"), ("b.js", "let a = '", "let a = ''"), ("a.py", "x['", "x['']"), ("a.html", "<a href='", "<a href=''"), ("b.py", "print(a, '", "print(a, '')"), ("a.sh", "echo '", "echo ''"),
        ("a.php", "<?php $a = ['b' =>'", "<?php $a = ['b' =>'']"), ("c.js", "x = 1; // done\nf('", "x = 1; // done\nf('')"),
    ] {
        check(&mut bad, name, &typed_in(name, t), want);
    }
    for (name, t) in [("d.js", "g('a', 'b') // 'c' and \"d\""), ("d.sh", "echo ${a}'b' \"$c\"'d'"), ("d.py", "f'{x}' + 'y'"), ("d.html", "<a href='x' title='y'>it's</a>"), ("d.sql", "SELECT 'it''s' FROM t")] {
        check(&mut bad, name, &typed_in(name, t), t);
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 6: bold twice at an empty place

#[test]
fn b6_pressed_twice_at_no_word() {
    let mut bad = Vec::new();
    for t in ["¦", "word ¦", "a ¦ b", "- ¦\n- x"] {
        for (k, cmd) in [(Key::B, "bold"), (Key::I, "italic")] {
            let d = marked(t, "Markdown");
            let mut h = with("a.md", &d.rope.to_string());
            h.state_mut().doc_mut().set_cursor(d.cursor, false);
            press(&mut h, CA, k);
            press(&mut h, CA, k);
            check(&mut bad, &format!("{cmd} twice"), &now(&h), &t.replace('¦', "|"));
        }
    }
    // Bold, italic, and one of them back.
    for (keys, want) in [([Key::B, Key::I, Key::I], "a **|** b"), ([Key::B, Key::I, Key::B], "a *|* b"), ([Key::I, Key::B, Key::B], "a *|* b")] {
        let mut h = with("b.md", "a  b");
        go(&mut h, 0, 2);
        keys.iter().for_each(|k| press(&mut h, CA, *k));
        check(&mut bad, &format!("{keys:?}"), &now(&h), want);
    }
    // At several.
    let mut h = with("c.md", "a \nb \n");
    cursors(&mut h, &[(0, 2), (1, 2)]);
    press(&mut h, CA, Key::B);
    press(&mut h, CA, Key::B);
    check(&mut bad, "two cursors", &now(&h), "a |\nb |\n");
    none_bad(bad);
}
#[test]
fn b6_guard_pressed_once() {
    let mut bad = Vec::new();
    for (t, bold, italic) in [("a ¦ b", "a **|** b", "a *|* b"), ("a **¦** b", "", "a ***|*** b"), ("a *¦* b", "a ***|*** b", ""), ("a * ¦ * b", "a * **|** * b", "a * *|* * b")] {
        for (k, want) in [(Key::B, bold), (Key::I, italic)] {
            if want.is_empty() { continue }
            let d = marked(t, "Markdown");
            let mut h = with("a.md", &d.rope.to_string());
            h.state_mut().doc_mut().set_cursor(d.cursor, false);
            press(&mut h, CA, k);
            check(&mut bad, &format!("{t:?} {k:?}"), &now(&h), want);
        }
    }
    none_bad(bad);
}

// ------------------------------------------------------------------ 7, 8, 9: selections and cursors at the edge of what is left alone

#[test]
fn b7_a_selection_that_begins_in_code() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for t in ["```\ncode\n«```\n\ntext one\n\n- two» x\n", "```\nco«de\n```\n\ntext one\n\n- two» x\n", "intro\n\n~~~\na\nco«de\n\nb\n~~~\ntext one\n\n- two» x\n"] {
        makes(&mut h, t, "textonetwo", &mut bad);
    }
    none_bad(bad);
}
#[test]
fn b7_guard_only_code() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for t in ["```\nco«de\nmo»re\n```\n\ntext\n", "```\ncode\n«```»\n\ntext\n", "```\nco«de\n```\n»\ntext\n", "```\nco¦de\n```\n", "```\nco«de\nno end»\n"] {
        leaves(&mut h, t, &mut bad);
    }
    makes(&mut h, "te«xt\n\n```\nco»de\n```\n", "xt", &mut bad);
    none_bad(bad);
}
#[test]
fn b8_a_selection_that_begins_in_html() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for t in ["<!-- one\n\n«two\n-->\n\ntext three» x\n", "<style>\na { }\n\n«b { }\n</style>\n\ntext three» x\n", "<!-- one\n\ntwo\n«-->\n\ntext three» x\n"] {
        makes(&mut h, t, "textthree", &mut bad);
    }
    none_bad(bad);
}
#[test]
fn b8_guard_html_all_or_its_end() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    makes(&mut h, "«<!-- one\n\ntwo\n-->\n\ntext three» x\n", "textthree", &mut bad);
    makes(&mut h, "text «one\n\n<!-- two\n\nthree» -->\n\nfour\n", "one", &mut bad);
    leaves(&mut h, "<!-- one\n\n«two\n-->»\n\ntext\n", &mut bad);
    none_bad(bad);
}
#[test]
fn b9_only_properties_without_a_line_break() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    for t in ["---\ntitle: x\n---¦", "---\ntitle: x\n¦---", "---\ntitle: x\n«---»", "«---\ntitle: x\n---»", "---\ntitle: x\n\nb: y\n---¦"] {
        leaves(&mut h, t, &mut bad);
    }
    none_bad(bad);
}
#[test]
fn b9_guard_below_the_properties() {
    let mut h = open60(vec![]);
    let mut bad = Vec::new();
    makes(&mut h, "---\ntitle: x\n---\n«text»", "text", &mut bad);
    makes(&mut h, "---\ntitle: x\n---\nte¦xt", "text", &mut bad);
    makes(&mut h, "«---\ntitle: x\n---\n\ntext» x", "text", &mut bad);
    leaves(&mut h, "---\ntitle: x\n---¦\n", &mut bad);
    let d = command(&mut h, marked("---\ntitle: x\n---\n¦", "Markdown"), Cmd::MdBold);
    check(&mut bad, "an empty line below", &show(&d), "---\ntitle: x\n---\n**|**");
    none_bad(bad);
}
