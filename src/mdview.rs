//! Draws the tree from `mddom`: the Markdown reading view.
//!
//! Only the blocks on screen are drawn. The height of the others is measured
//! a little at a time, so long documents open at once.

use crate::document::Document;
use crate::fonts;
use crate::highlight::{self, DocHighlight};
use crate::markdown::{Folders, NOTE_SCHEME, Resolver};
use crate::mddom::{self, El, Node, heading_level, is_block, percent_decode, text_of};
use crate::mdmedia::{self, BOX_FONT, Media, Source, State};
use crate::search::Query;
use crate::theme::{Theme, mix};
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::text::CCursor;
use eframe::egui::text_selection::{CCursorRange, accesskit_text::update_accesskit_for_text_widget, text_cursor_state::is_word_char, visuals::paint_text_selection};
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Margin, Pos2, Rect, Response, ScrollArea, Sense, Shape, Stroke,
    Ui, UiBuilder, Vec2, Role, WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A top-level part of the page.
struct Block {
    nodes: Vec<Node>,
    /// Of its text.
    text: u64,
    height: f32,
    measured: bool,
    /// Drawn while a picture in it was still loading.
    waiting: bool,
    /// Where it begins in the text.
    line: Option<usize>,
    /// How far down in it each match of the search is, once it was looked at.
    found: Option<Vec<f32>>,
    /// Lines of the text within it, counted from its first, and how far down they are.
    lines: Vec<(f32, f32)>,
}

impl Block {
    /// Lines within it and how far down they are, in order, with its end.
    fn points(&self) -> Vec<(f32, f32)> {
        let mut out = vec![(0.0, 0.0)];
        for &(l, y) in &self.lines {
            let last = out[out.len() - 1];
            if l > last.0 && y >= last.1 {
                out.push((l, y));
            }
        }
        let last = out[out.len() - 1];
        out.push((last.0 + 1.0, self.height.max(last.1)));
        out
    }
}

/// `x` on the line through the two points around it.
fn between(x: f32, all: impl Iterator<Item = (f32, f32)> + Clone) -> f32 {
    let (Some(a), Some(b)) = (all.clone().take_while(|p| p.0 <= x).last().or_else(|| all.clone().next()), all.clone().find(|p| p.0 > x).or_else(|| all.clone().last())) else { return 0.0 };
    a.1 + (b.1 - a.1) * ((x - a.0) / (b.0 - a.0).max(0.001)).clamp(0.0, 1.0)
}

/// Whether the keyboard can go somewhere in it.
fn has_items(nodes: &[Node]) -> bool {
    nodes.iter().filter_map(Node::el).any(|e| {
        let own = match e.tag.as_str() {
            "a" => e.attr("href").is_some(),
            "input" | "details" | "x-toc" | "x-embed" => true,
            "x-callout" => e.attr("fold").is_some_and(|f| !f.is_empty()),
            _ => false,
        };
        own || has_items(&e.kids)
    })
}

/// Its text as the page shows it: each part of its own, a line break in the
/// file as a space. `web`: pictures from the web are shown. What is drawn in
/// `collect`, `block` and `image` must be the same here (see c9_every_element).
fn lines_of(nodes: &[Node], web: bool, dark: bool) -> Vec<String> {
    fn run(n: &Node, web: bool, dark: bool, out: &mut String) {
        let e = match n {
            Node::Text(t) => {
                return t.chars().for_each(|c| match c {
                    ' ' | '\n' | '\t' | '\r' if out.is_empty() || out.ends_with([' ', '\n']) => {}
                    ' ' | '\n' | '\t' | '\r' => out.push(' '),
                    c => out.push(c),
                });
            }
            Node::El(e) => e,
        };
        let or = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { a.to_string() };
        match e.tag.as_str() {
            "br" => out.push('\n'),
            // Drawn, not written. The words beside it are no one word.
            "x-math" => out.push('\u{fffc}'),
            "input" if e.attr("type") == Some("checkbox") => out.push_str("\u{fffc} "),
            "img" => {
                if e.attr("x-only").is_some_and(|o| (o == "dark") != dark) {
                    return;
                }
                let raw = e.attr(if dark { "x-dark" } else { "x-light" }).or(e.attr("src")).unwrap_or("");
                let alt = e.attr("alt").unwrap_or("").trim();
                out.push('\u{fffc}');
                if raw.is_empty() {
                    out.push_str(&format!("\u{a0}{} (not found)", or(alt, "image")));
                } else if !web && !raw.starts_with("file:") && !raw.starts_with("data:") {
                    out.push_str(&format!("\u{a0}{}", or(alt, "image on the web")));
                }
            }
            "wbr" | "rp" => {}
            "video" | "audio" | "iframe" | "embed" | "object" => {
                let inner = e.kids.iter().filter_map(Node::el).find_map(|k| k.attr("src"));
                if let Some(src) = e.attr("src").or(e.attr("data")).or(inner) {
                    out.push_str(&format!("\u{fffc} {src}"));
                }
            }
            "q" => {
                out.push('“');
                e.kids.iter().for_each(|k| run(k, web, dark, out));
                out.push('”');
            }
            "code" => out.push_str(&text_of(&e.kids).replace('\n', " ")),
            _ => e.kids.iter().for_each(|k| run(k, web, dark, out)),
        }
    }
    let mut out = vec![String::new()];
    for n in nodes {
        match n {
            Node::El(e) if e.tag == "x-dmath" || e.tag == "pre" && e.kids.iter().filter_map(Node::el).any(|c| c.attr("class").is_some_and(|c| c.contains("language-mermaid"))) => out.push(String::new()),
            Node::El(e) if e.tag == "x-embed" => {
                out.push(embed_name(e));
                out.extend(lines_of(&e.kids, web, dark));
                out.push(String::new());
            }
            Node::El(e) if e.tag == "pre" => out.extend([text_of(&e.kids), String::new()]),
            Node::El(e) if is_block(n) => {
                let mut kids = &e.kids[..];
                if e.tag == "x-callout" && kids.first().and_then(Node::el).is_none_or(|t| t.tag != "x-title" || text_of(&t.kids).trim().is_empty()) {
                    out.push(callout_name(e));
                }
                if e.tag == "details" && !kids.iter().any(|k| k.el().is_some_and(|k| k.tag == "summary")) {
                    out.push("Details".into());
                }
                if e.has_class("footnote-definition") {
                    // Its number is drawn beside it.
                    kids = kids.get(1..).unwrap_or(&[]);
                }
                out.extend(lines_of(kids, web, dark));
                out.push(String::new());
            }
            n => run(n, web, dark, out.last_mut().unwrap()),
        }
    }
    out
}

/// The title of a box that has none of its own.
fn callout_name(e: &El) -> String {
    let mut name = e.attr("type").unwrap_or("note").to_string();
    if let Some(c) = name.get_mut(0..1) {
        c.make_ascii_uppercase();
    }
    e.attr("title").filter(|t| !t.is_empty()).map_or(name, str::to_string)
}

/// The rows in a part: their lines, counted from its first, and their texts.
fn rows_of(nodes: &[Node]) -> Vec<(f32, u64)> {
    fn walk(nodes: &[Node], out: &mut Vec<(f32, u64)>) {
        for e in nodes.iter().filter_map(Node::el) {
            if let Some(l) = e.attr("x-src").and_then(|l| l.parse().ok()) {
                out.push((l, text_hash(&e.kids)));
            }
            walk(&e.kids, out);
        }
    }
    let mut out = Vec::new();
    walk(nodes, &mut out);
    let first = source_line(nodes).unwrap_or(0) as f32;
    out.iter_mut().for_each(|r| r.0 -= first);
    out
}

/// How many lines further down the row is that was at this line.
fn moved_row(old: &[(f32, u64)], new: &[(f32, u64)], line: f32) -> f32 {
    let Some(i) = old.partition_point(|r| r.0 <= line + 0.001).checked_sub(1) else { return 0.0 };
    let (at, text) = old[i];
    // With the rows before and after it: many may have the same text.
    let near = |all: &[(f32, u64)], i: usize| [i.checked_sub(1).and_then(|i| all.get(i)).map(|r| r.1), all.get(i + 1).map(|r| r.1)];
    let own = near(old, i);
    let alike = |j: usize| near(new, j).iter().zip(&own).filter(|(a, b)| a == b).count();
    // Only written in.
    if new.iter().position(|r| r.0 == at).is_some_and(|j| new[j].1 == text || alike(j) == 2) {
        return 0.0;
    }
    let there = (0..new.len()).filter(|&j| new[j].1 == text && alike(j) > 0);
    there.min_by(|&a, &b| alike(b).cmp(&alike(a)).then((new[a].0 - at).abs().total_cmp(&(new[b].0 - at).abs()))).map_or(0.0, |j| new[j].0 - at)
}

/// The last line of the text that is known in it.
fn last_line(nodes: &[Node]) -> Option<f32> {
    let own = |e: &El| e.attr("x-src").and_then(|l| l.parse::<f32>().ok());
    nodes.iter().filter_map(Node::el).flat_map(|e| [own(e), last_line(&e.kids)]).flatten().reduce(f32::max)
}

fn source_line(nodes: &[Node]) -> Option<usize> {
    nodes.iter().filter_map(Node::el).find_map(|e| e.attr("x-src").and_then(|l| l.parse().ok()).or_else(|| source_line(&e.kids)))
}

/// Space above the first block.
const TOP: f32 = 24.0;

/// What was at the top of the page.
#[derive(Clone, Copy)]
struct Place {
    block: usize,
    /// Of the text of the block and of those around it, to find it again if
    /// others were added.
    text: u64,
    around: [u64; 8],
    /// How far into the block, and how high it was.
    into: f32,
    height: f32,
    /// The line there, counted from the first of the block: rows above may get higher.
    line: f32,
    /// Scrolled from there with keys, before all heights were known.
    keys: f32,
}

/// A number no other page has: ids are made of it, as both sides of a split
/// window may show the same file.
struct Own(u64);

impl Default for Own {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        Own(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

#[derive(Default)]
pub struct Preview {
    own: Own,
    key: Option<(u64, u64)>,
    blocks: Vec<Block>,
    /// Which block holds an anchor.
    anchors: HashMap<String, usize>,
    web_images: usize,
    layout: (u32, u32, bool),
    generation: u64,
    offset: f32,
    shift: f32,
    goto: Option<String>,
    /// Where the user was in each document, by its id.
    places: HashMap<u64, Place>,
    /// Go back there until all heights above it are known.
    hold: Option<Place>,
    /// The document on whose page or scroll bar the button went down.
    grabbed: Option<u64>,
    media: Media,
    code: HashMap<u64, LayoutJob>,
    tables: HashMap<Id, Vec<(f32, f32)>>,
    row_heights: HashMap<(Id, usize), f32>,
    /// Lines of the text in rows that are not drawn: the line, and how far down.
    row_lines: HashMap<(Id, usize), Vec<(f32, f32)>>,
    /// The match one went to is to be seen, also in something that scrolls sideways.
    bring: bool,
    /// Tab was pressed in this frame or the last one.
    tabbing: bool,
    /// Folded parts the user opened or closed.
    open: HashMap<Id, bool>,
    /// The folds of each page in their order: title, contents, and the number
    /// they keep when the text around them changes.
    folds: HashMap<u64, Vec<Fold>>,
    next_fold: u64,
    /// Other files on this page, as they were when it was built, and those
    /// that were not found.
    used: Vec<(PathBuf, Option<crate::fileio::Stamp>)>,
    missing: Vec<Missing>,
    folders: Folders,
    /// The lists of files the page was last compared with.
    listed: u64,
    last_frame: u64,
    /// Lines of the text.
    lines: usize,
    /// Show this line of the text, this far down the window (0 to 1).
    want_line: Option<(f32, f32)>,
    /// The space between blocks and the height of the window, last time.
    gap: f32,
    height: f32,
    /// What is looked for on the page.
    find: Option<(Query, Option<Regex>)>,
    /// Matches in the rows of lists and tables: those off screen are not drawn.
    row_found: HashMap<(Id, usize), Vec<f32>>,
    /// The match one is at: its block, and which one in it.
    now: Option<(usize, usize)>,
    step: Option<Step>,
    /// The last step found nothing.
    pub nothing: bool,
    /// The user moved the page in the last frame.
    pub moving: bool,
    /// Documents allowed to load images from the web.
    web_ok: HashSet<u64>,
    /// A task box was clicked: its line in the document and the new state.
    pub ticked: Option<(usize, bool)>,
    /// A link that was clicked, and the embedded note it is in.
    pub clicked: Option<(String, Option<PathBuf>)>,
    /// Set when the user asks for web images on every page.
    pub always_web: Option<bool>,
    /// What is marked, lent by the window for the time of `show`. `None`: the
    /// page was not used last; a press on it makes it `Some`.
    pub marks: Option<Marks>,
    /// The page was pressed in this frame.
    pub touched: bool,
    /// Copy what is marked, while it is drawn next.
    pub copy: bool,
    /// The mouse let go of what it marked: other programs may have it.
    settle: bool,
    /// Scrolled because the mouse marks beyond the window.
    pulled: bool,
    /// The last press: when, where, and how many there were in a row.
    pressed: (f64, Pos2, u8),
}

#[derive(Clone, Copy, PartialEq)]
pub enum Step {
    /// The first match from the top of the window on.
    Here,
    Next,
    Previous,
}

#[derive(Clone, Copy)]
struct Fold {
    title: u64,
    text: u64,
    id: u64,
}
/// What was looked for: from which note, and whether it is a note.
type Missing = (Option<PathBuf>, String, bool);

/// Gives each fold the number of the one it was before the change.
fn number_folds(nodes: &mut [Node], old: &[Fold], next: &mut u64) -> Vec<Fold> {
    fn walk(nodes: &mut [Node], f: &mut impl FnMut(&mut El)) {
        for n in nodes {
            if let Node::El(e) = n {
                if e.tag == "details" || e.tag == "x-callout" && e.attr("fold").is_some_and(|f| !f.is_empty()) {
                    f(e);
                }
                walk(&mut e.kids, f);
            }
        }
    }
    let mut new = Vec::new();
    walk(nodes, &mut |e| {
        let title = e.kids.iter().find(|k| k.el().is_some_and(|k| k.tag == "summary" || k.tag == "x-title"));
        let title = title.map_or(0, |t| text_hash(std::slice::from_ref(t)));
        new.push(Fold { title, text: text_hash(&e.kids), id: 0 });
    });
    let alike = |a: &Fold, b: &Fold| a.title == b.title;
    let head = old.iter().zip(&new).take_while(|(a, b)| alike(a, b) && a.text == b.text).count();
    let most = old.len().min(new.len()) - head;
    let tail = old.iter().rev().zip(new.iter().rev()).take(most).take_while(|(a, b)| alike(a, b) && a.text == b.text).count();
    let (n, o) = (new.len(), old.len());
    let mut pair: Vec<Option<usize>> = vec![None; n];
    (0..head).for_each(|i| pair[i] = Some(i));
    (0..tail).for_each(|i| pair[n - 1 - i] = Some(o - 1 - i));
    // Between them: the most that go together in the same order.
    let (a, b) = (&old[head..o - tail], &new[head..n - tail]);
    if a.len() * b.len() <= 1 << 20 {
        let mut best = vec![vec![0u32; b.len() + 1]; a.len() + 1];
        let worth = |x: &Fold, y: &Fold| if alike(x, y) { 2 + u32::from(x.text == y.text) } else { 0 };
        for i in (0..a.len()).rev() {
            for j in (0..b.len()).rev() {
                let w = worth(&a[i], &b[j]);
                best[i][j] = best[i + 1][j].max(best[i][j + 1]).max(if w > 0 { w + best[i + 1][j + 1] } else { 0 });
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < a.len() && j < b.len() {
            let w = worth(&a[i], &b[j]);
            if w > 0 && best[i][j] == w + best[i + 1][j + 1] {
                pair[head + j] = Some(head + i);
                (i, j) = (i + 1, j + 1);
            } else if best[i][j] == best[i + 1][j] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    // Another title, but the only ones left between two that are known.
    let mut j = 0;
    while j < n {
        let end = (j..n).find(|&k| pair[k].is_some()).unwrap_or(n);
        let from = if j == 0 { 0 } else { pair[j - 1].unwrap() + 1 };
        let to = if end == n { o } else { pair[end].unwrap() };
        if to >= from && to - from == end - j {
            (j..end).for_each(|k| pair[k] = Some(from + k - j));
        }
        j = end + 1;
    }
    for (f, p) in new.iter_mut().zip(pair) {
        f.id = p.map_or_else(
            || {
                *next += 1;
                *next
            },
            |p| old[p].id,
        );
    }
    let mut ids = new.iter().map(|f| f.id);
    walk(nodes, &mut |e| e.set("x-fold", ids.next().unwrap().to_string()));
    new
}
fn fold_id(own: u64, e: &El) -> Id {
    Id::unique(("md-fold", own, e.attr("x-fold").unwrap_or("")))
}

/// The texts of the four blocks before and after one.
fn around(i: usize, text: impl Fn(usize) -> Option<u64>) -> [u64; 8] {
    std::array::from_fn(|k| if k < 4 { i.checked_sub(4 - k) } else { Some(i + k - 3) }.and_then(&text).unwrap_or(0))
}

/// Whether they look the same. The line numbers of task boxes may differ.
fn same(a: &[Node], b: &[Node]) -> bool {
    let attrs = |e: &El| e.attrs.iter().filter(|(k, _)| k != "x-line" && k != "x-fold" && k != "x-src").cloned().collect::<Vec<_>>();
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| match (a, b) {
            (Node::El(a), Node::El(b)) => a.tag == b.tag && (a.attrs == b.attrs || attrs(a) == attrs(b)) && same(&a.kids, &b.kids),
            (a, b) => a == b,
        })
}

fn text_hash(nodes: &[Node]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::hash::DefaultHasher::new();
    text_of(nodes).hash(&mut h);
    h.finish()
}

impl Preview {
    /// Scroll to a heading or block once the page is shown.
    pub fn go_to(&mut self, anchor: &str) {
        if !anchor.is_empty() {
            self.goto = Some(anchor.to_string());
        }
    }

    /// Every height is known.
    #[cfg(test)]
    pub fn settled(&self) -> bool {
        self.goto.is_none() && self.blocks.iter().all(|b| b.measured)
    }

    /// Other files the page shows, for the one who watches files.
    pub fn watched(&self) -> impl Iterator<Item = (PathBuf, Option<crate::fileio::Stamp>)> + '_ {
        self.used.iter().cloned().chain(self.awaited().map(|p| (p, None)))
    }

    /// Where the missing ones would be, if they are made beside the page.
    fn awaited(&self) -> impl Iterator<Item = PathBuf> + '_ {
        self.missing.iter().take(200).filter_map(|(from, what, note)| {
            let dir = from.as_deref()?.parent()?;
            let what = if *note { format!("{}.md", what.split('#').next()?.trim()) } else { percent_decode(what) };
            Some(dir.join(what))
        })
    }

    /// One of them has changed.
    pub fn changed(&mut self, p: &Path) {
        if (self.used.iter().any(|(q, s)| q == p && crate::fileio::stamp(p) != *s) || self.awaited().any(|q| q == p && p.is_file()))
            && let Some(k) = &mut self.key
        {
            k.1 = u64::MAX;
        }
    }

    fn outdated(&self) -> bool {
        // On the window's thread: nothing is listed here.
        let index = Resolver::with(None, &self.folders, false);
        self.used.iter().any(|(p, s)| crate::fileio::stamp(p) != *s)
            || self.missing.iter().any(|(from, what, note)| {
                let mut r = index.at(from.as_deref().and_then(Path::parent));
                if *note { r.note(what, from.as_deref()) } else { r.picture(what) }.is_some()
            })
    }

    /// Scroll so that a line of the text is at this part of the window.
    pub fn go_to_line(&mut self, line: f32, part: f32) {
        self.want_line = Some((line, part));
    }

    /// Mark the matches of this search. `None`: no more.
    pub fn look_for(&mut self, q: Option<&Query>) {
        if self.find.as_ref().map(|f| &f.0) == q {
            return;
        }
        self.find = q.map(|q| (q.clone(), q.build().ok().flatten()));
        self.now = None;
        self.row_found.clear();
        self.blocks.iter_mut().for_each(|b| b.found = None);
    }

    pub fn step(&mut self, to: Step) {
        self.step = Some(to);
    }

    /// The match one is at, how many there are, and whether all were counted.
    pub fn matches(&self) -> (Option<usize>, usize, bool) {
        let n = |b: &Block| b.found.as_ref().map_or(0, Vec::len);
        let at = self.now.map(|(b, k)| self.blocks.iter().take(b).map(n).sum::<usize>() + k);
        (at, self.blocks.iter().map(n).sum(), self.blocks.iter().all(|b| b.found.is_some()))
    }

    /// Go to another match, when all of them are known.
    fn take_step(&mut self, gap: f32) {
        let Some(to) = self.step.filter(|_| self.blocks.iter().all(|b| b.found.is_some())) else { return };
        self.step = None;
        let mut all = Vec::new();
        let mut y = TOP;
        for (i, b) in self.blocks.iter().enumerate() {
            all.extend(b.found.iter().flatten().enumerate().map(|(k, f)| ((i, k), *f, y + f)));
            y += if b.height > 0.0 { b.height + gap } else { 0.0 };
        }
        self.nothing = all.is_empty();
        if all.is_empty() {
            self.now = None;
            return;
        }
        let at = self.now.and_then(|n| all.iter().position(|m| m.0 == n));
        let below = all.partition_point(|m| m.2 < self.offset);
        let n = all.len();
        let i = match (to, at) {
            (Step::Next, Some(i)) => (i + 1) % n,
            (Step::Previous, Some(i)) => (i + n - 1) % n,
            (Step::Previous, None) => (below + n - 1) % n,
            _ => below % n,
        };
        let (place, into, y) = all[i];
        self.now = Some(place);
        self.bring = true;
        if y < self.offset + 10.0 || y > self.offset + self.height - 50.0 {
            self.hold = Some(Place { block: place.0, text: 0, around: [0; 8], into: into - self.height * 0.35, height: 0.0, line: 0.0, keys: 0.0 });
            self.want_line = None;
        }
    }

    pub fn offset(&self) -> f32 {
        self.offset
    }

    /// It is where it was asked to be.
    pub fn at_rest(&self) -> bool {
        self.want_line.is_none() && self.hold.is_none() && self.goto.is_none() && self.step.is_none() && self.shift == 0.0
    }

    /// Lines of the text and where they are on the page, from top to bottom.
    fn line_places(&self) -> Vec<(f32, f32)> {
        let mut out = vec![(0.0, 0.0)];
        let mut y = TOP;
        for b in &self.blocks {
            // The first line is the top of the page, with the space above it.
            let top = out.len() == 1 && b.line == Some(0);
            if let Some(l) = b.line.map(|l| l as f32).filter(|&l| l > out[out.len() - 1].0 || top) {
                if !top {
                    out.push((l, y));
                }
                let points = b.points();
                out.extend(points[1..points.len() - 1].iter().map(|p| (l + p.0, y + p.1)));
            }
            y += if b.height > 0.0 { b.height + self.gap } else { 0.0 };
        }
        if self.lines as f32 > out[out.len() - 1].0 {
            out.push((self.lines as f32, y));
        }
        out
    }

    fn line_y(&self, line: f32) -> f32 {
        let all = self.line_places();
        let i = all.partition_point(|p| p.0 <= line).clamp(1, all.len().max(2) - 1);
        let (Some(a), Some(b)) = (all.get(i - 1), all.get(i)) else { return 0.0 };
        a.1 + (b.1 - a.1) * ((line - a.0) / (b.0 - a.0)).clamp(0.0, 1.0)
    }

    /// The line of the text that is shown where the page is scrolled to, and
    /// how far down the window: at the end of the page it is the last one, at
    /// the bottom.
    pub fn line_shown(&self) -> (f32, f32) {
        let part = self.scrolled();
        (self.line_at(self.offset + part * self.height), part)
    }

    /// What was written in this line can be seen.
    pub fn shows(&self, line: usize) -> bool {
        let y = self.line_y(line as f32);
        y >= self.offset && y + 30.0 <= self.offset + self.height
    }

    /// The line at the top of the window.
    pub fn top_line(&self) -> f32 {
        self.line_at(self.offset)
    }

    fn line_at(&self, y: f32) -> f32 {
        let all = self.line_places();
        let i = all.partition_point(|p| p.1 <= y).clamp(1, all.len().max(2) - 1);
        let (Some(a), Some(b)) = (all.get(i - 1), all.get(i)) else { return 0.0 };
        a.0 + (b.0 - a.0) * ((y - a.1) / (b.1 - a.1).max(0.1)).clamp(0.0, 1.0)
    }

    /// 0 at the top, 1 at the end.
    fn scrolled(&self) -> f32 {
        let most = self.heights(self.blocks.len(), self.gap) + 80.0 - self.height;
        if most > 0.0 { (self.offset / most).clamp(0.0, 1.0) } else { 0.0 }
    }

    fn build(&mut self, doc: &Document) {
        let new_doc = self.key.map(|k| k.0) != Some(doc.id);
        if new_doc {
            self.folders.tidy();
        }
        let mut nodes = mddom::parse_page(&doc.rope.to_string(), true);
        name_footnotes(&mut nodes, 0);
        self.lines = doc.rope.len_lines();
        let mut r = Files { base: doc.path.clone(), resolver: Resolver::with(doc.path.as_deref().and_then(Path::parent), &self.folders, true), web: 0, budget: 200, bytes: 2 << 20, used: Vec::new(), missing: Vec::new() };
        r.resolve(&mut nodes, 0);
        self.web_images = r.web;
        self.used = r.used;
        self.missing = r.missing;
        self.missing.sort();
        self.missing.dedup();
        let known = self.folds.remove(&doc.id).unwrap_or_default();
        let known = number_folds(&mut nodes, &known, &mut self.next_fold);
        self.folds.insert(doc.id, known);
        // After a small change keep the known heights, or the page would jump.
        let old = std::mem::take(&mut self.blocks);
        let nodes = group(nodes);
        let same_shape = old.len() == nodes.len();
        // Blocks that are equal at the start and at the end.
        let (mut head, mut tail) = (0, 0);
        if !new_doc {
            head = old.iter().zip(&nodes).take_while(|(o, n)| same(&o.nodes, n)).count();
            let most = old.len().min(nodes.len()) - head;
            tail = old.iter().rev().zip(nodes.iter().rev()).take(most).take_while(|(o, n)| same(&o.nodes, n)).count();
        }
        let (old_len, len) = (old.len(), nodes.len());
        self.hold = self.places.get(&doc.id).copied();
        let shift = |b: usize| b + len - old_len;
        if let Some(m) = &mut self.marks {
            m.moved(|b| if b < head { Some(b) } else { (b < old_len && b >= old_len - tail).then(|| shift(b)) });
        }
        if let Some(p) = &mut self.hold {
            if !new_doc && p.block >= old_len - tail {
                p.block = shift(p.block);
            } else if new_doc || p.block >= head {
                // Many blocks may have the same text: the one with the same neighbours.
                let text: Vec<u64> = nodes.iter().map(|n| text_hash(n)).collect();
                let near = |i: usize| around(i, |k| text.get(k).copied()).iter().zip(&p.around).filter(|(a, b)| a == b).count();
                let best = (0..len).filter(|&i| text[i] == p.text).max_by_key(|&i| (near(i), std::cmp::Reverse(i.abs_diff(p.block))));
                p.block = best.unwrap_or(p.block);
            }
        }
        // The row that was at the top may be further down in its part now.
        if let (Some(p), Some(w)) = (&mut self.hold, self.places.get(&doc.id).filter(|_| !new_doc))
            && let (Some(o), Some(n)) = (old.get(w.block), nodes.get(p.block))
            && !same(&o.nodes, n)
        {
            p.line += moved_row(&rows_of(&o.nodes), &rows_of(n), p.line);
        }
        self.blocks = nodes
            .into_iter()
            .enumerate()
            .map(|(i, nodes)| {
                let line = source_line(&nodes);
                let before = match i {
                    _ if new_doc => None,
                    _ if i < head || same_shape => old.get(i),
                    _ if i >= len - tail => old.get(i + old_len - len),
                    _ => None,
                };
                if let Some(o) = before {
                    let equal = same(&o.nodes, &nodes);
                    let text = if equal { o.text } else { text_hash(&nodes) };
                    return Block { nodes, text, height: o.height, measured: o.measured && equal, waiting: o.waiting, line, found: None, lines: o.lines.clone() };
                }
                // A rough guess until it is measured.
                let len = text_of(&nodes).len() as f32;
                let text = text_hash(&nodes);
                Block { nodes, text, height: 30.0 + len * 0.3, measured: false, waiting: false, line, found: None, lines: Vec::new() }
            })
            .collect();
        self.anchors.clear();
        fn ids(nodes: &[Node], i: usize, map: &mut HashMap<String, usize>) {
            for e in nodes.iter().filter_map(Node::el) {
                for id in [e.attr("id"), e.attr("name")].into_iter().flatten() {
                    map.entry(id.to_string()).or_insert(i);
                }
                if e.has_class("footnote-reference") {
                    if let Some(h) = e.kids.first().and_then(Node::el).and_then(|a| a.attr("href")) {
                        map.entry(format!("ref-{}", h.trim_start_matches('#'))).or_insert(i);
                    }
                }
                ids(&e.kids, i, map);
            }
        }
        for (i, b) in self.blocks.iter().enumerate() {
            ids(&b.nodes, i, &mut self.anchors);
        }
        self.tables.clear();
        self.row_heights.clear();
            self.row_lines.clear();
        self.row_found.clear();
        self.now = None;
        self.code.clear();
        if new_doc {
            self.media.forget_waiting();
            self.offset = 0.0;
            self.shift = 0.0;
        }
    }

    /// Where a block begins, with the heights known so far.
    fn heights(&self, blocks: usize, gap: f32) -> f32 {
        TOP + self.blocks[..blocks].iter().map(|b| if b.height > 0.0 { b.height + gap } else { 0.0 }).sum::<f32>()
    }

    fn place_y(&self, p: Place, gap: f32, most: f32) -> Option<f32> {
        let b = self.blocks.get(p.block)?;
        let into = if p.into > 0.0 && p.height > 0.0 {
            between(p.line, b.points().into_iter()) + (p.into - p.height).max(0.0)
        } else {
            p.into
        };
        // The end of the page first: keys go on from there.
        Some((self.heights(p.block, gap) + into).min(most) + p.keys)
    }

    fn find_anchor(&self, a: &str) -> Option<String> {
        let a = percent_decode(a);
        let last = a.rsplit('#').next().unwrap_or(&a).to_string();
        [a.clone(), last.clone(), mddom::slug(&last), a.to_lowercase()].into_iter().find(|k| self.anchors.contains_key(k))
    }

    pub fn show(&mut self, ui: &mut Ui, doc: &Document, theme: &Theme, font_size: f32, web_images: bool, keys: bool) {
        if !fonts::ensure_styles(ui.ctx()) {
            return;
        }
        let key = (doc.id, doc.revision);
        // Files on the page may have changed while it was not looked at.
        let frame = ui.ctx().cumulative_frame_nr();
        let back = frame > self.last_frame + 1 || ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::WindowFocused(true))));
        self.last_frame = frame;
        let listed = self.folders.generation();
        if self.key == Some(key) && (back || listed != self.listed) && self.outdated() {
            self.key = Some((doc.id, u64::MAX));
        }
        self.listed = listed;
        let build = self.key != Some(key);
        if build {
            self.build(doc);
            self.key = Some(key);
        }
        // What is not there may have been made: the answer comes later.
        if (build || back) && !self.missing.is_empty() {
            self.folders.refresh(ui.ctx());
        }
        self.media.poll(ui.ctx());
        let web = web_images || self.web_ok.contains(&doc.id);
        if self.web_images > 0 && !web {
            self.web_banner(ui, doc.id, theme);
        }

        // Large menus make nothing larger here.
        let zoom = ui.ctx().zoom_factor();
        let body = (font_size * zoom + 2.0).max(12.0) / zoom;
        // A centred column of readable width, like Obsidian's "readable line length".
        let full = ui.available_width();
        let col = (full - 64.0).clamp(160.0, 800.0);
        let side = ((full - col) / 2.0).max(8.0).round();
        let layout = (col.to_bits(), body.to_bits(), web);
        if self.layout != layout {
            self.layout = layout;
            if self.hold.is_none() {
                self.hold = self.places.get(&doc.id).copied();
            }
            self.blocks.iter_mut().for_each(|b| b.measured = false);
            self.tables.clear();
            self.row_heights.clear();
            self.row_lines.clear();
            self.row_found.clear();
        }
        if self.generation != self.media.generation {
            self.generation = self.media.generation;
            self.blocks.iter_mut().filter(|b| b.waiting).for_each(|b| b.measured = false);
            self.tables.clear();
            self.row_heights.clear();
            self.row_lines.clear();
            self.row_found.clear();
        }

        let gap = body * 0.75;
        self.gap = gap;
        self.height = ui.available_height();
        if let Some((line, part)) = self.want_line {
            // Counted from the top: the heights above it may still change.
            let y = self.line_y(line) - part * self.height;
            let (mut block, mut top) = (0, TOP);
            for (i, b) in self.blocks.iter().enumerate() {
                let next = top + if b.height > 0.0 { b.height + gap } else { 0.0 };
                if next > y || i + 1 == self.blocks.len() {
                    block = i;
                    break;
                }
                top = next;
            }
            self.hold = (!self.blocks.is_empty()).then(|| Place { block, text: 0, around: [0; 8], into: y - top, height: 0.0, line: 0.0, keys: 0.0 });
            if self.hold.is_none() {
                self.want_line = None;
            }
        }
        if keys && ui.ctx().memory(|m| m.focused().is_none()) {
            use egui::{Key, Modifiers};
            let page = (ui.available_height() - 60.0).max(40.0);
            let steps = [
                (Modifiers::NONE, Key::ArrowDown, 50.0),
                (Modifiers::NONE, Key::ArrowUp, -50.0),
                (Modifiers::NONE, Key::PageDown, page),
                (Modifiers::NONE, Key::PageUp, -page),
                // First: the one without Shift would take it as well.
                (Modifiers::SHIFT, Key::Space, -page),
                (Modifiers::NONE, Key::Space, page),
                (Modifiers::NONE, Key::Home, f32::NEG_INFINITY),
                (Modifiers::NONE, Key::End, f32::INFINITY),
                (Modifiers::COMMAND, Key::Home, f32::NEG_INFINITY),
                (Modifiers::COMMAND, Key::End, f32::INFINITY),
            ];
            for (m, k, by) in steps {
                let n = ui.ctx().input_mut(|i| i.count_and_consume_key(m, k));
                if n > 0 {
                    self.goto = None;
                    if by == f32::INFINITY {
                        self.hold = self.blocks.len().checked_sub(1).map(|block| Place { block, text: 0, around: [0; 8], into: 1e9, height: 0.0, line: 0.0, keys: 0.0 });
                    } else if let Some(p) = self.hold.as_mut().filter(|_| by.is_finite()) {
                        // On the way back to a place: go on from there.
                        p.keys += by * n as f32;
                    } else {
                        self.hold = None;
                        self.shift = (by * n as f32).max(-self.offset);
                    }
                }
            }
        }

        let mut area = ScrollArea::vertical().id_salt(("md-reading", doc.id)).auto_shrink([false, false]);
        let wanted = self.goto.take();
        let mut shifted = false;
        let pulled = std::mem::take(&mut self.pulled);
        let target = wanted.as_ref().and_then(|g| self.find_anchor(g));
        // Where it is depends on the heights above it. As long as some of them
        // are guesses, go there again in the next frame.
        let most = (self.heights(self.blocks.len(), gap) + 80.0 - ui.available_height()).max(0.0);
        let page_rect = ui.available_rect_before_wrap();
        // Near the end that goes for those below as well: with too low guesses the
        // page seems to end before it.
        let sure = |block: usize, y: f32| self.blocks.iter().take(if y > most { usize::MAX } else { block + 1 }).all(|b| b.measured);
        let guessed = target.as_ref().and_then(|t| self.anchors.get(t)).is_some_and(|&i| !sure(i, self.heights(i, gap) - 8.0));
        // As it is before this frame measures more.
        let known = self.hold.is_none_or(|p| self.place_y(p, gap, f32::INFINITY).is_none_or(|y| sure(p.block, y)));
        if let Some(i) = target.as_ref().and_then(|t| self.anchors.get(t)) {
            // Not past the end: egui would show that, and slide back slowly.
            area = area.vertical_scroll_offset((self.heights(*i, gap) - 8.0).clamp(0.0, most));
            self.shift = 0.0;
            self.hold = None;
        } else if let Some(y) = self.hold.and_then(|p| self.place_y(p, gap, most)) {
            area = area.vertical_scroll_offset(y.clamp(0.0, most));
            self.shift = 0.0;
        } else if self.shift != 0.0 {
            area = area.vertical_scroll_offset((self.offset + self.shift).clamp(0.0, most));
            self.shift = 0.0;
            shifted = true;
        }
        let pushed = target.is_some() || self.hold.is_some() || shifted && !pulled;
        let before = self.offset;
        let mut clicked = None;
        let mut ticked = None;
        let find = self.find.as_ref().and_then(|f| f.1.clone());
        let (now, stepping, searching) = (self.now, self.step.is_some(), find.is_some());
        let tabbing = ui.input(|i| i.key_pressed(egui::Key::Tab)) || std::mem::take(&mut self.tabbing);
        self.tabbing = ui.input(|i| i.key_pressed(egui::Key::Tab));
        // Tab also reaches the next part with a link or a box beyond the window.
        let mut beyond = None;
        if tabbing {
            let back = ui.input(|i| i.modifiers.shift);
            let mut y = TOP;
            for (i, b) in self.blocks.iter().enumerate() {
                let end = y + b.height;
                if back && end < self.offset - 200.0 && has_items(&b.nodes) {
                    beyond = Some(i);
                } else if !back && y > self.offset + self.height + 200.0 && has_items(&b.nodes) {
                    beyond = Some(i);
                    break;
                }
                y = end + if b.height > 0.0 { gap } else { 0.0 };
            }
        }
        let range = self.marks.as_ref().and_then(Marks::range);
        // The words are gathered from all blocks, also from those out of sight.
        let (copy, settle) = (std::mem::take(&mut self.copy), std::mem::take(&mut self.settle));
        let taken = range.as_ref().filter(|_| copy || settle).map(|(a, b)| a.at[0] as usize..=b.at[0] as usize);
        let mut seen = Vec::new();
        let mut said = Said::default();
        // Below all: where nothing else is pressed, but not the scroll bars.
        let ground = ui.interact(page_rect, Id::unique((self.own.0, "md-ground")), Sense::DRAG);
        let own = self.own.0;
        let blocks = &mut self.blocks;
        let out = area.show_viewport(ui, |ui, view| {
            let origin = ui.max_rect().min;
            let mut r = Render {
                own,
                t: theme,
                media: &mut self.media,
                code: &mut self.code,
                tables: &mut self.tables,
                row_heights: &mut self.row_heights,
                row_lines: &mut self.row_lines,
                lines: Vec::new(),
                tabbing,
                whole: false,
                path: Vec::new(),
                nth: 0,
                range,
                seen: &mut seen,
                said: &mut said,
                cells: Vec::new(),
                open: &mut self.open,
                web,
                waiting: false,
                ids: Id::NULL,
                count: 0,
                goto: target.clone(),
                clicked: &mut clicked,
                ticked: &mut ticked,
                body,
                gap,
                find,
                found: Vec::new(),
                now: None,
                row_found: &mut self.row_found,
                bring: &mut self.bring,
            };
            let deadline = Instant::now() + Duration::from_millis(if stepping { 30 } else { 5 });
            let mut y = TOP;
            let mut shift = 0.0;
            let mut left = false;
            for (i, b) in blocks.iter_mut().enumerate() {
                let visible = beyond == Some(i) || y + b.height >= view.min.y - 200.0 && y <= view.max.y + 200.0;
                r.whole = taken.as_ref().is_some_and(|t| t.contains(&i));
                let visible = visible || r.whole;
                let unknown = !b.measured || searching && b.found.is_none();
                if visible || unknown && Instant::now() < deadline {
                    r.waiting = false;
                    r.found.clear();
                    r.lines.clear();
                    r.now = now.filter(|n| n.0 == i).map(|n| n.1);
                    r.ids = Id::unique((own, doc.id, "md", i));
                    r.count = 0;
                    (r.path, r.nth) = (vec![i as u32], 0);
                    let rect = Rect::from_min_size(origin + vec2(side, y), vec2(col, f32::INFINITY));
                    let mut b_ui = UiBuilder::new().max_rect(rect).id_salt(("md", i)).layout(egui::Layout::top_down(Align::Min));
                    if !visible {
                        b_ui = b_ui.invisible();
                    }
                    let mut child = ui.new_child(b_ui);
                    child.set_width(col);
                    child.spacing_mut().item_spacing = Vec2::ZERO;
                    if i > 0 && b.nodes[0].el().is_some_and(|e| heading_level(&e.tag).is_some()) {
                        child.add_space(gap * 0.8);
                    }
                    r.flow(&mut child, &b.nodes, &Style::new(theme, body));
                    let h = child.min_rect().height();
                    if h != b.height {
                        // Content above the view must not push the text around.
                        if y + b.height.min(h) < view.min.y {
                            let full = |h: f32| if h > 0.0 { h + gap } else { 0.0 };
                            shift += full(h) - full(b.height);
                        }
                        if visible && (h - b.height).abs() > 1.0 {
                            ui.ctx().request_repaint();
                        }
                        b.height = h;
                    }
                    b.measured = true;
                    b.waiting = r.waiting;
                    b.found = Some(r.found.iter().map(|f| f - rect.top()).collect());
                    let first = b.line.unwrap_or(0) as f32;
                    b.lines = r.lines.iter().map(|l| (l.0 - first, l.1 - rect.top())).collect();
                } else if unknown {
                    left = true;
                }
                y += b.height + if b.height > 0.0 { gap } else { 0.0 };
            }
            if left {
                ui.ctx().request_repaint();
            }
            ui.allocate_rect(Rect::from_min_size(origin, vec2(full, y + 80.0)), Sense::hover());
            shift
        });
        self.offset = out.state.clamped_offset().y;
        if !searching {
            self.nothing |= self.step.take().is_some();
        }
        self.shift = if target.is_some() || self.hold.is_some() { 0.0 } else { out.inner };
        // Unless the user scrolls this page.
        let still = ui.input(|i| {
            let on_page = i.pointer.latest_pos().is_some_and(|p| page_rect.contains(p));
            if i.pointer.primary_pressed() {
                self.grabbed = on_page.then_some(doc.id);
            } else if !i.pointer.primary_down() {
                self.grabbed = None;
            }
            (i.smooth_scroll_delta() == Vec2::ZERO || !on_page) && !(i.pointer.primary_down() && self.grabbed == Some(doc.id))
        });
        self.moving = !pushed && (self.offset - before).abs() > 0.1;
        if !still {
            self.want_line = None;
        }
        if self.hold.is_some() {
            if still && !known {
                ui.ctx().request_repaint();
            } else {
                self.shift = out.inner;
                self.hold = None;
                self.want_line = None;
            }
        }
        if self.hold.is_none() {
            let top = self.offset + self.shift;
            let mut y = TOP;
            for (i, b) in self.blocks.iter().enumerate() {
                let next = y + if b.height > 0.0 { b.height + gap } else { 0.0 };
                if next > top || i + 1 == self.blocks.len() {
                    self.places.insert(doc.id, Place { block: i, text: b.text, around: around(i, |k| self.blocks.get(k).map(|b| b.text)), into: top - y, height: b.height, line: between(top - y, b.points().iter().map(|p| (p.1, p.0))), keys: 0.0 });
                    break;
                }
                y = next;
            }
        }
        if self.shift != 0.0 {
            ui.ctx().request_repaint();
        }
        if guessed && still {
            self.goto = wanted;
            ui.ctx().request_repaint();
        }
        if self.step.is_some() {
            self.take_step(gap);
            ui.ctx().request_repaint();
        }
        self.ticked = ticked;
        if let Some((url, from)) = clicked {
            let own = from.is_none() || url.contains(NOTE_SIGN);
            let inside = own.then_some(()).and_then(|_| url.strip_prefix('#').or_else(|| url.strip_prefix(NOTE_SCHEME).and_then(|u| u.strip_prefix('#').or_else(|| u.strip_prefix("%23")))));
            match inside {
                Some("") | Some("top") => self.shift = -self.offset,
                Some(a) => self.goto = Some(a.to_string()),
                None => self.clicked = Some((url, from)),
            }
            ui.ctx().request_repaint();
        }
        if copy && !said.text.is_empty() {
            ui.ctx().copy_text(said.text);
        } else if settle && !said.text.is_empty() {
            ui.ctx().send_cmd(egui::OutputCommand::TextSelectionSettled(said.text));
        }
        let mut marks = self.marks.take();
        self.touched = self.mark_with(ui, &mut marks, &seen, &ground, page_rect, keys);
        self.marks = marks;
    }

    /// Mark with the mouse. Tells whether the page was pressed.
    fn mark_with(&mut self, ui: &Ui, marks: &mut Option<Marks>, seen: &[Seen], ground: &Response, page: Rect, keys: bool) -> bool {
        let (any, first, down, shift, now, at) = ui.input(|i| (i.pointer.any_pressed(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.modifiers.shift, i.time, i.pointer.interact_pos()));
        let pressed = any && (ground.is_pointer_button_down_on() || seen.iter().any(|s| s.resp.is_pointer_button_down_on()));
        let before = marks.clone();
        if pressed {
            let m = marks.get_or_insert_default();
            if let Some(p) = at.filter(|_| first) {
                let again = now - self.pressed.0 < 0.4 && self.pressed.1.distance(p) < 6.0;
                self.pressed = (now, p, if again { self.pressed.2 % 3 + 1 } else { 1 });
                let on = near(seen, p, self.pressed.2);
                match (on, &mut m.ends) {
                    (Some(u), Some(e)) if shift => e.1 = u,
                    (Some(u), e) => *e = Some((u.clone(), u)),
                    (None, e) => *e = None,
                }
                m.drag = m.ends.is_some();
            }
        }
        let Some(m) = marks else { return pressed };
        if let (true, Some(p), Some(e)) = (m.drag && !pressed, at, &mut m.ends) {
            if let Some(u) = near(seen, p, self.pressed.2) {
                e.1 = u;
            }
            let beyond = (p.y - page.bottom()).max(0.0) + (p.y - page.top()).min(0.0);
            if down && beyond != 0.0 && self.hold.is_none() {
                self.shift += (beyond * 0.25).clamp(-30.0, 30.0);
                self.pulled = true;
                ui.ctx().request_repaint();
            }
        }
        if m.drag && !down {
            m.drag = false;
            self.settle = m.range().is_some();
            ui.ctx().request_repaint();
        }
        // Shift with the arrows moves the end of it.
        if let (true, Some(e)) = (keys && ui.ctx().memory(|m| m.focused().is_none()), &mut m.ends) {
            let on = if e.1.1 > e.0.0 { &e.1.1 } else { &e.1.0 }.clone();
            if let Some(s) = seen.iter().find(|s| s.at == on.at) {
                let mut c = CCursorRange::one(on.to);
                // Not within `input`: that holds the lock `os` waits for.
                let os = ui.ctx().os();
                ui.input(|i| {
                    for e in &i.events {
                        if let egui::Event::Key { key: key @ (egui::Key::ArrowLeft | egui::Key::ArrowRight), pressed: true, modifiers, .. } = e
                            && modifiers.shift
                        {
                            c.on_key_press(os, &s.galley, modifiers, *key);
                        }
                    }
                });
                if c.primary != on.to {
                    let to = End { at: on.at, to: c.primary };
                    e.1 = (to.clone(), to);
                }
            }
        }
        if *marks != before {
            ui.ctx().request_repaint();
        }
        pressed
    }

    fn web_banner(&mut self, ui: &mut Ui, doc: u64, t: &Theme) {
        egui::Frame::NONE.fill(t.card).inner_margin(Margin::symmetric(14, 7)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let n = self.web_images;
                let what = if n == 1 { "1 picture on this page is on the web.".to_string() } else { format!("{n} pictures on this page are on the web.") };
                ui.label(egui::RichText::new(format!("{}  {what}", icon::GLOBE)).color(t.text_dim));
                if ui.button("Show them").on_hover_text("Loading them tells their websites that you opened this page").clicked() {
                    self.web_ok.insert(doc);
                }
                if ui.button("Always show").on_hover_text("Load web pictures on every page (web_images in the settings file)").clicked() {
                    self.always_web = Some(true);
                }
            });
        });
    }
}

/// Splits the page into blocks; text without a paragraph becomes one.
fn group(nodes: Vec<Node>) -> Vec<Vec<Node>> {
    let mut out: Vec<Vec<Node>> = Vec::new();
    let mut run: Vec<Node> = Vec::new();
    for n in nodes {
        if is_block(&n) {
            if run.iter().any(|n| !n.is_blank()) {
                out.push(std::mem::take(&mut run));
            }
            run.clear();
            out.push(vec![n]);
        } else {
            run.push(n);
        }
    }
    if run.iter().any(|n| !n.is_blank()) {
        out.push(run);
    }
    out
}

/// Looks up the files a page refers to, once, when it is built.
struct Files {
    base: Option<PathBuf>,
    resolver: Resolver,
    web: usize,
    /// Notes that may still be embedded.
    budget: usize,
    /// Bytes of them.
    bytes: usize,
    used: Vec<(PathBuf, Option<crate::fileio::Stamp>)>,
    missing: Vec<Missing>,
}

impl Files {
    fn resolve(&mut self, nodes: &mut [Node], depth: usize) {
        for n in nodes {
            let Node::El(e) = n else { continue };
            // The file it is written in, for what leads somewhere.
            e.attrs.retain(|(k, _)| k != "x-from");
            if depth > 0
                && matches!(e.tag.as_str(), "a" | "video" | "audio" | "iframe" | "embed" | "object" | "x-embed")
                && let Some(b) = &self.base
            {
                e.set("x-from", b.display().to_string());
            }
            match e.tag.as_str() {
                "img" => {
                    // GitHub's way to pick a picture by theme.
                    for (end, only) in [("#gh-dark-mode-only", "dark"), ("#gh-light-mode-only", "light")] {
                        if e.attr("src").is_some_and(|s| s.ends_with(end)) {
                            e.set("x-only", only);
                        }
                    }
                    let mut on_web = false;
                    for k in ["src", "x-dark", "x-light"] {
                        let Some(src) = e.attr(k).map(str::to_string) else { continue };
                        let lower = src.to_ascii_lowercase();
                        let resolved = if lower.starts_with("http://") || lower.starts_with("https://") || src.starts_with("//") {
                            on_web = true;
                            if src.starts_with("//") { format!("https:{src}") } else { src }
                        } else if lower.starts_with("data:") {
                            src
                        } else {
                            let p = crate::markdown::file_url(&src).flatten().unwrap_or(&src);
                            let p = p.split(['#', '?']).next().unwrap_or(p);
                            match self.resolver.picture(p) {
                                Some(p) => {
                                    let p = std::path::absolute(&p).unwrap_or(p);
                                    self.used.push((p.clone(), crate::fileio::stamp(&p)));
                                    format!("file:{}:{}", mdmedia::modified(&p), p.display())
                                }
                                None => {
                                    self.missing.push((self.base.clone(), p.to_string(), false));
                                    String::new()
                                }
                            }
                        };
                        e.set(k, resolved);
                    }
                    self.web += usize::from(on_web);
                }
                "x-embed" => {
                    let target = e.attr("src").unwrap_or("").to_string();
                    if depth >= 3 || self.budget == 0 {
                        continue;
                    }
                    self.budget -= 1;
                    let path = self.resolver.note(&target, self.base.as_deref());
                    let Some(path) = path else {
                        self.missing.push((self.base.clone(), target, true));
                        continue;
                    };
                    self.used.push((path.clone(), crate::fileio::stamp(&path)));
                    if !crate::markdown::is_note(&path) {
                        continue;
                    }
                    let Ok((bytes, _)) = crate::fileio::read_regular(&path, 2 << 20) else { continue };
                    // Many large notes on one page would fill the memory.
                    let Some(left) = self.bytes.checked_sub(bytes.len()) else { continue };
                    self.bytes = left;
                    let mut nodes = mddom::parse(&String::from_utf8_lossy(&bytes));
                    // No two notes have the same budget left.
                    name_footnotes(&mut nodes, self.budget + 1);
                    if let Some((_, a)) = target.split_once('#') {
                        match mddom::section(&nodes, a) {
                            Some(s) => nodes = with_footnotes(s, nodes),
                            None => continue,
                        }
                    }
                    let mut inner = Files { resolver: self.resolver.at(path.parent()), base: Some(path), web: 0, budget: self.budget, bytes: self.bytes, used: Vec::new(), missing: Vec::new() };
                    inner.resolve(&mut nodes, depth + 1);
                    self.web += inner.web;
                    self.used.append(&mut inner.used);
                    self.missing.append(&mut inner.missing);
                    self.budget = inner.budget;
                    self.bytes = inner.bytes;
                    strip_ids(&mut nodes);
                    e.set("x-found", "1");
                    e.kids = nodes;
                }
                _ => self.resolve(&mut e.kids, depth),
            }
        }
    }
}

/// A part of a note, with the footnotes it refers to and no others.
fn with_footnotes(mut part: Vec<Node>, all: Vec<Node>) -> Vec<Node> {
    part.retain(|n| !mddom::is_footnote(n) && !n.el().is_some_and(|e| e.has_class("x-notes")));
    let used: HashSet<String> = mddom::used_footnotes(&part, &all).into_iter().collect();
    let mut notes: Vec<Node> = all.into_iter().filter(|n| mddom::is_footnote(n) && n.el().and_then(|e| e.attr("id")).is_some_and(|i| used.contains(i))).collect();
    if !notes.is_empty() {
        part.push(Node::El(El::new("hr")));
        part.append(&mut notes);
    }
    part
}

/// Begins the names of footnotes. Nobody writes it.
const NOTE_SIGN: char = '\u{1}';

/// Footnotes get names of their own, or a link to one could lead to a heading
/// or to the footnote of an embedded note. `note`: a number for the file.
fn name_footnotes(nodes: &mut [Node], note: usize) {
    fn walk(nodes: &mut [Node], f: &mut dyn FnMut(&mut El)) {
        for n in nodes {
            if let Node::El(e) = n {
                f(e);
                walk(&mut e.kids, f);
            }
        }
    }
    let mut names = HashMap::new();
    walk(nodes, &mut |e| {
        if e.has_class("footnote-definition")
            && let Some(id) = e.attr("id").map(str::to_string)
        {
            let name = format!("{NOTE_SIGN}{note}-{}", names.len());
            e.set("id", name.clone());
            // Links written by hand still find it.
            e.set("name", id.clone());
            names.entry(id).or_insert(name);
        }
    });
    walk(nodes, &mut |e| {
        if e.has_class("footnote-reference")
            && let Some(Node::El(a)) = e.kids.first_mut()
            && let Some(h) = a.attr("href").and_then(|h| h.strip_prefix('#'))
            && let Some(name) = names.get(h).or_else(|| names.get(&percent_decode(h)))
        {
            let href = format!("#{name}");
            a.set("href", href);
        }
    });
}

/// Embedded headings must not catch links meant for the page itself, and
/// embedded task boxes belong to another file.
fn strip_ids(nodes: &mut [Node]) {
    for n in nodes {
        if let Node::El(e) = n {
            e.attrs.retain(|(k, v)| k == "id" && v.starts_with(NOTE_SIGN) || k != "id" && k != "name" && k != "x-line");
            strip_ids(&mut e.kids);
        }
    }
}

#[derive(Clone)]
struct Style {
    size: f32,
    color: Color32,
    bold: bool,
    italic: bool,
    mono: bool,
    code: bool,
    kbd: bool,
    mark: bool,
    strike: bool,
    under: bool,
    /// 1: raised, -1: lowered.
    shift: i8,
    link: Option<usize>,
    align: Align,
}

impl Style {
    fn new(t: &Theme, size: f32) -> Style {
        Style {
            size,
            color: mix(t.text, t.editor_bg, 0.08),
            bold: false,
            italic: false,
            mono: false,
            code: false,
            kbd: false,
            mark: false,
            strike: false,
            under: false,
            shift: 0,
            link: None,
            align: Align::Min,
        }
    }

    /// What an element does to the text inside it.
    fn within(&self, e: &El, t: &Theme) -> Style {
        let mut s = self.clone();
        match e.tag.as_str() {
            "b" | "strong" | "th" | "dt" | "summary" => {
                s.bold = true;
                s.color = t.text;
            }
            "i" | "em" | "cite" | "var" | "dfn" | "address" => s.italic = true,
            "code" | "tt" | "samp" => {
                s.mono = true;
                s.code = true;
            }
            "kbd" => {
                s.mono = true;
                s.kbd = true;
            }
            "mark" => s.mark = true,
            "del" | "s" | "strike" => s.strike = true,
            "u" | "ins" => s.under = true,
            "small" => s.size *= 0.85,
            "big" => s.size *= 1.2,
            "sup" | "rt" => s.shift = 1,
            "sub" => s.shift = -1,
            "center" | "figcaption" | "caption" => s.align = Align::Center,
            "x-tag" => s.color = t.accent,
            _ => {}
        }
        if let Some(l) = heading_level(&e.tag) {
            s.bold = true;
            s.color = t.text;
            s.size *= [1.9, 1.5, 1.25, 1.1, 1.0, 0.92][l as usize - 1];
            if l == 6 {
                s.color = t.text_dim;
            }
        }
        match e.attr("align").or_else(|| e.style("text-align")).map(str::to_ascii_lowercase).as_deref() {
            Some("center" | "middle") => s.align = Align::Center,
            Some("right" | "end") => s.align = Align::Max,
            Some("left" | "start" | "justify") => s.align = Align::Min,
            _ => {}
        }
        // Nested elements multiply the size: keep it drawable.
        s.size = s.size.clamp(6.0, 100.0);
        if let Some(c) = e.attr("color").or_else(|| e.style("color")).and_then(css_color) {
            s.color = c;
        }
        match e.style("font-weight") {
            Some("bold" | "600" | "700" | "800" | "900") => s.bold = true,
            Some("normal" | "400") => s.bold = false,
            _ => {}
        }
        if e.style("font-style") == Some("italic") {
            s.italic = true;
        }
        s
    }

    fn format(&self, t: &Theme) -> TextFormat {
        let family = match (self.mono, self.bold, self.italic) {
            (true, false, _) => FontFamily::Monospace,
            (true, true, _) => FontFamily::Name(fonts::MONO_BOLD.into()),
            (_, true, true) => FontFamily::Name(fonts::BOLD_ITALIC.into()),
            (_, true, false) => FontFamily::Name(fonts::BOLD.into()),
            (_, false, true) => FontFamily::Name(fonts::ITALIC.into()),
            _ => FontFamily::Proportional,
        };
        let mut size = self.size * if self.mono { 0.88 } else { 1.0 };
        if self.shift != 0 {
            size *= 0.72;
        }
        let color = if self.link.is_some() { t.accent } else { self.color };
        let mut f = TextFormat { font_id: FontId::new(size, family), color, valign: Align::Center, ..Default::default() };
        f.italics = self.italic && self.mono;
        if self.shift != 0 {
            f.valign = if self.shift > 0 { Align::Min } else { Align::Max };
        }
        if self.code || self.kbd {
            f.background = mix(t.editor_bg, t.text, 0.11);
            f.background_corner_radius = CornerRadius::same(4);
            f.expand_bg = 1.5;
        }
        if self.kbd {
            f.background_stroke = Stroke::new(1.0, mix(t.border, t.text, 0.25));
        }
        if self.mark {
            f.background = if t.pal.dark { Color32::from_rgb(110, 92, 20) } else { Color32::from_rgb(255, 236, 130) };
            f.expand_bg = 1.0;
        }
        if self.strike {
            f.strikethrough = Stroke::new(1.0, color);
        }
        if self.under {
            f.underline = Stroke::new(1.0, color);
        }
        f
    }
}

fn css_color(s: &str) -> Option<Color32> {
    let s = s.trim().to_ascii_lowercase();
    if s.starts_with('#') {
        return Color32::from_hex(&s).ok();
    }
    if let Some(v) = s.strip_prefix("rgb").and_then(|v| v.trim_start_matches('a').strip_prefix('(')?.strip_suffix(')')) {
        let n: Vec<u8> = v.split([',', ' ']).filter_map(|p| p.trim().parse().ok()).collect();
        return (n.len() >= 3).then(|| Color32::from_rgb(n[0], n[1], n[2]));
    }
    let c = match s.as_str() {
        "red" => (230, 60, 60),
        "green" => (50, 160, 80),
        "blue" => (70, 120, 230),
        "yellow" => (220, 190, 40),
        "orange" => (235, 140, 40),
        "purple" => (150, 90, 210),
        "pink" => (240, 130, 170),
        "gray" | "grey" => (140, 140, 140),
        "brown" => (150, 100, 60),
        "cyan" | "aqua" => (40, 180, 200),
        "magenta" | "fuchsia" => (220, 70, 200),
        "lime" => (110, 210, 60),
        "teal" => (30, 140, 140),
        "navy" => (60, 80, 170),
        "gold" => (225, 180, 40),
        "crimson" => (220, 40, 70),
        "tomato" => (250, 100, 75),
        _ => return None,
    };
    Some(Color32::from_rgb(c.0, c.1, c.2))
}

/// Something in a line of text that is not text.
enum Atom {
    Picture { src: Source, size: Vec2 },
    /// A formula; the depth is how far it goes below the text line.
    Math { src: Source, size: Vec2, depth: f32 },
    /// With the task's line in the document.
    Check(bool, Option<usize>),
}

#[derive(Default)]
struct Line {
    job: LayoutJob,
    chars: usize,
    atoms: Vec<(usize, Atom)>,
    links: Vec<(Range<usize>, String, Option<String>)>,
    /// Drawings of the page itself among the text: not copied.
    signs: Vec<Range<usize>>,
    space: bool,
}

impl Line {
    fn push(&mut self, text: &str, f: TextFormat) {
        self.chars += text.chars().count();
        self.job.append(text, 0.0, f);
    }

    /// Text with runs of white space reduced to one space.
    fn text(&mut self, text: &str, f: TextFormat) {
        let mut out = String::with_capacity(text.len());
        for c in text.chars() {
            if matches!(c, ' ' | '\n' | '\t' | '\r') {
                if !self.space {
                    out.push(' ');
                }
                self.space = true;
            } else {
                out.push(if mdmedia::is_box(c) { '\u{fffd}' } else { c });
                self.space = false;
            }
        }
        if !out.is_empty() {
            self.push(&out, f);
        }
    }

    /// A drawing of the page itself, which is not copied.
    fn sign(&mut self, sign: &str, f: TextFormat) {
        let from = self.chars;
        self.push(sign, f);
        self.signs.push(from..self.chars);
        self.space = sign.ends_with(' ');
    }

    /// A little room beside text with a background.
    fn gap(&mut self, width: f32) {
        let f = TextFormat { font_id: FontId::new(BOX_FONT, FontFamily::Proportional), valign: Align::Center, ..Default::default() };
        self.push(&mdmedia::box_char(width).to_string(), f);
    }

    fn atom(&mut self, atom: Atom, size: Vec2, height: f32) {
        self.atoms.push((self.chars, atom));
        let f = TextFormat {
            font_id: FontId::new(BOX_FONT, FontFamily::Proportional),
            line_height: Some(height),
            valign: Align::Center,
            ..Default::default()
        };
        self.push(&mdmedia::box_char(size.x).to_string(), f);
        self.space = false;
    }
}

/// A place in the words of the page: which line of text it is, as the way
/// there through blocks, rows and cells, and the letter in it.
#[derive(Clone, Debug)]
struct End {
    at: Vec<u32>,
    to: CCursor,
}

impl PartialEq for End {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o).is_eq()
    }
}

impl Eq for End {}

impl PartialOrd for End {
    fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for End {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.at.cmp(&o.at).then(self.to.index.cmp(&o.to.index))
    }
}

/// What is marked on a page: from the letter, word or line it began with to
/// the one where it ends. It says nothing of how long it lasts.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    ends: Option<((End, End), (End, End))>,
    drag: bool,
}

impl Marks {
    pub fn all() -> Marks {
        let (a, b) = (End { at: vec![0], to: CCursor::new(0) }, End { at: vec![u32::MAX], to: CCursor::new(0) });
        Marks { ends: Some(((a.clone(), a), (b.clone(), b))), drag: false }
    }
    pub fn is_empty(&self) -> bool {
        self.range().is_none()
    }
    /// The page is another one. `to`: where a block that is as before is now.
    /// What was marked stays if nothing in it changed; while the mouse marks,
    /// it goes on from where it began.
    fn moved(&mut self, to: impl Fn(usize) -> Option<usize>) {
        let Some((a, b)) = self.ends.take() else { return };
        let one = |e: &End| to(e.at[0] as usize).map(|n| End { at: std::iter::once(n as u32).chain(e.at[1..].iter().copied()).collect(), to: e.to });
        let both = |u: &(End, End)| Some((one(&u.0)?, one(&u.1)?));
        let (from, till) = (a.0.at[0].min(b.0.at[0]), a.1.at[0].max(b.1.at[0]));
        let whole = to(till as usize).is_some() && (from..=till).all(|n| to(n as usize).is_some());
        self.ends = match (both(&a), both(&b)) {
            (Some(a), Some(b)) if whole || self.drag => Some((a, b)),
            (Some(a), _) if self.drag => Some((a.clone(), a)),
            _ => None,
        };
        self.drag &= self.ends.is_some();
    }
    fn range(&self) -> Option<(End, End)> {
        let (a, b) = self.ends.as_ref()?;
        let (from, to) = (a.0.clone().min(b.0.clone()), a.1.clone().max(b.1.clone()));
        (from < to).then_some((from, to))
    }
}

/// A line of text that is on the screen.
struct Seen {
    at: Vec<u32>,
    /// As much of it as can be seen.
    rect: Rect,
    pos: Pos2,
    galley: std::sync::Arc<egui::Galley>,
    resp: Response,
    /// The cell of a table it is in, as far as that can be seen.
    cell: Option<Rect>,
}

impl Seen {
    fn end(&self, to: CCursor) -> End {
        End { at: self.at.clone(), to }
    }
    /// The letter, word or line at a point, after so many clicks.
    fn unit(&self, p: Pos2, clicks: u8) -> (End, End) {
        let c = self.galley.cursor_from_pos(p - self.pos);
        if clicks < 2 {
            return (self.end(c), self.end(c));
        }
        let text: Vec<char> = self.galley.text().chars().collect();
        let i = c.index.0.min(text.len());
        let of = |x: &char| if clicks == 3 { *x != '\n' } else { is_word_char(*x) };
        let a = i - text[..i].iter().rev().take_while(|x| of(x)).count();
        let b = i + text[i..].iter().take_while(|x| of(x)).count();
        (self.end(CCursor::new(a)), self.end(CCursor::new(b.max((a + 1).min(text.len())))))
    }
}

/// What the mouse is at while it marks, also beside and between the lines.
fn near(seen: &[Seen], p: Pos2, clicks: u8) -> Option<(End, End)> {
    let here = |s: &&Seen| s.cell.is_some_and(|c| c.contains(p));
    let in_cell = seen.iter().any(|s| here(&s));
    let seen: Vec<&Seen> = seen.iter().filter(|s| !in_cell || here(s)).collect();
    let aside = |s: &Seen| (s.rect.left() - p.x).max(p.x - s.rect.right()).max(0.0);
    if let Some(s) = seen.iter().filter(|s| s.rect.y_range().contains(p.y)).min_by(|a, b| aside(a).total_cmp(&aside(b))) {
        return Some(s.unit(p, clicks));
    }
    let above = seen.iter().filter(|s| s.rect.bottom() < p.y).max_by(|a, b| a.at.cmp(&b.at)).map(|s| s.end(s.galley.end()));
    let e = above.or_else(|| seen.iter().min_by(|a, b| a.at.cmp(&b.at)).map(|s| s.end(CCursor::new(0))))?;
    Some((e.clone(), e))
}

/// The marked words, put together line by line.
#[derive(Default)]
struct Said {
    text: String,
    last: Option<(Rect, Vec<Cell>)>,
}

/// Table, row and column.
type Cell = (Id, usize, usize);

impl Said {
    fn add(&mut self, r: Rect, row: f32, cells: &[Cell], words: &str) {
        let t: String = words.chars().filter(|c| !mdmedia::is_box(*c)).collect();
        if t.is_empty() {
            return;
        }
        if let Some((l, was)) = &self.last {
            // As browsers do it, and spreadsheets read it: a tab for each cell, a line for each row.
            // Of tables in cells, the outermost where it is another cell.
            if let Some((a, b)) = was.iter().zip(cells).take_while(|(a, b)| a.0 == b.0).find(|(a, b)| a != b) {
                if a.1 != b.1 {
                    self.text.push('\n');
                }
                self.text.push_str(&"\t".repeat(if a.1 == b.1 { b.2.saturating_sub(a.2) } else { b.2 }));
            } else if l.bottom() <= r.top() {
                self.text.push_str(if row * 0.5 < r.top() - l.bottom() { "\n\n" } else { "\n" });
            } else if !self.text.ends_with(char::is_whitespace) && !t.starts_with(char::is_whitespace) {
                self.text.push(' ');
            }
        }
        self.text.push_str(&t);
        self.last = Some((r, cells.to_vec()));
    }
}

struct Render<'a> {
    /// Of the page.
    own: u64,
    t: &'a Theme,
    media: &'a mut Media,
    code: &'a mut HashMap<u64, LayoutJob>,
    tables: &'a mut HashMap<Id, Vec<(f32, f32)>>,
    row_heights: &'a mut HashMap<(Id, usize), f32>,
    row_lines: &'a mut HashMap<(Id, usize), Vec<(f32, f32)>>,
    /// Lines of the text and where they are, in the block that is drawn.
    lines: Vec<(f32, f32)>,
    tabbing: bool,
    /// Go through all of this block, also what is out of sight: its words are taken.
    whole: bool,
    /// The way to the line of text that comes next, for the order of all of them.
    path: Vec<u32>,
    nth: u32,
    /// What is marked.
    range: Option<(End, End)>,
    seen: &'a mut Vec<Seen>,
    said: &'a mut Said,
    /// The cell of a table that is drawn now, after those around it.
    cells: Vec<Cell>,
    open: &'a mut HashMap<Id, bool>,
    web: bool,
    waiting: bool,
    ids: Id,
    count: usize,
    goto: Option<String>,
    clicked: &'a mut Option<(String, Option<PathBuf>)>,
    ticked: &'a mut Option<(usize, bool)>,
    body: f32,
    gap: f32,
    find: Option<Regex>,
    /// Where the matches in this block are, from top to bottom.
    found: Vec<f32>,
    /// Which of them one is at.
    now: Option<usize>,
    row_found: &'a mut HashMap<(Id, usize), Vec<f32>>,
    /// Bring the match one is at into view.
    bring: &'a mut bool,
}

impl Render<'_> {
    /// Text that can be marked, the only way it is drawn.
    fn words(&mut self, ui: &Ui, resp: &Response, pos: Pos2, mut galley: std::sync::Arc<egui::Galley>, color: Color32, signs: &[Range<usize>]) {
        self.path.push(self.nth);
        let at = self.path.clone();
        self.path.pop();
        self.nth += 1;
        let shown = ui.is_visible() && ui.is_rect_visible(resp.rect);
        if !shown && !self.whole {
            return;
        }
        let rect = Rect::from_min_size(pos, galley.size());
        let plain = galley.clone();
        let mut marked = None;
        if let Some((a, b)) = self.range.as_ref().filter(|(a, b)| a.at <= at && at <= b.at) {
            let from = if a.at == at { a.to } else { CCursor::new(0) };
            let to = if b.at == at { b.to } else { galley.end() };
            let r = CCursorRange::two(from, to);
            if !r.is_empty() {
                if self.whole {
                    let [a, b] = r.sorted_cursors().map(|c| c.index.0);
                    let words: String = galley.text().chars().enumerate().take(b).skip(a).filter(|(i, _)| !signs.iter().any(|s| s.contains(i))).map(|c| c.1).collect();
                    self.said.add(rect, galley.rows.first().map_or(rect.height(), |r| r.height()), &self.cells, &words);
                }
                marked = Some(r);
            }
        }
        if !shown {
            return;
        }
        if let Some(r) = &marked {
            paint_text_selection(&mut galley, ui.visuals(), r, None);
        }
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::Text);
        }
        update_accesskit_for_text_widget(ui.ctx(), resp.id, marked, egui::emath::TSTransform::from_translation(pos.to_vec2()), &galley);
        ui.painter().galley(pos, galley, color);
        self.seen.push(Seen { at, rect: resp.rect.intersect(ui.clip_rect()), pos, galley: plain, resp: resp.clone(), cell: None });
    }

    /// A remark of the page itself, in place of what could not be shown.
    fn remark(&mut self, ui: &mut Ui, text: String) {
        let t = egui::RichText::new(text).color(self.t.error).size(self.body * 0.85);
        let (pos, galley, resp) = egui::Label::new(t).selectable(true).layout_in_ui(ui);
        resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, galley.text()));
        self.words(ui, &resp, pos, galley, self.t.error, &[]);
    }

    /// Remember where this line of the text is.
    fn place(&mut self, e: &El, y: f32) {
        if let Some(l) = e.attr("x-src").and_then(|l| l.parse().ok()) {
            self.lines.push((l, y));
        }
    }

    /// Whether a row that cannot be seen need not be drawn: all is known of it.
    fn row_known(&mut self, key: (Id, usize), y: f32, row: &[Node]) -> bool {
        if self.whole || self.tabbing && has_items(row) {
            return false;
        }
        if self.find.is_some() {
            let Some(f) = self.row_found.get(&key) else { return false };
            self.found.extend(f.iter().map(|f| y + f));
        }
        self.lines.extend(self.row_lines.get(&key).into_iter().flatten().map(|l| (l.0, l.1 + y)));
        true
    }

    /// What there is before a row: matches, lines, and whether a picture is waited for.
    fn row_begins(&mut self) -> (usize, usize, bool) {
        (self.found.len(), self.lines.len(), std::mem::take(&mut self.waiting))
    }

    fn row_done(&mut self, key: (Id, usize), y: f32, height: f32, from: (usize, usize, bool)) {
        if self.waiting {
            // Its height is not known before the pictures in it are there.
            self.row_heights.remove(&key);
            return;
        }
        self.waiting = from.2;
        self.row_heights.insert(key, height);
        if self.find.is_some() {
            self.row_found.insert(key, self.found[from.0..].iter().map(|f| f - y).collect());
        }
        if self.lines.len() > from.1 {
            self.row_lines.insert(key, self.lines[from.1..].iter().map(|l| (l.0, l.1 - y)).collect());
        }
    }

    /// Mark what was looked for, behind the text. `atoms`: where pictures and
    /// the like are in it.
    fn mark(&mut self, ui: &Ui, g: &egui::Galley, pos: Pos2, atoms: &[(usize, Atom)]) {
        let Some(re) = &self.find else { return };
        // Without the room beside code and keys: `Ctrl`+`C` is one word.
        let mut text = String::new();
        let mut at = Vec::new();
        for (i, c) in g.text().chars().enumerate() {
            if !mdmedia::is_box(c) || atoms.iter().any(|a| a.0 == i) {
                text.push(c);
                at.push(i);
            }
        }
        let mut ranges = Vec::new();
        let (mut byte, mut chars) = (0, 0);
        for m in re.find_iter(&text).filter(|m| !m.is_empty()) {
            chars += text[byte..m.start()].chars().count();
            let n = m.as_str().chars().count();
            ranges.push(at[chars]..at[chars + n - 1] + 1);
            chars += n;
            byte = m.end();
        }
        if ranges.is_empty() {
            return;
        }
        let mut rects: Vec<Vec<Rect>> = vec![Vec::new(); ranges.len()];
        let (mut n, mut k) = (0, 0);
        for row in &g.rows {
            let at = pos + row.pos.to_vec2();
            for c in &row.glyphs {
                while ranges.get(k).is_some_and(|r| r.end <= n) {
                    k += 1;
                }
                if ranges.get(k).is_some_and(|r| r.contains(&n)) {
                    let x = at.x + c.pos.x;
                    let r = Rect::from_min_max(pos2(x, at.y), pos2(x + c.advance_width, at.y + row.size.y));
                    match rects[k].last_mut() {
                        Some(last) if last.top() == r.top() => *last = last.union(r),
                        _ => rects[k].push(r),
                    }
                }
                n += 1;
            }
            n += usize::from(row.ends_with_newline);
        }
        for r in rects {
            let color = if self.now == Some(self.found.len()) { self.t.find_match_current } else { self.t.find_match };
            if self.now == Some(self.found.len()) && *self.bring && ui.is_visible() && let Some(r) = r.first() {
                *self.bring = false;
                ui.scroll_to_rect(r.expand2(vec2(30.0, 0.0)), None);
            }
            self.found.push(r.first().map_or(pos.y, |r| r.top()));
            for r in r {
                ui.painter().rect_filled(r.expand2(vec2(1.0, 0.0)), CornerRadius::same(2), color);
            }
        }
    }

    /// What is in a part that is closed counts for its title, which is at `y`.
    fn folded(&mut self, kids: &[Node], y: f32) {
        if let Some(re) = &self.find {
            let n: usize = lines_of(kids, self.web, self.t.pal.dark).iter().map(|l| re.find_iter(l).filter(|m| !m.is_empty()).count()).sum();
            self.found.extend((0..n).map(|_| y));
        }
        if let Some(l) = last_line(kids) {
            self.lines.push((l + 1.0, y));
        }
    }

    /// Show where the keyboard is, and bring it into view.
    fn focused(&self, ui: &Ui, resp: &Response, rects: &[Rect]) {
        if resp.gained_focus() {
            ui.scroll_to_rect(rects[0].expand(30.0), None);
        }
        if resp.has_focus() {
            for r in rects {
                ui.painter().rect_stroke(r.expand(2.0), CornerRadius::same(3), Stroke::new(1.5, self.t.accent), egui::StrokeKind::Outside);
            }
        }
    }

    /// An id that stays the same from frame to frame.
    fn id(&mut self) -> Id {
        self.count += 1;
        self.ids.with(self.count)
    }

    /// Blocks and loose text, one below the other.
    fn flow(&mut self, ui: &mut Ui, nodes: &[Node], s: &Style) {
        let mut first = true;
        let mut i = 0;
        // Of a long quote or folded part only what is on screen is laid out, as in lists.
        let long = nodes.len() > 40;
        // Each has ids of its own: what is unfolded in one changes nothing in the next.
        let id = self.id();
        let outer_ids = (self.ids, self.count);
        let outer = self.nth;
        self.path.push(outer);
        let clip = ui.clip_rect();
        while i < nodes.len() {
            let start = i;
            if is_block(&nodes[i]) {
                i += 1;
            } else {
                while i < nodes.len() && !is_block(&nodes[i]) {
                    i += 1;
                }
                if nodes[start..i].iter().all(Node::is_blank) {
                    continue;
                }
            }
            if !first {
                let tight = nodes[start].el().is_some_and(|e| matches!(e.tag.as_str(), "ul" | "ol" | "dd") || e.attr("x-indent").is_some());
                let heading = nodes[start].el().is_some_and(|e| heading_level(&e.tag).is_some());
                ui.add_space(if tight { self.gap * 0.4 } else if heading { self.gap * 1.5 } else { self.gap });
            }
            first = false;
            let y = ui.cursor().top();
            (self.ids, self.count) = (id.with(start), 0);
            if long {
                if let Some(h) = self.row_heights.get(&(id, start)).copied().filter(|_| self.goto.is_none())
                    && (y + h < clip.top() - 100.0 || y > clip.bottom() + 100.0)
                    && self.row_known((id, start), y, &nodes[start..i])
                {
                    ui.add_space(h);
                    continue;
                }
            }
            let from = if long { self.row_begins() } else { (0, 0, false) };
            self.path.push(start as u32);
            self.nth = 0;
            if is_block(&nodes[start]) {
                if let Node::El(e) = &nodes[start] {
                    self.block(ui, e, s);
                }
            } else {
                self.line(ui, &nodes[start..i], s);
            }
            self.path.pop();
            if long {
                self.row_done((id, start), y, ui.cursor().top() - y, from);
            }
        }
        (self.ids, self.count) = outer_ids;
        self.path.pop();
        self.nth = outer + 1;
    }

    /// Run `f` in a column that starts `left` points further right.
    fn indented<R>(&mut self, ui: &mut Ui, left: f32, right: f32, f: impl FnOnce(&mut Self, &mut Ui) -> R) -> (R, Rect) {
        let mut rect = ui.available_rect_before_wrap();
        rect.min.x += left;
        rect.max.x = (rect.max.x - right).max(rect.min.x + 40.0);
        let width = rect.width();
        let r = ui.scope_builder(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(Align::Min)), |ui| {
            ui.set_width(width);
            f(self, ui)
        });
        (r.inner, r.response.rect)
    }

    fn arrived(&mut self, ui: &Ui, e: &El, y: f32) {
        let here = |id: &str| self.goto.as_deref() == Some(id);
        if self.goto.is_some() && [e.attr("id"), e.attr("name")].into_iter().flatten().any(here) {
            ui.scroll_to_rect(Rect::from_min_size(pos2(ui.min_rect().left(), y - 8.0), vec2(1.0, 1.0)), Some(Align::TOP));
            self.goto = None;
        }
    }

    fn block(&mut self, ui: &mut Ui, e: &El, outer: &Style) {
        let y = ui.cursor().top();
        self.arrived(ui, e, y);
        self.place(e, y);
        let s = outer.within(e, self.t);
        match e.tag.as_str() {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.flow(ui, &e.kids, &s);
                if matches!(e.tag.as_str(), "h1" | "h2") && s.align == Align::Min {
                    ui.add_space(self.body * 0.3);
                    let r = ui.available_rect_before_wrap();
                    ui.painter().hline(r.x_range(), r.top(), Stroke::new(1.0, self.t.border));
                    ui.add_space(1.0);
                }
            }
            "hr" => {
                let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), self.body), Sense::hover());
                ui.painter().hline(r.x_range(), r.center().y, Stroke::new(2.0, self.t.border));
            }
            "pre" => self.pre(ui, e),
            "blockquote" => {
                let mut s = s;
                s.color = mix(s.color, self.t.editor_bg, 0.25);
                let (_, r) = self.indented(ui, self.body, 0.0, |r, ui| r.flow(ui, &e.kids, &s));
                let bar = Rect::from_min_max(pos2(r.left() - self.body, r.top()), pos2(r.left() - self.body + 4.0, r.bottom()));
                ui.painter().rect_filled(bar, CornerRadius::same(2), mix(self.t.border, self.t.text, 0.2));
            }
            "x-callout" => self.callout(ui, e, &s),
            "details" => self.details(ui, e, &s),
            "ul" | "ol" | "menu" => self.list(ui, e, &s),
            // A loose item without its list.
            "li" => {
                let mut l = El::new("ul");
                l.kids = vec![Node::El(e.clone())];
                self.list(ui, &l, &s);
            }
            "dd" => {
                self.indented(ui, self.body * 1.8, 0.0, |r, ui| r.flow(ui, &e.kids, &s));
            }
            "table" => self.table(ui, e, &s),
            "x-dmath" => self.display_math(ui, &text_of(&e.kids), &s),
            "x-embed" => self.embed(ui, e, &s),
            "x-toc" => {
                self.frame(ui, self.t.card, self.t.border, |r, ui| {
                    for d in e.kids.iter().filter_map(Node::el) {
                        let n = d.attr("x-indent").and_then(|n| n.parse::<f32>().ok()).unwrap_or(0.0);
                        r.indented(ui, n * r.body, 0.0, |r, ui| r.line(ui, &d.kids, &s));
                        ui.add_space(3.0);
                    }
                });
            }
            "div" if e.has_class("footnote-definition") => {
                let id = e.attr("id").unwrap_or("").to_string();
                let label = e.kids.first().map(Node::text).unwrap_or_default();
                let mut s = s;
                s.size *= 0.92;
                let top = ui.cursor().min;
                let (_, r) = self.indented(ui, self.body * 2.0, 0.0, |r, ui| {
                    let mut kids = e.kids.get(1..).unwrap_or(&[]).to_vec();
                    let mut back = El::new("a");
                    back.set("href", format!("#ref-{id}"));
                    back.kids = vec![sign(format!("\u{a0}{}", icon::ARROW_U_UP_LEFT))];
                    match kids.last_mut() {
                        Some(Node::El(p)) if p.tag == "p" => p.kids.push(Node::El(back)),
                        _ => kids.push(Node::El(back)),
                    }
                    r.flow(ui, &kids, &s)
                });
                let mut f = s.format(self.t);
                f.color = self.t.text_dim;
                let g = ui.fonts_mut(|x| x.layout_no_wrap(format!("{label}."), f.font_id, f.color));
                ui.painter().galley(pos2(r.left() - g.size().x - 6.0, top.y), g, self.t.text_dim);
            }
            _ => self.flow(ui, &e.kids, &s),
        }
    }

    // ------------------------------------------------------------ text

    /// A run of text, pictures and formulas, wrapped to the width.
    fn line(&mut self, ui: &mut Ui, nodes: &[Node], s: &Style) {
        let width = ui.available_width();
        let mut l = Line { space: true, ..Default::default() };
        for n in nodes {
            self.collect(ui, n, s, &mut l, width);
        }
        if l.chars == 0 {
            return;
        }
        l.job.wrap = TextWrapping { max_width: width, ..Default::default() };
        l.job.halign = s.align;
        let galley = ui.fonts_mut(|f| f.layout_job(l.job));
        let w = if s.align == Align::Min { galley.size().x } else { width };
        let selectable = ui.style().interaction.selectable_labels;
        let mut sense = Sense::hover();
        if selectable {
            sense |= Sense::click_and_drag();
            sense -= Sense::FOCUSABLE;
        }
        let (rect, resp) = ui.allocate_exact_size(vec2(w, galley.size().y), sense);
        resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, galley.text().replace(mdmedia::is_box, "")));
        let pos = match s.align {
            Align::Min => rect.left_top(),
            Align::Center => rect.center_top(),
            Align::Max => rect.right_top(),
        };
        self.mark(ui, &galley, pos, &l.atoms);
        self.words(ui, &resp, pos, galley.clone(), s.color, &l.signs);
        let visible = ui.is_rect_visible(rect) || ui.is_visible() && l.atoms.iter().any(|a| matches!(a.1, Atom::Check(..)));
        // Where each character ended up.
        if !l.atoms.is_empty() || !l.links.is_empty() {
            let mut n = 0;
            let mut spans: Vec<Vec<Rect>> = vec![Vec::new(); l.links.len()];
            // Links in the order of the text, so that one pass is enough.
            l.links.sort_by_key(|(r, _, _)| r.start);
            let mut k = 0;
            let mut atoms = l.atoms.iter().peekable();
            for row in &galley.rows {
                let at = pos + row.pos.to_vec2();
                for g in &row.glyphs {
                    let x = at.x + g.pos.x;
                    let r = Rect::from_min_max(pos2(x, at.y), pos2(x + g.advance_width, at.y + row.size.y));
                    while l.links.get(k).is_some_and(|(range, _, _)| range.end <= n) {
                        k += 1;
                    }
                    if l.links.get(k).is_some_and(|(range, _, _)| range.contains(&n)) {
                        match spans[k].last_mut() {
                            Some(last) if last.top() == r.top() => *last = last.union(r),
                            _ => spans[k].push(r),
                        }
                    }
                    while atoms.peek().is_some_and(|a| a.0 < n) {
                        atoms.next();
                    }
                    if let Some((_, a)) = atoms.next_if(|a| a.0 == n) {
                        if visible {
                            self.paint_atom(ui, a, r, s);
                        }
                    }
                    n += 1;
                }
                n += usize::from(row.ends_with_newline);
            }
            for ((range, href, from), rects) in l.links.iter().zip(spans) {
                self.link(ui, href, from.as_deref(), &rects, || {
                    let t: String = galley.text().chars().skip(range.start).take(range.len()).filter(|c| !mdmedia::is_box(*c)).collect();
                    t.trim().to_string()
                });
            }
        }
    }

    fn link(&mut self, ui: &mut Ui, href: &str, from: Option<&str>, rects: &[Rect], text: impl Fn() -> String) {
        let id = self.id();
        if rects.is_empty() || !ui.is_visible() {
            return;
        }
        let mut all: Option<Response> = None;
        for (i, r) in rects.iter().enumerate() {
            let resp = ui.interact(*r, id.with(i), Sense::click());
            all = Some(match all {
                Some(a) => a.union(resp),
                None => resp,
            });
        }
        let Some(resp) = all else { return };
        resp.widget_info(|| WidgetInfo::labeled(Role::Link, true, if href.starts_with("#ref-") { "Back to the text".to_string() } else { plain(&text()) }));
        self.focused(ui, &resp, rects);
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            for r in rects {
                ui.painter().hline(r.x_range(), r.bottom() - 2.0, Stroke::new(1.0, self.t.accent));
            }
        }
        if resp.clicked() {
            *self.clicked = Some((href.to_string(), from.map(PathBuf::from)));
        }
        let shown = match href.strip_prefix(NOTE_SCHEME) {
            Some(n) => percent_decode(n),
            None if href.contains(NOTE_SIGN) => if href.starts_with("#ref-") { "Back to the text" } else { "Footnote" }.to_string(),
            None => href.to_string(),
        };
        resp.on_hover_ui(|ui| {
            ui.set_max_width(500.0);
            ui.label(shown);
        });
    }

    fn paint_atom(&mut self, ui: &mut Ui, a: &Atom, r: Rect, s: &Style) {
        let center = r.center();
        match a {
            Atom::Picture { src, size } => {
                self.media.paint(ui, src, Rect::from_center_size(center, *size));
            }
            Atom::Math { src, size, depth } => {
                let base = center.y + baseline(ui, s);
                let min = pos2(r.left(), base + depth - size.y);
                let min = pos2(min.x, (min.y * ui.pixels_per_point()).round() / ui.pixels_per_point());
                self.media.paint(ui, src, Rect::from_min_size(min, *size));
            }
            Atom::Check(on, line) => self.checkbox(ui, center, *on, *line),
        }
    }

    fn checkbox(&mut self, ui: &mut Ui, center: Pos2, on: bool, line: Option<usize>) {
        let r = Rect::from_center_size(center, Vec2::splat(self.body * 0.95));
        let mut hot = false;
        if let Some(line) = line {
            let id = self.id();
            let resp = ui.interact(r.expand(4.0), id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
            resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, format!("Task on line {}", line.saturating_add(1))));
            hot = resp.hovered();
            self.focused(ui, &resp, &[r]);
            if resp.clicked() {
                *self.ticked = Some((line, !on));
            }
        }
        let p = ui.painter();
        let round = CornerRadius::same((self.body * 0.19).round() as u8);
        if on {
            p.rect_filled(r, round, self.t.accent);
            let k = |x: f32, y: f32| r.min + vec2(r.width() * x, r.height() * y);
            p.add(Shape::line(vec![k(0.22, 0.52), k(0.43, 0.72), k(0.78, 0.3)], Stroke::new(2.0, self.t.on_accent)));
        } else {
            p.rect_stroke(r, round, Stroke::new(1.5, if hot { self.t.accent } else { self.t.text_faint }), egui::StrokeKind::Inside);
        }
    }

    fn math_source(&self, ui: &Ui, tex: &str, display: bool, s: &Style) -> Source {
        let color = if s.link.is_some() { self.t.accent } else { s.color };
        // KaTeX's letters are small next to ordinary fonts, as on websites.
        let px = (s.size * 1.15 * 64.0) as u32;
        let _ = ui;
        Source::Math { tex: tex.to_string(), display, color: [color.r(), color.g(), color.b()], px }
    }

    fn collect(&mut self, ui: &Ui, n: &Node, s: &Style, l: &mut Line, width: f32) {
        let e = match n {
            Node::Text(t) => return l.text(t, s.format(self.t)),
            Node::El(e) => e,
        };
        let y = ui.cursor().top();
        self.arrived(ui, e, y);
        match e.tag.as_str() {
            "br" => {
                l.push("\n", s.format(self.t));
                l.space = true;
            }
            "wbr" | "rp" => {}
            "img" => self.image(ui, e, s, l, width),
            "x-sign" => l.sign(&text_of(&e.kids), s.format(self.t)),
            "input" => {
                if e.attr("type") == Some("checkbox") {
                    let size = Vec2::splat(self.body * 1.1);
                    l.atom(Atom::Check(e.attr("checked").is_some(), task_line(e)), size, size.y);
                    l.text(" ", s.format(self.t));
                }
            }
            "video" | "audio" | "iframe" | "embed" | "object" => {
                let inner = e.kids.iter().filter_map(Node::el).find_map(|k| k.attr("src"));
                if let Some(src) = e.attr("src").or(e.attr("data")).or(inner) {
                    let glyph = if e.tag == "audio" { icon::SPEAKER_HIGH } else { icon::PLAY_CIRCLE };
                    self.add_link(src, e.attr("x-from"), s, l, |_, s, l, t| {
                        l.sign(&format!("{glyph} "), s.format(t));
                        l.text(src, s.format(t));
                    });
                }
            }
            "x-math" => {
                let tex = text_of(&e.kids);
                let src = self.math_source(ui, &tex, false, s);
                match self.media.get(ui.ctx(), &src) {
                    State::Ready(p) => {
                        let k = (width / p.size.x).min(1.0);
                        let (size, depth) = (p.size * k, p.depth * k);
                        // Room for it on both sides of the middle of the text.
                        let c = baseline(ui, s);
                        let half = (size.y - depth - c).max(depth + c);
                        l.atom(Atom::Math { src, size, depth }, size, half * 2.0);
                    }
                    st => {
                        self.waiting |= matches!(st, State::Loading);
                        let mut s = s.clone();
                        s.mono = true;
                        if matches!(st, State::Failed(_)) {
                            s.color = self.t.error;
                        }
                        l.text(&tex, s.format(self.t));
                    }
                }
            }
            "a" => match e.attr("href") {
                Some(href) => self.add_link(href, e.attr("x-from"), s, l, |r, s, l, _| e.kids.iter().for_each(|k| r.collect(ui, k, s, l, width))),
                None => e.kids.iter().for_each(|k| self.collect(ui, k, s, l, width)),
            },
            "q" => {
                l.text("“", s.format(self.t));
                e.kids.iter().for_each(|k| self.collect(ui, k, s, l, width));
                l.text("”", s.format(self.t));
            }
            _ => {
                let mut s = s.within(e, self.t);
                if s.code && e.tag == "code" && s.link.is_none() {
                    s.color = self.t.text;
                }
                if e.has_class("footnote-reference") {
                    if let Some(h) = e.kids.first().and_then(Node::el).and_then(|a| a.attr("href")) {
                        if self.goto.as_deref() == Some(&format!("ref-{}", h.trim_start_matches('#'))) {
                            ui.scroll_to_rect(Rect::from_min_size(pos2(0.0, y - 8.0), vec2(1.0, 1.0)), Some(Align::TOP));
                            self.goto = None;
                        }
                    }
                }
                if e.tag == "code" {
                    // Spaces count here.
                    let t = text_of(&e.kids).replace('\n', " ");
                    l.space = false;
                    if !t.is_empty() {
                        l.gap(2.5);
                        l.push(&t, s.format(self.t));
                        l.gap(2.5);
                    }
                } else {
                    if e.tag == "kbd" {
                        l.gap(3.0);
                    }
                    e.kids.iter().for_each(|k| self.collect(ui, k, &s, l, width));
                    if e.tag == "kbd" {
                        l.gap(3.0);
                    }
                }
            }
        }
    }

    fn add_link(&mut self, href: &str, from: Option<&str>, s: &Style, l: &mut Line, f: impl FnOnce(&mut Self, &Style, &mut Line, &Theme)) {
        let start = l.chars;
        let mut s = s.clone();
        s.link = Some(l.links.len());
        let t = self.t;
        f(self, &s, l, t);
        if l.chars > start {
            l.links.push((start..l.chars, href.to_string(), from.map(str::to_string)));
        }
    }

    // ------------------------------------------------------------ pictures

    fn image(&mut self, ui: &Ui, e: &El, s: &Style, l: &mut Line, width: f32) {
        let theme = if self.t.pal.dark { "x-dark" } else { "x-light" };
        let raw = e.attr(theme).or(e.attr("src")).unwrap_or("");
        if e.attr("x-only").is_some_and(|o| (o == "dark") != self.t.pal.dark) {
            return;
        }
        let alt = e.attr("alt").unwrap_or("").trim();
        let note = |l: &mut Line, glyph: &str, what: String, r: &Self| {
            let mut s = s.clone();
            if s.link.is_none() {
                s.color = r.t.text_dim;
            }
            s.size *= 0.92;
            let mut f = s.format(r.t);
            f.background = r.t.card;
            f.expand_bg = 2.0;
            l.space = false;
            l.sign(&format!("{glyph}\u{a0}"), f.clone());
            l.push(&what, f);
            l.space = false;
        };
        let src = if let Some(f) = raw.strip_prefix("file:") {
            let (time, path) = f.split_once(':').unwrap_or(("0", f));
            Source::File(PathBuf::from(path), time.parse().unwrap_or(0))
        } else if raw.starts_with("data:") {
            Source::Data(raw.to_string())
        } else if raw.is_empty() {
            return note(l, icon::IMAGE_BROKEN, format!("{} (not found)", if alt.is_empty() { "image" } else { alt }), self);
        } else if self.web {
            Source::Web(raw.to_string())
        } else {
            return note(l, icon::IMAGE, if alt.is_empty() { "image on the web".into() } else { alt.to_string() }, self);
        };
        let (state, src) = self.media.picture(ui.ctx(), src, &mut self.waiting);
        match state {
            State::Loading => {
                note(l, icon::IMAGE, if alt.is_empty() { "…".into() } else { alt.to_string() }, self);
            }
            State::Failed(why) => note(l, icon::IMAGE_BROKEN, format!("{} ({why})", if alt.is_empty() { "image" } else { alt }), self),
            State::Ready(p) => {
                let len = |k: &str, of: f32| {
                    let v = e.attr(k).or_else(|| e.style(k))?.trim();
                    let n: f32 = v.trim_end_matches("px").trim_end_matches('%').trim().parse().ok().filter(|n| *n > 0.0)?;
                    Some(if v.ends_with('%') { of * n / 100.0 } else { n / ui.ctx().zoom_factor() })
                };
                // Large menus make nothing larger here.
                let zoom = ui.ctx().zoom_factor();
                let natural = p.size / zoom;
                let ratio = p.size.y / p.size.x;
                let mut size = match (len("width", width), len("height", natural.y)) {
                    (Some(w), Some(h)) => vec2(w, h),
                    (Some(w), None) => vec2(w, w * ratio),
                    (None, Some(h)) => vec2(h / ratio, h),
                    _ => natural,
                };
                let max = (width - 1.0).max(8.0);
                if size.x > max {
                    size *= max / size.x;
                }
                size = size.min(Vec2::splat(12_000.0)).max(Vec2::splat(1.0));
                l.atom(Atom::Picture { src, size }, size, size.y + 4.0);
            }
        }
    }

    fn display_math(&mut self, ui: &mut Ui, tex: &str, s: &Style) {
        let src = self.math_source(ui, tex, true, s);
        match self.media.get(ui.ctx(), &src) {
            State::Ready(p) => self.centered(ui, &src, p.size, "Formula"),
            State::Loading => {
                self.waiting = true;
                self.code_box(ui, tex, None);
            }
            State::Failed(why) => {
                self.code_box(ui, tex, None);
                self.remark(ui, format!("This formula could not be drawn: {}", short(&why)));
            }
        }
    }

    /// A picture on its own line; wider ones scroll sideways.
    fn centered(&mut self, ui: &mut Ui, src: &Source, size: Vec2, label: &str) {
        let width = ui.available_width();
        let id = self.id();
        let media = &mut *self.media;
        let mut paint = |ui: &mut Ui| {
            let (r, resp) = ui.allocate_exact_size(vec2(size.x.max(width), size.y), Sense::hover());
            resp.widget_info(|| WidgetInfo::labeled(Role::Image, true, label));
            if ui.is_rect_visible(r) {
                media.paint(ui, src, Rect::from_center_size(r.center(), size));
            }
        };
        if size.x > width {
            ScrollArea::horizontal().id_salt(id).auto_shrink([false, true]).show(ui, paint);
        } else {
            paint(ui);
        }
    }

    // ------------------------------------------------------------ code

    fn pre(&mut self, ui: &mut Ui, e: &El) {
        let code = e.kids.iter().filter_map(Node::el).find(|k| k.tag == "code");
        let text = text_of(&e.kids);
        let text = text.trim_end_matches('\n');
        let text = text.strip_prefix('\n').unwrap_or(text);
        let lang = code.and_then(|c| c.attr("class")).and_then(|c| c.split_whitespace().find_map(|c| c.strip_prefix("language-")));
        if lang == Some("mermaid") {
            let c = |c: Color32| [c.r(), c.g(), c.b()];
            let t = self.t;
            let src = Source::Mermaid { code: text.to_string(), colors: [c(t.editor_bg), c(t.card), c(t.text), c(t.text_dim), c(t.accent)] };
            match self.media.get(ui.ctx(), &src) {
                State::Ready(mut p) => {
                    // Shrink wide diagrams, as long as they stay readable.
                    p.size /= ui.ctx().zoom_factor();
                    let k = (ui.available_width() / p.size.x).clamp(0.6, 1.0);
                    p.size *= k;
                    return self.centered(ui, &src, p.size, "Diagram");
                }
                State::Loading => self.waiting = true,
                State::Failed(why) => {
                    self.code_box(ui, text, lang);
                    self.remark(ui, format!("This diagram could not be drawn: {}", short(&why)));
                    return;
                }
            }
        }
        self.code_box(ui, text, lang);
    }

    fn code_box(&mut self, ui: &mut Ui, text: &str, lang: Option<&str>) {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (text, lang, self.t.text.to_array(), self.t.syntax[1].to_array(), highlight::get().is_some(), self.body.to_bits()).hash(&mut h);
        let key = h.finish();
        let (t, size) = (self.t, self.body * 0.88);
        let job = self.code.entry(key).or_insert_with(|| code_job(text, lang, t, size)).clone();
        let id = self.id();
        let bg = mix(self.t.editor_bg, self.t.text, 0.05);
        let r = egui::Frame::NONE.fill(bg).stroke(Stroke::new(1.0, self.t.border)).corner_radius(6).inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Long lines scroll; wrapped code is hard to read.
            ScrollArea::horizontal().id_salt(id).auto_shrink([false, true]).show(ui, |ui| {
                let label = egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend).selectable(true);
                let (pos, galley, resp) = label.layout_in_ui(ui);
                resp.widget_info(|| WidgetInfo::labeled(Role::Label, true, galley.text()));
                self.mark(ui, &galley, pos, &[]);
                self.words(ui, &resp, pos, galley, self.t.text, &[]);
            });
        });
        let rect = r.response.rect;
        let hover = ui.rect_contains_pointer(rect);
        let copied = ui.ctx().data(|d| d.get_temp::<f64>(id)).is_some_and(|at| ui.input(|i| i.time) - at < 1.5);
        let br = Rect::from_min_size(rect.right_top() + vec2(-34.0, 5.0), vec2(28.0, 24.0));
        let resp = ui.interact(br, id.with("copy"), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Copy code"));
        if hover || copied || resp.has_focus() {
            let fill = if resp.hovered() { self.t.hover } else { bg };
            ui.painter().rect_filled(br, CornerRadius::same(4), fill);
            let (glyph, color) = if copied { (icon::CHECK, self.t.accent) } else { (icon::COPY, self.t.text_dim) };
            ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, glyph, FontId::proportional(15.0), color);
        } else if let Some(l) = lang {
            let g = ui.painter().layout_no_wrap(l.chars().take(24).collect(), FontId::proportional(self.body * 0.72), self.t.text_faint);
            // Only where it does not cover the code.
            if rect.width() > 260.0 {
                let at = pos2(rect.right() - g.size().x - 9.0, rect.top() + 4.0);
                ui.painter().rect_filled(Rect::from_min_size(at, g.size()).expand(3.0), CornerRadius::same(3), bg);
                ui.painter().galley(at, g, self.t.text_faint);
            }
        }
        self.focused(ui, &resp, &[br]);
        if resp.on_hover_text("Copy").clicked() {
            ui.ctx().copy_text(text.to_string());
            let now = ui.input(|i| i.time);
            ui.ctx().data_mut(|d| d.insert_temp(id, now));
            ui.ctx().request_repaint_after(Duration::from_millis(1600));
        }
    }

    // ------------------------------------------------------------ boxes

    fn frame<R>(&mut self, ui: &mut Ui, fill: Color32, line: Color32, f: impl FnOnce(&mut Self, &mut Ui) -> R) -> R {
        egui::Frame::NONE
            .fill(fill)
            .stroke(Stroke::new(1.0, line))
            .corner_radius(6)
            .inner_margin(Margin::symmetric(14, 11))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                f(self, ui)
            })
            .inner
    }

    fn is_open(&self, id: Id, default: bool) -> bool {
        self.open.get(&id).copied().unwrap_or(default)
    }

    /// A line with a triangle that folds what is below it.
    fn fold_line(&mut self, ui: &mut Ui, id: Id, open: bool, nodes: &[Node], s: &Style) {
        let row = ui.cursor().min;
        let w = self.body * 1.3;
        let (_, r) = self.indented(ui, w, 0.0, |r, ui| r.line(ui, nodes, s));
        let r = Rect::from_min_max(row, r.max.max(row + Vec2::splat(self.body)));
        let mid = pos2(row.x + self.body * 0.45, row.y + s.size * 0.7);
        let glyph = if open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
        ui.painter().text(mid, egui::Align2::CENTER_CENTER, glyph, FontId::proportional(self.body * 0.9), s.color);
        let resp = ui.interact(r, id, Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::DisclosureTriangle, true, plain(&text_of(nodes))));
        self.focused(ui, &resp, &[r]);
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.open.insert(id, !open);
            ui.ctx().request_repaint();
        }
    }

    fn details(&mut self, ui: &mut Ui, e: &El, s: &Style) {
        let id = fold_id(self.own, e);
        let open = self.is_open(id, e.attr("open").is_some());
        let at = e.kids.iter().position(|k| k.el().is_some_and(|k| k.tag == "summary"));
        let title = match at.and_then(|i| e.kids[i].el()) {
            Some(k) => k.kids.clone(),
            None => vec![Node::Text("Details".into())],
        };
        let title: Vec<Node> = if title.iter().any(is_block) {
            // `<summary><h3>Title</h3></summary>`
            title.into_iter().flat_map(|n| if let Node::El(e) = n { if is_block(&Node::El(e.clone())) { e.kids } else { vec![Node::El(e)] } } else { vec![n] }).collect()
        } else {
            title
        };
        let mut head = s.clone();
        head.bold = true;
        head.color = self.t.text;
        let y = ui.cursor().top();
        self.fold_line(ui, id, open, &title, &head);
        let kids: Vec<Node> = e.kids.iter().enumerate().filter(|(i, _)| Some(*i) != at).map(|(_, k)| k.clone()).collect();
        if !open {
            self.folded(&kids, y);
        }
        if open {
            ui.add_space(self.gap * 0.6);
            self.indented(ui, self.body * 1.3, 0.0, |r, ui| r.flow(ui, &kids, s));
        }
    }

    fn callout(&mut self, ui: &mut Ui, e: &El, s: &Style) {
        let kind = e.attr("type").unwrap_or("note");
        let (color, glyph) = callout_style(kind, self.t);
        let id = fold_id(self.own, e);
        let fold = e.attr("fold").unwrap_or("");
        let mut title = Vec::new();
        let mut kids = &e.kids[..];
        if let Some(Node::El(t)) = kids.first() {
            if t.tag == "x-title" {
                title = t.kids.clone();
                kids = &kids[1..];
            }
        }
        if text_of(&title).trim().is_empty() {
            let own = e.attr("title").filter(|t| !t.is_empty()).map(str::to_string);
            let mut name = kind.to_string();
            if let Some(c) = name.get_mut(0..1) {
                c.make_ascii_uppercase();
            }
            title = vec![Node::Text(own.unwrap_or(name))];
        }
        title.insert(0, sign(format!("{glyph}\u{a0}\u{a0}")));
        let open = fold.is_empty() || self.is_open(id, fold == "+");
        let y = ui.cursor().top();
        let r = egui::Frame::NONE.fill(mix(self.t.editor_bg, color, 0.1)).corner_radius(6).inner_margin(Margin { left: 16, right: 14, top: 10, bottom: 10 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let mut head = s.clone();
            head.bold = true;
            head.color = color;
            if fold.is_empty() {
                self.line(ui, &title, &head);
            } else {
                self.fold_line(ui, id, open, &title, &head);
            }
            if !open {
                self.folded(kids, y);
            }
            if open && kids.iter().any(|k| !k.is_blank()) {
                ui.add_space(self.gap * 0.6);
                self.flow(ui, kids, s);
            }
        });
        let r = r.response.rect;
        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(4.0, r.height())), CornerRadius { nw: 6, sw: 6, ne: 0, se: 0 }, color);
    }

    fn embed(&mut self, ui: &mut Ui, e: &El, s: &Style) {
        let src = e.attr("src").unwrap_or("").to_string();
        let mut a = El::new("a");
        a.set("href", format!("{NOTE_SCHEME}{src}"));
        if let Some(f) = e.attr("x-from") {
            a.set("x-from", f);
        }
        a.kids = vec![sign(format!("{} ", icon::FILE_TEXT)), Node::Text(embed_name(e))];
        if e.attr("x-found").is_none() {
            return self.line(ui, &[Node::El(a)], s);
        }
        let (_, r) = self.indented(ui, self.body, 0.0, |r, ui| {
            let mut small = s.clone();
            small.size *= 0.82;
            r.line(ui, &[Node::El(a)], &small);
            ui.add_space(r.gap * 0.5);
            r.flow(ui, &e.kids, s);
        });
        ui.painter().vline(r.left() - self.body + 1.0, r.y_range(), Stroke::new(2.0, self.t.accent));
    }

    fn list(&mut self, ui: &mut Ui, e: &El, s: &Style) {
        let ordered = e.tag == "ol";
        let mut n: i64 = e.attr("start").and_then(|v| v.parse().ok()).unwrap_or(1);
        let step = if e.attr("reversed").is_some() { -1 } else { 1 };
        if step < 0 && e.attr("start").is_none() {
            n = e.kids.iter().filter_map(Node::el).filter(|k| k.tag == "li").count() as i64;
        }
        // Text that is in no item is shown between them.
        let loose_text: Vec<El> = e.kids.iter().filter(|k| k.el().is_none() && !k.is_blank()).map(|k| El { kids: vec![k.clone()], ..El::new("p") }).collect();
        let mut loose_text = loose_text.iter();
        let items: Vec<&El> = e.kids.iter().filter(|k| !k.is_blank()).filter_map(|k| k.el().or_else(|| loose_text.next())).collect();
        // Items with paragraphs of their own get more room.
        let loose = items.iter().any(|i| i.kids.iter().any(|k| k.el().is_some_and(|k| k.tag == "p")));
        let numbers = if ordered { n.max(n.saturating_add(items.len() as i64)).to_string().len() } else { 0 };
        let left = self.body * (1.6 + 0.55 * (numbers.max(1) as f32 - 1.0));
        // Roman numbers and those of single items may be wider than that.
        let mut left = left;
        if ordered {
            let mut k = n;
            let mut longest = String::new();
            for i in items.iter().filter(|i| i.tag == "li") {
                k = i.attr("value").and_then(|v| v.parse().ok()).unwrap_or(k);
                let l = number(e, k);
                if l.len() > longest.len() {
                    longest = l;
                }
                k = k.saturating_add(step);
            }
            if longest.len() > numbers || e.attr("type").is_some() {
                let f = FontId::proportional(s.size);
                let w = ui.fonts_mut(|x| x.layout_no_wrap(format!("{longest}."), f, s.color)).size().x;
                left = left.max(w + self.body * 0.45);
            }
        }
        // Bullets change with depth: ● ○ ■.
        let depth = ui.data(|d| d.get_temp::<usize>(Id::unique("md-depth"))).unwrap_or(0);
        let mut first = true;
        let id = self.id();
        // Items get ids of their own, so that skipping some changes nothing.
        let outer_ids = (self.ids, self.count);
        let outer = self.nth;
        self.path.push(outer);
        for (k, item) in items.into_iter().enumerate() {
            (self.ids, self.count) = (id.with(k), 0);
            // More than one line of text in one that is no item.
            self.nth = (k as u32) << 12;
            if !first {
                ui.add_space(self.gap * if loose { 0.8 } else { 0.35 });
            }
            first = false;
            if item.tag != "li" {
                self.block(ui, item, s);
                continue;
            }
            let y = ui.cursor().top();
            self.arrived(ui, item, y);
            self.place(item, y);
            if let Some(v) = item.attr("value").and_then(|v| v.parse().ok()) {
                n = v;
            }
            // Of long lists only what is on screen is laid out.
            let clip = ui.clip_rect();
            if let Some(h) = self.row_heights.get(&(id, k)).copied().filter(|_| self.goto.is_none()) {
                if (y + h < clip.top() - 100.0 || y > clip.bottom() + 100.0) && self.row_known((id, k), y, &item.kids) {
                    ui.add_space(h);
                    n = n.saturating_add(step);
                    continue;
                }
            }
            let from = self.row_begins();
            // A task: the box takes the place of the bullet.
            let mut kids = std::borrow::Cow::Borrowed(&item.kids);
            let mut check = None;
            fn first_box(nodes: &[Node]) -> Option<(usize, (bool, Option<usize>), bool)> {
                let i = nodes.iter().position(|k| !k.is_blank())?;
                let e = nodes[i].el()?;
                if e.tag == "input" && e.attr("type") == Some("checkbox") {
                    return Some((i, (e.attr("checked").is_some(), task_line(e)), false));
                }
                (e.tag == "p").then(|| first_box(&e.kids)).flatten().map(|(_, on, _)| (i, on, true))
            }
            if let Some((i, on, in_p)) = first_box(&item.kids) {
                check = Some(on);
                let k = kids.to_mut();
                if in_p {
                    if let Node::El(p) = &mut k[i] {
                        let j = p.kids.iter().position(|k| !k.is_blank()).unwrap_or(0);
                        p.kids.remove(j);
                    }
                } else {
                    k.remove(i);
                }
            }
            let mut inner = s.within(item, self.t);
            if check.is_some_and(|c| c.0) {
                inner.color = mix(inner.color, self.t.editor_bg, 0.35);
            }
            ui.data_mut(|d| d.insert_temp(Id::unique("md-depth"), depth + 1));
            let (_, r) = self.indented(ui, left, 0.0, |r, ui| {
                if kids.iter().all(Node::is_blank) {
                    ui.add_space(r.body * 1.4);
                }
                r.flow(ui, &kids, &inner)
            });
            ui.data_mut(|d| d.insert_temp(Id::unique("md-depth"), depth));
            let row = ui.fonts_mut(|f| f.row_height(&FontId::proportional(s.size)));
            let mid = pos2(r.left() - self.body * 0.75, r.top() + row / 2.0);
            if let Some((on, line)) = check {
                self.checkbox(ui, mid, on, line);
            } else if ordered {
                let label = number(e, n);
                let g = ui.painter().layout_no_wrap(format!("{label}."), FontId::proportional(s.size), mix(s.color, self.t.editor_bg, 0.2));
                ui.painter().galley(pos2(r.left() - self.body * 0.4 - g.size().x, r.top()), g, s.color);
            } else {
                let c = mix(s.color, self.t.editor_bg, 0.2);
                let q = self.body * 0.17;
                match depth % 3 {
                    0 => ui.painter().circle_filled(mid, q, c),
                    1 => ui.painter().circle_stroke(mid, q, Stroke::new(1.2, c)),
                    _ => ui.painter().rect_filled(Rect::from_center_size(mid, Vec2::splat(q * 1.8)), CornerRadius::ZERO, c),
                };
            }
            self.row_done((id, k), y, ui.cursor().top() - y, from);
            n = n.saturating_add(step);
        }
        (self.ids, self.count) = outer_ids;
        self.path.pop();
        self.nth = outer + 1;
    }

    // ------------------------------------------------------------ tables

    fn table(&mut self, ui: &mut Ui, e: &El, s: &Style) {
        let id = self.id();
        let mut rows: Vec<(&El, bool, usize)> = Vec::new();
        fn find<'e>(e: &'e El, head: bool, part: usize, rows: &mut Vec<(&'e El, bool, usize)>) {
            for (i, k) in e.kids.iter().filter_map(Node::el).enumerate() {
                match k.tag.as_str() {
                    "tr" => rows.push((k, head, part)),
                    "thead" => {
                        // pulldown writes the head's cells without a row.
                        if k.kids.iter().filter_map(Node::el).any(|c| c.tag == "th") { rows.push((k, true, i + 1)) } else { find(k, true, i + 1, rows) }
                    }
                    "tbody" | "tfoot" => find(k, false, i + 1, rows),
                    _ => {}
                }
            }
        }
        find(e, false, 0, &mut rows);
        for c in e.kids.iter().filter_map(Node::el).filter(|k| k.tag == "caption") {
            let s = s.within(c, self.t);
            self.flow(ui, &c.kids, &s);
            ui.add_space(4.0);
        }
        // Of each row: the index of a cell, its first column, and how many it covers.
        let mut cells: Vec<Vec<(usize, usize, usize)>> = Vec::with_capacity(rows.len());
        // How many more rows the cell above goes on, for each column.
        let mut down: Vec<usize> = Vec::new();
        let mut cols = 0;
        // Cells over more than one row: the first and last row, and the columns.
        let mut long: Vec<(usize, usize, Range<usize>)> = Vec::new();
        for (n, (r, _, _)) in rows.iter().enumerate() {
            let mut c = 0;
            let mut own = Vec::new();
            let mut new = Vec::new();
            for (i, k) in r.kids.iter().enumerate().filter_map(|(i, k)| k.el().filter(|k| k.tag == "td" || k.tag == "th").map(|k| (i, k))) {
                while down.get(c).is_some_and(|d| *d > 0) {
                    c += 1;
                }
                let span = k.attr("colspan").and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, 100);
                let high = k.attr("rowspan").and_then(|v| v.parse::<usize>().ok()).unwrap_or(1);
                // 0: down to the end of its part.
                let high = if high == 0 { rows[n..].iter().take_while(|r| r.2 == rows[n].2).count() } else { high }.clamp(1, 65_534);
                own.push((i, c, span));
                new.push((c, span, high));
                c += span;
            }
            cols = cols.max(c);
            down.iter_mut().for_each(|d| *d = d.saturating_sub(1));
            for (c, span, high) in new.into_iter().filter(|n| n.2 > 1) {
                if down.len() < c + span {
                    down.resize(c + span, 0);
                }
                down[c..c + span].fill(high - 1);
                long.push((n, n + high - 1, c..c + span));
            }
            cells.push(own);
        }
        if cols == 0 {
            return;
        }
        if cols > 300 {
            // Too wide for a table: show the cells one below the other.
            for (r, _, _) in rows {
                self.flow(ui, &r.kids, s);
            }
            return;
        }
        let pad = vec2(11.0, 6.0);
        let avail = ui.available_width();
        // Narrowest and widest useful width of each column.
        if !self.tables.contains_key(&id) {
            let mut w = vec![(12.0f32, 12.0f32); cols];
            for ((r, _, _), cells) in rows.iter().zip(&cells).take(300) {
                for &(i, c, span) in cells {
                    let Some(k) = r.kids[i].el().filter(|_| c < cols) else { break };
                    let style = s.within(k, self.t);
                    let (min, max) = self.measure(ui, k, &style, avail);
                    let span = span.min(cols - c);
                    for x in &mut w[c..c + span] {
                        x.0 = x.0.max(min / span as f32);
                        x.1 = x.1.max(max / span as f32);
                    }
                }
            }
            self.tables.insert(id, w);
        }
        let w = &self.tables[&id];
        let room = avail - 2.0 * pad.x * cols as f32;
        let (min, max): (f32, f32) = w.iter().fold((0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1));
        let widths: Vec<f32> = if max <= room {
            w.iter().map(|x| x.1.ceil() + 1.0).collect()
        } else if min >= room {
            w.iter().map(|x| x.0.ceil() + 1.0).collect()
        } else {
            let k = (room - min) / (max - min);
            w.iter().map(|x| (x.0 + (x.1 - x.0) * k).floor()).collect()
        };
        let total = widths.iter().sum::<f32>() + 2.0 * pad.x * cols as f32;
        let props = e.has_class("x-props");
        let mut draw = |ui: &mut Ui| {
            // Drawn at the end: the ground of the next row would cover them.
            let mut across: Vec<(egui::Rangef, f32)> = Vec::new();
            let line = Stroke::new(1.0, self.t.border);
            let origin = ui.cursor().min;
            let outer = self.nth;
            self.path.push(outer);
            let left = |c: usize| origin.x + widths[..c].iter().sum::<f32>() + 2.0 * pad.x * c as f32;
            let mut y = origin.y;
            let clip = ui.clip_rect();
            for (n, (row, head, _)) in rows.iter().enumerate() {
                let hkey = (id, n);
                self.place(row, y);
                let known = self.row_heights.get(&hkey).copied();
                let hidden = known.is_some_and(|h| y + h < clip.top() - 100.0 || y > clip.bottom() + 100.0);
                if let (true, Some(h)) = (hidden && self.row_known(hkey, y, &row.kids), known) {
                    // Ids must not depend on what is on screen.
                    self.count += 1000;
                    y += h;
                    continue;
                }
                let base = self.count;
                let from = self.row_begins();
                let bg = ui.painter().add(Shape::Noop);
                let mut h: f32 = 0.0;
                let mut lines = Vec::new();
                let mut parts = Vec::new();
                // One flow for each cell.
                self.path.push(n as u32);
                self.nth = 0;
                for &(i, c, span) in &cells[n] {
                    let Some(k) = row.kids[i].el().filter(|_| c < cols) else { break };
                    let span = span.min(cols - c);
                    let x = left(c);
                    let cw = widths[c..c + span].iter().sum::<f32>() + 2.0 * pad.x * (span as f32 - 1.0);
                    let rect = Rect::from_min_size(pos2(x, y) + pad, vec2(cw, f32::INFINITY));
                    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).id_salt((id, n, i)).layout(egui::Layout::top_down(Align::Min)));
                    child.set_width(cw);
                    let mut style = s.within(k, self.t);
                    if props {
                        style.size *= 0.92;
                        if k.tag == "th" {
                            style.bold = false;
                            style.color = self.t.text_dim;
                        }
                    }
                    let first = self.seen.len();
                    self.cells.push((id, n, c));
                    self.flow(&mut child, &k.kids, &style);
                    self.cells.pop();
                    parts.push((first..self.seen.len(), x, cw + 2.0 * pad.x));
                    h = h.max(child.min_rect().height());
                    lines.push(left(c + span));
                }
                self.path.pop();
                self.count = base + 1000;
                let h = h.max(self.body) + 2.0 * pad.y;
                self.row_done(hkey, y, h, from);
                for (seen, x, w) in parts {
                    let r = Rect::from_min_size(pos2(x, y), vec2(w, h)).intersect(clip);
                    // Of tables in cells, the inner one.
                    self.seen[seen].iter_mut().for_each(|s| s.cell = s.cell.or(Some(r)));
                }
                let r = Rect::from_min_size(pos2(origin.x, y), vec2(total, h));
                let fill = if *head {
                    mix(self.t.editor_bg, self.t.text, 0.09)
                } else if n % 2 == 0 && !props {
                    mix(self.t.editor_bg, self.t.text, 0.035)
                } else {
                    self.t.editor_bg
                };
                ui.painter().set(bg, Shape::rect_filled(r, CornerRadius::ZERO, fill));
                // A cell that goes on below has no line there.
                let mut x = r.left();
                for (_, _, c) in long.iter().filter(|l| l.0 <= n && n <= l.1) {
                    lines.extend([left(c.start.min(cols)), left(c.end.min(cols))]);
                }
                let mut open: Vec<_> = long.iter().filter(|l| l.0 <= n && n < l.1.min(rows.len() - 1)).map(|l| &l.2).collect();
                open.sort_by_key(|c| c.start);
                for c in open {
                    across.push((egui::Rangef::new(x, left(c.start.min(cols)).max(x)), r.bottom()));
                    x = left(c.end.min(cols)).max(x);
                }
                across.push((egui::Rangef::new(x, r.right()), r.bottom()));
                for x in lines.into_iter().filter(|x| *x > r.left() + 1.0 && *x < r.right() - 1.0) {
                    ui.painter().vline(x, r.y_range(), line);
                }
                y += h;
            }
            self.path.pop();
            self.nth = outer + 1;
            for (x, y) in across {
                ui.painter().hline(x, y, line);
            }
            let all = Rect::from_min_max(origin, pos2(origin.x + total, y));
            ui.painter().rect_stroke(all, CornerRadius::ZERO, line, egui::StrokeKind::Inside);
            ui.allocate_rect(all, Sense::hover());
        };
        if total > avail + 1.0 {
            ScrollArea::horizontal().id_salt(id).auto_shrink([false, true]).show(ui, draw);
        } else {
            draw(ui);
        }
    }

    /// Width of a cell's longest word, and of the cell on one line.
    fn measure(&mut self, ui: &Ui, e: &El, s: &Style, avail: f32) -> (f32, f32) {
        if e.kids.iter().any(is_block) {
            return (90.0, 320.0);
        }
        let mut l = Line { space: true, ..Default::default() };
        let waiting = self.waiting;
        for k in &e.kids {
            self.collect(ui, k, s, &mut l, avail);
        }
        self.waiting |= waiting;
        let pictures = l.atoms.iter().map(|(_, a)| match a {
            Atom::Picture { size, .. } => size.x.min(140.0),
            Atom::Math { size, .. } => size.x,
            Atom::Check(..) => 0.0,
        });
        let pictures = pictures.fold(0.0, f32::max);
        let word = l.job.text.split([' ', '\n', '/', '-']).max_by_key(|w| w.chars().count()).unwrap_or("").to_string();
        let f = s.format(self.t).font_id;
        let full = ui.fonts_mut(|x| x.layout_job(l.job)).size().x;
        let word = ui.fonts_mut(|x| x.layout_no_wrap(word, f, Color32::WHITE)).size().x + 4.0;
        (word.min(260.0).max(pictures).min(full), full)
    }
}

/// The number of an item as its list writes it.
fn number(e: &El, n: i64) -> String {
    match e.attr("type") {
        Some(k @ ("i" | "I")) if (1..4000).contains(&n) => {
            let t = roman(n);
            if k == "i" { t.to_lowercase() } else { t }
        }
        Some("a") if (1..=26).contains(&n) => ((b'a' + n as u8 - 1) as char).to_string(),
        Some("A") if (1..=26).contains(&n) => ((b'A' + n as u8 - 1) as char).to_string(),
        _ => n.to_string(),
    }
}

fn roman(mut n: i64) -> String {
    let mut out = String::new();
    for (v, s) in [(1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"), (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while n >= v {
            out.push_str(s);
            n -= v;
        }
    }
    out
}

fn task_line(e: &El) -> Option<usize> {
    e.attr("x-line")?.parse().ok()
}

/// How far the baseline of text is below the middle of its row.
fn baseline(ui: &Ui, s: &Style) -> f32 {
    let g = ui.fonts_mut(|f| f.layout_no_wrap("x".into(), FontId::proportional(s.size), Color32::WHITE));
    let row = &g.rows[0];
    row.glyphs.first().map_or(s.size * 0.38, |x| x.pos.y - row.size.y / 2.0)
}

/// A drawing of the page itself among the text.
fn sign(s: String) -> Node {
    Node::El(El { kids: vec![Node::Text(s)], ..El::new("x-sign") })
}

/// Without the signs drawn as icons, for screen readers.
pub fn plain(s: &str) -> String {
    s.replace(|c| ('\u{e000}'..='\u{f8ff}').contains(&c), "").trim().to_string()
}

/// What stands above an embedded note.
fn embed_name(e: &El) -> String {
    e.attr("src").unwrap_or("").trim_end_matches(".md").replace('#', " › ")
}

fn short(s: &str) -> String {
    s.lines().next().unwrap_or("").chars().take(160).collect()
}

fn code_job(text: &str, lang: Option<&str>, t: &Theme, size: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let font = FontId::monospace(size);
    let plain = TextFormat { font_id: font.clone(), color: t.text, ..Default::default() };
    let syntax = lang.and_then(highlight::by_token).filter(|_| text.len() < 200_000);
    let Some(syntax) = syntax else {
        job.append(text, 0.0, plain);
        return job;
    };
    let rope = ropey::Rope::from_str(text);
    let n = rope.len_lines();
    let (spans, _) = DocHighlight::new(Some(syntax)).spans(&rope, 0, n, Instant::now() + Duration::from_millis(60));
    for (i, line) in rope.lines().enumerate() {
        let line = line.to_string();
        let mut at = 0;
        for sp in spans.get(i).cloned().flatten().iter().flat_map(|s| s.iter()) {
            let (a, b) = (sp.start as usize, (sp.end as usize).min(line.len()));
            if a < at || b <= a || !line.is_char_boundary(a) || !line.is_char_boundary(b) {
                continue;
            }
            if a > at {
                job.append(&line[at..a], 0.0, plain.clone());
            }
            let f = TextFormat { font_id: font.clone(), color: t.syntax[sp.role as usize], italics: t.italic[sp.role as usize], ..Default::default() };
            job.append(&line[a..b], 0.0, f);
            at = b;
        }
        if at < line.len() {
            job.append(&line[at..], 0.0, plain.clone());
        }
    }
    job
}

/// Obsidian's callout types, and those of GitHub and Docusaurus.
fn callout_style(kind: &str, t: &Theme) -> (Color32, &'static str) {
    let c = |r: u8, g: u8, b: u8| {
        let base = Color32::from_rgb(r, g, b);
        if t.pal.dark { mix(base, Color32::WHITE, 0.15) } else { mix(base, Color32::BLACK, 0.15) }
    };
    let (blue, cyan, green, orange) = (c(70, 130, 230), c(0, 170, 190), c(60, 170, 90), c(230, 140, 40));
    let (red, purple, grey) = (c(225, 70, 70), c(150, 100, 230), c(140, 140, 150));
    match kind {
        "abstract" | "summary" | "tldr" => (cyan, icon::CLIPBOARD_TEXT),
        "info" => (blue, icon::INFO),
        "todo" => (blue, icon::CHECK_CIRCLE),
        "tip" | "hint" => (green, icon::LIGHTBULB),
        "important" => (purple, icon::CHAT_CIRCLE_TEXT),
        "success" | "check" | "done" => (green, icon::CHECK_CIRCLE),
        "question" | "help" | "faq" => (orange, icon::QUESTION),
        "warning" | "attention" => (orange, icon::WARNING),
        "caution" => (red, icon::WARNING_OCTAGON),
        "failure" | "fail" | "missing" => (red, icon::X_CIRCLE),
        "danger" | "error" => (red, icon::LIGHTNING),
        "bug" => (red, icon::BUG),
        "example" => (purple, icon::LIST_BULLETS),
        "quote" | "cite" => (grey, icon::QUOTES),
        _ => (blue, icon::NOTE_PENCIL),
    }
}
