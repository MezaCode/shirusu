//! The settings window, fonts, colours, shortcuts, small windows, the keyboard.
use super::regress2::{C, H, N, file, open};
use super::ui_tests::press;
use super::*;
use egui_kittest::kittest::{NodeT, Queryable};

fn open60(files: Vec<PathBuf>, w: f32, h: f32) -> H {
    drop(open(vec![]));
    let mut h = egui_kittest::Harness::builder().with_size(vec2(w, h)).with_step_dt(1.0 / 60.0).with_max_steps(400).allow_missing_glyphs().build_eframe(move |cc| {
        crate::fonts::install(&cc.egui_ctx);
        App::new(cc, files, state::Store::open())
    });
    h.run_steps(8);
    h
}
fn shot(h: &mut H, name: &str) {
    if let Some(d) = std::env::var_os("SHOTS") {
        h.run_steps(3);
        h.render().unwrap().save(PathBuf::from(d).join(format!("{name}.png"))).unwrap();
    }
}
fn click(h: &mut H, label: &str) {
    let r = h.query_all_by_label(label).last().unwrap_or_else(|| panic!("no {label}")).rect();
    h.event(egui::Event::PointerMoved(r.center()));
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton { pos: r.center(), button: egui::PointerButton::Primary, pressed, modifiers: N });
        h.run_steps(2);
    }
    h.run_steps(4);
}

#[test]
fn feat_shortcut_names() {
    for c in Cmd::ALL {
        for k in c.usual_shortcuts() {
            assert_eq!(settings_ui::parse_keys(&settings_ui::keys_text(k)).as_ref(), Some(k), "{c:?}");
        }
    }
    for bad in ["", "Ctrl", "Ctrl+", "Hyper+A", "Ctrl+Nokey", "+"] {
        assert!(settings_ui::parse_keys(bad).is_none(), "{bad}");
    }
    // No two commands share keys.
    let mut all: Vec<String> = Cmd::ALL.iter().flat_map(|c| c.usual_shortcuts()).map(settings_ui::keys_text).collect();
    let n = all.len();
    all.sort();
    all.dedup();
    assert_eq!(all.len(), n);
}

#[test]
fn feat_settings_window() {
    let mut h = open60(vec![file("fsw", "a.rs", "fn main() {\n    let x = 1;\n}\n")], 1000.0, 700.0);
    press(&mut h, C, Key::Comma);
    h.run_steps(8);
    shot(&mut h, "settings-looks");
    let dark = h.state().theme.editor_bg;
    click(&mut h, "Light");
    assert_ne!(h.state().theme.editor_bg, dark);
    assert!(!h.state().theme.pal.dark);
    shot(&mut h, "settings-light");
    let size = h.state().settings.editor.font_size;
    click(&mut h, "Size of the text: Larger");
    assert_eq!(h.state().settings.editor.font_size, size + 1.0);
    click(&mut h, "Size of menus and buttons: Larger");
    h.run_steps(5);
    assert!((h.ctx.zoom_factor() - 1.1).abs() < 0.01, "{}", h.ctx.zoom_factor());
    click(&mut h, "Size of menus and buttons: Smaller");
    h.run_steps(5);
    click(&mut h, "Editing");
    shot(&mut h, "settings-editing");
    click(&mut h, "Files");
    click(&mut h, "Shortcuts");
    shot(&mut h, "settings-shortcuts");
    // It is in the file, and typing did not reach the text.
    let saved = std::fs::read_to_string(&h.state().settings_path).unwrap();
    assert!(saved.contains(r#""colors": "light""#), "{saved}");
    press(&mut h, N, Key::Escape);
    h.run_steps(3);
    assert!(h.state().settings_win.is_none() && !h.state().doc().is_dirty());
    shot(&mut h, "light");
}

#[test]
fn feat_own_shortcuts() {
    const A: Modifiers = Modifiers::ALT;
    let mut h = open60(vec![file("fos", "a.txt", "one\ntwo\n")], 1000.0, 700.0);
    let wrap = |h: &H| h.state().settings.editor.word_wrap;
    h.state_mut().open_settings();
    h.run_steps(5);
    click(&mut h, "Shortcuts");
    let id = egui::Id::unique("shortcut-filter");
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(2);
    h.event(egui::Event::Text("word wrap".into()));
    h.run_steps(4);
    click(&mut h, "Keys for Word Wrap: Alt+Z");
    // A letter alone cannot be used, and keys of others only when asked.
    press(&mut h, N, Key::K);
    assert!(h.query_by_label_contains("needed for typing").is_some());
    click(&mut h, "Keys for Word Wrap: Alt+Z");
    press(&mut h, C, Key::D);
    h.run_steps(3);
    assert!(h.query_by_label_contains("belongs to").is_some());
    shot(&mut h, "settings-taken");
    click(&mut h, "Use it here instead");
    assert_eq!(Cmd::WordWrap.shortcuts(), [KeyboardShortcut::new(C, Key::D)]);
    assert!(Cmd::Duplicate.shortcuts().is_empty());
    press(&mut h, N, Key::Escape);
    h.run_steps(3);
    let before = wrap(&h);
    press(&mut h, C, Key::D);
    assert!(wrap(&h) != before && h.state().doc().rope.to_string() == "one\ntwo\n");
    press(&mut h, A, Key::Z);
    assert!(wrap(&h) != before);
    // From the file, with things in it that make no sense.
    let p = h.state().settings_path.clone();
    std::fs::write(&p, r#"{"shortcuts": {"WordWrap": ["Alt+W", "nonsense"], "Nothing": ["Ctrl+Q"]}, "font": "No Such Font", "colors": "purple"}"#).unwrap();
    h.state_mut().reload_settings();
    h.run_steps(3);
    let before = wrap(&h);
    press(&mut h, A, Key::W);
    assert!(wrap(&h) != before);
    press(&mut h, C, Key::D);
    assert_eq!(h.state().doc().rope.to_string(), "one\none\ntwo\n");
}

#[test]
fn feat_fonts() {
    let all = crate::fonts::fixed_width();
    assert!(!all.is_empty());
    let mut h = open60(vec![file("ffo", "a.md", "# Hi\n\n`code` **`bold`**\n")], 800.0, 600.0);
    let width = |h: &H| h.ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(40.0), 'm'));
    let usual = width(&h);
    let mut seen = std::collections::BTreeSet::new();
    for (i, f) in all.iter().enumerate() {
        h.state_mut().settings.font = f.clone();
        if i == all.len() / 2 {
            press(&mut h, C, Key::E);
        }
        h.run_steps(3);
        seen.insert((width(&h) * 100.0) as i32);
    }
    assert!(all.len() < 4 || seen.len() > 1, "{all:?} {seen:?}");
    h.state_mut().settings.font = "No Such Font".into();
    h.run_steps(3);
    assert_eq!(width(&h), usual);
}

/// Tiling window managers make windows of any size.
#[test]
fn feat_small_windows() {
    let f = [file("fsm", "a.md", "# Title\n\nSome text that is long enough to be cut off or wrapped in a small window.\n"), file("fsm", "b.rs", "fn main() {}\n")];
    let mut bad = Vec::new();
    for (w, hh) in [(420.0, 300.0), (300.0, 260.0), (220.0, 400.0)] {
        let mut h = open60(f.to_vec(), w, hh);
        let mut look = |h: &mut H, name: &str| {
            h.run_steps(4);
            shot(h, &format!("small-{w}-{name}"));
            for n in h.query_all(egui_kittest::kittest::By::new().predicate(|n| matches!(n.role(), egui::accesskit::Role::Button | egui::accesskit::Role::TextInput | egui::accesskit::Role::CheckBox))) {
                let r = n.rect();
                let label = n.accesskit_node().label().unwrap_or_default();
                // Tabs can be scrolled: the button for the list stays there.
                if label.ends_with(".md") || label.ends_with(".rs") || label == "New tab" {
                    continue;
                }
                if r.right() > w + 1.0 || r.left() < -1.0 {
                    bad.push(format!("{w} {name}: {label:?} at {:.0}..{:.0}", r.left(), r.right()));
                }
            }
        };
        look(&mut h, "text");
        press(&mut h, C, Key::H);
        look(&mut h, "find");
        press(&mut h, N, Key::Escape);
        press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::F);
        look(&mut h, "files");
        press(&mut h, N, Key::Escape);
        h.run_steps(3);
        press(&mut h, C, Key::Comma);
        look(&mut h, "settings");
        press(&mut h, N, Key::Escape);
        h.run_steps(3);
        press(&mut h, Modifiers::COMMAND | Modifiers::SHIFT, Key::P);
        look(&mut h, "commands");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

fn focus(h: &H) -> Option<String> {
    let f = h.ctx.memory(|m| m.focused())?;
    h.query_all(egui_kittest::kittest::By::new().predicate(|n| n.is_focused())).next().map(|n| n.accesskit_node().label().unwrap_or_default().to_string()).or(Some(format!("{f:?}")))
}

#[test]
fn feat_only_the_keyboard() {
    const S: Modifiers = Modifiers::SHIFT;
    let f = file("fok", "a.txt", "one two\n");
    let dir = f.parent().unwrap().to_path_buf();
    let mut h = open60(vec![f, dir], 1000.0, 700.0);
    // The menus: open one, go down, choose.
    press(&mut h, N, Key::F10);
    h.run_steps(3);
    assert_eq!(focus(&h).as_deref(), Some("File"));
    shot(&mut h, "keyboard-menu");
    press(&mut h, N, Key::ArrowRight);
    h.run_steps(2);
    assert_eq!(focus(&h).as_deref(), Some("Edit"));
    press(&mut h, N, Key::ArrowLeft);
    press(&mut h, N, Key::Enter);
    h.run_steps(4);
    press(&mut h, N, Key::ArrowDown);
    h.run_steps(2);
    assert!(focus(&h).unwrap().starts_with("New"));
    let n = h.state().docs.len();
    press(&mut h, N, Key::Enter);
    h.run_steps(4);
    assert_eq!(h.state().docs.len(), n + 1);
    press(&mut h, C, Key::W);
    h.run_steps(4);
    // Escape leads back to the text.
    press(&mut h, N, Key::F10);
    h.run_steps(2);
    press(&mut h, N, Key::Escape);
    h.run_steps(4);
    let text = h.state().editor.id();
    assert!(h.ctx.memory(|m| m.has_focus(text)), "{:?}", focus(&h));
    // The menu of the text.
    press(&mut h, C, Key::A);
    press(&mut h, S, Key::F10);
    h.run_steps(4);
    shot(&mut h, "keyboard-text-menu");
    assert!(focus(&h).unwrap().starts_with("Cut"));
    press(&mut h, N, Key::ArrowDown);
    h.run_steps(2);
    assert!(focus(&h).unwrap().starts_with("Copy"));
    press(&mut h, N, Key::Escape);
    h.run_steps(4);
    assert!(h.ctx.memory(|m| m.has_focus(text)), "{:?}", focus(&h));
    assert_eq!(h.state().doc().rope.to_string(), "one two\n");
    // From part to part and back.
    press(&mut h, C, Key::F);
    h.run_steps(4);
    press(&mut h, N, Key::F6);
    h.run_steps(2);
    assert!(h.ctx.memory(|m| m.has_focus(text)));
    press(&mut h, N, Key::F6);
    h.run_steps(2);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(tree::focus_id()));
    press(&mut h, N, Key::F6);
    h.run_steps(2);
    assert_eq!(h.ctx.memory(|m| m.focused()), Some(egui::Id::unique(FIND_FIELD)));
}

/// What a screen reader is told about the text.
#[test]
fn feat_screen_readers() {
    use egui::accesskit::Role;
    let mut h = open60(vec![file("fsr", "a.rs", "fn main() {\n    let é = 1;\n}\n")], 1000.0, 700.0);
    press(&mut h, N, Key::ArrowDown);
    press(&mut h, N, Key::End);
    h.run_steps(3);
    let n = h.get_by_role(Role::MultilineTextInput);
    let n = n.accesskit_node();
    assert_eq!(n.label().as_deref(), Some("Text of a.rs"));
    let s = n.text_selection_focus().expect("no cursor");
    let mut line = s.backward_to_line_start().to_degenerate_range();
    line.set_end(s.forward_to_line_end());
    assert_eq!(line.text().trim_end(), "    let é = 1;");
    assert_eq!(n.document_range().text().trim_end(), "fn main() {\n    let é = 1;\n}");
    // No button is known only by a sign that cannot be read.
    press(&mut h, C, Key::H);
    h.run_steps(5);
    let bad: Vec<String> = h
        .query_all(egui_kittest::kittest::By::new().predicate(|n| n.role() == Role::Button))
        .map(|n| n.accesskit_node().label().unwrap_or_default().to_string())
        .filter(|l| !l.chars().any(|c| c.is_ascii_alphanumeric()))
        .collect();
    assert!(bad.is_empty(), "{bad:?}");
}

/// Only draws: for looking at them.
#[test]
fn feat_pictures_of_windows() {
    for (w, tall, name) in [(1000.0, 700.0, "wide"), (420.0, 420.0, "small")] {
        let mut h = open60(vec![file("shots12", "a.txt", "one\ntwo words here\n")], w, tall);
        for colors in ["light", "dark"] {
            h.state_mut().settings.colors = colors.into();
            press(&mut h, C, Key::Comma);
            h.run_steps(20);
            shot(&mut h, &format!("settings-{name}-{colors}"));
            h.state_mut().settings_win = None;
            h.state_mut().actions.push(Action::Cmd(Cmd::FindInFiles));
            h.run_steps(20);
            shot(&mut h, &format!("search-{name}-{colors}"));
        }
    }
}
