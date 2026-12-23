//! Proofs for round 17, letter a, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs. Run each in its own process: they share
//! one session folder per process.
use super::regress2::{C, H, N, file, open, settle};
use super::ui_tests::{press, text, type_str};
use super::*;
use egui::accesskit::Role;
use egui_kittest::kittest::{By, NodeT, Queryable};
use encoding_rs::{BIG5, EUC_JP, EUC_KR, Encoding, GBK, SHIFT_JIS, WINDOWS_1251, WINDOWS_1252};

// ------------------------------------------------------------------ helpers (as in round 16)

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

fn cc(h: &mut H) -> Option<String> {
    clip(h, egui::Event::Copy)
}
fn view(h: &mut H, m: Modifiers) {
    key(h, m, Key::E);
    both_rest(h);
}
fn all_copied(folder: &str, t: &str) -> String {
    let mut h = page_of(folder, Mode::Page, t);
    from_menu(&mut h, "Edit", "Select All");
    cc(&mut h).unwrap_or_default()
}
/// In place of the file at once, as programs do that save carefully.
fn swap(f: &std::path::Path, b: &[u8]) {
    let n = f.with_file_name(".n");
    std::fs::write(&n, b).unwrap();
    std::fs::rename(&n, f).unwrap();
}
fn poke(h: &mut H, p: &std::path::Path) {
    h.state().watcher.poke(p);
    h.run_steps(2);
}
fn read(p: &std::path::Path) -> String {
    std::fs::read(p).map_or_else(|e| format!("({e})"), |b| b.escape_ascii().to_string())
}
fn all_read(h: &mut H) {
    assert!(wait(h, |h| !h.state().doc().pending_load && h.state().docs.iter().all(|d| !d.is_loading())), "test setup: still reading");
    h.run_steps(2);
}
fn restarted(mut h: H) -> H {
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let mut h = open(vec![]);
    all_read(&mut h);
    h
}
fn save(h: &mut H) {
    press(h, C, Key::S);
    h.run_steps(3);
}
fn all_new(h: &mut H, t: &str) {
    let d = h.state_mut().doc_mut();
    let n = d.len_chars();
    d.select(0, n);
    d.insert_block(t);
    h.run_steps(2);
    save(h);
}
fn press_button(h: &mut H, label: &str) {
    // The lowest with this name: what a question asks is below the bars.
    let n = h.query_all_by_label(label).max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    n.unwrap_or_else(|| panic!("test setup: no “{label}”")).click();
    h.run_steps(4);
}


// ------------------------------------------------------------------ 1: macros and the find field

const THREE: &str = "one\ntwo\nthree\n";
/// Records Edit > Select All and typing, takes it back, and leaves the word "tw" in the find field.
fn recorded(folder: &str, typed: &str, all: bool, find: bool) -> H {
    let mut h = win(vec![file(folder, "a.txt", THREE)], 1100.0, 700.0);
    key(&mut h, CS, Key::R);
    if all {
        from_menu(&mut h, "Edit", "Select All");
    }
    typ(&mut h, typed);
    key(&mut h, CS, Key::R);
    assert_eq!(h.state().last_macro.len(), 1 + usize::from(all), "test setup: {:?}", h.state().last_macro);
    let d = h.state_mut().doc_mut();
    while d.rope != THREE {
        d.undo();
    }
    d.set_cursor(5, false);
    h.run_steps(3);
    if find {
        key(&mut h, C, Key::F);
        typ(&mut h, "tw");
    }
    h
}
#[test]
fn a1_macro_select_all_after_the_find_field() {
    let mut bad = Vec::new();
    for by in ["Ctrl+Alt+R", "the list"] {
        let mut h = recorded(&format!("a1{}", by.len()), "new", true, true);
        if by == "the list" {
            by_list(&mut h, "play macro");
        } else {
            key(&mut h, CA, Key::R);
        }
        h.run_steps(5);
        if text(&h) != "new" || h.state().search.query.text != "tw" {
            bad.push(format!("by {by}: the text is {:?}, the find field {:?}", text(&h), h.state().search.query.text));
        }
    }
    assert!(bad.is_empty(), "the macro is Select All and “new”, for the text; played after typing in the find field: {bad:#?}");
}
#[test]
fn a1_guard_macros() {
    let mut h = recorded("a1g", "new", true, false);
    key(&mut h, CA, Key::R);
    assert_eq!(text(&h), "new");
    let mut h = recorded("a1h", "X", false, true);
    key(&mut h, CA, Key::R);
    assert_eq!((text(&h).as_str(), h.state().search.query.text.as_str()), ("one\nXo\nthree\n", "tw"));
}

// ------------------------------------------------------------------ 2: who has the keyboard

/// "THREE" typed in the find field, which selects "three" in the text; then the
/// keyboard goes to the text this way.
const TO_TEXT: [&str; 6] = ["Ctrl+G", "the list, Escape", "the list, Word Wrap", "toolbar, Word Wrap", "menu Edit, Escape", "a click beside the tools"];
fn to_text(folder: &str, how: &str) -> H {
    let mut h = win(vec![file(folder, "a.txt", THREE)], 1100.0, 700.0);
    h.state_mut().settings.editor.copy_line_without_selection = true;
    key(&mut h, C, Key::F);
    typ(&mut h, "THREE");
    match how {
        "Ctrl+G" => {
            key(&mut h, C, Key::G);
            typ(&mut h, "2");
            key(&mut h, N, Key::Enter);
        }
        "the list, Escape" => {
            key(&mut h, CS, Key::P);
            key(&mut h, N, Key::Escape);
        }
        "the list, Word Wrap" => _ = by_list(&mut h, "word wrap"),
        "toolbar, Word Wrap" => _ = tool(&mut h, "Word Wrap"),
        "menu Edit, Escape" => {
            let m = items(&h).into_iter().find(|i| i.name == "Edit" && i.rect.top() < 30.0).unwrap().rect.center();
            click(&mut h, m);
            assert!(menu_open(&h), "test setup");
            key(&mut h, N, Key::Escape);
        }
        _ => {
            // Between the last button and the edge.
            let r = items(&h).into_iter().filter(|i| i.role == Role::Button && i.rect.top() < 48.0 && i.rect.bottom() > 48.0).map(|i| i.rect.right()).fold(0.0, f32::max);
            assert!(r < 1080.0, "test setup: no room");
            click(&mut h, pos2(r + 10.0, 48.0));
        }
    }
    h.run_steps(5);
    assert!(h.state().find_open && h.state().palette.is_none() && !menu_open(&h), "test setup: {how}");
    assert!(in_text(&h), "test setup: after {how} the keyboard is not in the text");
    h
}
fn means_the_text(ways: &[&str], n: &str) {
    let mut bad = Vec::new();
    for (i, how) in ways.iter().enumerate() {
        let mut h = to_text(&format!("{n}c{i}"), how);
        // Without a selection it is the line.
        let want = if *how == "Ctrl+G" { "two\n" } else { "three" };
        let got = cc(&mut h);
        if got.as_deref() != Some(want) {
            bad.push(format!("{how}: Ctrl+C gives {got:?}, not {want:?}; it says {:?}", said(&h)));
        }
        let mut h = to_text(&format!("{n}p{i}"), how);
        let p = items(&h).into_iter().find(|i| i.role == Role::Button && i.name == "Paste" && i.rect.top() < 70.0).unwrap().rect.center();
        h.run_steps(40);
        mouse(&mut h, p, None);
        for pressed in [true, false] {
            sent(&mut h, egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: N });
        }
        h.run_steps(5);
        if !text(&h).contains("PASTED") || h.state().search.query.text != "THREE" {
            bad.push(format!("{how}: Paste of the toolbar: the text is {:?}, the find field {:?}", text(&h), h.state().search.query.text));
        }
        let mut h = to_text(&format!("{n}s{i}"), how);
        from_menu(&mut h, "Edit", "Select All");
        let got = cc(&mut h);
        if got.as_deref() != Some(THREE) {
            bad.push(format!("{how}: Edit > Select All, Ctrl+C gives {got:?}"));
        }
    }
    assert!(bad.is_empty(), "the cursor blinks in the text, the find field says “THREE”: {bad:#?}");
}
#[test]
fn a2_go_to_line_from_the_find_field() {
    means_the_text(&TO_TEXT[..1], "a2g");
}
#[test]
fn a2_other_ways_to_the_text() {
    means_the_text(&TO_TEXT[1..], "a2o");
}
/// A button or menu used from the field is still for the field, however slowly.
#[test]
fn a2_guard_menus_from_the_field() {
    let mut bad = Vec::new();
    for by in ["toolbar", "Edit", "list"] {
        for f3 in [false, true] {
            let mut h = win(vec![file(&format!("a2h{by}{f3}"), "a.txt", THREE)], 1100.0, 700.0);
            key(&mut h, C, Key::F);
            typ(&mut h, "three");
            if f3 {
                key(&mut h, N, Key::F3);
            }
            key(&mut h, C, Key::A);
            for what in ["Copy", "Paste"] {
                let got = match by {
                    "list" => by_list(&mut h, &what.to_lowercase()),
                    "Edit" => {
                        let m = items(&h).into_iter().find(|i| i.name == "Edit" && i.rect.top() < 30.0).unwrap().rect.center();
                        click(&mut h, m);
                        let p = in_menu(&h, what).expect("test setup: not in the menu").rect.center();
                        h.run_steps(40);
                        mouse(&mut h, p, None);
                        sent(&mut h, egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: true, modifiers: N });
                        clip(&mut h, egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: N })
                    }
                    _ => {
                        // The button is held for a while.
                        let p = items(&h).into_iter().find(|i| i.role == Role::Button && i.name == what && i.rect.top() < 70.0).unwrap().rect.center();
                        h.run_steps(40);
                        mouse(&mut h, p, None);
                        mouse(&mut h, p, Some((egui::PointerButton::Primary, true)));
                        h.run_steps(25);
                        clip(&mut h, egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: N })
                    }
                };
                h.run_steps(5);
                if what == "Copy" && got.as_deref() != Some("three") {
                    bad.push(format!("{by}, F3 {f3}: Copy gives {got:?}"));
                }
            }
            if text(&h) != THREE || h.state().search.query.text != "PASTED" {
                bad.push(format!("{by}, F3 {f3}: Paste: the text is {:?}, the field {:?}", text(&h), h.state().search.query.text));
            }
        }
    }
    assert!(bad.is_empty(), "the find field had the keyboard, with “three” selected: {bad:#?}");
}

// ------------------------------------------------------------------ 3: a file that changes all the time

fn asks(h: &H) -> Option<Ask> {
    h.state().asks.first().cloned()
}
fn question(folder: &str, first: &[u8], typed: &str) -> (H, PathBuf) {
    let f = file(folder, "a.txt", first);
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, typed);
    swap(&f, b"state 0\n");
    save(&mut h);
    assert!(matches!(asks(&h), Some(Ask::Overwrite { .. })), "test setup: no question");
    (h, f)
}
/// Answers all questions with yes, and before each answer this happens to the file.
/// How many answers it took.
fn yes(h: &mut H, most: usize, mut before: impl FnMut(usize)) -> Option<usize> {
    for n in 1..=most {
        before(n);
        h.run_steps(1);
        let b = match asks(h) {
            Some(Ask::Overwrite { .. }) => "Replace it",
            Some(Ask::Utf8 { .. }) => "Save as UTF-8",
            a => panic!("test setup: {a:?}"),
        };
        press_button(h, b);
        if h.state().asks.is_empty() {
            return Some(n);
        }
    }
    None
}
#[test]
fn a3_written_again_and_again() {
    let (mut h, f) = question("a3", b"one\n", "Q");
    let g = f.clone();
    let n = yes(&mut h, 6, |n| swap(&g, format!("state {n}\n").as_bytes()));
    assert!(n.is_some(), "“Replace it” was clicked 6 times, and nothing is saved: the file says {:?}, the tab is unsaved: {}", read(&f), h.state().doc().is_dirty());
    assert_eq!((read(&f).as_str(), h.state().doc().is_dirty()), ("Qone\\n", false));
}
#[test]
fn a3_only_touched_again_and_again() {
    let (mut h, f) = question("a3t", b"one\n", "Q");
    let g = f.clone();
    let n = yes(&mut h, 6, |_| swap(&g, b"state 0\n"));
    assert!(n.is_some(), "“Replace it” was clicked 6 times over the same content, and nothing is saved: the file says {:?}", read(&f));
    assert_eq!(read(&f), "Qone\\n");
}
/// With the question about UTF-8 in between.
#[test]
fn a3_written_again_and_again_and_utf8() {
    let (mut h, f) = question("a3u", &WINDOWS_1252.encode("Größe für später: naïve Straße\n").0, "☂");
    let g = f.clone();
    let n = yes(&mut h, 8, |n| swap(&g, format!("state {n}\n").as_bytes()));
    assert!(n.is_some(), "8 times yes, and nothing is saved: {:?}", read(&f));
    assert_eq!(std::fs::read(&f).unwrap(), "☂Größe für später: naïve Straße\n".as_bytes());
}
/// Save while the tab is closed.
#[test]
fn a3_written_again_and_again_and_closed() {
    let f = file("a3c", "a.txt", "one\n");
    let mut h = open(vec![f.clone(), file("a3c", "b.txt", "b\n")]);
    h.state_mut().active = 0;
    h.run_steps(2);
    type_str(&mut h, "Q");
    swap(&f, b"state 0\n");
    h.state_mut().request_close(0);
    h.run_steps(10);
    press_button(&mut h, "Save");
    let g = f.clone();
    let n = yes(&mut h, 6, |n| swap(&g, format!("state {n}\n").as_bytes()));
    assert!(n.is_some(), "6 times yes, and nothing is saved: {:?}", read(&f));
    assert_eq!((read(&f), h.state().docs.iter().any(|d| d.title() == "a.txt")), ("Qone\\n".into(), false));
}
/// The first answer is not for what is written after it was asked; after Cancel all begins again.
#[test]
fn a3_guard_a_real_version_is_asked_about() {
    let (mut h, f) = question("a3g", b"one\n", "Q");
    for v in ["much work", "more work"] {
        swap(&f, v.as_bytes());
        press_button(&mut h, "Replace it");
        assert_eq!(read(&f), v, "gone without a word");
        assert!(matches!(asks(&h), Some(Ask::Overwrite { .. })), "nothing is asked");
        press_button(&mut h, "Cancel");
        assert!(asks(&h).is_none(), "test setup: {:?}", asks(&h));
        assert!(h.state().doc().is_dirty() && read(&f) == v);
        save(&mut h);
        assert!(matches!(asks(&h), Some(Ask::Overwrite { .. })), "nothing is asked");
    }
    press_button(&mut h, "Replace it");
    assert_eq!((read(&f).as_str(), asks(&h).is_none()), ("Qone\\n", true), "one answer is enough when nothing else happened");
    // That was for this once.
    type_str(&mut h, "R");
    swap(&f, b"new work");
    save(&mut h);
    assert!(read(&f) == "new work" && asks(&h).is_some());
}

// ------------------------------------------------------------------ 4, 5, 6: an encoding nobody chose

/// Saved here in windows-1251, which cannot be told from so short a text.
fn short_text(folder: &str, name: &str) -> (H, PathBuf) {
    let f = file(folder, name, WINDOWS_1251.encode("Привет мир\n").0);
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "x");
    save(&mut h);
    assert!(h.state().doc().encoding == WINDOWS_1251 && h.state().doc().encoding_locked && !h.state().doc().is_dirty(), "test setup");
    (h, f)
}
#[test]
fn a4_reopen_with_the_chosen_encoding() {
    let (mut h, f) = short_text("a4", "a.txt");
    swap(&f, "é ü\n".as_bytes());
    h.state_mut().actions.push(Action::ReopenWithEncoding(WINDOWS_1252));
    h.run_steps(3);
    assert_eq!((h.state().doc().encoding.name(), text(&h).as_str()), ("windows-1252", "Ã© Ã¼\n"), "“Reopen with” windows-1252 was chosen");
    // And it stays so.
    let h = restarted(h);
    assert_eq!((h.state().doc().encoding.name(), text(&h).as_str()), ("windows-1252", "Ã© Ã¼\n"));
}
/// Converted here, saved, another text, saved: the next start shows what was saved.
fn come_back(all: &[(&'static Encoding, &str, &str)], n: &str) {
    let mut bad = Vec::new();
    for (i, (enc, first, later)) in all.iter().enumerate() {
        let f = file(&format!("{n}{i}"), "a.txt", "plain\n");
        let mut h = open(vec![f.clone()]);
        h.state_mut().actions.push(Action::ConvertEncoding(enc, false));
        h.run_steps(3);
        all_new(&mut h, first);
        all_new(&mut h, later);
        assert_eq!(std::fs::read(&f).unwrap(), enc.encode(later).0.into_owned(), "test setup");
        // The same window, when the file is only written again.
        swap(&f, &enc.encode(later).0);
        poke(&mut h, &f);
        let again = text(&h);
        let mut h = restarted(h);
        if (again.as_str(), text(&h).as_str()) != (*later, *later) {
            bad.push(format!("{}, {first:?} and then {later:?}: written again {again:?}, after a new start {:?} ({})", enc.name(), text(&h), h.state().doc().encoding.name()));
        }
        let i = h.state().active;
        h.state_mut().close_now(i);
    }
    assert!(bad.is_empty(), "saved here, and nobody changed what is in the files: {bad:#?}");
}
#[test]
fn a5_what_was_saved_comes_back() {
    come_back(&[(GBK, "你\n", "一\n"), (EUC_KR, "가\n", "째\n"), (WINDOWS_1251, "xПривет\n", "РџСЂРёРІРµС‚\n")], "a5");
}
#[test]
fn a5_guard_what_was_saved_comes_back() {
    come_back(
        &[
            (GBK, "一\n", "一\n"),
            (GBK, "plain\n", "一\n"),
            (GBK, "你\n", "一二\n"),
            (BIG5, "你\n", "彖\n"),
            (WINDOWS_1251, "Привет мир\n", "РџСЂРёРІРµС‚\n"),
            (WINDOWS_1252, "Ä\n", "Â© 2024 Ã©\n"),
            (SHIFT_JIS, "日\n", "本\n"),
            (EUC_JP, "日\n", "本\n"),
        ],
        "a5g",
    );
}
/// "Save as UTF-8" was the answer; later another program writes the old encoding again.
#[test]
fn ax1_saved_as_utf8_is_not_locked() {
    let old = "Größe für später: naïve Straße\nzweite Zeile über größere Dinge\n";
    let mut got = Vec::new();
    for locked in [false, true] {
        let f = file(&format!("ax1{locked}"), "a.txt", WINDOWS_1252.encode(old).0);
        let mut h = open(vec![f.clone()]);
        if locked {
            h.state_mut().actions.push(Action::ReopenWithEncoding(WINDOWS_1252));
            h.run_steps(3);
        }
        assert_eq!(text(&h), old, "test setup");
        type_str(&mut h, "☂");
        save(&mut h);
        press_button(&mut h, "Save as UTF-8");
        assert_eq!(std::fs::read(&f).unwrap(), format!("☂{old}").as_bytes(), "test setup");
        swap(&f, &WINDOWS_1252.encode(old).0);
        poke(&mut h, &f);
        got.push((locked, text(&h) == old, h.state().doc().encoding.name()));
    }
    assert_eq!(got, [(false, true, "windows-1252"), (true, true, "windows-1252")], "(windows-1252 was chosen by hand before it was saved as UTF-8, the text is right, it is read as)");
}
fn cut_off_and_utf8(h: &mut H, f: &std::path::Path) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, Cmd::FollowEnd);
    h.run_steps(3);
    assert!(h.state().doc().follow.is_some(), "test setup");
    std::fs::write(f, "start\n").unwrap();
    poke(h, f);
    assert!(wait(h, |h| text(h) == "start\n"), "test setup: {:?}", text(h));
    use std::io::Write;
    std::fs::OpenOptions::new().append(true).open(f).unwrap().write_all("Grüße мир\n".as_bytes()).unwrap();
    poke(h, f);
    assert!(wait(h, |h| h.state().doc().rope.len_lines() == 3), "test setup: {:?}", text(h));
}
#[test]
fn a6_followed_log_begins_anew_in_utf8() {
    let (mut h, f) = short_text("a6", "a.log");
    cut_off_and_utf8(&mut h, &f);
    assert_eq!(text(&h), "start\nGrüße мир\n", "nobody chose an encoding, and all of the file is UTF-8");
}
#[test]
fn a6_guard_chosen_by_hand() {
    let f = file("a6g", "a.log", WINDOWS_1251.encode("Привет мир\n").0);
    let mut h = open(vec![f.clone()]);
    h.state_mut().actions.push(Action::ReopenWithEncoding(WINDOWS_1251));
    h.run_steps(3);
    cut_off_and_utf8(&mut h, &f);
    assert_eq!(text(&h), format!("start\n{}", WINDOWS_1251.decode("Grüße мир\n".as_bytes()).0));
}
#[test]
fn a6_guard_goes_on_in_the_old_encoding() {
    let (mut h, f) = short_text("a6h", "a.log");
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, Cmd::FollowEnd);
    std::fs::write(&f, "start\n").unwrap();
    poke(&mut h, &f);
    for t in ["Привет\n", "ещё мир\n"] {
        use std::io::Write;
        std::fs::OpenOptions::new().append(true).open(&f).unwrap().write_all(&WINDOWS_1251.encode(t).0).unwrap();
        poke(&mut h, &f);
    }
    assert!(wait(&mut h, |h| h.state().doc().rope.len_lines() == 4), "test setup");
    assert_eq!(text(&h), "start\nПривет\nещё мир\n");
}

// ------------------------------------------------------------------ 7: marks and an embedded note

const NOTE: &str = "# T\n\nsome words on the page here\n\n![[b]]\n\nlast line of it\n";
fn with_note(folder: &str) -> (H, PathBuf) {
    let p = file(folder, "a.md", NOTE);
    let b = file(folder, "b.md", "log 0\n");
    let mut h = win(vec![p], 1100.0, 700.0);
    view(&mut h, C);
    assert!(on_page(&h, "log 0"), "test setup");
    (h, b)
}
fn grows(h: &mut H, b: &std::path::Path, n: usize) {
    std::fs::write(b, (0..=n).map(|i| format!("log {i}\n\n")).collect::<String>()).unwrap();
    // As the real window does when it comes to the front, or the folder tells of it.
    assert!(wait(h, |h| on_page(h, &format!("log {n}"))), "test setup: the note is not shown anew");
}
#[test]
fn a7_marking_goes_on() {
    let mut bad = Vec::new();
    for line in ["some words", "last line"] {
        let (mut h, b) = with_note(&format!("a7{}", line.len()));
        let r = page_line(&h, line);
        h.run_steps(40);
        let a = r.left_center() + vec2(1.0, 0.0);
        mouse(&mut h, a, None);
        mouse(&mut h, a, Some((egui::PointerButton::Primary, true)));
        mouse(&mut h, a + vec2(20.0, 0.0), None);
        h.run_steps(2);
        assert!(!seen_marked(&h).is_empty(), "test setup");
        grows(&mut h, &b, 1);
        // It may be further down now.
        let r = page_line(&h, line);
        let z = r.right_center() - vec2(0.5, 0.0);
        mouse(&mut h, z, None);
        h.run_steps(2);
        mouse(&mut h, z, Some((egui::PointerButton::Primary, false)));
        h.run_steps(3);
        let (seen, got) = (seen_marked(&h), cc(&mut h));
        let want = if line == "some words" { "some words on the page here" } else { "last line of it" };
        if seen != want || got.as_deref() != Some(want) {
            bad.push(format!("{want:?}: seen marked is {seen:?}, Ctrl+C gives {got:?}, it says {:?}", said(&h)));
        }
    }
    assert!(bad.is_empty(), "marked with the button held while the note between them was written: {bad:#?}");
}
/// Let go, then the note changes, then Ctrl+C.
#[test]
fn a7_marks_beside_the_note_stay() {
    let (mut h, b) = with_note("a7s");
    mark_words(&mut h);
    grows(&mut h, &b, 1);
    let (seen, got) = (seen_marked(&h), cc(&mut h));
    assert_eq!((seen.as_str(), got.as_deref()), ("some words", Some("some words")), "marked before the note, which was written since");
}
/// Never other words than those that were marked.
#[test]
fn a7_guard_marks_in_the_note() {
    let (mut h, b) = with_note("a7g");
    std::fs::write(&b, "bee one\n\nbee two\n").unwrap();
    assert!(wait(&mut h, |h| on_page(h, "bee two")), "test setup");
    both_rest(&mut h);
    let r = page_line(&h, "bee two");
    drag(&mut h, r.left_center() + vec2(1.0, 0.0), r.right_center() - vec2(0.5, 0.0));
    assert_eq!(seen_marked(&h), "bee two", "test setup");
    std::fs::write(&b, "new first\n\nbee one\n\nbee two\n").unwrap();
    assert!(wait(&mut h, |h| on_page(h, "new first")), "test setup");
    both_rest(&mut h);
    let (seen, got) = (seen_marked(&h), cc(&mut h));
    assert!(matches!(seen.as_str(), "" | "bee two") && got.as_deref().is_none_or(|g| g == "bee two"), "now {seen:?} is marked, and Ctrl+C gives {got:?}");
}

// ------------------------------------------------------------------ 8: tables in cells

#[test]
fn a8_a_table_in_a_cell() {
    let t = all_copied("a8", "<table><tr><td>a</td><td><table><tr><td>x1</td><td>x2</td></tr><tr><td>y1</td><td>y2</td></tr></table></td><td>c</td></tr><tr><td>d</td><td>e</td><td>f</td></tr></table>\n");
    assert_eq!(t.trim_end(), "a\tx1\tx2\ny1\ty2\tc\nd\te\tf", "each cell is one of its own, also before and after the inner table");
}
#[test]
fn a8_guard_tables() {
    let t = all_copied("a8g", "before\n\n| a | b |\n|--|--|\n| 1 | |\n| | 2 |\n\n| c | d |\n|--|--|\n| 3 | 4 |\n\nafter\n");
    assert_eq!(t.trim(), "before\n\na\tb\n1\n\t2\n\nc\td\n3\t4\n\nafter");
}
