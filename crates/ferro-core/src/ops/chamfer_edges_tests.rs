//! `chamfer_edges` (M7-24.11.4.1) and `fillet_edges` (M7-24.11.5.1), ADR
//! 0030 amendment 3: one transaction on
//! one Form, `faces` lists the new chamfer faces, the argument checks come
//! before the kernel and its failures name the element. The real chamfer is
//! tested in `ferro-kernel` and the `chamfer-edges` corpus script; here a
//! stand-in kernel records what it was asked and splits the top face.

use super::scenario_common_tests::*;
use super::*;
use crate::algo::{imprint_face, BooleanOp, Kernel, KernelError, KernelResult};
use crate::math::Point3;
use crate::topo::{Body, EdgeId, Lineage};
use serde_json::json;
use std::sync::{Arc, Mutex};

/// Splits the top face in two and reports the new half as a chamfer face
/// with no source; refuses a distance of 999 mm as having no room.
struct ChamferKernel(Mutex<Vec<(Vec<EdgeId>, f64)>>);

impl Kernel for ChamferKernel {
    fn name(&self) -> &'static str {
        "chamfer-test"
    }
    fn boolean(&self, _: BooleanOp, _: &Body, _: &Body) -> Result<KernelResult, KernelError> {
        Err(KernelError::new(KernelError::UNSUPPORTED, "chamfer only"))
    }
    fn fillet_edges(
        &self,
        body: &Body,
        edges: &[EdgeId],
        radius: f64,
    ) -> Result<KernelResult, KernelError> {
        self.chamfer_edges(body, edges, radius)
    }
    fn chamfer_edges(
        &self,
        body: &Body,
        edges: &[EdgeId],
        distance: f64,
    ) -> Result<KernelResult, KernelError> {
        if let Ok(mut asked) = self.0.lock() {
            asked.push((edges.to_vec(), distance));
        }
        if (distance - 999.0).abs() < 1e-9 {
            return Err(KernelError::new(KernelError::FAILED, "no room"));
        }
        let bb = body.bounding_box().expect("bounds");
        let y = (bb.min.y + bb.max.y) * 0.5;
        let line = [
            Point3::new(bb.min.x, y, bb.max.z),
            Point3::new(bb.max.x, y, bb.max.z),
        ];
        let (out, created) = body
            .face_ids()
            .find_map(|f| {
                let mut out = body.clone();
                let (imp, _) = imprint_face(&mut out, f, &line, false).ok()?;
                Some((out, imp.faces[1]))
            })
            .expect("a flat top face");
        Ok(KernelResult {
            faces: out.face_ids().map(|f| (f, Vec::new())).collect(),
            lineage: Lineage {
                kept: body.face_ids().collect(),
                created: vec![(created, None)],
                ..Default::default()
            },
            body: out,
        })
    }
}

#[test]
fn chamfer_edges_replaces_the_body_in_one_step() {
    let k = Arc::new(ChamferKernel(Mutex::new(Vec::new())));
    let mut s = session().with_kernel(k.clone());
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let before = snapshot(&s);
    let depth = s.undo_depth();
    let o = run(
        &mut s,
        "chamfer_edges",
        json!({"element": a, "edges": [53, 56], "distance": 100}),
    );
    assert_eq!(o.output["element"], json!(a));
    let faces: Vec<crate::topo::FaceId> =
        serde_json::from_value(o.output["faces"].clone()).expect("faces");
    assert_eq!(faces.len(), 1);
    assert!(
        geometry(&s, a).face(faces[0]).is_ok(),
        "a face of the new body"
    );
    assert!(o.output["lineage"].is_object());
    assert_eq!(geometry(&s, a).face_count(), 7);
    let asked = k.0.lock().map(|v| v.clone()).unwrap_or_default();
    assert_eq!(asked, vec![(vec![EdgeId(53), EdgeId(56)], 100.0)]);
    assert_eq!(s.undo_depth(), depth + 1);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "undo byte-equal");
}

#[test]
fn chamfer_edges_refusals_change_nothing() {
    let k = Arc::new(ChamferKernel(Mutex::new(Vec::new())));
    let mut s = session().with_kernel(k.clone());
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let before = snapshot(&s);
    for (args, code) in [
        (
            json!({"element": a, "edges": [], "distance": 50}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "edges": [53], "distance": 0}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "edges": [53], "distance": -10}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "edges": [53], "distance": crate::math::tol::VERTEX_TOL}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "edges": [53], "distance": 50, "second_distance": 80}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "edges": [53], "distance": 50, "second_distance": 50}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "edges": [53], "distance": 999}),
            "ferro.kernel.failed",
        ),
        (
            json!({"element": 9999, "edges": [53], "distance": 50}),
            "ferro.model.not_found",
        ),
    ] {
        let e = try_run(&mut s, "chamfer_edges", args.clone()).expect_err("refused");
        assert_eq!(e[0].code, code, "{args}");
        assert_eq!(snapshot(&s), before, "{args}");
    }
    assert_eq!(e_of(&mut s, a), vec![a], "a kernel failure names the Form");
    let calls = k.0.lock().map(|v| v.len()).unwrap_or_default();
    assert_eq!(calls, 2, "argument checks come before the kernel");
    let mut bare = session();
    let b = boxed(&mut bare, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let e = try_run(
        &mut bare,
        "chamfer_edges",
        json!({"element": b, "edges": [53], "distance": 50}),
    )
    .expect_err("refused");
    assert_eq!(e[0].code, "ferro.kernel.unavailable");
}

fn e_of(s: &mut Session, a: crate::model::ElementId) -> Vec<crate::model::ElementId> {
    try_run(
        s,
        "chamfer_edges",
        json!({"element": a, "edges": [53], "distance": 999}),
    )
    .expect_err("refused")[0]
        .elements
        .clone()
}

#[test]
fn fillet_edges_replaces_the_body_in_one_step_and_refuses_like_chamfer() {
    let k = Arc::new(ChamferKernel(Mutex::new(Vec::new())));
    let mut s = session().with_kernel(k.clone());
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let before = snapshot(&s);
    let depth = s.undo_depth();
    let o = run(
        &mut s,
        "fillet_edges",
        json!({"element": a, "edges": [53], "radius": 100}),
    );
    let faces: Vec<crate::topo::FaceId> =
        serde_json::from_value(o.output["faces"].clone()).expect("faces");
    assert_eq!(faces.len(), 1);
    assert!(geometry(&s, a).face(faces[0]).is_ok());
    assert_eq!(s.undo_depth(), depth + 1);
    let asked = k.0.lock().map(|v| v.clone()).unwrap_or_default();
    assert_eq!(asked, vec![(vec![EdgeId(53)], 100.0)]);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "undo byte-equal");
    for (args, code) in [
        (
            json!({"element": a, "edges": [], "radius": 50}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "edges": [53], "radius": -1}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "edges": [53], "radius": 999}),
            "ferro.kernel.failed",
        ),
        (
            json!({"element": 9999, "edges": [53], "radius": 50}),
            "ferro.model.not_found",
        ),
    ] {
        let e = try_run(&mut s, "fillet_edges", args.clone()).expect_err("refused");
        assert_eq!(e[0].code, code, "{args}");
        assert_eq!(snapshot(&s), before, "{args}");
    }
    assert_eq!(k.0.lock().map(|v| v.len()).unwrap_or_default(), 2);
}

#[test]
fn thicken_faces_takes_either_sign_in_one_step_and_refuses_before_the_kernel() {
    let mut s = kernel_session();
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    for d in [50.0, -50.0] {
        let before = snapshot(&s);
        let depth = s.undo_depth();
        let o = run(
            &mut s,
            "thicken_faces",
            json!({"element": a, "faces": [5, 29], "distance": d}),
        );
        assert_eq!(o.output["element"], json!(a));
        assert!(o.output["lineage"].is_object() && o.output["faces"].is_array());
        assert_eq!(s.undo_depth(), depth + 1, "{d}");
        s.undo().expect("undo");
        assert_eq!(snapshot(&s), before, "{d}: undo byte-equal");
    }
    let before = snapshot(&s);
    for (args, code) in [
        (
            json!({"element": a, "faces": [], "distance": 50}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "faces": [5], "distance": 0}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "faces": [5], "distance": -crate::math::tol::VERTEX_TOL}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            json!({"element": a, "faces": [99999], "distance": 50}),
            "ferro.kernel.failed",
        ),
        (
            json!({"element": 9999, "faces": [5], "distance": 50}),
            "ferro.model.not_found",
        ),
    ] {
        let e = try_run(&mut s, "thicken_faces", args.clone()).expect_err("refused");
        assert_eq!(e[0].code, code, "{args}");
        assert_eq!(snapshot(&s), before, "{args}");
    }
}
