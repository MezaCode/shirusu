//! Proofs for round 6, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, S, file, open, run, settle};
use super::ui_tests::{press, text, type_str};
use super::*;
use egui_kittest::kittest::{NodeT, Queryable};
use std::panic::{AssertUnwindSafe, catch_unwind};

const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const ALT: Modifiers = Modifiers::ALT;

// ------------------------------------------------------------------ helpers

/// Sixty frames a second, as on a screen. `open` has four a second.
fn open60(files: Vec<PathBuf>) -> H {
    // Makes the private folders and waits for the fonts and grammars.
    drop(open(vec![]));
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1000.0, 700.0)).with_step_dt(1.0 / 60.0).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    h.run_steps(5);
    h
}
fn mouse(h: &mut H, p: egui::Pos2, down: Option<bool>) {
    h.event(egui::Event::PointerMoved(p));
    if let Some(pressed) = down {
        h.event(btn(p, pressed));
    }
    h.run_steps(1);
}
fn btn(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: N }
}
/// Presses and releases in frames of their own, `n` times, long after the last click.
fn clicks(h: &mut H, p: egui::Pos2, n: usize) {
    h.run_steps(40);
    mouse(h, p, None);
    for _ in 0..n {
        mouse(h, p, Some(true));
        h.run_steps(2);
        mouse(h, p, Some(false));
    }
    h.run_steps(3);
}
fn click(h: &mut H, p: egui::Pos2) {
    clicks(h, p, 1);
}
/// All of these in one frame, as when they come within 16 ms.
fn frame(h: &mut H, ev: Vec<egui::Event>) {
    h.input_mut().events.extend(ev);
    h.step();
}
fn key(key: Key, pressed: bool, modifiers: Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
}
fn area(h: &H) -> egui::Rect {
    h.ctx.read_response(h.state().editor.id()).expect("test setup: no editor").rect
}
fn sizes(h: &H) -> (f32, f32) {
    let e = &h.state().settings.editor;
    let f = FontId::new(e.font_size, egui::FontFamily::Monospace);
    (h.ctx.fonts_mut(|x| x.glyph_width(&f, 'M')), (e.font_size * e.line_height).round())
}
/// On the screen: line `l`, just right of the left edge of column `c`.
/// For files of less than 1000 lines, not scrolled.
fn at(h: &H, l: usize, c: usize) -> egui::Pos2 {
    let ((w, lh), a) = (sizes(h), area(h));
    pos2(a.left() + 3.0 * w + 28.0 + 4.0 + c as f32 * w + 0.5, a.top() + (l as f32 + 0.5) * lh)
}
/// Line and column of the cursor, from 0.
fn lc(h: &H) -> (usize, usize) {
    let d = h.state().doc();
    let l = d.line_of(d.cursor);
    (l, d.cursor - d.line_start(l))
}
fn selected(h: &H) -> String {
    h.state().doc().selected_text()
}
fn copied(h: &H) -> Vec<String> {
    h.output().platform_output.commands.iter().filter_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).collect()
}
fn said(h: &H) -> String {
    h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default()
}
fn ten(n: usize) -> String {
    (0..n).map(|i| format!("line {i:03} alpha beta gamma\n")).collect()
}
fn show_tab(h: &mut H, p: &std::path::Path) {
    let i = h.state().docs.iter().position(|d| d.path.as_deref() == Some(p)).expect("test setup: no such tab");
    h.state_mut().active = i;
    h.run_steps(3);
}
/// Until it is so, or for five seconds.
fn wait(h: &mut H, done: impl Fn(&H) -> bool) -> bool {
    let t = Instant::now();
    while !done(h) && t.elapsed().as_secs() < 5 {
        settle(h, 20);
    }
    done(h)
}

// ------------------------------------------------------------------ 1: a tab whose file cannot be read

/// A session with the cursor at the end of a file. `start` begins it anew,
/// each time from the same state.
struct Gone {
    path: PathBuf,
    session: Vec<u8>,
}
fn session_file() -> PathBuf {
    PathBuf::from(std::env::var_os("XDG_STATE_HOME").unwrap()).join("shirusu/session.json")
}
impl Gone {
    fn new(folder: &str, name: &str, others: &[PathBuf]) -> Gone {
        let path = file(folder, name, ten(50));
        let mut all = others.to_vec();
        all.push(path.clone());
        let mut h = open(all);
        press(&mut h, C, Key::End);
        assert_eq!(h.state().doc().cursor, 1300, "test setup");
        h.state_mut().save_session();
        drop(h);
        Gone { path, session: std::fs::read(session_file()).unwrap() }
    }
    fn missing(folder: &str) -> Gone {
        let g = Gone::new(folder, "a.txt", &[]);
        std::fs::remove_file(&g.path).unwrap();
        g
    }
    fn start(&self) -> H {
        std::fs::write(session_file(), &self.session).unwrap();
        let h = open(vec![]);
        assert_eq!(h.state().doc().path.as_ref(), Some(&self.path), "test setup");
        h
    }
    /// The names of the steps that bring the program down.
    fn crashes(&self, steps: Vec<(String, Box<dyn Fn(&mut H)>)>) -> Vec<String> {
        let mut bad = Vec::new();
        for (name, f) in steps {
            let mut h = self.start();
            let ok = catch_unwind(AssertUnwindSafe(|| {
                f(&mut h);
                h.run_steps(2);
            }));
            if ok.is_err() {
                bad.push(name);
            }
            let _ = catch_unwind(AssertUnwindSafe(|| drop(h)));
        }
        bad
    }
}
type Step = (String, Box<dyn Fn(&mut H)>);
fn step(n: impl Into<String>, f: impl Fn(&mut H) + 'static) -> Step {
    (n.into(), Box::new(f))
}
const MOVES: [Key; 8] = [Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown, Key::Home, Key::End, Key::PageUp, Key::PageDown];

fn moving(folder: &str, with: [Modifiers; 2]) {
    let mut steps = Vec::new();
    for m in with {
        for k in MOVES {
            // And once more after it, and copying what is selected then.
            steps.push(step(format!("{m:?} {k:?}"), move |h| {
                press(h, m, k);
                h.event(egui::Event::Copy);
                press(h, m, k);
            }));
        }
    }
    let bad = Gone::missing(folder).crashes(steps);
    assert!(bad.is_empty(), "crashes with {bad:?}");
}
#[test]
fn w1_keys_that_move_in_a_missing_file() {
    moving("w1a", [N, S]);
}
#[test]
fn w1_keys_that_move_with_ctrl_in_a_missing_file() {
    moving("w1j", [C, CS]);
}

/// Every command there is, in three parts.
fn commands(folder: &str, part: usize) {
    let steps = Cmd::ALL.iter().enumerate().filter(|(i, c)| i % 3 == part && **c != Cmd::Quit).map(|(_, &c)| step(c.label(), move |h| run(h, c))).collect();
    let bad = Gone::missing(folder).crashes(steps);
    assert!(bad.is_empty(), "crashes with {bad:?}");
}
#[test]
fn w1_commands_in_a_missing_file_one() {
    commands("w1b", 0);
}
#[test]
fn w1_guard_more_commands_in_a_missing_file() {
    commands("w1c", 1);
}
#[test]
fn w1_commands_in_a_missing_file_two() {
    commands("w1k", 2);
}

#[test]
fn w1_typing_mouse_and_clipboard_in_a_missing_file() {
    let ime = |e: egui::ImeEvent| egui::Event::Ime(e);
    let mut steps: Vec<Step> = [
        ("Text", egui::Event::Text("x".into())),
        ("Paste", egui::Event::Paste("x\ny".into())),
        ("Copy", egui::Event::Copy),
        ("Cut", egui::Event::Cut),
        ("Commit", ime(egui::ImeEvent::Commit("x".into()))),
        ("DeleteSurrounding", ime(egui::ImeEvent::DeleteSurrounding { before_chars: 2, after_chars: 2 })),
    ]
    .into_iter()
    .map(|(n, e)| step(n, move |h| h.event(e.clone())))
    .collect();
    for (m, k) in [(N, Key::Tab), (S, Key::Tab), (N, Key::Enter), (N, Key::Backspace), (C, Key::Backspace), (N, Key::Delete), (C, Key::Delete), (S, Key::Delete), (N, Key::Insert), (C, Key::Insert), (S, Key::Insert), (N, Key::Escape), (C, Key::A), (N, Key::F3), (S, Key::F3)] {
        steps.push(step(format!("{m:?} {k:?}"), move |h| press(h, m, k)));
    }
    let shift = |h: &mut H, p: egui::Pos2| {
        h.event(egui::Event::ModifiersChanged(S));
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: S });
        }
        h.event(egui::Event::ModifiersChanged(N));
    };
    steps.push(step("Shift and a click", move |h| shift(h, at(h, 3, 3))));
    steps.push(step("Shift and a click on a line number", move |h| shift(h, area(h).left_top() + vec2(8.0, 8.0))));
    steps.push(step("double click", |h| {
        for down in [true, false, true, false] {
            mouse(h, at(h, 0, 3), Some(down));
        }
    }));
    steps.push(step("searching", |h| {
        press(h, C, Key::F);
        type_str(h, "abc");
        press(h, N, Key::Enter);
        press(h, S, Key::Enter);
        press(h, N, Key::Escape);
    }));
    steps.push(step("replacing", |h| {
        press(h, C, Key::H);
        type_str(h, "abc");
        h.state_mut().replace_one();
    }));
    steps.push(step("going to a line", |h| {
        press(h, C, Key::G);
        type_str(h, "20:5");
        press(h, N, Key::Enter);
    }));
    let g = Gone::missing("w1d");
    let bad = g.crashes(steps);
    assert!(bad.is_empty(), "crashes with {bad:?}");
    assert!(!g.path.exists(), "a file was made");
}

/// The other ways to have no text: a file that may not be read, a folder in its place.
#[test]
fn w1_the_same_with_a_file_that_cannot_be_read() {
    use std::os::unix::fs::PermissionsExt;
    let steps = || vec![step("F3", |h| press(h, N, Key::F3)), step("Ctrl+Left", |h| press(h, C, Key::ArrowLeft)), step("Shift+Right and copying", |h| {
        press(h, S, Key::ArrowRight);
        h.event(egui::Event::Copy);
    })];
    let g = Gone::new("w1e", "a.txt", &[]);
    std::fs::remove_file(&g.path).unwrap();
    std::fs::create_dir(&g.path).unwrap();
    let mut bad = g.crashes(steps());
    std::fs::remove_dir(&g.path).unwrap();
    std::fs::write(&g.path, "secret").unwrap();
    std::fs::set_permissions(&g.path, std::fs::Permissions::from_mode(0o000)).unwrap();
    // Root may read everything.
    if std::fs::read(&g.path).is_err() {
        bad.extend(g.crashes(steps()));
    }
    std::fs::set_permissions(&g.path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(bad.is_empty(), "crashes with {bad:?}");
}

/// The status bar does not speak of a place that is not there.
#[test]
fn w1_the_status_bar_of_a_missing_file() {
    let h = Gone::missing("w1f").start();
    let all: Vec<_> = h.query_all_by_label_contains("Ln ").map(|n| format!("{:?}", n.accesskit_node().label())).collect();
    assert!(all.iter().any(|t| t.contains("Ln 1, Col 1\"")), "{all:?}");
}

#[test]
fn w1_guard_a_file_that_became_shorter() {
    let g = Gone::new("w1g", "a.txt", &[]);
    for t in ["", "x", "one\n\n"] {
        std::fs::write(&g.path, t).unwrap();
        let mut steps: Vec<Step> = Vec::new();
        for (m, k) in [(N, Key::F3), (C, Key::ArrowLeft), (S, Key::ArrowRight), (N, Key::PageUp), (C, Key::ArrowRight)] {
            steps.push(step(format!("{m:?} {k:?}"), move |h| press(h, m, k)));
        }
        let bad = g.crashes(steps);
        assert!(bad.is_empty(), "{t:?}: crashes with {bad:?}");
        let mut h = g.start();
        assert_eq!((text(&h).as_str(), h.state().doc().cursor), (t, t.chars().count()));
        type_str(&mut h, "!");
        assert_eq!(text(&h), format!("{t}!"));
    }
}

/// Once the file is there again the cursor is where it was: after Retry, by
/// itself, and at the next start, even after several without the file.
#[test]
fn w1_guard_the_place_is_kept_for_the_file() {
    let g = Gone::missing("w1h");
    let mut h = g.start();
    std::fs::write(&g.path, ten(50)).unwrap();
    h.state_mut().actions.push(Action::ReloadActive);
    h.run_steps(3);
    assert_eq!((h.state().doc().load_error.as_ref(), h.state().doc().cursor), (None, 1300), "Retry");
    drop(h);
    // Two starts without it, looked at each time.
    std::fs::remove_file(&g.path).unwrap();
    let mut h = g.start();
    for _ in 0..2 {
        h.state_mut().save_session();
        drop(h);
        h = open(vec![]);
        assert!(h.state().doc().load_error.is_some(), "test setup");
    }
    std::fs::write(&g.path, ten(50)).unwrap();
    assert!(wait(&mut h, |h| h.state().doc().load_error.is_none()), "not loaded when it is back");
    assert_eq!(h.state().doc().cursor, 1300, "by itself");
    h.state_mut().save_session();
    drop(h);
    let h = open(vec![]);
    assert_eq!((text(&h), h.state().doc().cursor), (ten(50), 1300), "the next start");
}

/// A tab that cannot be read has nothing to lose: closing does not ask.
#[test]
fn w1_related_another_encoding_for_a_missing_file() {
    let g = Gone::missing("w1i");
    let mut h = g.start();
    h.state_mut().actions.push(Action::ConvertEncoding(encoding_rs::UTF_16LE, true));
    h.run_steps(3);
    press(&mut h, C, Key::W);
    h.run_steps(3);
    assert!(h.state().confirm_close.is_none(), "asks to save an empty tab that cannot be saved");
    assert!(!g.path.exists());
}

// ------------------------------------------------------------------ 2: `shirusu a.txt` for the file of such a tab

/// It is a new file: what is typed can be saved there.
fn becomes_a_new_file(h: &mut H, p: &std::path::Path, tabs: usize) {
    h.run_steps(3);
    assert_eq!(h.state().doc().path.as_deref(), Some(p), "another tab is shown");
    type_str(h, "new text");
    press(h, C, Key::S);
    h.run_steps(3);
    assert_eq!(std::fs::read_to_string(p).ok().as_deref(), Some("new text"), "text {:?}, said {:?}", text(h), said(h));
    assert_eq!(h.state().docs.len(), tabs, "tabs");
    assert!(!h.state().doc().is_dirty() && h.state().asks.is_empty());
}
#[test]
fn w2_the_path_of_a_missing_file_makes_a_new_one() {
    let g = Gone::missing("w2a");
    let mut h = g.start();
    h.state_mut().open_paths(vec![g.path.clone()]);
    becomes_a_new_file(&mut h, &g.path, 1);
}
/// The program was not running yet.
#[test]
fn w2_the_same_on_the_command_line() {
    let g = Gone::missing("w2b");
    let mut h = open(vec![g.path.clone()]);
    becomes_a_new_file(&mut h, &g.path, 1);
}
/// Another tab is shown, so this one was not even tried.
#[test]
fn w2_the_same_for_a_tab_in_the_background() {
    let b = file("w2c", "b.txt", "b\n");
    let g = Gone::new("w2c", "a.txt", &[b.clone()]);
    std::fs::remove_file(&g.path).unwrap();
    let mut h = open(vec![b]);
    assert_eq!(h.state().docs.len(), 2, "test setup");
    h.state_mut().open_paths(vec![g.path.clone()]);
    becomes_a_new_file(&mut h, &g.path, 2);
}

/// Recent files, the folder panel and "reopen" never make a file.
#[test]
fn w2_guard_opening_it_again_from_a_list_makes_nothing() {
    let g = Gone::missing("w2d");
    let mut h = g.start();
    h.state_mut().actions.push(Action::OpenAgain(g.path.clone()));
    h.run_steps(3);
    type_str(&mut h, "new text");
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert!(!g.path.exists() && h.state().docs.len() == 1);
}

/// Files that are there but cannot be read must never be taken for new ones.
#[test]
fn w2_guard_a_file_that_may_not_be_read_is_not_replaced() {
    use std::os::unix::fs::PermissionsExt;
    let g = Gone::new("w2e", "a.txt", &[]);
    std::fs::write(&g.path, "secret").unwrap();
    std::fs::set_permissions(&g.path, std::fs::Permissions::from_mode(0o200)).unwrap();
    if std::fs::read(&g.path).is_err() {
        let mut h = g.start();
        h.state_mut().open_paths(vec![g.path.clone()]);
        h.run_steps(3);
        type_str(&mut h, "new text");
        press(&mut h, C, Key::S);
        h.run_steps(3);
        assert!(h.state().doc().load_error.is_some());
    }
    std::fs::set_permissions(&g.path, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read_to_string(&g.path).unwrap(), "secret");
    // A link to nothing: opened without such a tab it is an error too.
    std::fs::remove_file(&g.path).unwrap();
    let to = g.path.with_file_name("nowhere.txt");
    std::os::unix::fs::symlink(&to, &g.path).unwrap();
    let mut h = g.start();
    h.state_mut().open_paths(vec![g.path.clone()]);
    h.run_steps(3);
    type_str(&mut h, "new text");
    press(&mut h, C, Key::S);
    assert!(!to.exists() && g.path.is_symlink());
}

/// The drive is connected after all: the old text is not written over unasked.
#[test]
fn w2_guard_the_old_file_comes_back() {
    let g = Gone::missing("w2f");
    let mut h = g.start();
    h.state_mut().open_paths(vec![g.path.clone()]);
    h.run_steps(3);
    type_str(&mut h, "new text");
    std::fs::write(&g.path, ten(50)).unwrap();
    settle(&mut h, 600);
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert!(std::fs::read_to_string(&g.path).unwrap().ends_with(&ten(50)), "the file that came back is lost");
}

/// Tabs that have a text are only shown.
#[test]
fn w2_guard_tabs_with_text_stay_as_they_are() {
    let (a, b) = (file("w2g", "a.txt", "aa\n"), file("w2g", "b.txt", "bb\n"));
    let mut h = open(vec![a.clone(), b.clone()]);
    show_tab(&mut h, &a);
    type_str(&mut h, "x");
    h.state_mut().save_session();
    drop(h);
    std::fs::remove_file(&a).unwrap();
    // Unsaved text of a file that is gone, and a file that is there but was not looked at.
    let mut h = open(vec![]);
    for (p, t) in [(&b, "bb\n"), (&a, "xaa\n")] {
        h.state_mut().open_paths(vec![p.clone()]);
        h.run_steps(3);
        assert_eq!((h.state().doc().path.as_ref(), text(&h).as_str()), (Some(p), t));
    }
    assert_eq!(h.state().docs.len(), 2);
    assert!(!a.exists());
    // Its file is there again when it is asked for.
    drop(h);
    let g = Gone::missing("w2h");
    let mut h = g.start();
    std::fs::write(&g.path, "it is back\n").unwrap();
    h.state_mut().open_paths(vec![g.path.clone()]);
    assert!(wait(&mut h, |h| text(h) == "it is back\n"), "{:?}", text(&h));
    assert!(!h.state().doc().is_dirty() && !h.state().doc().locked());
}

// ------------------------------------------------------------------ 3, 4, 11: the place in the reading view

fn long_md(n: usize) -> String {
    (0..n).map(|i| format!("## Part {i}\n\n{}\n\n- a\n- b\n- c\n\n```\ncode\nmore\n```\n\n", "Some words of text here. ".repeat(3 + (i * 7) % 40))).collect()
}
/// Waits until every height is known and nothing moves any more.
fn at_rest(h: &mut H) {
    let t = Instant::now();
    h.run_steps(3);
    while !h.state().md_preview.settled() && t.elapsed().as_secs() < 8 {
        h.run_steps(3);
    }
    h.run_steps(60);
}
/// Where the headings on the screen are.
fn shown(h: &H) -> Vec<(usize, i32)> {
    let name = |n: &egui_kittest::Node| n.accesskit_node().label().or(n.accesskit_node().value());
    h.query_all_by_label_contains("Part ").filter_map(|n| Some((name(&n)?.strip_prefix("Part ")?.parse().ok()?, n.rect().top() as i32))).filter(|(_, y)| (90..670).contains(y)).collect()
}
fn y_of(h: &H, label: &str) -> Option<f32> {
    h.query_all_by_label(label).next().map(|n| n.rect().top())
}
/// The first tab, in the reading view, with this heading at the top.
fn reading_at(h: &mut H, part: usize) -> Vec<(usize, i32)> {
    h.state_mut().doc_mut().md_reading = true;
    at_rest(h);
    h.state_mut().md_preview.go_to(&format!("part-{part}"));
    at_rest(h);
    let s = shown(h);
    assert_eq!(s.first().map(|s| s.0), Some(part), "test setup");
    s
}
/// A long page (shown) and a short one, both in the reading view.
fn two_pages(folder: &str, long: String) -> H {
    let mut h = open60(vec![file(folder, "a.md", long), file(folder, "b.md", "# Other\n\ntext\n")]);
    assert_eq!(h.state().docs.len(), 2, "test setup");
    h.state_mut().docs[0].md_reading = true;
    h.state_mut().docs[1].md_reading = true;
    h.state_mut().active = 0;
    at_rest(&mut h);
    h
}
/// To the other tab for a moment, and back.
fn look_away(h: &mut H) {
    h.state_mut().active = 1;
    h.run_steps(20);
    assert!(h.query_by_label("Other").is_some(), "test setup");
    h.state_mut().active = 0;
}
/// Within a few points: nobody sees that, but it must not add up.
fn close(before: &[(usize, i32)], now: &[(usize, i32)]) -> bool {
    before.iter().zip(now).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() <= 6) && !now.is_empty()
}
fn same_place(before: &[(usize, i32)], now: &[(usize, i32)], why: &str) {
    assert!(close(before, now), "{why}: before {before:?}, now {now:?}");
}

/// Short words in long lists: far higher than one would guess from the text.
fn lists_md(n: usize) -> String {
    (0..n).map(|i| format!("## Part {i}\n\n{}\n", "- a\n".repeat(4 + i * 7 % 9))).collect::<String>() + "the last line\n"
}

/// Pages of several lengths: the heights are found out over one frame or over many.
#[test]
fn w3_the_end_of_the_page_after_a_look_at_another_tab() {
    let mut bad = Vec::new();
    for n in [10, 40, 150] {
        let mut h = two_pages(&format!("w3a{n}"), lists_md(n));
        press(&mut h, N, Key::End);
        at_rest(&mut h);
        let y = y_of(&h, "the last line").expect("test setup: not at the end");
        look_away(&mut h);
        at_rest(&mut h);
        let now = y_of(&h, "the last line");
        if now.is_none_or(|n| (n - y).abs() > 6.0) {
            bad.push(format!("{n} parts: the last line was at {y}, now at {now:?}; {:?}", shown(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn w3_many_looks_at_another_tab() {
    let mut bad = Vec::new();
    for n in [16, 150] {
        let mut h = two_pages(&format!("w3b{n}"), lists_md(n));
        let before = reading_at(&mut h, n / 2);
        for _ in 0..5 {
            look_away(&mut h);
            at_rest(&mut h);
        }
        let now = shown(&h);
        if !close(&before, &now) {
            bad.push(format!("{n} parts: before {before:?}, now {now:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn w3_zooming_in_and_out_many_times() {
    let mut h = two_pages("w3c", long_md(200));
    let before = reading_at(&mut h, 100);
    for _ in 0..5 {
        for k in [Key::Equals, Key::Minus] {
            press(&mut h, C, k);
            at_rest(&mut h);
        }
    }
    assert_eq!(h.state().settings.editor.font_size, 14.0, "test setup");
    let now = shown(&h);
    same_place(&before, &now, "after zooming in and out five times");
}

/// The same place in the middle of a long paragraph, and after the plain text.
#[test]
fn w3_guard_one_look_and_the_plain_text() {
    let mut h = two_pages("w3d", long_md(30));
    reading_at(&mut h, 12);
    press(&mut h, N, Key::ArrowDown);
    at_rest(&mut h);
    let before = shown(&h);
    press(&mut h, C, Key::E);
    assert!(!h.state().reading(), "test setup");
    press(&mut h, C, Key::E);
    at_rest(&mut h);
    same_place(&before, &shown(&h), "after the plain text");
    // Still to be scrolled afterwards, by the wheel and by keys.
    look_away(&mut h);
    at_rest(&mut h);
    let from = shown(&h);
    press(&mut h, N, Key::PageDown);
    at_rest(&mut h);
    assert_ne!(shown(&h), from, "Page Down does nothing");
    let from = shown(&h);
    mouse(&mut h, pos2(500.0, 400.0), None);
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -3.0), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
    h.run_steps(30);
    assert_ne!(shown(&h), from, "the wheel does nothing");
}

/// Lines enough for three windows, and what comes after them.
fn plain_md(after: &str) -> String {
    format!("first line\n\n{}{after}", "text words\n\n".repeat(60))
}
fn reader60(folder: &str, t: String) -> H {
    let mut h = open60(vec![file(folder, "a.md", t)]);
    h.state_mut().doc_mut().md_reading = true;
    at_rest(&mut h);
    h
}
/// Where the text is in each of the next frames.
fn film(h: &mut H, label: &str, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|_| {
            h.run_steps(1);
            y_of(h, label).unwrap_or(-1000.0)
        })
        .collect()
}

/// The page ends where it ends: the last line never goes higher than there.
#[test]
fn w4_scroll_keys_at_the_end_of_a_page() {
    let mut h = reader60("w4a", plain_md("the last line\n"));
    press(&mut h, N, Key::End);
    at_rest(&mut h);
    let y = y_of(&h, "the last line").expect("test setup");
    let mut bad = Vec::new();
    // At the end, and less than a page before it.
    for before in [0, 2] {
        for (m, k) in [(N, Key::PageDown), (N, Key::Space), (N, Key::ArrowDown), (N, Key::End)] {
            press(&mut h, N, Key::End);
            at_rest(&mut h);
            for _ in 0..before {
                press(&mut h, N, Key::ArrowUp);
            }
            at_rest(&mut h);
            h.key_press_modifiers(m, k);
            let highest = film(&mut h, "the last line", 90).into_iter().fold(f32::INFINITY, f32::min);
            if highest < y - 2.0 {
                bad.push(format!("{before} lines before the end, {k:?}: up to {highest}"));
            }
        }
    }
    assert!(bad.is_empty(), "the last line belongs at {y}; {bad:#?}");
}

/// A link to a heading that cannot be at the top, as the page ends before.
#[test]
fn w4_going_to_a_heading_near_the_end() {
    let mut h = reader60("w4b", format!("[go](#end-part)\n\n{}", plain_md("## End part\n\nthe last line\n")));
    press(&mut h, N, Key::End);
    at_rest(&mut h);
    let y = y_of(&h, "End part").expect("test setup");
    press(&mut h, N, Key::Home);
    at_rest(&mut h);
    let p = h.get_by_role_and_label(egui::accesskit::Role::Link, "go").rect().center();
    click(&mut h, p);
    let mut seen = film(&mut h, "End part", 90);
    seen.retain(|y| *y > -999.0);
    let (highest, last) = (seen.iter().copied().fold(f32::INFINITY, f32::min), seen.last().copied());
    assert!(last.is_some_and(|l| (l - y).abs() < 2.0), "it rests at {last:?}, not at {y}");
    assert!(highest > y - 2.0, "it belongs at {y} and was at {highest}");
}

/// What is clicked right after a jump is hit.
#[test]
fn w4_a_link_right_after_page_down_at_the_end() {
    let mut h = reader60("w4c", plain_md("[top](#top) last\n"));
    press(&mut h, N, Key::End);
    at_rest(&mut h);
    press(&mut h, N, Key::PageDown);
    h.run_steps(8);
    let p = h.get_by_role_and_label(egui::accesskit::Role::Link, "top").rect().center();
    mouse(&mut h, p, None);
    mouse(&mut h, p, Some(true));
    // The button is down for a tenth of a second.
    h.run_steps(6);
    mouse(&mut h, p, Some(false));
    at_rest(&mut h);
    assert!(y_of(&h, "first line").is_some(), "the link was not followed");
}

#[test]
fn w4_guard_the_rest_of_the_page() {
    let mut h = reader60("w4d", plain_md(&format!("## Middle\n\n{}the last line\n", "more words\n\n".repeat(60))));
    let top = y_of(&h, "first line").unwrap();
    for k in [Key::ArrowUp, Key::PageUp, Key::Home] {
        h.key_press(k);
        let ys = film(&mut h, "first line", 40);
        assert!(ys.iter().all(|y| (y - top).abs() < 1.0), "{k:?} at the top: {ys:?}");
    }
    // A heading in the middle comes to the top of the window.
    h.state_mut().md_preview.go_to("middle");
    at_rest(&mut h);
    let y = y_of(&h, "Middle").unwrap();
    assert!((85.0..150.0).contains(&y), "{y}");
    // Page by page the end is reached, and nothing is left below it.
    let mut n = 0;
    while y_of(&h, "the last line").is_none_or(|y| y > 670.0) && n < 40 {
        press(&mut h, N, Key::PageDown);
        at_rest(&mut h);
        n += 1;
    }
    press(&mut h, N, Key::End);
    at_rest(&mut h);
    let y = y_of(&h, "the last line").unwrap();
    assert!((400.0..650.0).contains(&y), "{y}");
    mouse(&mut h, pos2(500.0, 400.0), None);
    for _ in 0..5 {
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -9.0), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
        h.run_steps(20);
    }
    assert!((y_of(&h, "the last line").unwrap() - y).abs() < 2.0, "the wheel gets further than the End key");
}

/// A page that fits into the window has nowhere to go.
#[test]
fn w4_guard_a_short_page_stays() {
    let mut h = reader60("w4e", "first line\n\nmore\n".into());
    let top = y_of(&h, "first line").unwrap();
    for k in [Key::PageDown, Key::Space, Key::ArrowDown, Key::End, Key::PageUp, Key::Home] {
        h.key_press(k);
        let ys = film(&mut h, "first line", 30);
        assert!(ys.iter().all(|y| (y - top).abs() < 1.0), "{k:?}: {ys:?}");
    }
}

/// The key does the same as when one waits a moment first.
#[test]
fn w11_a_scroll_key_right_after_coming_back() {
    let mut bad = Vec::new();
    let mut h = two_pages("w11a", long_md(200));
    for k in [Key::ArrowDown, Key::PageDown, Key::PageUp] {
        let mut went = Vec::new();
        for wait in [true, false] {
            reading_at(&mut h, 100);
            look_away(&mut h);
            if wait {
                at_rest(&mut h);
            } else {
                h.run_steps(1);
            }
            press(&mut h, N, k);
            at_rest(&mut h);
            went.push(shown(&h));
        }
        if went[0].iter().zip(&went[1]).any(|(a, b)| a.0 != b.0 || (a.1 - b.1).abs() > 40) {
            bad.push(format!("{k:?}: {:?} instead of {:?}", went[1], went[0]));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn w11_the_end_key_before_the_page_is_measured() {
    let mut h = two_pages("w11b", lists_md(1000));
    // Seen for the first time, and coming back.
    for first in [true, false] {
        if first {
            let p = file("w11b", "c.md", lists_md(1000));
            h.state_mut().open_paths(vec![p]);
            h.state_mut().doc_mut().md_reading = true;
        } else {
            look_away(&mut h);
        }
        h.run_steps(2);
        press(&mut h, N, Key::End);
        at_rest(&mut h);
        assert!(y_of(&h, "the last line").is_some_and(|y| y < 650.0), "first {first}: it stops at {:?}", shown(&h));
        // And it is not held there.
        press(&mut h, N, Key::PageUp);
        at_rest(&mut h);
        assert!(y_of(&h, "the last line").is_none_or(|y| y > 650.0), "it stays at the end");
    }
}

/// The page gets narrower and wider while the button is down.
#[test]
fn w11_dragging_the_edge_of_the_folder_panel() {
    // Paragraphs only: each of them gets higher as the page gets narrower.
    let t: String = (0..300).map(|i| format!("## Part {i}\n\n{}\n\n", "Some words of text here. ".repeat(30 + (i * 7) % 20))).collect();
    let f = file("w11c", "a.md", t);
    let mut h = open60(vec![f.clone()]);
    h.state_mut().open_paths(vec![f.parent().unwrap().to_path_buf()]);
    settle(&mut h, 200);
    let mut bad = Vec::new();
    for by in [5.0f32, -5.0] {
        let before = reading_at(&mut h, 100);
        let edge = (150..700).map(|x| pos2(x as f32, 400.0)).find(|p| {
            mouse(&mut h, *p, None);
            matches!(h.output().platform_output.cursor_icon, egui::CursorIcon::ResizeHorizontal | egui::CursorIcon::ResizeEast | egui::CursorIcon::ResizeWest)
        });
        let p = edge.expect("test setup: no edge");
        mouse(&mut h, p, Some(true));
        for i in 1..30 {
            mouse(&mut h, p + vec2(i as f32 * by, 0.0), None);
        }
        mouse(&mut h, p + vec2(29.0 * by, 0.0), Some(false));
        at_rest(&mut h);
        let now = shown(&h);
        if !now.iter().any(|n| n.0 == 100 && (n.1 - before[0].1).abs() <= 15) {
            bad.push(format!("{by}: before {before:?}, now {now:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Nothing holds the page while one scrolls.
#[test]
fn w11_guard_the_scroll_bar_and_wheel_right_after_coming_back() {
    let mut h = two_pages("w11d", long_md(200));
    let before = reading_at(&mut h, 100);
    look_away(&mut h);
    h.run_steps(2);
    mouse(&mut h, pos2(500.0, 400.0), None);
    for _ in 0..10 {
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -9.0), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
        h.run_steps(5);
    }
    at_rest(&mut h);
    let now = shown(&h);
    assert!(now[0].0 > before[0].0, "the wheel: {before:?} -> {now:?}");
    // The scroll bar, from the bottom to the top.
    look_away(&mut h);
    h.run_steps(2);
    let x = 995.0;
    mouse(&mut h, pos2(x, 380.0), None);
    mouse(&mut h, pos2(x, 380.0), Some(true));
    for i in 0..20 {
        mouse(&mut h, pos2(x, 380.0 - i as f32 * 20.0), None);
    }
    mouse(&mut h, pos2(x, 0.0), Some(false));
    at_rest(&mut h);
    assert!(shown(&h)[0].0 < 20, "the bar: {:?}", shown(&h));
}

// ------------------------------------------------------------------ 5: the mouse in the find bar

/// The find bar with this in it, typed as one does.
fn finding(folder: &str, t: &str, k: Key, what: &str) -> H {
    let mut h = open60(vec![file(folder, "a.txt", t)]);
    press(&mut h, C, k);
    type_str(&mut h, what);
    assert!(h.state().find_open && h.state().search.query.text == what, "test setup");
    h
}
/// The last with this name: the bar is drawn after the menus.
fn button(h: &H, label: &str) -> egui::Pos2 {
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("test setup: no {label}")).rect().center()
}
fn field(h: &H, i: usize) -> egui::Rect {
    h.query_all_by_role(egui::accesskit::Role::TextInput).nth(i).expect("test setup: no such field").rect()
}

/// b) A check box between two letters: the search goes on where it was.
#[test]
fn w5_typing_on_after_a_check_box() {
    let t = "foo one\nfoo two\n";
    let mut bad = Vec::new();
    for (i, b) in ["Match case", "Whole word", "Regular expression"].into_iter().enumerate() {
        let mut h = finding(&format!("w5a{i}"), t, Key::F, "fo");
        let p = button(&h, b);
        click(&mut h, p);
        let q = &h.state().search.query;
        assert!([q.case, q.whole_word, q.regex][i], "test setup: {b} is not on");
        type_str(&mut h, "o");
        if text(&h) != t || h.state().search.query.text != "foo" {
            bad.push(format!("{b}: searching {:?}, the text is {:?}", h.state().search.query.text, text(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// a) An arrow, and on with Enter.
#[test]
fn w5_enter_after_an_arrow() {
    let t = "cat dog cat bird cat fish cat\n";
    let mut bad = Vec::new();
    for (i, (b, want)) in [("Next (Enter)", 17), ("Previous (Shift+Enter)", 0)].into_iter().enumerate() {
        let mut h = finding(&format!("w5b{i}"), t, Key::F, "cat");
        let p = button(&h, b);
        click(&mut h, p);
        press(&mut h, N, Key::Enter);
        // Enter goes to the next one, whichever arrow it was.
        if text(&h) != t || h.state().doc().selection().0 != want {
            bad.push(format!("arrow {i}: at {:?}, the text is {:?}", h.state().doc().selection(), text(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The rest of the bar: nothing that is typed next goes over the match.
#[test]
fn w5_typing_after_a_click_anywhere_in_the_bar() {
    let t = "foo one\nfoo two\n";
    let mut bad = Vec::new();
    let mut check = |h: &mut H, what: &str| {
        type_str(h, "z");
        if text(h) != t {
            bad.push(format!("{what}: {:?}", text(h)));
        } else if !(h.state().search.query.text.clone() + &h.state().search.replace).contains('z') {
            bad.push(format!("{what}: what is typed goes nowhere"));
        }
    };
    let mut h = finding("w5c1", t, Key::F, "foo");
    let p = button(&h, "Toggle replace");
    click(&mut h, p);
    assert!(h.state().replace_open, "test setup");
    check(&mut h, "opening the replace row");
    let mut h = finding("w5c2", t, Key::H, "foo");
    let p = button(&h, "Toggle replace");
    click(&mut h, p);
    assert!(!h.state().replace_open, "test setup");
    check(&mut h, "closing the replace row");
    let mut h = finding("w5c3", t, Key::F, "foo");
    let p = button(&h, "1/2");
    click(&mut h, p);
    check(&mut h, "the count");
    // The empty part to the left of the replace field.
    let mut h = finding("w5c4", t, Key::H, "foo");
    let r = field(&h, 1);
    click(&mut h, r.left_center() - vec2(14.0, 0.0));
    check(&mut h, "beside the replace field");
    assert!(bad.is_empty(), "{bad:#?}");
}

/// c) The buttons that replace.
#[test]
fn w5_keys_after_replace_and_replace_all() {
    let t = "cat dog cat bird cat fish cat\n";
    let mut bad = Vec::new();
    for (i, b) in ["Replace", "Replace All"].into_iter().enumerate() {
        for enter in [false, true] {
            let mut h = finding(&format!("w5d{i}{enter}"), t, Key::H, "cat");
            let r = field(&h, 1);
            click(&mut h, r.center());
            type_str(&mut h, "cow");
            let p = button(&h, b);
            click(&mut h, p);
            let after = text(&h);
            assert_eq!(after.matches("cow").count(), [1, 4][i], "test setup: {after:?}");
            if enter {
                press(&mut h, N, Key::Enter);
            } else {
                type_str(&mut h, "z");
            }
            // Enter may replace the next one, or look for it. It types nothing.
            let now = text(&h);
            let fine = now == after || enter && now == after.replacen("cat", "cow", 1);
            if !fine {
                bad.push(format!("{b}, then {}: {now:?}", if enter { "Enter" } else { "a letter" }));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Clicks that do mean the text, and the ways out of the bar.
#[test]
fn w5_guard_where_the_keyboard_goes() {
    let t = "foo one\nfoo two\nlast\n";
    let mut h = finding("w5e", t, Key::H, "foo");
    // Into the text, with the bar still open.
    let p = at(&h, 2, 0);
    click(&mut h, p);
    type_str(&mut h, "x");
    assert_eq!((text(&h).as_str(), h.state().find_open), ("foo one\nfoo two\nxlast\n", true));
    press(&mut h, C, Key::Z);
    // The fields themselves.
    let r = field(&h, 1);
    click(&mut h, r.center());
    type_str(&mut h, "bar");
    let r = field(&h, 0);
    click(&mut h, r.right_center() - vec2(4.0, 0.0));
    type_str(&mut h, "!");
    assert_eq!((h.state().search.replace.as_str(), h.state().search.query.text.as_str(), text(&h).as_str()), ("bar", "foo!", t));
    // Ctrl+F marks what is there, so it is typed over.
    press(&mut h, C, Key::F);
    type_str(&mut h, "foo");
    assert_eq!(h.state().search.query.text, "foo");
    // Out with Esc after a click on a check box, and with the cross.
    let p = button(&h, "Match case");
    click(&mut h, p);
    press(&mut h, N, Key::Escape);
    assert!(!h.state().find_open);
    press(&mut h, C, Key::End);
    type_str(&mut h, "1");
    press(&mut h, C, Key::F);
    let p = button(&h, "Close (Esc)");
    click(&mut h, p);
    assert!(!h.state().find_open);
    press(&mut h, C, Key::End);
    type_str(&mut h, "2");
    assert_eq!(text(&h), format!("{t}12"));
}

// ------------------------------------------------------------------ 6: the column for Up and Down

/// Puts 0 into the column that is aimed for, does something that moves the
/// cursor, and presses Down (or Up): the column stays the one the cursor was in.
fn column_after(folder: &str, cases: Vec<Step>) {
    let mut bad = Vec::new();
    // Every line is as long as the others.
    let mut h = open60(vec![file(folder, "a.txt", ten(60))]);
    for (name, f) in cases {
        for k in [Key::ArrowDown, Key::ArrowUp] {
            // A new document, as if it had just been opened.
            let d = Document::from_text(ten(60), None, "t".into());
            h.state_mut().docs[0] = d;
            h.state_mut().find_open = false;
            h.state_mut().search.query.text.clear();
            h.state_mut().last_find_query = Default::default();
            h.run_steps(2);
            let p = at(&h, 5, 0);
            click(&mut h, p);
            press(&mut h, N, Key::ArrowDown);
            assert_eq!(lc(&h), (6, 0), "test setup");
            f(&mut h);
            h.run_steps(2);
            let from = lc(&h);
            assert!(from.1 > 0, "test setup: {name} leaves the cursor in the first column");
            let e = h.state().editor.id();
            h.ctx.memory_mut(|m| m.request_focus(e));
            h.run_steps(1);
            press(&mut h, N, k);
            let to = lc(&h);
            if to.1 != from.1 || to.0 == from.0 {
                bad.push(format!("{name}: from {from:?} with {k:?} to {to:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
fn search(h: &mut H, what: &str, m: Modifiers) {
    h.state_mut().search.query.text = what.into();
    press(h, m, Key::F3);
}
#[test]
fn w6_after_finding() {
    column_after(
        "w6a",
        vec![
            step("F3", |h| search(h, "030 alpha", N)),
            step("Shift+F3", |h| search(h, "002 alpha", S)),
            step("typing in the find bar", |h| {
                press(h, C, Key::F);
                type_str(h, "030 al");
                press(h, N, Key::Escape);
            }),
            step("Enter in the find bar", |h| {
                press(h, C, Key::F);
                type_str(h, "alpha");
                press(h, N, Key::Enter);
                press(h, N, Key::Enter);
                press(h, N, Key::Escape);
            }),
        ],
    );
}
#[test]
fn w6_after_going_to_a_place() {
    column_after(
        "w6b",
        vec![
            step("Ctrl+G 20:10", |h| {
                press(h, C, Key::G);
                type_str(h, "20:10");
                press(h, N, Key::Enter);
            }),
            step("a double click", |h| clicks(h, at(h, 9, 16), 2)),
            step("Shift and a click", |h| {
                let p = at(h, 9, 12);
                h.run_steps(40);
                h.event(egui::Event::ModifiersChanged(S));
                h.event(egui::Event::PointerMoved(p));
                for pressed in [true, false] {
                    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: S });
                }
                h.event(egui::Event::ModifiersChanged(N));
                h.run_steps(2);
            }),
        ],
    );
}
#[test]
fn w6_after_undo_and_redo() {
    let edit = |h: &mut H| {
        press(h, N, Key::End);
        type_str(h, "xx");
        press(h, C, Key::Home);
        press(h, N, Key::ArrowDown);
    };
    column_after(
        "w6c",
        vec![
            step("undo", move |h| {
                edit(h);
                press(h, C, Key::Z);
            }),
            step("redo of a change in the middle", |h| {
                let p = at(h, 9, 8);
                click(h, p);
                type_str(h, "x");
                press(h, N, Key::Backspace);
                press(h, C, Key::Z);
                press(h, C, Key::Z);
                press(h, C, Key::Home);
                press(h, N, Key::ArrowDown);
                press(h, C, Key::Y);
            }),
        ],
    );
}
/// The other way round: aimed for column 12, and the cursor put into the first.
#[test]
fn w6_after_selecting_lines_and_everything() {
    let mut h = open60(vec![file("w6f", "a.txt", ten(20))]);
    let mut bad = Vec::new();
    let aim = |h: &mut H| {
        h.state_mut().doc_mut().scroll_line = 0;
        h.run_steps(1);
        let p = at(h, 5, 12);
        click(h, p);
        press(h, N, Key::ArrowDown);
        assert_eq!(lc(h), (6, 12), "test setup");
    };
    aim(&mut h);
    let p = pos2(area(&h).left() + 8.0, at(&h, 9, 0).y);
    click(&mut h, p);
    assert_eq!(lc(&h), (10, 0), "test setup");
    press(&mut h, N, Key::ArrowDown);
    if lc(&h) != (11, 0) {
        bad.push(format!("a click on a line number, then Down: {:?}", lc(&h)));
    }
    aim(&mut h);
    press(&mut h, C, Key::A);
    assert_eq!(lc(&h), (20, 0), "test setup");
    press(&mut h, N, Key::ArrowUp);
    if lc(&h) != (19, 0) {
        bad.push(format!("Ctrl+A, then Up: {:?}", lc(&h)));
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What has always been right: other keys, and commands that change the text.
#[test]
fn w6_guard_after_other_commands() {
    let mut all: Vec<Step> = vec![step("typing", |h| type_str(h, "abc")), step("End", |h| press(h, N, Key::End)), step("Ctrl+Right", |h| press(h, C, Key::ArrowRight)), step("pasting", |h| h.event(egui::Event::Paste("one\ntwo".into())))];
    all.push(step("Tab", |h| press(h, N, Key::Tab)));
    all.push(step("replacing", |h| {
        h.state_mut().search.query.text = "alpha".into();
        h.state_mut().search.replace = "omega".into();
        h.state_mut().replace_one();
        press(h, N, Key::ArrowRight);
    }));
    for c in [Cmd::Upper, Cmd::Duplicate, Cmd::MoveDown, Cmd::MoveUp, Cmd::ToggleComment] {
        all.push(step(c.label(), move |h| {
            press(h, N, Key::End);
            press(h, C, Key::ArrowLeft);
            run(h, c);
        }));
    }
    // Lines that got longer or shorter are not all as long as the others.
    all.retain(|(n, _)| n != "End");
    column_after("w6d", all);
}
/// The column is remembered over short lines, by pages, with Shift, and while
/// only the view moves.
#[test]
fn w6_guard_the_column_is_kept_while_moving() {
    let mut h = open60(vec![file("w6e", "a.txt", format!("{}ab\n\n{}", ten(4), ten(80)))]);
    for m in [N, S] {
        let p = at(&h, 3, 12);
        click(&mut h, p);
        for want in [(4, 2), (5, 0), (6, 12), (7, 12)] {
            press(&mut h, m, Key::ArrowDown);
            assert_eq!(lc(&h), want, "{m:?} Down");
        }
        for want in [(6, 12), (5, 0), (4, 2), (3, 12)] {
            press(&mut h, m, Key::ArrowUp);
            assert_eq!(lc(&h), want, "{m:?} Up");
        }
        press(&mut h, m, Key::ArrowDown);
        // Ctrl+Down and the wheel only scroll.
        press(&mut h, C, Key::ArrowDown);
        press(&mut h, C, Key::ArrowUp);
        press(&mut h, m, Key::PageDown);
        assert_eq!(lc(&h).1, 12, "{m:?} Page Down");
        press(&mut h, m, Key::PageUp);
        assert_eq!(lc(&h), (4, 2), "{m:?} Page Up");
        press(&mut h, m, Key::ArrowUp);
        assert_eq!(lc(&h), (3, 12));
        h.state_mut().doc_mut().scroll_line = 0;
        h.run_steps(1);
    }
}

// ------------------------------------------------------------------ 7: double clicks beside words

const SIGNS: &str = "foo();\nbar  baz == 3\n\nlast word\n    indented\nend";

/// A line break is never selected, so typing or Delete does not join lines.
#[test]
fn w7_a_double_click_does_not_take_the_line_break() {
    let mut h = open60(vec![file("w7a", "a.txt", SIGNS)]);
    let mut bad = Vec::new();
    for (what, l, c) in [("right of foo();", 0, 30), ("in an empty line", 2, 0), ("right of an empty line", 2, 20), ("right of a word", 3, 40), ("right of the last line", 5, 20), ("below the text", 9, 4)] {
        let p = at(&h, l, c) + vec2(3.0, 0.0);
        clicks(&mut h, p, 2);
        if selected(&h).contains('\n') {
            bad.push(format!("{what}: selects {:?}", selected(&h)));
        }
        type_str(&mut h, "x");
        if text(&h).lines().count() != SIGNS.lines().count() {
            bad.push(format!("{what}, then x: {:?}", text(&h)));
        }
        while h.state().doc().can_undo() {
            press(&mut h, C, Key::Z);
        }
        assert_eq!(text(&h), SIGNS, "test setup");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// A whole run of signs or of spaces, as in Notepad++.
#[test]
fn w7_a_double_click_takes_the_whole_run() {
    let mut h = open60(vec![file("w7b", "a.txt", SIGNS)]);
    let mut bad = Vec::new();
    for (l, c, want) in [(1, 9, "=="), (1, 10, "=="), (4, 1, "    "), (0, 4, "();")] {
        let p = at(&h, l, c) + vec2(3.0, 0.0);
        clicks(&mut h, p, 2);
        if selected(&h) != want {
            bad.push(format!("line {l}, column {c}: {:?} instead of {want:?}", selected(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// F3 looks for the word at the cursor when nothing was searched yet.
#[test]
fn w7_related_f3_in_an_empty_line() {
    for (i, line) in [2, 0].into_iter().enumerate() {
        let mut h = open60(vec![file(&format!("w7c{i}"), "a.txt", SIGNS)]);
        let p = at(&h, line, 30);
        click(&mut h, p);
        press(&mut h, N, Key::F3);
        assert!(!h.state().search.query.text.contains('\n'), "it looks for a line break");
        assert!(!selected(&h).contains('\n'), "{:?}", selected(&h));
    }
}

#[test]
fn w7_guard_words() {
    let mut h = open60(vec![file("w7d", "a.txt", SIGNS)]);
    // In a word, at its last letter, right of the line's last word, one sign.
    for (l, c, want) in [(0, 1, "foo"), (0, 2, "foo"), (1, 6, "baz"), (3, 40, "word"), (5, 1, "end"), (1, 12, "3"), (4, 6, "indented")] {
        let p = at(&h, l, c) + vec2(3.0, 0.0);
        clicks(&mut h, p, 2);
        assert_eq!(selected(&h), want, "line {l}, column {c}");
    }
    // Three clicks take the line, with its end.
    let p = at(&h, 1, 6);
    clicks(&mut h, p, 3);
    assert_eq!(selected(&h), "bar  baz == 3\n");
    // F3 with the cursor in a word, then upper case for it.
    h.state_mut().search.query.text.clear();
    let p = at(&h, 3, 1);
    click(&mut h, p);
    press(&mut h, N, Key::F3);
    assert_eq!((h.state().search.query.text.as_str(), selected(&h).as_str()), ("last", "last"));
    let p = at(&h, 3, 6);
    click(&mut h, p);
    run(&mut h, Cmd::Upper);
    assert_eq!(text(&h), SIGNS.replace("word", "WORD"));
}

// ------------------------------------------------------------------ 8: Shift+Delete, Ctrl+Insert, Shift+Insert

/// Presses the keys and says what was copied, and whether the clipboard was asked for.
fn clipboard(h: &mut H, m: Modifiers, k: Key) -> (Vec<String>, bool) {
    // As a keyboard has it here: `command` is the Ctrl key.
    let m = Modifiers { ctrl: m.command, ..m };
    let (mut all, mut asked) = (Vec::new(), false);
    for e in [egui::Event::ModifiersChanged(m), key(k, true, m), key(k, false, m), egui::Event::ModifiersChanged(N)] {
        h.event(e);
        h.step();
        for _ in 0..2 {
            all.extend(copied(h));
            asked |= h.output().viewport_output.values().any(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::RequestPaste)));
            h.step();
        }
    }
    (all, asked)
}
/// What is deleted with Shift+Delete can be pasted again.
#[test]
fn w8_shift_delete_cuts() {
    let mut h = open60(vec![file("w8a", "a.txt", "one two\n")]);
    h.state_mut().doc_mut().select(0, 3);
    h.run_steps(1);
    let (c, _) = clipboard(&mut h, S, Key::Delete);
    assert_eq!((text(&h).as_str(), c), (" two\n", vec!["one".to_string()]));
    press(&mut h, C, Key::Z);
    assert_eq!(text(&h), "one two\n");
}
#[test]
fn w8_ctrl_insert_copies() {
    let mut h = open60(vec![file("w8b", "a.txt", "one two\n")]);
    h.state_mut().doc_mut().select(0, 3);
    h.run_steps(1);
    let (c, _) = clipboard(&mut h, C, Key::Insert);
    assert_eq!((text(&h).as_str(), c, h.state().doc().overwrite), ("one two\n", vec!["one".to_string()], false));
}
/// The window has to fetch the clipboard; what comes back is an ordinary paste.
#[test]
fn w8_shift_insert_asks_for_the_clipboard() {
    let mut h = open60(vec![file("w8c", "a.txt", "one two\n")]);
    let (_, asked) = clipboard(&mut h, S, Key::Insert);
    assert!(asked, "nothing is pasted");
    assert!(!h.state().doc().overwrite);
}
/// The find field is a text too.
#[test]
fn w8_related_the_same_in_the_find_field() {
    let mut h = finding("w8e", "one two\n", Key::F, "one");
    // Marks what is there.
    press(&mut h, C, Key::F);
    let mut bad = Vec::new();
    let (c, _) = clipboard(&mut h, C, Key::Insert);
    if c != ["one"] {
        bad.push(format!("Ctrl+Insert copies {c:?}"));
    }
    let (_, asked) = clipboard(&mut h, S, Key::Insert);
    if !asked {
        bad.push("Shift+Insert does nothing".into());
    }
    let (c, _) = clipboard(&mut h, S, Key::Delete);
    if c != ["one"] || !h.state().search.query.text.is_empty() {
        bad.push(format!("Shift+Delete copies {c:?}, left {:?}", h.state().search.query.text));
    }
    assert_eq!(text(&h), "one two\n");
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn w8_guard_the_other_delete_and_insert_keys() {
    let mut h = open60(vec![file("w8d", "a.txt", "one two three\n")]);
    // Delete alone does not touch the clipboard.
    h.state_mut().doc_mut().select(0, 3);
    h.run_steps(1);
    let (c, _) = clipboard(&mut h, N, Key::Delete);
    assert_eq!((text(&h).as_str(), c.len()), (" two three\n", 0));
    // Ctrl+Delete takes the word.
    press(&mut h, C, Key::Delete);
    assert_eq!(text(&h), "two three\n");
    // Without a selection Shift+Delete must not take a letter.
    let (_, _) = clipboard(&mut h, S, Key::Delete);
    assert!(["two three\n", ""].contains(&text(&h).as_str()), "{:?}", text(&h));
    let (c, asked) = clipboard(&mut h, N, Key::Insert);
    assert!(h.state().doc().overwrite && c.is_empty() && !asked);
    // A file that cannot be written: copied at most, never changed.
    let mut d = Document::from_text("one two\n".into(), None, "t".into());
    d.read_only = true;
    d.select(0, 3);
    h.state_mut().docs[0] = d;
    h.run_steps(1);
    clipboard(&mut h, S, Key::Delete);
    assert_eq!(text(&h), "one two\n");
}

// ------------------------------------------------------------------ 9: from the find field to the replace field

fn focused(h: &H) -> Option<String> {
    let n = h.query_all_by_label_contains("").find(|n| n.accesskit_node().is_focused())?;
    n.accesskit_node().label()
}
#[test]
fn w9_tab_goes_to_the_replace_field() {
    let t = "cat dog Cat\n";
    let mut h = finding("w9a", t, Key::H, "cat");
    press(&mut h, N, Key::Tab);
    type_str(&mut h, "cow");
    let s = &h.state().search;
    assert_eq!((s.query.text.as_str(), s.replace.as_str(), text(&h).as_str()), ("cat", "cow", t));
}
/// Enter after Tab, by the way of 9: it must not switch a check box.
#[test]
fn w9_find_tab_replace_enter() {
    let mut h = finding("w9b", "cat dog Cat\n", Key::H, "cat");
    press(&mut h, N, Key::Tab);
    type_str(&mut h, "cow");
    press(&mut h, N, Key::Enter);
    assert_eq!((text(&h).as_str(), h.state().search.query.case), ("cow dog Cat\n", false));
}
#[test]
fn w9_shift_tab_goes_back() {
    let mut h = finding("w9c", "cat dog Cat\n", Key::H, "ca");
    let r = field(&h, 1);
    click(&mut h, r.center());
    press(&mut h, S, Key::Tab);
    type_str(&mut h, "t");
    let s = &h.state().search;
    assert!(s.query.text.contains('t') && s.replace.is_empty(), "find {:?}, replace {:?}, text {:?}", s.query.text, s.replace, text(&h));
}
/// Goes on with Tab until the keyboard is in the text, or for 30 times.
fn tour(folder: &str, k: Key) -> (H, Vec<String>) {
    let mut h = finding(folder, "cat dog Cat\n", k, "cat");
    let mut seen = Vec::new();
    for _ in 0..30 {
        press(&mut h, N, Key::Tab);
        if h.ctx.memory(|m| m.focused()) == Some(h.state().editor.id()) {
            break;
        }
        seen.extend(focused(&h));
    }
    (h, seen)
}
/// Everything in the bar can still be reached with Tab.
#[test]
fn w9_guard_tab_reaches_the_rest() {
    for (k, more) in [(Key::F, &[][..]), (Key::H, &["Replace", "Replace All"])] {
        let (h, seen) = tour(&format!("w9d{k:?}"), k);
        let all = ["Match case", "Whole word", "Regular expression", "Previous (Shift+Enter)", "Next (Enter)", "Close (Esc)"];
        let missing: Vec<_> = all.iter().chain(more).filter(|b| !seen.iter().any(|s| s == *b)).collect();
        assert!(missing.is_empty(), "{k:?}: never at {missing:?}, only {seen:?}");
        assert_eq!(text(&h), "cat dog Cat\n");
    }
}
/// Tab after Tab, as somebody does who looks for the right place.
#[test]
fn w9_guard_tab_types_nothing_into_the_text() {
    let mut bad = Vec::new();
    for k in [Key::F, Key::H] {
        let mut h = finding(&format!("w9e{k:?}"), "cat dog Cat\n", k, "cat");
        for _ in 0..30 {
            press(&mut h, N, Key::Tab);
        }
        if text(&h) != "cat dog Cat\n" {
            bad.push(format!("{k:?}: {:?}", text(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ 10: several events in one frame

use egui::Event::PointerMoved as Moved;

/// The mouse is pressed and already moved on before the next frame.
#[test]
fn w10_selecting_starts_where_the_button_went_down() {
    let mut h = open60(vec![file("w10a", "a.txt", ten(50))]);
    let (p, q, r) = (at(&h, 3, 5), at(&h, 3, 9), at(&h, 3, 20));
    h.run_steps(40);
    frame(&mut h, vec![Moved(p)]);
    frame(&mut h, vec![btn(p, true), Moved(q)]);
    frame(&mut h, vec![Moved(r)]);
    frame(&mut h, vec![btn(r, false)]);
    h.run_steps(2);
    assert_eq!(selected(&h), "003 alpha beta ");
}
#[test]
fn w10_selecting_ends_where_the_button_went_up() {
    let mut h = open60(vec![file("w10b", "a.txt", ten(50))]);
    let (p, q, r) = (at(&h, 3, 5), at(&h, 3, 9), at(&h, 3, 20));
    h.run_steps(40);
    frame(&mut h, vec![Moved(p)]);
    frame(&mut h, vec![btn(p, true)]);
    frame(&mut h, vec![Moved(q)]);
    frame(&mut h, vec![Moved(r), btn(r, false)]);
    h.run_steps(2);
    assert_eq!(selected(&h), "003 alpha beta ");
}
/// The same with whole lines and whole words.
#[test]
fn w10_the_same_for_lines_and_words() {
    let mut h = open60(vec![file("w10c", "a.txt", ten(50))]);
    let x = area(&h).left() + 8.0;
    let (p, q) = (pos2(x, at(&h, 3, 0).y), pos2(x, at(&h, 6, 0).y));
    let mut bad = Vec::new();
    h.run_steps(40);
    frame(&mut h, vec![Moved(p)]);
    frame(&mut h, vec![btn(p, true), Moved(q)]);
    frame(&mut h, vec![btn(q, false)]);
    h.run_steps(2);
    if h.state().doc().selection() != (3 * 26, 7 * 26) {
        bad.push(format!("lines: {:?}", selected(&h)));
    }
    let (p, q) = (at(&h, 3, 11), at(&h, 3, 17));
    h.run_steps(40);
    for e in [vec![Moved(p)], vec![btn(p, true)], vec![btn(p, false)], vec![btn(p, true)], vec![Moved(q), btn(q, false)]] {
        frame(&mut h, e);
    }
    h.run_steps(2);
    if selected(&h) != "alpha beta" {
        bad.push(format!("words: {:?}", selected(&h)));
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn w10_guard_clicks_in_one_frame() {
    let mut h = open60(vec![file("w10d", "a.txt", ten(50))]);
    let (p, q) = (at(&h, 5, 11), at(&h, 8, 3));
    // A tap: everything at once. A hand that trembles.
    for e in [vec![Moved(p), btn(p, true), btn(p, false)], vec![Moved(p), btn(p, true), Moved(p + vec2(2.0, 1.0)), btn(p + vec2(2.0, 1.0), false)]] {
        h.run_steps(40);
        frame(&mut h, vec![Moved(q)]);
        frame(&mut h, e);
        h.run_steps(2);
        assert_eq!((lc(&h), selected(&h).as_str()), ((5, 11), ""));
    }
    // Two taps select the word.
    h.run_steps(40);
    for _ in 0..2 {
        frame(&mut h, vec![Moved(p), btn(p, true), btn(p, false)]);
    }
    h.run_steps(2);
    assert_eq!(selected(&h), "alpha");
    // The mouse goes on after the button is up: that is not selected.
    let (p, r, s) = (at(&h, 3, 5), at(&h, 3, 9), at(&h, 9, 9));
    h.run_steps(40);
    frame(&mut h, vec![Moved(p)]);
    frame(&mut h, vec![btn(p, true)]);
    frame(&mut h, vec![Moved(r)]);
    frame(&mut h, vec![btn(r, false), Moved(s)]);
    h.run_steps(3);
    assert_eq!(selected(&h), "003 ");
}

/// Alt+Z, with everything that belongs to it.
fn alt_z() -> Vec<egui::Event> {
    vec![egui::Event::ModifiersChanged(ALT), key(Key::Z, true, ALT), egui::Event::Text("z".into()), key(Key::Z, false, ALT), egui::Event::ModifiersChanged(N)]
}
#[test]
fn w10_alt_z_types_nothing_even_when_quick() {
    let mut h = open60(vec![file("w10e", "a.txt", "abc\n")]);
    frame(&mut h, alt_z());
    h.run_steps(2);
    assert_eq!((text(&h).as_str(), h.state().settings.editor.word_wrap), ("abc\n", true));
}
/// Letters before and after it are ordinary ones.
#[test]
fn w10_letters_around_alt_z_are_typed() {
    let mut h = open60(vec![file("w10f", "a.txt", "abc\n")]);
    let t = |s: &str| egui::Event::Text(s.into());
    // `1`, then Alt is held.
    frame(&mut h, vec![key(Key::Num1, true, N), t("1"), key(Key::Num1, false, N), egui::Event::ModifiersChanged(ALT)]);
    let mut e = alt_z().split_off(1);
    e.extend([key(Key::Num2, true, N), t("2"), key(Key::Num2, false, N)]);
    frame(&mut h, e);
    h.run_steps(2);
    assert_eq!((text(&h).as_str(), h.state().settings.editor.word_wrap), ("12abc\n", true));
}
#[test]
fn w10_guard_alt_z_with_a_frame_for_each_event() {
    let mut h = open60(vec![file("w10g", "a.txt", "abc\n")]);
    for e in alt_z() {
        frame(&mut h, vec![e]);
    }
    h.run_steps(2);
    assert_eq!((text(&h).as_str(), h.state().settings.editor.word_wrap), ("abc\n", true));
    type_str(&mut h, "z");
    assert_eq!(text(&h), "zabc\n");
}

/// Typing goes on in the frame after the shortcut, as it does when a frame takes long.
#[test]
fn w10_typing_right_after_a_shortcut() {
    let mut h = open60(vec![file("w10h", "a.txt", "abc\n")]);
    let mut bad = Vec::new();
    for (k, m) in [(Key::F, C), (Key::H, C), (Key::P, C), (Key::G, C), (Key::G, CS)] {
        frame(&mut h, vec![egui::Event::ModifiersChanged(m), key(k, true, m), key(k, false, m), egui::Event::ModifiersChanged(N)]);
        frame(&mut h, vec![egui::Event::Text("7".into())]);
        h.run_steps(3);
        if text(&h) != "abc\n" {
            bad.push(format!("{m:?} {k:?}: the text is {:?}", text(&h)));
        }
        press(&mut h, N, Key::Escape);
        press(&mut h, N, Key::Escape);
        h.state_mut().palette = None;
        h.state_mut().find_open = false;
        h.state_mut().docs[0] = Document::from_text("abc\n".into(), None, "t".into());
        h.run_steps(3);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn w10_guard_typing_a_little_later() {
    let mut h = open60(vec![file("w10i", "a.txt", "abc\n")]);
    press(&mut h, C, Key::F);
    type_str(&mut h, "bc");
    assert_eq!((h.state().search.query.text.as_str(), selected(&h).as_str()), ("bc", "bc"));
    press(&mut h, N, Key::Escape);
    // And straight back into the text.
    type_str(&mut h, "X");
    assert_eq!(text(&h), "aX\n");
    press(&mut h, C, Key::P);
    press(&mut h, N, Key::Escape);
    type_str(&mut h, "Y");
    assert_eq!(text(&h), "aXY\n");
}
