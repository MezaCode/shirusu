//! Proofs for round 11, part b, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; `related` ones were met on the way.
//! `measure` ones only print, and are ignored.
//! Run each in its own process: they share one session folder per process.
use super::feat_files::{click, open60};
use super::regress2::{C, H, N, S, file, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::Caret;
use std::panic::{AssertUnwindSafe, catch_unwind};

const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);

// ------------------------------------------------------------------ helpers

/// The window with one file, the keyboard in its text.
fn with(name: &str, t: &str) -> H {
    let mut h = open60(vec![file(&format!("r11b-{name}"), name, t)]);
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
/// Each of these words selected, where it is first found.
fn select_words(h: &mut H, words: &[&str], main: usize) {
    let t = text(h);
    let all = words.iter().map(|w| t.find(w).map(|i| (t[..i].chars().count(), t[..i + w.len()].chars().count())).expect("test setup")).collect();
    carets(h, all, main);
}
fn line(h: &H) -> usize {
    h.state().doc().line_of(h.state().doc().cursor)
}
fn line_text(h: &H, l: usize) -> String {
    h.state().doc().rope.get_line(l).map(|l| l.to_string().trim_end_matches('\n').to_string()).unwrap_or_default()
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
/// Does it, and says what the program died of, if it did.
fn died(f: impl FnOnce()) -> Option<String> {
    catch_unwind(AssertUnwindSafe(f)).err().map(|e| e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())
}
struct Rnd(u64);
impl Rnd {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
}

// ------------------------------------------------------------------ 1: a link at letters of several bytes

/// Ctrl+Alt+K at `|`: the text after it, or what the program died of.
fn linked(i: usize, from: &str) -> Result<String, String> {
    let mut h = with(&format!("{i}.md"), &from.replace('|', ""));
    let n = |i: usize| from[..i].replace('|', "").chars().count();
    select(&mut h, n(from.find('|').unwrap()), n(from.rfind('|').unwrap()));
    match died(|| press(&mut h, CA, Key::K)) {
        Some(e) => Err(e),
        None => Ok(text(&h)),
    }
}
fn links(cases: &[(&str, &str)]) {
    let bad: String = cases.iter().enumerate().filter_map(|(i, (from, to))| match linked(i, from) {
        Ok(got) if got == *to => None,
        Ok(got) => Some(format!("\n{from:?} became {got:?}, not {to:?}")),
        Err(e) => Some(format!("\n{from:?}: the program crashed: {}", e.lines().next().unwrap_or(""))),
    }).collect();
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b1_link_at_words_with_other_letters() {
    links(&[
        ("|Übergrößenträger\n", "[Übergrößenträger]()\n"),
        ("|ääääääää\n", "[ääääääää]()\n"),
        ("see |日本語日本語 x\n", "see [日本語日本語]() x\n"),
        ("a |😀😀😀 b\n", "a []()😀😀😀 b\n"),
        ("Привет, |дорогой друг\n", "Привет, [дорогой]() друг\n"),
    ]);
}
#[test]
fn b1_guard_links() {
    links(&[
        ("|größe ist schön\n", "[größe]() ist schön\n"),
        ("|Übergrößenträger|\n", "[Übergrößenträger]()\n"),
        ("ä https://a.b/ö|ü ä\n", "ä [](https://a.b/öü) ä\n"),
        ("ä |https://a.b/öü ä\n", "ä [](https://a.b/öü) ä\n"),
        ("ä http|s://a.b/öü ä\n", "ä [](https://a.b/öü) ä\n"),
        ("http://a.b https://c|.d\n", "http://a.b [](https://c.d)\n"),
        ("mailto|:ä@b\n", "[](mailto:ä@b)\n"),
    ]);
}
/// What was typed before must not go with the window.
#[test]
fn b1_what_was_typed_is_not_lost() {
    let mut h = with("kept.md", "\n");
    type_str(&mut h, "Übergrößenträger, new and not saved");
    go(&mut h, 0, 0);
    let e = died(|| press(&mut h, CA, Key::K));
    if e.is_some() {
        drop(h);
        let h = open60(vec![]);
        let there = h.state().docs.iter().any(|d| d.rope.to_string().contains("not saved"));
        assert!(there, "the program crashed, and started again it does not have the text that was typed; tabs: {:?}", h.state().docs.iter().map(|d| d.rope.to_string()).collect::<Vec<_>>());
        panic!("the program crashed, but the text is there again");
    }
}
/// Every place of many short texts, without the window.
#[test]
fn b1_link_at_every_place() {
    let parts = ["ä", "日", "😀", "a", " ", "\n", "https://", "http://", "mailto:", "(", ")", "[", "]", ".", "e\u{301}", "htt", "ß/"];
    let (mut r, mut bad, mut n, mut first) = (Rnd(5), 0, 0, String::new());
    std::panic::set_hook(Box::new(|_| {}));
    for _ in 0..3000 {
        let t: String = (0..r.next(9) + 1).map(|_| parts[r.next(parts.len())]).collect();
        for p in 0..=t.chars().count() {
            let mut d = Document::from_text(t.clone(), None, "t".into());
            d.set_cursor(p, false);
            n += 1;
            if let Some(e) = died(|| crate::mdwrite::link(&mut d)) {
                bad += 1;
                if first.is_empty() {
                    first = format!("{t:?} at {p}: {}", e.lines().next().unwrap_or(""));
                }
            }
        }
    }
    let _ = std::panic::take_hook();
    assert_eq!(bad, 0, "of {n} places it crashes at {bad}, such as {first}");
}
/// The same kind of mistake in the other commands of mdwrite.rs and ops.rs.
#[test]
fn b1_guard_other_commands_at_every_place() {
    use crate::{mdwrite, ops};
    let parts = ["ä", "日", "😀", "a", " ", "\n", "\t", "\u{3000}", "\u{a0}", "**", "*", "- ", "> ", "# ", "[ ] ", "1. ", "```", "/*", "*/", "<!--", "-->", "//", "REM ", ";", "#", "e\u{301}", "ß", "İ", "ŉ", "\u{202e}", "---", "|"];
    let langs = ["Markdown", "CSS", "HTML", "JavaScript", "Batch File", "INI", "Python", "OCaml", "LaTeX", "VimL"];
    let _h = open60(vec![]); // For the grammars.
    let mut r = Rnd(11);
    let mut bad = std::collections::BTreeMap::<&str, String>::new();
    std::panic::set_hook(Box::new(|_| {}));
    for round in 0..12_000 {
        let t: String = (0..r.next(12) + 1).map(|_| parts[r.next(parts.len())]).collect();
        let n = t.chars().count();
        let (a, c) = (r.next(n + 1), r.next(n + 1));
        let lang = langs[round % langs.len()];
        type Do = fn(&mut Document);
        let all: [(&str, Do); 17] = [
            ("bold", |d| mdwrite::toggle(d, "**")),
            ("italic", |d| mdwrite::toggle(d, "*")),
            ("newline", |d| _ = mdwrite::newline(d)),
            ("at_item", |d| _ = mdwrite::at_item(d)),
            ("headings", |d| _ = mdwrite::headings(d)),
            ("comment", ops::toggle_comment),
            ("comment twice", |d| (ops::toggle_comment(d), ops::toggle_comment(d)).0),
            ("duplicate", ops::duplicate),
            ("delete", ops::delete_lines),
            ("up", |d| ops::move_lines(d, true)),
            ("down", |d| ops::move_lines(d, false)),
            ("upper", |d| ops::transform(d, |s| s.to_uppercase())),
            ("title", |d| ops::transform(d, ops::title_case)),
            ("sort", |d| ops::transform_lines(d, true, |mut l| (l.sort(), l).1)),
            ("trim", ops::trim_trailing),
            ("join", ops::join_lines),
            ("tabs", |d| (ops::tabs_to_spaces(d, 4), ops::leading_spaces_to_tabs(d, 2)).0),
        ];
        for (name, f) in all {
            for sel in [false, true] {
                let mut d = Document::from_text(t.clone(), None, "t".into());
                d.hl.set_syntax(Some(lang.into()));
                if sel { d.select(a, c) } else { d.set_cursor(c, false) }
                if let Some(e) = died(|| {
                    f(&mut d);
                    assert!(d.cursor <= d.len_chars() && d.anchor <= d.len_chars(), "the cursor is past the end");
                    while d.undo() {}
                    assert_eq!(d.rope.to_string(), t, "undo");
                }) {
                    bad.entry(name).or_insert_with(|| format!("\n{name} in {lang}: {t:?} ({a}, {c}, selected {sel}): {e}"));
                }
            }
        }
    }
    let _ = std::panic::take_hook();
    assert!(bad.is_empty(), "{}", bad.into_values().collect::<String>());
}

// ------------------------------------------------------------------ 2: comments at several selections

/// Ctrl+/ once and twice with these words selected.
fn commented(name: &str, t: &str, words: &[&str], main: usize, want: &str) -> String {
    let mut h = with(name, t);
    select_words(&mut h, words, main);
    press(&mut h, C, Key::Slash);
    let one = text(&h);
    press(&mut h, C, Key::Slash);
    let two = text(&h);
    let mut bad = String::new();
    if one != want {
        bad += &format!("\n{name}, {words:?} selected: {one:?}, not {want:?}");
    }
    if two != t {
        bad += &format!("\n{name}, {words:?} selected, the second time: {two:?}");
    }
    bad
}
const CSS: &str = "a { b: c }\nd { e: f }\ng { h: i }\n";
#[test]
fn b2_comment_two_lines() {
    let bad = commented("a.css", CSS, &["a { b: c }", "g { h: i }"], 1, "/* a { b: c } */\nd { e: f }\n/* g { h: i } */\n");
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b2_comment_three_parts() {
    let bad = commented("b.css", CSS, &["b: c", "e: f", "h: i"], 0, "a { /* b: c */ }\nd { /* e: f */ }\ng { /* h: i */ }\n");
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b2_comment_in_html_and_markdown() {
    let bad = commented("c.html", "<p>one</p>\n<p>two</p>\n", &["one", "two"], 1, "<p><!-- one --></p>\n<p><!-- two --></p>\n")
        + &commented("d.md", "say one\nsay two\n", &["one", "two"], 0, "say <!-- one -->\nsay <!-- two -->\n");
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b2_comment_two_parts_of_one_line() {
    let bad = commented("e.html", "<p>one</p><p>two</p>\n", &["one", "two"], 1, "<p><!-- one --></p><p><!-- two --></p>\n");
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b2_guard_comments() {
    // Nothing selected: each line, once, also with two cursors in it.
    let mut h = with("f.css", CSS);
    cursors(&mut h, &[(0, 1), (0, 4), (2, 1)]);
    press(&mut h, C, Key::Slash);
    assert_eq!(text(&h), "/* a { b: c } */\nd { e: f }\n/* g { h: i } */\n");
    press(&mut h, C, Key::Slash);
    assert_eq!(text(&h), CSS);
    // One selection.
    select(&mut h, 4, 8);
    press(&mut h, C, Key::Slash);
    assert_eq!(text(&h), CSS.replace("b: c", "/* b: c */"));
    // Signs for a line: the lines, whatever is selected in them.
    let bad = commented("g.js", "one();\ntwo();\nsix();\n", &["one", "six"], 1, "// one();\ntwo();\n// six();\n");
    assert!(bad.is_empty(), "{bad}");
}

// ------------------------------------------------------------------ 3: only in the selection, after an undo

const CATS: &str = "cat 1\ncat 2\ncat 3\ncat 4\ncat 5\n";
/// These lines selected, the bar open, only in them.
fn within(name: &str, t: &str, l0: usize, l1: usize) -> H {
    let mut h = with(name, t);
    let (a, b) = (h.state().doc().line_start(l0), h.state().doc().line_start(l1));
    select(&mut h, a, b);
    press(&mut h, C, Key::H);
    click(&mut h, "Only in the selection");
    assert_eq!(h.state().doc().search_in, Some((a, b)), "test setup");
    h
}
#[test]
fn b3_a_line_below_that_comes_back() {
    let mut h = within("a.txt", CATS, 0, 3);
    go(&mut h, 3, 2);
    run(&mut h, Cmd::DeleteLine);
    assert_eq!(text(&h), "cat 1\ncat 2\ncat 3\ncat 5\n", "test setup");
    h.state_mut().doc_mut().undo();
    h.run_steps(2);
    replace_all(&mut h, "cat", "dog");
    assert_eq!(text(&h), "dog 1\ndog 2\ndog 3\ncat 4\ncat 5\n", "only the first three lines were to be searched");
}
#[test]
fn b3_a_line_above_that_comes_back() {
    let mut h = within("b.txt", CATS, 2, 4);
    go(&mut h, 1, 2);
    run(&mut h, Cmd::DeleteLine);
    h.state_mut().doc_mut().undo();
    h.run_steps(2);
    replace_all(&mut h, "cat", "dog");
    assert_eq!(text(&h), "cat 1\ncat 2\ndog 3\ndog 4\ncat 5\n", "only the lines 3 and 4 were to be searched");
}
#[test]
fn b3_guard_typing_and_its_undo() {
    let mut h = within("c.txt", CATS, 0, 3);
    let b = h.state().doc().search_in.unwrap().1;
    // Typed at the end it belongs to it, undone and done again as well.
    h.state_mut().doc_mut().set_cursor(b, false);
    h.state_mut().doc_mut().insert_block("cat x\n");
    h.run_steps(2);
    assert_eq!(h.state().doc().search_in, Some((0, b + 6)));
    h.state_mut().doc_mut().undo();
    assert_eq!(h.state().doc().search_in, Some((0, b)));
    h.state_mut().doc_mut().redo();
    assert_eq!(h.state().doc().search_in, Some((0, b + 6)));
    replace_all(&mut h, "cat", "dog");
    assert_eq!(text(&h), "dog 1\ndog 2\ndog 3\ndog x\ncat 4\ncat 5\n");
}
/// Undoing something older does not bring an older range back.
#[test]
fn b3_guard_a_range_chosen_later() {
    let mut h = within("d.txt", CATS, 0, 2);
    go(&mut h, 4, 0);
    h.state_mut().doc_mut().insert_block("new ");
    h.run_steps(2);
    let (a, b) = (h.state().doc().line_start(2), h.state().doc().line_start(4));
    h.state_mut().doc_mut().search_in = Some((a, b));
    h.state_mut().doc_mut().undo();
    h.run_steps(2);
    assert_eq!(h.state().doc().search_in, Some((a, b)), "the range was chosen after what was undone");
}

// ------------------------------------------------------------------ 4: folding Markdown

const BLOCK: &str = "# T\ntext\n```bash\n# install\napt x\n```\nmore\n# B\nlast\n";
/// The lines that are not shown.
fn hidden(h: &H) -> Vec<String> {
    let d = h.state().doc();
    (0..d.rope.len_lines()).filter(|&l| d.folds.hiding(l).is_some()).map(|l| line_text(h, l)).filter(|t| !t.is_empty()).collect()
}
fn hides(h: &H, line: &str) -> bool {
    hidden(h).iter().any(|l| l == line)
}
#[test]
fn b4_fold_at_a_comment_in_a_block() {
    let mut h = with("a.md", BLOCK);
    go(&mut h, 3, 3);
    press(&mut h, CA, Key::F);
    assert!(!hides(&h, "# B") && !hides(&h, "last"), "the cursor was in a code block, and this was hidden: {:?}", hidden(&h));
}
#[test]
fn b4_fold_all_with_a_block_first() {
    let mut h = with("b.md", "intro\n```bash\n# install\napt x\n```\n# A\ntext\n# B\nlast\n");
    press(&mut h, Modifiers::ALT, Key::Num1);
    assert_eq!(hidden(&h), ["text", "last"], "Fold All should hide what is below the headings A and B");
}
/// The start of a block is looked at in a simpler way than elsewhere.
#[test]
fn b4_related_what_a_block_is() {
    let mut bad = String::new();
    for (i, (what, t)) in [
        ("code in a line of text", "# A\n```x``` is code\ntext\n# B\nlast\n"),
        ("a longer sign outside", "# A\n````\n```\n# no\n````\ntext\n# B\nlast\n"),
        ("another sign inside", "# A\n~~~\n```\n# no\n~~~\ntext\n# B\nlast\n"),
        ("a sign with a language inside", "# A\n```\n```js\n# no\n```\ntext\n# B\nlast\n"),
    ].into_iter().enumerate() {
        let mut h = with(&format!("c{i}.md"), t);
        go(&mut h, 0, 0);
        press(&mut h, CA, Key::F);
        if hides(&h, "# B") || !hides(&h, "text") {
            bad += &format!("\n{what}: folding “# A” hides {:?}", hidden(&h));
        }
    }
    assert!(bad.is_empty(), "it should hide all up to “# B”:{bad}");
}
#[test]
fn b4_guard_headings_fold() {
    let mut h = with("d.md", BLOCK);
    go(&mut h, 0, 0);
    press(&mut h, CA, Key::F);
    assert_eq!(hidden(&h), ["text", "```bash", "# install", "apt x", "```", "more"]);
    let mut h = with("e.md", "# A\na\n## A1\nb\n# B\nc\n");
    go(&mut h, 3, 0);
    press(&mut h, CA, Key::F);
    assert_eq!(hidden(&h), ["b"]);
    let mut h = with("f.md", "- a\n  - b\n- c\n");
    press(&mut h, CA, Key::F);
    assert_eq!(hidden(&h), ["  - b"]);
}
/// Asking for every line whether it is in a block must not read the text again
/// from the top each time.
#[test]
fn b4_guard_a_long_block_is_quick() {
    let mut h = with("g.md", &format!("# T\n```\n{}```\n# B\nlast\n", "# c\nx\n".repeat(10_000)));
    go(&mut h, 20_001, 0);
    let t = Instant::now();
    press(&mut h, CA, Key::F);
    press(&mut h, Modifiers::ALT, Key::Num1);
    assert!(t.elapsed().as_secs() < 6, "folding took {:?}", t.elapsed());
}

// ------------------------------------------------------------------ 5: speed

fn mini(objects: usize) -> String {
    format!("[{}]", vec!["{\"a\":[1,2,{\"b\":\"text\"}],\"c\":null}"; objects].join(","))
}
fn timed(f: impl FnOnce()) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64() * 1000.0
}
/// Longest frame while a file is beautified, and how long making the text takes.
fn beautified(name: &str, t: &str) -> (f64, f64) {
    let make = timed(|| _ = crate::format::run_builtin(crate::format::Builtin::Json, t, "    "));
    let mut h = with(name, t);
    let ctx = h.ctx.clone();
    let r = h.state().doc().revision;
    h.state_mut().run(&ctx, Cmd::BeautifyBuiltin);
    let (mut worst, from) = (0f64, Instant::now());
    while h.state().doc().revision == r {
        assert!(from.elapsed().as_secs() < 40, "test setup: it is never done");
        worst = worst.max(timed(|| h.run_steps(1)));
        std::thread::sleep(Duration::from_millis(2));
    }
    (worst, make)
}
/// The window stands still while the new text is put in. That may take a few
/// times as long as making it, not twenty times.
#[test]
fn b5_beautify_of_a_long_line() {
    let t = mini(60_000);
    let (worst, make) = beautified("a.json", &t);
    assert!(worst < 8.0 * make, "{} KB in one line: making the new text takes {make:.0} ms, but then the window stands still for {worst:.0} ms", t.len() / 1000);
}
fn blocks(n: usize) -> String {
    (0..n).map(|i| format!("f{i} {{\n  x;\n  y;\n}}\n")).collect()
}
fn replaced_with_folds(n: usize, folded: bool) -> f64 {
    let mut h = with(&format!("{n}{folded}.js"), &blocks(n));
    if folded {
        press(&mut h, Modifiers::ALT, Key::Num1);
    }
    let a = h.state_mut();
    a.search.query.text = "}".into();
    a.search.replace = "}\n".into();
    let mut k = 0;
    let t = timed(|| k = search::replace_all(&mut a.search, &mut a.docs[a.active]));
    assert_eq!(k, n, "test setup");
    t
}
/// Eight times as many should take about eight times as long, not sixty-four.
#[test]
fn b5_replace_all_with_folds() {
    let (a, b) = (replaced_with_folds(2_500, true), replaced_with_folds(20_000, true));
    assert!(b < 20.0 * a.max(5.0), "2,500 places with as many folded parts: {a:.0} ms, 20,000: {b:.0} ms, {:.0} times as long", b / a);
}
/// The same with bookmarks.
#[test]
fn b5_related_replace_all_with_bookmarks() {
    let time = |n: usize| {
        let mut d = Document::from_text("a;\n".repeat(n), None, "t".into());
        d.bookmarks = (0..n).collect();
        let mut s = search::SearchState::new(search::Query { text: ";".into(), ..Default::default() }, ";\n".into());
        timed(|| assert_eq!(search::replace_all(&mut s, &mut d), n))
    };
    let (a, b) = (time(6_000), time(48_000));
    assert!(b < 20.0 * a.max(5.0), "6,000 places with as many bookmarks: {a:.0} ms, 48,000: {b:.0} ms, {:.0} times as long", b / a);
}
/// Only for looking at: how the time grows.
#[test]
#[ignore]
fn b5_measure() {
    let row = |what: &str, n: usize, ms: f64| println!("MEASURE {what:<44} {n:>9}  {ms:>9.1} ms");
    println!("MEASURE debug {}", cfg!(debug_assertions));
    for k in [7_500, 30_000, 60_000, 120_000, 240_000] {
        let t = mini(k);
        let new = crate::format::run_builtin(crate::format::Builtin::Json, &t, "    ").unwrap();
        let kb = t.len() / 1000;
        row("json, make (KB)", kb, timed(|| _ = crate::format::run_builtin(crate::format::Builtin::Json, &t, "    ")));
        let mut d = Document::from_text(t.clone(), None, "t".into());
        let n = d.len_chars();
        row("json, as one edit", kb, timed(|| d.transaction(|d| d.replace_range(0, n, &new))));
        d.undo();
        row("json, put in as now", kb, timed(|| d.transaction(|d| ops::swap(d, 0, n, &new))));
        row("json, undo", kb, timed(|| _ = d.undo()));
        row("json, redo", kb, timed(|| _ = d.redo()));
        // Indented otherwise: a change in every line.
        let two = crate::format::run_builtin(crate::format::Builtin::Json, &t, "  ").unwrap();
        let n = d.len_chars();
        row("json, other indentation", kb, timed(|| d.transaction(|d| ops::swap(d, 0, n, &two))));
    }
    for k in [50_000, 200_000, 400_000, 800_000, 1_600_000] {
        for (what, with) in [("replace", "bc"), ("replace, a line break more", "b\n")] {
            let mut d = Document::from_text("a the b c ".repeat(k), None, "t".into());
            let mut s = search::SearchState::new(search::Query { text: "the".into(), ..Default::default() }, with.into());
            row(what, k, timed(|| _ = search::replace_all(&mut s, &mut d)));
            row(&format!("{what}, undo"), k, timed(|| _ = d.undo()));
        }
        // What the rope alone takes, one by one.
        let mut r = ropey::Rope::from_str(&"a the b c ".repeat(k));
        row("only the rope, one by one", k, timed(|| (0..k).rev().for_each(|i| { r.remove(i * 10 + 2..i * 10 + 5); r.insert(i * 10 + 2, "bc"); })));
        let t = "a the b c ".repeat(k);
        row("the whole text at once", k, timed(|| _ = ropey::Rope::from_str(&t.replace("the", "bc"))));
    }
    for k in [2_500, 5_000, 10_000, 20_000, 40_000] {
        row("replace, no folds", k, replaced_with_folds(k, false));
        row("replace, as many folds", k, replaced_with_folds(k, true));
    }
    for k in [6_000, 12_000, 24_000, 48_000] {
        let mut d = Document::from_text("a;\n".repeat(k), None, "t".into());
        d.bookmarks = (0..k).collect();
        let mut s = search::SearchState::new(search::Query { text: ";".into(), ..Default::default() }, ";\n".into());
        row("replace, as many bookmarks", k, timed(|| _ = search::replace_all(&mut s, &mut d)));
    }
}
#[test]
#[ignore]
fn b5_measure_window() {
    for k in [30_000, 60_000, 150_000] {
        let t = mini(k);
        let (worst, make) = beautified(&format!("w{k}.json"), &t);
        println!("MEASURE window, {} KB: make {make:.0} ms, longest frame {worst:.0} ms", t.len() / 1000);
    }
}
/// Many small edits are there so that all stays where it belongs.
#[test]
fn b5_guard_marks_stay_after_a_big_change() {
    let n = 12_000;
    let mut h = with("k.js", &blocks(n));
    bookmark(&mut h, 4 * 9_000 + 1);
    let l = 4 * 10_000;
    go(&mut h, l, 0);
    press(&mut h, CA, Key::F);
    assert_eq!(h.state().doc().folds.at(l), Some(l + 2), "test setup");
    go(&mut h, 4 * 11_000, 3);
    {
        let a = h.state_mut();
        a.search.query.text = "}".into();
        a.search.replace = "}\n".into();
        assert_eq!(search::replace_all(&mut a.search, &mut a.docs[a.active]), n);
    }
    h.run_steps(2);
    let check = |h: &H, by: usize, when: &str| {
        assert_eq!(marks(h), [by * 9_000 + 1], "{when}: bookmark");
        assert_eq!(h.state().doc().folds.at(by * 10_000), Some(by * 10_000 + 2), "{when}: fold");
        assert_eq!(line(h), by * 11_000, "{when}: cursor");
    };
    check(&h, 5, "replaced");
    undo(&mut h);
    assert_eq!(text(&h), blocks(n));
    check(&h, 4, "undone");
}

// ------------------------------------------------------------------ 6, 7: bookmarks and undo

fn lines10() -> String {
    (0..10).map(|i| format!("l{i}\n")).collect()
}
#[test]
fn b6_removed_bookmarks_stay_away() {
    let mut h = with("a.txt", &lines10());
    bookmark(&mut h, 5);
    go(&mut h, 0, 0);
    for s in ["a", "b", "c"] {
        type_str(&mut h, s);
    }
    run(&mut h, Cmd::ClearBookmarks);
    press(&mut h, N, Key::End);
    type_str(&mut h, "z");
    assert!(text(&h).starts_with("abcl0z\n") && marks(&h).is_empty(), "test setup");
    undo(&mut h);
    assert!(text(&h).starts_with("abcl0\n"), "test setup");
    assert_eq!(marks(&h), [0usize; 0], "all bookmarks were removed, and undoing a letter brought them back");
}
#[test]
fn b6_a_bookmark_taken_away() {
    let mut h = with("b.txt", &lines10());
    bookmark(&mut h, 5);
    go(&mut h, 0, 0);
    type_str(&mut h, "a");
    type_str(&mut h, "b");
    go(&mut h, 5, 0);
    press(&mut h, C, Key::F2);
    assert!(marks(&h).is_empty(), "test setup");
    press(&mut h, C, Key::A);
    press(&mut h, N, Key::Delete);
    assert_eq!(text(&h), "", "test setup");
    undo(&mut h);
    assert_eq!(marks(&h), [0usize; 0], "the bookmark was taken away before the text was deleted");
}
#[test]
fn b6_guard_bookmarks_come_back_with_their_lines() {
    let mut h = with("c.txt", &lines10());
    bookmark(&mut h, 5);
    go(&mut h, 0, 0);
    type_str(&mut h, "a");
    type_str(&mut h, "b");
    press(&mut h, C, Key::A);
    press(&mut h, N, Key::Delete);
    undo(&mut h);
    assert_eq!(marks(&h), [5]);
}
#[test]
fn b7_a_bookmark_set_while_typing() {
    let mut h = with("a.txt", &lines10());
    bookmark(&mut h, 5);
    go(&mut h, 0, 0);
    type_str(&mut h, "a");
    type_str(&mut h, "b");
    press(&mut h, C, Key::F2);
    assert_eq!(marks(&h), [0, 5], "test setup");
    type_str(&mut h, "c");
    undo(&mut h);
    assert_eq!(marks(&h), [0, 5], "undoing what was typed took a bookmark away");
}
#[test]
fn b7_a_bookmark_set_while_typing_at_two_cursors() {
    let mut h = with("b.txt", &lines10());
    bookmark(&mut h, 5);
    cursors(&mut h, &[(2, 0), (0, 0)]);
    type_str(&mut h, "a");
    type_str(&mut h, "b");
    press(&mut h, C, Key::F2);
    assert!(marks(&h).len() == 2 && !h.state().doc().extra.is_empty(), "test setup: {:?}", marks(&h));
    let was = marks(&h);
    type_str(&mut h, "c");
    undo(&mut h);
    assert_eq!(marks(&h), was, "undoing what was typed at two cursors took a bookmark away");
}
#[test]
fn b7_bookmarks_removed_while_typing() {
    let mut h = with("c.txt", &lines10());
    bookmark(&mut h, 5);
    go(&mut h, 0, 0);
    type_str(&mut h, "a");
    run(&mut h, Cmd::ClearBookmarks);
    type_str(&mut h, "b");
    undo(&mut h);
    assert_eq!(marks(&h), [0usize; 0], "undoing what was typed brought removed bookmarks back");
}
#[test]
fn b7_guard_a_word_is_one_step() {
    let mut h = with("d.txt", &lines10());
    bookmark(&mut h, 5);
    go(&mut h, 0, 0);
    for s in ["a", "b", "c"] {
        type_str(&mut h, s);
    }
    undo(&mut h);
    assert_eq!((text(&h), marks(&h)), (lines10(), vec![5]));
}

// ------------------------------------------------------------------ 8: bold words at both ends

/// What a reader sees of it, and its HTML.
fn page(t: &str) -> (String, String) {
    let mut seen = String::new();
    for e in pulldown_cmark::Parser::new(t) {
        if let pulldown_cmark::Event::Text(s) = e {
            seen += &s;
        }
    }
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, pulldown_cmark::Parser::new(t));
    (seen, html)
}
/// Everything selected, then the command; nobody may see a star.
fn no_stars(cases: &[(Cmd, &str)]) {
    let mut bad = String::new();
    for (i, (c, t)) in cases.iter().enumerate() {
        let mut h = with(&format!("s{i}.md"), t);
        let n = t.trim_end().chars().count();
        select(&mut h, 0, n);
        run(&mut h, *c);
        let got = text(&h);
        run(&mut h, *c);
        let (seen, html) = page(&got);
        println!("{t:?} -> {got:?} {html:?} -> {:?}", text(&h));
        if seen.contains('*') {
            bad += &format!("\n{c:?}: {t:?} became {got:?}, which reads {seen:?}");
        }
    }
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b8_bold_and_italic_words_at_both_ends() {
    no_stars(&[(Cmd::MdBold, "**a1** and **b1**\n"), (Cmd::MdItalic, "*a1* and *b1*\n")]);
}
#[test]
fn b8_in_several_lines() {
    no_stars(&[(Cmd::MdBold, "**a1** and **b1**\n\n**c1**\n")]);
}
/// The other half of the report: this reads as it should already.
#[test]
fn b8_guard_a_bold_word_at_one_end() {
    no_stars(&[(Cmd::MdBold, "**a1** and b1\n"), (Cmd::MdBold, "x **a1** y\n"), (Cmd::MdBold, "a1 and **b1**\n")]);
}
#[test]
fn b8_guard_one_bold_part() {
    for (i, (c, from, to)) in [
        (Cmd::MdBold, "**a1 and b1**", "a1 and b1"),
        (Cmd::MdBold, "**a *b* c**", "a *b* c"),
        (Cmd::MdItalic, "***a1***", "**a1**"),
        (Cmd::MdItalic, "*a **b** c*", "a **b** c"),
        (Cmd::MdBold, "***a***", "*a*"),
    ].into_iter().enumerate() {
        let mut h = with(&format!("g{i}.md"), from);
        select(&mut h, 0, from.len());
        run(&mut h, c);
        assert_eq!(text(&h), to, "{c:?} of {from:?}");
    }
}

// ------------------------------------------------------------------ 9: sorting, and the other side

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
fn b9_sorting_leaves_the_other_side_where_it_is() {
    let t: String = (0..200).map(|i| format!("x {i:03}\n")).collect();
    let mut bad = String::new();
    for c in [Cmd::Reverse, Cmd::SortDesc] {
        let mut h = both_sides(&format!("{c:?}.txt"), &t);
        run(&mut h, c);
        press(&mut h, N, Key::F8);
        let l = line(&h);
        // The same line, or the same text.
        if l != 150 && line_text(&h, l) != "x 150" {
            let first = h.state().doc().scroll_line;
            type_str(&mut h, "Q");
            bad += &format!("\n{c:?}: the cursor went from line 151 to {}, the view shows from line {} on; the next letter went to line {:?}", l + 1, first + 1, text(&h).lines().position(|l| l.contains('Q')).map(|l| l + 1));
        }
    }
    assert!(bad.is_empty(), "{bad}");
}
/// Undone and done again it stays there too.
#[test]
fn b9_undoing_a_sort_leaves_the_other_side_where_it_is() {
    let t: String = (0..200).map(|i| format!("x {i:03}\n")).collect();
    let mut h = both_sides("u.txt", &t);
    run(&mut h, Cmd::Reverse);
    let n = h.state().doc().line_start(150) + 2;
    let v = h.state_mut().doc_mut().other_view.as_mut().expect("test setup");
    (v.cursor, v.anchor) = (n, n);
    undo(&mut h);
    assert_eq!(text(&h), t, "test setup");
    press(&mut h, N, Key::F8);
    let l = line(&h);
    assert!(l == 150 || line_text(&h, l) == "x 049", "undoing a sort moved the cursor of the other side from line 151 to {}", l + 1);
}
/// Only a part sorted that the other side is not in.
#[test]
fn b9_guard_sorting_another_part() {
    let t: String = (0..200).map(|i| format!("x {i:03}\n")).collect();
    let mut h = both_sides("p.txt", &t);
    let b = h.state().doc().line_end(9);
    select(&mut h, 0, b);
    run(&mut h, Cmd::Reverse);
    assert_eq!(line_text(&h, 0), "x 009", "test setup");
    press(&mut h, N, Key::F8);
    assert_eq!((line(&h), line_text(&h, line(&h))), (150, "x 150".into()));
}

// ------------------------------------------------------------------ 10: whole lines with several cursors

const WORDS: &str = "one 1\ntwo 2\nsix 3\nten 4\n";
#[test]
fn b10_cut_and_paste_of_lines() {
    let mut h = with("a.txt", WORDS);
    cursors(&mut h, &[(0, 1), (2, 1)]);
    let clip = clipboard(&mut h, |h| h.event(egui::Event::Cut)).expect("test setup");
    assert_eq!((text(&h).as_str(), clip.as_str()), ("two 2\nten 4\n", "one 1\nsix 3\n"), "test setup");
    event(&mut h, egui::Event::Paste(clip));
    assert_eq!(text(&h), WORDS, "two lines were cut and pasted at once: the text should be as before");
}
#[test]
fn b10_copy_and_paste_of_lines() {
    let mut h = with("b.txt", WORDS);
    cursors(&mut h, &[(0, 0), (2, 0)]);
    let clip = clipboard(&mut h, |h| h.event(egui::Event::Copy)).expect("test setup");
    event(&mut h, egui::Event::Paste(clip));
    assert_eq!(text(&h), "one 1\none 1\ntwo 2\nsix 3\nsix 3\nten 4\n", "two lines were copied and pasted before themselves");
}
#[test]
fn b10_guard_other_pastes() {
    // One cursor.
    let mut h = with("c.txt", WORDS);
    go(&mut h, 1, 1);
    let clip = clipboard(&mut h, |h| h.event(egui::Event::Cut)).unwrap();
    event(&mut h, egui::Event::Paste(clip));
    assert_eq!(text(&h), WORDS);
    // Words, one for each cursor.
    select_words(&mut h, &["one", "six"], 1);
    let clip = clipboard(&mut h, |h| h.event(egui::Event::Cut)).unwrap();
    assert_eq!(text(&h), " 1\ntwo 2\n 3\nten 4\n", "test setup");
    event(&mut h, egui::Event::Paste(clip));
    assert_eq!(text(&h), WORDS);
    // From another program, with a line break at the end.
    cursors(&mut h, &[(0, 0), (2, 0)]);
    event(&mut h, egui::Event::Paste("a \nb \n".into()));
    assert_eq!(text(&h), "a one 1\ntwo 2\nb six 3\nten 4\n");
    // Whole lines at one cursor elsewhere.
    let mut h = with("d.txt", WORDS);
    cursors(&mut h, &[(0, 1), (2, 1)]);
    let clip = clipboard(&mut h, |h| h.event(egui::Event::Copy)).unwrap();
    go(&mut h, 3, 0);
    event(&mut h, egui::Event::Paste(clip));
    assert_eq!(text(&h), "one 1\ntwo 2\nsix 3\none 1\nsix 3\nten 4\n");
}

// ------------------------------------------------------------------ 11: Shift+Delete

/// One event, so that nothing is drawn between the key and the look at the clipboard.
fn shift_delete(h: &mut H) {
    h.event(egui::Event::Key { key: Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: S });
}
#[test]
fn b11_shift_delete_with_the_main_cursor_elsewhere() {
    let mut bad = String::new();
    for main in [0, 1] {
        let mut h = with(&format!("{main}.txt"), WORDS);
        carets(&mut h, vec![(0, 3), (14, 14)], main);
        let clip = clipboard(&mut h, shift_delete);
        if clip.as_deref() != Some("one") || text(&h) != " 1\ntwo 2\nsix 3\nten 4\n" {
            bad += &format!("\nthe main cursor {}: the clipboard got {clip:?}, the text is {:?}", ["with the selection", "without a selection"][main], text(&h));
        }
    }
    assert!(bad.is_empty(), "“one” was selected, and Shift+Delete should cut it:{bad}");
}
/// Nothing selected anywhere: it does nothing, as with one cursor.
#[test]
fn b11_guard_nothing_selected() {
    let mut h = with("g.txt", WORDS);
    cursors(&mut h, &[(0, 0), (2, 0)]);
    let clip = clipboard(&mut h, shift_delete);
    assert_eq!((text(&h).as_str(), clip), (WORDS, None));
}
