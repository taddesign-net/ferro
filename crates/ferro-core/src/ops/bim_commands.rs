//! Milestone 2 commands: materials, system family types, walls, floors and
//! hosted openings (D-41, D-70, D-73). Lengths in mm; each `NAME` is also the
//! MCP tool name.

use super::commands::{Command, CommandOutput};
use super::family_commands::{
    CreateFamilyType, HostArgument, LoadFamily, PlaceFamilyInstance, ReloadValues,
};
use super::{CommandError, Transaction};
use crate::geom::{Arc, Curve, Line};
use crate::math::QuantitySpec;
use crate::math::{tol, Length, Point2, Point3, Vec2, Vec3};
use crate::model::bim::{
    CompoundLayer, CompoundStructure, Floor, FloorType, LayerFunction, LocationLine, OpeningKind,
    Wall, WallJoin, WallTop, WallType,
};
use crate::model::family::{self, FamilyValue};
use crate::model::generate::{self, WallLayout};
use crate::model::opening::{self, OpeningSize};
use crate::model::{family_type, Category, Element, ElementBody, ElementId, ParamValue};
use crate::topo::FaceId;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

/// Name of the wall type created on demand when none is given.
pub const DEFAULT_WALL_TYPE: &str = "Generic - 200mm";
/// Name of the floor type created on demand when none is given.
pub const DEFAULT_FLOOR_TYPE: &str = "Generic - 200mm";
/// Default unconnected wall height (mm).
pub const DEFAULT_WALL_HEIGHT: f64 = 3000.0;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn flat(p: Point3) -> Point3 {
    Point3::new(p.x, p.y, 0.0)
}

/// Parse `#rrggbb` / `rrggbb` into linear-ish 0..1 sRGB components.
pub fn parse_color(s: &str) -> Option<[f32; 3]> {
    let h = s.trim().trim_start_matches('#');
    if h.len() != 6 || !h.is_ascii() {
        return None;
    }
    let c = |i: usize| {
        u8::from_str_radix(&h[i..i + 2], 16)
            .ok()
            .map(|v| v as f32 / 255.0)
    };
    Some([c(0)?, c(2)?, c(4)?])
}

pub(super) fn check_unique_name(
    tx: &Transaction,
    name: &str,
    same_kind: impl Fn(&Element) -> bool,
) -> Result<(), CommandError> {
    if tx
        .doc()
        .elements()
        .any(|e| same_kind(e) && e.name.as_deref() == Some(name))
    {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{name:?} already exists"),
        ));
    }
    Ok(())
}

// --------------------------------------------------------------- materials

pub use super::material_commands::{CreateMaterial, SetMaterial};

// ------------------------------------------------------------------- types

pub(super) fn structure(
    tx: &Transaction,
    layers: &Option<Vec<CompoundLayer>>,
    thickness: Option<Length>,
    material: Option<ElementId>,
) -> Result<CompoundStructure, CommandError> {
    let st = match (layers, thickness) {
        (Some(l), _) if !l.is_empty() => CompoundStructure { layers: l.clone() },
        (_, Some(t)) => CompoundStructure {
            layers: vec![CompoundLayer {
                function: LayerFunction::Structure,
                thickness: t,
                material,
            }],
        },
        _ => {
            return Err(err(
                "ferro.model.invalid_structure",
                "give either layers or a thickness",
            ))
        }
    };
    for l in &st.layers {
        if !l.thickness.mm().is_finite() || l.thickness.mm() < 0.0 {
            return Err(err(
                "ferro.model.invalid_structure",
                "layer thickness cannot be negative",
            ));
        }
        if let Some(m) = l.material {
            if !matches!(tx.element(m)?.body, ElementBody::Material(_)) {
                return Err(err(
                    "ferro.model.not_a_material",
                    format!("{m} is not a material"),
                )
                .on(m));
            }
        }
    }
    if st.thickness() < tol::SHORT_CURVE_TOL {
        return Err(err(
            "ferro.model.invalid_structure",
            "total thickness must be at least 0.5 mm",
        ));
    }
    Ok(st)
}

/// Create a wall type: one layer of `thickness`, or explicit `layers` listed
/// from the exterior to the interior face.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateWallType {
    pub name: String,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub layers: Option<Vec<CompoundLayer>>,
}

impl Command for CreateWallType {
    const NAME: &'static str = "create_wall_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_unique_name(tx, &self.name, |e| {
            matches!(e.body, ElementBody::WallType(_))
        })?;
        let st = structure(tx, &self.layers, self.thickness, self.material)?;
        let id = tx.create(
            Category::Walls,
            Some(self.name.clone()),
            None,
            ElementBody::WallType(WallType { structure: st }),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Create a floor type (layers from top to bottom).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFloorType {
    pub name: String,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub layers: Option<Vec<CompoundLayer>>,
}

impl Command for CreateFloorType {
    const NAME: &'static str = "create_floor_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_unique_name(tx, &self.name, |e| {
            matches!(e.body, ElementBody::FloorType(_))
        })?;
        let st = structure(tx, &self.layers, self.thickness, self.material)?;
        let id = tx.create(
            Category::Floors,
            Some(self.name.clone()),
            None,
            ElementBody::FloorType(FloorType { structure: st }),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Shared body of `set_wall_type` / `set_floor_type`: checks the kind,
/// builds the new structure and name, and edits the type in place.
#[allow(clippy::too_many_arguments)]
fn set_type(
    tx: &mut Transaction,
    type_id: ElementId,
    floor: bool,
    name: &Option<String>,
    thickness: Option<Length>,
    material: Option<ElementId>,
    layers: &Option<Vec<CompoundLayer>>,
) -> Result<CommandOutput, CommandError> {
    let (what, is_kind): (&str, fn(&Element) -> bool) = if floor {
        ("floor type", |e| {
            matches!(e.body, ElementBody::FloorType(_))
        })
    } else {
        ("wall type", |e| matches!(e.body, ElementBody::WallType(_)))
    };
    set_system_type(
        tx, type_id, what, is_kind, name, thickness, material, layers,
    )
}

/// Shared body of every `set_<noun>_type` (ADR 0018): checks the kind with
/// `is_kind`, builds the new structure and name, and edits the type in
/// place. `what` names the kind in messages.
#[allow(clippy::too_many_arguments)]
pub(super) fn set_system_type(
    tx: &mut Transaction,
    type_id: ElementId,
    what: &str,
    is_kind: fn(&Element) -> bool,
    name: &Option<String>,
    thickness: Option<Length>,
    material: Option<ElementId>,
    layers: &Option<Vec<CompoundLayer>>,
) -> Result<CommandOutput, CommandError> {
    if !is_kind(tx.element(type_id)?) {
        return Err(err(
            "ferro.model.wrong_type",
            format!("{type_id} is not a {what}"),
        )
        .on(type_id));
    }
    let invalid = |msg: &str| err("ferro.model.invalid_structure", msg.to_string()).on(type_id);
    let st = match (layers, thickness) {
        (Some(_), Some(_)) => return Err(invalid("give either layers or a thickness, not both")),
        (Some(l), None) if l.is_empty() => return Err(invalid("a type needs at least one layer")),
        (Some(_), None) => Some(structure(tx, layers, None, None)?),
        (None, Some(t)) => Some(structure(tx, &None, Some(t), material)?),
        (None, None) if material.is_some() => {
            return Err(invalid(
                "material goes with thickness (one layer); give layers to set layer materials",
            ))
        }
        (None, None) => None,
    };
    let name = match name {
        Some(n) if n.trim().is_empty() => {
            return Err(
                err("ferro.model.invalid_name", format!("a {what} needs a name")).on(type_id),
            )
        }
        Some(n) => {
            let taken = tx
                .doc()
                .elements()
                .any(|e| e.id != type_id && is_kind(e) && e.name.as_deref() == Some(n.as_str()));
            if taken {
                return Err(err(
                    "ferro.model.duplicate_name",
                    format!("{n:?} already exists"),
                )
                .on(type_id));
            }
            Some(n.clone())
        }
        None => None,
    };
    tx.modify(type_id, |e| {
        if let Some(n) = name {
            e.name = Some(n);
        }
        match (&mut e.body, st) {
            (ElementBody::WallType(t), Some(st)) => t.structure = st,
            (ElementBody::FloorType(t), Some(st)) => t.structure = st,
            (ElementBody::RoofType(t), Some(st)) => t.structure = st,
            (ElementBody::CeilingType(t), Some(st)) => t.structure = st,
            _ => {}
        }
        Ok(())
    })?;
    let instances = tx
        .doc()
        .elements()
        .filter(|e| e.type_id == Some(type_id) && e.id != type_id)
        .count();
    Ok(json!({ "element": type_id, "instances": instances }))
}

/// Edit a wall type in place (ADR 0018): it keeps its id and uid, and every
/// wall of the type regenerates. Omitted fields keep their value. Give
/// `layers` (exterior to interior) or one layer of `thickness` (mm, +
/// `material`), not both. Fails with `ferro.model.wrong_type`,
/// `ferro.model.invalid_structure`, `ferro.model.not_a_material`,
/// `ferro.model.invalid_name` or `ferro.model.duplicate_name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetWallType {
    pub wall_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub layers: Option<Vec<CompoundLayer>>,
}

impl Command for SetWallType {
    const NAME: &'static str = "set_wall_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        set_type(
            tx,
            self.wall_type,
            false,
            &self.name,
            self.thickness,
            self.material,
            &self.layers,
        )
    }
}

/// Edit a floor type in place (ADR 0018), like [`SetWallType`]; layers are
/// listed from top to bottom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetFloorType {
    pub floor_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub layers: Option<Vec<CompoundLayer>>,
}

impl Command for SetFloorType {
    const NAME: &'static str = "set_floor_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        set_type(
            tx,
            self.floor_type,
            true,
            &self.name,
            self.thickness,
            self.material,
            &self.layers,
        )
    }
}

fn find_or_create_type(
    tx: &mut Transaction,
    requested: Option<ElementId>,
    floor: bool,
) -> Result<ElementId, CommandError> {
    let is_kind = |e: &Element| {
        if floor {
            matches!(e.body, ElementBody::FloorType(_))
        } else {
            matches!(e.body, ElementBody::WallType(_))
        }
    };
    if let Some(t) = requested {
        let e = tx.element(t)?;
        if !is_kind(e) {
            let what = if floor { "floor type" } else { "wall type" };
            return Err(err("ferro.model.wrong_type", format!("{t} is not a {what}")).on(t));
        }
        return Ok(t);
    }
    let default_name = if floor {
        DEFAULT_FLOOR_TYPE
    } else {
        DEFAULT_WALL_TYPE
    };
    if let Some(e) = tx
        .doc()
        .elements()
        .find(|e| is_kind(e) && e.name.as_deref() == Some(default_name))
    {
        return Ok(e.id);
    }
    let st = CompoundStructure::single(Length::from_mm(200.0));
    let (cat, body) = if floor {
        (
            Category::Floors,
            ElementBody::FloorType(FloorType { structure: st }),
        )
    } else {
        (
            Category::Walls,
            ElementBody::WallType(WallType { structure: st }),
        )
    };
    tx.create(cat, Some(default_name.into()), None, body)
}

// ------------------------------------------------------------------- walls

/// Placement options shared by the wall-creating commands.
struct WallOptions {
    level: Option<ElementId>,
    wall_type: Option<ElementId>,
    height: Option<Length>,
    top_level: Option<ElementId>,
    top_offset: Length,
    base_offset: Length,
    location_line: LocationLine,
    name: Option<String>,
}

fn create_wall(
    tx: &mut Transaction,
    curve: Curve,
    o: &WallOptions,
) -> Result<ElementId, CommandError> {
    let type_id = find_or_create_type(tx, o.wall_type, false)?;
    let top = match o.top_level {
        Some(l) => {
            if tx.element(l)?.as_level().is_none() {
                return Err(err("ferro.model.not_a_level", format!("{l} is not a level")).on(l));
            }
            WallTop::Level {
                level: l,
                offset: o.top_offset,
            }
        }
        None => WallTop::Unconnected {
            height: o.height.unwrap_or(Length::from_mm(DEFAULT_WALL_HEIGHT)),
        },
    };
    let id = tx.create(
        Category::Walls,
        o.name.clone(),
        o.level,
        ElementBody::Wall(Wall {
            curve,
            base_offset: o.base_offset,
            top,
            location_line: o.location_line,
            join_start: Default::default(),
            join_end: Default::default(),
            geometry: Default::default(),
        }),
    )?;
    tx.modify(id, |e| {
        e.type_id = Some(type_id);
        Ok(())
    })?;
    Ok(id)
}

macro_rules! wall_options {
    ($s:expr) => {
        WallOptions {
            level: $s.level,
            wall_type: $s.wall_type,
            height: $s.height,
            top_level: $s.top_level,
            top_offset: $s.top_offset,
            base_offset: $s.base_offset,
            location_line: $s.location_line,
            name: $s.name.clone(),
        }
    };
}

/// Create a straight wall from `start` to `end` (z is ignored; the base is
/// the level + `base_offset`). The exterior face is on the left of the
/// direction of travel. Height: `top_level` (+ `top_offset`), else
/// `height` (default 3 m).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateWall {
    pub start: Point3,
    pub end: Point3,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub wall_type: Option<ElementId>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Length,
    #[serde(default)]
    pub base_offset: Length,
    #[serde(default)]
    pub location_line: LocationLine,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateWall {
    const NAME: &'static str = "create_wall";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let line = Line::from_points(flat(self.start), flat(self.end))?;
        let id = create_wall(tx, Curve::Line(line), &wall_options!(self))?;
        Ok(json!({ "element": id }))
    }
}

/// Create a chain of joined straight walls through `points`; `closed` adds
/// the closing wall. Corners are mitred automatically.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateWalls {
    pub points: Vec<Point3>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub wall_type: Option<ElementId>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Length,
    #[serde(default)]
    pub base_offset: Length,
    #[serde(default)]
    pub location_line: LocationLine,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateWalls {
    const NAME: &'static str = "create_walls";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let n = self.points.len();
        if n < 2 || (self.closed && n < 3) {
            return Err(err(
                "ferro.geom.degenerate",
                "a wall chain needs 2 points (3 when closed)",
            ));
        }
        let opts = wall_options!(self);
        let segs = if self.closed { n } else { n - 1 };
        let mut ids = Vec::new();
        for i in 0..segs {
            let line = Line::from_points(flat(self.points[i]), flat(self.points[(i + 1) % n]))?;
            ids.push(create_wall(tx, Curve::Line(line), &opts)?);
        }
        Ok(json!({ "elements": ids }))
    }
}

/// Create a curved wall along the arc from `start` through `mid` to `end`.
/// Openings in curved walls are not supported yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateArcWall {
    pub start: Point3,
    pub mid: Point3,
    pub end: Point3,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub wall_type: Option<ElementId>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Length,
    #[serde(default)]
    pub base_offset: Length,
    #[serde(default)]
    pub location_line: LocationLine,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateArcWall {
    const NAME: &'static str = "create_arc_wall";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let arc = Arc::from_three_points(flat(self.start), flat(self.mid), flat(self.end))?;
        // Keep the direction the user drew (exterior on the left).
        let arc = if arc.start().is_almost_equal(flat(self.start)) {
            arc
        } else {
            arc.reversed()
        };
        let id = create_wall(tx, Curve::Arc(arc), &wall_options!(self))?;
        Ok(json!({ "element": id }))
    }
}

/// Set a wall to a fixed (unconnected) height.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetWallHeight {
    pub wall: ElementId,
    pub height: Length,
}

impl Command for SetWallHeight {
    const NAME: &'static str = "set_wall_height";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let h = self.height;
        tx.modify(self.wall, |e| match &mut e.body {
            ElementBody::Wall(w) => {
                w.top = WallTop::Unconnected { height: h };
                Ok(())
            }
            _ => Err(err("ferro.model.not_a_wall", "element is not a wall").on(e.id)),
        })?;
        Ok(json!({ "element": self.wall }))
    }
}

/// Change the type of an element (Revit: `ChangeTypeId`): a wall, floor,
/// roof, ceiling, beam, column or foundation type, or a family type for a
/// family instance (same family, or another family of its category that
/// fits its host; see `family_commands::set_instance_type`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetElementType {
    pub element: ElementId,
    pub element_type: ElementId,
}

impl Command for SetElementType {
    const NAME: &'static str = "set_element_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let t = tx.element(self.element_type)?;
        let e = tx.element(self.element)?;
        if e.as_family_instance().is_some() {
            super::family_commands::set_instance_type(tx, self.element, self.element_type)?;
            return Ok(json!({ "element": self.element }));
        }
        // Parametric walls / floors, or directly edited ones of that category.
        let ok = matches!(
            (&e.body, &t.body),
            (ElementBody::Wall(_), ElementBody::WallType(_))
                | (ElementBody::Floor(_), ElementBody::FloorType(_))
                | (ElementBody::Roof(_), ElementBody::RoofType(_))
                | (ElementBody::Ceiling(_), ElementBody::CeilingType(_))
                | (ElementBody::Beam(_), ElementBody::BeamType(_))
        ) || matches!(
            (&e.body, &t.body),
            (ElementBody::Foundation(f), ElementBody::FoundationType(ft)) if f.kind == ft.kind
        ) || (matches!(
            (&e.body, &t.body),
            (ElementBody::Column(_), ElementBody::ColumnType(_))
        ) && e.category == t.category)
            || matches!(
                (&e.body, e.category, &t.body),
                (
                    ElementBody::Form(_),
                    Category::Walls,
                    ElementBody::WallType(_)
                ) | (
                    ElementBody::Form(_),
                    Category::Floors,
                    ElementBody::FloorType(_)
                )
            );
        if !ok {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{} cannot take type {}", self.element, self.element_type),
            )
            .on(self.element));
        }
        let ty = self.element_type;
        tx.modify(self.element, |e| {
            e.type_id = Some(ty);
            Ok(())
        })?;
        Ok(json!({ "element": self.element }))
    }
}

// ------------------------------------------------------------------ floors

/// Create a floor from a plan outline (mm). Its top sits at level + `offset`
/// and it extends down by the type thickness.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFloor {
    pub points: Vec<Point2>,
    #[serde(default)]
    pub holes: Vec<Vec<Point2>>,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub offset: Length,
    #[serde(default)]
    pub floor_type: Option<ElementId>,
    #[serde(default)]
    pub name: Option<String>,
    /// The top rises from outline edge `slope.edge` (ADR 0015 §5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<crate::model::Slope>,
}

impl Command for CreateFloor {
    const NAME: &'static str = "create_floor";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        if self.points.len() < 3 {
            return Err(err(
                "ferro.geom.degenerate",
                "a floor needs at least 3 points",
            ));
        }
        let type_id = find_or_create_type(tx, self.floor_type, true)?;
        let id = tx.create(
            Category::Floors,
            self.name.clone(),
            self.level,
            ElementBody::Floor(Floor {
                outer: self.points.clone(),
                holes: self.holes.clone(),
                offset: self.offset,
                slope: self.slope,
                geometry: Default::default(),
            }),
        )?;
        tx.modify(id, |e| {
            e.type_id = Some(type_id);
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

// ---------------------------------------------------------------- openings

fn straight_layout(tx: &Transaction, wall: ElementId) -> Result<WallLayout, CommandError> {
    let e = tx.element(wall)?;
    let w = e
        .as_wall()
        .ok_or_else(|| err("ferro.model.not_a_wall", format!("{wall} is not a wall")).on(wall))?;
    let lay = generate::wall_layout(tx.doc(), e, w)
        .map_err(|i| CommandError::new(i.code, i.message).on(wall))?;
    if lay.frame().is_none() {
        return Err(err(
            "ferro.opening.curved_host",
            "openings in curved walls are not supported yet",
        )
        .on(wall));
    }
    Ok(lay)
}

/// Width and height of a door or window must be at least 0.5 mm.
fn check_size(width: f64, height: f64) -> Result<(), CommandError> {
    if !(width >= tol::SHORT_CURVE_TOL && height >= tol::SHORT_CURVE_TOL) {
        return Err(err(
            "ferro.opening.too_small",
            "opening width and height must be positive",
        ));
    }
    Ok(())
}

fn id_in(out: &CommandOutput, key: &str) -> Result<ElementId, CommandError> {
    serde_json::from_value(out[key].clone())
        .map_err(|e| err("ferro.model.invalid_arguments", e.to_string()))
}

/// The loaded built-in Basic Door or Basic Window (ADR 0013 §8), loaded
/// with no types when the document does not have it yet.
fn builtin_family(tx: &mut Transaction, kind: OpeningKind) -> Result<ElementId, CommandError> {
    let pkg = match kind {
        OpeningKind::Door => family::basic_door(),
        OpeningKind::Window => family::basic_window(),
    }
    .ok_or_else(|| {
        err(
            family::codes::INVALID_DEFINITION,
            "the built-in family does not parse",
        )
    })?;
    let loaded = tx
        .doc()
        .elements()
        .find(|e| {
            e.as_family()
                .is_some_and(|f| f.family.uid == pkg.family.uid)
        })
        .map(|e| e.id);
    if let Some(id) = loaded {
        return Ok(id);
    }
    let out = LoadFamily {
        family: Box::new(pkg),
        types: Some(Vec::new()),
        values: ReloadValues::Keep,
        as_name: None,
    }
    .execute(tx)?;
    id_in(&out, "family")
}

/// A type of `family` with this width and height (mm): `from` when it has
/// that size, else the first type that has it, else a new type named by
/// its size (`900 × 2100`) copied from `from`.
fn sized_type(
    tx: &mut Transaction,
    family: ElementId,
    width: f64,
    height: f64,
    from: Option<ElementId>,
) -> Result<ElementId, CommandError> {
    let doc = tx.doc();
    let fits = |t: &Element| {
        let len = |k| family_type::length_by_key(doc, t, k);
        len(family::keys::WIDTH).is_some_and(|w| (w - width).abs() < tol::VERTEX_TOL)
            && len(family::keys::HEIGHT).is_some_and(|h| (h - height).abs() < tol::VERTEX_TOL)
    };
    if let Some(t) = from.and_then(|t| doc.get(t)).filter(|t| fits(t)) {
        return Ok(t.id);
    }
    let types = family_type::types_of(doc, family);
    if let Some(t) = types.iter().find(|t| fits(t)) {
        return Ok(t.id);
    }
    let def = tx
        .element(family)?
        .as_family()
        .map(|f| f.family.clone())
        .ok_or_else(|| {
            err(
                family::codes::NOT_A_FAMILY,
                format!("{family} is not a family"),
            )
            .on(family)
        })?;
    if def.is_direct() {
        return Err(direct_size_refused(&def.name).on(family));
    }
    let param = |key: &str| {
        def.parameter_by_key(key)
            .map(|p| p.name.clone())
            .ok_or_else(|| {
                err(
                    family::codes::UNKNOWN_REFERENCE,
                    format!("{} has no parameter {key}", def.name),
                )
                .on(family)
            })
    };
    let values = BTreeMap::from([
        (
            param(family::keys::WIDTH)?,
            Some(FamilyValue::Number(width)),
        ),
        (
            param(family::keys::HEIGHT)?,
            Some(FamilyValue::Number(height)),
        ),
    ]);
    let base = family::size_type_name(width, height);
    let taken = |n: &str| types.iter().any(|t| t.name.as_deref() == Some(n));
    let mut name = base.clone();
    let mut k = 2;
    while taken(&name) {
        name = format!("{base} ({k})");
        k += 1;
    }
    let out = CreateFamilyType {
        family,
        name,
        values,
        from_type: from,
    }
    .execute(tx)?;
    id_in(&out, "element")
}

/// A Direct family's width and height are fixed by its geometry.
fn direct_size_refused(family: &str) -> CommandError {
    err(
        family::codes::PARAMETER_DROPPED,
        format!("{family} is Direct: its width and height are fixed by its geometry"),
    )
}

/// A type of a Direct `family` for a new instance: the first loaded type,
/// else its first catalog type loaded now.
fn direct_type(tx: &mut Transaction, family: ElementId) -> Result<ElementId, CommandError> {
    if let Some(t) = family_type::types_of(tx.doc(), family).first() {
        return Ok(t.id);
    }
    let first = tx
        .element(family)?
        .as_family()
        .and_then(|f| f.catalog.first())
        .cloned()
        .ok_or_else(|| {
            err(
                family::codes::NOT_A_FAMILY,
                format!("{family} has no type to place"),
            )
            .on(family)
        })?;
    let out = CreateFamilyType {
        family,
        name: first.name,
        values: first
            .values
            .into_iter()
            .map(|(k, v)| (k, Some(v)))
            .collect(),
        from_type: None,
    }
    .execute(tx)?;
    id_in(&out, "element")
}

/// New placement or size of a door or window (mm); `None` keeps a value.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct OpeningEdit {
    pub position: Option<f64>,
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub sill: Option<f64>,
}

fn not_an_opening(id: ElementId) -> CommandError {
    err(
        "ferro.model.not_an_opening",
        "element is not a door or window",
    )
    .on(id)
}

/// Apply `edit` to a door or window. A family instance switches to a type
/// of its family with the new size (found or created), takes the position
/// along its wall and the sill as `ferro.family.offset`.
pub(super) fn edit_opening(
    tx: &mut Transaction,
    id: ElementId,
    edit: OpeningEdit,
) -> Result<(), CommandError> {
    let e = tx.element(id)?.clone();
    let cur = opening::opening_size(tx.doc(), &e).ok_or_else(|| not_an_opening(id))?;
    let mm = Length::from_mm;
    if let ElementBody::Opening(_) = e.body {
        return tx.modify(id, |e| {
            if let ElementBody::Opening(o) = &mut e.body {
                o.position = edit.position.map_or(o.position, mm);
                o.width = edit.width.map_or(o.width, mm);
                o.height = edit.height.map_or(o.height, mm);
                o.sill = edit.sill.map_or(o.sill, mm);
            }
            Ok(())
        });
    }
    let (w, h) = (
        edit.width.unwrap_or(cur.width),
        edit.height.unwrap_or(cur.height),
    );
    let resized =
        (w - cur.width).abs() >= tol::VERTEX_TOL || (h - cur.height).abs() >= tol::VERTEX_TOL;
    let new_type = if resized {
        check_size(w, h)?;
        let fam = family_type::family_of(tx.doc(), &e).ok_or_else(|| not_an_opening(id))?;
        Some(sized_type(tx, fam, w, h, e.type_id)?)
    } else {
        None
    };
    tx.modify(id, |e| {
        if let Some(t) = new_type {
            e.type_id = Some(t);
        }
        if let (Some(p), ElementBody::FamilyInstance(fi)) = (edit.position, &mut e.body) {
            if let Some(hr) = &mut fi.host {
                hr.position = Point2::new(p, hr.position.y);
            }
        }
        if let Some(s) = edit.sill {
            e.params.insert(
                family::keys::OFFSET.to_string(),
                ParamValue::Quantity {
                    spec: QuantitySpec::Length,
                    value: s,
                },
            );
        }
        Ok(())
    })
}

/// Place a door or window in a straight wall: an instance of the built-in
/// Basic Door or Basic Window family (ADR 0013 §8), of the type named by
/// its size, with `sill` as its offset. `position` is the distance from
/// the wall start to the opening centre. Defaults: door 900 × 2100, window
/// 1200 × 1200 with a 900 sill.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateOpening {
    pub wall: ElementId,
    pub kind: OpeningKind,
    pub position: Length,
    #[serde(default)]
    pub width: Option<Length>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub sill: Option<Length>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateOpening {
    const NAME: &'static str = "create_opening";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let lay = straight_layout(tx, self.wall)?;
        let (dw, dh, ds) = match self.kind {
            OpeningKind::Door => (900.0, 2100.0, 0.0),
            OpeningKind::Window => (1200.0, 1200.0, 900.0),
        };
        let width = self.width.map_or(dw, |l| l.mm());
        let height = self.height.map_or(dh, |l| l.mm());
        let sill = self.sill.map_or(ds, |l| l.mm());
        check_size(width, height)?;
        let fam = builtin_family(tx, self.kind)?;
        let direct = tx
            .element(fam)?
            .as_family()
            .filter(|f| f.family.is_direct())
            .map(|f| f.family.name.clone());
        let t = match direct {
            Some(name) if self.width.is_some() || self.height.is_some() => {
                return Err(direct_size_refused(&name).on(fam));
            }
            Some(_) => direct_type(tx, fam)?,
            None => sized_type(tx, fam, width, height, None)?,
        };
        let (s, d, _) = lay.frame().ok_or_else(|| {
            err(
                "ferro.opening.curved_host",
                "openings in curved walls are not supported yet",
            )
            .on(self.wall)
        })?;
        let c = s + d * self.position.mm();
        // Like the file migration: no offset value for a sill of 0 when
        // the family default is 0 (doors); a window keeps its 0.
        let written_sill = sill.abs() >= tol::PARAM_TOL || self.kind == OpeningKind::Window;
        let out = PlaceFamilyInstance {
            family_type: Some(t),
            family: None,
            type_name: None,
            point: Point3::new(c.x, c.y, lay.z0 + sill),
            rotation: None,
            host: Some(HostArgument {
                element: self.wall,
                face: None,
            }),
            level: None,
            offset: written_sill.then(|| Length::from_mm(sill)),
            values: BTreeMap::new(),
            flip_facing: false,
            flip_hand: false,
            name: self.name.clone(),
            connect: Vec::new(),
            up: None,
        }
        .execute(tx)?;
        let id = id_in(&out, "element")?;
        edit_opening(
            tx,
            id,
            OpeningEdit {
                position: Some(self.position.mm()),
                ..Default::default()
            },
        )?;
        Ok(json!({ "element": id, "type": t }))
    }
}

/// Change a door's or window's placement or size; omitted fields keep
/// their value. A new width or height switches the instance to the type of
/// its family with that size, created when missing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetOpening {
    pub opening: ElementId,
    #[serde(default)]
    pub position: Option<Length>,
    #[serde(default)]
    pub width: Option<Length>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub sill: Option<Length>,
}

impl Command for SetOpening {
    const NAME: &'static str = "set_opening";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let mm = |l: Option<Length>| l.map(|l| l.mm());
        edit_opening(
            tx,
            self.opening,
            OpeningEdit {
                position: mm(self.position),
                width: mm(self.width),
                height: mm(self.height),
                sill: mm(self.sill),
            },
        )?;
        Ok(json!({ "element": self.opening }))
    }
}

/// Change a wall's location and constraints; omitted fields keep their
/// value. Give `start` and `end` (and `mid` for a curved wall) together.
/// `height` makes the top unconnected; `top_level` attaches it to a level.
/// `join_start` / `join_end` set the join state of each end (`auto` or
/// `disallow`, Revit's Allow / Disallow Join; Foundation §3.8): a
/// disallowed end stays square and never joins. Changing only the join
/// state is not a move, so it is allowed on a pinned wall (ADR 0008).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetWall {
    pub wall: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub start: Option<Point3>,
    #[serde(default)]
    pub end: Option<Point3>,
    #[serde(default)]
    pub mid: Option<Point3>,
    #[serde(default)]
    pub base_offset: Option<Length>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Option<Length>,
    #[serde(default)]
    pub location_line: Option<LocationLine>,
    #[serde(default)]
    pub join_start: Option<WallJoin>,
    #[serde(default)]
    pub join_end: Option<WallJoin>,
}

impl Command for SetWall {
    const NAME: &'static str = "set_wall";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let curve = match (self.start, self.end, self.mid) {
            (Some(a), Some(b), None) => Some(Curve::Line(Line::from_points(flat(a), flat(b))?)),
            (Some(a), Some(b), Some(m)) => {
                let arc = Arc::from_three_points(flat(a), flat(m), flat(b))?;
                Some(Curve::Arc(if arc.start().is_almost_equal(flat(a)) {
                    arc
                } else {
                    arc.reversed()
                }))
            }
            (None, None, None) => None,
            _ => {
                return Err(err(
                    "ferro.model.invalid_location",
                    "give start and end together (and mid for a curved wall)",
                ))
            }
        };
        if let Some(l) = self.top_level {
            if tx.element(l)?.as_level().is_none() {
                return Err(err("ferro.model.not_a_level", format!("{l} is not a level")).on(l));
            }
        }
        let s = self.clone();
        tx.modify(self.wall, |e| match &mut e.body {
            ElementBody::Wall(w) => {
                if let Some(c) = curve {
                    w.curve = c;
                }
                w.base_offset = s.base_offset.unwrap_or(w.base_offset);
                w.location_line = s.location_line.unwrap_or(w.location_line);
                w.join_start = s.join_start.unwrap_or(w.join_start);
                w.join_end = s.join_end.unwrap_or(w.join_end);
                match (s.top_level, s.height) {
                    (Some(level), _) => {
                        let offset = s.top_offset.unwrap_or(Length::ZERO);
                        w.top = WallTop::Level { level, offset };
                    }
                    (None, Some(height)) => w.top = WallTop::Unconnected { height },
                    (None, None) => {
                        if let (WallTop::Level { offset, .. }, Some(o)) = (&mut w.top, s.top_offset)
                        {
                            *offset = o;
                        }
                    }
                }
                Ok(())
            }
            _ => Err(err("ferro.model.not_a_wall", "element is not a wall").on(e.id)),
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.wall, l)?;
        }
        Ok(json!({ "element": self.wall }))
    }
}

/// Change a floor's outline, holes, offset or slope (`null` makes it flat);
/// omitted fields keep their value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetFloor {
    pub floor: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub points: Option<Vec<Point2>>,
    #[serde(default)]
    pub holes: Option<Vec<Vec<Point2>>>,
    #[serde(default)]
    pub offset: Option<Length>,
    #[serde(
        default,
        deserialize_with = "super::roof_commands::present",
        skip_serializing_if = "Option::is_none"
    )]
    pub slope: Option<Option<crate::model::Slope>>,
}

impl Command for SetFloor {
    const NAME: &'static str = "set_floor";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        if self.points.as_ref().is_some_and(|p| p.len() < 3) {
            return Err(err(
                "ferro.geom.degenerate",
                "a floor needs at least 3 points",
            ));
        }
        let s = self.clone();
        tx.modify(self.floor, |e| match &mut e.body {
            ElementBody::Floor(f) => {
                if let Some(p) = s.points {
                    f.outer = p;
                }
                if let Some(h) = s.holes {
                    f.holes = h;
                }
                f.offset = s.offset.unwrap_or(f.offset);
                if let Some(slope) = s.slope {
                    f.slope = slope;
                }
                Ok(())
            }
            _ => Err(err("ferro.model.not_a_floor", "element is not a floor").on(e.id)),
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.floor, l)?;
        }
        Ok(json!({ "element": self.floor }))
    }
}

// ------------------------------------------------------ semantic push/pull

fn face_info(e: &Element, face: FaceId) -> Result<(Vec3, Point3), CommandError> {
    let body = e
        .geometry()
        .ok_or_else(|| err("ferro.model.no_geometry", "element has no geometry").on(e.id))?;
    let n = body
        .face_normal(face)
        .map_err(|x| CommandError::from(x).on(e.id))?
        .as_vec();
    let pts = body
        .face_points(face)
        .map_err(|x| CommandError::from(x).on(e.id))?;
    let c = Point3::centroid(&pts).ok_or_else(|| err("ferro.geom.degenerate", "empty face"))?;
    Ok((n, c))
}

fn unsupported(id: ElementId, what: &str) -> CommandError {
    err(
        "ferro.ops.unsupported_push_pull",
        format!("push/pull on this face is not supported: {what}"),
    )
    .on(id)
}

fn openings_of(tx: &Transaction, wall: ElementId) -> Vec<(ElementId, OpeningSize)> {
    opening::openings_of(tx.doc(), wall)
}

/// Push/pull a face of a wall, floor or opening by editing its parameters
/// (D-73). Returns the parameter that changed.
pub(super) fn semantic_push_pull(
    tx: &mut Transaction,
    id: ElementId,
    face: FaceId,
    dist: f64,
) -> Result<CommandOutput, CommandError> {
    let e = tx.element(id)?.clone();
    let (n, c) = face_info(&e, face)?;
    let done = |what: &str| Ok(json!({ "element": id, "mode": "parameter", "parameter": what }));
    match &e.body {
        ElementBody::Wall(w) => {
            let lay = generate::wall_layout(tx.doc(), &e, w)
                .map_err(|i| CommandError::new(i.code, i.message).on(id))?;
            let tol_z = 1.0;
            if n.z > 0.9 {
                if (c.z - lay.z1).abs() < tol_z {
                    tx.modify(id, |e| {
                        if let ElementBody::Wall(w) = &mut e.body {
                            match &mut w.top {
                                WallTop::Unconnected { height } => {
                                    *height = Length::from_mm(height.mm() + dist)
                                }
                                WallTop::Level { offset, .. } => {
                                    *offset = Length::from_mm(offset.mm() + dist)
                                }
                            }
                        }
                        Ok(())
                    })?;
                    return done("height");
                }
                // Window sill reveal.
                let u = wall_u(&lay, c);
                for (oid, o) in openings_of(tx, id) {
                    if (lay.z0 + o.sill - c.z).abs() < tol_z && covers(&o, u) {
                        let edit = OpeningEdit {
                            sill: Some(o.sill + dist),
                            height: Some(o.height - dist),
                            ..Default::default()
                        };
                        edit_opening(tx, oid, edit)?;
                        return done("sill");
                    }
                }
                return Err(unsupported(id, "horizontal face"));
            }
            if n.z < -0.9 {
                if (c.z - lay.z0).abs() < tol_z {
                    tx.modify(id, |e| {
                        if let ElementBody::Wall(w) = &mut e.body {
                            w.base_offset = Length::from_mm(w.base_offset.mm() - dist);
                            if let WallTop::Unconnected { height } = &mut w.top {
                                *height = Length::from_mm(height.mm() + dist);
                            }
                        }
                        Ok(())
                    })?;
                    return done("base_offset");
                }
                let u = wall_u(&lay, c);
                for (oid, o) in openings_of(tx, id) {
                    let head = lay.z0 + o.sill + o.height;
                    if (head - c.z).abs() < tol_z && covers(&o, u) {
                        let edit = OpeningEdit {
                            height: Some(o.height - dist),
                            ..Default::default()
                        };
                        edit_opening(tx, oid, edit)?;
                        return done("height");
                    }
                }
                return Err(unsupported(id, "horizontal face"));
            }
            let Some((s, d, nn)) = lay.frame() else {
                return Err(unsupported(id, "side of a curved wall"));
            };
            let h = Vec2::new(n.x, n.y);
            if h.dot(nn).abs() > 0.9 {
                // Side face: move the wall along the face normal.
                let v = Vec3::new(n.x, n.y, 0.0) * dist;
                move_wall_curve(tx, id, v)?;
                return done("location");
            }
            let u = wall_u(&lay, c);
            for (oid, o) in openings_of(tx, id) {
                let (a, b) = (o.position - o.width * 0.5, o.position + o.width * 0.5);
                let jamb = |sign: f64| OpeningEdit {
                    width: Some(o.width - dist),
                    position: Some(o.position + sign * dist * 0.5),
                    ..Default::default()
                };
                if (u - a).abs() < tol_z && h.dot(d) > 0.0 {
                    edit_opening(tx, oid, jamb(1.0))?;
                    return done("width");
                }
                if (u - b).abs() < tol_z && h.dot(d) < 0.0 {
                    edit_opening(tx, oid, jamb(-1.0))?;
                    return done("width");
                }
            }
            // End face: extend or shorten the wall.
            let len = lay.length();
            let at_start = u < len * 0.5;
            let e_pt = s + d * len;
            let (ns, ne) = if at_start {
                (s + d * (-dist), e_pt)
            } else {
                (s, e_pt + d * dist)
            };
            let line =
                Line::from_points(Point3::new(ns.x, ns.y, 0.0), Point3::new(ne.x, ne.y, 0.0))?;
            let shift = if at_start { dist } else { 0.0 };
            tx.modify(id, |e| {
                if let ElementBody::Wall(w) = &mut e.body {
                    w.curve = Curve::Line(line);
                }
                Ok(())
            })?;
            // Openings keep their place in space when the start moves.
            if shift != 0.0 {
                for (oid, o) in openings_of(tx, id) {
                    let edit = OpeningEdit {
                        position: Some(o.position + shift),
                        ..Default::default()
                    };
                    edit_opening(tx, oid, edit)?;
                }
            }
            done("length")
        }
        ElementBody::Floor(_) => {
            if n.z > 0.9 {
                tx.modify(id, |e| {
                    if let ElementBody::Floor(f) = &mut e.body {
                        f.offset = Length::from_mm(f.offset.mm() + dist);
                    }
                    Ok(())
                })?;
                return done("offset");
            }
            Err(unsupported(
                id,
                "floor thickness comes from its type; change the type instead",
            ))
        }
        _ => match opening::opening_size(tx.doc(), &e) {
            Some(o) => {
                let host = o
                    .host
                    .ok_or_else(|| err("ferro.opening.no_host", "opening has no host").on(id))?;
                let lay = straight_layout(tx, host)?;
                let (_, d, _) = lay.frame().ok_or_else(|| unsupported(id, "curved host"))?;
                let h = Vec2::new(n.x, n.y);
                if n.z > 0.9 {
                    let edit = OpeningEdit {
                        height: Some(o.height + dist),
                        ..Default::default()
                    };
                    edit_opening(tx, id, edit)?;
                    return done("height");
                }
                if n.z < -0.9 {
                    if o.kind == OpeningKind::Door {
                        return Err(unsupported(id, "a door sits on the floor"));
                    }
                    let edit = OpeningEdit {
                        sill: Some(o.sill - dist),
                        height: Some(o.height + dist),
                        ..Default::default()
                    };
                    edit_opening(tx, id, edit)?;
                    return done("sill");
                }
                let along = h.dot(d);
                if along.abs() > 0.7 {
                    let edit = OpeningEdit {
                        width: Some(o.width + dist),
                        position: Some(o.position + along.signum() * dist * 0.5),
                        ..Default::default()
                    };
                    edit_opening(tx, id, edit)?;
                    return done("width");
                }
                Err(unsupported(id, "opening depth follows the wall"))
            }
            None => Err(unsupported(id, "element kind")),
        },
    }
}

fn wall_u(lay: &WallLayout, p: Point3) -> f64 {
    match lay.frame() {
        Some((s, d, _)) => (Point2::new(p.x, p.y) - s).dot(d),
        None => 0.0,
    }
}

fn covers(o: &OpeningSize, u: f64) -> bool {
    let half = o.width * 0.5;
    u > o.position - half - 1.0 && u < o.position + half + 1.0
}

fn move_wall_curve(tx: &mut Transaction, id: ElementId, v: Vec3) -> Result<(), CommandError> {
    let t = crate::math::Transform::translation(v);
    tx.modify(id, |e| {
        if let ElementBody::Wall(w) = &mut e.body {
            w.curve = w.curve.transformed(&t)?;
        }
        Ok(())
    })
}
