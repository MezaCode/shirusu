//! Proofs for round 12, letter c, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; cx are found while proving.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, file, open, settle};
use super::ui_tests::{press, text};
use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{By, NodeT, Queryable};

const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);

// ------------------------------------------------------------------ helpers

/// Sixty frames a second, as on a screen, in a window of this size.
fn win(files: Vec<PathBuf>, w: f32, h: f32) -> H {
    // Makes the private folders and waits for the fonts and grammars.
    drop(open(vec![]));
    let mut h = egui_kittest::Harness::builder().with_size(vec2(w, h)).with_step_dt(1.0 / 60.0).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    h.run_steps(10);
    h
}
/// Until it is so, or for five seconds.
fn wait(h: &mut H, done: impl Fn(&H) -> bool) -> bool {
    let t = Instant::now();
    while !done(h) && t.elapsed().as_secs() < 5 {
        settle(h, 20);
    }
    done(h)
}
/// Until every height is known and nothing moves any more.
fn at_rest(h: &mut H) {
    let t = Instant::now();
    h.run_steps(3);
    while !h.state().md_preview.settled() && t.elapsed().as_secs() < 8 {
        h.run_steps(3);
    }
    h.run_steps(60);
}
fn mouse(h: &mut H, p: egui::Pos2, down: Option<(egui::PointerButton, bool)>) {
    h.event(egui::Event::PointerMoved(p));
    if let Some((button, pressed)) = down {
        h.event(egui::Event::PointerButton { pos: p, button, pressed, modifiers: N });
    }
    h.run_steps(1);
}
/// Long after the last click, with frames between press and release.
fn click_with(h: &mut H, p: egui::Pos2, b: egui::PointerButton) {
    h.run_steps(40);
    mouse(h, p, None);
    mouse(h, p, Some((b, true)));
    h.run_steps(2);
    mouse(h, p, Some((b, false)));
    h.run_steps(5);
}
fn click(h: &mut H, p: egui::Pos2) {
    click_with(h, p, egui::PointerButton::Primary);
}
fn click_on(h: &mut H, label: &str) {
    let p = rect_of(h, label).center();
    click(h, p);
}
fn typ(h: &mut H, s: &str) {
    h.event(egui::Event::Text(s.into()));
    h.run_steps(3);
}
fn key(h: &mut H, m: Modifiers, k: Key) {
    press(h, m, k);
    h.run_steps(5);
}

/// What a screen reader is told.
#[derive(Clone, Debug)]
struct Item {
    role: Role,
    name: String,
    rect: egui::Rect,
    focus: bool,
}
fn items(h: &H) -> Vec<Item> {
    h.query_all(By::new().predicate(|n| n.bounding_box().is_some()))
        .map(|n| {
            let a = n.accesskit_node();
            Item { role: a.role(), name: a.label().or(a.value()).unwrap_or_default().to_string(), rect: n.rect(), focus: n.is_focused() }
        })
        .collect()
}
/// The last with this name: windows and menus are drawn after the rest.
fn find(h: &H, label: &str) -> Option<Item> {
    items(h).into_iter().rev().find(|i| i.name == label)
}
/// The last whose name begins so: keys are part of the names in menus.
fn begins(h: &H, label: &str) -> Option<Item> {
    items(h).into_iter().rev().find(|i| i.name.starts_with(label))
}
fn rect_of(h: &H, label: &str) -> egui::Rect {
    find(h, label).unwrap_or_else(|| panic!("test setup: no “{label}” among {:?}", items(h).iter().map(|i| &i.name).collect::<Vec<_>>())).rect
}
/// An item of a menu, not the button of the toolbar with the same name.
fn in_menu(h: &H, label: &str) -> Option<Item> {
    items(h).into_iter().rev().find(|i| i.name.starts_with(label) && i.role == Role::Button && i.rect.width() > 100.0 && i.rect.height() < 40.0)
}
/// What has the keyboard. "" when nothing on the page or in the window has.
fn focused(h: &H) -> Item {
    items(h).into_iter().find(|i| i.focus && i.role != Role::Window).unwrap_or(Item { role: Role::Unknown, name: String::new(), rect: egui::Rect::NOTHING, focus: false })
}
fn in_text(h: &H) -> bool {
    h.ctx.memory(|m| m.has_focus(h.state().editor.id()))
}
fn menu_open(h: &H) -> bool {
    egui::Popup::is_any_open(&h.ctx)
}
fn window(h: &H) -> egui::Rect {
    h.ctx.content_rect()
}
/// Wholly in the window, but for a point.
fn inside(h: &H, r: egui::Rect) -> bool {
    window(h).expand(1.0).contains_rect(r)
}
fn over(a: egui::Rect, b: egui::Rect) -> bool {
    let x = a.intersect(b);
    x.width() > 2.0 && x.height() > 2.0
}
fn wheel(h: &mut H, at: egui::Pos2, y: f32) {
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, y), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
    h.run_steps(12);
}
/// Turns the wheel here, down and then up, until it is so.
fn scroll_until(h: &mut H, at: egui::Pos2, done: impl Fn(&H) -> bool) -> bool {
    for y in [-40.0, 40.0] {
        for _ in 0..45 {
            if done(h) {
                return true;
            }
            wheel(h, at, y);
        }
    }
    done(h)
}
/// Every shape of the last frame with what it is cut to.
fn shapes(h: &H) -> Vec<(egui::Shape, egui::Rect)> {
    fn walk(s: &egui::Shape, clip: egui::Rect, out: &mut Vec<(egui::Shape, egui::Rect)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            s => out.push((s.clone(), clip)),
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| walk(&s.shape, s.clip_rect, &mut out));
    out
}
/// All text that can be seen, and where.
fn painted(h: &H) -> Vec<(String, egui::Rect)> {
    let w = window(h);
    shapes(h)
        .into_iter()
        .filter_map(|(s, clip)| match s {
            egui::Shape::Text(t) => {
                let r = t.visual_bounding_rect();
                let seen = r.intersect(clip).intersect(w);
                (seen.width() > 1.0 && seen.height() > r.height() * 0.6).then(|| (t.galley.text().to_string(), r))
            }
            _ => None,
        })
        .collect()
}
fn sees(h: &H, s: &str) -> bool {
    painted(h).iter().any(|t| t.0.contains(s))
}

const WORDS: &str = "some words on the page here";
fn beside(folder: &str) -> H {
    let mut h = win(vec![file(folder, "a.md", "# Title\n\nsome words on the page here\n\nmore\n")], 1100.0, 700.0);
    key(&mut h, CS, Key::E);
    at_rest(&mut h);
    h
}
fn mark_on_page(h: &mut H) {
    let r = items(h).into_iter().find(|i| i.role == Role::Label && i.name == WORDS).expect("test setup: no such line on the page").rect;
    let (a, b) = (r.left_center() + vec2(2.0, 0.0), r.left_center() + vec2(90.0, 0.0));
    h.run_steps(40);
    mouse(h, a, None);
    mouse(h, a, Some((egui::PointerButton::Primary, true)));
    for i in 1..=5 {
        mouse(h, a + (b - a) * (i as f32 / 5.0), None);
    }
    mouse(h, b, Some((egui::PointerButton::Primary, false)));
    h.run_steps(3);
}
fn clipboard(h: &mut H, e: egui::Event) -> Option<String> {
    h.event(e);
    let mut last = None;
    for _ in 0..4 {
        h.run_steps(1);
        for c in &h.output().platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                last = Some(t.clone());
            }
        }
    }
    last
}
fn rows_seen(h: &H) -> Vec<usize> {
    let mut v: Vec<(i32, usize)> = items(h)
        .iter()
        .filter(|i| i.role == Role::Label && i.rect.bottom() > 125.0 && i.rect.top() < 660.0)
        .filter_map(|i| Some((i.rect.top() as i32, i.name.strip_prefix("row")?.split(' ').next()?.parse().ok()?)))
        .collect();
    v.sort();
    v.into_iter().map(|r| r.1).collect()
}
fn scroll_text_to(h: &mut H, line: usize) {
    let s = h.state_mut();
    let i = s.active;
    s.editor.go_to_line(&mut s.docs[i], line as f32, 0.0);
    h.run_steps(5);
    assert_eq!(h.state().doc().scroll_line, line, "test setup");
}
fn current_match(h: &H) -> Option<egui::Rect> {
    let color = h.state().theme.find_match_current;
    let w = window(h);
    shapes(h).into_iter().find_map(|(s, clip)| match s {
        egui::Shape::Rect(r) if r.fill == color => Some(r.rect.intersect(clip).intersect(w)).filter(|r| r.width() > 5.0 && r.height() > 5.0),
        _ => None,
    })
}
fn reading(folder: &str, t: &str) -> H {
    let mut h = win(vec![file(folder, "a.md", t)], 900.0, 700.0);
    key(&mut h, C, Key::E);
    at_rest(&mut h);
    h
}
fn drawn_at(h: &H, r: egui::Rect) -> Vec<String> {
    let near = r.expand(8.0);
    shapes(h)
        .into_iter()
        .filter(|(s, _)| !matches!(s, egui::Shape::Noop))
        .filter(|(s, clip)| {
            let b = s.visual_bounding_rect().intersect(*clip);
            b.is_positive() && b.intersects(near) && b.height() < 100.0
        })
        .map(|(s, _)| match s {
            egui::Shape::Text(t) => format!("{:?} {:?} {:?}", t.pos, t.galley.text(), t.underline),
            s => format!("{s:?}"),
        })
        .collect()
}
fn tab_to(h: &mut H, role: Role, name: &str) -> bool {
    for _ in 0..200 {
        let f = focused(h);
        if f.role == role && f.name.contains(name) {
            return true;
        }
        press(h, N, Key::Tab);
        h.run_steps(3);
    }
    false
}

fn needles(h: &mut H, word: &str) -> usize {
    key(h, C, Key::F);
    key(h, C, Key::A);
    typ(h, word);
    at_rest(h);
    let m = h.state().md_preview.matches();
    assert!(m.2, "test setup: not all was counted");
    m.1
}
/// The triangle with this title.
fn fold(h: &mut H, title: &str) {
    let r = items(h).into_iter().find(|i| i.role == Role::DisclosureTriangle && i.name == title).unwrap_or_else(|| panic!("test setup: no part “{title}” on the screen")).rect;
    click(h, r.left_center() + vec2(6.0, 0.0));
    at_rest(h);
}

// ------------------------------------------------------------------ 1: two pages beside each other

const PAGE: &str = "# T\n\n- [ ] first\n- [ ] second\n\n[to b](b.md)\n\n| t |\n|---|\n| [to c](c.md) |\n\n<details><summary>Fold</summary>\n\nhidden words\n\n</details>\n\n> [!note]- Call\n> covered words\n\n```rust\nlet a = 1;\n```\n";
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sides {
    One,
    Same,
    Two,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Page,
    Beside,
}
/// A window with a page on each side, or on one.
fn pages(folder: &str, sides: Sides, mode: Mode, t: &str) -> H {
    file(folder, "b.md", "bee\n");
    file(folder, "c.md", "cee\n");
    let mut files = vec![file(folder, "a.md", t)];
    if sides == Sides::Two {
        files.push(file(folder, "d.md", t));
    }
    let mut h = win(files, 1800.0, 700.0);
    for d in &mut h.state_mut().docs {
        d.md_reading = mode == Mode::Page;
        d.md_split = mode == Mode::Beside;
    }
    h.run_steps(3);
    if sides != Sides::One {
        let first = h.state().docs[0].id;
        h.state_mut().active = h.state().docs.len() - 1;
        h.state_mut().open_pane(Some(first));
    }
    both_rest(&mut h);
    h
}
fn both_rest(h: &mut H) {
    at_rest(h);
    settle(h, 300);
    h.run_steps(20);
}
/// From where to where the page of a side goes.
fn span(sides: Sides, mode: Mode, side: usize) -> (f32, f32) {
    let w = if sides == Sides::One { 1800.0 } else { 900.0 };
    let l = side as f32 * 900.0;
    (if mode == Mode::Beside { l + w / 2.0 } else { l }, l + w)
}
/// Text drawn on this side's page.
fn on_side(h: &H, x: (f32, f32), s: &str) -> Option<egui::Rect> {
    painted(h).into_iter().find(|p| p.0.trim().ends_with(s) && p.1.left() > x.0 && p.1.left() < x.1 && p.1.top() > 125.0).map(|p| p.1)
}
/// What one clicks for it: beside the words of a task or title, on those of a link.
fn click_part(h: &mut H, x: (f32, f32), what: &str) {
    let r = on_side(h, x, what).unwrap_or_else(|| panic!("test setup: no “{what}” between {x:?}: {:?}", painted(h)));
    let p = match what {
        "second" | "Fold" => r.left_center() - vec2(13.0, 0.0),
        _ => r.center(),
    };
    click(h, p);
    both_rest(h);
}
fn worked(h: &H, x: (f32, f32), what: &str, tabs: usize) -> bool {
    match what {
        "second" => h.state().docs.iter().any(|d| d.rope.to_string().contains("[x] second")),
        "to b" | "to c" => h.state().docs.len() == tabs + 1,
        "Fold" => on_side(h, x, "hidden words").is_some(),
        _ => on_side(h, x, "covered words").is_some(),
    }
}
fn clicks(folder: &str, sides: Sides, what: &str) {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        for side in 0..if sides == Sides::One { 1 } else { 2 } {
            let mut h = pages(&format!("{folder}{mode:?}{side}"), sides, mode, PAGE);
            let (x, tabs) = (span(sides, mode, side), h.state().docs.len());
            click_part(&mut h, x, what);
            if !worked(&h, x, what, tabs) {
                bad.push(format!("{mode:?}, {} side", ["left", "right"][side]));
            }
        }
    }
    assert!(bad.is_empty(), "{sides:?} file(s): a click on “{what}” does nothing: {bad:?}");
}
#[test]
fn c1_boxes_of_one_file_on_both_sides() {
    clicks("c1a", Sides::Same, "second");
}
#[test]
fn c1_links_of_one_file_on_both_sides() {
    clicks("c1b", Sides::Same, "to b");
}
#[test]
fn c1_links_in_tables_of_one_file_on_both_sides() {
    clicks("c1c", Sides::Same, "to c");
}
#[test]
fn c1_folds_of_one_file_on_both_sides() {
    clicks("c1d", Sides::Same, "Fold");
}
#[test]
fn c1_callouts_of_one_file_on_both_sides() {
    clicks("c1e", Sides::Same, "Call");
}
#[test]
fn c1_folds_of_two_files() {
    clicks("c1f", Sides::Two, "Fold");
}
#[test]
fn c1_callouts_of_two_files() {
    clicks("c1g", Sides::Two, "Call");
}
#[test]
fn c1_guard_one_side() {
    for w in ["second", "to b", "to c", "Fold", "Call"] {
        clicks(&format!("c1h{}", w.replace(' ', "")), Sides::One, w);
    }
}
#[test]
fn c1_guard_boxes_and_links_of_two_files() {
    for w in ["second", "to b", "to c"] {
        clicks(&format!("c1i{}", w.replace(' ', "")), Sides::Two, w);
    }
}
/// One side at a time: a part opened with the keyboard opens there only.
#[test]
fn c1_folds_by_keyboard_open_on_one_side() {
    let mut bad = Vec::new();
    for sides in [Sides::Same, Sides::Two] {
        let mut h = pages(&format!("c1j{sides:?}"), sides, Mode::Page, PAGE);
        assert!(tab_to(&mut h, Role::DisclosureTriangle, "Fold"), "test setup");
        key(&mut h, N, Key::Enter);
        both_rest(&mut h);
        let open: Vec<bool> = (0..2).map(|s| on_side(&h, span(sides, Mode::Page, s), "hidden words").is_some()).collect();
        if open.iter().filter(|o| **o).count() != 1 {
            bad.push(format!("{sides:?}: open left and right: {open:?}"));
        }
    }
    assert!(bad.is_empty(), "Enter on a title: {bad:?}");
}
#[test]
fn c1_boxes_by_keyboard() {
    let mut h = pages("c1k", Sides::Same, Mode::Page, PAGE);
    assert!(tab_to(&mut h, Role::CheckBox, "Task on line 4"), "test setup");
    key(&mut h, N, Key::Space);
    both_rest(&mut h);
    assert!(text(&h).contains("[x] second"), "Space on a box, one file on both sides: not ticked");
}
#[test]
fn c1_a_reader_hears_of_both_sides() {
    let h = pages("c1l", Sides::Same, Mode::Page, PAGE);
    for (role, n) in [(Role::CheckBox, 4), (Role::DisclosureTriangle, 4), (Role::Link, 4)] {
        let seen = items(&h).iter().filter(|i| i.role == role).count();
        assert_eq!(seen, n, "{role:?} for a screen reader, on two sides");
    }
}
/// What was opened stays so when one goes to the other side and back, and when it is split.
#[test]
fn c1_guard_what_is_open_stays_open() {
    let mut h = pages("c1m", Sides::One, Mode::Page, PAGE);
    click_part(&mut h, (0.0, 1800.0), "Fold");
    assert!(sees(&h, "hidden words"), "test setup");
    key(&mut h, CA, Key::V);
    both_rest(&mut h);
    let open = |h: &H| (0..2).map(|s| on_side(h, span(Sides::Same, Mode::Page, s), "hidden words").is_some()).collect::<Vec<_>>();
    let before = open(&h);
    assert!(before[0], "closed by splitting the window: {before:?}");
    for x in [1500.0, 500.0, 1500.0] {
        click(&mut h, pos2(x, 620.0));
        both_rest(&mut h);
        assert_eq!(open(&h), before, "after a click at {x}");
    }
}
/// A long line of code, a wide table and the page itself scroll on their own side only.
#[test]
fn c1_guard_scrolling_on_one_side() {
    let long = "x".repeat(400);
    let wide = format!("|{}\n|{}\n|{}\n", " aaaaaaaaaaaaaaaa |".repeat(20), "---|".repeat(20), " bbbbbbbbbbbbbbbb |".repeat(20));
    let t = format!("```\ncode{long}\n```\n\n{wide}\n{}", "para\n\n".repeat(60));
    let mut h = pages("c1n", Sides::Same, Mode::Page, &t);
    let left = |h: &H, s: usize, w: &str| {
        let (a, b) = (s as f32 * 900.0, (s + 1) as f32 * 900.0);
        shapes(h).into_iter().filter(|(_, clip)| clip.left() >= a - 1.0 && clip.right() <= b + 1.0).find_map(|(s, _)| match s {
            egui::Shape::Text(t) if t.galley.text().starts_with(w) => Some(t.pos),
            _ => None,
        })
    };
    for w in ["code", "aaaa"] {
        for side in [0, 1] {
            let (own, other) = (left(&h, side, w).expect("test setup"), left(&h, 1 - side, w).expect("test setup"));
            let at = pos2(side as f32 * 900.0 + 300.0, own.y + 8.0);
            h.event(egui::Event::PointerMoved(at));
            h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(-60.0, 0.0), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
            h.run_steps(20);
            assert!(left(&h, side, w).is_none_or(|p| p.x < own.x - 20.0), "“{w}” on side {side} did not scroll: {own:?} {:?}", left(&h, side, w));
            assert_eq!(left(&h, 1 - side, w), Some(other), "“{w}” of the other side moved");
        }
    }
    let other = left(&h, 0, "code").map(|p| p.y);
    wheel(&mut h, pos2(1300.0, 500.0), -100.0);
    both_rest(&mut h);
    assert_eq!(left(&h, 0, "code").map(|p| p.y), other, "the left page scrolled with the right one");
}
fn copy_code(h: &mut H, x: (f32, f32)) -> Option<String> {
    let r = on_side(h, x, "let a = 1;").expect("test setup: no code");
    h.run_steps(40);
    // The button is at the upper right end of its box.
    let edge = shapes(h).into_iter().filter_map(|(s, _)| if let egui::Shape::Rect(b) = s { Some(b.rect) } else { None }).filter(|b| b.contains(r.center()) && b.left() > x.0 && b.right() < x.1 && b.height() < 80.0).map(|b| b.right_top()).next().expect("test setup: no box");
    let p = edge + vec2(-20.0, 17.0);
    mouse(h, p, None);
    h.run_steps(3);
    mouse(h, p, Some((egui::PointerButton::Primary, true)));
    let mut last = None;
    h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: N });
    for _ in 0..4 {
        h.run_steps(1);
        last = h.output().platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None }).or(last);
    }
    last
}
#[test]
fn c1_copying_code_on_either_side() {
    let mut bad = Vec::new();
    for side in [0, 1] {
        let mut h = pages(&format!("c1o{side}"), Sides::Same, Mode::Page, PAGE);
        let x = span(Sides::Same, Mode::Page, side);
        let got = copy_code(&mut h, x);
        if got.as_deref() != Some("let a = 1;") {
            bad.push(format!("side {side}: copied {got:?}"));
        }
        let ticks: Vec<f32> = painted(&h).into_iter().filter(|p| p.0 == icon::CHECK).map(|p| p.1.left()).collect();
        if ticks.len() != 1 || !(x.0..x.1).contains(&ticks[0]) {
            bad.push(format!("side {side}: the sign for “copied” is at {ticks:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ 2: files on the page of the other side

/// A page at the left, the other file at the right; one is in the text or on the page.
fn page_and(folder: &str, a: &str, others: &[(&str, String)], page: Mode, on_page: bool) -> (H, PathBuf) {
    let p = file(folder, "a.md", a);
    for (n, t) in others {
        file(folder, n, t);
    }
    let dir = p.parent().unwrap().to_path_buf();
    let z = file(folder, "z.txt", "zed\n");
    let mut h = win(vec![p, z], 1800.0, 700.0);
    h.state_mut().docs[0].md_reading = page == Mode::Page;
    h.state_mut().docs[0].md_split = page == Mode::Beside;
    let ids = [h.state().docs[0].id, h.state().docs[1].id];
    h.state_mut().active = usize::from(!on_page);
    h.state_mut().open_pane(Some(ids[usize::from(on_page)]));
    both_rest(&mut h);
    settle(&mut h, 1200);
    (h, dir)
}
fn label(h: &H, s: &str) -> bool {
    items(h).iter().any(|i| i.role == Role::Label && i.name.contains(s))
}
/// It is there without a click, within five seconds.
fn comes(h: &mut H, s: &str) -> bool {
    wait(h, |h| label(h, s))
}
fn note_changes(folder: &str, on_page: bool) {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        let (mut h, dir) = page_and(&format!("{folder}{mode:?}"), "# P\n\n![[b]]\n", &[("b.md", "old words\n".into())], mode, on_page);
        assert!(label(&h, "old words"), "test setup");
        std::fs::write(dir.join("b.md"), "quite new words\n").unwrap();
        if !comes(&mut h, "quite new words") {
            bad.push(mode);
        }
    }
    assert!(bad.is_empty(), "the note on the page was changed, and 5 seconds later the page shows the old one: {bad:?}");
}
#[test]
fn c2_a_note_on_the_page_of_the_other_side() {
    note_changes("c2a", false);
}
#[test]
fn c2_guard_a_note_on_the_page_one_is_on() {
    note_changes("c2b", true);
}
/// What a user does: writes in one file and looks at the other.
#[test]
fn c2_writing_and_saving_beside_the_page() {
    let b = file("c2c", "b.md", "old words\n");
    let a = file("c2c", "a.md", "# P\n\n![[b]]\n");
    let mut h = win(vec![a, b], 1800.0, 700.0);
    h.state_mut().docs[0].md_reading = true;
    let ia = h.state().docs[0].id;
    h.state_mut().active = 1;
    h.state_mut().open_pane(Some(ia));
    both_rest(&mut h);
    assert!(label(&h, "old words"), "test setup");
    h.state().editor.focus(&h.ctx);
    h.run_steps(2);
    typ(&mut h, "fresh ");
    key(&mut h, C, Key::S);
    assert!(comes(&mut h, "fresh old words"), "saved in b.md, and the page of a.md beside it still shows the old text");
}
#[test]
fn c2_a_picture_on_the_page_of_the_other_side() {
    let svg = |h: u32| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"{h}\"><rect width=\"100\" height=\"{h}\" fill=\"red\"/></svg>");
    let (mut h, dir) = page_and("c2d", "# P\n\n![](p.svg)\n\nunder\n", &[("p.svg", svg(100))], Mode::Page, false);
    let y = |h: &H| painted(h).into_iter().find(|p| p.0 == "under").map(|p| p.1.top()).unwrap_or(f32::NAN);
    let before = y(&h);
    std::fs::write(dir.join("p.svg"), svg(300)).unwrap();
    assert!(wait(&mut h, |h| y(h) > before + 150.0), "the picture is 200 higher now; what is below it stays at {before} -> {}", y(&h));
}
#[test]
fn c2_a_missing_note_is_made() {
    let (mut h, dir) = page_and("c2e", "# P\n\n![[b]]\n", &[], Mode::Page, false);
    std::fs::write(dir.join("b.md"), "made just now\n").unwrap();
    assert!(comes(&mut h, "made just now"), "the missing note is there now, the page does not show it");
}
#[test]
fn c2_guard_a_missing_note_is_made_where_one_is() {
    let (mut h, dir) = page_and("c2f", "# P\n\n![[b]]\n", &[], Mode::Page, true);
    std::fs::write(dir.join("b.md"), "made just now\n").unwrap();
    assert!(comes(&mut h, "made just now"));
}
/// One that is on both pages.
#[test]
fn c2_a_note_on_both_pages() {
    let a = file("c2g", "a.md", "# A\n\n![[b]]\n");
    let d = file("c2g", "d.md", "# D\n\n![[b]]\n");
    let b = file("c2g", "b.md", "old words\n");
    let mut h = win(vec![a, d], 1800.0, 700.0);
    h.state_mut().docs.iter_mut().for_each(|d| d.md_reading = true);
    let id = h.state().docs[0].id;
    h.state_mut().active = 1;
    h.state_mut().open_pane(Some(id));
    both_rest(&mut h);
    settle(&mut h, 1200);
    std::fs::write(&b, "quite new words\n").unwrap();
    let n = |h: &H| items(h).iter().filter(|i| i.role == Role::Label && i.name.contains("quite new words")).count();
    assert!(wait(&mut h, |h| n(h) == 2), "{} of 2 pages show the new text", n(&h));
}

// ------------------------------------------------------------------ 3: F2 in the folder panel

fn in_panel(folder: &str) -> H {
    let a = file(folder, "a.md", "one\ntwo\nthree\nfour\n");
    let d = a.parent().unwrap().to_path_buf();
    std::fs::write(d.join("b.txt"), "x\n").unwrap();
    let mut h = win(vec![a, d], 1000.0, 700.0);
    assert!(wait(&mut h, |h| sees(h, "b.txt") && h.state().tree.is_some()), "test setup");
    key(&mut h, CS, Key::B);
    assert!(h.ctx.memory(|m| m.focused()) == Some(tree::focus_id()), "test setup: the panel has not the keyboard");
    key(&mut h, N, Key::Home);
    h
}
fn mark_line(h: &mut H, l: usize) {
    let d = h.state_mut().doc_mut();
    d.toggle_bookmark(l);
}
#[test]
fn c3_f2_renames_in_the_folder_panel() {
    for marked in [false, true] {
        let mut h = in_panel(&format!("c3a{marked}"));
        if marked {
            mark_line(&mut h, 2);
        }
        let before = h.state().doc().cursor;
        key(&mut h, N, Key::ArrowDown);
        key(&mut h, N, Key::F2);
        let name = h.state().name_dialog.as_ref().map(|n| n.text.clone());
        assert_eq!(name.as_deref(), Some("b.txt"), "F2 in the folder panel (bookmarks: {marked}): the message is {:?}, the cursor went from {before} to {}", h.state().toast.as_ref().map(|t| t.0.clone()), h.state().doc().cursor);
    }
}
#[test]
fn c3_guard_f2_elsewhere() {
    let mut h = in_panel("c3b");
    mark_line(&mut h, 2);
    h.state().editor.focus(&h.ctx);
    h.run_steps(3);
    key(&mut h, N, Key::F2);
    assert!(h.state().name_dialog.is_none());
    assert_eq!(h.state().doc().cursor, 8, "F2 in the text goes to the next bookmark");
    // From the find bar as well.
    h.state_mut().doc_mut().set_cursor(0, false);
    key(&mut h, C, Key::F);
    key(&mut h, N, Key::F2);
    assert_eq!(h.state().doc().cursor, 8, "F2 in the find bar goes to the next bookmark");
    // Other keys of the program work in the panel.
    key(&mut h, CS, Key::B);
    let tabs = h.state().docs.len();
    key(&mut h, C, Key::N);
    assert_eq!(h.state().docs.len(), tabs + 1, "Ctrl+N in the panel");
}

// ------------------------------------------------------------------ 4: words beside code and keys

fn found(folder: &str, t: &str, word: &str) -> usize {
    let mut h = reading(folder, t);
    needles(&mut h, word)
}
#[test]
fn c4_words_beside_code_and_keys() {
    let mut bad = Vec::new();
    for (i, (t, w)) in [
        ("press <kbd>Ctrl</kbd>+C now\n", "Ctrl+C"),
        ("press <kbd>Ctrl</kbd>+C now\n", "press Ctrl"),
        ("some `in  code` here\n", "in  code here"),
        ("some `in  code` here\n", "some in"),
        ("call `run`(x)\n", "run(x)"),
        ("| a |\n|---|\n| the `cell` text |\n", "the cell text"),
    ].into_iter().enumerate() {
        let n = found(&format!("c4a{i}"), t, w);
        if n != 1 {
            bad.push(format!("{w:?} in {t:?}: {n}"));
        }
    }
    assert!(bad.is_empty(), "on the screen, but not found: {bad:#?}");
}
/// The place of a word on the page, from the letters that are drawn.
fn letters(h: &H, word: &str) -> egui::Rect {
    for (s, _) in shapes(h) {
        let egui::Shape::Text(t) = s else { continue };
        let Some(b) = t.galley.text().find(word).filter(|_| t.pos.y > 105.0 && t.pos.y < 600.0) else { continue };
        let from = t.galley.text()[..b].chars().count();
        let row = &t.galley.rows[0];
        let g = &row.glyphs[from..from + word.chars().count()];
        let x = t.pos.x + row.pos.x;
        let y = t.pos.y + row.pos.y;
        return egui::Rect::from_min_max(pos2(x + g[0].pos.x, y), pos2(x + g[g.len() - 1].pos.x + g[g.len() - 1].advance_width, y + row.size.y));
    }
    panic!("test setup: “{word}” is not drawn")
}
#[test]
fn c4_guard_the_mark_is_at_the_word() {
    let mut h = reading("c4b", "a `b` <kbd>c</kbd> then `code1` and the word after\n");
    for w in ["word", "code1", "then"] {
        assert_eq!(needles(&mut h, w), 1, "{w}");
        h.run_steps(5);
        let (m, l) = (current_match(&h).expect("no mark"), letters(&h, w));
        assert!((m.left() - l.left()).abs() < 3.0 && (m.right() - l.right()).abs() < 3.0, "“{w}” is at {l:?}, the mark at {m:?}");
        key(&mut h, N, Key::Escape);
    }
}
#[test]
fn c4_guard_not_across_a_picture() {
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"10\"><rect width=\"40\" height=\"10\"/></svg>";
    file("c4c", "p.svg", svg);
    assert_eq!(found("c4c", "left![](p.svg)right\n", "leftright"), 0, "there is a picture between them");
}

// ------------------------------------------------------------------ 5: closed and open parts count alike

fn closed_and_open(folder: &str, body: &str, word: &str) -> (usize, usize) {
    let n = |open: bool| {
        let f = format!("{folder}{open}");
        file(&f, "b.md", "embedded text\n");
        let mut h = reading(&f, &format!("start\n\n<details{}><summary>Title</summary>\n\n{body}\n\n</details>\n", if open { " open" } else { "" }));
        settle(&mut h, 1500);
        needles(&mut h, word)
    };
    (n(false), n(true))
}
fn alike(folder: &str, all: &[(&str, &str)]) {
    let mut bad = Vec::new();
    for (i, (body, w)) in all.iter().enumerate() {
        let (c, o) = closed_and_open(&format!("{folder}{i}"), body, w);
        if c != o {
            bad.push(format!("{w:?} in {body:?}: closed {c}, open {o}"));
        }
    }
    assert!(bad.is_empty(), "matches in a closed part that are gone when it is opened, or the other way round: {bad:#?}");
}
#[test]
fn c5_formulas() {
    alike("c5a", &[("text $a+b$ more", "a+b"), ("$$c+d$$", "c+d")]);
}
#[test]
fn c5_drawings() {
    alike("c5b", &[("```mermaid\ngraph TD; aa-->bb\n```", "graph")]);
}
#[test]
fn c5_missing_pictures() {
    alike("c5c", &[("![alt words](nothere.png)", "alt words")]);
}
#[test]
fn c5_names_of_embedded_notes() {
    alike("c5d", &[("![[b]]", "b")]);
}
#[test]
fn c5_guard_what_is_shown_as_text() {
    alike("c5e", &[("a word $x$ more", "word"), ("```rust\nlet graph = 1;\n```", "graph")]);
}

// ------------------------------------------------------------------ 6: raised after lowered

fn raised(folder: &str, all: &[(&str, &str)]) {
    let mut bad = Vec::new();
    for (i, (t, want)) in all.iter().enumerate() {
        let h = reading(&format!("{folder}{i}"), &format!("{t}\n"));
        let seen = painted(&h).into_iter().find(|p| p.1.top() > 105.0 && p.1.top() < 600.0).map(|p| p.0.replace(crate::mdmedia::is_box, "")).unwrap_or_default();
        if seen != *want {
            bad.push(format!("{t:?} is shown as {seen:?}, not {want:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn c6_raised_after_lowered() {
    raised("c6a", &[("SO~4~^2-^", "SO42-"), ("NH~4~^+^ x", "NH4+ x")]);
}
#[test]
fn c6_after_other_formatting() {
    raised("c6b", &[("**b**^2^", "b2"), ("`c`^2^", "c2"), ("[a](b.md)^1^", "a1")]);
}
#[test]
fn c6_guard_no_signs_lost() {
    raised("c6c", &[("^2^ alone", "^2^ alone"), ("**b** ^2^ x", "b ^2^ x"), ("foo^^bar^^", "foo^^bar^^"), ("a^b+c^2^d", "a^b+c^2^d"), ("**x**^2+y^2", "x^2+y^2"), ("H~2~O x^2^", "H2O x2"), ("one\\\n^2^ x", "one\n^2^ x")]);
}

// ------------------------------------------------------------------ 7: names for screen readers

/// Names with signs of the icon font in them, of what one can press.
fn odd_names(h: &H) -> Vec<String> {
    let private = |c: char| ('\u{e000}'..='\u{f8ff}').contains(&c);
    items(h).into_iter().filter(|i| matches!(i.role, Role::Link | Role::DisclosureTriangle | Role::Button) && i.name.chars().any(private)).map(|i| format!("{:?} {:?}", i.role, i.name)).collect()
}
#[test]
fn c7_the_way_back_from_a_footnote_has_a_name() {
    let h = reading("c7a", "word[^1]\n\n[^1]: note\n");
    let links: Vec<String> = items(&h).into_iter().filter(|i| i.role == Role::Link).map(|i| i.name).collect();
    assert_eq!(links.len(), 2, "test setup");
    assert!(links.iter().all(|l| l.chars().any(char::is_alphanumeric)), "links for a screen reader: {links:?}");
}
#[test]
fn c7_signs_in_names_on_the_page() {
    let h = reading("c7b", "> [!note]- Fold me\n> x\n\n![[nothere]]\n");
    assert!(odd_names(&h).is_empty(), "{:?}", odd_names(&h));
}
#[test]
fn c7_signs_in_names_in_the_command_list() {
    let mut h = win(vec![file("c7c", "a.txt", "x\n")], 1000.0, 700.0);
    key(&mut h, CS, Key::P);
    assert!(odd_names(&h).is_empty(), "{:?}", odd_names(&h));
}

// ------------------------------------------------------------------ found while proving

fn status(h: &H) -> Vec<String> {
    let w = window(h).bottom();
    painted(h).into_iter().filter(|p| p.1.top() > w - 32.0).map(|p| p.0).collect()
}
/// The place of a line and column in the text.
fn spot(h: &H, line: usize, col: f32) -> egui::Pos2 {
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    let cw = h.ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(14.0), 'M'));
    pos2(r.left() + 3.0 * cw + 28.0 + 4.0 + cw * col, r.top() + 21.0 * line as f32 + 10.0)
}
fn drag_with(h: &mut H, from: egui::Pos2, to: egui::Pos2, m: Modifiers) {
    h.run_steps(40);
    h.event(egui::Event::ModifiersChanged(m));
    mouse(h, from, None);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: m });
    h.run_steps(1);
    for i in 1..=4 {
        mouse(h, from + (to - from) * (i as f32 / 4.0), None);
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: m });
    h.run_steps(1);
    h.event(egui::Event::ModifiersChanged(N));
    h.run_steps(3);
}
fn picked(h: &H) -> Vec<String> {
    let d = h.state().doc();
    d.carets().0.iter().map(|c| c.range()).map(|(a, b)| d.rope.slice(a..b).to_string()).collect()
}
fn settings_at(h: &mut H, page: &str) {
    key(h, C, Key::Comma);
    assert!(tab_to(h, Role::Button, page), "test setup: “{page}” is not reached");
    key(h, N, Key::Enter);
}
/// Everything the keyboard comes to is on the screen: nothing painted for it is cut off.
fn out_of_sight(folder: &str, size: egui::Vec2, page: &str, stops: usize) -> Vec<String> {
    let mut h = win(vec![file(folder, "a.txt", "x\n")], size.x, size.y);
    settings_at(&mut h, page);
    let mut bad = Vec::new();
    for _ in 0..stops {
        press(&mut h, N, Key::Tab);
        h.run_steps(40);
        let f = focused(&h);
        if f.role == Role::Unknown || f.name == page {
            continue;
        }
        // Some shape of about its size is drawn there and not cut off.
        let seen = window(&h).contains(f.rect.center()) && shapes(&h).iter().any(|(s, clip)| clip.contains(f.rect.center()) && s.visual_bounding_rect().intersects(f.rect) && s.visual_bounding_rect().height() < 60.0);
        if !seen {
            bad.push(format!("{} at y {:.0}", f.name, f.rect.center().y));
        }
    }
    bad
}
#[test]
fn cx1_tab_in_the_list_of_shortcuts() {
    let bad = out_of_sight("cx1a", vec2(1000.0, 700.0), "Shortcuts", 60);
    assert!(bad.is_empty(), "Tab goes to {} of 60 parts that cannot be seen, the list does not scroll: {:?}", bad.len(), &bad[..bad.len().min(4)]);
}
#[test]
fn cx1_tab_on_a_page_in_a_low_window() {
    let bad = out_of_sight("cx1b", vec2(1000.0, 400.0), "Appearance", 22);
    assert!(bad.is_empty(), "Tab goes to parts that cannot be seen: {bad:?}");
}
#[test]
fn cx1_tab_on_the_first_page() {
    let bad = out_of_sight("cx1c", vec2(1000.0, 700.0), "Appearance", 24);
    assert!(bad.is_empty(), "a window of 1000 x 700, Tab goes to parts that cannot be seen: {bad:?}");
}
#[test]
fn cx1_guard_a_page_with_room() {
    let bad = out_of_sight("cx1d", vec2(1000.0, 700.0), "Editing", 14);
    assert!(bad.is_empty(), "{bad:?}");
}
/// A block over more lines than there may be cursors: all of it, or it is said.
#[test]
fn cx2_a_block_of_very_many_lines() {
    let t: String = (0..6000).map(|i| format!("abc{i:04}\n")).collect();
    let mut h = win(vec![file("cx2", "a.txt", &t)], 1000.0, 700.0);
    let s = h.state_mut();
    let i = s.active;
    s.editor.go_to_line(&mut s.docs[i], 5980.0, 0.0);
    h.run_steps(5);
    let p = spot(&h, 5, 5.0);
    drag_with(&mut h, p, p, Modifiers::ALT.plus(Modifiers::SHIFT));
    let n = picked(&h).len();
    assert!(n == 5986 || h.state().toast.is_some(), "Alt+Shift+click from line 1 to 5986 selects {n} lines; those one looks at are not among them, and nothing is said");
    if n < 5986 {
        return;
    }
    key(&mut h, N, Key::Delete);
    assert!(text(&h).lines().nth(5985).is_some_and(|l| !l.starts_with("abc")));
}
#[test]
fn cx2_guard_a_block_and_the_status_bar() {
    let mut h = win(vec![file("cx2b", "a.txt", "abcdef\ngh\nghijkl\nmnopqr\n")], 1000.0, 700.0);
    let (p, q) = (spot(&h, 0, 3.0), spot(&h, 3, 5.0));
    drag_with(&mut h, p, q, Modifiers::ALT);
    assert_eq!(picked(&h), ["de", "jk", "pq"]);
    let s = status(&h);
    for w in ["Ln 4, Col 6", "3 cursors", "6 selected", "   3 words selected"] {
        assert!(s.iter().any(|t| t == w), "{w:?} is not in {s:?}");
    }
    assert_eq!(clipboard(&mut h, egui::Event::Copy).as_deref(), Some("de\njk\npq"));
}
fn fill() -> String {
    (0..60).map(|i| format!("para {i}\n\n")).collect()
}
/// The words that can be seen, without those of the bar below.
fn page_words(h: &H) -> Vec<String> {
    painted(h).into_iter().filter(|p| p.1.top() > 105.0 && p.1.top() < 660.0).map(|p| p.0).collect()
}
fn seen_on_page(h: &H, s: &str) -> bool {
    page_words(h).iter().any(|t| t.contains(s))
}
/// Clicks the last (or first) link with this name in the window.
fn follow(h: &mut H, name: &str) {
    let l = items(h).into_iter().find(|i| i.role == Role::Link && i.name.contains(name) && i.rect.top() > 105.0 && i.rect.bottom() < 660.0).unwrap_or_else(|| panic!("test setup: no link {name:?} among {:?}", page_words(h)));
    click(h, l.rect.center());
    at_rest(h);
}
/// The link at the end of a footnote, whatever its name.
fn go_back(h: &mut H, note: &str) {
    let y = painted(h).into_iter().find(|p| p.0.contains(note)).expect("test setup").1.center().y;
    let l = items(h).into_iter().filter(|i| i.role == Role::Link && (i.rect.center().y - y).abs() < 12.0).max_by(|a, b| a.rect.left().total_cmp(&b.rect.left())).expect("test setup: no way back");
    click(h, l.rect.center());
    at_rest(h);
}
fn scroll_to(h: &mut H, s: &str) {
    assert!(scroll_until(h, pos2(400.0, 400.0), |h| seen_on_page(h, s) && painted(h).iter().any(|p| p.0.contains(s) && p.1.top() < 500.0 && p.1.top() > 125.0)), "test setup: “{s}” not found");
    at_rest(h);
}
/// An embedded note with a footnote of the same number as the page.
fn two_notes(folder: &str) -> H {
    file(folder, "b.md", format!("INNERWORD[^1] x\n\n{}[^1]: inner note\n", fill()));
    reading(folder, &format!("# Page\n\n![[b]]\n\n{}OUTERWORD[^1] x\n\n{}[^1]: outer note\n", fill(), fill()))
}
#[test]
fn cx3_a_footnote_of_an_embedded_note() {
    let mut h = two_notes("cx3a");
    scroll_to(&mut h, "INNERWORD");
    follow(&mut h, "1");
    assert!(!seen_on_page(&h, "outer note"), "the footnote of the embedded note leads to that of the page: {:?}", page_words(&h));
    assert!(seen_on_page(&h, "inner note"), "the footnote of the embedded note leads nowhere");
}
#[test]
fn cx3_back_from_a_footnote_of_the_page() {
    let mut h = two_notes("cx3b");
    key(&mut h, N, Key::End);
    at_rest(&mut h);
    assert!(seen_on_page(&h, "outer note"), "test setup");
    go_back(&mut h, "outer note");
    assert!(seen_on_page(&h, "OUTERWORD"), "the way back leads into the embedded note: {:?}", page_words(&h));
}
#[test]
fn cx3_guard_a_page_without_embedded_notes() {
    let t = format!("# Top\n\n{0}OUTERWORD[^My-Note] x\n\n{0}| t |\n|---|\n| CELL[^b] |\n\n{0}[^My-Note]: outer note\n[^b]: second note\n", fill());
    let mut h = reading("cx3c", &t);
    for (word, note) in [("OUTERWORD", "outer note"), ("CELL", "second note")] {
        scroll_to(&mut h, word);
        let n = if word == "CELL" { "2" } else { "1" };
        follow(&mut h, n);
        assert!(seen_on_page(&h, note), "{note}");
        go_back(&mut h, note);
        assert!(seen_on_page(&h, word), "not back at {word}: {:?}", page_words(&h));
    }
}
/// A footnote named like a heading above it.
#[test]
fn cx4_a_footnote_named_like_a_heading() {
    let mut bad = Vec::new();
    for name in ["top", "source"] {
        let mut h = reading(&format!("cx4{name}"), &format!("# Source\n\n{0}OUTERWORD[^{name}] x\n\n{0}[^{name}]: outer note\n", fill()));
        scroll_to(&mut h, "OUTERWORD");
        follow(&mut h, "1");
        if !seen_on_page(&h, "outer note") {
            bad.push(format!("[^{name}] leads to {:?}", page_words(&h).first()));
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
#[test]
fn cx4_a_footnote_with_a_percent_sign() {
    let mut h = reading("cx4p", &format!("# Source\n\n{0}OUTERWORD[^50%25] x\n\n{0}[^50%25]: outer note\n", fill()));
    scroll_to(&mut h, "OUTERWORD");
    follow(&mut h, "1");
    assert!(seen_on_page(&h, "outer note"), "leads nowhere");
}
/// In the list of shortcuts, at the button for “Sort Lines Ascending”.
fn at_a_shortcut(folder: &str) -> H {
    let mut h = win(vec![file(folder, "a.txt", "b\na\n")], 1000.0, 700.0);
    settings_at(&mut h, "Shortcuts");
    let f = h.ctx.read_response(egui::Id::unique("shortcut-filter")).unwrap().rect.center();
    click(&mut h, f);
    typ(&mut h, "Sort Lines Asc");
    assert!(tab_to(&mut h, Role::Button, "Keys for Sort"), "test setup");
    key(&mut h, N, Key::Enter);
    assert!(sees(&h, "Press the keys…"), "test setup");
    h
}
#[test]
fn cx5_escape_while_keys_are_waited_for() {
    let mut h = at_a_shortcut("cx5a");
    key(&mut h, N, Key::Escape);
    assert!(h.state().settings_win.is_some() && !sees(&h, "Press the keys…"), "test setup");
    assert!(focused(&h).name.starts_with("Keys for Sort"), "after Escape the keyboard is nowhere ({:?}); Tab begins at the top of the window again", focused(&h).name);
}
#[test]
fn cx5_guard_giving_keys() {
    let mut h = at_a_shortcut("cx5b");
    key(&mut h, CS, Key::F9);
    assert_eq!(Cmd::SortAsc.shortcuts().len(), 1);
    assert!(focused(&h).name.starts_with("Keys for Sort"), "{:?}", focused(&h).name);
    key(&mut h, N, Key::Escape);
    assert!(h.state().settings_win.is_none());
    assert_eq!(text(&h), "b\na\n");
}
/// The buttons at the bottom of the settings can be seen where there is room for them.
#[test]
fn cx6_the_bottom_of_the_settings() {
    let mut bad = Vec::new();
    for high in [600.0, 700.0, 1080.0] {
        let mut h = win(vec![file("cx6", "a.txt", "x\n")], 1000.0, high);
        key(&mut h, C, Key::Comma);
        h.run_steps(60);
        assert!(sees(&h, "Appearance"), "test setup");
        for b in ["Close", "Open Settings File"] {
            if !painted(&h).iter().any(|p| p.0 == b) {
                bad.push(format!("“{b}” in a window {high} high"));
            }
        }
    }
    assert!(bad.is_empty(), "not on the screen when the settings open: {bad:?}");
}
/// In a low window one can scroll to them.
#[test]
fn cx6_guard_a_low_window() {
    let mut h = win(vec![file("cx6b", "a.txt", "x\n")], 1000.0, 260.0);
    key(&mut h, C, Key::Comma);
    h.run_steps(60);
    let at = painted(&h).into_iter().find(|p| p.0 == "Appearance").expect("test setup").1.center();
    for _ in 0..20 {
        wheel(&mut h, at, -60.0);
    }
    assert!(painted(&h).iter().any(|p| p.0 == "Close"));
    click_on(&mut h, "Close");
    assert!(h.state().settings_win.is_none());
}
