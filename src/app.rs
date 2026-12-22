//! The application window: menus, tabs, status bar, find bar, palette.

use crate::document::{DiskChange, Document};
use crate::editor::{self, Editor, Matches};
use crate::fileio::{self, Eol};
use crate::format;
use crate::highlight;
use crate::markdown;
use crate::ops;
use crate::search::{self, SearchState};
use crate::state::{self, Settings, Watcher};
use crate::theme::{PaletteWatcher, Theme, mix};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Frame, Key, KeyboardShortcut, Layout, Margin, Modifiers,
    RichText, Sense, Stroke, Ui, pos2, vec2,
};
use egui_phosphor::regular as icon;
use encoding_rs::Encoding;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    New,
    Open,
    Save,
    SaveAs,
    SaveAll,
    Close,
    CloseAll,
    ReopenClosed,
    Reload,
    Quit,
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    SelectAll,
    Duplicate,
    DeleteLine,
    MoveUp,
    MoveDown,
    ToggleComment,
    Upper,
    Lower,
    TitleCase,
    Indent,
    Outdent,
    JoinLines,
    SortAsc,
    SortDesc,
    SortNumeric,
    Reverse,
    Dedup,
    RemoveEmpty,
    TrimTrailing,
    TabsToSpaces,
    SpacesToTabs,
    Find,
    Replace,
    FindNext,
    FindPrev,
    GotoLine,
    WordWrap,
    Whitespace,
    LineNumbers,
    IndentGuides,
    StatusBar,
    ZoomIn,
    ZoomOut,
    ZoomReset,
    Palette,
    Languages,
    NextTab,
    PrevTab,
    EolLf,
    EolCrLf,
    EolCr,
    CopyPath,
    CopyName,
    OpenFolder,
    OpenSettings,
    Beautify,
    BeautifyBuiltin,
    Toolbar,
    MarkdownReading,
}

/// Where a command may run: anywhere, or only when the editor (not a text field) has focus.
#[derive(PartialEq)]
enum Scope {
    Global,
    Editor,
}

impl Cmd {
    const ALL: &'static [Cmd] = &[
        Cmd::New, Cmd::Open, Cmd::Save, Cmd::SaveAs, Cmd::SaveAll, Cmd::Close, Cmd::CloseAll, Cmd::ReopenClosed,
        Cmd::Reload, Cmd::Quit, Cmd::Undo, Cmd::Redo, Cmd::Cut, Cmd::Copy, Cmd::Paste, Cmd::SelectAll, Cmd::Duplicate,
        Cmd::DeleteLine, Cmd::MoveUp, Cmd::MoveDown, Cmd::ToggleComment, Cmd::Upper, Cmd::Lower, Cmd::TitleCase,
        Cmd::Indent, Cmd::Outdent, Cmd::JoinLines, Cmd::SortAsc, Cmd::SortDesc, Cmd::SortNumeric, Cmd::Reverse,
        Cmd::Dedup, Cmd::RemoveEmpty, Cmd::TrimTrailing, Cmd::TabsToSpaces, Cmd::SpacesToTabs, Cmd::Find, Cmd::Replace,
        Cmd::FindNext, Cmd::FindPrev, Cmd::GotoLine, Cmd::WordWrap, Cmd::Whitespace, Cmd::LineNumbers,
        Cmd::IndentGuides, Cmd::StatusBar, Cmd::ZoomIn, Cmd::ZoomOut, Cmd::ZoomReset, Cmd::Palette, Cmd::Languages,
        Cmd::NextTab, Cmd::PrevTab, Cmd::EolLf, Cmd::EolCrLf, Cmd::EolCr, Cmd::CopyPath, Cmd::CopyName,
        Cmd::OpenFolder, Cmd::OpenSettings, Cmd::Beautify, Cmd::BeautifyBuiltin, Cmd::Toolbar, Cmd::MarkdownReading,
    ];

    fn label(self) -> &'static str {
        use Cmd::*;
        match self {
            New => "New",
            Open => "Open…",
            Save => "Save",
            SaveAs => "Save As…",
            SaveAll => "Save All",
            Close => "Close Tab",
            CloseAll => "Close All Tabs",
            ReopenClosed => "Reopen Closed Tab",
            Reload => "Reload from Disk",
            Quit => "Quit",
            Undo => "Undo",
            Redo => "Redo",
            Cut => "Cut",
            Copy => "Copy",
            Paste => "Paste",
            SelectAll => "Select All",
            Duplicate => "Duplicate Line / Selection",
            DeleteLine => "Delete Line",
            MoveUp => "Move Line Up",
            MoveDown => "Move Line Down",
            ToggleComment => "Toggle Comment",
            Upper => "UPPERCASE",
            Lower => "lowercase",
            TitleCase => "Title Case",
            Indent => "Indent",
            Outdent => "Outdent",
            JoinLines => "Join Lines",
            SortAsc => "Sort Lines Ascending",
            SortDesc => "Sort Lines Descending",
            SortNumeric => "Sort Lines Numerically",
            Reverse => "Reverse Line Order",
            Dedup => "Remove Duplicate Lines",
            RemoveEmpty => "Remove Empty Lines",
            TrimTrailing => "Trim Trailing Whitespace",
            TabsToSpaces => "Convert Tabs to Spaces",
            SpacesToTabs => "Convert Leading Spaces to Tabs",
            Find => "Find…",
            Replace => "Replace…",
            FindNext => "Find Next",
            FindPrev => "Find Previous",
            GotoLine => "Go to Line…",
            WordWrap => "Word Wrap",
            Whitespace => "Show Whitespace",
            LineNumbers => "Line Numbers",
            IndentGuides => "Indent Guides",
            StatusBar => "Status Bar",
            ZoomIn => "Zoom In",
            ZoomOut => "Zoom Out",
            ZoomReset => "Reset Zoom",
            Palette => "Command Palette",
            Languages => "Change Language…",
            NextTab => "Next Tab",
            PrevTab => "Previous Tab",
            EolLf => "Line Endings: Unix (LF)",
            EolCrLf => "Line Endings: Windows (CR LF)",
            EolCr => "Line Endings: Macintosh (CR)",
            CopyPath => "Copy File Path",
            CopyName => "Copy File Name",
            OpenFolder => "Open Containing Folder",
            OpenSettings => "Open Settings File",
            Beautify => "Beautify / Format",
            BeautifyBuiltin => "Beautify with Built-in Formatter",
            Toolbar => "Toolbar",
            MarkdownReading => "Markdown: Reading View (formatted) / Plain Text",
        }
    }

    fn shortcuts(self) -> &'static [KeyboardShortcut] {
        use Cmd::*;
        const C: Modifiers = Modifiers::COMMAND;
        const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
        const S: Modifiers = Modifiers::SHIFT;
        const A: Modifiers = Modifiers::ALT;
        const N: Modifiers = Modifiers::NONE;
        macro_rules! sc {
            ($($m:expr, $k:expr);*) => {{ const L: &[KeyboardShortcut] = &[$(KeyboardShortcut::new($m, $k)),*]; L }};
        }
        match self {
            New => sc!(C, Key::N),
            Open => sc!(C, Key::O),
            Save => sc!(C, Key::S),
            SaveAs => sc!(CA, Key::S),
            SaveAll => sc!(CS, Key::S),
            Close => sc!(C, Key::W),
            ReopenClosed => sc!(CS, Key::T),
            Undo => sc!(C, Key::Z),
            Redo => sc!(C, Key::Y; CS, Key::Z),
            Duplicate => sc!(C, Key::D),
            DeleteLine => sc!(CS, Key::L; CS, Key::K),
            MoveUp => sc!(CS, Key::ArrowUp; A, Key::ArrowUp),
            MoveDown => sc!(CS, Key::ArrowDown; A, Key::ArrowDown),
            ToggleComment => sc!(C, Key::Q; C, Key::Slash),
            Upper => sc!(CS, Key::U),
            Lower => sc!(C, Key::U),
            JoinLines => sc!(C, Key::J),
            Find => sc!(C, Key::F),
            Replace => sc!(C, Key::H),
            FindNext => sc!(N, Key::F3),
            FindPrev => sc!(S, Key::F3),
            GotoLine => sc!(C, Key::G),
            WordWrap => sc!(A, Key::Z),
            ZoomIn => sc!(C, Key::Equals; C, Key::Plus),
            ZoomOut => sc!(C, Key::Minus),
            ZoomReset => sc!(C, Key::Num0),
            Palette => sc!(CS, Key::P; C, Key::P),
            Languages => sc!(CS, Key::G),
            NextTab => sc!(C, Key::Tab; C, Key::PageDown),
            PrevTab => sc!(CS, Key::Tab; C, Key::PageUp),
            MarkdownReading => sc!(C, Key::E),
            Beautify => sc!(CA.plus(Modifiers::SHIFT), Key::B; A.plus(Modifiers::SHIFT), Key::F),
            _ => &[],
        }
    }

    /// Commands that change the text.
    fn edits(self) -> bool {
        use Cmd::*;
        matches!(
            self,
            Undo | Redo | Duplicate | DeleteLine | MoveUp | MoveDown | ToggleComment | Upper | Lower | TitleCase | Indent
                | Outdent | JoinLines | SortAsc | SortDesc | SortNumeric | Reverse | Dedup | RemoveEmpty | TrimTrailing
                | TabsToSpaces | SpacesToTabs | EolLf | EolCrLf | EolCr | Beautify | BeautifyBuiltin
        )
    }

    fn scope(self) -> Scope {
        use Cmd::*;
        match self {
            Undo | Redo | Duplicate | DeleteLine | MoveUp | MoveDown | ToggleComment | Upper | Lower | JoinLines => {
                Scope::Editor
            }
            _ => Scope::Global,
        }
    }
}

enum Action {
    Cmd(Cmd),
    Activate(usize),
    CloseTab(usize),
    CloseOthers(usize),
    CloseRight(usize),
    MoveTab(usize, usize),
    OpenPaths(Vec<PathBuf>),
    ClearRecent,
    ConvertEncoding(&'static Encoding, bool),
    ReopenWithEncoding(&'static Encoding),
    SetLanguage(Option<String>),
    AutoLanguage,
    SetTabWidth(usize),
    SetSpaces(bool),
    ReloadActive,
    /// Reload even though unsaved changes are lost.
    ReloadDiscard(u64),
    SetReading(bool),
    KeepMine,
    Goto(usize, Option<usize>),
}

struct FormatDone {
    doc: u64,
    revision: u64,
    /// Char range replaced, and whether to select the result.
    range: (usize, usize),
    select: bool,
    tool: String,
    result: Result<String, String>,
}

enum DialogResult {
    Open(Vec<PathBuf>),
    SaveAs { doc: u64, path: Option<PathBuf>, then_close: bool },
}

/// A question shown in the middle of the window.
#[derive(Clone, Debug, PartialEq)]
enum Ask {
    /// Saving would replace a version of the file we have not seen.
    Overwrite { doc: u64, then_close: bool },
    /// Reloading would drop unsaved changes.
    Reload { doc: u64 },
    /// A link in a Markdown file that is not a web page or a note.
    Open { target: String, folder: Option<PathBuf>, runnable: bool },
    /// The formatter can run code that belongs to the folder.
    Trust { folder: PathBuf, tool: String },
}

#[derive(PartialEq, Clone, Copy)]
enum PaletteMode {
    Commands,
    Language,
    Goto,
}

pub struct App {
    docs: Vec<Document>,
    active: usize,
    editor: Editor,
    theme: Theme,
    palette_watch: PaletteWatcher,
    settings: Settings,
    search: SearchState,
    find_open: bool,
    replace_open: bool,
    focus_find: bool,
    last_find_query: search::Query,
    palette: Option<(PaletteMode, String, usize)>,
    confirm_close: Option<u64>,
    close_queue: Vec<u64>,
    quit_after_queue: bool,
    /// Everything was saved or discarded: let the window close.
    quitting: bool,
    asks: Vec<Ask>,
    closed_stack: Vec<PathBuf>,
    recent: Vec<PathBuf>,
    untitled_counter: usize,
    dialog_tx: mpsc::Sender<DialogResult>,
    dialog_rx: mpsc::Receiver<DialogResult>,
    ipc_rx: Option<mpsc::Receiver<Vec<PathBuf>>>,
    watcher: Watcher,
    toast: Option<(String, Instant, bool)>,
    store: state::Store,
    /// The last attempt to back up unsaved text failed.
    backup_failed: bool,
    /// The settings as they are in the file; `None` while the file has an error.
    settings_on_disk: Option<String>,
    last_backup: Instant,
    last_title: String,
    actions: Vec<Action>,
    tab_drag: Option<usize>,
    settings_path: PathBuf,
    fmt_tx: mpsc::Sender<FormatDone>,
    fmt_rx: mpsc::Receiver<FormatDone>,
    /// Document being formatted by an external program.
    formatting: Option<u64>,
    md_preview: crate::mdview::Preview,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>, mut store: state::Store) -> App {
        let listener = store.listen();
        let ctx = cc.egui_ctx.clone();
        let (pal, palette_watch) = PaletteWatcher::load();
        let theme = Theme::new(pal);
        theme.apply(&ctx);
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        highlight::start_loading(ctx.clone());
        egui_extras::install_image_loaders(&ctx);

        let (settings, settings_error) = Settings::load();
        let settings_on_disk = settings_error.is_none().then(|| settings.to_json());
        // With restoring off, unsaved work left by a crash still comes back.
        let session = store.load(settings.restore_session);
        let mut docs = session.docs;
        let mut active = session.active.min(docs.len().saturating_sub(1));
        let (dialog_tx, dialog_rx) = mpsc::channel();
        let (fmt_tx, fmt_rx) = mpsc::channel();
        let settings_path = dirs::config_dir().unwrap_or_default().join("shirusu/settings.json");
        let mut untitled_counter = session.untitled_counter;
        if docs.is_empty() && files.is_empty() {
            docs.push(Document::new_untitled(untitled_counter));
            untitled_counter += 1;
            active = 0;
        }
        let mut app = App {
            docs,
            active,
            editor: Editor::new(egui::Id::unique("shirusu-editor")),
            theme,
            palette_watch,
            settings,
            search: SearchState::default(),
            find_open: false,
            replace_open: false,
            focus_find: false,
            last_find_query: Default::default(),
            palette: None,
            confirm_close: None,
            close_queue: Vec::new(),
            quit_after_queue: false,
            quitting: false,
            asks: Vec::new(),
            closed_stack: Vec::new(),
            recent: session.recent,
            untitled_counter,
            dialog_tx,
            dialog_rx,
            ipc_rx: listener.map(|l| state::serve(l, ctx.clone())),
            watcher: Watcher::start(ctx.clone()),
            toast: None,
            store,
            backup_failed: false,
            settings_on_disk,
            last_backup: Instant::now(),
            last_title: String::new(),
            actions: Vec::new(),
            tab_drag: None,
            settings_path,
            fmt_tx,
            fmt_rx,
            formatting: None,
            md_preview: Default::default(),
        };
        if let Some(n) = session.notice {
            app.toast(n, true);
        }
        if let Some(e) = settings_error {
            app.toast(format!("The settings file has an error, so the defaults are used until it is fixed: {e}"), true);
        }
        if app.store.has_adopted() {
            app.save_session();
        }
        if !files.is_empty() {
            app.open_paths(files);
        }
        app.editor.focus(&ctx);
        app
    }

    fn doc(&self) -> &Document {
        &self.docs[self.active]
    }

    fn doc_mut(&mut self) -> &mut Document {
        &mut self.docs[self.active]
    }

    fn toast(&mut self, msg: impl Into<String>, error: bool) {
        self.toast = Some((msg.into(), Instant::now(), error));
    }

    // ------------------------------------------------------------ files

    fn open_paths(&mut self, paths: Vec<PathBuf>) {
        for p in paths {
            let p = if p.is_relative() { std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p) } else { p };
            if p.is_dir() {
                continue;
            }
            if let Some(i) = self.docs.iter().position(|d| d.path.as_ref().is_some_and(|q| state::same_file(q, &p))) {
                self.active = i;
                continue;
            }
            let missing = std::fs::symlink_metadata(&p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
            let doc = if !missing {
                match Document::open(&p) {
                    Ok(d) => d,
                    Err(e) => {
                        self.toast(format!("Could not open {}: {e}", p.display()), true);
                        continue;
                    }
                }
            } else {
                // A path that does not exist yet becomes a new file there.
                let mut d = Document::from_text(String::new(), Some(p.clone()), String::new());
                d.redetect_syntax();
                d.force_dirty = true;
                d
            };
            self.add_recent(p);
            // Replace a lone untouched "new 1" tab, like Notepad++.
            if self.docs.len() == 1 && self.docs[0].path.is_none() && self.docs[0].len_chars() == 0 && !self.docs[0].is_dirty() {
                self.docs[0] = doc;
                self.active = 0;
            } else {
                self.docs.push(doc);
                self.active = self.docs.len() - 1;
            }
        }
        if self.docs.is_empty() {
            self.new_doc();
        }
        self.search.invalidate();
    }

    fn add_recent(&mut self, p: PathBuf) {
        self.recent.retain(|q| q != &p);
        self.recent.insert(0, p);
        self.recent.truncate(20);
    }

    fn new_doc(&mut self) {
        self.docs.push(Document::new_untitled(self.untitled_counter));
        self.untitled_counter += 1;
        self.active = self.docs.len() - 1;
    }

    fn start_open_dialog(&self, ctx: &egui::Context) {
        let tx = self.dialog_tx.clone();
        let dir = self.doc().path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf()));
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut d = rfd::FileDialog::new().set_title("Open");
            if let Some(dir) = dir {
                d = d.set_directory(dir);
            }
            if let Some(files) = d.pick_files() {
                let _ = tx.send(DialogResult::Open(files));
                ctx.request_repaint();
            }
        });
    }

    fn start_save_as(&mut self, ctx: &egui::Context, idx: usize, then_close: bool) {
        if self.docs[idx].load_error.is_some() {
            self.toast("This file could not be read, so there is nothing to save", true);
            return;
        }
        let tx = self.dialog_tx.clone();
        let d = &self.docs[idx];
        let dir = d.path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf())).or_else(dirs::document_dir);
        let name = match &d.path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            None => format!("{}.txt", d.untitled_name),
        };
        let id = d.id;
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut dlg = rfd::FileDialog::new().set_title("Save As").set_file_name(name);
            if let Some(dir) = dir {
                dlg = dlg.set_directory(dir);
            }
            let path = dlg.save_file();
            let _ = tx.send(DialogResult::SaveAs { doc: id, path, then_close });
            ctx.request_repaint();
        });
    }

    /// Save a document. Returns false if it was not saved: it needs a Save As
    /// dialog, an answer from the user, or something failed.
    fn save_doc(&mut self, idx: usize, then_close: bool, overwrite: bool) -> bool {
        let Some(path) = self.docs[idx].path.clone() else { return false };
        let ok = self.write_doc(idx, &path, then_close, overwrite);
        if !ok && self.asks.is_empty() {
            self.quit_after_queue = false;
        }
        ok
    }

    fn write_doc(&mut self, idx: usize, path: &std::path::Path, then_close: bool, overwrite: bool) -> bool {
        let d = &self.docs[idx];
        if d.load_error.is_some() || d.pending_load {
            self.toast("This file could not be read, so it was not saved over", true);
            return false;
        }
        if !overwrite {
            let now = fileio::stamp(path);
            if now.is_some() && now != d.disk_stamp {
                let ask = Ask::Overwrite { doc: d.id, then_close };
                if !self.asks.contains(&ask) {
                    self.asks.push(ask);
                }
                return false;
            }
        }
        let bytes = match fileio::encode(&d.rope.to_string(), d.encoding, d.bom, d.eol) {
            Ok(b) => b,
            Err(e) => {
                self.toast(e.to_string(), true);
                return false;
            }
        };
        match fileio::write_atomic(path, &bytes) {
            Ok(stamp) => {
                let d = &mut self.docs[idx];
                d.path = Some(path.to_path_buf());
                d.mark_saved();
                d.disk_stamp = stamp;
                d.disk_changed = None;
                d.read_only = false;
                d.mixed_eol = false;
                d.decode_errors = false;
                let title = d.title();
                if !d.syntax_locked && d.hl.syntax.is_none() {
                    d.redetect_syntax();
                }
                self.add_recent(path.to_path_buf());
                if state::same_file(path, &self.settings_path) {
                    self.reload_settings();
                }
                self.toast(format!("Saved {title}"), false);
                true
            }
            Err(e) => {
                self.toast(format!("Could not save: {e}"), true);
                false
            }
        }
    }

    /// Write the settings if they changed here. A file with an error in it is
    /// left alone, so a typo never costs the user their settings.
    fn save_settings(&mut self) {
        let Some(on_disk) = &self.settings_on_disk else { return };
        let now = self.settings.to_json();
        if *on_disk == now && self.settings_path.exists() {
            return;
        }
        if let Some(dir) = self.settings_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match fileio::write_atomic(&self.settings_path, now.as_bytes()) {
            Ok(_) => self.settings_on_disk = Some(now),
            Err(e) => self.toast(format!("Could not save the settings: {e}"), true),
        }
    }

    fn reload_settings(&mut self) {
        let text = std::fs::read_to_string(&self.settings_path).unwrap_or_default();
        match serde_json::from_str::<Settings>(&text) {
            Ok(s) => {
                self.settings_on_disk = Some(s.to_json());
                self.settings = s;
                self.toast("Settings applied", false);
            }
            Err(e) => {
                self.settings_on_disk = None;
                self.toast(format!("Settings file has an error: {e}"), true);
            }
        }
    }

    fn save_or_dialog(&mut self, ctx: &egui::Context, idx: usize, then_close: bool) {
        if self.docs[idx].path.is_some() {
            if self.save_doc(idx, then_close, false) && then_close {
                self.close_now(idx);
            }
        } else {
            self.start_save_as(ctx, idx, then_close);
        }
    }

    fn request_close(&mut self, idx: usize) {
        let d = &self.docs[idx];
        if d.is_dirty() && !(d.path.is_none() && d.len_chars() == 0) {
            self.close_queue.push(d.id);
        } else {
            self.close_now(idx);
        }
    }

    fn close_now(&mut self, idx: usize) {
        if idx >= self.docs.len() {
            return;
        }
        let d = self.docs.remove(idx);
        if let Some(p) = d.path {
            self.closed_stack.push(p);
        }
        if self.docs.is_empty() {
            self.new_doc();
        }
        if self.active > idx || self.active >= self.docs.len() {
            self.active = self.active.saturating_sub(1);
        }
        self.search.invalidate();
    }

    fn index_of(&self, id: u64) -> Option<usize> {
        self.docs.iter().position(|d| d.id == id)
    }

    /// Returns false (after telling the user) if unsaved text could not be backed up.
    fn save_session(&mut self) -> bool {
        let r = self.store.save(&self.docs, self.active, &self.recent, self.untitled_counter);
        self.last_backup = Instant::now();
        let failed = r.is_err();
        if let Err(e) = r {
            if !self.backup_failed {
                self.toast(format!("Unsaved text could not be backed up: {e}"), true);
            }
        }
        self.backup_failed = failed;
        !failed
    }

    /// Closing the window: unsaved work must be in a backup that comes back
    /// next time, or the user decides about each tab first.
    fn close_window(&mut self, ctx: &egui::Context) {
        if self.quitting {
            return;
        }
        let safe = self.save_session() && self.settings.restore_session;
        self.save_settings();
        if safe {
            return;
        }
        let unsaved: Vec<u64> = self.docs.iter().filter(|d| Self::has_unsaved(d)).map(|d| d.id).collect();
        if unsaved.is_empty() {
            return;
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        self.close_queue = unsaved;
        self.quit_after_queue = true;
    }

    fn has_unsaved(d: &Document) -> bool {
        d.is_dirty() && !(d.path.is_none() && d.len_chars() == 0)
    }

    // ------------------------------------------------------------ commands

    fn editor_has_focus(&self, ctx: &egui::Context) -> bool {
        !self.reading() && ctx.memory(|m| m.focused().is_none_or(|f| f == self.editor.id()))
    }

    /// The active tab is Markdown shown in reading view.
    fn reading(&self) -> bool {
        let d = self.doc();
        d.md_reading && markdown::is_markdown(d)
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        use Cmd::*;
        let cfg = self.settings.editor.clone();
        let tab = cfg.tab_width.max(1);
        let mut focus_editor = true;
        if cmd.edits() && self.doc().locked() {
            self.toast("This file is read-only", true);
            return;
        }
        match cmd {
            New => self.new_doc(),
            Open => self.start_open_dialog(ctx),
            Save => self.save_or_dialog(ctx, self.active, false),
            SaveAs => self.start_save_as(ctx, self.active, false),
            SaveAll => {
                for i in 0..self.docs.len() {
                    if Self::has_unsaved(&self.docs[i]) {
                        self.save_or_dialog(ctx, i, false);
                    }
                }
            }
            Close => self.request_close(self.active),
            CloseAll => {
                for i in (0..self.docs.len()).rev() {
                    self.request_close(i);
                }
            }
            ReopenClosed => {
                if let Some(p) = self.closed_stack.pop() {
                    self.open_paths(vec![p]);
                }
            }
            Reload => self.actions.push(Action::ReloadActive),
            Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Undo => {
                self.doc_mut().undo();
            }
            Redo => {
                self.doc_mut().redo();
            }
            Cut => ctx.send_viewport_cmd(egui::ViewportCommand::RequestCut),
            Copy => ctx.send_viewport_cmd(egui::ViewportCommand::RequestCopy),
            Paste => ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste),
            SelectAll => {
                let d = self.doc_mut();
                let n = d.len_chars();
                d.select(0, n);
                d.scroll_to_cursor = false;
            }
            Duplicate => ops::duplicate(self.doc_mut()),
            DeleteLine => ops::delete_lines(self.doc_mut()),
            MoveUp => ops::move_lines(self.doc_mut(), true),
            MoveDown => ops::move_lines(self.doc_mut(), false),
            ToggleComment => ops::toggle_comment(self.doc_mut()),
            Upper => ops::transform(self.doc_mut(), |s| s.to_uppercase()),
            Lower => ops::transform(self.doc_mut(), |s| s.to_lowercase()),
            TitleCase => ops::transform(self.doc_mut(), ops::title_case),
            Indent => editor::indent(self.doc_mut(), &cfg),
            Outdent => editor::outdent(self.doc_mut(), &cfg),
            JoinLines => ops::join_lines(self.doc_mut()),
            SortAsc => ops::transform_lines(self.doc_mut(), true, |mut v| {
                v.sort();
                v
            }),
            SortDesc => ops::transform_lines(self.doc_mut(), true, |mut v| {
                v.sort_by(|a, b| b.cmp(a));
                v
            }),
            SortNumeric => ops::transform_lines(self.doc_mut(), true, |mut v| {
                let key = |s: &String| s.trim().split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-')).next().and_then(|n| n.parse::<f64>().ok()).unwrap_or(f64::INFINITY);
                v.sort_by(|a, b| key(a).total_cmp(&key(b)));
                v
            }),
            Reverse => ops::transform_lines(self.doc_mut(), true, |mut v| {
                v.reverse();
                v
            }),
            Dedup => ops::transform_lines(self.doc_mut(), true, |v| {
                let mut seen = std::collections::HashSet::new();
                v.into_iter().filter(|l| seen.insert(l.clone())).collect()
            }),
            RemoveEmpty => ops::transform_lines(self.doc_mut(), true, |v| v.into_iter().filter(|l| !l.trim().is_empty()).collect()),
            TrimTrailing => ops::trim_trailing(self.doc_mut()),
            TabsToSpaces => ops::tabs_to_spaces(self.doc_mut(), tab),
            SpacesToTabs => ops::leading_spaces_to_tabs(self.doc_mut(), tab),
            MarkdownReading => {
                if markdown::is_markdown(self.doc()) {
                    let d = self.doc_mut();
                    d.md_reading = !d.md_reading;
                } else {
                    self.toast("Reading view is for Markdown files", false);
                }
            }
            Find | Replace => {
                self.doc_mut().md_reading = false;
                self.find_open = true;
                self.replace_open = cmd == Replace;
                let d = self.doc();
                if d.has_selection() {
                    let t = d.selected_text();
                    if !t.contains('\n') && t.len() < 500 {
                        self.search.query.text = t;
                    }
                }
                self.focus_find = true;
                focus_editor = false;
            }
            FindNext | FindPrev => {
                if self.search.query.text.is_empty() {
                    let d = self.doc();
                    let (a, b) = if d.has_selection() { d.selection() } else { d.word_at(d.cursor) };
                    self.search.query.text = d.rope.slice(a..b).to_string();
                }
                self.find_step(cmd == FindNext);
            }
            GotoLine => {
                self.palette = Some((PaletteMode::Goto, String::new(), 0));
                focus_editor = false;
            }
            WordWrap => self.toggle(|c| &mut c.word_wrap),
            Whitespace => self.toggle(|c| &mut c.show_whitespace),
            LineNumbers => self.toggle(|c| &mut c.line_numbers),
            IndentGuides => self.toggle(|c| &mut c.indent_guides),
            StatusBar => {
                self.settings.show_status_bar = !self.settings.show_status_bar;
                self.save_settings();
            }
            ZoomIn => self.zoom(1.0),
            ZoomOut => self.zoom(-1.0),
            ZoomReset => {
                self.settings.editor.font_size = 14.0;
                self.save_settings();
            }
            Palette => {
                self.palette = Some((PaletteMode::Commands, String::new(), 0));
                focus_editor = false;
            }
            Languages => {
                self.palette = Some((PaletteMode::Language, String::new(), 0));
                focus_editor = false;
            }
            NextTab => self.active = (self.active + 1) % self.docs.len(),
            PrevTab => self.active = (self.active + self.docs.len() - 1) % self.docs.len(),
            EolLf | EolCrLf | EolCr => {
                let eol = match cmd {
                    EolLf => Eol::Lf,
                    EolCrLf => Eol::CrLf,
                    _ => Eol::Cr,
                };
                let d = self.doc_mut();
                if d.eol != eol || d.mixed_eol {
                    d.eol = eol;
                    d.mixed_eol = false;
                    d.force_dirty = true;
                }
            }
            CopyPath | CopyName => {
                if let Some(p) = &self.doc().path {
                    let t = if cmd == CopyPath {
                        p.display().to_string()
                    } else {
                        p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
                    };
                    ctx.copy_text(t);
                    self.toast("Copied to clipboard", false);
                }
            }
            OpenFolder => {
                if let Some(dir) = self.doc().path.as_ref().and_then(|p| p.parent()) {
                    open_externally(dir);
                }
            }
            Beautify | BeautifyBuiltin => self.beautify(ctx, cmd == BeautifyBuiltin),
            Toolbar => {
                self.settings.show_toolbar = !self.settings.show_toolbar;
                self.save_settings();
            }
            OpenSettings => {
                if !self.settings_path.exists() {
                    self.save_settings();
                }
                self.open_paths(vec![self.settings_path.clone()]);
            }
        }
        if focus_editor && cmd.scope() == Scope::Editor || matches!(cmd, New | NextTab | PrevTab) {
            self.editor.focus(ctx);
        }
    }

    /// A task box clicked in the reading view: change `[ ]` in the text.
    fn tick_task(&mut self, line: usize, on: bool) {
        if self.doc().locked() {
            self.toast("This file is read-only", true);
            return;
        }
        let d = self.doc_mut();
        if line >= d.rope.len_lines() {
            return;
        }
        let text = d.rope.line(line).to_string();
        let Some(at) = crate::mddom::task_mark(&text) else { return };
        let p = d.rope.line_to_char(line) + at;
        d.transaction(|d| d.replace_range(p, p + 1, if on { "x" } else { " " }));
    }

    /// Links clicked in the reading view. Web pages and mail open in the
    /// default program, notes open here, and anything else asks first.
    fn handle_links(&mut self, ctx: &egui::Context) {
        let urls: Vec<String> = ctx.output_mut(|o| {
            let mut urls = Vec::new();
            o.commands.retain(|c| match c {
                egui::OutputCommand::OpenUrl(u) => {
                    urls.push(u.url.clone());
                    false
                }
                _ => true,
            });
            urls
        });
        for url in urls {
            let from = self.doc().path.clone();
            match markdown::link_target(&url, from.as_deref()) {
                markdown::Link::Web(u) => open_externally(&u),
                markdown::Link::Note(p, anchor) => {
                    self.open_paths(vec![p.clone()]);
                    // Followed links open the way Obsidian does: formatted.
                    if self.doc().path.as_ref().is_some_and(|q| state::same_file(q, &p)) {
                        self.doc_mut().md_reading = true;
                        self.md_preview.go_to(&anchor);
                    }
                }
                markdown::Link::File { path, runnable } => self.asks.push(Ask::Open {
                    target: path.display().to_string(),
                    folder: path.parent().map(|p| p.to_path_buf()),
                    runnable,
                }),
                markdown::Link::Other(u) => self.asks.push(Ask::Open { target: u, folder: None, runnable: false }),
                markdown::Link::Missing(what) => self.toast(format!("“{what}” was not found next to this file or in its vault"), true),
            }
        }
    }

    fn indent_unit(&self) -> String {
        let c = &self.settings.editor;
        if c.insert_spaces { " ".repeat(c.tab_width.max(1)) } else { "\t".into() }
    }

    /// The formatter Beautify would use for the active document, for tooltips.
    fn formatter_name(&self) -> String {
        let d = self.doc();
        let lang = d.hl.syntax.as_deref();
        if !d.has_selection() {
            if let Some(e) = format::external_for(lang, d.path.as_deref(), &fake_file_name(lang), &self.settings.formatters, &self.settings.trusted_folders) {
                return e.name;
            }
        }
        format::builtin_for(lang).label().to_string()
    }

    /// Reformat the selection (built-in formatter) or the whole document
    /// (an installed formatter for the language, else the built-in one).
    fn beautify(&mut self, ctx: &egui::Context, builtin_only: bool) {
        if self.formatting.is_some() {
            self.toast("Still formatting…", false);
            return;
        }
        let unit = self.indent_unit();
        let d = &self.docs[self.active];
        let lang = d.hl.syntax.clone();
        let whole = !d.has_selection();
        let (a, b) = if whole {
            (0, d.len_chars())
        } else {
            let (l0, l1) = d.selected_lines();
            (d.line_start(l0), d.line_end(l1))
        };
        let text = d.rope.slice(a..b).to_string();
        if whole && !builtin_only {
            if let Some(ext) = format::external_for(lang.as_deref(), d.path.as_deref(), &fake_file_name(lang.as_deref()), &self.settings.formatters, &self.settings.trusted_folders) {
                if let Some(folder) = ext.needs_trust {
                    self.asks.push(Ask::Trust { folder, tool: ext.name });
                    return;
                }
                let (tx, id, revision, ctx) = (self.fmt_tx.clone(), d.id, d.revision, ctx.clone());
                let tool = ext.name.clone();
                self.formatting = Some(id);
                self.toast(format!("Formatting with {tool}…"), false);
                std::thread::spawn(move || {
                    let result = format::run_external(&ext, &text);
                    let _ = tx.send(FormatDone { doc: id, revision, range: (a, b), select: false, tool, result });
                    ctx.request_repaint();
                });
                return;
            }
        }
        let kind = format::builtin_for(lang.as_deref());
        if text.len() > 100_000 {
            // Big texts are formatted off the UI thread.
            let (tx, id, revision, ctx) = (self.fmt_tx.clone(), d.id, d.revision, ctx.clone());
            self.formatting = Some(id);
            self.toast("Formatting…", false);
            std::thread::spawn(move || {
                let result = if whole { format::run_builtin(kind, &text, &unit) } else { format::run_fragment(kind, &text, &unit) };
                let tool = kind.label().to_string();
                let _ = tx.send(FormatDone { doc: id, revision, range: (a, b), select: !whole, tool, result });
                ctx.request_repaint();
            });
            return;
        }
        let result = if whole { format::run_builtin(kind, &text, &unit) } else { format::run_fragment(kind, &text, &unit) };
        match result {
            Ok(new) => self.apply_format(self.active, a, b, new, kind.label(), !whole),
            Err(e) => self.toast(e, true),
        }
    }

    fn apply_format(&mut self, idx: usize, a: usize, b: usize, new: String, tool: &str, select: bool) {
        let d = &mut self.docs[idx];
        let b = b.min(d.len_chars());
        if d.rope.slice(a..b) == new.as_str() {
            self.toast(format!("Already tidy: {tool} found nothing to change"), false);
            return;
        }
        let line = d.line_of(d.cursor);
        let col = d.cursor - d.line_start(line);
        d.transaction(|d| d.replace_range(a, b, &new));
        if select {
            d.select(a, a + new.chars().count());
        } else {
            let p = editor::pos_of(d, line, col);
            d.set_cursor(p, false);
        }
        self.toast(format!("Beautified with {tool}"), false);
    }

    fn toggle(&mut self, f: impl FnOnce(&mut editor::EditorConfig) -> &mut bool) {
        let b = f(&mut self.settings.editor);
        *b = !*b;
        self.save_settings();
    }

    fn zoom(&mut self, step: f32) {
        let s = &mut self.settings.editor.font_size;
        *s = (*s + step).clamp(6.0, 72.0);
        self.save_settings();
    }

    fn find_step(&mut self, forward: bool) {
        let doc = &mut self.docs[self.active];
        self.search.refresh(doc);
        let (a, b) = doc.selection();
        let from = if forward { if a == b { a } else { a + 1 } } else { a };
        if let Some(i) = self.search.next_from(from, forward, true) {
            let (s, e) = self.search.matches[i];
            doc.select(s, e);
        } else if self.search.error.is_none() && !self.search.query.text.is_empty() {
            self.toast = Some((format!("No results for “{}”", self.search.query.text), Instant::now(), true));
        }
    }

    fn replace_one(&mut self) {
        let doc = &mut self.docs[self.active];
        self.search.refresh(doc);
        if doc.locked() {
            self.toast("This file is read-only", true);
            return;
        }
        if let Some(i) = self.search.current(doc) {
            let m = self.search.matches[i];
            let r = self.search.replacement_for(doc, m);
            doc.insert_block(&r);
            self.search.refresh(doc);
        }
        self.find_step(true);
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.palette.is_some() || self.confirm_close.is_some() || !self.asks.is_empty() {
            return;
        }
        let editor_focus = self.editor_has_focus(ctx);
        // Shortcuts with more modifiers first, so Ctrl+Shift+S is not taken by Ctrl+S.
        let mut table: Vec<(KeyboardShortcut, Cmd)> =
            Cmd::ALL.iter().flat_map(|c| c.shortcuts().iter().map(move |s| (*s, *c))).collect();
        table.sort_by_key(|(s, _)| std::cmp::Reverse(s.modifiers.shift as u8 + s.modifiers.alt as u8));
        for (sc, cmd) in table {
            if cmd.scope() == Scope::Editor && !editor_focus {
                continue;
            }
            if ctx.input_mut(|i| i.consume_shortcut(&sc)) {
                self.actions.push(Action::Cmd(cmd));
            }
        }
    }

    // ------------------------------------------------------------ frame logic

    fn pre_frame(&mut self, ctx: &egui::Context) {
        // Files handed over by another `shirusu` launch.
        if let Some(rx) = &self.ipc_rx {
            let mut incoming = Vec::new();
            let mut called = false;
            while let Ok(files) = rx.try_recv() {
                called = true;
                incoming.extend(files);
            }
            if !incoming.is_empty() {
                self.open_paths(incoming);
            }
            if called {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        while let Ok(r) = self.dialog_rx.try_recv() {
            match r {
                DialogResult::Open(files) => self.open_paths(files),
                DialogResult::SaveAs { doc, path: Some(path), then_close } => {
                    if let Some(i) = self.index_of(doc) {
                        // The dialog already asked about replacing a file.
                        if self.write_doc(i, &path, then_close, true) {
                            if !self.docs[i].syntax_locked {
                                self.docs[i].redetect_syntax();
                            }
                            if then_close {
                                self.close_now(i);
                            }
                        } else {
                            self.quit_after_queue = false;
                        }
                    }
                }
                DialogResult::SaveAs { path: None, .. } => {
                    self.quit_after_queue = false;
                }
            }
        }
        // Results from external formatters.
        while let Ok(r) = self.fmt_rx.try_recv() {
            self.formatting = None;
            match self.index_of(r.doc) {
                Some(i) if self.docs[i].revision == r.revision => match r.result {
                    Ok(text) => self.apply_format(i, r.range.0, r.range.1, text, &r.tool, r.select),
                    Err(e) => self.toast(e, true),
                },
                Some(_) => self.toast("The text changed while it was being formatted, so the result was not applied", true),
                None => {}
            }
        }
        // Dropped files.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            self.open_paths(dropped);
        }
        // Palette (wallpaper) changes and files changed on disk.
        let mut watch: Vec<_> = self.docs.iter().filter(|d| !d.pending_load).filter_map(|d| Some((d.path.clone()?, d.disk_stamp))).collect();
        watch.extend(self.palette_watch.watched());
        self.watcher.set_paths(watch);
        let changes = self.watcher.take_changes();
        if !changes.is_empty() {
            if let Some(pal) = self.palette_watch.poll() {
                self.theme = Theme::new(pal);
                self.theme.apply(ctx);
            }
            for p in changes {
                for i in 0..self.docs.len() {
                    let d = &mut self.docs[i];
                    if d.path.as_ref() != Some(&p) || d.pending_load {
                        continue;
                    }
                    let now = fileio::stamp(&p);
                    if now == d.disk_stamp {
                        continue;
                    }
                    if now.is_none() {
                        d.disk_changed = Some(DiskChange::Deleted);
                    } else if d.has_edits() {
                        d.disk_changed = Some(DiskChange::Modified);
                    } else {
                        let enc = d.encoding;
                        let forced = if enc == encoding_rs::UTF_8 { None } else { Some(enc) };
                        if d.load_now(forced).is_ok() {
                            let t = d.title();
                            self.toast(format!("{t} changed on disk and was reloaded"), false);
                        }
                    }
                }
            }
        }

        // Lazy load of the active tab.
        if self.docs[self.active].pending_load {
            let d = &mut self.docs[self.active];
            let _ = d.load_now(None);
        }
        // Grammars finished loading after documents were opened.
        if highlight::get().is_some() {
            for d in &mut self.docs {
                if d.hl.syntax.is_none() && !d.syntax_locked && !d.pending_load && d.revision < 3 && d.path.is_some() {
                    d.redetect_syntax();
                }
            }
        }

        // Ask about the next tab waiting to be closed.
        if self.confirm_close.is_none() {
            while let Some(id) = self.close_queue.first().copied() {
                match self.index_of(id) {
                    Some(i) if Self::has_unsaved(&self.docs[i]) => {
                        self.active = i;
                        self.confirm_close = Some(id);
                        break;
                    }
                    Some(i) => {
                        self.close_queue.remove(0);
                        self.close_now(i);
                    }
                    None => {
                        self.close_queue.remove(0);
                    }
                }
            }
        }

        // Quitting, and every unsaved tab has been dealt with.
        if self.quit_after_queue
            && self.close_queue.is_empty()
            && self.confirm_close.is_none()
            && self.asks.is_empty()
            && !self.docs.iter().any(Self::has_unsaved)
        {
            self.quit_after_queue = false;
            self.quitting = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        // Periodic backup of unsaved work.
        let any_unbacked = self.docs.iter().any(|d| Self::has_unsaved(d) && !d.pending_load && d.load_error.is_none() && !self.store.is_backed_up(d));
        if any_unbacked {
            if self.last_backup.elapsed() > Duration::from_secs(7) {
                self.save_session();
            } else {
                ctx.request_repaint_after(Duration::from_secs(7) - self.last_backup.elapsed());
            }
        }

        // Zoom from ctrl+wheel.
        if self.editor.zoom_delta.abs() >= 0.08 {
            let steps = (self.editor.zoom_delta / 0.08).trunc();
            self.editor.zoom_delta -= steps * 0.08;
            self.zoom(steps.clamp(-4.0, 4.0));
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            self.close_window(ctx);
        }

        self.handle_shortcuts(ctx);
    }

    fn process_actions(&mut self, ctx: &egui::Context) {
        let actions = std::mem::take(&mut self.actions);
        for a in actions {
            match a {
                Action::Cmd(c) => self.run(ctx, c),
                Action::Activate(i) => {
                    if i < self.docs.len() {
                        self.active = i;
                        self.editor.focus(ctx);
                    }
                }
                Action::CloseTab(i) => self.request_close(i),
                Action::CloseOthers(keep) => {
                    let id = self.docs[keep].id;
                    for i in (0..self.docs.len()).rev() {
                        if self.docs[i].id != id {
                            self.request_close(i);
                        }
                    }
                }
                Action::CloseRight(from) => {
                    for i in (from + 1..self.docs.len()).rev() {
                        self.request_close(i);
                    }
                }
                Action::MoveTab(from, to) => {
                    if from < self.docs.len() && to < self.docs.len() && from != to {
                        let d = self.docs.remove(from);
                        self.docs.insert(to, d);
                        if self.active == from {
                            self.active = to;
                        } else if from < self.active && to >= self.active {
                            self.active -= 1;
                        } else if from > self.active && to <= self.active {
                            self.active += 1;
                        }
                    }
                }
                Action::OpenPaths(p) => self.open_paths(p),
                Action::ClearRecent => self.recent.clear(),
                Action::ConvertEncoding(enc, bom) => {
                    let d = self.doc_mut();
                    // Check that the text fits the new encoding first.
                    match fileio::encode(&d.rope.to_string(), enc, bom, d.eol) {
                        Ok(_) => {
                            d.encoding = enc;
                            d.bom = bom;
                            d.force_dirty = true;
                        }
                        Err(e) => self.toast(e.to_string(), true),
                    }
                }
                Action::ReopenWithEncoding(enc) => {
                    let d = self.doc_mut();
                    if d.path.is_some() {
                        if d.is_dirty() {
                            self.toast("Save or undo your changes before reinterpreting the file", true);
                        } else if let Err(e) = d.load_now(Some(enc)) {
                            self.toast(format!("Could not reload: {e}"), true);
                        }
                    }
                }
                Action::SetLanguage(name) => {
                    let d = self.doc_mut();
                    d.syntax_locked = true;
                    d.hl.set_syntax(name);
                }
                Action::AutoLanguage => {
                    let d = self.doc_mut();
                    d.syntax_locked = false;
                    d.redetect_syntax();
                }
                Action::SetTabWidth(n) => {
                    self.settings.editor.tab_width = n;
                    self.save_settings();
                }
                Action::SetSpaces(b) => {
                    self.settings.editor.insert_spaces = b;
                    self.save_settings();
                }
                Action::SetReading(on) => {
                    self.doc_mut().md_reading = on;
                    if !on {
                        self.editor.focus(ctx);
                    }
                }
                Action::ReloadActive => {
                    let d = self.doc();
                    if d.path.is_some() && d.has_edits() && d.load_error.is_none() {
                        self.asks.push(Ask::Reload { doc: d.id });
                    } else {
                        self.actions.push(Action::ReloadDiscard(d.id));
                    }
                }
                Action::ReloadDiscard(id) => {
                    let Some(i) = self.index_of(id) else { continue };
                    let d = &mut self.docs[i];
                    if d.path.is_some() {
                        let enc = d.encoding;
                        let forced = if enc == encoding_rs::UTF_8 { None } else { Some(enc) };
                        if let Err(e) = d.load_now(forced) {
                            self.toast(format!("Could not reload: {e}"), true);
                        }
                    }
                }
                Action::KeepMine => {
                    let d = self.doc_mut();
                    d.disk_changed = None;
                    d.disk_stamp = d.path.as_ref().and_then(|p| fileio::stamp(p));
                    d.force_dirty = true;
                }
                Action::Goto(line, col) => {
                    let d = self.doc_mut();
                    let p = editor::pos_of(d, line.saturating_sub(1), col.unwrap_or(1).saturating_sub(1));
                    d.set_cursor(p, false);
                    self.editor.focus(ctx);
                }
            }
        }
    }

    // ------------------------------------------------------------ UI pieces

    fn menu_bar(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().button_padding = vec2(9.0, 4.0);
            let item = |ui: &mut Ui, actions: &mut Vec<Action>, cmd: Cmd| {
                let mut b = egui::Button::new(cmd.label());
                if let Some(sc) = cmd.shortcuts().first() {
                    b = b.shortcut_text(ctx.format_shortcut(sc));
                }
                if ui.add(b).clicked() {
                    actions.push(Action::Cmd(cmd));
                }
            };
            let check = |ui: &mut Ui, actions: &mut Vec<Action>, cmd: Cmd, on: bool| {
                let mut b = egui::Button::new(cmd.label()).selected(on);
                if let Some(sc) = cmd.shortcuts().first() {
                    b = b.shortcut_text(ctx.format_shortcut(sc));
                }
                let label = if on { format!("{}  ", icon::CHECK) } else { "      ".into() };
                let _ = label;
                if ui.add(b).clicked() {
                    actions.push(Action::Cmd(cmd));
                }
            };
            let actions = &mut self.actions;
            ui.menu_button("File", |ui| {
                item(ui, actions, Cmd::New);
                item(ui, actions, Cmd::Open);
                ui.menu_button("Open Recent", |ui| {
                    if self.recent.is_empty() {
                        ui.weak("Nothing yet");
                    }
                    for p in self.recent.iter().take(15) {
                        if ui.button(p.display().to_string()).clicked() {
                            actions.push(Action::OpenPaths(vec![p.clone()]));
                        }
                    }
                    if !self.recent.is_empty() {
                        ui.separator();
                        if ui.button("Clear List").clicked() {
                            actions.push(Action::ClearRecent);
                        }
                    }
                });
                item(ui, actions, Cmd::ReopenClosed);
                ui.separator();
                item(ui, actions, Cmd::Save);
                item(ui, actions, Cmd::SaveAs);
                item(ui, actions, Cmd::SaveAll);
                item(ui, actions, Cmd::Reload);
                ui.separator();
                item(ui, actions, Cmd::CopyPath);
                item(ui, actions, Cmd::CopyName);
                item(ui, actions, Cmd::OpenFolder);
                ui.separator();
                item(ui, actions, Cmd::Close);
                item(ui, actions, Cmd::CloseAll);
                item(ui, actions, Cmd::Quit);
            });
            ui.menu_button("Edit", |ui| {
                item(ui, actions, Cmd::Undo);
                item(ui, actions, Cmd::Redo);
                ui.separator();
                item(ui, actions, Cmd::Cut);
                item(ui, actions, Cmd::Copy);
                item(ui, actions, Cmd::Paste);
                item(ui, actions, Cmd::SelectAll);
                ui.separator();
                ui.menu_button("Line Operations", |ui| {
                    for c in [Cmd::Duplicate, Cmd::DeleteLine, Cmd::MoveUp, Cmd::MoveDown, Cmd::JoinLines] {
                        item(ui, actions, c);
                    }
                    ui.separator();
                    for c in [Cmd::SortAsc, Cmd::SortDesc, Cmd::SortNumeric, Cmd::Reverse, Cmd::Dedup, Cmd::RemoveEmpty] {
                        item(ui, actions, c);
                    }
                });
                ui.menu_button("Convert Case", |ui| {
                    for c in [Cmd::Upper, Cmd::Lower, Cmd::TitleCase] {
                        item(ui, actions, c);
                    }
                });
                ui.menu_button("Whitespace", |ui| {
                    for c in [Cmd::Indent, Cmd::Outdent, Cmd::TrimTrailing, Cmd::TabsToSpaces, Cmd::SpacesToTabs] {
                        item(ui, actions, c);
                    }
                });
                ui.menu_button("Line Endings", |ui| {
                    for c in [Cmd::EolCrLf, Cmd::EolLf, Cmd::EolCr] {
                        item(ui, actions, c);
                    }
                });
                item(ui, actions, Cmd::ToggleComment);
                ui.separator();
                item(ui, actions, Cmd::Beautify);
                item(ui, actions, Cmd::BeautifyBuiltin);
            });
            ui.menu_button("Search", |ui| {
                for c in [Cmd::Find, Cmd::Replace, Cmd::FindNext, Cmd::FindPrev, Cmd::GotoLine] {
                    item(ui, actions, c);
                }
            });
            ui.menu_button("View", |ui| {
                let c = &self.settings.editor;
                check(ui, actions, Cmd::WordWrap, c.word_wrap);
                check(ui, actions, Cmd::Whitespace, c.show_whitespace);
                check(ui, actions, Cmd::LineNumbers, c.line_numbers);
                check(ui, actions, Cmd::IndentGuides, c.indent_guides);
                check(ui, actions, Cmd::MarkdownReading, self.docs[self.active].md_reading);
                check(ui, actions, Cmd::Toolbar, self.settings.show_toolbar);
                check(ui, actions, Cmd::StatusBar, self.settings.show_status_bar);
                ui.separator();
                item(ui, actions, Cmd::ZoomIn);
                item(ui, actions, Cmd::ZoomOut);
                item(ui, actions, Cmd::ZoomReset);
                ui.separator();
                item(ui, actions, Cmd::Palette);
                item(ui, actions, Cmd::OpenSettings);
            });
            let doc = &self.docs[self.active];
            ui.menu_button("Encoding", |ui| encoding_menu(ui, doc, actions));
            ui.menu_button("Language", |ui| {
                item(ui, actions, Cmd::Languages);
                ui.separator();
                language_menu(ui, doc, actions);
            });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let r = ui.add(egui::Button::new(RichText::new(format!("{}  Commands", icon::MAGNIFYING_GLASS)).size(12.5)).frame_when_inactive(false));
                if r.on_hover_text(ctx.format_shortcut(&Cmd::Palette.shortcuts()[0])).clicked() {
                    actions.push(Action::Cmd(Cmd::Palette));
                }
            });
        });
    }

    /// The icon row under the menus, in Notepad++'s order.
    fn toolbar(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let ctx = ui.ctx().clone();
        let d = self.doc();
        let (md, reading) = (markdown::is_markdown(d), d.md_reading);
        let cfg = &self.settings.editor;
        let dirty = d.is_dirty() || d.path.is_none() && d.len_chars() > 0;
        let any_dirty = self.docs.iter().any(|d| d.is_dirty());
        let (can_undo, can_redo, has_sel) = (d.can_undo(), d.can_redo(), d.has_selection());
        let clip_ok = has_sel || cfg.copy_line_without_selection;
        let (wrap, ws, guides) = (cfg.word_wrap, cfg.show_whitespace, cfg.indent_guides);
        let busy = self.formatting.is_some();
        // Looking up installed formatters touches the disk: only while the pointer is here.
        let fmt_tip = if ui.rect_contains_pointer(ui.max_rect()) {
            format!("Beautify / Format — {}", self.formatter_name())
        } else {
            String::new()
        };

        // (icon, double icon, command, enabled, toggled on, tooltip override)
        type Item<'a> = (&'a str, bool, Cmd, bool, bool, Option<String>);
        let groups: [&[Item]; 6] = [
            &[
                (icon::FILE_PLUS, false, Cmd::New, true, false, None),
                (icon::FOLDER_OPEN, false, Cmd::Open, true, false, None),
                (icon::FLOPPY_DISK, false, Cmd::Save, dirty, false, None),
                (icon::FLOPPY_DISK, true, Cmd::SaveAll, any_dirty, false, None),
                (icon::X, false, Cmd::Close, true, false, None),
                (icon::X, true, Cmd::CloseAll, true, false, None),
            ],
            &[
                (icon::SCISSORS, false, Cmd::Cut, clip_ok, false, None),
                (icon::COPY, false, Cmd::Copy, clip_ok, false, None),
                (icon::CLIPBOARD_TEXT, false, Cmd::Paste, true, false, None),
            ],
            &[
                (icon::ARROW_U_UP_LEFT, false, Cmd::Undo, can_undo, false, None),
                (icon::ARROW_U_UP_RIGHT, false, Cmd::Redo, can_redo, false, None),
            ],
            &[
                (icon::MAGNIFYING_GLASS, false, Cmd::Find, true, false, None),
                (icon::SWAP, false, Cmd::Replace, true, false, None),
            ],
            &[
                (icon::MAGNIFYING_GLASS_PLUS, false, Cmd::ZoomIn, true, false, None),
                (icon::MAGNIFYING_GLASS_MINUS, false, Cmd::ZoomOut, true, false, None),
                (icon::ARROW_ELBOW_DOWN_LEFT, false, Cmd::WordWrap, true, wrap, None),
                (icon::PARAGRAPH, false, Cmd::Whitespace, true, ws, None),
                (icon::TEXT_INDENT, false, Cmd::IndentGuides, true, guides, None),
            ],
            &[(icon::MAGIC_WAND, false, Cmd::Beautify, !busy, false, Some(fmt_tip))],
        ];

        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            for (gi, group) in groups.iter().enumerate() {
                if gi > 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(13.0, 26.0), Sense::hover());
                    ui.painter().vline(r.center().x, (r.center().y - 9.0)..=(r.center().y + 9.0), Stroke::new(1.0, t.border));
                }
                for (glyph, double, cmd, enabled, on, tip) in group.iter() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 28.0), if *enabled { Sense::click() } else { Sense::hover() });
                    let hovered = resp.hovered() && *enabled;
                    let fill = if *on {
                        mix(t.chrome, t.accent, if hovered { 0.30 } else { 0.20 })
                    } else if resp.is_pointer_button_down_on() && *enabled {
                        t.pressed
                    } else if hovered {
                        t.hover
                    } else {
                        Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, CornerRadius::same(7), fill);
                    let color = if !*enabled {
                        t.text_faint
                    } else if *on {
                        t.accent
                    } else if hovered {
                        t.text
                    } else {
                        t.text_dim
                    };
                    let font = FontId::proportional(if *double { 14.5 } else { 17.0 });
                    if *double {
                        // Two overlapping glyphs: "all".
                        let back = mix(color, t.chrome, 0.45);
                        ui.painter().text(rect.center() + vec2(-2.5, -2.5), Align2::CENTER_CENTER, *glyph, font.clone(), back);
                        ui.painter().rect_filled(
                            egui::Rect::from_center_size(rect.center() + vec2(2.5, 2.5), vec2(13.0, 13.0)),
                            CornerRadius::same(2),
                            if fill == Color32::TRANSPARENT { t.chrome } else { fill },
                        );
                        ui.painter().text(rect.center() + vec2(2.5, 2.5), Align2::CENTER_CENTER, *glyph, font, color);
                    } else {
                        ui.painter().text(rect.center(), Align2::CENTER_CENTER, *glyph, font, color);
                    }
                    let mut label = tip.clone().unwrap_or_else(|| cmd.label().trim_end_matches('…').to_string());
                    if let Some(sc) = cmd.shortcuts().first() {
                        label = format!("{label}   {}", ctx.format_shortcut(sc));
                    }
                    let name = cmd.label().trim_end_matches('…').to_string();
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, *enabled, &name));
                    let resp = resp.on_hover_text(label);
                    if resp.clicked() {
                        self.actions.push(Action::Cmd(*cmd));
                    }
                }
            }
            if md {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(on) = markdown_toggle(ui, &t, reading, &ctx) {
                        self.actions.push(Action::SetReading(on));
                    }
                });
            }
        });
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let t = &self.theme;
        let height = ui.available_height();
        egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let font = FontId::proportional(13.0);
                    let pointer = ui.ctx().pointer_interact_pos();
                    let mut hovered_tab = None;
                    for (i, d) in self.docs.iter().enumerate() {
                        let active = i == self.active;
                        let title = d.title();
                        let galley = ui.painter().layout_no_wrap(title.clone(), font.clone(), t.text);
                        let w = (galley.size().x + 52.0).clamp(90.0, 260.0);
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, height), Sense::click_and_drag());
                        let tab_rect = rect.shrink2(vec2(0.0, 0.0)).with_min_y(rect.top() + 5.0);
                        let hovered = resp.hovered();
                        if pointer.is_some_and(|p| rect.contains(p)) {
                            hovered_tab = Some(i);
                        }
                        let fill = if active {
                            t.editor_bg
                        } else if hovered {
                            t.hover
                        } else {
                            Color32::TRANSPARENT
                        };
                        let cr = CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 };
                        ui.painter().rect_filled(tab_rect, cr, fill);
                        if active {
                            let bar = egui::Rect::from_min_size(tab_rect.min + vec2(10.0, 0.0), vec2(tab_rect.width() - 20.0, 2.0));
                            ui.painter().rect_filled(bar, CornerRadius::same(1), t.accent);
                        }
                        let text_color = if active { t.text } else { t.text_dim };
                        let galley = ui.painter().layout_no_wrap(title, font.clone(), text_color);
                        let text_max = tab_rect.width() - 44.0;
                        let tp = pos2(tab_rect.left() + 14.0, tab_rect.center().y - galley.size().y / 2.0);
                        let clip = egui::Rect::from_min_size(pos2(tab_rect.left() + 12.0, tab_rect.top()), vec2(text_max + 2.0, tab_rect.height()));
                        ui.painter().with_clip_rect(clip).galley(tp, galley, text_color);

                        // Close button, or a dot for unsaved changes.
                        let close_rect = egui::Rect::from_center_size(pos2(tab_rect.right() - 18.0, tab_rect.center().y), vec2(20.0, 20.0));
                        let close_resp = ui.interact(close_rect, ui.scope_id().with(("close", d.id)), Sense::click());
                        let show_x = hovered || close_resp.hovered() || active && !d.is_dirty();
                        if close_resp.hovered() {
                            ui.painter().rect_filled(close_rect, CornerRadius::same(5), t.pressed);
                        }
                        if d.is_dirty() && !(hovered || close_resp.hovered()) {
                            ui.painter().circle_filled(close_rect.center(), 4.0, if active { t.accent } else { t.text_dim });
                        } else if show_x {
                            ui.painter().text(close_rect.center(), Align2::CENTER_CENTER, icon::X, FontId::proportional(13.0), t.text_dim);
                        }
                        if close_resp.clicked() {
                            self.actions.push(Action::CloseTab(i));
                        } else if resp.clicked() {
                            self.actions.push(Action::Activate(i));
                        } else if resp.middle_clicked() {
                            self.actions.push(Action::CloseTab(i));
                        }
                        if resp.drag_started() {
                            self.tab_drag = Some(i);
                            self.actions.push(Action::Activate(i));
                        }
                        let path_hint = d.path.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "Unsaved".into());
                        let resp = resp.on_hover_text_at_pointer(path_hint);
                        resp.context_menu(|ui| {
                            if ui.button("Close").clicked() {
                                self.actions.push(Action::CloseTab(i));
                            }
                            if ui.button("Close Others").clicked() {
                                self.actions.push(Action::CloseOthers(i));
                            }
                            if ui.button("Close Tabs to the Right").clicked() {
                                self.actions.push(Action::CloseRight(i));
                            }
                            ui.separator();
                            if ui.add_enabled(d.path.is_some(), egui::Button::new("Copy Path")).clicked() {
                                if let Some(p) = &d.path {
                                    ui.ctx().copy_text(p.display().to_string());
                                }
                            }
                            if ui.add_enabled(d.path.is_some(), egui::Button::new("Open Containing Folder")).clicked() {
                                if let Some(dir) = d.path.as_ref().and_then(|p| p.parent()) {
                                    open_externally(dir);
                                }
                            }
                        });
                    }
                    // Reorder by dragging.
                    if let Some(from) = self.tab_drag {
                        if ui.input(|i| i.pointer.primary_down()) {
                            if let Some(to) = hovered_tab.filter(|&to| to != from) {
                                self.actions.push(Action::MoveTab(from, to));
                                self.tab_drag = Some(to);
                            }
                        } else {
                            self.tab_drag = None;
                        }
                    }
                    let (rect, resp) = ui.allocate_exact_size(vec2(32.0, height), Sense::click());
                    let r = egui::Rect::from_center_size(rect.center() + vec2(0.0, 2.5), vec2(26.0, 26.0));
                    if resp.hovered() {
                        ui.painter().rect_filled(r, CornerRadius::same(6), t.hover);
                    }
                    ui.painter().text(r.center(), Align2::CENTER_CENTER, icon::PLUS, FontId::proportional(15.0), t.text_dim);
                    if resp.on_hover_text("New tab").clicked() {
                        self.actions.push(Action::Cmd(Cmd::New));
                    }
                });
            });
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let d = &self.docs[self.active];
        let line = d.line_of(d.cursor);
        let col = {
            let ls = d.line_start(line);
            d.cursor - ls + 1
        };
        let actions = &mut self.actions;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = vec2(8.0, 2.0);
            let seg = |ui: &mut Ui, text: String| -> egui::Response {
                ui.add(egui::Button::new(RichText::new(text).size(12.0).color(t.text_dim)).frame_when_inactive(false))
            };
            if seg(ui, format!("Ln {}, Col {}", line + 1, col)).on_hover_text("Go to line").clicked() {
                actions.push(Action::Cmd(Cmd::GotoLine));
            }
            if d.has_selection() {
                let (a, b) = d.selection();
                let lines = d.line_of(b) - d.line_of(a) + 1;
                let txt = if lines > 1 { format!("{} selected ({} lines)", b - a, lines) } else { format!("{} selected", b - a) };
                ui.label(RichText::new(txt).size(12.0).color(t.text_faint));
            }
            ui.label(RichText::new(format!("   {} lines", d.rope.len_lines())).size(12.0).color(t.text_faint));

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let lang = d.hl.syntax.clone().unwrap_or_else(|| "Plain Text".into());
                if seg(ui, lang).on_hover_text("Change language").clicked() {
                    actions.push(Action::Cmd(Cmd::Languages));
                }
                let enc = fileio::encoding_label(d.encoding, d.bom);
                egui::containers::menu::MenuButton::from_button(egui::Button::new(RichText::new(enc).size(12.0).color(t.text_dim)).frame_when_inactive(false))
                    .ui(ui, |ui| encoding_menu(ui, d, actions));
                let eol = if d.mixed_eol { format!("{} (mixed)", d.eol.label()) } else { d.eol.label().to_string() };
                egui::containers::menu::MenuButton::from_button(egui::Button::new(RichText::new(eol).size(12.0).color(t.text_dim)).frame_when_inactive(false))
                    .ui(ui, |ui| {
                        for (c, e) in [(Cmd::EolCrLf, Eol::CrLf), (Cmd::EolLf, Eol::Lf), (Cmd::EolCr, Eol::Cr)] {
                            if ui.add(egui::Button::new(e.long_label()).selected(d.eol == e)).clicked() {
                                actions.push(Action::Cmd(c));
                            }
                        }
                    });
                let cfg = &self.settings.editor;
                let ind = if cfg.insert_spaces { format!("Spaces: {}", cfg.tab_width) } else { format!("Tab Size: {}", cfg.tab_width) };
                egui::containers::menu::MenuButton::from_button(egui::Button::new(RichText::new(ind).size(12.0).color(t.text_dim)).frame_when_inactive(false))
                    .ui(ui, |ui| {
                        if ui.add(egui::Button::new("Indent Using Spaces").selected(cfg.insert_spaces)).clicked() {
                            actions.push(Action::SetSpaces(true));
                        }
                        if ui.add(egui::Button::new("Indent Using Tabs").selected(!cfg.insert_spaces)).clicked() {
                            actions.push(Action::SetSpaces(false));
                        }
                        ui.separator();
                        for n in [2, 3, 4, 8] {
                            if ui.add(egui::Button::new(format!("Width {n}")).selected(cfg.tab_width == n)).clicked() {
                                actions.push(Action::SetTabWidth(n));
                            }
                        }
                    });
                if d.overwrite {
                    ui.label(RichText::new("OVR").size(12.0).color(t.accent));
                }
                if (cfg.font_size - 14.0).abs() > 0.1 {
                    if seg(ui, format!("{:.0}%", cfg.font_size / 14.0 * 100.0)).on_hover_text("Reset zoom").clicked() {
                        actions.push(Action::Cmd(Cmd::ZoomReset));
                    }
                }
                if d.read_only {
                    ui.label(RichText::new(format!("{} Read-only", icon::LOCK_SIMPLE)).size(12.0).color(t.text_dim));
                }
            });
        });
    }

    fn banners(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let d = &self.docs[self.active];
        let mut msg: Option<(String, bool, Vec<(&str, Action)>)> = None;
        if let Some(e) = &d.load_error {
            msg = Some((format!("Could not read this file: {e}"), true, vec![("Retry", Action::ReloadActive)]));
        } else if d.disk_changed == Some(DiskChange::Modified) {
            msg = Some((
                "This file changed on disk, and you have unsaved changes.".into(),
                true,
                vec![("Reload from disk", Action::ReloadActive), ("Keep my version", Action::KeepMine)],
            ));
        } else if d.disk_changed == Some(DiskChange::Deleted) {
            msg = Some(("This file no longer exists on disk. Save to recreate it.".into(), true, vec![("Save", Action::Cmd(Cmd::Save))]));
        } else if d.decode_errors {
            msg = Some((
                format!("Some bytes are not valid {}. They are shown as �, and saving will replace them.", d.encoding.name()),
                false,
                vec![],
            ));
        }
        let Some((text, warn, buttons)) = msg else { return };
        let fill = if warn { mix(t.editor_bg, t.error, 0.16) } else { mix(t.editor_bg, t.accent, 0.12) };
        Frame::NONE.fill(fill).inner_margin(Margin::symmetric(14, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(icon::WARNING).color(if warn { t.error } else { t.accent }));
                ui.label(RichText::new(text).color(t.text));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for (label, action) in buttons.into_iter().rev() {
                        if ui.button(label).clicked() {
                            self.actions.push(action);
                        }
                    }
                });
            });
        });
    }

    fn find_bar(&mut self, ui: &mut Ui, area: egui::Rect) {
        let t = self.theme.clone();
        let width = 470.0f32.min(area.width() - 24.0);
        let pos = pos2(area.right() - width - 40.0, area.top() + 10.0);
        let ctx = ui.ctx().clone();
        let mut close = false;
        let mut next = None;
        let mut replace_one = false;
        let mut replace_all = false;
        egui::Area::new(egui::Id::unique("find-bar")).fixed_pos(pos).order(egui::Order::Foreground).show(&ctx, |ui| {
            Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.border))
                .corner_radius(CornerRadius::same(10))
                .shadow(egui::Shadow { offset: [0, 4], blur: 18, spread: 0, color: Color32::from_black_alpha(70) })
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing = vec2(4.0, 6.0);
                    ui.spacing_mut().button_padding = vec2(6.0, 3.0);
                    let toggle = |ui: &mut Ui, on: &mut bool, label: &str, tip: &str| {
                        let r = ui.add(egui::Button::new(RichText::new(label).size(13.0)).selected(*on).frame_when_inactive(false)).on_hover_text(tip);
                        if r.clicked() {
                            *on = !*on;
                        }
                    };
                    ui.horizontal(|ui| {
                        let chev = if self.replace_open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
                        if ui.add(egui::Button::new(chev).frame_when_inactive(false)).on_hover_text("Toggle replace").clicked() {
                            self.replace_open = !self.replace_open;
                        }
                        let field_w = width - 250.0;
                        let edit = egui::TextEdit::singleline(&mut self.search.query.text)
                            .hint_text("Find")
                            .desired_width(field_w)
                            .id(egui::Id::unique("find-field"));
                        let r = ui.add(edit);
                        if self.focus_find {
                            r.request_focus();
                            if let Some(mut st) = egui::TextEdit::load_state(&ctx, r.id) {
                                let n = self.search.query.text.chars().count();
                                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(n))));
                                st.store(&ctx, r.id);
                            }
                            self.focus_find = false;
                        }
                        if r.has_focus() || r.lost_focus() {
                            let (enter, shift, esc) = ctx.input(|i| (i.key_pressed(Key::Enter), i.modifiers.shift, i.key_pressed(Key::Escape)));
                            if enter {
                                next = Some(!shift);
                                r.request_focus();
                            }
                            if esc {
                                close = true;
                            }
                        }
                        toggle(ui, &mut self.search.query.case, "Aa", "Match case");
                        toggle(ui, &mut self.search.query.whole_word, "ab", "Whole word");
                        toggle(ui, &mut self.search.query.regex, ".*", "Regular expression");
                        let count = if self.search.error.is_some() {
                            RichText::new(icon::WARNING).color(t.error)
                        } else if self.search.query.text.is_empty() {
                            RichText::new("")
                        } else if self.search.matches.is_empty() {
                            RichText::new("No results").size(12.0).color(t.error)
                        } else {
                            let cur = self.search.current(&self.docs[self.active]).map(|i| (i + 1).to_string()).unwrap_or_else(|| "?".into());
                            let more = if self.search.truncated { "+" } else { "" };
                            RichText::new(format!("{cur}/{}{more}", self.search.matches.len())).size(12.0).color(t.text_dim)
                        };
                        let r = ui.add_sized(vec2(56.0, 22.0), egui::Label::new(count));
                        if let Some(e) = &self.search.error {
                            r.on_hover_text(e);
                        }
                        if ui.add(egui::Button::new(icon::ARROW_UP).frame_when_inactive(false)).on_hover_text("Previous (Shift+Enter)").clicked() {
                            next = Some(false);
                        }
                        if ui.add(egui::Button::new(icon::ARROW_DOWN).frame_when_inactive(false)).on_hover_text("Next (Enter)").clicked() {
                            next = Some(true);
                        }
                        if ui.add(egui::Button::new(icon::X).frame_when_inactive(false)).on_hover_text("Close (Esc)").clicked() {
                            close = true;
                        }
                    });
                    if self.replace_open {
                        ui.horizontal(|ui| {
                            ui.add_space(26.0);
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.search.replace).hint_text("Replace").desired_width(width - 250.0),
                            );
                            if r.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                                replace_one = true;
                                r.request_focus();
                            }
                            if ui.button("Replace").clicked() {
                                replace_one = true;
                            }
                            if ui.button("Replace All").clicked() {
                                replace_all = true;
                            }
                        });
                    }
                });
        });

        // Incremental search: jump to the first match as the query changes.
        if self.search.query != self.last_find_query {
            self.last_find_query = self.search.query.clone();
            let doc = &mut self.docs[self.active];
            self.search.refresh(doc);
            let from = doc.selection().0;
            if let Some(i) = self.search.next_from(from, true, true) {
                let (a, b) = self.search.matches[i];
                doc.select(a, b);
            }
        }
        if let Some(fwd) = next {
            self.find_step(fwd);
        }
        if replace_one {
            self.replace_one();
        }
        if replace_all {
            let n = search::replace_all(&mut self.search, &mut self.docs[self.active]);
            self.toast(format!("Replaced {n} occurrence{}", if n == 1 { "" } else { "s" }), false);
        }
        if close {
            self.find_open = false;
            self.editor.focus(&ctx);
        }
    }

    fn palette_ui(&mut self, ctx: &egui::Context) {
        let Some((mode, mut query, mut sel)) = self.palette.take() else { return };
        let t = self.theme.clone();
        // Build the item list.
        let mut items: Vec<(String, String, Action)> = Vec::new();
        match mode {
            PaletteMode::Commands => {
                for (i, d) in self.docs.iter().enumerate() {
                    let detail = d.path.as_ref().and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_default();
                    items.push((format!("{}  {}", icon::FILE_TEXT, d.title()), detail, Action::Activate(i)));
                }
                for c in Cmd::ALL {
                    let sc = c.shortcuts().first().map(|s| ctx.format_shortcut(s)).unwrap_or_default();
                    items.push((c.label().to_string(), sc, Action::Cmd(*c)));
                }
            }
            PaletteMode::Language => {
                items.push(("Auto-detect".into(), String::new(), Action::AutoLanguage));
                items.push(("Plain Text".into(), String::new(), Action::SetLanguage(None)));
                for n in highlight::language_names() {
                    items.push((n.to_string(), String::new(), Action::SetLanguage(Some(n.to_string()))));
                }
            }
            PaletteMode::Goto => {}
        }
        let q = query.to_lowercase();
        let mut scored: Vec<(i32, usize)> = items.iter().enumerate().filter_map(|(i, it)| fuzzy(&q, &it.0.to_lowercase()).map(|s| (s, i))).collect();
        if !q.is_empty() {
            scored.sort_by_key(|(s, i)| (std::cmp::Reverse(*s), *i));
        }
        let n = scored.len();
        sel = sel.min(n.saturating_sub(1));

        let mut close = false;
        let mut chosen: Option<usize> = None;
        let (up, down, enter, esc) = ctx.input_mut(|i| {
            (
                i.consume_key(Modifiers::NONE, Key::ArrowUp),
                i.consume_key(Modifiers::NONE, Key::ArrowDown),
                i.consume_key(Modifiers::NONE, Key::Enter),
                i.consume_key(Modifiers::NONE, Key::Escape),
            )
        });
        if up {
            sel = sel.saturating_sub(1);
        }
        if down && sel + 1 < n {
            sel += 1;
        }
        if esc {
            close = true;
        }
        let screen = ctx.content_rect();
        let width = 560.0f32.min(screen.width() - 40.0);
        let area_resp = egui::Area::new(egui::Id::unique("palette"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 70.0))
            .show(ctx, |ui| {
                Frame::NONE
                    .fill(t.card)
                    .stroke(Stroke::new(1.0, t.border))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(egui::Shadow { offset: [0, 10], blur: 40, spread: 0, color: Color32::from_black_alpha(110) })
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        let hint = match mode {
                            PaletteMode::Commands => "Type a command or tab name…",
                            PaletteMode::Language => "Select a language…",
                            PaletteMode::Goto => "Line number (or line:column)…",
                        };
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut query)
                                .hint_text(hint)
                                .desired_width(width)
                                .font(FontId::proportional(15.0))
                                .margin(vec2(10.0, 8.0))
                                .frame(Frame::NONE.fill(mix(t.card, t.text, 0.05)).corner_radius(CornerRadius::same(8))),
                        );
                        r.request_focus();
                        if r.changed() {
                            sel = 0;
                        }
                        if mode == PaletteMode::Goto {
                            let total = self.docs[self.active].rope.len_lines();
                            ui.add_space(6.0);
                            ui.label(RichText::new(format!("Current: line {} of {total}", self.docs[self.active].line_of(self.docs[self.active].cursor) + 1)).color(t.text_dim));
                            if enter {
                                let mut parts = query.trim().split([':', ',']);
                                if let Some(l) = parts.next().and_then(|s| s.trim().parse::<usize>().ok()) {
                                    let c = parts.next().and_then(|s| s.trim().parse::<usize>().ok());
                                    self.actions.push(Action::Goto(l, c));
                                }
                                close = true;
                            }
                            return;
                        }
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            for (row, &(_, idx)) in scored.iter().enumerate().take(300) {
                                let (label, detail, _) = &items[idx];
                                let selected = row == sel;
                                let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
                                if selected || resp.hovered() {
                                    ui.painter().rect_filled(rect, CornerRadius::same(7), if selected { mix(t.card, t.accent, 0.18) } else { t.hover });
                                }
                                if selected && (up || down) {
                                    ui.scroll_to_rect(rect, None);
                                }
                                ui.painter().text(pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.5), t.text);
                                if !detail.is_empty() {
                                    let clip = rect.with_min_x(rect.left() + width * 0.45);
                                    ui.painter().with_clip_rect(clip).text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, detail, FontId::proportional(12.0), t.text_faint);
                                }
                                if resp.clicked() {
                                    chosen = Some(idx);
                                }
                            }
                            if scored.is_empty() {
                                ui.label(RichText::new("No matches").color(t.text_dim));
                            }
                        });
                    });
            });
        let palette_rect = area_resp.response.rect;
        if enter && mode != PaletteMode::Goto {
            if let Some(&(_, idx)) = scored.get(sel) {
                chosen = Some(idx);
            }
        }
        if let Some(idx) = chosen {
            let action = items.swap_remove(idx).2;
            self.actions.push(action);
            close = true;
        }
        // Click outside closes.
        if ctx.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !palette_rect.contains(p))) {
            close = true;
        }
        if close {
            self.editor.focus(ctx);
            if !matches!(self.actions.last(), Some(Action::Cmd(Cmd::Languages | Cmd::GotoLine | Cmd::Palette))) {
                // Leave closed.
            }
        } else {
            self.palette = Some((mode, query, sel));
        }
    }

    fn confirm_close_ui(&mut self, ctx: &egui::Context) {
        let Some(id) = self.confirm_close else { return };
        let Some(idx) = self.index_of(id) else {
            self.confirm_close = None;
            self.close_queue.retain(|&q| q != id);
            return;
        };
        let t = self.theme.clone();
        let title = self.docs[idx].title();
        let mut choice = None;
        egui::Modal::new(egui::Id::unique("confirm-close"))
            .frame(Frame::NONE.fill(t.card).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(20)).stroke(Stroke::new(1.0, t.border)))
            .show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new(format!("Save changes to “{title}”?")).size(16.0).color(t.text).strong());
                ui.add_space(4.0);
                ui.label(RichText::new("Your changes will be lost if you don't save them.").color(t.text_dim));
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if ui.button("Don't Save").clicked() {
                        choice = Some(1);
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let save = egui::Button::new(RichText::new("Save").color(t.on_accent)).fill(t.accent);
                        if ui.add(save).clicked() {
                            choice = Some(0);
                        }
                        if ui.button("Cancel").clicked() {
                            choice = Some(2);
                        }
                    });
                });
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    choice = Some(2);
                }
            });
        match choice {
            Some(0) => {
                self.confirm_close = None;
                self.close_queue.retain(|&q| q != id);
                self.save_or_dialog(ctx, idx, true);
            }
            Some(1) => {
                self.confirm_close = None;
                self.close_queue.retain(|&q| q != id);
                self.close_now(idx);
            }
            Some(2) => {
                self.confirm_close = None;
                self.close_queue.clear();
                self.quit_after_queue = false;
            }
            _ => {}
        }
    }

    /// The question at the front of the queue, if any.
    fn ask_ui(&mut self, ctx: &egui::Context) {
        if self.confirm_close.is_some() {
            return;
        }
        let Some(ask) = self.asks.first().cloned() else { return };
        let name = |id: u64| self.index_of(id).map(|i| self.docs[i].title());
        // Buttons: the main one first, then alternatives. Cancel is always there.
        let (title, text, buttons): (String, String, Vec<&str>) = match &ask {
            Ask::Overwrite { doc, .. } => {
                let Some(n) = name(*doc) else {
                    self.asks.remove(0);
                    return;
                };
                (
                    format!("“{n}” changed on disk"),
                    "Another program changed this file after you opened it. Saving replaces that version with yours.".into(),
                    vec!["Save As…", "Replace it"],
                )
            }
            Ask::Reload { doc } => {
                let Some(n) = name(*doc) else {
                    self.asks.remove(0);
                    return;
                };
                (format!("Reload “{n}”?"), "Your unsaved changes to this file will be lost.".into(), vec!["Reload"])
            }
            Ask::Open { target, folder, runnable } => {
                let mut b = Vec::new();
                if folder.is_some() {
                    b.push("Show Folder");
                }
                if !runnable {
                    b.push("Open");
                }
                let note = if *runnable { "\n\nThis kind of file can run code, so it is not opened from here." } else { "" };
                ("Open this link?".into(), format!("{target}{note}"), b)
            }
            Ask::Trust { folder, tool } => (
                format!("Trust this folder to run {tool}?"),
                format!(
                    "{}\n\n{tool} can run programs and scripts that come with this folder. Only trust it if you trust where the files came from.",
                    folder.display()
                ),
                vec!["Use Built-in", "Trust Folder"],
            ),
        };
        let t = self.theme.clone();
        let mut choice = None;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("ask"))
            .frame(Frame::NONE.fill(t.card).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(20)).stroke(Stroke::new(1.0, t.border)))
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new(title).size(16.0).color(t.text).strong());
                ui.add_space(4.0);
                let shown: String = text.chars().take(1500).collect();
                ui.add(egui::Label::new(RichText::new(shown).color(t.text_dim)).wrap());
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        for (k, b) in buttons.iter().enumerate() {
                            let button = if k == 0 {
                                egui::Button::new(RichText::new(*b).color(t.on_accent)).fill(t.accent)
                            } else {
                                egui::Button::new(*b)
                            };
                            if ui.add(button).clicked() {
                                choice = Some(*b);
                            }
                        }
                        cancel = ui.button("Cancel").clicked();
                    });
                });
                cancel |= ui.input(|i| i.key_pressed(Key::Escape));
            });
        if choice.is_none() && !cancel {
            return;
        }
        self.asks.remove(0);
        if cancel {
            self.quit_after_queue = false;
            return;
        }
        match (ask, choice.unwrap_or_default()) {
            (Ask::Overwrite { doc, then_close }, c) => {
                let Some(i) = self.index_of(doc) else { return };
                if c == "Save As…" {
                    self.start_save_as(ctx, i, then_close);
                } else if self.save_doc(i, then_close, true) && then_close {
                    self.close_now(i);
                }
            }
            (Ask::Reload { doc }, _) => self.actions.push(Action::ReloadDiscard(doc)),
            (Ask::Open { folder: Some(f), .. }, "Show Folder") => open_externally(&f),
            (Ask::Open { target, .. }, _) => open_externally(&target),
            (Ask::Trust { .. }, "Use Built-in") => self.beautify(ctx, true),
            (Ask::Trust { folder, .. }, _) => {
                self.settings.trusted_folders.push(folder);
                self.save_settings();
                self.beautify(ctx, false);
            }
        }
    }

    fn toast_ui(&mut self, ctx: &egui::Context) {
        let Some((msg, at, err)) = &self.toast else { return };
        let age = at.elapsed().as_secs_f32();
        let life = if *err { 5.0 } else { 2.5 };
        if age > life {
            self.toast = None;
            return;
        }
        let alpha = ((life - age) / 0.3).clamp(0.0, 1.0);
        let t = &self.theme;
        egui::Area::new(egui::Id::unique("toast"))
            .order(egui::Order::Tooltip)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -36.0))
            .interactable(false)
            .show(ctx, |ui| {
                ui.set_opacity(alpha);
                Frame::NONE
                    .fill(t.card)
                    .stroke(Stroke::new(1.0, if *err { mix(t.card, t.error, 0.6) } else { t.border }))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::symmetric(14, 9))
                    .shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(80) })
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.label(RichText::new(msg.as_str()).color(if *err { t.error } else { t.text }));
                    });
            });
        ctx.request_repaint_after(Duration::from_millis(if age > life - 0.3 { 16 } else { ((life - 0.3 - age) * 1000.0) as u64 }));
    }

    fn update_title(&mut self, ctx: &egui::Context) {
        let d = &self.docs[self.active];
        let title = format!("{}{} — Shirusu", if d.is_dirty() { "● " } else { "" }, d.title());
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }
}

fn encoding_menu(ui: &mut Ui, doc: &Document, actions: &mut Vec<Action>) {
    use encoding_rs::{UTF_8, UTF_16BE, UTF_16LE};
    ui.label(RichText::new("Convert to").small().weak());
    for (label, enc, bom) in [
        ("UTF-8", UTF_8, false),
        ("UTF-8 with BOM", UTF_8, true),
        ("UTF-16 LE BOM", UTF_16LE, true),
        ("UTF-16 BE BOM", UTF_16BE, true),
    ] {
        if ui.add(egui::Button::new(label).selected(doc.encoding == enc && doc.bom == bom)).clicked() {
            actions.push(Action::ConvertEncoding(enc, bom));
        }
    }
    ui.menu_button("Character Sets", |ui| {
        for (group, names) in fileio::CHARSET_GROUPS {
            ui.menu_button(*group, |ui| {
                for n in *names {
                    if let Some(enc) = Encoding::for_label(n.as_bytes()) {
                        if ui.add(egui::Button::new(*n).selected(doc.encoding == enc)).clicked() {
                            actions.push(Action::ConvertEncoding(enc, false));
                        }
                    }
                }
            });
        }
    });
    ui.separator();
    ui.add_enabled_ui(doc.path.is_some(), |ui| {
        ui.menu_button("Reopen with Encoding", |ui| {
            for (label, enc) in [("UTF-8", UTF_8), ("UTF-16 LE", UTF_16LE), ("UTF-16 BE", UTF_16BE)] {
                if ui.button(label).clicked() {
                    actions.push(Action::ReopenWithEncoding(enc));
                }
            }
            for (group, names) in fileio::CHARSET_GROUPS {
                ui.menu_button(*group, |ui| {
                    for n in *names {
                        if let Some(enc) = Encoding::for_label(n.as_bytes()) {
                            if ui.button(*n).clicked() {
                                actions.push(Action::ReopenWithEncoding(enc));
                            }
                        }
                    }
                });
            }
        });
    });
}

fn language_menu(ui: &mut Ui, doc: &Document, actions: &mut Vec<Action>) {
    let names = highlight::language_names();
    if names.is_empty() {
        ui.weak("Loading languages…");
        return;
    }
    if ui.add(egui::Button::new("Plain Text").selected(doc.hl.syntax.is_none())).clicked() {
        actions.push(Action::SetLanguage(None));
    }
    // Group alphabetically like Notepad++.
    let mut groups: Vec<(char, Vec<&str>)> = Vec::new();
    for n in names {
        let c = n.chars().next().unwrap_or('#').to_ascii_uppercase();
        let c = if c.is_ascii_alphabetic() { c } else { '#' };
        match groups.last_mut() {
            Some((g, v)) if *g == c => v.push(n),
            _ => groups.push((c, vec![n])),
        }
    }
    for (c, list) in groups {
        ui.menu_button(c.to_string(), |ui| {
            egui::ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                for n in list {
                    if ui.add(egui::Button::new(n).selected(doc.hl.syntax.as_deref() == Some(n))).clicked() {
                        actions.push(Action::SetLanguage(Some(n.to_string())));
                    }
                }
            });
        });
    }
}

/// Simple subsequence fuzzy match; higher is better.
fn fuzzy(q: &str, s: &str) -> Option<i32> {
    if q.is_empty() {
        return Some(0);
    }
    if let Some(p) = s.find(q) {
        return Some(1000 - p as i32 * 2 - s.len() as i32 / 4);
    }
    let mut score = 0;
    let mut it = s.chars().enumerate();
    let mut last = 0usize;
    for qc in q.chars() {
        if qc == ' ' {
            continue;
        }
        let (i, _) = it.by_ref().find(|(_, c)| *c == qc)?;
        score += if i == last + 1 { 8 } else { 1 };
        last = i;
    }
    Some(score - s.len() as i32 / 8)
}

/// Open a web address, file or folder in the default program.
fn open_externally(target: impl AsRef<std::ffi::OsStr>) {
    if let Ok(mut c) = std::process::Command::new("xdg-open").arg(target).spawn() {
        std::thread::spawn(move || c.wait());
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let debug = std::env::var_os("SHIRUSU_DEBUG_FRAMES").is_some();
        let frame_start = Instant::now();
        if debug {
            eprintln!("frame repaint_causes={:?}", ctx.repaint_causes());
        }
        self.pre_frame(&ctx);
        let t = self.theme.clone();

        egui::Panel::top("menubar")
            .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin { left: 6, right: 8, top: 4, bottom: 0 }))
            .show(ui, |ui| self.menu_bar(ui));
        if self.settings.show_toolbar {
            egui::Panel::top("toolbar")
                .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin { left: 8, right: 8, top: 2, bottom: 2 }))
                .exact_size(36.0)
                .show(ui, |ui| self.toolbar(ui));
        }
        egui::Panel::top("tabs")
            .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin { left: 6, right: 6, top: 0, bottom: 0 }))
            .exact_size(38.0)
            .show(ui, |ui| self.tab_bar(ui));
        if self.settings.show_status_bar {
            egui::Panel::bottom("status")
                .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(8, 0)).stroke(Stroke::NONE))
                .exact_size(26.0)
                .show(ui, |ui| self.status_bar(ui));
        }
        egui::CentralPanel::default().frame(Frame::NONE.fill(t.editor_bg)).show(ui, |ui| {
            self.banners(ui);
            if self.find_open {
                let d = &self.docs[self.active];
                self.search.refresh(d);
            }
            let area = ui.available_rect_before_wrap();
            let matches = if self.find_open {
                Matches { ranges: &self.search.matches, current: self.search.current(&self.docs[self.active]) }
            } else {
                Matches { ranges: &[], current: None }
            };
            if self.reading() {
                let font = self.settings.editor.font_size;
                self.md_preview.show(ui, &self.docs[self.active], &self.theme, font, self.settings.web_images);
                if let Some((line, on)) = self.md_preview.ticked.take() {
                    self.tick_task(line, on);
                }
                if let Some(on) = self.md_preview.always_web.take() {
                    self.settings.web_images = on;
                    self.save_settings();
                }
            } else {
                self.editor.show(ui, &mut self.docs[self.active], &self.settings.editor, &self.theme, matches);
                if self.find_open {
                    self.find_bar(ui, area);
                }
            }
        });
        self.handle_links(&ctx);

        self.palette_ui(&ctx);
        self.confirm_close_ui(&ctx);
        self.ask_ui(&ctx);
        self.toast_ui(&ctx);
        self.process_actions(&ctx);
        // Keyboard focus goes back to the text whenever nothing else holds it
        // (after a dialog closes, a file opens, a menu is dismissed...).
        if self.palette.is_none() && self.confirm_close.is_none() && self.asks.is_empty() && ctx.memory(|m| m.focused().is_none()) {
            self.editor.focus(&ctx);
            ctx.request_repaint();
        }
        self.update_title(&ctx);
        if debug {
            eprintln!("  ui took {:?}", frame_start.elapsed());
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_session();
        self.save_settings();
    }
}

#[cfg(test)]
mod ui_tests {
    //! Drive the real window headlessly: keystrokes, menus, dialogs.
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn isolated_env() -> PathBuf {
        static ONCE: std::sync::Once = std::sync::Once::new();
        let dir = std::env::temp_dir().join(format!("shirusu-ui-test-{}", std::process::id()));
        ONCE.call_once(|| {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            // SAFETY: set once before any App (and its threads) exist.
            unsafe {
                std::env::set_var("XDG_CONFIG_HOME", dir.join("config"));
                std::env::set_var("XDG_STATE_HOME", dir.join("state"));
                std::env::set_var("XDG_CACHE_HOME", dir.join("cache"));
                std::env::set_var("XDG_RUNTIME_DIR", dir.join("run"));
            }
        });
        dir
    }

    fn harness(files: Vec<PathBuf>) -> Harness<'static, App> {
        let mut h = Harness::builder()
            .with_size(vec2(1000.0, 700.0))
            .with_max_steps(400)
            .build_eframe(move |cc| {
                crate::fonts::install(&cc.egui_ctx);
                App::new(cc, files, state::Store::open())
            });
        h.run_steps(3);
        h
    }

    fn text(h: &Harness<'_, App>) -> String {
        h.state().doc().rope.to_string()
    }

    fn type_str(h: &mut Harness<'_, App>, s: &str) {
        h.event(egui::Event::Text(s.into()));
        h.run_steps(2);
    }

    fn press(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
        h.key_press_modifiers(m, k);
        h.run_steps(2);
    }

    #[test]
    fn editing_find_replace_palette_and_files() {
        let dir = isolated_env();

        // ---- typing, undo, duplicate, line moves
        let mut h = harness(vec![]);
        type_str(&mut h, "hello world");
        press(&mut h, Modifiers::NONE, Key::Enter);
        type_str(&mut h, "second");
        assert_eq!(text(&h), "hello world\nsecond");
        press(&mut h, Modifiers::COMMAND, Key::D);
        assert_eq!(text(&h), "hello world\nsecond\nsecond");
        press(&mut h, Modifiers::COMMAND, Key::Z);
        assert_eq!(text(&h), "hello world\nsecond");
        press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowUp);
        assert_eq!(text(&h), "second\nhello world");
        press(&mut h, Modifiers::COMMAND, Key::Y);
        // ---- select word with shift+ctrl+left, uppercase via shortcut
        press(&mut h, Modifiers::COMMAND, Key::End);
        press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::ArrowLeft);
        press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::U);
        assert_eq!(text(&h), "second\nhello WORLD");

        // ---- find bar: Ctrl+F, type, Enter, replace all
        press(&mut h, Modifiers::COMMAND, Key::H);
        assert!(h.state().find_open && h.state().replace_open);
        h.state_mut().search.query.text = "o".into();
        h.state_mut().search.query.case = true;
        h.state_mut().search.replace = "0".into();
        h.run_steps(3);
        assert_eq!(h.state().search.matches.len(), 2, "matches: {:?}", h.state().search.matches);
        h.get_by_label("Replace All").click();
        h.run_steps(3);
        assert_eq!(text(&h), "sec0nd\nhell0 WORLD");
        press(&mut h, Modifiers::NONE, Key::Escape);

        // ---- command palette: Ctrl+Shift+P, filter, Enter
        press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        assert!(h.state().palette.is_some());
        h.state_mut().palette.as_mut().unwrap().1 = "select all".into();
        h.run_steps(2);
        press(&mut h, Modifiers::NONE, Key::Enter);
        assert!(h.state().palette.is_none());
        let d = h.state().doc();
        assert_eq!(d.selection(), (0, d.len_chars()));

        // ---- closing a dirty tab asks first
        press(&mut h, Modifiers::COMMAND, Key::W);
        h.run_steps(2);
        assert!(h.state().confirm_close.is_some());
        h.get_by_label("Don't Save").click();
        h.run_steps(3);
        assert_eq!(h.state().docs.len(), 1);
        assert_eq!(text(&h), "");

        // ---- Beautify from the toolbar: JSON gets laid out, one undo step reverts it
        type_str(&mut h, r#"{"a":1,"b":[true,null]}"#);
        h.state_mut().actions.push(Action::SetLanguage(Some("JSON".into())));
        h.run_steps(2);
        h.get_by_label("Beautify / Format").click();
        h.run_steps(3);
        assert_eq!(text(&h), "{\n    \"a\": 1,\n    \"b\": [\n        true,\n        null\n    ]\n}\n");
        h.get_by_label("Undo").click();
        h.run_steps(3);
        assert_eq!(text(&h), r#"{"a":1,"b":[true,null]}"#);
        // Selected lines only, keeping their indentation.
        let css = "a{color:red}\n  b{margin:0;padding:1px}\nc{}";
        h.state_mut().doc_mut().select(0, 0);
        press(&mut h, Modifiers::COMMAND, Key::A);
        type_str(&mut h, css);
        h.state_mut().actions.push(Action::SetLanguage(Some("CSS".into())));
        h.run_steps(2);
        let d = h.state_mut().doc_mut();
        let (s, e) = (d.line_start(1), d.line_end(1));
        d.select(s + 3, e - 2);
        press(&mut h, Modifiers::COMMAND | Modifiers::ALT | Modifiers::SHIFT, Key::B);
        assert_eq!(text(&h), "a{color:red}\n  b {\n      margin: 0;\n      padding: 1px;\n  }\nc{}");
        press(&mut h, Modifiers::COMMAND, Key::A);
        press(&mut h, Modifiers::NONE, Key::Delete);
        // Toolbar toggles mirror the settings.
        let wrap = h.state().settings.editor.word_wrap;
        h.get_by_label("Word Wrap").click();
        h.run_steps(2);
        assert_eq!(h.state().settings.editor.word_wrap, !wrap);
        h.get_by_label("Word Wrap").click();
        h.run_steps(2);

        // ---- Markdown: reading view toggle and following a [[wiki link]]
        let vault = dir.join("vault");
        std::fs::create_dir_all(vault.join(".obsidian")).unwrap();
        std::fs::create_dir_all(vault.join("sub")).unwrap();
        std::fs::write(vault.join("Here.md"), "# Here\n\nGo to [[Target Note]].\n").unwrap();
        std::fs::write(vault.join("sub/Target Note.md"), "# Target\n").unwrap();
        h.state_mut().open_paths(vec![vault.join("Here.md")]);
        h.run_steps(3);
        assert!(!h.state().reading());
        press(&mut h, Modifiers::COMMAND, Key::E);
        h.run_steps(3);
        assert!(h.state().reading());
        // Typing does nothing in reading view.
        type_str(&mut h, "zz");
        assert_eq!(text(&h), "# Here\n\nGo to [[Target Note]].\n");
        h.get_by_label("Target Note").click();
        h.run_steps(4);
        assert_eq!(h.state().doc().path.as_deref(), Some(vault.join("sub/Target Note.md").as_path()));
        assert!(h.state().reading(), "followed links open in reading view");
        // Ticking a task changes the text, and only that character.
        std::fs::write(vault.join("Tasks.md"), "# T\n\n- [ ] one\n- [x] two\n\n![[Other]]\n").unwrap();
        std::fs::write(vault.join("Other.md"), "- [ ] elsewhere\n").unwrap();
        h.state_mut().open_paths(vec![vault.join("Tasks.md")]);
        h.state_mut().doc_mut().md_reading = true;
        h.run_steps(5);
        h.get_by_label("Task on line 3").click();
        h.run_steps(4);
        assert_eq!(text(&h), "# T\n\n- [x] one\n- [x] two\n\n![[Other]]\n");
        assert!(h.state().doc().is_dirty() && h.state().reading());
        h.get_by_label("Task on line 4").click();
        h.run_steps(4);
        h.get_by_label("Task on line 3").click();
        h.run_steps(4);
        assert_eq!(text(&h), "# T\n\n- [ ] one\n- [ ] two\n\n![[Other]]\n");
        // Boxes of an embedded note belong to that note.
        assert!(h.query_by_label("Task on line 1").is_none());
        press(&mut h, Modifiers::COMMAND, Key::S);
        h.run_steps(3);
        assert_eq!(std::fs::read_to_string(vault.join("Tasks.md")).unwrap(), "# T\n\n- [ ] one\n- [ ] two\n\n![[Other]]\n");
        press(&mut h, Modifiers::COMMAND, Key::W);
        h.run_steps(3);
        h.state_mut().open_paths(vec![vault.join("sub/Target Note.md")]);
        h.state_mut().doc_mut().md_reading = true;
        h.run_steps(3);
        // Folding, links to headings here and in other notes, copying code.
        let long = "text\n\n".repeat(150);
        std::fs::write(vault.join("Long.md"), format!("[down](#the-end)\n\n<details><summary>More</summary>hidden words</details>\n\n```sh\necho hi\n```\n\n{long}## The end\n\nlast\n")).unwrap();
        std::fs::write(vault.join("Jump.md"), "[[Long#The end|go]]\n").unwrap();
        h.state_mut().open_paths(vec![vault.join("Long.md")]);
        h.state_mut().doc_mut().md_reading = true;
        h.run_steps(6);
        assert!(h.query_by_label_contains("hidden words").is_none());
        h.get_by_role_and_label(egui::accesskit::Role::DisclosureTriangle, "More").click();
        h.run_steps(4);
        assert!(h.query_by_label_contains("hidden words").is_some());
        assert!(h.query_by_label("last").is_none());
        h.get_by_label("Copy code").click();
        h.run_steps(2);
        h.get_by_role_and_label(egui::accesskit::Role::Link, "down").click();
        h.run_steps(8);
        assert!(h.query_by_label("last").is_some(), "the heading was not scrolled to");
        h.state_mut().open_paths(vec![vault.join("Jump.md")]);
        h.state_mut().doc_mut().md_reading = true;
        h.run_steps(4);
        h.get_by_role_and_label(egui::accesskit::Role::Link, "go").click();
        h.run_steps(8);
        assert!(h.query_by_label("last").is_some());
        press(&mut h, Modifiers::COMMAND, Key::W);
        press(&mut h, Modifiers::COMMAND, Key::W);
        h.run_steps(3);
        h.state_mut().open_paths(vec![vault.join("sub/Target Note.md")]);
        h.state_mut().doc_mut().md_reading = true;
        h.run_steps(3);
        h.get_by_label("Plain text").click();
        h.run_steps(3);
        assert!(!h.state().reading());
        press(&mut h, Modifiers::COMMAND, Key::W);
        press(&mut h, Modifiers::COMMAND, Key::W);
        h.run_steps(3);

        // ---- open a windows-1251 CRLF file, edit, save: encoding and EOL kept
        let file = dir.join("cyr.txt");
        let (bytes, _, _) = encoding_rs::WINDOWS_1251.encode("Привет, как дела?\r\nЭто проверка кодировки.\r\n");
        std::fs::write(&file, &bytes).unwrap();
        h.state_mut().open_paths(vec![file.clone()]);
        h.run_steps(3);
        {
            let d = h.state().doc();
            assert_eq!(d.encoding.name(), "windows-1251");
            assert_eq!(d.eol, Eol::CrLf);
        }
        press(&mut h, Modifiers::COMMAND, Key::End);
        type_str(&mut h, "Ещё");
        press(&mut h, Modifiers::COMMAND, Key::S);
        let (expected, _, _) = encoding_rs::WINDOWS_1251.encode("Привет, как дела?\r\nЭто проверка кодировки.\r\nЕщё");
        assert_eq!(std::fs::read(&file).unwrap(), expected.to_vec());
        assert!(!h.state().doc().is_dirty());

        // ---- unsaved untitled work survives a restart (session backup)
        press(&mut h, Modifiers::COMMAND, Key::N);
        type_str(&mut h, "unsaved note");
        h.state_mut().save_session();
        drop(h);
        let h2 = harness(vec![]);
        let restored: Vec<String> = h2.state().docs.iter().map(|d| d.rope.to_string()).collect();
        assert!(restored.iter().any(|t| t == "unsaved note"), "restored: {restored:?}");
        assert!(h2.state().docs.iter().any(|d| d.path.as_ref() == Some(&file)));
        drop(h2);
        prompts_protect_files(&dir);
    }

    /// Runs after the test above: both use the same (single) session folder.
    fn prompts_protect_files(dir: &std::path::Path) {
        use std::os::unix::fs::PermissionsExt;
        let mut h = harness(vec![]);
        let f = dir.join("shared.txt");
        std::fs::write(&f, "one").unwrap();
        h.state_mut().open_paths(vec![f.clone()]);
        h.run_steps(3);

        // ---- someone else changes the file: saving asks first
        type_str(&mut h, "mine ");
        std::fs::write(&f, "from elsewhere").unwrap();
        press(&mut h, Modifiers::COMMAND, Key::S);
        h.run_steps(3);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "from elsewhere");
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "from elsewhere");
        press(&mut h, Modifiers::COMMAND, Key::S);
        h.run_steps(3);
        h.get_by_label("Replace it").click();
        h.run_steps(3);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "mine one");
        assert!(!h.state().doc().is_dirty());

        // ---- reloading with unsaved changes asks first
        type_str(&mut h, "x");
        h.state_mut().actions.push(Action::ReloadActive);
        h.run_steps(3);
        assert_eq!(h.state().asks.len(), 1);
        assert!(h.state().doc().is_dirty());
        h.get_by_label("Reload").click();
        h.run_steps(4);
        assert_eq!(text(&h), "mine one");

        // ---- a tab whose file cannot be read is never saved over it
        let mut d = Document::lazy(f.clone());
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o200)).unwrap();
        assert!(d.load_now(None).is_err());
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
        h.state_mut().docs.push(d);
        let last = h.state().docs.len() - 1;
        h.state_mut().active = last;
        type_str(&mut h, "zzz");
        press(&mut h, Modifiers::COMMAND, Key::S);
        assert_eq!(std::fs::read_to_string(&f).unwrap(), "mine one");
        h.state_mut().close_now(last);

        // ---- read-only files stay as they are
        let ro = dir.join("ro.txt");
        std::fs::write(&ro, "keep").unwrap();
        std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o444)).unwrap();
        h.state_mut().open_paths(vec![ro.clone()]);
        h.run_steps(3);
        h.state_mut().actions.push(Action::Cmd(Cmd::DeleteLine));
        type_str(&mut h, "zzz");
        assert_eq!(text(&h), "keep");

        // ---- quitting with restoring off asks about unsaved tabs, then quits
        let i = h.state().docs.len() - 1;
        h.state_mut().close_now(i);
        h.state_mut().settings.restore_session = false;
        h.state_mut().new_doc();
        h.run_steps(2);
        type_str(&mut h, "do not lose me");
        let ctx = h.ctx.clone();
        h.state_mut().close_window(&ctx);
        h.run_steps(3);
        assert!(h.state().confirm_close.is_some() && !h.state().quitting);
        h.get_by_label("Cancel").click();
        h.run_steps(3);
        assert!(!h.state().quit_after_queue);
        assert!(h.state().docs.iter().any(|d| d.rope == "do not lose me"));
        h.state_mut().close_window(&ctx);
        let mut n = 0;
        while !h.state().quitting && n < 20 {
            h.run_steps(2);
            if h.state().confirm_close.is_some() {
                h.get_by_label("Don't Save").click();
            }
            n += 1;
        }
        assert!(h.state().quitting);
    }
}

#[cfg(test)]
mod screenshots {
    //! `cargo test screenshots -- --ignored` renders the UI to PNG files
    //! (in $SHIRUSU_SHOTS or the temp folder) for visual review.
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    #[test]
    #[ignore]
    fn render_screens() {
        let out = std::env::var_os("SHIRUSU_SHOTS").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        let sample = std::env::var_os("SHIRUSU_SAMPLE").map(PathBuf::from).expect("set SHIRUSU_SAMPLE to a file");
        let tmp = std::env::temp_dir().join(format!("shirusu-shots-{}", std::process::id()));
        // SAFETY: single test, set before the App exists.
        unsafe {
            std::env::set_var("XDG_CONFIG_HOME", tmp.join("config"));
            std::env::set_var("XDG_STATE_HOME", tmp.join("state"));
            std::env::set_var("XDG_RUNTIME_DIR", tmp.join("run"));
        }
        let mut h: Harness<'static, App> = Harness::builder()
            .with_size(vec2(1100.0, 720.0))
            .with_max_steps(400)
            .wgpu()
            .allow_missing_glyphs()
            .build_eframe(move |cc| {
                crate::fonts::install(&cc.egui_ctx);
                App::new(cc, vec![sample], state::Store::open())
            });
        // Wait for the grammars to load.
        for _ in 0..200 {
            if crate::highlight::get().is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        h.run_steps(4);
        let shot = |h: &mut Harness<'static, App>, name: &str| {
            h.run_steps(3);
            let img = h.render().expect("render");
            img.save(out.join(format!("shirusu-{name}.png"))).unwrap();
        };
        shot(&mut h, "1-editor");
        if let Some(md) = std::env::var_os("SHIRUSU_MD") {
            h.state_mut().open_paths(vec![PathBuf::from(md)]);
            h.run_steps(3);
            shot(&mut h, "6-markdown-plain");
            h.get_by_label("Reading view").click();
            for _ in 0..30 {
                h.run_steps(2);
                std::thread::sleep(Duration::from_millis(30));
            }
            assert!(h.state().reading());
            shot(&mut h, "7-markdown-reading");
            h.hover_at(pos2(500.0, 400.0));
            for page in 1..14 {
                for _ in 0..12 {
                    h.event(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, -50.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers: Modifiers::NONE,
                    });
                    h.run_steps(4);
                }
                shot(&mut h, &format!("8-markdown-page-{page:02}"));
            }
            h.get_by_label("Plain text").click();
            h.run_steps(3);
            assert!(!h.state().reading());
            let _ = h.state_mut().docs.pop();
            h.state_mut().active = 0;
        }
        h.key_press_modifiers(Modifiers::COMMAND, Key::H);
        h.run_steps(2);
        h.state_mut().search.query.text = "doc".into();
        shot(&mut h, "2-find");
        h.key_press(Key::Escape);
        h.run_steps(2);
        h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        h.run_steps(2);
        h.state_mut().palette.as_mut().unwrap().1 = "line".into();
        shot(&mut h, "3-palette");
        h.key_press(Key::Escape);
        h.run_steps(2);
        h.state_mut().docs[0].type_text("x");
        h.key_press_modifiers(Modifiers::COMMAND, Key::W);
        shot(&mut h, "4-confirm");
        h.key_press(Key::Escape);
        h.run_steps(2);
        if let Some(big) = std::env::var_os("SHIRUSU_BIG").map(PathBuf::from) {
            let t0 = Instant::now();
            h.state_mut().open_paths(vec![big]);
            h.run_steps(1);
            eprintln!("open big: {:?}", t0.elapsed());
            h.state_mut().settings.editor.word_wrap = true;
            h.state_mut().settings.editor.show_whitespace = true;
            h.run_steps(2);
            let t0 = Instant::now();
            h.key_press_modifiers(Modifiers::COMMAND, Key::End);
            h.step();
            eprintln!("jump to end frame: {:?}", t0.elapsed());
            let t0 = Instant::now();
            for _ in 0..30 {
                h.key_press(Key::PageUp);
                h.step();
            }
            eprintln!("30 page-ups: {:?}", t0.elapsed());
            shot(&mut h, "5-big-wrapped");
        }
    }

    /// Small pages made to crash or stall the reading view.
    #[test]
    fn hostile_pages_are_survived() {
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        let theme = crate::theme::Theme::new(Default::default());
        let mut view = crate::mdview::Preview::default();
        let pages = [
            "<h1>".repeat(60) + "x",
            "<big>".repeat(60) + "x",
            "<small>".repeat(60) + "x",
            "https://a.b/c ".repeat(5000),
            "<details open>".repeat(60) + "x",
            "<table><td>".repeat(30) + "x",
            format!("|{}\n|{}\n|{}\n", "a|".repeat(1000), "-|".repeat(1000), "b|".repeat(1000)),
            "$x$ ".repeat(8000),
            "![[nope]] ![x](nope.png)\n\n".repeat(400),
            "> ".repeat(3000) + "x",
            "- a\n".repeat(5000),
            "x".repeat(300_000),
        ];
        for p in pages {
            let name: String = p.chars().take(12).collect();
            let doc = Document::from_text(p, None, "t.md".into());
            let mut worst = Duration::ZERO;
            for _ in 0..4 {
                let t0 = Instant::now();
                let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, 900.0));
                ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| view.show(ui, &doc, &theme, 14.0, false)).textures_delta.clear();
                worst = worst.max(t0.elapsed());
            }
            eprintln!("{name:?} {worst:?}");
            assert!(worst < Duration::from_secs(4), "{name:?} {worst:?}");
        }
    }

    /// Draws every Markdown file listed in SHIRUSU_MD_LIST, looking for
    /// crashes and slow frames.
    #[test]
    #[ignore]
    fn markdown_corpus() {
        let list = std::fs::read_to_string(std::env::var("SHIRUSU_MD_LIST").unwrap()).unwrap();
        let ctx = egui::Context::default();
        crate::fonts::install(&ctx);
        highlight::start_loading_blocking();
        let theme = crate::theme::Theme::new(Default::default());
        let start = Instant::now();
        let (mut n, mut worst) = (0, Vec::new());
        let mut view = crate::mdview::Preview::default();
        for f in list.lines() {
            if start.elapsed().as_secs() > 45 {
                break;
            }
            let Ok(doc) = Document::open(std::path::Path::new(f)) else { continue };
            let mut slow = Duration::ZERO;
            // A normal window, then one tall enough to draw everything.
            for height in [900.0, 900.0, 60_000.0] {
                let t0 = Instant::now();
                let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(900.0, height));
                let out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| view.show(ui, &doc, &theme, 14.0, false));
                let mut out = out;
                out.textures_delta.clear();
                if height < 1000.0 {
                    slow = slow.max(t0.elapsed());
                }
                let _ = ctx.tessellate(out.shapes, 1.0);
            }
            n += 1;
            worst.push((slow, f.to_string()));
        }
        worst.sort();
        eprintln!("{n} files in {:?}", start.elapsed());
        for (t, f) in worst.iter().rev().take(8) {
            eprintln!("{t:?} {f}");
        }
    }
}

/// A file name with the right extension, for formatters that pick their
/// language from it when the document has not been saved yet.
fn fake_file_name(lang: Option<&str>) -> String {
    let ext = lang
        .and_then(highlight::syntax_by_name)
        .and_then(|s| s.file_extensions.first().cloned())
        .unwrap_or_else(|| "txt".into());
    format!("untitled.{ext}")
}

/// The Markdown view switch at the right of the toolbar:
/// "Markdown view  [ Plain text | Reading view ]". Returns a new state when clicked.
fn markdown_toggle(ui: &mut Ui, t: &Theme, reading: bool, ctx: &egui::Context) -> Option<bool> {
    let font = FontId::proportional(12.5);
    let segs = [
        (false, format!("{}  Plain text", icon::CODE_SIMPLE), "Plain text: the raw Markdown, editable."),
        (true, format!("{}  Reading view", icon::BOOK_OPEN_TEXT), "Reading view: the note formatted like Obsidian shows it (headings, lists, tables, images, links). Click links to follow them."),
    ];
    let pad = 12.0;
    let widths: Vec<f32> = segs
        .iter()
        .map(|(_, s, _)| ui.painter().layout_no_wrap(s.clone(), font.clone(), t.text).size().x + pad * 2.0)
        .collect();
    let total = widths.iter().sum::<f32>() + 6.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 28.0), Sense::hover());
    let p = ui.painter();
    p.rect(rect, CornerRadius::same(9), mix(t.chrome, t.text, 0.05), Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let shortcut = ctx.format_shortcut(&Cmd::MarkdownReading.shortcuts()[0]);
    let mut x = rect.left() + 3.0;
    let mut clicked = None;
    for ((value, label, tip), w) in segs.iter().zip(&widths) {
        let r = egui::Rect::from_min_size(pos2(x, rect.top() + 3.0), vec2(*w, rect.height() - 6.0));
        x += w;
        let resp = ui.interact(r, ui.scope_id().with(("md-view", *value)), Sense::click());
        let active = reading == *value;
        let hovered = resp.hovered() && !active;
        if active {
            ui.painter().rect_filled(r, CornerRadius::same(7), t.accent);
        } else if hovered {
            ui.painter().rect_filled(r, CornerRadius::same(7), t.hover);
        }
        let color = if active { t.on_accent } else if hovered { t.text } else { t.text_dim };
        ui.painter().text(r.center(), Align2::CENTER_CENTER, label, font.clone(), color);
        let name = label.split_whitespace().skip(1).collect::<Vec<_>>().join(" ");
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, &name));
        let resp = resp.on_hover_text(format!("{tip}\nSwitch with {shortcut}"));
        if resp.clicked() && !active {
            clicked = Some(*value);
        }
    }
    ui.add_space(6.0);
    ui.label(RichText::new(format!("{}  Markdown view", icon::MARKDOWN_LOGO)).size(12.5).color(t.text_dim));
    clicked
}
