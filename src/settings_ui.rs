//! The settings window: looks, editing, files and shortcuts.

use super::*;
use std::collections::HashMap;

/// What is open in the window.
pub(super) struct SettingsWin {
    page: Page,
    fonts: Vec<String>,
    filter: String,
    /// The next keys pressed are for this command.
    pub(super) waiting: Option<Cmd>,
    /// These keys belong to another command.
    taken: Option<(Cmd, KeyboardShortcut, Cmd)>,
    note: Option<String>,
    /// Escape was pressed instead of the keys for this command.
    back: Option<Cmd>,
    /// Where the keyboard was in the last frame.
    focus: Option<egui::Id>,
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Looks,
    Editing,
    Files,
    Shortcuts,
}

const PLAIN: Modifiers = Modifiers::NONE;

/// `Ctrl+Shift+F`, as it is written in the settings file.
pub(super) fn keys_text(s: &KeyboardShortcut) -> String {
    let m = s.modifiers;
    let mut out = String::new();
    for (on, name) in [(m.command || m.ctrl, "Ctrl+"), (m.alt, "Alt+"), (m.shift, "Shift+")] {
        if on {
            out += name;
        }
    }
    out + s.logical_key.name()
}

pub(super) fn parse_keys(t: &str) -> Option<KeyboardShortcut> {
    let mut m = PLAIN;
    let mut parts: Vec<&str> = t.split('+').map(str::trim).collect();
    let key = Key::from_name(parts.pop()?)?;
    for p in parts {
        m = m.plus(match p.to_lowercase().as_str() {
            "ctrl" => Modifiers::COMMAND,
            "alt" => Modifiers::ALT,
            "shift" => Modifiers::SHIFT,
            _ => return None,
        });
    }
    Some(KeyboardShortcut::new(m, key))
}

/// Keys that would take away typing or moving in the text.
fn needed(s: &KeyboardShortcut) -> bool {
    use Key::*;
    let k = s.logical_key;
    if matches!(k, Escape | Enter | Tab | Space | Backspace | Delete | Insert | Home | End | PageUp | PageDown | ArrowUp | ArrowDown | ArrowLeft | ArrowRight) {
        return true;
    }
    let function = k.name().len() > 1 && k.name().starts_with('F') && k.name()[1..].parse::<u32>().is_ok();
    let m = s.modifiers;
    !function && !(m.command || m.ctrl || m.alt) || m.command && !m.alt && !m.shift && matches!(k, A | C | V | X)
}

thread_local! {
    /// Shortcuts the user changed.
    static OWN: std::cell::RefCell<HashMap<String, Vec<KeyboardShortcut>>> = Default::default();
}

pub(super) fn own_keys(c: Cmd) -> Option<Vec<KeyboardShortcut>> {
    OWN.with_borrow(|o| if o.is_empty() { None } else { o.get(&format!("{c:?}")).cloned() })
}

pub(super) fn use_keys(all: &std::collections::BTreeMap<String, Vec<String>>) {
    let new = all.iter().map(|(c, k)| (c.clone(), k.iter().filter_map(|k| parse_keys(k)).collect())).collect();
    OWN.with_borrow_mut(|o| if *o != new { *o = new });
}

impl App {
    pub(super) fn open_settings(&mut self) {
        self.settings_win = Some(SettingsWin { page: Page::Looks, fonts: crate::fonts::fixed_width(), filter: String::new(), waiting: None, taken: None, note: None, back: None, focus: None });
    }

    fn set_keys(&mut self, c: Cmd, keys: Vec<KeyboardShortcut>) {
        let name = format!("{c:?}");
        if keys == c.usual_shortcuts() {
            self.settings.shortcuts.remove(&name);
        } else {
            self.settings.shortcuts.insert(name, keys.iter().map(keys_text).collect());
        }
        use_keys(&self.settings.shortcuts);
    }

    /// Give a command the keys just pressed, unless another one has them.
    fn take_keys(&mut self, w: &mut SettingsWin, c: Cmd, k: KeyboardShortcut) {
        w.waiting = None;
        w.taken = None;
        w.note = None;
        if needed(&k) && !c.usual_shortcuts().contains(&k) {
            w.note = Some(format!("{} is needed for typing. Use Ctrl or Alt with a letter, or a function key.", keys_text(&k)));
        } else if let Some(other) = Cmd::ALL.iter().find(|o| **o != c && o.shortcuts().iter().any(|s| same_keys(s, k.logical_key, k.modifiers) || same_keys(&k, s.logical_key, s.modifiers))) {
            w.taken = Some((c, k, *other));
        } else {
            self.set_keys(c, vec![k]);
        }
    }

    pub(super) fn settings_ui(&mut self, ctx: &egui::Context) {
        let Some(mut w) = self.settings_win.take() else { return };
        let t = self.theme.clone();
        let mut close = false;
        if let Some(c) = w.waiting {
            let mut pressed = None;
            ctx.input_mut(|i| {
                i.events.retain(|e| match e {
                    egui::Event::Key { key, modifiers, pressed: true, .. } => {
                        pressed.get_or_insert(KeyboardShortcut::new(Modifiers { ctrl: false, mac_cmd: false, ..*modifiers }, *key));
                        false
                    }
                    egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => false,
                    _ => true,
                })
            });
            match pressed {
                Some(k) if k.logical_key == Key::Escape && k.modifiers == PLAIN => w.back = w.waiting.take(),
                Some(k) => self.take_keys(&mut w, c, k),
                None => {}
            }
        } else if !egui::Popup::is_any_open(ctx) && ctx.input_mut(|i| i.consume_key(PLAIN, Key::Escape)) {
            close = true;
        }
        let screen = ctx.content_rect();
        egui::Modal::new(egui::Id::unique("settings"))
            .frame(Frame::NONE.fill(t.card).corner_radius(CornerRadius::same(14)).inner_margin(Margin::same(if screen.width() < 420.0 { 10 } else { 18 })).stroke(Stroke::new(1.0, t.border)))
            .show(ctx, |ui| {
                ui.set_width(600.0f32.min(screen.width() - if screen.width() < 420.0 { 26.0 } else { 56.0 }));
                ui.spacing_mut().button_padding = vec2(9.0, 4.0);
                // A new area is 400 high otherwise.
                ui.set_max_height(screen.height() - 30.0);
                egui::ScrollArea::vertical().id_salt("whole").max_height(screen.height() - 30.0).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Settings").size(16.0).color(t.text).strong());
                        ui.add_space(12.0);
                        for (p, name) in [(Page::Looks, "Appearance"), (Page::Editing, "Editing"), (Page::Files, "Files"), (Page::Shortcuts, "Shortcuts")] {
                            if ui.selectable_label(w.page == p, name).clicked() {
                                w.page = p;
                                (w.waiting, w.taken, w.note) = (None, None, None);
                            }
                        }
                    });
                    ui.add_space(8.0);
                    let height = (screen.height() - 190.0).clamp(80.0, 430.0);
                    egui::ScrollArea::vertical().id_salt(("settings", w.page as u8)).max_height(height).min_scrolled_height(height).auto_shrink([false, false]).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.visuals_mut().widgets.inactive.bg_stroke = Stroke::new(1.0, t.text_faint);
                        match w.page {
                            Page::Looks => self.looks_page(ui, &t, &w.fonts),
                            Page::Editing => self.editing_page(ui, &t),
                            Page::Files => self.files_page(ui, &t),
                            Page::Shortcuts => self.shortcuts_page(ui, &t, &mut w),
                        }
                        // Tab may go to what is not in sight.
                        let now = ctx.memory(|m| m.focused());
                        if std::mem::replace(&mut w.focus, now) != now
                            && let Some(r) = now.and_then(|i| ctx.read_response(i)).filter(|r| r.layer_id == ui.layer_id() && ui.min_rect().contains(r.rect.center()))
                        {
                            ui.scroll_to_rect(r.rect.expand(8.0), None);
                        }
                    });
                    ui.add_space(10.0);
                    // As high as a button: it would take all the height there is.
                    ui.allocate_ui_with_layout(vec2(ui.available_width(), 26.0), Layout::right_to_left(Align::Center), |ui| {
                        close |= ui.add(egui::Button::new(RichText::new("Close").color(t.on_accent)).fill(t.accent)).clicked();
                        if ui.button("Open Settings File").clicked() {
                            self.actions.push(Action::Cmd(Cmd::OpenSettings));
                            close = true;
                        }
                    });
                });
            });
        self.save_settings();
        if close {
            self.editor.focus(ctx);
        } else {
            self.settings_win = Some(w);
        }
    }

    fn looks_page(&mut self, ui: &mut Ui, t: &Theme, fonts: &[String]) {
        let s = &mut self.settings;
        row(ui, t, "Colours", "The desktop's colours come from matugen", |ui| {
            for (v, name) in [("", "From the desktop"), ("light", "Light"), ("dark", "Dark")] {
                if ui.selectable_label(s.colors == v, name).clicked() {
                    s.colors = v.into();
                }
            }
        });
        row(ui, t, "Font of the text", "", |ui| {
            let shown = if s.font.is_empty() { "The system's" } else { &s.font };
            let list = egui::ComboBox::from_id_salt("font").selected_text(tree::clean(shown)).width(230.0f32.min(ui.available_width() - 30.0)).show_ui(ui, |ui| {
                if ui.selectable_label(s.font.is_empty(), "The system's").clicked() {
                    s.font.clear();
                }
                for f in fonts {
                    if ui.selectable_label(s.font == *f, tree::clean(f)).clicked() {
                        s.font = f.clone();
                        ui.close();
                    }
                }
                in_sight(ui);
            });
            if list.inner.is_some() && ui.input(|i| i.key_pressed(Key::Escape)) {
                list.response.request_focus();
            }
        });
        row(ui, t, "Size of the text", "", |ui| number(ui, "Size of the text", &mut s.editor.font_size, 1.0, 6.0..=72.0, |v| format!("{v:.0}")));
        row(ui, t, "Line height", "", |ui| number(ui, "Line height", &mut s.editor.line_height, 0.1, 1.0..=3.0, |v| format!("{v:.1}")));
        row(ui, t, "Size of menus and buttons", "", |ui| {
            let mut p = (s.ui_font_size / 13.5 * 20.0).round() * 5.0;
            let was = p;
            number(ui, "Size of menus and buttons", &mut p, 10.0, 60.0..=300.0, |v| format!("{v:.0} %"));
            if p != was {
                s.ui_font_size = p / 100.0 * 13.5;
            }
        });
        ui.separator();
        ui.checkbox(&mut s.show_toolbar, "Toolbar");
        ui.checkbox(&mut s.show_status_bar, "Status bar");
        ui.checkbox(&mut s.editor.line_numbers, "Line numbers");
        ui.checkbox(&mut s.editor.word_wrap, "Wrap long lines");
        ui.checkbox(&mut s.editor.show_whitespace, "Show spaces and tabs");
        ui.checkbox(&mut s.editor.indent_guides, "Indent guides");
        ui.checkbox(&mut s.editor.highlight_current_line, "Mark the current line");
        ui.checkbox(&mut s.editor.smart_highlight, "Mark other places of the selected word");
    }

    fn editing_page(&mut self, ui: &mut Ui, t: &Theme) {
        let e = &mut self.settings.editor;
        let mut width = e.tab_width as f32;
        row(ui, t, "Indentation", "For new files. Others keep the one they have, and .editorconfig comes first", |ui| {
            for (v, name) in [(true, "Spaces"), (false, "Tabs")] {
                if ui.selectable_label(e.insert_spaces == v, name).clicked() {
                    e.insert_spaces = v;
                }
            }
            number(ui, "Width of the indentation", &mut width, 1.0, 1.0..=64.0, |v| format!("{v:.0}"));
        });
        e.tab_width = width as usize;
        ui.separator();
        ui.checkbox(&mut e.auto_indent, "Indent new lines, and go on with lists in Markdown");
        ui.checkbox(&mut e.auto_close, "Close brackets and quotes automatically");
        ui.checkbox(&mut e.copy_line_without_selection, "Copy and cut take the whole line when nothing is selected");
    }

    fn files_page(&mut self, ui: &mut Ui, t: &Theme) {
        let s = &mut self.settings;
        ui.checkbox(&mut s.restore_session, "Open the tabs of last time");
        ui.checkbox(&mut s.follow_file, "Show the current file in the folder panel");
        ui.checkbox(&mut s.hide_ignored, "Leave out of the folder panel what .gitignore names");
        ui.checkbox(&mut s.web_images, "Load pictures from the web on Markdown pages without asking");
        ui.separator();
        ui.label(RichText::new("Folders whose own formatters Beautify may run").color(t.text));
        if s.trusted_folders.is_empty() {
            ui.label(RichText::new("None. You are asked when it matters.").color(t.text_dim));
        }
        let mut gone = None;
        for (i, p) in s.trusted_folders.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.button("Remove").clicked() {
                    gone = Some(i);
                }
                ui.add(egui::Label::new(tree::clean(&p.display().to_string())).truncate());
            });
        }
        if let Some(i) = gone {
            s.trusted_folders.remove(i);
        }
    }

    fn shortcuts_page(&mut self, ui: &mut Ui, t: &Theme, w: &mut SettingsWin) {
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut w.filter).hint_text("Command or keys").desired_width(220.0).id(egui::Id::unique("shortcut-filter")));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::TextInput, true, "Find a command"));
            if !self.settings.shortcuts.is_empty() && ui.button("Reset All").clicked() {
                self.settings.shortcuts.clear();
                use_keys(&self.settings.shortcuts);
            }
        });
        if let Some(n) = &w.note {
            ui.label(RichText::new(n).color(t.error));
        }
        if let Some((c, k, other)) = w.taken {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("{} belongs to “{}”.", keys_text(&k), other.label())).color(t.error));
                if ui.button("Use it here instead").clicked() {
                    self.set_keys(other, other.shortcuts().into_iter().filter(|o| *o != k).collect());
                    self.set_keys(c, vec![k]);
                    w.taken = None;
                }
                if ui.button("Cancel").clicked() {
                    w.taken = None;
                }
            });
        }
        let want = w.filter.to_lowercase();
        for c in Cmd::ALL.iter().copied() {
            let keys = c.shortcuts();
            let text = keys.iter().map(keys_text).collect::<Vec<_>>().join(", ");
            if !c.label().to_lowercase().contains(&want) && !text.to_lowercase().contains(&want) {
                continue;
            }
            let name = c.label();
            ui.push_id(("shortcut", name), |ui| {
                row(ui, t, name, "", |ui| {
                    let waiting = w.waiting == Some(c);
                    let shown = if waiting { "Press the keys…".to_string() } else if text.is_empty() { "None".into() } else { text.clone() };
                    let r = ui.add(egui::Button::new(RichText::new(shown).color(if waiting { t.accent } else { t.text })).min_size(vec2(130.0, 0.0)));
                    if w.back == Some(c) {
                        // Escape took the keyboard away from it.
                        w.back = None;
                        r.request_focus();
                    }
                    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Keys for {name}: {text}")));
                    if r.on_hover_text("Click, then press the new keys").clicked() {
                        w.waiting = if waiting { None } else { Some(c) };
                        (w.taken, w.note) = (None, None);
                    }
                    if !keys.is_empty() && named(ui.add(egui::Button::new(icon::X).frame_when_inactive(false)), "No keys").clicked() {
                        self.set_keys(c, Vec::new());
                    }
                    if keys != c.usual_shortcuts() && named(ui.add(egui::Button::new(icon::ARROW_COUNTER_CLOCKWISE).frame_when_inactive(false)), "Reset").clicked() {
                        match Cmd::ALL.iter().find(|o| **o != c && o.shortcuts().iter().any(|k| c.usual_shortcuts().contains(k))) {
                            Some(o) => w.note = Some(format!("“{}” has these keys now. Reset that one first.", o.label())),
                            None => self.set_keys(c, c.usual_shortcuts().to_vec()),
                        }
                    }
                });
            });
        }
    }
}

/// A name on the left, and what belongs to it on the right or below.
fn row(ui: &mut Ui, t: &Theme, name: &str, more: &str, f: impl FnOnce(&mut Ui)) {
    let side = (ui.available_width() * 0.45).min(270.0);
    ui.horizontal_wrapped(|ui| {
        ui.allocate_ui_with_layout(vec2(side, 22.0), Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(side);
            ui.add(egui::Label::new(RichText::new(name).color(t.text)).truncate());
        });
        f(ui);
    });
    if !more.is_empty() {
        ui.label(RichText::new(more).size(11.5).color(t.text_dim));
    }
}

fn number(ui: &mut Ui, name: &str, v: &mut f32, step: f32, range: std::ops::RangeInclusive<f32>, show: impl Fn(f32) -> String) {
    for (sign, by, what) in [(icon::MINUS, -step, "Smaller"), (icon::PLUS, step, "Larger")] {
        if by > 0.0 {
            ui.add_sized(vec2(48.0, 22.0), egui::Label::new(show(*v)));
        }
        let r = ui.add_enabled(if by < 0.0 { *v > *range.start() + 0.01 } else { *v < *range.end() - 0.01 }, egui::Button::new(sign));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{name}: {what}")));
        if r.clicked() {
            *v = ((*v + by) * 100.0).round() / 100.0;
            *v = v.clamp(*range.start(), *range.end());
        }
    }
}
