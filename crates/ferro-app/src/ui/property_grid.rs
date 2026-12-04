//! The property grid (ADR 0022 amendment 3): Properties rows generated from
//! a schema per element body instead of a hand-written panel per element.
//!
//! A schema row names a value in the body's JSON (the same serde form the
//! `.fro` file stores), its kind (a quantity with its `QuantitySpec`, a
//! count, text, a yes / no, a choice of stable snake_case names, or an
//! element reference) and the argument of the element's own `set_<noun>`
//! command that changes it. Editing a row builds that command through
//! `AnyCommand::from_tool`, so every edit is one command and one undo step,
//! and the panel holds no model logic. Values are internal units (mm,
//! radians); the widgets convert to project units only on screen.
//!
//! Types use the same grid (*Type properties*): their `set_<noun>_type`
//! command (ADR 0018) edits them in place, and [`duplicate`] builds the
//! `create_<noun>_type` command that copies one.

use crate::app::FerroApp;
use crate::units;
use eframe::egui;
use ferro_core::math::QuantitySpec;
use ferro_core::model::family::{FamilyValue, ParameterScope};
use ferro_core::model::{Category, Document, ElementBody, ParamValue, ParameterGroup};
use ferro_core::{AnyCommand, Element, ElementId};
use serde_json::{json, Map, Value};
use ParameterGroup::{Constraints, Data, Dimensions, Graphics, IdentityData, Materials, Mep, Text};

/// What a row holds and how it is edited.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RowValue {
    /// A number in the spec's storage unit, shown in project units.
    Quantity(QuantitySpec),
    /// A whole number (0 = derived, e.g. a stair's riser count).
    Count,
    /// Free text; an empty text is sent as is.
    Text,
    /// Text whose empty value clears the override (`null`).
    OptionalText,
    Bool,
    /// One of these stable snake_case names.
    Choice(&'static [&'static str]),
    /// A level id.
    Level,
    /// A material id.
    Material,
    /// An MEP system type id.
    SystemType,
    /// A button sending `true` (e.g. Reverse).
    Action,
}

const LEN: RowValue = RowValue::Quantity(QuantitySpec::Length);
const ANG: RowValue = RowValue::Quantity(QuantitySpec::Angle);

/// Where a row's current value comes from.
#[derive(Debug, Clone, Copy)]
enum Read {
    /// A JSON pointer into the body (`/top/offset`).
    Body(&'static str),
    /// The element name.
    Name,
    /// The element's type id.
    TypeId,
    /// The element's level (Revit Base Constraint / Level); no row for an
    /// element that takes its level from a host.
    Level,
    /// The total thickness of a layered type.
    Thickness,
    /// Nothing (an action).
    Nothing,
}

/// When a row is shown.
#[derive(Debug, Clone, Copy)]
enum When {
    Always,
    /// The body has a value at this pointer.
    Lacks(&'static str),
    /// The body's string at this pointer equals the text.
    Is(&'static str, &'static str),
}

/// One schema row.
#[derive(Debug, Clone, Copy)]
struct Field {
    label: &'static str,
    read: Read,
    /// Argument path in the command (`top_offset`, `profile/w`). A path
    /// with a `/` starts from the body's value at its first part, so the
    /// other members of that object are sent unchanged.
    arg: &'static str,
    kind: RowValue,
    when: When,
    /// Arguments sent along, read from the body (`top_offset` with
    /// `top_level`, so changing the level keeps the offset).
    keep: &'static [(&'static str, &'static str)],
    /// Constant arguments sent along (`run: 0`).
    fixed: &'static [(&'static str, i64)],
    /// The palette group the row is drawn under (ADR 0029 §2).
    group: ParameterGroup,
    /// UI script id after `prop:` when it is not the label's (kept when a
    /// label was renamed).
    note: Option<&'static str>,
}

const fn b(label: &'static str, path: &'static str, arg: &'static str, kind: RowValue) -> Field {
    Field {
        label,
        read: Read::Body(path),
        arg,
        kind,
        when: When::Always,
        keep: &[],
        fixed: &[],
        group: ParameterGroup::Data,
        note: None,
    }
}

const fn named(label: &'static str) -> Field {
    Field {
        label,
        read: Read::Name,
        arg: "name",
        kind: RowValue::Text,
        when: When::Always,
        keep: &[],
        fixed: &[],
        group: ParameterGroup::Data,
        note: None,
    }
}

/// `f` drawn under group `group`.
const fn g(group: ParameterGroup, mut f: Field) -> Field {
    f.group = group;
    f
}

/// `f` with UI script id `prop:<id>`.
const fn note(mut f: Field, id: &'static str) -> Field {
    f.note = Some(id);
    f
}

/// The level row `label` of a level-hosted element (`level` of its
/// `set_<noun>`).
const fn level(label: &'static str) -> Field {
    Field {
        label,
        read: Read::Level,
        arg: "level",
        kind: RowValue::Level,
        when: When::Always,
        keep: &[],
        fixed: &[],
        group: Constraints,
        note: None,
    }
}

const fn when(mut f: Field, w: When) -> Field {
    f.when = w;
    f
}

const fn keep(mut f: Field, k: &'static [(&'static str, &'static str)]) -> Field {
    f.keep = k;
    f
}

const fn fixed(mut f: Field, x: &'static [(&'static str, i64)]) -> Field {
    f.fixed = x;
    f
}

const fn read(mut f: Field, r: Read) -> Field {
    f.read = r;
    f
}

const LR: &[&str] = &["left", "right"];
const LCR: &[&str] = &["left", "center", "right"];
const TCB: &[&str] = &["top", "center", "bottom"];
const TMB: &[&str] = &["top", "middle", "bottom"];
const ARROWS: &[&str] = &["arrow", "dot", "tick", "none"];
const BASIS: &[&str] = &["paper", "model"];

const LOCATION_LINES: &[&str] = &[
    "wall_centerline",
    "core_centerline",
    "finish_exterior",
    "finish_interior",
];

const WALL: &[Field] = &[
    level("Base Constraint"),
    g(
        Constraints,
        b(
            "Location Line",
            "/location_line",
            "location_line",
            RowValue::Choice(LOCATION_LINES),
        ),
    ),
    g(
        Constraints,
        b("Base Offset", "/base_offset", "base_offset", LEN),
    ),
    g(
        Constraints,
        keep(
            b("Top Constraint", "/top/level", "top_level", RowValue::Level),
            &[("top_offset", "/top/offset")],
        ),
    ),
    g(
        Constraints,
        b("Top Offset", "/top/offset", "top_offset", LEN),
    ),
    g(
        Constraints,
        b("Unconnected Height", "/top/height", "height", LEN),
    ),
];

const FLOOR: &[Field] = &[
    level("Level"),
    note(
        g(
            Constraints,
            b("Height Offset From Level", "/offset", "offset", LEN),
        ),
        "height_offset",
    ),
];

const OPENING: &[Field] = &[
    g(Constraints, b("Position", "/position", "position", LEN)),
    g(Dimensions, b("Width", "/width", "width", LEN)),
    g(Dimensions, b("Height", "/height", "height", LEN)),
    note(
        g(Constraints, b("Sill Height", "/sill", "sill", LEN)),
        "sill",
    ),
];

const COLUMN: &[Field] = &[
    level("Base Level"),
    g(
        Constraints,
        b("Base Offset", "/base_offset", "base_offset", LEN),
    ),
    g(
        Constraints,
        keep(
            b("Top Level", "/top/level", "top_level", RowValue::Level),
            &[("top_offset", "/top/offset")],
        ),
    ),
    g(
        Constraints,
        b("Top Offset", "/top/offset", "top_offset", LEN),
    ),
    g(
        Constraints,
        b("Unconnected Height", "/top/height", "height", LEN),
    ),
    g(Constraints, b("Rotation", "/rotation", "rotation", ANG)),
];

const BEAM: &[Field] = &[
    level("Reference Level"),
    g(
        Constraints,
        b(
            "z-Justification",
            "/z_justification",
            "z_justification",
            RowValue::Choice(TCB),
        ),
    ),
    g(
        Constraints,
        b(
            "y-Justification",
            "/y_justification",
            "y_justification",
            RowValue::Choice(LCR),
        ),
    ),
    g(Constraints, b("Rotation", "/rotation", "rotation", ANG)),
];

const FOUNDATION: &[Field] = &[
    level("Level"),
    g(Constraints, b("Offset", "/offset", "offset", LEN)),
    g(
        Constraints,
        when(
            b("Rotation", "/rotation", "rotation", ANG),
            When::Is("/foundation_kind", "isolated"),
        ),
    ),
];

const GRID: &[Field] = &[
    g(IdentityData, named("Name")),
    g(
        Constraints,
        b("Extent Bottom", "/extent/bottom", "extent/bottom", LEN),
    ),
    g(
        Constraints,
        b("Extent Top", "/extent/top", "extent/top", LEN),
    ),
];

const REFERENCE_PLANE: &[Field] = &[
    g(IdentityData, named("Name")),
    g(
        Dimensions,
        b("Half Width", "/half_size/u", "half_size/u", LEN),
    ),
    g(
        Dimensions,
        b("Half Height", "/half_size/v", "half_size/v", LEN),
    ),
];

const ROOF: &[Field] = &[
    level("Base Level"),
    g(
        Constraints,
        b("Base Offset", "/base_offset", "base_offset", LEN),
    ),
    g(Dimensions, b("Slope", "/shape/edges/0/slope", "slope", ANG)),
    g(
        Dimensions,
        b("Overhang", "/shape/edges/0/overhang", "overhang", LEN),
    ),
    g(
        Dimensions,
        b("Cut-off Height", "/shape/cut_off", "cut_off", LEN),
    ),
    g(
        Constraints,
        b("Extrusion Start", "/shape/start", "extrusion_start", LEN),
    ),
    g(
        Constraints,
        b("Extrusion End", "/shape/end", "extrusion_end", LEN),
    ),
];

const CEILING: &[Field] = &[
    level("Level"),
    g(Constraints, b("Offset", "/offset", "offset", LEN)),
];

const STAIR: &[Field] = &[
    level("Base Level"),
    g(
        Constraints,
        b("Base Offset", "/base_offset", "base_offset", LEN),
    ),
    g(
        Constraints,
        keep(
            b("Top Level", "/top/level", "top_level", RowValue::Level),
            &[("top_offset", "/top/offset")],
        ),
    ),
    g(
        Constraints,
        b("Top Offset", "/top/offset", "top_offset", LEN),
    ),
    g(
        Constraints,
        b("Unconnected Height", "/top/height", "height", LEN),
    ),
    g(
        Dimensions,
        b(
            "Desired Number of Risers",
            "/riser_count",
            "riser_count",
            RowValue::Count,
        ),
    ),
    g(
        Dimensions,
        fixed(
            b("Run Width", "/runs/0/width", "run_width", LEN),
            &[("run", 0)],
        ),
    ),
];

const RAILING: &[Field] = &[
    level("Base Level"),
    g(
        Constraints,
        b("Side", "/side", "side", RowValue::Choice(LR)),
    ),
    g(Constraints, b("Offset", "/offset", "offset", LEN)),
];

const ROOM: &[Field] = &[
    level("Level"),
    g(
        IdentityData,
        b("Number", "/number", "number", RowValue::Text),
    ),
    g(
        Constraints,
        b("Base Offset", "/base_offset", "base_offset", LEN),
    ),
    g(
        Constraints,
        keep(
            b(
                "Upper Limit",
                "/upper_limit/level",
                "top_level",
                RowValue::Level,
            ),
            &[("top_offset", "/upper_limit/offset")],
        ),
    ),
    g(
        Constraints,
        b("Limit Offset", "/upper_limit/offset", "top_offset", LEN),
    ),
    g(
        Constraints,
        b("Unbounded Height", "/upper_limit/height", "height", LEN),
    ),
];

const TEXT_NOTE: &[Field] = &[
    g(Text, b("Text", "/content", "content", RowValue::Text)),
    g(Text, b("Width", "/width", "width", LEN)),
    g(Text, b("Height Override", "/height", "height", LEN)),
    g(
        Text,
        b(
            "Alignment",
            "/align/horizontal",
            "align/horizontal",
            RowValue::Choice(LCR),
        ),
    ),
];

const DIMENSION: &[Field] = &[
    g(Graphics, b("Offset", "/offset", "offset", LEN)),
    g(
        Text,
        b(
            "Value Override",
            "/text_override",
            "text_override",
            RowValue::OptionalText,
        ),
    ),
    g(Text, b("Prefix", "/prefix", "prefix", RowValue::Text)),
    g(Text, b("Suffix", "/suffix", "suffix", RowValue::Text)),
    g(Text, b("Height Override", "/height", "height", LEN)),
];

const ANNOTATION_TAG: &[Field] = &[
    g(Graphics, b("Leader", "/leader", "leader", RowValue::Bool)),
    g(Text, b("Height Override", "/height", "height", LEN)),
];

const MODEL_CURVE: &[Field] = &[g(
    Data,
    read(
        b("Direction", "", "reverse", RowValue::Action),
        Read::Nothing,
    ),
)];

const FAMILY_INSTANCE: &[Field] = &[
    g(
        Constraints,
        b("Flip Facing", "/flip_facing", "flip_facing", RowValue::Bool),
    ),
    g(
        Constraints,
        b("Flip Hand", "/flip_hand", "flip_hand", RowValue::Bool),
    ),
];

const MEP_SIZE: [Field; 5] = [
    g(
        Dimensions,
        b("Diameter", "/size/diameter", "size/diameter", LEN),
    ),
    g(Dimensions, b("Width", "/size/width", "size/width", LEN)),
    g(Dimensions, b("Height", "/size/height", "size/height", LEN)),
    g(
        Dimensions,
        b("Oval Width", "/size/oval/width", "size/oval/width", LEN),
    ),
    g(
        Dimensions,
        b("Oval Height", "/size/oval/height", "size/oval/height", LEN),
    ),
];

const MEP_CURVE: &[Field] = &[
    MEP_SIZE[0],
    MEP_SIZE[1],
    MEP_SIZE[2],
    MEP_SIZE[3],
    MEP_SIZE[4],
    g(
        Constraints,
        b(
            "Horizontal Justification",
            "/horizontal_justification",
            "horizontal_justification",
            RowValue::Choice(LCR),
        ),
    ),
    g(
        Constraints,
        b(
            "Vertical Justification",
            "/vertical_justification",
            "vertical_justification",
            RowValue::Choice(TMB),
        ),
    ),
    g(Constraints, b("Roll", "/roll", "roll", ANG)),
    g(
        Mep,
        b(
            "System Type",
            "/system_type",
            "system_type",
            RowValue::SystemType,
        ),
    ),
];

const FLEX_CURVE: &[Field] = &[
    MEP_SIZE[0],
    MEP_SIZE[1],
    MEP_SIZE[2],
    MEP_SIZE[3],
    MEP_SIZE[4],
    g(
        Mep,
        b(
            "System Type",
            "/system_type",
            "system_type",
            RowValue::SystemType,
        ),
    ),
];

const MEP_SYSTEM: &[Field] = &[
    g(IdentityData, named("Name")),
    g(
        Mep,
        read(
            b("System Type", "", "system_type", RowValue::SystemType),
            Read::TypeId,
        ),
    ),
];

const WORKSET: &[Field] = &[
    g(IdentityData, named("Name")),
    g(
        Graphics,
        b(
            "Visible in All Views",
            "/visible_by_default",
            "visible_by_default",
            RowValue::Bool,
        ),
    ),
    g(
        Data,
        b("Default", "/is_default", "is_default", RowValue::Bool),
    ),
];

const PROFILE_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(Dimensions, b("Profile w", "/profile/w", "profile/w", LEN)),
    g(Dimensions, b("Profile d", "/profile/d", "profile/d", LEN)),
    g(Dimensions, b("Profile h", "/profile/h", "profile/h", LEN)),
    g(Dimensions, b("Profile b", "/profile/b", "profile/b", LEN)),
    g(
        Dimensions,
        b("Profile tw", "/profile/tw", "profile/tw", LEN),
    ),
    g(
        Dimensions,
        b("Profile tf", "/profile/tf", "profile/tf", LEN),
    ),
    g(Dimensions, b("Profile t", "/profile/t", "profile/t", LEN)),
    g(
        Materials,
        b("Material", "/material", "material", RowValue::Material),
    ),
];

const LAYERED_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(
        Dimensions,
        when(
            read(b("Thickness", "", "thickness", LEN), Read::Thickness),
            When::Lacks("/structure/layers/1"),
        ),
    ),
    g(
        Materials,
        when(
            keep(
                b(
                    "Material",
                    "/structure/layers/0/material",
                    "material",
                    RowValue::Material,
                ),
                &[("thickness", "/structure/layers/0/thickness")],
            ),
            When::Lacks("/structure/layers/1"),
        ),
    ),
];

const STAIR_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(Dimensions, b("Max Riser", "/max_riser", "max_riser", LEN)),
    g(Dimensions, b("Min Tread", "/min_tread", "min_tread", LEN)),
    g(
        Dimensions,
        b("Tread Depth", "/tread_depth", "tread_depth", LEN),
    ),
    g(
        Dimensions,
        b("Run Thickness", "/run_thickness", "run_thickness", LEN),
    ),
    g(
        Dimensions,
        b(
            "Landing Thickness",
            "/landing_thickness",
            "landing_thickness",
            LEN,
        ),
    ),
    g(
        Dimensions,
        b("Stringer Width", "/stringer/width", "stringer_width", LEN),
    ),
    g(
        Dimensions,
        b("Stringer Depth", "/stringer/depth", "stringer_depth", LEN),
    ),
    g(
        Materials,
        b("Material", "/material", "material", RowValue::Material),
    ),
];

const RAILING_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(Constraints, b("Height", "/height", "height", LEN)),
    g(
        Dimensions,
        b(
            "Top Rail Diameter",
            "/top_rail_diameter",
            "top_rail_diameter",
            LEN,
        ),
    ),
    g(
        Dimensions,
        b("Baluster Width", "/baluster_width", "baluster_width", LEN),
    ),
    g(
        Dimensions,
        b(
            "Baluster Spacing",
            "/baluster_spacing",
            "baluster_spacing",
            LEN,
        ),
    ),
    g(
        Materials,
        b("Material", "/material", "material", RowValue::Material),
    ),
];

const TEXT_NOTE_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(Text, b("Text Height", "/height", "height", LEN)),
    g(Text, b("Font", "/font", "font", RowValue::Text)),
    g(
        Text,
        b(
            "Size Basis",
            "/size_basis",
            "size_basis",
            RowValue::Choice(BASIS),
        ),
    ),
    g(
        Text,
        b("Bold", "/format/bold", "format/bold", RowValue::Bool),
    ),
    g(
        Text,
        b("Italic", "/format/italic", "format/italic", RowValue::Bool),
    ),
    g(
        Text,
        b(
            "Underline",
            "/format/underline",
            "format/underline",
            RowValue::Bool,
        ),
    ),
    g(
        Graphics,
        b(
            "Leader Arrowhead",
            "/leader_arrowhead",
            "leader_arrowhead",
            RowValue::Choice(ARROWS),
        ),
    ),
    g(
        Graphics,
        b(
            "Background",
            "/background",
            "background",
            RowValue::Choice(&["opaque", "transparent"]),
        ),
    ),
];

const DIMENSION_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(Text, b("Text Height", "/height", "height", LEN)),
    g(Text, b("Font", "/font", "font", RowValue::Text)),
    g(
        Text,
        b(
            "Size Basis",
            "/size_basis",
            "size_basis",
            RowValue::Choice(BASIS),
        ),
    ),
    g(
        Graphics,
        b(
            "Tick Mark",
            "/tick_mark",
            "tick_mark",
            RowValue::Choice(ARROWS),
        ),
    ),
    g(
        Graphics,
        b("Witness Line Gap", "/witness_gap", "witness_gap", LEN),
    ),
    g(
        Graphics,
        b(
            "Witness Line Extension",
            "/witness_extension",
            "witness_extension",
            LEN,
        ),
    ),
];

const ANNOTATION_TAG_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(Text, b("Text Height", "/height", "height", LEN)),
    g(Text, b("Font", "/font", "font", RowValue::Text)),
    g(
        Text,
        b(
            "Size Basis",
            "/size_basis",
            "size_basis",
            RowValue::Choice(BASIS),
        ),
    ),
    g(
        Graphics,
        b(
            "Frame",
            "/frame",
            "frame",
            RowValue::Choice(&["none", "box", "circle", "ellipse"]),
        ),
    ),
];

const FOUNDATION_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(Dimensions, b("Thickness", "/thickness", "thickness", LEN)),
    g(Dimensions, b("Width", "/width", "width", LEN)),
    g(
        Dimensions,
        when(
            b("Heel", "/heel", "heel", LEN),
            When::Is("/foundation_kind", "wall"),
        ),
    ),
    g(
        Dimensions,
        when(
            b("Toe", "/toe", "toe", LEN),
            When::Is("/foundation_kind", "wall"),
        ),
    ),
    g(Dimensions, b("Pad w", "/profile/w", "profile/w", LEN)),
    g(Dimensions, b("Pad d", "/profile/d", "profile/d", LEN)),
    g(
        Materials,
        b("Material", "/material", "material", RowValue::Material),
    ),
];

const FAMILY_TYPE: &[Field] = &[g(IdentityData, named("Type Name"))];

const MEP_CURVE_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(Mep, b("Standard", "/standard", "standard", RowValue::Text)),
    g(
        Materials,
        b("Material", "/material", "material", RowValue::Material),
    ),
    g(Dimensions, b("Thickness", "/thickness", "thickness", LEN)),
];

const MEP_SYSTEM_TYPE: &[Field] = &[
    g(IdentityData, named("Type Name")),
    g(
        IdentityData,
        b(
            "Abbreviation",
            "/abbreviation",
            "abbreviation",
            RowValue::Text,
        ),
    ),
    g(
        Materials,
        b("Material", "/material", "material", RowValue::Material),
    ),
];

/// The MCP noun of an MEP curve category (`pipe`, `flex_duct`…).
fn mep_noun(c: Category) -> Option<&'static str> {
    Some(match c {
        Category::PipeCurves => "pipe",
        Category::DuctCurves => "duct",
        Category::CableTrays => "cable_tray",
        Category::Conduits => "conduit",
        Category::FlexPipeCurves => "flex_pipe",
        Category::FlexDuctCurves => "flex_duct",
        _ => return None,
    })
}

/// The edit command, its id argument and the schema of an element.
/// `None` for bodies edited elsewhere (walls, floors and their types in
/// the Type panel, views, levels, phases…).
fn schema(e: &Element) -> Option<(&'static str, &'static str, &'static [Field])> {
    use ElementBody as B;
    let mep = |set: bool| -> Option<(&'static str, &'static str, &'static [Field])> {
        let n = mep_noun(e.category)?;
        let flex = n.starts_with("flex");
        Some(if set {
            (set_name(n), "id", if flex { FLEX_CURVE } else { MEP_CURVE })
        } else {
            (set_type_name(n), "curve_type", MEP_CURVE_TYPE)
        })
    };
    Some(match &e.body {
        B::Wall(_) => ("set_wall", "wall", WALL),
        B::Floor(_) => ("set_floor", "floor", FLOOR),
        B::Opening(_) => ("set_opening", "opening", OPENING),
        B::Column(_) => ("set_column", "column", COLUMN),
        B::Beam(_) => ("set_beam", "beam", BEAM),
        B::Foundation(_) => ("set_foundation", "foundation", FOUNDATION),
        B::Grid(_) => ("set_grid", "grid", GRID),
        B::ReferencePlane(_) => ("set_reference_plane", "reference_plane", REFERENCE_PLANE),
        B::Roof(_) => ("set_roof", "roof", ROOF),
        B::Ceiling(_) => ("set_ceiling", "ceiling", CEILING),
        B::Stair(_) => ("set_stair", "stair", STAIR),
        B::Railing(_) => ("set_railing", "railing", RAILING),
        B::Room(_) => ("set_room", "room", ROOM),
        B::TextNote(_) => ("set_text_note", "text_note", TEXT_NOTE),
        B::Dimension(_) => ("set_dimension", "dimension", DIMENSION),
        B::AnnotationTag(_) => ("set_annotation_tag", "annotation_tag", ANNOTATION_TAG),
        B::ModelCurve(_) => ("set_model_curve", "model_curve", MODEL_CURVE),
        B::FamilyInstance(_) => ("set_family_instance", "element", FAMILY_INSTANCE),
        B::MepCurve(_) => return mep(true),
        B::MepSystem(_) => ("set_mep_system", "id", MEP_SYSTEM),
        B::Workset(_) => ("set_workset", "workset", WORKSET),
        B::ColumnType(_) => ("set_column_type", "column_type", PROFILE_TYPE),
        B::BeamType(_) => ("set_beam_type", "beam_type", PROFILE_TYPE),
        B::RoofType(_) => ("set_roof_type", "roof_type", LAYERED_TYPE),
        B::CeilingType(_) => ("set_ceiling_type", "ceiling_type", LAYERED_TYPE),
        B::StairType(_) => ("set_stair_type", "stair_type", STAIR_TYPE),
        B::RailingType(_) => ("set_railing_type", "railing_type", RAILING_TYPE),
        B::TextNoteType(_) => ("set_text_note_type", "text_note_type", TEXT_NOTE_TYPE),
        B::DimensionType(_) => ("set_dimension_type", "dimension_type", DIMENSION_TYPE),
        B::AnnotationTagType(_) => (
            "set_annotation_tag_type",
            "annotation_tag_type",
            ANNOTATION_TAG_TYPE,
        ),
        B::FoundationType(_) => ("set_foundation_type", "foundation_type", FOUNDATION_TYPE),
        B::FamilyType(_) => ("set_family_type", "type", FAMILY_TYPE),
        B::MepCurveType(_) => return mep(false),
        B::MepSystemType(_) => ("set_mep_system_type", "mep_system_type", MEP_SYSTEM_TYPE),
        _ => return None,
    })
}

/// `set_<noun>` as a static name (the names are command names).
fn set_name(noun: &str) -> &'static str {
    match noun {
        "pipe" => "set_pipe",
        "duct" => "set_duct",
        "cable_tray" => "set_cable_tray",
        "conduit" => "set_conduit",
        "flex_pipe" => "set_flex_pipe",
        _ => "set_flex_duct",
    }
}

/// `set_<noun>_type` of an MEP curve noun.
fn set_type_name(noun: &str) -> &'static str {
    match noun {
        "pipe" => "set_pipe_type",
        "duct" => "set_duct_type",
        "cable_tray" => "set_cable_tray_type",
        "conduit" => "set_conduit_type",
        "flex_pipe" => "set_flex_pipe_type",
        _ => "set_flex_duct_type",
    }
}

/// One generated Properties row.
#[derive(Debug, Clone)]
pub struct Row {
    /// Revit's name of the parameter ("Base Offset").
    pub label: String,
    /// The palette group it is drawn under.
    pub group: ParameterGroup,
    /// UI script id: the value cell is noted as `prop:<note>`.
    pub note: String,
    pub kind: RowValue,
    /// Current value in internal units (`null` when unset).
    pub value: Value,
    /// The command an edit runs.
    pub command: &'static str,
    /// The element the row belongs to.
    pub owner: ElementId,
    /// Its arguments without the edited value.
    template: Map<String, Value>,
    /// Where the edited value goes in the arguments.
    slot: Vec<String>,
}

impl Row {
    /// The command setting this row to `new` (internal units), or why the
    /// arguments are refused.
    pub fn command_for(&self, new: Value) -> Result<AnyCommand, String> {
        let mut args = self.template.clone();
        put(&mut args, &self.slot, new);
        AnyCommand::from_tool(self.command, &Value::Object(args))
    }

    /// Whether the edited argument is the element's level.
    pub fn is_level(&self) -> bool {
        self.slot.len() == 1 && self.slot[0] == "level"
    }

    /// Whether the edited argument is the type name.
    pub fn is_name(&self) -> bool {
        self.slot.len() == 1 && self.slot[0] == "name"
    }
}

/// The UI script id of a row labelled `label`: `Base Offset` → `base_offset`.
pub fn note_id(label: &str) -> String {
    label.to_lowercase().replace(' ', "_")
}

/// Set `v` at `path` in `obj`, creating objects on the way.
fn put(obj: &mut Map<String, Value>, path: &[String], v: Value) {
    let Some((last, head)) = path.split_last() else {
        return;
    };
    let mut cur = obj;
    for k in head {
        let next = cur
            .entry(k.clone())
            .or_insert_with(|| Value::Object(Map::new()));
        if !next.is_object() {
            *next = Value::Object(Map::new());
        }
        let Value::Object(m) = next else {
            return;
        };
        cur = m;
    }
    cur.insert(last.clone(), v);
}

fn body_json(e: &Element) -> Value {
    serde_json::to_value(&e.body).unwrap_or(Value::Null)
}

/// The rows of `e`: its schema rows, then its family parameter values
/// (instance parameters of an instance, type parameters of a family type).
/// Empty for a body with no schema.
pub fn rows(doc: &Document, e: &Element) -> Vec<Row> {
    let Some((command, id_key, fields)) = schema(e) else {
        return Vec::new();
    };
    let body = body_json(e);
    let mut out = Vec::new();
    for f in fields {
        let shown = match f.when {
            When::Always => true,
            When::Lacks(p) => body.pointer(p).is_none(),
            When::Is(p, v) => body.pointer(p).and_then(Value::as_str) == Some(v),
        };
        if !shown {
            continue;
        }
        let value = match f.read {
            Read::Body(p) => body.pointer(p).cloned(),
            Read::Name => Some(e.name.clone().map(Value::String).unwrap_or(Value::Null)),
            Read::Level => match (e.host_id, e.level_id) {
                (None, Some(l)) => Some(json!(l)),
                _ => continue,
            },
            Read::TypeId => Some(json!(e.type_id)),
            Read::Thickness => match &e.body {
                ElementBody::RoofType(t) => Some(json!(t.structure.thickness())),
                ElementBody::CeilingType(t) => Some(json!(t.structure.thickness())),
                _ => None,
            },
            Read::Nothing => Some(Value::Null),
        };
        // A quantity with no value is not a property of this element
        // (a circle profile has no width, a connected top no height).
        let value = match (value, f.kind) {
            (None, RowValue::Quantity(_)) => continue,
            (None, RowValue::Count) => json!(0),
            (None, RowValue::Bool) => json!(false),
            (None, RowValue::Text | RowValue::OptionalText) => json!(""),
            (None, _) => Value::Null,
            (Some(v), _) => v,
        };
        let mut template = Map::new();
        template.insert(id_key.into(), json!(e.id));
        for (arg, p) in f.keep {
            if let Some(v) = body.pointer(p) {
                template.insert((*arg).into(), v.clone());
            }
        }
        for (arg, v) in f.fixed {
            template.insert((*arg).into(), json!(v));
        }
        let slot: Vec<String> = f.arg.split('/').map(str::to_string).collect();
        if slot.len() > 1 {
            if let Some(root) = body.get(&slot[0]) {
                template.insert(slot[0].clone(), root.clone());
            }
        }
        out.push(Row {
            label: f.label.to_string(),
            group: f.group,
            note: note_id(f.note.unwrap_or(f.label)),
            kind: f.kind,
            value,
            command,
            owner: e.id,
            template,
            slot,
        });
    }
    out.extend(opening_rows(doc, e));
    out.extend(family_rows(doc, e, command, id_key));
    out
}

/// Placement and size rows of a door or window family instance, edited
/// through `set_opening` like an `Opening` body.
fn opening_rows(doc: &Document, e: &Element) -> Vec<Row> {
    if !matches!(e.body, ElementBody::FamilyInstance(_)) {
        return Vec::new();
    }
    let Some(size) = ferro_core::model::opening::opening_size(doc, e) else {
        return Vec::new();
    };
    [
        ("Position", "position", size.position, Constraints),
        ("Width", "width", size.width, Dimensions),
        ("Height", "height", size.height, Dimensions),
        ("Sill Height", "sill", size.sill, Constraints),
    ]
    .into_iter()
    .map(|(label, arg, mm, group)| Row {
        label: label.to_string(),
        group,
        note: arg.to_string(),
        kind: LEN,
        value: json!(mm),
        command: "set_opening",
        owner: e.id,
        template: Map::from_iter([("opening".to_string(), json!(e.id))]),
        slot: vec![arg.to_string()],
    })
    .collect()
}

/// Editable family parameters of a family instance or type, by name.
fn family_rows(doc: &Document, e: &Element, command: &'static str, id_key: &str) -> Vec<Row> {
    let scope = match &e.body {
        ElementBody::FamilyInstance(_) => ParameterScope::Instance,
        ElementBody::FamilyType(_) => ParameterScope::Type,
        _ => return Vec::new(),
    };
    let Some(def) = ferro_core::model::family_type::definition_of(doc, e) else {
        return Vec::new();
    };
    use ferro_core::model::ParameterDataType as D;
    def.parameters
        .iter()
        .filter(|p| p.scope == scope && p.formula.is_none())
        .filter_map(|p| {
            let current = e.param(&p.key).cloned();
            let (kind, value) = match p.data_type {
                D::Quantity(spec) => {
                    let v = current
                        .as_ref()
                        .and_then(ParamValue::as_quantity)
                        .map(|(_, v)| v)
                        .or(match &p.default {
                            Some(FamilyValue::Number(n)) => Some(*n),
                            _ => None,
                        })
                        .unwrap_or(0.0);
                    (RowValue::Quantity(spec), json!(v))
                }
                D::Bool => {
                    let v = match (&current, &p.default) {
                        (Some(ParamValue::Bool(b)), _) => *b,
                        (None, Some(FamilyValue::Bool(b))) => *b,
                        _ => false,
                    };
                    (RowValue::Bool, json!(v))
                }
                D::Text => {
                    let v = match (&current, &p.default) {
                        (Some(ParamValue::Text(t)), _) => t.clone(),
                        (None, Some(FamilyValue::Text(t))) => t.clone(),
                        _ => String::new(),
                    };
                    (RowValue::Text, json!(v))
                }
                _ => return None,
            };
            let mut template = Map::new();
            template.insert(id_key.into(), json!(e.id));
            Some(Row {
                label: p.name.clone(),
                group: Data,
                note: note_id(&p.name),
                kind,
                value,
                command,
                owner: e.id,
                template,
                slot: vec!["values".into(), p.name.clone()],
            })
        })
        .collect()
}

/// Whether the property grid edits this element's own name (its
/// `set_<noun>` takes `name`), so the generic Name row is left out.
pub fn edits_name(e: &Element) -> bool {
    schema(e).is_some_and(|(_, _, f)| f.iter().any(|f| matches!(f.read, Read::Name)))
}

/// Whether `e` is a type the Type properties section edits.
pub fn is_edited_type(e: &Element) -> bool {
    use ElementBody as B;
    matches!(
        e.body,
        B::ColumnType(_)
            | B::BeamType(_)
            | B::RoofType(_)
            | B::CeilingType(_)
            | B::StairType(_)
            | B::RailingType(_)
            | B::TextNoteType(_)
            | B::DimensionType(_)
            | B::AnnotationTagType(_)
            | B::FoundationType(_)
            | B::FamilyType(_)
            | B::MepCurveType(_)
            | B::MepSystemType(_)
    )
}

/// Types of the same kind as type `t` (same body kind and category; same
/// family for a family type), sorted by name.
pub fn sibling_types(doc: &Document, t: &Element) -> Vec<(ElementId, String)> {
    let kind = std::mem::discriminant(&t.body);
    let family = t.as_family_type().map(|f| f.family);
    let mut v: Vec<(ElementId, String)> = doc
        .elements()
        .filter(|o| {
            std::mem::discriminant(&o.body) == kind
                && o.category == t.category
                && o.as_family_type().map(|f| f.family) == family
        })
        .map(|o| (o.id, crate::ui::element_label(o)))
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

/// A name for a copy of type `t` not used by its siblings: `"<name> 2"`,
/// `"<name> 3"`…
pub fn unique_copy_name(doc: &Document, t: &Element) -> String {
    let taken: Vec<String> = sibling_types(doc, t).into_iter().map(|s| s.1).collect();
    let base = t.label();
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|n| !taken.contains(n))
        .unwrap_or(base)
}

/// The `create_<noun>_type` command copying type `t` under `name`
/// (Revit Type Properties > Duplicate). `None` for walls and floors (the
/// Type panel duplicates them with their layers) and non-types.
pub fn duplicate(t: &Element, name: &str) -> Option<AnyCommand> {
    use ElementBody as B;
    let body = body_json(t);
    let get = |k: &str| body.get(k).cloned().unwrap_or(Value::Null);
    let layers = || {
        body.pointer("/structure/layers")
            .cloned()
            .unwrap_or(Value::Null)
    };
    let (cmd, args): (&str, Value) = match &t.body {
        B::ColumnType(_) => (
            "create_column_type",
            json!({"profile": get("profile"), "material": get("material"), "category": t.category}),
        ),
        B::BeamType(_) => (
            "create_beam_type",
            json!({"profile": get("profile"), "material": get("material")}),
        ),
        B::RoofType(_) => ("create_roof_type", json!({ "layers": layers() })),
        B::CeilingType(_) => ("create_ceiling_type", json!({ "layers": layers() })),
        B::StairType(_) => (
            "create_stair_type",
            json!({"max_riser": get("max_riser"), "min_tread": get("min_tread"),
                   "tread_depth": get("tread_depth"), "run_thickness": get("run_thickness"),
                   "landing_thickness": get("landing_thickness"),
                   "stringer_width": body.pointer("/stringer/width"),
                   "stringer_depth": body.pointer("/stringer/depth"),
                   "material": get("material")}),
        ),
        B::RailingType(_) | B::TextNoteType(_) | B::DimensionType(_) | B::AnnotationTagType(_) => {
            let mut m = body.as_object().cloned().unwrap_or_default();
            m.remove("kind");
            let cmd = match &t.body {
                B::RailingType(_) => "create_railing_type",
                B::TextNoteType(_) => "create_text_note_type",
                B::DimensionType(_) => "create_dimension_type",
                _ => "create_annotation_tag_type",
            };
            (cmd, Value::Object(m))
        }
        B::FoundationType(ft) => {
            let mut a = json!({"kind": get("foundation_kind"), "profile": get("profile"),
                   "thickness": get("thickness"), "material": get("material")});
            if ft.kind == ferro_core::model::FoundationKind::Wall {
                if let Some(m) = a.as_object_mut() {
                    for k in ["width", "heel", "toe"] {
                        m.insert(k.into(), get(k));
                    }
                }
            }
            if let (Some(l), Some(m)) = (body.pointer("/structure/layers"), a.as_object_mut()) {
                m.insert("layers".into(), l.clone());
            }
            ("create_foundation_type", a)
        }
        B::FamilyType(f) => (
            "create_family_type",
            json!({"family": f.family, "from_type": t.id}),
        ),
        B::MepCurveType(_) => {
            let cmd = match mep_noun(t.category)? {
                "pipe" => "create_pipe_type",
                "duct" => "create_duct_type",
                "cable_tray" => "create_cable_tray_type",
                "conduit" => "create_conduit_type",
                "flex_pipe" => "create_flex_pipe_type",
                _ => "create_flex_duct_type",
            };
            (cmd, json!({ "from_type": t.id }))
        }
        B::MepSystemType(_) => (
            "create_mep_system_type",
            json!({"category": t.category, "classification": get("classification"),
                   "abbreviation": get("abbreviation"), "material": get("material"),
                   "ifc_predefined": get("ifc_predefined")}),
        ),
        _ => return None,
    };
    let mut m = args.as_object().cloned().unwrap_or_default();
    m.retain(|_, v| !v.is_null());
    m.insert("name".into(), json!(name));
    AnyCommand::from_tool(cmd, &Value::Object(m)).ok()
}

/// `snake_case` → `Snake case` for a choice shown on screen.
fn pretty(s: &str) -> String {
    let s = s.replace('_', " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => s,
    }
}

/// Elements offered by a reference row of `owner`, sorted by name. MEP
/// system types are those of the owner's domain (piping, duct, cable tray
/// or conduit), as `set_<noun>` requires.
fn choices(doc: &Document, kind: RowValue, owner: ElementId) -> Vec<(ElementId, String)> {
    use ferro_core::model::mep::curve::domain_of;
    let owner = doc.get(owner);
    let domain = owner.and_then(|o| match &o.body {
        ElementBody::MepCurve(_) => Some(domain_of(o.category)),
        ElementBody::MepSystem(_) => match doc.get(o.type_id?).map(|t| &t.body) {
            Some(ElementBody::MepSystemType(t)) => Some(t.classification.domain()),
            _ => None,
        },
        _ => None,
    });
    let mut v: Vec<(ElementId, String)> = doc
        .elements()
        .filter(|e| match (kind, &e.body) {
            (RowValue::Level, _) => e.as_level().is_some(),
            (RowValue::Material, ElementBody::Material(_)) => true,
            (RowValue::SystemType, ElementBody::MepSystemType(t)) => {
                domain.is_none_or(|d| t.classification.domain() == d)
            }
            _ => false,
        })
        .map(|e| (e.id, crate::ui::element_label(e)))
        .collect();
    v.sort_by(|a, b| a.1.cmp(&b.1));
    v
}

/// A drag box for a quantity stored in its spec's storage unit, shown in
/// the project's unit. Returns the response; `v` changes while dragging or
/// typing.
fn quantity_drag(
    ui: &mut egui::Ui,
    u: &ferro_core::model::project_settings::ProjectUnits,
    spec: QuantitySpec,
    v: &mut f64,
) -> egui::Response {
    if spec == QuantitySpec::Length {
        return units::length_drag(ui, u, v);
    }
    let unit = u.display_unit(spec);
    let mut shown = unit.from_storage(*v);
    let mut d = egui::DragValue::new(&mut shown)
        .speed(if spec == QuantitySpec::Angle {
            1.0
        } else {
            0.1
        })
        .suffix(format!(" {}", unit.symbol))
        // Typed values apply on Enter / focus loss, not per keystroke
        // (one command and one undo step per edit).
        .update_while_editing(false);
    if let Some(n) = units::decimals(u, spec) {
        d = d.fixed_decimals(n as usize);
    }
    let r = ui.add(d);
    if r.changed() && shown.is_finite() {
        *v = unit.to_storage(shown);
    }
    r
}

impl FerroApp {
    /// Draw `rows` inside the Properties grid (two columns) and run the
    /// command of the row edited this frame, if any. `salt` keeps the edit
    /// buffers of two grids on screen apart. `skip_name` leaves out the
    /// name row (shown by the generic Name row instead).
    pub(crate) fn property_grid_ui(
        &mut self,
        ui: &mut egui::Ui,
        rows: &[Row],
        salt: &str,
        skip_name: bool,
    ) {
        let u = self.doc().project().settings.units.clone();
        let mut edit: Option<(String, AnyCommand)> = None;
        for (i, row) in rows.iter().enumerate() {
            if skip_name && row.is_name() {
                continue;
            }
            let key = egui::Id::unique(("ferro_property_grid", salt, i, &row.label, row.command));
            ui.label(&row.label);
            // The value cell, for the UI script driver: `prop:<label>`
            // ("prop:unconnected_height", ADR 0023).
            let note_id = format!("prop:{}", row.note);
            let note = |ui: &egui::Ui, r: &egui::Response| {
                crate::ui::drawn::note(ui, &note_id, &row.label, r.rect);
            };
            let new = match row.kind {
                RowValue::Quantity(spec) => {
                    let current = row.value.as_f64().unwrap_or(0.0);
                    let mut v: f64 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(current);
                    let r = quantity_drag(ui, &u, spec, &mut v);
                    note(ui, &r);
                    if r.dragged() {
                        ui.ctx().data_mut(|d| d.insert_temp(key, v));
                        None
                    } else if r.drag_stopped() || r.changed() {
                        ui.ctx().data_mut(|d| d.remove::<f64>(key));
                        ((v - current).abs() > ferro_core::math::tol::VERTEX_TOL).then(|| json!(v))
                    } else {
                        None
                    }
                }
                RowValue::Count => {
                    let current = row.value.as_u64().unwrap_or(0);
                    let mut v: u64 = ui.ctx().data(|d| d.get_temp(key)).unwrap_or(current);
                    let r = ui.add(egui::DragValue::new(&mut v).speed(0.1).range(0..=1000));
                    if r.dragged() {
                        ui.ctx().data_mut(|d| d.insert_temp(key, v));
                        None
                    } else if r.drag_stopped() || r.changed() {
                        ui.ctx().data_mut(|d| d.remove::<u64>(key));
                        (v != current).then(|| json!(v))
                    } else {
                        None
                    }
                }
                RowValue::Text | RowValue::OptionalText => {
                    let current = row.value.as_str().unwrap_or_default().to_string();
                    let mut buf: String = ui
                        .ctx()
                        .data(|d| d.get_temp(key))
                        .unwrap_or(current.clone());
                    let r = ui.text_edit_singleline(&mut buf);
                    note(ui, &r);
                    if r.lost_focus() {
                        ui.ctx().data_mut(|d| d.remove::<String>(key));
                        (buf != current).then(|| {
                            if buf.is_empty() && row.kind == RowValue::OptionalText {
                                Value::Null
                            } else {
                                json!(buf)
                            }
                        })
                    } else {
                        if r.has_focus() {
                            ui.ctx().data_mut(|d| d.insert_temp(key, buf));
                        }
                        None
                    }
                }
                RowValue::Bool => {
                    let mut on = row.value.as_bool().unwrap_or(false);
                    let r = ui.checkbox(&mut on, "");
                    note(ui, &r);
                    r.changed().then(|| json!(on))
                }
                RowValue::Choice(names) => {
                    let current = row.value.as_str().unwrap_or_default().to_string();
                    let mut chosen = current.clone();
                    let r = egui::ComboBox::from_id_salt(key)
                        .selected_text(pretty(&chosen))
                        .show_ui(ui, |ui| {
                            for n in names {
                                let r = ui.selectable_value(&mut chosen, n.to_string(), pretty(n));
                                crate::ui::drawn::note(
                                    ui,
                                    &format!("{note_id}:{n}"),
                                    &pretty(n),
                                    r.rect,
                                );
                            }
                        });
                    note(ui, &r.response);
                    (chosen != current).then(|| json!(chosen))
                }
                RowValue::Level | RowValue::Material | RowValue::SystemType => {
                    let current = row.value.as_u64();
                    let list = choices(self.doc(), row.kind, row.owner);
                    let shown = list
                        .iter()
                        .find(|(id, _)| Some(id.0) == current)
                        .map(|(_, n)| n.clone())
                        // No level: a top with its own height (Revit's
                        // "Unconnected").
                        .unwrap_or_else(|| match (row.kind, current) {
                            (RowValue::Level, None) => "Unconnected".into(),
                            _ => "—".into(),
                        });
                    let mut chosen = current;
                    let r = egui::ComboBox::from_id_salt(key)
                        .selected_text(shown)
                        .show_ui(ui, |ui| {
                            for (id, n) in &list {
                                let r = ui.selectable_value(&mut chosen, Some(id.0), n);
                                crate::ui::drawn::note(
                                    ui,
                                    &format!("{note_id}:{}", self::note_id(n)),
                                    n,
                                    r.rect,
                                );
                            }
                        });
                    note(ui, &r.response);
                    (chosen != current).then(|| json!(chosen))
                }
                RowValue::Action => ui
                    .small_button("Reverse")
                    .on_hover_text("Flip the direction of the curve")
                    .clicked()
                    .then_some(json!(true)),
            };
            ui.end_row();
            if let (Some(v), None) = (new, &edit) {
                match row.command_for(v) {
                    Ok(c) => edit = Some((row.label.clone(), c)),
                    Err(e) => self.say(format!("{}: {e}", row.label), true),
                }
            }
        }
        if let Some((_, c)) = edit {
            self.run(c);
        }
    }

    /// The *Type properties* section of an element whose type the grid
    /// edits: the type's rows, *Duplicate* (a copy the element switches to,
    /// one undo step) and a type count.
    pub(crate) fn type_properties_ui(&mut self, ui: &mut egui::Ui, e: &Element) {
        let Some(t) = e.type_id.and_then(|t| self.doc().get(t)).cloned() else {
            return;
        };
        if !is_edited_type(&t) {
            return;
        }
        let rows = rows(self.doc(), &t);
        let users = self
            .doc()
            .elements()
            .filter(|x| x.type_id == Some(t.id) && x.id != t.id)
            .count();
        let title = format!("Type properties: {}", t.label());
        crate::ui::panel::section(ui, ("ferro_type_props", t.id), &title, None, true, |ui| {
            ui.label(crate::theme::typography::caption_text(format!(
                "Edits apply to every element of this type ({users})."
            )));
            crate::ui::panel::table(ui, ("type_props", t.id), |ui| {
                self.property_grid_ui(ui, &rows, "type", false)
            });
            let r = ui
                .button("Duplicate…")
                .on_hover_text("Copy this type under a new name and use the copy for this element");
            crate::ui::drawn::note(ui, "prop:duplicate_type", "Duplicate…", r.rect);
            if r.clicked() {
                self.duplicate_type_for(&t, Some(e.id));
            }
        });
    }

    /// Duplicate type `t` and, when given, switch `user` to the copy, as one
    /// undo step.
    pub(crate) fn duplicate_type_for(&mut self, t: &Element, user: Option<ElementId>) {
        let name = unique_copy_name(self.doc(), t);
        let Some(create) = duplicate(t, &name) else {
            self.say("This type is duplicated in the Type panel", true);
            return;
        };
        let opened = self.session.begin_group("Duplicate type", self.ctx());
        let mut ok = self.run(create);
        let copy = self
            .doc()
            .elements()
            .filter(|o| o.name.as_deref() == Some(name.as_str()))
            .map(|o| o.id)
            .max();
        if let (true, Some(user), Some(copy)) = (ok, user, copy) {
            ok = self.run(
                ferro_core::ops::bim_commands::SetElementType {
                    element: user,
                    element_type: copy,
                }
                .into(),
            );
        }
        if opened {
            if ok {
                self.session.end_group();
            } else {
                self.session.cancel_group();
            }
            self.refresh_view();
        }
        if ok {
            if let Some(user) = user {
                *self.interaction.selection_mut() = [user].into_iter().collect();
            }
            self.say(format!("Created type {name}"), false);
        }
    }
}

pub mod palette;

#[cfg(test)]
mod tests;
