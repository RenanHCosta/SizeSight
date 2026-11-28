//! SizeSight — open-source, portable disk space visualizer.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod platform;
mod settings;
mod theme;
mod ui;
mod util;

use eframe::egui;

fn main() -> eframe::Result {
    let mut args = std::env::args().skip(1);
    let mut initial_scan = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "--scan" => initial_scan = args.next(),
            p if !p.starts_with("--") => initial_scan = Some(p.to_string()),
            _ => {}
        }
    }
    let initial_scan = initial_scan.map(|p| p.trim_matches('"').to_string());

    let icon = egui::IconData { rgba: include_bytes!("../assets/icon_64.rgba").to_vec(), width: 64, height: 64 };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SizeSight")
            .with_app_id("SizeSight")
            .with_inner_size([1280.0, 820.0])
            .with_min_inner_size([760.0, 480.0])
            .with_drag_and_drop(true)
            .with_icon(icon),
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    eframe::run_native("SizeSight", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, initial_scan)))))
}
