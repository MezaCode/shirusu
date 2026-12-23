//! Tabs, saving that does not work, indentation per file, closing brackets.
use super::feat_files::{click, has, open60, shot, until};
use super::regress2::{C, N, settle};
use super::ui_tests::{press, text, type_str};
use super::*;

fn dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("feat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::canonicalize(&d).unwrap()
}

#[test]
fn every_file_has_its_own_indentation() {
    let d = dir("indent");
    std::fs::write(d.join("Makefile"), "all:\n").unwrap();
    std::fs::write(d.join("two.js"), "a {\n  b {\n    c\n  }\n}\nd {\n  e\n}\n").unwrap();
    std::fs::write(d.join("plain.txt"), "").unwrap();
    let mut h = open60(vec![d.join("Makefile"), d.join("two.js"), d.join("plain.txt")]);
    h.run_steps(5);
    let mut tab = |i: usize| {
        h.state_mut().active = i;
        h.state_mut().doc_mut().set_cursor(0, false);
        h.run_steps(3);
        let e = h.state().editor.id();
        h.ctx.memory_mut(|m| m.request_focus(e));
        h.run_steps(3);
        press(&mut h, N, Key::Tab);
        text(&h).split(|c: char| c != ' ' && c != '\t').next().unwrap().to_string()
    };
    assert_eq!([tab(0), tab(1), tab(2)], ["\t", "  ", "    "]);
    // Chosen for one file only.
    h.state_mut().actions.push(Action::SetTabWidth(3));
    h.run_steps(3);
    assert!(has(&h, "Spaces: 3"));
    assert_eq!(h.state().settings.editor.tab_width, 4);
    h.state_mut().actions.push(Action::IndentForAll);
    h.run_steps(3);
    assert_eq!(h.state().settings.editor.tab_width, 3);
    h.state_mut().active = 1;
    h.run_steps(3);
    assert!(has(&h, "Spaces: 2"));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn editorconfig_when_saving() {
    let d = dir("ec");
    std::fs::write(d.join(".editorconfig"), "root=true\n[*]\ntrim_trailing_whitespace=true\ninsert_final_newline=true\n").unwrap();
    std::fs::write(d.join("a.txt"), "one  \ntwo\t\n\nthree").unwrap();
    let mut h = open60(vec![d.join("a.txt")]);
    h.state_mut().doc_mut().set_cursor(6, false);
    type_str(&mut h, "x ");
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "one\nx two\n\nthree\n");
    assert!(!h.state().doc().is_dirty());
    assert_eq!(h.state().doc().cursor, 6);
    press(&mut h, C, Key::Z);
    assert_eq!(text(&h), "one  \nx two\t\n\nthree");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn brackets_in_the_window() {
    let d = dir("pairs");
    std::fs::write(d.join("a.js"), "").unwrap();
    let mut h = open60(vec![d.join("a.js")]);
    for c in ["f", "(", "\"", "a", "\"", ")", " ", "{"] {
        type_str(&mut h, c);
    }
    press(&mut h, N, Key::Enter);
    type_str(&mut h, "b");
    assert_eq!(text(&h), "f(\"a\") {\n    b\n}");
    shot(&mut h, "pairs");
    h.state_mut().doc_mut().select(0, 0);
    h.state_mut().actions.push(Action::Cmd(Cmd::AutoClose));
    h.run_steps(3);
    type_str(&mut h, "(");
    assert_eq!(text(&h), "(f(\"a\") {\n    b\n}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn files_that_cannot_be_saved() {
    let mut h = open60(vec![PathBuf::from("/etc/hostname")]);
    h.run_steps(3);
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    assert!(h.state().doc().no_write);
    shot(&mut h, "no-write");
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert!(h.state().doc().save_error.is_some() && h.state().doc().is_dirty());
    assert!(has(&h, "Save as administrator"));
    shot(&mut h, "save-error");
    // The real file is named first; nothing happens without a yes.
    click(&mut h, "Save as administrator");
    assert!(matches!(h.state().asks.first(), Some(Ask::Admin { .. })));
    shot(&mut h, "admin");
    press(&mut h, N, Key::Escape);
    assert!(h.state().asks.is_empty() && h.state().admin_save.is_none());
    // No password is asked for here: the answer comes from the test.
    let (tx, rx) = mpsc::channel();
    let (id, rev) = (h.state().doc().id, h.state().doc().revision);
    h.state_mut().admin_save = Some(AdminSave { doc: id, path: PathBuf::from("/etc/hostname"), revision: rev, rx });
    tx.send(Err("no permission was given".into())).unwrap();
    h.run_steps(3);
    assert!(h.state().doc().is_dirty() && h.state().admin_save.is_none());
    let (tx, rx) = mpsc::channel();
    h.state_mut().admin_save = Some(AdminSave { doc: id, path: PathBuf::from("/etc/hostname"), revision: rev, rx });
    type_str(&mut h, "y"); // While the password is asked.
    tx.send(Ok(fileio::stamp(std::path::Path::new("/etc/hostname")))).unwrap();
    h.run_steps(3);
    assert!(h.state().doc().is_dirty() && h.state().doc().save_error.is_none());
    let (tx, rx) = mpsc::channel();
    let rev = h.state().doc().revision;
    h.state_mut().admin_save = Some(AdminSave { doc: id, path: PathBuf::from("/etc/hostname"), revision: rev, rx });
    tx.send(Ok(fileio::stamp(std::path::Path::new("/etc/hostname")))).unwrap();
    h.run_steps(3);
    assert!(!h.state().doc().is_dirty());
}

#[test]
fn text_the_encoding_cannot_store() {
    let d = dir("enc");
    std::fs::write(d.join("a.txt"), b"gr\xfcn und bl\xe4ulich, sch\xf6n\n").unwrap();
    let mut h = open60(vec![d.join("a.txt")]);
    type_str(&mut h, "→");
    press(&mut h, C, Key::S);
    h.run_steps(3);
    shot(&mut h, "utf8");
    assert!(std::fs::read(d.join("a.txt")).unwrap().starts_with(b"gr\xfc"));
    click(&mut h, "Save as UTF-8");
    h.run_steps(3);
    assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), "→grün und bläulich, schön\n");
    assert!(!h.state().doc().is_dirty() && h.state().asks.is_empty());
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn tabs_with_the_same_name() {
    let d = dir("tabs");
    let mut files = Vec::new();
    for f in ["one/mod.rs", "two/mod.rs", "x/deep/lib.rs", "y/deep/lib.rs", "other.rs"] {
        std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        std::fs::write(d.join(f), "x\n").unwrap();
        files.push(d.join(f));
    }
    for i in 0..15 {
        std::fs::write(d.join(format!("file number {i}.txt")), "").unwrap();
        files.push(d.join(format!("file number {i}.txt")));
    }
    let mut h = open60(files);
    assert_eq!(tab_hints(&h.state().docs)[..5], ["one", "two", "x/…", "y/…", ""]);
    h.state_mut().active = 0;
    h.run_steps(5);
    shot(&mut h, "tabs");
    click(&mut h, "List of open tabs");
    type_str(&mut h, "number 12");
    h.run_steps(2);
    shot(&mut h, "tab-list");
    press(&mut h, N, Key::Enter);
    h.run_steps(5);
    assert_eq!(h.state().doc().title(), "file number 12.txt");
    until(&mut h, "scrolled to", |h| h.query_all_by_label("file number 12.txt").next().is_none_or(|n| n.rect().right() < 1100.0));
    settle(&mut h, 50);
    shot(&mut h, "tabs-end");
    std::fs::remove_dir_all(&d).unwrap();
}
use egui_kittest::kittest::Queryable;
