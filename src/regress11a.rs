//! Proofs for round 11, letter a, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs. Run each in its own process: they share
//! one session folder per process.
use super::regress2::{C, H, N, S, file, open, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::Caret;
use egui_kittest::kittest::{NodeT, Queryable};
use std::io::Write;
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
fn wait(h: &mut H, done: impl Fn(&H) -> bool) -> bool {
    wait_s(h, 8, done)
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
fn mouse(h: &mut H, p: egui::Pos2, button: egui::PointerButton) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(p));
        h.event(egui::Event::PointerButton { pos: p, button, pressed, modifiers: N });
        h.run_steps(1);
    }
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
fn caught(f: impl FnOnce()) -> Result<(), String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|e| e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default())
}

/// The panel for searching in the folder, filled in.
fn fill(h: &mut H, q: &str, globs: &str) {
    if h.state().find_files.is_none() {
        press(h, C | S, Key::F);
    }
    h.state_mut().open_find_files(app_files::Where::Folder);
    let f = h.state_mut().find_files.as_mut().unwrap();
    (f.query.text, f.globs) = (q.into(), globs.into());
    h.run_steps(2);
}
fn search(h: &mut H, q: &str, globs: &str) {
    fill(h, q, globs);
    click(h, "Search");
    wait_s(h, 20, |h| h.state().find_files.as_ref().unwrap().done.is_some());
    h.run_steps(3);
}
/// The files on the list, by the names of its rows.
fn found(h: &H) -> Vec<String> {
    let mut v: Vec<String> = h.query_all_by_label_contains(" lines").filter_map(|n| n.accesskit_node().label()).filter_map(|l| Some(l.split_once(", ")?.0.to_string())).collect();
    v.sort();
    // Only rows on the screen have a name: nothing may be missing unnoticed.
    let all = h.state().find_files.as_ref().unwrap().found.len();
    if v.len() < all {
        v.push(format!("and {} further down", all - v.len()));
    }
    v
}
fn save_as(h: &mut H, p: &Path) {
    let id = h.state().doc().id;
    h.state_mut().dialog_tx.send(DialogResult::SaveAs { doc: id, path: Some(p.to_path_buf()), then_close: false }).unwrap();
    h.run_steps(4);
}
/// A file with an .editorconfig beside it.
fn ruled(folder: &str, name: &str, content: &str, rules: &str) -> PathBuf {
    let f = file(folder, name, content);
    std::fs::write(f.with_file_name(".editorconfig"), format!("root=true\n[*]\n{rules}")).unwrap();
    f
}
const TRIM: &str = "trim_trailing_whitespace=true\n";
const BOTH: &str = "trim_trailing_whitespace=true\ninsert_final_newline=true\n";

// ------------------------------------------------------------------ 1: closing the panel during a search

/// Opens a match while the search goes on and closes the panel.
fn closed_early(folder: &str, esc: bool) {
    // Some of them are read early, in whatever order that is.
    let dir = file(folder, "n0.txt", "needle one\n").parent().unwrap().to_path_buf();
    for i in 1..100 {
        std::fs::write(dir.join(format!("n{i}.txt")), "needle one\n").unwrap();
    }
    // Files with holes: long to read, nothing on the disk.
    for i in 0..1500 {
        std::fs::File::create(dir.join(format!("z{i}"))).unwrap().set_len(60 << 20).unwrap();
    }
    let mut h = open(vec![dir]);
    fill(&mut h, "needle", "");
    click(&mut h, "Search");
    assert!(wait_s(&mut h, 20, |h| has(h, "line 1: needle one")), "test setup: nothing found");
    let p = h.query_all_by_label("line 1: needle one").next().unwrap().rect().center();
    mouse(&mut h, p, egui::PointerButton::Primary);
    h.run_steps(1);
    assert!(h.state().doc().title().starts_with('n'), "test setup: the match was not opened");
    if esc {
        press(&mut h, C | S, Key::F);
    }
    assert!(h.state().find_files.as_ref().unwrap().done.is_none(), "test setup: the search was over too soon");
    if esc {
        press(&mut h, N, Key::Escape);
    } else {
        h.query_all_by_label("Close (Esc)").next().unwrap().click();
    }
    h.run_steps(3);
    assert!(h.state().find_files.is_none(), "test setup: the panel is still open");
    // The match is selected: do not type over it.
    press(&mut h, C, Key::End);
    type_str(&mut h, "typed ");
    let r = caught(|| {
        press(&mut h, C | S, Key::F);
        h.run_steps(3);
    });
    assert!(r.is_ok(), "Ctrl+Shift+F again: Shirusu crashed: {}", r.unwrap_err());
    assert!(h.state().find_files.is_some() && text(&h).contains("typed "));
    // And it works.
    search(&mut h, "needle", "*.txt");
    assert_eq!(h.state().find_files.as_ref().unwrap().found.len(), 100);
}
#[test]
fn a1_open_again_after_the_x() {
    closed_early("a1x", false);
}
#[test]
fn a1_open_again_after_escape() {
    closed_early("a1e", true);
}
/// A search that was over is still there, with the match opened last.
#[test]
fn a1_guard_a_finished_search_stays() {
    let a = file("a1g", "a.txt", "needle one\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    search(&mut h, "needle", "");
    let p = h.query_all_by_label("line 1: needle one").next().unwrap().rect().center();
    mouse(&mut h, p, egui::PointerButton::Primary);
    h.run_steps(2);
    h.query_all_by_label("Close (Esc)").next().unwrap().click();
    h.run_steps(3);
    assert!(h.state().find_files.is_none(), "test setup");
    press(&mut h, C | S, Key::F);
    h.run_steps(3);
    assert_eq!(found(&h), ["a.txt"]);
}

// ------------------------------------------------------------------ 2: the file filter and .gitignore

fn with_ignored(folder: &str) -> (H, PathBuf) {
    let a = file(folder, "app.js", "needle\n");
    let dir = a.parent().unwrap().to_path_buf();
    for d in [".git", "dist", "sub"] {
        std::fs::create_dir_all(dir.join(d)).unwrap();
    }
    std::fs::write(dir.join(".gitignore"), "*.min.js\nsecret.env\ndist/\n").unwrap();
    for f in ["app.min.js", "secret.env", "dist/x.js", "b.ts", "sub/c.js"] {
        std::fs::write(dir.join(f), "needle\n").unwrap();
    }
    (open(vec![dir.clone()]), dir)
}
#[test]
fn a2_a_filter_finds_nothing_that_is_left_out() {
    let (mut h, _) = with_ignored("a2");
    let mut wrong = Vec::new();
    for (g, want) in [("", &["app.js", "b.ts", "c.js"][..]), ("*.js", &["app.js", "c.js"]), ("*", &["app.js", "b.ts", "c.js"]), ("*.env", &[])] {
        search(&mut h, "needle", g);
        if found(&h) != want {
            wrong.push(format!("filter {g:?}: {:?} instead of {want:?}", found(&h)));
        }
    }
    assert!(wrong.is_empty(), "“Also search files that .gitignore leaves out” is off, but: {wrong:#?}");
}
#[test]
fn a2_replacing_with_a_filter_leaves_them_alone() {
    let (mut h, dir) = with_ignored("a2r");
    fill(&mut h, "needle", "*.js");
    h.state_mut().find_files.as_mut().unwrap().replacing = true;
    h.state_mut().find_files.as_mut().unwrap().with = "X".into();
    search(&mut h, "needle", "*.js");
    click(&mut h, "Replace All…");
    click(&mut h, "Replace");
    assert!(wait(&mut h, |h| h.state().find_files.as_ref().unwrap().note.as_deref().is_some_and(|n| n.ends_with(" replaced"))), "test setup: not replaced");
    assert_eq!(read(&dir.join("app.js")), "X\\n", "test setup");
    assert_eq!(read(&dir.join("app.min.js")), "needle\\n", "a file that .gitignore leaves out was changed");
}
/// What filters do otherwise.
#[test]
fn a2_guard_filters() {
    let (mut h, _) = with_ignored("a2g");
    for (g, want) in [("!*.ts", &["app.js", "c.js"][..]), ("sub/**", &["c.js"]), ("!sub", &["app.js", "b.ts"]), ("!sub/**", &["app.js", "b.ts"]), ("*.ts", &["b.ts"]), ("*.ts, sub/*.js", &["b.ts", "c.js"]), ("/*.ts", &["b.ts"])] {
        search(&mut h, "needle", g);
        assert_eq!(found(&h), want, "filter {g:?}");
    }
    // Wanted with the button.
    click(&mut h, "Also search files that .gitignore leaves out");
    for (g, want) in [("*.js", &["app.js", "app.min.js", "c.js", "x.js"][..]), ("*.env", &["secret.env"]), ("dist/**", &["x.js"])] {
        search(&mut h, "needle", g);
        assert_eq!(found(&h), want, "filter {g:?} with the button");
    }
}

// ------------------------------------------------------------------ 3: following a log in the wrong encoding

const LATIN: &[u8] = b"caf\xe9 cr\xe8me br\xfbl\xe9e, voil\xe0 le caf\xe9\nd\xe9j\xe0 vu, \xe0 bient\xf4t\n";

fn followed(folder: &str, start: &[u8], more: &[&[u8]]) -> (H, PathBuf) {
    let f = file(folder, "a.log", start);
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::FollowEnd);
    assert!(h.state().doc().follow.is_some(), "test setup: not followed");
    for m in more {
        std::fs::OpenOptions::new().append(true).open(&f).unwrap().write_all(m).unwrap();
        let q = f.clone();
        assert!(wait(&mut h, move |h| h.state().doc().disk_stamp == fileio::stamp(&q)), "test setup: the window did not notice the change");
        h.run_steps(2);
    }
    (h, f)
}
/// Text, encoding and what is saved after a letter at the start.
fn stopped(h: &mut H, f: &Path) -> (String, String, String) {
    if h.state().doc().follow.is_some() {
        run(h, Cmd::FollowEnd);
    }
    let (t, e) = (text(h), fileio::encoding_label(h.state().doc().encoding, h.state().doc().bom));
    press(h, C, Key::Home);
    type_str(h, "Z");
    press(h, C, Key::S);
    h.run_steps(3);
    (t, e, read(f))
}
/// After Stop it is what opening the same file shows, and is saved so.
fn like_opened(folder: &str, start: &[u8], more: &[&[u8]]) {
    let (mut h, f) = followed(folder, start, more);
    let was = stopped(&mut h, &f);
    let g = file(folder, "b.log", [start, &more.concat()].concat());
    let mut h = open(vec![g.clone()]);
    let want = stopped(&mut h, &g);
    assert_eq!(was, want, "left: followed, stopped, Z typed and saved; right: the same file opened normally");
}
#[test]
fn a3_old_letters_in_an_ascii_log() {
    like_opened("a3a", b"start of the log\n", &[LATIN]);
}
#[test]
fn a3_old_letters_in_an_empty_log() {
    like_opened("a3b", b"", &[LATIN]);
}
#[test]
fn a3_utf16_in_an_empty_log() {
    let w = fileio::encode("first line\nsecond line\n", encoding_rs::UTF_16LE, true, Eol::CrLf).unwrap();
    like_opened("a3c", b"", &[&w]);
}
#[test]
fn a3_a_mark_at_the_start_of_an_empty_log() {
    like_opened("a3d", b"", &[b"\xef\xbb\xbfone\n", b"two\n"]);
}
/// Not only after Stop.
#[test]
fn a3_right_while_it_is_followed() {
    let (h, _) = followed("a3e", b"start of the log\n", &[LATIN, b"d\xe9j\xe0\n"]);
    assert!(h.state().doc().follow.is_some(), "it is no longer followed");
    assert!(text(&h).ends_with("bientôt\ndéjà\n"), "shown while following: {:?}", text(&h));
}
/// A log that is UTF-8 stays so, whatever one broken byte would make of it.
#[test]
fn a3_guard_a_broken_byte_in_an_utf8_log() {
    let (h, _) = followed("a3f", "café crème\n".as_bytes(), &["déjà vu\n".as_bytes(), b"bad \xff byte\n", "voilà\n".as_bytes()]);
    let t = text(&h);
    assert!(t.starts_with("café crème\ndéjà vu\nbad ") && t.ends_with(" byte\nvoilà\n") && h.state().doc().follow.is_some(), "{t:?}");
}
#[test]
fn a3_guard_utf8_after_ascii() {
    like_opened("a3g", b"start\n", &["café\n".as_bytes(), b"plain\n", "日本\n".as_bytes()]);
}

// ------------------------------------------------------------------ 4: an empty line at the end

#[test]
fn a4_typed_enter_saved() {
    let f = ruled("a4", "typed.py", "", BOTH);
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "    x = 1");
    press(&mut h, N, Key::Enter);
    press(&mut h, C, Key::S);
    assert_eq!(read(&f), "    x = 1\\n", "one line and Enter were typed, and saving added an empty line");
}
fn saved_with(folder: &str, rules: &str, all: &[(&str, &str)]) {
    let mut wrong = Vec::new();
    for (i, (t, want)) in all.iter().enumerate() {
        let f = ruled(folder, &format!("{i}.txt"), t, rules);
        let mut h = open(vec![f.clone()]);
        type_str(&mut h, "Z");
        press(&mut h, C, Key::S);
        let now = std::fs::read_to_string(&f).unwrap();
        if now != format!("Z{want}") {
            wrong.push(format!("Z{t:?} was saved as {now:?}, not Z{want:?}"));
        }
        h.state_mut().close_now(0);
        h.run_steps(2);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}
#[test]
fn a4_last_line_of_spaces() {
    saved_with("a4b", BOTH, &[("a\n    ", "a\n"), ("a\n\t", "a\n"), ("a\n\n  ", "a\n\n")]);
}
#[test]
fn a4_guard_other_ends() {
    saved_with("a4g", BOTH, &[("a", "a\n"), ("a  ", "a\n"), ("a\n", "a\n"), ("a\n\n", "a\n\n"), ("a \nb \t", "a\nb\n")]);
    saved_with("a4h", "insert_final_newline=true\n", &[("a\n    ", "a\n    \n"), ("a", "a\n")]);
    saved_with("a4i", TRIM, &[("a\n    ", "a\n"), ("a  ", "a")]);
}

// ------------------------------------------------------------------ 5: two windows and lists in the settings

fn save_macro(h: &mut H, name: &str) {
    h.state_mut().last_macro = vec![Step::Text(name.into())];
    run(h, Cmd::SaveMacro);
    assert!(h.state().name_dialog.is_some(), "test setup");
    type_str(h, name);
    press(h, N, Key::Enter);
    h.run_steps(3);
    assert!(h.state().name_dialog.is_none(), "test setup: “{name}” was not taken");
}
fn stored(h: &H) -> Settings {
    serde_json::from_str(&std::fs::read_to_string(&h.state().settings_path).unwrap()).unwrap()
}
fn macros_in(s: &Settings) -> Vec<&str> {
    s.macros.iter().map(|m| m.name.as_str()).collect()
}
#[test]
fn a5_a_macro_in_each_window() {
    let f = file("a5", "a.txt", "x");
    let (mut one, mut two) = (open(vec![f.clone()]), open(vec![f]));
    save_macro(&mut one, "first");
    save_macro(&mut two, "second");
    let s = stored(&two);
    assert_eq!(macros_in(&s), ["first", "second"], "saved “first” in one window and “second” in the other, this is left");
}
#[test]
fn a5_a_trusted_folder_in_each_window() {
    let f = file("a5t", "a.txt", "x");
    let (mut one, mut two) = (open(vec![f.clone()]), open(vec![f]));
    for (h, d) in [(&mut one, "/one"), (&mut two, "/two")] {
        // As the answer to Ask::Trust does.
        h.state_mut().settings.trusted_folders.push(d.into());
        h.state_mut().save_settings();
    }
    assert_eq!(stored(&two).trusted_folders, [PathBuf::from("/one"), "/two".into()]);
}
/// Taking away in one window and adding in the other, both ways.
#[test]
fn a5_removed_in_one_added_in_the_other() {
    let f = file("a5r", "a.txt", "x");
    let mut h = open(vec![f.clone()]);
    save_macro(&mut h, "old");
    drop(h);
    let (mut one, mut two) = (open(vec![f.clone()]), open(vec![f]));
    one.state_mut().actions.push(Action::DropMacro(0));
    one.run_steps(3);
    assert!(stored(&one).macros.is_empty(), "test setup");
    save_macro(&mut two, "new");
    let s = stored(&two);
    assert_eq!(macros_in(&s), ["new"], "“old” was deleted in the other window");
}
#[test]
fn a5_guard_what_is_merged_already() {
    let f = file("a5g", "a.txt", "x");
    let mut h = open(vec![f.clone()]);
    save_macro(&mut h, "old");
    drop(h);
    let (mut one, mut two) = (open(vec![f.clone()]), open(vec![f]));
    one.state_mut().actions.push(Action::DropMacro(0));
    one.run_steps(3);
    two.state_mut().zoom(2.0);
    assert!(stored(&two).macros.is_empty(), "a deleted macro came back");
    // One name, two windows: one macro.
    save_macro(&mut one, "same");
    save_macro(&mut two, "same");
    let s = stored(&two);
    assert_eq!(macros_in(&s), ["same"]);
    // Command lines and keys stay whole.
    let with = |cmd: &[&str]| {
        let mut s = Settings::default();
        s.formatters.insert("Python".into(), cmd.iter().map(|c| c.to_string()).collect());
        s.shortcuts.insert("WordWrap".into(), cmd.iter().map(|c| c.to_string()).collect());
        s.to_json()
    };
    let (_, s) = state::merge_settings(&with(&["black", "-q", "-"]), &with(&["ruff", "format", "-"]), &with(&["black", "--fast", "-"])).unwrap();
    assert_eq!(s.formatters["Python"], ["ruff", "format", "-"]);
    assert_eq!(s.shortcuts["WordWrap"], ["ruff", "format", "-"]);
}

// ------------------------------------------------------------------ 6: the other side with a tab not read yet

#[test]
fn a6_a_tab_of_last_time_on_the_other_side() {
    let (a, b) = (file("a6", "a.txt", "alphaword\n"), file("a6", "b.txt", "bravoword\n"));
    let mut h = open(vec![a, b]);
    assert!(h.state_mut().save_session(), "test setup");
    drop(h);
    let mut h = open(vec![]);
    assert!(h.state().active == 1 && h.state().docs[0].pending_load, "test setup: a.txt was read already");
    let p = h.query_all_by_label_contains("a.txt").next().expect("test setup: no tab").rect().center();
    mouse(&mut h, p, egui::PointerButton::Secondary);
    h.run_steps(5);
    click(&mut h, "Show on Other Side");
    assert!(h.state().other.is_some(), "test setup: the window is not split");
    assert!(wait(&mut h, |h| sees(h, "bravoword")), "test setup: {:?}", painted(&h));
    let shown = wait_s(&mut h, 4, |h| sees(h, "alphaword"));
    assert!(shown, "a.txt holds “alphaword”, but its side is empty after 4 seconds, and nothing says that it was not read (“Reading”: {})", sees(&h, "Reading"));
    assert_eq!(h.state().docs[h.state().active].title(), "b.txt", "the side one is on changed");
}

// ------------------------------------------------------------------ 7: a changed .editorconfig

#[test]
fn a7_rules_saved_here_count_at_once() {
    let a = ruled("a7", "a.txt", "x", "indent_style=space\nindent_size=2\n");
    let ec = a.with_file_name(".editorconfig");
    let mut h = open(vec![a, ec.clone()]);
    run(&mut h, Cmd::SelectAll);
    type_str(&mut h, "root=true\n[*]\nindent_style=tab\n");
    press(&mut h, C, Key::S);
    assert!(read(&ec).contains("indent_style=tab"), "test setup: not saved");
    h.state_mut().active = 0;
    h.run_steps(3);
    press(&mut h, C, Key::Home);
    press(&mut h, N, Key::Tab);
    assert_eq!(text(&h), "\tx", "the saved rule says tabs");
}
/// Chosen by hand for this file: the rules do not change that.
#[test]
fn a7_guard_chosen_by_hand() {
    let a = ruled("a7g", "a.txt", "x", "indent_style=space\nindent_size=2\n");
    let ec = a.with_file_name(".editorconfig");
    let mut h = open(vec![a, ec]);
    h.state_mut().docs[0].own_style.spaces = Some(true);
    h.state_mut().docs[0].own_style.width = Some(3);
    run(&mut h, Cmd::SelectAll);
    type_str(&mut h, "root=true\n[*]\nindent_style=tab\n");
    press(&mut h, C, Key::S);
    h.state_mut().active = 0;
    h.run_steps(3);
    press(&mut h, C, Key::Home);
    press(&mut h, N, Key::Tab);
    assert_eq!(text(&h), "   x");
}

// ------------------------------------------------------------------ 8: Save As into another folder

#[test]
fn a8_into_a_project() {
    let from = ruled("a8o", "note.txt", "keep  \nend", "");
    let to = ruled("a8p", "x", "", BOTH).with_file_name("new.txt");
    let mut h = open(vec![from]);
    save_as(&mut h, &to);
    assert_eq!(read(&to), "keep\\nend\\n", "the rules of the folder it was saved to were not followed");
}
#[test]
fn a8_a_new_file_into_a_project() {
    let to = ruled("a8n", "x", "", BOTH).with_file_name("new.txt");
    let mut h = open(vec![]);
    run(&mut h, Cmd::New);
    type_str(&mut h, "keep  ");
    save_as(&mut h, &to);
    assert_eq!(read(&to), "keep\\n", "a new file, saved for the first time");
}
#[test]
fn a8_out_of_a_project() {
    let from = ruled("a8q", "in.txt", "x  \ny", BOTH);
    let to = ruled("a8r", "x", "", "").with_file_name("copy.txt");
    let mut h = open(vec![from]);
    save_as(&mut h, &to);
    assert_eq!(read(&to), "x  \\ny", "the new folder has no rule to trim");
}
/// After a Save As that did not work the rules of its folder count for nothing.
#[test]
fn a8_guard_not_saved() {
    let from = ruled("a8s", "in.txt", "x\ny", "");
    let to = ruled("a8t", "x", "", BOTH).with_file_name("copy.txt");
    std::fs::create_dir(&to).unwrap();
    let mut h = open(vec![from.clone()]);
    save_as(&mut h, &to);
    assert_eq!(h.state().doc().path.as_ref(), Some(&from), "test setup: it was saved");
    type_str(&mut h, "Z  ");
    press(&mut h, N, Key::Enter);
    press(&mut h, C, Key::S);
    assert!(read(&from).starts_with("Z  \\nx\\ny"), "{}", read(&from));
}

// ------------------------------------------------------------------ 9: several cursors and trimming

fn cursors(h: &mut H, at: &[usize]) {
    h.state_mut().doc_mut().set_carets(at.iter().map(|&p| Caret { anchor: p, cursor: p, goal: None }).collect(), 0);
    h.run_steps(1);
}
#[test]
fn a9_all_cursors_stay() {
    let a = ruled("a9", "a.txt", "one  \none\none\n", TRIM);
    let mut h = open(vec![a.clone()]);
    cursors(&mut h, &[0, 6, 10]);
    type_str(&mut h, "A");
    press(&mut h, C, Key::S);
    assert_eq!(read(&a), "Aone\\nAone\\nAone\\n", "test setup");
    type_str(&mut h, "B");
    assert_eq!(text(&h), "ABone\nABone\nABone\n", "three cursors: A typed, saved, B typed");
}
/// Also at the very end, where a line break is added.
#[test]
fn a9_cursors_at_ends_of_lines() {
    let a = ruled("a9b", "a.txt", "one  \ntwo\nend", BOTH);
    let mut h = open(vec![a.clone()]);
    cursors(&mut h, &[3, 9, 13]);
    type_str(&mut h, "A");
    press(&mut h, C, Key::S);
    assert_eq!(read(&a), "oneA\\ntwoA\\nendA\\n", "test setup");
    type_str(&mut h, "B");
    assert_eq!(text(&h), "oneAB\ntwoAB\nendAB\n", "three cursors: A typed, saved, B typed");
}
#[test]
fn a9_guard_one_cursor_and_undo() {
    let a = ruled("a9g", "a.txt", "one  \nend", BOTH);
    let mut h = open(vec![a.clone()]);
    press(&mut h, C, Key::End);
    type_str(&mut h, "A");
    press(&mut h, C, Key::S);
    type_str(&mut h, "B");
    assert_eq!(text(&h), "one\nendAB\n");
    run(&mut h, Cmd::Undo);
    run(&mut h, Cmd::Undo);
    assert_eq!(text(&h), "one  \nendA");
}

// ------------------------------------------------------------------ 10: a filter one cannot see

#[test]
fn a10_a_filter_in_a_narrow_window() {
    let a = file("a10", "a.txt", "needle\n");
    std::fs::write(a.with_file_name("b.rs"), "needle\n").unwrap();
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    search(&mut h, "needle", "*.rs");
    assert_eq!(found(&h), ["b.rs"], "test setup");
    h.set_size(vec2(600.0, 700.0));
    h.run_steps(5);
    click(&mut h, "Search");
    wait(&mut h, |h| h.state().find_files.as_ref().unwrap().done.is_some());
    h.run_steps(3);
    let seen = painted(&h).iter().any(|t| t.contains("*.rs") && !t.contains("!tests"));
    assert!(seen || found(&h) == ["a.txt", "b.rs"], "only {:?} is found, and nothing shows that there is a filter", found(&h));
}
#[test]
fn a10_ignored_files_in_a_narrow_window() {
    let a = file("a10b", "a.txt", "needle\n");
    std::fs::create_dir_all(a.with_file_name(".git")).unwrap();
    std::fs::write(a.with_file_name(".gitignore"), "secret.env\n").unwrap();
    std::fs::write(a.with_file_name("secret.env"), "needle\n").unwrap();
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    fill(&mut h, "needle", "");
    let all = "Also search files that .gitignore leaves out";
    click(&mut h, all);
    h.set_size(vec2(600.0, 700.0));
    h.run_steps(5);
    click(&mut h, "Search");
    wait(&mut h, |h| h.state().find_files.as_ref().unwrap().done.is_some());
    h.run_steps(3);
    assert!(has(&h, all) || !found(&h).contains(&"secret.env".to_string()), "{:?} are found, and the button that says why is not there", found(&h));
}

// ------------------------------------------------------------------ 11: two small ones

#[test]
fn a11_braces_in_a_filter() {
    let a = file("a11", "a.js", "needle\n");
    for n in ["b.ts", "c.md"] {
        std::fs::write(a.with_file_name(n), "needle\n").unwrap();
    }
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    search(&mut h, "needle", "*.{js,ts}");
    let error: Vec<_> = painted(&h).into_iter().filter(|t| t.contains("error")).collect();
    assert_eq!(found(&h), ["a.js", "b.ts"], "the panel says {error:?}");
    search(&mut h, "needle", "*.{js,ts}, *.md, !b*");
    assert_eq!(found(&h), ["a.js", "c.md"]);
}
#[test]
fn a11_guard_other_filters() {
    let a = file("a11g", "a.js", "needle\n");
    for n in ["b.ts", "c.md"] {
        std::fs::write(a.with_file_name(n), "needle\n").unwrap();
    }
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    for g in ["*.js,*.ts", "*.js ; *.ts,", "!*.md"] {
        search(&mut h, "needle", g);
        assert_eq!(found(&h), ["a.js", "b.ts"], "{g}");
    }
    // A mistake is said, not swallowed.
    search(&mut h, "needle", "*.{js,");
    assert!(found(&h).is_empty() && sees(&h, "error"), "{:?}", found(&h));
}
#[test]
fn a11_a_new_file_by_two_names() {
    let d = file("a11n", "x", "").parent().unwrap().to_path_buf();
    let h = open(vec![d.join("new.txt"), d.join("../a11n/new.txt")]);
    let tabs: Vec<_> = h.state().docs.iter().map(|d| d.path.clone().unwrap()).collect();
    assert_eq!(tabs.len(), 1, "one file, but these tabs: {tabs:?}");
}
#[test]
fn a11_guard_two_new_files() {
    let (a, b) = (file("a11h", "x", ""), file("a11i", "x", ""));
    let h = open(vec![a.with_file_name("new.txt"), b.with_file_name("new.txt")]);
    assert_eq!(h.state().docs.len(), 2);
}

// ------------------------------------------------------------------ 12: closing the window while replacing

const MANY: usize = 1000;

/// The window in a process of its own, which ends as the real one does. Not a
/// test by itself: does nothing without the folder.
#[test]
fn a12_child() {
    let Some(dir) = std::env::var_os("A12_DIR").map(PathBuf::from) else { return };
    let undo = std::env::var_os("A12_UNDO").is_some();
    let mut h = open(vec![dir]);
    fill(&mut h, "needle", "");
    h.state_mut().find_files.as_mut().unwrap().replacing = true;
    h.state_mut().find_files.as_mut().unwrap().with = "X".into();
    search(&mut h, "needle", "");
    click(&mut h, "Replace All…");
    let note = |h: &H| h.state().find_files.as_ref().or(h.state().find_kept.as_ref()).and_then(|f| f.note.clone()).unwrap_or_default();
    // One frame each from here on.
    let press_button = |h: &mut H, label: &str| {
        let n = h.query_all_by_label(label).max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
        n.unwrap_or_else(|| panic!("test setup: no “{label}”")).click();
        h.run_steps(2);
    };
    press_button(&mut h, "Replace");
    if undo {
        assert!(wait_s(&mut h, 30, |h| note(h).ends_with(" replaced")), "test setup: not replaced");
        h.run_steps(2);
        press_button(&mut h, "Undo Replacing");
    }
    println!("CHILD closes, the panel says {:?}", note(&h));
    // The button of the window; also again when the window itself asks for it.
    let t = Instant::now();
    let mut close = true;
    while t.elapsed().as_secs() < 30 {
        if close {
            h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
        }
        h.run_steps(1);
        h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.clear();
        let did = |f: fn(&egui::ViewportCommand) -> bool| h.output().viewport_output.values().any(|v| v.commands.iter().any(f));
        let (stays, again) = (did(|c| matches!(c, egui::ViewportCommand::CancelClose)), did(|c| matches!(c, egui::ViewportCommand::Close)));
        if close && !stays {
            eframe::App::on_exit(h.state_mut(), None);
            println!("CHILD closed after {:?}", t.elapsed());
            std::process::exit(0);
        }
        if !h.state().asks.is_empty() {
            println!("CHILD ASKED");
            std::process::exit(0);
        }
        close = again;
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("CHILD still open");
    std::process::exit(0);
}
fn closed_during(folder: &str, undo: bool) {
    let dir = file(folder, "f0.txt", "needle\n").parent().unwrap().to_path_buf();
    for i in 0..MANY {
        std::fs::write(dir.join(format!("f{i}.txt")), "needle\n").unwrap();
    }
    let mut c = std::process::Command::new(std::env::current_exe().unwrap());
    c.args(["--exact", "app::regress11a::a12_child", "--nocapture"]).env("A12_DIR", &dir);
    if undo {
        c.env("A12_UNDO", "1");
    }
    let out = c.output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    let said: Vec<&str> = said.lines().filter(|l| l.contains("CHILD")).collect();
    assert!(said.len() == 2, "test setup: {} {}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let new = (0..MANY).filter(|i| read(&dir.join(format!("f{i}.txt"))) == "X\\n").count();
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name()).filter(|n| n.to_string_lossy().ends_with(".tmp")).collect();
    println!("{said:?}: {new} of {MANY} are replaced, left over: {left:?}");
    assert!(said[1].contains("ASKED") || new == 0 || new == MANY, "the window was closed while {}: {new} of {MANY} files have the new text, the rest the old one, and nothing was said; {said:?}; left over: {left:?}", if undo { "putting back" } else { "replacing" });
}
#[test]
fn a12_closed_while_replacing() {
    closed_during("a12", false);
}
#[test]
fn a12_closed_while_putting_back() {
    closed_during("a12u", true);
}
