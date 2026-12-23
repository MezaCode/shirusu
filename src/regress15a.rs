//! Proofs for round 15, letter a, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; ax are found while proving. Run each in
//! its own process: they share one session folder per process.
use super::regress2::{C, H, N, S, file, open, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::Caret;
use egui_kittest::kittest::Queryable;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

// ------------------------------------------------------------------ helpers

/// Until it is so, or for as many seconds.
fn wait_s(h: &mut H, most: u64, done: impl Fn(&H) -> bool) -> bool {
    let t = Instant::now();
    while !done(h) && t.elapsed().as_secs() < most {
        std::thread::sleep(Duration::from_millis(5));
        h.run_steps(1);
    }
    done(h)
}
fn has(h: &H, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}
/// The lowest with this name: what a question asks is below the bars.
fn click(h: &mut H, label: &str) {
    let n = h.query_all_by_label(label).max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    n.unwrap_or_else(|| panic!("test setup: no “{label}”")).click();
    h.run_steps(4);
}
fn read(p: &Path) -> String {
    std::fs::read(p).map_or_else(|e| format!("({e})"), |b| b.escape_ascii().to_string())
}
/// All text on the last frame.
fn painted(h: &H) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}
fn sees(h: &H, s: &str) -> bool {
    painted(h).iter().any(|t| t.contains(s))
}
fn said(h: &H) -> String {
    h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default()
}
fn mode(p: &Path, m: u32) {
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
}
/// What the Save As window answers.
fn save_as(h: &mut H, p: &Path) {
    let id = h.state().doc().id;
    h.state_mut().dialog_tx.send(DialogResult::SaveAs { doc: id, path: Some(p.to_path_buf()), then_close: false }).unwrap();
    h.run_steps(4);
}
/// A file with an .editorconfig beside it.
fn ruled(folder: &str, name: &str, content: impl AsRef<[u8]>, rules: &str) -> PathBuf {
    let f = file(folder, name, content);
    std::fs::write(f.with_file_name(".editorconfig"), format!("root=true\n[*]\n{rules}")).unwrap();
    f
}
const TRIM: &str = "trim_trailing_whitespace=true\n";
const BOTH: &str = "trim_trailing_whitespace=true\ninsert_final_newline=true\n";
const TWO: &str = "indent_style=space\nindent_size=2\n";
const TABS: &str = "root=true\n[*]\nindent_style=tab\n";

fn cursors(h: &mut H, at: &[(usize, usize)]) {
    h.state_mut().doc_mut().set_carets(at.iter().map(|&(a, c)| Caret { anchor: a, cursor: c, goal: None }).collect(), 0);
    h.run_steps(1);
}
fn places(h: &H) -> Vec<(usize, usize)> {
    h.state().doc().carets().0.iter().map(|c| (c.anchor, c.cursor)).collect()
}
/// The button of the window. Says whether the window closes now.
fn close_button(h: &mut H) -> bool {
    h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
    h.run_steps(1);
    h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.clear();
    !did(h, |c| matches!(c, egui::ViewportCommand::CancelClose))
}
fn did(h: &H, f: fn(&egui::ViewportCommand) -> bool) -> bool {
    h.output().viewport_output.values().any(|v| v.commands.iter().any(f))
}

fn restarted(mut h: H) -> H {
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    open(vec![])
}
fn tabs(h: &H) -> Vec<(String, String)> {
    h.state().docs.iter().map(|d| (d.title(), d.rope.to_string())).collect()
}
fn waits(h: &mut H, p: &Path) -> std::thread::JoinHandle<bool> {
    let sock = file("sock", "x", "").with_file_name("s");
    let _ = std::fs::remove_file(&sock);
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let p = p.to_path_buf();
    let t = std::thread::spawn(move || matches!(cli::send(&sock, &[cli::Open { path: p, place: None, piped: false }], true), cli::Sent::Closed(true)));
    let r = cli::receive(l.accept().unwrap().0).unwrap();
    h.state_mut().take_request(r);
    h.run_steps(4);
    t
}
fn add(p: &Path, b: &[u8]) {
    std::fs::OpenOptions::new().append(true).open(p).unwrap().write_all(b).unwrap();
}
/// `shirusu FILE` in a terminal, with this window open.
fn comes_in(h: &mut H, p: &Path) {
    h.state_mut().take_request(cli::Request { files: vec![cli::Open { path: p.to_path_buf(), place: None, piped: false }], wait: None });
    h.run_steps(4);
}
fn tab(h: &H, name: &str) -> String {
    h.state().docs.iter().find(|d| d.title() == name).map_or("(closed)".into(), |d| d.rope.to_string())
}
fn state_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("XDG_STATE_HOME").unwrap()).join("shirusu")
}
fn panel(h: &mut H, q: &str, regex: bool, with: &str) {
    h.state_mut().open_find_files(app_files::Where::Folder);
    let f = h.state_mut().find_files.as_mut().unwrap();
    (f.query.text, f.query.regex, f.with, f.replacing) = (q.into(), regex, with.into(), true);
    h.state_mut().start_search();
    assert!(wait_s(h, 20, |h| h.state().find_files.as_ref().unwrap().done.is_some()), "test setup: the search did not end");
    h.run_steps(3);
}
fn note(h: &H) -> String {
    h.state().find_files.as_ref().and_then(|f| f.note.clone()).unwrap_or_default()
}
fn replace_files(h: &mut H, q: &str, regex: bool, with: &str) {
    panel(h, q, regex, with);
    click(h, "Replace All…");
    click(h, "Replace");
    assert!(wait_s(h, 30, |h| note(h).ends_with(" replaced")), "test setup: not replaced");
    h.run_steps(3);
}
/// On the screen, whatever the case.
fn reads(h: &H, s: &str) -> bool {
    painted(h).iter().any(|t| t.to_lowercase().contains(s))
}
/// What is on the screen in whole sentences.
fn sentences(h: &H) -> Vec<String> {
    painted(h).into_iter().filter(|t| t.len() > 25).collect()
}
fn dirty(h: &H) -> bool {
    h.state().doc().is_dirty()
}
/// Long enough for a change on disk to be noticed, twice over.
fn noticed(h: &mut H) {
    wait_s(h, 3, |_| false);
}
/// Closing the tab asks whether to save.
fn close_asks(h: &mut H) -> bool {
    let i = h.state().active;
    h.state_mut().request_close(i);
    h.run_steps(4);
    h.state().confirm_close.is_some()
}
const UNSAVED: &str = "you have unsaved changes";
fn sh(c: String) {
    assert!(std::process::Command::new("sh").arg("-c").arg(&c).status().unwrap().success(), "test setup: {c}");
}
/// Ways to write a file without changing what is in it.
const SAME: [&str; 3] = ["touch F", "cp -p F F.x && mv F.x F", "cat F > F.x; sleep 0.02; cat F.x > F"];
fn again(f: &Path, how: &str) {
    let was = fileio::stamp(f);
    sh(how.replace('F', &f.display().to_string()));
    assert!(was != fileio::stamp(f), "test setup: “{how}” left the same stamp");
}
/// The watcher saw it now.
fn poke(h: &mut H, p: &Path) {
    h.state().watcher.poke(p);
    h.run_steps(2);
}
fn front(h: &mut H, name: &str) {
    let i = h.state().docs.iter().position(|d| d.title() == name).expect("test setup: no such tab");
    h.state_mut().active = i;
    h.run_steps(2);
}
/// In place of the file at once, as programs do that save carefully.
fn put(f: &Path, b: &[u8]) {
    let n = f.with_file_name(".n");
    let _ = std::fs::remove_file(&n);
    std::fs::write(&n, b).unwrap();
    std::fs::rename(&n, f).unwrap();
}
/// The window is gone without a word, as when it is killed.
fn killed(h: H) -> H {
    drop(h);
    open(vec![])
}
fn asked(h: &H) -> bool {
    !h.state().asks.is_empty()
}

// ------------------------------------------------------------------ 1: marked text

/// Stands in for the desktop's clipboard of marked text.
#[derive(Clone, Default)]
struct Desk(Rc<std::cell::RefCell<String>>);
impl MarkedText for Desk {
    fn give(&self, text: String) {
        *self.0.borrow_mut() = text;
    }
}
impl Desk {
    /// Marked in the browser.
    fn browser(&self) {
        self.give("browser".into());
    }
    fn is(&self) -> String {
        self.0.borrow().clone()
    }
}
fn desk(h: &mut H) -> Desk {
    let d = Desk::default();
    h.state_mut().marked = Some(Box::new(d.clone()));
    h.run_steps(1);
    d
}
fn two(folder: &str) -> (H, Desk) {
    let mut h = open(vec![file(folder, "a.txt", "alpha\n"), file(folder, "b.txt", "beta\n")]);
    let d = desk(&mut h);
    front(&mut h, "a.txt");
    mark(&mut h, 5);
    assert_eq!(d.is(), "alpha", "test setup");
    (h, d)
}
/// With the keyboard, from the start of the text.
fn mark(h: &mut H, n: usize) {
    press(h, C, Key::Home);
    h.run_steps(2);
    for _ in 0..n {
        press(h, S, Key::ArrowRight);
    }
    h.run_steps(2);
}
fn button(h: &mut H, p: egui::Pos2, b: egui::PointerButton, pressed: bool) {
    h.event(egui::Event::PointerMoved(p));
    h.event(egui::Event::PointerButton { pos: p, button: b, pressed, modifiers: N });
    h.run_steps(1);
}
/// As egui hands it over: the button, and with it what is marked on the desktop.
fn middle(h: &mut H, d: &Desk, p: egui::Pos2) {
    h.event(egui::Event::PointerMoved(p));
    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Middle, pressed: true, modifiers: N });
    h.event(egui::Event::MiddleClickPaste { pos: p, text: d.is() });
    h.run_steps(1);
    button(h, p, egui::PointerButton::Middle, false);
    h.run_steps(1);
}
/// Where a word is drawn, in the text and not in a menu or tab.
fn word(h: &H, w: &str) -> egui::Rect {
    fn walk(s: &egui::Shape, w: &str, out: &mut Vec<egui::Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, w, out)),
            egui::Shape::Text(t) if t.galley.text().trim_end() == w => out.push(t.visual_bounding_rect()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| walk(&s.shape, w, &mut out));
    *out.first().unwrap_or_else(|| panic!("test setup: “{w}” is not on the screen: {:?}", painted(h)))
}
fn drag_over(h: &mut H, r: egui::Rect) {
    h.run_steps(60);
    let (a, b) = (pos2(r.left() + 1.0, r.center().y), pos2(r.right() + 3.0, r.center().y));
    button(h, a, egui::PointerButton::Primary, true);
    for i in 1..=5 {
        h.event(egui::Event::PointerMoved(a + (b - a) * (i as f32 / 5.0)));
        h.run_steps(1);
    }
    button(h, b, egui::PointerButton::Primary, false);
    h.run_steps(2);
}
/// Only looking at a tab is not marking.
#[test]
fn a1_tab_shown_again() {
    let (mut h, d) = two("a1");
    front(&mut h, "b.txt");
    d.browser();
    front(&mut h, "a.txt");
    assert_eq!(d.is(), "browser", "“browser” was marked last, in another program. Then a.txt was only shown again, and the middle button pastes, everywhere:");
}
#[test]
fn a1_two_tabs_with_marks() {
    let (mut h, d) = two("a1t");
    front(&mut h, "b.txt");
    mark(&mut h, 4);
    assert_eq!(d.is(), "beta", "test setup");
    d.browser();
    front(&mut h, "a.txt");
    front(&mut h, "b.txt");
    assert_eq!(d.is(), "browser", "marked last in another program; then tabs were only shown");
}
/// Split window: the button is pressed on the side with an older mark.
#[test]
fn a1_other_side() {
    let (mut h, d) = two("a1s");
    front(&mut h, "b.txt");
    let a = h.state().docs.iter().find(|d| d.title() == "a.txt").unwrap().id;
    h.state_mut().open_pane(Some(a));
    h.run_steps(3);
    mark(&mut h, 4);
    assert_eq!(d.is(), "beta", "test setup");
    middle(&mut h, &d, pos2(900.0, 400.0));
    assert!(h.state().doc().title() == "a.txt", "test setup: the press was not on the other side");
    assert_eq!(tab(&h, "a.txt"), "alpha\nbeta", "“beta” was marked last; the middle button on the other side pasted something else");
}
/// One file on both sides; typing on the left moves what is marked on the right.
#[test]
fn a1_one_file_on_both_sides() {
    let (mut h, d) = two("a1b");
    h.state_mut().open_pane(None);
    h.run_steps(3);
    press(&mut h, C, Key::Home);
    type_str(&mut h, "xx");
    h.run_steps(2);
    d.browser();
    middle(&mut h, &d, pos2(900.0, 400.0));
    assert!(h.state().right_active, "test setup");
    assert_eq!((d.is(), text(&h)), ("browser".into(), "xxalpha\nbrowser".into()), "marked last in another program");
}
/// New lines in a log are not marking either.
#[test]
fn a1_followed_log() {
    let f = file("a1l", "a.log", format!("alpha\n{}", "line\n".repeat(300)));
    let mut h = open(vec![f.clone()]);
    let d = desk(&mut h);
    run(&mut h, Cmd::FollowEnd);
    mark(&mut h, 5);
    assert_eq!(d.is(), "alpha", "test setup");
    d.browser();
    add(&f, b"next\n");
    poke(&mut h, &f);
    assert!(text(&h).ends_with("next\n"), "test setup");
    assert!(h.state().doc().has_selection(), "test setup");
    assert_eq!(d.is(), "browser", "a line was added to the log that is followed, and what was marked last elsewhere is gone");
}
/// Drawn over with the mouse again: marked last.
#[test]
fn a1_same_place_with_the_mouse() {
    let (mut h, d) = two("a1m");
    let r = word(&h, "alpha");
    drag_over(&mut h, r);
    assert_eq!(h.state().doc().selected_text(), "alpha", "test setup");
    d.browser();
    drag_over(&mut h, r);
    assert_eq!(h.state().doc().selected_text(), "alpha", "test setup");
    assert_eq!(d.is(), "alpha", "“alpha” was marked again with the mouse, after something in the browser");
}
#[test]
fn a1_guard_marking_hands_over() {
    let (mut h, d) = two("a1g");
    // Less, more, elsewhere, in another tab.
    press(&mut h, S, Key::ArrowLeft);
    h.run_steps(1);
    assert_eq!(d.is(), "alph");
    front(&mut h, "b.txt");
    assert_eq!(d.is(), "alph");
    let r = word(&h, "beta");
    drag_over(&mut h, r);
    assert_eq!(d.is(), "beta");
    // The same again, after it was given up.
    press(&mut h, N, Key::ArrowLeft);
    h.run_steps(2);
    d.browser();
    mark(&mut h, 4);
    assert_eq!(d.is(), "beta", "marked again at the same place");
    // In the tab that was shown again.
    front(&mut h, "a.txt");
    d.browser();
    press(&mut h, S, Key::ArrowRight);
    h.run_steps(1);
    assert_eq!(d.is(), "alpha");
    // And after a command, as it is on the screen.
    run(&mut h, Cmd::Upper);
    assert_eq!(d.is(), "ALPHA");
    middle(&mut h, &d, pos2(400.0, 500.0));
    assert_eq!(text(&h), "ALPHA\nALPHA");
}
/// Marking with Shift and a click on the other side.
#[test]
fn a1_guard_click_on_the_other_side() {
    let (mut h, d) = two("a1c");
    let b = h.state().docs.iter().find(|d| d.title() == "b.txt").unwrap().id;
    h.state_mut().open_pane(Some(b));
    h.run_steps(3);
    let r = word(&h, "beta");
    d.browser();
    drag_over(&mut h, r);
    assert_eq!((d.is(), h.state().doc().title()), ("beta".into(), "b.txt".into()));
}

// ------------------------------------------------------------------ 2: checksums of big files

#[test]
fn a2_followed_log_and_typing() {
    let line = "2026-12-23 04:53:20 INFO worker[12] finished job in 35 ms\n";
    let big = file("a2", "big.log", line.repeat((100 << 20) / line.len()));
    let mut h = open(vec![big.clone(), file("a2", "a.txt", "x\n")]);
    assert!(wait_s(&mut h, 40, |h| h.state().docs.iter().all(|d| !d.pending_load)), "test setup");
    front(&mut h, "big.log");
    run(&mut h, Cmd::FollowEnd);
    front(&mut h, "a.txt");
    h.state_mut().save_session();
    let round = |h: &mut H, more: bool| {
        if more {
            add(&big, line.as_bytes());
            poke(h, &big);
        }
        type_str(h, "x");
        let t = Instant::now();
        assert!(h.state_mut().save_session(), "test setup");
        t.elapsed()
    };
    let quiet = (0..3).map(|_| round(&mut h, false)).min().unwrap();
    let new = (0..3).map(|_| round(&mut h, true)).min().unwrap();
    println!("quiet {quiet:?}, with a new line {new:?}");
    assert!(new < quiet * 10 + Duration::from_millis(60), "the window stands still for {new:?} at each backup of a.txt while a log of 100 MB gets new lines, else {quiet:?}");
}

// ------------------------------------------------------------------ 3: rights

const CHANGED_RIGHTS: [&str; 3] = ["chmod 644 F && touch F", "cp F F.x && chmod 644 F.x && mv -f F.x F", "chmod 644 F"];
#[test]
fn a3_not_read_only_any_more() {
    for (k, how) in CHANGED_RIGHTS.into_iter().enumerate() {
        let f = file(&format!("a3/{k}"), "a.txt", "one\n");
        mode(&f, 0o444);
        let mut h = open(vec![f.clone()]);
        type_str(&mut h, "Q");
        assert_eq!(text(&h), "one\n", "test setup");
        h.event(egui::Event::WindowFocused(false));
        h.run_steps(2);
        sh(how.replace('F', &f.display().to_string()));
        h.event(egui::Event::WindowFocused(true));
        h.run_steps(2);
        noticed(&mut h);
        type_str(&mut h, "Q");
        press(&mut h, C, Key::S);
        assert_eq!((text(&h), read(&f)), ("Qone\n".into(), "Qone\\n".into()), "{how}: the file may be written now; typing does nothing, the window says {:?}", said(&h));
    }
}
/// The banner “You may read this file, but not change it”.
#[test]
fn a3_no_write_any_more() {
    let f = file("a3n", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    h.state_mut().doc_mut().no_write = true;
    h.run_steps(2);
    assert!(reads(&h, "but not change it"), "test setup");
    again(&f, SAME[0]);
    noticed(&mut h);
    assert!(!reads(&h, "but not change it"), "the user may write the file, and it was looked at again; the window still says {:?}", sentences(&h));
}
/// Text that was typed stays usable when the file gets read-only meanwhile.
#[test]
fn a3_guard_typed_and_then_locked() {
    for (k, how) in ["chmod 444 F && touch F", "chmod 444 F"].into_iter().enumerate() {
        let f = file(&format!("a3g/{k}"), "a.txt", "one\n");
        let mut h = open(vec![f.clone()]);
        type_str(&mut h, "Q");
        sh(how.replace('F', &f.display().to_string()));
        h.event(egui::Event::WindowFocused(true));
        noticed(&mut h);
        press(&mut h, C, Key::Z);
        press(&mut h, C, Key::Y);
        type_str(&mut h, "R");
        assert!(text(&h).contains('Q') && text(&h).contains('R') && dirty(&h), "{how}: {:?}", text(&h));
        press(&mut h, C, Key::S);
        assert_eq!(read(&f), "one\\n", "{how}: a read-only file was written");
        let g = f.with_file_name("copy.txt");
        save_as(&mut h, &g);
        assert!(read(&g).contains('Q'), "{how}");
    }
}

// ------------------------------------------------------------------ 4: a tab that has no text yet

fn not_there(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "todo.txt", "one\n");
    let h = open(vec![f.clone()]);
    std::fs::remove_file(&f).unwrap();
    let h = restarted(h);
    assert!(h.state().doc().load_error.is_some(), "test setup");
    (h, f)
}
#[test]
fn a4_made_again_empty() {
    let (mut h, f) = not_there("a4");
    std::fs::write(&f, "").unwrap();
    noticed(&mut h);
    type_str(&mut h, "Q");
    press(&mut h, C, Key::S);
    assert_eq!((text(&h), read(&f)), ("Q".into(), "Q".into()), "the file is there again, empty; typing or saving does nothing, the window says {:?}", sentences(&h));
}
/// It came, could not be read, went, and came again.
#[test]
fn a4_guard_after_some_attempts() {
    let (mut h, f) = not_there("a4b");
    std::fs::write(&f, "new\n").unwrap();
    mode(&f, 0);
    noticed(&mut h);
    std::fs::remove_file(&f).unwrap();
    noticed(&mut h);
    std::fs::write(&f, "newer\n").unwrap();
    noticed(&mut h);
    assert_eq!((text(&h), dirty(&h)), ("newer\n".into(), false), "the file is there; the window says {:?}", sentences(&h));
}
/// Not there: nothing is made of it.
#[test]
fn a4_guard_not_there() {
    let (mut h, f) = not_there("a4g");
    type_str(&mut h, "Q");
    press(&mut h, C, Key::S);
    noticed(&mut h);
    assert!(!f.exists() && text(&h).is_empty() && !dirty(&h));
    std::fs::write(&f, "text\n").unwrap();
    noticed(&mut h);
    assert_eq!((text(&h), dirty(&h)), ("text\n".into(), false));
}

// ------------------------------------------------------------------ 5: after a restart

#[test]
fn a5_drive_comes_after_the_start() {
    let f = file("a5", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    let g = f.with_file_name("g");
    sh(format!("cp -p {0} {1}; rm {0}", f.display(), g.display()));
    let mut h = restarted(h);
    noticed(&mut h);
    std::fs::rename(&g, &f).unwrap();
    noticed(&mut h);
    assert!(text(&h) == "Qone\n" && dirty(&h), "test setup");
    assert!(!reads(&h, "changed on disk"), "the drive is back, the file is as it was opened; the window says {:?}", sentences(&h));
}
#[test]
fn a5_changed_back_after_two_starts() {
    let f = file("a5b", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    put(&f, b"other\n");
    noticed(&mut h);
    let mut h = restarted(h);
    noticed(&mut h);
    let mut h = restarted(h);
    noticed(&mut h);
    assert!(reads(&h, UNSAVED), "test setup");
    put(&f, b"one\n");
    noticed(&mut h);
    assert!(!reads(&h, "changed on disk"), "the file is again as it was opened; the window says {:?}", sentences(&h));
}
fn big_text() -> Vec<u8> {
    "2026-12-23 04:53:20 INFO worker[12] finished job in 35 ms\n".repeat((13 << 20) / 58).into_bytes()
}
fn big_open(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "a.log", big_text());
    let mut h = open(vec![f.clone()]);
    assert!(wait_s(&mut h, 20, |h| !h.state().doc().pending_load), "test setup");
    (h, f)
}
#[test]
fn a5_big_one_after_a_start() {
    let (mut h, f) = big_open("a5c");
    type_str(&mut h, "Q");
    let mut h = restarted(h);
    again(&f, SAME[0]);
    wait_s(&mut h, 4, |h| reads(h, UNSAVED));
    wait_s(&mut h, 2, |_| false);
    assert!(dirty(&h), "test setup");
    assert!(!reads(&h, "changed on disk"), "nobody changed what is in the big file; the window says {:?}", sentences(&h));
}
#[test]
fn a5_big_one_that_was_away() {
    let (mut h, f) = big_open("a5d");
    let g = f.with_file_name("away");
    std::fs::rename(&f, &g).unwrap();
    noticed(&mut h);
    let h = restarted(h);
    drop(h);
    std::fs::rename(&g, &f).unwrap();
    let mut h = open(vec![]);
    wait_s(&mut h, 8, |h| !dirty(h));
    assert!(!dirty(&h), "nobody typed anything and the big file is there as it was, but it counts as unsaved");
}
#[test]
fn a5_guard_big_one_changed_while_closed() {
    let (mut h, f) = big_open("a5e");
    type_str(&mut h, "Q");
    let h = restarted(h);
    drop(h);
    put(&f, &[&big_text()[..], b"new\n"].concat());
    let mut h = open(vec![]);
    wait_s(&mut h, 4, |_| false);
    assert!(text(&h).starts_with('Q') && reads(&h, UNSAVED), "{:?}", sentences(&h));
    press(&mut h, C, Key::S);
    assert!(asked(&h) && read(&f).ends_with("new\\n"), "replaced unasked");
}

// ------------------------------------------------------------------ 6: Keep my version

fn kept(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    put(&f, b"two\n");
    assert!(wait_s(&mut h, 5, |h| reads(h, UNSAVED)), "test setup");
    click(&mut h, "Keep my version");
    assert!(!reads(&h, UNSAVED), "test setup");
    (h, f)
}
#[test]
fn a6_kept_and_written_again() {
    for (k, how) in SAME.into_iter().enumerate() {
        let (mut h, f) = kept(&format!("a6/{k}"));
        again(&f, how);
        noticed(&mut h);
        assert!(!reads(&h, UNSAVED), "{how}: this version was refused already; the window says {:?}", sentences(&h));
        press(&mut h, C, Key::S);
        assert_eq!(read(&f), "Qone\\n", "{how}: Ctrl+S asks once more: {:?}", h.state().asks);
    }
}
/// It is still not saved, and the refused text is not taken for the tab's.
#[test]
fn a6_guard_still_unsaved() {
    let (mut h, f) = kept("a6g");
    press(&mut h, C, Key::Z);
    noticed(&mut h);
    assert!(text(&h) == "one\n" && dirty(&h) && close_asks(&mut h), "“one” is nowhere but here");
    click(&mut h, "Cancel");
    let mut h = restarted(h);
    noticed(&mut h);
    assert!(text(&h) == "one\n" && dirty(&h));
    // A third version is a new one.
    put(&f, b"three\n");
    noticed(&mut h);
    assert!(text(&h) == "one\n" && reads(&h, UNSAVED));
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "three\\n");
}

// ------------------------------------------------------------------ 7: line ends of a single line

#[test]
fn a7_one_line_left() {
    let f = file("a7", "a.txt", "one\r\ntwo");
    let mut h = open(vec![f.clone()]);
    h.state_mut().doc_mut().select(3, 4);
    type_str(&mut h, " ");
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "one two", "test setup");
    h.state_mut().toast = None;
    again(&f, SAME[0]);
    noticed(&mut h);
    assert!(!reads(&h, "reloaded"), "the file is as it was saved here; the window says {:?}", said(&h));
    assert_eq!(h.state().doc().eol, Eol::CrLf, "the line ends are others now");
    press(&mut h, C, Key::Z);
    assert_eq!(text(&h), "one\ntwo", "Ctrl+Z does nothing any more");
}
/// With line breaks they count, also if the text is the same.
#[test]
fn a7_guard_other_line_ends() {
    let f = file("a7g", "a.txt", "one\r\ntwo");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    put(&f, b"one\ntwo");
    noticed(&mut h);
    assert!(reads(&h, UNSAVED));
    put(&f, b"Qone\ntwo");
    noticed(&mut h);
    assert!(reads(&h, UNSAVED) && dirty(&h), "only the line ends differ");
}

// ------------------------------------------------------------------ 8: the message

#[test]
fn a8_unreadable_then_gone() {
    let f = file("a8", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    let g = f.with_file_name("n");
    std::fs::write(&g, "new\n").unwrap();
    mode(&g, 0);
    std::fs::rename(&g, &f).unwrap();
    assert!(wait_s(&mut h, 5, |h| reads(h, "could not be read")), "test setup");
    std::fs::remove_file(&f).unwrap();
    noticed(&mut h);
    assert!(reads(&h, "no longer exists") && !reads(&h, "could not be read"), "the file is gone; the window says {:?}", sentences(&h));
}

// ------------------------------------------------------------------ 9, 10: encodings

#[test]
fn a9_last_letter() {
    let mut bad = Vec::new();
    for (b, t) in [(&b"Un caf\xe9"[..], "Un café"), (b"Et voil\xe0", "Et voilà"), (b"Viel Spa\xdf", "Viel Spaß"), (b"line one\r\nCosta Rica, Per\xfa", "line one\nCosta Rica, Perú"), (b"Dime qui\xe9n y qu\xe9", "Dime quién y qué")] {
        let l = fileio::decode(b, None);
        if l.text != t || l.decode_errors {
            bad.push(format!("{} is opened as {} {:?}", b.escape_ascii(), l.encoding.name(), l.text));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// UTF-8 that was cut off stays UTF-8, as at the end of a log.
#[test]
fn a9_guard_cut_off() {
    for b in [&b"plain text \xc3"[..], b"plain text \xe2\x82", b"plain text \xe6\x97", b"plain text \xf0\x9f\x98"] {
        assert_eq!(fileio::decode(b, None).encoding.name(), "UTF-8", "{}", b.escape_ascii());
    }
    let t = "Größe und Maß, 日本語 😀";
    for n in 8..t.len() {
        let l = fileio::decode(&t.as_bytes()[..n], None);
        assert_eq!(l.encoding.name(), "UTF-8", "{n}");
    }
}
fn no_accents_left(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "a.txt", b"caf\xe9 cr\xe8me br\xfbl\xe9e\n");
    let mut h = open(vec![f.clone()]);
    assert_eq!(h.state().doc().encoding.name(), "windows-1252", "test setup");
    press(&mut h, C, Key::A);
    type_str(&mut h, "plain");
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "plain", "test setup");
    (h, f)
}
#[test]
fn a10_utf8_after_the_last_accent() {
    let (mut h, f) = no_accents_left("a10");
    put(&f, "plain café\n".as_bytes());
    noticed(&mut h);
    assert_eq!(text(&h), "plain café\n", "another program wrote UTF-8");
}
/// Until then the file stays what it was, also after a restart.
#[test]
fn a10_guard_stays_an_old_file() {
    for start in [false, true] {
        let (mut h, f) = no_accents_left(&format!("a10g{start}"));
        h.state_mut().toast = None;
        again(&f, SAME[0]);
        noticed(&mut h);
        assert!(!reads(&h, "reloaded"), "{:?}", said(&h));
        if start {
            h = restarted(h);
        } else {
            press(&mut h, C, Key::Z);
            assert_eq!(text(&h), "café crème brûlée\n");
            press(&mut h, C, Key::Y);
        }
        press(&mut h, C, Key::End);
        type_str(&mut h, "é");
        press(&mut h, C, Key::S);
        assert_eq!(read(&f), "plain\\xe9", "after a start: {start}");
    }
}
/// Letters that look like UTF-8 in the old encoding: only the lock tells.
#[test]
fn a10_guard_locked_when_it_matters() {
    let (mut h, f) = no_accents_left("a10l");
    press(&mut h, C, Key::A);
    type_str(&mut h, "Ã©");
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "\\xc3\\xa9", "test setup");
    again(&f, SAME[0]);
    noticed(&mut h);
    assert_eq!(text(&h), "Ã©");
    let mut h = restarted(h);
    h.run_steps(3);
    assert_eq!(text(&h), "Ã©");
}

// ------------------------------------------------------------------ saved as administrator

/// The answer of the password window, without one.
fn as_admin(h: &mut H, f: &Path, b: &[u8]) {
    std::fs::write(f, b).unwrap();
    let (tx, rx) = mpsc::channel();
    tx.send(Ok(fileio::stamp(f))).unwrap();
    let (doc, revision) = (h.state().doc().id, h.state().doc().revision);
    h.state_mut().admin_save = Some(AdminSave { doc, path: f.to_path_buf(), revision, rx });
}
#[test]
fn a11_admin_mixed_line_ends() {
    let f = file("a11", "a.txt", "one\r\ntwo\nthree\r\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    as_admin(&mut h, &f, b"Qone\r\ntwo\r\nthree\r\n");
    h.run_steps(3);
    assert!(!dirty(&h), "test setup");
    type_str(&mut h, "R");
    again(&f, SAME[0]);
    noticed(&mut h);
    assert!(!reads(&h, UNSAVED), "the file is as it was saved here; the window says {:?}", sentences(&h));
}
/// Typed on while the password was asked for.
#[test]
fn a11_admin_and_typed_on() {
    let f = file("a11t", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    as_admin(&mut h, &f, b"Qone\n");
    h.state_mut().doc_mut().insert_block("R");
    h.run_steps(3);
    assert!(dirty(&h), "test setup");
    again(&f, SAME[0]);
    noticed(&mut h);
    assert!(!reads(&h, UNSAVED), "the file is as it was saved here; the window says {:?}", sentences(&h));
}

// ------------------------------------------------------------------ the rule against a model

struct Rng(u64);
impl Rng {
    fn n(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 33) as usize % n
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Says {
    Nothing,
    Asks,
    Gone,
    Unread,
    NoText,
}
/// What the tab must show, by the rule alone.
#[derive(Clone, Debug)]
struct Model {
    text: String,
    edits: bool,
    says: Says,
    /// What this tab knows to be on disk, in bytes.
    knows: Option<Vec<u8>>,
    /// What it asks about.
    about: Option<Vec<u8>>,
    /// The file was gone, so this may be the only copy.
    only: bool,
}
enum Disk {
    Gone,
    Unread,
    Is(Vec<u8>),
}
fn disk(f: &Path) -> Disk {
    match std::fs::read(f) {
        Ok(b) => Disk::Is(b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Disk::Gone,
        Err(_) => Disk::Unread,
    }
}
fn bytes_of(h: &H) -> Vec<u8> {
    let d = h.state().doc();
    fileio::encode(&d.rope.to_string(), d.encoding, d.bom, d.eol).unwrap()
}
impl Model {
    fn look(&mut self, now: Disk, mine: &[u8]) {
        let b = match now {
            Disk::Gone if self.says == Says::NoText => return,
            Disk::Gone => {
                self.only = true;
                return self.says = Says::Gone;
            }
            Disk::Unread if self.says == Says::NoText => return,
            Disk::Unread => return self.says = Says::Unread,
            Disk::Is(b) => b,
        };
        if self.says == Says::NoText || self.knows.as_deref() != Some(&b) && b != mine && !self.edits && !self.only && self.says != Says::Asks && self.about.is_none() {
            (self.text, self.edits) = (fileio::decode(&b, None).text, false);
        } else if b == mine {
            self.edits = false;
        } else if self.knows.as_deref() != Some(&b) {
            self.edits |= self.only;
            self.says = Says::Asks;
            self.about = Some(b);
            return;
        }
        (self.says, self.knows, self.about, self.only) = (Says::Nothing, Some(b), None, false);
    }
}
fn seen(h: &H) -> (String, bool, Says) {
    let d = h.state().doc();
    let says = match () {
        _ if d.load_error.is_some() => Says::NoText,
        _ if d.unread.is_some() => Says::Unread,
        _ => match d.disk_changed {
            Some(DiskChange::Modified) => Says::Asks,
            Some(DiskChange::Deleted) => Says::Gone,
            None => Says::Nothing,
        },
    };
    (d.rope.to_string(), says == Says::Gone || d.has_edits(), says)
}
const FORMS: [&[u8]; 7] = [b"one\ntwo\n", b"one\r\ntwo\r\n", b"one", b"", b"\xef\xbb\xbfone\ntwo\n", b"caf\xc3\xa9\n", b"other\n"];
fn model_run(seed: u64, steps: usize) -> Option<String> {
    let mut r = Rng(seed * 7919 + 13);
    let f = file(&format!("m{seed}"), "a.txt", FORMS[r.n(7)]);
    let mut h = open(vec![f.clone()]);
    let mut m = Model { text: text(&h), edits: false, says: Says::Nothing, knows: std::fs::read(&f).ok(), about: None, only: false };
    let mut log = vec![format!("open {}", read(&f))];
    let mut away: Option<PathBuf> = None;
    let mut typed = 0;
    for _ in 0..steps {
        let own = |h: &H, m: &mut Model| (m.text, m.edits) = (text(h), h.state().doc().has_edits());
        let mut foreign = true;
        let step: String = match r.n(20) {
            0..=2 => {
                foreign = false;
                typed += 1;
                // A line break now and then, so that line ends matter again.
                if r.n(6) == 0 { press(&mut h, N, Key::Enter) } else { type_str(&mut h, &format!("{}", typed % 10)) }
                own(&h, &mut m);
                "type".into()
            }
            3 | 4 => {
                foreign = false;
                press(&mut h, C, Key::Z);
                own(&h, &mut m);
                "undo".into()
            }
            5 | 6 => {
                foreign = false;
                let was = disk(&f);
                let (now, mine) = (read(&f), bytes_of(&h));
                h.state_mut().toast = None;
                press(&mut h, C, Key::S);
                h.run_steps(2);
                let ask = asked(&h);
                h.state_mut().asks.clear();
                let free = match &was {
                    Disk::Gone => true,
                    Disk::Unread => false,
                    Disk::Is(b) => m.knows.as_ref() == Some(b) || *b == mine,
                };
                if m.says == Says::NoText {
                    if read(&f) != now {
                        return Some(format!("saved over without having read it\n  {}", log.join("; ")));
                    }
                } else if free {
                    if ask || read(&f) != mine.escape_ascii().to_string() {
                        return Some(format!("Ctrl+S asks although it knows this version: {now}\n  {}", log.join("; ")));
                    }
                    m = Model { text: text(&h), edits: false, says: Says::Nothing, knows: Some(mine), about: None, only: false };
                } else if !ask || read(&f) != now {
                    return Some(format!("LOSS: saved over {now} unasked\n  {}", log.join("; ")));
                } else if let Disk::Is(_) = was {
                    m.look(was, &mine);
                }
                format!("save{}", if ask { " (asked)" } else { "" })
            }
            7..=9 => {
                let b = FORMS[r.n(7)];
                if r.n(2) == 0 { put(&f, b) } else { let _ = std::fs::remove_file(&f); std::fs::write(&f, b).unwrap() }
                format!("other writes {}", b.escape_ascii())
            }
            10 | 11 => {
                if let Disk::Is(b) = disk(&f) { put(&f, &b) }
                "same again".into()
            }
            12 => {
                if f.exists() {
                    let g = f.with_file_name("away");
                    std::fs::rename(&f, &g).unwrap();
                    away = Some(g);
                }
                "gone".into()
            }
            13 | 14 => {
                if let Some(g) = away.take() { std::fs::rename(g, &f).unwrap() }
                format!("back {}", read(&f))
            }
            15 => {
                let n = f.with_file_name(".n");
                let _ = std::fs::remove_file(&n);
                std::fs::write(&n, FORMS[r.n(7)]).unwrap();
                mode(&n, 0);
                std::fs::rename(&n, &f).unwrap();
                "unreadable".into()
            }
            16 => {
                if f.exists() { mode(&f, 0o644) }
                format!("rights {}", read(&f))
            }
            17 => {
                foreign = false;
                if m.says == Says::Asks && has(&h, "Keep my version") {
                    click(&mut h, "Keep my version");
                    (m.says, m.knows, m.edits, m.only) = (Says::Nothing, m.about.take(), true, false);
                }
                "keep".into()
            }
            18 => {
                foreign = false;
                if m.says == Says::Asks && has(&h, "Reload from disk") {
                    let Disk::Is(b) = disk(&f) else { continue };
                    click(&mut h, "Reload from disk");
                    if asked(&h) { click(&mut h, "Reload") }
                    m = Model { text: fileio::decode(&b, None).text, edits: false, says: Says::Nothing, knows: Some(b), about: None, only: false };
                }
                "reload".into()
            }
            _ => {
                foreign = false;
                let hard = r.n(3) == 0;
                if hard {
                    // Killed a while after the last change.
                    h.state_mut().save_session();
                    h = killed(h);
                } else {
                    h = restarted(h);
                }
                h.run_steps(3);
                if h.state().doc().path.as_ref() != Some(&f) {
                    return Some(format!("LOSS: the tab is gone\n  {}", log.join("; ")));
                }
                // Its backup counts as unsaved text.
                m.edits |= m.only;
                if !m.edits {
                    m = Model { text: String::new(), edits: false, says: Says::NoText, knows: None, about: None, only: false };
                }
                let mine = bytes_of(&h);
                m.look(disk(&f), &mine);
                if hard { "killed" } else { "restart" }.into()
            }
        };
        log.push(step);
        if foreign {
            let mine = bytes_of(&h);
            m.look(disk(&f), &mine);
            poke(&mut h, &f);
        }
        let want = |m: &Model| (m.text.clone(), m.edits || m.says == Says::Gone, m.says);
        let w = want(&m);
        wait_s(&mut h, 3, |h| seen(h) == w);
        let s = seen(&h);
        if s != w {
            let kind = if m.edits && s.0 != w.0 { "LOSS: " } else { "" };
            return Some(format!("{kind}shows {s:?}, should {w:?}; disk {}\n  {}", read(&f), log.join("; ")));
        }
    }
    None
}
fn model(from: u64) {
    let t = Instant::now();
    let (mut n, mut bad) = (0, Vec::new());
    for seed in from.. {
        if t.elapsed().as_secs() > 38 {
            break;
        }
        n += 1;
        bad.extend(model_run(seed, 22).map(|b| format!("{seed}: {b}")));
        let _ = std::fs::remove_dir_all(state_dir());
    }
    bad.sort_by_key(|b| (!b.contains("LOSS"), b.len()));
    println!("{n} runs, {} bad", bad.len());
    bad.iter().take(12).for_each(|b| println!("{b}\n"));
    assert!(bad.is_empty(), "{} of {n} runs went another way than the rule; the shortest: {}", bad.len(), bad[0]);
}
#[test]
fn am_the_rule_1() { model(1) }
#[test]
fn am_the_rule_2() { model(10_000) }
#[test]
fn am_the_rule_3() { model(20_000) }

// ------------------------------------------------------------------ ax: data

/// Another program changes the file as soon as it was saved, as formatters do
/// that watch a folder. The tab must see that.
#[test]
fn ax1_changed_right_after_saving() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    let f = file("ax1", "a.txt", "0\n");
    let mut h = open(vec![f.clone()]);
    let (stop, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let t = {
        let (f, stop, done) = (f.clone(), stop.clone(), done.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                // Saved here: ends in x. Formatted: with a sign behind it.
                if std::fs::read(&f).is_ok_and(|b| b.ends_with(b"x")) {
                    let b = std::fs::read(&f).unwrap();
                    put(&f, &[&b[..], b" // formatted\n"].concat());
                    done.fetch_add(1, Ordering::Relaxed);
                }
                std::hint::spin_loop();
            }
        })
    };
    let mut missed = 0;
    for i in 0..40 {
        press(&mut h, C, Key::A);
        type_str(&mut h, &format!("{i}x"));
        press(&mut h, C, Key::S);
        assert!(wait_s(&mut h, 5, |_| done.load(Ordering::Relaxed) == i + 1), "test setup: {} {:?}", read(&f), h.state().asks);
        // What the next look at the file compares.
        let d = h.state().doc();
        if d.disk_stamp == fileio::stamp(&f) && !text(&h).contains("formatted") {
            missed += 1;
            if missed == 1 {
                noticed(&mut h);
                println!("tab {:?} says {:?} disk {}", text(&h), sentences(&h), read(&f));
                assert!(!text(&h).contains("formatted"), "test setup");
                type_str(&mut h, "Q");
                press(&mut h, C, Key::S);
                println!("typed and saved: asks {:?} disk {}", h.state().asks, read(&f));
                break;
            }
        }
        poke(&mut h, &f);
        assert!(wait_s(&mut h, 5, |h| text(h).contains("formatted")), "test setup");
    }
    stop.store(true, Ordering::Relaxed);
    t.join().unwrap();
    assert_eq!(missed, 0, "another program changed the file right after Ctrl+S; the tab goes on showing the old text without a word, and the next Ctrl+S replaced the newer file unasked");
}
/// Asked about, everything undone, and then the file is written once more.
#[test]
fn ax2_undone_and_written_again() {
    let f = file("ax2", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "typed ");
    put(&f, b"two\n");
    assert!(wait_s(&mut h, 5, |h| reads(h, UNSAVED)), "test setup");
    press(&mut h, C, Key::Z);
    assert!(text(&h) == "one\n" && reads(&h, "changed on disk"), "test setup");
    put(&f, b"three\n");
    noticed(&mut h);
    press(&mut h, C, Key::Y);
    assert_eq!(text(&h), "typed one\n", "the window was asking which version to keep; before the answer it took the other one, and Redo does not bring the typed text back");
}
/// “Keep my version” is about the version that was there when it was asked.
#[test]
fn ax3_changed_before_the_answer() {
    let f = file("ax3", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    put(&f, b"two\n");
    assert!(wait_s(&mut h, 5, |h| reads(h, UNSAVED)), "test setup");
    put(&f, b"three\n");
    click(&mut h, "Keep my version");
    press(&mut h, C, Key::S);
    assert!(read(&f) == "three\\n" && asked(&h), "“two” was refused; “three”, written since and never spoken of, was replaced unasked: {}", read(&f));
}

/// This test again, in a name space of its own where `dir` is a small disk.
fn on_a_small_disk(name: &str, kb: usize) -> Option<PathBuf> {
    let dir = std::env::temp_dir().join(format!("small-{name}"));
    if std::env::var_os("SMALL_DISK").is_some() {
        return Some(dir);
    }
    std::fs::create_dir_all(&dir).unwrap();
    let me = std::env::current_exe().unwrap();
    let test = format!("app::regress15a::{name}");
    let o = std::process::Command::new("unshare")
        .args(["-rm", "sh", "-c", "mount -t tmpfs -o size=\"$1\"k none \"$2\" && exec \"$3\" --exact \"$4\" --nocapture", "sh"])
        .args([&kb.to_string(), dir.to_str().unwrap(), me.to_str().unwrap(), &test])
        .env("SMALL_DISK", "1")
        .output()
        .unwrap();
    let all = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    println!("{all}");
    assert!(o.status.success() && all.contains("1 passed"), "{}", all.lines().filter(|l| l.contains("panicked") || l.contains("left") || l.contains("right") || l.contains("LOSS")).collect::<Vec<_>>().join(" / "));
    None
}
fn no_leftovers(dir: &Path) {
    let n: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name()).filter(|n| n.to_string_lossy().ends_with(".tmp")).collect();
    assert!(n.is_empty(), "left behind: {n:?}");
}
/// The disk of the file is full: the file and the text stay.
#[test]
fn ax4_guard_full_disk() {
    let Some(dir) = on_a_small_disk("ax4_guard_full_disk", 600) else { return };
    for linked in [false, true] {
        let f = dir.join(format!("a{linked}.txt"));
        let old = "old line\n".repeat(5000);
        std::fs::write(&f, &old).unwrap();
        if linked {
            std::fs::hard_link(&f, dir.join("twin")).unwrap();
        }
        let mut h = open(vec![f.clone()]);
        front(&mut h, f.file_name().unwrap().to_str().unwrap());
        h.event(egui::Event::Paste("new line\n".repeat(90_000)));
        h.run_steps(3);
        press(&mut h, C, Key::S);
        assert!(std::fs::read(&f).unwrap() == old.as_bytes(), "linked {linked}: LOSS: the file is damaged, {} bytes", std::fs::read(&f).unwrap().len());
        assert!(dirty(&h) && text(&h).starts_with("new line") && reads(&h, "not saved"), "linked {linked}: {:?}", sentences(&h));
        no_leftovers(&dir);
        // With room again.
        press(&mut h, C, Key::Z);
        type_str(&mut h, "x");
        press(&mut h, C, Key::S);
        assert!(!dirty(&h) && std::fs::read(&f).unwrap() == format!("x{old}").as_bytes(), "linked {linked}");
        drop(h);
        let _ = std::fs::remove_dir_all(state_dir());
    }
}
/// A file that can only be written in place fills the disk half-way.
#[test]
fn ax5_guard_full_disk_in_place() {
    let Some(dir) = on_a_small_disk("ax5_guard_full_disk_in_place", 600) else { return };
    let f = dir.join("a.txt");
    let old = "old line\n".repeat(5000);
    std::fs::write(&f, &old).unwrap();
    // A mount point cannot be replaced.
    sh(format!("mount --bind {0} {0}", f.display()));
    let mut h = open(vec![f.clone()]);
    h.event(egui::Event::Paste("new line\n".repeat(35_000)));
    h.run_steps(3);
    press(&mut h, C, Key::S);
    let now = std::fs::read(&f).unwrap();
    println!("{} bytes, dirty {}, {:?}", now.len(), dirty(&h), said(&h));
    assert!(if dirty(&h) { now == old.as_bytes() } else { now.len() == 35_000 * 9 + old.len() }, "LOSS: {} bytes, {:?}", now.len(), said(&h));
}
/// The disk of the session is full: closing asks, and nothing that was backed up goes.
#[test]
fn ax6_guard_no_room_for_the_session() {
    let Some(dir) = on_a_small_disk("ax6_guard_no_room_for_the_session", 2000) else { return };
    drop(open(vec![]));
    let _ = std::fs::remove_dir_all(state_dir());
    std::os::unix::fs::symlink(&dir, state_dir()).unwrap();
    let mut h = open(vec![]);
    type_str(&mut h, "first");
    assert!(h.state_mut().save_session(), "test setup");
    std::fs::write(dir.join("fill"), vec![0u8; 1]).unwrap();
    let mut n = 4096;
    while n > 0 {
        let mut fill = std::fs::OpenOptions::new().append(true).open(dir.join("fill")).unwrap();
        if fill.write_all(&vec![0u8; n]).is_err() { n = 0 }
    }
    type_str(&mut h, " second");
    assert!(!h.state_mut().save_session() && !close_button(&mut h), "closed, though the text could not be backed up");
    h.run_steps(3);
    assert!(h.state().confirm_close.is_some() && text(&h) == "first second");
    // Killed now: what was backed up comes back.
    let h = killed(h);
    assert!(tabs(&h).iter().any(|t| t.1 == "first"), "LOSS: {:?}", tabs(&h));
    std::fs::remove_file(dir.join("fill")).unwrap();
    let h = restarted(h);
    assert!(tabs(&h).iter().any(|t| t.1 == "first"), "LOSS: {:?}", tabs(&h));
}
/// Backups fail from the start of a disk problem on: the window has to go on saying so.
#[test]
fn ax7_backups_fail_silently() {
    let mut h = open(vec![]);
    type_str(&mut h, "first");
    assert!(h.state_mut().save_session(), "test setup");
    mode(&state_dir().join("backup"), 0o500);
    type_str(&mut h, " second");
    assert!(!h.state_mut().save_session(), "test setup");
    h.run_steps(2);
    assert!(reads(&h, "could not be backed up"), "test setup");
    // Another message comes, and time goes by.
    h.state_mut().toast("Something else", false);
    h.run_steps(2);
    h.state_mut().toast = None;
    for _ in 0..3 {
        type_str(&mut h, " more");
        assert!(!h.state_mut().save_session(), "test setup");
        h.run_steps(3);
    }
    let says = reads(&h, "backed up");
    mode(&state_dir().join("backup"), 0o700);
    assert!(says, "for as long as the session folder cannot be written nothing typed is backed up, and after one short message nothing on the screen says so: {:?}", sentences(&h));
}
/// The session folder cannot be used at the start, but unsaved text is in it.
#[test]
fn ax8_session_folder_not_usable_at_the_start() {
    let mut h = open(vec![]);
    type_str(&mut h, "precious");
    let h = restarted(h);
    drop(h);
    // As on a disk that was mounted read-only after an error.
    mode(&state_dir().join("lock"), 0o400);
    let mut h = open(vec![]);
    h.run_steps(3);
    let (t, says) = (tabs(&h), reads(&h, "session") || reads(&h, "backed up") || reads(&h, "backup"));
    drop(h);
    mode(&state_dir().join("lock"), 0o600);
    let h = open(vec![]);
    assert!(tabs(&h).iter().any(|t| t.1 == "precious"), "LOSS: {:?}", tabs(&h));
    assert!(says || t.iter().any(|t| t.1 == "precious"), "the unsaved text of last time cannot be reached now; the window opens with {t:?} and says nothing");
}
/// Killed at any moment, with a session folder that fails at times: what was in
/// the last backup that worked is there again, or in the file.
#[test]
fn ax9_guard_killed_at_any_time() {
    let t0 = Instant::now();
    let mut n = 0;
    for seed in 1.. {
        if t0.elapsed().as_secs() > 36 {
            break;
        }
        n += 1;
        let mut r = Rng(seed * 104729);
        let f = file(&format!("ax9/{seed}"), "a.txt", "one\n");
        let mut h = open(vec![f.clone()]);
        let mut log = Vec::new();
        // Of both tabs, as last backed up.
        let mut safe: Vec<String> = Vec::new();
        run(&mut h, Cmd::New);
        for k in 0..30 {
            let locked = state_dir().join("backup");
            match r.n(12) {
                0..=3 => {
                    let i = r.n(h.state().docs.len());
                    h.state_mut().active = i;
                    h.run_steps(2);
                    type_str(&mut h, &format!("<{k}>"));
                    log.push(format!("{i} types <{k}>"));
                }
                4 | 5 => {
                    let ok = h.state_mut().save_session();
                    if ok {
                        safe = h.state().docs.iter().filter(|d| d.is_dirty() || d.path.is_none() && d.len_chars() > 0).map(|d| d.rope.to_string()).collect();
                    }
                    log.push(format!("backup {ok}"));
                }
                6 => {
                    if h.state().doc().path.is_some() {
                        press(&mut h, C, Key::S);
                        h.state_mut().asks.clear();
                        if !dirty(&h) {
                            safe.retain(|t| !t.contains("one"));
                        }
                        log.push(format!("save {}", read(&f)));
                    }
                }
                7 => {
                    mode(&locked, 0o500);
                    log.push("folder locked".into());
                }
                8 => {
                    mode(&state_dir(), 0o500);
                    log.push("session locked".into());
                }
                9 => {
                    mode(&state_dir(), 0o700);
                    mode(&locked, 0o700);
                    log.push("unlocked".into());
                }
                10 => {
                    // Undone or changed: the old text is not asked for any more.
                    press(&mut h, C, Key::Z);
                    h.run_steps(1);
                    // Taken back by the user, so its backup goes.
                    if !dirty(&h) || text(&h).is_empty() {
                        safe.clear();
                    }
                    log.push("undo".into());
                }
                _ => {
                    let asks = close_button(&mut h);
                    h.state_mut().confirm_close = None;
                    h.state_mut().stop_closing();
                    mode(&state_dir(), 0o700);
                    mode(&locked, 0o700);
                    h = killed(h);
                    h.run_steps(2);
                    log.push(format!("close {asks}, killed"));
                    let t = tabs(&h);
                    for s in &safe {
                        // Later backups may have worked by themselves: then it is longer.
                        let marks: Vec<&str> = s.split('<').skip(1).collect();
                        let there = t.iter().any(|t| t.1 == *s) || asks;
                        assert!(there || marks.is_empty(), "LOSS: {s:?} was backed up; now {t:?}, disk {}\n{}", read(&f), log.join("; "));
                    }
                    safe.clear();
                }
            }
        }
        mode(&state_dir(), 0o700);
        mode(&state_dir().join("backup"), 0o700);
        drop(h);
        let _ = std::fs::remove_dir_all(state_dir());
    }
    println!("{n} runs");
}
/// Closing a second window: it asks, and killed instead its text comes to the main one.
#[test]
fn ax10_guard_second_window_killed() {
    let main = open(vec![]);
    let mut second = open(vec![file("ax10", "b.txt", "two\n")]);
    assert!(!second.state().store.primary, "test setup");
    type_str(&mut second, "typed ");
    assert!(second.state_mut().save_session(), "test setup");
    assert!(!close_button(&mut second), "closed without a question");
    drop(second);
    let h = restarted(main);
    assert!(tabs(&h).iter().any(|t| t.1 == "typed two\n"), "LOSS: {:?}", tabs(&h));
    // Killed before anything else happened.
    let h = killed(h);
    let t = tabs(&h);
    assert_eq!(t.iter().filter(|t| t.1 == "typed two\n").count(), 1, "{t:?}");
}

/// Another program writes between the look at the file and its replacement.
#[test]
fn a12_changed_while_it_is_written() {
    use crate::fileio::{SaveError, stamp, write_if};
    use std::os::unix::fs::PermissionsExt;
    let d = std::env::temp_dir().join(format!("sh-a12-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("a.txt");
    std::fs::write(&f, "one").unwrap();
    let seen = stamp(&f);
    std::fs::write(&f, "newer text").unwrap();
    assert!(matches!(write_if(&f, b"mine", Some(seen.clone())), Err(SaveError::Changed)));
    // It was not there, and now it is.
    assert!(matches!(write_if(&f, b"mine", Some(None)), Err(SaveError::Changed)));
    // Where it can only be written in place.
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o555)).unwrap();
    let r = write_if(&f, b"mine", Some(seen));
    std::fs::set_permissions(&d, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(matches!(r, Err(SaveError::Changed)));
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "newer text");
    assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "something was left over");
    assert!(write_if(&f, b"mine", Some(stamp(&f))).is_ok());
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "mine");
    std::fs::remove_dir_all(&d).unwrap();
}
