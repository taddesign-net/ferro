//! Columns, beams, grids and reference planes (ADR 0015 §5) through the
//! tool path: basic, degenerate and tolerance-edge cases, wrong ids and
//! kinds, level deletes, copies, type edits and pins. The every-command
//! checks (undo / redo, pins, ids) are in `scenario_tests`.

use super::scenario_common_tests::*;
use super::*;
use crate::math::Point3;
use crate::model::bim::WallTop;
use crate::model::{Category, ElementBody, ElementId};
use serde_json::json;

fn levels(s: &mut Session) -> (ElementId, ElementId) {
    let l1 = id(&run(
        s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let l2 = id(&run(
        s,
        "create_level",
        json!({"name": "L2", "elevation": 3500}),
    ));
    (l1, l2)
}

fn bbox(s: &Session, e: ElementId) -> crate::math::BoundingBox3 {
    geometry(s, e).bounding_box().expect("bbox")
}

fn name(s: &Session, e: ElementId) -> String {
    s.doc()
        .get(e)
        .and_then(|e| e.name.clone())
        .unwrap_or_default()
}

// ------------------------------------------------------------- columns

#[test]
fn column_on_a_level_reaches_the_next_level() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let c = id(&expect_ok(
        &mut s,
        "create_column",
        json!({"location": p(1000.0, 2000.0, 0.0), "level": l1, "top_level": l2}),
    ));
    let e = s.doc().get(c).expect("column");
    assert_eq!(e.category, Category::Columns);
    let t = e.type_id.expect("default type");
    assert_eq!(name(&s, t), "Rectangular 400 x 400");
    let bb = bbox(&s, c);
    assert!((bb.min.z - 0.0).abs() < 1e-9 && (bb.max.z - 3500.0).abs() < 1e-9);
    assert!((bb.min.x - 800.0).abs() < 1e-9 && (bb.max.y - 2200.0).abs() < 1e-9);
    // Moving L2 drags the top.
    run(
        &mut s,
        "set_level_elevation",
        json!({"level": l2, "elevation": 4000}),
    );
    assert!((bbox(&s, c).max.z - 4000.0).abs() < 1e-9);
    // A second column reuses the default type.
    let c2 = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(5000.0, 0.0, 0.0), "level": l1}),
    ));
    assert_eq!(s.doc().get(c2).and_then(|e| e.type_id), Some(t));
    assert!((bbox(&s, c2).max.z - 3000.0).abs() < 1e-9, "default 3 m");
}

#[test]
fn structural_column_slants_and_keeps_its_own_types() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let ct = id(&expect_ok(
        &mut s,
        "create_column_type",
        json!({"name": "HEB 300", "category": "structural_columns",
               "profile": {"shape": "i", "h": 300, "b": 300, "tw": 11, "tf": 19}}),
    ));
    // The same name is free in the other column category.
    expect_ok(
        &mut s,
        "create_column_type",
        json!({"name": "HEB 300", "profile": {"shape": "rectangle", "w": 300, "d": 300}}),
    );
    expect_code(
        &mut s,
        "create_column_type",
        json!({"name": "HEB 300", "category": "structural_columns", "profile": {"shape": "circle", "d": 300}}),
        "ferro.model.duplicate_name",
    );
    let c = id(&expect_ok(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "level": l1, "top_level": l2, "category": "structural_columns",
               "column_type": ct, "slant_top": p(1000.0, 0.0, 0.0)}),
    ));
    let bb = bbox(&s, c);
    assert!(bb.max.x > 1000.0, "the top moved east: {}", bb.max.x);
    // A structural type on an architectural column is the wrong type.
    expect_code(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "level": l1, "column_type": ct}),
        "ferro.model.wrong_type",
    );
    expect_code(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "slant_top": p(500.0, 0.0, 0.0)}),
        "ferro.model.invalid_category",
    );
    expect_code(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "category": "walls"}),
        "ferro.model.invalid_category",
    );
    // Straighten it again.
    expect_ok(&mut s, "set_column", json!({"column": c, "vertical": true}));
    assert!((bbox(&s, c).max.x - 150.0).abs() < 1e-6);
}

#[test]
fn degenerate_columns_fail_and_roll_back() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    for (args, code) in [
        (
            json!({"location": p(0.0, 0.0, 0.0), "height": 0}),
            "ferro.column.no_height",
        ),
        (
            json!({"location": p(0.0, 0.0, 0.0), "height": -100}),
            "ferro.column.no_height",
        ),
        (
            json!({"location": p(0.0, 0.0, 0.0), "level": l1, "top_level": l1}),
            "ferro.column.no_height",
        ),
        (
            json!({"location": p(0.0, 0.0, 0.0), "height": 1000, "category": "structural_columns", "slant_top": p(5000.0, 0.0, 0.0)}),
            "ferro.column.slant_too_flat",
        ),
        (
            json!({"location": p(0.0, 0.0, 0.0), "level": 9999}),
            "ferro.model.not_found",
        ),
        (
            json!({"location": p(0.0, 0.0, 0.0), "top_level": 9999}),
            "ferro.model.not_found",
        ),
        (
            json!({"location": p(0.0, 0.0, 0.0), "column_type": l1}),
            "ferro.model.wrong_type",
        ),
    ] {
        expect_code(&mut s, "create_column", args, code);
    }
    expect_code(
        &mut s,
        "set_column",
        json!({"column": l1, "rotation": 1.0}),
        "ferro.model.wrong_type",
    );
    expect_code(
        &mut s,
        "set_column",
        json!({"column": 9999}),
        "ferro.model.not_found",
    );
    for (profile, code) in [
        (
            json!({"shape": "i", "h": 300, "b": 150, "tw": 7, "tf": 0}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"shape": "box", "h": 200, "b": 100, "t": 50}),
            "ferro.geom.invalid_profile",
        ),
        (
            json!({"shape": "custom", "outer": [{"x":0,"y":0},{"x":100,"y":100},{"x":100,"y":0},{"x":0,"y":100}]}),
            "ferro.geom.self_intersecting_profile",
        ),
    ] {
        expect_code(
            &mut s,
            "create_column_type",
            json!({"name": "Bad", "profile": profile}),
            code,
        );
    }
    expect_code(
        &mut s,
        "create_column_type",
        json!({"name": " ", "profile": {"shape": "circle", "d": 300}}),
        "ferro.model.invalid_name",
    );
    expect_code(
        &mut s,
        "create_column_type",
        json!({"name": "M", "profile": {"shape": "circle", "d": 300}, "material": l1}),
        "ferro.model.not_a_material",
    );
}

#[test]
fn column_height_tolerance_edges() {
    let mut s = session();
    for d in [0.005, 0.01, 0.02] {
        expect_code(
            &mut s,
            "create_column",
            json!({"location": p(0.0, 0.0, 0.0), "height": 0.5 - d}),
            "ferro.column.no_height",
        );
        expect_ok(
            &mut s,
            "create_column",
            json!({"location": p(0.0, 0.0, 0.0), "height": 0.5 + d}),
        );
    }
}

#[test]
fn deleting_levels_keeps_columns_in_place() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    run(
        &mut s,
        "set_level_elevation",
        json!({"level": l1, "elevation": 500}),
    );
    let c = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "level": l1, "base_offset": 100, "top_level": l2, "top_offset": -200}),
    ));
    let before = bbox(&s, c);
    expect_ok(&mut s, "delete_elements", json!({"elements": [l1, l2]}));
    let after = bbox(&s, c);
    assert!(before.min.is_almost_equal(after.min) && before.max.is_almost_equal(after.max));
    let ElementBody::Column(col) = &s.doc().get(c).expect("column").body else {
        panic!("not a column")
    };
    assert!(matches!(col.top, WallTop::Unconnected { .. }));
}

#[test]
fn editing_a_column_type_regenerates_its_columns() {
    let mut s = session();
    let ct = id(&run(
        &mut s,
        "create_column_type",
        json!({"name": "C1", "profile": {"shape": "rectangle", "w": 300, "d": 300}}),
    ));
    let c = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "column_type": ct}),
    ));
    let o = expect_ok(
        &mut s,
        "set_column_type",
        json!({"column_type": ct, "profile": {"shape": "circle", "d": 600}}),
    );
    assert_eq!(o.output["instances"], 1);
    assert!((bbox(&s, c).max.x - 300.0).abs() < 1.0);
    expect_code(
        &mut s,
        "set_column_type",
        json!({"column_type": c}),
        "ferro.model.wrong_type",
    );
    // set_element_type swaps within the category only.
    let other = id(&run(
        &mut s,
        "create_column_type",
        json!({"name": "S1", "category": "structural_columns", "profile": {"shape": "circle", "d": 300}}),
    ));
    expect_code(
        &mut s,
        "set_element_type",
        json!({"element": c, "element_type": other}),
        "ferro.model.wrong_type",
    );
    let same = id(&run(
        &mut s,
        "create_column_type",
        json!({"name": "C2", "profile": {"shape": "rectangle", "w": 500, "d": 500}}),
    ));
    expect_ok(
        &mut s,
        "set_element_type",
        json!({"element": c, "element_type": same}),
    );
    assert!((bbox(&s, c).max.x - 250.0).abs() < 1e-6);
}

#[test]
fn moving_and_rotating_a_column_turns_its_section() {
    let mut s = session();
    let c = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "rotation": 0.0}),
    ));
    expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [c], "vector": p(1000.0, 0.0, 200.0)}),
    );
    let bb = bbox(&s, c);
    assert!((bb.min.x - 800.0).abs() < 1e-9 && (bb.min.z - 200.0).abs() < 1e-9);
    expect_ok(
        &mut s,
        "rotate_elements",
        json!({"elements": [c], "center": p(1000.0, 0.0, 0.0), "angle": std::f64::consts::FRAC_PI_4}),
    );
    let half = 200.0 * std::f64::consts::SQRT_2;
    assert!((bbox(&s, c).max.x - 1000.0 - half).abs() < 1e-6);
}

// --------------------------------------------------------------- beams

#[test]
fn two_3d_points_give_a_sloped_beam() {
    let mut s = session();
    let (_, l2) = levels(&mut s);
    let b = id(&expect_ok(
        &mut s,
        "create_beam",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 1000.0), "level": l2}),
    ));
    let e = s.doc().get(b).expect("beam");
    assert_eq!(e.category, Category::StructuralFraming);
    assert_eq!(
        e.type_id.map(|t| name(&s, t)).as_deref(),
        Some("Rectangular 300 x 600")
    );
    let bb = bbox(&s, b);
    // Hangs below the curve: the top end is at L2 + 1000.
    assert!(bb.max.z > 3500.0 + 1000.0 - 1e-6 && bb.max.z < 3500.0 + 1000.0 + 100.0);
    // The section stays square to the curve: its 600 mm depth drops
    // 600 · cos(slope) below the start.
    let len = (6000.0f64.powi(2) + 1000.0f64.powi(2)).sqrt();
    assert!(
        (bb.min.z - (3500.0 - 600.0 * 6000.0 / len)).abs() < 1e-6,
        "{}",
        bb.min.z
    );
    let v = geometry(&s, b).volume();
    assert!((v - 300.0 * 600.0 * len).abs() < 1.0, "{v}");
}

#[test]
fn beams_connect_to_columns_and_take_types() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let c1 = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(0.0, 0.0, 0.0), "level": l1, "top_level": l2, "category": "structural_columns"}),
    ));
    let c2 = id(&run(
        &mut s,
        "create_column",
        json!({"location": p(6000.0, 0.0, 0.0), "level": l1, "top_level": l2, "category": "structural_columns"}),
    ));
    let bt = id(&expect_ok(
        &mut s,
        "create_beam_type",
        json!({"name": "IPE 300", "profile": {"shape": "i", "h": 300, "b": 150, "tw": 7.1, "tf": 10.7}}),
    ));
    let b = id(&expect_ok(
        &mut s,
        "create_beam",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l2, "beam_type": bt}),
    ));
    for c in [c1, c2] {
        expect_ok(
            &mut s,
            "create_relationship",
            json!({"kind": "connect", "elements": [b, c]}),
        );
    }
    assert_eq!(s.doc().relationships().count(), 2);
    expect_code(
        &mut s,
        "create_beam_type",
        json!({"name": "IPE 300", "profile": {"shape": "rectangle", "w": 1, "d": 1}}),
        "ferro.model.duplicate_name",
    );
    expect_code(
        &mut s,
        "create_beam",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "beam_type": c1}),
        "ferro.model.wrong_type",
    );
    let o = expect_ok(
        &mut s,
        "set_beam_type",
        json!({"beam_type": bt, "profile": {"shape": "rectangle", "w": 200, "d": 400}}),
    );
    assert_eq!(o.output["instances"], 1);
    assert!((bbox(&s, b).min.z - (3500.0 - 400.0)).abs() < 1e-6);
}

#[test]
fn arc_beams_justification_and_set_beam() {
    let mut s = session();
    let b = id(&expect_ok(
        &mut s,
        "create_beam",
        json!({"start": p(0.0, 0.0, 3000.0), "mid": p(3000.0, 1000.0, 3000.0), "end": p(6000.0, 0.0, 3000.0),
               "z_justification": "center", "y_justification": "left"}),
    ));
    let bb = bbox(&s, b);
    assert!((bb.max.z - 3300.0).abs() < 1e-6 && (bb.min.z - 2700.0).abs() < 1e-6);
    expect_ok(
        &mut s,
        "set_beam",
        json!({"beam": b, "straight": true, "z_justification": "bottom"}),
    );
    let bb = bbox(&s, b);
    assert!((bb.min.z - 3000.0).abs() < 1e-6);
    expect_ok(
        &mut s,
        "set_beam",
        json!({"beam": b, "end": p(8000.0, 0.0, 3000.0)}),
    );
    assert!((bbox(&s, b).max.x - 8000.0).abs() < 1e-6);
    expect_ok(
        &mut s,
        "set_beam",
        json!({"beam": b, "mid": p(4000.0, 500.0, 3000.0)}),
    );
    expect_code(
        &mut s,
        "set_beam",
        json!({"beam": b, "end": p(9000.0, 0.0, 3000.0)}),
        "ferro.model.invalid_location",
    );
}

#[test]
fn degenerate_beams_fail_and_roll_back() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    for (args, code) in [
        (
            json!({"start": p(0.0, 0.0, 0.0), "end": p(0.0, 0.0, 0.0)}),
            "ferro.beam.too_short",
        ),
        (
            json!({"start": p(0.0, 0.0, 0.0), "end": p(0.0, 0.0, 3000.0)}),
            "ferro.beam.curve_unsupported",
        ),
        (
            json!({"start": p(0.0, 0.0, 0.0), "mid": p(500.0, 0.0, 0.0), "end": p(1000.0, 0.0, 0.0)}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"start": p(0.0, 0.0, 0.0), "end": p(1000.0, 0.0, 0.0), "level": 9999}),
            "ferro.model.not_found",
        ),
    ] {
        match checked(&mut s, "create_beam", args.clone()) {
            Ok(_) => panic!("{args}: expected {code}"),
            Err(f) => assert!(
                f[0].code == code
                    || code == "ferro.geom.degenerate" && f[0].code.starts_with("ferro.geom."),
                "{args}: {f:?}"
            ),
        }
    }
    expect_code(
        &mut s,
        "set_beam",
        json!({"beam": l1}),
        "ferro.model.wrong_type",
    );
    for d in [0.005, 0.01, 0.02] {
        expect_code(
            &mut s,
            "create_beam",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(0.5 - d, 0.0, 0.0)}),
            "ferro.beam.too_short",
        );
        expect_ok(
            &mut s,
            "create_beam",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(0.5 + d, 0.0, 0.0)}),
        );
    }
}

// --------------------------------------------------------------- grids

#[test]
fn grids_auto_name_and_refuse_duplicates() {
    let mut s = session();
    let names: Vec<String> = (0..3)
        .map(|i| {
            let x = 6000.0 * i as f64;
            run(
                &mut s,
                "create_grid",
                json!({"start": p(x, 0.0, 0.0), "end": p(x, 20_000.0, 0.0)}),
            )
            .output["name"]
                .as_str()
                .expect("name")
                .to_string()
        })
        .collect();
    assert_eq!(names, ["1", "2", "3"]);
    let a = id(&run(
        &mut s,
        "create_grid",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(20_000.0, 0.0, 0.0), "name": "A"}),
    ));
    let b = run(
        &mut s,
        "create_grid",
        json!({"start": p(0.0, 6000.0, 0.0), "end": p(20_000.0, 6000.0, 0.0)}),
    );
    assert_eq!(b.output["name"], "B");
    expect_code(
        &mut s,
        "create_grid",
        json!({"start": p(0.0, 9000.0, 0.0), "end": p(20_000.0, 9000.0, 0.0), "name": "A"}),
        "ferro.grid.name_taken",
    );
    expect_code(
        &mut s,
        "set_grid",
        json!({"grid": a, "name": "B"}),
        "ferro.grid.name_taken",
    );
    expect_ok(&mut s, "set_grid", json!({"grid": a, "name": "A"}));
    // Copies continue the sequence.
    let o = expect_ok(
        &mut s,
        "copy_elements",
        json!({"elements": [a], "vector": p(0.0, 12_000.0, 0.0)}),
    );
    let copy: Vec<ElementId> = serde_json::from_value(o.output["elements"].clone()).expect("ids");
    assert_eq!(name(&s, copy[0]), "C");
}

#[test]
fn grids_take_arcs_chains_and_extents() {
    let mut s = session();
    let g = id(&expect_ok(
        &mut s,
        "create_grid",
        json!({"start": p(0.0, 0.0, 0.0), "mid": p(5000.0, 2000.0, 0.0), "end": p(10_000.0, 0.0, 0.0)}),
    ));
    let chain = id(&expect_ok(
        &mut s,
        "create_grid",
        json!({"points": [p(0.0, 5000.0, 0.0), p(5000.0, 5000.0, 0.0), p(8000.0, 9000.0, 0.0)],
               "extent": {"bottom": -1000, "top": 12000}}),
    ));
    let ElementBody::Grid(gr) = &s.doc().get(chain).expect("grid").body else {
        panic!()
    };
    assert_eq!(gr.curves.len(), 2);
    expect_ok(
        &mut s,
        "set_grid",
        json!({"grid": chain, "clear_extent": true}),
    );
    expect_ok(
        &mut s,
        "set_grid",
        json!({"grid": g, "start": p(0.0, 0.0, 0.0), "end": p(0.0, 9000.0, 0.0)}),
    );
    expect_code(
        &mut s,
        "set_grid",
        json!({"grid": g, "extent": {"bottom": 3000, "top": 0}}),
        "ferro.geom.degenerate",
    );
    for (args, code) in [
        (
            json!({"start": p(0.0, 0.0, 0.0), "end": p(0.0, 0.0, 500.0)}),
            "ferro.grid.too_short",
        ),
        (
            json!({"points": [p(0.0, 0.0, 0.0)]}),
            "ferro.grid.too_short",
        ),
        (json!({}), "ferro.model.invalid_location"),
        (
            json!({"start": p(0.0, 0.0, 0.0), "points": [p(0.0, 0.0, 0.0), p(10.0, 0.0, 0.0)]}),
            "ferro.model.invalid_location",
        ),
        (
            json!({"start": p(0.0, 0.0, 0.0), "end": p(1000.0, 0.0, 0.0), "name": ""}),
            "ferro.model.invalid_name",
        ),
    ] {
        expect_code(&mut s, "create_grid", args, code);
    }
    expect_code(
        &mut s,
        "set_grid",
        json!({"grid": 9999}),
        "ferro.model.not_found",
    );
    for d in [0.005, 0.01, 0.02] {
        expect_code(
            &mut s,
            "create_grid",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(0.5 - d, 0.0, 0.0)}),
            "ferro.grid.too_short",
        );
        expect_ok(
            &mut s,
            "create_grid",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(0.5 + d, 0.0, 0.0)}),
        );
    }
}

// ---------------------------------------------------- reference planes

#[test]
fn three_points_give_a_3d_reference_plane() {
    let mut s = session();
    let r = id(&expect_ok(
        &mut s,
        "create_reference_plane",
        json!({"points": [p(0.0, 0.0, 0.0), p(4000.0, 0.0, 0.0), p(0.0, 3000.0, 3000.0)], "name": "Roof pitch"}),
    ));
    let ElementBody::ReferencePlane(rp) = &s.doc().get(r).expect("plane").body else {
        panic!()
    };
    assert!(rp.origin.is_almost_equal(Point3::new(2000.0, 0.0, 0.0)));
    let n = rp.normal;
    assert!((n.x).abs() < 1e-12 && (n.y + n.z).abs() < 1e-12, "{n:?}");
    assert!((rp.half_size.u.mm() - 2000.0).abs() < 1e-9);
    assert!((rp.half_size.v.mm() - 3000.0 * std::f64::consts::SQRT_2).abs() < 1e-6);
    expect_code(
        &mut s,
        "create_reference_plane",
        json!({"origin": p(0.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0), "name": "Roof pitch"}),
        "ferro.model.duplicate_name",
    );
    expect_ok(
        &mut s,
        "set_reference_plane",
        json!({"reference_plane": r, "normal": p(0.0, 0.0, 1.0), "origin": p(0.0, 0.0, 3000.0)}),
    );
    expect_code(
        &mut s,
        "set_reference_plane",
        json!({"reference_plane": r, "x_dir": p(0.0, 0.0, 1.0)}),
        "ferro.reference_plane.degenerate",
    );
}

#[test]
fn degenerate_reference_planes_fail() {
    let mut s = session();
    for (args, code) in [
        (
            json!({"points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)]}),
            "ferro.reference_plane.degenerate",
        ),
        (
            json!({"origin": p(0.0, 0.0, 0.0), "normal": p(0.0, 0.0, 0.0)}),
            "ferro.reference_plane.degenerate",
        ),
        (
            json!({"origin": p(0.0, 0.0, 0.0), "normal": p(0.0, 0.0, 1.0), "x_dir": p(0.0, 0.0, 2.0)}),
            "ferro.reference_plane.degenerate",
        ),
        (
            json!({"origin": p(0.0, 0.0, 0.0), "normal": p(0.0, 0.0, 1.0), "half_size": {"u": 0.1, "v": 100}}),
            "ferro.reference_plane.degenerate",
        ),
        (
            json!({"points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0)]}),
            "ferro.model.invalid_location",
        ),
        (
            json!({"origin": p(0.0, 0.0, 0.0)}),
            "ferro.model.invalid_location",
        ),
    ] {
        expect_code(&mut s, "create_reference_plane", args, code);
    }
    expect_code(
        &mut s,
        "set_reference_plane",
        json!({"reference_plane": 9999}),
        "ferro.model.not_found",
    );
    // The third point a hair off the line still makes a plane once it is
    // above the angle tolerance; on the line it does not.
    expect_ok(
        &mut s,
        "create_reference_plane",
        json!({"points": [p(0.0, 0.0, 0.0), p(1000.0, 0.0, 0.0), p(500.0, 1.0, 0.0)]}),
    );
}

#[test]
fn datums_follow_moves_and_pins() {
    let mut s = session();
    let g = id(&run(
        &mut s,
        "create_grid",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(0.0, 9000.0, 0.0)}),
    ));
    let r = id(&run(
        &mut s,
        "create_reference_plane",
        json!({"origin": p(0.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0)}),
    ));
    expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [g, r], "vector": p(1000.0, 0.0, 0.0)}),
    );
    let ElementBody::Grid(gr) = &s.doc().get(g).expect("grid").body else {
        panic!()
    };
    assert!(gr.curves[0]
        .start()
        .is_almost_equal(Point3::new(1000.0, 0.0, 0.0)));
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [g, r], "pinned": true}),
    );
    expect_code(
        &mut s,
        "set_grid",
        json!({"grid": g, "start": p(0.0, 0.0, 0.0), "end": p(0.0, 9000.0, 0.0)}),
        "ferro.model.pinned",
    );
    expect_code(
        &mut s,
        "set_reference_plane",
        json!({"reference_plane": r, "origin": p(5.0, 0.0, 0.0)}),
        "ferro.model.pinned",
    );
    // Renaming a pinned datum is not a move.
    expect_ok(&mut s, "set_grid", json!({"grid": g, "name": "Z"}));
}
