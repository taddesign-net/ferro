//! The workspace UI (ADR 0010): Ribbon on top, Dock in the middle (the
//! viewport with its Tool Strip, and the panels), status bar at the
//! bottom; or the Start screen instead of all of it.
//!
//! Every module adds `impl FerroApp` blocks or free functions taking
//! `&mut FerroApp`. Nothing here changes a document except through
//! `FerroApp::run` (one command, one undo step).
//!
//! | module | what |
//! |---|---|
//! | [`ribbon`] | File button, tabs, groups, contextual *Modify \| <Category>* |
//! | [`tool_strip`] | SketchUp vertical tool column in the Viewport tab |
//! | [`dock`] | `DockPanel`, the dock tree, saving / restoring the layout |
//! | [`viewport`] | the 3D view: navigation, snapping, tools, rendering |
//! | [`project_browser`] | project, levels, views, phases, options, tags |
//! | [`properties`] | the Properties panel |
//! | [`materials`] | the Materials panel and its editor |
//! | [`messages`] | the Messages panel (every status message) |
//! | [`status`] | status bar and the AI proposal bar |
//! | [`windows`] | floating windows: palette, report, about, agents… |
//! | [`start`] | Start screen (M7-2) |
//! | [`view_cube`] | View Cube (M7-3) |
//! | [`handles`] | Edit handles (M7-4) |
//! | [`type_edit`] | `EditState`, double-click, Type panel, ghosting (M7-5) |
//! | [`ai_console`] | AI Console panel (M7-6) |
//! | [`icons`] | vector icons shared by Ribbon and Tool Strip |

pub mod ai_console;
pub mod dock;
pub mod handles;
pub mod icons;
pub mod materials;
pub mod messages;
pub mod project_browser;
pub mod properties;
pub mod ribbon;
pub mod start;
pub mod status;
pub mod tool_strip;
pub mod type_edit;
pub mod view_cube;
pub mod viewport;
pub mod windows;

use crate::app::FerroApp;
use eframe::egui;

/// Lay out one frame of the window.
pub fn show(app: &mut FerroApp, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
    let ctx = ui.ctx().clone();
    app.palette_ui(&ctx);
    app.report_ui(&ctx);
    if app.show_start {
        egui::CentralPanel::no_frame().show(ui, |ui| start::start_screen(app, ui));
        app.viewport_rect = None;
    } else {
        ribbon::update_contextual(app);
        egui::Panel::top("ribbon")
            .frame(ribbon::frame(ui.style()))
            .show(ui, |ui| ribbon::ribbon(app, ui));
        if app.proposal.is_some() {
            egui::Panel::top("proposal").show(ui, |ui| app.proposal_bar(ui));
        }
        egui::Panel::bottom("status").show(ui, |ui| app.status_bar(ui));
        egui::CentralPanel::no_frame().show(ui, |ui| dock::show(app, ui, frame));
    }
    app.windows(&ctx);
    ai_console::chat_settings_window(app, &ctx);
    app.script_wait_ui(&ctx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::FerroApp;
    use eframe::App as _;

    /// Headless frames of the whole UI (no GPU: the viewport shows its
    /// fallback). Ignored by default because it starts Ferro Link and
    /// sets `FERRO_HOME`; run it with
    /// `cargo test -p ferro-app ui_smoke -- --ignored` after UI changes.
    #[test]
    #[ignore]
    fn ui_smoke() {
        let home = std::env::temp_dir().join(format!("ferro-ui-smoke-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        let mut frame = eframe::Frame::_new_kittest();
        let input = || egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1440.0, 900.0),
            )),
            ..Default::default()
        };
        let mut frames = |app: &mut FerroApp, n: usize| {
            for _ in 0..n {
                let mut out = ctx.run_ui(input(), |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear();
            }
        };
        assert!(app.show_start);
        frames(&mut app, 3);
        app.new_document();
        assert!(!app.show_start);
        frames(&mut app, 3);
        // The viewport gets most of the window, right of the Tool Strip.
        let vr = app.viewport_rect.unwrap_or(egui::Rect::NOTHING);
        eprintln!("viewport rect {vr:?}");
        assert!(vr.width() > 900.0 && vr.height() > 450.0, "{vr:?}");
        assert!(vr.left() >= tool_strip::WIDTH, "{vr:?}");
        for t in ribbon::RibbonTab::FIXED {
            app.ribbon.tab = t;
            frames(&mut app, 2);
        }
        // A selection adds the contextual tab and selects it.
        let _ = app.run(
            ferro_core::ops::commands::CreateBox {
                origin: ferro_core::Point3::ORIGIN,
                width: ferro_core::Length::from_mm(1000.0),
                depth: ferro_core::Length::from_mm(1000.0),
                height: ferro_core::Length::from_mm(1000.0),
                level: None,
                name: None,
            }
            .into(),
        );
        frames(&mut app, 2);
        assert!(!app.selection.is_empty());
        assert_eq!(app.ribbon.tab, ribbon::RibbonTab::Contextual);
        app.selection.clear();
        frames(&mut app, 2);
        assert_ne!(app.ribbon.tab, ribbon::RibbonTab::Contextual);
        for p in dock::DockPanel::ALL {
            dock::toggle_panel(&mut app, p);
            frames(&mut app, 1);
        }
        dock::reset_layout(&mut app);
        frames(&mut app, 2);
        assert!(dock::DockPanel::ALL.iter().all(|p| app.dock.is_open(*p)));
        app.show_start = true;
        frames(&mut app, 2);
        let _ = std::fs::remove_dir_all(&home);
    }
}
