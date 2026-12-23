//! Proofs for round 15, letter c, driven through the real window (headless).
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
fn wheel(h: &mut H, at: egui::Pos2, y: f32) {
    h.event(egui::Event::PointerMoved(at));
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, y), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
    h.run_steps(12);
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
/// A press of a key or button, frame by frame; a wish to copy or cut comes back as in the real window.
fn sent(h: &mut H, e: egui::Event) -> Vec<String> {
    let mut all = Vec::new();
    h.event(e);
    for _ in 0..6 {
        h.run_steps(1);
        let out = h.output();
        let asked = |w: egui::ViewportCommand| out.viewport_output.values().any(|v| v.commands.contains(&w));
        let next = if asked(egui::ViewportCommand::RequestCopy) { Some(egui::Event::Copy) } else if asked(egui::ViewportCommand::RequestCut) { Some(egui::Event::Cut) } else if asked(egui::ViewportCommand::RequestPaste) { Some(egui::Event::Paste("PASTED".into())) } else { None };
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
const OTHER: &str = "# Other\n\nquite another text in this file\n\nmore\n";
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
/// What the page of a.md shows of `![[b#^name]]`, and where a link to it leads.
/// A key pressed and let go: what is on the clipboard after it.
fn kd(h: &mut H, m: Modifiers, k: Key) -> Option<String> {
    let mut all = Vec::new();
    for pressed in [true, false] {
        all.extend(sent(h, egui::Event::Key { key: k, physical_key: None, pressed, repeat: false, modifiers: m }));
    }
    all.pop()
}
/// Text that is seen marked, below the tabs: what stands on the ground of a selection.
fn seen_marked(h: &H) -> String {
    let ground = h.ctx.global_style().visuals.selection.bg_fill;
    let mut out = Vec::new();
    for (s, clip) in shapes(h) {
        let egui::Shape::Text(t) = s else { continue };
        for row in &t.galley.rows {
            let v: Vec<_> = row.visuals.mesh.vertices.iter().filter(|v| v.color == ground).map(|v| v.pos.x).collect();
            let (a, b) = v.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
            let at = t.pos + row.pos.to_vec2();
            if a < b && clip.contains(pos2(at.x + a + 1.0, at.y + 5.0)) && at.y > 105.0 {
                out.push((at.y as i32, row.glyphs.iter().filter(|g| (a - 0.1..b - 0.1).contains(&g.pos.x)).map(|g| g.chr).collect::<String>()));
            }
        }
    }
    out.sort();
    out.into_iter().map(|o| o.1).collect::<Vec<_>>().join("|")
}
fn mark_words(h: &mut H) {
    mark(h, (WORDS, 2.0), (WORDS, 90.0));
    assert_eq!(seen_marked(h), "some words", "test setup");
}
/// An item of a menu that is open, chosen by keyboard.
fn choose(h: &mut H, item: &str, by: Key) -> Option<String> {
    for _ in 0..40 {
        if focused(h).name.starts_with(item) {
            return kd(h, N, by);
        }
        key(h, N, Key::Tab);
    }
    panic!("test setup: never at {item:?}, menu open: {}, at {:?}", menu_open(h), focused(h));
}
fn by_keys(h: &mut H, item: &str, by: Key) -> Option<String> {
    key(h, N, Key::F10);
    key(h, N, Key::ArrowRight);
    key(h, N, Key::Enter);
    assert!(menu_open(h), "test setup");
    choose(h, item, by)
}
fn tool(h: &mut H, name: &str) -> Option<String> {
    let p = items(h).into_iter().find(|i| i.role == Role::Button && i.name == name && i.rect.top() < 70.0).expect("test setup: no button").rect.center();
    click_and_copy(h, p)
}

// ------------------------------------------------------------------ 1: the clipboard from menus used by keyboard

const LINES: &str = "one two three\nfour\n";
#[derive(Clone, Copy, Debug, PartialEq)]
enum Menu {
    EditKeys,
    EditSpace,
    TextMenuKeys,
    List,
    EditMouse,
    Tools,
}
fn use_menu(h: &mut H, by: Menu, what: &str) -> Option<String> {
    match by {
        Menu::EditKeys => by_keys(h, what, Key::Enter),
        Menu::EditSpace => by_keys(h, what, Key::Space),
        Menu::TextMenuKeys => {
            key(h, Modifiers::SHIFT, Key::F10);
            h.run_steps(5);
            choose(h, what, Key::Enter)
        }
        Menu::List => by_list(h, &what.to_lowercase()),
        Menu::EditMouse | Menu::Tools => {
            let p = if by == Menu::Tools {
                items(h).into_iter().find(|i| i.role == Role::Button && i.name == what && i.rect.top() < 70.0).expect("test setup: no button").rect.center()
            } else {
                let m = items(h).into_iter().find(|i| i.name == "Edit" && i.rect.top() < 30.0).expect("test setup: no menu").rect.center();
                click(h, m);
                in_menu(h, what).expect("test setup: not in the menu").rect.center()
            };
            h.run_steps(40);
            mouse(h, p, None);
            let mut all = sent(h, egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: N });
            all.extend(sent(h, egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: N }));
            all.pop()
        }
    }
}
fn for_the_text(all: &[Menu], folder: &str) {
    let mut bad = Vec::new();
    for by in all {
        for (what, copied, left) in [("Cut", Some("one"), " two three\nfour\n"), ("Copy", Some("one"), LINES), ("Paste", None, "PASTED two three\nfour\n")] {
            let mut h = win(vec![file(&format!("{folder}{by:?}{what}"), "a.txt", LINES)], 1100.0, 700.0);
            h.state_mut().doc_mut().select(0, 3);
            h.run_steps(5);
            let got = use_menu(&mut h, *by, what);
            h.run_steps(5);
            if got.as_deref() != copied || text(&h) != left {
                bad.push(format!("{what} by {by:?}: copied {got:?}, the text is {:?}", text(&h)));
            }
        }
    }
    assert!(bad.is_empty(), "“one” is selected in the text: {bad:#?}");
}
#[test]
fn c1_clipboard_from_menus_by_keyboard() {
    for_the_text(&[Menu::EditKeys, Menu::EditSpace, Menu::TextMenuKeys], "c15a");
}
#[test]
fn c1_guard_clipboard_by_mouse_and_list() {
    for_the_text(&[Menu::List, Menu::EditMouse, Menu::Tools], "c15b");
}
/// The find field has the keyboard, with its word selected; then a menu.
fn for_a_field(all: &[Menu], folder: &str) {
    let mut bad = Vec::new();
    for by in all {
        for (what, copied, left) in [("Cut", Some("three"), ""), ("Copy", Some("three"), "three"), ("Paste", None, "PASTED")] {
            let mut h = win(vec![file(&format!("{folder}{by:?}{what}"), "a.txt", LINES)], 1100.0, 700.0);
            key(&mut h, C, Key::F);
            typ(&mut h, "three");
            key(&mut h, C, Key::A);
            let got = use_menu(&mut h, *by, what);
            h.run_steps(5);
            let word = h.state().search.query.text.clone();
            if got.as_deref() != copied || text(&h) != LINES || word != left {
                bad.push(format!("{what} by {by:?}: copied {got:?}, in the field {word:?}, the text is {:?}", text(&h)));
            }
        }
    }
    assert!(bad.is_empty(), "the find field had the keyboard, “three” is selected in it: {bad:#?}");
}
#[test]
fn c1_a_field_and_menus_by_keyboard() {
    for_a_field(&[Menu::EditKeys, Menu::List], "c15c");
}
#[test]
fn cx3_a_field_and_menus_by_mouse() {
    for_a_field(&[Menu::EditMouse, Menu::Tools], "c15d");
}
/// Words marked on the page, and the menus by keyboard.
#[test]
fn c1_words_on_the_page_and_menus_by_keyboard() {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        for by in [Menu::EditKeys, Menu::List] {
            for what in ["Copy", "Cut"] {
                let mut h = page_of(&format!("c15e{mode:?}{by:?}{what}"), mode, TEXT);
                mark_words(&mut h);
                let got = use_menu(&mut h, by, what);
                if got.as_deref() != Some("some words") || text(&h) != TEXT {
                    bad.push(format!("{mode:?}, {what} by {by:?}: {got:?}, the text begins {:?}", text(&h).chars().take(12).collect::<String>()));
                }
            }
        }
    }
    assert!(bad.is_empty(), "“some words” is marked on the page: {bad:#?}");
}
/// Select All in every way, then Copy: all of what one is in.
#[test]
fn c1_guard_select_all_for_the_text() {
    let mut bad = Vec::new();
    for by in [Menu::EditKeys, Menu::TextMenuKeys, Menu::List, Menu::EditMouse] {
        let mut h = win(vec![file(&format!("c15f{by:?}"), "a.txt", LINES)], 1100.0, 700.0);
        use_menu(&mut h, by, "Select All");
        let got = clip(&mut h, egui::Event::Copy);
        if got.as_deref() != Some(LINES) {
            bad.push(format!("{by:?}: {got:?}"));
        }
    }
    assert!(bad.is_empty(), "Select All, then Ctrl+C: {bad:#?}");
}

// ------------------------------------------------------------------ 2, 3, 8, 9: who owns what is marked on the page

const ENDS_NOTHING: [&str; 17] = [
    "scroll bar of the page", "scroll bar of the text", "status bar", "beside the tabs", "beside the tools", "the line between text and page", "the wheel", "a smaller window",
    "Alt+Z", "F11", "F10", "F10, Escape", "menu Edit, Escape", "right button, Escape", "the list of commands, Escape", "settings, Escape", "folder panel, empty place",
];
fn do_it(h: &mut H, how: &str) {
    let w = window(h);
    match how {
        "scroll bar of the page" => {
            drag(h, pos2(w.right() - 3.0, 140.0), pos2(w.right() - 3.0, 330.0));
            h.run_steps(20);
        }
        "scroll bar of the text" => {
            let x = (w.width() * h.state().settings.split_ratio).round() - 10.0;
            drag(h, pos2(x, 150.0), pos2(x, 300.0));
        }
        "status bar" => click(h, pos2(400.0, w.bottom() - 10.0)),
        "beside the tabs" => click(h, pos2(w.right() - 100.0, 85.0)),
        "beside the tools" => {
            let all: Vec<_> = items(h).into_iter().filter(|i| i.role == Role::Button && i.rect.top() < 48.0 && i.rect.bottom() > 48.0).map(|i| i.rect.x_range().expand(1.0)).collect();
            let far = |x: f32| all.iter().map(|r| (r.min - x).max(x - r.max)).fold(f32::MAX, f32::min);
            let x = (20..w.right() as i32 - 20).map(|x| x as f32).max_by(|a, b| far(*a).total_cmp(&far(*b))).expect("test setup");
            assert!(far(x) > 10.0, "test setup: no room");
            click(h, pos2(x, 48.0));
        }
        "the line between text and page" => {
            // From where it is: it may have been moved before.
            let x = (w.width() * h.state().settings.split_ratio).round();
            drag(h, pos2(x, 400.0), pos2(if x < w.center().x { x + 40.0 } else { x - 40.0 }, 400.0));
        }
        "the wheel" => (0..8).for_each(|_| wheel(h, pos2(w.right() - 200.0, 400.0), -100.0)),
        "a smaller window" => {
            h.set_size(vec2(1000.0, 650.0));
            h.run_steps(20);
        }
        "Alt+Z" => key(h, Modifiers::ALT, Key::Z),
        "F11" => key(h, N, Key::F11),
        "F10" => key(h, N, Key::F10),
        "F10, Escape" => {
            key(h, N, Key::F10);
            key(h, N, Key::Enter);
            assert!(menu_open(h), "test setup");
            key(h, N, Key::Escape);
        }
        "menu Edit, Escape" => {
            let m = items(h).into_iter().find(|i| i.name == "Edit" && i.rect.top() < 30.0).unwrap().rect.center();
            click(h, m);
            assert!(menu_open(h), "test setup");
            key(h, N, Key::Escape);
        }
        "right button, Escape" => {
            click_with(h, pos2(w.right() - 60.0, 400.0), egui::PointerButton::Secondary);
            assert!(menu_open(h), "test setup");
            key(h, N, Key::Escape);
        }
        "the list of commands, Escape" => {
            key(h, CS, Key::P);
            typ(h, "z");
            key(h, N, Key::Escape);
            if h.state().palette.is_some() {
                key(h, N, Key::Escape);
            }
            assert!(h.state().palette.is_none(), "test setup");
        }
        "settings, Escape" => {
            key(h, C, Key::Comma);
            assert!(h.state().asking(), "test setup");
            key(h, N, Key::Escape);
            assert!(!h.state().asking(), "test setup");
        }
        "folder panel, empty place" => {
            let d = dir(h.state().doc().path.as_ref().unwrap());
            h.state_mut().set_folder(Some(d));
            both_rest(h);
            click(h, pos2(80.0, w.bottom() - 100.0));
        }
        _ => panic!("{how}"),
    }
    h.run_steps(5);
}
fn ends_nothing(mode: Mode, folder: &str, part: usize) {
    let mut bad = Vec::new();
    for (i, how) in ENDS_NOTHING.iter().enumerate().filter(|(i, _)| i % 2 == part) {
        if mode == Mode::Page && matches!(*how, "scroll bar of the text" | "the line between text and page") {
            continue;
        }
        let (mut h, t) = long(&format!("{folder}{i}"), mode);
        mark_words(&mut h);
        do_it(&mut h, how);
        let seen = seen_marked(&h);
        let copied = clip(&mut h, egui::Event::Copy);
        let cut = clip(&mut h, egui::Event::Cut);
        // Out of sight nothing can be seen marked.
        if copied.as_deref() != Some("some words") || cut.as_deref() != Some("some words") || text(&h) != t || seen != "some words" && on_page(&h, WORDS) {
            bad.push(format!("{how}: seen marked {seen:?}, Ctrl+C {copied:?}, Ctrl+X {cut:?}, the text begins {:?}", text(&h).chars().take(10).collect::<String>()));
        }
    }
    assert!(bad.is_empty(), "{mode:?}: “some words” is marked on the page; this has nothing to do with it: {bad:#?}");
}
#[test]
fn c2_what_ends_nothing_beside_the_text_1() {
    ends_nothing(Mode::Beside, "c15g", 0);
}
#[test]
fn c2_what_ends_nothing_beside_the_text_2() {
    ends_nothing(Mode::Beside, "c15h", 1);
}
#[test]
fn c2_what_ends_nothing_in_the_reading_view() {
    ends_nothing(Mode::Page, "c15i", 0);
    ends_nothing(Mode::Page, "c15j", 1);
}
/// What does end it, on purpose.
#[test]
fn c2_guard_what_ends_it() {
    let mut bad = Vec::new();
    for how in ["a click on the page", "Escape", "a click in the text", "typing", "an arrow key", "Ctrl+A in the text", "the find bar"] {
        let mut h = page_of(&format!("c15k{}", how.replace([' ', '+'], "")), Mode::Beside, TEXT);
        mark_words(&mut h);
        match how {
            "a click on the page" => click(&mut h, pos2(900.0, 500.0)),
            "Escape" => key(&mut h, N, Key::Escape),
            "a click in the text" => click(&mut h, pos2(200.0, 500.0)),
            "typing" => typ(&mut h, "x"),
            "an arrow key" => key(&mut h, N, Key::ArrowDown),
            "Ctrl+A in the text" => key(&mut h, C, Key::A),
            _ => key(&mut h, C, Key::F),
        }
        // Those selected in the text now are another thing.
        let got = clip(&mut h, egui::Event::Copy);
        if on_side(&h, (550.0, 1100.0), WORDS).is_some() && seen_marked(&h).contains("some words|") || seen_marked(&h) == "some words" || got.as_deref() == Some("some words") {
            bad.push(format!("{how}: marked {:?}, Ctrl+C {got:?}", seen_marked(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Cut takes a line only when the text was used last.
#[test]
fn cx1_cut_takes_no_line_after_the_page() {
    let mut bad = Vec::new();
    for how in ["a click on the page", "marked, then Escape", "marked, then a click on the page"] {
        for by in ["Ctrl+X", "Edit", "toolbar"] {
            let mut h = page_of(&format!("c15l{}{by}", how.replace([' ', ','], "")), Mode::Beside, TEXT);
            if how.starts_with("marked") {
                mark_words(&mut h);
            }
            if how.ends_with("Escape") { key(&mut h, N, Key::Escape) } else { click(&mut h, pos2(900.0, 500.0)) }
            let got = match by {
                "Ctrl+X" => clip(&mut h, egui::Event::Cut),
                "Edit" => from_menu(&mut h, "Edit", "Cut"),
                _ => tool(&mut h, "Cut"),
            };
            if text(&h) != TEXT {
                bad.push(format!("{how}, {by}: {got:?} was taken out of the text"));
            }
        }
    }
    assert!(bad.is_empty(), "nothing is selected and the page was used last: {bad:#?}");
}
/// Ticking a box changes the text, but the page was used.
#[test]
fn cx1_cut_takes_no_line_after_a_box() {
    let mut h = page_of("c15K", Mode::Beside, "# Title\n\n- [ ] milk\n");
    let x = window(&h).center().x;
    let r = painted(&h).into_iter().find(|p| p.0.trim().ends_with("milk") && p.1.left() > x).expect("test setup").1;
    click(&mut h, r.left_center() - vec2(13.0, 0.0));
    both_rest(&mut h);
    let t = text(&h);
    assert!(t.contains("[x] milk"), "test setup: {t:?}");
    let got = clip(&mut h, egui::Event::Cut);
    assert_eq!(text(&h), t, "a box was ticked on the page, then Ctrl+X: {got:?} was taken out of the text");
}
/// Going to a line is something done in the text.
#[test]
fn cx1_guard_a_line_gone_to_is_cut() {
    let mut h = page_of("c15L", Mode::Beside, TEXT);
    click(&mut h, pos2(900.0, 500.0));
    key(&mut h, C, Key::G);
    typ(&mut h, "3");
    key(&mut h, N, Key::Enter);
    assert_eq!(clip(&mut h, egui::Event::Cut).as_deref(), Some("some words on the page here\n"));
}
/// A line is still cut where the text was used last, also right after the start.
#[test]
fn cx1_guard_lines_are_cut() {
    let mut h = win(vec![file("c15m", "a.txt", LINES)], 1100.0, 700.0);
    assert_eq!(clip(&mut h, egui::Event::Cut).as_deref(), Some("one two three\n"));
    key(&mut h, C, Key::F);
    key(&mut h, N, Key::Escape);
    assert_eq!((clip(&mut h, egui::Event::Cut).as_deref(), text(&h).as_str()), (Some("four\n"), ""));
    // Beside a page: once one is in the text again, by mouse, key or command.
    for how in ["click", "key", "typing", "command", "tab"] {
        let mut h = two_tabs(&format!("c15n{how}"), Mode::Beside);
        h.state_mut().docs[1].select(0, 0);
        mark_words(&mut h);
        click(&mut h, pos2(900.0, 500.0));
        match how {
            "click" => click(&mut h, pos2(200.0, 119.0)),
            "key" => key(&mut h, N, Key::ArrowDown),
            "typing" => typ(&mut h, "x"),
            "command" => {
                h.state_mut().actions.push(Action::Cmd(Cmd::Duplicate));
                h.run_steps(5);
            }
            _ => key(&mut h, C, Key::Tab),
        }
        let before = text(&h);
        let got = clip(&mut h, egui::Event::Cut);
        assert!(got.is_some() && text(&h).len() < before.len(), "{how}: {got:?}");
    }
}
/// Escape ended it; the list of commands is opened and closed.
#[test]
fn c3_old_marks_stay_gone() {
    let mut bad = Vec::new();
    for other in [false, true] {
        for mode in [Mode::Page, Mode::Beside] {
            let mut h = two_tabs(&format!("c15o{other}{mode:?}"), mode);
            mark_words(&mut h);
            let on = line_at(&h, WORDS).left_center() + vec2(40.0, 0.0);
            assert_eq!(copy_by(&mut h, Way::PageMenu, on).as_deref(), Some("some words"), "test setup");
            key(&mut h, N, Key::Escape);
            assert_eq!(seen_marked(&h), "", "test setup");
            if other {
                key(&mut h, C, Key::Tab);
                both_rest(&mut h);
                h.state_mut().doc_mut().select(0, 0);
                h.run_steps(3);
            }
            key(&mut h, CS, Key::P);
            key(&mut h, N, Key::Escape);
            h.run_steps(5);
            let (seen, got) = (seen_marked(&h), clip(&mut h, egui::Event::Copy));
            let words = |g: &str| g == "some words" || g.starts_with("quite") && g.len() < 20;
            if !seen.is_empty() || got.as_deref().is_some_and(words) {
                bad.push(format!("{mode:?}, in {}: marked again {seen:?}, Ctrl+C {got:?}", h.state().doc().title()));
            }
        }
    }
    assert!(bad.is_empty(), "the marking was ended with Escape; then the list of commands was opened and closed: {bad:#?}");
}
#[test]
fn c8_words_in_a_question() {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        let mut h = page_of(&format!("c15p{mode:?}"), mode, TEXT);
        mark_words(&mut h);
        h.state_mut().asks.push(Ask::Open { target: "/home/x/program.sh".into(), folder: Some("/home/x".into()), runnable: false });
        h.run_steps(20);
        let r = rect_of(&h, "/home/x/program.sh");
        drag(&mut h, r.left_center() + vec2(1.0, 0.0), r.right_center() - vec2(1.0, 0.0));
        let got = clip(&mut h, egui::Event::Copy);
        if !got.as_deref().is_some_and(|g| g.len() > 10 && "/home/x/program.sh".contains(g)) {
            bad.push(format!("{mode:?}: {got:?}"));
        }
        assert_eq!(text(&h), TEXT);
    }
    assert!(bad.is_empty(), "the address in the question was marked last: {bad:#?}");
}
/// Words marked in a banner: the menus and tools copy them and cut no line.
#[test]
fn c8_guard_words_in_a_banner() {
    let mut bad = Vec::new();
    for by in ["Ctrl", "Edit", "toolbar"] {
        for what in ["Copy", "Cut"] {
            let mut h = win(vec![file(&format!("c15q{by}{what}"), "a.txt", LINES)], 1100.0, 700.0);
            h.state_mut().doc_mut().no_write = true;
            h.run_steps(3);
            let r = begins(&h, "You may read this file").expect("test setup").rect;
            drag(&mut h, r.left_center() + vec2(2.0, 0.0), r.left_center() + vec2(90.0, 0.0));
            let got = match by {
                "Ctrl" => clip(&mut h, if what == "Cut" { egui::Event::Cut } else { egui::Event::Copy }),
                "Edit" => from_menu(&mut h, "Edit", what),
                _ => tool(&mut h, what),
            };
            if !got.as_deref().is_some_and(|g| g.len() > 3 && "You may read this file, but".contains(g)) || text(&h) != LINES {
                bad.push(format!("{what} by {by}: {got:?}, text {:?}", text(&h)));
            }
        }
    }
    assert!(bad.is_empty(), "words of the banner are marked: {bad:#?}");
}

/// Who owns what Copy and Cut are for.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Own {
    /// The text: the line of the cursor, or what is selected.
    Text,
    Selected,
    Words,
    /// The page was used last, nothing is marked there.
    Page,
}
/// Random clicks, keys, menus, tabs, scroll bars, dialogs, against a small model.
fn random(mode: Mode, seeds: std::ops::Range<u64>) {
    let mut bad = Vec::new();
    for seed in seeds {
        let mut x = seed * 7919 + 13;
        let mut dice = |n: usize| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as usize % n
        };
        let (mut h, _) = long(&format!("c15r{mode:?}{seed}"), mode);
        let one = h.state().doc().path.clone().unwrap();
        let other = file(&format!("c15r{mode:?}{seed}"), "z.md", OTHER);
        h.state_mut().open_paths(vec![other, one]);
        both_rest(&mut h);
        assert_eq!(h.state().doc().title(), "a.md", "test setup");
        let mut own = Own::Text;
        // What is selected in the text stays so, and can be seen beside the page.
        let nothing = |h: &H| if mode == Mode::Beside && h.state().doc().has_selection() { Own::Selected } else { Own::Page };
        // Escape takes back a selection in the text, but that is no work in it.
        let mut page_last = false;
        let mut log = Vec::new();
        for _ in 0..14 {
            let w = window(&h);
            let deed = match dice(if mode == Mode::Page { 14 } else { 20 }) {
                0..=2 => {
                    // Words are marked: they must be in sight.
                    (0..12).for_each(|_| wheel(&mut h, pos2(w.right() - 200.0, 400.0), 400.0));
                    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
                    own = Own::Words;
                    "mark"
                }
                3 => {
                    click(&mut h, pos2(w.right() - 14.0 - 6.0, 500.0));
                    own = nothing(&h);
                    "click on the page"
                }
                4 => {
                    key(&mut h, N, Key::Escape);
                    own = match own {
                        Own::Words => nothing(&h),
                        // It takes back a selection in the text.
                        Own::Selected if mode == Mode::Beside => if page_last { Own::Page } else { Own::Text },
                        o => o,
                    };
                    "Escape"
                }
                5..=11 => {
                    let how = loop {
                        let how = ENDS_NOTHING[dice(ENDS_NOTHING.len())];
                        if how != "folder panel, empty place" && how != "F10" && (mode == Mode::Beside || !how.starts_with("the line b") && how != "scroll bar of the text") {
                            break how;
                        }
                    };
                    do_it(&mut h, how);
                    // The right button was pressed on the page.
                    if how == "right button, Escape" && own == Own::Text {
                        own = Own::Page;
                    }
                    how
                }
                12 => {
                    for name in ["z.md", "a.md"] {
                        if dice(2) == 0 {
                            let p = begins(&h, name).unwrap().rect.left_center() + vec2(20.0, 0.0);
                            click(&mut h, p);
                        } else {
                            key(&mut h, C, Key::Tab);
                        }
                        h.run_steps(20);
                        assert_eq!(h.state().doc().title(), name, "test setup");
                    }
                    own = if nothing(&h) == Own::Selected { Own::Selected } else { Own::Text };
                    "another tab and back"
                }
                13 => {
                    key(&mut h, C, Key::F);
                    key(&mut h, C, Key::A);
                    typ(&mut h, "zzz");
                    key(&mut h, N, Key::Escape);
                    assert!(!h.state().find_open, "test setup");
                    own = if nothing(&h) == Own::Selected { Own::Selected } else { Own::Text };
                    "find bar, Escape"
                }
                14 | 15 => {
                    click(&mut h, pos2(120.0, 300.0));
                    own = Own::Text;
                    "click in the text"
                }
                16 => {
                    key(&mut h, C, Key::A);
                    own = Own::Selected;
                    "Ctrl+A"
                }
                17 => {
                    from_menu(&mut h, "Edit", "Select All");
                    own = Own::Selected;
                    "Select All"
                }
                18 => {
                    key(&mut h, C, Key::Home);
                    typ(&mut h, "x");
                    own = Own::Text;
                    "typing"
                }
                _ => {
                    key(&mut h, C, Key::Home);
                    key(&mut h, N, Key::ArrowDown);
                    own = Own::Text;
                    "keys"
                }
            };
            match deed {
                "mark" | "click on the page" | "right button, Escape" => page_last = true,
                "another tab and back" | "find bar, Escape" | "click in the text" | "Ctrl+A" | "Select All" | "typing" | "keys" => page_last = false,
                _ => {}
            }
            log.push(deed);
            let t = text(&h);
            let d = h.state().doc();
            let mut line = d.rope.line(d.line_of(d.cursor)).to_string();
            if !line.ends_with('\n') {
                line.push('\n');
            }
            let how = dice(4);
            let cut = matches!(own, Own::Words | Own::Page) && dice(2) == 0;
            let what = if cut { "Cut" } else { "Copy" };
            let got = match how {
                0 => from_menu(&mut h, "Edit", what),
                1 => tool(&mut h, what),
                2 => by_keys(&mut h, what, Key::Enter),
                _ => clip(&mut h, if cut { egui::Event::Cut } else { egui::Event::Copy }),
            };
            let right = match own {
                Own::Words => got.as_deref() == Some("some words"),
                Own::Selected => got.as_ref() == Some(&t),
                Own::Text if mode == Mode::Beside => got.as_ref() == Some(&line),
                Own::Text | Own::Page => got.as_deref() != Some("some words"),
            };
            if !right || text(&h) != t || seen_marked(&h) == "some words" && own != Own::Words {
                bad.push(format!("seed {seed}, after {log:?}: {own:?}, {what} (way {how}) gives {:?} of {} letters, selected {:?}, text changed: {}, at {:?}", got.as_ref().map(|g| g.chars().take(30).collect::<String>()), got.as_ref().map_or(0, |g| g.len()), h.state().doc().selection(), text(&h) != t, focused(&h).name));
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{mode:?}: {bad:#?}");
}
#[test]
fn c9_random_1() {
    random(Mode::Beside, 0..7);
}
#[test]
fn c9_random_2() {
    random(Mode::Beside, 7..14);
}
#[test]
fn c9_random_3() {
    random(Mode::Beside, 14..20);
}
#[test]
fn c9_random_4() {
    random(Mode::Page, 20..25);
}
/// The same on both sides of a split window: only the side one is on has it.
#[test]
fn c2_both_sides_of_a_split_window() {
    let mut bad = Vec::new();
    for (sides, mode) in [(Sides::Two, Mode::Page), (Sides::Same, Mode::Page), (Sides::Two, Mode::Beside), (Sides::Same, Mode::Beside)] {
        for side in [0, 1] {
            let mut h = pages(&format!("c15s{sides:?}{mode:?}{side}"), sides, mode, TEXT);
            let at = |h: &H, s: usize| on_side(h, span(sides, mode, s), WORDS).expect("test setup").left_center();
            let p = at(&h, side);
            drag(&mut h, p + vec2(2.0, 0.0), p + vec2(90.0, 0.0));
            let seen = seen_marked(&h);
            click(&mut h, pos2(400.0, 690.0));
            let first = clip(&mut h, egui::Event::Copy);
            let p = at(&h, 1 - side);
            drag(&mut h, p + vec2(2.0, 0.0), p + vec2(36.0, 0.0));
            let (seen2, second) = (seen_marked(&h), tool(&mut h, "Cut"));
            if seen != "some words" || first.as_deref() != Some("some words") || seen2.is_empty() || Some(&seen2) != second.as_ref() || text(&h) != TEXT || seen2 == "some words" {
                bad.push(format!("{sides:?} {mode:?} {side}: {seen:?} {first:?}, then on the other side {seen2:?} {second:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Other programs get it with the middle button, as from every label.
#[test]
fn c2_guard_marked_words_for_the_middle_button() {
    let mut h = page_of("c15M", Mode::Page, TEXT);
    let r = page_line(&h, WORDS).left_center();
    h.run_steps(40);
    mouse(&mut h, r + vec2(2.0, 0.0), None);
    mouse(&mut h, r + vec2(2.0, 0.0), Some((egui::PointerButton::Primary, true)));
    mouse(&mut h, r + vec2(50.0, 0.0), None);
    mouse(&mut h, r + vec2(90.0, 0.0), None);
    h.event(egui::Event::PointerButton { pos: r + vec2(90.0, 0.0), button: egui::PointerButton::Primary, pressed: false, modifiers: N });
    let mut got = None;
    for _ in 0..6 {
        h.run_steps(1);
        for c in &h.output().platform_output.commands {
            if let egui::OutputCommand::TextSelectionSettled(t) = c {
                got = Some(t.clone());
            }
        }
    }
    assert_eq!(got.as_deref(), Some("some words"));
}
/// Marked over lists, tables and code, with parts out of sight, and by two or three clicks.
#[test]
fn c2_guard_what_is_copied() {
    let rows: String = (0..200).map(|i| format!("| cell {i} | two {i} |\n")).collect();
    let list: String = (0..200).map(|i| format!("- item {i}\n")).collect();
    let mut h = page_of("c15t", Mode::Page, &format!("start here\n\n{list}\n| a | b |\n|---|---|\n{rows}\n```\nlet a = 1;\nlet b = 2;\n```\n\nend here\n"));
    let a = page_line(&h, "start here").left_center() + vec2(2.0, 0.0);
    h.run_steps(40);
    mouse(&mut h, a, None);
    mouse(&mut h, a, Some((egui::PointerButton::Primary, true)));
    mouse(&mut h, pos2(400.0, 400.0), None);
    let t = Instant::now();
    while !sees(&h, "end here") && t.elapsed().as_secs() < 25 {
        wheel(&mut h, pos2(400.0, 400.0), -400.0);
    }
    let e = page_line(&h, "end here").right_center() - vec2(1.0, 0.0);
    mouse(&mut h, e, None);
    mouse(&mut h, e, Some((egui::PointerButton::Primary, false)));
    h.run_steps(5);
    let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
    let missing: Vec<String> = (0..200).flat_map(|i| [format!("item {i}"), format!("cell {i} two {i}")]).filter(|w| !got.lines().any(|l| l.trim().replace('\t', " ") == *w)).collect();
    assert!(got.starts_with("start here") && got.trim_end().ends_with("end here") && got.contains("let a = 1;\nlet b = 2;") && missing.is_empty(), "missing {missing:?} in {got:?}");
    // Two clicks mark the word, three the line; Shift goes on from there.
    let mut h = page_of("c15u", Mode::Page, TEXT);
    let p = page_line(&h, WORDS).left_center();
    for (n, want) in [(2, "words"), (3, WORDS)] {
        h.run_steps(40);
        mouse(&mut h, p + vec2(60.0, 0.0), None);
        for _ in 0..n {
            mouse(&mut h, p + vec2(60.0, 0.0), Some((egui::PointerButton::Primary, true)));
            mouse(&mut h, p + vec2(60.0, 0.0), Some((egui::PointerButton::Primary, false)));
        }
        h.run_steps(3);
        assert_eq!((seen_marked(&h).as_str(), clip(&mut h, egui::Event::Copy).as_deref()), (want, Some(want)), "{n} clicks");
    }
    mark_words(&mut h);
    let q = page_line(&h, WORDS).right_center() - vec2(1.0, 0.0);
    h.run_steps(40);
    h.event(egui::Event::PointerMoved(q));
    for pressed in [true, false] {
        h.event_modifiers(egui::Event::PointerButton { pos: q, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::SHIFT }, Modifiers::SHIFT);
        h.run_steps(1);
    }
    h.run_steps(3);
    assert_eq!(clip(&mut h, egui::Event::Copy).as_deref(), Some(WORDS), "a click with Shift goes on with it");
    // From below to above.
    mark(&mut h, ("more of it", 30.0), (WORDS, 60.0));
    let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(WORDS.ends_with(got.lines().next().unwrap_or("?")) && got.contains("\n\nmo"), "{got:?}");
}
/// Links, boxes, folded parts and the button for code still take their clicks.
#[test]
fn c2_guard_clicks_on_the_page() {
    let t = "# T\n\n- [ ] first\n- [ ] second\n\n[to b](b.md)\n\n<details><summary>Fold</summary>\n\nhidden words\n\n</details>\n\n```rust\nlet a = 1;\n```\n";
    let mut h = pages("c15v", Sides::One, Mode::Page, t);
    let r = page_line(&h, "Fold");
    click(&mut h, r.left_center() + vec2(-10.0, 0.0));
    both_rest(&mut h);
    assert!(on_page(&h, "hidden words"));
    let r = page_line(&h, "second");
    click(&mut h, r.left_center() - vec2(13.0, 0.0));
    both_rest(&mut h);
    assert!(text(&h).contains("- [x] second"), "{:?}", text(&h));
    let r = page_line(&h, "let a");
    mouse(&mut h, r.center(), None);
    h.run_steps(5);
    let b = rect_of(&h, "Copy code").center();
    assert_eq!(click_and_copy(&mut h, b).as_deref(), Some("let a = 1;"));
    let r = page_line(&h, "to b");
    click(&mut h, r.center());
    both_rest(&mut h);
    assert_eq!(h.state().doc().title(), "b.md");
}
/// Dragging out of the window goes on marking and scrolls.
#[test]
fn c2_guard_dragged_below_the_window() {
    let (mut h, _) = long("c15w", Mode::Page);
    let a = page_line(&h, WORDS).left_center() + vec2(2.0, 0.0);
    h.run_steps(40);
    mouse(&mut h, a, None);
    mouse(&mut h, a, Some((egui::PointerButton::Primary, true)));
    mouse(&mut h, pos2(300.0, 500.0), None);
    let end = pos2(300.0, window(&h).bottom() + 40.0);
    for _ in 0..120 {
        mouse(&mut h, end, None);
    }
    mouse(&mut h, end, Some((egui::PointerButton::Primary, false)));
    h.run_steps(5);
    let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(got.starts_with("some words") && got.contains("para 15\n"), "{got:?}");
}

// ------------------------------------------------------------------ Select All on the page

#[test]
fn cx2_select_all_on_the_page() {
    let mut bad = Vec::new();
    for by in [Menu::EditMouse, Menu::EditKeys, Menu::List] {
        let (mut h, _) = long(&format!("c15x{by:?}"), Mode::Page);
        use_menu(&mut h, by, "Select All");
        let seen = seen_marked(&h);
        let got = clip(&mut h, egui::Event::Copy).unwrap_or_default();
        if !seen.contains(WORDS) || !got.contains(WORDS) || !got.contains("para 59") {
            bad.push(format!("{by:?}: marked {seen:?}, copied {:?}", got.chars().take(40).collect::<String>()));
        }
    }
    assert!(bad.is_empty(), "reading view, Select All in the menu, then Ctrl+C: {bad:#?}");
}

// ------------------------------------------------------------------ 4: the cross of the find bar

#[test]
fn c4_the_cross_is_in_the_row_of_the_field() {
    let mut bad = Vec::new();
    for (w, size) in [(500.0, 13.5), (700.0, 13.5), (1000.0, 13.5), (1000.0, 10.0), (1000.0, 18.0), (1920.0, 13.5)] {
        let mut h = win(vec![file(&format!("c15y{w}{size}"), "a.txt", LINES)], w, 600.0);
        h.state_mut().settings.ui_font_size = size;
        h.run_steps(20);
        for replace in [false, true] {
            key(&mut h, C, if replace { Key::H } else { Key::F });
            for q in ["", "two", "zzz"] {
                key(&mut h, C, Key::A);
                typ(&mut h, q);
                h.run_steps(10);
                let (x, next) = (rect_of(&h, "Close (Esc)"), rect_of(&h, "Next (Enter)"));
                if (x.center().y - next.center().y).abs() > 4.0 || x.left() < next.right() || !inside(&h, x) {
                    bad.push(format!("window {w}, menus {size}, replace {replace}, {q:?}: the cross at {x:?}, the arrows at {next:?}"));
                }
            }
        }
    }
    assert!(bad.is_empty(), "the cross stands in a row of its own: {bad:#?}");
}

// ------------------------------------------------------------------ 5: embedded items

fn embeds(folder: &str, b: &str, names: &[&str]) -> Vec<String> {
    let p = file(folder, "a.md", names.iter().map(|n| format!("![[b#^{n}]]\n\n")).collect::<String>());
    put(dir(&p).join("b.md"), b);
    let mut h = win(vec![p], 800.0, 700.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    page_words(&h)
}
#[test]
fn c5_a_bullet_below_a_number() {
    let mut bad = Vec::new();
    for (i, b) in ["1. one\n2. two\n   - deep ^in\n3. three\n", "1. one\n   > - deep ^in\n2. two\n", "1. a\n   - b\n     - deep ^in\n2. c\n"].iter().enumerate() {
        let w = embeds(&format!("c15z{i}"), b, &["in"]);
        if w.iter().any(|w| w.ends_with('.')) || !w.iter().any(|w| w == "deep") {
            bad.push(format!("{b:?}: {w:?}"));
        }
    }
    assert!(bad.is_empty(), "![[b#^in]] is a bullet and has no number: {bad:#?}");
}
#[test]
fn c5_guard_numbers_of_items() {
    let has = |w: &[String], n: &str| w.iter().any(|w| w == n);
    let w = embeds("c15A", "1. one\n2. two ^two\n   - deep\n3. three\n", &["two"]);
    assert!(has(&w, "2.") && has(&w, "two") && has(&w, "deep"), "{w:?}");
    let w = embeds("c15B", "- x\n\n  4. a\n  5. b ^b\n- y\n", &["b"]);
    assert!(has(&w, "5."), "{w:?}");
    let w = embeds("c15C", "1. x\n\n   7. a\n   8. b ^b\n2. y\n", &["b"]);
    assert!(has(&w, "8.") && !has(&w, "3."), "{w:?}");
}

// ------------------------------------------------------------------ 6: titles in the contents

fn contents(folder: &str, t: &str) -> Vec<String> {
    let p = file(folder, "a.md", t);
    put(dir(&p).join("p.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"40\"><rect width=\"100\" height=\"40\" fill=\"#c33\"/></svg>");
    let mut h = win(vec![p], 900.0, 700.0);
    key(&mut h, C, Key::E);
    both_rest(&mut h);
    wait(&mut h, |h| h.state().md_preview.settled());
    page_words(&h)
}
#[test]
fn c6_a_break_in_a_title() {
    let w = contents("c15D", "[TOC]\n\n# Tool<br>Version 2\n\n## One  \ntwo\n");
    assert!(w.iter().any(|w| w == "Tool Version 2"), "“# Tool<br>Version 2” stands in the contents: {w:?}");
}
#[test]
fn c6_a_picture_as_title() {
    let w = contents("c15E", "[TOC]\n\n# ![Logo of it](p.svg)\n\n## ![x](p.svg) Name\n");
    assert!(w.iter().any(|w| w == "Logo of it") && w.iter().any(|w| w == "x Name"), "titles with pictures in the contents: {w:?}");
}
/// The names lead there.
#[test]
fn c6_links_to_such_titles() {
    let mut bad = Vec::new();
    for (i, (title, to)) in [("![Logo of it](p.svg)", "logo-of-it"), ("Tool<br>Version 2", "tool-version-2")].iter().enumerate() {
        let p = file(&format!("c15F{i}"), "a.md", format!("[go](#{to})\n\n{}# {title}\n\nbelow it\n\n{}", fill(), fill()));
        put(dir(&p).join("p.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"100\" height=\"40\"/>");
        let mut h = win(vec![p], 900.0, 700.0);
        key(&mut h, C, Key::E);
        both_rest(&mut h);
        let r = page_line(&h, "go");
        click(&mut h, r.center());
        both_rest(&mut h);
        if !on_page(&h, "below it") {
            bad.push(format!("#{to} to “# {title}”"));
        }
    }
    assert!(bad.is_empty(), "these links lead nowhere: {bad:?}");
}
/// Footnotes stay out of the contents and names (round 14).
#[test]
fn c6_guard_footnotes_stay_out() {
    let w = contents("c15G", "[TOC]\n\n# Results[^2] **so** far\n\nx\n\n[^2]: n\n");
    assert!(w.iter().any(|w| w == "Results so far"), "{w:?}");
}

// ------------------------------------------------------------------ 7: the toolbar

#[test]
fn c7_the_toolbar_copies_what_is_marked() {
    let mut bad = Vec::new();
    for mode in [Mode::Page, Mode::Beside] {
        for what in ["Copy", "Cut"] {
            let mut h = page_of(&format!("c15H{mode:?}{what}"), mode, TEXT);
            h.state_mut().settings.editor.copy_line_without_selection = false;
            h.run_steps(5);
            mark_words(&mut h);
            let got = tool(&mut h, what);
            if got.as_deref() != Some("some words") || text(&h) != TEXT {
                bad.push(format!("{mode:?} {what}: {got:?}"));
            }
        }
    }
    assert!(bad.is_empty(), "“some words” is marked on the page, whole lines are not to be copied: {bad:#?}");
}

// ------------------------------------------------------------------ 10: long lists and tables

fn frame_ms(h: &mut H) -> f64 {
    let mut all: Vec<f64> = (0..15)
        .map(|_| {
            let t = Instant::now();
            h.run_steps(1);
            t.elapsed().as_secs_f64() * 1000.0
        })
        .collect();
    all.sort_by(f64::total_cmp);
    all[all.len() / 2]
}
fn slow(folder: &str, body: String) {
    let mut h = page_of(folder, Mode::Page, &format!("{WORDS}\n\n{body}\n\nlast line\n"));
    let rest = frame_ms(&mut h);
    mark_words(&mut h);
    let marked = frame_ms(&mut h);
    println!("{folder}: at rest {rest:.2} ms a frame, with two words marked above it {marked:.2} ms");
    assert!(marked < rest * 5.0 + 3.0, "two words are marked above it: a frame takes {marked:.1} ms, without them {rest:.1} ms");
    assert_eq!(clip(&mut h, egui::Event::Copy).as_deref(), Some("some words"));
}
#[test]
fn c10_a_long_list() {
    slow("c15I", (0..3000).map(|i| format!("- item {i} with *some* `code` and words\n")).collect());
}
#[test]
fn c10_a_long_table() {
    slow("c15J", format!("| a | b | c |\n|---|---|---|\n{}", (0..2000).map(|i| format!("| cell {i} | two {i} | three *x* |\n")).collect::<String>()));
}
