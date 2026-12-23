//! Proofs for round 11, letter c, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; cx are found while proving.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, file, open, run, settle};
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

// ------------------------------------------------------------------ 2: a long list from the first line on

const LONGER: &str = "a longer row with many words in it, so that it is wrapped to several lines on the page and takes more room than the short ones do. ";
fn rows(kind: &str, n: usize, body: impl Fn(usize) -> String) -> (String, usize, usize) {
    let head = if kind == "table" { "| what |\n|---|\n" } else { "" };
    let t: String = (0..n)
        .map(|i| match kind {
            "table" => format!("| row{i} {} |\n", body(i)),
            "quote" => format!("> row{i} {}\n>\n", body(i)),
            "list" => format!("- row{i} {}\n", body(i)),
            _ => format!("row{i} {}\n\n", body(i)),
        })
        .collect();
    (format!("{head}{t}"), head.lines().count(), if matches!(kind, "table" | "list") { 1 } else { 2 })
}
fn from_first_line(kind: &str) {
    let (t, before, each) = rows(kind, 200, |i| if i < 100 { "short".into() } else { LONGER.repeat(3) });
    let mut bad = Vec::new();
    for row in [40, 90, 130] {
        let mut h = win(vec![file(&format!("c2{kind}{row}"), "a.md", &t)], 1000.0, 700.0);
        scroll_text_to(&mut h, before + row * each);
        key(&mut h, C, Key::E);
        at_rest(&mut h);
        let seen = rows_seen(&h);
        if !seen.first().is_some_and(|f| f.abs_diff(row) <= 2) {
            bad.push(format!("the text began with row{row}, the page shows {:?} to {:?}", seen.first(), seen.last()));
        }
    }
    assert!(bad.is_empty(), "{kind} from the first line on: {}", bad.join("\n"));
}
#[test]
fn c2_list_in_the_first_line() {
    from_first_line("list");
}
#[test]
fn c2_table_in_the_first_line() {
    from_first_line("table");
}
#[test]
fn c2_quote_in_the_first_line() {
    from_first_line("quote");
}
#[test]
fn c2_guard_paragraphs_from_the_first_line() {
    from_first_line("paragraphs");
}
#[test]
fn c2_writing_beside_the_page() {
    let mut bad = Vec::new();
    for kind in ["list", "table", "quote"] {
        let (t, before, each) = rows(kind, 200, |i| if i < 100 { "short".into() } else { LONGER.repeat(3) });
        let mut h = win(vec![file(&format!("c2w{kind}"), "a.md", &t)], 1100.0, 700.0);
        key(&mut h, CS, Key::E);
        at_rest(&mut h);
        let line = before + 40 * each;
        let d = h.state_mut().doc_mut();
        let p = d.line_start(line) + d.rope.line(line).to_string().find("row40").unwrap() + 5;
        d.set_cursor(p, false);
        d.scroll_to_cursor = false;
        scroll_text_to(&mut h, line - 4);
        at_rest(&mut h);
        typ(&mut h, " WRITTEN");
        at_rest(&mut h);
        let seen = rows_seen(&h);
        if !seen.contains(&40) {
            bad.push(format!("{kind}: written in row40, the page beside it shows {:?} to {:?}", seen.first(), seen.last()));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// The first line is the top of the page, with the space above it.
#[test]
fn c2_guard_the_top_stays_the_top() {
    for kind in ["list", "table", "quote", "paragraphs"] {
        let (t, ..) = rows(kind, 200, |_| LONGER.into());
        let mut h = win(vec![file(&format!("c2t{kind}"), "a.md", &t)], 1100.0, 700.0);
        key(&mut h, C, Key::E);
        at_rest(&mut h);
        assert_eq!(h.state().md_preview.offset(), 0.0, "{kind}: text at its top, the page is not");
        key(&mut h, C, Key::E);
        key(&mut h, CS, Key::E);
        at_rest(&mut h);
        assert_eq!(h.state().md_preview.offset(), 0.0, "{kind}, side by side: text at its top, the page is not");
        key(&mut h, N, Key::End);
        typ(&mut h, "x");
        at_rest(&mut h);
        assert_eq!(h.state().md_preview.offset(), 0.0, "{kind}, side by side: written in the first line, the page moved");
    }
}
/// Files of one line or none.
#[test]
fn c2_guard_tiny_files() {
    for (i, t) in ["", "x", "- x", "> x\n", "| a |\n|---|"].into_iter().enumerate() {
        let mut h = win(vec![file(&format!("c2y{i}"), "a.md", t)], 1100.0, 700.0);
        key(&mut h, CS, Key::E);
        typ(&mut h, "y");
        at_rest(&mut h);
        key(&mut h, C, Key::E);
        at_rest(&mut h);
        assert_eq!(h.state().md_preview.offset(), 0.0, "{t:?}");
    }
}

// ------------------------------------------------------------------ 3: ticking a box beside the text

fn tasks(folder: &str) -> H {
    let t: String = (0..40).map(|i| format!("- [ ] row{i} {}\n", LONGER.repeat(2))).collect();
    let mut h = win(vec![file(folder, "a.md", format!("# Tasks\n\n{t}"))], 1100.0, 700.0);
    key(&mut h, CS, Key::E);
    at_rest(&mut h);
    for _ in 0..2 {
        wheel(&mut h, pos2(900.0, 400.0), -100.0);
    }
    at_rest(&mut h);
    assert!(h.state().md_preview.offset() > 150.0 && h.state().doc().cursor == 0, "test setup");
    h
}
fn last_box(h: &H) -> Item {
    items(h).into_iter().filter(|i| i.role == Role::CheckBox && i.name.starts_with("Task") && i.rect.top() > 120.0 && i.rect.bottom() < 640.0).last().expect("test setup: no box")
}
fn box_stays(h: &mut H, b: &Item) {
    at_rest(h);
    assert!(text(h).contains("- [x]"), "test setup: nothing was ticked");
    let now = items(h).into_iter().find(|i| i.name == b.name && i.role == Role::CheckBox).map(|i| i.rect.top());
    assert!(now.is_some_and(|y| (y - b.rect.top()).abs() < 3.0), "{}, ticked on the page, was at {} and is now at {now:?}", b.name, b.rect.top());
}
#[test]
fn c3_ticking_a_box_does_not_move_the_page() {
    let mut h = tasks("c3a");
    let b = last_box(&h);
    click(&mut h, b.rect.center());
    box_stays(&mut h, &b);
}
/// Two in a row, and off again.
#[test]
fn c3_ticking_several_boxes() {
    let mut h = tasks("c3b");
    let b = last_box(&h);
    for _ in 0..3 {
        click(&mut h, b.rect.center());
        at_rest(&mut h);
    }
    box_stays(&mut h, &b);
}
/// Not written here either: the file was changed by another program.
#[test]
fn c3_related_a_change_from_outside() {
    let mut h = tasks("c3c");
    let before = h.state().md_preview.offset();
    let p = h.state().doc().path.clone().unwrap();
    std::fs::write(&p, format!("{}\nlast words\n", text(&h))).unwrap();
    assert!(wait(&mut h, |h| text(h).contains("last words")), "test setup: the change is not noticed");
    at_rest(&mut h);
    let now = h.state().md_preview.offset();
    assert!((now - before).abs() < 3.0, "another program added a line at the end, and the page went from {before} to {now}");
}
/// What is written in the text is still followed, also after a box was ticked.
#[test]
fn c3_guard_writing_after_ticking() {
    let mut h = tasks("c3d");
    let b = last_box(&h);
    click(&mut h, b.rect.center());
    at_rest(&mut h);
    for _ in 0..3 {
        wheel(&mut h, pos2(900.0, 400.0), -100.0);
    }
    at_rest(&mut h);
    h.state().editor.focus(&h.ctx);
    h.run_steps(3);
    key(&mut h, C, Key::Home);
    key(&mut h, N, Key::End);
    typ(&mut h, "WRITTEN");
    at_rest(&mut h);
    let r = items(&h).into_iter().find(|i| i.role == Role::Label && i.name.starts_with("TasksWRITTEN")).map(|i| i.rect);
    assert!(r.is_some_and(|r| r.top() > 100.0), "written in the first line, but the page does not show it: {r:?}, {:?}", text(&h).lines().next());
}

/// The text moves neither when the cursor is far from what is shown.
#[test]
fn c3_related_far_from_the_cursor() {
    let t: String = (0..200).map(|i| format!("- [ ] row{i} {}\n", LONGER.repeat(2))).collect();
    let mut h = win(vec![file("c3f", "a.md", format!("# Tasks\n\n{t}"))], 1100.0, 700.0);
    key(&mut h, CS, Key::E);
    at_rest(&mut h);
    for _ in 0..60 {
        wheel(&mut h, pos2(900.0, 400.0), -100.0);
    }
    at_rest(&mut h);
    let b = last_box(&h);
    let line = h.state().doc().scroll_line;
    assert!(line > 20, "test setup: the text is at line {line}");
    click(&mut h, b.rect.center());
    box_stays(&mut h, &b);
    assert_eq!(h.state().doc().scroll_line, line, "a box was ticked on the page, and the text beside it went elsewhere");
}
/// Taken back with Ctrl+Z, one sees where.
#[test]
fn c3_guard_undo_shows_where() {
    let mut h = tasks("c3g");
    h.state().editor.focus(&h.ctx);
    h.run_steps(3);
    key(&mut h, C, Key::Home);
    typ(&mut h, "x");
    at_rest(&mut h);
    for _ in 0..3 {
        wheel(&mut h, pos2(900.0, 400.0), -100.0);
    }
    at_rest(&mut h);
    key(&mut h, C, Key::Z);
    at_rest(&mut h);
    let r = items(&h).into_iter().find(|i| i.role == Role::Label && i.name == "Tasks").map(|i| i.rect);
    assert!(r.is_some_and(|r| r.top() > 100.0), "taken back in the first line, but the page does not show it: {r:?}");
}

// ------------------------------------------------------------------ 4: pictures that come later

fn with_pictures(kind: &str) -> H {
    let folder = format!("c4{kind}");
    for i in 0..7 {
        file(&folder, &format!("p{i}.svg"), format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"200\" height=\"{}\"><rect width=\"200\" height=\"100\" fill=\"red\"/></svg>", 150 + i * 40));
    }
    let (t, ..) = rows(kind, 90, |i| if i % 3 == 0 { format!("![](p{}.svg)", i % 7) } else { "short".into() });
    let t = if kind == "open" { format!("<details open>\n<summary>All</summary>\n\n{t}</details>\n") } else { t };
    let mut h = reading(&folder, &format!("start\n\n{t}\nend\n"));
    // "…" stands for a picture that is not there yet.
    let there = wait(&mut h, |h| !sees(h, "…") && rows_seen(h).contains(&1));
    assert!(there, "test setup: the pictures do not come");
    settle(&mut h, 500);
    at_rest(&mut h);
    h
}
fn rows_at(h: &H) -> Vec<(String, f32)> {
    items(h).into_iter().filter(|i| i.role == Role::Label && i.name.starts_with("row") && i.rect.bottom() > 110.0 && i.rect.top() < 670.0).map(|i| (i.name.split(' ').next().unwrap().to_string(), i.rect.top())).collect()
}
/// Up from the end: each turn of the wheel moves the page by as much.
fn even_steps(kind: &str) {
    let mut h = with_pictures(kind);
    key(&mut h, N, Key::End);
    at_rest(&mut h);
    let mut bad = Vec::new();
    for _ in 0..25 {
        let before = rows_at(&h);
        wheel(&mut h, pos2(450.0, 400.0), 100.0);
        h.run_steps(40);
        let after = rows_at(&h);
        let by = before.iter().find_map(|b| after.iter().find(|a| a.0 == b.0).map(|a| a.1 - b.1));
        if by.is_none_or(|by| (by - 100.0).abs() > 5.0) {
            bad.push(by.map_or("out of sight".to_string(), |b| format!("{b:.0}")));
        }
    }
    assert!(bad.is_empty(), "{kind}: the wheel was turned by 100 for 25 times, and {} times the page moved by something else: {}", bad.len(), bad.join(", "));
}
#[test]
fn c4_list() {
    even_steps("list");
}
#[test]
fn c4_table() {
    even_steps("table");
}
#[test]
fn c4_quote() {
    even_steps("quote");
}
#[test]
fn c4_open_part() {
    even_steps("open");
}
#[test]
fn c4_guard_paragraphs() {
    even_steps("paragraphs");
}

// ------------------------------------------------------------------ 5: [[wiki links]] in tables

fn vault(folder: &str, t: &str) -> H {
    file(folder, "b.md", "# The other note\n");
    file(folder, "p.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"200\" height=\"100\"><rect width=\"200\" height=\"100\" fill=\"red\"/></svg>");
    reading(folder, t)
}
fn opens_b(mut h: H, label: &str) {
    click_on(&mut h, label);
    let there = wait(&mut h, |h| h.state().doc().title() == "b.md");
    assert!(there, "a click on “{label}” does not open b.md but says {:?}", h.state().toast.as_ref().map(|t| &t.0));
}
#[test]
fn c5_a_link_with_its_own_text() {
    opens_b(vault("c5a", "| one | two |\n|---|---|\n| [[b\\|the note]] | x |\n"), "the note");
}
#[test]
fn c5_guard_a_link_to_a_heading() {
    opens_b(vault("c5b", "| one | two |\n|---|---|\n| [[b#The other note\\|the note]] | x |\n"), "the note");
}
#[test]
fn c5_a_picture_with_its_size() {
    let mut h = vault("c5c", "| one | two |\n|---|---|\n| x | ![[p.svg\\|50]] |\n");
    wait(&mut h, |h| !sees(h, "p.svg"));
    assert!(!sees(&h, "not found") && !sees(&h, "p.svg"), "the picture is not shown: {:?}", painted(&h).into_iter().map(|p| p.0).filter(|t| t.contains("p.svg")).collect::<Vec<_>>());
}
#[test]
fn c5_guard_other_links() {
    opens_b(vault("c5d", "[[b|the note]]\n"), "the note");
    opens_b(vault("c5e", "| one | two |\n|---|---|\n| [[b]] | x |\n"), "b");
    opens_b(vault("c5f", "| one | two |\n|---|---|\n| [the note](b.md) | x |\n"), "the note");
}

// ------------------------------------------------------------------ 6: Ctrl+C in a field, with words marked on the page

fn marked_then_field(folder: &str) -> H {
    let mut h = beside(folder);
    key(&mut h, C, Key::E);
    at_rest(&mut h);
    assert!(h.state().reading() && !h.state().find_open, "test setup");
    mark_on_page(&mut h);
    h
}
#[test]
fn c6_cut_in_the_find_bar() {
    let mut h = marked_then_field("c6a");
    key(&mut h, C, Key::F);
    key(&mut h, C, Key::A);
    typ(&mut h, "abc");
    key(&mut h, C, Key::A);
    let c = clipboard(&mut h, egui::Event::Cut);
    assert_eq!(h.state().search.query.text, "", "test setup: nothing was cut");
    assert_eq!(c.as_deref(), Some("abc"), "“abc” was cut from the find bar, the clipboard holds something else");
}
#[test]
fn c6_copy_in_the_find_bar() {
    let mut h = marked_then_field("c6b");
    key(&mut h, C, Key::F);
    key(&mut h, C, Key::A);
    typ(&mut h, "abc");
    key(&mut h, C, Key::A);
    let c = clipboard(&mut h, egui::Event::Copy);
    assert_eq!(c.as_deref(), Some("abc"), "“abc” is selected in the find bar and was used last");
}
/// The same in every field: here the list of commands.
#[test]
fn c6_related_the_command_list() {
    let mut h = marked_then_field("c6c");
    key(&mut h, CS, Key::P);
    typ(&mut h, "abc");
    key(&mut h, C, Key::A);
    let c = clipboard(&mut h, egui::Event::Cut);
    assert_eq!(c.as_deref(), Some("abc"), "“abc” was cut from the field of the command list, the clipboard holds something else");
}
/// Marked while the find bar is open: the page was used last.
#[test]
fn c6_guard_the_page_after_the_find_bar() {
    let mut h = marked_then_field("c6d");
    key(&mut h, C, Key::F);
    key(&mut h, C, Key::A);
    typ(&mut h, "abc");
    key(&mut h, C, Key::A);
    mark_on_page(&mut h);
    let c = clipboard(&mut h, egui::Event::Copy).unwrap_or_default();
    assert!(c.len() > 3 && WORDS.contains(&c), "words were marked on the page last, copied: {c:?}");
}

// ------------------------------------------------------------------ 7: opening a part inside another

fn nested(folder: &str) -> H {
    let a: String = (0..60).map(|i| format!("- rowa{i} needle\n")).collect();
    let b: String = (0..60).map(|i| format!("1. rowb{i} {}\n", LONGER.repeat(3))).collect();
    reading(folder, &format!("<details open>\n<summary>All</summary>\n\n<details>\n<summary>Inner</summary>\n\n```\ncode\n```\n\n</details>\n\n{a}\nbetween\n\n{b}\n</details>\n\nend\n"))
}
#[test]
fn c7_matches_after_opening_an_inner_part() {
    let mut h = nested("c7a");
    assert_eq!(needles(&mut h, "needle"), 60, "test setup");
    fold(&mut h, "Inner");
    assert!(sees(&h, "code"), "test setup: not opened");
    assert_eq!(h.state().md_preview.matches().1, 60, "a part without a match was opened, and the number of matches changed");
}
/// The end of the page, by the scroll bar: the same before and after it was looked at.
#[test]
fn c7_height_after_opening_an_inner_part() {
    let mut h = nested("c7b");
    fold(&mut h, "Inner");
    key(&mut h, N, Key::End);
    at_rest(&mut h);
    let first = h.state().md_preview.offset();
    for _ in 0..30 {
        key(&mut h, N, Key::PageUp);
        h.run_steps(20);
    }
    assert_eq!(h.state().md_preview.offset(), 0.0, "test setup");
    key(&mut h, N, Key::End);
    at_rest(&mut h);
    let then = h.state().md_preview.offset();
    assert!((first - then).abs() < 5.0, "the end of the page was at {first}, and after all of it was seen it is at {then}");
}
#[test]
fn c7_matches_after_closing_it_again() {
    let mut h = nested("c7c");
    assert_eq!(needles(&mut h, "needle"), 60, "test setup");
    fold(&mut h, "Inner");
    fold(&mut h, "Inner");
    assert_eq!(h.state().md_preview.matches().1, 60, "opened and closed again, all is as before but the number of matches");
}
#[test]
fn c7_guard_closing_all_of_it() {
    let mut h = nested("c7d");
    assert_eq!(needles(&mut h, "needle"), 60, "test setup");
    fold(&mut h, "All");
    assert_eq!(h.state().md_preview.matches().1, 60, "all of it closed: the matches count for its title");
}

// ------------------------------------------------------------------ 8, 9: matches in closed parts

fn closed_and_open(folder: &str, t: &str, word: &str, title: &str) -> (usize, usize) {
    let mut h = reading(folder, t);
    let a = needles(&mut h, word);
    fold(&mut h, title);
    (a, h.state().md_preview.matches().1)
}
#[test]
fn c8_a_match_in_the_title_of_a_closed_part() {
    let mut h = reading("c8a", "needle one\n\n<details>\n<summary>needle here</summary>\n\ntext\n\n</details>\n\nneedle three\n");
    assert_eq!(needles(&mut h, "needle"), 3, "the word is on the page three times");
    for _ in 0..3 {
        key(&mut h, N, Key::Enter);
        at_rest(&mut h);
        assert!(current_match(&h).is_some(), "at match {:?}, and none is marked as the current one", h.state().md_preview.matches().0);
    }
}
#[test]
fn c8_guard_title_and_contents() {
    let mut h = reading("c8b", "> [!note]- needle\n> body needle\n\nend\n");
    assert_eq!(needles(&mut h, "needle"), 2, "a closed box with the word in its title and in its text");
    drop(h);
    assert_eq!(closed_and_open("c8c", "<details>\n<summary>Shut</summary>\n\nneedle needle\n\n</details>\n", "needle", "Shut"), (2, 2));
}
#[test]
fn c9_words_on_two_lines_of_a_closed_part() {
    assert_eq!(closed_and_open("c9a", "<details>\n<summary>Shut</summary>\n\nmany words are\nhere\n\n</details>\n", "are here", "Shut"), (1, 1), "matches with the part closed, and open");
}
#[test]
fn c9_guard_a_line_break_tag() {
    assert_eq!(closed_and_open("c9b", "<details>\n<summary>Shut</summary>\n\none<br>two\n\n</details>\n", "onetwo", "Shut"), (0, 0), "matches with the part closed, and open");
}
/// Two paragraphs are not one line, open or closed; spaces count in code.
#[test]
fn c9_guard_what_does_not_belong_together() {
    assert_eq!(closed_and_open("c9c", "<details>\n<summary>Shut</summary>\n\none\n\ntwo\n\n- three\n- four\n\n</details>\n", "one two", "Shut"), (0, 0));
    assert_eq!(closed_and_open("c9d", "<details>\n<summary>Shut</summary>\n\n- three\n- four\n\n</details>\n", "three four", "Shut"), (0, 0));
    assert_eq!(closed_and_open("c9e", "<details>\n<summary>Shut</summary>\n\n```\na    b\n```\n\n</details>\n", "a    b", "Shut"), (1, 1));
}

// ------------------------------------------------------------------ 10: Tab at the button of a code block

#[test]
fn c10_one_sees_that_the_keyboard_is_at_copy() {
    let mut h = reading("c10a", "[one](b.md)\n\n```\ncode\n```\n\n[two](b.md)\n");
    if !tab_to(&mut h, Role::Button, "Copy code") {
        // Passing it by is as good.
        assert!(tab_to(&mut h, Role::Link, "two"));
        return;
    }
    h.run_steps(40);
    let r = focused(&h).rect;
    let with = drawn_at(&h, r);
    h.ctx.memory_mut(|m| m.focused().into_iter().collect::<Vec<_>>().into_iter().for_each(|f| m.surrender_focus(f)));
    h.run_steps(40);
    assert!(drawn_at(&h, r) != with, "the keyboard is at “Copy code”, and it looks the same as without");
}
#[test]
fn c10_guard_copying_by_keyboard_and_mouse() {
    let mut h = reading("c10b", "[one](b.md)\n\n```\ncode\n```\n\n[two](b.md)\n");
    let copied = |h: &mut H, how: &dyn Fn(&mut H)| {
        how(h);
        (0..6).find_map(|_| {
            h.run_steps(1);
            h.output().platform_output.commands.iter().find_map(|c| if let egui::OutputCommand::CopyText(t) = c { Some(t.clone()) } else { None })
        })
    };
    if tab_to(&mut h, Role::Button, "Copy code") {
        assert_eq!(copied(&mut h, &|h| h.event(egui::Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: N })).as_deref(), Some("code"));
    }
    let p = rect_of(&h, "Copy code").center();
    h.run_steps(60);
    mouse(&mut h, p, None);
    mouse(&mut h, p, Some((egui::PointerButton::Primary, true)));
    assert_eq!(copied(&mut h, &|h| h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed: false, modifiers: N })).as_deref(), Some("code"));
}

// ------------------------------------------------------------------ 11: ^ and ~ in plain text

/// All text of the page in one, without what is drawn small.
fn plain_text(t: &str) -> String {
    crate::mddom::text_of(&crate::mddom::parse(t)).trim().to_string()
}
fn raised(t: &str, tag: &str) -> Vec<String> {
    fn walk(nodes: &[crate::mddom::Node], tag: &str, out: &mut Vec<String>) {
        for e in nodes.iter().filter_map(|n| n.el()) {
            if e.tag == tag {
                out.push(crate::mddom::text_of(&e.kids));
            }
            walk(&e.kids, tag, out);
        }
    }
    let mut out = Vec::new();
    walk(&crate::mddom::parse(t), tag, &mut out);
    out
}
#[test]
fn c11_a_sum_of_powers() {
    for t in ["x^2+y^2=z^2", "a^2-b^2", "2^3*2^4"] {
        assert_eq!(plain_text(t), t, "signs that were written are not on the page");
    }
}
#[test]
fn c11_short_names_of_dos() {
    assert_eq!(plain_text("C:\\PROGRA~1\\MICROS~1"), "C:\\PROGRA~1\\MICROS~1", "signs that were written are not on the page");
}
#[test]
fn c11_guard_real_ones() {
    for (t, tag, what) in [
        ("H~2~O", "sub", "2"),
        ("C~6~H~12~O~6~", "sub", "6"),
        ("log~10~ x", "sub", "10"),
        ("x^2^", "sup", "2"),
        ("(a+b)^2^ = c", "sup", "2"),
        ("10^-3^ m", "sup", "-3"),
        ("Ca^2+^ and", "sup", "2+"),
        ("the 4^th^ of", "sup", "th"),
        ("a^n+1^ b", "sup", "n+1"),
    ] {
        assert_eq!(raised(t, tag).first().map(String::as_str), Some(what), "{t:?}");
    }
    for t in ["2^10 and 2^5", "a ~ b ~ c", "~/x and ~/y"] {
        assert_eq!(plain_text(t), t);
    }
}

// ------------------------------------------------------------------ 12: rows put in above by another program

fn rows_from_outside(kind: &str) {
    let (t, before, each) = rows(kind, 90, |i| if i % 5 == 0 { LONGER.repeat(3) } else { "short".into() });
    let mut h = reading(&format!("c12{kind}"), &t);
    for _ in 0..13 {
        wheel(&mut h, pos2(450.0, 400.0), -100.0);
        h.run_steps(20);
    }
    at_rest(&mut h);
    let was = rows_seen(&h)[0];
    assert!(was > 10, "test setup: at {was}");
    let (more, ..) = rows(kind, 6, |_| "NEW".into());
    let more: String = more.lines().skip(before).map(|l| format!("{l}\n")).collect::<String>().replace("row", "extra");
    let lines: Vec<&str> = t.lines().collect();
    let _ = each;
    let p = h.state().doc().path.clone().unwrap();
    std::fs::write(&p, format!("{}{}{more}{}\n", lines[..before].join("\n"), if before > 0 { "\n" } else { "" }, lines[before..].join("\n"))).unwrap();
    assert!(wait(&mut h, |h| text(h).contains("NEW")), "test setup: the change is not noticed");
    at_rest(&mut h);
    let now = rows_seen(&h)[0];
    assert!(now.abs_diff(was) <= 1, "{kind}: the page began with row{was}; six rows were put in at the top, and it begins with row{now}");
}
#[test]
fn c12_list() {
    rows_from_outside("list");
}
#[test]
fn c12_table() {
    rows_from_outside("table");
}
#[test]
fn c12_quote() {
    rows_from_outside("quote");
}
#[test]
fn c12_guard_paragraphs() {
    rows_from_outside("paragraphs");
}
/// At the very top one sees what is new there.
#[test]
fn c12_guard_at_the_top() {
    let (t, ..) = rows("list", 90, |_| "short".into());
    let mut h = reading("c12top", &t);
    let p = h.state().doc().path.clone().unwrap();
    std::fs::write(&p, format!("- extra NEW\n{t}")).unwrap();
    assert!(wait(&mut h, |h| text(h).contains("NEW")), "test setup");
    at_rest(&mut h);
    assert_eq!(h.state().md_preview.offset(), 0.0);
}

// ------------------------------------------------------------------ cx: found while proving

fn with_folder(folder: &str) -> H {
    let a = file(folder, "a.md", "# One\n");
    let d = a.parent().unwrap().to_path_buf();
    std::fs::create_dir_all(d.join("deep")).unwrap();
    std::fs::write(d.join("deep/inner.txt"), "x\n").unwrap();
    let mut h = win(vec![a, d], 1000.0, 700.0);
    assert!(wait(&mut h, |h| sees(h, "deep") && h.state().tree.is_some()), "test setup");
    key(&mut h, CS, Key::B);
    assert!(h.ctx.memory(|m| m.focused()) == Some(tree::focus_id()), "test setup: the panel has not the keyboard");
    key(&mut h, N, Key::Home);
    h
}
/// A quick hand: Right and at once Left.
#[test]
fn cx1_right_and_left_in_the_folder_panel() {
    let mut h = with_folder("cx1a");
    press(&mut h, N, Key::ArrowRight);
    h.run_steps(1);
    press(&mut h, N, Key::ArrowLeft);
    h.run_steps(1);
    settle(&mut h, 500);
    assert!(!sees(&h, "inner.txt"), "Right and then Left on a folder, quickly: Left did nothing, the folder is still open");
}
#[test]
fn cx1_guard_slowly_and_by_double_click() {
    let mut h = with_folder("cx1b");
    key(&mut h, N, Key::ArrowRight);
    settle(&mut h, 500);
    assert!(sees(&h, "inner.txt"));
    key(&mut h, N, Key::ArrowLeft);
    settle(&mut h, 500);
    assert!(!sees(&h, "inner.txt"));
    // A double-click opens it and does not close it again.
    let p = rect_of(&h, "deep").center();
    mouse(&mut h, p, None);
    for _ in 0..2 {
        mouse(&mut h, p, Some((egui::PointerButton::Primary, true)));
        mouse(&mut h, p, Some((egui::PointerButton::Primary, false)));
    }
    settle(&mut h, 500);
    assert!(sees(&h, "inner.txt"), "a double-click on a folder leaves it closed");
}

#[test]
fn cx2_one_line_is_not_lines() {
    let h = win(vec![file("cx2", "a.txt", "one")], 1100.0, 700.0);
    let all: Vec<String> = painted(&h).into_iter().map(|p| p.0.trim().to_string()).filter(|t| t.contains("line")).collect();
    assert!(!all.iter().any(|t| t == "1 lines"), "the status bar says {all:?}");
}

/// What is asked must show the real name, as tabs and the folder panel do.
#[test]
fn cx3_a_name_that_runs_backwards_in_the_question() {
    let mut h = reading("cx3", "[the bill](bill%E2%80%AEfdp.zip)\n");
    file("cx3", "bill\u{202e}fdp.zip", "x");
    click_on(&mut h, "the bill");
    assert!(wait(&mut h, |h| !h.state().asks.is_empty()), "test setup: nothing is asked, {:?}", h.state().toast.as_ref().map(|t| &t.0));
    h.run_steps(20);
    let shown: Vec<String> = painted(&h).into_iter().map(|p| p.0).filter(|t| t.contains("bill") && t.contains("fdp")).collect();
    assert!(!shown.is_empty(), "test setup");
    assert!(!shown.iter().any(|t| t.contains('\u{202e}')), "the question shows the name with a sign that turns it around: {shown:?}");
}

#[test]
fn cx4_a_very_long_message() {
    let mut h = reading("cx4", &format!("[gone]({}.md)\n", "long-name-".repeat(300)));
    click_on(&mut h, "gone");
    assert!(wait(&mut h, |h| h.state().toast.is_some()), "test setup: nothing is said");
    h.run_steps(20);
    let r = painted(&h).into_iter().find(|p| p.0.contains("was not found") || p.0.contains("long-name-long")).expect("test setup").1;
    assert!(r.height() < 350.0 && inside(&h, r), "the message about one link covers {:?} of a window of 700", r.y_range());
}

/// Keys that are asked about.
#[test]
fn cx5_guard_keys_of_another_command() {
    let mut h = win(vec![file("cx5g", "a.txt", "one\n")], 1000.0, 700.0);
    key(&mut h, C, Key::Comma);
    click_on(&mut h, "Shortcuts");
    let f = h.ctx.read_response(egui::Id::unique("shortcut-filter")).expect("test setup").rect.center();
    click(&mut h, f);
    typ(&mut h, "Sort Lines");
    let b = begins(&h, "Keys for Sort Lines").expect("test setup").rect.center();
    click(&mut h, b);
    key(&mut h, C, Key::Plus);
    assert!(items(&h).iter().any(|i| i.name.contains("belongs to")));
}

/// Keys of a sign may come with Shift: they work so, and belong to a command so.
#[test]
fn cx5_keys_that_belong_to_zoom_in() {
    let mut h = win(vec![file("cx5", "a.txt", "one\n")], 1000.0, 700.0);
    let size = h.state().settings.editor.font_size;
    key(&mut h, CS, Key::Plus);
    assert!(h.state().settings.editor.font_size > size, "test setup: Ctrl and + with Shift does not zoom");
    key(&mut h, C, Key::Comma);
    click_on(&mut h, "Shortcuts");
    let f = h.ctx.read_response(egui::Id::unique("shortcut-filter")).expect("test setup").rect.center();
    click(&mut h, f);
    typ(&mut h, "Sort Lines");
    h.run_steps(5);
    let b = begins(&h, "Keys for Sort Lines").unwrap_or_else(|| panic!("test setup: {:?}", items(&h).iter().map(|i| i.name.clone()).filter(|n| n.starts_with("Keys")).collect::<Vec<_>>())).rect.center();
    click(&mut h, b);
    key(&mut h, CS, Key::Plus);
    assert!(items(&h).iter().any(|i| i.name.contains("belongs to")), "Ctrl+Shift+Plus zoomed in until now; it was given to another command without a word");
}

fn unsaved(folder: &str) -> (H, PathBuf) {
    let p = file(folder, "a.txt", "one\n");
    let d = p.parent().unwrap().to_path_buf();
    let mut h = win(vec![p.clone(), d], 1000.0, 700.0);
    assert!(wait(&mut h, |h| h.state().tree.is_some() && sees(h, "a.txt")), "test setup");
    h.state().editor.focus(&h.ctx);
    h.run_steps(3);
    typ(&mut h, "NEW");
    (h, p)
}
fn enter_saves(h: &mut H, p: &std::path::Path, from: &str) {
    key(h, C, Key::W);
    h.run_steps(10);
    assert!(h.state().confirm_close.is_some(), "test setup: nothing is asked");
    key(h, N, Key::Enter);
    let done = wait(h, |h| h.state().confirm_close.is_none());
    assert!(done && std::fs::read_to_string(p).unwrap().starts_with("NEW"), "“Save changes?”, asked with the keyboard {from}: Enter does nothing, though it saves when one comes from the text");
}
#[test]
fn cx6_guard_enter_saves_from_the_find_bar() {
    let (mut h, p) = unsaved("cx6a");
    key(&mut h, C, Key::F);
    typ(&mut h, "one");
    enter_saves(&mut h, &p, "in the find bar");
}
#[test]
fn cx6_guard_enter_saves_from_the_folder_panel() {
    let (mut h, p) = unsaved("cx6b");
    key(&mut h, CS, Key::B);
    enter_saves(&mut h, &p, "in the folder panel");
}
#[test]
fn cx6_guard_enter_saves_from_the_text() {
    let (mut h, p) = unsaved("cx6c");
    enter_saves(&mut h, &p, "in the text");
}
/// What is typed while something is asked goes nowhere.
#[test]
fn cx7_guard_typing_behind_a_question() {
    let (mut h, _) = unsaved("cx7");
    key(&mut h, C, Key::F);
    key(&mut h, C, Key::A);
    typ(&mut h, "one");
    key(&mut h, C, Key::W);
    h.run_steps(10);
    assert!(h.state().confirm_close.is_some(), "test setup");
    typ(&mut h, "zz");
    assert_eq!(h.state().search.query.text, "one", "typed while “Save changes?” was on the screen, and it went into the find bar behind it");
}

/// A sum of the selection with several cursors.
#[test]
fn cx8_selected_with_several_cursors() {
    let mut h = win(vec![file("cx8", "a.txt", "word word word\n")], 1100.0, 700.0);
    for _ in 0..3 {
        run(&mut h, Cmd::AddNext);
    }
    h.run_steps(5);
    assert_eq!(h.state().doc().extra.len(), 2, "test setup");
    let all: Vec<String> = painted(&h).into_iter().map(|p| p.0).filter(|t| t.contains("selected")).collect();
    assert!(all.iter().any(|t| t.starts_with("12 selected")), "three words of four letters are selected, the status bar says {all:?}");
}

fn contrast(a: Color32, b: Color32) -> f32 {
    let l = |c: Color32| {
        let f = |v: u8| { let v = v as f32 / 255.0; if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    };
    let (x, y) = (l(a).max(l(b)), l(a).min(l(b)));
    (x + 0.05) / (y + 0.05)
}
#[test]
fn cx9_the_colours_can_be_read() {
    let mut bad = Vec::new();
    for (name, p) in [("light", crate::theme::Palette::light()), ("dark", crate::theme::Palette::default())] {
        let t = Theme::new(p);
        for (what, a, b) in [
            ("text", t.text, t.editor_bg), ("dim on the bars", t.text_dim, t.chrome), ("dim in windows", t.text_dim, t.card), ("faint on the bars", t.text_faint, t.chrome),
            ("faint in the panel", t.text_faint, t.chrome), ("errors in windows", t.error, t.card), ("main buttons", t.on_accent, t.accent), ("text on the current match", t.text, t.find_match_current),
            ("text in the selection", t.text, t.selection),
        ] {
            let c = contrast(a, b);
            println!("{name} {what} {c:.2}");
            if c < 3.0 {
                bad.push(format!("{name}, {what}: {c:.1}"));
            }
        }
        for (i, c) in t.syntax.iter().enumerate() {
            if contrast(*c, t.editor_bg) < 3.0 {
                bad.push(format!("{name}, syntax {i}: {:.1}", contrast(*c, t.editor_bg)));
            }
        }
    }
    assert!(bad.is_empty(), "less than 3 to 1: {bad:?}");
}

/// Every part of the settings by mouse, and nothing else changes.
#[test]
fn cx10_guard_each_setting_is_kept() {
    let mut h = win(vec![file("cx10", "a.txt", "one\n")], 1000.0, 700.0);
    for (page, name) in [("Appearance", "Line numbers"), ("Appearance", "Toolbar"), ("Editing", "Close brackets and quotes automatically"), ("Files", "Open the tabs of last time")] {
        key(&mut h, C, Key::Comma);
        click_on(&mut h, page);
        let p = rect_of(&h, name);
        let before = h.state().settings.to_json();
        click(&mut h, p.left_center() + vec2(10.0, 0.0));
        let after = h.state().settings.to_json();
        let changed = before.lines().zip(after.lines()).filter(|(a, b)| a != b).count();
        assert_eq!(changed, 1, "{name}");
        key(&mut h, N, Key::Escape);
        assert!(h.state().settings_win.is_none());
        assert_eq!(std::fs::read_to_string(&h.state().settings_path).unwrap(), after, "{name}: not in the file");
    }
}
/// A width of 32 from the settings file: one step smaller is 31, not 16.
#[test]
fn cx11_a_wide_indentation_one_step_smaller() {
    let mut h = win(vec![file("cx11", "a.txt", "one\n")], 1000.0, 700.0);
    h.state_mut().settings.editor.tab_width = 32;
    h.state_mut().save_settings();
    key(&mut h, C, Key::Comma);
    click_on(&mut h, "Editing");
    click_on(&mut h, "Width of the indentation: Smaller");
    assert_eq!(h.state().settings.editor.tab_width, 31, "32 comes from the settings file and is used; one step smaller");
}
