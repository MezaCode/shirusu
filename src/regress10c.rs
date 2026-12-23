//! Proofs for round 10, letter c, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; 21 is the menu opened by mouse.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, S, file, open, run, settle};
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

// ------------------------------------------------------------------ 1: Ctrl+X and Ctrl+C beside the page

const WORDS: &str = "some words on the page here";

fn beside(folder: &str) -> H {
    let mut h = win(vec![file(folder, "a.md", "# Title\n\nsome words on the page here\n\nmore\n")], 1100.0, 700.0);
    key(&mut h, CS, Key::E);
    at_rest(&mut h);
    h
}
/// Marks "some words" or so on the page with the mouse.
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
/// What the clipboard holds after this: every text given to it in a frame
/// replaces the one before. `None`: it was not touched.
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

#[test]
fn c1_cut_in_the_text_after_marking_on_the_page() {
    let mut h = beside("c1a");
    mark_on_page(&mut h);
    typ(&mut h, "New ");
    key(&mut h, S, Key::Home);
    assert_eq!(h.state().doc().selected_text(), "New ", "test setup");
    let c = clipboard(&mut h, egui::Event::Cut);
    assert!(text(&h).starts_with("# Title"), "“New ” was not cut: {:?}", text(&h));
    assert_eq!(c.as_deref(), Some("New "), "what was cut from the text is not what the clipboard holds");
}
#[test]
fn c1_copy_in_the_text_after_marking_on_the_page() {
    let mut h = beside("c1b");
    mark_on_page(&mut h);
    key(&mut h, S, Key::End);
    assert_eq!(h.state().doc().selected_text(), "# Title", "test setup");
    let c = clipboard(&mut h, egui::Event::Copy);
    assert_eq!(c.as_deref(), Some("# Title"), "the text was selected last, but something else was copied");
}
#[test]
fn c1_cut_with_words_marked_on_the_page_changes_nothing() {
    let mut h = beside("c1c");
    let before = text(&h);
    mark_on_page(&mut h);
    let c = clipboard(&mut h, egui::Event::Cut);
    assert_eq!(text(&h), before, "words were marked on the page, and Ctrl+X removed a line of the text");
    assert!(c.as_deref().is_none_or(|c| c.len() > 3 && WORDS.contains(c)), "the clipboard holds {c:?}");
}
#[test]
fn c1_guard_copying_from_the_page() {
    for reading in [false, true] {
        let mut h = beside(&format!("c1d{reading}"));
        if reading {
            key(&mut h, C, Key::E);
            at_rest(&mut h);
        }
        mark_on_page(&mut h);
        let c = clipboard(&mut h, egui::Event::Copy).unwrap_or_default();
        assert!(c.len() > 3 && WORDS.contains(&c), "reading {reading}: words marked on the page, copied: {c:?}");
        let c = clipboard(&mut h, egui::Event::Copy).unwrap_or_default();
        assert!(c.len() > 3 && WORDS.contains(&c), "reading {reading}: the second time: {c:?}");
    }
}
/// Marked in the text first: the page was used last.
#[test]
fn c1_guard_the_page_after_the_text() {
    let mut h = beside("c1e");
    key(&mut h, S, Key::End);
    mark_on_page(&mut h);
    let c = clipboard(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(c.len() > 3 && WORDS.contains(&c), "words were marked on the page last, copied: {c:?}");
}
#[test]
fn c1_guard_the_text_alone() {
    let mut h = beside("c1f");
    let c = clipboard(&mut h, egui::Event::Copy);
    assert_eq!(c.as_deref(), Some("# Title\n"), "nothing selected: the line is copied");
    // A click into the text ends the marking on the page.
    mark_on_page(&mut h);
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    click(&mut h, r.min + vec2(100.0, 10.0));
    key(&mut h, N, Key::Home);
    key(&mut h, S, Key::End);
    let c = clipboard(&mut h, egui::Event::Cut);
    assert_eq!((c.as_deref(), text(&h).as_str()), (Some("# Title"), "\n\nsome words on the page here\n\nmore\n"));
}
/// The clipboard is one thing; typing must go into the text at once.
#[test]
fn c1_guard_typing_after_marking_on_the_page() {
    let mut h = beside("c1g");
    mark_on_page(&mut h);
    typ(&mut h, "x");
    assert!(text(&h).starts_with("x# Title"), "{:?}", text(&h));
}

/// The words of a banner can be marked like those of the page.
#[test]
fn c1_related_words_marked_in_a_banner() {
    let mut h = win(vec![file("c1h", "a.txt", "one\ntwo\n")], 1100.0, 700.0);
    h.state_mut().doc_mut().no_write = true;
    h.run_steps(3);
    let r = begins(&h, "You may read this file").expect("test setup").rect;
    let (a, b) = (r.left_center() + vec2(2.0, 0.0), r.left_center() + vec2(90.0, 0.0));
    h.run_steps(40);
    mouse(&mut h, a, None);
    mouse(&mut h, a, Some((egui::PointerButton::Primary, true)));
    (1..=5).for_each(|i| mouse(&mut h, a + (b - a) * (i as f32 / 5.0), None));
    mouse(&mut h, b, Some((egui::PointerButton::Primary, false)));
    h.run_steps(3);
    let c = clipboard(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(c.len() > 3 && "You may read this file, but".contains(&c), "test setup: {c:?}");
    clipboard(&mut h, egui::Event::Cut);
    assert_eq!(text(&h), "one\ntwo\n", "words of the banner were marked, and Ctrl+X removed a line of the text");
}

// ------------------------------------------------------------------ 2: Enter in a menu

fn plain(folder: &str, w: f32, hh: f32) -> H {
    win(vec![file(folder, "a.txt", "one\ntwo\nthree\n")], w, hh)
}
/// Down until this item has the keyboard.
fn down_to(h: &mut H, label: &str) {
    for _ in 0..40 {
        key(h, N, Key::ArrowDown);
        if focused(h).name.starts_with(label) {
            return;
        }
    }
    panic!("test setup: Down never comes to “{label}”, now at {:?}", focused(h));
}
fn closed_and_in_text(h: &mut H, what: &str) {
    let gone = wait(h, |h| !menu_open(h));
    assert!(gone, "{what}: it was done, but the menu is still open over the text");
    assert!(in_text(h), "{what}: the keyboard is not in the text but at {:?}", focused(h));
}
#[test]
fn c2_enter_closes_the_menu() {
    let mut h = plain("c2a", 1000.0, 700.0);
    key(&mut h, N, Key::F10);
    key(&mut h, N, Key::Enter);
    down_to(&mut h, "New");
    key(&mut h, N, Key::Enter);
    assert_eq!(h.state().docs.len(), 2, "test setup: File, New made no tab");
    closed_and_in_text(&mut h, "File, New");
}
#[test]
fn c2_space_closes_the_menu() {
    let mut h = plain("c2b", 1000.0, 700.0);
    key(&mut h, N, Key::F10);
    key(&mut h, N, Key::Enter);
    down_to(&mut h, "New");
    key(&mut h, N, Key::Space);
    assert_eq!(h.state().docs.len(), 2, "test setup: File, New made no tab");
    closed_and_in_text(&mut h, "File, New");
}
#[test]
fn c2_enter_in_a_submenu_closes_all_of_it() {
    let mut h = plain("c2c", 1000.0, 700.0);
    key(&mut h, S, Key::End);
    key(&mut h, N, Key::F10);
    key(&mut h, N, Key::ArrowRight);
    key(&mut h, N, Key::Enter);
    down_to(&mut h, "Convert Case");
    key(&mut h, N, Key::ArrowRight);
    assert!(focused(&h).name.starts_with("UPPERCASE"), "test setup: {:?}", focused(&h));
    key(&mut h, N, Key::Enter);
    assert!(text(&h).starts_with("ONE\n"), "test setup: {:?}", text(&h));
    closed_and_in_text(&mut h, "Edit, Convert Case, UPPERCASE");
}
#[test]
fn c2_enter_in_the_menu_of_the_text() {
    let mut h = plain("c2d", 1000.0, 700.0);
    key(&mut h, S, Key::F10);
    down_to(&mut h, "Select All");
    key(&mut h, N, Key::Enter);
    assert_eq!(h.state().doc().selected_text(), text(&h), "test setup: not all is selected");
    closed_and_in_text(&mut h, "Shift+F10, Select All");
}
#[test]
fn c2_enter_in_a_menu_of_the_status_bar() {
    let mut h = plain("c2e", 1000.0, 700.0);
    let id = h.query_all_by_label("LF").last().expect("test setup: no LF in the status bar").rect().center();
    // With Tab from a button that leaves the keyboard outside the text.
    key(&mut h, N, Key::F10);
    for _ in 0..80 {
        if focused(&h).name == "LF" {
            break;
        }
        key(&mut h, N, Key::Tab);
    }
    assert_eq!(focused(&h).name, "LF", "test setup: Tab never comes to {id:?}");
    key(&mut h, N, Key::Enter);
    down_to(&mut h, "Windows");
    key(&mut h, N, Key::Enter);
    assert_eq!(h.state().doc().eol, Eol::CrLf, "test setup");
    let gone = wait(&mut h, |h| !menu_open(h));
    assert!(gone, "the line endings were changed, but their menu is still open");
}
#[test]
fn c2_related_enter_in_the_list_of_fonts() {
    let mut h = plain("c2h", 1000.0, 700.0);
    key(&mut h, C, Key::Comma);
    for _ in 0..30 {
        if focused(&h).role == Role::ComboBox {
            break;
        }
        key(&mut h, N, Key::Tab);
    }
    assert_eq!(focused(&h).role, Role::ComboBox, "test setup");
    key(&mut h, N, Key::Enter);
    assert!(menu_open(&h), "test setup: the list does not open");
    let was = h.state().settings.font.clone();
    (0..2).for_each(|_| key(&mut h, N, Key::Tab));
    let name = focused(&h).name;
    key(&mut h, N, Key::Enter);
    assert!(h.state().settings.font != was && h.state().settings.font == name, "test setup: at {name:?}, font {:?}", h.state().settings.font);
    let gone = wait(&mut h, |h| !menu_open(h));
    assert!(gone, "“{name}” was chosen, but the list is still open");
    assert!(h.state().settings_win.is_some(), "the settings were closed with it");
}
/// Enter on what opens a submenu must not close anything.
#[test]
fn c2_guard_enter_opens_submenus() {
    let mut h = plain("c2f", 1000.0, 700.0);
    key(&mut h, N, Key::F10);
    key(&mut h, N, Key::ArrowRight);
    key(&mut h, N, Key::Enter);
    down_to(&mut h, "Convert Case");
    key(&mut h, N, Key::Enter);
    h.run_steps(30);
    assert!(menu_open(&h) && begins(&h, "UPPERCASE").is_some(), "Enter on “Convert Case” does not show what is in it");
    assert!(begins(&h, "Toggle Comment").is_some(), "the menu around it is gone");
    // One Escape or more, and nothing was done.
    for _ in 0..3 {
        key(&mut h, N, Key::Escape);
    }
    assert!(!menu_open(&h) && in_text(&h));
    assert_eq!(text(&h), "one\ntwo\nthree\n");
}
#[test]
fn c2_guard_by_mouse() {
    let mut h = plain("c2g", 1000.0, 700.0);
    click_on(&mut h, "File");
    assert!(menu_open(&h), "test setup");
    let p = in_menu(&h, "New Ctrl").unwrap().rect.center();
    click(&mut h, p);
    assert_eq!((h.state().docs.len(), menu_open(&h)), (2, false));
    // Ctrl+P and other windows opened from a menu get the keyboard.
    key(&mut h, N, Key::F10);
    key(&mut h, N, Key::Enter);
    down_to(&mut h, "Open File by Name");
    key(&mut h, N, Key::Escape);
    assert!(in_text(&h) && !menu_open(&h));
}

// ------------------------------------------------------------------ 3: the same place in long lists and tables

/// `row58` begins line 58 + the lines before it.
struct Long {
    text: String,
    before: usize,
    each: usize,
}
fn long(kind: &str) -> Long {
    let more = "a much longer row with many words in it, so that it is wrapped to several lines on the page and takes far more room than the short ones do, again and again. ".repeat(3);
    let mut t = String::from("# Top\n\n");
    match kind {
        "table" => t += "| n | what |\n|---|---|\n",
        "folded" => t += "<details><summary>Closed part</summary>\n\n",
        _ => {}
    }
    let before = t.lines().count();
    for i in 0..300 {
        let w = if i < 150 { "short" } else { &more };
        t += &match kind {
            "list" => format!("- row{i} {w}\n"),
            "numbers" => format!("{}. row{i} {w}\n", i + 1),
            "table" => format!("| row{i} | {w} |\n"),
            "quote" => format!("> row{i} {w}\n>\n"),
            _ => format!("row{i} {w}\n\n"),
        };
    }
    if kind == "folded" {
        t += "</details>\n\n";
        (0..100).for_each(|i| t += &format!("after{i}\n\n"));
    }
    Long { text: t + "\nend\n", before, each: if matches!(kind, "list" | "numbers" | "table") { 1 } else { 2 } }
}
/// The numbers of the rows that can be seen on the page, from the top.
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
fn same_place_in(kind: &str) {
    let l = long(kind);
    let mut bad = Vec::new();
    for row in [58, 130, 148, 200] {
        let mut h = win(vec![file(&format!("c3{kind}{row}"), "a.md", &l.text)], 1000.0, 700.0);
        scroll_text_to(&mut h, l.before + row * l.each);
        key(&mut h, C, Key::E);
        at_rest(&mut h);
        let seen = rows_seen(&h);
        if !seen.first().is_some_and(|f| f.abs_diff(row) <= 2) {
            bad.push(format!("the text began with row{row}, the page shows {:?} to {:?}", seen.first(), seen.last()));
            continue;
        }
        // On, and back to the text.
        key(&mut h, N, Key::PageDown);
        at_rest(&mut h);
        let seen = rows_seen(&h);
        key(&mut h, C, Key::E);
        h.run_steps(10);
        let line = h.state().doc().scroll_line;
        let now = line.saturating_sub(l.before) / l.each;
        if !seen.first().is_some_and(|f| f.abs_diff(now) <= 2) {
            bad.push(format!("the page began with {:?}, the text with row{now}", seen.first()));
        }
    }
    assert!(bad.is_empty(), "{kind}: {}", bad.join("\n"));
}
#[test]
fn c3_list() {
    same_place_in("list");
}
#[test]
fn c3_numbered_list() {
    same_place_in("numbers");
}
#[test]
fn c3_table() {
    same_place_in("table");
}
#[test]
fn c3_related_quote() {
    same_place_in("quote");
}
#[test]
fn c3_guard_paragraphs() {
    same_place_in("paragraphs");
}
#[test]
fn c3_folded_part() {
    let l = long("folded");
    let mut h = win(vec![file("c3f", "a.md", &l.text)], 1000.0, 700.0);
    scroll_text_to(&mut h, l.before + 58 * l.each);
    key(&mut h, C, Key::E);
    at_rest(&mut h);
    let r = find(&h, "Closed part").map(|i| i.rect);
    assert!(r.is_some_and(|r| r.top() > 100.0 && r.bottom() < 670.0), "the text was within “Closed part”, but its title is not on the screen: {r:?}");
}
fn writing_beside(kind: &str) {
    let l = long(kind);
    let mut bad = Vec::new();
    for row in [59, 130] {
        let mut h = win(vec![file(&format!("c3w{kind}{row}"), "a.md", &l.text)], 1100.0, 700.0);
        key(&mut h, CS, Key::E);
        at_rest(&mut h);
        let line = l.before + row * l.each;
        let d = h.state_mut().doc_mut();
        let p = d.line_start(line) + d.rope.line(line).to_string().find(&format!("row{row}")).unwrap() + format!("row{row}").len();
        d.set_cursor(p, false);
        // Near the top: the page shows fewer rows than the text.
        d.scroll_to_cursor = false;
        scroll_text_to(&mut h, line - 4);
        at_rest(&mut h);
        typ(&mut h, " WRITTEN");
        at_rest(&mut h);
        let seen = rows_seen(&h);
        if !seen.contains(&row) {
            bad.push(format!("written in row{row}, the page beside it shows {:?} to {:?}", seen.first(), seen.last()));
        }
    }
    assert!(bad.is_empty(), "{kind}: {}", bad.join("\n"));
}
#[test]
fn c3_writing_in_a_list_beside_the_page() {
    writing_beside("list");
}
#[test]
fn c3_writing_in_a_table_beside_the_page() {
    writing_beside("table");
}
#[test]
fn c3_guard_writing_in_paragraphs_beside_the_page() {
    writing_beside("paragraphs");
}
/// Scrolled to the end, both are at the end.
#[test]
fn c3_guard_the_ends() {
    let l = long("list");
    let mut h = win(vec![file("c3e", "a.md", &l.text)], 1100.0, 700.0);
    key(&mut h, CS, Key::E);
    at_rest(&mut h);
    key(&mut h, C, Key::End);
    at_rest(&mut h);
    assert!(rows_seen(&h).contains(&299), "text at its end, page at {:?}", rows_seen(&h));
    key(&mut h, C, Key::Home);
    at_rest(&mut h);
    assert!(rows_seen(&h).contains(&0), "text at its beginning, page at {:?}", rows_seen(&h));
}

// ------------------------------------------------------------------ 4: questions in a small window

type Question = (&'static str, &'static [&'static str]);
/// Asks it and returns the beginning of its title and its buttons.
fn questions() -> Vec<Question> {
    vec![
        ("Save changes to", &["Save", "Cancel", "Don't Save"]),
        ("Reload “", &["Reload", "Cancel"]),
        ("“b.rs” changed on disk", &["Save As…", "Replace it", "Cancel"]),
        ("Open this link?", &["Show Folder", "Open", "Cancel"]),
        ("Trust this folder", &["Use Built-in", "Trust Folder", "Cancel"]),
        ("Replace 12 matches", &["Replace", "Cancel"]),
        ("Move “", &["Move to Trash", "Cancel"]),
    ]
}
fn put(h: &mut H, title: &str) {
    let (id, path) = (h.state().doc().id, h.state().doc().path.clone().unwrap());
    let folder = path.parent().unwrap().to_path_buf();
    let a = h.state_mut();
    match title {
        "Save changes to" => a.confirm_close = Some(id),
        "Reload “" => a.asks.push(Ask::Reload { doc: id }),
        "“b.rs” changed on disk" => a.asks.push(Ask::Overwrite { doc: id, path: a.docs[a.active].path.clone().unwrap_or_default(), utf8: false, then_close: false }),
        "Open this link?" => a.asks.push(Ask::Open { target: path.display().to_string(), folder: Some(folder), runnable: false }),
        "Trust this folder" => a.asks.push(Ask::Trust { doc: 0, folder, tool: "prettier".into() }),
        "Replace 12 matches" => a.asks.push(Ask::ReplaceFiles { files: 3, count: 12 }),
        _ => a.asks.push(Ask::Trash { path }),
    }
    h.run_steps(6);
}
/// Title and buttons are in the window, or come there with the wheel, and no
/// button lies over another or over the text.
fn questions_fit(w: f32, hh: f32) {
    let mut h = win(vec![file(&format!("c4{w}"), "b.rs", "fn main() {}\n")], w, hh);
    typ(&mut h, "x");
    let mut bad = Vec::new();
    for (title, buttons) in questions() {
        put(&mut h, title);
        let t = begins(&h, title).unwrap_or_else(|| panic!("test setup: “{title}” is not asked")).rect;
        if t.left() < -1.0 || t.right() > w + 1.0 {
            bad.push(format!("“{title}…”: its title goes from {:.0} to {:.0}", t.left(), t.right()));
        }
        let mid = window(&h).center();
        for b in buttons {
            if !scroll_until(&mut h, mid, |h| inside(h, rect_of(h, b))) {
                let r = rect_of(&h, b);
                bad.push(format!("“{title}…”: “{b}” is at {:.0}..{:.0}, {:.0}..{:.0}", r.left(), r.right(), r.top(), r.bottom()));
            }
        }
        let all: Vec<(&str, egui::Rect)> = buttons.iter().map(|b| (*b, rect_of(&h, b))).collect();
        for (i, a) in all.iter().enumerate() {
            bad.extend(all[i + 1..].iter().filter(|b| over(a.1, b.1)).map(|b| format!("“{title}…”: “{}” lies over “{}”", a.0, b.0)));
            if over(a.1, begins(&h, title).unwrap().rect) {
                bad.push(format!("“{title}…”: “{}” lies over the title", a.0));
            }
        }
        key(&mut h, N, Key::Escape);
        assert!(!h.state().asking(), "test setup: Escape does not end “{title}”");
    }
    assert!(bad.is_empty(), "window of {w} x {hh}:\n{}", bad.join("\n"));
}
#[test]
fn c4_questions_at_360() {
    questions_fit(360.0, 640.0);
}
#[test]
fn c4_questions_at_300() {
    questions_fit(300.0, 260.0);
}
/// The smallest the window can be made (main.rs).
#[test]
fn c4_questions_at_240() {
    questions_fit(240.0, 160.0);
}
#[test]
fn c4_guard_questions_in_a_usual_window() {
    questions_fit(1000.0, 700.0);
    // In one row, and not wider than before.
    let mut h = win(vec![file("c4g", "b.rs", "fn main() {}\n")], 1000.0, 700.0);
    for (title, buttons) in questions() {
        put(&mut h, title);
        let r: Vec<egui::Rect> = buttons.iter().map(|b| rect_of(&h, b)).collect();
        assert!(r.iter().all(|a| (a.center().y - r[0].center().y).abs() < 2.0), "“{title}”: the buttons are not in one row");
        let all = r.iter().fold(r[0], |a, b| a.union(*b));
        assert!(all.width() < 460.0, "“{title}”: {} wide", all.width());
        key(&mut h, N, Key::Escape);
    }
}

/// Messages at the bottom are as wide as their text up to 420.
#[test]
fn c4_related_a_message_in_a_small_window() {
    let mut bad = Vec::new();
    for w in [240.0, 300.0, 360.0] {
        let mut h = plain(&format!("c4m{w}"), w, 260.0);
        let long = "The settings file has an error, so this change was not saved";
        h.state_mut().toast(long, true);
        h.run_steps(20);
        let r = begins(&h, "The settings file").or(items(&h).into_iter().find(|i| i.name.contains(long))).expect("test setup: no message").rect;
        if !inside(&h, r) {
            bad.push(format!("window of {w}: the message goes from {:.0} to {:.0}", r.left(), r.right()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

// ------------------------------------------------------------------ 5: menus higher than the window

/// In the window, and not cut off by the edge of its menu.
fn shown(h: &H, i: &Item) -> bool {
    inside(h, i.rect) && painted(h).iter().any(|(t, r)| t.len() > 0 && i.name.contains(t.trim()) && i.rect.expand(2.0).contains_rect(*r))
}
/// Down through a whole menu: everything one comes to can be seen.
fn walk(h: &mut H, what: &str, bad: &mut Vec<String>) -> usize {
    let mut names: Vec<String> = Vec::new();
    for _ in 0..60 {
        key(h, N, Key::ArrowDown);
        h.run_steps(20);
        let f = focused(h);
        if names.contains(&f.name) {
            break;
        }
        if !shown(h, &f) {
            bad.push(format!("{what}: “{}” has the keyboard at {:.0}..{:.0}", f.name, f.rect.top(), f.rect.bottom()));
        }
        names.push(f.name);
    }
    names.len()
}
const MENUS: [&str; 6] = ["File", "Edit", "Search", "View", "Encoding", "Language"];
fn menus_by_keyboard(w: f32, hh: f32, which: &[&str]) {
    let mut bad = Vec::new();
    for (n, name) in MENUS.into_iter().enumerate().filter(|m| which.contains(&m.1)) {
        let mut h = plain(&format!("c5{w}{name}"), w, hh);
        key(&mut h, N, Key::F10);
        (0..n).for_each(|_| key(&mut h, N, Key::ArrowRight));
        assert_eq!(focused(&h).name, name, "test setup");
        key(&mut h, N, Key::Enter);
        let n = walk(&mut h, name, &mut bad);
        assert!(n > 2, "test setup: only {n} items in {name}");
    }
    assert!(bad.is_empty(), "window of {w} x {hh}, not seen:\n{}", bad.join("\n"));
}
#[test]
fn c5_by_keyboard_in_a_low_window() {
    menus_by_keyboard(1000.0, 420.0, &MENUS);
}
#[test]
fn c5_guard_by_keyboard_in_a_usual_window() {
    menus_by_keyboard(1000.0, 740.0, &MENUS[..5]);
}
/// The menu Language is too high for the window as it is at first (main.rs).
#[test]
fn c5_related_languages_in_a_usual_window() {
    menus_by_keyboard(1120.0, 740.0, &["Language"]);
}
#[test]
fn c5_by_keyboard_in_a_small_window() {
    let mut h = plain("c5s", 300.0, 260.0);
    let mut bad = Vec::new();
    key(&mut h, N, Key::F10);
    key(&mut h, N, Key::Enter);
    down_to(&mut h, "File");
    key(&mut h, N, Key::ArrowRight);
    assert!(focused(&h).name.starts_with("New"), "test setup: {:?}", focused(&h));
    assert!(walk(&mut h, "File", &mut bad) > 10, "test setup");
    (0..4).for_each(|_| key(&mut h, N, Key::Escape));
    key(&mut h, S, Key::F10);
    assert!(walk(&mut h, "the menu of the text", &mut bad) > 6, "test setup");
    assert!(bad.is_empty(), "not seen:\n{}", bad.join("\n"));
}
#[test]
fn c5_with_the_mouse() {
    let mut bad = Vec::new();
    let mut h = plain("c5m", 1000.0, 420.0);
    click_on(&mut h, "File");
    let at = in_menu(&h, "Save As").expect("test setup").rect.center();
    if !scroll_until(&mut h, at, |h| in_menu(h, "Quit").is_some_and(|q| shown(h, &q))) {
        bad.push(format!("“Quit” is at {:?}", in_menu(&h, "Quit").map(|i| i.rect)));
    } else if !menu_open(&h) {
        bad.push("the wheel closed the menu".into());
    }
    let mut h = plain("c5n", 1000.0, 260.0);
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    click_with(&mut h, r.min + vec2(80.0, 30.0), egui::PointerButton::Secondary);
    let at = in_menu(&h, "Select All").expect("test setup: no menu").rect.center();
    if !scroll_until(&mut h, at, |h| in_menu(h, "Fold or Unfold").is_some_and(|q| shown(h, &q))) {
        bad.push(format!("“Fold or Unfold Here” of the text's menu is at {:?}", in_menu(&h, "Fold or Unfold").map(|i| i.rect)));
    }
    assert!(bad.is_empty(), "with the wheel over the menu: {}", bad.join("\n"));
}
/// Opened far down in the window, it moves up and is as high as it has to be.
#[test]
fn c5_guard_the_menu_of_the_text_far_down() {
    let mut h = win(vec![file("c5t", "a.md", "# x\n\nwords\n")], 1100.0, 760.0);
    for y in [150.0, 400.0, 700.0] {
        click_with(&mut h, pos2(400.0, y), egui::PointerButton::Secondary);
        h.run_steps(20);
        for n in ["Cut", "Select All", "Beautify", "Fold or Unfold", "Markdown: List of Headings"] {
            let i = in_menu(&h, n).unwrap_or_else(|| panic!("test setup: no “{n}”"));
            assert!(shown(&h, &i), "opened at {y}, “{n}” cannot be seen: {:?}", i.rect);
        }
        let last = items(&h).into_iter().find(|i| i.name.contains("Side by Side") && i.rect.width() > 150.0).expect("test setup");
        assert!(shown(&h, &last), "opened at {y}, the last item cannot be seen: {:?}", last.rect);
        click(&mut h, last.rect.center());
        assert!(h.state().split(), "opened at {y}, a click on the last item does nothing");
        key(&mut h, CS, Key::E);
        assert!(!h.state().split(), "test setup");
    }
}
/// Where all fits, nothing is hidden, and submenus open beside the menu.
#[test]
fn c5_guard_submenus() {
    let mut h = plain("c5g", 1000.0, 740.0);
    click_on(&mut h, "File");
    for n in ["New Ctrl", "Open Containing Folder", "Close All Tabs", "Quit"] {
        let r = in_menu(&h, n).unwrap().rect;
        assert!(inside(&h, r) && r.width() > 150.0, "“{n}” is at {r:?}");
    }
    key(&mut h, N, Key::Escape);
    click_on(&mut h, "Edit");
    let p = in_menu(&h, "Line Operations").unwrap().rect;
    mouse(&mut h, p.center(), None);
    h.run_steps(40);
    let s = in_menu(&h, "Sort Lines").or(in_menu(&h, "Join Lines")).expect("the submenu does not open under the mouse").rect;
    assert!(inside(&h, s) && s.left() > p.right() - 10.0, "the submenu is at {s:?}, its item at {p:?}");
    assert!(sees(&h, "Join Lines"), "the submenu is cut off");
}

// ------------------------------------------------------------------ 6: banners

const BANNERS: [(&str, &[&str]); 4] = [
    ("This file changed on disk", &["Reload from disk", "Keep my version"]),
    ("Your changes are not saved", &["Save as administrator", "Try again", "Save As…"]),
    ("This file no longer exists", &["Save"]),
    ("You may read this file", &["Save as administrator", "Save As…"]),
];
fn banner(h: &mut H, n: usize) {
    let d = h.state_mut().doc_mut();
    (d.disk_changed, d.save_error, d.no_write) = (None, None, false);
    match n {
        0 => d.disk_changed = Some(DiskChange::Modified),
        1 => (d.save_error, d.no_write) = (Some("Permission denied (os error 13)".into()), true),
        2 => d.disk_changed = Some(DiskChange::Deleted),
        _ => d.no_write = true,
    }
    h.run_steps(3);
}
fn banner_parts(h: &H, n: usize) -> (egui::Rect, Vec<(&'static str, egui::Rect)>) {
    let (t, b) = BANNERS[n];
    let label = begins(h, t).unwrap_or_else(|| panic!("test setup: no banner “{t}”")).rect;
    // Not the ones of the toolbar with the same name.
    let area = label.expand2(vec2(2000.0, 90.0));
    let at = |b: &str| items(h).into_iter().filter(|i| i.role == Role::Button && i.name == b && i.rect.intersects(area) && i.rect.top() > 100.0).last();
    (label, b.iter().map(|b| (*b, at(b).unwrap_or_else(|| panic!("test setup: no button “{b}”")).rect)).collect())
}
#[test]
fn c6_buttons_beside_their_text() {
    let mut bad = Vec::new();
    let mut h = win(vec![file("c6a", "a.txt", "one\n")], 1000.0, 500.0);
    typ(&mut h, "x");
    for n in 0..4 {
        banner(&mut h, n);
        let mut wrong = Vec::new();
        for w in (300..1400).step_by(20) {
            h.set_size(vec2(w as f32, 500.0));
            h.run_steps(3);
            let (label, b) = banner_parts(&h, n);
            let worse = b.iter().find_map(|(name, r)| {
                let out = !inside(&h, *r);
                let on = over(*r, label);
                let each = b.iter().any(|o| o.0 != *name && over(o.1, *r));
                (out || on || each).then(|| format!("“{name}” {}", if out { "leaves the window" } else if on { "lies over the text" } else { "lies over another button" }))
            });
            if let Some(why) = worse {
                wrong.push((w, why));
            }
        }
        if let (Some(a), Some(b)) = (wrong.first(), wrong.last()) {
            bad.push(format!("“{}…”: {} of 55 widths, from {} ({}) to {} ({})", BANNERS[n].0, wrong.len(), a.0, a.1, b.0, b.1));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// Where there is room, all is in one row, and the text begins right below.
#[test]
fn c6_guard_one_row_in_a_wide_window() {
    let mut h = win(vec![file("c6b", "a.txt", "one\n")], 1400.0, 500.0);
    typ(&mut h, "x");
    for n in 0..4 {
        banner(&mut h, n);
        let (label, b) = banner_parts(&h, n);
        for (name, r) in &b {
            assert!((r.center().y - label.center().y).abs() < 6.0 && r.left() > label.right(), "“{name}” is at {r:?}, the text at {label:?}");
        }
        let top = h.ctx.read_response(h.state().editor.id()).unwrap().rect.top();
        assert!(top - label.top() < 45.0, "the banner is {} high", top - label.top());
        // The buttons work.
        if n == 0 {
            click(&mut h, b[1].1.center());
            assert_eq!(h.state().doc().disk_changed, None, "“Keep my version” does nothing");
        }
    }
}

// ------------------------------------------------------------------ 7: F6 in the reading view

fn folder_page(folder: &str) -> H {
    let f = file(folder, "a.md", (0..80).map(|i| format!("# Part {i}\n\nwords {i}\n\n")).collect::<String>());
    let d = f.parent().unwrap().to_path_buf();
    let mut h = win(vec![f, d], 1000.0, 700.0);
    assert!(wait(&mut h, |h| sees(h, "a.md") && h.state().tree.is_some()), "test setup");
    key(&mut h, C, Key::E);
    at_rest(&mut h);
    assert!(h.state().reading() && !in_text(&h), "test setup");
    h
}
fn in_folder(h: &H) -> bool {
    h.ctx.memory(|m| m.focused()) == Some(tree::focus_id())
}
fn in_find(h: &H) -> bool {
    h.ctx.memory(|m| m.focused()) == Some(egui::Id::unique(FIND_FIELD))
}
/// Presses F6 up to six times until it is so.
fn f6_to(h: &mut H, there: impl Fn(&H) -> bool) -> bool {
    (0..6).any(|_| {
        key(h, N, Key::F6);
        there(h)
    })
}
#[test]
fn c7_f6_goes_to_the_folder_panel() {
    let mut h = folder_page("c7a");
    assert!(f6_to(&mut h, in_folder), "six times F6 in the reading view, and the folder panel never has the keyboard");
    // And back: the keys scroll the page.
    assert!(f6_to(&mut h, |h| h.ctx.memory(|m| m.focused()).is_none()), "F6 does not come back to the page");
    let a = h.state().md_preview.offset();
    key(&mut h, N, Key::PageDown);
    at_rest(&mut h);
    assert!(h.state().md_preview.offset() > a + 100.0, "back on the page, Page Down does not scroll it");
}
#[test]
fn c7_f6_goes_to_the_find_bar() {
    let mut h = folder_page("c7b");
    key(&mut h, C, Key::F);
    assert!(wait(&mut h, in_find), "test setup");
    assert!(f6_to(&mut h, |h| h.ctx.memory(|m| m.focused()).is_none()), "test setup: F6 does not leave the find bar");
    assert!(f6_to(&mut h, in_find), "six times F6 on the page, and the open find bar never has the keyboard");
}
#[test]
fn c7_guard_f6_in_the_text() {
    let mut h = folder_page("c7c");
    key(&mut h, C, Key::E);
    assert!(wait(&mut h, in_text), "test setup");
    let mut at = Vec::new();
    for _ in 0..4 {
        key(&mut h, N, Key::F6);
        at.push(if in_folder(&h) { "folder" } else if in_text(&h) { "text" } else { "?" });
    }
    assert_eq!(at, ["folder", "text", "folder", "text"]);
}
/// With nothing else open, F6 leaves the page as it is.
#[test]
fn c7_guard_f6_with_the_page_alone() {
    let mut h = win(vec![file("c7d", "a.md", "words\n\n".repeat(200))], 1000.0, 700.0);
    key(&mut h, C, Key::E);
    at_rest(&mut h);
    key(&mut h, N, Key::F6);
    key(&mut h, N, Key::PageDown);
    at_rest(&mut h);
    assert!(h.state().md_preview.offset() > 100.0, "Page Down does not scroll the page after F6");
}

// ------------------------------------------------------------------ 8: Escape and the list of fonts

fn font_list(folder: &str) -> H {
    let mut h = plain(folder, 1000.0, 700.0);
    key(&mut h, C, Key::Comma);
    let r = items(&h).into_iter().find(|i| i.role == Role::ComboBox).expect("test setup: no list of fonts").rect;
    click(&mut h, r.center());
    assert!(menu_open(&h), "test setup: the list does not open");
    h
}
#[test]
fn c8_escape_closes_the_list_of_fonts() {
    let mut h = font_list("c8a");
    key(&mut h, N, Key::Escape);
    assert!(!menu_open(&h), "Escape was pressed, the list of fonts is still open");
    assert!(h.state().settings_win.is_some(), "the settings were closed with the list");
    key(&mut h, N, Key::Escape);
    assert!(h.state().settings_win.is_none(), "the second Escape does not close the settings");
    assert!(wait(&mut h, in_text), "the keyboard is not back in the text");
}
#[test]
fn c8_guard_escape_in_the_settings() {
    let mut h = plain("c8b", 1000.0, 700.0);
    key(&mut h, C, Key::Comma);
    assert!(h.state().settings_win.is_some());
    key(&mut h, N, Key::Escape);
    assert!(h.state().settings_win.is_none(), "Escape does not close the settings");
    // While keys are waited for, it only ends that.
    key(&mut h, C, Key::Comma);
    click_on(&mut h, "Shortcuts");
    click_on(&mut h, "Keys for New: Ctrl+N");
    assert!(h.state().settings_win.as_ref().unwrap().waiting.is_some(), "test setup");
    key(&mut h, N, Key::Escape);
    assert!(h.state().settings_win.as_ref().is_some_and(|w| w.waiting.is_none()));
    // With the find bar open behind it, that one stays.
    key(&mut h, N, Key::Escape);
    key(&mut h, C, Key::F);
    key(&mut h, C, Key::Comma);
    key(&mut h, N, Key::Escape);
    assert!(h.state().settings_win.is_none() && h.state().find_open);
}

// ------------------------------------------------------------------ 9, 10: find on the page

/// The match one is at, as far as it can be seen.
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
/// Every match, one after the other, is on the screen when one is at it.
fn all_matches_shown(h: &mut H, word: &str, n: usize) {
    key(h, C, Key::F);
    typ(h, word);
    at_rest(h);
    assert_eq!(h.state().md_preview.matches().1, n, "test setup");
    let mut bad = Vec::new();
    for _ in 0..n {
        key(h, N, Key::Enter);
        at_rest(h);
        let at = h.state().md_preview.matches().0;
        assert!(at.is_some(), "test setup: at no match");
        if current_match(h).is_none() {
            bad.push(at.unwrap() + 1);
        }
    }
    assert!(bad.is_empty(), "the bar says it is at match {bad:?} of {n}, but no such match is on the screen");
}
fn wide_row(needle: usize) -> String {
    let cells: String = (0..30).map(|i| if i == needle { " needle |".into() } else { format!(" cell{i}wide |") }).collect();
    let head: String = (0..30).map(|i| format!(" column{i}wide |")).collect();
    format!("|{head}\n|{}\n|{cells}\n", "---|".repeat(30))
}
#[test]
fn c9_match_at_the_end_of_a_long_code_line() {
    let mut h = reading("c9a", &format!("needle\n\n```\nshort\n{} needle\n```\n\nend\n", "long ".repeat(60)));
    all_matches_shown(&mut h, "needle", 2);
}
#[test]
fn c9_match_in_a_far_column() {
    let mut h = reading("c9b", &format!("needle\n\n{}\nend\n", wide_row(28)));
    all_matches_shown(&mut h, "needle", 2);
}
/// Back again: the first match of a line whose end was shown before.
#[test]
fn c9_from_the_end_of_the_line_to_its_beginning() {
    let mut h = reading("c9c", &format!("```\nneedle {} needle\n```\n\nend\n", "long ".repeat(60)));
    all_matches_shown(&mut h, "needle", 2);
}
#[test]
fn c9_guard_matches_up_and_down() {
    let words: String = (0..60).map(|i| format!("words {i}\n\n")).collect();
    let mut h = reading("c9d", &format!("needle\n\n{words}- needle\n\n{words}```\nneedle\n```\n\n{words}"));
    all_matches_shown(&mut h, "needle", 3);
}
/// One who scrolled a code box to the side finds it so again: only going to a
/// match moves it.
#[test]
fn c9_guard_scrolling_sideways_by_hand() {
    let mut h = reading("c9e", &format!("```\nneedle {}\n```\n\nend\n", "long ".repeat(60)));
    key(&mut h, C, Key::F);
    typ(&mut h, "needle");
    at_rest(&mut h);
    let left = |h: &H| items(h).into_iter().find(|i| i.name.starts_with("needle long")).expect("test setup").rect.left();
    let before = left(&h);
    let p = items(&h).into_iter().find(|i| i.name.starts_with("needle long")).unwrap().rect.left_center() + vec2(100.0, 0.0);
    h.event(egui::Event::PointerMoved(p));
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(-300.0, 0.0), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
    h.run_steps(60);
    assert!(left(&h) < before - 200.0, "it does not stay where it was scrolled to: {} -> {}", before, left(&h));
}

/// Neither the bar nor a message may say that there is nothing.
fn claims_nothing(h: &H) -> Option<String> {
    items(h).into_iter().map(|i| i.name).chain(painted(h).into_iter().map(|p| p.0)).find(|n| n.contains("No results") && !n.contains("open"))
}
fn found_in_folded(folder: &str, t: &str) {
    let mut h = reading(folder, t);
    assert!(!sees(&h, "foldedword"), "test setup: it is not folded");
    key(&mut h, C, Key::F);
    typ(&mut h, "foldedword");
    at_rest(&mut h);
    assert_eq!(claims_nothing(&h), None, "the word is in a folded part of the page");
    key(&mut h, N, Key::Enter);
    at_rest(&mut h);
    assert_eq!(claims_nothing(&h), None, "after Enter, with the word in a folded part of the page");
}
#[test]
fn c10_word_in_closed_details() {
    found_in_folded("c10a", "start\n\n<details><summary>Closed</summary>\n\nfoldedword\n\n</details>\n\nend\n");
}
#[test]
fn c10_word_in_a_folded_callout() {
    found_in_folded("c10b", "start\n\n> [!NOTE]- Shut\n> foldedword\n\nend\n");
}
#[test]
fn c10_guard_a_word_that_is_nowhere() {
    let mut h = reading("c10c", "start\n\n<details><summary>Closed</summary>\n\nfoldedword\n\n</details>\n\nend\n");
    key(&mut h, C, Key::F);
    typ(&mut h, "absent");
    at_rest(&mut h);
    assert!(claims_nothing(&h).is_some(), "nothing is found, and the bar does not say so");
    assert!(!sees(&h, "foldedword"), "searching for something else opened the closed part");
}

// ------------------------------------------------------------------ 11: more than 300 entries

/// The row with this at its end, in the list of the palette, wholly to be seen.
fn row_seen(h: &H, name: &str) -> bool {
    painted(h).iter().any(|(t, r)| t.trim_end().ends_with(name) && r.top() > 100.0 && r.bottom() < 520.0)
}
#[test]
fn c11_going_down_a_long_list_of_headings() {
    let t: String = (0..500).map(|i| format!("# Head {i}\n\nwords\n\n")).collect();
    let mut h = win(vec![file("c11a", "a.md", t)], 1000.0, 700.0);
    key(&mut h, CA, Key::O);
    for _ in 0..350 {
        h.key_press_modifiers(N, Key::ArrowDown);
        h.run_steps(1);
    }
    h.run_steps(90);
    let seen: Vec<String> = painted(&h).into_iter().filter(|t| t.0.contains("Head ") && t.1.bottom() < 520.0).map(|t| t.0).collect();
    let there = row_seen(&h, "Head 350");
    key(&mut h, N, Key::Enter);
    let d = h.state().doc();
    let now = d.rope.line(d.line_of(d.cursor)).to_string();
    assert_eq!(now, "# Head 350\n", "test setup");
    assert!(there, "Enter goes to “Head 350”, but the list showed {:?} to {:?}", seen.first(), seen.last());
}
#[test]
fn c11_guard_a_short_list_and_typing() {
    let t: String = (0..500).map(|i| format!("# Head {i}\n\nwords\n\n")).collect();
    let mut h = win(vec![file("c11b", "a.md", t)], 1000.0, 700.0);
    key(&mut h, CA, Key::O);
    for _ in 0..200 {
        h.key_press_modifiers(N, Key::ArrowDown);
        h.run_steps(1);
    }
    h.run_steps(90);
    assert!(row_seen(&h, "Head 200"));
    typ(&mut h, "head 432");
    h.run_steps(60);
    assert!(row_seen(&h, "Head 432"), "typing does not find it");
    key(&mut h, N, Key::Enter);
    let d = h.state().doc();
    assert_eq!(d.rope.line(d.line_of(d.cursor)).to_string(), "# Head 432\n");
}
/// All of them drawn in every frame would be slow.
#[test]
fn c11_guard_very_many_headings() {
    let t: String = (0..20_000).map(|i| format!("# Head {i}\n")).collect();
    let mut h = win(vec![file("c11c", "a.md", t)], 1000.0, 700.0);
    key(&mut h, CA, Key::O);
    h.run_steps(20);
    let t = Instant::now();
    h.run_steps(20);
    let each = t.elapsed().as_millis() / 20;
    println!("{each} ms a frame");
    assert!(each < 250, "{each} ms for every frame with the list open");
}

// ------------------------------------------------------------------ 12: the status bar

/// Text and buttons of the status bar.
fn bar(h: &H) -> Vec<Item> {
    let bottom = window(h).bottom();
    items(h).into_iter().filter(|i| matches!(i.role, Role::Button | Role::Label) && i.rect.top() > bottom - 28.0 && i.rect.width() > 1.0 && !i.name.trim().is_empty()).collect()
}
fn full_bar(folder: &str) -> H {
    let t: String = (0..1200).map(|i| format!("words here {i}\n")).collect();
    let mut h = win(vec![file(folder, "a.md", t)], 1400.0, 500.0);
    key(&mut h, C, Key::A);
    h
}
fn bar_is_clear(h: &mut H, what: &str) {
    let mut wrong = Vec::new();
    for w in (240..1400).step_by(20) {
        h.set_size(vec2(w as f32, 500.0));
        h.run_steps(3);
        let b = bar(h);
        assert!(b.len() > 1, "test setup");
        let why = b.iter().enumerate().find_map(|(i, a)| {
            let on = b[i + 1..].iter().find(|b| over(a.rect, b.rect)).map(|b| format!("“{}” and “{}” lie on each other", a.name.trim(), b.name.trim()));
            on.or((!inside(h, a.rect)).then(|| format!("“{}” leaves the window", a.name.trim())))
        });
        wrong.extend(why.map(|y| (w, y)));
    }
    if let (Some(a), Some(b)) = (wrong.first(), wrong.last()) {
        panic!("{what}: at {} of 58 widths, from {} ({}) to {} ({})", wrong.len(), a.0, a.1, b.0, b.1);
    }
}
#[test]
fn c12_with_everything_selected() {
    let mut h = full_bar("c12a");
    bar_is_clear(&mut h, "all selected");
}
#[test]
fn c12_with_all_there_can_be() {
    let mut h = full_bar("c12b");
    let d = h.state_mut().doc_mut();
    (d.overwrite, d.read_only, d.mixed_eol) = (true, true, true);
    h.state_mut().recording = Some(vec![]);
    h.state_mut().settings.editor.font_size = 16.0;
    bar_is_clear(&mut h, "selected, overwriting, zoomed, recording, read-only");
}
#[test]
fn c12_guard_nothing_selected() {
    let mut h = win(vec![file("c12c", "a.rs", "fn main() {}\n")], 1400.0, 500.0);
    bar_is_clear(&mut h, "nothing selected");
}
#[test]
fn c12_guard_what_is_shown() {
    let mut h = full_bar("c12d");
    let has = |h: &H, w: &str| bar(h).iter().any(|i| i.name.contains(w));
    for w in ["Ln ", "selected (", "1201 lines", "words selected", "Spaces: ", "LF", "UTF-8", "Markdown"] {
        assert!(has(&h, w), "“{w}” is not in a bar of 1400: {:?}", bar(&h).iter().map(|b| b.name.clone()).collect::<Vec<_>>());
    }
    h.set_size(vec2(300.0, 500.0));
    h.run_steps(3);
    assert!(has(&h, "Ln ") && has(&h, "Markdown"), "a bar of 300 must keep the place and the language");
}

// ------------------------------------------------------------------ 13: boxes in definitions and footnotes

fn boxes_work(folder: &str, t: &str) {
    let mut h = reading(folder, t);
    let names: Vec<String> = items(&h).into_iter().filter(|i| i.role == Role::CheckBox).map(|i| i.name).collect();
    assert_eq!(names.len(), t.matches("[ ]").count(), "test setup: boxes on the page: {names:?}");
    let mut bad = Vec::new();
    for n in names {
        let before = text(&h);
        let l: usize = n.rsplit(' ').next().unwrap().parse().unwrap();
        click_on(&mut h, &n);
        at_rest(&mut h);
        let now = text(&h);
        let want: String = before.split_inclusive('\n').enumerate().map(|(i, x)| if i + 1 == l { x.replacen("[ ]", "[x]", 1) } else { x.to_string() }).collect();
        if now != want {
            bad.push(format!("{:?} -> {:?}", before.lines().nth(l - 1).unwrap(), now.lines().nth(l - 1).unwrap()));
        }
    }
    assert!(bad.is_empty(), "the box is clicked, its line stays or is wrong: {}", bad.join("; "));
}
#[test]
fn c13_in_a_definition() {
    boxes_work("c13a", "term\n: - [ ] bread\n\nend\n");
}
#[test]
fn c13_in_a_footnote() {
    boxes_work("c13b", "words[^1]\n\n[^1]: - [ ] milk\n");
}
#[test]
fn c13_in_a_footnote_with_a_longer_name() {
    boxes_work("c13c", "words[^some-note]\n\n[^some-note]: 1. [ ] milk\n");
}
#[test]
fn c13_guard_boxes_elsewhere() {
    boxes_work("c13d", "- [ ] a\n  - [ ] b\n\n> - [ ] c\n\n1. [ ] d\n\n> [!NOTE]\n> * [ ] e\n\nterm\n: words\n\n  - [ ] f\n");
}
/// What only looks like a task is none.
#[test]
fn c13_guard_what_is_no_task() {
    for t in ["text [ ] x", ": text - [ ] x", "[^1]: text [ ] x", "[link]: - x", "a: - [ ] x", "`- [ ] x`"] {
        assert_eq!(crate::mddom::task_mark(t), None, "{t:?}");
    }
    assert_eq!(crate::mddom::task_mark("- [ ] x"), Some(3));
}

// ------------------------------------------------------------------ 14: the page with Tab

/// Tab until this has the keyboard.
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
/// What is drawn at this place: small things only, not the whole page.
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
const TABS: &str = "Words with a [near link](b.md) here.\n\n- [ ] first task\n\n<details><summary>More</summary>\n\nhidden\n\n</details>\n\nend\n";
#[test]
fn c14_one_sees_where_the_keyboard_is() {
    let mut h = reading("c14a", TABS);
    let mut bad = Vec::new();
    for (role, name) in [(Role::Link, "near link"), (Role::CheckBox, "Task on line 3"), (Role::DisclosureTriangle, "More")] {
        assert!(tab_to(&mut h, role, name), "test setup: Tab does not get to {name}");
        h.run_steps(40);
        let (r, with) = (focused(&h).rect, drawn_at(&h, focused(&h).rect));
        assert!(!with.is_empty(), "test setup");
        h.ctx.memory_mut(|m| {
            if let Some(f) = m.focused() {
                m.surrender_focus(f);
            }
        });
        h.run_steps(40);
        assert!(h.state().reading() && !focused(&h).focus, "test setup");
        if drawn_at(&h, r) == with {
            bad.push(format!("{role:?} “{name}”"));
        }
    }
    assert!(bad.is_empty(), "these look the same with the keyboard at them and without: {}", bad.join(", "));
}
#[test]
fn c14_tab_reaches_what_is_further_down() {
    let words: String = (0..80).map(|i| format!("words {i}\n\n")).collect();
    let mut h = reading("c14b", &format!("[near](b.md)\n\n{words}[far](c.md)\n\n- [ ] far task\n\n<details><summary>Far part</summary>\n\nhidden\n\n</details>\n"));
    assert!(tab_to(&mut h, Role::Link, "near"), "test setup");
    let mut bad = Vec::new();
    for (role, name) in [(Role::Link, "far"), (Role::CheckBox, "Task on line"), (Role::DisclosureTriangle, "Far part")] {
        if !tab_to(&mut h, role, name) {
            bad.push(format!("{role:?} “{name}”"));
            continue;
        }
        h.run_steps(60);
        let r = focused(&h).rect;
        if !inside(&h, r) || r.top() < 100.0 {
            bad.push(format!("{role:?} “{name}” (there, but not on the screen: {r:?})"));
        }
    }
    assert!(bad.is_empty(), "200 times Tab from the link above, never at: {}", bad.join(", "));
}
#[test]
fn c14_guard_the_keys_on_the_page() {
    let mut h = reading("c14c", TABS);
    let was = h.state().md_preview.offset();
    assert!(tab_to(&mut h, Role::CheckBox, "Task on line 3"));
    key(&mut h, N, Key::Space);
    at_rest(&mut h);
    assert!(text(&h).contains("- [x] first task"), "Space does not tick the box");
    assert!(tab_to(&mut h, Role::DisclosureTriangle, "More"));
    key(&mut h, N, Key::Enter);
    at_rest(&mut h);
    assert!(sees(&h, "hidden"), "Enter does not open the part");
    assert_eq!(h.state().md_preview.offset(), was, "all was on the screen, and the page moved");
}

// ------------------------------------------------------------------ 15: names for screen readers

fn two_tabs(folder: &str) -> H {
    win(vec![file(folder, "a.md", "# One\n\n## Two\n\n### Three\n"), file(folder, "b.rs", "x\n")], 1100.0, 700.0)
}
#[test]
fn c15_tabs_and_their_close_buttons() {
    let h = two_tabs("c15a");
    let top: Vec<Item> = items(&h).into_iter().filter(|i| i.rect.top() > 60.0 && i.rect.bottom() < 106.0).collect();
    let mut bad = Vec::new();
    for n in ["a.md", "b.rs"] {
        // The path is no name: it is said from its beginning.
        match top.iter().find(|i| i.name.starts_with(n) && matches!(i.role, Role::Tab | Role::Button)) {
            Some(_) => {}
            None => bad.push(format!("the tab “{n}”: {:?}", top.iter().find(|i| i.name.contains(n)).map(|i| (i.role, &i.name)))),
        }
    }
    let close = top.iter().filter(|i| i.role == Role::Button && i.name.contains("Close")).count();
    if close < 2 {
        bad.push(format!("{close} of 2 buttons that close a tab"));
    }
    if !top.iter().any(|i| i.role == Role::Button && i.name.contains("New")) {
        bad.push("the button for a new tab has no role".into());
    }
    assert!(bad.is_empty(), "not told or wrong: {}", bad.join("; "));
}
/// The tree as it is told, without places.
fn told(h: &H) -> String {
    let mut v: Vec<String> = h
        .query_all(By::new())
        .map(|n| {
            let a = n.accesskit_node();
            format!("{:?} {:?} {:?} {:?} {:?} {:?} {}", a.role(), a.label(), a.value(), a.description(), a.is_selected(), a.toggled(), n.is_focused())
        })
        .collect();
    v.sort();
    v.join("\n")
}
fn rows_are_told(h: &mut H, what: &str, rows: &[&str], bad: &mut Vec<String>) {
    let all = items(h);
    let missing: Vec<&&str> = rows.iter().filter(|r| !all.iter().any(|i| i.name.contains(**r) && i.rect.top() > 105.0 && i.rect.height() < 40.0 && !matches!(i.role, Role::TextInput | Role::TextRun | Role::Tab))).collect();
    if !missing.is_empty() {
        bad.push(format!("{what}: no name for the rows {missing:?}"));
    }
    let before = told(h);
    key(h, N, Key::ArrowDown);
    h.run_steps(20);
    if told(h) == before {
        bad.push(format!("{what}: Down goes to the next row, and nothing is told"));
    }
    key(h, N, Key::Escape);
}
#[test]
fn c15_rows_of_the_lists() {
    let mut h = two_tabs("c15b");
    let mut bad = Vec::new();
    key(&mut h, CS, Key::P);
    rows_are_told(&mut h, "commands", &["a.md", "New", "Open…"], &mut bad);
    run(&mut h, Cmd::TabList);
    h.run_steps(5);
    rows_are_told(&mut h, "open tabs", &["a.md", "b.rs"], &mut bad);
    h.state_mut().active = 0;
    h.run_steps(3);
    key(&mut h, CA, Key::O);
    rows_are_told(&mut h, "headings", &["One", "Two", "Three"], &mut bad);
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
#[test]
fn c15_related_the_folder_panel() {
    let mut h = folder_page("c15c");
    file("c15c", "b.md", "x");
    file("c15c", "c.md", "x");
    h.event(egui::Event::WindowFocused(true));
    assert!(wait(&mut h, |h| sees(h, "c.md")), "test setup");
    key(&mut h, C, Key::E);
    assert!(wait(&mut h, in_text), "test setup");
    assert!(f6_to(&mut h, in_folder), "test setup");
    for n in ["b.md", "c.md"] {
        assert!(find(&h, n).is_some_and(|i| i.role == Role::Button), "“{n}” has no name");
    }
    key(&mut h, N, Key::ArrowDown);
    let before = told(&h);
    key(&mut h, N, Key::ArrowDown);
    h.run_steps(10);
    assert!(told(&h) != before, "in the folder panel Down goes to the next file, and nothing is told");
}
#[test]
fn c15_guard_search_in_files_and_the_rest() {
    let f = file("c15d", "a.txt", "needle one\nneedle two\n");
    let d = f.parent().unwrap().to_path_buf();
    let mut h = win(vec![f, d], 1100.0, 700.0);
    settle(&mut h, 200);
    key(&mut h, CS, Key::F);
    typ(&mut h, "needle");
    key(&mut h, N, Key::Enter);
    assert!(wait(&mut h, |h| find(h, "line 2: needle two").is_some()), "the rows of the search in files have no names");
    assert!(find(&h, "a.txt, 2 lines").is_some());
    // Tabs can still be clicked, and their button closes them.
    key(&mut h, N, Key::Escape);
    run(&mut h, Cmd::New);
    assert_eq!(h.state().docs.len(), 2);
}
#[test]
fn c15_guard_clicking_tabs() {
    let mut h = two_tabs("c15e");
    h.state_mut().active = 1;
    h.run_steps(3);
    let p = painted(&h).into_iter().find(|t| t.0 == "a.md" && t.1.top() < 105.0).expect("test setup").1.center();
    click(&mut h, p);
    assert_eq!(h.state().active, 0, "a click on the tab");
    let x = painted(&h).into_iter().filter(|t| t.0 == icon::X && t.1.top() > 60.0 && t.1.top() < 105.0).last().expect("test setup").1.center();
    click(&mut h, x);
    assert_eq!(h.state().docs.len(), 1, "a click on the button that closes it");
}

// ------------------------------------------------------------------ 16: settings after an error in their file

fn tab_width_on_disk(p: &std::path::Path) -> u64 {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(p).unwrap()).expect("the settings file is broken");
    v["editor"]["tab_width"].as_u64().unwrap()
}
/// Settings open on “Editing”, and the file with an error that another
/// program made; one change was refused.
fn refused(folder: &str) -> (H, PathBuf, String) {
    let mut h = plain(folder, 1000.0, 700.0);
    key(&mut h, C, Key::Comma);
    click_on(&mut h, "Editing");
    click_on(&mut h, "Width of the indentation: Larger");
    let p = h.state().settings_path.clone();
    assert!(p.exists(), "test setup: a change is not saved at all");
    let good = std::fs::read_to_string(&p).unwrap();
    std::fs::write(&p, format!("{good} oops")).unwrap();
    h.state_mut().toast = None;
    click_on(&mut h, "Width of the indentation: Larger");
    assert!(h.state().toast.as_ref().is_some_and(|t| t.0.contains("not saved")), "test setup: {:?}", h.state().toast.as_ref().map(|t| &t.0));
    (h, p, good)
}
#[test]
fn c16_changes_after_the_file_was_mended() {
    let (mut h, p, good) = refused("c16a");
    std::fs::write(&p, &good).unwrap();
    h.state_mut().toast = None;
    click_on(&mut h, "Width of the indentation: Larger");
    h.run_steps(5);
    let want = h.state().settings.editor.tab_width as u64;
    let saved = wait(&mut h, |_| tab_width_on_disk(&p) == want);
    let said = h.state().toast.as_ref().map(|t| t.0.clone());
    assert!(saved || said.is_some(), "the file is right again; the window shows a width of {want}, the file has {}, and nothing is said", tab_width_on_disk(&p));
    assert!(saved, "the file is right again, but the change is not saved ({said:?})");
}
/// While the mistake is in it, the file is left alone, and one is told.
#[test]
fn c16_every_refused_change_is_told() {
    let (mut h, p, good) = refused("c16b");
    h.state_mut().toast = None;
    click_on(&mut h, "Width of the indentation: Larger");
    h.run_steps(5);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), format!("{good} oops"), "the file with the mistake was written over");
    assert!(h.state().toast.is_some(), "the second change is not saved either, and nothing is said");
}
#[test]
fn c16_guard_the_file_with_the_mistake() {
    let (mut h, p, good) = refused("c16c");
    // Not one message in every frame, for what was told already.
    h.state_mut().toast = None;
    h.run_steps(30);
    assert!(h.state().toast.is_none(), "the same message again and again");
    key(&mut h, N, Key::Escape);
    run(&mut h, Cmd::Toolbar);
    h.run_steps(5);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), format!("{good} oops"), "the file with the mistake was written over");
}
/// What the other program changed meanwhile must not be lost.
#[test]
fn c16_guard_changes_of_two_programs() {
    let mut h = plain("c16d", 1000.0, 700.0);
    key(&mut h, C, Key::Comma);
    click_on(&mut h, "Editing");
    click_on(&mut h, "Width of the indentation: Larger");
    let p = h.state().settings_path.clone();
    let t = std::fs::read_to_string(&p).unwrap();
    assert!(t.contains("\"font_size\": 14.0"), "test setup");
    std::fs::write(&p, t.replace("\"font_size\": 14.0", "\"font_size\": 20.0")).unwrap();
    click_on(&mut h, "Width of the indentation: Larger");
    let want = h.state().settings.editor.tab_width as u64;
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!((v["editor"]["tab_width"].as_u64(), v["editor"]["font_size"].as_f64()), (Some(want), Some(20.0)));
}

// ------------------------------------------------------------------ 17: pictures after the size was changed

const MEDIA: &str = "$$\\int_0^1 x^2 dx$$\n\n```mermaid\nflowchart LR\n A[One] --> B[Two]\n```\n\nend\n";
/// Pixels of each picture on the page for one pixel of the screen.
fn sharpness(h: &H) -> Vec<f32> {
    let ppp = h.ctx.pixels_per_point();
    let tm = h.ctx.tex_manager();
    let tm = tm.read();
    let mut v = Vec::new();
    for (s, _) in shapes(h) {
        let (id, r) = match &s {
            egui::Shape::Mesh(m) => (m.texture_id, m.calc_bounds()),
            egui::Shape::Rect(r) if r.brush.is_some() => (r.brush.as_ref().unwrap().fill_texture_id, r.rect),
            _ => continue,
        };
        if id == egui::TextureId::default() || r.width() < 20.0 {
            continue;
        }
        if let Some(m) = tm.meta(id) {
            v.push(m.resolution[0] as f32 / (r.width() * ppp));
        }
    }
    v
}
fn drawn_page(folder: &str) -> H {
    let mut h = win(vec![file(folder, "a.md", MEDIA)], 1000.0, 900.0);
    key(&mut h, C, Key::E);
    let t = Instant::now();
    while sharpness(&h).len() < 2 && t.elapsed().as_secs() < 25 {
        settle(&mut h, 40);
    }
    assert_eq!(sharpness(&h).len(), 2, "test setup: formula and diagram are not drawn");
    h
}
/// As sharp as before, within a while.
fn sharp_again(h: &mut H, before: &[f32]) -> bool {
    let ok = |h: &H| {
        let now = sharpness(h);
        now.len() == before.len() && now.iter().zip(before).all(|(n, b)| *n > b * 0.93)
    };
    let t = Instant::now();
    h.run_steps(5);
    while !ok(h) && t.elapsed().as_secs() < 8 {
        settle(h, 40);
    }
    ok(h)
}
#[test]
fn c17_after_the_size_of_menus() {
    let mut h = drawn_page("c17a");
    let before = sharpness(&h);
    h.state_mut().settings.ui_font_size = 20.0;
    assert!(sharp_again(&mut h, &before), "pixels of formula and diagram for a pixel of the screen: {before:?} before, {:?} after", sharpness(&h));
}
/// The window is moved to a screen with twice the pixels.
#[test]
fn c17_related_another_screen() {
    let mut h = drawn_page("c17b");
    let before = sharpness(&h);
    h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(2.0);
    h.run_steps(3);
    assert_eq!(h.ctx.pixels_per_point(), 2.0, "test setup");
    assert!(sharp_again(&mut h, &before), "pixels of formula and diagram for a pixel of the screen: {before:?} before, {:?} on the other screen", sharpness(&h));
}
#[test]
fn c17_guard_opened_with_that_size() {
    let mut h = win(vec![file("c17c", "a.md", MEDIA)], 1000.0, 900.0);
    h.state_mut().settings.ui_font_size = 20.0;
    h.run_steps(10);
    key(&mut h, C, Key::E);
    let t = Instant::now();
    while sharpness(&h).len() < 2 && t.elapsed().as_secs() < 25 {
        settle(&mut h, 40);
    }
    let s = sharpness(&h);
    assert!(s.len() == 2 && s.iter().all(|s| *s > 0.9), "{s:?}");
}
/// Back and forth leaves the page as it was, and at rest.
#[test]
fn c17_guard_back_to_the_first_size() {
    let mut h = drawn_page("c17d");
    let before = sharpness(&h);
    for s in [20.0, 13.5] {
        h.state_mut().settings.ui_font_size = s;
        settle(&mut h, 400);
    }
    assert!(sharp_again(&mut h, &before), "{before:?} -> {:?}", sharpness(&h));
}

// ------------------------------------------------------------------ 18: search in files in a low window

fn files_panel_fits(w: f32, hh: f32) {
    let f = file(&format!("c18{w}"), "a.txt", "needle one\nneedle two\n");
    let d = f.parent().unwrap().to_path_buf();
    let mut h = win(vec![f, d], w, hh);
    settle(&mut h, 200);
    // Without the folder panel beside it.
    if h.state().settings.show_folder {
        h.state_mut().settings.show_folder = false;
        h.run_steps(5);
    }
    key(&mut h, CS, Key::F);
    h.run_steps(20);
    typ(&mut h, "zebra");
    let id = egui::Id::unique(app_files::FILES_FIELD);
    let field = h.ctx.read_response(id).expect("test setup: no field").rect;
    let close = begins(&h, "Close (Esc)").expect("test setup: no close button").rect;
    // Its edge may touch the text of the file, not more.
    let editor = h.ctx.read_response(h.state().editor.id()).expect("test setup").rect;
    println!("field {field:?} close {close:?} editor {editor:?} window {:?}", window(&h));
    // What was typed can be read, and nothing is drawn over it afterwards.
    let all = shapes(&h);
    let at = all.iter().rposition(|(s, _)| matches!(s, egui::Shape::Text(t) if t.galley.text() == "zebra" && field.contains(t.pos)));
    let seen = at.is_some_and(|i| {
        let egui::Shape::Text(t) = &all[i].0 else { return false };
        let r = t.visual_bounding_rect();
        let clip = all[i].1.expand(1.0);
        clip.contains_rect(r) && inside(&h, r) && !all[i + 1..].iter().any(|(s, c)| matches!(s, egui::Shape::Rect(b) if b.fill.a() > 200 && over(b.rect.intersect(*c), r)))
    });
    assert!(seen, "window of {w} x {hh}: what is typed into the field ({field:?}) cannot be seen; the text of the file is at {editor:?}");
    assert!(inside(&h, close) && close.intersect(editor).height() < 6.0, "window of {w} x {hh}: the button that closes the panel is at {close:?}, the text of the file at {editor:?}");
}
#[test]
fn c18_at_300() {
    files_panel_fits(300.0, 260.0);
}
#[test]
fn c18_at_240() {
    files_panel_fits(240.0, 160.0);
}
#[test]
fn c18_guard_wide_and_low() {
    files_panel_fits(1000.0, 200.0);
}
#[test]
fn c18_guard_larger_windows() {
    files_panel_fits(360.0, 640.0);
    files_panel_fits(1000.0, 700.0);
}

// ------------------------------------------------------------------ 19: the settings in the smallest window

fn settings_fit(w: f32, hh: f32) {
    let mut h = plain(&format!("c19{w}"), w, hh);
    key(&mut h, C, Key::Comma);
    let pages = ["Appearance", "Editing", "Files", "Shortcuts"];
    let last = ["Mark other places of the selected word", "Copy and cut take the whole line when nothing is selected", "Load pictures from the web on Markdown pages without asking", "Keys for Save: "];
    let mut bad = Vec::new();
    for (p, last) in pages.into_iter().zip(last) {
        for n in pages.iter().chain(&["Settings", "Close", "Open Settings File"]) {
            let r = rect_of(&h, n);
            let mid = window(&h).center();
            if !inside(&h, r) && !scroll_until(&mut h, mid, |h| inside(h, rect_of(h, n))) {
                bad.push(format!("{p}: “{n}” is at {:.0}..{:.0}, {:.0}..{:.0}", r.left(), r.right(), r.top(), r.bottom()));
            }
        }
        // Clicked where it can be seen.
        let mid = window(&h).center();
        scroll_until(&mut h, mid, |h| inside(h, rect_of(h, p)));
        let r = rect_of(&h, p).intersect(window(&h));
        if !r.is_positive() {
            continue;
        }
        click(&mut h, r.center());
        if h.state().settings_win.is_none() {
            bad.push(format!("a click on “{p}” closed the settings"));
            key(&mut h, C, Key::Comma);
            continue;
        }
        let at = window(&h).center();
        let there = scroll_until(&mut h, at, |h| begins(h, last).is_some_and(|i| i.rect.top() > 0.0 && i.rect.bottom() < hh && !over(i.rect, rect_of(h, "Close"))));
        if !there {
            bad.push(format!("{p}: the wheel does not get to “{last}”: {:?}", begins(&h, last).map(|i| i.rect)));
        }
        // To the top again.
        (0..10).for_each(|_| wheel(&mut h, at, 200.0));
    }
    assert!(bad.is_empty(), "window of {w} x {hh}:\n{}", bad.join("\n"));
}
#[test]
fn c19_settings_at_240() {
    settings_fit(240.0, 160.0);
}
#[test]
fn c19_guard_settings_in_other_windows() {
    settings_fit(300.0, 260.0);
    settings_fit(1000.0, 700.0);
}

// ------------------------------------------------------------------ 20: a line break in a name

/// All that is painted with this in it has one row.
fn one_row(h: &H, part: &str, what: &str, bad: &mut Vec<String>) {
    let mut n = 0;
    for (s, clip) in shapes(h) {
        let egui::Shape::Text(t) = s else { continue };
        if t.galley.text().contains(part) && t.visual_bounding_rect().intersect(clip).is_positive() {
            n += 1;
            if t.galley.rows.len() > 1 {
                bad.push(format!("{what}: {:?} in {} rows, {:.0} high", t.galley.text(), t.galley.rows.len(), t.galley.size().y));
            }
        }
    }
    if n == 0 {
        bad.push(format!("{what}: {part:?} is not shown"));
    }
}
#[test]
fn c20_a_line_break_in_a_name() {
    let mut h = win(vec![file("c20", "two\nlines.txt", "x\n")], 1000.0, 700.0);
    let mut bad = Vec::new();
    one_row(&h, "lines.txt", "tab", &mut bad);
    key(&mut h, CS, Key::P);
    typ(&mut h, "lines.txt");
    h.run_steps(5);
    // Not the tab again.
    let rows: Vec<_> = shapes(&h).into_iter().filter(|(s, _)| matches!(s, egui::Shape::Text(t) if t.galley.text().contains("lines.txt") && t.pos.y > 105.0 && t.galley.rows.len() > 1)).collect();
    if !rows.is_empty() {
        bad.push("commands: its row has several lines".into());
    }
    assert!(bad.is_empty(), "{}", bad.join("; "));
}
/// The folder in the row of a tab, and the notes beside equal names.
#[test]
fn c20_related_a_line_break_in_a_folder() {
    let mut h = win(vec![file("c20f/od\nd", "same.txt", "x\n"), file("c20f/plain", "same.txt", "x\n")], 1000.0, 700.0);
    let mut bad = Vec::new();
    for (s, _) in shapes(&h) {
        if let egui::Shape::Text(t) = s
            && t.pos.y < 105.0
            && t.galley.rows.len() > 1
        {
            bad.push(format!("beside the tab: {:?}", t.galley.text()));
        }
    }
    key(&mut h, CS, Key::P);
    typ(&mut h, "same");
    h.run_steps(5);
    for (s, _) in shapes(&h) {
        if let egui::Shape::Text(t) = s
            && t.pos.y > 105.0
            && t.pos.y < 500.0
            && t.galley.rows.len() > 1
            && t.galley.text().contains("c20f")
        {
            bad.push(format!("commands: {:?}", t.galley.text().rsplit('/').next()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("; "));
}
#[test]
fn c20_guard_the_name_itself() {
    let f = file("c20g", "two\nlines.txt", "x\n");
    let mut h = win(vec![f.clone(), file("c20g", "ordinary name.txt", "y\n")], 1000.0, 700.0);
    assert!(sees(&h, "ordinary name.txt"));
    // Saved under its own name, not under the one that is shown.
    h.state_mut().active = 0;
    h.run_steps(3);
    typ(&mut h, "z");
    key(&mut h, C, Key::S);
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "zx\n");
    assert_eq!(std::fs::read_dir(f.parent().unwrap()).unwrap().count(), 2);
}

// ------------------------------------------------------------------ 21: a menu opened with the mouse

fn state_of(h: &H) -> (String, usize, usize) {
    let d = h.state().doc();
    (d.rope.to_string(), d.anchor, d.cursor)
}
/// Opens it, presses these keys, and nothing may happen to the text.
fn keys_stay_out(what: &str, open_it: impl Fn(&mut H), bad: &mut Vec<String>) {
    for k in [Key::ArrowDown, Key::ArrowRight, Key::Home, Key::Delete, Key::Backspace, Key::Enter] {
        let mut h = plain(&format!("c21{}{k:?}", what.len()), 1000.0, 700.0);
        let p = h.state().doc().line_start(1) + 1;
        h.state_mut().doc_mut().set_cursor(p, false);
        h.run_steps(3);
        open_it(&mut h);
        assert!(menu_open(&h), "test setup: {what} does not open");
        let before = state_of(&h);
        // Enter alone may close the menu or do nothing.
        key(&mut h, N, k);
        if state_of(&h) != before {
            bad.push(format!("{what}, {k:?}: {:?} -> {:?}", before, state_of(&h)));
        }
    }
}
#[test]
fn c21_keys_do_not_go_behind_the_menu() {
    let mut bad = Vec::new();
    keys_stay_out("the menu File", |h| click_on(h, "File"), &mut bad);
    keys_stay_out(
        "the menu of the text",
        |h| {
            let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
            click_with(h, r.min + vec2(75.0, 60.0), egui::PointerButton::Secondary);
        },
        &mut bad,
    );
    keys_stay_out("the menu of the line endings", |h| click_on(h, "LF"), &mut bad);
    assert!(bad.is_empty(), "keys pressed with a menu open changed the text or moved its cursor:\n{}", bad.join("\n"));
}
#[test]
fn c21_the_keys_choose_in_the_menu() {
    let mut h = plain("c21b", 1000.0, 700.0);
    click_on(&mut h, "File");
    key(&mut h, N, Key::ArrowDown);
    let f = focused(&h);
    assert!(f.name.starts_with("New"), "Down in the menu File goes to {:?}", (f.role, f.name));
    key(&mut h, N, Key::Enter);
    assert_eq!(h.state().docs.len(), 2, "Enter on “New” makes no tab");
}
/// When it is closed, the keyboard is in the text as before.
#[test]
fn c21_guard_after_the_menu() {
    let mut h = plain("c21c", 1000.0, 700.0);
    let p = h.state().doc().line_start(1);
    h.state_mut().doc_mut().set_cursor(p, false);
    h.run_steps(3);
    click_on(&mut h, "Edit");
    key(&mut h, N, Key::Escape);
    assert!(!menu_open(&h) && wait(&mut h, in_text), "after Escape the keyboard is not in the text");
    typ(&mut h, "x");
    // By a click into the text, and by choosing with the mouse.
    click_on(&mut h, "Edit");
    let q = in_menu(&h, "Select All").unwrap().rect.center();
    click(&mut h, q);
    assert!(!menu_open(&h) && wait(&mut h, in_text), "after a choice the keyboard is not in the text");
    assert_eq!(h.state().doc().selected_text(), "one\nxtwo\nthree\n");
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    click_on(&mut h, "Edit");
    click(&mut h, r.center());
    assert!(!menu_open(&h) && wait(&mut h, in_text), "after a click into the text the keyboard is not there");
}
