//! `outer_shell` (M7-24.11.1.1): one transaction, target ids kept, voids
//! and solids inside them dropped. The kernel's geometry is tested in
//! `algo::kernel_result` and `ferro-kernel`; here the stand-in kernel
//! answers operands that are apart.

use super::scenario_common_tests::*;
use super::solid_commands::OuterShell;
use super::*;
use crate::math::{Angle, Point3, Transform, UnitVec3, Vec3};
use crate::model::{ElementBody, ElementId, Form};
use crate::topo::{Body, FaceId};
use serde_json::json;

/// One shell per `(lo, hi, void)` box (a void faces inward), turned `deg`
/// about Z and moved to `at`; with each shell's face ids.
fn shells_body(
    boxes: &[([f64; 3], [f64; 3], bool)],
    deg: f64,
    at: [f64; 3],
) -> (Body, Vec<Vec<FaceId>>) {
    let mut pts = Vec::new();
    let mut faces = Vec::new();
    for (lo, hi, void) in boxes {
        let n = pts.len();
        for z in [lo[2], hi[2]] {
            for (x, y) in [
                (lo[0], lo[1]),
                (hi[0], lo[1]),
                (hi[0], hi[1]),
                (lo[0], hi[1]),
            ] {
                pts.push(Point3::new(x, y, z));
            }
        }
        for f in [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [1, 2, 6, 5],
            [2, 3, 7, 6],
            [3, 0, 4, 7],
        ] {
            let mut l: Vec<usize> = f.iter().map(|i| n + i).collect();
            if *void {
                l.reverse();
            }
            faces.push(l);
        }
    }
    let (mut b, ids) = Body::from_polygons(&pts, &faces).expect("valid shells");
    b.transform(&Transform::rotation(
        Point3::new(0.0, 0.0, 0.0),
        UnitVec3::Z,
        Angle::from_deg(deg),
    ));
    b.transform(&Transform::translation(Vec3::new(at[0], at[1], at[2])));
    (b, ids.chunks(6).map(<[FaceId]>::to_vec).collect())
}

/// A session (with the stand-in kernel when `kernel`) holding one Form
/// whose body is `body`.
fn with_form(body: Body, kernel: bool) -> (Session, ElementId) {
    let mut s = session();
    let e = boxed(&mut s, [0.0; 3], 10.0, 10.0, 10.0);
    let mut doc = s.doc().clone();
    let mut el = doc.get(e).cloned().expect("the box");
    el.body = ElementBody::Form(Form::new(body));
    doc.put(el);
    let s = Session::new(doc, Box::new(SequentialIds::new(1_765_000_000_000)));
    let s = if kernel {
        s.with_kernel(std::sync::Arc::new(DisjointKernel))
    } else {
        s
    };
    (s, e)
}

const CUBE: ([f64; 3], [f64; 3], bool) = ([0.0; 3], [1000.0; 3], false);
const VOID: ([f64; 3], [f64; 3], bool) = ([100.0; 3], [900.0; 3], true);
const ISLAND: ([f64; 3], [f64; 3], bool) = ([300.0; 3], [700.0; 3], false);

#[test]
fn outer_shell_of_one_form_drops_the_void_and_the_solid_inside_in_one_step() {
    for (deg, at) in [
        (0.0, [0.0; 3]),
        (30.0, [0.0; 3]),
        (45.0, [5.0e6, 5.0e6, 0.0]),
    ] {
        let what = format!("{deg} {at:?}");
        let (body, ids) = shells_body(&[CUBE, VOID, ISLAND], deg, at);
        // Without a kernel: one body needs none.
        let (mut s, e) = with_form(body, false);
        let before = snapshot(&s);
        let o = run(&mut s, "outer_shell", json!({"target": e}));
        assert_eq!(o.output["element"], json!(e), "{what}");
        assert_eq!(o.output["other_deleted"], json!(false), "{what}");
        let g = geometry(&s, e);
        g.validate_solid().expect("solid");
        assert_eq!(g.face_count(), 6, "{what}");
        assert!(((g.volume() - 1.0e9) / 1.0e9).abs() < 1e-9, "{what}");
        assert!(ids[0].iter().all(|f| g.face(*f).is_ok()), "{what}");
        let mut gone: Vec<FaceId> = ids[1].iter().chain(&ids[2]).copied().collect();
        gone.sort();
        let deleted: Vec<FaceId> =
            serde_json::from_value(o.output["lineage"]["deleted"].clone()).expect("lineage");
        assert_eq!(deleted, gone, "{what}");
        assert_eq!(s.undo_depth(), 1, "{what}");
        s.undo().expect("undo");
        assert_eq!(snapshot(&s), before, "{what}");
    }
}

#[test]
fn outer_shell_of_a_plain_solid_changes_nothing() {
    let (body, _) = shells_body(&[CUBE], 30.0, [5.0e6, 0.0, 0.0]);
    let (mut s, e) = with_form(body.clone(), false);
    let o = run(&mut s, "outer_shell", json!({"target": e}));
    assert_eq!(geometry(&s, e), body);
    assert_eq!(
        o.output["lineage"]["kept"].as_array().map(Vec::len),
        Some(6)
    );
}

#[test]
fn outer_shell_with_other_reaches_the_kernel_and_deletes_the_other() {
    let mut s = kernel_session();
    let a = boxed(&mut s, [0.0; 3], 1000.0, 1000.0, 1000.0);
    let b = boxed(&mut s, [5000.0, 0.0, 0.0], 500.0, 500.0, 500.0);
    let faces: Vec<_> = geometry(&s, a).face_ids().collect();
    let before = snapshot(&s);
    let o = run(&mut s, "outer_shell", json!({"target": a, "other": b}));
    assert_eq!(o.output["other_deleted"], json!(true));
    assert!(s.doc().get(b).is_none());
    let g = geometry(&s, a);
    // Two apart solids are both outer shells; the target keeps its ids.
    assert_eq!(g.face_count(), 12);
    assert!(faces.iter().all(|f| g.face(*f).is_ok()));
    assert!((g.volume() - (1.0e9 + 1.25e8)).abs() < 1e-3);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
}

#[test]
fn outer_shell_can_keep_the_other() {
    let mut s = kernel_session();
    let a = boxed(&mut s, [0.0; 3], 1000.0, 1000.0, 1000.0);
    let b = boxed(&mut s, [5000.0, 0.0, 0.0], 500.0, 500.0, 500.0);
    let o = run(
        &mut s,
        "outer_shell",
        json!({"target": a, "other": b, "keep_other": true}),
    );
    assert_eq!(o.output["other_deleted"], json!(false));
    assert!(s.doc().get(b).is_some());
}

#[test]
fn outer_shell_refusals_change_nothing() {
    let mut s = session();
    let a = boxed(&mut s, [0.0; 3], 1000.0, 1000.0, 1000.0);
    let b = boxed(&mut s, [5000.0, 0.0, 0.0], 500.0, 500.0, 500.0);
    let lvl = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let cases = [
        (json!({"target": a, "other": b}), "ferro.kernel.unavailable"),
        (json!({"target": a, "other": a}), "ferro.ops.same_element"),
        (json!({"target": 9999}), "ferro.model.not_found"),
        (json!({"target": a, "other": 9999}), "ferro.model.not_found"),
        (json!({"target": lvl}), "ferro.model.not_a_form"),
        (json!({"target": a, "other": lvl}), "ferro.model.not_a_form"),
    ];
    for (args, code) in cases {
        let before = snapshot(&s);
        let f = try_run(&mut s, "outer_shell", args.clone()).unwrap_err();
        assert_eq!(f[0].code, code, "{args}");
        assert_eq!(snapshot(&s), before, "{args}");
    }
}

#[test]
fn outer_shell_args_round_trip_with_other_optional() {
    let c = AnyCommand::from_tool("outer_shell", &json!({"target": 7})).expect("args");
    assert_eq!(
        c,
        AnyCommand::OuterShell(OuterShell {
            target: ElementId(7),
            other: None,
            keep_other: false,
        })
    );
    assert_eq!(c.name(), "outer_shell");
    let v = serde_json::to_value(&c).expect("json");
    assert_eq!(
        v,
        json!({"command": "outer_shell", "target": 7, "keep_other": false})
    );
}
