//! Proofs for round 7, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, S, file, open, run, settle};
use super::ui_tests::{press, text, type_str};
use super::*;
use egui::Event::PointerMoved as Moved;
use egui_kittest::kittest::{NodeT, Queryable};
use std::panic::{AssertUnwindSafe, catch_unwind};

const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

// ------------------------------------------------------------------ helpers

/// Sixty frames a second, as on a screen. `open` has four a second.
fn open60(files: Vec<PathBuf>) -> H {
    // Makes the private folders and waits for the fonts and grammars.
    drop(open(vec![]));
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1000.0, 700.0)).with_step_dt(1.0 / 60.0).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    h.run_steps(5);
    h
}
fn mouse(h: &mut H, p: egui::Pos2, down: Option<bool>) {
    h.event(egui::Event::PointerMoved(p));
    if let Some(pressed) = down {
        h.event(btn(p, pressed));
    }
    h.run_steps(1);
}
fn btn(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: N }
}
/// Presses and releases in frames of their own, `n` times, long after the last click.
fn clicks(h: &mut H, p: egui::Pos2, n: usize) {
    h.run_steps(40);
    mouse(h, p, None);
    for _ in 0..n {
        mouse(h, p, Some(true));
        h.run_steps(2);
        mouse(h, p, Some(false));
    }
    h.run_steps(3);
}
fn click(h: &mut H, p: egui::Pos2) {
    clicks(h, p, 1);
}
/// All of these in one frame, as when they come within 16 ms.
fn frame(h: &mut H, ev: Vec<egui::Event>) {
    h.input_mut().events.extend(ev);
    h.step();
}
fn key(key: Key, pressed: bool, modifiers: Modifiers) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }
}
fn area(h: &H) -> egui::Rect {
    h.ctx.read_response(h.state().editor.id()).expect("test setup: no editor").rect
}
fn sizes(h: &H) -> (f32, f32) {
    let e = &h.state().settings.editor;
    let f = FontId::new(e.font_size, egui::FontFamily::Monospace);
    (h.ctx.fonts_mut(|x| x.glyph_width(&f, 'M')), (e.font_size * e.line_height).round())
}
/// On the screen: line `l`, just right of the left edge of column `c`.
/// For files of less than 1000 lines, not scrolled.
fn at(h: &H, l: usize, c: usize) -> egui::Pos2 {
    let ((w, lh), a) = (sizes(h), area(h));
    pos2(a.left() + 3.0 * w + 28.0 + 4.0 + c as f32 * w + 0.5, a.top() + (l as f32 + 0.5) * lh)
}
/// Line and column of the cursor, from 0.
fn lc(h: &H) -> (usize, usize) {
    let d = h.state().doc();
    let l = d.line_of(d.cursor);
    (l, d.cursor - d.line_start(l))
}
fn selected(h: &H) -> String {
    h.state().doc().selected_text()
}
fn ten(n: usize) -> String {
    (0..n).map(|i| format!("line {i:03} alpha beta gamma\n")).collect()
}
fn show_tab(h: &mut H, p: &std::path::Path) {
    let i = h.state().docs.iter().position(|d| d.path.as_deref() == Some(p)).expect("test setup: no such tab");
    h.state_mut().active = i;
    h.run_steps(3);
}
/// Until it is so, or for five seconds.
fn wait(h: &mut H, done: impl Fn(&H) -> bool) -> bool {
    let t = Instant::now();
    while !done(h) && t.elapsed().as_secs() < 5 {
        settle(h, 20);
    }
    done(h)
}
fn long_md(n: usize) -> String {
    (0..n).map(|i| format!("## Part {i}\n\n{}\n\n- a\n- b\n- c\n\n```\ncode\nmore\n```\n\n", "Some words of text here. ".repeat(3 + (i * 7) % 40))).collect()
}
/// Waits until every height is known and nothing moves any more.
fn at_rest(h: &mut H) {
    let t = Instant::now();
    h.run_steps(3);
    while !h.state().md_preview.settled() && t.elapsed().as_secs() < 8 {
        h.run_steps(3);
    }
    h.run_steps(60);
}
/// Where the headings on the screen are.
fn shown(h: &H) -> Vec<(usize, i32)> {
    let name = |n: &egui_kittest::Node| n.accesskit_node().label().or(n.accesskit_node().value());
    h.query_all_by_label_contains("Part ").filter_map(|n| Some((name(&n)?.strip_prefix("Part ")?.parse().ok()?, n.rect().top() as i32))).filter(|(_, y)| (90..670).contains(y)).collect()
}
/// The first tab, in the reading view, with this heading at the top.
fn reading_at(h: &mut H, part: usize) -> Vec<(usize, i32)> {
    h.state_mut().doc_mut().md_reading = true;
    at_rest(h);
    h.state_mut().md_preview.go_to(&format!("part-{part}"));
    at_rest(h);
    let s = shown(h);
    assert_eq!(s.first().map(|s| s.0), Some(part), "test setup");
    s
}
/// Within a few points: nobody sees that, but it must not add up.
fn close(before: &[(usize, i32)], now: &[(usize, i32)]) -> bool {
    before.iter().zip(now).all(|(a, b)| a.0 == b.0 && (a.1 - b.1).abs() <= 6) && !now.is_empty()
}
/// The last with this name: the bar is drawn after the menus.
fn button(h: &H, label: &str) -> egui::Pos2 {
    h.query_all_by_label(label).last().unwrap_or_else(|| panic!("test setup: no {label}")).rect().center()
}
fn field(h: &H, i: usize) -> egui::Rect {
    h.query_all_by_role(egui::accesskit::Role::TextInput).nth(i).expect("test setup: no such field").rect()
}

// ------------------------------------------------------------------ 1: something happens before the mouse button is up

/// Ends with a word, without a line break.
const TEXT: &str = "one two three\nfour five six\nseven eight nine\nten eleven twelve";
const SHORT: &str = "ab cd";

/// What the mouse does, up to where its button is still down. Places are
/// (line, column).
#[derive(Clone, Copy, Debug)]
enum Hand {
    Click((usize, usize)),
    Drag((usize, usize), (usize, usize)),
    Double((usize, usize)),
    DoubleDrag((usize, usize), (usize, usize)),
    Triple((usize, usize)),
    TripleDrag((usize, usize), (usize, usize)),
    Number(usize),
    Numbers(usize, usize),
}
const CLICK: Hand = Hand::Click((1, 5));
const DRAG: Hand = Hand::Drag((0, 4), (1, 9));
const LAST_WORD: Hand = Hand::Double((3, 14));
const WORD: Hand = Hand::Double((1, 6));
const WORDS: Hand = Hand::DoubleDrag((0, 5), (1, 11));
const LINE: Hand = Hand::Triple((1, 6));
const LINES: Hand = Hand::TripleDrag((2, 2), (1, 4));
const NUMBER: Hand = Hand::Number(1);
const NUMBERS: Hand = Hand::Numbers(1, 2);

fn number(h: &H, l: usize) -> egui::Pos2 {
    pos2(area(h).left() + 8.0, at(h, l, 0).y)
}
/// Does it, and leaves the button down. Returns where the mouse is.
fn hold(h: &mut H, hand: Hand) -> egui::Pos2 {
    let ((from, to), n) = match hand {
        Hand::Click(p) => ((at(h, p.0, p.1), None), 1),
        Hand::Drag(p, q) => ((at(h, p.0, p.1), Some(at(h, q.0, q.1))), 1),
        Hand::Double(p) => ((at(h, p.0, p.1), None), 2),
        Hand::DoubleDrag(p, q) => ((at(h, p.0, p.1), Some(at(h, q.0, q.1))), 2),
        Hand::Triple(p) => ((at(h, p.0, p.1), None), 3),
        Hand::TripleDrag(p, q) => ((at(h, p.0, p.1), Some(at(h, q.0, q.1))), 3),
        Hand::Number(l) => ((number(h, l), None), 1),
        Hand::Numbers(a, b) => ((number(h, a), Some(number(h, b))), 1),
    };
    h.run_steps(30);
    mouse(h, from, None);
    for _ in 1..n {
        mouse(h, from, Some(true));
        h.run_steps(2);
        mouse(h, from, Some(false));
        h.run_steps(2);
    }
    mouse(h, from, Some(true));
    h.run_steps(1);
    if let Some(to) = to {
        for i in 1..=4 {
            mouse(h, from + (to - from) * (i as f32 / 4.0), None);
        }
        h.run_steps(1);
        return to;
    }
    from
}

type Act = (String, Box<dyn Fn(&mut H)>);
fn act(n: impl Into<String>, f: impl Fn(&mut H) + 'static) -> Act {
    (n.into(), Box::new(f))
}
fn events(n: &str, e: Vec<egui::Event>) -> Act {
    act(n, move |h| frame(h, e.clone()))
}
fn txt(s: &str) -> egui::Event {
    egui::Event::Text(s.into())
}

/// Two files, always the same at the start.
struct Two {
    files: Vec<PathBuf>,
    h: Option<H>,
    settings: Option<Settings>,
}
/// Text, anchor and cursor of each tab, and which one is shown.
type Seen = (Vec<(String, usize, usize)>, usize);
impl Two {
    fn new(folder: &str) -> Two {
        Two { files: vec![file(folder, "a.txt", TEXT), file(folder, "b.txt", SHORT)], h: None, settings: None }
    }
    fn start(&mut self) -> &mut H {
        std::fs::write(&self.files[0], TEXT).unwrap();
        std::fs::write(&self.files[1], SHORT).unwrap();
        if self.h.is_none() {
            let h = open60(self.files.clone());
            self.settings.get_or_insert(h.state().settings.clone());
            self.h = Some(h);
        }
        let h = self.h.as_mut().unwrap();
        let a = h.state_mut();
        a.docs = self.files.iter().map(|p| Document::open(p).unwrap()).collect();
        // Something to undo and to do again.
        let d = &mut a.docs[0];
        for t in ["12", "34"] {
            d.set_cursor(0, false);
            d.insert_block(t);
        }
        d.undo();
        a.docs[1].set_cursor(1, false);
        (a.active, a.palette, a.confirm_close, a.find_open, a.replace_open, a.focus_find, a.toast) = (0, None, None, false, false, false, None);
        a.close_pane();
        (a.settings_win, a.menu_key, a.menu_focus) = (None, false, false);
        a.find_files = None;
        a.recording = None;
        a.asks.clear();
        a.close_queue.clear();
        a.closed_stack.clear();
        a.search = SearchState::default();
        a.last_find_query = Default::default();
        a.search.query.text = "i".into();
        a.last_find_query = a.search.query.clone();
        a.settings = self.settings.clone().unwrap();
        a.editor = editor::Editor::new(a.editor.id());
        egui::Popup::close_all(&h.ctx);
        let a = h.state_mut();
        let id = a.editor.id();
        h.ctx.memory_mut(|m| m.request_focus(id));
        h.run_steps(3);
        assert_eq!((h.state().active, text(h)), (0, format!("12{TEXT}")), "test setup");
        h
    }
    /// The hand and the keyboard, in this order or with the button still down
    /// when the key comes. Then two letters more.
    fn play(&mut self, hand: Hand, f: &dyn Fn(&mut H), gap: usize, held: bool) -> Result<(Seen, Seen), String> {
        let h = self.start();
        let r = catch_unwind(AssertUnwindSafe(|| {
            let p = hold(h, hand);
            if held {
                h.run_steps(gap);
                f(h);
                h.run_steps(gap);
                mouse(h, p, Some(false));
            } else {
                mouse(h, p, Some(false));
                h.run_steps(gap);
                f(h);
                h.run_steps(gap);
            }
            h.run_steps(2);
            let one = seen(h);
            for t in ["Y", "Z"] {
                frame(h, vec![txt(t)]);
                h.run_steps(1);
            }
            (one, seen(h))
        }));
        r.map_err(|_| {
            // It may not be used any more.
            let h = self.h.take();
            let _ = catch_unwind(AssertUnwindSafe(|| drop(h)));
            "CRASH".to_string()
        })
    }
}
fn seen(h: &H) -> Seen {
    let a = h.state();
    (a.docs.iter().map(|d| (d.rope.to_string(), d.anchor, d.cursor)).collect(), a.active)
}
/// It makes no difference whether the button is let go shortly before or
/// shortly after: the mouse does not move in between.
fn no_difference(folder: &str, hands: &[Hand], acts: &[Act]) {
    let mut t = Two::new(folder);
    let mut bad = Vec::new();
    for &hand in hands {
        for (name, f) in acts {
            let good = t.play(hand, f, 2, false).unwrap_or_else(|_| panic!("test setup: {hand:?}, {name} crashes without the button"));
            for gap in [0, 2] {
                match t.play(hand, f, gap, true) {
                    Err(e) => bad.push(format!("{hand:?}, {name}, {gap} frames: {e}")),
                    Ok(r) if r != good => bad.push(format!("{hand:?}, {name}, {gap} frames:\n     is {:?}\n should {:?}", r.1, good.1)),
                    _ => {}
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.join("\n"));
}

fn typing() -> Vec<Act> {
    let k = |k: Key, m: Modifiers| events(&format!("{m:?} {k:?}"), vec![key(k, true, m)]);
    vec![
        events("x", vec![txt("x")]),
        act("three letters", |h| {
            for c in ["a", "b", "c"] {
                frame(h, vec![txt(c)]);
                h.run_steps(1);
            }
        }),
        events("paste", vec![egui::Event::Paste("some\nwords".into())]),
        events("cut", vec![egui::Event::Cut]),
        events("an input method", vec![egui::Event::Ime(egui::ImeEvent::Commit("漢字".into()))]),
        k(Key::Enter, N),
        k(Key::Backspace, N),
        k(Key::Backspace, C),
        k(Key::Delete, N),
        k(Key::Tab, N),
    ]
}
#[test]
fn x1_typing_after_a_click() {
    no_difference("x1a", &[CLICK], &typing());
}
#[test]
fn x1_typing_after_a_drag() {
    no_difference("x1b", &[DRAG], &typing());
}
#[test]
fn x1_typing_after_a_double_click() {
    no_difference("x1c", &[LAST_WORD, WORD], &typing());
}
#[test]
fn x1_typing_after_dragging_over_words() {
    no_difference("x1d", &[WORDS], &typing());
}
#[test]
fn x1_typing_after_a_triple_click() {
    no_difference("x1e", &[LINE, LINES], &typing());
}
#[test]
fn x1_typing_after_a_click_on_a_line_number() {
    no_difference("x1f", &[NUMBER, NUMBERS], &typing());
}
#[test]
fn x1_keys_that_move_the_cursor() {
    let mut a: Vec<Act> = Vec::new();
    for (k, m) in [(Key::ArrowLeft, N), (Key::ArrowRight, N), (Key::ArrowDown, N), (Key::End, N), (Key::End, C), (Key::Home, C), (Key::ArrowRight, S), (Key::A, C), (Key::Escape, N), (Key::F3, N)] {
        a.push(events(&format!("{m:?} {k:?}"), vec![key(k, true, m)]));
    }
    a.push(act("going to line 3", |h| {
        frame(h, vec![key(Key::G, true, C)]);
        h.run_steps(1);
        frame(h, vec![txt("3")]);
        frame(h, vec![key(Key::Enter, true, N)]);
        h.run_steps(1);
    }));
    no_difference("x1g", &[CLICK, WORD], &a);
}

/// Every command there is, except those that open a window of the desktop, in
/// parts. Those that search, and those that move the text under the mouse, have
/// tests of their own.
fn all_commands(folder: &str, hand: Hand, part: usize) {
    use Cmd::*;
    const DESKTOP: [Cmd; 8] = [Quit, Open, OpenDir, SaveAs, OpenFolder, FolderPanel, CloseDir, OpenSettings];
    const FIND: [Cmd; 2] = [Find, Replace];
    const VIEW: [Cmd; 7] = [WordWrap, LineNumbers, ZoomIn, ZoomOut, ZoomReset, Toolbar, StatusBar];
    let all = Cmd::ALL.iter().filter(|c| !DESKTOP.contains(c) && !FIND.contains(c) && !VIEW.contains(c));
    let a: Vec<Act> = all.enumerate().filter(|(i, _)| i % 2 == part).map(|(_, &c)| act(c.label(), move |h| run(h, c))).collect();
    no_difference(folder, &[hand], &a);
}
#[test]
fn x1_commands_after_a_click_one() {
    all_commands("x1h", CLICK, 0);
}
#[test]
fn x1_commands_after_a_click_two() {
    all_commands("x1i", CLICK, 1);
}
#[test]
fn x1_commands_after_a_double_click_one() {
    all_commands("x1j", LAST_WORD, 0);
}
#[test]
fn x1_commands_after_a_double_click_two() {
    all_commands("x1k", LAST_WORD, 1);
}

/// Ctrl+F: what is typed after that is searched, and never goes into the text.
#[test]
fn x1_related_find_while_the_button_is_down() {
    let a = [events("Ctrl+F", vec![key(Key::F, true, C)]), events("Ctrl+H", vec![key(Key::H, true, C)])];
    no_difference("x1f1", &[CLICK, WORD], &a);
}
#[test]
fn x1_guard_the_palette_while_the_button_is_down() {
    let a = [events("Ctrl+Shift+P", vec![key(Key::P, true, CS)]), events("Ctrl+G", vec![key(Key::G, true, C)])];
    no_difference("x1f2", &[CLICK, WORD], &a);
}

/// Another tab, by the keys, by another program, or because this one closes.
#[test]
fn x1_another_tab_is_shown() {
    let mut a = vec![
        events("Ctrl+Tab", vec![key(Key::Tab, true, C)]),
        events("Ctrl+W, saved", vec![key(Key::W, true, C)]),
        events("Ctrl+N", vec![key(Key::N, true, C)]),
        act("a tab opened by another program", |h| {
            let p = h.state().docs[1].path.clone().unwrap();
            let ctx = h.ctx.clone();
            h.state_mut().open_paths(vec![p]);
            ctx.request_repaint();
            h.run_steps(1);
        }),
        act("there and back", |h| {
            frame(h, vec![key(Key::Tab, true, C)]);
            frame(h, vec![key(Key::Tab, true, C)]);
        }),
    ];
    // Without edits it closes at once.
    let (name, f) = a.remove(1);
    a.push(act(name, move |h| {
        h.state_mut().docs[0].load_now(None).unwrap();
        h.run_steps(1);
        f(h);
    }));
    no_difference("x1l", &[CLICK, DRAG, LAST_WORD, NUMBERS], &a);
}
/// The file is read again, or the text comes back from a formatter.
#[test]
fn x1_the_text_changes_by_itself() {
    let reload = |t: &'static str| {
        act(format!("reloaded as {t:?}"), move |h| {
            let d = h.state_mut().doc_mut();
            std::fs::write(d.path.clone().unwrap(), t).unwrap();
            let id = d.id;
            h.state_mut().actions.push(Action::ReloadDiscard(id));
            h.run_steps(1);
        })
    };
    let format = |name: &str, new: &'static str, select: bool| {
        act(name, move |h| {
            let d = h.state().doc();
            let done = FormatDone { doc: d.id, revision: d.revision, range: (0, d.len_chars()), select, tool: "test".into(), result: Ok(new.into()) };
            h.state().fmt_tx.send(done).unwrap();
            h.run_steps(1);
        })
    };
    let a = [
        reload(""),
        reload("x"),
        reload("one\n\ntwo three four five six seven eight\n"),
        format("Beautify, shorter", "one two", false),
        format("Beautify, longer", "one\n  two\n  three\nfour\n  five\n  six\nseven eight nine\nten\neleven\ntwelve\n", false),
        format("Beautify, selected", "one\ntwo\nthree", true),
        act("Replace All", |h| {
            let a = h.state_mut();
            a.search.query.text = "e".into();
            a.search.replace = String::new();
            search::replace_all(&mut a.search, &mut a.docs[0]);
            h.run_steps(1);
        }),
    ];
    no_difference("x1m", &[CLICK, DRAG, LAST_WORD, LINE, NUMBERS], &a);
}
/// The same as it really happens: another program writes the file.
#[test]
fn x1_a_file_that_became_shorter_on_disk() {
    let p = file("x1n", "a.txt", TEXT);
    let mut h = open60(vec![p.clone()]);
    let at = hold(&mut h, LAST_WORD);
    std::fs::write(&p, "ab").unwrap();
    assert!(wait(&mut h, |h| text(h) == "ab"), "test setup: not reloaded");
    h.run_steps(2);
    mouse(&mut h, at, Some(false));
    type_str(&mut h, "x");
    assert_eq!(text(&h), "abx");
}

/// The steps of the report, one by one.
#[test]
fn x1_the_last_word_of_a_file() {
    for (n, e, want) in [("a", txt("x"), "one two xy"), ("b", key(Key::Delete, true, N), "one two y")] {
        let mut h = open60(vec![file("x1o", &format!("{n}.txt"), "one two three")]);
        let p = hold(&mut h, Hand::Double((0, 10)));
        assert_eq!(selected(&h), "three", "test setup");
        frame(&mut h, vec![e]);
        h.run_steps(3);
        mouse(&mut h, p, Some(false));
        frame(&mut h, vec![txt("y")]);
        assert_eq!(text(&h), want);
    }
}
#[test]
fn x1_a_letter_before_and_one_after() {
    // The frame in which the button goes up: with, before or after the letter.
    let mut bad = Vec::new();
    for order in 0..4 {
        let mut h = open60(vec![file("x1p", &format!("{order}.txt"), "one two three\n")]);
        h.run_steps(40);
        let p = at(&h, 0, 4);
        mouse(&mut h, p, None);
        mouse(&mut h, p, Some(true));
        match order {
            0 => frame(&mut h, vec![txt("a"), btn(p, false)]),
            1 => frame(&mut h, vec![btn(p, false), txt("a")]),
            2 => {
                frame(&mut h, vec![txt("a")]);
                frame(&mut h, vec![btn(p, false)]);
            }
            _ => {
                // The hand trembles.
                let q = p + vec2(1.0, 1.0);
                frame(&mut h, vec![txt("a"), Moved(q)]);
                frame(&mut h, vec![Moved(p)]);
                frame(&mut h, vec![btn(p, false)]);
            }
        }
        frame(&mut h, vec![txt("b")]);
        h.run_steps(2);
        if text(&h) != "one abtwo three\n" {
            bad.push(format!("{order}: {:?}", text(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// Ctrl+E with the button down. It goes up over the page, and the mouse is
/// somewhere else when the text is shown again.
#[test]
fn x1_the_reading_view_while_the_button_is_down() {
    let mut bad = Vec::new();
    for hand in [CLICK, DRAG, WORD, NUMBER] {
        for up_there in [true, false] {
            let mut h = open60(vec![file("x1q", "a.md", ten(10))]);
            let p = hold(&mut h, hand);
            let before = h.state().doc().selection();
            press(&mut h, C, Key::E);
            assert!(h.state().reading(), "test setup");
            if up_there {
                mouse(&mut h, p, Some(false));
            }
            h.run_steps(20);
            let q = pos2(600.0, 400.0);
            if up_there {
                mouse(&mut h, q, None);
            }
            press(&mut h, C, Key::E);
            assert!(!h.state().reading(), "test setup");
            h.run_steps(3);
            if !up_there {
                mouse(&mut h, p, Some(false));
            }
            mouse(&mut h, q, None);
            h.run_steps(3);
            if h.state().doc().selection() != before {
                bad.push(format!("{hand:?}, up over the page {up_there}: {before:?} became {:?}", h.state().doc().selection()));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

/// The text moves under a mouse that stands still: nothing is selected by that.
#[test]
fn x1_related_the_text_moves_under_the_mouse() {
    use Cmd::*;
    let mut a: Vec<Act> = [WordWrap, LineNumbers, ZoomIn, ZoomOut, Toolbar, StatusBar].into_iter().map(|c| act(c.label(), move |h| run(h, c))).collect();
    a.push(act("the line about a changed file", |h| {
        h.state_mut().doc_mut().disk_changed = Some(DiskChange::Modified);
        h.run_steps(1);
    }));
    no_difference("x1r", &[CLICK, WORD], &a);
}

/// What does not touch the text or the cursor does not end the selecting.
#[test]
fn x1_guard_selecting_goes_on() {
    let (a, b, c) = ((0, 4), (1, 9), (2, 5));
    let steps: Vec<Act> = vec![
        act("nothing", |h| h.run_steps(60)),
        events("Ctrl+C", vec![egui::Event::Copy]),
        act("Shift, Ctrl and Alt", |h| {
            for m in [S, C, Modifiers::ALT, N] {
                frame(h, vec![egui::Event::ModifiersChanged(m)]);
            }
        }),
        act("an unknown key", |h| press(h, N, Key::F9)),
        events("Ctrl+S", vec![key(Key::S, true, C)]),
        act("another tab changes", |h| {
            h.state_mut().docs[1].type_text("more");
            h.run_steps(2);
        }),
        act("a message", |h| {
            h.state_mut().toast("hello", false);
            h.run_steps(2);
        }),
        act("the mouse leaves the window", |h| {
            frame(h, vec![egui::Event::PointerGone]);
            h.run_steps(2);
        }),
    ];
    let mut t = Two::new("x1s");
    for (name, f) in &steps {
        // From the third letter of `12one`: two more letters in line 0.
        for (hand, want) in [
            (Hand::Drag(a, b), "e two three\nfour five six\nseven"),
            (Hand::DoubleDrag(a, b), "12one two three\nfour five six\nseven"),
            (Hand::TripleDrag(a, b), "12one two three\nfour five six\nseven eight nine\n"),
            (Hand::Numbers(0, 1), "12one two three\nfour five six\nseven eight nine\n"),
        ] {
            let h = t.start();
            hold(h, hand);
            f(h);
            let q = if matches!(hand, Hand::Numbers(..)) { number(h, 2) } else { at(h, c.0, c.1) };
            mouse(h, q, None);
            mouse(h, q, Some(false));
            h.run_steps(2);
            assert_eq!(selected(h), want, "{hand:?}, {name}");
            // And over with the button.
            let q = at(h, 3, 3);
            mouse(h, q, None);
            h.run_steps(2);
            assert_eq!(selected(h), want, "{hand:?}, {name}, after the button");
        }
    }
}
/// After such a mix-up the next click and the next drag are as always.
#[test]
fn x1_guard_the_next_time() {
    let mut t = Two::new("x1t");
    for hand in [CLICK, WORD, LINE, NUMBER] {
        let h = t.start();
        let p = hold(h, hand);
        frame(h, vec![txt("x")]);
        frame(h, vec![txt("y")]);
        mouse(h, p, Some(false));
        h.state_mut().docs[0].load_now(None).unwrap();
        h.run_steps(40);
        let p = hold(h, Hand::Drag((0, 4), (1, 4)));
        mouse(h, p, Some(false));
        h.run_steps(2);
        assert_eq!(selected(h), "two three\nfour", "{hand:?}");
        let p = at(h, 2, 6);
        click(h, p);
        type_str(h, "!");
        assert_eq!(text(h), TEXT.replace("eight", "!eight"), "{hand:?}");
    }
}
/// Up and down, by letters, words and lines, and with Shift.
#[test]
fn x1_guard_selecting_with_the_mouse() {
    let mut h = open60(vec![file("x1u", "a.txt", "one two three\nfour (five) six\n\n\tséven 漢字 👍🏽 nine\n")]);
    for (hand, want, back) in [
        (Hand::Drag((0, 4), (1, 4)), "two three\nfour", false),
        (Hand::Drag((1, 4), (0, 4)), "two three\nfour", true),
        (Hand::Double((0, 5)), "two", false),
        (Hand::DoubleDrag((0, 5), (1, 7)), "two three\nfour (five", false),
        (Hand::DoubleDrag((1, 7), (0, 5)), "two three\nfour (five", true),
        (Hand::Triple((1, 3)), "four (five) six\n", false),
        (Hand::TripleDrag((0, 3), (2, 0)), "one two three\nfour (five) six\n\n", false),
        (Hand::TripleDrag((2, 0), (0, 3)), "one two three\nfour (five) six\n\n", true),
        (Hand::Number(0), "one two three\n", false),
        (Hand::Numbers(2, 1), "four (five) six\n\n", true),
        (Hand::Numbers(0, 3), "one two three\nfour (five) six\n\n\tséven 漢字 👍🏽 nine\n", false),
        (Hand::Drag((3, 4), (3, 6)), "sé", false),
        (Hand::Double((3, 5)), "séven", false),
    ] {
        let p = hold(&mut h, hand);
        let held = selected(&h);
        mouse(&mut h, p, Some(false));
        h.run_steps(5);
        assert_eq!((held.as_str(), selected(&h).as_str()), (want, want), "{hand:?}");
        let d = h.state().doc();
        assert_eq!(d.cursor < d.anchor, back, "{hand:?}: which end");
    }
    // Shift and a click, and on from there with the button down.
    let (p, q, r) = (at(&h, 0, 4), at(&h, 1, 4), at(&h, 1, 6));
    click(&mut h, p);
    h.run_steps(40);
    frame(&mut h, vec![egui::Event::ModifiersChanged(S), Moved(q)]);
    let b = |pos, pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: S };
    frame(&mut h, vec![b(q, true)]);
    h.run_steps(2);
    assert_eq!(selected(&h), "two three\nfour");
    mouse(&mut h, r, None);
    frame(&mut h, vec![b(r, false)]);
    frame(&mut h, vec![egui::Event::ModifiersChanged(N)]);
    assert_eq!(selected(&h), "two three\nfour (");
    // Forward and back again to where it began: nothing is selected.
    let p = hold(&mut h, Hand::Drag((0, 4), (1, 4)));
    let q = at(&h, 0, 4);
    mouse(&mut h, q, None);
    mouse(&mut h, q, Some(false));
    assert_eq!((selected(&h).as_str(), lc(&h)), ("", (0, 4)), "from {p:?}");
}
fn wheel(h: &mut H, lines: f32) {
    h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, lines), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
    h.run_steps(30);
}
/// At the edges and with the wheel the selection goes on by itself.
#[test]
fn x1_guard_scrolling_while_selecting() {
    let long = ten(300).replace("line 150 alpha", &format!("line 150 {}alpha", "wide ".repeat(100)));
    let mut h = open60(vec![file("x1v", "a.txt", long)]);
    let a = area(&h);
    for hand in [Hand::Click((5, 5)), Hand::Double((5, 6)), Hand::Triple((5, 5)), Hand::Number(5)] {
        h.state_mut().doc_mut().scroll_line = 0;
        h.run_steps(2);
        let p = hold(&mut h, hand);
        let start = h.state().doc().selection().0;
        // Below the text, and the mouse stands still there.
        mouse(&mut h, pos2(p.x, a.bottom() + 5.0), None);
        h.run_steps(60);
        let d = h.state().doc();
        let (one, top) = (d.cursor, d.scroll_line);
        assert!(top > 15 && d.line_of(one) > 40, "{hand:?}: did not scroll: at {top}");
        h.run_steps(20);
        assert!(h.state().doc().cursor > one, "{hand:?}: stopped");
        assert_eq!(h.state().doc().selection().0, start, "{hand:?}");
        // And up again, beyond where it began.
        mouse(&mut h, pos2(p.x, a.top() - 5.0), None);
        h.run_steps(200);
        let d = h.state().doc();
        assert_eq!((d.scroll_line, d.line_of(d.cursor)), (0, 0), "{hand:?}: not back at the top");
        mouse(&mut h, p, None);
        // The wheel, without moving the mouse.
        let l = lc(&h).0;
        wheel(&mut h, -5.0);
        let d = h.state().doc();
        assert!(d.scroll_line > 3 && d.line_of(d.cursor) >= l + d.scroll_line - 1, "{hand:?}: the wheel: {} at {:?} from {l}", d.scroll_line, lc(&h));
        assert_eq!(d.selection().0, start, "{hand:?}");
        let was = d.selection();
        mouse(&mut h, p, Some(false));
        wheel(&mut h, -5.0);
        assert_eq!(h.state().doc().selection(), was, "{hand:?}: goes on without the button");
    }
    // To the right in a wide line.
    h.state_mut().doc_mut().scroll_line = 140;
    h.run_steps(2);
    let p = pos2(at(&h, 0, 5).x, at(&h, 10, 5).y);
    h.run_steps(40);
    mouse(&mut h, p, None);
    mouse(&mut h, p, Some(true));
    mouse(&mut h, pos2(a.right() - 2.0, p.y), None);
    h.run_steps(60);
    let d = h.state().doc();
    assert!(d.scroll_x > 100.0 && d.selected_text().chars().count() > 130, "did not scroll sideways: {}", d.scroll_x);
    mouse(&mut h, p, Some(false));
}

// Where else something is remembered while the button is down.

/// The thumb of a scroll bar is held, and another file is shown.
#[test]
fn x1_related_the_scroll_bar_and_another_tab() {
    let wide = |n| (0..n).map(|i| format!("line {i} {}\n", "wide ".repeat(60))).collect::<String>();
    let mut h = open60(vec![file("x1w", "a.txt", wide(300)), file("x1w", "b.txt", wide(300))]);
    let (pa, pb) = (h.state().docs[0].path.clone().unwrap(), h.state().docs[1].path.clone().unwrap());
    show_tab(&mut h, &pb);
    show_tab(&mut h, &pa);
    let a = area(&h);
    let mut bad = Vec::new();
    for (what, from, to) in [
        ("down", pos2(a.right() - 6.0, a.top() + 10.0), pos2(a.right() - 6.0, a.center().y)),
        ("right", pos2(a.left() + 80.0, a.bottom() - 5.0), pos2(a.center().x, a.bottom() - 5.0)),
    ] {
        show_tab(&mut h, &pa);
        mouse(&mut h, from, None);
        mouse(&mut h, from, Some(true));
        for i in 1..=5 {
            mouse(&mut h, from + (to - from) * (i as f32 / 5.0), None);
        }
        let d = h.state().doc();
        assert!(if what == "down" { d.scroll_line > 50 } else { d.scroll_x > 50.0 }, "test setup: {what} not scrolled");
        frame(&mut h, vec![key(Key::Tab, true, C)]);
        h.run_steps(5);
        mouse(&mut h, to, Some(false));
        h.run_steps(3);
        let d = h.state().doc();
        assert_eq!(d.path.as_ref(), Some(&pb), "test setup");
        if (d.scroll_line, d.scroll_x) != (0, 0.0) {
            bad.push(format!("{what}: the other file went to line {}, {} to the right", d.scroll_line, d.scroll_x));
        }
        let d = h.state_mut().doc_mut();
        (d.scroll_line, d.scroll_x) = (0, 0.0);
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn x1_guard_the_scroll_bar() {
    let mut h = open60(vec![file("x1x", "a.txt", ten(300))]);
    let a = area(&h);
    let (from, mid) = (pos2(a.right() - 6.0, a.top() + 10.0), pos2(a.right() - 6.0, a.center().y));
    mouse(&mut h, from, None);
    mouse(&mut h, from, Some(true));
    let mut last = 0;
    for i in 1..=10 {
        mouse(&mut h, from + (mid - from) * (i as f32 / 10.0), None);
        // Copying in between changes nothing.
        if i == 5 {
            frame(&mut h, vec![egui::Event::Copy]);
        }
        let l = h.state().doc().scroll_line;
        assert!(l >= last, "went back from {last} to {l}");
        last = l;
    }
    assert!((100..200).contains(&last), "in the middle: {last}");
    mouse(&mut h, mid, Some(false));
    mouse(&mut h, from, None);
    h.run_steps(3);
    assert_eq!(h.state().doc().scroll_line, last, "goes on without the button");
    // A click beside the thumb goes there.
    h.run_steps(30);
    let end = pos2(a.right() - 6.0, a.bottom() - 3.0);
    click(&mut h, end);
    assert!(h.state().doc().scroll_line > 250, "{}", h.state().doc().scroll_line);
    assert_eq!(h.state().doc().selection(), (0, 0));
}

fn names(h: &H) -> String {
    h.state().docs.iter().map(|d| d.title().trim_end_matches(".txt").to_string()).collect::<Vec<_>>().join(" ")
}
/// The middle of each tab.
fn tabs(h: &H) -> Vec<egui::Pos2> {
    let y = area(h).top() - 15.0;
    let font = FontId::proportional(13.0);
    let mut x = 6.0;
    let w = |t: String| (h.ctx.fonts_mut(|f| f.layout_no_wrap(t, font.clone(), Color32::WHITE)).size().x + 52.0).clamp(90.0, 260.0);
    h.state()
        .docs
        .iter()
        .map(|d| {
            let w = w(d.title());
            let p = pos2(x + w / 2.0 - 10.0, y);
            x += w + 2.0;
            p
        })
        .collect()
}
fn five(folder: &str) -> H {
    let h = open60(["a", "b", "c", "d", "e"].map(|n| file(folder, &format!("{n}.txt"), n)).to_vec());
    assert_eq!(names(&h), "a b c d e", "test setup");
    h
}
/// Takes a tab by the mouse and moves it by some points.
fn take(h: &mut H, i: usize) -> egui::Pos2 {
    let p = tabs(h)[i];
    h.run_steps(40);
    mouse(h, p, None);
    mouse(h, p, Some(true));
    for k in 1..=5 {
        mouse(h, p + vec2(3.0 * k as f32, 0.0), None);
    }
    assert_eq!(h.state().active, i, "test setup: the tab was not taken");
    p
}
/// The tab that is held is closed, or one before it: none of the others is
/// moved in its place.
#[test]
fn x1_related_a_held_tab_is_closed() {
    let mut bad = Vec::new();
    let mut h = five("x1y");
    take(&mut h, 1);
    press(&mut h, C, Key::W);
    assert_eq!(names(&h), "a c d e", "test setup");
    let to = tabs(&h)[3];
    mouse(&mut h, to + vec2(30.0, 0.0), None);
    h.run_steps(3);
    mouse(&mut h, to, Some(false));
    if names(&h) != "a c d e" {
        bad.push(format!("closed with Ctrl+W: {}", names(&h)));
    }
    let mut h = five("x1y");
    take(&mut h, 2);
    h.state_mut().close_now(0);
    h.run_steps(2);
    assert_eq!(h.state().docs.len(), 4, "test setup");
    let to = tabs(&h)[3];
    mouse(&mut h, to + vec2(30.0, 0.0), None);
    h.run_steps(3);
    mouse(&mut h, to, Some(false));
    // `c` goes with the mouse, or stays.
    if names(&h).replace("c ", "").replace(" c", "") != "b d e" {
        bad.push(format!("the first one closed: {}", names(&h)));
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn x1_guard_moving_tabs() {
    let mut h = five("x1z");
    take(&mut h, 1);
    // A key that shows another tab does not let go of it.
    let to = tabs(&h)[3];
    for i in 1..=20 {
        mouse(&mut h, pos2(140.0 + (to.x + 30.0 - 140.0) * i as f32 / 20.0, to.y), None);
    }
    h.run_steps(2);
    mouse(&mut h, to, Some(false));
    assert_eq!((names(&h).as_str(), h.state().active), ("a c d b e", 3));
    let from = tabs(&h);
    take(&mut h, 3);
    mouse(&mut h, from[0] - vec2(20.0, 0.0), None);
    h.run_steps(3);
    mouse(&mut h, from[0], Some(false));
    assert_eq!((names(&h).as_str(), h.state().active), ("b a c d e", 0));
    // Without the button nothing moves.
    mouse(&mut h, from[4], None);
    h.run_steps(3);
    assert_eq!(names(&h), "b a c d e");
}
/// The button is down on one page and another one is shown: it is where it was.
#[test]
fn x1_related_a_page_shown_while_the_button_is_down() {
    let mut bad = Vec::new();
    for (n, over) in [("on the page", true), ("on the text, after a click on the page", false)] {
        let mut h = open60(vec![file("x1z1", "a.md", long_md(150)), file("x1z1", "b.md", "# Other\n\ntext\n")]);
        h.state_mut().active = 0;
        let before = reading_at(&mut h, 100);
        h.state_mut().docs[1].md_reading = true;
        let p = pos2(500.0, 500.0);
        click(&mut h, p);
        at_rest(&mut h);
        h.state_mut().active = 1;
        h.run_steps(10);
        if !over {
            press(&mut h, C, Key::E);
            assert!(!h.state().reading(), "test setup");
        }
        h.run_steps(40);
        mouse(&mut h, p, Some(true));
        h.run_steps(2);
        press(&mut h, C, Key::Tab);
        assert_eq!(h.state().active, 0, "test setup");
        at_rest(&mut h);
        mouse(&mut h, p, Some(false));
        at_rest(&mut h);
        let now = shown(&h);
        if !close(&before, &now) {
            bad.push(format!("pressed {n}: before {before:?}, now {now:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

// ------------------------------------------------------------------ 2: menus over the find bar

fn sized60(files: Vec<PathBuf>, w: f32, hgt: f32) -> H {
    drop(open(vec![]));
    let mut h = egui_kittest::Harness::builder().with_size(vec2(w, hgt)).with_step_dt(1.0 / 60.0).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    h.run_steps(5);
    h
}
/// Who has the keyboard.
fn keyboard(h: &H) -> &'static str {
    match h.ctx.memory(|m| m.focused()) {
        None => "nothing",
        Some(f) if f == h.state().editor.id() => "text",
        Some(f) if f == egui::Id::unique(FIND_FIELD) => "find",
        Some(f) if f == egui::Id::unique(REPLACE_FIELD) => "replace",
        Some(f) if f == egui::Id::unique(PALETTE_FIELD) => "palette",
        Some(_) => "other",
    }
}
fn bar(h: &H) -> egui::Rect {
    h.ctx.memory(|m| m.area_rect(egui::Id::unique("find-bar"))).expect("test setup: no find bar")
}
/// A click with time to look, with either button.
fn tap(h: &mut H, p: egui::Pos2, button: egui::PointerButton) {
    h.run_steps(30);
    mouse(h, p, None);
    h.run_steps(3);
    for pressed in [true, false] {
        frame(h, vec![egui::Event::PointerButton { pos: p, button, pressed, modifiers: N }]);
        h.run_steps(4);
    }
}
const LEFT: egui::PointerButton = egui::PointerButton::Primary;
const RIGHT: egui::PointerButton = egui::PointerButton::Secondary;
const FOO: &str = "foo one\nfoo two\nfoo three\n";
/// The bar is open with `foo`, and the user went on in the text.
fn writing(folder: &str, files: usize, w: f32, hgt: f32, k: Key) -> H {
    let mut h = sized60((0..files).map(|i| file(folder, &format!("some longer name {i}.txt"), FOO)).collect(), w, hgt);
    press(&mut h, C, k);
    type_str(&mut h, "foo");
    let p = at(&h, 2, 3);
    click(&mut h, p);
    press(&mut h, C, Key::End);
    assert_eq!((keyboard(&h), h.state().find_open, h.state().search.query.text.as_str()), ("text", true, "foo"), "test setup");
    h
}
/// Fonts differ: elsewhere it may not lie over the bar.
fn over(h: &H, p: egui::Pos2) -> bool {
    let is = bar(h).shrink(3.0).contains(p);
    if !is {
        println!("SKIPPED: {p:?} is not over the bar {:?}", bar(h));
    }
    is
}
fn goes_on_writing(h: &mut H, why: &str) {
    h.run_steps(3);
    type_str(h, "x");
    let s = &h.state().search;
    assert_eq!((s.query.text.as_str(), s.replace.as_str(), text(h).as_str()), ("foo", "", &*format!("{FOO}x")), "{why}: is find, replace, text");
}
#[test]
fn x2_a_submenu_over_the_bar() {
    let mut h = writing("x2a", 1, 1000.0, 700.0, Key::F);
    let p = button(&h, "Language");
    tap(&mut h, p, LEFT);
    let p = button(&h, "J");
    mouse(&mut h, p, None);
    h.run_steps(20);
    let p = button(&h, "JavaScript");
    if over(&h, p) {
        tap(&mut h, p, LEFT);
        assert_eq!(h.state().doc().hl.syntax.as_deref(), Some("JavaScript"), "test setup");
        goes_on_writing(&mut h, "JavaScript");
    }
}
#[test]
fn x2_a_menu_over_the_bar() {
    let mut h = writing("x2b", 1, 620.0, 500.0, Key::H);
    let was = h.state().settings.editor.clone();
    let p = button(&h, "View");
    tap(&mut h, p, LEFT);
    let all = ["Whitespace", "Line Numbers", "Indent Guides", "Word Wrap"];
    let p = all.iter().flat_map(|l| h.query_all_by_label_contains(l)).map(|n| n.rect().center()).find(|p| bar(&h).shrink(3.0).contains(*p));
    let Some(p) = p else { return println!("SKIPPED: nothing over the bar") };
    tap(&mut h, p, LEFT);
    let now = &h.state().settings.editor;
    let same = |f: fn(&editor::EditorConfig) -> bool| f(now) == f(&was);
    assert!(!(same(|c| c.word_wrap) && same(|c| c.line_numbers) && same(|c| c.indent_guides) && same(|c| c.show_whitespace)), "test setup: nothing chosen");
    goes_on_writing(&mut h, "the View menu");
}
#[test]
fn x2_the_menu_of_a_tab_over_the_bar() {
    let mut h = writing("x2c", 5, 1000.0, 700.0, Key::H);
    // There is none to the right of the last one: nothing is closed.
    let p = tabs(&h)[4];
    tap(&mut h, p, RIGHT);
    let p = button(&h, "Close Tabs to the Right");
    if over(&h, p) {
        tap(&mut h, p, LEFT);
        assert!(!egui::Popup::is_any_open(&h.ctx), "test setup");
        assert_eq!(h.state().docs.len(), 5, "test setup");
        goes_on_writing(&mut h, "the menu of a tab");
    }
}
/// A click in a dialog, beside its buttons: Enter still saves, and no letter
/// goes into the bar behind it.
#[test]
fn x2_guard_a_dialog_over_the_bar() {
    for e in ["q", "Enter"] {
        let mut h = writing("x2d", 1, 620.0, 330.0, Key::H);
        type_str(&mut h, "x");
        press(&mut h, C, Key::W);
        assert!(h.state().confirm_close.is_some(), "test setup");
        let p = h.query_all_by_label_contains("Save changes to").last().unwrap().rect().center();
        if !over(&h, p) {
            return;
        }
        tap(&mut h, p, LEFT);
        assert!(h.state().confirm_close.is_some(), "test setup");
        if e == "q" {
            type_str(&mut h, "q");
            let s = &h.state().search;
            assert_eq!((s.query.text.as_str(), s.replace.as_str()), ("foo", ""), "a letter goes into the bar behind the dialog");
            press(&mut h, N, Key::Escape);
            assert!(h.state().confirm_close.is_none(), "Escape");
            goes_on_writing_after(&mut h);
        } else {
            press(&mut h, N, Key::Enter);
            assert!(h.state().confirm_close.is_none(), "Enter does not save");
        }
    }
}
fn goes_on_writing_after(h: &mut H) {
    h.run_steps(3);
    type_str(h, "y");
    assert_eq!((h.state().search.query.text.as_str(), text(h).as_str()), ("foo", &*format!("{FOO}xy")), "after the dialog");
}
#[test]
fn x2_guard_the_palette_over_the_bar() {
    let mut h = writing("x2e", 1, 1000.0, 700.0, Key::F);
    press(&mut h, CS, Key::G);
    h.run_steps(5);
    let r = h.ctx.memory(|m| m.area_rect(egui::Id::unique("palette"))).unwrap();
    let both = r.shrink(12.0).intersect(bar(&h).shrink(3.0));
    if !both.is_positive() {
        return println!("SKIPPED: the palette is not over the bar");
    }
    // The field of the palette, or the list below it.
    let p = both.center();
    tap(&mut h, p, LEFT);
    if h.state().palette.is_some() {
        type_str(&mut h, "z");
        assert_eq!(h.state().palette.as_ref().map(|p| p.1.as_str()), Some("z"));
        press(&mut h, N, Key::Escape);
    }
    goes_on_writing(&mut h, "the palette");
}
/// Items beside the bar, and what the bar itself does.
#[test]
fn x2_guard_the_bar_and_the_text() {
    let mut h = writing("x2f", 1, 1000.0, 700.0, Key::H);
    let p = button(&h, "View");
    tap(&mut h, p, LEFT);
    let p = h.query_all_by_label_contains("Indent Guides").last().unwrap().rect().center();
    assert!(!bar(&h).contains(p), "test setup");
    tap(&mut h, p, LEFT);
    goes_on_writing(&mut h, "beside the bar");
    // From the text into the bar: a check box, the count, the empty part.
    for what in ["Aa", "count", "edge"] {
        let mut h = writing("x2f", 1, 1000.0, 700.0, Key::H);
        let p = match what {
            "Aa" => button(&h, "Match case"),
            "count" => h.query_all_by_label_contains("/3").last().unwrap().rect().center(),
            _ => field(&h, 1).left_center() - vec2(14.0, 0.0),
        };
        assert!(bar(&h).contains(p), "test setup: {what}");
        // Long enough for its tooltip.
        mouse(&mut h, p, None);
        h.run_steps(60);
        tap(&mut h, p, LEFT);
        assert_eq!(keyboard(&h), "find", "{what}");
        type_str(&mut h, "o");
        assert!(h.state().search.query.text.len() == 4 && text(&h) == FOO, "{what}: {:?}", h.state().search.query.text);
    }
    // Selecting in the text, let go over the bar: it stays with the text.
    let mut h = writing("x2g", 1, 1000.0, 700.0, Key::H);
    let (p, q) = (at(&h, 0, 0), bar(&h).center());
    h.run_steps(40);
    mouse(&mut h, p, None);
    mouse(&mut h, p, Some(true));
    for i in 1..=5 {
        mouse(&mut h, p + (q - p) * (i as f32 / 5.0), None);
    }
    mouse(&mut h, q, Some(false));
    h.run_steps(3);
    assert_eq!(keyboard(&h), "text");
    assert!(h.state().doc().has_selection());
}

// ------------------------------------------------------------------ 3: the place in the reading view when the text above changes

/// Reads at part 30, then `change` happens to the text, by another program,
/// by hand in the plain text, or while another tab is shown.
fn stays(folder: &str, old: &str, new: &str, ways: &[&str]) -> Vec<String> {
    let mut bad = Vec::new();
    for way in ways {
        let p = file(folder, &format!("{}.md", way.replace(' ', "-")), old);
        let mut h = open60(vec![p.clone(), file(folder, "z.md", "# Other\n\ntext\n")]);
        h.state_mut().active = 0;
        let before = reading_at(&mut h, 30);
        let reload = |h: &mut H| h.state_mut().docs[0].load_now(None).unwrap();
        match *way {
            "by a program" => {
                std::fs::write(&p, new).unwrap();
                reload(&mut h);
            }
            "by hand" => {
                press(&mut h, C, Key::E);
                assert!(!h.state().reading(), "test setup");
                let d = h.state_mut().doc_mut();
                d.select(0, d.len_chars());
                d.insert_block(new);
                h.run_steps(3);
                // The page goes where the text was scrolled to: not part of this.
                let d = h.state_mut().doc_mut();
                (d.scroll_line, d.scroll_row) = d.md_from.unwrap();
                press(&mut h, C, Key::E);
            }
            _ => {
                h.state_mut().docs[1].md_reading = true;
                h.state_mut().active = 1;
                h.run_steps(20);
                std::fs::write(&p, new).unwrap();
                reload(&mut h);
                h.run_steps(5);
                h.state_mut().active = 0;
            }
        }
        at_rest(&mut h);
        assert_eq!(text(&h), new, "test setup");
        let now = shown(&h);
        if !close(&before, &now) {
            bad.push(format!("{way}: before {before:?}, now {now:?}"));
        }
    }
    bad
}
const WAYS: [&str; 2] = ["by a program", "by hand"];
const BEHIND: &str = "behind another tab";
fn above() -> String {
    "New words.\n\n".repeat(8)
}
#[test]
fn x3_a_task_list_below() {
    let t = long_md(60) + "\n- [ ] task\n";
    let bad = stays("x3a", &t, &(above() + &t), &WAYS);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Tasks everywhere, as in a list of things to do; and lines taken away.
#[test]
fn x3_tasks_in_every_part() {
    let t: String = (0..60).map(|i| format!("## Part {i}\n\nSome words {i}.\n\n- [ ] one {i}\n- [x] two {i}\n\n")).collect();
    let mut bad = stays("x3b", &t, &(above() + &t), &WAYS);
    bad.extend(stays("x3b", &(above() + &t), &t, &WAYS));
    assert!(bad.is_empty(), "{bad:#?}");
}
/// `### Fixed` again and again, as in a list of changes: a new one at the top
/// gives all others another name.
#[test]
fn x3_related_headings_with_the_same_name() {
    let t = long_md(60) + "### Fixed\n\nlast words\n";
    let bad = stays("x3c", &t, &format!("### Fixed\n\n{}{t}", above()), &WAYS);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A new note at the top gives the others another number.
#[test]
fn x3_related_footnotes() {
    let t = long_md(60) + "words[^b]\n\n[^b]: below\n";
    let bad = stays("x3d", &t, &format!("new[^a]\n\n[^a]: above\n\n{}{t}", above()), &WAYS);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The table of contents names what is above it.
#[test]
fn x3_related_contents_at_the_end() {
    let t = long_md(60) + "[TOC]\n";
    let bad = stays("x3e", &t, &format!("## New\n\n{}{t}", above()), &WAYS);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Something new at the top, and something taken away further down.
#[test]
fn x3_related_changes_above_and_below() {
    let t = long_md(60);
    let bad = stays("x3k", &t, &(above() + &t).replace("## Part 50\n", ""), &WAYS);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The part that is at the top of the window looks like many others.
#[test]
fn x3_related_changed_behind_another_tab() {
    let t = long_md(60);
    let bad = stays("x3l", &t, &(above() + &t), &[BEHIND]);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The same with a page on which every part is different.
#[test]
fn x3_guard_changed_behind_another_tab() {
    let t: String = (0..60).map(|i| format!("## Part {i}\n\nWords of {i}.\n\n{}\n\n", format!("More of {i}. ").repeat(60))).collect();
    let bad = stays("x3m", &t, &(above() + &t), &[BEHIND]);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Scrolled until the list `- a - b - c`, which every part has, is at the top.
fn in_a_list(folder: &str, old: &str, new: &str, way: &str) -> Option<String> {
    let p = file(folder, "a.md", old);
    let mut h = open60(vec![p.clone(), file(folder, "z.md", "# Other\n\ntext\n")]);
    h.state_mut().active = 0;
    reading_at(&mut h, 30);
    let top = shown(&h)[0].1 as f32 - 8.0;
    let last = |h: &H| h.query_all_by_label("c").map(|n| n.rect().top()).filter(|y| *y > top + 4.0).fold(f32::MAX, f32::min);
    for _ in 0..60 {
        if last(&h) < top + 45.0 {
            break;
        }
        mouse(&mut h, pos2(500.0, 400.0), None);
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: vec2(0.0, -20.0), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
        h.run_steps(20);
    }
    at_rest(&mut h);
    assert!(last(&h) < top + 45.0, "test setup: no list at the top");
    let before = shown(&h);
    assert_eq!(before.first().map(|b| b.0), Some(31), "test setup");
    if way == BEHIND {
        h.state_mut().docs[1].md_reading = true;
        h.state_mut().active = 1;
        h.run_steps(20);
    }
    std::fs::write(&p, new).unwrap();
    h.state_mut().docs[0].load_now(None).unwrap();
    h.run_steps(3);
    h.state_mut().active = 0;
    at_rest(&mut h);
    let now = shown(&h);
    (!close(&before, &now)).then(|| format!("{way}: before {before:?}, now {now:?}"))
}
#[test]
fn x3_reading_in_one_of_many_equal_lists() {
    let t = long_md(60) + "\n- [ ] task\n";
    let bad = in_a_list("x3f", &t, &(above() + &t), WAYS[0]);
    assert!(bad.is_none(), "{bad:#?}");
}
#[test]
fn x3_related_equal_lists_behind_another_tab() {
    let t = long_md(60);
    let bad = in_a_list("x3g", &t, &(above() + &t), BEHIND);
    assert!(bad.is_none(), "{bad:#?}");
}
#[test]
fn x3_guard_equal_lists_without_tasks() {
    let t = long_md(60);
    let bad = in_a_list("x3h", &t, &(above() + &t), WAYS[0]);
    assert!(bad.is_none(), "{bad:#?}");
}
/// Without anything that counts lines, and changes below.
#[test]
fn x3_guard_words_above_and_below() {
    let t = long_md(60);
    let mut bad = stays("x3i", &t, &(above() + &t), &WAYS);
    bad.extend(stays("x3i", &(above() + &t), &t, &WAYS));
    let u = t.clone() + "- [ ] task\n";
    bad.extend(stays("x3i", &u, &(u.clone() + "\nmore\n\n- [ ] another\n"), &WAYS));
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The box that is clicked is the one that changes, wherever its line went.
#[test]
fn x3_guard_task_boxes_after_a_change_above() {
    let t = "# Tasks\n\nwords\n\n- [ ] one\n- [x] two\n\nmore\n\n- [ ] three\n";
    let p = file("x3j", "a.md", t);
    let mut h = open60(vec![p.clone()]);
    h.state_mut().doc_mut().md_reading = true;
    at_rest(&mut h);
    let mut want = t.to_string();
    for (add, line) in [("New.\n\n", 12), ("- [ ] zero\n\n", 14), ("", 14)] {
        want = add.to_string() + &want;
        std::fs::write(&p, &want).unwrap();
        h.state_mut().docs[0].load_now(None).unwrap();
        at_rest(&mut h);
        let q = button(&h, &format!("Task on line {line}"));
        let on = want.ends_with("- [ ] three\n");
        click(&mut h, q);
        want = if on { want.replace("[ ] three", "[x] three") } else { want.replace("[x] three", "[ ] three") };
        assert_eq!(text(&h), want, "after adding {add:?}");
    }
}

// ------------------------------------------------------------------ small ones

/// End, and up again before all heights are known.
#[test]
fn x4_page_up_right_after_end() {
    let mut bad = Vec::new();
    for k in [Key::PageUp, Key::ArrowUp] {
        let mut h = open60(vec![file("x4a", "a.md", long_md(1500))]);
        h.state_mut().doc_mut().md_reading = true;
        h.run_steps(2);
        frame(&mut h, vec![key(Key::End, true, N)]);
        frame(&mut h, vec![key(k, true, N)]);
        at_rest(&mut h);
        let now = shown(&h);
        press(&mut h, N, Key::End);
        at_rest(&mut h);
        if shown(&h) == now {
            bad.push(format!("{k:?}: at {now:?}, the end is {:?}", shown(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Tab in the frame after a command belongs to the text.
#[test]
fn x4_tab_right_after_a_command() {
    let mut bad = Vec::new();
    for (what, m, k) in [("Ctrl+D", C, Key::D), ("Ctrl+Z", C, Key::Z), ("Ctrl+Q", C, Key::Q)] {
        let mut result = Vec::new();
        for gap in [0, 3] {
            let mut h = open60(vec![file("x4b", "a.rs", "one\n")]);
            type_str(&mut h, "x");
            frame(&mut h, vec![key(k, true, m)]);
            h.run_steps(gap);
            frame(&mut h, vec![key(Key::Tab, true, N)]);
            h.run_steps(3);
            type_str(&mut h, "y");
            result.push((text(&h), keyboard(&h)));
        }
        if result[0] != result[1] {
            bad.push(format!("{what}: is {:?}, later {:?}", result[0], result[1]));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Where Tab goes otherwise.
#[test]
fn x4_guard_tab_and_escape() {
    let mut h = open60(vec![file("x4c", "a.txt", "one\n")]);
    press(&mut h, N, Key::Tab);
    assert!(text(&h).starts_with([' ', '\t']), "{:?}", text(&h));
    press(&mut h, C, Key::F);
    type_str(&mut h, "one");
    press(&mut h, N, Key::Escape);
    assert_eq!(keyboard(&h), "text");
    assert!(!h.state().find_open);
}
