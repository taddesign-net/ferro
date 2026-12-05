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
//! | [`options_bar`] | Options Bar under the Ribbon: the running command and its options |
//! | [`command_search`] | type-to-search popup, command line and the shared command catalogue |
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
//! | [`view_tabs`] | View tabs above the viewport, section indicator |
//! | [`section_grip`] | the section plane and section box in the viewport, with their grips |
//! | [`handles`] | Edit handles (M7-4) |
//! | [`type_edit`] | `EditState`, double-click, Type panel, ghosting (M7-5) |
//! | [`ai`] | AI Console panel: chat, composer, Connect your AI (M7-6, M7-10) |
//! | [`icons`] | vector icons shared by Ribbon and Tool Strip |
//! | [`drawn`] | rects of the registry buttons drawn last frame (UI script driver) |

pub mod ai;
pub mod annotation_overlay;
pub mod command_search;
pub mod datum_overlay;
pub mod dock;
pub mod drawn;
pub mod handles;
pub mod icons;
pub mod library_panel;
pub mod manage_windows;
pub mod materials;
pub mod messages;
pub mod options_bar;
pub mod palette_create;
pub mod panel;
pub mod project_browser;
pub mod properties;
pub mod property_grid;
pub mod reference_overlay;
pub mod registry;
pub mod ribbon;
pub mod routing_editor;
pub mod section_grip;
pub mod start;
pub mod status;
pub mod structure_props;
pub mod system_browser;
pub mod text_edit;
pub mod tool_strip;
pub mod type_edit;
pub mod undo_list;
pub mod view_control_bar;
pub mod view_cube;
pub mod view_tabs;
pub mod viewport;
pub mod visibility_graphics;
pub mod windows;
pub mod worksets_window;
pub mod worksharing_window;

#[cfg(test)]
mod undo_ux_tests;
#[cfg(test)]
mod ux_tests;

use crate::app::FerroApp;
use eframe::egui;
use ferro_core::model::Category;

/// How the UI writes category `c`: its stable name in title case, as Revit
/// names categories ("Walls", "Structural Columns"); an MEP curve category
/// is named by its curves ("Pipes", "Flex Ducts"). Never the stable key
/// (`walls`), which stays for files and tools.
pub fn category_label(c: Category) -> String {
    let name = c.to_string();
    let name = match name.strip_suffix("_curves") {
        Some(base) => format!("{base}s"),
        None => name,
    };
    name.split('_')
        .map(|w| {
            let mut cs = w.chars();
            match cs.next() {
                Some(f) => f.to_uppercase().chain(cs).collect::<String>(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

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
        egui::Panel::top("options_bar")
            .resizable(false)
            .exact_size(options_bar::HEIGHT)
            .frame(options_bar::frame(ui.style()))
            .show(ui, |ui| options_bar::options_bar(app, ui));
        if app.proposal.is_some() {
            egui::Panel::top("proposal").show(ui, |ui| app.proposal_bar(ui));
        }
        egui::Panel::bottom("status")
            .resizable(false)
            .exact_size(crate::theme::spacing::STATUS_BAR)
            .frame(
                egui::Frame::new()
                    .fill(ui.style().visuals.panel_fill)
                    .inner_margin(egui::Margin::symmetric(8, 0)),
            )
            .show(ui, |ui| app.status_bar(ui));
        // Filled, so the dock's gutters read as panel colour.
        egui::CentralPanel::no_frame()
            .frame(egui::Frame::new().fill(ui.style().visuals.panel_fill))
            .show(ui, |ui| dock::show(app, ui, frame));
        command_search::popup(app, &ctx);
    }
    app.windows(&ctx);
    ai::chat_settings_window(app, &ctx);
    app.script_wait_ui(&ctx);
}

/// How the UI names `e`: its name, else its category and id ("Walls #6"),
/// never the lowercase stable key that `Element::label` falls back to.
pub fn element_label(e: &ferro_core::Element) -> String {
    e.name
        .clone()
        .unwrap_or_else(|| format!("{} {}", category_label(e.category), e.id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn category_labels_are_title_case_words() {
        assert_eq!(category_label(Category::Walls), "Walls");
        assert_eq!(category_label(Category::GenericModels), "Generic Models");
        assert_eq!(
            category_label(Category::StructuralFraming),
            "Structural Framing"
        );
        for c in Category::ALL {
            let l = category_label(c);
            assert!(l.chars().next().is_some_and(char::is_uppercase), "{l}");
            assert!(!l.contains('_'), "{l}");
        }
    }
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
        assert!(!app.interaction.selection().is_empty());
        assert_eq!(app.ribbon.tab, ribbon::RibbonTab::Contextual);
        app.interaction.selection_mut().clear();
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
            assert!(!app.interaction.selection().is_empty());
            assert_eq!(app.ribbon.tab, ribbon::RibbonTab::Contextual);
            assert_eq!(app.viewport_rect, before, "selection at width {width}");
            for t in ribbon::RibbonTab::FIXED {
                app.ribbon.tab = t;
                frames(&mut app, 2);
                assert_eq!(app.viewport_rect, before, "{t:?} at width {width}");
                // Groups collapse instead of scrolling (Revit).
                assert!(
                    app.ribbon.overflow < 1.0,
                    "{t:?} overflows by {} at width {width}",
                    app.ribbon.overflow
                );
            }
            // Every disabled Ribbon entry says why (team rule).
            for g in super::registry::RIBBON.iter().flat_map(|l| l.groups.iter()) {
                for id in g.slots.iter().flat_map(|s| s.ids()) {
                    let Some(e) = super::registry::get(id) else {
                        continue;
                    };
                    if let Err(why) = e.state(&app).enabled {
                        assert!(why.len() > 5, "{id}: disabled without a reason");
                    }
                }
            }
            app.interaction.selection_mut().clear();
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
        // Undoing the view's creation drops its tab. Leaving b with a moved
        // camera made no undo step (ADR 0010 2026-11-25 amendment §5).
        app.undo();
        frames(&mut app, 1);
        let views: Vec<_> = app.view_tabs().iter().map(|t| t.view).collect();
        assert_eq!(views, vec![a]);
        assert_eq!(app.active_view(), Some(a));
        let _ = std::fs::remove_dir_all(&home);
    }
    /// A file whose 3D view has a section plane: the section indicator
    /// state is exposed, Hide / Show only changes what is drawn, a new
    /// element on the cut-away side offers Clear section, Clear removes
    /// the cut with one `set_view` step and Undo restores it; dragging the
    /// plane's grip moves it (one more step). Ignored like `ui_smoke`; run
    /// with `cargo test -p ferro-app section_indicator -- --ignored`.
    #[test]
    #[ignore]
    fn section_indicator_hide_clear_undo_and_drag() {
        use crate::app::StatusAction;
        use ferro_core::model::SectionPlane;
        use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
        use ferro_core::{Document, Point3, Session, UnitVec3};
        use ferro_snap::Projector;
        use serde_json::json;

        let home = std::env::temp_dir().join(format!("ferro-ui-section-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let cut = SectionPlane {
            point: Point3::new(0.0, 8355.0, 0.0),
            normal: UnitVec3::Y,
        };
        let mut s = Session::new(Document::new("Section"), Box::new(SequentialIds::new(1)));
        for (name, args) in [
            (
                "create_box",
                json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": 4000, "depth": 12000, "height": 3000}),
            ),
            (
                "create_view",
                json!({"name": "3D View", "view_type": "view_3d", "section_plane": cut}),
            ),
        ] {
            s.execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        }
        let path = home.join("section.fro");
        ferro_io::save_fro(&path, s.doc(), s.journal()).unwrap();

        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        let mut frame = eframe::Frame::_new_kittest();
        let mut time = 0.0;
        let mut step = |app: &mut FerroApp, events: Vec<egui::Event>| {
            time += 0.05;
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1440.0, 900.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
            out.textures_delta.clear();
        };
        app.open_path(path);
        for _ in 0..3 {
            step(&mut app, vec![]);
        }

        // The indicator is on and the plane cuts the view.
        let st = app.section_state().expect("section indicator shown");
        assert_eq!(st.plane, Some(cut));
        assert!(st.shown && st.section_box.is_none());
        assert_eq!(app.shown_section(), Some(cut));

        // Hide / Show: app state only, no undo step.
        let steps = app.session.undo_name().map(str::to_string);
        app.set_section_shown(false);
        step(&mut app, vec![]);
        assert_eq!(app.section_state().map(|s| s.shown), Some(false));
        assert_eq!(app.shown_section(), None);
        assert_eq!(app.scene.section, None, "nothing is cut while hidden");
        app.set_section_shown(true);
        step(&mut app, vec![]);
        assert_eq!(app.shown_section(), Some(cut));
        assert_eq!(app.session.undo_name().map(str::to_string), steps);

        // A box made entirely beyond the plane offers Clear section.
        let args = json!({"origin": {"x": 0, "y": 9000, "z": 0}, "width": 1000, "depth": 1000, "height": 1000});
        assert!(app.run(AnyCommand::from_tool("create_box", &args).unwrap()));
        let status = app.status.as_ref().expect("a status message");
        assert_eq!(status.action, Some(StatusAction::ClearSection));
        assert!(status.text.contains("hidden by the section plane"));
        // One inside the kept side does not.
        let args = json!({"origin": {"x": 0, "y": 1000, "z": 0}, "width": 1000, "depth": 1000, "height": 1000});
        assert!(app.run(AnyCommand::from_tool("create_box", &args).unwrap()));
        assert_eq!(app.status.as_ref().and_then(|s| s.action), None);
        app.interaction.selection_mut().clear();
        step(&mut app, vec![]);

        // Clear (the status link runs the same path): one set_view step.
        app.run_status_action(StatusAction::ClearSection);
        assert_eq!(app.session.undo_name(), Some("set_view"));
        step(&mut app, vec![]);
        assert!(app.section_state().is_none(), "indicator gone");
        assert_eq!(app.scene.section, None);
        app.undo();
        step(&mut app, vec![]);
        let st = app.section_state().expect("Undo restores the section");
        assert_eq!(st.plane, Some(cut));
        assert!(st.shown);

        // Drag the plane's grip along its normal: the plane moves on release.
        step(&mut app, vec![]);
        let rect = app.viewport_rect.expect("viewport shown");
        let fc = app.frame_camera(rect);
        let bounds = crate::scene::doc_bounds(app.doc()).unwrap();
        let o = section_grip::outline(&cut, &bounds);
        let c = fc.project(o.center).unwrap();
        let t = fc.project(o.center + cut.normal.as_vec() * 1000.0).unwrap();
        let p0 = egui::Pos2::new(c[0], c[1]);
        let dir = (egui::Pos2::new(t[0], t[1]) - p0).normalized();
        let button = |pos, pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        step(&mut app, vec![egui::Event::PointerMoved(p0)]);
        step(&mut app, vec![button(p0, true)]);
        for k in 1..=6 {
            step(
                &mut app,
                vec![egui::Event::PointerMoved(p0 - dir * (8.0 * k as f32))],
            );
        }
        assert!(app.section_grip.drag.is_some(), "the grip drag started");
        let live = app.section_drag_preview().unwrap();
        assert!(
            live.point.y < cut.point.y,
            "dragged against the normal: {live:?}"
        );
        step(&mut app, vec![button(p0 - dir * 48.0, false)]);
        step(&mut app, vec![]);
        assert!(app.section_grip.drag.is_none());
        assert_eq!(app.session.undo_name(), Some("set_view"));
        let moved = app.section_state().and_then(|s| s.plane).unwrap();
        assert!(moved.point.y < cut.point.y - 1.0, "{moved:?}");
        assert_eq!(moved.normal, cut.normal);
        app.undo();
        step(&mut app, vec![]);
        assert_eq!(app.section_state().and_then(|s| s.plane), Some(cut));
        let _ = std::fs::remove_dir_all(&home);
    }
}
