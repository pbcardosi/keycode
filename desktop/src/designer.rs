//! The form designer: drag KeyCode's own controls around and save where they go.

use crate::app::App;
use crate::form::{FormWindow, STATUS_HEIGHT};
use crate::layout::{self, Anchor, Control, Ctl, Form, Layout};
use eframe::egui::{self, Button, Color32, DragValue, Key, Modifiers, Panel, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Vec2, ViewportBuilder, ViewportCommand, ViewportId, pos2, vec2};
use std::{path::PathBuf, sync::Arc};

const GRID: f32 = 8.0;
const HANDLE: f32 = 12.0;

struct Document {
    form: Form,
    path: Option<PathBuf>,
    layout: Layout,
    saved: Layout,
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    selected: Option<usize>,
}

struct Drag { resize: bool, from: Pos2, before: Layout, moving: Vec<usize> }

pub struct Designer {
    documents: [Document; 2],
    open: usize,
    drag: Option<Drag>,
    /// The layout when the current run of typing began, so it undoes in one step.
    editing: Option<Layout>,
    app: App,
    providers: FormWindow,
    preview: bool,
    message: String,
    asking_to_close: bool,
    may_close: bool,
}

fn title(form: Form) -> &'static str {
    match form { Form::Main => "Main", Form::Providers => "Providers" }
}

fn snap(v: f32) -> i32 { ((v / GRID).round() * GRID) as i32 }

impl Document {
    fn new(form: Form, path: Option<PathBuf>) -> (Self, Option<String>) {
        let (layout, problem) = match path.as_deref().map(layout::read) {
            Some(Ok(layout)) => (layout, None),
            Some(Err(e)) => (form.built_in(), Some(e)),
            None => (form.built_in(), Some("Run the Designer from the KeyCode folder to be able to save".into())),
        };
        (Self { form, path, saved: layout.clone(), layout, undo: vec![], redo: vec![], selected: None }, problem)
    }

    fn dirty(&self) -> bool { self.layout != self.saved }

    fn record(&mut self, before: Layout) {
        if before == self.layout { return; }
        self.undo.push(before);
        self.redo.clear();
    }

    fn step(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(layout) = from.pop() {
            to.push(std::mem::replace(&mut self.layout, layout));
            self.selected = self.selected.filter(|&i| i < self.layout.controls.len());
        }
    }

    /// KeyCode's own controls. Their names connect them to the code.
    fn built_in(&self, name: &str) -> bool {
        self.form.original().controls.iter().any(|c| c.name == name)
    }

    fn missing(&self) -> Vec<Control> {
        let mut all = self.form.original().controls;
        all.retain(|c| self.layout.controls.iter().all(|x| x.name != c.name));
        all
    }

    fn insert(&mut self, c: Control) {
        // Frames go behind everything else, or they would cover it.
        let at = if c.kind == Ctl::Frame && c.name != "fraAsk" { 0 } else { self.layout.controls.len() };
        self.layout.controls.insert(at, c);
        self.selected = Some(at);
    }

    fn add(&mut self, kind: Ctl) {
        let before = self.layout.clone();
        let name = (1..).map(|n| format!("{}New{n}", kind.prefix())).find(|n| self.layout.controls.iter().all(|c| &c.name != n)).unwrap();
        let (width, height) = match kind { Ctl::Frame | Ctl::ListBox => (160, 80), Ctl::Button => (112, 32), _ => (112, 24) };
        let caption = if matches!(kind, Ctl::TextBox | Ctl::ComboBox | Ctl::ListBox) { "" } else { &name };
        self.insert(Control {
            caption: caption.into(), name: name.clone(), kind, width, height, anchor: Anchor::default(),
            left: snap((self.layout.width - width) as f32 / 2.0), top: snap((self.layout.height - height) as f32 / 2.0),
        });
        self.record(before);
    }

    fn delete(&mut self) -> Option<String> {
        let i = self.selected.take()?;
        let before = self.layout.clone();
        let c = self.layout.controls.remove(i);
        self.record(before);
        self.built_in(&c.name).then(|| format!("KeyCode uses {}. Undo or \"Add back\" returns it.", c.name))
    }

    fn save(&mut self) -> Result<(), String> {
        let path = self.path.as_ref().ok_or("Run the Designer from the KeyCode folder to be able to save")?;
        let failed = |e: std::io::Error| format!("Couldn't save {}: {e}", path.display());
        let temp = path.with_extension("json.tmp");
        std::fs::write(&temp, self.layout.to_json()).map_err(failed)?;
        std::fs::rename(&temp, path).map_err(failed)?;
        self.saved = self.layout.clone();
        Ok(())
    }
}

impl Designer {
    pub fn new(ctx: &egui::Context) -> Self {
        Self::with_paths(ctx, Form::ALL.map(Form::path))
    }

    fn with_paths(ctx: &egui::Context, paths: [Option<PathBuf>; 2]) -> Self {
        let [main, providers] = paths;
        let (main, problem) = Document::new(Form::Main, main);
        let (providers, other) = Document::new(Form::Providers, providers);
        Self {
            documents: [main, providers], open: 0, drag: None, editing: None, app: App::sample(ctx),
            providers: FormWindow::new("/nonexistent/keycode-designer".into()), preview: false,
            message: problem.or(other).unwrap_or_default(), asking_to_close: false, may_close: false,
        }
    }

    fn doc(&mut self) -> &mut Document { &mut self.documents[self.open] }

    fn save(&mut self) -> bool {
        for d in self.documents.iter_mut().filter(|d| d.dirty()) {
            if let Err(e) = d.save() { self.message = e; return false; }
        }
        self.message = "Saved. KeyCode shows the new layout within a second, or when you next start it.".into();
        true
    }

    /// The form with sample content, exactly as KeyCode draws it.
    fn picture(&mut self, ui: &mut egui::Ui, area: Rect) {
        let layout = self.doc().layout.clone();
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(area));
            match self.documents[self.open].form {
                Form::Main => self.app.draw(ui, area, &layout),
                Form::Providers => {
                    self.providers.live.show(Arc::new(layout));
                    self.providers.ui(ui);
                }
            }
        });
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let mut size = self.doc().layout.size();
        let form = size;
        if self.doc().form == Form::Providers { size.y += STATUS_HEIGHT; }
        let (outer, _) = ui.allocate_exact_size(size + Vec2::splat(48.0), Sense::hover());
        let area = Rect::from_min_size(outer.min + Vec2::splat(24.0), size);
        ui.painter().rect_filled(area, 0.0, ui.visuals().panel_fill);
        self.picture(ui, area);
        ui.painter().rect_stroke(area, 0.0, ui.visuals().widgets.noninteractive.bg_stroke, StrokeKind::Outside);
        let dot = ui.visuals().weak_text_color().gamma_multiply(0.7);
        let seen = area.intersect(ui.clip_rect());
        let (step, first) = (GRID * 2.0, ((seen.min - area.min) / (GRID * 2.0)).floor() * (GRID * 2.0));
        let mut y = first.y;
        while area.top() + y < seen.bottom() {
            let mut x = first.x;
            while area.left() + x < seen.right() {
                ui.painter().circle_filled(area.min + vec2(x, y), 0.9, dot);
                x += step;
            }
            y += step;
        }
        // Sits on top of the whole picture, so the sample controls never get the mouse.
        let hand = ui.interact(area, ui.scope_id().with("canvas"), Sense::click_and_drag());
        hand.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Form"));
        self.mouse(ui, &hand, area, form);
        self.outline(ui, area);
    }

    fn handle(c: &Control) -> Rect {
        Rect::from_center_size(pos2((c.left + c.width) as f32, (c.top + c.height) as f32), Vec2::splat(HANDLE))
    }

    fn mouse(&mut self, ui: &egui::Ui, hand: &egui::Response, area: Rect, form: Vec2) {
        let doc = &mut self.documents[self.open];
        let to_form = |p: Pos2| (p - area.min).to_pos2();
        let on_handle = |doc: &Document, p| doc.selected.is_some_and(|i| Self::handle(&doc.layout.controls[i]).expand(3.0).contains(p));
        let pressed = ui.input(|i| i.pointer.primary_pressed()) && hand.contains_pointer();
        if pressed && let Some(p) = ui.input(|i| i.pointer.interact_pos()).map(to_form) {
            ui.ctx().memory_mut(|m| if let Some(id) = m.focused() { m.surrender_focus(id) });
            let resize = on_handle(doc, p);
            if !resize { doc.selected = doc.layout.at(p); }
            if let Some(i) = doc.selected {
                let all = &doc.layout.controls;
                let c = &all[i];
                // A frame takes along what sits inside it.
                let inside = |d: &Control| c.kind == Ctl::Frame && d.left >= c.left && d.top >= c.top
                    && d.left + d.width <= c.left + c.width && d.top + d.height <= c.top + c.height;
                let moving = (0..all.len()).filter(|&k| k == i || (!resize && inside(&all[k]))).collect();
                self.drag = Some(Drag { resize, from: p, before: doc.layout.clone(), moving });
            }
        }
        if let (Some(drag), Some(i)) = (&self.drag, doc.selected) {
            if let Some(p) = ui.input(|i| i.pointer.interact_pos()).map(to_form) {
                let by = p - drag.from;
                let was = &drag.before.controls[i];
                if drag.resize {
                    let c = &mut doc.layout.controls[i];
                    c.width = (snap((was.left + was.width) as f32 + by.x) - was.left).max(GRID as i32);
                    c.height = (snap((was.top + was.height) as f32 + by.y) - was.top).max(GRID as i32);
                } else {
                    // A click with a small wobble must not move anything.
                    let along = |at: i32, len: i32, by: f32, max: f32| {
                        if by.abs() < GRID / 2.0 { 0 } else { snap(at as f32 + by).clamp(0, (max as i32 - len).max(0)) - at }
                    };
                    let (dx, dy) = (along(was.left, was.width, by.x, form.x), along(was.top, was.height, by.y, form.y));
                    for &k in &drag.moving {
                        doc.layout.controls[k].left = drag.before.controls[k].left + dx;
                        doc.layout.controls[k].top = drag.before.controls[k].top + dy;
                    }
                }
            }
            if !ui.input(|i| i.pointer.primary_down()) && let Some(drag) = self.drag.take() { doc.record(drag.before); }
        }
        if let Some(p) = hand.hover_pos().map(to_form) {
            let icon = if on_handle(doc, p) { egui::CursorIcon::ResizeNwSe } else if doc.layout.at(p).is_some() { egui::CursorIcon::Move } else { egui::CursorIcon::Default };
            ui.ctx().set_cursor_icon(icon);
        }
    }

    fn outline(&self, ui: &egui::Ui, area: Rect) {
        let doc = &self.documents[self.open];
        let Some(c) = doc.selected.and_then(|i| doc.layout.controls.get(i)) else { return };
        let accent = ui.visuals().selection.bg_fill;
        let rect = Rect::from_min_size(area.min + vec2(c.left as f32, c.top as f32), vec2(c.width as f32, c.height as f32));
        ui.painter().rect_stroke(rect, 3.0, Stroke::new(2.0, accent), StrokeKind::Outside);
        let handle = Self::handle(c).translate(area.min.to_vec2());
        ui.painter().circle(handle.center(), HANDLE / 2.0, accent, Stroke::new(2.0, Color32::WHITE));
    }

    fn keys(&mut self, ctx: &egui::Context) {
        // Typing in a property box must not move or delete controls.
        if ctx.memory(|m| m.focused().is_some()) || self.asking_to_close { return; }
        let (mut by, mut delete) = ((0, 0), false);
        ctx.input_mut(|i| {
            for (key, step) in [(Key::ArrowLeft, (-1, 0)), (Key::ArrowRight, (1, 0)), (Key::ArrowUp, (0, -1)), (Key::ArrowDown, (0, 1))] {
                let n = i.count_and_consume_key(Modifiers::NONE, key) as i32;
                by = (by.0 + step.0 * n, by.1 + step.1 * n);
            }
            delete = i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace);
        });
        let doc = self.doc();
        if by != (0, 0) && let Some(i) = doc.selected {
            let before = doc.layout.clone();
            let c = &mut doc.layout.controls[i];
            (c.left, c.top) = ((c.left + by.0).max(0), (c.top + by.1).max(0));
            doc.record(before);
        }
        if delete && let Some(m) = doc.delete() { self.message = m; }
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let hit = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        if hit(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) || hit(Modifiers::COMMAND, Key::Y) { self.doc().step(false); }
        if hit(Modifiers::COMMAND, Key::Z) { self.doc().step(true); }
        if hit(Modifiers::COMMAND, Key::S) { self.save(); }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for (i, d) in self.documents.iter().enumerate() {
                let name = format!("{}{}", title(d.form), if d.dirty() { " *" } else { "" });
                if ui.selectable_label(i == self.open, name).clicked() { self.open = i; self.drag = None; }
            }
            ui.separator();
            let save = Button::new(RichText::new("Save").color(Color32::WHITE)).fill(ui.visuals().selection.bg_fill);
            if ui.add_enabled(self.documents.iter().any(Document::dirty), save).clicked() { self.save(); }
            let doc = self.doc();
            if ui.add_enabled(!doc.undo.is_empty(), Button::new("Undo")).clicked() { doc.step(true); }
            if ui.add_enabled(!doc.redo.is_empty(), Button::new("Redo")).clicked() { doc.step(false); }
            if ui.button("Preview").on_hover_text("Open the form in a window you can resize").clicked() { self.preview = true; }
        });
    }

    fn toolbox(&mut self, ui: &mut egui::Ui) {
        ui.strong("Toolbox");
        for kind in Ctl::ALL {
            if ui.add_sized(vec2(ui.available_width(), 30.0), Button::new(format!("{kind:?}"))).clicked() { self.doc().add(kind); }
        }
        let missing = self.doc().missing();
        if missing.is_empty() { return; }
        ui.add_space(12.0);
        ui.strong("Add back");
        for c in missing {
            if ui.add_sized(vec2(ui.available_width(), 30.0), Button::new(&c.name)).clicked() {
                let before = self.doc().layout.clone();
                self.doc().insert(c);
                self.doc().record(before);
            }
        }
    }

    fn properties(&mut self, ui: &mut egui::Ui) {
        let doc = &mut self.documents[self.open];
        let before = doc.layout.clone();
        let fixed = doc.selected.is_some_and(|i| doc.built_in(&doc.layout.controls[i].name));
        let Layout { caption, width, height, controls } = &mut doc.layout;
        let taken: Vec<String> = controls.iter().map(|c| c.name.clone()).collect();
        let (mut delete, mut problem) = (false, None);
        ui.strong("Properties");
        let number = |ui: &mut egui::Ui, name: &str, value: &mut i32, min: i32| {
            let l = ui.label(name);
            ui.add(DragValue::new(value).range(min..=4000)).labelled_by(l.id);
            ui.end_row();
        };
        let words = |ui: &mut egui::Ui, name: &str, value: &mut String, enabled: bool| {
            let l = ui.label(name);
            let r = ui.add_enabled(enabled, TextEdit::singleline(value).id_salt(name).desired_width(150.0)).labelled_by(l.id);
            ui.end_row();
            r
        };
        match doc.selected.and_then(|i| controls.get_mut(i).map(|c| (i, c))) {
            Some((i, c)) => {
                egui::Grid::new(("control", i)).num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    let old = c.name.clone();
                    if words(ui, "Name", &mut c.name, !fixed).changed() {
                        let ok = c.name.starts_with(|x: char| x.is_ascii_alphabetic()) && c.name.chars().all(|x| x.is_ascii_alphanumeric() || x == '_');
                        if !ok || taken.contains(&c.name) {
                            problem = Some(format!("\"{}\" can't be used: names must be unique letters, digits and _", c.name));
                            c.name = old;
                        }
                    }
                    ui.label("Type"); ui.label(format!("{:?}", c.kind)); ui.end_row();
                    words(ui, "Caption", &mut c.caption, true);
                    number(ui, "Left", &mut c.left, 0);
                    number(ui, "Top", &mut c.top, 0);
                    number(ui, "Width", &mut c.width, 8);
                    number(ui, "Height", &mut c.height, 8);
                });
                ui.add_space(8.0);
                ui.strong("When the window is resized");
                let a = &mut c.anchor;
                for (on, text) in [(&mut a.left, "Stay with the left edge"), (&mut a.top, "Stay with the top edge"), (&mut a.right, "Stay with the right edge"), (&mut a.bottom, "Stay with the bottom edge")] {
                    ui.checkbox(on, text);
                }
                ui.weak("Two opposite edges make it stretch.");
                ui.add_space(8.0);
                delete = ui.button("Delete control").clicked();
                if c.name == "fraAsk" { ui.weak("Only shows when KeyCode needs an answer."); }
            }
            None => {
                egui::Grid::new("form").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |ui| {
                    words(ui, "Caption", caption, true);
                    number(ui, "Width", width, 320);
                    number(ui, "Height", height, 240);
                });
                ui.add_space(8.0);
                ui.weak("Click a control to edit it. Drag to move it, or pull its round handle to resize it. Arrow keys nudge.");
            }
        }
        if doc.layout != before { self.editing.get_or_insert(before); }
        // One undo step per edit: wait until the box or slider is let go.
        let busy = ui.ctx().memory(|m| m.focused().is_some()) || ui.input(|i| i.pointer.any_down());
        if !busy && let Some(before) = self.editing.take() { doc.record(before); }
        if delete { problem = doc.delete(); }
        if let Some(problem) = problem { self.message = problem; }
    }

    fn preview_window(&mut self, ctx: &egui::Context) {
        if !self.preview { return; }
        let providers = self.documents[self.open].form == Form::Providers;
        let layout_size = layout_size(&self.documents[self.open], providers);
        let builder = ViewportBuilder::default().with_title(format!("{} (preview)", self.documents[self.open].layout.caption))
            .with_inner_size(layout_size).with_resizable(!providers);
        let close = ctx.show_viewport_immediate(ViewportId::from_hash_of("preview"), builder, |ui, class| {
            if class == egui::ViewportClass::EmbeddedWindow { ui.set_min_size(layout_size); }
            let area = ui.max_rect();
            ui.painter().rect_filled(area, 0.0, ui.visuals().panel_fill);
            self.picture(ui, area);
            ui.interact(area, ui.scope_id().with("shield"), Sense::click_and_drag());
            ui.input(|i| i.viewport().close_requested())
        });
        if close { self.preview = false; }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        let dirty = self.documents.iter().any(Document::dirty);
        if ctx.input(|i| i.viewport().close_requested()) && dirty && !self.may_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.asking_to_close = true;
        }
        if !self.asking_to_close { return; }
        let modal = egui::Modal::new(egui::Id::unique("close-designer")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("Save your changes?");
            ui.add_space(12.0);
            ui.horizontal(|ui| (ui.button("Save and close").clicked(), ui.button("Discard").clicked(), ui.button("Cancel").clicked())).inner
        });
        let (save, discard, cancel) = modal.inner;
        if discard || (save && self.save()) {
            self.may_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if save || discard || cancel || modal.should_close() { self.asking_to_close = false; }
    }
}

fn layout_size(d: &Document, providers: bool) -> Vec2 {
    d.layout.size() + vec2(0.0, if providers { STATUS_HEIGHT } else { 0.0 })
}

impl eframe::App for Designer {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.shortcuts(&ctx);
        self.keys(&ctx);
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(12.0);
        let room = |ui: &mut egui::Ui| ui.spacing_mut().button_padding = vec2(10.0, 6.0);
        Panel::top("bar").frame(frame).show(ui, |ui| { room(ui); self.toolbar(ui); });
        Panel::bottom("status").frame(frame).show(ui, |ui| ui.label(&self.message));
        Panel::left("toolbox").resizable(false).exact_size(140.0).frame(frame)
            .show(ui, |ui| ScrollArea::vertical().show(ui, |ui| { room(ui); self.toolbox(ui); }));
        Panel::right("properties").resizable(false).exact_size(260.0).frame(frame)
            .show(ui, |ui| ScrollArea::vertical().show(ui, |ui| self.properties(ui)));
        let back = egui::Frame::new().fill(ui.visuals().extreme_bg_color);
        egui::CentralPanel::default().frame(back).show(ui, |ui| ScrollArea::both().auto_shrink(false).show(ui, |ui| self.canvas(ui)));
        self.preview_window(&ctx);
        self.handle_close(&ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::temp;
    use egui_kittest::{Harness, kittest::Queryable};

    fn open(name: &str) -> (Harness<'static, Designer>, PathBuf) {
        let path = temp(name).join("main.json");
        std::fs::write(&path, Form::Main.original().to_json()).unwrap();
        let file = path.clone();
        let mut h = Harness::builder().with_size(vec2(1500.0, 900.0))
            .build_eframe(move |cc| Designer::with_paths(&cc.egui_ctx, [Some(file), None]));
        h.run();
        (h, path)
    }
    fn control<'a>(h: &'a Harness<'static, Designer>, name: &str) -> &'a Control {
        h.state().documents[0].layout.controls.iter().find(|c| c.name == name).unwrap()
    }
    fn drag(h: &mut Harness<'static, Designer>, from: Pos2, by: Vec2) {
        let start = h.get_by_label("Form").rect().min + from.to_vec2();
        h.drag_at(start);
        h.step();
        h.hover_at(start + by / 2.0);
        h.step();
        h.hover_at(start + by);
        h.step();
        h.drop_at(start + by);
        h.run();
    }

    #[test]
    fn drag_resize_undo_and_save() {
        let (mut h, path) = open("designer-drag");
        let was = control(&h, "cmdNew").clone();
        drag(&mut h, pos2(was.left as f32 + 20.0, was.top as f32 + 10.0), vec2(43.0, 25.0));
        assert_eq!((control(&h, "cmdNew").left, control(&h, "cmdNew").top), (was.left + 40, was.top + 24));
        let c = control(&h, "cmdNew").clone();
        drag(&mut h, pos2((c.left + c.width) as f32, (c.top + c.height) as f32), vec2(32.0, 0.0));
        assert_eq!(control(&h, "cmdNew").width, was.width + 32);
        h.get_by_label("Save").click();
        h.run();
        assert_eq!(layout::read(&path).unwrap(), h.state().documents[0].layout);
        for _ in 0..2 { h.get_by_label("Undo").click(); h.run(); }
        assert_eq!(control(&h, "cmdNew"), &was);
        assert!(h.state().app.chat.permission.is_some(), "sample controls must not react");
    }

    #[test]
    fn add_delete_and_add_back() {
        let (mut h, _) = open("designer-delete");
        h.get_by_label("CheckBox").click();
        h.run();
        assert_eq!(control(&h, "chkNew1").kind, Ctl::CheckBox);
        let send = control(&h, "cmdSend").clone();
        drag(&mut h, pos2(send.left as f32 + 10.0, send.top as f32 + 10.0), Vec2::ZERO);
        h.key_press(Key::Delete);
        h.run();
        assert!(h.state().documents[0].layout.controls.iter().all(|c| c.name != "cmdSend"));
        h.get_by_label("cmdSend").click();
        h.run();
        assert_eq!(control(&h, "cmdSend"), &send);
    }

    #[test]
    fn x_asks_when_there_are_unsaved_changes() {
        let (mut h, path) = open("designer-close");
        h.get_by_label("Button").click();
        h.run();
        h.input_mut().viewports.get_mut(&ViewportId::ROOT).unwrap().events.push(egui::ViewportEvent::Close);
        h.step();
        h.input_mut().viewports.get_mut(&ViewportId::ROOT).unwrap().events.clear();
        h.run();
        h.get_by_label("Save and close").click();
        h.run();
        assert!(h.state().may_close);
        assert!(layout::read(&path).unwrap().controls.iter().any(|c| c.name == "cmdNew1"));
    }
}
