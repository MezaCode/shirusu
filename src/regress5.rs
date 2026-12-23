//! Proofs for round 5, driven through the real window (headless) where it matters.
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, S, beautify, file, open, run, settle, with_settings};
use super::ui_tests::{press, text, type_str};
use super::*;
use egui_kittest::kittest::Queryable;
use std::path::Path;
use std::time::Instant;

// ------------------------------------------------------------------ helpers

fn mouse(h: &mut H, p: egui::Pos2, down: Option<bool>, m: Modifiers) {
    h.event(egui::Event::PointerMoved(p));
    if let Some(pressed) = down {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: m });
    }
    h.run_steps(1);
}
fn click(h: &mut H, p: egui::Pos2, m: Modifiers) {
    h.event(egui::Event::ModifiersChanged(m));
    mouse(h, p, None, m);
    mouse(h, p, Some(true), m);
    // The button stays down for a moment, as it does in life.
    h.run_steps(4);
    mouse(h, p, Some(false), m);
    h.event(egui::Event::ModifiersChanged(N));
    h.run_steps(2);
}
fn wheel(h: &mut H, y: f32, m: Modifiers) {
    let delta = vec2(0.0, y);
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, phase: egui::TouchPhase::Move, modifiers: m, source: egui::MouseWheelSource::Wheel });
    h.run_steps(1);
}
/// Where the text is edited, line numbers and scrollbar included.
fn area(h: &H) -> egui::Rect {
    h.ctx.read_response(h.state().editor.id()).expect("test setup: no editor").rect
}
/// Every text on the last frame and where it is.
fn painted(h: &H) -> Vec<(String, egui::Pos2)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, egui::Pos2)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.pos)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}
/// The lines (`row_0012...`) that can be seen.
fn seen(h: &H) -> Vec<usize> {
    let a = area(h);
    let on = |p: &egui::Pos2| p.y > a.top() - 12.0 && p.y < a.bottom() - 8.0 && p.x < a.right() - 20.0;
    painted(h).iter().filter(|(_, p)| on(p)).filter_map(|(t, _)| t.strip_prefix("row_")?.get(..4)?.parse().ok()).collect()
}
fn lines(n: usize) -> String {
    (0..n).map(|i| format!("row_{i:04}\n")).collect()
}
fn cursor_line(h: &H) -> usize {
    let d = h.state().doc();
    d.line_of(d.cursor)
}
fn line_h(h: &H) -> f32 {
    let e = &h.state().settings.editor;
    (e.font_size * e.line_height).round()
}

// ------------------------------------------------------------------ 1: selecting past the edge

/// Presses at `from`, drags to `to` and holds until `done`, three seconds at most.
fn drag(h: &mut H, from: egui::Pos2, to: egui::Pos2, done: impl Fn(&H) -> bool) {
    drag_for(h, from, to, 3000, done);
}
fn drag_for(h: &mut H, from: egui::Pos2, to: egui::Pos2, ms: u128, done: impl Fn(&H) -> bool) {
    mouse(h, from, None, N);
    mouse(h, from, Some(true), N);
    mouse(h, from.lerp(to, 0.5), None, N);
    mouse(h, to, None, N);
    let t = Instant::now();
    while !done(h) && t.elapsed().as_millis() < ms {
        std::thread::sleep(Duration::from_millis(4));
        h.run_steps(1);
    }
}
/// The window is full of text, and stays as it is once the button is up.
fn full_and_quiet(h: &mut H, to: egui::Pos2) {
    mouse(h, to, Some(false), N);
    h.run_steps(3);
    let rows = (area(h).height() / line_h(h)) as usize;
    let now = seen(h);
    assert!(now.len() + 3 >= rows, "only {} of {rows} rows have text", now.len());
    h.run_steps(20);
    assert_eq!(seen(h), now, "it goes on without the button");
}

#[test]
fn v1_selecting_past_the_bottom_scrolls() {
    let mut h = open(vec![file("v1a", "a.txt", lines(500))]);
    let a = area(&h);
    let last = *seen(&h).last().unwrap();
    // Over the status bar, and the last points of the text itself.
    for y in [a.bottom() + 12.0, a.bottom() - 2.0] {
        h.state_mut().doc_mut().scroll_line = 0;
        h.run_steps(2);
        let to = pos2(a.left() + 200.0, y);
        drag(&mut h, pos2(a.left() + 200.0, a.top() + 100.0), to, |h| cursor_line(h) > last + 12);
        assert!(cursor_line(&h) > last + 12, "the selection ends at line {}", cursor_line(&h));
        assert!(h.state().doc().selection().0 < 9 * 6, "the start of the selection is lost");
        full_and_quiet(&mut h, to);
        assert!(seen(&h).contains(&(cursor_line(&h) - 1)), "the end of the selection is not on the screen");
    }
}

#[test]
fn v1_selecting_past_the_top_scrolls() {
    let mut h = open(vec![file("v1b", "a.txt", lines(500))]);
    h.state_mut().doc_mut().scroll_line = 200;
    h.run_steps(2);
    let a = area(&h);
    let to = pos2(a.left() + 200.0, a.top() - 15.0);
    drag(&mut h, pos2(a.left() + 200.0, a.top() + 100.0), to, |h| cursor_line(h) < 185);
    assert!(cursor_line(&h) < 185, "the selection ends at line {}", cursor_line(&h));
    assert_eq!(h.state().doc().line_of(h.state().doc().anchor), 204);
    full_and_quiet(&mut h, to);
}

/// At the first line there is nothing more to scroll.
#[test]
fn v1_selecting_past_the_first_line_stops_there() {
    let mut h = open(vec![file("v1c", "a.txt", lines(500))]);
    let y = |h: &H| painted(h).into_iter().find(|t| t.0 == "row_0000").map_or(f32::NAN, |t| t.1.y);
    let home = y(&h);
    h.state_mut().doc_mut().scroll_line = 3;
    h.run_steps(2);
    let a = area(&h);
    let to = pos2(a.left() + 200.0, a.top() - 15.0);
    drag(&mut h, pos2(a.left() + 200.0, a.top() + 100.0), to, |h| h.state().doc().cursor == 0);
    for _ in 0..30 {
        h.run_steps(1);
    }
    assert_eq!(h.state().doc().cursor, 0);
    assert!((y(&h) - home).abs() < 1.0, "the first line is at {}, not at {home}", y(&h));
    full_and_quiet(&mut h, to);
}

/// One line that fills several windows when it is wrapped.
#[test]
fn v1_selecting_past_the_edge_of_wrapped_text() {
    let t: String = (0..3000).map(|i| format!("row_{i:04} ")).collect();
    let (mut h, _) = with_settings(r#"{"editor": {"word_wrap": true}}"#, vec![file("v1d", "a.txt", t)]);
    let a = area(&h);
    let last = *seen(&h).last().unwrap();
    let to = pos2(a.left() + 200.0, a.bottom() + 12.0);
    drag(&mut h, pos2(a.left() + 200.0, a.top() + 100.0), to, |h| h.state().doc().cursor > (last + 80) * 9);
    assert!(h.state().doc().cursor > (last + 80) * 9, "the selection ends in word {}", h.state().doc().cursor / 9);
    mouse(&mut h, to, Some(false), N);
    h.run_steps(3);
    let now = seen(&h);
    assert!(now.len() > last * 8 / 10, "only {} of {last} words on the screen", now.len());
    // And back up again.
    let (top, to) = (now[0], pos2(a.left() + 200.0, a.top() - 15.0));
    assert!(top > 40, "test setup");
    drag(&mut h, pos2(a.left() + 300.0, a.top() + 100.0), to, |h| h.state().doc().cursor < (top - 30) * 9);
    assert!(h.state().doc().cursor < (top - 30) * 9, "upwards it ends in word {} of {top}", h.state().doc().cursor / 9);
    mouse(&mut h, to, Some(false), N);
    h.run_steps(3);
    assert!(seen(&h).len() > last * 8 / 10);
}

/// Whole lines by their numbers.
#[test]
fn v1_line_numbers_past_the_edge() {
    let mut h = open(vec![file("v1e", "a.txt", lines(500))]);
    let a = area(&h);
    let last = *seen(&h).last().unwrap();
    let (x, to) = (a.left() + 10.0, pos2(a.left() + 10.0, a.bottom() + 12.0));
    drag(&mut h, pos2(x, a.top() + 100.0), to, |h| cursor_line(h) > last + 12);
    let (s, e) = h.state().doc().selection();
    assert!(e / 9 > last + 12, "lines {}..{}", s / 9, e / 9);
    assert_eq!((s, e % 9), (4 * 9, 0), "whole lines from the fifth on");
    full_and_quiet(&mut h, to);
}

/// A text that fits into the window has nowhere to go.
#[test]
fn v1_a_short_text_stays_where_it_is() {
    let mut h = open(vec![file("v1f", "a.txt", lines(8))]);
    let a = area(&h);
    let before = seen(&h);
    let to = pos2(a.left() + 200.0, a.bottom() + 12.0);
    drag_for(&mut h, pos2(a.left() + 60.0, a.top() + 5.0), to, 1000, |_| false);
    assert_eq!(h.state().doc().selection().1, 72, "not everything is selected");
    assert_eq!(seen(&h), before, "the text went away");
    mouse(&mut h, to, Some(false), N);
    h.run_steps(5);
    assert_eq!(seen(&h), before);
}

/// The same sideways: only as far as there is text.
#[test]
fn v1_sideways_it_stops_at_the_end_of_the_text() {
    let mut h = open(vec![file("v1g", "a.txt", lines(100))]);
    let a = area(&h);
    let before = seen(&h);
    let to = pos2(a.right() - 6.0, a.top() + 100.0);
    drag_for(&mut h, pos2(a.left() + 90.0, a.top() + 100.0), to, 1500, |h| h.state().doc().scroll_x > a.width());
    assert_eq!(seen(&h), before, "the text went away to the left: {}", h.state().doc().scroll_x);
    assert_eq!(cursor_line(&h), 4);
}

/// With the mouse held still nothing else would wake the window.
#[test]
fn v1_sideways_it_goes_on_while_the_mouse_is_still() {
    let mut h = open(vec![file("v1h", "a.txt", format!("{}\n", "abcdefgh".repeat(500)))]);
    let a = area(&h);
    let to = pos2(a.right() - 6.0, a.top() + 10.0);
    drag(&mut h, pos2(a.left() + 90.0, a.top() + 10.0), to, |h| h.state().doc().scroll_x > 100.0);
    h.run_steps(1);
    let wait = h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(wait < Duration::from_millis(150), "the next step comes after {wait:?}");
}

#[test]
fn v1_guard_sideways_selecting_a_long_line() {
    let mut h = open(vec![file("v1i", "a.txt", format!("{}\n", "abcdefgh".repeat(500)))]);
    let a = area(&h);
    let to = pos2(a.right() - 6.0, a.top() + 10.0);
    drag(&mut h, pos2(a.left() + 90.0, a.top() + 10.0), to, |h| h.state().doc().cursor > 300);
    let c = h.state().doc().cursor;
    assert!(c > 300, "it ends at {c}");
    let back = pos2(a.left() + 2.0, a.top() + 10.0);
    let t = Instant::now();
    while h.state().doc().scroll_x > 0.0 && t.elapsed().as_secs() < 3 {
        mouse(&mut h, back, None, N);
    }
    mouse(&mut h, back, None, N);
    assert_eq!((h.state().doc().scroll_x, h.state().doc().cursor), (0.0, 0));
    mouse(&mut h, back, Some(false), N);
}

/// Four points inside the edge count as past it, but only when dragging.
#[test]
fn v1_a_plain_click_at_the_edge_does_not_scroll() {
    let wide = format!("{}\n", "row_0000".repeat(60)).repeat(500);
    let mut h = open(vec![file("v1j", "a.txt", lines(500)), file("v1j", "b.txt", wide)]);
    let a = area(&h);
    let mut bad = Vec::new();
    // The second file has a scrollbar at the bottom.
    for (what, tab, x, p) in [
        ("top", 0, 0.0, pos2(a.left() + 300.0, a.top() + 1.0)),
        ("bottom", 0, 0.0, pos2(a.left() + 300.0, a.bottom() - 2.0)),
        ("right", 1, 200.0, pos2(a.right() - 14.0, a.top() + 100.0)),
        ("left", 1, 200.0, pos2(a.left() + 54.0, a.top() + 100.0)),
        ("line numbers", 1, 200.0, pos2(a.left() + 10.0, a.top() + 100.0)),
    ] {
        h.state_mut().active = tab;
        let d = h.state_mut().doc_mut();
        (d.scroll_line, d.scroll_row, d.scroll_x) = (100, 0, x);
        h.state_mut().editor.scroll_px = 0.0;
        h.run_steps(2);
        click(&mut h, p, N);
        let (d, px) = (h.state().doc(), h.state().editor.scroll_px);
        if d.scroll_line != 100 || (d.scroll_x - x).abs() > 0.1 || px.abs() > 0.1 {
            bad.push(format!("{what}: line {}, {px} down, {} to the right", d.scroll_line, d.scroll_x));
        }
        if what != "line numbers" && d.has_selection() {
            bad.push(format!("{what}: {:?} is selected", d.selection()));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn v1_guard_the_wheel_and_dragging_inside() {
    let mut h = open(vec![file("v1k", "a.txt", lines(500))]);
    let a = area(&h);
    let at = |x: f32, y: f32| pos2(a.left() + x, a.top() + y);
    let quiet = |h: &mut H| {
        h.run_steps(20);
        let was = (h.state().doc().scroll_line, h.state().editor.scroll_px);
        h.run_steps(20);
        assert_eq!((h.state().doc().scroll_line, h.state().editor.scroll_px), was, "it scrolls by itself");
        was
    };
    // Dragging inside the text does not scroll.
    drag(&mut h, at(200.0, 100.0), at(200.0, 300.0), |_| true);
    assert_eq!(quiet(&mut h), (0, 0.0));
    let sel = h.state().doc().selection();
    // The wheel scrolls, also with the button down.
    wheel(&mut h, -1.0, N);
    let (l, px) = quiet(&mut h);
    assert!((1..12).contains(&l) && (0.0..line_h(&h)).contains(&px), "one step went to {l}, {px}");
    assert!(h.state().doc().selection().1 > sel.1 && h.state().doc().selection().0 == sel.0);
    mouse(&mut h, at(200.0, 300.0), Some(false), N);
    wheel(&mut h, -1.0, N);
    let (m, _) = quiet(&mut h);
    assert!(m > l && m < l + 12, "from {l} to {m}");
    for _ in 0..4 {
        wheel(&mut h, 1.0, N);
    }
    assert_eq!(quiet(&mut h), (0, 0.0));
}

// ------------------------------------------------------------------ 2: file systems that cannot do everything

/// Stand-ins for a few calls of the C library: this program's own come first.
/// Without orders they do what the real ones do.
mod odd {
    use std::cell::Cell;
    use std::ffi::{c_char, c_int, c_void};
    thread_local! {
        /// Error numbers to answer with; 0 is none.
        pub static CHMOD: Cell<i32> = const { Cell::new(0) };
        pub static RENAME: Cell<i32> = const { Cell::new(0) };
        /// No file can grow beyond this.
        pub static LARGEST: Cell<i64> = const { Cell::new(i64::MAX) };
        /// The disk is full from the moment a rename has failed.
        pub static THEN_LARGEST: Cell<i64> = const { Cell::new(i64::MAX) };
    }
    fn fail(e: i32) -> c_int {
        // SAFETY: always a valid pointer.
        unsafe { *libc::__errno_location() = e };
        -1
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn fchmod(fd: c_int, mode: libc::mode_t) -> c_int {
        match CHMOD.get() {
            // SAFETY: the same call.
            0 => unsafe { libc::syscall(libc::SYS_fchmod, fd, mode) as c_int },
            e => fail(e),
        }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn rename(from: *const c_char, to: *const c_char) -> c_int {
        match RENAME.get() {
            // SAFETY: the same call.
            0 => unsafe { libc::syscall(libc::SYS_renameat2, libc::AT_FDCWD, from, libc::AT_FDCWD, to, 0) as c_int },
            e => {
                LARGEST.set(LARGEST.get().min(THEN_LARGEST.get()));
                fail(e)
            }
        }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn write(fd: c_int, data: *const c_void, n: usize) -> isize {
        let most = LARGEST.get();
        let mut n = n;
        if most != i64::MAX {
            // SAFETY: fails for what is not a file.
            let at = unsafe { libc::lseek(fd, 0, libc::SEEK_CUR) };
            if at >= 0 && n > 0 {
                if at >= most {
                    return fail(libc::ENOSPC) as isize;
                }
                n = n.min((most - at) as usize);
            }
        }
        // SAFETY: the same call, with no more bytes than there are.
        unsafe { libc::syscall(libc::SYS_write, fd, data, n) as isize }
    }
    pub fn reset() {
        CHMOD.set(0);
        RENAME.set(0);
        LARGEST.set(i64::MAX);
        THEN_LARGEST.set(i64::MAX);
    }
}
/// Whether the stand-ins are used here at all; if not there is nothing to test.
fn stand_ins_work(folder: &str) -> bool {
    use std::io::Write;
    let p = file(folder, "probe", "x");
    let f = std::fs::File::options().append(false).write(true).open(&p).unwrap();
    odd::CHMOD.set(libc::EOPNOTSUPP);
    odd::RENAME.set(libc::EBUSY);
    odd::LARGEST.set(0);
    let mut g = &f;
    let ok = f.set_permissions(f.metadata().unwrap().permissions()).is_err() && std::fs::rename(&p, p.with_file_name("q")).is_err() && g.write_all(b"y").is_err();
    odd::reset();
    drop(f);
    let _ = std::fs::remove_file(&p);
    ok
}
fn mode(p: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}
fn set_mode(p: &Path, m: u32) {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
}
fn names(p: &Path) -> Vec<String> {
    let mut v: Vec<_> = std::fs::read_dir(p.parent().unwrap()).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}
fn said(h: &H) -> (String, bool) {
    h.state().toast.as_ref().map(|t| (t.0.clone(), t.2)).unwrap_or_default()
}

/// Ctrl+S on a file with "old", changed to "new old", with these orders.
fn save_oddly(folder: &str, m: u32, orders: impl Fn()) -> (H, PathBuf) {
    let p = file(folder, "a.txt", "old\n");
    set_mode(&p, m);
    let mut h = open(vec![p.clone()]);
    type_str(&mut h, "new ");
    orders();
    press(&mut h, C, Key::S);
    odd::reset();
    h.run_steps(2);
    (h, p)
}
fn is_saved(h: &H, p: &Path, m: u32) {
    assert_eq!(std::fs::read_to_string(p).unwrap(), "new old\n", "{:?}", said(h));
    assert!(!h.state().doc().is_dirty() && !said(h).1, "{:?}", said(h));
    assert_eq!(mode(p), m, "the permissions changed");
    assert_eq!(names(p), ["a.txt"], "something was left behind");
}
fn is_refused(h: &H, p: &Path) {
    assert_eq!(std::fs::read_to_string(p).unwrap(), "old\n", "the old text is damaged");
    assert!(said(h).1, "the failure was not reported: {:?}", said(h));
    assert!(h.state().doc().is_dirty() && text(h) == "new old\n", "the tab counts as saved");
    assert_eq!(names(p), ["a.txt"], "something was left behind");
}

#[test]
fn v2_saving_where_permissions_cannot_be_set() {
    if !stand_ins_work("v2a") {
        return;
    }
    for (folder, e, m) in [("v2a", libc::EOPNOTSUPP, 0o644), ("v2b", libc::EPERM, 0o600), ("v2c", libc::ENOSYS, 0o664)] {
        let (h, p) = save_oddly(folder, m, || odd::CHMOD.set(e));
        is_saved(&h, &p, m);
    }
}

#[test]
fn v2_a_new_file_where_permissions_cannot_be_set() {
    if !stand_ins_work("v2d") {
        return;
    }
    let p = file("v2d", "x", "").with_file_name("a.txt");
    std::fs::remove_file(p.with_file_name("x")).unwrap();
    let mut h = open(vec![p.clone()]);
    type_str(&mut h, "text");
    odd::CHMOD.set(libc::EOPNOTSUPP);
    press(&mut h, C, Key::S);
    odd::reset();
    assert_eq!(std::fs::read_to_string(&p).ok().as_deref(), Some("text"), "{:?}", said(&h));
    assert!(!h.state().doc().is_dirty() && !said(&h).1);
    assert_eq!(names(&p), ["a.txt"]);
}

#[test]
fn v2_saving_a_file_that_cannot_be_replaced() {
    if !stand_ins_work("v2e") {
        return;
    }
    let (h, p) = save_oddly("v2e", 0o644, || odd::RENAME.set(libc::EBUSY));
    is_saved(&h, &p, 0o644);
}

/// The same for real: a file that is a mount point, as in containers. Runs
/// this test again in a private name space, where that is allowed.
#[test]
fn v2_saving_a_file_that_is_a_mount_point() {
    if let Some(p) = std::env::var_os("SHIRUSU_TEST_MOUNTED").map(PathBuf::from) {
        assert!(std::fs::rename(&p, p.with_file_name("b")).is_err(), "test setup");
        let r = fileio::write_atomic(&p, b"new, and longer\n").map(|_| ()).map_err(|e| e.to_string());
        assert_eq!((r, std::fs::read_to_string(&p).unwrap().as_str()), (Ok(()), "new, and longer\n"));
        return;
    }
    let p = file("v2f", "a.txt", "old\n");
    let sh = |script: &str| {
        let mut c = std::process::Command::new("unshare");
        c.args(["-rm", "sh", "-c", script, "sh"]).arg(&p).arg(std::env::current_exe().unwrap());
        c.args(["--exact", "app::regress5::v2_saving_a_file_that_is_a_mount_point", "--nocapture"]).env("SHIRUSU_TEST_MOUNTED", &p);
        c.output()
    };
    if !sh("mount --bind \"$1\" \"$1\"").is_ok_and(|o| o.status.success()) {
        return;
    }
    let o = sh("mount --bind \"$1\" \"$1\" && shift && exec \"$@\"").unwrap();
    assert!(o.status.success(), "{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "new, and longer\n");
    assert_eq!(names(&p), ["a.txt"]);
}

/// A full disk is no reason to write over the only good copy.
#[test]
fn v2_guard_a_full_disk_is_reported_and_the_old_text_stays() {
    use std::os::unix::fs::MetadataExt;
    if !stand_ins_work("v2g") {
        return;
    }
    let (h, p) = save_oddly("v2g", 0o644, || odd::LARGEST.set(4));
    is_refused(&h, &p);
    // Also with the other troubles at the same time.
    for (folder, chmod, rename) in [("v2h", libc::EOPNOTSUPP, 0), ("v2i", 0, libc::EBUSY)] {
        let before = std::cell::Cell::new(0);
        let (h, p) = save_oddly(folder, 0o644, || {
            before.set(1);
            odd::LARGEST.set(4);
            odd::CHMOD.set(chmod);
            odd::RENAME.set(rename);
        });
        assert_eq!(before.get(), 1);
        is_refused(&h, &p);
        assert!(std::fs::metadata(&p).unwrap().ino() > 0);
    }
}

/// It cannot be replaced, and writing into it stops half-way.
#[test]
fn v2_guard_a_failure_half_way_brings_the_old_text_back() {
    if !stand_ins_work("v2j") {
        return;
    }
    let (h, p) = save_oddly("v2j", 0o644, || {
        odd::RENAME.set(libc::EBUSY);
        odd::THEN_LARGEST.set(4);
    });
    is_refused(&h, &p);
}

#[test]
fn v2_guard_a_new_file_that_cannot_be_put_in_place() {
    if !stand_ins_work("v2k") {
        return;
    }
    let p = file("v2k", "x", "").with_file_name("a.txt");
    std::fs::remove_file(p.with_file_name("x")).unwrap();
    let mut h = open(vec![p.clone()]);
    type_str(&mut h, "text");
    odd::RENAME.set(libc::EIO);
    press(&mut h, C, Key::S);
    odd::reset();
    let there = std::fs::read_to_string(&p).ok();
    if there.as_deref() == Some("text") {
        assert!(!said(&h).1);
    } else {
        assert!(there.is_none() && said(&h).1 && h.state().doc().is_dirty(), "{there:?}, {:?}", said(&h));
        assert!(names(&p).is_empty(), "{:?}", names(&p));
    }
}

/// A secret never becomes readable for others, and ordinary saving replaces
/// the file as a whole: whoever is reading it sees the old text to its end.
#[test]
fn v2_guard_private_files_and_ordinary_saving() {
    use std::io::Read;
    if !stand_ins_work("v2l") {
        return;
    }
    let (_h, p) = save_oddly("v2l", 0o600, || odd::CHMOD.set(libc::EOPNOTSUPP));
    assert_eq!(mode(&p), 0o600);
    let p = file("v2m", "a.txt", "old\n");
    set_mode(&p, 0o640);
    let mut reader = std::fs::File::open(&p).unwrap();
    fileio::write_atomic(&p, b"new\n").unwrap();
    let mut t = String::new();
    reader.read_to_string(&mut t).unwrap();
    assert_eq!((t.as_str(), std::fs::read(&p).unwrap().as_slice(), mode(&p)), ("old\n", &b"new\n"[..], 0o640));
}

// ------------------------------------------------------------------ 3: the place in the reading view

fn long_md() -> String {
    (0..200).map(|i| format!("## Part {i}\n\n{}\n\n- a\n- b\n- c\n\n```\ncode\nmore\n```\n\n", "Some words of text here. ".repeat(3 + (i * 7) % 40))).collect()
}
/// Waits until every height is known.
fn at_rest(h: &mut H) {
    let t = Instant::now();
    h.run_steps(3);
    while !h.state().md_preview.settled() && t.elapsed().as_secs() < 8 {
        h.run_steps(3);
    }
    h.run_steps(10);
}
/// The headings on the screen, and the height of the first.
fn shown(h: &H) -> (Vec<usize>, f32) {
    let y = |i: &usize| h.query_by_label(&format!("Part {i}")).map(|n| n.rect().top()).filter(|y| (90.0..670.0).contains(y));
    let all: Vec<_> = (0..200).filter(|i| y(i).is_some()).collect();
    let top = all.first().and_then(y).unwrap_or(f32::NAN);
    (all, top)
}
fn reading_at(h: &mut H, part: usize) -> (Vec<usize>, f32) {
    h.state_mut().doc_mut().md_reading = true;
    at_rest(h);
    h.state_mut().md_preview.go_to(&format!("part-{part}"));
    at_rest(h);
    let s = shown(h);
    assert_eq!(s.0.first(), Some(&part), "test setup");
    s
}
fn same_place(h: &H, before: &(Vec<usize>, f32), why: &str) {
    let now = shown(h);
    assert!(now.0.first() == before.0.first() && (now.1 - before.1).abs() < 40.0, "{why}: before {before:?}, now {now:?}");
}

#[test]
fn v3_the_place_after_a_look_at_another_page() {
    let mut h = open(vec![file("v3a", "a.md", long_md()), file("v3a", "b.md", "# Other\n\ntext\n")]);
    h.state_mut().docs[1].md_reading = true;
    h.state_mut().active = 0;
    let before = reading_at(&mut h, 100);
    h.state_mut().active = 1;
    at_rest(&mut h);
    assert!(h.query_by_label("Other").is_some(), "test setup");
    h.state_mut().active = 0;
    at_rest(&mut h);
    same_place(&h, &before, "back from the other tab");
}

/// Two long pages in turn, each with its own place.
#[test]
fn v3_two_pages_keep_two_places() {
    let mut h = open(vec![file("v3b", "a.md", long_md()), file("v3b", "b.md", long_md())]);
    h.state_mut().active = 0;
    let a = reading_at(&mut h, 60);
    h.state_mut().active = 1;
    let b = reading_at(&mut h, 150);
    for (i, was) in [(0, &a), (1, &b), (0, &a)] {
        h.state_mut().active = i;
        at_rest(&mut h);
        same_place(&h, was, &format!("page {i}"));
    }
}

fn after_change(folder: &str, new: String) -> (H, (Vec<usize>, f32)) {
    let p = file(folder, "a.md", long_md());
    let mut h = open(vec![p.clone()]);
    let before = reading_at(&mut h, 100);
    std::fs::write(&p, new).unwrap();
    let r = h.state().doc().revision;
    let t = Instant::now();
    while h.state().doc().revision == r && t.elapsed().as_secs() < 5 {
        settle(&mut h, 40);
    }
    assert!(h.state().doc().revision != r, "test setup: not reloaded");
    at_rest(&mut h);
    (h, before)
}

#[test]
fn v3_the_place_after_another_program_adds_to_the_end() {
    let (h, before) = after_change("v3c", long_md() + "One more\n\nand more\n");
    same_place(&h, &before, "after the reload");
}

/// Added above: what was being read is still on the screen.
#[test]
fn v3_the_place_after_another_program_adds_to_the_start() {
    let (h, before) = after_change("v3d", format!("Something new\n\nand more\n\n{}", long_md()));
    let now = shown(&h);
    assert!(now.0.contains(&100), "before {before:?}, now {now:?}");
}

/// The text is changed here, in the plain view.
#[test]
fn v3_the_place_after_editing() {
    let mut h = open(vec![file("v3e", "a.md", long_md())]);
    let before = reading_at(&mut h, 100);
    h.state_mut().doc_mut().md_reading = false;
    h.run_steps(3);
    let end = h.state().doc().len_chars();
    h.state_mut().doc_mut().set_cursor(end, false);
    type_str(&mut h, "One more paragraph");
    // The page goes where the text was scrolled to: not part of this.
    let d = h.state_mut().doc_mut();
    (d.scroll_line, d.scroll_row) = d.md_from.unwrap();
    h.state_mut().doc_mut().md_reading = true;
    at_rest(&mut h);
    same_place(&h, &before, "after an edit at the end");
}

/// Bigger text, or a narrower window: every height is another one.
#[test]
fn v3_the_place_after_zooming_and_resizing() {
    let mut h = open(vec![file("v3h", "a.md", long_md())]);
    let before = reading_at(&mut h, 100);
    for _ in 0..4 {
        press(&mut h, C, Key::Equals);
        at_rest(&mut h);
    }
    let now = shown(&h);
    assert!(now.0.contains(&100), "bigger text: before {before:?}, now {now:?}");
    press(&mut h, C, Key::Num0);
    at_rest(&mut h);
    h.set_size(vec2(600.0, 700.0));
    at_rest(&mut h);
    let now = shown(&h);
    assert!(now.0.contains(&100), "narrower: before {before:?}, now {now:?}");
}

#[test]
fn v3_guard_small_changes_and_the_plain_view() {
    let mut h = open(vec![file("v3f", "a.md", long_md().replace("- c\n", "- [ ] c\n")), file("v3f", "b.txt", "plain\n")]);
    h.state_mut().active = 0;
    let before = reading_at(&mut h, 100);
    // To plain text and back, and to a tab that is no Markdown.
    run(&mut h, Cmd::MarkdownReading);
    assert!(!h.state().reading(), "test setup");
    run(&mut h, Cmd::MarkdownReading);
    at_rest(&mut h);
    same_place(&h, &before, "back from plain text");
    h.state_mut().active = 1;
    h.run_steps(3);
    h.state_mut().active = 0;
    at_rest(&mut h);
    same_place(&h, &before, "back from another kind of file");
    // A task ticked further down.
    let l = h.state().doc().rope.to_string().lines().enumerate().filter(|l| l.1 == "- [ ] c").last().unwrap().0;
    h.state_mut().tick_task(l, true);
    at_rest(&mut h);
    same_place(&h, &before, "after a tick");
}

#[test]
fn v3_guard_pages_open_at_the_right_place() {
    let mut h = open(vec![file("v3g", "a.md", format!("[go](b.md#part-120)\n\n{}", long_md())), file("v3g", "b.md", long_md())]);
    h.state_mut().docs[1].md_reading = true;
    h.state_mut().active = 0;
    reading_at(&mut h, 100);
    // A page not seen before starts at its top.
    h.state_mut().active = 1;
    at_rest(&mut h);
    assert_eq!(shown(&h).0.first(), Some(&0));
    // A link goes to its heading, wherever that page was before.
    h.state_mut().active = 0;
    at_rest(&mut h);
    h.key_press(Key::Home);
    at_rest(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Link, "go").click();
    h.run_steps(3);
    at_rest(&mut h);
    assert_eq!(h.state().active, 1, "test setup");
    assert_eq!(shown(&h).0.first(), Some(&120));
    // A page that became short shows its end, not emptiness.
    let d = h.state_mut().doc_mut();
    let n = d.len_chars();
    d.transaction(|d| d.replace_range(0, n, "## Part 7\n\nshort\n"));
    at_rest(&mut h);
    assert_eq!(shown(&h).0, [7]);
}

// ------------------------------------------------------------------ 4: Title Case

fn titles(cases: &[(&str, &str)]) {
    let bad: Vec<_> = cases.iter().map(|(t, want)| (t, ops::title_case(t), want)).filter(|(_, got, want)| got != *want).collect();
    assert!(bad.is_empty(), "(text, result, expected): {bad:#?}");
}

#[test]
fn v4_an_apostrophe_does_not_start_a_word() {
    titles(&[
        ("don't stop, it's fine", "Don't Stop, It's Fine"),
        ("JOHN'S and we’re", "John's And We’re"),
        ("the 1980's", "The 1980's"),
        ("naïve été's", "Naïve Été's"),
    ]);
}

#[test]
fn v4_an_accent_of_its_own_does_not_start_a_word() {
    titles(&[
        ("cafe\u{301}s here", "Cafe\u{301}s Here"),
        ("e\u{301}te\u{301}s", "E\u{301}te\u{301}s"),
        // Nor does a place where the word may be broken.
        ("co\u{ad}operate", "Co\u{ad}operate"),
    ]);
}

#[test]
fn v4_guard_other_signs_start_a_word() {
    titles(&[
        ("hello wORLD-foo bar_baz a/b x.y", "Hello World-Foo Bar_Baz A/B X.Y"),
        ("'single' \"double\" ‘curly’ (round)", "'Single' \"Double\" ‘Curly’ (Round)"),
        ("he said 'yes' and 'no'", "He Said 'Yes' And 'No'"),
        ("the players' room", "The Players' Room"),
        ("1st 2nd", "1st 2nd"),
        ("élan über straße", "Élan Über Straße"),
        ("a\nb\tc", "A\nB\tC"),
        ("", ""),
    ]);
}

// ------------------------------------------------------------------ 5: the settings and other JSON files

/// A folder whose name is no UTF-8, with a file in it. None where that is not allowed.
fn odd_folder(name: &str) -> Option<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    let d = file(name, "x", "").parent().unwrap().join(std::ffi::OsStr::from_bytes(b"caf\xe9"));
    std::fs::create_dir_all(&d).ok()?;
    Some(d)
}
fn trust(h: &mut H, folder: PathBuf) {
    h.state_mut().asks.push(Ask::Trust { doc: 0, folder, tool: "prettier".into() });
    h.run_steps(3);
    h.get_by_label("Trust Folder").click();
    h.run_steps(3);
}
const MINE: &str = r#"{"editor": {"tab_width": 3}, "formatters": {"Python": ["black", "-"]}, "my_note": "x"}"#;
fn json(p: &Path) -> serde_json::Value {
    let t = std::fs::read_to_string(p).unwrap();
    serde_json::from_str(&t).unwrap_or_else(|e| panic!("{e}, in {} bytes: {t}", t.len()))
}

/// The file as the editor itself wrote it, and one with an entry it does not know.
#[test]
fn v5_trusting_a_folder_with_an_odd_name_keeps_the_settings() {
    let Some(d) = odd_folder("v5a") else { return };
    let (mut h, p) = with_settings(&MINE.replace(r#", "my_note": "x""#, ""), vec![]);
    run(&mut h, Cmd::StatusBar);
    assert_eq!(json(&p)["show_status_bar"], false, "test setup");
    trust(&mut h, d.clone());
    let v = json(&p);
    assert_eq!((&v["editor"]["tab_width"], &v["formatters"]["Python"][0], &v["show_status_bar"]), (&3.into(), &"black".into(), &false.into()));
    // It counts at least as long as the window is open.
    assert!(h.state().settings.trusted_folders.contains(&d));
    // Closing the window writes the settings once more.
    eframe::App::on_exit(h.state_mut(), None);
    let (s, e) = Settings::load();
    assert!(e.is_none() && s.editor.tab_width == 3, "{e:?}");
}

/// What is changed afterwards has to reach the file as well.
#[test]
fn v5_later_changes_are_saved_too() {
    let Some(d) = odd_folder("v5b") else { return };
    let (mut h, p) = with_settings(MINE, vec![]);
    trust(&mut h, d);
    run(&mut h, Cmd::WordWrap);
    let v = json(&p);
    assert_eq!((&v["editor"]["word_wrap"], &v["editor"]["tab_width"]), (&true.into(), &3.into()));
    trust(&mut h, PathBuf::from("/tmp/plain"));
    assert!(json(&p)["trusted_folders"].as_array().unwrap().contains(&"/tmp/plain".into()));
}

/// Somebody else changed the file meanwhile: both changes count.
#[test]
fn v5_the_same_after_a_change_by_another_program() {
    let Some(d) = odd_folder("v5c") else { return };
    let (mut h, p) = with_settings(MINE, vec![]);
    std::fs::write(&p, MINE.replace("\"x\"", "\"y\"")).unwrap();
    trust(&mut h, d);
    run(&mut h, Cmd::WordWrap);
    let v = json(&p);
    assert_eq!((&v["editor"]["word_wrap"], &v["my_note"]), (&true.into(), &"y".into()));
}

/// Another program left something in the file that is no UTF-8. It has an
/// error then, and such a file is left alone.
#[test]
fn v5_related_a_settings_file_that_is_not_utf8_is_left_alone() {
    let (mut h, p) = with_settings(MINE, vec![]);
    let latin = [MINE.replace("\"x\"}", "\"").as_bytes(), b"caf\xe9\"}"].concat();
    std::fs::write(&p, &latin).unwrap();
    run(&mut h, Cmd::WordWrap);
    assert_eq!(std::fs::read(&p).unwrap(), latin, "the file was written over");
    assert!(said(&h).1, "and nobody was told");
}

/// The session is JSON as well, and holds the times of the files. Some
/// archives and cameras leave files from before 1970.
#[test]
fn v5_related_a_file_from_before_1970_does_not_stop_the_session() {
    let (a, b) = (file("v5e", "a.txt", "a"), file("v5e", "b.txt", "b"));
    let old = std::time::UNIX_EPOCH - Duration::from_secs(86400 * 365);
    let set = std::fs::File::options().write(true).open(&a).unwrap().set_modified(old);
    if set.is_err() || std::fs::metadata(&a).unwrap().modified().unwrap() != old {
        return;
    }
    let mut h = open(vec![a.clone(), b.clone()]);
    run(&mut h, Cmd::New);
    type_str(&mut h, "never saved");
    h.state_mut().save_session();
    drop(h);
    let h = open(vec![]);
    let paths: Vec<_> = h.state().docs.iter().filter_map(|d| d.path.clone()).collect();
    assert_eq!(paths, [a, b]);
    assert!(h.state().docs.iter().any(|d| d.untitled_name.starts_with("new") && d.rope == "never saved"));
}

#[test]
fn v5_guard_trusting_an_ordinary_folder() {
    let (mut h, p) = with_settings(MINE, vec![]);
    trust(&mut h, PathBuf::from("/tmp/café"));
    let v = json(&p);
    assert_eq!((&v["trusted_folders"], &v["my_note"], &v["editor"]["tab_width"]), (&serde_json::json!(["/tmp/café"]), &"x".into(), &3.into()));
    let (s, e) = Settings::load();
    assert_eq!((s.trusted_folders, e), (vec![PathBuf::from("/tmp/café")], None));
    // A file with an error is not touched.
    std::fs::write(&p, "{oops").unwrap();
    run(&mut h, Cmd::WordWrap);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "{oops");
}

/// Names that are no UTF-8 in everything the session holds.
#[test]
fn v5_guard_the_session_with_odd_names() {
    let Some(d) = odd_folder("v5g") else { return };
    let p = d.join("a.txt");
    std::fs::write(&p, "a").unwrap();
    let mut h = open(vec![d.clone(), p.clone()]);
    h.state_mut().save_session();
    drop(h);
    let h = open(vec![]);
    assert_eq!(h.state().doc().path.as_ref(), Some(&p));
    assert_eq!(h.state().tree.as_ref().map(|t| t.root().to_path_buf()), Some(d));
}

// ------------------------------------------------------------------ 6: dragging tabs

fn order(h: &H) -> Vec<String> {
    h.state().docs.iter().map(|d| d.title()).collect()
}
/// Left end and width of a tab, from its title.
fn tab(h: &H, title: &str) -> (f32, f32, f32) {
    let top = area(h).top();
    let (_, p) = painted(h).into_iter().find(|(t, p)| t == title && p.y < top && p.y > top - 45.0).expect("test setup: no such tab");
    let w = h.ctx.fonts_mut(|f| f.layout_no_wrap(title.into(), FontId::proportional(13.0), Color32::WHITE).size().x);
    (p.x - 14.0, (w + 52.0).clamp(90.0, 260.0), p.y + 6.0)
}
const WIDE: &str = "a rather long file name for a tab.txt";
fn three_tabs(folder: &str, names: [&str; 3]) -> H {
    let mut h = open(names.map(|n| file(folder, n, "x")).to_vec());
    h.state_mut().active = 0;
    h.run_steps(3);
    assert_eq!(order(&h), names, "test setup");
    h
}
/// Drags the tab to `x` in steps and holds it there: all orders seen meanwhile.
fn drag_tab(h: &mut H, title: &str, x: f32) -> Vec<Vec<String>> {
    let (l, _, y) = tab(h, title);
    let from = l + 25.0;
    mouse(h, pos2(from, y), None, N);
    mouse(h, pos2(from, y), Some(true), N);
    let steps = ((x - from).abs() / 6.0).ceil().max(3.0);
    for i in 1..=steps as usize {
        mouse(h, pos2(from + (x - from) * i as f32 / steps, y), None, N);
    }
    h.run_steps(3);
    let mut seen = Vec::new();
    for _ in 0..12 {
        h.run_steps(1);
        if seen.last() != Some(&order(h)) {
            seen.push(order(h));
        }
    }
    mouse(h, pos2(x, y), Some(false), N);
    h.run_steps(3);
    seen.push(order(h));
    seen.dedup();
    seen
}

#[test]
fn v6_a_narrow_tab_over_a_wide_one_is_steady() {
    for part in [0.1, 0.3, 0.45, 0.6] {
        let mut h = three_tabs("v6a", ["a", WIDE, "c"]);
        let (l, w, _) = tab(&h, WIDE);
        assert!(w > 200.0, "test setup");
        let seen = drag_tab(&mut h, "a", l + w * part);
        assert_eq!(seen.len(), 1, "held still {part} into the wide tab: {seen:?}");
    }
}

/// From the right as well.
#[test]
fn v6_the_same_to_the_left() {
    for part in [0.9, 0.7, 0.55, 0.4] {
        let mut h = three_tabs("v6b", ["c", WIDE, "a"]);
        let (l, w, _) = tab(&h, WIDE);
        let seen = drag_tab(&mut h, "a", l + w * part);
        assert_eq!(seen.len(), 1, "held still {part} into the wide tab: {seen:?}");
    }
}

#[test]
fn v6_guard_tabs_can_be_put_anywhere() {
    // (tabs, the one dragged, over which, how far into it, result)
    for (tabs, one, over, part, want) in [
        (["a", WIDE, "c"], "a", WIDE, 0.97, [WIDE, "a", "c"]),
        (["c", WIDE, "a"], "a", WIDE, 0.03, ["c", "a", WIDE]),
        ([WIDE, "a", "c"], WIDE, "a", 0.9, ["a", WIDE, "c"]),
        (["a", "b", "c"], "a", "b", 0.9, ["b", "a", "c"]),
        (["a", "b", "c"], "a", "c", 0.9, ["b", "c", "a"]),
        (["a", "b", "c"], "c", "a", 0.1, ["c", "a", "b"]),
        (["a", "b", "c"], "a", "a", 0.6, ["a", "b", "c"]),
    ] {
        let mut h = three_tabs("v6c", tabs);
        let (l, w, _) = tab(&h, over);
        let seen = drag_tab(&mut h, one, l + w * part);
        assert_eq!(seen, [want], "{one} over {over} in {tabs:?}");
        assert_eq!(h.state().doc().title(), one, "the dragged tab is the open one");
    }
}

// ------------------------------------------------------------------ 7: Shift and the line numbers

/// First and last selected line, whole lines only. Lines have 9 chars.
fn whole(h: &H) -> (usize, usize) {
    let (s, e) = h.state().doc().selection();
    assert!(s % 9 == 0 && e % 9 == 0 && e > s, "not whole lines: {s}..{e}");
    (s / 9, e / 9 - 1)
}
fn number(h: &H, line: usize) -> egui::Pos2 {
    let a = area(h);
    pos2(a.left() + 10.0, a.top() + (line as f32 + 0.5) * line_h(h))
}

#[test]
fn v7_shift_click_on_a_line_number_downwards() {
    let mut h = open(vec![file("v7a", "a.txt", lines(100))]);
    let p = |h: &H, l| number(h, l);
    let (a, b) = (p(&h, 3), p(&h, 8));
    click(&mut h, a, N);
    assert_eq!(whole(&h), (3, 3), "test setup");
    click(&mut h, b, S);
    assert_eq!(whole(&h), (3, 8));
}

#[test]
fn v7_shift_click_on_a_line_number_upwards() {
    let mut h = open(vec![file("v7b", "a.txt", lines(100))]);
    let (a, b) = (number(&h, 10), number(&h, 5));
    click(&mut h, a, N);
    click(&mut h, b, S);
    assert_eq!(whole(&h), (5, 10));
}

/// Every further Shift+click counts from the first line, on either side of it.
#[test]
fn v7_several_shift_clicks() {
    let mut h = open(vec![file("v7c", "a.txt", lines(100))]);
    let a = number(&h, 10);
    click(&mut h, a, N);
    for (l, want) in [(15, (10, 15)), (12, (10, 12)), (4, (4, 10)), (7, (7, 10)), (14, (10, 14)), (10, (10, 10))] {
        let p = number(&h, l);
        click(&mut h, p, S);
        assert_eq!(whole(&h), want, "Shift+click on line {l}");
    }
}

/// From a cursor in the text, and going on by dragging.
#[test]
fn v7_shift_click_from_the_text_and_dragging_on() {
    let mut h = open(vec![file("v7d", "a.txt", lines(100))]);
    h.state_mut().doc_mut().set_cursor(3 * 9 + 4, false);
    h.run_steps(2);
    let p = number(&h, 8);
    click(&mut h, p, S);
    let (s, e) = h.state().doc().selection();
    assert!((27..=31).contains(&s) && e == 81, "{s}..{e}");

    let (a, b, c) = (number(&h, 3), number(&h, 8), number(&h, 12));
    click(&mut h, a, N);
    h.event(egui::Event::ModifiersChanged(S));
    mouse(&mut h, b, None, S);
    mouse(&mut h, b, Some(true), S);
    mouse(&mut h, c, None, S);
    h.run_steps(2);
    mouse(&mut h, c, Some(false), S);
    assert_eq!(whole(&h), (3, 12));
}

#[test]
fn v7_guard_line_numbers_and_shift_in_the_text() {
    let mut h = open(vec![file("v7e", "a.txt", lines(100))]);
    let p: Vec<_> = (0..20).map(|l| number(&h, l)).collect();
    // One line, dragging both ways, and a click without Shift starts anew.
    click(&mut h, p[6], N);
    assert_eq!(whole(&h), (6, 6));
    for (a, b, want) in [(4, 9, (4, 9)), (9, 4, (4, 9))] {
        drag(&mut h, p[a], p[b], |_| true);
        h.run_steps(2);
        mouse(&mut h, p[b], Some(false), N);
        assert_eq!(whole(&h), want);
    }
    click(&mut h, p[2], N);
    assert_eq!(whole(&h), (2, 2));
    // In the text Shift+click selects to that very place.
    let x = area(&h).left() + 54.0 + 200.0;
    click(&mut h, pos2(x, p[3].y), N);
    let at = h.state().doc().cursor;
    assert_eq!(at, 35, "test setup: the end of the line");
    click(&mut h, pos2(x, p[7].y), S);
    assert_eq!(h.state().doc().selection(), (35, 71));
    click(&mut h, pos2(x, p[1].y), S);
    assert_eq!(h.state().doc().selection(), (17, 35));
}

// ------------------------------------------------------------------ 8: branches of the preprocessor

/// Formats it, checks that only layout changed and that a second run changes
/// nothing, and gives the indentation of the line that starts with `mark`.
fn indent_of(lang: &str, t: &str, mark: &str) -> usize {
    let out = beautify(lang, t).unwrap_or_else(|e| panic!("{t:?}: {e}"));
    let squash = |s: &str| s.split_whitespace().collect::<String>();
    assert_eq!(squash(&out), squash(t));
    assert_eq!(beautify(lang, &out).as_ref(), Ok(&out), "a second run changes it again");
    let l = out.lines().find(|l| l.trim_start().starts_with(mark)).expect("test setup");
    l.len() - l.trim_start().len()
}
const OPEN: &str = "#ifdef __cplusplus\nextern \"C\" {\n#endif\nint f(void);\n";

#[test]
fn v8_the_last_branch_does_not_close_the_block() {
    let t = format!("{OPEN}#ifdef __cplusplus\n}}\n#else\n#define NO_CXX\n#endif\nint g(void) {{\nreturn 1;\n}}\nint z;\n");
    for lang in ["C", "C++"] {
        assert_eq!((indent_of(lang, &t, "int g"), indent_of(lang, &t, "return 1"), indent_of(lang, &t, "int z")), (0, 4, 0), "{lang}");
    }
}

/// As in openssl/base.h: more C++ after the bracket, and nothing much without it.
#[test]
fn v8_with_more_branches_and_code_in_them() {
    let t = format!("{OPEN}#if defined(__cplusplus)\n}}\n#if !defined(NO_CXX)\n#define A 1\n#else\n#define A 2\n#endif\n#elif defined(OTHER)\n#define B\n#else\ntypedef int c;\n#endif\nint z;\n");
    assert_eq!(indent_of("C++", &t, "int z"), 0);
    // A function whose end is in one branch only.
    let t = "int f(int a) {\n#ifdef FAST\nreturn a; }\n#else\n#include \"slow.inc\"\n#endif\nint z;\n";
    assert_eq!(indent_of("C", t, "int z"), 0);
}

/// The other way round, which already works: the first branch lacks the bracket
/// that the last one has.
#[test]
fn v8_guard_other_branches() {
    let t = format!("{OPEN}#ifndef __cplusplus\n#define NO_CXX\n#else\n}}\n#endif\nint z;\n");
    assert_eq!(indent_of("C++", &t, "int z"), 0);
    // Each branch opens the block, or each one closes it.
    let t = "#if A\nint f(int a) {\n#elif B\nint f(long a) {\n#else\nint f(void) {\n#endif\ng();\n#if A\nh(1); }\n#else\nh(2); }\n#endif\nint z;\n";
    assert_eq!((indent_of("C", t, "g()"), indent_of("C", t, "h(2)"), indent_of("C", t, "int z")), (4, 4, 0));
    // An `else` that only one branch has.
    let t = "void f() {\n#ifdef A\nif (a) {\nx();\n} else\n#endif\n{\ny();\n}\nz();\n}\nint z;\n";
    assert_eq!((indent_of("C", t, "y()"), indent_of("C", t, "z()"), indent_of("C", t, "int z")), (8, 4, 0));
    // Every branch goes on from where the first one started.
    let t = "void f() {\nif (a) {\nx();\n#ifdef B\n} else if (b) {\ny();\n#else\n} else {\nw();\n#endif\n}\nz();\n}\nint z;\n";
    for (mark, n) in [("x()", 8), ("y()", 8), ("w()", 8), ("z()", 4), ("int z", 0)] {
        assert_eq!(indent_of("C", t, mark), n, "{mark}");
    }
    // Without #else nothing is known to be wrong: the block stays open.
    let t = "void f() {\n#ifdef A\nif (a) {\n#endif\nx();\n#ifdef A\n}\n#endif\ny();\n}\nint z;\n";
    assert_eq!((indent_of("C", t, "y()"), indent_of("C", t, "int z")), (4, 0));
}

// ------------------------------------------------------------------ 9: commands in the reading view

/// The heading is on the screen, in whichever view there is.
fn visible(h: &H, part: usize) -> bool {
    if h.state().reading() {
        return shown(h).0.contains(&part);
    }
    let d = h.state().doc();
    let l = d.rope.to_string().lines().position(|l| l == format!("## Part {part}")).unwrap();
    (d.scroll_line..d.scroll_line + (area(h).height() / line_h(h)) as usize).contains(&l)
}
fn reader(folder: &str) -> H {
    let mut h = open(vec![file(folder, "a.md", long_md())]);
    h.state_mut().doc_mut().md_reading = true;
    at_rest(&mut h);
    assert!(h.state().reading() && !visible(&h, 150), "test setup");
    h
}

#[test]
fn v9_go_to_line_while_reading() {
    let mut h = reader("v9a");
    let l = long_md().lines().position(|l| l == "## Part 150").unwrap() + 1;
    press(&mut h, C, Key::G);
    h.state_mut().palette.as_mut().expect("test setup").1 = l.to_string();
    h.run_steps(1);
    press(&mut h, N, Key::Enter);
    h.run_steps(5);
    if h.state().reading() {
        at_rest(&mut h);
    }
    assert!(visible(&h, 150), "line {l} is not on the screen");
}

#[test]
fn v9_find_next_and_previous_while_reading() {
    for (folder, m, part) in [("v9b", N, 150), ("v9c", S, 199)] {
        let mut h = reader(folder);
        h.state_mut().search.query.text = format!("Part {part}");
        press(&mut h, m, Key::F3);
        h.run_steps(5);
        if h.state().reading() {
            at_rest(&mut h);
        }
        assert!(visible(&h, part), "the match is not on the screen");
    }
}

#[test]
fn v9_ctrl_and_the_wheel_while_reading() {
    let mut h = reader("v9d");
    let size = h.state().settings.editor.font_size;
    mouse(&mut h, pos2(400.0, 300.0), None, N);
    h.event(egui::Event::ModifiersChanged(C));
    for _ in 0..4 {
        wheel(&mut h, 1.0, C);
        h.run_steps(2);
    }
    h.event(egui::Event::ModifiersChanged(N));
    h.run_steps(3);
    let now = h.state().settings.editor.font_size;
    assert!(now > size, "{size} -> {now}");
    assert!(h.state().reading());
}

#[test]
fn v9_guard_keys_and_wheel_while_reading() {
    let mut h = reader("v9e");
    let size = h.state().settings.editor.font_size;
    press(&mut h, C, Key::Equals);
    assert_eq!(h.state().settings.editor.font_size, size + 1.0);
    press(&mut h, C, Key::Num0);
    assert_eq!(h.state().settings.editor.font_size, 14.0);
    // The wheel alone scrolls and does not zoom.
    mouse(&mut h, pos2(400.0, 300.0), None, N);
    for _ in 0..12 {
        wheel(&mut h, -3.0, N);
        h.run_steps(2);
    }
    at_rest(&mut h);
    assert!(!shown(&h).0.contains(&0) && h.state().settings.editor.font_size == 14.0 && h.state().reading());
    // Nothing found: the page stays as it is, and it is said.
    let before = shown(&h);
    h.state_mut().search.query.text = "no such words".into();
    press(&mut h, N, Key::F3);
    // A long page is searched over several frames, more on a busy computer.
    for _ in 0..300 {
        if said(&h).0.contains("No results") {
            break;
        }
        h.run_steps(1);
    }
    assert!(said(&h).0.contains("No results"));
    if h.state().reading() {
        assert_eq!(shown(&h), before);
    }
    // Replace goes to the plain text, Find stays (approved on 12-22).
    press(&mut h, C, Key::F);
    assert!(h.state().find_open && h.state().reading());
    press(&mut h, C, Key::H);
    assert!(h.state().find_open && !h.state().reading());
}

/// In plain text these work as they are.
#[test]
fn v9_guard_the_same_in_plain_text() {
    let mut h = open(vec![file("v9f", "a.md", long_md())]);
    let size = h.state().settings.editor.font_size;
    h.state_mut().search.query.text = "Part 150".into();
    press(&mut h, N, Key::F3);
    assert!(visible(&h, 150) && !h.state().reading());
    mouse(&mut h, pos2(400.0, 300.0), None, N);
    h.event(egui::Event::ModifiersChanged(C));
    for _ in 0..4 {
        wheel(&mut h, 1.0, C);
        h.run_steps(2);
    }
    h.event(egui::Event::ModifiersChanged(N));
    h.run_steps(2);
    assert!(h.state().settings.editor.font_size > size);
}

// ------------------------------------------------------------------ 10: files that are not there at the start

fn end(mut h: H) {
    h.state_mut().save_session();
    drop(h);
}
fn paths(h: &H) -> Vec<PathBuf> {
    h.state().docs.iter().filter_map(|d| d.path.clone()).collect()
}

/// A drive that is mounted later: its folder is not there at the start.
#[test]
fn v10_the_tab_is_back_when_the_drive_is() {
    let (a, b) = (file("v10a/drive/docs", "a.txt", "text on the drive"), file("v10a", "b.txt", "b"));
    let drive = a.parent().unwrap().parent().unwrap().to_path_buf();
    let away = drive.with_file_name("away");
    end(open(vec![a.clone(), b.clone()]));
    std::fs::rename(&drive, &away).unwrap();
    // Two starts without it.
    end(open(vec![]));
    end(open(vec![]));
    std::fs::rename(&away, &drive).unwrap();
    let mut h = open(vec![]);
    assert!(paths(&h).contains(&a) && paths(&h).contains(&b), "{:?}", paths(&h));
    // And it is the file, to be read and edited.
    h.state_mut().active = paths(&h).iter().position(|p| *p == a).unwrap();
    h.run_steps(3);
    assert_eq!(text(&h), "text on the drive");
    assert!(!h.state().doc().locked() && !h.state().doc().is_dirty());
}

/// Whatever is done about it, it is not kept quiet.
#[test]
fn v10_a_file_that_is_gone_is_mentioned() {
    let (a, b) = (file("v10b", "missing.txt", "a"), file("v10b", "b.txt", "b"));
    end(open(vec![a.clone(), b]));
    std::fs::remove_file(&a).unwrap();
    let h = open(vec![]);
    assert!(paths(&h).contains(&a) || said(&h).0.contains("missing.txt"), "{:?}, {:?}", paths(&h), said(&h));
}

/// Closed is closed: neither a missing file nor one that is back returns.
/// And no file is ever made or changed by all this.
#[test]
fn v10_guard_not_for_ever_and_nothing_is_written() {
    let (a, b) = (file("v10c", "a.txt", "a"), file("v10c", "b.txt", "b"));
    end(open(vec![a.clone(), b.clone()]));
    std::fs::remove_file(&a).unwrap();
    let mut h = open(vec![]);
    assert!(paths(&h).contains(&b));
    if let Some(i) = paths(&h).iter().position(|p| *p == a) {
        h.state_mut().active = i;
        h.run_steps(3);
        // Nothing to lose, so no question; and nothing to save.
        press(&mut h, C, Key::S);
        assert!(!a.exists(), "an empty file was made");
        press(&mut h, C, Key::W);
        assert!(h.state().confirm_close.is_none() && !paths(&h).contains(&a), "it cannot be closed");
    }
    end(h);
    std::fs::write(&a, "back").unwrap();
    let h = open(vec![]);
    assert_eq!(paths(&h), [b]);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), "back");
}

#[test]
fn v10_guard_the_other_tabs_and_unsaved_text() {
    let f: Vec<_> = ["a", "b", "c", "d"].iter().map(|n| file("v10d", &format!("{n}.txt"), n)).collect();
    let mut h = open(f.clone());
    h.state_mut().active = 1;
    h.run_steps(2);
    type_str(&mut h, "unsaved ");
    h.state_mut().active = 2;
    h.run_steps(2);
    end(h);
    std::fs::remove_file(&f[0]).unwrap();
    std::fs::remove_file(&f[1]).unwrap();
    let mut h = open(vec![]);
    assert_eq!(h.state().doc().path.as_ref(), Some(&f[2]), "another tab is shown");
    assert_eq!(text(&h), "c");
    assert!(paths(&h).ends_with(&f[1..]), "{:?}", paths(&h));
    h.state_mut().active = paths(&h).iter().position(|p| *p == f[1]).unwrap();
    h.run_steps(2);
    assert!(text(&h) == "unsaved b" && h.state().doc().is_dirty());
}

/// Not restoring means not restoring.
#[test]
fn v10_guard_without_restoring() {
    let a = file("v10e", "a.txt", "a");
    end(open(vec![a.clone()]));
    std::fs::remove_file(&a).unwrap();
    let (h, _) = with_settings(r#"{"restore_session": false}"#, vec![]);
    assert!(paths(&h).is_empty() && !said(&h).1);
}

// ------------------------------------------------------------------ 11: input methods

fn ime(h: &mut H, e: egui::ImeEvent) {
    h.event(egui::Event::Ime(e));
    h.run_steps(2);
}
fn composing(h: &mut H, t: &str) {
    ime(h, egui::ImeEvent::Preedit { text: t.into(), active_range_chars: None });
}
fn on_screen(h: &H, t: &str) -> usize {
    painted(h).iter().filter(|(p, _)| p.contains(t)).count()
}

#[test]
fn v11_text_being_composed_is_shown() {
    let mut h = open(vec![file("v11a", "a.txt", "abc\n")]);
    composing(&mut h, "한");
    assert!(on_screen(&h, "한") > 0, "it cannot be seen");
    composing(&mut h, "핝");
    assert!(on_screen(&h, "핝") > 0 && on_screen(&h, "한") == 0);
}

/// Some input methods replace what is already there (Korean, on-screen keyboards).
#[test]
fn v11_deleting_around_the_cursor() {
    let mut h = open(vec![file("v11b", "a.txt", "abcdef\n")]);
    h.state_mut().doc_mut().set_cursor(3, false);
    h.run_steps(1);
    ime(&mut h, egui::ImeEvent::DeleteSurrounding { before_chars: 2, after_chars: 1 });
    assert_eq!(text(&h), "aef\n");
    ime(&mut h, egui::ImeEvent::Commit("X".into()));
    assert_eq!(text(&h), "aXef\n");
}

#[test]
fn v11_guard_composing_leaves_no_trace() {
    let mut h = open(vec![file("v11c", "a.txt", "abc\n")]);
    // Given up: nothing changed, nothing to undo.
    composing(&mut h, "ㅎ");
    composing(&mut h, "하");
    composing(&mut h, "");
    assert_eq!((text(&h).as_str(), h.state().doc().is_dirty(), on_screen(&h, "하")), ("abc\n", false, 0));
    // Finished: it is there once, and one undo takes it away.
    composing(&mut h, "하");
    composing(&mut h, "한");
    ime(&mut h, egui::ImeEvent::Commit("한".into()));
    assert_eq!((text(&h).as_str(), on_screen(&h, "한")), ("한abc\n", 1));
    press(&mut h, C, Key::Z);
    assert_eq!(text(&h), "abc\n");
}

// ------------------------------------------------------------------ 12: double and triple clicks (not in the report)

/// Presses and releases `n` times, each in a frame of its own as a hand does,
/// a twentieth of a second apart. Without `up` the button stays down at the end.
fn clicks(h: &mut H, p: egui::Pos2, n: usize, apart: f64, up: bool) {
    // Long after whatever was before.
    let mut t = h.ctx.input(|i| i.time) + 5.0;
    h.input_mut().time = Some(t);
    mouse(h, p, None, N);
    for i in 0..n {
        for down in [true, false] {
            if down || up || i + 1 < n {
                t += apart;
                h.input_mut().time = Some(t);
                mouse(h, p, Some(down), N);
            }
        }
    }
}
/// In the word of the line, or in the second one.
fn word(h: &H, line: usize, second: bool) -> egui::Pos2 {
    number(h, line) + vec2(if second { 130.0 } else { 70.0 }, 0.0)
}
fn pairs() -> String {
    (0..300).map(|i| format!("row_{i:04} next\n")).collect()
}

#[test]
fn v12_a_double_click_selects_the_word() {
    let mut h = open(vec![file("v12a", "a.txt", pairs())]);
    for (l, second, want) in [(4, false, "row_0004"), (6, true, "next")] {
        let p = word(&h, l, second);
        clicks(&mut h, p, 2, 0.05, true);
        assert_eq!(h.state().doc().selected_text(), want);
        h.run_steps(3);
        assert_eq!(h.state().doc().selected_text(), want, "it does not last");
    }
}

#[test]
fn v12_a_triple_click_selects_the_line() {
    let mut h = open(vec![file("v12b", "a.txt", pairs())]);
    let p = word(&h, 4, false);
    clicks(&mut h, p, 3, 0.05, true);
    h.run_steps(3);
    assert_eq!(h.state().doc().selected_text().trim_end(), "row_0004 next");
}

/// Keeping the button down after a double-click selects word by word.
#[test]
fn v12_dragging_after_a_double_click_takes_whole_words() {
    let mut h = open(vec![file("v12c", "a.txt", pairs())]);
    let (p, q) = (word(&h, 4, false), word(&h, 6, true));
    clicks(&mut h, p, 2, 0.05, false);
    mouse(&mut h, q, None, N);
    h.run_steps(2);
    assert_eq!(h.state().doc().selected_text(), "row_0004 next\nrow_0005 next\nrow_0006 next");
    mouse(&mut h, q, Some(false), N);
}

#[test]
fn v12_guard_single_clicks() {
    let mut h = open(vec![file("v12d", "a.txt", pairs())]);
    let p = word(&h, 4, false);
    clicks(&mut h, p, 1, 0.05, true);
    assert!(!h.state().doc().has_selection() && cursor_line(&h) == 4);
    // Two slow ones, and two quick ones in different places.
    clicks(&mut h, p, 2, 0.6, true);
    assert!(!h.state().doc().has_selection(), "{:?}", h.state().doc().selected_text());
    let q = word(&h, 6, true);
    let t = h.ctx.input(|i| i.time);
    for (i, (p, down)) in [(p, true), (p, false), (q, true), (q, false)].into_iter().enumerate() {
        h.input_mut().time = Some(t + 5.0 + i as f64 * 0.05);
        mouse(&mut h, p, Some(down), N);
    }
    assert!(!h.state().doc().has_selection() && cursor_line(&h) == 6);
}
