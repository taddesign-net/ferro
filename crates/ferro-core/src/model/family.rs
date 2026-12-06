//! Loadable families (ADR 0013): the `Family` body that holds a family
//! definition, the definition itself (parameters, reference planes with
//! labels, forms, host cut, type catalog) and its pure regeneration,
//! [`regenerate_family`].
//!
//! A definition is data, never code (D-43). Its JSON form is the `family`
//! object of a `.ffa` file (ADR 0013 §6); `ferro-io` reads and writes the
//! files, this module only sees the parsed definition. Lengths are mm and
//! angles radians; a formula may name a unit (`0.9m`, `30°`).

use super::formula::{Dim, Formula, FormulaError, FormulaValue};
use super::{Category, ElementId, ParamValue, ParameterDataType, ParameterGroup, Uid};
use crate::algo::{BooleanOp, Kernel};
use crate::geom::{polygon, predicates};
use crate::math::{tol, Angle, Point2, Point3, QuantitySpec, Transform, UnitVec3, Vec3};
use crate::topo::{Body, EdgeId, FaceId, FaceSpec, VertexId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Mutex;

/// Built-in family parameter keys (ADR 0013 §2.2), shared by every family
/// so schedules, IFC and Revit read them the same way. Stable strings.
pub mod keys {
    /// Type length (mm): overall width.
    pub const WIDTH: &str = "ferro.family.width";
    /// Type length (mm): overall height.
    pub const HEIGHT: &str = "ferro.family.height";
    /// Type length (mm): overall depth.
    pub const DEPTH: &str = "ferro.family.depth";
    /// Instance length (mm): above the level (level-based), above the wall
    /// base (wall-based: a window's sill), along the face normal
    /// (face-based).
    pub const OFFSET: &str = "ferro.family.offset";
    /// Element reference to a `Material`.
    pub const MATERIAL: &str = "ferro.family.material";
}

/// Failure codes of families (ADR 0013 §3, §4, §7). Stable strings.
pub mod codes {
    /// The category cannot hold a loadable family.
    pub const CATEGORY_NOT_LOADABLE: &str = "ferro.family.category_not_loadable";
    /// Formula text that does not parse.
    pub const FORMULA_SYNTAX: &str = super::super::formula::SYNTAX;
    /// Units of a formula or value that do not fit.
    pub const FORMULA_UNITS: &str = super::super::formula::UNITS;
    /// Division by zero or a domain error.
    pub const FORMULA_INVALID: &str = super::super::formula::INVALID;
    /// Parameters whose formulas read each other.
    pub const PARAMETER_CYCLE: &str = "ferro.family.parameter_cycle";
    /// Reference planes whose labels form a loop.
    pub const PLANE_CYCLE: &str = "ferro.family.plane_cycle";
    /// A name that is not a parameter or plane of the family.
    pub const UNKNOWN_REFERENCE: &str = super::super::formula::UNKNOWN;
    /// A profile with fewer than 3 vertices, self-intersecting or flat.
    pub const INVALID_PROFILE: &str = "ferro.family.invalid_profile";
    /// A form whose length or angle is below tolerance.
    pub const EMPTY_FORM: &str = "ferro.family.empty_form";
    /// A value outside its parameter's `min` / `max`.
    pub const VALUE_OUT_OF_RANGE: &str = "ferro.family.value_out_of_range";
    /// A definition that breaks the schema rules (duplicate names...).
    pub const INVALID_DEFINITION: &str = "ferro.family.invalid_definition";
    /// A hosted family placed without its host.
    pub const HOST_REQUIRED: &str = "ferro.family.host_required";
    /// A host the family does not accept: wrong category, no planar face, or a hosting cycle.
    pub const WRONG_HOST: &str = "ferro.family.wrong_host";
    /// A host that is gone: the instance falls back or is orphaned.
    pub const HOST_LOST: &str = "ferro.family.host_lost";
    /// A family name already used by another family.
    pub const NAME_CONFLICT: &str = "ferro.family.name_conflict";
    /// A type name already used in the family.
    pub const DUPLICATE_TYPE_NAME: &str = "ferro.family.duplicate_type_name";
    /// An id that is not a family, family type or family instance.
    pub const NOT_A_FAMILY: &str = "ferro.family.not_a_family";
    /// A value of a parameter the reloaded family no longer has.
    pub const PARAMETER_DROPPED: &str = "ferro.family.parameter_dropped";
    /// A Form command on an instance of a family that is not Direct.
    pub const NOT_DIRECT: &str = "ferro.family.not_direct";
}

/// A family regeneration or definition problem with its stable code.
#[derive(Debug, Clone, PartialEq)]
pub struct FamilyError {
    pub code: &'static str,
    pub message: String,
}

impl FamilyError {
    /// A problem with this code and message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        FamilyError {
            code,
            message: message.into(),
        }
    }
}

impl From<FormulaError> for FamilyError {
    fn from(e: FormulaError) -> Self {
        FamilyError {
            code: e.code,
            message: e.message,
        }
    }
}

impl std::fmt::Display for FamilyError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({})", self.message, self.code)
    }
}

impl std::error::Error for FamilyError {}

/// `true` for categories that can hold a loadable family placed with
/// `place_family_instance` (ADR 0013 §1): doors, windows, furniture,
/// casework, plumbing fixtures, site, parking, planting, mechanical
/// equipment, lighting fixtures, electrical equipment, generic models and
/// the MEP fittings, accessories, terminals and sprinklers of ADR 0019 §2.
pub fn is_loadable(category: Category) -> bool {
    matches!(
        category,
        Category::Doors
            | Category::Windows
            | Category::Furniture
            | Category::Casework
            | Category::PlumbingFixtures
            | Category::Site
            | Category::Parking
            | Category::Planting
            | Category::MechanicalEquipment
            | Category::LightingFixtures
            | Category::ElectricalEquipment
            | Category::GenericModels
    ) || super::mep::fitting::is_mep_loadable(category)
}

/// `true` for categories whose families are only the look of a Profile
/// type (columns, framing; ADR 0013 §1): they load but are not placed.
pub fn is_profile_category(category: Category) -> bool {
    matches!(
        category,
        Category::Columns | Category::StructuralColumns | Category::StructuralFraming
    )
}

/// What a family draws: `model` (3D) or `annotation` (reserved, ADR 0016).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FamilyKind {
    #[default]
    Model,
    Annotation,
}

/// What a family is placed on (Revit family template hosting, ADR 0013 §4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FamilyHost {
    #[default]
    Level,
    WorkPlane,
    Face,
    Wall,
    Floor,
    Ceiling,
    Roof,
}

impl FamilyHost {
    /// Stable name, as in files and MCP.
    pub fn name(&self) -> &'static str {
        match self {
            FamilyHost::Level => "level",
            FamilyHost::WorkPlane => "work_plane",
            FamilyHost::Face => "face",
            FamilyHost::Wall => "wall",
            FamilyHost::Floor => "floor",
            FamilyHost::Ceiling => "ceiling",
            FamilyHost::Roof => "roof",
        }
    }

    /// The host category an element-hosted family needs; `None` for level,
    /// work plane and face hosts.
    pub fn host_category(&self) -> Option<Category> {
        match self {
            FamilyHost::Wall => Some(Category::Walls),
            FamilyHost::Floor => Some(Category::Floors),
            FamilyHost::Ceiling => Some(Category::Ceilings),
            FamilyHost::Roof => Some(Category::Roofs),
            _ => None,
        }
    }

    /// `true` when the instance is deleted with its host (`host_id` set).
    pub fn deleted_with_host(&self) -> bool {
        self.host_category().is_some()
    }
}

/// Whether a parameter's value belongs to the type or to each instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParameterScope {
    #[default]
    Type,
    Instance,
}

/// A value as written in a family file or a command: a number in storage
/// units (mm, rad), a boolean, or text (a value with a unit such as
/// `"0.9m"`, or the text of a text parameter).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum FamilyValue {
    Bool(bool),
    Number(f64),
    Text(String),
}

/// A constant or a formula (`-Width / 2`); in a profile vertex or a label
/// `from`, text naming a reference plane binds to that plane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Expr {
    Number(f64),
    Text(String),
}

impl Expr {
    fn text(&self) -> Option<&str> {
        match self {
            Expr::Text(s) => Some(s.as_str()),
            Expr::Number(_) => None,
        }
    }
}

/// One family parameter (ADR 0013 §2.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyParameter {
    /// Unique in the family; formulas and labels use it.
    pub name: String,
    /// Storage key: a built-in `ferro.family.*` key or a family key
    /// (`family.<snake_name>`).
    pub key: String,
    /// The definition `Uid` of a family key: values are matched by it on
    /// reload, so renaming a parameter keeps its values.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub uid: Option<Uid>,
    #[serde(default)]
    pub scope: ParameterScope,
    pub data_type: ParameterDataType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<FamilyValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<FamilyValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<FamilyValue>,
    /// A parameter with a formula is read-only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<ParameterGroup>,
}

/// An axis of the family's local frame (X hand, Y facing, Z up).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }
    /// The two in-plane axes of a profile drawn in a plane of this normal,
    /// as `[u, v]` (ADR 0013 §2.5): x → (y, z), y → (x, z), z → (x, y).
    fn plane_axes(self) -> [Axis; 2] {
        match self {
            Axis::X => [Axis::Y, Axis::Z],
            Axis::Y => [Axis::X, Axis::Z],
            Axis::Z => [Axis::X, Axis::Y],
        }
    }
    fn unit(self) -> Vec3 {
        match self {
            Axis::X => Vec3::X,
            Axis::Y => Vec3::Y,
            Axis::Z => Vec3::Z,
        }
    }
    /// The origin plane with this normal.
    pub fn origin_plane(self) -> &'static str {
        match self {
            Axis::X => "center_lr",
            Axis::Y => "center_fb",
            Axis::Z => "ref_level",
        }
    }
}

/// The three origin planes that always exist: `center_lr` (normal X),
/// `center_fb` (normal Y), `ref_level` (normal Z). They meet at the
/// insertion point.
pub const ORIGIN_PLANES: [(&str, Axis); 3] = [
    ("center_lr", Axis::X),
    ("center_fb", Axis::Y),
    ("ref_level", Axis::Z),
];

/// A reference plane and its label (ADR 0013 §2.4): its position is the
/// `from` plane's position plus `value`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReferencePlane {
    pub name: String,
    pub normal: Axis,
    /// A plane with the same normal (an origin plane or another plane).
    pub from: String,
    /// mm: a constant, a parameter name or a formula.
    pub value: Expr,
    /// EQ group: two labels from the same plane tagged alike are drawn
    /// with the EQ glyph.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub equal: Option<String>,
}

/// Kind of a family form.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FormKind {
    /// A profile in a plane of normal `normal`, from `start` to `end`.
    Extrusion,
    /// Two profiles with the same vertex count on parallel planes.
    Blend,
    /// A profile turned about an axis (two planes) between two angles.
    Revolve,
    /// A profile carried along a path of points.
    Sweep,
    /// A stored body that does not flex.
    Fixed,
}

/// Detail level of a form (D-69).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetailLevel {
    Coarse,
    Medium,
    Fine,
}

/// A profile vertex `[u, v]`; with `through`, the edge to the next vertex
/// is a 3-point arc through that point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ProfileVertex {
    Point([Expr; 2]),
    Arc { at: [Expr; 2], through: [Expr; 2] },
}

impl ProfileVertex {
    fn at(&self) -> &[Expr; 2] {
        match self {
            ProfileVertex::Point(p) => p,
            ProfileVertex::Arc { at, .. } => at,
        }
    }
}

/// A rotation of a form about the line where two named planes meet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormRotate {
    pub axis: [String; 2],
    /// Radians, or a formula with a unit (`[Swing]`, `90°`).
    pub angle: Expr,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// One form of a family (ADR 0013 §2.5). Fields that a kind does not use
/// are omitted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyForm {
    pub name: String,
    pub kind: FormKind,
    /// A void is subtracted from the solids through the kernel.
    #[serde(default, skip_serializing_if = "is_false")]
    pub void: bool,
    /// Normal of the profile plane (extrusion, blend, revolve, sweep).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<Axis>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub profile: Vec<ProfileVertex>,
    /// Blend: the profile at `end`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub top_profile: Vec<ProfileVertex>,
    /// Extrusion / blend: position of the start along `normal` (mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<Expr>,
    /// Revolve: the axis, as two planes that meet along it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<[String; 2]>,
    /// Revolve angles (radians or formulas); default 0 and a full turn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_angle: Option<Expr>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_angle: Option<Expr>,
    /// Sweep: the path, points `[x, y, z]` in the family frame.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<[Expr; 3]>,
    /// Fixed: the stored body (family frame, mm).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Body>,
    /// A material parameter name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// A yes / no parameter name: the form is skipped when it is false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<String>,
    /// Detail levels the form shows at; empty = all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub detail: Vec<DetailLevel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotate: Option<FormRotate>,
}

/// What a hosted instance removes from its host (ADR 0013 §2.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum HostCut {
    /// Four bound edges, cut through the host's thickness (doors, windows).
    Rectangle {
        left: String,
        right: String,
        bottom: String,
        top: String,
    },
    /// Named void forms cut the host through the kernel.
    Forms { forms: Vec<String> },
}

/// The frame a symbolic line is drawn in (ADR 0013 amendment *symbolic
/// lines*); `left` and `right` are reserved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SymbolicPlane {
    /// u = local X, v = local Y, at z = `ref_level`, seen from +Z.
    Plan,
    /// u = local X, v = local Z, on `center_fb`, seen from +Y (facing).
    Front,
}

impl SymbolicPlane {
    fn axes(self) -> [Axis; 2] {
        match self {
            SymbolicPlane::Plan => [Axis::X, Axis::Y],
            SymbolicPlane::Front => [Axis::X, Axis::Z],
        }
    }

    /// The local axis normal to the frame: Z for `plan`, Y for `front`.
    pub fn normal(self) -> Vec3 {
        match self {
            SymbolicPlane::Plan => Vec3::Z,
            SymbolicPlane::Front => Vec3::Y,
        }
    }

    /// The family-frame point at `[u, v]` of this frame (mm).
    pub fn point(self, uv: Point2) -> Point3 {
        match self {
            SymbolicPlane::Plan => Point3::new(uv.x, uv.y, 0.0),
            SymbolicPlane::Front => Point3::new(uv.x, 0.0, uv.y),
        }
    }
}

/// A point `[u, v]` of a symbolic line; with `through`, the edge arriving
/// at it is a 3-point arc through that point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum SymbolicPoint {
    /// A point `[u, v]`; the edge arriving at it is straight.
    Point([Expr; 2]),
    /// A point `at` whose arriving edge is an arc through `through`.
    Arc { at: [Expr; 2], through: [Expr; 2] },
}

impl SymbolicPoint {
    fn at(&self) -> &[Expr; 2] {
        match self {
            SymbolicPoint::Point(p) => p,
            SymbolicPoint::Arc { at, .. } => at,
        }
    }

    fn through(&self) -> Option<&[Expr; 2]> {
        match self {
            SymbolicPoint::Point(_) => None,
            SymbolicPoint::Arc { through, .. } => Some(through),
        }
    }
}

/// A symbolic line of a model family (ADR 0013 amendment *symbolic lines*):
/// a 2D line drawn only in views parallel to its plane, never in the body.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SymbolicLine {
    /// Unique among the family's forms and symbolic lines.
    pub name: String,
    /// The frame the points are drawn in.
    pub plane: SymbolicPlane,
    /// Bound like profile vertices: plane names or formulas (mm).
    pub points: Vec<SymbolicPoint>,
    /// The last point joins the first; the closing edge's `through` is on
    /// the first point.
    #[serde(default, skip_serializing_if = "is_false")]
    pub closed: bool,
    /// Drawn dashed (an opening direction) instead of solid.
    #[serde(default, skip_serializing_if = "is_false")]
    pub dashed: bool,
    /// A yes / no parameter name: the line is skipped when it is false.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<String>,
    /// Detail levels the line shows at; empty = all.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub detail: Vec<DetailLevel>,
}

/// One edge of an evaluated symbolic line (mm).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SymbolicEdge {
    /// A straight edge from `start` to `end`.
    Line {
        /// Where the edge starts (mm).
        start: Point3,
        /// Where the edge ends (mm).
        end: Point3,
    },
    /// A 3-point arc from `start` through `through` to `end`.
    Arc {
        /// Where the arc starts (mm).
        start: Point3,
        /// A point on the arc between its ends (mm).
        through: Point3,
        /// Where the arc ends (mm).
        end: Point3,
    },
}

impl SymbolicEdge {
    /// The edge mapped by `t`; an arc stays the arc through the mapped
    /// points, since `t` is rigid or a mirror.
    pub fn transformed(&self, t: &Transform) -> SymbolicEdge {
        match *self {
            SymbolicEdge::Line { start, end } => SymbolicEdge::Line {
                start: t.apply(start),
                end: t.apply(end),
            },
            SymbolicEdge::Arc {
                start,
                through,
                end,
            } => SymbolicEdge::Arc {
                start: t.apply(start),
                through: t.apply(through),
                end: t.apply(end),
            },
        }
    }

    /// Where the edge starts (mm).
    pub fn start(&self) -> Point3 {
        match *self {
            SymbolicEdge::Line { start, .. } | SymbolicEdge::Arc { start, .. } => start,
        }
    }

    /// Where the edge ends (mm).
    pub fn end(&self) -> Point3 {
        match *self {
            SymbolicEdge::Line { end, .. } | SymbolicEdge::Arc { end, .. } => end,
        }
    }
}

/// A symbolic line evaluated for one set of values: its edges in the
/// family frame, or placed in the model by [`EvaluatedSymbolicLine::transformed`].
#[derive(Debug, Clone, PartialEq)]
pub struct EvaluatedSymbolicLine {
    /// The definition's line name.
    pub name: String,
    /// The frame it was drawn in.
    pub plane: SymbolicPlane,
    /// The last point joins the first.
    pub closed: bool,
    /// Drawn dashed instead of solid.
    pub dashed: bool,
    /// Edges in point order; zero-length edges are dropped.
    pub edges: Vec<SymbolicEdge>,
}

impl EvaluatedSymbolicLine {
    /// The line mapped by `t` (a placement, flips included).
    pub fn transformed(&self, t: &Transform) -> EvaluatedSymbolicLine {
        EvaluatedSymbolicLine {
            edges: self.edges.iter().map(|e| e.transformed(t)).collect(),
            ..self.clone()
        }
    }
}

/// Revit mapping overrides (ADR 0013 §10).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct RevitFamilyMapping {
    /// A Revit family to duplicate types from on export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family_name: Option<String>,
}

/// IFC mapping overrides (ADR 0013 §9).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct IfcFamilyMapping {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub class: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub predefined_type: Option<String>,
}

/// A family definition (ADR 0013 §2): the `family` object of a `.ffa`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyDefinition {
    pub uid: Uid,
    pub name: String,
    pub category: Category,
    #[serde(default)]
    pub kind: FamilyKind,
    #[serde(default)]
    pub host: FamilyHost,
    /// Goes up on each save; used for reloads.
    #[serde(default)]
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parameters: Vec<FamilyParameter>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reference_planes: Vec<ReferencePlane>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forms: Vec<FamilyForm>,
    /// 2D lines drawn in plan or front views, never part of the body.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub symbolic_lines: Vec<SymbolicLine>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_cut: Option<HostCut>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revit: Option<RevitFamilyMapping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ifc: Option<IfcFamilyMapping>,
    /// Norms the sizes were checked against (e.g. `TCVN 9366`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub standards: Vec<String>,
    /// Where converted content came from (`revit`); such content is never
    /// shipped in the library (D-66).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Reserved for a general constraint solver (ADR 0013 §2.8).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraints: Option<Value>,
    /// Connectors and part type (ADR 0019 §4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mep: Option<super::mep::FamilyMep>,
}

/// A named type of the type catalog with its type parameter values, keyed
/// by parameter name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CatalogType {
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, FamilyValue>,
}

/// The `Family` element body: the definition and its type catalog, so a
/// `.fro` is self-contained and types not loaded yet can be placed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Family {
    pub family: FamilyDefinition,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub catalog: Vec<CatalogType>,
}

/// A family and its catalog as one value: the `load_family` argument and
/// the content of a `.ffa` file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyPackage {
    pub family: FamilyDefinition,
    #[serde(default)]
    pub types: Vec<CatalogType>,
}

impl FamilyDefinition {
    /// Whether some form or symbolic line shows at only some detail levels.
    pub fn varies_by_detail(&self) -> bool {
        let levels = [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine];
        let partial = |d: &[DetailLevel]| !d.is_empty() && levels.iter().any(|l| !d.contains(l));
        self.forms.iter().any(|f| partial(&f.detail))
            || self.symbolic_lines.iter().any(|l| partial(&l.detail))
    }

    /// The parameter with this name.
    pub fn parameter(&self, name: &str) -> Option<&FamilyParameter> {
        self.parameters.iter().find(|p| p.name == name)
    }

    /// The parameter stored under this key.
    pub fn parameter_by_key(&self, key: &str) -> Option<&FamilyParameter> {
        self.parameters.iter().find(|p| p.key == key)
    }

    /// Check the schema rules that regeneration does not: unique parameter,
    /// plane and form names, valid keys, plane normals, host cut and form
    /// fields per kind.
    ///
    /// # Errors
    /// `ferro.family.invalid_definition`, `ferro.family.unknown_reference`,
    /// `ferro.family.formula_syntax`.
    pub fn validate(&self) -> Result<(), FamilyError> {
        let bad = |m: String| Err(FamilyError::new(codes::INVALID_DEFINITION, m));
        if self.name.trim().is_empty() {
            return bad("a family needs a name".into());
        }
        let mut names = BTreeSet::new();
        for p in &self.parameters {
            if p.name.trim().is_empty() || !names.insert(p.name.as_str()) {
                return bad(format!("parameter name {:?} is empty or repeated", p.name));
            }
            if !valid_family_key(&p.key) {
                return bad(format!("{:?} is not a valid parameter key", p.key));
            }
            if let Some(f) = &p.formula {
                Formula::parse(f)?;
            }
        }
        let mut keys = BTreeSet::new();
        if self.parameters.iter().any(|p| !keys.insert(p.key.as_str())) {
            return bad("two parameters share a key".into());
        }
        let mut planes: BTreeMap<&str, Axis> =
            ORIGIN_PLANES.iter().map(|(n, a)| (*n, *a)).collect();
        for p in &self.reference_planes {
            if planes.insert(p.name.as_str(), p.normal).is_some() || p.name.trim().is_empty() {
                return bad(format!("plane name {:?} is empty or repeated", p.name));
            }
        }
        for p in &self.reference_planes {
            match planes.get(p.from.as_str()) {
                None => {
                    return Err(FamilyError::new(
                        codes::UNKNOWN_REFERENCE,
                        format!("plane {} is labelled from unknown plane {}", p.name, p.from),
                    ))
                }
                Some(a) if *a != p.normal => {
                    return bad(format!(
                        "plane {} is labelled from {}, which has another normal",
                        p.name, p.from
                    ))
                }
                _ => {}
            }
        }
        let mut forms = BTreeSet::new();
        for f in &self.forms {
            if f.name.trim().is_empty() || !forms.insert(f.name.as_str()) {
                return bad(format!("form name {:?} is empty or repeated", f.name));
            }
            let needs_profile = !matches!(f.kind, FormKind::Fixed);
            if needs_profile && f.normal.is_none() {
                return bad(format!("form {} needs a normal", f.name));
            }
            if f.kind == FormKind::Fixed && f.body.is_none() {
                return bad(format!("fixed form {} needs a body", f.name));
            }
            if f.kind == FormKind::Revolve && f.axis.is_none() {
                return bad(format!("revolve {} needs an axis", f.name));
            }
            if f.kind == FormKind::Sweep && f.path.len() < 2 {
                return bad(format!("sweep {} needs a path of 2 points or more", f.name));
            }
        }
        for l in &self.symbolic_lines {
            if l.name.trim().is_empty() || !forms.insert(l.name.as_str()) {
                return bad(format!(
                    "symbolic line name {:?} is empty or repeated",
                    l.name
                ));
            }
            if !l.closed && l.points.first().is_some_and(|p| p.through().is_some()) {
                return bad(format!(
                    "symbolic line {} is open, so its first point has no arriving edge",
                    l.name
                ));
            }
        }
        if let Some(HostCut::Forms { forms: cut }) = &self.host_cut {
            for n in cut {
                if !self.forms.iter().any(|f| f.name == *n && f.void) {
                    return Err(FamilyError::new(
                        codes::UNKNOWN_REFERENCE,
                        format!("host cut names {n}, which is not a void form"),
                    ));
                }
            }
        }
        if let Some(HostCut::Rectangle {
            left,
            right,
            bottom,
            top,
        }) = &self.host_cut
        {
            for (n, a) in [
                (left, Axis::X),
                (right, Axis::X),
                (bottom, Axis::Z),
                (top, Axis::Z),
            ] {
                if planes.get(n.as_str()) != Some(&a) {
                    return Err(FamilyError::new(
                        codes::UNKNOWN_REFERENCE,
                        format!("host cut edge {n} is not a plane of normal {a:?}"),
                    ));
                }
            }
        }
        super::mep::fitting::validate_mep(self)
    }
}

/// A family parameter key: a built-in `ferro.family.*` or shared MEP
/// `ferro.mep.*` key (ADR 0019 §8), or any dotted `snake_case` key outside
/// `ferro.` (two parts or more).
pub fn valid_family_key(key: &str) -> bool {
    let parts: Vec<&str> = key.split('.').collect();
    let snake = parts.len() >= 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && p.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        });
    snake
        && (!key.starts_with("ferro.")
            || key.starts_with("ferro.family.")
            || key.starts_with("ferro.mep."))
}

// ------------------------------------------------------------- values

/// An evaluated parameter value.
#[derive(Debug, Clone, PartialEq)]
pub enum Evaluated {
    /// A quantity (storage units) or a plain number.
    Number {
        value: f64,
        spec: QuantitySpec,
    },
    Integer(i64),
    Bool(bool),
    Text(String),
    Ref(ElementId),
}

impl Evaluated {
    fn formula_value(&self) -> Option<FormulaValue> {
        match self {
            Evaluated::Number { value, spec } => Some(FormulaValue::Number {
                value: *value,
                dim: Dim::of_spec(*spec).unwrap_or(Dim::NONE),
            }),
            Evaluated::Integer(i) => Some(FormulaValue::number(*i as f64)),
            Evaluated::Bool(b) => Some(FormulaValue::Bool(*b)),
            _ => None,
        }
    }

    /// The value as a typed element parameter (ADR 0004 §2).
    pub fn to_param(&self) -> ParamValue {
        match self {
            Evaluated::Number { value, spec } => ParamValue::Quantity {
                spec: *spec,
                value: *value,
            },
            Evaluated::Integer(i) => ParamValue::Integer(*i),
            Evaluated::Bool(b) => ParamValue::Bool(*b),
            Evaluated::Text(t) => ParamValue::Text(t.clone()),
            Evaluated::Ref(r) => ParamValue::ElementRef(*r),
        }
    }

    /// A length in mm, if this is one.
    pub fn mm(&self) -> Option<f64> {
        match self {
            Evaluated::Number {
                value,
                spec: QuantitySpec::Length,
            } => Some(*value),
            _ => None,
        }
    }

    /// The value as written in a family file or a command.
    pub fn to_family_value(&self) -> FamilyValue {
        match self {
            Evaluated::Number { value, .. } => FamilyValue::Number(*value),
            Evaluated::Integer(i) => FamilyValue::Number(*i as f64),
            Evaluated::Bool(b) => FamilyValue::Bool(*b),
            Evaluated::Text(t) => FamilyValue::Text(t.clone()),
            Evaluated::Ref(r) => FamilyValue::Number(r.0 as f64),
        }
    }
}

fn coerce(v: FormulaValue, dim: Dim) -> Result<f64, FormulaError> {
    // A plain number given where a quantity is expected is in storage
    // units (mm, rad): `900` for a width.
    match v {
        FormulaValue::Number { value, dim: d } if d == Dim::NONE => Ok(value),
        _ => v.as_dim(dim),
    }
}

/// Convert a file or command value to the parameter's data type.
///
/// # Errors
/// `ferro.family.formula_units` for a value of another kind,
/// `ferro.family.formula_syntax` for text that does not read.
pub fn value_of(p: &FamilyParameter, v: &FamilyValue) -> Result<Evaluated, FamilyError> {
    let units = |m: String| FamilyError::new(codes::FORMULA_UNITS, m);
    match (p.data_type, v) {
        (ParameterDataType::Quantity(spec), FamilyValue::Number(n)) => {
            finite(*n, &p.name)?;
            Ok(Evaluated::Number { value: *n, spec })
        }
        (ParameterDataType::Quantity(spec), FamilyValue::Text(t)) => {
            let dim = Dim::of_spec(spec)
                .ok_or_else(|| units(format!("{} cannot be computed with", p.name)))?;
            let f = Formula::parse(t)?;
            let c = f.constant().ok_or_else(|| {
                FamilyError::new(
                    codes::FORMULA_SYNTAX,
                    format!("{t:?} is not a value for {}", p.name),
                )
            })?;
            Ok(Evaluated::Number {
                value: coerce(c, dim)?,
                spec,
            })
        }
        (ParameterDataType::Integer, FamilyValue::Number(n)) => {
            finite(*n, &p.name)?;
            Ok(Evaluated::Integer(n.round() as i64))
        }
        (ParameterDataType::Bool, FamilyValue::Bool(b)) => Ok(Evaluated::Bool(*b)),
        (ParameterDataType::Text, FamilyValue::Text(t)) => Ok(Evaluated::Text(t.clone())),
        (ParameterDataType::ElementRef, FamilyValue::Number(n)) if *n >= 0.0 => {
            Ok(Evaluated::Ref(ElementId(n.round() as u64)))
        }
        _ => Err(units(format!(
            "{} holds {}, not {:?}",
            p.name,
            p.data_type.describe(),
            v
        ))),
    }
}

fn finite(n: f64, name: &str) -> Result<(), FamilyError> {
    if n.is_finite() {
        Ok(())
    } else {
        Err(FamilyError::new(
            codes::FORMULA_INVALID,
            format!("{name} must be a finite number"),
        ))
    }
}

/// Read a stored element parameter as the parameter's data type; `None`
/// when it does not fit (a stale value).
pub fn value_from_param(p: &FamilyParameter, v: &ParamValue) -> Option<Evaluated> {
    match (p.data_type, v) {
        (ParameterDataType::Quantity(spec), v) => {
            let (s, x) = v.as_quantity()?;
            (s == spec || s == QuantitySpec::Number).then_some(Evaluated::Number { value: x, spec })
        }
        (ParameterDataType::Integer, ParamValue::Integer(i)) => Some(Evaluated::Integer(*i)),
        (ParameterDataType::Bool, ParamValue::Bool(b)) => Some(Evaluated::Bool(*b)),
        (ParameterDataType::Text, ParamValue::Text(t)) => Some(Evaluated::Text(t.clone())),
        (ParameterDataType::ElementRef, ParamValue::ElementRef(r)) => Some(Evaluated::Ref(*r)),
        _ => None,
    }
}

/// Values of one placement: by parameter key, from the instance then the
/// type (element parameters).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FamilyInputs {
    pub type_values: BTreeMap<String, ParamValue>,
    pub instance_values: BTreeMap<String, ParamValue>,
}

/// Evaluate every parameter (ADR 0013 §3 step 1): instance values, then
/// type values, then defaults, then formulas in dependency order; values
/// are checked against `min` / `max`. Returns values by parameter name.
///
/// # Errors
/// `ferro.family.parameter_cycle`, `ferro.family.value_out_of_range`, the
/// formula codes, `ferro.family.unknown_reference`.
pub fn evaluate_parameters(
    def: &FamilyDefinition,
    inputs: &FamilyInputs,
) -> Result<BTreeMap<String, Evaluated>, FamilyError> {
    let mut done: BTreeMap<String, Evaluated> = BTreeMap::new();
    let mut visiting: Vec<String> = Vec::new();
    for p in &def.parameters {
        eval_param(def, inputs, &p.name, &mut done, &mut visiting)?;
    }
    Ok(done)
}

fn eval_param(
    def: &FamilyDefinition,
    inputs: &FamilyInputs,
    name: &str,
    done: &mut BTreeMap<String, Evaluated>,
    visiting: &mut Vec<String>,
) -> Result<Evaluated, FamilyError> {
    if let Some(v) = done.get(name) {
        return Ok(v.clone());
    }
    let p = def.parameter(name).ok_or_else(|| {
        FamilyError::new(
            codes::UNKNOWN_REFERENCE,
            format!("{name:?} is not a parameter of {}", def.name),
        )
    })?;
    if visiting.iter().any(|v| v == name) {
        return Err(FamilyError::new(
            codes::PARAMETER_CYCLE,
            format!(
                "parameter formulas form a loop: {} → {name}",
                visiting.join(" → ")
            ),
        ));
    }
    let v = if let Some(text) = &p.formula {
        let f = Formula::parse(text)?;
        visiting.push(name.to_string());
        let mut deps = BTreeMap::new();
        for n in f.names() {
            if def.parameter(&n).is_none() {
                return Err(FamilyError::new(
                    codes::UNKNOWN_REFERENCE,
                    format!("formula of {name} reads {n:?}, which is not a parameter"),
                ));
            }
            let d = eval_param(def, inputs, &n, done, visiting)?;
            deps.insert(n, d);
        }
        visiting.pop();
        let r = f.eval(&|n| deps.get(n).and_then(Evaluated::formula_value))?;
        match (p.data_type, r) {
            (ParameterDataType::Quantity(spec), r) => {
                let dim = Dim::of_spec(spec).ok_or_else(|| {
                    FamilyError::new(codes::FORMULA_UNITS, format!("{name} has no formula units"))
                })?;
                Evaluated::Number {
                    value: coerce(r, dim)?,
                    spec,
                }
            }
            (ParameterDataType::Integer, r) => {
                Evaluated::Integer(coerce(r, Dim::NONE)?.round() as i64)
            }
            (ParameterDataType::Bool, r) => Evaluated::Bool(r.as_bool()?),
            _ => {
                return Err(FamilyError::new(
                    codes::FORMULA_UNITS,
                    format!("{name} cannot have a formula"),
                ))
            }
        }
    } else {
        let stored = inputs
            .instance_values
            .get(&p.key)
            .or_else(|| inputs.type_values.get(&p.key))
            .and_then(|v| value_from_param(p, v));
        match (stored, &p.default) {
            (Some(v), _) => v,
            (None, Some(d)) => value_of(p, d)?,
            (None, None) => zero_of(p),
        }
    };
    check_range(p, &v)?;
    done.insert(name.to_string(), v.clone());
    Ok(v)
}

fn zero_of(p: &FamilyParameter) -> Evaluated {
    match p.data_type {
        ParameterDataType::Quantity(spec) => Evaluated::Number { value: 0.0, spec },
        ParameterDataType::Integer => Evaluated::Integer(0),
        ParameterDataType::Bool => Evaluated::Bool(false),
        ParameterDataType::ElementRef => Evaluated::Ref(ElementId(0)),
        _ => Evaluated::Text(String::new()),
    }
}

fn check_range(p: &FamilyParameter, v: &Evaluated) -> Result<(), FamilyError> {
    let Evaluated::Number { value, spec } = v else {
        return Ok(());
    };
    let near = |a: f64, b: f64| {
        if *spec == QuantitySpec::Length {
            tol::eq_len(a, b)
        } else {
            tol::eq_quantity(a, b)
        }
    };
    for (bound, below) in [(&p.min, true), (&p.max, false)] {
        let Some(b) = bound else { continue };
        let Evaluated::Number { value: b, .. } = value_of(p, b)? else {
            continue;
        };
        let out = if below { *value < b } else { *value > b };
        if out && !near(*value, b) {
            return Err(FamilyError::new(
                codes::VALUE_OUT_OF_RANGE,
                format!(
                    "{} = {} is {} its {} {}",
                    p.name,
                    spec.format(*value),
                    if below { "below" } else { "above" },
                    if below { "minimum" } else { "maximum" },
                    spec.format(b)
                ),
            ));
        }
    }
    Ok(())
}

// ------------------------------------------------------------- planes

/// Positions of every reference plane (mm along its normal), origin planes
/// included (ADR 0013 §3 step 2).
///
/// # Errors
/// `ferro.family.plane_cycle`, `ferro.family.unknown_reference`, formula
/// codes.
pub fn place_planes(
    def: &FamilyDefinition,
    values: &BTreeMap<String, Evaluated>,
) -> Result<BTreeMap<String, (Axis, f64)>, FamilyError> {
    let mut out: BTreeMap<String, (Axis, f64)> = ORIGIN_PLANES
        .iter()
        .map(|(n, a)| (n.to_string(), (*a, 0.0)))
        .collect();
    let by_name: HashMap<&str, &ReferencePlane> = def
        .reference_planes
        .iter()
        .map(|p| (p.name.as_str(), p))
        .collect();
    fn place(
        name: &str,
        by_name: &HashMap<&str, &ReferencePlane>,
        values: &BTreeMap<String, Evaluated>,
        out: &mut BTreeMap<String, (Axis, f64)>,
        visiting: &mut Vec<String>,
    ) -> Result<f64, FamilyError> {
        if let Some((_, v)) = out.get(name) {
            return Ok(*v);
        }
        let p = by_name.get(name).ok_or_else(|| {
            FamilyError::new(
                codes::UNKNOWN_REFERENCE,
                format!("{name:?} is not a reference plane"),
            )
        })?;
        if visiting.iter().any(|v| v == name) {
            return Err(FamilyError::new(
                codes::PLANE_CYCLE,
                format!(
                    "plane labels form a loop: {} → {name}",
                    visiting.join(" → ")
                ),
            ));
        }
        visiting.push(name.to_string());
        let from = place(&p.from, by_name, values, out, visiting)?;
        visiting.pop();
        let d = expr_value(&p.value, Dim::LENGTH, values)?;
        let pos = from + d;
        out.insert(name.to_string(), (p.normal, pos));
        Ok(pos)
    }
    for p in &def.reference_planes {
        let mut visiting = Vec::new();
        place(&p.name, &by_name, values, &mut out, &mut visiting)?;
    }
    Ok(out)
}

fn expr_value(
    e: &Expr,
    dim: Dim,
    values: &BTreeMap<String, Evaluated>,
) -> Result<f64, FamilyError> {
    match e {
        Expr::Number(n) => {
            finite(*n, "a value")?;
            Ok(*n)
        }
        Expr::Text(t) => {
            let f = Formula::parse(t)?;
            let r = f.eval(&|n| values.get(n).and_then(Evaluated::formula_value))?;
            Ok(coerce(r, dim)?)
        }
    }
}

/// A coordinate along `axis`: a plane name (that plane's position) or a
/// value measured from the origin plane of that axis.
fn coord(
    e: &Expr,
    axis: Axis,
    planes: &BTreeMap<String, (Axis, f64)>,
    values: &BTreeMap<String, Evaluated>,
) -> Result<f64, FamilyError> {
    if let Some(name) = e.text() {
        if let Some((a, pos)) = planes.get(name) {
            if *a != axis {
                return Err(FamilyError::new(
                    codes::UNKNOWN_REFERENCE,
                    format!("plane {name} is not a plane of normal {axis:?}"),
                ));
            }
            return Ok(*pos);
        }
    }
    expr_value(e, Dim::LENGTH, values)
}

/// [`coord`] for other modules: a plane name or a length along `axis`.
pub(crate) fn coord_value(
    e: &Expr,
    axis: Axis,
    planes: &BTreeMap<String, (Axis, f64)>,
    values: &BTreeMap<String, Evaluated>,
) -> Result<f64, FamilyError> {
    coord(e, axis, planes, values)
}

/// An angle value (radians, or a formula with a unit).
pub(crate) fn angle_value(
    e: &Expr,
    values: &BTreeMap<String, Evaluated>,
) -> Result<f64, FamilyError> {
    expr_value(e, Dim::ANGLE, values)
}

// -------------------------------------------------------------- forms

/// A polygon mesh: points and faces (outer loop and holes, indices into
/// `points`), every loop counter-clockwise about the outward normal.
#[derive(Debug, Clone, Default, PartialEq)]
struct Mesh {
    points: Vec<Point3>,
    faces: Vec<(Vec<usize>, Vec<Vec<usize>>)>,
}

impl Mesh {
    /// Signed volume (divergence theorem); positive when faces point out.
    fn signed_volume(&self) -> f64 {
        let mut v = 0.0;
        for (outer, _) in &self.faces {
            if outer.len() < 3 {
                continue;
            }
            let a = self.points[outer[0]].to_vec();
            for i in 1..outer.len() - 1 {
                let b = self.points[outer[i]].to_vec();
                let c = self.points[outer[i + 1]].to_vec();
                v += a.dot(b.cross(c));
            }
        }
        v / 6.0
    }
    fn flip(&mut self) {
        for (o, hs) in &mut self.faces {
            o.reverse();
            hs.iter_mut().for_each(|h| h.reverse());
        }
    }
    fn transform(&mut self, t: &Transform) {
        for p in &mut self.points {
            *p = t.apply(*p);
        }
        if t.has_reflection() {
            self.flip();
        }
    }
}

fn plane_quad_is_flat(pts: &[Point3]) -> bool {
    let Some(n) = polygon::polygon_normal(pts) else {
        return false;
    };
    let o = pts[0];
    pts.iter()
        .all(|p| (*p - o).dot(n.as_vec()).abs() <= tol::VERTEX_TOL)
}

/// Faces between consecutive rings (same vertex count), capped at both ends
/// unless `closed` (the last ring joins the first), then oriented outward.
fn loft(rings: &[Vec<Point3>], closed: bool) -> Mesh {
    let mut m = Mesh::default();
    let n = rings.first().map_or(0, Vec::len);
    let mut idx: Vec<Vec<usize>> = Vec::new();
    for r in rings {
        let start = m.points.len();
        m.points.extend(r.iter().copied());
        idx.push((start..start + n).collect());
    }
    if !closed {
        let mut first = idx[0].clone();
        first.reverse();
        m.faces.push((first, vec![]));
        m.faces.push((idx[idx.len() - 1].clone(), vec![]));
    }
    let pairs = if closed { idx.len() } else { idx.len() - 1 };
    for k in 0..pairs {
        let (a, b) = (&idx[k], &idx[(k + 1) % idx.len()]);
        for i in 0..n {
            let j = (i + 1) % n;
            let quad = [a[i], a[j], b[j], b[i]];
            let pts: Vec<Point3> = quad.iter().map(|q| m.points[*q]).collect();
            if plane_quad_is_flat(&pts) {
                m.faces.push((quad.to_vec(), vec![]));
            } else {
                m.faces.push((vec![a[i], a[j], b[j]], vec![]));
                m.faces.push((vec![a[i], b[j], b[i]], vec![]));
            }
        }
    }
    if m.signed_volume() < 0.0 {
        m.flip();
    }
    m
}

fn point_of(axes: [Axis; 2], w_axis: Axis, uv: Point2, w: f64) -> Point3 {
    let mut c = [0.0; 3];
    c[axes[0].index()] = uv.x;
    c[axes[1].index()] = uv.y;
    c[w_axis.index()] = w;
    Point3::new(c[0], c[1], c[2])
}

/// Points of a 3-point arc from `a` through `m` to `b` (excluding `b`).
fn arc_points(a: Point2, m: Point2, b: Point2) -> Vec<Point2> {
    let d = 2.0 * (a.x * (m.y - b.y) + m.x * (b.y - a.y) + b.x * (a.y - m.y));
    if d.abs() < tol::PARAM_TOL {
        return vec![a];
    }
    let sq = |p: Point2| p.x * p.x + p.y * p.y;
    let cx = (sq(a) * (m.y - b.y) + sq(m) * (b.y - a.y) + sq(b) * (a.y - m.y)) / d;
    let cy = (sq(a) * (b.x - m.x) + sq(m) * (a.x - b.x) + sq(b) * (m.x - a.x)) / d;
    let r = a.distance_to(Point2::new(cx, cy));
    let ang = |p: Point2| (p.y - cy).atan2(p.x - cx);
    let (t0, tm, t1) = (ang(a), ang(m), ang(b));
    let tau = std::f64::consts::TAU;
    let norm = |t: f64| t.rem_euclid(tau);
    // Counter-clockwise sweep from a to b; take it if m lies on it.
    let ccw = norm(t1 - t0);
    let sweep = if norm(tm - t0) < ccw { ccw } else { ccw - tau };
    const SEGMENTS: usize = 8;
    (0..SEGMENTS)
        .map(|i| {
            let t = t0 + sweep * i as f64 / SEGMENTS as f64;
            Point2::new(cx + r * t.cos(), cy + r * t.sin())
        })
        .collect()
}

struct Ctx<'a> {
    planes: &'a BTreeMap<String, (Axis, f64)>,
    values: &'a BTreeMap<String, Evaluated>,
}

impl Ctx<'_> {
    fn profile(&self, f: &FamilyForm, verts: &[ProfileVertex]) -> Result<Vec<Point2>, FamilyError> {
        let normal = f.normal.unwrap_or(Axis::Z);
        let [ua, va] = normal.plane_axes();
        let at = |e: &[Expr; 2]| -> Result<Point2, FamilyError> {
            Ok(Point2::new(
                coord(&e[0], ua, self.planes, self.values)?,
                coord(&e[1], va, self.planes, self.values)?,
            ))
        };
        let mut pts = Vec::new();
        for (i, v) in verts.iter().enumerate() {
            let a = at(v.at())?;
            match v {
                ProfileVertex::Point(_) => pts.push(a),
                ProfileVertex::Arc { through, .. } => {
                    let b = at(verts[(i + 1) % verts.len()].at())?;
                    pts.extend(arc_points(a, at(through)?, b));
                }
            }
        }
        let invalid = |m: String| FamilyError::new(codes::INVALID_PROFILE, m);
        if pts.len() < 3 {
            return Err(invalid(format!(
                "profile of {} has fewer than 3 vertices",
                f.name
            )));
        }
        for i in 0..pts.len() {
            if pts[i].distance_to(pts[(i + 1) % pts.len()]) < tol::SHORT_CURVE_TOL {
                return Err(invalid(format!(
                    "profile of {} has an edge shorter than 0.5 mm",
                    f.name
                )));
            }
        }
        if predicates::points_are_collinear(&pts) {
            return Err(invalid(format!("profile of {} has no area", f.name)));
        }
        if !predicates::polygon_is_simple(&pts) {
            return Err(invalid(format!("profile of {} intersects itself", f.name)));
        }
        Ok(pts)
    }

    /// A symbolic line in the family frame. Zero-length edges are dropped
    /// and a degenerate arc becomes a line.
    fn symbolic_line(&self, l: &SymbolicLine) -> Result<EvaluatedSymbolicLine, FamilyError> {
        let [ua, va] = l.plane.axes();
        let at = |e: &[Expr; 2]| -> Result<Point2, FamilyError> {
            Ok(Point2::new(
                coord(&e[0], ua, self.planes, self.values)?,
                coord(&e[1], va, self.planes, self.values)?,
            ))
        };
        let mut pts = Vec::with_capacity(l.points.len());
        for p in &l.points {
            pts.push((at(p.at())?, p.through().map(at).transpose()?));
        }
        let mut distinct: Vec<Point2> = Vec::new();
        for (p, _) in &pts {
            if distinct
                .iter()
                .all(|q| q.distance_to(*p) >= tol::VERTEX_TOL)
            {
                distinct.push(*p);
            }
        }
        let need = if l.closed { 3 } else { 2 };
        if distinct.len() < need {
            return Err(FamilyError::new(
                codes::EMPTY_FORM,
                format!(
                    "symbolic line {} has fewer than {need} distinct points",
                    l.name
                ),
            ));
        }
        let n = pts.len();
        let count = if l.closed { n } else { n - 1 };
        let mut edges = Vec::with_capacity(count);
        for i in 0..count {
            let a = pts[i].0;
            let (b, through) = pts[(i + 1) % n];
            if a.distance_to(b) < tol::VERTEX_TOL {
                continue;
            }
            let (start, end) = (l.plane.point(a), l.plane.point(b));
            edges.push(match through {
                Some(m) if !arc_is_degenerate(a, m, b) => SymbolicEdge::Arc {
                    start,
                    through: l.plane.point(m),
                    end,
                },
                _ => SymbolicEdge::Line { start, end },
            });
        }
        Ok(EvaluatedSymbolicLine {
            name: l.name.clone(),
            plane: l.plane,
            closed: l.closed,
            dashed: l.dashed,
            edges,
        })
    }

    fn number(&self, e: &Expr, dim: Dim) -> Result<f64, FamilyError> {
        expr_value(e, dim, self.values)
    }

    /// The line where two named planes meet: a point and a direction.
    fn axis_line(&self, names: &[String; 2]) -> Result<(Point3, Vec3), FamilyError> {
        let get = |n: &str| {
            self.planes.get(n).copied().ok_or_else(|| {
                FamilyError::new(
                    codes::UNKNOWN_REFERENCE,
                    format!("{n:?} is not a reference plane"),
                )
            })
        };
        let (a, pa) = get(&names[0])?;
        let (b, pb) = get(&names[1])?;
        if a == b {
            return Err(FamilyError::new(
                codes::INVALID_DEFINITION,
                format!("planes {} and {} are parallel", names[0], names[1]),
            ));
        }
        let mut c = [0.0; 3];
        c[a.index()] = pa;
        c[b.index()] = pb;
        Ok((Point3::new(c[0], c[1], c[2]), a.unit().cross(b.unit())))
    }

    fn build(&self, f: &FamilyForm) -> Result<Mesh, FamilyError> {
        let empty = |m: String| FamilyError::new(codes::EMPTY_FORM, m);
        let normal = f.normal.unwrap_or(Axis::Z);
        let axes = normal.plane_axes();
        let mut mesh = match f.kind {
            FormKind::Extrusion | FormKind::Blend => {
                let w0 = coord(
                    f.start.as_ref().unwrap_or(&Expr::Number(0.0)),
                    normal,
                    self.planes,
                    self.values,
                )?;
                let w1 = coord(
                    f.end.as_ref().unwrap_or(&Expr::Number(0.0)),
                    normal,
                    self.planes,
                    self.values,
                )?;
                if (w1 - w0).abs() < tol::SHORT_CURVE_TOL {
                    return Err(empty(format!("{} is shorter than 0.5 mm", f.name)));
                }
                let bottom = self.profile(f, &f.profile)?;
                let top = if f.kind == FormKind::Blend {
                    let t = self.profile(f, &f.top_profile)?;
                    if t.len() != bottom.len() {
                        return Err(FamilyError::new(
                            codes::INVALID_PROFILE,
                            format!(
                                "the two profiles of blend {} differ in vertex count",
                                f.name
                            ),
                        ));
                    }
                    t
                } else {
                    bottom.clone()
                };
                let ring = |pts: &[Point2], w: f64| -> Vec<Point3> {
                    pts.iter().map(|p| point_of(axes, normal, *p, w)).collect()
                };
                loft(&[ring(&bottom, w0), ring(&top, w1)], false)
            }
            FormKind::Revolve => {
                let profile = self.profile(f, &f.profile)?;
                let axis = f.axis.as_ref().ok_or_else(|| {
                    FamilyError::new(codes::INVALID_DEFINITION, "a revolve needs an axis")
                })?;
                let (o, d) = self.axis_line(axis)?;
                let d = d.normalize().ok_or_else(|| {
                    FamilyError::new(
                        codes::INVALID_DEFINITION,
                        "the revolve axis has no direction",
                    )
                })?;
                let a0 = match &f.start_angle {
                    Some(e) => self.number(e, Dim::ANGLE)?,
                    None => 0.0,
                };
                let a1 = match &f.end_angle {
                    Some(e) => self.number(e, Dim::ANGLE)?,
                    None => std::f64::consts::TAU,
                };
                let sweep = a1 - a0;
                if sweep.abs() < tol::ANGLE_TOL * 1000.0 {
                    return Err(empty(format!("revolve {} turns by no angle", f.name)));
                }
                let full = (sweep.abs() - std::f64::consts::TAU).abs() < tol::ANGLE_TOL * 1000.0
                    || sweep.abs() > std::f64::consts::TAU;
                let base: Vec<Point3> = profile
                    .iter()
                    .map(|p| point_of(axes, normal, *p, 0.0))
                    .collect();
                for p in &base {
                    let r = (*p - o) - d.as_vec() * (*p - o).dot(d.as_vec());
                    if r.length() < tol::SHORT_CURVE_TOL {
                        return Err(FamilyError::new(
                            codes::INVALID_PROFILE,
                            format!("profile of revolve {} touches its axis", f.name),
                        ));
                    }
                }
                let segs =
                    ((sweep.abs() / std::f64::consts::TAU * 24.0).ceil() as usize).clamp(1, 24);
                let (steps, closed) = if full { (24, true) } else { (segs + 1, false) };
                let step = if full {
                    std::f64::consts::TAU / 24.0
                } else {
                    sweep / segs as f64
                };
                let rings: Vec<Vec<Point3>> = (0..steps)
                    .map(|k| {
                        let t = Transform::rotation(o, d, Angle::from_rad(a0 + step * k as f64));
                        base.iter().map(|p| t.apply(*p)).collect()
                    })
                    .collect();
                loft(&rings, closed)
            }
            FormKind::Sweep => {
                let profile = self.profile(f, &f.profile)?;
                let path: Vec<Point3> = f
                    .path
                    .iter()
                    .map(|p| {
                        Ok(Point3::new(
                            coord(&p[0], Axis::X, self.planes, self.values)?,
                            coord(&p[1], Axis::Y, self.planes, self.values)?,
                            coord(&p[2], Axis::Z, self.planes, self.values)?,
                        ))
                    })
                    .collect::<Result<_, FamilyError>>()?;
                sweep_mesh(f, &profile, &path)?
            }
            FormKind::Fixed => {
                let body = f.body.as_ref().ok_or_else(|| {
                    FamilyError::new(codes::INVALID_DEFINITION, "a fixed form needs a body")
                })?;
                mesh_of_body(body)
            }
        };
        if let Some(r) = &f.rotate {
            let (o, d) = self.axis_line(&r.axis)?;
            let d = d.normalize().ok_or_else(|| {
                FamilyError::new(
                    codes::INVALID_DEFINITION,
                    "the rotation axis has no direction",
                )
            })?;
            let a = self.number(&r.angle, Dim::ANGLE)?;
            mesh.transform(&Transform::rotation(o, d, Angle::from_rad(a)));
        }
        Ok(mesh)
    }
}

fn sweep_mesh(f: &FamilyForm, profile: &[Point2], path: &[Point3]) -> Result<Mesh, FamilyError> {
    let empty = |m: String| FamilyError::new(codes::EMPTY_FORM, m);
    let mut dirs: Vec<Vec3> = Vec::new();
    for w in path.windows(2) {
        let d = w[1] - w[0];
        if d.length() < tol::SHORT_CURVE_TOL {
            return Err(empty(format!(
                "a path segment of sweep {} is shorter than 0.5 mm",
                f.name
            )));
        }
        dirs.push(d * (1.0 / d.length()));
    }
    // Profile frame at the start: u horizontal (or X for a vertical path),
    // v = d × u.
    let d0 = dirs[0];
    let up = if d0.is_parallel(Vec3::Z) {
        Vec3::X
    } else {
        Vec3::Z
    };
    let u0 = up.cross(d0);
    let u0 = u0 * (1.0 / u0.length());
    let v0 = d0.cross(u0);
    let start: Vec<Point3> = profile
        .iter()
        .map(|p| path[0] + u0 * p.x + v0 * p.y)
        .collect();
    let mut rings = vec![start.clone()];
    let mut ring = start;
    for i in 1..path.len() {
        let din = dirs[i - 1];
        // Mitre plane at a corner: normal along the bisector; the last
        // ring is square to the last segment.
        let n = if i < dirs.len() {
            let b = din + dirs[i];
            if b.length() < tol::PARAM_TOL {
                return Err(empty(format!("sweep {} turns back on itself", f.name)));
            }
            b * (1.0 / b.length())
        } else {
            din
        };
        let next: Vec<Point3> = ring
            .iter()
            .map(|p| {
                // Move each point along the incoming direction to the plane.
                let t = (path[i] - *p).dot(n) / din.dot(n);
                *p + din * t
            })
            .collect();
        rings.push(next.clone());
        ring = next;
    }
    Ok(loft(&rings, false))
}

fn mesh_of_body(b: &Body) -> Mesh {
    let mut m = Mesh::default();
    let mut index: BTreeMap<VertexId, usize> = BTreeMap::new();
    for (v, p) in b.vertices() {
        index.insert(v, m.points.len());
        m.points.push(p);
    }
    for s in b.face_specs() {
        let map = |l: &[VertexId]| l.iter().filter_map(|v| index.get(v).copied()).collect();
        m.faces
            .push((map(&s.outer), s.holes.iter().map(|h| map(h)).collect()));
    }
    m
}

fn body_of(meshes: &[Mesh]) -> Result<Body, FamilyError> {
    let mut body = Body::default();
    let mut specs = Vec::new();
    for m in meshes {
        let vids: Vec<VertexId> = m.points.iter().map(|p| body.add_vertex(*p)).collect();
        for (o, hs) in &m.faces {
            let mut s = FaceSpec::new(o.iter().map(|i| vids[*i]).collect());
            s.holes = hs
                .iter()
                .map(|h| h.iter().map(|i| vids[*i]).collect())
                .collect();
            specs.push(s);
        }
    }
    let vertices = body.vertex_map();
    body.rebuild(vertices, specs)
        .map_err(|e| FamilyError::new(codes::INVALID_PROFILE, e.to_string()))?;
    Ok(body)
}

// --------------------------------------------------------- regeneration

/// A rectangle host cut in the family frame (mm): X from `x0` to `x1`,
/// Z from `z0` to `z1`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CutRect {
    pub x0: f64,
    pub x1: f64,
    pub z0: f64,
    pub z1: f64,
}

/// The result of [`regenerate_family`], in the family frame.
#[derive(Debug, Clone, PartialEq)]
pub struct FamilyBody {
    /// Solids less voids. Face ids follow the forms in order (start cap,
    /// end cap, then one face per profile edge and segment), so they stay
    /// stable while the family flexes.
    pub body: Body,
    /// Symbolic lines shown at the detail level, in the family frame.
    pub symbolic_lines: Vec<EvaluatedSymbolicLine>,
    /// Evaluated parameters by name.
    pub values: BTreeMap<String, Evaluated>,
    /// Reference plane positions by name (mm along the normal).
    pub planes: BTreeMap<String, (Axis, f64)>,
    /// The rectangle host cut, when the family has one.
    pub cut: Option<CutRect>,
    /// The `forms` host cut: union of its void forms, when it has one.
    pub cut_body: Option<Body>,
    /// Warnings (voids skipped without a kernel).
    pub warnings: Vec<FamilyError>,
}

/// Whether a form or symbolic line shows at `detail` and by its `visible`
/// parameter.
fn shown(
    name: &str,
    levels: &[DetailLevel],
    visible: Option<&str>,
    detail: DetailLevel,
    values: &BTreeMap<String, Evaluated>,
) -> Result<bool, FamilyError> {
    if !levels.is_empty() && !levels.contains(&detail) {
        return Ok(false);
    }
    match visible.map(|v| (v, values.get(v))) {
        None | Some((_, Some(Evaluated::Bool(true)))) => Ok(true),
        Some((_, Some(Evaluated::Bool(false)))) => Ok(false),
        Some((v, _)) => Err(FamilyError::new(
            codes::UNKNOWN_REFERENCE,
            format!("{name} is shown by {v:?}, which is not a yes / no parameter"),
        )),
    }
}

/// Whether the arc from `a` through `m` to `b` is a straight line: `m` on
/// an end or on the line through them, within `VERTEX_TOL`.
fn arc_is_degenerate(a: Point2, m: Point2, b: Point2) -> bool {
    let ab = b - a;
    m.distance_to(a) < tol::VERTEX_TOL
        || m.distance_to(b) < tol::VERTEX_TOL
        || (ab.perp_dot(m - a) / ab.length()).abs() < tol::VERTEX_TOL
}

/// Regenerate a family for one set of values (ADR 0013 §3), pure and
/// deterministic: parameters, planes, forms at `detail`, voids through
/// `kernel` (skipped with one `ferro.kernel.unavailable` warning without
/// one), host cut.
///
/// # Errors
/// `ferro.family.formula_syntax`, `formula_units`, `formula_invalid`,
/// `parameter_cycle`, `plane_cycle`, `unknown_reference`, `invalid_profile`,
/// `empty_form`, `value_out_of_range`, `invalid_definition`.
pub fn regenerate_family(
    def: &FamilyDefinition,
    inputs: &FamilyInputs,
    detail: DetailLevel,
    kernel: Option<&dyn Kernel>,
) -> Result<FamilyBody, FamilyError> {
    def.validate()?;
    let values = evaluate_parameters(def, inputs)?;
    let planes = place_planes(def, &values)?;
    let ctx = Ctx {
        planes: &planes,
        values: &values,
    };
    let mut solids = Vec::new();
    let mut voids: Vec<(&str, Mesh)> = Vec::new();
    for f in &def.forms {
        if !shown(&f.name, &f.detail, f.visible.as_deref(), detail, &values)? {
            continue;
        }
        let m = ctx.build(f)?;
        if f.void {
            voids.push((f.name.as_str(), m));
        } else {
            solids.push(m);
        }
    }
    let mut symbolic_lines = Vec::new();
    for l in &def.symbolic_lines {
        if shown(&l.name, &l.detail, l.visible.as_deref(), detail, &values)? {
            symbolic_lines.push(ctx.symbolic_line(l)?);
        }
    }
    // A Direct family's form is used as is, so its instances share its face and edge ids.
    let mut body = match def.direct_body() {
        Some(b) if solids.len() == 1 => b.clone(),
        _ => body_of(&solids)?,
    };
    let mut warnings = Vec::new();
    let host_cut_forms: Vec<&str> = match &def.host_cut {
        Some(HostCut::Forms { forms }) => forms.iter().map(String::as_str).collect(),
        _ => Vec::new(),
    };
    let own_voids: Vec<&Mesh> = voids
        .iter()
        .filter(|(n, _)| !host_cut_forms.contains(n))
        .map(|(_, m)| m)
        .collect();
    if !own_voids.is_empty() && body.face_count() > 0 {
        match kernel {
            None => warnings.push(FamilyError::new(
                crate::algo::KernelError::unavailable().code,
                format!("{}: voids are skipped without a geometry kernel", def.name),
            )),
            Some(k) => {
                for v in own_voids {
                    let vb = body_of(std::slice::from_ref(v))?;
                    match k.boolean(BooleanOp::Difference, &body, &vb) {
                        Ok(r) => body = r.body,
                        Err(e) => warnings.push(FamilyError::new(e.code, e.message)),
                    }
                }
            }
        }
    }
    let cut = match &def.host_cut {
        Some(HostCut::Rectangle {
            left,
            right,
            bottom,
            top,
        }) => {
            let at = |n: &str| planes.get(n).map(|p| p.1).unwrap_or(0.0);
            let (l, r, b, t) = (at(left), at(right), at(bottom), at(top));
            Some(CutRect {
                x0: l.min(r),
                x1: l.max(r),
                z0: b.min(t),
                z1: b.max(t),
            })
        }
        _ => None,
    };
    let cut_body = if host_cut_forms.is_empty() {
        None
    } else {
        let ms: Vec<Mesh> = voids
            .iter()
            .filter(|(n, _)| host_cut_forms.contains(n))
            .map(|(_, m)| m.clone())
            .collect();
        Some(body_of(&ms)?)
    };
    Ok(FamilyBody {
        body,
        symbolic_lines,
        values,
        planes,
        cut,
        cut_body,
        warnings,
    })
}

/// Cache of local family bodies (ADR 0013 §3), keyed by the definition,
/// the values and the detail level, like `CutCache`. It is not part of
/// the document and never changes a result: instances of one type with the
/// same values are built once.
#[derive(Debug, Default)]
pub struct FamilyCache {
    entries: Mutex<HashMap<String, Result<FamilyBody, FamilyError>>>,
    hits: Mutex<u64>,
}

impl FamilyCache {
    /// An empty cache.
    pub fn new() -> FamilyCache {
        FamilyCache::default()
    }

    /// [`regenerate_family`] through the cache.
    pub fn regenerate(
        &self,
        def: &FamilyDefinition,
        inputs: &FamilyInputs,
        detail: DetailLevel,
        kernel: Option<&dyn Kernel>,
    ) -> Result<FamilyBody, FamilyError> {
        let key = serde_json::to_string(&(
            def,
            &inputs.type_values,
            &inputs.instance_values,
            detail,
            kernel.map(|k| k.name()),
        ))
        .unwrap_or_default();
        if let Ok(map) = self.entries.lock() {
            if let Some(r) = map.get(&key) {
                if let Ok(mut h) = self.hits.lock() {
                    *h += 1;
                }
                return r.clone();
            }
        }
        let r = regenerate_family(def, inputs, detail, kernel);
        if let Ok(mut map) = self.entries.lock() {
            map.insert(key, r.clone());
        }
        r
    }

    /// How many calls were answered from the cache.
    pub fn hits(&self) -> u64 {
        self.hits.lock().map(|h| *h).unwrap_or(0)
    }
}

// ------------------------------------------------------ direct geometry

/// Name of the fixed form that holds a Direct family's solids.
pub const DIRECT_FORM: &str = "Direct";
/// Name of the fixed void form that holds a Direct family's `forms` host cut.
pub const DIRECT_CUT_FORM: &str = "Direct cut";

/// A family whose geometry became Direct ([`make_direct`]).
#[derive(Debug, Clone, PartialEq)]
pub struct DirectFamily {
    /// The definition and catalog, with only fixed forms.
    pub family: Family,
    /// Names of the parameters that drove geometry and were dropped.
    pub dropped: Vec<String>,
}

/// Built-in keys a Direct family keeps even when its forms read them: the
/// placement offset and the material are not shape.
const KEPT_KEYS: [&str; 2] = [keys::OFFSET, keys::MATERIAL];

fn expr_names(e: &Expr, out: &mut BTreeSet<String>) {
    if let Expr::Text(t) = e {
        if let Ok(f) = Formula::parse(t) {
            out.extend(f.names());
        } else {
            out.insert(t.clone());
        }
    }
}

fn form_names(f: &FamilyForm, out: &mut BTreeSet<String>) {
    for v in f.profile.iter().chain(&f.top_profile) {
        for e in v.at() {
            expr_names(e, out);
        }
        if let ProfileVertex::Arc { through, .. } = v {
            for e in through {
                expr_names(e, out);
            }
        }
    }
    for e in [&f.start, &f.end, &f.start_angle, &f.end_angle]
        .into_iter()
        .flatten()
    {
        expr_names(e, out);
    }
    for p in &f.path {
        for e in p {
            expr_names(e, out);
        }
    }
    if let Some(r) = &f.rotate {
        expr_names(&r.angle, out);
    }
    if let Some(v) = &f.visible {
        out.insert(v.clone());
    }
}

fn symbolic_line_names(l: &SymbolicLine, out: &mut BTreeSet<String>) {
    for p in &l.points {
        for e in p.at().iter().chain(p.through().into_iter().flatten()) {
            expr_names(e, out);
        }
    }
    if let Some(v) = &l.visible {
        out.insert(v.clone());
    }
}

/// Symbolic lines with every point a constant (mm) at `values`, as a
/// Direct family keeps them; lines hidden by their `visible` parameter
/// there are left out.
fn frozen_symbolic_lines(
    def: &FamilyDefinition,
    values: &BTreeMap<String, Evaluated>,
    planes: &BTreeMap<String, (Axis, f64)>,
) -> Result<Vec<SymbolicLine>, FamilyError> {
    let mut out = Vec::new();
    for l in &def.symbolic_lines {
        if let Some(v) = &l.visible {
            if matches!(values.get(v), Some(Evaluated::Bool(false))) {
                continue;
            }
        }
        let [ua, va] = l.plane.axes();
        let num = |e: &[Expr; 2]| -> Result<[Expr; 2], FamilyError> {
            Ok([
                Expr::Number(coord(&e[0], ua, planes, values)?),
                Expr::Number(coord(&e[1], va, planes, values)?),
            ])
        };
        let mut points = Vec::with_capacity(l.points.len());
        for p in &l.points {
            points.push(match p {
                SymbolicPoint::Point(at) => SymbolicPoint::Point(num(at)?),
                SymbolicPoint::Arc { at, through } => SymbolicPoint::Arc {
                    at: num(at)?,
                    through: num(through)?,
                },
            });
        }
        out.push(SymbolicLine {
            points,
            visible: None,
            ..l.clone()
        });
    }
    Ok(out)
}

fn mep_names(def: &FamilyDefinition, out: &mut BTreeSet<String>) {
    let Some(m) = &def.mep else { return };
    if let Some(a) = &m.angle {
        out.insert(a.clone());
    }
    for c in &m.connectors {
        for e in &c.origin {
            expr_names(e, out);
        }
        if let super::mep::fitting::ConnectorDirection::InPlane { angle, .. } = &c.direction {
            expr_names(angle, out);
        }
        for s in [&c.size.diameter, &c.size.width, &c.size.height]
            .into_iter()
            .flatten()
        {
            expr_names(&Expr::Text(s.clone()), out);
        }
    }
}

/// `names` and every parameter their formulas read, transitively.
fn with_formula_inputs(def: &FamilyDefinition, names: &mut BTreeSet<String>) {
    let mut todo: Vec<String> = names.iter().cloned().collect();
    while let Some(n) = todo.pop() {
        let Some(f) = def.parameter(&n).and_then(|p| p.formula.as_deref()) else {
            continue;
        };
        for m in Formula::parse(f).map(|f| f.names()).unwrap_or_default() {
            if names.insert(m.clone()) {
                todo.push(m);
            }
        }
    }
}

impl FamilyDefinition {
    /// `true` when the geometry is Direct: every form is a fixed body.
    pub fn is_direct(&self) -> bool {
        !self.forms.is_empty() && self.forms.iter().all(|f| f.kind == FormKind::Fixed)
    }

    /// Width (x) and height (z) of a Direct family's host cut, else of its
    /// solids (mm): the size of a Direct door or window.
    pub fn direct_opening_size(&self) -> Option<(f64, f64)> {
        if !self.is_direct() {
            return None;
        }
        if let Some(HostCut::Rectangle {
            left,
            right,
            bottom,
            top,
        }) = &self.host_cut
        {
            let planes = place_planes(self, &BTreeMap::new()).ok()?;
            let at = |n: &str| planes.get(n).map(|p| p.1);
            let (l, r, b, t) = (at(left)?, at(right)?, at(bottom)?, at(top)?);
            return Some(((r - l).abs(), (t - b).abs()));
        }
        let body = self
            .forms
            .iter()
            .find(|f| f.name == DIRECT_CUT_FORM && f.void)
            .and_then(|f| f.body.as_ref())
            .or_else(|| self.direct_body())?;
        let bb = body.bounding_box()?;
        Some((bb.max.x - bb.min.x, bb.max.z - bb.min.z))
    }

    /// The solids of a Direct family (family frame, mm).
    pub fn direct_body(&self) -> Option<&Body> {
        if !self.is_direct() {
            return None;
        }
        self.forms
            .iter()
            .find(|f| f.name == DIRECT_FORM && !f.void)
            .and_then(|f| f.body.as_ref())
    }

    /// The face of the Direct form an instance face id names: instances of
    /// a Direct family share its form's face ids.
    pub fn direct_face(&self, face: FaceId) -> Option<FaceId> {
        self.direct_body()?.face(face).ok().map(|_| face)
    }

    /// The edge of the Direct form an instance edge id names.
    pub fn direct_edge(&self, edge: EdgeId) -> Option<EdgeId> {
        self.direct_body()?.edge_vertices(edge).map(|_| edge)
    }

    /// Run `edit` on the Direct form's solids (family frame, mm): this
    /// definition with the edited solids and its version raised, and what
    /// `edit` returned. Every instance takes the shape at regeneration.
    ///
    /// # Errors
    /// `ferro.family.not_direct` when the family is not Direct, an empty
    /// result as `ferro.family.invalid_definition`, or `edit`'s own error.
    pub fn edit_direct<T, E: From<FamilyError>>(
        &self,
        edit: impl FnOnce(&mut Body) -> Result<T, E>,
    ) -> Result<(FamilyDefinition, T), E> {
        let mut body = self
            .direct_body()
            .ok_or_else(|| {
                FamilyError::new(codes::NOT_DIRECT, format!("{} is not Direct", self.name))
            })?
            .clone();
        let out = edit(&mut body)?;
        Ok((self.with_direct_body(body)?, out))
    }

    /// This Direct definition with its solids replaced by `body` (family
    /// frame, mm) and its version raised: what Finish saves.
    ///
    /// # Errors
    /// `ferro.family.invalid_definition` when the family is not Direct or
    /// `body` has no face.
    pub fn with_direct_body(&self, body: Body) -> Result<FamilyDefinition, FamilyError> {
        if self.direct_body().is_none() {
            return Err(FamilyError::new(
                codes::INVALID_DEFINITION,
                format!("{} is not a Direct family", self.name),
            ));
        }
        if body.face_count() == 0 {
            return Err(FamilyError::new(
                codes::INVALID_DEFINITION,
                format!("the edited body of {} has no face", self.name),
            ));
        }
        let mut def = self.clone();
        for f in &mut def.forms {
            if f.name == DIRECT_FORM && !f.void {
                f.body = Some(body.clone());
            }
        }
        def.version = def.version.saturating_add(1);
        Ok(def)
    }
}

fn fixed_form(name: &str, body: Body, void: bool) -> FamilyForm {
    FamilyForm {
        name: name.to_string(),
        kind: FormKind::Fixed,
        void,
        normal: None,
        profile: Vec::new(),
        top_profile: Vec::new(),
        start: None,
        end: None,
        axis: None,
        start_angle: None,
        end_angle: None,
        path: Vec::new(),
        body: Some(body),
        material: None,
        visible: None,
        detail: Vec::new(),
        rotate: None,
    }
}

/// Make a family's geometry Direct (ADR 0030 §1, family freeform editing):
/// the shape regenerated for `inputs` (the edited instance's values) at
/// fine detail becomes one fixed form, reference planes keep their
/// positions as constants, and parameters that only drive geometry are
/// dropped from the definition and the catalog. Identity, data parameters,
/// the placement offset and material, and parameters MEP connectors read
/// are kept. A Direct family is
/// returned unchanged.
///
/// # Errors
/// Any regeneration code; `ferro.kernel.unavailable` when the family has
/// voids and no `kernel` is given (they would be lost).
pub fn make_direct(
    family: &Family,
    inputs: &FamilyInputs,
    kernel: Option<&dyn Kernel>,
) -> Result<DirectFamily, FamilyError> {
    let def = &family.family;
    if def.is_direct() {
        return Ok(DirectFamily {
            family: family.clone(),
            dropped: Vec::new(),
        });
    }
    let regen = regenerate_family(def, inputs, DetailLevel::Fine, kernel)?;
    if let Some(w) = regen.warnings.into_iter().next() {
        return Err(w);
    }
    if regen.body.face_count() == 0 {
        return Err(FamilyError::new(
            codes::EMPTY_FORM,
            format!("{} has no geometry to keep", def.name),
        ));
    }
    let mut geometry = BTreeSet::new();
    for p in &def.reference_planes {
        expr_names(&p.value, &mut geometry);
    }
    for f in &def.forms {
        form_names(f, &mut geometry);
    }
    for l in &def.symbolic_lines {
        symbolic_line_names(l, &mut geometry);
    }
    with_formula_inputs(def, &mut geometry);
    let mut kept: BTreeSet<String> = def
        .parameters
        .iter()
        .filter(|p| !geometry.contains(&p.name) || KEPT_KEYS.contains(&p.key.as_str()))
        .map(|p| p.name.clone())
        .collect();
    mep_names(def, &mut kept);
    with_formula_inputs(def, &mut kept);
    let dropped: Vec<String> = def
        .parameters
        .iter()
        .filter(|p| !kept.contains(&p.name))
        .map(|p| p.name.clone())
        .collect();

    let mut out = def.clone();
    out.parameters.retain(|p| kept.contains(&p.name));
    for p in &mut out.reference_planes {
        let (axis, pos) = regen
            .planes
            .get(&p.name)
            .copied()
            .unwrap_or((p.normal, 0.0));
        p.from = axis.origin_plane().to_string();
        p.value = Expr::Number(pos);
        p.equal = None;
    }
    let mut forms = vec![fixed_form(DIRECT_FORM, regen.body, false)];
    if let Some(cut) = regen.cut_body {
        forms.push(fixed_form(DIRECT_CUT_FORM, cut, true));
        out.host_cut = Some(HostCut::Forms {
            forms: vec![DIRECT_CUT_FORM.to_string()],
        });
    }
    out.forms = forms;
    out.symbolic_lines = frozen_symbolic_lines(def, &regen.values, &regen.planes)?;
    out.version = out.version.saturating_add(1);
    out.validate()?;
    let catalog = family
        .catalog
        .iter()
        .map(|t| CatalogType {
            name: t.name.clone(),
            values: t
                .values
                .iter()
                .filter(|(k, _)| kept.contains(*k))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        })
        .collect();
    Ok(DirectFamily {
        family: Family {
            family: out,
            catalog,
        },
        dropped,
    })
}

// ----------------------------------------------------------- built-ins

/// The built-in *Basic Door* (ADR 0013 §8), the same file as
/// `library/standard/doors/basic_door.ffa`.
pub const BASIC_DOOR_FFA: &str = include_str!("../../../../library/standard/doors/basic_door.ffa");
/// The built-in *Basic Window*, the same file as
/// `library/standard/windows/basic_window.ffa`.
pub const BASIC_WINDOW_FFA: &str =
    include_str!("../../../../library/standard/windows/basic_window.ffa");

/// The bundled doors and windows compiled in, as `(folder, name, .ffa text)`
/// of `library/standard/<folder>/<name>.ffa`.
pub const BUILTIN_DOORS_WINDOWS: [(&str, &str, &str); 7] = [
    ("doors", "basic_door", BASIC_DOOR_FFA),
    (
        "doors",
        "double_swing_door",
        include_str!("../../../../library/standard/doors/double_swing_door.ffa"),
    ),
    (
        "doors",
        "sliding_door",
        include_str!("../../../../library/standard/doors/sliding_door.ffa"),
    ),
    ("windows", "basic_window", BASIC_WINDOW_FFA),
    (
        "windows",
        "fixed_window",
        include_str!("../../../../library/standard/windows/fixed_window.ffa"),
    ),
    (
        "windows",
        "casement_window",
        include_str!("../../../../library/standard/windows/casement_window.ffa"),
    ),
    (
        "windows",
        "sliding_window",
        include_str!("../../../../library/standard/windows/sliding_window.ffa"),
    ),
];

/// The bundled furniture compiled in, from beds and tables to utility objects.
/// Each is `(name, .ffa text)` of `library/standard/furniture/<name>.ffa`.
pub const BUILTIN_FURNITURE: [(&str, &str); 94] = [
    (
        "bed",
        include_str!("../../../../library/standard/furniture/bed.ffa"),
    ),
    (
        "sofa",
        include_str!("../../../../library/standard/furniture/sofa.ffa"),
    ),
    (
        "dining_table",
        include_str!("../../../../library/standard/furniture/dining_table.ffa"),
    ),
    (
        "desk",
        include_str!("../../../../library/standard/furniture/desk.ffa"),
    ),
    (
        "wardrobe",
        include_str!("../../../../library/standard/furniture/wardrobe.ffa"),
    ),
    (
        "bookcase",
        include_str!("../../../../library/standard/furniture/bookcase.ffa"),
    ),
    (
        "round_dining_table",
        include_str!("../../../../library/standard/furniture/round_dining_table.ffa"),
    ),
    (
        "trestle_table",
        include_str!("../../../../library/standard/furniture/trestle_table.ffa"),
    ),
    (
        "coffee_table",
        include_str!("../../../../library/standard/furniture/coffee_table.ffa"),
    ),
    (
        "coffee_table_round",
        include_str!("../../../../library/standard/furniture/coffee_table_round.ffa"),
    ),
    (
        "coffee_table_shelf",
        include_str!("../../../../library/standard/furniture/coffee_table_shelf.ffa"),
    ),
    (
        "side_table",
        include_str!("../../../../library/standard/furniture/side_table.ffa"),
    ),
    (
        "side_table_round",
        include_str!("../../../../library/standard/furniture/side_table_round.ffa"),
    ),
    (
        "nightstand",
        include_str!("../../../../library/standard/furniture/nightstand.ffa"),
    ),
    (
        "nightstand_open",
        include_str!("../../../../library/standard/furniture/nightstand_open.ffa"),
    ),
    (
        "writing_desk",
        include_str!("../../../../library/standard/furniture/writing_desk.ffa"),
    ),
    (
        "l_desk",
        include_str!("../../../../library/standard/furniture/l_desk.ffa"),
    ),
    (
        "conference_table",
        include_str!("../../../../library/standard/furniture/conference_table.ffa"),
    ),
    (
        "conference_table_racetrack",
        include_str!("../../../../library/standard/furniture/conference_table_racetrack.ffa"),
    ),
    (
        "conference_table_round",
        include_str!("../../../../library/standard/furniture/conference_table_round.ffa"),
    ),
    (
        "outdoor_table",
        include_str!("../../../../library/standard/furniture/outdoor_table.ffa"),
    ),
    (
        "bistro_table",
        include_str!("../../../../library/standard/furniture/bistro_table.ffa"),
    ),
    (
        "childrens_table",
        include_str!("../../../../library/standard/furniture/childrens_table.ffa"),
    ),
    (
        "changing_table",
        include_str!("../../../../library/standard/furniture/changing_table.ffa"),
    ),
    (
        "display_table",
        include_str!("../../../../library/standard/furniture/display_table.ffa"),
    ),
    (
        "platform_bed",
        include_str!("../../../../library/standard/furniture/platform_bed.ffa"),
    ),
    (
        "upholstered_bed",
        include_str!("../../../../library/standard/furniture/upholstered_bed.ffa"),
    ),
    (
        "bunk_bed",
        include_str!("../../../../library/standard/furniture/bunk_bed.ffa"),
    ),
    (
        "loft_bed",
        include_str!("../../../../library/standard/furniture/loft_bed.ffa"),
    ),
    (
        "crib",
        include_str!("../../../../library/standard/furniture/crib.ffa"),
    ),
    (
        "toddler_bed",
        include_str!("../../../../library/standard/furniture/toddler_bed.ffa"),
    ),
    (
        "daybed",
        include_str!("../../../../library/standard/furniture/daybed.ffa"),
    ),
    (
        "sofa_bed",
        include_str!("../../../../library/standard/furniture/sofa_bed.ffa"),
    ),
    (
        "headboard",
        include_str!("../../../../library/standard/furniture/headboard.ffa"),
    ),
    (
        "divan",
        include_str!("../../../../library/standard/furniture/divan.ffa"),
    ),
    (
        "ladder_bookcase",
        include_str!("../../../../library/standard/furniture/ladder_bookcase.ffa"),
    ),
    (
        "cube_storage",
        include_str!("../../../../library/standard/furniture/cube_storage.ffa"),
    ),
    (
        "shoe_rack",
        include_str!("../../../../library/standard/furniture/shoe_rack.ffa"),
    ),
    (
        "three_door_wardrobe",
        include_str!("../../../../library/standard/furniture/three_door_wardrobe.ffa"),
    ),
    (
        "sliding_wardrobe",
        include_str!("../../../../library/standard/furniture/sliding_wardrobe.ffa"),
    ),
    (
        "dresser",
        include_str!("../../../../library/standard/furniture/dresser.ffa"),
    ),
    (
        "tall_chest",
        include_str!("../../../../library/standard/furniture/tall_chest.ffa"),
    ),
    (
        "sideboard",
        include_str!("../../../../library/standard/furniture/sideboard.ffa"),
    ),
    (
        "tv_stand",
        include_str!("../../../../library/standard/furniture/tv_stand.ffa"),
    ),
    (
        "entertainment_center",
        include_str!("../../../../library/standard/furniture/entertainment_center.ffa"),
    ),
    (
        "display_cabinet",
        include_str!("../../../../library/standard/furniture/display_cabinet.ffa"),
    ),
    (
        "file_cabinet",
        include_str!("../../../../library/standard/furniture/file_cabinet.ffa"),
    ),
    (
        "lateral_file_cabinet",
        include_str!("../../../../library/standard/furniture/lateral_file_cabinet.ffa"),
    ),
    (
        "storage_cabinet",
        include_str!("../../../../library/standard/furniture/storage_cabinet.ffa"),
    ),
    (
        "pantry_cabinet",
        include_str!("../../../../library/standard/furniture/pantry_cabinet.ffa"),
    ),
    (
        "kitchen_cart",
        include_str!("../../../../library/standard/furniture/kitchen_cart.ffa"),
    ),
    (
        "jewellery_armoire",
        include_str!("../../../../library/standard/furniture/jewellery_armoire.ffa"),
    ),
    (
        "hall_tree",
        include_str!("../../../../library/standard/furniture/hall_tree.ffa"),
    ),
    (
        "coat_stand",
        include_str!("../../../../library/standard/furniture/coat_stand.ffa"),
    ),
    (
        "makeup_vanity",
        include_str!("../../../../library/standard/furniture/makeup_vanity.ffa"),
    ),
    (
        "toy_storage",
        include_str!("../../../../library/standard/furniture/toy_storage.ffa"),
    ),
    (
        "planter_box",
        include_str!("../../../../library/standard/furniture/planter_box.ffa"),
    ),
    (
        "loveseat",
        include_str!("../../../../library/standard/furniture/loveseat.ffa"),
    ),
    (
        "armchair",
        include_str!("../../../../library/standard/furniture/armchair.ffa"),
    ),
    (
        "club_chair",
        include_str!("../../../../library/standard/furniture/club_chair.ffa"),
    ),
    (
        "recliner",
        include_str!("../../../../library/standard/furniture/recliner.ffa"),
    ),
    (
        "modular_sofa_armless",
        include_str!("../../../../library/standard/furniture/modular_sofa_armless.ffa"),
    ),
    (
        "modular_sofa_one_arm",
        include_str!("../../../../library/standard/furniture/modular_sofa_one_arm.ffa"),
    ),
    (
        "modular_sofa_corner",
        include_str!("../../../../library/standard/furniture/modular_sofa_corner.ffa"),
    ),
    (
        "sectional_sofa",
        include_str!("../../../../library/standard/furniture/sectional_sofa.ffa"),
    ),
    (
        "chaise_longue",
        include_str!("../../../../library/standard/furniture/chaise_longue.ffa"),
    ),
    (
        "dining_chair",
        include_str!("../../../../library/standard/furniture/dining_chair.ffa"),
    ),
    (
        "dining_armchair",
        include_str!("../../../../library/standard/furniture/dining_armchair.ffa"),
    ),
    (
        "office_task_chair",
        include_str!("../../../../library/standard/furniture/office_task_chair.ffa"),
    ),
    (
        "rocking_chair",
        include_str!("../../../../library/standard/furniture/rocking_chair.ffa"),
    ),
    (
        "outdoor_lounge_chair",
        include_str!("../../../../library/standard/furniture/outdoor_lounge_chair.ffa"),
    ),
    (
        "bar_stool",
        include_str!("../../../../library/standard/furniture/bar_stool.ffa"),
    ),
    (
        "counter_stool",
        include_str!("../../../../library/standard/furniture/counter_stool.ffa"),
    ),
    (
        "low_stool",
        include_str!("../../../../library/standard/furniture/low_stool.ffa"),
    ),
    (
        "bench",
        include_str!("../../../../library/standard/furniture/bench.ffa"),
    ),
    (
        "bench_with_back",
        include_str!("../../../../library/standard/furniture/bench_with_back.ffa"),
    ),
    (
        "outdoor_bench",
        include_str!("../../../../library/standard/furniture/outdoor_bench.ffa"),
    ),
    (
        "ottoman",
        include_str!("../../../../library/standard/furniture/ottoman.ffa"),
    ),
    (
        "round_pouf",
        include_str!("../../../../library/standard/furniture/round_pouf.ffa"),
    ),
    (
        "trash_can_round_pedal",
        include_str!("../../../../library/standard/furniture/trash_can_round_pedal.ffa"),
    ),
    (
        "trash_can_round_swing",
        include_str!("../../../../library/standard/furniture/trash_can_round_swing.ffa"),
    ),
    (
        "trash_can_rect_pedal",
        include_str!("../../../../library/standard/furniture/trash_can_rect_pedal.ffa"),
    ),
    (
        "bath_mat",
        include_str!("../../../../library/standard/furniture/bath_mat.ffa"),
    ),
    (
        "soap_dispenser",
        include_str!("../../../../library/standard/furniture/soap_dispenser.ffa"),
    ),
    (
        "tumbler",
        include_str!("../../../../library/standard/furniture/tumbler.ffa"),
    ),
    (
        "towel_stand",
        include_str!("../../../../library/standard/furniture/towel_stand.ffa"),
    ),
    (
        "clothes_rack",
        include_str!("../../../../library/standard/furniture/clothes_rack.ffa"),
    ),
    (
        "drying_rack",
        include_str!("../../../../library/standard/furniture/drying_rack.ffa"),
    ),
    (
        "floor_mirror",
        include_str!("../../../../library/standard/furniture/floor_mirror.ffa"),
    ),
    (
        "plant_stand_tiered",
        include_str!("../../../../library/standard/furniture/plant_stand_tiered.ffa"),
    ),
    (
        "display_pedestal",
        include_str!("../../../../library/standard/furniture/display_pedestal.ffa"),
    ),
    (
        "valet_stand",
        include_str!("../../../../library/standard/furniture/valet_stand.ffa"),
    ),
    (
        "patio_umbrella",
        include_str!("../../../../library/standard/furniture/patio_umbrella.ffa"),
    ),
    (
        "storage_box",
        include_str!("../../../../library/standard/furniture/storage_box.ffa"),
    ),
];

/// The bundled casework compiled in, as `(name, .ffa text)` of
/// `library/standard/casework/<name>.ffa`.
pub const BUILTIN_CASEWORK: [(&str, &str); 5] = [
    (
        "base_cabinet",
        include_str!("../../../../library/standard/casework/base_cabinet.ffa"),
    ),
    (
        "wall_cabinet",
        include_str!("../../../../library/standard/casework/wall_cabinet.ffa"),
    ),
    (
        "tall_cabinet",
        include_str!("../../../../library/standard/casework/tall_cabinet.ffa"),
    ),
    (
        "drawer_base",
        include_str!("../../../../library/standard/casework/drawer_base.ffa"),
    ),
    (
        "sink_base",
        include_str!("../../../../library/standard/casework/sink_base.ffa"),
    ),
];

/// The bundled decor and tableware compiled in, as `(name, .ffa text)` of
/// `library/standard/decor/<name>.ffa`.
pub const BUILTIN_DECOR: [(&str, &str); 41] = [
    (
        "bottle_vase",
        include_str!("../../../../library/standard/decor/bottle_vase.ffa"),
    ),
    (
        "globe_vase",
        include_str!("../../../../library/standard/decor/globe_vase.ffa"),
    ),
    (
        "cylinder_vase",
        include_str!("../../../../library/standard/decor/cylinder_vase.ffa"),
    ),
    (
        "trumpet_vase",
        include_str!("../../../../library/standard/decor/trumpet_vase.ffa"),
    ),
    (
        "amphora_vase",
        include_str!("../../../../library/standard/decor/amphora_vase.ffa"),
    ),
    (
        "floor_vase",
        include_str!("../../../../library/standard/decor/floor_vase.ffa"),
    ),
    (
        "plant_pot_round",
        include_str!("../../../../library/standard/decor/plant_pot_round.ffa"),
    ),
    (
        "plant_pot_square",
        include_str!("../../../../library/standard/decor/plant_pot_square.ffa"),
    ),
    (
        "picture_frame",
        include_str!("../../../../library/standard/decor/picture_frame.ffa"),
    ),
    (
        "wall_mirror",
        include_str!("../../../../library/standard/decor/wall_mirror.ffa"),
    ),
    (
        "round_wall_mirror",
        include_str!("../../../../library/standard/decor/round_wall_mirror.ffa"),
    ),
    (
        "arched_wall_mirror",
        include_str!("../../../../library/standard/decor/arched_wall_mirror.ffa"),
    ),
    (
        "wall_clock",
        include_str!("../../../../library/standard/decor/wall_clock.ffa"),
    ),
    (
        "table_mirror",
        include_str!("../../../../library/standard/decor/table_mirror.ffa"),
    ),
    (
        "plate",
        include_str!("../../../../library/standard/decor/plate.ffa"),
    ),
    (
        "soup_plate",
        include_str!("../../../../library/standard/decor/soup_plate.ffa"),
    ),
    (
        "bowl",
        include_str!("../../../../library/standard/decor/bowl.ffa"),
    ),
    (
        "serving_bowl",
        include_str!("../../../../library/standard/decor/serving_bowl.ffa"),
    ),
    (
        "salad_bowl",
        include_str!("../../../../library/standard/decor/salad_bowl.ffa"),
    ),
    (
        "mug",
        include_str!("../../../../library/standard/decor/mug.ffa"),
    ),
    (
        "cup_and_saucer",
        include_str!("../../../../library/standard/decor/cup_and_saucer.ffa"),
    ),
    (
        "drinking_glass",
        include_str!("../../../../library/standard/decor/drinking_glass.ffa"),
    ),
    (
        "wine_glass",
        include_str!("../../../../library/standard/decor/wine_glass.ffa"),
    ),
    (
        "beer_glass",
        include_str!("../../../../library/standard/decor/beer_glass.ffa"),
    ),
    (
        "cocktail_glass",
        include_str!("../../../../library/standard/decor/cocktail_glass.ffa"),
    ),
    (
        "carafe",
        include_str!("../../../../library/standard/decor/carafe.ffa"),
    ),
    (
        "pitcher",
        include_str!("../../../../library/standard/decor/pitcher.ffa"),
    ),
    (
        "teapot",
        include_str!("../../../../library/standard/decor/teapot.ffa"),
    ),
    (
        "kettle",
        include_str!("../../../../library/standard/decor/kettle.ffa"),
    ),
    (
        "cooking_pot",
        include_str!("../../../../library/standard/decor/cooking_pot.ffa"),
    ),
    (
        "frying_pan",
        include_str!("../../../../library/standard/decor/frying_pan.ffa"),
    ),
    (
        "baking_dish",
        include_str!("../../../../library/standard/decor/baking_dish.ffa"),
    ),
    (
        "cutting_board",
        include_str!("../../../../library/standard/decor/cutting_board.ffa"),
    ),
    (
        "knife_block",
        include_str!("../../../../library/standard/decor/knife_block.ffa"),
    ),
    (
        "serving_tray",
        include_str!("../../../../library/standard/decor/serving_tray.ffa"),
    ),
    (
        "storage_jar",
        include_str!("../../../../library/standard/decor/storage_jar.ffa"),
    ),
    (
        "food_container",
        include_str!("../../../../library/standard/decor/food_container.ffa"),
    ),
    (
        "dish_rack",
        include_str!("../../../../library/standard/decor/dish_rack.ffa"),
    ),
    (
        "paper_towel_holder",
        include_str!("../../../../library/standard/decor/paper_towel_holder.ffa"),
    ),
    (
        "napkin_holder",
        include_str!("../../../../library/standard/decor/napkin_holder.ffa"),
    ),
    (
        "placemat",
        include_str!("../../../../library/standard/decor/placemat.ffa"),
    ),
];

/// The bundled MEP accessories compiled in, as `(folder, name, .ffa text)`
/// of `library/standard/mep/<folder>/<name>.ffa`.
pub const BUILTIN_ACCESSORIES: [(&str, &str, &str); 4] = [
    (
        "pipe_accessories",
        "gate_valve",
        include_str!("../../../../library/standard/mep/pipe_accessories/gate_valve.ffa"),
    ),
    (
        "pipe_accessories",
        "ball_valve",
        include_str!("../../../../library/standard/mep/pipe_accessories/ball_valve.ffa"),
    ),
    (
        "duct_accessories",
        "round_volume_damper",
        include_str!("../../../../library/standard/mep/duct_accessories/round_volume_damper.ffa"),
    ),
    (
        "duct_accessories",
        "rectangular_volume_damper",
        include_str!(
            "../../../../library/standard/mep/duct_accessories/rectangular_volume_damper.ffa"
        ),
    ),
];

/// The bundled MEP terminals and plumbing fixtures compiled in, as
/// `(folder, name, .ffa text)` of `library/standard/<folder>/<name>.ffa`.
pub const BUILTIN_MEP_TERMINALS: [(&str, &str, &str); 7] = [
    (
        "mep/air_terminals",
        "supply_diffuser",
        include_str!("../../../../library/standard/mep/air_terminals/supply_diffuser.ffa"),
    ),
    (
        "mep/air_terminals",
        "return_grille",
        include_str!("../../../../library/standard/mep/air_terminals/return_grille.ffa"),
    ),
    (
        "mep/sprinklers",
        "pendent_sprinkler",
        include_str!("../../../../library/standard/mep/sprinklers/pendent_sprinkler.ffa"),
    ),
    (
        "mep/sprinklers",
        "upright_sprinkler",
        include_str!("../../../../library/standard/mep/sprinklers/upright_sprinkler.ffa"),
    ),
    (
        "plumbing",
        "sink",
        include_str!("../../../../library/standard/plumbing/sink.ffa"),
    ),
    (
        "plumbing",
        "wc",
        include_str!("../../../../library/standard/plumbing/wc.ffa"),
    ),
    (
        "plumbing",
        "floor_drain",
        include_str!("../../../../library/standard/plumbing/floor_drain.ffa"),
    ),
];

/// The bundled MEP equipment and lighting fixtures compiled in, as
/// `(folder, name, .ffa text)` of `library/standard/<folder>/<name>.ffa`.
pub const BUILTIN_MEP_EQUIPMENT: [(&str, &str, &str); 4] = [
    (
        "mep/mechanical_equipment",
        "fan_coil_unit",
        include_str!("../../../../library/standard/mep/mechanical_equipment/fan_coil_unit.ffa"),
    ),
    (
        "mep/mechanical_equipment",
        "air_handling_unit",
        include_str!("../../../../library/standard/mep/mechanical_equipment/air_handling_unit.ffa"),
    ),
    (
        "mep/lighting_fixtures",
        "recessed_panel_light",
        include_str!("../../../../library/standard/mep/lighting_fixtures/recessed_panel_light.ffa"),
    ),
    (
        "mep/electrical_equipment",
        "panel_board",
        include_str!("../../../../library/standard/mep/electrical_equipment/panel_board.ffa"),
    ),
];

/// The Vietnam pack compiled in (D-67), as `(folder, name, .ffa text)` of
/// `library/vn/<folder>/<name>.ffa`.
pub const BUILTIN_VN_PACK: [(&str, &str, &str); 6] = [
    (
        "doors",
        "single_door",
        include_str!("../../../../library/vn/doors/single_door.ffa"),
    ),
    (
        "doors",
        "double_swing_door",
        include_str!("../../../../library/vn/doors/double_swing_door.ffa"),
    ),
    (
        "doors",
        "sliding_door",
        include_str!("../../../../library/vn/doors/sliding_door.ffa"),
    ),
    (
        "windows",
        "fixed_window",
        include_str!("../../../../library/vn/windows/fixed_window.ffa"),
    ),
    (
        "windows",
        "casement_window",
        include_str!("../../../../library/vn/windows/casement_window.ffa"),
    ),
    (
        "windows",
        "sliding_window",
        include_str!("../../../../library/vn/windows/sliding_window.ffa"),
    ),
];

/// A built-in family package parsed from its `.ffa` text; `None` only if
/// the compiled-in text is broken (a test guards it).
pub fn builtin(text: &str) -> Option<FamilyPackage> {
    serde_json::from_str(text).ok()
}

/// The built-in Basic Door.
pub fn basic_door() -> Option<FamilyPackage> {
    builtin(BASIC_DOOR_FFA)
}

/// The built-in Basic Window.
pub fn basic_window() -> Option<FamilyPackage> {
    builtin(BASIC_WINDOW_FFA)
}

/// Name of the type of a built-in door or window of this size, e.g.
/// `900 × 2100` (mm, rounded to 0.1 mm).
pub fn size_type_name(width: f64, height: f64) -> String {
    let f = |v: f64| crate::math::format_number((v * 10.0).round() / 10.0);
    format!("{} × {}", f(width), f(height))
}

/// The world transform of a placement: origin, hand direction (local X)
/// and up (local Z) with the flips applied.
pub fn location_transform(
    origin: Point3,
    hand: Vec3,
    up: UnitVec3,
    flip_hand: bool,
    flip_facing: bool,
) -> Transform {
    let z = up.as_vec();
    let x = hand - z * hand.dot(z);
    let x = if x.length() < tol::PARAM_TOL {
        Vec3::X
    } else {
        x * (1.0 / x.length())
    };
    let y = z.cross(x);
    Transform {
        basis_x: if flip_hand { -x } else { x },
        basis_y: if flip_facing { -y } else { y },
        basis_z: z,
        origin: origin.to_vec(),
    }
}

#[cfg(test)]
#[path = "family_tests.rs"]
mod tests;
