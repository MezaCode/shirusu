//! Several cursors, macros and the split window.
use super::feat_files::{click, has, open60, shot};
use super::regress2::{C, H, N, settle};
use super::ui_tests::{press, text, type_str};
use super::*;

const CA: Modifiers = Modifiers::COMMAND.plus(Modifiers::ALT);
const CS: Modifiers = Modifiers::COMMAND.plus(Modifiers::SHIFT);

fn with(files: &[(&str, &str)]) -> (H, Vec<PathBuf>) {
    let d = std::env::temp_dir().join(format!("feat-many-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f: Vec<PathBuf> = files.iter().map(|(n, t)| (d.join(n), std::fs::write(d.join(n), t).unwrap()).0).collect();
    let mut h = open60(f.clone());
    settle(&mut h, 50);
    h.state_mut().active = 0;
    h.run_steps(3);
    let id = h.state().editor.id();
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(2);
    (h, f)
}
/// The point of a line and column in the text.
fn spot(h: &H, line: usize, col: f32) -> egui::Pos2 {
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    let cw = h.ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(14.0), 'M'));
    pos2(r.left() + 3.0 * cw + 28.0 + 4.0 + cw * col, r.top() + 21.0 * line as f32 + 10.0)
}
fn mouse(h: &mut H, from: egui::Pos2, to: egui::Pos2, m: Modifiers) {
    h.event(egui::Event::ModifiersChanged(m));
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(1);
    h.event(egui::Event::PointerButton { pos: from, button: egui::PointerButton::Primary, pressed: true, modifiers: m });
    h.run_steps(1);
    if to != from {
        h.event(egui::Event::PointerMoved(to));
        h.run_steps(2);
    }
    h.event(egui::Event::PointerButton { pos: to, button: egui::PointerButton::Primary, pressed: false, modifiers: m });
    h.run_steps(1);
    h.event(egui::Event::ModifiersChanged(N));
    h.run_steps(2);
}

#[test]
fn typing_at_several_places() {
    let (mut h, _) = with(&[("a.txt", "one\ntwo\nthree\nend\n")]);
    press(&mut h, CA, Key::ArrowDown);
    press(&mut h, CA, Key::ArrowDown);
    assert_eq!(h.state().doc().extra.len(), 2);
    type_str(&mut h, "- ");
    assert_eq!(text(&h), "- one\n- two\n- three\nend\n");
    press(&mut h, N, Key::End);
    type_str(&mut h, "!");
    shot(&mut h, "carets");
    press(&mut h, N, Key::Enter);
    type_str(&mut h, "x");
    assert_eq!(text(&h), "- one!\nx\n- two!\nx\n- three!\nx\nend\n");
    press(&mut h, N, Key::Backspace);
    press(&mut h, N, Key::Backspace);
    press(&mut h, N, Key::Backspace);
    assert_eq!(text(&h), "- one\n- two\n- three\nend\n");
    // Every step comes back, with all its cursors.
    let mut seen = 0;
    while h.state().doc().can_undo() {
        press(&mut h, C, Key::Z);
        seen = seen.max(h.state().doc().extra.len());
    }
    assert_eq!((text(&h).as_str(), seen), ("one\ntwo\nthree\nend\n", 2));
    while h.state().doc().can_redo() {
        press(&mut h, C, Key::Y);
    }
    assert_eq!(text(&h), "- one\n- two\n- three\nend\n");
    press(&mut h, N, Key::Escape);
    assert!(h.state().doc().extra.is_empty());
    type_str(&mut h, "Z");
    assert_eq!(text(&h).matches('Z').count(), 1);
}

#[test]
fn next_match_and_the_clipboard() {
    let (mut h, _) = with(&[("a.js", "let foo = foo + foo2;\nfoo\n")]);
    h.state_mut().doc_mut().set_cursor(5, false);
    for _ in 0..4 {
        press(&mut h, CA, Key::D);
    }
    assert_eq!(h.state().doc().extra.len(), 3);
    type_str(&mut h, "ab");
    assert_eq!(text(&h), "let ab = ab + ab2;\nab\n");
    press(&mut h, C, Key::Z);
    assert_eq!(text(&h), "let foo = foo + foo2;\nfoo\n");
    assert_eq!(h.state().doc().extra.len(), 3);
    // One line for each cursor.
    h.event(egui::Event::Paste("1\n2\n3\n4\n".into()));
    h.run_steps(2);
    assert_eq!(text(&h), "let 1 = 2 + 32;\n4\n");
    // Brackets close at every cursor.
    type_str(&mut h, " ");
    type_str(&mut h, "(");
    type_str(&mut h, ")");
    assert_eq!(text(&h), "let 1 () = 2 () + 3 (2;\n4 ()\n".replace("(2", "()2"));
}

#[test]
fn a_block_of_columns() {
    let (mut h, _) = with(&[("a.txt", "abcdef\nabcdef\nab\nabcdef\n")]);
    let a = Modifiers::ALT;
    let (p, q) = (spot(&h, 0, 3.0), spot(&h, 3, 5.0));
    mouse(&mut h, p, q, a);
    let got: Vec<_> = h.state().doc().carets().0.iter().map(|c| c.range()).collect();
    assert_eq!(got, [(3, 5), (10, 12), (20, 22)]);
    shot(&mut h, "block");
    press(&mut h, N, Key::Delete);
    assert_eq!(text(&h), "abcf\nabcf\nab\nabcf\n");
    press(&mut h, N, Key::Escape);
    // A click with Alt adds one, another takes it away.
    let (p, q) = (spot(&h, 0, 0.0), spot(&h, 1, 1.0));
    mouse(&mut h, p, p, N);
    mouse(&mut h, q, q, a);
    type_str(&mut h, "_");
    assert_eq!(text(&h), "_abcf\na_bcf\nab\nabcf\n");
}

/// Random keys at several cursors: undo always leads back.
#[test]
fn undo_leads_back() {
    use crate::document::Caret;
    let mut s = 11u64;
    let mut rnd = |n: usize| {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((s >> 33) % n as u64) as usize
    };
    let cfg = editor::EditorConfig::default();
    for _ in 0..400 {
        let start = "fn a(b) {\n  c [d]\n}\n\"e\" é\n";
        let mut d = Document::from_text(start.into(), None, "t".into());
        d.hl.set_syntax(Some("Rust".into()));
        for _ in 0..8 {
            if rnd(3) == 0 {
                let n = d.len_chars() + 1;
                let all: Vec<Caret> = (0..rnd(5) + 1).map(|_| Caret { anchor: rnd(n), cursor: rnd(n), goal: None }).collect();
                d.set_carets(all, 0);
            }
            match rnd(6) {
                0 => d.at_each(true, |d, _| crate::pairs::typed(d, &cfg, "(")),
                1 => d.at_each(true, |d, _| crate::pairs::typed(d, &cfg, "}")),
                2 => d.at_each(false, |d, _| crate::pairs::newline(d, &cfg, "  ")),
                3 => d.at_each(true, |d, _| if !crate::pairs::backspace(d) { d.backspace(false, 4, true) }),
                4 => d.at_each(false, |d, _| editor::indent(d, &cfg)),
                _ => d.at_each(true, |d, _| d.type_text("x")),
            }
            let n = d.len_chars();
            let (all, _) = d.carets();
            assert!(all.iter().all(|c| c.anchor <= n && c.cursor <= n));
            assert!(all.windows(2).all(|w| w[0].range().1 <= w[1].range().0), "{all:?}");
        }
        let end = d.rope.to_string();
        while d.undo() {}
        assert_eq!(d.rope.to_string(), start);
        while d.redo() {}
        assert_eq!(d.rope.to_string(), end);
    }
}

#[test]
fn macros() {
    let (mut h, _) = with(&[("a.txt", "one\ntwo\nthree\nfour")]);
    press(&mut h, CS, Key::R);
    type_str(&mut h, "* ");
    press(&mut h, N, Key::End);
    type_str(&mut h, ";");
    press(&mut h, C, Key::U);
    press(&mut h, N, Key::ArrowDown);
    press(&mut h, N, Key::Home);
    assert!(has(&h, &format!("{} Recording", icon::RECORD)));
    press(&mut h, CS, Key::R);
    press(&mut h, CA, Key::R);
    assert_eq!(text(&h), "* one;\n* two;\nthree\nfour");
    h.state_mut().actions.push(Action::Cmd(Cmd::PlayToEnd));
    h.run_steps(3);
    assert_eq!(text(&h), "* one;\n* two;\n* three;\n* four;");
    // Under a name, and after a restart.
    h.state_mut().actions.push(Action::Cmd(Cmd::SaveMacro));
    h.run_steps(3);
    type_str(&mut h, "List");
    press(&mut h, N, Key::Enter);
    h.run_steps(3);
    drop(h);
    let mut h = open60(vec![]);
    h.state_mut().actions.push(Action::Cmd(Cmd::New));
    h.run_steps(3);
    assert_eq!(h.state().settings.macros.len(), 1);
    h.state_mut().actions.push(Action::PlayNamed(0, false));
    h.run_steps(3);
    assert_eq!(text(&h), "* ;");
}

#[test]
fn two_sides() {
    let long: String = (0..200).map(|i| format!("line {i}\n")).collect();
    let (mut h, f) = with(&[("long.txt", &long), ("b.md", "# Title\n\ntext\n")]);
    press(&mut h, CA, Key::V);
    h.run_steps(3);
    assert!(h.state().other.is_some());
    // The same file at two places.
    press(&mut h, N, Key::F8);
    press(&mut h, C, Key::End);
    h.run_steps(3);
    assert!(h.state().right_active && h.state().doc().scroll_line > 100);
    assert_eq!(h.state().doc().other_view.as_ref().unwrap().scroll_line, 0);
    shot(&mut h, "panes");
    // Typing on one side moves the place of the other.
    press(&mut h, N, Key::F8);
    assert_eq!(h.state().doc().cursor, 0);
    type_str(&mut h, "new");
    press(&mut h, N, Key::Enter);
    h.run_steps(2);
    let v = h.state().doc().other_view.clone().unwrap();
    assert_eq!(v.cursor, h.state().doc().len_chars());
    press(&mut h, N, Key::F8);
    assert_eq!(h.state().doc().cursor, h.state().doc().len_chars());
    // Another file here; the other side keeps its own.
    h.state_mut().active = 1;
    h.run_steps(3);
    assert!(h.state().docs[0].other_view.is_none());
    assert_eq!((h.state().docs[0].cursor, h.state().docs[0].scroll_line), (4, 0));
    press(&mut h, C, Key::E);
    h.run_steps(3);
    shot(&mut h, "panes-md");
    // A click goes to the other side at once.
    let p = pos2(200.0, 300.0);
    mouse(&mut h, p, p, N);
    assert!(!h.state().right_active && h.state().doc().path.as_ref() == Some(&f[0]));
    type_str(&mut h, "X");
    assert!(text(&h).contains('X'));
    // Closing the tab of the other side, then the side.
    h.state_mut().actions.push(Action::CloseTab(1));
    h.run_steps(3);
    assert_eq!(h.state().docs.len(), 1);
    assert!(h.state().docs[0].other_view.is_some());
    click(&mut h, "Close this side");
    h.run_steps(2);
    assert!(h.state().other.is_none() && h.state().docs[0].other_view.is_none());
    type_str(&mut h, "Y");
    assert!(text(&h).contains('Y'));
}
