#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod chat;
mod engine;
mod form;
mod layout;
mod provider;
mod store;
mod theme;

use eframe::egui::{ViewportBuilder, vec2};

fn main() -> eframe::Result {
    let folder = std::env::args_os().nth(1).map(std::path::PathBuf::from).filter(|p| p.is_dir());
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_title("KeyCode").with_inner_size(vec2(960.0, 700.0)).with_min_inner_size(vec2(520.0, 400.0)),
        ..Default::default()
    };
    eframe::run_native("KeyCode", options, Box::new(|cc| {
        theme::style(&cc.egui_ctx);
        Ok(Box::new(app::App::new(store::home(), folder, &cc.egui_ctx)))
    }))
}
