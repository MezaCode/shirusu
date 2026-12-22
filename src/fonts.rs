//! System fonts through fontconfig. Characters these fonts lack are looked up
//! among all installed fonts when they first appear (eframe's `system_fonts`).

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn fc_match(pattern: &str) -> Option<(Vec<u8>, u32)> {
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}", pattern]).output().ok()?;
    let s = String::from_utf8(out.stdout).ok()?;
    let mut lines = s.lines();
    let file = lines.next()?.trim().to_string();
    let index = lines.next().and_then(|i| i.trim().parse().ok()).unwrap_or(0);
    let lower = file.to_lowercase();
    if !(lower.ends_with(".ttf") || lower.ends_with(".otf") || lower.ends_with(".ttc")) {
        return None;
    }
    Some((std::fs::read(&file).ok()?, index))
}

fn definitions(styles: bool) -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    let mut add = |name: &str, pattern: &str, family: FontFamily| {
        if let Some((bytes, index)) = fc_match(pattern) {
            let mut data = FontData::from_owned(bytes);
            data.index = index;
            fonts.font_data.insert(name.to_owned(), Arc::new(data));
            fonts.families.entry(family).or_default().insert(0, name.to_owned());
        }
    };
    add("system-mono", "monospace", FontFamily::Monospace);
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
            (MONO_BOLD, "monospace:bold", FontFamily::Monospace),
        ] {
            // The regular fonts follow, for anything the styled one lacks.
            let mut list = fonts.families.get(&base).cloned().unwrap_or_default();
            if let Some((bytes, index)) = fc_match(pattern) {
                let mut data = FontData::from_owned(bytes);
                data.index = index;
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
    ctx.set_fonts(definitions(false));
}

/// Load the bold and italic fonts the reading view needs. False while they
/// are not usable yet: egui switches fonts at the start of a frame.
pub fn ensure_styles(ctx: &egui::Context) -> bool {
    let id = egui::Id::unique("shirusu-font-styles");
    let frame = ctx.cumulative_frame_nr();
    let since = ctx.data_mut(|d| d.get_temp_mut_or_insert_with(id, || Arc::new(AtomicU64::new(u64::MAX))).clone());
    match since.load(Ordering::Relaxed) {
        u64::MAX => {
            ctx.set_fonts(definitions(true));
            crate::mdmedia::install_glyphs(ctx);
            since.store(frame, Ordering::Relaxed);
            ctx.request_repaint();
            false
        }
        f => frame > f,
    }
}
