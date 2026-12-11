#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod audio;
mod config;
mod diag_log;
mod fonts;
mod gui;
mod guide_scene;
mod i18n;
mod net_adapter;
mod network;
mod protocol;
mod ring_queue;
mod stats;
mod tray;
mod ui_style;

use std::sync::Arc;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([480.0, 845.0])
        .with_min_inner_size([460.0, 740.0])
        .with_resizable(true);

    if let Some(icon) = ui_style::load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "UsbWave",
        options,
        Box::new(|cc| {
            ui_style::setup_style(&cc.egui_ctx);
            Ok(Box::new(gui::AudioShareApp::new(cc)))
        }),
    )
}
