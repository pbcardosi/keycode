#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{ViewportBuilder, vec2};
use keycode_desktop::{designer::Designer, theme};

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default().with_title("KeyCode Designer").with_inner_size(vec2(1440.0, 860.0)).with_min_inner_size(vec2(800.0, 500.0)),
        ..Default::default()
    };
    eframe::run_native("KeyCode Designer", options, Box::new(|cc| {
        theme::style(&cc.egui_ctx);
        Ok(Box::new(Designer::new(&cc.egui_ctx)))
    }))
}
