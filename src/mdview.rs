//! Draws the tree from `mddom`: the Markdown reading view.
//!
//! Only the blocks on screen are drawn. The height of the others is measured
//! a little at a time, so long documents open at once.

use crate::document::Document;
use crate::fonts;
use crate::highlight::{self, DocHighlight};
use crate::markdown::{NOTE_SCHEME, Resolver};
use crate::mddom::{self, El, Node, heading_level, is_block, percent_decode, text_of};
use crate::mdmedia::{self, BOX_FONT, Media, Source, State};
use crate::theme::{Theme, mix};
use eframe::egui::text::{LayoutJob, TextFormat, TextWrapping};
use eframe::egui::text_selection::LabelSelectionState;
use eframe::egui::{
    self, Align, Color32, CornerRadius, CursorIcon, FontFamily, FontId, Id, Margin, Pos2, Rect, Response, ScrollArea, Sense, Shape, Stroke,
    Ui, UiBuilder, Vec2, Role, WidgetInfo, pos2, vec2,
};
use egui_phosphor::regular as icon;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// A top-level part of the page.
struct Block {
    nodes: Vec<Node>,
    height: f32,
    measured: bool,
    /// Drawn while a picture in it was still loading.
    waiting: bool,
}

#[derive(Default)]
pub struct Preview {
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
    media: Media,
    code: HashMap<u64, LayoutJob>,
    tables: HashMap<Id, Vec<(f32, f32)>>,
    row_heights: HashMap<(Id, usize), f32>,
    /// Folded parts the user opened or closed.
    open: HashMap<Id, bool>,
    /// Documents allowed to load images from the web.
    web_ok: HashSet<u64>,
    /// A task box was clicked: its line in the document and the new state.
    pub ticked: Option<(usize, bool)>,
    /// Set when the user asks for web images on every page.
    pub always_web: Option<bool>,
}

impl Preview {
    /// Scroll to a heading or block once the page is shown.
    pub fn go_to(&mut self, anchor: &str) {
        if !anchor.is_empty() {
            self.goto = Some(anchor.to_string());
        }
    }

    fn build(&mut self, doc: &Document) {
        let new_doc = self.key.map(|k| k.0) != Some(doc.id);
        let mut nodes = mddom::parse(&doc.rope.to_string());
        let mut r = Files { base: doc.path.clone(), resolver: Resolver::new(doc.path.as_deref().and_then(Path::parent)), web: 0, budget: 200 };
        r.resolve(&mut nodes, 0);
        self.web_images = r.web;
        // After a small change keep the known heights, or the page would jump.
        let old = std::mem::take(&mut self.blocks);
        let nodes = group(nodes);
        let same_shape = !new_doc && old.len() == nodes.len();
        let mut old = old.into_iter();
        self.blocks = nodes
            .into_iter()
            .map(|nodes| {
                if let Some(o) = old.next().filter(|_| same_shape) {
                    let measured = o.measured && o.nodes == nodes;
                    return Block { nodes, height: o.height, measured, waiting: o.waiting };
                }
                // A rough guess until it is measured.
                let len = text_of(&nodes).len() as f32;
                Block { nodes, height: 30.0 + len * 0.3, measured: false, waiting: false }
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
        self.code.clear();
        if new_doc {
            self.media.forget_waiting();
            self.offset = 0.0;
            self.shift = 0.0;
        }
    }

    fn find_anchor(&self, a: &str) -> Option<String> {
        let a = percent_decode(a);
        let last = a.rsplit('#').next().unwrap_or(&a).to_string();
        [a.clone(), last.clone(), mddom::slug(&last), a.to_lowercase()].into_iter().find(|k| self.anchors.contains_key(k))
    }

    pub fn show(&mut self, ui: &mut Ui, doc: &Document, theme: &Theme, font_size: f32, web_images: bool) {
        if !fonts::ensure_styles(ui.ctx()) {
            return;
        }
        let key = (doc.id, doc.revision);
        if self.key != Some(key) {
            self.build(doc);
            self.key = Some(key);
        }
        self.media.poll(ui.ctx());
        let web = web_images || self.web_ok.contains(&doc.id);
        if self.web_images > 0 && !web {
            self.web_banner(ui, doc.id, theme);
        }

        let body = (font_size + 2.0).max(12.0);
        // A centred column of readable width, like Obsidian's "readable line length".
        let full = ui.available_width();
        let col = (full - 64.0).clamp(160.0, 800.0);
        let side = ((full - col) / 2.0).max(8.0).round();
        let layout = (col.to_bits(), body.to_bits(), web);
        if self.layout != layout {
            self.layout = layout;
            self.blocks.iter_mut().for_each(|b| b.measured = false);
            self.tables.clear();
            self.row_heights.clear();
        }
        if self.generation != self.media.generation {
            self.generation = self.media.generation;
            self.blocks.iter_mut().filter(|b| b.waiting).for_each(|b| b.measured = false);
            self.tables.clear();
        }

        const TOP: f32 = 24.0;
        let gap = body * 0.75;
        let mut area = ScrollArea::vertical().id_salt(("md-reading", doc.id)).auto_shrink([false, false]);
        let target = self.goto.take().and_then(|g| self.find_anchor(&g));
        if let Some(i) = target.as_ref().and_then(|t| self.anchors.get(t)) {
            let y = TOP + self.blocks[..*i].iter().map(|b| b.height + gap).sum::<f32>();
            area = area.vertical_scroll_offset((y - 8.0).max(0.0));
            self.shift = 0.0;
        } else if self.shift != 0.0 {
            area = area.vertical_scroll_offset((self.offset + self.shift).max(0.0));
            self.shift = 0.0;
        }
        let mut clicked = None;
        let mut ticked = None;
        let blocks = &mut self.blocks;
        let out = area.show_viewport(ui, |ui, view| {
            let origin = ui.max_rect().min;
            let mut r = Render {
                t: theme,
                media: &mut self.media,
                code: &mut self.code,
                tables: &mut self.tables,
                row_heights: &mut self.row_heights,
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
            };
            let deadline = Instant::now() + Duration::from_millis(5);
            let mut y = TOP;
            let mut shift = 0.0;
            let mut left = false;
            for (i, b) in blocks.iter_mut().enumerate() {
                let visible = y + b.height >= view.min.y - 200.0 && y <= view.max.y + 200.0;
                if visible || !b.measured && Instant::now() < deadline {
                    r.waiting = false;
                    r.ids = Id::unique((doc.id, "md", i));
                    r.count = 0;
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
                            shift += h - b.height;
                        }
                        if visible && (h - b.height).abs() > 1.0 {
                            ui.ctx().request_repaint();
                        }
                        b.height = h;
                    }
                    b.measured = true;
                    b.waiting = r.waiting;
                } else if !b.measured {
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
        self.shift = if target.is_some() { 0.0 } else { out.inner };
        if self.shift != 0.0 {
            ui.ctx().request_repaint();
        }
        self.ticked = ticked;
        if let Some(url) = clicked {
            let inside = url.strip_prefix('#').or_else(|| url.strip_prefix(NOTE_SCHEME).and_then(|u| u.strip_prefix('#').or_else(|| u.strip_prefix("%23"))));
            match inside {
                Some("") | Some("top") => self.shift = -self.offset,
                Some(a) => self.goto = Some(a.to_string()),
                None => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
            }
            ui.ctx().request_repaint();
        }
        // Placeholders of pictures are not text.
        ui.ctx().output_mut(|o| {
            for c in &mut o.commands {
                if let egui::OutputCommand::CopyText(t) = c {
                    t.retain(|c| !mdmedia::is_box(c));
                }
            }
        });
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
}

impl Files {
    fn resolve(&mut self, nodes: &mut [Node], depth: usize) {
        for n in nodes {
            let Node::El(e) = n else { continue };
            match e.tag.as_str() {
                "img" => {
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
                            let p = src.strip_prefix("file://").unwrap_or(&src);
                            let p = p.split(['#', '?']).next().unwrap_or(p);
                            let found = self.resolver.find(p).or_else(|| self.resolver.find(&percent_decode(p)));
                            // `/images/x.png` usually means the project's top folder.
                            let found = found.or_else(|| {
                                let rel = p.strip_prefix('/')?;
                                self.base.as_ref()?.ancestors().skip(1).take(8).map(|d| d.join(rel)).find(|p| p.is_file())
                            });
                            match found {
                                Some(p) => {
                                    let p = std::path::absolute(&p).unwrap_or(p);
                                    format!("file:{}:{}", mdmedia::modified(&p), p.display())
                                }
                                None => String::new(),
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
                    let Some(path) = path else { continue };
                    if !crate::markdown::is_note(&path) {
                        continue;
                    }
                    let Ok((bytes, _)) = crate::fileio::read_regular(&path, 2 << 20) else { continue };
                    let mut nodes = mddom::parse(&String::from_utf8_lossy(&bytes));
                    if let Some((_, a)) = target.split_once('#') {
                        match mddom::section(&nodes, a) {
                            Some(s) => nodes = s,
                            None => continue,
                        }
                    }
                    let mut inner = Files { resolver: self.resolver.at(path.parent()), base: Some(path), web: 0, budget: self.budget };
                    inner.resolve(&mut nodes, depth + 1);
                    self.web += inner.web;
                    self.budget = inner.budget;
                    strip_ids(&mut nodes);
                    e.set("x-found", "1");
                    e.kids = nodes;
                }
                _ => self.resolve(&mut e.kids, depth),
            }
        }
    }
}

/// Embedded headings must not catch links meant for the page itself, and
/// embedded task boxes belong to another file.
fn strip_ids(nodes: &mut [Node]) {
    for n in nodes {
        if let Node::El(e) = n {
            e.attrs.retain(|(k, _)| k != "id" && k != "name" && k != "x-line");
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
    links: Vec<(Range<usize>, String)>,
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
                out.push(if mdmedia::is_box(c) { ' ' } else { c });
                self.space = false;
            }
        }
        if !out.is_empty() {
            self.push(&out, f);
        }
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

struct Render<'a> {
    t: &'a Theme,
    media: &'a mut Media,
    code: &'a mut HashMap<u64, LayoutJob>,
    tables: &'a mut HashMap<Id, Vec<(f32, f32)>>,
    row_heights: &'a mut HashMap<(Id, usize), f32>,
    open: &'a mut HashMap<Id, bool>,
    web: bool,
    waiting: bool,
    ids: Id,
    count: usize,
    goto: Option<String>,
    clicked: &'a mut Option<String>,
    ticked: &'a mut Option<(usize, bool)>,
    body: f32,
    gap: f32,
}

impl Render<'_> {
    /// An id that stays the same from frame to frame.
    fn id(&mut self) -> Id {
        self.count += 1;
        self.ids.with(self.count)
    }

    /// Blocks and loose text, one below the other.
    fn flow(&mut self, ui: &mut Ui, nodes: &[Node], s: &Style) {
        let mut first = true;
        let mut i = 0;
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
            if is_block(&nodes[start]) {
                if let Node::El(e) = &nodes[start] {
                    self.block(ui, e, s);
                }
            } else {
                self.line(ui, &nodes[start..i], s);
            }
        }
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
        if self.goto.is_some() && e.attr("id").or(e.attr("name")).is_some_and(here) {
            ui.scroll_to_rect(Rect::from_min_size(pos2(ui.min_rect().left(), y - 8.0), vec2(1.0, 1.0)), Some(Align::TOP));
            self.goto = None;
        }
    }

    fn block(&mut self, ui: &mut Ui, e: &El, outer: &Style) {
        let y = ui.cursor().top();
        self.arrived(ui, e, y);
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
                    back.kids = vec![Node::Text(format!("\u{a0}{}", icon::ARROW_U_UP_LEFT))];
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
        let visible = ui.is_rect_visible(rect);
        if visible {
            LabelSelectionState::label_text_selection(ui, &resp, pos, galley.clone(), s.color, Stroke::NONE);
        }
        // Where each character ended up.
        if !l.atoms.is_empty() || !l.links.is_empty() {
            let mut n = 0;
            let mut spans: Vec<Vec<Rect>> = vec![Vec::new(); l.links.len()];
            // Links in the order of the text, so that one pass is enough.
            l.links.sort_by_key(|(r, _)| r.start);
            let mut k = 0;
            let mut atoms = l.atoms.iter().peekable();
            for row in &galley.rows {
                let at = pos + row.pos.to_vec2();
                for g in &row.glyphs {
                    let x = at.x + g.pos.x;
                    let r = Rect::from_min_max(pos2(x, at.y), pos2(x + g.advance_width, at.y + row.size.y));
                    while l.links.get(k).is_some_and(|(range, _)| range.end <= n) {
                        k += 1;
                    }
                    if l.links.get(k).is_some_and(|(range, _)| range.contains(&n)) {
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
            for ((range, href), rects) in l.links.iter().zip(spans) {
                self.link(ui, href, &rects, || {
                    let t: String = galley.text().chars().skip(range.start).take(range.len()).filter(|c| !mdmedia::is_box(*c)).collect();
                    t.trim().to_string()
                });
            }
        }
    }

    fn link(&mut self, ui: &mut Ui, href: &str, rects: &[Rect], text: impl Fn() -> String) {
        let id = self.id();
        if !rects.iter().any(|r| ui.is_rect_visible(*r)) {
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
        resp.widget_info(|| WidgetInfo::labeled(Role::Link, true, text()));
        if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            for r in rects {
                ui.painter().hline(r.x_range(), r.bottom() - 2.0, Stroke::new(1.0, self.t.accent));
            }
        }
        if resp.clicked() {
            *self.clicked = Some(href.to_string());
        }
        let shown = match href.strip_prefix(NOTE_SCHEME) {
            Some(n) => percent_decode(n),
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
            if resp.clicked() {
                *self.ticked = Some((line, !on));
            }
        }
        let p = ui.painter();
        if on {
            p.rect_filled(r, CornerRadius::same(3), self.t.accent);
            let k = |x: f32, y: f32| r.min + vec2(r.width() * x, r.height() * y);
            p.add(Shape::line(vec![k(0.22, 0.52), k(0.43, 0.72), k(0.78, 0.3)], Stroke::new(2.0, self.t.on_accent)));
        } else {
            p.rect_stroke(r, CornerRadius::same(3), Stroke::new(1.5, if hot { self.t.accent } else { self.t.text_faint }), egui::StrokeKind::Inside);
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
                    self.add_link(src, s, l, |_, s, l, t| l.text(&format!("{glyph} {src}"), s.format(t)));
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
                Some(href) => self.add_link(href, s, l, |r, s, l, _| e.kids.iter().for_each(|k| r.collect(ui, k, s, l, width))),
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

    fn add_link(&mut self, href: &str, s: &Style, l: &mut Line, f: impl FnOnce(&mut Self, &Style, &mut Line, &Theme)) {
        let start = l.chars;
        let mut s = s.clone();
        s.link = Some(l.links.len());
        let t = self.t;
        f(self, &s, l, t);
        if l.chars > start {
            l.links.push((start..l.chars, href.to_string()));
        }
    }

    // ------------------------------------------------------------ pictures

    fn image(&mut self, ui: &Ui, e: &El, s: &Style, l: &mut Line, width: f32) {
        let theme = if self.t.pal.dark { "x-dark" } else { "x-light" };
        let raw = e.attr(theme).or(e.attr("src")).unwrap_or("");
        // GitHub's way to pick a picture by theme.
        if raw.ends_with("#gh-dark-mode-only") && !self.t.pal.dark || raw.ends_with("#gh-light-mode-only") && self.t.pal.dark {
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
            l.push(&format!("{glyph}\u{a0}{what}"), f);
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
        match self.media.get(ui.ctx(), &src) {
            State::Loading => {
                self.waiting = true;
                note(l, icon::IMAGE, if alt.is_empty() { "…".into() } else { alt.to_string() }, self);
            }
            State::Failed(why) => note(l, icon::IMAGE_BROKEN, format!("{} ({why})", if alt.is_empty() { "image" } else { alt }), self),
            State::Ready(p) => {
                let len = |k: &str, of: f32| {
                    let v = e.attr(k).or_else(|| e.style(k))?.trim();
                    let n: f32 = v.trim_end_matches("px").trim_end_matches('%').trim().parse().ok().filter(|n| *n > 0.0)?;
                    Some(if v.ends_with('%') { of * n / 100.0 } else { n })
                };
                let ratio = p.size.y / p.size.x;
                let mut size = match (len("width", width), len("height", p.size.y)) {
                    (Some(w), Some(h)) => vec2(w, h),
                    (Some(w), None) => vec2(w, w * ratio),
                    (None, Some(h)) => vec2(h / ratio, h),
                    _ => p.size,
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
                ui.label(egui::RichText::new(format!("This formula could not be drawn: {}", short(&why))).color(self.t.error).size(self.body * 0.85));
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
                    let k = (ui.available_width() / p.size.x).clamp(0.6, 1.0);
                    p.size *= k;
                    return self.centered(ui, &src, p.size, "Diagram");
                }
                State::Loading => self.waiting = true,
                State::Failed(why) => {
                    self.code_box(ui, text, lang);
                    ui.label(egui::RichText::new(format!("This diagram could not be drawn: {}", short(&why))).color(self.t.error).size(self.body * 0.85));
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
                ui.add(egui::Label::new(job).wrap_mode(egui::TextWrapMode::Extend).selectable(true));
            });
        });
        let rect = r.response.rect;
        let hover = ui.rect_contains_pointer(rect);
        let copied = ui.ctx().data(|d| d.get_temp::<f64>(id)).is_some_and(|at| ui.input(|i| i.time) - at < 1.5);
        let br = Rect::from_min_size(rect.right_top() + vec2(-34.0, 5.0), vec2(28.0, 24.0));
        let resp = ui.interact(br, id.with("copy"), Sense::click());
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Copy code"));
        if hover || copied {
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
        resp.widget_info(|| WidgetInfo::labeled(Role::DisclosureTriangle, true, text_of(nodes).trim()));
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            self.open.insert(id, !open);
            ui.ctx().request_repaint();
        }
    }

    fn details(&mut self, ui: &mut Ui, e: &El, s: &Style) {
        let id = self.id();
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
        self.fold_line(ui, id, open, &title, &head);
        if open {
            ui.add_space(self.gap * 0.6);
            let kids: Vec<Node> = e.kids.iter().enumerate().filter(|(i, _)| Some(*i) != at).map(|(_, k)| k.clone()).collect();
            self.indented(ui, self.body * 1.3, 0.0, |r, ui| r.flow(ui, &kids, s));
        }
    }

    fn callout(&mut self, ui: &mut Ui, e: &El, s: &Style) {
        let kind = e.attr("type").unwrap_or("note");
        let (color, glyph) = callout_style(kind, self.t);
        let id = self.id();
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
        title.insert(0, Node::Text(format!("{glyph}\u{a0}\u{a0}")));
        let open = fold.is_empty() || self.is_open(id, fold == "+");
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
        a.kids = vec![Node::Text(format!("{} {}", icon::FILE_TEXT, src.trim_end_matches(".md").replace('#', " › ")))];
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
        // Text that is in no item is shown between them.
        let loose_text: Vec<El> = e.kids.iter().filter(|k| k.el().is_none() && !k.is_blank()).map(|k| El { kids: vec![k.clone()], ..El::new("p") }).collect();
        let mut loose_text = loose_text.iter();
        let items: Vec<&El> = e.kids.iter().filter(|k| !k.is_blank()).filter_map(|k| k.el().or_else(|| loose_text.next())).collect();
        // Items with paragraphs of their own get more room.
        let loose = items.iter().any(|i| i.kids.iter().any(|k| k.el().is_some_and(|k| k.tag == "p")));
        let numbers = if ordered { n.max(n.saturating_add(items.len() as i64)).to_string().len() } else { 0 };
        let left = self.body * (1.6 + 0.55 * (numbers.max(1) as f32 - 1.0));
        // Bullets change with depth: ● ○ ■.
        let depth = ui.data(|d| d.get_temp::<usize>(Id::unique("md-depth"))).unwrap_or(0);
        let mut first = true;
        for item in items {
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
            if let Some(v) = item.attr("value").and_then(|v| v.parse().ok()) {
                n = v;
            }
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
                let label = match e.attr("type") {
                    Some("a") if (1..=26).contains(&n) => ((b'a' + n as u8 - 1) as char).to_string(),
                    Some("A") if (1..=26).contains(&n) => ((b'A' + n as u8 - 1) as char).to_string(),
                    _ => n.to_string(),
                };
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
            n = n.saturating_add(1);
        }
    }

    // ------------------------------------------------------------ tables

    fn table(&mut self, ui: &mut Ui, e: &El, s: &Style) {
        let id = self.id();
        let mut rows: Vec<(&El, bool)> = Vec::new();
        fn find<'e>(e: &'e El, head: bool, rows: &mut Vec<(&'e El, bool)>) {
            for k in e.kids.iter().filter_map(Node::el) {
                match k.tag.as_str() {
                    "tr" => rows.push((k, head)),
                    "thead" => {
                        // pulldown writes the head's cells without a row.
                        if k.kids.iter().filter_map(Node::el).any(|c| c.tag == "th") { rows.push((k, true)) } else { find(k, true, rows) }
                    }
                    "tbody" | "tfoot" => find(k, false, rows),
                    _ => {}
                }
            }
        }
        find(e, false, &mut rows);
        for c in e.kids.iter().filter_map(Node::el).filter(|k| k.tag == "caption") {
            let s = s.within(c, self.t);
            self.flow(ui, &c.kids, &s);
            ui.add_space(4.0);
        }
        let cells = |r: &'_ El| -> Vec<(usize, usize)> {
            // (index of the cell, columns it covers)
            r.kids
                .iter()
                .enumerate()
                .filter_map(|(i, k)| k.el().filter(|k| k.tag == "td" || k.tag == "th").map(|k| (i, k)))
                .map(|(i, k)| (i, k.attr("colspan").and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, 100)))
                .collect()
        };
        let cols = rows.iter().map(|(r, _)| cells(r).iter().map(|c| c.1).sum::<usize>()).max().unwrap_or(0);
        if cols == 0 {
            return;
        }
        if cols > 300 {
            // Too wide for a table: show the cells one below the other.
            for (r, _) in rows {
                self.flow(ui, &r.kids, s);
            }
            return;
        }
        let pad = vec2(11.0, 6.0);
        let avail = ui.available_width();
        // Narrowest and widest useful width of each column.
        if !self.tables.contains_key(&id) {
            let mut w = vec![(12.0f32, 12.0f32); cols];
            for (r, _) in rows.iter().take(300) {
                let mut c = 0;
                for (i, span) in cells(r) {
                    let Some(k) = r.kids[i].el().filter(|_| c < cols) else { break };
                    let style = s.within(k, self.t);
                    let (min, max) = self.measure(ui, k, &style, avail);
                    let span = span.min(cols - c);
                    for x in &mut w[c..c + span] {
                        x.0 = x.0.max(min / span as f32);
                        x.1 = x.1.max(max / span as f32);
                    }
                    c += span;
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
            let line = Stroke::new(1.0, self.t.border);
            let origin = ui.cursor().min;
            let mut y = origin.y;
            let clip = ui.clip_rect();
            for (n, (row, head)) in rows.iter().enumerate() {
                let hkey = (id, n);
                let known = self.row_heights.get(&hkey).copied();
                let hidden = known.is_some_and(|h| y + h < clip.top() - 100.0 || y > clip.bottom() + 100.0);
                if let (true, Some(h)) = (hidden, known) {
                    // Ids must not depend on what is on screen.
                    self.count += 1000;
                    y += h;
                    continue;
                }
                let base = self.count;
                let bg = ui.painter().add(Shape::Noop);
                let mut x = origin.x;
                let mut c = 0;
                let mut h: f32 = 0.0;
                let mut lines = Vec::new();
                for (i, span) in cells(row) {
                    let Some(k) = row.kids[i].el().filter(|_| c < cols) else { break };
                    let span = span.min(cols - c);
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
                    self.flow(&mut child, &k.kids, &style);
                    h = h.max(child.min_rect().height());
                    x += cw + 2.0 * pad.x;
                    c += span;
                    lines.push(x);
                }
                self.count = base + 1000;
                let h = h.max(self.body) + 2.0 * pad.y;
                self.row_heights.insert(hkey, h);
                let r = Rect::from_min_size(pos2(origin.x, y), vec2(total, h));
                let fill = if *head {
                    mix(self.t.editor_bg, self.t.text, 0.09)
                } else if n % 2 == 0 && !props {
                    mix(self.t.editor_bg, self.t.text, 0.035)
                } else {
                    self.t.editor_bg
                };
                ui.painter().set(bg, Shape::rect_filled(r, CornerRadius::ZERO, fill));
                ui.painter().hline(r.x_range(), r.bottom(), line);
                lines.pop();
                for x in lines {
                    ui.painter().vline(x, r.y_range(), line);
                }
                y += h;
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

fn task_line(e: &El) -> Option<usize> {
    e.attr("x-line")?.parse().ok()
}

/// How far the baseline of text is below the middle of its row.
fn baseline(ui: &Ui, s: &Style) -> f32 {
    let g = ui.fonts_mut(|f| f.layout_no_wrap("x".into(), FontId::proportional(s.size), Color32::WHITE));
    let row = &g.rows[0];
    row.glyphs.first().map_or(s.size * 0.38, |x| x.pos.y - row.size.y / 2.0)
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
