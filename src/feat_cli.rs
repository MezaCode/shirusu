//! Starting from the terminal, big files, and logs that grow.
use super::regress2::{C, H, N, file, open};
use super::ui_tests::press;
use super::*;
use std::io::Write;

fn win(files: Vec<PathBuf>) -> H {
    open(files)
}
fn shot(h: &mut H, name: &str) {
    if let Some(d) = std::env::var_os("SHOTS") {
        h.run_steps(3);
        h.render().unwrap().save(PathBuf::from(d).join(format!("{name}.png"))).unwrap();
    }
}
fn wait_for(h: &mut H, what: &str, f: impl Fn(&H) -> bool) {
    let t = Instant::now();
    while !f(h) {
        assert!(t.elapsed().as_secs() < 20, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
        h.run_steps(1);
    }
}
fn ask(p: &Path, place: Option<cli::Place>) -> cli::Open {
    cli::Open { path: p.to_path_buf(), place, piped: false }
}
use std::path::Path;

#[test]
fn feat_open_at_a_line() {
    let a = file("fal", "a.txt", "one\ntwo\nthree\nfour\n");
    let b = file("fal", "b.txt", "x\ny\n");
    let mut h = win(vec![]);
    h.state_mut().take_request(cli::Request { files: vec![ask(&b, None), ask(&a, Some((3, 2)))], wait: None });
    h.run_steps(3);
    let d = h.state().doc();
    assert_eq!((d.path.as_deref(), d.line_of(d.cursor), d.cursor - d.line_start(2)), (Some(&*a), 2, 1));
    // Past the end: as far as it goes.
    h.state_mut().take_request(cli::Request { files: vec![ask(&b, Some((99, 99)))], wait: None });
    h.run_steps(3);
    assert_eq!(h.state().docs.len(), 2);
    let d = h.state().doc();
    assert_eq!((d.path.as_deref(), d.cursor), (Some(&*b), d.len_chars()));
}

#[test]
fn feat_piped_text() {
    let mut h = win(vec![]);
    let p = dirs::runtime_dir().unwrap_or_else(std::env::temp_dir).join(format!("shirusu-piped-test{}", std::process::id()));
    std::fs::write(&p, "#!/bin/sh\necho é\n").unwrap();
    // Not ours: it is neither shown nor deleted.
    let other = file("fpt", "mine.txt", "keep");
    let piped = |p: &Path| cli::Open { path: p.to_path_buf(), place: None, piped: true };
    h.state_mut().take_request(cli::Request { files: vec![piped(&p), piped(&other)], wait: None });
    h.run_steps(3);
    assert!(!p.exists() && other.exists());
    assert_eq!(h.state().docs.len(), 1);
    let d = h.state().doc();
    assert!(d.path.is_none() && d.rope.to_string() == "#!/bin/sh\necho é\n");
    assert!(App::has_unsaved(d));
}

#[test]
fn feat_a_program_waits() {
    let f = file("fpw", "COMMIT_EDITMSG", "\n# Please enter\n");
    let other = file("fpw", "other.txt", "o");
    let mut h = win(vec![other]);
    let sock = f.with_file_name("sock");
    let l = std::os::unix::net::UnixListener::bind(&sock).unwrap();
    let (s2, f2) = (sock.clone(), f.clone());
    let t = std::thread::spawn(move || matches!(cli::send(&s2, &[cli::Open { path: f2, place: None, piped: false }], true), cli::Sent::Closed(true)));
    let r = cli::receive(l.accept().unwrap().0).unwrap();
    h.state_mut().take_request(r);
    h.run_steps(5);
    shot(&mut h, "waiting");
    assert_eq!(h.state().waiting.len(), 1);
    h.event(egui::Event::Text("Fix it".into()));
    h.run_steps(3);
    assert!(!t.is_finished());
    h.state_mut().actions.push(Action::SaveClose);
    h.run_steps(5);
    assert!(h.state().waiting.is_empty() && h.state().docs.len() == 1);
    assert!(t.join().unwrap());
    assert_eq!(std::fs::read_to_string(&f).unwrap(), "Fix it\n# Please enter\n");
}

fn big_text() -> String {
    let mut t = String::new();
    for i in 0..400_000 {
        t += &format!("{i} a line of a big file, long enough\n");
    }
    t
}

#[test]
fn feat_big_files_load_behind() {
    let f = file("fbf", "big.log", big_text());
    let mut h = win(vec![]);
    let t = Instant::now();
    h.state_mut().take_request(cli::Request { files: vec![ask(&f, Some((300_001, 1)))], wait: None });
    let took = t.elapsed();
    assert!(took.as_millis() < 50, "{took:?}");
    assert!(h.state().doc().is_loading() && h.state().doc().locked());
    h.run_steps(1);
    // Typing meanwhile does nothing, and nothing is saved over the file.
    h.event(egui::Event::Text("x".into()));
    press(&mut h, C, Key::S);
    wait_for(&mut h, "loaded", |h| !h.state().doc().pending_load);
    h.run_steps(3);
    let d = h.state().doc();
    assert_eq!((d.rope.len_lines(), d.line_of(d.cursor), d.is_dirty()), (400_001, 300_000, false));
    assert_eq!(std::fs::metadata(&f).unwrap().len(), big_text().len() as u64);
    // Changed on disk: read again without losing the place.
    std::fs::write(&f, big_text() + "more\n").unwrap();
    wait_for(&mut h, "reloaded", |h| h.state().doc().rope.len_lines() == 400_002);
    let d = h.state().doc();
    assert_eq!(d.line_of(d.cursor), 300_000);
    // Text typed while it is read again stays.
    std::fs::write(&f, big_text() + "more\nagain\n").unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().doc_mut().load_behind(&ctx);
    h.state_mut().doc_mut().type_text("mine");
    wait_for(&mut h, "read", |h| !h.state().doc().is_loading());
    let d = h.state().doc();
    assert!(d.rope.line(300_000).to_string().starts_with("mine") && d.disk_changed == Some(DiskChange::Modified));
}

#[test]
fn feat_follow_a_log() {
    let f = file("ffl", "a.log", (0..100).map(|i| format!("line {i}\n")).collect::<String>());
    let mut h = win(vec![f.clone()]);
    let add = |b: &[u8]| std::fs::OpenOptions::new().append(true).open(&f).unwrap().write_all(b).unwrap();
    let ctx = h.ctx.clone();
    h.state_mut().run(&ctx, Cmd::FollowEnd);
    h.run_steps(5);
    shot(&mut h, "follow");
    let at_end = |h: &H| h.state().editor.at_end(h.state().doc());
    assert!(h.state().doc().follow.is_some() && at_end(&h));
    // Halves of a character and of a line break.
    add(b"new \xC3");
    wait_for(&mut h, "half", |h| h.state().doc().rope.to_string().ends_with("new "));
    add(b"\xA9\r");
    wait_for(&mut h, "whole", |h| h.state().doc().rope.to_string().ends_with("new é"));
    add(b"\nlast\n");
    wait_for(&mut h, "last", |h| h.state().doc().rope.to_string().ends_with("new é\nlast\n"));
    h.run_steps(5);
    assert!(at_end(&h) && !h.state().doc().is_dirty() && !h.state().doc().decode_errors);
    assert_eq!(h.state().doc().rope.len_lines(), 103);
    // It cannot be changed, and one that was scrolled up stays there.
    h.event(egui::Event::Text("x".into()));
    h.run_steps(2);
    press(&mut h, C, Key::Home);
    h.run_steps(3);
    add(b"unseen\n");
    wait_for(&mut h, "unseen", |h| h.state().doc().rope.to_string().ends_with("last\nunseen\n"));
    h.run_steps(3);
    assert!(!at_end(&h) && h.state().doc().scroll_line == 0);
    // Begun again, as when logs are rotated.
    std::fs::write(&f, "fresh\n").unwrap();
    wait_for(&mut h, "fresh", |h| h.state().doc().rope == "fresh\n");
    assert!(h.state().doc().follow.is_some());
    add(b"more\n");
    wait_for(&mut h, "more", |h| h.state().doc().rope == "fresh\nmore\n");
    // Afterwards it can be edited as usual.
    h.state_mut().run(&ctx, Cmd::FollowEnd);
    h.run_steps(2);
    press(&mut h, C, Key::Home);
    h.event(egui::Event::Text("x".into()));
    h.run_steps(2);
    assert_eq!(h.state().doc().rope.to_string(), "xfresh\nmore\n");
    press(&mut h, N, Key::Backspace);
    assert_eq!(h.state().doc().rope.to_string(), "fresh\nmore\n");
}
