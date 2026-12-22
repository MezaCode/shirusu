//! The text editor widget: painting, scrolling, mouse and keyboard.

use crate::document::{Document, is_word};
use crate::theme::{Role, Theme};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, Event, EventFilter, FontFamily, FontId, Key, Modifiers, Pos2, Rect,
    Response, Sense, Stroke, Ui, pos2, text::LayoutJob, text::TextFormat, vec2,
};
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
fn char_cols(c: char, col: usize, tab: usize) -> usize {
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

/// Row starts for a line, as (char index in doc, display col).
fn wrap_line(doc: &Document, line: usize, cols: Option<usize>, tab: usize) -> Vec<(usize, usize)> {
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
    id: egui::Id,
    blink_epoch: Instant,
    drag: Option<DragMode>,
    scrollbar_drag: Option<f32>,
    hscroll_drag: Option<f32>,
    /// Remaining fractional scroll in pixels.
    pub scroll_px: f32,
    pub zoom_delta: f32,
    last_cursor: usize,
    max_row_width: f32,
}

#[derive(Clone, Copy, PartialEq)]
enum DragMode {
    Char,
    Word(usize, usize),
    Line(usize),
}

#[allow(dead_code)]
pub struct EditorResponse {
    pub response: Response,
    pub focused: bool,
}

impl Editor {
    pub fn new(id: egui::Id) -> Self {
        Editor {
            id,
            blink_epoch: Instant::now(),
            drag: None,
            scrollbar_drag: None,
            hscroll_drag: None,
            scroll_px: 0.0,
            zoom_delta: 0.0,
            last_cursor: usize::MAX,
            max_row_width: 0.0,
        }
    }

    pub fn id(&self) -> egui::Id {
        self.id
    }

    pub fn focus(&self, ctx: &egui::Context) {
        ctx.memory_mut(|m| m.request_focus(self.id));
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        doc: &mut Document,
        cfg: &EditorConfig,
        theme: &Theme,
        matches: Matches<'_>,
    ) -> EditorResponse {
        let rect = ui.available_rect_before_wrap();
        let response = ui.interact(rect, self.id, Sense::click_and_drag());
        let ctx = ui.ctx().clone();
        let focused = response.has_focus();
        if focused {
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    self.id,
                    EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: false },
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
                line += 1;
            }
        }
        let top = rect.top() - self.scroll_px;
        let row_y = |i: usize| top + i as f32 * line_h;
        let x0 = text_rect.left() + pad_left - doc.scroll_x;

        // Mouse: click, double-click, triple-click and drag.
        self.handle_mouse(&ctx, &response, doc, &rows, rect, text_rect, top, line_h, x0, char_w, tab, gutter_w);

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
            let mut col = row.start_col;
            if pos <= row.start {
                return col;
            }
            for c in doc.rope.chars_at(row.start).take(pos - row.start) {
                col += char_cols(c, col, tab);
            }
            col
        };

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
        let paint_range = |a: usize, b: usize, color: Color32, round: bool| {
            for (i, r) in rows.iter().enumerate() {
                let row_end_incl = if r.last { r.end + 1 } else { r.end };
                if b <= r.start || a >= row_end_incl || (a == b) {
                    continue;
                }
                let s = a.max(r.start);
                let e = b.min(r.end);
                let xs = col_x(col_of(doc, r, s), r);
                let mut xe = col_x(col_of(doc, r, e), r);
                if b > r.end && r.last {
                    xe += char_w * 0.6; // selected newline
                }
                if xe > xs {
                    let rr = Rect::from_min_max(pos2(xs, row_y(i)), pos2(xe, row_y(i) + line_h));
                    text_painter.rect_filled(rr, if round { CornerRadius::same(3) } else { CornerRadius::ZERO }, color);
                }
            }
        };

        let vis_start = rows.first().map_or(0, |r| r.start);
        let vis_end = rows.last().map_or(0, |r| r.end + 1);
        if !matches.ranges.is_empty() {
            let from = matches.ranges.partition_point(|m| m.1 < vis_start);
            for (k, &(a, b)) in matches.ranges[from..].iter().enumerate() {
                if a > vis_end {
                    break;
                }
                let current = matches.current == Some(from + k);
                paint_range(a, b.max(a + 1).min(doc.len_chars().max(a)), if current { theme.find_match_current } else { theme.find_match }, true);
            }
        }

        // Smart highlight: other occurrences of the selected word.
        if cfg.smart_highlight && sel_b > sel_a && sel_b - sel_a <= 200 && doc.line_of(sel_a) == doc.line_of(sel_b) {
            let needle = doc.selected_text();
            if !needle.trim().is_empty() {
                let whole = needle.chars().all(is_word);
                let first = rows.first().map(|r| r.line).unwrap_or(0);
                let last = rows.last().map(|r| r.line).unwrap_or(0);
                let nlen = needle.chars().count();
                for l in first..=last.min(n_lines.saturating_sub(1)) {
                    let ls = doc.line_start(l);
                    let text: String = doc.rope.line(l).to_string();
                    let mut char_pos = 0usize;
                    let mut byte_pos = 0usize;
                    while let Some(off) = text[byte_pos..].find(&needle) {
                        char_pos += text[byte_pos..byte_pos + off].chars().count();
                        byte_pos += off;
                        let a = ls + char_pos;
                        let ok = !whole
                            || ((a == 0 || !doc.char_at(a - 1).is_some_and(is_word)) && !doc.char_at(a + nlen).is_some_and(is_word));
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

        // Matching brackets.
        if let Some((a, b)) = matching_bracket(doc) {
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
            // Byte offset of the row start within its line, for span lookup.
            let mut byte = if r.start > line_start { doc.rope.char_to_byte(r.start) - doc.rope.char_to_byte(line_start) } else { 0 };
            let mut span_idx = 0usize;
            let mut col = r.start_col;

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

            let mut it = doc.rope.chars_at(r.start);
            let mut idx = r.start;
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
                if c == '\t' || c == ' ' || is_control(c) || is_special(c) {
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
                        let mut s = [0u8; 4];
                        let galley = text_painter.layout_no_wrap(c.encode_utf8(&mut s).to_string(), font.clone(), theme.syntax[role as usize]);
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
            if cfg.show_whitespace && r.last && r.line + 1 < n_lines {
                let x = x0 + (col - r.start_col) as f32 * char_w;
                text_painter.text(pos2(x + 2.0, y + line_h / 2.0), Align2::LEFT_CENTER, "¬", font.clone(), ws_color);
            }
            if wrap_cols.is_none() {
                widest = widest.max((col - r.start_col) as f32 * char_w);
            }
        }
        self.max_row_width = if wrap_cols.is_none() { widest.max(doc.scroll_x + text_rect.width() * 0.5) } else { 0.0 };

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
                    self.scrollbar_drag = Some(if thumb.contains(p) { p.y - thumb_y } else { thumb_h / 2.0 });
                }
                if let Some(off) = self.scrollbar_drag {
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
                    self.hscroll_drag = Some(if thumb.contains(p) { p.x - tx } else { tw / 2.0 });
                }
                if let Some(off) = self.hscroll_drag {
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
        gutter_w: f32,
    ) {
        let _ = gutter_w;
        let (pressed, down, pos, mods, clicks) = ctx.input(|i| {
            let clicks = if i.pointer.button_triple_clicked(egui::PointerButton::Primary) {
                3
            } else if i.pointer.button_double_clicked(egui::PointerButton::Primary) {
                2
            } else {
                1
            };
            (i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.interact_pos(), i.modifiers, clicks)
        });
        let Some(pos) = pos else { return };
        if pressed && response.hovered() && pos.x < text_rect.right() {
            response.request_focus();
            let p = hit_test(doc, rows, pos, top, line_h, x0, char_w, tab);
            if pos.x < text_rect.left() {
                // Gutter: select whole lines.
                let l = doc.line_of(p);
                let s = doc.line_start(l);
                let e = doc.line_start(l + 1).min(doc.len_chars());
                if mods.shift {
                    let a = doc.anchor.min(s);
                    doc.select(a, e);
                } else {
                    doc.select(s, e);
                }
                self.drag = Some(DragMode::Line(l));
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
        } else if down && self.drag.is_some() && (response.dragged() || response.is_pointer_button_down_on()) {
            let p = hit_test(doc, rows, pos, top, line_h, x0, char_w, tab);
            match self.drag {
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
                    if l < l0 {
                        doc.anchor = doc.line_start(l0 + 1).min(doc.len_chars());
                        doc.cursor = doc.line_start(l);
                    } else {
                        doc.anchor = doc.line_start(l0);
                        doc.cursor = doc.line_start(l + 1).min(doc.len_chars());
                    }
                }
                None => {}
            }
            // Auto-scroll when dragging past the edges.
            if pos.y < rect.top() + 4.0 {
                self.scroll_px -= line_h * 0.5;
                ctx.request_repaint();
            } else if pos.y > rect.bottom() - 4.0 {
                self.scroll_px += line_h * 0.5;
                ctx.request_repaint();
            }
            if pos.x > text_rect.right() - 4.0 {
                doc.scroll_x += char_w;
            } else if pos.x < text_rect.left() + 4.0 && doc.scroll_x > 0.0 {
                doc.scroll_x = (doc.scroll_x - char_w).max(0.0);
            }
            self.blink_epoch = Instant::now();
        }
        if !down {
            self.drag = None;
        }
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
        let mut changed = false;
        for ev in events {
            match ev {
                Event::Text(t) => {
                    if !t.is_empty() && !doc.locked() {
                        doc.type_text(&t);
                        changed = true;
                    }
                }
                Event::Ime(egui::ImeEvent::Commit(t)) => {
                    if !t.is_empty() && !doc.locked() {
                        doc.type_text(&t);
                        changed = true;
                    }
                }
                Event::Paste(t) => {
                    if !doc.locked() {
                        let t = t.replace("\r\n", "\n").replace('\r', "\n");
                        doc.insert_block(&t);
                        changed = true;
                    }
                }
                Event::Copy => {
                    if let Some(t) = copy_text(doc, cfg) {
                        ctx.copy_text(t);
                    }
                }
                Event::Cut => {
                    if let Some(t) = copy_text(doc, cfg) {
                        ctx.copy_text(t);
                        if !doc.locked() {
                            if !doc.has_selection() {
                                let l = doc.line_of(doc.cursor);
                                let s = doc.line_start(l);
                                let e = doc.line_start(l + 1).min(doc.len_chars());
                                doc.select(s, e);
                            }
                            doc.insert_block("");
                            changed = true;
                        }
                    }
                }
                Event::Key { key, pressed: true, modifiers, .. } => {
                    changed |= self.key(doc, cfg, key, modifiers, wrap_cols, visible_rows, tab);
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
                if key == Key::ArrowUp {
                    doc.scroll_line = doc.scroll_line.saturating_sub(1);
                } else {
                    doc.scroll_line = (doc.scroll_line + 1).min(doc.rope.len_lines().saturating_sub(1));
                }
                doc.scroll_row = 0;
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
                    let l = doc.scroll_line as isize + dir;
                    doc.scroll_line = l.clamp(0, doc.rope.len_lines().saturating_sub(1) as isize) as usize;
                    doc.scroll_row = 0;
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
                doc.backspace(m.command, tab, cfg.insert_spaces);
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
                doc.newline(cfg.auto_indent);
                return true;
            }
            Key::Tab if !ro && !m.command => {
                let (l0, l1) = doc.selected_lines();
                if shift {
                    outdent(doc, cfg);
                } else if doc.has_selection() && l1 > l0 {
                    indent(doc, cfg);
                } else if cfg.insert_spaces {
                    let ls = doc.line_start_of(doc.cursor);
                    let mut col = 0;
                    for c in doc.rope.chars_at(ls).take(doc.cursor - ls) {
                        col += char_cols(c, col, tab);
                    }
                    let n = tab - col % tab;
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
                    l += 1;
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
            let ls = doc.line_start(cl);
            let mut col = 0usize;
            for c in doc.rope.chars_at(ls).take(doc.cursor - ls) {
                col += char_cols(c, col, tab);
            }
            let x = col as f32 * char_w;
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
            l -= 1;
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
        } else if doc.scroll_line + 1 < n_lines {
            doc.scroll_line += 1;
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
            doc.scroll_line -= 1;
            doc.scroll_row = wrap_line(doc, doc.scroll_line, wrap_cols, tab).len() - 1;
        } else {
            ed.scroll_px = 0.0;
            break;
        }
        ed.scroll_px += line_h;
    }
}

#[allow(clippy::too_many_arguments)]
fn hit_test(doc: &Document, rows: &[Row], pos: Pos2, top: f32, line_h: f32, x0: f32, char_w: f32, tab: usize) -> usize {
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
    let mut col = r.start_col;
    let mut idx = r.start;
    for c in doc.rope.chars_at(r.start).take(r.end - r.start) {
        let w = char_cols(c, col, tab);
        if (col as f32 + w as f32 / 2.0) > target {
            return idx;
        }
        col += w;
        idx += 1;
    }
    r.end
}

/// Up/down by visual rows, keeping the goal column.
fn move_vertical(doc: &mut Document, dir: isize, wrap_cols: Option<usize>, tab: usize) -> usize {
    let l = doc.line_of(doc.cursor);
    let rows = wrap_line(doc, l, wrap_cols, tab);
    let ri = rows.iter().rposition(|&(s, _)| s <= doc.cursor).unwrap_or(0);
    let (rs, rcol) = rows[ri];
    let col_in_row = {
        let mut col = rcol;
        for c in doc.rope.chars_at(rs).take(doc.cursor - rs) {
            col += char_cols(c, col, tab);
        }
        col - rcol
    };
    let goal = *doc.goal_col.get_or_insert(col_in_row);

    let (mut line, mut row) = (l, ri);
    let n_lines = doc.rope.len_lines();
    let mut steps = dir.unsigned_abs();
    while steps > 0 {
        if dir < 0 {
            if row > 0 {
                row -= 1;
            } else if line > 0 {
                line -= 1;
                row = wrap_line(doc, line, wrap_cols, tab).len() - 1;
            } else {
                return 0;
            }
        } else {
            let n = wrap_line(doc, line, wrap_cols, tab).len();
            if row + 1 < n {
                row += 1;
            } else if line + 1 < n_lines {
                line += 1;
                row = 0;
            } else {
                return doc.len_chars();
            }
        }
        steps -= 1;
    }
    let rows = wrap_line(doc, line, wrap_cols, tab);
    let (s, scol) = rows[row];
    let e = if row + 1 < rows.len() { rows[row + 1].0 } else { doc.line_end(line) };
    let mut col = scol;
    let mut idx = s;
    for c in doc.rope.chars_at(s).take(e - s) {
        let w = char_cols(c, col, tab);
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

fn copy_text(doc: &Document, cfg: &EditorConfig) -> Option<String> {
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

/// Matching bracket pair around the cursor.
pub fn matching_bracket(doc: &Document) -> Option<(usize, usize)> {
    let pairs = [('(', ')'), ('[', ']'), ('{', '}')];
    let try_at = |p: usize| -> Option<(usize, usize)> {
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
                let mut n = 0;
                while q > 0 && n < 200_000 {
                    q -= 1;
                    n += 1;
                    let ch = doc.rope.char(q);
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
    };
    try_at(doc.cursor).or_else(|| if doc.cursor > 0 { try_at(doc.cursor - 1) } else { None })
}

// ---------------------------------------------------------------- line operations

pub fn indent(doc: &mut Document, cfg: &EditorConfig) {
    let (l0, l1) = doc.selected_lines();
    let unit = if cfg.insert_spaces { " ".repeat(cfg.tab_width) } else { "\t".into() };
    doc.transaction(|d| {
        for l in (l0..=l1).rev() {
            let s = d.line_start(l);
            if d.line_end(l) > s {
                d.replace_range(s, s, &unit);
            }
        }
    });
    let (s, e) = (doc.line_start(l0), doc.line_end(l1));
    doc.select(s, e);
}

pub fn outdent(doc: &mut Document, cfg: &EditorConfig) {
    let (l0, l1) = doc.selected_lines();
    let tab = cfg.tab_width.max(1);
    doc.transaction(|d| {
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
    });
    let s = doc.line_start(l0);
    let e = doc.line_end(l1);
    if doc.has_selection() {
        doc.select(s, e);
    } else {
        let p = doc.cursor.min(doc.len_chars());
        doc.set_cursor(p, false);
    }
}

/// Helper for the app's "go to" and for tests: char index of (line, col).
pub fn pos_of(doc: &Document, line: usize, col: usize) -> usize {
    let line = line.min(doc.rope.len_lines().saturating_sub(1));
    (doc.line_start(line) + col).min(doc.line_end(line))
}
