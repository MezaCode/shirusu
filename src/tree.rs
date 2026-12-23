//! The folder panel: a tree of one folder's files, listed as it is unfolded.
//!
//! Folders are read on background threads, so a slow or unreachable disk
//! never freezes the window, and only the rows on screen are drawn.

use crate::theme::Theme;
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, RichText, Sense, Stroke, Ui, pos2, vec2};
use egui_phosphor::regular as icon;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// More entries than this in one folder are not shown.
const MAX_ENTRIES: usize = 10_000;
const ROW: f32 = 24.0;

#[derive(Clone, Debug, PartialEq)]
struct Entry {
    path: PathBuf,
    /// The name with control characters made visible.
    name: String,
    dir: bool,
    /// `.gitignore` names it.
    ignored: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Listing {
    entries: Vec<Entry>,
    more: bool,
    error: Option<String>,
}

/// What was clicked.
#[derive(Debug, PartialEq)]
pub enum Event {
    OpenFile(PathBuf),
    /// Show a folder in the file manager.
    Reveal(PathBuf),
    CopyPath(PathBuf),
    CloseFolder,
    Hide,
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    Trash(PathBuf),
    HideIgnored(bool),
    /// The keyboard goes back to the text.
    Leave,
}

/// How the panel is shown.
pub struct Look<'a> {
    /// The file in the current tab.
    pub active: Option<&'a Path>,
    pub hide_ignored: bool,
    /// Unfold to that file when another one is shown.
    pub follow: bool,
    /// It may take keys: nothing is in front of it.
    pub keys: bool,
}

/// Has the keyboard while files are chosen with it.
pub fn focus_id() -> egui::Id {
    egui::Id::unique("folder-tree-keys")
}

enum Row<'a> {
    Entry(&'a Entry, usize),
    Note(String, usize),
}

pub struct Tree {
    root: PathBuf,
    open: BTreeSet<PathBuf>,
    lists: HashMap<PathBuf, Listing>,
    pending: HashSet<PathBuf>,
    /// Asked for again while a listing was under way.
    again: HashSet<PathBuf>,
    last_click: Option<(PathBuf, std::time::Instant)>,
    /// Chosen with the arrow keys.
    chosen: Option<PathBuf>,
    last_active: Option<PathBuf>,
    /// Scroll to this one as soon as it is listed.
    reveal: Option<PathBuf>,
    /// How far the list is scrolled, and its height.
    view: (f32, f32),
    tx: mpsc::Sender<(PathBuf, Listing)>,
    rx: mpsc::Receiver<(PathBuf, Listing)>,
}

impl Tree {
    pub fn new(root: PathBuf, ctx: &egui::Context) -> Tree {
        let (tx, rx) = mpsc::channel();
        let mut t = Tree {
            root: root.clone(),
            open: BTreeSet::new(),
            lists: HashMap::new(),
            pending: HashSet::new(),
            again: HashSet::new(),
            last_click: None,
            chosen: None,
            last_active: None,
            reveal: None,
            view: (0.0, 0.0),
            tx,
            rx,
        };
        t.request(vec![root], ctx);
        t
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn request(&mut self, dirs: Vec<PathBuf>, ctx: &egui::Context) {
        let mut todo = Vec::new();
        for d in dirs {
            if self.pending.insert(d.clone()) {
                todo.push(d);
            } else {
                self.again.insert(d);
            }
        }
        // A few threads at most, however many folders are unfolded.
        for part in todo.chunks(todo.len().div_ceil(4).max(1)) {
            let (part, tx, ctx) = (part.to_vec(), self.tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                for dir in part {
                    let l = list(&dir);
                    if tx.send((dir, l)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
    }

    /// Read every unfolded folder again.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        let mut dirs = vec![self.root.clone()];
        dirs.extend(self.open.iter().filter(|d| self.lists.contains_key(*d)).cloned());
        self.request(dirs, ctx);
    }

    /// The unfolded folders, to unfold them again after a restart.
    pub fn unfolded(&self) -> Vec<PathBuf> {
        self.open.iter().filter(|d| self.lists.get(*d).is_none_or(|l| l.error.is_none())).take(2000).cloned().collect()
    }

    pub fn unfold_all(&mut self, dirs: Vec<PathBuf>, ctx: &egui::Context) {
        let dirs: Vec<PathBuf> = dirs.into_iter().filter(|d| d.starts_with(&self.root) && *d != self.root).collect();
        self.open.extend(dirs.iter().cloned());
        self.request(dirs, ctx);
    }

    pub fn unfold(&mut self, dir: &Path) {
        if dir != self.root {
            self.open.insert(dir.to_path_buf());
            // Not listed yet: `refresh` asks for those that are.
            self.lists.entry(dir.to_path_buf()).or_default();
        }
    }

    /// A file or folder has another name now.
    pub fn renamed(&mut self, old: &Path, new: &Path) {
        let moved: Vec<PathBuf> = self.open.iter().filter(|p| p.starts_with(old)).cloned().collect();
        for p in moved {
            self.open.remove(&p);
            let l = self.lists.remove(&p);
            let p = new.join(p.strip_prefix(old).unwrap_or(Path::new("")));
            let p: PathBuf = p.components().collect();
            self.lists.insert(p.clone(), l.unwrap_or_default());
            self.open.insert(p);
        }
        if self.chosen.as_deref() == Some(old) {
            self.chosen = Some(new.to_path_buf());
        }
    }

    /// Unfold the folders above a file and scroll to it.
    pub fn show_file(&mut self, p: &Path, ctx: &egui::Context) {
        if !p.starts_with(&self.root) || p == self.root {
            return;
        }
        let above: Vec<PathBuf> = p.ancestors().skip(1).take_while(|d| *d != self.root).filter(|d| !self.open.contains(*d)).map(Path::to_path_buf).collect();
        self.open.extend(above.iter().cloned());
        self.request(above, ctx);
        self.reveal = Some(p.to_path_buf());
        self.chosen = Some(p.to_path_buf());
        ctx.request_repaint();
    }

    fn toggle(&mut self, dir: &Path, ctx: &egui::Context) {
        if !self.open.remove(dir) {
            self.open.insert(dir.to_path_buf());
            self.request(vec![dir.to_path_buf()], ctx);
        }
    }

    fn receive(&mut self, ctx: &egui::Context) {
        while let Ok((dir, l)) = self.rx.try_recv() {
            self.pending.remove(&dir);
            self.lists.insert(dir.clone(), l);
            if self.again.remove(&dir) {
                self.request(vec![dir], ctx);
            }
        }
    }

    fn rows(&self, hide: bool) -> Vec<Row<'_>> {
        let mut out = Vec::new();
        // Folders being walked, as (listing, next entry, depth). A list instead
        // of recursion: links can make a tree as deep as one likes.
        let mut stack = Vec::new();
        let mut enter = Some((self.root.as_path(), 0));
        loop {
            if let Some((dir, depth)) = enter.take() {
                match self.lists.get(dir) {
                    None => out.push(Row::Note("Loading…".into(), depth)),
                    Some(Listing { error: Some(e), .. }) => out.push(Row::Note(e.clone(), depth)),
                    Some(l) if l.entries.is_empty() => out.push(Row::Note("Empty".into(), depth)),
                    Some(l) => stack.push((l, 0usize, depth)),
                }
            }
            let Some((l, i, depth)) = stack.pop() else { break };
            let Some(e) = l.entries.get(i) else {
                if l.more {
                    out.push(Row::Note(format!("Only the first {MAX_ENTRIES} are shown"), depth));
                }
                continue;
            };
            stack.push((l, i + 1, depth));
            if hide && e.ignored {
                continue;
            }
            out.push(Row::Entry(e, depth));
            if e.dir && self.open.contains(&e.path) {
                enter = Some((&e.path, depth + 1));
            }
        }
        out
    }

    /// Draw the panel. `active` is the file in the current tab.
    pub fn show(&mut self, ui: &mut Ui, t: &Theme, look: Look<'_>) -> Vec<Event> {
        let ctx = ui.ctx().clone();
        let active = look.active;
        self.receive(&ctx);
        if active != self.last_active.as_deref() {
            self.last_active = active.map(Path::to_path_buf);
            if let Some(p) = active.filter(|_| look.follow) {
                self.show_file(p, &ctx);
            }
        }
        // Back in this window: other programs may have changed something.
        if ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true)))) {
            self.refresh(&ctx);
        }
        let mut events = Vec::new();
        let mut refresh = false;
        let mut show_active = false;

        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 32.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let button = |ui: &mut Ui, glyph: &str, name: &str| {
                let (rect, r) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                if r.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(6), t.hover);
                }
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), t.text_dim);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                r.on_hover_text(name).clicked()
            };
            if button(ui, icon::X, "Close folder") {
                events.push(Event::CloseFolder);
            }
            if button(ui, icon::CARET_LEFT, "Hide folder panel") {
                events.push(Event::Hide);
            }
            if button(ui, icon::ARROWS_CLOCKWISE, "Refresh folder") {
                refresh = true;
            }
            if button(ui, if look.hide_ignored { icon::EYE_SLASH } else { icon::EYE }, if look.hide_ignored { "Show ignored files" } else { "Hide ignored files" }) {
                events.push(Event::HideIgnored(!look.hide_ignored));
            }
            if ui.available_width() > 110.0 && button(ui, icon::CROSSHAIR, "Show the current file") {
                show_active = true;
            }
            if ui.available_width() > 90.0 && button(ui, icon::FILE_PLUS, "New file") {
                events.push(Event::NewFile(self.root.clone()));
            }
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                let name = self.root.file_name().map(|n| clean(&n.to_string_lossy())).unwrap_or_else(|| self.root.display().to_string());
                ui.add(egui::Label::new(RichText::new(name).strong().color(t.text)).truncate().selectable(false))
                    .on_hover_text(clean(&self.root.display().to_string()));
            });
        });

        if let Some(p) = active.filter(|_| show_active) {
            self.show_file(p, &ctx);
        }

        let mut toggled = None;
        let area = ui.available_rect_before_wrap();
        // Holds the keyboard; the rows lie over it.
        let keys = ui.interact(area, focus_id(), Sense::focusable_noninteractive());
        keys.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Tree, true, "Folder"));
        let focused = keys.has_focus() && look.keys;
        if focused {
            ctx.memory_mut(|m| m.set_focus_lock_filter(focus_id(), egui::EventFilter { tab: false, horizontal_arrows: true, vertical_arrows: true, escape: true }));
            toggled = self.keys(&ctx, look.hide_ignored, &mut events);
        }
        let rows = self.rows(look.hide_ignored);
        let mut scroll = egui::ScrollArea::vertical().id_salt("folder-tree").auto_shrink([false, false]);
        let at = |p: &Path| rows.iter().position(|r| matches!(r, Row::Entry(e, _) if e.path == p));
        let mut revealed = false;
        if let Some(i) = self.reveal.as_deref().and_then(at) {
            let y = i as f32 * ROW;
            let (top, h) = (self.view.0, area.height());
            if y < top || y + ROW > top + h {
                scroll = scroll.vertical_scroll_offset((y - h / 2.0).max(0.0));
            }
            revealed = true;
        }
        let out = scroll.show_rows(ui, ROW, rows.len(), |ui, range| {
            let width = ui.available_width();
            for row in &rows[range] {
                let (Row::Entry(_, depth) | Row::Note(_, depth)) = row;
                let (_, rect) = ui.allocate_space(vec2(width, ROW));
                // Named after the file, so that an open menu stays with it
                // when the list changes.
                let r = match row {
                    Row::Entry(e, _) => ui.interact(rect, ui.scope_id().with(&e.path), Sense::click()),
                    Row::Note(..) => ui.interact(rect, ui.scope_id().with(("note", rect.top() as i32)), Sense::hover()),
                };
                // Very deep rows stay readable in a narrow panel.
                let x = rect.left() + 8.0 + (*depth as f32 * 14.0).min(width * 0.6);
                let e = match row {
                    Row::Entry(e, _) => e,
                    Row::Note(n, _) => {
                        line(ui, n, x + 18.0, rect, t.text_faint);
                        r.on_hover_text(n);
                        continue;
                    }
                };
                let unfolded = e.dir && self.open.contains(&e.path);
                let current = !e.dir && active == Some(e.path.as_path());
                let chosen = focused && self.chosen.as_ref() == Some(&e.path);
                if chosen {
                    ui.painter().rect_stroke(rect.shrink(1.0), CornerRadius::same(6), Stroke::new(1.0, t.accent), egui::StrokeKind::Inside);
                }
                if current || r.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(6), if current { crate::theme::mix(t.chrome, t.accent, 0.18) } else { t.hover });
                }
                let dim = e.name.starts_with('.') || e.ignored;
                let color = if current { t.text } else if dim { t.text_faint } else { t.text_dim };
                if e.dir {
                    let caret = if unfolded { icon::CARET_DOWN } else { icon::CARET_RIGHT };
                    ui.painter().text(pos2(x + 5.0, rect.center().y), Align2::CENTER_CENTER, caret, FontId::proportional(11.0), color);
                }
                let glyph = match (e.dir, unfolded) {
                    (true, true) => icon::FOLDER_OPEN,
                    (true, false) => icon::FOLDER,
                    _ => icon::FILE_TEXT,
                };
                let tint = if e.dir { t.accent } else { color };
                ui.painter().text(pos2(x + 20.0, rect.center().y), Align2::CENTER_CENTER, glyph, FontId::proportional(14.0), tint);
                let cut = line(ui, &e.name, x + 32.0, rect, color);
                r.widget_info(|| {
                    if e.dir {
                        egui::WidgetInfo::selected(egui::Role::DisclosureTriangle, true, unfolded, &e.name)
                    } else {
                        egui::WidgetInfo::selected(egui::Role::Button, true, chosen, &e.name)
                    }
                });
                if r.clicked() {
                    if e.dir {
                        toggled = Some(e.path.clone());
                    } else {
                        events.push(Event::OpenFile(e.path.clone()));
                    }
                }
                r.context_menu(|ui| {
                    if !e.dir && ui.button("Open").clicked() {
                        events.push(Event::OpenFile(e.path.clone()));
                    }
                    let dir = if e.dir { e.path.clone() } else { e.path.parent().map(Path::to_path_buf).unwrap_or_default() };
                    if ui.button("New File…").clicked() {
                        events.push(Event::NewFile(dir.clone()));
                    }
                    if ui.button("New Folder…").clicked() {
                        events.push(Event::NewFolder(dir));
                    }
                    ui.separator();
                    if ui.add(egui::Button::new("Rename…").shortcut_text("F2")).clicked() {
                        events.push(Event::Rename(e.path.clone()));
                    }
                    if ui.button("Move to Trash…").clicked() {
                        events.push(Event::Trash(e.path.clone()));
                    }
                    ui.separator();
                    if ui.button("Copy Path").clicked() {
                        events.push(Event::CopyPath(e.path.clone()));
                    }
                    if ui.button("Show in File Manager").clicked() {
                        let dir = if e.dir { Some(e.path.as_path()) } else { e.path.parent() };
                        events.extend(dir.map(|d| Event::Reveal(d.to_path_buf())));
                    }
                });
                if cut {
                    r.on_hover_text(&e.name);
                }
            }
        });
        self.view = (out.state.clamped_offset().y, area.height());
        if revealed {
            self.reveal = None;
        }
        if let Some(d) = toggled {
            // The second click of a double-click would fold it again.
            let again = ctx.input(|i| i.pointer.any_released()) && self.last_click.as_ref().is_some_and(|(p, at)| *p == d && at.elapsed().as_millis() < 300);
            if !again {
                self.toggle(&d, &ctx);
            }
            self.last_click = Some((d, std::time::Instant::now()));
        }
        if refresh {
            self.refresh(&ctx);
        }
        events
    }

    /// Arrow keys and the like. Returns a folder to fold or unfold.
    fn keys(&mut self, ctx: &egui::Context, hide: bool, events: &mut Vec<Event>) -> Option<PathBuf> {
        use egui::{Key, Modifiers};
        let all: Vec<(PathBuf, bool)> = self.rows(hide).into_iter().filter_map(|r| if let Row::Entry(e, _) = r { Some((e.path.clone(), e.dir)) } else { None }).collect();
        let hit = |k: Key| ctx.input_mut(|i| i.count_and_consume_key(Modifiers::NONE, k));
        let page = ((self.view.1 / ROW) as usize).max(1);
        let mut i = self.chosen.as_ref().and_then(|c| all.iter().position(|a| a.0 == *c));
        if hit(Key::Escape) > 0 {
            events.push(Event::Leave);
        }
        let last = all.len().checked_sub(1)?;
        let mut toggled = None;
        let before = i;
        for (k, by) in [(Key::ArrowDown, 1), (Key::ArrowUp, -1), (Key::PageDown, page as isize), (Key::PageUp, -(page as isize)), (Key::Home, isize::MIN / 4), (Key::End, isize::MAX / 4)] {
            for _ in 0..hit(k) {
                i = Some(i.map_or(0, |i| (i as isize).saturating_add(by).clamp(0, last as isize) as usize));
            }
        }
        let i = i?;
        let (path, dir) = &all[i];
        let unfolded = *dir && self.open.contains(path);
        let (right, left) = (hit(Key::ArrowRight), hit(Key::ArrowLeft));
        let enter = hit(Key::Enter) + hit(Key::Space);
        if *dir && (enter > 0 || right > 0 && !unfolded || left > 0 && unfolded) {
            toggled = Some(path.clone());
        } else if enter > 0 {
            events.push(Event::OpenFile(path.clone()));
            events.push(Event::Leave);
        }
        if hit(Key::F2) > 0 {
            events.push(Event::Rename(path.clone()));
        }
        if hit(Key::Delete) > 0 {
            events.push(Event::Trash(path.clone()));
        }
        let mut chosen = path.clone();
        if left > 0 && toggled.is_none() {
            if let Some(up) = path.parent().filter(|p| *p != self.root) {
                chosen = up.to_path_buf();
            }
        }
        if before != Some(i) || self.chosen.as_ref() != Some(&chosen) {
            self.reveal = Some(chosen.clone());
        }
        self.chosen = Some(chosen);
        toggled
    }
}

/// One line of text cut off at the right edge. Returns whether it was cut.
fn line(ui: &Ui, text: &str, x: f32, rect: egui::Rect, color: Color32) -> bool {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), FontId::proportional(13.0), color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - 6.0 - x).max(10.0));
    let g = ui.painter().layout_job(job);
    let cut = g.elided;
    ui.painter().galley(pos2(x, rect.center().y - g.size().y / 2.0), g, color);
    cut
}

/// Control and direction characters could make a name look like another one.
pub fn clean(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_control() || matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { '\u{fffd}' } else { c })
        .collect()
}

/// Folders first, then files, both by name. Links count as what they lead to.
fn list(dir: &Path) -> Listing {
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(e) => return Listing { error: Some(format!("Could not be read: {e}")), ..Default::default() },
    };
    let mut l = Listing::default();
    for e in rd.flatten() {
        let name = e.file_name();
        if name == ".git" {
            continue;
        }
        let path = e.path();
        let dir = match e.file_type() {
            Ok(t) if t.is_symlink() => path.is_dir(),
            Ok(t) => t.is_dir(),
            Err(_) => false,
        };
        l.entries.push(Entry { path, name: clean(&name.to_string_lossy()), dir, ignored: false });
    }
    let names: Vec<PathBuf> = l.entries.iter().map(|e| e.path.clone()).collect();
    let ignored = crate::files::ignored(dir, &names);
    l.entries.iter_mut().for_each(|e| e.ignored = ignored.contains(&e.path));
    l.entries.sort_by_cached_key(|e| (!e.dir, e.name.to_lowercase(), e.path.clone()));
    l.more = l.entries.len() > MAX_ENTRIES;
    l.entries.truncate(MAX_ENTRIES);
    l.entries.shrink_to_fit();
    l
}

/// The frame around the panel.
pub fn frame(t: &Theme) -> egui::Frame {
    egui::Frame::NONE.fill(t.chrome).inner_margin(egui::Margin { left: 6, right: 4, top: 2, bottom: 4 }).stroke(Stroke::NONE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_order_links_and_errors() {
        let d = std::env::temp_dir().join(format!("shirusu-tree-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("zdir")).unwrap();
        std::fs::create_dir_all(d.join(".git")).unwrap();
        for f in ["b.txt", "A.txt", ".env", "x\u{202e}gpj.sh"] {
            std::fs::write(d.join(f), "").unwrap();
        }
        std::os::unix::fs::symlink(&d, d.join("loop")).unwrap();
        std::os::unix::fs::symlink("/nonexistent", d.join("dead")).unwrap();
        let l = list(&d);
        let names: Vec<_> = l.entries.iter().map(|e| (e.name.as_str(), e.dir)).collect();
        assert_eq!(
            names,
            [("loop", true), ("zdir", true), (".env", false), ("A.txt", false), ("b.txt", false), ("dead", false), ("x\u{fffd}gpj.sh", false)]
        );
        assert!(list(&d.join("gone")).error.is_some());

        // A link to its own folder unfolds as far as the user asks, no further.
        let ctx = egui::Context::default();
        let mut t = Tree::new(d.clone(), &ctx);
        let mut p = d.clone();
        for _ in 0..30 {
            p = p.join("loop");
            t.lists.insert(p.clone(), list(&p));
            t.open.insert(p.clone());
        }
        t.lists.insert(d.clone(), list(&d));
        assert_eq!(t.rows(false).len(), 31 * 7);
        std::fs::remove_dir_all(&d).unwrap();
    }
}

#[cfg(test)]
#[path = "regress_tree.rs"]
mod regress_tree;
