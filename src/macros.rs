//! Recorded keys and commands that can be played again.

use eframe::egui::{Event, Key, Modifiers};

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Step {
    Text(String),
    Paste(String),
    /// Lines that were copied without a selection before the recording began.
    PasteLines(String),
    Cut,
    Copy,
    /// What the macro itself cut or copied last.
    PasteOwn,
    Key { key: String, ctrl: bool, shift: bool, alt: bool },
    Command(String),
    /// An input method took letters back around the cursor.
    Erase { before: usize, after: usize },
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Macro {
    pub name: String,
    pub steps: Vec<Step>,
}

/// Longer ones are cut off.
pub const MOST: usize = 10_000;

impl Step {
    pub fn of(e: &Event) -> Option<Step> {
        Some(match e {
            Event::Text(t) => Step::Text(t.clone()),
            Event::Ime(eframe::egui::ImeEvent::Commit(t)) if !t.is_empty() => Step::Text(t.clone()),
            Event::Ime(eframe::egui::ImeEvent::DeleteSurrounding { before_chars, after_chars }) => Step::Erase { before: *before_chars, after: *after_chars },
            Event::Paste(t) => Step::Paste(t.clone()),
            Event::Cut => Step::Cut,
            Event::Copy => Step::Copy,
            Event::Key { key, pressed: true, modifiers: m, .. } if matters(*key, *m) => Step::Key { key: key.name().into(), ctrl: m.command, shift: m.shift, alt: m.alt },
            _ => return None,
        })
    }

    /// `own`: what the macro cut or copied last.
    pub fn event(&self, own: Option<&str>) -> Option<Event> {
        Some(match self {
            Step::Text(t) => Event::Text(t.clone()),
            Step::Paste(t) => Event::Paste(t.clone()),
            Step::PasteOwn => Event::Paste(own?.into()),
            Step::Cut => Event::Cut,
            Step::Copy => Event::Copy,
            Step::Key { key, ctrl, shift, alt } => {
                let modifiers = Modifiers { ctrl: *ctrl, command: *ctrl, shift: *shift, alt: *alt, mac_cmd: false };
                Event::Key { key: Key::from_name(key)?, physical_key: None, pressed: true, repeat: false, modifiers }
            }
            Step::Command(_) | Step::PasteLines(_) => return None,
            Step::Erase { before, after } => Event::Ime(eframe::egui::ImeEvent::DeleteSurrounding { before_chars: *before, after_chars: *after }),
        })
    }
}

/// Keys that do something in the text. Those that type come as text too.
fn matters(k: Key, m: Modifiers) -> bool {
    use Key::*;
    matches!(k, ArrowLeft | ArrowRight | ArrowUp | ArrowDown | Home | End | PageUp | PageDown | Enter | Tab | Backspace | Delete | Insert | Escape) || k == A && m.command
}

pub fn record(steps: &mut Vec<Step>, s: Step) {
    if steps.len() >= MOST {
        return;
    }
    // Text typed in one go is one step: easier to read in the settings.
    // Not brackets and quotes, which bring their other half along one by one.
    let plain = |t: &str| t.chars().all(|c| c.is_alphanumeric() || c == ' ');
    if let (Some(Step::Text(a)), Step::Text(b)) = (steps.last_mut(), &s) {
        if plain(a) && plain(b) && a.len() < 1000 {
            a.push_str(b);
            return;
        }
    }
    steps.push(s);
}
