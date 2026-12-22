//! Drawing shared by every form.

use crate::layout::{Control, Ctl};
use eframe::egui::{self, Align2, Button, FontId, Rect, ScrollArea, StrokeKind, TextEdit, UiBuilder, pos2, vec2};

pub fn frame(ui: &mut egui::Ui, rect: Rect, caption: &str) {
    let v = ui.visuals();
    let (line, back, text) = (v.widgets.noninteractive.bg_stroke, v.panel_fill, v.strong_text_color());
    ui.painter().rect_stroke(rect, 8.0, line, StrokeKind::Inside);
    if caption.is_empty() { return; }
    let galley = ui.painter().layout_no_wrap(caption.into(), FontId::proportional(13.0), text);
    let at = pos2(rect.left() + 12.0, rect.top() - galley.size().y / 2.0);
    ui.painter().rect_filled(Rect::from_min_size(at, galley.size()).expand2(vec2(5.0, 0.0)), 0.0, back);
    ui.painter().galley(at, galley, text);
}

pub fn label(ui: &mut egui::Ui, rect: Rect, caption: &str) {
    let color = ui.visuals().text_color();
    ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, caption, FontId::proportional(13.0), color);
}

pub fn sunken(ui: &mut egui::Ui, rect: Rect) {
    let v = ui.visuals();
    let (fill, line) = (v.extreme_bg_color, v.widgets.noninteractive.bg_stroke);
    ui.painter().rect(rect, 6.0, fill, line, StrokeKind::Inside);
}

/// Draws inside `rect` and nowhere else.
pub fn inside<R>(ui: &mut egui::Ui, rect: Rect, enabled: bool, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
        ui.set_clip_rect(ui.clip_rect().intersect(rect.expand(2.0)));
        if !enabled { ui.disable(); }
        add(ui)
    }).inner
}

pub fn combo(ui: &mut egui::Ui, c: &Control, rect: Rect, enabled: bool, about: &str, shown: &str, list: impl FnOnce(&mut egui::Ui)) {
    inside(ui, rect, enabled, |ui| {
        ui.spacing_mut().interact_size.y = rect.height();
        let combo = egui::ComboBox::from_id_salt(&c.name).width(rect.width()).truncate().selected_text(shown).show_ui(ui, list);
        combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, format!("{about}: {shown}")));
    });
}

/// A control that was added in the Designer and has no code yet. Says whether a button was clicked.
pub fn plain(ui: &mut egui::Ui, c: &Control, rect: Rect) -> bool {
    match c.kind {
        Ctl::Frame => frame(ui, rect, &c.caption),
        Ctl::Label => label(ui, rect, &c.caption),
        Ctl::Button => return ui.put(rect, Button::new(&c.caption).truncate()).clicked(),
        Ctl::TextBox => { ui.put(rect, TextEdit::singleline(&mut String::new()).id_salt(&c.name).hint_text(&c.caption)); }
        Ctl::ComboBox => combo(ui, c, rect, true, &c.name, &c.caption, |_| {}),
        Ctl::CheckBox => inside(ui, rect, true, |ui| { ui.checkbox(&mut false, &c.caption); }),
        Ctl::ListBox => {
            sunken(ui, rect);
            inside(ui, rect.shrink(6.0), true, |ui| { ScrollArea::vertical().id_salt(&c.name).show(ui, |ui| ui.label(&c.caption)); });
        }
    }
    false
}
