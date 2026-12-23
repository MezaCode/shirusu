//! The text editor widget: painting, scrolling, mouse and keyboard.

use crate::document::{Caret, Document, is_accent, is_word};
use crate::theme::{Role, Theme};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Event, EventFilter, FontFamily, FontId, Key, Modifiers, Pos2, Rect,
    Response, Sense, Stroke, Ui, pos2, text::LayoutJob, text::TextFormat, vec2,
};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::{Duration, Instant};
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct EditorConfig {
    pub tab_width: usize,
    pub insert_spaces: bool,
    pub word_wrap: bool,
    pub show_whitespace: bool,
    pub line_numbers: bool,
    pub font_size: f32,
    pub line_height: f32,
    pub auto_indent: bool,
    pub indent_guides: bool,
    pub highlight_current_line: bool,
    pub smart_highlight: bool,
    pub copy_line_without_selection: bool,
    /// Closing brackets and quotes come along.
    pub auto_close: bool,
}

impl EditorConfig {
    /// One step of indentation.
    pub fn unit(&self) -> String {
        if self.insert_spaces { " ".repeat(self.tab_width.max(1)) } else { "\t".into() }
    }
}

impl Default for EditorConfig {
    fn default() -> Self {
        EditorConfig {
            tab_width: 4,
            insert_spaces: true,
            word_wrap: false,
            show_whitespace: false,
            line_numbers: true,
            font_size: 14.0,
            line_height: 1.5,
            auto_indent: true,
            indent_guides: true,
            highlight_current_line: true,
            smart_highlight: true,
            copy_line_without_selection: true,
            auto_close: true,
        }
    }
}

/// Search matches to paint, as char ranges sorted by start.
pub struct Matches<'a> {
    pub ranges: &'a [(usize, usize)],
    pub current: Option<usize>,
}

/// Display width of a char at a given column.
#[inline]
pub fn char_cols(c: char, col: usize, tab: usize) -> usize {
    match c {
        '\t' => tab - col % tab,
        c if (c as u32) < 0x20 || c == '\u{7f}' => 1,
        c => c.width().unwrap_or(1),
    }
}

#[inline]
fn is_control(c: char) -> bool {
    ((c as u32) < 0x20 && c != '\t') || c == '\u{7f}' || ('\u{80}'..='\u{9f}').contains(&c)
}

/// Chars drawn one at a time in their own cell, because a run of them would
/// not line up with the monospace grid.
#[inline]
fn is_special(c: char) -> bool {
    (c as u32) >= 0x2E80 || c.width().unwrap_or(1) != 1
}

/// Takes no room of its own: drawn with the char before.
#[inline]
fn is_mark(c: char) -> bool {
    !is_control(c) && c.width() == Some(0)
}

/// Letters that change with their neighbours: never drawn one by one.
#[inline]
fn is_joining(c: char) -> bool {
    matches!(c as u32, 0x590..=0x8FF | 0x900..=0xDFF | 0xF00..=0x109F | 0x1780..=0x18AF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFE)
}

/// One screen row: a whole line, or a piece of a wrapped line.
#[derive(Clone, Copy, Debug)]
struct Row {
    line: usize,
    /// Char indexes in the document.
    start: usize,
    end: usize,
    /// Display column (within the line) where the row starts.
    start_col: usize,
    first: bool,
    last: bool,
}

/// Lines longer than this (in chars) have their layout remembered: walking
/// them again for every match, row and frame would freeze the window.
const LONG_LINE: usize = 512;
/// Distance between the remembered places in a long line.
const STOP: usize = 256;

/// A place in a long line: char and byte offset from its start, and column.
#[derive(Clone, Copy, Debug)]
struct Stop {
    chars: usize,
    bytes: usize,
    col: usize,
}

/// Layout of long lines for one state of the text.
#[derive(Default)]
pub struct LayoutCache {
    key: (u64, usize, Option<usize>),
    wraps: HashMap<usize, Rc<[(usize, usize)]>>,
    stops: HashMap<usize, Rc<[Stop]>>,
    bracket: Option<(usize, Option<(usize, usize)>)>,
}

impl LayoutCache {
    fn at(&mut self, revision: u64, tab: usize, cols: Option<usize>) -> &mut Self {
        if self.key != (revision, tab, cols) || self.wraps.len() > 4096 || self.stops.len() > 4096 {
            *self = LayoutCache { key: (revision, tab, cols), ..Default::default() };
        }
        self
    }
}

fn is_long(doc: &Document, line: usize) -> bool {
    doc.rope.line(line).len_chars() > LONG_LINE
}

/// The remembered places in a long line; just its start for others.
fn stops(doc: &Document, line: usize, tab: usize) -> Rc<[Stop]> {
    let origin = Stop { chars: 0, bytes: 0, col: 0 };
    if !is_long(doc, line) {
        return Rc::new([origin]);
    }
    let mut cache = doc.layout.borrow_mut();
    let cols = cache.key.2;
    let cache = cache.at(doc.revision, tab, cols);
    if let Some(s) = cache.stops.get(&line) {
        return s.clone();
    }
    let mut v = vec![origin];
    let mut at = origin;
    for c in doc.rope.line(line).chars() {
        if at.chars - v[v.len() - 1].chars == STOP {
            v.push(at);
        }
        at.chars += 1;
        at.bytes += c.len_utf8();
        at.col += char_cols(c, at.col, tab);
    }
    let v: Rc<[Stop]> = v.into();
    cache.stops.insert(line, v.clone());
    v
}

/// Display column of a char index within its line.
fn col_at(doc: &Document, line: usize, pos: usize, tab: usize) -> usize {
    let start = doc.line_start(line);
    let n = pos.saturating_sub(start);
    let stops = stops(doc, line, tab);
    let s = stops[stops.partition_point(|s| s.chars <= n) - 1];
    let mut col = s.col;
    for c in doc.rope.chars_at(start + s.chars).take(n - s.chars) {
        col += char_cols(c, col, tab);
    }
    col
}

/// The last remembered place at or before a column.
fn stop_before(doc: &Document, line: usize, col: usize, tab: usize) -> Stop {
    let stops = stops(doc, line, tab);
    stops[stops.partition_point(|s| s.col <= col).max(1) - 1]
}

/// Row starts for a line, as (char index in doc, display col).
fn wrap_line(doc: &Document, line: usize, cols: Option<usize>, tab: usize) -> Rc<[(usize, usize)]> {
    if cols.is_none() {
        return Rc::new([(doc.line_start(line), 0)]);
    }
    if !is_long(doc, line) {
        return break_line(doc, line, cols, tab).into();
    }
    if let Some(w) = doc.layout.borrow_mut().at(doc.revision, tab, cols).wraps.get(&line) {
        return w.clone();
    }
    let w: Rc<[(usize, usize)]> = break_line(doc, line, cols, tab).into();
    doc.layout.borrow_mut().at(doc.revision, tab, cols).wraps.insert(line, w.clone());
    w
}

fn break_line(doc: &Document, line: usize, cols: Option<usize>, tab: usize) -> Vec<(usize, usize)> {
    let start = doc.line_start(line);
    let Some(width) = cols else { return vec![(start, 0)] };
    let width = width.max(8);
    let mut rows = vec![(start, 0usize)];
    let mut col = 0usize;
    let mut row_col = 0usize;
    // Last place a row could break: (char index, col) just after whitespace.
    let mut brk: Option<(usize, usize)> = None;
    let mut idx = start;
    let end = doc.line_end(line);
    let mut it = doc.rope.chars_at(start);
    while idx < end {
        let c = it.next().unwrap_or('\n');
        let w = char_cols(c, col, tab);
        if col + w - row_col > width && col > row_col {
            let (bi, bc) = match brk {
                Some((bi, bc)) if bc > row_col && col - bc < width / 2 => (bi, bc),
                _ => (idx, col),
            };
            rows.push((bi, bc));
            row_col = bc;
            brk = None;
        }
        col += w;
        idx += 1;
        if c == ' ' || c == '\t' || c == '-' || c == '/' || c == ',' {
            brk = Some((idx, col));
        }
    }
    rows
}

pub struct Editor {
    /// The user did something in the text: a press, a key it takes.
    pub touched: bool,
    /// A block was dragged over more lines than there may be cursors.
    pub cut_short: bool,
    id: egui::Id,
    blink_epoch: Instant,
    drag: Option<DragMode>,
    /// Where the block began that was made last, as long as it is there.
    block: Option<(u64, u64, usize, usize, usize, (usize, usize))>,
    /// The file and the place `composing` belongs to.
    composed_at: (u64, usize),
    /// What the last frame of the drag left behind. If anything else has
    /// changed it since, the drag is over.
    drag_left: Option<DragState>,
    /// The document they belong to, and where the thumb was taken.
    scrollbar_drag: Option<(u64, f32)>,
    hscroll_drag: Option<(u64, f32)>,
    /// Remaining fractional scroll in pixels.
    pub scroll_px: f32,
    pub zoom_delta: f32,
    last_cursor: usize,
    max_row_width: f32,
    /// Text an input method is still composing, shown at the cursor.
    composing: String,
    /// When and where the button was last pressed, and how many times in a row.
    /// egui counts clicks when the button is released, which is too late.
    last_press: (f64, Pos2, u32),
    /// The pointer went somewhere since then.
    moved: bool,
    /// The text was still sliding after the wheel when the button went down.
    sliding: bool,
    /// Row height, wrapping, tab width and rows in the window, last time.
    view: (f32, Option<usize>, usize, usize),
    /// What the keyboard did in this frame, while a macro is recorded.
    pub recording: bool,
    pub recorded: Vec<crate::macros::Step>,
    /// What was cut or copied last.
    pub clip: Option<Clip>,
    /// The rows shown, and where they are: top, left and width of a char.
    shown: (Vec<Row>, f32, f32, f32),
    /// Where the cursor is on the screen.
    pub cursor_at: Option<Rect>,
}

#[derive(Clone, Copy, PartialEq)]
struct DragState {
    doc: u64,
    revision: u64,
    anchor: usize,
    cursor: usize,
    /// Where the text is and how big: it must not slide away under the mouse.
    text: Rect,
    cell: egui::Vec2,
    wrap: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Char,
    Word(usize, usize),
    Line(usize),
    /// A block of columns: the line and column it began at.
    Block(usize, usize),
}

#[allow(dead_code)]
pub struct EditorResponse {
    pub response: Response,
    pub focused: bool,
}

impl Editor {
    pub fn new(id: egui::Id) -> Self {
        Editor {
            cut_short: false,
            clip: None,
            id,
            blink_epoch: Instant::now(),
            drag: None,
            block: None,
            composed_at: (0, 0),
            drag_left: None,
            scrollbar_drag: None,
            hscroll_drag: None,
            scroll_px: 0.0,
            touched: false,
            zoom_delta: 0.0,
            last_cursor: usize::MAX,
            max_row_width: 0.0,
            composing: String::new(),
            last_press: (f64::NEG_INFINITY, Pos2::ZERO, 0),
            moved: false,
            sliding: false,
            view: (20.0, None, 4, 1),
            recording: false,
            recorded: Vec::new(),
            shown: (Vec::new(), 0.0, 0.0, 1.0),
            cursor_at: None,
        }
    }

    pub fn id(&self) -> egui::Id {
        self.id
    }

    /// The line at the top of the window, with the part of it scrolled away.
    pub fn top_line(&self, doc: &Document) -> f32 {
        let (line_h, wrap, tab, _) = self.view;
        let l = doc.scroll_line.min(doc.rope.len_lines().saturating_sub(1));
        let rows = wrap_line(doc, l, wrap, tab).len().max(1) as f32;
        l as f32 + ((doc.scroll_row as f32 + self.scroll_px / line_h) / rows).clamp(0.0, 1.0)
    }

    /// The line that a page beside the text should show too, and how far down
    /// the window it is: at the end of the text the last one, at the bottom.
    pub fn line_shown(&self, doc: &Document) -> (f32, f32) {
        let (line_h, wrap, tab, visible) = self.view;
        let n = doc.rope.len_lines();
        let top = self.top_line(doc);
        let rows = |l: usize| wrap_line(doc, l, wrap, tab).len();
        let (l, r) = step_rows_back(doc, n - 1, rows(n - 1) - 1, visible.saturating_sub(1), wrap, tab);
        let end = l as f32 + r as f32 / rows(l) as f32;
        let part = if end > 0.0 { (top / end).clamp(0.0, 1.0) } else { 0.0 };
        // That many rows further down.
        let mut left = part * visible as f32 + self.scroll_px / line_h;
        let (mut l, mut r) = (doc.scroll_line.min(n - 1), doc.scroll_row);
        while left >= 1.0 {
            if r + 1 < rows(l) {
                r += 1;
            } else if doc.folds.down(l) < n {
                (l, r) = (doc.folds.down(l), 0);
            } else {
                return (n as f32, part);
            }
            left -= 1.0;
        }
        (l as f32 + (r as f32 + left) / rows(l) as f32, part)
    }

    /// Scroll so that a line is this far down the window.
    pub fn go_to_line(&mut self, doc: &mut Document, line: f32, part: f32) {
        let (line_h, wrap, tab, visible) = self.view;
        let l = doc.folds.shown((line.max(0.0) as usize).min(doc.rope.len_lines().saturating_sub(1)));
        let rows = wrap_line(doc, l, wrap, tab).len().max(1) as f32;
        let at = (line - l as f32).clamp(0.0, 0.999) * rows;
        doc.scroll_line = l;
        doc.scroll_row = at as usize;
        self.scroll_px = (at.fract() - part * visible as f32) * line_h;
        let n = doc.rope.len_lines();
        scroll_rows_by_px(self, doc, wrap, tab, line_h, n);
    }

    /// What is on the screen, and where the cursor is, for screen readers.
    fn tell_readers(&self, ui: &Ui, doc: &Document, rows: &[Row], at: Pos2, cfg: &EditorConfig) {
        use egui::text_selection::{CCursorRange, accesskit_text::update_accesskit_for_text_widget};
        let ctx = ui.ctx();
        let name = format!("Text of {}", doc.title());
        let on = ctx.accesskit_node_builder(self.id, |b| {
            b.set_role(egui::accesskit::Role::MultilineTextInput);
            b.set_label(name);
            if doc.locked() {
                b.set_read_only();
            }
        });
        // Nobody is listening.
        if on.is_none() {
            return;
        }
        let mut text = String::new();
        let mut n = 0;
        let mut ends = [None; 2];
        for r in rows {
            // Of a very long line only the part around the cursor.
            const MOST: usize = 2000;
            let inside = |p: usize| p >= r.start && (p < r.end || p == r.end && r.last);
            let start = if inside(doc.cursor) { r.start.max(doc.cursor.saturating_sub(MOST / 2)) } else { r.start };
            let end = r.end.min(start + MOST);
            for (p, to) in [doc.anchor, doc.cursor].into_iter().zip(&mut ends) {
                if inside(p) {
                    *to = Some(n + p.clamp(start, end) - start);
                }
            }
            text.extend(doc.rope.slice(start..end).chars());
            n += end - start;
            if r.last {
                text.push('\n');
                n += 1;
            }
        }
        let galley = ui.painter().layout_no_wrap(text, FontId::new(cfg.font_size, FontFamily::Monospace), Color32::WHITE);
        let range = ends[1].map(|c| CCursorRange::two(egui::text::CCursor::new(ends[0].unwrap_or(c)), egui::text::CCursor::new(c)));
        update_accesskit_for_text_widget(ctx, self.id, range, egui::emath::TSTransform::from_translation(at.to_vec2()), &galley);
    }

    /// The cursor is in the window.
    pub fn shows_cursor(&self, doc: &Document) -> bool {
        let l = doc.line_of(doc.cursor);
        l >= doc.scroll_line && l <= doc.scroll_line + self.view.3
    }

    /// The last line of the text is on the screen.
    pub fn at_end(&self, doc: &Document) -> bool {
        doc.rope.len_lines() <= self.view.3 || self.line_shown(doc).1 >= 0.999
    }

    pub fn focus(&self, ctx: &egui::Context) {
        // Asking again would forget that Tab belongs to the text.
        ctx.memory_mut(|m| {
            if !m.has_focus(self.id) {
                m.request_focus(self.id);
            }
        });
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        doc: &mut Document,
        cfg: &EditorConfig,
        theme: &Theme,
        matches: Matches<'_>,
    ) -> EditorResponse {
        doc.settled();
        let rect = ui.available_rect_before_wrap();
        let response = ui.interact(rect, self.id, Sense::click_and_drag());
        let ctx = ui.ctx().clone();
        let focused = response.has_focus();
        if focused {
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    self.id,
                    EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true },
                )
            });
        }

        let font = FontId::new(cfg.font_size, FontFamily::Monospace);
        let (char_w, glyph_h) = ctx.fonts_mut(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        let line_h = (cfg.font_size * cfg.line_height).round().max(glyph_h);
        let tab = cfg.tab_width.max(1);

        let n_lines = doc.rope.len_lines();
        let gutter_w = if cfg.line_numbers {
            let digits = (n_lines.max(1) as f64).log10().floor() as usize + 1;
            (digits.max(3) as f32) * char_w + 28.0
        } else {
            12.0
        };
        let scrollbar_w = 12.0;
        let text_rect = Rect::from_min_max(pos2(rect.left() + gutter_w, rect.top()), pos2(rect.right() - scrollbar_w, rect.bottom()));
        let pad_left = 4.0;
        let wrap_cols = if cfg.word_wrap { Some(((text_rect.width() - pad_left - 8.0) / char_w).floor().max(8.0) as usize) } else { None };
        if wrap_cols.is_some() {
            doc.scroll_x = 0.0;
        }
        let visible_rows = ((rect.height() / line_h).floor() as usize).max(1);

        self.view = (line_h, wrap_cols, tab, visible_rows);

        // ---------------------------------------------------------- input
        let mut changed_text = false;
        if focused {
            changed_text |= self.handle_keys(&ctx, doc, cfg, wrap_cols, visible_rows, tab);
        }
        // The file may have become shorter since the last frame.
        let n_lines = doc.rope.len_lines();
        if doc.scroll_line >= n_lines {
            doc.scroll_line = n_lines - 1;
            doc.scroll_row = 0;
        }
        // What the cursor is in is never hidden, nor what is selected with it.
        if !doc.folds.is_empty() {
            for c in doc.carets().0 {
                let l = doc.line_of(c.cursor);
                if doc.folds.hiding(l).is_some() {
                    doc.folds.show(l);
                }
            }
            let top = doc.folds.shown(doc.scroll_line);
            if top != doc.scroll_line {
                (doc.scroll_line, doc.scroll_row) = (top, 0);
            }
        }
        self.handle_scroll(&ctx, &response, doc, cfg, wrap_cols, tab, line_h, char_w, n_lines);

        // Mouse selection needs row layout, so do it after layout below.
        let n_lines = doc.rope.len_lines();
        doc.scroll_line = doc.scroll_line.min(n_lines.saturating_sub(1));

        if doc.scroll_to_cursor {
            self.reveal_cursor(doc, wrap_cols, tab, visible_rows, text_rect.width() - pad_left, char_w);
            doc.scroll_to_cursor = false;
        }
        if doc.cursor != self.last_cursor || changed_text || (focused && ctx.input(|i| !i.events.is_empty())) {
            self.blink_epoch = Instant::now();
            self.last_cursor = doc.cursor;
        }

        // ---------------------------------------------------------- layout
        let mut rows: Vec<Row> = Vec::with_capacity(visible_rows + 2);
        {
            let mut line = doc.scroll_line;
            let mut skip = doc.scroll_row;
            while rows.len() < visible_rows + 2 && line < n_lines {
                let starts = wrap_line(doc, line, wrap_cols, tab);
                let line_end = doc.line_end(line);
                let count = starts.len();
                for (i, &(s, sc)) in starts.iter().enumerate() {
                    if i < skip {
                        continue;
                    }
                    let e = if i + 1 < count { starts[i + 1].0 } else { line_end };
                    rows.push(Row { line, start: s, end: e, start_col: sc, first: i == 0, last: i + 1 == count });
                    if rows.len() >= visible_rows + 2 {
                        break;
                    }
                }
                skip = 0;
                line = doc.folds.down(line);
            }
        }
        let top = rect.top() - self.scroll_px;
        let row_y = |i: usize| top + i as f32 * line_h;
        let x0 = text_rect.left() + pad_left - doc.scroll_x;

        // Mouse: click, double-click, triple-click and drag.
        self.handle_mouse(&ctx, &response, doc, &rows, rect, text_rect, top, line_h, x0, char_w, tab, wrap_cols);

        self.shown = (rows.clone(), top, x0, char_w);

        // Syntax spans for the visible lines.
        let first_line = rows.first().map_or(0, |r| r.line);
        let last_line = rows.last().map_or(0, |r| r.line) + 1;
        let deadline = Instant::now() + Duration::from_millis(12);
        let (spans, pending) = doc.hl.spans(&doc.rope, first_line, last_line, deadline);
        if pending {
            ctx.request_repaint();
        }

        // ---------------------------------------------------------- paint
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, CornerRadius::ZERO, theme.editor_bg);
        let text_painter = ui.painter_at(text_rect);
        let (sel_a, sel_b) = doc.selection();
        let cursor_line = doc.line_of(doc.cursor);

        let col_x = |col: usize, row: &Row| x0 + (col - row.start_col) as f32 * char_w;
        // Display column of a char index inside a row's line.
        let col_of = |doc: &Document, row: &Row, pos: usize| -> usize {
            if pos <= row.start { row.start_col } else { col_at(doc, row.line, pos, tab) }
        };
        // The chars of each row that can be seen: all, unless it is a long
        // line reaching past the sides.
        let first_col = (doc.scroll_x / char_w).floor().max(0.0) as usize;
        let last_col = first_col + (text_rect.width() / char_w).ceil() as usize + 2;
        let seen: Vec<(usize, usize)> = rows
            .iter()
            .map(|r| {
                if wrap_cols.is_some() || r.end - r.start <= LONG_LINE {
                    return (r.start, r.end);
                }
                let from = r.start + stop_before(doc, r.line, first_col, tab).chars;
                let to = r.start + stop_before(doc, r.line, last_col, tab).chars + STOP;
                (from, to.min(r.end))
            })
            .collect();

        // Current line.
        if cfg.highlight_current_line && sel_a == sel_b {
            for (i, r) in rows.iter().enumerate() {
                if r.line == cursor_line {
                    let y = row_y(i);
                    painter.rect_filled(Rect::from_min_size(pos2(rect.left(), y), vec2(rect.width(), line_h)), CornerRadius::ZERO, theme.current_line);
                }
            }
        }

        // Background ranges: search matches, word highlights, selection.
        let paint_in_row = |i: usize, a: usize, b: usize, color: Color32, round: bool| {
            let r = &rows[i];
            let (from, to) = seen[i];
            let row_end_incl = if r.last && to == r.end { r.end + 1 } else { to };
            if b <= from || a >= row_end_incl || (a == b) {
                return;
            }
            let xs = col_x(col_of(doc, r, a.max(from)), r);
            let mut xe = col_x(col_of(doc, r, b.min(to)), r);
            if b > r.end && r.last {
                xe += char_w * 0.6; // selected newline
            }
            if xe > xs {
                let rr = Rect::from_min_max(pos2(xs, row_y(i)), pos2(xe, row_y(i) + line_h));
                text_painter.rect_filled(rr, if round { CornerRadius::same(3) } else { CornerRadius::ZERO }, color);
            }
        };
        let paint_range = |a: usize, b: usize, color: Color32, round: bool| {
            // Only the rows it touches.
            let first = rows.partition_point(|r| r.end < a);
            for i in first..rows.len() {
                if rows[i].start >= b {
                    break;
                }
                paint_in_row(i, a, b, color, round);
            }
        };

        if !matches.ranges.is_empty() {
            for (i, &(from, to)) in seen.iter().enumerate() {
                let first = matches.ranges.partition_point(|m| m.1 <= from);
                for (k, &(a, b)) in matches.ranges[first..].iter().enumerate() {
                    if a > to {
                        break;
                    }
                    let current = matches.current == Some(first + k);
                    paint_in_row(i, a, b, if current { theme.find_match_current } else { theme.find_match }, true);
                }
            }
        }

        // Smart highlight: other occurrences of the selected word.
        if cfg.smart_highlight && sel_b > sel_a && sel_b - sel_a <= 200 && doc.line_of(sel_a) == doc.line_of(sel_b) {
            let needle = doc.selected_text();
            if !needle.trim().is_empty() {
                let inside = |c: char| is_word(c) || is_accent(c);
                let whole = needle.chars().all(inside) && needle.starts_with(is_word);
                let nlen = needle.chars().count();
                let mut next = 0;
                while next < rows.len() {
                    // All rows of one line; of a long line only what is seen.
                    let l = rows[next].line;
                    let count = rows[next..].iter().take_while(|r| r.line == l).count();
                    let (from, to) = (seen[next].0, seen[next + count - 1].1);
                    next += count;
                    let ls = from.saturating_sub(nlen).max(doc.line_start(l));
                    let text: String = doc.rope.slice(ls..(to + nlen).min(doc.line_end(l))).to_string();
                    let mut char_pos = 0usize;
                    let mut byte_pos = 0usize;
                    while let Some(off) = text[byte_pos..].find(&needle) {
                        char_pos += text[byte_pos..byte_pos + off].chars().count();
                        byte_pos += off;
                        let a = ls + char_pos;
                        let ok = !whole
                            || ((a == 0 || !doc.char_at(a - 1).is_some_and(inside)) && !doc.char_at(a + nlen).is_some_and(inside));
                        if ok && a != sel_a {
                            paint_range(a, a + nlen, theme.word_highlight, true);
                        }
                        byte_pos += needle.len();
                        char_pos += nlen;
                    }
                }
            }
        }

        if sel_b > sel_a {
            let color = if focused { theme.selection } else { theme.selection_inactive };
            paint_range(sel_a, sel_b, color, false);
        }
        for c in &doc.extra {
            let (a, b) = c.range();
            paint_range(a, b, if focused { theme.selection } else { theme.selection_inactive }, false);
        }

        // Matching brackets.
        if let Some((a, b)) = bracket_at_cursor(doc, tab) {
            for p in [a, b] {
                for (i, r) in rows.iter().enumerate() {
                    if p >= r.start && p < r.end.max(r.start + 1) {
                        let x = col_x(col_of(doc, r, p), r);
                        let rr = Rect::from_min_size(pos2(x, row_y(i) + 1.0), vec2(char_w, line_h - 2.0));
                        text_painter.rect_stroke(rr, CornerRadius::same(2), Stroke::new(1.0, theme.bracket), egui::StrokeKind::Inside);
                    }
                }
            }
        }

        // Text.
        let text_y_off = ((line_h - glyph_h) / 2.0).round();
        let ws_color = theme.whitespace;
        let right_edge = text_rect.right();
        let mut widest: f32 = 0.0;
        for (i, r) in rows.iter().enumerate() {
            let y = row_y(i);
            let line_spans = spans.get(r.line - first_line).cloned().flatten();
            let line_start = doc.line_start(r.line);
            // Chars left of a scrolled view are skipped.
            let from = seen[i].0;
            // Byte offset of that place within its line, for span lookup.
            let mut byte = if from > line_start { doc.rope.char_to_byte(from) - doc.rope.char_to_byte(line_start) } else { 0 };
            let mut span_idx = 0usize;
            let mut col = col_of(doc, r, from);

            // Indent guides on the first row of a line.
            if cfg.indent_guides && r.first {
                let mut lead = 0usize;
                for c in doc.rope.chars_at(r.start).take(400) {
                    match c {
                        ' ' => lead += 1,
                        '\t' => lead += tab - lead % tab,
                        _ => break,
                    }
                }
                let mut g = tab;
                while g < lead {
                    let x = (x0 + g as f32 * char_w).round() + 0.5;
                    text_painter.line_segment([pos2(x, y), pos2(x, y + line_h)], Stroke::new(1.0, theme.whitespace.gamma_multiply(0.6)));
                    g += tab;
                }
            }

            let mut run = String::new();
            let mut run_col = col;
            let mut run_role = 0u8;
            let flush = |run: &mut String, run_col: usize, role: u8| {
                if run.is_empty() {
                    return;
                }
                let x = x0 + (run_col - r.start_col) as f32 * char_w;
                let w = run.chars().count() as f32 * char_w;
                if x + w >= text_rect.left() - char_w && x <= right_edge {
                    let mut job = LayoutJob::single_section(
                        std::mem::take(run),
                        TextFormat {
                            font_id: font.clone(),
                            color: theme.syntax[role as usize],
                            italics: theme.italic[role as usize],
                            ..Default::default()
                        },
                    );
                    job.wrap.max_width = f32::INFINITY;
                    let galley = text_painter.layout_job(job);
                    text_painter.galley(pos2(x, y + text_y_off), galley, theme.text);
                } else {
                    run.clear();
                }
            };

            let mut it = doc.rope.chars_at(from);
            let mut idx = from;
            while idx < r.end {
                let c = it.next().unwrap_or(' ');
                idx += 1;
                let clen = c.len_utf8();
                // Role from spans (byte based).
                let mut role = Role::Text as u8;
                if let Some(sp) = &line_spans {
                    while span_idx < sp.len() && (sp[span_idx].end as usize) <= byte {
                        span_idx += 1;
                    }
                    if let Some(s) = sp.get(span_idx) {
                        if (s.start as usize) <= byte {
                            role = s.role;
                        }
                    }
                }
                byte += clen;
                let w = char_cols(c, col, tab);
                let x = x0 + (col - r.start_col) as f32 * char_w;
                if x > right_edge && wrap_cols.is_none() {
                    break;
                }
                if is_mark(c) && !run.is_empty() {
                    run.push(c);
                    continue;
                }
                // Fonts used only for some symbols have widths of their own.
                let odd = |c: char| !c.is_ascii() && !is_joining(c) && (ctx.fonts_mut(|f| f.glyph_width(&font, c)) - char_w).abs() > 0.05 * char_w;
                if c == '\t' || c == ' ' || is_control(c) || is_special(c) || odd(c) {
                    flush(&mut run, run_col, run_role);
                    let cell = Rect::from_min_size(pos2(x, y), vec2(w as f32 * char_w, line_h));
                    if c == '\t' {
                        if cfg.show_whitespace {
                            let cy = y + line_h / 2.0;
                            text_painter.line_segment([pos2(x + 2.0, cy), pos2(cell.right() - 3.0, cy)], Stroke::new(1.0, ws_color));
                            text_painter.line_segment([pos2(cell.right() - 6.0, cy - 3.0), pos2(cell.right() - 3.0, cy)], Stroke::new(1.0, ws_color));
                            text_painter.line_segment([pos2(cell.right() - 6.0, cy + 3.0), pos2(cell.right() - 3.0, cy)], Stroke::new(1.0, ws_color));
                        }
                    } else if c == ' ' {
                        if cfg.show_whitespace {
                            text_painter.circle_filled(cell.center(), 1.2, ws_color);
                        }
                    } else if is_control(c) {
                        let label = control_name(c);
                        let bw = (label.len() as f32 * char_w * 0.62).max(char_w);
                        let br = Rect::from_center_size(pos2(x + bw / 2.0, cell.center().y), vec2(bw, line_h * 0.72));
                        text_painter.rect_filled(br, CornerRadius::same(3), theme.syntax[Role::Invalid as usize].gamma_multiply(0.35));
                        text_painter.text(br.center(), Align2::CENTER_CENTER, label, FontId::monospace(cfg.font_size * 0.6), theme.text);
                    } else if x + cell.width() >= text_rect.left() && x <= right_edge {
                        let mut s = c.to_string();
                        while idx < r.end && let Some(m) = it.clone().next().filter(|m| is_mark(*m)) {
                            s.push(m);
                            it.next();
                            idx += 1;
                            byte += m.len_utf8();
                        }
                        let color = theme.syntax[role as usize];
                        let mut galley = text_painter.layout_no_wrap(s.clone(), font.clone(), color);
                        let mut y = y;
                        if w > 0 && galley.size().x > cell.width() * 1.2 {
                            let small = FontId::new((cfg.font_size * cell.width() / galley.size().x).max(1.0), FontFamily::Monospace);
                            let full = galley.size().y;
                            galley = text_painter.layout_no_wrap(s, small, color);
                            y += (full - galley.size().y) / 2.0;
                        }
                        let gx = cell.center().x - galley.size().x / 2.0;
                        text_painter.galley(pos2(gx, y + text_y_off), galley, theme.text);
                    }
                    col += w;
                    run_col = col;
                    continue;
                }
                if role != run_role && !run.is_empty() {
                    flush(&mut run, run_col, run_role);
                    run_col = col;
                }
                if run.is_empty() {
                    run_col = col;
                }
                run_role = role;
                run.push(c);
                col += w;
            }
            flush(&mut run, run_col, run_role);
            if cfg.show_whitespace && r.last && idx == r.end && r.line + 1 < n_lines {
                let x = x0 + (col - r.start_col) as f32 * char_w;
                text_painter.text(pos2(x + 2.0, y + line_h / 2.0), Align2::LEFT_CENTER, "¬", font.clone(), ws_color);
            }
            if wrap_cols.is_none() {
                widest = widest.max((col - r.start_col) as f32 * char_w);
            }
        }
        self.max_row_width = if wrap_cols.is_none() { widest.max(doc.scroll_x + text_rect.width() * 0.5) } else { 0.0 };

        for (i, r) in rows.iter().enumerate().filter(|(_, r)| r.last) {
            if doc.folds.at(r.line).is_some() {
                let x = col_x(col_of(doc, r, r.end), r) + char_w;
                let b = Rect::from_center_size(pos2(x + char_w * 1.5, row_y(i) + line_h / 2.0), vec2(char_w * 3.0, line_h * 0.55));
                text_painter.rect_filled(b, CornerRadius::same(4), theme.pressed);
                for k in [-0.7, 0.0, 0.7] {
                    text_painter.circle_filled(b.center() + vec2(k * char_w, 0.0), 1.3, theme.text_dim);
                }
            }
        }

        // Cursor.
        // Blink: on 0.6 s, off 0.5 s. Stop (solid cursor) after 15 s without
        // input, and never blink in a background window, so idle costs nothing.
        let window_focused = ctx.input(|i| i.focused);
        let t = self.blink_epoch.elapsed().as_secs_f32();
        let phase = t % 1.1;
        let blinking = focused && window_focused && t < 15.0;
        let blink_on = !blinking || phase < 0.6;
        if blinking {
            let next = if phase < 0.6 { 0.6 - phase } else { 1.1 - phase };
            ctx.request_repaint_after(Duration::from_secs_f32(next + 0.005));
        } else if focused && window_focused && t < 15.5 {
            // One last frame to leave the cursor visible.
            ctx.request_repaint_after(Duration::from_secs_f32((15.0 - t).max(0.0) + 0.01));
        }
        let mut cursor_rect = None;
        for (i, r) in rows.iter().enumerate() {
            let in_row = doc.cursor >= r.start && (doc.cursor < r.end || (doc.cursor == r.end && r.last));
            if in_row {
                let x = col_x(col_of(doc, r, doc.cursor), r);
                let y = row_y(i);
                let cr = if doc.overwrite {
                    Rect::from_min_size(pos2(x, y + line_h - 3.0), vec2(char_w, 2.0))
                } else {
                    Rect::from_min_size(pos2(x - 1.0, y + 2.0), vec2(2.0, line_h - 4.0))
                };
                cursor_rect = Some(cr);
                if focused && blink_on {
                    text_painter.rect_filled(cr, CornerRadius::same(1), theme.accent);
                }
                break;
            }
        }
        if focused && blink_on && !doc.extra.is_empty() {
            for (i, r) in rows.iter().enumerate() {
                for c in &doc.extra {
                    let p = c.cursor;
                    if p >= r.start && (p < r.end || p == r.end && r.last) {
                        let x = col_x(col_of(doc, r, p), r);
                        text_painter.rect_filled(Rect::from_min_size(pos2(x - 1.0, row_y(i) + 2.0), vec2(2.0, line_h - 4.0)), CornerRadius::same(1), theme.accent);
                    }
                }
            }
        }
        self.cursor_at = cursor_rect;
        self.tell_readers(ui, doc, &rows, pos2(text_rect.left(), row_y(0)), cfg);
        if !focused {
            self.composing.clear();
        }
        // The cursor went elsewhere, or it is another file: this is over.
        if !self.composing.is_empty() && self.composed_at != (doc.id, doc.cursor) {
            self.composing.clear();
            ctx.memory_mut(|m| m.interrupt_ime());
        }
        if let (false, Some(cr)) = (self.composing.is_empty(), cursor_rect) {
            let text = text_painter.layout_no_wrap(self.composing.clone(), FontId::new(cfg.font_size, FontFamily::Monospace), theme.text);
            let r = Rect::from_min_size(pos2(cr.left(), cr.top() - 2.0), vec2(text.size().x, line_h));
            text_painter.rect_filled(r, CornerRadius::ZERO, theme.editor_bg);
            text_painter.galley(pos2(r.left(), r.center().y - text.size().y / 2.0), text, theme.text);
            text_painter.rect_filled(Rect::from_min_max(pos2(r.left(), r.bottom() - 2.0), r.max), CornerRadius::ZERO, theme.accent);
        }
        if focused {
            if let Some(cr) = cursor_rect {
                ctx.output_mut(|o| {
                    o.ime = Some(egui::output::IMEOutput {
                        purpose: Default::default(),
                        rect: text_rect,
                        cursor_rect: cr,
                        should_interrupt_composition: false,
                    })
                });
            }
        }

        // Gutter.
        let gutter = Rect::from_min_max(rect.min, pos2(text_rect.left(), rect.bottom()));
        painter.rect_filled(gutter, CornerRadius::ZERO, theme.editor_bg);
        if cfg.line_numbers {
            let num_font = FontId::new(cfg.font_size * 0.88, FontFamily::Monospace);
            for (i, r) in rows.iter().enumerate() {
                if !r.first {
                    continue;
                }
                let color = if r.line == cursor_line { theme.gutter_text_active } else { theme.gutter_text };
                painter.text(
                    pos2(gutter.right() - 14.0, row_y(i) + line_h / 2.0),
                    Align2::RIGHT_CENTER,
                    (r.line + 1).to_string(),
                    num_font.clone(),
                    color,
                );
            }
        }

        // Unsaved lines, those changed since the file was opened, bookmarks.
        let marks = |i: usize| Rect::from_min_size(pos2(gutter.left(), row_y(i)), vec2(3.0, line_h));
        if let Some((unsaved, since)) = doc.changes() {
            let done = theme.syntax[Role::Inserted as usize].gamma_multiply(0.7);
            for (i, r) in rows.iter().enumerate() {
                let color = if unsaved.has(r.line) {
                    theme.accent
                } else if since.has(r.line) {
                    done
                } else {
                    let gone = |c: &crate::marks::Changes| c.removed.binary_search(&r.line).is_ok();
                    if r.first && (gone(unsaved) || gone(since)) {
                        let m = marks(i);
                        painter.rect_filled(Rect::from_center_size(m.left_top() + vec2(4.0, 0.0), vec2(8.0, 3.0)), CornerRadius::same(1), if gone(unsaved) { theme.accent } else { done });
                    }
                    continue;
                };
                painter.rect_filled(marks(i), CornerRadius::ZERO, color);
            }
        }
        if cfg.line_numbers {
            let over = response.hover_pos().is_some_and(|p| p.x < text_rect.left());
            for (i, r) in rows.iter().enumerate().filter(|(_, r)| r.first) {
                let y = row_y(i) + line_h / 2.0;
                if doc.bookmarks.binary_search(&r.line).is_ok() {
                    painter.circle_filled(pos2(gutter.left() + 9.0, y), 3.5, theme.accent);
                }
                let folded = doc.folds.at(r.line).is_some();
                if (folded || over) && self.can_fold(doc, r.line, tab) {
                    let c = pos2(gutter.right() - FOLD_W / 2.0 + 1.0, y);
                    let s = (line_h * 0.16).min(4.0);
                    let p = if folded { [vec2(-s / 2.0, -s), vec2(s / 2.0, 0.0), vec2(-s / 2.0, s)] } else { [vec2(-s, -s / 2.0), vec2(0.0, s / 2.0), vec2(s, -s / 2.0)] };
                    painter.line(p.iter().map(|v| c + *v).collect(), Stroke::new(1.5, if folded { theme.accent } else { theme.text_dim }));
                }
            }
        }

        // Scrollbars.
        self.paint_scrollbars(&ctx, ui, doc, rect, text_rect, theme, n_lines, visible_rows, wrap_cols.is_none());

        if response.hovered() {
            ctx.set_cursor_icon(if ctx.pointer_hover_pos().is_some_and(|p| p.x < text_rect.left() || p.x > text_rect.right()) {
                egui::CursorIcon::Default
            } else {
                egui::CursorIcon::Text
            });
        }

        // Zoom with ctrl+wheel is applied by the app (it owns the config).
        EditorResponse { response, focused }
    }

    fn paint_scrollbars(
        &mut self,
        ctx: &egui::Context,
        ui: &Ui,
        doc: &mut Document,
        rect: Rect,
        text_rect: Rect,
        theme: &Theme,
        n_lines: usize,
        visible_rows: usize,
        horizontal: bool,
    ) {
        let painter = ui.painter_at(rect);
        let track = Rect::from_min_max(pos2(rect.right() - 12.0, rect.top()), rect.max);
        let total = (n_lines + visible_rows.saturating_sub(2)).max(1) as f32;
        if n_lines > 1 {
            let frac_vis = (visible_rows as f32 / total).clamp(0.0, 1.0);
            let thumb_h = (track.height() * frac_vis).max(28.0).min(track.height());
            let pos = doc.scroll_line as f32 / (total - visible_rows as f32).max(1.0);
            let thumb_y = track.top() + (track.height() - thumb_h) * pos.clamp(0.0, 1.0);
            let id = self.id.with("vscroll");
            let resp = ui.interact(track, id, Sense::click_and_drag());
            let hot = resp.hovered() || resp.dragged();
            let thumb = Rect::from_min_size(pos2(track.left() + if hot { 2.0 } else { 4.0 }, thumb_y), vec2(if hot { 8.0 } else { 5.0 }, thumb_h));
            if frac_vis < 1.0 {
                painter.rect_filled(thumb, CornerRadius::same(4), theme.text_dim.gamma_multiply(if hot { 0.55 } else { 0.3 }));
            }
            if let Some(p) = resp.interact_pointer_pos() {
                if resp.drag_started() || resp.clicked() {
                    self.scrollbar_drag = Some((doc.id, if thumb.contains(p) { p.y - thumb_y } else { thumb_h / 2.0 }));
                }
                if let Some((_, off)) = self.scrollbar_drag.filter(|d| d.0 == doc.id) {
                    let t = ((p.y - off - track.top()) / (track.height() - thumb_h).max(1.0)).clamp(0.0, 1.0);
                    doc.scroll_line = (t * (total - visible_rows as f32).max(0.0)).round() as usize;
                    doc.scroll_row = 0;
                    self.scroll_px = 0.0;
                    ctx.request_repaint();
                }
            }
            if !resp.dragged() && !resp.clicked() {
                self.scrollbar_drag = None;
            }
        }
        if horizontal && self.max_row_width > text_rect.width() - 20.0 {
            let content = self.max_row_width + text_rect.width() * 0.3;
            let htrack = Rect::from_min_max(pos2(text_rect.left(), rect.bottom() - 10.0), pos2(text_rect.right(), rect.bottom()));
            let frac = (text_rect.width() / content).clamp(0.05, 1.0);
            let tw = htrack.width() * frac;
            let tx = htrack.left() + (doc.scroll_x / (content - text_rect.width()).max(1.0)).clamp(0.0, 1.0) * (htrack.width() - tw);
            let resp = ui.interact(htrack, self.id.with("hscroll"), Sense::click_and_drag());
            let hot = resp.hovered() || resp.dragged();
            let thumb = Rect::from_min_size(pos2(tx, htrack.top() + if hot { 1.0 } else { 4.0 }), vec2(tw, if hot { 8.0 } else { 5.0 }));
            painter.rect_filled(thumb, CornerRadius::same(4), theme.text_dim.gamma_multiply(if hot { 0.55 } else { 0.3 }));
            if let Some(p) = resp.interact_pointer_pos() {
                if resp.drag_started() || resp.clicked() {
                    self.hscroll_drag = Some((doc.id, if thumb.contains(p) { p.x - tx } else { tw / 2.0 }));
                }
                if let Some((_, off)) = self.hscroll_drag.filter(|d| d.0 == doc.id) {
                    let t = ((p.x - off - htrack.left()) / (htrack.width() - tw).max(1.0)).clamp(0.0, 1.0);
                    doc.scroll_x = t * (content - text_rect.width()).max(0.0);
                }
            }
            if !resp.dragged() && !resp.clicked() {
                self.hscroll_drag = None;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_scroll(
        &mut self,
        ctx: &egui::Context,
        response: &Response,
        doc: &mut Document,
        cfg: &EditorConfig,
        wrap_cols: Option<usize>,
        tab: usize,
        line_h: f32,
        char_w: f32,
        n_lines: usize,
    ) {
        if !response.contains_pointer() {
            return;
        }
        let (delta, zoom, mods) = ctx.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.modifiers));
        if (zoom - 1.0).abs() > 1e-3 {
            self.zoom_delta += zoom - 1.0;
            return;
        }
        if mods.command {
            return;
        }
        let (mut dx, dy) = (delta.x, delta.y);
        if mods.shift && dx == 0.0 {
            dx = dy;
        } else if dy != 0.0 {
            self.scroll_px -= dy;
            scroll_rows_by_px(self, doc, wrap_cols, tab, line_h, n_lines);
        }
        if dx != 0.0 && wrap_cols.is_none() {
            doc.scroll_x = (doc.scroll_x - dx).max(0.0).min(self.max_row_width.max(0.0));
        }
        let _ = (cfg, char_w);
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_mouse(
        &mut self,
        ctx: &egui::Context,
        response: &Response,
        doc: &mut Document,
        rows: &[Row],
        rect: Rect,
        text_rect: Rect,
        top: f32,
        line_h: f32,
        x0: f32,
        char_w: f32,
        tab: usize,
        wrap_cols: Option<usize>,
    ) {
        // The right button leaves a selection it is pressed on alone.
        if let Some(p) = ctx.input(|i| i.pointer.secondary_pressed().then(|| i.pointer.interact_pos()).flatten()).filter(|p| response.hovered() && p.x < text_rect.right()) {
            response.request_focus();
            self.touched = true;
            let at = hit_test(doc, rows, p, top, line_h, x0, char_w, tab, false);
            if !doc.carets().0.iter().map(Caret::range).any(|(a, b)| a < b && a <= at && at <= b) {
                doc.set_cursor(at, false);
                doc.goal_col = None;
                doc.scroll_to_cursor = false;
            }
        }
        let (pressed, down, last, mods, now) = ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos(), i.modifiers, i.time));
        let Some(last) = last else { return };
        // Where the button went down or up in this frame.
        let button_at = |down: bool| {
            ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } if *pressed == down => Some(*pos),
                    _ => None,
                })
            })
        };
        // The column in the line, also in a wrapped row further on.
        let column = |pos: egui::Pos2| {
            let i = ((pos.y - top) / line_h).max(0.0) as usize;
            let from = rows.get(i.min(rows.len().saturating_sub(1))).map_or(0, |r| r.start_col);
            from + ((pos.x - x0) / char_w).round().max(0.0) as usize
        };
        let mut pos = last;
        if pressed {
            // It may have moved on within the same frame.
            pos = button_at(true).unwrap_or(last);
            let (at, place, n) = self.last_press;
            let again = now - at < 0.4 && place.distance(pos) < 6.0;
            self.last_press = (now, pos, if again { n % 3 + 1 } else { 1 });
            self.moved = false;
            self.sliding = ctx.input(|i| i.smooth_scroll_delta() != egui::Vec2::ZERO);
        }
        let clicks = self.last_press.2;
        let state = |doc: &Document| DragState { doc: doc.id, revision: doc.revision, anchor: doc.anchor, cursor: doc.cursor, text: text_rect, cell: vec2(char_w, line_h), wrap: wrap_cols };
        // Typing, a command, another tab, a file read again, the page in
        // between: what the mouse began is over.
        if self.drag_left.take() != Some(state(doc)) {
            self.drag = None;
        }
        if pressed && response.hovered() && pos.x < text_rect.right() {
            response.request_focus();
            self.touched = true;
            let p = hit_test(doc, rows, pos, top, line_h, x0, char_w, tab, false);
            let row = rows.get(((pos.y - top) / line_h).max(0.0) as usize).copied();
            let folded = row.filter(|r| r.last && doc.folds.at(r.line).is_some());
            if let Some(r) = row.filter(|r| r.first && pos.x < text_rect.left() && pos.x > text_rect.left() - FOLD_W && self.can_fold(doc, r.line, tab)) {
                toggle_fold(doc, r.line, tab);
            } else if let Some(r) = folded.filter(|r| {
                let end = x0 + (col_at(doc, r.line, r.end, tab) - r.start_col) as f32 * char_w;
                pos.x > end + char_w * 0.5 && pos.x < end + char_w * 4.5
            }) {
                doc.folds.unfold(r.line);
            } else if pos.x < text_rect.left() {
                // Gutter: select whole lines.
                let l = doc.line_of(p);
                let from = if mods.shift { first_line_of_selection(doc) } else { l };
                select_lines(doc, from, l);
                self.drag = Some(DragMode::Line(from));
            } else if mods.alt && mods.shift && !mods.command {
                // From the cursor to here.
                let l = doc.line_of(doc.cursor);
                let from = match self.block {
                    Some((id, rev, anchor, cursor, n, from)) if (id, rev, anchor, cursor, n) == (doc.id, doc.revision, doc.anchor, doc.cursor, doc.extra.len()) => from,
                    _ => (l, col_at(doc, l, doc.cursor, tab)),
                };
                self.drag = Some(DragMode::Block(from.0, from.1));
                self.cut_short = !select_block(doc, from, (doc.line_of(p), column(pos)), tab);
            } else if mods.alt && !mods.command {
                // Another cursor; dragged on, a block of columns.
                self.drag = Some(DragMode::Block(doc.line_of(p), column(pos)));
                doc.toggle_caret(p);
            } else if clicks == 3 {
                let l = doc.line_of(p);
                let s = doc.line_start(l);
                let e = doc.line_start(l + 1).min(doc.len_chars());
                doc.select(s, e);
                self.drag = Some(DragMode::Line(l));
            } else if clicks == 2 {
                let (a, b) = doc.word_at(p);
                doc.select(a, b);
                self.drag = Some(DragMode::Word(a, b));
            } else {
                doc.set_cursor(p, mods.shift);
                doc.goal_col = None;
                self.drag = Some(DragMode::Char);
            }
            doc.scroll_to_cursor = false;
            self.blink_epoch = Instant::now();
        }
        pos = if down { last } else { button_at(false).unwrap_or(last) };
        // Also in the frame in which the button is let go: it may have moved.
        if self.drag.is_some() && (!pressed || self.last_press.1 != pos) {
            // Dragged past the end of a wrapped row, its last char is selected
            // too. A mere click must not do that while the button is down.
            self.moved |= self.last_press.1.distance(pos) > 4.0;
            let moved = self.moved;
            let p = hit_test(doc, rows, pos, top, line_h, x0, char_w, tab, moved);
            self.sliding &= !moved && (pressed || !ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::MouseWheel { .. }))));
            match self.drag.filter(|_| !self.sliding) {
                Some(DragMode::Char) => {
                    doc.cursor = p;
                }
                Some(DragMode::Word(a, b)) => {
                    let (wa, wb) = doc.word_at(p);
                    if p < a {
                        doc.anchor = b;
                        doc.cursor = wa;
                    } else {
                        doc.anchor = a;
                        doc.cursor = wb.max(b);
                    }
                }
                Some(DragMode::Line(l0)) => {
                    let l = doc.line_of(p);
                    select_lines(doc, l0, l);
                }
                Some(DragMode::Block(l, c)) if moved => self.cut_short = !select_block(doc, (l, c), (doc.line_of(p), column(pos)), tab),
                Some(DragMode::Block(..)) => {}
                None => {}
            }
            doc.scroll_to_cursor = false;
            // Auto-scroll when dragging past the edges, as far as there is text.
            if moved && down {
                let n_lines = doc.rope.len_lines();
                let end_seen = rows.last().is_some_and(|r| r.last && doc.folds.down(r.line) >= n_lines) && top + rows.len() as f32 * line_h <= rect.bottom();
                if pos.y < rect.top() + 4.0 {
                    self.scroll_px -= line_h * 0.5;
                    scroll_rows_by_px(self, doc, wrap_cols, tab, line_h, n_lines);
                    ctx.request_repaint();
                } else if pos.y > rect.bottom() - 4.0 && !end_seen {
                    self.scroll_px += line_h * 0.5;
                    scroll_rows_by_px(self, doc, wrap_cols, tab, line_h, n_lines);
                    ctx.request_repaint();
                }
                let furthest = self.max_row_width - text_rect.width() * 0.7;
                if pos.x > text_rect.right() - 4.0 && wrap_cols.is_none() && doc.scroll_x < furthest {
                    doc.scroll_x += char_w;
                    ctx.request_repaint();
                } else if pos.x < text_rect.left() + 4.0 && doc.scroll_x > 0.0 {
                    doc.scroll_x = (doc.scroll_x - char_w).max(0.0);
                    ctx.request_repaint();
                }
            }
            self.blink_epoch = Instant::now();
        }
        if let Some(DragMode::Block(l, c)) = self.drag {
            self.block = Some((doc.id, doc.revision, doc.anchor, doc.cursor, doc.extra.len(), (l, c)));
        }
        if !down {
            self.drag = None;
        }
        self.drag_left = self.drag.map(|_| state(doc));
    }

    /// The place in the text at a point of the window.
    pub fn place_at(&self, doc: &Document, pos: Pos2, tab: usize) -> Option<usize> {
        let (rows, top, x0, char_w) = &self.shown;
        let ok = rows.last().is_some_and(|r| r.end <= doc.len_chars());
        ok.then(|| hit_test(doc, rows, pos, *top, self.view.0, *x0, *char_w, tab, false))
    }

    fn can_fold(&self, doc: &Document, line: usize, tab: usize) -> bool {
        doc.folds.at(line).is_some() || crate::marks::can_fold(&doc.rope, line, tab, headed(doc, line))
    }

    /// The text was not shown in this frame.
    pub fn hidden(&mut self) {
        self.drag = None;
    }

    /// Keyboard input. Returns true if the text changed.
    fn handle_keys(
        &mut self,
        ctx: &egui::Context,
        doc: &mut Document,
        cfg: &EditorConfig,
        wrap_cols: Option<usize>,
        visible_rows: usize,
        tab: usize,
    ) -> bool {
        let events = ctx.input(|i| i.events.clone());
        self.handle_events(ctx, doc, cfg, events, wrap_cols, visible_rows, tab)
    }

    /// Do again what was recorded.
    pub fn play(&mut self, ctx: &egui::Context, doc: &mut Document, cfg: &EditorConfig, event: Event) {
        let (_, wrap, tab, rows) = self.view;
        self.handle_events(ctx, doc, cfg, vec![event], wrap, rows, tab);
    }

    /// Lines a macro had from before it was recorded.
    pub fn paste_lines(&mut self, doc: &mut Document, t: &str) {
        let each = t.split_inclusive('\n').map(str::to_string).collect();
        paste(doc, t, Some(&Clip { text: t.into(), lines: true, parts: vec![each], own: false }));
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_events(&mut self, ctx: &egui::Context, doc: &mut Document, cfg: &EditorConfig, events: Vec<Event>, wrap_cols: Option<usize>, visible_rows: usize, tab: usize) -> bool {
        let mut changed = false;
        for ev in events {
            self.touched |= match &ev {
                Event::Text(_) | Event::Paste(_) | Event::Ime(egui::ImeEvent::Commit(_)) => true,
                Event::Key { key: Key::ArrowUp | Key::ArrowDown, pressed, modifiers: m, .. } => *pressed && (!m.command || m.shift || m.alt),
                Event::Key { key: Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End | Key::PageUp | Key::PageDown | Key::Backspace | Key::Delete | Key::Enter | Key::Tab, pressed, .. } => *pressed,
                Event::Key { key: Key::A, pressed, modifiers: m, .. } => *pressed && m.command,
                _ => false,
            };
            if self.recording {
                use crate::macros::Step;
                let clip = self.clip.as_ref().filter(|c| matches!(&ev, Event::Paste(t) if c.text == t.replace("\r\n", "\n")));
                self.recorded.extend(match clip {
                    Some(c) if c.own => Some(Step::PasteOwn),
                    Some(c) if c.lines => Some(Step::PasteLines(c.text.clone())),
                    _ => Step::of(&ev),
                });
            }
            match ev {
                Event::Text(t) | Event::Ime(egui::ImeEvent::Commit(t)) if !doc.extra.is_empty() => {
                    self.composing.clear();
                    if !t.is_empty() && !doc.locked() {
                        doc.at_each(true, |d, _| crate::pairs::typed(d, cfg, &t));
                        changed = true;
                    }
                }
                Event::Text(t) => {
                    if !t.is_empty() && !doc.locked() {
                        crate::pairs::typed(doc, cfg, &t);
                        changed = true;
                    }
                }
                Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    self.composing = if doc.locked() { String::new() } else { text };
                    self.composed_at = (doc.id, doc.cursor);
                }
                Event::Ime(egui::ImeEvent::DeleteSurrounding { before_chars, after_chars }) => {
                    if !doc.locked() {
                        doc.at_each(true, |d, _| {
                            let (a, b) = (d.cursor.saturating_sub(before_chars), (d.cursor + after_chars).min(d.len_chars()));
                            if a < b {
                                d.transaction(|d| d.replace_range(a, b, ""));
                                d.set_cursor(a, false);
                                changed = true;
                            }
                        });
                    }
                }
                Event::Ime(egui::ImeEvent::Commit(t)) => {
                    self.composing.clear();
                    if !t.is_empty() && !doc.locked() {
                        doc.type_text(&t);
                        changed = true;
                    }
                }
                Event::Paste(t) => {
                    if !doc.locked() {
                        let t = t.replace("\r\n", "\n").replace('\r', "\n");
                        paste(doc, &t, self.clip.as_ref().filter(|c| c.text == t));
                        changed = true;
                    }
                }
                Event::Copy => {
                    if let Some(t) = copy_text(doc, cfg) {
                        self.clip = Some(Clip::of(doc, &t, false, self.recording));
                        ctx.copy_text(t);
                    }
                }
                Event::Cut => {
                    if let Some(t) = copy_text(doc, cfg) {
                        self.clip = Some(Clip::of(doc, &t, true, self.recording));
                        ctx.copy_text(t);
                        if !doc.extra.is_empty() && doc.carets().0.iter().all(|c| c.anchor == c.cursor) {
                            let lines = doc.caret_lines(true);
                            // Not the line break before the last line.
                            doc.at_lines(&lines, |d, l0, l1| {
                                let e = d.line_start(l1 + 1).min(d.len_chars());
                                d.replace_range(d.line_start(l0), e, "");
                            });
                            changed |= !doc.locked();
                        } else if !doc.locked() && !doc.extra.is_empty() {
                            doc.at_each(false, |d, _| {
                                if d.has_selection() {
                                    d.insert_block("");
                                }
                            });
                            changed = true;
                        } else if !doc.locked() {
                            if !doc.has_selection() {
                                let l = doc.line_of(doc.cursor);
                                let s = doc.line_start(l);
                                let e = doc.line_start(l + 1).min(doc.len_chars());
                                doc.transaction(|d| d.replace_range(s, e, ""));
                                doc.set_cursor(s, false);
                            } else {
                                doc.insert_block("");
                            }
                            changed = true;
                        }
                    }
                }
                Event::Key { key: Key::Escape, pressed: true, .. } if !doc.extra.is_empty() => doc.extra.clear(),
                Event::Key { key: key @ (Key::ArrowUp | Key::ArrowDown), pressed: true, modifiers: m, .. } if m.command && m.alt && !m.shift => {
                    add_vertical(doc, key == Key::ArrowDown, wrap_cols, tab);
                }
                Event::Key { key, pressed: true, modifiers: m, .. } => {
                    let scrolls = matches!(key, Key::PageUp | Key::PageDown | Key::Insert) || m.command && matches!(key, Key::ArrowUp | Key::ArrowDown | Key::A);
                    if doc.extra.is_empty() || scrolls {
                        if scrolls && key != Key::Insert && !(m.command && !m.shift && key != Key::A) {
                            doc.extra.clear();
                        }
                        changed |= self.key(doc, cfg, key, m, wrap_cols, visible_rows, tab);
                    } else if matches!(key, Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End | Key::Backspace | Key::Delete | Key::Enter | Key::Tab) {
                        // Each line once, however many cursors are in it.
                        let whole = |c: &Caret| doc.line_of(c.anchor) != doc.line_of(c.cursor);
                        if key == Key::Tab && !m.command && (m.shift || doc.carets().0.iter().all(whole)) {
                            let lines = doc.caret_lines(false);
                            if m.shift {
                                doc.at_lines(&lines, |d, a, b| outdent_lines(d, cfg, a, b));
                            } else {
                                doc.at_lines(&lines, |d, a, b| indent_lines(d, cfg, a, b));
                            }
                            changed |= !doc.locked();
                            continue;
                        }
                        let typing = matches!(key, Key::Backspace | Key::Delete);
                        doc.at_each(typing, |d, _| changed |= self.key(d, cfg, key, m, wrap_cols, visible_rows, tab));
                    }
                }
                _ => {}
            }
        }
        changed
    }

    #[allow(clippy::too_many_arguments)]
    fn key(
        &mut self,
        doc: &mut Document,
        cfg: &EditorConfig,
        key: Key,
        m: Modifiers,
        wrap_cols: Option<usize>,
        visible_rows: usize,
        tab: usize,
    ) -> bool {
        let shift = m.shift;
        let word = m.command || m.alt && cfg!(target_os = "macos");
        let ro = doc.locked();
        match key {
            Key::ArrowLeft => {
                if doc.has_selection() && !shift {
                    let (a, _) = doc.selection();
                    doc.set_cursor(a, false);
                } else if doc.cursor > 0 {
                    let p = if word { doc.word_left(doc.cursor) } else { doc.cursor - 1 };
                    doc.set_cursor(p, shift);
                }
                doc.goal_col = None;
            }
            Key::ArrowRight => {
                if doc.has_selection() && !shift {
                    let (_, b) = doc.selection();
                    doc.set_cursor(b, false);
                } else {
                    let p = if word { doc.word_right(doc.cursor) } else { (doc.cursor + 1).min(doc.len_chars()) };
                    doc.set_cursor(p, shift);
                }
                doc.goal_col = None;
            }
            Key::ArrowUp | Key::ArrowDown if m.command && !shift => {
                // Ctrl+Up/Down scrolls without moving the cursor.
                let h = self.view.0;
                self.scroll_px = if key == Key::ArrowUp { -h } else { h };
                scroll_rows_by_px(self, doc, wrap_cols, tab, h, doc.rope.len_lines());
            }
            Key::ArrowUp | Key::ArrowDown | Key::PageUp | Key::PageDown => {
                let n = match key {
                    Key::PageUp | Key::PageDown => visible_rows.saturating_sub(1).max(1),
                    _ => 1,
                } as isize;
                let dir = if matches!(key, Key::ArrowUp | Key::PageUp) { -n } else { n };
                let p = move_vertical(doc, dir, wrap_cols, tab);
                let goal = doc.goal_col;
                doc.set_cursor(p, shift);
                doc.goal_col = goal;
                if matches!(key, Key::PageUp | Key::PageDown) {
                    // Keep the cursor at the same place on screen.
                    let h = self.view.0;
                    self.scroll_px = dir as f32 * h;
                    scroll_rows_by_px(self, doc, wrap_cols, tab, h, doc.rope.len_lines());
                }
            }
            Key::Home => {
                if m.command {
                    doc.set_cursor(0, shift);
                } else {
                    let ls = doc.line_start_of(doc.cursor);
                    let mut first = ls;
                    while doc.char_at(first).is_some_and(|c| c == ' ' || c == '\t') {
                        first += 1;
                    }
                    let p = if doc.cursor == first { ls } else { first };
                    doc.set_cursor(p, shift);
                }
                doc.goal_col = None;
            }
            Key::End => {
                let p = if m.command { doc.len_chars() } else { doc.line_end_of(doc.cursor) };
                doc.set_cursor(p, shift);
                doc.goal_col = None;
            }
            Key::Backspace if !ro => {
                if m.command || !cfg.auto_close || !crate::pairs::backspace(doc) {
                    doc.backspace(m.command, tab, cfg.insert_spaces);
                }
                return true;
            }
            Key::Delete if !ro => {
                if shift && !m.command && !doc.has_selection() {
                    return false;
                }
                doc.delete_forward(m.command);
                return true;
            }
            Key::Enter if !ro && !m.command => {
                crate::pairs::newline(doc, cfg, &cfg.unit());
                return true;
            }
            Key::Tab if !ro && !m.command => {
                let (l0, l1) = doc.selected_lines();
                if shift {
                    outdent(doc, cfg);
                } else if doc.has_selection() && l1 > l0 || crate::markdown::is_markdown(doc) && crate::mdwrite::at_item(doc) {
                    indent(doc, cfg);
                } else if cfg.insert_spaces {
                    let at = doc.selection().0;
                    let n = tab - col_at(doc, doc.line_of(at), at, tab) % tab;
                    doc.type_text(&" ".repeat(n));
                } else {
                    doc.type_text("\t");
                }
                return true;
            }
            Key::Insert if m.is_none() => doc.overwrite = !doc.overwrite,
            Key::Escape => {
                if doc.has_selection() {
                    doc.set_cursor(doc.cursor, false);
                }
            }
            Key::A if m.command && !shift => {
                doc.select(0, doc.len_chars());
                doc.scroll_to_cursor = false;
            }
            _ => {}
        }
        false
    }

    fn reveal_cursor(&mut self, doc: &mut Document, wrap_cols: Option<usize>, tab: usize, visible_rows: usize, view_w: f32, char_w: f32) {
        let cl = doc.line_of(doc.cursor);
        let rows = wrap_line(doc, cl, wrap_cols, tab);
        let crow = rows.iter().rposition(|&(s, _)| s <= doc.cursor).unwrap_or(0);
        let margin = 2usize.min(visible_rows / 3);
        // Above the top?
        if (cl, crow) < (doc.scroll_line, doc.scroll_row) || (cl == doc.scroll_line && crow == doc.scroll_row && self.scroll_px > 0.0) {
            // Put `margin` rows above it when possible.
            let (l, r) = step_rows_back(doc, cl, crow, margin, wrap_cols, tab);
            doc.scroll_line = l;
            doc.scroll_row = r;
            self.scroll_px = 0.0;
        } else {
            // Below the bottom? Count rows from the top to the cursor.
            let limit = visible_rows.saturating_sub(1 + margin).max(1);
            let mut count = 0usize;
            let mut l = doc.scroll_line;
            let mut r = doc.scroll_row;
            let mut below = false;
            while (l, r) < (cl, crow) {
                count += 1;
                if count > limit {
                    below = true;
                    break;
                }
                let n = wrap_line(doc, l, wrap_cols, tab).len();
                if r + 1 < n {
                    r += 1;
                } else {
                    l = doc.folds.down(l);
                    r = 0;
                }
            }
            if below {
                let (l, r) = step_rows_back(doc, cl, crow, limit, wrap_cols, tab);
                doc.scroll_line = l;
                doc.scroll_row = r;
                self.scroll_px = 0.0;
            }
        }
        if wrap_cols.is_none() {
            let x = col_at(doc, cl, doc.cursor, tab) as f32 * char_w;
            let pad = char_w * 4.0;
            if x < doc.scroll_x + pad.min(doc.scroll_x) {
                doc.scroll_x = (x - pad).max(0.0);
            } else if x > doc.scroll_x + view_w - pad {
                doc.scroll_x = x - view_w + pad;
            }
        }
    }
}

fn control_name(c: char) -> &'static str {
    const NAMES: [&str; 32] = [
        "NUL", "SOH", "STX", "ETX", "EOT", "ENQ", "ACK", "BEL", "BS", "HT", "LF", "VT", "FF", "CR", "SO", "SI", "DLE", "DC1",
        "DC2", "DC3", "DC4", "NAK", "SYN", "ETB", "CAN", "EM", "SUB", "ESC", "FS", "GS", "RS", "US",
    ];
    match c as u32 {
        v @ 0..=31 => NAMES[v as usize],
        0x7f => "DEL",
        _ => "C1",
    }
}

/// Move `n` rows back from (line,row), clamped at the top.
fn step_rows_back(doc: &Document, mut l: usize, mut r: usize, n: usize, wrap_cols: Option<usize>, tab: usize) -> (usize, usize) {
    for _ in 0..n {
        if r > 0 {
            r -= 1;
        } else if l > 0 {
            l = doc.folds.up(l);
            r = wrap_line(doc, l, wrap_cols, tab).len() - 1;
        } else {
            break;
        }
    }
    (l, r)
}

fn scroll_rows_by_px(ed: &mut Editor, doc: &mut Document, wrap_cols: Option<usize>, tab: usize, line_h: f32, n_lines: usize) {
    while ed.scroll_px >= line_h {
        let rows = wrap_line(doc, doc.scroll_line, wrap_cols, tab).len();
        if doc.scroll_row + 1 < rows {
            doc.scroll_row += 1;
        } else if doc.folds.down(doc.scroll_line) < n_lines {
            doc.scroll_line = doc.folds.down(doc.scroll_line);
            doc.scroll_row = 0;
        } else {
            ed.scroll_px = 0.0;
            break;
        }
        ed.scroll_px -= line_h;
    }
    while ed.scroll_px < 0.0 {
        if doc.scroll_row > 0 {
            doc.scroll_row -= 1;
        } else if doc.scroll_line > 0 {
            doc.scroll_line = doc.folds.up(doc.scroll_line);
            doc.scroll_row = wrap_line(doc, doc.scroll_line, wrap_cols, tab).len() - 1;
        } else {
            ed.scroll_px = 0.0;
            break;
        }
        ed.scroll_px += line_h;
    }
}

/// Select whole lines, from the one where it began to the one at the pointer.
fn select_lines(doc: &mut Document, from: usize, to: usize) {
    let after = |l: usize| doc.line_start(l + 1).min(doc.len_chars());
    let (anchor, cursor) = if to < from { (after(from), doc.line_start(to)) } else { (doc.line_start(from), after(to)) };
    doc.select(anchor, cursor);
}

/// The line the selection began in. Whole lines selected upwards begin at the
/// start of the line below.
fn first_line_of_selection(doc: &Document) -> usize {
    let l = doc.line_of(doc.anchor);
    if doc.cursor < doc.anchor && doc.anchor == doc.line_start(l) { l - 1 } else { l }
}

#[allow(clippy::too_many_arguments)]
fn hit_test(doc: &Document, rows: &[Row], pos: Pos2, top: f32, line_h: f32, x0: f32, char_w: f32, tab: usize, past_end: bool) -> usize {
    if rows.is_empty() {
        return doc.len_chars();
    }
    let i = ((pos.y - top) / line_h).floor();
    if i < 0.0 {
        // Above the first visible row: go one row up from it.
        let r = rows[0];
        return if r.start == 0 { 0 } else { r.start.saturating_sub(1).min(r.start) };
    }
    let i = i as usize;
    if i >= rows.len() {
        return rows.last().map(|r| r.end).unwrap_or(0);
    }
    let r = rows[i];
    let target = (pos.x - x0) / char_w + r.start_col as f32;
    let (mut idx, mut col) = near_col(doc, r.line, (r.start, r.start_col), r.end, target.max(0.0) as usize, tab);
    // The end of a wrapped row is where the next one starts, so stop before it.
    let end = if r.last || past_end { r.end } else { r.end.saturating_sub(1).max(r.start) };
    for c in doc.rope.chars_at(idx).take(end.saturating_sub(idx)) {
        let w = char_cols(c, col, tab);
        // Never between a letter and its accent.
        if (col as f32 + w as f32 / 2.0) > target && !(is_accent(c) && idx > r.start) {
            return idx;
        }
        col += w;
        idx += 1;
    }
    end
}

/// Where to start looking for a column in a row: (char index, column),
/// somewhat before it. The row ends at `end`, maybe long before that column.
fn near_col(doc: &Document, line: usize, row: (usize, usize), end: usize, col: usize, tab: usize) -> (usize, usize) {
    let s = stop_before(doc, line, col.saturating_sub(tab + 2), tab);
    let at = doc.line_start(line) + s.chars;
    if at > row.0 && at < end { (at, s.col) } else { row }
}

/// Up/down by visual rows, keeping the goal column.
fn move_vertical(doc: &mut Document, dir: isize, wrap_cols: Option<usize>, tab: usize) -> usize {
    let l = doc.line_of(doc.cursor);
    let rows = wrap_line(doc, l, wrap_cols, tab);
    let ri = rows.iter().rposition(|&(s, _)| s <= doc.cursor).unwrap_or(0);
    let (rs, rcol) = rows[ri];
    let col_in_row = if doc.cursor > rs { col_at(doc, l, doc.cursor, tab) - rcol } else { 0 };
    let goal = *doc.goal_col.get_or_insert(col_in_row);

    let (mut line, mut row) = (l, ri);
    let n_lines = doc.rope.len_lines();
    let mut steps = dir.unsigned_abs();
    while steps > 0 {
        if dir < 0 {
            if row > 0 {
                row -= 1;
            } else if line > 0 {
                line = doc.folds.up(line);
                row = wrap_line(doc, line, wrap_cols, tab).len() - 1;
            } else {
                return 0;
            }
        } else {
            let n = wrap_line(doc, line, wrap_cols, tab).len();
            if row + 1 < n {
                row += 1;
            } else if doc.folds.down(line) < n_lines {
                line = doc.folds.down(line);
                row = 0;
            } else {
                return doc.len_chars();
            }
        }
        steps -= 1;
    }
    let rows = wrap_line(doc, line, wrap_cols, tab);
    let (s, scol) = rows[row];
    // Before the last char of a wrapped row: behind it the next row starts.
    let e = if row + 1 < rows.len() { rows[row + 1].0.saturating_sub(1).max(s) } else { doc.line_end(line) };
    let (mut idx, mut col) = near_col(doc, line, (s, scol), e, scol + goal, tab);
    for c in doc.rope.chars_at(idx).take(e.saturating_sub(idx)) {
        let w = char_cols(c, col, tab);
        if is_accent(c) && idx > s {
            idx += 1;
            continue;
        }
        if col - scol + w / 2 >= goal + (w > 1) as usize && col - scol >= goal {
            break;
        }
        if col - scol + w > goal {
            break;
        }
        col += w;
        idx += 1;
    }
    idx
}

/// Select the same columns in every line between two places.
fn select_block(doc: &mut Document, from: (usize, usize), to: (usize, usize), tab: usize) -> bool {
    let at = |doc: &Document, line: usize, col: usize| {
        let s = stop_before(doc, line, col.saturating_sub(tab + 2), tab);
        let (mut p, mut c) = (doc.line_start(line) + s.chars, s.col);
        let end = doc.line_end(line);
        for ch in doc.rope.chars_at(p).take(end - p) {
            let w = char_cols(ch, c, tab);
            if c + w.div_ceil(2) > col && !is_accent(ch) {
                break;
            }
            c += w;
            p += 1;
        }
        (p, c)
    };
    let least = from.1.min(to.1);
    let mut all = Vec::new();
    let mut l = from.0.min(to.0);
    while l <= from.0.max(to.0) && all.len() < crate::document::MOST_CARETS {
        let ((a, _), (c, _)) = (at(doc, l, from.1), at(doc, l, to.1));
        // Lines that end before the block are left out.
        let short = from.1 != to.1 && col_at(doc, l, doc.line_end(l), tab) <= least;
        if !short {
            all.push(Caret { anchor: a, cursor: c, goal: None });
        }
        l = doc.folds.down(l);
    }
    if all.is_empty() {
        let p = at(doc, to.0, to.1).0;
        all.push(Caret { anchor: p, cursor: p, goal: None });
    }
    // The one nearest to the pointer.
    let main = if to.0 < from.0 { 0 } else { all.len() - 1 };
    doc.extra.clear();
    doc.set_carets(all, main);
    l > from.0.max(to.0)
}

/// One more cursor above the first or below the last one.
fn add_vertical(doc: &mut Document, down: bool, wrap_cols: Option<usize>, tab: usize) {
    let (mut all, _) = doc.carets();
    let from = if down { *all.last().unwrap() } else { all[0] };
    let line = doc.line_of(from.cursor);
    if !down && line == 0 || down && doc.folds.down(line) >= doc.rope.len_lines() {
        return;
    }
    let keep = (doc.anchor, doc.cursor, doc.goal_col);
    (doc.cursor, doc.goal_col) = (from.cursor, from.goal);
    let p = move_vertical(doc, if down { 1 } else { -1 }, wrap_cols, tab);
    let goal = doc.goal_col;
    (doc.anchor, doc.cursor, doc.goal_col) = keep;
    all.push(Caret { anchor: p, cursor: p, goal });
    let n = all.len() - 1;
    doc.set_carets(all, n);
    doc.scroll_to_cursor = true;
}

/// What was cut or copied, and at which cursors.
#[derive(Clone)]
pub struct Clip {
    pub text: String,
    /// Lines, as nothing was selected.
    lines: bool,
    /// What each cursor gets, if they are as many: the text of each selection or
    /// line; and of each place that is left, as neighbours are one.
    parts: Vec<Vec<String>>,
    /// By the macro that is recorded.
    pub own: bool,
}

impl Clip {
    /// Before anything is cut.
    fn of(doc: &Document, t: &str, cut: bool, own: bool) -> Clip {
        let all = doc.carets().0;
        let lines = all.iter().all(|c| c.anchor == c.cursor);
        let mut parts = Vec::new();
        if lines {
            let each: Vec<String> = t.split_inclusive('\n').map(str::to_string).collect();
            let mut rest = each.iter();
            parts.push(doc.caret_lines(true).iter().map(|l| rest.by_ref().take(l.1 - l.0 + 1).map(String::as_str).collect()).collect());
            parts.insert(0, each);
        } else if all.len() > 1 {
            let text = |a: usize, b: usize| doc.rope.slice(a..b).to_string();
            parts.push(all.iter().map(|c| text(c.range().0, c.range().1)).collect());
            if cut {
                parts.push(all.chunk_by(|x, y| x.range().1 == y.range().0).map(|c| text(c[0].range().0, c[c.len() - 1].range().1)).collect());
            }
        }
        Clip { text: t.into(), lines, parts, own }
    }
}

/// `clip`: how it was copied, if it was copied here.
fn paste(doc: &mut Document, t: &str, clip: Option<&Clip>) {
    // Whole lines go above the line of a cursor, which stays at its letter.
    let above = clip.is_some_and(|c| c.lines) && doc.carets().0.iter().all(|c| c.anchor == c.cursor);
    let at = doc.caret_lines(false);
    let n = if above { at.len() } else { doc.extra.len() + 1 };
    let own = clip.and_then(|c| c.parts.iter().find(|p| p.len() == n)).cloned();
    // As many lines as cursors: one for each.
    let shared = || Some(t.strip_suffix('\n').unwrap_or(t).split('\n').map(str::to_string).collect::<Vec<_>>()).filter(|l| n > 1 && l.len() == n);
    let each = own.or_else(shared).unwrap_or_else(|| vec![t.to_string(); n]);
    if above {
        let mut each = each.iter().rev();
        doc.at_lines(&at, |d, l, _| {
            let p = d.line_start(l);
            d.replace_range(p, p, each.next().unwrap());
        });
    } else {
        doc.at_each(false, |d, i| d.insert_block(&each[i]));
    }
}

fn copy_text(doc: &Document, cfg: &EditorConfig) -> Option<String> {
    if !doc.extra.is_empty() {
        let parts: Vec<String> = doc.carets().0.iter().filter(|c| c.anchor != c.cursor).map(|c| doc.rope.slice(c.range().0..c.range().1).to_string()).collect();
        if parts.is_empty() && cfg.copy_line_without_selection {
            // The line of each, once.
            let line = |l: usize| doc.rope.slice(doc.line_start(l)..doc.line_end(l)).to_string() + "\n";
            return Some(doc.caret_lines(true).into_iter().flat_map(|(a, b)| a..=b).map(line).collect());
        }
        return (!parts.is_empty()).then(|| parts.join("\n"));
    }
    if doc.has_selection() {
        Some(doc.selected_text())
    } else if cfg.copy_line_without_selection {
        let l = doc.line_of(doc.cursor);
        let s = doc.line_start(l);
        let e = doc.line_start(l + 1).min(doc.len_chars());
        let mut t = doc.rope.slice(s..e).to_string();
        if !t.ends_with('\n') {
            t.push('\n');
        }
        Some(t)
    } else {
        None
    }
}

/// The same as `matching_bracket`, looked for once per change or move.
fn bracket_at_cursor(doc: &Document, tab: usize) -> Option<(usize, usize)> {
    {
        let mut cache = doc.layout.borrow_mut();
        let cols = cache.key.2;
        if let Some((at, found)) = cache.at(doc.revision, tab, cols).bracket {
            if at == doc.cursor {
                return found;
            }
        }
    }
    let found = matching_bracket(doc);
    doc.layout.borrow_mut().bracket = Some((doc.cursor, found));
    found
}

/// Matching bracket pair around the cursor.
pub fn matching_bracket(doc: &Document) -> Option<(usize, usize)> {
    matching_at(doc, doc.cursor).or_else(|| if doc.cursor > 0 { matching_at(doc, doc.cursor - 1) } else { None })
}

/// The pair of brackets of which one is at `p`.
pub fn matching_at(doc: &Document, p: usize) -> Option<(usize, usize)> {
    let pairs = [('(', ')'), ('[', ']'), ('{', '}')];
        let c = doc.char_at(p)?;
        for (o, cl) in pairs {
            if c == o {
                let mut depth = 0i32;
                for (k, ch) in doc.rope.chars_at(p).take(200_000).enumerate() {
                    if ch == o {
                        depth += 1;
                    } else if ch == cl {
                        depth -= 1;
                        if depth == 0 {
                            return Some((p, p + k));
                        }
                    }
                }
                return None;
            }
            if c == cl {
                let mut depth = 0i32;
                let mut q = p + 1;
                for ch in doc.rope.chars_at(p + 1).reversed().take(200_000) {
                    q -= 1;
                    if ch == cl {
                        depth += 1;
                    } else if ch == o {
                        depth -= 1;
                        if depth == 0 {
                            return Some((q, p));
                        }
                    }
                }
                return None;
            }
        }
        None
}

// ---------------------------------------------------------------- line operations

pub fn indent(doc: &mut Document, cfg: &EditorConfig) {
    let (l0, l1) = doc.selected_lines();
    let mut p = doc.cursor;
    doc.transaction(|d| {
        let n = d.len_chars();
        indent_lines(d, cfg, l0, l1);
        if l0 == l1 {
            p += d.len_chars() - n;
        }
    });
    if doc.has_selection() || l0 != l1 {
        let (s, e) = (doc.line_start(l0), doc.line_end(l1));
        doc.select(s, e);
    } else {
        doc.set_cursor(p, false);
    }
}

pub fn indent_lines(doc: &mut Document, cfg: &EditorConfig, l0: usize, l1: usize) {
    let unit = if cfg.insert_spaces { " ".repeat(cfg.tab_width) } else { "\t".into() };
    for l in (l0..=l1).rev() {
        let s = doc.line_start(l);
        if doc.line_end(l) > s {
            doc.replace_range(s, s, &unit);
        }
    }
}

pub fn outdent(doc: &mut Document, cfg: &EditorConfig) {
    let (l0, l1) = doc.selected_lines();
    let s = doc.line_start(l0);
    // A selection ends up as the whole lines, so this is for one line only.
    let (mut p, n) = (doc.cursor, doc.len_chars());
    doc.transaction(|d| {
        outdent_lines(d, cfg, l0, l1);
        p = crate::ops::moved(p, s, s + n - d.len_chars(), 0);
    });
    let e = doc.line_end(l1);
    if doc.has_selection() {
        doc.select(s, e);
    } else {
        doc.set_cursor(p, false);
    }
}

pub fn outdent_lines(d: &mut Document, cfg: &EditorConfig, l0: usize, l1: usize) {
    let tab = cfg.tab_width.max(1);
    for l in (l0..=l1).rev() {
        let s = d.line_start(l);
        let mut n = 0;
        let mut cols = 0;
        for c in d.rope.chars_at(s) {
            match c {
                ' ' if cols < tab => {
                    n += 1;
                    cols += 1;
                }
                '\t' if cols == 0 => {
                    n += 1;
                    break;
                }
                _ => break,
            }
        }
        if n > 0 {
            d.replace_range(s, s + n, "");
        }
    }
}

/// The place in the gutter that folds.
const FOLD_W: f32 = 13.0;

fn is_markdown(doc: &Document) -> bool {
    doc.hl.syntax.as_deref() == Some("Markdown")
}

/// Whether a line is a heading of a Markdown file: `# x` in a code block is not.
fn headed(doc: &Document, line: usize) -> bool {
    is_markdown(doc) && crate::marks::heading(&doc.rope, line).is_some() && !crate::mdwrite::in_code(doc, line)
}

/// Fold what belongs to a line, or show it again.
pub fn toggle_fold(doc: &mut Document, line: usize, tab: usize) -> bool {
    if doc.folds.at(line).is_some() {
        doc.folds.unfold(line);
        return true;
    }
    let Some(end) = crate::marks::fold_end(&doc.rope, line, tab, headed(doc, line)) else { return false };
    hide(doc, [(line, end)]);
    true
}

/// Fold what the cursor is in, or the line it is on.
pub fn fold_here(doc: &mut Document, tab: usize) -> bool {
    let at = doc.line_of(doc.cursor);
    if toggle_fold(doc, at, tab) {
        return true;
    }
    (at.saturating_sub(20_000)..at).rev().any(|l| crate::marks::fold_end(&doc.rope, l, tab, headed(doc, l)).is_some_and(|e| e >= at) && toggle_fold(doc, l, tab))
}

pub fn fold_all(doc: &mut Document, tab: usize) {
    let all = crate::marks::outermost(&doc.rope, tab, is_markdown(doc));
    hide(doc, all);
}

fn hide(doc: &mut Document, parts: impl IntoIterator<Item = (usize, usize)>) {
    doc.folds.fold(parts);
    // The cursors go to the line that stays, also on the other side.
    let shown = |doc: &Document, p: usize| doc.folds.hiding(doc.line_of(p)).map(|(l, _)| doc.line_end(l));
    let out = |doc: &Document, a: &mut usize, c: &mut usize| {
        if let Some(p) = shown(doc, *c) {
            (*a, *c) = (p, p);
        } else if let Some(p) = shown(doc, *a) {
            *a = p;
        }
    };
    let (mut all, main) = doc.carets();
    let was = all.clone();
    all.iter_mut().for_each(|c| out(doc, &mut c.anchor, &mut c.cursor));
    if all != was {
        doc.scroll_to_cursor |= all[main] != was[main];
        doc.set_carets(all, main);
    }
    if let Some(mut v) = doc.other_view.take() {
        out(doc, &mut v.anchor, &mut v.cursor);
        v.extra.iter_mut().for_each(|c| out(doc, &mut c.anchor, &mut c.cursor));
        doc.other_view = Some(v);
    }
}

/// Helper for the app's "go to" and for tests: char index of (line, col).
pub fn pos_of(doc: &Document, line: usize, col: usize) -> usize {
    let line = line.min(doc.rope.len_lines().saturating_sub(1));
    (doc.line_start(line) + col).min(doc.line_end(line))
}
