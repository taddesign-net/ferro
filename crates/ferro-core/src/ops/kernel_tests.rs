//! Kernel injection (ADR 0007, M5-16): sessions without a kernel refuse
//! kernel commands with `ferro.kernel.unavailable`; with one, the command
//! reaches it through the transaction. The real kernel's geometry is tested
//! in `ferro-kernel`; here a stand-in answers operands that are apart.

use super::scenario_common_tests::*;
use super::*;
use crate::model::ElementId;
use serde_json::json;

fn two_boxes(s: &mut Session) -> (ElementId, ElementId) {
    let a = boxed(s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let b = boxed(s, [5000.0, 0.0, 0.0], 500.0, 500.0, 500.0);
    (a, b)
}

#[test]
fn subtract_forms_without_a_kernel_is_unavailable_and_rolls_back() {
    let mut s = session();
    let (a, b) = two_boxes(&mut s);
    let before = snapshot(&s);
    let f = try_run(&mut s, "subtract_forms", json!({"target": a, "cutter": b})).unwrap_err();
    assert_eq!(f[0].code, "ferro.kernel.unavailable");
    assert_eq!(snapshot(&s), before);
    assert!(s.kernel().is_none());
}

#[test]
fn subtract_forms_reaches_the_kernel_and_deletes_the_cutter() {
    let mut s = kernel_session();
    let (a, b) = two_boxes(&mut s);
    let faces: Vec<_> = geometry(&s, a).face_ids().collect();
    let o = run(&mut s, "subtract_forms", json!({"target": a, "cutter": b}));
    assert_eq!(o.output["cutter_deleted"], json!(true));
    assert!(s.doc().get(b).is_none());
    // Every face of the target survives with its id.
    assert_eq!(geometry(&s, a).face_ids().collect::<Vec<_>>(), faces);
    assert_eq!(
        o.output["lineage"]["kept"].as_array().map(Vec::len),
        Some(6)
    );
    s.undo().unwrap();
    assert!(s.doc().get(b).is_some());
}

#[test]
fn subtract_forms_can_keep_the_cutter() {
    let mut s = kernel_session();
    let (a, b) = two_boxes(&mut s);
    let o = run(
        &mut s,
        "subtract_forms",
        json!({"target": a, "cutter": b, "keep_cutter": true}),
    );
    assert_eq!(o.output["cutter_deleted"], json!(false));
    assert!(s.doc().get(b).is_some());
}

#[test]
fn a_session_kernel_can_be_removed() {
    let mut s = kernel_session();
    assert!(s.kernel().is_some());
    s.set_kernel(None);
    let (a, b) = two_boxes(&mut s);
    let f = try_run(&mut s, "subtract_forms", json!({"target": a, "cutter": b})).unwrap_err();
    assert_eq!(f[0].code, "ferro.kernel.unavailable");
}

#[test]
fn editing_in_a_design_option_uses_the_session_kernel() {
    let mut s = kernel_session();
    let (a, b) = two_boxes(&mut s);
    let o = run(&mut s, "create_option_set", json!({"name": "Cut"}));
    let option: ElementId = serde_json::from_value(o.output["option"].clone()).unwrap();
    let cmd = AnyCommand::from_tool("subtract_forms", &json!({"target": a, "cutter": b})).unwrap();
    s.execute_in_option(
        option,
        &crate::model::Combination::primary(),
        cmd,
        &ExecContext::user(),
    )
    .unwrap();
    // The shared model keeps the cutter; the option's layer removes it.
    assert!(s.doc().get(b).is_some());
}

#[test]
fn preview_uses_the_session_kernel() {
    let mut s = kernel_session();
    let (a, b) = two_boxes(&mut s);
    let cmd = AnyCommand::from_tool("subtract_forms", &json!({"target": a, "cutter": b})).unwrap();
    let (doc, _) = s.preview(&cmd).unwrap();
    assert!(doc.get(b).is_none());
    assert!(s.doc().get(b).is_some());
}

#[test]
fn unite_and_intersect_without_a_kernel_are_unavailable() {
    let mut s = session();
    let (a, b) = two_boxes(&mut s);
    for tool in ["unite_forms", "intersect_forms"] {
        let f = try_run(&mut s, tool, json!({"target": a, "other": b})).unwrap_err();
        assert_eq!(f[0].code, "ferro.kernel.unavailable", "{tool}");
    }
}

#[test]
fn unite_forms_reaches_the_kernel_and_deletes_the_other() {
    let mut s = kernel_session();
    let (a, b) = two_boxes(&mut s);
    let faces: Vec<_> = geometry(&s, a).face_ids().collect();
    let o = run(&mut s, "unite_forms", json!({"target": a, "other": b}));
    assert_eq!(o.output["other_deleted"], json!(true));
    assert!(s.doc().get(b).is_none());
    let g = geometry(&s, a);
    // Two shells; the target's faces keep their ids.
    assert_eq!(g.face_count(), 12);
    assert!(faces.iter().all(|f| g.face(*f).is_ok()));
    assert!((g.volume() - (1.0e9 + 1.25e8)).abs() < 1e-3);
    s.undo().unwrap();
    assert!(s.doc().get(b).is_some());
}

#[test]
fn intersect_forms_of_apart_forms_is_refused() {
    let mut s = kernel_session();
    let (a, b) = two_boxes(&mut s);
    let before = snapshot(&s);
    let f = try_run(&mut s, "intersect_forms", json!({"target": a, "other": b})).unwrap_err();
    assert_eq!(f[0].code, "ferro.kernel.empty_result");
    assert_eq!(snapshot(&s), before);
    // A Form inside a box: the intersection is the inner Form, kept.
    let c = boxed(&mut s, [100.0, 100.0, 100.0], 200.0, 200.0, 200.0);
    let o = run(
        &mut s,
        "intersect_forms",
        json!({"target": a, "other": c, "keep_other": true}),
    );
    assert_eq!(o.output["other_deleted"], json!(false));
    assert!((geometry(&s, a).volume() - 8.0e6).abs() < 1e-3);
}

/// A square profile and a straight rail for the phase 2 calls (ADR 0014
/// §5, M7-7.11.16).
fn phase_two_inputs() -> (crate::geom::Profile, Vec<crate::geom::Curve>) {
    use crate::geom::{Curve, CurveLoop, Line, Profile};
    use crate::math::Point3;
    let sq = CurveLoop::from_polygon(&[
        Point3::new(0.0, -50.0, -50.0),
        Point3::new(0.0, 50.0, -50.0),
        Point3::new(0.0, 50.0, 50.0),
        Point3::new(0.0, -50.0, 50.0),
    ])
    .unwrap();
    let rail = Line::from_points(Point3::new(0.0, 0.0, 0.0), Point3::new(1000.0, 0.0, 0.0));
    (
        Profile::from_outer(sq).unwrap(),
        vec![Curve::Line(rail.unwrap())],
    )
}

#[test]
fn phase_two_calls_without_a_kernel_are_unavailable() {
    let s = session();
    let mut ids = SequentialIds::new(0);
    let tx = Transaction::new("sweep", s.doc(), &mut ids);
    let f = tx.kernel().err().map(|e| e.code);
    assert_eq!(f.as_deref(), Some("ferro.kernel.unavailable"));
}

#[test]
fn phase_two_defaults_are_unsupported() {
    use crate::algo::{Kernel, KernelError};
    use crate::math::{Angle, Point3, UnitVec3, Vec3};
    let k = DisjointKernel;
    let (profile, rail) = phase_two_inputs();
    let codes = [
        k.sweep_profile_rail(&profile, &rail).err().map(|e| e.code),
        k.pipe_rail(&rail, 20.0).err().map(|e| e.code),
        k.revolve_profile(
            &profile,
            Point3::new(0.0, 0.0, -1000.0),
            UnitVec3::Y,
            Angle::from_deg(90.0),
        )
        .err()
        .map(|e| e.code),
        k.loft_profiles(&[profile.clone(), profile.clone()])
            .err()
            .map(|e| e.code),
        k.extrude_curve(&profile, Vec3::new(100.0, 0.0, 0.0))
            .err()
            .map(|e| e.code),
    ];
    assert!(codes.iter().all(|c| *c == Some(KernelError::UNSUPPORTED)));
}

/// A 1 m cube with a 600 mm void at its centre (0.784 m³) as a Form in a
/// session with the stand-in kernel, with the void's face ids.
fn hollow_form(s: &mut Session) -> (ElementId, Vec<crate::topo::FaceId>) {
    use crate::math::Point3;
    use crate::model::{ElementBody, Form};
    let mut pts = Vec::new();
    let mut faces = Vec::new();
    for (lo, hi, void) in [(0.0, 1000.0, false), (200.0, 800.0, true)] {
        let n = pts.len();
        for z in [lo, hi] {
            for (x, y) in [(lo, lo), (hi, lo), (hi, hi), (lo, hi)] {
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
            if void {
                l.reverse();
            }
            faces.push(l);
        }
    }
    let (body, ids) = crate::topo::Body::from_polygons(&pts, &faces).expect("hollow cube");
    let e = boxed(s, [0.0; 3], 10.0, 10.0, 10.0);
    let mut doc = s.doc().clone();
    let mut el = doc.get(e).cloned().expect("the box");
    el.body = ElementBody::Form(Form::new(body));
    doc.put(el);
    *s = Session::new(doc, Box::new(SequentialIds::new(1_765_000_000_000)))
        .with_kernel(std::sync::Arc::new(DisjointKernel));
    (e, ids[6..].to_vec())
}

#[test]
fn outer_shell_of_a_hollow_form_with_other_drops_the_void() {
    let mut s = kernel_session();
    let (a, void) = hollow_form(&mut s);
    let b = boxed(&mut s, [5000.0, 0.0, 0.0], 500.0, 500.0, 500.0);
    let before = snapshot(&s);
    let o = run(&mut s, "outer_shell", json!({"target": a, "other": b}));
    assert_eq!(o.output["other_deleted"], json!(true));
    let g = geometry(&s, a);
    g.validate_solid().expect("solid");
    assert_eq!(g.face_count(), 12);
    assert!((g.volume() - (1.0e9 + 1.25e8)).abs() < 1e-3);
    let deleted: Vec<crate::topo::FaceId> =
        serde_json::from_value(o.output["lineage"]["deleted"].clone()).expect("lineage");
    assert_eq!(deleted, void);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
}

#[test]
fn unite_forms_of_a_hollow_form_keeps_the_void() {
    let mut s = kernel_session();
    let (a, void) = hollow_form(&mut s);
    let b = boxed(&mut s, [5000.0, 0.0, 0.0], 500.0, 500.0, 500.0);
    run(&mut s, "unite_forms", json!({"target": a, "other": b}));
    let g = geometry(&s, a);
    g.validate_solid().expect("solid");
    assert_eq!(g.face_count(), 18);
    assert!((g.volume() - (1.0e9 - 2.16e8 + 1.25e8)).abs() < 1e-3);
    assert!(void.iter().all(|f| g.face(*f).is_ok()));
}

#[test]
fn split_maps_an_empty_piece_to_none_and_passes_other_errors() {
    use crate::algo::{Kernel, KernelError};
    use crate::math::{Transform, Vec3};
    use crate::topo::tests_support::box_body;
    let k = DisjointKernel;
    let (a, _) = box_body(1000.0, 1000.0, 1000.0);
    let (mut b, _) = box_body(1000.0, 1000.0, 1000.0);
    b.transform(&Transform::translation(Vec3::new(3000.0, 0.0, 0.0)));
    let [only_a, both, only_b] = k.split(&a, &b).unwrap();
    assert_eq!(only_a.unwrap().body, a);
    assert!(both.is_none());
    assert_eq!(only_b.unwrap().body, b);
    // Overlapping operands are beyond the stand-in: its error comes through.
    let (c, _) = box_body(500.0, 500.0, 500.0);
    let (d, _) = box_body(800.0, 800.0, 800.0);
    let e = k.split(&c, &d).unwrap_err();
    assert_eq!(e.code, KernelError::UNSUPPORTED);
}
