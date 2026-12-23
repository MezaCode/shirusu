//! Proofs for round 12, letter a, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; ax are found while proving. Run each in
//! its own process: they share one session folder per process.
use super::regress2::{C, H, N, S, file, open, run, settle};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::Caret;
use egui_kittest::kittest::Queryable;
use std::io::Write;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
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

// ------------------------------------------------------------------ 1: after a failed Save As

fn no_entry(folder: &str) -> (PathBuf, PathBuf) {
    let d = file(folder, "x", "").parent().unwrap().to_path_buf();
    mode(&d, 0o555);
    (d.join("copy.txt"), d)
}
#[test]
fn a1_try_again_leaves_the_original_alone() {
    let a = file("a1", "a.txt", "original\n");
    let (to, dir) = no_entry("a1ro");
    let mut h = open(vec![a.clone()]);
    type_str(&mut h, "EDITED ");
    save_as(&mut h, &to);
    assert!(!to.exists() && read(&a) == "original\\n", "test setup");
    mode(&dir, 0o755);
    // Another fix may offer nothing.
    if has(&h, "Try again") {
        click(&mut h, "Try again");
    }
    assert_eq!(read(&a), "original\\n", "Save As to {} failed; “Try again” wrote over the original instead (copy: {}, message {:?})", to.display(), read(&to), said(&h));
}
#[test]
fn a1_no_changes_no_alarm() {
    let a = file("a1c", "a.txt", "original\n");
    let (to, dir) = no_entry("a1cro");
    let mut h = open(vec![a]);
    save_as(&mut h, &to);
    let wrong = sees(&h, "Your changes are not saved");
    mode(&dir, 0o755);
    assert!(!h.state().doc().is_dirty(), "test setup");
    assert!(!wrong, "nothing was changed in this file, but it says “Your changes are not saved”");
}
#[test]
fn a1_administrator_for_the_chosen_file() {
    let to = file("a1ad", "locked.txt", "theirs\n");
    mode(&to, 0o444);
    let mut h = open(vec![]);
    run(&mut h, Cmd::New);
    type_str(&mut h, "text");
    save_as(&mut h, &to);
    assert_eq!(read(&to), "theirs\\n", "test setup");
    if has(&h, "Save as administrator") {
        h.state_mut().toast = None;
        click(&mut h, "Save as administrator");
        // Only the question: “Continue” is never pressed here.
        let about = h.state().asks.iter().any(|a| matches!(a, Ask::Admin { real, .. } if *real == to));
        assert!(about || !said(&h).is_empty(), "“Save as administrator” is offered for {} and does nothing, without a word", to.display());
    }
}
/// It is still said that it failed.
#[test]
fn a1_guard_it_is_said() {
    let a = file("a1s", "a.txt", "original\n");
    let (to, dir) = no_entry("a1sro");
    let mut h = open(vec![a]);
    type_str(&mut h, "EDITED ");
    save_as(&mut h, &to);
    let ok = sees(&h, "ermission denied") && h.state().doc().is_dirty();
    mode(&dir, 0o755);
    assert!(ok, "{:?}", painted(&h));
}
/// Ctrl+S that fails, and tried again.
#[test]
fn a1_guard_plain_save() {
    let a = file("a1g", "a.txt", "original\n");
    let mut h = open(vec![a.clone()]);
    type_str(&mut h, "EDITED ");
    // Only the file: that is no change of its text.
    mode(&a, 0o444);
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert!(sees(&h, "Your changes are not saved") && has(&h, "Save as administrator"), "{:?}", painted(&h));
    mode(&a, 0o644);
    click(&mut h, "Try again");
    assert_eq!(read(&a), "EDITED original\\n");
    assert!(!h.state().doc().is_dirty() && !sees(&h, "Your changes are not saved"));
}

// ------------------------------------------------------------------ 2: cursors within trimmed space

#[test]
fn a2_cursors_in_trimmed_space() {
    let a = ruled("a2", "a.txt", "x    \ny\n", TRIM);
    let mut h = open(vec![a.clone()]);
    cursors(&mut h, &[(3, 3), (5, 5)]);
    press(&mut h, C, Key::S);
    assert_eq!(read(&a), "x\\ny\\n", "test setup");
    type_str(&mut h, "B");
    assert_eq!(text(&h), "xB\ny\n", "two cursors were in the space that saving took away; one B typed");
}
#[test]
fn a2_selections_in_trimmed_space() {
    let a = ruled("a2s", "a.txt", "x    \ny   \n", TRIM);
    let mut h = open(vec![a]);
    cursors(&mut h, &[(2, 3), (4, 5), (7, 8), (9, 10)]);
    press(&mut h, C, Key::S);
    type_str(&mut h, "B");
    assert_eq!(text(&h), "xB\nyB\n", "two selections in the trimmed space of each line; one B typed");
}
#[test]
fn a2_guard_apart_and_in_place() {
    let a = ruled("a2g", "a.txt", "abc  \nabc\n", TRIM);
    let mut h = open(vec![a]);
    // One backwards, and the main one is not the first.
    h.state_mut().doc_mut().set_carets(vec![Caret { anchor: 2, cursor: 0, goal: None }, Caret { anchor: 6, cursor: 8, goal: None }], 1);
    h.run_steps(2);
    press(&mut h, C, Key::S);
    h.run_steps(5);
    assert_eq!(places(&h), [(2, 0), (4, 6)]);
    assert_eq!((h.state().doc().anchor, h.state().doc().cursor), (4, 6), "another cursor is the main one");
}

// ------------------------------------------------------------------ 3: a Save As that does not happen

#[test]
fn a3_redo_after_a_failed_save_as() {
    let a = file("a3", "a.txt", "one  \ntwo\n");
    let to = ruled("a3to", "x", "", BOTH).with_file_name("dir");
    std::fs::create_dir(&to).unwrap();
    let mut h = open(vec![a]);
    type_str(&mut h, "NEW");
    run(&mut h, Cmd::Undo);
    assert!(h.state().doc().can_redo(), "test setup");
    save_as(&mut h, &to);
    assert_eq!(text(&h), "one  \ntwo\n", "test setup");
    run(&mut h, Cmd::Redo);
    assert_eq!(text(&h), "NEWone  \ntwo\n", "NEW was undone, a Save As failed, and now Redo does nothing");
}
#[test]
fn a3_cursors_after_a_failed_save_as() {
    let a = file("a3c", "a.txt", "one  \ntwo\n");
    let to = ruled("a3cto", "x", "", BOTH).with_file_name("dir");
    std::fs::create_dir(&to).unwrap();
    let mut h = open(vec![a]);
    cursors(&mut h, &[(0, 0), (6, 6)]);
    save_as(&mut h, &to);
    type_str(&mut h, "A");
    assert_eq!(text(&h), "Aone  \nAtwo\n", "two cursors, a Save As that failed, A typed");
}
/// The question about UTF-8, answered with Cancel.
#[test]
fn a3_redo_after_cancel() {
    let a = file("a3u", "a.txt", b"caf\xe9 cr\xe8me br\xfbl\xe9e, voil\xe0  \nd\xe9j\xe0 vu, \xe0 bient\xf4t\n");
    let to = ruled("a3uto", "x", "", BOTH).with_file_name("b.txt");
    let mut h = open(vec![a]);
    type_str(&mut h, "😀");
    press(&mut h, C, Key::End);
    type_str(&mut h, "Q");
    run(&mut h, Cmd::Undo);
    let was = text(&h);
    assert!(h.state().doc().can_redo() && was.contains('😀'), "test setup");
    save_as(&mut h, &to);
    assert!(has(&h, "Save as UTF-8"), "test setup: not asked");
    click(&mut h, "Cancel");
    assert_eq!(text(&h), was, "test setup");
    assert!(h.state().doc().can_redo(), "Save As was called off, and Redo is gone");
}
/// Text, history and marks are as before; and saving elsewhere still tidies.
#[test]
fn a3_guard_as_before() {
    let a = file("a3g", "a.txt", "one  \ntwo");
    let to = ruled("a3gto", "x", "", BOTH).with_file_name("dir");
    std::fs::create_dir(&to).unwrap();
    let mut h = open(vec![a.clone()]);
    save_as(&mut h, &to);
    assert!(!h.state().doc().is_dirty() && text(&h) == "one  \ntwo" && !h.state().doc().can_undo());
    type_str(&mut h, "Z");
    save_as(&mut h, &to);
    run(&mut h, Cmd::Undo);
    assert!(text(&h) == "one  \ntwo" && !h.state().doc().is_dirty(), "{:?}", text(&h));
    let good = to.with_file_name("good.txt");
    save_as(&mut h, &good);
    assert_eq!((read(&good), text(&h), read(&a)), ("one\\ntwo\\n".into(), "one\ntwo\n".into(), "one  \\ntwo".into()));
    assert!(!h.state().doc().is_dirty());
    run(&mut h, Cmd::Undo);
    assert_eq!(text(&h), "one  \ntwo", "what saving tidied can be undone");
}

// ------------------------------------------------------------------ 4: a copy of a followed log

/// The copy, and whether the tab says that line ends were mixed.
fn log_copy(folder: &str, more: &[u8], stop: bool) -> String {
    let f = file(folder, if stop { "stopped.log" } else { "followed.log" }, "start\n");
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::FollowEnd);
    assert!(h.state().doc().follow.is_some(), "test setup");
    std::fs::OpenOptions::new().append(true).open(&f).unwrap().write_all(more).unwrap();
    let q = f.clone();
    assert!(wait_s(&mut h, 10, move |h| h.state().doc().disk_stamp == fileio::stamp(&q)), "test setup: not noticed");
    h.run_steps(2);
    if stop {
        run(&mut h, Cmd::FollowEnd);
    }
    let to = f.with_file_name("copy.txt");
    save_as(&mut h, &to);
    assert_eq!(h.state().doc().path.as_ref(), Some(&to), "test setup: not saved");
    read(&to)
}
fn same_copy(folder: &str, more: &[u8]) {
    let (was, want) = (log_copy(folder, more, false), log_copy(folder, more, true));
    assert_eq!(was, want, "left: Save As while the log is followed; right: Stop, then Save As");
}
#[test]
fn a4_a_line_that_is_not_over() {
    same_copy("a4a", b"ten\n10%\r");
}
#[test]
fn a4_half_a_letter() {
    same_copy("a4b", b"ab \xc3");
}
#[test]
fn a4_other_line_ends() {
    same_copy("a4c", b"x\r\ny\r\nz\r\n");
}
#[test]
fn a4_guard_usual_logs() {
    same_copy("a4g", b"one\ntwo\n");
    same_copy("a4h", "é\n".as_bytes());
}
/// Saving elsewhere did not work: the log is still followed.
#[test]
fn a4_guard_failed_copy() {
    let f = file("a4f", "a.log", "start\n");
    let to = f.with_file_name("dir");
    std::fs::create_dir(&to).unwrap();
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::FollowEnd);
    save_as(&mut h, &to);
    std::fs::OpenOptions::new().append(true).open(&f).unwrap().write_all(b"more\n").unwrap();
    assert!(wait_s(&mut h, 10, |h| text(h) == "start\nmore\n"), "{:?}", text(&h));
    assert!(h.state().doc().follow.is_some());
}

// ------------------------------------------------------------------ 5: rules that change by other ways

fn tab_key(h: &mut H) -> String {
    press(h, C, Key::Home);
    press(h, N, Key::Tab);
    text(h)
}
#[test]
fn a5_opened_through_a_link() {
    let a = ruled("a5", "a.txt", "x", TWO);
    let dir = a.parent().unwrap().to_path_buf();
    let link = dir.with_file_name("a5link");
    std::os::unix::fs::symlink(&dir, &link).unwrap();
    let mut h = open(vec![link.join("a.txt"), dir.join(".editorconfig")]);
    run(&mut h, Cmd::SelectAll);
    type_str(&mut h, TABS);
    press(&mut h, C, Key::S);
    assert_eq!(std::fs::read_to_string(dir.join(".editorconfig")).unwrap(), TABS, "test setup");
    h.state_mut().active = 0;
    h.run_steps(3);
    assert_eq!(tab_key(&mut h), "\tx", "the saved rule says tabs");
}
/// In the folder panel: F2, the new name, Enter.
fn rename(h: &mut H, p: &Path, name: &str) {
    h.state_mut().folder_events(vec![tree::Event::Rename(p.to_path_buf())]);
    h.run_steps(4);
    assert!(h.state().name_dialog.is_some(), "test setup");
    press(h, C, Key::A);
    type_str(h, name);
    press(h, N, Key::Enter);
    h.run_steps(4);
    assert!(h.state().name_dialog.is_none() && p.with_file_name(name).exists(), "test setup: not renamed");
}
#[test]
fn a5_rules_get_their_name() {
    let a = file("a5n", "a.txt", "x");
    let (dir, rules) = (a.parent().unwrap().to_path_buf(), file("a5n", "rules", TABS));
    // Nothing from the folders above.
    std::fs::write(dir.with_file_name(".editorconfig"), "root=true\n[*]\nindent_style=space\nindent_size=2\n").unwrap();
    let mut h = open(vec![dir, a]);
    assert_eq!(tab_key(&mut h), "  x", "test setup");
    run(&mut h, Cmd::Undo);
    rename(&mut h, &rules, ".editorconfig");
    assert_eq!(tab_key(&mut h), "\tx", "there is an .editorconfig now that says tabs");
}
#[test]
fn a5_rules_lose_their_name() {
    let a = file("a5l", "a.txt", "x");
    let (dir, rules) = (a.parent().unwrap().to_path_buf(), file("a5l", ".editorconfig", TABS));
    std::fs::write(dir.with_file_name(".editorconfig"), "root=true\n[*]\nindent_style=space\nindent_size=2\n").unwrap();
    let mut h = open(vec![dir, a]);
    assert_eq!(tab_key(&mut h), "\tx", "test setup");
    run(&mut h, Cmd::Undo);
    rename(&mut h, &rules, "old");
    assert_eq!(tab_key(&mut h), "  x", "the .editorconfig that said tabs is gone");
}
/// Chosen by hand for this file: that stays.
#[test]
fn a5_guard_chosen_by_hand() {
    let a = file("a5g", "a.txt", "x");
    let (dir, rules) = (a.parent().unwrap().to_path_buf(), file("a5g", "rules", TABS));
    let mut h = open(vec![dir, a]);
    h.state_mut().actions.push(Action::SetSpaces(true));
    h.state_mut().actions.push(Action::SetTabWidth(3));
    h.run_steps(2);
    rename(&mut h, &rules, ".editorconfig");
    assert_eq!(tab_key(&mut h), "   x");
}

// ------------------------------------------------------------------ 6: a file that is gone on the other side

fn other_side(folder: &str, content: &str, gone: bool) -> H {
    let (a, b) = (file(folder, "a.txt", content), file(folder, "b.txt", "bravoword\n"));
    let mut h = open(vec![a.clone(), b]);
    assert!(h.state_mut().save_session(), "test setup");
    drop(h);
    if gone {
        std::fs::remove_file(&a).unwrap();
    }
    let mut h = open(vec![]);
    assert!(h.state().active == 1 && h.state().docs[0].pending_load, "test setup");
    h.state_mut().actions.push(Action::OtherSide(0));
    assert!(wait_s(&mut h, 5, |h| h.state().other.is_some() && !h.state().docs[0].pending_load), "test setup");
    h.run_steps(3);
    h
}
#[test]
fn a6_a_missing_file_on_the_other_side() {
    let mut h = other_side("a6", "alphaword\n", true);
    assert!(h.state().docs[0].load_error.is_some() && sees(&h, "bravoword"), "test setup");
    let shown = wait_s(&mut h, 2, |h| sees(h, "ould not") || sees(h, "o such file"));
    assert!(shown, "a.txt could not be read, but its side looks like an empty file: {:?}", painted(&h));
}
#[test]
fn a6_guard_an_empty_file() {
    let h = other_side("a6g", "", false);
    assert!(sees(&h, "bravoword") && !sees(&h, "ould not read") && !sees(&h, "o such file"));
}

// ------------------------------------------------------------------ 7: Cancel while files are replaced

#[test]
fn a7_cancel_keeps_the_window_open() {
    let dir = file("a7", "f0.txt", "needle\n").parent().unwrap().to_path_buf();
    for i in 0..1500 {
        std::fs::write(dir.join(format!("f{i}.txt")), "needle\n").unwrap();
    }
    let mut h = open(vec![dir]);
    press(&mut h, C | S, Key::F);
    h.state_mut().open_find_files(app_files::Where::Folder);
    let f = h.state_mut().find_files.as_mut().unwrap();
    (f.query.text, f.with, f.replacing) = ("needle".into(), "X".into(), true);
    h.run_steps(2);
    click(&mut h, "Search");
    assert!(wait_s(&mut h, 20, |h| h.state().find_files.as_ref().unwrap().done.is_some()), "test setup");
    h.run_steps(3);
    click(&mut h, "Replace All…");
    let n = h.query_all_by_label("Replace").max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    n.expect("test setup").click();
    h.run_steps(2);
    assert!(!close_button(&mut h) && !close_button(&mut h), "test setup: it closed");
    h.run_steps(2);
    assert!(h.state().at_work() && h.state().asks.contains(&Ask::CloseWork), "test setup: replacing was over too soon");
    click(&mut h, "Cancel");
    assert!(h.state().at_work(), "test setup: replacing was over too soon");
    let t = Instant::now();
    let mut closes = false;
    while h.state().at_work() && t.elapsed().as_secs() < 40 {
        std::thread::sleep(Duration::from_millis(3));
        h.run_steps(1);
        closes |= did(&h, |c| matches!(c, egui::ViewportCommand::Close));
    }
    assert!(!h.state().at_work(), "test setup: never done");
    assert!(!closes, "“Cancel” was chosen, and the window closes all the same when the files are done");
}

// ------------------------------------------------------------------ ax1: a backup that fails for a while

/// The program ends as usual and is started again.
fn restarted(mut h: H) -> H {
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    open(vec![])
}
fn tabs(h: &H) -> Vec<(String, String)> {
    h.state().docs.iter().map(|d| (d.title(), d.rope.to_string())).collect()
}
#[test]
fn ax1_old_text_comes_back_as_recovered() {
    let mut h = open(vec![]);
    run(&mut h, Cmd::New);
    type_str(&mut h, "one ");
    assert!(h.state_mut().save_session(), "test setup");
    let state = PathBuf::from(std::env::var_os("XDG_STATE_HOME").unwrap()).join("shirusu");
    assert!(state.join("session.json").exists(), "test setup");
    // As a disk that is full for a while: the backup is written, the list of tabs not.
    mode(&state, 0o555);
    for t in ["two ", "three "] {
        type_str(&mut h, t);
        assert!(!h.state_mut().save_session(), "test setup: it was saved");
    }
    mode(&state, 0o700);
    type_str(&mut h, "four");
    assert!(h.state_mut().save_session(), "test setup");
    let h = restarted(h);
    let t = tabs(&h);
    assert!(t.len() == 1 && t[0].1 == "one two three four", "one tab was open; after a restart there are {t:?}");
}
/// Ended while the list could not be written: the newest text is there.
#[test]
fn ax1_guard_nothing_is_lost() {
    let mut h = open(vec![]);
    run(&mut h, Cmd::New);
    type_str(&mut h, "one ");
    assert!(h.state_mut().save_session(), "test setup");
    let state = PathBuf::from(std::env::var_os("XDG_STATE_HOME").unwrap()).join("shirusu");
    mode(&state, 0o555);
    type_str(&mut h, "two");
    assert!(!h.state_mut().save_session(), "test setup");
    drop(h);
    mode(&state, 0o700);
    let h = open(vec![]);
    assert!(tabs(&h).iter().any(|t| t.1 == "one two"), "{:?}", tabs(&h));
}

// ------------------------------------------------------------------ ax2: folders that give rights to others

fn facl(args: &[&str], p: &Path) -> String {
    let o = std::process::Command::new(args[0]).args(&args[1..]).arg(p).output().unwrap();
    assert!(o.status.success(), "test setup: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}
#[test]
fn ax2_saving_gives_nobody_new_rights() {
    let a = file("ax2", "a.txt", "private\n");
    mode(&a, 0o640);
    // The folder is shared after the file was made.
    facl(&["setfacl", "-d", "-m", "u:65534:rwx"], a.parent().unwrap());
    let was = facl(&["getfacl", "-cnp"], &a);
    assert!(!was.contains("65534"), "test setup: {was}");
    let mut h = open(vec![a.clone()]);
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert_eq!(read(&a), "xprivate\\n", "test setup");
    assert_eq!(facl(&["getfacl", "-cnp"], &a), was, "left: the rights after Ctrl+S; right: before");
}
#[test]
fn ax2_a_new_file_in_a_shared_folder() {
    let d = file("ax2n", "x", "").parent().unwrap().to_path_buf();
    facl(&["setfacl", "-d", "-m", "u:65534:rwx"], &d);
    let mut h = open(vec![]);
    run(&mut h, Cmd::New);
    type_str(&mut h, "text");
    save_as(&mut h, &d.join("mine.txt"));
    std::fs::File::create(d.join("usual.txt")).unwrap();
    assert_eq!(facl(&["getfacl", "-cnp"], &d.join("mine.txt")), facl(&["getfacl", "-cnp"], &d.join("usual.txt")), "left: a new file saved by Shirusu; right: one made by any other program");
}
/// A file with rights of its own keeps them, and usual folders are as before.
#[test]
fn ax2_guard_own_rights() {
    let a = file("ax2g", "a.txt", "t\n");
    facl(&["setfacl", "-m", "u:65534:r"], &a);
    let was = facl(&["getfacl", "-cnp"], &a);
    let mut h = open(vec![a.clone()]);
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert_eq!((read(&a), facl(&["getfacl", "-cnp"], &a)), ("xt\\n".into(), was));
    let (n, u) = (a.with_file_name("n.txt"), a.with_file_name("u.txt"));
    save_as(&mut h, &n);
    std::fs::File::create(&u).unwrap();
    assert_eq!(std::fs::metadata(&n).unwrap().permissions(), std::fs::metadata(&u).unwrap().permissions());
}

// ------------------------------------------------------------------ ax3: names that are not UTF-8

#[test]
fn ax3_rename_and_enter() {
    let dir = file("ax3", "x", "").parent().unwrap().to_path_buf();
    let odd = dir.join(std::ffi::OsString::from_vec(b"caf\xe9.txt".to_vec()));
    std::fs::write(&odd, "old\n").unwrap();
    let mut h = open(vec![dir.clone()]);
    h.state_mut().folder_events(vec![tree::Event::Rename(odd.clone())]);
    h.run_steps(4);
    assert!(h.state().name_dialog.is_some(), "test setup");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    let names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().as_bytes().escape_ascii().to_string()).collect();
    assert!(odd.exists(), "Rename and Enter, nothing typed, and the file has another name: {names:?}");
}

// ------------------------------------------------------------------ ax4, ax5: a program that waits

/// `shirusu --wait FILE` in another terminal.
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
#[test]
fn ax4_a_new_file_by_another_name() {
    let f = file("ax4", "x", "").with_file_name("new.txt");
    std::fs::create_dir(f.with_file_name("sub")).unwrap();
    let mut h = open(vec![f.clone()]);
    assert_eq!(h.state().doc().path.as_ref(), Some(&f), "test setup");
    // As typed in the folder below: shirusu --wait ../new.txt
    let t = waits(&mut h, &f.with_file_name("sub").join("../new.txt"));
    assert_eq!(h.state().docs.len(), 1, "test setup");
    let early = wait_s(&mut h, 2, |_| t.is_finished());
    assert!(!early, "the tab is open, but `shirusu --wait ../new.txt` came back at once (as edited: {})", t.join().unwrap());
}
#[test]
fn ax4_guard_an_existing_file_by_another_name() {
    let f = file("ax4g", "a.txt", "x");
    std::fs::create_dir(f.with_file_name("sub")).unwrap();
    let mut h = open(vec![f.clone()]);
    let t = waits(&mut h, &f.with_file_name("sub").join("../a.txt"));
    settle(&mut h, 300);
    assert!(!t.is_finished() && h.state().waiting.len() == 1);
    h.state_mut().actions.push(Action::SaveClose);
    h.run_steps(4);
    assert!(t.join().unwrap());
}
/// git commit --amend: the message is changed, and the window closed.
#[test]
fn ax5_the_window_is_closed_with_an_unsaved_message() {
    let f = file("ax5", "COMMIT_EDITMSG", "old message\n");
    let mut h = open(vec![file("ax5", "other.txt", "o")]);
    let t = waits(&mut h, &f);
    type_str(&mut h, "NEW ");
    let closes = close_button(&mut h);
    h.run_steps(2);
    if !closes {
        // It asks, or waits: that is fine too.
        return;
    }
    assert!(!t.is_finished(), "test setup");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let edited = t.join().unwrap();
    assert!(!edited || read(&f).starts_with("NEW"), "NEW was typed and the window closed, without a question; `shirusu --wait` says it was edited (exit code 0), but the file holds {:?}", read(&f));
}
#[test]
fn ax5_guard_nothing_unsaved() {
    let f = file("ax5g", "COMMIT_EDITMSG", "old message\n");
    let mut h = open(vec![file("ax5g", "other.txt", "o")]);
    let t = waits(&mut h, &f);
    type_str(&mut h, "NEW ");
    press(&mut h, C, Key::S);
    assert!(close_button(&mut h), "nothing is unsaved, but the window does not close");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    assert!(t.join().unwrap() && read(&f) == "NEW old message\\n");
}
/// Unsaved text no program waits for is kept without a question.
#[test]
fn ax5_guard_no_question_otherwise() {
    let mut h = open(vec![file("ax5h", "a.txt", "o")]);
    type_str(&mut h, "NEW ");
    assert!(close_button(&mut h));
    let h = restarted(h);
    assert!(tabs(&h).iter().any(|t| t.1 == "NEW o"), "{:?}", tabs(&h));
}

// ------------------------------------------------------------------ ax6: a line for what is piped in

#[test]
fn ax6_a_line_in_piped_text() {
    let other = file("ax6", "b.txt", "1\n2\n3\n4\n");
    let mut a = cli::parse(["+3", "-", "b.txt"].iter().map(|s| s.into()), other.parent().unwrap()).unwrap();
    let p = dirs::runtime_dir().unwrap().join(format!("shirusu-piped-test{}", std::process::id()));
    std::fs::write(&p, "a\nb\nc\nd\n").unwrap();
    a.files.iter_mut().find(|f| f.piped).unwrap().path = p;
    let mut h = open(vec![]);
    h.state_mut().take_request(cli::Request { files: a.files, wait: None });
    h.run_steps(3);
    let at: Vec<_> = h.state().docs.iter().map(|d| (d.title(), d.line_of(d.cursor) + 1)).collect();
    let line = |piped: bool| at.iter().find(|t| (t.0 != "b.txt") == piped).unwrap().1;
    assert_eq!((line(true), line(false)), (3, 1), "`… | shirusu +3 - b.txt`: the line was asked for in the piped text: {at:?}");
}

// ------------------------------------------------------------------ ax7: saving while reading further down

/// The line at the top after the wheel went down and Ctrl+S.
fn top_after_saving(folder: &str, first: &str) -> (usize, usize) {
    let a = ruled(folder, "a.txt", format!("{first}\n{}", "line\n".repeat(400)), TRIM);
    let mut h = open(vec![a.clone()]);
    type_str(&mut h, "x");
    h.event(egui::Event::PointerMoved(egui::pos2(500.0, 400.0)));
    for _ in 0..20 {
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -5.0), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
        h.run_steps(2);
    }
    h.run_steps(60);
    let was = h.state().doc().scroll_line;
    assert!(was > 50, "test setup: {was}");
    press(&mut h, C, Key::S);
    h.run_steps(60);
    assert!(read(&a).starts_with("xabc\\nline"), "test setup: {}", &read(&a)[..20]);
    (was, h.state().doc().scroll_line)
}
#[test]
fn ax7_saving_keeps_the_place() {
    let (was, now) = top_after_saving("ax7", "abc  ");
    assert_eq!(was, now, "left: the line at the top before Ctrl+S; right: after it (spaces at the end of line 1 were trimmed)");
}
#[test]
fn ax7_guard_nothing_to_trim() {
    let (was, now) = top_after_saving("ax7g", "abc");
    assert_eq!(was, now);
}

// ------------------------------------------------------------------ guards for what was tried and is in order

/// Files, unsaved text and places come back; names that are odd too.
#[test]
fn ax_guard_session() {
    let a = file("axs", "a.txt", "1\r\n2\r\n3\r\n");
    let odd = a.with_file_name(std::ffi::OsString::from_vec(b"od\xe9 \n.txt".to_vec()));
    std::fs::write(&odd, "x\ny\n").unwrap();
    let l1 = a.with_file_name("latin.txt");
    std::fs::write(&l1, b"caf\xe9 cr\xe8me br\xfbl\xe9e, voil\xe0\n").unwrap();
    let mut h = open(vec![a.clone(), odd.clone(), l1.clone()]);
    type_str(&mut h, "Z");
    h.state_mut().active = 0;
    h.run_steps(2);
    press(&mut h, C, Key::End);
    type_str(&mut h, "end");
    let mut h = restarted(h);
    assert_eq!(tabs(&h).len(), 3);
    assert_eq!(h.state().docs[1].path.as_ref(), Some(&odd));
    assert_eq!((h.state().active, h.state().doc().cursor), (0, 9));
    for i in [0, 2] {
        h.state_mut().active = i;
        h.run_steps(2);
        press(&mut h, C, Key::S);
    }
    assert_eq!((read(&a), read(&l1)), ("1\\r\\n2\\r\\n3\\r\\nend".into(), "Zcaf\\xe9 cr\\xe8me br\\xfbl\\xe9e, voil\\xe0\\n".into()));
}
/// A folder is renamed: its tabs go with it, also those not read yet.
#[test]
fn ax_guard_rename_a_folder() {
    let a = file("axr/sub", "a.txt", "alpha\n");
    let b = file("axr/sub", "b.txt", "bravo\n");
    let dir = a.parent().unwrap().parent().unwrap().to_path_buf();
    let h = open(vec![dir.clone(), a, b]);
    let mut h = restarted(h);
    type_str(&mut h, "Z");
    rename(&mut h, &dir.join("sub"), "new");
    press(&mut h, C, Key::S);
    assert!(h.state().asks.is_empty(), "{:?}", h.state().asks);
    assert_eq!(read(&dir.join("new/b.txt")), "Zbravo\\n");
    h.state_mut().active = 0;
    h.run_steps(3);
    assert_eq!((text(&h), h.state().doc().path.clone()), ("alpha\n".into(), Some(dir.join("new/a.txt"))));
    assert!(!dir.join("sub").exists());
}
/// Never over another file, and nothing with a slash.
#[test]
fn ax_guard_names() {
    let a = file("axn", "a.txt", "alpha\n");
    let b = file("axn", "b.txt", "bravo\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf(), a.clone()]);
    for name in ["b.txt", "../c.txt", "", ".."] {
        h.state_mut().folder_events(vec![tree::Event::Rename(a.clone())]);
        h.run_steps(3);
        press(&mut h, C, Key::A);
        press(&mut h, N, Key::Delete);
        if !name.is_empty() {
            type_str(&mut h, name);
        }
        press(&mut h, N, Key::Enter);
        h.run_steps(3);
        assert!(h.state().name_dialog.as_ref().is_some_and(|n| n.error.is_some()), "{name:?} was taken");
        press(&mut h, N, Key::Escape);
        assert_eq!((read(&a), read(&b)), ("alpha\\n".into(), "bravo\\n".into()));
    }
}
