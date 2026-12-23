//! Proofs for round 13, part b, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; bx are found while proving.
//! Run each in its own process: they share one session folder per process.
use super::feat_files::{click, open60};
use super::regress2::{C, H, N, file, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::{Caret, Document};

const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

// ------------------------------------------------------------------ helpers

/// The window with one file, the keyboard in its text.
fn with(name: &str, t: &str) -> H {
    let mut h = open60(vec![file(&format!("r14b-{name}"), name, t)]);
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

// ------------------------------------------------------------------ 1: bold at many cursors in one table or list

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
#[test]
fn b1_a_column_of_a_table_is_as_quick_as_one_selection() {
    let mut h = open60(vec![]);
    let head = "| a | b | c |\n|---|---|---|\n";
    let row = "| name0000 | some text here | more of it |\n".len();
    let table = |n: usize| format!("{head}{}", (0..n).map(|i| format!("| name{i:04} | some text here | more of it |\n")).collect::<String>());
    let t = table(300);
    let one = quickest(|| {
        let n = t.chars().count();
        let d = command(&mut h, at_all(&t, "Markdown", [(0, n)].into_iter()), Cmd::MdBold);
        assert!(d.rope.to_string().contains("**name0299**"));
    });
    let b = Instant::now();
    let d = command(&mut h, at_all(&t, "Markdown", (0..300).map(|i| head.len() + i * row + 2).map(|p| (p, p + 8))), Cmd::MdBold);
    let many = b.elapsed();
    let want: String = (0..300).map(|i| format!("| **name{i:04}** | some text here | more of it |\n")).collect();
    assert_eq!(d.rope.to_string(), format!("{head}{want}"));
    println!("one selection {one:?}, 300 cursors {many:?}");
    assert!(many < one * 40 + Duration::from_millis(250), "bold in a column of 300 rows takes {many:?}; the whole table as one selection takes {one:?}");
}
#[test]
fn b1_one_word_at_the_end_of_a_long_list() {
    let mut h = open60(vec![]);
    let t: String = (0..20_000).map(|i| format!("- item {i} with some text in it\n")).collect();
    let page = quickest(|| drop(crate::mddom::parse(&t)));
    let p = t.len() - 5;
    let one = quickest(|| drop(command(&mut h, at_all(&t, "Markdown", [(p, p)].into_iter()), Cmd::MdBold)));
    println!("the page {page:?}, one word {one:?}");
    // It has to be read before and after, by two parsers at most.
    assert!(one < page * 10 + Duration::from_millis(100), "one word in a list of 20,000 lines takes {one:?}; to read the whole page takes {page:?}");
}
#[test]
fn b1_everything_selected_in_a_long_text() {
    let mut h = open60(vec![]);
    let mut time = |n: usize| {
        let t: String = (0..n).map(|i| format!("Text {i} with **some** text and *more* in it.\n\n")).collect();
        let l = t.len();
        quickest(|| drop(command(&mut h, at_all(&t, "Markdown", [(0, l)].into_iter()), Cmd::MdBold)))
    };
    let (small, large) = (time(10_000), time(80_000));
    println!("10,000 paragraphs {small:?}, 80,000 {large:?}");
    assert!(large < small * 16, "8 times the text takes {:.0} times as long: {small:?} and {large:?}", large.as_secs_f64() / small.as_secs_f64());
}
/// Any text with cursors and selections in it: the command does what it does
/// at one cursor after the other.
#[test]
fn b1_guard_the_same_as_one_after_the_other() {
    let mut h = open60(vec![]);
    let mut r = Rnd(1401);
    let (mut n, mut other_text, mut bad) = (0, 0, Vec::new());
    for _ in 0..5_000 {
        let mut t = String::new();
        // Not a star right beside a word: there it cannot always be done, and
        // together with its neighbour it sometimes can.
        let made = |r: &mut Rnd| loop { let m = made(r); if !m.glued { break m } };
        match r.next(4) {
            0 => {
                t += "| a | b |\n|---|---|\n";
                for _ in 0..r.next(5) + 2 { let m = made(&mut r).t.replace('\n', " "); t += &format!("| {m} | w90 *w91* |\n"); }
            }
            1 => for _ in 0..r.next(5) + 2 { let m = made(&mut r).t.replace('\n', " "); t += &format!("- {m}\n"); },
            _ => for i in 0..r.next(3) + 1 { if i > 0 { t += "\n\n" } t += &made(&mut r).t; },
        }
        let cs: Vec<char> = t.chars().collect();
        let mut all = Vec::new();
        let mut i = 0;
        while i < cs.len() {
            if cs[i] != 'w' { i += 1; continue; }
            let mut j = i + 1;
            while j < cs.len() && cs[j].is_ascii_digit() { j += 1 }
            match r.next(5) {
                0 => all.push((i + 1, i + 1)),
                1 => all.push((i, j)),
                2 => { let e = (j + r.next(8)).min(cs.len()); all.push(if r.next(2) == 0 { (i, e) } else { (e, i) }); j = e }
                _ => {}
            }
            i = j;
        }
        if r.next(12) == 0 { let p = r.next(cs.len() + 1); all.push((p, p)) }
        // Code is one thing: not two of them in one. And none that touch.
        let code = |p: usize| cs[..p].iter().filter(|c| **c == '`').count() % 2 == 1;
        all.retain(|&(a, b)| !code(a) && !code(b));
        all.sort_by_key(|&(a, b)| a.min(b));
        all.dedup_by(|x, y| x.0.min(x.1) <= y.0.max(y.1));
        if all.len() < 2 { continue; }
        n += 1;
        let k = r.next(all.len());
        let new = || { let mut d = doc_of(&t, "Markdown"); d.set_carets(all.iter().map(|&(a, c)| Caret { anchor: a, cursor: c, goal: None }).collect(), k); d };
        let (sign, cmd) = [("**", Cmd::MdBold), ("*", Cmd::MdItalic)][r.next(2)];
        // Of two cursors in one word one is left before anything is done.
        let before = { let mut d = new(); d.one_per_word(); show(&d) };
        let mut one = new();
        one_by_one(&mut one, sign);
        let mut two = command(&mut h, new(), cmd);
        // The same letters bold on the page and the same ones selected. Where a
        // selection ends among the signs beside a word does not count, nor does
        // the text itself, which may have its signs in another order.
        let (x, y) = (one.rope.to_string(), two.rope.to_string());
        other_text += usize::from(x != y);
        let letters = |d: &Document| {
            let cs: Vec<char> = d.rope.chars().collect();
            let at = |p: usize| cs[..p].iter().filter(|c| !"*_".contains(**c)).count();
            (d.carets().0.iter().map(|c| (at(c.anchor), at(c.cursor))).collect::<Vec<_>>(), at(d.cursor))
        };
        if read(&x) != read(&y) || letters(&one) != letters(&two) { bad.push(format!("{before:?} {sign}\n   one by one {:?}\n   at once    {:?}", show(&one), show(&two))); continue }
        if one.rope != t.as_str() && (!two.undo() || show(&two) != before) { bad.push(format!("{before:?} {sign}: one undo gives {:?}", show(&two))) }
    }
    bad.sort_by_key(String::len);
    println!("{n} texts, {} differ, {other_text} have other signs", bad.len());
    assert!(bad.is_empty(), "{} of {n} differ, such as\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
}

// ------------------------------------------------------------------ 2: a highlight that ends in bold

/// What is highlighted on the page, each in brackets.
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
#[test]
fn b2_highlights_with_bold_links_and_code_in_them() {
    let mut bad = Vec::new();
    for (t, want) in [
        ("==some **bold**==", "{somebold}"),
        ("==**word**==", "{word}"),
        ("a ==*word*==, b", "a{word},b"),
        ("==see [a](b)== c", "{seea}c"),
        ("==`code`==", "{code}"),
        ("a==**b**==c", "a{b}c"),
        ("==[[note]]== and ==x **y**==", "{note}and{xy}"),
        ("| ==**a**== | b |\n|---|---|\n| c | ==d *e*== |\n", "{a}bc{de}"),
    ] {
        let is = highlighted(t);
        if is != want { bad.push(format!("{t:?} is {is}, not {want}")) }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Bold in a highlight: it stays one.
#[test]
fn b2_bold_in_a_highlight() {
    let mut h = with("m.md", "a ==word== b\n");
    go(&mut h, 0, 6);
    run(&mut h, Cmd::MdBold);
    let t = text(&h);
    assert_eq!(styled(&t).matches('\u{332}').count(), 4, "test setup: {t:?}");
    assert_eq!(highlighted(&t), "a{word}b", "bold with the cursor in a highlighted word gives {t:?}");
}
#[test]
fn b2_guard_what_is_no_highlight() {
    for (t, want) in [
        ("==**b** some== c", "{bsome}c"),
        ("a == **b** == c", "a==b==c"),
        ("if **a** == b or **c** == d", "ifa==borc==d"),
        ("if a== **b** or c", "ifa==borc"),
        ("**a** ==b== c", "a{b}c"),
        ("**a**==b== c", "a{b}c"),
        ("**a==** b ==c==", "a==b{c}"),
        ("`==`**a**==", "==a=="),
        ("==a **b** c== d == e", "{abc}d==e"),
        ("**a** ==== b", "a====b"),
        ("==a", "==a"),
    ] {
        assert_eq!(highlighted(t), want, "{t:?}");
    }
}

// ------------------------------------------------------------------ 3: bold in links and tags the parser does not name

const DEFS: &str = "\n\n[Foo]: http://x\n[docs]: http://y\n[Unreleased]: http://z\n[^note]: the note\n";
/// Pressed at the cursors: the letters, links and tags of the page stay.
fn page_kept(t: &str, bad: &mut Vec<String>, nothing: &mut usize) {
    for sign in ["**", "*"] {
        let mut d = marked(t, "Markdown");
        let was = d.rope.to_string();
        let cut = |s: &str| s.strip_suffix(DEFS).unwrap_or(s).to_string();
        one_by_one(&mut d, sign);
        let one = d.rope.to_string();
        *nothing += usize::from(one == was);
        let (x, y) = (within(&was), within(&one));
        if x != y {
            let part = |a: &Vec<(char, String)>, b: &Vec<(char, String)>| a.iter().filter(|c| !b.contains(c)).map(|c| format!("{}{}", c.0, c.1)).take(3).collect::<Vec<_>>().join(" ");
            bad.push(format!("{:?} {sign}: {:?}, on the page not {:?} but {:?}", cut(t), cut(&one), part(&x, &y), part(&y, &x)));
            continue;
        }
        one_by_one(&mut d, sign);
        if within(&d.rope.to_string()) != x { bad.push(format!("{:?} {sign}, pressed twice: {:?}", cut(t), cut(&d.rope.to_string()))) }
    }
}
fn all_kept(cases: &[&str]) {
    let (mut bad, mut nothing) = (Vec::new(), 0);
    cases.iter().for_each(|t| page_kept(&format!("{t}{DEFS}"), &mut bad, &mut nothing));
    println!("{nothing} times nothing happened");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
#[test]
fn b3_links_defined_further_down() {
    all_kept(&["See [Fo¦o] now.", "See [«Foo»] now.", "## [Unrel¦eased] - 2020", "See [text][fo¦o] now.", "See [the d¦ocs][docs] now.", "See [Fo¦o][] now.", "A word[^no¦te] now.", "- a\n- [Fo¦o], [do¦cs]", "| [Fo¦o] | b |\n|---|---|\n| c | d[^no¦te] |"]);
}
#[test]
fn b3_tags_and_bare_addresses() {
    all_kept(&["see #ta¦g now", "#ta¦g", "a #ta«g now»", "write to me@ho¦st.com now", "write to m¦e@host.com now", "see http://a.b/c¦d now", "see www.a¦b.com now", "see (http://a.b/c¦d) now", "- http://a.b/c¦d_e.", "«see http://a».b/cd now", ":smi¦le: x", "x^2¦^ y"]);
}
#[test]
fn b3_guard_whole_ones_and_words_beside() {
    let (mut bad, mut nothing) = (Vec::new(), 0);
    for t in ["«see [Foo] now»", "see «#tag» now", "see «http://a.b/cd» now", "«me@host.com»", "wo¦rd #tag", "[Bar] wo¦rd [Foo]", "a [Ba¦r] b", "#1¦ a", "a # b¦ c", "10:30¦:20", "see «[Foo]» now", "x a¦@ b"] {
        page_kept(&format!("{t}{DEFS}"), &mut bad, &mut nothing);
    }
    assert!(bad.is_empty() && nothing == 0, "{nothing} times nothing happened\n{}", bad.join("\n"));
}
/// Everything the page knows, at random; whole pieces or a cursor in one.
#[test]
fn b3_any_line_keeps_its_links() {
    let bits = ["word", "two words", "**bold**", "*it*", "`code`", "[link](u)", "[Foo]", "[text][docs]", "[docs][]", "[Bar]", "word[^note]", "~~out~~", "#tag", "http://a.b/c", "www.ab.com", "me@host.com", "[[note]]", "[[note|shown]]", "<http://c.d>", "(in brackets)", "\"quoted\"", "a_b_c", "5 * 3", "don't", "日本", "word:", "**#tag**", "***both***"];
    let mut r = Rnd(1403);
    let (mut bad, mut nothing, mut n) = (Vec::new(), 0, 0);
    for _ in 0..12_000 {
        let k = r.next(4) + 1;
        let (mut a, mut b) = (r.next(k), r.next(k));
        if a > b { (a, b) = (b, a) }
        let at_cursor = r.next(2) == 0;
        let mut t = ["", "", "- ", "> ", "# "][r.next(5)].to_string();
        for i in 0..k {
            let p = bits[r.next(bits.len())];
            if i > 0 { t += [" ", " ", ", "][r.next(3)] }
            if !at_cursor && i == a { t.push('«') }
            if at_cursor && i == a {
                let cs: Vec<char> = p.chars().collect();
                let spots: Vec<usize> = (1..cs.len()).filter(|&i| cs[i].is_alphanumeric() && cs[i - 1].is_alphanumeric()).collect();
                let at = if spots.is_empty() { cs.len() } else { spots[r.next(spots.len())] };
                t.extend(&cs[..at]); t.push('¦'); t.extend(&cs[at..]);
            } else { t += p }
            if !at_cursor && i == b { t.push('»') }
        }
        n += 1;
        page_kept(&format!("{t}{DEFS}"), &mut bad, &mut nothing);
    }
    bad.sort_by_key(String::len);
    println!("{n} lines, {} wrong, {nothing} times nothing happened", bad.len());
    assert!(bad.is_empty(), "{} of {n}, such as\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
    assert!(nothing * 4 < n, "{nothing} times nothing happened");
}
/// Not in the report, where "with all of it selected everything is in order".
#[test]
fn bx1_callouts_block_names_and_parts_of_highlights() {
    all_kept(&["> [!no¦te] Title\n> text", "«> [!note] Title\n> text»", "«text ^block»", "text ^blo¦ck", "- «item ^here»", "[TO¦C]", "a «b ==two» words== c"]);
}

// ------------------------------------------------------------------ 4: two comments are not one

#[test]
fn b4_two_comments_in_one_line_or_selection() {
    let mut bad = Vec::new();
    for (name, t) in [
        ("a.css", "/* a */ co¦lor: red; /* b */\np { }\n"),
        ("b.css", "«/* a */ color: red; /* b */»\np { }\n"),
        ("c.css", "/* a */ co¦lor: red; /* b */\nx¦ y\n"),
        ("a.html", "«<!-- start -->\n<p>x</p>\n<!-- end -->»\n<p>y</p>\n"),
        ("a.md", "<!-- a --> te¦xt <!-- b -->\n"),
        ("d.css", "/* a *//*¦ b */\n"),
    ] {
        let d = marked(t, "Plain Text");
        let t = d.rope.to_string();
        let mut h = with(name, &t);
        let (all, main) = d.carets();
        carets(&mut h, all.iter().map(|c| (c.anchor, c.cursor)).collect(), main);
        run(&mut h, Cmd::ToggleComment);
        let one = text(&h);
        let count = |s: &str| ["/*", "*/", "<!--", "-->"].map(|x| s.matches(x).count());
        if count(&one).iter().zip(count(&t)).any(|(a, b)| *a < b) {
            bad.push(format!("{name}: {t:?} becomes {one:?}: two comments have lost one sign each"));
        }
        if one != t { run(&mut h, Cmd::ToggleComment) }
        if text(&h) != t { bad.push(format!("{name}: {t:?} pressed twice: {:?}", text(&h))) }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Text with a comment in it goes in and comes out again, as before.
#[test]
fn b4_guard_there_and_back() {
    for (name, t, one) in [
        ("a.css", "/* a: b */\n", Some("a: b\n")),
        ("b.css", "/* a /* b */\n", Some("a /* b\n")),
        ("c.css", "a { /* b */ color: red }\n", None),
        ("d.css", "a: b;\n", Some("/* a: b; */\n")),
        ("a.html", "<p>x</p> <!-- a --> <p>y</p>\n", None),
        ("e.css", "/**/\n", None),
    ] {
        let mut h = with(name, t);
        for two in [false, true] {
            if two { let n = t.trim_end().chars().count(); select(&mut h, 0, n) } else { go(&mut h, 0, 2) }
            run(&mut h, Cmd::ToggleComment);
            let is = text(&h);
            assert!(one.is_none_or(|o| o == is), "{t:?}: {is:?}");
            assert_ne!(is, t);
            if t != "/**/\n" {
                run(&mut h, Cmd::ToggleComment);
                assert_eq!(text(&h), t, "there it was {is:?}");
            }
            undo(&mut h);
            while h.state_mut().doc_mut().undo() {}
            assert_eq!(text(&h), t);
        }
    }
}

// ------------------------------------------------------------------ 5: upper case with two cursors in a word

#[test]
fn b5_every_cursor_stays_at_its_letter() {
    let mut bad = Vec::new();
    for (t, c, want) in [
        ("one w¦or¦d here\n", Cmd::Upper, "one W|OR|D here\n"),
        ("one w¦o¦r¦d here\n", Cmd::TitleCase, "one W|o|r|d here\n"),
        ("ONE W¦OR¦D here\n", Cmd::Lower, "ONE w|or|d here\n"),
        ("st¦raß¦e x¦y\n", Cmd::Upper, "ST|RASS|E X|Y\n"),
        ("one «wo»r¦d\n", Cmd::Upper, "one «WO»R|D\n"),
    ] {
        let d = marked(t, "Plain Text");
        let mut h = with("a.txt", &d.rope.to_string());
        let (all, main) = d.carets();
        carets(&mut h, all.iter().map(|c| (c.anchor, c.cursor)).collect(), main);
        run(&mut h, c);
        let is = show(h.state().doc());
        if is != want { bad.push(format!("{:?}, {c:?}: {is:?}, not {want:?}", show(&d))) }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
#[test]
fn b5_guard_one_cursor_and_undo() {
    for (t, want) in [("st¦raße\n", "ST|RASSE\n"), ("a¦b c¦d\n", "A|B C|D\n"), ("«ab» «cd»\n", "«AB» «CD»\n"), ("straß¦e\n", "STRASS|E\n")] {
        let d = marked(t, "Plain Text");
        let mut h = with("a.txt", &d.rope.to_string());
        let (all, main) = d.carets();
        carets(&mut h, all.iter().map(|c| (c.anchor, c.cursor)).collect(), main);
        run(&mut h, Cmd::Upper);
        assert_eq!(show(h.state().doc()), want);
        undo(&mut h);
        assert_eq!(show(h.state().doc()), show(&d));
    }
}

// ------------------------------------------------------------------ 6: how many times a macro was played

/// `foo` searched and the first one selected; recorded; undone; played to the end.
fn played(name: &str, t: &str, keys: impl Fn(&mut H)) -> (String, String) {
    let mut h = with(name, t);
    press(&mut h, C, Key::F);
    h.state_mut().search.query.text = "foo".into();
    h.run_steps(2);
    press(&mut h, N, Key::Escape);
    focus(&mut h);
    let first = t.find("foo").unwrap_or(0);
    let at = |h: &mut H| if t.contains("foo") { select(h, first, first + 3) } else { go(h, 0, 0) };
    at(&mut h);
    record(&mut h, |h| keys(h));
    while h.state_mut().doc_mut().undo() {}
    at(&mut h);
    run(&mut h, Cmd::PlayToEnd);
    (text(&h), toast(&h))
}
#[test]
fn b6_the_last_round_counts() {
    let change_find = |h: &mut H| { type_str(h, "R"); press(h, N, Key::F3) };
    let mut bad = Vec::new();
    for (i, (t, want, n)) in [("foo a\nlast\n", "R a\nlast\n", "Played 1 time"), ("foo a\nx foo\nfoo foo\nlast\n", "R a\nx R\nR R\nlast\n", "Played 4 times")].into_iter().enumerate() {
        let (is, said) = played(&format!("m{i}.txt"), t, change_find);
        assert_eq!(is, want);
        if said != n { bad.push(format!("{t:?}, each foo changed: \"{said}\", not \"{n}\"")) }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// A round in which nothing was found, and nothing done, does not count.
#[test]
fn b6_guard_find_first() {
    let find_change = |h: &mut H| { press(h, N, Key::F3); type_str(h, "R") };
    // From the first one selected F3 goes to the second.
    assert_eq!(played("g.txt", "foo a\nx foo\nfoo b\nlast\n", find_change), ("foo a\nx R\nR b\nlast\n".into(), "Played 2 times".into()));
}

// ------------------------------------------------------------------ bx: input methods, dragging, the find bar

fn ime(h: &mut H, e: egui::ImeEvent) {
    event(h, egui::Event::Ime(e));
}
fn composing(h: &mut H, t: &str) {
    ime(h, egui::ImeEvent::Preedit { text: t.into(), active_range_chars: None });
}
/// Korean input and on-screen keyboards take back letters and put in others.
#[test]
fn bx2_an_input_method_at_several_cursors() {
    let mut h = with("a.txt", "abc 1\nabc 2\nabc 3\n");
    cursors(&mut h, &[(0, 3), (1, 3), (2, 3)]);
    ime(&mut h, egui::ImeEvent::Commit("x".into()));
    assert_eq!(text(&h), "abcx 1\nabcx 2\nabcx 3\n", "test setup");
    ime(&mut h, egui::ImeEvent::DeleteSurrounding { before_chars: 1, after_chars: 0 });
    ime(&mut h, egui::ImeEvent::Commit("y".into()));
    assert_eq!(show(h.state().doc()), "abcy| 1\nabcy| 2\nabcy| 3\n", "three cursors, x put in and replaced by y");
}
#[test]
fn bx3_a_macro_of_an_input_method() {
    let mut h = with("a.txt", "\n");
    record(&mut h, |h| {
        ime(h, egui::ImeEvent::Commit("teh".into()));
        ime(h, egui::ImeEvent::DeleteSurrounding { before_chars: 3, after_chars: 0 });
        ime(h, egui::ImeEvent::Commit("the".into()));
    });
    assert_eq!(text(&h), "the\n", "test setup");
    while h.state_mut().doc_mut().undo() {}
    go(&mut h, 0, 0);
    run(&mut h, Cmd::PlayMacro);
    assert_eq!(text(&h), "the\n", "recorded with an on-screen keyboard that corrects a word, then played");
}
/// Composing at the start of the first file, then this. Either the input method
/// is told to end, or what it gives goes where it was begun.
fn composed_there(h: &mut H, what: &str, was: &str, events: Vec<egui::Event>) -> Option<String> {
    composing(h, "にほ");
    let mut told = false;
    let mut frame = |h: &mut H| {
        h.run_steps(1);
        told |= h.output().platform_output.ime.as_ref().is_some_and(|i| i.should_interrupt_composition);
    };
    // Each in a frame of its own, or a frame would not be looked at.
    for e in events {
        h.event(e);
        frame(h);
    }
    (0..3).for_each(|_| frame(h));
    if !told { ime(h, egui::ImeEvent::Commit("日本".into())) }
    let all: Vec<String> = h.state().docs.iter().map(|d| d.rope.to_string()).collect();
    let right = told || all[0] == format!("日本{was}") || all[0] == format!("にほ{was}");
    (!right).then(|| format!("{what} while composing at the start of the first file: {all:?}"))
}
#[test]
fn bx4_composed_text_goes_where_it_was_begun() {
    let mut bad = Vec::new();
    let mut h = with("a.txt", "one\ntwo\nthree\n");
    let p = spot(&mut h, 12);
    go(&mut h, 0, 0);
    let button = |pressed| egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: N };
    bad.extend(composed_there(&mut h, "a click in the third line", "one\ntwo\nthree\n", vec![egui::Event::PointerMoved(p), button(true), button(false)]));
    let mut h = open60(vec![file("r14b-t1", "a.txt", "one\n"), file("r14b-t2", "b.txt", "other\n")]);
    h.state_mut().active = 0;
    h.run_steps(3);
    focus(&mut h);
    go(&mut h, 0, 0);
    let key = |pressed| egui::Event::Key { key: Key::Tab, physical_key: None, pressed, repeat: false, modifiers: C };
    bad.extend(composed_there(&mut h, "Ctrl+Tab", "one\n", vec![key(true), key(false)]));
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
#[test]
fn bx4_guard_composing_goes_on() {
    let mut h = with("a.txt", "one\n");
    go(&mut h, 0, 3);
    for t in ["に", "にほ", "日本"] {
        composing(&mut h, t);
        assert!(!h.output().platform_output.ime.as_ref().unwrap().should_interrupt_composition);
    }
    ime(&mut h, egui::ImeEvent::Commit("日本".into()));
    assert_eq!(text(&h), "one日本\n");
}
/// Alt+Shift+click, and again to make the block larger.
#[test]
fn bx5_a_block_made_larger() {
    let t: String = (0..8).map(|i| format!("{i}abcdefghi\n")).collect();
    let mut h = with("a.txt", &t);
    let at = |h: &mut H, l: usize, c: usize| { let p = editor::pos_of(h.state().doc(), l, c); spot(h, p) };
    let (p, q) = (at(&mut h, 3, 4), at(&mut h, 5, 7));
    go(&mut h, 1, 2);
    let m = Modifiers::ALT.plus(Modifiers::SHIFT);
    drag(&mut h, p, p, m);
    assert_eq!(show(h.state().doc()).matches("«bc»").count(), 3, "test setup: {:?}", show(h.state().doc()));
    drag(&mut h, q, q, m);
    let is = show(h.state().doc());
    assert_eq!(is.matches("«bcdef»").count(), 5, "from line 2, column 2 to line 6, column 7: {is:?}");
}
/// The cursor and the scrolled place when a button is down over all kinds of
/// text: the selection begins where it was pressed and ends where it is let go.
#[test]
fn bx6_guard_dragging() {
    let t = "first line\n\twith a tab\n日本語 wide\n\nlast one here\n";
    let mut h = with("a.txt", t);
    let mut r = Rnd(1406);
    let n = t.chars().count();
    let spots: Vec<egui::Pos2> = (0..n).map(|p| spot(&mut h, p)).collect();
    for _ in 0..60 {
        let (a, b) = (r.next(n), r.next(n));
        if spots[a].distance(spots[b]) < 6.0 { continue; }
        if r.next(3) == 0 { cursors(&mut h, &[(0, 1), (1, 3)]) }
        drag(&mut h, spots[a], spots[b], N);
        let d = h.state().doc();
        assert_eq!((d.anchor, d.cursor, d.extra.len()), (a, b, 0), "dragged from {a} to {b}");
        type_str(&mut h, "Q");
        let (x, y) = (a.min(b), a.max(b));
        let want: String = t.chars().take(x).chain(['Q']).chain(t.chars().skip(y)).collect();
        assert_eq!(text(&h), want);
        undo(&mut h);
        assert_eq!((text(&h).as_str(), h.state().doc().selection()), (t, (x, y)));
    }
}
/// Two files side by side with the find bar open: it is about the side in use.
fn two_files(a: &str, b: &str) -> H {
    let mut h = open60(vec![file("r14b-s1", "a.txt", a), file("r14b-s2", "b.txt", b)]);
    h.state_mut().active = 0;
    h.run_steps(2);
    press(&mut h, CA, Key::V);
    press(&mut h, N, Key::F8);
    h.state_mut().active = 1;
    h.run_steps(3);
    press(&mut h, N, Key::F8);
    h.run_steps(3);
    assert!(text(&h) == a && h.state().other.is_some(), "test setup: {:?}", text(&h));
    h
}
#[test]
fn bx7_guard_the_find_bar_and_the_other_side() {
    let long: String = (0..50).map(|i| format!("foo {i} foo\n")).collect();
    let mut h = two_files(&long, "x foo\n");
    press(&mut h, C, Key::F);
    h.state_mut().search.query.text = "foo".into();
    h.run_steps(3);
    assert_eq!(h.state().search.matches.len(), 100);
    press(&mut h, N, Key::F8);
    h.run_steps(2);
    assert_eq!((text(&h).as_str(), h.state().search.matches.clone()), ("x foo\n", vec![(2, 5)]));
    press(&mut h, N, Key::F3);
    assert_eq!(show(h.state().doc()), "x «foo»\n");
    replace_all(&mut h, "foo", "bar");
    assert_eq!(text(&h), "x bar\n");
    // A click into the long one, where its matches are many.
    let p = pos2(300.0, 300.0);
    mouse(&mut h, p, Some(true), N);
    mouse(&mut h, p, Some(false), N);
    h.run_steps(2);
    assert_eq!((text(&h), h.state().search.matches.len()), (long.clone(), 100), "the first file is as it was");
    // And back into the short one.
    let p = pos2(h.ctx.content_rect().right() - 100.0, 300.0);
    mouse(&mut h, p, Some(true), N);
    mouse(&mut h, p, Some(false), N);
    h.run_steps(2);
    assert_eq!((text(&h).as_str(), h.state().search.matches.len()), ("x bar\n", 0));
}
/// Copied here, then something else in another program.
#[test]
fn bx9_guard_what_another_program_copied() {
    let mut h = with("a.txt", "one two\none two\n\n\n");
    carets(&mut h, vec![(0, 3), (8, 11)], 0);
    let own = copy(&mut h);
    assert_eq!(own, "one\none");
    cursors(&mut h, &[(2, 0), (3, 0)]);
    paste(&mut h, "from outside");
    assert_eq!(text(&h), "one two\none two\nfrom outside\nfrom outside\n");
    undo(&mut h);
    paste(&mut h, "a\r\nb");
    assert_eq!(text(&h), "one two\none two\na\nb\n");
    undo(&mut h);
    paste(&mut h, &own.replace('\n', "\r\n"));
    assert_eq!(text(&h), "one two\none two\none\none\n");
    // The line without a selection, then the same words from outside, without a line break.
    undo(&mut h);
    go(&mut h, 0, 2);
    assert_eq!(copy(&mut h), "one two\n");
    go(&mut h, 2, 0);
    paste(&mut h, "one two");
    assert_eq!(text(&h), "one two\none two\none two\n\n");
}
#[test]
fn bx9_guard_a_macro_with_a_paste_from_outside() {
    let mut h = with("a.txt", "one x\ntwo x\n");
    select(&mut h, 0, 3);
    record(&mut h, |h| {
        copy(h);
        press(h, N, Key::End);
        paste(h, "-out-");
        paste(h, "one");
    });
    assert_eq!(text(&h), "one x-out-one\ntwo x\n");
    let p = text(&h).find("two").unwrap();
    select(&mut h, p, p + 3);
    run(&mut h, Cmd::PlayMacro);
    assert_eq!(text(&h), "one x-out-one\ntwo x-out-two\n");
}
