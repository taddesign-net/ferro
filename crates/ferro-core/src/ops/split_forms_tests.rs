//! `split_forms` (M7-24.11.2.1, ADR 0030 amendment 3): one transaction, the
//! common piece becomes a new Form like the target, an empty side piece
//! deletes its element. The real kernel's pieces are tested in
//! `ferro-kernel` and the `split-forms` corpus script; here a stand-in
//! kernel splits boxes that overlap along x.

use super::scenario_common_tests::*;
use super::*;
use crate::algo::{BooleanOp, Kernel, KernelError, KernelResult};
use crate::math::{tol, Point3, Transform, Vec3};
use crate::model::{keys, ElementId, ParamValue};
use crate::topo::{tests_support::box_body, Body, Lineage};
use serde_json::json;
use std::sync::Arc;

/// Splits two boxes with the same y and z extent that overlap along x.
struct BoxSplitKernel;

fn x_box(x0: f64, x1: f64, lo: Point3, hi: Point3) -> Option<KernelResult> {
    if x1 - x0 < tol::VERTEX_TOL {
        return None;
    }
    let (mut b, _) = box_body(x1 - x0, hi.y - lo.y, hi.z - lo.z);
    b.transform(&Transform::translation(Vec3::new(x0, lo.y, lo.z)));
    Some(KernelResult {
        faces: b.face_ids().map(|f| (f, Vec::new())).collect(),
        lineage: Lineage {
            created: b.face_ids().map(|f| (f, None)).collect(),
            ..Lineage::default()
        },
        body: b,
    })
}

impl Kernel for BoxSplitKernel {
    fn name(&self) -> &'static str {
        "box-split-test"
    }
    fn boolean(&self, _: BooleanOp, _: &Body, _: &Body) -> Result<KernelResult, KernelError> {
        Err(KernelError::new(KernelError::UNSUPPORTED, "split only"))
    }
    fn split(&self, a: &Body, b: &Body) -> Result<[Option<KernelResult>; 3], KernelError> {
        let (Some(ba), Some(bb)) = (a.bounding_box(), b.bounding_box()) else {
            return Err(KernelError::new(KernelError::NOT_SOLID, "empty"));
        };
        let (lo, hi) = (ba.min, ba.max);
        let (c0, c1) = (ba.min.x.max(bb.min.x), ba.max.x.min(bb.max.x));
        if c1 - c0 < tol::VERTEX_TOL {
            return Ok([None, None, None]);
        }
        let side = |x0: f64, x1: f64| -> Result<Option<KernelResult>, KernelError> {
            let parts: Vec<_> = [(x0, c0), (c1, x1)]
                .into_iter()
                .filter(|(p, q)| q - p > tol::VERTEX_TOL)
                .collect();
            match parts.as_slice() {
                [] => Ok(None),
                [(p, q)] => Ok(x_box(*p, *q, lo, hi)),
                _ => Err(KernelError::new(KernelError::UNSUPPORTED, "two pieces")),
            }
        };
        Ok([
            side(ba.min.x, ba.max.x)?,
            x_box(c0, c1, lo, hi),
            side(bb.min.x, bb.max.x)?,
        ])
    }
}

fn split_session() -> Session {
    session().with_kernel(Arc::new(BoxSplitKernel))
}

fn volume(s: &Session, e: ElementId) -> f64 {
    geometry(s, e).volume()
}

#[test]
fn split_forms_makes_three_pieces_in_one_step() {
    let mut s = split_session();
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 2000.0, 1000.0, 1000.0);
    let b = boxed(&mut s, [1500.0, 0.0, 0.0], 2000.0, 1000.0, 1000.0);
    let mat = id(&run(
        &mut s,
        "create_material",
        json!({"name": "Oak", "color": "#a0522d"}),
    ));
    run(
        &mut s,
        "set_parameter",
        json!({"element": a, "key": keys::MATERIAL,
               "value": serde_json::to_value(ParamValue::ElementRef(mat)).expect("json")}),
    );
    run(&mut s, "set_name", json!({"element": a, "name": "Left"}));
    let before = snapshot(&s);
    let depth = s.undo_depth();
    let o = run(&mut s, "split_forms", json!({"target": a, "other": b}));
    let c: ElementId = serde_json::from_value(o.output["common"].clone()).expect("common");
    assert_eq!(o.output["element"], json!(a));
    assert_eq!(o.output["other"], json!(b));
    assert_eq!(o.output["deleted"], json!([]));
    assert!(tol::eq_len(volume(&s, a), 1.5e9), "{}", volume(&s, a));
    assert!(tol::eq_len(volume(&s, c), 0.5e9), "{}", volume(&s, c));
    assert!(tol::eq_len(volume(&s, b), 1.5e9), "{}", volume(&s, b));
    let (ea, ec) = (s.doc().get(a).expect("a"), s.doc().get(c).expect("c"));
    assert_eq!(ec.category, ea.category);
    assert_eq!(ec.level_id, ea.level_id);
    assert_eq!(ec.phase_created, ea.phase_created);
    assert_eq!(ec.design_option, ea.design_option);
    assert_eq!(ec.workset, ea.workset);
    assert_eq!(
        ec.params.get(keys::MATERIAL),
        Some(&ParamValue::ElementRef(mat))
    );
    assert_eq!(ec.name, None, "the name is the target's own");
    assert_ne!(ec.uid, ea.uid);
    for l in ["element", "common", "other"] {
        assert!(o.output["lineage"][l].is_object(), "{l}: {}", o.output);
    }
    assert_eq!(s.undo_depth(), depth + 1);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
}

#[test]
fn split_forms_deletes_a_side_piece_that_comes_out_empty() {
    let mut s = split_session();
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 3000.0, 1000.0, 1000.0);
    // b fills the end of a: b − a is empty, so b is deleted.
    let b = boxed(&mut s, [2000.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let o = run(&mut s, "split_forms", json!({"target": a, "other": b}));
    assert_eq!(o.output["deleted"], json!([b]));
    assert!(o.output["lineage"]["other"].is_null());
    assert!(s.doc().get(b).is_none());
    let c: ElementId = serde_json::from_value(o.output["common"].clone()).expect("common");
    assert!(tol::eq_len(volume(&s, c), 1.0e9));
    assert!(tol::eq_len(volume(&s, a), 2.0e9));
}

#[test]
fn split_forms_refusals_change_nothing() {
    let mut s = split_session();
    let a = boxed(&mut s, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let apart = boxed(&mut s, [5000.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let lvl = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let cases = [
        (
            json!({"target": a, "other": apart}),
            "ferro.kernel.empty_result",
        ),
        (json!({"target": a, "other": a}), "ferro.ops.same_element"),
        (json!({"target": a, "other": 9999}), "ferro.model.not_found"),
        (json!({"target": lvl, "other": a}), "ferro.model.not_a_form"),
    ];
    for (args, code) in cases {
        let before = snapshot(&s);
        let f = try_run(&mut s, "split_forms", args.clone()).unwrap_err();
        assert_eq!(f[0].code, code, "{args}");
        assert_eq!(snapshot(&s), before, "{args}");
    }
    let mut bare = session();
    let a = boxed(&mut bare, [0.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let b = boxed(&mut bare, [500.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
    let f = try_run(&mut bare, "split_forms", json!({"target": a, "other": b})).unwrap_err();
    assert_eq!(f[0].code, "ferro.kernel.unavailable");
}
