//! What is asked for on the command line, and handing it to the open window.

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub const USAGE: &str = "Usage: shirusu [OPTION...] [--] [FILE or FOLDER...]

  FILE:12, FILE:12:5   open at line 12 (column 5); also +12 FILE
  -                    open what is piped in, as in: ls | shirusu -
  -w, --wait           come back when the files are closed, as git wants it:
                       git config --global core.editor \"shirusu --wait\"
  -n, --new-window     open in a window of its own
  -h, --help           show this
  -V, --version        show the version";

/// Line and column, counted from 1.
pub type Place = (usize, usize);

#[derive(Clone, Debug, PartialEq)]
pub struct Open {
    pub path: PathBuf,
    pub place: Option<Place>,
    /// Text that was piped in, kept in this file until it is shown.
    pub piped: bool,
}

#[derive(Debug, Default, PartialEq)]
pub struct Args {
    pub new_window: bool,
    pub wait: bool,
    pub files: Vec<Open>,
    pub help: bool,
    pub version: bool,
}

/// `12` or `12:5`.
fn place(b: &[u8]) -> Option<Place> {
    let mut parts = std::str::from_utf8(b).ok()?.split(':');
    let mut number = || parts.next().map(|p| if p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok().filter(|n| *n > 0) } else { None });
    let line = number()??;
    let col = match number() {
        Some(c) => c?,
        None => 1,
    };
    parts.next().is_none().then_some((line, col))
}

/// `name:12:5` in its parts, if there is no file of the whole name.
fn with_place(arg: &OsStr, dir: &Path) -> (PathBuf, Option<Place>) {
    let whole = dir.join(arg);
    let there = |p: &Path| std::fs::symlink_metadata(p).is_ok();
    if there(&whole) {
        return (whole, None);
    }
    // Compilers write a colon at the end as well.
    let b = arg.as_bytes();
    let b = b.strip_suffix(b":").unwrap_or(b);
    let colons: Vec<usize> = (0..b.len()).rev().filter(|&i| b[i] == b':').take(2).collect();
    for &i in colons.iter().rev() {
        let p = dir.join(OsStr::from_bytes(&b[..i]));
        if let Some(at) = place(&b[i + 1..]).filter(|_| i > 0 && there(&p)) {
            return (p, Some(at));
        }
    }
    (whole, None)
}

pub fn parse(args: impl Iterator<Item = OsString>, dir: &Path) -> Result<Args, String> {
    let mut out = Args::default();
    // After `--` everything is a file name.
    let mut only_files = false;
    let mut next: Option<Place> = None;
    for arg in args {
        let option = arg.to_str().filter(|a| !only_files && a.starts_with(['-', '+']) && (*a == "-" || !dir.join(a).exists()));
        match option {
            Some("--new-window" | "-n") => out.new_window = true,
            Some("--wait" | "-w") => out.wait = true,
            Some("--help" | "-h") => out.help = true,
            Some("--version" | "-V") => out.version = true,
            Some("--") => only_files = true,
            Some("-") => out.files.push(Open { path: PathBuf::new(), place: next.take(), piped: true }),
            Some(o) if o.starts_with('-') => return Err(format!("unknown option {o}")),
            Some(o) if place(&o.as_bytes()[1..]).is_some() => next = place(&o.as_bytes()[1..]),
            _ => {
                let (path, at) = with_place(&arg, dir);
                out.files.push(Open { path, place: next.take().or(at), piped: false });
            }
        }
    }
    if out.files.iter().filter(|f| f.piped).count() > 1 {
        return Err("- can only be given once".into());
    }
    Ok(out)
}

const PIPED: &str = "shirusu-piped-";

/// Only the user can read what is kept here.
fn piped_dir() -> PathBuf {
    dirs::runtime_dir().unwrap_or_else(std::env::temp_dir)
}

/// Keep what is piped in until a window has taken it.
pub fn keep_piped() -> std::io::Result<PathBuf> {
    use std::os::unix::fs::OpenOptionsExt;
    let p = piped_dir().join(format!("{PIPED}{}", crate::fileio::random_name()));
    let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&p)?;
    std::io::copy(&mut std::io::stdin().lock(), &mut f).inspect_err(|_| {
        let _ = std::fs::remove_file(&p);
    })?;
    Ok(p)
}

/// Whether this is a file we made for piped text, which may be deleted.
pub fn is_piped(p: &Path) -> bool {
    p.parent() == Some(&piped_dir()) && p.file_name().is_some_and(|n| n.as_bytes().starts_with(PIPED.as_bytes()))
}

// ------------------------------------------------------------------ one window

/// The oldest form: paths only.
const HELLO: &[u8] = b"shirusu-open";
/// Each part begins with a letter that says what it is.
const HELLO2: &[u8] = b"shirusu-open-2";
const DONE: &[u8] = b"done";

/// A program that waits until its files are closed.
pub struct Waiter(UnixStream);

impl Waiter {
    /// Let go of the program without "done": there was nothing to edit.
    pub fn failed(self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }
}

impl Drop for Waiter {
    fn drop(&mut self) {
        let _ = self.0.write_all(DONE);
    }
}

#[derive(Default)]
pub struct Request {
    pub files: Vec<Open>,
    pub wait: Option<Waiter>,
}

fn message(files: &[Open], wait: bool) -> Vec<u8> {
    let plain = !wait && files.iter().all(|f| f.place.is_none() && !f.piped);
    let mut msg = if plain { HELLO } else { HELLO2 }.to_vec();
    for f in files {
        msg.push(0);
        if !plain {
            msg.push(if f.piped { b'p' } else { b'f' });
        }
        msg.extend_from_slice(f.path.as_os_str().as_bytes());
        if let Some((l, c)) = f.place {
            msg.extend_from_slice(format!("\0l{l}:{c}").as_bytes());
        }
    }
    if wait {
        msg.extend_from_slice(b"\0w");
    }
    msg
}

/// The files of a message, and whether the sender waits.
fn understand(msg: &[u8]) -> Option<(Vec<Open>, bool)> {
    let mut parts = msg.split(|&b| b == 0);
    let hello = parts.next()?;
    let path = |b: &[u8]| PathBuf::from(OsStr::from_bytes(b));
    let (mut files, mut wait) = (Vec::<Open>::new(), false);
    for p in parts.filter(|p| !p.is_empty()) {
        if hello == HELLO {
            files.push(Open { path: path(p), place: None, piped: false });
            continue;
        }
        match p[0] {
            b'f' | b'p' => files.push(Open { path: path(&p[1..]), place: None, piped: p[0] == b'p' }),
            b'l' => files.last_mut()?.place = place(&p[1..]),
            b'w' => wait = true,
            _ => {}
        }
    }
    (hello == HELLO || hello == HELLO2).then_some((files, wait))
}

/// Read what another start of the program wants, and say that it was taken.
pub fn receive(mut s: UnixStream) -> Option<Request> {
    let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
    let mut msg = Vec::new();
    (&s).take(1 << 20).read_to_end(&mut msg).ok()?;
    let (files, wait) = understand(&msg)?;
    s.write_all(b"ok").ok()?;
    Some(Request { files, wait: wait.then_some(Waiter(s)) })
}

pub enum Sent {
    /// No window is open.
    Nobody,
    Taken,
    /// The files were closed. False: the window went away without saying so.
    Closed(bool),
}

/// Hand the files to a window that is open already.
pub fn send(socket: &Path, files: &[Open], wait: bool) -> Sent {
    let Ok(mut s) = UnixStream::connect(socket) else { return Sent::Nobody };
    let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let mut ack = [0u8; 2];
    let taken = s.write_all(&message(files, wait)).is_ok() && s.shutdown(std::net::Shutdown::Write).is_ok() && s.read_exact(&mut ack).is_ok() && &ack == b"ok";
    if !taken {
        return Sent::Nobody;
    }
    if !wait {
        return Sent::Taken;
    }
    let _ = s.set_read_timeout(None);
    let mut end = Vec::new();
    let _ = s.read_to_end(&mut end);
    Sent::Closed(end == DONE)
}

/// Open a window that stays when this program ends, and hand it the files.
pub fn send_to_new(socket: &Path, files: &[Open]) -> Sent {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let mut c = Command::new(std::env::current_exe().unwrap_or_else(|_| "shirusu".into()));
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // SAFETY: setsid may be called between fork and exec.
    unsafe {
        c.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let Ok(mut child) = c.spawn() else { return Sent::Nobody };
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(20) {
        match send(socket, files, true) {
            Sent::Nobody => {}
            s => return s,
        }
        if child.try_wait().is_ok_and(|s| s.is_some_and(|s| !s.success())) {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    Sent::Nobody
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(dir: &Path, args: &[&str]) -> Result<Args, String> {
        parse(args.iter().map(OsString::from), dir)
    }

    #[test]
    fn arguments() {
        let d = std::env::temp_dir().join(format!("shirusu-cli-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in ["a.rs", "odd:7", "-n", "x y"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        let one = |args: &[&str]| {
            let f = read(&d, args).unwrap().files;
            assert_eq!(f.len(), 1, "{args:?}");
            (f[0].path.strip_prefix(&d).unwrap().to_str().unwrap().to_string(), f[0].place)
        };
        let w = |n: &str, p: Option<Place>| (n.to_string(), p);
        assert_eq!(one(&["a.rs"]), w("a.rs", None));
        assert_eq!(one(&["a.rs:12"]), w("a.rs", Some((12, 1))));
        assert_eq!(one(&["a.rs:12:5"]), w("a.rs", Some((12, 5))));
        assert_eq!(one(&["a.rs:12:5:"]), w("a.rs", Some((12, 5))));
        assert_eq!(one(&["x y:3"]), w("x y", Some((3, 1))));
        assert_eq!(one(&["odd:7"]), w("odd:7", None));
        assert_eq!(one(&["odd:7:9"]), w("odd:7", Some((9, 1))));
        assert_eq!(one(&["new.txt:12"]), w("new.txt:12", None));
        assert_eq!(one(&["a.rs:0"]), w("a.rs:0", None));
        assert_eq!(one(&["a.rs:x"]), w("a.rs:x", None));
        assert_eq!(one(&["+12", "a.rs"]), w("a.rs", Some((12, 1))));
        assert_eq!(one(&["-n"]), w("-n", None));
        assert_eq!(one(&["--", "--wait"]), w("--wait", None));
        let a = read(&d, &["--wait", "a.rs"]).unwrap();
        assert!(a.wait && !a.new_window && a.files.len() == 1);
        assert!(read(&d, &["-"]).unwrap().files[0].piped);
        assert!(read(&d, &["--nope"]).is_err() && read(&d, &["-", "-"]).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn messages() {
        let f = |p: &str, place, piped| Open { path: p.into(), place, piped };
        for (files, wait) in [
            (vec![], false),
            (vec![f("/a", None, false), f("/b c", None, false)], false),
            (vec![f("/a:1", Some((3, 4)), false), f("/l", None, false)], false),
            (vec![f("/a", None, false), f("/p", None, true)], true),
        ] {
            assert_eq!(understand(&message(&files, wait)), Some((files, wait)));
        }
        // As versions before this one send it.
        assert_eq!(understand(b"shirusu-open\0/f\0/w"), Some((vec![f("/f", None, false), f("/w", None, false)], false)));
        assert!(understand(b"").is_none() && understand(b"shirusu-open-3\0f/a").is_none() && understand(b"shirusu-open-2\0l3").is_none());
    }

    #[test]
    fn waiting_ends_with_the_file() {
        let p = std::env::temp_dir().join(format!("shirusu-wait-{}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        assert!(matches!(send(&p, &[], true), Sent::Nobody));
        let l = std::os::unix::net::UnixListener::bind(&p).unwrap();
        for told in [true, false] {
            let q = p.clone();
            let t = std::thread::spawn(move || send(&q, &[Open { path: "/a".into(), place: None, piped: false }], true));
            let r = receive(l.accept().unwrap().0).unwrap();
            std::thread::sleep(Duration::from_millis(100));
            assert!(!t.is_finished());
            let w = r.wait.unwrap();
            if told {
                drop(w);
            } else {
                // The window crashed.
                let _ = w.0.shutdown(std::net::Shutdown::Both);
            }
            assert!(matches!(t.join().unwrap(), Sent::Closed(b) if b == told));
        }
        std::fs::remove_file(&p).unwrap();
    }
}
