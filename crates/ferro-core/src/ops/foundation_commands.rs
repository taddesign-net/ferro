//! Foundation commands (ADR 0015 §5): `create_foundation_type`,
//! `set_foundation_type`, `create_foundation`, `set_foundation`. Lengths
//! in mm, angles in radians; each `NAME` is also the MCP tool name.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::geom::{Plane, ProfileShape};
use crate::math::{tol, Angle, Length, Point2, Point3, Transform, Vec3};
use crate::model::bim::{CompoundLayer, CompoundStructure};
use crate::model::foundation::{Foundation, FoundationKind, FoundationType};
use crate::model::{Category, Element, ElementBody, ElementId};
use serde::{Deserialize, Serialize};
use serde_json::json;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn invalid(msg: impl Into<String>) -> CommandError {
    err("ferro.foundation.invalid_input", msg)
}

/// Name of the type created on demand for `kind` when none is given.
pub fn default_foundation_type_name(kind: FoundationKind) -> &'static str {
    match kind {
        FoundationKind::Isolated => "Footing-Rectangular 1500 x 1500 x 500",
        FoundationKind::Wall => "Bearing Footing - 900 x 300",
        FoundationKind::Slab => "Foundation Slab 300",
    }
}

fn is_foundation_type(e: &Element) -> bool {
    matches!(e.body, ElementBody::FoundationType(_))
}

fn check_name(
    tx: &Transaction,
    name: &str,
    except: Option<ElementId>,
) -> Result<String, CommandError> {
    if name.trim().is_empty() {
        return Err(err("ferro.model.invalid_name", "a type needs a name"));
    }
    if tx
        .doc()
        .elements()
        .any(|e| Some(e.id) != except && is_foundation_type(e) && e.name.as_deref() == Some(name))
    {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{name:?} already exists"),
        ));
    }
    Ok(name.to_string())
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

/// A slab type's layers from tool input.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundationLayer {
    pub function: crate::model::bim::LayerFunction,
    pub thickness: Length,
    #[serde(default)]
    pub material: Option<ElementId>,
}

/// Check a type's sizes: `ferro.foundation.zero_size` for a thickness,
/// width or pad under 0.5 mm or a negative heel / toe; `ferro.floor.thin`
/// for slab layers under 0.5 mm; the pad's `ferro.geom.*` code.
fn check_type(t: &FoundationType) -> Result<(), CommandError> {
    let small = |x: f64| !x.is_finite() || x + tol::PARAM_TOL < tol::SHORT_CURVE_TOL;
    if t.kind == FoundationKind::Slab {
        if small(t.depth()) {
            return Err(err(
                "ferro.floor.thin",
                "a foundation slab needs 0.5 mm of layers",
            ));
        }
    } else if small(t.thickness.mm()) {
        return Err(err(
            "ferro.foundation.zero_size",
            "a footing needs a thickness of at least 0.5 mm",
        ));
    }
    if let Some(w) = t.width {
        if small(w.mm()) {
            return Err(err(
                "ferro.foundation.zero_size",
                "a footing width must be at least 0.5 mm",
            ));
        }
    }
    if !(t.heel.mm().is_finite() && t.toe.mm().is_finite()) || t.heel.mm() < 0.0 || t.toe.mm() < 0.0
    {
        return Err(err(
            "ferro.foundation.zero_size",
            "heel and toe are lengths of 0 or more",
        ));
    }
    if let Some(p) = &t.profile {
        p.profile(&Plane::XY).map_err(|e| {
            let code = if matches!(e.code(), "ferro.geom.short_curve" | "ferro.geom.degenerate") {
                "ferro.foundation.zero_size"
            } else {
                e.code()
            };
            err(code, e.to_string())
        })?;
    }
    Ok(())
}

fn structure_of(layers: &[FoundationLayer]) -> CompoundStructure {
    CompoundStructure {
        layers: layers
            .iter()
            .map(|l| CompoundLayer {
                function: l.function,
                thickness: l.thickness,
                material: l.material,
            })
            .collect(),
    }
}

// ------------------------------------------------------------- types

/// Create a foundation type (ADR 0015 §5) of `kind`. Isolated: `profile`
/// (the pad in plan, default 1500 × 1500) and `thickness` (default 500).
/// Wall: `thickness` (default 300) and `width` (a bearing footing centred
/// under the wall, default 900) or `heel` / `toe` (a retaining footing;
/// give either and no width). Slab: `layers`, else one layer of
/// `thickness` (default 300). Fails with `ferro.foundation.zero_size`,
/// `ferro.floor.thin`, `ferro.foundation.invalid_input` (inputs of another
/// kind), `ferro.model.invalid_name`, `ferro.model.duplicate_name`,
/// `ferro.model.not_a_material` or the pad's `ferro.geom.*` code.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFoundationType {
    pub name: String,
    pub kind: FoundationKind,
    #[serde(default)]
    pub profile: Option<ProfileShape>,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub width: Option<Length>,
    #[serde(default)]
    pub heel: Option<Length>,
    #[serde(default)]
    pub toe: Option<Length>,
    #[serde(default)]
    pub layers: Vec<FoundationLayer>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for CreateFoundationType {
    const NAME: &'static str = "create_foundation_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let name = check_name(tx, &self.name, None)?;
        let k = self.kind;
        if self.profile.is_some() && k != FoundationKind::Isolated {
            return Err(invalid("only an isolated footing type has a pad profile"));
        }
        if (self.width.is_some() || self.heel.is_some() || self.toe.is_some())
            && k != FoundationKind::Wall
        {
            return Err(invalid(
                "width, heel and toe belong to wall foundation types",
            ));
        }
        if !self.layers.is_empty() && k != FoundationKind::Slab {
            return Err(invalid("layers belong to foundation slab types"));
        }
        if self.width.is_some() && (self.heel.is_some() || self.toe.is_some()) {
            return Err(invalid(
                "give a width (bearing footing) or heel / toe (retaining footing), not both",
            ));
        }
        check_material(tx, self.material)?;
        let mut t = FoundationType::default_of(k);
        if let Some(p) = &self.profile {
            t.profile = Some(p.clone());
        }
        if let Some(th) = self.thickness {
            t.thickness = th;
        }
        if self.heel.is_some() || self.toe.is_some() {
            t.width = None;
            t.heel = self.heel.unwrap_or(Length::ZERO);
            t.toe = self.toe.unwrap_or(Length::ZERO);
        }
        if let Some(w) = self.width {
            t.width = Some(w);
        }
        if !self.layers.is_empty() {
            t.structure = Some(structure_of(&self.layers));
        }
        t.material = self.material;
        check_type(&t)?;
        let id = tx.create(
            Category::StructuralFoundation,
            Some(name),
            None,
            ElementBody::FoundationType(t),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Edit a foundation type in place (ADR 0018): it keeps its id, uid and
/// kind; its foundations regenerate. Omitted fields keep their value; a
/// `width` turns a retaining footing into a bearing one, `heel` / `toe` the
/// other way. Fails with `ferro.model.wrong_type` and the codes of
/// [`CreateFoundationType`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetFoundationType {
    pub foundation_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub profile: Option<ProfileShape>,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub width: Option<Length>,
    #[serde(default)]
    pub heel: Option<Length>,
    #[serde(default)]
    pub toe: Option<Length>,
    #[serde(default)]
    pub layers: Vec<FoundationLayer>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for SetFoundationType {
    const NAME: &'static str = "set_foundation_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.foundation_type;
        let ElementBody::FoundationType(old) = &tx.element(id)?.body else {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{id} is not a foundation type"),
            )
            .on(id));
        };
        let mut t = old.clone();
        let k = t.kind;
        let name = match &self.name {
            Some(n) => Some(check_name(tx, n, Some(id)).map_err(|e| e.on(id))?),
            None => None,
        };
        if self.profile.is_some() && k != FoundationKind::Isolated
            || (self.width.is_some() || self.heel.is_some() || self.toe.is_some())
                && k != FoundationKind::Wall
            || !self.layers.is_empty() && k != FoundationKind::Slab
            || self.width.is_some() && (self.heel.is_some() || self.toe.is_some())
        {
            return Err(invalid(format!(
                "those sizes do not belong to a {} foundation type",
                k.name()
            ))
            .on(id));
        }
        check_material(tx, self.material)?;
        if let Some(p) = &self.profile {
            t.profile = Some(p.clone());
        }
        if let Some(th) = self.thickness {
            t.thickness = th;
        }
        if let Some(w) = self.width {
            t.width = Some(w);
        }
        if self.heel.is_some() || self.toe.is_some() {
            t.width = None;
            if let Some(h) = self.heel {
                t.heel = h;
            }
            if let Some(o) = self.toe {
                t.toe = o;
            }
        }
        if !self.layers.is_empty() {
            t.structure = Some(structure_of(&self.layers));
        }
        if self.material.is_some() {
            t.material = self.material;
        }
        check_type(&t).map_err(|e| e.on(id))?;
        tx.modify(id, |e| {
            if let Some(n) = name {
                e.name = Some(n);
            }
            e.body = ElementBody::FoundationType(t);
            Ok(())
        })?;
        let instances = tx
            .doc()
            .elements()
            .filter(|e| e.type_id == Some(id) && e.id != id)
            .count();
        Ok(json!({ "element": id, "instances": instances }))
    }
}

fn find_or_create_type(
    tx: &mut Transaction,
    requested: Option<ElementId>,
    kind: FoundationKind,
) -> Result<ElementId, CommandError> {
    if let Some(t) = requested {
        match &tx.element(t)?.body {
            ElementBody::FoundationType(ft) if ft.kind == kind => return Ok(t),
            _ => {
                return Err(err(
                    "ferro.model.wrong_type",
                    format!("{t} is not a {} foundation type", kind.name()),
                )
                .on(t))
            }
        }
    }
    let name = default_foundation_type_name(kind);
    if let Some(e) = tx.doc().elements().find(|e| {
        matches!(&e.body, ElementBody::FoundationType(ft) if ft.kind == kind)
            && e.name.as_deref() == Some(name)
    }) {
        return Ok(e.id);
    }
    tx.create(
        Category::StructuralFoundation,
        Some(name.into()),
        None,
        ElementBody::FoundationType(FoundationType::default_of(kind)),
    )
}

fn check_wall(tx: &Transaction, w: ElementId) -> Result<(), CommandError> {
    if tx.element(w)?.as_wall().is_none() {
        return Err(err(
            "ferro.foundation.no_host",
            format!("{w} is not a wall: a wall foundation is hosted by a wall"),
        )
        .on(w));
    }
    Ok(())
}

fn check_outline(outline: &[Point2], holes: &[Vec<Point2>]) -> Result<(), CommandError> {
    let finite = outline
        .iter()
        .chain(holes.iter().flatten())
        .all(|p| p.x.is_finite() && p.y.is_finite());
    if outline.len() < 3 || holes.iter().any(|h| h.len() < 3) || !finite {
        return Err(err(
            "ferro.geom.degenerate",
            "a slab outline and its holes need at least 3 finite points",
        ));
    }
    Ok(())
}

fn plan(p: &Point3) -> Point2 {
    Point2::new(p.x, p.y)
}

// ------------------------------------------------------------- instances

/// Create a foundation (ADR 0015 §5). Its kind is its type's, or `kind`
/// when no `foundation_type` is given (a default type of that kind is made
/// on demand). Isolated: `location` (plan, z ignored) and `rotation`; its
/// top is at `level` + `offset`. Wall: `wall` (the host; it goes with the
/// wall and follows it); its top is at the wall's base + `offset`. Slab:
/// `outline` (+ `holes`) in plan; its top is at `level` + `offset`. Output:
/// `element`.
///
/// Fails with `ferro.foundation.invalid_input` (no kind, inputs missing or
/// belonging to another kind), `ferro.foundation.no_host` (`wall` is not a
/// wall), `ferro.foundation.zero_size`, `ferro.floor.thin`,
/// `ferro.model.wrong_type`, `ferro.model.not_a_level`,
/// `ferro.model.not_found` and `ferro.geom.*` codes of the outline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFoundation {
    #[serde(default)]
    pub kind: Option<FoundationKind>,
    #[serde(default)]
    pub foundation_type: Option<ElementId>,
    #[serde(default)]
    pub location: Option<Point3>,
    #[serde(default)]
    pub rotation: Angle,
    #[serde(default)]
    pub wall: Option<ElementId>,
    #[serde(default)]
    pub outline: Vec<Point3>,
    #[serde(default)]
    pub holes: Vec<Vec<Point3>>,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub offset: Length,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateFoundation {
    const NAME: &'static str = "create_foundation";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let type_kind = match self.foundation_type {
            Some(t) => match &tx.element(t)?.body {
                ElementBody::FoundationType(ft) => Some(ft.kind),
                _ => {
                    return Err(err(
                        "ferro.model.wrong_type",
                        format!("{t} is not a foundation type"),
                    )
                    .on(t))
                }
            },
            None => None,
        };
        let kind = match (self.kind, type_kind) {
            (Some(a), Some(b)) if a != b => {
                return Err(err(
                    "ferro.model.wrong_type",
                    format!(
                        "the type is a {} foundation type, not {}",
                        b.name(),
                        a.name()
                    ),
                ))
            }
            (_, Some(k)) | (Some(k), None) => k,
            (None, None) => {
                return Err(invalid(
                    "give a kind (isolated, wall, slab) or a foundation_type",
                ))
            }
        };
        let has = (
            self.location.is_some(),
            self.wall.is_some(),
            !self.outline.is_empty() || !self.holes.is_empty(),
        );
        let expected = match kind {
            FoundationKind::Isolated => (true, false, false),
            FoundationKind::Wall => (false, true, false),
            FoundationKind::Slab => (false, false, true),
        };
        if has != expected {
            return Err(invalid(match kind {
                FoundationKind::Isolated => {
                    "an isolated footing takes a location (no wall, no outline)"
                }
                FoundationKind::Wall => "a wall foundation takes a wall (no location, no outline)",
                FoundationKind::Slab => "a foundation slab takes an outline (no location, no wall)",
            }));
        }
        check_level(tx, self.level)?;
        let outline: Vec<Point2> = self.outline.iter().map(plan).collect();
        let holes: Vec<Vec<Point2>> = self
            .holes
            .iter()
            .map(|h| h.iter().map(plan).collect())
            .collect();
        let mut level = self.level;
        if let Some(w) = self.wall {
            check_wall(tx, w)?;
            level = tx.element(w)?.level_id;
        }
        if kind == FoundationKind::Slab {
            check_outline(&outline, &holes)?;
        }
        let type_id = find_or_create_type(tx, self.foundation_type, kind)?;
        let loc = self.location.unwrap_or(Point3::ORIGIN);
        let id = tx.create(
            Category::StructuralFoundation,
            self.name.clone(),
            level,
            ElementBody::Foundation(Foundation {
                kind,
                location: Point3::new(loc.x, loc.y, 0.0),
                rotation: self.rotation,
                outline,
                holes,
                offset: self.offset,
                geometry: Default::default(),
            }),
        )?;
        let host = self.wall;
        tx.modify(id, |e| {
            e.type_id = Some(type_id);
            e.host_id = host;
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

/// Change a foundation; omitted fields keep their value: `location` and
/// `rotation` (isolated), `wall` (wall: move it to another wall), `outline`
/// / `holes` (slab), `offset`. Swap its type with `set_element_type` (same
/// kind). Fails with `ferro.foundation.invalid_input` (an input of another
/// kind), `ferro.foundation.no_host`, `ferro.model.wrong_type` (not a
/// foundation) and the generation codes of [`CreateFoundation`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetFoundation {
    pub foundation: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub location: Option<Point3>,
    #[serde(default)]
    pub rotation: Option<Angle>,
    #[serde(default)]
    pub wall: Option<ElementId>,
    #[serde(default)]
    pub outline: Option<Vec<Point3>>,
    #[serde(default)]
    pub holes: Option<Vec<Vec<Point3>>>,
    #[serde(default)]
    pub offset: Option<Length>,
}

impl Command for SetFoundation {
    const NAME: &'static str = "set_foundation";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.foundation;
        let ElementBody::Foundation(old) = &tx.element(id)?.body else {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{id} is not a foundation"),
            )
            .on(id));
        };
        let mut f = old.clone();
        let k = f.kind;
        let wrong = (self.location.is_some() || self.rotation.is_some())
            && k != FoundationKind::Isolated
            || self.wall.is_some() && k != FoundationKind::Wall
            || (self.outline.is_some() || self.holes.is_some()) && k != FoundationKind::Slab;
        if wrong {
            return Err(invalid(format!(
                "that input does not belong to a {} foundation",
                k.name()
            ))
            .on(id));
        }
        if let Some(p) = self.location {
            f.location = Point3::new(p.x, p.y, 0.0);
        }
        if let Some(r) = self.rotation {
            f.rotation = r;
        }
        if let Some(o) = &self.outline {
            f.outline = o.iter().map(plan).collect();
        }
        if let Some(h) = &self.holes {
            f.holes = h.iter().map(|l| l.iter().map(plan).collect()).collect();
        }
        if k == FoundationKind::Slab {
            check_outline(&f.outline, &f.holes).map_err(|e| e.on(id))?;
        }
        if let Some(o) = self.offset {
            f.offset = o;
        }
        let mut level = None;
        if let Some(w) = self.wall {
            check_wall(tx, w)?;
            level = Some(tx.element(w)?.level_id);
        }
        let host = self.wall;
        tx.modify(id, |e| {
            e.body = ElementBody::Foundation(f);
            if let Some(h) = host {
                e.host_id = Some(h);
            }
            if let Some(l) = level {
                e.level_id = l;
            }
            Ok(())
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.foundation, l)?;
        }
        Ok(json!({ "element": id }))
    }
}

/// Move a free foundation rigidly (isolated, slab; `dz` mm goes into the
/// offset). Wall foundations follow their wall instead.
pub(super) fn transform_foundation(f: &mut Foundation, t: &Transform, dz: f64) {
    let pt = |p: Point2| {
        let q = t.apply(Point3::new(p.x, p.y, 0.0));
        Point2::new(q.x, q.y)
    };
    let q = t.apply(Point3::new(f.location.x, f.location.y, 0.0));
    f.location = Point3::new(q.x, q.y, 0.0);
    let r = f.rotation.rad();
    let u = t.apply_vec(Vec3::new(r.cos(), r.sin(), 0.0));
    if u.x.hypot(u.y) > 1e-9 {
        f.rotation = Angle::from_rad(u.y.atan2(u.x));
    }
    f.outline = f.outline.iter().copied().map(pt).collect();
    f.holes = f
        .holes
        .iter()
        .map(|h| h.iter().copied().map(pt).collect())
        .collect();
    f.offset = Length::from_mm(f.offset.mm() + dz);
}
