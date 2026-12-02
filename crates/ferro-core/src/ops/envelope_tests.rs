//! Roofs, ceilings and floor slopes (ADR 0015 §5): generator geometry,
//! command failures with rollback, tolerance edges (0.005 / 0.01 / 0.02 mm,
//! 30°, 5 km), undo / redo, mirror and pins.

use super::scenario_common_tests::*;
use super::*;
use crate::math::tol;
use crate::model::{ElementBody, ElementId, RoofShape};
use serde_json::{json, Value};

/// L1 at 0, L2 at 3000, a 6 × 4 m box of walls on L1 up to L2.
fn house() -> (Session, ElementId, ElementId) {
    let mut s = kernel_session();
    let l1 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let l2 = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L2", "elevation": 3000}),
    ));
    run(
        &mut s,
        "create_walls",
        json!({"points": [p(0.0,0.0,0.0), p(0.0,4000.0,0.0), p(6000.0,4000.0,0.0), p(6000.0,0.0,0.0)],
               "closed": true, "level": l1, "top_level": l2}),
    );
    (s, l1, l2)
}

fn rect(x0: f64, y0: f64, w: f64, d: f64) -> Value {
    json!([{"x": x0, "y": y0}, {"x": x0 + w, "y": y0}, {"x": x0 + w, "y": y0 + d}, {"x": x0, "y": y0 + d}])
}

fn bbox(s: &Session, e: ElementId) -> crate::math::BoundingBox3 {
    geometry(s, e).bounding_box().expect("geometry")
}

fn deg(d: f64) -> f64 {
    d.to_radians()
}

#[test]
fn hip_roof_rises_to_its_ridge_with_overhang_eaves() {
    let (mut s, _, l2) = house();
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l2, "slope": deg(30.0), "overhang": 600}),
    ));
    let b = geometry(&s, roof);
    assert!(b.validate_solid().is_ok());
    let bb = b.bounding_box().expect("bbox");
    let t30 = deg(30.0).tan();
    let t = 300.0 * (1.0 + t30 * t30).sqrt();
    // Ridge: 2 m in from the long sides; eave 600 mm out and below.
    assert!(tol::eq_len(bb.max.z, 3000.0 + 2000.0 * t30 + t));
    assert!(tol::eq_len(bb.min.z, 3000.0 - 600.0 * t30));
    assert!(tol::eq_len(bb.min.x, -600.0) && tol::eq_len(bb.max.y, 4600.0));
    let e = s.doc().get(roof).expect("roof");
    assert!(e.type_id.is_some());
    assert!(matches!(
        e.param(crate::model::keys::THICKNESS),
        Some(crate::model::ParamValue::Length(l)) if tol::eq_len(l.mm(), 300.0)
    ));
}

#[test]
fn gable_roof_keeps_vertical_gable_ends() {
    let (mut s, _, l2) = house();
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l2, "slope": deg(30.0),
               "edges": [{"defines_slope": true}, {"defines_slope": false}, {"defines_slope": true}, {"defines_slope": false}]}),
    ));
    let b = geometry(&s, roof);
    assert!(b.validate_solid().is_ok());
    // The gable ends are vertical faces.
    let vertical = b
        .face_ids()
        .filter(|f| {
            b.face_normal(*f)
                .is_ok_and(|n| n.as_vec().x.abs() > 1.0 - 1e-9)
        })
        .count();
    assert_eq!(vertical, 2);
    let bb = b.bounding_box().expect("bbox");
    assert!(tol::eq_len(bb.min.x, 0.0) && tol::eq_len(bb.max.x, 6000.0));
    // Tab → hip: every edge defines the slope again.
    run(
        &mut s,
        "set_roof",
        json!({"roof": roof, "edges": [{}, {}, {}, {}]}),
    );
    let b = geometry(&s, roof);
    let vertical = b
        .face_ids()
        .filter(|f| {
            b.face_normal(*f)
                .is_ok_and(|n| n.as_vec().x.abs() > 1.0 - 1e-9)
        })
        .count();
    assert_eq!(vertical, 2, "only the short eave fascias stay vertical");
}

#[test]
fn shed_flat_and_cut_off_roofs() {
    let (mut s, _, l2) = house();
    let shed = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l2, "slope": deg(10.0),
               "edges": [{"defines_slope": true}, {"defines_slope": false}, {"defines_slope": false}, {"defines_slope": false}]}),
    ));
    let bb = bbox(&s, shed);
    let t = 300.0 * (1.0 + deg(10.0).tan().powi(2)).sqrt();
    assert!(tol::eq_len(bb.max.z, 3000.0 + 4000.0 * deg(10.0).tan() + t));
    let flat = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(10_000.0, 0.0, 3000.0, 3000.0), "level": l2,
               "edges": [{"defines_slope": false}, {"defines_slope": false}, {"defines_slope": false}, {"defines_slope": false}]}),
    ));
    let bb = bbox(&s, flat);
    assert!(tol::eq_len(bb.min.z, 3000.0) && tol::eq_len(bb.max.z, 3300.0));
    let cut = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(20_000.0, 0.0, 6000.0, 6000.0), "level": l2, "slope": deg(45.0), "cut_off": 1000}),
    ));
    let b = geometry(&s, cut);
    assert!(b.validate_solid().is_ok());
    assert!(tol::eq_len(
        b.bounding_box().expect("bbox").max.z,
        3000.0 + 1000.0 + 300.0
    ));
}

#[test]
fn roof_by_extrusion_hangs_below_its_profile() {
    let (mut s, l1, _) = house();
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"profile": [p(0.0, -500.0, 3000.0), p(0.0, 2000.0, 4500.0), p(0.0, 4500.0, 3000.0)],
               "extrusion_start": -500, "extrusion_end": 6500, "level": l1}),
    ));
    let b = geometry(&s, roof);
    assert!(b.validate_solid().is_ok());
    let bb = b.bounding_box().expect("bbox");
    assert!(tol::eq_len(bb.max.z, 4500.0));
    // The chain runs +y: the normal on its right is +x.
    assert!(tol::eq_len(bb.min.x, -500.0) && tol::eq_len(bb.max.x, 6500.0));
    let parts = crate::model::roof::roof_planes(
        s.doc(),
        s.doc().get(roof).expect("roof"),
        match &s.doc().get(roof).expect("roof").body {
            ElementBody::Roof(r) => r,
            _ => panic!("not a roof"),
        },
    )
    .expect("parts");
    assert_eq!(parts.len(), 2);
    let v: f64 = parts.iter().map(|p| p.volume()).sum();
    assert!((v - b.volume()).abs() < 1e-6 * b.volume());
}

#[test]
fn hip_roof_planes_add_up_to_the_roof() {
    let (mut s, _, l2) = house();
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l2}),
    ));
    let e = s.doc().get(roof).expect("roof").clone();
    let ElementBody::Roof(r) = &e.body else {
        panic!("not a roof")
    };
    let parts = crate::model::roof::roof_planes(s.doc(), &e, r).expect("parts");
    assert_eq!(parts.len(), 4);
    assert!(parts.iter().all(|p| p.validate_solid().is_ok()));
}

#[test]
fn ceiling_sits_at_its_offset_and_slopes_from_an_edge() {
    let (mut s, l1, _) = house();
    let c = id(&run(
        &mut s,
        "create_ceiling",
        json!({"points": rect(100.0, 100.0, 5800.0, 3800.0), "level": l1}),
    ));
    let bb = bbox(&s, c);
    assert!(tol::eq_len(bb.min.z, 2700.0) && tol::eq_len(bb.max.z, 2725.0));
    run(
        &mut s,
        "set_ceiling",
        json!({"ceiling": c, "offset": 2400, "slope": {"edge": 0, "angle": deg(30.0)}}),
    );
    let bb = bbox(&s, c);
    assert!(tol::eq_len(bb.min.z, 2400.0));
    let t = 25.0 * (1.0 + deg(30.0).tan().powi(2)).sqrt();
    assert!(tol::eq_len(bb.max.z, 2400.0 + 3800.0 * deg(30.0).tan() + t));
    run(&mut s, "set_ceiling", json!({"ceiling": c, "slope": null}));
    assert!(tol::eq_len(bbox(&s, c).max.z, 2425.0));
    let area = match s
        .doc()
        .get(c)
        .and_then(|e| e.param(crate::model::keys::AREA))
    {
        Some(crate::model::ParamValue::Area(a)) => *a,
        _ => 0.0,
    };
    assert!((area - 5800.0 * 3800.0).abs() < 1.0);
}

#[test]
fn sloped_floor_rises_from_its_edge_and_flattens_again() {
    let (mut s, l1, _) = house();
    let f = id(&run(
        &mut s,
        "create_floor",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l1, "slope": {"edge": 3, "angle": deg(5.0)}}),
    ));
    let bb = bbox(&s, f);
    // Edge 3 runs x = 0 (4000 → 0): the top rises towards x = 6000.
    let rise = 6000.0 * deg(5.0).tan();
    assert!(tol::eq_len(bb.max.z, rise));
    run(&mut s, "set_floor", json!({"floor": f, "slope": null}));
    let bb = bbox(&s, f);
    assert!(tol::eq_len(bb.max.z, 0.0) && tol::eq_len(bb.min.z, -200.0));
    // Omitted slope keeps the value.
    run(
        &mut s,
        "set_floor",
        json!({"floor": f, "slope": {"edge": 0, "angle": deg(5.0)}}),
    );
    run(&mut s, "set_floor", json!({"floor": f, "offset": 100}));
    assert!(tol::eq_len(
        bbox(&s, f).max.z,
        100.0 + 4000.0 * deg(5.0).tan()
    ));
}

#[test]
fn degenerate_inputs_fail_with_their_codes_and_roll_back() {
    let (mut s, l1, l2) = house();
    let wall = s
        .doc()
        .elements()
        .find(|e| e.as_wall().is_some())
        .map(|e| e.id)
        .expect("wall");
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l2}),
    ));
    let ceiling = id(&run(
        &mut s,
        "create_ceiling",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l1}),
    ));
    let floor = id(&run(
        &mut s,
        "create_floor",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l1}),
    ));
    let l_shape = json!([{"x":0,"y":0},{"x":4000,"y":0},{"x":4000,"y":2000},{"x":2000,"y":2000},{"x":2000,"y":4000},{"x":0,"y":4000}]);
    let bow = json!([{"x":0,"y":0},{"x":2000,"y":2000},{"x":2000,"y":0},{"x":0,"y":1000}]);
    let cases: Vec<(&str, Value, &str)> = vec![
        (
            "create_roof",
            json!({"points": [{"x":0,"y":0},{"x":1000,"y":0}]}),
            "ferro.roof.open_footprint",
        ),
        (
            "create_roof",
            json!({"points": [{"x":0,"y":0},{"x":1000,"y":0},{"x":2000,"y":0}]}),
            "ferro.roof.open_footprint",
        ),
        (
            "create_roof",
            json!({"points": bow}),
            "ferro.roof.self_intersecting",
        ),
        (
            "create_roof",
            json!({"points": l_shape}),
            "ferro.roof.concave_footprint",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "slope": 0}),
            "ferro.roof.no_slope",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "slope": deg(89.5)}),
            "ferro.roof.no_slope",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "edges": [{}, {}]}),
            "ferro.roof.open_footprint",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "overhang": -10}),
            "ferro.geom.degenerate",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "cut_off": 0}),
            "ferro.geom.degenerate",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 0.4)}),
            "ferro.geom.short_curve",
        ),
        ("create_roof", json!({}), "ferro.geom.degenerate"),
        // One slope 0.0001° off on a square: the apex splits into a sliver ridge.
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 4000.0, 4000.0), "slope": deg(30.0), "edges": [{"slope": deg(30.0001)}, {}, {}, {}]}),
            "ferro.geom.short_curve",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "profile": [p(0.0,0.0,0.0), p(1.0,0.0,0.0)]}),
            "ferro.geom.degenerate",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "level": wall}),
            "ferro.model.not_a_level",
        ),
        (
            "create_roof",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "roof_type": wall}),
            "ferro.model.wrong_type",
        ),
        (
            "create_roof",
            json!({"profile": [p(0.0,0.0,0.0), p(0.0,1000.0,500.0)], "extrusion_end": 0}),
            "ferro.roof.zero_depth",
        ),
        (
            "create_roof",
            json!({"profile": [p(0.0,0.0,0.0), p(0.0,1000.0,500.0), p(0.0,0.0,0.0)], "extrusion_end": 1000}),
            "ferro.roof.profile_closed",
        ),
        (
            "create_roof",
            json!({"profile": [p(0.0,0.0,0.0), p(100.0,1000.0,500.0), p(0.0,2000.0,0.0)], "extrusion_end": 1000}),
            "ferro.geom.not_planar",
        ),
        (
            "create_roof",
            json!({"profile": [p(0.0,0.0,0.0), p(0.0,1000.0,500.0), p(0.0,500.0,800.0), p(0.0,2000.0,0.0)], "extrusion_end": 1000}),
            "ferro.geom.self_intersecting_profile",
        ),
        (
            "create_roof",
            json!({"profile": [p(0.0,0.0,0.0)], "extrusion_end": 1000}),
            "ferro.geom.degenerate",
        ),
        (
            "set_roof",
            json!({"roof": wall, "slope": 0.3}),
            "ferro.model.not_a_roof",
        ),
        ("set_roof", json!({"roof": 9999}), "ferro.model.not_found"),
        (
            "set_roof",
            json!({"roof": roof, "extrusion_start": 10}),
            "ferro.geom.degenerate",
        ),
        (
            "set_roof",
            json!({"roof": roof, "slope": 0}),
            "ferro.roof.no_slope",
        ),
        (
            "create_roof_type",
            json!({"name": "R", "thickness": 0}),
            "ferro.model.invalid_structure",
        ),
        (
            "create_roof_type",
            json!({"name": "Generic - 300mm", "thickness": 10}),
            "ferro.model.duplicate_name",
        ),
        (
            "set_roof_type",
            json!({"roof_type": wall, "thickness": 10}),
            "ferro.model.wrong_type",
        ),
        (
            "create_ceiling",
            json!({"points": [{"x":0,"y":0},{"x":1000,"y":0}]}),
            "ferro.ceiling.open_outline",
        ),
        (
            "create_ceiling",
            json!({"points": bow}),
            "ferro.geom.self_intersecting_profile",
        ),
        (
            "create_ceiling",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "slope": {"edge": 4, "angle": 0.1}}),
            "ferro.ceiling.slope_edge",
        ),
        (
            "create_ceiling",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "slope": {"edge": 0, "angle": 1.6}}),
            "ferro.geom.degenerate",
        ),
        (
            "create_ceiling",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "level": wall}),
            "ferro.model.not_a_level",
        ),
        (
            "create_ceiling",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "ceiling_type": wall}),
            "ferro.model.wrong_type",
        ),
        (
            "set_ceiling",
            json!({"ceiling": wall}),
            "ferro.model.not_a_ceiling",
        ),
        (
            "set_ceiling",
            json!({"ceiling": ceiling, "points": [{"x":0,"y":0}]}),
            "ferro.ceiling.open_outline",
        ),
        (
            "create_ceiling_type",
            json!({"name": "C"}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_ceiling_type",
            json!({"ceiling_type": roof, "thickness": 10}),
            "ferro.model.wrong_type",
        ),
        (
            "create_floor",
            json!({"points": rect(0.0, 0.0, 1000.0, 1000.0), "slope": {"edge": 7, "angle": 0.1}}),
            "ferro.floor.slope_edge",
        ),
        (
            "set_floor",
            json!({"floor": floor, "slope": {"edge": 4, "angle": 0.1}}),
            "ferro.floor.slope_edge",
        ),
        (
            "set_floor",
            json!({"floor": floor, "slope": {"edge": 0, "angle": 3.0}}),
            "ferro.geom.degenerate",
        ),
    ];
    for (tool, args, code) in cases {
        expect_code(&mut s, tool, args, code);
    }
}

#[test]
fn tolerance_edges_and_far_coordinates() {
    let (mut s, l1, l2) = house();
    // Overhangs at 0.005 / 0.01 / 0.02 mm.
    for (k, o) in [0.005, 0.01, 0.02].iter().enumerate() {
        let x = 10_000.0 * (k as f64 + 1.0);
        let r = id(&run(
            &mut s,
            "create_roof",
            json!({"points": rect(x, 0.0, 1000.0, 1000.0), "level": l2, "slope": deg(30.0), "overhang": o}),
        ));
        assert!(geometry(&s, r).validate_solid().is_ok(), "overhang {o}");
    }
    // A shed roof over a 0.51 mm strip (no hips to shorten).
    expect_ok(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 100_000.0, 1000.0, 0.51), "level": l2, "slope": deg(30.0),
               "edges": [{}, {"defines_slope": false}, {"defines_slope": false}, {"defines_slope": false}]}),
    );
    // A footprint corner 0.005 mm off straight is still convex (collinear).
    let nearly = json!([{"x":0,"y":-10_000},{"x":2000,"y":-10_000.005},{"x":4000,"y":-10_000},
                        {"x":4000,"y":-8000},{"x":0,"y":-8000}]);
    expect_ok(
        &mut s,
        "create_roof",
        json!({"points": nearly, "level": l2, "slope": deg(30.0)}),
    );
    // Slopes at the limits.
    expect_ok(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, -20_000.0, 1000.0, 1000.0), "level": l2, "slope": deg(89.0)}),
    );
    expect_ok(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, -30_000.0, 1000.0, 1000.0), "level": l2, "slope": 2.0 * tol::ANGLE_TOL}),
    );
    // 5 km from the origin: same shape as near it.
    let far = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(5_000_000.0, 5_000_000.0, 6000.0, 4000.0), "level": l2, "slope": deg(30.0)}),
    ));
    let near = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 50_000.0, 6000.0, 4000.0), "level": l2, "slope": deg(30.0)}),
    ));
    let (a, b) = (geometry(&s, far), geometry(&s, near));
    assert!(a.validate_solid().is_ok());
    assert_eq!(a.face_count(), b.face_count());
    assert!((a.volume() - b.volume()).abs() < 1e-6 * b.volume());
    let c = id(&run(
        &mut s,
        "create_ceiling",
        json!({"points": rect(5_000_000.0, 0.0, 0.51, 1000.0), "level": l1, "slope": {"edge": 1, "angle": deg(30.0)}}),
    ));
    assert!(geometry(&s, c).validate_solid().is_ok());
    // A slope edge just over 0.5 mm is accepted.
    expect_ok(
        &mut s,
        "create_floor",
        json!({"points": rect(0.0, 90_000.0, 0.51, 1000.0), "level": l1, "slope": {"edge": 0, "angle": deg(30.0)}}),
    );
}

#[test]
fn undo_redo_mirror_move_and_pins() {
    let (mut s, l1, l2) = house();
    let before = snapshot(&s);
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l2, "overhang": 300,
               "edges": [{}, {"defines_slope": false}, {}, {"defines_slope": false}]}),
    ));
    let xroof = id(&run(
        &mut s,
        "create_roof",
        json!({"profile": [p(0.0, 10_000.0, 0.0), p(0.0, 12_000.0, 1000.0), p(0.0, 14_000.0, 0.0)], "extrusion_end": 3000, "level": l2}),
    ));
    let ceiling = id(&run(
        &mut s,
        "create_ceiling",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l1, "slope": {"edge": 0, "angle": 0.2}}),
    ));
    let after = snapshot(&s);
    for _ in 0..3 {
        assert!(s.undo().is_some());
    }
    assert_eq!(snapshot(&s), before);
    for _ in 0..3 {
        assert!(s.redo().is_some());
    }
    assert_eq!(snapshot(&s), after);
    // Mirror about x = 10 m keeps volumes and the gable on the same edges.
    let vols: Vec<f64> = [roof, xroof, ceiling]
        .iter()
        .map(|e| geometry(&s, *e).volume())
        .collect();
    run(
        &mut s,
        "mirror_elements",
        json!({"elements": [roof, xroof, ceiling], "axis": {"start": p(10_000.0, 0.0, 0.0), "end": p(10_000.0, 10.0, 0.0)}}),
    );
    for (e, v) in [roof, xroof, ceiling].iter().zip(&vols) {
        let g = geometry(&s, *e);
        assert!(g.validate_solid().is_ok());
        assert!((g.volume() - v).abs() < 1e-6 * v);
    }
    let bb = bbox(&s, roof);
    assert!(tol::eq_len(bb.min.x, 13_700.0) && tol::eq_len(bb.max.x, 20_300.0));
    let bb = bbox(&s, xroof);
    assert!(tol::eq_len(bb.min.x, 17_000.0) && tol::eq_len(bb.max.x, 20_000.0));
    if let Some(ElementBody::Roof(r)) = s.doc().get(roof).map(|e| &e.body) {
        let RoofShape::Footprint { edges, .. } = &r.shape else {
            panic!("footprint")
        };
        assert_eq!(
            edges.iter().map(|e| e.defines_slope).collect::<Vec<_>>(),
            [false, true, false, true]
        );
    }
    // Move and rotate.
    run(
        &mut s,
        "move_elements",
        json!({"elements": [roof, ceiling], "vector": p(0.0, 0.0, 100.0)}),
    );
    assert!(tol::eq_len(bbox(&s, ceiling).min.z, 2800.0));
    run(
        &mut s,
        "rotate_elements",
        json!({"elements": [xroof], "center": p(20_000.0, 12_000.0, 0.0), "angle": std::f64::consts::FRAC_PI_2}),
    );
    assert!(geometry(&s, xroof).validate_solid().is_ok());
    // Pins: a pinned roof cannot move but can change slope.
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [roof, ceiling], "pinned": true}),
    );
    expect_code(
        &mut s,
        "move_elements",
        json!({"elements": [roof], "vector": p(10.0, 0.0, 0.0)}),
        "ferro.model.pinned",
    );
    expect_code(
        &mut s,
        "move_elements",
        json!({"elements": [ceiling], "vector": p(10.0, 0.0, 0.0)}),
        "ferro.model.pinned",
    );
    expect_ok(&mut s, "set_roof", json!({"roof": roof, "slope": 0.7}));
    expect_ok(
        &mut s,
        "set_ceiling",
        json!({"ceiling": ceiling, "offset": 2500}),
    );
}

#[test]
fn freeze_and_type_edits_regenerate_roofs_and_ceilings() {
    let (mut s, l1, l2) = house();
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l2}),
    ));
    let ceiling = id(&run(
        &mut s,
        "create_ceiling",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l1}),
    ));
    let rt = s.doc().get(roof).and_then(|e| e.type_id).expect("type");
    let z0 = bbox(&s, roof).max.z;
    let o = run(
        &mut s,
        "set_roof_type",
        json!({"roof_type": rt, "thickness": 400}),
    );
    assert_eq!(o.output["instances"], json!(1));
    assert!(bbox(&s, roof).max.z > z0 + 99.0);
    let ct = id(&run(
        &mut s,
        "create_ceiling_type",
        json!({"name": "Thick", "thickness": 50}),
    ));
    run(
        &mut s,
        "set_element_type",
        json!({"element": ceiling, "element_type": ct}),
    );
    assert!(tol::eq_len(bbox(&s, ceiling).max.z, 2750.0));
    expect_code(
        &mut s,
        "set_element_type",
        json!({"element": roof, "element_type": ct}),
        "ferro.model.wrong_type",
    );
    for e in [roof, ceiling] {
        let v = geometry(&s, e).volume();
        run(
            &mut s,
            "set_geometry_source",
            json!({"element": e, "source": "direct"}),
        );
        let el = s.doc().get(e).expect("element");
        assert!(el.as_form().is_some());
        assert!((geometry(&s, e).volume() - v).abs() < 1e-6 * v);
    }
}

#[test]
fn roofs_and_ceilings_round_trip_through_json() {
    let (mut s, l1, l2) = house();
    run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l2, "cut_off": 800}),
    );
    run(
        &mut s,
        "create_roof",
        json!({"profile": [p(0.0, 0.0, 0.0), p(0.0, 2000.0, 1000.0)], "extrusion_end": 3000, "level": l2}),
    );
    run(
        &mut s,
        "create_ceiling",
        json!({"points": rect(0.0, 0.0, 6000.0, 4000.0), "level": l1, "slope": {"edge": 0, "angle": 0.1}}),
    );
    for e in s.doc().elements() {
        let text = serde_json::to_string(e).expect("json");
        let back: crate::model::Element = serde_json::from_str(&text).expect("parse");
        assert_eq!(&back, e);
        if matches!(e.body, ElementBody::Roof(_)) {
            assert!(text.contains("\"kind\":\"roof\""));
        }
    }
}

#[test]
fn walls_attached_to_a_roof_follow_its_underside() {
    let (mut s, _, l2) = house();
    let walls: Vec<ElementId> = s
        .doc()
        .elements()
        .filter(|e| e.as_wall().is_some())
        .map(|e| e.id)
        .collect();
    // Gable over the walls' outer faces (200 mm walls on the axis), 300 mm
    // overhang; gables on the x = const edges.
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(-100.0, -100.0, 6200.0, 4200.0), "level": l2, "slope": deg(30.0), "overhang": 300,
               "edges": [{}, {"defines_slope": false}, {}, {"defines_slope": false}]}),
    ));
    let flat_tops: Vec<f64> = walls.iter().map(|w| bbox(&s, *w).max.z).collect();
    assert!(flat_tops.iter().all(|z| tol::eq_len(*z, 3000.0)));
    for w in &walls {
        let o = run(
            &mut s,
            "create_relationship",
            json!({"kind": "attach", "elements": [w, roof]}),
        );
        assert!(o
            .warnings
            .iter()
            .all(|f| f.code != "ferro.wall.attach_outside"));
    }
    let t30 = deg(30.0).tan();
    for w in &walls {
        let g = geometry(&s, *w);
        assert!(g.validate_solid().is_ok());
        let bb = g.bounding_box().expect("bbox");
        let gable = (bb.max.x - bb.min.x) < 1000.0;
        if gable {
            // Up to the underside at mid-depth (2100 from the eave line).
            assert!(tol::eq_len(bb.max.z, 3000.0 + 2100.0 * t30), "{}", bb.max.z);
        } else {
            // Eave walls: the outer face sits on the eave line (z = 3000),
            // the inner face 200 mm in.
            assert!(tol::eq_len(bb.max.z, 3000.0 + 200.0 * t30), "{}", bb.max.z);
        }
    }
    // Raising the roof drags the walls along; detaching restores them.
    run(
        &mut s,
        "set_roof",
        json!({"roof": roof, "base_offset": 500}),
    );
    assert!(walls.iter().all(|w| bbox(&s, *w).max.z > 3400.0));
    // Deleting the roof restores the walls; a roof that misses part of a
    // wall leaves it its own top, with a warning.
    let small = id(&run(
        &mut s,
        "create_roof",
        json!({"points": rect(0.0, 0.0, 3000.0, 3000.0), "level": l2}),
    ));
    let w0 = walls[0];
    run(&mut s, "delete_elements", json!({"elements": [roof]}));
    assert!(walls
        .iter()
        .all(|w| tol::eq_len(bbox(&s, *w).max.z, 3000.0)));
    let o = run(
        &mut s,
        "create_relationship",
        json!({"kind": "attach", "elements": [w0, small]}),
    );
    assert!(o
        .warnings
        .iter()
        .any(|f| f.code == "ferro.wall.attach_outside"));
    assert!(tol::eq_len(bbox(&s, w0).max.z, 3000.0));
}

#[test]
fn walls_attached_to_an_extrusion_roof_follow_its_profile() {
    let (mut s, _, _) = house();
    let walls: Vec<ElementId> = s
        .doc()
        .elements()
        .filter(|e| e.as_wall().is_some())
        .map(|e| e.id)
        .collect();
    // A gable profile across y at x = -100, swept to x = 6100 (+x is the
    // right-hand normal of a chain running +y).
    let roof = id(&run(
        &mut s,
        "create_roof",
        json!({"profile": [p(-100.0, -400.0, 3300.0), p(-100.0, 2000.0, 4500.0), p(-100.0, 4400.0, 3300.0)],
               "extrusion_start": 0, "extrusion_end": 6200}),
    ));
    for w in &walls {
        run(
            &mut s,
            "create_relationship",
            json!({"kind": "attach", "elements": [w, roof]}),
        );
        assert!(geometry(&s, *w).validate_solid().is_ok());
        assert!(bbox(&s, *w).max.z > 3000.0);
    }
    let gable = walls
        .iter()
        .map(|w| bbox(&s, *w))
        .find(|b| b.max.x - b.min.x < 1000.0)
        .expect("gable wall");
    // The underside is the profile lowered by the roof thickness.
    assert!(gable.max.z < 4500.0 - 299.0 && gable.max.z > 4500.0 - 400.0);
}
