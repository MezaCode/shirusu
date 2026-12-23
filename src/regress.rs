//! Proofs for round 1, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there.
//! Run each in its own process: they share one session folder per process.
use super::ui_tests::{isolated_env, press, text, type_str};
use super::*;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

const C: Modifiers = Modifiers::COMMAND;
const N: Modifiers = Modifiers::NONE;
type H = Harness<'static, App>;

/// Private folders, no desktop, and stand-ins for the programs that would open
/// windows (`zenity`, `xdg-open`).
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
            let log = dir.join("programs.log");
            std::fs::write(bin.join(n), format!("#!/bin/sh\necho \"start {n} $*\" >> '{0}'\nsleep 1.5\necho \"end {n}\" >> '{0}'\nexit 1\n", log.display())).unwrap();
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
fn open(files: Vec<PathBuf>) -> H {
    sized(files, 1000.0, 700.0)
}
fn dir(n: &str) -> PathBuf {
    let d = env().join(n);
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn settle(h: &mut H, ms: u64) {
    for _ in 0..(ms / 20).max(1) {
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
}
fn run(h: &mut H, c: Cmd) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, c);
    h.run_steps(2);
}
fn texts(h: &H) -> Vec<String> {
    h.state().docs.iter().map(|d| d.rope.to_string()).collect()
}
/// All text on the last frame: (text, position, size of its first section, visible).
fn painted(h: &H) -> Vec<(String, egui::Pos2, f32, bool)> {
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(String, egui::Pos2, f32, bool)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            egui::Shape::Text(t) => out.push((
                t.galley.text().to_string(),
                t.pos,
                t.galley.job.sections.first().map_or(0.0, |s| s.format.font_id.size),
                clip.contains_rect(egui::Rect::from_min_size(t.pos, t.galley.size()).shrink(1.0)),
            )),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for s in &h.output().shapes {
        walk(&s.shape, s.clip_rect, &mut out);
    }
    out
}
fn frame_time(h: &mut H, n: usize) -> Duration {
    (0..n)
        .map(|_| {
            let t = Instant::now();
            h.run_steps(1);
            t.elapsed()
        })
        .min()
        .unwrap()
}

// ------------------------------------------------------------------ S1

#[test]
fn s1_saved_text_is_not_undone_by_a_crash() {
    let f = dir("s1").join("a.txt");
    std::fs::write(&f, "one\n").unwrap();
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "OLD ");
    h.state_mut().save_session(); // what the 7 s timer does
    type_str(&mut h, "NEWER ");
    press(&mut h, C, Key::S);
    let saved = std::fs::read_to_string(&f).unwrap();
    assert_eq!(saved, "OLD NEWER one\n");
    // More than 7 s pass: nothing cleans up later either.
    h.state_mut().last_backup = Instant::now() - Duration::from_secs(60);
    h.run_steps(5);
    drop(h); // killed: on_exit does not run
    let h = open(vec![]);
    let d = h.state().docs.iter().find(|x| x.path.as_ref() == Some(&f)).expect("tab");
    println!("tab after the crash: {:?} dirty {} {:?}", d.rope.to_string(), d.is_dirty(), d.disk_changed);
    assert_eq!(d.rope.to_string(), saved);
    assert!(!d.is_dirty());
}

#[test]
fn s1_discarded_tab_stays_gone_after_a_crash() {
    let mut h = open(vec![]);
    type_str(&mut h, "secret note");
    h.state_mut().save_session();
    run(&mut h, Cmd::Close);
    h.get_by_label("Don't Save").click();
    h.run_steps(4);
    assert_eq!(texts(&h), [""]);
    h.state_mut().last_backup = Instant::now() - Duration::from_secs(60);
    h.run_steps(5);
    drop(h);
    let h = open(vec![]);
    assert!(!texts(&h).contains(&"secret note".to_string()), "{:?}", texts(&h));
}

// ------------------------------------------------------------------ S2

const WORDS: &str = "héllo wörld, some text\n";
fn utf16_file(n: &str) -> PathBuf {
    let f = dir(n).join("a.txt");
    std::fs::write(&f, fileio::encode(WORDS, encoding_rs::UTF_16LE, true, Eol::Lf).unwrap()).unwrap();
    f
}

#[test]
fn s2_automatic_reload_detects_the_encoding_again() {
    let f = utf16_file("s2a");
    let mut h = open(vec![f.clone()]);
    settle(&mut h, 1200);
    std::fs::write(&f, WORDS).unwrap();
    settle(&mut h, 2600);
    println!("{:?} dirty {}", text(&h), h.state().doc().is_dirty());
    assert_eq!(text(&h), WORDS);
}

#[test]
fn s2_manual_reload_detects_the_encoding_again() {
    let f = utf16_file("s2m");
    let mut h = open(vec![f.clone()]);
    std::fs::write(&f, WORDS).unwrap();
    run(&mut h, Cmd::Reload);
    h.run_steps(3);
    assert_eq!(text(&h), WORDS);
}

/// "Convert to UTF-16", then "Reload from Disk": the file never was UTF-16.
#[test]
fn s2_related_reload_after_an_unsaved_conversion() {
    let f = dir("s2c").join("a.txt");
    std::fs::write(&f, WORDS).unwrap();
    let mut h = open(vec![f]);
    h.state_mut().actions.push(Action::ConvertEncoding(encoding_rs::UTF_16LE, true));
    h.run_steps(2);
    run(&mut h, Cmd::Reload);
    h.run_steps(2);
    h.get_by_label("Reload").click();
    h.run_steps(3);
    assert_eq!(text(&h), WORDS);
}

/// An encoding picked by hand must still be kept over a reload.
#[test]
fn s2_guard_hand_picked_encoding_is_kept_on_reload() {
    let f = dir("s2g").join("a.txt");
    std::fs::write(&f, b"\xb1\xe6\xea ma \xbf\xf3\xb3w").unwrap();
    let mut h = open(vec![f]);
    h.state_mut().actions.push(Action::ReopenWithEncoding(encoding_rs::ISO_8859_2));
    h.run_steps(2);
    let want = text(&h);
    run(&mut h, Cmd::Reload);
    h.run_steps(3);
    assert_eq!((h.state().doc().encoding.name(), text(&h)), ("ISO-8859-2", want));
}

// ------------------------------------------------------------------ S3, M13

#[test]
fn s3_only_copy_is_not_replaced_by_a_new_empty_file() {
    let f = dir("s3").join("a.txt");
    std::fs::write(&f, "only copy\n").unwrap();
    let mut h = open(vec![f.clone()]);
    settle(&mut h, 1200);
    std::fs::remove_file(&f).unwrap();
    settle(&mut h, 2600);
    assert!(h.state().doc().disk_changed == Some(DiskChange::Deleted) && h.state().doc().is_dirty(), "test setup");
    std::fs::write(&f, "").unwrap();
    settle(&mut h, 2600);
    let d = h.state().doc();
    println!("text {:?}, can undo {}, dirty {}, {:?}", text(&h), d.can_undo(), d.is_dirty(), d.disk_changed);
    assert!(text(&h) == "only copy\n" || d.can_undo(), "the only copy of the text is gone");
}

#[test]
fn m13_file_moved_away_and_back_is_not_deleted() {
    let d = dir("m13");
    let f = d.join("a.txt");
    std::fs::write(&f, "text\n").unwrap();
    let mut h = open(vec![f.clone()]);
    settle(&mut h, 1200);
    std::fs::rename(&f, d.join("b")).unwrap();
    settle(&mut h, 2600);
    assert_eq!(h.state().doc().disk_changed, Some(DiskChange::Deleted), "test setup");
    std::fs::rename(d.join("b"), &f).unwrap();
    settle(&mut h, 3600);
    assert_eq!((h.state().doc().disk_changed, h.state().doc().is_dirty()), (None, false));
}

/// Same cause, with unsaved edits: another version comes and goes.
#[test]
fn m13_related_changed_and_changed_back() {
    let d = dir("m13b");
    let f = d.join("a.txt");
    std::fs::write(&f, "text\n").unwrap();
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "mine ");
    settle(&mut h, 1200);
    std::fs::rename(&f, d.join("keep")).unwrap();
    std::fs::write(&f, "other branch\n").unwrap();
    settle(&mut h, 2600);
    assert_eq!(h.state().doc().disk_changed, Some(DiskChange::Modified), "test setup");
    std::fs::rename(d.join("keep"), &f).unwrap();
    settle(&mut h, 3600);
    assert_eq!(h.state().doc().disk_changed, None);
}

// ------------------------------------------------------------------ S4

const FRAME: Duration = Duration::from_millis(50);

#[test]
fn s4_find_on_one_long_line_is_not_quadratic() {
    let mut t = Vec::new();
    for kb in [25usize, 100] {
        let f = dir("s4f").join(format!("{kb}.txt"));
        std::fs::write(&f, "var e=ab;".repeat(kb * 1024 / 9)).unwrap();
        let mut h = open(vec![f]);
        press(&mut h, C, Key::F);
        h.state_mut().search.query.text = "e".into();
        h.run_steps(1);
        t.push(frame_time(&mut h, 2));
        println!("{kb} KB, {} matches: {:?} per frame", h.state().search.matches.len(), t.last().unwrap());
    }
    println!("4x the text takes {:.1}x as long", t[1].as_secs_f64() / t[0].as_secs_f64());
    assert!(t[1] < FRAME);
}

#[test]
fn s4_selected_word_on_one_long_line_is_not_quadratic() {
    let mut t = Vec::new();
    for kb in [25usize, 100] {
        let f = dir("s4w").join(format!("{kb}.txt"));
        std::fs::write(&f, "var e=ab;".repeat(kb * 1024 / 9)).unwrap();
        let mut h = open(vec![f]);
        println!("{kb} KB, nothing selected: {:?}", frame_time(&mut h, 2));
        h.state_mut().doc_mut().select(4, 5);
        h.run_steps(1);
        t.push(frame_time(&mut h, 2));
        println!("{kb} KB, a word selected: {:?} per frame", t.last().unwrap());
    }
    println!("4x the text takes {:.1}x as long", t[1].as_secs_f64() / t[0].as_secs_f64());
    assert!(t[1] < FRAME);
}

fn five_mb(n: &str) -> H {
    let f = dir(n).join("a.json");
    std::fs::write(&f, "{\"a\":1},".repeat(5 << 17)).unwrap();
    let mut h = open(vec![f]);
    h.run_steps(5);
    h
}

#[test]
fn s4_cursor_at_the_end_of_a_5_mb_line() {
    let mut h = five_mb("s4e");
    println!("cursor at the start: {:?}", frame_time(&mut h, 3));
    press(&mut h, C, Key::End);
    let t = frame_time(&mut h, 3);
    println!("cursor at the end: {t:?}");
    assert!(t < FRAME);
}

#[test]
fn s4_page_up_in_a_wrapped_5_mb_line() {
    let mut h = five_mb("s4p");
    run(&mut h, Cmd::WordWrap);
    press(&mut h, C, Key::End);
    println!("idle frame, wrapped, at the end: {:?}", frame_time(&mut h, 3));
    h.key_press(Key::PageUp);
    let t = Instant::now();
    h.run_steps(1);
    let t = t.elapsed();
    println!("Page Up: {t:?}");
    assert!(t < Duration::from_millis(300));
}

// ------------------------------------------------------------------ S5, M14

#[test]
fn s5_every_spelling_of_a_local_file_link_is_checked() {
    let d = dir("s5");
    for f in ["x.html", "x.desktop"] {
        std::fs::write(d.join(f), "x").unwrap();
    }
    let from = d.join("n.md");
    let mut bad = Vec::new();
    for u in [
        format!("file://{}/x.html", d.display()),
        format!("file:{}/x.html", d.display()),
        format!("FILE:{}/x.desktop", d.display()),
        format!("FILE://{}/x.desktop", d.display()),
        format!("File://{}/x.desktop", d.display()),
        format!("file://localhost{}/x.desktop", d.display()),
        "file:x.desktop".to_string(),
    ] {
        let l = markdown::link_target(&u, Some(&from));
        println!("{u} -> {l:?}");
        // Refusing (Missing) is safe as well.
        if !matches!(l, markdown::Link::File { runnable: true, .. } | markdown::Link::Missing(_)) {
            bad.push(u);
        }
    }
    assert!(bad.is_empty(), "offered to open: {bad:#?}");
}

#[test]
fn s5_the_question_offers_no_open_button_for_a_runnable_file() {
    let d = dir("s5ui");
    std::fs::write(d.join("x.desktop"), "x").unwrap();
    let f = d.join("evil.md");
    std::fs::write(&f, format!("[click](file:{}/x.desktop)\n", d.display())).unwrap();
    let mut h = open(vec![f]);
    h.state_mut().doc_mut().md_reading = true;
    settle(&mut h, 200);
    h.get_by_role_and_label(egui::accesskit::Role::Link, "click").click();
    h.run_steps(4);
    println!("{:?}", h.state().asks);
    assert_eq!(h.state().asks.len(), 1, "test setup");
    assert_eq!(h.query_all_by_label("Open").count(), 1, "only the one in the toolbar");
}

#[test]
fn m14_wiki_links_with_a_dot_in_the_name() {
    let d = dir("m14");
    for f in ["Release 1.2.md", "Dr. Smith.md"] {
        std::fs::write(d.join(f), "x").unwrap();
    }
    for n in ["Release 1.2", "Dr. Smith", "Release 1.2#Part"] {
        let want = d.join(format!("{}.md", n.split('#').next().unwrap()));
        assert_eq!(markdown::resolve_note(n, Some(&d.join("n.md"))), Some(want), "[[{n}]]");
    }
}

// ------------------------------------------------------------------ M6, M7, M8

#[test]
fn m6_context_menu_keeps_its_file_when_the_list_changes() {
    let p = dir("m6").join("proj");
    std::fs::create_dir_all(&p).unwrap();
    for f in ["b.txt", "c.txt"] {
        std::fs::write(p.join(f), f).unwrap();
    }
    let mut h = open(vec![p.clone()]);
    settle(&mut h, 300);
    h.get_by_label("b.txt").click_secondary();
    settle(&mut h, 100);
    assert!(h.query_by_label("Copy Path").is_some(), "test setup: menu");
    std::fs::write(p.join("a.txt"), "a.txt").unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().tree.as_mut().unwrap().refresh(&ctx);
    settle(&mut h, 300);
    // Closing the menu would be fine too.
    if h.query_by_label("Copy Path").is_some() {
        h.query_all_by_label("Open").last().unwrap().click();
        settle(&mut h, 100);
        assert_eq!(h.state().doc().path, Some(p.join("b.txt")), "right-clicked b.txt");
    }
}

/// Same cause in the tab bar: ids follow the position of a tab.
#[test]
fn m6_related_tab_menu_keeps_its_tab() {
    let d = dir("m6t");
    let files: Vec<_> = ["one.txt", "two.txt", "three.txt"].iter().map(|n| d.join(n)).collect();
    files.iter().for_each(|f| std::fs::write(f, "x").unwrap());
    let mut h = open(files);
    h.state_mut().active = 0;
    h.run_steps(3);
    let at = painted(&h).into_iter().find(|t| t.0 == "two.txt" && t.1.y < 120.0).expect("tab").1 + vec2(4.0, 4.0);
    for pressed in [true, false] {
        h.event(egui::Event::PointerMoved(at));
        h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: N });
        h.run_steps(1);
    }
    h.run_steps(3);
    assert!(h.query_by_label("Close Others").is_some(), "test setup: menu");
    press(&mut h, C, Key::W); // closes one.txt, the active tab
    h.run_steps(3);
    if h.query_by_label("Close Others").is_some() {
        h.get_by_label("Close Others").click();
        h.run_steps(4);
        let left: Vec<_> = h.state().docs.iter().map(|d| d.title()).collect();
        assert_eq!(left, ["two.txt"], "the menu was opened on two.txt");
    }
}

#[test]
fn m7_recent_folder_that_is_gone_makes_no_new_file() {
    let p = dir("m7").join("proj");
    std::fs::create_dir(&p).unwrap();
    let mut h = open(vec![p.clone()]);
    settle(&mut h, 100);
    std::fs::remove_dir(&p).unwrap();
    let r = h.state().recent[0].clone();
    assert_eq!(r, p);
    h.state_mut().actions.push(Action::OpenAgain(r)); // File > Open Recent > proj
    h.run_steps(4);
    let d = h.state().doc();
    println!("tab {:?} dirty {} toast {:?}", d.path, d.is_dirty(), h.state().toast.as_ref().map(|t| &t.0));
    assert!(h.state().docs.iter().all(|d| d.path.as_ref() != Some(&p)));
}

/// Same path for a file: Open Recent and Reopen Closed Tab show an empty tab.
#[test]
fn m7_related_recent_file_that_is_gone() {
    let f = dir("m7f").join("gone.txt");
    std::fs::write(&f, "x").unwrap();
    let mut h = open(vec![f.clone()]);
    run(&mut h, Cmd::Close);
    std::fs::remove_file(&f).unwrap();
    run(&mut h, Cmd::ReopenClosed);
    h.run_steps(2);
    println!("toast {:?}", h.state().toast.as_ref().map(|t| &t.0));
    assert!(h.state().docs.iter().all(|d| d.path.as_ref() != Some(&f)), "an empty unsaved tab in its place, without a word");
}

#[test]
fn m8_settings_changed_elsewhere_are_not_overwritten() {
    let mut h = open(vec![]);
    let p = h.state().settings_path.clone();
    run(&mut h, Cmd::WordWrap);
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    v["formatters"] = serde_json::json!({"Python": ["black", "-q", "-"]});
    std::fs::write(&p, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    settle(&mut h, 2500);
    run(&mut h, Cmd::ZoomIn);
    assert!(std::fs::read_to_string(&p).unwrap().contains("black"));
}

// ------------------------------------------------------------------ M9

#[test]
fn m9_line_operations_keep_the_final_newline() {
    let mut bad = Vec::new();
    let mut h = open(vec![]);
    for all in [false, true] {
        for (c, from, want) in [
            (Cmd::SortAsc, "b\na\n", "a\nb\n"),
            (Cmd::SortDesc, "a\nb\n", "b\na\n"),
            (Cmd::SortNumeric, "2\n1\n", "1\n2\n"),
            (Cmd::Reverse, "b\na\n", "a\nb\n"),
            (Cmd::RemoveEmpty, "b\n\na\n", "b\na\n"),
            (Cmd::Dedup, "b\n\nb\na\n", "b\n\na\n"),
            (Cmd::Dedup, "b\nb\na\n", "b\na\n"),
        ] {
            let n = h.state().doc().len_chars();
            let d = h.state_mut().doc_mut();
            d.replace_range(0, n, from);
            if all {
                d.select(0, from.len());
            } else {
                d.set_cursor(0, false);
            }
            run(&mut h, c);
            if text(&h) != want {
                bad.push(format!("{} (select all: {all}): {from:?} -> {:?}, not {want:?}", c.label(), text(&h)));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ M10, M11

#[test]
fn m10_hand_picked_encoding_survives_a_restart() {
    let f = dir("m10").join("a.txt");
    std::fs::write(&f, b"caf\xe9 \xe8").unwrap();
    let mut h = open(vec![f]);
    let auto = h.state().doc().encoding.name();
    h.state_mut().actions.push(Action::ReopenWithEncoding(encoding_rs::ISO_8859_2));
    h.run_steps(2);
    let before = text(&h);
    h.state_mut().save_session();
    drop(h);
    let h = open(vec![]);
    println!("detected {auto}; before {before:?}, after {:?} {}", text(&h), h.state().doc().encoding.name());
    assert_eq!((h.state().doc().encoding.name(), text(&h)), ("ISO-8859-2", before));
}

// ------------------------------------------------------------------ M12

fn beautify(lang: &str, t: &str) -> String {
    format::run_builtin(format::builtin_for(Some(lang)), t, "    ").unwrap_or_else(|e| format!("refused: {e}"))
}

#[test]
fn m12_indentation_inside_block_comments_is_kept() {
    let src = "/*\n  Usage:\n      foo --bar\n          nested\n  +--+\n     |\n*/\nint main() {\n    return 0;\n}\n";
    for l in ["C", "JavaScript", "Rust", "Go", "CSS"] {
        let src = if l == "CSS" { src.split("int main").next().unwrap().to_string() + "a {\n    b: c;\n}\n" } else { src.into() };
        let out = beautify(l, &src);
        println!("--- {l}\n{out}");
    }
    let out = beautify("C", src);
    // The lines may move together, but not relative to each other.
    let ind = |t: &str, w: &str| t.lines().find(|l| l.contains(w)).map(|l| (l.len() - l.trim_start().len()) as i32).unwrap();
    for (a, b) in [("Usage", "foo"), ("foo", "nested"), ("+--+", "|")] {
        assert_eq!(ind(&out, b) - ind(&out, a), ind(src, b) - ind(src, a), "{a} / {b}");
    }
}

#[test]
fn m12_heredocs_are_left_alone() {
    let mut bad = Vec::new();
    for (l, s) in [
        ("Bourne Again Shell (bash)", "cat <<EOF\na\n\n\n\n\nb   \nEOF\n"),
        ("Dockerfile (with bash)", "RUN cat <<EOF > /x\na\n\n\n\n\nb   \nEOF\n"),
        ("Ruby", "x = <<~EOF\na\n\n\n\n\nb   \nEOF\n"),
        ("PHP", "<?php\n$x = <<<EOF\na\n\n\n\n\nb   \nEOF;\n"),
        // Not heredocs, but the same: text over several lines.
        ("Bourne Again Shell (bash)", "x='a   \n\n\n\n\nb'\n"),
        ("SQL", "insert into t values ('a   \n\n\n\n\nb');\n"),
    ] {
        let out = beautify(l, s);
        if out != s && !out.starts_with("refused") {
            bad.push(format!("{l}: {s:?} -> {out:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ M15, M16

fn peak_mb() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    s.lines().find_map(|l| l.strip_prefix("VmHWM:")).unwrap().trim().trim_end_matches(" kB").parse::<u64>().unwrap() / 1024
}

#[test]
fn m15_many_embeds_do_not_eat_the_memory() {
    let d = dir("m15");
    std::fs::write(d.join("big.md"), "- a *b* c\n".repeat(20_000)).unwrap();
    let f = d.join("n.md");
    std::fs::write(&f, "![[big]]\n\n".repeat(90)).unwrap();
    let mut h = open(vec![f]);
    let before = peak_mb();
    h.state_mut().doc_mut().md_reading = true;
    let t = Instant::now();
    h.run_steps(2);
    println!("a 1 KB note with 90 embeds of 200 KB: peak {before} MB -> {} MB, first frames {:?}", peak_mb(), t.elapsed());
    assert!(peak_mb() - before < 400);
}

#[test]
fn m15_a_long_list_scrolls_smoothly() {
    let d = dir("m15l");
    for (n, u) in [("paragraphs", "some words here *b*\n\n"), ("list", "- item *b* c\n")] {
        let f = d.join(format!("{n}.md"));
        std::fs::write(&f, u.repeat(300_000 / u.len())).unwrap();
        let mut h = open(vec![f]);
        h.state_mut().doc_mut().md_reading = true;
        settle(&mut h, 600);
        let t = frame_time(&mut h, 4);
        println!("300 KB of {n}: {t:?} per frame");
        if n == "list" {
            // It was 156 ms in an optimised build; this holds in a slow one too.
            assert!(t < Duration::from_millis(100));
        }
    }
}

fn busy_frames(h: &mut H) -> usize {
    (0..20)
        .filter(|_| {
            std::thread::sleep(Duration::from_millis(5));
            h.run_steps(1);
            h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay == Duration::ZERO
        })
        .count()
}

#[test]
fn m16_reading_view_is_idle_when_nothing_happens() {
    let f = dir("m16").join("a.md");
    std::fs::write(&f, "# Hi\n\ntext\n").unwrap();
    let mut h = open(vec![f]);
    settle(&mut h, 600);
    println!("plain text: {} of 20 idle frames ask for another at once", busy_frames(&mut h));
    press(&mut h, C, Key::E);
    assert!(h.state().reading());
    settle(&mut h, 600);
    let n = busy_frames(&mut h);
    println!("reading view: {n} of 20");
    assert_eq!(n, 0);
}

// ------------------------------------------------------------------ L18 - L20

#[test]
fn l18_double_click_on_a_folder_opens_it() {
    let p = dir("l18").join("proj");
    std::fs::create_dir_all(p.join("sub")).unwrap();
    std::fs::write(p.join("sub/in.txt"), "in").unwrap();
    let mut h = open(vec![p]);
    settle(&mut h, 300);
    h.get_by_label("sub").click();
    h.run_steps(1);
    h.get_by_label("sub").click();
    settle(&mut h, 200);
    assert!(h.query_by_label("in.txt").is_some(), "closed again");
}

/// Every shortcut with every set of modifiers.
#[test]
fn l19_shortcuts_need_exactly_their_modifiers() {
    let mut h = open(vec![]);
    let mods = |c: bool, s: bool, a: bool| Modifiers { ctrl: c, command: c, shift: s, alt: a, mac_cmd: false };
    let same = |a: Modifiers, b: Modifiers| (a.command, a.shift, a.alt) == (b.command, b.shift, b.alt);
    let all: Vec<_> = Cmd::ALL.iter().flat_map(|c| c.shortcuts().into_iter().map(move |s| (s, *c))).collect();
    for (i, (s, c)) in all.iter().enumerate() {
        for (s2, c2) in &all[..i] {
            assert!(s.logical_key != s2.logical_key || !same(s.modifiers, s2.modifiers), "{} and {} share a shortcut", c.label(), c2.label());
        }
    }
    let mut keys: Vec<Key> = Vec::new();
    all.iter().for_each(|(s, _)| if !keys.contains(&s.logical_key) { keys.push(s.logical_key) });
    let mut loose = Vec::new();
    for k in keys {
        for bits in 0..8 {
            let m = mods(bits & 1 != 0, bits & 2 != 0, bits & 4 != 0);
            let ctx = egui::Context::default();
            let ev = egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m };
            ctx.begin_pass(egui::RawInput { events: vec![ev], ..Default::default() });
            h.state_mut().actions.clear();
            h.state_mut().handle_shortcuts(&ctx);
            let got: Vec<Cmd> = h.state_mut().actions.drain(..).filter_map(|a| if let Action::Cmd(c) = a { Some(c) } else { None }).collect();
            ctx.end_pass().textures_delta.clear();
            let want: Vec<Cmd> = all.iter().filter(|(s, _)| s.logical_key == k && same(s.modifiers, m)).map(|(_, c)| *c).collect();
            // On many keyboards these need Shift to be typed at all.
            let symbol = matches!(k, Key::Plus | Key::Equals | Key::Minus | Key::Slash | Key::Num0);
            if got != want && !(symbol && m.shift && !m.alt && m.command) {
                let name = format!("{}{}{}{k:?}", if m.command { "Ctrl+" } else { "" }, if m.alt { "Alt+" } else { "" }, if m.shift { "Shift+" } else { "" });
                loose.push(format!("{name} runs {:?}", got.iter().map(|c| c.label()).collect::<Vec<_>>()));
            }
        }
    }
    assert!(loose.is_empty(), "{} loose combinations: {loose:#?}", loose.len());
}

/// winit sends the letter as text too when only Alt is held.
#[test]
fn x1_alt_shortcuts_do_not_type_their_letter() {
    let mut h = open(vec![]);
    type_str(&mut h, "text");
    for (m, k, t) in [(Modifiers::ALT, Key::Z, "z"), (Modifiers::ALT | Modifiers::SHIFT, Key::F, "F")] {
        h.event_modifiers(egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: m }, m);
        h.event_modifiers(egui::Event::Text(t.into()), m);
        h.run_steps(3);
    }
    assert!(h.state().settings.editor.word_wrap, "test setup: Alt+Z");
    assert_eq!(text(&h).trim(), "text");
}

#[test]
fn l20_a_dead_link_is_named_as_such() {
    let p = dir("l20").join("proj");
    std::fs::create_dir_all(&p).unwrap();
    std::os::unix::fs::symlink("/nonexistent", p.join("dead")).unwrap();
    let mut h = open(vec![p]);
    settle(&mut h, 300);
    h.get_by_label("dead").click();
    settle(&mut h, 200);
    let t = h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default();
    println!("{t:?}, still listed: {}", h.query_by_label("dead").is_some());
    assert!(!t.is_empty() && !t.contains("no longer there"));
}

// ------------------------------------------------------------------ L22, L23

#[test]
fn l22_iso_2022_jp_is_detected() {
    let (b, _, _) = encoding_rs::ISO_2022_JP.encode("こんにちは、世界。日本語のテキストです。\n");
    let l = fileio::decode(&b, None);
    println!("{} {:?}", l.encoding.name(), l.text);
    assert_eq!(l.encoding.name(), "ISO-2022-JP");
    // Escape codes of a terminal are not Japanese.
    assert_eq!(fileio::decode(b"\x1b[31mred\x1b[0m\n", None).encoding.name(), "UTF-8");
}

#[test]
fn l23_saving_keeps_extended_attributes() {
    let f = dir("l23").join("x");
    std::fs::write(&f, "a").unwrap();
    let p = std::ffi::CString::new(f.to_str().unwrap()).unwrap();
    // SAFETY: valid C strings and lengths.
    let set = unsafe { libc::setxattr(p.as_ptr(), c"user.tag".as_ptr(), c"red".as_ptr().cast(), 3, 0) };
    assert_eq!(set, 0, "test setup: this disk has no extended attributes");
    fileio::write_atomic(&f, b"b").unwrap();
    let mut b = [0u8; 16];
    let n = unsafe { libc::getxattr(p.as_ptr(), c"user.tag".as_ptr(), b.as_mut_ptr().cast(), 16) };
    assert_eq!(n, 3, "user.tag is gone");
}

/// The target of a link is deleted while the file is open; Save ("to recreate it").
#[test]
fn l23_saving_through_a_dangling_link_keeps_the_link() {
    let d = dir("l23s");
    std::fs::write(d.join("target"), "text").unwrap();
    std::os::unix::fs::symlink(d.join("target"), d.join("link")).unwrap();
    let mut h = open(vec![d.join("link")]);
    std::fs::remove_file(d.join("target")).unwrap();
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    println!("link is a link: {}, target exists: {}", d.join("link").is_symlink(), d.join("target").exists());
    assert!(d.join("link").is_symlink() && d.join("target").exists());
}

// ------------------------------------------------------------------ L25 - L29

fn find_bar_with_escape(click: &str) -> bool {
    let mut h = open(vec![]);
    type_str(&mut h, "some text");
    press(&mut h, C, Key::H);
    h.run_steps(3);
    match click {
        "replace" => h.query_all_by_role(egui::accesskit::Role::TextInput).last().unwrap().click(),
        "text" => {
            let ctx = h.ctx.clone();
            h.state().editor.focus(&ctx);
        }
        _ => {}
    }
    h.run_steps(3);
    if click == "replace" {
        type_str(&mut h, "R");
        assert_eq!(h.state().search.replace, "R", "test setup: focus");
    }
    press(&mut h, N, Key::Escape);
    h.run_steps(2);
    h.state().find_open
}
#[test]
fn l25_escape_in_the_find_field_closes_the_bar() {
    assert!(!find_bar_with_escape("find"));
}
#[test]
fn l25_escape_in_the_replace_field_closes_the_bar() {
    assert!(!find_bar_with_escape("replace"));
}
#[test]
fn l25_escape_in_the_text_closes_the_bar() {
    assert!(!find_bar_with_escape("text"));
}

#[test]
fn l26_the_active_tab_is_scrolled_into_view() {
    let mut h = open(vec![]);
    for i in 0..30 {
        h.state_mut().new_doc();
        h.state_mut().doc_mut().untitled_name = format!("tab number {i}");
    }
    settle(&mut h, 200);
    let seen = |h: &H, n: &str| painted(h).iter().any(|t| t.0 == n && t.1.y < 120.0 && t.3);
    assert!(!seen(&h, "tab number 0"), "test setup: too few tabs");
    assert!(seen(&h, "tab number 29"), "the active tab is outside the tab bar");
}

/// Two windows: the second is closed with unsaved text.
#[test]
fn l27_text_of_a_closed_second_window_is_not_lost_silently() {
    let mut a = open(vec![]);
    type_str(&mut a, "first");
    let mut b = open(vec![]);
    type_str(&mut b, "work in window two");
    assert!(a.state().store.primary && !b.state().store.primary);
    let ctx = b.ctx.clone();
    b.state_mut().close_window(&ctx);
    b.run_steps(2);
    let asked = b.state().confirm_close.is_some();
    drop(b); // the window closes
    settle(&mut a, 1500);
    let in_main = texts(&a).iter().any(|t| t.contains("window two"));
    let c = open(vec![]);
    let in_next = texts(&c).iter().any(|t| t.contains("window two"));
    drop(c);
    a.state_mut().save_session();
    drop(a);
    let later = texts(&open(vec![])).iter().any(|t| t.contains("window two"));
    println!("asked {asked}; in the main window {in_main}; in the next new window {in_next}; after everything was closed {later}");
    assert!(later, "really lost");
    assert!(asked || in_main || in_next, "it only comes back once the main window is restarted, and nobody says so");
}

#[test]
fn l28_ui_font_size_changes_the_interface() {
    let cfg = env().join("config/shirusu");
    std::fs::create_dir_all(&cfg).unwrap();
    std::fs::write(cfg.join("settings.json"), r#"{"ui_font_size": 26.0}"#).unwrap();
    let mut h = open(vec![]);
    settle(&mut h, 100);
    assert_eq!(h.state().settings.ui_font_size, 26.0);
    let size = painted(&h).into_iter().find(|t| t.0 == "File").expect("menu").2;
    let size = size * h.ctx.zoom_factor();
    println!("ui_font_size 26, the File menu is drawn at {size}");
    assert!(size > 20.0);
}

fn programs(h: &mut H, ms: u64) -> (usize, usize) {
    settle(h, ms);
    let l = std::fs::read_to_string(env().join("programs.log")).unwrap_or_default();
    (l.matches("start zenity").count(), l.matches("end zenity").count())
}

#[test]
fn l29_save_all_shows_one_dialog_at_a_time() {
    let mut h = open(vec![]);
    type_str(&mut h, "one");
    for t in ["two", "three"] {
        run(&mut h, Cmd::New);
        type_str(&mut h, t);
    }
    run(&mut h, Cmd::SaveAll);
    let (started, ended) = programs(&mut h, 900);
    println!("{started} dialogs started, {ended} closed");
    assert!(started > 0, "test setup: no dialog");
    assert!(started - ended <= 1, "{} dialogs at once", started - ended);
}

/// Close All with untitled tabs: Save, and the next question comes up behind the dialog.
#[test]
fn l29_related_close_all_waits_for_the_dialog() {
    let mut h = open(vec![]);
    type_str(&mut h, "one");
    run(&mut h, Cmd::New);
    type_str(&mut h, "two");
    run(&mut h, Cmd::CloseAll);
    h.run_steps(2);
    h.query_all_by_label("Save").last().unwrap().click(); // the first is in the toolbar
    let (started, ended) = programs(&mut h, 700);
    assert!(started == 1 && ended == 0, "test setup: {started} {ended}");
    assert!(h.state().confirm_close.is_none(), "asks about the next tab while the Save As dialog is open");
}

// ------------------------------------------------------------------ L24, L30

#[test]
fn l24_dump_comment_signs() {
    env();
    highlight::start_loading_blocking();
    for n in highlight::language_names() {
        let (a, b) = highlight::comment_tokens(Some(n));
        let s = highlight::syntax_by_name(n).unwrap();
        println!("LANG {n}\t{}\t{}\t{:?}", a.unwrap_or_default(), b.map(|b| format!("{} {}", b.0, b.1)).unwrap_or_default(), s.file_extensions.iter().take(9).collect::<Vec<_>>());
    }
    let s = highlight::get().unwrap();
    println!("CONF {:?}", s.set.syntaxes().iter().filter(|s| s.file_extensions.iter().any(|e| ["conf", "cfg", "config", "ssh_config", "sshd_config", "justfile", "jsonc", "json5"].contains(&e.as_str()))).map(|s| (&s.name, &s.file_extensions)).collect::<Vec<_>>());
}

#[test]
fn l30_file_names_get_the_right_language() {
    env();
    highlight::start_loading_blocking();
    let mut bad = Vec::new();
    for (f, first, want) in [
        ("tsconfig.jsonc", "{", "JSON"),
        ("a.json5", "{", "JSON"),
        ("justfile", "build:", "Makefile|Just"),
        ("/home/u/.ssh/config", "Host *", "SSH Config"),
        ("/home/u/.config/hypr/hyprland.conf", "monitor=,preferred,auto,1", "!nginx"),
        ("/home/u/.config/kitty/kitty.conf", "font_size 12", "!nginx"),
        ("/etc/pacman.conf", "[options]", "INI"),
        ("/etc/dnf/dnf.conf", "[main]", "INI"),
        ("/etc/nginx/nginx.conf", "user nginx;", "nginx"),
        ("/etc/nginx/conf.d/site.conf", "server {", "nginx"),
    ] {
        let got = highlight::detect(Some(std::path::Path::new(f)), first);
        println!("{f} -> {got:?}");
        let ok = match want.strip_prefix('!') {
            Some(w) => got.as_deref() != Some(w),
            None => want.split('|').any(|w| got.as_deref() == Some(w)),
        };
        if !ok {
            bad.push(format!("{f}: {got:?}, not {want}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ L31, L32

#[test]
fn l31_enter_saves_in_the_close_question() {
    let f = dir("l31").join("a.txt");
    std::fs::write(&f, "x").unwrap();
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "new ");
    press(&mut h, C, Key::W);
    h.run_steps(2);
    assert!(h.state().confirm_close.is_some(), "test setup");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    assert!(h.state().confirm_close.is_none(), "Enter does nothing");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "new x");
}

#[test]
fn l31_keys_scroll_the_reading_view() {
    let f = dir("l31r").join("a.md");
    std::fs::write(&f, (0..300).map(|i| format!("para {i}\n\n")).collect::<String>()).unwrap();
    let mut h = open(vec![f]);
    press(&mut h, C, Key::E);
    settle(&mut h, 600);
    let top = |h: &H| painted(h).into_iter().filter(|t| t.0.starts_with("para ")).map(|t| (t.0, t.1.y as i32)).next();
    let mut dead = Vec::new();
    for k in [Key::ArrowDown, Key::PageDown, Key::Space, Key::End, Key::ArrowUp, Key::PageUp, Key::Home] {
        let before = top(&h);
        assert!(before.is_some(), "test setup");
        press(&mut h, N, k);
        settle(&mut h, 200);
        if top(&h) == before {
            dead.push(k);
        }
    }
    assert!(dead.is_empty(), "no effect: {dead:?}");
}

#[test]
fn l31_find_in_the_reading_view_stays_there() {
    let f = dir("l31f").join("a.md");
    std::fs::write(&f, "# Hi\n\ntext\n").unwrap();
    let mut h = open(vec![f]);
    press(&mut h, C, Key::E);
    press(&mut h, C, Key::F);
    assert!(h.state().find_open);
    assert!(h.state().doc().md_reading, "switched to plain text");
}

#[test]
fn l32_the_markdown_switch_fits_the_toolbar() {
    let f = dir("l32").join("a.md");
    std::fs::write(&f, "# Hi\n").unwrap();
    let mut bad = Vec::new();
    for w in [1120.0f32, 900.0, 800.0, 640.0, 420.0] {
        let h = sized(vec![f.clone()], w, 600.0);
        // Icons that do not fit are left out: the last one shown counts.
        let shown = ["Beautify / Format", "Indent Guides", "Find", "Undo", "Cut", "Close All Tabs"];
        let icon = shown.iter().find_map(|l| h.query_by_role_and_label(egui::accesskit::Role::Button, l)).expect("no icons").rect();
        assert!(w < 960.0 || h.query_by_role_and_label(egui::accesskit::Role::Button, "Beautify / Format").is_some(), "{w}: icons missing");
        // The menu entry is only there while the menu is open.
        for l in ["Plain text", "Reading view"] {
            match h.query_by_role_and_label(egui::accesskit::Role::Button, l).map(|n| n.rect()) {
                Some(r) => {
                    println!("{w}: icons end at {:.0}, {l} {:.0}..{:.0}", icon.right(), r.left(), r.right());
                    if r.left() < icon.right() {
                        bad.push(format!("{w}: {l} covers icons"));
                    }
                    if r.right() > w || r.left() < 0.0 {
                        bad.push(format!("{w}: {l} is cut off"));
                    }
                }
                None => println!("{w}: {l} not shown"),
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn l32_the_find_box_is_usable_in_a_narrow_window() {
    let p = dir("l32f").join("proj");
    std::fs::create_dir_all(&p).unwrap();
    let mut h = sized(vec![p], 480.0, 500.0);
    press(&mut h, C, Key::F);
    h.run_steps(4);
    let r = h.get_by_role(egui::accesskit::Role::TextInput).rect();
    println!("find box: {r:?}");
    assert!(r.width() >= 60.0 && r.left() >= 0.0 && r.right() <= 480.0);
}

// ------------------------------------------------------------------ L34

/// Needs the program itself: `cargo build` first. It only talks to the socket made here.
#[test]
fn l34_unknown_options_are_not_file_names() {
    use std::io::{Read, Write};
    let dir = env();
    let me = std::env::current_exe().unwrap();
    let exe = me.ancestors().map(|d| d.join("shirusu")).find(|p| p.is_file()).expect("test setup: run `cargo build` first");
    let mut bad = Vec::new();
    for arg in ["--no-such-option", "-x", "--"] {
        let sock = dir.join("run/shirusu.sock");
        let _ = std::fs::remove_file(&sock);
        let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
        l.set_nonblocking(true).unwrap();
        let mut c = std::process::Command::new(&exe).arg(arg).current_dir(&dir).spawn().unwrap();
        let mut got = String::new();
        for _ in 0..100 {
            if let Ok((mut s, _)) = l.accept() {
                s.set_nonblocking(false).unwrap();
                let mut b = Vec::new();
                s.read_to_end(&mut b).unwrap();
                got = String::from_utf8_lossy(&b).replace('\0', " | ");
                s.write_all(b"ok").unwrap();
                break;
            }
            if c.try_wait().unwrap().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = c.wait();
        println!("shirusu {arg}: sent {got:?}");
        if got.contains(&format!("/{arg}")) {
            bad.push(arg);
        }
    }
    assert!(bad.is_empty(), "taken as files: {bad:?}");
}

/// Which signs a grammar itself colours as a comment, at the start of a line.
fn grammar_accepts(lang: &str, sign: &str, close: &str) -> bool {
    use std::str::FromStr;
    use syntect::parsing::{ParseState, Scope, ScopeStack};
    let set = &highlight::get().unwrap().set;
    let mut st = ParseState::new(highlight::syntax_by_name(lang).unwrap());
    let line = format!("{sign} zzz qqq{}{close}\n", if close.is_empty() { "" } else { " " });
    let at = line.find("qqq").unwrap();
    let Ok(ops) = st.parse_line(&line, set) else { return false };
    let mut stack = ScopeStack::from_str("").unwrap();
    for (i, op) in ops {
        if i > at {
            break;
        }
        let _ = stack.apply(&op);
    }
    let c = Scope::new("comment").unwrap();
    stack.as_slice().iter().any(|s| c.is_prefix_of(*s))
}

#[test]
fn l24_comment_signs_match_the_grammars() {
    env();
    highlight::start_loading_blocking();
    let mut bad = Vec::new();
    // Right, but the grammar only knows them inside code (`<?php`) or not at all.
    let known = ["camlp4", "HTTP Request and Response", "PHP", "R Console"];
    for n in highlight::language_names().iter().filter(|n| !known.contains(&&***n)) {
        let (a, b) = highlight::comment_tokens(Some(n));
        if let Some(a) = a && !grammar_accepts(n, a.trim(), "") {
            bad.push(format!("{n}: {a}"));
        }
        if let Some((o, c)) = b && !grammar_accepts(n, &o, &c) {
            bad.push(format!("{n}: {o} {c}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The right signs, by what the languages define (checked against the grammars
/// with `l24_dump_what_the_grammars_accept`). "" = the format has no comments.
#[test]
fn l24_every_language_has_its_comment_sign() {
    env();
    highlight::start_loading_blocking();
    // (languages, line signs that work, block signs that work)
    let want: &[(&str, &[&str], &[&str])] = &[
        ("ACUCOBOL|COBOL|OpenCOBOL", &["*>"], &[]),
        ("AppleScript", &["--"], &["(*"]),
        ("AsciiDoc (Asciidoctor)", &["//"], &[]),
        ("ASP", &["'"], &[]),
        ("Cabal|Idris|Lean 4|SQL (Rails)", &["--"], &[]),
        ("camlp4|OCamllex|OCamlyacc|SML", &[], &["(*"]),
        ("CFML", &[], &["<!---"]),
        ("CMake C Header|CMake C++ Header|CUE|Gomod|JavaScript (Rails)|Stylus|WGSL|Graphviz (DOT)", &["//"], &["/*"]),
        ("Fortran (Fixed Form)|Fortran Namelist", &["!"], &[]),
        ("Groff/troff", &[".\\\""], &[]),
        ("HTML (ASP)|HTML (Erlang)|HTML (Tcl)|MediaWiki|NAnt Build File|Textile", &[], &["<!--"]),
        ("HTML (EEx)|HTML (Rails)", &[], &["<!--", "<%#"]),
        ("HTML (Jinja2)|HTML (Twig)|Jinja2", &[], &["{#"]),
        ("Java Server Page (JSP)", &[], &["<%--"]),
        ("jcl", &["//*"], &[]),
        ("Literate Haskell|Rd (R Documentation)", &["%"], &[]),
        ("LLVM|x86_64 Assembly", &[";"], &[]),
        ("Nim", &["#"], &[]),
        ("reStructuredText", &[".."], &[]),
        ("Ruby Haml", &["-#"], &[]),
        ("Ruby Slim", &["/"], &[]),
        (
            "Comma Separated Values|Command Help|CpuInfo|Diff|dir|Email|Git Link|Git Log|Gosum|group|Highlight non-printables|LaTeX Log\
             |log|MemInfo|passwd|Pipe Separated Values|Private Key|Regular Expression|Semi-Colon Separated Values|Separated Values\
             |Strace|syslog|Tab Separated Values|Todo.txt|Unit Test Report|VimHelp",
            &[],
            &[],
        ),
    ];
    let mut bad = Vec::new();
    for (names, line, block) in want {
        for n in names.split('|') {
            assert!(highlight::syntax_by_name(n).is_some(), "no such language: {n}");
            let (a, b) = highlight::comment_tokens(Some(n));
            // Toggle Comment uses the line sign when there is one.
            let ok = match (&a, &b) {
                (Some(a), _) => line.contains(&a.trim()),
                (None, Some(b)) => block.contains(&b.0.as_str()),
                (None, None) => line.is_empty() && block.is_empty(),
            };
            if !ok {
                bad.push(format!("{n}: {:?}, should be {line:?} {block:?}", a.or(b.map(|b| b.0))));
            }
        }
    }
    assert!(bad.is_empty(), "{} wrong: {bad:#?}", bad.len());
}

/// INI is `;`, but a .desktop file only knows `#`.
#[test]
fn l24_desktop_files_use_the_hash_sign() {
    let f = dir("l24").join("a.desktop");
    std::fs::write(&f, "[Desktop Entry]\nName=x\n").unwrap();
    let mut h = open(vec![f]);
    println!("language {:?}", h.state().doc().hl.syntax);
    run(&mut h, Cmd::ToggleComment);
    assert!(text(&h).starts_with('#'), "{:?}", text(&h));
}
