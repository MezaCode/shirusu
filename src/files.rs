//! Everything the program does with a whole folder: listing its files,
//! searching in them, and making, renaming and trashing them.

use crate::fileio;
use crate::search::Query;
use std::hash::{Hash, Hasher};
use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

/// More files than this in one folder are not offered or searched.
pub const MAX_FILES: usize = 200_000;
/// Larger files are not searched.
const MAX_SIZE: u64 = 64 << 20;
/// The search stops here.
pub const MAX_HITS: usize = 20_000;

fn walker(root: &Path, all: bool) -> ignore::WalkBuilder {
    let mut w = ignore::WalkBuilder::new(root);
    w.hidden(false).git_ignore(!all).git_exclude(!all).git_global(!all).ignore(!all).parents(!all).follow_links(false);
    w.filter_entry(wanted);
    w
}

/// Not those that are never of interest, and often huge.
fn wanted(e: &ignore::DirEntry) -> bool {
    e.depth() == 0 || e.file_name() != ".git"
}

/// The files of a folder, without those that `.gitignore` leaves out.
/// Stops when nobody waits for them any more.
pub fn list(root: &Path, stop: &AtomicBool) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in walker(root, false).build().flatten() {
        if stop.load(Ordering::Relaxed) || out.len() >= MAX_FILES {
            break;
        }
        if e.file_type().is_some_and(|t| t.is_file() || t.is_symlink() && e.path().is_file()) {
            out.push(e.into_path());
        }
    }
    out.sort();
    out
}

/// What of a folder `.gitignore` leaves out.
pub fn ignored(dir: &Path, names: &[PathBuf]) -> std::collections::HashSet<PathBuf> {
    let kept: std::collections::HashSet<PathBuf> = walker(dir, false).max_depth(Some(1)).build().flatten().map(|e| e.into_path()).collect();
    names.iter().filter(|n| !kept.contains(*n)).cloned().collect()
}

/// One line with matches.
#[derive(Clone, Debug, PartialEq)]
pub struct Hit {
    /// From 1.
    pub line: usize,
    /// The first match: chars from the start of the line, from 0, and its length.
    pub col: usize,
    pub len: usize,
    /// The line, shortened around the first match, and where in it the matches are, in bytes.
    pub text: String,
    pub marks: Vec<(usize, usize)>,
    /// All matches of the line, also those cut off in `text`.
    pub count: usize,
    /// Of the whole line and its matches, to see whether it changed.
    hash: u64,
    /// What the groups of the shown matches hold.
    pub groups: Vec<Vec<Option<String>>>,
}

pub struct FileHits {
    pub path: PathBuf,
    pub hits: Vec<Hit>,
}

pub enum Found {
    File(FileHits),
    /// Files searched, and whether there were more matches than are shown.
    Done { files: usize, more: bool },
}

/// A search on threads of its own. Dropping it stops it.
pub struct Search {
    pub rx: mpsc::Receiver<Found>,
    stop: Arc<AtomicBool>,
}

impl Drop for Search {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Characters shown of a line.
const MOST: usize = 300;

/// Shortens a line to the part around its first match.
fn shorten(line: &str, marks: &[(usize, usize)]) -> (String, Vec<(usize, usize)>) {
    const BEFORE: usize = 60;
    let first = marks.first().map_or(0, |m| m.0);
    let mut from = 0;
    if line[..first].chars().count() > BEFORE * 2 {
        from = line[..first].char_indices().rev().nth(BEFORE).map_or(0, |(i, _)| i);
    } else {
        from += line.len() - line.trim_start().len();
        from = from.min(first);
    }
    let to = line[from..].char_indices().nth(MOST).map_or(line.len(), |(i, _)| from + i);
    let lead = if from > 0 && !line[..from].trim().is_empty() { "…" } else { "" };
    let text = format!("{lead}{}{}", &line[from..to], if to < line.len() { "…" } else { "" });
    let marks = marks.iter().filter(|m| m.0 >= from && (m.0 < to || m.0 == line.len())).map(|m| (m.0 - from + lead.len(), m.1.min(to) - from + lead.len())).collect();
    (text, marks)
}

/// All lines of a text with matches. A match over several lines counts for
/// the line it begins in.
pub fn hits(re: &regex::Regex, text: &str, most: usize) -> Vec<Hit> {
    let mut out: Vec<Hit> = Vec::new();
    // The line being looked at: its number, start and end, and matches so far.
    let (mut line, mut start) = (1usize, 0usize);
    let mut marks: Vec<(usize, usize)> = Vec::new();
    let mut groups: Vec<Vec<Option<String>>> = Vec::new();
    let end_of = |s: usize| text[s..].find('\n').map_or(text.len(), |e| s + e);
    let mut flush = |line: usize, start: usize, marks: &mut Vec<(usize, usize)>, groups: &mut Vec<Vec<Option<String>>>| {
        if marks.is_empty() {
            return;
        }
        let l = &text[start..end_of(start)];
        let l = l.strip_suffix('\r').unwrap_or(l);
        let inside: Vec<_> = marks.iter().map(|m| (m.0.min(l.len()), m.1.min(l.len()))).collect();
        let (a, b) = marks[0];
        let (shown, marks_shown) = shorten(l, &inside);
        let mut h = std::hash::DefaultHasher::new();
        (l, &*marks).hash(&mut h);
        out.push(Hit { line, col: text[start..start + a].chars().count(), len: text[start + a..start + b].chars().count(), text: shown, marks: marks_shown, count: marks.len(), hash: h.finish(), groups: std::mem::take(groups) });
        marks.clear();
    };
    // Line breaks up to here are counted.
    let mut seen = 0;
    let mut n = 0;
    for m in re.find_iter(text).filter(|m| !m.is_empty()) {
        let skipped = &text[seen..m.start()];
        let breaks = skipped.bytes().filter(|b| *b == b'\n').count();
        if breaks > 0 {
            flush(line, start, &mut marks, &mut groups);
            line += breaks;
            start = seen + skipped.rfind('\n').unwrap() + 1;
        }
        seen = m.start();
        marks.push((m.start() - start, m.end() - start));
        // Not more than fit in the shortened line.
        if groups.len() <= MOST {
            let part = |s: &str| s.chars().take(MOST).collect::<String>();
            let of = |c: regex::Captures| c.iter().map(|g| g.map(|g| part(g.as_str()))).collect();
            let plain = || vec![Some(part(m.as_str()))];
            groups.push(if re.captures_len() > 1 { re.captures_at(text, m.start()).map_or_else(plain, of) } else { plain() });
        }
        n += 1;
        if n >= most {
            break;
        }
    }
    flush(line, start, &mut marks, &mut groups);
    out
}

fn text_of(path: &Path) -> Option<String> {
    let (bytes, _) = fileio::read_regular(path, MAX_SIZE).ok()?;
    let wide = bytes.starts_with(&[0xff, 0xfe]) || bytes.starts_with(&[0xfe, 0xff]);
    if !wide && bytes[..bytes.len().min(8192)].contains(&0) && !fileio::guess(&bytes).name().starts_with("UTF-16") {
        return None; // A program, a picture...
    }
    if fileio::guess(&bytes) != encoding_rs::UTF_8 {
        return Some(fileio::decode(&bytes, None).text);
    }
    let text = match String::from_utf8(bytes) {
        Ok(t) => t.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(t),
        Err(e) => fileio::decode(e.as_bytes(), None).text,
    };
    // Lines count as they do in the editor.
    Some(if text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text })
}

/// Which files to look at: `*.rs, !tests/**`.
fn filter(root: &Path, globs: &str) -> Result<ignore::overrides::Override, String> {
    let mut b = ignore::overrides::OverrideBuilder::new(root);
    // Not at those in `*.{js,ts}`.
    let mut depth = 0;
    let parts = globs.split(|c| {
        depth += (c == '{') as i32 - (c == '}') as i32;
        matches!(c, ',' | ';') && depth <= 0
    });
    for g in parts.map(str::trim).filter(|g| !g.is_empty()) {
        b.add(g).map_err(|e| e.to_string())?;
    }
    b.build().map_err(|e| e.to_string())
}

/// Search all files of a folder. `open`: texts of open tabs, which count
/// instead of the files on disk.
pub fn search(root: &Path, query: &Query, globs: &str, all: bool, open: Vec<(PathBuf, String)>, wake: impl Fn() + Send + Sync + 'static) -> Result<Search, String> {
    let re = query.build()?.ok_or("Nothing to search for")?;
    let over = filter(root, globs)?;
    let stop = Arc::new(AtomicBool::new(false));
    let (tx, rx) = mpsc::channel();
    let (root, s) = (root.to_path_buf(), stop.clone());
    std::thread::spawn(move || {
        let (files, count, more) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicBool::new(false));
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2)).min(8);
        let mut w = walker(&root, all);
        // Not `overrides`: those would also find what `.gitignore` leaves out.
        w.filter_entry(move |e| wanted(e) && !over.matched(e.path(), e.file_type().is_some_and(|t| t.is_dir())).is_ignore());
        w.threads(threads).build_parallel().run(|| {
            let (re, tx, open, s, files, count, more, wake) = (re.clone(), tx.clone(), &open, &s, &files, &count, &more, &wake);
            Box::new(move |e| {
                use ignore::WalkState::{Continue, Quit};
                if s.load(Ordering::Relaxed) {
                    return Quit;
                }
                let Ok(e) = e else { return Continue };
                if !e.file_type().is_some_and(|t| t.is_file()) {
                    return Continue;
                }
                let path = e.into_path();
                let n = files.fetch_add(1, Ordering::Relaxed);
                let left = MAX_HITS.saturating_sub(count.load(Ordering::Relaxed));
                if left == 0 || n >= MAX_FILES {
                    more.store(true, Ordering::Relaxed);
                    return Quit;
                }
                let text = match open.iter().find(|o| o.0 == path) {
                    Some(o) => Some(o.1.clone()),
                    None => text_of(&path),
                };
                let found = text.map(|t| hits(&re, &t, left)).unwrap_or_default();
                if !found.is_empty() {
                    count.fetch_add(found.iter().map(|h| h.count).sum(), Ordering::Relaxed);
                    let _ = tx.send(Found::File(FileHits { path, hits: found }));
                    wake();
                }
                Continue
            })
        });
        let _ = tx.send(Found::Done { files: files.into_inner(), more: more.into_inner() || count.into_inner() >= MAX_HITS });
        wake();
    });
    Ok(Search { rx, stop })
}

// ------------------------------------------------------------ changes on disk

/// What is wrong with a name for a file, if anything.
pub fn check_name(name: &str) -> Result<(), String> {
    if name.is_empty() || name == "." || name == ".." {
        return Err("Type a name".into());
    }
    if name.contains('/') || name.contains('\0') {
        return Err("A name cannot contain “/”".into());
    }
    if name.len() > 255 {
        return Err("This name is too long".into());
    }
    Ok(())
}

/// A new, empty file. Never replaces one.
pub fn create_file(path: &Path) -> io::Result<()> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path).map(|_| ())
}

/// Rename without ever replacing what has the new name.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let (a, b) = (CString::new(from.as_os_str().as_bytes())?, CString::new(to.as_os_str().as_bytes())?);
    // SAFETY: two strings that end with a zero.
    let r = unsafe { libc::renameat2(libc::AT_FDCWD, a.as_ptr(), libc::AT_FDCWD, b.as_ptr(), libc::RENAME_NOREPLACE) };
    if r == 0 {
        return Ok(());
    }
    let e = io::Error::last_os_error();
    if !matches!(e.raw_os_error(), Some(libc::EINVAL | libc::ENOSYS)) {
        return Err(e);
    }
    // This disk cannot do both in one step (some network drives, exFAT). A
    // second name for a file fails if that is taken; folders are looked up.
    if std::fs::symlink_metadata(from)?.is_file() && std::fs::hard_link(from, to).is_ok() {
        return std::fs::remove_file(from);
    }
    if std::fs::symlink_metadata(to).is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(from, to)
}

/// Move something to the trash of the desktop.
pub fn trash(path: &Path) -> Result<(), String> {
    let out = std::process::Command::new("gio")
        .arg("trash")
        .arg("--")
        .arg(path)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| if e.kind() == io::ErrorKind::NotFound { "the program “gio” is needed for that (package glib2)".to_string() } else { e.to_string() })?;
    if out.status.success() {
        return Ok(());
    }
    let why = String::from_utf8_lossy(&out.stderr);
    Err(why.lines().last().unwrap_or("it did not work").rsplit(": ").next().unwrap_or_default().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("shirusu-files-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn query(text: &str) -> Query {
        Query { text: text.into(), ..Default::default() }
    }
    fn run(root: &Path, q: &Query, globs: &str, all: bool, open: Vec<(PathBuf, String)>) -> (Vec<(String, Vec<Hit>)>, usize, bool) {
        let s = search(root, q, globs, all, open, || {}).unwrap();
        let mut out = Vec::new();
        loop {
            match s.rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
                Found::File(f) => out.push((f.path.strip_prefix(root).unwrap().display().to_string(), f.hits)),
                Found::Done { files, more } => {
                    out.sort_by(|a, b| a.0.cmp(&b.0));
                    return (out, files, more);
                }
            }
        }
    }

    #[test]
    fn finds_in_all_kinds_of_files() {
        let d = dir("find");
        std::fs::create_dir_all(d.join(".git")).unwrap();
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join(".gitignore"), "out/\n").unwrap();
        std::fs::create_dir_all(d.join("out")).unwrap();
        std::fs::write(d.join("out/x.txt"), "needle").unwrap();
        std::fs::write(d.join(".git/x"), "needle").unwrap();
        std::fs::write(d.join("a.txt"), "one\r\n  two Needle needle\r\n\r\nneedle").unwrap();
        std::fs::write(d.join("src/latin.txt"), b"gr\xfcn needle\n").unwrap();
        std::fs::write(d.join("bin"), b"\0\0needle").unwrap();
        let mut wide = vec![0xff, 0xfe];
        wide.extend("é needle".encode_utf16().flat_map(u16::to_le_bytes));
        std::fs::write(d.join("wide.txt"), wide).unwrap();
        std::os::unix::fs::symlink(&d, d.join("loop")).unwrap();
        let (r, _, more) = run(&d, &query("needle"), "", false, vec![]);
        let names: Vec<_> = r.iter().map(|f| f.0.as_str()).collect();
        assert_eq!((names, more), (vec!["a.txt", "src/latin.txt", "wide.txt"], false));
        assert_eq!(r[0].1, [
            Hit { line: 2, col: 6, len: 6, text: "two Needle needle".into(), marks: vec![(4, 10), (11, 17)], count: 2, hash: r[0].1[0].hash, groups: r[0].1[0].groups.clone() },
            Hit { line: 4, col: 0, len: 6, text: "needle".into(), marks: vec![(0, 6)], count: 1, hash: r[0].1[1].hash, groups: r[0].1[1].groups.clone() },
        ]);
        assert_eq!((r[1].1[0].text.as_str(), r[1].1[0].col), ("grün needle", 5));
        assert_eq!(r[2].1[0].text, "é needle");
        // Ignored files on request, but never those of git itself.
        assert_eq!(run(&d, &query("needle"), "", true, vec![]).0.len(), 4);
        // Only some, and all but some.
        let names = |g: &str| run(&d, &query("needle"), g, false, vec![]).0.into_iter().map(|f| f.0).collect::<Vec<_>>();
        assert_eq!(names("a.*"), ["a.txt"]);
        assert_eq!(names("!*.txt"), Vec::<String>::new());
        assert_eq!(names("*.txt, !src/**"), ["a.txt", "wide.txt"]);
        // The text of an open tab counts, not the file.
        assert_eq!(run(&d, &query("needle"), "a.txt", false, vec![(d.join("a.txt"), "nothing".into())]).0.len(), 0);
        assert!(search(&d, &Query { regex: true, ..query("(") }, "", false, vec![], || {}).is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn long_lines_and_many_matches() {
        let re = query("x").build().unwrap().unwrap();
        let t = format!("{}x{}", "é".repeat(5000), "ü".repeat(5000));
        let h = hits(&re, &t, 100);
        assert_eq!((h[0].col, h[0].text.chars().count() < 320), (5000, true));
        assert_eq!(&h[0].text[h[0].marks[0].0..h[0].marks[0].1], "x");
        let re = Query { regex: true, ..query("b\\nc") }.build().unwrap().unwrap();
        let h = hits(&re, "a\nab\ncd\nb\nc", 100);
        assert_eq!(h.iter().map(|h| (h.line, h.col, h.len)).collect::<Vec<_>>(), [(2, 1, 3), (4, 0, 3)]);
        let d = dir("many");
        for i in 0..5 {
            std::fs::write(d.join(format!("{i}.txt")), "x x\n".repeat(5000)).unwrap();
        }
        let (r, _, more) = run(&d, &query("x"), "", false, vec![]);
        let n: usize = r.iter().flat_map(|f| &f.1).map(|h| h.marks.len()).sum();
        assert!(more && (MAX_HITS..MAX_HITS * 3).contains(&n), "{n}");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn nothing_is_ever_replaced() {
        let d = dir("names");
        std::fs::write(d.join("a"), "A").unwrap();
        std::fs::write(d.join("b"), "B").unwrap();
        assert!(create_file(&d.join("a")).is_err());
        assert_eq!(rename(&d.join("a"), &d.join("b")).unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        std::fs::create_dir(d.join("empty")).unwrap();
        std::fs::create_dir(d.join("full")).unwrap();
        assert!(rename(&d.join("full"), &d.join("empty")).is_err());
        assert_eq!((std::fs::read(d.join("a")).unwrap(), std::fs::read(d.join("b")).unwrap()), (b"A".to_vec(), b"B".to_vec()));
        rename(&d.join("a"), &d.join("c")).unwrap();
        assert!(!d.join("a").exists() && d.join("c").exists());
        for bad in ["", ".", "..", "a/b", "a\0"] {
            assert!(check_name(bad).is_err());
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
