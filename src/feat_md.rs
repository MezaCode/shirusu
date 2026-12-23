//! Markdown side by side, its menus, and keeping the place between the views.
use super::regress2::{C, H, N, file, open};
use super::ui_tests::press;
use super::*;
use egui_kittest::kittest::{NodeT, Queryable};

fn open60(files: Vec<PathBuf>, w: f32, h: f32) -> H {
    drop(open(vec![]));
    let mut h = egui_kittest::Harness::builder().with_size(vec2(w, h)).with_step_dt(1.0 / 60.0).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    h.run_steps(8);
    h
}
fn note() -> String {
    let mut t = String::from("---\ntitle: Long note\n---\n");
    for i in 0..60 {
        t += &format!("# Part {i}\n\nSome *text* for part {i}, long enough to be wrapped once in a window that is not wide.\nStill the same paragraph.\n\n- one {i}\n- two {i}\n\n");
        if i % 9 == 4 {
            t += "```rust\nfn main() {\n    let x = 1;\n}\n```\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n";
        }
    }
    t
}
fn right_click(h: &mut H, p: egui::Pos2) {
    h.event(egui::Event::PointerMoved(p));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Secondary, pressed, modifiers: N });
        h.run_steps(2);
    }
    h.run_steps(10);
}
fn wheel(h: &mut H, p: egui::Pos2, lines: f32) {
    h.event(egui::Event::PointerMoved(p));
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, lines), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
    h.run_steps(60);
}
fn shot(h: &mut H, name: &str) {
    if let Some(d) = std::env::var_os("SHOTS") {
        h.render().unwrap().save(PathBuf::from(d).join(format!("{name}.png"))).unwrap();
    }
}
const SIDE: &str = "Text and Reading View Side by Side";
fn pick(h: &mut H, name: &str) {
    h.get_all_by_role(egui::accesskit::Role::Button).find(|n| n.accesskit_node().label().is_some_and(|l| l.contains(name) && !l.contains("Markdown:"))).unwrap_or_else(|| panic!("no “{name}”")).click();
    h.run_steps(10);
}
/// The heading at the top of the page and that at the top of the text.
fn tops(h: &H) -> (f32, f32) {
    let s = h.state();
    (s.md_preview.top_line(), s.editor.top_line(s.doc()))
}

#[test]
fn from_the_menu_of_the_text() {
    let mut h = open60(vec![file("m1", "a.md", note())], 1100.0, 760.0);
    right_click(&mut h, pos2(400.0, 400.0));
    shot(&mut h, "menu-text");
    pick(&mut h, SIDE);
    assert!(h.state().split());
    shot(&mut h, "split");
    // And away again, from the page.
    right_click(&mut h, pos2(900.0, 400.0));
    shot(&mut h, "menu-page");
    pick(&mut h, "Plain Text");
    assert!(!h.state().split() && !h.state().reading());
}

#[test]
fn from_the_menu_of_the_tab() {
    let (a, b) = (file("m2", "a.md", note()), file("m2", "b.txt", "x"));
    let mut h = open60(vec![a, b], 1100.0, 760.0);
    assert_eq!(h.state().active, 1);
    // The first tab, while the other one is shown.
    let at = pos2(40.0, h.ctx.read_response(h.state().editor.id()).unwrap().rect.top() - 18.0);
    right_click(&mut h, at);
    shot(&mut h, "menu-tab");
    pick(&mut h, SIDE);
    assert!(h.state().active == 0 && h.state().split());
    // Not offered for other files.
    h.state_mut().active = 1;
    h.run_steps(5);
    right_click(&mut h, at + vec2(100.0, 0.0));
    assert!(h.query_all_by_role(egui::accesskit::Role::Button).all(|n| !n.accesskit_node().label().is_some_and(|l| l.ends_with(SIDE))));
}

#[test]
fn both_sides_scroll_together() {
    let mut h = open60(vec![file("m3", "a.md", note())], 1100.0, 760.0);
    h.state_mut().doc_mut().md_split = true;
    h.run_steps(60);
    for step in 0..12 {
        wheel(&mut h, pos2(300.0, 400.0), -9.0);
        let (page, text) = tops(&h);
        println!("text scrolled {step}: page {page:.1} text {text:.1}");
        // Both show the same line somewhere in the window.
        assert!((page - text).abs() < 22.0, "page {page} text {text}");
    }
    let before = tops(&h).1;
    for step in 0..6 {
        wheel(&mut h, pos2(850.0, 400.0), 7.0);
        let (page, text) = tops(&h);
        println!("page scrolled {step}: page {page:.1} text {text:.1}");
        assert!((page - text).abs() < 22.0, "page {page} text {text}");
    }
    assert!(tops(&h).1 < before - 40.0);
    // Both ends meet, and it comes to rest.
    press(&mut h, C, Key::End);
    h.run_steps(60);
    shot(&mut h, "split-end");
    let s = h.state();
    assert!(s.md_preview.at_rest());
    let (_, part) = s.md_preview.line_shown();
    assert!(part > 0.99, "{part}");
    press(&mut h, C, Key::Home);
    h.run_steps(60);
    assert_eq!(h.state().md_preview.offset(), 0.0);
    let at = tops(&h);
    h.run_steps(60);
    assert_eq!(tops(&h), at);
}

#[test]
fn typing_shows_at_once() {
    let mut h = open60(vec![file("m4", "a.md", "# One\n\ntext\n")], 1100.0, 760.0);
    press(&mut h, C.plus(Modifiers::SHIFT), Key::E);
    assert!(h.state().split());
    press(&mut h, C, Key::End);
    h.event(egui::Event::Text("**fresh**".into()));
    h.run_steps(4);
    assert!(h.query_by_label_contains("fresh").is_some());
    assert!(h.state().doc().rope.to_string().contains("**fresh**"));
    // Ctrl+E goes to the page alone, again to the text alone.
    press(&mut h, C, Key::E);
    assert!(h.state().reading() && !h.state().split());
    press(&mut h, C, Key::E);
    assert!(!h.state().reading() && !h.state().split());
}

#[test]
fn narrow_and_dragged() {
    let mut h = open60(vec![file("m5", "a.md", note())], 480.0, 700.0);
    h.state_mut().doc_mut().md_split = true;
    h.run_steps(30);
    shot(&mut h, "split-narrow");
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    assert!(r.width() > 400.0 && r.height() < 400.0, "{r:?}");
    drop(h);
    let mut h = open60(vec![file("m5", "a.md", note())], 1100.0, 760.0);
    h.state_mut().doc_mut().md_split = true;
    h.run_steps(30);
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    let at = pos2(r.right() + 4.0, 400.0);
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: N });
    h.run_steps(2);
    for x in 1..10 {
        h.event(egui::Event::PointerMoved(at - vec2(x as f32 * 20.0, 0.0)));
        h.run_steps(1);
    }
    h.event(egui::Event::PointerButton { pos: at - vec2(180.0, 0.0), button: egui::PointerButton::Primary, pressed: false, modifiers: N });
    h.run_steps(5);
    let now = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    assert!((r.right() - now.right() - 180.0).abs() < 25.0, "{r:?} {now:?}");
    assert!(!h.state().doc().has_selection());
}

#[test]
fn it_comes_back_after_a_restart() {
    let mut h = open60(vec![file("m6", "a.md", note())], 1100.0, 760.0);
    h.state_mut().doc_mut().md_split = true;
    h.run_steps(5);
    assert!(h.state_mut().save_session());
    drop(h);
    let h = open60(vec![], 1100.0, 760.0);
    assert!(h.state().split());
}

#[test]
fn the_place_is_kept_between_the_views() {
    let mut h = open60(vec![file("m7", "a.md", note())], 1100.0, 760.0);
    wheel(&mut h, pos2(400.0, 400.0), -60.0);
    let text = tops(&h).1;
    assert!(text > 100.0);
    press(&mut h, C, Key::E);
    h.run_steps(60);
    let page = tops(&h).0;
    println!("text {text} page {page}");
    assert!((page - text).abs() < 3.0, "{page} {text}");
    // Back without having scrolled: exactly where it was.
    press(&mut h, C, Key::E);
    h.run_steps(30);
    assert!((tops(&h).1 - text).abs() < 0.01);
    press(&mut h, C, Key::E);
    h.run_steps(30);
    wheel(&mut h, pos2(400.0, 400.0), 30.0);
    let page = tops(&h).0;
    press(&mut h, C, Key::E);
    h.run_steps(30);
    let now = tops(&h).1;
    println!("page {page} text {now}");
    assert!((page - now).abs() < 1.5 && now < text - 20.0, "{page} {now} {text}");
}

#[test]
fn the_right_button_keeps_a_selection() {
    let mut h = open60(vec![file("m8", "a.txt", "one two three\nfour five six\n")], 1100.0, 760.0);
    h.state_mut().doc_mut().select(0, 27);
    h.run_steps(3);
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    right_click(&mut h, r.min + vec2(90.0, 10.0));
    assert_eq!(h.state().doc().selection(), (0, 27));
    pick(&mut h, "Toggle Comment");
    h.run_steps(5);
    right_click(&mut h, r.min + vec2(300.0, 300.0));
    assert!(!h.state().doc().has_selection());
}

// ---------------------------------------------------- find in the reading view

fn type_text(h: &mut H, t: &str) {
    h.event(egui::Event::Text(t.into()));
    h.run_steps(30);
}
fn at(h: &H) -> (Option<usize>, usize, bool) {
    h.state().md_preview.matches()
}

#[test]
fn feat_find_on_the_page() {
    let mut t = note();
    // Rows that are not drawn while they are off screen, code, and hidden signs.
    t += "| n | what |\n|---|---|\n";
    for i in 0..400 {
        t += &format!("| {i} | {} |\n", if i % 100 == 50 { "a **nee**dle here" } else { "hay" });
    }
    t += "\n";
    for i in 0..400 {
        t += &format!("- item {i}{}\n", if i % 200 == 150 { " needle" } else { "" });
    }
    t += "\n```\nneedle needle\n```\n\n[link](https://needle.example)\n";
    let mut h = open60(vec![file("ffp", "a.md", t)], 1000.0, 700.0);
    press(&mut h, C, Key::E);
    h.run_steps(20);
    press(&mut h, C, Key::F);
    h.run_steps(4);
    assert!(h.state().reading() && h.state().find_open);
    type_text(&mut h, "needle");
    // 4 in the table, 2 in the list, 2 in the code; not the address.
    assert_eq!(at(&h), (Some(0), 8, true));
    shot(&mut h, "find-page");
    let mut seen = vec![h.state().md_preview.offset()];
    for i in 1..8 {
        press(&mut h, N, Key::Enter);
        h.run_steps(20);
        assert_eq!(at(&h), (Some(i), 8, true));
        assert!(h.state().md_preview.at_rest());
        seen.push(h.state().md_preview.offset());
    }
    assert!(seen[1] > seen[0] + 1000.0 && seen.windows(2).all(|w| w[1] >= w[0]), "{seen:?}");
    shot(&mut h, "find-page-code");
    press(&mut h, N, Key::Enter);
    h.run_steps(20);
    assert_eq!(at(&h).0, Some(0));
    assert!((h.state().md_preview.offset() - seen[0]).abs() < 3.0);
    press(&mut h, egui::Modifiers::SHIFT, Key::Enter);
    h.run_steps(20);
    assert_eq!(at(&h).0, Some(7));
    // The text was not touched, and Escape gives the keys back to the page.
    assert!(!h.state().doc().is_dirty() && !h.state().doc().has_selection());
    press(&mut h, N, Key::Escape);
    h.run_steps(5);
    assert!(!h.state().find_open && h.state().reading() && at(&h).1 == 0);
    let before = h.state().md_preview.offset();
    press(&mut h, N, Key::PageUp);
    h.run_steps(10);
    assert!(h.state().md_preview.offset() < before - 100.0);
    // Again without the bar, then something that is not there.
    press(&mut h, N, Key::F3);
    h.run_steps(20);
    assert!(at(&h).1 == 8 && h.state().reading());
    press(&mut h, C, Key::F);
    h.run_steps(3);
    type_text(&mut h, "nothing like it");
    assert_eq!(at(&h), (None, 0, true));
}

/// The place of the mark is that of the text.
#[test]
fn feat_find_on_the_page_goes_to_the_right_place() {
    let mut h = open60(vec![file("ffq", "a.md", note())], 1000.0, 700.0);
    press(&mut h, C, Key::E);
    h.run_steps(10);
    press(&mut h, C, Key::F);
    h.run_steps(4);
    for n in [47, 3, 59, 20] {
        h.state_mut().search.query.text = format!("Part {n}");
        h.run_steps(40);
        let what = format!("Part {n}");
        let r = h.query_all_by_label(&what).chain(h.query_all_by_value(&what)).map(|x| x.rect()).find(|r| r.left() < 700.0 && r.top() > 60.0).expect("not drawn");
        assert!(r.top() > 60.0 && r.bottom() < 690.0, "{n}: {r:?}");
    }
}

// ------------------------------------------------------------ writing help

#[test]
fn feat_writing_markdown() {
    const CA: egui::Modifiers = egui::Modifiers::COMMAND.plus(egui::Modifiers::ALT);
    let mut t = String::from("- one\n");
    for i in 0..80 {
        t += &format!("\n## Part {i}\n\ntext {i}\n");
    }
    let mut h = open60(vec![file("fwm", "a.md", t)], 1000.0, 700.0);
    let text = |h: &H, n: usize| h.state().doc().rope.to_string().chars().take(n).collect::<String>();
    press(&mut h, N, Key::End);
    press(&mut h, N, Key::Enter);
    type_text(&mut h, "two");
    press(&mut h, N, Key::Enter);
    press(&mut h, N, Key::Tab);
    type_text(&mut h, "deep");
    assert_eq!(text(&h, 23), "- one\n- two\n    - deep\n");
    press(&mut h, CA, Key::B);
    assert_eq!(text(&h, 26), "- one\n- two\n    - **deep**");
    press(&mut h, CA, Key::B);
    press(&mut h, N, Key::Enter);
    press(&mut h, N, Key::Enter);
    assert_eq!(text(&h, 24), "- one\n- two\n    - deep\n\n");
    assert!(h.query_by_label_contains("words").is_some());
    // The list of headings, in the text and on the page.
    press(&mut h, CA, Key::O);
    h.run_steps(3);
    shot(&mut h, "headings");
    type_text(&mut h, "part 50");
    press(&mut h, N, Key::Enter);
    h.run_steps(10);
    let d = h.state().doc();
    let l = d.line_of(d.cursor);
    assert_eq!(d.rope.line(l).to_string(), "## Part 50\n");
    press(&mut h, C, Key::E);
    h.run_steps(20);
    press(&mut h, CA, Key::O);
    h.run_steps(3);
    type_text(&mut h, "part 9");
    press(&mut h, N, Key::Enter);
    h.run_steps(30);
    assert!(h.state().reading() && h.state().md_preview.at_rest());
    let r = h.query_all_by_label("Part 9").chain(h.query_all_by_value("Part 9")).map(|x| x.rect()).find(|r| r.left() < 700.0 && r.top() > 60.0).expect("not drawn");
    assert!(r.top() < 200.0, "{r:?}");
}
