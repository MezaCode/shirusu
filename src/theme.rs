//! Colours. Everything is derived from a Material You (matugen) palette,
//! read from a JSON file and reloaded when that file changes.

use eframe::egui::{self, Color32, CornerRadius, Margin, Shadow, Stroke, Vec2};
use serde_json::Value;
use std::path::PathBuf;
use crate::fileio::{Stamp, stamp};

#[derive(Clone, Debug, PartialEq)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub surface_low: Color32,
    pub surface_container: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub primary: Color32,
    pub on_primary: Color32,
    pub secondary: Color32,
    pub tertiary: Color32,
    pub error: Color32,
    pub dark: bool,
}

impl Default for Palette {
    fn default() -> Self {
        // A neutral dark palette used when no matugen colours exist.
        let c = |h: u32| hex_u32(h);
        Palette {
            background: c(0x15171c),
            surface: c(0x15171c),
            surface_low: c(0x1c1f25),
            surface_container: c(0x23262d),
            on_surface: c(0xe2e2e9),
            on_surface_variant: c(0xa9adb8),
            outline: c(0x8d9199),
            outline_variant: c(0x43474e),
            primary: c(0xa8c7fa),
            on_primary: c(0x062e6f),
            secondary: c(0xbec6dc),
            tertiary: c(0xddbce0),
            error: c(0xffb4ab),
            dark: true,
        }
    }
}

impl Palette {
    pub fn light() -> Palette {
        let c = hex_u32;
        Palette {
            background: c(0xfbfbfe),
            surface: c(0xfbfbfe),
            surface_low: c(0xf0f1f6),
            surface_container: c(0xe9ebf1),
            on_surface: c(0x1a1c20),
            on_surface_variant: c(0x44474e),
            outline: c(0x74777f),
            outline_variant: c(0xc4c6d0),
            primary: c(0x3a5f9e),
            on_primary: c(0xffffff),
            secondary: c(0x565f71),
            tertiary: c(0x7a4f80),
            error: c(0xba1a1a),
            dark: false,
        }
    }
}

fn hex_u32(h: u32) -> Color32 {
    Color32::from_rgb((h >> 16) as u8, (h >> 8) as u8, h as u8)
}

fn parse_hex(s: &str) -> Option<Color32> {
    let s = s.trim().trim_start_matches('#');
    let v = u32::from_str_radix(s.get(..6)?, 16).ok()?;
    Some(hex_u32(v))
}

/// Where the palette comes from, in order of preference.
pub fn palette_sources() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Some(cfg) = dirs::config_dir() {
        v.push(cfg.join("shirusu/colors.json"));
    }
    if let Some(cache) = dirs::cache_dir() {
        v.push(cache.join("ryoku/colors.json"));
    }
    if let Some(cfg) = dirs::config_dir() {
        v.push(cfg.join("matugen/generated/shirusu-colors.json"));
    }
    v
}

/// The palette files with the stamps we last saw. All of them are watched,
/// so a palette that appears later is picked up too.
pub struct PaletteWatcher {
    seen: Vec<(PathBuf, Option<Stamp>)>,
}

impl PaletteWatcher {
    fn look() -> PaletteWatcher {
        PaletteWatcher { seen: palette_sources().into_iter().map(|p| { let s = stamp(&p); (p, s) }).collect() }
    }

    fn read(&self) -> Option<Palette> {
        self.seen.iter().filter(|(_, s)| s.is_some()).find_map(|(p, _)| read_palette(p))
    }

    pub fn load() -> (Option<Palette>, PaletteWatcher) {
        let w = Self::look();
        (w.read(), w)
    }

    pub fn watched(&self) -> Vec<(PathBuf, Option<Stamp>)> {
        self.seen.clone()
    }

    /// Returns a new palette if one of the files changed.
    pub fn poll(&mut self) -> Option<Palette> {
        let now = Self::look();
        if now.seen == self.seen {
            return None;
        }
        *self = now;
        self.read()
    }
}

fn read_palette(path: &PathBuf) -> Option<Palette> {
    let text = std::fs::read_to_string(path).ok()?;
    let json: Value = serde_json::from_str(&text).ok()?;
    // Accept {"colors": {...}} wrappers and both camelCase and snake_case keys.
    let obj = json.get("colors").unwrap_or(&json);
    let get = |names: &[&str]| -> Option<Color32> {
        for n in names {
            if let Some(v) = obj.get(*n) {
                let s = v.as_str().or_else(|| v.get("hex").and_then(Value::as_str))
                    .or_else(|| v.get("default").and_then(|d| d.get("hex")).and_then(Value::as_str));
                if let Some(c) = s.and_then(parse_hex) {
                    return Some(c);
                }
            }
        }
        None
    };
    let surface = get(&["surface", "background"])?;
    let on_surface = get(&["onSurface", "on_surface", "foreground"])?;
    let primary = get(&["primary"])?;
    let d = Palette::default();
    let background = get(&["background"]).unwrap_or(surface);
    let dark = luminance(surface) < 0.4;
    Some(Palette {
        background,
        surface,
        surface_low: get(&["surfaceContainerLow", "surface_container_low"]).unwrap_or_else(|| mix(surface, on_surface, 0.04)),
        surface_container: get(&["surfaceContainer", "surface_container"]).unwrap_or_else(|| mix(surface, on_surface, 0.08)),
        on_surface,
        on_surface_variant: get(&["onSurfaceVariant", "on_surface_variant"]).unwrap_or_else(|| mix(on_surface, surface, 0.3)),
        outline: get(&["outline"]).unwrap_or(d.outline),
        outline_variant: get(&["outlineVariant", "outline_variant"]).unwrap_or_else(|| mix(surface, on_surface, 0.2)),
        primary,
        on_primary: get(&["onPrimary", "on_primary"]).unwrap_or(surface),
        secondary: get(&["secondary"]).unwrap_or(primary),
        tertiary: get(&["tertiary"]).unwrap_or(primary),
        error: get(&["error"]).unwrap_or(d.error),
        dark,
    })
}

// ---------------------------------------------------------------- colour maths

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

pub fn luminance(c: Color32) -> f32 {
    (0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32) / 255.0
}

fn to_hsl(c: Color32) -> (f32, f32, f32) {
    let (r, g, b) = (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let h = if max == r {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    (h * 60.0, s, l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> Color32 {
    let h = h.rem_euclid(360.0) / 360.0;
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
        t = t.rem_euclid(1.0);
        let v = if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        };
        (v * 255.0).round().clamp(0.0, 255.0) as u8
    };
    Color32::from_rgb(f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0))
}

fn hue_distance(a: Color32, b: Color32) -> f32 {
    let (ha, sa, _) = to_hsl(a);
    let (hb, sb, _) = to_hsl(b);
    if sa < 0.12 || sb < 0.12 {
        return 0.0;
    }
    let d = (ha - hb).abs() % 360.0;
    d.min(360.0 - d)
}

// ---------------------------------------------------------------- syntax roles

/// What a piece of highlighted text is. The highlighter stores roles, not
/// colours, so a palette change never needs a re-parse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Role {
    Text = 0,
    Comment,
    Keyword,
    Storage,
    Type,
    Function,
    String,
    Number,
    Constant,
    Variable,
    Operator,
    Punctuation,
    Tag,
    Attribute,
    Escape,
    Heading,
    Link,
    Invalid,
    Inserted,
    Deleted,
    Changed,
    Regex,
    Preprocessor,
    Emphasis,
}

pub const ROLE_COUNT: usize = 24;

/// TextMate scope selectors for each role (most specific first is not
/// required: syntect picks the best-scoring match).
pub const ROLE_SCOPES: &[(Role, &str)] = &[
    (Role::Comment, "comment, punctuation.definition.comment"),
    (Role::Keyword, "keyword, keyword.control, keyword.other"),
    (Role::Operator, "keyword.operator"),
    (Role::Storage, "storage, storage.type, storage.modifier"),
    (Role::Type, "entity.name.type, entity.name.class, entity.name.struct, entity.name.enum, entity.other.inherited-class, support.type, support.class, storage.type.primitive"),
    (Role::Function, "entity.name.function, support.function, meta.function-call entity.name, variable.function"),
    (Role::String, "string, punctuation.definition.string"),
    (Role::Regex, "string.regexp"),
    (Role::Escape, "constant.character.escape, constant.character.entity"),
    (Role::Number, "constant.numeric"),
    (Role::Constant, "constant, constant.language, support.constant, variable.other.constant, entity.name.constant"),
    (Role::Variable, "variable.parameter, variable.language, variable.other.member"),
    (Role::Punctuation, "punctuation.separator, punctuation.terminator, punctuation.accessor, punctuation.section"),
    (Role::Tag, "entity.name.tag, meta.tag punctuation.definition.tag"),
    (Role::Attribute, "entity.other.attribute-name, meta.attribute, support.type.property-name, meta.mapping.key string"),
    (Role::Heading, "markup.heading, entity.name.section, markup.heading punctuation.definition.heading"),
    (Role::Link, "markup.underline.link, string.other.link, meta.link"),
    (Role::Emphasis, "markup.bold, markup.italic, markup.quote"),
    (Role::Inserted, "markup.inserted, meta.diff.header.to-file"),
    (Role::Deleted, "markup.deleted, meta.diff.header.from-file"),
    (Role::Changed, "markup.changed, meta.diff.range, meta.diff.header"),
    (Role::Preprocessor, "meta.preprocessor, keyword.control.import, keyword.control.directive, meta.annotation, entity.name.function.decorator, meta.decorator"),
    (Role::Invalid, "invalid, invalid.illegal"),
];

/// Every colour the app draws with, derived once per palette.
#[derive(Clone, Debug)]
pub struct Theme {
    pub pal: Palette,
    pub editor_bg: Color32,
    pub chrome: Color32,
    pub card: Color32,
    pub border: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    pub text: Color32,
    pub text_dim: Color32,
    pub text_faint: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub selection: Color32,
    pub selection_inactive: Color32,
    pub current_line: Color32,
    pub gutter_text: Color32,
    pub gutter_text_active: Color32,
    pub find_match: Color32,
    pub find_match_current: Color32,
    pub word_highlight: Color32,
    pub bracket: Color32,
    pub whitespace: Color32,
    pub error: Color32,
    pub syntax: [Color32; ROLE_COUNT],
    pub italic: [bool; ROLE_COUNT],
}

impl Theme {
    pub fn new(pal: Palette) -> Theme {
        let bg = pal.surface;
        let fg = pal.on_surface;
        let dark = pal.dark;

        // Syntax colours: use the palette's own accents where they are
        // distinct, and fill the gaps with hue rotations of the primary colour
        // at a readable lightness, so everything stays in harmony with the wallpaper.
        let (h0, s0, _) = to_hsl(pal.primary);
        let sat = s0.clamp(0.38, 0.72);
        let light = if dark { 0.74 } else { 0.36 };
        let rot = |deg: f32| from_hsl(h0 + deg, sat, light);
        let readable = |c: Color32| {
            // Pull palette colours towards a readable lightness.
            let (h, s, l) = to_hsl(c);
            let l = if dark { l.max(0.62) } else { l.min(0.45) };
            from_hsl(h, s, l)
        };
        let keyword = readable(pal.primary);
        let function = if hue_distance(pal.secondary, pal.primary) > 25.0 { readable(pal.secondary) } else { rot(45.0) };
        let string = if hue_distance(pal.tertiary, pal.primary) > 25.0 && hue_distance(pal.tertiary, function) > 25.0 {
            readable(pal.tertiary)
        } else {
            rot(-70.0)
        };
        let ty = rot(150.0);
        let number = rot(100.0);
        let tag = rot(-140.0);
        let comment = mix(bg, pal.on_surface_variant, 0.78);
        let punct = mix(bg, fg, 0.62);

        let mut syntax = [fg; ROLE_COUNT];
        let mut italic = [false; ROLE_COUNT];
        let set = |s: &mut [Color32; ROLE_COUNT], r: Role, c: Color32| s[r as usize] = c;
        set(&mut syntax, Role::Comment, comment);
        set(&mut syntax, Role::Keyword, keyword);
        set(&mut syntax, Role::Storage, keyword);
        set(&mut syntax, Role::Operator, mix(fg, keyword, 0.45));
        set(&mut syntax, Role::Type, ty);
        set(&mut syntax, Role::Function, function);
        set(&mut syntax, Role::String, string);
        set(&mut syntax, Role::Regex, mix(string, number, 0.5));
        set(&mut syntax, Role::Escape, number);
        set(&mut syntax, Role::Number, number);
        set(&mut syntax, Role::Constant, number);
        set(&mut syntax, Role::Variable, mix(fg, tag, 0.55));
        set(&mut syntax, Role::Punctuation, punct);
        set(&mut syntax, Role::Tag, tag);
        set(&mut syntax, Role::Attribute, function);
        set(&mut syntax, Role::Heading, keyword);
        set(&mut syntax, Role::Link, ty);
        set(&mut syntax, Role::Emphasis, string);
        set(&mut syntax, Role::Inserted, if dark { from_hsl(130.0, 0.45, 0.68) } else { from_hsl(130.0, 0.55, 0.32) });
        set(&mut syntax, Role::Deleted, pal.error);
        set(&mut syntax, Role::Changed, number);
        set(&mut syntax, Role::Preprocessor, tag);
        set(&mut syntax, Role::Invalid, pal.error);
        italic[Role::Comment as usize] = true;
        italic[Role::Emphasis as usize] = true;

        Theme {
            editor_bg: bg,
            chrome: pal.surface_low,
            card: pal.surface_container,
            border: mix(bg, pal.outline_variant, 0.55),
            hover: mix(pal.surface_low, fg, 0.08),
            pressed: mix(pal.surface_low, fg, 0.13),
            text: fg,
            text_dim: pal.on_surface_variant,
            text_faint: mix(bg, pal.on_surface_variant, if dark { 0.55 } else { 0.66 }),
            accent: pal.primary,
            on_accent: pal.on_primary,
            selection: mix(bg, pal.primary, if dark { 0.30 } else { 0.25 }),
            selection_inactive: mix(bg, fg, 0.12),
            current_line: mix(bg, fg, 0.04),
            gutter_text: mix(bg, pal.on_surface_variant, 0.55),
            gutter_text_active: fg,
            find_match: mix(bg, number, 0.28),
            find_match_current: mix(bg, number, 0.55),
            word_highlight: mix(bg, fg, 0.11),
            bracket: mix(bg, pal.primary, 0.7),
            whitespace: mix(bg, fg, 0.22),
            error: pal.error,
            syntax,
            italic,
            pal,
        }
    }

    /// Apply the palette to egui's own widgets.
    pub fn apply(&self, ctx: &egui::Context) {
        let t = self;
        let mut v = if t.pal.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        let radius = CornerRadius::same(7);
        v.dark_mode = t.pal.dark;
        v.override_text_color = None;
        v.panel_fill = t.chrome;
        v.window_fill = t.card;
        v.extreme_bg_color = t.editor_bg;
        v.text_edit_bg_color = Some(mix(t.card, t.text, 0.04));
        v.faint_bg_color = mix(t.chrome, t.text, 0.03);
        v.window_stroke = Stroke::new(1.0, t.border);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        let shadow = Shadow { offset: [0, 6], blur: 24, spread: 0, color: Color32::from_black_alpha(if t.pal.dark { 110 } else { 40 }) };
        v.window_shadow = shadow;
        v.popup_shadow = shadow;
        v.hyperlink_color = t.accent;
        v.error_fg_color = t.error;
        v.warn_fg_color = t.syntax[Role::Number as usize];
        v.selection.bg_fill = t.selection;
        v.selection.stroke = Stroke::new(1.0, t.text);
        v.text_cursor.stroke = Stroke::new(2.0, t.accent);

        let w = &mut v.widgets;
        for wv in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            wv.corner_radius = radius;
            wv.expansion = 0.0;
            wv.bg_stroke = Stroke::NONE;
        }
        w.noninteractive.bg_fill = t.card;
        w.noninteractive.weak_bg_fill = t.card;
        w.noninteractive.bg_stroke = Stroke::new(1.0, t.border);
        w.noninteractive.fg_stroke = Stroke::new(1.0, t.text_dim);
        w.inactive.bg_fill = mix(t.card, t.text, 0.06);
        w.inactive.weak_bg_fill = Color32::TRANSPARENT;
        w.inactive.fg_stroke = Stroke::new(1.0, t.text);
        w.hovered.bg_fill = mix(t.card, t.text, 0.10);
        w.hovered.weak_bg_fill = t.hover;
        w.hovered.fg_stroke = Stroke::new(1.0, t.text);
        w.active.bg_fill = mix(t.card, t.text, 0.14);
        w.active.weak_bg_fill = t.pressed;
        w.active.fg_stroke = Stroke::new(1.0, t.text);
        w.open.bg_fill = t.hover;
        w.open.weak_bg_fill = t.hover;
        w.open.fg_stroke = Stroke::new(1.0, t.text);

        ctx.set_visuals_of(if t.pal.dark { egui::Theme::Dark } else { egui::Theme::Light }, v);
        ctx.set_theme(if t.pal.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.all_styles_mut(|s| {
            s.spacing.item_spacing = Vec2::new(6.0, 4.0);
            s.spacing.button_padding = Vec2::new(10.0, 5.0);
            s.spacing.menu_margin = Margin::same(6);
            s.spacing.window_margin = Margin::same(14);
            s.spacing.interact_size.y = 26.0;
            s.spacing.menu_width = 220.0;
            s.interaction.tooltip_delay = 0.4;
            use egui::{FontFamily::Proportional, FontId, TextStyle};
            s.text_styles.insert(TextStyle::Body, FontId::new(13.5, Proportional));
            s.text_styles.insert(TextStyle::Button, FontId::new(13.5, Proportional));
            s.text_styles.insert(TextStyle::Small, FontId::new(11.5, Proportional));
            s.text_styles.insert(TextStyle::Heading, FontId::new(17.0, Proportional));
            s.text_styles.insert(TextStyle::Monospace, FontId::new(13.0, egui::FontFamily::Monospace));
        });
    }
}
