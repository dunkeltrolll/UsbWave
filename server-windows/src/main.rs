#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adb;
mod audio;
mod autostart;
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
mod single_instance;
mod stats;
mod tray;
mod ui_style;
mod update_check;

use std::sync::Arc;
use eframe::egui;

fn main() -> eframe::Result<()> {
    let is_screenshot_mode = std::env::var("USBWAVE_SCREENSHOT").is_ok();
    let _single_guard = if is_screenshot_mode {
        None
    } else {
        match single_instance::acquire_or_focus_existing() {
            Some(g) => Some(g),
            None => return Ok(()),
        }
    };

    let start_minimized = std::env::args().any(|a| a == "--minimized");

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([480.0, 860.0])
        .with_min_inner_size([460.0, 720.0])
        .with_visible(!start_minimized)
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
        Box::new(move |cc| {
            ui_style::setup_style(&cc.egui_ctx);
            Ok(Box::new(gui::AudioShareApp::new(cc, start_minimized)))
        }),
    )
}
