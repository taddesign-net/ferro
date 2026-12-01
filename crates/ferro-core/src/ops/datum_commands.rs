//! Grid and reference commands (ADR 0015 §5, ADR 0003 §1): `create_grid`,
//! `set_grid`, `create_reference_plane`, `set_reference_plane`,
//! `create_reference_line`, `create_reference_point`. Lengths in mm; each
//! `NAME` is also the MCP tool name.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::geom::{Arc, Curve, Line};
use crate::math::{tol, Length, Point3, Transform};
use crate::model::grid::{grid_name_taken, next_grid_name, Grid, GridExtent};
use crate::model::reference_line::{ReferenceLine, ReferencePoint};
use crate::model::reference_plane::{plane_frame, HalfSize, ReferencePlane};
use crate::model::{Category, ElementBody, ElementId};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Half size of a reference plane given by origin and normal (mm).
pub const DEFAULT_REFERENCE_PLANE_HALF: f64 = 2500.0;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn flat(p: Point3) -> Point3 {
    Point3::new(p.x, p.y, 0.0)
}

/// Grid curves from `start`/`end` (+ `mid` for an arc) or a `points`
/// chain of lines, in plan. Fails with `ferro.grid.too_short`,
/// `ferro.model.invalid_location` (neither or both forms) or `ferro.geom.*`.
fn grid_curves(
    start: Option<Point3>,
    end: Option<Point3>,
    mid: Option<Point3>,
    points: &Option<Vec<Point3>>,
) -> Result<Option<Vec<Curve>>, CommandError> {
    let short = || {
        err(
            "ferro.grid.too_short",
            "a grid must be at least 0.5 mm long",
        )
    };
    match (start, end, points) {
        (None, None, None) if mid.is_none() => Ok(None),
        (Some(a), Some(b), None) => {
            let (a, b) = (flat(a), flat(b));
            match mid {
                None => {
                    if a.distance_to(b) < tol::SHORT_CURVE_TOL {
                        return Err(short());
                    }
                    Ok(Some(vec![Curve::Line(Line::from_points(a, b)?)]))
                }
                Some(m) => {
                    let arc = Arc::from_three_points(a, flat(m), b)?;
                    let arc = if arc.start().is_almost_equal(a) {
                        arc
                    } else {
                        arc.reversed()
                    };
                    Ok(Some(vec![Curve::Arc(arc)]))
                }
            }
        }
        (None, None, Some(pts)) if mid.is_none() => {
            if pts.len() < 2 {
                return Err(short());
            }
            let mut out = Vec::new();
            for w in pts.windows(2) {
                let (a, b) = (flat(w[0]), flat(w[1]));
                if a.distance_to(b) < tol::SHORT_CURVE_TOL {
                    return Err(short());
                }
                out.push(Curve::Line(Line::from_points(a, b)?));
            }
            Ok(Some(out))
        }
        _ => Err(err(
            "ferro.model.invalid_location",
            "give start and end (and mid for an arc), or points for a multi-segment grid",
        )),
    }
}

fn check_grid_name(
    tx: &Transaction,
    name: &str,
    except: Option<ElementId>,
) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(err("ferro.model.invalid_name", "a grid needs a name"));
    }
    if grid_name_taken(tx.doc(), name, except) {
        return Err(err(
            "ferro.grid.name_taken",
            format!("grid {name:?} already exists"),
        ));
    }
    Ok(())
}

/// Create a grid (ADR 0015 §5): a line `start` → `end`, an arc through
/// `mid`, or a multi-segment chain through `points`, in plan (z ignored).
/// Without `name` it continues the last grid's sequence (`1, 2, 3` or `A,
/// B, C`). `extent` limits it to elevations `bottom`..`top`; without it
/// the grid spans every level. Fails with `ferro.grid.too_short`,
/// `ferro.grid.name_taken`, `ferro.model.invalid_name`,
/// `ferro.model.invalid_location`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateGrid {
    #[serde(default)]
    pub start: Option<Point3>,
    #[serde(default)]
    pub end: Option<Point3>,
    #[serde(default)]
    pub mid: Option<Point3>,
    #[serde(default)]
    pub points: Option<Vec<Point3>>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub extent: Option<GridExtent>,
}

impl Command for CreateGrid {
    const NAME: &'static str = "create_grid";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let curves =
            grid_curves(self.start, self.end, self.mid, &self.points)?.ok_or_else(|| {
                err(
                    "ferro.model.invalid_location",
                    "give start and end (and mid for an arc), or points",
                )
            })?;
        let name = match &self.name {
            Some(n) => {
                check_grid_name(tx, n, None)?;
                n.clone()
            }
            None => next_grid_name(tx.doc()),
        };
        let id = tx.create(
            Category::Grids,
            Some(name.clone()),
            None,
            ElementBody::Grid(Grid {
                curves,
                extent: self.extent,
            }),
        )?;
        Ok(json!({ "element": id, "name": name }))
    }
}

/// Change a grid; omitted fields keep their value. New `start`/`end`
/// (+ `mid`) or `points` replace its curves (a move, refused on a pinned
/// grid); `extent` sets its elevations and `clear_extent: true` makes it
/// span every level again. Fails like [`CreateGrid`], and with
/// `ferro.model.wrong_type` for a non-grid.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetGrid {
    pub grid: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub start: Option<Point3>,
    #[serde(default)]
    pub end: Option<Point3>,
    #[serde(default)]
    pub mid: Option<Point3>,
    #[serde(default)]
    pub points: Option<Vec<Point3>>,
    #[serde(default)]
    pub extent: Option<GridExtent>,
    #[serde(default)]
    pub clear_extent: bool,
}

impl Command for SetGrid {
    const NAME: &'static str = "set_grid";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.grid;
        if !matches!(tx.element(id)?.body, ElementBody::Grid(_)) {
            return Err(err("ferro.model.wrong_type", format!("{id} is not a grid")).on(id));
        }
        if let Some(n) = &self.name {
            check_grid_name(tx, n, Some(id)).map_err(|e| e.on(id))?;
        }
        let curves =
            grid_curves(self.start, self.end, self.mid, &self.points).map_err(|e| e.on(id))?;
        let s = self.clone();
        tx.modify(id, |e| {
            if let Some(n) = s.name {
                e.name = Some(n);
            }
            if let ElementBody::Grid(g) = &mut e.body {
                if let Some(c) = curves {
                    g.curves = c;
                }
                if s.clear_extent {
                    g.extent = None;
                }
                if let Some(x) = s.extent {
                    g.extent = Some(x);
                }
            }
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

fn check_plane_name(
    tx: &Transaction,
    name: &str,
    except: Option<ElementId>,
) -> Result<(), CommandError> {
    if name.trim().is_empty() {
        return Err(err("ferro.model.invalid_name", "a name cannot be blank"));
    }
    let taken = tx.doc().by_category(Category::ReferencePlanes).any(|e| {
        Some(e.id) != except
            && matches!(e.body, ElementBody::ReferencePlane(_))
            && e.name.as_deref() == Some(name)
    });
    if taken {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{name:?} already exists"),
        ));
    }
    Ok(())
}

fn degenerate() -> CommandError {
    err(
        "ferro.reference_plane.degenerate",
        "a reference plane needs a normal and an x direction across it (or 3 points not on one line)",
    )
}

/// Create a reference plane (ADR 0015 §5): `origin`, `normal` and an
/// in-plane `x_dir` (projected onto the plane; default the world X or Y
/// axis), or three `points` (origin between the first two, x along them,
/// through the third). `half_size {u, v}` is the drawn rectangle (default
/// 2.5 m, or the span of the points). Names are unique among reference
/// planes. Fails with `ferro.reference_plane.degenerate`,
/// `ferro.model.duplicate_name`, `ferro.model.invalid_name`,
/// `ferro.model.invalid_location`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateReferencePlane {
    #[serde(default)]
    pub origin: Option<Point3>,
    #[serde(default)]
    pub normal: Option<crate::math::Vec3>,
    #[serde(default)]
    pub x_dir: Option<crate::math::Vec3>,
    #[serde(default)]
    pub points: Option<Vec<Point3>>,
    #[serde(default)]
    pub half_size: Option<HalfSize>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateReferencePlane {
    const NAME: &'static str = "create_reference_plane";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        use crate::math::Vec3;
        let (origin, normal, x_hint, half) = match (&self.points, self.origin, self.normal) {
            (Some(p), None, None) if self.x_dir.is_none() => {
                let [a, b, c] = p.as_slice() else {
                    return Err(err("ferro.model.invalid_location", "give exactly 3 points"));
                };
                let x = *b - *a;
                let n = x.cross(*c - *a);
                let xl = x.length();
                let height = if xl > 0.0 { n.length() / xl } else { 0.0 };
                let mid = Point3::midpoint(*a, *b);
                // The rectangle spans a→b and reaches the third point.
                let half = HalfSize {
                    u: Length::from_mm(xl / 2.0),
                    v: Length::from_mm(height),
                };
                (mid, n, x, half)
            }
            (None, Some(o), Some(n)) => {
                let seed = if n.is_parallel(Vec3::X) {
                    Vec3::Y
                } else {
                    Vec3::X
                };
                let d = Length::from_mm(DEFAULT_REFERENCE_PLANE_HALF);
                (o, n, self.x_dir.unwrap_or(seed), HalfSize { u: d, v: d })
            }
            _ => {
                return Err(err(
                    "ferro.model.invalid_location",
                    "give origin and normal (and x_dir), or 3 points",
                ))
            }
        };
        let (normal, x_dir) = plane_frame(normal, x_hint).ok_or_else(degenerate)?;
        if let Some(n) = &self.name {
            check_plane_name(tx, n, None)?;
        }
        let id = tx.create(
            Category::ReferencePlanes,
            self.name.clone(),
            None,
            ElementBody::ReferencePlane(ReferencePlane {
                origin,
                normal,
                x_dir,
                half_size: self.half_size.unwrap_or(half),
            }),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Change a reference plane; omitted fields keep their value. A new
/// `normal` keeps the old x direction projected onto the plane unless
/// `x_dir` is given. Moving or turning it is a move (refused when pinned).
/// Fails like [`CreateReferencePlane`], and with `ferro.model.wrong_type`
/// for a non-reference plane.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetReferencePlane {
    pub reference_plane: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub origin: Option<Point3>,
    #[serde(default)]
    pub normal: Option<crate::math::Vec3>,
    #[serde(default)]
    pub x_dir: Option<crate::math::Vec3>,
    #[serde(default)]
    pub half_size: Option<HalfSize>,
}

impl Command for SetReferencePlane {
    const NAME: &'static str = "set_reference_plane";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.reference_plane;
        let ElementBody::ReferencePlane(r) = &tx.element(id)?.body else {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{id} is not a reference plane"),
            )
            .on(id));
        };
        let (normal, x_dir) = plane_frame(
            self.normal.unwrap_or(r.normal),
            self.x_dir.unwrap_or(r.x_dir),
        )
        .ok_or_else(|| degenerate().on(id))?;
        if let Some(n) = &self.name {
            check_plane_name(tx, n, Some(id)).map_err(|e| e.on(id))?;
        }
        let s = self.clone();
        tx.modify(id, |e| {
            if let Some(n) = s.name {
                e.name = Some(n);
            }
            if let ElementBody::ReferencePlane(r) = &mut e.body {
                r.origin = s.origin.unwrap_or(r.origin);
                r.normal = normal;
                r.x_dir = x_dir;
                r.half_size = s.half_size.unwrap_or(r.half_size);
            }
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

/// Create a reference line (ADR 0003 §1; SketchUp: a guide line): an
/// infinite line through `origin` along `direction`, or through two
/// `points`. Category `ReferencePlanes`; moved and erased with the usual
/// commands. Fails with `ferro.geom.degenerate` (zero direction or
/// coincident points), `ferro.model.invalid_location` (neither or both
/// forms) and `ferro.model.out_of_extent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateReferenceLine {
    #[serde(default)]
    pub origin: Option<Point3>,
    #[serde(default)]
    pub direction: Option<crate::math::Vec3>,
    #[serde(default)]
    pub points: Option<Vec<Point3>>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateReferenceLine {
    const NAME: &'static str = "create_reference_line";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let (origin, direction) = match (&self.points, self.origin, self.direction) {
            (Some(p), None, None) => {
                let [a, b] = p.as_slice() else {
                    return Err(err("ferro.model.invalid_location", "give exactly 2 points"));
                };
                (*a, *b - *a)
            }
            (None, Some(o), Some(d)) => (o, d),
            _ => {
                return Err(err(
                    "ferro.model.invalid_location",
                    "give origin and direction, or 2 points",
                ))
            }
        };
        let line = ReferenceLine::new(origin, direction).ok_or_else(|| {
            err(
                "ferro.geom.degenerate",
                "a reference line needs a direction (2 distinct points)",
            )
        })?;
        let id = tx.create(
            Category::ReferencePlanes,
            self.name.clone(),
            None,
            ElementBody::ReferenceLine(line),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Create a reference point (ADR 0003 §1; SketchUp: a guide point) at
/// `point`. Category `ReferencePlanes`; moved and erased with the usual
/// commands. Fails with `ferro.model.out_of_extent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateReferencePoint {
    #[serde(deserialize_with = "Option::deserialize")]
    pub point: Option<Point3>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateReferencePoint {
    const NAME: &'static str = "create_reference_point";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let Some(point) = self.point else {
            return Err(err("ferro.model.invalid_location", "give a point"));
        };
        let id = tx.create(
            Category::ReferencePlanes,
            self.name.clone(),
            None,
            ElementBody::ReferencePoint(ReferencePoint { point }),
        )?;
        Ok(json!({ "element": id }))
    }
}

// --------------------------------------------------------------- transforms

/// Move a grid rigidly: its curves follow `t` and its extent shifts by `dz`.
pub(super) fn transform_grid(g: &mut Grid, t: &Transform, dz: f64) -> Result<(), CommandError> {
    let down = Transform::translation(crate::math::Vec3::new(0.0, 0.0, -dz));
    g.curves = g
        .curves
        .iter()
        .map(|c| c.transformed(t).and_then(|c| c.transformed(&down)))
        .collect::<Result<_, _>>()?;
    if let Some(x) = &mut g.extent {
        x.bottom = Length::from_mm(x.bottom.mm() + dz);
        x.top = Length::from_mm(x.top.mm() + dz);
    }
    Ok(())
}

/// Move a reference plane rigidly.
pub(super) fn transform_reference_plane(r: &mut ReferencePlane, t: &Transform) {
    r.origin = t.apply(r.origin);
    r.normal = t.apply_vec(r.normal);
    r.x_dir = t.apply_vec(r.x_dir);
}

/// Give a copied grid the next free name (Revit numbers copies on).
pub(super) fn rename_copied_grid(tx: &mut Transaction, id: ElementId) -> Result<(), CommandError> {
    if !matches!(tx.element(id)?.body, ElementBody::Grid(_)) {
        return Ok(());
    }
    let name = next_grid_name(tx.doc());
    tx.modify(id, |e| {
        e.name = Some(name);
        Ok(())
    })
}

/// Move a reference line rigidly.
pub(super) fn transform_reference_line(r: &mut ReferenceLine, t: &Transform) {
    r.origin = t.apply(r.origin);
    r.direction = t.apply_vec(r.direction);
}
