//! Foundations (ADR 0015 §5, category `structural_foundation`): isolated
//! pad footings, wall (strip) footings hosted by their wall, and
//! foundation slabs. Each hangs down from its top by its type's thickness;
//! geometry is a regenerated cache.

use super::bim::{CompoundStructure, Wall};
use super::generate::{level_elevation, wall_layout, GenIssue};
use super::{Document, Element, ElementBody, ElementId};
use crate::algo::{extrude_profile, offset_curve};
use crate::geom::{Curve, CurveLoop, Line, Plane, Profile, ProfileShape};
use crate::math::{tol, Angle, Length, Point2, Point3, Transform, Vec3};
use crate::topo::Body;
use serde::{Deserialize, Serialize};

/// What a foundation is (Revit isolated footing, wall foundation,
/// foundation slab). Stable names `isolated`, `wall`, `slab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FoundationKind {
    Isolated,
    Wall,
    Slab,
}

impl FoundationKind {
    /// The stable name.
    pub fn name(&self) -> &'static str {
        match self {
            FoundationKind::Isolated => "isolated",
            FoundationKind::Wall => "wall",
            FoundationKind::Slab => "slab",
        }
    }
}

/// Default pad of an isolated footing type: 1500 × 1500 mm.
pub fn default_pad_profile() -> ProfileShape {
    ProfileShape::Rectangle {
        w: Length::from_mm(1500.0),
        d: Length::from_mm(1500.0),
    }
}

/// A foundation type (ADR 0015 §5). `kind` (saved as `foundation_kind`)
/// matches its foundations.
/// Isolated: `profile` (the pad in plan, u along the instance rotation)
/// and `thickness`. Wall: `thickness` and either `width` (a bearing
/// footing centred under the wall) or `heel` / `toe` (a retaining footing
/// reaching `heel` beyond the wall's interior face and `toe` beyond its
/// exterior face). Slab: `structure` (layers; a single layer of
/// `thickness` when absent). Lengths in mm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FoundationType {
    #[serde(rename = "foundation_kind")]
    pub kind: FoundationKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<ProfileShape>,
    #[serde(default)]
    pub thickness: Length,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Length>,
    #[serde(default)]
    pub heel: Length,
    #[serde(default)]
    pub toe: Length,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structure: Option<CompoundStructure>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl FoundationType {
    /// The default type of `kind`: a 1500 × 1500 × 500 pad, a 900 × 300
    /// bearing footing or a 300 mm slab.
    pub fn default_of(kind: FoundationKind) -> FoundationType {
        let t = |mm: f64| Length::from_mm(mm);
        FoundationType {
            kind,
            profile: (kind == FoundationKind::Isolated).then(default_pad_profile),
            thickness: t(match kind {
                FoundationKind::Isolated => 500.0,
                FoundationKind::Wall | FoundationKind::Slab => 300.0,
            }),
            width: (kind == FoundationKind::Wall).then(|| t(900.0)),
            heel: Length::ZERO,
            toe: Length::ZERO,
            structure: None,
            material: None,
        }
    }

    /// Total depth (mm): the slab layers, else `thickness`.
    pub fn depth(&self) -> f64 {
        match (&self.kind, &self.structure) {
            (FoundationKind::Slab, Some(s)) => s.thickness(),
            _ => self.thickness.mm(),
        }
    }
}

/// A foundation instance. Level = `Element::level_id`, type =
/// `Element::type_id`, host = `Element::host_id` (the wall of a wall
/// foundation). `kind` is saved as `foundation_kind`. `offset` puts the
/// top above the level (isolated, slab) or
/// above the wall's base (wall). Isolated: `location` (plan, z ignored) and
/// `rotation` (the pad's u axis from +X, radians). Slab: `outline` and
/// `holes` in plan (mm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Foundation {
    #[serde(rename = "foundation_kind")]
    pub kind: FoundationKind,
    #[serde(default)]
    pub location: Point3,
    #[serde(default)]
    pub rotation: Angle,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outline: Vec<Point2>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holes: Vec<Vec<Point2>>,
    #[serde(default)]
    pub offset: Length,
    /// Derived geometry (regenerated).
    #[serde(default)]
    pub geometry: Body,
}

impl Foundation {
    /// Points that place it (pins, ADR 0008): the location, or the outline.
    pub fn placement_points(&self) -> Vec<Point3> {
        match self.kind {
            FoundationKind::Isolated => {
                vec![Point3::new(self.location.x, self.location.y, 0.0)]
            }
            FoundationKind::Wall => Vec::new(),
            FoundationKind::Slab => std::iter::once(&self.outline)
                .chain(self.holes.iter())
                .flatten()
                .map(|p| Point3::new(p.x, p.y, 0.0))
                .collect(),
        }
    }
}

/// The type of a foundation, or the default of its kind.
pub fn foundation_type(doc: &Document, e: &Element, f: &Foundation) -> FoundationType {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::FoundationType(t)) => t.clone(),
        _ => FoundationType::default_of(f.kind),
    }
}

fn zero_size(e: &Element, what: &str) -> GenIssue {
    GenIssue::error(
        "ferro.foundation.zero_size",
        format!("{}: {what} must be at least 0.5 mm", e.label()),
        e.id,
    )
}

/// Build a foundation body. Fails with `ferro.foundation.zero_size` (a
/// thickness or width under 0.5 mm), `ferro.foundation.no_host` (a wall
/// foundation whose wall is gone or does not regenerate), `ferro.floor.thin`
/// (slab layers under 0.5 mm) or the outline's `ferro.geom.*` code.
pub fn foundation_body(doc: &Document, e: &Element, f: &Foundation) -> Result<Body, GenIssue> {
    let ty = foundation_type(doc, e, f);
    let geo = |err: crate::geom::GeomError| GenIssue::error(err.code(), err.to_string(), e.id);
    let depth = ty.depth();
    if !depth.is_finite() || depth + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
        return Err(match f.kind {
            FoundationKind::Slab => GenIssue::error(
                "ferro.floor.thin",
                format!("{}: the slab has no thickness", e.label()),
                e.id,
            ),
            _ => zero_size(e, "the thickness"),
        });
    }
    let profile = match f.kind {
        FoundationKind::Isolated => {
            let top = level_elevation(doc, e.level_id) + f.offset.mm();
            let r = f.rotation.rad();
            let plane = Plane::from_frame(
                Point3::new(f.location.x, f.location.y, top),
                Vec3::new(r.cos(), r.sin(), 0.0),
                Vec3::new(-r.sin(), r.cos(), 0.0),
            )
            .map_err(geo)?;
            let shape = ty.profile.clone().unwrap_or_else(default_pad_profile);
            shape.profile(&plane).map_err(|err| {
                let code = if matches!(
                    err.code(),
                    "ferro.geom.short_curve" | "ferro.geom.degenerate"
                ) {
                    "ferro.foundation.zero_size"
                } else {
                    err.code()
                };
                GenIssue::error(code, format!("{}: {err}", e.label()), e.id)
            })?
        }
        FoundationKind::Slab => {
            let top = level_elevation(doc, e.level_id) + f.offset.mm();
            let lp = |pts: &[Point2]| -> Result<CurveLoop, GenIssue> {
                let p3: Vec<Point3> = pts.iter().map(|p| Point3::new(p.x, p.y, top)).collect();
                CurveLoop::from_polygon(&p3).map_err(geo)
            };
            let holes = f
                .holes
                .iter()
                .map(|h| lp(h))
                .collect::<Result<Vec<_>, _>>()?;
            Profile::from_loops(Plane::horizontal(top), lp(&f.outline)?, holes).map_err(geo)?
        }
        FoundationKind::Wall => strip_profile(doc, e, f, &ty)?,
    };
    let (body, _) = extrude_profile(&profile, -depth)
        .map_err(|err| GenIssue::error(err.code(), err.to_string(), e.id))?;
    Ok(body)
}

/// The plan section of a wall foundation at its top: the host wall's
/// location curve offset to the footing's two edges.
fn strip_profile(
    doc: &Document,
    e: &Element,
    f: &Foundation,
    ty: &FoundationType,
) -> Result<Profile, GenIssue> {
    let no_host = |why: String| {
        GenIssue::error(
            "ferro.foundation.no_host",
            format!("{}: {why}", e.label()),
            e.id,
        )
    };
    let host = e
        .host_id
        .and_then(|h| doc.get(h))
        .ok_or_else(|| no_host("a wall foundation needs its wall".into()))?;
    let Some(w): Option<&Wall> = host.as_wall() else {
        return Err(no_host(format!("{} is not a wall", host.label())));
    };
    let lay = wall_layout(doc, host, w)
        .map_err(|i| no_host(format!("its wall does not regenerate: {}", i.message)))?;
    let (left, right) = match ty.width {
        Some(width) => {
            if width.mm() + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
                return Err(zero_size(e, "the width"));
            }
            let c = (lay.ext + lay.int) * 0.5;
            (c + width.mm() * 0.5, c - width.mm() * 0.5)
        }
        None => (lay.ext + ty.toe.mm(), lay.int - ty.heel.mm()),
    };
    if left - right + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
        return Err(zero_size(e, "the width"));
    }
    let top = lay.z0 + f.offset.mm();
    let geo = |err: crate::geom::GeomError| GenIssue::error(err.code(), err.to_string(), e.id);
    let lift = Transform::translation(Vec3::new(0.0, 0.0, top - lay.curve.start().z));
    let c = lay.curve.transformed(&lift).map_err(geo)?;
    let plane = Plane::horizontal(top);
    let edge = |off: f64| -> Result<Curve, GenIssue> {
        if off.abs() <= tol::VERTEX_TOL {
            return Ok(c.clone());
        }
        offset_curve(&c, off, &plane, tol::VERTEX_TOL)
            .map(|o| o.curve)
            .map_err(geo)
    };
    let (l, r) = (edge(left)?, edge(right)?);
    if c.is_closed() {
        let (outer, inner) = if l.length() >= r.length() {
            (l, r)
        } else {
            (r, l)
        };
        let lp = |k: Curve| CurveLoop::from_curves(vec![k]).map_err(geo);
        return Profile::from_loops(plane, lp(outer)?, vec![lp(inner)?]).map_err(geo);
    }
    let lp = CurveLoop::from_curves(vec![
        l.clone(),
        Curve::Line(Line::from_points(l.end(), r.end()).map_err(geo)?),
        r.reversed(),
        Curve::Line(Line::from_points(r.start(), l.start()).map_err(geo)?),
    ])
    .map_err(geo)?;
    Profile::from_loops(plane, lp, vec![]).map_err(geo)
}

/// Keep a foundation where it is when its level (at `elevation`, mm) is
/// deleted: the offset absorbs the elevation.
pub(crate) fn release_level(e: &mut Element, level: ElementId, elevation: f64) {
    if e.level_id != Some(level) {
        return;
    }
    if let ElementBody::Foundation(f) = &mut e.body {
        if f.kind != FoundationKind::Wall {
            f.offset = Length::from_mm(elevation + f.offset.mm());
        }
    }
}
