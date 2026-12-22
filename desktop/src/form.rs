//! The provider form: the one place to manage KeyCode's providers.

use crate::layout::{CONTROLS, Control, Ctl, FORM_SIZE};
use crate::provider::{KeySource, Kind, ProviderForm};
use crate::store;
use eframe::egui::{self, Align2, Button, Color32, FontId, Rect, RichText, ScrollArea, Stroke, StrokeKind, TextEdit, UiBuilder, ViewportCommand, pos2, vec2};
use std::path::PathBuf;

pub const STATUS_HEIGHT: f32 = 32.0;

/// What the main window has to act on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Outcome { Nothing, Saved, Close, SavedAndClose }

pub struct FormWindow {
    pub form: ProviderForm,
    saved: ProviderForm,
    home: PathBuf,
    /// The provider shown on the right. Not the same as the active one.
    current: usize,
    show_key: bool,
    new_model: String,
    message: String,
    asking_to_close: bool,
    outcome: Outcome,
}

impl FormWindow {
    pub fn new(home: PathBuf) -> Self {
        let mut window = Self {
            form: ProviderForm::default(), saved: ProviderForm::default(), home, current: 0,
            show_key: false, new_model: String::new(), message: String::new(),
            asking_to_close: false, outcome: Outcome::Nothing,
        };
        window.reload();
        window
    }

    /// Reads KeyCode's files again, dropping anything unsaved.
    pub fn reload(&mut self) {
        let name = self.form.providers.get(self.current).map(|p| p.id.clone());
        self.message.clear();
        self.new_model.clear();
        self.asking_to_close = false;
        self.form = store::load(&self.home).unwrap_or_else(|e| {
            self.message = e;
            ProviderForm::default()
        });
        self.saved = self.form.clone();
        self.current = self.form.providers.iter().position(|p| Some(&p.id) == name.as_ref())
            .or(self.form.active).unwrap_or(0);
    }

    fn save(&mut self) -> bool {
        match store::save(&self.home, &self.form, &self.saved) {
            Ok(()) => {
                self.reload();
                self.message = "Saved".into();
                self.outcome = Outcome::Saved;
                true
            }
            Err(e) => { self.message = e; false }
        }
    }

    /// The latest message, or which provider is active when there is none.
    fn status(&self) -> String {
        if !self.message.is_empty() { return self.message.clone(); }
        format!("Active: {}", self.form.active().map_or("none", |p| p.id.as_str()))
    }

    /// The code-behind: one arm per button in layout.rs.
    fn click(&mut self, name: &str) {
        let i = self.current;
        self.message.clear();
        match name {
            "cmdUse" => self.form.select(i),
            "cmdAdd" => self.current = self.form.add(),
            "cmdRemove" => match self.form.providers.get(i) {
                Some(p) if p.preset().is_some() => self.message = format!("{} is built in and can't be removed", p.id),
                _ => self.form.remove(i),
            },
            "cmdPrev" => self.form.cycle_model(i, -1),
            "cmdNext" => self.form.cycle_model(i, 1),
            "cmdDelModel" => self.form.remove_model(i),
            "cmdAddModel" => {
                if self.new_model.trim().is_empty() {
                    self.message = "Type a model name first".into();
                } else {
                    let name = std::mem::take(&mut self.new_model);
                    self.form.add_model(i, &name);
                }
            }
            "cmdSave" => { self.save(); }
            "cmdRevert" => { self.form = self.saved.clone(); self.message = "Back to the last save".into(); }
            other => self.message = format!("{other}_Click has no code yet"),
        }
        self.current = self.current.min(self.form.providers.len().saturating_sub(1));
    }

    fn control(&mut self, ui: &mut egui::Ui, c: &Control, rect: Rect) {
        match c.kind {
            Ctl::Frame => {
                let v = ui.visuals();
                let (line, back, text) = (v.widgets.noninteractive.bg_stroke, v.panel_fill, v.strong_text_color());
                let galley = ui.painter().layout_no_wrap(c.caption.into(), FontId::proportional(13.0), text);
                let at = pos2(rect.left() + 12.0, rect.top() - galley.size().y / 2.0);
                ui.painter().rect_stroke(rect, 8.0, line, StrokeKind::Inside);
                ui.painter().rect_filled(Rect::from_min_size(at, galley.size()).expand2(vec2(5.0, 0.0)), 0.0, back);
                ui.painter().galley(at, galley, text);
            }
            Ctl::Label => {
                let color = ui.visuals().text_color();
                ui.painter().text(rect.left_center(), Align2::LEFT_CENTER, c.caption, FontId::proportional(13.0), color);
            }
            Ctl::Button => {
                let button = if c.name == "cmdSave" {
                    Button::new(RichText::new(c.caption).color(Color32::WHITE)).fill(ui.visuals().selection.bg_fill)
                } else {
                    Button::new(c.caption)
                };
                if ui.put(rect, button).clicked() { self.click(c.name); }
            }
            Ctl::TextBox => self.text_box(ui, c, rect),
            Ctl::ComboBox => self.combo_box(ui, c, rect),
            Ctl::CheckBox => self.check_box(ui, c, rect),
            Ctl::ListBox => self.list_box(ui, c, rect),
        }
    }

    fn text_box(&mut self, ui: &mut egui::Ui, c: &Control, rect: Rect) {
        let edit = |text: &mut String, hint: &str, hide: bool, ui: &mut egui::Ui| {
            ui.put(rect, TextEdit::singleline(text).id_salt(c.name).hint_text(hint).password(hide)
                .align(Align2::LEFT_CENTER))
        };
        if c.name == "txtModel" {
            let r = edit(&mut self.new_model, "new model name", false, ui);
            if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) { self.click("cmdAddModel"); }
            return;
        }
        let show = self.show_key;
        let Some(p) = self.form.providers.get_mut(self.current) else { return };
        let changed = match c.name {
            "txtId" => ui.add_enabled_ui(p.preset().is_none(), |ui| edit(&mut p.id, "name", false, ui).changed()).inner,
            "txtKey" => {
                let (hint, open) = match &p.key_source {
                    _ if p.is_local() => ("not needed".into(), false),
                    // KeyCode reads these first, so a key typed here would do nothing.
                    Some(KeySource::Env(name)) => (format!("set by {name}"), false),
                    Some(KeySource::Settings) => ("set in settings.json".into(), false),
                    Some(KeySource::Stored) => ("saved, type to replace".into(), true),
                    Some(KeySource::Helper) => ("from a helper, type to replace".into(), true),
                    None => ("required".into(), true),
                };
                ui.add_enabled_ui(open, |ui| edit(&mut p.new_key, &hint, !show, ui).changed()).inner
            }
            "txtUrl" => {
                let hint = p.preset().map_or("https://...", |b| b.base_url.as_str());
                let mut url = p.base_url.clone().unwrap_or_default();
                let changed = edit(&mut url, hint, false, ui).changed();
                if changed { p.base_url = (!url.is_empty()).then_some(url); }
                changed
            }
            _ => { edit(&mut String::new(), c.name, false, ui); false }
        };
        if changed { self.form.dirty = true; self.message.clear(); }
    }

    fn combo_box(&mut self, ui: &mut egui::Ui, c: &Control, rect: Rect) {
        let Some(p) = self.form.providers.get_mut(self.current).filter(|_| c.name == "cboKind") else { return };
        let mut kind = p.kind;
        let shown = p.preset().map_or(kind.label(), |b| b.display_name.as_str());
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            if p.preset().is_some() { ui.disable(); }
            ui.spacing_mut().interact_size.y = rect.height();
            let combo = egui::ComboBox::from_id_salt(c.name).width(rect.width()).truncate().selected_text(shown)
                .show_ui(ui, |ui| for k in Kind::ALL { ui.selectable_value(&mut kind, k, k.label()); });
            // Read out by screen readers; the caption beside it only says "Name".
            combo.response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, format!("Provider kind {shown}")));
        });
        if p.kind != kind { p.kind = kind; self.form.dirty = true; }
    }

    fn check_box(&mut self, ui: &mut egui::Ui, c: &Control, rect: Rect) {
        // KeyCode works out "local" from the endpoint, so this one only reports it.
        let mut local = self.form.providers.get(self.current).is_some_and(|p| p.is_local());
        let builder = UiBuilder::new().max_rect(rect).layout(egui::Layout::left_to_right(egui::Align::Center));
        ui.scope_builder(builder, |ui| match c.name {
            "chkShow" => { ui.checkbox(&mut self.show_key, c.caption); }
            "chkLocal" => { ui.add_enabled(false, egui::Checkbox::new(&mut local, c.caption)); }
            _ => { ui.checkbox(&mut false, c.caption); }
        });
    }

    fn list_box(&mut self, ui: &mut egui::Ui, c: &Control, rect: Rect) {
        let v = ui.visuals();
        let (fill, line) = (v.extreme_bg_color, v.widgets.noninteractive.bg_stroke);
        ui.painter().rect(rect, 5.0, fill, line, StrokeKind::Inside);
        let rows: Vec<(String, bool)> = match c.name {
            "lstProviders" => self.form.providers.iter().enumerate().map(|(i, p)| {
                let status = if p.is_local() { "local" } else if p.has_key() { "key set" } else { "key missing" };
                (format!("    {}\n      {status}", p.id), i == self.current)
            }).collect(),
            "lstModels" => self.form.providers.get(self.current).map_or(vec![], |p| {
                p.models.iter().enumerate().map(|(i, m)| (m.clone(), i == p.selected_model)).collect()
            }),
            _ => vec![],
        };
        let mut picked = None;
        ui.scope_builder(UiBuilder::new().max_rect(rect.shrink(4.0)), |ui| {
            ScrollArea::vertical().id_salt(c.name).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                if c.name == "lstProblems" {
                    let problems = self.form.validate();
                    for p in &problems { ui.colored_label(ui.visuals().error_fg_color, p); }
                    if problems.is_empty() {
                        if let Some(p) = self.form.active() {
                            ui.label(format!("Ready: {} with {}", p.id, p.model().unwrap_or_default()));
                        }
                    }
                }
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                    for (i, (text, on)) in rows.into_iter().enumerate() {
                        let row = ui.selectable_label(on, text);
                        if c.name == "lstProviders" && Some(i) == self.form.active {
                            // Drawn, not typed: the default font has no triangle.
                            let (x, y) = (row.rect.left() + 6.0, row.rect.top() + 6.0);
                            let points = vec![pos2(x, y), pos2(x + 8.0, y + 4.5), pos2(x, y + 9.0)];
                            let color = if on { Color32::WHITE } else { ui.visuals().text_color() };
                            ui.painter().add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
                        }
                        if row.clicked() { picked = Some(i); }
                    }
                });
            });
        });
        match (c.name, picked) {
            ("lstProviders", Some(i)) => { self.current = i; self.message.clear(); }
            ("lstModels", Some(i)) => {
                let p = &mut self.form.providers[self.current];
                if p.selected_model != i { p.selected_model = i; self.form.dirty = true; }
            }
            _ => {}
        }
    }

    /// The window's X lands here. Unsaved changes hold the window open and ask.
    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.form.dirty {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.asking_to_close = true;
            } else {
                self.outcome = Outcome::Close;
            }
        }
        if !self.asking_to_close { return; }
        let (mut close, mut cancel) = (false, false);
        let modal = egui::Modal::new(egui::Id::unique("close")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("Save your changes?");
            ui.add_space(6.0);
            ui.label("Your provider changes aren't saved yet.");
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button("Save and close").clicked() { if self.save() { close = true } else { cancel = true } }
                if ui.button("Discard").clicked() { close = true; }
                if ui.button("Cancel").clicked() { cancel = true; }
            });
        });
        if close {
            self.asking_to_close = false;
            self.outcome = if self.outcome == Outcome::Saved { Outcome::SavedAndClose } else { Outcome::Close };
        } else if cancel || modal.should_close() {
            self.asking_to_close = false;
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Outcome {
        let origin = ui.max_rect().min;
        ui.painter().rect_filled(ui.max_rect(), 0.0, ui.visuals().panel_fill);
        for c in CONTROLS {
            let at = origin + vec2(c.left as f32, c.top as f32);
            self.control(ui, c, Rect::from_min_size(at, vec2(c.width as f32, c.height as f32)));
        }
        let (w, h) = (FORM_SIZE.0 as f32, FORM_SIZE.1 as f32);
        let bar = Rect::from_min_size(origin + vec2(0.0, h), vec2(w, STATUS_HEIGHT));
        let v = ui.visuals();
        let (line, text): (Stroke, Color32) = (v.widgets.noninteractive.bg_stroke, v.text_color());
        ui.painter().hline(bar.x_range(), bar.top(), line);
        let right = if self.form.dirty { "Unsaved changes" } else { "" };
        ui.painter().text(bar.right_center() - vec2(12.0, 0.0), Align2::RIGHT_CENTER, right, FontId::proportional(13.0), text);
        let left = Rect::from_min_max(bar.min + vec2(12.0, 0.0), bar.max - vec2(130.0, 0.0));
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.scope_builder(UiBuilder::new().max_rect(left).layout(layout), |ui| {
            ui.add(egui::Label::new(self.status()).truncate());
        });
        self.handle_close(&ui.ctx().clone());
        std::mem::replace(&mut self.outcome, Outcome::Nothing)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::temp;
    use egui_kittest::{Harness, kittest::Queryable};

    type State = (FormWindow, Vec<Outcome>);

    fn open(home: PathBuf) -> Harness<'static, State> {
        Harness::builder().with_size(vec2(672.0, 496.0)).build_ui_state(|ui, (form, outcomes): &mut State| {
            let outcome = form.ui(ui);
            if outcome != Outcome::Nothing { outcomes.push(outcome); }
        }, (FormWindow::new(home), vec![]))
    }
    fn press_x(h: &mut Harness<'static, State>) {
        h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
        h.step();
        h.input_mut().viewports.get_mut(&egui::ViewportId::ROOT).unwrap().events.clear();
        h.run();
    }
    fn click(h: &mut Harness<'static, State>, label: &str) {
        h.get_by_label(label).click();
        h.run();
    }

    #[test]
    fn choosing_a_provider_writes_keycode_settings() {
        let home = temp("form-save");
        let mut h = open(home.clone());
        h.get_by_label("Active: none");
        h.get_by_label_contains("ollama\n").click();
        h.run();
        click(&mut h, "Use this provider");
        h.get_by_label("Active: ollama");
        click(&mut h, "Next");
        click(&mut h, "Save");
        assert_eq!(h.state().1, [Outcome::Saved], "{}", h.state().0.message);
        let settings = store::read_object(&home.join("settings.json")).unwrap();
        assert_eq!((settings["provider"].as_str(), settings["model"].as_str()), (Some("ollama"), Some("qwen3-coder")));
    }

    #[test]
    fn x_asks_only_when_there_are_unsaved_changes() {
        let mut h = open(temp("form-close"));
        press_x(&mut h);
        assert_eq!(h.state().1, [Outcome::Close]);
        click(&mut h, "Add");
        press_x(&mut h);
        click(&mut h, "Cancel");
        assert_eq!(h.state().1, [Outcome::Close]);
        press_x(&mut h);
        click(&mut h, "Discard");
        assert_eq!(h.state().1, [Outcome::Close, Outcome::Close]);
        press_x(&mut h);
        click(&mut h, "Save and close");
        assert_eq!(h.state().1.last(), Some(&Outcome::SavedAndClose));
    }

    #[test]
    fn built_in_providers_stay() {
        let mut h = open(temp("form-remove"));
        let count = h.state().0.form.providers.len();
        h.state_mut().0.click("cmdRemove");
        h.run();
        assert_eq!(h.state().0.form.providers.len(), count);
        click(&mut h, "Add");
        h.state_mut().0.click("cmdRemove");
        h.run();
        assert_eq!(h.state().0.form.providers.len(), count);
    }
}
