//! Proofs for round 13, part b, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; bx are found while proving.
//! Run each in its own process: they share one session folder per process.
use super::feat_files::{click, open60};
use super::regress2::{C, H, N, file, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::{Caret, Document};

const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

// ------------------------------------------------------------------ helpers

/// The window with one file, the keyboard in its text.
fn with(name: &str, t: &str) -> H {
    let mut h = open60(vec![file(&format!("r13b-{name}"), name, t)]);
    h.state_mut().settings.editor.insert_spaces = true;
    h.state_mut().settings.editor.tab_width = 4;
    let id = h.state().editor.id();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(3);
    assert!(text(&h) == t && h.state().editor_has_focus(&h.ctx), "test setup");
    h
}
fn event(h: &mut H, e: egui::Event) {
    h.event(e);
    h.run_steps(2);
}
fn go(h: &mut H, line: usize, col: usize) {
    let d = h.state_mut().doc_mut();
    let p = editor::pos_of(d, line, col);
    d.set_cursor(p, false);
    h.run_steps(2);
}
fn select(h: &mut H, a: usize, b: usize) {
    h.state_mut().doc_mut().select(a, b);
    h.run_steps(2);
}
fn carets(h: &mut H, all: Vec<(usize, usize)>, main: usize) {
    let n = all.len();
    h.state_mut().doc_mut().set_carets(all.into_iter().map(|(a, c)| Caret { anchor: a, cursor: c, goal: None }).collect(), main);
    h.run_steps(2);
    assert_eq!(h.state().doc().extra.len() + 1, n, "test setup");
}
/// Cursors at these places (line, column), the last one the main one.
fn cursors(h: &mut H, at: &[(usize, usize)]) {
    let all = at.iter().map(|&(l, c)| editor::pos_of(h.state().doc(), l, c)).map(|p| (p, p)).collect();
    carets(h, all, at.len() - 1);
}
fn line(h: &H) -> usize {
    h.state().doc().line_of(h.state().doc().cursor)
}
fn bookmark(h: &mut H, l: usize) {
    go(h, l, 0);
    press(h, C, Key::F2);
    assert!(h.state().doc().bookmarks.contains(&l), "test setup");
}
fn marks(h: &H) -> Vec<usize> {
    h.state().doc().bookmarks.clone()
}
fn undo(h: &mut H) {
    press(h, C, Key::Z);
}
/// With the bar open: these words, and the button.
fn replace_all(h: &mut H, find: &str, with: &str) {
    if !h.state().replace_open {
        press(h, C, Key::H);
    }
    h.state_mut().search.query.text = find.into();
    h.run_steps(2);
    h.state_mut().search.replace = with.into();
    h.run_steps(1);
    click(h, "Replace All");
}
/// What the clipboard is given by this.
fn clipboard(h: &mut H, f: impl Fn(&mut H)) -> Option<String> {
    f(h);
    let mut last = None;
    for _ in 0..3 {
        h.run_steps(1);
        for c in &h.output().platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                last = Some(t.clone());
            }
        }
    }
    last
}
struct Rnd(u64);
impl Rnd {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % n as u64) as usize
    }
}


fn focus(h: &mut H) {
    let id = h.state().editor.id();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(3);
    assert!(h.state().editor_has_focus(&h.ctx), "test setup");
}
fn ranges(h: &H) -> Vec<(usize, usize)> {
    h.state().doc().carets().0.iter().map(Caret::range).collect()
}
fn copy(h: &mut H) -> String {
    clipboard(h, |h| h.event(egui::Event::Copy)).expect("nothing was copied")
}
fn cut(h: &mut H) -> String {
    clipboard(h, |h| h.event(egui::Event::Cut)).expect("nothing was cut")
}
fn paste(h: &mut H, t: &str) {
    event(h, egui::Event::Paste(t.into()));
}
fn record(h: &mut H, f: impl FnOnce(&mut H)) {
    press(h, CS, Key::R);
    assert!(h.state().recording.is_some(), "test setup");
    f(h);
    press(h, CS, Key::R);
    assert!(h.state().recording.is_none() && !h.state().last_macro.is_empty(), "test setup");
}
/// Where a place of the text is in the window.
fn spot(h: &mut H, p: usize) -> egui::Pos2 {
    h.state_mut().doc_mut().set_cursor(p, false);
    h.run_steps(3);
    h.state().editor.cursor_at.expect("test setup").center()
}
fn mouse(h: &mut H, p: egui::Pos2, down: Option<bool>, m: Modifiers) {
    h.event(egui::Event::ModifiersChanged(m));
    h.event(egui::Event::PointerMoved(p));
    if let Some(pressed) = down {
        h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: m });
    }
    h.run_steps(1);
}
fn drag(h: &mut H, a: egui::Pos2, b: egui::Pos2, m: Modifiers) {
    h.run_steps(40);
    mouse(h, a, Some(true), m);
    for i in 1..=6 {
        mouse(h, a + (b - a) * (i as f32 / 6.0), None, m);
    }
    mouse(h, b, Some(false), m);
    mouse(h, b, None, N);
    h.run_steps(2);
}
fn doc_of(t: &str, lang: &str) -> Document {
    let mut d = Document::from_text(t.into(), None, "t".into());
    d.hl.set_syntax(Some(lang.into()));
    d
}
/// The text with all cursors: `|`, and `«` `»` around what is selected.
fn show(d: &Document) -> String {
    let mut marks: Vec<(usize, char)> = Vec::new();
    for c in d.carets().0 {
        let (a, b) = c.range();
        if a == b { marks.push((a, '|')) } else { marks.extend([(a, '«'), (b, '»')]) }
    }
    let mut out: Vec<char> = d.rope.chars().collect();
    for (p, c) in marks.into_iter().rev() {
        out.insert(p, c);
    }
    out.into_iter().collect()
}
fn toast(h: &H) -> String {
    h.state().toast.as_ref().map_or(String::new(), |t| t.0.clone())
}

// ------------------------------------------------------------------ 1: a macro with Find Next, to the end

/// Records it from the top, then plays it to the end of the file.
fn to_the_end(name: &str, t: &str, find: &str, from_top: bool, keys: impl Fn(&mut H)) -> (String, String) {
    let mut h = with(name, t);
    press(&mut h, C, Key::F);
    h.state_mut().search.query.text = find.into();
    h.run_steps(2);
    press(&mut h, N, Key::Escape);
    focus(&mut h);
    go(&mut h, 0, 0);
    record(&mut h, |h| keys(h));
    if from_top {
        undo_all(&mut h);
        assert_eq!(text(&h), t, "test setup");
        go(&mut h, 0, 0);
    }
    run(&mut h, Cmd::PlayToEnd);
    (text(&h), toast(&h))
}
fn undo_all(h: &mut H) {
    while h.state_mut().doc_mut().undo() {}
    h.run_steps(2);
}
fn find_end_semicolon(h: &mut H) {
    press(h, N, Key::F3);
    press(h, N, Key::End);
    type_str(h, ";");
}
#[test]
fn b1_each_match_is_changed_once() {
    let mut bad = String::new();
    for (i, t) in ["foo a\nfoo b\nfoo c\nlast\n", "top\nfoo a\nbar\nfoo b\nlast\n", "foo a\nfoo b\nfoo c"].into_iter().enumerate() {
        let want: String = t.split_inclusive('\n').map(|l| if l.starts_with("foo") { l.trim_end().to_string() + ";" + &l[l.trim_end().len()..] } else { l.into() }).collect();
        let (got, said) = to_the_end(&format!("{i}.txt"), t, "foo", false, find_end_semicolon);
        if got != want {
            bad += &format!("\n{t:?} became {got:?}, not {want:?} ({said})");
        }
    }
    assert!(bad.is_empty(), "Find Next, End, `;` played to the end:{bad}");
}
#[test]
fn b1_guard_played_once_goes_round() {
    let mut h = with("a.txt", "foo a\nfoo b\nlast\n");
    press(&mut h, C, Key::F);
    h.state_mut().search.query.text = "foo".into();
    h.run_steps(2);
    press(&mut h, N, Key::Escape);
    focus(&mut h);
    go(&mut h, 0, 0);
    record(&mut h, find_end_semicolon);
    go(&mut h, 2, 0);
    run(&mut h, Cmd::PlayMacro);
    assert_eq!(text(&h), "foo a;;\nfoo b\nlast\n", "played once, Find Next goes round as the key does");
    // Without Find: down to the last line, one time each.
    let mut h = with("b.txt", "a\nb\nc\n");
    record(&mut h, |h| { type_str(h, "- "); press(h, N, Key::ArrowDown); press(h, N, Key::Home); });
    run(&mut h, Cmd::PlayToEnd);
    assert_eq!(text(&h), "- a\n- b\n- c\n");
    // One that stays where it is: once.
    let mut h = with("c.txt", "a\nb\n");
    record(&mut h, |h| type_str(h, "x"));
    run(&mut h, Cmd::PlayToEnd);
    assert_eq!(text(&h), "xxa\nb\n");
}
/// bx1: Several matches in a line.
#[test]
fn bx1_macro_with_find_and_two_matches_in_a_line() {
    let keys = |h: &mut H| { press(h, N, Key::F3); type_str(h, "X"); };
    let (got, said) = to_the_end("a.txt", "foo foo foo\nfoo\nlast\n", "foo", true, keys);
    assert_eq!(got, "X X X\nX\nlast\n", "Find Next and X, from the top down to the end ({said})");
}

// ------------------------------------------------------------------ 2: bold and italic, by what the page shows

/// Every letter and sign on the page (no blanks), whether bold and italic.
fn read(t: &str) -> Vec<(char, bool, bool)> {
    fn walk(n: &crate::mddom::Node, b: bool, i: bool, out: &mut Vec<(char, bool, bool)>) {
        match n {
            crate::mddom::Node::Text(t) => out.extend(t.chars().filter(|c| !c.is_whitespace()).map(|c| (c, b, i))),
            crate::mddom::Node::El(e) => {
                let (b, i) = (b || matches!(e.tag.as_str(), "strong" | "b"), i || matches!(e.tag.as_str(), "em" | "i"));
                e.kids.iter().for_each(|k| walk(k, b, i, out));
            }
        }
    }
    let mut out = Vec::new();
    crate::mddom::parse(t).iter().for_each(|n| walk(n, false, false, &mut out));
    out
}
fn seen(t: &str) -> String {
    read(t).iter().map(|c| c.0).collect()
}
/// What is bold and what is italic, to be read by people.
fn styled(t: &str) -> String {
    let mut out = String::new();
    for (c, b, i) in read(t) {
        out.push(c);
        if b { out.push('\u{332}') }
        if i { out.push('\u{338}') }
    }
    out
}
/// The words `w12` in it: bold and italic, if all of it is.
fn words_of(t: &str) -> std::collections::BTreeMap<String, (bool, bool)> {
    let r = read(t);
    let (mut out, mut i) = (std::collections::BTreeMap::new(), 0);
    while i < r.len() {
        if r[i].0 != 'w' { i += 1; continue; }
        let n = 1 + r[i + 1..].iter().take_while(|c| c.0.is_ascii_digit()).count();
        let all = &r[i..i + n];
        out.insert(all.iter().map(|c| c.0).collect(), (all.iter().all(|c| c.1), all.iter().all(|c| c.2)));
        i += n;
    }
    out
}
/// Pressed with `a..b` selected, twice. What is wrong, if anything; `None` too
/// where it cannot be done and nothing was changed.
fn pressed(t: &str, a: usize, b: usize, bold: bool, refused: &mut usize) -> Option<String> {
    let mut d = doc_of(t, "Markdown");
    d.select(a, b);
    let sign = if bold { "**" } else { "*" };
    let of = |s: &(bool, bool)| if bold { *s } else { (s.1, s.0) };
    let was = words_of(t);
    let part: String = t.chars().skip(a).take(b - a).collect();
    // The words in the selection.
    let mut chosen = Vec::new();
    for w in was.keys() {
        let ends = |s: &str| s.match_indices(w.as_str()).any(|(i, _)| !s[i + w.len()..].starts_with(|c: char| c.is_ascii_digit()));
        if ends(&part) { chosen.push(w.clone()) }
    }
    if chosen.is_empty() { return None; }
    let on = chosen.iter().filter(|w| of(&was[*w]).0).count();
    let mut now = t.to_string();
    let mut want = on < chosen.len();
    for press in 1..=2 {
        let old = std::mem::replace(&mut now, { crate::mdwrite::toggle(&mut d, sign); d.rope.to_string() });
        let say = |what: &str| Some(format!("{t:?}, {part:?} selected, {} press {press}: {now:?} {what} [{}]", if bold { "bold" } else { "italic" }, styled(&now)));
        if now == old { *refused += 1; return None; }
        if seen(&now) != seen(t) { return say(&format!("is read as {:?}, not {:?}", seen(&now), seen(t))); }
        let is = words_of(&now);
        for (w, s) in &was {
            let right = if chosen.contains(w) { (want, of(s).1) } else { of(s) };
            if of(&is[w]) != right { return say(&format!("{w} is {:?}, not {right:?} (this one, the other)", of(&is[w]))); }
        }
        // But if a mere sign had it already, it is off now.
        let sign_had = read(t).iter().any(|c| !c.0.is_alphanumeric() && of(&(c.1, c.2)).0);
        if press == 2 && on == 0 && now != t && !sign_had { return say("is not the old text"); }
        want = !want;
    }
    // Undo gives it back.
    while d.undo() {}
    (d.rope != t).then(|| format!("undo of {t:?}"))
}
fn all_pressed(cases: &[(&str, bool)]) {
    let bad: Vec<String> = cases.iter().filter_map(|&(t, bold)| {
        let mut no = 0;
        let r = pressed(t, 0, t.trim_end().chars().count(), bold, &mut no);
        r.or((no > 0).then(|| format!("{t:?}: nothing happened")))
    }).collect();
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
/// In the window: pressed twice, the stars are still there.
#[test]
fn b2_stars_of_the_text_stay() {
    let mut bad = String::new();
    for (i, (t, bold)) in [("**kwargs and **args", true), ("*.rs and *.md", false), ("int *a, *b;", false), ("see note* or note*", false), ("- use *.rs and *.md\n- plain", false)].into_iter().enumerate() {
        let mut h = with(&format!("{i}.md"), &format!("{t}\n"));
        let n = t.chars().count();
        select(&mut h, 0, n);
        let c = if bold { Cmd::MdBold } else { Cmd::MdItalic };
        run(&mut h, c);
        let one = text(&h);
        run(&mut h, c);
        let two = text(&h);
        if seen(&one) != seen(t) || two.trim_end() != t {
            bad += &format!("\n{t:?}, {}: {one:?} is read as {:?}; pressed again {two:?}", if bold { "bold" } else { "italic" }, seen(&one));
        }
    }
    assert!(bad.is_empty(), "stars of the text were lost:{bad}");
}
#[test]
fn b2_words_among_stars() {
    all_pressed(&[("**w1 and **w2", true), ("*.w1 and *.w2", false), ("w1* or w2*", false), ("w0 *w1, *w2;", false), ("- w1 *.w2 *.w3\n- w4", false), ("**w1** and **w2", true), ("w1* *w2* w3", false)]);
}
/// `glued`: something stands right beside something else, or stars are left over.
struct Made { t: String, words: usize, glued: bool }
/// Any Markdown: words, stars that are signs or text, links, code, lists.
fn made(r: &mut Rnd) -> Made {
    let (mut t, mut k, mut glued) = (String::new(), 0, false);
    let mut word = |r: &mut Rnd| { k += 1; let _ = r; format!("w{k}") };
    let lines = [1, 1, 1, 2, 3][r.next(5)];
    for l in 0..lines {
        if l > 0 { t += ["\n", "\n", "\n\n"][r.next(3)]; }
        t += ["", "", "", "", "- ", "1. ", "> ", "## "][r.next(8)];
        for i in 0..r.next(6) + 1 {
            if i > 0 { let g = [" ", " ", " ", "", ", ", " - ", ". "][r.next(7)]; glued |= g.is_empty(); t += g; }
            match r.next(17) {
                0..=4 => t += &word(r),
                5 => t += &format!("**{}**", word(r)),
                6 => t += &format!("*{}*", word(r)),
                7 => t += &format!("***{}***", word(r)),
                8 => { let (a, b, c) = (word(r), word(r), word(r)); t += &[format!("**{a} *{b}* {c}**"), format!("*{a} **{b}** {c}*"), format!("**{a} {b} {c}**"), format!("*{a} {b}* {c}")][r.next(4)]; }
                9 => { glued = true; let w = word(r); t += &[format!("*{w}"), format!("**{w}"), format!("{w}*"), format!("{w}**")][r.next(4)]; }
                10 => { glued = true; t += ["*", "**", "\\*", "***"][r.next(4)] }
                11 => { let (a, b) = (word(r), word(r)); t += &[format!("[{a}](u)"), format!("[{a} {b}](u)"), format!("[**{a}** {b}](u)"), format!("**[{a}](u)**")][r.next(4)]; }
                12 => t += &format!("`{}`", word(r)),
                13 => t += &format!("({})", word(r)),
                14 => t += &format!("\"{}\"", word(r)),
                15 => t += &format!("_{}_", word(r)),
                _ => t += &format!("~~{}~~", word(r)),
            }
        }
    }
    Made { t, words: k, glued }
}
/// The rule, against the page: whatever is selected.
/// Where one line cannot be done the others are, so not every chosen word
/// changes. All else holds: what is read, the other style, the words around.
fn done_in_part(t: &str, a: usize, b: usize, bold: bool) -> Option<String> {
    let mut d = doc_of(t, "Markdown");
    d.select(a, b);
    crate::mdwrite::toggle(&mut d, if bold { "**" } else { "*" });
    let new = d.rope.to_string();
    let part: String = t.chars().skip(a).take(b - a).collect();
    let (was, now) = (words_of(t), words_of(&new));
    let mut ways = std::collections::BTreeSet::new();
    let kept = was.iter().all(|(w, s)| {
        let n = now.get(w).copied().unwrap_or_default();
        let (x, y, other) = if bold { (s.0, n.0, s.1 == n.1) } else { (s.1, n.1, s.0 == n.0) };
        if x != y { ways.insert(y); }
        let inside = part.match_indices(w.as_str()).any(|(i, _)| !part[i + w.len()..].starts_with(|c: char| c.is_ascii_digit()));
        other && (x == y || inside)
    });
    let same = seen(&new) == seen(t) && was.len() == now.len() && kept && ways.len() < 2;
    (!same).then(|| format!("{t:?} {a}..{b}, in part: {new:?}"))
}
fn compared(seed: u64, rounds: usize, whole: bool) {
    let _h = open60(vec![]);
    let mut r = Rnd(seed);
    let (mut bad, mut n, mut refused, mut glued, mut parts) = (Vec::new(), 0, 0, 0, 0);
    for _ in 0..rounds {
        let m = made(&mut r);
        if m.words == 0 || m.t.contains("``") { continue; }
        let len = m.t.chars().count();
        let (mut a, mut b) = (0, len);
        if !whole {
            // From the start of some word or sign to the end of another.
            let cs: Vec<char> = m.t.chars().collect();
            let edge = |p: usize| p == 0 || p == len || !(cs[p].is_alphanumeric() && cs[p - 1].is_alphanumeric());
            let all: Vec<usize> = (0..=len).filter(|&p| edge(p)).collect();
            (a, b) = (all[r.next(all.len())], all[r.next(all.len())]);
            if a > b { (a, b) = (b, a) }
            // Not from inside a run of stars or an address: nobody can say what is meant.
            let cut = |p: usize| p > 0 && p < len && cs[p] == cs[p - 1] && "*~".contains(cs[p]);
            let code = |p: usize| cs[..p].iter().filter(|c| **c == '`').count() % 2 == 1;
            if a == b || cut(a) || cut(b) || code(a) || code(b) { continue; }
        }
        n += 1;
        let before = refused;
        let bold = r.next(2) == 0;
        let lines = m.t.chars().skip(a).take(b - a).any(|c| c == '\n');
        if let Some(e) = pressed(&m.t, a, b, bold, &mut refused) {
            if m.glued && lines { parts += 1; bad.extend(done_in_part(&m.t, a, b, bold)); } else { bad.push(e); }
        }
        if refused > before {
            // Only code or a sign right beside a letter cannot be done.
            glued += 1;
            if glued < 12 { println!("refused: {:?} {a}..{b}", m.t); }
            if !m.glued { bad.push(format!("{:?} {a}..{b}: nothing happened", m.t)); }
        }
    }
    bad.sort_by_key(String::len);
    println!("{n} texts, {} wrong, {refused} left as they were, {parts} done in part", bad.len());
    assert!(parts * 50 < n, "{parts} of {n} were done only in part");
    assert!(bad.is_empty(), "{} of {n} wrong, such as\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
    assert!(refused * 50 < n, "{refused} of {n} were left as they were");
}
#[test]
fn b2_any_text_all_selected() {
    compared(21, 20_000, true);
}
#[test]
fn b2_any_text_a_part_selected() {
    compared(22, 20_000, false);
}
/// Without a selection: the word at the cursor.
#[test]
fn b2_guard_the_word_at_the_cursor() {
    for (t, at, bold, want) in [("w1 w2 w3", 4, true, "w1 **w2** w3"), ("w1 **w2** w3", 6, true, "w1 w2 w3"), ("**w1**", 3, false, "***w1***"), ("***w1***", 4, false, "**w1**"), ("*w1 w2", 6, false, "*w1 *w2*")] {
        let mut d = doc_of(t, "Markdown");
        d.set_cursor(at, false);
        crate::mdwrite::toggle(&mut d, if bold { "**" } else { "*" });
        assert_eq!(seen(&d.rope.to_string()), seen(want), "{t:?} at {at}: {:?}", d.rope.to_string());
        assert_eq!(words_of(&d.rope.to_string()), words_of(want), "{t:?} at {at}: {:?}", d.rope.to_string());
        assert!(!d.has_selection());
        crate::mdwrite::toggle(&mut d, if bold { "**" } else { "*" });
        assert_eq!(d.rope.to_string(), t, "pressed again");
        assert_eq!(d.cursor, at);
    }
}

// ------------------------------------------------------------------ 3: blocks that come back

fn there_and_back(h: &mut H, what: &str, bad: &mut String) {
    let t = text(h);
    let was = show(h.state().doc());
    let clip = copy(h);
    paste(h, &clip);
    if text(h) != t { *bad += &format!("\n{what} {was:?}: copied {clip:?}, pasted over itself: {:?}", text(h)); }
    undo_to(h, &t);
    let all = h.state().doc().carets();
    let _ = all;
    let clip = cut(h);
    paste(h, &clip);
    if text(h) != t { *bad += &format!("\n{what} {was:?}: cut {clip:?} and pasted: {:?}", text(h)); }
}
fn undo_to(h: &mut H, t: &str) {
    if text(h) != t { undo(h); }
    assert_eq!(text(h), t, "test setup: undo");
}
#[test]
fn b3_a_block_over_a_tab_or_a_wide_letter() {
    let mut bad = String::new();
    for (i, t) in ["abcdefgh\n\tijkl\nmnopqrst\n", "abcdefgh\n日ijkl\nmnopqrst\n"].into_iter().enumerate() {
        let mut h = with(&format!("{i}.txt"), t);
        let (o, below) = (spot(&mut h, 0), spot(&mut h, 9));
        let w = spot(&mut h, 1).x - o.x;
        go(&mut h, 0, 0);
        // Less than half of the wide one.
        drag(&mut h, o, o + vec2(w * 0.9, 2.0 * (below.y - o.y)), Modifiers::ALT);
        assert_eq!(ranges(&h).first(), Some(&(0, 1)), "test setup: {:?}", ranges(&h));
        there_and_back(&mut h, "block", &mut bad);
    }
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b3_selections_and_a_bare_cursor() {
    let mut bad = String::new();
    let mut h = with("a.txt", "one two\nsix ten\nend\n");
    carets(&mut h, vec![(0, 3), (8, 8), (12, 15)], 0);
    there_and_back(&mut h, "mixed", &mut bad);
    assert!(bad.is_empty(), "{bad}");
}
/// bx2: The same with selections of several lines.
#[test]
fn bx2_selections_with_line_breaks_in_them() {
    let mut bad = String::new();
    let mut h = with("a.txt", "one\ntwo\nsix\nten\nend\n");
    carets(&mut h, vec![(0, 7), (12, 15)], 0);
    there_and_back(&mut h, "lines", &mut bad);
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b3_guard_other_pastes() {
    // Three words copied: a line each at one cursor, one each at three.
    let mut h = with("a.txt", "one two six\n\n1\n2\n3\n");
    carets(&mut h, vec![(0, 3), (4, 7), (8, 11)], 0);
    let clip = copy(&mut h);
    assert_eq!(clip, "one\ntwo\nsix");
    go(&mut h, 1, 0);
    paste(&mut h, &clip);
    assert_eq!(text(&h), "one two six\none\ntwo\nsix\n1\n2\n3\n");
    cursors(&mut h, &[(4, 0), (5, 0), (6, 0)]);
    paste(&mut h, &clip);
    assert_eq!(text(&h), "one two six\none\ntwo\nsix\none1\ntwo2\nsix3\n");
    // Text from elsewhere: all of it at each, if the number does not fit.
    cursors(&mut h, &[(4, 0), (5, 0)]);
    paste(&mut h, "x");
    assert_eq!(text(&h), "one two six\none\ntwo\nsix\nxone1\nxtwo2\nsix3\n");
}

// ------------------------------------------------------------------ 4: whole words that begin or end with a sign

fn found(t: &str, q: &str, regex: bool, range: Option<(usize, usize)>, whole: bool) -> Vec<(usize, usize)> {
    let mut d = Document::from_text(t.into(), None, "t".into());
    d.search_in = range;
    let q = crate::search::Query { text: q.into(), case: true, whole_word: whole, regex };
    let mut s = crate::search::SearchState::new(q, "R".into());
    s.refresh(&d);
    assert_eq!(s.error, None);
    let m = s.matches.clone();
    // Replace All changes the same places, no others.
    let n = crate::search::replace_all(&mut s, &mut d);
    let mut want: Vec<char> = t.chars().collect();
    m.iter().rev().for_each(|&(a, b)| drop(want.splice(a..b, ['R'])));
    assert_eq!((n, d.rope.to_string()), (m.len(), want.iter().collect::<String>()), "Replace All");
    m
}
#[test]
fn b4_whole_word_beside_a_sign() {
    let mut bad = String::new();
    for (t, q, want) in [
        ("a $total b", "$total", vec![(2, 8)]),
        ("x --flag y", "--flag", vec![(2, 8)]),
        ("in C++ it", "C++", vec![(3, 6)]),
        ("#define X", "#define", vec![(0, 7)]),
        ("say (foo) now", "(foo)", vec![(4, 9)]),
        ("a $total2 $total", "$total", vec![(10, 16)]),
        ("MSVC++ C++", "C++", vec![(7, 10)]),
    ] {
        let got = found(t, q, false, None, true);
        if got != want { bad += &format!("\n{q:?} in {t:?}: {got:?}, not {want:?}"); }
        let got = found(t, &regex::escape(q), true, None, true);
        if got != want { bad += &format!("\nas a regular expression, {q:?} in {t:?}: {got:?}, not {want:?}"); }
    }
    assert!(bad.is_empty(), "whole words:{bad}");
}
#[test]
fn b4_whole_word_in_the_window() {
    let mut h = with("a.sh", "echo $total\n");
    press(&mut h, C, Key::H);
    h.state_mut().search.query.whole_word = true;
    replace_all(&mut h, "$total", "$sum");
    assert_eq!(text(&h), "echo $sum\n");
}
#[test]
fn b4_guard_words() {
    assert_eq!(found("foo foobar afoo foo_ foo", "foo", false, None, true), [(0, 3), (21, 24)]);
    assert_eq!(found("foo fob fooo", "fo.", true, None, true), [(0, 3), (4, 7)]);
    assert_eq!(found("cat|cats", "cat|cats", true, None, true), [(0, 3), (4, 8)]);
    assert_eq!(found("ä äh hä", "ä", false, None, true), [(0, 1)]);
    assert_eq!(found("f(x) + f(y)", "f(", false, None, true), [(0, 2), (7, 9)]);
}

// ------------------------------------------------------------------ 5, 6: comments at several cursors, by a model

/// CSS without its comments. `None` if one is not closed.
fn uncommented(t: &str) -> Option<String> {
    let (mut out, mut t) = (String::new(), t);
    while let Some(i) = t.find("/*") {
        out += &t[..i];
        t = &t[i + t[i..].find("*/")? + 2..];
    }
    Some(out + t)
}
fn letters(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}
/// Ctrl+/ twice with these selections. The model: a selection is commented out,
/// and the whole line of a cursor that is in no line of a selection; selected
/// white space is left alone; every cursor stays at its letter, not in a sign.
fn commented(t: &str, all: &[(usize, usize)]) -> Option<String> {
    let mut d = doc_of(t, "CSS");
    d.set_carets(all.iter().map(|&(a, c)| Caret { anchor: a, cursor: c, goal: None }).collect(), 0);
    if d.extra.is_empty() { return None; }
    let was = d.carets();
    let before = show(&d);
    // The model of what is a comment afterwards.
    let cs: Vec<char> = t.chars().collect();
    let blank = |a: usize, b: usize| cs[a..b].iter().all(|c| c.is_whitespace());
    let mut off = vec![false; cs.len()];
    let mut lines = std::collections::HashSet::new();
    for c in &was.0 {
        let (a, b) = c.range();
        if a < b && !blank(a, b) {
            off[a..b].fill(true);
            let (a, b) = (a + cs[a..b].iter().take_while(|c| c.is_whitespace()).count(), b - cs[a..b].iter().rev().take_while(|c| c.is_whitespace()).count());
            lines.extend(d.line_of(a)..=d.line_of(b));
        }
    }
    for c in was.0.iter().filter(|c| c.anchor == c.cursor) {
        let l = d.line_of(c.cursor);
        if !lines.contains(&l) { off[d.line_start(l)..d.line_end(l)].fill(true) }
    }
    let left: String = cs.iter().zip(&off).filter(|(c, off)| !**off && !c.is_whitespace()).map(|(c, _)| *c).collect();
    ops::comment_each(&mut d);
    let once = d.rope.to_string();
    let say = |what: String, d: &Document| Some(format!("{before:?}, once {:?}: {what}", show(d)));
    if uncommented(&once).map(|t| letters(&t)) != Some(left.clone()) { return say(format!("outside of comments should be {left:?}"), &d); }
    let now = d.carets();
    if now.0.len() != was.0.len() { return say(format!("{} cursors, not {}", now.0.len(), was.0.len()), &d); }
    let old = Document::from_text(t.into(), None, "t".into());
    for (x, y) in was.0.iter().zip(&now.0) {
        let plain = |s: String| letters(&s.replace("/*", "").replace("*/", ""));
        let around = |d: &Document, c: &Caret| (d.line_of(c.cursor), plain(d.rope.slice(..c.range().0).to_string()), plain(d.rope.slice(c.range().1..).to_string()));
        if around(&old, x) != around(&d, y) { return say(format!("the cursor at {} is at other letters", x.cursor), &d); }
        // Not behind the closing sign of its line.
        if x.anchor == x.cursor {
            let rest: String = d.rope.slice(y.cursor..d.line_end_of(y.cursor)).to_string();
            let mine = old.rope.slice(old.line_start_of(x.cursor)..old.line_end_of(x.cursor)).to_string();
            if !lines.contains(&old.line_of(x.cursor)) && !mine.trim().is_empty() && !rest.contains("*/") { return say(format!("the cursor at {} is behind the comment of its line", x.cursor), &d); }
        }
    }
    if once == t { return None; }
    if d.extra.is_empty() { return say("one cursor".into(), &d); }
    ops::comment_each(&mut d);
    if d.rope != t { return Some(format!("{before:?}, once {once:?}, twice {:?}", show(&d))); }
    if d.carets().0 != was.0 { return Some(format!("{before:?}, once {once:?}, twice the cursors are {:?}", show(&d))); }
    d.undo();
    if d.rope != once.as_str() || d.carets().0 != now.0 { return Some(format!("{before:?}: undo once {:?}", show(&d))); }
    d.undo();
    (d.rope != t || d.carets().0 != was.0).then(|| format!("{before:?}: undo twice {:?}", show(&d)))
}
#[test]
fn b5_two_cursors_in_a_line_and_a_selection() {
    let t = "a { b: c }\nd { e: f }\ng { h: i }\n";
    let mut h = with("a.css", t);
    carets(&mut h, vec![(16, 16), (19, 19), (22, 28)], 0);
    press(&mut h, C, Key::Slash);
    type_str(&mut h, "X");
    assert_eq!(text(&h), "a { b: c }\n/* d { eX: fX } */\nX i }\n", "Ctrl+/ and X, cursors behind “e” and “f”, “g {{ h:” selected");
    let t = "/* d { e: f } */\n/* g { h: i } */\n";
    let mut h = with("b.css", t);
    carets(&mut h, vec![(5, 5), (8, 8), (17, 33)], 0);
    press(&mut h, C, Key::Slash);
    assert_eq!(show(h.state().doc()), "d |{ e|: f }\n«g { h: i }»\n");
}
#[test]
fn b6_an_empty_line_selected_and_a_cursor_below() {
    let t = "x\n\ny\n";
    let mut h = with("a.css", t);
    carets(&mut h, vec![(2, 3), (4, 4)], 0);
    let n = h.state().doc().extra.len();
    assert_eq!(n, 1, "test setup");
    press(&mut h, C, Key::Slash);
    let once = text(&h);
    press(&mut h, C, Key::Slash);
    assert_eq!(text(&h), t, "Ctrl+/ again, after {once:?}");
}
#[test]
fn b6_any_cursors_and_selections() {
    let _h = open60(vec![]);
    let mut r = Rnd(14);
    let (mut bad, n) = (Vec::new(), 60_000);
    for _ in 0..n {
        let t: String = (0..r.next(16) + 2).map(|_| ["a", "b", "日", " ", "\n", "cde"][r.next(6)]).collect();
        let k = t.chars().count();
        let all: Vec<(usize, usize)> = (0..r.next(4) + 2).map(|_| { let a = r.next(k + 1); (a, if r.next(2) == 0 { a } else { r.next(k + 1) }) }).collect();
        bad.extend(commented(&t, &all));
    }
    bad.sort_by_key(String::len);
    assert!(bad.is_empty(), "{} of {n} wrong, such as\n{}", bad.len(), bad[..bad.len().min(8)].join("\n"));
}

// ------------------------------------------------------------------ 7, 8: bookmarks after undo

#[test]
fn b7_the_first_bookmark_in_pasted_text() {
    let mut h = with("a.txt", "one\ntwo\n");
    go(&mut h, 1, 0);
    paste(&mut h, "x\ny\nz\n");
    bookmark(&mut h, 2);
    undo(&mut h);
    press(&mut h, C, Key::Y);
    assert_eq!(text(&h), "one\nx\ny\nz\ntwo\n", "test setup");
    assert_eq!(marks(&h), [2], "the bookmark was at “y” before undo and redo");
    undo(&mut h);
    press(&mut h, C, Key::Y);
    assert_eq!(marks(&h), [2], "a second time");
}
#[test]
fn b7_guard_bookmarks_set_or_cleared_since() {
    let mut h = with("a.txt", "one\ntwo\nsix\n");
    go(&mut h, 1, 0);
    paste(&mut h, "x\ny\n");
    bookmark(&mut h, 2);
    undo(&mut h);
    run(&mut h, Cmd::ClearBookmarks);
    press(&mut h, C, Key::Y);
    assert_eq!(marks(&h), [0usize; 0], "cleared after undo: redo does not bring it back");
    bookmark(&mut h, 4);
    undo(&mut h);
    assert_eq!(marks(&h), [2], "the one at “six” stays there");
    press(&mut h, C, Key::Y);
    assert_eq!(marks(&h), [4]);
}
#[test]
fn b8_a_macro_that_undoes_what_was_before_it() {
    let mut h = with("a.txt", "one\ntwo\nsix\nten\nend\n");
    bookmark(&mut h, 3);
    // Undo and `z`, recorded somewhere harmless.
    go(&mut h, 0, 0);
    paste(&mut h, "q");
    record(&mut h, |h| { undo(h); type_str(h, "z"); });
    undo(&mut h);
    assert_eq!((text(&h).as_str(), marks(&h)), ("one\ntwo\nsix\nten\nend\n", vec![3]), "test setup");
    go(&mut h, 0, 0);
    paste(&mut h, "1\n2\n");
    assert_eq!(marks(&h), [5], "test setup");
    run(&mut h, Cmd::PlayMacro);
    assert_eq!(marks(&h), [3], "test setup: {:?}", text(&h));
    undo(&mut h);
    assert_eq!(text(&h), "one\ntwo\nsix\nten\nend\n");
    assert_eq!(marks(&h), [3], "the bookmark at “ten”, after the macro was undone");
    press(&mut h, C, Key::Y);
    assert_eq!(marks(&h), [3], "and done again");
}

// ------------------------------------------------------------------ 9: cursors after undo

#[test]
fn b9_all_cursors_come_back() {
    let mut bad = String::new();
    for c in [Cmd::TrimTrailing, Cmd::TabsToSpaces, Cmd::SortAsc, Cmd::Reverse, Cmd::RemoveEmpty, Cmd::Dedup] {
        let mut h = with(&format!("{c:?}.txt"), "b\tx  \n\na\ty\na\ty\nc\n");
        cursors(&mut h, &[(0, 1), (2, 1), (4, 1)]);
        let was = ranges(&h);
        let t = text(&h);
        run(&mut h, c);
        assert_ne!(text(&h), t, "test setup: {c:?}");
        let after = ranges(&h);
        undo(&mut h);
        assert_eq!(text(&h), t);
        if ranges(&h) != was { bad += &format!("\n{c:?} and undo: {:?}, not {was:?}", ranges(&h)); }
        press(&mut h, C, Key::Y);
        if ranges(&h) != after { bad += &format!("\n{c:?} and redo: {:?}, not {after:?}", ranges(&h)); }
    }
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b9_guard_one_cursor() {
    let mut h = with("a.txt", "b  \na\n");
    go(&mut h, 1, 1);
    run(&mut h, Cmd::TrimTrailing);
    cursors(&mut h, &[(0, 0), (1, 0)]);
    undo(&mut h);
    assert_eq!(ranges(&h), [(5, 5)], "cursors that were set later are not those of the step");
}

// ------------------------------------------------------------------ 10: upper case that gets longer

#[test]
fn b10_upper_case_leaves_the_cursor() {
    let mut bad = String::new();
    // Behind the same letter as before.
    for (i, (t, at, want)) in [("die straße b\n", 6, "die SzTRASSE b\n"), ("die straße b\n", 9, "die STRASSzE b\n"), ("die straße b\n", 10, "die STRASSEz b\n"), ("ﬁn\n", 0, "zFIN\n")].into_iter().enumerate() {
        let mut h = with(&format!("{i}.txt"), t);
        let at = if i == 0 { 5 } else { at };
        select(&mut h, at, at);
        run(&mut h, Cmd::Upper);
        type_str(&mut h, "z");
        if text(&h) != want { bad += &format!("\n{t:?}, cursor at {at}, upper case, z: {:?}, not {want:?}", text(&h)); }
    }
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b10_guard_a_selection_stays_selected() {
    let mut h = with("a.txt", "die straße b\n");
    select(&mut h, 4, 10);
    run(&mut h, Cmd::Upper);
    assert_eq!(show(h.state().doc()), "die «STRASSE» b\n");
}

// ------------------------------------------------------------------ 11: a bracket over a selection

#[test]
fn b11_a_bracket_over_a_selection_is_one_step() {
    let t = "if (a) {\n    b;\n    old();\n";
    let mut h = with("a.js", t);
    select(&mut h, 20, 26);
    type_str(&mut h, "}");
    assert_eq!(text(&h), "if (a) {\n    b;\n}\n", "test setup");
    undo(&mut h);
    assert_eq!(text(&h), t, "one undo after typing one bracket over a selection");
    assert_eq!(ranges(&h), [(20, 26)]);
    press(&mut h, C, Key::Y);
    assert_eq!(show(h.state().doc()), "if (a) {\n    b;\n}|\n");
}
#[test]
fn b11_guard_without_a_selection() {
    let t = "if (a) {\n    b;\n    \n";
    let mut h = with("a.js", t);
    go(&mut h, 2, 4);
    type_str(&mut h, "}");
    assert_eq!(text(&h), "if (a) {\n    b;\n}\n");
    undo(&mut h);
    assert_eq!(text(&h), t);
}

// ------------------------------------------------------------------ 12: tabs behind wide letters

#[test]
fn b12_what_is_behind_a_tab_stays_where_it_is() {
    let mut bad = String::new();
    for (i, t) in ["日本\tx\n", "e\u{301}\tx\n", "a日\tb\tx\n", "日本日本\tx\n"].into_iter().enumerate() {
        let mut h = with(&format!("{i}.txt"), t);
        let at = |h: &mut H| { let p = text(h).chars().position(|c| c == 'x').unwrap(); spot(h, p).x };
        let was = at(&mut h);
        run(&mut h, Cmd::TabsToSpaces);
        let now = at(&mut h);
        assert!(!text(&h).contains('\t'));
        if (was - now).abs() > 1.0 { bad += &format!("\n{t:?} became {:?}: “x” went from {was} to {now}", text(&h)); }
    }
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b12_guard_plain_letters() {
    let mut h = with("a.txt", "ab\tx\n\t\ty\nabcd\tz\n");
    run(&mut h, Cmd::TabsToSpaces);
    assert_eq!(text(&h), "ab  x\n        y\nabcd    z\n");
}

// ------------------------------------------------------------------ 13: only in the selection

#[test]
fn b13_matches_that_would_begin_before_the_range() {
    let mut bad = String::new();
    for (t, q, regex, range, want) in [
        ("aaa aaa", "aa", false, (1, 3), vec![(1, 3)]),
        ("a     b", "  ", false, (2, 4), vec![(2, 4)]),
        ("12345", r"\d+", true, (1, 3), vec![(1, 3)]),
        ("cat one cat two", "cat.*", true, (0, 7), vec![(0, 7)]),
        ("aaaaa", "aa", false, (1, 4), vec![(1, 3)]),
    ] {
        let got = found(t, q, regex, Some(range), false);
        if got != want { bad += &format!("\n{q:?} in {t:?}, only {range:?}: {got:?}, not {want:?}"); }
    }
    assert!(bad.is_empty(), "{bad}");
}
#[test]
fn b13_guard_what_is_around_the_range_counts() {
    // The range ends within a word, or begins within a line.
    assert_eq!(found("cats cat", "cat", false, Some((0, 3)), true), []);
    assert_eq!(found("a cat", "^cat", true, Some((2, 5)), false), []);
    assert_eq!(found("cat cat cat", "cat", false, Some((4, 11)), true), [(4, 7), (8, 11)]);
    assert_eq!(found("cat\ncat\ncat", "^cat$", true, Some((4, 7)), false), [(4, 7)]);
}

// ------------------------------------------------------------------ bx: the same file on both sides

/// This side at the top, the other one with its cursor there.
fn both_sides(name: &str, t: &str, line: usize, col: usize) -> H {
    let mut h = with(name, t);
    press(&mut h, CA, Key::V);
    press(&mut h, N, Key::F8);
    go(&mut h, line, col);
    h.run_steps(5);
    press(&mut h, N, Key::F8);
    h.run_steps(3);
    assert!(h.state().doc().other_view.is_some(), "test setup");
    h
}
fn lines60() -> String {
    (0..60).map(|i| format!("L{i:02} {}\n", ["(word)  ", "a\tb", "x = 1;", "  more here "][i % 4])).collect()
}
/// Whatever is done on this side, the other one keeps its cursor and its first
/// line, as long as their lines are not changed themselves.
#[test]
fn bx3_guard_the_other_side_stays_at_its_text() {
    use Cmd::*;
    let mut r = Rnd(5);
    let mut bad = Vec::new();
    let mut n = 0;
    for round in 0..12 {
        let mut h = both_sides(&format!("f{round}.js"), &lines60(), 20 + r.next(35), r.next(4));
        let mut log: Vec<String> = Vec::new();
        for _ in 0..120 {
            let spots = |h: &H| {
                let d = h.state().doc();
                let v = d.other_view.as_ref().unwrap();
                let l = d.line_of(v.cursor);
                (l, v.cursor - d.line_start(l), v.scroll_line, d.rope.to_string().split('\n').map(str::to_string).collect::<Vec<_>>())
            };
            let was = spots(&h);
            let k = h.state().doc().rope.len_lines();
            match r.next(12) {
                0 | 1 => { let (l, c) = (r.next(k), r.next(9)); go(&mut h, l, c); continue }
                2 => { let n = h.state().doc().len_chars(); let a = r.next(n + 1); let b = (a + r.next(40)).min(n); select(&mut h, a, b); continue }
                3 => { let all = [(r.next(k), 1), (r.next(k), 2)]; if all[0].0 == all[1].0 { continue } cursors(&mut h, &all); continue }
                4 => { let s = ["q", "(", "}", " "][r.next(4)]; log.push(format!("type {s:?}")); type_str(&mut h, s) }
                5 => { log.push("paste".into()); paste(&mut h, "p1\np2\n") }
                6 => { let k = [Key::Enter, Key::Backspace, Key::Delete, Key::Tab][r.next(4)]; log.push(format!("{k:?}")); press(&mut h, N, k) }
                7 | 8 => { log.push("undo".into()); undo(&mut h) }
                9 => { log.push("redo".into()); press(&mut h, C, Key::Y) }
                _ => { let c = [Duplicate, DeleteLine, MoveUp, MoveDown, ToggleComment, JoinLines, TrimTrailing, TabsToSpaces, Indent, Outdent, RemoveEmpty][r.next(11)]; log.push(format!("{c:?} {:?}", ranges(&h))); run(&mut h, c) }
            }
            let now = spots(&h);
            for (what, a, b) in [("cursor", was.0, now.0), ("first line", was.2, now.2)] {
                let (x, y) = (was.3.get(a), now.3.get(b));
                // At the top it stays at the top, and a moved line may leave it.
                if what == "first line" && (a == 0 || log.last().unwrap().starts_with("Move")) { continue }
                let only = |v: &Vec<String>| v.iter().filter(|l| Some(*l) == x).count() == 1;
                if x.is_some_and(|x| !x.is_empty()) && only(&was.3) && only(&now.3) {
                    n += 1;
                    if x != y || what == "cursor" && was.1 != now.1 {
                        bad.push(format!("round {round}, {}: the other side's {what} went from {x:?} {} to {y:?} {}", log.last().unwrap(), was.1, now.1));
                    }
                }
            }
        }
    }
    println!("{n} compared");
    assert!(bad.is_empty(), "{} of {n}, such as\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
}
/// Going over to the other side finds all of its cursors.
#[test]
fn bx4_several_cursors_on_the_other_side() {
    let mut h = both_sides("a.txt", &lines60(), 0, 0);
    press(&mut h, N, Key::F8);
    cursors(&mut h, &[(30, 1), (31, 1), (32, 1)]);
    press(&mut h, N, Key::F8);
    press(&mut h, N, Key::F8);
    assert_eq!(ranges(&h).len(), 3, "test setup: there and back");
    press(&mut h, N, Key::F8);
    go(&mut h, 2, 0);
    type_str(&mut h, "x");
    press(&mut h, N, Key::F8);
    let d = h.state().doc();
    let at: Vec<(usize, usize)> = d.carets().0.iter().map(|c| (d.line_of(c.cursor), c.cursor - d.line_start_of(c.cursor))).collect();
    assert_eq!(at, [(30, 1), (31, 1), (32, 1)], "three cursors on this side, one letter typed on the other");
}
/// Undone from the other side: the text comes back, both cursors are in it.
#[test]
fn bx5_guard_undo_from_the_other_side() {
    let t = lines60();
    let mut h = both_sides("a.txt", &t, 40, 2);
    let mut r = Rnd(8);
    for _ in 0..300 {
        match r.next(6) {
            0 => press(&mut h, N, Key::F8),
            1 => { let n = h.state().doc().len_chars(); let (a, b) = (r.next(n + 1), r.next(n + 1)); select(&mut h, a, b); }
            2 => type_str(&mut h, "é"),
            3 => run(&mut h, [Cmd::DeleteLine, Cmd::Reverse, Cmd::Fold, Cmd::ToggleComment][r.next(4)]),
            4 => undo(&mut h),
            _ => press(&mut h, N, [Key::Delete, Key::Enter, Key::PageDown, Key::End][r.next(4)]),
        }
        let d = h.state().doc();
        let v = d.other_view.as_ref().unwrap();
        assert!(d.cursor.max(d.anchor).max(v.cursor).max(v.anchor) <= d.len_chars() && v.scroll_line < d.rope.len_lines());
    }
    undo_all(&mut h);
    assert_eq!(text(&h), t);
}

// ------------------------------------------------------------------ bx: right to left

/// Where each letter of this line is drawn: its left and right edge.
fn drawn(h: &H, line: &str) -> Vec<(char, f32, f32)> {
    let mut out = Vec::new();
    for s in &h.output().shapes {
        let mut todo = vec![&s.shape];
        while let Some(x) = todo.pop() {
            match x {
                egui::Shape::Vec(v) => todo.extend(v),
                egui::Shape::Text(t) if !t.galley.text().trim().is_empty() && line.contains(t.galley.text().trim()) => {
                    for row in &t.galley.rows {
                        out.extend(row.glyphs.iter().map(|g| (g.chr, t.pos.x + row.pos.x + g.pos.x, t.pos.x + row.pos.x + g.pos.x + g.advance_width)));
                    }
                }
                _ => {}
            }
        }
    }
    out
}
/// The cursor before a letter is drawn at an edge of that letter.
#[test]
#[ignore = "a known limit, in the README"]
fn bx6_the_cursor_is_at_its_letter() {
    let mut bad = String::new();
    for (i, t) in ["abc def", "שלום עולם", "abc שלום 123", "مرحبا"].into_iter().enumerate() {
        let mut h = with(&format!("{i}.txt"), &format!("{t}\n"));
        let xs: Vec<f32> = (0..=t.chars().count()).map(|p| spot(&mut h, p).x).collect();
        let glyphs = drawn(&h, t);
        println!("{t:?}\n  cursors {xs:?}\n  drawn {glyphs:?}");
        for (p, c) in t.chars().enumerate().filter(|c| !c.1.is_whitespace()) {
            let Some(g) = glyphs.iter().find(|g| g.0 == c) else { bad += &format!("\n{t:?}: {c:?} is not drawn"); continue };
            if t.matches(c).count() == 1 && (g.1 - xs[p]).abs() > 2.0 && (g.2 - xs[p]).abs() > 2.0 {
                bad += &format!("\n{t:?}: the cursor before {c:?} is at {}, the letter from {} to {}", xs[p], g.1, g.2);
            }
        }
    }
    assert!(bad.is_empty(), "{bad}");
}
/// Hebrew is read from the right: its first letter is right of the second.
#[test]
fn bx7_guard_a_hebrew_word_is_drawn_from_the_right() {
    let mut h = with("a.txt", "שלום\n");
    go(&mut h, 1, 0);
    let g = drawn(&h, "שלום");
    let x = |c: char| g.iter().find(|g| g.0 == c).unwrap_or_else(|| panic!("{c} is not drawn: {g:?}")).1;
    assert!(x('ש') > x('ל') && x('ל') > x('ו'), "drawn from left to right, so the word is mirrored: {g:?}");
}
/// A click between two letters of a Hebrew word, then Backspace and Delete.
#[test]
#[ignore = "a known limit, in the README"]
fn bx7_a_click_in_a_hebrew_word() {
    let mut h = with("a.txt", "שלוח\n");
    go(&mut h, 1, 0);
    let g = drawn(&h, "שלוח");
    // In the middle between where two letters are drawn, so between both.
    let of = |c: char| { let g = g.iter().find(|g| g.0 == c).expect("test setup"); (g.1 + g.2) / 2.0 };
    let y = spot(&mut h, 0).y;
    let p = pos2((of('ש') + of('ל')) / 2.0, y);
    drag(&mut h, p, p, N);
    press(&mut h, N, Key::Backspace);
    press(&mut h, N, Key::Delete);
    assert_eq!(text(&h), "וח\n", "clicked between ש and ל as they are drawn, then Backspace and Delete");
}

/// Cursors of the other side that typing brings together are one.
#[test]
fn bx4_cursors_that_meet_on_the_other_side() {
    use crate::document::{Caret, Document};
    let mut d = Document::new_untitled(1);
    d.insert_block("one two three\n");
    let at = |p| Caret { anchor: p, cursor: p, goal: None };
    d.set_carets(vec![at(4), at(5), at(9)], 0);
    d.swap_view();
    d.extra.clear();
    d.replace_range(3, 7, "");
    d.swap_view();
    if d.extra.is_empty() {
        d.swap_view();
    }
    let all: Vec<usize> = d.carets().0.iter().map(|c| c.cursor).collect();
    assert_eq!(all, [3, 5]);
}
