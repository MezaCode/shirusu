//! Proofs for round 16, letter c, driven through the real window (headless).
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

// ------------------------------------------------------------------ 1: the program hangs

/// Runs it beside this thread: if it hangs, the test says so and ends.
fn watched<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .stack_size(64 << 20)
        .spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            let _ = tx.send(r.map_err(|e| e.downcast_ref::<String>().cloned().or(e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()));
        })
        .unwrap();
    match rx.recv_timeout(Duration::from_secs(140)) {
        Ok(Ok(t)) => t,
        Ok(Err(e)) if e.contains("Deadlock") => panic!("{what}: THE PROGRAM HANGS. In a release build it waits for ever; here egui says: {e}"),
        Ok(Err(e)) => panic!("{what}: {e}"),
        Err(_) => panic!("{what}: THE PROGRAM HANGS: no end after 140 s"),
    }
}
fn clicks(h: &mut H, p: egui::Pos2, n: usize) {
    h.run_steps(40);
    mouse(h, p, None);
    for _ in 0..n {
        mouse(h, p, Some((egui::PointerButton::Primary, true)));
        mouse(h, p, Some((egui::PointerButton::Primary, false)));
    }
    h.run_steps(3);
}
const S: Modifiers = Modifiers::SHIFT;
#[test]
fn c1_shift_arrow_after_a_click() {
    let got = watched("reading view, a click on a line, then three times Shift+Right", || {
        let mut h = page_of("c16aa", Mode::Page, TEXT);
        let p = page_line(&h, WORDS).left_center();
        click(&mut h, p + vec2(1.0, 0.0));
        (0..3).for_each(|_| key(&mut h, S, Key::ArrowRight));
        (seen_marked(&h), clip(&mut h, egui::Event::Copy))
    });
    assert_eq!(got, ("som".into(), Some("som".into())));
}
#[test]
fn c1_shift_arrow_with_words_marked() {
    let got = watched("reading view, “some words” marked, then Shift+Left", || {
        let mut h = page_of("c16ab", Mode::Page, TEXT);
        mark_words(&mut h);
        key(&mut h, S, Key::ArrowLeft);
        (seen_marked(&h), clip(&mut h, egui::Event::Copy))
    });
    assert_eq!(got, ("some word".into(), Some("some word".into())));
}
#[test]
fn c1_ctrl_shift_arrow_by_words() {
    let got = watched("reading view, “words” marked by two clicks, then Ctrl+Shift+Right", || {
        let mut h = page_of("c16ac", Mode::Page, TEXT);
        let p = page_line(&h, WORDS).left_center() + vec2(60.0, 0.0);
        clicks(&mut h, p, 2);
        assert_eq!(seen_marked(&h), "words", "test setup");
        key(&mut h, CS, Key::ArrowRight);
        seen_marked(&h)
    });
    assert!(matches!(got.as_str(), "words " | "words on"), "{got:?}");
}
/// Every key with every modifier, with words marked: none hangs the program or changes the text.
#[test]
fn c1_no_key_hangs_the_page_1() {
    all_keys([N, S]);
}
#[test]
fn c1_no_key_hangs_the_page_2() {
    all_keys([C, CS]);
}
#[test]
fn c1_guard_no_key_hangs_with_alt() {
    all_keys([Modifiers::ALT, CA]);
}
fn all_keys(all: [Modifiers; 2]) {
    watched("reading view, words marked, every key there is", move || {
        let t = format!("{TEXT}\n[x](#title)\n\n- [ ] box\n\n{}", fill());
        for m in all {
            let mut h = page_of(&format!("c16ad{}{}{}", m.shift, m.command, m.alt), Mode::Page, &t);
            for k in Key::ALL {
                // Those that open windows of the desktop, end the program, or open and change files.
                if m.command && matches!(k, Key::O | Key::S | Key::Q | Key::P | Key::N | Key::W | Key::K) {
                    continue;
                }
                h.state_mut().docs.iter_mut().for_each(|d| (d.md_reading, d.md_split) = (true, false));
                if h.state().reading() && !h.state().asking() && h.state().palette.is_none() && !menu_open(&h) {
                    wheel(&mut h, pos2(400.0, 400.0), 4000.0);
                    if let Some(p) = painted(&h).into_iter().find(|p| p.0 == WORDS) {
                        let p = p.1.left_center();
                        drag(&mut h, p + vec2(2.0, 0.0), p + vec2(90.0, 0.0));
                    }
                }
                println!("{m:?} {k:?}");
                press(&mut h, m, *k);
                h.run_steps(2);
                h.state_mut().palette = None;
                key(&mut h, N, Key::Escape);
            }
        }
    });
}
/// Beside the text these keys are for the text.
#[test]
fn c1_guard_shift_arrow_beside_the_page() {
    let mut h = page_of("c16ae", Mode::Beside, TEXT);
    mark_words(&mut h);
    key(&mut h, S, Key::ArrowRight);
    assert_eq!(clip(&mut h, egui::Event::Copy).as_deref(), Some("#"));
    let mut h = page_of("c16af", Mode::Page, TEXT);
    key(&mut h, S, Key::ArrowRight);
    assert_eq!(seen_marked(&h), "", "the page was never clicked");
}

/// What is inside of a closure that egui calls while it holds the lock of its context.
fn locked_parts(src: &str) -> Vec<(usize, String)> {
    let calls = regex::Regex::new(r"\.(input|input_mut|input_for|input_mut_for|memory|memory_mut|data|data_mut|output|output_mut|options|options_mut|fonts|fonts_mut|graphics|graphics_mut|tessellation_options|tessellation_options_mut|global_style_mut|all_styles_mut|style_mut_of|accesskit_node_builder|widget_info|with_plugin)\(").unwrap();
    // Neither words of comments nor of texts count.
    let clean = regex::Regex::new(r#"(?m)//[^\n]*|"(?:[^"\\\n]|\\.)*""#).unwrap().replace_all(src, |c: &regex::Captures| " ".repeat(c[0].len())).into_owned();
    let mut out = Vec::new();
    for m in calls.find_iter(&clean) {
        let mut depth = 1;
        let body: String = clean[m.end()..].chars().take_while(|c| { depth += match c { '(' => 1, ')' => -1, _ => 0 }; depth > 0 }).collect();
        if body.contains('|') {
            out.push((clean[..m.start()].matches('\n').count() + 1, body));
        }
    }
    out
}
/// Something in it that asks a context again.
fn asks_again(body: &str) -> bool {
    let param = body.split('|').nth(1).unwrap_or("").trim_start_matches("&mut ").trim().to_string();
    let bad = regex::Regex::new(r"\b(ctx|ui)\b|\.os\(\)|\bself\.\w+\(|\.lock\(|request_repaint|\bresp(onse)?\.(interact|on_|rect_contains)").unwrap();
    let focus = regex::Regex::new(r"(\w+)\.(has_focus|gained_focus|lost_focus|request_focus|surrender_focus|widget_info|contains_pointer)\(").unwrap();
    bad.is_match(body) || focus.captures_iter(body).any(|c| c[1] != *param)
}
/// The whole class of no. 1, found without running into it.
#[test]
fn cx1_no_context_inside_its_own_lock() {
    assert!(locked_parts("a.input(|i| {\n for e in &i.events { c.on_key_press(ui.ctx().os(), e) } })").iter().all(|p| asks_again(&p.1)), "test setup");
    assert!(locked_parts("ctx.memory(|m| r.has_focus())").iter().all(|p| asks_again(&p.1)) && !locked_parts("ctx.memory(|m| m.has_focus(id))").iter().any(|p| asks_again(&p.1)), "test setup");
    let (mut n, mut bad) = (0, Vec::new());
    for f in std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")).unwrap() {
        let p = f.unwrap().path();
        let name = p.file_name().unwrap().to_string_lossy().into_owned();
        if name.starts_with("regress") || !name.ends_with(".rs") {
            continue;
        }
        for (line, body) in locked_parts(&std::fs::read_to_string(&p).unwrap()) {
            n += 1;
            if asks_again(&body) {
                bad.push(format!("{name}:{line}: {}", body.split_whitespace().collect::<Vec<_>>().join(" ")));
            }
        }
    }
    assert!(n > 100, "test setup: only {n}");
    println!("{n} closures");
    assert!(bad.is_empty(), "egui holds the lock of its context while it calls these, and they ask it again. The program would hang there: {bad:#?}");
}

// ------------------------------------------------------------------ 2: marks of a page that is not shown

fn cc(h: &mut H) -> Option<String> {
    clip(h, egui::Event::Copy)
}
fn view(h: &mut H, m: Modifiers) {
    key(h, m, Key::E);
    both_rest(h);
}
fn by(h: &mut H, how: &str, what: &str) -> Option<String> {
    match how {
        "keys" => clip(h, if what == "Cut" { egui::Event::Cut } else { egui::Event::Copy }),
        "Edit" => from_menu(h, "Edit", what),
        _ => tool(h, what),
    }
}
#[test]
fn c2_the_text_after_the_page() {
    let mut bad = Vec::new();
    // Words selected in the text, a look at the page and something marked there, then back.
    for (mode, back) in [(Mode::Page, C), (Mode::Beside, CS)] {
        for how in ["keys", "Edit", "toolbar"] {
            for what in ["Copy", "Cut"] {
                for selected in [true, false] {
                    let mut h = page_of(&format!("c16b{mode:?}{how}{what}{selected}"), mode, TEXT);
                    h.state_mut().doc_mut().select(9, if selected { 19 } else { 9 });
                    h.run_steps(5);
                    mark(&mut h, ("more of it", 2.0), ("more of it", 60.0));
                    assert!(!seen_marked(&h).is_empty(), "test setup");
                    view(&mut h, back);
                    assert!(!h.state().reading() && !h.state().split(), "test setup");
                    let got = by(&mut h, how, what);
                    let want = if selected { "some words" } else { "some words on the page here\n" };
                    if got.as_deref() != Some(want) || (what == "Cut") != (text(&h) == TEXT.replacen(want, "", 1)) {
                        bad.push(format!("from {mode:?}, {what} by {how}, selected {selected}: {got:?} in place of {want:?}, said {:?}", said(&h)));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "only the plain text is shown, something was marked on the page before: {bad:#?}");
}
/// The same page stays in sight: what is marked on it stays.
#[test]
fn c2_guard_marks_stay_with_the_page() {
    for (mode, to) in [(Mode::Beside, C), (Mode::Page, CS)] {
        let mut h = page_of(&format!("c16c{mode:?}"), mode, TEXT);
        mark_words(&mut h);
        view(&mut h, to);
        assert!(h.state().reading() != (mode == Mode::Page) && h.state().reading() | h.state().split(), "test setup");
        assert_eq!((seen_marked(&h).as_str(), cc(&mut h).as_deref()), ("some words", Some("some words")), "from {mode:?}");
    }
}

// ------------------------------------------------------------------ 3: copied tables

fn all_copied(folder: &str, t: &str) -> String {
    let mut h = page_of(folder, Mode::Page, t);
    from_menu(&mut h, "Edit", "Select All");
    cc(&mut h).unwrap_or_default()
}
#[test]
fn c3_cells_do_not_grow_together() {
    let rows = [("Gas", "-5"), ("Mail", "@bob"), ("Monday", "(closed)"), ("Tuesday", "$12"), ("Path", "/etc"), ("Q", "\"yes\""), ("Tag", "#tag"), ("plain", "word")];
    let t = all_copied("c16d", &format!("| A | B |\n|---|---|\n{}", rows.iter().map(|r| format!("| {} | {} |\n", r.0, r.1)).collect::<String>()));
    let bad: Vec<_> = rows.iter().filter(|r| !t.lines().any(|l| l.split_whitespace().eq([r.0, r.1]))).collect();
    assert!(bad.is_empty(), "copied {t:?}: the cells of these rows are not apart: {bad:?}");
}
#[test]
fn c3_no_empty_lines_between_rows() {
    let t = all_copied("c16e", "before\n\n| a | b |\n|---|---|\n| c | d |\n| e | f |\n\nafter\n");
    let v: Vec<String> = t.trim().lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect();
    assert_eq!(v, ["before", "", "a b", "c d", "e f", "", "after"], "{t:?}");
}
/// If tabs come between cells, for spreadsheets, an empty cell must keep its place.
#[test]
fn c3_guard_empty_cells() {
    let t = all_copied("c16f", "| a | b | c |\n|---|---|---|\n| one | | three |\n");
    let l = t.lines().find(|l| l.starts_with("one")).unwrap_or_else(|| panic!("{t:?}"));
    assert!(l.ends_with("three") && (!l.contains('\t') || l == "one\t\tthree"), "{t:?}");
}
/// Text in one line is copied as it stands there.
#[test]
fn c3_guard_sentences() {
    let t = all_copied("c16g", "Say **yes**, or `no` (*now*)-ish.\n\nnext one\n\n- a\n- b\n");
    assert_eq!(t.trim(), "Say yes, or no (now)-ish.\n\nnext one\n\na\nb");
}

// ------------------------------------------------------------------ 4: Select All with a field

#[test]
fn c4_select_all_in_a_field() {
    let mut bad = Vec::new();
    for reading in [false, true] {
        for by in [Menu::EditMouse, Menu::EditKeys, Menu::List] {
            let mut h = win(vec![file(&format!("c16h{by:?}{reading}"), "a.md", LINES)], 1100.0, 700.0);
            if reading {
                view(&mut h, C);
            }
            key(&mut h, C, Key::F);
            typ(&mut h, "three");
            use_menu(&mut h, by, "Select All");
            let got = cc(&mut h);
            use_menu(&mut h, by, "Paste");
            h.run_steps(5);
            let field = h.state().search.query.text.clone();
            if text(&h) != LINES || field != "PASTED" || got.as_deref() != Some("three") {
                bad.push(format!("{by:?}, reading view {reading}: Ctrl+C gave {got:?}; after Paste the field says {field:?}, the text {:?}", text(&h)));
            }
        }
    }
    assert!(bad.is_empty(), "the find field had the keyboard and says “three”; Select All, then Paste: {bad:#?}");
}
/// The field is still open, but the text was used after it.
#[test]
fn c4_guard_select_all_in_the_text_beside_a_field() {
    let mut h = win(vec![file("c16i", "a.txt", LINES)], 1100.0, 700.0);
    key(&mut h, C, Key::F);
    typ(&mut h, "three");
    click(&mut h, pos2(300.0, 400.0));
    from_menu(&mut h, "Edit", "Select All");
    assert_eq!(cc(&mut h).as_deref(), Some(LINES));
}

// ------------------------------------------------------------------ 5: beside and between the lines

const PARAS: &str = "first para here\n\nsecond para here\n\nthird para\n\nfourth para here\n";
fn shift_click(h: &mut H, p: egui::Pos2) {
    h.event(egui::Event::PointerMoved(p));
    h.run_steps(40);
    for pressed in [true, false] {
        h.event_modifiers(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: S }, S);
        h.run_steps(1);
    }
    h.run_steps(3);
}
/// Shift+click marks what a drag to the same place marks.
#[test]
fn c5_shift_click_beside_and_between() {
    let mut h = page_of("c16j", Mode::Page, PARAS);
    let (a, b, c) = (page_line(&h, "first"), page_line(&h, "second"), page_line(&h, "third"));
    let from = a.left_center() + vec2(1.0, 0.0);
    let mut bad = Vec::new();
    for (name, p) in [("right of the end of a line", c.right_center() + vec2(12.0, 0.0)), ("far right of it", c.right_center() + vec2(300.0, 0.0)), ("left of a line", b.left_center() - vec2(10.0, 0.0)), ("between two paragraphs", pos2(b.left() + 40.0, (b.bottom() + c.top()) / 2.0)), ("below all", pos2(500.0, 600.0))] {
        drag(&mut h, from, p);
        let want = seen_marked(&h);
        assert!(!want.is_empty(), "test setup");
        click(&mut h, from);
        shift_click(&mut h, p);
        let got = seen_marked(&h);
        if got != want {
            bad.push(format!("{name}: marked {got:?}, a drag marks {want:?}"));
        }
    }
    assert!(bad.is_empty(), "a click before “first”, then Shift+click {bad:#?}");
}
#[test]
fn c5_a_drag_begins_beside_a_line() {
    let mut h = page_of("c16k", Mode::Page, PARAS);
    let (a, b) = (page_line(&h, "first"), page_line(&h, "second"));
    let mut bad = Vec::new();
    for (name, from, want) in [
        ("left of the line", b.left_center() - vec2(4.0, 0.0), "second para here"),
        ("in the gap above it", pos2(b.left() + 1.0, (a.bottom() + b.top()) / 2.0), "second para here"),
    ] {
        drag(&mut h, from, b.right_center() - vec2(0.5, 0.0));
        let got = seen_marked(&h);
        if got.trim_matches('|') != want {
            bad.push(format!("from {name} to its end: {got:?}"));
        }
        click(&mut h, pos2(900.0, 600.0));
    }
    drag(&mut h, b.right_center() + vec2(6.0, 0.0), b.left_center() + vec2(0.5, 0.0));
    let got = seen_marked(&h);
    if got != "second para here" {
        bad.push(format!("from right of its end to its beginning: {got:?}"));
    }
    assert!(bad.is_empty(), "nothing or not the line is marked: {bad:#?}");
}
#[test]
fn c5_two_and_three_clicks_beside_a_line() {
    let mut h = page_of("c16l", Mode::Page, PARAS);
    let p = page_line(&h, "third").right_center() + vec2(40.0, 0.0);
    let mut got = Vec::new();
    for n in [2, 3] {
        clicks(&mut h, p, n);
        got.push(seen_marked(&h));
    }
    assert_eq!(got, ["para", "third para"], "two and three clicks right of “third para”");
}
/// One click there marks nothing and ends what was marked.
#[test]
fn c5_guard_a_click_beside_ends_it() {
    let mut h = page_of("c16m", Mode::Page, TEXT);
    let r = page_line(&h, WORDS);
    for p in [r.right_center() + vec2(40.0, 0.0), r.left_center() - vec2(5.0, 0.0), pos2(r.left() + 30.0, r.bottom() + 5.0), pos2(700.0, 600.0)] {
        mark_words(&mut h);
        click(&mut h, p);
        assert_eq!((seen_marked(&h).as_str(), cc(&mut h)), ("", None), "a click at {p:?}");
    }
}

// ------------------------------------------------------------------ 6: Ctrl+A

#[test]
fn c6_ctrl_a_in_the_reading_view() {
    let mut bad = Vec::new();
    for first in ["nothing", "a click", "words marked"] {
        let (mut h, _) = long(&format!("c16n{}", first.replace(' ', "")), Mode::Page);
        match first {
            "a click" => { let p = page_line(&h, WORDS).center(); click(&mut h, p) }
            "words marked" => mark_words(&mut h),
            _ => {}
        }
        key(&mut h, C, Key::A);
        let (seen, got) = (seen_marked(&h), cc(&mut h).unwrap_or_default());
        if !seen.contains(WORDS) || !got.contains(WORDS) || !got.contains("para 59") {
            bad.push(format!("before it {first}: marked {seen:?}, copied {} letters", got.len()));
        }
    }
    assert!(bad.is_empty(), "reading view, Ctrl+A: {bad:#?}");
}
#[test]
fn c6_guard_ctrl_a_in_a_field_over_the_page() {
    let mut h = page_of("c16o", Mode::Page, TEXT);
    key(&mut h, C, Key::F);
    typ(&mut h, "zzz");
    key(&mut h, C, Key::A);
    assert_eq!((seen_marked(&h).contains(WORDS), cc(&mut h).as_deref()), (false, Some("zzz")));
    let mut h = page_of("c16p", Mode::Beside, TEXT);
    mark_words(&mut h);
    key(&mut h, C, Key::A);
    assert_eq!(cc(&mut h).as_deref(), Some(TEXT));
}

// ------------------------------------------------------------------ 7: drawings of the page

#[test]
fn c7_no_drawings_are_copied() {
    let mut bad = Vec::new();
    for (i, (what, t, want)) in [
        ("title of a callout", "> [!NOTE] Callout title\n> inside\n", "Callout title"),
        ("one that folds", "> [!tip]+ Folds\n> inside\n", "Folds"),
        ("a footnote", "Text[^1].\n\n[^1]: The note text.\n", "The note text."),
        ("an embedded note", "![[b]]\n", "bee"),
        ("a missing picture", "![alt text](none.png)\n", "alt text"),
        ("sound", "<audio src=\"x.mp3\"></audio>\n", "x.mp3"),
    ].iter().enumerate() {
        file(&format!("c16q{i}"), "b.md", "bee\n");
        let got = all_copied(&format!("c16q{i}"), t);
        if got.contains(|c: char| ('\u{e000}'..='\u{f8ff}').contains(&c)) || !got.contains(want) {
            bad.push(format!("{what}: {got:?}"));
        }
    }
    assert!(bad.is_empty(), "copied with signs that only Shirusu's own font has: {bad:#?}");
}
/// Icons the user wrote are text of his (round 14).
#[test]
fn c7_guard_icons_of_the_user() {
    let got = all_copied("c16r", "my \u{e34c} icon \u{f0954}\n\n> [!NOTE] with \u{e34c} too\n> x\n");
    assert!(got.contains("my \u{e34c} icon \u{f0954}") && got.contains("with \u{e34c} too"), "{got:?}");
}

// ------------------------------------------------------------------ 8: Escape beside the text

#[test]
fn c8_escape_with_a_selection_in_the_text() {
    let mut bad = Vec::new();
    for how in ["keys", "Edit", "toolbar"] {
        let mut h = page_of(&format!("c16s{how}"), Mode::Beside, TEXT);
        h.state_mut().doc_mut().select(2, 7);
        h.run_steps(5);
        mark_words(&mut h);
        key(&mut h, N, Key::Escape);
        assert!(!seen_marked(&h).contains("some words"), "test setup");
        let had = h.state().doc().has_selection();
        let got = by(&mut h, how, "Cut");
        // If Escape should leave the selection in the text alone, that is what is cut.
        if text(&h) != if had { TEXT.replacen("Title", "", 1) } else { TEXT.to_string() } {
            bad.push(format!("Cut by {how}: {got:?} was taken out of the text"));
        }
    }
    assert!(bad.is_empty(), "words were marked on the page, Escape ended that: {bad:#?}");
}

// ------------------------------------------------------------------ 9: an embedded note changes

#[test]
fn c9_an_embedded_note_changes() {
    let p = file("c16t", "a.md", "# T\n\n![[b]]\n\nlast\n");
    file("c16t", "b.md", "bee one\n\nbee two\n");
    let mut h = win(vec![p.clone()], 1100.0, 700.0);
    view(&mut h, C);
    let r = page_line(&h, "bee two");
    drag(&mut h, r.left_center() + vec2(1.0, 0.0), r.right_center() - vec2(0.5, 0.0));
    assert_eq!(seen_marked(&h), "bee two", "test setup");
    std::fs::write(dir(&p).join("b.md"), "new first\n\nbee one\n\nbee two\n").unwrap();
    // As when one comes back from the other program.
    h.event(egui::Event::WindowFocused(true));
    assert!(wait(&mut h, |h| on_page(h, "new first")), "test setup");
    both_rest(&mut h);
    let (seen, got) = (seen_marked(&h), cc(&mut h));
    assert!(matches!(seen.as_str(), "" | "bee two") && got.as_deref().is_none_or(|g| g == "bee two"), "“bee two” was marked; now {seen:?} is, and Ctrl+C gives {got:?}");
}

// ------------------------------------------------------------------ 10: cells of different height

#[test]
fn c10_down_in_its_own_cell() {
    let mut h = page_of("c16u", Mode::Page, "<table><tr><td>first<br>of<br>four<br>lines</td><td>lonely</td></tr><tr><td>under</td><td>right</td></tr></table>\n");
    let x = page_line(&h, "lonely").left_center() + vec2(1.0, 0.0);
    let mut bad = Vec::new();
    for down in [20.0, 40.0, 55.0] {
        drag(&mut h, x, x + vec2(4.0, down));
        let got = seen_marked(&h);
        if !got.is_empty() && !"lonely".contains(&got) {
            bad.push(format!("{down} points down: {got:?}"));
        }
    }
    assert!(bad.is_empty(), "dragged down inside of the cell of “lonely”: {bad:#?}");
}
#[test]
fn c10_guard_from_cell_to_cell() {
    let mut h = page_of("c16v", Mode::Page, "<table><tr><td>first<br>of<br>four<br>lines</td><td>lonely</td></tr><tr><td>under</td><td>right</td></tr></table>\n\nshort\n\nlonger line here\n");
    let x = page_line(&h, "lonely").left_center() + vec2(1.0, 0.0);
    let r = page_line(&h, "right");
    drag(&mut h, x, r.right_center() - vec2(0.5, 0.0));
    let got = seen_marked(&h);
    assert!(got.contains("lonely") && got.contains("under") && got.contains("right") && !got.contains("four"), "{got:?}");
    // Beside a short line it is still that line.
    let s = page_line(&h, "short");
    let l = page_line(&h, "longer");
    drag(&mut h, l.left_center() + vec2(1.0, 0.0), pos2(l.right() + 100.0, l.center().y));
    assert_eq!(seen_marked(&h), "longer line here");
    drag(&mut h, s.left_center() + vec2(1.0, 0.0), pos2(l.right() + 100.0, s.center().y));
    assert_eq!(seen_marked(&h), "short");
}

// ------------------------------------------------------------------ 11: the field of the lists

#[test]
fn c11_room_in_the_field_of_the_lists() {
    let mut bad = Vec::new();
    for (name, m, k, hint) in [("commands", CS, Key::P, "Type a command"), ("lines", C, Key::G, "Line number"), ("headings", CA, Key::O, "Go to a heading")] {
        let mut h = win(vec![file(&format!("c16w{name}"), "a.md", TEXT)], 900.0, 700.0);
        key(&mut h, m, k);
        assert!(h.state().palette.is_some(), "test setup: {name}");
        let field = h.ctx.read_response(egui::Id::unique(PALETTE_FIELD)).expect("test setup").rect;
        assert!(field.width() < 562.0 && field.right() < 740.0, "{name}: the field is wider than the list: {field:?}");
        let empty = painted(&h).into_iter().find(|p| p.0.starts_with(hint)).expect("test setup: no hint").1;
        typ(&mut h, "1");
        let typed = painted(&h).into_iter().find(|p| p.0 == "1" && field.expand(2.0).contains(p.1.center())).expect("test setup: no text").1;
        for (what, r) in [("the hint", empty), ("the text", typed)] {
            if r.left() - field.left() < 6.0 {
                bad.push(format!("{name}: {what} begins {:.1} points right of the edge of the field", r.left() - field.left()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ the owner of what was marked last, at random, with changes of view

#[derive(Clone, Copy, PartialEq, Debug)]
enum View {
    Page,
    Beside,
    Plain,
}
#[derive(Clone, PartialEq, Debug)]
enum Own2 {
    /// The text: what is selected there, or the line of the cursor.
    Text,
    /// Words on the page, so many letters of WORDS.
    Words(usize),
    /// All of the page.
    All,
    /// The page was used last, nothing is marked there.
    Page,
}
/// As c9_random of round 15, and: Ctrl+E and Ctrl+Shift+E, Select All with a
/// field, Escape with a selection in the text, Shift with the arrows, Ctrl+A.
fn random2(seeds: std::ops::Range<u64>) {
    let mut bad = Vec::new();
    // Other numbers for a longer search: MORE_SEEDS=100.
    let more: u64 = std::env::var("MORE_SEEDS").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    for seed in seeds.map(|s| s + more) {
        let mut x = seed * 104_729 + 17;
        let mut dice = |n: usize| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as usize % n
        };
        let (mut h, _) = long(&format!("c16x{seed}"), if seed % 2 == 0 { Mode::Page } else { Mode::Beside });
        let one = h.state().doc().path.clone().unwrap();
        let other = file(&format!("c16x{seed}"), "z.md", OTHER);
        h.state_mut().open_paths(vec![other, one]);
        both_rest(&mut h);
        assert_eq!(h.state().doc().title(), "a.md", "test setup");
        let mut own = Own2::Text;
        let mut log: Vec<String> = Vec::new();
        for _ in 0..16 {
            let w = window(&h);
            let v = if h.state().reading() { View::Page } else if h.state().split() { View::Beside } else { View::Plain };
            let page = v != View::Plain;
            let deed = match dice(20) {
                0..=3 if page => {
                    (0..12).for_each(|_| wheel(&mut h, pos2(w.right() - 200.0, 400.0), 400.0));
                    mark(&mut h, (WORDS, 2.0), (WORDS, 90.0));
                    own = Own2::Words(10);
                    "mark".to_string()
                }
                4 if page => {
                    click(&mut h, pos2(w.right() - 20.0, 500.0));
                    own = Own2::Page;
                    "click on the page".into()
                }
                5 | 6 => {
                    key(&mut h, N, Key::Escape);
                    if own != Own2::Text {
                        own = Own2::Page;
                    }
                    "Escape".into()
                }
                7 | 8 => {
                    key(&mut h, C, Key::E);
                    both_rest(&mut h);
                    // The page is still shown when it was beside the text.
                    if v == View::Page {
                        own = Own2::Text;
                    }
                    "Ctrl+E".into()
                }
                9 | 10 => {
                    key(&mut h, CS, Key::E);
                    both_rest(&mut h);
                    if v == View::Beside {
                        own = Own2::Text;
                    }
                    "Ctrl+Shift+E".into()
                }
                11 => {
                    key(&mut h, C, Key::A);
                    own = if v == View::Page { Own2::All } else { Own2::Text };
                    "Ctrl+A".into()
                }
                12 => {
                    from_menu(&mut h, "Edit", "Select All");
                    own = if v == View::Page { Own2::All } else { Own2::Text };
                    "Select All".into()
                }
                13 => {
                    let (t, sel) = (text(&h), h.state().doc().selection());
                    key(&mut h, C, Key::F);
                    key(&mut h, C, Key::A);
                    typ(&mut h, "zzz");
                    let way = [Menu::EditMouse, Menu::EditKeys, Menu::List][dice(3)];
                    use_menu(&mut h, way, "Select All");
                    let got = cc(&mut h);
                    if got.as_deref() != Some("zzz") || text(&h) != t || h.state().doc().selection() != sel {
                        bad.push(format!("seed {seed}, after {log:?}, {v:?}: Select All by {way:?} in the find field: Ctrl+C gives {:?}, selected in the text {:?}", got.map(|g| g.chars().take(20).collect::<String>()), h.state().doc().selection()));
                        break;
                    }
                    key(&mut h, N, Key::Escape);
                    assert!(!h.state().find_open, "test setup");
                    own = Own2::Text;
                    "Select All in the find field, Escape".into()
                }
                14 | 15 if v != View::Page || matches!(own, Own2::Words(2..=20)) => {
                    let right = dice(2) == 0;
                    key(&mut h, S, if right { Key::ArrowRight } else { Key::ArrowLeft });
                    own = match own {
                        Own2::Words(n) if v == View::Page => Own2::Words(if right { n + 1 } else { n - 1 }),
                        _ => Own2::Text,
                    };
                    format!("Shift+{}", if right { "Right" } else { "Left" })
                }
                16 if v != View::Page => {
                    click(&mut h, pos2(120.0, 300.0));
                    own = Own2::Text;
                    "click in the text".into()
                }
                17 if v != View::Page => {
                    key(&mut h, C, Key::Home);
                    typ(&mut h, "x");
                    own = Own2::Text;
                    "typing".into()
                }
                18 => {
                    for name in ["z.md", "a.md"] {
                        key(&mut h, C, Key::Tab);
                        h.run_steps(20);
                        assert_eq!(h.state().doc().title(), name, "test setup");
                    }
                    own = Own2::Text;
                    "another tab and back".into()
                }
                _ => {
                    let how = loop {
                        let how = ENDS_NOTHING[dice(ENDS_NOTHING.len())];
                        let only_beside = how == "the line between text and page" || how == "scroll bar of the text";
                        let only_page = how == "scroll bar of the page" || how == "right button, Escape";
                        if how != "folder panel, empty place" && how != "F10" && (!only_beside || v == View::Beside) && (!only_page || page) {
                            break how;
                        }
                    };
                    do_it(&mut h, how);
                    // The right button was pressed on the page.
                    if how == "right button, Escape" && own == Own2::Text {
                        own = Own2::Page;
                    }
                    how.into()
                }
            };
            log.push(deed);
            let v = if h.state().reading() { View::Page } else if h.state().split() { View::Beside } else { View::Plain };
            let t = text(&h);
            let d = h.state().doc();
            let sel = d.has_selection().then(|| d.selected_text());
            let mut line = d.rope.line(d.line_of(d.cursor)).to_string();
            if !line.ends_with('\n') {
                line.push('\n');
            }
            let how = dice(4);
            // Where it takes nothing out of the text.
            let cut = (own != Own2::Text && !(own == Own2::Page && v == View::Beside && sel.is_some())) && dice(2) == 0;
            let what = if cut { "Cut" } else { "Copy" };
            let got = match how {
                0 => from_menu(&mut h, "Edit", what),
                1 => tool(&mut h, what),
                2 => by_keys(&mut h, what, Key::Enter),
                _ => clip(&mut h, if cut { egui::Event::Cut } else { egui::Event::Copy }),
            };
            let right = match &own {
                Own2::Words(n) => got.as_deref() == WORDS.get(..*n),
                Own2::All => got.as_ref().is_some_and(|g| g.contains(WORDS) && g.contains("para 59") && !g.starts_with("# Title")),
                // Of a text that is not seen nothing is copied.
                Own2::Text | Own2::Page if v == View::Page => got.is_none(),
                Own2::Text => got.as_ref() == Some(sel.as_ref().unwrap_or(&line)),
                Own2::Page => got == sel,
            };
            if !right || text(&h) != t || seen_marked(&h) == "some words" && own != Own2::Words(10) {
                bad.push(format!("seed {seed}, after {log:?}, now {v:?}: {own:?}, {what} (way {how}) gives {:?} of {} letters, selected in the text {:?}, text changed: {}, at {:?}", got.as_ref().map(|g| g.chars().take(30).collect::<String>()), got.as_ref().map_or(0, |g| g.len()), sel.map(|s| s.chars().take(20).collect::<String>()), text(&h) != t, focused(&h).name));
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn cx2_random_1() {
    watched("random deeds", || random2(0..6));
}
#[test]
fn cx2_random_2() {
    watched("random deeds", || random2(6..12));
}
#[test]
fn cx2_random_3() {
    watched("random deeds", || random2(12..18));
}
#[test]
fn cx2_random_4() {
    watched("random deeds", || random2(18..24));
}
