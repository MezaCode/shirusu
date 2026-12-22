//! Settings, session restore with unsaved-work backups, single-instance
//! handoff and a tiny file watcher.

use crate::document::{DiskChange, Document};
use crate::editor::EditorConfig;
use crate::fileio::{self, Eol, Stamp};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Duration;

fn config_dir() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("shirusu")
}

fn state_dir() -> PathBuf {
    dirs::state_dir().or_else(dirs::data_local_dir).unwrap_or_else(|| PathBuf::from(".")).join("shirusu")
}

// ------------------------------------------------------------------ settings

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Settings {
    pub editor: EditorConfig,
    pub restore_session: bool,
    pub ui_font_size: f32,
    pub show_status_bar: bool,
    pub show_toolbar: bool,
    /// Per-language formatter command lines, e.g. `"Python": ["black", "-q", "-"]`.
    /// `["builtin"]` always uses Shirusu's own formatter. `{file}` is the file's path.
    pub formatters: std::collections::BTreeMap<String, Vec<String>>,
    /// Folders whose own formatter programs and scripts Beautify may run.
    pub trusted_folders: Vec<PathBuf>,
    /// Load pictures from the web in the Markdown reading view without asking.
    pub web_images: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            editor: EditorConfig::default(),
            restore_session: true,
            ui_font_size: 13.5,
            show_status_bar: true,
            show_toolbar: true,
            formatters: Default::default(),
            trusted_folders: Vec::new(),
            web_images: false,
        }
    }
}

impl Settings {
    /// The settings, and what is wrong with the file if it cannot be used.
    pub fn load() -> (Settings, Option<String>) {
        match std::fs::read_to_string(config_dir().join("settings.json")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Settings::default(), None),
            Err(e) => (Settings::default(), Some(e.to_string())),
            Ok(t) => match serde_json::from_str(&t) {
                Ok(s) => (s, None),
                Err(e) => (Settings::default(), Some(e.to_string())),
            },
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

// ------------------------------------------------------------------ session

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<TabState>,
    pub active: usize,
    pub recent: Vec<PathBuf>,
    pub untitled_counter: usize,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct TabState {
    #[serde(with = "any_path")]
    pub path: Option<PathBuf>,
    pub untitled_name: String,
    /// Backup of unsaved text, relative to the backup folder.
    pub backup: Option<String>,
    /// The file as it was when the text was read from it.
    #[serde(default)]
    pub stamp: Option<Stamp>,
    pub cursor: usize,
    pub anchor: usize,
    pub scroll_line: usize,
    pub encoding: String,
    pub bom: bool,
    pub eol: Eol,
    pub syntax: Option<String>,
    pub syntax_locked: bool,
}

/// Paths as text, or as raw bytes when they are not valid UTF-8.
mod any_path {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::os::unix::ffi::{OsStrExt, OsStringExt};
    use std::path::PathBuf;

    #[derive(Serialize, Deserialize)]
    #[serde(untagged)]
    enum Repr {
        Text(String),
        Bytes(Vec<u8>),
    }

    pub fn serialize<S: Serializer>(p: &Option<PathBuf>, s: S) -> Result<S::Ok, S::Error> {
        p.as_ref()
            .map(|p| match p.to_str() {
                Some(t) => Repr::Text(t.into()),
                None => Repr::Bytes(p.as_os_str().as_bytes().to_vec()),
            })
            .serialize(s)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<PathBuf>, D::Error> {
        Ok(Option::<Repr>::deserialize(d)?.map(|r| match r {
            Repr::Text(t) => PathBuf::from(t),
            Repr::Bytes(b) => PathBuf::from(std::ffi::OsString::from_vec(b)),
        }))
    }
}

/// What `Store::load` found.
#[derive(Default)]
pub struct Restored {
    pub docs: Vec<Document>,
    pub active: usize,
    pub recent: Vec<PathBuf>,
    pub untitled_counter: usize,
    /// Something the user should know about.
    pub notice: Option<String>,
}

/// One window's session folder. A lock keeps every running window in its own
/// folder, so windows never touch each other's backups.
pub struct Store {
    dir: PathBuf,
    /// Held for as long as the window runs.
    lock: Option<File>,
    /// The main window: restores tabs and takes files from later launches.
    pub primary: bool,
    listening: bool,
    /// Document id -> (revision, backup file) already written.
    backed: HashMap<u64, (u64, String)>,
    /// Tabs whose backup could not be read. Kept, so nothing is thrown away.
    unreadable: Vec<TabState>,
    /// Folders of closed windows whose tabs we took over: removed once saved.
    adopted: Vec<Adopted>,
}

struct Adopted {
    dir: PathBuf,
    files: Vec<String>,
    _lock: File,
}

fn private_dir(p: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(p)?;
    std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o700))
}

/// Lock a session folder, or `None` if another window has it.
fn lock_dir(dir: &Path) -> Option<File> {
    private_dir(dir).ok()?;
    private_dir(&dir.join("backup")).ok()?;
    let f = File::options().create(true).truncate(false).write(true).open(dir.join("lock")).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

impl Store {
    pub fn open() -> Store {
        Self::open_in(state_dir())
    }

    fn open_in(root: PathBuf) -> Store {
        let make = |dir, lock, primary| Store {
            dir,
            lock,
            primary,
            listening: false,
            backed: HashMap::new(),
            unreadable: Vec::new(),
            adopted: Vec::new(),
        };
        if let Some(l) = lock_dir(&root) {
            return make(root, Some(l), true);
        }
        for n in 1..1000 {
            let dir = root.join("windows").join(n.to_string());
            // Folders with a session belong to a closed window; the main
            // window picks those up.
            if dir.join("session.json").exists() {
                continue;
            }
            if let Some(l) = lock_dir(&dir) {
                return make(dir, Some(l), false);
            }
        }
        // No usable folder: saving will report errors, so quitting asks first.
        make(root.join("unavailable"), None, false)
    }

    /// Restore the last session. Without `all`, only tabs with unsaved work.
    pub fn load(&mut self, all: bool) -> Restored {
        let mut out = Restored { untitled_counter: 1, ..Default::default() };
        if !self.primary {
            if let Ok(t) = std::fs::read_to_string(state_dir().join("session.json")) {
                out.recent = serde_json::from_str::<Session>(&t).map(|s| s.recent).unwrap_or_default();
            }
            return out;
        }
        let dir = self.dir.clone();
        let (session, damaged) = read_session(&dir);
        if damaged {
            out.notice = Some("The saved session was damaged. Unsaved text was recovered from its backups.".into());
        }
        for (i, t) in session.tabs.iter().enumerate() {
            if !all && t.backup.is_none() {
                continue;
            }
            match restore_tab(&dir, t) {
                Ok(Some(d)) => {
                    if i == session.active {
                        out.active = out.docs.len();
                    }
                    if let Some(b) = &t.backup {
                        self.backed.insert(d.id, (d.revision, b.clone()));
                    }
                    out.docs.push(d);
                }
                Ok(None) => {}
                Err(e) => {
                    out.notice = Some(format!("A backup of unsaved text could not be read ({e}). It was kept in {}", dir.join("backup").display()));
                    self.unreadable.push(t.clone());
                }
            }
        }
        for (name, d) in orphans(&dir, &session) {
            self.backed.insert(d.id, (d.revision, name));
            out.docs.push(d);
        }
        // Unsaved work left behind by other windows that are closed now.
        if let Ok(rd) = std::fs::read_dir(dir.join("windows")) {
            for w in rd.flatten().map(|e| e.path()) {
                let Some(lock) = lock_dir(&w) else { continue };
                let (session, _) = read_session(&w);
                let mut files = Vec::new();
                for t in session.tabs.iter().filter(|t| t.backup.is_some()) {
                    if let Ok(Some(d)) = restore_tab(&w, t) {
                        files.extend(t.backup.clone());
                        out.docs.push(d);
                    }
                }
                for (name, d) in orphans(&w, &session) {
                    files.push(name);
                    out.docs.push(d);
                }
                self.adopted.push(Adopted { dir: w, files, _lock: lock });
            }
        }
        out.recent = session.recent;
        out.untitled_counter = session.untitled_counter.max(1);
        out
    }

    /// Unsaved text of this document is safely in a backup.
    pub fn is_backed_up(&self, d: &Document) -> bool {
        self.backed.get(&d.id).is_some_and(|(r, _)| *r == d.revision)
    }

    /// Save the session. Dirty documents get their text backed up so nothing
    /// is lost when the window closes, like Notepad++'s session snapshot.
    /// Old backups are deleted only after the new session is on disk.
    pub fn save(&mut self, docs: &[Document], active: usize, recent: &[PathBuf], untitled_counter: usize) -> std::io::Result<()> {
        if self.lock.is_none() {
            return Err(std::io::Error::other("the session folder is not available"));
        }
        let backups = self.dir.join("backup");
        let mut tabs = Vec::new();
        let mut new_active = 0;
        let mut kept = HashMap::new();
        let mut stale = Vec::new();
        for (i, d) in docs.iter().enumerate() {
            // Untitled empty tabs are not worth keeping.
            if d.path.is_none() && d.len_chars() == 0 {
                continue;
            }
            let mut backup = None;
            if !d.pending_load && d.load_error.is_none() && (d.is_dirty() || d.path.is_none()) {
                let name = match self.backed.get(&d.id) {
                    Some((r, name)) if *r == d.revision => name.clone(),
                    old => {
                        let name = format!("{}.txt", fileio::random_name());
                        fileio::write_private(&backups.join(&name), d.rope.to_string().as_bytes())?;
                        stale.extend(old.map(|(_, n)| n.clone()));
                        self.backed.insert(d.id, (d.revision, name.clone()));
                        name
                    }
                };
                kept.insert(d.id, (d.revision, name.clone()));
                backup = Some(name);
            }
            if i == active {
                new_active = tabs.len();
            }
            tabs.push(TabState {
                path: d.path.clone(),
                untitled_name: d.untitled_name.clone(),
                backup,
                stamp: d.disk_stamp,
                cursor: d.cursor,
                anchor: d.anchor,
                scroll_line: d.scroll_line,
                encoding: d.encoding.name().into(),
                bom: d.bom,
                eol: d.eol,
                syntax: d.hl.syntax.clone(),
                syntax_locked: d.syntax_locked,
            });
        }
        tabs.extend(self.unreadable.iter().cloned());
        let recent = recent.iter().filter(|p| p.to_str().is_some()).cloned().collect();
        let s = Session { tabs, active: new_active, recent, untitled_counter };
        let t = serde_json::to_string_pretty(&s).map_err(std::io::Error::other)?;
        fileio::write_private(&self.dir.join("session.json"), t.as_bytes())?;

        // Backups of documents that were saved or closed.
        stale.extend(self.backed.iter().filter(|(id, _)| !kept.contains_key(id)).map(|(_, (_, n))| n.clone()));
        for n in stale {
            let _ = std::fs::remove_file(backups.join(n));
        }
        self.backed = kept;
        for a in self.adopted.drain(..) {
            for f in &a.files {
                let _ = std::fs::remove_file(a.dir.join("backup").join(f));
            }
            // Only empty folders go: a backup we could not read stays.
            if std::fs::remove_dir(a.dir.join("backup")).is_ok() {
                let _ = std::fs::remove_file(a.dir.join("session.json"));
                let _ = std::fs::remove_file(a.dir.join("lock"));
                let _ = std::fs::remove_dir(&a.dir);
            }
        }
        Ok(())
    }

    pub fn has_adopted(&self) -> bool {
        self.adopted.iter().any(|a| !a.files.is_empty())
    }

    /// Take files from later launches (main window only).
    pub fn listen(&mut self) -> Option<UnixListener> {
        if !self.primary {
            return None;
        }
        let p = socket_path();
        // Holding the lock, so a socket already there is a leftover.
        let _ = std::fs::remove_file(&p);
        let l = UnixListener::bind(&p).ok()?;
        self.listening = true;
        Some(l)
    }
}

impl Drop for Store {
    fn drop(&mut self) {
        if self.listening {
            let _ = std::fs::remove_file(socket_path());
        }
        if !self.primary && self.lock.is_some() {
            // Nothing unsaved: leave no folder behind.
            if std::fs::remove_dir(self.dir.join("backup")).is_ok() {
                let _ = std::fs::remove_file(self.dir.join("session.json"));
                let _ = std::fs::remove_file(self.dir.join("lock"));
                let _ = std::fs::remove_dir(&self.dir);
            }
        }
    }
}

/// The session in a folder, and whether it was damaged. A damaged file is set
/// aside instead of being overwritten.
fn read_session(dir: &Path) -> (Session, bool) {
    let p = dir.join("session.json");
    match std::fs::read(&p) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Session::default(), false),
        Err(_) => (Session::default(), true),
        Ok(b) => match serde_json::from_slice(&b) {
            Ok(s) => (s, false),
            Err(_) => {
                let _ = std::fs::rename(&p, dir.join(format!("session.damaged-{}.json", fileio::random_name())));
                (Session::default(), true)
            }
        },
    }
}

fn read_backup(dir: &Path, name: &str) -> std::io::Result<String> {
    if name.contains('/') || name == ".." {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    std::fs::read_to_string(dir.join("backup").join(name))
}

/// Backups no session mentions (the session file was damaged, or we crashed
/// before it was written), as untitled tabs.
fn orphans(dir: &Path, session: &Session) -> Vec<(String, Document)> {
    let Ok(rd) = std::fs::read_dir(dir.join("backup")) else { return Vec::new() };
    let mut out = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !name.ends_with(".txt") || session.tabs.iter().any(|t| t.backup.as_deref() == Some(&name)) {
            continue;
        }
        if let Ok(text) = read_backup(dir, &name) {
            let mut d = Document::from_text(text, None, format!("recovered {}", out.len() + 1));
            d.force_dirty = true;
            out.push((name, d));
        }
    }
    out
}

/// Rebuild one tab. Files are read lazily when their tab is shown.
fn restore_tab(dir: &Path, t: &TabState) -> std::io::Result<Option<Document>> {
    let mut d = if let Some(b) = &t.backup {
        let mut d = Document::from_text(read_backup(dir, b)?, t.path.clone(), t.untitled_name.clone());
        if let Some(p) = &t.path {
            // Changed by someone else while we were closed?
            let now = fileio::stamp(p);
            d.disk_stamp = t.stamp;
            d.disk_changed = match now {
                _ if now == t.stamp => None,
                Some(_) => Some(DiskChange::Modified),
                None => Some(DiskChange::Deleted),
            };
        }
        // Unsaved work: dirty.
        d.force_dirty = true;
        d.redetect_syntax();
        d
    } else if let Some(p) = &t.path {
        if !p.exists() {
            return Ok(None);
        }
        Document::lazy(p.clone())
    } else {
        return Ok(None);
    };
    if let Some(enc) = encoding_rs::Encoding::for_label(t.encoding.as_bytes()) {
        d.encoding = enc;
    }
    d.bom = t.bom;
    d.eol = t.eol;
    // Lazily loaded documents clamp the cursor when they load.
    d.cursor = if d.pending_load { t.cursor } else { t.cursor.min(d.len_chars()) };
    d.anchor = d.cursor;
    d.scroll_line = t.scroll_line;
    if t.syntax_locked {
        d.syntax_locked = true;
        d.hl.set_syntax(t.syntax.clone());
    }
    Ok(Some(d))
}

// ------------------------------------------------------------------ single instance

/// In the per-user runtime folder, never in a shared one like /tmp.
fn socket_path() -> PathBuf {
    dirs::runtime_dir().unwrap_or_else(state_dir).join("shirusu.sock")
}

const HELLO: &[u8] = b"shirusu-open";

/// Hand the files to an already running window. Returns true if one took them.
pub fn send_to_running(files: &[PathBuf]) -> bool {
    let Ok(mut s) = UnixStream::connect(socket_path()) else { return false };
    let _ = s.set_write_timeout(Some(Duration::from_secs(1)));
    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
    let mut msg = HELLO.to_vec();
    for f in files {
        msg.push(0);
        msg.extend_from_slice(f.as_os_str().as_bytes());
    }
    let mut ack = [0u8; 2];
    s.write_all(&msg).is_ok() && s.shutdown(std::net::Shutdown::Write).is_ok() && s.read_exact(&mut ack).is_ok() && &ack == b"ok"
}

pub fn serve(listener: UnixListener, ctx: eframe::egui::Context) -> mpsc::Receiver<Vec<PathBuf>> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            // One thread each, so a stuck client blocks nobody.
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let mut msg = Vec::new();
                if (&stream).take(1 << 20).read_to_end(&mut msg).is_err() {
                    return;
                }
                let mut parts = msg.split(|&b| b == 0);
                if parts.next() != Some(HELLO) {
                    return;
                }
                let files = parts.filter(|p| !p.is_empty()).map(|p| PathBuf::from(std::ffi::OsStr::from_bytes(p))).collect();
                if tx.send(files).is_ok() {
                    let _ = stream.write_all(b"ok");
                    ctx.request_repaint();
                }
            });
        }
    });
    rx
}

// ------------------------------------------------------------------ watcher

type Watched = Vec<(PathBuf, Option<Stamp>)>;

/// Polls file stamps on a background thread and wakes the UI only when a file
/// no longer matches what we know, so an idle window uses no CPU.
pub struct Watcher {
    paths: Arc<Mutex<Watched>>,
    changed: Arc<Mutex<Vec<PathBuf>>>,
}

impl Watcher {
    pub fn start(ctx: eframe::egui::Context) -> Watcher {
        let paths: Arc<Mutex<Watched>> = Arc::default();
        let changed: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let (p2, c2) = (paths.clone(), changed.clone());
        std::thread::spawn(move || {
            // The last change reported per file, so each is reported once.
            let mut told: HashMap<PathBuf, Option<Stamp>> = HashMap::new();
            loop {
                std::thread::sleep(Duration::from_millis(1000));
                let list = p2.lock().unwrap().clone();
                let mut hits = Vec::new();
                for (p, known) in &list {
                    let now = fileio::stamp(p);
                    if now == *known {
                        told.remove(p);
                    } else if told.get(p) != Some(&now) {
                        told.insert(p.clone(), now);
                        hits.push(p.clone());
                    }
                }
                told.retain(|k, _| list.iter().any(|(p, _)| p == k));
                if !hits.is_empty() {
                    c2.lock().unwrap().extend(hits);
                    ctx.request_repaint();
                }
            }
        });
        Watcher { paths, changed }
    }

    /// Files to watch, each with the stamp we last saw.
    pub fn set_paths(&self, list: Watched) {
        let mut p = self.paths.lock().unwrap();
        if *p != list {
            *p = list;
        }
    }

    pub fn take_changes(&self) -> Vec<PathBuf> {
        std::mem::take(&mut *self.changed.lock().unwrap())
    }
}

pub fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("shirusu-state-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn unsaved(t: &str) -> Document {
        let mut d = Document::new_untitled(1);
        d.insert_block(t);
        d
    }

    fn texts(r: &Restored) -> Vec<String> {
        r.docs.iter().map(|d| d.rope.to_string()).collect()
    }

    #[test]
    fn windows_keep_apart_and_leftovers_are_picked_up() {
        let r = root("windows");
        let mut a = Store::open_in(r.clone());
        let mut b = Store::open_in(r.clone());
        assert!(a.primary && !b.primary);
        a.save(&[unsaved("from a")], 0, &[], 1).unwrap();
        b.save(&[unsaved("from b")], 0, &[], 1).unwrap();
        b.save(&[unsaved("from b")], 0, &[], 1).unwrap();
        drop((a, b));
        let mut c = Store::open_in(r.clone());
        let got = c.load(true);
        assert_eq!(texts(&got), ["from a", "from b"]);
        c.save(&got.docs, 0, &[], 1).unwrap();
        drop(c);
        // Taken over exactly once.
        assert_eq!(texts(&Store::open_in(r.clone()).load(false)), ["from a", "from b"]);
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn a_damaged_session_keeps_the_backups() {
        let r = root("damaged");
        let mut a = Store::open_in(r.clone());
        a.save(&[unsaved("precious")], 0, &[], 1).unwrap();
        drop(a);
        std::fs::write(r.join("session.json"), "{oops").unwrap();
        let mut b = Store::open_in(r.clone());
        let got = b.load(true);
        assert_eq!(texts(&got), ["precious"]);
        assert!(got.notice.is_some());
        b.save(&got.docs, 0, &[], 1).unwrap();
        drop(b);
        assert_eq!(texts(&Store::open_in(r.clone()).load(true)), ["precious"]);
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn backups_are_private_and_changes_while_closed_are_noticed() {
        use std::os::unix::fs::PermissionsExt;
        let r = root("private");
        let mut a = Store::open_in(r.clone());
        let file = r.join("note.txt");
        std::fs::write(&file, "disk").unwrap();
        let mut d = Document::open(&file).unwrap();
        d.insert_block("mine ");
        a.save(&[d], 0, &[], 1).unwrap();
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&r.join("backup")), 0o700);
        for e in std::fs::read_dir(r.join("backup")).unwrap().flatten() {
            assert_eq!(mode(&e.path()), 0o600);
        }
        drop(a);
        std::fs::write(&file, "changed elsewhere").unwrap();
        let got = Store::open_in(r.clone()).load(true);
        assert_eq!(got.docs[0].disk_changed, Some(DiskChange::Modified));
        let _ = std::fs::remove_dir_all(r);
    }

    #[test]
    fn odd_file_names_survive() {
        let r = root("names");
        let p = r.join(std::ffi::OsStr::from_bytes(b"bad\xff\nname"));
        let mut a = Store::open_in(r.clone());
        std::fs::write(&p, "x").unwrap();
        a.save(&[Document::open(&p).unwrap()], 0, &[p.clone()], 1).unwrap();
        drop(a);
        assert_eq!(Store::open_in(r.clone()).load(true).docs[0].path.as_ref(), Some(&p));
        let _ = std::fs::remove_dir_all(r);
    }
}
