//! Settings, session restore with unsaved-work backups, single-instance
//! handoff and a tiny file watcher.

use crate::document::{DiskChange, Document};
use crate::editor::EditorConfig;
use crate::fileio::{self, Eol, Stamp};
use std::collections::HashMap;
use std::fs::File;
use std::os::unix::net::UnixListener;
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
    /// Show the side panel while a folder is open.
    pub show_folder: bool,
    /// Leave out of it what `.gitignore` names, instead of showing it faintly.
    pub hide_ignored: bool,
    /// Unfold the panel to the file of the current tab.
    pub follow_file: bool,
    /// Per-language formatter command lines, e.g. `"Python": ["black", "-q", "-"]`.
    /// `["builtin"]` always uses Shirusu's own formatter. `{file}` is the file's path.
    pub formatters: std::collections::BTreeMap<String, Vec<String>>,
    /// Folders whose own formatter programs and scripts Beautify may run.
    #[serde(with = "any_paths")]
    pub trusted_folders: Vec<PathBuf>,
    /// Load pictures from the web in the Markdown reading view without asking.
    pub web_images: bool,
    /// How much of the window the text has, side by side with the reading view.
    pub split_ratio: f32,
    /// The same for two files side by side.
    pub pane_ratio: f32,
    /// Of the text: a family name. Empty: the system's.
    pub font: String,
    /// `light`, `dark`, or empty for the desktop's.
    pub colors: String,
    /// Keys of commands that are not the usual ones, e.g. `"WordWrap": ["Alt+W"]`.
    pub shortcuts: std::collections::BTreeMap<String, Vec<String>>,
    /// Macros saved under a name.
    pub macros: Vec<crate::macros::Macro>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            editor: EditorConfig::default(),
            restore_session: true,
            ui_font_size: 13.5,
            show_status_bar: true,
            show_toolbar: true,
            show_folder: true,
            hide_ignored: false,
            follow_file: true,
            formatters: Default::default(),
            trusted_folders: Vec::new(),
            web_images: false,
            split_ratio: 0.5,
            pane_ratio: 0.5,
            font: String::new(),
            colors: String::new(),
            shortcuts: Default::default(),
            macros: Vec::new(),
        }
    }
}

impl Settings {
    /// The settings, and what is wrong with the file if it cannot be used.
    pub fn load() -> (Settings, Option<String>) {
        match std::fs::read_to_string(config_dir().join("settings.json")) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Settings::default(), None),
            Err(e) => (Settings::default(), Some(e.to_string())),
            Ok(t) => match serde_json::from_str::<Settings>(&t) {
                Ok(s) => (s.sane(), None),
                Err(e) => (Settings::default(), Some(e.to_string())),
            },
        }
    }

    /// The file may hold any number, but a tab four billion wide would hang us.
    pub fn sane(mut self) -> Settings {
        let near = |v: f32, lo: f32, hi: f32, usual: f32| if v.is_finite() { v.clamp(lo, hi) } else { usual };
        let (e, usual) = (&mut self.editor, EditorConfig::default());
        e.tab_width = e.tab_width.clamp(1, 64);
        e.font_size = near(e.font_size, 6.0, 72.0, usual.font_size);
        e.line_height = near(e.line_height, 0.8, 5.0, usual.line_height);
        self.pane_ratio = near(self.pane_ratio, 0.15, 0.85, 0.5);
        self.split_ratio = near(self.split_ratio, 0.15, 0.85, 0.5);
        self.ui_font_size = near(self.ui_font_size, 6.0, 72.0, 13.5);
        self
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_default()
    }
}

/// Settings changed here (`base` to `mine`) put into a file somebody else may
/// have changed too. Returns the text for the file and the settings in it, or
/// `None` if the file has an error.
pub fn merge_settings(base: &str, mine: &str, theirs: &str) -> Option<(String, Settings)> {
    use serde_json::Value;
    // What was added and removed here, in the list as it is there.
    fn list(base: &Value, mine: &Value, theirs: Value) -> Value {
        let (Value::Array(b), Value::Array(m), Value::Array(mut t)) = (base, mine, theirs) else { return mine.clone() };
        let name = |v: &Value| v.get("name").unwrap_or(v).clone();
        t.retain(|x| !b.contains(x) || m.contains(x));
        for x in m.iter().filter(|x| !b.contains(x)) {
            match t.iter_mut().find(|y| name(y) == name(x)) {
                Some(y) => *y = x.clone(),
                None => t.push(x.clone()),
            }
        }
        Value::Array(t)
    }
    fn merge(base: &Value, mine: &Value, theirs: Value) -> Value {
        match (base, mine, theirs) {
            (Value::Object(b), Value::Object(m), Value::Object(mut t)) => {
                for k in b.keys().chain(m.keys()) {
                    match (b.get(k), m.get(k)) {
                        (Some(x), Some(y)) if x == y => {}
                        (Some(x), Some(y)) => {
                            let there = t.remove(k).unwrap_or_else(|| x.clone());
                            let lists = matches!(k.as_str(), "macros" | "trusted_folders");
                            t.insert(k.clone(), if lists { list(x, y, there) } else { merge(x, y, there) });
                        }
                        (None, Some(y)) => {
                            t.insert(k.clone(), y.clone());
                        }
                        _ => {
                            t.remove(k);
                        }
                    }
                }
                Value::Object(t)
            }
            (b, m, t) => if b == m { t } else { m.clone() },
        }
    }
    let read = |t: &str| serde_json::from_str::<Value>(t).ok();
    let merged = merge(&read(base)?, &read(mine)?, read(theirs)?);
    let s: Settings = serde_json::from_value(merged.clone()).ok()?;
    // Entries we do not know stay in the file.
    fn unknown(all: &Value, known: &Value) -> bool {
        let Value::Object(all) = all else { return false };
        all.iter().any(|(k, v)| known.get(k).is_none_or(|known| unknown(v, known)))
    }
    let extra = unknown(&merged, &serde_json::to_value(&s).ok()?);
    let text = if extra { serde_json::to_string_pretty(&merged).ok()? } else { s.to_json() };
    Some((text, s.sane()))
}

// ------------------------------------------------------------------ session

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<TabState>,
    pub active: usize,
    pub recent: Vec<PathBuf>,
    pub untitled_counter: usize,
    /// The folder in the side panel.
    #[serde(with = "any_path")]
    pub folder: Option<PathBuf>,
    /// What is unfolded in it.
    #[serde(default, with = "any_paths")]
    pub unfolded: Vec<PathBuf>,
    /// What was searched for, the latest first.
    #[serde(default)]
    pub searches: Vec<String>,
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
    /// Of the content it had then.
    #[serde(default)]
    pub content: Option<u64>,
    pub cursor: usize,
    pub anchor: usize,
    pub scroll_line: usize,
    pub encoding: String,
    pub bom: bool,
    pub eol: Eol,
    pub syntax: Option<String>,
    pub syntax_locked: bool,
    #[serde(default)]
    pub encoding_locked: bool,
    #[serde(default)]
    pub lock_guessed: bool,
    /// The text has U+FFFD where bytes of the file could not be read.
    #[serde(default)]
    pub decode_errors: bool,
    #[serde(default)]
    pub mixed_eol: bool,
    /// Markdown as text and formatted, side by side.
    #[serde(default)]
    pub md_split: bool,
    #[serde(default)]
    pub bookmarks: Vec<usize>,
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

/// The same for a list.
mod any_paths {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::path::PathBuf;

    #[derive(Serialize, Deserialize)]
    struct One(#[serde(with = "super::any_path")] Option<PathBuf>);

    pub fn serialize<S: Serializer>(p: &[PathBuf], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(p.iter().map(|p| One(Some(p.clone()))))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<PathBuf>, D::Error> {
        Ok(Vec::<One>::deserialize(d)?.into_iter().filter_map(|o| o.0).collect())
    }
}

/// What `Store::load` found.
#[derive(Default)]
pub struct Restored {
    pub docs: Vec<Document>,
    pub active: usize,
    pub recent: Vec<PathBuf>,
    pub untitled_counter: usize,
    pub folder: Option<PathBuf>,
    pub unfolded: Vec<PathBuf>,
    pub searches: Vec<String>,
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
    /// The folder in the side panel, saved with the session.
    pub folder: Option<PathBuf>,
    pub unfolded: Vec<PathBuf>,
    pub searches: Vec<String>,
    /// Document id -> (revision, backup file) already written.
    backed: HashMap<u64, (u64, String)>,
    /// Tabs whose backup could not be read. Kept, so nothing is thrown away.
    unreadable: Vec<TabState>,
    /// Backups to delete once a session without them is saved.
    stale: Vec<String>,
    /// Backups that the session on disk names.
    named: Vec<String>,
    /// Folders of closed windows whose tabs we took over: removed once saved.
    adopted: Vec<Adopted>,
    /// Why the folder of the main window cannot be used.
    unusable: Option<String>,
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

/// Lock a session folder. `None`: another window has it.
fn try_dir(dir: &Path) -> std::io::Result<Option<File>> {
    private_dir(dir)?;
    private_dir(&dir.join("backup"))?;
    let f = File::options().create(true).truncate(false).write(true).open(dir.join("lock"))?;
    match f.try_lock() {
        Ok(()) => Ok(Some(f)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

fn lock_dir(dir: &Path) -> Option<File> {
    try_dir(dir).ok().flatten()
}

impl Store {
    pub fn open() -> Store {
        Self::open_in(state_dir())
    }

    fn open_in(root: PathBuf) -> Store {
        let (first, unusable) = match try_dir(&root) {
            Ok(l) => (l, None),
            Err(e) => (None, Some(e.to_string())),
        };
        let make = |dir, lock, primary| Store {
            dir,
            lock,
            primary,
            listening: false,
            folder: None,
            unfolded: Vec::new(),
            searches: Vec::new(),
            backed: HashMap::new(),
            unreadable: Vec::new(),
            stale: Vec::new(),
            named: Vec::new(),
            adopted: Vec::new(),
            unusable: unusable.clone(),
        };
        if let Some(l) = first {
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
            out.notice = self.unusable.as_ref().map(|e| format!("The saved session cannot be used ({e}). Unsaved text of last time is not shown; it is still in {}", state_dir().join("backup").display()));
            return out;
        }
        let dir = self.dir.clone();
        let (session, damaged) = read_session(&dir);
        if damaged {
            out.notice = Some("The saved session was damaged. Unsaved text was recovered from its backups.".into());
        }
        self.named = session.tabs.iter().filter_map(|t| t.backup.clone()).collect();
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
                    match restore_tab(&w, t) {
                        Ok(Some(d)) => {
                            files.extend(t.backup.clone());
                            out.docs.push(d);
                        }
                        Ok(None) => {}
                        // Taken over before.
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                        Err(e) => out.notice = Some(format!("A backup of unsaved text could not be read ({e}). It was kept in {}", w.join("backup").display())),
                    }
                }
                for (name, d) in orphans(&w, &session) {
                    files.push(name);
                    out.docs.push(d);
                }
                self.adopted.push(Adopted { dir: w, files, _lock: lock });
            }
        }
        out.folder = session.folder.filter(|_| all);
        out.unfolded = session.unfolded;
        out.searches = session.searches;
        out.recent = session.recent;
        out.untitled_counter = session.untitled_counter.max(1);
        out
    }

    /// The text of this document is not in a file, so it is backed up.
    fn wants_backup(d: &Document) -> bool {
        !d.pending_load && d.load_error.is_none() && (d.is_dirty() || d.path.is_none()) && !(d.path.is_none() && d.len_chars() == 0)
    }

    /// Backups of text that was saved or thrown away since. They would come
    /// back as unsaved work after a crash, in place of the newer file.
    pub fn has_outdated(&self, docs: &[Document]) -> bool {
        self.backed.keys().any(|id| !docs.iter().any(|d| d.id == *id && Self::wants_backup(d)))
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
        for (i, d) in docs.iter().enumerate() {
            // Untitled empty tabs are not worth keeping.
            if d.path.is_none() && d.len_chars() == 0 {
                continue;
            }
            let mut backup = None;
            if Self::wants_backup(d) {
                let name = match self.backed.get(&d.id) {
                    Some((r, name)) if *r == d.revision => name.clone(),
                    old => {
                        let name = format!("{}.txt", fileio::random_name());
                        fileio::write_private(&backups.join(&name), d.rope.to_string().as_bytes())?;
                        // One no session names would come back as lost work.
                        match old.map(|(_, n)| n.clone()) {
                            Some(n) if !self.named.contains(&n) => _ = std::fs::remove_file(backups.join(n)),
                            n => self.stale.extend(n),
                        }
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
                content: d.known.filter(|_| Self::wants_backup(d)),
                cursor: d.wanted.map_or(d.cursor, |w| w.0),
                anchor: d.wanted.map_or(d.anchor, |w| w.0),
                scroll_line: d.wanted.map_or(d.scroll_line, |w| w.1),
                encoding: d.encoding.name().into(),
                bom: d.bom,
                eol: d.eol,
                syntax: d.hl.syntax.clone(),
                syntax_locked: d.syntax_locked,
                encoding_locked: d.encoding_locked,
                lock_guessed: d.lock_guessed,
                decode_errors: d.decode_errors,
                mixed_eol: d.mixed_eol,
                md_split: d.md_split,
                bookmarks: d.bookmarks.clone(),
            });
        }
        tabs.extend(self.unreadable.iter().cloned());
        let recent = recent.iter().filter(|p| p.to_str().is_some()).cloned().collect();
        let s = Session { tabs, active: new_active, recent, untitled_counter, folder: self.folder.clone(), unfolded: self.unfolded.clone(), searches: self.searches.clone() };
        let t = serde_json::to_string_pretty(&s).map_err(std::io::Error::other)?;
        fileio::write_private(&self.dir.join("session.json"), t.as_bytes())?;
        self.named = s.tabs.iter().filter_map(|t| t.backup.clone()).collect();

        // Backups of documents that were saved or closed.
        let mut stale = std::mem::take(&mut self.stale);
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
        // Closing the file is not enough: a program being started right now
        // holds a copy of it, and the next window would find the folder taken.
        if let Some(l) = &self.lock {
            let _ = l.unlock();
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
            d.known = t.content;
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
        // Also if it is not there: its drive may not be connected yet. The tab
        // says so, and can try again.
        Document::lazy(p.clone())
    } else {
        return Ok(None);
    };
    if let Some(enc) = encoding_rs::Encoding::for_label(t.encoding.as_bytes()) {
        d.encoding = enc;
        d.encoding_locked = t.encoding_locked;
        d.lock_guessed = t.lock_guessed;
    }
    // Sessions of the first version do not say so (nor have a checksum).
    d.decode_errors = t.decode_errors || t.backup.is_some() && t.path.is_some() && t.content.is_none() && d.rope.chunks().any(|c| c.contains('\u{fffd}'));
    d.mixed_eol = t.mixed_eol;
    d.md_split = t.md_split;
    d.bookmarks = t.bookmarks.clone();
    d.bookmarks.sort_unstable();
    d.bookmarks.dedup();
    if !d.pending_load {
        let n = d.rope.len_lines();
        d.bookmarks.retain(|b| *b < n);
    }
    d.bom = t.bom;
    d.eol = t.eol;
    if d.pending_load {
        d.wanted = Some((t.cursor, t.scroll_line));
    }
    d.cursor = t.cursor.min(d.len_chars());
    d.anchor = d.cursor;
    d.scroll_line = t.scroll_line;
    if t.syntax_locked {
        d.syntax_locked = true;
        d.hl.set_syntax(t.syntax.clone());
    }
    // Perhaps backed up only because its file was away.
    if t.backup.is_some() && d.path.as_ref().is_some_and(|p| fileio::stamp(p).is_some()) {
        if d.is_big() {
            d.look_soon = true;
        } else {
            d.look_now();
        }
    }
    Ok(Some(d))
}

// ------------------------------------------------------------------ single instance

/// In the per-user runtime folder, never in a shared one like /tmp.
pub fn socket_path() -> PathBuf {
    dirs::runtime_dir().unwrap_or_else(state_dir).join("shirusu.sock")
}

pub fn serve(listener: UnixListener, ctx: eframe::egui::Context) -> mpsc::Receiver<crate::cli::Request> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let (tx, ctx) = (tx.clone(), ctx.clone());
            // One thread each, so a stuck client blocks nobody.
            std::thread::spawn(move || {
                if let Some(r) = crate::cli::receive(stream) {
                    let _ = tx.send(r);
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
            // Two tabs may know different states of one file.
            let mut told: Vec<(PathBuf, Option<Stamp>, Option<Stamp>)> = Vec::new();
            loop {
                std::thread::sleep(Duration::from_millis(1000));
                let list = p2.lock().unwrap().clone();
                let mut hits = Vec::new();
                for (p, known) in &list {
                    let now = fileio::stamp(p);
                    let i = told.iter().position(|(q, k, _)| q == p && k == known);
                    match i {
                        // Moved away and back: say so once.
                        Some(i) if now == *known => {
                            told.swap_remove(i);
                        }
                        Some(i) if told[i].2 != now => told[i].2 = now,
                        None if now != *known => told.push((p.clone(), *known, now)),
                        _ => continue,
                    }
                    hits.push(p.clone());
                }
                told.retain(|(q, k, _)| list.iter().any(|(p, known)| p == q && known == k));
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

    /// As if a round of the thread had found this file changed.
    #[cfg(test)]
    pub fn poke(&self, p: &Path) {
        self.changed.lock().unwrap().push(p.to_path_buf());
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
    use std::os::unix::ffi::OsStrExt;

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

#[cfg(test)]
#[path = "regress_state.rs"]
mod regress_state;
