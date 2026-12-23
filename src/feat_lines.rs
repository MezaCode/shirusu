//! Folding, bookmarks, marks for changed lines, and the find bar's new parts.
use super::feat_files::{click, open60, shot};
use super::regress2::{C, H, N, settle};
use super::ui_tests::{press, text, type_str};
use super::*;

fn with(name: &str, t: &str) -> (H, PathBuf) {
    let d = std::env::temp_dir().join(format!("feat-lines-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join(name);
    std::fs::write(&f, t).unwrap();
    let mut h = open60(vec![f.clone()]);
    settle(&mut h, 50);
    (h, f)
}
fn line(h: &H) -> usize {
    h.state().doc().line_of(h.state().doc().cursor)
}
fn at(h: &mut H, line: usize) {
    let d = h.state_mut().doc_mut();
    d.set_cursor(d.line_start(line), false);
    h.run_steps(2);
}

const CODE: &str = "fn a() {\n    one();\n    if x {\n        two();\n    }\n}\n\nfn b() {\n    three();\n}\nend\n";

#[test]
fn folding_in_the_window() {
    let (mut h, _) = with("a.rs", CODE);
    at(&mut h, 1);
    let ca = Modifiers::COMMAND.plus(Modifiers::ALT);
    press(&mut h, ca, Key::F);
    h.run_steps(2);
    // The cursor stays with the line that is left, and passes the fold.
    assert_eq!((line(&h), h.state().doc().folds.at(0)), (0, Some(4)));
    shot(&mut h, "fold");
    press(&mut h, N, Key::ArrowDown);
    assert_eq!(line(&h), 5);
    press(&mut h, N, Key::ArrowUp);
    assert_eq!(line(&h), 0);
    // Editing below moves nothing that is hidden, above moves it along.
    at(&mut h, 0);
    press(&mut h, N, Key::Home);
    press(&mut h, N, Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().doc().folds.at(1), Some(5));
    // Going inside unfolds.
    at(&mut h, 4);
    assert!(h.state().doc().folds.is_empty());
    press(&mut h, Modifiers::ALT, Key::Num1);
    h.run_steps(2);
    assert_eq!((h.state().doc().folds.at(1), h.state().doc().folds.at(8)), (Some(5), Some(9)));
    press(&mut h, C, Key::End);
    press(&mut h, C, Key::Home);
    for _ in 0..3 {
        press(&mut h, N, Key::ArrowDown);
    }
    assert_eq!(line(&h), 7);
    // With the mouse, in the gutter.
    press(&mut h, ca, Key::Num1);
    assert!(h.state().doc().folds.is_empty());
    assert_eq!(text(&h), format!("\n{CODE}"));
}

#[test]
fn folding_with_the_mouse() {
    let (mut h, _) = with("a.rs", CODE);
    let r = h.state().editor.id();
    let r = h.ctx.read_response(r).unwrap().rect;
    // Three digits of number and 28 more: the arrow is just left of the text.
    let cw = h.ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(14.0), 'M'));
    let p = pos2(r.left() + 3.0 * cw + 28.0 - 6.0, r.top() + 10.0);
    let hit = |h: &mut H, p: egui::Pos2| {
        h.event(egui::Event::PointerMoved(p));
        h.run_steps(1);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton { pos: p, button: egui::PointerButton::Primary, pressed, modifiers: N });
            h.run_steps(1);
        }
        h.run_steps(2);
    };
    hit(&mut h, p);
    assert_eq!(h.state().doc().folds.at(0), Some(4));
    // The three dots after the text show it again.
    hit(&mut h, pos2(r.left() + 3.0 * cw + 28.0 + 4.0 + cw * 10.5, r.top() + 10.0));
    assert!(h.state().doc().folds.is_empty());
}

#[test]
fn bookmarks_and_changes() {
    let (mut h, f) = with("a.rs", CODE);
    at(&mut h, 3);
    press(&mut h, C, Key::F2);
    at(&mut h, 8);
    press(&mut h, C, Key::F2);
    at(&mut h, 0);
    type_str(&mut h, "// x");
    press(&mut h, N, Key::Enter);
    h.run_steps(2);
    assert_eq!(h.state().doc().bookmarks, [4, 9]);
    press(&mut h, N, Key::F2);
    assert_eq!(line(&h), 4);
    press(&mut h, N, Key::F2);
    press(&mut h, N, Key::F2);
    assert_eq!(line(&h), 4);
    press(&mut h, Modifiers::SHIFT, Key::F2);
    assert_eq!(line(&h), 9);
    h.run_steps(2);
    shot(&mut h, "marks");
    let (unsaved, since) = h.state_mut().doc_mut().changes().unwrap();
    assert_eq!((&unsaved.changed[..], unsaved == since), (&[(0, 1)][..], true));
    press(&mut h, C, Key::S);
    h.run_steps(3);
    let (unsaved, since) = h.state_mut().doc_mut().changes().unwrap();
    assert_eq!((unsaved.changed.len(), since.changed.len()), (0, 1));
    // They are still there after a restart.
    assert!(h.state_mut().save_session());
    drop(h);
    let h = open60(vec![]);
    let d = h.state().docs.iter().find(|d| d.path.as_ref() == Some(&f)).unwrap();
    assert_eq!(d.bookmarks, [4, 9]);
}

#[test]
fn find_only_in_the_selection() {
    let (mut h, _) = with("a.txt", "x x\nx x\nx x\nx x\n");
    let (a, b) = (h.state().doc().line_start(1), h.state().doc().line_start(3));
    h.state_mut().doc_mut().select(a, b);
    press(&mut h, C, Key::H);
    type_str(&mut h, "x");
    h.state_mut().doc_mut().select(a, b);
    h.run_steps(2);
    click(&mut h, "Only in the selection");
    h.run_steps(3);
    assert_eq!(h.state().search.matches.len(), 4);
    shot(&mut h, "find-in");
    h.state_mut().search.replace = "long".into();
    click(&mut h, "Replace All");
    assert_eq!(text(&h), "x x\nlong long\nlong long\nx x\n");
    press(&mut h, C, Key::F);
    press(&mut h, N, Key::Escape);
    h.run_steps(2);
    assert!(h.state().doc().search_in.is_none(), "open: {}, focus {:?}", h.state().find_open, h.ctx.memory(|m| m.focused()));
}

#[test]
fn earlier_searches() {
    let (mut h, _) = with("a.txt", "one two three\n");
    press(&mut h, C, Key::F);
    for t in ["one", "two"] {
        h.state_mut().search.query.text = t.into();
        h.run_steps(1);
        press(&mut h, N, Key::Enter);
    }
    h.state_mut().search.query.text.clear();
    h.run_steps(1);
    press(&mut h, N, Key::ArrowUp);
    assert_eq!(h.state().search.query.text, "two");
    press(&mut h, N, Key::ArrowUp);
    assert_eq!(h.state().search.query.text, "one");
    press(&mut h, N, Key::ArrowDown);
    assert_eq!(h.state().search.query.text, "two");
}

#[test]
fn marked_text_goes_where_the_pointer_is() {
    let (mut h, _) = with("a.txt", "one two\nthree\n");
    let r = h.ctx.read_response(h.state().editor.id()).unwrap().rect;
    let cw = h.ctx.fonts_mut(|f| f.glyph_width(&FontId::monospace(14.0), 'M'));
    let p = pos2(r.left() + 3.0 * cw + 28.0 + 4.0 + cw * 3.0, r.top() + 21.0 + 8.0);
    let at = h.state().editor.place_at(h.state().doc(), p, 4).unwrap();
    assert_eq!(at, 8 + 3);
    h.state_mut().paste_marked(at, "A\r\nB");
    assert_eq!(text(&h), "one two\nthrA\nBee\n");
}
