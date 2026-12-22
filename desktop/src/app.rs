//! KeyCode's main window.

use crate::chat::{Chat, Item, Permission};
use crate::engine::{Engine, Event};
use crate::form::{FormWindow, Outcome, STATUS_HEIGHT};
use crate::controls::{self, inside};
use crate::layout::{CHECK_EVERY, Control, Form, Layout, Live};
use crate::store;
use eframe::egui::{self, Button, Color32, Key, KeyboardShortcut, Modifiers, Rect, RichText, ScrollArea, TextEdit, ViewportBuilder, ViewportCommand, ViewportId, vec2};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const MODES: [(&str, &str); 4] = [
    ("manual", "Ask before changes"), ("acceptEdits", "Allow file edits"), ("plan", "Plan only"), ("auto", "Automatic"),
];

pub struct App {
    home: PathBuf,
    recent: Vec<PathBuf>,
    folder: Option<PathBuf>,
    engine: Option<Engine>,
    pub chat: Chat,
    input: String,
    /// Why the agent isn't running.
    problem: Option<String>,
    providers: FormWindow,
    providers_open: bool,
    /// Saved providers that the running agent hasn't picked up yet.
    apply_provider: bool,
    asking_to_close: bool,
    may_close: bool,
    pub live: Live,
    /// Made-up content for the Designer, with no agent behind it.
    sample: bool,
}

impl App {
    pub fn new(home: PathBuf, folder: Option<PathBuf>, ctx: &egui::Context) -> Self {
        let state = store::read_object(&home.join("desktop.json")).unwrap_or_default();
        let recent = state.get("recent").and_then(Value::as_array).map_or(vec![], |list| {
            list.iter().filter_map(|p| p.as_str().map(PathBuf::from)).filter(|p| p.is_dir()).collect()
        });
        let mut app = Self {
            providers: FormWindow::new(home.clone()), home, recent, folder: None, engine: None,
            chat: Chat::default(), input: String::new(), problem: None, providers_open: false,
            apply_provider: false, asking_to_close: false, may_close: false,
            live: Live::new(Form::Main), sample: false,
        };
        if let Some(folder) = folder { app.open(folder, ctx); }
        app
    }

    /// Made-up content for the Designer. Nothing here starts the agent.
    pub fn sample(ctx: &egui::Context) -> Self {
        let mut app = Self::new(PathBuf::from("/nonexistent/keycode-designer"), None, ctx);
        app.sample = true;
        app.folder = Some("my-project".into());
        app.chat = Chat {
            connected: true, provider: "ollama".into(), model: "qwen3-coder".into(),
            items: vec![
                Item::User("Add a greeting script".into()),
                Item::Assistant("I'll add a small script that prints a greeting.".into()),
            ],
            permission: Some(Permission {
                id: "sample".into(), tool: "Write".into(), reason: "KeyCode asks before it changes files".into(),
                detail: "+console.log(\"hello\");".into(),
            }),
            ..Chat::default()
        };
        app
    }

    fn open(&mut self, folder: PathBuf, ctx: &egui::Context) {
        self.recent.retain(|p| *p != folder);
        self.recent.insert(0, folder.clone());
        self.recent.truncate(8);
        let mut state = serde_json::Map::new();
        state.insert("recent".into(), json!(self.recent));
        self.folder = Some(folder);
        self.start(ctx);
        if let Err(e) = store::write_object(&self.home.join("desktop.json"), &state) { self.chat.notice(e); }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let Some(folder) = &self.folder else { return };
        self.engine = None;
        self.chat = Chat::default();
        self.apply_provider = false;
        match Engine::start(folder, &self.home, ctx) {
            Ok(engine) => { self.engine = Some(engine); self.problem = None; }
            Err(e) => self.problem = Some(e),
        }
    }

    fn send(&self, message: Value) {
        if let Some(engine) = &self.engine { engine.send(message); }
    }

    fn receive(&mut self) {
        while let Some(event) = self.engine.as_ref().and_then(Engine::poll) {
            match event {
                Event::Message(m) => self.chat.apply(&m),
                Event::Stopped(why) => {
                    self.engine = None;
                    self.chat.busy = false;
                    self.chat.permission = None;
                    self.chat.question = None;
                    // The agent's own wording sends people to a terminal.
                    let provider = ["PROVIDER_AUTH", "No model provider", "No API key", "No model configured"];
                    self.problem = Some(if provider.iter().any(|p| why.contains(p)) {
                        self.show_providers();
                        "Choose a provider to start. Pick one, press Use this provider, then Save.".into()
                    } else if why.trim().is_empty() {
                        "The agent stopped.".into()
                    } else {
                        why
                    });
                }
            }
        }
        if self.apply_provider && self.chat.connected && !self.chat.busy {
            self.apply_provider = false;
            if let Some(p) = self.providers.form.active() && let Some(model) = p.model() {
                self.send(json!({"type": "model", "provider": p.id, "model": model}));
            }
        }
    }

    fn show_providers(&mut self) {
        if !self.providers_open {
            self.providers.reload();
            self.providers_open = true;
        }
    }

    fn providers_window(&mut self, ctx: &egui::Context) {
        if !self.providers_open { return; }
        let layout = self.providers.live.layout.clone();
        let size = layout.size() + vec2(0.0, STATUS_HEIGHT);
        // Controls sit at fixed positions, so the window keeps the form's size.
        let builder = ViewportBuilder::default().with_title(&layout.caption).with_inner_size(size).with_resizable(false);
        let outcome = ctx.show_viewport_immediate(ViewportId::from_hash_of("providers"), builder, |ui, class| {
            if class == egui::ViewportClass::EmbeddedWindow { ui.set_min_size(size); }
            self.providers.ui(ui)
        });
        if matches!(outcome, Outcome::Saved | Outcome::SavedAndClose) {
            if self.engine.is_some() { self.apply_provider = true } else { self.start(ctx) }
        }
        if matches!(outcome, Outcome::Close | Outcome::SavedAndClose) { self.providers_open = false; }
    }

    fn pick_folder(&mut self, ctx: &egui::Context) {
        if let Some(folder) = rfd::FileDialog::new().set_title("Open a project folder").pick_folder() {
            self.open(folder, ctx);
        }
    }

    fn submit(&mut self) {
        let prompt = self.input.trim().to_string();
        if prompt.is_empty() || !self.can_send() { return; }
        self.input.clear();
        self.chat.items.push(Item::User(prompt.clone()));
        self.chat.busy = true;
        self.send(json!({"type": "prompt", "prompt": prompt}));
    }

    fn can_send(&self) -> bool {
        (self.sample || self.engine.is_some()) && self.chat.connected && !self.chat.busy
    }

    /// Something is waiting for an answer from the user.
    fn asking(&self) -> bool {
        !self.chat.trust.is_empty() || self.chat.permission.is_some() || self.chat.question.is_some()
    }

    /// Draws the whole form at `area`. The Designer draws it the same way.
    pub fn draw(&mut self, ui: &mut egui::Ui, area: Rect, layout: &Layout) {
        let ask = layout.controls.iter().find(|c| c.name == "fraAsk").filter(|_| self.asking()).map(|c| layout.place(c, area));
        for c in &layout.controls {
            let mut rect = layout.place(c, area);
            // The conversation makes room for a question that would cover it.
            if c.name == "lstChat" && let Some(ask) = ask.filter(|a| a.intersects(rect) && a.top() > rect.top()) {
                rect.max.y = ask.top() - 8.0;
            }
            self.control(ui, c, rect);
        }
    }

    /// The code-behind: one arm per control in layouts/main.json.
    fn control(&mut self, ui: &mut egui::Ui, c: &Control, rect: Rect) {
        let (idle, connected) = (!self.chat.busy, self.chat.connected);
        let button = |ui: &mut egui::Ui, enabled: bool, text: &str| {
            inside(ui, rect, enabled, |ui| ui.add_sized(rect.size(), Button::new(text).truncate()).clicked())
        };
        match c.name.as_str() {
            "cmdFolder" => {
                let name = self.folder.as_deref().map_or(c.caption.clone(), folder_name);
                if button(ui, idle, &name) { self.pick_folder(&ui.ctx().clone()); }
            }
            "cmdNew" => if button(ui, idle && connected, &c.caption) { self.send(json!({"type": "new"})); },
            "cmdProviders" => {
                let name = if connected { format!("{} / {}", self.chat.provider, self.chat.model) } else { c.caption.clone() };
                if button(ui, true, &name) { self.show_providers(); }
            }
            "cboChats" => self.chat_list(ui, c, rect, idle && connected),
            "cboMode" => self.mode_list(ui, c, rect, idle && connected),
            "lstChat" => {
                controls::sunken(ui, rect);
                inside(ui, rect.shrink(12.0), true, |ui| self.conversation(ui));
            }
            "fraAsk" => if self.asking() {
                controls::sunken(ui, rect);
                inside(ui, rect.shrink(12.0), true, |ui| {
                    ScrollArea::vertical().id_salt("ask").auto_shrink(false).show(ui, |ui| {
                        ui.spacing_mut().button_padding = vec2(10.0, 6.0);
                        let room = rect.height() - 24.0;
                        if !self.chat.trust.is_empty() { self.trust_panel(ui, room) }
                        else if let Some(p) = self.chat.permission.clone() { self.permission_panel(ui, &p, room) }
                        else { self.question_panel(ui) }
                    });
                });
            },
            "txtPrompt" => self.prompt(ui, c, rect),
            "cmdSend" => if self.chat.busy {
                if button(ui, true, "Stop") { self.send(json!({"type": "stop"})); }
            } else {
                let send = Button::new(RichText::new(&c.caption).color(Color32::WHITE)).fill(ui.visuals().selection.bg_fill);
                if inside(ui, rect, self.can_send(), |ui| ui.add_sized(rect.size(), send).clicked()) { self.submit(); }
            },
            _ => if controls::plain(ui, c, rect) { self.chat.notice(format!("{}_Click has no code yet", c.name)); },
        }
    }

    fn chat_list(&self, ui: &mut egui::Ui, c: &Control, rect: Rect, enabled: bool) {
        let name = |s: &crate::chat::Session| if s.name.is_empty() { "Untitled".into() } else { s.name.clone() };
        let current = self.chat.sessions.iter().find(|s| s.id == self.chat.session).map_or("This chat".into(), name);
        controls::combo(ui, c, rect, enabled, "Chats", &current, |ui| {
            for s in &self.chat.sessions {
                if ui.selectable_label(s.id == self.chat.session, name(s)).clicked() {
                    self.send(json!({"type": "resume", "id": s.id}));
                }
            }
        });
    }

    fn mode_list(&self, ui: &mut egui::Ui, c: &Control, rect: Rect, enabled: bool) {
        let mode = if self.chat.mode.is_empty() { MODES[0].0 } else { &self.chat.mode };
        let shown = MODES.iter().find(|m| m.0 == mode).map_or(mode, |m| m.1);
        controls::combo(ui, c, rect, enabled, "Permissions", shown, |ui| {
            for (value, label) in MODES {
                if ui.selectable_label(value == mode, label).clicked() {
                    self.send(json!({"type": "permission_mode", "mode": value}));
                }
            }
        });
    }

    fn prompt(&mut self, ui: &mut egui::Ui, c: &Control, rect: Rect) {
        let entered = inside(ui, rect, self.folder.is_some(), |ui| {
            ScrollArea::vertical().id_salt("prompt-scroll").show(ui, |ui| {
                let edit = TextEdit::multiline(&mut self.input).id_salt(&c.name).hint_text(&c.caption)
                    .desired_rows(1).desired_width(rect.width()).min_size(rect.size()).margin(egui::Margin::symmetric(10, 8))
                    .return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
                ui.add(edit).has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift)
            }).inner
        });
        if entered { self.submit(); }
    }

    fn trust_panel(&mut self, ui: &mut egui::Ui, room: f32) {
        let mut answer = None;
        ui.strong("This folder has its own KeyCode settings. Turn them on only if you trust it.");
        ScrollArea::vertical().id_salt("trust").max_height((room - 80.0).max(40.0)).show(ui, |ui| {
            for item in &self.chat.trust { ui.monospace(item); }
        });
        ui.horizontal(|ui| {
            if ui.button("Trust this folder").clicked() { answer = Some(true); }
            if ui.button("Keep them off").clicked() { answer = Some(false); }
        });
        if let Some(accept) = answer {
            self.chat.trust.clear();
            if accept { self.send(json!({"type": "trust", "accept": true})); }
        }
    }

    fn permission_panel(&mut self, ui: &mut egui::Ui, p: &Permission, room: f32) {
        let mut choice = None;
        ui.strong(format!("Allow {}?", p.tool));
        if !p.reason.is_empty() { ui.label(&p.reason); }
        if !p.detail.is_empty() {
            ScrollArea::both().id_salt(&p.id).max_height((room - 100.0).max(40.0)).show(ui, |ui| diff(ui, &p.detail));
        }
        ui.horizontal_wrapped(|ui| {
            for (label, value) in [("Allow once", "allow_once"), ("Allow for this chat", "allow_session"), ("Always allow", "allow_always"), ("Deny", "deny")] {
                if ui.button(label).clicked() { choice = Some(value); }
            }
        });
        if let Some(choice) = choice {
            self.chat.permission = None;
            self.send(json!({"type": "permission", "id": p.id, "choice": choice}));
        }
    }

    fn question_panel(&mut self, ui: &mut egui::Ui) {
        let Some((id, questions)) = &mut self.chat.question else { return };
        let mut reply = None;
        {
            {
                for (i, q) in questions.iter_mut().enumerate() {
                    ui.strong(&q.text);
                    let mut picked = None;
                    for (n, (label, about, on)) in q.options.iter_mut().enumerate() {
                        if q.multiple { ui.checkbox(on, label.as_str()) } else {
                            let r = ui.radio(*on, label.as_str());
                            if r.clicked() { picked = Some(n); }
                            r
                        };
                        if !about.is_empty() { ui.weak(about.as_str()); }
                    }
                    if let Some(n) = picked { for (k, o) in q.options.iter_mut().enumerate() { o.2 = k == n; } }
                    ui.add(TextEdit::singleline(&mut q.custom).id_salt(("answer", i)).hint_text("Or type your own answer"));
                }
            }
            let ready = questions.iter().all(|q| q.options.iter().any(|o| o.2) || !q.custom.trim().is_empty());
            ui.horizontal(|ui| {
                if ui.add_enabled(ready, Button::new("Answer")).clicked() {
                    let answers: Vec<Value> = questions.iter().map(|q| json!({
                        "header": q.header, "custom": q.custom.trim(),
                        "selected": q.options.iter().filter(|o| o.2).map(|o| &o.0).collect::<Vec<_>>(),
                    })).collect();
                    reply = Some(json!({"type": "answer", "id": id, "answers": answers}));
                }
                if ui.button("Skip").clicked() { reply = Some(json!({"type": "answer", "id": id, "answers": [], "cancelled": true})); }
            });
        }
        if let Some(reply) = reply {
            self.chat.question = None;
            self.send(reply);
        }
    }

    fn conversation(&mut self, ui: &mut egui::Ui) {
        if self.folder.is_none() { return self.welcome(ui); }
        ScrollArea::vertical().id_salt(("chat", &self.chat.session)).auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            for (i, item) in self.chat.items.iter().enumerate() { draw_item(ui, i, item); }
            if let Some(problem) = self.problem.clone() {
                card(ui, |ui| {
                    ui.label(problem);
                    ui.horizontal(|ui| {
                        if ui.button("Open providers").clicked() { self.show_providers(); }
                        if ui.button("Try again").clicked() { self.start(&ui.ctx().clone()); }
                    });
                });
            } else if !self.chat.connected {
                ui.weak("Starting...");
            } else if self.chat.items.is_empty() {
                ui.weak("Ready. Describe what you want done in this folder.");
            } else if self.chat.busy && self.chat.permission.is_none() && self.chat.question.is_none() {
                ui.weak("Working...");
            }
        });
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        let mut chosen = None;
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.25);
            ui.heading("Open a project folder to start");
            ui.add_space(12.0);
            if ui.add_sized(vec2(180.0, 36.0), Button::new("Open folder...")).clicked() { self.pick_folder(&ui.ctx().clone()); }
            ui.add_space(16.0);
            for folder in &self.recent {
                if ui.button(folder_name(folder)).on_hover_text(folder.display().to_string()).clicked() { chosen = Some(folder.clone()); }
            }
        });
        if let Some(folder) = chosen { self.open(folder, &ui.ctx().clone()); }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        let unsaved = self.providers_open && self.providers.form.dirty;
        if ctx.input(|i| i.viewport().close_requested()) && (self.chat.busy || unsaved) && !self.may_close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.asking_to_close = true;
        }
        if !self.asking_to_close { return; }
        let modal = egui::Modal::new(egui::Id::unique("quit")).show(ctx, |ui| {
            ui.set_width(300.0);
            ui.heading("Close KeyCode?");
            ui.add_space(6.0);
            if self.chat.busy { ui.label("It's still working and will stop."); }
            if unsaved { ui.label("Your provider changes aren't saved yet."); }
            ui.add_space(12.0);
            ui.horizontal(|ui| (ui.button("Close anyway").clicked(), ui.button("Keep open").clicked())).inner
        });
        let (close, keep) = modal.inner;
        if close {
            self.may_close = true;
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        if close || keep || modal.should_close() { self.asking_to_close = false; }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.receive();
        ui.spacing_mut().button_padding = vec2(10.0, 6.0);
        ui.spacing_mut().interact_size.y = 28.0;
        self.live.refresh();
        // Look again even when nothing else happens, so a save in the Designer shows up.
        if self.live.follows_file() { ui.ctx().request_repaint_after(CHECK_EVERY); }
        let (area, layout) = (ui.max_rect(), self.live.layout.clone());
        ui.painter().rect_filled(area, 0.0, ui.visuals().panel_fill);
        self.draw(ui, area, &layout);
        let ctx = ui.ctx().clone();
        self.providers_window(&ctx);
        self.handle_close(&ctx);
    }
}

fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into())
}

fn card<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let v = ui.visuals();
    let frame = egui::Frame::new().fill(v.extreme_bg_color).stroke(v.widgets.noninteractive.bg_stroke).corner_radius(8.0).inner_margin(12.0);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui)
    }).inner
}

fn diff(ui: &mut egui::Ui, text: &str) {
    let dark = ui.visuals().dark_mode;
    ui.spacing_mut().item_spacing.y = 1.0;
    for line in text.lines() {
        let color = match line.as_bytes().first() {
            Some(b'+') if dark => Color32::from_rgb(0x7e, 0xd9, 0x91),
            Some(b'+') => Color32::from_rgb(0x1a, 0x6b, 0x2d),
            Some(b'-') => ui.visuals().error_fg_color,
            _ => ui.visuals().text_color(),
        };
        ui.add(egui::Label::new(RichText::new(line).monospace().color(color)).extend());
    }
}

fn draw_item(ui: &mut egui::Ui, i: usize, item: &Item) {
    match item {
        Item::User(text) => card(ui, |ui| { ui.label(text); }),
        Item::Assistant(text) => {
            // Every second part sits between code fences.
            for (n, part) in text.split("```").enumerate() {
                if n % 2 == 0 {
                    if !part.trim().is_empty() { ui.label(part.trim()); }
                } else {
                    let code = part.split_once('\n').map_or(part, |(_, code)| code);
                    card(ui, |ui| ScrollArea::horizontal().id_salt((i, n)).show(ui, |ui| {
                        ui.add(egui::Label::new(RichText::new(code.trim_end()).monospace()).extend());
                    }));
                }
            }
        }
        Item::Tool { name, input, result, .. } => {
            let state = match result { None => "running", Some((true, _)) => "done", Some((false, _)) => "failed" };
            let first: String = input.lines().next().unwrap_or_default().chars().take(90).collect();
            egui::CollapsingHeader::new(format!("{name} {first} ({state})")).id_salt(("tool", i)).show(ui, |ui| {
                ui.monospace(input);
                if let Some((_, output)) = result {
                    ScrollArea::vertical().id_salt(("output", i)).max_height(240.0).show(ui, |ui| ui.monospace(output));
                }
            });
        }
        Item::Notice(text) => { ui.colored_label(ui.visuals().error_fg_color, text); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::tests::temp;
    use egui_kittest::{Harness, kittest::Queryable};
    use std::{fs, time::{Duration, Instant}};

    fn window(home: PathBuf, folder: PathBuf) -> Harness<'static, App> {
        Harness::builder().with_size(vec2(960.0, 700.0)).build_eframe(move |cc| App::new(home, Some(folder), &cc.egui_ctx))
    }
    fn wait(h: &mut Harness<'static, App>, what: &str, done: impl Fn(&App) -> bool) {
        let start = Instant::now();
        while !done(h.state()) {
            assert!(start.elapsed() < Duration::from_secs(20), "never happened: {what}; {:?} {:?}", h.state().problem, h.state().chat.items);
            std::thread::sleep(Duration::from_millis(20));
            h.step();
        }
        h.step();
    }

    /// Needs Node.js and `npm run build`.
    #[test]
    fn a_task_runs_through_the_real_agent() {
        let (home, folder) = (temp("app-home"), temp("app-folder"));
        fs::write(home.join("settings.json"), r#"{"provider":"fake"}"#).unwrap();
        let script = json!({"turns": [
            [{"type": "tool_call", "id": "t1", "name": "Write", "input": {"file_path": "hello.txt", "content": "hi from the window"}}, {"type": "done", "stopReason": "tool_use"}],
            [{"type": "text", "delta": "All done"}, {"type": "done", "stopReason": "end_turn"}],
        ]});
        // SAFETY: Rust's own environment functions share a lock, and no test calls C code that reads it.
        unsafe { std::env::set_var("KEYCODE_FAKE_SCRIPT", script.to_string()) };
        let mut h = window(home, folder.clone());
        wait(&mut h, "connected", |a| a.chat.connected);
        h.state_mut().input = "write a file".into();
        h.step();
        h.get_by_label("Send").click();
        wait(&mut h, "asks permission", |a| a.chat.permission.is_some());
        assert!(!folder.join("hello.txt").exists());
        h.get_by_label("Allow once").click();
        wait(&mut h, "finishes", |a| !a.chat.busy);
        assert_eq!(fs::read_to_string(folder.join("hello.txt")).unwrap(), "hi from the window");
        let items = &h.state().chat.items;
        assert_eq!(items[0], Item::User("write a file".into()));
        assert!(matches!(&items[1], Item::Tool { name, result: Some((true, _)), .. } if name == "Write"), "{items:?}");
        assert_eq!(items[2], Item::Assistant("All done".into()));

        // Closing the window must not leave the agent running.
        let engine = h.state_mut().engine.as_mut().unwrap();
        drop(engine.stdin.take());
        let start = Instant::now();
        while engine.child.as_mut().unwrap().try_wait().unwrap().is_none() {
            assert!(start.elapsed() < Duration::from_secs(4), "agent still running");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_missing_key_opens_the_provider_form() {
        let home = temp("app-nokey");
        fs::write(home.join("settings.json"), r#"{"provider":"custom","model":"m","providers":{"custom":{"baseUrl":"https://llm.example.com"}}}"#).unwrap();
        let mut h = window(home, temp("app-nokey-folder"));
        wait(&mut h, "form opens", |a| a.providers_open);
        assert!(h.state().problem.as_ref().unwrap().contains("Choose a provider"));
    }
}
