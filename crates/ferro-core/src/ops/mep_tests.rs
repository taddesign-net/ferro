//! MEP (ADR 0019) through the tool path: curve bodies and sizes, automatic
//! fittings at nodes, follow on move, slopes, connections, caps, systems
//! and the built-in fitting families. The every-command checks (undo /
//! redo, pins, ids) are in `scenario_tests`.

use super::scenario_common_tests::*;
use super::*;
use crate::math::{tol, Point3};
use crate::model::mep::{self, connectors_of, FittingPartType};
use crate::model::{Category, ElementBody, ElementId};
use serde_json::{json, Value};

fn level(s: &mut Session) -> ElementId {
    id(&run(
        s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ))
}

fn ids(v: &Value) -> Vec<ElementId> {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

fn pipe(s: &mut Session, args: Value) -> (Vec<ElementId>, Vec<ElementId>, Vec<Failure>) {
    let o = run(s, "create_pipe", args);
    (
        ids(&o.output["curves"]),
        ids(&o.output["fittings"]),
        o.warnings,
    )
}

fn fittings_of(s: &Session) -> Vec<ElementId> {
    s.doc()
        .elements()
        .filter(|e| mep::fitting::part_type_of(s.doc(), e).is_some())
        .map(|e| e.id)
        .collect()
}

fn part(s: &Session, id: ElementId) -> Option<FittingPartType> {
    mep::fitting::part_type_of(s.doc(), s.doc().get(id)?)
}

fn angle_of(s: &Session, id: ElementId) -> f64 {
    s.doc()
        .get(id)
        .and_then(|e| e.params.get(mep::keys::ANGLE))
        .and_then(|v| v.as_quantity())
        .map(|q| q.1)
        .unwrap_or(f64::NAN)
}

fn curve(s: &Session, id: ElementId) -> mep::MepCurve {
    match &s.doc().get(id).expect("curve").body {
        ElementBody::MepCurve(c) => c.clone(),
        _ => panic!("{id} is not a curve"),
    }
}

fn connections(s: &Session) -> usize {
    s.doc()
        .relationships()
        .filter(|r| r.connectors.is_some())
        .count()
}

fn has_code(w: &[Failure], code: &str) -> bool {
    w.iter().any(|f| f.code == code)
}

// ------------------------------------------------------------- mep_curve

#[test]
fn mep_curve_basic_pipe_body_volume() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 3000.0), p(3000.0, 0.0, 3000.0)], "size": {"diameter": 50}}),
    );
    assert_eq!((c.len(), f.len()), (1, 0));
    let g = geometry(&s, c[0]);
    assert!(g.is_closed());
    // DN 50 steel: outer 60.3 mm, a 24-gon.
    let r: f64 = 60.3 / 2.0;
    let n = mep::curve::ROUND_FACETS as f64;
    let area = 0.5 * n * r * r * (std::f64::consts::TAU / n).sin();
    let v = area * 3000.0;
    assert!(
        (g.volume() - v).abs() <= v * tol::QUANTITY_REL_TOL * 10.0,
        "{}",
        g.volume()
    );
    let cs = connectors_of(s.doc(), s.doc().get(c[0]).expect("pipe"));
    assert_eq!(cs.len(), 2);
    assert!(cs[0].origin.is_almost_equal(Point3::new(0.0, 0.0, 3000.0)));
    assert!(cs[0].direction.as_vec().x < -0.99 && cs[1].direction.as_vec().x > 0.99);
}

#[test]
fn mep_curve_sizes_round_up_or_fail() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, _, w) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)], "size": {"diameter": 47}}),
    );
    assert!(has_code(&w, "ferro.mep.size_rounded"), "{w:?}");
    assert_eq!(curve(&s, c[0]).size, mep::MepSize::Round { diameter: 50.0 });
    expect_code(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)], "size": {"diameter": 400}}),
        "ferro.mep.size_out_of_range",
    );
    expect_code(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)], "size": {"diameter": 0}}),
        "ferro.mep.size_out_of_range",
    );
    expect_code(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.2, 0.0, 0.0)]}),
        "ferro.mep.curve_too_short",
    );
    expect_code(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 0.0)]}),
        "ferro.mep.invalid_curve",
    );
    expect_code(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)], "size": {"width": 100, "height": 50}}),
        "ferro.mep.invalid_curve",
    );
}

#[test]
fn mep_curve_rigid_arc_and_reversed_ends_fail() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)]}),
    );
    let doc = s.doc().clone();
    let mut e = doc.get(c[0]).expect("pipe").clone();
    let arc = crate::geom::Arc::from_three_points(
        Point3::ORIGIN,
        Point3::new(500.0, 200.0, 0.0),
        Point3::new(1000.0, 0.0, 0.0),
    )
    .expect("arc");
    if let ElementBody::MepCurve(m) = &mut e.body {
        m.curve = crate::geom::Curve::Arc(arc);
    }
    let ElementBody::MepCurve(m) = &e.body else {
        unreachable!()
    };
    let (r, _) = mep::curve::mep_curve_body(&doc, &e, m);
    assert_eq!(r.unwrap_err().code, "ferro.mep.invalid_curve");
}

#[test]
fn ducts_trays_and_conduits_build_their_sections() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let duct = run(
        &mut s,
        "create_duct",
        json!({"level": l, "points": [p(0.0, 0.0, 3000.0), p(4000.0, 0.0, 3000.0)], "size": {"width": 400, "height": 200}}),
    );
    let d = ids(&duct.output["curves"])[0];
    let g = geometry(&s, d);
    assert!((g.volume() - 400.0 * 200.0 * 4000.0).abs() < 1.0);
    let bb = g.bounding_box().expect("bbox");
    assert!((bb.max.z - 3100.0).abs() < 1e-6 && (bb.max.y - 200.0).abs() < 1e-6);
    let round = run(
        &mut s,
        "create_duct",
        json!({"level": l, "points": [p(0.0, 2000.0, 3000.0), p(4000.0, 2000.0, 3000.0)], "size": {"diameter": 250}}),
    );
    let rd = ids(&round.output["curves"])[0];
    assert_eq!(s.doc().get(rd).unwrap().category, Category::DuctCurves);
    let tray = run(
        &mut s,
        "create_cable_tray",
        json!({"level": l, "points": [p(0.0, 4000.0, 3000.0), p(4000.0, 4000.0, 3000.0)]}),
    );
    let t = ids(&tray.output["curves"])[0];
    let tg = geometry(&s, t);
    assert!(tg.is_closed() && tg.volume() < 300.0 * 100.0 * 4000.0 * 0.2);
    let conduit = run(
        &mut s,
        "create_conduit",
        json!({"level": l, "points": [p(0.0, 6000.0, 0.0), p(0.0, 6000.0, 3000.0)], "size": {"diameter": 25}}),
    );
    let k = ids(&conduit.output["curves"])[0];
    assert!(geometry(&s, k).is_closed(), "a vertical conduit builds");
    expect_code(
        &mut s,
        "create_cable_tray",
        json!({"points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)], "system_type": 1}),
        "ferro.mep.domain_mismatch",
    );
}

// ------------------------------------------------------- resolve_node

#[test]
fn resolve_node_l_gets_one_elbow_at_its_angle() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, f, w) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "size": {"diameter": 50}}),
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!((c.len(), f.len()), (2, 1));
    assert_eq!(part(&s, f[0]), Some(FittingPartType::Elbow));
    assert!((angle_of(&s, f[0]) - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert_eq!(connections(&s), 2);
    // Both pipes stop at the elbow's connectors.
    let e = s.doc().get(f[0]).unwrap();
    let ec = connectors_of(s.doc(), e);
    let p0 = connectors_of(s.doc(), s.doc().get(c[0]).unwrap());
    assert!(p0[1].origin.is_almost_equal(ec[0].origin));
    assert!(p0[1].origin.x < 2000.0 - 10.0);
    let bb = geometry(&s, f[0]).bounding_box().expect("elbow body");
    assert!(bb.max.x > 1990.0 && bb.max.y > 0.0);
    // 45°.
    let (_, f45, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 5000.0, 0.0), p(2000.0, 5000.0, 0.0), p(3000.0, 6000.0, 0.0)], "size": {"diameter": 50}}),
    );
    assert_eq!(f45.len(), 1);
    assert!((angle_of(&s, f45[0]) - std::f64::consts::FRAC_PI_4).abs() < 1e-9);
}

#[test]
fn resolve_node_collinear_sizes_get_a_transition() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(4000.0, 0.0, 0.0)], "size": {"diameter": 50}}),
    );
    // In line, one size: a direct row, no fitting.
    assert_eq!((f.len(), connections(&s)), (0, 1));
    let o = run(
        &mut s,
        "set_pipe",
        json!({"id": c[1], "size": {"diameter": 32}}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    let fits = fittings_of(&s);
    assert_eq!(fits.len(), 1);
    assert_eq!(part(&s, fits[0]), Some(FittingPartType::Transition));
    let tc = connectors_of(s.doc(), s.doc().get(fits[0]).unwrap());
    // Larger side first.
    assert!(tc[0].shape.nominal() > tc[1].shape.nominal());
}

#[test]
fn resolve_node_tee_cross_and_too_many() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)]}),
    );
    let hub = json!({"element": a[0], "connector": 0});
    let (b, f2, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 2000.0, 0.0)], "start": hub}),
    );
    assert_eq!(f2.len(), 1);
    assert_eq!(part(&s, f2[0]), Some(FittingPartType::Elbow));
    let hub = json!({"element": b[0], "connector": 0});
    let (_, f3, w3) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(-2000.0, 0.0, 0.0)], "start": hub.clone()}),
    );
    assert!(w3.is_empty(), "{w3:?}");
    assert_eq!(part(&s, f3[0]), Some(FittingPartType::Tee));
    assert_eq!(fittings_of(&s).len(), 1, "the elbow became a tee");
    // The main is the in-line pair: the branch is connector 2.
    let tee = f3[0];
    let branch = mep::resolve::connected_to(s.doc(), tee, 2);
    assert_eq!(branch, vec![(b[0], 0)]);
    let (_, f4, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, -2000.0, 0.0)], "start": hub.clone()}),
    );
    assert_eq!(part(&s, f4[0]), Some(FittingPartType::Cross));
    let o = run(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 0.0, 2000.0)], "start": hub}),
    );
    assert!(
        has_code(&o.warnings, "ferro.mep.too_many_connections"),
        "{:?}",
        o.warnings
    );
    assert!(has_code(&o.warnings, "ferro.mep.no_fitting"));
}

#[test]
fn resolve_node_branch_onto_a_body_splits_it() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(4000.0, 0.0, 0.0)]}),
    );
    let (_, f, w) = pipe(
        &mut s,
        json!({"level": l, "points": [p(1500.0, 2000.0, 0.0), p(1500.0, 0.0, 0.0)], "end": {"element": a[0]}}),
    );
    assert!(w.is_empty(), "{w:?}");
    let tee: Vec<ElementId> = f
        .iter()
        .copied()
        .filter(|x| part(&s, *x) == Some(FittingPartType::Tee))
        .collect();
    assert_eq!(tee.len(), 1);
    let pipes = s
        .doc()
        .elements()
        .filter(|e| matches!(e.body, ElementBody::MepCurve(_)))
        .count();
    assert_eq!(pipes, 3);
    assert!((curve(&s, a[0]).curve.end().x - 1500.0).abs() < 1e-9);
}

#[test]
fn resolve_node_without_an_elbow_rule_warns_and_commits() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let t = id(&run(
        &mut s,
        "create_pipe_type",
        json!({"name": "Bare", "routing": {}}),
    ));
    let o = run(
        &mut s,
        "create_pipe",
        json!({"type": t, "level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)]}),
    );
    assert!(
        has_code(&o.warnings, "ferro.mep.no_fitting"),
        "{:?}",
        o.warnings
    );
    assert_eq!(ids(&o.output["curves"]).len(), 2);
    assert!(fittings_of(&s).is_empty());
}

#[test]
fn resolve_node_same_command_same_uids() {
    let run_once = || {
        let mut s = kernel_session();
        let l = level(&mut s);
        let (_, f, _) = pipe(
            &mut s,
            json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0), p(0.0, 2000.0, 1000.0)]}),
        );
        f.iter()
            .map(|x| s.doc().get(*x).unwrap().uid)
            .collect::<Vec<_>>()
    };
    let a = run_once();
    assert_eq!(a.len(), 2);
    assert_eq!(a, run_once());
}

#[test]
fn moving_the_middle_of_a_u_moves_both_elbows_in_one_step() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 2000.0, 0.0), p(3000.0, 2000.0, 0.0), p(3000.0, 0.0, 0.0)]}),
    );
    assert_eq!((c.len(), f.len()), (3, 2));
    let before = snapshot(&s);
    let at =
        |s: &Session, id: ElementId| s.doc().get(id).unwrap().as_family_instance().unwrap().point;
    let (e0, e1) = (at(&s, f[0]), at(&s, f[1]));
    let o = run(
        &mut s,
        "move_elements",
        json!({"elements": [c[1]], "vector": {"x": 0, "y": 500, "z": 0}}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert!(at(&s, f[0]).is_almost_equal(e0 + crate::math::Vec3::new(0.0, 500.0, 0.0)));
    assert!(at(&s, f[1]).is_almost_equal(e1 + crate::math::Vec3::new(0.0, 500.0, 0.0)));
    assert!((curve(&s, c[0]).curve.length() - 2500.0).abs() < 1e-6);
    assert!((curve(&s, c[2]).curve.length() - 2500.0).abs() < 1e-6);
    assert_eq!(fittings_of(&s), f, "the elbows keep their elements");
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "one undo step");
}

#[test]
fn sloped_run_drops_one_percent() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let slope = (0.01f64).atan();
    let o = run(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 3000.0), p(4000.0, 0.0, 3000.0), p(4000.0, 3000.0, 3000.0), p(8000.0, 3000.0, 3000.0)],
               "slope": slope, "slope_direction": "down"}),
    );
    let c = ids(&o.output["curves"]);
    let f = ids(&o.output["fittings"]);
    assert_eq!((c.len(), f.len()), (3, 2), "{:?}", o.warnings);
    let end = curve(&s, c[2]).curve.end().z;
    assert!(
        (end - (3000.0 - 0.01 * 11000.0)).abs() <= tol::VERTEX_TOL,
        "{end}"
    );
    let before = s.doc().clone();
    s.undo().expect("undo");
    s.redo().expect("redo");
    assert_eq!(
        serde_json::to_string(s.doc()).unwrap(),
        serde_json::to_string(&before).unwrap()
    );
}

// ----------------------------------------------------------- connections

#[test]
fn connector_in_use_and_caps() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)]}),
    );
    let (b, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(2000.0, 0.0, 0.0), p(4000.0, 0.0, 0.0)], "start": {"element": a[0], "connector": 1}}),
    );
    assert_eq!(connections(&s), 1);
    let (c, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(2000.0, 0.0, 0.0), p(2000.0, 0.0, 2000.0)]}),
    );
    // Joining a third end turns the node into a tee.
    run(
        &mut s,
        "connect_mep",
        json!({"a": {"element": c[0], "connector": 0}, "b": {"element": b[0], "connector": 0}}),
    );
    assert_eq!(fittings_of(&s).len(), 1);
    let o = run(&mut s, "create_mep_caps", json!({"elements": [a[0], c[0]]}));
    let caps = ids(&o.output["fittings"]);
    assert_eq!(caps.len(), 2);
    assert!(caps
        .iter()
        .all(|x| part(&s, *x) == Some(FittingPartType::Cap)));
    // A capped end is taken.
    let cap = caps[0];
    let doc = s.doc().clone();
    let row = crate::model::Relationship {
        uid: crate::model::Uid(42),
        kind: crate::model::RelationshipKind::Connect,
        elements: vec![a[0], cap],
        phase: None,
        connectors: Some([0, 0]),
    };
    assert_eq!(
        row.validate(&doc).unwrap_err().code,
        "ferro.mep.connector_in_use"
    );
    let bad = crate::model::Relationship {
        elements: vec![cap, a[0]],
        connectors: Some([7, 0]),
        ..row
    };
    assert_eq!(
        bad.validate(&doc).unwrap_err().code,
        "ferro.mep.not_a_connector"
    );
}

#[test]
fn regenerate_mep_fittings_reapplies_routing() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)]}),
    );
    let t = s.doc().get(c[0]).unwrap().type_id.unwrap();
    run(
        &mut s,
        "set_pipe_type",
        json!({"curve_type": t, "routing": {}}),
    );
    assert_eq!(fittings_of(&s), f, "type edits keep fittings");
    let o = run(
        &mut s,
        "regenerate_mep_fittings",
        json!({"elements": [c[0]]}),
    );
    assert!(has_code(&o.warnings, "ferro.mep.no_fitting"));
    assert!(fittings_of(&s).is_empty());
}

// --------------------------------------------------------------- systems

fn fixture_family() -> Value {
    json!({
        "family": {
            "uid": "01934d2c-0000-7000-8000-00000000f1a0",
            "name": "Fixture", "category": "generic_models", "host": "level", "version": 1,
            "parameters": [
                {"name": "Outlet", "key": "ferro.mep.diameter", "scope": "type",
                 "data_type": {"quantity": "length"}, "default": 50}
            ],
            "forms": [{"name": "bowl", "kind": "extrusion", "normal": "z",
                       "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]], "start": 100, "end": 500}],
            "mep": {"connectors": [
                {"name": "outlet", "domain": "piping", "shape": "round", "origin": [0, 0, 0],
                 "direction": "-z", "size": {"diameter": "Outlet"}, "flow": "out", "classification": "sanitary"}
            ]}
        },
        "types": [{"name": "Standard"}]
    })
}

fn place_fixture(s: &mut Session, l: ElementId, x: f64) -> ElementId {
    let fam = s
        .doc()
        .elements()
        .find(|e| e.as_family().is_some_and(|f| f.family.name == "Fixture"))
        .map(|e| e.id);
    if fam.is_none() {
        run(s, "load_family", json!({"family": fixture_family()}));
    }
    let t = s
        .doc()
        .elements()
        .find(|e| e.as_family_type().is_some() && e.category == Category::GenericModels)
        .map(|e| e.id)
        .expect("fixture type");
    id(&run(
        s,
        "place_family_instance",
        json!({"type": t, "point": p(x, 0.0, 0.0), "level": l}),
    ))
}

#[test]
fn mep_system_lists_members_and_stops_at_other_equipment() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let sink = place_fixture(&mut s, l, 0.0);
    let wc = place_fixture(&mut s, l, 3000.0);
    let other = place_fixture(&mut s, l, 6000.0);
    let (a, fa, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 0.0, -1000.0), p(3000.0, 0.0, -1000.0), p(3000.0, 0.0, 0.0)],
               "start": {"element": sink}, "end": {"element": wc}}),
    );
    assert_eq!((a.len(), fa.len()), (3, 2));
    let (b, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(6000.0, 0.0, 0.0), p(6000.0, 0.0, -500.0), p(1500.0, 0.0, -500.0), p(1500.0, 0.0, -1000.0)],
               "start": {"element": other}, "end": {"element": a[1]}}),
    );
    assert_eq!(b.len(), 3);
    let st = id(&run(
        &mut s,
        "create_mep_system_type",
        json!({"name": "Sanitary", "classification": "sanitary"}),
    ));
    let o = run(
        &mut s,
        "create_mep_system",
        json!({"system_type": st, "elements": [sink, wc]}),
    );
    let sys = id(&o);
    assert_eq!(o.output["name"], "SAN 1");
    let m = mep::system::membership(s.doc());
    let members = m.members.get(&sys).cloned().unwrap_or_default();
    for e in [sink, wc].iter().chain(&a).chain(&fa) {
        assert!(members.contains(e), "{e} missing from {members:?}");
    }
    assert!(
        !members.contains(&other),
        "non-seed equipment bounds the system"
    );
    // Curves took the system type.
    assert_eq!(curve(&s, a[0]).system_type, Some(st));
    // A second system reaching the same pipes overlaps; the lower uid wins.
    let o2 = run(
        &mut s,
        "create_mep_system",
        json!({"system_type": st, "elements": [other], "apply_to_curves": false}),
    );
    let sys2 = id(&o2);
    assert!(
        has_code(&o2.warnings, "ferro.mep.systems_overlap"),
        "{:?}",
        o2.warnings
    );
    let m = mep::system::membership(s.doc());
    assert_eq!(m.system_of.get(&a[1]), Some(&sys));
    let _ = sys2;
    // Deleting every seed keeps the system with a warning.
    let o = run(&mut s, "delete_elements", json!({"elements": [sink, wc]}));
    assert!(
        has_code(&o.warnings, "ferro.mep.system_empty"),
        "{:?}",
        o.warnings
    );
    assert!(s.doc().contains(sys));
}

#[test]
fn mep_system_seeds_of_another_domain_fail() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let sink = place_fixture(&mut s, l, 0.0);
    let st = id(&run(
        &mut s,
        "create_mep_system_type",
        json!({"name": "Supply", "classification": "supply_air"}),
    ));
    assert_eq!(s.doc().get(st).unwrap().category, Category::DuctSystems);
    expect_code(
        &mut s,
        "create_mep_system",
        json!({"system_type": st, "elements": [sink]}),
        "ferro.mep.domain_mismatch",
    );
    expect_code(
        &mut s,
        "create_mep_system_type",
        json!({"name": "X", "classification": "sanitary", "category": "duct_systems"}),
        "ferro.mep.domain_mismatch",
    );
}

// --------------------------------------------------- family_connectors

#[test]
fn family_connectors_elbow_flexes_to_its_angle() {
    use crate::model::family::FamilyInputs;
    use crate::model::ParameterDataType;
    let pkg = mep::fitting::builtin_fitting("pipe", FittingPartType::Elbow).expect("elbow");
    let def = &pkg.family;
    def.validate().expect("valid");
    let angle_key = def.parameter("Angle").expect("angle").key.clone();
    assert!(matches!(
        def.parameter("Angle").unwrap().data_type,
        ParameterDataType::Quantity(_)
    ));
    let mut inputs = FamilyInputs::default();
    inputs.instance_values.insert(
        angle_key,
        crate::model::ParamValue::Quantity {
            spec: crate::math::QuantitySpec::Angle,
            value: 30f64.to_radians(),
        },
    );
    let local = mep::fitting::local_directions(def, &inputs).expect("connectors");
    let d = local[1].1.as_vec();
    let want = crate::math::Vec3::new(30f64.to_radians().cos(), 30f64.to_radians().sin(), 0.0);
    assert!((d - want).length() < tol::ANGLE_TOL);
    // c2 lies on its own axis through the origin.
    let o = local[1].0.to_vec();
    assert!(o.cross(want).length() < tol::VERTEX_TOL);
    // Three connectors on an elbow are refused.
    let mut bad = def.clone();
    if let Some(m) = &mut bad.mep {
        let extra = m.connectors[0].clone();
        m.connectors.push(crate::model::mep::FamilyConnector {
            name: "c3".into(),
            ..extra
        });
    }
    assert_eq!(bad.validate().unwrap_err().code, "ferro.family.mep_invalid");
    let mut none = def.clone();
    none.mep = None;
    assert_eq!(
        none.validate().unwrap_err().code,
        "ferro.family.mep_invalid"
    );
}

#[test]
fn builtin_fittings_regenerate_at_their_size_ends() {
    use crate::model::family::{self, DetailLevel, FamilyInputs};
    for (set, p, text) in mep::fitting::BUILTIN_FITTINGS {
        let pkg = family::builtin(text).unwrap_or_else(|| panic!("{set}/{p} parses"));
        let def = &pkg.family;
        def.validate().unwrap_or_else(|e| panic!("{set}/{p}: {e}"));
        assert_eq!(
            def.uid,
            crate::model::Uid::from_name(&format!("ferro.mep.fitting.{set}.{p}")),
            "{set}/{p} uid"
        );
        let sizes: &[f64] = if set.contains("duct") || *set == "cable_tray" {
            &[50.0, 2000.0]
        } else {
            &[15.0, 300.0]
        };
        for size in sizes {
            let mut inputs = FamilyInputs::default();
            for prm in &def.parameters {
                let is_size = prm.formula.is_none() && prm.key != mep::keys::ANGLE;
                if is_size {
                    inputs.instance_values.insert(
                        prm.key.clone(),
                        crate::model::ParamValue::Quantity {
                            spec: crate::math::QuantitySpec::Length,
                            value: *size,
                        },
                    );
                }
            }
            let b = family::regenerate_family(def, &inputs, DetailLevel::Fine, None)
                .unwrap_or_else(|e| panic!("{set}/{p} at {size}: {e}"));
            assert!(b.body.face_count() > 0, "{set}/{p} at {size}");
            let cs = mep::fitting::local_directions(def, &inputs).expect("connectors");
            assert!(!cs.is_empty());
        }
    }
}

#[test]
fn resolve_node_elbow_between_sizes_chains_a_transition() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "size": {"diameter": 50}}),
    );
    let o = expect_ok(
        &mut s,
        "set_pipe",
        json!({"id": c[1], "size": {"diameter": 32}}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    let fits = fittings_of(&s);
    assert_eq!(fits.len(), 2);
    assert!(fits.contains(&f[0]), "the elbow keeps its element");
    let parts: Vec<_> = fits.iter().map(|x| part(&s, *x)).collect();
    assert!(parts.contains(&Some(FittingPartType::Transition)));
    assert_eq!(connections(&s), 3);
}

#[test]
fn rectangular_runs_turning_down_get_an_elbow() {
    let mut s = kernel_session();
    let l = level(&mut s);
    for (tool, y) in [("create_cable_tray", 0.0), ("create_duct", 5000.0)] {
        let o = expect_ok(
            &mut s,
            tool,
            json!({"level": l, "points": [p(0.0, y, 3000.0), p(4000.0, y, 3000.0), p(4000.0, y, 1000.0)]}),
        );
        assert!(o.warnings.is_empty(), "{tool}: {:?}", o.warnings);
        assert_eq!(ids(&o.output["fittings"]).len(), 1, "{tool}");
    }
}

// ------------------------------------- place_family_instance `connect`

fn fixture_type(s: &mut Session, l: ElementId) -> ElementId {
    let probe = place_fixture(s, l, -50_000.0);
    s.doc()
        .get(probe)
        .and_then(|e| e.type_id)
        .expect("fixture type")
}

#[test]
fn place_family_instance_connects_its_connectors_in_one_step() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let t = fixture_type(&mut s, l);
    let (c, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 0.0, -1000.0)], "size": {"diameter": 50}}),
    );
    let rows = |s: &Session| {
        s.doc()
            .relationships()
            .filter(|r| r.connectors.is_some())
            .count()
    };
    let (before, n) = (snapshot(&s), rows(&s));
    let o = run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(0.0, 0.0, 0.0), "level": l,
               "connect": [{"connector": 0, "target": {"element": c[0], "connector": 0}}]}),
    );
    let f = id(&o);
    assert_eq!(rows(&s), n + 1);
    assert!(mep::resolve::connected_to(s.doc(), c[0], 0)
        .iter()
        .any(|(e, i)| *e == f && *i == 0));
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "one undo step, byte-equal");
    // `connector` omitted on the target: its nearest open connector.
    let f = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(0.0, 0.0, 0.0), "level": l,
               "connect": [{"connector": 0, "target": {"element": c[0]}}]}),
    ));
    assert!(mep::resolve::connected_to(s.doc(), c[0], 0)
        .iter()
        .any(|(e, _)| *e == f));
    // A curve end on the connector's axis moves onto it (connect_mep rule).
    let (d, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(5000.0, 0.0, -300.0), p(5000.0, 0.0, -1500.0)], "size": {"diameter": 50}}),
    );
    let g = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(5000.0, 0.0, 0.0), "level": l,
               "connect": [{"connector": 0, "target": {"element": d[0], "connector": 0}}]}),
    ));
    let at = Point3::new(5000.0, 0.0, 0.0);
    assert!(curve(&s, d[0]).curve.start().distance_to(at) < tol::VERTEX_TOL);
    assert!(mep::resolve::connected_to(s.doc(), d[0], 0)
        .iter()
        .any(|(e, _)| *e == g));
}

#[test]
fn place_family_instance_connect_refusals_roll_back_the_placement() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let t = fixture_type(&mut s, l);
    let (c, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 0.0, -1000.0)], "size": {"diameter": 50}}),
    );
    let bx = id(&run(
        &mut s,
        "create_box",
        json!({"origin": p(9000.0, 0.0, 0.0), "width": 100, "depth": 100, "height": 100}),
    ));
    for (connect, code) in [
        (
            json!([{"connector": 3, "target": {"element": c[0], "connector": 0}}]),
            "ferro.mep.not_a_connector",
        ),
        (
            json!([{"connector": 0, "target": {"element": bx}}]),
            "ferro.mep.not_a_connector",
        ),
        (
            json!([{"connector": 0, "target": {"element": c[0], "connector": 1}}]),
            "ferro.mep.curve_too_short",
        ),
    ] {
        let before = snapshot(&s);
        let e = try_run(
            &mut s,
            "place_family_instance",
            json!({"type": t, "point": p(0.0, 0.0, 0.0), "level": l, "connect": connect}),
        )
        .expect_err("refused");
        assert_eq!(e[0].code, code, "{connect}: {}", e[0].message);
        assert_eq!(snapshot(&s), before, "nothing placed");
    }
    // Two pairs on one connector: the second finds it in use.
    let (d, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 0.0, 1000.0)], "size": {"diameter": 50}}),
    );
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(0.0, 0.0, 0.0), "level": l, "connect": [
            {"connector": 0, "target": {"element": c[0], "connector": 0}},
            {"connector": 0, "target": {"element": d[0], "connector": 0}}]}),
    )
    .expect_err("refused");
    assert!(e[0].code.starts_with("ferro.mep."), "{}", e[0].code);
}

#[test]
fn place_family_instance_connect_works_rotated_and_far_out() {
    let mut s = kernel_session();
    let l = level(&mut s);
    // A side outlet 300 mm along x and 250 mm up, pointing +x.
    let mut fam = fixture_family();
    fam["family"]["uid"] = json!("01934d2c-0000-7000-8000-00000000f1a1");
    fam["family"]["name"] = json!("Side outlet");
    fam["family"]["mep"]["connectors"][0]["origin"] = json!([300, 0, 250]);
    fam["family"]["mep"]["connectors"][0]["direction"] = json!("x");
    let o = run(&mut s, "load_family", json!({ "family": fam }));
    let t: ElementId = serde_json::from_value(o.output["types"][0].clone()).expect("type");
    for (deg, at) in [(0.0_f64, 0.0), (30.0, 0.0), (45.0, 5.0e6), (30.0, -5.0e6)] {
        let (sin, cos) = deg.to_radians().sin_cos();
        let base = Point3::new(at, at, 0.0);
        let outlet = Point3::new(at + 300.0 * cos, at + 300.0 * sin, 250.0);
        let away = Point3::new(outlet.x + 1000.0 * cos, outlet.y + 1000.0 * sin, 250.0);
        let (c, _, _) = pipe(
            &mut s,
            json!({"level": l, "points": [outlet, away], "size": {"diameter": 50}}),
        );
        let f = id(&run(
            &mut s,
            "place_family_instance",
            json!({"type": t, "point": base, "level": l, "rotation": deg.to_radians(),
                   "connect": [{"connector": 0, "target": {"element": c[0], "connector": 0}}]}),
        ));
        assert!(
            mep::resolve::connected_to(s.doc(), c[0], 0)
                .iter()
                .any(|(e, i)| *e == f && *i == 0),
            "{deg}° at {at}"
        );
        let start = curve(&s, c[0]).curve.start();
        assert!(
            start.distance_to(outlet) < tol::VERTEX_TOL,
            "{deg}° at {at}: {start:?}"
        );
    }
    // Rotated the wrong way, the outlet faces off the pipe: refused.
    let (sin, cos) = 30.0_f64.to_radians().sin_cos();
    let outlet = Point3::new(300.0 * cos, 20_000.0 + 300.0 * sin, 250.0);
    let (c, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [outlet, Point3::new(outlet.x + 1000.0 * cos, outlet.y + 1000.0 * sin, 250.0)]}),
    );
    let before = snapshot(&s);
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": Point3::new(0.0, 20_000.0, 0.0), "level": l, "rotation": (-30.0_f64).to_radians(),
               "connect": [{"connector": 0, "target": {"element": c[0], "connector": 0}}]}),
    )
    .expect_err("refused");
    assert!(e[0].code.starts_with("ferro.mep."), "{}", e[0].code);
    assert_eq!(snapshot(&s), before);
}

// ---------------------------- inline split on place (ADR 0019 amendment 6)

/// An inline valve: two DN 50 piping connectors 300 mm apart along x.
fn valve_type(s: &mut Session) -> ElementId {
    valve_type_on(s, "level", "01934d2c-0000-7000-8000-00000000f1a2", "Valve")
}

fn valve_type_on(s: &mut Session, host: &str, uid: &str, name: &str) -> ElementId {
    let mut fam = fixture_family();
    fam["family"]["uid"] = json!(uid);
    fam["family"]["name"] = json!(name);
    fam["family"]["host"] = json!(host);
    fam["family"]["mep"]["connectors"] = json!([
        {"name": "in", "domain": "piping", "shape": "round", "origin": [-150, 0, 0],
         "direction": "-x", "size": {"diameter": "Outlet"}, "flow": "bidirectional"},
        {"name": "out", "domain": "piping", "shape": "round", "origin": [150, 0, 0],
         "direction": "x", "size": {"diameter": "Outlet"}, "flow": "bidirectional"}
    ]);
    let o = run(s, "load_family", json!({ "family": fam }));
    serde_json::from_value(o.output["types"][0].clone()).expect("type")
}

fn rows_of(s: &Session, e: ElementId) -> Vec<(ElementId, u32, ElementId, u32)> {
    s.doc()
        .relationships()
        .filter_map(|r| {
            let c = r.connectors?;
            r.elements
                .contains(&e)
                .then(|| (r.elements[0], c[0], r.elements[1], c[1]))
        })
        .collect()
}

#[test]
fn an_inline_valve_placed_on_a_pipe_body_splits_it() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let t = valve_type(&mut s);
    for (k, (deg, far)) in [(0.0_f64, 0.0), (30.0, 0.0), (45.0, 5.0e6), (30.0, -5.0e6)]
        .into_iter()
        .enumerate()
    {
        let (sin, cos) = deg.to_radians().sin_cos();
        let y0 = far + 20_000.0 * k as f64;
        let at = |u: f64| Point3::new(far + u * cos, y0 + u * sin, 0.0);
        // A 4 m DN 50 pipe whose far end joins a second pipe at an elbow.
        let (c, f, _) = pipe(
            &mut s,
            json!({"level": l, "points": [at(0.0), at(4000.0), Point3::new(far + 4000.0 * cos - 2000.0 * sin, y0 + 4000.0 * sin + 2000.0 * cos, 0.0)], "size": {"diameter": 50}}),
        );
        let (a, elbow) = (c[0], f[0]);
        assert!(rows_of(&s, elbow).iter().any(|r| r.0 == a || r.2 == a));
        let before = snapshot(&s);
        let o = run(
            &mut s,
            "place_family_instance",
            json!({"type": t, "point": at(2000.0), "level": l, "rotation": deg.to_radians(),
                   "connect": [{"connector": 0, "target": {"element": a}},
                               {"connector": 1, "target": {"element": a}}]}),
        );
        let v = id(&o);
        let pipes: Vec<ElementId> = s
            .doc()
            .elements()
            .filter(|e| {
                matches!(e.body, ElementBody::MepCurve(_))
                    && e.id != c[1]
                    && (rows_of(&s, v).iter().any(|r| r.0 == e.id || r.2 == e.id))
            })
            .map(|e| e.id)
            .collect();
        assert_eq!(pipes.len(), 2, "{deg}° at {far}: two halves");
        let b = *pipes.iter().find(|p| **p != a).expect("far half");
        assert_eq!(rows_of(&s, v).len(), 2, "two rows on the valve");
        let tol_ok = |p: Point3, q: Point3| p.distance_to(q) < tol::VERTEX_TOL;
        assert!(
            tol_ok(curve(&s, a).curve.end(), at(1850.0)),
            "{deg}° at {far}"
        );
        assert!(
            tol_ok(curve(&s, b).curve.start(), at(2150.0)),
            "{deg}° at {far}"
        );
        assert!(
            tol_ok(curve(&s, b).curve.end(), at(4000.0)),
            "{deg}° at {far}"
        );
        // The far half keeps the old far-end row (the elbow).
        let er = rows_of(&s, elbow);
        assert!(
            er.iter()
                .any(|r| (r.0 == b && r.1 == 1) || (r.2 == b && r.3 == 1)),
            "{er:?}"
        );
        assert!(!er.iter().any(|r| r.0 == a || r.2 == a), "{er:?}");
        s.undo().expect("undo");
        assert_eq!(snapshot(&s), before, "{deg}° at {far}: undo byte-equal");
        s.redo().expect("redo");
    }
}

#[test]
fn inline_split_refusals_change_nothing() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let t = valve_type(&mut s);
    let (c, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(4000.0, 0.0, 0.0)], "size": {"diameter": 50}}),
    );
    let flex = id(&run(
        &mut s,
        "create_flex_pipe",
        json!({"level": l, "points": [p(0.0, 5000.0, 0.0), p(2000.0, 5000.0, 0.0), p(4000.0, 5000.0, 0.0)]}),
    ));
    let both = |e: ElementId| json!([{"connector": 0, "target": {"element": e}}, {"connector": 1, "target": {"element": e}}]);
    for (point, target, why) in [
        (p(150.4, 0.0, 0.0), c[0], "0.4 mm from the start"),
        (p(2000.0, 0.02, 0.0), c[0], "0.02 mm off the axis"),
        (p(2000.0, 5000.0, 0.0), flex, "a flex pipe"),
    ] {
        let before = snapshot(&s);
        let e = try_run(
            &mut s,
            "place_family_instance",
            json!({"type": t, "point": point, "level": l, "connect": both(target)}),
        )
        .expect_err(why);
        assert_eq!(
            e[0].code, "ferro.mep.cannot_connect",
            "{why}: {}",
            e[0].message
        );
        assert_eq!(snapshot(&s), before, "{why}");
    }
    // One connector on the body cannot split it.
    let before = snapshot(&s);
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(2000.0, 0.0, 0.0), "level": l,
               "connect": [{"connector": 0, "target": {"element": c[0]}}]}),
    )
    .expect_err("one connector");
    assert_eq!(e[0].code, "ferro.mep.cannot_connect");
    assert_eq!(snapshot(&s), before);
}

/// `valve_type` as a work-plane family (as the built-in fittings are).
fn work_plane_valve_type(s: &mut Session) -> ElementId {
    valve_type_on(
        s,
        "work_plane",
        "01934d2c-0000-7000-8000-00000000f1a3",
        "Work plane valve",
    )
}

fn family_instance(s: &Session, id: ElementId) -> crate::model::family_instance::FamilyInstance {
    match &s.doc().get(id).expect("instance").body {
        ElementBody::FamilyInstance(fi) => fi.clone(),
        b => panic!("not an instance: {b:?}"),
    }
}

#[test]
fn a_valve_with_up_on_a_sloped_pipe_sits_on_its_axis_connects_and_keeps_up() {
    use crate::math::Vec3;
    let mut s = kernel_session();
    let l = level(&mut s);
    let t = work_plane_valve_type(&mut s);
    for (k, (deg, far)) in [(0.0_f64, 0.0), (30.0, 5.0e6), (45.0, -5.0e6)]
        .into_iter()
        .enumerate()
    {
        let (sin, cos) = deg.to_radians().sin_cos();
        let y0 = far + 20_000.0 * k as f64;
        // A 4 m DN 50 pipe falling 2 %, along `deg` in plan.
        let at = |u: f64| Point3::new(far + u * cos, y0 + u * sin, 3000.0 - 0.02 * u);
        let (c, _, _) = pipe(
            &mut s,
            json!({"level": l, "points": [at(0.0), at(4000.0)], "size": {"diameter": 50}}),
        );
        let a = c[0];
        let axis = (at(1.0) - at(0.0)).normalize().expect("axis").as_vec();
        // Square to the axis, in the vertical plane through it.
        let up = Vec3::Z - axis * axis.dot(Vec3::Z);
        let rotation =
            crate::model::family_instance::rotation_of(up.normalize().expect("up").as_vec(), axis);
        let o = run(
            &mut s,
            "place_family_instance",
            json!({"type": t, "point": at(2000.0), "up": [up.x * 3.0, up.y * 3.0, up.z * 3.0],
                   "rotation": rotation.rad(),
                   "connect": [{"connector": 0, "target": {"element": a}},
                               {"connector": 1, "target": {"element": a}}]}),
        );
        let v = id(&o);
        let fi = family_instance(&s, v);
        let stored = fi.up.expect("up stored");
        assert!((stored.length() - 1.0).abs() < 1e-12, "normalised");
        assert!(stored.cross(up).length() < 1e-9 && stored.dot(up) > 0.0);
        assert!(fi.host.is_none());
        assert_eq!(
            rows_of(&s, v).len(),
            2,
            "{deg}° at {far}: both connectors joined"
        );
        let ok = |p: Point3, q: Point3| p.distance_to(q) < tol::VERTEX_TOL;
        // The cut lands 150 mm along the sloped axis.
        assert!(
            ok(curve(&s, a).curve.end(), at(2000.0) - axis * 150.0),
            "{deg}° at {far}: near half ends on the axis"
        );
        let e = s.doc().get(v).expect("valve");
        for (p, q) in connectors_of(s.doc(), e).iter().zip([-150.0, 150.0]) {
            assert!(
                p.origin.distance_to(at(2000.0) + axis * q) < tol::VERTEX_TOL,
                "{deg}° at {far}: connector on the axis"
            );
        }
        let regen = crate::model::generate::regenerate(s.doc());
        assert!(
            !regen.updates.iter().any(|(id, _)| *id == v),
            "{deg}° at {far}: regenerate keeps point and up"
        );
        let saved = serde_json::to_string(s.doc()).expect("save");
        let back: crate::model::Document = serde_json::from_str(&saved).expect("load");
        match &back.get(v).expect("loaded").body {
            ElementBody::FamilyInstance(b) => {
                assert_eq!(b.up, fi.up);
                assert_eq!(b.point, fi.point);
            }
            _ => panic!("instance"),
        }
    }
}

#[test]
fn up_is_refused_when_zero_or_not_for_a_hostless_work_plane_family() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let wp = work_plane_valve_type(&mut s);
    let lv = valve_type(&mut s);
    let before = snapshot(&s);
    let bad = "ferro.model.invalid_parameter_value";
    for args in [
        json!({"type": wp, "point": p(0.0, 0.0, 0.0), "level": l, "up": [0, 0, 0]}),
        json!({"type": wp, "point": p(0.0, 0.0, 0.0), "level": l, "up": [0, 0, 1e-300]}),
        json!({"type": lv, "point": p(0.0, 0.0, 0.0), "level": l, "up": [0, 0, 1]}),
    ] {
        let e = try_run(&mut s, "place_family_instance", args.clone()).expect_err("refused");
        assert_eq!(e[0].code, bad, "{args}");
        assert_eq!(snapshot(&s), before, "{args}");
    }
    // An upright `up` is no `up`: the instance keeps following its level.
    let upright = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": wp, "point": p(0.0, 2000.0, 500.0), "level": l, "up": [0, 0, 4]}),
    ));
    assert!(family_instance(&s, upright).up.is_none());
    run(
        &mut s,
        "set_level_elevation",
        json!({"level": l, "elevation": 1000}),
    );
    let z = family_instance(&s, upright).point.z;
    assert!(
        (z - 1500.0).abs() < tol::VERTEX_TOL,
        "follows its level: {z}"
    );
    // Without `up` a hostless work-plane instance stands on its level, as before.
    let v = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": wp, "point": p(0.0, 0.0, 500.0), "level": l}),
    ));
    assert!(family_instance(&s, v).up.is_none());
}

#[test]
fn an_up_along_the_pipe_puts_the_connectors_off_its_axis_and_is_refused() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let t = work_plane_valve_type(&mut s);
    let at = |u: f64| Point3::new(u, 0.0, 3000.0 - 0.02 * u);
    let (c, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [at(0.0), at(4000.0)], "size": {"diameter": 50}}),
    );
    let axis = (at(1.0) - at(0.0)).normalize().expect("axis").as_vec();
    let before = snapshot(&s);
    let e = try_run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": at(2000.0), "up": [axis.x, axis.y, axis.z],
               "connect": [{"connector": 0, "target": {"element": c[0]}},
                           {"connector": 1, "target": {"element": c[0]}}]}),
    )
    .expect_err("refused");
    assert_eq!(e[0].code, "ferro.mep.cannot_connect");
    assert_eq!(snapshot(&s), before);
}

/// A point `(x, y, z)` of a layout turned by `deg` about +Z and moved to
/// `(ox, oy)`.
fn turned(ox: f64, oy: f64, deg: f64, x: f64, y: f64, z: f64) -> Value {
    let (s, c) = deg.to_radians().sin_cos();
    p(ox + x * c - y * s, oy + x * s + y * c, z)
}

#[test]
fn curves_of_two_domains_refuse_to_connect_and_change_nothing() {
    for (ox, oy, deg) in [
        (0.0, 0.0, 0.0),
        (0.0, 0.0, 30.0),
        (0.0, 0.0, 45.0),
        (5.0e6, 5.0e6, 30.0),
    ] {
        let at = |x, y, z| turned(ox, oy, deg, x, y, z);
        let mut s = kernel_session();
        let l = level(&mut s);
        let duct = run(
            &mut s,
            "create_duct",
            json!({"level": l, "points": [at(3000.0, 0.0, 0.0), at(3000.0, 2000.0, 0.0)], "size": {"diameter": 200}}),
        );
        let d = ids(&duct.output["curves"])[0];
        let (pa, _, _) = pipe(
            &mut s,
            json!({"level": l, "points": [at(0.0, 0.0, 0.0), at(3000.0, 0.0, 0.0)], "size": {"diameter": 50}}),
        );
        let before = snapshot(&s);
        let refused = |s: &mut Session, tool: &str, args: Value| {
            let f = try_run(s, tool, args).expect_err("refused");
            assert_eq!(
                f[0].code, "ferro.mep.cannot_connect",
                "{tool} at {deg}°: {f:?}"
            );
            assert!(
                f[0].message.contains("piping") && f[0].message.contains("duct"),
                "{f:?}"
            );
        };
        // A pipe started on the duct's end, with and without its index.
        refused(
            &mut s,
            "create_pipe",
            json!({"level": l, "points": [at(3000.0, 0.0, 0.0), at(6000.0, 0.0, 0.0)], "size": {"diameter": 50}, "start": {"element": d}}),
        );
        refused(
            &mut s,
            "create_pipe",
            json!({"level": l, "points": [at(3000.0, 0.0, 0.0), at(6000.0, 0.0, 0.0)], "size": {"diameter": 50}, "start": {"element": d, "connector": 0}}),
        );
        // A pipe ending on the duct's body (no split).
        refused(
            &mut s,
            "create_pipe",
            json!({"level": l, "points": [at(5000.0, 1000.0, 0.0), at(3000.0, 1000.0, 0.0)], "size": {"diameter": 50}, "end": {"element": d}}),
        );
        // Coincident pipe and duct ends, both ways round.
        refused(
            &mut s,
            "connect_mep",
            json!({"a": {"element": pa[0], "connector": 1}, "b": {"element": d, "connector": 0}}),
        );
        refused(
            &mut s,
            "connect_mep",
            json!({"a": {"element": d}, "b": {"element": pa[0]}}),
        );
        assert_eq!(snapshot(&s), before, "at {deg}°");
        assert_eq!(connections(&s), 0);
        assert!(fittings_of(&s).is_empty());

        // The same end still joins a pipe.
        let (pb, _, w) = pipe(
            &mut s,
            json!({"level": l, "points": [at(3000.0, 0.0, 0.0), at(3000.0, 0.0, 2000.0)], "size": {"diameter": 50}}),
        );
        assert!(w.is_empty(), "{w:?}");
        let o = run(
            &mut s,
            "connect_mep",
            json!({"a": {"element": pb[0], "connector": 0}, "b": {"element": pa[0], "connector": 1}}),
        );
        let elbow = ids(&o.output["fittings"]);
        assert_eq!(elbow.len(), 1, "at {deg}°");
        assert_eq!(part(&s, elbow[0]), Some(FittingPartType::Elbow));
    }
}

#[test]
fn a_tray_and_a_conduit_refuse_to_connect() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let tray = run(
        &mut s,
        "create_cable_tray",
        json!({"level": l, "points": [p(0.0, 0.0, 3000.0), p(4000.0, 0.0, 3000.0)]}),
    );
    let t = ids(&tray.output["curves"])[0];
    let before = snapshot(&s);
    let f = try_run(
        &mut s,
        "create_conduit",
        json!({"level": l, "points": [p(4000.0, 0.0, 3000.0), p(4000.0, 3000.0, 3000.0)], "start": {"element": t}}),
    )
    .expect_err("refused");
    assert_eq!(f[0].code, "ferro.mep.cannot_connect");
    assert!(f[0].message.contains("cable_tray"), "{f:?}");
    assert_eq!(snapshot(&s), before);
}

/// `fixture_family` as a family of `category`, with its own uid and name.
fn fixture_family_in(category: &str, k: u32) -> Value {
    let mut v = fixture_family();
    v["family"]["category"] = json!(category);
    v["family"]["uid"] = json!(format!("01934d2c-0000-7000-8000-00000000f2{k:02}"));
    v["family"]["name"] = json!(format!("Fixture {category}"));
    v
}

/// Load a fixture of `category`, place it and run a pipe down from its
/// outlet: the instance carries its connector and the pipe connects to it.
fn equipment_connects(category: &str, k: u32) {
    let mut s = kernel_session();
    let l = level(&mut s);
    let o = run(
        &mut s,
        "load_family",
        json!({"family": fixture_family_in(category, k)}),
    );
    let t = ids(&o.output["types"])[0];
    let x = 1000.0 * f64::from(k);
    let fixture = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": p(x, 0.0, 0.0), "level": l}),
    ));
    let e = s.doc().get(fixture).expect("fixture");
    assert_eq!(e.category.to_string(), category);
    let cs = mep::connectors_of(s.doc(), e);
    assert_eq!(cs.len(), 1, "{category}");
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(x, 0.0, 0.0), p(x, 0.0, -1000.0)],
               "start": {"element": fixture}}),
    );
    assert_eq!(
        mep::resolve::connected_to(s.doc(), fixture, cs[0].index),
        vec![(a[0], 0)],
        "{category}"
    );
}

#[test]
fn plumbing_fixture_families_carry_connectors_and_connect_to_a_pipe() {
    equipment_connects("plumbing_fixtures", 1);
}

#[test]
fn equipment_families_carry_connectors_and_connect_to_a_pipe() {
    for (k, c) in [
        "mechanical_equipment",
        "lighting_fixtures",
        "electrical_equipment",
    ]
    .into_iter()
    .enumerate()
    {
        equipment_connects(c, 2 + k as u32);
    }
}

/// A drainage pipe type: `create_pipe_type` with the PVC-U segment.
fn drainage_type(s: &mut Session) -> ElementId {
    let seg = serde_json::to_value(super::mep_commands::drainage_pipe_segment()).unwrap();
    id(&run(
        s,
        "create_pipe_type",
        json!({"name": "Drainage", "segments": [seg]}),
    ))
}

/// A fixture whose outlet is `d` mm, as its own family.
fn outlet_fixture(
    s: &mut Session,
    l: ElementId,
    d: f64,
    at: crate::math::Point3,
    deg: f64,
) -> ElementId {
    let mut fam = fixture_family();
    fam["family"]["parameters"][0]["default"] = json!(d);
    fam["family"]["uid"] = json!(format!("01934d2c-0000-7000-8000-0000000{:05}", d as u32));
    fam["family"]["name"] = json!(format!("Outlet {d}"));
    let types = ids(&run(s, "load_family", json!({"family": fam})).output["types"]);
    id(&run(
        s,
        "place_family_instance",
        json!({"type": types[0], "point": at, "level": l, "rotation": deg.to_radians()}),
    ))
}

#[test]
fn a_drainage_pipe_type_connects_75_and_100_mm_outlets() {
    use crate::math::Point3;
    let seg = super::mep_commands::drainage_pipe_segment();
    let nominals: Vec<f64> = seg.sizes.iter().map(|r| r.nominal).collect();
    assert_eq!(nominals, [50.0, 75.0, 100.0, 125.0, 150.0]);
    assert_eq!(
        (seg.material.as_str(), seg.schedule.as_str()),
        ("PVC-U", "PN 6")
    );
    let wc = seg.sizes[2];
    assert!(tol::eq_len(wc.outer.unwrap(), 110.0) && tol::eq_len(wc.inner.unwrap(), 104.6));
    for r in &seg.sizes {
        let (i, o) = (r.inner.unwrap(), r.outer.unwrap());
        assert!(0.0 < i && i < o, "{r:?}");
    }
    for (deg, far) in [(0.0, 0.0), (30.0, 0.0), (45.0, 0.0), (30.0, 5.0e6)] {
        let mut s = kernel_session();
        let l = level(&mut s);
        let t = drainage_type(&mut s);
        for (k, d) in [75.0, 100.0].into_iter().enumerate() {
            let at = Point3::new(far + 2000.0 * k as f64, far, 0.0);
            let fx = outlet_fixture(&mut s, l, d, at, deg);
            let o = run(
                &mut s,
                "create_pipe",
                json!({"type": t, "level": l, "points": [at, Point3::new(at.x, at.y, -1000.0)],
                       "size": {"diameter": d}, "start": {"element": fx}}),
            );
            assert!(o.warnings.is_empty(), "{d} at {deg}: {:?}", o.warnings);
            let c = ids(&o.output["curves"])[0];
            assert_eq!(
                curve(&s, c).size,
                mep::MepSize::Round { diameter: d },
                "{d}"
            );
            assert_eq!(
                mep::resolve::connected_to(s.doc(), fx, 0),
                vec![(c, 0)],
                "{d} at {deg} {far}"
            );
        }
    }
}

#[test]
fn the_default_pipe_type_stays_steel_and_refuses_a_75_mm_outlet() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let fx = outlet_fixture(&mut s, l, 75.0, crate::math::Point3::ORIGIN, 0.0);
    let before = snapshot(&s);
    let e = try_run(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 0.0, -1000.0)],
               "size": {"diameter": 75}, "start": {"element": fx}}),
    )
    .unwrap_err();
    assert_eq!(e[0].code, "ferro.mep.cannot_connect");
    assert_eq!(snapshot(&s), before);
    let o = run(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [p(3000.0, 0.0, 0.0), p(3000.0, 0.0, -1000.0)], "size": {"diameter": 70}}),
    );
    let c = ids(&o.output["curves"])[0];
    assert_eq!(curve(&s, c).size, mep::MepSize::Round { diameter: 80.0 });
    let t = s.doc().get(c).and_then(|e| e.type_id).expect("type");
    let ElementBody::MepCurveType(ty) = &s.doc().get(t).expect("type").body else {
        panic!("not a curve type")
    };
    assert_eq!(
        ty.segments,
        vec![super::mep_commands::default_pipe_segment()]
    );
}

// ------------------------------------------- upgrade / downgrade a fitting

/// An L of two DN 50 pipes turning at `corner` from `dir_a` to `dir_b`
/// (unit plan vectors, 2 m legs): its curves and elbow.
fn l_run(
    s: &mut Session,
    l: ElementId,
    corner: [f64; 3],
    dir_a: [f64; 2],
    dir_b: [f64; 2],
    extra: Value,
) -> (Vec<ElementId>, ElementId) {
    let [x, y, z] = corner;
    let mut args = json!({"level": l, "size": {"diameter": 50}, "points": [
        p(x - 2000.0 * dir_a[0], y - 2000.0 * dir_a[1], z),
        p(x, y, z),
        p(x + 2000.0 * dir_b[0], y + 2000.0 * dir_b[1], z)]});
    if let (Some(a), Some(e)) = (args.as_object_mut(), extra.as_object()) {
        a.extend(e.clone());
    }
    let (c, f, w) = pipe(s, args);
    assert!(w.is_empty(), "{w:?}");
    assert_eq!((c.len(), f.len()), (2, 1));
    (c, f[0])
}

fn joined(s: &Session, f: ElementId, k: u32) -> Vec<(ElementId, u32)> {
    mep::resolve::connected_to(s.doc(), f, k)
}

/// Upgrade then downgrade an elbow, checking the tee in between: the same
/// element, the curve at `c1` kept, the curve at `c2` moved to the branch
/// `c3`, `c2` open and in line with `c1`; each step one undo step that
/// restores the document exactly.
fn round_trip(s: &mut Session, elbow: ElementId) {
    let (main, other) = (joined(s, elbow, 0), joined(s, elbow, 1));
    let uid = s.doc().get(elbow).expect("elbow").uid;
    let rows = connections(s);
    let before = snapshot(s);
    let o = run(s, "upgrade_fitting", json!({"element": elbow}));
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert_eq!(o.output["element"], json!(elbow));
    assert_eq!(part(s, elbow), Some(FittingPartType::Tee));
    let e = s.doc().get(elbow).expect("tee");
    assert_eq!(e.uid, uid, "the fitting keeps its element");
    assert!(
        !e.params.contains_key(mep::keys::ANGLE),
        "the elbow's angle is gone"
    );
    assert_eq!(joined(s, elbow, 0), main);
    assert_eq!(joined(s, elbow, 2), other);
    assert!(joined(s, elbow, 1).is_empty(), "c2 is open");
    let tc = connectors_of(s.doc(), e);
    let (mc, mk) = main[0];
    let a_end = connectors_of(s.doc(), s.doc().get(mc).expect("a"))[mk as usize].clone();
    assert!(tc[0].origin.is_almost_equal(a_end.origin));
    let run_dir = (tc[1].origin - tc[0].origin).normalize().expect("run");
    let mcv = curve(s, mc).curve;
    let a_dir = if mk == 1 {
        mcv.end() - mcv.start()
    } else {
        mcv.start() - mcv.end()
    };
    assert!(
        run_dir.as_vec().cross(a_dir).length() < tol::VERTEX_TOL * a_dir.length(),
        "c2 is in line with c1"
    );
    assert!(run_dir.as_vec().dot(a_dir) > 0.0);
    assert_eq!(connections(s), rows);
    let tee_doc = snapshot(s);
    let o = run(s, "downgrade_fitting", json!({"element": elbow}));
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert_eq!(part(s, elbow), Some(FittingPartType::Elbow));
    assert_eq!(s.doc().get(elbow).expect("elbow").uid, uid);
    assert_eq!(joined(s, elbow, 0), main);
    assert_eq!(joined(s, elbow, 1), other);
    assert_eq!(connections(s), rows);
    s.undo().expect("undo downgrade");
    assert_eq!(snapshot(s), tee_doc);
    s.undo().expect("undo upgrade");
    assert_eq!(snapshot(s), before);
}

#[test]
fn upgrade_and_downgrade_fitting_keep_the_element() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, elbow) = l_run(
        &mut s,
        l,
        [2000.0, 0.0, 0.0],
        [1.0, 0.0],
        [0.0, 1.0],
        json!({}),
    );
    assert_eq!(joined(&s, elbow, 0), vec![(c[0], 1)]);
    assert_eq!(joined(&s, elbow, 1), vec![(c[1], 0)]);
    let ty = s.doc().get(elbow).and_then(|e| e.type_id);
    round_trip(&mut s, elbow);
    assert_eq!(s.doc().get(elbow).and_then(|e| e.type_id), ty);
    // The tee is the first junction rule of the pipe type.
    run(&mut s, "upgrade_fitting", json!({"element": elbow}));
    let pt = s.doc().get(c[0]).and_then(|e| e.type_id).expect("type");
    let first = match &s.doc().get(pt).expect("type").body {
        ElementBody::MepCurveType(t) => t.routing.junction[0].family_type,
        _ => panic!("not a curve type"),
    };
    assert_eq!(s.doc().get(elbow).and_then(|e| e.type_id), Some(first));
}

#[test]
fn upgrade_and_downgrade_fitting_turned_45_degrees_and_5_km_out() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let h = std::f64::consts::FRAC_1_SQRT_2;
    // An L turned 45° in plan.
    let (_, e) = l_run(&mut s, l, [0.0, 0.0, 3000.0], [h, h], [-h, h], json!({}));
    round_trip(&mut s, e);
    // 5 km from the origin.
    let (_, e) = l_run(
        &mut s,
        l,
        [5_000_000.0, 5_000_000.0, 0.0],
        [1.0, 0.0],
        [0.0, -1.0],
        json!({}),
    );
    round_trip(&mut s, e);
}

#[test]
fn downgrade_fitting_joins_a_smaller_branch_through_a_transition() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)], "size": {"diameter": 50}}),
    );
    let hub = json!({"element": a[0], "connector": 1});
    let (b, f, w) = pipe(
        &mut s,
        json!({"level": l, "points": [p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "size": {"diameter": 32}, "start": hub}),
    );
    assert!(w.is_empty(), "{w:?}");
    let elbow = f
        .iter()
        .copied()
        .find(|x| part(&s, *x) == Some(FittingPartType::Elbow))
        .expect("elbow");
    let transition = f
        .iter()
        .copied()
        .find(|x| part(&s, *x) == Some(FittingPartType::Transition))
        .expect("transition");
    // The curve at the elbow's c1 stays the main; the other is the branch.
    let main = joined(&s, elbow, 0);
    let branch = if main[0].0 == a[0] {
        (b[0], 0)
    } else {
        (a[0], 1)
    };
    // Upgrading drops the chained transition: the branch takes its own
    // size on the tee.
    let o = run(&mut s, "upgrade_fitting", json!({"element": elbow}));
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert_eq!(ids(&o.output["deleted"]), vec![transition]);
    assert!(s.doc().get(transition).is_none());
    assert_eq!(joined(&s, elbow, 0), main);
    assert_eq!(joined(&s, elbow, 2), vec![branch]);
    assert_eq!(connections(&s), 2);
    // Downgrading chains a new transition after the elbow.
    let o = run(&mut s, "downgrade_fitting", json!({"element": elbow}));
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    let fits = ids(&o.output["fittings"]);
    assert_eq!(fits.len(), 2, "{}", o.output);
    assert_eq!(fits[0], elbow);
    assert_eq!(part(&s, fits[1]), Some(FittingPartType::Transition));
    assert_eq!(connections(&s), 3);
}

#[test]
fn fitting_not_changeable_refusals_change_nothing() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, elbow) = l_run(
        &mut s,
        l,
        [2000.0, 0.0, 0.0],
        [1.0, 0.0],
        [0.0, 1.0],
        json!({}),
    );
    // A transition between two in-line sizes.
    let (t, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 10_000.0, 0.0), p(2000.0, 10_000.0, 0.0), p(4000.0, 10_000.0, 0.0)], "size": {"diameter": 50}}),
    );
    run(
        &mut s,
        "set_pipe",
        json!({"id": t[1], "size": {"diameter": 32}}),
    );
    let transition = fittings_of(&s)
        .into_iter()
        .find(|x| part(&s, *x) == Some(FittingPartType::Transition))
        .expect("transition");
    // A tee with all three connectors joined, from three pipes.
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 20_000.0, 0.0), p(2000.0, 20_000.0, 0.0)]}),
    );
    let hub = json!({"element": a[0], "connector": 0});
    let (b, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 20_000.0, 0.0), p(0.0, 22_000.0, 0.0)], "start": hub}),
    );
    let hub = json!({"element": b[0], "connector": 0});
    let (d, f3, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 20_000.0, 0.0), p(-2000.0, 20_000.0, 0.0)], "start": hub}),
    );
    let full_tee = f3[0];
    assert_eq!(part(&s, full_tee), Some(FittingPartType::Tee));
    // The same, with its branch pipe deleted: only the branch is open.
    let (a2, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 30_000.0, 0.0), p(2000.0, 30_000.0, 0.0)]}),
    );
    let hub = json!({"element": a2[0], "connector": 0});
    let (b2, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 30_000.0, 0.0), p(0.0, 32_000.0, 0.0)], "start": hub}),
    );
    let hub = json!({"element": b2[0], "connector": 0});
    let (_, f4, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 30_000.0, 0.0), p(-2000.0, 30_000.0, 0.0)], "start": hub}),
    );
    let branch_open = f4[0];
    run(&mut s, "delete_elements", json!({"elements": [b2[0]]}));
    assert!(joined(&s, branch_open, 2).is_empty());
    // A tee with two open connectors: an upgraded elbow less its branch.
    let (c3, two_open) = l_run(
        &mut s,
        l,
        [2000.0, 40_000.0, 0.0],
        [1.0, 0.0],
        [0.0, 1.0],
        json!({}),
    );
    run(&mut s, "upgrade_fitting", json!({"element": two_open}));
    run(&mut s, "delete_elements", json!({"elements": [c3[1]]}));
    // A pipe type whose only junction rule stops below DN 50.
    let ty = |x: ElementId| s.doc().get(x).and_then(|e| e.type_id).expect("type");
    let (elbow_t, tee_t) = (ty(elbow), ty(full_tee));
    let small = id(&run(
        &mut s,
        "create_pipe_type",
        json!({"name": "Small tees", "routing": {
            "elbow": [{"family_type": elbow_t}],
            "junction": [{"family_type": tee_t, "max": 25}]}}),
    ));
    let (_, no_rule) = l_run(
        &mut s,
        l,
        [2000.0, 50_000.0, 0.0],
        [1.0, 0.0],
        [0.0, 1.0],
        json!({"type": small}),
    );
    let cases = [
        (
            "upgrade_fitting",
            transition,
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "downgrade_fitting",
            transition,
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "downgrade_fitting",
            elbow,
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "upgrade_fitting",
            full_tee,
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "downgrade_fitting",
            full_tee,
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "downgrade_fitting",
            branch_open,
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "downgrade_fitting",
            two_open,
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "upgrade_fitting",
            no_rule,
            "ferro.mep.fitting_not_changeable",
        ),
        ("upgrade_fitting", c[0], "ferro.mep.fitting_not_changeable"),
        ("upgrade_fitting", l, "ferro.mep.fitting_not_changeable"),
        (
            "downgrade_fitting",
            ElementId(9999),
            "ferro.model.not_found",
        ),
    ];
    for (tool, e, code) in cases {
        let before = snapshot(&s);
        let f = try_run(&mut s, tool, json!({"element": e})).unwrap_err();
        assert_eq!(f[0].code, code, "{tool} {e}: {f:?}");
        assert_eq!(snapshot(&s), before, "{tool} {e}");
    }
    let _ = d;
}

#[test]
fn downgrade_fitting_of_a_tee_missing_a_run_pipe() {
    let mut s = kernel_session();
    let l = level(&mut s);
    // A tee from three pipes; deleting a run pipe leaves one run end open.
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)]}),
    );
    let hub = json!({"element": a[0], "connector": 0});
    let (b, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(0.0, 2000.0, 0.0)], "start": hub}),
    );
    let hub = json!({"element": b[0], "connector": 0});
    let (_, f3, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(-2000.0, 0.0, 0.0)], "start": hub}),
    );
    let tee = f3[0];
    run(&mut s, "delete_elements", json!({"elements": [a[0]]}));
    run(&mut s, "downgrade_fitting", json!({"element": tee}));
    assert_eq!(part(&s, tee), Some(FittingPartType::Elbow));
    assert!((angle_of(&s, tee) - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert_eq!(connections(&s), 2);
}

#[test]
fn upgrade_fitting_with_a_pipe_end_half_a_vertex_tol_off_the_node() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let d = tol::VERTEX_TOL * 0.5;
    let branch_from = |s: &mut Session, y: f64, top: [f64; 2]| {
        let (a, _, _) = pipe(
            s,
            json!({"level": l, "points": [p(0.0, y, 0.0), p(2000.0, y, 0.0)], "size": {"diameter": 50}}),
        );
        let hub = json!({"element": a[0], "connector": 1});
        let (b, f, w) = pipe(
            s,
            json!({"level": l, "points": [p(2000.0 + d, y, 0.0), p(top[0], y + top[1], 0.0)], "size": {"diameter": 50}, "start": hub}),
        );
        assert!(w.is_empty(), "{w:?}");
        assert_eq!(f.len(), 1);
        (a[0], b[0], f[0])
    };
    // The second pipe starts half a VERTEX_TOL along x from the first
    // one's end, still square to it.
    let (_, _, elbow) = branch_from(&mut s, 0.0, [2000.0 + d, 2000.0]);
    round_trip(&mut s, elbow);
    // Tilted by d / 2 m (2.5e-6 rad, above ANGLE_TOL), the 90° tee family
    // cannot take the branch: refused, nothing changes, no fallback.
    let (_, _, tilted) = branch_from(&mut s, 10_000.0, [2000.0, 2000.0]);
    let before = snapshot(&s);
    let f = try_run(&mut s, "upgrade_fitting", json!({"element": tilted})).unwrap_err();
    assert_eq!(f[0].code, "ferro.mep.fitting_not_changeable");
    assert_eq!(snapshot(&s), before);
}

#[test]
fn upgrade_fitting_of_a_flipped_elbow_meets_the_curve_ends() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, elbow) = l_run(
        &mut s,
        l,
        [2000.0, 0.0, 0.0],
        [1.0, 0.0],
        [0.0, 1.0],
        json!({}),
    );
    run(
        &mut s,
        "set_family_instance",
        json!({"element": elbow, "flip_hand": true, "flip_facing": true}),
    );
    run(&mut s, "upgrade_fitting", json!({"element": elbow}));
    let e = s.doc().get(elbow).expect("tee");
    let fi = e.as_family_instance().expect("instance");
    assert!(
        !fi.flip_hand && !fi.flip_facing,
        "the plan places it unflipped"
    );
    let tc = connectors_of(s.doc(), e);
    let end = |s: &Session, id: ElementId, k: usize| {
        connectors_of(s.doc(), s.doc().get(id).expect("pipe"))[k].origin
    };
    assert!(
        tc[0].origin.is_almost_equal(end(&s, c[0], 1)),
        "c1 on the main"
    );
    assert!(
        tc[2].origin.is_almost_equal(end(&s, c[1], 0)),
        "c3 on the branch"
    );
    run(&mut s, "downgrade_fitting", json!({"element": elbow}));
    let ec = connectors_of(s.doc(), s.doc().get(elbow).expect("elbow"));
    assert!(ec[1].origin.is_almost_equal(end(&s, c[1], 0)));
}

/// The upgraded tee is still a tee with `c2` open, the same id, `c1` on
/// the main pipe and `c3` on the branch.
fn assert_open_tee(
    s: &Session,
    tee: ElementId,
    uid: crate::model::Uid,
    main: ElementId,
    branch: ElementId,
) {
    let e = s.doc().get(tee).expect("tee");
    assert_eq!(e.uid, uid, "same element");
    assert_eq!(part(s, tee), Some(FittingPartType::Tee));
    assert!(joined(s, tee, 1).is_empty(), "c2 open");
    assert_eq!(joined(s, tee, 0).first().map(|x| x.0), Some(main));
    assert_eq!(joined(s, tee, 2).first().map(|x| x.0), Some(branch));
    assert_eq!(fittings_of(s), vec![tee], "no elbow planned again");
    let tc = connectors_of(s.doc(), e);
    let end =
        |id: ElementId, k: usize| connectors_of(s.doc(), s.doc().get(id).expect("pipe"))[k].origin;
    assert!(tc[0].origin.is_almost_equal(end(main, 1)));
    assert!(tc[2].origin.is_almost_equal(end(branch, 0)));
}

#[test]
fn re_resolve_keeps_an_upgraded_tee_and_its_id() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, tee) = l_run(
        &mut s,
        l,
        [2000.0, 0.0, 0.0],
        [1.0, 0.0],
        [0.0, 1.0],
        json!({}),
    );
    let uid = s.doc().get(tee).expect("elbow").uid;
    run(&mut s, "upgrade_fitting", json!({"element": tee}));
    // set_pipe lengthens the branch.
    let before = snapshot(&s);
    let o = run(
        &mut s,
        "set_pipe",
        json!({"id": c[1], "end": p(2000.0, 3000.0, 0.0)}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert_open_tee(&s, tee, uid, c[0], c[1]);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
    s.redo().expect("redo");
    // Moving the main run with follow: the tee moves, the branch stretches.
    let before = snapshot(&s);
    let o = run(
        &mut s,
        "move_elements",
        json!({"elements": [c[0]], "vector": {"x": 0, "y": -500, "z": 0}}),
    );
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert_open_tee(&s, tee, uid, c[0], c[1]);
    assert!((curve(&s, c[1]).curve.start().y + 500.0).abs() < 1e-6);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
    s.redo().expect("redo");
    // regenerate_mep_fittings keeps it too.
    run(
        &mut s,
        "regenerate_mep_fittings",
        json!({"elements": [c[0]]}),
    );
    assert_open_tee(&s, tee, uid, c[0], c[1]);
    // Downgrade still works afterwards.
    run(&mut s, "downgrade_fitting", json!({"element": tee}));
    assert_eq!(part(&s, tee), Some(FittingPartType::Elbow));
    assert_eq!(s.doc().get(tee).expect("elbow").uid, uid);
    assert_eq!(connections(&s), 2);
}

#[test]
fn upgrade_fitting_takes_a_90_degree_branch_within_angle_tol_only() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let leg = |deg_off: f64| {
        let d = deg_off;
        [d.sin(), d.cos()]
    };
    // Tilted 5° from square: the 90° tee cannot take it.
    let (_, tilted) = l_run(
        &mut s,
        l,
        [2000.0, 0.0, 0.0],
        [1.0, 0.0],
        leg(5f64.to_radians()),
        json!({}),
    );
    let before = snapshot(&s);
    let f = try_run(&mut s, "upgrade_fitting", json!({"element": tilted})).unwrap_err();
    assert_eq!(f[0].code, "ferro.mep.fitting_not_changeable");
    assert_eq!(snapshot(&s), before);
    // Within ANGLE_TOL of square, either way: upgraded.
    for (y, off) in [(10_000.0, 0.9), (20_000.0, -0.9)] {
        let (_, e) = l_run(
            &mut s,
            l,
            [2000.0, y, 0.0],
            [1.0, 0.0],
            leg(off * tol::ANGLE_TOL),
            json!({}),
        );
        round_trip(&mut s, e);
    }
}

// ------------------------------------- insulation and lining on fittings

fn length_param(s: &Session, e: ElementId, key: &str) -> Option<f64> {
    s.doc()
        .get(e)?
        .params
        .get(key)
        .and_then(|v| v.as_quantity())
        .map(|q| q.1)
}

fn ref_param(s: &Session, e: ElementId, key: &str) -> Option<ElementId> {
    match s.doc().get(e)?.params.get(key)? {
        crate::model::ParamValue::ElementRef(m) => Some(*m),
        _ => None,
    }
}

#[test]
fn insulation_on_a_pipe_is_written_on_the_fittings_at_its_nodes() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let (c, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "size": {"diameter": 50}}),
    );
    let elbow = f[0];
    let mat = id(&run(
        &mut s,
        "create_material",
        json!({"name": "Mineral wool", "color": "#e0d080"}),
    ));
    let (ti, mi) = (
        mep::keys::INSULATION_THICKNESS,
        mep::keys::INSULATION_MATERIAL,
    );
    // One pipe insulated: the elbow takes the same thickness and material.
    let before = snapshot(&s);
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[0], "insulation": {"thickness": 25, "material": mat}}),
    );
    assert_eq!(length_param(&s, elbow, ti), Some(25.0));
    assert_eq!(ref_param(&s, elbow, mi), Some(mat));
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "one undo step, byte-equal");
    s.redo().expect("redo");
    // Two pipes into one elbow at 25 / 40 mm: the elbow takes 40 mm, with
    // that pipe's material (none).
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[1], "insulation": {"thickness": 40}}),
    );
    assert_eq!(length_param(&s, elbow, ti), Some(40.0));
    assert_eq!(ref_param(&s, elbow, mi), None);
    // The thicker one removed: back to the other pipe's 25 mm.
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[1], "insulation": {"thickness": 0}}),
    );
    assert_eq!(length_param(&s, elbow, ti), Some(25.0));
    assert_eq!(ref_param(&s, elbow, mi), Some(mat));
    // Removed from both: the elbow has none.
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[0], "insulation": {"thickness": 0}}),
    );
    assert_eq!(length_param(&s, elbow, ti), None);
    assert_eq!(ref_param(&s, elbow, mi), None);
    // set_parameter on the elbow alone changes only the elbow.
    let pipe_before = s.doc().get(c[0]).cloned();
    run(
        &mut s,
        "set_parameter",
        json!({"element": elbow, "key": ti, "value": {"type": "length", "value": 30}}),
    );
    assert_eq!(length_param(&s, elbow, ti), Some(30.0));
    assert_eq!(s.doc().get(c[0]).cloned(), pipe_before);
    // A set_pipe that does not touch the covering leaves the elbow alone.
    run(&mut s, "set_pipe", json!({"id": c[0], "roll": 0}));
    assert_eq!(length_param(&s, elbow, ti), Some(30.0));
}

#[test]
fn covering_reaches_a_chained_transition_and_duct_lining() {
    let mut s = kernel_session();
    let l = level(&mut s);
    // An elbow between DN 50 and DN 32 chains a transition.
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)], "size": {"diameter": 50}}),
    );
    let hub = json!({"element": a[0], "connector": 1});
    let (b, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "size": {"diameter": 32}, "start": hub}),
    );
    assert_eq!(f.len(), 2, "elbow + transition");
    run(
        &mut s,
        "set_pipe",
        json!({"id": b[0], "insulation": {"thickness": 20}}),
    );
    for x in &f {
        assert_eq!(
            length_param(&s, *x, mep::keys::INSULATION_THICKNESS),
            Some(20.0),
            "{:?}",
            part(&s, *x)
        );
    }
    // Duct lining reaches the duct elbow.
    let o = run(
        &mut s,
        "create_duct",
        json!({"level": l, "points": [p(0.0, 10_000.0, 3000.0), p(4000.0, 10_000.0, 3000.0), p(4000.0, 14_000.0, 3000.0)]}),
    );
    let (dc, df) = (ids(&o.output["curves"]), ids(&o.output["fittings"]));
    run(
        &mut s,
        "set_duct",
        json!({"id": dc[1], "lining": {"thickness": 25}}),
    );
    assert_eq!(
        length_param(&s, df[0], mep::keys::LINING_THICKNESS),
        Some(25.0)
    );
    assert_eq!(
        length_param(&s, df[0], mep::keys::INSULATION_THICKNESS),
        None
    );
}

#[test]
fn every_node_resolve_gives_new_fittings_their_curves_covering() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let ti = mep::keys::INSULATION_THICKNESS;
    // A new pipe drawn from the end of an insulated 25 mm pipe.
    let (a, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)], "size": {"diameter": 50}}),
    );
    run(
        &mut s,
        "set_pipe",
        json!({"id": a[0], "insulation": {"thickness": 25}}),
    );
    let before = snapshot(&s);
    let hub = json!({"element": a[0], "connector": 1});
    let (_, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "size": {"diameter": 50}, "start": hub}),
    );
    assert_eq!(length_param(&s, f[0], ti), Some(25.0), "create_pipe");
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before, "undo byte-equal");
    s.redo().expect("redo");
    // regenerate_mep_fittings keeps the covering on the replaced fitting.
    let o = run(
        &mut s,
        "regenerate_mep_fittings",
        json!({"elements": [a[0]]}),
    );
    let fits = ids(&o.output["fittings"]);
    assert!(!fits.is_empty());
    assert_eq!(length_param(&s, fits[0], ti), Some(25.0), "regenerate");
    // connect_mep of an insulated and a bare pipe: the fitting takes 25 mm.
    let (c, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 10_000.0, 0.0), p(2000.0, 10_000.0, 0.0)], "size": {"diameter": 50}}),
    );
    let (d, _, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(2000.0, 10_000.0, 0.0), p(2000.0, 12_000.0, 0.0)], "size": {"diameter": 50}}),
    );
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[0], "insulation": {"thickness": 25}}),
    );
    let o = run(
        &mut s,
        "connect_mep",
        json!({"a": {"element": c[0], "connector": 1}, "b": {"element": d[0], "connector": 0}}),
    );
    let joined = mep::resolve::connected_to(s.doc(), c[0], 1);
    let fit = joined
        .iter()
        .map(|(e, _)| *e)
        .find(|e| part(&s, *e).is_some())
        .unwrap_or_else(|| panic!("no fitting: {}", o.output));
    assert_eq!(length_param(&s, fit, ti), Some(25.0), "connect_mep");
    // Two curves at 25 / 40 mm meeting in a new node: 40 mm.
    run(
        &mut s,
        "set_pipe",
        json!({"id": d[0], "insulation": {"thickness": 40}}),
    );
    assert_eq!(length_param(&s, fit, ti), Some(40.0));
    let o = run(
        &mut s,
        "regenerate_mep_fittings",
        json!({"elements": [d[0]]}),
    );
    for x in ids(&o.output["fittings"]) {
        assert_eq!(length_param(&s, x, ti), Some(40.0), "regenerate 25 / 40");
    }
}

#[test]
fn a_type_insulation_default_reaches_the_fittings_created_with_it() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let t = id(&run(
        &mut s,
        "create_pipe_type",
        json!({"name": "Insulated", "insulation": {"thickness": 30}}),
    ));
    let (c, f, w) = pipe(
        &mut s,
        json!({"type": t, "level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "size": {"diameter": 50}}),
    );
    assert!(w.is_empty(), "{w:?}");
    assert_eq!(c.len(), 2);
    assert_eq!(f.len(), 1, "the type's routing gives an elbow");
    assert_eq!(
        length_param(&s, f[0], mep::keys::INSULATION_THICKNESS),
        Some(30.0)
    );
}

#[test]
fn a_fitting_override_survives_a_resolve_of_its_insulated_node() {
    let mut s = kernel_session();
    let l = level(&mut s);
    let ti = mep::keys::INSULATION_THICKNESS;
    let (c, f, _) = pipe(
        &mut s,
        json!({"level": l, "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0), p(2000.0, 2000.0, 0.0)], "size": {"diameter": 50}}),
    );
    let elbow = f[0];
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[0], "insulation": {"thickness": 25}}),
    );
    assert_eq!(length_param(&s, elbow, ti), Some(25.0));
    run(
        &mut s,
        "set_parameter",
        json!({"element": elbow, "key": ti, "value": {"type": "length", "value": 30}}),
    );
    // Moving the other pipe re-resolves the node and keeps the elbow.
    run(
        &mut s,
        "move_elements",
        json!({"elements": [c[1]], "vector": {"x": 500, "y": 0, "z": 0}}),
    );
    let kept = fittings_of(&s);
    assert!(kept.contains(&elbow), "elbow kept: {kept:?}");
    assert_eq!(length_param(&s, elbow, ti), Some(30.0), "override kept");
    // set_pipe still updates it.
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[0], "insulation": {"thickness": 20}}),
    );
    assert_eq!(length_param(&s, elbow, ti), Some(20.0));
}
