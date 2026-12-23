//! Proofs for round 8, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; 7 is one of its "too small to count".
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, file, open, run, settle};
use super::ui_tests::{press, text, type_str};
use super::*;
use egui_kittest::kittest::Queryable;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use unicode_width::UnicodeWidthChar;

// ------------------------------------------------------------------ helpers

/// Sixty frames a second, as on a screen.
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
/// The same with the fonts for missing characters that the real program gets
/// from eframe, and headless windows do not.
fn open_fonts(files: Vec<PathBuf>) -> H {
    let mut h = open60(files);
    h.ctx.add_font_provider(std::sync::Arc::new(egui_system_font_provider::SystemFontProvider::new()));
    h.run_steps(5);
    h
}
fn btn(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: N }
}
fn mouse(h: &mut H, p: egui::Pos2, down: Option<bool>) {
    h.event(egui::Event::PointerMoved(p));
    if let Some(pressed) = down {
        h.event(btn(p, pressed));
    }
    h.run_steps(1);
}
/// Presses and releases in frames of their own, long after the last click.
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
fn area(h: &H) -> egui::Rect {
    h.ctx.read_response(h.state().editor.id()).expect("test setup: no editor").rect
}
fn font(h: &H) -> FontId {
    FontId::new(h.state().settings.editor.font_size, egui::FontFamily::Monospace)
}
fn cell(h: &H) -> f32 {
    let f = font(h);
    h.ctx.fonts_mut(|x| x.glyph_width(&f, 'M'))
}
fn line_height(h: &H) -> f32 {
    let e = &h.state().settings.editor;
    let f = font(h);
    (e.font_size * e.line_height).round().max(h.ctx.fonts_mut(|x| x.row_height(&f)))
}
/// Where the text begins, in files of less than 1000 lines.
fn left(h: &H) -> f32 {
    area(h).left() + 3.0 * cell(h) + 32.0
}
fn row_top(h: &H, row: usize) -> f32 {
    area(h).top() + row as f32 * line_height(h)
}
fn at(h: &H, row: usize, col: f32) -> egui::Pos2 {
    pos2(left(h) + col * cell(h), row_top(h, row) + line_height(h) / 2.0)
}
fn has(h: &H, s: &str) -> bool {
    let f = font(h);
    s.chars().filter(|c| c.width() != Some(0)).all(|c| h.ctx.fonts_mut(|x| x.has_glyph(&f, c)))
}
fn selected(h: &H) -> String {
    h.state().doc().selected_text()
}
fn set_cursor(h: &mut H, p: usize) {
    h.state_mut().doc_mut().set_cursor(p, false);
    h.run_steps(1);
}
/// Where the caret is drawn.
fn caret(h: &H) -> f32 {
    h.output().platform_output.ime.as_ref().expect("test setup: the text has no focus").cursor_rect.center().x
}
fn show_tab(h: &mut H, p: &std::path::Path) {
    let i = h.state().docs.iter().position(|d| d.path.as_deref() == Some(p)).expect("test setup: no such tab");
    h.state_mut().active = i;
    h.run_steps(3);
}
/// Until it is so, or for three and a half seconds.
fn wait(h: &mut H, done: impl Fn(&H) -> bool) -> bool {
    let t = Instant::now();
    while !done(h) && t.elapsed().as_millis() < 3500 {
        settle(h, 20);
    }
    done(h)
}

/// Every shape on the last frame.
fn shapes(h: &H) -> Vec<egui::Shape> {
    fn walk(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            s => out.push(s.clone()),
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}
/// Pixels: (x, y) -> how much of the text's colour.
type Ink = BTreeMap<(i32, i32), u8>;
fn add_ink(atlas: &egui::ColorImage, g: &egui::Galley, at: egui::Pos2, ink: &mut Ink) {
    for r in &g.rows {
        for q in &r.glyphs {
            let (uv, p) = (q.uv_rect, at + r.pos.to_vec2() + q.pos.to_vec2() + q.uv_rect.offset);
            for y in uv.min[1]..uv.max[1] {
                for x in uv.min[0]..uv.max[0] {
                    let a = atlas[(x as usize, y as usize)].a();
                    if a > 0 {
                        let e = ink.entry((p.x.round() as i32 + (x - uv.min[0]) as i32, p.y.round() as i32 + (y - uv.min[1]) as i32)).or_insert(0);
                        *e = a.max(*e);
                    }
                }
            }
        }
    }
}
/// What is drawn in a row of the text, relative to where the row begins.
fn ink(h: &H, row: usize) -> Ink {
    let atlas = h.ctx.fonts(|f| f.image());
    let (top, x0, lh) = (row_top(h, row), left(h), line_height(h));
    let mut out = Ink::new();
    for s in shapes(h) {
        if let egui::Shape::Text(t) = s
            && t.pos.y >= top - 1.0
            && t.pos.y < top + lh - 1.0
            && t.pos.x > x0 - 30.0
        {
            add_ink(&atlas, &t.galley, pos2(t.pos.x - x0.round(), t.pos.y - top), &mut out);
        }
    }
    // The parts to the side of the text are not seen.
    let right = (area(h).right() - x0) as i32 - 14;
    out.retain(|p, _| (-4..right).contains(&p.0));
    out
}
fn amount(i: &Ink) -> f32 {
    i.values().map(|v| *v as f32 / 255.0).sum()
}
/// 0: the same pixels, 1: nothing in common.
fn differ(a: &Ink, b: &Ink) -> f32 {
    let one = |a: &Ink, b: &Ink| a.iter().map(|(p, v)| v.saturating_sub(*b.get(p).unwrap_or(&0)) as f32 / 255.0).sum::<f32>();
    (one(a, b) + one(b, a)) / (amount(a) + amount(b)).max(1.0)
}
/// The ink of a text drawn in one piece.
fn whole(h: &H, s: &str) -> f32 {
    let f = font(h);
    let g = h.ctx.fonts_mut(|x| x.layout_no_wrap(s.into(), f, Color32::WHITE));
    let mut i = Ink::new();
    add_ink(&h.ctx.fonts(|f| f.image()), &g, pos2(0.0, 0.0), &mut i);
    amount(&i)
}
/// Where the letters of a row are drawn: (char, left, right of its ink).
fn letters(h: &H, row: usize) -> Vec<(char, f32, f32)> {
    let (top, x0, lh) = (row_top(h, row), left(h), line_height(h));
    let mut v = Vec::new();
    for s in shapes(h) {
        if let egui::Shape::Text(t) = s
            && t.pos.y >= top - 1.0
            && t.pos.y < top + lh - 1.0
            && t.pos.x > x0 - 30.0
        {
            for r in &t.galley.rows {
                for g in &r.glyphs {
                    let x = t.pos.x + r.pos.x + g.pos.x;
                    v.push((g.chr, x, x + g.uv_rect.offset.x + g.uv_rect.size.x));
                }
            }
        }
    }
    v
}
fn rects(h: &H, fill: Color32) -> Vec<egui::Rect> {
    shapes(h).into_iter().filter_map(|s| if let egui::Shape::Rect(r) = s { (r.fill == fill).then_some(r.rect) } else { None }).collect()
}

// ------------------------------------------------------------------ 1: accents that are chars of their own

/// With whole letters, and the same with accents of their own.
const PAIRS: [(&str, &str); 4] = [
    ("caf\u{e9} na\u{ef}ve gr\u{fc}n", "cafe\u{301} nai\u{308}ve gru\u{308}n"),
    ("\u{e9}t\u{e9}\t\u{e9}\t\u{e0} \u{e9}cole", "e\u{301}te\u{301}\te\u{301}\ta\u{300} e\u{301}cole"),
    ("let \u{e9} = \"\u{fc}\u{fc}\u{fc}\"; // r\u{e9}sum\u{e9}", "let e\u{301} = \"u\u{308}u\u{308}u\u{308}\"; // re\u{301}sume\u{301}"),
    ("\u{439}\u{43e}\u{433}\u{443}\u{440}\u{442} \u{451}\u{436}", "\u{438}\u{306}\u{43e}\u{433}\u{443}\u{440}\u{442} \u{435}\u{308}\u{436}"),
];
fn pairs_text() -> String {
    PAIRS.iter().map(|(a, b)| format!("{a}\n{b}\n")).collect()
}
fn pairs_same(h: &H, why: &str) {
    let mut bad = Vec::new();
    for (i, (a, _)) in PAIRS.iter().enumerate() {
        if !has(h, a) {
            continue;
        }
        let d = differ(&ink(h, 2 * i), &ink(h, 2 * i + 1));
        eprintln!("{why}, {a:?}: {d:.3}");
        if d > 0.06 {
            bad.push(format!("{a:?} {:.0} %", d * 100.0));
        }
    }
    assert!(bad.is_empty(), "{why}: with accents of their own these look different: {bad:?}");
}
#[test]
fn z1_accents_are_drawn_on_their_letter() {
    let mut h = open60(vec![file("z1a", "a.txt", pairs_text())]);
    pairs_same(&h, "plain");
    run(&mut h, Cmd::Whitespace);
    pairs_same(&h, "whitespace shown");
    run(&mut h, Cmd::SelectAll);
    pairs_same(&h, "selected");
}
#[test]
fn z1_accents_in_coloured_text() {
    let h = open60(vec![file("z1b", "a.rs", pairs_text())]);
    assert_eq!(h.state().doc().hl.syntax.as_deref(), Some("Rust"), "test setup");
    pairs_same(&h, "coloured");
}
#[test]
fn z1_accents_in_wrapped_and_long_lines() {
    let (a, b) = ("caf\u{e9}\u{fc}x".repeat(250), "cafe\u{301}u\u{308}x".repeat(250));
    let mut h = open60(vec![file("z1c", "a.txt", format!("{a}\n{b}\n"))]);
    if !has(&h, "\u{e9}\u{fc}") {
        return eprintln!("skipped: no such letters");
    }
    for x in [0.0, 700.0, 9000.0] {
        h.state_mut().doc_mut().scroll_x = x;
        h.run_steps(2);
        let d = differ(&ink(&h, 0), &ink(&h, 1));
        assert!(d < 0.06, "{x} to the right: {:.0} % differs", d * 100.0);
    }
    // Wrapped: 30 columns more or less, so that the edge falls everywhere.
    h.state_mut().doc_mut().scroll_x = 0.0;
    run(&mut h, Cmd::WordWrap);
    for w in [1000.0, 992.0, 984.0, 975.0, 967.0] {
        h.set_size(vec2(w, 1200.0));
        h.run_steps(3);
        // The second line begins where the letters of the first are used up.
        let cols = ((area(&h).right() - 12.0 - (left(&h) - 4.0) - 12.0) / cell(&h)).floor() as usize;
        let rows = 1500usize.div_ceil(cols);
        for r in 0..rows {
            let d = differ(&ink(&h, r), &ink(&h, r + rows));
            assert!(d < 0.06, "{w} wide, row {r} of {rows}: {:.0} % differs", d * 100.0);
        }
    }
}

/// Nothing is drawn that is not in the text, such as a dotted circle.
fn no_circles(h: &H, texts: &[(&str, &str)]) {
    let (mut bad, mut seen) = (Vec::new(), 0);
    for (row, (name, t)) in texts.iter().enumerate() {
        if !has(h, t) {
            eprintln!("skipped: no font for {name}");
            continue;
        }
        seen += 1;
        // In one piece, or every letter with its signs alone.
        let mut parts: Vec<String> = Vec::new();
        for c in t.chars() {
            if c.width() == Some(0) && !parts.is_empty() {
                parts.last_mut().unwrap().push(c);
            } else {
                parts.push(c.to_string());
            }
        }
        let want = whole(h, t).max(parts.iter().map(|p| whole(h, p)).sum());
        let is = amount(&ink(h, row));
        eprintln!("{name}: {is:.0}, should be {want:.0}");
        if is > want * 1.02 + 3.0 {
            bad.push(format!("{name} (+{:.0} %)", (is / want - 1.0) * 100.0));
        }
        assert!(is > want * 0.2, "{name}: hardly anything is drawn: {is:.0} of {want:.0}");
    }
    assert!(bad.is_empty(), "more is drawn than there is in the text, in {} of {seen}: {bad:?}", bad.len());
}
fn rows_of(texts: &[(&str, &str)]) -> String {
    texts.iter().map(|(_, t)| format!("{t}\n")).collect()
}
#[test]
fn z1_signs_of_other_scripts() {
    const T: [(&str, &str); 8] = [
        ("Hebrew", "\u{5e9}\u{5b8}\u{5dc}\u{5d5}\u{5b9}\u{5dd}"),
        ("Arabic", "\u{645}\u{64e}\u{631}\u{652}\u{62d}\u{64e}\u{628}\u{64b}\u{627}"),
        ("Thai", "\u{e2a}\u{e27}\u{e31}\u{e2a}\u{e14}\u{e35} \u{e17}\u{e35}\u{e48}"),
        ("Hindi", "\u{928}\u{92e}\u{938}\u{94d}\u{924}\u{947}"),
        ("Vietnamese", "Tie\u{302}\u{301}ng Vie\u{323}\u{302}t"),
        ("Korean from a Mac", "\u{1112}\u{1161}\u{11ab}\u{1100}\u{1173}\u{11af}"),
        ("Japanese from a Mac", "\u{304b}\u{3099}\u{30cf}\u{309a}"),
        ("an accent on a wide letter", "\u{6f22}\u{301}x"),
    ];
    let h = open_fonts(vec![file("z1d", "a.txt", rows_of(&T))]);
    no_circles(&h, &T);
}
#[test]
fn z1_signs_behind_symbols() {
    const T: [(&str, &str); 7] = [
        ("heart", "\u{2764}\u{fe0f}"),
        ("warning", "\u{26a0}\u{fe0f}"),
        ("check mark", "\u{2714}\u{fe0f}"),
        ("arrow", "a \u{27a1}\u{fe0f}\u{27a1}\u{fe0f}"),
        ("wide", "\u{1f3f3}\u{fe0f}"),
        ("key", "1\u{fe0f}\u{20e3}"),
        ("Chinese variant", "\u{845b}\u{e0100}x"),
    ];
    let h = open_fonts(vec![file("z1e", "a.txt", rows_of(&T))]);
    no_circles(&h, &T);
}
/// The caret and the selection are at the same places with both ways to write.
#[test]
fn z1_guard_the_caret_and_the_selection() {
    let mut h = open60(vec![file("z1f", "a.txt", "ab caf\u{e9}s x\nab cafe\u{301}s x\n\u{1112}\u{1161}\u{11ab}|\n\u{6f22}|\n")]);
    let line = |h: &H, l: usize| h.state().doc().line_start(l);
    let (a, b) = (line(&h, 0), line(&h, 1));
    for i in 0..=10usize {
        // One more behind the accent.
        let j = i + usize::from(i >= 7);
        set_cursor(&mut h, a + i);
        let x = caret(&h);
        set_cursor(&mut h, b + j);
        assert!((x - caret(&h)).abs() < 0.5, "char {i}: {x} and {}", caret(&h));
        assert!((x - left(&h) - i as f32 * cell(&h)).abs() < 1.5, "char {i} at {x}");
    }
    let color = h.state().theme.selection;
    let of = |h: &mut H, p: usize, q: usize| {
        h.state_mut().doc_mut().select(p, q);
        h.run_steps(1);
        let r = rects(h, color);
        assert_eq!(r.len(), 1, "{r:?}");
        (r[0].left().round(), r[0].right().round())
    };
    assert_eq!(of(&mut h, a + 6, a + 8), of(&mut h, b + 6, b + 9));
    // Behind wide letters, in one piece or in parts.
    let (c, d) = (line(&h, 2), line(&h, 3));
    assert_eq!(of(&mut h, c + 3, c + 4), of(&mut h, d + 1, d + 2));
}
/// What is there to warn must not vanish: accents without a letter, and
/// control characters, also with an accent behind them.
#[test]
fn z1_guard_odd_characters_stay_visible() {
    let mut h = open60(vec![file("z1g", "a.txt", "x\n\u{301}x\n  \u{301}x\n  x\na\u{1}\u{301}b\u{7f}c\u{9b}d\u{1b}[0m\nabcd[0m\n")]);
    let first = amount(&ink(&h, 0));
    let f = font(&h);
    if h.ctx.fonts_mut(|x| x.has_glyph(&f, '\u{301}')) {
        assert!(amount(&ink(&h, 1)) > first + 2.0, "an accent at the start of a line is not seen");
        assert!(amount(&ink(&h, 2)) > amount(&ink(&h, 3)) + 2.0, "an accent behind a space is not seen");
    }
    for _ in 0..2 {
        let badges: Vec<String> = shapes(&h).iter().filter_map(|s| if let egui::Shape::Text(t) = s { Some(t.galley.text().to_string()) } else { None }).filter(|t| ["SOH", "DEL", "C1", "ESC"].contains(&t.as_str())).collect();
        assert_eq!(badges, ["SOH", "DEL", "C1", "ESC"]);
        // Each takes one column, and what follows is where the caret is.
        let l = letters(&h, 4);
        for (c, col) in [('b', 2.0), ('c', 4.0), ('d', 6.0)] {
            let x = l.iter().find(|l| l.0 == c).unwrap().1;
            assert!((x - left(&h) - col * cell(&h)).abs() < 1.5, "{c} at {x}");
        }
        run(&mut h, Cmd::Whitespace);
    }
}
/// Invisible characters are not drawn, but the keys stop at each of them, so
/// that they can be found and removed.
#[test]
fn z1_guard_invisible_characters_can_be_found() {
    for c in ['\u{200b}', '\u{202e}', '\u{2060}', '\u{feff}', '\u{2066}'] {
        let t = format!("a{c}b\n");
        // Not at the start of the file, where it could be a byte order mark.
        let mut h = open60(vec![file("z1h", "a.txt", &t)]);
        press(&mut h, C, Key::Home);
        for want in 1..=3 {
            press(&mut h, N, Key::ArrowRight);
            assert_eq!(h.state().doc().cursor, want, "U+{:04X}", c as u32);
        }
        for want in [2, 1] {
            press(&mut h, N, Key::ArrowLeft);
            assert_eq!(h.state().doc().cursor, want, "U+{:04X}", c as u32);
        }
        press(&mut h, N, Key::Delete);
        assert_eq!(text(&h), "ab\n", "U+{:04X}", c as u32);
        press(&mut h, C, Key::Z);
        set_cursor(&mut h, 2);
        press(&mut h, N, Key::Backspace);
        assert_eq!(text(&h), "ab\n", "U+{:04X}", c as u32);
    }
}
/// Thousands of accents on one letter must not stop the window.
#[test]
fn z1_guard_very_many_accents() {
    for n in [2000, 30_000] {
        let mut h = open60(vec![file("z1i", "a.txt", format!("e{} end\nx\n", "\u{301}\u{323}".repeat(n / 2)))]);
        let mut v = Vec::new();
        for _ in 0..7 {
            // As when typing: nothing is remembered.
            set_cursor(&mut h, 0);
            let t = Instant::now();
            type_str(&mut h, "y");
            v.push(t.elapsed());
        }
        v.sort();
        eprintln!("{n}: {v:?}");
        assert!(v[3] < Duration::from_millis(600), "{n} accents: {v:?}");
    }
}

// ------------------------------------------------------------------ 5: words with accents of their own

fn words(folder: &str, t: &str) -> H {
    open60(vec![file(folder, "a.txt", t)])
}
/// (what, before, the word, after)
const WORDS: [(&str, &str, &str, &str); 6] = [
    ("Latin", "two ", "cafe\u{301}s", " here"),
    ("at its end", "two ", "cafe\u{301}", " here"),
    ("two accents", "x ", "vie\u{323}\u{302}t", ", y"),
    ("Cyrillic", "a ", "\u{438}\u{306}\u{43e}\u{434}", " b"),
    ("Thai", "a ", "\u{e17}\u{e35}\u{e48}\u{e19}\u{e35}\u{e48}", " b"),
    ("Hindi", "a ", "\u{928}\u{92e}\u{938}\u{94d}\u{924}\u{947}", " b"),
];
fn len(s: &str) -> usize {
    s.chars().count()
}
#[test]
fn z5_double_click_selects_the_word() {
    let mut bad = Vec::new();
    for (name, a, w, b) in WORDS {
        let mut h = words("z5a", &format!("{a}{w}{b}\n"));
        let p = at(&h, 0, len(a) as f32 + 0.6);
        clicks(&mut h, p, 2);
        if selected(&h) != w {
            bad.push(format!("{name}: {:?} of {w:?}", selected(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn z5_the_keys_go_word_by_word() {
    let mut bad = Vec::new();
    for (name, a, w, b) in WORDS {
        let t = format!("{a}{w}{b}\n");
        let mut h = words("z5b", &t);
        let (from, to) = (len(a), len(a) + len(w));
        let space = usize::from(b.starts_with(' '));
        set_cursor(&mut h, from);
        press(&mut h, C, Key::ArrowRight);
        let r = h.state().doc().cursor;
        set_cursor(&mut h, to);
        press(&mut h, C, Key::ArrowLeft);
        let l = h.state().doc().cursor;
        if (l, r) != (from, to + space) {
            bad.push(format!("{name}: left to {l} instead of {from}, right to {r} instead of {}", to + space));
        }
        set_cursor(&mut h, to);
        press(&mut h, C, Key::Backspace);
        let gone = text(&h);
        press(&mut h, C, Key::Z);
        assert_eq!(text(&h), t);
        set_cursor(&mut h, from);
        press(&mut h, C, Key::Delete);
        let gone2 = text(&h);
        if gone != format!("{a}{b}\n") || gone2 != format!("{a}{}\n", &b[space..]) {
            bad.push(format!("{name}: Ctrl+Backspace leaves {gone:?}, Ctrl+Delete {gone2:?}"));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The cursor is in the word, and nothing is selected.
#[test]
fn z5_changing_the_case_of_a_word() {
    let t = "one CAFE\u{301}S two\n";
    for (c, want) in [(Cmd::Lower, "one cafe\u{301}s two\n"), (Cmd::TitleCase, "one Cafe\u{301}s two\n")] {
        for p in [5, 7, 9] {
            let mut h = words("z5c", t);
            set_cursor(&mut h, p);
            run(&mut h, c);
            assert_eq!(text(&h), want, "{c:?} at {p}");
        }
    }
    let mut h = words("z5c", "one cafe\u{301}s two\n");
    set_cursor(&mut h, 5);
    run(&mut h, Cmd::Upper);
    assert_eq!(text(&h), "one CAFE\u{301}S two\n");
}
/// `cafe` is another word than `café`, as it is another than `cafes`.
#[test]
fn z5_equal_words_are_marked() {
    let mut h = words("z5d", "cafe x cafes x cafe\u{301} x cafe\ncafe\u{301} x cafe\u{301}s x cafe\u{301}\n");
    let color = h.state().theme.word_highlight;
    let places = |h: &H| -> Vec<(usize, usize)> {
        let (x, y, w, l) = (left(h), area(h).top(), cell(h), line_height(h));
        rects(h, color).iter().map(|r| (((r.top() - y) / l).round() as usize, ((r.left() - x) / w).round() as usize)).collect()
    };
    h.state_mut().doc_mut().select(0, 4);
    h.run_steps(2);
    assert_eq!(places(&h), [(0, 22)], "equal to the first word (row, column)");
    let l = h.state().doc().line_start(1);
    h.state_mut().doc_mut().select(l, l + 5);
    h.run_steps(2);
    let mut v = places(&h);
    v.sort();
    assert_eq!(v, [(0, 15), (1, 15)], "equal to the first word of the second line");
}
/// A click never goes between a letter and its accent, wherever it hits the
/// letter: what is typed there would take the accent away from it.
#[test]
fn z5_related_a_click_beside_an_accent() {
    let mut h = words("z5e", "cafe\u{301}s x\n");
    let mut bad = Vec::new();
    for col in [3.1f32, 3.4, 3.6, 3.8, 3.95, 4.1, 4.4] {
        let p = at(&h, 0, col);
        clicks(&mut h, p, 1);
        let c = h.state().doc().cursor;
        if c != if col < 3.5 { 3 } else { 5 } {
            bad.push((col, c));
        }
    }
    assert!(bad.is_empty(), "(column, cursor): {bad:?}");
}
#[test]
fn z5_related_up_and_down_beside_an_accent() {
    let mut h = words("z5f", "abcdefgh\ncafe\u{301}s x\nabcdefgh\n");
    set_cursor(&mut h, 4);
    press(&mut h, N, Key::ArrowDown);
    assert_eq!(h.state().doc().cursor, 9 + 5, "down: not behind the accent");
    press(&mut h, N, Key::ArrowDown);
    assert_eq!(h.state().doc().cursor, 18 + 4);
    press(&mut h, N, Key::ArrowUp);
    assert_eq!(h.state().doc().cursor, 9 + 5, "up: not behind the accent");
}
/// Symbols with an invisible sign behind them are no words, and signs that
/// separate words still do.
#[test]
fn z5_guard_symbols_and_separators() {
    let stops = |h: &mut H| {
        set_cursor(h, 0);
        let mut v = Vec::new();
        while h.state().doc().cursor < h.state().doc().len_chars() - 1 {
            press(h, C, Key::ArrowRight);
            v.push(h.state().doc().cursor);
        }
        v
    };
    for (t, want) in [
        // The heart and its sign are one thing, not a part of the word behind.
        ("\u{2764}\u{fe0f}love it\n", vec![2, 7, 9]),
        ("\u{26a0}\u{fe0f} note\n", vec![3, 7]),
        ("a.b_c, d\n", vec![1, 2, 5, 7, 8]),
        // A space of no width separates words in Thai and Khmer.
        ("ab\u{200b}cd ef\n", vec![2, 3, 6, 8]),
        ("na\u{ef}ve caf\u{e9}s\n", vec![6, 11]),
    ] {
        let mut h = words("z5g", t);
        assert_eq!(stops(&mut h), want, "{t:?}");
    }
    let mut h = words("z5g", "\u{2764}\u{fe0f}love it\n");
    let p = at(&h, 0, 3.0);
    clicks(&mut h, p, 2);
    assert_eq!(selected(&h), "love");
}
#[test]
fn z5_guard_searching_whole_words() {
    let mut h = words("z5h", "cafe cafe\u{301} cafe\u{301}s cafe\u{301}\n");
    press(&mut h, C, Key::F);
    for (q, want) in [("cafe", vec![(0, 4)]), ("cafe\u{301}", vec![(5, 10), (18, 23)])] {
        h.state_mut().search.query = search::Query { text: q.into(), whole_word: true, ..Default::default() };
        h.run_steps(3);
        assert_eq!(h.state().search.matches, want, "{q:?}");
    }
}
/// Whatever one key does to an accent: all of the text can be reached and
/// removed, both ways, and undone.
#[test]
fn z5_guard_moving_over_accents_and_deleting_them() {
    let t = "xe\u{301}\u{323}y \u{2764}\u{fe0f} \u{1112}\u{1161}\u{11ab}z";
    let n = len(t);
    let mut h = words("z5i", t);
    press(&mut h, C, Key::Home);
    let mut stops = vec![0];
    while *stops.last().unwrap() < n && stops.len() < 40 {
        press(&mut h, N, Key::ArrowRight);
        stops.push(h.state().doc().cursor);
    }
    assert!(stops.windows(2).all(|w| w[1] > w[0]) && *stops.last().unwrap() == n, "{stops:?}");
    let mut back = vec![n];
    while *back.last().unwrap() > 0 && back.len() < 40 {
        press(&mut h, N, Key::ArrowLeft);
        back.push(h.state().doc().cursor);
    }
    back.reverse();
    assert_eq!(back, stops, "left is not the way back");
    for (k, from) in [(Key::Backspace, n), (Key::Delete, 0)] {
        set_cursor(&mut h, from);
        let mut keys = 0;
        while !text(&h).is_empty() && keys < 40 {
            press(&mut h, N, k);
            keys += 1;
        }
        assert_eq!(text(&h), "", "{k:?}");
        while text(&h) != t && keys > 0 {
            press(&mut h, C, Key::Z);
            keys -= 1;
        }
        assert_eq!(text(&h), t, "{k:?}: undone");
    }
}
/// A decision, see the report: other editors move over a letter with its
/// accent at once, and Delete takes both away.
#[test]
#[ignore = "a decision"]
fn z5_decision_a_letter_and_its_accent_are_one() {
    let mut h = words("z5j", "cafe\u{301}s\n");
    set_cursor(&mut h, 3);
    press(&mut h, N, Key::ArrowRight);
    assert_eq!(h.state().doc().cursor, 5);
    press(&mut h, N, Key::ArrowLeft);
    assert_eq!(h.state().doc().cursor, 3);
    press(&mut h, N, Key::Delete);
    assert_eq!(text(&h), "cafs\n", "the accent is on another letter now");
}

// ------------------------------------------------------------------ 6: symbols from other fonts

/// Symbols of one column in fonts that are used only for them, and wider or
/// narrower there.
fn odd_symbols(h: &H, among: impl Iterator<Item = char>) -> Vec<char> {
    let (f, w) = (font(h), cell(h));
    among.filter(|c| c.width() == Some(1) && h.ctx.fonts_mut(|x| x.has_glyph(&f, *c) && (x.glyph_width(&f, *c) / w - 1.0).abs() > 0.2)).collect()
}
/// The letters behind a symbol are where the caret, the selection and the mouse are.
fn lined_up(h: &mut H, symbols: &[char], first: usize) {
    let mut bad = Vec::new();
    for (i, s) in symbols.iter().enumerate() {
        let l = first + i;
        let start = h.state().doc().line_start(l);
        let row = letters(h, l);
        // `a?b ?? c`
        for (c, k) in [('b', 2), ('c', 7)] {
            let Some(x) = row.iter().find(|r| r.0 == c).map(|r| r.1) else { panic!("test setup: no {c} in {row:?}") };
            set_cursor(h, start + k);
            let off = (x - caret(h)) / cell(h);
            if off.abs() > 0.25 {
                bad.push(format!("{s} U+{:04X}: {c} is {off:+.1} columns from the caret", *s as u32));
            }
            let p = pos2(x + cell(h) * 0.25, at(h, l, 0.0).y);
            clicks(h, p, 1);
            let hit = h.state().doc().cursor;
            if hit != start + k {
                bad.push(format!("{s} U+{:04X}: a click on {c} goes to char {} instead of {k}", *s as u32, hit - start));
            }
        }
        // Not on top of the letter behind the space.
        let c = row.iter().find(|r| r.0 == 'c').unwrap().1;
        let end = row.iter().filter(|r| r.0 == *s).map(|r| r.2).fold(0.0, f32::max);
        if end > c + 2.0 {
            bad.push(format!("{s} U+{:04X}: drawn over the letter behind the space", *s as u32));
        }
    }
    assert!(bad.is_empty(), "{} wrong:\n{}", bad.len(), bad.join("\n"));
}
fn symbol_lines(s: &[char]) -> String {
    s.iter().map(|c| format!("a{c}b {c}{c} c\n")).collect()
}

const SYMBOLS: &str = "☎⇒◆★☆♥⌘⏎①Ⅳ✓✔✘►●■▲→∀∈≈∑√⌫⇧⌥⚠❤☀☂♪♫✂✈✉⟶⟹⟨⤴⬆";
#[test]
fn z6_symbols_of_another_width() {
    let mut h = open60(vec![]);
    let odd = odd_symbols(&h, SYMBOLS.chars().chain('\u{2190}'..'\u{2e00}').take(3000));
    let mut odd: Vec<char> = odd.into_iter().filter(|c| c.is_alphanumeric() || !c.is_whitespace()).collect();
    odd.truncate(12);
    if odd.is_empty() {
        return eprintln!("skipped: every symbol is as wide as the letters");
    }
    eprintln!("{odd:?}");
    type_str(&mut h, &symbol_lines(&odd));
    lined_up(&mut h, &odd, 0);
}
/// As in the real program, with all the fonts of the computer, and in a file
/// that needed others of them before.
#[test]
fn z6_symbols_after_other_scripts() {
    let mut h = open_fonts(vec![]);
    type_str(&mut h, "\u{645}\u{631}\u{62d}\u{628}\u{627} \u{e2a}\u{e27}\u{e31}\u{e2a}\u{e14}\u{e35} \u{928}\u{92e}\u{938}\u{94d}\u{924}\u{947} \u{65e5}\u{672c} \u{1f600}\n");
    h.run_steps(3);
    let mut odd = odd_symbols(&h, SYMBOLS.chars());
    odd.truncate(12);
    if odd.is_empty() {
        return eprintln!("skipped: every symbol is as wide as the letters");
    }
    eprintln!("{odd:?}");
    type_str(&mut h, &symbol_lines(&odd));
    lined_up(&mut h, &odd, 1);
}
/// Selected, the coloured part is behind the letter.
#[test]
fn z6_the_selection_behind_symbols() {
    let mut h = open_fonts(vec![]);
    let odd = odd_symbols(&h, SYMBOLS.chars());
    let Some(s) = odd.first() else { return eprintln!("skipped: every symbol is as wide as the letters") };
    type_str(&mut h, &format!("{s}{s}{s}abcde\n"));
    h.state_mut().doc_mut().select(4, 6);
    h.run_steps(2);
    let l = letters(&h, 0);
    let x = |c| l.iter().find(|l| l.0 == c).unwrap().1;
    let r = rects(&h, h.state().theme.selection);
    assert_eq!(r.len(), 1);
    let off = ((r[0].left() - x('b')) / cell(&h), (r[0].right() - x('d')) / cell(&h));
    assert!(off.0.abs() < 0.25 && off.1.abs() < 0.25, "{s}: `bc` is selected, and the colour is {off:.1?} columns beside it");
}
/// What is right today: ordinary letters, lines and boxes, wide letters.
#[test]
fn z6_guard_everything_else_stays_in_its_column() {
    let t = "\u{250c}\u{2500}\u{2500}\u{2510}|h\u{e9}ll\u{f6}|\u{3b1}\u{3b2}\u{3b3}|\u{41f}\u{440}\u{438}|\u{2026}\u{2022}\u{2013}\u{20ac}|\u{6f22}\u{5b57}|e\n";
    let mut h = open60(vec![file("z6d", "a.txt", format!("{t}\t{t}"))]);
    if !has(&h, "\u{250c}\u{2500}\u{2510}\u{3b1}\u{41f}\u{440}\u{2026}\u{2022}\u{20ac}") {
        return eprintln!("skipped: no such letters");
    }
    for (l, first) in [(0, 0), (1, 4)] {
        let row = letters(&h, l);
        let mut col = first;
        let bars: Vec<f32> = row.iter().filter(|r| r.0 == '|').map(|r| (r.1 - left(&h)) / cell(&h)).collect();
        let mut want = Vec::new();
        for c in t.trim().chars() {
            if c == '|' {
                want.push(col as f32);
            }
            col += c.width().unwrap();
        }
        assert!(bars.len() == want.len() && bars.iter().zip(&want).all(|(a, b)| (a - b).abs() < 0.2), "line {l}: {bars:.1?}, should be {want:?}");
    }
    // The lines of a box touch each other.
    let i = ink(&h, 0);
    let w = cell(&h);
    let y = (0..line_height(&h) as i32).max_by_key(|y| i.keys().filter(|p| p.1 == *y && (p.0 as f32) < 4.0 * w).count()).unwrap();
    let gaps = ((w * 0.7) as i32..(w * 3.3) as i32).filter(|x| !i.contains_key(&(*x, y))).count();
    assert_eq!(gaps, 0, "holes in a line of a box");
    set_cursor(&mut h, 0);
}
/// Arabic letters of a word are joined: they must be drawn together.
#[test]
fn z6_guard_arabic_stays_joined() {
    let w = "\u{628}\u{628}\u{628}\u{628}\u{628}";
    let h = open_fonts(vec![file("z6e", "a.txt", format!("{w}\n"))]);
    if !has(&h, w) || (whole(&h, w) - 5.0 * whole(&h, "\u{628}")).abs() < 5.0 {
        return eprintln!("skipped: no font that joins Arabic letters");
    }
    let (is, joined, single) = (amount(&ink(&h, 0)), whole(&h, w), 5.0 * whole(&h, "\u{628}"));
    assert!((is - joined).abs() < (is - single).abs(), "{is:.0}: joined {joined:.0}, single {single:.0}");
}
/// A screen full of symbols is as quick as one of Chinese.
#[test]
fn z6_guard_many_symbols_are_quick() {
    let t = |c: &str| format!("{}\n", c.repeat(100 / c.chars().map(|c| c.width().unwrap()).sum::<usize>())).repeat(200);
    let mut h = open_fonts(vec![file("z6f", "a.txt", t("\u{260e}\u{21d2}\u{25c6}\u{2605}"))]);
    let mut v = Vec::new();
    for i in 0..30 {
        h.state_mut().doc_mut().scroll_line = i * 3;
        let t0 = Instant::now();
        h.step();
        v.push(t0.elapsed());
    }
    v.sort();
    eprintln!("a frame: {:?}, slowest {:?}", v[15], v[29]);
    assert!(v[15] < Duration::from_millis(60), "{v:?}");
}

// ------------------------------------------------------------------ 2: folds in the reading view

/// Waits until every height is known and nothing moves any more.
fn at_rest(h: &mut H) {
    let t = Instant::now();
    h.run_steps(3);
    while !h.state().md_preview.settled() && t.elapsed().as_secs() < 8 {
        h.run_steps(3);
    }
    h.run_steps(20);
}
fn fold(name: &str, callout: bool) -> String {
    if callout { format!("> [!NOTE]- Fold {name}\n> inside-{name}\n\n") } else { format!("<details><summary>Fold {name}</summary>\n\ninside-{name}\n\n</details>\n\n") }
}
/// The parts named `inside-` that are shown.
fn opened(h: &H) -> Vec<String> {
    use egui_kittest::kittest::NodeT;
    let mut v: Vec<String> = h
        .query_all_by_label_contains("inside-")
        .filter_map(|n| n.accesskit_node().label().or(n.accesskit_node().value()))
        .flat_map(|t| t.split_whitespace().filter(|w| w.starts_with("inside-")).map(|w| w[7..].to_string()).collect::<Vec<_>>())
        .collect();
    v.sort();
    v.dedup();
    v
}
fn click_fold(h: &mut H, title: &str, nth: usize) {
    let p = h.query_all_by_role(egui::accesskit::Role::DisclosureTriangle).filter(|n| {
        use egui_kittest::kittest::NodeT;
        n.accesskit_node().label().is_some_and(|l| l.contains(title))
    }).nth(nth).unwrap_or_else(|| panic!("test setup: no fold {title}")).rect().left_center() + vec2(6.0, 0.0);
    clicks(h, p, 1);
    at_rest(h);
}
/// A page in the reading view.
fn page(files: Vec<PathBuf>) -> H {
    let mut h = open60(files);
    h.state_mut().active = 0;
    h.state_mut().doc_mut().md_reading = true;
    at_rest(&mut h);
    h
}
/// Changes the text the way a user does: plain text, and back to the page.
fn edit(h: &mut H, f: impl Fn(&str) -> String) {
    press(h, C, Key::E);
    assert!(!h.state().doc().md_reading, "test setup");
    let new = f(&text(h));
    // Only what is different, as when typing.
    let old = text(h);
    let (o, n): (Vec<char>, Vec<char>) = (old.chars().collect(), new.chars().collect());
    let head = o.iter().zip(&n).take_while(|(a, b)| a == b).count();
    let tail = o[head..].iter().rev().zip(n[head..].iter().rev()).take_while(|(a, b)| a == b).count();
    h.state_mut().doc_mut().select(head, o.len() - tail);
    h.state_mut().doc_mut().insert_block(&n[head..n.len() - tail].iter().collect::<String>());
    h.run_steps(2);
    press(h, C, Key::E);
    at_rest(h);
    assert_eq!(text(h), new, "test setup");
}
#[test]
fn z2_an_open_fold_stays_open_when_something_is_added_above() {
    for callout in [false, true] {
        let md = format!("Top.\n\n{}{}{}", fold("A", callout), fold("B", callout), fold("C", callout));
        let mut h = page(vec![file("z2a", "a.md", &md)]);
        click_fold(&mut h, "Fold B", 0);
        assert_eq!(opened(&h), ["B"], "test setup");
        edit(&mut h, |t| format!("New text.\n\n{t}"));
        assert_eq!(opened(&h), ["B"], "callouts {callout}: a paragraph added at the top");
        edit(&mut h, |t| t.replace("New text.\n\nTop.\n\n", ""));
        assert_eq!(opened(&h), ["B"], "callouts {callout}: two removed");
        edit(&mut h, |t| format!("{}{t}", fold("N", callout)));
        assert_eq!(opened(&h), ["B"], "callouts {callout}: another fold added above");
        edit(&mut h, |t| t.replace(&fold("A", callout), ""));
        assert_eq!(opened(&h), ["B"], "callouts {callout}: the fold above removed");
    }
}
#[test]
fn z2_a_closed_fold_stays_closed() {
    let md = (0..3).map(|i| format!("<details open><summary>Fold {i}</summary>\n\ninside-{i}\n\n</details>\n\n> [!TIP]+ Tip {i}\n> inside-t{i}\n\n")).collect::<String>();
    let mut h = page(vec![file("z2b", "a.md", &md)]);
    click_fold(&mut h, "Fold 1", 0);
    click_fold(&mut h, "Tip 1", 0);
    assert_eq!(opened(&h), ["0", "2", "t0", "t2"], "test setup");
    edit(&mut h, |t| format!("New text.\n\n{t}"));
    assert_eq!(opened(&h), ["0", "2", "t0", "t2"]);
}
#[test]
fn z2_the_file_is_changed_by_another_program() {
    let md: String = ["A", "B", "C"].iter().map(|n| fold(n, false)).collect();
    let p = file("z2c", "a.md", &md);
    let mut h = page(vec![p.clone()]);
    click_fold(&mut h, "Fold B", 0);
    assert_eq!(opened(&h), ["B"], "test setup");
    std::fs::write(&p, format!("More.\n\n{md}")).unwrap();
    assert!(wait(&mut h, |h| text(h).starts_with("More.")), "test setup: not read again");
    at_rest(&mut h);
    assert_eq!(opened(&h), ["B"]);
}
#[test]
fn z2_related_changed_behind_another_tab() {
    let md: String = ["A", "B", "C"].iter().map(|n| fold(n, false)).collect();
    let (a, b) = (file("z2d", "a.md", &md), file("z2d", "b.md", fold("X", false) + "Other.\n"));
    let mut h = page(vec![a.clone(), b.clone()]);
    click_fold(&mut h, "Fold B", 0);
    show_tab(&mut h, &b);
    h.state_mut().doc_mut().md_reading = true;
    at_rest(&mut h);
    std::fs::write(&a, format!("More.\n\n{md}")).unwrap();
    assert!(wait(&mut h, |h| h.state().docs[0].rope.to_string().starts_with("More.")), "test setup: not read again");
    show_tab(&mut h, &a);
    at_rest(&mut h);
    assert_eq!(opened(&h), ["B"]);
}
/// Looked at again only after changes in more than one place.
#[test]
fn z2_changed_above_and_below() {
    for callout in [false, true] {
        let md: String = ["A", "B", "C"].iter().map(|n| fold(n, callout)).collect();
        let mut h = page(vec![file("z2i", "a.md", &md)]);
        click_fold(&mut h, "Fold B", 0);
        press(&mut h, C, Key::E);
        press(&mut h, C, Key::Home);
        type_str(&mut h, "New text.\n\n");
        press(&mut h, C, Key::End);
        type_str(&mut h, "\nMore text.\n");
        press(&mut h, C, Key::E);
        at_rest(&mut h);
        assert_eq!(opened(&h), ["B"], "callouts {callout}");
    }
}
/// Folds within folds: something is added above, and inside.
#[test]
fn z2_folds_within_folds() {
    let inner = |n: &str| fold(n, false);
    let md = format!("<details><summary>Fold A</summary>\n\nWords.\n\n{}{}</details>\n\n> [!NOTE]- Fold Z\n> inside-Z\n", inner("A1"), inner("A2"));
    let mut h = page(vec![file("z2e", "a.md", &md)]);
    click_fold(&mut h, "Fold A", 0);
    click_fold(&mut h, "Fold A2", 0);
    assert_eq!(opened(&h), ["A2"], "test setup");
    let mut bad = Vec::new();
    edit(&mut h, |t| t.replace("Words.", "Words.\n\n- [ ] a task"));
    if opened(&h) != ["A2"] {
        bad.push(format!("a task added inside: {:?}", opened(&h)));
    }
    edit(&mut h, |t| t.replace("\n\n- [ ] a task", ""));
    edit(&mut h, |t| format!("New text.\n\n{t}"));
    if opened(&h) != ["A2"] {
        bad.push(format!("a paragraph added above: {:?}", opened(&h)));
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// The same title more than once: the second stays the second.
#[test]
fn z2_the_same_title_twice() {
    let one = |i: usize| format!("## Part {i}\n\n<details><summary>Fold more</summary>\n\ninside-{i}\n\n</details>\n\n");
    let mut h = page(vec![file("z2f", "a.md", one(1) + &one(2) + &one(3))]);
    click_fold(&mut h, "Fold more", 1);
    assert_eq!(opened(&h), ["2"], "test setup");
    edit(&mut h, |t| format!("New text.\n\n{t}"));
    assert_eq!(opened(&h), ["2"]);
}
#[test]
fn z2_guard_other_changes() {
    for callout in [false, true] {
        let md: String = ["A", "B", "C"].iter().map(|n| fold(n, callout)).collect();
        let (a, b) = (file("z2g", "a.md", &md), file("z2g", "b.md", &md));
        let mut h = page(vec![a.clone(), b.clone()]);
        click_fold(&mut h, "Fold B", 0);
        let ok = |h: &H, what: &str| assert_eq!(opened(h), ["B"], "callouts {callout}: {what}");
        ok(&h, "test setup");
        edit(&mut h, |t| format!("{t}\n\nAt the end.\n"));
        ok(&h, "added below");
        edit(&mut h, |t| t.replace("inside-B", "inside-B and more"));
        ok(&h, "changed inside");
        edit(&mut h, |t| t.replace("Fold C", "Fold D"));
        ok(&h, "another title");
        // The same page in another file has folds of its own.
        show_tab(&mut h, &b);
        h.state_mut().doc_mut().md_reading = true;
        at_rest(&mut h);
        assert_eq!(opened(&h), [""; 0], "opened in another file");
        show_tab(&mut h, &a);
        at_rest(&mut h);
        ok(&h, "another tab and back");
        click_fold(&mut h, "Fold B", 0);
        assert_eq!(opened(&h), [""; 0], "closed by a click");
        edit(&mut h, |t| format!("New.\n\n{t}"));
        assert_eq!(opened(&h), [""; 0]);
    }
}
/// The title of the open fold is changed: it is still the same fold.
#[test]
fn z2_guard_a_changed_title() {
    let md: String = ["A", "B", "C"].iter().map(|n| fold(n, false)).collect();
    let mut h = page(vec![file("z2h", "a.md", &md)]);
    click_fold(&mut h, "Fold B", 0);
    edit(&mut h, |t| t.replace("Fold B", "Fold Better"));
    assert_eq!(opened(&h), ["B"]);
}

// ------------------------------------------------------------------ 3: what a page shows of other files

fn sees(h: &H, s: &str) -> bool {
    h.query_all_by_label_contains(s).next().is_some()
}
/// The user was in another window and comes back.
fn away_and_back(h: &mut H) {
    h.event(egui::Event::WindowFocused(false));
    h.run_steps(5);
    h.event(egui::Event::WindowFocused(true));
    h.run_steps(5);
}
fn png(path: &std::path::Path, side: u32) {
    image::RgbImage::from_pixel(side, side, image::Rgb([200, 30, 30])).save(path).unwrap();
}
/// How high the first picture on the page is.
fn picture(h: &H) -> f32 {
    shapes(h).iter().map(|s| match s {
        egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => m.calc_bounds().height(),
        egui::Shape::Rect(r) if r.brush.as_ref().is_some_and(|b| b.fill_texture_id != egui::TextureId::default()) => r.rect.height(),
        _ => 0.0,
    }).fold(0.0, f32::max)
}
#[test]
fn z3_an_embedded_note_is_changed_in_another_tab() {
    let (a, b) = (file("z3a", "a.md", "# Page\n\n![[b]]\n\nEnd.\n"), file("z3a", "b.md", "first version\n"));
    let mut h = page(vec![a.clone(), b.clone()]);
    assert!(sees(&h, "first version"), "test setup");
    for (old, new) in [("first version", "second version"), ("second version", "third version")] {
        show_tab(&mut h, &b);
        press(&mut h, C, Key::A);
        type_str(&mut h, &format!("{new}\n"));
        press(&mut h, C, Key::S);
        assert_eq!(std::fs::read_to_string(&b).unwrap(), format!("{new}\n"), "test setup");
        show_tab(&mut h, &a);
        assert!(wait(&mut h, |h| sees(h, new) && !sees(h, old)), "still the {old}");
    }
}
#[test]
fn z3_changed_by_another_program() {
    // `b` holds `c`, which is in no tab either.
    let a = file("z3b", "a.md", "# Page\n\n![[b]]\n\nEnd.\n");
    let (b, c) = (file("z3b", "b.md", "first version\n\n![[c]]\n"), file("z3b", "c.md", "inner one\n"));
    let mut h = page(vec![a]);
    assert!(sees(&h, "first version") && sees(&h, "inner one"), "test setup");
    std::fs::write(&b, "second version\n\n![[c]]\n").unwrap();
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| sees(h, "second version")), "the note in the page");
    std::fs::write(&c, "inner number two\n").unwrap();
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| sees(h, "inner number two")), "the note in the note");
}
/// Both windows are side by side: the file of the page itself is read again
/// within about a second, too.
#[test]
fn z3_related_changed_while_looking_at_it() {
    let (a, b) = (file("z3c", "a.md", "# Page\n\n![[b]]\n\nEnd.\n"), file("z3c", "b.md", "first version\n"));
    let mut h = page(vec![a]);
    std::fs::write(&b, "second version\n").unwrap();
    assert!(wait(&mut h, |h| sees(h, "second version")));
}
#[test]
fn z3_made_later() {
    let a = file("z3d", "a.md", "# Page\n\n![[later]]\n\n![pic](p.png)\n\n![[deep]]\n\nEnd.\n");
    let mut h = page(vec![a.clone()]);
    assert!(sees(&h, "not found"), "test setup");
    std::fs::write(a.with_file_name("later.md"), "made later\n").unwrap();
    png(&a.with_file_name("p.png"), 90);
    // Found by its name in the folders below.
    std::fs::create_dir_all(a.with_file_name("sub")).unwrap();
    std::fs::write(a.with_file_name("sub").join("deep.md"), "made deeper\n").unwrap();
    away_and_back(&mut h);
    let right = |h: &H| (picture(h) - 90.0).abs() < 2.0;
    wait(&mut h, |h| sees(h, "made later") && right(h));
    let mut bad = Vec::new();
    if !sees(&h, "made later") {
        bad.push("the note");
    }
    if !right(&h) {
        bad.push("the picture");
    }
    if !sees(&h, "made deeper") {
        bad.push("the note in a folder");
    }
    assert!(bad.is_empty(), "not shown: {bad:?}");
}
#[test]
fn z3_a_picture_is_changed() {
    let a = file("z3e", "a.md", "# Page\n\n![pic](p.png)\n\nEnd.\n");
    png(&a.with_file_name("p.png"), 60);
    let mut h = page(vec![a.clone()]);
    assert!(wait(&mut h, |h| (picture(h) - 60.0).abs() < 2.0), "test setup: {}", picture(&h));
    // The time of a file may be kept in whole seconds.
    std::thread::sleep(Duration::from_millis(1100));
    png(&a.with_file_name("p.png"), 120);
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| (picture(h) - 120.0).abs() < 2.0), "still the old one: {}", picture(&h));
}
#[test]
fn z3_deleted() {
    let (a, b) = (file("z3f", "a.md", "# Page\n\n![[b]]\n\nEnd.\n"), file("z3f", "b.md", "first version\n"));
    let mut h = page(vec![a]);
    assert!(sees(&h, "first version"), "test setup");
    std::fs::remove_file(b).unwrap();
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| !sees(h, "first version")), "a deleted note is still shown");
    assert!(sees(&h, "End."));
}
/// A link is looked up when it is clicked.
#[test]
fn z3_guard_a_link_to_a_note_made_later() {
    let a = file("z3g", "a.md", "[[later]]\n");
    let mut h = page(vec![a.clone()]);
    std::fs::write(a.with_file_name("later.md"), "made later\n").unwrap();
    let p = h.query_all_by_label_contains("later").last().expect("test setup: no link").rect().left_center() + vec2(8.0, 0.0);
    clicks(&mut h, p, 1);
    h.run_steps(5);
    assert_eq!(h.state().doc().title(), "later.md");
}
/// Whatever is read again: the page stays where it is, and so do the folds.
#[test]
fn z3_guard_the_page_keeps_its_place() {
    let part = |i: usize| format!("## Part {i}\n\n{}\n\n<details><summary>Fold {i}</summary>\n\ninside-{i}\n\n</details>\n\n", "Some words of text here. ".repeat(5 + i * 7 % 30));
    let md = format!("![[b]]\n\n{}", (0..40).map(part).collect::<String>());
    let (a, b) = (file("z3h", "a.md", &md), file("z3h", "b.md", "first version\n"));
    let mut h = page(vec![a.clone(), b.clone()]);
    h.state_mut().md_preview.go_to("part-20");
    at_rest(&mut h);
    click_fold(&mut h, "Fold 20", 0);
    let y = |h: &H| h.query_all_by_label_contains("Part 20").map(|n| n.rect().top()).next().unwrap_or(-1.0);
    let was = y(&h);
    assert!(was > 60.0 && opened(&h) == ["20"], "test setup: {was} {:?}", opened(&h));
    let ok = |h: &H, what: &str| assert!((y(h) - was).abs() < 6.0 && opened(h) == ["20"], "{what}: Part 20 at {} instead of {was}, open: {:?}", y(h), opened(h));
    // Longer than before, above what is seen.
    std::fs::write(&b, "second version\n\n".repeat(30)).unwrap();
    away_and_back(&mut h);
    settle(&mut h, 1500);
    at_rest(&mut h);
    ok(&h, "changed by another program");
    show_tab(&mut h, &b);
    settle(&mut h, 300);
    press(&mut h, C, Key::A);
    type_str(&mut h, "short\n");
    press(&mut h, C, Key::S);
    show_tab(&mut h, &a);
    settle(&mut h, 300);
    at_rest(&mut h);
    ok(&h, "changed in another tab");
}
/// Looking for changes must cost nothing: the page is not made again and
/// again, also with files that are not there.
#[test]
fn z3_guard_a_page_at_rest_costs_nothing() {
    let md = format!("![[big]]\n\n![[nowhere]]\n\n![x](missing.png)\n\n{}", "Words **of** text and `code`.\n\n".repeat(4000));
    let a = file("z3i", "a.md", &md);
    file("z3i", "big.md", "More **words** of `text`.\n\n".repeat(20));
    for i in 0..60 {
        file(&format!("z3i/d{i}"), "x.txt", "x");
    }
    let mut h = open60(vec![a]);
    h.state_mut().doc_mut().md_reading = true;
    h.step();
    h.step();
    let t = Instant::now();
    h.state_mut().doc_mut().revision += 1;
    h.step();
    let build = t.elapsed();
    at_rest(&mut h);
    let frames = |h: &mut H, n: usize| {
        let mut v: Vec<Duration> = (0..n).map(|_| {
            std::thread::sleep(Duration::from_millis(10));
            let t = Instant::now();
            h.step();
            t.elapsed()
        }).collect();
        v.sort();
        v
    };
    let v = frames(&mut h, 130);
    eprintln!("made in {build:?}; at rest {:?}, slowest {:?}", v[65], v[129]);
    let made = v.iter().filter(|t| **t > build / 2).count();
    assert!(made <= 2, "{made} of 130 frames took as long as making the page ({build:?})");
}

// ------------------------------------------------------------------ 4: the computer pauses

/// This thread stands still for a moment, using no processor time, as when
/// other programs are busy or memory comes back from the disk.
mod stall {
    use super::*;
    static MS: AtomicUsize = AtomicUsize::new(0);
    static BUSY: AtomicBool = AtomicBool::new(false);
    static HITS: AtomicUsize = AtomicUsize::new(0);
    extern "C" fn stop(_: libc::c_int) {
        if BUSY.load(Ordering::SeqCst) {
            HITS.fetch_add(1, Ordering::SeqCst);
        }
        let ms = MS.load(Ordering::SeqCst) as i64;
        let mut t = libc::timespec { tv_sec: ms / 1000, tv_nsec: ms % 1000 * 1_000_000 };
        // SAFETY: nanosleep may be called in a signal handler.
        unsafe { while libc::nanosleep(&t, &mut t) != 0 {} }
    }
    /// Runs `f`, which is stopped once for `ms`, `after` it began. False: it
    /// was over before that.
    pub fn during<R>(ms: usize, after: Duration, f: impl FnOnce() -> R) -> (R, bool) {
        MS.store(ms, Ordering::SeqCst);
        HITS.store(0, Ordering::SeqCst);
        // SAFETY: a handler that only sleeps, sent to this thread, which waits
        // for the one that sends it.
        let me = unsafe {
            let mut a: libc::sigaction = std::mem::zeroed();
            a.sa_sigaction = stop as extern "C" fn(libc::c_int) as usize;
            a.sa_flags = libc::SA_RESTART;
            assert_eq!(libc::sigaction(libc::SIGUSR2, &a, std::ptr::null_mut()), 0);
            libc::pthread_self()
        } as usize;
        std::thread::scope(|s| {
            BUSY.store(true, Ordering::SeqCst);
            s.spawn(move || {
                std::thread::sleep(after);
                unsafe { libc::pthread_kill(me as libc::pthread_t, libc::SIGUSR2) };
            });
            let r = f();
            BUSY.store(false, Ordering::SeqCst);
            (r, HITS.load(Ordering::SeqCst) > 0)
        })
    }
}
/// Ordinary code, but with long lines, so that nearly all of the time is
/// spent within a line.
fn code(lines: usize) -> String {
    let one = "let a = foo(1, \"two\", 'c') + bar[3]; /* four */ ";
    format!("{}\n", one.repeat(60)).repeat(lines)
}
fn coloured(d: &mut Document, a: usize, b: usize) -> bool {
    for _ in 0..200 {
        let rope = d.rope.clone();
        let (v, pending) = d.hl.spans(&rope, a, b, Instant::now() + Duration::from_secs(2));
        if !pending {
            return v.iter().all(|l| l.as_ref().is_some_and(|l| l.len() > 3));
        }
    }
    false
}
fn rust(t: &str) -> Document {
    highlight::start_loading_blocking();
    let mut d = Document::from_text(t.into(), None, "x".into());
    d.hl.set_syntax(Some("Rust".into()));
    d
}
/// Stops the work once in each of some tries, at different moments.
fn paused(ms: usize, make: impl Fn() -> Document, a: usize, b: usize) {
    // How long it takes; the patterns are built the first time.
    assert!(coloured(&mut make(), a, b), "test setup");
    let mut d = make();
    let t = Instant::now();
    assert!(coloured(&mut d, a, b), "test setup");
    let all = t.elapsed();
    let mut hits = 0;
    for k in 0..12 {
        let mut d = make();
        let (_, hit) = stall::during(ms, all * (1 + k % 4) as u32 / 6, || coloured(&mut d, a, b));
        if hit {
            hits += 1;
            assert!(coloured(&mut d, a, b), "one pause of {ms} ms (work of {all:?}): the colours are gone for good");
            if hits == 2 {
                return;
            }
        }
    }
    assert!(hits > 0, "test setup: never stopped in time (work of {all:?})");
}
#[test]
fn z4_a_pause_does_not_switch_the_colours_off() {
    let t = code(40);
    paused(400, || rust(&t), 0, 40);
}
#[test]
fn z4_a_pause_after_a_jump() {
    let t = format!("{}{}", "a\n".repeat(21_000), code(35));
    paused(700, || rust(&t), 21_005, 21_035);
}
/// Lines above, that were passed before but not kept.
#[test]
fn z4_a_pause_when_scrolling_back() {
    let t = code(36);
    let make = || {
        let mut d = rust(&t);
        assert!(coloured(&mut d, 32, 36), "test setup");
        d
    };
    paused(700, make, 0, 24);
}
/// In the window: the text has colours again after the pause.
#[test]
fn z4_a_pause_while_a_file_is_opened() {
    let mut h = open60(vec![file("z4d", "a.rs", code(200)), file("z4d", "b.txt", "x")]);
    let (a, b) = (h.state().docs[0].path.clone().unwrap(), h.state().docs[1].path.clone().unwrap());
    let colours = |h: &H| {
        let theme = &h.state().theme;
        let mut v: Vec<Color32> = shapes(h).iter().filter_map(|s| if let egui::Shape::Text(t) = s { t.galley.job.sections.first().map(|s| s.format.color) } else { None }).filter(|c| theme.syntax[1..].contains(c)).collect();
        v.sort_by_key(|c| c.to_array());
        v.dedup();
        v.len()
    };
    show_tab(&mut h, &a);
    assert!(wait(&mut h, |h| colours(h) > 2), "test setup: no colours");
    let mut hits = 0;
    for k in 0..12 {
        show_tab(&mut h, &b);
        let d = Document::open(&a).unwrap();
        h.state_mut().docs[0] = d;
        h.state_mut().active = 0;
        let (_, hit) = stall::during(400, Duration::from_millis(5 + k), || h.step());
        if hit {
            hits += 1;
            assert!(wait(&mut h, |h| colours(h) > 2), "no colours after a pause of 0.4 s");
        }
        if hits == 5 {
            return;
        }
    }
    assert!(hits > 0, "test setup: never stopped in time");
}
/// A line that really takes that long is shown plain, and typing stays quick.
#[test]
fn z4_guard_a_slow_line_does_not_stop_typing() {
    // More than a second for each, on a quick computer.
    let slow = "\\".repeat(8000);
    let mut h = open60(vec![file("z4e", "a.vim", format!("set a\n{slow}\n{slow}\n{slow}\nset b\n"))]);
    let t = Instant::now();
    h.run_steps(30);
    let first = t.elapsed();
    assert_eq!(h.state().doc().hl.syntax.as_deref(), Some("VimL"), "test setup");
    press(&mut h, C, Key::Home);
    let mut v: Vec<Duration> = (0..20).map(|_| {
        let t = Instant::now();
        type_str(&mut h, "x");
        t.elapsed()
    }).collect();
    v.sort();
    eprintln!("30 frames {first:?}; a letter {:?}, slowest {:?}, gave up {}", v[10], v[19], h.state().doc().hl.too_slow);
    assert!(first < Duration::from_secs(4), "{first:?}");
    assert!(v[10] < Duration::from_millis(150), "a letter takes {:?}", v[10]);
}

// ------------------------------------------------------------------ 7: a click right after the wheel

/// The page still slides a little; the mouse does not move.
#[test]
fn z7_a_click_right_after_the_wheel_selects_nothing() {
    let t: String = (0..500).map(|i| format!("line {i:03} alpha beta gamma\n")).collect();
    let mut bad = Vec::new();
    for gap in [1, 2, 3, 4, 5, 6, 8] {
        let mut h = open60(vec![file("z7a", "a.txt", &t)]);
        let p = pos2(300.0, 400.0);
        mouse(&mut h, p, None);
        h.run_steps(5);
        h.event(egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta: vec2(0.0, -3.0), phase: egui::TouchPhase::Move, modifiers: N, source: egui::MouseWheelSource::Wheel });
        h.run_steps(gap);
        h.event(btn(p, true));
        h.run_steps(5);
        h.event(btn(p, false));
        h.run_steps(20);
        if !selected(&h).is_empty() {
            bad.push(format!("{} ms after the wheel: {:?}", gap * 16, selected(&h)));
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
