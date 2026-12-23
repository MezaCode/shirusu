//! Searching in files, opening by name, and the folder panel's new parts.
use super::regress2::{C, H, N, file, open, settle};
use super::ui_tests::{press, text, type_str};
use super::*;
use egui_kittest::kittest::{NodeT, Queryable};
use std::path::Path;

const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

fn project(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("feat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("src/deep/er")).unwrap();
    std::fs::create_dir_all(d.join("target/debug")).unwrap();
    std::fs::create_dir_all(d.join(".git")).unwrap();
    for (f, t) in [
        (".gitignore", "target/\n"),
        ("README.md", "# Project\n\nThe needle is here.\n"),
        ("src/main.rs", "fn main() {\n    let needle = 1;\n    println!(\"{needle} needle\");\n}\n"),
        ("src/deep/er/other.rs", "// nothing\n\n\tneedle();\n"),
        ("src/lib.rs", "pub fn lib() {}\n"),
        ("target/debug/out.rs", "needle\n"),
    ] {
        std::fs::write(d.join(f), t).unwrap();
    }
    std::fs::canonicalize(&d).unwrap()
}
pub(super) fn open60(files: Vec<PathBuf>) -> H {
    drop(open(vec![]));
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1100.0, 760.0)).with_step_dt(1.0 / 60.0).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    settle(&mut h, 200);
    h
}
pub(super) fn shot(h: &mut H, name: &str) {
    if let Some(d) = std::env::var_os("SHOTS") {
        h.render().unwrap().save(PathBuf::from(d).join(format!("{name}.png"))).unwrap();
    }
}
pub(super) fn until(h: &mut H, what: &str, f: impl Fn(&H) -> bool) {
    let t = Instant::now();
    while !f(h) {
        assert!(t.elapsed().as_secs() < 8, "never: {what}");
        settle(h, 20);
    }
}
pub(super) fn click(h: &mut H, name: &str) {
    h.get_all_by_role(egui::accesskit::Role::Button).find(|n| n.accesskit_node().label().is_some_and(|l| l.starts_with(name))).unwrap_or_else(|| panic!("no “{name}”")).click();
    h.run_steps(6);
}
pub(super) fn has(h: &H, name: &str) -> bool {
    h.query_all_by_label(name).next().is_some()
}
fn menu_of(h: &mut H, name: &str) {
    let p = h.query_all_by_label(name).find(|n| n.rect().left() < 200.0 && n.rect().top() > 60.0).unwrap_or_else(|| panic!("no row “{name}”")).rect().center();
    h.event(egui::Event::PointerMoved(p));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed, modifiers: N });
        h.run_steps(2);
    }
    h.run_steps(8);
}
fn active(h: &H) -> String {
    h.state().doc().path.as_ref().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).unwrap_or_default()
}

#[test]
fn search_in_files() {
    let d = project("find");
    let mut h = open60(vec![d.clone(), d.join("src/lib.rs")]);
    press(&mut h, CS, Key::F);
    type_str(&mut h, "needle");
    assert_eq!(text(&h), "pub fn lib() {}\n", "typed into the text");
    press(&mut h, N, Key::Enter);
    until(&mut h, "done", |h| h.state().find_files.as_ref().unwrap().done.is_some());
    h.run_steps(5);
    shot(&mut h, "find-files");
    let f = h.state().find_files.as_ref().unwrap();
    assert_eq!(f.found.iter().map(|x| x.hits.len()).collect::<Vec<_>>(), [1, 1, 2]);
    assert_eq!(f.done.unwrap().1, false);
    // To the line in a file that is not open yet.
    click(&mut h, "line 3: needle()");
    h.run_steps(5);
    assert_eq!((active(&h).as_str(), h.state().doc().selected_text().as_str()), ("other.rs", "needle"));
    // The keyboard is with the text, and the tab's text counts from now on.
    type_str(&mut h, "thread");
    assert_eq!(text(&h), "// nothing\n\n\tthread();\n");
    h.query_all_by_label("Search").last().unwrap().click(); // The first is the menu.
    h.run_steps(3);
    until(&mut h, "done", |h| h.state().find_files.as_ref().unwrap().done.is_some());
    assert_eq!(h.state().find_files.as_ref().unwrap().found.len(), 2);
    // Escape closes it from its field.
    press(&mut h, CS, Key::F);
    press(&mut h, N, Key::Escape);
    assert!(h.state().find_files.is_none());
    type_str(&mut h, "X");
    assert!(text(&h).contains("threadX"));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn list_matches_of_this_file() {
    let d = project("list");
    let mut h = open60(vec![d.join("src/main.rs")]);
    press(&mut h, C, Key::F);
    type_str(&mut h, "needle");
    click(&mut h, "List all matches");
    h.run_steps(5);
    shot(&mut h, "find-list");
    let f = h.state().find_files.as_ref().unwrap();
    assert_eq!((f.found.len(), f.found[0].hits.len()), (1, 2));
    click(&mut h, "line 3:");
    let d2 = h.state().doc();
    assert_eq!((d2.line_of(d2.cursor), d2.selected_text().as_str()), (2, "needle"));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn open_by_name() {
    let d = project("quick");
    let mut h = open60(vec![d.clone()]);
    press(&mut h, C, Key::P);
    until(&mut h, "listed", |h| !h.state().quick.as_ref().unwrap().waiting());
    type_str(&mut h, "othe");
    h.run_steps(3);
    shot(&mut h, "quick");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    assert_eq!(active(&h), "other.rs");
    // With a line. What is ignored is not offered.
    press(&mut h, C, Key::P);
    until(&mut h, "listed", |h| !h.state().quick.as_ref().unwrap().waiting());
    type_str(&mut h, "main:3:5");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    let doc = h.state().doc();
    assert_eq!((active(&h).as_str(), doc.line_of(doc.cursor), doc.cursor - doc.line_start(2)), ("main.rs", 2, 4));
    assert!(h.state_mut().quick.is_none());
    press(&mut h, C, Key::P);
    until(&mut h, "listed", |h| !h.state().quick.as_ref().unwrap().waiting());
    assert!(h.state_mut().quick.as_mut().unwrap().best("out.rs", None).is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn lines_after_a_name() {
    use super::app_files::with_line as w;
    assert_eq!(w("a.rs"), ("a.rs", None));
    assert_eq!(w("a.rs:"), ("a.rs", None));
    assert_eq!(w("a.rs:7"), ("a.rs", Some((7, None))));
    assert_eq!(w("a.rs:7:2"), ("a.rs", Some((7, Some(2)))));
    assert_eq!(w("a:b"), ("a:b", None));
}

#[test]
fn make_rename_and_trash() {
    let d = project("make");
    let mut h = open60(vec![d.clone(), d.join("src/main.rs")]);
    until(&mut h, "listed", |h| has(h, "lib.rs"));
    shot(&mut h, "folder");
    menu_of(&mut h, "lib.rs");
    shot(&mut h, "folder-menu");
    click(&mut h, "New File");
    type_str(&mut h, "main.rs");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    // Taken: said so, nothing replaced.
    assert!(h.state().name_dialog.as_ref().unwrap().error.as_ref().unwrap().contains("already exists"));
    shot(&mut h, "name");
    h.state_mut().name_dialog.as_mut().unwrap().text = "new.py".into();
    press(&mut h, N, Key::Enter);
    h.run_steps(5);
    assert!(h.state().name_dialog.is_none() && active(&h) == "new.py");
    type_str(&mut h, "print(1)");
    assert_eq!(text(&h), "print(1)");
    // Renaming an open file with changes: the tab goes along, the text stays.
    until(&mut h, "shown", |h| has(h, "new.py"));
    menu_of(&mut h, "new.py");
    click(&mut h, "Rename");
    type_str(&mut h, "now"); // The name is selected, its ending is not.
    press(&mut h, N, Key::Enter);
    h.run_steps(5);
    assert!(h.state().name_dialog.is_none(), "{:?}", h.state().name_dialog.as_ref().unwrap().error);
    assert!(d.join("src/now.py").exists() && !d.join("src/new.py").exists());
    assert_eq!((active(&h).as_str(), text(&h).as_str()), ("now.py", "print(1)"));
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert_eq!(std::fs::read_to_string(d.join("src/now.py")).unwrap(), "print(1)");
    // A folder with open files in it.
    menu_of(&mut h, "src");
    click(&mut h, "Rename");
    type_str(&mut h, "code");
    press(&mut h, N, Key::Enter);
    h.run_steps(5);
    assert!(d.join("code/main.rs").exists());
    assert!(h.state().docs.iter().all(|x| x.path.as_ref().is_none_or(|p| p.exists() && !p.starts_with(d.join("src")))));
    settle(&mut h, 1500);
    assert!(h.state().docs.iter().all(|x| x.disk_changed.is_none()));
    until(&mut h, "unfolded under its new name", |h| has(h, "now.py"));
    // Trash asks first.
    menu_of(&mut h, "README.md");
    click(&mut h, "Move to Trash");
    assert_eq!(h.state().asks.len(), 1);
    shot(&mut h, "trash");
    press(&mut h, N, Key::Escape);
    assert!(d.join("README.md").exists() && h.state().asks.is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn keys_and_what_is_unfolded() {
    let d = project("keys");
    let mut h = open60(vec![d.clone()]);
    until(&mut h, "listed", |h| has(h, "src"));
    assert!(!has(&h, "main.rs"));
    press(&mut h, CS, Key::B);
    let before = text(&h);
    press(&mut h, N, Key::ArrowDown);
    press(&mut h, N, Key::ArrowDown);
    // Folders first: src, target. Unfold src with the right arrow.
    press(&mut h, N, Key::ArrowUp);
    press(&mut h, N, Key::ArrowRight);
    until(&mut h, "unfolded", |h| has(h, "main.rs"));
    shot(&mut h, "folder-keys");
    for _ in 0..3 {
        press(&mut h, N, Key::ArrowDown);
    }
    press(&mut h, N, Key::Enter);
    h.run_steps(5);
    assert_eq!((active(&h).as_str(), before.as_str()), ("main.rs", ""));
    // Back with the text.
    type_str(&mut h, "Z");
    assert!(text(&h).starts_with("Zfn main"));
    press(&mut h, C, Key::Z);
    // Showing a file unfolds what it is in.
    h.state_mut().open_paths(vec![d.join("src/deep/er/other.rs")]);
    until(&mut h, "shown", |h| has(h, "other.rs") && h.query_all_by_label("other.rs").any(|n| n.rect().left() < 200.0 && n.rect().top() > 110.0));
    assert!(h.state_mut().save_session());
    drop(h);
    let mut h = open60(vec![]);
    until(&mut h, "unfolded again", |h| has(h, "main.rs") && has(h, "er"));
    // Ignored folders can be left out.
    assert!(has(&h, "target"));
    click(&mut h, "Hide ignored files");
    assert!(!has(&h, "target") && has(&h, "src") && h.state().settings.hide_ignored);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn trash_with_a_stand_in() {
    // A `gio` of our own: nothing goes to the real trash.
    use std::os::unix::fs::PermissionsExt;
    let d = project("trash");
    let bin = d.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("gio"), format!("#!/bin/sh\n[ \"$1 $2\" = 'trash --' ] || exit 1\n/bin/mv \"$3\" '{}'/\n", bin.display())).unwrap();
    std::fs::set_permissions(bin.join("gio"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut h = open60(vec![d.clone(), d.join("src/lib.rs"), d.join("src/main.rs"), d.join("README.md")]);
    h.state_mut().docs[1].transaction(|d| d.replace_range(0, 0, "changed "));
    // SAFETY: this test runs in a process of its own.
    unsafe { std::env::set_var("PATH", &bin) };
    let src: &Path = &d.join("src");
    h.state_mut().trash(src);
    h.run_steps(3);
    assert!(!src.exists() && bin.join("src/main.rs").exists());
    // The tab with unsaved text is still there, the other one is not.
    let names: Vec<_> = h.state().docs.iter().map(|x| x.title()).collect();
    assert_eq!(names, ["main.rs", "README.md"]);
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn feat_replace_in_files() {
    let a = file("frf", "a.txt", "red cat\nred dog\n");
    let b = file("frf", "b.txt", "a red one\r\n");
    let c = file("frf", "c.txt", "red\r\nred\n");
    let dir = a.parent().unwrap().to_path_buf();
    let mut h = open(vec![dir, a.clone()]);
    h.state_mut().open_find_files(app_files::Where::Folder);
    let find = |h: &mut H| {
        h.state_mut().find_files.as_mut().unwrap().query.text = "red".into();
        h.state_mut().start_search();
        let t = Instant::now();
        while h.state().find_files.as_ref().unwrap().done.is_none() {
            assert!(t.elapsed().as_secs() < 10);
            std::thread::sleep(Duration::from_millis(5));
            h.run_steps(1);
        }
    };
    find(&mut h);
    let f = h.state_mut().find_files.as_mut().unwrap();
    (f.replacing, f.with) = (true, "blue".into());
    h.run_steps(5);
    shot(&mut h, "replace-files");
    h.get_by_label("Replace All…").click();
    h.run_steps(5);
    shot(&mut h, "replace-ask");
    // Nothing happens before the answer.
    assert_eq!(std::fs::read(&b).unwrap(), b"a red one\r\n");
    let r = h.query_all_by_label("Replace").map(|n| n.rect()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap();
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(r.center()));
        h.event(egui::Event::PointerButton { pos: r.center(), button: egui::PointerButton::Primary, pressed, modifiers: N });
        h.run_steps(2);
    }
    let t = Instant::now();
    while h.state().find_files.as_ref().unwrap().undo.is_empty() {
        assert!(t.elapsed().as_secs() < 10);
        std::thread::sleep(Duration::from_millis(5));
        h.run_steps(1);
    }
    h.run_steps(5);
    shot(&mut h, "replace-done");
    // The open one in its tab, the others on disk, the odd one not at all.
    let i = h.state().docs.iter().position(|d| d.path.as_ref() == Some(&a)).unwrap();
    assert!(h.state().docs[i].rope == "blue cat\nblue dog\n" && h.state().docs[i].is_dirty());
    assert_eq!(std::fs::read(&a).unwrap(), b"red cat\nred dog\n");
    assert_eq!(std::fs::read(&b).unwrap(), b"a blue one\r\n");
    assert_eq!(std::fs::read(&c).unwrap(), b"red\r\nred\n");
    assert!(h.query_by_label("1 left alone").is_some() && h.query_by_label("3 replaced").is_some());
    h.get_by_label("Undo Replacing").click();
    let t = Instant::now();
    while std::fs::read(&b).unwrap() != b"a red one\r\n" && t.elapsed().as_secs() < 10 {
        std::thread::sleep(Duration::from_millis(5));
        h.run_steps(1);
    }
    h.run_steps(4);
    assert_eq!(std::fs::read(&b).unwrap(), b"a red one\r\n");
    assert!(h.state_mut().docs[i].undo());
    assert_eq!(h.state().docs[i].rope, "red cat\nred dog\n");
}
