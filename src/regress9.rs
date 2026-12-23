//! Proofs for round 9, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; 7 is for two of its "too small to count".
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, file, open, run, settle};
use super::ui_tests::{press, text};
use super::*;
use egui_kittest::kittest::Queryable;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, AtomicUsize, Ordering::SeqCst};

// ------------------------------------------------------------------ helpers

/// Sixty frames a second, as on a screen.
fn open60(files: Vec<PathBuf>) -> H {
    // Makes the private folders and waits for the fonts and grammars.
    drop(open(vec![]));
    let mut h = egui_kittest::Harness::builder().with_size(vec2(1000.0, 700.0)).with_step_dt(1.0 / 60.0).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    h.state_mut().settings.editor.insert_spaces = true;
    h.state_mut().settings.editor.tab_width = 4;
    h.run_steps(5);
    h
}
/// Until it is so, or for three and a half seconds.
fn wait(h: &mut H, done: impl Fn(&H) -> bool) -> bool {
    let t = Instant::now();
    while !done(h) && t.elapsed().as_millis() < 3500 {
        settle(h, 20);
    }
    done(h)
}

/// What the program asks the system for, counted: the functions of the C
/// library are replaced by ones that pass everything on.
mod counted {
    use super::*;
    use std::ffi::{CStr, c_char, c_void};
    /// The thread of the window, which is that of the test.
    static WINDOW: AtomicI64 = AtomicI64::new(-1);
    static ON_WINDOW: AtomicUsize = AtomicUsize::new(0);
    static ALL: AtomicUsize = AtomicUsize::new(0);
    static REAL: AtomicUsize = AtomicUsize::new(0);
    static SLOW: AtomicU64 = AtomicU64::new(0);
    static ON: AtomicBool = AtomicBool::new(false);

    fn next(name: &CStr) -> *mut c_void {
        // SAFETY: looks up a function of the C library by its name.
        let f = unsafe { libc::dlsym(libc::RTLD_NEXT, name.as_ptr()) };
        assert!(!f.is_null());
        f
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn opendir(p: *const c_char) -> *mut c_void {
        if ON.load(SeqCst) && unsafe { CStr::from_ptr(p) }.to_bytes().windows(5).any(|w| w == b"vault") {
            ALL.fetch_add(1, SeqCst);
            if unsafe { libc::syscall(libc::SYS_gettid) } == WINDOW.load(SeqCst) {
                ON_WINDOW.fetch_add(1, SeqCst);
            }
            std::thread::sleep(Duration::from_millis(SLOW.load(SeqCst)));
        }
        let f: unsafe extern "C" fn(*const c_char) -> *mut c_void = unsafe { std::mem::transmute(next(c"opendir")) };
        unsafe { f(p) }
    }
    #[unsafe(no_mangle)]
    unsafe extern "C" fn realpath(p: *const c_char, to: *mut c_char) -> *mut c_char {
        REAL.fetch_add(1, SeqCst);
        let f: unsafe extern "C" fn(*const c_char, *mut c_char) -> *mut c_char = unsafe { std::mem::transmute(next(c"realpath")) };
        unsafe { f(p, to) }
    }
    /// From now on, with so many milliseconds more for each folder.
    pub fn start(slow: u64) {
        WINDOW.store(unsafe { libc::syscall(libc::SYS_gettid) }, SeqCst);
        SLOW.store(slow, SeqCst);
        ON_WINDOW.store(0, SeqCst);
        ALL.store(0, SeqCst);
        REAL.store(0, SeqCst);
        ON.store(true, SeqCst);
    }
    /// Folders listed since `start`: by the window, and by all threads.
    pub fn listed() -> (usize, usize) {
        (ON_WINDOW.load(SeqCst), ALL.load(SeqCst))
    }
    pub fn resolved() -> usize {
        REAL.load(SeqCst)
    }
}

// ------------------------------------------------------------------ Beautify

/// Text with the selection between two `|`.
fn marked(t: &str) -> (String, usize, usize) {
    let v: Vec<&str> = t.split('¦').collect();
    assert_eq!(v.len(), 3, "test setup: {t:?}");
    let a = v[0].chars().count();
    (v.concat(), a, a + v[1].chars().count())
}
fn set(h: &mut H, tab: usize, t: &str) {
    h.state_mut().active = tab;
    let d = h.state_mut().doc_mut();
    d.select(0, usize::MAX);
    d.insert_block(t);
    d.set_cursor(0, false);
}
/// Beautify, without waiting for a frame.
fn beautify(h: &mut H) {
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, Cmd::Beautify);
}
/// Selects these chars and runs Beautify.
fn beautified(h: &mut H, tab: usize, t: &str, a: usize, b: usize) -> String {
    set(h, tab, t);
    h.state_mut().doc_mut().select(a, b);
    beautify(h);
    h.state().doc().rope.to_string()
}
/// One tab for each name.
fn tabs(folder: &str, names: &[&str]) -> H {
    let mut h = open60(names.iter().map(|n| file(folder, n, "x\n")).collect());
    // Only the formatters of the program itself, whatever is installed here.
    for i in 0..names.len() {
        h.state_mut().active = i;
        h.run_steps(2);
        let l = h.state().doc().hl.syntax.clone().unwrap_or_default();
        h.state_mut().settings.formatters.insert(l, vec!["builtin".into()]);
    }
    h
}
/// The lines with text, and whether an empty one is before each.
fn shape(t: &str) -> Vec<(bool, String)> {
    let mut empty = false;
    let mut v = Vec::new();
    for l in t.lines() {
        if l.trim().is_empty() {
            empty = true;
        } else {
            v.push((std::mem::take(&mut empty), l.trim().to_string()));
        }
    }
    v
}
/// All of these keep their lines, and an empty line wherever there was one.
fn keep_empty(folder: &str, cases: &[(&str, &str)]) {
    let names: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let mut h = tabs(folder, &names);
    let mut bad = Vec::new();
    for (i, (n, t)) in cases.iter().enumerate() {
        let (t, a, b) = marked(t);
        let new = beautified(&mut h, i, &t, a, b);
        if shape(&new) != shape(&t) {
            bad.push(format!("{n}: {t:?} became {new:?}"));
        }
    }
    assert!(bad.is_empty(), "{} of {}: {bad:#?}", bad.len(), cases.len());
}

// ------------------------------------------------------------------ 1: empty lines at the ends of a selection

#[test]
fn q1_two_paragraphs_stay_two() {
    keep_empty("q1a", &[
        ("a.md", "¦First paragraph.\n\n¦Second paragraph.\n"),
        ("b.md", "First paragraph.\n¦\nSecond paragraph.\n¦"),
        ("c.md", "Text\n¦\n- a\n- b\n\n¦End\n"),
        ("d.md", "```\n¦a\n\n¦b\n```\n"),
        ("e.tex", "¦First\n\n¦Second\n"),
        ("f.txt", "One\n¦\nTwo\n\n¦Three\n"),
        ("g.rst", "¦Title\n=====\n\n¦Text\n"),
    ]);
}
/// The other ways to beautify: each has a formatter of its own.
#[test]
fn q1_in_every_kind_of_language() {
    keep_empty("q1b", &[
        ("a.py", "¦def a():\n    pass\n\n\n¦def b():\n    pass\n"),
        ("b.js", "¦let a = 1;\n\n¦let b = 2;\n"),
        ("c.rs", "fn a() {}\n¦\nfn b() {}\n\n¦fn c() {}\n"),
        ("d.c", "int a;\n¦\nint b;\n\n¦int c;\n"),
        ("e.go", "¦var a = 1\n\n¦var b = 2\n"),
        ("f.java", "class A {\n    int a;\n¦\n    int b;\n\n¦    int c;\n}\n"),
        ("g.lua", "¦local a = 1\n\n¦local b = 2\n"),
        ("h.css", "a {\n    color: red;\n}\n¦\nb {\n    color: red;\n}\n\n¦i {\n    color: red;\n}\n"),
        ("i.scss", "¦$a: 1px;\n\n¦b {\n    color: red;\n}\n"),
        ("j.sh", "¦a=1\n\n¦b=2\n"),
        ("k.yaml", "¦a: 1\n\n¦b: 2\n"),
        ("l.toml", "¦a = 1\n\n¦[b]\nc = 2\n"),
        ("m.rb", "¦a = 1\n\n¦b = 2\n"),
        ("n.swift", "¦let a = 1\n\n¦let b = 2\n"),
        ("o.ini", "¦a=1\n\n¦[b]\n"),
        ("p.sql", "¦select 1;\n\n¦select 2;\n"),
    ]);
}
#[test]
fn q1_several_and_with_spaces_in_them() {
    keep_empty("q1c", &[
        ("a.md", "¦First.\n\n\n\n\n¦Second.\n"),
        ("b.md", "First.\n¦   \n  \t\nSecond.\n    \n¦Third.\n"),
        ("c.py", "¦a = 1\n    \n   \n\n¦b = 2\n"),
        ("d.rs", "fn a() {}\n¦  \n\n\nfn b() {}\n\t\n   \n¦fn c() {}\n"),
        ("e.css", "¦a {\n    color: red;\n}\n  \n\n\n¦b {\n    color: red;\n}\n"),
    ]);
}
#[test]
fn q1_guard_only_empty_lines_are_selected() {
    keep_empty("q1d", &[
        ("a.md", "First.\n¦\n¦Second.\n"),
        ("b.md", "First.\n¦\n\n\n¦Second.\n"),
        ("c.py", "a = 1\n¦\n\n¦b = 2\n"),
        ("d.rs", "fn a() {}\n¦\n\n¦fn b() {}\n"),
        ("e.lua", "a = 1\n¦   \n\n¦b = 2\n"),
        ("f.css", "a {\n    b: c;\n}\n¦\n\n¦d {\n    e: f;\n}\n"),
        ("g.txt", "One\n¦\n  \n¦Two\n"),
    ]);
}
/// Selected with the keys, saved, and with the other line breaks.
#[test]
fn q1_with_the_keys_in_a_windows_file() {
    let p = file("q1e", "a.md", "First paragraph.\r\n\r\nSecond paragraph.\r\n");
    let mut h = open60(vec![p.clone()]);
    press(&mut h, C, Key::Home);
    press(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    press(&mut h, Modifiers::SHIFT, Key::ArrowDown);
    run(&mut h, Cmd::Beautify);
    press(&mut h, C, Key::S);
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "First paragraph.\r\n\r\nSecond paragraph.\r\n");
}
/// More than 100,000 letters are beautified on a thread.
#[test]
fn q1_related_a_large_selection() {
    let mut h = tabs("q1f", &["a.md", "b.rs"]);
    for (i, line) in ["Some words of text.\n", "fn a() {}\n"].into_iter().enumerate() {
        let t = format!("{}\n", line.repeat(12_000));
        let all = format!("{t}{line}");
        beautified(&mut h, i, &all, 0, t.len());
        assert!(wait(&mut h, |h| h.state().formatting.is_none()), "test setup");
        h.run_steps(2);
        assert!(shape(&text(&h)) == shape(&all), "tab {i}: the empty line is gone");
    }
}
/// A program from the settings is for whole files only.
#[test]
fn q1_with_another_formatter_installed() {
    use std::os::unix::fs::PermissionsExt;
    let a = file("q1g", "a.md", "First.\n\nSecond.\n");
    let tool = file("q1g", "tool.sh", "#!/bin/sh\ncat >/dev/null\necho made by the tool\n");
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut h = open60(vec![a.clone()]);
    h.state_mut().settings.trusted_folders = vec![a.parent().unwrap().canonicalize().unwrap()];
    h.state_mut().settings.formatters.insert("Markdown".into(), vec![tool.display().to_string()]);
    beautified(&mut h, 0, "First.\n\nSecond.\n", 0, 8);
    assert!(wait(&mut h, |h| h.state().formatting.is_none()));
    assert_eq!(text(&h), "First.\n\nSecond.\n", "a selection");
    h.state_mut().doc_mut().set_cursor(0, false);
    run(&mut h, Cmd::Beautify);
    assert!(wait(&mut h, |h| text(h) == "made by the tool\n"), "the whole file: {:?}", text(&h));
    h.state_mut().doc_mut().undo();
    assert_eq!(text(&h), "First.\n\nSecond.\n");
}
/// Afterwards the same lines are selected, one undo brings all back, and
/// more of the same changes nothing.
#[test]
fn q1_the_selection_and_undo() {
    let cases = [
        ("a.rs", "fn a() {\n¦\nlet b = 1;   \nlet c = 2;\n\n¦let d = 3;\n}\n", ["let b", "let c"], ["fn a", "let d"]),
        ("b.md", "First\n¦\nSecond\n\n\n\n\nThird\n\n¦Fourth\n", ["Second", "Third"], ["First", "Fourth"]),
        ("c.py", "a = 1\n¦\nb = 2   \nc = 3   \n\n¦d = 4\n", ["b = 2", "c = 3"], ["a = 1", "d = 4"]),
    ];
    let mut h = tabs("q1h", &cases.map(|c| c.0));
    for (i, (n, t, within, without)) in cases.into_iter().enumerate() {
        let (t, a, b) = marked(t);
        let new = beautified(&mut h, i, &t, a, b);
        assert_eq!(shape(&new), shape(&t), "{n}");
        assert_ne!(new, t, "test setup: {n}");
        let s = h.state().doc().selected_text();
        assert!(within.iter().all(|w| s.contains(w)) && !without.iter().any(|w| s.contains(w)), "{n}: selected {s:?}");
        for _ in 0..3 {
            beautify(&mut h);
            assert_eq!(text(&h), new, "{n}: beautified again");
        }
        h.state_mut().doc_mut().undo();
        assert_eq!(text(&h), t, "{n}: undone");
    }
}
/// What was right before: the end of the file, empty lines within, spaces at
/// the ends of lines, and those that mean something.
#[test]
fn q1_guard_what_is_tidied_and_what_is_not() {
    let cases = [
        // Everything selected: as without a selection.
        ("a.md", "¦First.\n\nSecond.\n\n\n¦", "First.\n\nSecond.\n"),
        ("b.rs", "¦fn a() {\nb();\n}\n\n\n¦", "fn a() {\n    b();\n}\n"),
        ("c.py", "¦a = 1  \n\n\n¦", "a = 1\n"),
        // Within the selection.
        ("d.rs", "¦a();   \n\n\n\nb();\n¦c();\n", "a();\n\nb();\nc();\n"),
        ("e.py", "¦a = 1   \n\nb = 2\t\n¦c = 3   \n", "a = 1\n\nb = 2\nc = 3   \n"),
        // Two spaces at the end of a line break it.
        ("f.md", "¦First  \nstill\n¦Second\n", "First  \nstill\nSecond\n"),
        // Spaces that are data.
        ("g.yaml", "¦a: |\n  x\n    \n  y\n¦b: 1\n", "a: |\n  x\n    \n  y\nb: 1\n"),
        ("h.sh", "¦cat <<E\na  \n   \nb\nE\n¦c=1\n", "cat <<E\na  \n   \nb\nE\nc=1\n"),
    ];
    let mut h = tabs("q1i", &cases.map(|c| c.0));
    for (i, (n, t, want)) in cases.into_iter().enumerate() {
        let (t, a, b) = marked(t);
        assert_eq!(beautified(&mut h, i, &t, a, b), want, "{n}");
    }
}
/// The selection ends with such spaces, in the middle of the data.
#[test]
fn q1_guard_spaces_at_the_end_that_are_data() {
    let cases = [("a.yaml", "¦a: |\n  x\n    \n¦  y\nb: 1\n"), ("b.sh", "¦cat <<E\na\n   \n¦b\nE\n")];
    let mut h = tabs("q1j", &cases.map(|c| c.0));
    for (i, (n, t)) in cases.into_iter().enumerate() {
        let (t, a, b) = marked(t);
        assert_eq!(beautified(&mut h, i, &t, a, b), t, "{n}");
    }
}

// ------------------------------------------------------------------ 2: lines that are not the rest of the one before

/// Beautified text stays as it is, and is what comes out if all indentation
/// is lost. Both for the whole file and with everything selected.
fn tidy(folder: &str, cases: &[(&str, &str)]) {
    let names: Vec<&str> = cases.iter().map(|c| c.0).collect();
    let mut h = tabs(folder, &names);
    let mut bad = Vec::new();
    for (i, (n, t)) in cases.iter().enumerate() {
        let flat: String = t.lines().map(|l| format!("{}\n", l.trim_start())).collect();
        for (what, from, all) in [("tidy", *t, 0), ("tidy, selected", t, usize::MAX), ("flat", &flat, 0), ("flat, selected", &flat, usize::MAX)] {
            let new = beautified(&mut h, i, from, 0, all.min(from.chars().count()));
            if new != *t {
                bad.push(format!("{n}, {what}:\n{new}"));
                break;
            }
        }
    }
    assert!(bad.is_empty(), "{} of {} are wrong\n{}", bad.len(), cases.len(), bad.join("\n"));
}
#[test]
fn q2_fields_of_structures() {
    tidy("q2a", &[
        ("a.c", "struct ops o = {\n    .open = my_open,\n    .read = my_read,\n};\n"),
        ("b.c", "static struct a x[] = {\n    { 1 },\n    {\n        .a = 1,\n        .b = { 2, 3 },\n        .c.d = 4,\n        .e[0] = 5,\n    }, {\n        .a = 6\n    },\n};\n"),
        ("c.cpp", "Point p{\n    .x = 1,\n    .y = 2,\n};\nf(Point{\n    .x = 1,\n    .y = 2\n});\n"),
        ("d.m", "struct a o = {\n    .a = 1,\n    .b = 2,\n};\n"),
        ("e.c", "int f(void)\n{\n    g((struct a) {\n        .a = 1,\n        .b = 2,\n    });\n}\n"),
    ]);
}
#[test]
fn q2_fields_with_other_lines_between() {
    tidy("q2b", &[
        ("a.c", "struct a o = {\n    // first,\n    .a = 1, // one\n    /* second */\n    .b = 2, /* two */\n\n    .c = \"x\",\n    // no comma here\n    .d = ',',\n};\n"),
        ("b.c", "struct a o = {\n#ifdef A\n    .a = 1,\n#else\n    .a = 2,\n#endif\n    .b = 3,\n#if B\n    .c = 4,\n#endif\n};\n"),
        ("c.c", "struct a o = {\n    .f = g(1,\n        2),\n    .h = i,\n};\n"),
    ]);
}
/// Each line ends with a backslash; and a macro that brings its own comma.
#[test]
fn q2_related_fields_and_macros() {
    tidy("q2c", &[
        ("a.c", "#define INIT(x) { \\\n    .a = x, \\\n    .b = 2, \\\n}\nint c;\n"),
        ("b.c", "struct a o = {\n    COMMON_FIELDS(x)\n    .a = 1,\n    .b = 2,\n};\n"),
    ]);
}
/// The same rule for `||` and `&&`: closures and addresses of labels.
#[test]
fn q2_related_closures_and_labels() {
    tidy("q2d", &[
        ("a.rs", "let x = o.map_or_else(\n    || 0,\n    |x| x + 1,\n);\nspawn(\n    || {\n        a();\n    },\n    &&b,\n);\n"),
        ("b.c", "static void *t[] = {\n    &&first,\n    &&second,\n};\n"),
    ]);
}
/// A condition over two lines: what is in the block goes one level in, and
/// the bracket that closes it is below the `if`.
#[test]
fn q2_related_the_block_after_a_long_condition() {
    let mut h = tabs("q2e", &["a.c", "b.js", "c.java", "d.cpp"]);
    let mut bad = Vec::new();
    for i in 0..4 {
        for cond in ["if (a &&\n    b) {", "if (a\n    && b) {", "while (f(a,\n    b)) {"] {
            let new = beautified(&mut h, i, &format!("{cond}\n    c();\n}}\nd();\n"), 0, 0);
            if !new.ends_with("{\n    c();\n}\nd();\n") {
                bad.push(format!("tab {i}:\n{new}"));
            }
        }
    }
    assert!(bad.is_empty(), "{} of 12\n{}", bad.len(), bad.join("\n"));
}
/// `? b` goes in, `: c` did not; and `?.` is a dot as well.
#[test]
fn q2_related_the_other_half_of_a_choice() {
    tidy("q2f", &[
        ("a.js", "const x = a\n    ? b\n    : c;\nfoo\n    ?.bar()\n    .baz();\n"),
        ("b.ts", "function f() {\n    return a\n        ? b\n        : c;\n}\n"),
    ]);
}
#[test]
fn q2_guard_chains() {
    tidy("q2g", &[
        ("a.rs", "fn f() {\n    let x = a\n        .iter()\n        .map(|x| {\n            x + 1\n        })\n        .collect();\n    let y = b\n        && c\n        || d;\n}\n"),
        ("b.js", "foo()\n    .then((x) => {\n        y();\n    })\n// one, two,\n    .catch(z);\nfoo(a, [1])\n    .bar();\n"),
        ("c.java", "class A {\n    void f() {\n        s.stream()\n            .map(x -> x.y())\n            .filter(a);\n    }\n}\n"),
        ("d.cs", "var x = a\n    .Where(b => b.C)\n    .Select(d);\n"),
        ("e.kt", "val x = a\n    .map { it }\n    .toList()\n"),
        ("f.dart", "final x = a\n    .map(b)\n    .toList();\n"),
        ("g.cpp", "auto x = a\n    .b() // c,\n    .d(\",\")\n    .e();\n"),
        ("h.ts", "const a = b\n    .c()\n/* d, */\n    .e();\n"),
        ("i.cpp", "a(x)\n#ifdef B\n    .b()\n#endif\n    .c();\n"),
    ]);
}
#[test]
fn q2_guard_other_lines_with_dots_and_signs() {
    tidy("q2h", &[
        ("a.js", "const a = {\n    ...b,\n    c: [\n        .5,\n        .25,\n        ...d,\n    ],\n};\n"),
        ("b.rs", "let a = S {\n    b: 1,\n    ..Default::default()\n};\nmatch a {\n    ..=5 => b,\n    _ => c,\n}\n"),
        ("c.c", "double a[] = {\n    .5,\n    .25,\n};\nvoid f(int a,\n    ...);\n"),
        ("d.go", "a := b.\n"),
        ("e.c", "void f(void)\n{\n#if A\n    a();\n#else\n    b();\n#endif\n    switch (c) {\n        case 1:\n            d();\n            break;\n        default:\n            e();\n    }\n}\n"),
        ("f.java", "@A({\n    \"a\",\n    \"b\"\n})\nclass B {\n    int[] c = {\n        1,\n        2\n    };\n}\n"),
    ]);
}

// ------------------------------------------------------------------ 3: some lines from the middle

/// Beautifies these lines of a tidy text four times: nothing may move.
fn stays(h: &mut H, tab: usize, t: &str, from: usize, to: usize) -> Result<(), String> {
    let lines: Vec<&str> = t.split_inclusive('\n').collect();
    let at = |n: usize| lines[..n].concat().chars().count();
    let mut now = beautified(h, tab, t, at(from), at(to));
    if now == t {
        return Ok(());
    }
    let first = now.clone();
    for _ in 0..3 {
        beautify(h);
        now = h.state().doc().rope.to_string();
    }
    let part = |t: &str| t.split_inclusive('\n').skip(from).take(to - from).collect::<String>();
    Err(format!("lines {}-{}:\n{}became\n{}and after three more\n{}", from + 1, to, part(t), part(&first), part(&now)))
}
const CHAINS: &[(&str, &str, &[(usize, usize)])] = &[
    ("a.rs", "fn f() {\n    let x = a\n        .iter()\n        .map(f)\n        .rev();\n    if a\n        && b\n        && c\n    {\n        d();\n    }\n}\n", &[(2, 3), (2, 4), (2, 5), (3, 5), (6, 7), (6, 8), (7, 8)]),
    ("b.js", "function f() {\n    return a\n        .then(b)\n        .catch((c) => {\n            d();\n        });\n}\n", &[(2, 3), (2, 6), (3, 6)]),
    ("c.java", "class A {\n    int x = a\n        .b()\n        .c(1,\n            2)\n        .d();\n}\n", &[(2, 4), (3, 5), (3, 6), (5, 6)]),
    ("d.ts", "const a = b\n    || c\n    || d;\n", &[(1, 2), (1, 3), (2, 3)]),
    ("e.cs", "class A {\n    int x = a\n        .B()\n        .C();\n}\n", &[(2, 4), (3, 4)]),
    ("f.kt", "val x = a\n    .b()\n    .c()\n", &[(1, 3), (2, 3)]),
    ("g.dart", "f() {\n    a\n        .b()\n        .c();\n}\n", &[(2, 4), (3, 4)]),
];
#[test]
fn q3_lines_of_a_chain_stay_where_they_are() {
    let names: Vec<&str> = CHAINS.iter().map(|c| c.0).collect();
    let mut h = tabs("q3a", &names);
    let mut bad = Vec::new();
    for (i, (n, t, ranges)) in CHAINS.iter().enumerate() {
        assert_eq!(beautified(&mut h, i, t, 0, 0), *t, "test setup: {n} is tidy");
        bad.extend(ranges.iter().filter_map(|r| stays(&mut h, i, t, r.0, r.1).err()).map(|e| format!("{n}, {e}")));
    }
    assert!(bad.is_empty(), "{} moved\n{}", bad.len(), bad.join("\n"));
}
/// Fields of C structures: also those that begin with a block.
#[test]
fn q3_fields_stay_where_they_are() {
    let t = "struct a o = {\n    .a = 1,\n    .b = {\n        2,\n    },\n    .c = 3,\n    .d = f(4,\n        5),\n    .e = 6\n};\n";
    let mut h = tabs("q3b", &["a.c"]);
    let bad: Vec<_> = (1..9).flat_map(|a| (a + 1..=9).map(move |b| (a, b))).filter(|r| *r != (3, 5)).filter_map(|(a, b)| stays(&mut h, 0, t, a, b).err()).collect();
    assert!(bad.is_empty(), "{} moved\n{}", bad.len(), bad.join("\n"));
}
/// Not only chains: the lines of a block with its last bracket are put below
/// one another, those behind a `case` as well.
#[test]
fn q3_related_the_end_of_a_block() {
    let mut h = tabs("q3c", &["a.rs", "b.java", "c.js", "d.lua", "e.css"]);
    let mut bad = Vec::new();
    for (i, t, a, b) in [
        (0, "fn f() {\n    if a {\n        b();\n        c();\n    }\n    d();\n}\n", 2, 5),
        (0, "fn f() {\n    if a {\n        b();\n        c();\n    }\n    d();\n}\n", 3, 7),
        (1, "class A {\n    void f() {\n        a();\n    }\n}\n", 2, 5),
        (2, "f(() => {\n    a();\n});\nb();\n", 1, 4),
        (3, "function f()\n    if a then\n        b()\n    end\nend\n", 2, 5),
        (4, "@media print {\n    a {\n        color: red;\n    }\n}\n", 2, 5),
        (1, "switch (a) {\n    case 1:\n        b();\n        break;\n    case 2:\n        c();\n}\n", 2, 5),
        (1, "switch (a) {\n    case 1:\n        b();\n        break;\n    case 2:\n        c();\n}\n", 1, 4),
    ] {
        bad.extend(stays(&mut h, i, t, a, b).err());
    }
    assert!(bad.is_empty(), "{} moved\n{}", bad.len(), bad.join("\n"));
}
/// Any lines of a beautified file: there is nothing to do.
#[test]
fn q3_related_any_lines_of_a_tidy_file() {
    let cases = [
        ("a.c", "struct a o = {\n    .a = 1,\n    .b = 2,\n};\n\n/* A comment\n * of three lines,\n */\nint f(int a)\n{\n    switch (a) {\n        case 1:\n            g(a,\n                2);\n            break;\n        default:\n            if (a) {\n                h();\n            }\n    }\n#ifdef B\n    i();\n#endif\n    return 0;\n}\n"),
        ("b.rs", "impl A {\n    /// A comment.\n    fn f(&self) -> B {\n        let x = self\n            .iter()\n            .map(|x| {\n                x + 1\n            })\n            .collect();\n\n        match x {\n            C { d } => {\n                e(d);\n            }\n            _ => B {\n                f: 1,\n                ..Default::default()\n            },\n        }\n    }\n}\n"),
        ("c.ts", "export class A {\n    f(a: number) {\n        return this.b\n            .then((x) => {\n                if (x\n                        && a) {\n                    c({\n                        d: 1,\n                    });\n                }\n            })\n            .catch(e);\n    }\n}\n"),
        ("d.go", "func f() {\n    if a {\n        b()\n    }\n\n    switch c {\n    case 1:\n        d()\n    default:\n        e()\n    }\n}\n"),
        ("e.lua", "local function f(a)\n    if a then\n        b()\n    else\n        for i = 1, 2 do\n            c(i)\n        end\n    end\n\n    return {\n        1,\n        2,\n    }\nend\n"),
    ];
    let mut h = tabs("q3d", &cases.map(|c| c.0));
    let (mut bad, mut n, mut all) = (Vec::new(), 0, 0);
    for (i, (name, t)) in cases.into_iter().enumerate() {
        // Whatever the rules are: what comes out for the whole file.
        let t = beautified(&mut h, i, t, 0, 0);
        let lines = t.lines().count();
        let mut here = 0;
        for a in 0..lines {
            for b in a + 1..=lines {
                all += 1;
                if let Err(e) = stays(&mut h, i, &t, a, b) {
                    n += 1;
                    here += 1;
                    if here <= 2 {
                        bad.push(format!("{name}, {e}"));
                    }
                }
            }
        }
    }
    assert!(n == 0, "{n} of {all} selections were moved, for example\n{}", bad.join("\n"));
}
/// Real code: the source of this program. Nothing but spaces changes, neither
/// for the whole file nor for a part, and the second time nothing at all.
#[test]
fn q3_guard_real_code_keeps_its_content() {
    let mut h = tabs("q3e", &["a.rs"]);
    let squash = |t: &str| t.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    for t in [include_str!("tree.rs"), include_str!("ops.rs"), include_str!("markdown.rs")] {
        let whole = beautified(&mut h, 0, t, 0, 0);
        assert!(squash(&whole) == squash(t) && whole.len() > 1000, "content");
        assert!(beautified(&mut h, 0, &whole, 0, 0) == whole, "a second time");
        let lines = t.lines().count();
        for k in 0..12 {
            let a = k * 7919 % (lines - 40);
            let at = |n: usize| t.split_inclusive('\n').take(n).map(|l| l.chars().count()).sum::<usize>();
            let new = beautified(&mut h, 0, t, at(a), at(a + 3 + k * 3));
            assert!(squash(&new) == squash(t), "content, line {a}");
        }
    }
}
/// A selection is still put in order, and stays as deep as it was.
#[test]
fn q3_guard_untidy_lines_are_put_in_order() {
    let cases = [
        ("a.rs", "fn f() {\n¦    if a {\n    b();\n    c\n    .d();\n    }\n¦    e();\n}\n", "fn f() {\n    if a {\n        b();\n        c\n            .d();\n    }\n    e();\n}\n"),
        ("b.js", "{\n¦    a({\n    b: 1,\n        c: 2,\n    });\n¦}\n", "{\n    a({\n        b: 1,\n        c: 2,\n    });\n}\n"),
        // The file has levels of two spaces: the lines stay beside the others.
        ("c.js", "{\n  a();\n  {\n¦    b();\n    c();\n¦  }\n}\n", "{\n  a();\n  {\n    b();\n    c();\n  }\n}\n"),
        // Lines within a text are not moved.
        ("d.rs", "fn f() {\n¦    let a = \"x\n  y\";\n¦}\n", "fn f() {\n    let a = \"x\n  y\";\n}\n"),
        ("e.lua", "do\n¦    if a then\n    b()\n    end\n¦end\n", "do\n    if a then\n        b()\n    end\nend\n"),
    ];
    let mut h = tabs("q3f", &cases.map(|c| c.0));
    for (i, (n, t, want)) in cases.into_iter().enumerate() {
        let (t, a, b) = marked(t);
        assert_eq!(beautified(&mut h, i, &t, a, b), want, "{n}");
    }
}

// ------------------------------------------------------------------ the reading view

fn at_rest(h: &mut H) {
    let t = Instant::now();
    h.run_steps(3);
    while !h.state().md_preview.settled() && t.elapsed().as_secs() < 8 {
        h.run_steps(3);
    }
    h.run_steps(20);
}
/// The first file in the reading view.
fn page(files: Vec<PathBuf>) -> H {
    let mut h = open60(files);
    h.state_mut().active = 0;
    h.state_mut().doc_mut().md_reading = true;
    at_rest(&mut h);
    h
}
fn sees(h: &H, s: &str) -> bool {
    h.query_all_by_label_contains(s).next().is_some()
}
fn top_of(h: &H, s: &str) -> Option<f32> {
    h.query_all_by_label_contains(s).map(|n| n.rect().top()).next()
}
/// The user was in another window and comes back.
fn away_and_back(h: &mut H) {
    h.event(egui::Event::WindowFocused(false));
    h.run_steps(5);
    h.event(egui::Event::WindowFocused(true));
    h.run_steps(5);
}
fn other_tab_and_back(h: &mut H) {
    h.state_mut().active = 1;
    h.run_steps(5);
    h.state_mut().active = 0;
    h.run_steps(5);
}
fn png(path: &std::path::Path, height: u32) {
    std::fs::write(path, png_bytes(height)).unwrap();
}
fn png_bytes(height: u32) -> Vec<u8> {
    let mut v = Vec::new();
    // Not all one colour, so that half of the file is half of the picture.
    let img = image::RgbImage::from_fn(300, height, |x, y| image::Rgb([(x * 7 + y * 13) as u8, (x * y) as u8, (x ^ y) as u8]));
    img.write_to(&mut std::io::Cursor::new(&mut v), image::ImageFormat::Png).unwrap();
    v
}
/// The pictures that are drawn.
fn pictures(h: &H) -> Vec<egui::Rect> {
    fn walk(s: &egui::Shape, out: &mut Vec<egui::Rect>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => out.push(m.calc_bounds()),
            egui::Shape::Rect(r) if r.brush.as_ref().is_some_and(|b| b.fill_texture_id != egui::TextureId::default()) => out.push(r.rect),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}
/// A picture of this height is shown, and none of another.
fn shows(h: &H, height: u32) -> bool {
    let p = pictures(h);
    !p.is_empty() && p.iter().all(|r| (r.height() - height as f32).abs() < 0.6)
}

// ------------------------------------------------------------------ 4: missing files in a large or slow folder

const FOLDERS: usize = 60;
/// Notes in many folders, and a page that shows files that are not there: in
/// itself and in a note within it.
fn vault(name: &str) -> (PathBuf, PathBuf) {
    let root = file(&format!("{name}/vault"), "inner.md", "inside\n\n![q](neither.png)\n").parent().unwrap().to_path_buf();
    std::fs::create_dir_all(root.join(".obsidian")).unwrap();
    for i in 0..FOLDERS {
        let d = root.join(format!("d{i}"));
        std::fs::create_dir_all(&d).unwrap();
        for k in 0..5 {
            std::fs::write(d.join(format!("n{i}-{k}.md")), "x\n").unwrap();
        }
    }
    let a = root.join("a.md");
    std::fs::write(&a, "# Page\n\n![p](not-there.png)\n\n![[nowhere]]\n\n![[inner]]\n\n![[n7-3]]\n\nEnd.\n").unwrap();
    (root, a)
}
fn vault_page(name: &str) -> (H, PathBuf) {
    let (root, a) = vault(name);
    let other = file(name, "other.txt", "plain\n");
    drop(open(vec![]));
    counted::start(0);
    let mut h = page(vec![a, other]);
    assert!(sees(&h, "not found") && sees(&h, "inside"), "test setup");
    assert!(wait(&mut h, |_| counted::listed().1 >= FOLDERS), "test setup: the folders are listed in a way that is not counted here");
    settle(&mut h, 300);
    (h, root)
}
#[test]
fn q4_coming_back_lists_no_folders() {
    let (mut h, _) = vault_page("q4a");
    let mut bad = Vec::new();
    for (what, go) in [("another window", away_and_back as fn(&mut H)), ("another tab", other_tab_and_back)] {
        for _ in 0..2 {
            counted::start(0);
            go(&mut h);
            let n = counted::listed().0;
            if n > 3 {
                bad.push(format!("{what}: {n} folders"));
            }
            settle(&mut h, 200);
        }
    }
    assert!(bad.is_empty(), "the window waits while folders are listed: {bad:?}");
}
/// Each folder takes 20 ms, as on a network drive; one of the ways to look
/// for the files elsewhere is to let the window wait for that.
#[test]
fn q4_a_slow_folder_does_not_stop_the_window() {
    let (mut h, _) = vault_page("q4b");
    counted::start(20);
    let mut worst = Duration::ZERO;
    h.event(egui::Event::WindowFocused(true));
    for _ in 0..90 {
        let t = Instant::now();
        h.step();
        worst = worst.max(t.elapsed());
        std::thread::sleep(Duration::from_millis(16));
    }
    assert!(worst < Duration::from_millis(400), "no reaction for {worst:?}");
}
/// Something else was changed there meanwhile, by a program that syncs.
#[test]
fn q4_related_other_files_were_made() {
    let (mut h, root) = vault_page("q4c");
    for go in [away_and_back as fn(&mut H), other_tab_and_back] {
        for i in 0..3 {
            std::fs::write(root.join(format!("d{i}/new-{}.md", go as usize)), "x\n").unwrap();
        }
        counted::start(0);
        go(&mut h);
        settle(&mut h, 400);
        let n = counted::listed().0;
        assert!(n <= 3, "the window listed {n} folders");
    }
}
/// From one page to another and back. Older than the rest: the page is made
/// again each time.
#[test]
fn q4_related_back_from_another_page() {
    let (root, a) = vault("q4d");
    let b = root.join("d3/n3-1.md");
    let mut h = page(vec![a, b]);
    h.state_mut().active = 1;
    h.state_mut().doc_mut().md_reading = true;
    h.run_steps(5);
    h.state_mut().active = 0;
    h.run_steps(5);
    settle(&mut h, 300);
    counted::start(0);
    other_tab_and_back(&mut h);
    assert!(sees(&h, "inside"), "test setup");
    let n = counted::listed().0;
    assert!(n <= 3, "the window listed {n} folders");
}
/// Files made while the user was elsewhere are there soon after.
#[test]
fn q4_guard_files_made_later_are_found() {
    let (root, _) = vault("q4e");
    let a = root.join("d5/page.md");
    std::fs::write(&a, "# Page\n\n![[beside]]\n\n![[far]]\n\n![[Release 1.2]]\n\n![[new folder]]\n\n![p](my%20plot.png)\n\nEnd.\n").unwrap();
    let mut h = page(vec![a.clone(), file("q4e", "o.txt", "plain\n")]);
    for (go, notes) in [(away_and_back as fn(&mut H), [("d5/beside.md", "one is here"), ("d9/far.md", "two is here")]), (other_tab_and_back, [("d2/Release 1.2.md", "three is here"), ("fresh/deep/new folder.md", "four is here")])] {
        for (f, t) in notes {
            assert!(!sees(&h, t), "test setup");
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), format!("{t}\n")).unwrap();
        }
        go(&mut h);
        for (f, t) in notes {
            assert!(wait(&mut h, |h| sees(h, t)), "{f} is not shown");
        }
    }
    png(&root.join("d44/my plot.png"), 90);
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| shows(h, 90)), "the picture is not shown");
    assert!(!sees(&h, "not found"));
}
/// A note that is found by its name is moved, and moved back.
#[test]
fn q4_guard_a_note_is_moved() {
    let (mut h, root) = vault_page("q4f");
    let (from, to) = (root.join("d7/n7-3.md"), root.join("d8/n7-3.md"));
    std::fs::write(&from, "the wanderer\n").unwrap();
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| sees(h, "the wanderer")), "test setup");
    for (a, b) in [(&from, &to), (&to, &from)] {
        std::fs::rename(a, b).unwrap();
        away_and_back(&mut h);
        settle(&mut h, 600);
        assert!(wait(&mut h, |h| sees(h, "the wanderer")), "moved to {}", b.display());
    }
    std::fs::remove_file(&from).unwrap();
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| !sees(h, "the wanderer")), "still shown after it was deleted");
}
/// Nobody touches the computer: the folders are not read again and again.
#[test]
fn q4_guard_at_rest_no_folder_is_listed() {
    let (mut h, _) = vault_page("q4g");
    away_and_back(&mut h);
    settle(&mut h, 500);
    counted::start(0);
    settle(&mut h, 2600);
    let n = counted::listed().1;
    assert!(n <= FOLDERS + 5, "{n} folders were listed while nothing happened");
}

// ------------------------------------------------------------------ 5: a picture is written again

fn picture_page(name: &str, md: &str, height: u32) -> (H, PathBuf) {
    let a = file(name, "a.md", md);
    let p = a.with_file_name("p.png");
    png(&p, height);
    let mut h = page(vec![a, file(name, "o.txt", "plain\n")]);
    assert!(wait(&mut h, |h| pictures(h).iter().any(|r| (r.height() - height as f32).abs() < 0.6)), "test setup: no picture");
    settle(&mut h, 300);
    at_rest(&mut h);
    (h, p)
}
/// Every frame until it is so and some more: where `what` is, and how high the
/// pictures are.
fn film(h: &mut H, what: &str, done: impl Fn(&H) -> bool) -> Vec<(f32, f32)> {
    let t = Instant::now();
    let mut v = Vec::new();
    let mut more = 25;
    while more > 0 && t.elapsed().as_millis() < 3500 {
        std::thread::sleep(Duration::from_millis(10));
        h.step();
        v.push((top_of(h, what).unwrap_or(-1.0), pictures(h).iter().map(|r| r.height()).fold(0.0, f32::max)));
        if done(h) {
            more -= 1;
        }
    }
    assert!(done(h), "the new picture is not shown");
    v
}
/// One point higher, to know it from the old one.
#[test]
fn q5_the_text_does_not_jump() {
    let (mut h, p) = picture_page("q5a", "# Page\n\n![p](p.png)\n\nThe text below.\n", 300);
    let was = top_of(&h, "The text below").unwrap();
    for new in [301, 300, 301] {
        png(&p, new);
        // Nothing is clicked: the window sees it by itself.
        let v = film(&mut h, "The text below", |h| shows(h, new));
        let off = v.iter().map(|f| (f.0 - was).abs()).fold(0.0, f32::max);
        assert!(off < 2.5, "the text below moved by {off} points");
        let gone = v.iter().filter(|f| f.1 == 0.0).count();
        assert!(gone == 0, "no picture at all in {gone} frames");
    }
}
/// The picture is above what is being read. Where that is, in every frame of
/// the time in which each new picture is seen.
fn further_up(name: &str, sizes: [u32; 2]) -> Vec<Vec<f32>> {
    let part = |i: usize| format!("## Part {i}\n\n{}\n\n", "Some words of text here. ".repeat(5 + i * 7 % 30));
    let md = format!("# Top\n\n![p](p.png)\n\n{}", (0..30).map(part).collect::<String>());
    let (mut h, p) = picture_page(name, &md, 300);
    h.state_mut().md_preview.go_to("part-15");
    at_rest(&mut h);
    let was = top_of(&h, "Part 15").unwrap();
    let mut all = Vec::new();
    for new in sizes {
        png(&p, new);
        let t = Instant::now();
        let mut v = Vec::new();
        while t.elapsed().as_millis() < 1200 {
            std::thread::sleep(Duration::from_millis(10));
            h.step();
            // Out of the window: very far.
            v.push(top_of(&h, "Part 15").map_or(9999.0, |y| (y - was).abs()));
        }
        all.push(v);
    }
    // And there it is, with the room it needs.
    h.state_mut().md_preview.go_to("top");
    at_rest(&mut h);
    assert!(wait(&mut h, |h| shows(h, sizes[1])), "the new one is not shown");
    let below = top_of(&h, "Part 0").unwrap() - pictures(&h)[0].bottom();
    assert!((0.0..60.0).contains(&below), "the text below begins {below} under the picture");
    all
}
#[test]
fn q5_nor_if_the_picture_is_further_up() {
    for v in further_up("q5b", [301, 300]) {
        let off = v.iter().copied().fold(0.0, f32::max);
        assert!(off < 2.5, "the text moved by {off} points");
    }
}
/// The place is put right in the frame after the one with the new size, which
/// was so before for all pictures.
#[test]
fn q5_related_another_size_further_up() {
    for v in further_up("q5k", [420, 200]) {
        let n = v.iter().filter(|d| **d > 2.5).count();
        assert!(n <= 1 && v[v.len() - 1] < 2.5, "the text was elsewhere in {n} frames, at the end {} away", v[v.len() - 1]);
    }
}
/// Beside text, in a table, and twice.
#[test]
fn q5_related_in_a_table_and_twice() {
    let (mut h, p) = picture_page("q5c", "# Page\n\nWord ![p](p.png) word\n\n| a | b |\n|---|---|\n| ![p](p.png) | cell |\n\nThe text below.\n", 100);
    let was = top_of(&h, "The text below").unwrap();
    let old = pictures(&h).len();
    assert_eq!(old, 2, "test setup");
    png(&p, 101);
    let v = film(&mut h, "The text below", |h| pictures(h).len() == 2 && pictures(h).iter().any(|r| (r.height() - 101.0).abs() < 0.6));
    let off = v.iter().map(|f| (f.0 - was).abs()).fold(0.0, f32::max);
    assert!(off < 4.5, "the text below moved by {off} points");
}
/// The new one has another size: from the old place straight to the new one.
#[test]
fn q5_another_size_in_one_step() {
    let (mut h, p) = picture_page("q5d", "# Page\n\n![p](p.png)\n\nThe text below.\n", 300);
    let was = top_of(&h, "The text below").unwrap();
    png(&p, 400);
    let v = film(&mut h, "The text below", |h| shows(h, 400));
    let end = v.last().unwrap().0;
    assert!((end - was - 100.0).abs() < 2.0, "it should be 100 lower, not {}", end - was);
    let odd: Vec<f32> = v.iter().map(|f| f.0 - was).filter(|d| d.abs() > 2.5 && (d - 100.0).abs() > 2.5).collect();
    assert!(odd.is_empty(), "on the way it was at {odd:?}");
}
/// A plot that is written every second would fill the memory.
#[test]
fn q5_related_the_memory_does_not_grow() {
    let (mut h, p) = picture_page("q5e", "# Page\n\n![p](p.png)\n\nThe text below.\n", 300);
    let count = |h: &H| h.ctx.tex_manager().read().num_allocated();
    let before = count(&h);
    for k in 1..=12 {
        png(&p, 300 + k);
        away_and_back(&mut h);
        assert!(wait(&mut h, |h| shows(h, 300 + k)), "test setup: number {k}");
    }
    h.run_steps(10);
    let after = count(&h);
    assert!(after <= before + 3, "{before} pictures in memory before, {after} after writing the same one 12 times");
}
/// After thousands of times the picture was replaced by "too many pictures".
/// Here most of the places are taken by others.
#[test]
fn q5_related_there_is_room_for_the_new_one() {
    // One point each, all with another address.
    let dots: String = (0..4990).map(|i| format!("![](data:image/png;n={i};base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNoAAAAggCBd81ytgAAAABJRU5ErkJggg==)")).collect();
    let (mut h, p) = picture_page("q5f", &format!("# Page\n\n![p](p.png)\n\nThe text below.\n\n{dots}\n"), 300);
    for k in 1..=15 {
        png(&p, 300 + k);
        away_and_back(&mut h);
        assert!(wait(&mut h, |h| pictures(h).iter().any(|r| (r.height() - (300 + k) as f32).abs() < 0.6)), "number {k} is not shown; too many: {}", sees(&h, "too many pictures"));
    }
}
/// `cp -p`, `rsync -t` or unpacking an archive: the time stays the same.
#[test]
fn q5_related_a_copy_that_keeps_its_time() {
    let (mut h, p) = picture_page("q5g", "# Page\n\n![p](p.png)\n\nThe text below.\n", 300);
    let time = std::fs::metadata(&p).unwrap().modified().unwrap();
    let new = p.with_file_name("new.png");
    png(&new, 200);
    std::fs::File::options().write(true).open(&new).unwrap().set_times(std::fs::FileTimes::new().set_modified(time)).unwrap();
    std::fs::rename(&new, &p).unwrap();
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| shows(h, 200)), "still the old one");
}
/// Seen while only half of it was written; the rest comes later.
#[test]
fn q5_guard_a_file_written_slowly() {
    let (mut h, p) = picture_page("q5h", "# Page\n\n![p](p.png)\n\nThe text below.\n", 300);
    let new = png_bytes(200);
    std::fs::write(&p, &new[..new.len() / 2]).unwrap();
    away_and_back(&mut h);
    settle(&mut h, 200);
    std::fs::write(&p, &new).unwrap();
    assert!(wait(&mut h, |h| shows(h, 200)), "the whole one is not shown");
    // Emptied first, and written at once.
    std::fs::write(&p, "").unwrap();
    away_and_back(&mut h);
    png(&p, 150);
    assert!(wait(&mut h, |h| shows(h, 150)), "the third one is not shown");
}
/// Deleted: it says so, and does not go on showing the old one. Nor for a
/// file that is no picture any more.
#[test]
fn q5_guard_deleted_and_damaged() {
    let (mut h, p) = picture_page("q5i", "# Page\n\n![p](p.png)\n\nThe text below.\n", 300);
    std::fs::remove_file(&p).unwrap();
    assert!(wait(&mut h, |h| pictures(h).is_empty() && sees(h, "not found")), "deleted, but still shown");
    png(&p, 200);
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| shows(h, 200)), "made again, but not shown");
    std::fs::write(&p, "this is no picture").unwrap();
    assert!(wait(&mut h, |h| pictures(h).is_empty()), "damaged, but the old one is still shown");
    png(&p, 250);
    assert!(wait(&mut h, |h| shows(h, 250)), "whole again, but not shown");
}
/// Written many times while nobody waits: in the end the last one is shown.
#[test]
fn q5_guard_the_last_one_wins() {
    let (mut h, p) = picture_page("q5j", "# Page\n\n![p](p.png)\n\nThe text below.\n", 300);
    for k in 1..=40 {
        png(&p, if k % 2 == 0 { 100 + k } else { 700 });
        h.event(egui::Event::WindowFocused(true));
        h.run_steps(1 + k as usize % 3);
    }
    assert!(wait(&mut h, |h| shows(h, 140)), "{:?}", pictures(&h));
    settle(&mut h, 1200);
    assert!(shows(&h, 140));
}

// ------------------------------------------------------------------ 6: a path from the project's top folder

fn project(name: &str, md: &str) -> (H, PathBuf) {
    let a = file(&format!("{name}/project/docs/deep"), "a.md", md);
    let root = a.ancestors().nth(3).unwrap().to_path_buf();
    std::fs::create_dir_all(root.join("images")).unwrap();
    (page(vec![a, file(name, "o.txt", "plain\n")]), root)
}
#[test]
fn q6_a_picture_from_the_top_folder_is_made_later() {
    for (k, go) in [away_and_back as fn(&mut H), other_tab_and_back].into_iter().enumerate() {
        let (mut h, root) = project(&format!("q6a{k}"), "# Page\n\n![x](/images/x.png)\n\nEnd.\n");
        assert!(sees(&h, "not found"), "test setup");
        png(&root.join("images/x.png"), 90);
        go(&mut h);
        assert!(wait(&mut h, |h| shows(h, 90)), "still not found, way {k}");
    }
}
/// The note with the picture is shown within another one.
#[test]
fn q6_related_in_an_embedded_note() {
    let (mut h, root) = project("q6b", "# Page\n\n![[inner]]\n\nEnd.\n");
    std::fs::write(root.join("docs/deep/inner.md"), "inside\n\n![x](/images/x.png)\n").unwrap();
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| sees(h, "inside") && sees(h, "not found")), "test setup");
    png(&root.join("images/x.png"), 90);
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| shows(h, 90)));
}
/// Written with `%20`, as such an address has to be: not found even if it was
/// there all the time.
#[test]
fn q6_related_a_space_in_the_name() {
    let a = file("q6c/project/docs", "a.md", "# Page\n\n![x](/images/my%20plot.png)\n\nEnd.\n");
    let images = a.ancestors().nth(2).unwrap().join("images");
    std::fs::create_dir_all(&images).unwrap();
    png(&images.join("my plot.png"), 90);
    let mut h = page(vec![a]);
    assert!(wait(&mut h, |h| shows(h, 90)));
}
#[test]
fn q6_guard_other_paths() {
    for (k, (src, to)) in [("y.png", "docs/deep/y.png"), ("../z.png", "docs/z.png"), ("sub/w.png", "docs/deep/sub/w.png")].into_iter().enumerate() {
        let (mut h, root) = project(&format!("q6d{k}"), &format!("# Page\n\n![x]({src})\n\nEnd.\n"));
        assert!(sees(&h, "not found"), "test setup");
        std::fs::create_dir_all(root.join(to).parent().unwrap()).unwrap();
        png(&root.join(to), 90);
        away_and_back(&mut h);
        assert!(wait(&mut h, |h| shows(h, 90)), "{src}");
    }
    // There from the beginning, and deleted later.
    let a = file("q6e/project/docs", "a.md", "# Page\n\n![x](/images/x.png)\n\nEnd.\n");
    let p = file("q6e/project/images", "x.png", png_bytes(90));
    let mut h = page(vec![a]);
    assert!(wait(&mut h, |h| shows(h, 90)));
    std::fs::remove_file(p).unwrap();
    away_and_back(&mut h);
    assert!(wait(&mut h, |h| sees(h, "not found")));
}

// ------------------------------------------------------------------ 7: from the list of small ones

/// Both windows side by side: a script makes the plot for the first time.
#[test]
fn q7_a_file_is_made_while_the_page_is_shown() {
    let a = file("q7a", "a.md", "# Page\n\n![x](x.png)\n\n![[later]]\n\nEnd.\n");
    let mut h = page(vec![a.clone()]);
    assert!(sees(&h, "not found"), "test setup");
    png(&a.with_file_name("x.png"), 90);
    std::fs::write(a.with_file_name("later.md"), "made later\n").unwrap();
    assert!(wait(&mut h, |h| shows(h, 90)), "the picture");
    assert!(wait(&mut h, |h| sees(h, "made later")), "the note");
}
/// The work for each file does not grow with the number of files.
#[test]
fn q7_opening_many_files_at_once() {
    let files: Vec<PathBuf> = (0..150).map(|i| file("q7b", &format!("f{i}.txt"), "x\n")).collect();
    let mut h = open60(vec![]);
    let mut cost = |v: &[PathBuf]| {
        counted::start(0);
        h.state_mut().open_paths(v.to_vec());
        counted::resolved()
    };
    let (few, many) = (cost(&files[..50]), cost(&files[50..]));
    assert_eq!(h.state().docs.len(), 150, "test setup");
    assert!(many <= few * 4 + 100, "{few} paths resolved for the first 50 files, {many} for 100 more");
}
#[test]
fn q7_guard_the_same_file_opens_once() {
    let a = file("q7c", "a.txt", "x\n");
    let link = a.with_file_name("link.txt");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&a, &link).unwrap();
    let dotted = a.parent().unwrap().join("../q7c/a.txt");
    let new = a.with_file_name("not-yet.txt");
    let mut h = open60(vec![a.clone(), link.clone(), dotted.clone(), new.clone(), new.clone(), file("q7c", "b.txt", "y\n"), a.clone()]);
    assert_eq!(h.state().docs.len(), 3, "{:?}", h.state().docs.iter().map(|d| d.path.clone()).collect::<Vec<_>>());
    assert_eq!(h.state().active, 0);
    h.state_mut().open_paths(vec![link, dotted, new]);
    assert_eq!((h.state().docs.len(), h.state().active), (3, 1));
}
