//! `intersect_faces` (M7-24.11.3.1, ADR 0030 amendment 3): one transaction,
//! both Forms keep their volume, `edges` lists only the imprinted lines,
//! no crossing is `ferro.kernel.empty_result`. The real imprint is tested
//! in `ferro-kernel` and the `intersect-faces` corpus script; here a
//! stand-in kernel imprints a line across each top face.

use super::scenario_common_tests::*;
use super::solid_commands::imprinted_edges;
use super::*;
use crate::algo::{imprint_face, BooleanOp, Kernel, KernelError, KernelResult};
use crate::math::{tol, Point3, Transform, Vec3};
use crate::topo::{tests_support::box_body, Body};
use serde_json::json;
use std::sync::Arc;

/// `x` with a line across its top face at the middle of its y extent.
fn across_top(x: &Body) -> Body {
    let bb = x.bounding_box().expect("bounds");
    let y = (bb.min.y + bb.max.y) * 0.5;
    let line = [
        Point3::new(bb.min.x, y, bb.max.z),
        Point3::new(bb.max.x, y, bb.max.z),
    ];
    x.face_ids()
        .find_map(|f| {
            let mut out = x.clone();
            imprint_face(&mut out, f, &line, false).ok().map(|_| out)
        })
        .expect("a flat top face")
}

/// Imprints across both top faces when the bounding boxes overlap, else
/// returns both operands unchanged.
struct ImprintKernel;

impl Kernel for ImprintKernel {
    fn name(&self) -> &'static str {
        "imprint-test"
    }
    fn boolean(&self, _: BooleanOp, _: &Body, _: &Body) -> Result<KernelResult, KernelError> {
        Err(KernelError::new(KernelError::UNSUPPORTED, "imprint only"))
    }
    fn intersect_faces(&self, a: &Body, b: &Body) -> Result<[KernelResult; 2], KernelError> {
        let (Some(ba), Some(bb)) = (a.bounding_box(), b.bounding_box()) else {
            return Err(KernelError::new(KernelError::NOT_SOLID, "empty"));
        };
        let meet = ba.min.x < bb.max.x
            && bb.min.x < ba.max.x
            && ba.min.y < bb.max.y
            && bb.min.y < ba.max.y
            && ba.min.z < bb.max.z
            && bb.min.z < ba.max.z;
        let result = |x: &Body| {
            let body = if meet { across_top(x) } else { x.clone() };
            KernelResult {
                faces: body.face_ids().map(|f| (f, Vec::new())).collect(),
                lineage: crate::topo::Lineage {
                    kept: x.face_ids().collect(),
                    created: body
                        .face_ids()
                        .filter(|f| x.face(*f).is_err())
                        .map(|f| (f, None))
                        .collect(),
                    ..Default::default()
                },
                body,
            }
        };
        Ok([result(a), result(b)])
    }
}

fn imprint_session() -> Session {
    session().with_kernel(Arc::new(ImprintKernel))
}

#[test]
fn intersect_faces_imprints_both_forms_in_one_step() {
    let mut s = imprint_session();
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let b = boxed(&mut s, [500.0, 500.0, 500.0], 1000.0, 1000.0, 1000.0);
    let (va, vb) = (geometry(&s, a).volume(), geometry(&s, b).volume());
    let before = snapshot(&s);
    let depth = s.undo_depth();
    let o = run(&mut s, "intersect_faces", json!({"target": a, "other": b}));
    assert_eq!(o.output["element"], json!(a));
    assert_eq!(o.output["other"], json!(b));
    for (k, e) in [("element", a), ("other", b)] {
        let g = geometry(&s, e);
        assert_eq!(g.face_count(), 7, "{k}");
        let edges = o.output["edges"][k].as_array().expect("edges");
        assert_eq!(edges.len(), 1, "only the imprinted line: {}", o.output);
        assert!(o.output["lineage"][k].is_object());
    }
    assert!(tol::eq_len(geometry(&s, a).volume(), va));
    assert!(tol::eq_len(geometry(&s, b).volume(), vb));
    assert_eq!(s.undo_depth(), depth + 1);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "undo byte-equal");
}

#[test]
fn intersect_faces_refusals_change_nothing() {
    let mut s = imprint_session();
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let far = boxed(&mut s, [5000.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let before = snapshot(&s);
    for (args, code) in [
        (
            json!({"target": a, "other": far}),
            "ferro.kernel.empty_result",
        ),
        (json!({"target": a, "other": a}), "ferro.ops.same_element"),
        (json!({"target": a, "other": 9999}), "ferro.model.not_found"),
    ] {
        let e = try_run(&mut s, "intersect_faces", args.clone()).expect_err("refused");
        assert_eq!(e[0].code, code, "{args}");
        assert_eq!(snapshot(&s), before);
    }
    // Without a kernel.
    let mut bare = session();
    let a = boxed(&mut bare, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let b = boxed(&mut bare, [500.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let e = try_run(
        &mut bare,
        "intersect_faces",
        json!({"target": a, "other": b}),
    )
    .expect_err("refused");
    assert_eq!(e[0].code, "ferro.kernel.unavailable");
}

#[test]
fn imprinted_edges_counts_new_lines_only_at_any_angle_and_far_out() {
    for (deg, at) in [
        (0.0_f64, Vec3::new(0.0, 0.0, 0.0)),
        (30.0, Vec3::new(0.0, 0.0, 0.0)),
        (45.0, Vec3::new(0.0, 0.0, 0.0)),
        (30.0, Vec3::new(5.0e6, 5.0e6, 0.0)),
        (45.0, Vec3::new(5.0e6, -5.0e6, 0.0)),
    ] {
        let (old, _) = box_body(1000.0, 1000.0, 1000.0);
        let new = across_top(&old);
        let spin = Transform::rotation(
            Point3::new(0.0, 0.0, 0.0),
            crate::math::UnitVec3::Z,
            crate::math::Angle::from_rad(deg.to_radians()),
        );
        let t = spin.then(&Transform::translation(at));
        let (mut o, mut n) = (old.clone(), new.clone());
        o.transform(&t);
        n.transform(&t);
        // The split pieces of the top face's old edges are not new lines.
        assert_eq!(imprinted_edges(&o, &n).len(), 1, "{deg}° at {at:?}");
        assert!(imprinted_edges(&o, &o).is_empty(), "{deg}° at {at:?}");
        // Within VERTEX_TOL of the old edges still counts as the old edges.
        let mut near = n.clone();
        near.transform(&Transform::translation(Vec3::new(
            0.0,
            0.0,
            tol::VERTEX_TOL * 0.4,
        )));
        assert_eq!(imprinted_edges(&o, &near).len(), 1, "{deg}° at {at:?} near");
    }
}
