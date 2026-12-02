//! Ferro desktop app (Windows, macOS, Linux).
//!
//!   cargo run -p ferro-app --release [-- path/to/project.fro]

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ai;
mod app;
mod app_settings;
mod camera;
mod keymap;
mod link;
mod local_ai;
mod logo;
mod material_editor;
mod render;
mod report;
mod scene;
mod settings_window;
mod theme;
mod tools;
mod ui;
mod ui_script;
mod units;

use eframe::egui;

fn main() -> eframe::Result {
    report::install_panic_hook();
    report::record("start");
    let open = std::env::args().nth(1).map(std::path::PathBuf::from);
    let exit = ui_script::ExitCode::default();
    let script = ui_script::ScriptRun::from_env(exit.clone());
    let scripted = script.is_some();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Ferro")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([960.0, 600.0])
            .with_icon(logo::app_icon()),
        ..Default::default()
    };
    let r = eframe::run_native(
        "Ferro",
        options,
        Box::new(move |cc| {
            let mut app = app::FerroApp::new(cc, open);
            app.ui_script = script;
            Ok(Box::new(app))
        }),
    );
    if scripted {
        let code = if r.is_ok() {
            exit.load(std::sync::atomic::Ordering::SeqCst)
        } else {
            1
        };
        std::process::exit(code);
    }
    r
}
