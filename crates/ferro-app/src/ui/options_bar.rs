//! The Options Bar (glossary, Revit Options Bar): a fixed-height row under
//! the Ribbon. While a command runs it shows the command's name, its
//! options (declared per tool by [`ToolKind::options`]), Finish for chains
//! and Cancel; when idle it shows how selection works. Its height is
//! always reserved, so the viewport never moves when a command starts.
//!
//! While a command runs every unrelated Ribbon button, Tool Strip button
//! and panel action is dimmed ([`Dimmed`]); the viewport, navigation, the
//! View Cube, Undo, this bar and Esc stay live.

use crate::app::FerroApp;
use crate::tools::{CurveOptions, ToolKind, ToolOption};
use crate::ui::type_edit::{types_of, EditState};
use crate::units;
use eframe::egui::{self, Align, Layout, Margin, RichText, Vec2};
use ferro_core::algo::CornerStyle;
use ferro_core::model::bim::LocationLine;
use ferro_core::model::project_settings::ProjectUnits;
use ferro_core::model::Category;
use ferro_core::ElementId;

/// Height of the Options Bar, points.
pub const HEIGHT: f32 = 30.0;

/// Which parts of the window the last frame drew dimmed (a command was
/// running). Read by tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Dimmed {
    /// Ribbon panel buttons (the Modify button and the tab row stay live).
    pub ribbon: bool,
    /// Quick Access buttons except Undo.
    pub quick_access: bool,
    /// Tool Strip buttons except the running command's.
    pub tool_strip: bool,
    /// Properties, Type, Project Browser and Materials panels.
    pub panels: bool,
}

/// Whether the chrome is dimmed now (a command is running).
pub fn dim_now(app: &FerroApp) -> bool {
    app.command_active()
}

/// Frame of the bar: the panel colour with small side margins.
pub fn frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::new()
        .fill(style.visuals.faint_bg_color)
        .inner_margin(Margin::symmetric(8, 0))
}

fn location_label(l: LocationLine) -> &'static str {
    match l {
        LocationLine::WallCenterline => "Wall centreline",
        LocationLine::CoreCenterline => "Core centreline",
        LocationLine::FinishExterior => "Finish face: exterior",
        LocationLine::FinishInterior => "Finish face: interior",
    }
}

/// An on / off button (accent when on), clearer than a checkbox on the bar.
fn toggle(ui: &mut egui::Ui, on: bool, label: &str) -> egui::Response {
    let theme = crate::theme::of(ui);
    let text = if on {
        RichText::new(label).color(theme.on_accent)
    } else {
        RichText::new(label)
    };
    let b = egui::Button::new(text)
        .fill(if on { theme.accent } else { theme.surface })
        .stroke(egui::Stroke::new(
            1.0,
            if on { theme.accent } else { theme.line },
        ))
        .corner_radius(egui::CornerRadius::same(3));
    ui.add(b)
}

/// A type picker: "Default" or one of the category's types.
fn type_combo(
    ui: &mut egui::Ui,
    app: &FerroApp,
    id: &str,
    category: Category,
    value: &mut Option<ElementId>,
) {
    let doc = app.doc();
    let name = |t: Option<ElementId>| {
        t.and_then(|t| doc.get(t))
            .map(|e| e.label())
            .unwrap_or_else(|| "Default".into())
    };
    egui::ComboBox::from_id_salt(id)
        .selected_text(name(*value))
        .width(150.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(value, None, "Default");
            for t in types_of(doc, category) {
                ui.selectable_value(value, Some(t), name(Some(t)));
            }
        });
}

/// One option's control. Returns the typed angle to apply now (Rotate:
/// Enter in the angle field).
fn option_ui(app: &mut FerroApp, ui: &mut egui::Ui, o: ToolOption) -> Option<f64> {
    let u = app.doc().project().settings.units.clone();
    let mut opts = app.tool_options.clone();
    let mut apply_angle = None;
    match o {
        ToolOption::WallType => {
            ui.label(o.label());
            type_combo(
                ui,
                app,
                "ob_wall_type",
                Category::Walls,
                &mut opts.wall_type,
            );
        }
        ToolOption::FloorType => {
            ui.label(o.label());
            type_combo(
                ui,
                app,
                "ob_floor_type",
                Category::Floors,
                &mut opts.floor_type,
            );
        }
        ToolOption::Height => {
            ui.label(o.label());
            let on = opts.wall_height.is_some();
            if toggle(ui, !on, "Type default")
                .on_hover_text("Use the wall type's default height")
                .clicked()
            {
                opts.wall_height = if on { None } else { Some(3000.0) };
            }
            if let Some(h) = &mut opts.wall_height {
                units::length_drag(ui, &u, h);
                *h = h.max(1.0);
            }
        }
        ToolOption::LocationLine => {
            ui.label(o.label());
            egui::ComboBox::from_id_salt("ob_location")
                .selected_text(location_label(opts.location_line))
                .show_ui(ui, |ui| {
                    for l in [
                        LocationLine::WallCenterline,
                        LocationLine::CoreCenterline,
                        LocationLine::FinishExterior,
                        LocationLine::FinishInterior,
                    ] {
                        ui.selectable_value(&mut opts.location_line, l, location_label(l));
                    }
                });
        }
        ToolOption::WallOffset => {
            ui.label(o.label());
            units::length_drag(ui, &u, &mut opts.wall_offset)
                .on_hover_text("Distance from the clicked path; positive is the exterior side");
        }
        ToolOption::LevelOffset => {
            ui.label(o.label());
            units::length_drag(ui, &u, &mut opts.floor_offset);
        }
        ToolOption::Chain => {
            if toggle(ui, opts.chain, o.label())
                .on_hover_text("Keep the command for another chain after one is finished")
                .clicked()
            {
                opts.chain = !opts.chain;
            }
        }
        ToolOption::Multiple => {
            if toggle(ui, opts.multiple, o.label())
                .on_hover_text("Keep the command after one use")
                .clicked()
            {
                opts.multiple = !opts.multiple;
            }
        }
        ToolOption::Copy => {
            if toggle(ui, opts.copy, o.label())
                .on_hover_text("Place a copy and keep the original")
                .clicked()
            {
                opts.copy = !opts.copy;
            }
        }
        ToolOption::Constrain => {
            if toggle(ui, opts.constrain, o.label())
                .on_hover_text("Move only along X, Y or Z")
                .clicked()
            {
                opts.constrain = !opts.constrain;
            }
        }
        ToolOption::Centre => {
            if toggle(ui, opts.centre, o.label())
                .on_hover_text("Rotate about the selection's centre (no centre click)")
                .clicked()
            {
                opts.centre = !opts.centre;
            }
        }
        ToolOption::Angle => {
            ui.label(o.label());
            let mut deg = opts.angle.unwrap_or(0.0).to_degrees();
            let r = ui.add(
                egui::DragValue::new(&mut deg)
                    .speed(1.0)
                    .suffix(" deg")
                    .fixed_decimals(1),
            );
            if r.changed() && deg.is_finite() {
                opts.angle = Some(deg.to_radians());
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if (ui.button("Rotate").clicked() || enter) && deg.abs() > 1e-6 {
                apply_angle = Some(deg.to_radians());
            }
        }
        ToolOption::MirrorAxis => {
            ui.label(o.label());
            if toggle(ui, !opts.mirror_draw, "Pick")
                .on_hover_text("Click an edge to mirror about it")
                .clicked()
            {
                opts.mirror_draw = false;
            }
            if toggle(ui, opts.mirror_draw, "Draw")
                .on_hover_text("Click two points of the axis")
                .clicked()
            {
                opts.mirror_draw = true;
            }
        }
        ToolOption::Distance => {
            ui.label(o.label());
            let on = opts.distance.is_some();
            if toggle(ui, on, "Fixed")
                .on_hover_text("On: one click on a face offsets by this distance")
                .clicked()
            {
                opts.distance = if on { None } else { Some(100.0) };
            }
            if let Some(d) = &mut opts.distance {
                units::length_drag(ui, &u, d);
            }
        }
        o => curve_option_ui(ui, &u, o, &mut opts.curve),
    }
    if opts != app.tool_options {
        app.tool_options = opts;
        app.apply_tool_options();
    }
    apply_angle
}

/// A curve tool's option (ADR 0014 §8): degree, radius, distances,
/// continuity, corners, counts.
fn curve_option_ui(ui: &mut egui::Ui, u: &ProjectUnits, o: ToolOption, c: &mut CurveOptions) {
    let count = |ui: &mut egui::Ui, v: &mut u32, lo: u32, hi: u32| {
        ui.add(egui::DragValue::new(v).range(lo..=hi).speed(0.1));
    };
    match o {
        ToolOption::CurveDegree => {
            ui.label(o.label());
            count(
                ui,
                &mut c.degree,
                1,
                ferro_core::ops::curve_commands::MAX_DEGREE,
            );
        }
        ToolOption::FilletRadius => {
            ui.label(o.label());
            units::length_drag(ui, u, &mut c.fillet_radius);
            c.fillet_radius = c.fillet_radius.max(0.0);
        }
        ToolOption::ChamferDistances => {
            ui.label(o.label());
            for d in &mut c.chamfer {
                units::length_drag(ui, u, d);
                *d = d.max(1.0);
            }
        }
        ToolOption::JoinCurves => {
            if toggle(ui, c.join, o.label())
                .on_hover_text("Merge the trimmed curves and the new corner into one model line")
                .clicked()
            {
                c.join = !c.join;
            }
        }
        ToolOption::BlendContinuity => {
            ui.label(o.label());
            if toggle(ui, !c.blend_g2, "G1")
                .on_hover_text("Tangent")
                .clicked()
            {
                c.blend_g2 = false;
            }
            if toggle(ui, c.blend_g2, "G2")
                .on_hover_text("Tangent and curvature")
                .clicked()
            {
                c.blend_g2 = true;
            }
        }
        ToolOption::OffsetDistance => {
            ui.label(o.label());
            let fixed = c.offset_distance.is_some();
            if toggle(ui, !fixed, "By cursor").clicked() {
                c.offset_distance = None;
            }
            if toggle(ui, fixed, "Fixed").clicked() && !fixed {
                c.offset_distance = Some(500.0);
            }
            if let Some(d) = &mut c.offset_distance {
                units::length_drag(ui, u, d);
                *d = d.max(1.0);
            }
        }
        ToolOption::OffsetCorners => {
            ui.label(o.label());
            for (style, name) in [
                (CornerStyle::Sharp, "Sharp"),
                (CornerStyle::Round, "Round"),
                (CornerStyle::Chamfer, "Chamfer"),
            ] {
                if toggle(ui, c.corners == style, name).clicked() {
                    c.corners = style;
                }
            }
        }
        ToolOption::BothSides => {
            if toggle(ui, c.both_sides, o.label()).clicked() {
                c.both_sides = !c.both_sides;
            }
        }
        ToolOption::RebuildPoints => {
            ui.label(o.label());
            count(ui, &mut c.rebuild_points, 2, 1000);
            ui.label("Degree");
            count(
                ui,
                &mut c.rebuild_degree,
                1,
                ferro_core::ops::curve_commands::MAX_DEGREE,
            );
        }
        ToolOption::DivideBy => {
            ui.label(o.label());
            let by_length = c.divide_length.is_some();
            if toggle(ui, !by_length, "Count").clicked() {
                c.divide_length = None;
            }
            if toggle(ui, by_length, "Length").clicked() && !by_length {
                c.divide_length = Some(1000.0);
            }
            match &mut c.divide_length {
                Some(l) => {
                    units::length_drag(ui, u, l);
                    *l = l.max(1.0);
                }
                None => count(ui, &mut c.divide_count, 2, 1000),
            }
        }
        ToolOption::ExtendLength => {
            ui.label(o.label());
            units::length_drag(ui, u, &mut c.extend_length)
                .on_hover_text("Used by the By a length method");
            c.extend_length = c.extend_length.max(1.0);
        }
        _ => {}
    }
}

/// Draw the Options Bar ([`HEIGHT`] points, under the Ribbon).
pub fn options_bar(app: &mut FerroApp, ui: &mut egui::Ui) {
    let theme = crate::theme::of(ui);
    ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
    ui.spacing_mut().interact_size.y = 20.0;
    let rect = ui.max_rect();
    app.options_bar_rect = Some(rect);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(rect);
    let ui = &mut child;
    let kind = app.tool.kind;
    if kind == ToolKind::Select {
        let what = match app.editing {
            Some(EditState::Form(_)) => "Editing Form",
            Some(EditState::Type { .. }) => "Editing type",
            Some(EditState::Element(_)) => "Editing element",
            None => "Modify",
        };
        ui.label(RichText::new(what).strong().color(theme.primary));
        ui.separator();
        ui.label(
            RichText::new(
                "Click to select · drag right: window, left: crossing · Shift adds / removes · \
                 double-click edits · type a letter to find a command",
            )
            .weak(),
        );
        return;
    }
    let chip = egui::Frame::new()
        .fill(theme.accent)
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 2));
    chip.show(ui, |ui| {
        ui.label(
            RichText::new(format!("Modify | {}", kind.label()))
                .strong()
                .color(theme.on_accent),
        );
    });
    let methods = kind.methods();
    if !methods.is_empty() {
        ui.separator();
        let current = app.tool.method().map(|m| m.label).unwrap_or_default();
        let mut chosen = None;
        egui::ComboBox::from_id_salt("tool_method")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (i, m) in methods.iter().enumerate() {
                    if ui
                        .selectable_label(m.label == current, m.label)
                        .on_hover_text(m.key)
                        .clicked()
                    {
                        chosen = Some(i);
                    }
                }
            })
            .response
            .on_hover_text("Drawing method (Tab: next, Shift+Tab: previous)");
        if let Some(i) = chosen {
            app.choose_method(i);
        }
    }
    let mut angle = None;
    for o in kind.options() {
        ui.separator();
        if let Some(a) = option_ui(app, ui, *o) {
            angle = Some(a);
        }
    }
    if let Some(a) = angle {
        app.vcb = format!("{}°", a.to_degrees());
        app.apply_vcb();
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        if ui
            .button("Cancel")
            .on_hover_text("End the command (Esc)")
            .clicked()
        {
            app.end_command();
        }
        let pending = app.tool.awaiting_confirm() || (kind.is_chain() && app.tool.is_active());
        if pending
            && ui
                .button("Finish")
                .on_hover_text("Finish (FE or Enter)")
                .clicked()
        {
            app.vcb.clear();
            app.finish_current();
        }
    });
}
