//! A document: its text, file metadata, cursor and undo history.

use crate::fileio::{self, Eol};
use crate::highlight::DocHighlight;
use encoding_rs::{Encoding, UTF_8};
use ropey::Rope;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Debug)]
struct Edit {
    pos: usize,
    removed: String,
    inserted: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GroupKind {
    Typing,
    Deleting,
    Other,
    /// Typed at several places at once.
    Many,
}

#[derive(Clone, Debug)]
struct UndoGroup {
    id: u64,
    edits: Vec<Edit>,
    before: (usize, usize),
    after: (usize, usize),
    kind: GroupKind,
    at: Instant,
    /// The other cursors before and after it.
    many: Option<(Vec<Caret>, Vec<Caret>)>,
    /// The bookmarks before and after it.
    marks: Option<(Vec<usize>, Vec<usize>)>,
    /// What the search is limited to, before and after it.
    ranges: (Ranges, Ranges),
}

/// What `take_back` needs.
pub struct Before(Vec<UndoGroup>, Vec<Caret>);

/// `search_in` and `picked`.
type Ranges = [Option<(usize, usize)>; 2];

/// A part of the text that is replaced, one of several from top to bottom.
struct Place {
    start: usize,
    end: usize,
    added: usize,
    /// How far all before it move what follows.
    by: isize,
    shift: crate::marks::Shift,
}

/// One of several cursors, with its selection.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Caret {
    pub anchor: usize,
    pub cursor: usize,
    pub goal: Option<usize>,
}

impl UndoGroup {
    /// The bookmarks are still those it ended with.
    fn goes_on(&self, marks: &Option<Vec<usize>>) -> bool {
        self.marks.as_ref().map(|m| &m.1).filter(|m| !m.is_empty()) == marks.as_ref()
    }
}

/// From this many edits on they are made together.
const MANY: usize = 32;

/// Edits done one after the other, as if all at once: from top to bottom with
/// their places before the first. `None` if they do not go in one direction.
fn at_once<'a>(edits: &[(usize, usize, &'a str)]) -> Option<Vec<(usize, usize, std::borrow::Cow<'a, str>)>> {
    let mut all: Vec<(usize, usize, &'a str)> = Vec::with_capacity(edits.len());
    if edits.windows(2).all(|w| w[1].0 + w[1].1 <= w[0].0) {
        all.extend(edits.iter().rev().map(|&(p, n, t)| (p, p + n, t)));
    } else {
        let (mut by, mut end) = (0isize, 0);
        for &(p, n, t) in edits {
            if p < end {
                return None;
            }
            let added = t.chars().count();
            let a = p.checked_add_signed(-by)?;
            all.push((a, a + n, t));
            by += added as isize - n as isize;
            end = p + added;
        }
    }
    // What is put in right beside another one is one with it.
    let mut out: Vec<(usize, usize, std::borrow::Cow<'a, str>)> = Vec::with_capacity(all.len());
    for (a, b, t) in all {
        match out.last_mut() {
            Some(o) if o.1 == a && (o.0 == o.1 || a == b) => {
                o.1 = b;
                o.2.to_mut().push_str(t);
            }
            _ => out.push((a, b, t.into())),
        }
    }
    Some(out)
}

impl Caret {
    pub fn range(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }
}

/// Where a file is looked at: what each side of a split window has of its own.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub cursor: usize,
    pub anchor: usize,
    pub goal_col: Option<usize>,
    pub scroll_line: usize,
    pub scroll_row: usize,
    pub scroll_x: f32,
    pub scroll_to_cursor: bool,
    pub extra: Vec<Caret>,
    pub marked: Option<(u64, Vec<(usize, usize)>)>,
}

/// More cursors than this would make every key slow.
pub const MOST_CARETS: usize = 5000;

/// Undo steps kept per document.
const MAX_UNDO: usize = 2000;

static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub struct Document {
    pub id: u64,
    pub rope: Rope,
    pub path: Option<PathBuf>,
    pub untitled_name: String,
    pub encoding: &'static Encoding,
    /// The user picked the encoding by hand.
    pub encoding_locked: bool,
    /// Nobody chose it: it is locked only because the guess was another one.
    pub lock_guessed: bool,
    /// The state of the file that a question about replacing it is about, and
    /// the one that may be replaced since the answer.
    pub asking: Option<fileio::Stamp>,
    pub agreed: Option<fileio::Stamp>,
    /// That question came right after a yes to one before it.
    pub asked_twice: bool,
    pub bom: bool,
    pub eol: Eol,
    pub mixed_eol: bool,
    pub decode_errors: bool,
    pub read_only: bool,
    /// The file as we last read or wrote it (`None`: it did not exist).
    pub disk_stamp: Option<fileio::Stamp>,
    /// The file changed or vanished on disk since we last read or wrote it.
    pub disk_changed: Option<DiskChange>,
    /// `sum` of the content on disk that this tab knows: it was read or written
    /// here, or refused.
    pub known: Option<u64>,
    /// The content the question about `disk_changed` is about, and its stamp.
    asked: Option<(u64, Option<fileio::Stamp>)>,
    /// Look at the file as soon as there is a window.
    pub look_soon: bool,
    /// What was marked when it was last in front, for one revision.
    pub marked: Option<(u64, Vec<(usize, usize)>)>,
    /// It changed on disk and could not be read, last tried then.
    pub unread: Option<(String, Instant)>,
    /// Loaded lazily the first time the tab is shown.
    pub pending_load: bool,
    /// Cursor and first line to go to once the file has been read.
    pub wanted: Option<(usize, usize)>,
    /// Go to this line and column then, counted from 0.
    pub wanted_line: Option<(usize, usize)>,
    /// A big file is being read in the background.
    loading: Option<std::sync::mpsc::Receiver<std::io::Result<Read>>>,
    /// New lines at the end of the file are shown as they come.
    pub follow: Option<Follow>,
    /// Line endings came that are not those of the text.
    recount: bool,
    pub load_error: Option<String>,

    /// Bumped on every change (used to invalidate caches).
    pub revision: u64,
    /// The revision that was read from the file last.
    pub loaded_at: u64,
    /// Id of the newest undo step when the file was last saved or loaded.
    saved_top: u64,
    /// Content differs from disk regardless of undo state (e.g. restored backup).
    pub force_dirty: bool,
    next_group: u64,
    undo: Vec<UndoGroup>,
    redo: Vec<UndoGroup>,
    /// Id of the newest undo step dropped from the history.
    dropped: u64,
    /// Edits of the running transaction.
    batch: Option<Vec<Edit>>,
    force_new_group: bool,
    /// A transaction just ended: where the cursor is put next belongs to it.
    settling: bool,
    /// The current key or operation changed something.
    touched: bool,

    /// Cursor and selection anchor, as char indexes.
    pub cursor: usize,
    pub anchor: usize,
    /// Column to aim for when moving up/down.
    pub goal_col: Option<usize>,
    pub overwrite: bool,

    pub scroll_line: usize,
    pub scroll_row: usize,
    pub scroll_x: f32,
    pub scroll_to_cursor: bool,

    pub hl: DocHighlight,
    /// Where long lines wrap and which column is where, kept between frames.
    pub layout: std::cell::RefCell<crate::editor::LayoutCache>,
    /// The user picked the language by hand.
    pub syntax_locked: bool,
    /// How this file is indented, and what the user chose for it.
    pub style: crate::indent::Style,
    pub own_style: crate::indent::Style,
    /// The name `style` was looked up for.
    pub styled: Option<Option<PathBuf>>,
    /// Closing brackets that came along with the opening ones, innermost last.
    pub closers: Vec<usize>,
    /// The user may not write this file.
    pub no_write: bool,
    /// Why the last save did not work.
    pub save_error: Option<String>,
    /// Cursors besides the main one.
    pub extra: Vec<Caret>,
    /// All of them, while something is done at each.
    each: Option<Vec<Caret>>,
    /// The same file on the other side of a split window.
    pub other_view: Option<View>,
    /// Parts that are folded away.
    pub folds: crate::marks::Folds,
    /// Lines, sorted.
    pub bookmarks: Vec<usize>,
    /// The text as last saved, and as it was when the file was opened.
    saved_text: Option<Rope>,
    first_text: Option<Rope>,
    /// Which lines are not saved, and which were changed since opening, for one revision.
    changes: Option<(u64, crate::marks::Changes, crate::marks::Changes)>,
    /// Search only in this range.
    pub search_in: Option<(usize, usize)>,
    /// What was selected when the find bar was opened.
    pub picked: Option<(usize, usize)>,
    /// Whether a line is in a Markdown code block: the state before a line.
    pub fences: std::cell::RefCell<crate::mdwrite::Fences>,
    /// The bookmarks before the edits that become the next undo step.
    marks_was: Option<Vec<usize>>,
    ranges_was: Ranges,
    /// Undoing or redoing: what is put in at the edge of a range is not in it.
    again: bool,
    /// While a macro is played: its first undo step.
    playing: Option<u64>,
    /// Markdown shown formatted (reading view) instead of as text.
    pub md_reading: bool,
    /// Markdown as text and formatted, side by side.
    pub md_split: bool,
    /// Where the text was when it was last left for the reading view.
    pub md_from: Option<(usize, usize)>,
}

/// A file as it was read, and its text.
type Read = (fileio::Loaded, Rope);

/// The end of a log that is being followed.
pub struct Follow {
    /// How much of the file is in the text, and the last bytes of that.
    len: u64,
    tail: Vec<u8>,
    /// The first bytes of a character of which the rest is not there yet.
    held: Vec<u8>,
}

/// Following a log, set aside while a copy of it is saved.
pub struct Paused {
    follow: Follow,
    recount: bool,
    len: usize,
    was: (Eol, bool, bool),
}

/// Files larger than this are read in the background.
pub const BIG: u64 = 12 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskChange {
    Modified,
    Deleted,
}

/// How many bytes at the end may be only a part of a character or line break.
fn unfinished(bytes: &[u8], encoding: &'static Encoding) -> usize {
    let part = |n: &usize| std::str::from_utf8(&bytes[bytes.len() - n..]).is_err_and(|e| e.valid_up_to() == 0 && e.error_len().is_none());
    let half = (1..=3.min(bytes.len())).find(part).filter(|_| encoding == UTF_8);
    half.unwrap_or((bytes.last() == Some(&b'\r')) as usize)
}

impl Document {
    pub fn new_untitled(n: usize) -> Self {
        Self::from_text(String::new(), None, format!("new {n}"))
    }

    pub fn from_text(text: String, path: Option<PathBuf>, untitled_name: String) -> Self {
        Document {
            id: NEXT_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            rope: Rope::from_str(&text),
            path,
            untitled_name,
            encoding: UTF_8,
            encoding_locked: false,
            lock_guessed: false,
            asking: None,
            agreed: None,
            asked_twice: false,
            bom: false,
            eol: if cfg!(windows) { Eol::CrLf } else { Eol::Lf },
            mixed_eol: false,
            decode_errors: false,
            read_only: false,
            disk_stamp: None,
            disk_changed: None,
            known: None,
            asked: None,
            look_soon: false,
            marked: None,
            unread: None,
            pending_load: false,
            wanted: None,
            wanted_line: None,
            loading: None,
            follow: None,
            recount: false,
            load_error: None,
            revision: 0,
            loaded_at: 0,
            saved_top: 0,
            force_dirty: false,
            next_group: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            dropped: 0,
            batch: None,
            force_new_group: false,
            settling: false,
            touched: false,
            cursor: 0,
            anchor: 0,
            goal_col: None,
            overwrite: false,
            scroll_line: 0,
            scroll_row: 0,
            scroll_x: 0.0,
            scroll_to_cursor: false,
            hl: DocHighlight::new(None),
            layout: Default::default(),
            syntax_locked: false,
            style: Default::default(),
            own_style: Default::default(),
            styled: None,
            closers: Vec::new(),
            no_write: false,
            save_error: None,
            extra: Vec::new(),
            each: None,
            other_view: None,
            folds: Default::default(),
            bookmarks: Vec::new(),
            saved_text: None,
            first_text: None,
            changes: Default::default(),
            search_in: None,
            picked: None,
            fences: Default::default(),
            marks_was: None,
            ranges_was: [None; 2],
            again: false,
            playing: None,
            md_reading: false,
            md_split: false,
            md_from: None,
        }
    }

    /// A document for a file, read later (on first display).
    pub fn lazy(path: PathBuf) -> Self {
        let mut d = Self::from_text(String::new(), Some(path), String::new());
        d.pending_load = true;
        d
    }

    pub fn open(path: &Path) -> std::io::Result<Self> {
        let mut d = Self::lazy(path.to_path_buf());
        d.load_now(None)?;
        Ok(d)
    }

    /// Read the file as it is on disk now. An encoding picked by hand stays,
    /// others are detected again: another program may have changed it.
    fn read_disk(&self, forced: Option<&'static Encoding>) -> std::io::Result<fileio::Loaded> {
        let path = self.path.as_ref().expect("reading without a path");
        // One that is chosen now counts, whatever the lock is.
        let guessed = self.lock_guessed && forced.is_none();
        let forced = forced.or(self.encoding_locked.then_some(self.encoding));
        Self::read_as(path, forced, self.used(), guessed)
    }

    /// The encoding it has now, and whether its text is there. From the session
    /// only the name is known.
    fn used(&self) -> Option<(&'static Encoding, bool)> {
        (!self.pending_load || self.wanted.is_some()).then_some((self.encoding, !self.pending_load))
    }

    fn read_as(path: &Path, forced: Option<&'static Encoding>, used: Option<(&'static Encoding, bool)>, guessed: bool) -> std::io::Result<fileio::Loaded> {
        if guessed && forced.is_some() {
            // Converted by another program.
            let l = fileio::load(path, None)?;
            if l.encoding == UTF_8 && !l.decode_errors && !l.text.is_ascii() {
                return Ok(l);
            }
        }
        let mut l = fileio::load(path, forced)?;
        let Some((used, text)) = used.filter(|_| forced.is_none()) else { return Ok(l) };
        // Plain ASCII tells nothing: it stays what it was.
        if l.encoding == UTF_8 && !l.bom && used.is_ascii_compatible() && l.text.is_ascii() {
            l.encoding = used;
            return Ok(l);
        }
        // Between two old one-byte encodings the guess can waver as the text
        // grows. The one in use wins as long as it fits.
        let old = |e: &'static Encoding| e != UTF_8 && e != encoding_rs::UTF_16LE && e != encoding_rs::UTF_16BE;
        // More letters than GBK has are no wavering.
        let more = l.encoding == encoding_rs::GB18030 && used == encoding_rs::GBK;
        if text && l.encoding != used && !more && old(l.encoding) && old(used) {
            let same = fileio::load(path, Some(used))?;
            if !same.decode_errors {
                return Ok(same);
            }
        }
        Ok(l)
    }

    /// What was read is what this tab knows as its file, or what saving it now
    /// would write.
    fn same(&mut self, l: &fileio::Loaded, text: &Rope) -> bool {
        let known = match self.known {
            Some(k) => k == l.sum,
            // Of a session from before there were sums.
            None => l.stamp.is_some() && l.stamp == self.disk_stamp,
        };
        let form = (l.encoding, l.bom, l.eol, l.mixed_eol) == (self.encoding, self.bom, self.eol, self.mixed_eol);
        let now = !l.decode_errors
            && self.rope == *text
            && (form || fileio::encode(&text.to_string(), self.encoding, self.bom, self.eol).is_ok_and(|b| fileio::sum(fileio::NO_BYTES, &b) == l.sum));
        if !known && !now {
            return false;
        }
        self.known = Some(l.sum);
        self.asked = None;
        self.disk_stamp = l.stamp;
        self.disk_changed = None;
        self.unread = None;
        if now {
            (self.mixed_eol, self.decode_errors) = (l.mixed_eol, false);
            self.mark_saved();
        } else if self.saved_text.is_none() {
            self.saved_text = Some(text.clone());
        }
        self.rights(l.read_only);
        true
    }

    /// Text that was typed is not locked in.
    fn rights(&mut self, read_only: bool) {
        self.read_only = read_only && (self.read_only || !self.has_edits());
        self.no_write = self.path.as_deref().is_some_and(|p| !fileio::can_write(p));
    }

    /// They can change without another stamp.
    pub fn look_at_rights(&mut self) {
        if !(self.read_only || self.no_write) || self.pending_load {
            return;
        }
        if let Some(m) = self.path.as_ref().and_then(|p| std::fs::metadata(p).ok()) {
            self.rights(m.permissions().readonly());
        }
    }

    /// The file is another one, but with what this tab knows: take that over.
    pub fn settle_same(&mut self) -> bool {
        let Ok(l) = self.read_disk(None) else { return false };
        let text = Rope::from_str(&l.text);
        self.same(&l, &text)
    }

    /// The file is not there.
    pub fn gone(&mut self) {
        self.unread = None;
        self.asked = None;
        // A tab without text has nothing to lose.
        if self.load_error.is_none() {
            self.disk_changed = Some(DiskChange::Deleted);
        }
    }

    /// The one rule for a tab and its file, asked whenever the file may not be
    /// as this tab knows it. True: it was read again.
    fn settle_with(&mut self, read: std::io::Result<Read>) -> bool {
        let (l, text) = match read {
            Ok(r) => r,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.gone();
                return false;
            }
            Err(e) => {
                self.unread = Some((e.to_string(), Instant::now()));
                return false;
            }
        };
        if self.load_error.is_some() {
            return self.take(Ok((l, text))).is_ok();
        }
        self.unread = None;
        if self.same(&l, &text) {
            return false;
        }
        if self.disk_changed == Some(DiskChange::Deleted) {
            // This tab held the only copy: never replace it unasked.
            self.force_dirty = true;
        }
        // Once asked, only an answer counts: Redo may hold what was typed.
        if self.has_edits() || self.disk_changed == Some(DiskChange::Modified) {
            self.disk_changed = Some(DiskChange::Modified);
            self.asked = Some((l.sum, l.stamp));
            return false;
        }
        self.take(Ok((l, text))).is_ok()
    }

    /// It is not as it was: read it, a big one in the background.
    pub fn look_again(&mut self, ctx: &eframe::egui::Context) -> bool {
        if self.is_big() {
            if !self.is_loading() {
                self.load_behind(ctx);
            }
            return false;
        }
        self.look_now()
    }

    pub fn look_now(&mut self) -> bool {
        let read = self.read_disk(None).map(|l| {
            let rope = Rope::from_str(&l.text);
            (l, rope)
        });
        self.settle_with(read)
    }

    /// The version that was asked about is refused. A newer one is asked about again.
    pub fn keep_mine(&mut self) {
        let now = || self.path.as_ref().and_then(|p| fileio::stamp(p));
        let (known, stamp) = self.asked.take().map_or_else(|| (None, now()), |(k, s)| (Some(k), s));
        (self.known, self.disk_stamp) = (known, stamp);
        self.disk_changed = None;
        self.unread = None;
        self.force_dirty = true;
    }

    /// (Re)read the file from disk, optionally forcing an encoding.
    pub fn load_now(&mut self, forced: Option<&'static Encoding>) -> std::io::Result<()> {
        // A failed first read leaves nothing to edit; a failed reload keeps the text.
        let read = self.read_disk(forced).map(|l| {
            let rope = Rope::from_str(&l.text);
            (l, rope)
        });
        self.take(read)
    }

    fn take(&mut self, read: std::io::Result<Read>) -> std::io::Result<()> {
        let first = self.pending_load || self.load_error.is_some();
        self.pending_load = false;
        self.loading = None;
        self.follow = None;
        let (l, rope) = match read {
            Ok(l) => l,
            Err(e) => {
                if first {
                    self.load_error = Some(e.to_string());
                }
                return Err(e);
            }
        };
        self.load_error = None;
        self.unread = None;
        self.known = Some(l.sum);
        self.asked = None;
        let mut cursor = self.cursor;
        if let Some((c, line)) = self.wanted.take() {
            (cursor, self.scroll_line) = (c, line);
        }
        self.rope = rope;
        if self.lock_guessed && l.encoding != self.encoding {
            (self.encoding_locked, self.lock_guessed) = (false, false);
        }
        self.encoding = l.encoding;
        self.bom = l.bom;
        self.eol = l.eol;
        self.mixed_eol = l.mixed_eol;
        self.decode_errors = l.decode_errors;
        self.read_only = l.read_only;
        self.disk_stamp = l.stamp;
        self.disk_changed = None;
        self.undo.clear();
        self.redo.clear();
        self.dropped = 0;
        self.revision += 1;
        self.loaded_at = self.revision;
        self.saved_top = 0;
        self.force_dirty = false;
        self.force_new_group = true;
        let len = self.rope.len_chars();
        self.cursor = cursor.min(len);
        self.anchor = self.cursor;
        self.closers.clear();
        self.extra.clear();
        self.folds.clear();
        self.search_in = None;
        self.picked = None;
        self.fences.take();
        let lines = self.rope.len_lines();
        self.bookmarks.retain(|b| *b < lines);
        self.saved_text = Some(self.rope.clone());
        self.first_text = Some(self.rope.clone());
        self.changes = None;
        self.styled = None;
        self.save_error = None;
        self.no_write = self.path.as_deref().is_some_and(|p| !fileio::can_write(p));
        self.redetect_syntax();
        if let Some((l, c)) = self.wanted_line.take() {
            self.set_cursor(crate::editor::pos_of(self, l, c), false);
        }
        Ok(())
    }

    /// Whether the file is so big that reading it would be noticed.
    pub fn is_big(&self) -> bool {
        self.path.as_ref().and_then(|p| std::fs::metadata(p).ok()).is_some_and(|m| m.is_file() && m.len() > BIG)
    }

    pub fn is_loading(&self) -> bool {
        self.loading.is_some()
    }

    /// Read it again without making the window wait.
    pub fn load_behind(&mut self, ctx: &eframe::egui::Context) {
        let Some(path) = self.path.clone() else { return };
        let forced = self.encoding_locked.then_some(self.encoding);
        let (used, guessed) = (self.used(), self.lock_guessed);
        let (tx, rx) = std::sync::mpsc::channel();
        self.loading = Some(rx);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = Self::read_as(&path, forced, used, guessed).map(|mut l| {
                let rope = Rope::from_str(&l.text);
                l.text = String::new();
                (l, rope)
            });
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }

    /// What was read in the background, once it is there. True: it was taken.
    pub fn loaded(&mut self) -> bool {
        use std::sync::mpsc::TryRecvError;
        let r = match self.loading.as_ref().map(|rx| rx.try_recv()) {
            None | Some(Err(TryRecvError::Empty)) => return false,
            Some(Ok(r)) => r,
            Some(Err(TryRecvError::Disconnected)) => Err(std::io::Error::other("reading it failed")),
        };
        self.loading = None;
        if self.pending_load { self.take(r).is_ok() } else { self.settle_with(r) }
    }

    // ------------------------------------------------------------ following a log

    /// Show what is written at the end of the file from now on.
    pub fn start_follow(&mut self) -> std::io::Result<()> {
        let Some(path) = self.path.clone() else { return Err(std::io::Error::other("save it first")) };
        if self.has_edits() {
            return Err(std::io::Error::other("it has unsaved changes"));
        }
        if fileio::stamp(&path) != self.disk_stamp {
            self.load_now(None)?;
        }
        let len = self.disk_stamp.map_or(0, |s| s.len());
        let tail = fileio::read_part(&path, len.saturating_sub(1024), len)?;
        let simple = self.encoding == UTF_8 || self.encoding.is_single_byte();
        let keep = if simple { unfinished(&tail, self.encoding) } else { 0 };
        // One char stands for it: a line break or a replacement sign.
        let end = self.len_chars();
        let keep = if end > 0 && matches!(self.rope.char(end - 1), '\n' | '\u{fffd}') { keep } else { 0 };
        let held = tail[tail.len() - keep..].to_vec();
        self.recount = false;
        if keep > 0 {
            self.put(end - 1, end, "");
            self.revision += 1;
            if held != b"\r" {
                self.decode_errors = self.rope.chars().any(|c| c == '\u{fffd}');
            }
            self.saved_text = Some(self.rope.clone());
            self.first_text = Some(self.rope.clone());
            self.changes = None;
        }
        self.follow = Some(Follow { len, tail, held });
        self.set_cursor(self.len_chars(), false);
        Ok(())
    }

    /// The text can be changed again.
    pub fn stop_follow(&mut self) -> bool {
        self.pause_follow().is_some()
    }

    /// The text with its end, also what is not over yet. The file is not
    /// needed for it: it may be gone or begun anew.
    pub fn pause_follow(&mut self) -> Option<Paused> {
        let follow = self.follow.take()?;
        let len = self.len_chars();
        let p = Paused { recount: self.recount, len, was: (self.eol, self.mixed_eol, self.decode_errors), follow };
        let held = &p.follow.held;
        if !held.is_empty() {
            let half = held != b"\r";
            self.put(len, len, if half { "\u{fffd}" } else { "\n" });
            self.decode_errors |= half;
            self.text_is_that_of_the_file();
        }
        if !held.is_empty() || self.recount {
            // Which line ends there are only the file knows, if it still is the same.
            if let Ok(l) = self.read_disk(None) && l.stamp == self.disk_stamp && self.rope == l.text.as_str() {
                (self.eol, self.mixed_eol) = (l.eol, l.mixed_eol);
            }
        }
        self.recount = false;
        Some(p)
    }

    /// Nothing was saved: as if it had not been paused.
    pub fn follow_on(&mut self, p: Paused) {
        let end = self.len_chars();
        if end > p.len {
            self.put(p.len, end, "");
            self.text_is_that_of_the_file();
        }
        (self.eol, self.mixed_eol, self.decode_errors) = p.was;
        self.recount = p.recount;
        self.follow = Some(p.follow);
    }

    fn text_is_that_of_the_file(&mut self) {
        self.revision += 1;
        self.saved_text = Some(self.rope.clone());
        self.first_text = Some(self.rope.clone());
        self.changes = None;
    }

    /// Take over what was added to the file. Anything else that happened to it
    /// makes it be read again. True: something changed.
    pub fn follow_more(&mut self, to_end: bool) -> std::io::Result<bool> {
        let Some(path) = self.path.clone() else { return Ok(false) };
        // Away for a moment: wait for the new one.
        let Some(now) = fileio::stamp(&path) else { return Ok(false) };
        let Some(mut f) = self.follow.take() else { return Ok(false) };
        if Some(now) == self.disk_stamp {
            self.follow = Some(f);
            return Ok(false);
        }
        let simple = self.encoding == UTF_8 || self.encoding.is_single_byte();
        let grown = simple && now.len() > f.len && now.len() - f.len < 64 << 20 && self.disk_stamp.is_some_and(|s| s.same_node(&now));
        if grown && fileio::read_part(&path, f.len - f.tail.len() as u64, f.len)? == f.tail {
            let new = fileio::read_part(&path, f.len, now.len())?;
            f.len += new.len() as u64;
            self.known = self.known.map(|k| fileio::sum(k, &new));
            f.tail.extend_from_slice(&new);
            f.tail.drain(..f.tail.len().saturating_sub(1024));
            let mut bytes = std::mem::take(&mut f.held);
            bytes.extend_from_slice(&new);
            // The rest of a character or of a line break may come later.
            let keep = unfinished(&bytes, self.encoding);
            f.held = bytes.split_off(bytes.len() - keep);
            let (text, bad) = self.encoding.decode_without_bom_handling(&bytes);
            // Until now nothing told the encoding. (Not after other letters: one
            // broken byte would then spoil them all.)
            if (!self.encoding_locked || self.lock_guessed) && (self.len_chars() == 0 || (bad || self.encoding != UTF_8 && !bytes.is_ascii()) && self.rope.chunks().all(str::is_ascii)) {
                self.read_again(to_end)?;
                return Ok(true);
            }
            let kind = fileio::decode(text.as_bytes(), Some(UTF_8));
            if text.contains(['\r', '\n']) {
                if self.rope.len_lines() == 1 {
                    (self.eol, self.mixed_eol) = (kind.eol, kind.mixed_eol);
                } else if kind.eol != self.eol || kind.mixed_eol {
                    self.recount = true;
                }
            }
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            self.decode_errors |= bad;
            let end = self.len_chars();
            let was = (self.anchor, self.cursor);
            self.put(end, end, &text);
            self.revision += 1;
            (self.anchor, self.cursor) = was;
            self.disk_stamp = Some(now);
            self.disk_changed = None;
            self.saved_text = Some(self.rope.clone());
            self.first_text = Some(self.rope.clone());
            self.changes = None;
        } else {
            // It was written anew or cut off, as when logs are rotated.
            self.read_again(to_end)?;
            return Ok(true);
        }
        self.follow = Some(f);
        if to_end {
            self.set_cursor(self.len_chars(), false);
        }
        Ok(true)
    }

    /// A followed file from its start.
    fn read_again(&mut self, to_end: bool) -> std::io::Result<()> {
        let (was, line, row) = ((self.anchor, self.cursor), self.scroll_line, self.scroll_row);
        self.load_now(None)?;
        self.start_follow()?;
        let n = self.len_chars();
        if to_end {
            self.set_cursor(n, false);
        } else {
            (self.anchor, self.cursor) = (was.0.min(n), was.1.min(n));
            (self.scroll_line, self.scroll_row, self.scroll_to_cursor) = (line, row, false);
        }
        Ok(())
    }

    pub fn redetect_syntax(&mut self) {
        if self.syntax_locked {
            self.hl.invalidate_from(0);
            return;
        }
        let first: String = self.rope.line(0).chars().take(200).collect();
        let syn = crate::highlight::detect(self.path.as_deref(), &first);
        self.hl.set_syntax(syn);
    }

    pub fn title(&self) -> String {
        match &self.path {
            // Only to be shown: no signs that make it look like another one.
            Some(p) => crate::tree::clean(&p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string())),
            None => self.untitled_name.clone(),
        }
    }

    fn top_id(&self) -> u64 {
        self.undo.last().map_or(self.dropped, |g| g.id)
    }

    /// A macro begins: all it does is one undo step in the end.
    pub fn begin_play(&mut self) {
        self.force_new_group = true;
        self.playing = Some(self.next_group);
    }

    pub fn end_play(&mut self) {
        self.force_new_group = true;
        let Some(first) = self.playing.take() else { return };
        // It may have undone what was there before it, too.
        let i = self.undo.partition_point(|g| g.id < first);
        let mut rest = self.undo.drain(i..).collect::<Vec<_>>().into_iter();
        let Some(mut all) = rest.next() else { return };
        // Without: there were none before that step.
        let mut marks = all.marks.take().map(|m| m.0);
        let mut marked = marks.is_some();
        for g in rest {
            marked |= g.marks.is_some();
            all.edits.extend(g.edits);
            (all.id, all.after, all.ranges.1, all.kind) = (g.id, g.after, g.ranges.1, GroupKind::Other);
            all.many = Some((all.many.take().unwrap_or_default().0, g.many.unwrap_or_default().1));
        }
        all.marks = marked.then(|| (marks.take().unwrap_or_default(), self.bookmarks.clone()));
        self.undo.push(all);
    }

    /// The text was edited since it was last read or saved.
    pub fn has_edits(&self) -> bool {
        self.force_dirty || self.top_id() != self.saved_top
    }

    /// Closing the tab would lose text that is not in its file.
    pub fn is_dirty(&self) -> bool {
        self.has_edits() || self.disk_changed == Some(DiskChange::Deleted)
    }

    /// The text cannot be edited: read-only, or the file could not be read.
    pub fn locked(&self) -> bool {
        self.read_only || self.load_error.is_some() || self.pending_load || self.follow.is_some()
    }

    pub fn len_chars(&self) -> usize {
        self.rope.len_chars()
    }

    pub fn selection(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }

    pub fn has_selection(&self) -> bool {
        self.anchor != self.cursor
    }

    pub fn selected_text(&self) -> String {
        let (a, b) = self.selection();
        self.rope.slice(a..b).to_string()
    }

    pub fn set_cursor(&mut self, pos: usize, extend: bool) {
        self.extra.clear();
        let pos = pos.min(self.len_chars());
        self.cursor = pos;
        if !extend {
            self.anchor = pos;
        }
        self.goal_col = None;
        self.scroll_to_cursor = true;
        self.force_new_group = true;
        self.settle();
    }

    /// Redo has to bring back the cursor an operation left behind.
    fn settle(&mut self) {
        if std::mem::take(&mut self.settling)
            && let Some(g) = self.undo.last_mut()
        {
            g.after = (self.anchor, self.cursor);
            if let Some(m) = &mut g.many {
                m.1.clone_from(&self.extra);
            }
        }
    }

    /// What the user does from now on is not part of the last operation.
    pub fn settled(&mut self) {
        self.settling = false;
    }

    pub fn select(&mut self, anchor: usize, cursor: usize) {
        self.extra.clear();
        let len = self.len_chars();
        self.anchor = anchor.min(len);
        self.cursor = cursor.min(len);
        self.goal_col = None;
        self.scroll_to_cursor = true;
        self.force_new_group = true;
        self.settle();
    }

    // ------------------------------------------------------------ editing

    /// Replace a char range with text, recording undo.
    fn apply(&mut self, start: usize, end: usize, text: &str, kind: GroupKind) {
        let removed = if start < end { self.rope.slice(start..end).to_string() } else { String::new() };
        if removed.is_empty() && text.is_empty() {
            return;
        }
        self.settling = false;
        self.touched = true;
        let before = (self.anchor, self.cursor);
        self.begin_step();
        self.put(start, end, text);
        self.revision += 1;
        self.redo.clear();
        let edit = Edit { pos: start, removed, inserted: text.to_string() };
        if let Some(batch) = &mut self.batch {
            batch.push(edit);
            return;
        }

        let now = Instant::now();
        let merge = !self.force_new_group
            && kind != GroupKind::Other
            && self.undo.last().is_some_and(|g| {
                g.kind == kind && g.goes_on(&self.marks_was)
                    && now.duration_since(g.at).as_millis() < 1500
                    && g.after == before
                    && !(kind == GroupKind::Typing && text.contains('\n'))
            });
        if merge {
            let g = self.undo.last_mut().unwrap();
            g.edits.push(edit);
            g.at = now;
            if let Some(m) = &mut g.marks {
                m.1.clone_from(&self.bookmarks);
            }
            g.ranges.1 = [self.search_in, self.picked];
        } else {
            self.push_group(vec![edit], before, kind);
        }
        self.force_new_group = false;
    }

    /// Remember what is so before the first edit of an undo step.
    fn begin_step(&mut self) {
        if self.batch.as_ref().is_none_or(Vec::is_empty) {
            self.marks_was = (!self.bookmarks.is_empty()).then(|| self.bookmarks.clone());
            self.ranges_was = [self.search_in, self.picked];
        }
    }

    /// Change the text and all that is tied to places in it.
    fn put(&mut self, start: usize, end: usize, text: &str) {
        self.put_all(&[(start, end, text)]);
    }

    /// Edits as they were done, one after the other: position, length, new text.
    /// Many at once if they go through the text in one direction.
    fn put_each(&mut self, edits: Vec<(usize, usize, &str)>) {
        match (edits.len() >= MANY).then(|| at_once(&edits)).flatten() {
            Some(list) => {
                let list: Vec<(usize, usize, &str)> = list.iter().map(|e| (e.0, e.1, &e.2[..])).collect();
                self.put_all(&list);
            }
            None => edits.into_iter().for_each(|(p, n, t)| self.put(p, p + n, t)),
        }
    }

    /// Several changes in one go, from top to bottom and apart from each other.
    /// The same as one after the other.
    fn put_all(&mut self, list: &[(usize, usize, &str)]) {
        let Some(first) = list.first() else { return };
        let line = self.rope.char_to_line(first.0);
        // Where the other side is within a part that keeps its lines, such as
        // when lines are sorted.
        let spots = self.other_view.as_ref().map(|v| [v.anchor, v.cursor].map(|p| (self.line_of(p), p - self.line_start_of(p))));
        let places = self.change_text(list);
        // The place at or after a position, and how far those before move it.
        let near = |i: usize| match places.get(i) {
            Some(e) => (Some(e), e.by),
            None => (None, places.last().map_or(0, |e| e.by + e.added as isize - (e.end - e.start) as isize)),
        };
        let go = |p: usize, by: isize| p.saturating_add_signed(by);
        self.closers.retain_mut(|c| {
            let (e, by) = near(places.partition_point(|e| e.end <= *c));
            let stays = e.is_none_or(|e| e.start > *c);
            *c = go(*c, by);
            stays
        });
        let again = self.again;
        for (a, b) in self.search_in.iter_mut().chain(&mut self.picked) {
            // What is typed at its edges belongs to it.
            let to = |p: usize, last: bool| match near(places.partition_point(|e| e.end < p || e.end == p && last)) {
                (Some(e), by) if p > e.start => go(p.min(e.start + e.added), by),
                (_, by) => go(p, by),
            };
            (*a, *b) = (to(*a, again), to(*b, !again));
            *b = (*b).max(*a);
        }
        // Other cursors, and the other side of a split window.
        let to = |p: usize| match near(places.partition_point(|e| e.end <= p)) {
            (Some(e), by) => go(p.min(e.start), by),
            (None, by) => go(p, by),
        };
        for c in self.each.iter_mut().flatten().chain(&mut self.extra) {
            (c.anchor, c.cursor) = (to(c.anchor), to(c.cursor));
        }
        let moves = crate::marks::Moves::new(places.iter().map(|e| e.shift));
        self.folds.shift(&moves);
        crate::marks::shift_lines(&mut self.bookmarks, &moves);
        if let (Some(mut v), Some(spots)) = (self.other_view.take(), spots) {
            for (p, (l, col)) in [&mut v.anchor, &mut v.cursor].into_iter().zip(spots) {
                let inside = near(places.partition_point(|e| e.end <= *p)).0.is_some_and(|e| e.start < *p && e.shift.removed > 0 && e.shift.removed == e.shift.added);
                *p = if inside {
                    let l = moves.line(l, false);
                    (self.line_start(l) + col).min(self.line_end(l))
                } else {
                    to(*p)
                };
            }
            for c in &mut v.extra {
                (c.anchor, c.cursor) = (to(c.anchor), to(c.cursor));
            }
            v.scroll_line = moves.line(v.scroll_line, false);
            self.other_view = Some(v);
        }
        self.fences.get_mut().forget(line);
        self.hl.invalidate_from(line);
    }

    /// Only the text of it. Says what went where.
    fn change_text(&mut self, list: &[(usize, usize, &str)]) -> Vec<Place> {
        let breaks = |s: &str| s.bytes().filter(|b| *b == b'\n').count();
        let mut places = Vec::with_capacity(list.len());
        let mut by = 0;
        // Whether a line begins where the last place ends.
        let mut last = (usize::MAX, false);
        let mut add = |start: usize, end: usize, text: &str, line: usize, head: bool, removed: usize| {
            let head = if last.0 == start { last.1 } else { head };
            last = (end, if text.is_empty() { head } else { text.ends_with('\n') });
            let added = text.chars().count();
            places.push(Place { start, end, added, by, shift: crate::marks::Shift { line, head, removed, added: breaks(text) } });
            by += added as isize - (end - start) as isize;
        };
        if list.len() < MANY || list.len() * 300 < self.rope.len_bytes() {
            for &(a, b, t) in list {
                let l = self.rope.char_to_line(a);
                add(a, b, t, l, self.rope.line_to_char(l) == a, self.rope.char_to_line(b) - l);
            }
            for &(a, b, t) in list.iter().rev() {
                if a < b {
                    self.rope.remove(a..b);
                }
                if !t.is_empty() {
                    self.rope.insert(a, t);
                }
            }
            return places;
        }
        // Thousands of changes: writing the text anew is far quicker.
        let old = self.rope.to_string();
        let plain = old.is_ascii();
        let mut out = String::with_capacity(old.len() + list.iter().map(|e| e.2.len()).sum::<usize>());
        let (mut at, mut byte, mut line) = (0, 0, 0);
        let bytes = |from: usize, n: usize| if plain { n } else { old[from..].char_indices().nth(n).map_or(old.len() - from, |c| c.0) };
        for &(a, b, t) in list {
            let n = bytes(byte, a - at);
            let kept = &old[byte..byte + n];
            out.push_str(kept);
            byte += n;
            line += breaks(kept);
            let n = bytes(byte, b - a);
            let removed = breaks(&old[byte..byte + n]);
            add(a, b, t, line, byte == 0 || old.as_bytes()[byte - 1] == b'\n', removed);
            out.push_str(t);
            byte += n;
            line += removed;
            at = b;
        }
        out.push_str(&old[byte..]);
        self.rope = Rope::from_str(&out);
        places
    }

    /// The lines that are not saved yet, and those changed since the file was opened.
    pub fn changes(&mut self) -> Option<(&crate::marks::Changes, &crate::marks::Changes)> {
        const MOST: usize = 10 << 20;
        if self.changes.as_ref().is_none_or(|c| c.0 != self.revision) {
            let (Some(saved), Some(first)) = (&self.saved_text, &self.first_text) else { return None };
            if self.rope.len_bytes().max(saved.len_bytes()).max(first.len_bytes()) > MOST {
                return None;
            }
            let new = crate::marks::changes(saved, &self.rope);
            // Often both are the same text.
            let all = if first.is_instance(saved) { new.clone() } else { crate::marks::changes(first, &self.rope) };
            self.changes = Some((self.revision, new, all));
        }
        self.changes.as_ref().map(|c| (&c.1, &c.2))
    }

    pub fn view(&self) -> View {
        View {
            cursor: self.cursor,
            anchor: self.anchor,
            goal_col: self.goal_col,
            scroll_line: self.scroll_line,
            scroll_row: self.scroll_row,
            scroll_x: self.scroll_x,
            scroll_to_cursor: self.scroll_to_cursor,
            extra: self.extra.clone(),
            marked: self.marked.clone(),
        }
    }

    /// Look at the file as the other side of the window does, and back.
    pub fn swap_view(&mut self) {
        let mine = self.view();
        if let Some(v) = self.other_view.replace(mine) {
            let len = self.len_chars();
            self.cursor = v.cursor.min(len);
            self.anchor = v.anchor.min(len);
            self.goal_col = v.goal_col;
            self.scroll_line = v.scroll_line;
            self.scroll_row = v.scroll_row;
            self.scroll_x = v.scroll_x;
            self.scroll_to_cursor = v.scroll_to_cursor;
            self.marked = v.marked;
            self.extra = v.extra;
            self.extra.retain(|c| c.anchor <= len && c.cursor <= len);
            if !self.extra.is_empty() {
                // Text typed on the other side may have brought some together.
                let (all, main) = self.carets();
                self.set_carets(all, main);
            }
        }
    }

    /// Every cursor, in the order of the text, and which one is the main one.
    pub fn carets(&self) -> (Vec<Caret>, usize) {
        let main = Caret { anchor: self.anchor, cursor: self.cursor, goal: self.goal_col };
        let mut all = self.extra.clone();
        all.sort_by_key(Caret::range);
        let i = all.partition_point(|c| c.range() < main.range());
        all.insert(i, main);
        (all, i)
    }

    /// Set all cursors. Those that touch become one.
    pub fn set_carets(&mut self, all: Vec<Caret>, main: usize) {
        let mut tagged: Vec<(Caret, bool)> = all.into_iter().enumerate().map(|(i, c)| (c, i == main)).collect();
        tagged.sort_by_key(|c| c.0.range());
        let mut out: Vec<(Caret, bool)> = Vec::new();
        for (c, m) in tagged {
            if let Some((l, lm)) = out.last_mut() {
                let ((a, b), (x, y)) = (l.range(), c.range());
                if x < b || x == b && (a == b || x == y) {
                    let back = l.cursor < l.anchor || c.cursor < c.anchor;
                    let e = b.max(y);
                    (l.anchor, l.cursor) = if back { (e, a) } else { (a, e) };
                    *lm |= m;
                    continue;
                }
            }
            out.push((c, m));
        }
        let i = out.iter().position(|c| c.1).unwrap_or(0);
        if out.is_empty() {
            return;
        }
        let c = out.remove(i).0;
        (self.anchor, self.cursor, self.goal_col) = (c.anchor, c.cursor, c.goal);
        self.extra = out.into_iter().map(|c| c.0).take(MOST_CARETS).collect();
    }

    /// Add a cursor, or take away the one that is there.
    pub fn toggle_caret(&mut self, p: usize) {
        if let Some(i) = self.extra.iter().position(|c| c.range().0 <= p && p <= c.range().1) {
            self.extra.remove(i);
        } else if self.selection().0 <= p && p <= self.selection().1 {
            if let Some(c) = self.extra.pop() {
                (self.anchor, self.cursor, self.goal_col) = (c.anchor, c.cursor, c.goal);
            }
        } else {
            let (mut all, _) = self.carets();
            all.push(Caret { anchor: p, cursor: p, goal: None });
            let n = all.len() - 1;
            self.set_carets(all, n);
        }
        self.force_new_group = true;
    }

    /// Of several cursors in one word only one stays.
    pub fn one_per_word(&mut self) {
        let (all, main) = self.carets();
        let of = |c: &Caret| if c.anchor == c.cursor { self.word_at(c.cursor) } else { c.range() };
        let mut kept: Vec<Caret> = Vec::new();
        let (mut end, mut at) = (0, 0);
        for (i, c) in all.iter().enumerate() {
            let (a, b) = of(c);
            if kept.is_empty() || a >= end || a == b {
                kept.push(*c);
            }
            end = end.max(b);
            if i == main {
                at = kept.len() - 1;
            }
        }
        if kept.len() < all.len() {
            self.set_carets(kept, at);
        }
    }

    /// Do the same at every cursor, as one undo step.
    pub fn at_each(&mut self, typing: bool, mut f: impl FnMut(&mut Document, usize)) {
        if self.extra.is_empty() {
            return f(self, 0);
        }
        self.many(typing, |d| {
            for i in 0..d.each.as_ref().map_or(0, Vec::len) {
                let c = d.each.as_ref().unwrap()[i];
                (d.anchor, d.cursor, d.goal_col) = (c.anchor, c.cursor, c.goal);
                f(d, i);
                d.each.as_mut().unwrap()[i] = Caret { anchor: d.anchor, cursor: d.cursor, goal: d.goal_col };
            }
        });
    }

    /// The same, but `f` says itself in which order; it is given their number.
    pub fn at_all(&mut self, f: impl FnOnce(&mut Document, usize)) {
        self.many(false, |d| {
            let n = d.each.as_ref().map_or(0, Vec::len);
            f(d, n);
        });
    }
    /// Anchor and cursor of one of them.
    pub fn each_at(&self, i: usize) -> (usize, usize) {
        self.each.as_ref().map_or((self.anchor, self.cursor), |e| (e[i].anchor, e[i].cursor))
    }
    pub fn set_each(&mut self, i: usize, anchor: usize, cursor: usize) {
        if let Some(e) = &mut self.each {
            e[i] = Caret { anchor, cursor, goal: None };
        }
    }
    /// Do something at one of them.
    pub fn at_one(&mut self, i: usize, f: impl FnOnce(&mut Document)) {
        let c = self.each.as_ref().unwrap()[i];
        (self.anchor, self.cursor, self.goal_col) = (c.anchor, c.cursor, c.goal);
        f(self);
        self.each.as_mut().unwrap()[i] = Caret { anchor: self.anchor, cursor: self.cursor, goal: self.goal_col };
    }

    /// Edits made from the text as it is, top to bottom, and where the cursors
    /// are after them.
    pub fn edit_with_carets(&mut self, edits: Vec<(usize, usize, String)>, carets: Vec<Caret>) {
        self.many(false, |d| {
            d.replace_ranges(edits);
            d.each = Some(carets);
        });
    }

    /// Lines with a cursor or selection, without those named twice. `near`:
    /// neighbours are one part.
    pub fn caret_lines(&self, near: bool) -> Vec<(usize, usize)> {
        let mut out: Vec<(usize, usize)> = Vec::new();
        for (a, b) in self.carets().0.iter().map(Caret::range) {
            let (l0, l1) = self.lines_between(a, b);
            match out.last_mut() {
                Some(o) if l0 <= o.1 + near as usize => o.1 = o.1.max(l1),
                _ => out.push((l0, l1)),
            }
        }
        out
    }

    /// Do something to these lines, the last ones first, as one undo step. All
    /// cursors stay at their text.
    pub fn at_lines(&mut self, lines: &[(usize, usize)], mut f: impl FnMut(&mut Document, usize, usize)) {
        if self.locked() {
            return;
        }
        self.many(false, |d| lines.iter().rev().for_each(|l| f(d, l.0, l.1)));
    }

    /// Cursors that were taken along to `from` go back to `to`.
    pub fn pull_back(&mut self, from: usize, to: usize) {
        for c in self.each.iter_mut().flatten() {
            for p in [&mut c.anchor, &mut c.cursor] {
                if *p == from {
                    *p = to;
                }
            }
        }
    }

    /// Keep all cursors up to date while `f` edits.
    fn many(&mut self, typing: bool, f: impl FnOnce(&mut Document)) {
        let (all, main) = self.carets();
        let before = (self.anchor, self.cursor);
        let others = std::mem::take(&mut self.extra);
        self.each = Some(all);
        self.batch = Some(Vec::new());
        f(self);
        let edits = self.batch.take().unwrap_or_default();
        let all = self.each.take().unwrap_or_default();
        self.set_carets(all, main);
        let after = (self.anchor, self.cursor);
        self.touched = false;
        self.settling = false;
        self.scroll_to_cursor = true;
        if edits.is_empty() {
            self.force_new_group = true;
            return;
        }
        let now = Instant::now();
        let last = self.undo.last_mut().filter(|g| {
            typing && g.kind == GroupKind::Many && g.goes_on(&self.marks_was) && g.after == before && g.many.as_ref().is_some_and(|m| m.1 == others) && now.duration_since(g.at).as_millis() < 1500 && self.saved_top != g.id
        });
        if let Some(g) = last {
            g.edits.extend(edits);
            g.at = now;
            if let Some(m) = &mut g.marks {
                m.1.clone_from(&self.bookmarks);
            }
            g.ranges.1 = [self.search_in, self.picked];
        } else {
            self.push_group(edits, before, if typing { GroupKind::Many } else { GroupKind::Other });
            if let Some(g) = self.undo.last_mut() {
                g.many = Some((others, Vec::new()));
            }
        }
        if let Some(g) = self.undo.last_mut() {
            g.after = after;
            if let Some(m) = &mut g.many {
                m.1 = self.extra.clone();
            }
        }
        self.force_new_group = true;
    }

    /// The next place with the same text as the selection becomes selected too.
    /// Without a selection, the word at the cursor is selected first.
    pub fn add_next(&mut self) -> bool {
        if !self.has_selection() {
            let (a, b) = self.word_at(self.cursor);
            if a == b {
                return false;
            }
            self.select(a, b);
            return true;
        }
        let want = self.selected_text();
        let text = self.rope.to_string();
        let from = self.rope.char_to_byte(self.selection().1);
        let taken: Vec<(usize, usize)> = self.carets().0.iter().map(Caret::range).collect();
        let n = want.chars().count();
        // After the last one, then from the start.
        for (part, base) in [(&text[from..], from), (&text[..from], 0)] {
            for (i, _) in part.match_indices(&want) {
                let a = self.rope.byte_to_char(base + i);
                if taken.iter().all(|t| a + n <= t.0 || a >= t.1) {
                    let (mut all, _) = self.carets();
                    all.push(Caret { anchor: a, cursor: a + n, goal: None });
                    let last = all.len() - 1;
                    self.set_carets(all, last);
                    self.scroll_to_cursor = true;
                    self.force_new_group = true;
                    return true;
                }
            }
        }
        false
    }

    pub fn toggle_bookmark(&mut self, line: usize) {
        match self.bookmarks.binary_search(&line) {
            Ok(i) => drop(self.bookmarks.remove(i)),
            Err(i) => self.bookmarks.insert(i, line),
        }
    }

    /// The next bookmark, or the one before, going round at the ends.
    pub fn next_bookmark(&self, forward: bool) -> Option<usize> {
        let l = self.line_of(self.cursor);
        let b = &self.bookmarks;
        if forward { b.iter().find(|b| **b > l).or(b.first()).copied() } else { b.iter().rev().find(|b| **b < l).or(b.last()).copied() }
    }

    fn push_group(&mut self, edits: Vec<Edit>, before: (usize, usize), kind: GroupKind) {
        let id = self.next_group;
        self.next_group += 1;
        let marks = self.marks_was.take().map(|m| (m, self.bookmarks.clone()));
        self.undo.push(UndoGroup { id, edits, before, after: before, kind, at: Instant::now(), many: None, marks, ranges: (self.ranges_was, [self.search_in, self.picked]) });
        if self.undo.len() > MAX_UNDO && self.playing.is_none() {
            // Undoing everything that is left no longer reaches the first
            // state, so remember which step it stops after.
            if let Some(g) = self.undo.drain(..MAX_UNDO / 10).next_back() {
                self.dropped = g.id;
            }
        }
    }

    fn finish_group(&mut self) {
        if self.batch.is_some() {
            // Part of something bigger, which ends later.
            self.goal_col = None;
            return;
        }
        let after = (self.anchor, self.cursor);
        if std::mem::take(&mut self.touched)
            && let Some(g) = self.undo.last_mut()
        {
            g.after = after;
        }
        self.goal_col = None;
        self.scroll_to_cursor = true;
    }

    /// Insert typed text at the cursor, replacing the selection.
    pub fn type_text(&mut self, text: &str) {
        if self.locked() {
            return;
        }
        let (a, b) = self.selection();
        let mut end = b;
        if self.overwrite && a == b && !text.contains('\n') {
            // Overwrite mode replaces characters up to the end of the line.
            let line_end = self.line_end_of(a);
            end = (a + text.chars().count()).min(line_end);
        }
        let kind = if a == b { GroupKind::Typing } else { GroupKind::Other };
        self.apply(a, end, text, kind);
        let p = a + text.chars().count();
        self.anchor = p;
        self.cursor = p;
        self.finish_group();
    }

    /// Insert as one undo step (paste, replace...).
    pub fn insert_block(&mut self, text: &str) {
        if self.locked() {
            return;
        }
        let (a, b) = self.selection();
        self.force_new_group = true;
        self.apply(a, b, text, GroupKind::Other);
        let p = a + text.chars().count();
        self.anchor = p;
        self.cursor = p;
        self.force_new_group = true;
        self.finish_group();
    }

    /// Type an opening and closing part, with the cursor `back` from the end.
    pub fn type_pair(&mut self, text: &str, back: usize) {
        self.type_text(text);
        self.cursor -= back;
        self.anchor = self.cursor;
        self.closers.push(self.cursor);
        if self.closers.len() > 100 * self.each.as_ref().map_or(1, Vec::len) {
            self.closers.remove(0);
        }
        self.touched = true;
        self.finish_group();
    }

    /// The same as one undo step of its own.
    pub fn type_block(&mut self, text: &str, back: usize) {
        self.insert_block(text);
        self.cursor -= back;
        self.anchor = self.cursor;
        self.touched = true;
        self.finish_group();
        self.force_new_group = true;
    }

    /// The cursor goes over the next character, as if it had been typed.
    pub fn step_over(&mut self) {
        self.cursor += 1;
        self.anchor = self.cursor;
        self.touched = true;
        self.finish_group();
    }

    /// Put something before and after the selection, which stays selected.
    pub fn surround(&mut self, open: &str, close: &str) {
        let ((a, b), back) = (self.selection(), self.cursor < self.anchor);
        self.transaction(|d| {
            d.replace_range(b, b, close);
            d.replace_range(a, a, open);
        });
        let n = open.chars().count();
        let (a, b) = (a + n, b + n);
        if back { self.select(b, a) } else { self.select(a, b) }
    }

    /// Replace something before the cursor, as part of what was just typed.
    pub fn replace_before(&mut self, start: usize, end: usize, text: &str) {
        let p = self.cursor - (end - start) + text.chars().count();
        self.apply(start, end, text, GroupKind::Typing);
        (self.cursor, self.anchor) = (p, p);
        self.finish_group();
    }

    pub fn replace_range(&mut self, start: usize, end: usize, text: &str) {
        self.apply(start, end, text, GroupKind::Other);
    }

    /// Replace several parts, from top to bottom and apart from each other. Part
    /// of a transaction.
    pub fn replace_ranges(&mut self, edits: Vec<(usize, usize, String)>) {
        if edits.len() < MANY || self.batch.is_none() {
            return edits.iter().rev().for_each(|(a, b, t)| self.replace_range(*a, *b, t));
        }
        self.settling = false;
        self.touched = true;
        self.begin_step();
        let done: Vec<Edit> = edits.into_iter().map(|(a, b, t)| Edit { pos: a, removed: if a < b { self.rope.slice(a..b).to_string() } else { String::new() }, inserted: t }).collect();
        let list: Vec<(usize, usize, &str)> = done.iter().zip(done.iter().map(|e| e.removed.chars().count())).map(|(e, n)| (e.pos, e.pos + n, &e.inserted[..])).collect();
        self.put_all(&list);
        self.revision += 1;
        self.redo.clear();
        // As if the last had been done first.
        self.batch.as_mut().unwrap().extend(done.into_iter().rev());
    }

    /// Run several edits as one undo step. `f` edits through `replace_range`.
    pub fn transaction(&mut self, f: impl FnOnce(&mut Document)) {
        if self.locked() {
            return;
        }
        if self.batch.is_some() {
            return f(self);
        }
        let before = (self.anchor, self.cursor);
        let others = self.extra.clone();
        self.batch = Some(Vec::new());
        f(self);
        let edits = self.batch.take().unwrap_or_default();
        self.force_new_group = true;
        if !edits.is_empty() {
            self.push_group(edits, before, GroupKind::Other);
            if !others.is_empty()
                && let Some(g) = self.undo.last_mut()
            {
                g.many = Some((others, self.extra.clone()));
            }
            self.finish_group();
            self.settling = true;
        }
    }

    pub fn backspace(&mut self, word: bool, tab_width: usize, spaces: bool) {
        if self.locked() {
            return;
        }
        if self.has_selection() {
            let (a, b) = self.selection();
            self.apply(a, b, "", GroupKind::Other);
            self.anchor = a;
            self.cursor = a;
        } else if self.cursor > 0 {
            let mut start = if word { self.word_left(self.cursor) } else { self.cursor - 1 };
            if !word && spaces {
                // Delete a whole indent level inside leading whitespace.
                let ls = self.line_start_of(self.cursor);
                let before: String = self.rope.slice(ls..self.cursor).to_string();
                if !before.is_empty() && before.chars().all(|c| c == ' ') {
                    let col = before.chars().count();
                    let target = (col - 1) / tab_width * tab_width;
                    start = ls + target;
                }
            }
            self.apply(start, self.cursor, "", GroupKind::Deleting);
            self.anchor = start;
            self.cursor = start;
        }
        self.finish_group();
    }

    pub fn delete_forward(&mut self, word: bool) {
        if self.locked() {
            return;
        }
        if self.has_selection() {
            let (a, b) = self.selection();
            self.apply(a, b, "", GroupKind::Other);
            self.anchor = a;
            self.cursor = a;
        } else if self.cursor < self.len_chars() {
            let end = if word { self.word_right(self.cursor) } else { self.cursor + 1 };
            self.apply(self.cursor, end, "", GroupKind::Deleting);
        }
        self.finish_group();
    }

    pub fn newline(&mut self, auto_indent: bool) {
        let mut text = String::from("\n");
        if auto_indent {
            let (a, _) = self.selection();
            let ls = self.line_start_of(a);
            let indent: String = self.rope.slice(ls..a.max(ls)).chars().take_while(|c| *c == ' ' || *c == '\t').collect();
            text.push_str(&indent);
        }
        self.force_new_group = true;
        self.type_text(&text);
        self.force_new_group = true;
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        if self.locked() {
            return false;
        }
        self.settling = false;
        self.closers.clear();
        let Some(mut g) = self.undo.pop() else { return false };
        let marks = self.bookmarks.clone();
        let own = |m: &&(Vec<usize>, Vec<usize>)| m.1.iter().all(|l| marks.binary_search(l).is_ok());
        let more = g.marks.as_ref().filter(own).map(|m| marks.iter().copied().filter(|l| m.1.binary_search(l).is_err()).collect::<Vec<_>>());
        if let Some(m) = &more {
            self.bookmarks.clone_from(m);
        }
        self.again = true;
        let ranges = [self.search_in, self.picked];
        self.put_each(g.edits.iter().rev().map(|e| (e.pos, e.inserted.chars().count(), &e.removed[..])).collect());
        self.again = false;
        let mut now = [self.search_in, self.picked];
        (0..2).filter(|&i| g.ranges.1[i] == ranges[i]).for_each(|i| now[i] = g.ranges.0[i]);
        [self.search_in, self.picked] = now;
        g.ranges = (now, ranges);
        // Those it had, and those that were set since.
        if let (Some(m), Some(_)) = (&g.marks, more) {
            self.bookmarks.extend(&m.0);
            self.bookmarks.sort_unstable();
            self.bookmarks.dedup();
        }
        // Also those that are the first in the file.
        g.marks = (!marks.is_empty() || !self.bookmarks.is_empty() || g.marks.is_some()).then(|| (self.bookmarks.clone(), marks));
        self.extra = g.many.as_ref().map(|m| m.0.clone()).unwrap_or_default();
        self.anchor = g.before.0.min(self.len_chars());
        self.cursor = g.before.1.min(self.len_chars());
        self.goal_col = None;
        self.redo.push(g);
        self.revision += 1;
        self.scroll_to_cursor = true;
        self.force_new_group = true;
        true
    }

    pub fn before_tidy(&self) -> Before {
        Before(self.redo.clone(), self.extra.clone())
    }

    /// Undo what was only done for something that then did not work.
    pub fn take_back(&mut self, b: Before) {
        let scroll = self.scroll_to_cursor;
        self.undo();
        (self.redo, self.extra) = (b.0, b.1);
        self.scroll_to_cursor = scroll;
    }

    pub fn redo(&mut self) -> bool {
        if self.locked() {
            return false;
        }
        self.settling = false;
        self.closers.clear();
        let Some(mut g) = self.redo.pop() else { return false };
        self.again = true;
        let marks = self.bookmarks.clone();
        let ranges = [self.search_in, self.picked];
        self.put_each(g.edits.iter().map(|e| (e.pos, e.removed.chars().count(), &e.inserted[..])).collect());
        self.again = false;
        let mut now = [self.search_in, self.picked];
        (0..2).filter(|&i| g.ranges.0[i] == ranges[i]).for_each(|i| now[i] = g.ranges.1[i]);
        [self.search_in, self.picked] = now;
        g.ranges = (ranges, now);
        if let Some(m) = g.marks.as_ref().filter(|m| m.0 == marks) {
            self.bookmarks.clone_from(&m.1);
        }
        self.extra = g.many.as_ref().map(|m| m.1.clone()).unwrap_or_default();
        self.anchor = g.after.0.min(self.len_chars());
        self.cursor = g.after.1.min(self.len_chars());
        self.goal_col = None;
        self.undo.push(g);
        self.revision += 1;
        self.scroll_to_cursor = true;
        self.force_new_group = true;
        true
    }

    // ------------------------------------------------------------ positions

    pub fn line_of(&self, pos: usize) -> usize {
        self.rope.char_to_line(pos.min(self.len_chars()))
    }

    pub fn line_start(&self, line: usize) -> usize {
        self.rope.line_to_char(line.min(self.rope.len_lines()))
    }

    pub fn line_start_of(&self, pos: usize) -> usize {
        self.line_start(self.line_of(pos))
    }

    /// Char index of the end of the line containing `pos` (before the `\n`).
    pub fn line_end_of(&self, pos: usize) -> usize {
        self.line_end(self.line_of(pos))
    }

    pub fn line_end(&self, line: usize) -> usize {
        let start = self.line_start(line);
        let slice = self.rope.line(line);
        let mut n = slice.len_chars();
        if n > 0 && slice.char(n - 1) == '\n' {
            n -= 1;
        }
        start + n
    }

    pub fn char_at(&self, pos: usize) -> Option<char> {
        (pos < self.len_chars()).then(|| self.rope.char(pos))
    }

    /// The class of a char; an accent belongs to the letter or sign before it.
    fn class_at(&self, p: usize) -> u8 {
        let mut q = p;
        while q > 0 && p - q < 64 && is_accent(self.rope.char(q)) && self.rope.char(q - 1) != '\n' {
            q -= 1;
        }
        char_class(self.rope.char(q))
    }

    pub fn word_left(&self, pos: usize) -> usize {
        let pos = pos.min(self.len_chars());
        let mut p = pos;
        while p > 0 && self.char_at(p - 1).is_some_and(|c| c.is_whitespace() && c != '\n') {
            p -= 1;
        }
        if p > 0 {
            let class = self.class_at(p - 1);
            while p > 0 && self.class_at(p - 1) == class && self.rope.char(p - 1) != '\n' {
                p -= 1;
            }
            if p == pos {
                p -= 1;
            }
        }
        p
    }

    pub fn word_right(&self, pos: usize) -> usize {
        let len = self.len_chars();
        let mut p = pos;
        if p < len {
            let c = self.rope.char(p);
            if c == '\n' {
                return p + 1;
            }
            let class = self.class_at(p);
            while p < len && self.class_at(p) == class && self.rope.char(p) != '\n' {
                p += 1;
            }
        }
        while p < len && self.char_at(p).is_some_and(|c| c.is_whitespace() && c != '\n') {
            p += 1;
        }
        p
    }

    /// The word around `pos` (for double-click), or the run of signs or of
    /// spaces if there is none. Never a line break.
    pub fn word_at(&self, pos: usize) -> (usize, usize) {
        let len = self.len_chars();
        let pos = pos.min(len);
        let word = |p: usize| self.class_at(p) == 0;
        let probe = if pos < len && word(pos) {
            pos
        } else if pos > 0 && word(pos - 1) {
            pos - 1
        } else {
            let class = |p: usize| Some(self.rope.char(p)).filter(|c| *c != '\n').map(|_| self.class_at(p));
            let here = if pos < len { class(pos) } else { None };
            let Some(kind) = here.or_else(|| pos.checked_sub(1).and_then(class)) else { return (pos, pos) };
            let (mut a, mut b) = (pos, pos);
            while a > 0 && class(a - 1) == Some(kind) {
                a -= 1;
            }
            while b < len && class(b) == Some(kind) {
                b += 1;
            }
            return (a, b);
        };
        let mut a = probe;
        while a > 0 && word(a - 1) {
            a -= 1;
        }
        let mut b = probe;
        while b < len && word(b) {
            b += 1;
        }
        (a, b)
    }

    /// Lines touched by the selection (a selection ending at column 0 does
    /// not include that last line).
    pub fn selected_lines(&self) -> (usize, usize) {
        let (a, b) = self.selection();
        self.lines_between(a, b)
    }

    pub fn lines_between(&self, a: usize, b: usize) -> (usize, usize) {
        let l0 = self.line_of(a);
        let mut l1 = self.line_of(b);
        if b > a && l1 > l0 && self.line_start(l1) == b {
            l1 -= 1;
        }
        (l0, l1)
    }

    /// What is being read in the background is older than the text.
    pub fn stop_reading(&mut self) {
        self.loading = None;
    }

    pub fn mark_saved(&mut self) {
        self.saved_top = self.top_id();
        self.unread = None;
        self.saved_text = Some(self.rope.clone());
        self.first_text.get_or_insert_with(|| self.rope.clone());
        self.changes = None;
        self.force_dirty = false;
        // Typing after a save must start a new undo step, or the saved step would change.
        self.force_new_group = true;
    }
}

/// Changes the char before it and takes no room: accents, vowel signs, and
/// signs that say how to draw a symbol. Not the invisible signs that separate
/// words or change the direction.
pub fn is_accent(c: char) -> bool {
    use unicode_width::UnicodeWidthChar;
    c >= '\u{300}'
        && c.width() == Some(0)
        && !matches!(c, '\u{61c}' | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}')
}

pub fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn char_class(c: char) -> u8 {
    if is_word(c) {
        0
    } else if c.is_whitespace() {
        1
    } else {
        2
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(t: &str) -> Document {
        Document::from_text(t.into(), None, "t".into())
    }

    /// Many changes at once must do the same as one after the other, from top to bottom.
    #[test]
    fn all_at_once_or_one_by_one() {
        let mut x: u64 = 7;
        let mut rnd = move |n: usize| {
            x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (x >> 33) as usize % n.max(1)
        };
        let signs = ["a", "b", "\n", "\n", "ä", "日", " "];
        for round in 0..3000 {
            let text: String = (0..rnd(500)).map(|_| signs[rnd(if round % 2 == 0 { 4 } else { 7 })]).collect();
            let mut one = Document::from_text(text, None, "t".into());
            let (n, lines) = (one.len_chars(), one.rope.len_lines());
            one.bookmarks = (0..lines).filter(|_| rnd(3) == 0).collect();
            one.folds.fold((0..lines / 4).map(|_| (rnd(lines), rnd(lines))).collect::<Vec<_>>());
            one.closers = (0..5).map(|_| rnd(n + 1)).collect();
            one.extra = (0..20).map(|_| Caret { anchor: rnd(n + 1), cursor: rnd(n + 1), goal: None }).collect();
            let (a, b) = (rnd(n + 1), rnd(n + 1));
            one.search_in = Some((a.min(b), a.max(b)));
            let mut v = one.view();
            (v.anchor, v.cursor, v.scroll_line) = (rnd(n + 1), rnd(n + 1), rnd(lines));
            one.other_view = Some(v);
            let (mut edits, mut p): (Vec<(usize, usize, String)>, usize) = (Vec::new(), 0);
            for _ in 0..[3, 90][rnd(2)] {
                // Right beside each other the order can matter for a bookmark.
                let a = p + rnd(5) + !edits.is_empty() as usize;
                let b = a + rnd(4);
                if b > n {
                    break;
                }
                edits.push((a, b, (0..rnd(4)).map(|_| signs[rnd(7)]).collect()));
                p = b;
            }
            let mut two = Document::from_text(one.rope.to_string(), None, "t".into());
            (two.bookmarks, two.folds, two.closers, two.extra) = (one.bookmarks.clone(), one.folds.clone(), one.closers.clone(), one.extra.clone());
            (two.search_in, two.other_view) = (one.search_in, one.other_view.clone());
            let say = format!("{:?} {edits:?}", one.rope.to_string());
            let before: Vec<char> = one.rope.chars().collect();
            let mut by = 0isize;
            let down: Vec<(usize, usize, &str)> = edits
                .iter()
                .map(|e| {
                    let p = e.0.saturating_add_signed(by);
                    by += e.2.chars().count() as isize - (e.1 - e.0) as isize;
                    (p, e.1 - e.0, &e.2[..])
                })
                .collect();
            // From the last to the first the places do not move.
            let up: Vec<(usize, usize, &str)> = edits.iter().rev().map(|e| (e.0, e.1 - e.0, &e.2[..])).collect();
            for &(p, n, t) in &down {
                one.put(p, p + n, t);
            }
            let list = at_once(if rnd(2) == 0 { &down } else { &up }).unwrap();
            two.put_all(&list.iter().map(|e| (e.0, e.1, &e.2[..])).collect::<Vec<_>>());
            let all = |d: &Document| {
                let mut v = d.other_view.clone().unwrap();
                // Its column is kept where lines are: as far as that line reaches then.
                if edits.iter().any(|e| before[e.0..e.1].contains(&'\n')) {
                    (v.anchor, v.cursor) = (0, 0);
                }
                format!("{:?} {:?} {:?} {:?} {:?} {:?} {:?}", d.rope.to_string(), d.bookmarks, d.folds, d.closers, d.extra, d.search_in, (v.anchor, v.cursor, v.scroll_line))
            };
            assert_eq!(all(&one), all(&two), "round {round}: {say}");
        }
    }

    #[test]
    fn big_transactions_undo_in_one_step() {
        let src = "x  \n".repeat(5000);
        let mut d = doc(&src);
        crate::ops::trim_trailing(&mut d);
        assert_eq!(d.rope.to_string(), "x\n".repeat(5000));
        assert!(d.undo());
        assert_eq!(d.rope.to_string(), src);
        assert!(!d.is_dirty() && !d.can_undo());
        d.redo();
        assert!(d.is_dirty());
    }

    #[test]
    fn dropped_history_never_looks_saved() {
        let mut d = doc("");
        for _ in 0..2500 {
            d.newline(false);
        }
        while d.undo() {}
        assert!(d.len_chars() > 0);
        assert!(d.is_dirty(), "text left over but shown as saved");
        // Saved while the step still existed, then undone past it.
        let mut d = doc("");
        d.insert_block("a");
        d.mark_saved();
        for _ in 0..2500 {
            d.newline(false);
        }
        while d.undo() {}
        assert!(d.is_dirty());
    }

    #[test]
    fn an_empty_transaction_keeps_the_history_intact() {
        let mut d = doc("ab");
        d.set_cursor(2, false);
        d.type_text("c");
        d.set_cursor(0, false);
        d.transaction(|_| {});
        d.undo();
        d.redo();
        assert_eq!(d.cursor, 3);
    }

    #[test]
    fn locked_documents_do_not_change() {
        let mut d = doc("abc");
        d.read_only = true;
        d.type_text("x");
        d.insert_block("x");
        d.backspace(false, 4, true);
        d.delete_forward(false);
        crate::ops::delete_lines(&mut d);
        crate::ops::duplicate(&mut d);
        assert_eq!(d.rope.to_string(), "abc");
    }
}
