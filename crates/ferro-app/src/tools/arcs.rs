//! Arcs drawn as exact curves (ADR 0030 §5, amendment 2): the Arc tool's
//! 2-Point (bulge), 3-Point and Pie variants build a `CurveChain` that
//! `imprint_face` keeps as one `CurveEdge`.

use super::shapes::MethodName;
use ferro_core::geom::{Arc, Curve, CurveChain, Line, Plane};
use ferro_core::{Angle, Point3, Vec3};
use std::f64::consts::TAU;

/// Arc: start, end, bulge (SketchUp 2-Point Arc); through 3 points; Pie
/// (centre, start, end: arc and two radii).
pub const ARC_METHODS: [MethodName; 3] = [
    MethodName {
        key: "arc.two_point",
        label: "2-Point (bulge)",
    },
    MethodName {
        key: "arc.three_point",
        label: "3-Point",
    },
    MethodName {
        key: "arc.pie",
        label: "Pie",
    },
];

/// The apex of the 2-Point arc from `a` to `b` whose bulge is set by `m`:
/// as far from the chord as `m` is, on its side, over the chord's middle
/// (in the plane of normal `n`). `None` without a bulge.
pub fn bulge_apex(n: Vec3, a: Point3, b: Point3, m: Point3) -> Option<Point3> {
    let chord = b - a;
    let across = n.cross(chord).normalize()?.as_vec();
    let h = (m - a).dot(across);
    (h.abs() >= 1e-6).then(|| a + chord * 0.5 + across * h)
}

/// The 2-Point arc from `a` to `b` with the bulge of `m`.
pub fn two_point(n: Vec3, a: Point3, b: Point3, m: Point3) -> Option<Arc> {
    Arc::from_three_points(a, bulge_apex(n, a, b, m)?, b).ok()
}

/// The arc from `a` through `m` to `b`.
pub fn three_point(a: Point3, m: Point3, b: Point3) -> Option<Arc> {
    Arc::from_three_points(a, m, b).ok()
}

/// The pie from centre `c`: the arc of radius |`s` − `c`| from `s`
/// counter-clockwise (about `n`) to the direction of `e`, closed by the two
/// radii. `None` when degenerate.
pub fn pie(n: Vec3, c: Point3, s: Point3, e: Point3) -> Option<CurveChain> {
    let x = s - c;
    let r = x.length();
    let y = n.cross(x);
    let frame = Plane::from_frame(c, x, y).ok()?;
    let q = frame.to_local(e);
    let mut sweep = q.y.atan2(q.x);
    if sweep <= 1e-9 {
        sweep += TAU;
    }
    if sweep >= TAU - 1e-9 {
        return None;
    }
    let arc = Arc::from_center(frame, r, Angle::ZERO, Angle::from_rad(sweep)).ok()?;
    let end = arc.end();
    CurveChain::from_curves(vec![
        Curve::Line(Line::from_points(c, s).ok()?),
        Curve::Arc(arc),
        Curve::Line(Line::from_points(end, c).ok()?),
    ])
    .ok()
}

/// One arc as a chain.
pub fn chain(arc: Arc) -> Option<CurveChain> {
    CurveChain::from_curves(vec![Curve::Arc(arc)]).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(x: f64, y: f64) -> Point3 {
        Point3::new(x, y, 0.0)
    }

    #[test]
    fn two_point_arc_has_its_apex_at_the_bulge_height() {
        let a = two_point(Vec3::Z, p(-1000.0, 0.0), p(1000.0, 0.0), p(300.0, 1000.0)).expect("arc");
        assert!(
            (a.radius() - 1000.0).abs() < 1e-6,
            "half circle: {}",
            a.radius()
        );
        assert!(a.start().distance_to(p(-1000.0, 0.0)) < 1e-6);
        assert!(a.end().distance_to(p(1000.0, 0.0)) < 1e-6);
        assert!(a.point_at(0.5).distance_to(p(0.0, 1000.0)) < 1e-6);
        let below =
            two_point(Vec3::Z, p(-1000.0, 0.0), p(1000.0, 0.0), p(-300.0, -1000.0)).expect("arc");
        assert!(
            below.point_at(0.5).distance_to(p(0.0, -1000.0)) < 1e-6,
            "a bulge below the chord bends below it"
        );
        let shallow = two_point(Vec3::Z, p(0.0, 0.0), p(1000.0, 0.0), p(500.0, 0.01)).expect("arc");
        assert!(
            (shallow.point_at(0.5).y - 0.01).abs() < 1e-6,
            "a 0.01 mm bulge is still an arc: {:?}",
            shallow.point_at(0.5)
        );
        assert!(
            (shallow.radius() / 12.5e6 - 1.0).abs() < 1e-9,
            "r = (500² + 0.01²) / 0.02"
        );
        let major =
            two_point(Vec3::Z, p(-1000.0, 0.0), p(1000.0, 0.0), p(700.0, 3000.0)).expect("arc");
        assert!(
            major.point_at(0.5).distance_to(p(0.0, 3000.0)) < 1e-6,
            "apex 3000 from the chord wherever along it the bulge point is"
        );
        assert!((major.radius() - 5000.0 / 3.0).abs() < 1e-6);
        assert!(
            two_point(Vec3::Z, p(0.0, 0.0), p(1000.0, 0.0), p(500.0, 0.0)).is_none(),
            "no bulge"
        );
        assert!(two_point(Vec3::Z, p(0.0, 0.0), p(0.0, 0.0), p(5.0, 5.0)).is_none());
    }

    #[test]
    fn three_point_arc_passes_through_its_points() {
        let a = three_point(p(0.0, 0.0), p(500.0, 200.0), p(1000.0, 0.0)).expect("arc");
        let ok = (0..=100).any(|i| a.point_at(i as f64 / 100.0).distance_to(p(500.0, 200.0)) < 1.0);
        assert!(ok);
        assert!(
            three_point(p(0.0, 0.0), p(500.0, 0.0), p(1000.0, 0.0)).is_none(),
            "collinear"
        );
    }

    #[test]
    fn pie_is_closed_and_turns_counter_clockwise() {
        let c = pie(Vec3::Z, p(0.0, 0.0), p(1000.0, 0.0), p(0.0, 500.0)).expect("pie");
        assert!(c.is_closed());
        assert_eq!(c.curves().len(), 3);
        let Curve::Arc(a) = &c.curves()[1] else {
            panic!("an arc")
        };
        assert!((a.sweep().rad() - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert!(
            a.end().distance_to(p(0.0, 1000.0)) < 1e-6,
            "at the radius, toward e"
        );
        let c = pie(Vec3::Z, p(0.0, 0.0), p(1000.0, 0.0), p(0.0, -500.0)).expect("pie");
        let Curve::Arc(a) = &c.curves()[1] else {
            panic!("an arc")
        };
        assert!(
            (a.sweep().rad() - 1.5 * std::f64::consts::PI).abs() < 1e-9,
            "270°"
        );
        assert!(pie(Vec3::Z, p(0.0, 0.0), p(0.0, 0.0), p(5.0, 0.0)).is_none());
        assert!(
            pie(Vec3::Z, p(0.0, 0.0), p(1000.0, 0.0), p(2000.0, 0.0)).is_none(),
            "no sweep"
        );
    }

    #[test]
    fn arcs_at_5_km_keep_their_radius() {
        let o = Point3::new(5.0e6, -5.0e6, 0.0);
        let a = two_point(
            Vec3::Z,
            o,
            o + Vec3::new(2000.0, 0.0, 0.0),
            o + Vec3::new(1000.0, 1000.0, 0.0),
        )
        .expect("arc");
        assert!((a.radius() - 1000.0).abs() < 1e-5);
    }
}
