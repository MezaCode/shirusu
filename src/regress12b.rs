//! Proofs for round 12, part b, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; bx are found while proving.
//! `measure` ones only print, and are ignored.
//! Run each in its own process: they share one session folder per process.
use super::feat_files::{click, open60};
use super::regress2::{C, H, N, S, file, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::Caret;

const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

// ------------------------------------------------------------------ helpers

/// The window with one file, the keyboard in its text.
fn with(name: &str, t: &str) -> H {
    let mut h = open60(vec![file(&format!("r12b-{name}"), name, t)]);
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

// ------------------------------------------------------------------ 1: whole lines cut at several cursors

/// Cut and pasted at once, all is as before.
fn cut_and_pasted(cases: &[(&str, &[(usize, usize)])]) {
    let mut bad = String::new();
    for (i, (t, at)) in cases.iter().enumerate() {
        let mut h = with(&format!("cut{i}.txt"), t);
        cursors(&mut h, at);
        let clip = cut(&mut h);
        paste(&mut h, &clip);
        if text(&h).trim_end() != t.trim_end() {
            bad += &format!("\n{t:?}, cursors in lines {:?}: after cut and paste {:?}", at.iter().map(|a| a.0 + 1).collect::<Vec<_>>(), text(&h));
        }
    }
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b1_neighbouring_lines_and_another() {
    cut_and_pasted(&[("one\ntwo\nsix\nten\nend\n", &[(0, 1), (1, 1), (3, 1)]), ("one\ntwo\nsix\nten\nend\nfin\n", &[(0, 1), (2, 1), (3, 0), (4, 2)])]);
}
#[test]
fn b1_the_last_line() {
    cut_and_pasted(&[("one\ntwo\nsix", &[(0, 1), (2, 1)]), ("one\ntwo\nsix\nten\nend", &[(0, 0), (2, 3), (4, 3)])]);
}
#[test]
fn b1_neighbours_at_the_end() {
    cut_and_pasted(&[("one\ntwo\nsix\nten", &[(0, 1), (2, 1), (3, 1)])]);
}
#[test]
fn b1_guard_other_pastes() {
    cut_and_pasted(&[("one\ntwo\nsix\nten\n", &[(0, 1), (2, 1)]), ("one\ntwo\nsix\n", &[(0, 1), (1, 1)]), ("one\ntwo\nsix\nten\n", &[(0, 0), (0, 2), (2, 1)])]);
    // Three lines cut, then as many cursors elsewhere: a line for each.
    let mut h = with("g1.txt", "one\ntwo\nsix\nten\na\nb\nc\n");
    cursors(&mut h, &[(0, 1), (1, 1), (3, 1)]);
    let clip = cut(&mut h);
    assert_eq!((clip.as_str(), text(&h).as_str()), ("one\ntwo\nten\n", "six\na\nb\nc\n"));
    cursors(&mut h, &[(1, 0), (2, 0), (3, 0)]);
    paste(&mut h, &clip);
    assert_eq!(text(&h), "six\none\na\ntwo\nb\nten\nc\n");
    // At one cursor all of them, and text from elsewhere is shared out.
    let mut h = with("g2.txt", "one\ntwo\nsix\n");
    go(&mut h, 2, 0);
    paste(&mut h, &clip);
    assert_eq!(text(&h), "one\ntwo\none\ntwo\nten\nsix\n");
    cursors(&mut h, &[(0, 0), (1, 0)]);
    paste(&mut h, "1\n2\n");
    assert_eq!(text(&h), "1one\n2two\none\ntwo\nten\nsix\n");
}

// ------------------------------------------------------------------ 2: undo and “only in the selection”

const CATS: &str = "cat 1\ncat 2\ncat 3\ncat 4\ncat 5\n";
fn only_in(h: &mut H, a: usize, b: usize) {
    select(h, a, b);
    press(h, C, Key::H);
    click(h, "Only in the selection");
    assert_eq!(h.state().doc().search_in, Some((a, b)), "test setup");
}
fn dogs(h: &mut H, want: &str, what: &str) {
    replace_all(h, "cat", "dog");
    assert_eq!(text(h), want, "{what}");
}
#[test]
fn b2_the_bar_opened_again() {
    let mut h = with("a.txt", CATS);
    only_in(&mut h, 0, 18);
    go(&mut h, 3, 2);
    focus(&mut h);
    press(&mut h, CS, Key::L);
    assert_eq!(text(&h), "cat 1\ncat 2\ncat 3\ncat 5\n", "test setup");
    press(&mut h, C, Key::H);
    focus(&mut h);
    undo(&mut h);
    dogs(&mut h, "dog 1\ndog 2\ndog 3\ncat 4\ncat 5\n", "only the first three lines were chosen; line 4 was deleted, the bar opened again and the line brought back");
}
#[test]
fn b2_chosen_after_the_line_below_went() {
    let mut h = with("a.txt", CATS);
    go(&mut h, 3, 2);
    press(&mut h, CS, Key::L);
    only_in(&mut h, 0, 18);
    focus(&mut h);
    undo(&mut h);
    assert_eq!(text(&h), CATS, "test setup");
    dogs(&mut h, "dog 1\ndog 2\ndog 3\ncat 4\ncat 5\n", "line 4 was deleted, then the first three were chosen, then line 4 came back: it was not chosen");
}
#[test]
fn b2_chosen_after_the_line_above_went() {
    let mut h = with("a.txt", CATS);
    go(&mut h, 1, 2);
    press(&mut h, CS, Key::L);
    only_in(&mut h, 6, 18);
    focus(&mut h);
    undo(&mut h);
    assert_eq!(text(&h), CATS, "test setup");
    dogs(&mut h, "cat 1\ncat 2\ndog 3\ndog 4\ncat 5\n", "line 2 was deleted, then the two below it were chosen, then line 2 came back: it was not chosen");
}
/// A line at the end of the range that was typed before it was chosen: undone
/// and done again it is in the range as before.
#[test]
fn b2_redo_of_what_was_in_it() {
    let mut h = with("a.txt", "cat 1\ncat 2\n");
    go(&mut h, 2, 0);
    paste(&mut h, "cat 3\n");
    paste(&mut h, "cat 4\n");
    undo(&mut h);
    only_in(&mut h, 0, 18);
    focus(&mut h);
    undo(&mut h);
    press(&mut h, C, Key::Y);
    press(&mut h, C, Key::Y);
    assert_eq!(text(&h), "cat 1\ncat 2\ncat 3\ncat 4\n", "test setup");
    dogs(&mut h, "dog 1\ndog 2\ndog 3\ncat 4\n", "the first three lines were chosen when line 4 was not there");
}
#[test]
fn b2_guard_text_typed_in_it() {
    let mut h = with("a.txt", CATS);
    only_in(&mut h, 0, 18);
    focus(&mut h);
    go(&mut h, 1, 0);
    paste(&mut h, "cat x\n");
    undo(&mut h);
    press(&mut h, C, Key::Y);
    assert_eq!(h.state().doc().search_in, Some((0, 24)));
    undo(&mut h);
    dogs(&mut h, "dog 1\ndog 2\ndog 3\ncat 4\ncat 5\n", "");
}

// ------------------------------------------------------------------ 3: comments at selections that touch

/// CSS without its comments. `None` if one is not closed.
fn uncommented(t: &str) -> Option<String> {
    let (mut out, mut t) = (String::new(), t);
    while let Some(i) = t.find("/*") {
        out += &t[..i];
        t = &t[i + t[i..].find("*/")? + 2..];
    }
    Some(out + t)
}
fn plain(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
const CSS: &str = "a { b: c }\nd { e: f }\ng { h: i }\n";
fn commented_twice(name: &str, t: &str, at: Vec<(usize, usize)>, left: &str) {
    let mut h = with(name, t);
    let n = at.len();
    carets(&mut h, at, n - 1);
    press(&mut h, C, Key::Slash);
    let once = text(&h);
    assert_eq!(uncommented(&once).map(|t| plain(&t)), Some(plain(left)), "after Ctrl+/ the text is {once:?}; outside of comments should be only {left:?}");
    press(&mut h, C, Key::Slash);
    assert_eq!(text(&h), t, "Ctrl+/ again did not give the text back; before it was {once:?}");
    undo(&mut h);
    undo(&mut h);
    assert_eq!(text(&h), t, "undone twice");
}
#[test]
fn b3_a_whole_line_and_a_cursor_below() {
    commented_twice("a.css", CSS, vec![(0, 11), (13, 13)], "g { h: i }");
}
#[test]
fn b3_two_whole_lines() {
    commented_twice("a.css", CSS, vec![(0, 11), (11, 22)], "g { h: i }");
}
#[test]
fn b3_two_words_that_touch() {
    commented_twice("a.css", "abab\n", vec![(0, 2), (2, 4)], "");
}
/// Any selections that touch.
#[test]
fn b3_any_that_touch() {
    let _h = open60(vec![]);
    let mut r = Rnd(12);
    let mut bad: Vec<String> = Vec::new();
    let mut n = 0;
    for _ in 0..3000 {
        let parts: Vec<String> = (0..r.next(4) + 2).map(|_| (0..r.next(3) + 1).map(|_| ["ab", "ä", "c\n", "x y", "\nz"][r.next(5)]).collect()).collect();
        let t = parts.concat();
        let from = r.next(parts.len() - 1);
        let (mut at, mut all, mut left) = (0, Vec::new(), String::new());
        for (i, p) in parts.iter().enumerate() {
            let e = at + p.chars().count();
            if i >= from { all.push(Caret { anchor: at, cursor: e, goal: None }) } else { left += p }
            at = e;
        }
        let mut d = Document::from_text(t.clone(), None, "t".into());
        d.hl.set_syntax(Some("CSS".into()));
        d.set_carets(all, 0);
        n += 1;
        ops::comment_each(&mut d);
        let once = d.rope.to_string();
        if d.extra.is_empty() { ops::toggle_comment(&mut d) } else { ops::comment_each(&mut d) }
        if uncommented(&once).map(|t| plain(&t)) != Some(plain(&left)) || d.rope != t.as_str() {
            bad.push(format!("{parts:?} from {from}: {once:?}, then {:?}", d.rope.to_string()));
        }
    }
    bad.sort_by_key(String::len);
    assert!(bad.is_empty(), "{} of {n} wrong, such as\n{}", bad.len(), bad[..bad.len().min(3)].join("\n"));
}
#[test]
fn b3_guard_selections_apart() {
    commented_twice("a.css", CSS, vec![(0, 10), (11, 21)], "g { h: i }");
    commented_twice("b.css", CSS, vec![(0, 10), (24, 24)], "d { e: f }");
    commented_twice("c.css", "abcab\n", vec![(0, 2), (3, 5)], "c");
}

// ------------------------------------------------------------------ 5, 10: paging in wrapped text

/// The numbers of all words `w1`, `w2` that can be seen.
fn words_seen(h: &H) -> std::collections::BTreeSet<usize> {
    let w = h.ctx.content_rect();
    let mut out = std::collections::BTreeSet::new();
    for s in &h.output().shapes {
        let mut todo = vec![&s.shape];
        while let Some(x) = todo.pop() {
            match x {
                egui::Shape::Vec(v) => todo.extend(v),
                egui::Shape::Text(t) => {
                    let r = t.visual_bounding_rect();
                    let seen = r.intersect(s.clip_rect).intersect(w);
                    if seen.width() > 1.0 && seen.height() > r.height() * 0.6 {
                        out.extend(t.galley.text().split(' ').filter_map(|w| w.trim().strip_prefix('w')?.parse::<usize>().ok()));
                    }
                }
                _ => {}
            }
        }
    }
    out
}
fn numbered(lines: usize, words: usize) -> String {
    (0..lines).map(|l| (0..words).map(|k| format!("w{} ", l * words + k)).collect::<String>() + "\n").collect()
}
fn wrapped(name: &str, t: &str) -> H {
    let mut h = with(name, t);
    h.state_mut().settings.editor.word_wrap = true;
    h.run_steps(5);
    h
}
/// One key: no word between what was seen and what is seen now is left out.
fn none_left_out(h: &mut H, m: Modifiers, k: Key) -> Result<(), String> {
    let was = words_seen(h);
    press(h, m, k);
    h.run_steps(4);
    let now = words_seen(h);
    let (a, b) = if was.first() <= now.first() { (&was, &now) } else { (&now, &was) };
    let (end, next) = (*a.last().unwrap(), *b.first().unwrap());
    if was == now {
        return Err("nothing moved".into());
    }
    if next > end + 1 { Err(format!("words {} to {} were never shown ({} words; the window shows about {})", end + 1, next - 1, next - end - 1, was.len())) } else { Ok(()) }
}
/// The cursor near an edge of the window, then a page over it.
fn page_over(name: &str, t: &str, down: bool) -> Result<(), String> {
    let mut h = wrapped(name, t);
    let n = h.state().doc().rope.len_lines();
    go(&mut h, n / 2, 0);
    h.run_steps(5);
    let seen = words_seen(&h);
    let word = if down { seen.iter().rev().nth(12) } else { seen.iter().nth(12) }.unwrap();
    let i = text(&h).find(&format!("w{word} ")).unwrap();
    h.state_mut().doc_mut().set_cursor(i, false);
    h.run_steps(5);
    none_left_out(&mut h, N, if down { Key::PageDown } else { Key::PageUp })
}
#[test]
fn b5_page_down_from_the_bottom() {
    assert_eq!(page_over("a.txt", &numbered(60, 120), true), Ok(()));
}
#[test]
fn b5_page_up_from_the_top() {
    assert_eq!(page_over("a.txt", &numbered(60, 120), false), Ok(()));
}
#[test]
fn b5_guard_short_lines() {
    for down in [true, false] {
        assert_eq!(page_over(&format!("{down}.txt"), &numbered(300, 3), down), Ok(()));
    }
}
#[test]
fn b10_ctrl_down_over_a_long_paragraph() {
    let mut h = wrapped("a.txt", &numbered(5, 3000));
    let r: Vec<_> = (0..2).map(|_| none_left_out(&mut h, C, Key::ArrowDown)).collect();
    assert_eq!(r, [Ok(()), Ok(())]);
}
#[test]
fn b10_ctrl_up_over_a_long_paragraph() {
    let mut h = wrapped("a.txt", &numbered(5, 3000));
    go(&mut h, 3, 0);
    h.run_steps(3);
    let r: Vec<_> = (0..5).map(|_| none_left_out(&mut h, C, Key::ArrowUp)).collect();
    assert!(r.iter().all(Result::is_ok), "{r:?}");
}
#[test]
fn b10_ctrl_down_in_a_file_of_one_line() {
    let mut h = wrapped("a.txt", numbered(1, 3000).trim_end());
    assert_eq!(none_left_out(&mut h, C, Key::ArrowDown), Ok(()));
}
#[test]
fn b10_guard_short_lines() {
    let mut h = wrapped("a.txt", &numbered(300, 3));
    press(&mut h, C, Key::ArrowDown);
    press(&mut h, C, Key::ArrowDown);
    assert_eq!((h.state().doc().scroll_line, h.state().doc().cursor), (2, 0));
    press(&mut h, C, Key::ArrowUp);
    assert_eq!((h.state().doc().scroll_line, h.state().doc().cursor), (1, 0));
}

// ------------------------------------------------------------------ 6, 7, 8: bold and italic

/// What a reader sees: each letter with whether it is bold and italic.
fn read(t: &str) -> Vec<(char, bool, bool)> {
    use pulldown_cmark::{Event as E, Tag, TagEnd};
    let (mut out, mut bold, mut italic) = (Vec::new(), 0, 0);
    for e in pulldown_cmark::Parser::new(t) {
        match e {
            E::Start(Tag::Strong) => bold += 1,
            E::End(TagEnd::Strong) => bold -= 1,
            E::Start(Tag::Emphasis) => italic += 1,
            E::End(TagEnd::Emphasis) => italic -= 1,
            E::Text(s) | E::Code(s) => out.extend(s.chars().filter(|c| !c.is_whitespace()).map(|c| (c, bold > 0, italic > 0))),
            _ => {}
        }
    }
    out
}
fn seen(t: &str) -> String {
    read(t).iter().map(|c| c.0).collect()
}
#[test]
fn b6_blanks_selected() {
    let mut bad = String::new();
    for (i, (t, a, b)) in [("one\n\n\ntwo\n", 3, 6), ("one two\n", 3, 4)].into_iter().enumerate() {
        for c in [Cmd::MdBold, Cmd::MdItalic, Cmd::MdLink] {
            let mut h = with(&format!("{i}{c:?}.md"), t);
            select(&mut h, a, b);
            run(&mut h, c);
            let left: String = text(&h).chars().filter(|c| !"*[]()".contains(*c)).collect();
            if left != t {
                bad += &format!("\n{c:?} with {a} to {b} of {t:?} selected: {:?}", text(&h));
            }
        }
    }
    assert!(bad.is_empty(), "selected blanks were deleted:{bad}");
}
#[test]
fn b6_guard_nothing_selected() {
    for (c, want) in [(Cmd::MdBold, "one **x** two\n"), (Cmd::MdItalic, "one *x* two\n"), (Cmd::MdLink, "one [x]() two\n")] {
        let mut h = with(&format!("{c:?}.md"), "one  two\n");
        go(&mut h, 0, 4);
        run(&mut h, c);
        type_str(&mut h, "x");
        assert_eq!(text(&h), want);
    }
}
/// Selected from start to end: on, off, on, off.
fn on_and_off(i: usize, t: &str, bold: bool) -> Option<String> {
    let mut h = with(&format!("{i}.md"), t);
    let n = t.trim_end().chars().count();
    select(&mut h, 0, n);
    let mut log = vec![t.to_string()];
    for k in 0..4 {
        run(&mut h, if bold { Cmd::MdBold } else { Cmd::MdItalic });
        log.push(text(&h));
        let r = read(&text(&h));
        let on = k % 2 == 0;
        let right = r.iter().filter(|c| c.0 != '*').all(|c| (if bold { c.1 } else { c.2 }) == on);
        if !right || seen(&text(&h)) != seen(t) {
            return Some(format!("\n{}: press {} should turn it {}: {log:?}", if bold { "bold" } else { "italic" }, k + 1, if on { "on" } else { "off" }));
        }
    }
    None
}
fn all_on_and_off(cases: &[(&str, bool)]) {
    let bad: String = cases.iter().enumerate().filter_map(|(i, c)| on_and_off(i, c.0, c.1)).collect();
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b7_nested_signs_in_several_lines() {
    all_on_and_off(&[("**f1 *g1* h1**\nd1\n", false), ("*i1 **j1** k1*\nd1\n", true)]);
}
#[test]
fn b7_nested_signs_in_one_line() {
    all_on_and_off(&[("**f1 *g1* h1**\n", false), ("*i1 **j1** k1*\n", true)]);
}
#[test]
fn b7_guard_without_nested_signs() {
    all_on_and_off(&[("**f1**\nd1\n", false), ("*i1*\nd1\n", true), ("a1\n\nb1\n", true), ("*a1* and *b1*\n", false), ("**a1** and **b1**\n", true)]);
}
#[test]
fn b8_a_link_or_code_before_a_sign() {
    let mut bad = String::new();
    for (i, (t, part, bold)) in [
        ("*b1*, [l1](u), c1\n", "*b1*, [l1](u)", false),
        ("**a1**, `e1`, d1\n", "**a1**, `e1`", true),
        ("**Note** see [l1](u).\n", "**Note** see [l1](u)", true),
        ("*b1* (see c1). d1\n", "*b1* (see c1)", false),
    ]
    .into_iter()
    .enumerate()
    {
        let mut h = with(&format!("{i}.md"), t);
        select(&mut h, 0, part.chars().count());
        run(&mut h, if bold { Cmd::MdBold } else { Cmd::MdItalic });
        if seen(&text(&h)) != seen(t) {
            bad += &format!("\n{t:?}, {part:?} selected, {}: {:?} is read as {:?}", if bold { "bold" } else { "italic" }, text(&h), seen(&text(&h)));
        }
    }
    assert!(bad.is_empty(), "stars are shown:{bad}");
}
#[test]
fn b8_guard_stars_that_are_text() {
    // At both ends of a word in the middle, and stars that are no signs.
    all_on_and_off(&[("one two\n", true), ("one [l1](u)\n", false)]);
    for (i, (t, bold)) in [("2 * 3 = 6\n", false), ("*a1* costs 2 * 3\n", false), ("`a ** b` c1\n", true), ("**a1** \\*\\* b1\n", true)].into_iter().enumerate() {
        let mut h = with(&format!("{i}.md"), t);
        select(&mut h, 0, t.trim_end().chars().count());
        run(&mut h, if bold { Cmd::MdBold } else { Cmd::MdItalic });
        assert_eq!(seen(&text(&h)), seen(t), "{t:?} became {:?}", text(&h));
    }
}

// ------------------------------------------------------------------ 9: duplicate

#[test]
fn b9_a_line_with_two_cursors_and_a_selection_below() {
    let mut h = with("a.txt", "one\ntwo\nsix\n");
    carets(&mut h, vec![(0, 0), (2, 2), (4, 7)], 0);
    run(&mut h, Cmd::Duplicate);
    assert_eq!(text(&h), "one\none\ntwotwo\nsix\n", "line 1 has two cursors, “two” is selected");
}
#[test]
fn b9_guard_duplicate() {
    let mut h = with("a.txt", "one\ntwo\nsix\n");
    cursors(&mut h, &[(0, 0), (0, 2), (2, 1)]);
    run(&mut h, Cmd::Duplicate);
    assert_eq!(text(&h), "one\none\ntwo\nsix\nsix\n");
    let mut h = with("b.txt", "one two\nsix\n");
    carets(&mut h, vec![(0, 3), (4, 7), (9, 9)], 0);
    run(&mut h, Cmd::Duplicate);
    assert_eq!(text(&h), "oneone twotwo\nsix\nsix\n");
}

// ------------------------------------------------------------------ 11: many changes in one go

/// Changes that touch, more than are made one by one: bookmarks at lines that
/// are not changed end up no worse than if each had been made by itself, and
/// a range holds exactly what was in it.
#[test]
fn b11_guard_many_changes_at_once() {
    let mut r = Rnd(41);
    let (mut marks, mut both, mut bad) = (0, 0, Vec::new());
    for round in 0..4000 {
        let lines: Vec<String> = (0..60).map(|i| if r.next(3) == 0 { String::new() } else { format!("L{i} x") }).collect();
        let t = lines.join("\n");
        let doc = || Document::from_text(t.clone(), None, "t".into());
        let (mut d, mut one) = (doc(), doc());
        let n = d.len_chars();
        let (mut edits, mut at): (Vec<(usize, usize, String)>, usize) = (Vec::new(), r.next(8));
        while edits.len() < 45 {
            let a = at + [0, 0, 1, 2, 7][r.next(5)];
            let b = a + [0, 1, 1, 2, 6][r.next(5)];
            if b > n {
                break;
            }
            let s = ["", "", "\n", "q", "q\n", "\nq", "\n\n"][r.next(7)];
            let twice = edits.last().is_some_and(|l| l.1 == a && (l.0 == l.1 || a == b));
            if twice || a == b && s.is_empty() {
                at = a + 1;
                continue;
            }
            edits.push((a, b, s.into()));
            at = b;
        }
        if edits.len() < 32 {
            continue;
        }
        let (first, last) = (edits[0].0, edits.last().unwrap().1);
        let grown = edits.iter().map(|e| e.2.chars().count() as isize - (e.1 - e.0) as isize).sum::<isize>();
        for d in [&mut d, &mut one] {
            d.bookmarks = (0..lines.len()).collect();
            d.search_in = Some((first, last));
        }
        // Where each went, asked for one bookmark at a time.
        for l in (0..lines.len()).filter(|l| !lines[*l].is_empty()) {
            let now: Vec<String> = [&mut d, &mut one]
                .into_iter()
                .enumerate()
                .map(|(i, d)| {
                    d.bookmarks = vec![l];
                    let e = edits.clone();
                    d.transaction(|d| if i == 0 { d.replace_ranges(e) } else { e.iter().rev().for_each(|e| d.replace_range(e.0, e.1, &e.2)) });
                    let got = d.rope.line(d.bookmarks[0]).to_string().trim_end().to_string();
                    if i == 0 && d.search_in != Some((first, last.saturating_add_signed(grown))) {
                        bad.push(format!("round {round}: the range {first}, {last} grew by {grown}: {:?}", d.search_in));
                    }
                    d.undo();
                    d.search_in = Some((first, last));
                    got
                })
                .collect();
            marks += 1;
            both += (now[0] != lines[l] && now[1] != lines[l] && t.contains(&lines[l])) as usize;
            if now[0] != lines[l] && now[1] == lines[l] {
                bad.push(format!("round {round}: the bookmark at {:?} is now at {:?}\n{t:?}\n{edits:?}", lines[l], now[0]));
            }
        }
        if round > 400 { break; }
    }
    println!("{marks} bookmarks, {both} away from their line both ways");
    assert!(bad.is_empty(), "{} wrong of {marks}, such as {}", bad.len(), bad.iter().min_by_key(|b| b.len()).unwrap());
}
/// Replace All where a deletion and another change touch, in the window.
#[test]
fn b11_guard_replace_all_with_changes_that_touch() {
    let t: String = (0..60).map(|i| format!("L{i}\nx\ny\nz\n")).collect();
    let mut h = with("a.txt", &t);
    for l in [0, 40, 120, 200] {
        bookmark(&mut h, l);
    }
    press(&mut h, C, Key::H);
    h.state_mut().search.query.regex = true;
    // `x` and its line break go, `y` becomes two lines, right behind it.
    replace_all(&mut h, "x\\n|y(\\n)", "$1$1");
    assert!(text(&h).starts_with("L0\n\n\nz\nL1\n"), "test setup: {:?}", &text(&h)[..30]);
    let got: Vec<String> = marks(&h).iter().map(|l| line_of(&h, *l)).collect();
    assert_eq!(got, ["L0", "L10", "L30", "L50"]);
}
fn line_of(h: &H, l: usize) -> String {
    h.state().doc().rope.line(l).to_string().trim_end().to_string()
}

// ------------------------------------------------------------------ bx: found while proving

/// A block of columns whose last line is shorter than where it begins.
fn short_block(name: &str) -> H {
    let mut h = with(name, "abcdef\nghijkl\nx\n");
    let (a, b) = (spot(&mut h, 2), spot(&mut h, 11));
    let down = vec2(0.0, spot(&mut h, 7).y - a.y);
    go(&mut h, 0, 0);
    drag(&mut h, a, b + down, Modifiers::ALT);
    assert_eq!(ranges(&h)[..2], [(2, 4), (9, 11)], "test setup");
    h
}
#[test]
fn bx1_copy_and_paste_a_block_with_a_short_last_line() {
    let mut h = short_block("a.txt");
    let clip = copy(&mut h);
    paste(&mut h, &clip);
    assert_eq!(text(&h), "abcdef\nghijkl\nx\n", "“cd” and “ij” were copied and pasted over themselves (the clipboard: {clip:?})");
}
#[test]
fn bx1_cut_and_paste_a_block_with_a_short_last_line() {
    let mut h = short_block("a.txt");
    let clip = cut(&mut h);
    paste(&mut h, &clip);
    assert_eq!(text(&h), "abcdef\nghijkl\nx\n", "“cd” and “ij” were cut and pasted back (the clipboard: {clip:?})");
}
#[test]
fn bx1_typing_over_a_block_with_a_short_last_line() {
    let mut h = short_block("a.txt");
    type_str(&mut h, "-");
    assert_eq!(text(&h), "ab-ef\ngh-kl\nx\n", "lines that end before the block are left out, but the last one");
}

fn record(h: &mut H, f: impl FnOnce(&mut H)) {
    press(h, CS, Key::R);
    assert!(h.state().recording.is_some(), "test setup");
    f(h);
    press(h, CS, Key::R);
    assert!(h.state().recording.is_none() && !h.state().last_macro.is_empty(), "test setup");
}
/// A macro down to the end of a long file, and all of it undone.
#[test]
fn bx2_a_macro_to_the_end_can_be_undone() {
    let t: String = (0..900).map(|i| format!("line {i}\n")).collect();
    let mut h = with("a.txt", &t);
    record(&mut h, |h| {
        type_str(h, "* ");
        press(h, N, Key::End);
        type_str(h, ";");
        press(h, N, Key::Home);
        press(h, N, Key::Delete);
        press(h, N, Key::ArrowDown);
        press(h, N, Key::Home);
    });
    run(&mut h, Cmd::PlayToEnd);
    assert!(text(&h).ends_with(" line 899;\n"), "test setup: {:?}", &text(&h)[text(&h).len() - 60..]);
    let mut n = 0;
    while h.state_mut().doc_mut().undo() {
        n += 1;
    }
    let left = text(&h).lines().zip(t.lines()).filter(|(a, b)| a != b).count();
    assert!(text(&h) == t, "undone {n} times until there was nothing more to undo: {left} of 900 lines are still changed");
}
/// What was recorded does the same when it is played.
#[test]
fn bx3_guard_macros_do_what_was_typed() {
    let t = "one (two) three\n  fn a() {\n\tb[1] = 'x';\n}\n\nlast line\nmore words here\n";
    let mut r = Rnd(77);
    let mut bad = Vec::new();
    let mut h = with("a.js", t);
    for round in 0..60 {
        let mut log = Vec::new();
        record(&mut h, |h| {
            type_str(h, "k");
            log.push("k".to_string());
            for _ in 0..r.next(14) + 2 {
                let keys = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End, Key::Enter, Key::Tab, Key::Backspace, Key::Delete];
                match r.next(8) {
                    0 | 1 => { let s = ["a", " ", "(", ")", "\"", "{", "}", "'", "b", "ä"][r.next(10)]; log.push(s.into()); type_str(h, s) }
                    2 => { let c = [Cmd::Duplicate, Cmd::DeleteLine, Cmd::MoveDown, Cmd::ToggleComment, Cmd::AddNext, Cmd::Undo, Cmd::Upper, Cmd::JoinLines][r.next(8)]; log.push(format!("{c:?}")); run(h, c) }
                    3 => { log.push("cut".into()); event(h, egui::Event::Cut) }
                    4 => { if let Some(t) = h.state().editor.clip.clone().map(|c| c.text) { log.push("paste".into()); paste(h, &t) } }
                    5 => { let k = [Key::ArrowDown, Key::ArrowUp][r.next(2)]; log.push(format!("caret {k:?}")); press(h, CA, k) }
                    _ => { let (m, k) = ([N, N, S, C, CS][r.next(5)], keys[r.next(10)]); if (m.command && matches!(k, Key::Tab | Key::Enter | Key::ArrowUp | Key::ArrowDown)) || m == S && k == Key::Delete { continue; } log.push(format!("{m:?} {k:?}")); press(h, m, k) }
                }
            }
        });
        let typed = (text(&h), ranges(&h));
        let reset = |h: &mut H| { let d = h.state_mut().doc_mut(); let n = d.len_chars(); d.select(0, n); d.insert_block(t); d.closers.clear(); d.overwrite = false; d.set_cursor(0, false); h.run_steps(2); };
        reset(&mut h);
        run(&mut h, Cmd::PlayMacro);
        let played = (text(&h), ranges(&h));
        // Undo in it takes back more or less of what was typed quickly.
        if typed != played && !log.iter().any(|l| l == "Undo") {
            bad.push(format!("round {round}: {log:?}\ntyped  {typed:?}\nplayed {played:?}\nsteps {:?}", h.state().last_macro));
        }
        reset(&mut h);
    }
    assert!(bad.is_empty(), "{} of 60, such as {}", bad.len(), bad.iter().min_by_key(|b| b.len()).unwrap());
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
#[test]
fn bx4_guard_mouse() {
    let t = "alpha beta gamma\ndelta (eps) zeta\n\nlast words\n";
    let mut h = with("a.txt", t);
    let find = |w: &str| t.find(w).unwrap();
    let p = |h: &mut H, i: usize| spot(h, i);
    // Dragged there and back.
    for (a, b) in [(3, 25), (25, 3), (12, 34)] {
        let (x, y) = (p(&mut h, a), p(&mut h, b));
        drag(&mut h, x, y, N);
        assert_eq!((h.state().doc().anchor, h.state().doc().cursor), (a, b), "dragged");
    }
    // Shift and a click.
    let (x, y) = (p(&mut h, find("beta")), p(&mut h, find("zeta")));
    drag(&mut h, x, x, N);
    drag(&mut h, y, y, S);
    assert_eq!(ranges(&h), [(6, find("zeta"))]);
    // Two clicks, dragged on by words, both ways.
    let two = |h: &mut H, x: egui::Pos2, y: egui::Pos2, n: usize| {
        h.run_steps(40);
        for i in 0..n {
            mouse(h, x, Some(true), N);
            if i + 1 < n { mouse(h, x, Some(false), N) }
        }
        for k in 1..=6 { mouse(h, x + (y - x) * (k as f32 / 6.0), None, N) }
        mouse(h, y, Some(false), N);
        h.run_steps(2);
    };
    let (x, y) = (p(&mut h, find("eta") + 1), p(&mut h, find("eps") + 1));
    two(&mut h, x, y, 2);
    assert_eq!(h.state().doc().selected_text(), "beta gamma\ndelta (eps");
    two(&mut h, y, x, 2);
    assert_eq!(h.state().doc().selected_text(), "beta gamma\ndelta (eps");
    // Three: whole lines, both ways.
    let (x, y) = (p(&mut h, find("eps")), p(&mut h, 2));
    two(&mut h, x, y, 3);
    assert_eq!(h.state().doc().selected_text(), "alpha beta gamma\ndelta (eps) zeta\n");
    two(&mut h, x, x, 3);
    assert_eq!(h.state().doc().selected_text(), "delta (eps) zeta\n");
    // Alt: another cursor, and away again.
    drag(&mut h, y, y, N);
    drag(&mut h, x, x, Modifiers::ALT);
    assert_eq!(ranges(&h).len(), 2);
    drag(&mut h, x, x, Modifiers::ALT);
    assert_eq!(ranges(&h), [(2, 2)]);
}
/// Blocks of columns against a simple model.
#[test]
fn bx5_guard_blocks_of_columns() {
    let mut r = Rnd(5);
    let mut bad = String::new();
    for round in 0..20 {
        let lines: Vec<String> = (0..6).map(|i| (0..r.next(9) + 3).map(|k| (b'a' + ((i * 7 + k) % 26) as u8) as char).collect()).collect();
        let t = lines.join("\n") + "\n";
        let mut h = with(&format!("b{round}.txt"), &t);
        let o = spot(&mut h, 0);
        let (w, l) = (spot(&mut h, 1).x - o.x, spot(&mut h, lines[0].len() + 1).y - o.y);
        // Both corners within their lines.
        let (l0, l1) = (r.next(6), r.next(6));
        let (c0, c1) = (r.next(lines[l0].len() + 1), r.next(lines[l1].len() + 1));
        // Where the last line is shorter than the block: bx1.
        if c0 == c1 || lines[l1].len() <= c0.min(c1) { continue; }
        go(&mut h, 5, 0);
        drag(&mut h, o + vec2(c0 as f32 * w, l0 as f32 * l), o + vec2(c1 as f32 * w, l1 as f32 * l), Modifiers::ALT);
        let (a, b) = (c0.min(c1), c0.max(c1));
        let model = |with: &str| lines.iter().enumerate().map(|(i, s)| if i < l0.min(l1) || i > l0.max(l1) || s.len() <= a { s.clone() + "\n" } else { format!("{}{with}{}\n", &s[..a.min(s.len())], &s[b.min(s.len())..]) }).collect::<String>();
        type_str(&mut h, "#");
        if text(&h) != model("#") {
            bad += &format!("\n{t:?} ({l0},{c0}) to ({l1},{c1}): {:?}, not {:?}", text(&h), model("#"));
        }
        undo(&mut h);
        if text(&h) != t { bad += &format!("\nundo {t:?}: {:?}", text(&h)); }
    }
    assert!(bad.is_empty(), "{bad}");
}
/// Any keys in Hebrew and Arabic text: nothing breaks, and undo gives it back.
#[test]
fn bx6_guard_right_to_left() {
    let t = "שלום עולם abc 123\nمرحبا بالعالم (x)\nשָׁלוֹם\u{200f} a\u{200f}b\n";
    let mut r = Rnd(6);
    let mut h = with("a.txt", t);
    for wrap in [false, true] {
        h.state_mut().settings.editor.word_wrap = wrap;
        // A click goes where the cursor is drawn.
        for i in 0..t.chars().count() {
            if crate::document::is_accent(t.chars().nth(i).unwrap()) || "\u{200f}".contains(t.chars().nth(i).unwrap()) || i > 0 && t.chars().nth(i - 1) == Some('\u{200f}') { continue; }
            let p = spot(&mut h, i);
            assert_eq!(h.state().editor.place_at(h.state().doc(), p, 4), Some(i), "a click at the cursor before char {i}");
        }
        for _ in 0..600 {
            let k = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End, Key::Backspace, Key::Delete, Key::Enter][r.next(9)];
            match r.next(4) {
                0 => type_str(&mut h, ["ש", "م", "a", "\u{5b8}", "(", " "][r.next(6)]),
                _ => press(&mut h, [N, S, C, CS][r.next(4)], k),
            }
            let d = h.state().doc();
            assert!(d.cursor <= d.len_chars() && d.anchor <= d.len_chars());
        }
        while h.state_mut().doc_mut().undo() {}
        assert_eq!(text(&h), t);
    }
}
/// A star that is text, between two italic words.
#[test]
fn bx7_a_star_of_the_text_is_lost() {
    let mut bad = String::new();
    for (i, (t, bold)) in [("*a1* costs 2 * 3 or *b1*\n", false), ("**a1** is 2 ** 3 or **b1**\n", true)].into_iter().enumerate() {
        let mut h = with(&format!("{i}.md"), t);
        select(&mut h, 0, t.trim_end().chars().count());
        run(&mut h, if bold { Cmd::MdBold } else { Cmd::MdItalic });
        if seen(&text(&h)) != seen(t) {
            bad += &format!("\n{t:?} became {:?}, read as {:?}", text(&h), seen(&text(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad}");
}
/// The bookmarks of a deleted line come back with it, also if another was set since.
#[test]
fn bx8_bookmarks_come_back_one_by_one() {
    let mut h = with("a.txt", "one\ntwo\nsix\nten\nend\n");
    bookmark(&mut h, 1);
    bookmark(&mut h, 2);
    go(&mut h, 1, 0);
    select(&mut h, 4, 12);
    press(&mut h, N, Key::Delete);
    assert_eq!(text(&h), "one\nten\nend\n", "test setup");
    bookmark(&mut h, 2);
    undo(&mut h);
    assert_eq!(text(&h), "one\ntwo\nsix\nten\nend\n", "test setup");
    assert_eq!(marks(&h), [1, 2, 4], "lines 2 and 3 with bookmarks were deleted, one set at “end”, the lines brought back");
}

/// An empty line after each line: bookmarks and folds stay at their text.
#[test]
fn bx10_bookmarks_when_empty_lines_are_put_in() {
    let mut bad = String::new();
    for (i, (find, with_)) in [("\\n", "\\n\\n"), (";\\n", ";\\n// x\\n")].into_iter().enumerate() {
        let mut h = with(&format!("{i}.txt"), "one;\ntwo;\nsix;\nten;\n");
        bookmark(&mut h, 0);
        bookmark(&mut h, 2);
        press(&mut h, C, Key::H);
        h.state_mut().search.query.regex = true;
        replace_all(&mut h, find, with_);
        assert_eq!(h.state().doc().rope.len_lines(), 9, "test setup: {:?}", text(&h));
        let got: Vec<String> = marks(&h).iter().map(|l| line_of(&h, *l)).collect();
        if got != ["one;", "six;"] {
            bad += &format!("\n{find:?} with {with_:?}: the bookmarks at “one;” and “six;” are now at {got:?}");
        }
    }
    assert!(bad.is_empty(), "{bad}");
}

/// The slowest of some keys, in milliseconds.
fn slowest(h: &mut H, what: &str, keys: &[&str]) {
    let mut all: Vec<f64> = Vec::new();
    for k in keys {
        let t = Instant::now();
        h.event(egui::Event::Text((*k).into()));
        h.run_steps(1);
        all.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    all.sort_by(f64::total_cmp);
    println!("{what}: middle {:.1} ms, slowest {:.1} ms", all[all.len() / 2], all[all.len() - 1]);
}
#[test]
#[ignore]
fn bx9_measure_typing() {
    const K: [&str; 12] = ["a", "b", " ", "(", "c", ")", "d", "e", "f", "\"", "g", "h"];
    let code = |n: usize| (0..n).map(|i| format!("    let value_{i} = compute({i}, \"text\"); // words\n")).collect::<String>();
    for (n, name) in [(1000, "small.rs"), (100_000, "5mb.rs"), (180_000, "9mb.rs"), (230_000, "11mb.rs")] {
        let mut h = with(name, &code(n));
        slowest(&mut h, &format!("{name} at the top"), &K);
        go(&mut h, n / 2, 4);
        h.run_steps(20);
        slowest(&mut h, &format!("{name} in the middle"), &K);
        if n == 100_000 {
            press(&mut h, C, Key::F);
            h.state_mut().search.query.text = "value".into();
            h.run_steps(3);
            focus(&mut h);
            slowest(&mut h, &format!("{name} with the find bar"), &K);
            press(&mut h, N, Key::Escape);
            let all = (0..1000).map(|i| (i * 10, 4)).collect::<Vec<_>>();
            cursors(&mut h, &all);
            slowest(&mut h, &format!("{name} at 1000 cursors"), &K);
        }
    }
    let mut h = with("long.txt", &"some words ".repeat(200_000));
    slowest(&mut h, "one line of 2.2 MB, start", &K);
    press(&mut h, C, Key::End);
    slowest(&mut h, "one line of 2.2 MB, end", &K);
    h.state_mut().settings.editor.word_wrap = true;
    h.run_steps(3);
    slowest(&mut h, "one line of 2.2 MB, wrapped, end", &K);
    let mut h = with("big.md", &"# Title\n\nsome *words* here\n\n```\ncode\n```\n\n".repeat(60_000));
    press(&mut h, C, Key::End);
    slowest(&mut h, "Markdown of 2.6 MB, end", &K);
}

/// Undo after a macro that deletes marked lines and undoes something itself.
#[test]
fn bx2_marks_and_undo_in_a_macro() {
    use crate::document::Document;
    let mut d = Document::new_untitled(1);
    d.insert_block("a\nb\nc\nd\ne\n");
    d.bookmarks = vec![1, 3];
    d.begin_play();
    let was = d.rope.to_string();
    d.replace_range(0, 2, "");
    d.replace_range(0, 2, "");
    d.undo();
    d.replace_range(2, 6, "");
    d.end_play();
    d.undo();
    assert_eq!((d.rope.to_string(), d.bookmarks.clone()), (was, vec![1, 3]));
    d.redo();
    assert_eq!(d.rope.to_string(), "b\ne\n");
}
