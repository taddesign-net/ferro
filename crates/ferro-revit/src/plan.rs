//! Ferro → Revit: the operations that make a Revit model match a document.

use crate::parameters::PARAMETER_UID_PREFIX;
use crate::{ft, signature};
use ferro_core::algo::body_mesh;
use ferro_core::geom::Curve;
use ferro_core::model::bim::{
    CompoundStructure, LayerFunction, LocationLine, OpeningKind, WallJoin, WallTop,
};
use ferro_core::model::material::{PhysicalAsset, ThermalAsset};
use ferro_core::model::{generate, join, Document, Element, ElementBody};
use ferro_core::Point2;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Uid of the level created in Revit for elements that have no level.
pub const DEFAULT_LEVEL_UID: &str = "ferro:level:0";

/// Uid the add-in tags Revit's `SiteLocation` with (one per project). It is
/// never deleted: clearing the location in Ferro leaves Revit's as it was.
pub const SITE_LOCATION_UID: &str = "ferro:site_location";

/// What the Revit model already holds: one record per element tagged with a
/// Ferro uid (the add-in scans the model to build this).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RevitState {
    #[serde(default)]
    pub elements: Vec<RevitRecord>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RevitRecord {
    pub ferro_uid: String,
    /// Revit `Element.UniqueId`.
    pub unique_id: String,
    /// Signature of the operation that last wrote the element.
    #[serde(default)]
    pub signature: String,
}

/// A compound-structure layer in Revit terms.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpLayer {
    /// `MaterialFunctionAssignment` name: Structure, Substrate, Insulation,
    /// Finish1 or Membrane.
    pub function: String,
    /// Width in feet (0 for membranes, as Revit requires).
    pub width: f64,
    #[serde(default)]
    pub material_uid: Option<String>,
}

/// A location curve in feet: a line (`mid` absent) or an arc through `mid`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpCurve {
    pub start: [f64; 3],
    pub end: [f64; 3],
    #[serde(default)]
    pub mid: Option<[f64; 3]>,
}

/// One operation for the add-in. Every upsert carries the Ferro `uid` (stored
/// on the Revit element) and a `signature`; lengths are in feet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum RevitOp {
    /// Something the add-in should show the user; changes nothing (e.g.
    /// design options other than the primary ones are not sent yet).
    Warning { code: String, message: String },
    /// Delete the Revit element (skip silently if it is already gone).
    Delete {
        ferro_uid: String,
        unique_id: String,
    },
    /// Create / update a material: colour, and when the Ferro material has
    /// them, a Thermal and a Physical (structural) asset. Asset values are
    /// SI as in `ferro_core::model::material` (not feet); the add-in converts
    /// them with `UnitUtils`. Absent assets are omitted from the JSON, so
    /// materials without assets keep their M3 signature.
    Material {
        uid: String,
        signature: String,
        name: String,
        /// sRGB 0–255.
        color: [u8; 3],
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thermal: Option<ThermalAsset>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        physical: Option<PhysicalAsset>,
    },
    /// Create or update a project shared parameter (GUID `guid`, named
    /// `name`) and bind it to `categories` (`BuiltInCategory` names) under
    /// the `GroupTypeId` member `group` (`"Phasing"`, `"Construction"`,
    /// `"Graphics"`, `"Text"`, `"Mechanical"`…). `spec` is the `SpecTypeId`
    /// member, nested classes dotted (`"Length"`, `"String.Text"`);
    /// `binding` is `"instance"` or `"type"`. Never deleted by a plan.
    ParameterDefinition {
        uid: String,
        signature: String,
        guid: String,
        name: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        description: String,
        spec: String,
        group: String,
        binding: String,
        categories: Vec<String>,
    },
    Level {
        uid: String,
        signature: String,
        name: String,
        elevation: f64,
        /// `Element.Pinned` (ADR 0008). Omitted when false, so unpinned
        /// elements keep their signature.
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// Duplicate a basic wall type and set its compound structure.
    WallType {
        uid: String,
        signature: String,
        name: String,
        layers: Vec<OpLayer>,
        /// Layers before / after the core (`SetNumberOfShellLayers`).
        exterior_shells: usize,
        interior_shells: usize,
    },
    FloorType {
        uid: String,
        signature: String,
        name: String,
        layers: Vec<OpLayer>,
        exterior_shells: usize,
        interior_shells: usize,
    },
    /// `Wall.Create(curve, type, level, height, base_offset, flip: false)`;
    /// then set the top constraint and `WALL_KEY_REF_PARAM`.
    Wall {
        uid: String,
        signature: String,
        name: Option<String>,
        type_uid: String,
        level_uid: String,
        curve: OpCurve,
        base_offset: f64,
        /// Unconnected height (0 when `top_level_uid` is set).
        height: f64,
        #[serde(default)]
        top_level_uid: Option<String>,
        top_offset: f64,
        /// `WallLocationLine` value: 0 centerline, 1 core centerline,
        /// 2 finish exterior, 3 finish interior.
        location_line: i32,
        /// `WallUtils.DisallowWallJoinAtEnd(wall, 0)` when the start's join
        /// state is `disallow` (M5-5.2), else `AllowWallJoinAtEnd`. Omitted
        /// when false, so walls that join keep their signature.
        #[serde(default, skip_serializing_if = "is_false")]
        disallow_join_start: bool,
        /// The same for the end (`DisallowWallJoinAtEnd(wall, 1)`).
        #[serde(default, skip_serializing_if = "is_false")]
        disallow_join_end: bool,
        /// `Wall.AddAttachment(roof, AttachmentLocation.Top)`: the roof the
        /// wall's top is attached to (an `attach` row). Omitted when none,
        /// so unattached walls keep their signature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attach_top_uid: Option<String>,
        /// Phase names for `PHASE_CREATED` / `PHASE_DEMOLISHED` (looked up
        /// by name in Revit). Omitted when the element has no phases, so
        /// unphased elements keep their signature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_created: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_demolished: Option<String>,
        /// `Element.Pinned` (ADR 0008). Omitted when false, so unpinned
        /// elements keep their signature.
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// A `join` row between two native elements (walls, floors; M5-5.2):
    /// `JoinGeometryUtils.JoinGeometry(first, second)` unless they are
    /// joined, then `SwitchJoinOrder` unless `first` is the cutting element
    /// (`IsCuttingElementInJoin`). `uid` is the row's uid; nothing is tagged
    /// in Revit, so the op is re-sent on every sync and must stay
    /// idempotent. Wall pairs whose ends meet are left to Revit's own wall
    /// joins.
    JoinGeometry {
        uid: String,
        signature: String,
        first_uid: String,
        second_uid: String,
    },
    /// `Floor.Create(loops, type, level)`, then `FLOOR_HEIGHTABOVELEVEL_PARAM`.
    /// First loop is the outline (counter-clockwise), then holes (clockwise),
    /// at the level elevation.
    Floor {
        uid: String,
        signature: String,
        name: Option<String>,
        type_uid: String,
        level_uid: String,
        loops: Vec<Vec<[f64; 3]>>,
        offset: f64,
        /// `Floor.Create(…, slopeArrow, slope)`: the top rises from outline
        /// edge `slope.edge` (of the first loop as sent). Omitted when flat,
        /// so flat floors keep their signature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slope: Option<crate::envelope::OpSlope>,
        /// Phase names for `PHASE_CREATED` / `PHASE_DEMOLISHED` (looked up
        /// by name in Revit). Omitted when the element has no phases, so
        /// unphased elements keep their signature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_created: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_demolished: Option<String>,
        /// `Element.Pinned` (ADR 0008). Omitted when false, so unpinned
        /// elements keep their signature.
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// A door or window family instance hosted by a wall, placed at `point`
    /// (on the wall's location line, at the wall base). Size via the type's
    /// width / height; `sill` is above the level.
    Opening {
        uid: String,
        signature: String,
        name: Option<String>,
        /// `door` or `window`.
        kind: String,
        /// `OST_Doors` or `OST_Windows`.
        category: String,
        host_uid: String,
        level_uid: String,
        point: [f64; 3],
        width: f64,
        height: f64,
        sill: f64,
        /// The Ferro uid of the instance's Direct family, sent as a
        /// [`RevitOp::DirectFamily`]: the add-in places that family's
        /// `type_name` instead of a type of the first loaded family.
        /// Omitted otherwise, so other openings keep their signature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        family_uid: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        type_name: Option<String>,
        /// Phase names for `PHASE_CREATED` / `PHASE_DEMOLISHED` (looked up
        /// by name in Revit). Omitted when the element has no phases, so
        /// unphased elements keep their signature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_created: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_demolished: Option<String>,
        /// `Element.Pinned` (ADR 0008). Omitted when false, so unpinned
        /// elements keep their signature.
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// A phase (ADR 0006). The Revit API cannot create phases: the add-in
    /// finds the phase by `name`, else renames the phase at position
    /// `order` (0 = first), else reports a problem. Phases are not tagged.
    Phase {
        uid: String,
        signature: String,
        name: String,
        order: u32,
    },
    /// The project's place on Earth: set `Document.SiteLocation`
    /// (`Latitude`, `Longitude`, `TimeZone`, `PlaceName`). Only planned when
    /// the Ferro project has a location (M5-24.3); `uid` is
    /// [`SITE_LOCATION_UID`].
    SiteLocation {
        uid: String,
        signature: String,
        /// `PlaceName`; empty keeps Revit's.
        place: String,
        /// Radians, north positive (as Revit stores it).
        latitude: f64,
        /// Radians, east positive.
        longitude: f64,
        /// Elevation of the project origin above sea level, feet. Revit's
        /// `SiteLocation.Elevation` is read-only, so the add-in reports it
        /// but does not move the survey point.
        elevation: f64,
        /// `TimeZone`: hours from UTC (Vietnam 7, India 5.5).
        time_zone: f64,
    },
    /// A grid (ADR 0015 §5): `Grid.Create(doc, Line | Arc)` for one curve,
    /// `MultiSegmentGrid.Create` for a chain (the add-in sketches the
    /// curves on a plane at z = 0). Curves in feet at z = 0; `bottom` /
    /// `top` set the vertical extent (`SetVerticalExtents`) when present.
    Grid {
        uid: String,
        signature: String,
        name: String,
        curves: Vec<OpCurve>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bottom: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        top: Option<f64>,
        /// `Element.Pinned` (ADR 0008). Omitted when false.
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// A reference plane (ADR 0015 §5):
    /// `NewReferencePlane(bubble_end, free_end, cut_vector, view)`. The
    /// plane holds the line `bubble_end` → `free_end` (along its x
    /// direction, feet) and the unit `cut_vector` (its y direction).
    ReferencePlane {
        uid: String,
        signature: String,
        name: Option<String>,
        bubble_end: [f64; 3],
        free_end: [f64; 3],
        cut_vector: [f64; 3],
        /// `Element.Pinned` (ADR 0008). Omitted when false.
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// Free-form geometry as a `DirectShape` mesh.
    DirectShape {
        uid: String,
        signature: String,
        name: String,
        /// `BuiltInCategory` name, e.g. `OST_Mass`.
        category: String,
        vertices: Vec<[f64; 3]>,
        triangles: Vec<[u32; 3]>,
        /// Phase names for `PHASE_CREATED` / `PHASE_DEMOLISHED` (looked up
        /// by name in Revit). Omitted when the element has no phases, so
        /// unphased elements keep their signature.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_created: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_demolished: Option<String>,
        /// `Element.Pinned` (ADR 0008). Omitted when false, so unpinned
        /// elements keep their signature.
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// Duplicate a basic roof type and set its compound structure (layers
    /// top to bottom).
    RoofType {
        uid: String,
        signature: String,
        name: String,
        layers: Vec<OpLayer>,
        exterior_shells: usize,
        interior_shells: usize,
    },
    /// Duplicate a compound ceiling type and set its structure.
    CeilingType {
        uid: String,
        signature: String,
        name: String,
        layers: Vec<OpLayer>,
        exterior_shells: usize,
        interior_shells: usize,
    },
    /// `NewFootPrintRoof(footprint, level, type)` at the level elevation,
    /// then `ROOF_LEVEL_OFFSET_PARAM` = `base_offset` and, per footprint
    /// model curve in `footprint` order, `set_DefinesSlope`,
    /// `set_SlopeAngle` (the add-in sends `tan(slope)`) and `set_Overhang`.
    /// `cut_off` (feet above the base) is sent as
    /// `ROOF_UPTO_LEVEL_OFFSET_PARAM` over the base level.
    FootprintRoof {
        uid: String,
        signature: String,
        name: Option<String>,
        type_uid: String,
        level_uid: String,
        /// Counter-clockwise loop at the level elevation, feet.
        footprint: Vec<[f64; 3]>,
        edges: Vec<crate::envelope::OpRoofEdge>,
        base_offset: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cut_off: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_created: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_demolished: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// `Document.Create.NewRoom(level, UV)` at `point`, then
    /// `ROOM_UPPER_LEVEL` / `ROOM_UPPER_OFFSET` (or the limit offset above
    /// its own level), `ROOM_LOWER_OFFSET`, `ROOM_NAME`, `ROOM_NUMBER`. An
    /// existing room moves to `point`. Revit finds the boundary itself.
    Room {
        uid: String,
        signature: String,
        name: String,
        number: String,
        level_uid: String,
        /// Placement point at the level elevation.
        point: [f64; 3],
        base_offset: f64,
        /// Upper level; `None` = the room's own level.
        #[serde(default)]
        upper_level_uid: Option<String>,
        /// Limit offset above the upper level (or above the base level).
        limit_offset: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_created: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_demolished: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// `NewExtrusionRoof(profile, plane, level, type, start, end)`: the
    /// add-in makes a `ReferencePlane` through `profile` (an open chain in a
    /// vertical plane, feet, absolute z) whose normal is `normal`; `start`
    /// and `end` are measured along it.
    ExtrusionRoof {
        uid: String,
        signature: String,
        name: Option<String>,
        type_uid: String,
        level_uid: String,
        profile: Vec<[f64; 3]>,
        normal: [f64; 3],
        start: f64,
        end: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_created: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_demolished: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// `Ceiling.Create(loops, type, level, slopeArrow, slope)`, then
    /// `CEILING_HEIGHTABOVELEVEL_PARAM` = `offset`. First loop is the
    /// outline (counter-clockwise), then holes (clockwise), at the level
    /// elevation. With `slope`, the add-in draws the slope arrow square to
    /// outline edge `slope.edge`, into the outline.
    Ceiling {
        uid: String,
        signature: String,
        name: Option<String>,
        type_uid: String,
        level_uid: String,
        loops: Vec<Vec<[f64; 3]>>,
        offset: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        slope: Option<crate::envelope::OpSlope>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_created: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        phase_demolished: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// `Document.Create.NewRoomBoundaryLines(sketchPlane, [curve], view)` on
    /// a plan view of the level (a changed line is deleted and drawn again).
    RoomSeparationLine {
        uid: String,
        signature: String,
        level_uid: String,
        /// At the level elevation.
        curve: OpCurve,
        #[serde(default, skip_serializing_if = "is_false")]
        pinned: bool,
    },
    /// An MEP system type (ADR 0019 §11).
    MepSystemType(crate::mep::OpMepSystemType),
    /// A pipe, duct, cable tray, conduit or flex curve (ADR 0019 §11).
    MepCurve(crate::mep::OpMepCurve),
    /// A fitting joining curves (ADR 0019 §11).
    MepFitting(crate::mep::OpMepFitting),
    /// A connection row (ADR 0019 §11).
    MepConnection(crate::mep::OpMepConnection),
    /// An MEP system (ADR 0019 §11).
    MepSystem(crate::mep::OpMepSystem),
    /// A user workset of a workshared Revit document (ADR 0020 §10).
    Workset(crate::worksets::OpWorkset),
    /// The workset of each sent element (ADR 0020 §10).
    WorksetAssignments(crate::worksets::OpWorksetAssignments),
    /// A work plane as a Revit `SketchPlane` (ADR 0037 §6).
    SketchPlane(crate::work_plane::OpSketchPlane),
    /// A text note type (ADR 0016 §7).
    TextNoteType(crate::annotation::OpTextNoteType),
    /// A text note in the plan view of its level (ADR 0016 §7).
    TextNote(crate::annotation::OpTextNote),
    /// A dimension type (ADR 0016 §7).
    DimensionType(crate::annotation::OpDimensionType),
    /// A dimension from element references (ADR 0016 §7).
    Dimension(crate::annotation::OpDimension),
    /// A tag of a sent element (ADR 0016 §7).
    AnnotationTag(crate::annotation::OpAnnotationTag),
    /// A Direct family as a loadable family of free-form solids (ADR 0030 §1).
    DirectFamily(crate::direct_family::OpDirectFamily),
    /// An instance of a Direct family that no wall hosts (ADR 0030 §1).
    FamilyInstance(crate::direct_family::OpFamilyInstance),
}

impl RevitOp {
    pub fn uid(&self) -> &str {
        match self {
            RevitOp::Delete { ferro_uid, .. } => ferro_uid,
            RevitOp::Warning { .. } => "",
            RevitOp::Material { uid, .. }
            | RevitOp::ParameterDefinition { uid, .. }
            | RevitOp::Level { uid, .. }
            | RevitOp::WallType { uid, .. }
            | RevitOp::FloorType { uid, .. }
            | RevitOp::Wall { uid, .. }
            | RevitOp::Floor { uid, .. }
            | RevitOp::Opening { uid, .. }
            | RevitOp::SiteLocation { uid, .. }
            | RevitOp::DirectShape { uid, .. }
            | RevitOp::Grid { uid, .. }
            | RevitOp::ReferencePlane { uid, .. }
            | RevitOp::JoinGeometry { uid, .. }
            | RevitOp::Room { uid, .. }
            | RevitOp::RoomSeparationLine { uid, .. }
            | RevitOp::Phase { uid, .. }
            | RevitOp::RoofType { uid, .. }
            | RevitOp::CeilingType { uid, .. }
            | RevitOp::FootprintRoof { uid, .. }
            | RevitOp::ExtrusionRoof { uid, .. }
            | RevitOp::Ceiling { uid, .. } => uid,
            RevitOp::MepSystemType(o) => &o.uid,
            RevitOp::MepCurve(o) => &o.uid,
            RevitOp::MepFitting(o) => &o.uid,
            RevitOp::MepConnection(o) => &o.uid,
            RevitOp::MepSystem(o) => &o.uid,
            RevitOp::Workset(o) => &o.uid,
            RevitOp::WorksetAssignments(o) => &o.uid,
            RevitOp::SketchPlane(o) => &o.uid,
            RevitOp::TextNoteType(o) => &o.uid,
            RevitOp::TextNote(o) => &o.uid,
            RevitOp::DimensionType(o) => &o.uid,
            RevitOp::Dimension(o) => &o.uid,
            RevitOp::AnnotationTag(o) => &o.uid,
            RevitOp::DirectFamily(o) => &o.uid,
            RevitOp::FamilyInstance(o) => &o.uid,
        }
    }

    fn signature_mut(&mut self) -> Option<&mut String> {
        match self {
            RevitOp::Delete { .. } | RevitOp::Warning { .. } => None,
            RevitOp::Material { signature, .. }
            | RevitOp::ParameterDefinition { signature, .. }
            | RevitOp::Level { signature, .. }
            | RevitOp::WallType { signature, .. }
            | RevitOp::FloorType { signature, .. }
            | RevitOp::Wall { signature, .. }
            | RevitOp::Floor { signature, .. }
            | RevitOp::Opening { signature, .. }
            | RevitOp::SiteLocation { signature, .. }
            | RevitOp::DirectShape { signature, .. }
            | RevitOp::Grid { signature, .. }
            | RevitOp::ReferencePlane { signature, .. }
            | RevitOp::JoinGeometry { signature, .. }
            | RevitOp::Room { signature, .. }
            | RevitOp::RoomSeparationLine { signature, .. }
            | RevitOp::Phase { signature, .. }
            | RevitOp::RoofType { signature, .. }
            | RevitOp::CeilingType { signature, .. }
            | RevitOp::FootprintRoof { signature, .. }
            | RevitOp::ExtrusionRoof { signature, .. }
            | RevitOp::Ceiling { signature, .. } => Some(signature),
            RevitOp::MepSystemType(o) => Some(&mut o.signature),
            RevitOp::MepCurve(o) => Some(&mut o.signature),
            RevitOp::MepFitting(o) => Some(&mut o.signature),
            RevitOp::MepConnection(o) => Some(&mut o.signature),
            RevitOp::MepSystem(o) => Some(&mut o.signature),
            RevitOp::Workset(o) => Some(&mut o.signature),
            RevitOp::WorksetAssignments(o) => Some(&mut o.signature),
            RevitOp::SketchPlane(o) => Some(&mut o.signature),
            RevitOp::TextNoteType(o) => Some(&mut o.signature),
            RevitOp::TextNote(o) => Some(&mut o.signature),
            RevitOp::DimensionType(o) => Some(&mut o.signature),
            RevitOp::Dimension(o) => Some(&mut o.signature),
            RevitOp::AnnotationTag(o) => Some(&mut o.signature),
            RevitOp::DirectFamily(o) => Some(&mut o.signature),
            RevitOp::FamilyInstance(o) => Some(&mut o.signature),
        }
    }

    /// Fill in the signature from the operation's content.
    fn signed(mut self) -> Self {
        if let Some(s) = self.signature_mut() {
            s.clear();
        }
        let text = serde_json::to_string(&self).unwrap_or_default();
        if let Some(s) = self.signature_mut() {
            *s = signature(&text);
        }
        self
    }

    pub(crate) fn signature(&self) -> &str {
        match self {
            RevitOp::Delete { .. } | RevitOp::Warning { .. } => "",
            RevitOp::Material { signature, .. }
            | RevitOp::ParameterDefinition { signature, .. }
            | RevitOp::Level { signature, .. }
            | RevitOp::WallType { signature, .. }
            | RevitOp::FloorType { signature, .. }
            | RevitOp::Wall { signature, .. }
            | RevitOp::Floor { signature, .. }
            | RevitOp::Opening { signature, .. }
            | RevitOp::SiteLocation { signature, .. }
            | RevitOp::DirectShape { signature, .. }
            | RevitOp::Grid { signature, .. }
            | RevitOp::ReferencePlane { signature, .. }
            | RevitOp::JoinGeometry { signature, .. }
            | RevitOp::Room { signature, .. }
            | RevitOp::RoomSeparationLine { signature, .. }
            | RevitOp::Phase { signature, .. }
            | RevitOp::RoofType { signature, .. }
            | RevitOp::CeilingType { signature, .. }
            | RevitOp::FootprintRoof { signature, .. }
            | RevitOp::ExtrusionRoof { signature, .. }
            | RevitOp::Ceiling { signature, .. } => signature,
            RevitOp::MepSystemType(o) => &o.signature,
            RevitOp::MepCurve(o) => &o.signature,
            RevitOp::MepFitting(o) => &o.signature,
            RevitOp::MepConnection(o) => &o.signature,
            RevitOp::MepSystem(o) => &o.signature,
            RevitOp::Workset(o) => &o.signature,
            RevitOp::WorksetAssignments(o) => &o.signature,
            RevitOp::SketchPlane(o) => &o.signature,
            RevitOp::TextNoteType(o) => &o.signature,
            RevitOp::TextNote(o) => &o.signature,
            RevitOp::DimensionType(o) => &o.signature,
            RevitOp::Dimension(o) => &o.signature,
            RevitOp::AnnotationTag(o) => &o.signature,
            RevitOp::DirectFamily(o) => &o.signature,
            RevitOp::FamilyInstance(o) => &o.signature,
        }
    }
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Rounded feet (1e-9 ft ≈ 0.3 nm) so signatures ignore float noise.
pub(crate) fn r(x: f64) -> f64 {
    (x * 1e9).round() / 1e9
}

pub(crate) fn p3(x: f64, y: f64, z: f64) -> [f64; 3] {
    [r(ft(x)), r(ft(y)), r(ft(z))]
}

fn layers(
    st: &CompoundStructure,
    uid_of: &dyn Fn(ferro_core::ElementId) -> Option<String>,
) -> (Vec<OpLayer>, usize, usize) {
    let out: Vec<OpLayer> = st
        .layers
        .iter()
        .map(|l| {
            let (function, width) = match l.function {
                LayerFunction::Structure => ("Structure", l.thickness.mm()),
                LayerFunction::Substrate => ("Substrate", l.thickness.mm()),
                LayerFunction::Insulation => ("Insulation", l.thickness.mm()),
                LayerFunction::Finish => ("Finish1", l.thickness.mm()),
                // Revit membranes have no width; a thick membrane becomes a
                // substrate so the total thickness is kept.
                LayerFunction::Membrane if l.thickness.mm() > 0.0 => {
                    ("Substrate", l.thickness.mm())
                }
                LayerFunction::Membrane => ("Membrane", 0.0),
            };
            OpLayer {
                function: function.into(),
                width: r(ft(width)),
                material_uid: l.material.and_then(uid_of),
            }
        })
        .collect();
    let first = st
        .layers
        .iter()
        .position(|l| l.function == LayerFunction::Structure);
    let last = st
        .layers
        .iter()
        .rposition(|l| l.function == LayerFunction::Structure);
    let (ext, int) = match (first, last) {
        (Some(a), Some(b)) => (a, st.layers.len() - 1 - b),
        _ => (0, 0),
    };
    (out, ext, int)
}

fn location_line(l: LocationLine) -> i32 {
    match l {
        LocationLine::WallCenterline => 0,
        LocationLine::CoreCenterline => 1,
        LocationLine::FinishExterior => 2,
        LocationLine::FinishInterior => 3,
    }
}

pub(crate) fn signed_area(pts: &[Point2]) -> f64 {
    let mut a = 0.0;
    for (i, p) in pts.iter().enumerate() {
        let q = pts[(i + 1) % pts.len()];
        a += p.x * q.y - q.x * p.y;
    }
    a * 0.5
}

/// The `site_location` operation for the project's location, if it has one.
/// Angles stay in radians, elevation goes to feet, the UTC offset to hours.
fn site_location_op(doc: &Document) -> Option<RevitOp> {
    let l = doc.project().settings.location.as_ref()?;
    // Rounded so signatures ignore float noise (1e-12 rad ≈ 6 µm on Earth).
    let rad = |a: f64| (a * 1e12).round() / 1e12;
    Some(RevitOp::SiteLocation {
        uid: SITE_LOCATION_UID.into(),
        signature: String::new(),
        place: l.place.trim().to_string(),
        latitude: rad(l.latitude.rad()),
        longitude: rad(l.longitude.rad()),
        elevation: r(ft(l.elevation.mm())),
        time_zone: l.utc_offset_minutes as f64 / 60.0,
    })
}

/// `join_geometry` operations for the `join` rows between native walls and
/// floors (M5-5.2), in uid order, and the number of native elements left
/// unjoined because their row's `first` is a Form (a direct shape, which
/// Revit cannot join; the Form itself sends its joined body). Wall pairs
/// whose ends meet are left to Revit's wall joins.
fn join_ops(doc: &Document) -> (Vec<RevitOp>, usize) {
    let rows: Vec<&ferro_core::model::Relationship> = doc
        .relationships()
        .filter(|r| r.kind == ferro_core::model::RelationshipKind::Join && r.elements.len() == 2)
        .collect();
    if rows.is_empty() {
        return (Vec::new(), 0);
    }
    let settled = join::settled_wall_pairs(doc);
    let native = |e: &Element| matches!(e.body, ElementBody::Wall(_) | ElementBody::Floor(_));
    let mut ops = Vec::new();
    let mut not_sent = 0;
    for r in rows {
        let (Some(a), Some(b)) = (doc.get(r.elements[0]), doc.get(r.elements[1])) else {
            continue;
        };
        match (native(a), native(b)) {
            (true, true) => {
                if settled.contains(&(a.id.min(b.id), a.id.max(b.id))) {
                    continue;
                }
                ops.push(RevitOp::JoinGeometry {
                    uid: r.uid.to_string(),
                    signature: String::new(),
                    first_uid: a.uid.to_string(),
                    second_uid: b.uid.to_string(),
                });
            }
            (false, true) => not_sent += 1,
            _ => {}
        }
    }
    (ops, not_sent)
}

/// Operations that bring a Revit model holding `state` up to date with
/// `doc`. Order: warnings, deletes, site location, materials, levels and
/// phases, types, walls, floors, openings, direct shapes, join geometry.
/// Elements whose signature is unchanged are skipped.
///
/// Joins (M5-5.2): wall ends whose join state is `disallow` carry
/// `disallow_join_start` / `_end`; `join` rows between native walls and
/// floors become `join_geometry` ops (see [`join_ops`]); a native element
/// joined to a Form is sent unjoined with one `warning`
/// (`ferro.revit.join_not_sent`).
///
/// Cuts (M5-5.3): Forms send their cut body; voids are not sent; native
/// walls and floors with cut rows are sent uncut with one `warning`
/// (`ferro.revit.cut_not_sent`).
///
/// Design options (ADR 0006): Revit gets the primary combination. When
/// other open options exist, a `warning` (`ferro.revit.design_options`)
/// says they are not sent; when the primary combination cannot be resolved
/// (conflicting or stale option layers), a `warning`
/// (`ferro.revit.design_option_failed`) and the shared model are sent.
/// The combination is regenerated with `kernel` (the session's), so cut
/// Forms an option layer changes keep their cut body (M5-5.6); without
/// one they are sent uncut.
pub fn plan(
    doc: &Document,
    state: &RevitState,
    kernel: Option<&std::sync::Arc<dyn ferro_core::algo::Kernel>>,
) -> Vec<RevitOp> {
    if doc.option_sets().is_empty() {
        return plan_resolved(doc, state);
    }
    let mut warnings = Vec::new();
    let others = doc.secondary_options();
    if !others.is_empty() {
        warnings.push(RevitOp::Warning {
            code: "ferro.revit.design_options".into(),
            message: format!(
                "only the primary design options are sent to Revit; {} other option(s) are not",
                others.len()
            ),
        });
    }
    let combination = ferro_core::model::Combination::primary();
    let mut out = match ferro_core::ops::design_option_commands::resolve(doc, &combination, kernel)
    {
        Ok(seen) => plan_resolved(&seen, state),
        Err(f) => {
            warnings.push(RevitOp::Warning {
                code: "ferro.revit.design_option_failed".into(),
                message: format!(
                    "the primary design options cannot be shown ({}); the shared model is sent",
                    f.iter()
                        .map(|x| x.code.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
            plan_resolved(doc, state)
        }
    };
    warnings.append(&mut out);
    warnings
}

/// [`plan`] for a document whose design options are already resolved.
fn plan_resolved(doc: &Document, state: &RevitState) -> Vec<RevitOp> {
    let uid_of = |id: ferro_core::ElementId| doc.get(id).map(|e| e.uid.to_string());
    let needs_default_level = doc.elements().any(|e| {
        e.level_id.is_none()
            && matches!(
                e.body,
                ElementBody::Wall(_)
                    | ElementBody::Floor(_)
                    | ElementBody::Opening(_)
                    | ElementBody::Roof(_)
                    | ElementBody::Ceiling(_)
                    | ElementBody::Room(_)
                    | ElementBody::RoomSeparationLine(_)
            )
    });
    let level_uid = |e: &Element| {
        e.level_id
            .and_then(uid_of)
            .unwrap_or_else(|| DEFAULT_LEVEL_UID.to_string())
    };
    let level_z = |e: &Element| generate::level_elevation(doc, e.level_id);
    let phase_name = |id: Option<ferro_core::ElementId>| {
        id.and_then(|i| doc.get(i))
            .filter(|p| p.as_phase().is_some())
            .map(|p| p.label())
    };

    let mut groups: [Vec<RevitOp>; 8] = Default::default();
    let mut categories = crate::parameters::CategoriesByKey::new();
    groups[0].extend(site_location_op(doc));
    if needs_default_level {
        groups[1].push(RevitOp::Level {
            uid: DEFAULT_LEVEL_UID.into(),
            signature: String::new(),
            name: "Ferro Level 0".into(),
            elevation: 0.0,
            pinned: false,
        });
    }
    for e in doc.elements() {
        let uid = e.uid.to_string();
        let name = e.name.clone();
        let (group, op) = match &e.body {
            // Views are not synced to Revit yet (M5-22): Revit views need
            // view family types and sheets; a later task maps them.
            ElementBody::View(_) => continue,
            // Worksets are mapped by the worksharing export (ADR 0020 §10),
            // not as Revit elements.
            ElementBody::Workset(_) => continue,
            // Sent by `sketch_plane_ops` once every level and reference
            // plane is in.
            ElementBody::WorkPlane(_) => continue,
            ElementBody::Material(m) => (
                0,
                RevitOp::Material {
                    uid,
                    signature: String::new(),
                    name: e.label(),
                    color: m.color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8),
                    thermal: m.thermal.clone(),
                    physical: m.physical.clone(),
                },
            ),
            ElementBody::Level(l) => (
                1,
                RevitOp::Level {
                    uid,
                    signature: String::new(),
                    name: e.label(),
                    elevation: r(ft(l.elevation.mm())),
                    pinned: e.pinned,
                },
            ),
            ElementBody::WallType(t) => {
                let (layers, exterior_shells, interior_shells) = layers(&t.structure, &uid_of);
                (
                    2,
                    RevitOp::WallType {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        layers,
                        exterior_shells,
                        interior_shells,
                    },
                )
            }
            ElementBody::FloorType(t) => {
                let (layers, exterior_shells, interior_shells) = layers(&t.structure, &uid_of);
                (
                    2,
                    RevitOp::FloorType {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        layers,
                        exterior_shells,
                        interior_shells,
                    },
                )
            }
            ElementBody::Wall(w) => {
                let Some(type_uid) = e.type_id.and_then(uid_of) else {
                    continue;
                };
                let lvl = level_z(e);
                let curve = match w.curve {
                    Curve::Line(l) => OpCurve {
                        start: p3(l.start().x, l.start().y, lvl),
                        end: p3(l.end().x, l.end().y, lvl),
                        mid: None,
                    },
                    Curve::Arc(a) => {
                        let m = a.point_at(0.5);
                        OpCurve {
                            start: p3(a.start().x, a.start().y, lvl),
                            end: p3(a.end().x, a.end().y, lvl),
                            mid: Some(p3(m.x, m.y, lvl)),
                        }
                    }
                    // Revit walls cannot follow splines; the arc-wall
                    // approximation is M7-7.11.15 (ADR 0014 §9).
                    Curve::Nurbs(_) => continue,
                };
                // A wall attached to a level follows it in Revit, so its
                // height is not part of the operation (no needless updates).
                let (height, top_level_uid, top_offset) = match &w.top {
                    WallTop::Level { level, offset } => (0.0, uid_of(*level), offset.mm()),
                    WallTop::Unconnected { height } => (height.mm(), None, 0.0),
                };
                (
                    3,
                    RevitOp::Wall {
                        uid,
                        signature: String::new(),
                        name,
                        type_uid,
                        level_uid: level_uid(e),
                        curve,
                        base_offset: r(ft(w.base_offset.mm())),
                        height: r(ft(height)),
                        top_level_uid,
                        top_offset: r(ft(top_offset)),
                        location_line: location_line(w.location_line),
                        disallow_join_start: w.join_start == WallJoin::Disallow,
                        disallow_join_end: w.join_end == WallJoin::Disallow,
                        attach_top_uid: ferro_core::model::roof::attached_roof(doc, e.id)
                            .and_then(|(r, _)| uid_of(r)),
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
            ElementBody::Floor(f) => {
                let Some(type_uid) = e.type_id.and_then(uid_of) else {
                    continue;
                };
                let z = level_z(e);
                let ring = |pts: &[Point2], ccw: bool| -> Vec<[f64; 3]> {
                    let mut v: Vec<[f64; 3]> = pts.iter().map(|p| p3(p.x, p.y, z)).collect();
                    if (signed_area(pts) > 0.0) != ccw {
                        v.reverse();
                    }
                    v
                };
                let mut loops = vec![ring(&f.outer, true)];
                loops.extend(f.holes.iter().map(|h| ring(h, false)));
                let slope = f
                    .slope
                    .map(|s| crate::envelope::op_slope(&s, &f.outer, signed_area(&f.outer) > 0.0));
                (
                    4,
                    RevitOp::Floor {
                        uid,
                        signature: String::new(),
                        name,
                        type_uid,
                        level_uid: level_uid(e),
                        loops,
                        offset: r(ft(f.offset.mm())),
                        slope,
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
            ElementBody::Opening(o) => {
                let Some(host) = e.host_id.and_then(|h| doc.get(h)) else {
                    continue;
                };
                let Some(lay) = host
                    .as_wall()
                    .and_then(|w| generate::wall_layout(doc, host, w).ok())
                else {
                    continue;
                };
                let Some((s, d, _)) = lay.frame() else {
                    continue;
                };
                let c = s + d * o.position.mm();
                let host_level = generate::level_elevation(doc, host.level_id);
                let (kind, category) = match o.kind {
                    OpeningKind::Door => ("door", "OST_Doors"),
                    OpeningKind::Window => ("window", "OST_Windows"),
                };
                (
                    5,
                    RevitOp::Opening {
                        uid,
                        signature: String::new(),
                        name,
                        kind: kind.into(),
                        category: category.into(),
                        host_uid: host.uid.to_string(),
                        level_uid: level_uid(host),
                        point: p3(c.x, c.y, lay.z0),
                        width: r(ft(o.width.mm())),
                        height: r(ft(o.height.mm())),
                        sill: r(ft(lay.z0 - host_level + o.sill.mm())),
                        family_uid: None,
                        type_name: None,
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
            // Design options are resolved before planning (see `plan`).
            ElementBody::OptionSet(_) | ElementBody::DesignOption(_) => continue,
            // Phases go first, with the levels (elements refer to them).
            ElementBody::Phase(p) => (
                1,
                RevitOp::Phase {
                    uid,
                    signature: String::new(),
                    name: e.label(),
                    order: doc.phase_index(e.id).map(|i| i as u32).unwrap_or(p.order),
                },
            ),
            // Families and types travel with their instances.
            ElementBody::Family(_) | ElementBody::FamilyType(_) => continue,
            // A wall-hosted door or window goes as a Revit opening: the
            // first loaded family of its category (ADR 0002 §6).
            ElementBody::FamilyInstance(fi)
                if matches!(
                    e.category,
                    ferro_core::Category::Doors | ferro_core::Category::Windows
                ) && e.host_id.is_some() =>
            {
                use ferro_core::model::family::keys as fk;
                use ferro_core::model::family_type::length_by_key;
                let Some(host) = e.host_id.and_then(|h| doc.get(h)) else {
                    continue;
                };
                let host_level = generate::level_elevation(doc, host.level_id);
                let (kind, category) = if e.category == ferro_core::Category::Doors {
                    ("door", "OST_Doors")
                } else {
                    ("window", "OST_Windows")
                };
                let mm = |k: &str| length_by_key(doc, e, k).unwrap_or(0.0);
                let direct = crate::direct_family::direct_ref(doc, e);
                let (w, h) = direct
                    .as_ref()
                    .and_then(|d| d.size)
                    .unwrap_or_else(|| (mm(fk::WIDTH), mm(fk::HEIGHT)));
                (
                    5,
                    RevitOp::Opening {
                        uid,
                        signature: String::new(),
                        name: e.name.clone(),
                        kind: kind.into(),
                        category: category.into(),
                        host_uid: host.uid.to_string(),
                        level_uid: level_uid(host),
                        point: p3(fi.point.x, fi.point.y, host_level),
                        width: r(ft(w)),
                        height: r(ft(h)),
                        sill: r(ft(fi.point.z - host_level)),
                        family_uid: direct.as_ref().map(|d| d.family_uid.clone()),
                        type_name: direct.map(|d| d.type_name),
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
            // Fittings, MEP curves, their types and systems are planned by
            // `mep::mep_ops` (ADR 0019 §11).
            ElementBody::FamilyInstance(_) if crate::mep::is_fitting(doc, e) => continue,
            ElementBody::MepCurve(_)
            | ElementBody::MepCurveType(_)
            | ElementBody::MepSystem(_)
            | ElementBody::MepSystemType(_) => continue,
            // Instances of a Direct family standing upright go as
            // instances of that family (ADR 0030 §1).
            ElementBody::FamilyInstance(fi)
                if fi.up.is_none_or(|u| u.z > 1.0 - 1e-9)
                    && crate::direct_family::direct_ref(doc, e).is_some() =>
            {
                let Some(d) = crate::direct_family::direct_ref(doc, e) else {
                    continue;
                };
                let z = level_z(e);
                (
                    6,
                    RevitOp::FamilyInstance(crate::direct_family::OpFamilyInstance {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        family_uid: d.family_uid,
                        type_name: d.type_name,
                        category: e.category.revit_builtin().into(),
                        level_uid: level_uid(e),
                        point: p3(fi.point.x, fi.point.y, z),
                        offset: r(ft(fi.point.z - z)),
                        rotation: crate::envelope::rad(fi.rotation.rad()),
                        flip_hand: fi.flip_hand,
                        flip_facing: fi.flip_facing,
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    }),
                )
            }
            // Other instances go as shapes of their category.
            ElementBody::FamilyInstance(fi) => {
                let Ok(m) = body_mesh(&fi.geometry) else {
                    continue;
                };
                if m.indices.is_empty() {
                    continue;
                }
                (
                    6,
                    RevitOp::DirectShape {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        category: e.category.revit_builtin().into(),
                        vertices: m.positions.iter().map(|p| p3(p.x, p.y, p.z)).collect(),
                        triangles: m.indices.clone(),
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
            // Profile types need the add-in's profile families; until it
            // carries them, columns and beams go as direct shapes of their
            // category (ADR 0004 §1.5 fallback) and the types are not sent.
            // Foundations go the same way until the add-in creates
            // isolated footings, `WallFoundation`s and foundation slabs.
            ElementBody::ColumnType(_)
            | ElementBody::BeamType(_)
            | ElementBody::FoundationType(_) => continue,
            ElementBody::Column(ferro_core::model::Column { geometry: g, .. })
            | ElementBody::Beam(ferro_core::model::Beam { geometry: g, .. })
            | ElementBody::Foundation(ferro_core::model::Foundation { geometry: g, .. }) => {
                let Ok(m) = body_mesh(g) else { continue };
                if m.indices.is_empty() {
                    continue;
                }
                (
                    6,
                    RevitOp::DirectShape {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        category: e.category.revit_builtin().into(),
                        vertices: m.positions.iter().map(|p| p3(p.x, p.y, p.z)).collect(),
                        triangles: m.indices.clone(),
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
            ElementBody::Grid(g) => (
                1,
                RevitOp::Grid {
                    uid,
                    signature: String::new(),
                    name: e.label(),
                    curves: g
                        .curves
                        .iter()
                        .map(|c| {
                            let m = c.point_at(0.5);
                            OpCurve {
                                start: p3(c.start().x, c.start().y, 0.0),
                                end: p3(c.end().x, c.end().y, 0.0),
                                mid: (!matches!(c, Curve::Line(_))).then(|| p3(m.x, m.y, 0.0)),
                            }
                        })
                        .collect(),
                    bottom: g.extent.map(|x| r(ft(x.bottom.mm()))),
                    top: g.extent.map(|x| r(ft(x.top.mm()))),
                    pinned: e.pinned,
                },
            ),
            ElementBody::ReferencePlane(rp) => {
                let Ok(pl) = rp.plane() else { continue };
                let u = rp.half_size.u.mm();
                let a = rp.origin - pl.x_axis().as_vec() * u;
                let b = rp.origin + pl.x_axis().as_vec() * u;
                let y = pl.y_axis().as_vec();
                (
                    1,
                    RevitOp::ReferencePlane {
                        uid,
                        signature: String::new(),
                        name,
                        bubble_end: p3(a.x, a.y, a.z),
                        free_end: p3(b.x, b.y, b.z),
                        cut_vector: [r(y.x), r(y.y), r(y.z)],
                        pinned: e.pinned,
                    },
                )
            }
            ElementBody::RoofType(t) => {
                let (layers, exterior_shells, interior_shells) = layers(&t.structure, &uid_of);
                (
                    2,
                    RevitOp::RoofType {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        layers,
                        exterior_shells,
                        interior_shells,
                    },
                )
            }
            ElementBody::CeilingType(t) => {
                let (layers, exterior_shells, interior_shells) = layers(&t.structure, &uid_of);
                (
                    2,
                    RevitOp::CeilingType {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        layers,
                        exterior_shells,
                        interior_shells,
                    },
                )
            }
            ElementBody::Roof(rf) => {
                let Some(type_uid) = e.type_id.and_then(uid_of) else {
                    continue;
                };
                let common = crate::envelope::Common {
                    uid,
                    name,
                    type_uid,
                    level_uid: level_uid(e),
                    phase_created: phase_name(e.phase_created),
                    phase_demolished: phase_name(e.phase_demolished),
                    pinned: e.pinned,
                };
                (4, crate::envelope::roof_op(rf, level_z(e), common))
            }
            ElementBody::Ceiling(c) => {
                let Some(type_uid) = e.type_id.and_then(uid_of) else {
                    continue;
                };
                let common = crate::envelope::Common {
                    uid,
                    name,
                    type_uid,
                    level_uid: level_uid(e),
                    phase_created: phase_name(e.phase_created),
                    phase_demolished: phase_name(e.phase_demolished),
                    pinned: e.pinned,
                };
                (4, crate::envelope::ceiling_op(c, level_z(e), common))
            }
            // Types are not sent: stairs and railings go as DirectShapes.
            ElementBody::StairType(_) | ElementBody::RailingType(_) => continue,
            // Stairs and railings go as DirectShapes: a native stair needs a
            // `StairsEditScope`, which cannot run inside the add-in's transaction.
            ElementBody::Stair(_) | ElementBody::Railing(_) => {
                let Some(g) = e.geometry() else { continue };
                let Ok(m) = body_mesh(g) else { continue };
                if m.indices.is_empty() {
                    continue;
                }
                (
                    6,
                    RevitOp::DirectShape {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        category: e.category.revit_builtin().into(),
                        vertices: m.positions.iter().map(|p| p3(p.x, p.y, p.z)).collect(),
                        triangles: m.indices.clone(),
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
            ElementBody::Room(rm) => {
                let z = level_z(e);
                let (upper_level_uid, limit_offset) = match &rm.upper_limit {
                    WallTop::Level { level, offset } => (uid_of(*level), offset.mm()),
                    WallTop::Unconnected { height } => (None, rm.base_offset.mm() + height.mm()),
                };
                (
                    6,
                    RevitOp::Room {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        number: rm.number.clone(),
                        level_uid: level_uid(e),
                        point: p3(rm.point.x, rm.point.y, z),
                        base_offset: r(ft(rm.base_offset.mm())),
                        upper_level_uid,
                        limit_offset: r(ft(limit_offset)),
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
            ElementBody::RoomSeparationLine(l) => {
                let z = level_z(e);
                let (a, b) = (l.curve.start(), l.curve.end());
                let mid = match &l.curve {
                    Curve::Line(_) => None,
                    c => {
                        let m = c.point_at(0.5);
                        Some(p3(m.x, m.y, z))
                    }
                };
                (
                    4,
                    RevitOp::RoomSeparationLine {
                        uid,
                        signature: String::new(),
                        level_uid: level_uid(e),
                        curve: OpCurve {
                            start: p3(a.x, a.y, z),
                            end: p3(b.x, b.y, z),
                            mid,
                        },
                        pinned: e.pinned,
                    },
                )
            }
            // Planned by `annotation::annotation_ops` (ADR 0016 §7).
            ElementBody::TextNote(_)
            | ElementBody::TextNoteType(_)
            | ElementBody::Dimension(_)
            | ElementBody::DimensionType(_)
            | ElementBody::AnnotationTag(_)
            | ElementBody::AnnotationTagType(_) => continue,
            // Model curves go to Revit as model lines with M7-7.11.15
            // (`NewModelCurve`, ADR 0014 §9); not synced before.
            ElementBody::ModelCurve(_) => continue,
            // Sent as vertical reference planes only on request (ADR 0003 §1.2).
            ElementBody::ReferenceLine(_) | ElementBody::ReferencePoint(_) => continue,
            // A void (a Form that only cuts, M5-5.3) is not an element in
            // Revit: its cuts are already in the cut elements' bodies.
            ElementBody::Form(_) if ferro_core::model::cut::is_void(doc, e) => continue,
            ElementBody::Form(f) => {
                // The cut body when cut (M5-5.3).
                let g = f.cut_body.as_ref().unwrap_or(&f.body);
                let Ok(m) = body_mesh(g) else { continue };
                if m.indices.is_empty() {
                    continue;
                }
                (
                    6,
                    RevitOp::DirectShape {
                        uid,
                        signature: String::new(),
                        name: e.label(),
                        category: e.category.revit_builtin().into(),
                        vertices: m.positions.iter().map(|p| p3(p.x, p.y, p.z)).collect(),
                        triangles: m.indices.clone(),
                        phase_created: phase_name(e.phase_created),
                        phase_demolished: phase_name(e.phase_demolished),
                        pinned: e.pinned,
                    },
                )
            }
        };
        for key in e.params.keys() {
            categories
                .entry(key.clone())
                .or_default()
                .insert(e.category.revit_builtin());
        }
        groups[group].push(op);
    }
    groups[1].extend(crate::work_plane::sketch_plane_ops(doc));
    // Direct families before the instances that place them (ADR 0030 §1).
    groups[4].extend(crate::direct_family::direct_family_ops(doc));
    // Shared parameters before the elements that carry their values.
    groups[0].extend(crate::parameters::parameter_ops(doc, &categories));
    // Join rows (M5-5.2), after every element they name.
    let (joins, join_not_sent) = join_ops(doc);
    groups[7] = joins;
    // MEP after every element its rows name (ADR 0019 §11).
    groups[7].extend(crate::mep::mep_ops(doc, &level_uid));
    // Worksets before every element; assignments after all of them.
    let sent: std::collections::HashSet<String> = groups
        .iter()
        .flatten()
        .map(|op| op.uid().to_string())
        .collect();
    groups[0].extend(crate::worksets::workset_ops(doc));
    groups[7].extend(crate::worksets::assignment_op(doc, &sent));
    let (annotation_types, annotation, annotation_warnings) =
        crate::annotation::annotation_ops(doc, &sent);
    groups[0].extend(annotation_types);
    groups[7].extend(annotation);

    let records: HashMap<&str, &RevitRecord> = state
        .elements
        .iter()
        .map(|r| (r.ferro_uid.as_str(), r))
        .collect();
    let mut present: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut upserts = Vec::new();
    for g in groups {
        for op in g {
            let op = op.signed();
            present.insert(op.uid().to_string());
            let unchanged = records
                .get(op.uid())
                .is_some_and(|rec| rec.signature == op.signature());
            if !unchanged {
                upserts.push(op);
            }
        }
    }
    for rec in &state.elements {
        if !present.contains(&rec.ferro_uid)
            && rec.ferro_uid != SITE_LOCATION_UID
            && !rec.ferro_uid.starts_with(PARAMETER_UID_PREFIX)
        {
            out.push(RevitOp::Delete {
                ferro_uid: rec.ferro_uid.clone(),
                unique_id: rec.unique_id.clone(),
            });
        }
    }
    out.extend(upserts);
    // Native walls and floors are rebuilt by Revit from their parameters:
    // a cut on them (M5-5.3) is not sent, and the user is told.
    let natively_cut = doc
        .elements()
        .filter(|e| {
            matches!(
                e.body,
                ElementBody::Wall(_)
                    | ElementBody::Floor(_)
                    | ElementBody::Roof(_)
                    | ElementBody::Ceiling(_)
            )
        })
        .filter(|e| !ferro_core::model::cut::cuts_of(doc, e.id).is_empty())
        .count();
    if join_not_sent > 0 {
        out.insert(
            0,
            RevitOp::Warning {
                code: "ferro.revit.join_not_sent".into(),
                message: format!(
                    "{join_not_sent} wall(s) / floor(s) are joined to a direct shape (a Form); Revit cannot join them, so they are sent unjoined"
                ),
            },
        );
    }
    for (i, w) in annotation_warnings.into_iter().enumerate() {
        out.insert(i, w);
    }
    if natively_cut > 0 {
        out.insert(
            0,
            RevitOp::Warning {
                code: "ferro.revit.cut_not_sent".into(),
                message: format!(
                    "{natively_cut} wall(s) / floor(s) have cut relationships that Revit walls and floors do not receive; freeze them (Edit freely) to send the cut body as a direct shape"
                ),
            },
        );
    }
    out
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::json;

    /// A 20 × 10 ft room on L1 with walls up to L2, a door, a floor and a box.
    pub(crate) fn house() -> Session {
        let mut s = Session::new(Document::new("House"), Box::new(SequentialIds::new(1)));
        for (name, args) in [
            ("create_level", json!({"name": "L1", "elevation": 0})),
            ("create_level", json!({"name": "L2", "elevation": 3048})),
            (
                "create_material",
                json!({"name": "Brick", "color": "#ff0000"}),
            ),
            (
                "create_wall_type",
                json!({"name": "Brick 230", "layers": [
                {"function": "finish", "thickness": 15},
                {"function": "structure", "thickness": 200, "material": 3},
                {"function": "membrane", "thickness": 0},
                {"function": "finish", "thickness": 15}]}),
            ),
            (
                "create_walls",
                json!({"points": [{"x":0,"y":0,"z":0},{"x":0,"y":3048,"z":0},{"x":6096,"y":3048,"z":0},{"x":6096,"y":0,"z":0}],
                "closed": true, "level": 1, "top_level": 2, "wall_type": 4}),
            ),
            (
                "create_opening",
                json!({"wall": 5, "kind": "door", "position": 1524}),
            ),
            (
                "create_floor",
                json!({"points": [{"x":0,"y":0},{"x":6096,"y":0},{"x":6096,"y":3048},{"x":0,"y":3048}], "level": 1}),
            ),
            (
                "create_box",
                json!({"origin": {"x": 10000, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
            ),
        ] {
            s.execute(
                AnyCommand::from_tool(name, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::tests_support::house;
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::json;

    #[test]
    fn cuts_send_no_void_and_warn_for_native_walls() {
        let mut s = house();
        let wall = s
            .doc()
            .elements()
            .find(|e| e.as_wall().is_some())
            .unwrap()
            .id;
        let bx = s
            .doc()
            .elements()
            .find(|e| e.as_form().is_some())
            .unwrap()
            .id;
        let shapes = |ops: &[RevitOp]| {
            ops.iter()
                .filter(|o| matches!(o, RevitOp::DirectShape { .. }))
                .count()
        };
        let before = plan(s.doc(), &RevitState::default(), None);
        assert_eq!(shapes(&before), 1);
        let void = s.doc().next_element_id();
        for (t, a) in [
            (
                "create_box",
                json!({"origin": {"x": -500, "y": 500, "z": 500}, "width": 1000, "depth": 1000, "height": 1000}),
            ),
            (
                "create_relationship",
                json!({"kind": "cut", "elements": [void, wall]}),
            ),
            (
                "create_relationship",
                json!({"kind": "cut", "elements": [void, bx]}),
            ),
        ] {
            s.execute(AnyCommand::from_tool(t, &a).unwrap(), &ExecContext::user())
                .unwrap();
        }
        let ops = plan(s.doc(), &RevitState::default(), None);
        assert_eq!(shapes(&ops), 1, "the void is not sent");
        assert!(
            matches!(&ops[0], RevitOp::Warning { code, .. } if code == "ferro.revit.cut_not_sent")
        );
    }

    #[test]
    fn joins_send_disallowed_ends_and_join_geometry() {
        let mut s = house();
        let run = |s: &mut ferro_core::Session, t: &str, a: serde_json::Value| {
            s.execute(AnyCommand::from_tool(t, &a).unwrap(), &ExecContext::user())
                .unwrap_or_else(|f| panic!("{t}: {f:?}"))
                .output
        };
        let walls: Vec<ferro_core::ElementId> = s
            .doc()
            .elements()
            .filter(|e| e.as_wall().is_some())
            .map(|e| e.id)
            .collect();
        let floor = s
            .doc()
            .elements()
            .find(|e| matches!(e.body, ElementBody::Floor(_)))
            .unwrap()
            .id;
        let bx = s
            .doc()
            .elements()
            .find(|e| e.as_form().is_some())
            .unwrap()
            .id;
        let plain = plan(s.doc(), &RevitState::default(), None);
        assert!(plain
            .iter()
            .all(|o| !matches!(o, RevitOp::JoinGeometry { .. })));
        run(
            &mut s,
            "set_wall",
            json!({"wall": walls[0], "join_end": "disallow"}),
        );
        // A corner pair (left to Revit's wall joins), a floor–wall join
        // (sent) and a Form–wall join (not sent, warned).
        run(
            &mut s,
            "create_relationship",
            json!({"kind": "join", "elements": [walls[1], walls[2]]}),
        );
        run(
            &mut s,
            "create_relationship",
            json!({"kind": "join", "elements": [floor, walls[3]]}),
        );
        run(
            &mut s,
            "create_relationship",
            json!({"kind": "join", "elements": [bx, walls[2]]}),
        );
        let ops = plan(s.doc(), &RevitState::default(), None);
        let wall_op = ops
            .iter()
            .find(|o| o.uid() == s.doc().get(walls[0]).unwrap().uid.to_string())
            .unwrap();
        assert!(matches!(
            wall_op,
            RevitOp::Wall {
                disallow_join_start: false,
                disallow_join_end: true,
                ..
            }
        ));
        let joins: Vec<&RevitOp> = ops
            .iter()
            .filter(|o| matches!(o, RevitOp::JoinGeometry { .. }))
            .collect();
        assert_eq!(joins.len(), 1);
        let RevitOp::JoinGeometry {
            first_uid,
            second_uid,
            ..
        } = joins[0]
        else {
            unreachable!()
        };
        assert_eq!(first_uid, &s.doc().get(floor).unwrap().uid.to_string());
        assert_eq!(second_uid, &s.doc().get(walls[3]).unwrap().uid.to_string());
        assert!(
            matches!(ops.last(), Some(RevitOp::JoinGeometry { .. })),
            "joins go last"
        );
        assert!(ops.iter().any(
            |o| matches!(o, RevitOp::Warning { code, .. } if code == "ferro.revit.join_not_sent")
        ));
        // Walls that join keep their signature: the flags are omitted.
        let text = serde_json::to_string(&plain).unwrap();
        assert!(!text.contains("disallow_join"));
    }

    #[test]
    fn primary_design_options_are_planned_with_a_warning_for_the_others() {
        let mut s = house();
        let run = |s: &mut ferro_core::Session, t: &str, a: serde_json::Value| {
            s.execute(AnyCommand::from_tool(t, &a).unwrap(), &ExecContext::user())
                .unwrap()
                .output
        };
        let o = run(&mut s, "create_option_set", json!({"name": "Roof"}));
        let a = ferro_core::ElementId(o["option"].as_u64().unwrap());
        let only_primary = plan(s.doc(), &RevitState::default(), None);
        assert!(only_primary
            .iter()
            .all(|o| !matches!(o, RevitOp::Warning { .. })));
        s.execute_in_option(
            a,
            &ferro_core::model::Combination::primary(),
            AnyCommand::from_tool(
                "create_wall",
                &json!({"start": {"x": 0, "y": 9000, "z": 0}, "end": {"x": 3000, "y": 9000, "z": 0}, "name": "Option wall"}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        run(&mut s, "create_design_option", json!({"set": o["element"]}));
        let ops = plan(s.doc(), &RevitState::default(), None);
        assert!(
            matches!(&ops[0], RevitOp::Warning { code, .. } if code == "ferro.revit.design_options"),
            "{:?}",
            ops[0]
        );
        assert!(ops
            .iter()
            .any(|o| matches!(o, RevitOp::Wall { name: Some(n), .. } if n == "Option wall")));
    }

    /// ADR 0008 §6: `pinned` goes into the ops of synced elements (a pinned
    /// wall and box), omitted when false, and a pin change re-sends the
    /// element (its signature changes).
    #[test]
    fn pinned_is_planned_for_synced_elements() {
        let mut s = house();
        let ops = plan(s.doc(), &RevitState::default(), None);
        let levels: Vec<bool> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::Level { pinned, .. } => Some(*pinned),
                _ => None,
            })
            .collect();
        assert_eq!(levels, vec![false, false], "levels are not auto-pinned");
        let wall_op = |ops: &[RevitOp]| {
            ops.iter()
                .find(|o| matches!(o, RevitOp::Wall { .. }))
                .cloned()
                .expect("a wall")
        };
        let w0 = wall_op(&ops);
        assert!(!serde_json::to_string(&w0).unwrap().contains("pinned"));
        let wall = s
            .doc()
            .elements()
            .find(|e| e.as_wall().is_some())
            .map(|e| e.id)
            .unwrap();
        let bx = s
            .doc()
            .elements()
            .find(|e| e.as_form().is_some())
            .map(|e| e.id)
            .unwrap();
        s.execute(
            AnyCommand::from_tool(
                "set_pinned",
                &json!({"elements": [wall, bx], "pinned": true}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        let ops = plan(s.doc(), &RevitState::default(), None);
        let w1 = wall_op(&ops);
        assert!(matches!(w1, RevitOp::Wall { pinned: true, .. }));
        assert_ne!(w0.signature(), w1.signature(), "a pin change is sent");
        assert!(ops
            .iter()
            .any(|o| matches!(o, RevitOp::DirectShape { pinned: true, .. })));
        let text = serde_json::to_string(&w1).unwrap();
        assert!(text.contains("\"pinned\":true"), "{text}");
        let back: RevitOp = serde_json::from_str(&text).unwrap();
        assert_eq!(back, w1);
    }

    #[test]
    fn phases_and_element_phase_names_are_planned() {
        let mut s = house();
        // Unphased elements carry no phase fields (signatures unchanged).
        let before = plan(s.doc(), &RevitState::default(), None);
        assert!(!serde_json::to_string(&before).unwrap().contains("phase"));
        let wall = s
            .doc()
            .elements()
            .find(|e| e.as_wall().is_some())
            .map(|e| e.id)
            .unwrap();
        s.execute(
            AnyCommand::from_tool(
                "set_renovation_status",
                &json!({"elements": [wall], "status": "demolish"}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        let ops = plan(s.doc(), &RevitState::default(), None);
        let phases: Vec<(String, u32)> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::Phase { name, order, .. } => Some((name.clone(), *order)),
                _ => None,
            })
            .collect();
        assert_eq!(
            phases,
            [
                ("Existing".to_string(), 0),
                ("New Construction".to_string(), 1)
            ]
        );
        let uid = s.doc().get(wall).unwrap().uid.to_string();
        let op = ops.iter().find(|o| o.uid() == uid).unwrap();
        let RevitOp::Wall {
            phase_created,
            phase_demolished,
            ..
        } = op
        else {
            panic!("{op:?}")
        };
        assert_eq!(phase_created.as_deref(), Some("Existing"));
        assert_eq!(phase_demolished.as_deref(), Some("New Construction"));
        // Phases come before walls.
        let first_wall = ops.iter().position(|o| matches!(o, RevitOp::Wall { .. }));
        let last_phase = ops.iter().rposition(|o| matches!(o, RevitOp::Phase { .. }));
        assert!(last_phase < first_wall);
    }

    #[test]
    fn full_plan_is_ordered_and_in_feet() {
        let s = house();
        let ops = plan(s.doc(), &RevitState::default(), None);
        let kinds: Vec<&str> = ops
            .iter()
            .map(|o| match o {
                RevitOp::Material { .. } | RevitOp::ParameterDefinition { .. } => "material",
                RevitOp::Level { .. } => "level",
                RevitOp::WallType { .. } => "wall_type",
                RevitOp::FloorType { .. } => "floor_type",
                RevitOp::Wall { .. } => "wall",
                RevitOp::Floor { .. } => "floor",
                RevitOp::Opening { .. } => "opening",
                RevitOp::DirectShape { .. } => "direct_shape",
                RevitOp::Grid { .. } => "grid",
                RevitOp::ReferencePlane { .. } => "reference_plane",
                RevitOp::SiteLocation { .. } => "site_location",
                RevitOp::Phase { .. } => "phase",
                RevitOp::JoinGeometry { .. } => "join_geometry",
                RevitOp::RoomSeparationLine { .. } => "floor",
                RevitOp::Room { .. } => "direct_shape",
                RevitOp::Delete { .. } => "delete",
                RevitOp::Warning { .. } => "warning",
                RevitOp::RoofType { .. } | RevitOp::CeilingType { .. } => "floor_type",
                RevitOp::FootprintRoof { .. }
                | RevitOp::ExtrusionRoof { .. }
                | RevitOp::Ceiling { .. } => "floor",
                RevitOp::MepSystemType(_)
                | RevitOp::MepCurve(_)
                | RevitOp::MepFitting(_)
                | RevitOp::MepConnection(_)
                | RevitOp::MepSystem(_)
                | RevitOp::TextNote(_)
                | RevitOp::Dimension(_)
                | RevitOp::AnnotationTag(_) => "direct_shape",
                RevitOp::TextNoteType(_) | RevitOp::DimensionType(_) | RevitOp::Workset(_) => {
                    "material"
                }
                RevitOp::WorksetAssignments(_) => "direct_shape",
                RevitOp::SketchPlane(_) => "reference_plane",
                RevitOp::DirectFamily(_) => "floor_type",
                RevitOp::FamilyInstance(_) => "direct_shape",
            })
            .collect();
        let mut sorted = kinds.clone();
        let rank = |k: &str| {
            [
                "material",
                "level",
                "wall_type",
                "floor_type",
                "wall",
                "floor",
                "opening",
                "direct_shape",
            ]
            .iter()
            .position(|x| *x == k)
            .unwrap()
        };
        sorted.sort_by_key(|k| rank(k));
        assert_eq!(kinds, sorted);
        assert_eq!(kinds.iter().filter(|k| **k == "wall").count(), 4);
        // The box has no level, but walls do: no default level needed.
        assert_eq!(kinds.iter().filter(|k| **k == "level").count(), 2);

        let RevitOp::Level { elevation, .. } = &ops[2] else {
            panic!("{:?}", ops[2])
        };
        assert!((elevation - 10.0).abs() < 1e-9, "3048 mm = 10 ft");
        let wall = ops
            .iter()
            .find(|o| matches!(o, RevitOp::Wall { .. }))
            .unwrap();
        let RevitOp::Wall {
            curve,
            height,
            top_level_uid,
            location_line,
            ..
        } = wall
        else {
            unreachable!()
        };
        assert_eq!(curve.end, [0.0, 10.0, 0.0]);
        assert_eq!(*height, 0.0, "attached to L2");
        assert!(top_level_uid.is_some());
        assert_eq!(*location_line, 0);
        let wt = ops
            .iter()
            .find(|o| matches!(o, RevitOp::WallType { .. }))
            .unwrap();
        let RevitOp::WallType {
            layers,
            exterior_shells,
            interior_shells,
            ..
        } = wt
        else {
            unreachable!()
        };
        assert_eq!(layers[0].function, "Finish1");
        assert_eq!(layers[2].function, "Membrane");
        assert_eq!(layers[2].width, 0.0);
        assert!(layers[1].material_uid.is_some());
        assert_eq!((*exterior_shells, *interior_shells), (1, 2));
        let op = ops
            .iter()
            .find(|o| matches!(o, RevitOp::Opening { .. }))
            .unwrap();
        let RevitOp::Opening {
            point,
            category,
            sill,
            ..
        } = op
        else {
            unreachable!()
        };
        assert_eq!(category, "OST_Doors");
        assert_eq!(*point, [0.0, 5.0, 0.0]);
        assert_eq!(*sill, 0.0);
        let fl = ops
            .iter()
            .find(|o| matches!(o, RevitOp::Floor { .. }))
            .unwrap();
        let RevitOp::Floor { loops, .. } = fl else {
            unreachable!()
        };
        assert_eq!(loops[0].len(), 4);
        let ds = ops
            .iter()
            .find(|o| matches!(o, RevitOp::DirectShape { .. }))
            .unwrap();
        let RevitOp::DirectShape {
            category,
            triangles,
            ..
        } = ds
        else {
            unreachable!()
        };
        assert_eq!(category, "OST_Mass");
        assert_eq!(triangles.len(), 12);
    }

    #[test]
    fn unchanged_elements_are_skipped_and_removed_ones_deleted() {
        let mut s = house();
        let first = plan(s.doc(), &RevitState::default(), None);
        let mut state = RevitState {
            elements: first
                .iter()
                .enumerate()
                .map(|(i, o)| RevitRecord {
                    ferro_uid: o.uid().to_string(),
                    unique_id: format!("rvt-{i}"),
                    signature: o.signature().to_string(),
                })
                .collect(),
        };
        assert!(plan(s.doc(), &state, None).is_empty(), "nothing changed");

        // Raise L2 (unpinned first, ADR 0008): only the level changes in
        // Revit (walls follow it there).
        s.execute(
            AnyCommand::from_tool("set_pinned", &json!({"elements": [2], "pinned": false}))
                .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        s.execute(
            AnyCommand::from_tool(
                "set_level_elevation",
                &json!({"level": 2, "elevation": 3500}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        let ops = plan(s.doc(), &state, None);
        assert_eq!(ops.len(), 1, "{ops:?}");
        assert!(matches!(&ops[0], RevitOp::Level { name, .. } if name == "L2"));

        // A record whose element no longer exists is deleted.
        state.elements.push(RevitRecord {
            ferro_uid: "gone".into(),
            unique_id: "rvt-x".into(),
            signature: String::new(),
        });
        let ops = plan(s.doc(), &state, None);
        assert!(matches!(&ops[0], RevitOp::Delete { unique_id, .. } if unique_id == "rvt-x"));
    }

    #[test]
    fn elements_without_level_get_a_default_level() {
        let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
        s.execute(
            AnyCommand::from_tool(
                "create_wall",
                &json!({"start": {"x":0,"y":0,"z":0}, "end": {"x":1000,"y":0,"z":0}}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        let ops = plan(s.doc(), &RevitState::default(), None);
        assert!(ops.iter().any(|o| o.uid() == DEFAULT_LEVEL_UID));
        let RevitOp::Wall { level_uid, .. } = ops
            .iter()
            .find(|o| matches!(o, RevitOp::Wall { .. }))
            .unwrap()
        else {
            unreachable!()
        };
        assert_eq!(level_uid, DEFAULT_LEVEL_UID);
    }

    #[test]
    fn site_location_op_follows_the_project_location() {
        let mut s = house();
        let none = plan(s.doc(), &RevitState::default(), None);
        assert!(!none
            .iter()
            .any(|o| matches!(o, RevitOp::SiteLocation { .. })));
        let set = |s: &mut Session, lat: f64| {
            let args = json!({"latitude": f64::to_radians(lat), "longitude": f64::to_radians(108.2),
                "elevation": 3048.0, "utc_offset_minutes": 420, "place": "Da Nang"});
            s.execute(
                AnyCommand::from_tool("set_site_location", &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        };
        set(&mut s, 16.05);
        let ops = plan(s.doc(), &RevitState::default(), None);
        let first = ops.first().cloned();
        let Some(RevitOp::SiteLocation {
            uid,
            signature,
            place,
            latitude,
            longitude,
            elevation,
            time_zone,
        }) = first
        else {
            panic!("site location is planned first: {ops:?}");
        };
        assert_eq!(uid, SITE_LOCATION_UID);
        assert_eq!(place, "Da Nang");
        assert!((latitude - 16.05f64.to_radians()).abs() < 1e-9);
        assert!((longitude - 108.2f64.to_radians()).abs() < 1e-9);
        assert!((elevation - 10.0).abs() < 1e-9, "3048 mm = 10 ft");
        assert!((time_zone - 7.0).abs() < 1e-12);
        let json = serde_json::to_value(&ops[0]).unwrap();
        assert_eq!(json["op"], "site_location");

        // Unchanged → skipped; a new latitude changes the signature.
        let state = RevitState {
            elements: vec![RevitRecord {
                ferro_uid: SITE_LOCATION_UID.into(),
                unique_id: "site".into(),
                signature: signature.clone(),
            }],
        };
        assert!(!plan(s.doc(), &state, None)
            .iter()
            .any(|o| o.uid() == SITE_LOCATION_UID));
        set(&mut s, -33.87);
        let moved = plan(s.doc(), &state, None);
        let again = moved.iter().find(|o| o.uid() == SITE_LOCATION_UID);
        assert!(again.is_some_and(|o| o.signature() != signature));

        // Clearing the location never deletes Revit's SiteLocation.
        s.execute(
            AnyCommand::from_tool("set_site_location", &json!({"clear": true})).unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        assert!(!plan(s.doc(), &state, None)
            .iter()
            .any(|o| o.uid() == SITE_LOCATION_UID));
    }

    #[test]
    fn material_op_carries_thermal_and_physical_assets() {
        let mut s = house();
        let ops = plan(s.doc(), &RevitState::default(), None);
        let mat = |ops: &[RevitOp]| {
            ops.iter()
                .find(|o| matches!(o, RevitOp::Material { .. }))
                .cloned()
                .unwrap()
        };
        let before = mat(&ops);
        // Without assets the JSON is as in M3 (no asset keys).
        let text = serde_json::to_string(&before).unwrap();
        assert!(
            !text.contains("thermal") && !text.contains("physical"),
            "{text}"
        );

        s.execute(
            AnyCommand::from_tool(
                "set_material",
                &json!({"material": 3, "thermal": {"conductivity_w_mk": 0.77},
                    "physical": {"density_kg_m3": 1800}, "cost": {"unit_price": 1, "currency": "VND", "unit": "m3"}}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        let after = mat(&plan(s.doc(), &RevitState::default(), None));
        let RevitOp::Material {
            thermal, physical, ..
        } = &after
        else {
            unreachable!()
        };
        assert!((thermal.as_ref().unwrap().conductivity_w_mk.unwrap() - 0.77).abs() < 1e-12);
        assert!((physical.as_ref().unwrap().density_kg_m3.unwrap() - 1800.0).abs() < 1e-12);
        // New data changes the signature, so Revit updates the material.
        assert_ne!(before.signature(), after.signature());
        let v = serde_json::to_value(&after).unwrap();
        assert!((v["thermal"]["conductivity_w_mk"].as_f64().unwrap() - 0.77).abs() < 1e-12);
    }

    /// Rooms and room separation lines are native Revit ops; stairs and
    /// railings go as DirectShapes in their categories; types are not sent.
    #[test]
    fn circulation_elements_plan_rooms_natively_and_stairs_as_shapes() {
        let mut s = house();
        let user = ExecContext::user();
        let mut run = |name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"))
                .output["element"]
                .clone()
        };
        let st = run(
            "create_stair",
            json!({"runs": [{"start": {"x": 20000.0, "y": 0.0, "z": 0.0}, "end": {"x": 24480.0, "y": 0.0, "z": 0.0}}], "level": 1, "height": 3000}),
        );
        run("create_railing", json!({"host": st}));
        run(
            "create_room_separation_lines",
            json!({"points": [{"x": 0.0, "y": 3000.0, "z": 0.0}, {"x": 8000.0, "y": 3000.0, "z": 0.0}], "level": 1}),
        );
        run(
            "create_room",
            json!({"point": {"x": 1000.0, "y": 1000.0, "z": 0.0}, "level": 1, "top_level": 2, "number": "12", "name": "Bed"}),
        );
        let ops = plan(s.doc(), &RevitState::default(), None);
        let shapes: Vec<&str> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::DirectShape { category, .. } => Some(category.as_str()),
                _ => None,
            })
            .collect();
        assert!(shapes.contains(&"OST_Stairs") && shapes.contains(&"OST_StairsRailing"));
        let room = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::Room {
                    number,
                    point,
                    upper_level_uid,
                    ..
                } => Some((number.clone(), *point, upper_level_uid.clone())),
                _ => None,
            })
            .expect("a room op");
        assert_eq!(room.0, "12");
        assert!((room.1[0] - 1000.0 / 304.8).abs() < 1e-6);
        assert!(room.2.is_some());
        let line = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::RoomSeparationLine { curve, .. } => Some(curve.clone()),
                _ => None,
            })
            .expect("a separation line op");
        assert!((line.end[0] - 8000.0 / 304.8).abs() < 1e-6 && line.mid.is_none());
        let text = serde_json::to_string(&ops).unwrap();
        assert!(
            text.contains("\"op\":\"room\"") && text.contains("\"op\":\"room_separation_line\"")
        );
    }

    /// ADR 0019 §11: an L pipe run plans its system type, two pipes, one
    /// elbow fitting with both curves, two connections and the system, in
    /// that order; an unchanged model plans nothing.
    #[test]
    fn mep_plan_orders_types_curves_fittings_connections_systems() {
        let mut s = house();
        let user = ExecContext::user();
        let mut run = |name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"))
                .output
        };
        let st = run(
            "create_mep_system_type",
            json!({"name": "Sanitary", "classification": "sanitary"}),
        )["element"]
            .clone();
        let pipes = run(
            "create_pipe",
            json!({"points": [{"x": 0, "y": 20000, "z": 2500}, {"x": 3048, "y": 20000, "z": 2500}, {"x": 3048, "y": 23048, "z": 2500}],
                "size": {"diameter": 50}, "system_type": st}),
        )["curves"]
            .clone();
        run(
            "create_mep_system",
            json!({"system_type": st, "elements": [pipes[0]]}),
        );
        let ops = plan(s.doc(), &RevitState::default(), None);
        let kinds: Vec<&str> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::MepSystemType(_) => Some("type"),
                RevitOp::MepCurve(_) => Some("curve"),
                RevitOp::MepFitting(_) => Some("fitting"),
                RevitOp::MepConnection(_) => Some("connection"),
                RevitOp::MepSystem(_) => Some("system"),
                _ => None,
            })
            .collect();
        assert_eq!(
            kinds,
            [
                "type",
                "curve",
                "curve",
                "fitting",
                "connection",
                "connection",
                "system"
            ]
        );
        let fitting = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::MepFitting(f) => Some(f),
                _ => None,
            })
            .expect("fitting");
        assert_eq!(fitting.part_type, "elbow");
        assert!(fitting.connected.iter().all(|c| c.is_some()));
        let curve = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::MepCurve(c) => Some(c),
                _ => None,
            })
            .expect("curve");
        assert_eq!(curve.kind, "pipe");
        assert!((curve.points[1][0] - 10.0).abs() < 1e-9, "feet");
        let text = serde_json::to_string(&ops).unwrap();
        assert!(text.contains("\"op\":\"mep_curve\"") && text.contains("\"op\":\"mep_fitting\""));
        let state = RevitState {
            elements: ops
                .iter()
                .filter(|o| !o.uid().is_empty())
                .map(|o| RevitRecord {
                    ferro_uid: o.uid().to_string(),
                    unique_id: o.uid().to_string(),
                    signature: o.signature().to_string(),
                })
                .collect(),
        };
        let again = plan(s.doc(), &state, None);
        assert!(
            !again.iter().any(|o| matches!(
                o,
                RevitOp::MepCurve(_) | RevitOp::MepFitting(_) | RevitOp::MepConnection(_)
            )),
            "unchanged MEP plans nothing"
        );
    }

    /// ADR 0015 §5 (WP4): columns and beams go as direct shapes of their
    /// category, grids and reference planes as native datums in feet.
    #[test]
    fn structure_and_datums_plan_their_ops() {
        let mut s = house();
        let user = ExecContext::user();
        let mut run = |name: &str, args: serde_json::Value| {
            s.execute(AnyCommand::from_tool(name, &args).unwrap(), &user)
                .unwrap_or_else(|f| panic!("{name}: {f:?}"));
        };
        run(
            "create_column",
            json!({"location": {"x": 0, "y": 0, "z": 0}, "level": 1, "top_level": 2, "category": "structural_columns"}),
        );
        run(
            "create_beam",
            json!({"start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 6096, "y": 0, "z": 0}, "level": 2}),
        );
        run(
            "create_grid",
            json!({"start": {"x": 0, "y": -3048, "z": 0}, "end": {"x": 0, "y": 6096, "z": 0}, "extent": {"bottom": -304.8, "top": 6096}}),
        );
        run(
            "create_reference_plane",
            json!({"origin": {"x": 3048, "y": 0, "z": 0}, "normal": {"x": 1, "y": 0, "z": 0}, "half_size": {"u": 1524, "v": 1524}, "name": "RP"}),
        );
        let ops = plan(s.doc(), &RevitState::default(), None);
        let cats: Vec<&str> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::DirectShape { category, .. } => Some(category.as_str()),
                _ => None,
            })
            .collect();
        assert!(cats.contains(&"OST_StructuralColumns"), "{cats:?}");
        assert!(cats.contains(&"OST_StructuralFraming"), "{cats:?}");
        let grid = ops
            .iter()
            .find(|o| matches!(o, RevitOp::Grid { .. }))
            .expect("grid op");
        let RevitOp::Grid {
            name,
            curves,
            bottom,
            top,
            ..
        } = grid
        else {
            unreachable!()
        };
        assert_eq!(name, "1");
        assert_eq!(curves.len(), 1);
        assert_eq!(curves[0].start, [0.0, -10.0, 0.0]);
        assert_eq!(curves[0].end, [0.0, 20.0, 0.0]);
        assert_eq!((*bottom, *top), (Some(-1.0), Some(20.0)));
        let RevitOp::ReferencePlane {
            bubble_end,
            free_end,
            cut_vector,
            ..
        } = ops
            .iter()
            .find(|o| matches!(o, RevitOp::ReferencePlane { .. }))
            .expect("reference plane op")
        else {
            unreachable!()
        };
        // Normal +X: the plane holds the bubble → free line (along Y) and
        // the cut vector (Z).
        assert_eq!(bubble_end[0], 10.0);
        assert_eq!(free_end[0], 10.0);
        assert!((free_end[1] - bubble_end[1]).abs() > 9.99);
        assert!(cut_vector[0].abs() < 1e-9);
        // Types are not sent; an unchanged plan is idempotent.
        let state = RevitState {
            elements: ops
                .iter()
                .filter(|o| !o.uid().is_empty())
                .map(|o| RevitRecord {
                    ferro_uid: o.uid().into(),
                    unique_id: o.uid().into(),
                    signature: o.signature().into(),
                })
                .collect(),
        };
        let again = plan(s.doc(), &state, None);
        assert!(
            again
                .iter()
                .all(|o| matches!(o, RevitOp::JoinGeometry { .. } | RevitOp::Warning { .. })),
            "{again:?}"
        );
    }
}
