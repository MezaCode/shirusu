//! Two files, or two places of one, beside each other.
//!
//! The window works on one file, the active one. The other side is drawn by
//! making it the active one for a moment, so everything works in both.

use super::*;

pub(super) struct Pane {
    pub doc: u64,
    editor: Editor,
    pub preview: crate::mdview::Preview,
    md_sync: Option<Synced>,
    md_written: Option<(u64, u64)>,
    md_view: Option<(u64, bool, f32)>,
}

/// Two parts of an area and a line between them that can be moved. Beside each
/// other, or in a narrow window one above the other. The last value tells that
/// the mouse let go of the line.
pub(super) fn divide(ui: &mut Ui, area: egui::Rect, id: egui::Id, ratio: &mut f32, t: &Theme) -> ([egui::Rect; 2], bool) {
    let beside = area.width() >= 560.0;
    let long = if beside { area.width() } else { area.height() };
    let at = long * *ratio;
    let grip = if beside {
        egui::Rect::from_min_size(area.min + vec2(at - 4.0, 0.0), vec2(8.0, area.height()))
    } else {
        egui::Rect::from_min_size(area.min + vec2(0.0, at - 4.0), vec2(area.width(), 8.0))
    };
    let line = ui.interact(grip, id, Sense::click_and_drag());
    if let Some(p) = line.interact_pointer_pos().filter(|_| line.dragged()) {
        let at = if beside { p.x - area.left() } else { p.y - area.top() };
        *ratio = (at / long.max(1.0)).clamp(0.15, 0.85);
    }
    if line.double_clicked() {
        *ratio = 0.5;
    }
    let hot = line.hovered() || line.dragged();
    if hot {
        ui.ctx().set_cursor_icon(if beside { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
    }
    let at = (long * *ratio).round();
    let (mut a, mut b) = (area, area);
    let edge = Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { t.accent } else { t.border });
    if beside {
        a.max.x = area.left() + at - 4.0;
        b.min.x = area.left() + at + 4.0;
        ui.painter().vline(area.left() + at, area.y_range(), edge);
    } else {
        a.max.y = area.top() + at - 4.0;
        b.min.y = area.top() + at + 4.0;
        ui.painter().hline(area.x_range(), area.top() + at, edge);
    }
    ([a, b], line.drag_stopped() || line.double_clicked())
}

/// A part of the window with its own things in it.
pub(super) fn part(ui: &mut Ui, id: impl egui::AsIdSalt, r: egui::Rect) -> Ui {
    let mut u = ui.new_child(egui::UiBuilder::new().id_salt(id).max_rect(r).layout(Layout::top_down(Align::Min)));
    u.set_clip_rect(r.intersect(ui.clip_rect()));
    u
}

impl App {
    /// Open the other side, with this file or the one that is active.
    pub(super) fn open_pane(&mut self, doc: Option<u64>) {
        let now = self.docs[self.active].id;
        let doc = doc.unwrap_or(now);
        if let Some(o) = &mut self.other {
            o.doc = doc;
        } else {
            let ids = ["shirusu-editor", "shirusu-editor-2"].map(egui::Id::unique);
            let id = if self.editor.id() == ids[0] { ids[1] } else { ids[0] };
            self.other = Some(Pane { doc, editor: Editor::new(id), preview: Default::default(), md_sync: None, md_written: None, md_view: None });
            self.right_active = false;
        }
    }

    pub(super) fn close_pane(&mut self) {
        self.other = None;
        self.right_active = false;
        self.docs.iter_mut().for_each(|d| d.other_view = None);
    }

    /// The other side becomes the active one.
    pub(super) fn swap_panes(&mut self) {
        let Some(mut o) = self.other.take() else { return };
        let now = self.docs[self.active].id;
        let i = self.index_of(o.doc).unwrap_or(self.active);
        if i == self.active {
            self.docs[i].swap_view();
        }
        self.active = i;
        o.doc = now;
        std::mem::swap(&mut self.editor, &mut o.editor);
        std::mem::swap(&mut self.md_preview, &mut o.preview);
        std::mem::swap(&mut self.md_sync, &mut o.md_sync);
        std::mem::swap(&mut self.md_written, &mut o.md_written);
        std::mem::swap(&mut self.md_view, &mut o.md_view);
        self.other = Some(o);
        self.right_active = !self.right_active;
    }

    /// Tabs may have been changed or closed since the last frame.
    fn settle_panes(&mut self) {
        let now = self.docs[self.active].id;
        let known = self.other.as_ref().is_some_and(|o| self.index_of(o.doc).is_some());
        let Some(o) = &mut self.other else { return };
        if !known {
            o.doc = now;
        }
        let here = self.docs[self.active].view();
        for d in &mut self.docs {
            if d.id != o.doc {
                d.other_view = None;
            } else if d.id == now {
                d.other_view.get_or_insert_with(|| here.clone());
            } else if d.other_view.is_some() {
                // Only shown on the other side now: at the place it had there.
                d.swap_view();
                d.other_view = None;
            }
        }
    }

    pub(super) fn show_panes(&mut self, ui: &mut Ui) {
        self.settle_panes();
        let ctx = ui.ctx().clone();
        let area = ui.available_rect_before_wrap();
        let mut ratio = self.settings.pane_ratio;
        let t = self.theme.clone();
        let (sides, done) = divide(ui, area, egui::Id::unique("panes"), &mut ratio, &t);
        self.settings.pane_ratio = ratio;
        if done {
            self.save_settings();
        }
        // A button pressed on the other side makes it the active one first.
        let other = sides[!self.right_active as usize];
        let at = ctx.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        let free = self.palette.is_none() && !self.asking();
        if free && at.is_some_and(|p| other.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l == ui.layer_id())) {
            self.swap_panes();
            self.search.invalidate();
            self.editor.focus(&ctx);
        }
        for (i, r) in sides.into_iter().enumerate() {
            let away = (i == 1) != self.right_active;
            if away {
                self.swap_panes();
            }
            self.drawing_other = away;
            // Its name, as there is only one row of tabs.
            let (head, body) = r.split_top_bottom_at_y(r.top() + 24.0);
            let d = &self.docs[self.active];
            let name = tree::clean(&d.title());
            let name = if d.is_dirty() { format!("{name} •") } else { name };
            let p = ui.painter().with_clip_rect(head.with_max_x(head.right() - 28.0));
            p.text(head.left_center() + vec2(14.0, 0.0), Align2::LEFT_CENTER, name, FontId::proportional(12.5), if away { t.text_faint } else { t.text });
            if !away {
                p.hline(head.left() + 14.0..=head.left() + 40.0, head.bottom() - 2.0, Stroke::new(2.0, t.accent));
            }
            let x = ui.interact(egui::Rect::from_center_size(head.right_center() - vec2(16.0, 0.0), vec2(20.0, 20.0)), egui::Id::unique(("close-pane", i)), Sense::click());
            x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close this side"));
            if x.hovered() {
                ui.painter().rect_filled(x.rect, CornerRadius::same(5), t.hover);
            }
            ui.painter().text(x.rect.center(), Align2::CENTER_CENTER, icon::X, FontId::proportional(12.0), t.text_dim);
            if x.on_hover_text("Close this side").clicked() {
                // The other one stays.
                self.actions.push(Action::ClosePane { right: i == 1 });
            }
            let mut u = part(ui, ("pane", i), body);
            let cfg = self.shown_config(&ctx);
            self.show_doc(&mut u, &cfg);
            self.drawing_other = false;
            if away {
                self.swap_panes();
            }
        }
        ui.allocate_rect(area, Sense::hover());
    }
}
