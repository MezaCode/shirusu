//! System fonts through fontconfig. Characters these fonts lack are looked up
//! among all installed fonts when they first appear (eframe's `system_fonts`).

use eframe::egui::epaint::text::VariationCoords;
use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use skrifa::MetadataProvider;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// The font fontconfig picks for a pattern, if egui can use it.
fn system_font(pattern: &str) -> Option<FontData> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", pattern]).output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let mut lines = s.lines();
    let file = lines.next()?.trim().to_string();
    let index = lines.next().and_then(|i| i.trim().parse().ok()).unwrap_or(0);
    let lower = file.to_lowercase();
    if !(lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".ttc")) {
        return None;
    }
    let mut bytes = std::fs::read(&file).ok()?;
    if pattern.starts_with("sans-serif") {
        hide_private(&mut bytes, index & 0xFFFF);
    }
    font_data(bytes, index, pattern.contains(":bold"))
}

/// `None` for a file that is no usable font: egui would panic on it. The upper
/// half of fontconfig's index is a style of a variable font, such as its Bold.
pub fn font_data(bytes: Vec<u8>, index: u32, bold: bool) -> Option<FontData> {
    let (face, style) = (index & 0xFFFF, (index >> 16) as usize & 0x7FFF);
    let mut coords = VariationCoords::default();
    {
        let font = skrifa::FontRef::from_index(&bytes, face).ok()?;
        let axes = font.axes();
        if let Some(named) = style.checked_sub(1).and_then(|i| font.named_instances().get(i)) {
            for (axis, value) in axes.iter().zip(named.user_coords()) {
                coords.push(axis.tag(), value);
            }
        } else if bold && let Some(w) = axes.iter().find(|a| a.tag() == skrifa::Tag::new(b"wght")) {
            coords.push(w.tag(), 700.0_f32.clamp(w.min_value(), w.max_value()));
        }
    }
    let mut data = FontData::from_owned(bytes);
    data.index = face;
    data.tweak.coords = coords;
    Some(data)
}

/// Take the private characters our icons use out of a font's character table.
/// Many fonts have something there (Adwaita Sans: letters), and would win: the
/// icons cannot come first, as the first font sets the height of the lines.
fn hide_private(b: &mut [u8], face: u32) {
    const ICONS: std::ops::RangeInclusive<u32> = 0xE000..=0xEFFF;
    fn u16_at(b: &[u8], at: usize) -> Option<usize> {
        Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize)
    }
    fn u32_at(b: &[u8], at: usize) -> Option<usize> {
        Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
    }
    fn put(b: &mut [u8], at: usize, v: &[u8]) -> Option<()> {
        b.get_mut(at..at + v.len())?.copy_from_slice(v);
        Some(())
    }
    // `None`: a broken table. `font_data` decides about the font as a whole.
    let mut run = || -> Option<()> {
        let font = if b.starts_with(b"ttcf") { u32_at(b, 12 + 4 * face as usize)? } else { 0 };
        let tables = (0..u16_at(b, font + 4)?).map(|i| font + 12 + 16 * i);
        let entry = tables.into_iter().find(|&t| b.get(t..t + 4) == Some(b"cmap"))?;
        let cmap = u32_at(b, entry + 8)?;
        for i in 0..u16_at(b, cmap + 2)? {
            let sub = cmap + u32_at(b, cmap + 8 + 8 * i)?;
            // A range is cut down to its last character, which gets glyph 0:
            // "missing". So the ranges stay in order.
            match u16_at(b, sub)? {
                4 => {
                    let n = u16_at(b, sub + 6)? / 2;
                    let (ends, starts) = (sub + 14, sub + 16 + 2 * n);
                    for k in (0..n).map(|k| 2 * k) {
                        let (start, end) = (u16_at(b, starts + k)?, u16_at(b, ends + k)?);
                        if start <= end && ICONS.contains(&(start as u32)) && ICONS.contains(&(end as u32)) {
                            put(b, starts + k, &(end as u16).to_be_bytes())?;
                            put(b, starts + 2 * n + k, &(end as u16).wrapping_neg().to_be_bytes())?;
                            put(b, starts + 4 * n + k, &[0, 0])?;
                        }
                    }
                }
                12 => {
                    for g in (0..u32_at(b, sub + 12)?).map(|g| sub + 16 + 12 * g) {
                        let (start, end) = (u32_at(b, g)?, u32_at(b, g + 4)?);
                        if start <= end && ICONS.contains(&(start as u32)) && ICONS.contains(&(end as u32)) {
                            put(b, g, &(end as u32).to_be_bytes())?;
                            put(b, g + 8, &[0; 4])?;
                        }
                    }
                }
                _ => {}
            }
        }
        Some(())
    };
    let _ = run();
}

/// The family to use for the text, if it is installed: fontconfig would give
/// any other font in its place.
fn mono(family: &str) -> String {
    let plain: String = family.chars().flat_map(|c| if "\\-:,=".contains(c) { vec!['\\', c] } else { vec![c] }).collect();
    let there = !family.is_empty()
        && std::process::Command::new("fc-match").args(["-f", "%{family}", &plain]).output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).split(',').any(|f| f == family));
    if there { plain } else { "monospace".into() }
}

/// Fonts whose characters all have the same width.
pub fn fixed_width() -> Vec<String> {
    let Ok(out) = std::process::Command::new("fc-list").args(["-f", "%{family[0]}\t%{spacing}\t%{file}\n"]).output() else { return Vec::new() };
    let mut all: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| {
            let mut p = l.split('\t');
            let (name, spacing, file) = (p.next()?, p.next()?, p.next()?.to_lowercase());
            let usable = [".ttf", ".otf", ".ttc"].iter().any(|e| file.ends_with(e)) && !["Emoji", "Symbols", "Icon"].iter().any(|w| name.contains(w));
            (usable && matches!(spacing, "90" | "100")).then(|| name.to_string())
        })
        .collect();
    all.sort_by_key(|n| n.to_lowercase());
    all.dedup();
    all
}

fn family_id() -> egui::Id {
    egui::Id::unique("shirusu-font-family")
}
fn styles_id() -> egui::Id {
    egui::Id::unique("shirusu-font-styles")
}

/// Show the text in this font. Costs nothing if it is the one in use.
pub fn use_family(ctx: &egui::Context, family: &str) {
    if ctx.data_mut(|d| d.get_temp_mut_or_default::<String>(family_id()) == family) {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(family_id(), family.to_string()));
    let styles = ctx.data(|d| d.get_temp::<Arc<AtomicU64>>(styles_id())).is_some_and(|s| s.load(Ordering::Relaxed) != u64::MAX);
    ctx.set_fonts(definitions(styles, family));
    if styles {
        crate::mdmedia::install_glyphs(ctx);
    }
    ctx.request_repaint();
}

fn definitions(styles: bool, family: &str) -> FontDefinitions {
    let mono = mono(family);
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let mut add = |name: &str, pattern: &str, family: FontFamily| {
        if let Some(data) = system_font(pattern) {
            fonts.font_data.insert(name.to_owned(), Arc::new(data));
            fonts.families.entry(family).or_default().insert(0, name.to_owned());
        }
    };
    add("system-mono", &mono, FontFamily::Monospace);
    add("system-sans", "sans-serif", FontFamily::Proportional);
    // Icons must stay available in both families.
    if let Some(list) = fonts.families.get_mut(&FontFamily::Monospace) {
        if !list.iter().any(|n| n == "phosphor") {
            list.push("phosphor".into());
        }
    }
    if styles {
        for (name, pattern, base) in [
            (BOLD, "sans-serif:bold", FontFamily::Proportional),
            (ITALIC, "sans-serif:italic", FontFamily::Proportional),
            (BOLD_ITALIC, "sans-serif:bold:italic", FontFamily::Proportional),
            (MONO_BOLD, &format!("{mono}:bold"), FontFamily::Monospace),
        ] {
            // The regular fonts follow, for anything the styled one lacks.
            let mut list = fonts.families.get(&base).cloned().unwrap_or_default();
            if let Some(data) = system_font(pattern) {
                fonts.font_data.insert(name.to_owned(), Arc::new(data));
                list.insert(0, name.to_owned());
            }
            fonts.families.insert(FontFamily::Name(name.into()), list);
        }
    }
    fonts
}

pub const BOLD: &str = "shirusu-bold";
pub const ITALIC: &str = "shirusu-italic";
pub const BOLD_ITALIC: &str = "shirusu-bold-italic";
pub const MONO_BOLD: &str = "shirusu-mono-bold";

pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions(false, ""));
}

/// Load the bold and italic fonts the reading view needs. False while they
/// are not usable yet: egui switches fonts at the start of a frame.
pub fn ensure_styles(ctx: &egui::Context) -> bool {
    let id = styles_id();
    let frame = ctx.cumulative_frame_nr();
    let since = ctx.data_mut(|d| d.get_temp_mut_or_insert_with(id, || Arc::new(AtomicU64::new(u64::MAX))).clone());
    match since.load(Ordering::Relaxed) {
        u64::MAX => {
            let family = ctx.data(|d| d.get_temp::<String>(family_id())).unwrap_or_default();
            ctx.set_fonts(definitions(true, &family));
            crate::mdmedia::install_glyphs(ctx);
            since.store(frame, Ordering::Relaxed);
            ctx.request_repaint();
            false
        }
        f => frame > f,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(bytes: &[u8], face: u32, c: char) -> bool {
        skrifa::FontRef::from_index(bytes, face).unwrap().charmap().map(c).is_some()
    }

    #[test]
    fn icons_are_not_taken_from_text_fonts() {
        // The icon font itself, as a font with something in those places.
        let mut b = egui_phosphor::Variant::Regular.font_bytes().to_vec();
        let icons: Vec<char> = [egui_phosphor::regular::X, egui_phosphor::regular::FILE_PLUS, egui_phosphor::regular::WARNING].iter().map(|s| s.chars().next().unwrap()).collect();
        assert!(icons.iter().all(|c| has(&b, 0, *c)));
        hide_private(&mut b, 0);
        assert!(!icons.iter().any(|c| has(&b, 0, *c)));
        assert!(('a'..='z').all(|c| has(&b, 0, c)));
        assert!(font_data(b, 0, false).is_some());
        // Our icons are all in the range that is hidden.
        let all = egui_phosphor::Variant::Regular.font_bytes();
        let map = skrifa::FontRef::from_index(all, 0).unwrap().charmap();
        assert!(map.mappings().all(|(c, _)| c < 0x7F || (0xE000..=0xEFFF).contains(&c)));
        // Broken files are left alone.
        for n in [0, 3, 11, 40, 200, 5000] {
            hide_private(&mut all[..n].to_vec(), 0);
            hide_private(&mut [&b"ttcf"[..], &vec![0xFF; n]].concat(), 7);
        }
    }

    /// Every font installed here keeps all its other characters.
    #[test]
    #[ignore = "reads all installed fonts"]
    fn installed_fonts_stay_whole() {
        let out = std::process::Command::new("fc-list").args(["-f", "%{file}\n%{index}\n"]).output().unwrap();
        let s = String::from_utf8_lossy(&out.stdout).into_owned();
        let lines: Vec<&str> = s.lines().collect();
        let mut seen = std::collections::HashSet::new();
        let mut n = (0, 0);
        for l in lines.chunks_exact(2) {
            let (file, index) = (l[0], l[1].parse::<u32>().unwrap_or(0));
            if !seen.insert((file, index & 0xFFFF)) || ![".ttf", ".otf", ".ttc"].iter().any(|e| file.to_lowercase().ends_with(e)) {
                continue;
            }
            let Ok(before) = std::fs::read(file) else { continue };
            let face = index & 0xFFFF;
            let Ok(font) = skrifa::FontRef::from_index(&before, face) else { continue };
            let old: Vec<_> = font.charmap().mappings().filter(|(c, g)| !(0xE000..=0xEFFF).contains(c) && g.to_u32() != 0).collect();
            let mut after = before.clone();
            hide_private(&mut after, face);
            let map = skrifa::FontRef::from_index(&after, face).unwrap().charmap();
            for (c, g) in &old {
                assert_eq!(map.map(*c), Some(*g), "{file} U+{c:04X}");
            }
            let left = (0xE000..=0xEFFFu32).filter(|c| map.map(*c).is_some()).count();
            n = (n.0 + 1, n.1 + (left > 0) as usize);
            if left > 0 {
                eprintln!("{left} left in {file}");
            }
            assert!(font_data(after, index, true).is_some());
        }
        eprintln!("{} fonts, {} with something left", n.0, n.1);
    }
}
