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
use crate::theme::{spacing, typography};
use crate::tools::{CurveOptions, MepTool, SlopeMode, ToolKind, ToolOption};
use crate::ui::type_edit::{types_of, EditState};
use crate::units;
use eframe::egui::{self, Align, Layout, Margin, RichText, Vec2};
use ferro_core::algo::CornerStyle;
use ferro_core::model::bim::LocationLine;
use ferro_core::model::mep::{
    HorizontalJustification, MepSize, SystemClassification, VerticalJustification,
};
use ferro_core::model::project_settings::ProjectUnits;
use ferro_core::model::{Category, ElementBody};
use ferro_core::ops::mep_commands::CreateMepSystemType;
use ferro_core::ElementId;

/// Height of the Options Bar, points.
pub const HEIGHT: f32 = 32.0;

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
        .fill(style.visuals.panel_fill)
        .inner_margin(Margin::symmetric(10, 0))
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
    let r = ui.add(b);
    super::drawn::note(ui, &super::drawn::option_key(label), "", r.rect);
    r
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
            super::drawn::note(ui, &super::drawn::option_key("angle"), "", r.rect);
            if r.changed() && deg.is_finite() {
                opts.angle = Some(deg.to_radians());
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let apply = ui.button("Rotate");
            super::drawn::note(ui, &super::drawn::option_key("apply angle"), "", apply.rect);
            if (apply.clicked() || enter) && deg.abs() > 1e-6 {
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
        ToolOption::MepType
        | ToolOption::MepSystemType
        | ToolOption::MepSize
        | ToolOption::MepOffset
        | ToolOption::MepSlope
        | ToolOption::MepJustification
        | ToolOption::MepInherit => {
            if let Some(t) = MepTool::of(app.interaction.tool().kind) {
                let add = mep_option_ui(app, ui, o, t, &mut opts.mep[t.index()]);
                if let Some(c) = add {
                    opts.mep[t.index()].system_type = add_system_type(app, t, c);
                }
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

/// Revit's template name of a system type of classification `c`, offered
/// by the System list before the document has one.
fn standard_system_name(c: SystemClassification) -> Option<&'static str> {
    use SystemClassification as S;
    Some(match c {
        S::SupplyHydronic => "Hydronic Supply",
        S::ReturnHydronic => "Hydronic Return",
        S::DomesticHotWater => "Domestic Hot Water",
        S::DomesticColdWater => "Domestic Cold Water",
        S::Sanitary => "Sanitary",
        S::Vent => "Vent",
        S::Storm => "Storm",
        S::FireProtectionWet => "Fire Protection Wet",
        S::FireProtectionDry => "Fire Protection Dry",
        S::FireProtectionPreAction => "Fire Protection Pre-Action",
        S::FireProtectionOther => "Fire Protection Other",
        S::OtherPipe => "Other",
        S::SupplyAir => "Supply Air",
        S::ReturnAir => "Return Air",
        S::ExhaustAir => "Exhaust Air",
        S::OtherAir => "Other Air",
        _ => return None,
    })
}

/// The standard system types of the tool's domain the document lacks
/// (no system type of that name yet), in classification order.
fn missing_system_types(
    existing: &[(ElementId, String)],
    t: MepTool,
) -> Vec<(SystemClassification, &'static str)> {
    SystemClassification::ALL
        .iter()
        .filter(|c| c.domain() == t.domain())
        .filter_map(|c| standard_system_name(*c).map(|n| (*c, n)))
        .filter(|(_, n)| !existing.iter().any(|e| e.1 == *n))
        .collect()
}

/// Create the standard system type of classification `c` (one
/// `create_mep_system_type`) and return it, for the System list.
fn add_system_type(app: &mut FerroApp, t: MepTool, c: SystemClassification) -> Option<ElementId> {
    let name = standard_system_name(c)?;
    let cmd = CreateMepSystemType {
        category: None,
        name: name.into(),
        classification: c,
        abbreviation: None,
        material: None,
        ifc_predefined: None,
    };
    app.run(cmd.into());
    system_types(app, t)
        .into_iter()
        .find(|x| x.1 == name)
        .map(|x| x.0)
}

/// The MEP system types of the tool's domain, sorted by name.
fn system_types(app: &FerroApp, t: MepTool) -> Vec<(ElementId, String)> {
    let mut v: Vec<(ElementId, String)> = app
        .doc()
        .elements()
        .filter_map(|e| match &e.body {
            ElementBody::MepSystemType(s) if s.classification.domain() == t.domain() => {
                Some((e.id, e.label()))
            }
            _ => None,
        })
        .collect();
    v.sort_by_key(|a| a.1.to_lowercase());
    v
}

/// Whether the tool's size is rectangular now (the picked type's shape,
/// else the typed size, else the category's default).
fn rectangular(app: &FerroApp, t: MepTool, o: &crate::tools::MepOptions) -> bool {
    if let Some(ElementBody::MepCurveType(ty)) = o
        .curve_type
        .and_then(|id| app.doc().get(id))
        .map(|e| &e.body)
    {
        return ty.shape.size_shape() == "rectangular";
    }
    match o.size {
        Some(s) => matches!(s, MepSize::Rectangular { .. }),
        None => matches!(t, MepTool::Duct | MepTool::CableTray),
    }
}

/// One MEP option (ADR 0019 §12): type, system, size, middle elevation,
/// slope, justification, inherit. Returns the classification of a
/// standard system type picked from the System list that the document
/// does not have yet (the caller creates it).
fn mep_option_ui(
    app: &FerroApp,
    ui: &mut egui::Ui,
    o: ToolOption,
    t: MepTool,
    m: &mut crate::tools::MepOptions,
) -> Option<SystemClassification> {
    let mut add = None;
    let u = app.doc().project().settings.units.clone();
    match o {
        ToolOption::MepType => {
            ui.label(o.label());
            type_combo(ui, app, "ob_mep_type", t.category(), &mut m.curve_type);
        }
        ToolOption::MepSystemType => {
            ui.label(o.label());
            let types = system_types(app, t);
            let name = |id: Option<ElementId>| {
                id.and_then(|id| types.iter().find(|x| x.0 == id))
                    .map(|x| x.1.clone())
                    .unwrap_or_else(|| "Undefined".into())
            };
            egui::ComboBox::from_id_salt("ob_mep_system")
                .selected_text(name(m.system_type))
                .width(110.0)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut m.system_type, None, "Undefined");
                    for (id, n) in &types {
                        ui.selectable_value(&mut m.system_type, Some(*id), n);
                    }
                    // Revit's template types, added to the document when
                    // first picked.
                    for (c, n) in missing_system_types(&types, t) {
                        if ui.selectable_label(false, n).clicked() {
                            add = Some(c);
                        }
                    }
                });
        }
        ToolOption::MepSize => {
            ui.label(o.label());
            let on = m.size.is_some();
            if toggle(ui, !on, "Type default")
                .on_hover_text("Use the type's default size (d=, w=, h= type a size)")
                .clicked()
            {
                m.size = if on {
                    None
                } else if rectangular(app, t, m) {
                    Some(MepSize::Rectangular {
                        width: 400.0,
                        height: 200.0,
                    })
                } else {
                    Some(MepSize::Round { diameter: 50.0 })
                };
            }
            match &mut m.size {
                Some(MepSize::Round { diameter }) => {
                    ui.label("Ø");
                    units::length_drag(ui, &u, diameter);
                    *diameter = diameter.max(1.0);
                }
                Some(MepSize::Rectangular { width, height }) => {
                    units::length_drag(ui, &u, width);
                    ui.label("×");
                    units::length_drag(ui, &u, height);
                    *width = width.max(1.0);
                    *height = height.max(1.0);
                }
                Some(MepSize::Oval { oval }) => {
                    units::length_drag(ui, &u, &mut oval.width);
                    ui.label("×");
                    units::length_drag(ui, &u, &mut oval.height);
                }
                None => {}
            }
        }
        ToolOption::MepOffset => {
            ui.label(o.label());
            units::length_drag(ui, &u, &mut m.offset)
                .on_hover_text("Height of the centre line above the level (o= in the value box)");
        }
        ToolOption::MepSlope => {
            ui.label(o.label());
            for (mode, label, tip) in [
                (SlopeMode::Off, "Off", "Draw level runs"),
                (
                    SlopeMode::Up,
                    "Up",
                    "Each point after the first rises by the slope",
                ),
                (
                    SlopeMode::Down,
                    "Down",
                    "Each point after the first falls by the slope",
                ),
            ] {
                if toggle(ui, m.slope == mode, label)
                    .on_hover_text(tip)
                    .clicked()
                {
                    m.slope = mode;
                }
            }
            if m.slope != SlopeMode::Off {
                let mut pct = m.slope_angle.tan() * 100.0;
                let r = ui.add(
                    egui::DragValue::new(&mut pct)
                        .speed(0.1)
                        .range(0.01..=100.0)
                        .suffix(" %")
                        .max_decimals(2),
                );
                if r.changed() && pct.is_finite() {
                    m.slope_angle = (pct / 100.0).atan();
                }
            }
        }
        ToolOption::MepJustification => {
            ui.label(o.label());
            let h = |j: HorizontalJustification| match j {
                HorizontalJustification::Left => "Left",
                HorizontalJustification::Center => "Centre",
                HorizontalJustification::Right => "Right",
            };
            let v = |j: VerticalJustification| match j {
                VerticalJustification::Top => "Top",
                VerticalJustification::Middle => "Middle",
                VerticalJustification::Bottom => "Bottom",
            };
            egui::ComboBox::from_id_salt("ob_mep_hjust")
                .selected_text(h(m.horizontal))
                .width(64.0)
                .show_ui(ui, |ui| {
                    for j in [
                        HorizontalJustification::Left,
                        HorizontalJustification::Center,
                        HorizontalJustification::Right,
                    ] {
                        ui.selectable_value(&mut m.horizontal, j, h(j));
                    }
                });
            egui::ComboBox::from_id_salt("ob_mep_vjust")
                .selected_text(v(m.vertical))
                .width(64.0)
                .show_ui(ui, |ui| {
                    for j in [
                        VerticalJustification::Top,
                        VerticalJustification::Middle,
                        VerticalJustification::Bottom,
                    ] {
                        ui.selectable_value(&mut m.vertical, j, v(j));
                    }
                });
        }
        ToolOption::MepInherit => {
            if toggle(ui, m.inherit_size, "Inherit size")
                .on_hover_text("A run started on a + connector takes its size")
                .clicked()
            {
                m.inherit_size = !m.inherit_size;
            }
            if toggle(ui, m.inherit_elevation, "Inherit elevation")
                .on_hover_text("A run started on a connector or a curve stays at its height")
                .clicked()
            {
                m.inherit_elevation = !m.inherit_elevation;
            }
        }
        _ => {}
    }
    add
}

/// Draw the Options Bar ([`HEIGHT`] points, under the Ribbon).
pub fn options_bar(app: &mut FerroApp, ui: &mut egui::Ui) {
    let theme = crate::theme::of(ui);
    ui.spacing_mut().item_spacing = Vec2::new(8.0, 0.0);
    ui.spacing_mut().interact_size.y = spacing::ROW;
    let rect = ui.max_rect();
    app.options_bar_rect = Some(rect);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
    );
    child.set_clip_rect(rect);
    let ui = &mut child;
    let kind = app.interaction.tool().kind;
    if kind == ToolKind::Select {
        let what = match app.interaction.editing() {
            // A wall or floor converted to Direct is still that element.
            Some(EditState::Form(e)) if app.interaction.converted_direct() == Some(e) => {
                "Editing element"
            }
            Some(EditState::Form(_)) => "Editing Form",
            Some(EditState::Type { .. }) => "Editing type",
            Some(EditState::Element(_)) => "Editing element",
            None => "Modify",
        };
        ui.label(typography::strong_text(what).color(theme.primary));
        ui.separator();
        let hint = if app.interaction.editing().is_some() {
            "Only what is edited can be picked · Push/Pull or a drawing tool on it edits it freely · \
             FE or Enter finishes · Esc cancels and undoes the edit"
        } else {
            "Click to select · drag right: window, left: crossing · Shift adds / removes · \
             double-click edits · type a letter to find a command"
        };
        ui.label(RichText::new(hint).weak());
        return;
    }
    // Finish and Cancel first, at the right end: a long row of options
    // (a pipe's type, system, size, elevation, slope, justification,
    // inherit) scrolls under them instead of pushing them off screen.
    let mut end = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::right_to_left(Align::Center)),
    );
    if end
        .button("Cancel")
        .on_hover_text("End the command (Esc)")
        .clicked()
    {
        app.end_command();
    }
    let pending = app.interaction.tool().awaiting_confirm()
        || (kind.is_chain() && app.interaction.tool().is_active());
    if pending
        && end
            .button("Finish")
            .on_hover_text("Finish (FE or Enter)")
            .clicked()
    {
        app.vcb.clear();
        app.finish_current();
    }
    let room = egui::Rect::from_min_max(
        rect.min,
        egui::pos2((end.min_rect().left() - 12.0).max(rect.left()), rect.max.y),
    );
    let mut row = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(room)
            .layout(Layout::left_to_right(Align::Center)),
    );
    row.set_clip_rect(room);
    egui::ScrollArea::horizontal()
        .id_salt("options_bar_row")
        .show(&mut row, |ui| {
            ui.set_min_height(room.height());
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                tool_row(app, ui, kind);
            });
        });
}

/// The command's chip, drawing method and options, left to right.
fn tool_row(app: &mut FerroApp, ui: &mut egui::Ui, kind: ToolKind) {
    let theme = crate::theme::of(ui);
    let chip = egui::Frame::new()
        .fill(theme.accent)
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(Margin::symmetric(8, 2));
    chip.show(ui, |ui| {
        ui.label(
            // Copy and Paste run as a Move placing a copy.
            RichText::new(if app.interaction.tool().is_paste() {
                "Modify | Copy".to_string()
            } else {
                format!("Modify | {}", kind.label())
            })
            .strong()
            .color(theme.on_accent),
        );
    });
    let methods = kind.methods();
    if !methods.is_empty() {
        ui.separator();
        let current = app
            .interaction
            .tool()
            .method()
            .map(|m| m.label)
            .unwrap_or_default();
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
    if let Some(name) = work_plane_name(app) {
        ui.separator();
        let r = ui
            .label(format!("Work plane: {name}"))
            .on_hover_text("Tools draw on this plane in this view (Set Work Plane: WP; Clear)");
        crate::ui::drawn::note(ui, "options:work_plane", "Work plane", r.rect);
    }
}

/// Name of the work plane the active view draws on (ADR 0037 §5), if one
/// is set.
fn work_plane_name(app: &FerroApp) -> Option<String> {
    let doc = app.doc();
    let (id, _) = crate::tools::work_plane::active(doc, app.active_view())?;
    doc.get(id).map(|e| e.label())
}
