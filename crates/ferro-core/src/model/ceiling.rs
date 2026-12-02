//! Ceilings (ADR 0015 §5): a plan outline whose underside sits at
//! level + offset, optionally sloped from one edge, and the ceiling type
//! holding its layers. Geometry is regenerated from these inputs. Lengths
//! in mm, angles in radians.

use super::bim::CompoundStructure;
use super::generate::{level_elevation, GenIssue};
use super::slab::{self, HeightPlane, Slope};
use super::{Document, Element, ElementBody};
use crate::geom::predicates::{polygon_is_simple, signed_area2};
use crate::math::{tol, Length, Point2};
use crate::topo::Body;
use serde::{Deserialize, Serialize};

/// Default ceiling thickness when a ceiling has no type (mm).
pub const DEFAULT_CEILING_THICKNESS: f64 = 25.0;

/// A ceiling type (system family type, D-70): layers from top to bottom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CeilingType {
    pub structure: CompoundStructure,
}

/// A ceiling instance: a plan outline (mm) whose underside sits at level +
/// `offset` and which extends up by the type thickness. Type =
/// `Element::type_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Ceiling {
    pub outer: Vec<Point2>,
    #[serde(default)]
    pub holes: Vec<Vec<Point2>>,
    #[serde(default)]
    pub offset: Length,
    /// The underside rises from one outline edge (Revit slope arrow).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<Slope>,
    /// Derived geometry (regenerated).
    #[serde(default)]
    pub geometry: Body,
}

/// Compound structure of a ceiling from its type (default single 25 mm
/// layer).
pub fn ceiling_structure(doc: &Document, e: &Element) -> CompoundStructure {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::CeilingType(t)) => t.structure.clone(),
        _ => CompoundStructure::single(Length::from_mm(DEFAULT_CEILING_THICKNESS)),
    }
}

/// Checks a plan outline and its holes: at least 3 finite points, edges
/// of at least `SHORT_CURVE_TOL`, an area, no crossing. Fails with
/// `open_code` (too few points, no area), `ferro.geom.short_curve` or
/// `ferro.geom.self_intersecting_profile`.
pub fn check_outline(
    outer: &[Point2],
    holes: &[Vec<Point2>],
    open_code: &'static str,
) -> Result<(), (&'static str, String)> {
    for (i, l) in std::iter::once(outer)
        .chain(holes.iter().map(|h| h.as_slice()))
        .enumerate()
    {
        let what = if i == 0 { "outline" } else { "hole" };
        let n = l.len();
        if n < 3 || l.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return Err((
                open_code,
                format!("the {what} needs at least 3 finite points"),
            ));
        }
        if (0..n).any(|k| l[k].distance_to(l[(k + 1) % n]) < tol::SHORT_CURVE_TOL) {
            return Err((
                "ferro.geom.short_curve",
                format!("an {what} edge is too short"),
            ));
        }
        if signed_area2(l).abs() * 0.5 < tol::SHORT_CURVE_TOL * tol::SHORT_CURVE_TOL {
            return Err((open_code, format!("the {what} has no area")));
        }
        if !polygon_is_simple(l) {
            return Err((
                "ferro.geom.self_intersecting_profile",
                format!("the {what} crosses itself"),
            ));
        }
    }
    Ok(())
}

/// Build a ceiling body: the outline at level + offset (sloped when it has
/// a slope), extruded up by the type thickness measured square to the
/// underside. Fails with `ferro.ceiling.open_outline`,
/// `ferro.ceiling.slope_edge`, `ferro.ceiling.thin` and `ferro.geom.*`.
pub fn ceiling_body(doc: &Document, e: &Element, c: &Ceiling) -> Result<Body, GenIssue> {
    let fail = |(code, msg): (&'static str, String)| GenIssue::error(code, msg, e.id);
    check_outline(&c.outer, &c.holes, "ferro.ceiling.open_outline").map_err(fail)?;
    let t = ceiling_structure(doc, e).thickness();
    if t < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.ceiling.thin",
            "ceiling type has no thickness",
            e.id,
        ));
    }
    let z = level_elevation(doc, e.level_id) + c.offset.mm();
    let under = match &c.slope {
        Some(s) => s
            .plane(&c.outer, z, "ferro.ceiling.slope_edge")
            .map_err(fail)?,
        None => HeightPlane::flat(z),
    };
    let top = under.shifted(under.vertical_thickness(t));
    slab::prism(&c.outer, &c.holes, top, under)
        .map_err(|err| GenIssue::error(err.code(), err.to_string(), e.id))
}
