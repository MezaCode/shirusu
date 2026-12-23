//! Replacing in many files at once. A file is only touched if it still is what
//! the preview showed and can be written back exactly, and all of it can be
//! taken back.

use crate::document::Document;
use crate::fileio::{self, Stamp};
use crate::files::{self, Hit};
use crate::search::{self, Query, SearchState};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// The most that is kept to take it back.
const KEEP: usize = 512 << 20;

pub struct Changed {
    path: PathBuf,
    old: Vec<u8>,
    /// As it was after replacing.
    now: Option<Stamp>,
}

impl Changed {
    /// The file or a folder it is in has another name now.
    pub fn renamed(&mut self, moved: impl Fn(&Path) -> Option<PathBuf>) {
        if let Some(p) = moved(&self.path) {
            self.path = p;
        }
    }
}

#[derive(Default)]
pub struct Report {
    pub changed: Vec<Changed>,
    /// How many matches were replaced.
    pub count: usize,
    /// Files left alone, and why.
    pub skipped: Vec<(PathBuf, String)>,
}

/// Replace in one file on disk.
fn one(path: &Path, query: &Query, with: &str, shown: &[Hit]) -> Result<(usize, Changed), String> {
    let say = |e: std::io::Error| e.to_string();
    let before = fileio::stamp(path);
    let (old, _) = fileio::read_regular(path, 1 << 30).map_err(say)?;
    let l = fileio::decode(&old, None);
    let whole = !l.decode_errors && fileio::encode(&l.text, l.encoding, l.bom, l.eol).is_ok_and(|b| b == old);
    if !whole {
        return Err(if l.mixed_eol { "it has different kinds of line endings" } else { "not all of it is text" }.into());
    }
    let re = query.build()?.ok_or("nothing to search for")?;
    if files::hits(&re, &l.text, files::MAX_HITS) != shown {
        return Err("it changed since the search".into());
    }
    let mut d = Document::from_text(l.text, None, String::new());
    let mut s = SearchState::new(query.clone(), with.into());
    let n = search::replace_all(&mut s, &mut d);
    let new = fileio::encode(&d.rope.to_string(), l.encoding, l.bom, l.eol).map_err(|e| e.to_string())?;
    if before.is_none() || fileio::stamp(path) != before {
        return Err("it changed since the search".into());
    }
    let now = fileio::write_if(path, &new, Some(before)).map_err(|e| e.to_string())?;
    Ok((n, Changed { path: path.to_path_buf(), old, now }))
}

/// Replace in files on disk, in the background.
pub fn start(files: Vec<(PathBuf, Vec<Hit>)>, query: Query, with: String, done: impl FnOnce() + Send + 'static) -> mpsc::Receiver<Report> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut r = Report::default();
        let mut kept = 0;
        for (p, shown) in files {
            if kept > KEEP {
                r.skipped.push((p, "it would be too much to take back".into()));
                continue;
            }
            match one(&p, &query, &with, &shown) {
                Ok((n, c)) => {
                    kept += c.old.len();
                    r.count += n;
                    r.changed.push(c);
                }
                Err(e) => r.skipped.push((p, e)),
            }
        }
        let _ = tx.send(r);
        done();
    });
    rx
}

/// Put the old files back, except those that were changed since. What could not
/// be written is in `changed`, to try again.
pub fn undo(changed: Vec<Changed>) -> Report {
    let mut r = Report::default();
    for c in changed {
        if fileio::stamp(&c.path) != c.now {
            r.skipped.push((c.path, "it was changed since".into()));
            continue;
        }
        match fileio::write_atomic(&c.path, &c.old) {
            Ok(_) => r.count += 1,
            Err(e) => {
                r.skipped.push((c.path.clone(), e.to_string()));
                r.changed.push(c);
            }
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_or_not_at_all() {
        let d = std::env::temp_dir().join(format!("shirusu-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let q = Query { text: r"f(o+)\b".into(), case: true, whole_word: false, regex: true };
        let re = q.build().unwrap().unwrap();
        let utf16: Vec<u8> = [0xFF, 0xFE].into_iter().chain("é foo\r\nfoo".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let utf16_new: Vec<u8> = [0xFF, 0xFE].into_iter().chain("é oo!\r\noo!".encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let all: [(&str, Vec<u8>, Option<Vec<u8>>); 7] = [
            ("plain", b"a foo b\nfood foo".to_vec(), Some(b"a oo! b\nfood oo!".to_vec())),
            ("crlf", b"foo\r\nx\r\n".to_vec(), Some(b"oo!\r\nx\r\n".to_vec())),
            ("bom", b"\xEF\xBB\xBFfoo\n".to_vec(), Some(b"\xEF\xBB\xBFoo!\n".to_vec())),
            ("utf16", utf16, Some(utf16_new)),
            ("mixed", b"foo\r\nfoo\n".to_vec(), None),
            ("broken", b"foo \xFF\xC3 \x80\x81 foo\n\xE2\x82".to_vec(), None),
            ("stale", b"foo\n".to_vec(), None),
        ];
        let mut files = Vec::new();
        for (name, b, _) in &all {
            std::fs::write(d.join(name), b).unwrap();
            let l = fileio::decode(b, None);
            files.push((d.join(name), files::hits(&re, &l.text, files::MAX_HITS)));
        }
        std::fs::write(d.join("stale"), "foo\nfoo\n").unwrap();
        files.push((d.join("gone"), Vec::new()));
        let r = start(files, q, "$1!".into(), || {}).recv().unwrap();
        for (name, old, new) in &all {
            let now = std::fs::read(d.join(name)).unwrap();
            // Bytes that are no UTF-8 may be another encoding, and then come back whole.
            if *name == "broken" && now != *old {
                assert!(now.windows(3).filter(|w| w == b"oo!").count() == 2);
                continue;
            }
            assert_eq!(now, if *name == "stale" { b"foo\nfoo\n".to_vec() } else { new.clone().unwrap_or(old.clone()) }, "{name}");
        }
        assert!(r.skipped.len() >= 3 && !d.join("gone").exists(), "{:?}", r.skipped);
        // Taken back, but not where somebody went on.
        std::fs::write(d.join("crlf"), "mine").unwrap();
        let u = undo(r.changed);
        assert_eq!(u.skipped.len(), 1);
        for (name, old, _) in &all {
            let want = match *name {
                "stale" => b"foo\nfoo\n".to_vec(),
                "crlf" => b"mine".to_vec(),
                _ => old.clone(),
            };
            assert_eq!(std::fs::read(d.join(name)).unwrap(), want, "{name}");
        }
        std::fs::remove_dir_all(&d).unwrap();
    }
}
