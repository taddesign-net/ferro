//! Drawing tools (D-72): app-side state machines. Each tool previews by
//! evaluating a command on a copy of the document, and commits exactly one
//! named command, so a human and an AI agent produce identical history.
//!
//! Drawing tools work on a **draw plane** picked by the first click: the face
//! of a Form under the cursor (any orientation; the shape is imprinted on it,
//! like SketchUp's sticky geometry), otherwise the active level.

use ferro_core::model::{keys, Document, ElementId, ParamValue};
use ferro_core::ops::commands::*;
use ferro_core::ops::form_commands::*;
use ferro_core::ops::mirror_align_commands::*;
use ferro_core::ops::solid_commands::FollowPath;
use ferro_core::topo::{EdgeId, FaceId, VertexId};
use ferro_core::{Angle, AnyCommand, Length, Point2, Point3, UnitVec3, Vec3};
use ferro_snap::{Ray, SnapKind, SnapResult};
use std::collections::HashSet;

mod annotation_tag;
mod arcs;
mod axes;
mod curves;
mod dimension;
mod draw_plane;
mod edges;
mod elements;
pub mod family_edit;
pub mod family_place;
mod geometry;
pub(crate) mod mep;
mod method;
mod shapes;
mod solid;
pub mod sub;
pub mod work_plane;
mod text_note;

pub use axes::ViewAxes;
pub use curves::CurveOptions;
use draw_plane::distance_to_boundary;
pub use draw_plane::DrawPlane;
pub use geometry::{constrained, offset_polyline};
use geometry::{line_param, plan_len};
pub use mep::{MepOptions, MepTool, SlopeMode};
pub use method::{DrawingMethod, MethodRun};
pub use shapes::{flip_along, MethodName};
pub use solid::{join_command, outer_shell_command, solid_command};

/// The tool and drawing method that a Ribbon create entry starts, by the
/// entry's stable id (Structural Column, Roof by Extrusion, Room Separator).
pub fn entry_method(id: &str) -> Option<(ToolKind, &'static str)> {
    Some(match id {
        "structural_column" => (ToolKind::Column, "column.structural"),
        "roof_extrusion" => (ToolKind::Roof, "roof.extrusion"),
        "room_separation" => (ToolKind::Room, "room.separator"),
        "foundation_isolated" => (ToolKind::Foundation, "foundation.isolated"),
        "foundation_wall" => (ToolKind::Foundation, "foundation.wall"),
        "foundation_slab" => (ToolKind::Foundation, "foundation.slab_sketch"),
        _ => return None,
    })
}

impl crate::app::FerroApp {
    /// Back to the idle selection for a newly opened or created document:
    /// ends the running tool, grip drags and edit mode, keeping nothing.
    pub(crate) fn end_tools_for_new_document(&mut self) {
        self.set_tool(ToolKind::Select);
        self.handles = Default::default();
        crate::ui::type_edit::leave(self);
    }

    /// Amend the last commit with `cmd` (ADR 0012 §5): undo it and run
    /// `cmd` as one step, while that commit is still the last step; if
    /// `cmd` fails the commit comes back.
    pub(crate) fn amend_last(&mut self, cmd: AnyCommand) {
        let last =
            self.tool.amend_depth() == Some(self.session.undo_depth()) && !self.session.can_redo();
        if !last {
            self.say("Nothing to amend: the last step is not this tool's", true);
            return;
        }
        // Undo cancels the tool: keep the base so a next value amends again.
        let base = self.tool.amend.take();
        self.undo();
        if self.run(cmd) {
            self.tool.amend = base;
            self.tool.committed(self.session.undo_depth());
        } else {
            self.redo();
        }
    }

    /// The active view's axis frame (M7-24.10.2); `None` = the model axes.
    pub(crate) fn axis_frame(&self) -> Option<ferro_core::geom::Plane> {
        self.axes.get(self.active_view())
    }

    /// Set the active view's axis frame (the Axes tool).
    pub(crate) fn set_axes(&mut self, frame: ferro_core::geom::Plane) {
        let view = self.active_view();
        self.axes.set(view, frame);
    }

    /// *Reset Axes*: the active view back to the model axes.
    pub(crate) fn reset_axes(&mut self) {
        let view = self.active_view();
        if self.axes.reset(view) {
            self.say("Axes reset to the model axes".to_string(), false);
        }
    }

    /// *Clear Work Plane* (ADR 0037 §5): the active view draws on its
    /// level again (one `set_view`).
    pub(crate) fn clear_work_plane(&mut self) {
        if self.has_work_plane() {
            self.edit_view(|c| c.settings.work_plane = Some(None));
        }
    }

    /// Whether the active view has a work plane (*Clear* is available).
    pub(crate) fn has_work_plane(&self) -> bool {
        work_plane::active(self.session.doc(), self.active_view()).is_some()
    }

    /// Set Work Plane in the unsaved default 3D view (HQ 2026-12-03): one
    /// undo step creates the work plane for `host` (or reuses a match),
    /// creates the view "3D View" and sets its `work_plane`.
    pub(crate) fn set_work_plane_host(
        &mut self,
        host: ferro_core::ops::work_plane_commands::WorkPlaneHostArgs,
    ) -> bool {
        let opened = self.session.begin_group("create_work_plane", self.ctx());
        let found = work_plane::matching(self.session.doc(), &host).or_else(|| {
            let args = serde_json::json!({ "host": host });
            let cmd = AnyCommand::from_tool("create_work_plane", &args).ok()?;
            self.run(cmd)
                .then(|| work_plane::matching(self.session.doc(), &host))
                .flatten()
        });
        let ok = found.is_some_and(|id| self.edit_view(|c| c.settings.work_plane = Some(Some(id))));
        if opened {
            if ok {
                self.end_group();
            } else {
                self.session.cancel_group();
            }
        }
        let doc = self.session.doc();
        self.selection.retain(|id| {
            !doc.get(*id)
                .is_some_and(ferro_core::model::work_plane::is_work_plane)
        });
        ok
    }

    /// A click on the running tool's own button: start it again at its
    /// first pick (options, method and the amendable last step kept).
    pub(crate) fn restart_tool(&mut self) {
        self.tool = self.tool.fresh();
        self.vcb.clear();
    }

    /// Ending a Tool Strip drawing tool outside editing drops the selection
    /// its commits made, so the drawing buttons are enabled again at once
    /// (they start only with nothing selected).
    pub(crate) fn drop_drawn_selection(&mut self) {
        if crate::ui::tool_strip::is_drawing_tool(self.tool.kind) && self.editing.is_none() {
            self.selection.clear();
        }
    }

    /// The element whose vertices, edges and faces are picked: a Form in
    /// Form editing or an element with geometry in Element editing (ADR
    /// 0030 §2).
    pub(crate) fn sub_editing(&self) -> Option<ElementId> {
        use crate::ui::type_edit::EditState;
        match self.editing {
            Some(EditState::Form(e)) | Some(EditState::Element(e)) => {
                self.doc().get(e)?.geometry().map(|_| e)
            }
            _ => None,
        }
    }

    /// Select by type in editing (ADR 0030 amendment 3 §10): the faces,
    /// edges or corners of the edited element ([`sub::of_kind`]).
    pub(crate) fn select_sub_kind(&mut self, kind: sub::SubKind) {
        let Some(e) = self.sub_editing() else {
            self.say("Select by type works while editing an element", true);
            return;
        };
        self.sub_sel = sub::of_kind(self.doc(), e, &self.sub_sel, kind);
        let n = self.sub_sel.len();
        let noun = kind.plural();
        let noun = if n == 1 {
            &noun[..noun.len() - 1]
        } else {
            noun
        };
        self.say(format!("{n} {noun} selected"), false);
    }

    /// The sub-element a click under `snap` picks now: the Tab candidate.
    pub(crate) fn sub_under(&self, snap: Option<SnapResult>) -> Option<SubPick> {
        let e = self.sub_editing()?;
        let c = sub::candidates(self.doc(), e, &snap?);
        let (base, i) = self.tool.sub_tab;
        if c.first().copied() != base {
            return c.first().copied();
        }
        c.get(i % c.len().max(1)).copied()
    }

    /// Tab in sub-element editing: the next candidate under the cursor
    /// (face → edge → corner → back). `false` when not editing.
    pub(crate) fn cycle_sub(&mut self, back: bool) -> bool {
        let Some(e) = self.sub_editing() else {
            return false;
        };
        let Some(s) = self.last_snap else {
            return true;
        };
        let c = sub::candidates(self.doc(), e, &s);
        let Some(first) = c.first().copied() else {
            return true;
        };
        let n = c.len();
        let (base, i) = self.tool.sub_tab;
        let i = if base == Some(first) { i } else { 0 };
        let i = if back { (i + n - 1) % n } else { (i + 1) % n };
        self.tool.sub_tab = (Some(first), i);
        true
    }

    /// Arm the Component tool with family type `t` (the Library panel's
    /// hook): it places `t` until Esc.
    // Called by app-ui's Library panel (m7/app-library-place).
    #[allow(dead_code)]
    pub(crate) fn place_family_type(&mut self, t: ElementId) {
        self.tool_options.family_type = Some(t);
        self.tool_options.family_width = None;
        self.set_tool(ToolKind::FamilyPlace);
    }

    /// Space while placing a component turns it 90°; `true` when used.
    pub(crate) fn space_rotates(&mut self) -> bool {
        if self.tool.kind != ToolKind::FamilyPlace {
            return false;
        }
        if family_place::wall_hosted(self.doc(), self.tool.opts.family_type) {
            self.say(
                "A wall-hosted component follows its wall: Space does not turn it.",
                false,
            );
            return true;
        }
        family_place::rotate_quarter(&mut self.tool);
        self.tool_options.family_rotation = self.tool.opts.family_rotation;
        true
    }

    /// Start tool `k` on its method `key`, without changing the method the
    /// tool remembers for its own button.
    pub(crate) fn set_tool_method(&mut self, k: ToolKind, key: &str) {
        self.set_tool(k);
        self.tool.set_method_key(key);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Select,
    Line,
    Rectangle,
    Circle,
    Arc,
    Polygon,
    /// Freehand (SketchUp): click, move to draw the stroke, click to end.
    Freehand,
    PushPull,
    Offset,
    Move,
    Rotate,
    Scale,
    /// Mirror (ADR 0017): pick an axis edge, or two axis points.
    Mirror,
    /// Align (ADR 0017): pick a reference edge / face, then a target.
    Align,
    Eraser,
    Paint,
    Tape,
    /// Protractor (SketchUp): centre, reference, angle → a reference line.
    Protractor,
    /// Axes (SketchUp): sets the active view's axis frame.
    Axes,
    Section,
    Wall,
    Floor,
    Door,
    Window,
    /// Solid tools (two picks: target, then the other Form): booleans
    /// through the kernel (ADR 0007) and the non-destructive cut (M5-5.3).
    Subtract,
    Unite,
    Intersect,
    /// Outer Shell (ADR 0030): the outer skin of a Form, or of two Forms united.
    OuterShell,
    IntersectFaces,
    ChamferEdges,
    FilletEdges,
    ThickenFaces,
    FollowMe,
    /// Trim (SketchUp): subtract the second Form from the first and keep it.
    Trim,
    /// Split (SketchUp): two Forms into their differences and their overlap.
    Split,
    /// Cut (keep cutter): a `cut` relationship row; the cutter stays.
    CutGeometry,
    /// Join Geometry (M5-5.2): a `join` row; the first pick wins.
    JoinGeometry,
    /// Unjoin Geometry: delete the `join` row of the two picks.
    UnjoinGeometry,
    /// Switch Join Order: reverse the `join` row of the two picks.
    SwitchJoinOrder,
    /// Element tools with drawing methods (ADR 0012 §11).
    Level,
    Column,
    Foundation,
    Beam,
    Grid,
    ReferencePlane,
    /// Set Work Plane (ADR 0037 §5): the active view's work plane.
    WorkPlane,
    Roof,
    Ceiling,
    Stair,
    Railing,
    Room,
    TextNote,
    Dimension,
    /// Tag by Category (ADR 0016 §6): one tag on a clicked element.
    AnnotationTag,
    /// Model Line (ADR 0014 §8): model curves by drawing methods.
    ModelCurve,
    /// Curve edit tools (ADR 0014 §8.4): pick model lines.
    CurveTrim,
    CurveSplit,
    CurveExtend,
    CurveMerge,
    CurveFillet,
    CurveChamfer,
    CurveBlend,
    CurveOffset,
    CurveRebuild,
    CurveDivide,
    /// MEP routing tools (ADR 0019 §12).
    Pipe,
    Duct,
    CableTray,
    Conduit,
    FlexPipe,
    FlexDuct,
    FamilyPlace,
}

impl ToolKind {
    /// Every tool (tests check icons, shortcuts and labels against it).
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ALL: [ToolKind; 72] = [
        ToolKind::Select,
        ToolKind::Line,
        ToolKind::Rectangle,
        ToolKind::Circle,
        ToolKind::Arc,
        ToolKind::Polygon,
        ToolKind::Freehand,
        ToolKind::PushPull,
        ToolKind::Offset,
        ToolKind::Move,
        ToolKind::Rotate,
        ToolKind::Scale,
        ToolKind::Mirror,
        ToolKind::Align,
        ToolKind::Eraser,
        ToolKind::Paint,
        ToolKind::Tape,
        ToolKind::Protractor,
        ToolKind::Axes,
        ToolKind::Section,
        ToolKind::Wall,
        ToolKind::Floor,
        ToolKind::Door,
        ToolKind::Window,
        ToolKind::Subtract,
        ToolKind::Unite,
        ToolKind::Intersect,
        ToolKind::OuterShell,
        ToolKind::IntersectFaces,
        ToolKind::ChamferEdges,
        ToolKind::FilletEdges,
        ToolKind::ThickenFaces,
        ToolKind::FollowMe,
        ToolKind::Trim,
        ToolKind::Split,
        ToolKind::CutGeometry,
        ToolKind::JoinGeometry,
        ToolKind::UnjoinGeometry,
        ToolKind::SwitchJoinOrder,
        ToolKind::Level,
        ToolKind::Column,
        ToolKind::Foundation,
        ToolKind::Beam,
        ToolKind::Grid,
        ToolKind::ReferencePlane,
        ToolKind::WorkPlane,
        ToolKind::Roof,
        ToolKind::Ceiling,
        ToolKind::Stair,
        ToolKind::Railing,
        ToolKind::Room,
        ToolKind::TextNote,
        ToolKind::Dimension,
        ToolKind::AnnotationTag,
        ToolKind::ModelCurve,
        ToolKind::CurveTrim,
        ToolKind::CurveSplit,
        ToolKind::CurveExtend,
        ToolKind::CurveMerge,
        ToolKind::CurveFillet,
        ToolKind::CurveChamfer,
        ToolKind::CurveBlend,
        ToolKind::CurveOffset,
        ToolKind::CurveRebuild,
        ToolKind::CurveDivide,
        ToolKind::Pipe,
        ToolKind::Duct,
        ToolKind::CableTray,
        ToolKind::Conduit,
        ToolKind::FlexPipe,
        ToolKind::FlexDuct,
        ToolKind::FamilyPlace,
    ];
    /// Tools that draw a chain of clicked points, or run drawing methods
    /// (Backspace steps back, an empty Enter finishes).
    pub fn is_chain(self) -> bool {
        matches!(
            self,
            ToolKind::Line | ToolKind::Polygon | ToolKind::Freehand
        ) || self.has_methods()
    }
    /// The Tab variants of a tool without drawing methods (SketchUp
    /// sub-tools); empty for the others.
    pub fn variants(self) -> &'static [MethodName] {
        match self {
            ToolKind::Rectangle => &shapes::RECTANGLE_METHODS,
            ToolKind::Polygon => &shapes::POLYGON_METHODS,
            ToolKind::Arc => &arcs::ARC_METHODS,
            ToolKind::Axes => &axes::AXES_METHODS,
            _ => &[],
        }
    }
    /// Whether Tab cycles something in this tool (methods or variants).
    pub fn tab_cycles(self) -> bool {
        self.methods().len() > 1 || self.variants().len() > 1
    }
    /// The tool's drawing methods in Tab order (ADR 0012 §2); index 0 is
    /// the first-use default. Empty for tools without methods.
    pub fn methods(self) -> &'static [DrawingMethod] {
        elements::methods_of(self)
    }
    /// Whether the tool runs drawing methods.
    pub fn has_methods(self) -> bool {
        !self.methods().is_empty()
    }
    /// The solid tools: pick a target, then the other element.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn is_solid(self) -> bool {
        matches!(
            self,
            ToolKind::Subtract
                | ToolKind::Unite
                | ToolKind::Intersect
                | ToolKind::OuterShell
                | ToolKind::Trim
                | ToolKind::Split
                | ToolKind::IntersectFaces
                | ToolKind::CutGeometry
                | ToolKind::JoinGeometry
                | ToolKind::UnjoinGeometry
                | ToolKind::SwitchJoinOrder
        )
    }
    pub fn is_bim(self) -> bool {
        self.has_methods()
    }
    /// The Model Line tool and the curve edit tools (ADR 0014 §8).
    pub fn is_curve(self) -> bool {
        curves::methods_of(self).is_some()
    }
    pub fn label(self) -> &'static str {
        match self {
            ToolKind::Select => "Modify",
            ToolKind::Line => "Line",
            ToolKind::Rectangle => "Rectangle",
            ToolKind::Circle => "Circle",
            ToolKind::Arc => "Arc",
            ToolKind::Tape => "Tape Measure",
            ToolKind::Protractor => "Protractor",
            ToolKind::Axes => "Axes",
            ToolKind::Section => "Section Plane",
            ToolKind::Polygon => "Polygon",
            ToolKind::Freehand => "Freehand",
            ToolKind::PushPull => "Push/Pull",
            ToolKind::Offset => "Offset",
            ToolKind::Move => "Move",
            ToolKind::Rotate => "Rotate",
            ToolKind::Scale => "Scale",
            ToolKind::Mirror => "Mirror",
            ToolKind::Align => "Align",
            ToolKind::Eraser => "Eraser",
            ToolKind::Paint => "Paint",
            ToolKind::Wall => "Wall",
            ToolKind::Floor => "Floor",
            ToolKind::Door => "Door",
            ToolKind::Window => "Window",
            ToolKind::Subtract => "Subtract",
            ToolKind::Unite => "Unite",
            ToolKind::Intersect => "Intersect",
            ToolKind::OuterShell => "Outer Shell",
            ToolKind::IntersectFaces => "Intersect Faces",
            ToolKind::ChamferEdges => "Chamfer Edges",
            ToolKind::FilletEdges => "Fillet Edges",
            ToolKind::ThickenFaces => "Thicken Faces",
            ToolKind::FollowMe => "Follow Me",
            ToolKind::Trim => "Trim",
            ToolKind::Split => "Split",
            ToolKind::CutGeometry => "Cut (keep cutter)",
            ToolKind::JoinGeometry => "Join Geometry",
            ToolKind::UnjoinGeometry => "Unjoin Geometry",
            ToolKind::SwitchJoinOrder => "Switch Join Order",
            ToolKind::Level => "Level",
            ToolKind::Column => "Column",
            ToolKind::Foundation => "Foundation",
            ToolKind::Beam => "Beam",
            ToolKind::Grid => "Grid",
            ToolKind::ReferencePlane => "Reference Plane",
            ToolKind::WorkPlane => "Set",
            ToolKind::Roof => "Roof",
            ToolKind::Ceiling => "Ceiling",
            ToolKind::Stair => "Stair",
            ToolKind::Railing => "Railing",
            ToolKind::Room => "Room",
            ToolKind::TextNote => "Text",
            ToolKind::AnnotationTag => "Tag",
            ToolKind::Dimension => "Dimension",
            ToolKind::ModelCurve => "Model Line",
            ToolKind::CurveTrim => "Trim",
            ToolKind::CurveSplit => "Split",
            ToolKind::CurveExtend => "Extend",
            ToolKind::CurveMerge => "Merge",
            ToolKind::CurveFillet => "Fillet",
            ToolKind::CurveChamfer => "Chamfer",
            ToolKind::CurveBlend => "Blend",
            ToolKind::CurveOffset => "Offset Curve",
            ToolKind::CurveRebuild => "Rebuild",
            ToolKind::CurveDivide => "Divide",
            ToolKind::Pipe => "Pipe",
            ToolKind::Duct => "Duct",
            ToolKind::CableTray => "Cable Tray",
            ToolKind::Conduit => "Conduit",
            ToolKind::FlexPipe => "Flex Pipe",
            ToolKind::FlexDuct => "Flex Duct",
            ToolKind::FamilyPlace => "Component",
        }
    }
}

/// One control a command shows in the Options Bar (Revit Options Bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolOption {
    /// Wall type for new walls (`wall_type`).
    WallType,
    /// Unconnected height of new walls, mm.
    Height,
    /// Wall location line.
    LocationLine,
    /// Chain: the command stays for another chain after one is finished.
    Chain,
    /// Lateral offset of new walls from the clicked path, mm.
    WallOffset,
    /// Floor type for new floors (`floor_type`).
    FloorType,
    /// Offset of new floors from the level, mm.
    LevelOffset,
    /// Move makes a copy (`copy_elements`).
    Copy,
    /// Move only along X, Y or Z (the vector's largest component).
    Constrain,
    /// Multiple: the command stays for another use after one is finished.
    Multiple,
    /// Rotate by a typed angle (Enter in the field rotates).
    Angle,
    /// Rotate about the selection's centre (the centre click is skipped).
    Centre,
    /// Offset by a fixed distance (one click on a face commits).
    Distance,
    /// Mirror: pick an edge as the axis, or draw the axis with two points.
    MirrorAxis,
    /// Curve tools (ADR 0014 §8): degree of new curves.
    CurveDegree,
    /// Fillet radius, mm.
    FilletRadius,
    /// Chamfer distances, mm.
    ChamferDistances,
    /// Fillet / chamfer result merged into one model line.
    JoinCurves,
    /// Blend continuity G1 / G2.
    BlendContinuity,
    /// Offset distance (or by cursor), mm.
    OffsetDistance,
    /// Offset corner style.
    OffsetCorners,
    /// Offset to both sides.
    BothSides,
    /// Rebuild point count and degree.
    RebuildPoints,
    /// Divide by count or length.
    DivideBy,
    /// Extend by this length, mm.
    ExtendLength,
    /// MEP tools (ADR 0019 §12): curve type.
    MepType,
    /// MEP tools: system type (pipes, ducts, flex).
    MepSystemType,
    /// MEP tools: diameter, or width × height.
    MepSize,
    /// MEP tools: middle elevation from the level, mm.
    MepOffset,
    /// Pipes and ducts: slope off / up / down and its value.
    MepSlope,
    /// MEP tools: horizontal and vertical justification.
    MepJustification,
    /// MEP tools: inherit size / elevation from the start connector.
    MepInherit,
}

impl ToolOption {
    /// Label shown in the Options Bar.
    pub fn label(self) -> &'static str {
        match self {
            ToolOption::WallType => "Type",
            ToolOption::Height => "Height",
            ToolOption::LocationLine => "Location line",
            ToolOption::Chain => "Chain",
            ToolOption::WallOffset => "Offset",
            ToolOption::FloorType => "Type",
            ToolOption::LevelOffset => "Offset from level",
            ToolOption::Copy => "Copy",
            ToolOption::Constrain => "Constrain",
            ToolOption::Multiple => "Multiple",
            ToolOption::Angle => "Angle",
            ToolOption::Centre => "Centre at selection",
            ToolOption::Distance => "Distance",
            ToolOption::MirrorAxis => "Axis",
            ToolOption::CurveDegree => "Degree",
            ToolOption::FilletRadius => "Radius",
            ToolOption::ChamferDistances => "Distances",
            ToolOption::JoinCurves => "Merge result",
            ToolOption::BlendContinuity => "Continuity",
            ToolOption::OffsetDistance => "Distance",
            ToolOption::OffsetCorners => "Corners",
            ToolOption::BothSides => "Both sides",
            ToolOption::RebuildPoints => "Points",
            ToolOption::DivideBy => "Divide by",
            ToolOption::ExtendLength => "Length",
            ToolOption::MepType => "Type",
            ToolOption::MepSystemType => "System",
            ToolOption::MepSize => "Size",
            ToolOption::MepOffset => "Middle elevation",
            ToolOption::MepSlope => "Slope",
            ToolOption::MepJustification => "Justification",
            ToolOption::MepInherit => "Inherit",
        }
    }
}

/// The values of the Options Bar, kept between commands (app state, never
/// saved). Lengths in mm, angles in radians; `None` = the command's default.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolOptions {
    pub wall_type: Option<ElementId>,
    pub wall_height: Option<f64>,
    pub location_line: ferro_core::model::bim::LocationLine,
    pub chain: bool,
    pub wall_offset: f64,
    pub floor_type: Option<ElementId>,
    pub floor_offset: f64,
    pub copy: bool,
    pub constrain: bool,
    pub multiple: bool,
    pub angle: Option<f64>,
    pub centre: bool,
    pub distance: Option<f64>,
    /// Mirror draws its axis with two points (`false`: picks an edge).
    pub mirror_draw: bool,
    /// The curve tools' values (ADR 0014 §8).
    pub curve: CurveOptions,
    /// The MEP tools' values, by [`MepTool::index`].
    pub mep: [MepOptions; 6],
    /// The family type the Component tool places (armed from the library).
    pub family_type: Option<ElementId>,
    /// The Component tool's rotation about Z, radians (Space adds 90°).
    pub family_rotation: f64,
    /// The width of the type the Component tool places, mm (typed; `None`
    /// = the armed type).
    pub family_width: Option<f64>,
}

impl Default for ToolOptions {
    fn default() -> Self {
        ToolOptions {
            wall_type: None,
            wall_height: None,
            location_line: Default::default(),
            chain: false,
            wall_offset: 0.0,
            floor_type: None,
            floor_offset: 0.0,
            copy: false,
            constrain: false,
            multiple: false,
            angle: None,
            centre: true,
            distance: None,
            mirror_draw: false,
            curve: CurveOptions::default(),
            mep: mep::default_options(),
            family_type: None,
            family_rotation: 0.0,
            family_width: None,
        }
    }
}

impl ToolKind {
    /// What the Options Bar shows for this command (empty for the idle
    /// selection). New tools declare their options here.
    pub fn options(self) -> &'static [ToolOption] {
        use ToolOption::*;
        match self {
            ToolKind::Select => &[],
            ToolKind::Wall => &[WallType, Height, LocationLine, WallOffset, Chain],
            ToolKind::Floor => &[FloorType, LevelOffset],
            ToolKind::Line => &[Chain],
            ToolKind::Move => &[Copy, Constrain, Multiple],
            ToolKind::Rotate => &[Angle, Centre, Multiple],
            ToolKind::Offset => &[Distance, Multiple],
            ToolKind::Mirror => &[Copy, MirrorAxis],
            ToolKind::Align => &[Multiple],
            ToolKind::Pipe | ToolKind::Duct => &[
                MepType,
                MepSystemType,
                MepSize,
                MepOffset,
                MepSlope,
                MepJustification,
                MepInherit,
            ],
            ToolKind::CableTray | ToolKind::Conduit => {
                &[MepType, MepSize, MepOffset, MepJustification, MepInherit]
            }
            ToolKind::FlexPipe | ToolKind::FlexDuct => {
                &[MepType, MepSystemType, MepSize, MepOffset, MepInherit]
            }
            ToolKind::Scale
            | ToolKind::PushPull
            | ToolKind::Door
            | ToolKind::Window
            | ToolKind::Eraser
            | ToolKind::Paint
            | ToolKind::Tape => &[Multiple],
            k if k.is_curve() => curves::options(k),
            _ => &[],
        }
    }

    /// Whether the command stays after one finished use (its Chain or
    /// Multiple option is ticked). The idle selection always stays.
    /// Shape tools stay active after a commit, as in SketchUp (ADR 0030
    /// amendment 1 §2), and so do Tape and Protractor (a typed rescale
    /// follows a measurement): Esc or Space goes back to Select.
    pub fn stays_active(self) -> bool {
        matches!(
            self,
            ToolKind::Line
                | ToolKind::Arc
                | ToolKind::Rectangle
                | ToolKind::Circle
                | ToolKind::Polygon
                | ToolKind::PushPull
                | ToolKind::ThickenFaces
                | ToolKind::Offset
                | ToolKind::Freehand
                | ToolKind::Tape
                | ToolKind::Protractor
        )
    }

    /// Tools whose press, drag and release make the two clicks of
    /// click-move-click, committing on release (ADR 0030 §4).
    pub fn drags(self) -> bool {
        matches!(
            self,
            ToolKind::PushPull | ToolKind::Move | ToolKind::Rotate | ToolKind::Scale
        )
    }

    pub fn repeats(self, o: &ToolOptions) -> bool {
        let opts = self.options();
        self == ToolKind::Select
            || self.stays_active()
            || MepTool::of(self).is_some()
            || self == ToolKind::FamilyPlace
            || self == ToolKind::WorkPlane
            || (opts.contains(&ToolOption::Chain) && o.chain)
            || (opts.contains(&ToolOption::Multiple) && o.multiple)
    }
}

/// What the tool sees each frame.
pub struct ToolCtx<'a> {
    pub doc: &'a Document,
    pub snap: Option<SnapResult>,
    pub ray: Ray,
    pub selection: &'a HashSet<ElementId>,
    /// Active level (id, elevation mm).
    pub level: Option<(ElementId, f64)>,
    /// Ctrl / Alt held: copy while moving.
    pub copy: bool,
    /// Cursor distance to the chain's first point (px), if any.
    pub near_first_px: Option<f32>,
    /// Material the Paint tool applies.
    pub material: Option<ElementId>,
    /// The Form being edited (double-clicked), and its picked parts.
    pub editing: Option<ElementId>,
    pub sub: &'a [SubPick],
    /// The open MEP connector under the cursor (ADR 0019 §12), snapped by
    /// `ferro-snap` for the MEP tools.
    pub connector: Option<ferro_snap::connector::OpenConnector>,
    /// The active view's axis frame (`None`: the model axes).
    pub frame: Option<ferro_core::geom::Plane>,
}

/// Part of a Form picked while editing it (SketchUp group editing).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubPick {
    Face(FaceId),
    Edge(EdgeId),
    Vertex(VertexId),
}

/// The vertex, edge or face of `element` under the snap.
pub fn pick_sub(doc: &Document, element: ElementId, s: &SnapResult) -> Option<SubPick> {
    if s.element != Some(element) {
        return None;
    }
    let body = doc.get(element)?.geometry()?;
    match s.kind {
        SnapKind::Endpoint => body
            .vertices()
            .find(|(_, p)| p.distance_to(s.point) <= 0.5)
            .map(|(v, _)| SubPick::Vertex(v)),
        SnapKind::OnEdge | SnapKind::Midpoint => body
            .edges()
            .find(|(_, a, b)| {
                let ab = *b - *a;
                let t = ((s.point - *a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                (*a + ab * t).distance_to(s.point) <= 0.5
            })
            .map(|(e, _, _)| SubPick::Edge(e)),
        _ => s.face.map(SubPick::Face),
    }
}

pub enum SelectOp {
    Set(Vec<ElementId>),
    Toggle(ElementId),
    Clear,
}

pub enum ToolEvent {
    None,
    /// Show a message (measurements).
    Message(String),
    /// Cut the view with a section plane: geometry on the side `normal`
    /// points to is not drawn (view state, not a document change).
    Section(SectionPlane),
    Commit(AnyCommand),
    /// Several commands committed as one undo step (`*n` arrays, one
    /// element per picked edge, face or grid intersection).
    CommitAll(Vec<AnyCommand>),
    Select(SelectOp),
    /// Paint's sampler (Ctrl / Cmd click): this material becomes current.
    SetMaterial(ElementId),
    /// The Axes tool: this frame becomes the active view's axis frame.
    Axes(ferro_core::geom::Plane),
    /// A value typed right after a commit: undo that commit and run this
    /// instead, as one step (ADR 0012 §5).
    Amend(Box<AnyCommand>),
}

/// A section plane: a point on it and the normal of the side cut away
/// (the same type views store, M5-22).
pub use ferro_core::model::SectionPlane;

#[derive(Debug, Clone)]
struct PushPullDrag {
    element: ElementId,
    face: FaceId,
    start: Point3,
    normal: UnitVec3,
}

#[derive(Debug, Clone)]
struct OffsetPick {
    element: ElementId,
    face: FaceId,
    boundary: Vec<Point3>,
    plane: DrawPlane,
}

#[derive(Debug, Clone)]
pub struct ToolState {
    pub kind: ToolKind,
    plane: Option<DrawPlane>,
    rect_first: Option<Point3>,
    circle_center: Option<Point3>,
    poly: Vec<Point3>,
    drag: Option<PushPullDrag>,
    offset: Option<OffsetPick>,
    /// The Form and its edges picked by Chamfer Edges.
    edge_pick: Option<(ElementId, Vec<EdgeId>)>,
    /// The Form and its faces picked by Thicken Faces, and the last face's point and normal.
    face_pick: Option<(ElementId, Vec<FaceId>)>,
    /// Follow Me: the flat face (profile) picked first.
    follow_face: Option<(ElementId, FaceId)>,
    face_ref: Option<(Point3, UnitVec3)>,
    move_base: Option<Point3>,
    move_elems: Vec<ElementId>,
    pivot: Option<Point3>,
    reference: Option<Point3>,
    /// Last push / pull distance (double-click repeats it, as in SketchUp).
    pub last_push: Option<f64>,
    /// The active view element: view-scope text notes belong to it
    /// (`None`: the in-memory default 3D view).
    pub view: Option<ElementId>,
    /// Set Work Plane has set the work plane: the tool ends next frame.
    pub work_plane_set: bool,
    /// Set Work Plane picked this host in the unsaved default 3D view: the
    /// app creates the view with it next frame ([`FerroApp::set_work_plane_host`]).
    pub work_plane_pending: Option<ferro_core::ops::work_plane_commands::WorkPlaneHostArgs>,
    /// Push/Pull starts from a new face (`new_start_face`); each Ctrl press
    /// toggles it, as in SketchUp.
    pub new_start: bool,
    /// Ctrl was held last frame (to see a new press).
    ctrl_down: bool,
    /// The Ctrl press now held flipped `new_start` (a key pressed with it,
    /// a shortcut such as Ctrl+Z, flips it back).
    ctrl_toggled: bool,
    /// Move started by Paste: always copies.
    paste: bool,
    /// The chain started on an edge or corner of this Form: its plane is
    /// decided by the second point.
    pending_face_of: Option<ElementId>,
    /// Move of parts of a Form (stretch) instead of whole elements.
    geom: Option<(ElementId, Vec<SubPick>)>,
    /// Arc: start and end points (the third click sets the bulge).
    arc: Vec<Point3>,
    /// Tape measure start.
    tape: Option<Point3>,
    /// Section Plane: the clicked face (point and outward normal).
    section: Option<SectionPlane>,
    /// Solid tools: the target picked first.
    solid_target: Option<ElementId>,
    /// Align: the picked reference.
    align_ref: Option<AlignReference>,
    /// Align: what to highlight for the picked reference.
    align_mark: Option<RefMark>,
    /// Align: the picked target (element, reference, highlight), waiting
    /// for the confirming click or Enter.
    align_target: Option<(ElementId, AlignReference, RefMark)>,
    /// Align: offset from the reference typed in the VCB (mm).
    align_offset: f64,
    /// Mirror: the axis picked (start, end, copy), waiting for the
    /// confirming click or Enter.
    mirror_set: Option<(Point3, Point3, bool)>,
    /// Move / Copy / Rotate / Scale: the result set by the last click,
    /// drawn as a ghost until the confirming click, Enter or FE.
    transform_set: Option<AnyCommand>,
    /// The Options Bar values this command uses.
    pub opts: ToolOptions,
    /// The drawing method state (tools with methods, ADR 0012).
    run: MethodRun,
    /// Sub-element editing: the default candidate under the cursor when Tab
    /// was last pressed, and the candidate index Tab reached.
    pub(crate) sub_tab: (Option<SubPick>, usize),
    /// Sub-element editing: the name of the candidate under the cursor.
    pub(crate) sub_hover: Option<&'static str>,
    /// The primary button is held in a drag that this tool takes (ADR
    /// 0030 §4): the release makes the next pick.
    held: bool,
    /// Index into [`ToolKind::variants`] (Tab cycles it).
    variant: usize,
    /// Circle: segments typed as `Ns` (24 until then).
    segments: Option<u32>,
    /// Regular polygon: sides typed as `Ns`.
    sides: u32,
    /// Tape: the last measurement (start, end), for a typed rescale.
    tape_last: Option<(Point3, Point3)>,
    /// Tape: the direction of the edge the measurement started on (a
    /// guide line parallel to it), `None` from a point (a guide point).
    tape_edge: Option<Vec3>,
    /// The face plane frozen while Shift is held (ADR 0012 §3 rule 2).
    shift_face: Option<DrawPlane>,
    /// The tool just before its last commit, replayed by a value typed
    /// right after it (ADR 0012 §5).
    amend: Option<Box<ToolState>>,
    /// Undo depth right after that commit: amending needs it to still be
    /// the last step.
    amend_depth: Option<usize>,
}

fn is_point_snap(k: SnapKind) -> bool {
    k.is_point()
}

/// Signed distance along `normal` from `start` that a face drag sets (mm),
/// for Push/Pull and shape handles.
pub(crate) fn distance_along(
    start: Point3,
    normal: UnitVec3,
    snap: Option<SnapResult>,
    ray: &Ray,
) -> Option<f64> {
    // A point snap off the face's plane (a corner or edge of another
    // element) sets the height it lies at; a point in the face's own plane
    // (its corners) would give no distance, so the cursor ray decides.
    let along = |p: Point3| (p - start).dot(normal.as_vec());
    if let Some(s) = snap.filter(|s| is_point_snap(s.kind) && along(s.point).abs() >= 1.0) {
        return Some(along(s.point));
    }
    line_param(start, normal, ray)
}

/// Point on `plane` under the cursor: a point snap projected onto the plane,
/// else where the cursor ray meets it.
fn on_plane(ctx: &ToolCtx, plane: &DrawPlane) -> Option<Point3> {
    if let Some(s) = ctx.snap.filter(|s| is_point_snap(s.kind)) {
        return Some(plane.project(s.point));
    }
    let n = plane.n.as_vec();
    let d = ctx.ray.dir.as_vec();
    let den = d.dot(n);
    if den.abs() > 1e-9 {
        let t = (plane.origin - ctx.ray.origin).dot(n) / den;
        if t > 0.0 {
            return Some(ctx.ray.at(t));
        }
    }
    ctx.snap.map(|s| plane.project(s.point))
}

/// Where `ray` meets `plane` in front of its origin.
fn ray_on_plane(ray: &Ray, plane: &DrawPlane) -> Option<Point3> {
    let n = plane.n.as_vec();
    let den = ray.dir.as_vec().dot(n);
    if den.abs() <= 1e-9 {
        return None;
    }
    let t = (plane.origin - ray.origin).dot(n) / den;
    (t > 0.0).then(|| ray.at(t))
}

/// The face of Form `element` whose plane holds every point of `pts`, with
/// the segment's midpoint inside it (how SketchUp decides which face a line
/// started on an edge belongs to).
fn face_containing(
    doc: &Document,
    element: ElementId,
    pts: &[Point3],
) -> Option<(FaceId, UnitVec3)> {
    let body = doc.get(element)?.geometry()?;
    let mid = Point3::centroid(pts)?;
    body.face_ids().find_map(|f| {
        let n = body.face_normal(f).ok()?;
        let fp = body.face_points(f).ok()?;
        let plane = ferro_core::geom::Plane::from_origin_normal(fp[0], n);
        if pts.iter().any(|p| plane.signed_distance_to(*p).abs() > 0.5) {
            return None;
        }
        let poly: Vec<Point2> = fp.iter().map(|q| plane.to_local(*q)).collect();
        ferro_core::geom::predicates::point_in_polygon(plane.to_local(mid), &poly).then_some((f, n))
    })
}

/// `true` if `p` lies on an edge of face `f` of `element` (within 1 mm).
fn on_face_boundary(doc: &Document, element: ElementId, f: FaceId, p: Point3) -> bool {
    let Some(body) = doc.get(element).and_then(|e| e.geometry()) else {
        return false;
    };
    let Ok(face) = body.face(f) else { return false };
    std::iter::once(face.outer)
        .chain(face.holes.iter().copied())
        .any(|l| {
            let pts = body.loop_points(l);
            (0..pts.len()).any(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                let ab = b - a;
                let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
                (a + ab * t).distance_to(p) <= 1.0
            })
        })
}

/// The edge of the snapped element under the snap point (within 0.5 mm).
fn edge_at(doc: &Document, s: &SnapResult) -> Option<(Point3, Point3)> {
    let body = doc.get(s.element?)?.geometry()?;
    body.edges()
        .find(|(_, a, b)| {
            let ab = *b - *a;
            let t = ((s.point - *a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
            (*a + ab * t).distance_to(s.point) <= 0.5
        })
        .map(|(_, a, b)| (a, b))
}

/// A face, edge or point reference of Align or Mirror, to highlight.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RefMark {
    /// A face of an element (tinted with the accent).
    Face(ElementId, FaceId),
    /// An edge or axis between two points (mm), drawn as a thick line.
    Edge(Point3, Point3),
    /// A corner (targets only), drawn as a dot.
    Point(Point3),
}

/// An align reference from a snap and what to highlight: a face gives its
/// normal, an edge its direction (at least 1 mm long), a corner a bare
/// point (targets only).
fn align_pick_at(
    doc: &Document,
    s: &SnapResult,
    target: bool,
) -> Option<(AlignReference, RefMark)> {
    let element = s.element?;
    match s.kind {
        SnapKind::OnFace => Some((
            AlignReference {
                point: s.point,
                normal: Some(s.normal?.as_vec()),
                direction: None,
            },
            s.face
                .map(|f| RefMark::Face(element, f))
                .unwrap_or(RefMark::Point(s.point)),
        )),
        SnapKind::OnEdge | SnapKind::Midpoint => {
            let (a, b) = edge_at(doc, s)?;
            if a.distance_to(b) < 1.0 {
                return None;
            }
            Some((
                AlignReference {
                    point: s.point,
                    normal: None,
                    direction: Some(b - a),
                },
                RefMark::Edge(a, b),
            ))
        }
        SnapKind::Endpoint if target => Some((
            AlignReference {
                point: s.point,
                normal: None,
                direction: None,
            },
            RefMark::Point(s.point),
        )),
        _ => None,
    }
}

/// `v` without its component along the unit vector `u`.
fn perp(v: Vec3, u: Vec3) -> Vec3 {
    v - u * v.dot(u)
}

/// Unit normal of the Align plane through edge `rp` + t·`d` (mm) for `target`; `None` if `d` is zero.
//
// Revit Align: the perpendicular from the target to the edge's line, so
// there is no fixed vector. In a plan or elevation (`view` along an axis)
// it stays in that work plane; in other 3D views a horizontal edge moves
// the target horizontally when it can, else along the perpendicular. A
// target edge only moves across itself; a target face perpendicular to the
// edge slides along its own normal.
pub fn align_edge_normal(
    rp: Point3,
    d: Vec3,
    target: &AlignReference,
    view: Option<Vec3>,
) -> Option<Vec3> {
    use ferro_core::math::tol::{ANGLE_TOL, VERTEX_TOL};
    let du = d.normalize()?.as_vec();
    if let Some(n) = target
        .normal
        .and_then(|n| n.normalize())
        .map(|n| n.as_vec())
    {
        if n.dot(du).abs() <= ANGLE_TOL {
            return Some(n);
        }
    }
    let mut w = perp(rp - target.point, du);
    // A target edge slides along itself: only the part across it moves.
    if let Some(t) = target.direction.and_then(|t| t.normalize()) {
        w = perp(w, t.as_vec());
    }
    let axis_view = view
        .and_then(|v| v.normalize())
        .map(|v| v.as_vec())
        .filter(|v| v.x.abs().max(v.y.abs()).max(v.z.abs()) >= 0.999);
    if let Some(v) = axis_view {
        w = perp(perp(w, v), du);
    } else if du.z.abs() <= ANGLE_TOL {
        let h = Vec3::new(w.x, w.y, 0.0);
        if h.length() > VERTEX_TOL {
            w = h;
        }
    }
    if w.length() > VERTEX_TOL {
        return w.normalize().map(|u| u.as_vec());
    }
    // Already on the line: any plane through it gives no motion.
    Vec3::Z
        .cross(du)
        .normalize()
        .or_else(|| du.cross(Vec3::X).normalize())
        .map(|u| u.as_vec())
}

fn is_form(doc: &Document, e: ElementId) -> bool {
    doc.get(e).is_some_and(|x| x.as_form().is_some())
}

impl ToolState {
    pub fn new(kind: ToolKind) -> Self {
        ToolState {
            kind,
            plane: None,
            rect_first: None,
            circle_center: None,
            poly: Vec::new(),
            drag: None,
            offset: None,
            edge_pick: None,
            face_pick: None,
            follow_face: None,
            face_ref: None,
            move_base: None,
            move_elems: Vec::new(),
            pivot: None,
            reference: None,
            last_push: None,
            new_start: false,
            ctrl_down: false,
            ctrl_toggled: false,
            paste: false,
            pending_face_of: None,
            geom: None,
            arc: Vec::new(),
            tape: None,
            section: None,
            solid_target: None,
            align_ref: None,
            align_mark: None,
            align_target: None,
            align_offset: 0.0,
            mirror_set: None,
            transform_set: None,
            opts: ToolOptions::default(),
            run: MethodRun::default(),
            sub_tab: (None, 0),
            sub_hover: None,
            held: false,
            variant: 0,
            segments: None,
            sides: shapes::DEFAULT_SIDES,
            tape_last: None,
            tape_edge: None,
            shift_face: None,
            amend: None,
            amend_depth: None,
            view: None,
            work_plane_set: false,
            work_plane_pending: None,
        }
    }

    /// A drag of this tool is held (press seen, release not yet).
    pub fn held(&self) -> bool {
        self.held
    }

    /// The press of a drag was taken (`true`) or its release (`false`).
    pub fn set_held(&mut self, held: bool) {
        self.held = held;
    }

    /// Esc while the button is held: drop the picks of this use, keep the
    /// tool, and let the release do nothing. `false` when nothing is held.
    pub fn cancel_held(&mut self) -> bool {
        if !self.held {
            return false;
        }
        self.cancel();
        true
    }

    /// A new state of the same tool that keeps what the user set: options,
    /// method or variant, typed fields, segments, sides and the last push.
    pub fn fresh(&self) -> ToolState {
        let mut t = self.clone();
        t.cancel();
        t
    }

    /// The running Tab variant, for tools that have variants.
    pub fn variant(&self) -> Option<MethodName> {
        self.kind.variants().get(self.variant).copied()
    }

    /// Start on the method or variant with stable `key`; `false` if the
    /// tool has none by that key.
    pub fn set_method_key(&mut self, key: &str) -> bool {
        if let Some(i) = self.kind.methods().iter().position(|m| m.key == key) {
            self.set_method(i);
            return true;
        }
        match self.kind.variants().iter().position(|v| v.key == key) {
            Some(i) => {
                self.cancel();
                self.variant = i;
                true
            }
            None => false,
        }
    }

    /// Tab on a tool with variants: the next or previous one, dropping the
    /// picks. Returns its key.
    pub(super) fn cycle_variant(&mut self, back: bool) -> Option<&'static str> {
        let n = self.kind.variants().len();
        if n < 2 {
            return None;
        }
        let i = if back {
            (self.variant + n - 1) % n
        } else {
            (self.variant + 1) % n
        };
        self.cancel();
        self.variant = i;
        self.variant().map(|v| v.key)
    }

    /// The regular-polygon variant runs (inscribed or circumscribed).
    fn regular(&self) -> Option<bool> {
        match (self.kind, self.variant) {
            (ToolKind::Polygon, 1) => Some(false),
            (ToolKind::Polygon, 2) => Some(true),
            _ => None,
        }
    }

    /// The rotated-rectangle variant runs.
    fn rotated(&self) -> bool {
        self.kind == ToolKind::Rectangle && self.variant == 1
    }

    /// Each frame with the cursor: Freehand samples its stroke.
    pub fn track(&mut self, ctx: &ToolCtx) {
        if self.kind != ToolKind::Freehand || self.poly.is_empty() {
            return;
        }
        let Some(plane) = self.plane else { return };
        // The raw cursor on the draw plane: snaps and axis inferences would
        // pull the stroke into steps that double back on themselves.
        if let Some(p) = ray_on_plane(&ctx.ray, &plane) {
            shapes::freehand_sample(&mut self.poly, p);
        }
    }

    /// End the Freehand stroke at the cursor: closed when it ends near its
    /// start or inside a face, open (splitting) when it ends on the face's
    /// edge; in space it closes into a face, as Line does.
    fn finish_freehand(&mut self, ctx: &ToolCtx) -> ToolEvent {
        let Some(plane) = self.plane else {
            return ToolEvent::None;
        };
        if let Some(p) = ctx.snap.map(|s| s.point).or_else(|| on_plane(ctx, &plane)) {
            let p = plane.project(p);
            if self.poly.last().is_none_or(|l| l.distance_to(p) >= 1.0) {
                self.poly.push(p);
            }
        }
        let near_start = ctx.near_first_px.is_some_and(|d| d <= 10.0);
        let mut pts = shapes::simplify(&self.poly, shapes::FREEHAND_TOL);
        if near_start && pts.len() >= 4 {
            pts.pop();
        }
        let open = !near_start
            && match plane.face {
                Some((e, f)) => {
                    let ends = [pts.first(), pts.last()];
                    ends.iter()
                        .all(|q| q.is_some_and(|q| on_face_boundary(ctx.doc, e, f, *q)))
                }
                None => false,
            };
        self.poly = pts;
        if self.poly.len() < if open { 2 } else { 3 } {
            self.poly.clear();
            self.plane = None;
            return ToolEvent::Message("Draw a longer stroke".into());
        }
        self.close_chain(!open)
    }

    pub fn is_active(&self) -> bool {
        !self.run.picks.is_empty()
            || self.rect_first.is_some()
            || self.circle_center.is_some()
            || !self.arc.is_empty()
            || self.tape.is_some()
            || self.section.is_some()
            || !self.poly.is_empty()
            || self.drag.is_some()
            || self.offset.is_some()
            || self.edge_pick.is_some()
            || self.face_pick.is_some()
            || self.follow_face.is_some()
            || self.move_base.is_some()
            || self.pivot.is_some()
            || self.solid_target.is_some()
            || self.align_ref.is_some()
            || (self.kind == ToolKind::Mirror && !self.move_elems.is_empty())
            || self.mirror_set.is_some()
    }

    /// A transform, Mirror or Align result waits as a ghost for a click, Enter or FE (ADR 0017 amendments).
    pub fn awaiting_confirm(&self) -> bool {
        self.mirror_set.is_some() || self.align_target.is_some() || self.transform_set.is_some()
    }

    /// Esc on a waiting result: drop it, back one pick; `false` if none waited.
    pub fn cancel_pending(&mut self) -> bool {
        if self.transform_set.take().is_some() {
            return true;
        }
        if self.mirror_set.take().is_some() {
            self.pivot = None;
            return true;
        }
        self.align_target.take().is_some()
    }

    /// The preview is drawn as a ghost beside the unchanged original (transform tools).
    pub fn ghosts_preview(&self) -> bool {
        matches!(
            self.kind,
            ToolKind::Move
                | ToolKind::Rotate
                | ToolKind::Scale
                | ToolKind::Mirror
                | ToolKind::Align
        )
    }

    /// Align / Mirror references to highlight: picked (`true`) and hovered (`false`).
    pub fn marks(&self, ctx: &ToolCtx) -> Vec<(RefMark, bool)> {
        let mut v = Vec::new();
        match self.kind {
            ToolKind::Align => {
                if let Some(m) = self.align_mark {
                    v.push((m, true));
                }
                if let Some((_, _, m)) = self.align_target {
                    v.push((m, true));
                } else if let Some(m) = ctx
                    .snap
                    .and_then(|s| align_pick_at(ctx.doc, &s, self.align_ref.is_some()))
                    .map(|(_, m)| m)
                {
                    v.push((m, false));
                }
            }
            k if k.is_curve() || k == ToolKind::Select => {
                for (pts, picked) in self.curve_marks(ctx) {
                    for w in pts.windows(2) {
                        v.push((RefMark::Edge(w[0], w[1]), picked));
                    }
                }
            }
            ToolKind::ChamferEdges | ToolKind::FilletEdges => {
                v.extend(edges::marks(ctx, self.edge_pick.as_ref()))
            }
            ToolKind::ThickenFaces => v.extend(edges::face_marks(ctx, self.face_pick.as_ref())),
            ToolKind::FollowMe => match self.follow_face {
                None => v.extend(edges::face_marks(ctx, None)),
                Some((e, f)) => {
                    v.push((RefMark::Face(e, f), true));
                    v.extend(edges::marks(ctx, self.edge_pick.as_ref()));
                }
            },
            ToolKind::Mirror => {
                if let Some((a, b, _)) = self.mirror_set {
                    v.push((RefMark::Edge(a, b), true));
                } else if self.pivot.is_none() && !self.opts.mirror_draw {
                    if let Some(s) = ctx.snap.filter(|s| s.kind == SnapKind::OnEdge) {
                        if let Some((a, b)) =
                            edge_at(ctx.doc, &s).filter(|(a, b)| plan_len(*a, *b) >= 1.0)
                        {
                            v.push((RefMark::Edge(a, b), false));
                        }
                    }
                }
            }
            _ => {}
        }
        v
    }

    /// Align's motion (target point → where it lands, mm), drawn as an arrow.
    pub fn align_arrow(&self, ctx: &ToolCtx) -> Option<(Point3, Point3)> {
        if self.kind != ToolKind::Align {
            return None;
        }
        let Some(AnyCommand::AlignElements(a)) = self.preview(ctx) else {
            return None;
        };
        let v = a.vector().ok()?;
        let p = a.target_reference.point;
        (v.length() > ferro_core::math::tol::VERTEX_TOL).then_some((p, p + v))
    }

    /// Drop the picks in progress (keeps the last push distance and the options).
    pub fn cancel(&mut self) {
        let (last, new_start, view) = (self.last_push, self.new_start, self.view);
        let (ctrl_down, ctrl_toggled) = (self.ctrl_down, self.ctrl_toggled);
        let opts = self.opts.clone();
        let (index, fields) = (self.run.index, self.run.fields.clone());
        let (variant, segments, sides) = (self.variant, self.segments, self.sides);
        *self = ToolState::new(self.kind);
        self.last_push = last;
        self.new_start = new_start;
        self.view = view;
        self.ctrl_down = ctrl_down;
        self.ctrl_toggled = ctrl_toggled;
        self.opts = opts;
        self.run.index = index;
        self.run.fields = fields;
        self.variant = variant;
        self.segments = segments;
        self.sides = sides;
    }

    /// Rotate about `centre` (the selection's centre, Options Bar *Centre
    /// at selection*): the centre click is skipped.
    pub fn preset_pivot(&mut self, elements: Vec<ElementId>, centre: Point3) {
        if !elements.is_empty() {
            self.move_elems = elements;
            self.pivot = Some(centre);
        }
    }

    pub fn backspace(&mut self) {
        if self.kind.has_methods() {
            self.method_backspace();
        } else if self.kind.is_chain() {
            self.poly.pop();
            if self.poly.is_empty() {
                self.plane = None;
            }
        }
    }

    /// Anchor for axis inference.
    pub fn anchor(&self) -> Option<Point3> {
        if self.kind.has_methods() {
            return self.run.picks.last().map(|p| p.point);
        }
        match self.kind {
            ToolKind::Polygon if self.regular().is_some() => self.circle_center,
            ToolKind::Rectangle if self.rotated() => self.poly.last().copied(),
            ToolKind::Freehand => None,
            k if k.is_chain() => self.poly.last().copied(),
            ToolKind::Move => self.move_base,
            ToolKind::Rotate | ToolKind::Scale | ToolKind::Protractor | ToolKind::Axes => {
                self.reference.or(self.pivot)
            }
            ToolKind::Mirror => self.pivot,
            _ => None,
        }
    }

    pub fn polygon_first(&self) -> Option<Point3> {
        if self.kind.has_methods() {
            return self.run.picks.first().map(|p| p.point);
        }
        self.poly.first().copied()
    }

    /// Elements being moved (excluded from snapping).
    pub fn moving(&self) -> &[ElementId] {
        if self.move_base.is_some() {
            &self.move_elems
        } else {
            &[]
        }
    }

    /// Start a Move-copy of `elements` from `base` (paste).
    pub fn start_paste(&mut self, elements: Vec<ElementId>, base: Point3) {
        let opts = self.opts.clone();
        *self = ToolState::new(ToolKind::Move);
        self.opts = opts;
        self.move_elems = elements;
        self.move_base = Some(base);
        self.paste = true;
    }

    /// A Copy or Paste is running: Move's state, placing a copy.
    pub fn is_paste(&self) -> bool {
        self.paste
    }

    /// Face to highlight under the cursor.
    pub fn hover_face(&self, ctx: &ToolCtx) -> Option<(ElementId, FaceId)> {
        if let Some(d) = &self.drag {
            return Some((d.element, d.face));
        }
        if let Some(o) = &self.offset {
            return Some((o.element, o.face));
        }
        let s = ctx.snap?;
        let (e, f) = (s.element?, s.face?);
        match self.kind {
            ToolKind::PushPull => {
                ctx.doc.get(e)?.geometry()?;
                Some((e, f))
            }
            ToolKind::Offset => is_form(ctx.doc, e).then_some((e, f)),
            ToolKind::Line
            | ToolKind::Rectangle
            | ToolKind::Circle
            | ToolKind::Arc
            | ToolKind::Polygon
            | ToolKind::Freehand
                if !self.is_active() && s.kind == SnapKind::OnFace =>
            {
                is_form(ctx.doc, e).then_some((e, f))
            }
            _ => None,
        }
    }

    /// A click of the Axes tool: *Align to face* sets the frame at once;
    /// otherwise origin, red, then green.
    fn axes_click(&mut self, ctx: &ToolCtx, s: &SnapResult) -> ToolEvent {
        if self.variant == 1 {
            return match axes::align_to_face(s, ctx.frame.as_ref()) {
                Some(f) => ToolEvent::Axes(f),
                None => ToolEvent::Message("Click a face to align the axes to it".into()),
            };
        }
        match (self.pivot, self.reference) {
            (None, _) => self.pivot = Some(s.point),
            (Some(o), None) if s.point.distance_to(o) >= 1.0 => self.reference = Some(s.point),
            (Some(o), Some(r)) => {
                return match axes::from_picks(o, r, s.point) {
                    Some(f) => {
                        self.pivot = None;
                        self.reference = None;
                        ToolEvent::Axes(f)
                    }
                    None => ToolEvent::Message("The green point is on the red axis".into()),
                };
            }
            _ => {}
        }
        ToolEvent::None
    }

    /// The draw plane the first click would pick, its u along the frame's
    /// red where the frame's red lies in it.
    fn pick_plane(&self, ctx: &ToolCtx, s: &SnapResult) -> DrawPlane {
        let plane = match self.shift_face {
            // Off the frozen face, a shape is drawn on its plane, not on it.
            Some(mut f) => {
                if f.face != s.element.zip(s.face) {
                    f.face = None;
                }
                f
            }
            None => self.pick_plane_raw(ctx, s),
        };
        plane.aligned(ctx.frame.as_ref())
    }

    /// Whether Shift held on a face freezes its plane for this tool (rule
    /// 2); Line and the modify tools keep Shift as the inference lock.
    fn shift_freezes_face(&self) -> bool {
        self.method().is_some()
            || matches!(
                self.kind,
                ToolKind::Rectangle
                    | ToolKind::Circle
                    | ToolKind::Arc
                    | ToolKind::Polygon
                    | ToolKind::Freehand
                    | ToolKind::Protractor
            )
    }

    /// Shift held (or not) this frame, with the snap under the cursor and
    /// whether its element is a Form: pressed on a face before the first
    /// pick, it freezes that face's plane until released (ADR 0012 §3
    /// rule 2).
    pub fn hold_shift(&mut self, held: bool, snap: Option<SnapResult>, on_form: bool) {
        if !held || !self.shift_freezes_face() {
            self.shift_face = None;
            return;
        }
        // After the first pick Shift is the inference lock (the plane is
        // chosen by then).
        if self.shift_face.is_some() || self.anchor().is_some() {
            return;
        }
        let Some((s, face, n)) = snap.and_then(|s| Some((s, s.face?, s.normal?))) else {
            return;
        };
        let host = s
            .element
            .filter(|_| on_form && !self.kind.is_bim())
            .map(|e| (e, face));
        self.shift_face = Some(DrawPlane::on_face(s.point, n, host));
    }

    /// A first pick on `plane`: the snap projected onto it, or where the
    /// cursor ray meets a Shift-frozen face plane when the snap is not a
    /// point (rule 2: the cursor has left the face).
    fn first_on(&self, ctx: &ToolCtx, plane: &DrawPlane, s: &SnapResult) -> Point3 {
        match self.shift_face {
            Some(_) => on_plane(ctx, plane).unwrap_or_else(|| plane.project(s.point)),
            None => plane.project(s.point),
        }
    }

    /// The face plane frozen by Shift, if any.
    pub fn shift_face(&self) -> Option<&DrawPlane> {
        self.shift_face.as_ref()
    }

    fn pick_plane_raw(&self, ctx: &ToolCtx, s: &SnapResult) -> DrawPlane {
        let level = ctx.level;
        if let (Some(e), Some(f), Some(n)) = (s.element, s.face, s.normal) {
            if is_form(ctx.doc, e) && !self.kind.is_bim() {
                return DrawPlane::on_face(s.point, n, Some((e, f)));
            }
            if n.as_vec().z.abs() > 0.999 && !self.kind.is_bim() {
                return DrawPlane::horizontal(s.point.z, None);
            }
        }
        match s.kind {
            SnapKind::Ground => {
                DrawPlane::horizontal(level.map(|l| l.1).unwrap_or(s.point.z), level.map(|l| l.0))
            }
            _ if self.kind.is_bim() => {
                DrawPlane::horizontal(level.map(|l| l.1).unwrap_or(0.0), level.map(|l| l.0))
            }
            _ => {
                let lvl = level.filter(|l| (l.1 - s.point.z).abs() < 1e-6);
                DrawPlane::horizontal(s.point.z, lvl.map(|l| l.0))
            }
        }
    }

    fn rect_points(&self, plane: &DrawPlane, first: Point3, p: Point3) -> Option<[Point3; 4]> {
        let (a0, b0) = plane.local(first);
        let (a1, b1) = plane.local(p);
        if (a1 - a0).abs() < 1.0 || (b1 - b0).abs() < 1.0 {
            return None;
        }
        let mut pts = [
            plane.at(a0, b0),
            plane.at(a1, b0),
            plane.at(a1, b1),
            plane.at(a0, b1),
        ];
        if (a1 - a0) * (b1 - b0) < 0.0 {
            pts.reverse();
        }
        Some(pts)
    }

    /// The command that draws closed `pts` on `plane`.
    fn shape_cmd(&self, plane: &DrawPlane, pts: Vec<Point3>) -> AnyCommand {
        match plane.face {
            Some((element, face)) => ImprintFace {
                element,
                face,
                points: pts,
                closed: true,
                curves: None,
                segments: None,
            }
            .into(),
            None => CreatePolygon {
                points: pts,
                level: plane.level,
                name: None,
                relative_to_level: false,
            }
            .into(),
        }
    }

    /// Thicken Faces' dragged distance along the last picked face's normal, mm; `None` under 1 mm.
    fn thicken_distance(&self, ctx: &ToolCtx) -> Option<f64> {
        let (start, normal) = self.face_ref?;
        distance_along(start, normal, ctx.snap, &ctx.ray)
            .map(f64::round)
            .filter(|d| d.abs() >= 1.0)
    }

    /// Follow Me's path: the picked edges, else the model curve under the cursor.
    fn follow_path(&self, ctx: &ToolCtx) -> Option<FollowPath> {
        let (element, _) = self.follow_face?;
        match &self.edge_pick {
            Some((e, edges)) if *e == element => Some(FollowPath::Edges {
                edges: edges.clone(),
            }),
            _ => ctx
                .snap
                .and_then(|s| s.element)
                .filter(|c| edges::is_model_curve(ctx, *c))
                .map(|curve| FollowPath::Curve { curve }),
        }
    }

    /// Follow Me's click: the profile face first, then a model curve (sweeps
    /// at once) or path edges of the same Form (a face adds its edges).
    fn follow_click(&mut self, ctx: &ToolCtx, s: &SnapResult) -> ToolEvent {
        let Some(e) = s.element else {
            return ToolEvent::None;
        };
        let Some((element, face)) = self.follow_face else {
            return match s
                .face
                .filter(|f| is_form(ctx.doc, e) && edges::is_flat(ctx, e, *f))
            {
                Some(f) => {
                    self.follow_face = Some((e, f));
                    self.edge_pick = None;
                    ToolEvent::None
                }
                None if is_form(ctx.doc, e) => {
                    ToolEvent::Message("Follow Me sweeps a flat face; pick a flat one".into())
                }
                None => ToolEvent::None,
            };
        };
        if edges::is_model_curve(ctx, e) {
            self.follow_face = None;
            self.edge_pick = None;
            return ToolEvent::Commit(edges::follow_me(
                element,
                face,
                FollowPath::Curve { curve: e },
            ));
        }
        if e != element {
            return ToolEvent::Message(
                "The path is edges of the same Form or a model curve".into(),
            );
        }
        let picks = match pick_sub(ctx.doc, e, s) {
            Some(p @ SubPick::Edge(_)) => edges::expanded(ctx, e, &[p]),
            _ => Vec::new(),
        };
        edges::toggle(&mut self.edge_pick, e, &picks);
        ToolEvent::None
    }

    /// Follow Me with the picked path edges; `None` event if there are none.
    fn follow_commit(&mut self) -> ToolEvent {
        let (Some((element, face)), Some((e, edges))) = (self.follow_face, self.edge_pick.clone())
        else {
            return ToolEvent::None;
        };
        if e != element {
            return ToolEvent::None;
        }
        self.follow_face = None;
        self.edge_pick = None;
        ToolEvent::Commit(edges::follow_me(element, face, FollowPath::Edges { edges }))
    }

    /// Thicken Faces' click after the pick: commit the dragged distance (nothing under 1 mm).
    fn thicken_commit(&mut self, ctx: &ToolCtx) -> ToolEvent {
        let Some(d) = self.thicken_distance(ctx) else {
            return ToolEvent::None;
        };
        let Some((element, faces)) = self.face_pick.take() else {
            return ToolEvent::None;
        };
        self.face_ref = None;
        ToolEvent::Commit(edges::thicken(element, faces, d))
    }

    fn pp_distance(&self, ctx: &ToolCtx) -> Option<f64> {
        let d = self.drag.as_ref()?;
        distance_along(d.start, d.normal, ctx.snap, &ctx.ray)
    }

    /// Section being placed: the clicked face's plane moved to the cursor
    /// along its normal (the outside of the face is cut away).
    pub fn section_preview(&self, ctx: &ToolCtx) -> Option<SectionPlane> {
        let s = self.section?;
        let t = line_param(s.point, s.normal, &ctx.ray)?;
        Some(SectionPlane {
            point: s.point + s.normal.as_vec() * t,
            normal: s.normal,
        })
    }

    fn move_target(&self, ctx: &ToolCtx) -> Option<Point3> {
        ctx.snap.map(|s| s.point)
    }

    fn move_cmd(&self, ctx: &ToolCtx, v: Vec3) -> AnyCommand {
        let v = if self.opts.constrain {
            constrained(v)
        } else {
            v
        };
        if let Some((element, parts)) = &self.geom {
            let (vertices, edges, faces) = Self::geom_parts(parts);
            return MoveGeometry {
                element: *element,
                vertices,
                edges,
                faces,
                vector: v,
            }
            .into();
        }
        if ctx.copy || self.paste || self.opts.copy {
            CopyElements {
                elements: self.move_elems.clone(),
                vector: v,
                count: 1,
            }
            .into()
        } else {
            MoveElements {
                elements: self.move_elems.clone(),
                vector: v,
            }
            .into()
        }
    }

    /// The picked faces / edges / corners of an editing pick, sorted by kind.
    fn geom_parts(parts: &[SubPick]) -> (Vec<VertexId>, Vec<EdgeId>, Vec<FaceId>) {
        let (mut v, mut e, mut f) = (vec![], vec![], vec![]);
        for p in parts {
            match p {
                SubPick::Vertex(x) => v.push(*x),
                SubPick::Edge(x) => e.push(*x),
                SubPick::Face(x) => f.push(*x),
            }
        }
        (v, e, f)
    }

    /// Rotate by `angle` (radians, counter-clockwise about +Z) about `c`:
    /// the picked sub-elements in editing, else the elements.
    fn rotate_cmd(&self, c: Point3, angle: f64) -> AnyCommand {
        if let Some((element, parts)) = &self.geom {
            let (vertices, edges, faces) = Self::geom_parts(parts);
            return RotateGeometry {
                element: *element,
                vertices,
                edges,
                faces,
                center: c,
                axis: None,
                angle: Angle::from_rad(angle),
            }
            .into();
        }
        RotateElements {
            elements: self.move_elems.clone(),
            center: c,
            angle: Angle::from_rad(angle),
        }
        .into()
    }

    /// Scale by `f` about `c`: the picked sub-elements in editing, else the elements.
    fn scale_cmd(&self, c: Point3, f: f64) -> AnyCommand {
        if let Some((element, parts)) = &self.geom {
            let (vertices, edges, faces) = Self::geom_parts(parts);
            return ScaleGeometry {
                element: *element,
                vertices,
                edges,
                faces,
                center: c,
                factor: Some(f),
                factors: None,
            }
            .into();
        }
        ScaleElements {
            elements: self.move_elems.clone(),
            center: c,
            factor: Some(f),
            factors: None,
        }
        .into()
    }

    /// Horizontal angle from the pivot to the reference and to the cursor.
    fn rotate_angle(&self, ctx: &ToolCtx) -> Option<f64> {
        let (c, r) = (self.pivot?, self.reference?);
        let p = ctx.snap.map(|s| s.point)?;
        let a0 = (r.y - c.y).atan2(r.x - c.x);
        let a1 = (p.y - c.y).atan2(p.x - c.x);
        let mut a = a1 - a0;
        while a > std::f64::consts::PI {
            a -= std::f64::consts::TAU;
        }
        while a < -std::f64::consts::PI {
            a += std::f64::consts::TAU;
        }
        // Snap to 15° steps within 1.5° (SketchUp protractor feel).
        let step = 15f64.to_radians();
        let snapped = (a / step).round() * step;
        Some(if (a - snapped).abs() < 1.5f64.to_radians() {
            snapped
        } else {
            a
        })
    }

    fn scale_factor(&self, ctx: &ToolCtx) -> Option<f64> {
        let (c, r) = (self.pivot?, self.reference?);
        let p = ctx.snap.map(|s| s.point)?;
        let d0 = (r - c).length();
        (d0 > 1e-6).then(|| ((p - c).length() / d0).max(0.01))
    }

    fn targets(&self, ctx: &ToolCtx, s: &SnapResult, forms_only: bool) -> Vec<ElementId> {
        let mut v: Vec<ElementId> = if ctx.selection.is_empty() {
            s.element.into_iter().collect()
        } else {
            ctx.selection.iter().copied().collect()
        };
        v.sort();
        v.retain(|e| {
            ctx.doc
                .get(*e)
                .is_some_and(|x| x.geometry().is_some() && (!forms_only || x.as_form().is_some()))
        });
        v
    }

    /// Command to preview this frame, if any.
    pub fn preview(&self, ctx: &ToolCtx) -> Option<AnyCommand> {
        if let Some(c) = &self.transform_set {
            return Some(self.copy_if_held(ctx, c.clone()));
        }
        if self.kind.has_methods() {
            let first = |r: Result<Option<Vec<AnyCommand>>, String>| {
                r.ok()
                    .flatten()
                    .and_then(|mut v| (!v.is_empty()).then(|| v.remove(0)))
            };
            // The cursor may make the run refuse (a typed length past it
            // turns back); the picks so far are still shown.
            return match self.method_preview(ctx) {
                Err(_) => first(self.picks_preview(ctx)),
                r => first(r),
            };
        }
        match self.kind {
            ToolKind::Rectangle if self.rotated() => {
                let plane = self.plane?;
                let [a, b] = <[Point3; 2]>::try_from(self.poly.as_slice()).ok()?;
                let c = on_plane(ctx, &plane)?;
                let pts = shapes::rotated_rectangle(&plane, a, b, c)?;
                Some(self.shape_cmd(&plane, pts.to_vec()))
            }
            ToolKind::Polygon if self.regular().is_some() => {
                let (c, plane) = (self.circle_center?, self.plane?);
                let p = on_plane(ctx, &plane)?;
                let pts = shapes::regular_polygon(&plane, c, p, self.sides, self.regular()?)?;
                Some(self.shape_cmd(&plane, pts))
            }
            ToolKind::Rectangle => {
                let (first, plane) = (self.rect_first?, self.plane?);
                let p = on_plane(ctx, &plane)?;
                let pts = self.rect_points(&plane, first, p)?;
                Some(
                    if plane.face.is_none() && plane.is_horizontal() && plane.is_model_aligned() {
                        self.rect_cmd(&plane, first, p)
                    } else {
                        self.shape_cmd(&plane, pts.to_vec())
                    },
                )
            }
            ToolKind::Circle => {
                let (c, plane) = (self.circle_center?, self.plane?);
                let p = on_plane(ctx, &plane)?;
                let r = p.distance_to(c);
                (r >= 1.0).then(|| self.circle_cmd(&plane, c, r))
            }
            ToolKind::Arc => {
                let plane = self.arc_plane(ctx)?;
                let m = on_plane(ctx, &plane)?;
                self.arc_cmd(&plane, m)
            }
            ToolKind::Polygon | ToolKind::Line | ToolKind::Freehand => None,
            ToolKind::PushPull => {
                let d = self.drag.as_ref()?;
                let dist = self.pp_distance(ctx)?;
                (dist.abs() >= 1.0).then(|| {
                    PushPullFace {
                        element: d.element,
                        face: d.face,
                        distance: Length::from_mm(dist),
                        new_start_face: self.new_start,
                    }
                    .into()
                })
            }
            ToolKind::ThickenFaces => {
                let (element, faces) = self.face_pick.clone()?;
                let d = self.thicken_distance(ctx)?;
                Some(edges::thicken(element, faces, d))
            }
            ToolKind::FollowMe => {
                let (element, face) = self.follow_face?;
                let path = self.follow_path(ctx)?;
                Some(edges::follow_me(element, face, path))
            }
            ToolKind::Offset => {
                let o = self.offset.as_ref()?;
                let p = on_plane(ctx, &o.plane)?;
                let d = distance_to_boundary(&o.plane, p, &o.boundary);
                (d >= 1.0).then(|| {
                    OffsetFace {
                        element: o.element,
                        face: o.face,
                        distance: Length::from_mm(d.round()),
                    }
                    .into()
                })
            }
            ToolKind::Move => {
                let base = self.move_base?;
                let t = self.move_target(ctx)?;
                let v = t - base;
                (v.length() >= 1.0).then(|| self.move_cmd(ctx, v))
            }
            ToolKind::Rotate => {
                let a = self.rotate_angle(ctx)?;
                let c = self.pivot?;
                (a.abs() > 1e-4).then(|| self.rotate_cmd(c, a))
            }
            ToolKind::Mirror => {
                if let Some((a, b, copy)) = self.mirror_set {
                    let mut c = self.mirror_cmd(ctx, a, b);
                    if let AnyCommand::MirrorElements(m) = &mut c {
                        m.copy = copy || ctx.copy;
                    }
                    return Some(c);
                }
                let (a, b) = self.mirror_axis(ctx)?;
                Some(self.mirror_cmd(ctx, a, b))
            }
            ToolKind::Align => {
                if self.align_target.is_some() {
                    return self.align_pending_cmd(ctx);
                }
                let s = ctx.snap?;
                self.align_cmd(ctx, &s)
            }
            ToolKind::Scale => {
                let f = self.scale_factor(ctx)?;
                let c = self.pivot?;
                ((f - 1.0).abs() > 1e-4).then(|| self.scale_cmd(c, f))
            }
            _ => None,
        }
    }

    fn rect_cmd(&self, plane: &DrawPlane, first: Point3, p: Point3) -> AnyCommand {
        let (w, d) = (p.x - first.x, p.y - first.y);
        let level_z = plane.level.map(|_| plane.origin.z).unwrap_or(0.0);
        let origin = if plane.level.is_some() {
            Point3::new(first.x, first.y, first.z - level_z)
        } else {
            first
        };
        CreateRectangle {
            origin,
            width: Length::from_mm(w),
            depth: Length::from_mm(d),
            level: plane.level,
            name: None,
        }
        .into()
    }

    /// The arc's plane. An arc started on a Form edge lies on the face that
    /// holds its ends and the bulge point (decided while setting the bulge).
    fn arc_plane(&self, ctx: &ToolCtx) -> Option<DrawPlane> {
        match (self.pending_face_of, self.arc.as_slice(), ctx.snap) {
            (Some(e), [a, b], Some(s)) => {
                Some(match face_containing(ctx.doc, e, &[*a, *b, s.point]) {
                    Some((f, n)) => DrawPlane::on_face(*a, n, Some((e, f))),
                    None => self.plane?,
                })
            }
            _ => self.plane,
        }
    }

    /// The arc through the bulge point `m`: on a face it splits it (its ends
    /// should be on the face's edges); elsewhere arc + chord make a face.
    fn arc_cmd(&self, plane: &DrawPlane, m: Point3) -> Option<AnyCommand> {
        let [a, b] = <[Point3; 2]>::try_from(self.arc.as_slice()).ok()?;
        let n = plane.n.as_vec();
        // The picks are start, end (2-Point); start, a point on the arc
        // (3-Point); centre, start (Pie). `m` is the cursor.
        let (chain, closed) = match self.variant {
            1 => (arcs::chain(arcs::three_point(a, b, m)?)?, false),
            2 => (arcs::pie(n, a, b, m)?, true),
            _ => (arcs::chain(arcs::two_point(n, a, b, m)?)?, false),
        };
        Some(match plane.face {
            // On a face the arc stays one curve edge (ADR 0030 §5).
            Some((element, face)) => ImprintFace {
                element,
                face,
                points: vec![],
                closed,
                curves: Some(chain),
                segments: None,
            }
            .into(),
            None => {
                let mut pts = chain.tessellate();
                if pts.len() > 2
                    && pts
                        .first()
                        .zip(pts.last())
                        .is_some_and(|(f, l)| f.distance_to(*l) < 1e-6)
                {
                    pts.pop();
                }
                self.shape_cmd(plane, pts)
            }
        })
    }

    fn circle_cmd(&self, plane: &DrawPlane, c: Point3, r: f64) -> AnyCommand {
        let (element, face) = match plane.face {
            Some((e, f)) => (Some(e), Some(f)),
            None => (None, None),
        };
        CreateCircle {
            center: c,
            radius: Length::from_mm(r.round().max(1.0)),
            normal: Some(plane.n.as_vec()),
            segments: self.segments,
            element,
            face,
            level: plane.level,
            name: None,
        }
        .into()
    }

    /// Live measurement shown in the value box.
    pub fn measurement(&self, ctx: &ToolCtx) -> String {
        let units = &ctx.doc.project().settings.units;
        let m = |x: f64| crate::units::length(units, x);
        if self.kind.has_methods() {
            return self.method_measurement(ctx).map(m).unwrap_or_default();
        }
        match self.kind {
            ToolKind::Rectangle if self.rotated() => (|| {
                let l = *self.poly.last()?;
                let p = on_plane(ctx, &self.plane?)?;
                if self.poly.len() == 2 {
                    let a = self.poly[0];
                    let eu = (l - a).normalize()?.as_vec();
                    let w = p - l;
                    return Some(m((w - eu * w.dot(eu)).length()));
                }
                Some(m(p.distance_to(l)))
            })()
            .unwrap_or_default(),
            ToolKind::Polygon if self.regular().is_some() => (|| {
                let p = on_plane(ctx, &self.plane?)?;
                Some(m(p.distance_to(self.circle_center?)))
            })()
            .unwrap_or_default(),
            ToolKind::Rectangle => (|| {
                let (f, plane) = (self.rect_first?, self.plane?);
                let p = on_plane(ctx, &plane)?;
                let (a0, b0) = plane.local(f);
                let (a1, b1) = plane.local(p);
                Some(crate::units::lengths(
                    units,
                    &[(a1 - a0).abs(), (b1 - b0).abs()],
                ))
            })()
            .unwrap_or_default(),
            ToolKind::Tape => (|| {
                let a = self.tape?;
                Some(m(ctx.snap?.point.distance_to(a)))
            })()
            .unwrap_or_default(),
            ToolKind::Section => (|| {
                let s = self.section?;
                Some(m(-line_param(s.point, s.normal, &ctx.ray)?))
            })()
            .unwrap_or_default(),
            ToolKind::Circle => (|| {
                let p = on_plane(ctx, &self.plane?)?;
                Some(m(p.distance_to(self.circle_center?)))
            })()
            .unwrap_or_default(),
            k if k.is_chain() => (|| {
                let l = *self.poly.last()?;
                let p = on_plane(ctx, &self.plane?)?;
                Some(m(p.distance_to(l)))
            })()
            .unwrap_or_default(),
            ToolKind::PushPull => self.pp_distance(ctx).map(m).unwrap_or_default(),
            ToolKind::Offset => (|| {
                let o = self.offset.as_ref()?;
                let p = on_plane(ctx, &o.plane)?;
                Some(m(distance_to_boundary(&o.plane, p, &o.boundary)))
            })()
            .unwrap_or_default(),
            ToolKind::Move => self
                .move_base
                .and_then(|b| self.move_target(ctx).map(|t| m(t.distance_to(b))))
                .unwrap_or_default(),
            ToolKind::Protractor => (|| {
                let (c, r, plane) = (self.pivot?, self.reference?, self.plane?);
                let a = shapes::protractor_angle(plane.n.as_vec(), c, r, on_plane(ctx, &plane)?)?;
                Some(crate::units::angle(units, a))
            })()
            .unwrap_or_default(),
            ToolKind::Rotate => self
                .rotate_angle(ctx)
                .map(|a| crate::units::angle(units, a))
                .unwrap_or_default(),
            ToolKind::Scale => self
                .scale_factor(ctx)
                .map(|f| format!("{f:.3}"))
                .unwrap_or_default(),
            ToolKind::Mirror => self
                .mirror_axis(ctx)
                .map(|(a, b)| crate::units::angle(units, (b.y - a.y).atan2(b.x - a.x)))
                .unwrap_or_default(),
            ToolKind::Align if self.align_ref.is_some() => m(self.align_offset),
            _ => String::new(),
        }
    }

    pub fn value_label(&self) -> &'static str {
        match self.kind {
            ToolKind::Rectangle if self.rotated() => "Length",
            ToolKind::Rectangle => "Dimensions",
            ToolKind::Circle | ToolKind::FilletEdges => "Radius",
            ToolKind::Polygon if self.regular().is_some() => "Radius",
            ToolKind::Tape => "Length",
            ToolKind::Section => "Depth",
            k if curves::value_label(k).is_some() => curves::value_label(k).unwrap_or("Value"),
            k if k.is_chain() => "Length",
            ToolKind::PushPull
            | ToolKind::Move
            | ToolKind::Offset
            | ToolKind::ChamferEdges
            | ToolKind::ThickenFaces => "Distance",
            ToolKind::Rotate | ToolKind::Protractor => "Angle",
            ToolKind::Scale => "Scale",
            ToolKind::Mirror => "Angle",
            ToolKind::Align => "Offset",
            _ => "Value",
        }
    }

    pub fn hint(&self) -> &'static str {
        if let Some(m) = self.method() {
            return m.prompt_at(self.run.picks.len());
        }
        match self.kind {
            ToolKind::Select => "Click to select · drag right for a window, left for a crossing · Shift adds / removes · double-click edits · type to find a command",
            ToolKind::Line if self.poly.is_empty() => "Click the start point. Start on a face to split it.",
            ToolKind::Line => "Click the next point or type a length. Ending on the face's edge splits it; click the first point to close.",
            ToolKind::Rectangle if self.rotated() && self.poly.is_empty() => "Click the first corner (on a face to draw on it).",
            ToolKind::Rectangle if self.rotated() && self.poly.len() == 1 => "Click the end of the first edge (any direction), or type its length.",
            ToolKind::Rectangle if self.rotated() => "Click to set the depth, or type it and press Enter.",
            ToolKind::Rectangle if self.rect_first.is_none() => "Click the first corner (on a face to draw on it).",
            ToolKind::Rectangle => "Click the opposite corner, or type width,depth (e.g. 4000,3000 or 4m,3m) and press Enter.",
            ToolKind::Circle if self.circle_center.is_none() => "Click the centre (on a face to draw on it).",
            ToolKind::Circle => "Click to set the radius, or type it and press Enter. Type 24s for 24 segments.",
            ToolKind::Polygon if self.regular().is_some() && self.circle_center.is_none() => "Click the centre (on a face to draw on it). Type 8s for 8 sides.",
            ToolKind::Polygon if self.regular().is_some() => "Click to set the radius and the first corner, or type the radius. Type 8s for 8 sides.",
            ToolKind::Freehand if self.poly.is_empty() => "Click the start (on a face to draw on it), then move to draw.",
            ToolKind::Freehand => "Move to draw; click to end. End on the start to close, on the face's edge to split it.",
            ToolKind::Polygon if self.poly.is_empty() => "Click the first point.",
            ToolKind::Polygon => "Click the next point. Click the first point or press Enter to close. Backspace removes the last point.",
            ToolKind::PushPull if self.drag.is_none() => "Click a face to push or pull it. Double-click repeats the last distance.",
            ToolKind::PushPull => "Move to set the distance, click to finish, or type a distance and press Enter.",
            ToolKind::Offset if self.offset.is_none() => "Click a face to offset its outline.",
            ToolKind::Offset => "Move inwards to set the distance, click, or type it and press Enter.",
            ToolKind::Move | ToolKind::Rotate | ToolKind::Scale if self.transform_set.is_some() => "Check the ghost: click, Enter or FE to confirm, Esc to go back a step.",
            ToolKind::Move if self.move_base.is_none() => "Click a base point (on the element to move, or with elements selected). Hold Ctrl to copy.",
            ToolKind::Move => "Click the destination, or type a distance. After a copy, type 5x or /5 for an array.",
            ToolKind::Rotate if self.pivot.is_none() => "Click the centre of rotation (selected elements, or the one under the cursor).",
            ToolKind::Rotate if self.reference.is_none() => "Click a reference direction.",
            ToolKind::Rotate => "Click to set the angle (snaps every 15°), or type degrees and press Enter.",
            ToolKind::Scale if self.pivot.is_none() => "Click the fixed point to scale about (selected Forms, or the one under the cursor).",
            ToolKind::Scale if self.reference.is_none() => "Click a reference point.",
            ToolKind::Scale => "Move to scale, click, or type a factor (e.g. 2 or 0.5) and press Enter.",
            ToolKind::Mirror if self.mirror_set.is_some() => "Check the mirrored ghost: click, Enter or FE to confirm, Esc to pick the axis again.",
            ToolKind::Mirror if self.move_elems.is_empty() => "Select elements first, or click the element to mirror. Hold Ctrl to keep the original (copy).",
            ToolKind::Mirror if self.pivot.is_none() && self.opts.mirror_draw => "Click the first point of the axis (Ctrl copies).",
            ToolKind::Mirror if self.pivot.is_none() => "Click an edge to mirror about it, or click the first point of the axis (Ctrl copies).",
            ToolKind::Mirror => "Click the second point of the axis, or type its angle (e.g. 45) and press Enter. Ctrl copies.",
            ToolKind::Align if self.align_ref.is_none() => "Click the reference: an edge or a face that stays.",
            ToolKind::Align if self.align_target.is_some() => "Check the aligned ghost: click, Enter or FE to confirm, Esc to pick the target again. Type an offset to change the gap.",
            ToolKind::Align if self.opts.multiple => "Click the edge or face of each element to align; the reference stays. Type an offset and press Enter first to keep a gap.",
            ToolKind::Align => "Click the edge or face of the element to align (Ctrl keeps the reference). Type an offset and press Enter first to keep a gap.",
            ToolKind::Eraser => "Click an element to delete it.",
            ToolKind::Arc if self.variant == 2 && self.arc.is_empty() => "Click the centre of the pie (on a face to draw on it).",
            ToolKind::Arc if self.variant == 2 && self.arc.len() == 1 => "Click the start of the arc: it sets the radius.",
            ToolKind::Arc if self.variant == 2 => "Click the end of the arc (counter-clockwise from the start).",
            ToolKind::Arc if self.variant == 1 && self.arc.is_empty() => "Click the start of the arc (on a face's edge to split the face).",
            ToolKind::Arc if self.variant == 1 && self.arc.len() == 1 => "Click a point the arc passes through.",
            ToolKind::Arc if self.variant == 1 => "Click the end of the arc.",
            ToolKind::Arc if self.arc.is_empty() => "Click the start of the arc (on a face's edge to round a corner).",
            ToolKind::Arc if self.arc.len() == 1 => "Click the end of the arc.",
            ToolKind::Arc => "Move to set the bulge and click.",
            ToolKind::Section if self.section.is_none() => "Click a face: the section plane starts on it and cuts away what is in front.",
            ToolKind::Section => "Move into the model and click, or type the depth behind the face.",
            ToolKind::Tape if self.tape.is_none() && self.tape_last.is_none() => "Click the first point to measure from (an edge for a guide line, a point for a guide point).",
            ToolKind::Tape if self.tape.is_none() && self.tape_last.is_some() => "Click the first point to measure from, or type a new length for the last measurement to rescale the edited or selected Forms.",
            ToolKind::Tape => "Click the second point: a guide line (measured from an edge) or a guide point is placed there; Ctrl measures only. Or type the distance.",
            ToolKind::Protractor if self.pivot.is_none() => "Click the centre of the angle (on a face to measure in its plane).",
            ToolKind::Protractor if self.reference.is_none() => "Click the reference direction.",
            ToolKind::Protractor => "Click to place a reference line at that angle (snaps every 15°), or type the angle and press Enter.",
            ToolKind::Axes if self.variant == 1 => "Click a face to align the axes to it (on an edge: red along the edge).",
            ToolKind::Axes if self.pivot.is_none() => "Click the origin of the axes.",
            ToolKind::Axes if self.reference.is_none() => "Click a point on the red axis.",
            ToolKind::Axes => "Click a point toward the green axis.",
            ToolKind::Paint => "Click an element to paint it with the current material. Shift: every element with that material. Ctrl / Cmd: sample its material.",
            ToolKind::Subtract if self.solid_target.is_none() => "Click the Form to cut (the target).",
            ToolKind::Subtract => "Click the Form to cut away: it is subtracted and deleted.",
            ToolKind::Unite if self.solid_target.is_none() => "Click the Form to keep (the target).",
            ToolKind::Unite => "Click the Form to add: it is united with the target and deleted.",
            ToolKind::Intersect if self.solid_target.is_none() => "Click the Form to keep (the target).",
            ToolKind::Intersect => "Click the other Form: the target keeps what both share; the other is deleted.",
            ToolKind::Trim if self.solid_target.is_none() => "Click the Form to cut (the target).",
            ToolKind::Trim => "Click the Form to cut with: it is subtracted and kept.",
            ToolKind::Split if self.solid_target.is_none() => "Click the first Form (the overlap takes its category and material).",
            ToolKind::Split => "Click the other Form: each keeps what the other does not cover, and the overlap becomes a new Form.",
            ToolKind::IntersectFaces if self.solid_target.is_none() => "Click the first Form.",
            ToolKind::IntersectFaces => "Click the other Form: the lines where their faces cross are imprinted on both; no volume changes.",
            ToolKind::ChamferEdges if self.edge_pick.is_none() => "Click the edges to chamfer (a face picks all its edges); click one again to drop it.",
            ToolKind::ChamferEdges => "Type the chamfer distance and press Enter, or click more edges.",
            ToolKind::FilletEdges if self.edge_pick.is_none() => "Click the edges to round (a face picks all its edges); click one again to drop it.",
            ToolKind::FilletEdges => "Type the fillet radius and press Enter, or click more edges.",
            ToolKind::ThickenFaces if self.face_pick.is_none() => "Click a face of a Form to thicken; Shift+click adds or drops more faces.",
            ToolKind::ThickenFaces => "Move along the face to set the distance (out or in), click, or type it and press Enter. Shift+click adds or drops a face.",
            ToolKind::FollowMe if self.follow_face.is_none() => "Click the flat face of a Form to sweep.",
            ToolKind::FollowMe if self.edge_pick.is_none() => "Click a model curve to follow, or click the path edges of the same Form (click one again to drop it).",
            ToolKind::FollowMe => "Click more path edges, then press Enter or click empty space to sweep.",
            ToolKind::OuterShell if self.solid_target.is_none() => "Click the Form to keep (the target): its outer skin is kept, inner voids and what is inside them go.",
            ToolKind::OuterShell => "Click another Form to unite into one outer shell (it is deleted), or click the target again or press Enter to clean it alone.",
            ToolKind::CutGeometry if self.solid_target.is_none() => "Click the element to cut (a wall, floor or Form).",
            ToolKind::CutGeometry => "Click the cutter: it stays (a Form becomes a hidden void) and the cut follows it when it moves.",
            ToolKind::JoinGeometry if self.solid_target.is_none() => "Click the element that wins where they overlap (a wall, floor or Form).",
            ToolKind::JoinGeometry => "Click the element to join: it loses the overlap, the first keeps its shape.",
            ToolKind::UnjoinGeometry if self.solid_target.is_none() => "Click the first of two joined elements.",
            ToolKind::UnjoinGeometry => "Click the other element: their join is removed.",
            ToolKind::SwitchJoinOrder if self.solid_target.is_none() => "Click the first of two joined elements.",
            ToolKind::SwitchJoinOrder => "Click the other element: the other one now wins the overlap.",
            _ => "",
        }
    }

    /// The prompt shown at the top of the viewport: what to do next, then
    /// the keys that apply now.
    pub fn prompt(&self) -> String {
        if self.kind == ToolKind::Select {
            return match self.sub_hover {
                Some(n) => format!(
                    "{n} · Tab: next (face, edge, corner) · click picks, Ctrl adds, Shift toggles, Ctrl+Shift removes · double-click: face and edges"
                ),
                None => self.hint().to_string(),
            };
        }
        let mut keys = Vec::new();
        if self.kind.has_methods() {
            // The text prompt already names the editor's keys.
            if self.awaits_text() {
                return self.method_hint();
            }
            if self.can_finish() {
                keys.push("✓ / double-click / Enter: finish");
            }
            if self.is_active() {
                keys.push("Backspace: undo point");
            }
            keys.push("Esc: cancel");
            return format!("{}  ·  {}", self.method_hint(), keys.join("  ·  "));
        }
        if self.kind.is_chain() && self.poly.len() >= 2 {
            keys.push("Enter: finish");
        }
        if self.kind.is_chain() && !self.poly.is_empty() {
            keys.push("Backspace: undo point");
        }
        if self.kind == ToolKind::PushPull {
            keys.push(if self.new_start {
                "Ctrl: new starting face (on)"
            } else {
                "Ctrl: new starting face (off)"
            });
        }
        keys.push("Esc: cancel");
        match self.variant() {
            Some(v) => format!(
                "{} ({}/{}, Tab: next method): {}  ·  {}",
                v.label,
                self.variant + 1,
                self.kind.variants().len(),
                self.hint(),
                keys.join("  ·  ")
            ),
            None => format!("{}  ·  {}", self.hint(), keys.join("  ·  ")),
        }
    }

    /// Ctrl held this frame, and whether a key was pressed with it: a new
    /// press toggles Push/Pull's new starting face; a key pressed while it
    /// is held (a shortcut: Ctrl+Z, Cmd+C) undoes that press's toggle.
    pub fn ctrl(&mut self, down: bool, key: bool) {
        if self.kind == ToolKind::PushPull {
            if down && !self.ctrl_down {
                self.new_start = !self.new_start;
                self.ctrl_toggled = true;
            }
            if down && key && self.ctrl_toggled {
                self.new_start = !self.new_start;
                self.ctrl_toggled = false;
            }
        }
        if !down {
            self.ctrl_toggled = false;
        }
        self.ctrl_down = down;
    }

    /// While a drag is held with a value typed: the command that value
    /// would commit, for the ghost (ADR 0030 §4: the ghost shows it).
    pub fn typed_preview(&self, text: &str, ctx: &ToolCtx) -> Option<AnyCommand> {
        if !self.held || text.trim().is_empty() {
            return None;
        }
        match self.clone().typed(text, ctx) {
            Ok(ToolEvent::Commit(c)) => Some(c),
            _ => None,
        }
    }

    /// Double-click (Push/Pull repeats the last distance on the face).
    pub fn double_click(&mut self, ctx: &ToolCtx) -> ToolEvent {
        if self.kind.has_methods() {
            return self.finish(ctx);
        }
        if self.kind == ToolKind::Freehand && !self.poly.is_empty() {
            return self.finish_freehand(ctx);
        }
        if self.kind != ToolKind::PushPull {
            return ToolEvent::None;
        }
        let (Some(d), Some(s)) = (self.last_push, ctx.snap) else {
            return ToolEvent::None;
        };
        self.drag = None;
        match (s.element, s.face) {
            (Some(element), Some(face)) => ToolEvent::Commit(
                PushPullFace {
                    element,
                    face,
                    distance: Length::from_mm(d),
                    new_start_face: self.new_start,
                }
                .into(),
            ),
            _ => ToolEvent::None,
        }
    }

    pub fn click(&mut self, ctx: &ToolCtx, shift: bool) -> ToolEvent {
        let before = self.amend_base();
        let ev = self.click_pick(ctx, shift);
        self.keep_amend(before, &ev);
        ev
    }

    /// This tool as an amend base: a copy while it holds picks.
    fn amend_base(&self) -> Option<Box<ToolState>> {
        self.is_active().then(|| {
            let mut b = Box::new(self.clone());
            b.amend = None;
            b.amend_depth = None;
            b
        })
    }

    /// After an event: a commit keeps `before` to amend; a new pick drops
    /// the old base.
    fn keep_amend(&mut self, before: Option<Box<ToolState>>, ev: &ToolEvent) {
        if matches!(ev, ToolEvent::Commit(_)) && before.is_some() {
            self.amend = before;
            self.amend_depth = None;
        } else if self.is_active() {
            self.amend = None;
            self.amend_depth = None;
        }
    }

    /// The last commit ran and left the undo stack `depth` deep.
    pub fn committed(&mut self, depth: usize) {
        if self.amend.is_some() {
            self.amend_depth = Some(depth);
        }
    }

    /// Undo depth the last amendable commit left, if any.
    pub fn amend_depth(&self) -> Option<usize> {
        self.amend_depth
    }

    fn click_pick(&mut self, ctx: &ToolCtx, shift: bool) -> ToolEvent {
        if self.awaiting_confirm() {
            return self.confirm(ctx);
        }
        if self.kind.has_methods() {
            return self.method_click(ctx);
        }
        if self.kind == ToolKind::ThickenFaces && self.face_pick.is_some() && !shift {
            return self.thicken_commit(ctx);
        }
        if self.kind == ToolKind::FollowMe && ctx.snap.and_then(|s| s.element).is_none() {
            return self.follow_commit();
        }
        let Some(s) = ctx.snap else {
            return ToolEvent::None;
        };
        match self.kind {
            ToolKind::Select => match s.element {
                Some(e) if shift => ToolEvent::Select(SelectOp::Toggle(e)),
                Some(e) => ToolEvent::Select(SelectOp::Set(vec![e])),
                None if shift => ToolEvent::None,
                None => ToolEvent::Select(SelectOp::Clear),
            },
            ToolKind::Eraser => match s.element {
                Some(e) => ToolEvent::Commit(DeleteElements { elements: vec![e] }.into()),
                None => ToolEvent::None,
            },
            ToolKind::ThickenFaces => {
                let hit = s
                    .element
                    .filter(|e| is_form(ctx.doc, *e))
                    .zip(s.face)
                    .zip(s.normal);
                if let Some(((e, f), n)) = hit {
                    edges::toggle(&mut self.face_pick, e, &[f]);
                    self.face_ref = self.face_pick.is_some().then_some((s.point, n));
                }
                ToolEvent::None
            }
            ToolKind::FollowMe => self.follow_click(ctx, &s),
            ToolKind::ChamferEdges | ToolKind::FilletEdges => {
                if let Some(e) = s.element.filter(|e| is_form(ctx.doc, *e)) {
                    let picks = match pick_sub(ctx.doc, e, &s) {
                        Some(p @ SubPick::Edge(_)) => edges::expanded(ctx, e, &[p]),
                        Some(SubPick::Face(f)) => ctx
                            .doc
                            .get(e)
                            .and_then(|x| x.geometry())
                            .map(|b| sub::face_edges(b, f))
                            .unwrap_or_default(),
                        _ => Vec::new(),
                    };
                    edges::toggle(&mut self.edge_pick, e, &picks);
                }
                ToolEvent::None
            }
            ToolKind::OuterShell => {
                let Some(e) = s.element else {
                    return ToolEvent::None;
                };
                match self.solid_target.take() {
                    None => {
                        self.solid_target = Some(e);
                        ToolEvent::None
                    }
                    Some(t) if t == e => ToolEvent::Commit(outer_shell_command(t, None)),
                    Some(t) => ToolEvent::Commit(outer_shell_command(t, Some(e))),
                }
            }
            k @ (ToolKind::Subtract
            | ToolKind::Unite
            | ToolKind::Intersect
            | ToolKind::Trim
            | ToolKind::Split
            | ToolKind::IntersectFaces
            | ToolKind::CutGeometry) => {
                let Some(e) = s.element else {
                    return ToolEvent::None;
                };
                let Some(target) = self.solid_target.filter(|t| *t != e) else {
                    self.solid_target = Some(e);
                    return ToolEvent::None;
                };
                self.solid_target = None;
                ToolEvent::Commit(solid_command(k, target, e))
            }
            k @ (ToolKind::JoinGeometry | ToolKind::UnjoinGeometry | ToolKind::SwitchJoinOrder) => {
                let Some(e) = s.element else {
                    return ToolEvent::None;
                };
                let Some(first) = self.solid_target.filter(|t| *t != e) else {
                    self.solid_target = Some(e);
                    return ToolEvent::None;
                };
                self.solid_target = None;
                match join_command(k, first, e, ctx.doc) {
                    Ok(c) => ToolEvent::Commit(c),
                    Err(m) => ToolEvent::Message(m),
                }
            }
            ToolKind::Paint if ctx.copy => {
                match s.element.and_then(|e| shapes::material_of(ctx.doc, e)) {
                    Some(m) => ToolEvent::SetMaterial(m),
                    None => ToolEvent::Message("That element has no material to sample".into()),
                }
            }
            ToolKind::Paint if shift => match (s.element, ctx.material) {
                (Some(e), Some(m)) => {
                    let cmds = shapes::paint_replace_all(ctx.doc, e, m);
                    if cmds.is_empty() {
                        ToolEvent::None
                    } else {
                        ToolEvent::CommitAll(cmds)
                    }
                }
                _ => ToolEvent::None,
            },
            ToolKind::Paint => match (s.element, ctx.material) {
                (Some(e), Some(m)) => ToolEvent::Commit(
                    SetParameter {
                        element: e,
                        key: keys::MATERIAL.into(),
                        value: ParamValue::ElementRef(m),
                    }
                    .into(),
                ),
                _ => ToolEvent::None,
            },
            ToolKind::Section => match self.section {
                None => {
                    if let (SnapKind::OnFace, Some(normal)) = (s.kind, s.normal) {
                        self.section = Some(SectionPlane {
                            point: s.point,
                            normal,
                        });
                    }
                    ToolEvent::None
                }
                Some(_) => match self.section_preview(ctx) {
                    Some(p) => {
                        self.section = None;
                        ToolEvent::Section(p)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Axes => self.axes_click(ctx, &s),
            ToolKind::Protractor => match (self.pivot, self.reference) {
                (None, _) => {
                    let plane = self.pick_plane(ctx, &s);
                    self.pivot = Some(self.first_on(ctx, &plane, &s));
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                (Some(c), None) => {
                    if let Some(r) = self.plane.and_then(|pl| on_plane(ctx, &pl)) {
                        if r.distance_to(c) >= 1.0 {
                            self.reference = Some(r);
                        }
                    }
                    ToolEvent::None
                }
                (Some(c), Some(r)) => {
                    let Some(plane) = self.plane else {
                        return ToolEvent::None;
                    };
                    let n = plane.n.as_vec();
                    let cmd = on_plane(ctx, &plane)
                        .and_then(|p| shapes::protractor_angle(n, c, r, p))
                        .and_then(|a| shapes::protractor_guide(n, c, r, a));
                    match cmd {
                        Some(cmd) => {
                            self.pivot = None;
                            self.reference = None;
                            self.plane = None;
                            ToolEvent::Commit(cmd)
                        }
                        None => ToolEvent::None,
                    }
                }
            },
            ToolKind::Tape => match self.tape {
                None => {
                    self.tape = Some(s.point);
                    self.tape_edge = match s.kind {
                        SnapKind::OnEdge | SnapKind::Midpoint if s.element.is_some() => {
                            s.edge_dir.map(|d| d.as_vec())
                        }
                        _ => None,
                    };
                    ToolEvent::None
                }
                Some(a) => {
                    self.tape = None;
                    self.tape_last = Some((a, s.point));
                    // A guide line (from an edge) or point; Ctrl / Cmd
                    // measures only (SketchUp), and so does a measurement
                    // that ends on a corner or midpoint.
                    let on_point = matches!(s.kind, SnapKind::Endpoint | SnapKind::Midpoint);
                    if !ctx.copy && !on_point {
                        if let Some(c) = shapes::tape_guide(a, self.tape_edge, s.point) {
                            return ToolEvent::Commit(c);
                        }
                    }
                    let d = s.point - a;
                    let u = &ctx.doc.project().settings.units;
                    let l = |v: f64| crate::units::length(u, v);
                    ToolEvent::Message(format!(
                        "Distance {}  (Δx {}, Δy {}, Δz {})",
                        l(d.length()),
                        l(d.x),
                        l(d.y),
                        l(d.z)
                    ))
                }
            },
            ToolKind::Arc => match self.arc.len() {
                0 => {
                    let plane = self.pick_plane(ctx, &s);
                    let on_edge = matches!(
                        s.kind,
                        SnapKind::Endpoint | SnapKind::Midpoint | SnapKind::OnEdge
                    ) && s.element.is_some_and(|e| is_form(ctx.doc, e));
                    if on_edge {
                        // Which face? Decided with the bulge point.
                        self.pending_face_of = s.element;
                        self.arc.push(s.point);
                    } else {
                        self.arc.push(self.first_on(ctx, &plane, &s));
                    }
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                1 => {
                    let p = if self.pending_face_of.is_some() {
                        Some(s.point)
                    } else {
                        self.plane.and_then(|pl| on_plane(ctx, &pl))
                    };
                    if let Some(p) = p {
                        if p.distance_to(self.arc[0]) >= 1.0 {
                            self.arc.push(p);
                        }
                    }
                    ToolEvent::None
                }
                _ => match self.preview(ctx) {
                    Some(c) => {
                        self.arc.clear();
                        self.plane = None;
                        self.pending_face_of = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Rectangle if self.rotated() => match self.poly.len() {
                0 => {
                    let plane = self.pick_plane(ctx, &s);
                    self.poly.push(self.first_on(ctx, &plane, &s));
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                1 => {
                    if let Some(p) = self.plane.and_then(|pl| on_plane(ctx, &pl)) {
                        if p.distance_to(self.poly[0]) >= 1.0 {
                            self.poly.push(p);
                        }
                    }
                    ToolEvent::None
                }
                _ => match self.preview(ctx) {
                    Some(c) => {
                        self.poly.clear();
                        self.plane = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Polygon if self.regular().is_some() => match self.circle_center {
                None => {
                    let plane = self.pick_plane(ctx, &s);
                    self.circle_center = Some(self.first_on(ctx, &plane, &s));
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                Some(_) => match self.preview(ctx) {
                    Some(c) => {
                        self.circle_center = None;
                        self.plane = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Freehand => {
                if self.poly.is_empty() {
                    let plane = self.pick_plane(ctx, &s);
                    self.poly.push(self.first_on(ctx, &plane, &s));
                    self.plane = Some(plane);
                    ToolEvent::None
                } else {
                    self.finish_freehand(ctx)
                }
            }
            ToolKind::Rectangle => match self.rect_first {
                None => {
                    let plane = self.pick_plane(ctx, &s);
                    self.rect_first = Some(self.first_on(ctx, &plane, &s));
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                Some(_) => match self.preview(ctx) {
                    Some(c) => {
                        self.rect_first = None;
                        self.plane = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Circle => match self.circle_center {
                None => {
                    let plane = self.pick_plane(ctx, &s);
                    self.circle_center = Some(self.first_on(ctx, &plane, &s));
                    self.plane = Some(plane);
                    ToolEvent::None
                }
                Some(_) => match self.preview(ctx) {
                    Some(c) => {
                        self.circle_center = None;
                        self.plane = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Polygon | ToolKind::Line => {
                if self.poly.len() >= 3 && ctx.near_first_px.is_some_and(|d| d <= 10.0) {
                    return self.close_chain(true);
                }
                let edge_snap = matches!(
                    s.kind,
                    SnapKind::Endpoint | SnapKind::Midpoint | SnapKind::OnEdge
                );
                if self.poly.is_empty() {
                    let start_on_edge = matches!(self.kind, ToolKind::Line | ToolKind::Polygon)
                        && edge_snap
                        && s.element.is_some_and(|e| is_form(ctx.doc, e));
                    if start_on_edge {
                        // Which face? Decided by the next point.
                        self.pending_face_of = s.element;
                        self.poly.push(s.point);
                        self.plane = Some(self.pick_plane(ctx, &s));
                        return ToolEvent::None;
                    }
                    self.plane = Some(self.pick_plane(ctx, &s));
                }
                if let Some(e) = self.pending_face_of.take() {
                    let second = s.point;
                    let pts = [self.poly[0], second];
                    self.plane = Some(match face_containing(ctx.doc, e, &pts) {
                        Some((f, n)) => DrawPlane::on_face(self.poly[0], n, Some((e, f))),
                        None => DrawPlane::horizontal(self.poly[0].z, None),
                    });
                }
                let plane = self.plane.expect("set");
                if let Some(p) = on_plane(ctx, &plane) {
                    if self.poly.last().is_none_or(|l| l.distance_to(p) >= 1.0) {
                        self.poly.push(p);
                    }
                }
                // A line on a face that ends on the face's boundary splits it
                // (checked geometrically: axis inferences may win the snap).
                if self.kind == ToolKind::Line && self.poly.len() >= 2 {
                    if let (Some((e, f)), Some(last)) = (plane.face, self.poly.last()) {
                        if on_face_boundary(ctx.doc, e, f, *last) {
                            return self.close_chain(false);
                        }
                    }
                }
                ToolEvent::None
            }
            ToolKind::PushPull => match &self.drag {
                None => {
                    if let Some((element, face)) = self.hover_face(ctx) {
                        let normal = ctx
                            .doc
                            .get(element)
                            .and_then(|e| e.geometry())
                            .and_then(|g| g.face_normal(face).ok());
                        if let Some(normal) = normal {
                            self.drag = Some(PushPullDrag {
                                element,
                                face,
                                start: s.point,
                                normal,
                            });
                        }
                    }
                    ToolEvent::None
                }
                Some(_) => {
                    let dist = self.pp_distance(ctx);
                    match self.preview(ctx) {
                        Some(c) => {
                            self.drag = None;
                            self.last_push = dist;
                            ToolEvent::Commit(c)
                        }
                        None => ToolEvent::None,
                    }
                }
            },
            ToolKind::Offset => match &self.offset {
                None => {
                    if let Some((element, face)) = self.hover_face(ctx) {
                        let g = ctx.doc.get(element).and_then(|e| e.geometry());
                        if let (Some(g), Some(n)) = (g, s.normal) {
                            if let Ok(f) = g.face(face) {
                                let boundary = g.loop_points(f.outer);
                                let plane = DrawPlane::on_face(s.point, n, Some((element, face)));
                                self.offset = Some(OffsetPick {
                                    element,
                                    face,
                                    boundary,
                                    plane,
                                });
                            }
                        }
                    }
                    match (self.opts.distance, self.offset.take()) {
                        (Some(d), Some(o)) if d.abs() >= 1.0 => ToolEvent::Commit(
                            OffsetFace {
                                element: o.element,
                                face: o.face,
                                distance: Length::from_mm(d),
                            }
                            .into(),
                        ),
                        (_, o) => {
                            self.offset = o;
                            ToolEvent::None
                        }
                    }
                }
                Some(_) => match self.preview(ctx) {
                    Some(c) => {
                        self.offset = None;
                        ToolEvent::Commit(c)
                    }
                    None => ToolEvent::None,
                },
            },
            ToolKind::Move => match self.move_base {
                None if ctx.editing.is_some() => {
                    let Some(e) = ctx.editing else {
                        return ToolEvent::None;
                    };
                    let parts: Vec<SubPick> = if ctx.sub.is_empty() {
                        pick_sub(ctx.doc, e, &s).into_iter().collect()
                    } else {
                        ctx.sub.to_vec()
                    };
                    if parts.is_empty() {
                        return ToolEvent::None;
                    }
                    self.geom = Some((e, parts));
                    self.move_base = Some(s.point);
                    ToolEvent::None
                }
                None => {
                    let elems = self.targets(ctx, &s, false);
                    if elems.is_empty() {
                        return ToolEvent::None;
                    }
                    self.move_elems = elems;
                    self.move_base = Some(s.point);
                    ToolEvent::None
                }
                Some(_) => {
                    self.transform_set = self.preview(ctx);
                    ToolEvent::None
                }
            },
            ToolKind::Mirror => {
                if self.move_elems.is_empty() {
                    let elems = self.targets(ctx, &s, false);
                    if elems.is_empty() {
                        return ToolEvent::None;
                    }
                    self.move_elems = elems;
                    if ctx.selection.is_empty() {
                        return ToolEvent::None;
                    }
                }
                if self.pivot.is_none() {
                    if s.kind == SnapKind::OnEdge && !self.opts.mirror_draw {
                        let edge = edge_at(ctx.doc, &s).filter(|(a, b)| plan_len(*a, *b) >= 1.0);
                        if let Some((a, b)) = edge {
                            return self.commit_mirror(ctx, a, b);
                        }
                    }
                    self.pivot = Some(s.point);
                    return ToolEvent::None;
                }
                match self.mirror_axis(ctx) {
                    Some((a, b)) => self.commit_mirror(ctx, a, b),
                    None => ToolEvent::None,
                }
            }
            ToolKind::Align => match (self.align_ref, self.align_target) {
                (None, _) => match align_pick_at(ctx.doc, &s, false) {
                    Some((r, m)) => {
                        self.align_ref = Some(r);
                        self.align_mark = Some(m);
                        ToolEvent::None
                    }
                    None => ToolEvent::Message("Pick a face or an edge as the reference.".into()),
                },
                (Some(_), None) => {
                    let Some(element) = s.element else {
                        return ToolEvent::None;
                    };
                    match align_pick_at(ctx.doc, &s, true) {
                        Some((r, m)) => {
                            self.align_target = Some((element, r, m));
                            ToolEvent::None
                        }
                        None => ToolEvent::None,
                    }
                }
                (Some(_), Some(_)) => ToolEvent::None,
            },
            ToolKind::Rotate | ToolKind::Scale if ctx.editing.is_some() && self.pivot.is_none() => {
                let Some(e) = ctx.editing else {
                    return ToolEvent::None;
                };
                let parts: Vec<SubPick> = if ctx.sub.is_empty() {
                    pick_sub(ctx.doc, e, &s).into_iter().collect()
                } else {
                    ctx.sub.to_vec()
                };
                if parts.is_empty() {
                    return ToolEvent::None;
                }
                self.geom = Some((e, parts));
                self.move_elems = vec![e];
                self.pivot = Some(s.point);
                ToolEvent::None
            }
            ToolKind::Rotate | ToolKind::Scale => match (self.pivot, self.reference) {
                (None, _) => {
                    let elems = self.targets(ctx, &s, self.kind == ToolKind::Scale);
                    if elems.is_empty() {
                        return ToolEvent::None;
                    }
                    self.move_elems = elems;
                    self.pivot = Some(s.point);
                    ToolEvent::None
                }
                (Some(p), None) => {
                    if s.point.distance_to(p) >= 1.0 {
                        self.reference = Some(s.point);
                    }
                    ToolEvent::None
                }
                (Some(_), Some(_)) => {
                    self.transform_set = self.preview(ctx);
                    ToolEvent::None
                }
            },
            _ => ToolEvent::None,
        }
    }

    /// Mirror axis under the cursor: the first point to the cursor, or the
    /// hovered edge before the first point. `None` when shorter than 1 mm in
    /// plan or no elements are picked.
    fn mirror_axis(&self, ctx: &ToolCtx) -> Option<(Point3, Point3)> {
        if self.mirror_elems(ctx).is_empty() {
            return None;
        }
        let s = ctx.snap?;
        let (a, b) = match self.pivot {
            Some(a) => (a, s.point),
            None if s.kind == SnapKind::OnEdge && !self.opts.mirror_draw => edge_at(ctx.doc, &s)?,
            None => return None,
        };
        (plan_len(a, b) >= 1.0).then_some((a, b))
    }

    /// Elements to mirror: those picked, else the selection.
    fn mirror_elems(&self, ctx: &ToolCtx) -> Vec<ElementId> {
        if !self.move_elems.is_empty() {
            return self.move_elems.clone();
        }
        let mut v: Vec<ElementId> = ctx.selection.iter().copied().collect();
        v.sort();
        v.retain(|e| ctx.doc.get(*e).is_some_and(|x| x.geometry().is_some()));
        v
    }

    fn mirror_cmd(&self, ctx: &ToolCtx, start: Point3, end: Point3) -> AnyCommand {
        MirrorElements {
            elements: self.mirror_elems(ctx),
            plane: None,
            axis: Some(MirrorAxis { start, end }),
            copy: ctx.copy || self.opts.copy,
        }
        .into()
    }

    /// The axis is set: the mirrored ghost shows and waits for the
    /// confirming click or Enter.
    fn commit_mirror(&mut self, ctx: &ToolCtx, a: Point3, b: Point3) -> ToolEvent {
        if self.move_elems.is_empty() {
            self.move_elems = self.mirror_elems(ctx);
        }
        self.mirror_set = Some((a, b, ctx.copy || self.opts.copy));
        ToolEvent::None
    }

    /// A Move held with Ctrl / Cmd at the confirming click copies instead.
    fn copy_if_held(&self, ctx: &ToolCtx, c: AnyCommand) -> AnyCommand {
        match c {
            AnyCommand::MoveElements(m) if ctx.copy && self.kind == ToolKind::Move => {
                CopyElements {
                    elements: m.elements,
                    vector: m.vector,
                    count: 1,
                }
                .into()
            }
            other => other,
        }
    }

    /// Commit the waiting transform, Mirror or Align result; Align's Multiple or Ctrl keeps the reference.
    pub fn confirm(&mut self, ctx: &ToolCtx) -> ToolEvent {
        if let Some(c) = self.transform_set.take() {
            let c = self.copy_if_held(ctx, c);
            self.move_base = None;
            self.paste = false;
            self.geom = None;
            self.pivot = None;
            self.reference = None;
            return ToolEvent::Commit(c);
        }
        if let Some((a, b, copy)) = self.mirror_set.take() {
            let mut c = self.mirror_cmd(ctx, a, b);
            if let AnyCommand::MirrorElements(m) = &mut c {
                m.copy = copy || ctx.copy;
            }
            self.pivot = None;
            self.move_elems.clear();
            return ToolEvent::Commit(c);
        }
        let Some(c) = self.align_pending_cmd(ctx) else {
            return ToolEvent::None;
        };
        self.align_target = None;
        if !ctx.copy && !self.opts.multiple {
            self.align_ref = None;
            self.align_mark = None;
            self.align_offset = 0.0;
        }
        ToolEvent::Commit(c)
    }

    /// The Align command for the target waiting for confirmation.
    fn align_pending_cmd(&self, ctx: &ToolCtx) -> Option<AnyCommand> {
        let (element, target, _) = self.align_target?;
        self.align_command(ctx, element, target)
    }

    /// Align the element under `s` (its picked edge, face or corner) to
    /// the picked reference.
    fn align_cmd(&self, ctx: &ToolCtx, s: &SnapResult) -> Option<AnyCommand> {
        let element = s.element?;
        let (target, _) = align_pick_at(ctx.doc, s, true)?;
        self.align_command(ctx, element, target)
    }

    /// `align_elements` moving `element` so `target` lies on the picked
    /// reference. An edge reference becomes the plane through the edge
    /// perpendicular to the way from the target to it
    /// ([`align_edge_normal`]).
    fn align_command(
        &self,
        ctx: &ToolCtx,
        element: ElementId,
        target: AlignReference,
    ) -> Option<AnyCommand> {
        let mut reference = self.align_ref?;
        if let Some(d) = reference.direction {
            let n = align_edge_normal(reference.point, d, &target, Some(ctx.ray.dir.as_vec()))?;
            reference = AlignReference {
                point: reference.point,
                normal: Some(n),
                direction: None,
            };
        }
        Some(
            AlignElements {
                elements: vec![element],
                reference,
                target_reference: target,
                offset: Length::from_mm(self.align_offset),
                lock: false,
            }
            .into(),
        )
    }

    fn close_chain(&mut self, closed: bool) -> ToolEvent {
        let Some(plane) = self.plane else {
            return ToolEvent::None;
        };
        let ev = match plane.face {
            // On a face: an open chain splits it; a closed one too.
            Some((element, face)) if self.poly.len() >= 2 => {
                let pts = std::mem::take(&mut self.poly);
                ToolEvent::Commit(
                    ImprintFace {
                        element,
                        face,
                        points: pts,
                        closed,
                        curves: None,
                        segments: None,
                    }
                    .into(),
                )
            }
            _ if self.poly.len() >= 3 => {
                let pts = std::mem::take(&mut self.poly);
                ToolEvent::Commit(self.shape_cmd(&plane, pts))
            }
            _ => return ToolEvent::None,
        };
        self.plane = None;
        ev
    }

    /// Enter pressed with typed text (value control box).
    pub fn typed(&mut self, text: &str, ctx: &ToolCtx) -> Result<ToolEvent, String> {
        if !self.is_active() && !text.trim().is_empty() && self.amend_depth.is_some() {
            if let Some(mut base) = self.amend.clone() {
                if let Ok(ToolEvent::Commit(c)) = base.typed_value(text, ctx) {
                    return Ok(ToolEvent::Amend(Box::new(c)));
                }
            }
        }
        let before = self.amend_base();
        let ev = self.typed_value(text, ctx);
        if let Ok(e) = &ev {
            self.keep_amend(before, e);
        }
        ev
    }

    fn typed_value(&mut self, text: &str, ctx: &ToolCtx) -> Result<ToolEvent, String> {
        if text.trim().is_empty() && self.awaiting_confirm() {
            return Ok(self.confirm(ctx));
        }
        if self.kind == ToolKind::FollowMe && text.trim().is_empty() {
            return match self.follow_commit() {
                ToolEvent::None => Err("click the path edges or a model curve first".into()),
                ev => Ok(ev),
            };
        }
        if self.kind == ToolKind::OuterShell && text.trim().is_empty() {
            if let Some(t) = self.solid_target.take() {
                return Ok(ToolEvent::Commit(outer_shell_command(t, None)));
            }
        }
        if !text.trim().is_empty() {
            self.transform_set = None;
        }
        if self.kind.has_methods() {
            return self.method_typed(text, ctx);
        }
        if text.trim().is_empty() {
            return Ok(if self.kind == ToolKind::Freehand {
                if self.poly.is_empty() {
                    ToolEvent::None
                } else {
                    self.finish_freehand(ctx)
                }
            } else if self.kind.is_chain() {
                self.close_chain(false)
            } else {
                ToolEvent::None
            });
        }
        if let Some(n) = shapes::parse_count(text) {
            return match self.kind {
                ToolKind::Circle => {
                    self.segments = Some(n);
                    Ok(ToolEvent::Message(format!("Circles: {n} segments")))
                }
                ToolKind::Polygon if self.regular().is_some() => {
                    self.sides = n;
                    Ok(ToolEvent::Message(format!("Polygons: {n} sides")))
                }
                _ => {
                    Err("Ns sets the segments of a circle or the sides of a regular polygon".into())
                }
            };
        }
        match self.kind {
            ToolKind::Protractor => {
                let rad = crate::units::parse_angle(&ctx.doc.project().settings.units, text)
                    .ok_or("type an angle, e.g. 30 or 30°")?;
                let (c, r) = (
                    self.pivot.ok_or("click the centre first")?,
                    self.reference
                        .ok_or("click the reference direction first")?,
                );
                let plane = self.plane.ok_or("click the centre first")?;
                let cmd = shapes::protractor_guide(plane.n.as_vec(), c, r, rad)
                    .ok_or("the reference direction is too short")?;
                self.pivot = None;
                self.reference = None;
                self.plane = None;
                return Ok(ToolEvent::Commit(cmd));
            }
            ToolKind::Rotate => {
                let rad = crate::units::parse_angle(&ctx.doc.project().settings.units, text)
                    .ok_or("type an angle, e.g. 90 or 90°")?;
                let c = self.pivot.ok_or("click the centre first")?;
                let cmd = self.rotate_cmd(c, rad);
                self.pivot = None;
                self.reference = None;
                self.geom = None;
                return Ok(ToolEvent::Commit(cmd));
            }
            ToolKind::Mirror => {
                let rad = crate::units::parse_angle(&ctx.doc.project().settings.units, text)
                    .ok_or("type the axis angle, e.g. 45 or 45°")?;
                let a = self
                    .pivot
                    .ok_or("click the first point of the axis first")?;
                let b = a + Vec3::new(rad.cos(), rad.sin(), 0.0) * 1000.0;
                return Ok(self.commit_mirror(ctx, a, b));
            }
            ToolKind::Align => {
                if self.align_ref.is_none() {
                    return Err("click the reference first".into());
                }
                let vals = crate::units::parse_lengths(&ctx.doc.project().settings.units, text)?;
                self.align_offset = vals[0];
                return Ok(ToolEvent::None);
            }
            ToolKind::Scale => {
                let f: f64 = text
                    .trim()
                    .parse()
                    .map_err(|_| "type a factor such as 2 or 0.5")?;
                let c = self.pivot.ok_or("click the fixed point first")?;
                let cmd = self.scale_cmd(c, f);
                self.pivot = None;
                self.reference = None;
                self.geom = None;
                return Ok(ToolEvent::Commit(cmd));
            }
            _ => {}
        }
        let vals = crate::units::parse_lengths(&ctx.doc.project().settings.units, text)?;
        match self.kind {
            ToolKind::Rectangle if self.rotated() => {
                let plane = self.plane.ok_or("click the first corner first")?;
                let c = on_plane(ctx, &plane).ok_or("move the cursor to set a direction")?;
                match self.poly.as_slice() {
                    [a] => {
                        let dir = (c - *a)
                            .normalize()
                            .ok_or("move the cursor to set a direction")?;
                        let b = *a + dir * vals[0];
                        if let [w, d] = vals.as_slice() {
                            let b = *a + dir * *w;
                            let pts = shapes::rotated_rectangle_depth(&plane, *a, b, c, *d)
                                .ok_or("size too small")?;
                            self.poly.clear();
                            self.plane = None;
                            return Ok(ToolEvent::Commit(self.shape_cmd(&plane, pts.to_vec())));
                        }
                        self.poly.push(b);
                        Ok(ToolEvent::None)
                    }
                    [a, b] => {
                        let pts = shapes::rotated_rectangle_depth(&plane, *a, *b, c, vals[0])
                            .ok_or("size too small")?;
                        self.poly.clear();
                        self.plane = None;
                        Ok(ToolEvent::Commit(self.shape_cmd(&plane, pts.to_vec())))
                    }
                    _ => Err("click the first corner first".into()),
                }
            }
            ToolKind::Polygon if self.regular().is_some() => {
                let c = self.circle_center.ok_or("click the centre first")?;
                let plane = self.plane.ok_or("click the centre first")?;
                let dir = on_plane(ctx, &plane).map(|p| p - c).unwrap_or(Vec3::ZERO);
                let pts = shapes::regular_polygon_radius(
                    &plane,
                    c,
                    dir,
                    vals[0],
                    self.sides,
                    self.regular().unwrap_or(false),
                )
                .ok_or("radius too small")?;
                self.circle_center = None;
                self.plane = None;
                Ok(ToolEvent::Commit(self.shape_cmd(&plane, pts)))
            }
            ToolKind::Tape if self.tape.is_some() => {
                let from = self.tape.ok_or("click the first point first")?;
                let cursor = ctx
                    .snap
                    .map(|s| s.point)
                    .ok_or("move the cursor to set a direction")?;
                let to = shapes::tape_offset(from, self.tape_edge, cursor, vals[0])
                    .ok_or("move the cursor off the edge to set a direction")?;
                let cmd =
                    shapes::tape_guide(from, self.tape_edge, to).ok_or("type at least 1 mm")?;
                self.tape = None;
                self.tape_last = Some((from, to));
                Ok(ToolEvent::Commit(cmd))
            }
            ToolKind::Tape => {
                let last = self.tape_last.ok_or("measure a distance first")?;
                let forms: Vec<ElementId> = match ctx.editing {
                    Some(e) => vec![e],
                    None => ctx
                        .selection
                        .iter()
                        .copied()
                        .filter(|e| is_form(ctx.doc, *e))
                        .collect(),
                };
                let cmd = shapes::rescale(&forms, last, vals[0])?;
                self.tape_last = None;
                Ok(ToolEvent::Commit(cmd))
            }
            ToolKind::Rectangle => {
                let first = self.rect_first.ok_or("click the first corner first")?;
                let plane = self.plane.ok_or("click the first corner first")?;
                let (w, d) = match vals.as_slice() {
                    [w, d] => (*w, *d),
                    [s] => (*s, *s),
                    _ => return Err("type width,depth".into()),
                };
                let p = on_plane(ctx, &plane).unwrap_or(first + plane.u + plane.v);
                let (a0, b0) = plane.local(first);
                let (a1, b1) = plane.local(p);
                let sa = if a1 < a0 { -1.0 } else { 1.0 };
                let sb = if b1 < b0 { -1.0 } else { 1.0 };
                let corner = plane.at(a0 + w * sa, b0 + d * sb);
                let cmd =
                    if plane.face.is_none() && plane.is_horizontal() && plane.is_model_aligned() {
                        self.rect_cmd(&plane, first, corner)
                    } else {
                        let pts = self
                            .rect_points(&plane, first, corner)
                            .ok_or("size too small")?;
                        self.shape_cmd(&plane, pts.to_vec())
                    };
                self.rect_first = None;
                self.plane = None;
                Ok(ToolEvent::Commit(cmd))
            }
            ToolKind::Circle => {
                let c = self.circle_center.ok_or("click the centre first")?;
                let plane = self.plane.ok_or("click the centre first")?;
                self.circle_center = None;
                self.plane = None;
                Ok(ToolEvent::Commit(self.circle_cmd(&plane, c, vals[0])))
            }
            ToolKind::Polygon | ToolKind::Line => {
                let last = *self.poly.last().ok_or("click the first point first")?;
                let plane = self.plane.ok_or("click the first point first")?;
                let p = on_plane(ctx, &plane).ok_or("move the cursor to set a direction")?;
                let dir = (p - last)
                    .normalize()
                    .ok_or("move the cursor to set a direction")?;
                self.poly.push(last + dir * vals[0]);
                Ok(ToolEvent::None)
            }
            ToolKind::Section => {
                let s = self.section.take().ok_or("click a face first")?;
                Ok(ToolEvent::Section(SectionPlane {
                    point: s.point - s.normal.as_vec() * vals[0],
                    normal: s.normal,
                }))
            }
            ToolKind::PushPull => {
                let d = self.drag.take().ok_or("click a face first")?;
                self.last_push = Some(vals[0]);
                Ok(ToolEvent::Commit(
                    PushPullFace {
                        element: d.element,
                        face: d.face,
                        distance: Length::from_mm(vals[0]),
                        new_start_face: self.new_start,
                    }
                    .into(),
                ))
            }
            ToolKind::ThickenFaces => {
                let (element, faces) = self.face_pick.take().ok_or("click a face first")?;
                self.face_ref = None;
                Ok(ToolEvent::Commit(edges::thicken(element, faces, vals[0])))
            }
            k @ (ToolKind::ChamferEdges | ToolKind::FilletEdges) => {
                let (element, edges) = self.edge_pick.take().ok_or("click the edges first")?;
                Ok(ToolEvent::Commit(edges::command(
                    k, element, edges, vals[0],
                )))
            }
            ToolKind::Offset => {
                let o = self.offset.take().ok_or("click a face first")?;
                Ok(ToolEvent::Commit(
                    OffsetFace {
                        element: o.element,
                        face: o.face,
                        distance: Length::from_mm(vals[0]),
                    }
                    .into(),
                ))
            }
            ToolKind::Move => {
                let base = self.move_base.ok_or("click a base point first")?;
                let t = self
                    .move_target(ctx)
                    .ok_or("move the cursor to set a direction")?;
                let dir = (t - base)
                    .normalize()
                    .ok_or("move the cursor to set a direction")?;
                let cmd = self.move_cmd(ctx, dir * vals[0]);
                self.move_base = None;
                self.geom = None;
                Ok(ToolEvent::Commit(cmd))
            }
            _ => Ok(ToolEvent::None),
        }
    }

    /// Lines to draw: the chain being drawn, the rubber band to the cursor,
    /// move / rotate / scale guides.
    pub fn rubber_band(&self, ctx: &ToolCtx) -> Vec<(Point3, Point3)> {
        if self.kind.has_methods() {
            return self.method_rubber_band(ctx);
        }
        let mut segs = Vec::new();
        for w in self.poly.windows(2) {
            segs.push((w[0], w[1]));
        }
        if let (Some(l), true, Some(plane)) = (self.poly.last(), self.kind.is_chain(), self.plane) {
            let p = if self.pending_face_of.is_some() {
                ctx.snap.map(|s| s.point)
            } else {
                on_plane(ctx, &plane)
            };
            if let Some(p) = p {
                segs.push((*l, p));
            }
        }
        if let (ToolKind::Move, Some(b)) = (self.kind, self.move_base) {
            if let Some(t) = self.move_target(ctx) {
                segs.push((b, t));
            }
        }
        if let Some(c) = self.pivot {
            if let Some(r) = self.reference {
                segs.push((c, r));
            }
            if let Some(p) = ctx.snap.map(|s| s.point) {
                segs.push((c, p));
            }
        }
        if let Some(a) = self.tape {
            if let Some(p) = ctx.snap.map(|s| s.point) {
                segs.push((a, p));
            }
        }
        if let (1, Some(plane)) = (self.arc.len(), self.plane) {
            let p = if self.pending_face_of.is_some() {
                ctx.snap.map(|s| s.point)
            } else {
                on_plane(ctx, &plane)
            };
            if let Some(p) = p {
                segs.push((self.arc[0], p));
            }
        }
        if let (Some(c), Some(plane)) = (self.circle_center, self.plane) {
            if let Some(p) = on_plane(ctx, &plane) {
                segs.push((c, p));
            }
        }
        if let (true, Some(plane)) = (self.rotated(), self.plane) {
            if let (Some(l), Some(p)) = (self.poly.last(), on_plane(ctx, &plane)) {
                if self.poly.len() == 1 {
                    segs.push((*l, p));
                }
            }
            if let [a, b] = self.poly.as_slice() {
                segs.push((*a, *b));
            }
        }
        segs
    }
}

#[cfg(test)]
mod gap_tests;
#[cfg(test)]
mod mep_tests;
#[cfg(test)]
mod method_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod work_plane_ux_tests;
