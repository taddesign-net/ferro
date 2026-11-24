//! Foundations (ADR 0015 §5, M7-7.8.5–7.8.7) through the tool path:
//! isolated, wall and slab footings; types; failure codes; tolerance edges;
//! hosts; moves, mirrors and level deletes; pins. The every-command checks
//! are in `scenario_tests`.

use super::scenario_common_tests::*;
use super::*;
use crate::model::foundation::FoundationKind;
use crate::model::{Category, ElementBody, ElementId};
use serde_json::{json, Value};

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

fn bbox(s: &Session, e: ElementId) -> crate::math::BoundingBox3 {
    geometry(s, e).bounding_box().expect("bbox")
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn rect(x0: f64, y0: f64, w: f64, d: f64) -> Value {
    json!([
        p(x0, y0, 0.0),
        p(x0 + w, y0, 0.0),
        p(x0 + w, y0 + d, 0.0),
        p(x0, y0 + d, 0.0)
    ])
}

// ------------------------------------------------------------- isolated

#[test]
fn isolated_footing_hangs_below_its_level_with_the_default_type() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let f = id(&expect_ok(
        &mut s,
        "create_foundation",
        json!({"kind": "isolated", "location": p(2000.0, 1000.0, 999.0), "level": l1}),
    ));
    let e = s.doc().get(f).expect("foundation").clone();
    assert_eq!(e.category, Category::StructuralFoundation);
    let t = s.doc().get(e.type_id.expect("type")).expect("type");
    assert_eq!(
        t.name.as_deref(),
        Some("Footing-Rectangular 1500 x 1500 x 500")
    );
    let b = bbox(&s, f);
    assert!(near(b.min.x, 1250.0) && near(b.max.x, 2750.0), "{b:?}");
    assert!(near(b.max.z, 0.0) && near(b.min.z, -500.0));
    // A second footing reuses the default type.
    let g = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "isolated", "location": p(8000.0, 0.0, 0.0), "level": l1, "offset": -200}),
    ));
    assert_eq!(s.doc().get(g).unwrap().type_id, e.type_id);
    assert!(near(bbox(&s, g).max.z, -200.0));
}

#[test]
fn isolated_footing_type_profile_rotation_and_far_away() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let t = id(&expect_ok(
        &mut s,
        "create_foundation_type",
        json!({"name": "F 2000x1000", "kind": "isolated",
               "profile": {"shape": "rectangle", "w": 2000, "d": 1000}, "thickness": 600}),
    ));
    let x0 = 5_000_000.0;
    let f = id(&expect_ok(
        &mut s,
        "create_foundation",
        json!({"foundation_type": t, "location": p(x0, 0.0, 0.0), "rotation": std::f64::consts::FRAC_PI_6, "level": l1}),
    ));
    let b = bbox(&s, f);
    let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let half_x = 1000.0 * c + 500.0 * sn;
    assert!(near(b.max.x - x0, half_x), "{b:?}");
    assert!(near(b.min.z, -600.0));
    // Editing the type regenerates the footing.
    expect_ok(
        &mut s,
        "set_foundation_type",
        json!({"foundation_type": t, "thickness": 800}),
    );
    assert!(near(bbox(&s, f).min.z, -800.0));
}

// ------------------------------------------------------------- wall

#[test]
fn wall_foundation_follows_its_wall_and_goes_with_it() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "height": 3000, "base_offset": 100}),
    ));
    let f = id(&expect_ok(
        &mut s,
        "create_foundation",
        json!({"kind": "wall", "wall": w}),
    ));
    let e = s.doc().get(f).unwrap();
    assert_eq!(e.host_id, Some(w));
    assert_eq!(e.level_id, Some(l1));
    let b = bbox(&s, f);
    // Bearing 900 wide, centred on a 200 mm centreline wall, top at the
    // wall's base (100), 300 deep.
    assert!(near(b.min.y, -450.0) && near(b.max.y, 450.0), "{b:?}");
    assert!(near(b.max.z, 100.0) && near(b.min.z, -200.0));
    assert!(near(b.min.x, 0.0) && near(b.max.x, 6000.0));
    // Moving the wall moves its foundation.
    expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [w], "vector": p(0.0, 2000.0, 0.0)}),
    );
    let b = bbox(&s, f);
    assert!(near(b.min.y, 1550.0) && near(b.max.y, 2450.0), "{b:?}");
    // Deleting the wall deletes its foundation (Revit).
    expect_ok(&mut s, "delete_elements", json!({"elements": [w]}));
    assert!(s.doc().get(f).is_none());
}

#[test]
fn retaining_footing_reaches_heel_and_toe_beyond_the_faces() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "height": 3000}),
    ));
    let t = id(&expect_ok(
        &mut s,
        "create_foundation_type",
        json!({"name": "Retaining", "kind": "wall", "heel": 600, "toe": 300, "thickness": 400}),
    ));
    let f = id(&expect_ok(
        &mut s,
        "create_foundation",
        json!({"foundation_type": t, "wall": w}),
    ));
    // Exterior (left, +y) face at 100, interior at -100.
    let b = bbox(&s, f);
    assert!(near(b.max.y, 400.0) && near(b.min.y, -700.0), "{b:?}");
    assert!(near(b.min.z, -400.0));
}

#[test]
fn curved_wall_foundation() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let w = id(&run(
        &mut s,
        "create_arc_wall",
        json!({"start": p(0.0, 0.0, 0.0), "mid": p(3000.0, 3000.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "height": 3000}),
    ));
    let f = id(&expect_ok(
        &mut s,
        "create_foundation",
        json!({"kind": "wall", "wall": w}),
    ));
    let b = bbox(&s, f);
    assert!(b.max.y > 3400.0 && b.max.y < 3500.0, "{b:?}");
}

// ------------------------------------------------------------- slab

#[test]
fn foundation_slab_takes_its_outline_holes_and_layers() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let f = id(&expect_ok(
        &mut s,
        "create_foundation",
        json!({"kind": "slab", "outline": rect(0.0, 0.0, 10_000.0, 8000.0),
               "holes": [rect(1000.0, 1000.0, 1000.0, 1000.0)], "level": l1, "offset": -150}),
    ));
    let b = bbox(&s, f);
    assert!(near(b.max.z, -150.0) && near(b.min.z, -450.0), "{b:?}");
    let t = id(&expect_ok(
        &mut s,
        "create_foundation_type",
        json!({"name": "Raft 500", "kind": "slab", "layers": [
            {"function": "structure", "thickness": 400}, {"function": "substrate", "thickness": 100}]}),
    ));
    expect_ok(
        &mut s,
        "set_element_type",
        json!({"element": f, "element_type": t}),
    );
    assert!(near(bbox(&s, f).min.z, -650.0));
}

// ------------------------------------------------------------- failures

#[test]
fn foundation_failures_have_their_codes() {
    let mut s = session();
    let (l1, _) = levels(&mut s);
    let w = id(&run(
        &mut s,
        "create_wall",
        json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1}),
    ));
    let pad = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "isolated", "location": p(0.0, 0.0, 0.0)}),
    ));
    let cases = [
        (
            json!({"location": p(0.0, 0.0, 0.0)}),
            "ferro.foundation.invalid_input",
        ),
        (
            json!({"kind": "isolated"}),
            "ferro.foundation.invalid_input",
        ),
        (
            json!({"kind": "isolated", "location": p(0.0, 0.0, 0.0), "wall": w}),
            "ferro.foundation.invalid_input",
        ),
        (json!({"kind": "wall"}), "ferro.foundation.invalid_input"),
        (
            json!({"kind": "wall", "wall": l1}),
            "ferro.foundation.no_host",
        ),
        (
            json!({"kind": "wall", "wall": 999_999}),
            "ferro.model.not_found",
        ),
        (
            json!({"kind": "slab", "outline": [p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0)]}),
            "ferro.geom.degenerate",
        ),
        (
            json!({"kind": "isolated", "location": p(0.0, 0.0, 0.0), "foundation_type": w}),
            "ferro.model.wrong_type",
        ),
        (
            json!({"kind": "isolated", "location": p(0.0, 0.0, 0.0), "level": w}),
            "ferro.model.not_a_level",
        ),
    ];
    for (args, code) in cases {
        expect_code(&mut s, "create_foundation", args, code);
    }
    let type_cases = [
        (
            json!({"name": "A", "kind": "isolated", "thickness": 0}),
            "ferro.foundation.zero_size",
        ),
        (
            json!({"name": "A", "kind": "isolated", "profile": {"shape": "rectangle", "w": 0.1, "d": 1000}}),
            "ferro.foundation.zero_size",
        ),
        (
            json!({"name": "A", "kind": "wall", "width": 0.2}),
            "ferro.foundation.zero_size",
        ),
        (
            json!({"name": "A", "kind": "wall", "heel": -1}),
            "ferro.foundation.zero_size",
        ),
        (
            json!({"name": "A", "kind": "wall", "width": 900, "toe": 100}),
            "ferro.foundation.invalid_input",
        ),
        (
            json!({"name": "A", "kind": "slab", "width": 900}),
            "ferro.foundation.invalid_input",
        ),
        (
            json!({"name": "A", "kind": "slab", "layers": [{"function": "structure", "thickness": 0.1}]}),
            "ferro.floor.thin",
        ),
        (
            json!({"name": " ", "kind": "slab"}),
            "ferro.model.invalid_name",
        ),
        (
            json!({"name": "A", "kind": "slab", "material": l1}),
            "ferro.model.not_a_material",
        ),
    ];
    for (args, code) in type_cases {
        expect_code(&mut s, "create_foundation_type", args, code);
    }
    expect_code(
        &mut s,
        "set_foundation",
        json!({"foundation": pad, "wall": w}),
        "ferro.foundation.invalid_input",
    );
    expect_code(
        &mut s,
        "set_foundation",
        json!({"foundation": w, "offset": 10}),
        "ferro.model.wrong_type",
    );
    let slab_type = id(&run(
        &mut s,
        "create_foundation_type",
        json!({"name": "S", "kind": "slab"}),
    ));
    expect_code(
        &mut s,
        "set_element_type",
        json!({"element": pad, "element_type": slab_type}),
        "ferro.model.wrong_type",
    );
    assert!(AnyCommand::from_tool("create_foundation", &json!({"kind": "pad"})).is_err());
}

#[test]
fn thickness_tolerance_edges() {
    for (t, ok) in [(0.005, false), (0.01, false), (0.02, false), (0.5, true)] {
        let mut s = session();
        let r = checked(
            &mut s,
            "create_foundation_type",
            json!({"name": "T", "kind": "isolated", "thickness": t}),
        );
        assert_eq!(r.is_ok(), ok, "{t}: {r:?}");
    }
    // A wall footing width at the limit.
    for (w, ok) in [(0.005, false), (0.02, false), (0.5, true)] {
        let mut s = session();
        let r = checked(
            &mut s,
            "create_foundation_type",
            json!({"name": "W", "kind": "wall", "width": w}),
        );
        assert_eq!(r.is_ok(), ok, "{w}: {r:?}");
    }
}

// ------------------------------------------------------------- edits

#[test]
fn moves_mirrors_copies_and_level_deletes_keep_foundations_in_place() {
    let mut s = session();
    let (l1, l2) = levels(&mut s);
    let pad = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "isolated", "location": p(1000.0, 0.0, 0.0), "level": l2}),
    ));
    let slab = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "slab", "outline": rect(0.0, 0.0, 4000.0, 3000.0), "level": l1}),
    ));
    expect_ok(
        &mut s,
        "move_elements",
        json!({"elements": [pad, slab], "vector": p(1000.0, 0.0, -100.0)}),
    );
    assert!(near(bbox(&s, pad).max.z, 2900.0));
    assert!(near(bbox(&s, slab).min.x, 1000.0));
    expect_ok(
        &mut s,
        "mirror_elements",
        json!({"elements": [pad, slab], "axis": {"start": p(10_000.0, 0.0, 0.0), "end": p(10_000.0, 1.0, 0.0)}}),
    );
    let b = bbox(&s, pad);
    assert!(near(b.min.x, 17_250.0) && near(b.max.x, 18_750.0), "{b:?}");
    let b = bbox(&s, slab);
    assert!(near(b.min.x, 15_000.0) && near(b.max.x, 19_000.0), "{b:?}");
    let o = expect_ok(
        &mut s,
        "copy_elements",
        json!({"elements": [pad], "vector": p(0.0, 5000.0, 0.0)}),
    );
    assert_eq!(o.output["elements"].as_array().unwrap().len(), 1);
    let before = bbox(&s, pad);
    expect_ok(&mut s, "delete_elements", json!({"elements": [l2]}));
    let after = bbox(&s, pad);
    assert!(near(before.max.z, after.max.z), "{before:?} {after:?}");
    let ElementBody::Foundation(f) = &s.doc().get(pad).unwrap().body else {
        panic!("foundation")
    };
    assert_eq!(f.kind, FoundationKind::Isolated);
}

#[test]
fn pinned_foundation_refuses_a_move() {
    let mut s = session();
    let pad = id(&run(
        &mut s,
        "create_foundation",
        json!({"kind": "isolated", "location": p(0.0, 0.0, 0.0)}),
    ));
    run(
        &mut s,
        "set_pinned",
        json!({"elements": [pad], "pinned": true}),
    );
    expect_code(
        &mut s,
        "move_elements",
        json!({"elements": [pad], "vector": p(100.0, 0.0, 0.0)}),
        "ferro.model.pinned",
    );
    expect_code(
        &mut s,
        "set_foundation",
        json!({"foundation": pad, "location": p(500.0, 0.0, 0.0)}),
        "ferro.model.pinned",
    );
    expect_ok(
        &mut s,
        "set_foundation",
        json!({"foundation": pad, "offset": -50}),
    );
}

#[test]
fn foundation_undo_restores_the_document() {
    let mut s = session();
    let before = snapshot(&s);
    run(
        &mut s,
        "create_foundation",
        json!({"kind": "slab", "outline": rect(0.0, 0.0, 4000.0, 3000.0)}),
    );
    let after = snapshot(&s);
    s.undo().expect("undo");
    assert_eq!(snapshot(&s), before);
    s.redo().expect("redo");
    assert_eq!(snapshot(&s), after);
}
