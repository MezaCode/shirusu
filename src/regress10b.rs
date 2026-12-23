//! Proofs for round 10, part b, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; 22 and up are for its "too small to
//! count" and for what was met on the way.
//! Run each in its own process: they share one session folder per process.
use super::feat_files::{click, open60};
use super::regress2::{C, H, N, file, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::Caret;

const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

// ------------------------------------------------------------------ helpers

/// The window with one file, the keyboard in its text.
fn with(name: &str, t: &str) -> H {
    let mut h = open60(vec![file(&format!("r10b-{name}"), name, t)]);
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
/// Cursors at these places (line, column), the last one the main one.
fn cursors(h: &mut H, at: &[(usize, usize)]) {
    let d = h.state_mut().doc_mut();
    let all: Vec<Caret> = at.iter().map(|&(l, c)| editor::pos_of(d, l, c)).map(|p| Caret { anchor: p, cursor: p, goal: None }).collect();
    d.set_carets(all, at.len() - 1);
    h.run_steps(2);
    assert_eq!(h.state().doc().extra.len() + 1, at.len(), "test setup");
}
fn line(h: &H) -> usize {
    h.state().doc().line_of(h.state().doc().cursor)
}
fn line_text(h: &H, l: usize) -> String {
    h.state().doc().rope.get_line(l).map(|l| l.to_string().trim_end_matches('\n').to_string()).unwrap_or_default()
}
/// The text of each line with a bookmark.
fn marked(h: &H) -> Vec<String> {
    h.state().doc().bookmarks.iter().map(|&l| line_text(h, l)).collect()
}
fn bookmark(h: &mut H, l: usize) {
    go(h, l, 0);
    press(h, C, Key::F2);
    assert!(h.state().doc().bookmarks.contains(&l), "test setup");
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
/// The point of a line and column in the text, not scrolled.
fn spot(h: &H, line: usize, col: f32) -> egui::Pos2 {
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    let cw = h.ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(14.0), 'M'));
    pos2(r.left() + 3.0 * cw + 28.0 + 4.0 + cw * col, r.top() + 21.0 * line as f32 + 10.0)
}
fn drag(h: &mut H, from: egui::Pos2, to: egui::Pos2, m: Modifiers) {
    h.run_steps(40);
    h.event(egui::Event::ModifiersChanged(m));
    event(h, egui::Event::PointerMoved(from));
    event(h, egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: m });
    for i in 1..=4 {
        event(h, egui::Event::PointerMoved(from + (to - from) * (i as f32 / 4.0)));
    }
    event(h, egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: m });
    event(h, egui::Event::ModifiersChanged(N));
}
fn right_click(h: &mut H, p: egui::Pos2) {
    event(h, egui::Event::PointerMoved(p));
    for pressed in [true, false] {
        event(h, egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed, modifiers: N });
    }
    h.run_steps(5);
}
fn ranges(h: &H) -> Vec<(usize, usize)> {
    h.state().doc().carets().0.iter().map(Caret::range).collect()
}
fn picked(h: &H) -> Vec<String> {
    ranges(h).into_iter().map(|(a, b)| h.state().doc().rope.slice(a..b).to_string()).collect()
}
/// The text with a sign at the cursor.
fn shown(h: &H) -> String {
    let d = h.state().doc();
    let mut s: Vec<char> = d.rope.chars().collect();
    s.insert(d.cursor, '|');
    s.into_iter().collect()
}
const CODE: &str = "fn a() {\n    one();\n    if x {\n        two();\n    }\n}\n\nfn b() {\n    three();\n}\nend\n";

// ------------------------------------------------------------------ 1, 2: only in the selection

const FIVE: &str = "x = colour\ny = colour\nz = colour\ncol = 1\ncol = 2\n";

/// The first three lines selected, the bar open, only in them.
fn in_three(name: &str, t: &str) -> H {
    let mut h = with(name, t);
    let b = h.state().doc().line_start(3);
    select(&mut h, 0, b);
    press(&mut h, C, Key::H);
    click(&mut h, "Only in the selection");
    assert_eq!(h.state().doc().search_in, Some((0, b)), "test setup");
    h
}

#[test]
fn b1_a_shorter_replacement_leaves_the_rest_alone() {
    let mut h = in_three("a.txt", FIVE);
    replace_all(&mut h, "colour", "col");
    assert_eq!(text(&h), "x = col\ny = col\nz = col\ncol = 1\ncol = 2\n", "test setup");
    replace_all(&mut h, "col", "C");
    assert_eq!(text(&h), "x = C\ny = C\nz = C\ncol = 1\ncol = 2\n", "the second Replace All also changed lines outside the selection");
}

#[test]
fn b1_a_longer_replacement_keeps_the_end() {
    let mut h = in_three("b.txt", "a a\na a\na a\na a\n");
    replace_all(&mut h, "a", "long");
    assert_eq!(text(&h), "long long\nlong long\nlong long\na a\n", "test setup");
    replace_all(&mut h, "long", "x");
    assert_eq!(text(&h), "x x\nx x\nx x\na a\n", "the second Replace All left out the end of the selection");
}

#[test]
fn b1_another_command_on_the_whole_text() {
    let mut h = in_three("c.txt", "\ta\n\ta\n\ta\n\ta\n");
    run(&mut h, Cmd::TabsToSpaces);
    assert_eq!(text(&h), "    a\n    a\n    a\n    a\n", "test setup");
    replace_all(&mut h, "a", "b");
    assert_eq!(text(&h), "    b\n    b\n    b\n    a\n", "after Tabs to Spaces the range is not the three lines any more");
}

#[test]
fn b1_after_an_undo() {
    let mut h = in_three("d.txt", FIVE);
    replace_all(&mut h, "colour", "");
    h.state_mut().doc_mut().undo();
    h.run_steps(2);
    assert_eq!(text(&h), FIVE, "test setup");
    replace_all(&mut h, "col", "X");
    assert_eq!(text(&h), "x = Xour\ny = Xour\nz = Xour\ncol = 1\ncol = 2\n", "after the undo the range is not the three lines any more");
}

#[test]
fn b1_guard_typing_inside() {
    let mut h = in_three("e.txt", FIVE);
    h.state_mut().doc_mut().replace_range(4, 4, "colour ");
    h.run_steps(2);
    replace_all(&mut h, "col", "C");
    assert_eq!(text(&h), "x = Cour Cour\ny = Cour\nz = Cour\ncol = 1\ncol = 2\n");
}

const FOOS: &str = "foo 1\nfoo 2\nfoo 3\nfoo 4\n";

#[test]
fn b2_the_button_after_typing() {
    let mut h = with("a.txt", FOOS);
    select(&mut h, 0, 17);
    press(&mut h, C, Key::H);
    type_str(&mut h, "foo");
    assert_eq!(h.state().search.query.text, "foo", "test setup");
    click(&mut h, "Only in the selection");
    h.state_mut().search.replace = "bar".into();
    h.run_steps(1);
    click(&mut h, "Replace All");
    assert_eq!(text(&h), "bar 1\nbar 2\nbar 3\nfoo 4\n", "three lines were selected when the bar was opened");
}

#[test]
fn b2_guard_a_new_selection_counts() {
    let mut h = with("b.txt", FOOS);
    select(&mut h, 0, 17);
    press(&mut h, C, Key::H);
    type_str(&mut h, "foo");
    // Selected with the mouse, while the bar is open.
    let (p, q) = (spot(&h, 2, 0.0), spot(&h, 3, 5.0));
    drag(&mut h, p, q, N);
    assert_eq!(picked(&h), ["foo 3\nfoo 4"], "test setup");
    click(&mut h, "Only in the selection");
    replace_all(&mut h, "foo", "bar");
    assert_eq!(text(&h), "foo 1\nfoo 2\nbar 3\nbar 4\n");
}

#[test]
fn b2_guard_nothing_selected() {
    let mut h = with("c.txt", FOOS);
    // An old selection is not remembered for a bar opened without one.
    select(&mut h, 0, 17);
    press(&mut h, C, Key::H);
    press(&mut h, N, Key::Escape);
    go(&mut h, 3, 5);
    press(&mut h, C, Key::H);
    click(&mut h, "Only in the selection");
    assert_eq!(h.state().doc().search_in, None);
}

// ------------------------------------------------------------------ 3, 13: macros

fn record(h: &mut H, f: impl Fn(&mut H)) {
    press(h, CS, Key::R);
    f(h);
    press(h, CS, Key::R);
    assert!(h.state().recording.is_none(), "test setup");
}

#[test]
fn b3_cut_is_played() {
    let mut h = with("a.txt", "one\ntwo\nthree\nfour\nfive\n");
    record(&mut h, |h| {
        event(h, egui::Event::Cut);
        press(h, N, Key::ArrowDown);
    });
    assert_eq!(shown(&h), "two\n|three\nfour\nfive\n", "test setup");
    press(&mut h, CA, Key::R);
    assert_eq!(text(&h), "two\nfour\nfive\n", "the macro was recorded with Ctrl+X but does not cut; its steps: {:?}", h.state().last_macro);
}

#[test]
fn b3_what_the_macro_cut_is_pasted() {
    let mut h = with("b.txt", "1\n2\n3\n4\n5\n6\n");
    record(&mut h, |h| {
        event(h, egui::Event::Cut);
        press(h, N, Key::ArrowDown);
        event(h, egui::Event::Paste("1\n".into()));
    });
    assert_eq!(shown(&h), "2\n1\n|3\n4\n5\n6\n", "test setup");
    press(&mut h, CA, Key::R);
    assert_eq!(text(&h), "2\n1\n4\n3\n5\n6\n", "the line cut by the macro should be pasted below the next one");
}

#[test]
fn b3_what_the_macro_copied_is_pasted() {
    let mut h = with("c.txt", "aa\nbb\ncc\n");
    record(&mut h, |h| {
        press(h, Modifiers::SHIFT, Key::End);
        event(h, egui::Event::Copy);
        press(h, N, Key::End);
        event(h, egui::Event::Paste("aa".into()));
        press(h, N, Key::ArrowDown);
        press(h, N, Key::Home);
    });
    assert_eq!(shown(&h), "aaaa\n|bb\ncc\n", "test setup");
    press(&mut h, CA, Key::R);
    assert_eq!(text(&h), "aaaa\nbbbb\ncc\n", "copy and paste in a macro pastes the text of the recording");
}

#[test]
fn b3_guard_text_from_elsewhere() {
    let mut h = with("d.txt", "a\nb\nc\n");
    record(&mut h, |h| {
        event(h, egui::Event::Paste("> ".into()));
        press(h, N, Key::ArrowDown);
        press(h, N, Key::Home);
    });
    press(&mut h, CA, Key::R);
    assert_eq!(text(&h), "> a\n> b\nc\n");
}

fn star(h: &mut H) {
    type_str(h, "* ");
    press(h, N, Key::ArrowDown);
    press(h, N, Key::Home);
}

#[test]
fn b13_to_the_end_stops_with_the_last_line() {
    let mut h = with("a.txt", "one\ntwo\nthree\n");
    record(&mut h, star);
    run(&mut h, Cmd::PlayToEnd);
    assert_eq!(text(&h), "* one\n* two\n* three\n", "played once more after the last line break");
}

#[test]
fn b13_guard_other_ends() {
    // Without a line break at the end, and past an empty line in the middle.
    let mut h = with("b.txt", "one\n\ntwo\nthree");
    record(&mut h, star);
    run(&mut h, Cmd::PlayToEnd);
    assert_eq!(text(&h), "* one\n* \n* two\n* three");
    // Where the cursor is in the empty last line already, it is played there.
    let d = h.state_mut().doc_mut();
    d.set_cursor(d.len_chars(), false);
    d.insert_block("\n");
    h.run_steps(2);
    run(&mut h, Cmd::PlayMacro);
    assert_eq!(text(&h), "* one\n* \n* two\n* three\n* ");
}

// ------------------------------------------------------------------ 4: closing brackets at many cursors

fn at_every_end(name: &str, n: usize) -> H {
    let mut h = with(name, &vec!["x"; n].join("\n"));
    let at: Vec<(usize, usize)> = (0..n).map(|l| (l, 1)).collect();
    cursors(&mut h, &at);
    h
}
fn odd_lines(h: &H, want: &str) -> (usize, String) {
    let t = text(h);
    let odd: Vec<&str> = t.lines().filter(|l| *l != want).collect();
    (odd.len(), odd.first().map(|s| s.to_string()).unwrap_or_default())
}

#[test]
fn b4_brackets_at_150_cursors() {
    let mut h = at_every_end("a.js", 150);
    for c in ["(", ")", ";"] {
        type_str(&mut h, c);
    }
    let (n, first) = odd_lines(&h, "x();");
    assert_eq!(n, 0, "{n} of 150 lines are not `x();` but such as `{first}`");
}

#[test]
fn b4_brackets_in_brackets_at_150_cursors() {
    let mut h = at_every_end("b.js", 150);
    for c in ["(", "[", "{", "}", "]", ")", ";"] {
        type_str(&mut h, c);
    }
    let (n, first) = odd_lines(&h, "x([{}]);");
    assert_eq!(n, 0, "{n} of 150 lines are not `x([{{}}]);` but such as `{first}`");
}

/// Three brackets in each other are more than 100 with 34 cursors.
#[test]
fn b4_brackets_in_brackets_at_40_cursors() {
    let mut h = at_every_end("d.js", 40);
    for c in ["(", "[", "{", "}", "]", ")", ";"] {
        type_str(&mut h, c);
    }
    let (n, first) = odd_lines(&h, "x([{}]);");
    assert_eq!(n, 0, "{n} of 40 lines are not `x([{{}}]);` but such as `{first}`");
}

#[test]
fn b4_guard_at_90_cursors() {
    let mut h = at_every_end("c.js", 90);
    for c in ["(", ")", ";"] {
        type_str(&mut h, c);
    }
    assert_eq!(odd_lines(&h, "x();").0, 0);
    // Typed once more: that one was not brought along by anything.
    press(&mut h, N, Key::ArrowLeft);
    press(&mut h, N, Key::ArrowLeft);
    type_str(&mut h, ")");
    assert_eq!(odd_lines(&h, "x());").0, 0);
}

// ------------------------------------------------------------------ 5, 6: folding

#[test]
fn b5_folding_with_the_file_on_both_sides() {
    let mut h = with("a.rs", CODE);
    go(&mut h, 1, 4);
    press(&mut h, CA, Key::V);
    assert!(h.state().other.is_some(), "test setup");
    press(&mut h, CA, Key::F);
    h.run_steps(3);
    assert_eq!(h.state().doc().folds.at(0), Some(4), "Fold did nothing");
}

#[test]
fn b5_fold_all_with_the_file_on_both_sides() {
    let mut h = with("b.rs", CODE);
    go(&mut h, 1, 4);
    press(&mut h, CA, Key::V);
    press(&mut h, Modifiers::ALT, Key::Num1);
    h.run_steps(3);
    let f = &h.state().doc().folds;
    assert_eq!((f.at(0), f.at(7)), (Some(4), Some(8)), "Fold All left a part open");
}

#[test]
fn b5_guard_going_inside_on_the_other_side() {
    let mut h = with("c.rs", CODE);
    press(&mut h, CA, Key::V);
    press(&mut h, Modifiers::ALT, Key::Num1);
    h.run_steps(3);
    assert_eq!(h.state().doc().folds.at(0), Some(4));
    press(&mut h, N, Key::F8);
    go(&mut h, 3, 8);
    assert_eq!(h.state().doc().folds.hiding(3), None);
    assert_eq!(line(&h), 3);
}

/// Hidden lines that were typed into.
fn typed_hidden(h: &H) -> Vec<String> {
    let d = h.state().doc();
    (0..d.rope.len_lines()).filter(|l| d.folds.hiding(*l).is_some()).map(|l| line_text(h, l)).filter(|t| t.contains('X')).collect()
}

#[test]
fn b6_nothing_is_typed_into_hidden_lines() {
    let mut h = with("a.txt", "head\n    one\n    two\nend\n");
    go(&mut h, 2, 7);
    press(&mut h, CA, Key::ArrowUp);
    press(&mut h, CA, Key::ArrowUp);
    assert_eq!(h.state().doc().extra.len(), 2, "test setup");
    press(&mut h, Modifiers::ALT, Key::Num1);
    type_str(&mut h, "X");
    assert!(text(&h).contains('X'));
    assert_eq!(typed_hidden(&h), [""; 0], "X was typed into lines that are folded away");
}

#[test]
fn b6_nor_after_an_undo_brings_cursors_back() {
    let mut h = with("b.txt", "head\n    one\n    two\nend\n");
    cursors(&mut h, &[(1, 7), (2, 7), (0, 4)]);
    type_str(&mut h, "y");
    press(&mut h, N, Key::Escape);
    go(&mut h, 0, 0);
    press(&mut h, Modifiers::ALT, Key::Num1);
    assert_eq!(h.state().doc().folds.at(0), Some(2), "test setup");
    press(&mut h, C, Key::Z);
    type_str(&mut h, "X");
    assert_eq!(typed_hidden(&h), [""; 0], "X was typed into lines that are folded away");
}

#[test]
fn b6_guard_cursors_that_are_not_hidden() {
    let mut h = with("c.txt", "head\n    one\n    two\nmid\nend\n");
    cursors(&mut h, &[(3, 3), (4, 3), (0, 4)]);
    press(&mut h, Modifiers::ALT, Key::Num1);
    type_str(&mut h, "X");
    assert_eq!(text(&h), "headX\n    one\n    two\nmidX\nendX\n");
    assert_eq!(h.state().doc().folds.at(0), Some(2));
}

// ------------------------------------------------------------------ 7, 15, 16, 17, 19: writing Markdown

/// Selects between the two signs, or puts the cursor at the only one, does it, and
/// returns the text.
fn md(name: &str, from: &str, cmds: &[Cmd]) -> String {
    let (a, b) = (from.find('|').unwrap(), from.rfind('|').unwrap());
    let n = |i: usize| from[..i].replace('|', "").chars().count();
    let plain = from.replace('|', "");
    let mut h = with(name, &plain);
    select(&mut h, n(a), n(b));
    for c in cmds {
        run(&mut h, *c);
    }
    let t = text(&h);
    while h.state().doc().can_undo() {
        h.state_mut().doc_mut().undo();
    }
    assert_eq!(text(&h), plain, "undo of {from:?}");
    t
}
/// All that are not as they should be.
fn md_all(cmd: &[Cmd], cases: &[(&str, &str)]) {
    let bad: Vec<String> = cases.iter().enumerate().filter_map(|(i, (from, to))| {
        let got = md(&format!("{i}.md"), from, cmd);
        (got != *to).then(|| format!("\n{from:?} became {got:?}, not {to:?}"))
    }).collect();
    assert!(bad.is_empty(), "{}", bad.concat());
}

#[test]
fn b7_bold_twice_over_several_lines() {
    md_all(&[Cmd::MdBold, Cmd::MdBold], &[("|one\ntwo|", "one\ntwo"), ("|- one\n- two|\n", "- one\n- two\n")]);
}

#[test]
fn b7_italic_twice_over_several_lines() {
    md_all(&[Cmd::MdItalic, Cmd::MdItalic], &[("|one\ntwo|", "one\ntwo")]);
}

#[test]
fn b7_lines_of_which_one_is_bold() {
    // As with a word processor: all of it becomes bold, nothing twice.
    md_all(&[Cmd::MdBold], &[("|**one**\ntwo|", "**one**\n**two**")]);
}

#[test]
fn b7_guard_once_and_bold_in_italic() {
    md_all(&[Cmd::MdBold], &[("|one\n\ntwo|", "**one**\n\n**two**"), ("|*one*\n*two*|", "***one***\n***two***")]);
}

#[test]
fn b15_outdent_with_two_cursors_in_a_line() {
    let mut h = with("a.js", "            deep\n");
    cursors(&mut h, &[(0, 13), (0, 15)]);
    press(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(text(&h), "        deep\n", "one press took away more than one level");
}

#[test]
fn b15_bold_with_two_cursors_in_a_word() {
    let mut h = with("b.md", "some word here\n");
    cursors(&mut h, &[(0, 6), (0, 8)]);
    run(&mut h, Cmd::MdBold);
    assert_eq!(text(&h), "some **word** here\n");
}

#[test]
fn b15_guard_each_line_and_word_once() {
    let mut h = with("c.md", "        one\n        two\n");
    cursors(&mut h, &[(0, 9), (1, 9)]);
    press(&mut h, Modifiers::SHIFT, Key::Tab);
    assert_eq!(text(&h), "    one\n    two\n");
    run(&mut h, Cmd::MdBold);
    assert_eq!(text(&h), "    **one**\n    **two**\n");
    let mut h = with("d.md", "one two\n");
    cursors(&mut h, &[(0, 1), (0, 5)]);
    run(&mut h, Cmd::MdBold);
    assert_eq!(text(&h), "**one** **two**\n");
}

#[test]
fn b16_a_whole_line_stays_what_it_is() {
    md_all(&[Cmd::MdBold], &[
        ("|- one|\n", "- **one**\n"),
        ("|# Title|\n", "# **Title**\n"),
        ("|> said|\n", "> **said**\n"),
        ("|2. two|\n", "2. **two**\n"),
        ("|- [ ] do|\n", "- [ ] **do**\n"),
        ("|# One\ntext|\n", "# **One**\n**text**\n"),
    ]);
}

#[test]
fn b16_and_back() {
    md_all(&[Cmd::MdBold], &[("|- **one**|\n", "- one\n"), ("|# **Title**|\n", "# Title\n")]);
}

#[test]
fn b16_guard_signs_that_are_none() {
    md_all(&[Cmd::MdBold], &[
        ("see |- this|\n", "see **- this**\n"),
        ("a |# b|\n", "a **# b**\n"),
        ("|#tag|\n", "**#tag**\n"),
        ("- |one|\n", "- **one**\n"),
        ("|-5 degrees|\n", "**-5 degrees**\n"),
    ]);
}

#[test]
fn b17_the_space_after_the_selection_stays() {
    md_all(&[Cmd::MdLink], &[("see |foo |bar\n", "see [foo]() bar\n"), ("see| foo| bar\n", "see [foo]() bar\n")]);
}

#[test]
fn b17_the_cursor_in_an_address() {
    let t = md("a.md", "go to https://a.b/c|d now\n", &[Cmd::MdLink]);
    assert!(t.contains("https://a.b/cd") && t.starts_with("go to ") && t.ends_with(" now\n"), "the address was cut up: {t:?}");
}

#[test]
fn b17_guard_links() {
    md_all(&[Cmd::MdLink], &[("a |b c| d\n", "a [b c]() d\n"), ("|https://a.b/c|\n", "[](https://a.b/c)\n"), ("one wo|rd\n", "one [word]()\n"), ("a: |b|\n", "a: [b]()\n")]);
}

fn outline(name: &str, t: &str) -> Vec<(usize, String)> {
    let mut h = with(name, t);
    press(&mut h, CA, Key::O);
    h.state().outline.iter().map(|x| (x.line, x.text.clone())).collect()
}

#[test]
fn b19_a_rule_at_the_top() {
    let got = outline("a.md", "---\n\n# One\n\n# Two\n");
    assert_eq!(got, [(2, "One".to_string()), (4, "Two".to_string())], "the headings below a line across the page are missing");
}

#[test]
fn b19_guard_properties() {
    assert_eq!(outline("b.md", "---\n# no\ntitle: x\n---\n# One\n"), [(4, "One".to_string())]);
}

// ------------------------------------------------------------------ 8, 9, 21: what belongs to lines and places

fn numbered(n: usize) -> String {
    (0..n).map(|i| format!("l{i};\n")).collect()
}

#[test]
fn b8_bookmarks_after_replace_all() {
    let mut h = with("a.txt", &numbered(12));
    bookmark(&mut h, 3);
    bookmark(&mut h, 8);
    replace_all(&mut h, ";", ";\n");
    assert!(text(&h).starts_with("l0;\n\nl1;\n\n"), "test setup");
    assert_eq!(marked(&h), ["l3;", "l8;"], "the bookmarks are at other lines now");
}

#[test]
fn b8_bookmarks_after_removing_empty_lines() {
    let mut h = with("b.txt", &format!("\n\n{}", numbered(12)));
    bookmark(&mut h, 5);
    bookmark(&mut h, 10);
    assert_eq!(marked(&h), ["l3;", "l8;"], "test setup");
    go(&mut h, 0, 0);
    run(&mut h, Cmd::RemoveEmpty);
    assert!(text(&h).starts_with("l0;\nl1;"), "test setup");
    assert_eq!(marked(&h), ["l3;", "l8;"], "the bookmarks are at other lines now");
}

#[test]
fn b8_bookmarks_after_beautify() {
    let mut h = with("c.json", "{\n\"a\": {\"x\": 1, \"y\": {\"z\": 2}},\n\"b\": 2,\n\"d\": 4\n}\n");
    bookmark(&mut h, 3);
    run(&mut h, Cmd::BeautifyBuiltin);
    let before = 5;
    assert!(h.state().doc().rope.len_lines() > before + 1, "test setup: {}", text(&h));
    let m = marked(&h);
    assert!(m.len() == 1 && m[0].contains("\"d\""), "the bookmark of \"d\" is at {m:?} in\n{}", text(&h));
}

#[test]
fn b8_a_line_that_is_moved() {
    let mut h = with("d.txt", &numbered(8));
    bookmark(&mut h, 3);
    press(&mut h, Modifiers::ALT, Key::ArrowDown);
    assert_eq!(line_text(&h, 4), "l3;", "test setup");
    assert_eq!(marked(&h), ["l3;"], "the bookmark did not move along with its line");
}

#[test]
fn b8_a_deleted_line_that_comes_back() {
    let mut h = with("e.txt", &numbered(8));
    bookmark(&mut h, 3);
    press(&mut h, CS, Key::K);
    assert!(!text(&h).contains("l3;"), "test setup");
    press(&mut h, C, Key::Z);
    assert_eq!(text(&h), numbered(8), "test setup");
    assert_eq!(marked(&h), ["l3;"], "after the undo the bookmark is at another line than before");
}

#[test]
fn b8_guard_set_after_the_change() {
    let mut h = with("f.txt", &numbered(8));
    bookmark(&mut h, 1);
    go(&mut h, 5, 0);
    press(&mut h, CS, Key::K);
    // Set and taken away after the change: undoing that does not touch them.
    bookmark(&mut h, 3);
    go(&mut h, 1, 0);
    press(&mut h, C, Key::F2);
    assert_eq!(marked(&h), ["l3;"], "test setup");
    press(&mut h, C, Key::Z);
    assert_eq!(text(&h), numbered(8), "test setup");
    assert_eq!(marked(&h), ["l3;"]);
}

#[test]
fn b8_guard_the_same_number_of_lines() {
    let mut h = with("g.txt", &numbered(12));
    bookmark(&mut h, 3);
    replace_all(&mut h, ";", " and more");
    assert_eq!(marked(&h), ["l3 and more"]);
    h.state_mut().doc_mut().undo();
    h.run_steps(2);
    assert_eq!(marked(&h), ["l3;"]);
}

/// The other side in line 151, this one at the top.
fn both_sides(name: &str, t: &str) -> H {
    let mut h = with(name, t);
    press(&mut h, CA, Key::V);
    press(&mut h, N, Key::F8);
    go(&mut h, 150, 2);
    h.run_steps(5);
    press(&mut h, N, Key::F8);
    assert_eq!(line(&h), 0, "test setup");
    h
}

#[test]
fn b9_the_cursor_of_the_other_side() {
    let t: String = (0..200).map(|i| format!("x {i}\n")).collect();
    let mut h = both_sides("a.txt", &t);
    replace_all(&mut h, "x", "yy");
    press(&mut h, N, Key::F8);
    assert_eq!((line(&h), line_text(&h, line(&h))), (150, "yy 150".into()), "Replace All moved the cursor of the other side");
}

#[test]
fn b9_after_another_command() {
    let t: String = (0..200).map(|i| format!("\t{i}\n")).collect();
    let mut h = both_sides("b.txt", &t);
    run(&mut h, Cmd::TabsToSpaces);
    press(&mut h, N, Key::F8);
    assert_eq!(line(&h), 150, "Tabs to Spaces moved the cursor of the other side");
}

#[test]
fn b9_guard_typing_here() {
    let t: String = (0..200).map(|i| format!("x {i}\n")).collect();
    let mut h = both_sides("c.txt", &t);
    type_str(&mut h, "a");
    press(&mut h, N, Key::Enter);
    press(&mut h, N, Key::F8);
    assert_eq!((line(&h), line_text(&h, line(&h))), (151, "x 150".into()));
}

#[test]
fn b21_folds_after_replace_all() {
    let mut h = with("a.rs", CODE);
    press(&mut h, Modifiers::ALT, Key::Num1);
    let folds = |h: &H| (h.state().doc().folds.at(0), h.state().doc().folds.at(7));
    assert_eq!(folds(&h), (Some(4), Some(8)), "test setup");
    replace_all(&mut h, "n", "NN");
    assert!(text(&h).starts_with("fNN a"), "test setup");
    assert_eq!(folds(&h), (Some(4), Some(8)), "Replace All unfolded what was folded, with as many lines as before");
}

#[test]
fn b21_guard_lines_that_are_gone() {
    let mut h = with("b.rs", CODE);
    press(&mut h, Modifiers::ALT, Key::Num1);
    h.state_mut().search.query.regex = true;
    replace_all(&mut h, r"\n", " ");
    assert_eq!(h.state().doc().rope.len_lines(), 1, "test setup");
    assert!(h.state().doc().folds.is_empty());
    press(&mut h, N, Key::ArrowDown);
    h.state_mut().doc_mut().undo();
    h.run_steps(3);
    assert_eq!(text(&h), CODE);
}

// ------------------------------------------------------------------ 10, 11: a block of columns

fn block(h: &mut H) {
    let (p, q) = (spot(h, 0, 1.0), spot(h, 2, 3.0));
    drag(h, p, q, Modifiers::ALT);
    assert_eq!(picked(h), ["bc", "hi", "no"], "test setup");
}

#[test]
fn b10_the_right_button_on_a_block() {
    for l in 0..3 {
        let mut h = with(&format!("{l}.txt"), "abcdef\nghijkl\nmnopqr\nstuvwx\n");
        block(&mut h);
        let p = spot(&h, l, 2.0);
        right_click(&mut h, p);
        assert_eq!(picked(&h), ["bc", "hi", "no"], "pressed on the marked text in line {}: the block is gone", l + 1);
    }
}

#[test]
fn b10_guard_beside_the_block() {
    let mut h = with("g.txt", "abcdef\nghijkl\nmnopqr\nstuvwx\n");
    block(&mut h);
    let p = spot(&h, 3, 5.0);
    right_click(&mut h, p);
    assert_eq!(shown(&h), "abcdef\nghijkl\nmnopqr\nstuvw|x\n");
    assert_eq!(picked(&h), [""]);
}

#[test]
fn b11_a_block_in_a_wrapped_row() {
    let words: String = (0..120).map(|i| format!("w{i:03} ")).collect();
    let mut h = with("a.txt", &words);
    run(&mut h, Cmd::WordWrap);
    h.run_steps(5);
    let (p, q) = (spot(&h, 1, 0.1), spot(&h, 1, 7.1));
    let at = |p| h.state().editor.place_at(h.state().doc(), p, 4).expect("test setup");
    let (a, b) = (at(p), at(q));
    assert!(a > 20 && b == a + 7, "test setup: {a} {b}");
    let want = words[a..b].to_string();
    drag(&mut h, p, q, Modifiers::ALT);
    assert_eq!(picked(&h), [want], "not the text under the mouse");
}

#[test]
fn b11_guard_without_wrap_and_in_the_first_row() {
    let words: String = (0..120).map(|i| format!("w{i:03} ")).collect();
    let mut h = with("b.txt", &format!("{words}\n{words}\n"));
    let (p, q) = (spot(&h, 0, 5.1), spot(&h, 1, 9.1));
    drag(&mut h, p, q, Modifiers::ALT);
    assert_eq!(picked(&h), ["w001", "w001"]);
    run(&mut h, Cmd::WordWrap);
    h.run_steps(5);
    let (p, q) = (spot(&h, 0, 5.1), spot(&h, 0, 9.1));
    drag(&mut h, p, q, Modifiers::ALT);
    assert_eq!(picked(&h), ["w001"]);
}

// ------------------------------------------------------------------ 12, 22: commands at several cursors

/// The text after a command with a cursor at each place, and how many cursors are left.
fn at_places(i: usize, t: &str, at: &[(usize, usize)], c: Cmd) -> (String, usize) {
    let mut h = with(&format!("{i}.js"), t);
    cursors(&mut h, at);
    run(&mut h, c);
    (text(&h), h.state().doc().extra.len() + 1)
}

#[test]
fn b12_upper_and_lower_case() {
    let mut bad = String::new();
    for (i, (c, t, want)) in [(Cmd::Upper, "foo a\nfoo b\nfoo c\n", "FOO a\nFOO b\nFOO c\n"), (Cmd::Lower, "FOO a\nFOO b\nFOO c\n", "foo a\nfoo b\nfoo c\n"), (Cmd::TitleCase, "foo a\nfoo b\nfoo c\n", "Foo a\nFoo b\nFoo c\n")].into_iter().enumerate() {
        let mut h = with(&format!("{i}.txt"), t);
        for _ in 0..3 {
            press(&mut h, CA, Key::D);
        }
        assert_eq!(picked(&h).len(), 3, "test setup");
        run(&mut h, c);
        if text(&h) != want || picked(&h).len() != 3 {
            bad += &format!("\n{c:?}: {:?}, {} cursors left", text(&h), picked(&h).len());
        }
        press(&mut h, C, Key::Z);
        assert_eq!(text(&h), t, "one undo");
    }
    assert!(bad.is_empty(), "three words selected, not all changed:{bad}");
}

#[test]
fn b12_duplicate() {
    let mut h = with("a.txt", "foo a\nfoo b\nfoo c\n");
    for _ in 0..3 {
        press(&mut h, CA, Key::D);
    }
    press(&mut h, C, Key::D);
    assert_eq!(text(&h), "foofoo a\nfoofoo b\nfoofoo c\n");
}

#[test]
fn b12_commands_for_lines() {
    let at = [(0, 1), (3, 1)];
    let t = "a1\nb1\nc1\nd1\ne1\nf1\n";
    let bad: String = [
        (Cmd::DeleteLine, "b1\nc1\ne1\nf1\n"),
        (Cmd::ToggleComment, "// a1\nb1\nc1\n// d1\ne1\nf1\n"),
        (Cmd::Indent, "    a1\nb1\nc1\n    d1\ne1\nf1\n"),
        (Cmd::JoinLines, "a1 b1\nc1\nd1 e1\nf1\n"),
        (Cmd::MoveDown, "b1\na1\nc1\ne1\nd1\nf1\n"),
        (Cmd::Duplicate, "a1\na1\nb1\nc1\nd1\nd1\ne1\nf1\n"),
    ].into_iter().enumerate().filter_map(|(i, (c, want))| {
        let (got, left) = at_places(i, t, &at, c);
        (got != want).then(|| format!("\n{c:?}: {got:?}, {left} cursors left"))
    }).collect();
    assert!(bad.is_empty(), "cursors in the lines a1 and d1, not both changed:{bad}");
}

#[test]
fn b12_guard_a_line_once() {
    let at = [(1, 0), (1, 2)];
    let t = "a1\n        b1\nc1\nd1\n";
    for (i, (c, want)) in [
        (Cmd::DeleteLine, "a1\nc1\nd1\n"),
        (Cmd::ToggleComment, "a1\n        // b1\nc1\nd1\n"),
        (Cmd::Indent, "a1\n            b1\nc1\nd1\n"),
        (Cmd::Outdent, "a1\n    b1\nc1\nd1\n"),
        (Cmd::MoveDown, "a1\nc1\n        b1\nd1\n"),
    ].into_iter().enumerate() {
        assert_eq!(at_places(i, t, &at, c).0, want, "{c:?} with two cursors in one line");
    }
}

#[test]
fn b22_cut_with_cursors_and_nothing_selected() {
    let mut h = with("a.txt", "one\ntwo\nthree\nfour\n");
    cursors(&mut h, &[(0, 1), (2, 1)]);
    event(&mut h, egui::Event::Cut);
    assert_eq!(text(&h), "two\nfour\n", "Ctrl+X takes the line of one cursor, but nothing with two");
}

// ------------------------------------------------------------------ 14: Enter at many cursors

#[test]
fn b14_enter_in_a_long_list() {
    const LINES: usize = 5000;
    // The same key at the same cursors, in a file of another kind.
    let time = |name: &str| {
        let mut h = with(name, &vec!["- a"; LINES].join("\n"));
        let at: Vec<(usize, usize)> = (0..LINES).map(|l| (l, 3)).collect();
        cursors(&mut h, &at);
        let t = Instant::now();
        press(&mut h, N, Key::Enter);
        let t = t.elapsed();
        assert_eq!(h.state().doc().rope.len_lines(), 2 * LINES, "test setup");
        (t, text(&h))
    };
    let (plain, _) = time("a.txt");
    let (list, t) = time("a.md");
    println!("plain {plain:?} list {list:?}");
    assert!(t.starts_with("- a\n- \n- a\n- \n"));
    assert!(list < plain * 8 + Duration::from_millis(500), "Enter took {list:?} in a list, {plain:?} in a plain text");
}

#[test]
fn b14_guard_lists_in_code() {
    let mut h = with("b.md", "- a\n```\n- b\n```\n- c\n");
    cursors(&mut h, &[(0, 3), (2, 3), (4, 3)]);
    press(&mut h, N, Key::Enter);
    assert_eq!(text(&h), "- a\n- \n```\n- b\n\n```\n- c\n- \n");
}

// ------------------------------------------------------------------ 18, 23: .editorconfig

/// What Tab puts into an empty file, with this `.editorconfig` above it.
fn tab_in(folder: &str, config: &str, name: &str) -> String {
    let top = file(folder, ".editorconfig", config);
    let f = top.parent().unwrap().join(name);
    std::fs::create_dir_all(f.parent().unwrap()).unwrap();
    std::fs::write(&f, "").unwrap();
    let mut h = open60(vec![f]);
    h.state_mut().settings.editor.insert_spaces = true;
    h.state_mut().settings.editor.tab_width = 4;
    h.run_steps(3);
    press(&mut h, N, Key::Tab);
    text(&h)
}
const TWO: &str = "\nindent_style = space\nindent_size = 2\n";

#[test]
fn b18_two_stars_reach_deeper_folders() {
    let c = format!("root = true\n[lib/**.js]{TWO}");
    assert_eq!(tab_in("r10b-ec1", &c, "lib/a.js"), "  ", "test setup");
    assert_eq!(tab_in("r10b-ec1", &c, "lib/deep/er/a.js"), "  ", "[lib/**.js] does not reach lib/deep/er/a.js");
}

#[test]
fn b18_ranges_of_numbers() {
    let c = format!("root = true\n[a{{1..3}}.js]{TWO}");
    assert_eq!(tab_in("r10b-ec2", &c, "a2.js"), "  ", "[a{{1..3}}.js] does not fit a2.js");
    assert_eq!(tab_in("r10b-ec2", &c, "a4.js"), "    ");
}

#[test]
fn b18_guard_other_patterns() {
    let c = format!("root = true\n[lib/*.js]{TWO}");
    assert_eq!(tab_in("r10b-ec3", &c, "lib/a.js"), "  ");
    assert_eq!(tab_in("r10b-ec3", &c, "lib/deep/a.js"), "    ", "one star stays in the folder");
    let c = format!("root = true\n[lib/**.js]{TWO}");
    assert_eq!(tab_in("r10b-ec4", &c, "lib/deep/a.ts"), "    ");
    assert_eq!(tab_in("r10b-ec4", &c, "other/a.js"), "    ");
    let c = format!("root = true\n[src/**/x.js]{TWO}");
    assert_eq!(tab_in("r10b-ec5", &c, "src/a/b/x.js"), "  ");
    let c = format!("root = true\n[*.{{js,ts}}]{TWO}");
    assert_eq!(tab_in("r10b-ec6", &c, "a/b/x.ts"), "  ");
}

#[test]
fn b23_editorconfig_with_a_byte_order_mark() {
    let c = format!("\u{feff}[*.js]{TWO}");
    assert_eq!(tab_in("r10b-ec7", &c, "a.js"), "  ", "the first line was not understood");
}

// ------------------------------------------------------------------ 20: undo and the cursor

/// Undone, the cursor is where it was and nothing is selected.
fn undone(h: &mut H, before: &str) -> Option<String> {
    assert_ne!(shown(h), before, "test setup: nothing happened");
    press(h, C, Key::Z);
    assert_eq!(text(h), before.replacen('|', "", 1), "test setup");
    let sel = h.state().doc().selected_text();
    (!sel.is_empty() || shown(h) != before).then(|| format!("\n{before:?} is back as {:?} with {sel:?} selected", shown(h)))
}

#[test]
fn b20_backspace_between_brackets() {
    let mut h = with("a.js", "x");
    go(&mut h, 0, 1);
    type_str(&mut h, "(");
    assert_eq!(shown(&h), "x(|)", "test setup");
    press(&mut h, N, Key::Backspace);
    let bad = undone(&mut h, "x(|)");
    type_str(&mut h, "y");
    assert_eq!((text(&h).as_str(), bad), ("x(y)", None), "the next letter replaced what undo brought back");
}

#[test]
fn b20_enter_in_an_empty_item() {
    let mut h = with("b.md", "- a\n- \n");
    go(&mut h, 1, 2);
    press(&mut h, N, Key::Enter);
    assert_eq!(undone(&mut h, "- a\n- |\n"), None);
}

/// Met on the way: the same in two other places.
#[test]
fn b20_cut_of_a_line_and_a_link() {
    let mut h = with("c.md", "one\ntwo\n");
    go(&mut h, 1, 1);
    event(&mut h, egui::Event::Cut);
    let mut bad = undone(&mut h, "one\nt|wo\n").unwrap_or_default();
    go(&mut h, 1, 1);
    run(&mut h, Cmd::MdLink);
    bad += &undone(&mut h, "one\nt|wo\n").unwrap_or_default();
    assert!(bad.is_empty(), "nothing was selected before:{bad}");
}

#[test]
fn b20_guard_a_selection_comes_back() {
    let mut h = with("d.js", "one two\n");
    select(&mut h, 0, 3);
    press(&mut h, N, Key::Backspace);
    press(&mut h, C, Key::Z);
    assert_eq!((text(&h).as_str(), picked(&h)), ("one two\n", vec!["one".to_string()]));
}
