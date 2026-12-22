#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{ViewportBuilder, vec2};
use keycode_desktop::{app::App, layout::{Form, Live}, store, theme};

fn main() -> eframe::Result {
    let folder = std::env::args_os().nth(1).map(std::path::PathBuf::from).filter(|p| p.is_dir());
    let layout = Live::new(Form::Main).layout;
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_title(&layout.caption).with_inner_size(layout.size())
            .with_min_inner_size(layout.size() * vec2(0.8, 0.7)),
        ..Default::default()
    };
    eframe::run_native("KeyCode", options, Box::new(|cc| {
        theme::style(&cc.egui_ctx);
        Ok(Box::new(App::new(store::home(), folder, &cc.egui_ctx)))
    }))
}
