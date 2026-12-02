//! `CurveEdge`s through booleans (ADR 0030 amendment 2, M7-24.6.4): an arc
//! of `a` away from the tool keeps its id, one the tool cuts is reported
//! deleted, and an arc of the tool that survives is added. Lengths in mm.

use ferro_core::algo::{imprint_curves, push_pull_face, BooleanOp, Kernel, KernelResult};
use ferro_core::geom::{Arc, Curve, CurveChain};
use ferro_core::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use ferro_core::topo::{Body, CurveEdgeId};
use ferro_kernel::SolidcoreKernel;

/// 0° and 30° about Z through the origin, each also 5 km away.
fn places() -> Vec<Transform> {
    let mut v = Vec::new();
    for far in [0.0, 5.0e6] {
        for deg in [0.0, 30.0] {
            v.push(
                Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(deg))
                    .then(&Transform::translation(Vec3::new(far, far, 0.0))),
            );
        }
    }
    v
}

/// Axis-aligned box from `lo` to `hi`.
fn cuboid(lo: [f64; 3], hi: [f64; 3]) -> Body {
    let [x0, y0, z0] = lo;
    let [x1, y1, z1] = hi;
    let p = [
        Point3::new(x0, y0, z0),
        Point3::new(x1, y0, z0),
        Point3::new(x1, y1, z0),
        Point3::new(x0, y1, z0),
        Point3::new(x0, y0, z1),
        Point3::new(x1, y0, z1),
        Point3::new(x1, y1, z1),
        Point3::new(x0, y1, z1),
    ];
    let faces = vec![
        vec![0, 3, 2, 1],
        vec![4, 5, 6, 7],
        vec![0, 1, 5, 4],
        vec![1, 2, 6, 5],
        vec![2, 3, 7, 6],
        vec![3, 0, 4, 7],
    ];
    Body::from_polygons(&p, &faces).expect("box").0
}

/// A 4 × 3 × 1 m box starting at `x0` with a half-disc boss (radius 1 m,
/// 300 mm high) on its top, its centre on the south edge at `x0 + 2000`;
/// with the arc at the boss's foot.
fn boss(x0: f64) -> (Body, CurveEdgeId) {
    let mut b = cuboid([x0, 0.0, 0.0], [x0 + 4000.0, 3000.0, 1000.0]);
    let top = b
        .face_ids()
        .find(|f| b.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.5))
        .expect("top");
    let p = |x: f64, y: f64| Point3::new(x0 + x, y, 1000.0);
    let arc = Arc::from_three_points(p(1000.0, 0.0), p(2000.0, 1000.0), p(3000.0, 0.0)).unwrap();
    let chain = CurveChain::from_curves(vec![Curve::Arc(arc)]).unwrap();
    let (imp, _) = imprint_curves(&mut b, top, &chain, None).expect("imprint");
    push_pull_face(&mut b, imp.new_faces[0], 300.0).expect("boss");
    b.validate_solid().expect("valid boss");
    (b, imp.curve_edges[0])
}

fn run(op: BooleanOp, a: &Body, b: &Body, what: &str) -> KernelResult {
    let r = SolidcoreKernel::new()
        .boolean(op, a, b)
        .unwrap_or_else(|e| panic!("{what}: {} ({})", e.message, e.code));
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{what}: invalid result: {e}"));
    r
}

/// The arc of the curve edge `r` created with no parent whose centre is
/// nearest `at` (the boss's foot; push / pull may also carry it to the top).
fn created_arc(r: &KernelResult, at: Point3, what: &str) -> (CurveEdgeId, Arc) {
    r.lineage
        .curve_edges_created
        .iter()
        .filter(|(_, from)| from.is_none())
        .filter_map(|(id, _)| match &r.body.curve_edge(*id).ok()?.curve {
            Curve::Arc(a) => Some((*id, *a)),
            _ => None,
        })
        .min_by(|x, y| {
            x.1.center()
                .distance_to(at)
                .total_cmp(&y.1.center().distance_to(at))
        })
        .unwrap_or_else(|| panic!("{what}: created {:?}", r.lineage.curve_edges_created))
}

fn placed(mut b: Body, t: &Transform) -> Body {
    b.transform(t);
    b
}

#[test]
fn a_boolean_away_from_the_arc_keeps_its_curve_edge() {
    for t in places() {
        let (a, id) = boss(0.0);
        let a = placed(a, &t);
        let notch = placed(
            cuboid([3500.0, 2500.0, 500.0], [4500.0, 3500.0, 1500.0]),
            &t,
        );
        let what = format!("{t:?}");
        let r = run(BooleanOp::Difference, &a, &notch, &what);
        let before = a.curve_edge(id).unwrap();
        let after = r
            .body
            .curve_edge(id)
            .unwrap_or_else(|e| panic!("{what}: {e}"));
        assert_eq!(after, before, "{what}: same edges, same arc");
        assert!(r.lineage.curve_edges_deleted.is_empty(), "{what}");
        let v = r.body.volume();
        let want = a.volume() - 1.25e8;
        assert!(
            ((v - want) / want).abs() < 1e-9,
            "{what}: volume {v}, expected {want}"
        );
    }
}

#[test]
fn a_cut_through_the_arc_drops_it_and_reports_it() {
    for t in places() {
        let (a, id) = boss(0.0);
        let a = placed(a, &t);
        let slot = placed(
            cuboid([1900.0, -500.0, 500.0], [2100.0, 2000.0, 2000.0]),
            &t,
        );
        let what = format!("{t:?}");
        let r = run(BooleanOp::Difference, &a, &slot, &what);
        assert!(r.body.curve_edge(id).is_err(), "{what}");
        assert!(r.lineage.curve_edges_deleted.contains(&id), "{what}");
        for d in &r.lineage.curve_edges_deleted {
            assert!(
                a.curve_edge(*d).is_ok() && r.body.curve_edge(*d).is_err(),
                "{what}"
            );
        }
    }
}

#[test]
fn a_tool_arc_that_survives_is_added_to_the_result() {
    for t in places() {
        // The boss box overlaps a 1 m cube by 500 mm; its arc lies clear of it.
        let a = placed(cuboid([0.0; 3], [1000.0; 3]), &t);
        let (b, id) = boss(500.0);
        let b = placed(b, &t);
        let what = format!("{t:?}");
        let r = run(BooleanOp::Union, &a, &b, &what);
        let want = b.curve_edge(id).unwrap();
        let Curve::Arc(foot) = &want.curve else {
            panic!("arc")
        };
        let (new, arc) = created_arc(&r, foot.center(), &what);
        let got = r.body.curve_edge(new).unwrap();
        assert_eq!(Curve::Arc(arc), want.curve, "{what}: the tool's exact arc");
        assert_eq!(
            got.edges.len(),
            want.edges.len(),
            "{what}: every facet edge"
        );
        let v = r.body.volume();
        let expect = a.volume() + b.volume() - 5.0e8;
        assert!(
            ((v - expect) / expect).abs() < 1e-9,
            "{what}: volume {v}, expected {expect}"
        );
    }
}

#[test]
fn a_tool_arc_snapped_onto_a_plane_of_a_moves_with_it() {
    // The tool sits 0.004 mm high (inside VERTEX_TOL): its top snaps onto the
    // cube's top, and its arc comes along exactly.
    for dz in [0.004, -0.009] {
        let a = cuboid([0.0; 3], [1000.0; 3]);
        let (mut b, _) = boss(500.0);
        b.transform(&Transform::translation(Vec3::new(0.0, 0.0, dz)));
        let r = run(BooleanOp::Union, &a, &b, &format!("{dz}"));
        let (_, arc) = created_arc(&r, Point3::new(2500.0, 0.0, 1000.0), &format!("{dz}"));
        assert!(
            (arc.center().z - 1000.0).abs() < 1e-9,
            "{dz}: arc at {}",
            arc.center().z
        );
    }
}

#[test]
fn a_tool_arc_beyond_tolerance_stays_where_it_is() {
    // 0.02 mm high: no snap; the cube's top and the tool's top are two faces.
    let a = cuboid([0.0; 3], [1000.0; 3]);
    let (mut b, _) = boss(500.0);
    b.transform(&Transform::translation(Vec3::new(0.0, 0.0, 0.02)));
    let r = run(BooleanOp::Union, &a, &b, "0.02");
    let (_, arc) = created_arc(&r, Point3::new(2500.0, 0.0, 1000.0), "0.02");
    assert!((arc.center().z - 1000.02).abs() < 1e-9);
}

#[test]
fn curve_edges_through_a_boolean_are_deterministic() {
    let a = cuboid([0.0; 3], [1000.0; 3]);
    let (b, _) = boss(500.0);
    let r1 = run(BooleanOp::Union, &a, &b, "first");
    let r2 = run(BooleanOp::Union, &a, &b, "second");
    assert_eq!(r1, r2);
}

#[test]
fn a_tool_arc_on_one_of_a_is_not_added_twice() {
    // The same boss twice: the tool's arc lies on a's, which keeps its id.
    let (a, id) = boss(0.0);
    let r = run(BooleanOp::Union, &a, &a.clone(), "same boss");
    assert_eq!(r.body.curve_edge(id).unwrap(), a.curve_edge(id).unwrap());
    assert!(r.lineage.curve_edges_created.is_empty(), "{:?}", r.lineage);
    assert!(r.lineage.curve_edges_deleted.is_empty(), "{:?}", r.lineage);
}
