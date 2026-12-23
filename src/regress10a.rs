//! Proofs for round 10, letter a: saving, replacing in many files, following
//! logs, encodings and the terminal command, driven through the real window.
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! Run each in its own process: they share one session folder per process.
use super::regress2::{C, H, N, file, open, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use egui_kittest::kittest::{NodeT, Queryable};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

// ------------------------------------------------------------------ helpers

/// Until it is so, or for as many seconds.
fn wait_s(h: &mut H, most: u64, done: impl Fn(&H) -> bool) -> bool {
    let t = Instant::now();
    while !done(h) && t.elapsed().as_secs() < most {
        std::thread::sleep(Duration::from_millis(10));
        h.run_steps(1);
    }
    done(h)
}
fn wait(h: &mut H, done: impl Fn(&H) -> bool) -> bool {
    wait_s(h, 8, done)
}
fn has(h: &H, label: &str) -> bool {
    h.query_all_by_label(label).next().is_some()
}
/// The lowest with this name: what a question asks is below the bars.
fn click(h: &mut H, label: &str) {
    let n = h.query_all_by_label(label).max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()));
    n.unwrap_or_else(|| panic!("test setup: no “{label}”")).click();
    h.run_steps(4);
}
fn read(p: &Path) -> String {
    std::fs::read(p).map_or_else(|e| format!("({e})"), |b| b.escape_ascii().to_string())
}
fn add(p: &Path, b: &[u8]) {
    std::fs::OpenOptions::new().append(true).open(p).unwrap().write_all(b).unwrap();
}
/// All text on the last frame.
fn painted(h: &H) -> Vec<String> {
    fn walk(s: &egui::Shape, out: &mut Vec<String>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => out.push(t.galley.text().to_string()),
            _ => {}
        }
    }
    let mut out = Vec::new();
    h.output().shapes.iter().for_each(|s| walk(&s.shape, &mut out));
    out
}
/// The text of labels that contain this.
fn labels(h: &H, part: &str) -> Vec<String> {
    h.query_all_by_label_contains(part).filter_map(|n| n.accesskit_node().label().or(n.accesskit_node().value())).collect()
}

/// Opens the panel for searching in the folder, with the row for replacing.
fn panel(h: &mut H) {
    h.state_mut().open_find_files(app_files::Where::Folder);
    h.state_mut().find_files.as_mut().unwrap().replacing = true;
    h.run_steps(3);
}
fn find(h: &mut H, q: &str, regex: bool, with: &str) {
    panel(h);
    let f = h.state_mut().find_files.as_mut().unwrap();
    (f.query.text, f.query.regex, f.with) = (q.into(), regex, with.into());
    h.state_mut().start_search();
    assert!(wait_s(h, 20, |h| h.state().find_files.as_ref().unwrap().done.is_some()), "test setup: the search did not end");
    h.run_steps(3);
}
/// Clicks “Replace All…” and returns the number of matches in the question.
fn ask(h: &mut H) -> Option<usize> {
    click(h, "Replace All…");
    let q = labels(h, " match").into_iter().find(|l| l.starts_with("Replace ") && l.ends_with('?'))?;
    q.split(' ').nth(1)?.parse().ok()
}
fn replaced(h: &H) -> Option<usize> {
    labels(h, " replaced").iter().find_map(|l| l.strip_suffix(" replaced")?.parse().ok())
}
/// Answers it, and returns how many were replaced.
fn answer(h: &mut H) -> usize {
    click(h, "Replace");
    assert!(wait_s(h, 30, |h| replaced(h).is_some()), "test setup: replacing did not end");
    h.run_steps(3);
    replaced(h).unwrap()
}
fn replace(h: &mut H) -> usize {
    ask(h).expect("test setup: no question");
    answer(h)
}

fn follow(h: &mut H) {
    run(h, Cmd::FollowEnd);
    assert!(h.state().doc().follow.is_some(), "test setup: not followed");
}
/// Until the window knows the file as it is now.
fn caught_up(h: &mut H, p: &Path) {
    let q = p.to_path_buf();
    assert!(wait(h, move |h| h.state().doc().disk_stamp == fileio::stamp(&q)), "test setup: the window did not notice the change");
    h.run_steps(2);
}

// ------------------------------------------------------------------ 1: Save As, then UTF-8

const LATIN: &[u8] = b"caf\xe9 cr\xe8me br\xfbl\xe9e, voil\xe0 le caf\xe9\n";

/// Types what windows-1252 cannot store. The file is no longer what it was.
fn typed_face(a: &Path) -> H {
    let mut h = open(vec![a.to_path_buf()]);
    assert_eq!(h.state().doc().encoding.name(), "windows-1252", "test setup");
    type_str(&mut h, "\u{1F600}");
    h
}
/// What the Save As window answers.
fn save_as(h: &mut H, p: &Path) {
    let id = h.state().doc().id;
    h.state_mut().dialog_tx.send(DialogResult::SaveAs { doc: id, path: Some(p.to_path_buf()), then_close: false }).unwrap();
    h.run_steps(4);
}

#[test]
fn a1_save_as_writes_the_chosen_file() {
    let (a, b) = (file("a1a", "a.txt", LATIN), file("a1a", "b.txt", "old b\n"));
    let mut h = typed_face(&a);
    save_as(&mut h, &b);
    click(&mut h, "Save as UTF-8");
    let asked = has(&h, "Replace it");
    if asked {
        click(&mut h, "Replace it");
    }
    assert!(
        std::fs::read(&a).unwrap() == LATIN && std::fs::read_to_string(&b).unwrap().starts_with("\u{1F600}café"),
        "Save As to b.txt, “Save as UTF-8”{}: a.txt is now {}, b.txt is {}",
        if asked { ", “Replace it”" } else { "" }, read(&a), read(&b)
    );
}

#[test]
fn a1_save_as_asks_no_second_time() {
    let (a, b) = (file("a1b", "a.txt", LATIN), file("a1b", "b.txt", "old b\n"));
    let mut h = typed_face(&a);
    save_as(&mut h, &b);
    click(&mut h, "Save as UTF-8");
    assert!(!has(&h, "Replace it"), "the Save As window asked about replacing b.txt already, and now: {:?}", labels(&h, "changed on disk"));
}

/// The same question twice when the file really was changed.
#[test]
fn a1_replace_it_is_asked_once() {
    let a = file("a1c", "a.txt", LATIN);
    let mut h = typed_face(&a);
    std::fs::write(&a, "from elsewhere\n").unwrap();
    press(&mut h, C, Key::S);
    click(&mut h, "Replace it");
    click(&mut h, "Save as UTF-8");
    assert!(!has(&h, "Replace it") && std::fs::read_to_string(&a).unwrap().starts_with("\u{1F600}café"), "“Replace it” was answered, then “Save as UTF-8”, and “Replace it” is asked again; a.txt is {}", read(&a));
}

/// Cancelling at the last question leaves everything as it was.
#[test]
fn a1_cancelled_keeps_the_encoding() {
    let a = file("a1d", "a.txt", LATIN);
    let mut h = typed_face(&a);
    press(&mut h, C, Key::S);
    assert!(has(&h, "Save as UTF-8"), "test setup");
    std::fs::write(&a, "from elsewhere\n").unwrap();
    click(&mut h, "Save as UTF-8");
    assert!(has(&h, "Replace it"), "test setup: not asked");
    click(&mut h, "Cancel");
    let d = h.state().doc();
    assert_eq!(d.encoding.name(), "windows-1252", "saving was cancelled and nothing written, but the tab has become {}", d.encoding.name());
}

#[test]
fn a1_guard_a_change_meanwhile_is_asked_about() {
    let a = file("a1e", "a.txt", LATIN);
    let mut h = typed_face(&a);
    press(&mut h, C, Key::S);
    std::fs::write(&a, "from elsewhere\n").unwrap();
    click(&mut h, "Save as UTF-8");
    assert_eq!(read(&a), "from elsewhere\\n", "another program's text was replaced without a question");
    click(&mut h, "Replace it");
    assert!(std::fs::read_to_string(&a).unwrap().starts_with("\u{1F600}café"));
}

#[test]
fn a1_guard_save_and_a_new_name() {
    let a = file("a1f", "a.txt", LATIN);
    let mut h = typed_face(&a);
    let new = a.with_file_name("new.txt");
    save_as(&mut h, &new);
    click(&mut h, "Save as UTF-8");
    assert!(std::fs::read_to_string(&new).unwrap().starts_with("\u{1F600}café") && std::fs::read(&a).unwrap() == LATIN && h.state().asks.is_empty());
    assert_eq!(h.state().doc().path.as_ref(), Some(&new));
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    assert!(std::fs::read_to_string(&new).unwrap().starts_with("\u{1F600}xcafé"));
}

// ------------------------------------------------------------------ 2: closing the panel

fn undo_after_closing(folder: &str, close: impl Fn(&mut H)) {
    let a = file(folder, "a.txt", "red cat\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "red", false, "blue");
    replace(&mut h);
    assert!(read(&a) == "blue cat\\n" && has(&h, "Undo Replacing"), "test setup");
    close(&mut h);
    assert!(!has(&h, "Replace All…"), "test setup: the panel is still there");
    panel(&mut h);
    assert!(has(&h, "Undo Replacing"), "the panel was closed and opened again: “Undo Replacing” is gone, a.txt stays {}", read(&a));
    click(&mut h, "Undo Replacing");
    assert!(wait(&mut h, |_| read(&a) == "red cat\\n"), "undone, but a.txt is {}", read(&a));
}
#[test]
fn a2_undo_survives_the_x() {
    undo_after_closing("a2a", |h| click(h, "Close (Esc)"));
}
#[test]
fn a2_undo_survives_escape() {
    undo_after_closing("a2b", |h| {
        h.state_mut().open_find_files(app_files::Where::Folder);
        h.run_steps(3);
        press(h, N, Key::Escape);
    });
}
#[test]
fn a2_closed_while_replacing() {
    let a = file("a2c", "f000.txt", "red\n");
    let dir = a.parent().unwrap().to_path_buf();
    let all: Vec<PathBuf> = (0..150).map(|i| dir.join(format!("f{i:03}.txt"))).collect();
    all.iter().for_each(|p| std::fs::write(p, "red\n").unwrap());
    let mut h = open(vec![dir]);
    find(&mut h, "red", false, "blue");
    ask(&mut h).unwrap();
    click(&mut h, "Replace");
    click(&mut h, "Close (Esc)");
    let blue = |all: &[PathBuf]| all.iter().filter(|p| read(p) == "blue\\n").count();
    // Stopping would be fine too, as long as it can be taken back.
    let mut last = usize::MAX;
    let t = Instant::now();
    while t.elapsed().as_secs() < 20 && (last != blue(&all) || last == 0) {
        last = blue(&all);
        std::thread::sleep(Duration::from_millis(400));
        h.run_steps(1);
    }
    panel(&mut h);
    assert!(wait(&mut h, |h| has(h, "Undo Replacing")), "the panel was closed while it said “Replacing…”: {last} of 150 files were changed, and there is nothing to take that back");
    click(&mut h, "Undo Replacing");
    assert!(wait_s(&mut h, 20, |_| blue(&all) == 0), "{} files were not put back", blue(&all));
}
#[test]
fn a2_guard_only_the_last_replacing() {
    let a = file("a2d", "a.txt", "red cat\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "red", false, "blue");
    replace(&mut h);
    find(&mut h, "blue", false, "green");
    replace(&mut h);
    assert_eq!(read(&a), "green cat\\n");
    click(&mut h, "Undo Replacing");
    assert!(wait(&mut h, |_| read(&a) == "blue cat\\n"), "{}", read(&a));
}

// ------------------------------------------------------------------ 3: how many are replaced

#[test]
fn a3_the_question_says_how_many() {
    let a = file("a3a", "a.min.js", "x=1;".repeat(5000));
    let b = file("a3a", "b.min.js", "x=1;".repeat(3000));
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "x", false, "y");
    let asked = ask(&mut h);
    let done = answer(&mut h);
    let ys = |p| std::fs::read_to_string(p).unwrap().matches('y').count();
    assert_eq!(asked, Some(done), "the question was about {asked:?} matches, but {} were replaced", ys(&a) + ys(&b));
}
#[test]
fn a3_too_many_in_one_line() {
    let a = file("a3b", "a.min.js", "x=1;".repeat(30_000));
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "x", false, "y");
    let asked = ask(&mut h);
    assert!(asked.is_none() || asked == Some(30_000), "more matches than are ever listed (20,000), but replacing is offered, for {asked:?} instead of 30000");
}
#[test]
fn a3_a_change_further_along_the_line() {
    let a = file("a3c", "a.min.js", "x=1;".repeat(2000));
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "x", false, "y");
    let mut t = std::fs::read_to_string(&a).unwrap();
    t.insert_str(4000, "max=max(x);");
    std::fs::write(&a, &t).unwrap();
    replace(&mut h);
    let now = std::fs::read_to_string(&a).unwrap();
    assert!(now == t, "another program added “max=max(x);” after the search; instead of being left alone it became “{}”", &now[4000..4011]);
}
#[test]
fn a3_matches_at_a_line_break() {
    let a = file("a3d", "a.txt", "a\n\nb\n\nc\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, r"\n\n", true, "\\n");
    let asked = ask(&mut h);
    let done = answer(&mut h);
    assert!(read(&a) == "a\\nb\\nc\\n" && done == 2, "test setup: {done} {}", read(&a));
    assert_eq!(asked, Some(2), "two matches were replaced, the question was about {asked:?}");
}
#[test]
fn a3_guard_all_of_a_long_line_and_back() {
    let old = "x=1;".repeat(5000);
    let a = file("a3e", "a.min.js", &old);
    let b = file("a3e", "b.txt", "x and x\nno\nx\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "x", false, "y");
    assert_eq!(replace(&mut h), 5003);
    assert!(std::fs::read_to_string(&a).unwrap() == "y=1;".repeat(5000) && read(&b) == "y and y\\nno\\ny\\n");
    click(&mut h, "Undo Replacing");
    assert!(wait(&mut h, |_| std::fs::read_to_string(&a).unwrap() == old && read(&b) == "x and x\\nno\\nx\\n"));
}

// ------------------------------------------------------------------ 4, 5, 11, 12: following a log

/// Read while it grows: every line is there once.
#[test]
fn a4_no_line_twice() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut bad = Vec::new();
    for n in 0..4 {
        let f = file("a4a", &format!("busy{n}.log"), (0..450_000).map(|i| format!("{i:09} first line\n")).collect::<String>());
        let mut h = open(vec![]);
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let (s, p) = (stop.clone(), f.clone());
        let t = std::thread::spawn(move || {
            let mut o = std::fs::OpenOptions::new().append(true).open(&p).unwrap();
            let mut i = 450_000;
            while !s.load(Ordering::Relaxed) {
                o.write_all(format!("{i:09} added line\n").as_bytes()).unwrap();
                i += 1;
                std::thread::sleep(Duration::from_micros(200));
            }
        });
        h.state_mut().open_paths(vec![f.clone()]);
        h.run_steps(2);
        follow(&mut h);
        stop.store(true, Ordering::Relaxed);
        t.join().unwrap();
        caught_up(&mut h, &f);
        let (shown, disk) = (text(&h), std::fs::read_to_string(&f).unwrap());
        if shown != disk {
            let i = shown.lines().zip(disk.lines()).position(|(a, b)| a != b).unwrap_or(0);
            bad.push(format!("{} lines are shown, the file has {}; line {i} is {:?} instead of {:?}", shown.lines().count(), disk.lines().count(), shown.lines().nth(i), disk.lines().nth(i)));
            break;
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// The size of these is always given as 0.
#[test]
fn a4_guard_files_without_a_size() {
    let p = PathBuf::from("/proc/version");
    assert_eq!(std::fs::metadata(&p).unwrap().len(), 0, "test setup");
    let h = open(vec![p.clone()]);
    assert_eq!(text(&h), std::fs::read_to_string(&p).unwrap());
}

/// Follows a log while this is added, stops, types a letter and saves.
/// Returns the file, and whether the window warned of bytes that are no text.
fn followed(folder: &str, start: &[u8], more: &[&[u8]]) -> (String, bool) {
    let f = file(folder, "a.log", start);
    let mut h = open(vec![f.clone()]);
    follow(&mut h);
    for m in more {
        add(&f, m);
        caught_up(&mut h, &f);
    }
    run(&mut h, Cmd::FollowEnd);
    assert!(h.state().doc().follow.is_none(), "test setup");
    typed_and_saved(&mut h, &f)
}
/// The same with a tab that was opened when all of it was there.
fn just_opened(folder: &str, start: &[u8], more: &[&[u8]]) -> (String, bool) {
    let f = file(folder, "b.log", [&[start], more].concat().concat());
    let mut h = open(vec![f.clone()]);
    typed_and_saved(&mut h, &f)
}
fn typed_and_saved(h: &mut H, f: &Path) -> (String, bool) {
    let warned = !labels(h, "Some bytes are not valid").is_empty();
    press(h, C, Key::Home);
    type_str(h, "Z");
    press(h, C, Key::S);
    h.run_steps(2);
    assert!(h.state().asks.is_empty() && read(f).starts_with('Z'), "test setup: not saved: {}", read(f));
    (read(f), warned)
}
fn like_opened(folder: &str, start: &[u8], more: &[&[u8]]) {
    let (a, b) = (followed(folder, start, more), just_opened(folder, start, more));
    assert_eq!(a, b, "(file, warned): after following, a typed Z and saving on the left; the same without following on the right; the log was {}", [&[start], more].concat().concat().escape_ascii());
}
#[test]
fn a5_an_unfinished_line_break_is_kept() {
    like_opened("a5a", b"x\n", &[b"10%\r"]);
}
#[test]
fn a5_half_a_character_is_not_dropped_silently() {
    like_opened("a5b", b"some text\n", &[b"end \xE2\x82"]);
}
#[test]
fn a5_line_endings_of_an_empty_log() {
    like_opened("a5c", b"", &[b"a\r\nb\r\n", b"c\r\n"]);
}
#[test]
fn a5_line_endings_that_change() {
    like_opened("a5d", b"x\n", &[b"a\r\nb\r\n", b"c\r\n"]);
}
/// The program that writes keeps its file open, as they do.
#[test]
fn a5_saving_while_following() {
    let f = file("a5e", "a.log", "one\n");
    let mut h = open(vec![f.clone()]);
    follow(&mut h);
    let mut o = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
    o.write_all(b"two\r").unwrap();
    caught_up(&mut h, &f);
    press(&mut h, C, Key::S);
    h.run_steps(3);
    let after = read(&f);
    o.write_all(b"\nthree\n").unwrap();
    assert_eq!(read(&f), "one\\ntwo\\r\\nthree\\n", "“It cannot be changed meanwhile”, but Ctrl+S made the log {after}, and what the program wrote next never got there");
}
/// The text is right even when nothing was half written.
#[test]
fn a5_saving_while_following_cuts_the_log_off() {
    let f = file("a5f", "a.log", "one\n");
    let mut h = open(vec![f.clone()]);
    follow(&mut h);
    let mut o = std::fs::OpenOptions::new().append(true).open(&f).unwrap();
    press(&mut h, C, Key::S);
    h.run_steps(3);
    o.write_all(b"two\n").unwrap();
    assert_eq!(read(&f), "one\\ntwo\\n", "the log was replaced by another file, and the program writes into one that no longer has a name");
}
fn starts_within(folder: &str, start: &[u8], more: &[u8], want: &str) {
    let f = file(folder, "a.log", start);
    let mut h = open(vec![f.clone()]);
    follow(&mut h);
    add(&f, more);
    caught_up(&mut h, &f);
    assert_eq!(text(&h), want, "following began in the middle of it");
}
#[test]
fn a5_starts_within_a_line_break() {
    starts_within("a5g", b"one\r\ntwo\r", b"\nthree\r\n", "one\ntwo\nthree\n");
}
#[test]
fn a5_starts_within_a_character() {
    starts_within("a5h", b"some text \xC3", b"\xA9 rest\n", "some text é rest\n");
}
/// Not in the report: the Encoding menu works while a log is followed.
#[test]
fn a5_converting_while_following() {
    let f = file("a5i", "a.log", "one\n");
    let mut h = open(vec![f.clone()]);
    follow(&mut h);
    h.state_mut().actions.push(Action::ConvertEncoding(encoding_rs::WINDOWS_1252, false));
    h.run_steps(3);
    add(&f, "café\n".as_bytes());
    caught_up(&mut h, &f);
    assert_eq!(text(&h), "one\ncafé\n", "after Encoding > Convert to windows-1252 new lines are read as that");
}
#[test]
fn a5_guard_a_plain_log() {
    for (folder, start, more) in [("a5j", &b"one\n"[..], &[&b"two \xC3"[..], b"\xA9\nthree\n"][..]), ("a5k", b"one\r\n", &[b"two\r", b"\nthree\r\n"])] {
        let whole = [&[start], more].concat().concat();
        assert_eq!(followed(folder, start, more), (format!("Z{}", whole.escape_ascii()), false));
    }
}
#[test]
fn a5_guard_save_as_makes_a_copy() {
    let f = file("a5l", "a.log", "one\n");
    let mut h = open(vec![f.clone()]);
    follow(&mut h);
    add(&f, b"two\n");
    caught_up(&mut h, &f);
    let copy = f.with_file_name("copy.log");
    let _ = std::fs::remove_file(&copy);
    save_as(&mut h, &copy);
    assert_eq!((read(&f), read(&copy)), ("one\\ntwo\\n".into(), "one\\ntwo\\n".into()));
}

#[test]
fn a11_a_log_that_is_away_for_a_moment() {
    let f = file("a11a", "a.log", "one\n");
    let mut h = open(vec![f.clone()]);
    follow(&mut h);
    std::fs::rename(&f, f.with_file_name("a.log.1")).unwrap();
    // Until the window has noticed, if it shows that at all.
    wait_s(&mut h, 3, |h| h.state().doc().disk_changed.is_some() || h.state().doc().follow.is_none());
    std::fs::write(&f, "fresh\n").unwrap();
    wait_s(&mut h, 4, |h| text(h) == "fresh\n");
    add(&f, b"more\n");
    let ok = wait_s(&mut h, 4, |h| text(h) == "fresh\nmore\n");
    let banner = labels(&h, "you have unsaved changes");
    assert!(ok && h.state().doc().follow.is_some() && banner.is_empty(), "the log was moved away and begun again: shown is {:?}, still followed: {}, and it says {banner:?}", text(&h), h.state().doc().follow.is_some());
}
/// While it is away the tab has the only copy that is easy to find.
#[test]
fn a11_guard_the_text_stays_while_it_is_away() {
    let f = file("a11b", "a.log", "one\n");
    let mut h = open(vec![f.clone()]);
    follow(&mut h);
    std::fs::remove_file(&f).unwrap();
    wait_s(&mut h, 3, |h| h.state().doc().disk_changed.is_some() || h.state().doc().follow.is_none());
    h.run_steps(5);
    assert_eq!(text(&h), "one\n");
}
#[test]
fn a11_guard_a_file_not_followed_keeps_its_text() {
    let f = file("a11c", "a.txt", "mine\n");
    let mut h = open(vec![f.clone()]);
    std::fs::remove_file(&f).unwrap();
    assert!(wait(&mut h, |h| h.state().doc().disk_changed == Some(DiskChange::Deleted)), "test setup");
    std::fs::write(&f, "other\n").unwrap();
    assert!(wait(&mut h, |h| h.state().doc().disk_changed == Some(DiskChange::Modified)), "not said");
    assert_eq!(text(&h), "mine\n");
}

fn log_300(enc: &'static Encoding, bom: bool, folder: &str, up: bool) -> (H, PathBuf) {
    let t: String = (0..300).map(|i| format!("{i} 日本語の記録\n")).collect();
    let f = file(folder, "a.log", fileio::encode(&t, enc, bom, fileio::Eol::Lf).unwrap());
    let mut h = open(vec![f.clone()]);
    assert_eq!(h.state().doc().encoding, enc, "test setup");
    follow(&mut h);
    if up {
        press(&mut h, C, Key::Home);
        h.run_steps(5);
        assert_eq!(h.state().doc().scroll_line, 0, "test setup");
    }
    add(&f, &fileio::encode("300 日本\n", enc, false, fileio::Eol::Lf).unwrap());
    caught_up(&mut h, &f);
    h.run_steps(5);
    assert!(text(&h).ends_with("300 日本\n"), "the new line is not shown");
    (h, f)
}
fn stays(enc: &'static Encoding, bom: bool, folder: &str) {
    let (h, _) = log_300(enc, bom, folder, true);
    let d = h.state().doc();
    assert_eq!((d.scroll_line, d.line_of(d.cursor)), (0, 0), "(first line shown, line of the cursor): scrolled up to read, a new line in a {} log moved the view", enc.name());
}
#[test]
fn a12_utf16_log_keeps_its_place() {
    stays(encoding_rs::UTF_16LE, true, "a12a");
}
#[test]
fn a12_shift_jis_log_keeps_its_place() {
    stays(encoding_rs::SHIFT_JIS, false, "a12b");
}
#[test]
fn a12_guard_at_the_end_it_goes_along() {
    for (enc, bom, folder) in [(encoding_rs::UTF_16LE, true, "a12c"), (encoding_rs::UTF_8, false, "a12d")] {
        let (h, _) = log_300(enc, bom, folder, false);
        assert!(h.state().editor.at_end(h.state().doc()), "{}", enc.name());
    }
    stays(encoding_rs::UTF_8, false, "a12e");
}

// ------------------------------------------------------------------ 6: taking back many

#[test]
fn a6_the_window_lives_while_undoing() {
    let a = file("a6a", "f0000.txt", "red\n");
    let dir = a.parent().unwrap().to_path_buf();
    let all: Vec<PathBuf> = (0..1000).map(|i| dir.join(format!("f{i:04}.txt"))).collect();
    all.iter().for_each(|p| std::fs::write(p, "red\n").unwrap());
    let mut h = open(vec![dir]);
    find(&mut h, "red", false, "blue");
    replace(&mut h);
    h.get_by_label("Undo Replacing").click();
    let (t, mut longest) = (Instant::now(), Duration::ZERO);
    while t.elapsed().as_secs() < 25 && all.iter().any(|p| read(p) != "red\\n") {
        let one = Instant::now();
        h.step();
        longest = longest.max(one.elapsed());
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(all.iter().all(|p| read(p) == "red\\n"), "not all were put back");
    assert!(longest.as_millis() < 700, "taking back 1000 small files, the window stood still for {longest:?}");
}

// ------------------------------------------------------------------ 7: a folder opened through a link

/// `link` leads to the folder `real`, with a.txt in it.
fn linked(folder: &str) -> (PathBuf, PathBuf) {
    let base = file(folder, "x", "").parent().unwrap().to_path_buf();
    let (real, link) = (base.join("real"), base.join("link"));
    std::fs::create_dir_all(&real).unwrap();
    std::fs::write(real.join("a.txt"), "red one\n").unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    (real, link)
}
/// As from the menu of the folder panel.
fn rename(h: &mut H, p: &Path, to: &str) {
    h.state_mut().ask_name(app_files::NameFor::Rename(p.to_path_buf()));
    h.state_mut().name_dialog.as_mut().unwrap().text = to.into();
    h.run_steps(3);
    press(h, N, Key::Enter);
    h.run_steps(3);
    assert!(h.state().name_dialog.is_none(), "test setup: {:?}", h.state().name_dialog.as_ref().unwrap().error);
}
/// Nothing goes to the real trash.
fn no_real_trash(dir: &Path) {
    let bin = dir.join("standin");
    std::fs::create_dir_all(bin.join("t")).unwrap();
    std::fs::write(bin.join("gio"), format!("#!/bin/sh\n[ \"$1 $2\" = 'trash --' ] || exit 1\n/bin/mv \"$3\" '{}'/t/\n", bin.display())).unwrap();
    std::fs::set_permissions(bin.join("gio"), std::fs::Permissions::from_mode(0o755)).unwrap();
    // SAFETY: each test runs in a process of its own.
    unsafe { std::env::set_var("PATH", &bin) };
}
fn names(h: &H) -> Vec<String> {
    h.state().docs.iter().map(|d| d.title()).collect()
}

#[test]
fn a7_rename_through_a_link() {
    let (real, link) = linked("a7a");
    let mut h = open(vec![link.clone(), real.join("a.txt")]);
    type_str(&mut h, "Z");
    rename(&mut h, &link.join("a.txt"), "new.txt");
    let tabs = names(&h);
    press(&mut h, C, Key::S);
    h.run_steps(3);
    let mut there: Vec<_> = std::fs::read_dir(&real).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
    there.sort();
    assert!(there == ["new.txt"] && read(&real.join("new.txt")) == "Zred one\\n", "a.txt was renamed to new.txt in the panel: the tab is called {tabs:?}, and after Ctrl+S the folder has {there:?}");
}
#[test]
fn a7_trash_through_a_link() {
    let (real, link) = linked("a7b");
    no_real_trash(real.parent().unwrap());
    let keep = file("a7b", "keep.txt", "k");
    let mut h = open(vec![link.clone(), real.join("a.txt"), keep]);
    h.state_mut().trash(&link.join("a.txt"));
    h.run_steps(3);
    assert!(!real.join("a.txt").exists(), "test setup");
    assert_eq!(names(&h), ["keep.txt"], "a.txt was moved to the trash, and its tab without changes stays");
}
#[test]
fn a7_search_through_a_link() {
    let (real, link) = linked("a7c");
    let mut h = open(vec![link, real.join("a.txt")]);
    type_str(&mut h, "typed ");
    find(&mut h, "typed", false, "TYPED");
    let n = h.state().find_files.as_ref().unwrap().found.len();
    assert_eq!(n, 1, "the unsaved text of the open tab was not searched");
    replace(&mut h);
    assert_eq!((text(&h).as_str(), read(&real.join("a.txt")).as_str()), ("TYPED red one\n", "red one\\n"));
}
/// Renaming or trashing a link does nothing to the file it leads to.
#[test]
fn a7_guard_a_link_is_not_its_file() {
    let real = file("a7d", "real.txt", "r\n");
    let dir = real.parent().unwrap().to_path_buf();
    no_real_trash(&dir);
    for l in ["l1.txt", "l2.txt"] {
        std::os::unix::fs::symlink(&real, dir.join(l)).unwrap();
    }
    let mut h = open(vec![dir.clone(), real.clone(), file("a7d", "keep.txt", "k")]);
    rename(&mut h, &dir.join("l1.txt"), "l3.txt");
    h.state_mut().trash(&dir.join("l2.txt"));
    h.run_steps(3);
    assert_eq!(names(&h), ["real.txt", "keep.txt"], "only links were renamed and trashed");
    assert_eq!(h.state().docs[0].path.as_ref(), Some(&real));
}
#[test]
fn a7_guard_the_link_to_a_folder() {
    let (real, link) = linked("a7e");
    let mut h = open(vec![link.parent().unwrap().to_path_buf(), real.join("a.txt")]);
    rename(&mut h, &link, "other");
    let p = h.state().doc().path.clone().unwrap();
    assert!(p.exists() && p == real.join("a.txt"), "only the link was renamed, the tab is now {}", p.display());
}

// ------------------------------------------------------------------ 8: an old reading comes late

fn big(word: &str) -> String {
    (0..300_000).map(|i| format!("{i} {word} line of a big file, long enough\n")).collect()
}
/// Another program changed a big file, and it is being read again.
fn reading_again(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "big.txt", big("old"));
    let mut h = open(vec![f.clone()]);
    assert!(wait_s(&mut h, 15, |h| !h.state().doc().pending_load), "test setup");
    std::fs::write(&f, big("their")).unwrap();
    // Read on a thread, and only looked at between two frames.
    let t = Instant::now();
    while !h.state().doc().is_loading() {
        assert!(t.elapsed().as_secs() < 8, "test setup: not read again");
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    (h, f)
}
fn first_line(h: &H) -> String {
    h.state().doc().rope.line(0).to_string()
}
#[test]
fn a8_saved_text_is_not_replaced() {
    let (mut h, f) = reading_again("a8a");
    let i = h.state().active;
    h.state_mut().doc_mut().set_cursor(0, false);
    h.state_mut().doc_mut().type_text("MINE ");
    // What “Replace it” does.
    assert!(h.state_mut().save_doc(i, false, true), "test setup");
    let t = Instant::now();
    while h.state().doc().is_loading() && t.elapsed().as_secs() < 15 {
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    let disk = std::fs::read_to_string(&f).unwrap();
    assert!(first_line(&h).starts_with("MINE 0 old") && disk.starts_with("MINE 0 old"), "just saved: the file begins with {:?}, the tab shows {:?}", &disk[..10], first_line(&h));
}
#[test]
fn a8_no_false_alarm_after_saving() {
    let (mut h, _) = reading_again("a8b");
    let i = h.state().active;
    h.state_mut().doc_mut().set_cursor(0, false);
    h.state_mut().doc_mut().type_text("MINE ");
    assert!(h.state_mut().save_doc(i, false, true), "test setup");
    h.state_mut().doc_mut().type_text("MORE ");
    let t = Instant::now();
    while h.state().doc().is_loading() && t.elapsed().as_secs() < 15 {
        std::thread::sleep(Duration::from_millis(5));
        h.step();
    }
    h.run_steps(2);
    let said = labels(&h, "changed on disk, and you have unsaved");
    assert!(said.is_empty() && first_line(&h).starts_with("MINE MORE 0 old"), "nobody changed the file since it was saved, but: {said:?}, shown {:?}", first_line(&h));
}
#[test]
fn a8_guard_a_later_change_is_read() {
    let (mut h, f) = reading_again("a8c");
    let i = h.state().active;
    h.state_mut().doc_mut().type_text("MINE ");
    assert!(h.state_mut().save_doc(i, false, true), "test setup");
    std::fs::write(&f, big("later")).unwrap();
    assert!(wait_s(&mut h, 15, |h| first_line(h).starts_with("0 later")), "{}", first_line(&h));
}

// ------------------------------------------------------------------ 9: what a match becomes

/// The preview shows the match, and right after it what it becomes.
fn previews(folder: &str, content: &str, q: &str, with: &str, want: &[&str], real: &str) {
    let a = file(folder, "a.txt", content);
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, q, true, with);
    let rows: Vec<String> = painted(&h);
    let missing: Vec<_> = want.iter().filter(|w| !rows.iter().any(|r| r.contains(**w))).collect();
    let first = content.lines().next().unwrap().chars().take(5).collect::<String>();
    let shown: Vec<_> = rows.iter().filter(|r| r.starts_with(&first)).map(|r| r.chars().take(80).collect::<String>()).collect();
    replace(&mut h);
    assert_eq!(std::fs::read_to_string(&a).unwrap(), real, "test setup");
    assert!(missing.is_empty(), "{q:?} becomes {with:?}: the preview does not show {missing:?}, but {shown:?}");
}
#[test]
fn a9_over_a_line_break() {
    previews("a9a", "aa bb\ncc dd\n", r"(\w+)\n(\w+)", "$2-$1", &["cc-bb"], "aa cc-bb dd\n");
}
#[test]
fn a9_optional_part_on_the_next_line() {
    previews("a9b", "foo\nbar x\n", r"foo(?:\nbar)?( \w+)?$", "[$1]", &["[ x]"], "[ x]\n");
}
/// Without any line break: the end of a long line is not in the preview.
#[test]
fn a9_a_long_line() {
    let l = format!("key {} end", "word ".repeat(100));
    previews("a9c", &format!("{l}\n"), r"^(key).*end$", "$1=new", &["key=new"], "key=new\n");
}
#[test]
fn a9_guard_one_line() {
    previews("a9d", "a=1 b=22\n", r"(\w)=(\d+)", "$2:$1", &["1:a", "22:b"], "1:a 22:b\n");
}

// ------------------------------------------------------------------ 10: files that are not UTF-8

fn found_files(h: &H) -> Vec<String> {
    let mut v: Vec<_> = h.state().find_files.as_ref().unwrap().found.iter().flat_map(|f| &f.hits).map(|x| x.text.clone()).collect();
    v.sort();
    v
}
#[test]
fn a10_utf16_without_a_mark() {
    let w: Vec<u8> = "one needle here\n".encode_utf16().flat_map(u16::to_le_bytes).collect();
    let a = file("a10a", "wide.txt", &w);
    let mut h = open(vec![a.parent().unwrap().to_path_buf(), a.clone()]);
    assert_eq!(text(&h), "one needle here\n", "test setup");
    find(&mut h, "needle", false, "pin");
    assert_eq!(found_files(&h), ["one needle here"], "it is in wide.txt, which opens as it should in a tab");
}
#[test]
fn a10_iso_2022_jp() {
    let a = file("a10b", "mail.txt", b"needle \x1b$B$\"\x1b(B needle\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf(), a.clone()]);
    assert_eq!(text(&h), "needle あ needle\n", "test setup");
    find(&mut h, "needle あ", false, "pin");
    assert_eq!(found_files(&h), ["needle あ needle"], "the tab shows this text, searching the folder does not find it");
}
#[test]
fn a10_guard_programs_and_coloured_logs() {
    let a = file("a10c", "log.txt", b"\x1b[31mneedle one\x1b[0m\n");
    file("a10c", "program", b"\x7fELF\x02\x01\0\0\0\0\0\0needle\0\0\0\x03\0\0");
    file("a10c", "bom.txt", b"\xEF\xBB\xBFneedle two\n");
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "needle", false, "pin");
    let found = found_files(&h);
    assert!(found.len() == 2 && found.iter().any(|f| f == "needle two"), "{found:?}");
}

// ------------------------------------------------------------------ 13: putting back what cannot be written now

#[test]
fn a13_try_again() {
    let (a, b) = (file("a13a", "a.txt", "red a\n"), file("a13a", "b.txt", "red b\n"));
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "red", false, "blue");
    replace(&mut h);
    std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o444)).unwrap();
    click(&mut h, "Undo Replacing");
    assert!(wait(&mut h, |h| read(&b) == "red b\\n" && has(h, "1 left alone")), "test setup: b.txt {}", read(&b));
    std::fs::set_permissions(&a, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(has(&h, "Undo Replacing"), "a.txt could not be written at that moment; now it can, but there is no button any more, and it stays {}", read(&a));
    click(&mut h, "Undo Replacing");
    assert!(wait(&mut h, |_| read(&a) == "red a\\n" && read(&b) == "red b\\n"), "a.txt {} b.txt {}", read(&a), read(&b));
}
#[test]
fn a13_guard_changed_since_is_left_alone() {
    let (a, b) = (file("a13b", "a.txt", "red a\n"), file("a13b", "b.txt", "red b\n"));
    let mut h = open(vec![a.parent().unwrap().to_path_buf()]);
    find(&mut h, "red", false, "blue");
    replace(&mut h);
    std::fs::write(&a, "somebody went on\n").unwrap();
    for _ in 0..2 {
        if has(&h, "Undo Replacing") {
            click(&mut h, "Undo Replacing");
        }
        assert!(wait(&mut h, |_| read(&b) == "red b\\n"), "{}", read(&b));
        h.run_steps(5);
    }
    assert_eq!(read(&a), "somebody went on\\n");
}

// ------------------------------------------------------------------ 14, 15: from the terminal

/// `cat FILE | shirusu -`, then Save As.
fn piped_and_saved(folder: &str, bytes: &[u8]) -> String {
    let mut h = open(vec![]);
    let p = dirs::runtime_dir().unwrap().join(format!("shirusu-piped-{folder}"));
    std::fs::write(&p, bytes).unwrap();
    h.state_mut().take_request(cli::Request { files: vec![cli::Open { path: p, place: None, piped: true }], wait: None });
    h.run_steps(3);
    let to = file(folder, "x", "").with_file_name("saved.txt");
    save_as(&mut h, &to);
    read(&to)
}
#[test]
fn a14_piped_utf16_keeps_its_mark() {
    let b = fileio::encode("héllo\nx\n", encoding_rs::UTF_16LE, true, fileio::Eol::CrLf).unwrap();
    assert_eq!(piped_and_saved("a14a", &b), b.escape_ascii().to_string(), "piped in and saved without a change: the mark at the start is gone");
}
#[test]
fn a14_piped_utf8_keeps_its_mark() {
    let b = b"\xEF\xBB\xBFbom\r\nx\r\n";
    assert_eq!(piped_and_saved("a14b", b), b.escape_ascii().to_string(), "piped in and saved without a change");
}
#[test]
fn a14_guard_no_mark_is_added() {
    for (i, b) in [&b"plain\n"[..], "é\r\nx\r\n".as_bytes(), LATIN].into_iter().enumerate() {
        assert_eq!(piped_and_saved(&format!("a14c{i}"), b), b.escape_ascii().to_string());
    }
}

/// `shirusu --wait FILE`, with this window open. What the program is told, once it is.
fn waits(h: &mut H, f: &Path) -> std::thread::JoinHandle<bool> {
    let sock = file("a15", "x", "").with_file_name("sock");
    let _ = std::fs::remove_file(&sock);
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let f = f.to_path_buf();
    let t = std::thread::spawn(move || matches!(cli::send(&sock, &[cli::Open { path: f, place: None, piped: false }], true), cli::Sent::Closed(true)));
    let r = cli::receive(l.accept().unwrap().0).unwrap();
    h.state_mut().take_request(r);
    h.run_steps(5);
    t
}
#[test]
fn a15_wait_for_a_file_that_cannot_be_read() {
    let f = file("a15a", "secret.txt", "x");
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0)).unwrap();
    let mut h = open(vec![]);
    let t = waits(&mut h, &f);
    assert!(!labels(&h, "Could not open").is_empty(), "test setup");
    // A window may also keep it waiting until the user has seen why.
    wait_s(&mut h, 2, |_| t.is_finished());
    assert!(!t.is_finished() || !t.join().unwrap(), "the file was never opened, but `shirusu --wait` is told that it was edited and closed (exit code 0)");
}
#[test]
fn a15_guard_a_new_file_is_waited_for() {
    let f = file("a15b", "x", "").with_file_name("NEW_MSG");
    let mut h = open(vec![file("a15b", "other.txt", "o")]);
    let t = waits(&mut h, &f);
    assert!(!t.is_finished() && h.state().waiting.len() == 1);
    type_str(&mut h, "text");
    h.state_mut().actions.push(Action::SaveClose);
    h.run_steps(5);
    assert!(t.join().unwrap() && read(&f) == "text");
}
