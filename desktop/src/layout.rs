//! Where every control sits. The files in desktop/layouts hold the numbers; the Designer edits them.

use eframe::egui::{Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};
use std::{fmt::Write, fs, path::PathBuf, sync::Arc, time::{Duration, Instant, SystemTime}};

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ctl { Frame, Label, TextBox, Button, ComboBox, CheckBox, ListBox }

impl Ctl {
    pub const ALL: [Self; 7] = [Self::Frame, Self::Label, Self::TextBox, Self::Button, Self::ComboBox, Self::CheckBox, Self::ListBox];
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Frame => "fra", Self::Label => "lbl", Self::TextBox => "txt", Self::Button => "cmd",
            Self::ComboBox => "cbo", Self::CheckBox => "chk", Self::ListBox => "lst",
        }
    }
}

/// The form edges a control keeps its distance from when the window is resized.
/// Stored as letters, such as "LRB".
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "String", into = "String")]
pub struct Anchor { pub left: bool, pub top: bool, pub right: bool, pub bottom: bool }

impl Default for Anchor {
    fn default() -> Self { Self { left: true, top: true, right: false, bottom: false } }
}
impl From<String> for Anchor {
    fn from(s: String) -> Self {
        Self { left: s.contains('L'), top: s.contains('T'), right: s.contains('R'), bottom: s.contains('B') }
    }
}
impl From<Anchor> for String {
    fn from(a: Anchor) -> Self {
        [(a.left, 'L'), (a.top, 'T'), (a.right, 'R'), (a.bottom, 'B')].iter().filter(|e| e.0).map(|e| e.1).collect()
    }
}
fn is_default(a: &Anchor) -> bool { *a == Anchor::default() }

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Control {
    pub name: String, pub kind: Ctl, pub caption: String,
    pub left: i32, pub top: i32, pub width: i32, pub height: i32,
    #[serde(default, skip_serializing_if = "is_default")]
    pub anchor: Anchor,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Layout { pub caption: String, pub width: i32, pub height: i32, pub controls: Vec<Control> }

/// One axis: where an edge pair lands when the form is `extra` larger than designed.
fn stretch(start: i32, length: i32, extra: f32, near: bool, far: bool) -> (f32, f32) {
    let (start, length) = (start as f32, length as f32);
    match (near, far) {
        (true, true) => (start, (length + extra).max(8.0)),
        (true, false) => (start, length),
        (false, true) => (start + extra, length),
        (false, false) => (start + extra / 2.0, length),
    }
}

impl Layout {
    pub fn size(&self) -> Vec2 { vec2(self.width as f32, self.height as f32) }

    /// Where a control goes in a form drawn at `area`.
    pub fn place(&self, c: &Control, area: Rect) -> Rect {
        let extra = area.size() - self.size();
        let (x, w) = stretch(c.left, c.width, extra.x, c.anchor.left, c.anchor.right);
        let (y, h) = stretch(c.top, c.height, extra.y, c.anchor.top, c.anchor.bottom);
        Rect::from_min_size(area.min + vec2(x, y), vec2(w, h))
    }

    /// The topmost control at a point of the form at its designed size. Frames only count where they are empty.
    pub fn at(&self, p: Pos2) -> Option<usize> {
        let hit = |c: &Control| Rect::from_min_size(pos2(c.left as f32, c.top as f32), vec2(c.width as f32, c.height as f32)).contains(p);
        self.controls.iter().rposition(hit)
    }

    /// One control per line, so changes are easy to read in Git.
    pub fn to_json(&self) -> String {
        let quote = |s: &str| serde_json::to_string(s).expect("text is valid JSON");
        let mut out = String::new();
        let _ = writeln!(out, "{{\n  \"caption\": {},\n  \"width\": {},\n  \"height\": {},\n  \"controls\": [", quote(&self.caption), self.width, self.height);
        for (i, c) in self.controls.iter().enumerate() {
            let _ = write!(out, "    {{\"name\": {}, \"kind\": \"{:?}\", \"caption\": {}, \"left\": {}, \"top\": {}, \"width\": {}, \"height\": {}",
                quote(&c.name), c.kind, quote(&c.caption), c.left, c.top, c.width, c.height);
            if !is_default(&c.anchor) { let _ = write!(out, ", \"anchor\": \"{}\"", String::from(c.anchor)); }
            out.push_str(if i + 1 < self.controls.len() { "},\n" } else { "}\n" });
        }
        out + "  ]\n}\n"
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Form { Main, Providers }

impl Form {
    pub const ALL: [Self; 2] = [Self::Main, Self::Providers];

    /// The layout this program was built with.
    pub fn built_in(self) -> Layout {
        let text = match self {
            Self::Main => include_str!("../layouts/main.json"),
            Self::Providers => include_str!("../layouts/providers.json"),
        };
        serde_json::from_str(text).expect("built-in layouts are valid")
    }

    /// KeyCode's own controls as first designed. The Designer uses it to bring back a deleted one.
    pub fn original(self) -> Layout {
        let text = match self {
            Self::Main => include_str!("../layouts/original/main.json"),
            Self::Providers => include_str!("../layouts/original/providers.json"),
        };
        serde_json::from_str(text).expect("original layouts are valid")
    }

    /// The file to edit, when running from the repository.
    pub fn path(self) -> Option<PathBuf> {
        let file = match self { Self::Main => "main.json", Self::Providers => "providers.json" };
        Some(repository()?.join("desktop/layouts").join(file))
    }
}

/// The repository this program was built in, if it still runs from there.
pub fn repository() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    exe.ancestors().find(|d| d.join("desktop/Cargo.toml").is_file()).map(Into::into)
}

pub fn read(path: &std::path::Path) -> Result<Layout, String> {
    let text = fs::read_to_string(path).map_err(|e| format!("Couldn't read {}: {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} is not a valid layout: {e}", path.display()))
}

/// A layout that follows its file, so a save in the Designer shows up in a running KeyCode.
pub struct Live { pub layout: Arc<Layout>, path: Option<PathBuf>, stamp: Option<SystemTime>, checked: Option<Instant> }

pub const CHECK_EVERY: Duration = Duration::from_secs(1);

impl Live {
    pub fn new(form: Form) -> Self {
        let mut live = Self { layout: Arc::new(form.built_in()), path: form.path(), stamp: None, checked: None };
        live.refresh();
        live
    }
    /// Shows this layout instead of the file's.
    pub fn show(&mut self, layout: Arc<Layout>) { (self.layout, self.path) = (layout, None); }
    pub fn follows_file(&self) -> bool { self.path.is_some() }

    pub fn refresh(&mut self) {
        let Some(path) = &self.path else { return };
        if self.checked.is_some_and(|t| t.elapsed() < CHECK_EVERY) { return; }
        self.checked = Some(Instant::now());
        let stamp = fs::metadata(path).and_then(|m| m.modified()).ok();
        if stamp.is_some() && stamp != self.stamp {
            self.stamp = stamp;
            // A broken file keeps the last good layout on screen.
            if let Ok(layout) = read(path) { self.layout = Arc::new(layout); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_survive_a_save() {
        for form in Form::ALL {
            let layout = form.built_in();
            assert_eq!(serde_json::from_str::<Layout>(&layout.to_json()).unwrap(), layout);
        }
    }

    #[test]
    fn anchors_follow_the_window() {
        let layout = Form::Main.original();
        let area = Rect::from_min_size(pos2(0.0, 0.0), layout.size() + vec2(100.0, 50.0));
        let place = |name: &str| {
            let c = layout.controls.iter().find(|c| c.name == name).unwrap();
            (c, layout.place(c, area))
        };
        let (c, r) = place("cmdSend");
        assert_eq!((r.left(), r.top(), r.width()), (c.left as f32 + 100.0, c.top as f32 + 50.0, c.width as f32));
        let (c, r) = place("lstChat");
        assert_eq!((r.left(), r.width(), r.height()), (c.left as f32, c.width as f32 + 100.0, c.height as f32 + 50.0));
    }
}
