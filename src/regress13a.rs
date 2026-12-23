//! Proofs for round 13, letter a, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; ax are found while proving. Run each in
//! its own process: they share one session folder per process.
use super::regress2::{C, H, N, file, open, run};
use super::ui_tests::{isolated_env, press, text, type_str};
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

// ------------------------------------------------------------------ 1: broken bytes while a program waits

const CUT: &[u8] = b"end \xe6\x97";
#[test]
fn a1_bytes_that_saving_destroys() {
    let f = file("a1", "MSG", CUT);
    let mut h = open(vec![file("a1", "o.txt", "o")]);
    let _t = waits(&mut h, &f);
    let warned = sees(&h, "saving will replace");
    click(&mut h, "Save and Close");
    // It may ask first, or leave the bytes alone.
    assert!(warned || read(&f) == "end \\xe6\\x97", "nothing said that bytes would be lost, and “Save and Close” made {} of them", read(&f));
}
#[test]
fn a1_a_file_that_may_not_be_changed() {
    let f = file("a1w", "conf", "x\n");
    let mut h = open(vec![file("a1w", "o.txt", "o")]);
    let _t = waits(&mut h, &f);
    // As for a file of the administrator, which a test cannot make.
    h.state_mut().doc_mut().no_write = true;
    h.run_steps(3);
    assert!(sees(&h, "administrator"), "that this file needs the administrator's password is not said while a program waits for it");
}
#[test]
fn a1_guard_waiting_is_said() {
    let f = file("a1g", "MSG", "fine\n");
    let mut h = open(vec![file("a1g", "o.txt", "o")]);
    let t = waits(&mut h, &f);
    assert!(sees(&h, "waiting for this file") && !sees(&h, "saving will replace"));
    type_str(&mut h, "x");
    click(&mut h, "Save and Close");
    assert!(t.join().unwrap() && read(&f) == "xfine\\n");
}
/// Whatever else is said, it can still be saved and closed with one button.
#[test]
fn a1_guard_the_button_stays() {
    let f = file("a1b", "MSG", CUT);
    let mut h = open(vec![file("a1b", "o.txt", "o")]);
    let _t = waits(&mut h, &f);
    assert!(has(&h, "Save and Close"));
}

// ------------------------------------------------------------------ 2: a followed file that is gone

/// Followed, then deleted, and the window has noticed.
fn gone(folder: &str, content: &[u8]) -> (H, PathBuf) {
    let f = file(folder, "a.log", content);
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::FollowEnd);
    assert!(h.state().doc().follow.is_some(), "test setup");
    std::fs::remove_file(&f).unwrap();
    assert!(wait_s(&mut h, 10, |h| h.state().doc().disk_changed == Some(DiskChange::Deleted)), "test setup");
    h.run_steps(2);
    (h, f)
}
#[test]
fn a2_save_the_only_copy() {
    let (mut h, f) = gone("a2", b"only copy\n");
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "only copy\\n", "the file is gone and Ctrl+S does not bring it back, but says {:?}", said(&h));
}
#[test]
fn a2_save_when_closing() {
    let (mut h, f) = gone("a2c", b"only copy\n");
    let i = h.state().active;
    h.state_mut().request_close(i);
    h.run_steps(4);
    click(&mut h, "Save");
    assert_eq!((read(&f), tab(&h, "a.log")), ("only copy\\n".into(), "(closed)".into()), "“Save changes to a.log?” was answered with “Save”; left: the file and the tab, message {:?}", said(&h));
}
/// What is not shown of its end while it is followed.
#[test]
fn a2_with_its_end() {
    for (folder, stop) in [("a2e", true), ("a2f", false)] {
        let (mut h, f) = gone(folder, b"one\nten 10%\r");
        if stop {
            run(&mut h, Cmd::FollowEnd);
        }
        press(&mut h, C, Key::S);
        assert_eq!(read(&f), "one\\nten 10%\\n", "stopped first: {stop}; the file ended with a line break (CR), message {:?}", said(&h));
    }
}
/// A program is writing it: no other file in its place.
#[test]
fn a2_guard_still_there() {
    use std::os::unix::fs::MetadataExt;
    let f = file("a2g", "a.log", "start\n");
    let node = std::fs::metadata(&f).unwrap().ino();
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::FollowEnd);
    press(&mut h, C, Key::S);
    add(&f, b"more\n");
    assert_eq!((std::fs::metadata(&f).unwrap().ino(), h.state().doc().follow.is_some()), (node, true));
    assert!(wait_s(&mut h, 10, |h| text(h) == "start\nmore\n"));
}
/// There is a new one, only not noticed yet: it is not replaced unasked.
#[test]
fn a2_guard_a_new_one() {
    let (mut h, f) = gone("a2n", b"old\n");
    std::fs::write(&f, "new day\n").unwrap();
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "new day\\n");
}

// ------------------------------------------------------------------ 3: the answer goes to another file

const A: &str = "{\"a\":1,\"b\":[1,2]}";
const B: &str = "{\"mine\":1,\"as\":[1,2]}";
/// Beautify with a formatter that needs trust, and another file while it is asked.
fn trust(folder: &str) -> H {
    let a = file(folder, "a.json", A);
    let b = file(folder, "b.json", B);
    let mut h = open(vec![a]);
    let tool = isolated_env().join("bin/prettier");
    std::fs::write(&tool, "#!/bin/sh\ncat >/dev/null\necho '{ \"by\": \"prettier\" }'\n").unwrap();
    mode(&tool, 0o755);
    run(&mut h, Cmd::Beautify);
    assert!(has(&h, "Use Built-in") && h.state().docs.len() == 1, "test setup: {:?}", h.state().asks);
    comes_in(&mut h, &b);
    assert!(has(&h, "Use Built-in") && h.state().docs.len() == 2, "test setup: not asked any more");
    h
}
#[test]
fn a3_use_built_in() {
    let mut h = trust("a3");
    click(&mut h, "Use Built-in");
    assert!(tab(&h, "b.json") == B && tab(&h, "a.json") != A, "Beautify was chosen for a.json; b.json came in while it was asked. Now a.json is {:?}, b.json {:?}", tab(&h, "a.json"), tab(&h, "b.json"));
}
#[test]
fn a3_trust_folder() {
    let mut h = trust("a3t");
    click(&mut h, "Trust Folder");
    assert!(wait_s(&mut h, 20, |h| h.state().formatting.is_none() && (tab(h, "a.json") != A || tab(h, "b.json") != B)), "test setup: nothing was formatted");
    assert!(tab(&h, "b.json") == B && tab(&h, "a.json").contains("prettier"), "a.json is {:?}, b.json {:?}", tab(&h, "a.json"), tab(&h, "b.json"));
}
#[test]
fn a3_guard_cancel() {
    let mut h = trust("a3c");
    click(&mut h, "Cancel");
    h.run_steps(5);
    assert_eq!((tab(&h, "a.json"), tab(&h, "b.json")), (A.into(), B.into()));
}
/// The other questions know their file.
fn two(folder: &str, a: &[u8]) -> (H, PathBuf, PathBuf) {
    let (a, b) = (file(folder, "a.txt", a), file(folder, "b.txt", "bravo\n"));
    (open(vec![a.clone()]), a, b)
}
#[test]
fn a3_guard_overwrite() {
    let (mut h, a, b) = two("a3o", b"alpha\n");
    type_str(&mut h, "X");
    std::fs::write(&a, "from elsewhere\n").unwrap();
    press(&mut h, C, Key::S);
    comes_in(&mut h, &b);
    assert_eq!(h.state().doc().title(), "b.txt", "test setup");
    click(&mut h, "Replace it");
    assert_eq!((read(&a), read(&b), tab(&h, "b.txt")), ("Xalpha\\n".into(), "bravo\\n".into(), "bravo\n".into()));
}
#[test]
fn a3_guard_reload() {
    let (mut h, _, b) = two("a3r", b"alpha\n");
    type_str(&mut h, "X");
    h.state_mut().actions.push(Action::ReloadActive);
    h.run_steps(3);
    comes_in(&mut h, &b);
    type_str(&mut h, "Y");
    let was = tab(&h, "b.txt");
    click(&mut h, "Reload");
    assert_eq!((tab(&h, "a.txt"), tab(&h, "b.txt")), ("alpha\n".into(), was));
}
#[test]
fn a3_guard_utf8() {
    let (mut h, a, b) = two("a3u", b"caf\xe9 cr\xe8me br\xfbl\xe9e, voil\xe0 le caf\xe9\n");
    type_str(&mut h, "日本");
    press(&mut h, C, Key::S);
    comes_in(&mut h, &b);
    click(&mut h, "Save as UTF-8");
    assert!(std::fs::read_to_string(&a).is_ok_and(|t| t.starts_with("日本café")) && read(&b) == "bravo\\n");
    assert!(!h.state().docs.iter().any(|d| d.is_dirty()));
}
#[test]
fn a3_guard_close() {
    for (folder, button) in [("a3x", "Save"), ("a3y", "Don't Save")] {
        let (mut h, a, b) = two(folder, b"alpha\n");
        type_str(&mut h, "X");
        let i = h.state().active;
        h.state_mut().request_close(i);
        h.run_steps(4);
        comes_in(&mut h, &b);
        click(&mut h, button);
        assert_eq!((tab(&h, "a.txt"), tab(&h, "b.txt")), ("(closed)".into(), "bravo\n".into()));
        assert_eq!((read(&a), read(&b)), (if button == "Save" { "Xalpha\\n" } else { "alpha\\n" }.into(), "bravo\\n".into()));
    }
}

// ------------------------------------------------------------------ 4: \r in a regular expression

/// Find and Replace with a regular expression in the tab.
fn swap(h: &mut H, find: &str, with: &str) {
    run(h, Cmd::Replace);
    let s = &mut h.state_mut().search;
    (s.query.text, s.query.regex, s.replace) = (find.into(), true, with.into());
    h.run_steps(3);
    click(h, "Replace All");
}
#[test]
fn a4_line_break_as_in_notepad() {
    let f = file("a4", "a.txt", "a;b\r\n");
    let mut h = open(vec![f.clone()]);
    swap(&mut h, ";", r"\r\n");
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "a\\r\\nb\\r\\n", "; replaced with \\r\\n in a CR LF file; on the right what it should be");
}
#[test]
fn a4_one_at_a_time() {
    let mut h = open(vec![file("a4o", "a.txt", "a;b\r\n")]);
    run(&mut h, Cmd::Replace);
    let s = &mut h.state_mut().search;
    (s.query.text, s.query.regex, s.replace) = (";".into(), true, r"\r\n".into());
    h.run_steps(3);
    for _ in 0..2 {
        click(&mut h, "Replace");
    }
    assert_eq!(text(&h), "a\nb\n");
}
#[test]
fn a4_search_for_line_breaks() {
    let mut h = open(vec![file("a4s", "a.txt", "a\r\nb\r\n")]);
    swap(&mut h, r"\r\n", "+");
    assert_eq!(text(&h), "a+b+", "\\r\\n was looked for in a CR LF file");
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
#[test]
fn a4_in_files() {
    let f = file("a4f", "a.txt", "a;b\r\n");
    let mut h = open(vec![f.parent().unwrap().to_path_buf()]);
    replace_files(&mut h, ";", true, r"\r\n");
    assert_eq!(read(&f), "a\\r\\nb\\r\\n");
}
#[test]
fn a4_guard_other_signs() {
    // Find, with, before, after.
    for (k, (q, w, a, b)) in [
        (";", r"\n", "a;b", "a\nb"),
        (";", r"\t", "a;b", "a\tb"),
        (";", r"\\r\\n", "a;b", r"a\r\nb"),
        (r"\\r\\n", "+", r"a\r\nb", "a+b"),
        (r"[\r\n]", "+", "a\nb", "a+b"),
        (r"[^\r\n]", "+", "a\nb", "+\n+"),
        (r"\r?\n", "+", "a\nb", "a+b"),
        (r"\n", "+", "a\nb", "a+b"),
    ].into_iter().enumerate() {
        let mut h = open(vec![file("a4g", &format!("{k}.txt"), a)]);
        swap(&mut h, q, w);
        assert_eq!(text(&h), b, "{q} replaced with {w}");
    }
}
/// Without regular expressions it is just text.
#[test]
fn a4_guard_plain() {
    let mut h = open(vec![file("a4p", "a.txt", r"a\r\nb;c")]);
    run(&mut h, Cmd::Replace);
    let s = &mut h.state_mut().search;
    (s.query.text, s.query.regex, s.replace) = (";".into(), false, r"\r\n".into());
    h.run_steps(3);
    click(&mut h, "Replace All");
    assert_eq!(text(&h), r"a\r\nb\r\nc");
}

// ------------------------------------------------------------------ 5: the place in a followed log

/// What a reader sees of a log further up, before and after `then`.
fn place_kept(folder: &str, end: &str, sjis: bool, then: impl Fn(&mut H, &Path)) {
    let first = if sjis { &b"\x82\xa0 \xff\xff\n"[..] } else { b"first\n" };
    let f = file(folder, "a.log", [first, "line\n".repeat(500).as_bytes(), end.as_bytes()].concat());
    let mut h = open(vec![f.clone()]);
    if sjis {
        h.state_mut().actions.push(Action::ReopenWithEncoding(encoding_rs::SHIFT_JIS));
        h.run_steps(2);
    }
    run(&mut h, Cmd::FollowEnd);
    assert!(h.state().doc().follow.is_some(), "test setup");
    h.state_mut().doc_mut().select(500, 504);
    h.run_steps(6);
    let see = |h: &H| (h.state().doc().anchor, h.state().doc().cursor, h.state().doc().scroll_line, h.state().doc().len_chars());
    let was = see(&h);
    assert!(was.2 < 200, "test setup: {was:?}");
    then(&mut h, &f);
    h.run_steps(6);
    assert_eq!(h.state().doc().path.as_ref(), Some(&f), "test setup: it was saved");
    assert_eq!(see(&h), was, "nothing was saved, but the reader is somewhere else in the log (selection, line at the top, length); left: now");
    assert!(h.state().doc().follow.is_some(), "not followed any more");
}
fn into_a_folder(h: &mut H, f: &Path) {
    let to = f.with_file_name("dir");
    std::fs::create_dir(&to).unwrap();
    save_as(h, &to);
}
#[test]
fn a5_a_copy_that_failed() {
    place_kept("a5", "", false, into_a_folder);
}
#[test]
fn a5_a_copy_that_failed_with_a_held_end() {
    place_kept("a5h", "10%\r", false, into_a_folder);
}
#[test]
fn a5_a_copy_called_off() {
    place_kept("a5u", "", true, |h, f| {
        save_as(h, &f.with_file_name("copy.log"));
        assert!(has(h, "Save as UTF-8"), "test setup: not asked, {:?}", said(h));
        click(h, "Cancel");
    });
}
/// At the end it stays at the end, and new lines come.
#[test]
fn a5_guard_at_the_end() {
    let f = file("a5g", "a.log", "line\n".repeat(500));
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::FollowEnd);
    h.run_steps(5);
    into_a_folder(&mut h, &f);
    add(&f, b"more\r\n10%\r");
    assert!(wait_s(&mut h, 10, |h| text(h).ends_with("more\n10%")), "{:?}", said(&h));
    h.run_steps(5);
    assert!(h.state().doc().cursor == h.state().doc().len_chars() && h.state().doc().scroll_line > 400);
    add(&f, b"\n20%\n");
    assert!(wait_s(&mut h, 10, |h| text(h).ends_with("line\nmore\n10%\n20%\n")), "{:?}", &text(&h)[2490..]);
}
/// Told by hand to follow, it goes to the end.
#[test]
fn a5_guard_follow_goes_to_the_end() {
    let mut h = open(vec![file("a5e", "a.log", "line\n".repeat(500))]);
    run(&mut h, Cmd::FollowEnd);
    h.run_steps(5);
    assert!(h.state().doc().cursor == 2500 && h.state().doc().scroll_line > 400);
}

// ------------------------------------------------------------------ 6: a log that has just been begun anew

/// Follows `start\n` and `more`, writes the log anew and saves a copy at once.
fn rotated(folder: &str, more: &[u8]) -> (String, String) {
    let f = file(folder, "a.log", "start\n");
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::FollowEnd);
    add(&f, more);
    assert!(wait_s(&mut h, 10, |h| text(h).contains("important")), "test setup");
    std::fs::write(&f, "new day\n").unwrap();
    let to = f.with_file_name("copy.txt");
    save_as(&mut h, &to);
    assert_eq!(h.state().doc().path.as_ref(), Some(&to), "test setup");
    (read(&to), text(&h))
}
#[test]
fn a6_a_line_that_is_not_over() {
    let (copy, shown) = rotated("a6", b"important\n10%\r");
    assert!(copy.contains("important") && shown.contains("important"), "“important” was shown when Save As was chosen; the copy is {copy}, the tab {shown:?}");
}
#[test]
fn a6_half_a_letter() {
    let (copy, _) = rotated("a6b", b"important \xc3");
    assert!(copy.contains("important"), "{copy}");
}
#[test]
fn a6_other_line_ends() {
    let (copy, _) = rotated("a6c", b"important\r\nx\r\n");
    assert!(copy.contains("important"), "{copy}");
}
#[test]
fn a6_guard_whole_lines() {
    assert_eq!(rotated("a6g", b"important\n"), ("start\\nimportant\\n".into(), "start\nimportant\n".into()));
}

// ------------------------------------------------------------------ 7: a copy of a read-only file

#[test]
fn a7_rules_for_the_copy() {
    let a = ruled("a7", "a.txt", "one  \ntwo", BOTH);
    mode(&a, 0o444);
    let mut h = open(vec![a.clone()]);
    let to = a.with_file_name("copy.txt");
    save_as(&mut h, &to);
    assert_eq!((read(&to), text(&h)), ("one\\ntwo\\n".into(), "one\ntwo\n".into()), "left: the copy and its tab; .editorconfig wants no spaces at the ends and a last line break");
}
#[test]
fn a7_guard_a_copy_that_failed() {
    let a = ruled("a7g", "a.txt", "one  \ntwo", BOTH);
    mode(&a, 0o444);
    let to = a.with_file_name("dir");
    std::fs::create_dir(&to).unwrap();
    let mut h = open(vec![a.clone()]);
    save_as(&mut h, &to);
    let d = h.state().doc();
    assert_eq!((text(&h).as_str(), d.read_only, d.is_dirty(), d.can_undo()), ("one  \ntwo", true, false, false));
    type_str(&mut h, "x");
    assert_eq!(text(&h), "one  \ntwo");
}

// ------------------------------------------------------------------ 8: the language after Save As

fn python(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "a.py", b"x = 'caf\xe9 tr\xe8s bien, d\xe9j\xe0 vu'\n");
    let mut h = open(vec![f.clone()]);
    assert_eq!(h.state().doc().hl.syntax.as_deref(), Some("Python"), "test setup");
    type_str(&mut h, "日本");
    (h, f)
}
#[test]
fn a8_language_of_the_new_name() {
    let (mut h, f) = python("a8");
    let to = f.with_file_name("odd.rs");
    save_as(&mut h, &to);
    click(&mut h, "Save as UTF-8");
    assert_eq!(h.state().doc().path.as_ref(), Some(&to), "test setup");
    h.run_steps(5);
    assert_eq!(h.state().doc().hl.syntax.as_deref(), Some("Rust"), "saved as odd.rs");
}
#[test]
fn a8_guard_chosen_by_hand() {
    let (mut h, f) = python("a8g");
    h.state_mut().actions.push(Action::SetLanguage(Some("JSON".into())));
    h.run_steps(2);
    save_as(&mut h, &f.with_file_name("odd.rs"));
    click(&mut h, "Save as UTF-8");
    assert_eq!(h.state().doc().hl.syntax.as_deref(), Some("JSON"));
}

// ------------------------------------------------------------------ 9: gb18030

const HAN: &str = "中文文本测试，这是一个简单的文件。\n";
fn gb(s: &str) -> Vec<u8> {
    encoding_rs::GB18030.encode(s).0.into_owned()
}
#[test]
fn a9_saved_as_it_was() {
    let f = file("a9", "a.txt", gb(&format!("{HAN}한\n")));
    let mut h = open(vec![f.clone()]);
    assert_eq!(text(&h), format!("{HAN}한\n"), "test setup");
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert!(std::fs::read(&f).unwrap() == gb(&format!("x{HAN}한\n")), "one x was typed; asked: {:?}", h.state().asks);
}
/// The letter comes from another program, while the file is open.
#[test]
fn a9_after_it_was_read_again() {
    let f = file("a9r", "a.txt", gb(HAN));
    let mut h = open(vec![f.clone()]);
    std::fs::write(&f, gb(&format!("{HAN}한\n"))).unwrap();
    assert!(wait_s(&mut h, 10, |h| text(h).contains('한')), "test setup: {:?}", text(&h));
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert!(std::fs::read(&f).unwrap() == gb(&format!("x{HAN}한\n")), "asked: {:?}", h.state().asks);
}
/// Other Chinese files stay GBK, and what does not fit is still asked about.
#[test]
fn a9_guard_gbk() {
    let f = file("a9g", "a.txt", gb(HAN));
    let mut h = open(vec![f.clone()]);
    assert_eq!(h.state().doc().encoding.name(), "GBK");
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert!(std::fs::read(&f).unwrap() == gb(&format!("x{HAN}")));
    type_str(&mut h, "한");
    press(&mut h, C, Key::S);
    assert!(has(&h, "Save as UTF-8"));
}

// ------------------------------------------------------------------ 10: a program waits and the window closes

/// `ls | shirusu --wait -`; exit code 0?
fn piped(h: &mut H) -> std::thread::JoinHandle<bool> {
    let p = dirs::runtime_dir().unwrap().join(format!("shirusu-piped-a{}", std::process::id()));
    std::fs::write(&p, "a\nb\n").unwrap();
    let sock = file("sockp", "x", "").with_file_name("s");
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let t = std::thread::spawn(move || matches!(cli::send(&sock, &[cli::Open { path: p, place: None, piped: true }], true), cli::Sent::Closed(true)));
    let r = cli::receive(l.accept().unwrap().0).unwrap();
    h.state_mut().take_request(r);
    h.run_steps(4);
    assert_eq!(text(h), "a\nb\n", "test setup");
    t
}
fn window_closed(mut h: H, t: std::thread::JoinHandle<bool>) -> bool {
    assert!(close_button(&mut h), "test setup: it stays open");
    assert!(!t.is_finished(), "test setup");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    t.join().unwrap()
}
#[test]
fn a10_piped_text_only_looked_at() {
    let mut h = open(vec![file("a10", "o.txt", "o")]);
    let t = piped(&mut h);
    assert!(window_closed(h, t), "`ls | shirusu --wait -`, looked at, window closed: the command fails (exit code 1)");
}
/// `shirusu --wait new.txt`: nothing typed, so nothing was not saved.
#[test]
fn a10_a_new_file_left_empty() {
    let mut h = open(vec![file("a10n", "o.txt", "o")]);
    let t = waits(&mut h, &isolated_env().join("a10n/new.txt"));
    assert!(window_closed(h, t), "nothing was typed, but the command fails (exit code 1)");
}
#[test]
fn a10_guard_edits_not_saved() {
    let f = file("a10g", "MSG", "old\n");
    let mut h = open(vec![file("a10g", "o.txt", "o")]);
    let t = waits(&mut h, &f);
    type_str(&mut h, "NEW ");
    assert!(!window_closed(h, t));
}
/// Piped text that got a file, and then changed again.
#[test]
fn a10_guard_piped_and_saved_once() {
    let mut h = open(vec![file("a10h", "o.txt", "o")]);
    let t = piped(&mut h);
    save_as(&mut h, &isolated_env().join("a10h/kept.txt"));
    type_str(&mut h, "NEW ");
    assert!(!window_closed(h, t));
}
/// A new file with text in it.
#[test]
fn a10_guard_new_file_with_text() {
    let mut h = open(vec![file("a10i", "o.txt", "o")]);
    let t = waits(&mut h, &isolated_env().join("a10i/new.txt"));
    type_str(&mut h, "text");
    assert!(!window_closed(h, t));
}

// ------------------------------------------------------------------ 11: unsaved text of another window

/// A second window ends with these texts unsaved. The first is still open.
fn second_window(folder: &str, texts: &[&str]) -> (H, PathBuf) {
    let first = open(vec![file(folder, "o.txt", "o")]);
    let mut two = open(vec![]);
    assert!(first.state().store.primary && !two.state().store.primary, "test setup");
    for t in texts {
        run(&mut two, Cmd::New);
        type_str(&mut two, t);
    }
    assert!(two.state_mut().save_session(), "test setup");
    drop(two);
    (first, state_dir().join("windows/1/backup"))
}
fn backup_of(dir: &Path, text: &str) -> PathBuf {
    let all = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path());
    all.into_iter().find(|p| std::fs::read_to_string(p).is_ok_and(|t| t == text)).expect("test setup: no backup")
}
#[test]
fn a11_it_is_said() {
    let (first, dir) = second_window("a11", &["precious"]);
    let b = backup_of(&dir, "precious");
    mode(&b, 0o000);
    let h = restarted(first);
    let (said, tabs) = (said(&h), tabs(&h));
    mode(&b, 0o600);
    assert!(h.state().store.primary, "test setup");
    assert!(said.contains("could not be read") || tabs.iter().any(|t| t.1 == "precious"), "text of a second window could not be read, and nothing says so: tabs {tabs:?}, message {said:?}");
}
/// It comes when it can be read; what was taken over is no reason for an alarm.
#[test]
fn a11_guard_later() {
    let (first, dir) = second_window("a11g", &["precious", "other"]);
    let b = backup_of(&dir, "precious");
    mode(&b, 0o000);
    let h = restarted(first);
    assert!(tabs(&h).iter().any(|t| t.1 == "other"), "test setup: {:?}", tabs(&h));
    mode(&b, 0o600);
    let h = restarted(h);
    let n = |s: &str| tabs(&h).iter().filter(|t| t.1 == s).count();
    assert_eq!((n("precious"), n("other"), said(&h)), (1, 1, String::new()), "{:?}", tabs(&h));
}

// ------------------------------------------------------------------ 12: a file that was away for a moment

/// Deleted, noticed, and written again.
fn away(h: &mut H, f: &Path, back: &str) {
    std::fs::remove_file(f).unwrap();
    assert!(wait_s(h, 10, |h| h.state().doc().disk_changed == Some(DiskChange::Deleted)), "test setup");
    std::fs::write(f, back).unwrap();
    assert!(wait_s(h, 10, |h| h.state().doc().disk_changed != Some(DiskChange::Deleted)), "test setup");
    h.run_steps(3);
}
const MIXED: &str = "a\r\nb\n";
#[test]
fn a12_the_same_again() {
    let f = file("a12", "a.txt", MIXED);
    let mut h = open(vec![f.clone()]);
    away(&mut h, &f, MIXED);
    let d = h.state().doc();
    assert!(!d.is_dirty() && d.disk_changed.is_none() && !sees(&h, "you have unsaved changes"), "nothing was typed, and the file holds the same bytes again: {:?}, unsaved {}", d.disk_changed, d.is_dirty());
}
#[test]
fn a12_guard_other_text() {
    for (k, back) in ["a\r\nc\n", "a\nc\n"].into_iter().enumerate() {
        let f = file("a12g", &format!("{k}.txt"), MIXED);
        let mut h = open(vec![f.clone()]);
        away(&mut h, &f, back);
        assert!(h.state().doc().is_dirty() && text(&h) == "a\nb\n" && sees(&h, "changed on disk"));
    }
}
#[test]
fn a12_guard_edits() {
    let f = file("a12h", "a.txt", MIXED);
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "X");
    away(&mut h, &f, MIXED);
    assert!(h.state().doc().is_dirty() && text(&h) == "Xa\nb\n");
}

// ------------------------------------------------------------------ ax: what was only read

/// New rules by “Replace in files” count for the open files, like saved ones.
#[test]
fn ax1_rules_replaced_in_files() {
    let a = ruled("ax1", "a.txt", "one  \n", TRIM);
    let mut h = open(vec![a.parent().unwrap().to_path_buf(), a.clone()]);
    replace_files(&mut h, "whitespace=true", false, "whitespace=false");
    assert!(read(&a.with_file_name(".editorconfig")).contains("whitespace=false"), "test setup");
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert_eq!(read(&a), "xone  \\n", "the rule was replaced by “false”, and saving still trims");
}
#[test]
fn ax1_rules_put_back() {
    let a = ruled("ax1u", "a.txt", "one  \n", "trim_trailing_whitespace=false\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf(), a.clone()]);
    replace_files(&mut h, "whitespace=false", false, "whitespace=true");
    // Another fix or none: from here on the tab knows the new rules.
    h.state_mut().docs.iter_mut().for_each(|d| d.styled = None);
    h.run_steps(2);
    click(&mut h, "Undo Replacing");
    assert!(wait_s(&mut h, 10, |h| note(h).ends_with("put back")), "test setup");
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert_eq!(read(&a), "xone  \\n", "the rules were put back to “false”, and saving still trims");
}
/// The window ends while the list of tabs cannot be written.
#[test]
fn ax2_ended_while_the_list_cannot_be_written() {
    let mut h = open(vec![]);
    run(&mut h, Cmd::New);
    type_str(&mut h, "one ");
    assert!(h.state_mut().save_session(), "test setup");
    mode(&state_dir(), 0o555);
    for t in ["two ", "three ", "four"] {
        type_str(&mut h, t);
        assert!(!h.state_mut().save_session(), "test setup: it was saved");
    }
    drop(h);
    mode(&state_dir(), 0o700);
    let t = tabs(&open(vec![]));
    assert!(t.iter().any(|t| t.1 == "one two three four"), "test setup: lost, {t:?}");
    assert!(!t.iter().any(|t| ["one two ", "one two three "].contains(&t.1.as_str())), "one tab was open; now also its older texts are: {t:?}");
}
#[test]
fn ax3_undo_after_a_rename() {
    let a = file("ax3", "a.txt", "red\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    replace_files(&mut h, "red", false, "blue");
    h.state_mut().folder_events(vec![tree::Event::Rename(a.clone())]);
    h.run_steps(3);
    press(&mut h, C, Key::A);
    type_str(&mut h, "b.txt");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    let b = a.with_file_name("b.txt");
    assert_eq!(read(&b), "blue\\n", "test setup");
    click(&mut h, "Undo Replacing");
    assert!(wait_s(&mut h, 10, |h| note(h).ends_with("put back")), "test setup");
    assert_eq!(read(&b), "red\\n", "replaced, renamed here, “Undo Replacing”: {:?}", note(&h));
}
/// What could not be put back can be tried again; what was changed since stays.
#[test]
fn ax_guard_undo_in_files() {
    let a = file("axg", "a.txt", "red\r\n");
    let b = file("axg", "b.txt", "red b\n");
    let c = file("axg", "c.txt", "red c\n");
    std::fs::hard_link(&a, a.with_file_name("z-same.txt")).unwrap();
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    replace_files(&mut h, "red", false, "blue");
    assert_eq!((read(&a), read(&b)), ("blue\\r\\n".into(), "blue b\\n".into()));
    // Opened since, and edited but not saved.
    comes_in(&mut h, &b);
    type_str(&mut h, "Y");
    mode(&a, 0o444);
    std::fs::write(&c, "mine now\n").unwrap();
    click(&mut h, "Undo Replacing");
    assert!(wait_s(&mut h, 10, |h| note(h).ends_with("put back")));
    assert_eq!((read(&a), read(&b), read(&c)), ("blue\\r\\n".into(), "red b\\n".into(), "mine now\\n".into()));
    assert!(wait_s(&mut h, 10, |h| h.state().doc().disk_changed == Some(DiskChange::Modified)) && tab(&h, "b.txt") == "Yblue b\n");
    mode(&a, 0o644);
    h.run_steps(3);
    click(&mut h, "Undo Replacing");
    assert!(wait_s(&mut h, 10, |_| read(&a) == "red\\r\\n"), "{}", read(&a));
}
/// Cancel, and closing once more: then it does close when all are done.
#[test]
fn ax_guard_cancel_then_close() {
    let dir = file("axc", "f0.txt", "needle\n").parent().unwrap().to_path_buf();
    for i in 0..1500 {
        std::fs::write(dir.join(format!("f{i}.txt")), "needle\n").unwrap();
    }
    let mut h = open(vec![dir.clone()]);
    panel(&mut h, "needle", false, "X");
    click(&mut h, "Replace All…");
    let n = h.query_all_by_label("Replace").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    n.expect("test setup").click();
    h.run_steps(2);
    assert!(!close_button(&mut h) && !close_button(&mut h), "test setup: it closed");
    h.run_steps(2);
    assert!(h.state().asks.contains(&Ask::CloseWork), "test setup: over too soon");
    press(&mut h, N, Key::Escape);
    assert!(h.state().asks.is_empty() && h.state().at_work(), "test setup: over too soon");
    assert!(!close_button(&mut h), "closed in the middle of the work");
    assert!(h.state().asks.is_empty() && said(&h).contains("as soon as"), "{:?}", said(&h));
    let t = Instant::now();
    let mut closes = false;
    while !closes && t.elapsed().as_secs() < 40 {
        std::thread::sleep(Duration::from_millis(3));
        h.run_steps(1);
        closes = did(&h, |c| matches!(c, egui::ViewportCommand::Close));
    }
    assert!(closes && !h.state().at_work());
    assert!((0..1500).all(|i| read(&dir.join(format!("f{i}.txt"))) == "X\\n"));
}
