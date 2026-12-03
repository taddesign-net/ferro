//! Column and beam commands (ADR 0015 §5): `create_column_type`,
//! `set_column_type`, `create_column`, `set_column`, `create_beam_type`,
//! `set_beam_type`, `create_beam`, `set_beam`. Lengths in mm, angles in
//! radians; each `NAME` is also the MCP tool name.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::geom::{Arc, Curve, Line, ProfileShape};
use crate::math::{Angle, Length, Point3, Transform, Vec3};
use crate::model::beam::{
    default_beam_profile, Beam, BeamType, BeamUsage, YJustification, ZJustification,
};
use crate::model::bim::WallTop;
use crate::model::column::{default_column_profile, Column, ColumnSlant, ColumnType};
use crate::model::{Category, Element, ElementBody, ElementId};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Name of the column type created on demand when none is given.
pub const DEFAULT_COLUMN_TYPE: &str = "Rectangular 400 x 400";
/// Name of the beam type created on demand when none is given.
pub const DEFAULT_BEAM_TYPE: &str = "Rectangular 300 x 600";
/// Default unconnected column height (mm).
pub const DEFAULT_COLUMN_HEIGHT: f64 = 3000.0;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn flat(p: Point3) -> Point3 {
    Point3::new(p.x, p.y, 0.0)
}

fn check_profile(p: &ProfileShape) -> Result<(), CommandError> {
    p.validate()
        .map_err(|e| CommandError::new(e.code(), e.to_string()))?;
    // A custom outline is only fully checked once placed on a plane.
    p.profile(&crate::geom::Plane::XY)
        .map(|_| ())
        .map_err(|e| CommandError::new(e.code(), e.to_string()))
}

fn check_material(tx: &Transaction, m: Option<ElementId>) -> Result<(), CommandError> {
    if let Some(m) = m {
        if !matches!(tx.element(m)?.body, ElementBody::Material(_)) {
            return Err(err(
                "ferro.model.not_a_material",
                format!("{m} is not a material"),
            )
            .on(m));
        }
    }
    Ok(())
}

fn check_level(tx: &Transaction, l: Option<ElementId>) -> Result<(), CommandError> {
    if let Some(l) = l {
        if tx.element(l)?.as_level().is_none() {
            return Err(err("ferro.model.not_a_level", format!("{l} is not a level")).on(l));
        }
    }
    Ok(())
}

fn column_category(c: Option<Category>) -> Result<Category, CommandError> {
    match c.unwrap_or(Category::Columns) {
        c @ (Category::Columns | Category::StructuralColumns) => Ok(c),
        other => Err(err(
            "ferro.model.invalid_category",
            format!("a column is `columns` or `structural_columns`, not `{other}`"),
        )),
    }
}

fn is_column_type(e: &Element, category: Category) -> bool {
    matches!(e.body, ElementBody::ColumnType(_)) && e.category == category
}

fn is_beam_type(e: &Element) -> bool {
    matches!(e.body, ElementBody::BeamType(_))
}

/// Shared name rule of profile types: not blank, unique among `same`.
fn type_name(
    tx: &Transaction,
    name: &str,
    except: Option<ElementId>,
    same: impl Fn(&Element) -> bool,
) -> Result<String, CommandError> {
    if name.trim().is_empty() {
        return Err(err("ferro.model.invalid_name", "a type needs a name"));
    }
    if tx
        .doc()
        .elements()
        .any(|e| Some(e.id) != except && same(e) && e.name.as_deref() == Some(name))
    {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{name:?} already exists"),
        ));
    }
    Ok(name.to_string())
}

fn type_instances(tx: &Transaction, type_id: ElementId) -> usize {
    tx.doc()
        .elements()
        .filter(|e| e.type_id == Some(type_id) && e.id != type_id)
        .count()
}

fn top_of(
    tx: &Transaction,
    height: Option<Length>,
    top_level: Option<ElementId>,
    top_offset: Length,
) -> Result<WallTop, CommandError> {
    check_level(tx, top_level)?;
    Ok(match top_level {
        Some(level) => WallTop::Level {
            level,
            offset: top_offset,
        },
        None => WallTop::Unconnected {
            height: height.unwrap_or(Length::from_mm(DEFAULT_COLUMN_HEIGHT)),
        },
    })
}

// ------------------------------------------------------------- column types

/// Create a column type (ADR 0015 §5): a `profile` section and an optional
/// `material`, for `columns` (default) or `structural_columns`. Fails with
/// `ferro.model.invalid_category`, `ferro.model.invalid_name`,
/// `ferro.model.duplicate_name` (per category), `ferro.model.not_a_material`
/// or the profile's `ferro.geom.*` code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateColumnType {
    pub name: String,
    pub profile: ProfileShape,
    #[serde(default)]
    pub category: Option<Category>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for CreateColumnType {
    const NAME: &'static str = "create_column_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let cat = column_category(self.category)?;
        let name = type_name(tx, &self.name, None, |e| is_column_type(e, cat))?;
        check_profile(&self.profile)?;
        check_material(tx, self.material)?;
        let id = tx.create(
            cat,
            Some(name),
            None,
            ElementBody::ColumnType(ColumnType {
                profile: self.profile.clone(),
                material: self.material,
            }),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Edit a column type in place (ADR 0018): it keeps its id and uid, and its
/// columns regenerate. Omitted fields keep their value. Fails with
/// `ferro.model.wrong_type` and the codes of [`CreateColumnType`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetColumnType {
    pub column_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub profile: Option<ProfileShape>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for SetColumnType {
    const NAME: &'static str = "set_column_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.column_type;
        let t = tx.element(id)?;
        if !matches!(t.body, ElementBody::ColumnType(_)) {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{id} is not a column type"),
            )
            .on(id));
        }
        let cat = t.category;
        let name = match &self.name {
            Some(n) => {
                Some(type_name(tx, n, Some(id), |e| is_column_type(e, cat)).map_err(|e| e.on(id))?)
            }
            None => None,
        };
        if let Some(p) = &self.profile {
            check_profile(p).map_err(|e| e.on(id))?;
        }
        check_material(tx, self.material)?;
        let s = self.clone();
        tx.modify(id, |e| {
            if let Some(n) = name {
                e.name = Some(n);
            }
            if let ElementBody::ColumnType(t) = &mut e.body {
                if let Some(p) = s.profile {
                    t.profile = p;
                }
                if s.material.is_some() {
                    t.material = s.material;
                }
            }
            Ok(())
        })?;
        Ok(json!({ "element": id, "instances": type_instances(tx, id) }))
    }
}

fn find_or_create_column_type(
    tx: &mut Transaction,
    requested: Option<ElementId>,
    category: Category,
) -> Result<ElementId, CommandError> {
    if let Some(t) = requested {
        let e = tx.element(t)?;
        if !is_column_type(e, category) {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{t} is not a column type of category `{category}`"),
            )
            .on(t));
        }
        return Ok(t);
    }
    if let Some(e) = tx
        .doc()
        .elements()
        .find(|e| is_column_type(e, category) && e.name.as_deref() == Some(DEFAULT_COLUMN_TYPE))
    {
        return Ok(e.id);
    }
    tx.create(
        category,
        Some(DEFAULT_COLUMN_TYPE.into()),
        None,
        ElementBody::ColumnType(ColumnType {
            profile: default_column_profile(),
            material: None,
        }),
    )
}

// ------------------------------------------------------------------ columns

/// Create a column (ADR 0015 §5). `location` is the base point in plan (z
/// ignored); the base sits at `level` + `base_offset`. Top: `top_level` (+
/// `top_offset`), else `height` (default 3 m). `category` is `columns`
/// (architectural, default) or `structural_columns`; a structural column
/// may be slanted with `slant_top` (its plan position). `rotation` turns
/// the section about Z. Without `column_type` a 400 × 400 type is used.
/// Fails with `ferro.column.no_height`, `ferro.column.slant_too_flat`,
/// `ferro.model.invalid_category`, `ferro.model.wrong_type`,
/// `ferro.model.not_a_level`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateColumn {
    pub location: Point3,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub category: Option<Category>,
    #[serde(default)]
    pub column_type: Option<ElementId>,
    #[serde(default)]
    pub rotation: Angle,
    #[serde(default)]
    pub base_offset: Length,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Length,
    #[serde(default)]
    pub slant_top: Option<Point3>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateColumn {
    const NAME: &'static str = "create_column";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let cat = column_category(self.category)?;
        if self.slant_top.is_some() && cat != Category::StructuralColumns {
            return Err(err(
                "ferro.model.invalid_category",
                "only structural columns can be slanted",
            ));
        }
        let top = top_of(tx, self.height, self.top_level, self.top_offset)?;
        let type_id = find_or_create_column_type(tx, self.column_type, cat)?;
        let id = tx.create(
            cat,
            self.name.clone(),
            self.level,
            ElementBody::Column(Column {
                location: flat(self.location),
                rotation: self.rotation,
                base_offset: self.base_offset,
                top,
                slant: self.slant_top.map(|p| ColumnSlant { top: flat(p) }),
                mirrored: false,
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

/// Change a column; omitted fields keep their value. `height` makes the top
/// unconnected, `top_level` attaches it to a level; `slant_top` slants a
/// structural column and `vertical: true` straightens it. Moving
/// `location` or `slant_top` is a move (refused on a pinned column, ADR
/// 0008). Fails like [`CreateColumn`], and with `ferro.model.wrong_type` for
/// a non-column.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetColumn {
    pub column: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub location: Option<Point3>,
    #[serde(default)]
    pub rotation: Option<Angle>,
    #[serde(default)]
    pub base_offset: Option<Length>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Option<Length>,
    #[serde(default)]
    pub slant_top: Option<Point3>,
    #[serde(default)]
    pub vertical: bool,
}

impl Command for SetColumn {
    const NAME: &'static str = "set_column";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.column;
        let e = tx.element(id)?;
        if !matches!(e.body, ElementBody::Column(_)) {
            return Err(err("ferro.model.wrong_type", format!("{id} is not a column")).on(id));
        }
        if self.slant_top.is_some() && e.category != Category::StructuralColumns {
            return Err(err(
                "ferro.model.invalid_category",
                "only structural columns can be slanted",
            )
            .on(id));
        }
        check_level(tx, self.top_level)?;
        let s = self.clone();
        tx.modify(id, |e| {
            if let ElementBody::Column(c) = &mut e.body {
                if let Some(p) = s.location {
                    c.location = flat(p);
                }
                c.rotation = s.rotation.unwrap_or(c.rotation);
                c.base_offset = s.base_offset.unwrap_or(c.base_offset);
                match (s.top_level, s.height) {
                    (Some(level), _) => {
                        let offset = s.top_offset.unwrap_or(Length::ZERO);
                        c.top = WallTop::Level { level, offset };
                    }
                    (None, Some(height)) => c.top = WallTop::Unconnected { height },
                    (None, None) => {
                        if let (WallTop::Level { offset, .. }, Some(o)) = (&mut c.top, s.top_offset)
                        {
                            *offset = o;
                        }
                    }
                }
                if s.vertical {
                    c.slant = None;
                }
                if let Some(p) = s.slant_top {
                    c.slant = Some(ColumnSlant { top: flat(p) });
                }
            }
            Ok(())
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.column, l)?;
        }
        Ok(json!({ "element": id }))
    }
}

// --------------------------------------------------------------- beam types

/// Create a beam type (ADR 0015 §5, category `structural_framing`): a
/// `profile` section and an optional `material`. Fails with
/// `ferro.model.invalid_name`, `ferro.model.duplicate_name`,
/// `ferro.model.not_a_material` or the profile's `ferro.geom.*` code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateBeamType {
    pub name: String,
    pub profile: ProfileShape,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for CreateBeamType {
    const NAME: &'static str = "create_beam_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let name = type_name(tx, &self.name, None, is_beam_type)?;
        check_profile(&self.profile)?;
        check_material(tx, self.material)?;
        let id = tx.create(
            Category::StructuralFraming,
            Some(name),
            None,
            ElementBody::BeamType(BeamType {
                profile: self.profile.clone(),
                material: self.material,
            }),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Edit a beam type in place (ADR 0018); its beams regenerate. Omitted
/// fields keep their value. Fails with `ferro.model.wrong_type` and the
/// codes of [`CreateBeamType`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetBeamType {
    pub beam_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub profile: Option<ProfileShape>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for SetBeamType {
    const NAME: &'static str = "set_beam_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.beam_type;
        if !is_beam_type(tx.element(id)?) {
            return Err(err("ferro.model.wrong_type", format!("{id} is not a beam type")).on(id));
        }
        let name = match &self.name {
            Some(n) => Some(type_name(tx, n, Some(id), is_beam_type).map_err(|e| e.on(id))?),
            None => None,
        };
        if let Some(p) = &self.profile {
            check_profile(p).map_err(|e| e.on(id))?;
        }
        check_material(tx, self.material)?;
        let s = self.clone();
        tx.modify(id, |e| {
            if let Some(n) = name {
                e.name = Some(n);
            }
            if let ElementBody::BeamType(t) = &mut e.body {
                if let Some(p) = s.profile {
                    t.profile = p;
                }
                if s.material.is_some() {
                    t.material = s.material;
                }
            }
            Ok(())
        })?;
        Ok(json!({ "element": id, "instances": type_instances(tx, id) }))
    }
}

fn find_or_create_beam_type(
    tx: &mut Transaction,
    requested: Option<ElementId>,
) -> Result<ElementId, CommandError> {
    if let Some(t) = requested {
        if !is_beam_type(tx.element(t)?) {
            return Err(err("ferro.model.wrong_type", format!("{t} is not a beam type")).on(t));
        }
        return Ok(t);
    }
    if let Some(e) = tx
        .doc()
        .elements()
        .find(|e| is_beam_type(e) && e.name.as_deref() == Some(DEFAULT_BEAM_TYPE))
    {
        return Ok(e.id);
    }
    tx.create(
        Category::StructuralFraming,
        Some(DEFAULT_BEAM_TYPE.into()),
        None,
        ElementBody::BeamType(BeamType {
            profile: default_beam_profile(),
            material: None,
        }),
    )
}

// -------------------------------------------------------------------- beams

/// A line `start` → `end`, or the arc through `mid`, keeping the drawn
/// direction. Fails with `ferro.beam.too_short` or `ferro.geom.*`.
fn beam_curve(start: Point3, end: Point3, mid: Option<Point3>) -> Result<Curve, CommandError> {
    if start.distance_to(end) < crate::math::tol::SHORT_CURVE_TOL && mid.is_none() {
        return Err(err(
            "ferro.beam.too_short",
            "a beam must be at least 0.5 mm long",
        ));
    }
    Ok(match mid {
        None => Curve::Line(Line::from_points(start, end)?),
        Some(m) => {
            let arc = Arc::from_three_points(start, m, end)?;
            Curve::Arc(if arc.start().is_almost_equal(start) {
                arc
            } else {
                arc.reversed()
            })
        }
    })
}

/// Create a beam (ADR 0015 §5, category `structural_framing`) from `start`
/// to `end`, or along the arc through `mid`. Point z is measured from
/// `level`, so two 3D points give a sloped beam. The section hangs below
/// the curve (`z_justification: top`) centred on it (`y_justification:
/// center`); `rotation` rolls it. Without `beam_type` a 300 × 600 type is
/// used. Fails with `ferro.beam.too_short`, `ferro.beam.curve_unsupported`
/// (vertical or closed), `ferro.model.wrong_type`, `ferro.model.not_a_level`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateBeam {
    pub start: Point3,
    pub end: Point3,
    #[serde(default)]
    pub mid: Option<Point3>,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub beam_type: Option<ElementId>,
    #[serde(default)]
    pub usage: BeamUsage,
    #[serde(default)]
    pub z_justification: ZJustification,
    #[serde(default)]
    pub y_justification: YJustification,
    #[serde(default)]
    pub rotation: Angle,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateBeam {
    const NAME: &'static str = "create_beam";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let curve = beam_curve(self.start, self.end, self.mid)?;
        let type_id = find_or_create_beam_type(tx, self.beam_type)?;
        let id = tx.create(
            Category::StructuralFraming,
            self.name.clone(),
            self.level,
            ElementBody::Beam(Beam {
                curve,
                usage: self.usage,
                z_justification: self.z_justification,
                y_justification: self.y_justification,
                rotation: self.rotation,
                mirrored: false,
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

/// Change a beam; omitted fields keep their value. Points given replace
/// the curve's ends (z from the level); `mid` makes it an arc and
/// `straight: true` a line between its ends. Moving the curve is a move
/// (refused on a pinned beam, ADR 0008). Fails like [`CreateBeam`], and
/// with `ferro.model.wrong_type` for a non-beam.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetBeam {
    pub beam: ElementId,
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
    pub straight: bool,
    #[serde(default)]
    pub usage: Option<BeamUsage>,
    #[serde(default)]
    pub z_justification: Option<ZJustification>,
    #[serde(default)]
    pub y_justification: Option<YJustification>,
    #[serde(default)]
    pub rotation: Option<Angle>,
}

impl Command for SetBeam {
    const NAME: &'static str = "set_beam";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.beam;
        let ElementBody::Beam(b) = &tx.element(id)?.body else {
            return Err(err("ferro.model.wrong_type", format!("{id} is not a beam")).on(id));
        };
        let old = b.curve.clone();
        let reshaped =
            self.start.is_some() || self.end.is_some() || self.mid.is_some() || self.straight;
        let curve = if reshaped {
            let start = self.start.unwrap_or(old.start());
            let end = self.end.unwrap_or(old.end());
            let mid = match (self.mid, &old, self.straight) {
                (Some(m), _, _) => Some(m),
                (None, Curve::Line(_), _) | (None, _, true) => None,
                (None, c, false) if self.start.is_none() && self.end.is_none() => {
                    Some(c.point_at(0.5))
                }
                (None, _, false) => {
                    return Err(err(
                        "ferro.model.invalid_location",
                        "moving an end of a curved beam needs `mid` (or `straight: true`)",
                    )
                    .on(id))
                }
            };
            Some(beam_curve(start, end, mid).map_err(|e| e.on(id))?)
        } else {
            None
        };
        let s = self.clone();
        tx.modify(id, |e| {
            if let ElementBody::Beam(b) = &mut e.body {
                if let Some(c) = curve {
                    b.curve = c;
                }
                b.usage = s.usage.unwrap_or(b.usage);
                b.z_justification = s.z_justification.unwrap_or(b.z_justification);
                b.y_justification = s.y_justification.unwrap_or(b.y_justification);
                b.rotation = s.rotation.unwrap_or(b.rotation);
            }
            Ok(())
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.beam, l)?;
        }
        Ok(json!({ "element": id }))
    }
}

// --------------------------------------------------------------- transforms

/// Move a column rigidly: plan points follow `t`, the section turns with
/// it and a vertical shift `dz` goes into the offsets.
pub(super) fn transform_column(c: &mut Column, t: &Transform, dz: f64) {
    c.location = flat(t.apply(c.location));
    if let Some(s) = &mut c.slant {
        s.top = flat(t.apply(s.top));
    }
    let r = c.rotation.rad();
    let u = t.apply_vec(Vec3::new(r.cos(), r.sin(), 0.0));
    if u.x.hypot(u.y) > 1e-9 {
        c.rotation = Angle::from_rad(u.y.atan2(u.x));
    }
    c.base_offset = Length::from_mm(c.base_offset.mm() + dz);
    if let WallTop::Level { offset, .. } = &mut c.top {
        *offset = Length::from_mm(offset.mm() + dz);
    }
}

/// Move a beam rigidly: its curve (z relative to the level) follows `t`.
pub(super) fn transform_beam(b: &mut Beam, t: &Transform) -> Result<(), CommandError> {
    b.curve = b.curve.transformed(t)?;
    Ok(())
}
