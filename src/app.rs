//! The application window: menus, tabs, status bar, find bar, palette.

#[path = "app_files.rs"]
mod app_files;
#[path = "panes.rs"]
mod panes;
#[path = "settings_ui.rs"]
mod settings_ui;

use app_files::{FindFiles, NameDialog, NameFor, Quick, Where};
use crate::macros::{self, Step};
use crate::cli;
use crate::document::{DiskChange, Document};
use crate::editor::{self, Editor, Matches};
use crate::fileio::{self, Eol};
use crate::format;
use crate::highlight;
use crate::markdown;
use crate::mdwrite;
use crate::ops;
use crate::search::{self, SearchState};
use crate::state::{self, Settings, Watcher};
use crate::theme::{Palette, PaletteWatcher, Theme, mix};
use crate::tree::{self, Tree};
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
    AutoClose,
    AddNext,
    SplitView,
    OtherSide,
    RecordMacro,
    PlayMacro,
    PlayToEnd,
    SaveMacro,
    TabList,
    Fold,
    FoldAll,
    UnfoldAll,
    Bookmark,
    NextBookmark,
    PrevBookmark,
    ClearBookmarks,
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
    Preferences,
    FollowEnd,
    Menus,
    TextMenu,
    NextPart,
    MdBold,
    MdItalic,
    MdLink,
    Headings,
    Beautify,
    BeautifyBuiltin,
    Toolbar,
    MarkdownReading,
    MarkdownSplit,
    QuickOpen,
    FindInFiles,
    FindList,
    FolderFocus,
    OpenDir,
    CloseDir,
    FolderPanel,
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
        Cmd::FindNext, Cmd::FindPrev, Cmd::GotoLine, Cmd::WordWrap, Cmd::Whitespace, Cmd::AutoClose, Cmd::AddNext, Cmd::SplitView, Cmd::OtherSide,
        Cmd::RecordMacro, Cmd::PlayMacro, Cmd::PlayToEnd, Cmd::SaveMacro, Cmd::TabList, Cmd::Fold, Cmd::FoldAll, Cmd::UnfoldAll,
        Cmd::Bookmark, Cmd::NextBookmark, Cmd::PrevBookmark, Cmd::ClearBookmarks, Cmd::LineNumbers,
        Cmd::IndentGuides, Cmd::StatusBar, Cmd::ZoomIn, Cmd::ZoomOut, Cmd::ZoomReset, Cmd::Palette, Cmd::Languages,
        Cmd::NextTab, Cmd::PrevTab, Cmd::EolLf, Cmd::EolCrLf, Cmd::EolCr, Cmd::CopyPath, Cmd::CopyName,
        Cmd::OpenFolder, Cmd::Preferences, Cmd::OpenSettings, Cmd::Beautify, Cmd::BeautifyBuiltin, Cmd::Toolbar, Cmd::MarkdownReading,
        Cmd::OpenDir, Cmd::CloseDir, Cmd::FolderPanel, Cmd::MarkdownSplit, Cmd::FollowEnd, Cmd::Menus, Cmd::TextMenu, Cmd::NextPart, Cmd::MdBold, Cmd::MdItalic, Cmd::MdLink, Cmd::Headings,
        Cmd::QuickOpen, Cmd::FindInFiles, Cmd::FindList, Cmd::FolderFocus,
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
            AutoClose => "Close Brackets Automatically",
            TabList => "List of Open Tabs…",
            AddNext => "Add Cursor at Next Match",
            SplitView => "Split View",
            OtherSide => "Go to Other Side",
            RecordMacro => "Record or Stop Macro",
            PlayMacro => "Play Macro",
            PlayToEnd => "Play Macro to End of File",
            SaveMacro => "Save Macro As…",
            Fold => "Fold or Unfold Here",
            FoldAll => "Fold All",
            UnfoldAll => "Unfold All",
            Bookmark => "Set or Remove Bookmark",
            NextBookmark => "Next Bookmark",
            PrevBookmark => "Previous Bookmark",
            ClearBookmarks => "Remove All Bookmarks",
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
            Preferences => "Settings…",
            Beautify => "Beautify / Format",
            BeautifyBuiltin => "Beautify with Built-in Formatter",
            Toolbar => "Toolbar",
            OpenDir => "Open Folder…",
            CloseDir => "Close Folder",
            FolderPanel => "Folder Panel",
            QuickOpen => "Open File by Name…",
            FindInFiles => "Find in Files…",
            FindList => "List All Matches",
            FolderFocus => "Go to Folder Panel",
            MarkdownReading => "Markdown: Reading View (formatted) / Plain Text",
            MdBold => "Markdown: Bold",
            MdItalic => "Markdown: Italic",
            MdLink => "Markdown: Link",
            Menus => "Go to the Menus",
            TextMenu => "Menu of the Text",
            NextPart => "Go to the Next Part of the Window",
            FollowEnd => "Follow the End of the File (Log)",
            Headings => "Markdown: List of Headings…",
            MarkdownSplit => "Markdown: Text and Reading View Side by Side",
        }
    }

    /// The ones the user chose, or the usual ones.
    fn shortcuts(self) -> Vec<KeyboardShortcut> {
        settings_ui::own_keys(self).unwrap_or_else(|| self.usual_shortcuts().to_vec())
    }

    fn usual_shortcuts(self) -> &'static [KeyboardShortcut] {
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
            OpenDir => sc!(CS, Key::O),
            FolderPanel => sc!(C, Key::B),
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
            Palette => sc!(CS, Key::P),
            QuickOpen => sc!(C, Key::P),
            AddNext => sc!(CA, Key::D),
            SplitView => sc!(CA, Key::V),
            OtherSide => sc!(N, Key::F8),
            RecordMacro => sc!(CS, Key::R),
            PlayMacro => sc!(CA, Key::R),
            Fold => sc!(CA, Key::F),
            FoldAll => sc!(Modifiers::ALT, Key::Num1),
            UnfoldAll => sc!(CA, Key::Num1),
            Bookmark => sc!(C, Key::F2),
            NextBookmark => sc!(Modifiers::NONE, Key::F2),
            PrevBookmark => sc!(Modifiers::SHIFT, Key::F2),
            FindInFiles => sc!(CS, Key::F),
            FolderFocus => sc!(CS, Key::B),
            Languages => sc!(CS, Key::G),
            NextTab => sc!(C, Key::Tab; C, Key::PageDown),
            PrevTab => sc!(CS, Key::Tab; C, Key::PageUp),
            MarkdownReading => sc!(C, Key::E),
            MarkdownSplit => sc!(CS, Key::E),
            Preferences => sc!(C, Key::Comma),
            MdBold => sc!(CA, Key::B),
            Menus => sc!(N, Key::F10),
            TextMenu => sc!(S, Key::F10),
            NextPart => sc!(N, Key::F6),
            MdItalic => sc!(CA, Key::I),
            MdLink => sc!(CA, Key::K),
            Headings => sc!(CA, Key::O),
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
                | MdBold | MdItalic | MdLink
        )
    }

    /// What a macro remembers.
    fn recordable(self) -> bool {
        use Cmd::*;
        self.edits() && !matches!(self, Beautify | BeautifyBuiltin) || matches!(self, FindNext | FindPrev | SelectAll | NextBookmark | PrevBookmark | AddNext)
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
    /// Open something that was there before, never making a new file of it.
    OpenAgain(PathBuf),
    ClearRecent,
    ConvertEncoding(&'static Encoding, bool),
    ReopenWithEncoding(&'static Encoding),
    SetLanguage(Option<String>),
    AutoLanguage,
    /// Close one side of a split window; show a tab on the other side.
    ClosePane { right: bool },
    OtherSide(usize),
    PlayNamed(usize, bool),
    DropMacro(usize),
    IndentForAll,
    SaveAdmin(u64),
    SetTabWidth(usize),
    SetSpaces(bool),
    ReloadActive,
    /// Reload even though unsaved changes are lost.
    ReloadDiscard(u64),
    SetReading(bool),
    KeepMine,
    /// A line from 1, a column from 0 and how much to select there.
    OpenAt { doc: Option<u64>, path: Option<PathBuf>, line: usize, col: usize, len: usize },
    Goto(usize, Option<usize>),
    SaveClose,
    /// A link: where it is written, and on which side it was clicked.
    Follow { url: String, from: Option<PathBuf>, right: bool },
    /// A heading, by its line: in the text or on the page.
    Heading(usize),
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
/// Text and page beside each other.
#[derive(Clone, Copy)]
struct Synced {
    doc: u64,
    revision: u64,
    /// The line both show, and that at the top of the text.
    line: f32,
    top: f32,
    /// Of the page.
    offset: f32,
}

#[derive(Clone, Debug, PartialEq)]
enum Ask {
    /// Close the window although files are being replaced.
    CloseWork,
    /// Saving would replace a version of the file we have not seen.
    Overwrite { doc: u64, path: PathBuf, then_close: bool, utf8: bool },
    /// Reloading would drop unsaved changes.
    Reload { doc: u64 },
    /// A link in a Markdown file that is not a web page or a note.
    Open { target: String, folder: Option<PathBuf>, runnable: bool },
    /// The formatter can run code that belongs to the folder.
    Trust { doc: u64, folder: PathBuf, tool: String },
    /// Replace in all the files found.
    ReplaceFiles { files: usize, count: usize },
    Trash { path: PathBuf },
    /// `broken`: bytes of the file could not be read as text.
    Admin { doc: u64, real: PathBuf, broken: bool },
    /// The encoding of the file cannot store this text.
    Utf8 { doc: u64, path: PathBuf, why: String, overwrite: bool },
}

struct AdminSave {
    doc: u64,
    path: PathBuf,
    revision: u64,
    /// The file as it was right after it was written.
    rx: mpsc::Receiver<Result<Option<fileio::Stamp>, String>>,
}

#[derive(PartialEq, Clone, Copy)]
enum PaletteMode {
    Commands,
    Files,
    Tabs,
    Headings,
    Language,
    Goto,
}

pub struct App {
    docs: Vec<Document>,
    active: usize,
    editor: Editor,
    theme: Theme,
    palette_watch: PaletteWatcher,
    /// The colours the desktop has, if it says so.
    desktop: Option<Palette>,
    settings_win: Option<settings_ui::SettingsWin>,
    settings: Settings,
    search: SearchState,
    find_open: bool,
    outline: Vec<mdwrite::Heading>,
    /// The keyboard goes to the menus.
    menu_focus: bool,
    /// Open the menu of the text, and where it was opened that way.
    menu_key: bool,
    menu_at: Option<egui::Pos2>,
    /// Words in a file: its id, its revision and what was selected.
    words: Option<((u64, u64, Vec<(usize, usize)>), usize)>,
    /// The matches are marked on the page of this file without the find bar.
    page_marks: Option<u64>,
    replace_open: bool,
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
    ipc_rx: Option<mpsc::Receiver<cli::Request>>,
    /// Programs that wait until these files are closed.
    waiting: Vec<(cli::Waiter, Vec<u64>)>,
    watcher: Watcher,
    /// The frame in which `toast` was set.
    toast_frame: u64,
    toast: Option<(String, Instant, bool)>,
    store: state::Store,
    /// The last attempt to back up unsaved text failed.
    backup_failed: bool,
    /// The settings that could not be saved because of an error in the file, and
    /// the last good ones from it: tried again when something else changes.
    settings_refused: Option<(String, String)>,
    /// The settings as they are in the file; `None` while the file has an error.
    settings_on_disk: Option<String>,
    last_backup: Instant,
    last_title: String,
    actions: Vec<Action>,
    /// By its id.
    tab_drag: Option<u64>,
    /// The find field should get the keyboard as soon as it is on screen.
    focus_find: bool,
    /// `Aa` and `Replace All` in the find bar, for the Tab key.
    find_buttons: Option<(egui::Id, egui::Id)>,
    settings_path: PathBuf,
    fmt_tx: mpsc::Sender<FormatDone>,
    fmt_rx: mpsc::Receiver<FormatDone>,
    /// A Save As dialog is on screen, and the tabs still waiting for theirs.
    save_dialog: bool,
    save_queue: Vec<u64>,
    last_active: u64,
    /// Document being formatted by an external program.
    formatting: Option<u64>,
    md_preview: crate::mdview::Preview,
    /// Side by side: where text and page last agreed.
    md_sync: Option<Synced>,
    /// The document and its state when the page beside it last showed the cursor.
    md_written: Option<(u64, u64)>,
    /// The document last shown, whether as a page, and where that was at first.
    md_view: Option<(u64, bool, f32)>,
    /// The folder in the side panel.
    tree: Option<Tree>,
    /// The search in files and what it found, while its panel is open.
    find_files: Option<FindFiles>,
    /// The same while the panel is closed, to take back what was replaced.
    find_kept: Option<FindFiles>,
    /// The window is to be closed: after the work on files, or (`true`) anyway.
    close_work: Option<bool>,
    /// The match the find bar selected last, and in which file.
    jumped: Option<(u64, (usize, usize))>,
    quick: Option<Quick>,
    name_dialog: Option<NameDialog>,
    /// The other side of a split window; `right_active`: the active one is right.
    other: Option<panes::Pane>,
    right_active: bool,
    /// What Copy, Cut and Paste are for.
    last: Last,
    /// Words marked in a label outside of the page, just now.
    settled: std::sync::Arc<std::sync::Mutex<Option<String>>>,
    /// The side that is drawn now is not the active one.
    drawing_other: bool,
    /// A macro being recorded, and the last one.
    recording: Option<Vec<Step>>,
    /// Playing to the end of the file: whether Find Next found something in
    /// this round, and that there was nothing more.
    found: Option<bool>,
    no_more: bool,
    last_macro: Vec<Step>,
    /// Waiting for the administrator password.
    admin_save: Option<AdminSave>,
    /// The text marked last in any window, which the middle button pastes.
    marked: Option<Box<dyn MarkedText>>,
    /// The tab and side in front in the last frame.
    marked_front: Option<(u64, bool)>,
    /// What was handed over last, and from where.
    marked_last: Option<((u64, bool), String)>,
    ctx: egui::Context,
}

/// The file, side, text and cursors that something was marked beside.
type Beside = (u64, bool, u64, Vec<(usize, usize)>);

/// Where the user marked something or did something last. Only one thing at a
/// time is what Copy, Cut and Paste are for. Without marks on the page or words
/// from a label nothing is copied, least of all a line of the text.
enum Last {
    Text,
    /// In a field, beside the file and side of that time, with what is selected
    /// in it: egui forgets that when the keyboard goes to a menu.
    Field { id: egui::Id, of: (u64, bool), range: Option<egui::text_selection::CCursorRange> },
    Page { of: Beside, marks: crate::mdview::Marks },
    /// In a label of a banner or dialog. `asking`: a dialog was open.
    Label { of: Beside, asking: bool, words: String },
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, files: Vec<PathBuf>, mut store: state::Store) -> App {
        let listener = store.listen();
        let ctx = cc.egui_ctx.clone();
        let (desktop, palette_watch) = PaletteWatcher::load();
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        highlight::start_loading(ctx.clone());
        egui_extras::install_image_loaders(&ctx);
        let settled: std::sync::Arc<std::sync::Mutex<Option<String>>> = Default::default();
        ctx.add_plugin(Settled(settled.clone()));

        let (settings, settings_error) = Settings::load();
        let theme = Theme::new(colors(&settings, &desktop, &ctx));
        theme.apply(&ctx);
        crate::fonts::use_family(&ctx, &settings.font);
        settings_ui::use_keys(&settings.shortcuts);
        let settings_on_disk = settings_error.is_none().then(|| settings.to_json());
        let refused = settings_error.is_some().then(|| (settings.to_json(), settings.to_json()));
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
            desktop,
            settings_win: None,
            settings,
            search: SearchState::default(),
            find_open: false,
            outline: Vec::new(),
            menu_focus: false,
            menu_key: false,
            menu_at: None,
            words: None,
            page_marks: None,
            replace_open: false,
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
            waiting: Vec::new(),
            ipc_rx: listener.map(|l| state::serve(l, ctx.clone())),
            watcher: Watcher::start(ctx.clone()),
            toast: None,
            toast_frame: 0,
            store,
            backup_failed: false,
            settings_refused: refused,
            settings_on_disk,
            last_backup: Instant::now(),
            last_title: String::new(),
            actions: Vec::new(),
            tab_drag: None,
            focus_find: false,
            find_buttons: None,
            settings_path,
            fmt_tx,
            fmt_rx,
            save_dialog: false,
            save_queue: Vec::new(),
            last_active: 0,
            formatting: None,
            md_preview: Default::default(),
            md_sync: None,
            md_written: None,
            md_view: None,
            tree: None,
            find_files: None,
            find_kept: None,
            close_work: None,
            jumped: None,
            quick: None,
            name_dialog: None,
            other: None,
            right_active: false,
            last: Last::Text,
            settled,
            drawing_other: false,
            recording: None,
            found: None,
            no_more: false,
            last_macro: Vec::new(),
            admin_save: None,
            marked: marked_text(cc),
            marked_front: None,
            marked_last: None,
            ctx: ctx.clone(),
        };
        if let Some(f) = session.folder {
            app.set_folder(Some(f));
            if let Some(t) = &mut app.tree {
                t.unfold_all(session.unfolded, &ctx);
            }
        }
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

    /// What comes at the same moment as an error does not cover it.
    fn toast(&mut self, msg: impl Into<String>, error: bool) {
        let (mut msg, mut error) = (msg.into(), error);
        let frame = self.ctx.cumulative_frame_nr();
        if let Some((old, _, was)) = self.toast.take_if(|t| self.toast_frame == frame && (t.2 || error)) {
            if !old.lines().any(|l| l == msg) {
                msg = if was { format!("{old}\n{msg}") } else { format!("{msg}\n{old}") };
            } else {
                msg = old;
            }
            error = true;
        }
        self.toast_frame = frame;
        self.toast = Some((msg, Instant::now(), error));
    }

    // ------------------------------------------------------------ files

    /// The window for what was asked for on the command line.
    pub fn asked(cc: &eframe::CreationContext<'_>, files: Vec<cli::Open>, store: state::Store) -> App {
        let paths = files.iter().filter(|f| !f.piped).map(|f| f.path.clone()).collect();
        let mut app = App::new(cc, paths, store);
        app.take_request(cli::Request { files, wait: None });
        app
    }

    /// Open what another start of the program was asked for.
    fn take_request(&mut self, r: cli::Request) {
        let paths: Vec<PathBuf> = r.files.iter().filter(|f| !f.piped).map(|f| f.path.clone()).collect();
        if !paths.is_empty() {
            self.open_paths(paths);
        }
        if !r.files.is_empty() {
            // A list that is open was for the file that was in front.
            self.palette = None;
        }
        let mut ids = Vec::new();
        let tabs = app_files::Tabs::of(self.docs.iter());
        for f in &r.files {
            if f.piped {
                if !cli::is_piped(&f.path) {
                    continue;
                }
                let read = fileio::load(&f.path, None);
                let _ = std::fs::remove_file(&f.path);
                match read {
                    Ok(l) => {
                        let mut d = Document::from_text(l.text, None, format!("new {}", self.untitled_counter));
                        self.untitled_counter += 1;
                        (d.encoding, d.eol, d.decode_errors, d.bom, d.mixed_eol) = (l.encoding, l.eol, l.decode_errors, l.bom, l.mixed_eol);
                        // It is nowhere else.
                        d.force_dirty = true;
                        d.redetect_syntax();
                        if let Some((l, c)) = f.place {
                            d.set_cursor(editor::pos_of(&d, l - 1, c - 1), false);
                        }
                        ids.push(d.id);
                        self.add_doc(d);
                    }
                    Err(e) => self.toast(format!("What was piped in could not be read: {e}"), true),
                }
                continue;
            }
            let id = tabs.find(&f.path, true);
            let Some(d) = self.docs.iter_mut().find(|d| Some(d.id) == id) else { continue };
            ids.push(d.id);
            if let Some((l, c)) = f.place {
                if d.pending_load {
                    d.wanted_line = Some((l - 1, c - 1));
                } else {
                    d.set_cursor(editor::pos_of(d, l - 1, c - 1), false);
                }
                d.md_reading = false;
            }
        }
        if let Some(w) = r.wait {
            if ids.is_empty() {
                w.failed();
            } else {
                self.waiting.push((w, ids));
            }
        }
        self.search.invalidate();
    }

    /// A new tab. A lone untouched "new 1" makes room for it, like in Notepad++.
    fn add_doc(&mut self, d: Document) {
        if self.docs.len() == 1 && self.docs[0].path.is_none() && self.docs[0].len_chars() == 0 && !self.docs[0].is_dirty() {
            self.docs[0] = d;
            self.active = 0;
        } else {
            self.docs.push(d);
            self.active = self.docs.len() - 1;
        }
    }

    fn open_paths(&mut self, paths: Vec<PathBuf>) {
        // The real path of each tab, looked up once.
        // Of one that does not exist yet, that of its folder.
        let real = |p: &PathBuf| std::fs::canonicalize(p).ok().or_else(|| Some(p.parent()?.canonicalize().ok()?.join(p.file_name()?)));
        let mut tabs: Vec<Option<PathBuf>> = self.docs.iter().map(|d| d.path.as_ref().and_then(real)).collect();
        for p in paths {
            let p = if p.is_relative() { std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p) } else { p };
            if p.is_dir() {
                self.open_folder(p);
                continue;
            }
            let missing = std::fs::symlink_metadata(&p).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
            let this = real(&p);
            let there = self.docs.iter().zip(&tabs).position(|(d, t)| d.path.as_ref() == Some(&p) || this.is_some() && *t == this);
            // The tab of a file that is gone makes room for a new one.
            let dead = there.filter(|&i| missing && (self.docs[i].load_error.is_some() || self.docs[i].pending_load));
            if let Some(i) = there.filter(|_| dead.is_none()) {
                self.active = i;
                if self.docs[i].load_error.is_some() {
                    let _ = self.docs[i].load_now(None);
                }
                continue;
            }
            let mut big = Document::lazy(p.clone());
            let doc = if !missing && big.is_big() {
                big.load_behind(&self.ctx);
                big
            } else if !missing {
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
            if let Some(i) = dead {
                self.docs[i] = doc;
                tabs[i] = this;
                self.active = i;
                continue;
            }
            // Replace a lone untouched "new 1" tab, like Notepad++.
            if self.docs.len() == 1 && self.docs[0].path.is_none() && self.docs[0].len_chars() == 0 && !self.docs[0].is_dirty() {
                self.docs[0] = doc;
                tabs[0] = this;
                self.active = 0;
            } else {
                tabs.push(this);
                self.docs.push(doc);
                self.active = self.docs.len() - 1;
            }
        }
        if self.docs.is_empty() {
            self.new_doc();
        }
        self.search.invalidate();
    }

    fn open_again(&mut self, p: PathBuf) {
        let there = self.docs.iter().position(|d| d.path.as_ref() == Some(&p));
        if let Some(i) = there.filter(|_| !p.exists()) {
            self.active = i;
            self.search.invalidate();
        } else if p.exists() {
            self.open_paths(vec![p]);
        } else if p.is_symlink() {
            self.toast(format!("{} is a link to something that does not exist", p.display()), true);
        } else {
            self.toast(format!("{} is no longer there", p.display()), true);
        }
    }

    fn set_folder(&mut self, dir: Option<PathBuf>) {
        self.store.folder = dir.clone();
        self.tree = dir.map(|d| Tree::new(d, &self.ctx));
    }

    /// Show a folder in the side panel, in place of the one there.
    fn open_folder(&mut self, dir: PathBuf) {
        // `project/.` and `../project` get their real name.
        let odd = dir.components().any(|c| c == std::path::Component::ParentDir);
        let dir = if odd { dir.canonicalize().unwrap_or(dir) } else { dir.components().collect() };
        if self.tree.as_ref().is_none_or(|t| t.root() != dir) {
            self.set_folder(Some(dir.clone()));
        }
        self.settings.show_folder = true;
        self.save_settings();
        self.add_recent(dir);
        self.save_session();
    }

    fn start_folder_dialog(&self, ctx: &egui::Context) {
        let tx = self.dialog_tx.clone();
        let dir = self.dialog_dir();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut d = rfd::FileDialog::new().set_title("Open Folder");
            if let Some(dir) = dir {
                d = d.set_directory(dir);
            }
            if let Some(folder) = d.pick_folder() {
                let _ = tx.send(DialogResult::Open(vec![folder]));
                ctx.request_repaint();
            }
        });
    }

    /// Where file dialogs start: next to the current file, else the open folder.
    fn dialog_dir(&self) -> Option<PathBuf> {
        let file = self.doc().path.as_ref().and_then(|p| p.parent()).map(|d| d.to_path_buf());
        file.or_else(|| self.tree.as_ref().map(|t| t.root().to_path_buf()))
    }

    fn folder_events(&mut self, events: Vec<tree::Event>) {
        for e in events {
            match e {
                tree::Event::OpenFile(p) => {
                    if !p.exists() {
                        if let Some(t) = &mut self.tree {
                            t.refresh(&self.ctx);
                        }
                    }
                    self.actions.push(Action::OpenAgain(p));
                }
                tree::Event::Reveal(d) => open_externally(d),
                tree::Event::CopyPath(p) => {
                    self.ctx.copy_text(p.display().to_string());
                    self.toast("Copied to clipboard", false);
                }
                tree::Event::CloseFolder => self.actions.push(Action::Cmd(Cmd::CloseDir)),
                tree::Event::Hide => self.actions.push(Action::Cmd(Cmd::FolderPanel)),
                tree::Event::NewFile(d) => self.ask_name(NameFor::File(d)),
                tree::Event::NewFolder(d) => self.ask_name(NameFor::Folder(d)),
                tree::Event::Rename(p) => self.ask_name(NameFor::Rename(p)),
                tree::Event::Trash(path) => self.asks.push(Ask::Trash { path }),
                tree::Event::HideIgnored(on) => {
                    self.settings.hide_ignored = on;
                    self.save_settings();
                }
                tree::Event::Leave => self.editor.focus(&self.ctx.clone()),
            }
        }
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
        let dir = self.dialog_dir();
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

    /// Close All or Quit was called off: do not go on to the next tab.
    fn stop_closing(&mut self) {
        self.close_queue.clear();
        self.quit_after_queue = false;
    }

    fn start_save_as(&mut self, ctx: &egui::Context, idx: usize, then_close: bool) {
        if self.docs[idx].load_error.is_some() {
            self.toast("This file could not be read, so there is nothing to save", true);
            return;
        }
        if self.save_dialog {
            self.toast("Another Save As window is still open", true);
            if then_close {
                self.stop_closing();
            }
            return;
        }
        self.save_dialog = true;
        let tx = self.dialog_tx.clone();
        let d = &self.docs[idx];
        let beside = d.path.as_ref().and_then(|p| p.parent().map(|d| d.to_path_buf()));
        let dir = beside.or_else(|| self.tree.as_ref().map(|t| t.root().to_path_buf())).or_else(dirs::document_dir);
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
        self.after_save(ok, then_close);
        ok
    }

    /// Not saved: do not go on closing.
    fn after_save(&mut self, ok: bool, then_close: bool) {
        if !ok && self.asks.is_empty() {
            if then_close {
                self.stop_closing();
            }
            self.quit_after_queue = false;
        }
    }

    /// Look up the indentation of files that were just read or have a new name.
    fn settle_styles(&mut self) {
        for d in self.docs.iter_mut().filter(|d| !d.pending_load && d.styled.as_ref() != Some(&d.path)) {
            d.style = crate::indent::of(d.path.as_deref(), &d.rope, markdown::is_markdown(d));
            d.styled = Some(d.path.clone());
        }
    }

    /// New rules count at once for the open files below them.
    fn rules_saved(&mut self, path: &std::path::Path) {
        if path.file_name().is_some_and(|n| n == ".editorconfig") {
            self.docs.iter_mut().for_each(|d| d.styled = None);
        }
    }

    /// Ask before a file of the administrator is saved, naming the real file.
    fn ask_admin(&mut self, id: u64) {
        let Some(i) = self.index_of(id) else { return };
        if self.admin_save.is_some() {
            return self.toast("Another file is still waiting for the password", true);
        }
        let d = &self.docs[i];
        let Some(path) = d.path.clone().filter(|_| !d.locked()) else { return };
        match crate::admin::target(&path) {
            Ok(real) => self.asks.push(Ask::Admin { doc: id, real, broken: d.decode_errors }),
            Err(e) => self.toast(format!("Could not save as administrator: {e}"), true),
        }
    }

    fn save_as_admin(&mut self, id: u64, agreed: &std::path::Path) {
        let Some(i) = self.index_of(id) else { return };
        let Some(path) = self.docs[i].path.clone().filter(|_| !self.docs[i].locked() && self.admin_save.is_none()) else { return };
        if crate::admin::target(&path).as_deref() != Ok(agreed) {
            return self.toast("Not saved: this name leads to another file now", true);
        }
        let state = crate::admin::state(agreed).unwrap_or_default();
        if fileio::stamp(agreed) != self.docs[i].disk_stamp && !self.docs[i].settle_same() {
            self.docs[i].disk_changed = Some(DiskChange::Modified);
            return self.toast("Not saved: the file changed on disk. Choose which version to keep first", true);
        }
        self.tidy(i);
        let d = &self.docs[i];
        let bytes = match fileio::encode(&d.rope.to_string(), d.encoding, d.bom, d.eol) {
            Ok(b) => b,
            Err(e) => return self.toast(e.to_string(), true),
        };
        let (tx, rx) = mpsc::channel();
        let (ctx, revision, real) = (self.ctx.clone(), d.revision, agreed.to_path_buf());
        std::thread::spawn(move || {
            let _ = tx.send(crate::admin::save(&real, &state, &bytes).map(|()| fileio::stamp(&real)));
            ctx.request_repaint();
        });
        self.admin_save = Some(AdminSave { doc: id, path, revision, rx });
    }

    fn admin_saved(&mut self) {
        let Some(s) = &self.admin_save else { return };
        let r = match s.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return,
            Err(_) => Err("it did not work".into()),
            Ok(r) => r,
        };
        let Some(s) = self.admin_save.take() else { return };
        // The tab may be closed or have another name by now: say which file it was.
        let name = tree::clean(&s.path.display().to_string());
        let d = self.docs.iter_mut().find(|d| d.id == s.doc && d.path.as_ref() == Some(&s.path));
        match r {
            Err(e) => self.toast(format!("Could not save {name} as administrator: {e}"), true),
            Ok(stamp) => {
                if let Some(d) = d {
                    d.disk_stamp = stamp;
                    d.known = fileio::load(&s.path, None).ok().filter(|l| l.stamp == stamp).map(|l| l.sum);
                    d.save_error = None;
                    d.disk_changed = None;
                    if d.revision == s.revision {
                        d.mixed_eol = false;
                        d.mark_saved();
                        d.decode_errors = false;
                    } else {
                        // What is shown now is not what was written.
                        d.force_dirty = true;
                    }
                }
                self.rules_saved(&s.path);
                self.toast(format!("Saved {name} as administrator"), false);
            }
        }
    }

    fn write_doc(&mut self, idx: usize, path: &std::path::Path, then_close: bool, overwrite: bool) -> bool {
        self.write_as(idx, path, then_close, overwrite, false)
    }

    /// `utf8`: as UTF-8, whatever the encoding is now.
    fn write_as(&mut self, idx: usize, path: &std::path::Path, then_close: bool, overwrite: bool, utf8: bool) -> bool {
        // Another file in its place would cut off the program that writes it.
        // If it is gone, this may be the only copy.
        if self.docs[idx].follow.is_some() && self.docs[idx].path.as_ref().is_some_and(|p| state::same_file(p, path)) && fileio::stamp(path).is_some() {
            self.toast("This file is being followed, so there is nothing to save", true);
            return false;
        }
        self.settle_styles();
        let d = &self.docs[idx];
        if d.load_error.is_some() || d.pending_load {
            self.toast("This file could not be read, so it was not saved over", true);
            return false;
        }
        // What may be replaced without a question.
        let mut seen = None;
        if !overwrite {
            let now = fileio::stamp(path);
            seen = Some(now);
            // Another stamp, but the same file as ever.
            let own = d.path.as_deref() == Some(path) && d.follow.is_none() && d.disk_stamp.is_some();
            if now.is_some() && now != d.disk_stamp && now != d.agreed && !(own && self.docs[idx].settle_same()) {
                let d = &mut self.docs[idx];
                (d.asking, d.asked_twice) = (now, false);
                let ask = Ask::Overwrite { doc: d.id, path: path.to_path_buf(), then_close, utf8 };
                if !self.asks.contains(&ask) {
                    self.asks.push(ask);
                }
                return false;
            }
        }
        let d = &mut self.docs[idx];
        // A copy of a followed file has its end too, also half a line.
        let followed = d.pause_follow();
        // Saved under another name, the rules there count.
        let was = d.style;
        let moves = d.path.as_deref() != Some(path);
        if moves {
            d.style = crate::indent::of(Some(path), &d.rope, markdown::is_markdown(d));
        }
        // A copy may be changed, whatever the original is.
        let locked = moves && std::mem::take(&mut d.read_only);
        let before = (moves || followed.is_some()).then(|| d.before_tidy());
        let tidied = self.tidy(idx);
        let d = &mut self.docs[idx];
        d.style = was;
        let ok = self.write_tidy(idx, path, then_close, seen, utf8);
        if let Some(b) = before.filter(|_| !ok && tidied) {
            self.docs[idx].take_back(b);
        }
        if !ok {
            // In this order: what is read-only cannot be taken back.
            let d = &mut self.docs[idx];
            d.read_only |= locked;
            if let Some(f) = followed {
                d.follow_on(f);
            }
        }
        ok
    }

    fn write_tidy(&mut self, idx: usize, path: &std::path::Path, then_close: bool, seen: Option<Option<fileio::Stamp>>, utf8: bool) -> bool {
        let d = &self.docs[idx];
        let (enc, bom) = if utf8 { (encoding_rs::UTF_8, false) } else { (d.encoding, d.bom) };
        let bytes = match fileio::encode(&d.rope.to_string(), enc, bom, d.eol) {
            Ok(b) => b,
            Err(e) => {
                if then_close {
                    self.toast(e.to_string(), true);
                    return false;
                }
                // Offered at once, instead of only said.
                let ask = Ask::Utf8 { doc: d.id, path: path.to_path_buf(), why: e.to_string(), overwrite: seen.is_none() };
                if !self.asks.contains(&ask) {
                    self.asks.push(ask);
                }
                return false;
            }
        };
        match fileio::write_if(path, &bytes, seen) {
            Ok(stamp) => {
                let d = &mut self.docs[idx];
                (d.encoding, d.bom) = (enc, bom);
                d.stop_reading();
                d.follow = None;
                let moved = d.path.as_deref() != Some(path);
                d.path = Some(path.to_path_buf());
                d.mixed_eol = false;
                d.mark_saved();
                d.disk_stamp = stamp;
                d.known = Some(fileio::sum(fileio::NO_BYTES, &bytes));
                // Remember an encoding that could not be told from the file.
                // Plain ASCII says nothing for or against it.
                let guess = fileio::guess(&bytes);
                if utf8 {
                    // As by the menu: another encoding, and no lock on it.
                    (d.encoding_locked, d.lock_guessed) = (false, false);
                } else if (!d.encoding_locked || d.lock_guessed) && guess != d.encoding && !(bytes.is_ascii() && d.encoding.is_ascii_compatible()) {
                    d.encoding_locked = true;
                    // Bytes that could be UTF-8 are to stay what they are.
                    d.lock_guessed = guess != encoding_rs::UTF_8;
                }
                d.disk_changed = None;
                d.save_error = None;
                d.no_write = false;
                d.read_only = false;
                d.mixed_eol = false;
                d.decode_errors = false;
                let title = d.title();
                if !d.syntax_locked && (moved || d.hl.syntax.is_none()) {
                    d.redetect_syntax();
                }
                self.add_recent(path.to_path_buf());
                self.rules_saved(path);
                if let Some(t) = self.tree.as_mut().filter(|t| path.starts_with(t.root())) {
                    t.refresh(&self.ctx);
                }
                if state::same_file(path, &self.settings_path) {
                    self.reload_settings();
                }
                self.toast(format!("Saved {title}"), false);
                true
            }
            Err(fileio::SaveError::Changed) => {
                let d = &mut self.docs[idx];
                (d.asking, d.asked_twice) = (fileio::stamp(path), false);
                let ask = Ask::Overwrite { doc: d.id, path: path.to_path_buf(), then_close, utf8 };
                if !self.asks.contains(&ask) {
                    self.asks.push(ask);
                }
                false
            }
            Err(e) => {
                // What the banner offers is about the tab's own file.
                if self.docs[idx].path.as_deref() == Some(path) {
                    self.docs[idx].save_error = Some(e.to_string());
                    self.docs[idx].no_write = !fileio::can_write(path);
                }
                self.toast(format!("Could not save: {e}"), true);
                false
            }
        }
    }

    /// Write the settings if they changed here. A file with an error in it is
    /// left alone, so a typo never costs the user their settings.
    fn save_settings(&mut self) {
        if let Some((on_disk, refused)) = &self.settings_refused {
            if *refused == self.settings.to_json() {
                return;
            }
            self.settings_on_disk = Some(on_disk.clone());
            self.settings_refused = None;
        }
        let Some(on_disk) = &self.settings_on_disk else { return };
        let mut now = self.settings.to_json();
        if now.is_empty() {
            return;
        }
        let mut known = now.clone();
        if *on_disk == now && self.settings_path.exists() {
            return;
        }
        // Another program or window may have changed the file: only put in
        // what changed here.
        match std::fs::read_to_string(&self.settings_path) {
            Ok(theirs) if theirs != *on_disk => {
                let Some((text, merged)) = state::merge_settings(on_disk, &now, &theirs) else {
                    self.settings_refused = Some((on_disk.clone(), now));
                    self.toast("The settings file has an error, so this change was not saved", true);
                    return;
                };
                self.settings = merged;
                now = text;
                known = self.settings.to_json();
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                self.settings_refused = Some((on_disk.clone(), now));
                self.toast(format!("The settings file could not be read ({e}), so this change was not saved"), true);
                return;
            }
        }
        if let Some(dir) = self.settings_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        match fileio::write_atomic(&self.settings_path, now.as_bytes()) {
            Ok(_) => self.settings_on_disk = Some(known),
            Err(e) => self.toast(format!("Could not save the settings: {e}"), true),
        }
    }

    fn reload_settings(&mut self) {
        let text = std::fs::read_to_string(&self.settings_path).unwrap_or_default();
        match serde_json::from_str::<Settings>(&text) {
            Ok(s) => {
                let s = s.sane();
                self.settings_on_disk = Some(s.to_json());
                self.settings_refused = None;
                self.settings = s;
                self.toast("Settings applied", false);
            }
            Err(e) => {
                let now = self.settings.to_json();
                if self.settings_refused.is_none() {
                    self.settings_refused = Some((self.settings_on_disk.take().unwrap_or_else(|| now.clone()), now));
                }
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
        self.store.unfolded = self.tree.as_ref().map(Tree::unfolded).unwrap_or_default();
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
        // Files would be left half done, and could not be put back any more.
        if self.at_work() && self.close_work != Some(true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.close_work.replace(false).is_none() {
                self.toast("Shirusu closes as soon as all files are done", false);
            } else if !self.asks.contains(&Ask::CloseWork) {
                self.asks.push(Ask::CloseWork);
            }
            return;
        }
        // Text of another window only comes back once this one is opened again,
        // so there it is better to ask.
        let safe = self.save_session() && self.settings.restore_session && self.store.primary;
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

    /// Text and reading view beside each other.
    fn split(&self) -> bool {
        let d = self.doc();
        d.md_split && !d.md_reading && markdown::is_markdown(d)
    }

    /// The reading view. `keys`: it takes the keys for scrolling.
    /// Settings that show at once, also when the settings file was changed.
    fn settle_looks(&mut self, ctx: &egui::Context) {
        let pal = colors(&self.settings, &self.desktop, ctx);
        if pal != self.theme.pal {
            self.theme = Theme::new(pal);
            self.theme.apply(ctx);
        }
        crate::fonts::use_family(ctx, &self.settings.font);
        settings_ui::use_keys(&self.settings.shortcuts);
    }

    fn show_page(&mut self, ui: &mut Ui, font: f32, keys: bool) {
        let ctx = ui.ctx().clone();
        let area = ui.available_rect_before_wrap();
        if ui.rect_contains_pointer(area) && self.palette.is_none() && !self.asking() && !egui::Popup::is_any_open(&ctx) {
            self.editor.zoom_delta += ctx.input(|i| i.zoom_delta()) - 1.0;
        }
        let marks = self.reading() && !self.drawing_other && (self.find_open || self.page_marks == Some(self.docs[self.active].id));
        self.md_preview.look_for(marks.then_some(&self.search.query));
        self.md_preview.marks = match &mut self.last {
            Last::Page { marks, .. } if !self.drawing_other => Some(std::mem::take(marks)),
            _ => None,
        };
        self.md_preview.show(ui, &self.docs[self.active], &self.theme, font, self.settings.web_images, keys);
        let pressed = std::mem::take(&mut self.md_preview.touched);
        if let Some(m) = self.md_preview.marks.take().filter(|_| !self.drawing_other) {
            match &mut self.last {
                Last::Page { marks, .. } if !pressed => *marks = m,
                _ => self.last = Last::Page { of: self.beside(), marks: m },
            }
            if let (true, Some(f)) = (pressed && self.palette.is_none() && ctx.text_edit_focused(), ctx.memory(|m| m.focused())) {
                ctx.memory_mut(|m| m.surrender_focus(f));
            }
        }
        if std::mem::take(&mut self.md_preview.nothing) && !self.search.query.text.is_empty() && self.search.query.build().is_ok() {
            self.toast(format!("No results for “{}”", self.search.query.text), true);
        }
        if let Some((line, on)) = self.md_preview.ticked.take() {
            self.tick_task(line, on);
            // Not written in the text: the page stays.
            let d = self.doc();
            self.md_written = Some((d.id, d.revision));
        }
        if let Some((url, from)) = self.md_preview.clicked.take() {
            let from = from.or_else(|| self.doc().path.clone());
            self.actions.push(Action::Follow { url, from, right: self.right_active });
        }
        if let Some(on) = self.md_preview.always_web.take() {
            self.settings.web_images = on;
            self.save_settings();
        }
        // Its parts take the clicks, so the menu is opened by hand.
        let at = ctx.input(|i| i.pointer.secondary_released().then(|| i.pointer.interact_pos()).flatten());
        let here = at.filter(|p| area.contains(*p) && ctx.layer_id_at(*p).is_none_or(|l| l == ui.layer_id()));
        let d = &self.docs[self.active];
        let actions = &mut self.actions;
        egui::Popup::new(egui::Id::unique(("page-menu", self.right_active)), ctx.clone(), egui::PopupAnchor::PointerFixed, ui.layer_id())
            .kind(egui::PopupKind::Menu)
            .layout(Layout::top_down_justified(Align::Min))
            .style(egui::containers::menu::menu_style)
            .gap(0.0)
            .open_memory(here.map(|_| egui::SetOpenCommand::Bool(true)))
            .show(|ui| {
                markdown_menu(ui, d, |c| actions.push(c));
                ui.separator();
                for c in [Cmd::Copy, Cmd::Find, Cmd::Headings] {
                    menu_item(ui, c, true, |c| actions.push(c));
                }
            });
        if self.find_open && self.reading() && !self.drawing_other {
            self.find_bar(ui, area);
        }
    }

    /// What is selected can be pasted elsewhere with the middle button, and
    /// what is selected elsewhere here.
    fn share_marked(&mut self, r: &egui::Response, cfg: &editor::EditorConfig) {
        // A desktop may tell only one listener of a program what is marked
        // elsewhere (Hyprland does), and that is the one of egui.
        let (down, middle) = r.ctx.input(|i| {
            let text = i.events.iter().rev().find_map(|e| match e {
                egui::Event::MiddleClickPaste { pos, text } => Some((*pos, text.clone())),
                _ => None,
            });
            (i.pointer.primary_down(), text)
        });
        if let Some((pos, text)) = middle
            && r.hovered()
            && r.interact_rect.contains(pos)
            && !self.docs[self.active].locked()
            && let Some(p) = self.editor.place_at(&self.docs[self.active], pos, cfg.tab_width.max(1))
        {
            self.paste_marked(p, &text);
            r.request_focus();
        }
        let d = &mut self.docs[self.active];
        let Some(desk) = &self.marked else { return };
        let parts: Vec<_> = d.carets().0.iter().map(|c| c.range()).filter(|r| r.0 < r.1).collect();
        // It is handed over when it is marked, not when it is seen.
        let front = (d.id, self.right_active);
        let shown = self.marked_front.replace(front) != Some(front);
        let was = d.marked.take().unwrap_or((d.revision, Vec::new()));
        if shown && was.0 != d.revision {
            // Text changed meanwhile, and with it the places.
            d.marked = Some((d.revision, parts));
        } else if down {
            // Marked again it is new, also at the same place.
            d.marked = Some(if parts.is_empty() { (d.revision, parts) } else { was });
        } else {
            let new = was.1 != parts;
            if !parts.is_empty() && (new || was.0 != d.revision) && parts.iter().map(|p| p.1 - p.0).sum::<usize>() < 1 << 26 {
                let t = parts.iter().map(|p| d.rope.slice(p.0..p.1).to_string()).collect::<Vec<_>>().join("\n");
                // Other text at the same place: a command changed it.
                if new || self.marked_last.as_ref().is_some_and(|l| l.0 == front && l.1 != t) {
                    desk.give(t.clone());
                    self.marked_last = Some((front, t));
                }
            }
            d.marked = Some((d.revision, parts));
        }
    }

    fn paste_marked(&mut self, p: usize, text: &str) {
        let t = text.replace("\r\n", "\n").replace('\r', "\n").replace('\0', "");
        if !t.is_empty() {
            let d = self.doc_mut();
            d.set_cursor(p, false);
            d.insert_block(&t);
        }
    }

    /// The settings for the file, with its text in the size it is drawn in.
    fn shown_config(&self, ctx: &egui::Context) -> editor::EditorConfig {
        let mut cfg = self.doc_config();
        cfg.font_size /= ctx.zoom_factor();
        cfg
    }

    /// The active file: its text, its page or both.
    fn show_doc(&mut self, ui: &mut Ui, cfg: &editor::EditorConfig) {
        if let Some(e) = self.docs[self.active].load_error.as_ref().filter(|_| self.drawing_other) {
            // The side in use has a banner for it.
            let text = RichText::new(format!("Could not read this file: {e}")).color(self.theme.error);
            ui.centered_and_justified(|ui| ui.label(text));
            return;
        }
        self.keep_place();
        if self.reading() {
            self.editor.hidden();
            let keys = !self.drawing_other && self.palette.is_none() && !self.asking() && !egui::Popup::is_any_open(ui.ctx());
            self.show_page(ui, cfg.font_size, keys);
        } else if self.split() {
            self.show_split(ui, cfg);
        } else {
            self.md_sync = None;
            self.show_text(ui, cfg);
        }
    }

    // ------------------------------------------------------------ macros

    /// False: it stopped, as Find Next would have begun again at the top.
    fn play(&mut self, ctx: &egui::Context, steps: &[Step]) -> bool {
        for s in steps {
            if let Step::Command(name) = s {
                if let Some(c) = Cmd::ALL.iter().find(|c| format!("{c:?}") == *name && c.recordable()) {
                    self.run(ctx, *c);
                    if std::mem::take(&mut self.no_more) {
                        return false;
                    }
                }
            } else if let Step::PasteLines(t) = s {
                let i = self.active;
                self.editor.paste_lines(&mut self.docs[i], t);
            } else if let Some(e) = s.event(self.editor.clip.as_ref().map(|c| c.text.as_str())) {
                let cfg = self.doc_config();
                let i = self.active;
                self.editor.play(ctx, &mut self.docs[i], &cfg, e);
            }
        }
        true
    }

    /// Play a macro once, or again and again down to the end of the file.
    fn play_macro(&mut self, ctx: &egui::Context, steps: &[Step], to_end: bool) {
        if self.recording.is_some() {
            return self.toast("Stop recording first", true);
        }
        if steps.is_empty() {
            return self.toast("No macro was recorded yet (Ctrl+Shift+R)", false);
        }
        if self.doc().locked() {
            return self.toast("This file is read-only", true);
        }
        // All of it is for the text, whatever was used before.
        self.last = Last::Text;
        let d = self.doc_mut();
        d.md_reading = false;
        d.begin_play();
        let id = d.id;
        self.play_rounds(ctx, steps, to_end);
        if let Some(i) = self.index_of(id) {
            self.docs[i].end_play();
        }
    }

    fn play_rounds(&mut self, ctx: &egui::Context, steps: &[Step], to_end: bool) {
        let began = Instant::now();
        let mut n = 0;
        loop {
            let left = |a: &App| a.doc().rope.len_lines() - a.doc().line_of(a.doc().cursor);
            let before = left(self);
            // Nothing is left to do in an empty last line.
            let d = self.doc();
            if n > 0 && before == 1 && d.line_start_of(d.cursor) == d.len_chars() {
                break;
            }
            self.found = to_end.then_some(false);
            let rest = |a: &App| a.doc().len_chars() - a.doc().cursor;
            let was = rest(self);
            let revision = self.doc().revision;
            let all = self.play(ctx, steps);
            let found = self.found.take() == Some(true);
            if !all {
                // Nothing more was found. What was changed before that counts.
                n += usize::from(self.doc().revision != revision);
                break;
            }
            n += 1;
            // Of several matches in a line it takes one after the other.
            if !to_end || left(self) >= before && !(found && rest(self) < was) {
                break;
            }
            if began.elapsed().as_secs() >= 5 {
                self.toast(format!("Stopped after {n} times: it takes too long"), true);
                return;
            }
        }
        if to_end {
            self.toast(format!("Played {n} time{}", if n == 1 { "" } else { "s" }), false);
        }
    }

    /// The text with its menu.
    fn show_text(&mut self, ui: &mut Ui, cfg: &editor::EditorConfig) {
        let area = ui.available_rect_before_wrap();
        let away = self.drawing_other;
        let matches = if self.find_open && !away {
            Matches { ranges: &self.search.matches, current: self.search.current(&self.docs[self.active]) }
        } else {
            Matches { ranges: &[], current: None }
        };
        let before = self.beside();
        let r = self.editor.show(ui, &mut self.docs[self.active], cfg, &self.theme, matches);
        if std::mem::take(&mut self.editor.cut_short) {
            self.toast(format!("A block has {} lines at most. The rest is not selected.", crate::document::MOST_CARETS), true);
        }
        if away {
            return;
        }
        let now = self.beside();
        if std::mem::take(&mut self.editor.touched) {
            self.last = Last::Text;
        } else if let Last::Page { of, .. } | Last::Label { of, .. } = &mut self.last
            && *of == before
        {
            // Cursors moved, but not by work in the text: Escape.
            *of = now;
        }
        self.share_marked(&r.response, cfg);
        let d = &self.docs[self.active];
        let actions = &mut self.actions;
        let line = cfg.copy_line_without_selection;
        // With the keyboard it opens at the cursor.
        let mut menu = egui::Popup::context_menu(&r.response);
        if r.response.secondary_clicked() {
            self.menu_at = None;
        }
        // Letting go of the mouse would close it at once.
        let mut focus = self.menu_key && !ui.input(|i| i.pointer.any_down());
        self.menu_key &= !focus;
        if focus {
            self.menu_at = Some(self.editor.cursor_at.map_or(area.left_top(), |c| c.left_bottom()));
            menu = menu.open_memory(Some(egui::SetOpenCommand::Bool(true)));
        }
        if let Some(p) = self.menu_at {
            menu = menu.at_position(p);
        }
        menu.show(|ui| tall(ui, |ui| {
            let mut item = |ui: &mut Ui, c: Cmd, on: bool| {
                let r = menu_item(ui, c, on, |c| actions.push(c));
                if on && std::mem::take(&mut focus) {
                    r.request_focus();
                }
            };
            item(ui, Cmd::Undo, d.can_undo());
            item(ui, Cmd::Redo, d.can_redo());
            ui.separator();
            item(ui, Cmd::Cut, d.has_selection() || line);
            item(ui, Cmd::Copy, d.has_selection() || line);
            item(ui, Cmd::Paste, true);
            item(ui, Cmd::SelectAll, true);
            ui.separator();
            item(ui, Cmd::Find, true);
            item(ui, Cmd::ToggleComment, true);
            item(ui, Cmd::Beautify, true);
            item(ui, Cmd::Bookmark, true);
            item(ui, Cmd::Fold, true);
            if markdown::is_markdown(d) {
                ui.separator();
                for c in [Cmd::MdBold, Cmd::MdItalic, Cmd::MdLink, Cmd::Headings] {
                    item(ui, c, true);
                }
                ui.separator();
                markdown_menu(ui, d, |c| actions.push(c));
            }
        }));
        if self.find_open {
            self.find_bar(ui, area);
        }
    }

    /// Text and reading view beside each other, or one above the other in a
    /// narrow window. Scrolling one moves the other.
    fn show_split(&mut self, ui: &mut Ui, cfg: &editor::EditorConfig) {
        let area = ui.available_rect_before_wrap();
        let mut ratio = self.settings.split_ratio;
        let ([text, page], done) = panes::divide(ui, area, egui::Id::unique(("md-split", self.right_active)), &mut ratio, &self.theme);
        self.settings.split_ratio = ratio;
        if done {
            self.save_settings();
        }
        let mut left = panes::part(ui, "md-text", text);
        self.show_text(&mut left, cfg);

        // The text moved: the page follows.
        let d = &self.docs[self.active];
        let (line, part) = self.editor.line_shown(d);
        let id = d.id;
        let known = self.md_sync.filter(|s| s.doc == id);
        // A file that got longer or shorter further down was not scrolled.
        let top = self.editor.top_line(d);
        let follow = known.is_none_or(|s| (s.line - line).abs() > 0.001 && (s.top != top || s.revision == d.revision));
        if follow {
            self.md_preview.go_to_line(line, part);
        }
        let mut right = panes::part(ui, "md-page", page);
        self.show_page(&mut right, cfg.font_size, false);
        let now = self.md_preview.offset();
        let mut line = line;
        if !follow && self.md_preview.moving && known.is_some_and(|s| (s.offset - now).abs() > 0.5) {
            // The page was scrolled: the text follows.
            let (l, part) = self.md_preview.line_shown();
            let i = self.active;
            self.editor.go_to_line(&mut self.docs[i], l, part);
            line = self.editor.line_shown(&self.docs[i]).0;
            ui.ctx().request_repaint();
        }
        // What is being written is to be seen on both sides, also where rows are
        // so much higher on the page that it would be beside the window.
        let d = &self.docs[self.active];
        if known.is_some() && self.md_written.is_some_and(|w| w != (id, d.revision)) {
            if self.md_preview.at_rest() {
                let l = d.line_of(d.cursor);
                if d.revision != d.loaded_at && d.follow.is_none() && self.editor.shows_cursor(d) && !self.md_preview.shows(l) {
                    self.md_preview.go_to_line(l as f32, 0.3);
                    ui.ctx().request_repaint();
                }
                self.md_written = Some((id, d.revision));
            }
        } else {
            self.md_written = Some((id, d.revision));
        }
        let top = self.editor.top_line(d);
        self.md_sync = Some(Synced { doc: id, revision: d.revision, line, top, offset: now });
        ui.allocate_rect(area, Sense::hover());
    }

    /// Between text and reading view one stays at the same place.
    fn keep_place(&mut self) {
        let reading = self.reading();
        let id = self.docs[self.active].id;
        let before = std::mem::replace(&mut self.md_view, Some((id, reading, self.md_preview.offset())));
        let Some((_, was, offset)) = before.filter(|b| b.0 == id && b.1 != reading) else {
            if let (Some(b), Some(v)) = (before.filter(|b| b.0 == id && reading), &mut self.md_view) {
                v.2 = b.2;
            }
            return;
        };
        let i = self.active;
        if was {
            if (self.md_preview.offset() - offset).abs() > 1.0 && !self.docs[i].scroll_to_cursor {
                let line = self.md_preview.top_line();
                self.editor.go_to_line(&mut self.docs[i], line, 0.0);
            }
            let d = &mut self.docs[i];
            d.md_from = Some((d.scroll_line, d.scroll_row));
        } else if self.docs[i].md_from.unwrap_or((0, 0)) != (self.docs[i].scroll_line, self.docs[i].scroll_row) {
            let line = self.editor.top_line(&self.docs[i]);
            self.md_preview.go_to_line(line, 0.0);
        }
    }

    fn run(&mut self, ctx: &egui::Context, cmd: Cmd) {
        use Cmd::*;
        if let Some(r) = self.recording.as_mut().filter(|_| cmd.recordable()) {
            macros::record(r, Step::Command(format!("{cmd:?}")));
        }
        let cfg = self.doc_config();
        let tab = cfg.tab_width.max(1);
        let mut focus_editor = true;
        if cmd.edits() && self.doc().locked() {
            self.toast("This file is read-only", true);
            return;
        }
        // For the text, also where it selects what was selected already.
        let in_field = cmd == SelectAll && matches!(self.last, Last::Field { .. });
        if cmd.recordable() && !self.reading() && !in_field {
            self.last = Last::Text;
        }
        match cmd {
            New => self.new_doc(),
            Open => self.start_open_dialog(ctx),
            Save => self.save_or_dialog(ctx, self.active, false),
            SaveAs => self.start_save_as(ctx, self.active, false),
            SaveAll => {
                for i in 0..self.docs.len() {
                    if !Self::has_unsaved(&self.docs[i]) {
                        continue;
                    }
                    if self.docs[i].path.is_some() {
                        self.save_doc(i, false, false);
                    } else if !self.save_queue.contains(&self.docs[i].id) {
                        // One dialog after the other.
                        self.save_queue.push(self.docs[i].id);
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
                    self.open_again(p);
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
            Cut | Copy | Paste => {
                // It comes back as an event, for what has the keyboard then.
                match self.last {
                    Last::Field { id, range, .. } => {
                        if !ctx.memory(|m| m.has_focus(id)) && let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
                            st.cursor.set_char_range(range);
                            st.store(ctx, id);
                        }
                        ctx.memory_mut(|m| m.request_focus(id));
                    }
                    _ if !self.reading() => self.editor.focus(ctx),
                    _ => {}
                }
                ctx.send_viewport_cmd(match cmd {
                    Cut => egui::ViewportCommand::RequestCut,
                    Copy => egui::ViewportCommand::RequestCopy,
                    _ => egui::ViewportCommand::RequestPaste,
                });
            }
            SelectAll if in_field => {
                focus_editor = false;
                if let Last::Field { id, range, .. } = &mut self.last {
                    use egui::text::{CCursor, CCursorRange};
                    // The field knows where its text ends.
                    *range = Some(CCursorRange::two(CCursor::new(0), CCursor::new(usize::MAX)));
                    let mut st = egui::TextEdit::load_state(ctx, *id).unwrap_or_default();
                    st.cursor.set_char_range(*range);
                    st.store(ctx, *id);
                    let id = *id;
                    ctx.memory_mut(|m| m.request_focus(id));
                }
            }
            SelectAll if self.reading() => self.last = Last::Page { of: self.beside(), marks: crate::mdview::Marks::all() },
            SelectAll => {
                let d = self.doc_mut();
                let n = d.len_chars();
                d.select(0, n);
                d.scroll_to_cursor = false;
            }
            DeleteLine | ToggleComment | Indent | Outdent | JoinLines | MoveUp | MoveDown if !self.doc().extra.is_empty() => {
                // Each line with a cursor once.
                let d = self.doc_mut();
                let lines = d.caret_lines(false);
                match cmd {
                    DeleteLine => d.at_lines(&lines, ops::delete),
                    ToggleComment => ops::comment_each(d),
                    Indent => d.at_lines(&lines, |d, a, b| editor::indent_lines(d, &cfg, a, b)),
                    Outdent => d.at_lines(&lines, |d, a, b| editor::outdent_lines(d, &cfg, a, b)),
                    JoinLines => d.at_lines(&lines, |d, a, b| _ = ops::join(d, a, b)),
                    _ => ops::move_each(d, cmd == MoveUp),
                }
            }
            Duplicate if !self.doc().extra.is_empty() => {
                let d = self.doc_mut();
                if d.carets().0.iter().any(|c| c.anchor != c.cursor) {
                    // The line of several cursors only once.
                    let mut lines = std::collections::HashSet::new();
                    let once: Vec<bool> = d.carets().0.iter().map(|c| c.anchor != c.cursor || lines.insert(d.line_of(c.cursor))).collect();
                    d.at_each(false, |d, i| {
                        if once[i] {
                            ops::duplicate(d);
                        }
                    });
                } else {
                    let lines = d.caret_lines(false);
                    d.at_lines(&lines, ops::duplicate_each);
                }
            }
            Duplicate => ops::duplicate(self.doc_mut()),
            DeleteLine => ops::delete_lines(self.doc_mut()),
            MoveUp => ops::move_lines(self.doc_mut(), true),
            MoveDown => ops::move_lines(self.doc_mut(), false),
            ToggleComment => ops::toggle_comment(self.doc_mut()),
            Upper => ops::transform_all(self.doc_mut(), |s| s.to_uppercase()),
            Lower => ops::transform_all(self.doc_mut(), |s| s.to_lowercase()),
            TitleCase => ops::transform_all(self.doc_mut(), ops::title_case),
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
            SortNumeric => ops::transform_lines(self.doc_mut(), true, ops::by_number),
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
                    d.md_split = false;
                } else {
                    self.toast("Reading view is for Markdown files", false);
                }
            }
            MdBold | MdItalic | MdLink | Headings if !markdown::is_markdown(self.doc()) => self.toast("This is for Markdown files", false),
            MdBold | MdItalic | MdLink => {
                if self.reading() {
                    self.doc_mut().md_reading = false;
                }
                self.doc_mut().one_per_word();
                let was = self.doc().revision;
                let all = match cmd {
                    MdBold => mdwrite::toggle_all(self.doc_mut(), "**"),
                    MdItalic => mdwrite::toggle_all(self.doc_mut(), "*"),
                    _ => {
                        self.doc_mut().at_each(false, |d, _| mdwrite::link(d));
                        true
                    }
                };
                if !all {
                    let what = if self.doc().revision == was { "Nothing was changed: so many lines take too long. Select" } else { "Only a part was changed: so many lines take too long. Undo, and select" };
                    self.toast(format!("{what} fewer at a time"), false);
                }
            }
            Menus => {
                self.menu_focus = true;
                focus_editor = false;
            }
            TextMenu => {
                self.menu_key = !self.reading();
                focus_editor = false;
            }
            NextPart => {
                focus_editor = false;
                self.next_part(ctx);
            }
            FollowEnd => {
                let d = self.doc_mut();
                if !d.stop_follow() {
                    d.md_reading = false;
                    if let Err(e) = d.start_follow() {
                        self.toast(format!("This file cannot be followed: {e}"), true);
                    }
                }
            }
            Headings => {
                self.outline = mdwrite::headings(self.doc());
                if self.outline.is_empty() {
                    return self.toast("There are no headings in this file", false);
                }
                self.palette = Some((PaletteMode::Headings, String::new(), 0));
                ctx.memory_mut(|m| m.request_focus(egui::Id::unique(PALETTE_FIELD)));
                focus_editor = false;
            }
            MarkdownSplit => {
                if markdown::is_markdown(self.doc()) {
                    let d = self.doc_mut();
                    d.md_split = !d.md_split;
                    d.md_reading = false;
                    self.editor.focus(ctx);
                } else {
                    self.toast("The reading view is for Markdown files", false);
                }
            }
            Find | Replace => {
                if cmd == Replace {
                    self.doc_mut().md_reading = false;
                }
                let reading = self.reading();
                self.find_open = true;
                self.replace_open = cmd == Replace;
                let jumped = self.jumped;
                let d = self.doc_mut();
                if d.picked.is_none() || jumped != Some((d.id, d.selection())) {
                    d.picked = d.has_selection().then(|| d.selection());
                }
                let d = self.doc();
                if d.has_selection() && !reading {
                    let t = d.selected_text();
                    if !t.contains('\n') && t.len() < 500 {
                        self.search.query.text = t;
                    }
                }
                focus_find(ctx, &self.search.query.text);
                self.focus_find = true;
                focus_editor = false;
            }
            FindNext | FindPrev if self.reading() && self.search.query.text.is_empty() => return self.run(ctx, Find),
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
                ctx.memory_mut(|m| m.request_focus(egui::Id::unique(PALETTE_FIELD)));
                focus_editor = false;
            }
            WordWrap => self.toggle(|c| &mut c.word_wrap),
            Whitespace => self.toggle(|c| &mut c.show_whitespace),
            AutoClose => self.toggle(|c| &mut c.auto_close),
            Fold => {
                if !editor::fold_here(self.doc_mut(), tab) {
                    self.toast("There is nothing to fold here", false);
                }
            }
            FoldAll => editor::fold_all(self.doc_mut(), tab),
            UnfoldAll => {
                self.doc_mut().folds.clear();
                self.doc_mut().scroll_to_cursor = true;
            }
            Bookmark => {
                let d = self.doc_mut();
                d.toggle_bookmark(d.line_of(d.cursor));
            }
            NextBookmark | PrevBookmark => match self.doc().next_bookmark(cmd == NextBookmark) {
                Some(l) => {
                    let d = self.doc_mut();
                    d.set_cursor(d.line_start(l), false);
                    d.scroll_to_cursor = true;
                }
                None => self.toast("There are no bookmarks in this file (Ctrl+F2 sets one)", false),
            },
            ClearBookmarks => self.doc_mut().bookmarks.clear(),
            AddNext => {
                if !self.doc_mut().add_next() {
                    self.toast("No other place with this text", false);
                }
            }
            SplitView => {
                if self.other.is_some() {
                    self.close_pane();
                } else {
                    self.open_pane(None);
                }
            }
            OtherSide => {
                if self.other.is_none() {
                    self.open_pane(None);
                }
                self.swap_panes();
                self.search.invalidate();
                self.editor.focus(ctx);
            }
            RecordMacro => match self.recording.take() {
                Some(steps) if steps.is_empty() => self.toast("Nothing was recorded", false),
                Some(steps) => {
                    self.last_macro = steps;
                    self.toast("Recorded. Ctrl+Alt+R plays it", false);
                }
                None => {
                    self.recording = Some(Vec::new());
                    if let Some(c) = &mut self.editor.clip {
                        c.own = false;
                    }
                    self.toast("Recording what you type. Ctrl+Shift+R stops", false);
                }
            },
            PlayMacro | PlayToEnd => {
                let steps = self.last_macro.clone();
                self.play_macro(ctx, &steps, cmd == PlayToEnd);
            }
            SaveMacro => {
                if self.last_macro.is_empty() {
                    self.toast("No macro was recorded yet (Ctrl+Shift+R)", false);
                } else {
                    self.ask_name(NameFor::Macro);
                    focus_editor = false;
                }
            }
            TabList => {
                self.palette = Some((PaletteMode::Tabs, String::new(), 0));
                ctx.memory_mut(|m| m.request_focus(egui::Id::unique(PALETTE_FIELD)));
                focus_editor = false;
            }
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
                ctx.memory_mut(|m| m.request_focus(egui::Id::unique(PALETTE_FIELD)));
                focus_editor = false;
            }
            QuickOpen => {
                self.start_quick();
                self.palette = Some((PaletteMode::Files, String::new(), 0));
                ctx.memory_mut(|m| m.request_focus(egui::Id::unique(PALETTE_FIELD)));
                focus_editor = false;
            }
            FindInFiles => {
                self.open_find_files(Where::Folder);
                focus_editor = false;
            }
            FindList => {
                self.open_find_files(Where::File);
                focus_editor = false;
            }
            FolderFocus => {
                focus_editor = false;
                if self.tree.is_none() {
                    self.start_folder_dialog(ctx);
                } else {
                    if !self.settings.show_folder {
                        self.settings.show_folder = true;
                        self.save_settings();
                    }
                    ctx.memory_mut(|m| m.request_focus(tree::focus_id()));
                }
            }
            Languages => {
                self.palette = Some((PaletteMode::Language, String::new(), 0));
                ctx.memory_mut(|m| m.request_focus(egui::Id::unique(PALETTE_FIELD)));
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
                    d.revision += 1; // for the backup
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
            OpenDir => self.start_folder_dialog(ctx),
            CloseDir => {
                self.set_folder(None);
                self.save_session();
            }
            FolderPanel if self.tree.is_none() => self.start_folder_dialog(ctx),
            FolderPanel => {
                self.settings.show_folder = !self.settings.show_folder;
                self.save_settings();
            }
            Beautify | BeautifyBuiltin => self.beautify(ctx, cmd == BeautifyBuiltin),
            Toolbar => {
                self.settings.show_toolbar = !self.settings.show_toolbar;
                self.save_settings();
            }
            Preferences => {
                self.open_settings();
                focus_editor = false;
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
        // One is at the box, and not at the cursor.
        let scroll = d.scroll_to_cursor;
        d.transaction(|d| d.replace_range(p, p + 1, if on { "x" } else { " " }));
        d.scroll_to_cursor = scroll;
    }

    /// A link clicked on a page, written in the file `from`. Web pages and mail open in the
    /// default program, notes open here, and anything else asks first.
    fn follow(&mut self, url: &str, from: Option<&std::path::Path>) {
        let target = match (url.strip_prefix('#'), from) {
            // A heading of an embedded note.
            (Some(a), Some(f)) => markdown::Link::Note(f.to_path_buf(), crate::mddom::percent_decode(a)),
            _ => markdown::link_target(url, from),
        };
        match target {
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
            markdown::Link::Missing(what) => self.toast(format!("“{}” was not found next to this file or in its vault", tree::clean(&what)), true),
        }
    }

    fn indent_unit(&self) -> String {
        self.doc_config().unit()
    }

    /// The settings as they apply to the current file.
    fn doc_config(&self) -> editor::EditorConfig {
        let mut c = self.settings.editor.clone();
        let d = self.doc();
        let s = d.own_style.or(d.style);
        c.insert_spaces = s.spaces.unwrap_or(c.insert_spaces);
        c.tab_width = s.width.unwrap_or(c.tab_width).clamp(1, 64);
        c
    }

    /// What `.editorconfig` wants done before a file is saved. Says if anything was.
    fn tidy(&mut self, idx: usize) -> bool {
        let d = &mut self.docs[idx];
        let s = d.style;
        if d.locked() || s.trim != Some(true) && s.final_newline != Some(true) {
            return false;
        }
        let scroll = d.scroll_to_cursor;
        let (mut carets, main) = d.carets();
        let mut edits = Vec::new();
        for l in (0..d.rope.len_lines()).rev().filter(|_| s.trim == Some(true)) {
            let (a, b) = (d.line_start(l), d.line_end(l));
            let n = d.rope.chars_at(b).reversed().take(b - a).take_while(|c| matches!(c, ' ' | '\t')).count();
            if n > 0 {
                edits.push((b - n, b));
            }
        }
        let end = d.len_chars();
        // As it will end then.
        let kept = edits.first().filter(|e| e.1 == end).map_or(end, |e| e.0);
        let last = kept > 0 && d.char_at(kept - 1) != Some('\n') && s.final_newline == Some(true);
        if edits.is_empty() && !last {
            return false;
        }
        for &(a, b) in &edits {
            for p in carets.iter_mut().flat_map(|c| [&mut c.anchor, &mut c.cursor]) {
                *p = ops::moved(*p, a, b, 0);
            }
        }
        d.transaction(|d| {
            if last {
                d.replace_range(end, end, "\n");
            }
            d.replace_ranges(edits.into_iter().rev().map(|(a, b)| (a, b, String::new())).collect());
        });
        d.set_carets(carets, main);
        d.scroll_to_cursor = scroll;
        true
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
        // What is above selected lines says how deep they are.
        let before = if whole { String::new() } else { d.rope.slice(0..a).to_string() };
        let last = d.rope.slice(b..).chars().all(char::is_whitespace);
        if whole && !builtin_only {
            if let Some(ext) = format::external_for(lang.as_deref(), d.path.as_deref(), &fake_file_name(lang.as_deref()), &self.settings.formatters, &self.settings.trusted_folders) {
                if let Some(folder) = ext.needs_trust {
                    self.asks.push(Ask::Trust { doc: d.id, folder, tool: ext.name });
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
        if text.len() + before.len() > 100_000 {
            // Big texts are formatted off the UI thread.
            let (tx, id, revision, ctx) = (self.fmt_tx.clone(), d.id, d.revision, ctx.clone());
            self.formatting = Some(id);
            self.toast("Formatting…", false);
            std::thread::spawn(move || {
                let result = if whole { format::run_builtin(kind, &text, &unit) } else { format::run_selection(kind, &before, &text, last, &unit) };
                let tool = kind.label().to_string();
                let _ = tx.send(FormatDone { doc: id, revision, range: (a, b), select: !whole, tool, result });
                ctx.request_repaint();
            });
            return;
        }
        let result = if whole { format::run_builtin(kind, &text, &unit) } else { format::run_selection(kind, &before, &text, last, &unit) };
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
        let old = d.rope.slice(a..b).to_string();
        let at = (a..=b).contains(&d.cursor).then(|| same_place(&old, d.cursor - a, &new)).flatten().map(|p| a + p);
        d.transaction(|d| ops::swap(d, a, b, &new));
        if select {
            // With the line break of an empty line at the end, or it would not count.
            let end = a + new.chars().count();
            d.select(a, if new.ends_with('\n') && end < d.len_chars() { end + 1 } else { end });
        } else {
            let p = at.unwrap_or_else(|| editor::pos_of(d, line, col));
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
        if self.reading() {
            self.page_marks = Some(self.doc().id);
            return self.md_preview.step(if forward { crate::mdview::Step::Next } else { crate::mdview::Step::Previous });
        }
        let doc = &mut self.docs[self.active];
        self.search.refresh(doc);
        let (a, b) = doc.selection();
        let from = if forward { if a == b { a } else { a + 1 } } else { a };
        let on = forward && self.found.is_some();
        let next = self.search.next_from(from, forward, !on);
        if on {
            self.found = Some(next.is_some());
            self.no_more = next.is_none();
        }
        if let Some(i) = next {
            let (s, e) = self.search.matches[i];
            doc.select(s, e);
            self.jumped = Some((doc.id, (s, e)));
            doc.md_reading = false;
        } else if !self.no_more && self.search.error.is_none() && !self.search.query.text.is_empty() {
            self.toast(format!("No results for “{}”", self.search.query.text), true);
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
        if self.palette.is_some() || self.asking() {
            return;
        }
        // Tab goes from Find to Replace and back, past the buttons between them.
        if self.find_open && self.replace_open && !self.reading() {
            let (find, replace) = (egui::Id::unique(FIND_FIELD), egui::Id::unique(REPLACE_FIELD));
            let (boxes, all) = self.find_buttons.unwrap_or((find, replace));
            // After the last button come those that were passed.
            for (from, to, m) in [(find, replace, Modifiers::NONE), (replace, find, Modifiers::SHIFT), (all, boxes, Modifiers::NONE)] {
                if ctx.memory(|m| m.has_focus(from)) && ctx.input_mut(|i| consume_exact(i, &KeyboardShortcut::new(m, Key::Tab))) {
                    ctx.memory_mut(|m| {
                        m.move_focus(egui::FocusDirection::None);
                        m.request_focus(to);
                    });
                    break;
                }
            }
        }
        let editor_focus = self.editor_has_focus(ctx);
        // Shortcuts with more modifiers first, so Ctrl+Shift+S is not taken by Ctrl+S.
        let mut table: Vec<(KeyboardShortcut, Cmd)> =
            Cmd::ALL.iter().flat_map(|c| c.shortcuts().into_iter().map(move |s| (s, *c))).collect();
        table.sort_by_key(|(s, _)| std::cmp::Reverse(s.modifiers.shift as u8 + s.modifiers.alt as u8));
        for (sc, cmd) in table {
            if cmd.scope() == Scope::Editor && !editor_focus {
                continue;
            }
            // The folder panel renames with it.
            if (sc.logical_key, sc.modifiers) == (Key::F2, Modifiers::NONE) && ctx.memory(|m| m.has_focus(tree::focus_id())) {
                continue;
            }
            if ctx.input_mut(|i| consume_exact(i, &sc)) {
                self.actions.push(Action::Cmd(cmd));
            }
        }
        // The text and the fields know these keys themselves; the page has no field.
        if self.reading() && !egui::Popup::is_any_open(ctx) && ctx.memory(|m| m.focused().is_none()) && ctx.input_mut(|i| consume_exact(i, &KeyboardShortcut::new(Modifiers::COMMAND, Key::A))) {
            self.actions.push(Action::Cmd(Cmd::SelectAll));
        }
        if self.reading() && !self.find_open && self.page_marks.is_some() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.page_marks = None;
        }
        // Escape closes the find bar wherever the keyboard is.
        if self.find_open && !egui::Popup::is_any_open(ctx) && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.find_open = false;
            remember(&mut self.store.searches, &self.search.query.text);
            self.after_find(ctx);
        }
        if !self.find_open {
            self.docs.iter_mut().for_each(|d| (d.search_in, d.picked) = (None, None));
            self.jumped = None;
        }
    }

    // ------------------------------------------------------------ frame logic

    fn beside(&self) -> Beside {
        let d = &self.docs[self.active];
        (d.id, self.right_active, d.revision, d.carets().0.iter().map(|c| (c.anchor, c.cursor)).collect())
    }

    /// Marks end when what they were made beside is another, with Escape, and
    /// when something else is used: a field here, the page and the text where
    /// they are drawn. Nothing else ends them.
    fn settle_last(&mut self, ctx: &egui::Context) {
        let (now, asking) = (self.beside(), self.asking());
        // Marks are of a page that is seen, beside the text or alone.
        let shown = self.reading() || self.split();
        let over = match &self.last {
            Last::Text => false,
            Last::Field { id, of, .. } => *of != (now.0, now.1) || ctx.read_response(*id).is_none(),
            Last::Page { of, .. } => *of != now || !shown,
            Last::Label { of, asking: a, .. } => *of != now || *a != asking,
        };
        if over {
            self.last = match &self.last {
                // Changed from elsewhere, by a box ticked on the page or on disk:
                // that is no work in the text.
                Last::Page { of, .. } | Last::Label { of, .. } if shown && (of.0, of.1, &of.3) == (now.0, now.1, &now.3) => Last::Page { of: now.clone(), marks: Default::default() },
                _ => Last::Text,
            };
        }
        // Of fields it tells the same, but there no label has a selection.
        let words = self.settled.lock().unwrap().take();
        if let Some(words) = words.filter(|_| ctx.plugin_or_default::<egui::text_selection::LabelSelectionState>().lock().has_selection()) {
            self.last = Last::Label { of: now.clone(), asking, words };
        }
        if self.palette.is_some() {
            return;
        }
        let focus = ctx.memory(|m| m.focused());
        if let Some(id) = focus.filter(|_| ctx.text_edit_focused()) {
            let range = egui::TextEdit::load_state(ctx, id).and_then(|s| s.cursor.char_range());
            self.last = Last::Field { id, of: (now.0, now.1), range };
        }
        // Escape is first for menus, dialogs and bars.
        let free = !egui::Popup::is_any_open(ctx) && !asking && !self.find_open && focus.is_none_or(|f| f == self.editor.id());
        if free && ctx.input(|i| i.key_pressed(Key::Escape)) {
            match &mut self.last {
                Last::Page { marks, .. } => *marks = Default::default(),
                Last::Label { words, .. } => words.clear(),
                _ => {}
            }
        }
    }

    /// The text has the keyboard, however it came to it: no field is used any
    /// more. Not while a button is held or a menu or list is open: what is
    /// chosen there is still for the field, and has been done when this is asked.
    fn settle_keyboard(&mut self, ctx: &egui::Context) {
        let free = self.palette.is_none() && !self.asking() && !egui::Popup::is_any_open(ctx) && !ctx.input(|i| i.pointer.any_down());
        if free && matches!(self.last, Last::Field { .. }) && ctx.memory(|m| m.has_focus(self.editor.id())) {
            self.last = Last::Text;
        }
    }

    /// Copy and Cut for what is marked outside of text and fields. Those see
    /// nothing of it then.
    fn share_copy(&mut self, ctx: &egui::Context) {
        self.md_preview.copy = false;
        let wish = |e: &egui::Event| matches!(e, egui::Event::Copy | egui::Event::Cut);
        if self.palette.is_some() || !ctx.input(|i| i.events.iter().any(wish)) {
            return;
        }
        match &self.last {
            Last::Page { marks, .. } if !marks.is_empty() => self.md_preview.copy = true,
            Last::Label { words, .. } if !words.is_empty() => ctx.copy_text(words.clone()),
            _ if self.asking() => return,
            // Nothing is selected: no line of a text that was not used last.
            Last::Page { .. } | Last::Label { .. } if self.reading() || !self.doc().carets().0.iter().any(|c| c.anchor != c.cursor) => self.toast("Nothing is selected", false),
            Last::Field { .. } if self.editor_has_focus(ctx) && !self.doc().carets().0.iter().any(|c| c.anchor != c.cursor) => self.toast("Nothing is selected", false),
            _ => return,
        }
        ctx.input_mut(|i| i.events.retain(|e| !wish(e)));
    }

    fn pre_frame(&mut self, ctx: &egui::Context) {
        // Alt+Z is a command: it must not type a `z` too.
        ctx.input_mut(|i| {
            // Alt may have been let go within the same frame.
            let is_alt = |m: &Modifiers| m.alt && !m.ctrl;
            let mut alt = is_alt(&i.modifiers);
            i.events.retain(|e| {
                match e {
                    egui::Event::Key { modifiers, pressed: true, .. } => alt = is_alt(modifiers),
                    egui::Event::ModifiersChanged(m) => alt |= is_alt(m),
                    egui::Event::Text(_) => return !alt,
                    _ => {}
                }
                true
            });
        });
        self.settle_last(ctx);
        // The older keys for the clipboard, in every field.
        let nothing = matches!(self.last, Last::Text) && self.editor_has_focus(ctx) && self.doc().carets().0.iter().all(|c| c.anchor == c.cursor);
        let mut paste = false;
        ctx.input_mut(|i| {
            i.events.retain_mut(|e| {
                let egui::Event::Key { key, pressed: true, modifiers: m, .. } = e else { return true };
                match key {
                    Key::Delete if m.matches_exact(Modifiers::SHIFT) && !nothing => *e = egui::Event::Cut,
                    Key::Insert if m.matches_exact(Modifiers::COMMAND) => *e = egui::Event::Copy,
                    Key::Insert if m.matches_exact(Modifiers::SHIFT) => {
                        paste = true;
                        return false;
                    }
                    _ => {}
                }
                true
            });
        });
        if paste {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaste);
        }
        self.share_copy(ctx);
        // A line that was copied, for a field: without its line break.
        if !self.editor_has_focus(ctx) {
            ctx.input_mut(|i| {
                for e in &mut i.events {
                    if let egui::Event::Paste(t) = e
                        && t.ends_with('\n')
                    {
                        t.truncate(t.trim_end_matches(['\r', '\n']).len());
                    }
                }
            });
        }
        // Files handed over by another `shirusu` launch.
        if let Some(rx) = &self.ipc_rx {
            let incoming: Vec<cli::Request> = rx.try_iter().collect();
            let called = !incoming.is_empty();
            for r in incoming {
                self.take_request(r);
            }
            if called {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                // Wayland does not let a window take the focus: ask for attention.
                if !ctx.input(|i| i.focused) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(egui::UserAttentionType::Informational));
                }
            }
        }
        let docs = &self.docs;
        self.waiting.retain(|(_, ids)| docs.iter().any(|d| ids.contains(&d.id)));
        while let Ok(r) = self.dialog_rx.try_recv() {
            if let DialogResult::SaveAs { path, .. } = &r {
                self.save_dialog = false;
                if path.is_none() {
                    self.save_queue.clear();
                }
            }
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
                        } else if then_close && self.asks.is_empty() {
                            self.stop_closing();
                        } else {
                            self.quit_after_queue = false;
                        }
                    }
                }
                DialogResult::SaveAs { path: None, .. } => {
                    self.stop_closing();
                }
            }
        }
        while !self.save_dialog && !self.save_queue.is_empty() {
            let id = self.save_queue.remove(0);
            if let Some(i) = self.index_of(id).filter(|&i| Self::has_unsaved(&self.docs[i])) {
                self.active = i;
                self.start_save_as(ctx, i, false);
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
        self.poll_replacing();
        // Dropped files.
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        if !dropped.is_empty() {
            self.open_paths(dropped);
        }
        // Files may have come and gone while another window was in use.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true)))) {
            if let Some(t) = &mut self.tree {
                t.refresh(ctx);
            }
            // And so may rules.
            self.docs.iter_mut().for_each(|d| d.styled = None);
            self.docs.iter_mut().for_each(|d| d.look_at_rights());
        }
        // Palette (wallpaper) changes and files changed on disk.
        let mut watch: Vec<_> = self.docs.iter().filter(|d| !d.pending_load).filter_map(|d| Some((d.path.clone()?, d.disk_stamp.filter(|_| d.disk_changed != Some(DiskChange::Deleted))))).collect();
        watch.extend(self.palette_watch.watched());
        if self.reading() || self.split() {
            watch.extend(self.md_preview.watched());
        }
        if let Some(o) = &mut self.other {
            watch.extend(o.preview.watched());
        }
        self.watcher.set_paths(watch);
        let mut again = Vec::new();
        let changes = self.watcher.take_changes();
        if !changes.is_empty() {
            if let Some(pal) = self.palette_watch.poll() {
                self.desktop = Some(pal);
            }
            for p in changes {
                self.md_preview.changed(&p);
                if let Some(o) = &mut self.other {
                    o.preview.changed(&p);
                }
                self.rules_saved(&p);
                for i in 0..self.docs.len() {
                    let d = &mut self.docs[i];
                    if d.path.as_ref() != Some(&p) || d.pending_load {
                        continue;
                    }
                    let now = fileio::stamp(&p);
                    if now == d.disk_stamp {
                        // Back as it was (a file moved, a disk mounted again).
                        if now.is_some() && d.follow.is_some() {
                            d.disk_changed = None;
                        } else if now.is_some() && (d.disk_changed.is_some() || d.unread.is_some()) && d.look_again(ctx) {
                            again.push(d.title());
                        }
                        continue;
                    }
                    if now.is_some() && d.follow.is_some() {
                        let end = if i == self.active { self.editor.at_end(d) } else { d.cursor == d.len_chars() };
                        if let Err(e) = d.follow_more(end) {
                            self.toast(format!("No longer following the file: {e}"), true);
                        }
                        continue;
                    }
                    if now.is_none() && d.follow.is_some() {
                        // Still followed when there is a new one.
                        d.disk_changed = Some(DiskChange::Deleted);
                        continue;
                    }
                    if now.is_none() {
                        d.gone();
                    } else if d.look_again(ctx) {
                        again.push(d.title());
                    }
                }
            }
        }
        for d in self.docs.iter_mut().filter(|d| d.look_soon) {
            d.look_soon = false;
            d.look_again(ctx);
        }
        // Rights may come later, which is no other state of the file.
        for d in self.docs.iter_mut().filter(|d| d.unread.is_some()) {
            if d.unread.as_ref().is_some_and(|u| u.1.elapsed() >= Duration::from_secs(1)) && !d.is_loading() && d.look_again(ctx) {
                again.push(d.title());
            }
            ctx.request_repaint_after(Duration::from_secs(1));
        }

        // Lazy load of the active tab.
        for d in &mut self.docs {
            let first = d.pending_load;
            if d.loaded() && !first {
                again.push(d.title());
            }
        }
        match &again[..] {
            [] => {}
            [t] => self.toast(format!("{t} changed on disk and was reloaded"), false),
            all => self.toast(format!("{} files changed on disk and were reloaded: {}", all.len(), all.join(", ")), false),
        }
        // Also that on the other side of a split window.
        let other = self.other.as_ref().and_then(|o| self.index_of(o.doc));
        for i in [Some(self.active), other].into_iter().flatten() {
            let d = &mut self.docs[i];
            if !d.pending_load || d.is_loading() {
                continue;
            }
            if d.is_big() {
                d.load_behind(ctx);
            } else {
                let _ = d.load_now(None);
            }
        }
        self.settle_styles();
        self.admin_saved();
        // Grammars finished loading after documents were opened.
        if highlight::get().is_some() {
            for d in &mut self.docs {
                if d.hl.syntax.is_none() && !d.syntax_locked && !d.pending_load && d.revision < 3 && d.path.is_some() {
                    d.redetect_syntax();
                }
            }
        }

        // Ask about the next tab waiting to be closed.
        if self.confirm_close.is_none() && !self.save_dialog && self.asks.is_empty() {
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
        if any_unbacked || self.backup_failed && self.docs.iter().any(Self::has_unsaved) {
            // A window that is not in front may not be drawn again for a long time.
            let leaving = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(false))));
            if self.last_backup.elapsed() > Duration::from_secs(7) || leaving {
                self.save_session();
            } else {
                ctx.request_repaint_after(Duration::from_secs(7).saturating_sub(self.last_backup.elapsed()));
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
                Action::Follow { url, from, right } => {
                    if self.other.is_some() && right != self.right_active {
                        self.swap_panes();
                        self.search.invalidate();
                    }
                    self.follow(&url, from.as_deref());
                }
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
                Action::OpenAgain(p) => self.open_again(p),
                Action::ClearRecent => self.recent.clear(),
                Action::ConvertEncoding(..) if self.doc().load_error.is_some() => self.toast("This file could not be read", true),
                Action::ConvertEncoding(..) if self.doc().follow.is_some() => self.toast("This file is being followed. Stop that first", true),
                Action::ConvertEncoding(enc, bom) => {
                    let d = self.doc_mut();
                    // Check that the text fits the new encoding first.
                    match fileio::encode(&d.rope.to_string(), enc, bom, d.eol) {
                        Ok(_) => {
                            d.encoding = enc;
                            (d.encoding_locked, d.lock_guessed) = (false, false);
                            d.bom = bom;
                            d.force_dirty = true;
                            d.revision += 1; // for the backup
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
                        } else {
                            (d.encoding_locked, d.lock_guessed) = (true, false);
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
                    self.doc_mut().own_style.width = Some(n);
                }
                Action::SetSpaces(b) => {
                    self.doc_mut().own_style.spaces = Some(b);
                }
                Action::ClosePane { right } => {
                    if right == self.right_active {
                        self.swap_panes();
                    }
                    self.close_pane();
                    self.editor.focus(ctx);
                }
                Action::OtherSide(i) => {
                    if let Some(id) = self.docs.get(i).map(|d| d.id) {
                        self.open_pane(Some(id));
                    }
                }
                Action::PlayNamed(i, to_end) => {
                    if let Some(m) = self.settings.macros.get(i).cloned() {
                        self.play_macro(ctx, &m.steps, to_end);
                    }
                }
                Action::DropMacro(i) => {
                    if i < self.settings.macros.len() {
                        self.settings.macros.remove(i);
                        self.save_settings();
                    }
                }
                Action::IndentForAll => {
                    let c = self.doc_config();
                    self.settings.editor.insert_spaces = c.insert_spaces;
                    self.settings.editor.tab_width = c.tab_width;
                    self.save_settings();
                    self.toast("Files without an indentation of their own now use this", false);
                }
                Action::SaveAdmin(id) => self.ask_admin(id),
                Action::SetReading(on) => {
                    self.doc_mut().md_reading = on;
                    self.doc_mut().md_split = false;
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
                        if let Err(e) = d.load_now(None) {
                            self.toast(format!("Could not reload: {e}"), true);
                        }
                    }
                }
                Action::KeepMine => {
                    let d = self.doc_mut();
                    d.keep_mine();
                }
                Action::OpenAt { doc, path, line, col, len } => self.open_at(doc, path, line, col, len),
                // Nothing to save, and perhaps it could not be.
                Action::SaveClose if !Self::has_unsaved(self.doc()) => self.close_now(self.active),
                Action::SaveClose => self.save_or_dialog(ctx, self.active, true),
                Action::Heading(line) => {
                    if self.reading() {
                        self.md_preview.go_to_line(line as f32, 0.0);
                    } else {
                        let i = self.active;
                        let p = self.doc().line_start(line);
                        self.docs[i].set_cursor(p, false);
                        self.editor.go_to_line(&mut self.docs[i], line as f32, 0.0);
                        self.editor.focus(ctx);
                    }
                }
                Action::Goto(line, col) => {
                    self.doc_mut().md_reading = false;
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
            // In a small window they are all in one.
            let width = ui.available_width();
            // Letting go of the mouse would take the keyboard back.
            let focus = self.menu_focus && !ui.input(|i| i.pointer.any_down());
            self.menu_focus &= !focus;
            let mut all = |ui: &mut Ui| {
            let file = tall_menu(ui, "File", |ui| {
                item(ui, actions, Cmd::New);
                item(ui, actions, Cmd::Open);
                item(ui, actions, Cmd::OpenDir);
                item(ui, actions, Cmd::QuickOpen);
                tall_menu(ui, "Open Recent", |ui| {
                    if self.recent.is_empty() {
                        ui.weak("Nothing yet");
                    }
                    for p in self.recent.iter().take(15) {
                        if ui.button(p.display().to_string()).clicked() {
                            actions.push(Action::OpenAgain(p.clone()));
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
                item(ui, actions, Cmd::FollowEnd);
                ui.separator();
                item(ui, actions, Cmd::CopyPath);
                item(ui, actions, Cmd::CopyName);
                item(ui, actions, Cmd::OpenFolder);
                ui.separator();
                item(ui, actions, Cmd::Close);
                item(ui, actions, Cmd::CloseAll);
                if self.tree.is_some() {
                    item(ui, actions, Cmd::CloseDir);
                }
                item(ui, actions, Cmd::Quit);
            });
            let macros = self.settings.macros.clone();
            tall_menu(ui, "Edit", |ui| {
                item(ui, actions, Cmd::Undo);
                item(ui, actions, Cmd::Redo);
                ui.separator();
                item(ui, actions, Cmd::Cut);
                item(ui, actions, Cmd::Copy);
                item(ui, actions, Cmd::Paste);
                item(ui, actions, Cmd::SelectAll);
                ui.separator();
                item(ui, actions, Cmd::AddNext);
                tall_menu(ui, "Macro", |ui| {
                    for c in [Cmd::RecordMacro, Cmd::PlayMacro, Cmd::PlayToEnd, Cmd::SaveMacro] {
                        item(ui, actions, c);
                    }
                    for (i, m) in macros.iter().enumerate() {
                        if i == 0 {
                            ui.separator();
                        }
                        tall_menu(ui, tree::clean(&m.name), |ui| {
                            if ui.button("Play").clicked() {
                                actions.push(Action::PlayNamed(i, false));
                            }
                            if ui.button("Play to End of File").clicked() {
                                actions.push(Action::PlayNamed(i, true));
                            }
                            if ui.button("Remove").clicked() {
                                actions.push(Action::DropMacro(i));
                            }
                        });
                    }
                });
                if markdown::is_markdown(&self.docs[self.active]) {
                    tall_menu(ui, "Markdown", |ui| {
                        for c in [Cmd::MdBold, Cmd::MdItalic, Cmd::MdLink, Cmd::Headings] {
                            item(ui, actions, c);
                        }
                    });
                }
                tall_menu(ui, "Line Operations", |ui| {
                    for c in [Cmd::Duplicate, Cmd::DeleteLine, Cmd::MoveUp, Cmd::MoveDown, Cmd::JoinLines] {
                        item(ui, actions, c);
                    }
                    ui.separator();
                    for c in [Cmd::SortAsc, Cmd::SortDesc, Cmd::SortNumeric, Cmd::Reverse, Cmd::Dedup, Cmd::RemoveEmpty] {
                        item(ui, actions, c);
                    }
                });
                tall_menu(ui, "Convert Case", |ui| {
                    for c in [Cmd::Upper, Cmd::Lower, Cmd::TitleCase] {
                        item(ui, actions, c);
                    }
                });
                tall_menu(ui, "Whitespace", |ui| {
                    for c in [Cmd::Indent, Cmd::Outdent, Cmd::TrimTrailing, Cmd::TabsToSpaces, Cmd::SpacesToTabs] {
                        item(ui, actions, c);
                    }
                });
                tall_menu(ui, "Line Endings", |ui| {
                    for c in [Cmd::EolCrLf, Cmd::EolLf, Cmd::EolCr] {
                        item(ui, actions, c);
                    }
                });
                item(ui, actions, Cmd::ToggleComment);
                ui.separator();
                item(ui, actions, Cmd::Beautify);
                item(ui, actions, Cmd::BeautifyBuiltin);
            });
            tall_menu(ui, "Search", |ui| {
                for c in [Cmd::Find, Cmd::Replace, Cmd::FindNext, Cmd::FindPrev, Cmd::FindList, Cmd::FindInFiles, Cmd::GotoLine, Cmd::Bookmark, Cmd::NextBookmark, Cmd::PrevBookmark, Cmd::ClearBookmarks] {
                    item(ui, actions, c);
                }
            });
            let split = self.other.is_some();
            tall_menu(ui, "View", |ui| {
                let c = &self.settings.editor;
                check(ui, actions, Cmd::WordWrap, c.word_wrap);
                check(ui, actions, Cmd::Whitespace, c.show_whitespace);
                check(ui, actions, Cmd::AutoClose, c.auto_close);
                check(ui, actions, Cmd::SplitView, split);
                tall_menu(ui, "Folding", |ui| {
                    for c in [Cmd::Fold, Cmd::FoldAll, Cmd::UnfoldAll] {
                        item(ui, actions, c);
                    }
                });
                check(ui, actions, Cmd::LineNumbers, c.line_numbers);
                check(ui, actions, Cmd::IndentGuides, c.indent_guides);
                check(ui, actions, Cmd::MarkdownReading, self.docs[self.active].md_reading);
                check(ui, actions, Cmd::MarkdownSplit, self.docs[self.active].md_split);
                check(ui, actions, Cmd::FolderPanel, self.tree.is_some() && self.settings.show_folder);
                check(ui, actions, Cmd::Toolbar, self.settings.show_toolbar);
                check(ui, actions, Cmd::StatusBar, self.settings.show_status_bar);
                ui.separator();
                item(ui, actions, Cmd::ZoomIn);
                item(ui, actions, Cmd::ZoomOut);
                item(ui, actions, Cmd::ZoomReset);
                ui.separator();
                item(ui, actions, Cmd::Palette);
                item(ui, actions, Cmd::Preferences);
                item(ui, actions, Cmd::OpenSettings);
            });
            let doc = &self.docs[self.active];
            tall_menu(ui, "Encoding", |ui| encoding_menu(ui, doc, actions));
            tall_menu(ui, "Language", |ui| {
                item(ui, actions, Cmd::Languages);
                ui.separator();
                language_menu(ui, doc, actions);
            });
            file.response
            };
            let first = if width < 440.0 {
                let r = tall_menu(ui, icon::LIST, |ui| {
                    all(ui);
                });
                named(r.response, "Menu")
            } else {
                all(ui)
            };
            if focus {
                first.request_focus();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = if width > 470.0 { format!("{}  Commands", icon::MAGNIFYING_GLASS) } else { icon::MAGNIFYING_GLASS.into() };
                let r = ui.add(egui::Button::new(RichText::new(label).size(12.5)).frame_when_inactive(false));
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Commands"));
                if r.on_hover_text(Cmd::Palette.shortcuts().first().map(|s| ctx.format_shortcut(s)).unwrap_or_default()).clicked() {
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
        let clip_ok = has_sel || cfg.copy_line_without_selection || !matches!(self.last, Last::Text);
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
            // The Markdown switch always stays; icons that do not fit are left
            // out (all of them are in the menus too).
            let bar = ui.max_rect().width();
            let room = ui.max_rect().right() - if md { markdown_toggle_width(ui, &t, bar) + 10.0 } else { 0.0 };
            for (gi, group) in groups.iter().enumerate() {
                if ui.cursor().left() + 13.0 + 32.0 > room {
                    break;
                }
                if gi > 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(13.0, 26.0), Sense::hover());
                    ui.painter().vline(r.center().x, (r.center().y - 9.0)..=(r.center().y + 9.0), Stroke::new(1.0, t.border));
                }
                for (glyph, double, cmd, enabled, on, tip) in group.iter() {
                    if ui.cursor().left() + 31.0 > room {
                        break;
                    }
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
                    focus_ring(ui, &resp, rect, &t);
                    let resp = resp.on_hover_text(label);
                    if resp.clicked() {
                        self.actions.push(Action::Cmd(*cmd));
                    }
                }
            }
            if md {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if let Some(on) = markdown_toggle(ui, &t, reading, &ctx, bar) {
                        self.actions.push(Action::SetReading(on));
                    }
                });
            }
        });
    }

    fn tab_bar(&mut self, ui: &mut Ui) {
        let height = ui.available_height();
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if self.docs.len() > 1 {
                let r = ui.add(egui::Button::new(RichText::new(icon::CARET_DOWN).size(13.0).color(self.theme.text_dim)).frame_when_inactive(false)).on_hover_text("List of open tabs");
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "List of open tabs"));
                if r.clicked() {
                    self.actions.push(Action::Cmd(Cmd::TabList));
                }
            }
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| self.tab_strip(ui, height));
        });
    }

    fn tab_strip(&mut self, ui: &mut Ui, height: f32) {
        let t = &self.theme;
        egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let font = FontId::proportional(13.0);
                    let pointer = ui.ctx().pointer_interact_pos();
                    let mut hovered_tab = None;
                    let mut rects = Vec::new();
                    let shown = self.docs[self.active].id;
                    let moved = std::mem::replace(&mut self.last_active, shown) != shown;
                    let hints = tab_hints(&self.docs);
                    // The wheel moves along the tabs.
                    if ui.rect_contains_pointer(ui.clip_rect()) {
                        let by = ui.input(|i| if i.smooth_scroll_delta().x == 0.0 { i.smooth_scroll_delta().y } else { 0.0 });
                        if by != 0.0 {
                            ui.scroll_with_delta(vec2(by, 0.0));
                        }
                    }
                    for (i, d) in self.docs.iter().enumerate() {
                        let active = i == self.active;
                        let title = d.title();
                        let galley = ui.painter().layout_no_wrap(title.clone(), font.clone(), t.text);
                        let hint = (!hints[i].is_empty()).then(|| ui.painter().layout_no_wrap(hints[i].clone(), FontId::proportional(11.0), t.text_faint));
                        let w = (galley.size().x + hint.as_ref().map_or(0.0, |h| h.size().x + 6.0) + 52.0).clamp(90.0, 300.0);
                        // Named after the tab, so that an open menu stays with it.
                        let (_, rect) = ui.allocate_space(vec2(w, height));
                        let resp = ui.interact(rect, ui.scope_id().with(("tab", d.id)), Sense::click_and_drag());
                        let tab_rect = rect.shrink2(vec2(0.0, 0.0)).with_min_y(rect.top() + 5.0);
                        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, &title));
                        let hovered = resp.hovered();
                        if active && moved || resp.gained_focus() {
                            ui.scroll_to_rect(rect, None);
                        }
                        if pointer.is_some_and(|p| rect.contains(p)) {
                            hovered_tab = Some(i);
                        }
                        rects.push(rect);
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
                        let galley = ui.painter().layout_no_wrap(title.clone(), font.clone(), text_color);
                        let text_max = tab_rect.width() - 44.0;
                        let tp = pos2(tab_rect.left() + 14.0, tab_rect.center().y - galley.size().y / 2.0);
                        let clip = egui::Rect::from_min_size(pos2(tab_rect.left() + 12.0, tab_rect.top()), vec2(text_max + 2.0, tab_rect.height()));
                        if let Some(h) = hint {
                            let x = (tp.x + galley.size().x + 6.0).min(clip.right() - h.size().x.min(90.0));
                            let hp = pos2(x, tab_rect.center().y - h.size().y / 2.0 + 0.5);
                            ui.painter().with_clip_rect(clip.with_max_x(x - 4.0)).galley(tp, galley, text_color);
                            ui.painter().with_clip_rect(clip).galley(hp, h, t.text_faint);
                        } else {
                            ui.painter().with_clip_rect(clip).galley(tp, galley, text_color);
                        }

                        focus_ring(ui, &resp, tab_rect, t);
                        // Close button, or a dot for unsaved changes.
                        let close_rect = egui::Rect::from_center_size(pos2(tab_rect.right() - 18.0, tab_rect.center().y), vec2(20.0, 20.0));
                        let close_resp = ui.interact(close_rect, ui.scope_id().with(("close", d.id)), Sense::click());
                        close_resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Close {title}")));
                        if close_resp.gained_focus() {
                            ui.scroll_to_rect(rect, None);
                        }
                        focus_ring(ui, &close_resp, close_rect, t);
                        let show_x = hovered || close_resp.has_focus() || close_resp.hovered() || active && !d.is_dirty();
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
                            self.tab_drag = Some(d.id);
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
                            if ui.button("Show on Other Side").clicked() {
                                self.actions.push(Action::OtherSide(i));
                            }
                            if markdown::is_markdown(d) {
                                ui.separator();
                                markdown_menu(ui, d, |a| {
                                    self.actions.push(Action::Activate(i));
                                    self.actions.push(a);
                                });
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
                    if let Some(held) = self.tab_drag {
                        let from = self.docs.iter().position(|d| d.id == held);
                        if let Some(from) = from.filter(|_| ui.input(|i| i.pointer.primary_down())) {
                            // Only when the dragged tab will then be under the
                            // pointer, or a wide one would swap back at once.
                            let fits = |to: usize| {
                                let (Some(p), Some(a), Some(b)) = (pointer, rects.get(from), rects.get(to)) else { return false };
                                if to > from { p.x >= b.right() - a.width() } else { p.x <= b.left() + a.width() }
                            };
                            if let Some(to) = hovered_tab.filter(|&to| to != from && fits(to)) {
                                self.actions.push(Action::MoveTab(from, to));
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
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "New tab"));
                    if resp.on_hover_text("New tab").clicked() {
                        self.actions.push(Action::Cmd(Cmd::New));
                    }
                });
            });
    }

    /// Of what is selected, or of the whole file. For text, not for code.
    fn word_count(&mut self) -> Option<usize> {
        let d = &self.docs[self.active];
        if d.len_chars() > 2_000_000 || !(markdown::is_markdown(d) || d.hl.syntax.is_none()) {
            return None;
        }
        let mut parts = selections(d);
        if parts.is_empty() {
            parts.push((0, d.len_chars()));
        }
        let key = (d.id, d.revision, parts);
        if self.words.as_ref().is_none_or(|w| w.0 != key) {
            let n = key.2.iter().map(|&(a, b)| mdwrite::words(d.rope.slice(a..b).chars())).sum();
            self.words = Some((key, n));
        }
        self.words.as_ref().map(|w| w.1)
    }

    fn status_bar(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let words = self.word_count();
        let d = &self.docs[self.active];
        let line = d.line_of(d.cursor);
        let col = {
            let ls = d.line_start(line);
            d.cursor - ls + 1
        };
        let file_cfg = self.doc_config();
        let recording = self.recording.is_some();
        let actions = &mut self.actions;
        // A click on it is no wish to copy it.
        ui.style_mut().interaction.selectable_labels = false;
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.spacing_mut().button_padding = vec2(8.0, 2.0);
            let all = ui.max_rect();
            let w = |ui: &Ui, s: &str| ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(12.0), t.text).size().x;
            let place = w(ui, &format!("Ln {}, Col {}", line + 1, col)) + 26.0;
            let seg = |ui: &mut Ui, text: String| -> egui::Response {
                ui.add(egui::Button::new(RichText::new(text).size(12.0).color(t.text_dim)).frame_when_inactive(false))
            };
            if seg(ui, format!("Ln {}, Col {}", line + 1, col)).on_hover_text("Go to line").clicked() {
                actions.push(Action::Cmd(Cmd::GotoLine));
            }
            let mut bar = ui.new_child(egui::UiBuilder::new().max_rect(all).layout(Layout::right_to_left(Align::Center)));
            let mut right = |ui: &mut Ui| {
                let fits = |ui: &Ui, s: &str| ui.cursor().right() - w(ui, s) - 22.0 > all.left() + place;
                let lang = d.hl.syntax.clone().unwrap_or_else(|| "Plain Text".into());
                if seg(ui, lang).on_hover_text("Change language").clicked() {
                    actions.push(Action::Cmd(Cmd::Languages));
                }
                let enc = fileio::encoding_label(d.encoding, d.bom);
                if !fits(ui, enc.as_ref()) {
                    return;
                }
                egui::containers::menu::MenuButton::from_button(egui::Button::new(RichText::new(enc).size(12.0).color(t.text_dim)).frame_when_inactive(false))
                    .ui(ui, |ui| encoding_menu(ui, d, actions));
                let eol = if d.mixed_eol { format!("{} (mixed)", d.eol.label()) } else { d.eol.label().to_string() };
                if !fits(ui, &eol) {
                    return;
                }
                egui::containers::menu::MenuButton::from_button(egui::Button::new(RichText::new(eol).size(12.0).color(t.text_dim)).frame_when_inactive(false))
                    .ui(ui, |ui| {
                        for (c, e) in [(Cmd::EolCrLf, Eol::CrLf), (Cmd::EolLf, Eol::Lf), (Cmd::EolCr, Eol::Cr)] {
                            if ui.add(egui::Button::new(e.long_label()).selected(d.eol == e)).clicked() {
                                actions.push(Action::Cmd(c));
                            }
                        }
                    });
                let cfg = &file_cfg;
                let ind = if cfg.insert_spaces { format!("Spaces: {}", cfg.tab_width) } else { format!("Tab Size: {}", cfg.tab_width) };
                if !fits(ui, &ind) {
                    return;
                }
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
                        ui.separator();
                        if ui.button("Use for All Files").on_hover_text("Except those that are indented differently already").clicked() {
                            actions.push(Action::IndentForAll);
                        }
                    });
                if !d.extra.is_empty() && fits(ui, "10000 cursors") {
                    ui.label(RichText::new(format!("{} cursors", d.extra.len() + 1)).size(12.0).color(t.accent));
                }
                if recording && fits(ui, "XX Recording") && seg(ui, format!("{} Recording", icon::RECORD)).on_hover_text("Stop recording the macro").clicked() {
                    actions.push(Action::Cmd(Cmd::RecordMacro));
                }
                if d.overwrite && fits(ui, "OVR") {
                    ui.label(RichText::new("OVR").size(12.0).color(t.accent));
                }
                if (cfg.font_size - 14.0).abs() > 0.1 && fits(ui, "1000%") {
                    if seg(ui, format!("{:.0}%", cfg.font_size / 14.0 * 100.0)).on_hover_text("Reset zoom").clicked() {
                        actions.push(Action::Cmd(Cmd::ZoomReset));
                    }
                }
                if d.read_only && fits(ui, "XX Read-only") {
                    ui.label(RichText::new(format!("{} Read-only", icon::LOCK_SIMPLE)).size(12.0).color(t.text_dim));
                }
            };
            right(&mut bar);
            let edge = bar.min_rect().left().max(all.left() + place);
            // What does not fit is left out, the least needed first.
            let room = |ui: &Ui, s: &str| ui.cursor().left() + w(ui, s) + 10.0 < edge;
            let parts = selections(d);
            if let Some(&(a, b)) = parts.first() {
                let n: usize = parts.iter().map(|p| p.1 - p.0).sum();
                let lines = if parts.len() == 1 { d.line_of(b) - d.line_of(a) + 1 } else { 1 };
                let txt = if lines > 1 { format!("{n} selected ({lines} lines)") } else { format!("{n} selected") };
                if room(ui, &txt) {
                    ui.label(RichText::new(txt).size(12.0).color(t.text_faint));
                }
            }
            let n = d.rope.len_lines();
            let txt = format!("   {n} line{}", if n == 1 { "" } else { "s" });
            if room(ui, &txt) {
                ui.label(RichText::new(txt).size(12.0).color(t.text_faint));
            }
            if let Some(n) = words {
                let of = if !parts.is_empty() { " selected" } else { "" };
                let s = format!("   {n} word{}{of}", if n == 1 { "" } else { "s" });
                if room(ui, &s) {
                    ui.label(RichText::new(s).size(12.0).color(t.text_faint));
                }
            }
        });
    }

    fn banners(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let d = &self.docs[self.active];
        let mut msg: Option<(String, bool, Vec<(&str, Action)>)> = None;
        let waited = self.waiting.iter().any(|(_, ids)| ids.contains(&d.id));
        if d.pending_load && d.is_loading() {
            msg = Some(("Reading this file…".into(), false, vec![]));
        } else if d.follow.is_some() && d.disk_changed == Some(DiskChange::Deleted) {
            msg = Some(("This file is gone. Its new lines are shown when it is back.".into(), true, vec![("Stop", Action::Cmd(Cmd::FollowEnd))]));
        } else if d.follow.is_some() {
            msg = Some(("Showing new lines as they are written to this file. It cannot be changed meanwhile.".into(), false, vec![("Stop", Action::Cmd(Cmd::FollowEnd))]));
        } else if let Some(e) = &d.load_error {
            msg = Some((format!("Could not read this file: {e}"), true, vec![("Retry", Action::ReloadActive)]));
        } else if let Some((e, _)) = &d.unread {
            msg = Some((format!("This file changed on disk, but it could not be read: {e}"), true, vec![("Retry", Action::ReloadActive)]));
        } else if d.disk_changed == Some(DiskChange::Modified) {
            msg = Some((
                if d.has_edits() { "This file changed on disk, and you have unsaved changes." } else { "This file changed on disk." }.into(),
                true,
                vec![("Reload from disk", Action::ReloadActive), ("Keep my version", Action::KeepMine)],
            ));
        } else if d.disk_changed == Some(DiskChange::Deleted) {
            msg = Some(("This file no longer exists on disk. Save to recreate it.".into(), true, vec![("Save", Action::Cmd(Cmd::Save))]));
        } else if let Some(e) = &d.save_error {
            let mut b = vec![("Try again", Action::Cmd(Cmd::Save)), ("Save As…", Action::Cmd(Cmd::SaveAs))];
            if d.no_write && !d.read_only {
                b.insert(0, ("Save as administrator", Action::SaveAdmin(d.id)));
            }
            msg = Some((format!("Your changes are not saved: {e}"), true, b));
        } else if d.no_write && !d.read_only {
            msg = Some(("You may read this file, but not change it. Saving needs the administrator password.".into(), false, if d.has_edits() { vec![("Save as administrator", Action::SaveAdmin(d.id)), ("Save As…", Action::Cmd(Cmd::SaveAs))] } else { vec![] }));
        } else if d.decode_errors {
            msg = Some((
                format!("Some bytes are not valid {}. They are shown as �, and saving will replace them.", d.encoding.name()),
                false,
                if waited { vec![("Save and Close", Action::SaveClose)] } else { vec![] },
            ));
        } else if waited {
            msg = Some(("Another program is waiting for this file. It goes on when you close the tab.".into(), false, vec![("Save and Close", Action::SaveClose)]));
        }
        if self.backup_failed && msg.is_none() && Self::has_unsaved(d) {
            msg = Some(("Text that is not saved cannot be backed up now. Save it to a file.".into(), true, vec![("Save", Action::Cmd(Cmd::Save))]));
        }
        let Some((text, warn, buttons)) = msg else { return };
        let fill = if warn { mix(t.editor_bg, t.error, 0.16) } else { mix(t.editor_bg, t.accent, 0.12) };
        Frame::NONE.fill(fill).inner_margin(Margin::symmetric(14, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // The buttons get lines of their own if they do not fit beside the text.
            let text_w = ui.painter().layout_no_wrap(text.clone(), egui::TextStyle::Body.resolve(ui.style()), t.text).size().x;
            let need: f32 = buttons.iter().map(|b| ui.painter().layout_no_wrap(b.0.to_string(), egui::TextStyle::Button.resolve(ui.style()), t.text).size().x + 40.0).sum::<f32>() + text_w + 40.0;
            if need > ui.available_width() {
                ui.label(RichText::new(text).color(t.text));
                ui.horizontal_wrapped(|ui| {
                    for (label, action) in buttons {
                        if ui.button(label).clicked() {
                            self.actions.push(action);
                        }
                    }
                });
                return;
            }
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
        let width = 470.0f32.min(area.width() - 24.0).max(150.0);
        let small = width < 440.0;
        let pos = pos2((area.right() - width - 40.0).max(area.left() + 4.0), area.top() + 10.0);
        let ctx = ui.ctx().clone();
        let mut close = false;
        let mut next = None;
        let mut replace_one = false;
        let mut replace_all = false;
        let mut first_box = None;
        let bar = egui::Area::new(egui::Id::unique("find-bar")).fixed_pos(pos).order(egui::Order::Foreground).show(&ctx, |ui| {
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
                        let now = *on;
                        r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, now, tip));
                        if r.clicked() {
                            *on = !*on;
                        }
                        r.id
                    };
                    ui.horizontal_wrapped(|ui| {
                        let reading = self.reading();
                        let chev = if self.replace_open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
                        // On the page nothing can be replaced.
                        if reading {
                            ui.add_space(6.0);
                        } else if named(ui.add(egui::Button::new(chev).frame_when_inactive(false)), "Toggle replace").clicked() {
                            self.replace_open = !self.replace_open;
                        }
                        let field_w = if small { width - if reading { 50.0 } else { 74.0 } } else { (width - if reading { 250.0 } else { 334.0 }).max(60.0) };
                        let edit = egui::TextEdit::singleline(&mut self.search.query.text)
                            .hint_text("Find")
                            .desired_width(field_w)
                            .id(egui::Id::unique(FIND_FIELD));
                        let r = ui.add(edit);
                        if self.focus_find {
                            // A new bar is measured first, without being drawn.
                            r.request_focus();
                            // Until the mouse is up, or letting go would take it away.
                            self.focus_find = !ui.is_visible() || ctx.input(|i| i.pointer.any_down());
                            ctx.request_repaint();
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
                            if enter {
                                remember(&mut self.store.searches, &self.search.query.text);
                            }
                            // Up and down go through earlier searches.
                            let (up, down) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
                            if (up || down) && !self.store.searches.is_empty() {
                                let now = self.store.searches.iter().position(|s| *s == self.search.query.text);
                                let to = match (now, up) {
                                    (None, true) => Some(0),
                                    (Some(i), true) => Some((i + 1).min(self.store.searches.len() - 1)),
                                    (Some(i), false) => i.checked_sub(1),
                                    (None, false) => None,
                                };
                                if let Some(i) = to {
                                    self.search.query.text = self.store.searches[i].clone();
                                    focus_find(&ctx, &self.search.query.text);
                                }
                            }
                        }
                        if small && named(ui.add(egui::Button::new(icon::X).frame_when_inactive(false)), "Close (Esc)").clicked() {
                            close = true;
                        }
                        first_box = Some(toggle(ui, &mut self.search.query.case, "Aa", "Match case"));
                        toggle(ui, &mut self.search.query.whole_word, "ab", "Whole word");
                        toggle(ui, &mut self.search.query.regex, ".*", "Regular expression");
                        let d = &mut self.docs[self.active];
                        let mut within = d.search_in.is_some();
                        let was = within;
                        if !reading {
                            toggle(ui, &mut within, icon::SELECTION, "Only in the selection");
                        }
                        if within != was {
                            if was {
                                d.search_in = None;
                            } else if d.has_selection() {
                                // Typing in the bar has moved the selection to a match.
                                let moved = self.jumped == Some((d.id, d.selection()));
                                d.search_in = Some(d.picked.filter(|_| moved).unwrap_or(d.selection()));
                                let from = d.search_in.unwrap().0;
                                self.search.refresh(d);
                                if let Some(i) = self.search.next_from(from, true, true) {
                                    let (a, b) = self.search.matches[i];
                                    d.select(a, b);
                                    self.jumped = Some((d.id, (a, b)));
                                }
                            } else {
                                self.toast = Some(("Select the text to search in first".into(), Instant::now(), false));
                            }
                        }
                        let on_page = self.md_preview.matches();
                        let count = if self.search.error.is_some() {
                            RichText::new(icon::WARNING).color(t.error)
                        } else if self.search.query.text.is_empty() {
                            RichText::new("")
                        } else if reading && (on_page.1 > 0 || !on_page.2) {
                            let cur = on_page.0.map_or("?".into(), |i| (i + 1).to_string());
                            let more = if on_page.2 { "" } else { "+" };
                            RichText::new(format!("{cur}/{}{more}", on_page.1)).size(12.0).color(t.text_dim)
                        } else if reading || self.search.matches.is_empty() {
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
                        if named(ui.add(egui::Button::new(icon::ARROW_UP).frame_when_inactive(false)), "Previous (Shift+Enter)").clicked() {
                            next = Some(false);
                        }
                        if named(ui.add(egui::Button::new(icon::ARROW_DOWN).frame_when_inactive(false)), "Next (Enter)").clicked() {
                            next = Some(true);
                        }
                        if !reading && named(ui.add(egui::Button::new(icon::LIST_BULLETS).frame_when_inactive(false)), "List all matches").clicked() {
                            self.actions.push(Action::Cmd(Cmd::FindList));
                        }
                        if !small && named(ui.add(egui::Button::new(icon::X).frame_when_inactive(false)), "Close (Esc)").clicked() {
                            close = true;
                        }
                    });
                    if self.replace_open && !self.reading() {
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(26.0);
                            let r = ui.add(
                                egui::TextEdit::singleline(&mut self.search.replace)
                                    .hint_text("Replace")
                                    .desired_width(if small { width - 40.0 } else { (width - 250.0).max(70.0) })
                                    .id(egui::Id::unique(REPLACE_FIELD)),
                            );
                            if r.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter)) {
                                replace_one = true;
                                r.request_focus();
                            }
                            if ui.button("Replace").clicked() {
                                replace_one = true;
                            }
                            let r = ui.button("Replace All");
                            replace_all = r.clicked();
                            self.find_buttons = first_box.map(|b| (b, r.id));
                        });
                    }
                });
        });

        // A click in the bar took the keyboard from the field: without this the
        // text would get it, with the match selected.
        // (Not a click on a menu that lies over it.)
        let inside = ctx.input(|i| i.pointer.interact_pos()).is_some_and(|p| ctx.layer_id_at(p) == Some(bar.response.layer_id));
        let (pressed, released) = ctx.input(|i| (i.pointer.any_pressed(), i.pointer.any_released()));
        let lost = ctx.memory(|m| m.focused().is_none_or(|f| pressed && f == self.editor.id()));
        if inside && !close && lost && (pressed || released) {
            let field = if replace_one { REPLACE_FIELD } else { FIND_FIELD };
            ctx.memory_mut(|m| m.request_focus(egui::Id::unique(field)));
        }

        // Incremental search: jump to the first match as the query changes.
        if self.search.query != self.last_find_query {
            self.last_find_query = self.search.query.clone();
            let reading = self.reading();
            let doc = &mut self.docs[self.active];
            self.search.refresh(doc);
            let from = doc.selection().0;
            if reading {
                if !self.search.query.text.is_empty() {
                    self.md_preview.step(crate::mdview::Step::Here);
                }
            } else if let Some(i) = self.search.next_from(from, true, true) {
                let (a, b) = self.search.matches[i];
                doc.select(a, b);
                self.jumped = Some((doc.id, (a, b)));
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
            remember(&mut self.store.searches, &self.search.query.text);
            self.docs[self.active].search_in = None;
            self.find_open = false;
            self.after_find(&ctx);
        }
    }

    /// The text, the folder panel, the find bar, the search in files.
    fn next_part(&mut self, ctx: &egui::Context) {
        let mut parts = vec![self.editor.id()];
        if self.settings.show_folder && self.tree.is_some() {
            parts.push(tree::focus_id());
        }
        if self.find_open {
            parts.push(egui::Id::unique(FIND_FIELD));
        }
        if self.find_files.is_some() {
            parts.push(egui::Id::unique(app_files::FILES_FIELD));
        }
        let now = ctx.memory(|m| m.focused()).and_then(|f| parts.iter().position(|p| *p == f));
        let now = if self.reading() && ctx.memory(|m| m.focused().is_none()) { Some(0) } else { now };
        let next = now.map_or(0, |i| (i + 1) % parts.len());
        if next == 0 {
            self.leave_field(ctx);
        } else {
            ctx.memory_mut(|m| m.request_focus(parts[next]));
        }
    }

    fn leave_field(&mut self, ctx: &egui::Context) {
        if matches!(self.last, Last::Field { .. }) {
            self.last = Last::Text;
        }
        if self.reading() {
            ctx.memory_mut(|m| if let Some(f) = m.focused() { m.surrender_focus(f) });
        } else {
            self.editor.focus(ctx);
        }
    }

    /// The keyboard goes back to the text, or to the page.
    fn after_find(&mut self, ctx: &egui::Context) {
        self.page_marks = None;
        self.leave_field(ctx);
    }

    fn palette_ui(&mut self, ctx: &egui::Context) {
        let Some((mode, mut query, mut sel)) = self.palette.take() else { return };
        let t = self.theme.clone();
        // Build the item list.
        let mut items: Vec<(String, String, Action)> = Vec::new();
        match mode {
            PaletteMode::Commands => {
                for (i, d) in self.docs.iter().enumerate() {
                    let detail = d.path.as_ref().and_then(|p| p.parent()).map(|p| tree::clean(&p.display().to_string())).unwrap_or_default();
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
            PaletteMode::Tabs => {
                for (i, d) in self.docs.iter().enumerate() {
                    let folder = d.path.as_ref().and_then(|p| p.parent()).map(|p| tree::clean(&p.display().to_string())).unwrap_or_default();
                    let mark = if d.is_dirty() { icon::CIRCLE } else if i == self.active { icon::CARET_RIGHT } else { icon::FILE_TEXT };
                    items.push((format!("{mark}  {}", d.title()), folder, Action::Activate(i)));
                }
            }
            PaletteMode::Headings => {
                for h in &self.outline {
                    items.push((format!("{}{}", "    ".repeat(h.level - 1), tree::clean(&h.text)), format!("{}", h.line + 1), Action::Heading(h.line)));
                }
            }
            PaletteMode::Files => {
                let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
                let (name, place) = app_files::with_line(query.trim());
                let best = self.quick.as_mut().map(|k| k.best(&name.to_lowercase(), root.as_deref())).unwrap_or_default();
                for (shown, p) in best {
                    let (folder, name) = shown.rsplit_once('/').unwrap_or(("", &shown));
                    let action = match place {
                        Some((line, col)) => Action::OpenAt { doc: None, path: Some(p), line, col: col.unwrap_or(1).saturating_sub(1), len: 0 },
                        None => Action::OpenAgain(p),
                    };
                    items.push((format!("{}  {}", icon::FILE_TEXT, tree::clean(name)), tree::clean(folder), action));
                }
            }
            PaletteMode::Goto => {}
        }
        // Files come in the right order already.
        let q = if mode == PaletteMode::Files { String::new() } else { query.to_lowercase() };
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
                            PaletteMode::Tabs => "Go to an open tab…",
                            PaletteMode::Headings => "Go to a heading…",
                            PaletteMode::Files => "Type part of a file name (name:12 for a line)…",
                            PaletteMode::Language => "Select a language…",
                            PaletteMode::Goto => "Line number (or line:column)…",
                        };
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut query)
                                .id(egui::Id::unique(PALETTE_FIELD))
                                .hint_text(hint)
                                .desired_width(width)
                                .font(FontId::proportional(15.0))
                                .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 8)).fill(mix(t.card, t.text, 0.05)).corner_radius(CornerRadius::same(8))),
                        );
                        r.request_focus();
                        let typed = r.changed();
                        if typed {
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
                        let most = (ctx.content_rect().bottom() - ui.cursor().top() - 12.0).clamp(62.0, 360.0);
                        egui::ScrollArea::vertical().max_height(most).auto_shrink([false, true]).show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            for (row, &(_, idx)) in scored.iter().enumerate() {
                                let (label, detail, _) = &items[idx];
                                let selected = row == sel;
                                let there = egui::Rect::from_min_size(ui.cursor().min, vec2(width, 30.0));
                                if !ui.is_rect_visible(there) && row != sel {
                                    ui.add_space(31.0);
                                    continue;
                                }
                                let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
                                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, selected, crate::mdview::plain(label)));
                                if selected || resp.hovered() {
                                    ui.painter().rect_filled(rect, CornerRadius::same(7), if selected { mix(t.card, t.accent, 0.18) } else { t.hover });
                                }
                                if selected && (up || down || typed) {
                                    ui.scroll_to_rect(rect, None);
                                }
                                let name = ui.painter().text(pos2(rect.left() + 10.0, rect.center().y), Align2::LEFT_CENTER, label, FontId::proportional(13.5), t.text);
                                if !detail.is_empty() {
                                    // Not over the name, in a narrow window.
                                    let clip = rect.with_min_x((name.right() + 8.0).min(rect.right()));
                                    ui.painter().with_clip_rect(clip).text(pos2(rect.right() - 10.0, rect.center().y), Align2::RIGHT_CENTER, detail, FontId::proportional(12.0), t.text_faint);
                                }
                                if resp.clicked() {
                                    chosen = Some(idx);
                                }
                            }
                            if scored.is_empty() {
                                let busy = mode == PaletteMode::Files && self.quick.as_ref().is_some_and(Quick::waiting);
                                ui.label(RichText::new(if busy { "Looking for files…" } else { "No matches" }).color(t.text_dim));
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
            self.quick = None;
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
                ui.set_width(380.0f32.min(ctx.content_rect().width() - 60.0));
                scrolled(ui, 60.0, |ui| {
                    ui.label(RichText::new(format!("Save changes to “{title}”?")).size(16.0).color(t.text).strong());
                    ui.add_space(4.0);
                    ui.label(RichText::new("Your changes will be lost if you don't save them.").color(t.text_dim));
                    ui.add_space(16.0);
                    let save = egui::Button::new(RichText::new("Save").color(t.on_accent)).fill(t.accent);
                    let mut add = |ui: &mut Ui, b: egui::Button, k: i32| {
                        if ui.add(b).clicked() {
                            choice = Some(k);
                        }
                    };
                    if ui.available_width() < 330.0 {
                        ui.horizontal_wrapped(|ui| {
                            add(ui, save, 0);
                            add(ui, egui::Button::new("Don't Save"), 1);
                            add(ui, egui::Button::new("Cancel"), 2);
                        });
                    } else {
                        ui.horizontal(|ui| {
                            add(ui, egui::Button::new("Don't Save"), 1);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                add(ui, save, 0);
                                add(ui, egui::Button::new("Cancel"), 2);
                            });
                        });
                    }
                });
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    choice = Some(2);
                }
                // Enter saves, unless another button was chosen with Tab.
                if choice.is_none() && ui.memory(|m| m.focused().is_none_or(|f| f == self.editor.id())) && ui.input(|i| i.key_pressed(Key::Enter)) {
                    choice = Some(0);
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
                self.stop_closing();
            }
            _ => {}
        }
    }

    /// A question about replacing this file comes right after a yes to one.
    fn asked_again(&mut self, i: usize) {
        let id = self.docs[i].id;
        self.docs[i].asked_twice = self.asks.iter().any(|a| matches!(a, Ask::Overwrite { doc, .. } if *doc == id));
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
                    if self.index_of(*doc).is_some_and(|i| self.docs[i].asked_twice) {
                        "Another program changed this file after you opened it. It did so once more while you were asked, so nothing was saved yet. Saving now replaces whatever is in the file by then."
                    } else {
                        "Another program changed this file after you opened it. Saving replaces that version with yours."
                    }
                    .into(),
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
                ("Open this link?".into(), format!("{}{note}", tree::clean(target)), b)
            }
            Ask::Trust { folder, tool, .. } => (
                format!("Trust this folder to run {tool}?"),
                format!(
                    "{}\n\n{tool} can run programs and scripts that come with this folder. Only trust it if you trust where the files came from.",
                    tree::clean(&folder.display().to_string())
                ),
                vec!["Use Built-in", "Trust Folder"],
            ),
            Ask::ReplaceFiles { files, count } => (
                format!("Replace {count} match{} in {files} file{}?", if *count == 1 { "" } else { "es" }, if *files == 1 { "" } else { "s" }),
                "Files that are open are changed in their tabs and not saved yet. All others are changed on disk; you can take that back in the search panel until you replace again or close Shirusu.".into(),
                vec!["Replace"],
            ),
            Ask::CloseWork => (
                "Close while files are being changed?".into(),
                "Some files would be changed and others not, and that could not be taken back. Cancel lets the work go on and keeps the window open.".into(),
                vec!["Close Anyway"],
            ),
            Ask::Trash { path } => (
                format!("Move “{}” to the trash?", tree::clean(&path.file_name().unwrap_or_default().to_string_lossy())),
                if path.is_dir() { "The folder and everything in it go to the trash, where you can still get them back.".into() } else { "You can still get it back from there.".into() },
                vec!["Move to Trash"],
            ),
            Ask::Admin { real, broken, .. } => (
                "Save as administrator?".into(),
                format!(
                    "This replaces the file\n\n{}\n\nThe desktop asks for the password next. It only shows the beginning of a command (/bin/sh), not this name.{}",
                    tree::clean(&real.display().to_string()),
                    if *broken { "\n\nSome bytes of the file could not be read as text. Saving replaces them with �." } else { "" }
                ),
                vec!["Continue"],
            ),
            Ask::Utf8 { doc, why, .. } => {
                let Some(n) = name(*doc) else {
                    self.asks.remove(0);
                    return;
                };
                (format!("“{n}” was not saved"), why.replace(" Convert it to UTF-8 first (Encoding menu).", "\n\nUTF-8 can store all characters."), vec!["Save as UTF-8"])
            }
        };
        let t = self.theme.clone();
        let mut choice = None;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("ask"))
            .frame(Frame::NONE.fill(t.card).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(20)).stroke(Stroke::new(1.0, t.border)))
            .show(ctx, |ui| {
                ui.set_width(440.0f32.min(ctx.content_rect().width() - 60.0));
                scrolled(ui, 60.0, |ui| {
                    ui.label(RichText::new(title).size(16.0).color(t.text).strong());
                    ui.add_space(4.0);
                    let shown: String = text.chars().take(1500).collect();
                    ui.add(egui::Label::new(RichText::new(shown).color(t.text_dim)).wrap());
                    ui.add_space(16.0);
                    let narrow = ui.available_width() < 400.0;
                    let layout = if narrow { Layout::left_to_right(Align::Center).with_main_wrap(true) } else { Layout::right_to_left(Align::Center) };
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 28.0), layout, |ui| {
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
            if ask == Ask::CloseWork {
                // It stays open, also when all are done.
                self.close_work = None;
            }
            if let Ask::Utf8 { doc, .. } = ask
                && let Some(i) = self.index_of(doc)
            {
                self.docs[i].agreed = None;
            }
            self.stop_closing();
            return;
        }
        match (ask, choice.unwrap_or_default()) {
            (Ask::Overwrite { doc, path, then_close, utf8 }, c) => {
                let Some(i) = self.index_of(doc) else { return };
                if c == "Save As…" {
                    self.start_save_as(ctx, i, then_close);
                } else {
                    self.docs[i].agreed = self.docs[i].asking;
                    // Asked twice at most: a file may change all the time.
                    let twice = self.docs[i].asked_twice;
                    let ok = self.write_as(i, &path, then_close, twice, utf8);
                    self.asked_again(i);
                    // The answer counts once, also over the question that may follow.
                    if !self.asks.iter().any(|a| matches!(a, Ask::Utf8 { doc: d, .. } if *d == doc)) {
                        self.docs[i].agreed = None;
                    }
                    self.after_save(ok, then_close);
                    if ok && then_close {
                        self.close_now(i);
                    }
                }
            }
            (Ask::Reload { doc }, _) => self.actions.push(Action::ReloadDiscard(doc)),
            (Ask::Open { folder: Some(f), .. }, "Show Folder") => open_externally(&f),
            (Ask::Open { target, .. }, _) => open_externally(&target),
            (Ask::CloseWork, _) => {
                self.close_work = Some(true);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            (Ask::Trash { path }, _) => self.trash(&path),
            (Ask::ReplaceFiles { .. }, _) => self.replace_in_files(),
            (Ask::Admin { doc, real, .. }, _) => self.save_as_admin(doc, &real),
            (Ask::Utf8 { doc, path, overwrite, .. }, _) => {
                let Some(i) = self.index_of(doc) else { return };
                // After another question: only then something is agreed to.
                let second = self.docs[i].agreed.is_some();
                self.write_as(i, &path, false, overwrite, true);
                if second {
                    self.asked_again(i);
                }
                self.docs[i].agreed = None;
            }
            (Ask::Trust { doc, folder, .. }, c) => {
                let builtin = c == "Use Built-in";
                if !builtin {
                    self.settings.trusted_folders.push(folder);
                    self.save_settings();
                }
                // Another file may have come to the front.
                let Some(i) = self.index_of(doc) else { return };
                self.active = i;
                self.search.invalidate();
                self.beautify(ctx, builtin);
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
                        ui.set_max_width(420.0f32.min(ctx.content_rect().width() - 60.0));
                        let mut shown: String = msg.chars().take(400).collect();
                        if shown.len() < msg.len() {
                            shown.push('…');
                        }
                        ui.label(RichText::new(shown).color(if *err { t.error } else { t.text }));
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

/// What is selected, at each cursor.
fn selections(d: &Document) -> Vec<(usize, usize)> {
    d.carets().0.iter().filter(|c| c.anchor != c.cursor).map(|c| c.range()).collect()
}

/// The colours to use: chosen in the settings, or those of the desktop.
fn colors(s: &Settings, desktop: &Option<Palette>, ctx: &egui::Context) -> Palette {
    match s.colors.as_str() {
        "light" => Palette::light(),
        "dark" => Palette::default(),
        _ => desktop.clone().unwrap_or_else(|| if ctx.input(|i| i.raw.system_theme) == Some(egui::Theme::Light) { Palette::light() } else { Palette::default() }),
    }
}

/// Whether these keys are a shortcut. Only on signs and digits may Shift be
/// extra: some keyboards need it to type them.
fn same_keys(sc: &KeyboardShortcut, key: Key, mut m: Modifiers) -> bool {
    let loose = matches!(sc.logical_key, Key::Slash | Key::Equals | Key::Plus | Key::Minus | Key::Num0);
    m.shift &= !loose || sc.modifiers.shift;
    key == sc.logical_key && m.matches_exact(sc.modifiers)
}

/// Like egui's `consume_shortcut`, but Ctrl+Shift+B is not Ctrl+B.
fn consume_exact(i: &mut egui::InputState, sc: &KeyboardShortcut) -> bool {
    let mut hit = false;
    i.events.retain(|e| {
        let egui::Event::Key { key, modifiers, pressed: true, .. } = e else { return true };
        let same = same_keys(sc, *key, *modifiers);
        hit |= same;
        !same
    });
    hit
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
    tall_menu(ui, "Character Sets", |ui| {
        for (group, names) in fileio::CHARSET_GROUPS {
            tall_menu(ui, *group, |ui| {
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
        tall_menu(ui, "Reopen with Encoding", |ui| {
            for (label, enc) in [("UTF-8", UTF_8), ("UTF-16 LE", UTF_16LE), ("UTF-16 BE", UTF_16BE)] {
                if ui.button(label).clicked() {
                    actions.push(Action::ReopenWithEncoding(enc));
                }
            }
            for (group, names) in fileio::CHARSET_GROUPS {
                tall_menu(ui, *group, |ui| {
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
        tall_menu(ui, c.to_string(), |ui| {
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

/// Where marked text is handed over to other programs.
trait MarkedText {
    fn give(&self, text: String);
}

impl MarkedText for smithay_clipboard::Clipboard {
    fn give(&self, text: String) {
        self.store_primary(text);
    }
}

/// The clipboard of marked text. Only Wayland has it here.
fn marked_text(cc: &eframe::CreationContext<'_>) -> Option<Box<dyn MarkedText>> {
    use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
    match cc.display_handle().ok()?.as_raw() {
        // SAFETY: the connection of our own window; `on_exit` drops this before it closes.
        RawDisplayHandle::Wayland(d) => Some(Box::new(unsafe { smithay_clipboard::Clipboard::new(d.display.as_ptr()) })),
        _ => None,
    }
}

/// Put a search at the front of the list of earlier ones.
fn remember(list: &mut Vec<String>, text: &str) {
    if text.is_empty() || text.len() > 500 {
        return;
    }
    list.retain(|s| s != text);
    list.insert(0, text.to_string());
    list.truncate(50);
}

/// What tells tabs with the same name apart: the first folder, from the file
/// upwards, that is not the same. Empty for the others.
fn tab_hints(docs: &[Document]) -> Vec<String> {
    let mut same: std::collections::HashMap<&std::ffi::OsStr, Vec<usize>> = Default::default();
    for (i, d) in docs.iter().enumerate() {
        if let Some(n) = d.path.as_deref().and_then(|p| p.file_name()) {
            same.entry(n).or_default().push(i);
        }
    }
    let mut out = vec![String::new(); docs.len()];
    for list in same.into_values().filter(|l| l.len() > 1).map(|l| l.into_iter().take(200).collect::<Vec<_>>()) {
        let up = |i: usize| -> Vec<String> { docs[i].path.as_deref().and_then(|p| p.parent()).into_iter().flat_map(|p| p.components().rev()).map(|c| c.as_os_str().to_string_lossy().into_owned()).collect() };
        let all: Vec<Vec<String>> = list.iter().map(|&i| up(i)).collect();
        for (k, &i) in list.iter().enumerate() {
            // So many folders are needed to tell it from every other one.
            let need = all.iter().enumerate().filter(|(j, _)| *j != k).map(|(_, o)| all[k].iter().zip(o).take_while(|(a, b)| a == b).count()).max().unwrap_or(0);
            let Some(dir) = all[k].get(need).or(all[k].last()) else { continue };
            out[i] = tree::clean(&if need == 0 { dir.clone() } else { format!("{dir}/…") });
        }
    }
    out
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

const FIND_FIELD: &str = "find-field";
const REPLACE_FIELD: &str = "replace-field";
const PALETTE_FIELD: &str = "palette-field";

/// Give the keyboard to the find field at once, with all its text selected:
/// what is typed in the next frame belongs there.
fn focus_find(ctx: &egui::Context, text: &str) {
    use egui::text::{CCursor, CCursorRange};
    let id = egui::Id::unique(FIND_FIELD);
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(text.chars().count()))));
    st.store(ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
}

/// Takes note of the words marked in labels of egui, in banners and dialogs.
struct Settled(std::sync::Arc<std::sync::Mutex<Option<String>>>);

impl egui::Plugin for Settled {
    fn debug_name(&self) -> &'static str {
        "Settled"
    }
    fn output_hook(&mut self, _: &egui::Context, o: &mut egui::FullOutput) {
        for c in &o.platform_output.commands {
            if let egui::OutputCommand::TextSelectionSettled(t) = c {
                *self.0.lock().unwrap() = Some(t.clone());
            }
        }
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
        // Keys are for the open menu, not for the text behind it.
        let menu = egui::Popup::is_any_open(&ctx);
        if menu && self.editor_has_focus(&ctx) {
            ctx.memory_mut(|m| m.surrender_focus(self.editor.id()));
        }
        self.pre_frame(&ctx);
        self.settle_looks(&ctx);
        let t = self.theme.clone();

        // The size of menus, tabs and dialogs. The text has a size of its own.
        let ui_scale = (self.settings.ui_font_size / 13.5).clamp(0.6, 3.0);
        let ui_scale = if ui_scale.is_finite() { ui_scale } else { 1.0 };
        if (ctx.zoom_factor() - ui_scale).abs() > 0.001 {
            ctx.set_zoom_factor(ui_scale);
        }
        let mut cfg = self.doc_config();
        cfg.font_size /= ui_scale;

        egui::Panel::top("menubar")
            .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin { left: 6, right: 8, top: 4, bottom: 0 }))
            .show(ui, |ui| self.menu_bar(ui));
        // In a very low window the search in files needs all the room.
        let low = self.find_files.is_some() && ctx.content_rect().height() < 330.0;
        if self.settings.show_toolbar && !low {
            egui::Panel::top("toolbar")
                .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin { left: 8, right: 8, top: 2, bottom: 2 }))
                .exact_size(36.0)
                .show(ui, |ui| self.toolbar(ui));
        }
        if self.settings.show_status_bar && !low {
            egui::Panel::bottom("status")
                .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin::symmetric(8, 0)).stroke(Stroke::NONE))
                .exact_size(26.0)
                .show(ui, |ui| self.status_bar(ui));
        }
        if self.settings.show_folder && self.tree.is_some() {
            let events = egui::Panel::left("folder")
                .frame(tree::frame(&t))
                .resizable(true)
                .default_size(230.0)
                .size_range(140.0..=(ui.available_width() * 0.6).max(140.0))
                .show(ui, |ui| {
                    let keys = self.palette.is_none() && !self.asking() && !egui::Popup::is_any_open(&ctx);
                    let look = tree::Look { active: self.docs[self.active].path.as_deref(), hide_ignored: self.settings.hide_ignored, follow: self.settings.follow_file, keys };
                    self.tree.as_mut().map(|tree| tree.show(ui, &t, look)).unwrap_or_default()
                })
                .inner;
            self.folder_events(events);
        }
        egui::Panel::top("tabs")
            .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin { left: 6, right: 6, top: 0, bottom: 0 }))
            .exact_size(38.0)
            .show(ui, |ui| self.tab_bar(ui));
        if self.find_files.is_some() {
            egui::Panel::bottom("find-files")
                .frame(Frame::NONE.fill(t.chrome).inner_margin(Margin { left: 10, right: 8, top: 6, bottom: 4 }))
                .resizable(true)
                .default_size(230.0)
                .size_range((if ui.available_width() < 520.0 { 120.0 } else { 80.0 })..=(ui.available_height() * 0.8).max(120.0).min(ui.available_height()))
                .show(ui, |ui| {
                    if low {
                        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.find_files_ui(ui));
                    } else {
                        self.find_files_ui(ui);
                    }
                });
        }
        egui::CentralPanel::default().frame(Frame::NONE.fill(t.editor_bg)).show(ui, |ui| {
            self.banners(ui);
            if self.find_open {
                let d = &self.docs[self.active];
                self.search.refresh(d);
            }
            self.editor.recording = self.recording.is_some();
            if self.other.is_some() {
                self.show_panes(ui);
            } else {
                self.show_doc(ui, &cfg);
            }
            self.editor.recording = false;
            for s in std::mem::take(&mut self.editor.recorded) {
                if let Some(r) = &mut self.recording {
                    macros::record(r, s);
                }
            }
        });

        self.palette_ui(&ctx);
        self.confirm_close_ui(&ctx);
        self.ask_ui(&ctx);
        self.name_ui(&ctx);
        self.settings_ui(&ctx);
        self.toast_ui(&ctx);
        // Chosen with the keyboard: only a click closes menus by itself.
        if !self.actions.is_empty() && menu && ctx.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)) {
            egui::Popup::close_all(&ctx);
        }
        self.process_actions(&ctx);
        // A save or "Don't Save" makes the last backup wrong: replace it now.
        if self.store.has_outdated(&self.docs) && (!self.backup_failed || self.last_backup.elapsed() > Duration::from_secs(7)) {
            self.save_session();
        }
        // Keyboard focus goes back to the text whenever nothing else holds it
        // (after a dialog closes, a file opens, a menu is dismissed...).
        // The reading view has no text field: asking for one never ends.
        if !self.reading() && self.palette.is_none() && !self.asking() && !egui::Popup::is_any_open(&ctx) && ctx.memory(|m| m.focused().is_none()) {
            self.editor.focus(&ctx);
            ctx.request_repaint();
        }
        self.settle_keyboard(&ctx);
        self.update_title(&ctx);
        if debug {
            eprintln!("  ui took {:?}", frame_start.elapsed());
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // It uses the connection of the window, which is closed next.
        self.marked = None;
        self.save_session();
        self.save_settings();
        // A program that waits must not go on as if this was saved.
        for (w, ids) in std::mem::take(&mut self.waiting) {
            // Text that was only piped in, or a new file nothing was written in, is no work.
            if self.docs.iter().any(|d| ids.contains(&d.id) && d.path.is_some() && Self::has_unsaved(d) && !(d.disk_stamp.is_none() && d.len_chars() == 0)) {
                w.failed();
            }
        }
    }
}

/// Where the char position `p` of `old` is in `new`, which differs only in its
/// white space (`None` if it does not).
fn same_place(old: &str, p: usize, new: &str) -> Option<usize> {
    let solid = |c: &char| !c.is_whitespace();
    if !old.chars().filter(solid).eq(new.chars().filter(solid)) {
        return None;
    }
    let before: Vec<char> = old.chars().take(p).collect();
    let n = before.iter().filter(|c| solid(c)).count();
    // Lines and columns between the last solid char and the cursor.
    let gap = &before[before.iter().rposition(|c| solid(&c)).map_or(0, |i| i + 1)..];
    let lines = gap.iter().filter(|c| **c == '\n').count();
    let cols = gap.iter().rev().take_while(|c| **c != '\n').count();
    let new: Vec<char> = new.chars().collect();
    let mut at = if n == 0 { 0 } else { new.iter().enumerate().filter(|(_, c)| solid(c)).nth(n - 1)?.0 + 1 };
    let end = at + new[at..].iter().take_while(|c| !solid(c)).count();
    if !gap.is_empty() && old.chars().nth(p).is_some_and(|c| solid(&c)) {
        // Right in front of a word.
        return Some(end);
    }
    for _ in 0..lines {
        match new[at..end].iter().position(|c| *c == '\n') {
            Some(i) => at += i + 1,
            None => return Some(end),
        }
    }
    let line_end = at + new[at..end].iter().take_while(|c| **c != '\n').count();
    Some((at + cols).min(line_end))
}

#[cfg(test)]
pub(crate) mod ui_tests {
    //! Drive the real window headlessly: keystrokes, menus, dialogs.
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    pub(crate) fn isolated_env() -> PathBuf {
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

    pub(crate) fn harness(files: Vec<PathBuf>) -> Harness<'static, App> {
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

    pub(crate) fn text(h: &Harness<'_, App>) -> String {
        h.state().doc().rope.to_string()
    }

    pub(crate) fn type_str(h: &mut Harness<'_, App>, s: &str) {
        h.event(egui::Event::Text(s.into()));
        h.run_steps(2);
    }

    pub(crate) fn press(h: &mut Harness<'_, App>, m: Modifiers, k: Key) {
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

        // ---- a folder in the side panel
        let proj = dir.join("proj");
        std::fs::create_dir_all(proj.join("src/deep")).unwrap();
        std::fs::write(proj.join("Containerfile"), "FROM alpine\n").unwrap();
        std::fs::write(proj.join("src/inner.txt"), "inner\n").unwrap();
        let settle = |h: &mut Harness<'static, App>| {
            for _ in 0..10 {
                std::thread::sleep(Duration::from_millis(15));
                h.run_steps(2);
            }
        };
        let tabs = h.state().docs.len();
        h.state_mut().open_paths(vec![proj.join("src/..")]);
        settle(&mut h);
        assert_eq!(h.state().tree.as_ref().unwrap().root(), proj.canonicalize().unwrap());
        assert_eq!(h.state().docs.len(), tabs, "a folder is not a tab");
        let root = h.state().tree.as_ref().unwrap().root().to_path_buf();
        assert!(h.query_by_label("inner.txt").is_none());
        h.get_by_label("src").click();
        settle(&mut h);
        h.get_by_label("inner.txt").click();
        settle(&mut h);
        assert_eq!(h.state().doc().path.as_deref(), Some(root.join("src/inner.txt").as_path()));
        // Typing goes to the text, not the panel.
        type_str(&mut h, "Z");
        assert_eq!(text(&h), "Zinner\n");
        press(&mut h, Modifiers::COMMAND, Key::S);
        // New files show up; a deleted one is not created again by a click.
        std::fs::write(proj.join("late.txt"), "").unwrap();
        h.get_by_label("Refresh folder").click();
        settle(&mut h);
        std::fs::remove_file(proj.join("late.txt")).unwrap();
        let tabs = h.state().docs.len();
        h.get_by_label("late.txt").click();
        settle(&mut h);
        assert_eq!(h.state().docs.len(), tabs);
        assert!(!proj.join("late.txt").exists() && h.query_by_label("late.txt").is_none());
        press(&mut h, Modifiers::COMMAND, Key::B);
        h.run_steps(3);
        assert!(h.query_by_label("Containerfile").is_none());
        press(&mut h, Modifiers::COMMAND, Key::B);
        h.run_steps(3);
        assert!(h.query_by_label("Containerfile").is_some());

        // ---- unsaved untitled work survives a restart (session backup)
        press(&mut h, Modifiers::COMMAND, Key::N);
        type_str(&mut h, "unsaved note");
        h.state_mut().save_session();
        drop(h);
        let mut h2 = harness(vec![]);
        assert_eq!(h2.state().tree.as_ref().map(|t| t.root()), Some(root.as_path()), "the folder comes back");
        h2.state_mut().run(&egui::Context::default(), Cmd::CloseDir);
        h2.run_steps(2);
        assert!(h2.state().tree.is_none() && h2.query_by_label("Containerfile").is_none());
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
        if let Some(dir) = std::env::var_os("SHIRUSU_DIR").map(PathBuf::from) {
            h.state_mut().open_paths(vec![dir.clone(), dir.join("Containerfile")]);
            for _ in 0..10 {
                h.run_steps(2);
                std::thread::sleep(Duration::from_millis(20));
            }
            h.get_by_label("src").click();
            std::thread::sleep(Duration::from_millis(100));
            h.run_steps(5);
            shot(&mut h, "9-folder");
            h.state_mut().docs.pop();
            h.state_mut().active = 0;
            h.state_mut().set_folder(None);
        }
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
                ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| view.show(ui, &doc, &theme, 14.0, false, false)).textures_delta.clear();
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
                let out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| view.show(ui, &doc, &theme, 14.0, false, false));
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

/// As high as what is in it, and it scrolls if the window (less `edge`) is not
/// that high. Without the lowest height, it would keep that of what was in it before.
fn scrolled<R>(ui: &mut Ui, edge: f32, f: impl FnOnce(&mut Ui) -> R) -> R {
    let most = ui.ctx().content_rect().height() - edge;
    egui::ScrollArea::vertical().max_height(most).min_scrolled_height(most).show(ui, f).inner
}

/// What is in a menu: it scrolls if the window is not high enough.
fn tall<R>(ui: &mut Ui, f: impl FnOnce(&mut Ui) -> R) -> R {
    scrolled(ui, 28.0, |ui| {
        let r = f(ui);
        in_sight(ui);
        r
    })
}

/// Scroll to what has got the keyboard.
fn in_sight(ui: &mut Ui) {
    if let Some(q) = ui.ctx().memory(|m| m.focused()).and_then(|f| ui.ctx().read_response(f)).filter(|q| q.layer_id == ui.layer_id()) {
        let key = egui::Id::unique("menu-focus");
        if ui.data(|d| d.get_temp::<egui::Id>(key)) != Some(q.id) {
            ui.data_mut(|d| d.insert_temp(key, q.id));
            ui.scroll_to_rect(q.rect, None);
        }
    }
}

fn tall_menu<'a, R>(ui: &mut Ui, name: impl egui::IntoAtoms<'a>, f: impl FnOnce(&mut Ui) -> R) -> egui::InnerResponse<Option<R>> {
    ui.menu_button(name, |ui| tall(ui, f))
}

/// Tell screen readers what a button does that only shows a sign.
fn named(r: egui::Response, tip: &str) -> egui::Response {
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tip));
    r.on_hover_text(tip)
}

/// Where the keyboard is, on buttons that paint themselves.
fn focus_ring(ui: &Ui, r: &egui::Response, rect: egui::Rect, t: &Theme) {
    if r.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), CornerRadius::same(7), Stroke::new(1.5, t.accent), egui::StrokeKind::Inside);
    }
}

fn menu_item(ui: &mut Ui, cmd: Cmd, enabled: bool, push: impl FnOnce(Action)) -> egui::Response {
    let mut b = egui::Button::new(cmd.label());
    if let Some(sc) = cmd.shortcuts().first() {
        b = b.shortcut_text(ui.ctx().format_shortcut(sc));
    }
    let r = ui.add_enabled(enabled, b);
    if r.clicked() {
        push(Action::Cmd(cmd));
    }
    r
}

/// The three ways to look at a Markdown file, for the menus of the right button.
fn markdown_menu(ui: &mut Ui, d: &Document, push: impl FnOnce(Action)) {
    let now = if d.md_reading { 1 } else if d.md_split { 2 } else { 0 };
    let mut chosen = None;
    for (n, icon, name) in [(0, icon::CODE_SIMPLE, "Plain Text"), (1, icon::BOOK_OPEN_TEXT, "Reading View"), (2, icon::COLUMNS, "Text and Reading View Side by Side")] {
        if ui.add(egui::Button::new(format!("{icon}  {name}")).selected(n == now)).clicked() && n != now {
            chosen = Some(n);
        }
    }
    match chosen {
        Some(2) => push(Action::Cmd(Cmd::MarkdownSplit)),
        Some(n) => push(Action::SetReading(n == 1)),
        None => {}
    }
}

/// The Markdown view switch at the right of the toolbar:
/// "Markdown view  [ Plain text | Reading view ]". Returns a new state when clicked.
fn markdown_toggle(ui: &mut Ui, t: &Theme, reading: bool, ctx: &egui::Context, bar: f32) -> Option<bool> {
    let font = FontId::proportional(12.5);
    let size = markdown_toggle_size(ui, t, bar);
    let names = |icon: &str, name: &str| if size == 0 { icon.to_string() } else { format!("{icon}  {name}") };
    let segs = [
        (false, names(icon::CODE_SIMPLE, "Plain text"), "Plain text: the raw Markdown, editable."),
        (true, names(icon::BOOK_OPEN_TEXT, "Reading view"), "Reading view: the note formatted like Obsidian shows it (headings, lists, tables, images, links). Click links to follow them."),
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
    let shortcut = Cmd::MarkdownReading.shortcuts().first().map(|s| ctx.format_shortcut(s)).unwrap_or_default();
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
        let name = if *value { "Reading view" } else { "Plain text" };
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, active, name));
        let resp = resp.on_hover_text(format!("{tip}\nSwitch with {shortcut}"));
        if resp.clicked() && !active {
            clicked = Some(*value);
        }
    }
    if size == 2 {
        ui.add_space(6.0);
        ui.label(RichText::new(format!("{}  Markdown view", icon::MARKDOWN_LOGO)).size(12.5).color(t.text_dim));
    }
    clicked
}

/// How much of the switch fits beside the first icons: 0 only its icons,
/// 1 with names, 2 with a label in front.
fn markdown_toggle_size(ui: &Ui, t: &Theme, bar: f32) -> u8 {
    let w = |s: &str| ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(12.5), t.text).size().x;
    let names = w("Plain textReading view") + 100.0;
    if bar > names + w("Markdown view") + 40.0 + 720.0 {
        2
    } else if bar > names + 200.0 {
        1
    } else {
        0
    }
}

fn markdown_toggle_width(ui: &Ui, t: &Theme, bar: f32) -> f32 {
    let w = |s: &str| ui.painter().layout_no_wrap(s.to_string(), FontId::proportional(12.5), t.text).size().x;
    match markdown_toggle_size(ui, t, bar) {
        0 => 90.0,
        1 => w("Plain textReading view") + 100.0,
        _ => w("Plain textReading viewMarkdown view") + 145.0,
    }
}

#[cfg(test)]
#[path = "regress.rs"]
mod regress;

#[cfg(test)]
#[path = "regress2.rs"]
mod regress2;

#[cfg(test)]
#[path = "regress3.rs"]
mod regress3;

#[cfg(test)]
#[path = "regress4.rs"]
mod regress4;

#[cfg(test)]
#[path = "regress5.rs"]
mod regress5;

#[cfg(test)]
#[path = "regress6.rs"]
mod regress6;

#[cfg(test)]
#[path = "regress7.rs"]
mod regress7;

#[cfg(test)]
#[path = "regress8.rs"]
mod regress8;

#[cfg(test)]
#[path = "regress9.rs"]
mod regress9;

#[cfg(test)]
#[path = "regress10a.rs"]
mod regress10a;

#[cfg(test)]
#[path = "regress10b.rs"]
mod regress10b;

#[cfg(test)]
#[path = "regress10c.rs"]
mod regress10c;

#[cfg(test)]
#[path = "regress11b.rs"]
mod regress11b;

#[cfg(test)]
#[path = "regress11a.rs"]
mod regress11a;

#[cfg(test)]
#[path = "regress13b.rs"]
#[allow(dead_code)]
mod regress13b;

#[cfg(test)]
#[path = "regress17a.rs"]
#[allow(dead_code)]
mod regress17a;

#[cfg(test)]
#[path = "regress17b.rs"]
#[allow(dead_code)]
mod regress17b;

#[cfg(test)]
#[path = "regress16a.rs"]
#[allow(dead_code)]
mod regress16a;

#[cfg(test)]
#[path = "regress16b.rs"]
#[allow(dead_code)]
mod regress16b;

#[cfg(test)]
#[path = "regress16c.rs"]
#[allow(dead_code)]
mod regress16c;

#[cfg(test)]
#[path = "regress15a.rs"]
#[allow(dead_code)]
mod regress15a;

#[cfg(test)]
#[path = "regress14a.rs"]
#[allow(dead_code)]
mod regress14a;

#[cfg(test)]
#[path = "regress14b.rs"]
#[allow(dead_code)]
mod regress14b;

#[cfg(test)]
#[path = "regress15b.rs"]
#[allow(dead_code)]
mod regress15b;

#[cfg(test)]
#[path = "regress15c.rs"]
#[allow(dead_code)]
mod regress15c;

#[cfg(test)]
#[path = "regress14c.rs"]
#[allow(dead_code)]
mod regress14c;

#[cfg(test)]
#[path = "regress13c.rs"]
#[allow(dead_code)]
mod regress13c;

#[cfg(test)]
#[path = "regress13a.rs"]
#[allow(dead_code)]
mod regress13a;

#[cfg(test)]
#[path = "regress12c.rs"]
#[allow(dead_code)]
mod regress12c;

#[cfg(test)]
#[path = "regress12b.rs"]
#[allow(dead_code)]
mod regress12b;

#[cfg(test)]
#[path = "regress12a.rs"]
#[allow(dead_code)]
mod regress12a;

#[cfg(test)]
#[path = "regress11c.rs"]
#[allow(dead_code)]
mod regress11c;

#[cfg(test)]
#[path = "feat_md.rs"]
mod feat_md;

#[cfg(test)]
#[path = "feat_files.rs"]
mod feat_files;

#[cfg(test)]
#[path = "feat_edit.rs"]
mod feat_edit;

#[cfg(test)]
#[path = "feat_lines.rs"]
mod feat_lines;

#[cfg(test)]
#[path = "feat_many.rs"]
mod feat_many;

#[cfg(test)]
#[path = "feat_looks.rs"]
mod feat_looks;

#[cfg(test)]
#[path = "feat_cli.rs"]
mod feat_cli;
