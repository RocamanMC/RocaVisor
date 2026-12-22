#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod ai;
mod app;
mod config;
mod image_ops;
mod loader;
mod metadata;
mod natural_sort;
mod ocr;
mod scanner;
mod thumbnails;
mod wic;

use std::path::PathBuf;

use app::RocaVisorApp;
use config::AppConfig;

fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../assets/rocavisor.png");
    let img = image::load_from_memory(bytes).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let initial_path = std::env::args_os().nth(1).map(PathBuf::from);
    let cfg = AppConfig::load();

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("RocaView Lite")
        .with_decorations(false)
        .with_inner_size([cfg.window_width.max(480.0), cfg.window_height.max(320.0)])
        .with_min_inner_size([480.0, 320.0])
        .with_drag_and_drop(true);

    if let (Some(x), Some(y)) = (cfg.window_x, cfg.window_y) {
        viewport = viewport.with_position([x, y]);
    }

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "RocaView Lite",
        options,
        Box::new(move |cc| Ok(Box::new(RocaVisorApp::new(cc, initial_path, cfg)))),
    )
}
