//! Proofs for round 14, letter a, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; ax are found while proving. Run each in
//! its own process: they share one session folder per process.
use super::regress2::{C, H, N, file, open, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::Caret;
use egui_kittest::kittest::Queryable;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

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

// ------------------------------------------------------------------ 1: one message covers another

/// settings.json in a tab, with something wrong or not.
fn settings_tab(h: &mut H, change: impl Fn(&str) -> String) {
    run(h, Cmd::WordWrap);
    run(h, Cmd::OpenSettings);
    assert!(h.state().doc().title() == "settings.json", "test setup");
    let t = text(h);
    press(h, C, Key::A);
    h.event(egui::Event::Paste(change(&t)));
    h.run_steps(3);
}
#[test]
fn a1_slip_in_the_settings_file() {
    let mut h = open(vec![]);
    settings_tab(&mut h, |t| t.replacen(',', "", 1));
    press(&mut h, C, Key::S);
    h.run_steps(2);
    assert!(!dirty(&h), "test setup: not saved");
    assert!(reads(&h, "error"), "a comma is missing in settings.json; after Ctrl+S the window only says {:?}", said(&h));
}
/// Once it is right, nothing speaks of an error any more.
#[test]
fn a1_guard_mended_at_once() {
    let mut h = open(vec![]);
    settings_tab(&mut h, |t| t.replacen(',', "", 1));
    press(&mut h, C, Key::S);
    h.run_steps(2);
    press(&mut h, C, Key::Z);
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert!(!dirty(&h) && !reads(&h, "error"), "{:?}", said(&h));
    assert!(h.state().settings_refused.is_none());
}
#[test]
fn a1_save_all_with_one_that_cannot_be() {
    let (a, b) = (file("a1s", "a.txt", "a"), file("a1s", "b.txt", "b"));
    let mut h = open(vec![a.clone(), b.clone()]);
    for i in 0..2 {
        h.state_mut().active = i;
        h.run_steps(2);
        type_str(&mut h, "x");
    }
    mode(&a, 0o444);
    run(&mut h, Cmd::SaveAll);
    assert_eq!((read(&a), read(&b)), ("a".into(), "xb".into()), "test setup");
    assert!(reads(&h, "could not save"), "Save All could not save a.txt; b.txt is in front, and the window only says {:?}", said(&h));
}
#[test]
fn a1_two_that_cannot_be_opened() {
    let (a, b) = (file("a1o", "secret-one.txt", "a"), file("a1o", "secret-two.txt", "b"));
    mode(&a, 0);
    mode(&b, 0);
    let mut h = open(vec![]);
    h.state_mut().dialog_tx.send(DialogResult::Open(vec![a, b])).unwrap();
    h.run_steps(3);
    assert!(reads(&h, "secret-two"), "test setup: {:?}", said(&h));
    assert!(reads(&h, "secret-one"), "two files were chosen and neither can be opened; only one is named: {:?}", said(&h));
}
#[test]
fn a1_two_read_again() {
    let (a, b) = (file("a1r", "one.txt", "a"), file("a1r", "two.txt", "b"));
    let mut h = open(vec![a.clone(), b.clone()]);
    // Both are noticed in one round of the watcher, or at least in one frame.
    h.run_steps(2);
    std::fs::write(&a, "new a").unwrap();
    std::fs::write(&b, "new b").unwrap();
    std::thread::sleep(Duration::from_millis(2300));
    h.run_steps(3);
    assert!(tab(&h, "one.txt") == "new a" && tab(&h, "two.txt") == "new b", "test setup");
    assert!(reads(&h, "one.txt changed") || reads(&h, "2 files") || painted(&h).iter().any(|t| t.contains("one.txt") && t.contains("two.txt")), "two files were read again; the window says {:?}", said(&h));
}
#[test]
fn a1_two_errors_at_the_start() {
    let mut h = open(vec![]);
    run(&mut h, Cmd::WordWrap);
    let settings = h.state().settings_path.clone();
    type_str(&mut h, "precious");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    std::fs::write(state_dir().join("session.json"), "{oops").unwrap();
    std::fs::write(&settings, "{oops").unwrap();
    let h = open(vec![]);
    assert!(tabs(&h).iter().any(|t| t.1 == "precious") && reads(&h, "settings file has an error"), "test setup");
    assert!(reads(&h, "session was damaged"), "the session was damaged and the settings are too; only one is said: {:?}", said(&h));
}
#[test]
fn a1_a_setting_that_was_not_saved() {
    let mut h = open(vec![file("a1i", "a.txt", "x\n")]);
    run(&mut h, Cmd::WordWrap);
    let p = h.state().settings_path.clone();
    std::fs::write(&p, "{oops").unwrap();
    h.state_mut().actions.push(Action::SetTabWidth(7));
    h.run_steps(2);
    h.state_mut().toast = None;
    h.state_mut().actions.push(Action::IndentForAll);
    h.run_steps(3);
    assert!(read(&p) == "{oops", "test setup");
    assert!(reads(&h, "not saved"), "the settings file has an error, so this was not saved; the window says {:?}", said(&h));
}

// ------------------------------------------------------------------ 2: many files

fn many(folder: &str, n: usize) -> Vec<PathBuf> {
    let first = file(folder, "f0.txt", "red\n");
    (0..n).map(|i| {
        let p = first.with_file_name(format!("f{i}.txt"));
        std::fs::write(&p, "red\n").unwrap();
        p
    }).collect()
}
/// How long it takes to look up the real path of each once.
fn once(files: &[PathBuf]) -> Duration {
    let t = Instant::now();
    files.iter().for_each(|p| _ = std::fs::canonicalize(p));
    t.elapsed()
}
#[test]
fn a2_many_files_asked_for() {
    let fs = many("a2", 700);
    let mut h = open(vec![]);
    let t = Instant::now();
    h.state_mut().open_paths(fs.clone());
    let opened = t.elapsed();
    let files = fs.iter().map(|p| cli::Open { path: p.clone(), place: None, piped: false }).collect();
    let t = Instant::now();
    h.state_mut().take_request(cli::Request { files, wait: None });
    let asked = t.elapsed();
    println!("opened {opened:?} asked {asked:?} once {:?}", once(&fs));
    assert_eq!(h.state().docs.len(), 700, "test setup");
    assert!(asked < opened * 10 + Duration::from_millis(700), "700 files that are open already: the window stands still for {asked:?}; opening them took {opened:?}");
}
#[test]
fn a2_replacing_with_many_tabs() {
    let fs = many("a2r", 1500);
    let mut h = open(fs[..200].to_vec());
    h.state_mut().open_folder(fs[0].parent().unwrap().to_path_buf());
    panel(&mut h, "red", false, "blue");
    let t = Instant::now();
    h.state_mut().replace_in_files();
    let took = t.elapsed();
    let look = once(&fs);
    println!("took {took:?} once {look:?}");
    assert!(wait_s(&mut h, 40, |h| !h.state().at_work()), "test setup");
    assert!(took < look * 20 + Duration::from_millis(900), "200 tabs, 1500 files: the window stands still for {took:?}; looking up each path once takes {look:?}");
}
/// The line is for the right tab, whatever name the file has.
#[test]
fn a2_guard_the_right_tab() {
    let f = file("a2g", "a.txt", "1\n2\n3\n4\n");
    let link = f.with_file_name("link.txt");
    std::os::unix::fs::symlink(&f, &link).unwrap();
    let new = f.with_file_name("new.txt");
    let o = file("a2g", "o.txt", "1\n2\n3\n4\n");
    let mut h = open(vec![f.clone(), o.clone()]);
    let ask = |p: &Path, l| cli::Open { path: p.to_path_buf(), place: Some((l, 1)), piped: false };
    let round = f.parent().unwrap().join("..").join("a2g").join("o.txt");
    h.state_mut().take_request(cli::Request { files: vec![ask(&link, 3), ask(&round, 2), ask(&new, 1)], wait: None });
    h.run_steps(4);
    let at: Vec<(String, usize)> = h.state().docs.iter().map(|d| (d.title(), d.line_of(d.cursor))).collect();
    assert_eq!(at, [("a.txt".into(), 2), ("o.txt".into(), 1), ("new.txt".into(), 0)]);
}
/// Replaced in the tab and not on disk, also under another name.
#[test]
fn a2_guard_replace_in_tabs() {
    let f = file("a2t/p", "a.txt", "red\n");
    let g = file("a2t/p", "b.txt", "red\n");
    let link = f.parent().unwrap().with_file_name("q");
    std::os::unix::fs::symlink(f.parent().unwrap(), &link).unwrap();
    let mut h = open(vec![link.join("a.txt")]);
    h.state_mut().open_folder(f.parent().unwrap().to_path_buf());
    replace_files(&mut h, "red", false, "blue");
    assert_eq!((read(&f), read(&g), tab(&h, "a.txt")), ("red\\n".into(), "blue\\n".into(), "blue\n".into()));
}

// ------------------------------------------------------------------ 3, 4, 5, 11: a tab and its file

fn away(f: &Path) -> PathBuf {
    let g = f.with_file_name("away");
    std::fs::rename(f, &g).unwrap();
    g
}
/// An unchanged tab whose file is gone, and the window was closed.
fn closed_while_away(folder: &str, content: &[u8]) -> (PathBuf, PathBuf) {
    let f = file(folder, "a.txt", content);
    let mut h = open(vec![f.clone()]);
    let g = away(&f);
    assert!(wait_s(&mut h, 10, |h| h.state().doc().disk_changed == Some(DiskChange::Deleted)), "test setup");
    eframe::App::on_exit(h.state_mut(), None);
    (f, g)
}
#[test]
fn a3_back_before_the_start() {
    let (f, g) = closed_while_away("a3", b"one\n");
    std::fs::rename(&g, &f).unwrap();
    let mut h = open(vec![]);
    assert_eq!(text(&h), "one\n", "test setup");
    wait_s(&mut h, 5, |h| !dirty(h));
    assert!(!dirty(&h) && !close_asks(&mut h), "the file is as the tab shows it and nobody typed anything, but it counts as unsaved");
}
#[test]
fn a3_back_after_the_start() {
    let (f, g) = closed_while_away("a3b", b"one\n");
    let mut h = open(vec![]);
    noticed(&mut h);
    std::fs::rename(&g, &f).unwrap();
    wait_s(&mut h, 6, |h| !dirty(h));
    assert!(!dirty(&h) && !close_asks(&mut h), "the drive is back and nobody typed anything, but the tab counts as unsaved");
}
#[test]
fn a3_back_at_once() {
    let (f, g) = closed_while_away("a3c", b"one\n");
    let mut h = open(vec![]);
    std::fs::rename(&g, &f).unwrap();
    wait_s(&mut h, 6, |h| !reads(h, "no longer exists"));
    assert!(!reads(&h, "no longer exists"), "the file is back for 6 seconds, and the window says {:?}", sentences(&h));
}
/// The tab held the only copy: another text there does not replace it.
#[test]
fn a3_guard_another_text() {
    let (f, _) = closed_while_away("a3d", b"one\n");
    std::fs::write(&f, "other\n").unwrap();
    let mut h = open(vec![]);
    noticed(&mut h);
    assert_eq!((text(&h), read(&f)), ("one\n".into(), "other\\n".into()));
    assert!(dirty(&h) && close_asks(&mut h));
}
#[test]
fn a3_guard_edits_stay() {
    let f = file("a3e", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "x");
    let mut h = restarted(h);
    noticed(&mut h);
    assert!(text(&h) == "xone\n" && dirty(&h) && close_asks(&mut h));
}
/// Only the line ends or the encoding were changed.
#[test]
fn a3_guard_converted_only() {
    for (folder, how) in [("a3f", Action::Cmd(Cmd::EolCrLf)), ("a3g", Action::ConvertEncoding(encoding_rs::UTF_16LE, true))] {
        let f = file(folder, "a.txt", "one\n");
        let mut h = open(vec![f.clone()]);
        h.state_mut().actions.push(how);
        h.run_steps(3);
        assert!(dirty(&h), "test setup");
        let mut h = restarted(h);
        let i = h.state().docs.iter().position(|d| d.path.as_ref() == Some(&f)).unwrap();
        h.state_mut().active = i;
        noticed(&mut h);
        assert!(dirty(&h), "{folder}");
        press(&mut h, C, Key::S);
        assert_ne!(read(&f), "one\\n", "{folder}");
    }
}

/// Replaced by one that may not be read yet.
fn unreadable(folder: &str, old: &[u8], new: &[u8]) -> (H, PathBuf) {
    let f = file(folder, "a.txt", old);
    let mut h = open(vec![f.clone()]);
    assert!(wait_s(&mut h, 20, |h| !h.state().doc().pending_load), "test setup");
    let g = f.with_file_name("n");
    std::fs::write(&g, new).unwrap();
    mode(&g, 0);
    std::fs::rename(&g, &f).unwrap();
    (h, f)
}
fn told(h: &H) -> bool {
    ["permission", "could not", "cannot", "changed on disk"].iter().any(|s| reads(h, s))
}
#[test]
fn a4_it_is_said() {
    let (mut h, _) = unreadable("a4", b"old\n", b"new\n");
    assert!(wait_s(&mut h, 5, told), "the file was replaced and may not be read; the tab goes on showing {:?} and nothing is said", text(&h));
}
#[test]
fn a4_read_as_soon_as_it_can_be() {
    let (mut h, f) = unreadable("a4b", b"old\n", b"new\n");
    noticed(&mut h);
    mode(&f, 0o644);
    wait_s(&mut h, 8, |h| text(h) == "new\n");
    assert_eq!(text(&h), "new\n", "it can be read for 8 seconds; the window says {:?}", sentences(&h));
}
#[test]
fn a4_a_big_one() {
    let mut big = vec![b'a'; 13 << 20];
    big.iter_mut().step_by(100).for_each(|c| *c = b'\n');
    let (mut h, f) = unreadable("a4c", &big, &[&big[..], b"new\n"].concat());
    assert!(wait_s(&mut h, 6, told), "the big file was replaced and may not be read, and nothing is said");
    mode(&f, 0o644);
    let more = |h: &H| h.state().doc().len_chars() > 13 << 20;
    wait_s(&mut h, 12, more);
    assert!(more(&h), "it can be read for 12 seconds and still the old text is shown");
}
/// Typed meanwhile: not replaced unasked.
#[test]
fn a4_guard_typed_meanwhile() {
    let (mut h, f) = unreadable("a4d", b"old\n", b"new\n");
    noticed(&mut h);
    type_str(&mut h, "x");
    mode(&f, 0o644);
    noticed(&mut h);
    noticed(&mut h);
    assert_eq!(text(&h), "xold\n");
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "new\\n");
}

#[test]
fn a5_the_same_again_without_edits() {
    for (k, how) in SAME.into_iter().enumerate() {
        let f = file(&format!("a5/{k}"), "a.txt", "one\ntwo\n");
        let mut h = open(vec![f.clone()]);
        type_str(&mut h, "Z");
        press(&mut h, C, Key::S);
        h.state_mut().toast = None;
        again(&f, how);
        noticed(&mut h);
        assert!(!reads(&h, "changed on disk"), "{how}: the content is the same, the window says {:?}", said(&h));
        press(&mut h, C, Key::Z);
        assert_eq!(text(&h), "one\ntwo\n", "{how}: the content is the same, and Ctrl+Z does nothing any more");
    }
}
#[test]
fn a5_the_same_again_with_edits() {
    for (k, how) in SAME.into_iter().enumerate() {
        let f = file(&format!("a5e/{k}"), "a.txt", "one\ntwo\n");
        let mut h = open(vec![f.clone()]);
        type_str(&mut h, "Q");
        again(&f, how);
        noticed(&mut h);
        assert!(!reads(&h, "changed on disk"), "{how}: the content on disk is the one that was opened, the window says {:?}", sentences(&h));
        press(&mut h, C, Key::S);
        assert_eq!(read(&f), "Qone\\ntwo\\n", "{how}: Ctrl+S asks {:?}", h.state().asks);
    }
}
/// Saved before the change was noticed.
#[test]
fn a5_saved_at_once() {
    let f = file("a5s", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    again(&f, SAME[0]);
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "Qone\\n", "nobody changed what is in the file, and Ctrl+S asks {:?}", h.state().asks);
}
/// Away and back as another file with the same bytes, as after changing git branches.
#[test]
fn a5_away_and_back_with_edits() {
    let f = file("a5b", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    std::fs::remove_file(&f).unwrap();
    assert!(wait_s(&mut h, 10, |h| h.state().doc().disk_changed == Some(DiskChange::Deleted)), "test setup");
    std::fs::write(&f, "one\n").unwrap();
    wait_s(&mut h, 5, |h| h.state().doc().disk_changed.is_none());
    noticed(&mut h);
    assert!(text(&h) == "Qone\n" && dirty(&h), "test setup");
    assert!(!reads(&h, "changed on disk"), "the file is back as it was opened, the window says {:?}", sentences(&h));
}
/// Changed and changed back.
#[test]
fn a5_changed_back() {
    let f = file("a5c", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    std::fs::write(&f, "other\n").unwrap();
    assert!(wait_s(&mut h, 10, |h| reads(h, UNSAVED)), "test setup");
    std::fs::write(&f, "one\n").unwrap();
    noticed(&mut h);
    assert!(!reads(&h, "changed on disk"), "the file is again as it was opened, the window says {:?}", sentences(&h));
}
/// Written again with the same bytes while the window was closed.
#[test]
fn a5_the_same_again_while_closed() {
    let f = file("a5w", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    again(&f, SAME[1]);
    let mut h = open(vec![]);
    noticed(&mut h);
    assert!(text(&h) == "Qone\n" && dirty(&h), "test setup");
    assert!(!reads(&h, "changed on disk"), "the file has the content it was opened with, the window says {:?}", sentences(&h));
}
#[test]
fn a5_guard_another_text_while_closed() {
    let f = file("a5x", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    std::fs::write(&f, "two\n").unwrap();
    let mut h = open(vec![]);
    noticed(&mut h);
    assert!(text(&h) == "Qone\n" && reads(&h, UNSAVED));
}
/// The same letters are not enough: line ends, BOM and encoding count too.
#[test]
fn a5_guard_only_the_form_is_new() {
    for (k, new) in [&b"caf\xc3\xa9\r\n"[..], b"\xef\xbb\xbfcaf\xc3\xa9\n", b"\xff\xfec\0a\0f\0\xe9\0\n\0"].into_iter().enumerate() {
        for edits in [false, true] {
            let f = file(&format!("a5g/{k}{edits}"), "a.txt", "café\n");
            let mut h = open(vec![f.clone()]);
            if edits {
                type_str(&mut h, "Q");
            }
            std::fs::write(&f, new).unwrap();
            noticed(&mut h);
            if edits {
                assert!(reads(&h, UNSAVED), "{k}");
                press(&mut h, C, Key::S);
                assert_eq!(std::fs::read(&f).unwrap(), new, "{k}: replaced unasked");
            } else {
                type_str(&mut h, "Q");
                press(&mut h, C, Key::S);
                let l = fileio::decode(&std::fs::read(&f).unwrap(), None);
                let n = fileio::decode(new, None);
                assert_eq!((l.text.as_str(), l.eol, l.bom, l.encoding), ("Qcafé\n", n.eol, n.bom, n.encoding), "{k}");
            }
        }
    }
}
#[test]
fn a5_guard_other_text() {
    let f = file("a5o", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    std::fs::write(&f, "two\n").unwrap();
    assert!(wait_s(&mut h, 5, |h| text(h) == "two\n" && reads(h, "reloaded")));
    type_str(&mut h, "Q");
    std::fs::write(&f, "six\n").unwrap();
    press(&mut h, C, Key::S);
    assert!(read(&f) == "six\\n" && !h.state().asks.is_empty(), "replaced unasked before it was noticed");
}
/// “Keep my version” is about the file as it was then.
#[test]
fn a5_guard_kept_and_changed_again() {
    let f = file("a5k", "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    std::fs::write(&f, "two\n").unwrap();
    assert!(wait_s(&mut h, 5, |h| reads(h, UNSAVED)));
    click(&mut h, "Keep my version");
    assert!(!reads(&h, UNSAVED));
    std::fs::write(&f, "three\n").unwrap();
    assert!(wait_s(&mut h, 5, |h| reads(h, UNSAVED)));
    assert_eq!(text(&h), "Qone\n");
}

/// Typed, changed by another program, and taken back.
fn undone(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "Q");
    std::fs::write(&f, "other\n").unwrap();
    assert!(wait_s(&mut h, 10, |h| reads(h, UNSAVED)), "test setup");
    press(&mut h, C, Key::Z);
    (h, f)
}
#[test]
fn a11_no_changes_left() {
    let (mut h, _) = undone("a11");
    wait_s(&mut h, 5, |h| !reads(h, UNSAVED));
    assert!(!dirty(&h), "test setup");
    assert!(!reads(&h, UNSAVED), "nothing is unsaved, the tab says so too, but the window says {:?}", sentences(&h));
}
/// The tab does not show what is in the file: that must stay known.
#[test]
fn a11_guard_not_forgotten() {
    let (mut h, _) = undone("a11g");
    noticed(&mut h);
    assert!(text(&h) == "other\n" || reads(&h, "changed on disk"));
}
/// One Ctrl+Z too many, on the way through the saved text: Redo brings it back.
#[test]
fn a11_guard_redo() {
    let (mut h, _) = undone("a11r");
    noticed(&mut h);
    run(&mut h, Cmd::Redo);
    assert_eq!(text(&h), "Qone\n", "what was typed is gone for good");
}

// ------------------------------------------------------------------ 6: rules changed by another program

fn looked_at_again(h: &mut H) {
    // The user comes back from the other program.
    h.event(egui::Event::WindowFocused(false));
    h.run_steps(2);
    std::thread::sleep(Duration::from_millis(30));
    h.event(egui::Event::WindowFocused(true));
    h.run_steps(2);
    noticed(h);
    let id = h.state().editor.id();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(2);
}
#[test]
fn a6_rules_changed() {
    let f = ruled("a6", "a.txt", "one\n", TWO);
    let mut h = open(vec![f.clone()]);
    std::fs::write(f.with_file_name(".editorconfig"), TABS).unwrap();
    looked_at_again(&mut h);
    press(&mut h, N, Key::Tab);
    assert_eq!(text(&h), "\tone\n", "the rules ask for tabs now");
}
#[test]
fn a6_rules_that_are_new_or_gone() {
    let f = file("a6n", "a.txt", "one\n");
    let r = f.with_file_name(".editorconfig");
    let mut h = open(vec![f.clone()]);
    std::fs::write(&r, TABS).unwrap();
    looked_at_again(&mut h);
    press(&mut h, N, Key::Tab);
    assert_eq!(text(&h), "\tone\n", "there are rules now, and they ask for tabs");
    press(&mut h, C, Key::Z);
    std::fs::write(&r, format!("root=true\n[*]\n{TRIM}")).unwrap();
    looked_at_again(&mut h);
    std::fs::remove_file(&r).unwrap();
    looked_at_again(&mut h);
    type_str(&mut h, "x  \n");
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "x  \\none\\n", "the rules are gone");
}
#[test]
fn a6_guard_own_choice() {
    let f = ruled("a6g", "a.txt", "one\n", TWO);
    let mut h = open(vec![f.clone()]);
    h.state_mut().actions.push(Action::SetTabWidth(3));
    std::fs::write(f.with_file_name(".editorconfig"), "root=true\n[*]\nindent_style=space\nindent_size=8\n").unwrap();
    looked_at_again(&mut h);
    press(&mut h, N, Key::Tab);
    assert_eq!(text(&h), "   one\n");
}

// ------------------------------------------------------------------ 7: Save and Close

fn save_close(name: &str, b: &[u8], m: u32, typed: &str) -> (Option<bool>, String, String, u64) {
    use std::os::unix::fs::MetadataExt;
    let f = file(&format!("a7{name}"), "a.txt", b);
    mode(&f, m);
    let node = std::fs::metadata(&f).unwrap().ino();
    let mut h = open(vec![file(&format!("a7{name}"), "o.txt", "o")]);
    let t = waits(&mut h, &f);
    type_str(&mut h, typed);
    click(&mut h, "Save and Close");
    wait_s(&mut h, 3, |_| t.is_finished());
    let done = t.is_finished().then(|| t.join().unwrap());
    (done, tab(&h, "a.txt"), read(&f), std::fs::metadata(&f).unwrap().ino() ^ node)
}
#[test]
fn a7_a_read_only_file() {
    let r = save_close("", b"one\n", 0o444, "");
    assert_eq!((r.0, r.1.as_str()), (Some(true), "(closed)"), "nothing is unsaved, but “Save and Close” does not close; the other program waits on");
}
#[test]
fn a7_guard_typed() {
    let r = save_close("g", b"one\n", 0o644, "x");
    assert_eq!((r.0, r.1.as_str(), r.2.as_str()), (Some(true), "(closed)", "xone\\n"));
}
/// A file that is only looked at stays, byte for byte.
#[test]
fn a7_bytes_of_a_file_only_looked_at() {
    let r = save_close("b", b"end \xe6\x97", 0o644, "");
    assert_eq!((r.0, r.1.as_str(), r.2.as_str()), (Some(true), "(closed)", "end \\xe6\\x97"), "nothing was typed, and “Save and Close” changed the file");
}

// ------------------------------------------------------------------ 8: any line break

fn all_x(pat: &str, t: &str) -> String {
    let mut d = Document::from_text(t.into(), None, "t".into());
    let q = crate::search::Query { text: pat.into(), regex: true, case: true, whole_word: false };
    let mut s = SearchState::new(q, "X".into());
    search::replace_all(&mut s, &mut d);
    d.rope.to_string()
}
#[test]
fn a8_a_line_break_is_needed() {
    for (p, want) in [
        (r"foo\r\n?bar", "foobar X"),
        (r"foo(?:\r\n?|\n)bar", "foobar X"),
        (r"foo(?:\n|\r\n?)bar", "foobar X"),
        (r"foo\r\n??bar", "foobar X"),
        (r"foo\r\n*bar", "foobar X"),
        (r"foo\r\n{0,1}bar", "foobar X"),
    ] {
        assert_eq!(all_x(p, "foobar foo\nbar"), want, "“{p}” in “foobar foo⏎bar”: in every other editor only the second place fits");
    }
}
#[test]
fn a8_guard_other_line_breaks() {
    for (p, t, want) in [
        (r"a\r\nb", "ab a\nb", "ab X"),
        (r"a(\r\n)?b", "ab a\nb", "X X"),
        (r"a(?:\r\n)*b", "ab a\n\nb", "X X"),
        (r"a\r?\nb", "ab a\nb", "ab X"),
        (r"a\r\n+b", "ab a\nb", "ab X"),
        (r"a(?:\r\n){2}b", "a\n\nb a\nb", "X a\nb"),
        (r"a[\r\n]+b", "ab a\n\nb", "ab X"),
        (r"a\r\n\?b", "a\n?b a\nb", "X a\nb"),
        (r"\\r\\n?", r"a\r\n a\r\", "aX aX"),
        (r"a\r\n\{0}b", "a\n{0}b", "X"),
        (r"\r\n", "a\n\nb", "aXXb"),
    ] {
        assert_eq!(all_x(p, t), want, "{p}");
    }
}

// ------------------------------------------------------------------ 9: renamed while replacing

#[test]
fn a9_renamed_while_replacing() {
    let fs = many("a9/p/sub", 400);
    let d = fs[0].parent().unwrap().to_path_buf();
    let mut h = open(vec![d.parent().unwrap().to_path_buf()]);
    panel(&mut h, "red", false, "blue");
    h.state_mut().folder_events(vec![tree::Event::Rename(d.clone())]);
    h.run_steps(3);
    press(&mut h, C, Key::A);
    type_str(&mut h, "other");
    h.state_mut().replace_in_files();
    // Some are done, most are not.
    let t = Instant::now();
    while read(&fs[4]) == "red\\n" && t.elapsed().as_secs() < 20 {}
    assert!(h.state().at_work(), "test setup");
    press(&mut h, N, Key::Enter);
    assert!(wait_s(&mut h, 40, |h| !h.state().at_work()));
    // If it was refused, that is said in the window, which is left.
    press(&mut h, N, Key::Escape);
    h.run_steps(3);
    let now = if d.exists() { d.clone() } else { d.with_file_name("other") };
    let blue = || std::fs::read_dir(&now).unwrap().flatten().filter(|e| std::fs::read_to_string(e.path()).unwrap() != "red\n").count();
    let n = blue();
    println!("moved {}, replaced {n}, {:?}", !d.exists(), note(&h));
    assert!(n > 0, "test setup");
    click(&mut h, "Undo Replacing");
    assert!(wait_s(&mut h, 40, |h| note(h).ends_with("put back")), "test setup");
    assert_eq!(blue(), 0, "of {n} files that were replaced so many cannot be put back; the window says {:?}", note(&h));
}
/// Afterwards it works as ever.
#[test]
fn a9_guard_renamed_later() {
    let fs = many("a9g/p/sub", 5);
    let d = fs[0].parent().unwrap().to_path_buf();
    let mut h = open(vec![d.parent().unwrap().to_path_buf()]);
    replace_files(&mut h, "red", false, "blue");
    h.state_mut().folder_events(vec![tree::Event::Rename(d.clone())]);
    h.run_steps(3);
    press(&mut h, C, Key::A);
    type_str(&mut h, "other");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    assert!(!d.exists());
    click(&mut h, "Undo Replacing");
    assert!(wait_s(&mut h, 10, |h| note(h).ends_with("put back")));
    assert_eq!(read(&d.with_file_name("other").join("f3.txt")), "red\\n");
}

// ------------------------------------------------------------------ 10: a big file in an old encoding

fn grown(big: bool, more: &[u8]) -> H {
    let mut b = if big { vec![b'a'; 13 << 20] } else { Vec::new() };
    b.iter_mut().step_by(100).for_each(|c| *c = b'\n');
    b.extend_from_slice(b"\ncaf\xe9 d\xe9j\xe0 vu\n");
    let f = file("a10", &format!("{big}.txt"), &b);
    let mut h = open(vec![f.clone()]);
    assert!(wait_s(&mut h, 20, |h| !h.state().doc().pending_load), "test setup");
    assert!(text(&h).ends_with("café déjà vu\n"), "test setup");
    let was = h.state().doc().revision;
    add(&f, more);
    assert!(wait_s(&mut h, 20, |h| h.state().doc().revision != was), "test setup");
    h
}
#[test]
fn a10_letters_stay() {
    let line = encoding_rs::WINDOWS_1251.encode("Привет, как дела? Это проверка кодировки. Ещё немного русского текста.\n").0.into_owned();
    for big in [false, true] {
        let h = grown(big, &line.repeat(20));
        assert!(text(&h).contains("café déjà vu\n"), "big: {big}. Lines were added at the end, and now the old ones have other letters: {}", h.state().doc().encoding.name());
    }
}
/// Bytes that do not fit the old encoding are a reason to look again.
#[test]
fn a10_guard_now_utf8() {
    let f = file("a10u", "a.txt", [&vec![b'a'; 13 << 20][..], b"\ncaf\xe9\n"].concat());
    let mut h = open(vec![f.clone()]);
    assert!(wait_s(&mut h, 20, |h| !h.state().doc().pending_load && text(h).ends_with("café\n")), "test setup");
    std::fs::write(&f, [&vec![b'a'; 13 << 20][..], "\ncafé 日本\n".as_bytes()].concat()).unwrap();
    assert!(wait_s(&mut h, 20, |h| text(h).ends_with("café 日本\n")));
}

// ------------------------------------------------------------------ data safety

struct Rnd(u64);
impl Rnd {
    fn n(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n as u64) as usize
    }
    fn text(&mut self, parts: &[&str], n: usize) -> String {
        (0..self.n(n) + 1).map(|_| parts[self.n(parts.len())]).collect()
    }
}
/// Icons, control characters, signs without width, and others that are easily lost.
/// U+F0000 to U+FFFF0 are left out where the clipboard is used: NoBoxes.
const ODD: [&str; 26] = [
    "a", "b c", "\n", "\n", " ", "\t", "\u{e0b0}", "\u{f015}", "\u{100001}", "\0", "\u{1}", "\u{1b}[0m", "\u{7f}", "\u{85}", "\u{b}", "\u{c}", "\u{200b}", "\u{200d}", "\u{feff}", "\u{2028}", "\u{a0}", "\u{3000}", "\u{ad}", "e\u{301}", "👨\u{200d}👩", "日",
];
fn visible(t: &str) -> String {
    t.escape_default().to_string()
}
fn copied(h: &mut H, e: egui::Event) -> Option<String> {
    h.event(e);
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
/// Bytes that were opened without a warning are written back as they were.
#[test]
fn ax_fuzz_files() {
    let mut r = Rnd(0x9e3779b97f4a7c15);
    let parts: Vec<Vec<u8>> = ODD.iter().map(|s| s.as_bytes().to_vec()).chain([b"\r".to_vec(), b"\r\n".to_vec(), b"\xe9".to_vec(), b"\xff".to_vec(), b"\x1b(B".to_vec(), b"\x1b(J".to_vec(), b"\x1b$B".to_vec(), b"\x0e".to_vec(), b"\x0f".to_vec(), "\u{f0001}".as_bytes().to_vec()]).collect();
    let mut bad = std::collections::BTreeMap::new();
    for _ in 0..200_000 {
        let some = r.n(parts.len()) + 1;
        let b: Vec<u8> = (0..r.n(12) + 1).flat_map(|_| parts[r.n(parts.len()).min(some)].clone()).collect();
        let l = fileio::decode(&b, None);
        if l.decode_errors || l.mixed_eol {
            continue;
        }
        if let Ok(out) = fileio::encode(&l.text, l.encoding, l.bom, l.eol) {
            // Shift_JIS has several codes for some letters; the text is the same.
            if out != b && l.encoding != encoding_rs::SHIFT_JIS {
                let e = bad.entry(l.encoding.name()).or_insert((0, String::new()));
                e.0 += 1;
                if e.1.is_empty() || e.1.len() > b.escape_ascii().to_string().len() {
                    e.1 = b.escape_ascii().to_string();
                }
            }
        }
    }
    assert!(bad.is_empty(), "opened without a warning, saved with other bytes: {bad:?}");
}
/// Cut and pasted at the same places, taken back and done again.
#[test]
fn ax_fuzz_cut_and_paste() {
    let mut h = open(vec![]);
    let mut r = Rnd(77);
    let mut bad = Vec::new();
    for case in 0..500 {
        let t = r.text(&ODD, 14);
        let mut d = Document::from_text(t.clone(), None, "t".into());
        d.force_dirty = true;
        h.state_mut().docs = vec![d];
        h.state_mut().active = 0;
        let n = t.chars().count();
        // Selections apart from each other.
        let mut p: Vec<usize> = (0..2 * (1 + r.n(3))).map(|_| r.n(n + 1)).collect();
        p.sort_unstable();
        p.dedup();
        let at: Vec<(usize, usize)> = p.chunks_exact(2).map(|c| (c[0], c[1])).collect();
        if at.is_empty() {
            continue;
        }
        cursors(&mut h, &at);
        let Some(c) = copied(&mut h, egui::Event::Cut) else { bad.push(format!("{case}: nothing copied")); continue };
        let cut = text(&h);
        let left: String = t.chars().enumerate().filter(|(i, _)| !at.iter().any(|a| a.0 <= *i && *i < a.1)).map(|c| c.1).collect();
        h.event(egui::Event::Paste(c.clone()));
        h.run_steps(2);
        let back = text(&h);
        h.state_mut().doc_mut().undo();
        h.state_mut().doc_mut().undo();
        let undone = text(&h);
        if cut != left || back != t || undone != t {
            bad.push(format!("{case}: {} at {at:?}: copied {} left {} back {} undone {}", visible(&t), visible(&c), visible(&cut), visible(&back), undone == t));
        }
    }
    println!("{}", bad.len());
    assert!(bad.is_empty(), "{:#?}", &bad[..bad.len().min(6)]);
}
/// Beautify may move white space, nothing else.
#[test]
fn ax_fuzz_beautify() {
    let mut r = Rnd(99);
    let mut bad = std::collections::BTreeMap::new();
    let code = ["{", "}", "\"", "x", ";", ",", ":", "1", "(", ")", "//", "#", "<a>", "</a>", "[", "]", "'"];
    let parts: Vec<&str> = ODD.into_iter().chain(["\u{f0001}"]).chain(code).collect();
    for lang in [None, Some("JSON"), Some("XML"), Some("HTML"), Some("CSS"), Some("C"), Some("Rust"), Some("JavaScript"), Some("Python"), Some("Markdown"), Some("YAML"), Some("INI"), Some("Lua"), Some("SQL"), Some("Bourne Again Shell (bash)")] {
        let kind = || format::builtin_for(lang);
        for k in 0..4000 {
            let inner = r.text(&parts, 10);
            let t = match lang {
                Some("JSON") => format!("{{\"k\":\"{}\",\"l\":[1,2]}}", inner.replace(['"', '\n', '\t'], "")),
                Some("XML") => format!("<r><b>{}</b><c/></r>", inner.replace(['<', '&'], "")),
                _ => inner,
            };
            let out = if k % 2 == 0 { format::run_builtin(kind(), &t, "  ") } else { format::run_selection(kind(), "x\n", &t, false, "  ") };
            let Ok(out) = out else { continue };
            let solid = |t: &str| -> String { t.chars().filter(|c| !matches!(c, ' ' | '\t' | '\n')).collect() };
            // `;;` is one `;` in a style sheet, and a page break a blank.
            let solid = |t: &str| if lang == Some("CSS") { solid(t).replace([';', '\u{c}'], "") } else { solid(t) };
            if solid(&t) != solid(&out) {
                let e = bad.entry(lang).or_insert((0, String::new(), String::new()));
                e.0 += 1;
                if e.1.is_empty() || t.len() < e.1.len() {
                    (e.1, e.2) = (visible(&t), visible(&out));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Commands of the Edit menu on whole texts: what they may not touch stays.
#[test]
fn ax_fuzz_commands() {
    let mut h = open(vec![]);
    let mut r = Rnd(1234);
    let mut bad = std::collections::BTreeMap::new();
    let solid = |t: &str| -> Vec<char> {
        let mut v: Vec<char> = t.chars().filter(|c| !matches!(c, ' ' | '\t' | '\n' | '*' | '_')).collect();
        v.sort_unstable();
        v
    };
    // Not JoinLines: it takes all kinds of blanks at the seams, on purpose.
    let cmds: Vec<Cmd> = vec![Cmd::MoveUp, Cmd::MoveDown, Cmd::Indent, Cmd::Outdent, Cmd::MdBold, Cmd::MdItalic, Cmd::Beautify];
    for _ in 0..1200 {
        let t = r.text(&ODD, 14);
        let c = cmds[r.n(cmds.len())];
        let f = PathBuf::from("/nonexistent/a.md");
        let mut d = Document::from_text(t.clone(), Some(f).filter(|_| matches!(c, Cmd::MdBold | Cmd::MdItalic)), "t".into());
        d.redetect_syntax();
        d.force_dirty = true;
        h.state_mut().docs = vec![d];
        h.state_mut().active = 0;
        let n = t.chars().count();
        let (a, b) = (r.n(n + 1), r.n(n + 1));
        cursors(&mut h, &[(a, b)]);
        run(&mut h, c);
        let now = text(&h);
        if solid(&now) != solid(&t) {
            let e = bad.entry(format!("{c:?}")).or_insert((0, String::new(), String::new()));
            e.0 += 1;
            if e.1.is_empty() || visible(&t).len() < e.1.len() {
                (e.1, e.2) = (visible(&t), visible(&now));
            }
        }
        while h.state_mut().doc_mut().undo() {}
        if text(&h) != t {
            bad.insert(format!("undo {c:?}"), (1, visible(&t), visible(&text(&h))));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Unsaved text comes back from the backup as it was.
#[test]
fn ax_fuzz_restart() {
    let mut r = Rnd(4321);
    for _ in 0..12 {
        let t = "x".to_string() + &r.text(&ODD, 30) + "\u{f0001}";
        let mut h = open(vec![]);
        run(&mut h, Cmd::New);
        h.event(egui::Event::Paste(t.clone()));
        h.run_steps(2);
        let h = restarted(h);
        assert!(tabs(&h).iter().any(|x| x.1 == t), "{} became {:?}", visible(&t), tabs(&h));
    }
}
/// Replaced in tabs and on disk, and put back.
#[test]
fn ax_fuzz_replace() {
    let mut r = Rnd(555);
    let dir = file("axr/p", "0.txt", "red").parent().unwrap().to_path_buf();
    let mut want = Vec::new();
    for i in 0..120 {
        let t = r.text(&ODD, 12) + "red" + &r.text(&ODD, 12);
        std::fs::write(dir.join(format!("{i}.txt")), &t).unwrap();
        want.push(t);
    }
    let open_ones: Vec<PathBuf> = (0..20).map(|i| dir.join(format!("{i}.txt"))).collect();
    let mut h = open(open_ones);
    h.state_mut().open_folder(dir.clone());
    replace_files(&mut h, "red", false, "\u{f015}$1");
    let mut other = Vec::new();
    for (i, t) in want.iter().enumerate() {
        // One with NUL counts as a program: it is not searched.
        let new = if t.contains('\0') { t.clone() } else { t.replace("red", "\u{f015}$1") };
        let now = if i < 20 { h.state().docs[i].rope.to_string() } else { std::fs::read_to_string(dir.join(format!("{i}.txt"))).unwrap() };
        if now != new {
            other.push(format!("{i}: {} became {}", visible(t), visible(&now)));
        }
    }

    assert!(other.is_empty(), "{:#?}", &other[..other.len().min(5)]);
    click(&mut h, "Undo Replacing");
    assert!(wait_s(&mut h, 20, |h| note(h).ends_with("put back")), "test setup");
    assert!((20..120).all(|i| std::fs::read_to_string(dir.join(format!("{i}.txt"))).unwrap() == want[i]));
}
/// One line of three million signs.
#[test]
fn ax_guard_a_very_long_line() {
    let t = "ab\u{f015}\0 日x".repeat(500_000);
    let f = file("axl", "a.txt", &t);
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::SelectAll);
    let c = copied(&mut h, egui::Event::Cut).unwrap();
    assert!(c == t && text(&h).is_empty());
    h.event(egui::Event::Paste(c));
    h.run_steps(2);
    type_str(&mut h, "!");
    press(&mut h, C, Key::S);
    assert!(std::fs::read(&f).unwrap() == format!("{t}!").as_bytes());
    for _ in 0..3 {
        press(&mut h, C, Key::Z);
    }
    assert!(text(&h) == t);
}
/// Page breaks, as in GNU sources: a line of its own with U+000C.
#[test]
fn ax1_page_breaks() {
    for (lang, t) in [("C", "int a;\n\u{c}\nint b;\n"), ("Python", "a = 1\n\u{c}\nb = 2\n"), ("Lua", "a = 1\n\u{c}\nb = 2\n")] {
        let out = format::run_builtin(format::builtin_for(Some(lang)), t, "    ").unwrap_or(t.into());
        assert!(out.contains('\u{c}'), "{lang}: Beautify made {} of {}", visible(&out), visible(t));
    }
}
/// Plain letters with a code for terminals are no Japanese mail.
#[test]
fn ax2_codes_for_terminals() {
    let f = file("ax2", "a.txt", "one \x1b(J two\n");
    let mut h = open(vec![f.clone()]);
    let warned = sees(&h, "not valid");
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert!(warned || read(&f) == "xone \\x1b(J two\\n", "opened as {} without a warning, one letter typed, saved: {}", h.state().doc().encoding.name(), read(&f));
}
#[test]
fn ax2_guard_japanese_mail() {
    let f = file("ax2g", "a.txt", b"\x1b$BF|K\\\x1b(B abc\n");
    let mut h = open(vec![f.clone()]);
    assert_eq!(text(&h), "日本 abc\n");
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "x\\x1b$BF|K\\\\\\x1b(B abc\\n");
}
