#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Vortex Hub: todos os jogos do PC em um só lugar.
mod core;
mod scanners;
mod ui;

use crate::core::{db, win};

fn main() {
    // Com uma pasta de dados de teste, roda ao lado da instância normal.
    let testing = std::env::var_os("VORTEX_DATA_DIR").is_some();
    if !testing && !win::single_instance() {
        win::show_window();
        return;
    }
    std::panic::set_hook(Box::new(|i| crate::core::logger::write("error", "panic", &i.to_string())));
    if let Err(e) = db::open() {
        return fail(&format!("Não foi possível abrir a biblioteca.\n\n{e}\n\nSeus dados continuam na pasta do aplicativo."));
    }
    let hidden = std::env::args().any(|a| a == "--hidden");
    let view = egui::ViewportBuilder::default()
        .with_title("Vortex Hub")
        .with_inner_size([1440.0, 880.0])
        .with_min_inner_size([1060.0, 640.0])
        .with_decorations(false)
        .with_visible(!hidden)
        .with_icon(egui::IconData { rgba: ui::logo::icon(64), width: 64, height: 64 });
    let opts = eframe::NativeOptions { viewport: view, centered: true, ..Default::default() };
    if let Err(e) = eframe::run_native("Vortex Hub", opts, Box::new(|cc| Ok(Box::new(ui::App::new(cc))))) {
        fail(&format!("Não foi possível abrir a janela.\n\n{e}\n\nAtualize o driver da placa de vídeo e tente de novo."));
    }
}

fn fail(text: &str) {
    crate::core::logger::write("error", "app", text);
    rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Vortex Hub").set_description(text).show();
}
