//! Proofs for round 14, letter c, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; cx are found while proving.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, file, open, settle};
use super::ui_tests::{press, text};
use super::*;
use std::collections::HashMap;
use egui::accesskit::Role;
use egui_kittest::kittest::{By, NodeT, Queryable};

const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);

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

/// All the words on the page, from top to bottom.
fn page_words(h: &H) -> Vec<String> {
    let mut v: Vec<_> = painted(h).into_iter().filter(|p| p.1.top() > 105.0 && p.1.top() < window(h).bottom() - 40.0).collect();
    v.sort_by(|a, b| (a.1.top() as i32, a.1.left() as i32).cmp(&(b.1.top() as i32, b.1.left() as i32)));
    v.into_iter().map(|p| p.0.replace(crate::mdmedia::is_box, "")).collect()
}
fn on_page(h: &H, s: &str) -> bool {
    page_words(h).iter().any(|t| t.contains(s))
}
fn said(h: &H) -> String {
    h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default()
}
fn fill() -> String {
    (0..60).map(|i| format!("para {i}\n\n")).collect()
}
fn dir(p: &std::path::Path) -> PathBuf {
    p.parent().unwrap().to_path_buf()
}
fn put(p: PathBuf, t: &str) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, t).unwrap();
}
fn follow(h: &mut H, name: &str) {
    let l = items(h).into_iter().find(|i| i.role == Role::Link && i.name.contains(name) && i.rect.top() > 105.0 && inside(h, i.rect)).unwrap_or_else(|| panic!("test setup: no link {name:?} among {:?}", page_words(h)));
    click(h, l.rect.center());
    both_rest(h);
}

const TEXT: &str = "# Title\n\nsome words on the page here\n\nmore of it\n";
fn page_of(folder: &str, mode: Mode, t: &str) -> H {
    let mut h = win(vec![file(folder, "a.md", t)], 1100.0, 700.0);
    if mode == Mode::Page { key(&mut h, C, Key::E) } else { key(&mut h, CS, Key::E) }
    both_rest(&mut h);
    h
}
/// Drags over a line of the page, from this many points right of its start to that many in the other.
fn mark(h: &mut H, from: (&str, f32), to: (&str, f32)) {
    let at = |h: &H, w: &str| items(h).into_iter().find(|i| i.role == Role::Label && i.name == w).unwrap_or_else(|| panic!("test setup: no line {w:?}")).rect.left_center();
    let (a, b) = (at(h, from.0) + vec2(from.1, 0.0), at(h, to.0) + vec2(to.1, 0.0));
    h.run_steps(40);
    mouse(h, a, None);
    mouse(h, a, Some((egui::PointerButton::Primary, true)));
    for i in 1..=6 {
        mouse(h, a + (b - a) * (i as f32 / 6.0), None);
    }
    mouse(h, b, Some((egui::PointerButton::Primary, false)));
    h.run_steps(3);
}
/// A click. As the real window does, a wish to copy or cut comes back as an event in the next frame.
fn click_and_copy(h: &mut H, p: egui::Pos2) -> Option<String> {
    let mut last = None;
    h.run_steps(40);
    mouse(h, p, None);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: N });
        for _ in 0..5 {
            h.run_steps(1);
            let out = h.output();
            let asked = |w: egui::ViewportCommand| out.viewport_output.values().any(|v| v.commands.contains(&w));
            let next = if asked(egui::ViewportCommand::RequestCopy) { Some(egui::Event::Copy) } else if asked(egui::ViewportCommand::RequestCut) { Some(egui::Event::Cut) } else { None };
            for c in &out.platform_output.commands {
                if let egui::OutputCommand::CopyText(t) = c {
                    last = Some(t.clone());
                }
            }
            if let Some(e) = next {
                h.event(e);
            }
        }
    }
    last
}
#[derive(Clone, Copy, Debug)]
enum Way {
    PageMenu,
    Toolbar,
    EditMenu,
}
fn copy_by(h: &mut H, way: Way, on: egui::Pos2) -> Option<String> {
    let p = match way {
        Way::Toolbar => items(h).into_iter().find(|i| i.role == Role::Button && i.name == "Copy" && i.rect.top() < 70.0).expect("test setup: no button").rect.center(),
        Way::EditMenu => {
            let e = items(h).into_iter().find(|i| i.name == "Edit" && i.rect.top() < 30.0).expect("test setup: no menu").rect.center();
            click(h, e);
            in_menu(h, "Copy").expect("test setup: not in the menu").rect.center()
        }
        Way::PageMenu => {
            click_with(h, on, egui::PointerButton::Secondary);
            in_menu(h, "Copy").expect("test setup: not in the menu").rect.center()
        }
    };
    click_and_copy(h, p)
}
fn line_at(h: &H, w: &str) -> egui::Rect {
    items(h).into_iter().find(|i| i.role == Role::Label && i.name == w).expect("test setup").rect
}
fn copies(folder: &str, mode: Mode) {
    let mut bad = Vec::new();
    for way in [Way::PageMenu, Way::Toolbar, Way::EditMenu] {
        let mut h = page_of(&format!("{folder}{way:?}"), mode, TEXT);
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        let on = line_at(&h, WORDS).left_center() + vec2(40.0, 0.0);
        let got = copy_by(&mut h, way, on);
        if got.as_deref() != Some("some words") {
            bad.push(format!("{way:?}: {got:?}"));
        }
    }
    assert!(bad.is_empty(), "“some words” is marked on the page, and Copy puts this on the clipboard: {bad:?}");
}

/// a.md shows sub/b.md; the link in b.md is followed on the page of a.md.
fn embedded(folder: &str, sub: &str, link: &str, more: &[(&str, &str)]) -> H {
    let a = file(folder, "a.md", format!("# Main\n\n![[{sub}b]]\n\n{}# Part\n\npart of the page\n\n{}", fill(), fill()));
    let d = dir(&a);
    std::fs::create_dir_all(d.join(".obsidian")).unwrap();
    put(d.join(format!("{sub}b.md")), &format!("bee {link} end\n\n{}# Part\n\npart of b\n\n{}", fill(), fill()));
    for (n, t) in more {
        put(d.join(n), t);
    }
    let mut h = win(vec![a], 900.0, 700.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    h
}

/// a.md on one side, two/b.md on the other, where one is.
fn two_folders(folder: &str, mode: Mode, body: &str) -> H {
    let a = file(folder, "a.md", format!("# A\n\n{body}"));
    let d = dir(&a);
    put(d.join("c.md"), "c beside a\n");
    put(d.join("two/b.md"), &format!("# B\n\n{body}"));
    put(d.join("two/c.md"), "c beside b\n");
    let mut h = win(vec![a, d.join("two/b.md")], 1800.0, 700.0);
    for d in &mut h.state_mut().docs {
        d.md_reading = mode == Mode::Page;
        d.md_split = mode == Mode::Beside;
    }
    let id = h.state().docs[0].id;
    h.state_mut().active = 1;
    h.state_mut().open_pane(Some(id));
    both_rest(&mut h);
    assert_eq!(h.state().doc().title(), "b.md", "test setup");
    h
}
/// Tab, until this has the keyboard on the page between these.
fn tab_into(h: &mut H, x: (f32, f32), role: Role, name: &str) {
    for _ in 0..200 {
        let f = focused(h);
        if f.role == role && f.name.contains(name) && f.rect.left() > x.0 && f.rect.left() < x.1 {
            return;
        }
        press(h, N, Key::Tab);
        h.run_steps(3);
    }
    panic!("test setup: the keyboard does not come to “{name}” between {x:?}");
}
/// Where the page of this file is, from its name above it.
fn side_of(h: &H, name: &str) -> (f32, f32) {
    let r = painted(h).into_iter().find(|p| p.0.trim_end_matches(" •") == name && p.1.top() > 105.0 && p.1.top() < 130.0).unwrap_or_else(|| panic!("no side shows {name}: {:?}", painted(h))).1;
    if r.left() < 890.0 { (0.0, 900.0) } else { (900.0, 1800.0) }
}

/// Settings with the keyboard on “Font of the text”, and sixty fonts on the computer.
fn at_fonts(folder: &str, high: f32) -> H {
    use std::os::unix::fs::PermissionsExt;
    let mut h = win(vec![file(folder, "a.txt", "x\n")], 1000.0, high);
    let bin = std::env::temp_dir().join(format!("shirusu-ui-test-{}/bin/fc-list", std::process::id()));
    std::fs::write(&bin, "#!/bin/sh\nfor i in 10 11 12 13 14 15 16 17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32 33 34 35 36 37 38 39; do printf 'Zfont %s\\t100\\t/x/%s.ttf\\n' $i $i; done\n").unwrap();
    std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
    key(&mut h, C, Key::Comma);
    h.run_steps(60);
    assert!(tab_to(&mut h, Role::ComboBox, ""), "test setup");
    h.run_steps(40);
    h
}
/// What is drawn of it, and not cut off.
fn seen_whole(h: &H, r: egui::Rect, name: &str) -> bool {
    let w = window(h);
    shapes(h).iter().any(|(s, clip)| matches!(s, egui::Shape::Text(t) if t.galley.text() == name && r.contains(t.visual_bounding_rect().center()) && clip.intersect(w).expand(1.0).contains_rect(t.visual_bounding_rect())))
}

/// What the page of a.md shows of `![[b#^name]]`, and where a link to it leads.
fn block(folder: &str, b: &str, name: &str) -> (Vec<String>, Vec<String>) {
    let p = file(folder, "a.md", format!("[go](b.md#^{name})\n\n![[b#^{name}]]\n\nend\n"));
    put(dir(&p).join("b.md"), &format!("{}{b}\n\n{}", fill(), fill()));
    let mut h = win(vec![p], 900.0, 700.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    let shown = page_words(&h);
    follow(&mut h, "go");
    assert_eq!(h.state().doc().title(), "b.md", "test setup");
    (shown, page_words(&h))
}
/// The name, the text, what must be in the embed, and what not.
fn blocks(folder: &str, all: &[(&str, &str, &[&str], &[&str])]) {
    let mut bad = Vec::new();
    for (i, (t, what, with, without)) in all.iter().enumerate() {
        let (shown, there) = block(&format!("{folder}{i}"), t, "abc");
        let has = |v: &[String], w: &str| v.iter().any(|s| s.contains(w));
        for w in *with {
            if !has(&shown, w) {
                bad.push(format!("{what}: ![[b#^abc]] does not show “{w}”"));
            }
        }
        for w in *without {
            if has(&shown, w) {
                bad.push(format!("{what}: ![[b#^abc]] shows “{w}” as well"));
            }
        }
        // At the top of the window, not just somewhere in it.
        if !there.iter().take(6).any(|s| s.contains(with[0])) {
            bad.push(format!("{what}: the link leads to {:?}", &there[..there.len().min(2)]));
        }
        if has(&there, "^abc") {
            bad.push(format!("{what}: “^abc” is shown on the page of b.md"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

const NOTES: &str = "# One\n\nfirst[^1]\n\n# Two\n\nsecond[^b] and ^[inline note]\n\n# Three\n\nlast part\n\nnamed[^1] ^abc\n\n# Four\n\nfourth[^c]\n\n[^1]: note one\n[^b]: note two\n[^c]: note three, see[^1]\n";
fn part_of(folder: &str, part: &str) -> H {
    let p = file(folder, "a.md", format!("# Main\n\n![[b{part}]]\n\nend\n"));
    put(dir(&p).join("b.md"), NOTES);
    let mut h = win(vec![p], 900.0, 900.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    h
}
fn footnotes_shown(h: &H) -> Vec<String> {
    page_words(h).into_iter().map(|w| crate::mdview::plain(w.trim())).filter(|w| w.contains("note ") || w.starts_with("inline")).map(|w| w.trim().to_string()).collect()
}

/// The left edge of the first text with these letters.
fn left_of(h: &H, s: &str) -> Option<f32> {
    painted(h).into_iter().find(|p| p.0.trim() == s && p.1.top() > 105.0).map(|p| p.1.left())
}
fn in_columns(h: &H, columns: &[&[&str]]) -> Vec<String> {
    let mut bad = Vec::new();
    for c in columns {
        let at: Vec<Option<f32>> = c.iter().map(|s| left_of(h, s)).collect();
        if at.iter().any(|x| x.is_none() || (x.unwrap() - at[0].unwrap_or(0.0)).abs() > 4.0) {
            bad.push(format!("{c:?} belong into one column, they are at {at:?}"));
        }
    }
    bad
}

fn struck(h: &H) -> Vec<String> {
    shapes(h)
        .into_iter()
        .filter_map(|(s, _)| if let egui::Shape::Text(t) = s { Some(t) } else { None })
        .filter(|t| t.pos.y > 105.0)
        .flat_map(|t| t.galley.job.sections.iter().filter(|s| s.format.strikethrough != Stroke::NONE).map(|s| t.galley.job.text[s.byte_range.start.0..s.byte_range.end.0].to_string()).collect::<Vec<_>>())
        .collect()
}
/// The text, how it should read, and what should be struck through.
fn reads(folder: &str, all: &[(&str, &str, &[&str])]) -> Vec<String> {
    let mut bad = Vec::new();
    for (i, (t, want, lines)) in all.iter().enumerate() {
        let h = page_of(&format!("{folder}{i}"), Mode::Page, &format!("{t}\n"));
        let seen = page_words(&h).into_iter().next().unwrap_or_default();
        if seen != *want || struck(&h) != *lines {
            bad.push(format!("{t:?} is shown as {seen:?}, struck through {:?}; not {want:?} and {lines:?}", struck(&h)));
        }
    }
    bad
}

/// How often each of these is found, with the part closed and open.
fn both_ways(folder: &str, body: &str, words: &[&str]) -> Vec<(usize, usize)> {
    let count = |open: bool| {
        let f = format!("{folder}{open}");
        let p = file(&f, "b.md", "embedded text[^1]\n\n[^1]: footword\n");
        put(dir(&p).join("p.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"40\" height=\"10\"><rect width=\"40\" height=\"10\"/></svg>");
        let mut h = page_of(&f, Mode::Page, &format!("start\n\n<details{}><summary>Head</summary>\n\n{body}\n\n</details>\n", if open { " open" } else { "" }));
        settle(&mut h, 1500);
        key(&mut h, C, Key::F);
        words
            .iter()
            .map(|w| {
                key(&mut h, C, Key::A);
                typ(&mut h, w);
                at_rest(&mut h);
                let m = h.state().md_preview.matches();
                assert!(m.2, "test setup: not all was counted");
                m.1
            })
            .collect::<Vec<_>>()
    };
    count(false).into_iter().zip(count(true)).collect()
}
fn count_alike(folder: &str, all: &[(&str, &str)]) {
    let body: String = all.iter().map(|a| format!("{}\n\n", a.0)).collect();
    let words: Vec<&str> = all.iter().map(|a| a.1).collect();
    let bad: Vec<String> = both_ways(folder, &body, &words).into_iter().zip(all).filter(|(n, _)| n.0 != n.1).map(|(n, (t, w))| format!("“{w}” of {t:?}: closed {}, open {}", n.0, n.1)).collect();
    assert!(bad.is_empty(), "found in a closed part and not when it is open, or the other way round: {bad:#?}");
}

fn many_tabs(folder: &str) -> H {
    let mut files: Vec<_> = (0..24).map(|i| file(folder, &format!("name{i:02}.txt"), "x\n")).collect();
    files.push(file(folder, "page.md", "words only\n"));
    let mut h = win(files, 900.0, 600.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    h
}
fn is_tab(i: &Item) -> bool {
    i.role == Role::Button && i.rect.top() < 110.0 && (i.name.starts_with("name") || i.name.starts_with("Close name"))
}

/// The numbers at the end of the page, from top to bottom, with their words.
fn notes_at_the_end(folder: &str, t: &str) -> Vec<String> {
    let h = page_of(folder, Mode::Page, t);
    let all: Vec<_> = painted(&h).into_iter().filter(|p| p.1.top() > 105.0 && p.1.top() < 640.0).collect();
    let mut out: Vec<(f32, String)> = Vec::new();
    for (n, r) in all.iter().filter(|p| p.0.strip_suffix('.').is_some_and(|n| n.parse::<u32>().is_ok())) {
        let words = all.iter().filter(|p| p.1.left() > r.right() && (p.1.center().y - r.center().y).abs() < 10.0).map(|p| crate::mdview::plain(p.0.trim())).collect::<Vec<_>>().join(" ");
        out.push((r.top(), format!("{n} {}", words.trim())));
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|o| o.1).collect()
}

fn numbers(folder: &str, t: &str) -> Vec<String> {
    let h = page_of(folder, Mode::Page, t);
    page_words(&h).into_iter().filter(|w| w.ends_with('.') && w.len() < 9).collect()
}

/// How wide the words of the page are on the screen, in pixels.
fn page_pixels(h: &H) -> f32 {
    shapes(h).into_iter().find_map(|(s, _)| if let egui::Shape::Text(t) = s { (t.galley.text() == WORDS).then(|| t.galley.size().x) } else { None }).expect("test setup: no words") * h.ctx.pixels_per_point()
}

/// A press of a key or button, frame by frame; a wish to copy or cut comes back as in the real window.
fn sent(h: &mut H, e: egui::Event) -> Vec<String> {
    let mut all = Vec::new();
    h.event(e);
    for _ in 0..6 {
        h.run_steps(1);
        let out = h.output();
        let asked = |w: egui::ViewportCommand| out.viewport_output.values().any(|v| v.commands.contains(&w));
        let next = if asked(egui::ViewportCommand::RequestCopy) { Some(egui::Event::Copy) } else if asked(egui::ViewportCommand::RequestCut) { Some(egui::Event::Cut) } else { None };
        for c in &out.platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                all.push(t.clone());
            }
        }
        if let Some(e) = next {
            h.event(e);
        }
    }
    all
}
/// What is on the clipboard after this.
fn clip(h: &mut H, e: egui::Event) -> Option<String> {
    sent(h, e).pop()
}
fn from_menu(h: &mut H, menu: &str, item: &str) -> Option<String> {
    let m = items(h).into_iter().find(|i| i.name == menu && i.rect.top() < 30.0).expect("test setup: no menu").rect.center();
    click(h, m);
    let i = in_menu(h, item).expect("test setup: not in the menu").rect.center();
    click_and_copy(h, i)
}
/// Whether something is drawn for each of these characters, and how wide it is in letters.
fn ink(h: &mut H, c: char) -> Vec<(u32, f32)> {
    let w = window(h);
    let mut places = Vec::new();
    for (s, clip) in shapes(h) {
        let egui::Shape::Text(t) = s else { continue };
        for row in &t.galley.rows {
            for g in row.glyphs.iter().filter(|g| g.chr == c) {
                let at = t.pos + row.pos.to_vec2();
                let r = egui::Rect::from_min_size(pos2(at.x + g.pos.x, at.y), vec2(g.advance_width.max(8.0), row.size.y));
                places.push((r.intersect(clip).intersect(w), g.advance_width / row.size.y));
            }
        }
    }
    let k = h.ctx.pixels_per_point();
    let img = h.render().expect("render");
    places
        .into_iter()
        .filter(|p| p.0.is_positive())
        .map(|(r, wide)| {
            let r = r * k;
            let mut px: Vec<[u8; 4]> = Vec::new();
            for y in r.top() as u32..(r.bottom() as u32).min(img.height()) {
                for x in r.left() as u32..(r.right() as u32).min(img.width()) {
                    px.push(img.get_pixel(x, y).0);
                }
            }
            let mut n: HashMap<[u8; 4], u32> = HashMap::new();
            px.iter().for_each(|p| *n.entry(*p).or_default() += 1);
            // All that is not the ground.
            (px.len() as u32 - n.values().max().copied().unwrap_or(0), wide)
        })
        .collect()
}

// 1: icons of the Nerd Fonts

const ICONS: [char; 5] = ['\u{f0001}', '\u{f0954}', '\u{f05a9}', '\u{f1af0}', '\u{f015}'];
#[test]
fn c1_cut_and_paste_in_the_text() {
    let mut bad = Vec::new();
    for c in ICONS {
        let t = format!("clock = {c} end\nnext\n");
        let mut h = win(vec![file(&format!("c14a{:x}", c as u32), "bar.conf", &t)], 900.0, 400.0);
        click(&mut h, pos2(300.0, 300.0));
        h.state_mut().doc_mut().select(0, 13);
        h.run_steps(3);
        let copied = clip(&mut h, egui::Event::Copy).unwrap_or_default();
        let cut = clip(&mut h, egui::Event::Cut).unwrap_or_default();
        h.event(egui::Event::Paste(cut));
        h.run_steps(5);
        if copied != format!("clock = {c} end") || text(&h) != t {
            bad.push(format!("U+{:X}: copied {copied:?}, after cutting and pasting the text is {:?}", c as u32, text(&h)));
        }
    }
    assert!(bad.is_empty(), "a line with an icon, copied, cut and pasted back at the same place: {bad:#?}");
}
/// All other ways to the clipboard.
#[test]
fn c1_copied_from_fields_and_names() {
    let mut bad = Vec::new();
    let c = '\u{f0954}';
    let mut h = win(vec![file("c14b", &format!("my {c} notes.md"), format!("say `x` {c}\n\n```\ncode {c} here\n```\n"))], 900.0, 500.0);
    for (cmd, want) in [(Cmd::CopyName, format!("my {c} notes.md")), (Cmd::CopyPath, format!("/c14b/my {c} notes.md"))] {
        h.state_mut().actions.push(Action::Cmd(cmd));
        let got = sent(&mut h, egui::Event::PointerMoved(pos2(400.0, 300.0))).pop().unwrap_or_default();
        if !got.ends_with(&want) {
            bad.push(format!("{cmd:?}: {got:?}"));
        }
    }
    key(&mut h, C, Key::F);
    typ(&mut h, &format!("a{c}b"));
    key(&mut h, C, Key::A);
    let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
    if got != format!("a{c}b") {
        bad.push(format!("Ctrl+C in the find field: {got:?}"));
    }
    let got = clip(&mut h, egui::Event::Cut).unwrap_or_default();
    if got != format!("a{c}b") {
        bad.push(format!("Ctrl+X in the find field: {got:?}"));
    }
    key(&mut h, N, Key::Escape);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    let b = rect_of(&h, "Copy code").center();
    let got = click_and_copy(&mut h, b).unwrap_or_default();
    if got != format!("code {c} here") {
        bad.push(format!("“Copy code” on the page: {got:?}"));
    }
    assert!(bad.is_empty(), "the icon U+F0954 is lost on the way to the clipboard: {bad:#?}");
}
/// Opening any page must not change how other text is drawn.
#[test]
fn c1_icons_in_the_text_after_a_page_was_shown() {
    let mut bad = Vec::new();
    for c in ICONS {
        let n = format!("c14c{:x}", c as u32);
        let mut h = win(vec![file(&n, "a.md", "page\n"), file(&n, &format!("x{c}y.conf"), format!("icon {c} end\n"))], 900.0, 400.0);
        let see = |h: &mut H| ink(h, c).into_iter().map(|i| i.0 > 0).collect::<Vec<_>>();
        let before = see(&mut h);
        assert!(before.len() >= 2 && before.iter().all(|b| *b), "test setup: in the text and in the tab, before a page was open: {before:?}");
        h.state_mut().active = 0;
        h.run_steps(3);
        key(&mut h, C, Key::E);
        both_rest(&mut h);
        h.state_mut().active = 1;
        h.run_steps(10);
        let after = see(&mut h);
        if after.len() < 2 || !after.iter().all(|b| *b) {
            bad.push(format!("U+{:X}: something is drawn for it, in each place where it stands: before {before:?}, after {after:?}", c as u32));
        }
    }
    assert!(bad.is_empty(), "icons in the text and in the name of a tab vanish as soon as a Markdown page was shown once: {bad:#?}");
}
const PLACES: &[(&str, &str)] = &[
    ("words", "one @ two"),
    ("bold", "one **b @ b** two"),
    ("a title", "# one @ two"),
    ("code in a line", "one `c @ c` two"),
    ("a block of code", "```\none @ two\n```"),
    ("a table", "| a |\n|---|\n| one @ two |"),
    ("a list", "- one @ two"),
    ("a link", "[one @ two](b.md)"),
    ("the title of a box", "> [!note] one @ two\n> text"),
    ("the title of a part", "<details><summary>one @ two</summary>\n\nx\n\n</details>"),
    ("the contents", "[TOC]\n\n# one @ two"),
];
#[test]
fn c1_icons_on_the_page() {
    let mut bad = Vec::new();
    // Both the lowest, a middle and the highest of them.
    for c in [ICONS[0], ICONS[1], ICONS[3]] {
        let t: String = PLACES.iter().map(|p| format!("{}\n\n", p.1.replace('@', &c.to_string()))).collect();
        let mut h = win(vec![file(&format!("c14d{:x}", c as u32), "a.md", &t)], 900.0, 1000.0);
        key(&mut h, C, Key::E);
        both_rest(&mut h);
        let got = ink(&mut h, c);
        // The contents have two titles; the tab has none.
        if got.len() < PLACES.len() || got.iter().any(|g| g.0 == 0 || g.1 > 3.0) {
            bad.push(format!("U+{:X}: seen at {} of {} places; (pixels drawn, how wide in heights of the line) {got:?}", c as u32, got.len(), PLACES.len() + 1));
        }
    }
    let names: Vec<_> = PLACES.iter().map(|p| p.0).collect();
    assert!(bad.is_empty(), "icons of the file are not to be seen on its page, in {names:?}: {bad:#?}");
}
#[test]
fn c1_icons_are_found_on_the_page() {
    let c = '\u{f0954}';
    let t: String = PLACES.iter().filter(|p| p.0 != "the contents").map(|p| format!("{}\n\n", p.1.replace('@', &c.to_string()))).collect();
    let mut h = page_of("c14e", Mode::Page, &t);
    let words = needles(&mut h, "two");
    let icons = needles(&mut h, &c.to_string());
    let both = needles(&mut h, &format!("one {c} two"));
    assert!(words == PLACES.len() - 1 && both > 5, "test setup or not found: “two” {words}, “one U+F0954 two” {both}");
    assert_eq!(icons, words, "U+F0954 stands on the page as often as “two”");
}
#[test]
fn c1_icons_copied_from_the_page() {
    let c = '\u{f0954}';
    let mut bad = Vec::new();
    for (i, (what, t)) in PLACES.iter().enumerate().filter(|p| !matches!(p.1.0, "a link" | "the title of a part" | "the contents" | "the title of a box")) {
        let mut h = page_of(&format!("c14f{i}"), Mode::Page, &format!("{}\n", t.replace('@', &c.to_string())));
        let r = painted(&h).into_iter().find(|p| p.1.top() > 105.0 && p.0.contains("one")).expect("test setup").1;
        // Three clicks mark the line.
        h.run_steps(40);
        let p = r.left_center() + vec2(8.0, 0.0);
        mouse(&mut h, p, None);
        for _ in 0..3 {
            mouse(&mut h, p, Some((egui::PointerButton::Primary, true)));
            mouse(&mut h, p, Some((egui::PointerButton::Primary, false)));
        }
        h.run_steps(5);
        let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
        if !got.contains(c) || !got.contains("two") {
            bad.push(format!("{what}: {got:?}"));
        }
    }
    assert!(bad.is_empty(), "copied from the page, the icon U+F0954 is lost: {bad:#?}");
}
#[test]
fn c1_icons_in_the_names_read_out() {
    let c = '\u{f0954}';
    let h = page_of("c14g", Mode::Page, &format!("one {c} two\n\n[link {c} here](b.md)\n\n`code {c} x`\n\n```\nblock {c}\n```\n"));
    let names: Vec<String> = items(&h).into_iter().filter(|i| i.rect.top() > 105.0 && matches!(i.role, Role::Label | Role::Link)).map(|i| i.name).collect();
    let bad: Vec<_> = ["one", "link", "code", "block"].into_iter().filter(|w| !names.iter().any(|n| n.starts_with(w) && n.contains(c))).collect();
    assert!(bad.is_empty() && names.iter().filter(|n| n.contains(c)).count() >= 5, "what a screen reader is told of the page lacks the icon at {bad:?}: {names:?}");
}
/// The signs for the room beside code, pictures and formulas stay unseen.
#[test]
fn c1_guard_no_signs_of_the_page() {
    let t = "take `code` and $x^2$ here\n\n<kbd>Ctrl</kbd>+<kbd>C</kbd> \u{e0b0} \u{f015} end\n";
    let mut h = page_of("c14h", Mode::Page, t);
    settle(&mut h, 1500);
    let (a, b) = (page_line(&h, "take"), page_line(&h, "Ctrl"));
    drag(&mut h, a.left_center() + vec2(1.0, 0.0), b.right_center() - vec2(1.0, 0.0));
    let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(got.starts_with("take code and"), "test setup: {got:?}");
    let own = |s: &str| s.chars().filter(|c| !c.is_ascii()).collect::<String>();
    assert_eq!(own(&got), "\u{e0b0}\u{f015}", "only what the file has is copied: {got:?}");
    let names: String = items(&h).into_iter().filter(|i| i.rect.top() > 105.0 && i.role == Role::Label).map(|i| i.name).collect();
    assert_eq!(own(&names), "\u{e0b0}\u{f015}", "and read out: {names:?}");
    assert_eq!((needles(&mut h, "Ctrl+C"), needles(&mut h, "take code and")), (1, 1), "found on the page");
}
/// Where a line of the page is that begins so.
fn page_line(h: &H, s: &str) -> egui::Rect {
    painted(h).into_iter().find(|p| p.1.top() > 105.0 && p.0.replace(|c: char| c as u32 > 0x2FFFF, "").trim_start().starts_with(s)).unwrap_or_else(|| panic!("test setup: no line {s:?}: {:?}", painted(h))).1
}
fn drag(h: &mut H, a: egui::Pos2, b: egui::Pos2) {
    h.run_steps(40);
    mouse(h, a, None);
    mouse(h, a, Some((egui::PointerButton::Primary, true)));
    for i in 1..=8 {
        mouse(h, a + (b - a) * (i as f32 / 8.0), None);
    }
    mouse(h, b, Some((egui::PointerButton::Primary, false)));
    h.run_steps(3);
}
/// Whatever signs the page uses for itself: not those that others give a meaning to.
/// Apple's SF Symbols are at U+100000, icons of the Nerd Fonts from U+F0001.
#[test]
fn c1_all_private_characters() {
    let own: String = ['\u{e000}', '\u{f8ff}', '\u{f0000}', '\u{f0001}', '\u{f2000}', '\u{ffff0}', '\u{ffffd}', '\u{100000}', '\u{100954}', '\u{103000}', '\u{10fff0}', '\u{10fffd}'].iter().collect();
    let t = format!("a {own} b\n");
    let mut h = page_of("c14i", Mode::Page, &t);
    let words = items(&h).into_iter().find(|i| i.rect.top() > 105.0 && i.role == Role::Label && i.name.starts_with("a ")).map(|i| i.name).unwrap_or_default();
    key(&mut h, C, Key::E);
    h.state_mut().doc_mut().select(0, 0);
    h.run_steps(5);
    let got = clip(&mut h, egui::Event::Cut).unwrap_or_default();
    let show = |s: &str| s.chars().filter(|c| !c.is_ascii()).map(|c| format!("{:X}", c as u32)).collect::<Vec<_>>().join(" ");
    assert_eq!(show(&got), show(&own), "cut out of the text");
    assert_eq!(show(&words), show(&own), "the line on the page");
}

// ------------------------------------------------------------------ 2, 3, 4: what Copy and Cut are for

const OTHER: &str = "# Other\n\nquite another text in this file\n\nmore\n";
fn page_marked(h: &H) -> bool {
    matches!(&h.state().last, super::Last::Page { marks, .. } if !marks.is_empty())
}
/// a.md, where one is, and z.md with "# Other" selected in its text.
fn two_tabs(folder: &str, mode: Mode) -> H {
    let mut h = win(vec![file(folder, "a.md", TEXT), file(folder, "z.md", OTHER)], 1100.0, 700.0);
    for d in &mut h.state_mut().docs {
        d.md_reading = mode == Mode::Page;
        d.md_split = mode == Mode::Beside;
    }
    h.state_mut().docs[1].select(0, 7);
    h.state_mut().active = 0;
    both_rest(&mut h);
    h
}
fn go_on(h: &mut H, how: &str) {
    match how {
        "a click on its tab" => {
            let p = begins(h, "z.md").unwrap().rect.left_center() + vec2(20.0, 0.0);
            click(h, p);
        }
        "Ctrl+Tab" => key(h, C, Key::Tab),
        "Ctrl+W" => key(h, C, Key::W),
        "the list of commands" => {
            key(h, CS, Key::P);
            typ(h, "z.md");
            key(h, N, Key::Enter);
        }
        _ => {
            let p = h.state().docs[1].path.clone().unwrap();
            h.state_mut().open_paths(vec![p]);
        }
    }
    h.run_steps(20);
    assert_eq!(h.state().doc().title(), "z.md", "test setup, {how}");
}
const WAYS: [&str; 5] = ["a click on its tab", "Ctrl+Tab", "Ctrl+W", "the list of commands", "opened from outside"];
#[test]
fn c2_marks_end_with_the_file_in_the_reading_view() {
    let mut bad = Vec::new();
    for (i, how) in WAYS.iter().enumerate() {
        let mut h = two_tabs(&format!("c14j{i}"), Mode::Page);
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        assert!(page_marked(&h), "test setup");
        go_on(&mut h, how);
        let got = clip(&mut h, egui::Event::Copy);
        if got.as_deref().is_some_and(|g| g != "some words") || page_marked(&h) {
            bad.push(format!("by {how}: marked {}, copied {got:?}", page_marked(&h)));
        }
    }
    assert!(bad.is_empty(), "words were marked on the page of a.md; now z.md is shown, where nobody marked anything: {bad:#?}");
}
#[test]
fn c2_marks_end_with_the_file_beside_the_text() {
    let mut bad = Vec::new();
    for (i, how) in WAYS.iter().enumerate() {
        let mut h = two_tabs(&format!("c14k{i}"), Mode::Beside);
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        go_on(&mut h, how);
        let copied = clip(&mut h, egui::Event::Copy);
        let cut = clip(&mut h, egui::Event::Cut);
        if copied.as_deref() != Some("# Other") || cut.as_deref() != Some("# Other") || text(&h) != OTHER[7..] {
            bad.push(format!("by {how}: Ctrl+C {copied:?}, Ctrl+X {cut:?}, then the text begins {:?}", text(&h).chars().take(12).collect::<String>()));
        }
    }
    assert!(bad.is_empty(), "words were marked on the page of a.md; now z.md is shown, with “# Other” selected in its text: {bad:#?}");
}
/// The block with the marks is another one after the text has changed.
#[test]
fn c2_marks_do_not_move_to_other_words() {
    let mut h = page_of("c14l", Mode::Beside, TEXT);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    for _ in 0..2 {
        h.state_mut().actions.push(Action::Cmd(Cmd::DeleteLine));
        h.run_steps(5);
    }
    both_rest(&mut h);
    assert!(text(&h).starts_with(WORDS), "test setup: {:?}", text(&h));
    let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(got == "some words" || got.starts_with(WORDS), "two lines above were deleted; the words marked were “some words”, the text cursor is in the line “{WORDS}”, copied is {got:?}");
}

/// Words were marked on the page, then something is selected in the text by a command.
#[test]
fn c3_what_a_command_selects_is_copied() {
    let mut bad = Vec::new();
    let mut h = page_of("c14m", Mode::Beside, TEXT);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    from_menu(&mut h, "Edit", "Select All");
    let got = from_menu(&mut h, "Edit", "Copy");
    if got.as_deref() != Some(TEXT) {
        bad.push(format!("Select All and Copy in the menu Edit: {got:?}"));
    }
    let mut h = page_of("c14n", Mode::Beside, TEXT);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    from_menu(&mut h, "Edit", "Select All");
    let got = from_menu(&mut h, "Edit", "Cut");
    if got.as_deref() != Some(TEXT) || !text(&h).is_empty() {
        bad.push(format!("Select All and Cut in the menu Edit: {got:?}, left {:?}", text(&h)));
    }
    // The next match is selected in the text.
    let mut h = page_of("c14o", Mode::Beside, TEXT);
    h.state_mut().search.query.text = "more".into();
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    h.state_mut().actions.push(Action::Cmd(Cmd::FindNext));
    h.run_steps(5);
    assert_eq!(h.state().doc().selected_text(), "more", "test setup");
    let got = clip(&mut h, egui::Event::Copy);
    if got.as_deref() != Some("more") {
        bad.push(format!("Find Next, then Ctrl+C: {got:?}"));
    }
    assert!(bad.is_empty(), "the whole text or a match was selected last: {bad:#?}");
}
#[test]
fn c3_the_right_button_in_the_text() {
    let mut bad = Vec::new();
    for (i, item) in ["Copy", "Cut"].iter().enumerate() {
        let mut h = page_of(&format!("c14p{i}"), Mode::Beside, TEXT);
        click(&mut h, pos2(200.0, 500.0));
        h.state_mut().doc_mut().select(0, 7);
        h.run_steps(3);
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        click_with(&mut h, pos2(80.0, 125.0), egui::PointerButton::Secondary);
        assert_eq!(h.state().doc().selection(), (0, 7), "test setup");
        let at = in_menu(&h, item).expect("test setup: no menu").rect.center();
        let got = click_and_copy(&mut h, at);
        let left = if *item == "Cut" { &TEXT[7..] } else { TEXT };
        if got.as_deref() != Some("# Title") || text(&h) != left {
            bad.push(format!("{item}: {got:?}, the text is {:?}", text(&h)));
        }
    }
    assert!(bad.is_empty(), "right button on “# Title”, which is selected in the text: {bad:#?}");
}
/// The find field has the keyboard and its word selected.
#[test]
fn c3_a_field_with_the_keyboard() {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        let mut h = page_of(&format!("c14q{mode:?}"), mode, TEXT);
        key(&mut h, C, Key::F);
        key(&mut h, C, Key::A);
        typ(&mut h, "needle");
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        assert!(page_marked(&h), "test setup");
        let r = items(&h).into_iter().find(|i| i.role == Role::TextInput && i.name.contains("needle")).or_else(|| items(&h).into_iter().find(|i| i.role != Role::Label && i.name == "needle")).unwrap_or_else(|| panic!("test setup: no field: {:?}", items(&h).iter().map(|i| (i.role, &i.name)).collect::<Vec<_>>())).rect;
        let p = r.left_center() + vec2(12.0, 0.0);
        // Two clicks select the word in it.
        h.run_steps(40);
        mouse(&mut h, p, None);
        for _ in 0..2 {
            mouse(&mut h, p, Some((egui::PointerButton::Primary, true)));
            mouse(&mut h, p, Some((egui::PointerButton::Primary, false)));
        }
        h.run_steps(5);
        let got = clip(&mut h, egui::Event::Copy);
        if got.as_deref() != Some("needle") {
            bad.push(format!("{mode:?}: {got:?}"));
        }
    }
    assert!(bad.is_empty(), "the word “needle” was selected last, in the find field: {bad:#?}");
}
/// The other way round: first the field, then words on the page. Its text stays.
#[test]
fn c3_marked_on_the_page_after_a_field() {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        let mut h = page_of(&format!("c14z{mode:?}"), mode, TEXT);
        key(&mut h, C, Key::F);
        key(&mut h, C, Key::A);
        typ(&mut h, "needle");
        key(&mut h, C, Key::A);
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        let copied = clip(&mut h, egui::Event::Copy);
        let cut = clip(&mut h, egui::Event::Cut);
        let word = h.state().search.query.text.clone();
        if copied.as_deref() != Some("some words") || cut.as_deref() != Some("some words") || word != "needle" || text(&h) != TEXT {
            bad.push(format!("{mode:?}: Ctrl+C {copied:?}, Ctrl+X {cut:?}, in the find field is now {word:?}"));
        }
    }
    assert!(bad.is_empty(), "“some words” was marked last, on the page: {bad:#?}");
}
/// What was marked last is copied, also on the page.
#[test]
fn c3_guard_marked_on_the_page_last() {
    let mut h = page_of("c14r", Mode::Beside, TEXT);
    click(&mut h, pos2(200.0, 500.0));
    h.state_mut().doc_mut().select(0, 7);
    h.run_steps(3);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    // Turning the wheel over the text or resting there changes nothing.
    wheel(&mut h, pos2(200.0, 300.0), -5.0);
    assert_eq!(from_menu(&mut h, "Edit", "Copy").as_deref(), Some("some words"));
    assert_eq!(from_menu(&mut h, "Edit", "Cut").as_deref(), Some("some words"));
    assert_eq!(clip(&mut h, egui::Event::Copy).as_deref(), Some("some words"));
    assert_eq!(text(&h), TEXT);
    // The keyboard in the text ends it.
    key(&mut h, C, Key::A);
    assert_eq!(clip(&mut h, egui::Event::Copy).as_deref(), Some(TEXT));
}

fn long(folder: &str, mode: Mode) -> (H, String) {
    let t = format!("{TEXT}\n{}{}", fill(), fill());
    (page_of(folder, mode, &t), t)
}
fn scroll_page(h: &mut H, mode: Mode, y: f32, n: usize) {
    let x = if mode == Mode::Page { 400.0 } else { window(h).right() - 200.0 };
    for _ in 0..n {
        wheel(h, pos2(x, 400.0), y);
    }
    h.run_steps(30);
}
#[test]
fn c4_cut_does_not_touch_the_text() {
    let mut bad = Vec::new();
    for by_menu in [false, true] {
        let (mut h, t) = long(&format!("c14s{by_menu}"), Mode::Beside);
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        scroll_page(&mut h, Mode::Beside, -100.0, 12);
        assert!(!on_page(&h, WORDS), "test setup");
        let got = if by_menu { from_menu(&mut h, "Edit", "Cut") } else { clip(&mut h, egui::Event::Cut) };
        if text(&h) != t || got.as_deref() == Some("# Title\n") {
            bad.push(format!("by the menu {by_menu}: clipboard {got:?}, the text now begins {:?}", text(&h).chars().take(16).collect::<String>()));
        }
    }
    assert!(bad.is_empty(), "words are marked on the page and scrolled out of sight; Cut takes a line out of the text that nobody selected: {bad:#?}");
}
#[test]
fn c4_words_out_of_sight_are_copied() {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        let (mut h, _) = long(&format!("c14t{mode:?}"), mode);
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        scroll_page(&mut h, mode, -100.0, 12);
        assert!(!on_page(&h, WORDS), "test setup");
        let far = clip(&mut h, egui::Event::Copy);
        scroll_page(&mut h, mode, 100.0, 14);
        assert!(on_page(&h, WORDS), "test setup");
        let back = clip(&mut h, egui::Event::Copy);
        if far.as_deref() != Some("some words") || back.as_deref() != Some("some words") {
            bad.push(format!("{mode:?}: out of sight {far:?}, scrolled back {back:?}"));
        }
    }
    assert!(bad.is_empty(), "“some words” is marked on the page, then the page is scrolled, then Ctrl+C: {bad:#?}");
}
/// Dragging while the wheel is turned: more than fits into the window.
#[test]
fn c4_marking_more_than_the_window() {
    let (mut h, _) = long("c14u", Mode::Page);
    let a = page_line(&h, WORDS).left_center() + vec2(2.0, 0.0);
    h.run_steps(40);
    mouse(&mut h, a, None);
    mouse(&mut h, a, Some((egui::PointerButton::Primary, true)));
    mouse(&mut h, pos2(300.0, 400.0), None);
    scroll_page(&mut h, Mode::Page, -100.0, 12);
    let last = painted(&h).into_iter().filter(|p| p.0.starts_with("para ") && p.1.top() > 350.0).min_by(|a, b| a.1.top().total_cmp(&b.1.top())).expect("test setup");
    let end = last.1.right_center() - vec2(1.0, 0.0);
    mouse(&mut h, end, None);
    mouse(&mut h, end, Some((egui::PointerButton::Primary, false)));
    h.run_steps(5);
    let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(got.starts_with("some words") && got.contains("\n\npara 1\n\npara 2\n\n") && got.ends_with(&last.0), "marked from “some words” to “{}” with the wheel turned while the button was down; copied: {got:?}", last.0);
}
/// Marks out of sight end like others.
#[test]
fn c4_guard_the_text_after_scrolling() {
    let (mut h, t) = long("c14v", Mode::Beside);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    scroll_page(&mut h, Mode::Beside, -100.0, 12);
    click(&mut h, pos2(150.0, 300.0));
    h.state_mut().doc_mut().select(0, 7);
    h.run_steps(3);
    assert_eq!(clip(&mut h, egui::Event::Copy).as_deref(), Some("# Title"));
    assert_eq!(clip(&mut h, egui::Event::Cut).as_deref(), Some("# Title"));
    assert_eq!(text(&h), t[7..]);
    // And with a click on nothing on the page: then nothing is marked.
    let (mut h, _) = long("c14w", Mode::Page);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    scroll_page(&mut h, Mode::Page, -100.0, 12);
    click(&mut h, pos2(20.0, 400.0));
    scroll_page(&mut h, Mode::Page, 100.0, 14);
    assert_eq!((page_marked(&h), clip(&mut h, egui::Event::Copy)), (false, None));
}

// ------------------------------------------------------------------ found while proving

fn by_list(h: &mut H, what: &str) -> Option<String> {
    key(h, CS, Key::P);
    assert!(h.state().palette.is_some(), "test setup");
    typ(h, what);
    let mut all = Vec::new();
    for pressed in [true, false] {
        all.extend(sent(h, egui::Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: N }));
    }
    assert!(h.state().palette.is_none(), "test setup");
    all.pop()
}
/// Copy and Cut chosen in the list of commands.
#[test]
fn cx1_copy_and_cut_in_the_list_of_commands() {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        for what in ["copy", "cut"] {
            let mut h = page_of(&format!("c14x{mode:?}{what}"), mode, TEXT);
            mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
            let got = by_list(&mut h, what);
            if got.as_deref() != Some("some words") || text(&h) != TEXT {
                bad.push(format!("{mode:?}, {what}: clipboard {got:?}, the text begins {:?}", text(&h).chars().take(12).collect::<String>()));
            }
        }
    }
    assert!(bad.is_empty(), "“some words” is marked on the page: {bad:#?}");
}
#[test]
fn cx1_guard_the_list_of_commands_and_the_text() {
    let mut h = page_of("c14y", Mode::Beside, TEXT);
    click(&mut h, pos2(200.0, 500.0));
    h.state_mut().doc_mut().select(0, 7);
    h.run_steps(3);
    assert_eq!(by_list(&mut h, "copy").as_deref(), Some("# Title"));
    // In its field Ctrl+C is for the field.
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    key(&mut h, CS, Key::P);
    typ(&mut h, "zebra");
    key(&mut h, C, Key::A);
    assert_eq!(clip(&mut h, egui::Event::Copy).as_deref(), Some("zebra"));
}

// ------------------------------------------------------------------ 5 to 11

/// The rows of the picture between two texts that have the colour of lines, just left of the second one.
fn lines_between(h: &mut H, words: &[&str]) -> Vec<String> {
    let at: Vec<egui::Rect> = words.iter().map(|w| painted(h).into_iter().find(|p| p.0.trim() == *w && p.1.top() > 105.0).unwrap_or_else(|| panic!("test setup: no {w}")).1).collect();
    let line = h.state().theme.border;
    let k = h.ctx.pixels_per_point();
    let img = h.render().expect("render");
    let near = |a: u8, b: u8| a.abs_diff(b) < 6;
    let mut bad = Vec::new();
    for (i, w) in at.windows(2).enumerate() {
        let x = ((w[1].left() - 4.0) * k) as u32;
        let n = ((w[0].center().y * k) as u32..(w[1].center().y * k) as u32)
            .filter(|&y| {
                let p = img.get_pixel(x, y).0;
                near(p[0], line.r()) && near(p[1], line.g()) && near(p[2], line.b())
            })
            .count();
        if n == 0 {
            bad.push(format!("{} and {}", words[i], words[i + 1]));
        }
    }
    bad
}
#[test]
fn c5_lines_between_the_rows_of_a_table() {
    let mut bad = Vec::new();
    let t = "x\n\n| a | b |\n|---|---|\n| q1 | 2 |\n| q3 | 4 |\n| q5 | 6 |\n| q7 | 8 |\n\n".to_string() + &fill();
    for (colors, size) in [("dark", 14.0), ("light", 14.0), ("dark", 17.0)] {
        let mut h = page_of(&format!("c14A{colors}{size}"), Mode::Page, &t);
        h.state_mut().settings.colors = colors.into();
        h.state_mut().settings.editor.font_size = size;
        both_rest(&mut h);
        for step in 0..4 {
            wheel(&mut h, pos2(400.0, 400.0), if step == 0 { 0.0 } else { -0.25 });
            h.run_steps(30);
            let none = lines_between(&mut h, &["a", "q1", "q3", "q5", "q7"]);
            if !none.is_empty() {
                bad.push(format!("{colors}, text {size}, page at {}: none between {none:?}", h.state().md_preview.offset()));
            }
        }
    }
    // Also below a cell over two rows.
    let mut h = page_of("c14A2", Mode::Page, "<table><tr><td rowspan=2>q1<br><br><br>q2</td><td>r1</td></tr><tr><td>r2</td></tr><tr><td>q3</td><td>r3</td></tr></table>\n");
    bad.extend(lines_between(&mut h, &["r1", "r2", "r3"]));
    assert!(bad.is_empty(), "a table has lines between its columns, but not between its rows: {bad:#?}");
}
/// Where a cell goes over two rows there is no line in it.
#[test]
fn c5_guard_no_line_through_a_tall_cell() {
    let h = page_of("c14B", Mode::Page, "<table><tr><td rowspan=2>q1<br><br><br>q2</td><td>r1</td></tr><tr><td>r2</td></tr><tr><td>q3</td><td>r3</td></tr></table>\n");
    let cell = painted(&h).into_iter().find(|p| p.0.contains("q1")).expect("test setup").1;
    let row = painted(&h).into_iter().find(|p| p.0 == "r2").expect("test setup").1.top();
    let line = h.state().theme.border;
    let through = shapes(&h).into_iter().any(|(s, _)| matches!(s, egui::Shape::LineSegment { points, stroke } if stroke.color == line && points[0].y == points[1].y && (points[0].y - row).abs() < 15.0 && points[0].x < cell.center().x && points[1].x > cell.left()));
    assert!(!through, "a line goes through the cell over two rows");
}
#[test]
fn c6_one_sign_at_the_beginning_of_other_formatting() {
    let bad = reads("c14C", &[
        ("**~old~** x", "old x", &["old"]),
        ("*~old~* x", "old x", &["old"]),
        ("_~old~_ x", "old x", &["old"]),
        ("***~old~*** x", "old x", &["old"]),
        (">~old~", "old", &["old"]),
        ("- a<br>~gone~", "a\ngone", &["gone"]),
        ("<b>~old~</b> x", "old x", &["old"]),
        ("**Note:**~x~", "Note:x", &["x"]),
    ]);
    assert!(bad.is_empty(), "nothing stands before the sign that could have a lowered part: {bad:#?}");
}
#[test]
fn c6_guard_lowered_after_formatting() {
    let bad = reads("c14D", &[
        ("**H**~2~O", "H2O", &[]),
        ("*H*~2~O", "H2O", &[]),
        ("***H***~2~O", "H2O", &[]),
        ("`x`~2~", "x2", &[]),
        ("<b>H</b>~2~O", "H2O", &[]),
        ("(ab)~2~", "(ab)2", &[]),
        ("**a ~old~**", "a old", &["old"]),
    ]);
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn c7_links_to_a_heading_with_a_name_below() {
    let mut bad = Vec::new();
    let t = format!("[go](#far-part) [[#Far part|wiki]] [[#^abc|name]]\n\n{}# Far part\n\n^abc\n\nfar away\n\n{}", fill(), fill());
    for n in ["go", "wiki", "name"] {
        let mut h = page_of(&format!("c14E{n}"), Mode::Page, &t);
        follow(&mut h, n);
        if !on_page(&h, "far away") {
            bad.push(format!("the link “{n}” leads nowhere, the page is at {}", h.state().md_preview.offset()));
        }
    }
    for part in ["#Far part", "#^abc"] {
        let p = file(&format!("c14F{}", part.len()), "a.md", format!("# Main\n\n![[b{part}]]\n\nend\n"));
        put(dir(&p).join("b.md"), "first\n\n# Far part\n\n^abc\n\nfar away\n");
        let mut h = win(vec![p], 900.0, 700.0);
        key(&mut h, C, Key::E);
        both_rest(&mut h);
        if !on_page(&h, "Far part") || on_page(&h, "first") {
            bad.push(format!("![[b{part}]] shows {:?}", page_words(&h)));
        }
    }
    assert!(bad.is_empty(), "# Far part, and ^abc in the line below it: {bad:#?}");
}
/// Two headings alike keep their numbers, whether or not one has a name.
#[test]
fn c7_guard_headings_alike() {
    let t = format!("[one](#part) [two](#part-1)\n\n{}# Part\n\nfirst part\n\n{}# Part\n\nsecond part\n\n{}", fill(), fill(), fill());
    for (n, want) in [("one", "first part"), ("two", "second part")] {
        let mut h = page_of(&format!("c14G{n}"), Mode::Page, &t);
        follow(&mut h, n);
        assert!(on_page(&h, want), "{n}");
    }
}
#[test]
fn c8_long_roman_numbers() {
    let li: String = (0..3).map(|i| format!("<li>x{i}</li>")).collect();
    let mut bad = Vec::new();
    for (i, (what, t)) in [
        ("on the page", format!("left\n\n<ol type=\"I\" start=\"3886\">{li}</ol>\n")),
        ("in a quote", format!("> left\n>\n> <ol type=\"i\" start=\"36\">{li}</ol>\n")),
        ("in a table", format!("<table><tr><td>y</td><td>left<ol type=\"i\" start=\"36\">{li}</ol></td></tr></table>\n")),
        ("counting down", format!("left\n\n<ol type=\"i\" reversed start=\"90\">{li}</ol>\n")),
        ("with a number of its own", "left\n\n<ol type=\"i\"><li>x0</li><li value=\"388\">x1</li></ol>\n".to_string()),
    ].into_iter().enumerate() {
        let h = page_of(&format!("c14H{i}"), Mode::Page, &t);
        let left = left_of(&h, "left").expect("test setup");
        for (n, r) in painted(&h).into_iter().filter(|p| p.1.top() > 105.0 && p.0.ends_with('.') && p.0.len() > 2) {
            if r.left() < left - 1.0 {
                bad.push(format!("{what}: {n} begins {:.0} points left of the text above", left - r.left()));
            }
        }
    }
    assert!(bad.is_empty(), "numbers over the edge of the page, the bar of the quote or the line of the column: {bad:#?}");
}
#[test]
fn c8_guard_plain_lists_stay() {
    let h = page_of("c14I", Mode::Page, "1. one\n2. two\n\nleft\n\n<ol type=\"i\"><li>uno</li><li>due</li></ol>\n");
    let (l, a, b) = (left_of(&h, "left").unwrap(), left_of(&h, "one").unwrap(), left_of(&h, "uno").unwrap());
    assert!((a - b).abs() < 2.0 && a - l > 15.0 && a - l < 40.0, "{l} {a} {b}");
}
#[test]
fn c9_footnotes_in_the_contents() {
    let h = page_of("c14J", Mode::Page, "[TOC]\n\n## Results[^2]\n\ntext\n\n## More^[inline] of it\n\nx\n\n[^2]: m\n");
    let links: Vec<String> = items(&h).into_iter().filter(|i| i.role == Role::Link).map(|i| i.name).collect();
    assert!(links.contains(&"Results".to_string()) && links.contains(&"More of it".to_string()), "in the contents the numbers of footnotes are part of the titles: {links:?}");
}
/// The number of the note is no part of the name either: one writes what one sees in the title.
#[test]
fn c9_links_to_titles_with_footnotes() {
    let mut h = page_of("c14K", Mode::Page, &format!("[go](#results)\n\n{}## Results[^2]\n\nfar away\n\n{}\n\n[^2]: m\n", fill(), fill()));
    follow(&mut h, "go");
    assert!(on_page(&h, "far away"), "[go](#results) does not lead to “## Results[^2]”");
}
#[test]
fn c10_a_cell_to_the_end() {
    let h = page_of("c14L", Mode::Page, "<table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td rowspan=\"0\">all</td><td>u1</td></tr><tr><td>u2</td></tr><tr><td>u3</td></tr></tbody><tbody><tr><td>v1</td><td>v2</td></tr></tbody></table>\n");
    let bad = in_columns(&h, &[&["A", "all", "v1"], &["B", "u1", "u2", "u3", "v2"]]);
    assert!(bad.is_empty(), "rowspan=\"0\" goes to the end of its part of the table: {bad:#?}");
}
#[test]
fn c11_an_item_of_a_numbered_list() {
    let mut bad = Vec::new();
    for (i, (t, want)) in [("1. first\n2. second ^abc\n3. third", "2."), ("5. first\n6. second ^abc", "6."), ("- x\n  1. in\n  2. second ^abc", "2."), ("<ol type=\"a\"><li>first</li><li id=\"^abc\">second</li></ol>", "b.")].iter().enumerate() {
        let p = file(&format!("c14M{i}"), "a.md", "![[b#^abc]]\n\nend\n");
        put(dir(&p).join("b.md"), &format!("{t}\n"));
        let mut h = win(vec![p], 900.0, 700.0);
        key(&mut h, C, Key::E);
        both_rest(&mut h);
        let w = page_words(&h);
        assert!(w.iter().any(|w| w.contains("second")) && !w.iter().any(|w| w.contains("first")), "test setup: {w:?}");
        if !w.iter().any(|w| w == want) {
            bad.push(format!("{t:?}: no “{want}” among {w:?}"));
        }
    }
    assert!(bad.is_empty(), "![[b#^abc]] of an item with a number: {bad:#?}");
}
#[test]
fn c11_guard_other_items() {
    let (shown, _) = block("c14N", "- first\n- second ^abc\n- third", "abc");
    assert!(shown.iter().any(|w| w.contains("second")) && !shown.iter().any(|w| w.contains("first") || w.ends_with('.') && w.len() < 4), "{shown:?}");
}

/// Large menus (200 %): the same with words marked on the page.
#[test]
fn cx2_guard_copy_with_large_menus() {
    let mut bad = Vec::new();
    for way in [Way::PageMenu, Way::Toolbar, Way::EditMenu] {
        let mut h = page_of(&format!("c14O{way:?}"), Mode::Page, TEXT);
        h.state_mut().settings.ui_font_size = 27.0;
        both_rest(&mut h);
        assert_eq!(h.ctx.zoom_factor(), 2.0, "test setup");
        mark(&mut h, (WORDS, 2.0), (WORDS, 60.0));
        let want = clip(&mut h, egui::Event::Copy);
        let on = line_at(&h, WORDS).left_center() + vec2(20.0, 0.0);
        let p = match way {
            Way::Toolbar => items(&h).into_iter().find(|i| i.role == Role::Button && i.name == "Copy").map(|i| i.rect.center()),
            Way::EditMenu => {
                let e = items(&h).into_iter().find(|i| i.name == "Edit").expect("test setup").rect.center();
                click(&mut h, e);
                in_menu(&h, "Copy").map(|i| i.rect.center())
            }
            Way::PageMenu => {
                click_with(&mut h, on, egui::PointerButton::Secondary);
                in_menu(&h, "Copy").map(|i| i.rect.center())
            }
        };
        let got = p.and_then(|p| click_and_copy(&mut h, p));
        if got != want || want.as_ref().is_none_or(|w| !w.contains("words")) {
            bad.push(format!("{way:?} at {p:?}: {got:?}, by Ctrl+C {want:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A page looks the same whatever the size of the menus: so do its pictures and drawings.
#[test]
fn cx3_pictures_with_large_menus() {
    let p = file("c14P", "a.md", "words here\n\n![pic](p.svg)\n\n```mermaid\ngraph LR\nA --> B\n```\n\n$$x^2$$\n");
    put(dir(&p).join("p.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"40\"><rect width=\"100\" height=\"40\"/></svg>");
    let mut h = win(vec![p], 1100.0, 900.0);
    key(&mut h, C, Key::E);
    let mut sizes = Vec::new();
    for s in [13.5, 27.0] {
        h.state_mut().settings.ui_font_size = s;
        both_rest(&mut h);
        settle(&mut h, 2000);
        let k = h.ctx.pixels_per_point();
        let words = painted(&h).into_iter().find(|p| p.0 == "words here").expect("test setup").1.width() * k;
        let mut all = vec![("the words", words)];
        // Textures other than that of the letters, from top to bottom.
        let mut v: Vec<egui::Rect> = shapes(&h).into_iter().filter_map(|(s, _)| match s {
            egui::Shape::Rect(r) if r.brush.is_some() => Some(r.rect),
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => Some(m.calc_bounds()),
            _ => None,
        }).filter(|r| r.top() * k > 105.0).collect();
        v.sort_by(|a, b| a.top().total_cmp(&b.top()));
        assert_eq!(v.len(), 3, "test setup: {v:?}");
        all.extend(["the picture", "the drawing", "the formula"].into_iter().zip(v).map(|(n, r)| (n, r.width() * k)));
        sizes.push(all);
    }
    let bad: Vec<String> = sizes[0].iter().zip(&sizes[1]).filter(|(a, b)| (b.1 / a.1 - 1.0).abs() > 0.2).map(|(a, b)| format!("{} {:.0} pixels wide, with menus at 200 % {:.0}", a.0, a.1, b.1)).collect();
    assert!(bad.is_empty(), "{bad:?}; all: {sizes:?}");
}
#[test]
fn cx4_task_boxes_with_large_menus() {
    let mut h = page_of("c14Q", Mode::Page, "- [ ] open\n- [x] done\n");
    let mut bad = Vec::new();
    for s in [13.5, 27.0, 40.0] {
        h.state_mut().settings.ui_font_size = s;
        both_rest(&mut h);
        let w = painted(&h).into_iter().find(|p| p.0.trim() == "open").expect("test setup").1;
        let b = shapes(&h).into_iter().find_map(|(s, _)| match s {
            egui::Shape::Rect(r) if (r.rect.center().y - w.center().y).abs() < 6.0 && r.rect.right() <= w.left() && r.rect.width() < 40.0 && (r.rect.width() - r.rect.height()).abs() < 1.0 => Some((r.rect.width(), r.corner_radius.nw as f32)),
            _ => None,
        }).expect("test setup: no box");
        if b.1 * 2.0 > b.0 * 0.75 {
            bad.push(format!("menus at {:.0} %: {:.1} points wide, its corners rounded by {}", s / 13.5 * 100.0, b.0, b.1));
        }
    }
    assert!(bad.is_empty(), "the box of a task is a circle, like those of which one can choose only one: {bad:?}");
}
