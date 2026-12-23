//! Pictures for the reading view: image files, SVG, formulas, diagrams and,
//! when the user allows it, images from the web. Everything is decoded on
//! background threads with limits on size, so that a hostile note can neither
//! exhaust memory nor stop the window.

use crate::markdown::{MAX_IMAGE_BYTES, MAX_PIXELS};
use eframe::egui::epaint::text::{FontPriority, GlyphBitmap, GlyphRasterizer, RasterizedGlyph};
use eframe::egui::{self, Color32, ColorImage, FontFamily, TextureHandle, TextureOptions, Vec2, vec2};
use resvg::{tiny_skia, usvg};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, Once, OnceLock};
use std::time::Duration;

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    /// A file, with a number for its state so that changes show up.
    File(PathBuf, u64),
    Web(String),
    Data(String),
    Math { tex: String, display: bool, color: [u8; 3], px: u32 },
    Mermaid { code: String, colors: [[u8; 3]; 5] },
}

struct Frame {
    image: ColorImage,
    delay: Duration,
}

struct Decoded {
    frames: Vec<Frame>,
    /// Size in points; `None`: one point per pixel.
    size: Option<Vec2>,
    /// How far a formula reaches below the line of text.
    depth: f32,
}

#[derive(Clone)]
pub struct Picture {
    frames: Vec<(TextureHandle, Duration)>,
    pub size: Vec2,
    pub depth: f32,
}

impl Picture {
    /// The texture to show now; animations ask for the next frame. `None`
    /// if the pixels were dropped to save memory.
    fn texture(&self, ctx: &egui::Context) -> Option<egui::TextureId> {
        if self.frames.len() < 2 {
            return self.frames.first().map(|f| f.0.id());
        }
        let total: f64 = self.frames.iter().map(|f| f.1.as_secs_f64()).sum();
        let mut t = ctx.input(|i| i.time) % total;
        for (tex, d) in &self.frames {
            let d = d.as_secs_f64();
            if t < d {
                ctx.request_repaint_after(Duration::from_secs_f64((d - t).max(0.02)));
                return Some(tex.id());
            }
            t -= d;
        }
        Some(self.frames[0].0.id())
    }
}

#[derive(Clone)]
pub enum State {
    Loading,
    Failed(String),
    Ready(Picture),
}

struct Item {
    state: State,
    bytes: usize,
    /// The frame it was last on screen.
    used: u64,
    /// Being loaded again after its pixels were dropped.
    again: bool,
}

/// Pixels kept for all pictures together.
const BUDGET: usize = 384 << 20;
/// Pictures on one page beyond this are not loaded.
const MAX_ITEMS: usize = 5000;

/// With the scale of the screen it was drawn for.
type Results = Arc<Mutex<Vec<(Source, f32, Result<Decoded, String>)>>>;

#[derive(Default)]
pub struct Media {
    items: HashMap<Source, Item>,
    /// The last state of each file that could be shown.
    shown: HashMap<PathBuf, Source>,
    results: Results,
    /// Rises whenever something finished loading.
    pub generation: u64,
    /// Pixels for a point, last time.
    scale: f32,
    bytes: usize,
}

/// Drawn anew for another scale. (Not from the web, or it would be fetched again.)
fn is_drawing(src: &Source) -> bool {
    match src {
        Source::Math { .. } | Source::Mermaid { .. } => true,
        Source::File(p, _) => p.extension().is_some_and(|e| e.eq_ignore_ascii_case("svg")),
        Source::Data(d) => d.contains("image/svg"),
        Source::Web(_) => false,
    }
}

impl Media {
    /// Take in what the background threads finished.
    pub fn poll(&mut self, ctx: &egui::Context) {
        let scale = ctx.pixels_per_point();
        if self.scale != scale {
            if self.scale != 0.0 {
                let bytes = &mut self.bytes;
                self.items.retain(|s, i| {
                    let stays = !is_drawing(s);
                    if !stays {
                        *bytes = bytes.saturating_sub(i.bytes);
                    }
                    stays
                });
                self.generation += 1;
            }
            self.scale = scale;
        }
        let done = std::mem::take(&mut *self.results.lock().unwrap());
        let now = ctx.cumulative_frame_nr();
        for (src, at, r) in done {
            if at != scale && is_drawing(&src) {
                continue; // It is being drawn again.
            }
            // No longer wanted?
            let Some(item) = self.items.get(&src) else { continue };
            let again = item.again;
            if !again {
                self.generation += 1;
            }
            let old = if let Source::File(p, _) = &src { self.shown.get(p).filter(|o| **o != src).cloned() } else { None };
            if let (Err(_), Some(_), Source::File(p, state)) = (&r, &old, &src)
                && modified(p) != *state
            {
                // Read while it was being written: it will be read again.
                continue;
            }
            // Only the new one is needed from now on.
            if let Source::File(p, _) = &src {
                let gone: Vec<Source> = self.items.iter().filter(|(s, i)| **s != src && matches!(s, Source::File(q, _) if q == p) && !(old.as_ref() != Some(*s) && matches!(i.state, State::Loading))).map(|(s, _)| s.clone()).collect();
                for s in gone {
                    self.bytes -= self.items.remove(&s).map_or(0, |i| i.bytes);
                }
                self.shown.insert(p.clone(), src.clone());
            }
            let mut bytes = 0;
            let state = match r {
                Err(e) => State::Failed(e),
                Ok(d) => {
                    bytes = d.frames.iter().map(|f| f.image.pixels().len() * 4).sum();
                    self.make_room(bytes, now);
                    if self.bytes + bytes > BUDGET {
                        bytes = 0;
                        State::Failed("too many large pictures on this page".into())
                    } else {
                        let first = d.frames[0].image.resolution();
                        let size = d.size.unwrap_or(vec2(first[0] as f32, first[1] as f32));
                        let opt = TextureOptions { mipmap_mode: Some(egui::TextureFilter::Linear), ..TextureOptions::LINEAR };
                        let frames = d.frames.into_iter().map(|f| (ctx.load_texture("markdown", f.image, opt), f.delay)).collect();
                        State::Ready(Picture { frames, size, depth: d.depth })
                    }
                }
            };
            self.bytes += bytes;
            if let Some(old) = self.items.insert(src, Item { state, bytes, used: now, again: false }) {
                self.bytes = self.bytes.saturating_sub(old.bytes);
            }
        }
    }

    /// Drop the pixels of pictures that are not on screen, oldest first.
    fn make_room(&mut self, extra: usize, now: u64) {
        if self.bytes + extra <= BUDGET {
            return;
        }
        let mut old: Vec<(u64, Source)> =
            self.items.iter().filter(|(_, i)| i.bytes > 0 && i.used + 3 < now).map(|(s, i)| (i.used, s.clone())).collect();
        old.sort_by_key(|o| o.0);
        for (_, s) in old {
            if self.bytes + extra <= BUDGET {
                break;
            }
            if let Some(i) = self.items.get_mut(&s) {
                self.bytes -= std::mem::take(&mut i.bytes);
                if let State::Ready(p) = &mut i.state {
                    p.frames.clear();
                }
            }
        }
    }

    /// Another page is shown: what is still queued is not needed any more.
    pub fn forget_waiting(&mut self) {
        let mine = Arc::as_ptr(&self.results) as usize;
        for pool in [&LOCAL, &WEB] {
            pool.jobs.lock().unwrap().retain(|j| j.owner != mine);
        }
        // What failed gets another chance: the network may be back.
        self.items.retain(|_, i| !matches!(i.state, State::Loading | State::Failed(_)) && !i.again);
        if self.items.len() > MAX_ITEMS / 2 {
            self.items.clear();
            self.shown.clear();
            self.bytes = 0;
        }
    }

    pub fn get(&mut self, ctx: &egui::Context, src: &Source) -> State {
        if let Some(i) = self.items.get(src) {
            return i.state.clone();
        }
        if self.items.len() >= MAX_ITEMS {
            return State::Failed("too many pictures and formulas on this page".into());
        }
        self.items.insert(src.clone(), Item { state: State::Loading, bytes: 0, used: 0, again: false });
        self.start(ctx, src);
        State::Loading
    }

    /// A picture and what to paint for it: while the new state of a file is
    /// loaded, that is the old one.
    pub fn picture(&mut self, ctx: &egui::Context, src: Source, waiting: &mut bool) -> (State, Source) {
        let state = self.get(ctx, &src);
        if !matches!(state, State::Loading) {
            return (state, src);
        }
        *waiting = true;
        if let Source::File(p, _) = &src
            && let Some(old) = self.shown.get(p)
            && let Some(Item { state: State::Ready(p), .. }) = self.items.get(old)
        {
            return (State::Ready(p.clone()), old.clone());
        }
        (state, src)
    }

    /// Draw a picture that is ready, loading it again if it was dropped.
    pub fn paint(&mut self, ui: &egui::Ui, src: &Source, at: egui::Rect) {
        let ctx = ui.ctx();
        let Some(i) = self.items.get_mut(src) else { return };
        i.used = ctx.cumulative_frame_nr();
        let State::Ready(p) = &i.state else { return };
        if let Some(t) = p.texture(ctx) {
            ui.painter().image(t, at, egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)), Color32::WHITE);
        } else if !i.again {
            i.again = true;
            self.start(ctx, src);
        }
    }

    fn start(&self, ctx: &egui::Context, src: &Source) {
        let (results, ctx, src) = (self.results.clone(), ctx.clone(), src.clone());
        let scale = ctx.pixels_per_point();
        let side = ctx.input(|i| i.max_texture_side).min(8192) as u32;
        let owner = Arc::as_ptr(&self.results) as usize;
        let pool = if matches!(src, Source::Web(_)) { &WEB } else { &LOCAL };
        pool.add(Job {
            owner,
            run: Box::new(move || {
                let r = std::panic::catch_unwind(|| load(&src, scale, side)).unwrap_or_else(|_| Err("it could not be read".into()));
                results.lock().unwrap().push((src, scale, r));
                ctx.request_repaint();
            }),
        });
    }
}

struct Job {
    owner: usize,
    run: Box<dyn FnOnce() + Send>,
}

/// A few threads that do the decoding, however many pictures there are.
struct Pool {
    jobs: Mutex<VecDeque<Job>>,
    ready: Condvar,
    threads: usize,
    started: Once,
}

static LOCAL: Pool = Pool::new(3);
static WEB: Pool = Pool::new(6);

impl Pool {
    const fn new(threads: usize) -> Pool {
        Pool { jobs: Mutex::new(VecDeque::new()), ready: Condvar::new(), threads, started: Once::new() }
    }

    fn add(&'static self, job: Job) {
        self.jobs.lock().unwrap().push_back(job);
        self.ready.notify_one();
        self.started.call_once(|| {
            for _ in 0..self.threads {
                // Deep stacks: the SVG and formula code is recursive.
                let _ = std::thread::Builder::new().name("shirusu-picture".into()).stack_size(32 << 20).spawn(|| {
                    loop {
                        let mut q = self.jobs.lock().unwrap();
                        let job = loop {
                            match q.pop_front() {
                                Some(j) => break j,
                                None => q = self.ready.wait(q).unwrap(),
                            }
                        };
                        drop(q);
                        (job.run)();
                    }
                });
            }
        });
    }
}

fn load(src: &Source, scale: f32, side: u32) -> Result<Decoded, String> {
    match src {
        Source::File(p, _) => {
            if !p.is_absolute() {
                return Err("not found".into());
            }
            let (bytes, _) = crate::fileio::read_regular(p, MAX_IMAGE_BYTES).map_err(|e| e.to_string())?;
            decode(&bytes, scale, side)
        }
        Source::Web(url) => decode(&fetch(url)?, scale, side),
        Source::Data(d) => decode(&data_url(d).ok_or("the embedded image is damaged")?, scale, side),
        Source::Math { tex, display, color, px } => math(tex, *display, *color, *px as f32 / 64.0, scale, side),
        Source::Mermaid { code, colors } => mermaid(code, colors, scale, side),
    }
}

/// Download an image. Only called for pages the user allowed to do so.
fn fetch(url: &str) -> Result<Vec<u8>, String> {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    // `ring` needs no C toolchain extras to build. It is only marked deprecated
    // for not having post-quantum key exchange.
    #[allow(deprecated)]
    let agent = AGENT.get_or_init(|| {
        let tls = ureq::tls::TlsConfig::builder()
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(20))).user_agent("shirusu").tls_config(tls).build().into()
    });
    let mut r = agent.get(url).call().map_err(|e| e.to_string())?;
    r.body_mut().with_config().limit(MAX_IMAGE_BYTES).read_to_vec().map_err(|e| e.to_string())
}

fn data_url(s: &str) -> Option<Vec<u8>> {
    let (head, body) = s.strip_prefix("data:")?.split_once(',')?;
    if !head.ends_with(";base64") {
        let body = if body.starts_with('<') { body.to_string() } else { crate::mddom::percent_decode(body) };
        return Some(body.into_bytes());
    }
    let mut out = Vec::with_capacity(body.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for c in body.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            c if c.is_ascii_whitespace() => continue,
            _ => return None,
        };
        acc = acc << 6 | u32::from(v);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}

fn is_svg(b: &[u8]) -> bool {
    let head = String::from_utf8_lossy(&b[..b.len().min(1024)]).to_ascii_lowercase();
    b.starts_with(&[0x1f, 0x8b]) || head.trim_start_matches('\u{feff}').trim_start().starts_with('<') && head.contains("<svg") || head.contains("<!doctype svg")
}

fn decode(bytes: &[u8], scale: f32, side: u32) -> Result<Decoded, String> {
    use image::{AnimationDecoder, ImageDecoder, ImageFormat, ImageReader};
    use std::io::Cursor;
    if is_svg(bytes) {
        return svg(bytes, scale, side);
    }
    let open = || ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|e| e.to_string());
    let format = open()?.format().ok_or("not an image this editor can show")?;
    let (w, h) = open()?.into_dimensions().map_err(|e| e.to_string())?;
    let pixels = u64::from(w) * u64::from(h);
    if pixels == 0 || pixels > MAX_PIXELS {
        return Err(format!("the image is too large to show ({w} × {h})"));
    }
    let plain = |img: image::RgbaImage| ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], &img);
    // Animations are decoded whole, so count what that takes. Past the limit
    // the first frame has to do.
    if w <= side && h <= side {
        let play = |frames: image::Frames<'_>| -> Option<Vec<Frame>> {
            let max = MAX_PIXELS / 2 / pixels;
            let mut v = Vec::new();
            for f in frames {
                if v.len() as u64 >= max.min(600) {
                    return None;
                }
                let f = f.ok()?;
                let delay = Duration::from(f.delay());
                let delay = if delay < Duration::from_millis(20) { Duration::from_millis(100) } else { delay };
                v.push(Frame { image: plain(f.into_buffer()), delay });
            }
            (v.len() > 1).then_some(v)
        };
        let frames = match format {
            ImageFormat::Gif => image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).ok().and_then(|d| play(d.into_frames())),
            ImageFormat::WebP => image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))
                .ok()
                .filter(|d| d.has_animation())
                .and_then(|d| play(d.into_frames())),
            _ => None,
        };
        if let Some(frames) = frames {
            return Ok(Decoded { frames, size: None, depth: 0.0 });
        }
    }
    let mut dec = open()?.into_decoder().map_err(|e| e.to_string())?;
    let turn = dec.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    let mut size = vec2(w as f32, h as f32);
    if w > side || h > side {
        img = img.thumbnail(side, side);
    }
    if let Some(t) = turn {
        img.apply_orientation(t);
        if (img.width() > img.height()) != (w > h) {
            size = vec2(size.y, size.x);
        }
    }
    Ok(Decoded { frames: vec![Frame { image: plain(img.to_rgba8()), delay: Duration::ZERO }], size: Some(size), depth: 0.0 })
}

// ---------------------------------------------------------------- SVG

fn system_fonts() -> &'static usvg::FontdbResolver {
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut db = usvg::fontdb::Database::new();
        db.load_system_fonts();
        for (pattern, set) in [
            ("sans-serif", usvg::fontdb::Database::set_sans_serif_family as fn(&mut usvg::fontdb::Database, String)),
            ("serif", usvg::fontdb::Database::set_serif_family),
            ("monospace", usvg::fontdb::Database::set_monospace_family),
        ] {
            if let Ok(o) = std::process::Command::new("fc-match").args(["-f", "%{family[0]}", pattern]).output() {
                if let Some(name) = String::from_utf8(o.stdout).ok().filter(|n| !n.is_empty()) {
                    set(&mut db, name);
                }
            }
        }
        usvg::FontdbResolver::new(move || db)
    })
}

/// An SVG may not pull in other files or oversized pictures.
fn no_files() -> usvg::ImageHrefResolver<'static> {
    usvg::ImageHrefResolver {
        resolve_data: Box::new(|_, data, _, _| {
            let r = image::ImageReader::new(std::io::Cursor::new(&data[..])).with_guessed_format().ok()?;
            let format = r.format()?;
            let (w, h) = r.into_dimensions().ok()?;
            if u64::from(w) * u64::from(h) > MAX_PIXELS / 4 {
                return None;
            }
            match format {
                image::ImageFormat::Png => Some(usvg::ImageKind::PNG(data)),
                image::ImageFormat::Jpeg => Some(usvg::ImageKind::JPEG(data)),
                image::ImageFormat::WebP => Some(usvg::ImageKind::WEBP(data)),
                image::ImageFormat::Gif => Some(usvg::ImageKind::GIF(data)),
                _ => None,
            }
        }),
        resolve_string: Box::new(|_, _, _| None),
    }
}

/// Drawing an SVG from a stranger can take any amount of time and memory.
fn svg(bytes: &[u8], scale: f32, side: u32) -> Result<Decoded, String> {
    const MAX_SVG: u64 = 8 << 20;
    // Compressed files: unpack here, where the size can be limited.
    let mut unpacked = Vec::new();
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        use std::io::Read;
        flate2::read::GzDecoder::new(bytes).take(MAX_SVG + 1).read_to_end(&mut unpacked).map_err(|e| e.to_string())?;
        &unpacked[..]
    } else {
        bytes
    };
    if bytes.len() as u64 > MAX_SVG || bytes.starts_with(&[0x1f, 0x8b]) {
        return Err("the SVG file is too large".into());
    }
    in_helper("svg", bytes, scale, side)
}

/// `exact`: draw at this size in points instead of the SVG's own.
fn draw_svg(bytes: &[u8], scale: f32, side: u32, exact: Option<Vec2>) -> Result<Drawn, String> {
    let tree = usvg::Tree::from_data(
        bytes,
        &usvg::Options { font_family: "sans-serif".into(), ..Default::default() },
        &usvg::Resolvers { image_href: no_files(), font: system_fonts() },
    ).map_err(|e| e.to_string())?;
    let own = vec2(tree.size().width(), tree.size().height());
    let size = exact.unwrap_or(own);
    // Files are often shown larger than their own size: keep some reserve.
    let extra = if exact.is_some() { 1.0 } else { 2.0 };
    let limit = side.min(4096) as f32;
    let k = (scale * extra * size.x / own.x).min(limit / own.x).min(limit / own.y);
    // At most 8 million pixels.
    let k = k.min((8e6 / (own.x * own.y)).sqrt());
    let (w, h) = ((own.x * k).ceil().max(1.0) as u32, (own.y * k).ceil().max(1.0) as u32);
    let mut pix = tiny_skia::Pixmap::new(w, h).ok_or("the SVG has no size")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut pix.as_mut());
    Ok(Drawn { pixels: [w, h], size, rgba: pix.take() })
}

struct Drawn {
    pixels: [u32; 2],
    /// In points.
    size: Vec2,
    /// Premultiplied.
    rgba: Vec<u8>,
}

impl Drawn {
    fn decoded(self) -> Decoded {
        let image = ColorImage::from_rgba_premultiplied(self.pixels.map(|n| n as usize), &self.rgba);
        Decoded { frames: vec![Frame { image, delay: Duration::ZERO }], size: Some(self.size), depth: 0.0 }
    }

    fn to_bytes(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(16 + self.rgba.len());
        for n in [self.pixels[0], self.pixels[1], self.size.x.to_bits(), self.size.y.to_bits()] {
            v.extend(n.to_le_bytes());
        }
        v.extend(&self.rgba);
        v
    }

    fn from_bytes(b: &[u8]) -> Option<Drawn> {
        let n = |i: usize| Some(u32::from_le_bytes(b.get(i * 4..i * 4 + 4)?.try_into().ok()?));
        let (w, h, size) = (n(0)?, n(1)?, vec2(f32::from_bits(n(2)?), f32::from_bits(n(3)?)));
        let good = w > 0 && h > 0 && w <= 4096 && h <= 4096 && size.is_finite() && size.min_elem() > 0.0;
        let rgba = b.get(16..)?.to_vec();
        (good && rgba.len() == w as usize * h as usize * 4).then_some(Drawn { pixels: [w, h], size, rgba })
    }
}

// ---------------------------------------------------------------- formulas

fn math(tex: &str, display: bool, color: [u8; 3], size: f32, scale: f32, side: u32) -> Result<Decoded, String> {
    if tex.len() > 20_000 {
        return Err("the formula is too long".into());
    }
    let mut depth = 0usize;
    for c in tex.chars() {
        depth = match c {
            '{' => depth + 1,
            '}' => depth.saturating_sub(1),
            _ => depth,
        };
        if depth > 100 {
            return Err("the formula is nested too deeply".into());
        }
    }
    let nodes = ratex_parser::parse(tex.trim()).map_err(|e| e.to_string())?;
    let [r, g, b] = color.map(|c| f32::from(c) / 255.0);
    let options = ratex_layout::LayoutOptions {
        style: if display { ratex_types::math_style::MathStyle::Display } else { ratex_types::math_style::MathStyle::Text },
        color: ratex_types::color::Color::rgb(r, g, b),
        ..Default::default()
    };
    let list = ratex_layout::to_display_list(&ratex_layout::layout(&nodes, &options));
    // A little room, as some glyphs reach past their box.
    let pad = 2.0;
    let o = ratex_svg::SvgOptions { font_size: f64::from(size), padding: pad, stroke_width: f64::from(size) * 0.04, embed_glyphs: true, ..Default::default() };
    let text = ratex_svg::render_to_svg_with_color_syntax(&list, &o, ratex_svg::SvgColorSyntax::Rgb);
    let pts = vec2((list.width * f64::from(size) + 2.0 * pad) as f32, ((list.height + list.depth) * f64::from(size) + 2.0 * pad) as f32);
    if !(pts.x.is_finite() && pts.y.is_finite()) || pts.x > 20_000.0 || pts.y > 20_000.0 {
        return Err("the formula is too large".into());
    }
    let mut d = draw_svg(text.as_bytes(), scale, side, Some(pts))?.decoded();
    d.depth = (list.depth * f64::from(size) + pad) as f32;
    Ok(d)
}

// ---------------------------------------------------------------- helper process

/// The hidden command line option that draws one picture.
pub const DRAW_OPTION: &str = "--draw-picture";

/// Drawing an SVG or laying out a diagram can take forever and use any amount
/// of memory, and cannot be interrupted. So a second, short-lived process with
/// limits does it, which can be stopped without harm to the editor.
fn in_helper(kind: &str, input: &[u8], scale: f32, side: u32) -> Result<Decoded, String> {
    if cfg!(test) {
        return draw(kind, input, scale, side).map(Drawn::decoded);
    }
    let me = crate::format::External {
        name: "drawing it".into(),
        // Still right after the installed file was replaced by an update.
        program: "/proc/self/exe".into(),
        args: vec![DRAW_OPTION.into(), kind.into(), scale.to_string(), side.to_string()],
        cwd: Some("/".into()),
        ok_codes: Vec::new(),
        needs_trust: None,
    };
    let out = crate::format::run_bytes(&me, input, Duration::from_secs(5)).map_err(|e| {
        match e.strip_prefix("drawing it reported a problem: ") {
            Some("") => "it is too complicated".into(),
            Some(m) if m.contains("memory allocation") => "it needs too much memory".into(),
            Some(m) => m.to_string(),
            None => e,
        }
    })?;
    Drawn::from_bytes(&out).map(Drawn::decoded).ok_or_else(|| "it could not be drawn".into())
}

fn draw(kind: &str, input: &[u8], scale: f32, side: u32) -> Result<Drawn, String> {
    if kind == "mermaid" {
        let (code, colors): (String, [[u8; 3]; 5]) = serde_json::from_slice(input).map_err(|e| e.to_string())?;
        draw_svg(draw_mermaid(&code, &colors)?.as_bytes(), scale, side, None)
    } else {
        draw_svg(input, scale, side, None)
    }
}

/// What that process does: the source on standard input, pixels on output.
pub fn draw_picture(args: &[String]) -> i32 {
    use std::io::{Read, Write};
    // If memory runs out after all, this is what should go, not the editor.
    let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
    // SAFETY: plain system calls limiting this process only.
    unsafe {
        let limit = |n: u64| libc::rlimit { rlim_cur: n, rlim_max: n };
        libc::setrlimit(libc::RLIMIT_AS, &limit(768 << 20));
        libc::setrlimit(libc::RLIMIT_CPU, &limit(8));
        libc::setrlimit(libc::RLIMIT_CORE, &limit(0));
        // Running into a limit is expected: no crash reports for that.
        libc::prctl(libc::PR_SET_DUMPABLE, 0);
    }
    let [kind, scale, side] = args else { return 2 };
    let (Ok(scale), Ok(side)) = (scale.parse::<f32>(), side.parse::<u32>()) else { return 2 };
    let kind = kind.clone();
    let mut input = Vec::new();
    let _ = std::io::stdin().take(16 << 20).read_to_end(&mut input);
    let work = move || draw(&kind, &input, scale, side);
    match std::thread::Builder::new().stack_size(64 << 20).spawn(work).map(|t| t.join()) {
        Ok(Ok(Ok(d))) => i32::from(std::io::stdout().write_all(&d.to_bytes()).is_err()),
        Ok(Ok(Err(e))) => {
            eprint!("{e}");
            1
        }
        _ => 1,
    }
}

// ---------------------------------------------------------------- diagrams

fn mermaid(code: &str, colors: &[[u8; 3]; 5], scale: f32, side: u32) -> Result<Decoded, String> {
    if code.len() > 30_000 {
        return Err("the diagram is too long".into());
    }
    let input = serde_json::to_vec(&(code, colors)).map_err(|e| e.to_string())?;
    in_helper("mermaid", &input, scale, side)
}

fn draw_mermaid(code: &str, colors: &[[u8; 3]; 5]) -> Result<String, String> {
    let hex = |c: [u8; 3]| format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]);
    let [bg, card, text, line, accent] = colors.map(hex);
    let mut t = mermaid_rs_renderer::Theme::modern();
    t.font_family = "sans-serif".into();
    for f in [&mut t.primary_color, &mut t.sequence_actor_fill, &mut t.sequence_note_fill, &mut t.secondary_color, &mut t.tertiary_color, &mut t.sequence_activation_fill] {
        *f = card.clone();
    }
    for f in [&mut t.primary_text_color, &mut t.text_color, &mut t.pie_title_text_color, &mut t.pie_legend_text_color, &mut t.git_commit_label_color, &mut t.git_tag_label_color] {
        *f = text.clone();
    }
    for f in [&mut t.primary_border_color, &mut t.sequence_actor_border, &mut t.sequence_note_border, &mut t.sequence_activation_border] {
        *f = accent.clone();
    }
    for f in [&mut t.line_color, &mut t.sequence_actor_line, &mut t.cluster_border, &mut t.git_tag_label_border] {
        *f = line.clone();
    }
    for f in [&mut t.background, &mut t.edge_label_background, &mut t.cluster_background, &mut t.git_commit_label_background, &mut t.git_tag_label_background, &mut t.pie_stroke_color] {
        *f = bg.clone();
    }
    let o = mermaid_rs_renderer::RenderOptions { theme: t, ..Default::default() };
    use mermaid_rs_renderer as m;
    match m::render_strict(code, o.clone()) {
        // The check knows neither `A->>+B` nor `create participant B`, nor that
        // whoever was not declared is added. The parser does.
        Err(m::ParseError::UnknownParticipant { .. }) => {
            let p = m::parse_mermaid(code).map_err(|e| e.to_string())?;
            let l = m::compute_layout(&p.graph, &o.theme, &o.layout);
            Ok(m::render_svg(&l, &o.theme, &o.layout))
        }
        r => r.map_err(|e| e.to_string()),
    }
}

// ---------------------------------------------------------------- glyphs

/// Characters standing for an empty box: U+50000 plus its width in
/// quarter points, at a font size of `BOX_FONT`. They hold the place of
/// pictures inside a line of text.
pub const BOX_FONT: f32 = 8.0;
/// Nothing is assigned there and it is not private use, where icon fonts
/// (Nerd Fonts, SF Symbols) have their signs.
const BOX_BASE: u32 = 0x50000;
const BOX_MAX: u32 = 0xFFF0;

pub fn box_char(width: f32) -> char {
    char::from_u32(BOX_BASE + ((width * 4.0).ceil().max(1.0) as u32).min(BOX_MAX)).unwrap_or(' ')
}

pub fn is_box(c: char) -> bool {
    (BOX_BASE..=BOX_BASE + BOX_MAX).contains(&(c as u32))
}

/// Teach egui the box characters, and emoji in colour.
pub fn install_glyphs(ctx: &egui::Context) {
    let r = GlyphRasterizer::new("shirusu", |r| {
        let c = r.cluster.chars().next()?;
        if is_box(c) {
            let points = (c as u32 - BOX_BASE) as f32 / 4.0;
            let bitmap = GlyphBitmap { image: ColorImage::filled([1, 1], Color32::TRANSPARENT), offset_px: Vec2::ZERO, is_color: false };
            return Some(RasterizedGlyph { bitmap, advance_px: points * r.font_size_px / BOX_FONT });
        }
        if *r.family == FontFamily::Monospace || (c as u32) < 0x203C || r.font_size_px > 200.0 {
            return None;
        }
        // Older symbols that are emoji unless marked as text.
        const EMOJI: &str = "⌚⌛⏩⏪⏫⏬⏰⏳◽◾☔☕♈♉♊♋♌♍♎♏♐♑♒♓♿⚓⚡⚪⚫⚽⚾⛄⛅⛎⛔⛪⛲⛳⛵⛺⛽✅✊✋✨❌❎❓❔❕❗➕➖➗➰➿⬛⬜⭐⭕";
        let wide = (c as u32) >= 0x1F000 || r.cluster.contains('\u{FE0F}') || EMOJI.contains(c);
        if !wide || emojis::get(r.cluster).is_none() {
            return None;
        }
        color_emoji(r.cluster, r.font_size_px)
    })
    .with_priority(FontPriority::Highest);
    ctx.add_glyph_rasterizer(r);
}

fn color_emoji(cluster: &str, px: f32) -> Option<RasterizedGlyph> {
    static FONT: OnceLock<Option<usvg::FontdbResolver>> = OnceLock::new();
    let db = FONT
        .get_or_init(|| {
            let o = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{color}", "emoji"]).output().ok()?;
            let s = String::from_utf8(o.stdout).ok()?;
            let (file, color) = s.split_once('\n')?;
            if color != "True" {
                return None;
            }
            let mut db = usvg::fontdb::Database::new();
            db.load_font_file(file).ok()?;
            let family = db.faces().next()?.families.first()?.0.clone();
            db.set_sans_serif_family(family);
            Some(usvg::FontdbResolver::new(move || db))
        })
        .as_ref()?;
    let side = (px * 1.3).ceil();
    let text = format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{side}' height='{side}'><text x='0' y='{}' font-size='{px}' font-family='sans-serif'>{}</text></svg>",
        px * 1.0,
        crate::mddom::escape(cluster)
    );
    let opt = usvg::Options { font_family: "sans-serif".into(), ..Default::default() };
    let tree = usvg::Tree::from_str(&text, &opt, &usvg::Resolvers { image_href: no_files(), font: db }).ok()?;
    let mut pix = tiny_skia::Pixmap::new(side as u32, side as u32)?;
    resvg::render(&tree, tiny_skia::Transform::identity(), &mut pix.as_mut());
    if pix.data().iter().all(|&b| b == 0) {
        return None;
    }
    let image = ColorImage::from_rgba_premultiplied([side as usize, side as usize], pix.data());
    Some(RasterizedGlyph { bitmap: GlyphBitmap { image, offset_px: vec2(0.0, -px), is_color: true }, advance_px: px * 1.25 })
}

/// Another number for each state of a file. The time alone is not enough: a
/// copy may keep that of the original.
pub fn modified(p: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    use std::os::unix::fs::MetadataExt;
    let mut h = std::hash::DefaultHasher::new();
    std::fs::metadata(p).ok().map(|m| (m.mtime(), m.mtime_nsec(), m.len(), m.ino())).hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_images_are_refused_or_scaled() {
        let d = std::env::temp_dir().join(format!("shirusu-img-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let file = |p: &Path| load(&Source::File(p.to_path_buf(), 0), 1.0, 4096);
        assert!(file(Path::new("/dev/zero")).is_err());
        assert!(file(Path::new("rel.png")).is_err());
        let p = d.join("tall.png");
        image::RgbImage::new(2, 40_000).save(&p).unwrap();
        let t = file(&p).unwrap();
        assert!(t.frames[0].image.resolution()[1] <= 4096 && t.size == Some(vec2(2.0, 40_000.0)));
        std::fs::write(d.join("no.png"), "nope").unwrap();
        assert!(file(&d.join("no.png")).is_err());
        // An SVG cannot read other files, and its size is limited.
        let img = image::RgbImage::from_pixel(4, 4, image::Rgb([255, 0, 0]));
        img.save(d.join("red.png")).unwrap();
        let s = format!("<svg xmlns='http://www.w3.org/2000/svg' width='90000' height='90000'><image width='90000' height='90000' href='{}'/></svg>", d.join("red.png").display());
        let r = decode(s.as_bytes(), 1.0, 4096).unwrap();
        assert!(r.frames[0].image.resolution()[0] <= 4096 && r.frames[0].image.pixels().iter().all(|p| p.a() == 0));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn packed_svg_is_limited() {
        use std::io::Write;
        let pack = |s: &str| {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(s.as_bytes()).unwrap();
            e.finish().unwrap()
        };
        let ok = "<svg xmlns='http://www.w3.org/2000/svg' width='9' height='9'/>";
        assert!(decode(&pack(ok), 1.0, 4096).is_ok());
        assert!(decode(&pack(&format!("{ok}{}", " ".repeat(20 << 20))), 1.0, 4096).is_err());
    }

    #[test]
    fn memory_stays_within_the_budget() {
        let ctx = egui::Context::default();
        let mut m = Media::default();
        let src = |n: u32| Source::Data(format!("data:image/svg+xml,<svg xmlns='http://www.w3.org/2000/svg' width='{}' height='2000'><rect width='9' height='9'/></svg>", 2000 + n));
        let t0 = std::time::Instant::now();
        let mut shown = 0;
        for n in 0..30 {
            m.get(&ctx, &src(n));
            while matches!(m.items[&src(n)].state, State::Loading) && t0.elapsed().as_secs() < 50 {
                let mut out = ctx.run_ui(Default::default(), |ui| {
                    m.poll(ui.ctx());
                    m.paint(ui, &src(n), ui.max_rect());
                });
                out.textures_delta.clear();
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(m.bytes <= BUDGET);
            shown += usize::from(matches!(m.items[&src(n)].state, State::Ready(_)));
            for _ in 0..5 {
                ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
            }
        }
        assert_eq!(shown, 30);
        // The first one was dropped, and comes back when it is drawn.
        let empty = |m: &Media| matches!(&m.items[&src(0)].state, State::Ready(p) if p.frames.is_empty());
        assert!(empty(&m));
        while empty(&m) && t0.elapsed().as_secs() < 55 {
            let mut out = ctx.run_ui(Default::default(), |ui| {
                m.poll(ui.ctx());
                m.paint(ui, &src(0), ui.max_rect());
            });
            out.textures_delta.clear();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!empty(&m) && m.bytes <= BUDGET);
    }

    #[test]
    fn helper_output_is_checked() {
        let d = draw("svg", b"<svg xmlns='http://www.w3.org/2000/svg' width='9' height='5'/>", 1.0, 4096).unwrap();
        let b = d.to_bytes();
        assert_eq!(Drawn::from_bytes(&b).unwrap().size, vec2(9.0, 5.0));
        assert!(Drawn::from_bytes(&b[..b.len() - 1]).is_none() && Drawn::from_bytes(b"").is_none());
        let mut huge = b.clone();
        huge[..8].fill(0xff);
        assert!(Drawn::from_bytes(&huge).is_none());
    }

    #[test]
    fn data_urls() {
        assert_eq!(data_url("data:text/plain;base64,aGk=").unwrap(), b"hi");
        assert_eq!(data_url("data:image/svg+xml,%3Csvg%3E").unwrap(), b"<svg>");
        assert!(data_url("data:;base64,a*").is_none());
    }

    #[test]
    fn formulas_and_diagrams_draw() {
        let ink = |d: &Decoded| d.frames[0].image.pixels().iter().filter(|p| p.a() > 0).count();
        for t in ["E = mc^2", "\\frac{a}{b} + \\sqrt{x_1}", "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}", "\\int_0^\\infty e^{-x^2}\\,dx", "\\text{if } x \\in \\mathbb{R}", "\\begin{aligned} a &= b \\\\ c &= d \\end{aligned}"] {
            let d = math(t, true, [255, 255, 255], 16.0, 1.0, 4096).unwrap_or_else(|e| panic!("{t}: {e}"));
            assert!(ink(&d) > 20, "{t}");
        }
        assert!(math("\\frac{", true, [0; 3], 16.0, 1.0, 4096).is_err());
        assert!(math(&"{".repeat(5000), true, [0; 3], 16.0, 1.0, 4096).is_err());
        let c = [[0; 3], [40; 3], [255; 3], [200; 3], [90, 200, 120]];
        for t in ["graph TD; A[Start]-->B{Choice}; B-->|yes|C[End]", "sequenceDiagram\n  Ann->>Bob: Hello\n  Bob-->>Ann: Hi", "pie title Pets\n  \"Dogs\" : 3\n  \"Cats\" : 2", "gantt\n  title Plan\n  dateFormat YYYY-MM-DD\n  section A\n  Task :a1, 2026-01-01, 30d", "classDiagram\n  Animal <|-- Duck", "stateDiagram-v2\n  [*] --> Still"] {
            let d = mermaid(t, &c, 1.0, 4096).unwrap_or_else(|e| panic!("{t}: {e}"));
            assert!(ink(&d) > 200, "{t}");
        }
    }

    #[test]
    fn emoji_are_in_colour() {
        // Skipped where no colour emoji font is installed.
        if let Some(g) = color_emoji("👩‍💻", 32.0) {
            assert!(g.bitmap.image.pixels().iter().any(|p| p.a() > 200 && (p.r().abs_diff(p.b()) > 40)));
        } else {
            eprintln!("no colour emoji font");
        }
    }
}

#[cfg(test)]
#[path = "regress4_media.rs"]
mod regress4_media;
