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
//! | [`ribbon`] | Quick Access row, tabs, fixed-height panel, contextual *Modify \| <Category>* |
//! | [`tool_strip`] | SketchUp vertical tool column in the Viewport tab |
//! | [`dock`] | `DockPanel`, the dock tree, saving / restoring the layout |
//! | [`viewport`] | the 3D view: navigation, snapping, tools, rendering |
//! | [`project_browser`] | project, levels, views, phases, options, tags |
//! | [`properties`] | the Properties panel |
//! | [`structure_props`] | Properties rows of columns, beams, grids, reference planes (ADR 0015) |
//! | [`materials`] | the Materials panel and its editor |
//! | [`messages`] | the Messages panel (every status message) |
//! | [`status`] | status bar and the AI proposal bar |
//! | [`windows`] | floating windows: palette, report, about, agents… |
//! | [`palette_create`] | palette entries that create elements with default parameters |
//! | [`start`] | Start screen (M7-2) |
//! | [`view_cube`] | View Cube (M7-3) |
//! | [`view_tabs`] | View tabs above the viewport |
//! | [`handles`] | Edit handles (M7-4) |
//! | [`type_edit`] | `EditState`, double-click, Type panel, ghosting (M7-5) |
//! | [`ai_console`] | AI Console panel (M7-6) |
//! | [`icons`] | vector icons shared by Ribbon and Tool Strip |

pub mod ai_console;
pub mod annotation_overlay;
pub mod dock;
pub mod handles;
pub mod icons;
pub mod materials;
pub mod messages;
pub mod palette_create;
pub mod project_browser;
pub mod properties;
pub mod ribbon;
pub mod start;
pub mod status;
pub mod structure_props;
pub mod tool_strip;
pub mod type_edit;
pub mod view_cube;
pub mod view_tabs;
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
            .resizable(false)
            .exact_size(ribbon::HEIGHT)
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
        // The viewport gets most of the window, between the left panel
        // column and the AI Console, below the Ribbon and the View tabs.
        let vr = app.viewport_rect.unwrap_or(egui::Rect::NOTHING);
        eprintln!("viewport rect {vr:?}");
        assert!(vr.width() > 750.0 && vr.height() > 450.0, "{vr:?}");
        assert!(vr.left() >= 200.0 + tool_strip::WIDTH, "{vr:?}");
        assert!(vr.right() <= 1440.0 - 200.0, "{vr:?}");
        assert!(vr.top() >= ribbon::HEIGHT + view_tabs::HEIGHT, "{vr:?}");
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

    /// The Ribbon has a fixed height: selecting an element (which adds the
    /// contextual tab) or showing any tab never moves the viewport, at a
    /// wide and a narrow window. Ignored like `ui_smoke`.
    #[test]
    #[ignore]
    fn viewport_does_not_move_with_the_ribbon() {
        let home = std::env::temp_dir().join(format!("ferro-ui-ribbon-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        for width in [1440.0, 1024.0] {
            let ctx = egui::Context::default();
            let mut app = FerroApp::with_context(&ctx, None);
            let mut frame = eframe::Frame::_new_kittest();
            let input = || egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 900.0),
                )),
                ..Default::default()
            };
            let mut frames = |app: &mut FerroApp, n: usize| {
                for _ in 0..n {
                    let mut out = ctx.run_ui(input(), |ui| app.ui(ui, &mut frame));
                    out.textures_delta.clear();
                }
            };
            app.new_document();
            frames(&mut app, 3);
            let before = app.viewport_rect;
            assert!(before.is_some());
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
            frames(&mut app, 3);
            assert!(!app.selection.is_empty());
            assert_eq!(app.ribbon.tab, ribbon::RibbonTab::Contextual);
            assert_eq!(app.viewport_rect, before, "selection at width {width}");
            for t in ribbon::RibbonTab::FIXED {
                app.ribbon.tab = t;
                frames(&mut app, 2);
                assert_eq!(app.viewport_rect, before, "{t:?} at width {width}");
            }
            app.selection.clear();
            frames(&mut app, 2);
            assert_eq!(app.viewport_rect, before, "no selection at width {width}");
        }
        let _ = std::fs::remove_dir_all(&home);
    }

    /// View tabs: + creates and shows a 3D view in a new tab, a click
    /// switches, × closes (the last tab stays). Ignored like `ui_smoke`.
    #[test]
    #[ignore]
    fn view_tabs_open_switch_and_close() {
        let home = std::env::temp_dir().join(format!("ferro-ui-tabs-{}", std::process::id()));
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
        app.new_document();
        frames(&mut app, 2);
        assert!(app.view_tabs().is_empty());
        app.new_3d_view();
        frames(&mut app, 1);
        app.new_3d_view();
        frames(&mut app, 1);
        let tabs = app.view_tabs();
        assert_eq!(tabs.len(), 2, "{tabs:?}");
        let (a, b) = (tabs[0].view, tabs[1].view);
        assert_eq!(app.active_view(), Some(b));
        app.camera.yaw += 0.5;
        app.activate_view(a);
        frames(&mut app, 1);
        assert_eq!(app.active_view(), Some(a));
        app.close_view_tab(a);
        frames(&mut app, 1);
        assert_eq!(app.active_view(), Some(b));
        assert_eq!(app.view_tabs().len(), 1);
        app.close_view_tab(b);
        assert_eq!(app.view_tabs().len(), 1, "the last tab stays");
        // Opening a view elsewhere (Project Browser) adds its tab again.
        app.activate_view(a);
        frames(&mut app, 1);
        let views: Vec<_> = app.view_tabs().iter().map(|t| t.view).collect();
        assert_eq!(views, vec![b, a]);
        // Undoing the view's creation drops its tab.
        app.undo();
        app.undo();
        frames(&mut app, 1);
        let views: Vec<_> = app.view_tabs().iter().map(|t| t.view).collect();
        assert_eq!(views, vec![a]);
        assert_eq!(app.active_view(), Some(a));
        let _ = std::fs::remove_dir_all(&home);
    }
}
