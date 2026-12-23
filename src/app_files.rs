//! The parts of the window that work on a whole folder: searching in files,
//! opening one by its name, and making, renaming and trashing them.

use super::*;
use crate::files::{self, Hit};
use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub(super) const FILES_FIELD: &str = "find-files-field";
const NAME_FIELD: &str = "name-field";

// ------------------------------------------------------------ search in files

#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Where {
    Folder,
    Tabs,
    File,
}

pub(super) struct Found {
    /// The tab, if it is an open one without a file.
    doc: Option<u64>,
    path: Option<PathBuf>,
    title: String,
    folder: String,
    pub hits: Vec<Hit>,
}

#[derive(Default)]
pub(super) struct FindFiles {
    pub query: search::Query,
    pub globs: String,
    /// Also files that `.gitignore` leaves out.
    all: bool,
    place: Option<Where>,
    root: PathBuf,
    search: Option<files::Search>,
    pub found: Vec<Found>,
    folded: HashSet<usize>,
    /// Files searched, and whether there is more; `None` while searching.
    pub done: Option<(usize, bool)>,
    error: Option<String>,
    /// Give the field the keyboard.
    focus: bool,
    /// The one opened last: file and match.
    at: Option<(usize, usize)>,
    /// What `found` belongs to.
    searched: Option<(search::Query, String, bool, Where)>,
    /// Show what the matches would become.
    pub replacing: bool,
    pub with: String,
    work: Option<mpsc::Receiver<crate::replace::Report>>,
    /// What was replaced on disk, to take it back.
    pub undo: Vec<crate::replace::Changed>,
    undoing: Option<mpsc::Receiver<crate::replace::Report>>,
    /// Replaced in tabs, while the files on disk are still worked on.
    tabs: usize,
    /// Files that were left alone.
    skipped: Vec<(PathBuf, String)>,
    pub note: Option<String>,
}

// ------------------------------------------------------------ open by name

pub(super) struct Quick {
    rx: Option<mpsc::Receiver<Vec<PathBuf>>>,
    stop: Arc<AtomicBool>,
    /// Shown name, the same in lower case, and the file.
    list: Vec<(String, String, PathBuf)>,
    /// The best for this text.
    best: Option<(String, Vec<usize>)>,
}

impl Drop for Quick {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

impl Quick {
    fn add(&mut self, p: PathBuf, root: Option<&Path>) {
        let shown = root.and_then(|r| p.strip_prefix(r).ok()).unwrap_or(&p).display().to_string();
        self.list.push((shown.clone(), shown.to_lowercase(), p));
    }

    pub fn waiting(&self) -> bool {
        self.rx.is_some()
    }

    /// The files that fit best, best first.
    pub fn best(&mut self, q: &str, root: Option<&Path>) -> Vec<(String, PathBuf)> {
        if let Some(r) = self.rx.as_ref().map(|rx| rx.try_recv()) {
            match r {
                Ok(files) => {
                    let known: HashSet<PathBuf> = self.list.iter().map(|f| f.2.clone()).collect();
                    for p in files.into_iter().filter(|p| !known.contains(p)) {
                        self.add(p, root);
                    }
                    (self.rx, self.best) = (None, None);
                }
                Err(mpsc::TryRecvError::Disconnected) => self.rx = None,
                Err(_) => {}
            }
        }
        if self.best.as_ref().is_none_or(|b| b.0 != q) {
            let mut all: Vec<(i32, usize)> = Vec::new();
            for (i, (_, low, _)) in self.list.iter().enumerate() {
                let name = low.rsplit('/').next().unwrap_or(low);
                // Its own name counts more than the folders it is in.
                let score = fuzzy(q, name).map(|s| s + 2000).or_else(|| fuzzy(q, low));
                all.extend(score.map(|s| (s, i)));
            }
            if !q.is_empty() {
                all.sort_by_key(|(s, i)| (std::cmp::Reverse(*s), *i));
            }
            self.best = Some((q.to_string(), all.into_iter().take(200).map(|(_, i)| i).collect()));
        }
        let best = self.best.as_ref().map(|b| b.1.as_slice()).unwrap_or_default();
        best.iter().map(|&i| (self.list[i].0.clone(), self.list[i].2.clone())).collect()
    }
}

/// `name:12:3` is a file and a place in it.
pub(super) fn with_line(q: &str) -> (&str, Option<(usize, Option<usize>)>) {
    let number = |s: &str| s.parse::<usize>().ok().filter(|_| !s.is_empty());
    match q.rsplit_once(':') {
        Some((a, "")) => (with_line(a).0, with_line(a).1),
        Some((a, n)) => match (number(n), a.rsplit_once(':').and_then(|(f, l)| Some((f, number(l)?)))) {
            (Some(c), Some((f, l))) => (f, Some((l, Some(c)))),
            (Some(l), None) => (a, Some((l, None))),
            _ => (q, None),
        },
        None => (q, None),
    }
}

// ------------------------------------------------------------ names

#[derive(Clone, Debug, PartialEq)]
pub(super) enum NameFor {
    File(PathBuf),
    Folder(PathBuf),
    Rename(PathBuf),
    /// A name for the last macro.
    Macro,
}

pub(super) struct NameDialog {
    pub what: NameFor,
    pub text: String,
    pub error: Option<String>,
    fresh: bool,
}

/// The real folder a name is in, and the name itself: a link stays a link.
pub(super) fn placed(p: &Path) -> PathBuf {
    match (p.parent().and_then(|d| d.canonicalize().ok()), p.file_name()) {
        (Some(d), Some(n)) => d.join(n),
        _ => p.to_path_buf(),
    }
}

/// Which tab has a file, whatever name it is given: each path is looked up once.
pub(super) struct Tabs(std::collections::HashMap<PathBuf, u64>, std::collections::HashMap<PathBuf, u64>);

impl Tabs {
    pub fn of<'a>(docs: impl Iterator<Item = &'a Document>) -> Tabs {
        let (mut real, mut named) = (std::collections::HashMap::new(), std::collections::HashMap::new());
        for d in docs {
            let Some(p) = &d.path else { continue };
            real.entry(p.clone()).or_insert(d.id);
            if let Ok(r) = p.canonicalize() {
                real.entry(r).or_insert(d.id);
            }
            named.entry(placed(p)).or_insert(d.id);
        }
        Tabs(real, named)
    }
    /// `name`: also one that does not exist yet.
    pub fn find(&self, p: &Path, name: bool) -> Option<u64> {
        let real = || self.0.get(&p.canonicalize().ok()?);
        self.0.get(p).or_else(real).or_else(|| self.1.get(&placed(p)).filter(|_| name)).copied()
    }
}

impl App {
    /// A window in front of everything waits for an answer.
    pub(super) fn asking(&self) -> bool {
        self.confirm_close.is_some() || !self.asks.is_empty() || self.name_dialog.is_some() || self.settings_win.is_some()
    }

    fn search_root(&self) -> Option<PathBuf> {
        self.tree.as_ref().map(|t| t.root().to_path_buf()).or_else(|| self.doc().path.as_ref()?.parent().map(Path::to_path_buf))
    }

    pub(super) fn open_find_files(&mut self, place: Where) {
        let d = self.doc();
        let chosen = d.has_selection().then(|| d.selected_text()).filter(|t| !t.contains('\n') && t.len() < 500);
        let from_bar = (place == Where::File).then(|| self.search.query.clone()).filter(|q| !q.text.is_empty());
        let f = self.find_files.get_or_insert_with(|| self.find_kept.take().unwrap_or_default());
        if let Some(q) = from_bar.clone() {
            f.query = q;
        } else if let Some(t) = chosen {
            f.query.text = t;
        }
        f.place = Some(place);
        f.focus = true;
        if from_bar.is_some() {
            self.start_search();
        }
    }

    pub(super) fn start_search(&mut self) {
        let root = self.search_root();
        let Some(mut f) = self.find_files.take() else { return };
        f.found.clear();
        f.folded.clear();
        (f.search, f.done, f.error, f.at) = (None, None, None, None);
        let place = f.place.unwrap_or(Where::Folder);
        f.note = None;
        f.skipped.clear();
        f.searched = Some((f.query.clone(), f.globs.clone(), f.all, place));
        if place == Where::Folder {
            if let Some(root) = root {
                // Under the name the search finds it by, which may lead through a link.
                let base = root.canonicalize().unwrap_or_else(|_| root.clone());
                let named = |p: &PathBuf| {
                    let real = p.canonicalize().unwrap_or_else(|_| p.clone());
                    real.strip_prefix(&base).map(|r| root.join(r)).unwrap_or(real)
                };
                let edited = self.docs.iter().filter(|d| d.has_edits() && !d.pending_load);
                let open = edited.filter_map(|d| Some((named(d.path.as_ref()?), d.rope.to_string()))).collect();
                let ctx = self.ctx.clone();
                match files::search(&root, &f.query, &f.globs, f.all, open, move || ctx.request_repaint()) {
                    Ok(s) => f.search = Some(s),
                    Err(e) => f.error = Some(e),
                }
                f.root = root;
            } else {
                f.error = Some("Open a folder first (Ctrl+Shift+O)".into());
            }
        } else {
            match f.query.build() {
                Ok(Some(re)) => {
                    let mut left = files::MAX_HITS;
                    let mut n = 0;
                    for (i, d) in self.docs.iter_mut().enumerate() {
                        if place == Where::File && i != self.active || left == 0 {
                            continue;
                        }
                        if d.pending_load {
                            let _ = d.load_now(None);
                        }
                        n += 1;
                        let hits = files::hits(&re, &d.rope.to_string(), left);
                        left = left.saturating_sub(hits.iter().map(|h| h.count).sum());
                        if !hits.is_empty() {
                            let folder = d.path.as_ref().and_then(|p| p.parent()).map(|p| p.display().to_string()).unwrap_or_default();
                            f.found.push(Found { doc: Some(d.id), path: d.path.clone(), title: d.title(), folder, hits });
                        }
                    }
                    f.done = Some((n, left == 0));
                }
                Ok(None) => f.error = Some("Nothing to search for".into()),
                Err(e) => f.error = Some(e),
            }
        }
        self.find_files = Some(f);
    }

    pub(super) fn find_files_ui(&mut self, ui: &mut Ui) {
        let t = self.theme.clone();
        let ctx = ui.ctx().clone();
        let root = self.search_root();
        let Some(mut f) = self.find_files.take() else { return };
        let mut open = true;
        let mut go = false;
        // What the threads have found.
        let mut news = Vec::new();
        if let Some(s) = &f.search {
            while let Ok(x) = s.rx.try_recv() {
                news.push(x);
            }
        }
        let shown = f.at.and_then(|(i, _)| f.found.get(i)).map(|x| x.path.clone());
        for x in news {
            match x {
                files::Found::File(h) => {
                    let rel = h.path.strip_prefix(&f.root).unwrap_or(&h.path).to_path_buf();
                    let folder = rel.parent().map(|p| p.display().to_string()).unwrap_or_default();
                    let title = rel.file_name().map(|n| tree::clean(&n.to_string_lossy())).unwrap_or_default();
                    // Sorted as they come in; what is folded or chosen moves along.
                    let at = f.found.partition_point(|x| x.path.as_ref() < Some(&h.path));
                    f.found.insert(at, Found { doc: None, path: Some(h.path), title, folder, hits: h.hits });
                    f.folded = f.folded.iter().map(|&i| if i >= at { i + 1 } else { i }).collect();
                    if let Some(p) = &shown {
                        let i = f.found.iter().position(|x| x.path == *p);
                        f.at = f.at.zip(i).map(|(a, i)| (i, a.1));
                    }
                }
                files::Found::Done { files, more } => (f.done, f.search) = (Some((files, more)), None),
            }
        }

        let mut place = f.place.unwrap_or(Where::Folder);
        // Too long for what is left of the line: then it has one of its own.
        let mut below = None;
        let wide = ui.available_width();
        let small = wide < 700.0;
        let line = if small { Layout::left_to_right(Align::Center).with_main_wrap(true) } else { Layout::left_to_right(Align::Center) };
        ui.allocate_ui_with_layout(vec2(wide, 24.0), line, |ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            let r = ui.add(egui::TextEdit::singleline(&mut f.query.text).hint_text("Find in files").desired_width(if small { wide - 40.0 } else { (wide * 0.24).clamp(90.0, 320.0) }).id(egui::Id::unique(FILES_FIELD)));
            if f.focus {
                r.request_focus();
                f.focus = !ui.is_visible() || ctx.input(|i| i.pointer.any_down());
                ctx.request_repaint();
            }
            let closer = |ui: &mut Ui| named(ui.add(egui::Button::new(icon::X).frame_when_inactive(false)), "Close (Esc)").clicked();
            if small && closer(ui) {
                open = false;
            }
            let mut enter = r.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
            if enter {
                r.request_focus();
            }
            let mut fields = r.has_focus();
            for (on, label, tip) in [(&mut f.query.case, "Aa", "Match case"), (&mut f.query.whole_word, "ab", "Whole word"), (&mut f.query.regex, ".*", "Regular expression")] {
                let r = ui.add(egui::Button::new(RichText::new(label).size(13.0)).selected(*on).frame_when_inactive(false)).on_hover_text(tip);
                let now = *on;
                r.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, now, tip));
                if r.clicked() {
                    *on = !*on;
                }
            }
            let name = |w: Where| match w {
                Where::Folder => "Folder",
                Where::Tabs => "Open tabs",
                Where::File => "This file",
            };
            egui::ComboBox::from_id_salt("find-where").selected_text(name(place)).width(86.0).show_ui(ui, |ui| {
                for w in [Where::Folder, Where::Tabs, Where::File] {
                    ui.selectable_value(&mut place, w, name(w));
                }
            });
            if place == Where::Folder {
                let r = ui.add(egui::TextEdit::singleline(&mut f.globs).hint_text("Files: *.rs, !tests/**").desired_width((wide * 0.15).clamp(80.0, 220.0))).on_hover_text("Only these files, separated by commas. With ! in front: not these.");
                let e = r.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                if e {
                    r.request_focus();
                }
                enter |= e;
                fields |= r.has_focus();
                if named(ui.add(egui::Button::new(icon::EYE_SLASH).selected(f.all).frame_when_inactive(false)), "Also search files that .gitignore leaves out").clicked() {
                    f.all = !f.all;
                }
            }
            if named(ui.add(egui::Button::new(icon::SWAP).selected(f.replacing).frame_when_inactive(false)), "Replace in files").clicked() {
                f.replacing = !f.replacing;
            }
            if f.search.is_some() {
                if ui.button("Stop").clicked() {
                    f.search = None;
                    f.done = Some((0, true));
                }
            } else if ui.button("Search").clicked() {
                go = true;
            }
            go |= enter;
            let n: usize = f.found.iter().flat_map(|x| &x.hits).map(|h| h.count).sum();
            let text = if let Some(n) = &f.note {
                RichText::new(n).color(t.text_dim)
            } else if let Some(e) = &f.error {
                RichText::new(e).color(t.error)
            } else if f.search.is_some() {
                RichText::new(format!("{n} found, searching…")).color(t.text_dim)
            } else if let Some((_, more)) = f.done {
                let (s, x) = (if n == 1 { "" } else { "es" }, if f.found.len() == 1 { "" } else { "s" });
                RichText::new(if n == 0 { "Nothing found".into() } else { format!("{n}{} match{s} in {} file{x}", if more { "+" } else { "" }, f.found.len()) }).color(t.text_dim)
            } else {
                let what = root.as_ref().filter(|_| place == Where::Folder).map(|r| format!("in {}", tree::clean(&r.display().to_string()))).unwrap_or_default();
                RichText::new(what).color(t.text_faint)
            };
            let side = if small { Layout::left_to_right(Align::Center) } else { Layout::right_to_left(Align::Center) };
            ui.with_layout(side, |ui| {
                if !small && closer(ui) {
                    open = false;
                }
                if wide > 900.0 {
                    ui.add(egui::Label::new(text.size(12.5)).truncate());
                } else {
                    below = Some(text.size(12.5));
                }
            });
            if fields && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) || ctx.input(|i| i.key_pressed(Key::Escape)) && r.lost_focus() {
                open = false;
            }
        });
        f.place = Some(place);
        if f.replacing {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let r = ui.add(egui::TextEdit::singleline(&mut f.with).hint_text("Replace with").desired_width(if small { wide - 40.0 } else { (wide * 0.24).clamp(90.0, 320.0) }).id(egui::Id::unique("files-replace-field")));
                if r.has_focus() && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                    open = false;
                }
                let same = f.searched.as_ref().is_some_and(|s| *s == (f.query.clone(), f.globs.clone(), f.all, place));
                let more = f.done.is_some_and(|d| d.1);
                let ready = same && f.done.is_some() && !more && f.work.is_none() && f.undoing.is_none() && !f.found.is_empty();
                let b = ui.add_enabled(ready, egui::Button::new("Replace All…")).on_disabled_hover_text(if more { "Not all matches are shown. Search for less at a time." } else { "Search first" });
                if b.clicked() {
                    let count = f.found.iter().flat_map(|x| &x.hits).map(|h| h.count).sum();
                    self.asks.push(Ask::ReplaceFiles { files: f.found.len(), count });
                }
                if f.work.is_some() {
                    ui.label(RichText::new("Replacing…").color(t.text_dim));
                } else if f.undoing.is_some() {
                    ui.label(RichText::new("Putting back…").color(t.text_dim));
                } else if !f.undo.is_empty() && ui.button("Undo Replacing").clicked() {
                    let (tx, rx) = mpsc::channel();
                    let (old, c) = (std::mem::take(&mut f.undo), ctx.clone());
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::replace::undo(old));
                        c.request_repaint();
                    });
                    f.undoing = Some(rx);
                    f.skipped.clear();
                    f.searched = None;
                }
                if !f.skipped.is_empty() {
                    let why: Vec<String> = f.skipped.iter().take(20).map(|(p, w)| format!("{}: {w}", tree::clean(&p.display().to_string()))).collect();
                    ui.label(RichText::new(format!("{} left alone", f.skipped.len())).color(t.error)).on_hover_text(why.join("\n"));
                }
            });
        }
        if let Some(text) = below {
            ui.add(egui::Label::new(text).truncate());
        }
        ui.add_space(4.0);

        // The rows on screen only.
        let mut rows: Vec<(usize, Option<usize>)> = Vec::new();
        for (i, x) in f.found.iter().enumerate() {
            rows.push((i, None));
            if !f.folded.contains(&i) {
                rows.extend((0..x.hits.len()).map(|k| (i, Some(k))));
            }
        }
        let mut chosen = None;
        let new = f.replacing.then(|| search::preview(&f.query, &f.with));
        egui::ScrollArea::vertical().id_salt("found").min_scrolled_height(22.0).auto_shrink([false, false]).show_rows(ui, 22.0, rows.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for &(i, k) in &rows[range] {
                let x = &f.found[i];
                let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                let now = k.is_some() && f.at == k.map(|k| (i, k));
                if now || r.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(5), if now { mix(t.chrome, t.accent, 0.18) } else { t.hover });
                }
                let y = rect.center().y;
                let p = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                match k {
                    None => {
                        let caret = if f.folded.contains(&i) { icon::CARET_RIGHT } else { icon::CARET_DOWN };
                        p.text(pos2(rect.left() + 10.0, y), Align2::CENTER_CENTER, caret, FontId::proportional(11.0), t.text_dim);
                        let a = p.text(pos2(rect.left() + 22.0, y), Align2::LEFT_CENTER, &x.title, FontId::proportional(13.0), t.text);
                        let b = p.text(pos2(a.right() + 8.0, y), Align2::LEFT_CENTER, x.hits.iter().map(|h| h.count).sum::<usize>(), FontId::proportional(11.5), t.accent);
                        p.text(pos2(b.right() + 8.0, y), Align2::LEFT_CENTER, &x.folder, FontId::proportional(12.0), t.text_faint);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {} lines", x.title, x.hits.len())));
                        if r.clicked() && !f.folded.remove(&i) {
                            f.folded.insert(i);
                        }
                    }
                    Some(n) => {
                        let h = &x.hits[n];
                        let font = FontId::monospace(12.5);
                        p.text(pos2(rect.left() + 64.0, y), Align2::RIGHT_CENTER, h.line, font.clone(), t.gutter_text);
                        let mut job = egui::text::LayoutJob::default();
                        // 0: around a match, 1: a match, 2: what it becomes.
                        let old = new.is_some();
                        let mut add = |s: &str, kind: u8| {
                            let (color, back) = match kind {
                                0 => (t.text_dim, Color32::TRANSPARENT),
                                1 if old => (t.text_dim, mix(t.chrome, t.error, 0.22)),
                                _ => (t.text, mix(t.chrome, t.accent, 0.35)),
                            };
                            let strikethrough = if kind == 1 && old { Stroke::new(1.0, t.text_dim) } else { Stroke::NONE };
                            job.append(&s.replace('\t', "  ").replace('\n', "⏎"), 0.0, egui::TextFormat { font_id: font.clone(), color, background: back, strikethrough, ..Default::default() });
                        };
                        let mut at = 0;
                        for (k, &(a, b)) in h.marks.iter().enumerate() {
                            add(&h.text[at..a], 0);
                            add(&h.text[a..b], 1);
                            if let Some(new) = &new {
                                add(&new(h.groups.get(k).map_or(&[], |g| g)), 2);
                            }
                            at = b;
                        }
                        add(&h.text[at..], 0);
                        job.wrap.max_width = f32::INFINITY;
                        let g = p.layout_job(job);
                        p.galley(pos2(rect.left() + 76.0, y - g.size().y / 2.0), g, t.text);
                        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("line {}: {}", h.line, h.text)));
                        if r.clicked() {
                            chosen = Some((i, n));
                        }
                    }
                }
            }
        });
        if let Some((i, n)) = chosen {
            f.at = Some((i, n));
            let x = &f.found[i];
            let h = &x.hits[n];
            self.actions.push(Action::OpenAt { doc: x.doc, path: x.path.clone(), line: h.line, col: h.col, len: h.len });
        }
        if open {
            self.find_files = Some(f);
        } else {
            // The search stops, but what was replaced can still be taken back.
            f.search = None;
            if f.done.is_none() {
                f.found.clear();
                f.folded.clear();
                f.at = None;
                f.searched = None;
            }
            self.find_kept = Some(f);
        }
        if go {
            self.start_search();
        }
        if !open {
            self.editor.focus(&ctx);
        }
    }

    /// Replace in everything that was found: in tabs what is open, on disk the rest.
    pub(super) fn replace_in_files(&mut self) {
        let Some(mut f) = self.find_files.take() else { return };
        let mut on_disk = Vec::new();
        let mut r = crate::replace::Report::default();
        let re = f.query.build().ok().flatten();
        let tabs = Tabs::of(self.docs.iter().filter(|d| !d.pending_load));
        for x in std::mem::take(&mut f.found) {
            let id = x.doc.or_else(|| tabs.find(x.path.as_ref()?, false));
            let Some(d) = self.docs.iter_mut().find(|d| Some(d.id) == id && !d.pending_load) else {
                on_disk.extend(x.path.map(|p| (p, x.hits)));
                continue;
            };
            let name = x.path.clone().unwrap_or_else(|| d.title().into());
            if d.locked() {
                r.skipped.push((name, "it is read-only".into()));
                continue;
            }
            if re.as_ref().is_none_or(|re| files::hits(re, &d.rope.to_string(), files::MAX_HITS) != x.hits) {
                r.skipped.push((name, "it changed since the search".into()));
                continue;
            }
            let mut s = SearchState::new(f.query.clone(), f.with.clone());
            let within = d.search_in.take();
            r.count += search::replace_all(&mut s, d);
            d.search_in = within;
        }
        self.search.invalidate();
        f.undo.clear();
        f.searched = None;
        f.at = None;
        f.skipped.clear();
        if on_disk.is_empty() {
            self.replaced(&mut f, r);
        } else {
            f.note = Some("Replacing…".into());
            f.skipped = std::mem::take(&mut r.skipped);
            f.tabs = r.count;
            let ctx = self.ctx.clone();
            f.work = Some(crate::replace::start(on_disk, f.query.clone(), f.with.clone(), move || ctx.request_repaint()));
        }
        self.find_files = Some(f);
    }

    /// See whether replacing or taking it back is done, also with the panel closed.
    pub(super) fn poll_replacing(&mut self) {
        let shown = self.find_files.is_some();
        let Some(mut f) = self.find_files.take().or_else(|| self.find_kept.take()) else { return };
        let mut news = false;
        if let Some(r) = f.undoing.as_ref().and_then(|w| w.try_recv().ok()) {
            f.undoing = None;
            f.note = Some(format!("{} file{} put back", r.count, if r.count == 1 { "" } else { "s" }));
            (f.skipped, f.undo) = (r.skipped, r.changed);
            news = true;
        }
        if let Some(r) = f.work.as_ref().and_then(|w| w.try_recv().ok()) {
            f.work = None;
            self.replaced(&mut f, r);
            news = true;
        }
        if news {
            // Rules may be among them.
            self.docs.iter_mut().for_each(|d| d.styled = None);
        }
        // The window was to be closed and waited for this.
        let close = news && std::mem::take(&mut self.close_work) == Some(false);
        if close {
            self.asks.retain(|a| *a != Ask::CloseWork);
            if f.skipped.is_empty() {
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if shown && !close {
            self.find_files = Some(f);
            return;
        }
        if news {
            let left = if f.skipped.is_empty() { String::new() } else { format!(", {} left alone", f.skipped.len()) };
            self.toast(format!("{}{left}", f.note.as_deref().unwrap_or_default()), !f.skipped.is_empty());
        }
        if shown { self.find_files = Some(f) } else { self.find_kept = Some(f) }
    }

    /// Files are being replaced or put back.
    pub(super) fn at_work(&self) -> bool {
        self.find_files.as_ref().or(self.find_kept.as_ref()).is_some_and(|f| f.work.is_some() || f.undoing.is_some())
    }

    fn replaced(&mut self, f: &mut FindFiles, r: crate::replace::Report) {
        let n = r.count + std::mem::take(&mut f.tabs);
        f.note = Some(format!("{n} replaced"));
        f.skipped.extend(r.skipped);
        f.undo = r.changed;
        if let Some(t) = &mut self.tree {
            t.refresh(&self.ctx);
        }
    }

    pub(super) fn open_at(&mut self, doc: Option<u64>, path: Option<PathBuf>, line: usize, col: usize, len: usize) {
        match (doc.and_then(|id| self.index_of(id)), path) {
            (Some(i), _) => self.active = i,
            (None, Some(p)) => {
                self.open_again(p.clone());
                if self.doc().path.as_ref().is_none_or(|q| !state::same_file(q, &p)) {
                    return;
                }
            }
            _ => return self.toast("This tab was closed", true),
        }
        let d = self.doc_mut();
        if d.pending_load && d.is_loading() {
            d.wanted_line = Some((line.saturating_sub(1), col));
            return;
        }
        if d.pending_load {
            let _ = d.load_now(None);
        }
        d.md_reading = false;
        let p = editor::pos_of(d, line.saturating_sub(1), col);
        d.select(p, p + len);
        self.search.invalidate();
        self.editor.focus(&self.ctx.clone());
    }

    // ------------------------------------------------------------ open by name

    pub(super) fn start_quick(&mut self) {
        let stop = Arc::new(AtomicBool::new(false));
        let mut q = Quick { rx: None, stop: stop.clone(), list: Vec::new(), best: None };
        let root = self.tree.as_ref().map(|t| t.root().to_path_buf());
        // What was used last comes first.
        for p in self.recent.iter().filter(|p| p.is_file()) {
            q.add(p.clone(), root.as_deref());
        }
        for p in self.docs.iter().filter_map(|d| d.path.clone()) {
            if !self.recent.contains(&p) {
                q.add(p, root.as_deref());
            }
        }
        if let Some(root) = root {
            let (tx, rx) = mpsc::channel();
            let ctx = self.ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(files::list(&root, &stop));
                ctx.request_repaint();
            });
            q.rx = Some(rx);
        }
        self.quick = Some(q);
    }

    // ------------------------------------------------------------ names and trash

    pub(super) fn ask_name(&mut self, what: NameFor) {
        let text = match &what {
            NameFor::Rename(p) => p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            _ => String::new(),
        };
        self.name_dialog = Some(NameDialog { what, text, error: None, fresh: true });
    }

    pub(super) fn name_ui(&mut self, ctx: &egui::Context) {
        let Some(mut n) = self.name_dialog.take() else { return };
        let t = self.theme.clone();
        let (title, button) = match &n.what {
            NameFor::File(_) => ("New File".to_string(), "Create"),
            NameFor::Folder(_) => ("New Folder".into(), "Create"),
            NameFor::Macro => ("Save Macro".into(), "Save"),
            NameFor::Rename(p) => (format!("Rename “{}”", tree::clean(&p.file_name().unwrap_or_default().to_string_lossy())), "Rename"),
        };
        let (mut go, mut cancel) = (false, false);
        egui::Modal::new(egui::Id::unique("name"))
            .frame(Frame::NONE.fill(t.card).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(20)).stroke(Stroke::new(1.0, t.border)))
            .show(ctx, |ui| {
                ui.set_width(400.0f32.min(ctx.content_rect().width() - 60.0));
                ui.add(egui::Label::new(RichText::new(title).size(16.0).color(t.text).strong()).truncate());
                if let NameFor::File(d) | NameFor::Folder(d) = &n.what {
                    ui.add(egui::Label::new(RichText::new(format!("in {}", tree::clean(&d.display().to_string()))).color(t.text_dim)).truncate());
                }
                ui.add_space(8.0);
                let id = egui::Id::unique(NAME_FIELD);
                let r = ui.add(egui::TextEdit::singleline(&mut n.text).id(id).desired_width(f32::INFINITY).hint_text("Name"));
                if n.fresh {
                    // The name without its ending is what is usually changed.
                    let stem = match &n.what {
                        NameFor::Rename(p) if !p.is_dir() => n.text.rfind('.').filter(|p| *p > 0).unwrap_or(n.text.len()),
                        _ => n.text.len(),
                    };
                    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
                    use egui::text::{CCursor, CCursorRange};
                    st.cursor.set_char_range(Some(CCursorRange::two(CCursor::new(0), CCursor::new(n.text[..stem].chars().count()))));
                    st.store(ctx, id);
                    r.request_focus();
                    n.fresh = !ui.is_visible();
                    ctx.request_repaint();
                }
                if r.changed() {
                    n.error = None;
                }
                go = r.lost_focus() && ctx.input(|i| i.key_pressed(Key::Enter));
                if let Some(e) = &n.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(e).color(t.error));
                }
                ui.add_space(14.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    go |= ui.add(egui::Button::new(RichText::new(button).color(t.on_accent)).fill(t.accent)).clicked();
                    cancel = ui.button("Cancel").clicked();
                });
                cancel |= ui.input(|i| i.key_pressed(Key::Escape));
            });
        if cancel {
            return;
        }
        if go {
            match self.do_name(&n.what, &n.text) {
                Ok(()) => return,
                Err(e) => (n.error, n.fresh) = (Some(e), true),
            }
        }
        self.name_dialog = Some(n);
    }

    fn do_name(&mut self, what: &NameFor, name: &str) -> Result<(), String> {
        if *what == NameFor::Macro {
            let name = name.trim();
            if name.is_empty() {
                return Err("Type a name".into());
            }
            if self.settings.macros.iter().any(|m| m.name == name) {
                return Err(format!("There is a macro “{name}” already"));
            }
            self.settings.macros.push(crate::macros::Macro { name: name.into(), steps: self.last_macro.clone() });
            self.save_settings();
            return Ok(());
        }
        files::check_name(name)?;
        let say = |e: std::io::Error| match e.kind() {
            std::io::ErrorKind::AlreadyExists => format!("“{name}” already exists here"),
            _ => e.to_string(),
        };
        match what {
            NameFor::File(d) => {
                let p = d.join(name);
                files::create_file(&p).map_err(say)?;
                self.actions.push(Action::OpenAgain(p));
                self.unfold(d);
            }
            NameFor::Folder(d) => {
                std::fs::create_dir(d.join(name)).map_err(say)?;
                self.unfold(d);
            }
            NameFor::Macro => {}
            NameFor::Rename(_) if self.at_work() => return Err("Files are being replaced. Try again when that is done".into()),
            NameFor::Rename(old) => {
                let new = old.with_file_name(name);
                if new == *old || old.file_name().is_some_and(|n| n.to_string_lossy() == name) {
                    return Ok(());
                }
                // Which tabs know the file as it is now.
                let same: Vec<bool> = self.docs.iter().map(|d| d.path.as_ref().is_some_and(|p| fileio::stamp(p) == d.disk_stamp)).collect();
                let real = placed(old);
                let olds: Vec<Option<PathBuf>> = self.docs.iter().map(|d| d.path.as_deref().map(placed)).collect();
                files::rename(old, &new).map_err(say)?;
                // Rules may have got or lost their name, or moved.
                self.docs.iter_mut().for_each(|d| d.styled = None);
                let moved = |p: &Path, from: &Path| p.strip_prefix(from).ok().map(|r| if r.as_os_str().is_empty() { new.clone() } else { new.join(r) });
                for ((d, same), was) in self.docs.iter_mut().zip(same).zip(olds) {
                    let Some(p) = d.path.as_deref().and_then(|p| moved(p, old)).or_else(|| moved(&was?, &real)) else { continue };
                    if same {
                        d.disk_stamp = fileio::stamp(&p);
                    }
                    d.path = Some(p);
                    if !d.syntax_locked {
                        d.redetect_syntax();
                    }
                }
                for p in self.recent.iter_mut().chain(&mut self.closed_stack) {
                    if let Some(q) = moved(p, old) {
                        *p = q;
                    }
                }
                let kept = self.find_files.iter_mut().chain(&mut self.find_kept).flat_map(|f| &mut f.undo);
                kept.for_each(|c| c.renamed(|p| moved(p, old)));
                if let Some(t) = &mut self.tree {
                    t.renamed(old, &new);
                    t.refresh(&self.ctx);
                }
                self.save_session();
            }
        }
        Ok(())
    }

    fn unfold(&mut self, d: &Path) {
        if let Some(t) = &mut self.tree {
            t.unfold(d);
            t.refresh(&self.ctx);
        }
    }

    pub(super) fn trash(&mut self, p: &Path) {
        let real = placed(p);
        let olds: Vec<Option<PathBuf>> = self.docs.iter().map(|d| d.path.as_deref().map(placed)).collect();
        if let Err(e) = files::trash(p) {
            self.toast(format!("Could not move it to the trash: {e}"), true);
            return;
        }
        // Its rules do not count any more.
        self.docs.iter_mut().for_each(|d| d.styled = None);
        // Tabs with unsaved work stay.
        for i in (0..self.docs.len()).rev() {
            if (self.docs[i].path.as_ref().is_some_and(|q| q.starts_with(p)) || olds[i].as_ref().is_some_and(|q| q.starts_with(&real))) && !Self::has_unsaved(&self.docs[i]) {
                self.close_now(i);
            }
        }
        if let Some(t) = &mut self.tree {
            t.refresh(&self.ctx);
        }
        self.toast("Moved to the trash", false);
    }
}
