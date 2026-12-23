//! Markdown reading view: the document shown formatted, the way Obsidian's
//! reading view shows it.
//!
//! `mddom` turns the text into a tree, `mdview` draws it, `mdmedia` loads
//! pictures and draws formulas and diagrams. This file finds the files that
//! notes point to and decides what may happen with them.

use crate::document::Document;
use crate::mddom::percent_decode;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// URL scheme of translated wiki links; clicks on it are handled by the app.
pub const NOTE_SCHEME: &str = "shirusu-note:";

pub const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];

pub fn is_note(p: &Path) -> bool {
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    matches!(ext.as_str(), "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdx")
}

pub fn is_markdown(doc: &Document) -> bool {
    if matches!(doc.hl.syntax.as_deref(), Some("Markdown" | "MultiMarkdown")) {
        return true;
    }
    doc.path
        .as_ref()
        .and_then(|p| p.extension())
        .map(|e| e.to_string_lossy().to_lowercase())
        .is_some_and(|e| matches!(e.as_str(), "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdx"))
}

/// Lists and quotes nested absurdly deep on one line (`- - - - …`) take the
/// renderer seconds: escape the markers past a sane depth.
pub fn limit_nesting(line: &str) -> String {
    const MAX: usize = 32;
    let (mut depth, mut i) = (0, 0);
    let b = line.as_bytes();
    while i < b.len() {
        let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let marker = match b[i] {
            b' ' | b'\t' => {
                i += 1;
                continue;
            }
            b'>' => 1,
            b'-' | b'*' | b'+' if matches!(b.get(i + 1), Some(b' ' | b'\t')) => 1,
            _ if digits > 0 && matches!(b.get(i + digits), Some(b'.' | b')')) && matches!(b.get(i + digits + 1), Some(b' ' | b'\t')) => digits + 1,
            _ => break,
        };
        depth += 1;
        if depth > MAX {
            return format!("{}\\{}", &line[..i], &line[i..]);
        }
        i += marker;
    }
    line.to_string()
}

/// YAML front matter as (key, value) pairs, and the text after it.
pub fn front_matter(text: &str) -> (Vec<(String, String)>, &str) {
    let Some(rest) = text.strip_prefix("---\n").or_else(|| text.strip_prefix("---\r\n")) else {
        return (Vec::new(), text);
    };
    let Some(end) = rest.find("\n---").filter(|&e| rest[e + 4..].starts_with(['\n', '\r']) || rest.len() == e + 4) else {
        return (Vec::new(), text);
    };
    let yaml = &rest[..end];
    let body = rest[end + 4..].trim_start_matches(['\r', '\n']);
    // Only if it really is a list of `key: value`. Otherwise the lines are
    // ordinary text between two rules, and must be shown.
    let mut props: Vec<(String, String)> = Vec::new();
    let clean = |v: &str| v.trim().trim_matches(['"', '\'']).to_string();
    for l in yaml.lines() {
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        let key = (!l.starts_with([' ', '\t', '-'])).then(|| l.split_once(':')).flatten();
        match (key, props.last_mut()) {
            (Some((k, v)), _) if v.is_empty() || v.starts_with([' ', '\t']) => {
                let v = v.trim();
                let list = v.strip_prefix('[').and_then(|v| v.strip_suffix(']'));
                props.push((clean(k), clean(list.unwrap_or(v))));
            }
            // More of the value before: a list, nested keys, or long text.
            (_, Some(last)) if l.starts_with([' ', '\t', '-']) => {
                if matches!(last.1.as_str(), "|" | ">" | "|-" | ">-" | "|+" | ">+") {
                    last.1.clear();
                }
                let item = t.strip_prefix("- ");
                if !last.1.is_empty() {
                    last.1.push_str(if item.is_some() || t.contains(": ") { ", " } else { " " });
                }
                last.1.push_str(&clean(item.unwrap_or(t)));
            }
            _ => return (Vec::new(), text),
        }
    }
    (props, body)
}

/// The names of all files in some folders and below them. Listing takes long
/// when a folder is large or far away: the first time it is done at once, and
/// later on a thread, while the old list is used.
#[derive(Clone, Default)]
pub struct Folders(Arc<Mutex<Lists>>);

#[derive(Default)]
struct Lists {
    names: HashMap<PathBuf, Arc<HashMap<String, PathBuf>>>,
    /// Being listed again; true: once more after that.
    busy: HashMap<PathBuf, bool>,
    /// Rises when a list is new.
    generation: u64,
}

impl Folders {
    pub fn generation(&self) -> u64 {
        self.0.lock().unwrap().generation
    }

    fn get(&self, root: &Path, list: bool) -> Option<Arc<HashMap<String, PathBuf>>> {
        let mut l = self.0.lock().unwrap();
        if !l.names.contains_key(root) {
            if !list || l.names.len() >= MAX_INDEXES {
                return None;
            }
            l.names.insert(root.to_path_buf(), Arc::new(vault_index(root)));
        }
        l.names.get(root).cloned()
    }

    /// Another page: lists of folders it may not need.
    pub fn tidy(&self) {
        let mut l = self.0.lock().unwrap();
        if l.names.len() >= MAX_INDEXES {
            l.names.clear();
        }
    }

    /// List them all again, without waiting for it.
    pub fn refresh(&self, ctx: &eframe::egui::Context) {
        let mut l = self.0.lock().unwrap();
        let roots: Vec<PathBuf> = l.names.keys().cloned().collect();
        for root in roots {
            if let Some(again) = l.busy.get_mut(&root) {
                *again = true;
                continue;
            }
            l.busy.insert(root.clone(), false);
            let (all, ctx) = (self.0.clone(), ctx.clone());
            std::thread::spawn(move || loop {
                let new = vault_index(&root);
                let mut l = all.lock().unwrap();
                let mut changed = false;
                if let Some(old) = l.names.get_mut(&root)
                    && **old != new
                {
                    *old = Arc::new(new);
                    l.generation += 1;
                    changed = true;
                }
                let done = !l.busy.get_mut(&root).is_some_and(std::mem::take);
                if done {
                    l.busy.remove(&root);
                }
                // Not while the lock is held: the window may be waiting for it.
                drop(l);
                if changed {
                    ctx.request_repaint();
                }
                if done {
                    return;
                }
            });
        }
    }
}

/// Finds files next to the note, or anywhere in its Obsidian vault.
#[derive(Clone)]
pub struct Resolver {
    base: Option<PathBuf>,
    /// Shared by all notes shown on a page.
    folders: Folders,
    /// List folders that are not known yet.
    list: bool,
}

/// Folders listed for one page. Listing takes a while when they are large.
const MAX_INDEXES: usize = 6;

impl Resolver {
    pub fn new(base: Option<&Path>) -> Self {
        Resolver { base: base.map(Path::to_path_buf), folders: Folders::default(), list: true }
    }

    pub fn with(base: Option<&Path>, folders: &Folders, list: bool) -> Self {
        Resolver { base: base.map(Path::to_path_buf), folders: folders.clone(), list }
    }

    /// The same for a note in another folder.
    pub fn at(&self, base: Option<&Path>) -> Self {
        Resolver { base: base.map(Path::to_path_buf), folders: self.folders.clone(), list: self.list }
    }

    pub fn note(&mut self, target: &str, from: Option<&Path>) -> Option<PathBuf> {
        let target = target.split('#').next()?.trim();
        if target.is_empty() {
            return from.map(Path::to_path_buf);
        }
        // `Release 1.2` has no extension, although it looks like it.
        let with_ext = format!("{target}.md");
        if Path::new(target).extension().is_some() {
            self.find(target).or_else(|| self.find(&with_ext))
        } else {
            self.find(&with_ext).or_else(|| self.find(target))
        }
    }

    pub fn find(&mut self, target: &str) -> Option<PathBuf> {
        let base = self.base.clone()?;
        let p = Path::new(target);
        let direct = if p.is_absolute() { p.to_path_buf() } else { base.join(p) };
        if direct.is_file() {
            return Some(direct);
        }
        let name = p.file_name()?.to_string_lossy().to_lowercase();
        let root = vault_root(&base).unwrap_or(base);
        self.folders.get(&root, self.list)?.get(&name).filter(|p| p.is_file()).cloned()
    }

    /// A picture, as it is written on a page.
    pub fn picture(&mut self, target: &str) -> Option<PathBuf> {
        let found = self.find(target).or_else(|| self.find(&percent_decode(target)));
        // `/images/x.png` usually means the project's top folder.
        found.or_else(|| {
            let rel = target.strip_prefix('/')?;
            let above = |rel: &str| self.base.as_ref()?.ancestors().take(8).map(|d| d.join(rel)).find(|p| p.is_file());
            above(rel).or_else(|| above(&percent_decode(rel)))
        })
    }
}

/// The folder holding `.obsidian`, at or above `dir`.
fn vault_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors().find(|d| d.join(".obsidian").is_dir()).map(Path::to_path_buf)
}

/// File names in the vault (or just the note's folder tree), lower-cased.
fn vault_index(root: &Path) -> HashMap<String, PathBuf> {
    let root = root.to_path_buf();
    let mut map = HashMap::new();
    let mut stack = vec![root];
    let mut seen = 0;
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            seen += 1;
            if seen > 20_000 {
                return map;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || name == "node_modules" {
                continue;
            }
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else {
                map.entry(name.to_lowercase()).or_insert(p);
            }
        }
    }
    map
}

/// What a link in the reading view leads to.
#[derive(Debug, PartialEq)]
pub enum Link {
    /// A web page or mail address.
    Web(String),
    /// A Markdown file, opened in the editor.
    /// `.1`: the heading or block to show.
    Note(PathBuf, String),
    /// Another file. `runnable`: opening it could run code.
    File { path: PathBuf, runnable: bool },
    /// Some other kind of address (`smb:`, `steam:`...).
    Other(String),
    Missing(String),
}

pub fn link_target(url: &str, from: Option<&Path>) -> Link {
    if let Some(target) = url.strip_prefix(NOTE_SCHEME) {
        let target = &percent_decode(target);
        return match resolve_note(target, from) {
            Some(p) => local(p, target),
            None => Link::Missing(target.to_string()),
        };
    }
    let lower = url.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|s| lower.starts_with(s)) {
        return Link::Web(url.to_string());
    }
    let path = match file_url(url) {
        Some(Some(p)) => PathBuf::from(percent_decode(p.split(['#', '?']).next().unwrap_or(""))),
        Some(None) => return Link::Missing(url.to_string()),
        None => {
            let scheme = url.split(':').next().unwrap_or("");
            let has_scheme = url.contains(':')
                && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
                && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
            if has_scheme {
                return Link::Other(url.to_string());
            }
            // A relative link to a file next to this one.
            let rel = percent_decode(url.split(['#', '?']).next().unwrap_or(""));
            match from.and_then(|f| f.parent()) {
                Some(d) => d.join(rel),
                None => return Link::Missing(url.to_string()),
            }
        }
    };
    if path.exists() { local(path, url) } else { Link::Missing(url.to_string()) }
}

/// The path in a `file:` address, however it is written: `file:/x`,
/// `FILE:///x`, `file://localhost/x`. `Some(None)`: on another computer.
pub fn file_url(url: &str) -> Option<Option<&str>> {
    let rest = url.get(..5).filter(|s| s.eq_ignore_ascii_case("file:")).map(|_| &url[5..])?;
    let Some(rest) = rest.strip_prefix("//") else { return Some(rest.starts_with('/').then_some(rest)) };
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    Some((path.starts_with('/') && (host.is_empty() || host.eq_ignore_ascii_case("localhost"))).then_some(path))
}

fn local(path: PathBuf, url: &str) -> Link {
    use std::os::unix::fs::PermissionsExt;
    // Judge the real file, not the name of a symlink to it.
    let real = std::fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
    let ext = real.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if matches!(ext.as_str(), "md" | "markdown" | "mdown" | "mkd" | "mkdn" | "mdx") {
        let anchor = url.split_once('#').map(|(_, a)| percent_decode(a)).unwrap_or_default();
        return Link::Note(path, anchor);
    }
    let Ok(meta) = std::fs::metadata(&real) else { return Link::Missing(path.display().to_string()) };
    const SAFE: &[&str] = &[
        "pdf", "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "avif", "txt", "csv", "json", "mp3", "flac", "ogg",
        "opus", "wav", "mp4", "mkv", "webm", "mov", "epub", "odt", "ods", "odp", "docx", "xlsx", "pptx",
    ];
    let safe = meta.is_dir() || meta.is_file() && meta.permissions().mode() & 0o111 == 0 && SAFE.contains(&ext.as_str());
    Link::File { path: real, runnable: !safe }
}

// ------------------------------------------------------------------ images

pub const MAX_IMAGE_BYTES: u64 = 64 << 20;
pub const MAX_PIXELS: u64 = 100_000_000;

/// The file a `[[wiki link]]` points to: `Note`, `Note.md`, `folder/Note`, `Note#Heading`.
pub fn resolve_note(target: &str, from: Option<&Path>) -> Option<PathBuf> {
    Resolver::new(from.and_then(Path::parent)).note(target, from)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_are_sorted_by_risk() {
        use std::os::unix::fs::PermissionsExt;
        let d = std::env::temp_dir().join(format!("shirusu-links-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for f in ["a.md", "b.pdf", "c.desktop", "run.txt", "d.html"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        std::fs::set_permissions(d.join("run.txt"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let _ = std::os::unix::fs::symlink(d.join("c.desktop"), d.join("nice.pdf"));
        let d = std::fs::canonicalize(&d).unwrap();
        let go = |u: &str| link_target(u, Some(&d.join("note.md")));
        assert_eq!(go("https://example.org"), Link::Web("https://example.org".into()));
        assert_eq!(go("a.md#x"), Link::Note(d.join("a.md"), "x".into()));
        assert_eq!(go("b.pdf"), Link::File { path: d.join("b.pdf"), runnable: false });
        for f in ["c.desktop", "run.txt", "d.html", "nice.pdf"] {
            assert!(matches!(go(f), Link::File { runnable: true, .. }), "{f}");
        }
        assert_eq!(go("smb://evil/x"), Link::Other("smb://evil/x".into()));
        assert_eq!(go("javascript:x"), Link::Other("javascript:x".into()));
        assert!(matches!(go("nope.pdf"), Link::Missing(_)));
        assert!(matches!(go(&format!("{NOTE_SCHEME}c.desktop")), Link::File { runnable: true, .. }));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn front_matter_hides_nothing() {
        let props = |t: &str| front_matter(t).0;
        let p = |k: &str, v: &str| (k.to_string(), v.to_string());
        assert_eq!(props("---\ntitle: \"A: b\"\ntags: [x, y]\nl:\n  - 1\n  - 2\nn:\n  k: v\nd: |\n  long\n  text\n---\nz"), vec![p("title", "A: b"), p("tags", "x, y"), p("l", "1, 2"), p("n", "k: v"), p("d", "long text")]);
        // Text between two rules is text.
        for t in ["---\njust text\n---\nz", "---\na: b\nand text\n---\n", "---\nhttp://x\n---\n"] {
            assert_eq!(front_matter(t), (vec![], t));
        }
    }

    #[test]
    fn deep_nesting_is_cut() {
        assert_eq!(limit_nesting("- a - b"), "- a - b");
        let t = limit_nesting(&"- ".repeat(5000));
        assert!(t.contains("\\-") && t.starts_with(&"- ".repeat(32)));
    }

    #[test]
    fn resolves_images_and_notes() {
        let dir = std::env::temp_dir().join(format!("shirusu-md-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".obsidian")).unwrap();
        std::fs::create_dir_all(dir.join("attachments")).unwrap();
        std::fs::create_dir_all(dir.join("notes")).unwrap();
        std::fs::write(dir.join("attachments/pic one.png"), b"x").unwrap();
        std::fs::write(dir.join("notes/Target.md"), b"x").unwrap();
        let note = dir.join("notes/Here.md");
        let pic = dir.join("attachments/pic one.png");
        let mut r = Resolver::new(note.parent());
        assert_eq!(r.find("pic one.png"), Some(pic.clone()));
        assert!(r.find("../attachments/pic one.png").is_some());
        assert_eq!(resolve_note("Target#Part", Some(&note)), Some(dir.join("notes/Target.md")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
