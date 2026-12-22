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
}

#[derive(Clone, Debug)]
struct UndoGroup {
    id: u64,
    edits: Vec<Edit>,
    before: (usize, usize),
    after: (usize, usize),
    kind: GroupKind,
    at: Instant,
}

/// Undo steps kept per document.
const MAX_UNDO: usize = 2000;

static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub struct Document {
    pub id: u64,
    pub rope: Rope,
    pub path: Option<PathBuf>,
    pub untitled_name: String,
    pub encoding: &'static Encoding,
    pub bom: bool,
    pub eol: Eol,
    pub mixed_eol: bool,
    pub decode_errors: bool,
    pub read_only: bool,
    /// The file as we last read or wrote it (`None`: it did not exist).
    pub disk_stamp: Option<fileio::Stamp>,
    /// The file changed or vanished on disk since we last read or wrote it.
    pub disk_changed: Option<DiskChange>,
    /// Loaded lazily the first time the tab is shown.
    pub pending_load: bool,
    pub load_error: Option<String>,

    /// Bumped on every change (used to invalidate caches).
    pub revision: u64,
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
    /// The user picked the language by hand.
    pub syntax_locked: bool,
    /// Markdown shown formatted (reading view) instead of as text.
    pub md_reading: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskChange {
    Modified,
    Deleted,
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
            bom: false,
            eol: if cfg!(windows) { Eol::CrLf } else { Eol::Lf },
            mixed_eol: false,
            decode_errors: false,
            read_only: false,
            disk_stamp: None,
            disk_changed: None,
            pending_load: false,
            load_error: None,
            revision: 0,
            saved_top: 0,
            force_dirty: false,
            next_group: 1,
            undo: Vec::new(),
            redo: Vec::new(),
            dropped: 0,
            batch: None,
            force_new_group: false,
            cursor: 0,
            anchor: 0,
            goal_col: None,
            overwrite: false,
            scroll_line: 0,
            scroll_row: 0,
            scroll_x: 0.0,
            scroll_to_cursor: false,
            hl: DocHighlight::new(None),
            syntax_locked: false,
            md_reading: false,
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

    /// (Re)read the file from disk, optionally forcing an encoding.
    pub fn load_now(&mut self, forced: Option<&'static Encoding>) -> std::io::Result<()> {
        // A failed first read leaves nothing to edit; a failed reload keeps the text.
        let first = std::mem::take(&mut self.pending_load) || self.load_error.is_some();
        let path = self.path.clone().expect("load_now without a path");
        let l = match fileio::load(&path, forced) {
            Ok(l) => l,
            Err(e) => {
                if first {
                    self.load_error = Some(e.to_string());
                }
                return Err(e);
            }
        };
        self.load_error = None;
        let cursor = self.cursor;
        self.rope = Rope::from_str(&l.text);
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
        self.saved_top = 0;
        self.force_dirty = false;
        self.force_new_group = true;
        let len = self.rope.len_chars();
        self.cursor = cursor.min(len);
        self.anchor = self.cursor;
        self.redetect_syntax();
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
            Some(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string()),
            None => self.untitled_name.clone(),
        }
    }

    fn top_id(&self) -> u64 {
        self.undo.last().map_or(self.dropped, |g| g.id)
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
        self.read_only || self.load_error.is_some() || self.pending_load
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
        let pos = pos.min(self.len_chars());
        self.cursor = pos;
        if !extend {
            self.anchor = pos;
        }
        self.scroll_to_cursor = true;
        self.force_new_group = true;
    }

    pub fn select(&mut self, anchor: usize, cursor: usize) {
        let len = self.len_chars();
        self.anchor = anchor.min(len);
        self.cursor = cursor.min(len);
        self.scroll_to_cursor = true;
        self.force_new_group = true;
    }

    // ------------------------------------------------------------ editing

    /// Replace a char range with text, recording undo.
    fn apply(&mut self, start: usize, end: usize, text: &str, kind: GroupKind) {
        let removed = if start < end { self.rope.slice(start..end).to_string() } else { String::new() };
        if removed.is_empty() && text.is_empty() {
            return;
        }
        let before = (self.anchor, self.cursor);
        if start < end {
            self.rope.remove(start..end);
        }
        if !text.is_empty() {
            self.rope.insert(start, text);
        }
        let line = self.rope.char_to_line(start.min(self.rope.len_chars()));
        self.hl.invalidate_from(line);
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
                g.kind == kind
                    && now.duration_since(g.at).as_millis() < 1500
                    && g.after == before
                    && !(kind == GroupKind::Typing && text.contains('\n'))
            });
        if merge {
            let g = self.undo.last_mut().unwrap();
            g.edits.push(edit);
            g.at = now;
        } else {
            self.push_group(vec![edit], before, kind);
        }
        self.force_new_group = false;
    }

    fn push_group(&mut self, edits: Vec<Edit>, before: (usize, usize), kind: GroupKind) {
        let id = self.next_group;
        self.next_group += 1;
        self.undo.push(UndoGroup { id, edits, before, after: before, kind, at: Instant::now() });
        if self.undo.len() > MAX_UNDO {
            // Undoing everything that is left no longer reaches the first
            // state, so remember which step it stops after.
            if let Some(g) = self.undo.drain(..MAX_UNDO / 10).next_back() {
                self.dropped = g.id;
            }
        }
    }

    fn finish_group(&mut self) {
        let after = (self.anchor, self.cursor);
        if let Some(g) = self.undo.last_mut() {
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

    pub fn replace_range(&mut self, start: usize, end: usize, text: &str) {
        self.apply(start, end, text, GroupKind::Other);
    }

    /// Run several edits as one undo step. `f` edits through `replace_range`.
    pub fn transaction(&mut self, f: impl FnOnce(&mut Document)) {
        if self.locked() {
            return;
        }
        let before = (self.anchor, self.cursor);
        self.batch = Some(Vec::new());
        f(self);
        let edits = self.batch.take().unwrap_or_default();
        self.force_new_group = true;
        if !edits.is_empty() {
            self.push_group(edits, before, GroupKind::Other);
            self.finish_group();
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
            let ls = self.line_start_of(self.cursor);
            let (a, _) = self.selection();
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
        let Some(g) = self.undo.pop() else { return false };
        for e in g.edits.iter().rev() {
            let ins = e.inserted.chars().count();
            self.rope.remove(e.pos..e.pos + ins);
            self.rope.insert(e.pos, &e.removed);
            self.hl.invalidate_from(self.rope.char_to_line(e.pos.min(self.rope.len_chars())));
        }
        self.anchor = g.before.0.min(self.len_chars());
        self.cursor = g.before.1.min(self.len_chars());
        self.redo.push(g);
        self.revision += 1;
        self.scroll_to_cursor = true;
        self.force_new_group = true;
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.locked() {
            return false;
        }
        let Some(g) = self.redo.pop() else { return false };
        for e in &g.edits {
            let rem = e.removed.chars().count();
            self.rope.remove(e.pos..e.pos + rem);
            self.rope.insert(e.pos, &e.inserted);
            self.hl.invalidate_from(self.rope.char_to_line(e.pos.min(self.rope.len_chars())));
        }
        self.anchor = g.after.0.min(self.len_chars());
        self.cursor = g.after.1.min(self.len_chars());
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

    pub fn word_left(&self, pos: usize) -> usize {
        let mut p = pos;
        while p > 0 && self.char_at(p - 1).is_some_and(|c| c.is_whitespace() && c != '\n') {
            p -= 1;
        }
        if p > 0 {
            let class = char_class(self.rope.char(p - 1));
            while p > 0 && char_class(self.rope.char(p - 1)) == class && self.rope.char(p - 1) != '\n' {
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
            let class = char_class(c);
            while p < len && char_class(self.rope.char(p)) == class && self.rope.char(p) != '\n' {
                p += 1;
            }
        }
        while p < len && self.char_at(p).is_some_and(|c| c.is_whitespace() && c != '\n') {
            p += 1;
        }
        p
    }

    /// Word boundaries around `pos` (for double-click and word highlight).
    pub fn word_at(&self, pos: usize) -> (usize, usize) {
        let len = self.len_chars();
        let probe = if pos < len && is_word(self.rope.char(pos)) {
            pos
        } else if pos > 0 && is_word(self.rope.char(pos - 1)) {
            pos - 1
        } else {
            return (pos, (pos + 1).min(len).max(pos));
        };
        let mut a = probe;
        while a > 0 && is_word(self.rope.char(a - 1)) {
            a -= 1;
        }
        let mut b = probe;
        while b < len && is_word(self.rope.char(b)) {
            b += 1;
        }
        (a, b)
    }

    /// Lines touched by the selection (a selection ending at column 0 does
    /// not include that last line).
    pub fn selected_lines(&self) -> (usize, usize) {
        let (a, b) = self.selection();
        let l0 = self.line_of(a);
        let mut l1 = self.line_of(b);
        if b > a && l1 > l0 && self.line_start(l1) == b {
            l1 -= 1;
        }
        (l0, l1)
    }

    pub fn mark_saved(&mut self) {
        self.saved_top = self.top_id();
        self.force_dirty = false;
        // Typing after a save must start a new undo step, or the saved step would change.
        self.force_new_group = true;
    }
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
