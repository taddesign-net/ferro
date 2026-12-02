//! Tests of geometry sources (ADR 0004 §1): freezing parametric elements,
//! classifying free-form geometry and recognising it as parametric again.

use super::*;
use crate::model::{Category, Document, ElementBody, ElementId, GeometrySource};
use serde_json::{json, Value};

fn session() -> Session {
    Session::new(Document::new("T"), Box::new(SequentialIds::new(1)))
}

fn try_run(s: &mut Session, tool: &str, args: Value) -> Result<Outcome, Vec<Failure>> {
    s.execute(
        AnyCommand::from_tool(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e:?}")),
        &ExecContext::user(),
    )
}

fn run(s: &mut Session, tool: &str, args: Value) -> Outcome {
    try_run(s, tool, args).unwrap_or_else(|f| panic!("{tool}: {f:?}"))
}

fn id(o: &Outcome) -> ElementId {
    serde_json::from_value(o.output["element"].clone()).unwrap()
}

fn code(r: Result<Outcome, Vec<Failure>>) -> String {
    r.expect_err("should fail")[0].code.clone()
}

fn volume(s: &Session, e: ElementId) -> f64 {
    s.doc().get(e).unwrap().geometry().unwrap().volume()
}

fn source(s: &Session, e: ElementId) -> Option<GeometrySource> {
    s.doc().get(e).unwrap().geometry_source()
}

fn wall(s: &mut Session) -> ElementId {
    id(&run(
        s,
        "create_wall",
        json!({"start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 6000, "y": 0, "z": 0}}),
    ))
}

fn boxed(s: &mut Session, w: f64, d: f64, h: f64) -> ElementId {
    id(&run(
        s,
        "create_box",
        json!({"origin": {"x": 0, "y": 0, "z": 0}, "width": w, "depth": d, "height": h}),
    ))
}

#[test]
fn freezing_a_wall_keeps_shape_type_and_freezes_its_door() {
    let mut s = session();
    let w = wall(&mut s);
    let door = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1500}),
    ));
    let (v, ty) = (volume(&s, w), s.doc().get(w).unwrap().type_id);
    let o = run(
        &mut s,
        "set_geometry_source",
        json!({"element": w, "source": "direct"}),
    );
    assert_eq!(o.output["changed"], json!([w, door]));
    let e = s.doc().get(w).unwrap();
    assert_eq!(
        (e.category, e.type_id, source(&s, w)),
        (Category::Walls, ty, Some(GeometrySource::Direct))
    );
    assert!((volume(&s, w) - v).abs() < 1e-6);
    assert_eq!(source(&s, door), Some(GeometrySource::Direct));
    assert!(volume(&s, door) > 0.0);
    // A frozen wall is edited directly: push / pull changes its solid.
    let g = s.doc().get(w).unwrap().geometry().unwrap();
    let top = g
        .face_ids()
        .find(|f| g.face_normal(*f).unwrap().as_vec().z > 0.99)
        .unwrap();
    run(
        &mut s,
        "push_pull_face",
        json!({"element": w, "face": top, "distance": 500}),
    );
    assert!(volume(&s, w) > v);
    // Freezing again changes nothing.
    let o = run(
        &mut s,
        "set_geometry_source",
        json!({"element": w, "source": "direct"}),
    );
    assert_eq!(o.output["changed"], json!([]));
}

#[test]
fn frozen_wall_becomes_parametric_again() {
    let mut s = session();
    let w = wall(&mut s);
    let v = volume(&s, w);
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": w, "source": "direct"}),
    );
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": w, "source": "parametric"}),
    );
    let e = s.doc().get(w).unwrap();
    let wall = e.as_wall().expect("parametric wall");
    assert!((wall.curve.length() - 6000.0).abs() < 1e-6);
    assert!((volume(&s, w) - v).abs() < 1e-3);
}

#[test]
fn free_form_box_classified_as_wall_uses_a_matching_type() {
    let mut s = session();
    let w = wall(&mut s); // creates the 200 mm default type
    let ty = s.doc().get(w).unwrap().type_id;
    let b = boxed(&mut s, 4000.0, 200.0, 2800.0);
    run(
        &mut s,
        "set_category",
        json!({"element": b, "category": "walls"}),
    );
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": b, "source": "parametric"}),
    );
    let e = s.doc().get(b).unwrap();
    assert_eq!(e.type_id, ty);
    let wl = e.as_wall().expect("wall");
    assert!((wl.curve.length() - 4000.0).abs() < 1e-6);
    assert!((volume(&s, b) - 4000.0 * 200.0 * 2800.0).abs() < 1e-3);
}

#[test]
fn thickness_must_match_a_type_within_tolerance() {
    let mut s = session();
    wall(&mut s);
    // 0.005 mm off: still the 200 mm type.
    let ok = boxed(&mut s, 3000.0, 200.005, 2800.0);
    run(
        &mut s,
        "set_category",
        json!({"element": ok, "category": "walls"}),
    );
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": ok, "source": "parametric"}),
    );
    // 0.1 mm off: no type fits.
    let off = boxed(&mut s, 3000.0, 200.1, 2800.0);
    run(
        &mut s,
        "set_category",
        json!({"element": off, "category": "walls"}),
    );
    let c = code(try_run(
        &mut s,
        "set_geometry_source",
        json!({"element": off, "source": "parametric"}),
    ));
    assert_eq!(c, "ferro.model.no_matching_type");
}

#[test]
fn shapes_that_are_not_plain_walls_or_floors_are_not_recognised() {
    let mut s = session();
    wall(&mut s);
    // A box with a raised half on top is not a wall.
    let b = boxed(&mut s, 4000.0, 200.0, 2800.0);
    run(
        &mut s,
        "set_category",
        json!({"element": b, "category": "walls"}),
    );
    let g = s.doc().get(b).unwrap().geometry().unwrap().clone();
    let top = g
        .face_ids()
        .find(|f| g.face_normal(*f).unwrap().as_vec().z > 0.99)
        .unwrap();
    run(
        &mut s,
        "imprint_face",
        json!({"element": b, "face": top, "closed": false, "points": [
        {"x": 2000, "y": 0, "z": 2800}, {"x": 2000, "y": 200, "z": 2800}]}),
    );
    let g = s.doc().get(b).unwrap().geometry().unwrap().clone();
    let half = g
        .face_ids()
        .filter(|f| g.face_normal(*f).unwrap().as_vec().z > 0.99)
        .max_by(|x, y| {
            let cx = |f| {
                crate::math::Point3::centroid(&g.face_points(f).unwrap())
                    .unwrap()
                    .x
            };
            cx(*x).total_cmp(&cx(*y))
        })
        .unwrap();
    run(
        &mut s,
        "push_pull_face",
        json!({"element": b, "face": half, "distance": 400}),
    );
    let c = code(try_run(
        &mut s,
        "set_geometry_source",
        json!({"element": b, "source": "parametric"}),
    ));
    assert_eq!(c, "ferro.model.not_recognised");
    // Unclassified geometry has no parametric form.
    let f = boxed(&mut s, 1000.0, 1000.0, 1000.0);
    let c = code(try_run(
        &mut s,
        "set_geometry_source",
        json!({"element": f, "source": "parametric"}),
    ));
    assert_eq!(c, "ferro.model.not_recognised");
}

#[test]
fn l_shaped_slab_becomes_a_parametric_floor() {
    let mut s = session();
    run(
        &mut s,
        "create_floor_type",
        json!({"name": "Slab 150", "thickness": 150}),
    );
    let p = id(&run(
        &mut s,
        "create_polygon",
        json!({"points": [
        {"x": 0, "y": 0, "z": 0}, {"x": 6000, "y": 0, "z": 0}, {"x": 6000, "y": 3000, "z": 0},
        {"x": 3000, "y": 3000, "z": 0}, {"x": 3000, "y": 5000, "z": 0}, {"x": 0, "y": 5000, "z": 0}]}),
    ));
    let g = s.doc().get(p).unwrap().geometry().unwrap().clone();
    let face = g.face_ids().next().unwrap();
    let n = g.face_normal(face).unwrap().as_vec().z;
    run(
        &mut s,
        "push_pull_face",
        json!({"element": p, "face": face, "distance": 150.0 * n.signum()}),
    );
    let v = volume(&s, p);
    run(
        &mut s,
        "set_category",
        json!({"element": p, "category": "floors"}),
    );
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": p, "source": "parametric"}),
    );
    let e = s.doc().get(p).unwrap();
    let ElementBody::Floor(f) = &e.body else {
        panic!("{:?}", e.body)
    };
    assert_eq!(f.outer.len(), 6);
    assert!((f.offset.mm() - 150.0).abs() < 1e-6);
    assert!((volume(&s, p) - v).abs() < 1e-3);
}

#[test]
fn reclassifying_drops_a_type_that_no_longer_fits_and_a_door_edits_its_family() {
    let mut s = session();
    let w = wall(&mut s);
    let door = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1500}),
    ));
    // A door family instance edits its family freely (ADR 0030 §1): the
    // family becomes Direct, the door stays its instance.
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": door, "source": "direct"}),
    );
    let e = s.doc().get(door).unwrap();
    assert!(e.as_family_instance().is_some());
    let def = crate::model::family_type::definition_of(s.doc(), e).unwrap();
    assert!(def.is_direct());
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": w, "source": "direct"}),
    );
    run(
        &mut s,
        "set_category",
        json!({"element": w, "category": "floors"}),
    );
    assert_eq!(s.doc().get(w).unwrap().type_id, None);
    // Levels have no geometry source.
    let l = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L2", "elevation": 3000}),
    ));
    let c = code(try_run(
        &mut s,
        "set_geometry_source",
        json!({"element": l, "source": "direct"}),
    ));
    assert_eq!(c, "ferro.model.no_geometry");
}

fn len_param(s: &Session, e: ElementId, key: &str) -> Option<f64> {
    match s.doc().get(e).unwrap().param(key) {
        Some(crate::model::ParamValue::Length(l)) => Some(l.mm()),
        Some(crate::model::ParamValue::Area(a)) | Some(crate::model::ParamValue::Volume(a)) => {
            Some(*a)
        }
        _ => None,
    }
}

#[test]
fn direct_walls_and_floors_report_quantities_from_their_solid() {
    use crate::model::keys;
    let mut s = session();
    let w = wall(&mut s);
    assert!(len_param(&s, w, keys::LENGTH).is_some());
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": w, "source": "direct"}),
    );
    // Frozen: volume / height / thickness from the solid and type; no stale length.
    assert!((len_param(&s, w, keys::VOLUME).unwrap() - 6000.0 * 200.0 * 3000.0).abs() < 1.0);
    assert!((len_param(&s, w, keys::HEIGHT).unwrap() - 3000.0).abs() < 1e-6);
    assert!((len_param(&s, w, keys::THICKNESS).unwrap() - 200.0).abs() < 1e-6);
    assert_eq!(len_param(&s, w, keys::LENGTH), None);
    // A free-form slab classified as floor: plan area from the faces looking up.
    let b = boxed(&mut s, 4000.0, 3000.0, 150.0);
    assert_eq!(
        len_param(&s, b, keys::AREA),
        None,
        "plain Forms keep form.* keys only"
    );
    run(
        &mut s,
        "set_category",
        json!({"element": b, "category": "floors"}),
    );
    assert!((len_param(&s, b, keys::AREA).unwrap() - 12e6).abs() < 1.0);
    assert!((len_param(&s, b, keys::HEIGHT).unwrap() - 150.0).abs() < 1e-6);
    assert_eq!(len_param(&s, b, keys::THICKNESS), None, "no type yet");
}

fn pt(x: f64, y: f64) -> Value {
    json!({"x": x, "y": y, "z": 0})
}

fn levels(s: &mut Session) -> (ElementId, ElementId) {
    let l1 = id(&run(
        s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let l2 = id(&run(
        s,
        "create_level",
        json!({"name": "L2", "elevation": 3000}),
    ));
    (l1, l2)
}

/// Freezes `e`, checks category, type, shape and volume are kept, then
/// undoes and checks the parametric element is back exactly. Returns the
/// elements the freeze changed.
fn freezes_and_undoes(s: &mut Session, e: ElementId) -> Value {
    let before = s.doc().get(e).unwrap().clone();
    let v = volume(s, e);
    let o = run(
        s,
        "set_geometry_source",
        json!({"element": e, "source": "direct"}),
    );
    let after = s.doc().get(e).unwrap();
    assert_eq!(
        source(s, e),
        Some(GeometrySource::Direct),
        "{}",
        before.label()
    );
    assert_eq!(
        (after.category, after.type_id, after.level_id),
        (before.category, before.type_id, before.level_id)
    );
    assert!((volume(s, e) - v).abs() < 1e-3, "{}", before.label());
    s.undo().expect("undo");
    assert_eq!(
        s.doc().get(e),
        Some(&before),
        "one undo restores {}",
        before.label()
    );
    s.redo().expect("redo");
    assert_eq!(source(s, e), Some(GeometrySource::Direct));
    s.undo().expect("undo");
    o.output["changed"].clone()
}

#[test]
fn structure_and_circulation_elements_freeze_and_undo_in_one_step() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let column = id(&run(
        &mut s,
        "create_column",
        json!({"location": pt(0.0, 0.0), "level": l1, "top_level": l2,
               "category": "structural_columns"}),
    ));
    let beam = id(&run(
        &mut s,
        "create_beam",
        json!({"start": pt(0.0, 0.0), "end": pt(6000.0, 0.0), "level": l2}),
    ));
    let pad = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "isolated", "location": pt(0.0, 0.0), "level": l1}),
    ));
    let slab = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "slab", "level": l1, "offset": -150, "outline": [
            pt(10_000.0, 0.0), pt(14_000.0, 0.0),
            pt(14_000.0, 3000.0), pt(10_000.0, 3000.0)]}),
    ));
    let stair = id(&run(
        &mut s,
        "create_stair",
        json!({"runs": [{"start": pt(0.0, 5000.0), "end": pt(4480.0, 5000.0), "width": 1200}],
               "level": l1, "top_level": l2}),
    ));
    let railing = id(&run(
        &mut s,
        "create_railing",
        json!({"host": stair, "side": "left"}),
    ));
    for e in [column, beam, pad, slab, railing] {
        assert_eq!(freezes_and_undoes(&mut s, e), json!([e]));
    }
    // A stair takes its hosted railing along: the railing's path comes
    // from the stair's runs.
    assert_eq!(freezes_and_undoes(&mut s, stair), json!([stair, railing]));
}

#[test]
fn a_direct_column_reports_the_volume_of_its_solid() {
    use crate::model::keys;
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let c = id(&run(
        &mut s,
        "create_column",
        json!({"location": pt(0.0, 0.0), "level": l1, "top_level": l2}),
    ));
    run(
        &mut s,
        "set_geometry_source",
        json!({"element": c, "source": "direct"}),
    );
    let g = s.doc().get(c).unwrap().geometry().unwrap().clone();
    let top = g
        .face_ids()
        .find(|f| g.face_normal(*f).unwrap().as_vec().z > 0.99)
        .unwrap();
    let v0 = g.volume();
    run(
        &mut s,
        "push_pull_face",
        json!({"element": c, "face": top, "distance": 500}),
    );
    let v1 = volume(&s, c);
    assert!(v1 > v0 + 1.0);
    assert!((len_param(&s, c, keys::VOLUME).unwrap() - v1).abs() < 1e-3);
    assert!((len_param(&s, c, keys::HEIGHT).unwrap() - 3500.0).abs() < 1e-6);
    let e = s.doc().get(c).unwrap();
    assert_eq!(e.category, Category::Columns);
    assert!(matches!(
        e.type_id.and_then(|t| s.doc().get(t)).map(|t| &t.body),
        Some(ElementBody::ColumnType(_))
    ));
    // No parametric column is recognised back from a solid yet.
    let c2 = code(try_run(
        &mut s,
        "set_geometry_source",
        json!({"element": c, "source": "parametric"}),
    ));
    assert_eq!(c2, "ferro.model.not_recognised");
}

#[test]
fn freezing_a_wall_takes_its_wall_foundation_along() {
    let mut s = session();
    let w = wall(&mut s);
    let f = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "wall", "wall": w}),
    ));
    let v = volume(&s, f);
    let o = run(
        &mut s,
        "set_geometry_source",
        json!({"element": w, "source": "direct"}),
    );
    assert_eq!(o.output["changed"], json!([w, f]));
    assert_eq!(source(&s, f), Some(GeometrySource::Direct));
    assert!((volume(&s, f) - v).abs() < 1e-3);
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
}

#[test]
fn mep_curves_stay_parametric() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let o = run(
        &mut s,
        "create_pipe",
        json!({"level": l1, "points": [{"x": 0, "y": 0, "z": 2500}, {"x": 4000, "y": 0, "z": 2500}]}),
    );
    let pipe: ElementId = serde_json::from_value(o.output["curves"][0].clone()).unwrap();
    let c = code(try_run(
        &mut s,
        "set_geometry_source",
        json!({"element": pipe, "source": "direct"}),
    ));
    assert_eq!(c, "ferro.model.no_geometry");
    assert_eq!(source(&s, pipe), Some(GeometrySource::Parametric));
}

#[test]
fn freezing_a_floor_takes_its_edge_railing_along() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let fl = id(&run(
        &mut s,
        "create_floor",
        json!({"points": [{"x": 0, "y": 0}, {"x": 5000, "y": 0}, {"x": 5000, "y": 4000}, {"x": 0, "y": 4000}],
               "level": l1}),
    ));
    let r = id(&run(
        &mut s,
        "create_railing",
        json!({"host": fl, "offset": 100}),
    ));
    let v = volume(&s, r);
    let o = run(
        &mut s,
        "set_geometry_source",
        json!({"element": fl, "source": "direct"}),
    );
    assert_eq!(o.output["changed"], json!([fl, r]));
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert!((volume(&s, r) - v).abs() < 1e-3);
}

#[test]
fn can_convert_to_direct_agrees_with_set_geometry_source() {
    use crate::ops::geometry_source::can_convert_to_direct;
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let w = wall(&mut s);
    let door = id(&run(
        &mut s,
        "create_opening",
        json!({"wall": w, "kind": "door", "position": 1500}),
    ));
    let column = id(&run(
        &mut s,
        "create_column",
        json!({"location": pt(0.0, 0.0), "level": l1, "top_level": l2,
               "category": "structural_columns"}),
    ));
    let o = run(
        &mut s,
        "create_pipe",
        json!({"level": l1, "points": [{"x": 0, "y": 0, "z": 2500}, {"x": 4000, "y": 0, "z": 2500}]}),
    );
    let pipe: ElementId = serde_json::from_value(o.output["curves"][0].clone()).unwrap();
    let form = boxed(&mut s, 1000.0, 1000.0, 1000.0);
    let missing = ElementId(9_999);
    let cases = [
        (w, None),
        (column, None),
        (form, None),
        // A door edits its family freely (ADR 0030 §1, M7-24.15).
        (door, None),
        (pipe, Some("ferro.model.no_geometry")),
        (l1, Some("ferro.model.no_geometry")),
        (missing, Some("ferro.model.not_found")),
    ];
    for (e, want) in cases {
        let before = s.doc().clone();
        let query = can_convert_to_direct(s.doc(), e).err().map(|f| f.code);
        assert_eq!(query.as_deref(), want, "query on {e}");
        assert_eq!(s.doc(), &before, "the query changes nothing");
        let ran = try_run(
            &mut s,
            "set_geometry_source",
            json!({"element": e, "source": "direct"}),
        );
        match ran {
            Ok(o) => {
                assert_eq!(want, None, "{e} converted");
                if o.output["changed"] != json!([]) {
                    s.undo().expect("undo");
                }
            }
            Err(f) => assert_eq!(Some(f[0].code.as_str()), want, "{e}"),
        }
    }
}
