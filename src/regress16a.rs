//! Proofs for round 16, letter a, driven through the real window (headless).
//! Every test asserts the CORRECT behaviour, so it fails while the bug is there;
//! the ones with `guard` in their name must pass before and after a fix.
//! The numbers are those of a private list of bugs; ax are found while proving. Run each in
//! its own process: they share one session folder per process.
use super::regress2::{C, H, file, open, run};
use super::ui_tests::{press, text, type_str};
use super::*;
use crate::document::Caret;
use egui_kittest::kittest::Queryable;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

// ------------------------------------------------------------------ helpers

/// Until it is so, or for as many seconds.
fn wait_s(h: &mut H, most: u64, done: impl Fn(&H) -> bool) -> bool {
    let t = Instant::now();
    while !done(h) && t.elapsed().as_secs() < most {
        std::thread::sleep(Duration::from_millis(5));
        h.run_steps(1);
    }
    done(h)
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
fn sees(h: &H, s: &str) -> bool {
    painted(h).iter().any(|t| t.contains(s))
}
fn said(h: &H) -> String {
    h.state().toast.as_ref().map(|t| t.0.clone()).unwrap_or_default()
}
fn mode(p: &Path, m: u32) {
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(m)).unwrap();
}
/// What the Save As window answers.
fn save_as(h: &mut H, p: &Path) {
    let id = h.state().doc().id;
    h.state_mut().dialog_tx.send(DialogResult::SaveAs { doc: id, path: Some(p.to_path_buf()), then_close: false }).unwrap();
    h.run_steps(4);
}
/// A file with an .editorconfig beside it.
fn ruled(folder: &str, name: &str, content: impl AsRef<[u8]>, rules: &str) -> PathBuf {
    let f = file(folder, name, content);
    std::fs::write(f.with_file_name(".editorconfig"), format!("root=true\n[*]\n{rules}")).unwrap();
    f
}
const TRIM: &str = "trim_trailing_whitespace=true\n";
const BOTH: &str = "trim_trailing_whitespace=true\ninsert_final_newline=true\n";
const TWO: &str = "indent_style=space\nindent_size=2\n";
const TABS: &str = "root=true\n[*]\nindent_style=tab\n";

fn cursors(h: &mut H, at: &[(usize, usize)]) {
    h.state_mut().doc_mut().set_carets(at.iter().map(|&(a, c)| Caret { anchor: a, cursor: c, goal: None }).collect(), 0);
    h.run_steps(1);
}
fn places(h: &H) -> Vec<(usize, usize)> {
    h.state().doc().carets().0.iter().map(|c| (c.anchor, c.cursor)).collect()
}
/// The button of the window. Says whether the window closes now.
fn close_button(h: &mut H) -> bool {
    h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
    h.run_steps(1);
    h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.clear();
    !did(h, |c| matches!(c, egui::ViewportCommand::CancelClose))
}
fn did(h: &H, f: fn(&egui::ViewportCommand) -> bool) -> bool {
    h.output().viewport_output.values().any(|v| v.commands.iter().any(f))
}

fn restarted(mut h: H) -> H {
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    open(vec![])
}
fn tabs(h: &H) -> Vec<(String, String)> {
    h.state().docs.iter().map(|d| (d.title(), d.rope.to_string())).collect()
}
fn waits(h: &mut H, p: &Path) -> std::thread::JoinHandle<bool> {
    let sock = file("sock", "x", "").with_file_name("s");
    let _ = std::fs::remove_file(&sock);
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let p = p.to_path_buf();
    let t = std::thread::spawn(move || matches!(cli::send(&sock, &[cli::Open { path: p, place: None, piped: false }], true), cli::Sent::Closed(true)));
    let r = cli::receive(l.accept().unwrap().0).unwrap();
    h.state_mut().take_request(r);
    h.run_steps(4);
    t
}
fn add(p: &Path, b: &[u8]) {
    std::fs::OpenOptions::new().append(true).open(p).unwrap().write_all(b).unwrap();
}
/// `shirusu FILE` in a terminal, with this window open.
fn comes_in(h: &mut H, p: &Path) {
    h.state_mut().take_request(cli::Request { files: vec![cli::Open { path: p.to_path_buf(), place: None, piped: false }], wait: None });
    h.run_steps(4);
}
fn tab(h: &H, name: &str) -> String {
    h.state().docs.iter().find(|d| d.title() == name).map_or("(closed)".into(), |d| d.rope.to_string())
}
fn state_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("XDG_STATE_HOME").unwrap()).join("shirusu")
}
fn panel(h: &mut H, q: &str, regex: bool, with: &str) {
    h.state_mut().open_find_files(app_files::Where::Folder);
    let f = h.state_mut().find_files.as_mut().unwrap();
    (f.query.text, f.query.regex, f.with, f.replacing) = (q.into(), regex, with.into(), true);
    h.state_mut().start_search();
    assert!(wait_s(h, 20, |h| h.state().find_files.as_ref().unwrap().done.is_some()), "test setup: the search did not end");
    h.run_steps(3);
}
fn note(h: &H) -> String {
    h.state().find_files.as_ref().and_then(|f| f.note.clone()).unwrap_or_default()
}
fn replace_files(h: &mut H, q: &str, regex: bool, with: &str) {
    panel(h, q, regex, with);
    click(h, "Replace All…");
    click(h, "Replace");
    assert!(wait_s(h, 30, |h| note(h).ends_with(" replaced")), "test setup: not replaced");
    h.run_steps(3);
}
/// On the screen, whatever the case.
fn reads(h: &H, s: &str) -> bool {
    painted(h).iter().any(|t| t.to_lowercase().contains(s))
}
/// What is on the screen in whole sentences.
fn sentences(h: &H) -> Vec<String> {
    painted(h).into_iter().filter(|t| t.len() > 25).collect()
}
fn dirty(h: &H) -> bool {
    h.state().doc().is_dirty()
}
/// Long enough for a change on disk to be noticed, twice over.
fn noticed(h: &mut H) {
    wait_s(h, 3, |_| false);
}
/// Closing the tab asks whether to save.
fn close_asks(h: &mut H) -> bool {
    let i = h.state().active;
    h.state_mut().request_close(i);
    h.run_steps(4);
    h.state().confirm_close.is_some()
}
const UNSAVED: &str = "you have unsaved changes";
fn sh(c: String) {
    assert!(std::process::Command::new("sh").arg("-c").arg(&c).status().unwrap().success(), "test setup: {c}");
}
/// Ways to write a file without changing what is in it.
const SAME: [&str; 3] = ["touch F", "cp -p F F.x && mv F.x F", "cat F > F.x; sleep 0.02; cat F.x > F"];
fn again(f: &Path, how: &str) {
    let was = fileio::stamp(f);
    sh(how.replace('F', &f.display().to_string()));
    assert!(was != fileio::stamp(f), "test setup: “{how}” left the same stamp");
}
/// The watcher saw it now.
fn poke(h: &mut H, p: &Path) {
    h.state().watcher.poke(p);
    h.run_steps(2);
}
fn front(h: &mut H, name: &str) {
    let i = h.state().docs.iter().position(|d| d.title() == name).expect("test setup: no such tab");
    h.state_mut().active = i;
    h.run_steps(2);
}
/// In place of the file at once, as programs do that save carefully.
fn put(f: &Path, b: &[u8]) {
    let n = f.with_file_name(".n");
    let _ = std::fs::remove_file(&n);
    std::fs::write(&n, b).unwrap();
    std::fs::rename(&n, f).unwrap();
}
/// The window is gone without a word, as when it is killed.
fn killed(h: H) -> H {
    drop(h);
    open(vec![])
}
fn asked(h: &H) -> bool {
    !h.state().asks.is_empty()
}


// ------------------------------------------------------------------ the findings

fn all_read(h: &mut H) {
    assert!(wait_s(h, 60, |h| h.state().docs.iter().all(|d| !d.is_loading())), "test setup: still reading");
    h.run_steps(2);
}
const QUESTION: &str = "Another program changed this file after you opened it.";
/// Typed, changed by another program, and Ctrl+S asks what to do.
fn asked_about_two(folder: &str, first: &[u8], typed: &str) -> (H, PathBuf) {
    let f = file(folder, "a.txt", first);
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, typed);
    put(&f, b"two\n");
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert!(sees(&h, QUESTION), "test setup: no question");
    (h, f)
}
/// The version that comes while the question is open was never agreed to.
#[test]
fn a1_newer_version_while_asked() {
    let (mut h, f) = asked_about_two("a1", b"one\n", "Q");
    put(&f, b"three, much work\n");
    noticed(&mut h);
    click(&mut h, "Replace it");
    h.run_steps(3);
    assert_eq!(read(&f), "three, much work\\n", "“Replace it” was about the version “two”; the one written since is gone without a word");
    assert!(sees(&h, QUESTION), "not saved, and nothing asks about the newer version");
    // Asked about that one now, and it can be answered.
    click(&mut h, "Replace it");
    h.run_steps(3);
    assert_eq!((read(&f), asked(&h), dirty(&h)), ("Qone\\n".into(), false, false));
}
/// The same before the watcher saw it.
#[test]
fn a1_newer_version_not_noticed_yet() {
    let (mut h, f) = asked_about_two("a1n", b"one\n", "Q");
    put(&f, b"three, much work\n");
    click(&mut h, "Replace it");
    h.run_steps(3);
    assert_eq!(read(&f), "three, much work\\n", "“Replace it” was about the version “two”");
}
/// The next question, about letters the encoding has not, takes as long.
#[test]
fn a1_newer_version_while_asked_for_utf8() {
    let (mut h, f) = asked_about_two("a1u", &encoding_rs::WINDOWS_1252.encode("Größe für später: naïve Straße\n").0, "☂");
    click(&mut h, "Replace it");
    h.run_steps(3);
    assert!(has(&h, "Save as UTF-8"), "test setup: {:?}", h.state().asks);
    put(&f, b"three, much work\n");
    noticed(&mut h);
    click(&mut h, "Save as UTF-8");
    h.run_steps(3);
    assert_eq!(read(&f), "three, much work\\n", "agreed to replace “two”, and then to UTF-8; the version written since is gone without a word");
}
#[test]
fn a1_guard_replace_it() {
    let (mut h, f) = asked_about_two("a1g", b"one\n", "Q");
    noticed(&mut h);
    click(&mut h, "Replace it");
    h.run_steps(3);
    assert_eq!((read(&f), asked(&h), dirty(&h)), ("Qone\\n".into(), false, false), "one answer is enough when nothing else happened");
}
/// Closing the tab: Save, Replace it, and it is closed.
#[test]
fn a1_guard_replace_it_and_close() {
    let f = file("a1c", "a.txt", "one\n");
    let mut h = open(vec![f.clone(), file("a1c", "b.txt", "b\n")]);
    front(&mut h, "a.txt");
    type_str(&mut h, "Q");
    put(&f, b"two\n");
    assert!(close_asks(&mut h));
    click(&mut h, "Save");
    h.run_steps(3);
    click(&mut h, "Replace it");
    h.run_steps(3);
    assert_eq!((read(&f), tab(&h, "a.txt")), ("Qone\\n".into(), "(closed)".into()));
}
/// The Save As window has asked itself.
#[test]
fn a1_guard_save_as_over_another_file() {
    let f = file("a1s", "a.txt", "one\n");
    let g = file("a1s", "b.txt", "other\n");
    let mut h = open(vec![f]);
    type_str(&mut h, "Q");
    save_as(&mut h, &g);
    h.run_steps(3);
    assert_eq!((read(&g), asked(&h)), ("Qone\\n".into(), false));
}

/// The session cannot be written, the backups can. Then all is well again.
fn session_only_fails(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "a.txt", "one\n");
    let mut h = open(vec![f.clone()]);
    assert!(h.state_mut().save_session(), "test setup");
    mode(&state_dir(), 0o500);
    type_str(&mut h, "typed ");
    h.event(egui::Event::WindowFocused(false));
    let failed = wait_s(&mut h, 20, |h| h.state().backup_failed);
    h.run_steps(2);
    let seen = sees(&h, "cannot be backed up now");
    mode(&state_dir(), 0o700);
    assert!(failed && seen, "test setup: failed {failed}, banner {seen}");
    (h, f)
}
#[test]
fn a2_banner_goes_when_it_works_again() {
    let (mut h, _) = session_only_fails("a2");
    let gone = wait_s(&mut h, 25, |h| !sees(h, "cannot be backed up now"));
    assert!(gone, "the folder can be written again for 25 s, and the banner still says: {:?}", sentences(&h));
}
#[test]
fn a2_killed_after_it_works_again() {
    let (mut h, f) = session_only_fails("a2k");
    wait_s(&mut h, 25, |h| !h.state().backup_failed);
    let mut h = killed(h);
    all_read(&mut h);
    let d = h.state().docs.iter().find(|d| d.path.as_ref() == Some(&f)).map(|d| d.rope.to_string());
    assert_eq!(d.as_deref(), Some("typed one\n"), "killed 25 s after the folder could be written again; all tabs: {:?}", tabs(&h));
}
/// A window that nobody touches is only drawn when it asked for that.
#[test]
fn a2_guard_wakes_up_by_itself() {
    let (mut h, _) = session_only_fails("a2w");
    h.run_steps(30);
    let next = h.output().viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    assert!(next <= Duration::from_secs(8), "nothing is tried again, as the window is drawn again only in {next:?}");
}
/// While it does not work: not at every frame, and said once.
#[test]
fn a2_guard_not_all_the_time() {
    let f = file("a2g", "a.txt", "one\n");
    let mut h = open(vec![f]);
    assert!(h.state_mut().save_session(), "test setup");
    mode(&state_dir(), 0o500);
    type_str(&mut h, "typed ");
    h.state_mut().save_session();
    let (mut tries, mut last) = (0, h.state().last_backup);
    wait_s(&mut h, 10, |_| false);
    let t = Instant::now();
    while t.elapsed().as_secs() < 10 {
        h.run_steps(1);
        if h.state().last_backup != last {
            (tries, last) = (tries + 1, h.state().last_backup);
        }
    }
    mode(&state_dir(), 0o700);
    assert!(tries <= 3, "{tries} attempts in 10 s");
}

const MIXED: &[u8] = b"one\r\ntwo\nthree\n";
fn mixed_then(folder: &str, then: &[u8]) -> H {
    let f = file(folder, "a.txt", MIXED);
    let mut h = open(vec![f.clone()]);
    assert!(sees(&h, "(mixed)"), "test setup: {:?}", painted(&h));
    put(&f, then);
    poke(&mut h, &f);
    h.run_steps(3);
    assert!(!dirty(&h) && !sees(&h, UNSAVED), "test setup");
    h
}
#[test]
fn a3_line_ends_put_right_outside() {
    let mut h = mixed_then("a3", b"one\ntwo\nthree\n");
    assert!(!sees(&h, "(mixed)"), "all line ends of the file are LF now; the status bar says {:?}", painted(&h).iter().find(|t| t.contains("mixed")));
    run(&mut h, Cmd::EolLf);
    assert!(!dirty(&h), "the file has LF only; choosing LF makes it unsaved");
}
/// The note about broken bytes stays in the same way.
#[test]
fn a3_broken_bytes_put_right_outside() {
    let f = file("a3b", "a.txt", b"one two three four \xff five six\n");
    let mut h = open(vec![f.clone()]);
    if !h.state().doc().decode_errors {
        run(&mut h, Cmd::SelectAll);
        h.state_mut().actions.push(Action::ReopenWithEncoding(encoding_rs::UTF_8));
        h.run_steps(3);
    }
    assert!(sees(&h, "Some bytes are not valid"), "test setup: {}", h.state().doc().encoding.name());
    put(&f, "one two three four \u{fffd} five six\n".as_bytes());
    poke(&mut h, &f);
    h.run_steps(3);
    assert!(!sees(&h, "Some bytes are not valid"), "all bytes of the file are valid now, and the banner stays");
}
#[test]
fn a3_guard_still_mixed() {
    let h = mixed_then("a3g", MIXED);
    assert!(sees(&h, "(mixed)"));
    // Other line ends, still mixed.
    let h2 = mixed_then("a3h", b"one\ntwo\r\nthree\n");
    assert!(sees(&h2, "(mixed)"));
}

const OLD_LOG: &str = "Größe für später: naïve Straße\nzweite Zeile über größere Dinge\n";
/// A log in the old encoding that was begun anew, with plain ASCII so far.
fn plain_log(folder: &str) -> (H, PathBuf) {
    let f = file(folder, "a.log", encoding_rs::WINDOWS_1252.encode(OLD_LOG).0);
    let mut h = open(vec![f.clone()]);
    assert_eq!(text(&h), OLD_LOG, "test setup");
    put(&f, b"plain line\n");
    poke(&mut h, &f);
    h.run_steps(2);
    run(&mut h, Cmd::FollowEnd);
    assert!(text(&h) == "plain line\n" && h.state().doc().follow.is_some(), "test setup");
    (h, f)
}
#[test]
fn a4_new_log_in_utf8() {
    let (mut h, f) = plain_log("a4");
    add(&f, "Größe: naïve café 5 €\n".as_bytes());
    poke(&mut h, &f);
    assert_eq!(text(&h), "plain line\nGröße: naïve café 5 €\n", "all of the file is UTF-8");
}
/// Letter by letter, as it may be written.
#[test]
fn a4_new_log_in_utf8_in_pieces() {
    let (mut h, f) = plain_log("a4p");
    for b in "Größe: naïve café 5 €\nzweite Zeile: ß\n".as_bytes().chunks(3) {
        add(&f, b);
        poke(&mut h, &f);
    }
    assert_eq!(text(&h), "plain line\nGröße: naïve café 5 €\nzweite Zeile: ß\n", "all of the file is UTF-8");
}
#[test]
fn a4_guard_new_log_in_the_old_encoding() {
    let (mut h, f) = plain_log("a4g");
    let old = |t: &str| encoding_rs::WINDOWS_1252.encode(t).0.into_owned();
    add(&f, b"another plain line\n");
    poke(&mut h, &f);
    add(&f, &old("Größe: naïve Straße\n"));
    poke(&mut h, &f);
    add(&f, &old("später für Müller\n"));
    poke(&mut h, &f);
    assert_eq!(text(&h), "plain line\nanother plain line\nGröße: naïve Straße\nspäter für Müller\n");
    assert!(h.state().doc().follow.is_some());
}

/// Typed and saved in an old encoding, then converted with iconv.
fn converted(folder: &str, closed: bool) -> (String, Vec<String>) {
    let t = "Привет мир\n";
    let f = file(folder, "a.txt", encoding_rs::WINDOWS_1251.encode(t).0);
    let mut h = open(vec![f.clone()]);
    assert_eq!(text(&h), t, "test setup");
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    h.run_steps(2);
    assert_eq!(std::fs::read(&f).unwrap(), encoding_rs::WINDOWS_1251.encode(&format!("x{t}")).0.into_owned(), "test setup");
    if closed {
        eframe::App::on_exit(h.state_mut(), None);
        drop(h);
        put(&f, format!("x{t}").as_bytes());
        h = open(vec![]);
        all_read(&mut h);
    } else {
        put(&f, format!("x{t}").as_bytes());
        poke(&mut h, &f);
        h.run_steps(2);
    }
    (text(&h), sentences(&h))
}
#[test]
fn a5_converted_to_utf8_outside() {
    let (t, says) = converted("a5", false);
    assert_eq!(t, "xПривет мир\n", "nobody chose an encoding, and the file is UTF-8 now; the window says {says:?}");
}
#[test]
fn a5_converted_while_closed() {
    let (t, says) = converted("a5c", true);
    assert_eq!(t, "xПривет мир\n", "nobody chose an encoding, and the file is UTF-8 now; the window says {says:?}");
}
/// Chosen by hand it stays, whatever another program writes.
#[test]
fn a5_guard_chosen_by_hand() {
    let f = file("a5g", "a.txt", "é\n");
    let mut h = open(vec![f.clone()]);
    h.state_mut().actions.push(Action::ReopenWithEncoding(encoding_rs::WINDOWS_1252));
    h.run_steps(3);
    assert_eq!(text(&h), "Ã©\n", "test setup");
    put(&f, "éé\n".as_bytes());
    poke(&mut h, &f);
    assert_eq!(text(&h), "Ã©Ã©\n");
    let mut h = restarted(h);
    all_read(&mut h);
    assert_eq!(text(&h), "Ã©Ã©\n");
}
/// What the lock is for: reloaded with the same bytes and with more of them.
#[test]
fn a5_guard_short_text_stays() {
    let t = "Привет мир\n";
    let enc = |t: &str| encoding_rs::WINDOWS_1251.encode(t).0.into_owned();
    let f = file("a5h", "a.txt", enc(t));
    let mut h = open(vec![f.clone()]);
    type_str(&mut h, "x");
    press(&mut h, C, Key::S);
    h.run_steps(2);
    let mut h = restarted(h);
    all_read(&mut h);
    assert_eq!(text(&h), format!("x{t}"));
    put(&f, &enc(&format!("x{t}ещё\n")));
    poke(&mut h, &f);
    assert_eq!(text(&h), format!("x{t}ещё\n"));
}

// ------------------------------------------------------------------ from the published version, and back

/// A tab as either version shows it.
#[derive(Clone, Debug, serde::Deserialize)]
struct Shown {
    #[serde(deserialize_with = "bytes")]
    path: Option<Vec<u8>>,
    name: String,
    text: String,
    dirty: bool,
    says: String,
    encoding: String,
    bom: bool,
    eol: String,
    language: Option<String>,
    locked: bool,
    cursor: usize,
    read_only: bool,
    error: Option<String>,
}
#[derive(Clone, Debug, serde::Deserialize)]
struct Window {
    tabs: Vec<Shown>,
    active: usize,
    recent: Vec<serde_json::Value>,
    counter: usize,
    settings: serde_json::Value,
    toast: String,
    primary: bool,
}
fn bytes<'a, D: serde::Deserializer<'a>>(d: D) -> Result<Option<Vec<u8>>, D::Error> {
    use serde::Deserialize;
    #[derive(serde::Deserialize)]
    #[serde(untagged)]
    enum P {
        T(String),
        B(Vec<u8>),
    }
    Ok(Option::<P>::deserialize(d)?.map(|p| match p {
        P::T(t) => t.into_bytes(),
        P::B(b) => b,
    }))
}
fn path_json(p: &Path) -> serde_json::Value {
    use std::os::unix::ffi::OsStrExt;
    p.to_str().map_or_else(|| serde_json::json!(p.as_os_str().as_bytes()), |s| serde_json::json!(s))
}
type Steps = Vec<serde_json::Value>;
macro_rules! step {
    ($($x:expr),*) => { serde_json::json!([$($x),*]) };
}
/// The test program of the published version, with a player of scripts in it.
fn old_program() -> Option<PathBuf> {
    let p = std::env::var_os("SHIRUSU_OLD_TEST").map(PathBuf::from).filter(|p| p.is_file());
    if p.is_none() {
        println!("SKIPPED: SHIRUSU_OLD_TEST does not name the test program of the first version");
    }
    p
}
struct Old {
    child: std::process::Child,
    out: PathBuf,
    log: PathBuf,
}
impl Old {
    fn start(steps: &Steps) -> Old {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = file("old", "x", "").parent().unwrap().to_path_buf();
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (script, out, log) = (d.join(format!("{n}.in")), d.join(format!("{n}.out")), d.join(format!("{n}.log")));
        std::fs::write(&script, serde_json::to_vec(steps).unwrap()).unwrap();
        let tmp = std::env::temp_dir();
        for v in ["XDG_CONFIG_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"] {
            let p = PathBuf::from(std::env::var_os(v).unwrap());
            assert!(p.starts_with(&tmp) && p.starts_with(tmp.join(format!("shirusu-ui-test-{}", std::process::id()))), "test setup: {v} is not a temporary folder");
        }
        let f = std::fs::File::create(&log).unwrap();
        let child = std::process::Command::new(old_program().unwrap())
            .args(["--exact", "app::old_driver::old_driver", "--nocapture"])
            .env("HOME", d.join("home"))
            .env("OLD_SCRIPT", &script)
            .env("OLD_OUT", &out)
            .stdout(f.try_clone().unwrap())
            .stderr(f)
            .spawn()
            .unwrap();
        Old { child, out, log }
    }
    fn end(mut self) -> Vec<Window> {
        let t = Instant::now();
        while self.child.try_wait().unwrap().is_none() {
            if t.elapsed().as_secs() > 120 {
                let _ = self.child.kill();
                panic!("test setup: the old version hangs: {}", std::fs::read_to_string(&self.log).unwrap());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let log = std::fs::read_to_string(&self.log).unwrap();
        assert!(log.contains("OLD VERSION DONE"), "test setup: the old version stopped: {log}");
        let b = std::fs::read(&self.out).unwrap();
        serde_json::from_slice(&b).unwrap()
    }
}
fn old(steps: Steps) -> Vec<Window> {
    Old::start(&steps).end()
}
/// All tabs of this version, each looked at.
fn window(h: &mut H) -> Window {
    let toast = said(h);
    let was = h.state().active;
    let mut tabs = Vec::new();
    for i in 0..h.state().docs.len() {
        h.state_mut().active = i;
        h.run_steps(2);
        all_read(h);
        let d = &h.state().docs[i];
        use std::os::unix::ffi::OsStrExt;
        tabs.push(Shown {
            path: d.path.as_ref().map(|p| p.as_os_str().as_bytes().to_vec()),
            name: d.untitled_name.clone(),
            text: d.rope.to_string(),
            dirty: d.is_dirty(),
            says: match d.disk_changed { Some(DiskChange::Modified) => "asks", Some(DiskChange::Deleted) => "gone", None => "" }.into(),
            encoding: d.encoding.name().into(),
            bom: d.bom,
            eol: d.eol.as_str().into(),
            language: d.hl.syntax.clone(),
            locked: d.syntax_locked,
            cursor: d.cursor,
            read_only: d.read_only,
            error: d.load_error.clone(),
        });
    }
    h.state_mut().active = was;
    h.run_steps(2);
    let s = h.state();
    Window { tabs, active: was, recent: s.recent.iter().map(|p| path_json(p)).collect(), counter: s.untitled_counter, settings: serde_json::from_str(&s.settings.to_json()).unwrap(), toast, primary: s.store.primary }
}
fn cut(t: &str) -> String {
    let n = t.chars().count();
    if n > 60 { format!("{}… ({n} letters)", t.chars().take(60).collect::<String>()) } else { t.into() }
}
fn title(s: &Shown) -> String {
    s.path.as_ref().map_or(s.name.clone(), |p| { let p = String::from_utf8_lossy(p).into_owned(); p.rsplit('/').take(2).collect::<Vec<_>>().join(" in ") })
}
/// Saving would write what is in the file already.
fn is_the_file(s: &Shown) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let eol = match s.eol.as_str() { "\n" => fileio::Eol::Lf, "\r" => fileio::Eol::Cr, _ => fileio::Eol::CrLf };
    let e = encoding_rs::Encoding::for_label(s.encoding.as_bytes()).unwrap();
    s.path.as_ref().and_then(|p| std::fs::read(std::ffi::OsStr::from_bytes(p)).ok()).is_some_and(|b| fileio::encode(&s.text, e, s.bom, eol).is_ok_and(|x| x == b))
}
/// Unsaved text of `before` that `after` has not, or not as unsaved in the same tab.
fn missing(before: &Window, after: &Window) -> Vec<String> {
    before.tabs.iter().filter(|b| b.dirty && !(b.path.is_none() && b.text.is_empty())).filter_map(|b| {
        let same: Vec<_> = after.tabs.iter().filter(|a| a.path == b.path && (a.path.is_some() || a.name == b.name)).collect();
        if same.iter().any(|a| a.text == b.text && (a.dirty || a.encoding == b.encoding && is_the_file(a))) {
            return None;
        }
        Some(format!("{}: {:?} is now {:?}", title(b), cut(&b.text), same.iter().map(|a| (cut(&a.text), a.dirty, &a.says)).collect::<Vec<_>>()))
    }).collect()
}
/// Everything else about the tabs that is not as it was.
fn differences(before: &Window, after: &Window) -> Vec<String> {
    let mut out = Vec::new();
    for b in &before.tabs {
        let Some(a) = after.tabs.iter().find(|a| a.path == b.path && (a.path.is_some() || a.name == b.name)) else {
            out.push(format!("{}: no such tab", title(b)));
            continue;
        };
        let f = |s: &Shown| (cut(&s.text), s.dirty, s.says.clone(), s.encoding.clone(), s.bom, s.eol.clone(), s.locked.then(|| s.language.clone()), s.cursor, s.read_only, s.error.clone());
        if f(a) != f(b) {
            out.push(format!("{}:\n    was {:?}\n    is  {:?}", title(b), f(b), f(a)));
        }
    }
    let names = |w: &Window| w.tabs.iter().map(title).collect::<Vec<_>>();
    if names(before) != names(after) {
        out.push(format!("order of the tabs, {} and {}", before.tabs.len(), after.tabs.len()));
    }
    if (before.active, before.counter) != (after.active, after.counter) {
        out.push(format!("active and counter {:?} {:?}", (before.active, before.counter), (after.active, after.counter)));
    }
    if before.recent != after.recent {
        out.push(format!("recent files {:?}\n  {:?}", before.recent, after.recent));
    }
    out
}
fn contents() -> Vec<(&'static str, Vec<u8>)> {
    let w = |e: &'static encoding_rs::Encoding, t: &str| e.encode(t).0.into_owned();
    vec![
        ("lf", b"one\ntwo\n".to_vec()),
        ("crlf", b"one\r\ntwo\r\n".to_vec()),
        ("cr", b"one\rtwo\r".to_vec()),
        ("mixed", MIXED.to_vec()),
        ("empty", vec![]),
        ("icons", "icon \u{f015} caf\u{e9} 🦀\n".into()),
        ("bom", b"\xef\xbb\xbfone\r\ntwo\r\n".to_vec()),
        ("utf16le", fileio::encode("héllo\nwörld\n", encoding_rs::UTF_16LE, true, fileio::Eol::CrLf).unwrap()),
        ("utf16be", fileio::encode("héllo\nwörld\n", encoding_rs::UTF_16BE, false, fileio::Eol::Lf).unwrap()),
        ("1252", w(encoding_rs::WINDOWS_1252, "Der Größe nach: café, naïve Straße\r\nzweite Zeile für später\r\n")),
        ("accent", b"Un caf\xe9".to_vec()),
        ("1251", w(encoding_rs::WINDOWS_1251, "Привет, как дела? Это проверка\n")),
        ("sjis", w(encoding_rs::SHIFT_JIS, "これは日本語のテキストです。\n設定ファイル\n")),
        ("gbk", w(encoding_rs::GBK, "这是一个中文文件，用来测试编码。\n第二行\n")),
        ("jis", w(encoding_rs::ISO_2022_JP, "これは日本語のテキストです。\n")),
        ("broken", b"broken \xff\xfe\x81 \xc3\n\xe2\x82 end\n".to_vec()),
        ("nul", b"a\0b\x07 text\n".to_vec()),
        ("noend", b"no end".to_vec()),
    ]
}
/// Files with these contents, used in this way by the old version.
fn used(folder: &str, how: &str) -> (Steps, Vec<PathBuf>) {
    let mut steps = Vec::new();
    let mut all = Vec::new();
    for (n, b) in contents() {
        let f = file(&format!("{folder}/{how}"), n, &b);
        let p = path_json(&f);
        steps.push(step!["open", p]);
        let q = f.display();
        match how {
            "clean" | "clean changed" | "clean gone" => {}
            "undone" => steps.extend([step!["type", "Q"], step!["undo"]]),
            "saved" => steps.extend([step!["type", "Q"], step!["save"]]),
            "kept" => steps.extend([step!["type", "Q ☂ "], step!["sh", format!("echo other > '{q}.n'; mv '{q}.n' '{q}'")], step!["until"], step!["keep"]]),
            "asked" => steps.extend([step!["type", "Q ☂ "], step!["sh", format!("echo other > '{q}.n'; mv '{q}.n' '{q}'")], step!["until"]]),
            "away" => steps.extend([step!["sh", format!("rm '{q}'")], step!["until"]]),
            "to utf8" => steps.push(step!["encoding", "utf-8", true]),
            "to utf16" => steps.push(step!["encoding", "utf-16le", true]),
            "line ends" => steps.push(step!["eol", if n == "crlf" || n == "bom" { "Lf" } else { "CrLf" }]),
            "language" => steps.extend([step!["type", "Q "], step!["language", "Rust"]]),
            _ => steps.extend([step!["end"], step!["type", "typed\u{f015} ☂\n日本 é"]]),
        }
        all.push(f);
    }
    (steps, all)
}
/// What happens to the files while no window is open.
fn meanwhile(how: &str, all: &[PathBuf]) {
    for f in all {
        match how {
            "touched" => again(f, SAME[1]),
            "changed" | "clean changed" => put(f, b"somebody else\n"),
            "gone" | "clean gone" => std::fs::remove_file(f).unwrap(),
            "read-only" => mode(f, 0o444),
            "a folder" => { std::fs::remove_file(f).unwrap(); std::fs::create_dir(f).unwrap() }
            _ => {}
        }
    }
}
const HOWS: [&str; 18] = ["typed", "touched", "changed", "gone", "read-only", "a folder", "undone", "saved", "clean", "clean changed", "clean gone", "kept", "asked", "away", "to utf8", "to utf16", "line ends", "language"];

/// What the tab says about its file, after what happened to it.
fn expected(how: &str) -> &'static str {
    match how {
        "changed" | "asked" | "a folder" | "touched" => "asks",
        "gone" | "away" => "gone",
        _ => "",
    }
}
/// A session of the old version, this version on it, a kill, a start, and back
/// to the old one; unsaved text and tabs are compared at each stop.
fn there_and_back(hows: &[&'static str]) {
    if old_program().is_none() {
        return;
    }
    let mut wrong = Vec::new();
    for how in hows {
        drop(open(vec![]));
        let _ = std::fs::remove_dir_all(state_dir());
        let (mut steps, all) = used("ax1", how);
        steps.extend([step!["new"], step!["type", format!("untitled ☂ {how}\r\nand\u{2028}more")], step!["new"], step!["type", "  \n"], step!["new"], step!["front", path_json(&all[3])], step!["tabs"], step!["close"]]);
        let before = old(steps).remove(0);
        assert!(before.primary, "test setup");
        meanwhile(how, &all);
        let mut h = open(vec![]);
        let first = window(&mut h);
        let mut bad = |at: &str, w: &Window, of: &Window| {
            let m = missing(of, w);
            println!("== {how}, {at}: {} tabs, {} unsaved; missing {}; {:?}", w.tabs.len(), w.tabs.iter().filter(|t| t.dirty).count(), m.len(), w.toast);
            for d in differences(of, w) {
                println!("  {d}");
            }
            wrong.extend(m.into_iter().map(|m| format!("{how}, {at}: {m}")));
        };
        bad("opened by the new version", &first, &before);
        for t in first.tabs.iter().filter(|t| t.path.is_some() && t.dirty && t.says != expected(how)) {
            println!("  {}: says {:?}, not {:?}", title(t), t.says, expected(how));
        }
        let mut h = killed(h);
        bad("killed", &window(&mut h), &first);
        // Something typed in the new version, too.
        for i in 0..h.state().docs.len() {
            h.state_mut().active = i;
            h.run_steps(2);
            if !h.state().doc().locked() && i % 2 == 0 {
                type_str(&mut h, "new ☂ ");
                run(&mut h, Cmd::Bookmark);
            }
        }
        let typed = window(&mut h);
        eframe::App::on_exit(h.state_mut(), None);
        drop(h);
        let back = old(vec![step!["tabs"], step!["close"]]).remove(0);
        bad("back in the old version", &back, &typed);
        let mut h = open(vec![]);
        bad("and in the new one again", &window(&mut h), &back);
        drop(h);
        if *how == "read-only" {
            all.iter().for_each(|f| mode(f, 0o644));
        }
    }
    assert!(wrong.is_empty(), "unsaved text is missing or no longer unsaved:\n{}", wrong.join("\n"));
}
#[test]
fn ax1_guard_there_and_back_1() {
    there_and_back(&HOWS[..5]);
}
#[test]
fn ax1_guard_there_and_back_2() {
    there_and_back(&HOWS[5..9]);
}
#[test]
fn ax1_guard_there_and_back_3() {
    there_and_back(&HOWS[9..13]);
}
#[test]
fn ax1_guard_there_and_back_4() {
    there_and_back(&HOWS[13..]);
}

/// Every setting other than usual, some of them odd.
#[test]
fn ax2_guard_settings() {
    if old_program().is_none() {
        return;
    }
    let f = file("ax2", "a.txt", "one\n");
    let odd = serde_json::json!({
        "editor": {"tab_width": 3, "insert_spaces": false, "word_wrap": true, "show_whitespace": true, "line_numbers": false, "font_size": 21.5, "line_height": 1.25,
            "auto_indent": false, "indent_guides": false, "highlight_current_line": false, "smart_highlight": false, "copy_line_without_selection": false},
        "restore_session": false, "ui_font_size": 17.0, "show_status_bar": false, "show_toolbar": false,
        "formatters": {"Python": ["black", "-q", "-"], "JSON": ["builtin"], "Größe": []},
        "trusted_folders": ["/some/where", "/größe \"x\""], "web_images": true
    });
    let before = old(vec![step!["settings", odd], step!["open", path_json(&f)], step!["type", "Q"], step!["new"], step!["type", "note"], step!["tabs"], step!["close"]]).remove(0);
    let lost = |old: &serde_json::Value, new: &serde_json::Value| {
        let mut out = Vec::new();
        for (k, v) in old.as_object().unwrap() {
            if k == "editor" {
                out.extend(v.as_object().unwrap().iter().filter(|(k, v)| new["editor"].get(k) != Some(v)).map(|(k, v)| format!("{k}: {v} {:?}", new["editor"].get(k))));
            } else if new.get(k) != Some(v) {
                out.push(format!("{k}: {v} {:?}", new.get(k)));
            }
        }
        out
    };
    for (k, v) in odd.as_object().unwrap() {
        assert!(k == "editor" || before.settings.get(k) == Some(v), "test setup: {k}");
    }
    let mut h = open(vec![]);
    let w = window(&mut h);
    assert_eq!(lost(&before.settings, &w.settings), [""; 0], "settings of the old version; {}", w.toast);
    // Without restoring, unsaved text comes back all the same.
    assert_eq!(missing(&before, &w), [""; 0]);
    // One changed here, and things only this version has.
    h.state_mut().settings.editor.tab_width = 5;
    h.state_mut().settings.colors = "x".into();
    h.state_mut().settings.shortcuts.insert("Save".into(), vec!["Ctrl+J".into()]);
    h.state_mut().settings.macros.push(crate::macros::Macro { name: "m".into(), steps: vec![] });
    let w = window(&mut h);
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let set = |k: &str| std::fs::read_to_string(PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap()).join("shirusu/settings.json")).unwrap().contains(k);
    assert!(set("\"macros\"") && set("Ctrl+J"), "test setup");
    let back = old(vec![step!["tabs"], step!["close"]]).remove(0);
    assert_eq!((lost(&back.settings, &w.settings), back.settings["editor"]["tab_width"].as_u64()), (vec![], Some(5)), "settings of the new version in the old one; {}", back.toast);
    assert_eq!(missing(&w, &back), [""; 0]);
    println!("after the old version opened them: macros {} shortcut {}", set("\"macros\""), set("Ctrl+J"));
    old(vec![step!["settings", serde_json::json!({"ui_font_size": 15.0})], step!["close"]]);
    println!("after the old version changed one: macros {} shortcut {}", set("\"macros\""), set("Ctrl+J"));
    let w = window(&mut open(vec![]));
    assert_eq!((w.settings["ui_font_size"].as_f64(), w.settings["editor"]["tab_width"].as_u64()), (Some(15.0), Some(5)));
}
/// Values no window can use, an entry nobody knows, and a file with an error.
#[test]
fn ax2_guard_odd_settings_files() {
    if old_program().is_none() {
        return;
    }
    let f = file("ax2o", "a.txt", "one\n");
    let conf = PathBuf::from(std::env::var_os("XDG_CONFIG_HOME").unwrap()).join("shirusu/settings.json");
    std::fs::create_dir_all(conf.parent().unwrap()).unwrap();
    for t in ["{\"ui_font_size\": 100.0, \"mine\": {\"a\": 1}, \"editor\": {\"tab_width\": 200, \"font_size\": 5.0, \"mine\": 2}, \"web_images\": true}", "{\"ui_font_size\": 15.0, oops", "", "{}", "[]"] {
        std::fs::write(&conf, t).unwrap();
        let before = old(vec![step!["open", path_json(&f)], step!["type", "Q"], step!["tabs"], step!["backup"]]).remove(0);
        assert_eq!(std::fs::read_to_string(&conf).unwrap(), t, "test setup");
        let mut h = open(vec![]);
        let w = window(&mut h);
        println!("{t:?}: old {} new {} {:?}", before.settings["ui_font_size"], w.settings["ui_font_size"], w.toast);
        assert_eq!(missing(&before, &w), [""; 0]);
        if t.contains("mine") {
            h.state_mut().settings.editor.word_wrap = true;
        }
        eframe::App::on_exit(h.state_mut(), None);
        drop(h);
        let now = std::fs::read_to_string(&conf).unwrap();
        println!("   file now {}", now.split_whitespace().collect::<String>());
        if t.contains("mine") {
            assert!(now.matches("mine").count() == 2 && now.contains("\"web_images\": true"), "{now}");
        } else {
            assert_eq!(now, t, "nothing was changed here");
        }
        let _ = std::fs::remove_dir_all(state_dir());
    }
}

/// Second windows of the old version, closed and killed, taken over; and the
/// other way round.
#[test]
fn ax3_guard_second_windows() {
    if old_program().is_none() {
        return;
    }
    let f = file("ax3", "a.txt", "one\n");
    let g = file("ax3", "b.txt", encoding_rs::WINDOWS_1252.encode(OLD_LOG).0);
    let d = f.parent().unwrap().to_path_buf();
    let mark = |n: &str| d.join(n).display().to_string();
    let main = Old::start(&vec![step!["open", path_json(&f)], step!["type", "main ☂ "], step!["hold", mark("up"), mark("done")], step!["close"]]);
    let t = Instant::now();
    while !d.join("up").exists() {
        assert!(t.elapsed().as_secs() < 60, "test setup");
        std::thread::sleep(Duration::from_millis(20));
    }
    let second = old(vec![step!["open", path_json(&g)], step!["type", "second ☂ "], step!["new"], step!["type", "note 2"], step!["tabs"], step!["close"]]).remove(0);
    // This one is killed after its backup.
    let third = old(vec![step!["new"], step!["type", "note 3"], step!["backup"], step!["tabs"]]).remove(0);
    assert!(!second.primary && !third.primary && state_dir().join("windows/2/session.json").exists(), "test setup");
    // The new version while the old one is open: a window of its own.
    let mut h = open(vec![]);
    assert!(!h.state().store.primary, "test setup");
    type_str(&mut h, "note 4, new version");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    std::fs::write(d.join("done"), "").unwrap();
    main.end();
    let mut h = open(vec![]);
    let w = window(&mut h);
    let texts: Vec<_> = w.tabs.iter().filter(|t| t.dirty).map(|t| t.text.clone()).collect();
    println!("{texts:#?}");
    for t in ["main ☂ one\n".to_string(), format!("second ☂ {OLD_LOG}"), "note 2".into(), "note 3".into(), "note 4, new version".into()] {
        assert_eq!(texts.iter().filter(|x| **x == t).count(), 1, "{t:?} of {texts:?}");
    }
    let b = w.tabs.iter().find(|t| t.text.starts_with("second")).unwrap();
    assert_eq!((b.encoding.as_str(), b.says.as_str()), ("windows-1252", ""));
    // Now the new one is the main window, and an old one its second.
    let old2 = old(vec![step!["new"], step!["type", "note 5, old version"], step!["tabs"], step!["close"]]).remove(0);
    assert!(!old2.primary, "test setup");
    let mut h2 = open(vec![]);
    assert!(!h2.state().store.primary, "test setup");
    type_str(&mut h2, "note 6, second window of the new version");
    h2.state_mut().save_session();
    drop(h2);
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let back = old(vec![step!["tabs"], step!["close"]]).remove(0);
    let texts: Vec<_> = back.tabs.iter().filter(|t| t.dirty).map(|t| t.text.clone()).collect();
    for t in ["main ☂ one\n".to_string(), format!("second ☂ {OLD_LOG}"), "note 2".into(), "note 3".into(), "note 4, new version".into(), "note 5, old version".into(), "note 6, second window of the new version".into()] {
        assert_eq!(texts.iter().filter(|x| **x == t).count(), 1, "{t:?} of {texts:?}");
    }
}

#[test]
fn ax4_guard_big_files() {
    if old_program().is_none() {
        return;
    }
    let line = "0123456789 some line of a long file\n";
    let big = line.repeat((14 << 20) / line.len());
    let names = ["same", "changed", "gone", "touched", "clean"];
    let fs: Vec<_> = names.iter().map(|n| file("ax4", n, &big)).collect();
    let mut steps = Vec::new();
    for f in &fs {
        steps.push(step!["open", path_json(f)]);
        if !f.ends_with("clean") {
            steps.push(step!["type", "Q ☂ "]);
        }
    }
    steps.extend([step!["tabs"], step!["close"]]);
    let before = old(steps).remove(0);
    put(&fs[1], big.replace("some", "SOME").as_bytes());
    std::fs::remove_file(&fs[2]).unwrap();
    again(&fs[3], SAME[1]);
    let mut h = open(vec![]);
    let w = window(&mut h);
    assert_eq!(missing(&before, &w), [""; 0]);
    let says = |w: &Window| w.tabs.iter().map(|t| format!("{} {}", title(t).split(' ').next().unwrap(), t.says)).collect::<Vec<_>>();
    println!("{:?}", says(&w));
    assert_eq!(says(&w)[..3], ["same ", "changed asks", "gone gone"]);
    // Closed while they are being read.
    let mut h = restarted(h);
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let back = old(vec![step!["tabs"], step!["close"]]).remove(0);
    println!("{:?}", says(&back));
    assert_eq!(missing(&w, &back), [""; 0]);
}

/// Killed in the middle, and session files that are damaged or gone.
#[test]
fn ax5_guard_killed_and_damaged() {
    if old_program().is_none() {
        return;
    }
    let f = file("ax5", "a.txt", "one\n");
    let session = state_dir().join("session.json");
    let play = |last: &str| {
        let _ = std::fs::remove_dir_all(state_dir());
        old(vec![step!["open", path_json(&f)], step!["type", "mine ☂ "], step!["new"], step!["type", "note"], step!["tabs"], step![last]]).remove(0)
    };
    let before = play("backup");
    let mut h = open(vec![]);
    assert_eq!(missing(&before, &window(&mut h)), [""; 0], "killed");
    drop(h);
    for how in ["", "{\"tabs\": [", "gone"] {
        for back in [false, true] {
            let _ = play("close");
            if back {
                let mut h = open(vec![]);
                eframe::App::on_exit(h.state_mut(), None);
            }
            if how == "gone" { std::fs::remove_file(&session).unwrap() } else { std::fs::write(&session, how).unwrap() }
            let w = if back { old(vec![step!["tabs"], step!["close"]]).remove(0) } else { window(&mut open(vec![])) };
            let mut t: Vec<_> = w.tabs.iter().filter(|t| t.dirty).map(|t| t.text.as_str()).collect();
            t.sort();
            assert_eq!(t, ["mine ☂ one\n", "note"], "{how:?}, back {back}: {}", w.toast);
        }
    }
}

/// A file from before 1970: the old version could not write a session with it.
#[test]
fn ax6_guard_before_1970() {
    if old_program().is_none() {
        return;
    }
    let f = file("ax6", "a.txt", "one\n");
    let g = file("ax6", "b.txt", "two\n");
    sh(format!("touch -d 1960-05-05 '{}'", f.display()));
    let before = old(vec![step!["open", path_json(&f)], step!["type", "mine "], step!["open", path_json(&g)], step!["type", "other "], step!["new"], step!["type", "note"], step!["tabs"], step!["close"]]).remove(0);
    assert_eq!(before.tabs.len(), 3, "test setup");
    let mut h = open(vec![]);
    let w = window(&mut h);
    println!("session written {}: {:?}", state_dir().join("session.json").exists(), w.tabs.iter().map(|t| (title(t), &t.text)).collect::<Vec<_>>());
    for t in &before.tabs {
        assert!(w.tabs.iter().any(|x| x.dirty && x.text == t.text), "{:?} is lost", t.text);
    }
    // The new one writes one, and the old one can read it.
    let _ = std::fs::remove_dir_all(state_dir());
    drop(h);
    let mut h = open(vec![f, g]);
    front(&mut h, "a.txt");
    type_str(&mut h, "mine ");
    front(&mut h, "b.txt");
    type_str(&mut h, "other ");
    let w = window(&mut h);
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let back = old(vec![step!["tabs"], step!["close"]]).remove(0);
    println!("back {:?}", back.tabs.iter().map(|t| (title(t), &t.text, &t.says)).collect::<Vec<_>>());
    assert_eq!(missing(&w, &back), [""; 0]);
    let mut h = open(vec![]);
    assert_eq!(missing(&w, &window(&mut h)), [""; 0]);
}

/// Names that are no text, links, a folder that cannot be entered now.
#[test]
fn ax7_guard_odd_names() {
    use std::os::unix::ffi::OsStrExt;
    if old_program().is_none() {
        return;
    }
    let plain = file("ax7", "plain.txt", "p\n");
    let d = plain.parent().unwrap().to_path_buf();
    let mut fs = Vec::new();
    for n in [&b"bad\xff\nname.txt"[..], "größe \"q\" \\ 🦀.txt".as_bytes(), b" space ", b"-n", b"\xe2\x80\xaertl.txt"] {
        let p = d.join(std::ffi::OsStr::from_bytes(n));
        std::fs::write(&p, "one\n").unwrap();
        fs.push(p);
    }
    let link = d.join("link.txt");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&plain, &link).unwrap();
    fs.push(link);
    let shut = file("ax7/shut", "in.txt", "in\n");
    fs.push(shut.clone());
    // Not there yet: it becomes a new file.
    fs.push(d.join("not yet.txt"));
    let mut steps = Vec::new();
    for f in &fs {
        steps.extend([step!["open", path_json(f)], step!["type", "Q ☂ "]]);
    }
    steps.extend([step!["open", path_json(&d.join("empty and new.txt"))], step!["tabs"], step!["close"]]);
    let before = old(steps).remove(0);
    assert_eq!(before.tabs.len(), 9, "test setup");
    mode(shut.parent().unwrap(), 0);
    let mut h = open(vec![]);
    let w = window(&mut h);
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let back = old(vec![step!["tabs"], step!["close"]]).remove(0);
    mode(shut.parent().unwrap(), 0o755);
    println!("{:#?}\nback {:#?}", differences(&before, &w), differences(&w, &back));
    assert_eq!(missing(&before, &w), [""; 0]);
    // Neither version writes names that are no text into this list.
    let written: Vec<_> = before.recent.iter().filter(|r| r.is_string()).cloned().collect();
    assert_eq!(written, w.recent);
    assert_eq!(missing(&w, &back), [""; 0]);
    let mut h = open(vec![]);
    assert_eq!(missing(&before, &window(&mut h)), [""; 0]);
}

/// Things only this version has, in a session the old one gets.
#[test]
fn ax8_guard_back_with_everything_new() {
    if old_program().is_none() {
        return;
    }
    let f = file("ax8", "a.md", "# one\n\ntwo\nthree\n");
    let d = f.parent().unwrap().to_path_buf();
    let gb = file("ax8", "gb.txt", encoding_rs::GB18030.encode("这是一个中文文件，用来测试编码。😀\n第二行\n").0);
    let log = file("ax8", "a.log", "line\n");
    let hand = file("ax8", "hand.txt", "é\n");
    let mut h = open(vec![f.clone(), gb, hand, log]);
    h.state_mut().open_folder(d);
    run(&mut h, Cmd::FollowEnd);
    front(&mut h, "hand.txt");
    h.state_mut().actions.push(Action::ReopenWithEncoding(encoding_rs::WINDOWS_1252));
    h.run_steps(3);
    type_str(&mut h, "typed ");
    front(&mut h, "gb.txt");
    type_str(&mut h, "typed ");
    front(&mut h, "a.md");
    run(&mut h, Cmd::MarkdownSplit);
    type_str(&mut h, "typed ");
    run(&mut h, Cmd::Bookmark);
    run(&mut h, Cmd::SplitView);
    run(&mut h, Cmd::New);
    type_str(&mut h, "note");
    let w = window(&mut h);
    assert_eq!(w.tabs.iter().filter(|t| t.dirty).count(), 4, "test setup: {w:?}");
    eframe::App::on_exit(h.state_mut(), None);
    drop(h);
    let back = old(vec![step!["tabs"], step!["close"]]).remove(0);
    println!("{:#?}", differences(&w, &back));
    assert_eq!(missing(&w, &back), [""; 0]);
    let mut h = open(vec![]);
    let again = window(&mut h);
    println!("{:#?}", differences(&w, &again));
    assert_eq!(missing(&w, &again), [""; 0]);
}

/// The old version read "Un café" wrongly and said so. Its unsaved text has the
/// sign for a broken byte, and nothing warns before it goes into the file.
#[test]
fn ax9_broken_bytes_of_an_old_session() {
    if old_program().is_none() {
        return;
    }
    let f = file("ax9", "a.txt", b"Un caf\xe9");
    let before = old(vec![step!["open", path_json(&f)], step!["type", "Q "], step!["tabs"], step!["close"]]).remove(0);
    assert_eq!(before.tabs[0].text, "Q Un caf\u{fffd}", "test setup");
    let mut h = open(vec![]);
    all_read(&mut h);
    assert_eq!(text(&h), "Q Un caf\u{fffd}", "the unsaved text");
    let warned = sees(&h, "Some bytes are not valid") || sees(&h, "changed on disk");
    press(&mut h, C, Key::S);
    h.run_steps(3);
    assert!(warned || asked(&h) || read(&f) == "Un caf\\xe9", "saved as {} without a warning before; the é is gone", read(&f));
}
#[test]
fn ax9_guard_whole_text_of_an_old_session() {
    if old_program().is_none() {
        return;
    }
    let f = file("ax9g", "a.txt", "Un café\n");
    old(vec![step!["open", path_json(&f)], step!["type", "Q "], step!["close"]]);
    let mut h = open(vec![]);
    all_read(&mut h);
    assert!(text(&h) == "Q Un café\n" && dirty(&h) && !sees(&h, "Some bytes are not valid"));
}
