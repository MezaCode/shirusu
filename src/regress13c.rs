//! Proofs for round 13, letter c, driven through the real window (headless).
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

// ------------------------------------------------------------------ 1: copying from the page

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
#[test]
fn c1_copy_in_the_reading_view() {
    copies("c1a", Mode::Page);
}
#[test]
fn c1_copy_beside_the_text() {
    copies("c1b", Mode::Beside);
}
/// More than one paragraph: the same as with the keyboard.
#[test]
fn c1_copy_of_two_paragraphs() {
    let mut h = page_of("c1c", Mode::Page, TEXT);
    mark(&mut h, (WORDS, 2.0), ("more of it", 30.0));
    let want = clipboard(&mut h, egui::Event::Copy);
    assert!(want.as_ref().is_some_and(|w| w.starts_with("some words") && w.contains("\n\nmo")), "test setup: {want:?}");
    let got = copy_by(&mut h, Way::Toolbar, egui::Pos2::ZERO);
    assert_eq!(got, want, "Copy in the toolbar and Ctrl+C with the same words marked");
}
#[test]
fn c1_the_right_button_keeps_what_is_marked() {
    let mut h = page_of("c1d", Mode::Page, TEXT);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    let on = line_at(&h, WORDS).left_center() + vec2(40.0, 0.0);
    click_with(&mut h, on, egui::PointerButton::Secondary);
    assert!(menu_open(&h), "test setup");
    let got = clipboard(&mut h, egui::Event::Copy);
    assert_eq!(got.as_deref(), Some("some words"), "Ctrl+C after a click with the right button on the marked words");
}
#[test]
fn c1_guard_the_keyboard_copies() {
    for mode in [Mode::Page, Mode::Beside] {
        let mut h = page_of(&format!("c1e{mode:?}"), mode, TEXT);
        mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
        assert_eq!(clipboard(&mut h, egui::Event::Copy).as_deref(), Some("some words"), "{mode:?}");
    }
}
/// What was marked on the page before does not come back when one is in the text again.
#[test]
fn c1_guard_the_text_beside_a_page() {
    let mut h = page_of("c1f", Mode::Beside, TEXT);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    click(&mut h, pos2(200.0, 500.0));
    assert!(in_text(&h), "test setup");
    h.state_mut().doc_mut().select(0, 7);
    h.run_steps(3);
    for way in [Way::Toolbar, Way::EditMenu] {
        assert_eq!(copy_by(&mut h, way, egui::Pos2::ZERO).as_deref(), Some("# Title"), "{way:?}, with this selected in the text");
    }
    assert_eq!(text(&h), TEXT);
}

/// Ctrl+X does so already; the button must not cut the line of the text cursor either.
#[test]
fn c1_cut_with_words_marked_on_the_page() {
    let mut h = page_of("c1g", Mode::Beside, TEXT);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    let p = items(&h).into_iter().find(|i| i.role == Role::Button && i.name == "Cut" && i.rect.top() < 70.0).expect("test setup: no button").rect.center();
    let got = click_and_copy(&mut h, p);
    assert_eq!(text(&h), TEXT, "“some words” is marked on the page; Cut in the toolbar takes the line of the cursor out of the text, the clipboard has {got:?}");
}
#[test]
fn c1_guard_cutting_with_the_keyboard() {
    let mut h = page_of("c1h", Mode::Beside, TEXT);
    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
    let got = clipboard(&mut h, egui::Event::Cut);
    assert_eq!((text(&h).as_str(), got.as_deref()), (TEXT, Some("some words")));
}

// ------------------------------------------------------------------ 2: links in embedded notes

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
#[test]
fn c2_links_to_files_beside_the_embedded_note() {
    let mut bad = Vec::new();
    for (n, link) in [("plain", "[go](c.md)"), ("dot", "[go](./c.md)"), ("html", "<a href=\"c.md\">go</a>"), ("wiki", "[[c|go]]"), ("up", "[go](../sub/c.md)")] {
        for twin in [false, true] {
            let mut files = vec![("sub/c.md", "the right c\n")];
            if twin {
                files.push(("c.md", "the WRONG c\n"));
            }
            let mut h = embedded(&format!("c2a{n}{twin}"), "sub/", link, &files);
            follow(&mut h, "go");
            if text(&h) != "the right c\n" {
                bad.push(format!("{link}{}: {:?} {}", if twin { ", another c.md beside the page" } else { "" }, text(&h).lines().next().unwrap_or(""), said(&h)));
            }
        }
    }
    assert!(bad.is_empty(), "links of sub/b.md to sub/c.md, followed on the page of a.md: {bad:#?}");
}
#[test]
fn c2_other_files_beside_the_embedded_note() {
    let mut bad = Vec::new();
    for (n, link, name) in [("pdf", "[go](c.pdf)", "go"), ("video", "<video src=\"c.mp4\"></video>", "c.mp4"), ("audio", "<audio><source src=\"c.mp3\"></audio>", "c.mp3")] {
        let mut h = embedded(&format!("c2b{n}"), "sub/", link, &[("sub/c.pdf", "x"), ("sub/c.mp4", "x"), ("sub/c.mp3", "x")]);
        follow(&mut h, name);
        let right = matches!(h.state().asks.last(), Some(Ask::Open { target, .. }) if target.contains("/sub/c."));
        if !right {
            bad.push(format!("{link}: {}", said(&h)));
        }
    }
    assert!(bad.is_empty(), "files beside sub/b.md, followed on the page of a.md: {bad:#?}");
}
/// To a heading of the note itself: the note, or its part on the page, but not a heading of the page.
#[test]
fn c2_links_to_a_heading_of_the_embedded_note() {
    let mut bad = Vec::new();
    for (n, link) in [("plain", "[go](#part)"), ("wiki", "[[#Part|go]]"), ("name", "[go](b.md#part)")] {
        let mut h = embedded(&format!("c2c{n}"), "sub/", link, &[]);
        follow(&mut h, "go");
        if !on_page(&h, "part of b") {
            bad.push(format!("{link}: {:?} {}", page_words(&h).iter().take(3).collect::<Vec<_>>(), said(&h)));
        }
    }
    assert!(bad.is_empty(), "links in sub/b.md to its own heading “Part”, followed on the page of a.md: {bad:#?}");
}
/// The contents of an embedded note.
#[test]
fn c2_the_contents_of_the_embedded_note() {
    let mut h = embedded("c2d", "sub/", "\n\n[TOC]\n\n", &[]);
    follow(&mut h, "Part");
    assert!(on_page(&h, "part of b"), "“Part” in the contents of sub/b.md leads to {:?}", page_words(&h).iter().take(3).collect::<Vec<_>>());
}
/// Three deep, and the name above a note that is embedded in an embedded one.
#[test]
fn c2_notes_in_embedded_notes() {
    let mut bad = Vec::new();
    for (what, want) in [("go", "the right c\n"), ("deep/d", "dee [go](c.md)\n")] {
        let mut h = embedded("c2e", "sub/", "\n\n![[deep/d]]\n\n", &[("sub/deep/d.md", "dee [go](c.md)\n"), ("sub/deep/c.md", "the right c\n"), ("c.md", "the WRONG c\n"), ("sub/c.md", "the WRONG c of sub\n"), ("deep/d.md", "the WRONG d\n")]);
        follow(&mut h, what);
        if text(&h) != want {
            bad.push(format!("{what}: {:?} {}", text(&h).lines().next().unwrap_or(""), said(&h)));
        }
    }
    assert!(bad.is_empty(), "a.md shows sub/b.md, that shows sub/deep/d.md: {bad:#?}");
}
/// Signs that mean something in an address, in the name of the folder.
#[test]
fn c2_folders_with_signs_in_their_names() {
    let mut bad = Vec::new();
    for (i, f) in ["C# notes", "50%25 off", "why? here"].into_iter().enumerate() {
        for (k, link) in ["[go](c.md)", "[[c|go]]"].into_iter().enumerate() {
            let a = file(&format!("c2f{i}{k}"), "a.md", "# Main\n\n![[b]]\n");
            let d = dir(&a);
            std::fs::create_dir_all(d.join(".obsidian")).unwrap();
            put(d.join(f).join("b.md"), &format!("bee {link} end\n"));
            put(d.join(f).join("c.md"), "the right c\n");
            put(d.join("c.md"), "the WRONG c\n");
            let mut h = win(vec![a], 900.0, 700.0);
            key(&mut h, C, Key::E);
            both_rest(&mut h);
            follow(&mut h, "go");
            if text(&h) != "the right c\n" {
                bad.push(format!("{link} in “{f}”: {:?} {}", text(&h).lines().next().unwrap_or(""), said(&h)));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Links of the page itself, with an embedded note on it, and web addresses in that note.
#[test]
fn c2_guard_links_of_the_page_itself() {
    for (n, link, want) in [("file", "[own](c.md)", "the c of the page\n"), ("wiki", "[[c|own]]", "the c of the page\n"), ("name", "[[sub/b|own]]", "bee\n")] {
        let a = file(&format!("c2g{n}"), "a.md", format!("# Main\n\n{link}\n\n![[sub/b]]\n"));
        put(dir(&a).join("c.md"), "the c of the page\n");
        put(dir(&a).join("sub/c.md"), "the c of b\n");
        put(dir(&a).join("sub/b.md"), "bee\n");
        let mut h = win(vec![a], 900.0, 700.0);
        key(&mut h, C, Key::E);
        both_rest(&mut h);
        follow(&mut h, "own");
        assert_eq!(text(&h), want, "{link}");
    }
    let a = file("c2gh", "a.md", format!("# Main\n\n[own](#part)\n\n![[sub/b]]\n\n{}# Part\n\npart of the page\n\n{}", fill(), fill()));
    put(dir(&a).join("sub/b.md"), "# Part\n\npart of b\n");
    let mut h = win(vec![a], 900.0, 700.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    follow(&mut h, "own");
    assert!(on_page(&h, "part of the page"), "{:?}", page_words(&h));
}

/// Boxes of an embedded note belong to another file: a click there ticks nothing in this one.
#[test]
fn c2_guard_boxes_of_embedded_notes() {
    let t = "- [ ] own task\n\n![[b]]\n";
    let a = file("c2k", "a.md", t);
    put(dir(&a).join("b.md"), "- [ ] inner task\n");
    let mut h = win(vec![a], 900.0, 700.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    let beside = |h: &H, w: &str| painted(h).into_iter().find(|p| p.0.trim() == w).expect("test setup").1.left_center() - vec2(13.0, 0.0);
    let p = beside(&h, "inner task");
    click(&mut h, p);
    assert_eq!(text(&h), t);
    let p = beside(&h, "own task");
    click(&mut h, p);
    assert!(text(&h).contains("[x] own task"));
}

// ------------------------------------------------------------------ 3: with the keyboard on the other side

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
#[test]
fn c3_a_link_on_the_other_side_by_keyboard() {
    let mut h = two_folders("c3a", Mode::Page, "[to c](c.md)\n");
    let x = side_of(&h, "a.md");
    tab_into(&mut h, x, Role::Link, "to c");
    key(&mut h, N, Key::Enter);
    both_rest(&mut h);
    let open: Vec<String> = h.state().docs.iter().map(|d| d.rope.to_string()).filter(|t| t.starts_with("c beside")).collect();
    assert_eq!(open, ["c beside a\n"], "Enter on the link of a.md, one was on the side of b.md before");
}
/// As with the mouse: the page with the link makes room for it, the other stays.
#[test]
fn c3_it_opens_on_that_side() {
    let mut h = two_folders("c3b", Mode::Page, "[to c](c.md)\n");
    let x = side_of(&h, "a.md");
    tab_into(&mut h, x, Role::Link, "to c");
    key(&mut h, N, Key::Enter);
    both_rest(&mut h);
    let names: Vec<String> = painted(&h).into_iter().filter(|p| p.1.top() > 105.0 && p.1.top() < 130.0 && p.0.contains(".md")).map(|p| p.0).collect();
    assert!(names.iter().any(|n| n == "b.md") && side_of(&h, "c.md") == x, "Enter on a link at {x:?}; the sides show {names:?}");
}
#[test]
fn c3_guard_with_the_mouse() {
    let mut h = two_folders("c3c", Mode::Page, "[to c](c.md)\n");
    let x = side_of(&h, "a.md");
    click_part(&mut h, x, "to c");
    assert_eq!(text(&h), "c beside a\n");
    assert_eq!(side_of(&h, "c.md"), x);
    side_of(&h, "b.md");
}
/// Boxes and links within the page stay on their own side.
#[test]
fn c3_guard_boxes_and_headings_by_keyboard() {
    let body = format!("- [ ] task\n\n[down](#below)\n\n{}# Below\n\nlow words\n\n{}", fill(), fill());
    let mut h = two_folders("c3d", Mode::Page, &body);
    let x = side_of(&h, "a.md");
    tab_into(&mut h, x, Role::CheckBox, "Task");
    key(&mut h, N, Key::Space);
    both_rest(&mut h);
    let ticked: Vec<String> = h.state().docs.iter().filter(|d| d.rope.to_string().contains("[x]")).map(|d| d.title()).collect();
    assert_eq!(ticked, ["a.md"]);
    tab_into(&mut h, x, Role::Link, "down");
    key(&mut h, N, Key::Enter);
    both_rest(&mut h);
    assert!(on_side(&h, x, "low words").is_some(), "the page of a.md is not at its heading");
    let y = if x.0 == 0.0 { (900.0, 1800.0) } else { (0.0, 900.0) };
    assert!(on_side(&h, y, "low words").is_none(), "the page of b.md moved");
}

// ------------------------------------------------------------------ 4: the list of fonts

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
#[test]
fn c4_the_font_the_keyboard_is_at_is_in_sight() {
    let mut bad = Vec::new();
    for high in [420.0, 700.0] {
        for (k, back) in [(Key::ArrowDown, Key::ArrowUp), (Key::Tab, Key::Tab)] {
            let mut h = at_fonts(&format!("c4a{high}{k:?}"), high);
            key(&mut h, N, Key::Enter);
            h.run_steps(30);
            let mut steps = vec![(N, k); 20];
            steps.extend(vec![(if back == k { Modifiers::SHIFT } else { N }, back); 14]);
            let (mut fonts, mut gone) = (0, Vec::new());
            for (m, k) in steps {
                press(&mut h, m, k);
                h.run_steps(30);
                let f = focused(&h);
                if f.name.starts_with("Zfont") {
                    fonts += 1;
                    if !seen_whole(&h, f.rect, &f.name) {
                        gone.push(f.name);
                    }
                }
            }
            assert!(fonts > 15, "test setup: {fonts}");
            if !gone.is_empty() {
                bad.push(format!("window {high} high, {k:?}: {} of {fonts}, first {:?}", gone.len(), gone[0]));
            }
        }
    }
    assert!(bad.is_empty(), "the keyboard is at a font in the list that cannot be seen: {bad:#?}");
}
#[test]
fn c4_the_page_behind_the_list_stays() {
    let mut bad = Vec::new();
    for high in [420.0, 700.0, 1000.0] {
        let mut h = at_fonts(&format!("c4b{high}"), high);
        let button = |h: &H| items(h).into_iter().find(|i| i.role == Role::ComboBox).map(|i| i.rect.top());
        let before = button(&h);
        key(&mut h, N, Key::Enter);
        h.run_steps(30);
        let list = |h: &H| begins(h, "Zfont 10").map(|i| i.rect.left());
        let left = list(&h);
        for _ in 0..12 {
            press(&mut h, N, Key::ArrowDown);
            h.run_steps(30);
        }
        if button(&h) != before || list(&h) != left {
            bad.push(format!("window {high} high: the button from {before:?} to {:?}, the list (from the left) {left:?} to {:?}", button(&h), list(&h)));
        }
    }
    assert!(bad.is_empty(), "going down in the list of fonts moves the page behind it: {bad:#?}");
}
#[test]
fn c4_guard_choosing_a_font() {
    let mut h = at_fonts("c4c", 700.0);
    key(&mut h, N, Key::Enter);
    h.run_steps(30);
    for _ in 0..40 {
        if focused(&h).name == "Zfont 12" {
            break;
        }
        press(&mut h, N, Key::ArrowDown);
        h.run_steps(5);
    }
    key(&mut h, N, Key::Enter);
    h.run_steps(20);
    assert_eq!(h.state().settings.font, "Zfont 12");
    assert!(h.state().settings_win.is_some() && !menu_open(&h));
}

// ------------------------------------------------------------------ 5: names of blocks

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
#[test]
fn c5_a_name_in_a_list() {
    blocks("c5a", &[
        ("- before\n- wanted ^abc\n- after", "an item", &["wanted"], &["before", "after"]),
        ("1. before\n2. wanted **bold** ^abc\n   - inner\n3. after", "an item with items in it", &["wanted", "inner"], &["before", "after"]),
        ("- before\n  - wanted ^abc", "an item in an item", &["wanted"], &["before"]),
        ("- before\n\n- wanted ^abc\n\n- after", "an item with room around it", &["wanted"], &["before", "after"]),
        ("- [ ] wanted ^abc\n- [ ] after", "a task", &["wanted"], &["after"]),
    ]);
}
#[test]
fn c5_a_name_below_a_block() {
    blocks("c5b", &[
        ("> wanted\n\n^abc", "below a quote", &["wanted"], &["para"]),
        ("| h |\n|---|\n| wanted |\n\n^abc", "below a table", &["wanted", "h"], &["para"]),
        ("- wanted\n- second\n\n^abc", "below a list", &["wanted", "second"], &["para"]),
        ("```\nwanted\n```\n\n^abc", "below code", &["wanted"], &["para"]),
        ("> [!note] Title\n> wanted\n\n^abc", "below a callout", &["Title", "wanted"], &["para"]),
    ]);
}
#[test]
fn c5_a_name_in_a_quote() {
    blocks("c5c", &[("> first\n>\n> wanted ^abc", "a paragraph in a quote", &["wanted"], &["para"]), ("> [!note] Title\n> wanted ^abc", "a callout", &["wanted"], &["para"])]);
}
#[test]
fn c5_guard_other_signs_like_it() {
    let t = "text ^abc\n\n- a ^ b\n- `code ^x`\n- x^2\n\n| cell ^two |\n|---|\n| 3 ^4 |\n\n^ alone\n";
    let h = page_of("c5d", Mode::Page, t);
    let all = page_words(&h).join("\n");
    for w in ["a ^ b", "code ^x", "x^2", "cell ^two", "3 ^4", "^ alone"] {
        assert!(all.contains(w), "“{w}” is not shown: {all}");
    }
    let (shown, there) = block("c5e", "wanted ^abc", "abc");
    assert!(shown.iter().any(|s| s == "wanted") && there.iter().take(2).any(|s| s == "wanted"), "{shown:?} {there:?}");
}

// ------------------------------------------------------------------ 6: footnotes of a part of a note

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
#[test]
fn c6_footnotes_of_an_embedded_part() {
    let mut bad = Vec::new();
    for (i, (part, want)) in [("#One", vec!["note one"]), ("#Two", vec!["note two", "inline note"]), ("#Three", vec!["note one"]), ("#^abc", vec!["note one"])].into_iter().enumerate() {
        let h = part_of(&format!("c6a{i}"), part);
        let mut got = footnotes_shown(&h);
        got.sort();
        let mut want: Vec<&str> = want;
        want.sort();
        if got != want {
            bad.push(format!("![[b{part}]]: {got:?}, not {want:?}"));
        }
    }
    assert!(bad.is_empty(), "footnotes below an embedded part of a note: {bad:#?}");
}
/// One without any has none, and no line for them.
#[test]
fn c6_a_part_without_footnotes() {
    let p = file("c6b", "a.md", "# Main\n\n![[b#Last]]\n\nend\n");
    put(dir(&p).join("b.md"), "# One\n\nfirst[^1]\n\n# Last\n\nlast part\n\n[^1]: note one\n");
    let mut h = win(vec![p], 900.0, 700.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    assert!(on_page(&h, "last part"), "test setup");
    assert!(footnotes_shown(&h).is_empty(), "the last part of b.md has no footnote; below it: {:?}", footnotes_shown(&h));
}
/// A footnote in a footnote comes along.
#[test]
fn c6_guard_the_whole_note() {
    let mut h = part_of("c6c", "");
    let mut got = footnotes_shown(&h);
    got.sort();
    assert_eq!(got.len(), 4, "{got:?}");
    follow(&mut h, "1");
    assert!(on_page(&h, "note one"));
}

// ------------------------------------------------------------------ 7: cells over more than one row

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
#[test]
fn c7_a_cell_over_two_rows() {
    let mut bad = Vec::new();
    for (i, (t, columns)) in [
        ("<table><tr><th>Name</th><th>Kind</th><th>Size</th></tr><tr><td rowspan=\"2\">both</td><td>k1</td><td>s1</td></tr><tr><td>k2</td><td>s2</td></tr><tr><td>c</td><td>k3</td><td>s3</td></tr></table>\n", vec![&["Name", "both", "c"][..], &["Kind", "k1", "k2", "k3"], &["Size", "s1", "s2", "s3"]]),
        // In the middle, over two columns as well, and at the end of the row.
        ("<table><tr><td>a1</td><td rowspan=2>b1</td><td>c1</td></tr><tr><td>a2</td><td>c2</td></tr></table>\n", vec![&["a1", "a2"][..], &["c1", "c2"]]),
        ("<table><tr><td rowspan=2 colspan=2>wide</td><td>c1</td></tr><tr><td>c2</td></tr><tr><td>a3</td><td>b3</td><td>c3</td></tr></table>\n", vec![&["wide", "a3"][..], &["c1", "c2", "c3"]]),
        ("<table><tr><td>a1</td><td rowspan=3>b1</td></tr><tr><td>a2</td><td>c2</td></tr><tr><td>a3</td><td>c3</td></tr></table>\n", vec![&["a1", "a2", "a3"][..], &["c2", "c3"]]),
    ].into_iter().enumerate() {
        let h = page_of(&format!("c7a{i}"), Mode::Page, t);
        bad.extend(in_columns(&h, &columns));
        // Nothing lies over something else.
        let all: Vec<_> = painted(&h).into_iter().filter(|p| p.1.top() > 105.0 && p.1.top() < 600.0).collect();
        for (k, a) in all.iter().enumerate() {
            bad.extend(all[..k].iter().filter(|b| over(a.1, b.1)).map(|b| format!("“{}” and “{}” lie over each other", a.0, b.0)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The row it begins in is far above the window, where rows are not drawn.
#[test]
fn c7_a_cell_over_many_rows() {
    let rows: String = (0..200).map(|i| format!("<tr>{}<td>k{i}</td><td>s{i}</td></tr>\n", if i == 0 { "<td rowspan=\"200\">all</td>" } else { "" })).collect();
    let mut h = page_of("c7b", Mode::Page, &format!("<table>\n<tr><th>Name</th><th>Kind</th><th>Size</th></tr>\n{rows}<tr><td>last</td><td>kl</td><td>sl</td></tr></table>\n"));
    let (kind, size) = (left_of(&h, "Kind").unwrap(), left_of(&h, "Size").unwrap());
    for _ in 0..200 {
        if left_of(&h, "k90").is_some() {
            break;
        }
        wheel(&mut h, pos2(400.0, 400.0), -100.0);
    }
    both_rest(&mut h);
    let at = (left_of(&h, "k90").unwrap(), left_of(&h, "s90").unwrap());
    assert!((at.0 - kind).abs() < 4.0 && (at.1 - size).abs() < 4.0, "k90 and s90 are at {at:?}, their columns at {:?}", (kind, size));
}
#[test]
fn c7_guard_odd_numbers() {
    // As high as they say: no rows that are not there, no row left out.
    let h = page_of("c7c", Mode::Page, "<table><tr><td rowspan=\"4000000000\">a1</td><td>b1</td></tr><tr><td>b2</td></tr></table>\n\n<table><tr><td rowspan=\"-1\">c1</td><td rowspan=x>d1</td></tr><tr><td>c2</td><td>d2</td></tr></table>\n\nbelow\n\n| e1 | f1 |\n|---|---|\n| e2 | f2 |\n");
    for w in ["a1", "b1", "b2", "c1", "d1", "c2", "d2", "below"] {
        assert!(left_of(&h, w).is_some(), "“{w}” is not shown: {:?}", page_words(&h));
    }
    assert_eq!(in_columns(&h, &[&["c1", "c2"], &["d1", "d2"], &["e1", "e2"], &["f1", "f2"]]), Vec::<String>::new());
}

// ------------------------------------------------------------------ 8: lowered after other formatting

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
#[test]
fn c8_lowered_after_other_formatting() {
    let bad = reads("c8a", &[("**H**~2~O", "H2O", &[]), ("**H**~2~", "H2", &[]), ("`x`~i~", "xi", &[]), ("*x*~1~ and", "x1 and", &[]), ("[a](b.md)~1~", "a1", &[]), ("**CO**~2~^-^", "CO2-", &[])]);
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn c8_guard_struck_through() {
    let bad = reads("c8b", &[("**a**~~old~~ b", "aold b", &["old"]), ("a ~~old~~ b", "a old b", &["old"]), ("**a** ~old~ b", "a old b", &["old"]), ("**a**~two words~ b", "atwo words b", &["two words"]), ("H~2~O", "H2O", &[]), ("**a**~b", "a~b", &[])]);
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ 9: closed and open parts count alike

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
#[test]
fn c9_pictures() {
    count_alike("c9a", &[
        ("![Logo words](https://example.org/x.png)", "Logo words"),
        ("![](https://example.org/y.png)", "image on the web"),
        ("![gone one](nope.png)", "one (not found)"),
        ("lefta![](p.svg)righta", "leftarighta"),
        ("leftb![pic](p.svg)rightb", "leftbpicrightb"),
        ("leftc![altc](nope.png)rightc", "leftcaltc"),
        ("leftd![altd](https://example.org/z.png)rightd", "leftdaltd"),
    ]);
}
#[test]
fn c9_films_and_quotes() {
    count_alike("c9b", &[
        ("<video src=\"film.mp4\">fallback one</video>", "film.mp4"),
        ("<video src=\"film.mp4\">fallback one</video>", "fallback one"),
        ("<audio><source src=\"song.mp3\">fallback two</audio>", "song.mp3"),
        ("<iframe src=\"https://example.org/frame\"></iframe>", "example.org/frame"),
        ("<ruby>kan<rp>(</rp><rt>ji</rt><rp>)</rp></ruby>", "(ji)"),
        ("<ruby>ban<rp>(</rp><rt>go</rt><rp>)</rp></ruby>", "bango"),
        ("he <q>said</q> so", "“said”"),
        ("tick<input type=\"checkbox\">tock", "ticktock"),
    ]);
}
/// Titles that are not written, but shown.
#[test]
fn c9_titles() {
    count_alike("c9c", &[
        ("> [!tip]\n> words one", "tip"),
        (":::warning Careful there\nwords two\n:::", "Careful there"),
        ("<details>words three</details>", "Details"),
        ("> [!note] Own title\n> words four", "Own title"),
        ("> [!bug]- Folded title\n> words five", "words five"),
    ]);
}
#[test]
fn c9_footnotes_of_embedded_notes() {
    count_alike("c9d", &[("![[b]]", "1"), ("", "footword"), ("", "embedded text1")]);
}
/// One of each element there is, and the letters before and after it.
#[test]
fn c9_every_element() {
    let tags = "a abbr address article aside audio b bdi bdo big blockquote button caption center cite code data dd del dfn div dl dt em fieldset figcaption figure font footer form h1 h2 h6 header i iframe ins kbd label legend li main mark menu nav noscript object ol option output p pre q rp rt ruby s samp section select small span strike strong sub sup table td textarea th time tt u ul var video";
    let all: Vec<(String, String)> = tags.split(' ').map(|t| (format!("<div>be{t}<{t}>in{t}z</{t}>af{t}z</div>"), t.to_string())).collect();
    let body: String = all.iter().map(|a| format!("{}\n\n", a.0)).collect();
    let words: Vec<String> = all.iter().flat_map(|(_, t)| [format!("in{t}z"), format!("be{t}in{t}zaf{t}z")]).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let n = both_ways("c9e", &body, &words);
    let bad: Vec<String> = n.iter().zip(&words).filter(|(n, _)| n.0 != n.1).map(|(n, w)| format!("“{w}”: closed {}, open {}", n.0, n.1)).collect();
    assert!(n.iter().filter(|n| n.1 > 0).count() > 60, "test setup: {n:?}");
    assert!(bad.is_empty(), "found in a closed part and not when it is open, or the other way round: {bad:#?}");
}
#[test]
fn c9_guard_what_counts_alike_now() {
    count_alike("c9f", &[
        ("a word $x+y$ more", "word"),
        ("two $x$ three", "two three"),
        ("press `cod`, now", "cod, now"),
        ("one  \nbroken", "one broken"),
        ("- [ ] do it", "do it"),
        ("| hh | ii |\n|--|--|\n| one cell | two |", "one cell"),
        ("![gone picture](nope.png)", "gone picture"),
        ("![[missing note]]", "missing note"),
        ("```rust\nlet graph = 1;\n```", "graph"),
        ("[TOC]", "Toc"),
    ]);
}

// ------------------------------------------------------------------ 10: many tabs and the keyboard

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
#[test]
fn c10_the_tab_the_keyboard_is_at_is_in_sight() {
    let mut h = many_tabs("c10a");
    let mut bad = Vec::new();
    let mut n = 0;
    for m in [N, Modifiers::SHIFT] {
        for _ in 0..70 {
            press(&mut h, m, Key::Tab);
            h.run_steps(40);
            let f = focused(&h);
            if is_tab(&f) {
                n += 1;
                if !inside(&h, f.rect) {
                    bad.push(format!("{} at x {:.0}", f.name, f.rect.left()));
                }
            }
        }
    }
    assert!(n > 60, "test setup: {n}");
    assert!(bad.is_empty(), "Tab goes to {} of {n} tabs and crosses that are outside the window: {:?}", bad.len(), &bad[..bad.len().min(3)]);
}
/// The wheel still moves the row when the keyboard is at a tab.
#[test]
fn c10_guard_the_wheel() {
    let mut h = many_tabs("c10b");
    for _ in 0..200 {
        press(&mut h, N, Key::Tab);
        h.run_steps(3);
        if is_tab(&focused(&h)) {
            break;
        }
    }
    let f = focused(&h);
    assert!(is_tab(&f), "test setup");
    let at = |h: &H| items(h).into_iter().find(|i| i.name == f.name && i.rect.top() < 110.0).unwrap().rect.left();
    h.run_steps(60);
    let y = f.rect.center().y;
    let from = at(&h);
    for _ in 0..8 {
        let by = if from < -50.0 { 60.0 } else { -60.0 };
        wheel(&mut h, pos2(450.0, y), by);
    }
    h.run_steps(60);
    assert!((at(&h) - from).abs() > 100.0, "the row of tabs does not move: {from} -> {}", at(&h));
}

// ------------------------------------------------------------------ 11: the order of footnotes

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
#[test]
fn c11_footnotes_in_the_order_of_their_numbers() {
    let mut bad = Vec::new();
    for (i, (t, want)) in [
        ("one[^b] two[^a]\n\n[^a]: A note\n[^b]: B note\n", vec!["1. B note", "2. A note"]),
        ("one ^[inline] two[^a]\n\n[^a]: A note\n", vec!["1. inline", "2. A note"]),
        ("a[^1] b[^2] c[^3] d[^4] e[^5] f[^6] g[^7] h[^8] i[^9] j[^x] k[^y]\n\n[^y]: Y\n[^x]: X\n[^9]: n9\n[^8]: n8\n[^7]: n7\n[^6]: n6\n[^5]: n5\n[^4]: n4\n[^3]: n3\n[^2]: n2\n[^1]: n1\n", vec!["1. n1", "2. n2", "3. n3", "4. n4", "5. n5", "6. n6", "7. n7", "8. n8", "9. n9", "10. X", "11. Y"]),
    ].into_iter().enumerate() {
        let got = notes_at_the_end(&format!("c11a{i}"), t);
        if got != want {
            bad.push(format!("{got:?}, not {want:?}"));
        }
    }
    assert!(bad.is_empty(), "footnotes at the end of the page: {bad:#?}");
}
/// The notes are written above the text that uses them.
#[test]
fn c11_numbers_in_the_order_of_the_text() {
    let got = notes_at_the_end("c11b", "[^b]: B note\n[^a]: A note\n\nfirst[^a] second[^b]\n");
    let h = page_of("c11c", Mode::Page, "[^b]: B note\n[^a]: A note\n\nfirst[^a] second[^b]\n");
    assert!(on_page(&h, "first1 second2") && got == ["1. A note", "2. B note"], "{:?} {got:?}", page_words(&h));
}
#[test]
fn c11_guard_all_notes_are_there() {
    let got = notes_at_the_end("c11d", "one[^a] two[^b]\n\n[^a]: A note\n[^b]: B note\n\n    more of B\n\n[^c]: never used\n");
    assert_eq!(got, ["1. A note", "2. B note", "3. never used"]);
}

// ------------------------------------------------------------------ 12: numbers of lists

fn numbers(folder: &str, t: &str) -> Vec<String> {
    let h = page_of(folder, Mode::Page, t);
    page_words(&h).into_iter().filter(|w| w.ends_with('.') && w.len() < 9).collect()
}
#[test]
fn c12_roman_numbers() {
    let got = [("i", ""), ("I", " start=\"4\""), ("i", " start=\"39\"")].map(|(k, s)| numbers(&format!("c12a{k}{}", s.len()), &format!("<ol type=\"{k}\"{s}><li>x</li><li>y</li></ol>\n")));
    assert_eq!(got, [["i.", "ii."], ["IV.", "V."], ["xxxix.", "xl."]]);
}
#[test]
fn c12_lists_that_count_down() {
    let got = ["<ol reversed><li>x</li><li>y</li><li>z</li></ol>", "<ol reversed start=\"10\"><li>x</li><li>y</li></ol>", "<ol reversed><li>x</li><li value=\"7\">y</li><li>z</li></ol>"].iter().enumerate().map(|(i, t)| numbers(&format!("c12b{i}"), &format!("{t}\n"))).collect::<Vec<_>>();
    assert_eq!(got, [vec!["3.", "2.", "1."], vec!["10.", "9."], vec!["3.", "7.", "6."]]);
}
#[test]
fn c12_guard_other_lists() {
    for (i, (t, want)) in [("3. x\n4. y\n", vec!["3.", "4."]), ("<ol type=\"a\"><li>x</li><li>y</li></ol>\n", vec!["a.", "b."]), ("<ol type=\"A\" start=\"26\"><li>x</li></ol>\n", vec!["Z."]), ("<ol type=\"i\" start=\"0\"><li>x</li></ol>\n", vec!["0."]), ("<ol><li>x</li><li value=\"7\">y</li><li>z</li></ol>\n", vec!["1.", "7.", "8."])].into_iter().enumerate() {
        assert_eq!(numbers(&format!("c12c{i}"), t), want, "{t}");
    }
}

// ------------------------------------------------------------------ found while proving

/// Signs that stand for room beside code, for formulas and the like are not text.
#[test]
fn cx1_copying_code_and_formulas() {
    let mut h = page_of("cx1", Mode::Page, "take `code` and $x^2$ here\n");
    settle(&mut h, 1500);
    let r = items(&h).into_iter().find(|i| i.role == Role::Label && i.name.starts_with("take")).unwrap();
    mark(&mut h, (&r.name, 1.0), (&r.name, r.rect.width() - 1.0));
    let got = clipboard(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(got.contains("code") && got.contains("here"), "test setup: {got:?}");
    assert!(!got.chars().any(crate::mdmedia::is_box), "the clipboard has signs in it that nobody can see: {got:?}");
}
/// GitHub's way to have one picture for each theme, with files beside the note.
#[test]
fn cx2_a_picture_for_each_theme() {
    let svg = |c: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"100\"><rect width=\"100\" height=\"100\" fill=\"{c}\"/></svg>");
    let p = file("cx2", "x.md", "");
    put(dir(&p).join("d.svg"), &svg("red"));
    put(dir(&p).join("l.svg"), &svg("blue"));
    let mut h = page_of("cx2", Mode::Page, "![dark](d.svg#gh-dark-mode-only)\n\n![light](l.svg#gh-light-mode-only)\n\nunder\n");
    settle(&mut h, 1500);
    let y = painted(&h).into_iter().find(|p| p.0 == "under").expect("test setup").1.top();
    assert!(y < 300.0, "both pictures are shown, that for dark and that for light: the text below is at {y:.0}");
}
/// The cross of a tab with the keyboard on it looks different.
#[test]
fn cx3_the_keyboard_at_the_cross_of_a_tab() {
    let mut h = win(vec![file("cx3", "name00.txt", "x\n"), file("cx3", "page.md", "words\n")], 900.0, 600.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    let r = find(&h, "Close name00.txt").expect("test setup").rect;
    let small = |h: &H| shapes(h).into_iter().filter(|(s, _)| { let b = s.visual_bounding_rect(); b.is_positive() && b.width() < 40.0 && b.intersects(r.shrink(4.0)) }).count();
    let before = small(&h);
    assert!(tab_to(&mut h, Role::Button, "Close name00.txt"), "test setup");
    assert!(small(&h) > before, "the keyboard is at the cross of name00.txt, Enter closes it, and nothing shows that");
}

/// Typing goes back to the best match; it must be in sight, as Enter runs it.
#[test]
fn cx4_the_chosen_command_is_in_sight() {
    let mut h = win(vec![file("cx4", "a.txt", "one\n")], 1000.0, 700.0);
    key(&mut h, CS, Key::P);
    for _ in 0..45 {
        press(&mut h, N, Key::ArrowDown);
    }
    h.run_steps(60);
    // The marked row, as far as it can be seen.
    let seen = |h: &H| {
        let t = &h.state().theme;
        let color = mix(t.card, t.accent, 0.18);
        shapes(h).iter().any(|(s, clip)| matches!(s, egui::Shape::Rect(r) if r.fill == color && r.rect.width() > 400.0 && r.rect.intersect(*clip).height() > 25.0))
    };
    assert!(seen(&h), "test setup");
    typ(&mut h, "e");
    h.run_steps(60);
    assert!(h.state().palette.as_ref().is_some_and(|p| p.2 == 0), "test setup");
    assert!(seen(&h), "after going down in the list of commands and typing a letter, the marked one is not in sight; Enter would run it. In sight: {:?}", painted(&h).into_iter().filter(|p| p.1.left() > 220.0 && p.1.left() < 232.0 && p.1.top() > 110.0 && p.1.top() < 470.0).map(|p| p.0).take(3).collect::<Vec<_>>());
}
/// How wide the words of the page are on the screen, in pixels.
fn page_pixels(h: &H) -> f32 {
    shapes(h).into_iter().find_map(|(s, _)| if let egui::Shape::Text(t) = s { (t.galley.text() == WORDS).then(|| t.galley.size().x) } else { None }).expect("test setup: no words") * h.ctx.pixels_per_point()
}
/// The text has a size of its own, on the page as well.
#[test]
fn cx5_large_menus_and_the_size_of_the_page() {
    let mut h = page_of("cx5a", Mode::Page, TEXT);
    let before = page_pixels(&h);
    let mut bad = Vec::new();
    for s in [60.0, 150.0, 200.0, 300.0] {
        h.state_mut().settings.ui_font_size = 13.5 * s / 100.0;
        both_rest(&mut h);
        let now = page_pixels(&h);
        if (now / before - 1.0).abs() > 0.2 {
            bad.push(format!("menus at {s} %: {now:.0} pixels"));
        }
    }
    assert!(bad.is_empty(), "the words of the page are {before:.0} pixels wide at 100 %, and only the size of the menus was changed: {bad:?}");
}
#[test]
fn cx5_larger_text_on_the_page_with_large_menus() {
    let mut h = page_of("cx5b", Mode::Page, TEXT);
    h.state_mut().settings.ui_font_size = 27.0;
    both_rest(&mut h);
    let before = page_pixels(&h);
    for _ in 0..5 {
        key(&mut h, C, Key::Equals);
    }
    both_rest(&mut h);
    assert_eq!(h.state().settings.editor.font_size, 19.0, "test setup");
    assert!(page_pixels(&h) > before * 1.1, "menus at 200 %, Ctrl and plus five times on the page: the words were {before:.0} pixels wide and are {:.0}", page_pixels(&h));
}
#[test]
fn cx5_guard_larger_and_smaller_text() {
    let mut h = page_of("cx5c", Mode::Page, TEXT);
    let mut last = page_pixels(&h);
    for _ in 0..3 {
        for _ in 0..3 {
            key(&mut h, C, Key::Equals);
        }
        both_rest(&mut h);
        assert!(page_pixels(&h) > last * 1.05, "{last} -> {}, the text is {}", page_pixels(&h), h.state().settings.editor.font_size);
        last = page_pixels(&h);
    }
    key(&mut h, C, Key::Num0);
    for _ in 0..8 {
        key(&mut h, C, Key::Minus);
    }
    both_rest(&mut h);
    assert!(page_pixels(&h) > 80.0, "too small to read: {}", page_pixels(&h));
}
