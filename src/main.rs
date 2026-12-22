//! Shirusu — a fast, modern text editor in the spirit of Notepad++.

mod app;
mod document;
mod editor;
mod fileio;
mod fonts;
mod format;
mod highlight;
mod markdown;
mod mddom;
mod mdmedia;
mod mdview;
mod ops;
mod search;
mod state;
mod theme;

use std::path::PathBuf;

fn main() -> eframe::Result {
    if std::env::args_os().nth(1).is_some_and(|a| a == mdmedia::DRAW_OPTION) {
        let args: Vec<String> = std::env::args().skip(2).collect();
        std::process::exit(mdmedia::draw_picture(&args));
    }
    let mut new_window = false;
    let mut files: Vec<PathBuf> = Vec::new();
    for arg in std::env::args_os().skip(1) {
        match arg.to_str() {
            Some("--new-window" | "-n") => new_window = true,
            Some("--help" | "-h") => {
                println!("Usage: shirusu [--new-window] [FILE...]");
                return Ok(());
            }
            Some("--version" | "-V") => {
                println!("shirusu {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            _ => {
                let p = PathBuf::from(arg);
                let p = if p.is_relative() { std::env::current_dir().map(|d| d.join(&p)).unwrap_or(p) } else { p };
                files.push(p);
            }
        }
    }

    // Hand files to a window that is already open, and exit.
    if !new_window && state::send_to_running(&files) {
        return Ok(());
    }
    let store = state::Store::open();

    let egl_hint = prefer_single_egl_vendor();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title("Shirusu")
            .with_app_id("shirusu")
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([420.0, 260.0])
            .with_drag_and_drop(true),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = eframe::run_native(
        "shirusu",
        options,
        Box::new(move |cc| {
            fonts::install(&cc.egui_ctx);
            Ok(Box::new(app::App::new(cc, files, store)))
        }),
    );
    if result.is_err() && egl_hint {
        // The single-vendor hint did not work here: start again without it.
        use std::os::unix::process::CommandExt;
        let err = std::process::Command::new(std::env::current_exe().unwrap_or_else(|_| "shirusu".into()))
            .args(args)
            .env_remove("__EGL_VENDOR_LIBRARY_FILENAMES")
            .env("SHIRUSU_NO_EGL_HINT", "1")
            .exec();
        eprintln!("shirusu: could not restart: {err}");
    }
    result
}

/// On machines whose only GPU is NVIDIA, the GL dispatch library also loads
/// Mesa (with its LLVM compiler) just to probe it, which roughly doubles our
/// memory use. Point it straight at the NVIDIA driver instead.
fn prefer_single_egl_vendor() -> bool {
    const NVIDIA: &str = "/usr/share/glvnd/egl_vendor.d/10_nvidia.json";
    if std::env::var_os("__EGL_VENDOR_LIBRARY_FILENAMES").is_some()
        || std::env::var_os("SHIRUSU_NO_EGL_HINT").is_some()
        || !std::path::Path::new(NVIDIA).exists()
        || !std::path::Path::new("/proc/driver/nvidia").exists()
    {
        return false;
    }
    // Every GPU must be driven by nvidia (hybrid laptops render on the other one).
    let Ok(cards) = std::fs::read_dir("/sys/class/drm") else { return false };
    let mut seen = false;
    for c in cards.flatten() {
        let name = c.file_name().to_string_lossy().into_owned();
        if !name.starts_with("card") || name.contains('-') {
            continue;
        }
        let driver = std::fs::read_link(c.path().join("device/driver")).ok();
        let is_nvidia = driver.as_ref().and_then(|d| d.file_name()).is_some_and(|n| n == "nvidia");
        if !is_nvidia {
            return false;
        }
        seen = true;
    }
    if seen {
        // SAFETY: called at startup before any other thread exists.
        unsafe { std::env::set_var("__EGL_VENDOR_LIBRARY_FILENAMES", NVIDIA) };
    }
    seen
}
