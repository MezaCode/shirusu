//! Proofs for round 2, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! Run each in its own process: they share one session folder per process.
use super::ui_tests::{isolated_env, press, text, type_str};
use super::*;
use egui_kittest::Harness;

pub(super) const C: Modifiers = Modifiers::COMMAND;
pub(super) const N: Modifiers = Modifiers::NONE;
pub(super) const S: Modifiers = Modifiers::SHIFT;
pub(super) type H = Harness<'static, App>;

/// Private folders, no desktop, and stand-ins for the programs that would open windows.
fn env() -> PathBuf {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let dir = isolated_env();
    ONCE.call_once(|| {
        use std::os::unix::fs::PermissionsExt;
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(dir.join("run")).unwrap();
        std::fs::set_permissions(dir.join("run"), std::fs::Permissions::from_mode(0o700)).unwrap();
        for n in ["zenity", "xdg-open", "kdialog"] {
            std::fs::write(bin.join(n), "#!/bin/sh\nexit 1\n").unwrap();
            std::fs::set_permissions(bin.join(n), std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        // SAFETY: before any App (and its threads) exist in this process.
        unsafe {
            std::env::set_var("PATH", format!("{}:/usr/bin:/bin", bin.display()));
            std::env::set_var("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/bus");
            std::env::remove_var("WAYLAND_DISPLAY");
            std::env::remove_var("DISPLAY");
        }
    });
    dir.canonicalize().unwrap()
}

fn sized(files: Vec<PathBuf>, w: f32, hgt: f32) -> H {
    env();
    let mut h = Harness::builder().with_size(vec2(w, hgt)).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    h.run_steps(3);
    // Grammars and fonts load in the background.
    for _ in 0..200 {
        if highlight::get().is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    h.run_steps(3);
    h
}
pub(super) fn open(files: Vec<PathBuf>) -> H {
    sized(files, 1000.0, 700.0)
}
/// A file in a folder of its own.
pub(super) fn file(folder: &str, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
    let d = env().join(folder);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join(name), content).unwrap();
    d.join(name)
}
pub(super) fn settle(h: &mut H, ms: u64) {
    for _ in 0..(ms / 20).max(1) {
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
}
pub(super) fn run(h: &mut H, c: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, c);
    h.run_steps(2);
}
/// All text on the last frame: (text, position, size of its first section).
fn painted(h: &H) -> Vec<(String, egui::Pos2, f32)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, egui::Pos2, f32)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => {
                out.push((t.galley.text().to_string(), t.pos, t.galley.job.sections.first().map_or(0.0, |s| s.format.font_id.size)))
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}

// ------------------------------------------------------------------ 1, 2: wrapped rows

/// Where the caret is drawn.
fn caret(h: &H) -> egui::Rect {
    h.output().platform_output.ime.as_ref().expect("test setup: the text has no focus").cursor_rect
}
pub(super) fn set_cursor(h: &mut H, p: usize) {
    h.state_mut().doc_mut().set_cursor(p, false);
    h.state_mut().doc_mut().goal_col = None;
    h.run_steps(1);
}
/// Screen rows of a wrapped text that fits in the window.
struct Rows {
    top: f32,
    left: f32,
    height: f32,
    last: usize,
}
impl Rows {
    fn row(&self, h: &H) -> usize {
        ((caret(h).center().y - self.top) / self.height).round() as usize
    }
    fn y(&self, row: usize) -> f32 {
        self.top + row as f32 * self.height
    }
}
fn wrapped(n: &str, t: &str, w: f32, hgt: f32) -> (H, Rows) {
    let mut h = sized(vec![file(n, "a.txt", t)], w, hgt);
    run(&mut h, Cmd::WordWrap);
    assert!(h.state().settings.editor.word_wrap, "test setup");
    set_cursor(&mut h, 0);
    let first = caret(&h);
    let e = h.state().settings.editor.clone();
    let height = (e.font_size * e.line_height).round();
    set_cursor(&mut h, t.chars().count());
    let last = ((caret(&h).center().y - first.center().y) / height).round() as usize;
    let d = h.state().doc();
    assert!(last > 3 && d.scroll_line == 0 && d.scroll_row == 0, "test setup: {last} rows, all of them visible");
    (h, Rows { top: first.center().y, left: first.center().x, height, last })
}
fn mouse(h: &mut H, x: f32, y: f32, pressed: Option<bool>) {
    let pos = egui::pos2(x, y);
    h.event(egui::Event::PointerMoved(pos));
    if let Some(pressed) = pressed {
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: N });
    }
    h.run_steps(1);
}
fn click(h: &mut H, x: f32, y: f32) {
    mouse(h, x, y, Some(true));
    mouse(h, x, y, Some(false));
    h.run_steps(1);
}

fn prose() -> String {
    "The quick brown fox jumps over the lazy dog while seventeen enormous elephants quietly contemplate extraordinary circumstances. ".repeat(3)
}
/// One long line of words so long that every row is only about half full.
fn ragged() -> String {
    (0..45).map(|i| "w".repeat([61, 58, 66, 59, 63, 60, 64][i % 7]) + " ").collect()
}

/// Up and Down go to the row above and below, from every place.
fn every_place(h: &mut H, r: &Rows, step: usize) {
    let len = h.state().doc().len_chars();
    let mut bad = Vec::new();
    for p in (0..=len).step_by(step) {
        for key in [Key::ArrowUp, Key::ArrowDown] {
            set_cursor(h, p);
            let from = r.row(h);
            press(h, N, key);
            let want = if key == Key::ArrowUp { from.saturating_sub(1) } else { (from + 1).min(r.last) };
            if r.row(h) != want {
                bad.push(format!("{p}, row {from}, {key:?} -> row {}", r.row(h)));
            }
        }
    }
    assert!(bad.is_empty(), "{} wrong, e.g. {:?}", bad.len(), &bad[..bad.len().min(5)]);
}

#[test]
fn n1_up_and_down_go_one_row_in_wrapped_text() {
    let (mut h, r) = wrapped("n1a", &prose(), 560.0, 700.0);
    every_place(&mut h, &r, 3);
}

#[test]
fn n1_up_keeps_going_to_the_first_row() {
    // The end of a wide row, with shorter rows above it.
    let t = ("a".repeat(31) + " ").repeat(6) + &"c".repeat(48);
    let (mut h, r) = wrapped("n1b", &t, 560.0, 700.0);
    let mut rows = vec![r.row(&h)];
    for _ in 0..r.last {
        press(&mut h, N, Key::ArrowUp);
        rows.push(r.row(&h));
    }
    assert_eq!(rows, (0..=r.last).rev().collect::<Vec<_>>());
    assert!(r.last == 6, "test setup: {} rows", r.last);
}

#[test]
fn n1_click_right_of_a_wrapped_row_stays_in_that_row() {
    let (mut h, r) = wrapped("n1c", &prose(), 560.0, 700.0);
    for row in 0..=r.last {
        click(&mut h, 535.0, r.y(row));
        assert_eq!(r.row(&h), row, "clicked right of row {row}");
        h.run_steps(3); // not a double click
    }
}

/// The last letter of a row can be selected by dragging past its end.
#[test]
fn n1_guard_dragging_past_the_end_selects_the_whole_row() {
    let t: String = ('a'..='z').cycle().take(300).collect();
    let (mut h, r) = wrapped("n1d", &t, 560.0, 700.0);
    let mut starts = Vec::new();
    for row in [1, 2] {
        click(&mut h, r.left, r.y(row));
        starts.push(h.state().doc().cursor);
        h.run_steps(3);
    }
    mouse(&mut h, r.left, r.y(1), Some(true));
    mouse(&mut h, 300.0, r.y(1), None);
    mouse(&mut h, 535.0, r.y(1), None);
    mouse(&mut h, 535.0, r.y(1), Some(false));
    assert_eq!(h.state().doc().selection(), (starts[0], starts[1]));
}

/// Over short lines and back to the column it started from.
#[test]
fn n1_guard_the_goal_column_is_kept() {
    let long = "x".repeat(40);
    let t = format!("{long}\nab\n\n{long}\ncd\n{long}");
    let (mut h, _) = wrapped("n1e", &t, 560.0, 700.0);
    set_cursor(&mut h, 30);
    let mut at = Vec::new();
    for k in [Key::ArrowDown; 5].into_iter().chain([Key::ArrowUp; 5]) {
        press(&mut h, N, k);
        let d = h.state().doc();
        let l = d.line_of(d.cursor);
        at.push((l, d.cursor - d.line_start(l)));
    }
    assert_eq!(at, [(1, 2), (2, 0), (3, 30), (4, 2), (5, 30), (4, 2), (3, 30), (2, 0), (1, 2), (0, 30)]);
}

#[test]
fn n2_click_right_of_a_short_row_in_a_long_line() {
    let (mut h, r) = wrapped("n2a", &ragged(), 1000.0, 1300.0);
    for row in 0..=r.last {
        click(&mut h, 975.0, r.y(row));
        assert_eq!(r.row(&h), row, "clicked right of row {row}");
        h.run_steps(3);
    }
}

#[test]
fn n2_down_and_up_over_short_rows_in_a_long_line() {
    // Starts at the end of a line that nearly fills the window.
    let t = format!("{}\n{}", "x".repeat(100), ragged());
    let (mut h, r) = wrapped("n2b", &t, 1000.0, 1300.0);
    set_cursor(&mut h, 100);
    assert_eq!(r.row(&h), 0, "test setup");
    let mut rows = Vec::new();
    for k in [Key::ArrowDown, Key::ArrowUp] {
        for _ in 0..r.last {
            press(&mut h, N, k);
            rows.push(r.row(&h));
        }
    }
    assert_eq!(rows, (1..=r.last).chain((0..r.last).rev()).collect::<Vec<_>>());
    assert_eq!(h.state().doc().cursor, 100, "the column it came from");
}

/// Inside a row the click goes to the letter under the mouse.
#[test]
fn n2_guard_clicks_inside_long_rows_hit_the_letter() {
    let t: String = ('a'..='z').cycle().take(2500).collect();
    let (mut h, r) = wrapped("n2c", &t, 1000.0, 1300.0);
    for row in [0, 3, 7, 12] {
        click(&mut h, 500.0, r.y(row));
        assert_eq!(r.row(&h), row);
        assert!((caret(&h).center().x - 500.0).abs() < 6.0, "row {row}: {:?}", caret(&h));
        h.run_steps(3);
    }
}

// ------------------------------------------------------------------ 3: comments

fn toggled(name: &str, t: &str) -> String {
    let mut h = open(vec![file("n3", name, t)]);
    h.state_mut().doc_mut().select(0, t.trim_end().chars().count());
    run(&mut h, Cmd::ToggleComment);
    text(&h)
}

#[test]
fn n3_a_word_that_starts_with_rem_is_not_a_comment() {
    assert_eq!(toggled("a.bat", "REMOTE_COPY.exe a b\n"), "REM REMOTE_COPY.exe a b\n");
}

#[test]
fn n3_mixed_with_a_real_comment() {
    assert_eq!(toggled("a.bat", "REM one\nREMOTE.exe\n"), "REM REM one\nREM REMOTE.exe\n");
}

#[test]
fn n3_lower_case_rem_is_a_comment() {
    assert_eq!(toggled("a.bat", "rem hello\nRem there\n"), "hello\nthere\n");
}

/// The same mistake: a comment in reStructuredText is `..` and a space.
#[test]
fn n3_related_an_ellipsis_is_not_a_comment() {
    assert_eq!(toggled("a.rst", "...and more\n"), ".. ...and more\n");
}

#[test]
fn n3_guard_comments_come_off_again() {
    assert_eq!(toggled("a.bat", "echo a\n\n  echo b\n"), "REM echo a\n\nREM   echo b\n");
    assert_eq!(toggled("b.bat", "REM echo a\n\n  REM echo b\n"), "echo a\n\n  echo b\n");
    assert_eq!(toggled("c.bat", "REM a\nREM\nREM b\n"), "a\n\nb\n");
    assert_eq!(toggled("a.py", "#a\n  #b\n"), "a\n  b\n");
    assert_eq!(toggled("a.rs", "//a\n    //b\n"), "a\n    b\n");
}

/// The space that commenting puts behind the sign has to go again: in Python
/// the one left over is an error.
#[test]
fn n3_related_commenting_twice_changes_nothing() {
    for (name, t) in [("a.py", "x = 1\nif x:\n    y = 2\n"), ("a.rs", "a();\n    b();\n"), ("a.sql", "select 1;\n"), ("a.rst", "text\n"), ("a.bat", "echo a\n")] {
        let mut h = open(vec![file("n3t", name, t)]);
        h.state_mut().doc_mut().select(0, t.trim_end().chars().count());
        run(&mut h, Cmd::ToggleComment);
        assert_ne!(text(&h), t, "test setup");
        run(&mut h, Cmd::ToggleComment);
        assert_eq!(text(&h), t, "{name}");
    }
    // Only that one space.
    assert_eq!(toggled("b.py", "# a\n#   b\n"), "a\n  b\n");
    // Commented without a space: then the rest is all indentation.
    assert_eq!(toggled("c.py", "#if x:\n#    y = 2\n"), "if x:\n    y = 2\n");
}

// ------------------------------------------------------------------ 4: encodings

/// Edit and save. Either the file then says what the screen says, or it was
/// not written and the tab still counts as unsaved.
fn save_keeps_the_text(name: &str, enc: &'static Encoding, bytes: &[u8], typed: &str) -> Result<bool, String> {
    let f = file("n4", name, bytes);
    let mut h = open(vec![f.clone()]);
    if h.state().doc().encoding != enc {
        h.state_mut().actions.push(Action::ReopenWithEncoding(enc));
        h.run_steps(2);
    }
    assert_eq!((h.state().doc().encoding, h.state().doc().decode_errors), (enc, false), "test setup");
    type_str(&mut h, typed);
    press(&mut h, C, Key::S);
    h.run_steps(2);
    let now = std::fs::read(&f).unwrap();
    if h.state().doc().is_dirty() {
        return if now == bytes { Ok(false) } else { Err("written, but still unsaved".into()) };
    }
    let back = fileio::decode(&now, Some(enc)).text;
    if back == text(&h) { Ok(true) } else { Err(format!("{name}: the screen says {:?}, the file {back:?}", text(&h))) }
}

#[test]
fn n4_half_width_katakana_in_iso_2022_jp() {
    let r = save_keeps_the_text("a.txt", encoding_rs::ISO_2022_JP, b"\x1b(I6E\x1b(B and \x1b$B$\"\x1b(B\n", "x");
    assert!(r.is_ok(), "{r:?}");
}

/// The same silent replacement in the encoder: yen sign and overline become
/// `\` and `~`, the minus sign a full-width one.
#[test]
fn n4_related_other_characters_the_encoder_replaces() {
    let bad: Vec<_> = [("sjis.txt", encoding_rs::SHIFT_JIS), ("euc.txt", encoding_rs::EUC_JP)]
        .into_iter()
        .flat_map(|(n, e)| ["\u{a5}100", "\u{203e}", "\u{2212}5"].map(|t| save_keeps_the_text(n, e, &e.encode("日本語のテキスト\n").0, t)))
        .filter_map(Result::err)
        .collect();
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn n4_guard_text_that_fits_is_saved() {
    for (n, e, t) in [
        ("a", encoding_rs::ISO_2022_JP, "漢字とカタカナ abc\n"),
        ("b", encoding_rs::SHIFT_JIS, "漢字 ｶﾅ \\ ~\n"),
        ("c", encoding_rs::EUC_JP, "漢字 ｶﾅ\n"),
        ("d", encoding_rs::GB18030, "汉字 € 😀\n"),
        ("e", encoding_rs::WINDOWS_1252, "café € “x”\n"),
        ("f", encoding_rs::BIG5, "漢字\n"),
        ("g", encoding_rs::EUC_KR, "한국어\n"),
    ] {
        assert_eq!(save_keeps_the_text(n, e, &e.encode(t).0, "x"), Ok(true), "{}", e.name());
    }
}

// ------------------------------------------------------------------ 5: clean-up of white space

const SH: &str = "Bourne Again Shell (bash)";
pub(super) fn beautify(lang: &str, t: &str) -> Result<String, String> {
    format::run_builtin(format::builtin_for(Some(lang)), t, "    ")
}
/// Those texts of which `part` does not come out as it was. Refusing is fine.
pub(super) fn damaged(cases: &[(&str, &str, &str)]) -> Vec<String> {
    let mut bad = Vec::new();
    for (lang, t, part) in cases {
        assert!(t.contains(part), "test setup");
        if let Ok(o) = beautify(lang, t) {
            if !o.contains(part) {
                bad.push(format!("{lang}: {t:?} -> {o:?}"));
            }
        }
    }
    bad
}

#[test]
fn n5a_an_escaped_space_at_the_line_end_is_kept() {
    let bad = damaged(&[(SH, "echo a\\ \necho b\n", "echo a\\ \necho b"), (SH, "ls my\\ dir\\ \t \necho b\n", "dir\\ ")]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn n5b_strings_with_escaped_quotes_are_kept() {
    let body = "  \n\n\n\n\nsecond  \n";
    let a = format!("x=\"say \\\"hi{body}end\\\" \"\necho\n");
    let b = format!("x=$'it\\'s{body}'\necho\n");
    let bad = damaged(&[(SH, &a, body), (SH, &b, body)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn n5c_only_the_real_end_word_ends_a_heredoc() {
    let body = "text   \n\n\n\n\nmore\n";
    let a = format!("cat <<EOF\n  EOF\n{body}EOF\n");
    let b = format!("cat <<EOF\nEOF  \n{body}EOF\n");
    let c = format!("cat <<-EOF\n  EOF\n{body}\tEOF\n");
    let bad = damaged(&[(SH, &a, body), (SH, &b, body), (SH, &c, body)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn n5d_triple_quotes_in_comments_and_strings() {
    let s = "\"\"\"a\nb   \n\n\n\n\nc\n\"\"\"\n";
    let a = format!("# never use \"\"\" here\nx = {s}");
    let b = format!("q = '\"\"\"'\nx = {s}");
    let c = format!("# it's ''' too\nx = {s}");
    let d = format!("// no \"\"\" here\nval x = {s}");
    let bad = damaged(&[("Python", &a, s), ("Python", &b, s), ("Python", &c, s), ("Scala", &d, s)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The same in Markdown: quotes in the text, and fences inside longer fences.
#[test]
fn n5_related_code_blocks_in_markdown() {
    let code = "a\n\n\n\n\nb\n";
    let a = format!("Use `\"\"\"` for it:\n\n```python\n\"\"\"{code}\"\"\"\n```\n");
    let b = format!("````\n```\n{code}```\n````\n");
    let bad = damaged(&[("Markdown", &a, code), ("Markdown", &b, code)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn n5_guard_ordinary_code_is_still_cleaned_up() {
    for (lang, t, want) in [
        (SH, "echo a   \n\n\n\n\necho b\t\n\n\n", "echo a\n\n\necho b\n"),
        (SH, "# it's a comment   \nx=\"a b\"  \ny='c'  \necho \"say \\\"hi\\\"\"  \n", "# it's a comment\nx=\"a b\"\ny='c'\necho \"say \\\"hi\\\"\"\n"),
        (SH, "cat <<EOF\n  x   \nEOF\necho b   \n", "cat <<EOF\n  x   \nEOF\necho b\n"),
        (SH, "cat <<-EOF\n\tx   \n\tEOF\necho b   \n", "cat <<-EOF\n\tx   \n\tEOF\necho b\n"),
        (SH, "echo a \\\n  b   \n", "echo a \\\n  b\n"),
        ("Python", "x = 1   \n\n\n\n\ny = 2\n", "x = 1\n\n\ny = 2\n"),
        ("Python", "# it's here   \ns = \"it's\"   \n", "# it's here\ns = \"it's\"\n"),
        ("Python", "def f():\n    \"\"\"One line.\"\"\"   \n    return 1   \n", "def f():\n    \"\"\"One line.\"\"\"\n    return 1\n"),
        ("Markdown", "a  \n\n\n\n\nb\n\n```\nx  \n\n\n\n\ny\n```\n\n\n\n\nc\n", "a  \n\n\nb\n\n```\nx  \n\n\n\n\ny\n```\n\n\nc\n"),
        ("Python", "x = '''a  \n'''\ny = 1   \n", "x = '''a  \n'''\ny = 1\n"),
    ] {
        assert_eq!(beautify(lang, t).as_deref(), Ok(want), "{lang}: {t:?}");
    }
}

// ------------------------------------------------------------------ 6: detection

fn big_ascii() -> Vec<u8> {
    b"plain ascii line of text\n".repeat(200_000)
}

#[test]
fn n6_a_late_accent_is_still_detected() {
    let mut b = big_ascii();
    b.extend_from_slice(&encoding_rs::WINDOWS_1252.encode("café crème déjà vu, l'été français\n").0);
    let l = fileio::decode(&b, None);
    assert_eq!((l.decode_errors, l.text.lines().last()), (false, Some("café crème déjà vu, l'été français")), "{}", l.encoding.name());
}

#[test]
fn n6_guard_big_files_that_were_right_stay_right() {
    let mut b = big_ascii();
    b.extend_from_slice("café crème\n".as_bytes());
    assert_eq!(fileio::decode(&b, None).encoding.name(), "UTF-8");
    let t = "これは日本語のテキストです。漢字とかなを使います。\n";
    let mut b = encoding_rs::SHIFT_JIS.encode(t).0.into_owned();
    b.extend_from_slice(&big_ascii());
    let l = fileio::decode(&b, None);
    assert_eq!((l.encoding.name(), l.text.lines().next()), ("Shift_JIS", t.lines().next()));
}

// ------------------------------------------------------------------ 7: the cursor stays at its text

/// Runs a command with the cursor at the `|` in `t`; returns the text with the cursor in it.
pub(super) fn with_cursor(name: &str, t: &str, f: impl FnOnce(&mut H)) -> String {
    let at = t.find('|').expect("test setup");
    let mut h = open(vec![file("n7", name, t.replacen('|', "", 1))]);
    set_cursor(&mut h, t[..at].chars().count());
    f(&mut h);
    let d = h.state().doc();
    let mut out: Vec<char> = d.rope.chars().collect();
    out.insert(d.cursor, '|');
    out.into_iter().collect()
}

#[test]
fn n7_outdent() {
    assert_eq!(with_cursor("a.txt", "    foo|\nbar", |h| press(h, S, Key::Tab)), "foo|\nbar");
    assert_eq!(with_cursor("b.txt", "    fo|o\nbar", |h| run(h, Cmd::Outdent)), "fo|o\nbar");
    assert_eq!(with_cursor("c.txt", "one\n  |  foo\nbar", |h| press(h, S, Key::Tab)), "one\n|foo\nbar");
}

#[test]
fn n7_toggle_comment() {
    assert_eq!(with_cursor("a.rs", "ab|c\ncd\n", |h| run(h, Cmd::ToggleComment)), "// ab|c\ncd\n");
    assert_eq!(with_cursor("b.rs", "// ab|c\ncd\n", |h| run(h, Cmd::ToggleComment)), "ab|c\ncd\n");
}

#[test]
fn n7_trim_trailing_spaces() {
    let t = format!("{}HE|RE  \nb\nc\nd\n", "x     \n".repeat(3));
    assert_eq!(with_cursor("a.txt", &t, |h| run(h, Cmd::TrimTrailing)), "x\nx\nx\nHE|RE\nb\nc\nd\n");
    assert_eq!(with_cursor("b.txt", "a  \nb  |  \nc\n", |h| run(h, Cmd::TrimTrailing)), "a\nb|\nc\n");
}

#[test]
fn n7_replace_all() {
    let go = |to: &'static str| {
        move |h: &mut H| {
            h.state_mut().search.query.text = "aa".into();
            h.state_mut().search.replace = to.into();
            let app = h.state_mut();
            assert_eq!(crate::search::replace_all(&mut app.search, &mut app.docs[0]), 4);
        }
    };
    let t = "aa aa\naa\nHE|RE\nnext aa\n";
    assert_eq!(with_cursor("a.txt", t, go("bbbb")), "bbbb bbbb\nbbbb\nHE|RE\nnext bbbb\n");
    assert_eq!(with_cursor("b.txt", t, go("")), " \n\nHE|RE\nnext \n");
}

#[test]
fn n7_tabs_and_spaces() {
    let t = "\ta\n\t\tb\nHE|RE\nc\n";
    assert_eq!(with_cursor("a.txt", t, |h| run(h, Cmd::TabsToSpaces)), "    a\n        b\nHE|RE\nc\n");
    let t = "    a\n        b\nHE|RE\nc\nd\ne\n";
    assert_eq!(with_cursor("b.txt", t, |h| run(h, Cmd::SpacesToTabs)), "\ta\n\t\tb\nHE|RE\nc\nd\ne\n");
}

/// The same with Beautify: it keeps the line number, not the line.
#[test]
fn n7_related_beautify() {
    let t = "a: 1\n\n\n\n\n\nb\nHE|RE\nc\nd\ne\nf\ng\n";
    assert_eq!(with_cursor("a.txt", t, |h| run(h, Cmd::BeautifyBuiltin)), "a: 1\n\n\nb\nHE|RE\nc\nd\ne\nf\ng\n");
}

/// What is selected after a command that started without a selection.
fn selected_after(name: &str, t: &str, cmd: Cmd) -> String {
    let mut left = String::new();
    with_cursor(name, t, |h| {
        run(h, cmd);
        left = h.state().doc().selected_text();
    });
    left
}

/// Nothing was selected, so typing afterwards must not replace the line.
#[test]
fn n7_related_indenting_selects_nothing() {
    assert_eq!(selected_after("a.txt", "one\ntw|o\n", Cmd::Indent), "");
}
#[test]
fn n7_related_a_block_comment_selects_nothing() {
    assert_eq!(selected_after("a.css", "a { }\nb |{ }\n", Cmd::ToggleComment), "");
    assert_eq!(selected_after("b.css", "a { }\n/* b |{ } */\n", Cmd::ToggleComment), "");
}
/// ... nor the whole document.
#[test]
fn n7_related_sorting_selects_nothing() {
    assert_eq!(selected_after("a.txt", "b\na|\n", Cmd::SortAsc), "");
}

/// Lines over several rows of a selection are still selected afterwards.
#[test]
fn n7_guard_selected_lines_stay_selected() {
    let mut h = open(vec![file("n7g", "a.rs", "ab\ncd\nef\n")]);
    for (cmd, want) in [(Cmd::Indent, "    ab\n    cd"), (Cmd::Outdent, "ab\ncd"), (Cmd::ToggleComment, "// ab\n// cd")] {
        if h.state().doc().selection() == (0, 0) {
            h.state_mut().doc_mut().select(0, 5);
        }
        run(&mut h, cmd);
        let d = h.state().doc();
        assert_eq!((d.selected_text().as_str(), d.selected_lines()), (want, (0, 1)), "{cmd:?}");
    }
}

// ------------------------------------------------------------------ 8: watcher

#[test]
fn n8_two_tabs_with_one_file_are_quiet() {
    let (a, b) = (file("n8", "a.txt", "a\n"), file("n8", "b.txt", "b\n"));
    let mut h = open(vec![a, b.clone()]);
    type_str(&mut h, "edit "); // in b.txt
    assert_eq!(text(&h), "edit b\n", "test setup");
    let doc = h.state().docs[0].id;
    let _ = h.state().dialog_tx.send(DialogResult::SaveAs { doc, path: Some(b.clone()), then_close: false });
    settle(&mut h, 2500);
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "a\n", "test setup");
    // Nothing happens any more, so nothing may be reported.
    let mut reports = 0;
    for _ in 0..35 {
        std::thread::sleep(Duration::from_millis(100));
        reports += usize::from(!h.state().watcher.take_changes().is_empty());
    }
    assert!(reports <= 1, "{reports} reports in 3.5 s");
}

/// Every tab of a file learns of a change, and a second one is told as well.
#[test]
fn n8_guard_changes_are_still_noticed() {
    let f = file("n8g", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    for t in ["two two\n", "three three three\n"] {
        settle(&mut h, 1200);
        std::fs::write(&f, t).unwrap();
        settle(&mut h, 2400);
        assert_eq!(text(&h), t);
    }
}

// ------------------------------------------------------------------ 9: backup

/// Edit, backup, `change`, more than 7 s, crash, start again.
fn after_a_crash(n: &str, change: impl FnOnce(&mut H)) -> H {
    let f = file(n, "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "X");
    h.state_mut().save_session();
    change(&mut h);
    h.state_mut().last_backup = Instant::now() - Duration::from_secs(60);
    h.run_steps(5);
    drop(h); // killed: on_exit does not run
    let h = open(vec![]);
    assert_eq!((h.state().doc().path.as_ref(), text(&h).as_str()), (Some(&f), "Xone\n"), "test setup");
    h
}

#[test]
fn n9_changed_line_endings_survive_a_crash() {
    let h = after_a_crash("n9a", |h| run(h, Cmd::EolCrLf));
    assert!(h.state().doc().eol == Eol::CrLf);
}

#[test]
fn n9_changed_encoding_survives_a_crash() {
    let h = after_a_crash("n9b", |h| {
        h.state_mut().actions.push(Action::ConvertEncoding(encoding_rs::UTF_16LE, true));
        h.run_steps(2);
    });
    assert_eq!((h.state().doc().encoding.name(), h.state().doc().bom), ("UTF-16LE", true));
}

/// One backup is enough: an idle window must not write one every 7 seconds.
#[test]
fn n9_guard_a_finished_backup_is_not_repeated() {
    let mut h = open(vec![file("n9g", "a.txt", "one\n")]);
    type_str(&mut h, "X");
    run(&mut h, Cmd::EolCrLf);
    h.state_mut().last_backup = Instant::now() - Duration::from_secs(60);
    h.run_steps(3);
    assert!(h.state().last_backup.elapsed() < Duration::from_secs(30), "test setup: no backup");
    let old = Instant::now() - Duration::from_secs(60);
    h.state_mut().last_backup = old;
    h.run_steps(5);
    assert!(h.state().last_backup == old, "written again");
}

// ------------------------------------------------------------------ 10: reading view

#[test]
fn n10_shift_space_scrolls_up() {
    let t: String = (0..400).map(|i| format!("para{i}\n\n")).collect();
    let mut h = open(vec![file("n10", "a.md", t)]);
    h.state_mut().doc_mut().md_reading = true;
    settle(&mut h, 300);
    // The first paragraph below the middle of the window.
    let at = |h: &H| -> i32 {
        let seen = painted(h).into_iter().filter(|p| p.1.y > 350.0);
        seen.filter_map(|p| p.0.strip_prefix("para")?.parse().ok()).min().expect("test setup")
    };
    let mut seen = vec![at(&h)];
    for (m, times) in [(N, 3), (S, 2)] {
        for _ in 0..times {
            press(&mut h, m, Key::Space);
            settle(&mut h, 200);
            seen.push(at(&h));
        }
    }
    assert!(seen[0] < seen[1] && seen[1] < seen[2] && seen[2] < seen[3], "Space: {seen:?}");
    assert!(seen[4] < seen[3] && seen[5] < seen[4], "Shift+Space: {seen:?}");
}

// ------------------------------------------------------------------ 11, 13: settings

pub(super) fn with_settings(s: &str, files: Vec<PathBuf>) -> (H, PathBuf) {
    let c = env().join("config/shirusu");
    std::fs::create_dir_all(&c).unwrap();
    std::fs::write(c.join("settings.json"), s).unwrap();
    (open(files), c.join("settings.json"))
}

#[test]
fn n11_guard_unknown_settings_everywhere() {
    let (mut h, f) = with_settings(r#"{"editor": {"tab_width": 2, "my_note": "x"}, "other": {"y": 1}}"#, vec![]);
    let read = || serde_json::from_str::<serde_json::Value>(&std::fs::read_to_string(&f).unwrap()).unwrap();
    for wrap in [true, false] {
        run(&mut h, Cmd::WordWrap);
        let v = read();
        assert_eq!((&v["editor"]["word_wrap"], &v["editor"]["tab_width"], &v["other"]["y"]), (&wrap.into(), &2.into(), &1.into()), "test setup");
        assert_eq!(v["editor"]["my_note"], "x");
    }
}

/// Nothing unknown at the top, only inside `editor`.
#[test]
fn n11_unknown_editor_settings_stay_in_the_file() {
    let (mut h, f) = with_settings(r#"{"editor": {"tab_width": 2, "my_note": "x"}}"#, vec![]);
    run(&mut h, Cmd::WordWrap);
    let t = std::fs::read_to_string(&f).unwrap();
    assert!(t.contains("my_note") && t.contains("\"word_wrap\": true"), "{t}");
}

#[test]
fn n13_a_huge_tab_width_is_limited() {
    let (mut h, _) = with_settings(r#"{"editor": {"tab_width": 300000}}"#, vec![]);
    press(&mut h, N, Key::Tab);
    let n = h.state().doc().len_chars();
    assert!((1..=1000).contains(&n), "one Tab typed {n} characters");
}

/// The text is painted in a size one can read.
fn font_size(json: &str) -> f32 {
    let (mut h, _) = with_settings(&format!(r#"{{"editor": {{"font_size": {json}}}}}"#), vec![]);
    type_str(&mut h, "abc");
    h.run_steps(2);
    painted(&h).into_iter().find(|p| p.0 == "abc").expect("the text is not painted").2
}
#[test]
fn n13_a_huge_font_is_limited() {
    let s = font_size("3000");
    assert!((1.0..=500.0).contains(&s), "{s}");
}
#[test]
fn n13_a_font_of_size_zero_is_limited() {
    let s = font_size("0");
    assert!((1.0..=500.0).contains(&s), "{s}");
}
#[test]
fn n13_a_negative_font_is_limited() {
    let s = font_size("-5");
    assert!((1.0..=500.0).contains(&s), "{s}");
}
/// The same for the line height: the text must not end up outside the window.
#[test]
fn n13_related_a_huge_line_height_is_limited() {
    let (mut h, _) = with_settings(r#"{"editor": {"line_height": 100000}}"#, vec![]);
    type_str(&mut h, "abc");
    let y = painted(&h).into_iter().find(|p| p.0 == "abc").map(|p| p.1.y);
    assert!(y.is_some_and(|y| y < 650.0), "{y:?}");
}
#[test]
fn n13_guard_ordinary_values_are_used_as_they_are() {
    for (json, want) in [("6", 6.0), ("20.5", 20.5), ("72", 72.0)] {
        assert_eq!(font_size(json), want);
    }
    let (mut h, _) = with_settings(r#"{"editor": {"tab_width": 8}}"#, vec![]);
    press(&mut h, N, Key::Tab);
    assert_eq!(text(&h), " ".repeat(8));
}

// ------------------------------------------------------------------ 12: code fences

/// `shown` is on the page and `hidden` is not.
pub(super) fn comments_are_right(cases: &[&str]) {
    let mut bad = Vec::new();
    for t in cases {
        let page = crate::mddom::text_of(&crate::mddom::parse(t));
        if page.contains("hidden") || t.contains("shown") && !page.contains("shown") {
            bad.push(format!("{t:?} -> {page:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn n12_the_end_of_a_quote_ends_its_code() {
    comments_are_right(&["> ```\n> code\n\ntext %%hidden%% end\n", "> ~~~\n> code\ntext %%hidden%% end\n"]);
}

#[test]
fn n12_indented_code_is_not_a_fence() {
    comments_are_right(&["text\n\n    ```\n    x\n\ntext %%hidden%% end\n"]);
}

/// The same mistakes the other way round.
#[test]
fn n12_related_lines_inside_code_that_do_not_end_it() {
    comments_are_right(&[
        "```\n> ```\n%%shown%%\n```\n\ntext %%hidden%% end\n",
        "```\n    ```\n%%shown%%\n```\n\ntext %%hidden%% end\n",
    ]);
}

/// A fence right behind a list mark is not seen, so its end counts as a start.
#[test]
fn n12_related_code_that_starts_on_a_list_mark() {
    comments_are_right(&[
        "- ```\n  code\n  ```\n\ntext %%hidden%% end\n",
        "1. ```\n   %%shown%%\n   ```\n\ntext %%hidden%% end\n",
        "- ```\n  code\n\ntext %%hidden%% end\n",
    ]);
}

#[test]
fn n12_guard_fences_in_lists_and_quotes() {
    comments_are_right(&[
        "```\n%%shown%%\n```\n\ntext %%hidden%% end\n",
        "1. a\n\n    ```\n    %%shown%%\n    ```\n\ntext %%hidden%% end\n",
        "- a\n    - b\n\n        ```\n        %%shown%%\n        ```\n\ntext %%hidden%% end\n",
        "> ```\n> %%shown%%\n> ```\n>\n> text %%hidden%% end\n",
        "> > ```\n> > %%shown%%\n> > ```\n\ntext %%hidden%% end\n",
        "````\n```\n%%shown%%\n````\n\ntext %%hidden%% end\n",
        "   ```\n   %%shown%%\n   ```\n\ntext %%hidden%% end\n",
    ]);
}
