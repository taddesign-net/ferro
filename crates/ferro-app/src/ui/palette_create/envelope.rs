//! Palette defaults for roofs and ceilings (ADR 0015 §5): over the walls of
//! the active level, or a 6 × 4 m outline at the origin when it has none.

use ferro_core::math::tol;
use ferro_core::model::keys;
use ferro_core::ops::ceiling_commands::{CreateCeiling, DEFAULT_CEILING_OFFSET};
use ferro_core::ops::roof_commands::{CreateRoof, DEFAULT_ROOF_SLOPE};
use ferro_core::{Angle, AnyCommand, Document, ElementId, Length, ParamValue, Point2, Point3};

/// Plan box (min, max), top z and thickness of the walls on `level`.
fn walls_box(doc: &Document, level: ElementId) -> Option<(Point2, Point2, f64, f64)> {
    let mut out: Option<(Point2, Point2, f64, f64)> = None;
    for e in doc
        .elements()
        .filter(|e| e.level_id == Some(level) && e.as_wall().is_some())
    {
        let Some(bb) = e.bounding_box() else { continue };
        let t = match e.param(keys::THICKNESS) {
            Some(ParamValue::Length(l)) => l.mm(),
            _ => 0.0,
        };
        out = Some(match out {
            None => (
                Point2::new(bb.min.x, bb.min.y),
                Point2::new(bb.max.x, bb.max.y),
                bb.max.z,
                t,
            ),
            Some((a, b, z, w)) => (
                Point2::new(a.x.min(bb.min.x), a.y.min(bb.min.y)),
                Point2::new(b.x.max(bb.max.x), b.y.max(bb.max.y)),
                z.max(bb.max.z),
                w.max(t),
            ),
        });
    }
    out
}

fn level_z(doc: &Document, level: ElementId) -> f64 {
    doc.get(level)
        .and_then(|l| l.as_level())
        .map_or(0.0, |l| l.elevation.mm())
}

fn rect(a: Point2, b: Point2) -> Vec<Point2> {
    vec![a, Point2::new(b.x, a.y), b, Point2::new(a.x, b.y)]
}

/// The walls' outline and the roof base above the level, or the default
/// 6 × 4 m outline with a 3 m base.
fn roof_extent(doc: &Document, level: ElementId) -> (Point2, Point2, f64) {
    match walls_box(doc, level) {
        Some((a, b, z, _)) if (b.x - a.x).min(b.y - a.y) > tol::SHORT_CURVE_TOL => {
            (a, b, z - level_z(doc, level))
        }
        _ => (Point2::new(0.0, 0.0), Point2::new(6000.0, 4000.0), 3000.0),
    }
}

/// A 30° hip roof over the walls of the level, at their top.
pub(crate) fn hip_roof(doc: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
    let level = level?;
    let (a, b, base) = roof_extent(doc, level);
    Some(
        CreateRoof {
            points: Some(rect(a, b)),
            edges: None,
            slope: Some(Angle::from_rad(DEFAULT_ROOF_SLOPE)),
            overhang: Length::ZERO,
            cut_off: None,
            profile: None,
            extrusion_start: Length::ZERO,
            extrusion_end: Length::ZERO,
            level: Some(level),
            base_offset: Length::from_mm(base),
            roof_type: None,
            name: None,
        }
        .into(),
    )
}

/// A 30° gable roof by extrusion over the walls of the level: the profile
/// spans x, swept along y.
pub(crate) fn extrusion_roof(doc: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
    let level = level?;
    let (a, b, base) = roof_extent(doc, level);
    let rise = (b.x - a.x) * 0.5 * DEFAULT_ROOF_SLOPE.tan();
    Some(
        CreateRoof {
            points: None,
            edges: None,
            slope: None,
            overhang: Length::ZERO,
            cut_off: None,
            profile: Some(vec![
                Point3::new(a.x, a.y, 0.0),
                Point3::new((a.x + b.x) * 0.5, a.y, rise),
                Point3::new(b.x, a.y, 0.0),
            ]),
            // The chain runs +x, so its right-hand normal is -y.
            extrusion_start: Length::from_mm(a.y - b.y),
            extrusion_end: Length::ZERO,
            level: Some(level),
            base_offset: Length::from_mm(base),
            roof_type: None,
            name: None,
        }
        .into(),
    )
}

/// A flat ceiling 2700 mm above the level inside the walls.
pub(crate) fn ceiling(doc: &Document, level: Option<ElementId>) -> Option<AnyCommand> {
    let level = level?;
    let (a, b) = match walls_box(doc, level) {
        Some((a, b, _, t)) if (b.x - a.x).min(b.y - a.y) > 4.0 * t + tol::SHORT_CURVE_TOL => {
            (Point2::new(a.x + t, a.y + t), Point2::new(b.x - t, b.y - t))
        }
        Some((a, b, _, _)) if (b.x - a.x).min(b.y - a.y) > tol::SHORT_CURVE_TOL => (a, b),
        _ => (Point2::new(0.0, 0.0), Point2::new(6000.0, 4000.0)),
    };
    Some(
        CreateCeiling {
            points: rect(a, b),
            holes: Vec::new(),
            level: Some(level),
            offset: Length::from_mm(DEFAULT_CEILING_OFFSET),
            slope: None,
            ceiling_type: None,
            name: None,
        }
        .into(),
    )
}
