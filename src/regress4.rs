//! Proofs for round 4, driven through the real window (headless) where it matters.
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{H, beautify, damaged, file, open, settle, with_settings};
use super::*;
use crate::fonts;
use crate::search::{Query, SearchState, replace_all};
use egui::FontFamily;
use egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use std::time::Instant;

// ------------------------------------------------------------------ 1: variable fonts

type Tables = Vec<([u8; 4], Vec<u8>)>;

fn be(b: &[u8], at: usize, n: usize) -> usize {
    b[at..at + n].iter().fold(0, |v, x| v << 8 | *x as usize)
}
/// A font egui brings along, so that no test depends on what is installed.
fn bundled(name: &str) -> Vec<u8> {
    egui::FontDefinitions::default().font_data[name].bytes().to_vec()
}
fn tables(font: &[u8]) -> Tables {
    let one = |i: usize| {
        let e = 12 + i * 16;
        let at = be(font, e + 8, 4);
        (font[e..e + 4].try_into().unwrap(), font[at..at + be(font, e + 12, 4)].to_vec())
    };
    (0..be(font, 4, 2)).map(one).collect()
}
/// The font as it stands in a file, starting at `start`.
fn sfnt(t: &Tables, start: usize) -> Vec<u8> {
    let mut head = vec![0, 1, 0, 0];
    head.extend((t.len() as u16).to_be_bytes());
    head.extend([0; 6]);
    let mut data = Vec::new();
    let first = start + 12 + 16 * t.len();
    for (tag, d) in t {
        head.extend(tag);
        head.extend([0; 4]);
        head.extend(((first + data.len()) as u32).to_be_bytes());
        head.extend((d.len() as u32).to_be_bytes());
        data.extend(d);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    head.extend(data);
    head
}
/// Several fonts in one file.
fn collection(fonts: &[Tables]) -> Vec<u8> {
    let mut out = b"ttcf\x00\x01\x00\x00".to_vec();
    out.extend((fonts.len() as u32).to_be_bytes());
    let mut data = Vec::new();
    let first = 12 + 4 * fonts.len();
    for f in fonts {
        let start = first + data.len();
        out.extend((start as u32).to_be_bytes());
        data.extend(sfnt(f, start));
    }
    out.extend(data);
    out
}
/// Makes a font variable: letters get wider with the weight (100 to 900).
/// `normal` is the weight it has without being told one.
fn variable(font: &[u8], normal: u16) -> Tables {
    let mut t = tables(font);
    let glyphs = be(&t.iter().find(|t| &t.0 == b"maxp").unwrap().1, 4, 2);
    t.iter_mut().find(|t| &t.0 == b"OS/2").unwrap().1[4..6].copy_from_slice(&normal.to_be_bytes());
    let mut put = |tag: &[u8; 4], words: &[u16]| t.push((*tag, words.iter().flat_map(|w| w.to_be_bytes()).collect()));
    // One axis and a named instance for every 100. Name 2 is the style's.
    let mut fvar = vec![1, 0, 16, 2, 1, 20, 9, 8];
    fvar.extend([u16::from_be_bytes(*b"wg"), u16::from_be_bytes(*b"ht"), 100, 0, normal, 0, 900, 0, 0, 2]);
    (1..10).for_each(|w| fvar.extend([2, 0, w * 100, 0]));
    put(b"fvar", &fvar);
    // The outlines stay the same ...
    let mut gvar = vec![1, 0, 1, 0, 0, 20, glyphs as u16, 0, 0, 20 + 2 * (glyphs as u16 + 1)];
    gvar.extend(vec![0; glyphs + 1]);
    put(b"gvar", &gvar);
    // ... only the width changes, by up to 1000 units for every letter.
    put(b"HVAR", &[1, 0, 0, 20, 0, 52, 0, 0, 0, 0, 1, 0, 12, 1, 0, 22, 1, 1, 0, 0x4000, 0x4000, 1, 1, 1, 0, 1000, 0, 1, 0]);
    t.sort_by_key(|t| t.0);
    t
}
/// A system whose only fonts are these. False if there is no fontconfig that uses them.
fn only_fonts(folder: &str, files: &[(&str, Vec<u8>)], family: &str) -> bool {
    let d = file(folder, "fonts.conf", "").parent().unwrap().to_path_buf();
    for (n, b) in files {
        file(&format!("{folder}/fonts"), n, b);
    }
    let alias = |f: &str| format!("<alias binding=\"same\"><family>{f}</family><prefer><family>{family}</family></prefer></alias>");
    let conf = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE fontconfig SYSTEM \"fonts.dtd\"><fontconfig><dir>{0}/fonts</dir><cachedir>{0}/cache</cachedir>{1}{2}</fontconfig>",
        d.display(),
        alias("sans-serif"),
        alias("monospace")
    );
    std::fs::write(d.join("fonts.conf"), conf).unwrap();
    // SAFETY: every test runs in its own process, before any thread of the editor.
    unsafe { std::env::set_var("FONTCONFIG_FILE", d.join("fonts.conf")) };
    let found = |p: &str| {
        let o = std::process::Command::new("fc-match").args(["-f", "%{file}", p]).output();
        o.is_ok_and(|o| String::from_utf8_lossy(&o.stdout).starts_with(&*d.to_string_lossy()))
    };
    found("sans-serif") && found("sans-serif:bold") && found("monospace")
}
/// Width of some text in the ordinary, the bold and the bold monospace font.
fn widths() -> [f32; 3] {
    let ctx = egui::Context::default();
    fonts::install(&ctx);
    let mut ready = false;
    for _ in 0..5 {
        ctx.run_ui(Default::default(), |ui| ready = fonts::ensure_styles(ui.ctx())).textures_delta.clear();
    }
    assert!(ready, "test setup");
    let w = |f: FontFamily| ctx.fonts_mut(|x| x.layout_no_wrap("mmmmmmmm".into(), FontId::new(20.0, f), Color32::WHITE).size().x);
    [w(FontFamily::Proportional), w(FontFamily::Name(fonts::BOLD.into())), w(FontFamily::Name(fonts::MONO_BOLD.into()))]
}

#[test]
fn u1_the_reading_view_opens_with_a_variable_font() {
    if !only_fonts("u1a", &[("V.ttf", sfnt(&variable(&bundled("Hack"), 400), 0))], "Hack") {
        return;
    }
    let mut h = open(vec![file("u1a", "a.md", "# Title\n\n**bold** *slanted* ***both*** `code` **`all`**\n")]);
    h.state_mut().doc_mut().md_reading = true;
    settle(&mut h, 200);
    assert!(h.query_by_label("Title").is_some());
}

#[test]
fn u1_bold_text_is_bold_with_a_variable_font() {
    if !only_fonts("u1b", &[("V.ttf", sfnt(&variable(&bundled("Hack"), 400), 0))], "Hack") {
        return;
    }
    let [normal, bold, mono] = widths();
    assert!(bold > normal * 1.2 && mono > normal * 1.2, "normal {normal}, bold {bold}, monospace {mono}");
}

/// Some variable fonts are thin unless told otherwise (Noto Sans CJK). There
/// the ordinary text has a number like that as well, at the start already.
#[test]
fn u1_related_the_editor_starts_with_a_font_that_is_thin_by_itself() {
    if !only_fonts("u1c", &[("V.ttf", sfnt(&variable(&bundled("Hack"), 100), 0))], "Hack") {
        return;
    }
    let h = open(vec![file("u1c", "a.txt", "text\n")]);
    drop(h);
    let [normal, bold, _] = widths();
    // Units: 1233 when thin, 1233 + 375 as it should be, 2048 to the size.
    let thin = 8.0 * 20.0 * 1233.0 / 2048.0;
    assert!(normal > thin * 1.2 && bold > normal * 1.1, "thin {thin}, normal {normal}, bold {bold}");
}

/// Both numbers at once: the font in the file and the named weight.
#[test]
fn u1_related_a_variable_font_in_a_collection() {
    let c = collection(&[tables(&bundled("Ubuntu-Light")), variable(&bundled("Hack"), 400)]);
    if !only_fonts("u1d", &[("C.ttc", c)], "Hack") {
        return;
    }
    let [normal, bold, _] = widths();
    let hack = 8.0 * 20.0 * 1233.0 / 2048.0;
    assert!((normal - hack).abs() < 8.0 && bold > normal * 1.2, "expected {hack}, normal {normal}, bold {bold}");
}

/// The number of a font in a collection must stay.
#[test]
fn u1_guard_the_right_font_of_a_collection() {
    let c = collection(&[tables(&bundled("Ubuntu-Light")), tables(&bundled("Hack"))]);
    if !only_fonts("u1e", &[("C.ttc", c)], "Hack") {
        return;
    }
    let [normal, bold, mono] = widths();
    let hack = 8.0 * 20.0 * 1233.0 / 2048.0;
    assert!([normal, bold, mono].iter().all(|w| (w - hack).abs() < 8.0), "expected {hack}, got {normal} {bold} {mono}");
}

/// fontconfig reads kinds of files that egui does not, whatever their name is.
#[test]
fn u1_related_a_font_that_cannot_be_read_is_left_out() {
    // WOFF, without compression.
    let t = tables(&bundled("Hack"));
    let plain = sfnt(&t, 0);
    let mut dir = Vec::new();
    let mut data = Vec::new();
    for (tag, d) in &t {
        dir.extend(tag);
        for n in [44 + 20 * t.len() + data.len(), d.len(), d.len(), 0] {
            dir.extend((n as u32).to_be_bytes());
        }
        data.extend(d);
        data.resize(data.len().next_multiple_of(4), 0);
    }
    let mut w = b"wOFF\x00\x01\x00\x00".to_vec();
    w.extend(((44 + dir.len() + data.len()) as u32).to_be_bytes());
    w.extend((t.len() as u16).to_be_bytes());
    w.extend([0, 0]);
    w.extend((plain.len() as u32).to_be_bytes());
    w.extend([0; 24]);
    w.extend(dir);
    w.extend(data);
    if !only_fonts("u1f", &[("W.ttf", w)], "Hack") {
        return;
    }
    let [normal, bold, mono] = widths();
    assert!(normal > 0.0 && bold > 0.0 && mono > 0.0);
}

// ------------------------------------------------------------------ 2: jumps on a page with empty blocks

/// Waits until every height is known and the jump is over.
fn at_rest(h: &mut H) {
    let t = Instant::now();
    h.run_steps(3);
    while !h.state().md_preview.settled() && t.elapsed().as_secs() < 8 {
        h.run_steps(3);
    }
    h.run_steps(10);
}
/// Where the heading "Goal" is after a click on "go", with `before` and `after` around it.
fn jump(name: &str, before: &str, after: usize, wait: bool) -> f32 {
    let end: String = (0..after).map(|i| format!("Text {i}\n\n")).collect();
    let mut h = open(vec![file("u2", name, format!("[go](#target)\n\n{before}<a name=\"target\"></a>\n\n## Goal\n\n{end}"))]);
    h.state_mut().doc_mut().md_reading = true;
    h.run_steps(3);
    if wait {
        at_rest(&mut h);
    }
    h.get_by_role_and_label(Role::Link, "go").click();
    at_rest(&mut h);
    h.query_by_label("Goal").map_or(f32::NAN, |n| n.rect().top())
}
fn anchors(n: usize, with: &str) -> String {
    (0..n).map(|i| format!("{}\n\n## Function {i}\n\nSome text.\n\n", with.replace('#', &i.to_string()))).collect()
}

#[test]
fn u2_a_link_reaches_its_heading_past_many_anchors() {
    let y = jump("a.md", &anchors(100, "<a name=\"f#\"></a>"), 80, true);
    assert!((60.0..300.0).contains(&y), "the heading is at {y}, not at the top");
}

#[test]
fn u2_the_same_before_the_page_is_measured() {
    let y = jump("b.md", &anchors(100, "<a id=\"f#\"></a>"), 80, false);
    assert!((60.0..300.0).contains(&y), "the heading is at {y}, not at the top");
}

#[test]
fn u2_guard_pages_with_few_or_no_anchors() {
    for (name, n, with) in [("c.md", 3, "<a name=\"f#\"></a>"), ("d.md", 60, "Plain #"), ("e.md", 60, "<!-- # -->"), ("f.md", 0, "")] {
        let y = jump(name, &anchors(n, with), 80, true);
        assert!((60.0..300.0).contains(&y), "{name}: the heading is at {y}, not at the top");
    }
}

/// It cannot come to the top there, but has to be on the screen.
#[test]
fn u2_guard_a_heading_at_the_end_of_the_page() {
    for (name, n) in [("g.md", 4), ("h.md", 100)] {
        let y = jump(name, &anchors(n, "<a name=\"f#\"></a>"), 1, true);
        assert!((60.0..700.0).contains(&y), "{name}: the heading is at {y}");
    }
}

#[test]
fn u2_guard_footnotes_and_the_end_key() {
    let t = format!("Word[^1]\n\n{}[^1]: The note.\n", anchors(100, "<a name=\"f#\"></a>"));
    let mut h = open(vec![file("u2", "i.md", t)]);
    h.state_mut().doc_mut().md_reading = true;
    at_rest(&mut h);
    let seen = |h: &H| h.query_by_label_contains("The note.").is_some_and(|n| (60.0..700.0).contains(&n.rect().top()));
    assert!(!seen(&h), "test setup");
    h.get_by_role_and_label(Role::Link, "1").click();
    at_rest(&mut h);
    assert!(seen(&h), "the footnote is not on the screen");
    h.key_press(Key::Home);
    at_rest(&mut h);
    assert!(!seen(&h));
    h.key_press(Key::End);
    at_rest(&mut h);
    assert!(seen(&h), "End does not show the end");
}

// ------------------------------------------------------------------ 3: groups in the replacement

/// Replaces everything, and the first match alone, which must give the same.
fn replaced(text: &str, find: &str, with: &str) -> String {
    let mut d = Document::from_text(text.into(), None, "t".into());
    let query = Query { text: find.into(), case: true, whole_word: false, regex: true };
    let mut s = SearchState::default();
    (s.query, s.replace) = (query, with.into());
    s.refresh(&d);
    let first = s.replacement_for(&d, s.matches[0]);
    let before: String = text.chars().take(s.matches[0].0).collect();
    replace_all(&mut s, &mut d);
    let all = d.rope.to_string();
    assert!(all.starts_with(&format!("{before}{first}")), "one: {first:?}, all: {all:?}");
    all
}

#[test]
fn u3_a_group_followed_by_letters_or_digits() {
    for (with, want) in [("$1_small", "1_small 2_small"), ("$1px", "1px 2px"), ("a$1b$1c", "a1b1c a2b2c"), ("$0_x", "img1_x img2_x"), ("$1é", "1é 2é"), ("$1_$1", "1_1 2_2"), ("$1\\n", "1\n 2\n"), ("$1n", "1n 2n")] {
        assert_eq!(replaced("img1 img2", r"img(\d)", with), want, "{with}");
    }
}

#[test]
fn u3_guard_what_works_stays() {
    for (with, want) in [
        ("$1", "1 2"),
        ("${1}", "1 2"),
        ("${1}_small", "1_small 2_small"),
        ("${1}0", "10 20"),
        ("<$1>-$1.", "<1>-1. <2>-2."),
        ("$0", "img1 img2"),
        ("$$1", "$1 $1"),
        ("$$1_small", "$1_small $1_small"),
        ("$$$1", "$1 $2"),
        ("5$", "5$ 5$"),
        ("$ 1", "$ 1 $ 1"),
        ("$-", "$- $-"),
        ("\\t$1\\n", "\t1\n \t2\n"),
        ("\\\\n", "\\n \\n"),
        ("", " "),
    ] {
        assert_eq!(replaced("img1 img2", r"img(\d)", with), want, "{with}");
    }
    for (with, want) in [("$n", "1 2"), ("${n}", "1 2"), ("${n}_x", "1_x 2_x"), ("$n-$1", "1-1 2-2")] {
        assert_eq!(replaced("img1 img2", r"img(?P<n>\d)", with), want, "{with}");
    }
    // Ten groups: `$10` is the tenth.
    assert_eq!(replaced("abcdefghij", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", "$10$9$1"), "jia");
    assert_eq!(replaced("abcdefghij", "(a)(b)(c)(d)(e)(f)(g)(h)(i)(j)", "${10}${1}0"), "ja0");
    // A group that took no part is empty.
    assert_eq!(replaced("a b", "(a)|(b)", "[$1$2]"), "[a] [b]");
    // Without regular expressions it is just text.
    let mut d = Document::from_text("x x".into(), None, "t".into());
    let mut s = SearchState::default();
    (s.query.text, s.replace) = ("x".into(), "$1_a\\n".into());
    assert_eq!(replace_all(&mut s, &mut d), 2);
    assert_eq!(d.rope.to_string(), "$1_a\\n $1_a\\n");
}

/// PHP, Perl and shell variables: no such group, so it is text.
#[test]
fn u3_related_a_variable_name_is_not_deleted() {
    assert_eq!(replaced("total: 5", r"(\w+): (\d)", "$total = $2;"), "$total = 5;");
    assert_eq!(replaced("cd /home/me/x", "/home/me", "$HOME"), "cd $HOME/x");
    assert_eq!(replaced("cd /home/me/x", "/home/me", "${HOME}"), "cd ${HOME}/x");
}

// ------------------------------------------------------------------ 4: pictures that failed once

/// Answers with an error until told otherwise, on this machine only.
fn picture_server() -> (String, std::sync::Arc<std::sync::atomic::AtomicBool>, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    use std::sync::{Arc, atomic::*};
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/a.svg", l.local_addr().unwrap());
    let (works, asked) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
    let (w, a) = (works.clone(), asked.clone());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { continue };
            let _ = s.read(&mut [0; 4096]);
            a.fetch_add(1, Ordering::SeqCst);
            let body = "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'><rect width='9' height='9'/></svg>";
            let line = if w.load(Ordering::SeqCst) { "200 OK" } else { "503 Service Unavailable" };
            let _ = write!(s, "HTTP/1.1 {line}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        }
    });
    (url, works, asked)
}

#[test]
fn u4_a_picture_that_failed_is_tried_again_when_the_page_is_opened_again() {
    use std::sync::atomic::Ordering::SeqCst;
    let (url, works, asked) = picture_server();
    let page = file("u4", "a.md", format!("Hi\n\n![pic]({url})\n"));
    let other = file("u4", "b.md", "Other\n");
    let (mut h, _) = with_settings(r#"{"web_images": true}"#, vec![page.clone(), other]);
    h.state_mut().active = 0;
    h.state_mut().docs.iter_mut().for_each(|d| d.md_reading = true);
    settle(&mut h, 400);
    assert_eq!(asked.load(SeqCst), 1, "a page that stays open must not ask again and again");
    works.store(true, SeqCst);
    h.state_mut().active = 1;
    settle(&mut h, 100);
    h.state_mut().active = 0;
    settle(&mut h, 400);
    assert_eq!(asked.load(SeqCst), 2, "the picture was not asked for again");
}

#[test]
fn u4_guard_pictures_that_loaded_are_kept() {
    use std::sync::atomic::Ordering::SeqCst;
    let (url, works, asked) = picture_server();
    works.store(true, SeqCst);
    let page = file("u4g", "a.md", format!("Hi\n\n![pic]({url})\n"));
    let other = file("u4g", "b.md", "Other\n");
    let (mut h, _) = with_settings(r#"{"web_images": true}"#, vec![page, other]);
    h.state_mut().docs.iter_mut().for_each(|d| d.md_reading = true);
    // The first time until it is there: that depends on how busy the computer is.
    h.state_mut().active = 0;
    settle(&mut h, 200);
    let t = std::time::Instant::now();
    while !h.state().md_preview.settled() || asked.load(SeqCst) == 0 {
        assert!(t.elapsed().as_secs() < 20, "the picture never came");
        settle(&mut h, 50);
    }
    settle(&mut h, 1500);
    for i in [1, 0, 1, 0] {
        h.state_mut().active = i;
        settle(&mut h, 200);
    }
    assert_eq!(asked.load(SeqCst), 1);
}

// ------------------------------------------------------------------ 5: preprocessor lines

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

#[test]
fn u5_an_else_branch_does_not_count_twice() {
    let t = "int f() {\n#if A\nif (x) {\n#else\nif (y) {\n#endif\ng();\n}\nh();\n}\nint z;\n";
    for lang in ["C", "C++"] {
        assert_eq!((indent_of(lang, t, "g()"), indent_of(lang, t, "h()"), indent_of(lang, t, "int z")), (8, 4, 0), "{lang}");
    }
}

#[test]
fn u5_elif_and_nesting() {
    let t = "int f() {\n#if A\nif (a) {\n#elif B\nif (b) {\n#elif C\n#  ifdef D\nif (d) {\n#  else\nif (e) {\n#  endif\n#else\nif (c) {\n#endif\ng();\n}\n}\nint z;\n";
    assert_eq!((indent_of("C", t, "g()"), indent_of("C", t, "int z")), (8, 0));
}

/// The other way round: a block closed in each branch.
#[test]
fn u5_related_closing_in_each_branch() {
    let t = "int f() {\nif (x) {\ng();\n#ifdef A\na(); }\n#else\nb(); }\n#endif\nh();\n}\nint z;\n";
    assert_eq!((indent_of("C", t, "h()"), indent_of("C", t, "int z")), (4, 0));
}

/// Half a block in a macro belongs to whoever uses the macro.
#[test]
fn u5_related_a_macro_with_half_a_block() {
    let t = "#define BEGIN if (x) {\n#define EACH(i) \\\nfor (;;) { \\\nstep(i);\nint z;\nvoid f() {\ng();\n}\n";
    assert_eq!((indent_of("C", t, "int z"), indent_of("C", t, "g()")), (0, 4));
}

#[test]
fn u5_guard_ordinary_preprocessor_code() {
    let header = "#ifndef A_H\n#define A_H\n#ifdef __cplusplus\nextern \"C\" {\n#endif\nint a(void);\n#ifdef __cplusplus\n}\n#endif\nstruct S {\nint b;\n};\n#endif\n";
    assert_eq!((indent_of("C", header, "struct S"), indent_of("C", header, "int b")), (0, 4));
    // Whole blocks in the branches.
    let t = "int f() {\n#ifdef A\nif (x) {\na();\n}\n#else\nwhile (y) {\nb();\n}\n#endif\nh();\n}\nint z;\n";
    for (mark, n) in [("#ifdef", 0), ("#else", 0), ("if (x)", 4), ("a()", 8), ("while", 4), ("b()", 8), ("h()", 4), ("int z", 0)] {
        assert_eq!(indent_of("C", t, mark), n, "{mark}");
    }
    // Code without an #else, and one without its #if.
    let t = "#if A\nnamespace a {\n#endif\nint b;\n#if A\n}\n#endif\nint z;\n";
    assert_eq!(indent_of("C++", t, "int z"), 0);
    let t = "#else\nint f() {\ng();\n}\n#endif\n#endif\nint z;\n";
    assert_eq!((indent_of("C", t, "g()"), indent_of("C", t, "int z")), (4, 0));
    // A macro over several lines, and a word in a string or comment.
    let t = "#define F(x) do { \\\na(x); \\\n} while (0)\nvoid f() {\n/*\n#else\n*/\ns = \"\\n#else {\";\ng();\n}\nint z;\n";
    assert_eq!((indent_of("C", t, "g()"), indent_of("C", t, "int z")), (4, 0));
}

// ------------------------------------------------------------------ 8: more strings over several lines

const BODY: &str = "one  \n\n\n\n\ntwo  \n";

#[test]
fn u8_swift_raw_strings_that_hold_quotes() {
    let a = format!("let a = #\"\"\"\nsay \"\"\"\n{BODY}\"\"\"#\n");
    let b = format!("let a = ##\"\"\"\nsay \"\"\"# \n{BODY}\"\"\"##\n");
    let bad = damaged(&[("Swift", &a, BODY), ("Swift", &b, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn u8_comments_inside_comments() {
    let c = format!("/* a /* b */ \"\"\" */\nval a = \"\"\"\n{BODY}\"\"\"\n");
    let bad = damaged(&[("Scala", &c, BODY), ("Swift", &c.replace("val", "let"), BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn u8_groovy_strings_with_slashes() {
    let a = format!("def a = $/\n{BODY}/$\n");
    let b = format!("def a = /\n{BODY}/\n");
    let c = format!("def r = ~/it\"\"\"/\ndef a = \"\"\"\n{BODY}\"\"\"\n");
    let bad = damaged(&[("Groovy", &a, BODY), ("Groovy", &b, BODY), ("Groovy", &c, BODY)]);
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn u8_guard_these_languages_are_still_cleaned_up() {
    for (lang, t, want) in [
        ("Swift", "let a = #\"\"\"\nx  \n\"\"\"#  \nlet b = 1  \n", "let a = #\"\"\"\nx  \n\"\"\"#\nlet b = 1\n"),
        ("Swift", "let a = \"\"\"\nx  \n\"\"\"  \nlet b = #\"c\"#  \n", "let a = \"\"\"\nx  \n\"\"\"\nlet b = #\"c\"#\n"),
        ("Swift", "/* a */ let b = 1  \n// /* c\nlet d = 2  \n", "/* a */ let b = 1\n// /* c\nlet d = 2\n"),
        ("Scala", "/* a /* b */ c */\nval d = 1  \n", "/* a /* b */ c */\nval d = 1\n"),
        ("Groovy", "/* a /* b */\ndef c = 4 / 2  \n\n\n\n\ndef d = 1 / 2 // half  \n", "/* a /* b */\ndef c = 4 / 2\n\n\ndef d = 1 / 2 // half\n"),
        ("Groovy", "def a = ~/x/  \ndef p = \"$a/$b\"  \n", "def a = ~/x/\ndef p = \"$a/$b\"\n"),
    ] {
        assert_eq!(beautify(lang, t).as_deref(), Ok(want), "{lang}: {t:?}");
    }
}
