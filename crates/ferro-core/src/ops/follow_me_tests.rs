//! `follow_me` (M7-24.11.7.1, ADR 0030 amendment 3): the face's loops are
//! the profile, edge paths are chained from the end nearest the face, the
//! result is united into the Form in one transaction, and bad faces or paths
//! are refused before the kernel. The real sweep is tested in `ferro-kernel`
//! and the `follow-me` corpus script; here a stand-in kernel records what it
//! was given and returns a far cube.

use super::scenario_common_tests::*;
use super::*;
use crate::algo::{BooleanOp, Kernel, KernelError, KernelResult};
use crate::geom::{Curve, Profile};
use crate::math::{Point3, Vec3};
use crate::model::ElementId;
use crate::topo::{Body, EdgeId};
use serde_json::json;
use std::sync::{Arc, Mutex};

/// What the stand-in was asked: the profile's area and normal, and the path.
type Asked = (f64, Vec3, Vec<(Point3, Point3)>);

/// Records each Follow Me call; the union is the scenario stand-in's.
struct FollowKernel(Mutex<Vec<Asked>>);

impl Kernel for FollowKernel {
    fn name(&self) -> &'static str {
        "follow-me-test"
    }
    fn boolean(&self, op: BooleanOp, a: &Body, b: &Body) -> Result<KernelResult, KernelError> {
        DisjointKernel.boolean(op, a, b)
    }
    fn follow_me(&self, profile: &Profile, path: &[Curve]) -> Result<KernelResult, KernelError> {
        if let Ok(mut log) = self.0.lock() {
            log.push((
                profile.area(),
                profile.plane().normal().into(),
                path.iter().map(|c| (c.start(), c.end())).collect(),
            ));
        }
        follow_me_cube(path)
    }
}

fn setup() -> (Session, Arc<FollowKernel>, ElementId) {
    let k = Arc::new(FollowKernel(Mutex::new(Vec::new())));
    let mut s = session().with_kernel(k.clone());
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    (s, k, a)
}

/// The edge of `b` from `p` to `q` (mm).
fn edge(b: &Body, p: [f64; 3], q: [f64; 3]) -> EdgeId {
    let v = |x: [f64; 3]| {
        b.vertices()
            .find(|(_, pt)| pt.is_almost_equal(Point3::new(x[0], x[1], x[2])))
            .map(|(v, _)| v)
            .expect("vertex")
    };
    b.edge_between(v(p), v(q)).expect("edge")
}

fn front(b: &Body) -> crate::topo::FaceId {
    face_towards(b, Vec3::new(0.0, -1.0, 0.0))
}

fn asked(k: &FollowKernel) -> Vec<Asked> {
    k.0.lock().map(|v| v.clone()).unwrap_or_default()
}

fn pt(x: f64, y: f64, z: f64) -> Point3 {
    Point3::new(x, y, z)
}

#[test]
fn an_edge_path_is_chained_from_the_end_nearest_the_face_and_united_in_one_step() {
    let (mut s, k, a) = setup();
    let b = geometry(&s, a);
    let up = edge(&b, [0.0, 0.0, 1000.0], [0.0, 1000.0, 1000.0]);
    let across = edge(&b, [0.0, 1000.0, 1000.0], [1000.0, 1000.0, 1000.0]);
    let before = snapshot(&s);
    let depth = s.undo_depth();
    let o = run(
        &mut s,
        "follow_me",
        json!({"element": a, "face": front(&b), "path": {"edges": [across, up]}}),
    );
    assert_eq!(o.output["element"], json!(a));
    assert!(o.output["lineage"].is_object() && o.output["faces"].is_array());
    let log = asked(&k);
    assert_eq!(log.len(), 1);
    let (area, normal, path) = &log[0];
    assert!((area - 1.0e6).abs() < 1e-6, "{area}");
    assert!(normal.y.abs() > 1.0 - 1e-9, "{normal:?}");
    assert_eq!(
        path,
        &vec![
            (pt(0.0, 0.0, 1000.0), pt(0.0, 1000.0, 1000.0)),
            (pt(0.0, 1000.0, 1000.0), pt(1000.0, 1000.0, 1000.0)),
        ]
    );
    assert_eq!(
        geometry(&s, a).face_count(),
        12,
        "the swept shell is united"
    );
    assert_eq!(s.undo_depth(), depth + 1);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "undo byte-equal");
}

#[test]
fn a_closed_edge_path_and_a_model_curve_path_reach_the_kernel_whole() {
    let (mut s, k, a) = setup();
    let b = geometry(&s, a);
    let c = |x: f64, y: f64| [x, y, 1000.0];
    let top = [
        edge(&b, c(0.0, 0.0), c(1000.0, 0.0)),
        edge(&b, c(1000.0, 1000.0), c(0.0, 1000.0)),
        edge(&b, c(1000.0, 0.0), c(1000.0, 1000.0)),
        edge(&b, c(0.0, 1000.0), c(0.0, 0.0)),
    ];
    run(
        &mut s,
        "follow_me",
        json!({"element": a, "face": front(&b), "path": {"edges": top}}),
    );
    let path = asked(&k)[0].2.clone();
    assert_eq!(path.len(), 4);
    assert!(path.windows(2).all(|w| w[0].1.is_almost_equal(w[1].0)));
    assert!(path[3].1.is_almost_equal(path[0].0), "closed");
    assert!(path[0].0.y.abs() < 1e-9, "starts on the face's edge");
    s.undo().expect("undo");
    let mc = id(&run(
        &mut s,
        "create_model_curve",
        json!({"curves": [
            {"start": p(500.0, 0.0, 500.0), "end": p(500.0, -2000.0, 500.0)},
            {"start": p(500.0, -2000.0, 500.0), "end": p(2500.0, -2000.0, 500.0)}]}),
    ));
    run(
        &mut s,
        "follow_me",
        json!({"element": a, "face": front(&b), "path": {"curve": mc}}),
    );
    assert_eq!(
        asked(&k)[1].2,
        vec![
            (pt(500.0, 0.0, 500.0), pt(500.0, -2000.0, 500.0)),
            (pt(500.0, -2000.0, 500.0), pt(2500.0, -2000.0, 500.0)),
        ]
    );
}

#[test]
fn bad_faces_and_paths_are_refused_before_the_kernel_and_change_nothing() {
    let (mut s, k, a) = setup();
    let b = geometry(&s, a);
    let f = front(&b);
    let top = |p: [f64; 2], q: [f64; 2]| edge(&b, [p[0], p[1], 1000.0], [q[0], q[1], 1000.0]);
    let e1 = top([0.0, 0.0], [1000.0, 0.0]);
    let e2 = top([1000.0, 0.0], [1000.0, 1000.0]);
    let opposite = top([1000.0, 1000.0], [0.0, 1000.0]);
    let down = edge(&b, [1000.0, 0.0, 1000.0], [1000.0, 0.0, 0.0]);
    let wall = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 5000.0, 0.0), "end": p(3000.0, 5000.0, 0.0), "height": 3000}),
    ));
    let before = snapshot(&s);
    let bad = "ferro.model.invalid_parameter_value";
    for (args, code) in [
        (
            json!({"element": a, "face": 99999, "path": {"edges": [e1]}}),
            bad,
        ),
        (json!({"element": a, "face": f, "path": {"edges": []}}), bad),
        (
            json!({"element": a, "face": f, "path": {"edges": [99999]}}),
            bad,
        ),
        (
            json!({"element": a, "face": f, "path": {"edges": [e1, e1]}}),
            bad,
        ),
        (
            json!({"element": a, "face": f, "path": {"edges": [e1, e2, down]}}),
            bad,
        ),
        (
            json!({"element": a, "face": f, "path": {"edges": [e1, opposite]}}),
            bad,
        ),
        (
            json!({"element": a, "face": f, "path": {"curve": wall}}),
            "ferro.model.wrong_type",
        ),
        (
            json!({"element": a, "face": f, "path": {"curve": 9999}}),
            "ferro.model.not_found",
        ),
        (
            json!({"element": wall, "face": f, "path": {"edges": [e1]}}),
            "ferro.model.not_a_form",
        ),
    ] {
        let e = try_run(&mut s, "follow_me", args.clone()).expect_err("refused");
        assert_eq!(e[0].code, code, "{args}");
        assert_eq!(snapshot(&s), before, "{args}");
    }
    assert!(asked(&k).is_empty(), "nothing reached the kernel");
}

#[test]
fn a_model_curve_drawn_from_the_far_end_is_followed_from_the_face() {
    let (mut s, k, a) = setup();
    let b = geometry(&s, a);
    let mc = id(&run(
        &mut s,
        "create_model_curve",
        json!({"curves": [
            {"start": p(2500.0, -2000.0, 500.0), "end": p(500.0, -2000.0, 500.0)},
            {"start": p(500.0, -2000.0, 500.0), "end": p(500.0, 0.0, 500.0)}]}),
    ));
    run(
        &mut s,
        "follow_me",
        json!({"element": a, "face": front(&b), "path": {"curve": mc}}),
    );
    assert_eq!(
        asked(&k)[0].2,
        vec![
            (pt(500.0, 0.0, 500.0), pt(500.0, -2000.0, 500.0)),
            (pt(500.0, -2000.0, 500.0), pt(2500.0, -2000.0, 500.0)),
        ]
    );
}
