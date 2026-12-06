use super::{Arc, NurbsCurve};
use crate::math::tol::angle_segments;
use crate::math::{Angle, Point3};

/// How a curve is split into segments (ADR 0014 §2): a segment is split
/// until its chord deviation is at most `max_chord` (mm) and its turning
/// angle at most `max_angle`, capped at `max_segments` per curve.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TessellationSpec {
    /// Largest distance (mm) between a segment and the curve at the
    /// segment's parameter midpoint.
    pub max_chord: f64,
    /// Largest turning angle between the tangents at a segment's ends.
    pub max_angle: Angle,
    /// Most segments one curve may get.
    pub max_segments: u32,
}

impl TessellationSpec {
    /// Display preset (`ferro-scene`, never saved): 0.5 mm, 7.5°, 4096.
    pub const DISPLAY: TessellationSpec = TessellationSpec {
        max_chord: 0.5,
        max_angle: Angle::from_rad(std::f64::consts::PI / 24.0),
        max_segments: 4096,
    };
    /// Facet preset for NURBS becoming facet topology: 0.1 mm, 7.5°, 4096.
    /// Lines and arcs keep the angle-only rule of `Curve::tessellate`.
    pub const FACET: TessellationSpec = TessellationSpec {
        max_chord: 0.1,
        max_angle: Angle::from_rad(std::f64::consts::PI / 24.0),
        max_segments: 4096,
    };
}

/// Arc split by both the angle and the chord rule, both ends included.
pub(crate) fn tessellate_arc(a: &Arc, spec: &TessellationSpec) -> Vec<Point3> {
    arc_params(a, spec).iter().map(|t| a.point_at(*t)).collect()
}

/// Parameters of [`tessellate_arc`]'s points, increasing from 0 to 1.
pub(crate) fn arc_params(a: &Arc, spec: &TessellationSpec) -> Vec<f64> {
    let sweep = a.sweep().rad();
    let by_angle = angle_segments(sweep, spec.max_angle.rad().max(1e-3));
    let by_chord = if spec.max_chord > 0.0 && spec.max_chord < a.radius() {
        angle_segments(sweep, 2.0 * (1.0 - spec.max_chord / a.radius()).acos())
    } else {
        1
    };
    let n = by_angle
        .max(by_chord)
        .clamp(1, spec.max_segments.max(1) as usize);
    (0..=n).map(|i| i as f64 / n as f64).collect()
}

/// Adaptive subdivision of a NURBS curve: every span starts with
/// `degree + 1` segments, then whole passes split each segment that breaks
/// the chord or angle rule until none does or the cap is reached.
pub(crate) fn tessellate_nurbs(c: &NurbsCurve, spec: &TessellationSpec) -> Vec<Point3> {
    nurbs_params(c, spec)
        .iter()
        .map(|t| c.point_at(*t))
        .collect()
}

/// Parameters of [`tessellate_nurbs`]'s points, increasing from 0 to 1.
pub(crate) fn nurbs_params(c: &NurbsCurve, spec: &TessellationSpec) -> Vec<f64> {
    let cap = spec.max_segments.max(1) as usize;
    let mut bounds = vec![0.0];
    bounds.extend(c.knot_params());
    bounds.push(1.0);
    let per = c.degree() + 1;
    let mut ts: Vec<f64> = Vec::new();
    for w in bounds.windows(2) {
        for i in 0..per {
            ts.push(w[0] + (w[1] - w[0]) * i as f64 / per as f64);
        }
    }
    ts.push(1.0);
    if ts.len() - 1 > cap {
        let n = cap;
        ts = (0..=n).map(|i| i as f64 / n as f64).collect();
    }
    let needs_split = |a: f64, b: f64| {
        let (pa, pb) = (c.point_at(a), c.point_at(b));
        let pm = c.point_at(0.5 * (a + b));
        let chord = pb - pa;
        let len2 = chord.length_squared();
        let dev = if len2 <= f64::MIN_POSITIVE {
            pm.distance_to(pa)
        } else {
            let s = ((pm - pa).dot(chord) / len2).clamp(0.0, 1.0);
            pm.distance_to(pa + chord * s)
        };
        if dev > spec.max_chord {
            return true;
        }
        let (da, db) = (c.derivatives_at(a, 1)[0], c.derivatives_at(b, 1)[0]);
        da.angle_to(db)
            .is_some_and(|ang| ang > spec.max_angle.rad())
    };
    loop {
        let mut next = Vec::with_capacity(ts.len() * 2);
        let mut changed = false;
        let mut count = ts.len() - 1;
        next.push(ts[0]);
        for w in ts.windows(2) {
            if count < cap && needs_split(w[0], w[1]) {
                next.push(0.5 * (w[0] + w[1]));
                count += 1;
                changed = true;
            }
            next.push(w[1]);
        }
        ts = next;
        if !changed || count >= cap {
            break;
        }
    }
    ts
}
