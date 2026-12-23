//! Proofs for round 3, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, S, beautify, comments_are_right, damaged, file, open, run, set_cursor, settle, with_cursor, with_settings};
use super::ui_tests::{press, text, type_str};
use super::*;
use egui_kittest::kittest::Queryable;

// ------------------------------------------------------------------ 1: settings saved in a tab

/// View > Open Settings File, replace what is in it, save.
fn save_as_settings(h: &mut H, json: &str) {
    run(h, Cmd::OpenSettings);
    let d = h.state_mut().doc_mut();
    d.select(0, d.len_chars());
    d.insert_block(json);
    run(h, Cmd::Save);
}
/// The settings in use after saving those, before anything is painted with them.
fn used(json: &str) -> Settings {
    let (mut h, _) = with_settings("{}", vec![]);
    run(&mut h, Cmd::OpenSettings);
    let d = h.state_mut().doc_mut();
    d.select(0, d.len_chars());
    d.insert_block(json);
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, Cmd::Save);
    assert!(!h.state().doc().is_dirty(), "test setup: not saved");
    h.state().settings.clone()
}

#[test]
fn o1_settings_saved_in_a_tab_are_limited() {
    let (mut h, _) = with_settings("{}", vec![]);
    save_as_settings(&mut h, r#"{"editor": {"tab_width": 100000, "font_size": 5000}}"#);
    let e = &h.state().settings.editor;
    assert!((1..=1000).contains(&e.tab_width) && (1.0..=500.0).contains(&e.font_size), "tab {}, font {}", e.tab_width, e.font_size);
}

#[test]
fn o1_every_number_is_limited() {
    let s = used(r#"{"ui_font_size": 9000, "editor": {"tab_width": 4000000000, "line_height": 100000}}"#);
    assert!(s.ui_font_size <= 500.0 && s.editor.tab_width <= 1000 && s.editor.line_height <= 50.0, "{}", s.to_json());
    let s = used(r#"{"ui_font_size": 0, "editor": {"tab_width": 0, "font_size": -5, "line_height": 0}}"#);
    let e = &s.editor;
    assert!(s.ui_font_size >= 1.0 && e.tab_width >= 1 && e.font_size >= 1.0 && e.line_height >= 0.1, "{}", s.to_json());
    // Too big for the type: infinite.
    let s = used(r#"{"ui_font_size": 1e99, "editor": {"font_size": 1e99, "line_height": 1e99}}"#);
    assert!(s.ui_font_size <= 500.0 && s.editor.font_size <= 500.0 && s.editor.line_height <= 50.0, "{}", s.to_json());
}

#[test]
fn o1_guard_ordinary_settings_are_applied_at_once() {
    let (mut h, f) = with_settings("{}", vec![]);
    let json = r#"{"ui_font_size": 15, "mine": 1, "editor": {"tab_width": 8, "font_size": 20.5, "line_height": 1.5}}"#;
    save_as_settings(&mut h, json);
    let s = h.state().settings.clone();
    assert_eq!((s.ui_font_size, s.editor.tab_width, s.editor.font_size, s.editor.line_height), (15.0, 8, 20.5, 1.5));
    assert_eq!(std::fs::read_to_string(&f).unwrap(), json, "the file is the user's");
    // A mistake in the file changes nothing.
    save_as_settings(&mut h, r#"{"editor": {"tab_width": 3,}}"#);
    assert_eq!(h.state().settings.editor.tab_width, 8);
    // And a later change of a setting keeps the rest of the file.
    save_as_settings(&mut h, json);
    let wrap = h.state().settings.editor.word_wrap;
    run(&mut h, Cmd::WordWrap);
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
    assert_eq!((&v["mine"], &v["editor"]["tab_width"], &v["editor"]["word_wrap"]), (&1.into(), &8.into(), &(!wrap).into()));
}

// ------------------------------------------------------------------ 2: the cursor after Beautify

fn tidy(name: &str, t: &str) -> String {
    with_cursor(name, t, |h| run(h, Cmd::BeautifyBuiltin))
}

#[test]
fn o2_beautify_in_the_indentation_stays_on_the_line() {
    assert_eq!(tidy("a.py", "def a():  \n|    b\n"), "def a():\n|    b\n");
    assert_eq!(tidy("b.py", "def a():  \n  |  b\n"), "def a():\n  |  b\n");
}

#[test]
fn o2_beautify_on_a_blank_line_stays_there() {
    assert_eq!(tidy("a.py", "a = 1  \n|\nb = 2\n"), "a = 1\n|\nb = 2\n");
    // Some of these go: another one, or the line below them, will do.
    let t = tidy("b.py", "a = 1\n\n\n|\n\n\nb = 2\n");
    assert!(t.lines().any(|l| l == "|" || l == "|b = 2"), "{t:?}");
}

/// Where the cursor is after typing a line and Enter.
#[test]
fn o2_beautify_at_the_end_of_the_text_stays_there() {
    assert_eq!(tidy("a.py", "a = 1  \nb = 2\n|"), "a = 1\nb = 2\n|");
    assert_eq!(tidy("a.rs", "fn main() {\n  a();\n}\n|"), "fn main() {\n    a();\n}\n|");
}

#[test]
fn o2_beautify_that_moves_the_line_stays_in_its_indentation() {
    for (name, t, line) in [
        ("a.rs", "fn main() {\n|  let a = 1;\n}\n", "let a = 1;"),
        ("a.json", "{\n  \"a\": 1,\n|  \"b\":2\n}\n", "\"b\": 2"),
        ("a.css", "a {\n|  color: red;\n}\n", "color: red;"),
    ] {
        let out = tidy(name, t);
        let l = out.lines().find(|l| l.contains('|')).expect("test setup");
        // In front of the text of its own line.
        assert!(l.split_once('|').is_some_and(|(a, _)| a.trim().is_empty()) && l.contains(line), "{name}: {out:?}");
    }
}

/// The same between two words: the line did not change there.
#[test]
fn o2_related_beautify_between_spaces_stays_there() {
    assert_eq!(tidy("a.py", "a = 1  \nb = 2  |  # two\n"), "a = 1\nb = 2  |  # two\n");
}

#[test]
fn o2_guard_beautify_keeps_the_cursor_at_its_text() {
    for (name, t, want) in [
        ("a.py", "de|f a():  \n    b\n", "de|f a():\n    b\n"),
        ("b.py", "def a():  \n    |b\n", "def a():\n    |b\n"),
        ("c.py", "|a = 1  \nb = 2\n", "|a = 1\nb = 2\n"),
        ("d.py", "a = 1  \nb = 2|", "a = 1\nb = 2|\n"),
        // In or before the spaces that go.
        ("e.py", "a = 1 | \nb = 2\n", "a = 1|\nb = 2\n"),
        ("f.py", "a = 1|  \nb = 2\n", "a = 1|\nb = 2\n"),
        // Lines above it go.
        ("g.py", "a = 1\n\n\n\n\n\nb = |2\nc\nd\ne\n", "a = 1\n\n\nb = |2\nc\nd\ne\n"),
        ("a.rs", "fn main() {\n  let a = |1;\n}\n", "fn main() {\n    let a = |1;\n}\n"),
        ("b.rs", "fn main() {\n  |let a = 1;\n}\n", "fn main() {\n    |let a = 1;\n}\n"),
    ] {
        assert_eq!(tidy(name, t), want, "{t:?}");
    }
}

// ------------------------------------------------------------------ 3: the cursor after Redo

fn state(h: &H) -> (String, usize, usize) {
    let d = h.state().doc();
    (text(h), d.anchor, d.cursor)
}
/// Runs commands on `t`, with what is between the first and last `|` selected,
/// then Undo and Redo. Lists those after which it is not as before.
fn redo_is_wrong(cases: &[(&str, &str, Cmd)]) -> Vec<String> {
    let mut bad = Vec::new();
    for (i, (name, t, cmd)) in cases.iter().enumerate() {
        let plain = t.replace('|', "");
        let a = t[..t.find('|').expect("test setup")].chars().count();
        let b = t[..t.rfind('|').unwrap()].chars().filter(|c| *c != '|').count();
        let mut h = open(vec![file(&format!("o3-{i}"), name, &plain)]);
        h.state_mut().doc_mut().select(a, b);
        h.run_steps(1);
        let before = state(&h);
        run(&mut h, *cmd);
        let after = state(&h);
        assert_ne!(after.0, before.0, "test setup: {cmd:?} does nothing");
        for round in 0..2 {
            run(&mut h, Cmd::Undo);
            if state(&h) != before {
                bad.push(format!("{cmd:?}, undo {round}: {:?}, not {before:?}", state(&h)));
            }
            run(&mut h, Cmd::Redo);
            if state(&h) != after {
                bad.push(format!("{cmd:?}, redo {round}: {:?}, not {after:?}", state(&h)));
            }
        }
    }
    bad
}

#[test]
fn o3_redo_puts_the_cursor_back() {
    let bad = redo_is_wrong(&[
        ("a.txt", "    foo|\nbar", Cmd::Outdent),
        ("a.txt", "fo|o\nbar", Cmd::Indent),
        ("a.py", "fo|o\nbar", Cmd::ToggleComment),
        ("a.css", "a { }\nb |{ }\n", Cmd::ToggleComment),
        ("a.txt", "a   \nfoo|\nbar", Cmd::TrimTrailing),
        ("a.txt", "a|\nb\nc", Cmd::MoveDown),
        ("a.txt", "a|b\ncd", Cmd::Duplicate),
        ("a.txt", "ab\nc|d\nef", Cmd::DeleteLine),
        ("a.txt", "a|b\ncd\nef", Cmd::JoinLines),
        ("a.txt", "\ta\nb|\nc", Cmd::TabsToSpaces),
    ]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn o3_redo_after_beautify() {
    let bad = redo_is_wrong(&[("a.py", "a = 1  \nb = |2\nc = 3\n", Cmd::BeautifyBuiltin)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The next key replaces what is selected, so that must be the right text.
#[test]
fn o3_redo_puts_the_selection_back() {
    let bad = redo_is_wrong(&[
        ("a.txt", "|    foo\n    bar|\nbaz\nqux", Cmd::Outdent),
        ("a.txt", "|foo\nbar|\nbaz\nqux", Cmd::Indent),
        ("a.py", "|foo\nbar|\nbaz\nqux", Cmd::ToggleComment),
        ("a.txt", "a\n|b\nc|\nd", Cmd::MoveUp),
        ("a.txt", "a|b|c\nd", Cmd::Duplicate),
        ("a.txt", "|a\n\nb|\nccccc", Cmd::RemoveEmpty),
        ("a.txt", "|straße| abc", Cmd::Upper),
    ]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn o3_redo_after_replace_all() {
    let mut h = open(vec![file("o3r", "a.txt", "xx yy\nfoo\nbar")]);
    set_cursor(&mut h, 9);
    let app = h.state_mut();
    app.search.query.text = "xx".into();
    app.search.replace = "a long one".into();
    assert_eq!(crate::search::replace_all(&mut app.search, &mut app.docs[0]), 1);
    let after = state(&h);
    run(&mut h, Cmd::Undo);
    run(&mut h, Cmd::Redo);
    assert_eq!(state(&h), after);
}

/// A key that deletes nothing must not change the last undo step either.
#[test]
fn o3_related_a_delete_key_that_does_nothing() {
    for (key, at) in [(Key::Backspace, 0), (Key::Delete, 9)] {
        let mut h = open(vec![file("o3d", "a.txt", "one\ntwo")]);
        set_cursor(&mut h, 3);
        type_str(&mut h, "XY");
        let after = state(&h);
        set_cursor(&mut h, at);
        press(&mut h, N, key);
        assert_eq!(text(&h), "oneXY\ntwo", "test setup");
        run(&mut h, Cmd::Undo);
        run(&mut h, Cmd::Redo);
        assert_eq!(state(&h), after, "{key:?}");
    }
}

/// Looking elsewhere before Undo does not change where Redo goes.
#[test]
fn o3_guard_a_click_later_is_not_part_of_the_step() {
    let mut h = open(vec![file("o3g", "a.txt", "foo bar\nbaz")]);
    set_cursor(&mut h, 1);
    run(&mut h, Cmd::Upper);
    let after = state(&h);
    assert_eq!(after, ("FOO bar\nbaz".into(), 1, 1), "test setup");
    set_cursor(&mut h, 10);
    run(&mut h, Cmd::Undo);
    assert_eq!(state(&h), ("foo bar\nbaz".into(), 1, 1));
    set_cursor(&mut h, 10);
    run(&mut h, Cmd::Redo);
    assert_eq!(state(&h), after);
}

#[test]
fn o3_guard_typing_is_still_undone_in_groups() {
    let mut h = open(vec![file("o3t", "a.txt", "    x\ny")]);
    set_cursor(&mut h, 5);
    let mut seen = vec![state(&h)];
    for t in ["a", "b", "c"] {
        h.state_mut().doc_mut().type_text(t); // at once: one step
    }
    seen.push(state(&h));
    // A step of its own, although the cursor is where typing stopped.
    set_cursor(&mut h, 8);
    h.state_mut().doc_mut().type_text("d");
    seen.push(state(&h));
    // An operation is not joined with the typing before and after it.
    run(&mut h, Cmd::Upper);
    let upper = state(&h);
    h.state_mut().doc_mut().type_text("e");
    let last = state(&h);
    assert_eq!((upper.0.as_str(), last.0.as_str()), ("    XABCD\ny", "    XABCDe\ny"), "test setup");
    seen.extend([upper, last]);
    for want in seen.iter().rev().skip(1) {
        run(&mut h, Cmd::Undo);
        assert_eq!(&state(&h), want);
    }
    assert!(!h.state().doc().can_undo());
    for want in &seen[1..] {
        run(&mut h, Cmd::Redo);
        assert_eq!(&state(&h), want);
    }
    assert!(!h.state().doc().can_redo());
}

// ------------------------------------------------------------------ 4, 7: comments, fences, indented code

#[test]
fn o4_a_fence_inside_a_comment_ends_with_it() {
    comments_are_right(&[
        "%%\n```\n%%\n\nshown %%hidden%% end\n",
        "%%\n~~~ a\n%%\n\nshown %%hidden%% end\n",
        "%%\n```\n%%\n\n%%\nhidden\n%%\n\nshown\n",
        // The next real fence is a start, not the end of that one.
        "%%\n```\n%%\n\n```\n%%shown%%\n```\n\ntext %%hidden%% end\n",
    ]);
}

/// The other syntax that is rewritten before Markdown is parsed.
#[test]
fn o4_boxes_notes_and_formulas_after_such_a_comment() {
    let page = |t: &str| format!("{:?}", crate::mddom::parse(t));
    for t in [":::note\nshown\n:::\n", "a^[shown] b\n", "\\[\nx^2\n\\]\n"] {
        assert_eq!(page(&format!("%%\n```\n%%\n\n{t}")), page(&format!("%%\nabc\n%%\n\n{t}")), "{t:?}");
    }
}

/// The same with an HTML comment that is only open inside of a comment.
#[test]
fn o4_related_html_inside_a_comment() {
    comments_are_right(&["%%\n<!--\n%%\n\n```\n%%shown%%\n```\n\ntext %%hidden%% end\n"]);
}

#[test]
fn o4_guard_comments_and_fences() {
    comments_are_right(&[
        "```\n%%shown%%\n```\n\ntext %%hidden%% end\n",
        "```\n%%\nshown\n%%\n```\n\ntext %%hidden%% end\n",
        "%%\n```\nhidden\n```\n%%\n\nshown %%hidden%% end\n",
        // One mark inside code does not start a comment.
        "```\n%%\n```\n\nshown\n\n%%\nhidden\n%%\n",
        // Never closed: not a comment.
        "text\n\n%%\n\nshown\n",
        "~~~\n```\n%%shown%%\n~~~\n\ntext %%hidden%% end\n",
    ]);
}

#[test]
fn o7_indented_code_keeps_its_percent_signs() {
    let page = |t: &str| crate::mddom::text_of(&crate::mddom::parse(t));
    let p = page("text\n\n    %% Load\n    shown = 1\n    %% Plot\n\nend\n");
    assert!(p.contains("%% Load\nshown = 1\n%% Plot"), "{p:?}");
    let p = page("text\n\n\t%%one%%\n\ttwo\n\nend\n");
    assert!(p.contains("%%one%%\ntwo"), "{p:?}");
}

/// Boxes and formulas are looked for before the indentation, too.
#[test]
fn o7_related_other_signs_in_indented_code() {
    let page = |t: &str| crate::mddom::text_of(&crate::mddom::parse(t));
    let p = page("text\n\n    :::note\n    shown\n    :::\n\nend\n");
    assert!(p.contains(":::note\nshown\n:::"), "{p:?}");
    let p = page("text\n\n    \\[\n    x\n    \\]\n\nend\n");
    assert!(p.contains("\\[\nx\n\\]"), "{p:?}");
}

/// The other way round: four spaces or a tab in a list are not code.
#[test]
fn o7_related_comments_behind_text_in_nested_lists() {
    comments_are_right(&["- a\n    - shown %%hidden%% b\n", "- a\n\t- shown %%hidden%% b\n", "1. a\n\n    shown %%hidden%% b\n"]);
}

#[test]
fn o7_guard_indented_comments_that_are_not_code() {
    comments_are_right(&[
        "- a\n\n    %%hidden%%\n\n    shown\n",
        "- a\n    - b\n\n        %%hidden%%\n\n    shown\n",
        "1. a\n\n    %%\n    hidden\n    %%\n\n    shown\n",
        "- a\n\t%%hidden%%\n- shown\n",
        // Goes on with the paragraph.
        "text\n    %%hidden%%\nshown\n",
        // Code inside of a comment is hidden with it.
        "%%\n\n    hidden\n\n%%\n\nshown\n",
        "%%\nhidden\n    %%\n\nshown\n",
    ]);
}

// ------------------------------------------------------------------ 5, 6: strings over several lines

const BODY: &str = "\nx  \n\n\n\n\n  y\n";

#[test]
fn o5_a_backslash_at_the_end_of_a_raw_string() {
    let a = format!("val a = \"\"\"C:\\\"\"\"\nval b = \"\"\"{BODY}\"\"\"\n");
    let b = format!("val a = raw\"\"\"\\d\\\"\"\" // c\nval b = \"\"\"{BODY}\"\"\"\n");
    let c = format!("let a = #\"\"\"C:\\\"\"\"#\nlet b = \"\"\"{BODY}\"\"\"\n");
    let bad = damaged(&[("Scala", &a, BODY), ("Scala", &b, BODY), ("Swift", &c, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Something else that swaps inside and outside: only line comments are known.
#[test]
fn o5_related_triple_quotes_in_a_block_comment() {
    let s = format!("\"\"\"{BODY}\"\"\"\n");
    let a = format!("/* never use \"\"\" here */\nval b = {s}");
    let b = format!("/**\n * Not in \"\"\" quotes.\n */\nval b = {s}");
    let bad = damaged(&[("Scala", &a, BODY), ("Scala", &b, BODY), ("Swift", &a, BODY), ("Groovy", &b, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// In Scala the last three quotes end the string; those before them are text.
#[test]
fn o5_related_quotes_right_before_the_end() {
    let a = format!("val a = \"\"\"say \"hi\"\"\"\" + \"\"\"x\"\"\"\nval b = \"\"\"{BODY}\"\"\"\n");
    let bad = damaged(&[("Scala", &a, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Everywhere else a backslash does escape the quote behind it.
#[test]
fn o5_guard_escaped_quotes() {
    let q = "\"\"\"";
    let inner = |l: &str| format!("{l}{q}{BODY}\\{q} still inside{BODY}{q}\n");
    let (py, swift, groovy) = (inner("x = "), inner("let x = "), inner("def x = "));
    let short = format!("a = \"say \\\"hi\\\" \\\\\"\nb = '\\''\nx = {q}{BODY}{q}\n");
    let raw = format!("a = r'\\''\nx = r{q}{BODY}\\{q}{BODY}{q}\n");
    let bad = damaged(&[
        ("Python", &py, &py[4..]),
        ("Swift", &swift, &swift[8..]),
        ("Groovy", &groovy, &groovy[8..]),
        ("Python", &short, BODY),
        ("Scala", &short, BODY),
        ("Python", &raw, &raw[raw.find("x =").unwrap()..]),
    ]);
    assert!(bad.is_empty(), "{bad:#?}");
    // Behind the end of a string the clean-up goes on.
    for lang in ["Python", "Scala", "Swift", "Groovy"] {
        let t = format!("a = {q}x  \n{q}\nb = \"\\\"\"  \n\n\n\n\nc  \n");
        assert_eq!(beautify(lang, &t).as_deref(), Ok(format!("a = {q}x  \n{q}\nb = \"\\\"\"\n\n\nc\n").as_str()), "{lang}");
    }
}

#[test]
fn o6_nix_strings() {
    let a = format!("{{\n  script = ''{BODY}  '';\n}}\n");
    let b = format!("{{\n  a = ''one'';\n  script = ''\n    echo ''${{x}} '''q'''{BODY}  '';\n}}\n");
    let bad = damaged(&[("Nix", &a, BODY), ("Nix", &b, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn o6_cmake_brackets() {
    let a = format!("file(WRITE a.txt [[{BODY}]])\n");
    let b = format!("file(WRITE a.txt [==[{BODY}]] {BODY}]==])\n");
    let bad = damaged(&[("CMake", &a, BODY), ("CMake", &b, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn o6_jsonnet_text_blocks() {
    let a = format!("{{\n  a: |||{}  |||,\n}}\n", BODY);
    let bad = damaged(&[("jsonnet", &a, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Each line of these is a string to its very end.
#[test]
fn o6_zig_string_lines() {
    let t = "const a =\n    \\\\one  \n    \\\\two\\  \n;\n";
    let bad = damaged(&[("Zig", t, "one  \n    \\\\two\\  \n")]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn o6_ocaml_and_haskell_quotations() {
    let a = format!("let a = {{|{BODY}|}}\n");
    let b = format!("let a = {{sql|{BODY}|sql}}\n");
    let c = format!("a = [r|{BODY}|]\n");
    let bad = damaged(&[("OCaml", &a, BODY), ("OCaml", &b, BODY), ("Haskell", &c, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn o6_ruby_and_elixir_percent_and_sigil_strings() {
    let a = format!("a = %q({BODY})\n");
    let b = format!("a = %({BODY})\n");
    let c = format!("a = ~s({BODY})\n");
    let bad = damaged(&[("Ruby", &a, BODY), ("Ruby", &b, BODY), ("Elixir", &c, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// What is not such a string is still cleaned up, to the end of the file.
#[test]
fn o6_guard_ordinary_code_is_still_cleaned_up() {
    for (lang, line) in [
        ("Nix", "  a = ''one''; b = \"two\"; c = [ [ 1 ] ];"),
        ("CMake", "set(a [[one]] ${b} \"[c]\")"),
        ("CMake", "if(a MATCHES \"[[:space:]]\")"),
        ("jsonnet", "{ a: 'one' + \"two\", b: x || y }"),
        ("Zig", "const a = b; // \"c\" d"),
        ("OCaml", "let f = function {a; b} -> [|1; 2|] | _ -> {|x|}"),
        ("Haskell", "a = [x | x <- b, c || d] ++ [r|e|]"),
        ("Ruby", "a = b % (c + 1); d = %q(e); f = 5 %(2)"),
        ("Elixir", "a = ~s(b) <> \"c\"; d = ~r/e/"),
        ("Bourne Again Shell (bash)", "x=''; if [[ -z $x ]]; then y=${x%(a)}; fi"),
        ("SQL", "select 'it''s', '' from a;"),
    ] {
        let t = format!("{line}  \n\n\n\n\n{line}  \n");
        assert_eq!(beautify(lang, &t).as_deref(), Ok(format!("{line}\n\n\n{line}\n").as_str()), "{lang}");
    }
}

// ------------------------------------------------------------------ 8: Cancel stops closing

/// Two changed tabs; those named in `elsewhere` were changed by another program, too.
fn two_changed(folder: &str, settings: &str, elsewhere: &[&str]) -> (H, [PathBuf; 2]) {
    let f = ["a.txt", "b.txt"].map(|n| file(folder, n, "old\n"));
    let (mut h, _) = with_settings(settings, f.to_vec());
    for i in 0..2 {
        h.state_mut().active = i;
        h.run_steps(1);
        type_str(&mut h, "my ");
    }
    for n in elsewhere {
        file(folder, n, "written by another program\n");
    }
    assert!(h.state().docs.iter().all(|d| d.rope == "my old\n" && d.is_dirty()), "test setup");
    (h, f)
}
/// Closing was called off: no more questions, and no tab is gone.
fn called_off(h: &mut H) {
    h.run_steps(5);
    let s = h.state();
    let asked = s.confirm_close.and_then(|id| s.index_of(id)).map(|i| s.docs[i].title());
    assert_eq!((asked, s.asks.len(), s.docs.len()), (None, 0, 2), "still closing");
    assert!(!s.quit_after_queue && !s.quitting);
    assert!(s.docs.iter().all(|d| d.is_dirty()));
    // The next try starts from the beginning.
    run(h, Cmd::Close);
    assert!(h.state().confirm_close.is_some(), "Close does nothing any more");
}
fn wait_for(h: &mut H, what: &str, f: impl Fn(&App) -> bool) {
    for _ in 0..200 {
        if f(h.state()) {
            return;
        }
        settle(h, 40);
    }
    panic!("test setup: {what}");
}

#[test]
fn o8_cancel_at_changed_on_disk_stops_close_all() {
    let (mut h, f) = two_changed("o8a", "{}", &["a.txt", "b.txt"]);
    run(&mut h, Cmd::CloseAll);
    press(&mut h, N, Key::Enter); // Save
    assert!(matches!(h.state().asks[..], [Ask::Overwrite { .. }]), "test setup");
    press(&mut h, N, Key::Escape);
    called_off(&mut h);
    assert!(f.iter().all(|f| std::fs::read_to_string(f).unwrap() == "written by another program\n"));
}

#[test]
fn o8_cancel_at_changed_on_disk_stops_quitting() {
    let (mut h, _) = two_changed("o8b", r#"{"restore_session": false}"#, &["a.txt", "b.txt"]);
    let ctx = h.ctx.clone();
    h.state_mut().close_window(&ctx);
    h.run_steps(3);
    press(&mut h, N, Key::Enter);
    assert!(matches!(h.state().asks[..], [Ask::Overwrite { .. }]), "test setup");
    h.get_by_label("Cancel").click();
    called_off(&mut h);
}

/// Untitled tabs: Save, and then Cancel in the Save As dialog (its stand-in does that at once).
#[test]
fn o8_cancel_in_the_save_dialog_stops_close_all() {
    let mut h = open(vec![]);
    type_str(&mut h, "one");
    run(&mut h, Cmd::New);
    type_str(&mut h, "two");
    run(&mut h, Cmd::CloseAll);
    let id = h.state().confirm_close.expect("test setup");
    h.key_press(Key::Enter);
    h.run_steps(1);
    assert!(h.state().confirm_close != Some(id), "test setup");
    wait_for(&mut h, "the dialog stays open", |a| !a.save_dialog);
    called_off(&mut h);
}

/// The same if the file cannot be saved: Notepad++ stops there, too.
#[test]
fn o8_related_a_failed_save_stops_close_all() {
    let (mut h, _) = two_changed("o8d", "{}", &[]);
    for i in 0..2 {
        h.state_mut().docs[i].encoding = encoding_rs::WINDOWS_1252;
        h.state_mut().active = i;
        type_str(&mut h, "漢"); // not in that encoding
    }
    run(&mut h, Cmd::CloseAll);
    press(&mut h, N, Key::Enter);
    called_off(&mut h);
}

#[test]
fn o8_guard_cancel_in_the_ordinary_question() {
    let (mut h, _) = two_changed("o8e", "{}", &[]);
    run(&mut h, Cmd::CloseAll);
    assert!(h.state().confirm_close.is_some(), "test setup");
    press(&mut h, N, Key::Escape);
    called_off(&mut h);
}

#[test]
fn o8_guard_close_all_goes_through() {
    let (mut h, f) = two_changed("o8f", "{}", &["b.txt"]);
    run(&mut h, Cmd::CloseAll);
    press(&mut h, N, Key::Enter);
    h.get_by_label("Replace it").click();
    h.run_steps(3);
    assert!(h.state().confirm_close.is_some() && h.state().docs.len() == 1, "the other tab is asked about");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    let s = h.state();
    assert!(s.docs.len() == 1 && s.docs[0].path.is_none() && s.confirm_close.is_none() && s.asks.is_empty());
    assert!(f.iter().all(|f| std::fs::read_to_string(f).unwrap() == "my old\n"));
}

#[test]
fn o8_guard_quitting_goes_through() {
    let (mut h, f) = two_changed("o8g", r#"{"restore_session": false}"#, &["a.txt"]);
    let ctx = h.ctx.clone();
    h.state_mut().close_window(&ctx);
    h.run_steps(3);
    press(&mut h, N, Key::Enter);
    h.get_by_label("Replace it").click();
    h.run_steps(3);
    h.get_by_label("Don't Save").click();
    h.run_steps(3);
    assert!(h.state().quitting);
    assert_eq!(f.map(|f| std::fs::read_to_string(f).unwrap()), ["my old\n", "old\n"]);
}

// ------------------------------------------------------------------ 9: Enter over a selection

/// Enter over what is between the two `|`, selected in both directions.
fn enter_over(t: &str) -> [String; 2] {
    let (a, b) = (t.find('|').expect("test setup"), t.rfind('|').unwrap() - 1);
    [(a, b), (b, a)].map(|(from, to)| {
        let mut h = open(vec![file("o9", "a.txt", t.replace('|', ""))]);
        h.state_mut().doc_mut().select(from, to);
        press(&mut h, N, Key::Enter);
        type_str(&mut h, "|");
        text(&h)
    })
}

#[test]
fn o9_enter_over_several_lines_keeps_the_indentation() {
    for (t, want) in [
        ("    foo| bar\nbaz| qux\n", "    foo\n    | qux\n"),
        ("\tfoo|\n\t\tbar\n\t\t\tbaz|;\n", "\tfoo\n\t|;\n"),
        // Not that of the last line.
        ("foo|\n        bar| baz\n", "foo\n| baz\n"),
        // Only what is left of the indentation.
        ("  |  foo\nbar|\n", "  \n  |\n"),
    ] {
        assert_eq!(enter_over(t), [want, want], "{t:?}");
    }
}

#[test]
fn o9_guard_enter_in_one_line() {
    assert_eq!(enter_over("    foo| bar| baz\n"), ["    foo\n    | baz\n"; 2]);
    assert_eq!(enter_over("foo|\n|bar\n"), ["foo\n|bar\n"; 2]);
    let mut h = open(vec![file("o9g", "a.txt", "    foo bar\n")]);
    set_cursor(&mut h, 7);
    press(&mut h, N, Key::Enter);
    assert_eq!(text(&h), "    foo\n     bar\n");
    press(&mut h, C, Key::Z);
    assert_eq!(state(&h), ("    foo bar\n".into(), 7, 7));
    // In the indentation, and selected with the keyboard.
    set_cursor(&mut h, 2);
    press(&mut h, N, Key::Enter);
    assert_eq!(text(&h), "  \n    foo bar\n");
    press(&mut h, C, Key::Z);
    set_cursor(&mut h, 7);
    press(&mut h, S, Key::End);
    press(&mut h, N, Key::Enter);
    assert_eq!(text(&h), "    foo\n    \n");
}

// ------------------------------------------------------------------ found while testing round 3

/// The heights of a long page are only guessed at first. The jump used them
/// once, and ended somewhere else.
#[test]
fn y1_a_link_reaches_a_heading_far_down_in_another_note() {
    let long: String = (0..4000).map(|i| format!("{}\n\n", "word ".repeat(i % 90))).collect();
    let target = file("y1", "Long.md", format!("{long}## Goal\n\n{long}"));
    let jump = file("y1", "Jump.md", "[[Long#Goal|go]]\n");
    assert_eq!(target.parent(), jump.parent(), "test setup");
    let mut h = open(vec![jump]);
    h.state_mut().doc_mut().md_reading = true;
    settle(&mut h, 300);
    h.get_by_role_and_label(egui::accesskit::Role::Link, "go").click();
    let t = std::time::Instant::now();
    let place = |h: &H| h.query_by_label("Goal").map(|n| n.rect().top());
    while t.elapsed() < std::time::Duration::from_secs(8) {
        h.run_steps(5);
        if place(&h).is_some() && h.state().md_preview.settled() {
            break;
        }
    }
    h.run_steps(10);
    let y = place(&h).expect("the heading is not on the screen");
    assert!(y < 300.0, "the heading is at {y}, not at the top");
}
