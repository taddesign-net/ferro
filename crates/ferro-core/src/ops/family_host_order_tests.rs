//! Family instances face-hosted on other family instances follow their host
//! in the same regeneration, whatever the document order (M7-7.12.40).

use super::family_tests::{instance, load};
use super::scenario_common_tests::*;
use super::*;
use crate::math::{tol, Point3, Vec3};
use crate::model::family::codes;
use crate::model::{family_instance, generate, ElementBody, ElementId};
use serde_json::{json, Value};

/// A level-based table: 1200 × 800, top at `Height` (750 or 1050).
fn table_family() -> Value {
    json!({
        "family": {
            "uid": "01934d2c-0000-7000-8000-0000000000b1",
            "name": "Order Table", "category": "furniture", "version": 1,
            "parameters": [
                {"name": "Height", "key": "ferro.family.height", "scope": "type",
                 "data_type": {"quantity": "length"}, "default": 750}
            ],
            "reference_planes": [
                {"name": "left", "normal": "x", "from": "center_lr", "value": "-600"},
                {"name": "right", "normal": "x", "from": "center_lr", "value": "600"},
                {"name": "top", "normal": "z", "from": "ref_level", "value": "Height"}
            ],
            "forms": [{"name": "block", "kind": "extrusion", "normal": "y",
                       "profile": [["left", "ref_level"], ["right", "ref_level"], ["right", "top"], ["left", "top"]],
                       "start": -400, "end": 400}]
        },
        "types": [
            {"name": "750", "values": {"Height": 750}},
            {"name": "1050", "values": {"Height": 1050}}
        ]
    })
}

/// A face-hosted block: 400 × 300, `Height` 300 or 500.
fn block_family() -> Value {
    json!({
        "family": {
            "uid": "01934d2c-0000-7000-8000-0000000000b2",
            "name": "Order Block", "category": "furniture", "version": 1, "host": "face",
            "parameters": [
                {"name": "Height", "key": "ferro.family.height", "scope": "type",
                 "data_type": {"quantity": "length"}, "default": 300}
            ],
            "reference_planes": [
                {"name": "left", "normal": "x", "from": "center_lr", "value": "-200"},
                {"name": "right", "normal": "x", "from": "center_lr", "value": "200"},
                {"name": "top", "normal": "z", "from": "ref_level", "value": "Height"}
            ],
            "forms": [{"name": "block", "kind": "extrusion", "normal": "y",
                       "profile": [["left", "ref_level"], ["right", "ref_level"], ["right", "top"], ["left", "top"]],
                       "start": -150, "end": 150}]
        },
        "types": [
            {"name": "300", "values": {"Height": 300}},
            {"name": "500", "values": {"Height": 500}}
        ]
    })
}

struct Setup {
    s: Session,
    level: ElementId,
    table: Vec<ElementId>,
    block: Vec<ElementId>,
}

fn setup() -> Setup {
    let mut s = kernel_session();
    let level = id(&run(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let (_, table) = load(&mut s, table_family());
    let (_, block) = load(&mut s, block_family());
    Setup {
        s,
        level,
        table,
        block,
    }
}

fn top_of(s: &Session, e: ElementId) -> crate::topo::FaceId {
    face_towards(&geometry(s, e), Vec3::Z)
}

fn top_z(s: &Session, e: ElementId) -> f64 {
    geometry(s, e)
        .bounding_box()
        .map(|b| b.max.z)
        .unwrap_or(f64::NAN)
}

/// `hosted` sits on `host`'s top, at `local` in `host`'s family frame.
fn assert_on(s: &Session, hosted: ElementId, host: ElementId, local: Point3, what: &str) {
    let (h, i) = (instance(s, host), instance(s, hosted));
    let got = h.to_family_point(i.point);
    assert!(
        got.is_almost_equal(local),
        "{what}: {hosted} at {got:?} in {host}'s frame, want {local:?}"
    );
    assert!(
        tol::eq_len(i.point.z, top_z(s, host)),
        "{what}: {hosted} at z {} on a top at {}",
        i.point.z,
        top_z(s, host)
    );
    assert!(
        tol::eq_len(
            geometry(s, hosted)
                .bounding_box()
                .map(|b| b.min.z)
                .unwrap_or(f64::NAN),
            i.point.z
        ),
        "{what}: the body is placed with the point"
    );
}

#[test]
fn an_instance_on_another_instance_follows_its_move_rotate_and_type() {
    for far in [0.0, 5_000_000.0] {
        for deg in [0.0_f64, 30.0, 45.0] {
            let Setup {
                mut s,
                level,
                table,
                block,
            } = setup();
            let what = format!("{deg}° at {far} mm");
            let r = deg.to_radians();
            let o = Point3::new(far + 1000.0, far - 2000.0, 0.0);
            let t = id(&run(
                &mut s,
                "place_family_instance",
                json!({"type": table[0], "point": p(o.x, o.y, 0.0), "level": level, "rotation": r}),
            ));
            let (lx, ly) = (200.0, 100.0);
            let at = o + Vec3::new(
                lx * r.cos() - ly * r.sin(),
                lx * r.sin() + ly * r.cos(),
                750.0,
            );
            let tt = top_of(&s, t);
            let b = id(&run(
                &mut s,
                "place_family_instance",
                json!({"type": block[0], "point": p(at.x, at.y, at.z),
                       "host": {"element": t, "face": tt}}),
            ));
            assert_on(
                &s,
                b,
                t,
                Point3::new(lx, ly, 750.0),
                &format!("placed, {what}"),
            );
            run(
                &mut s,
                "move_elements",
                json!({"elements": [t], "vector": {"x": 300, "y": -200, "z": 300}}),
            );
            assert!(tol::eq_len(top_z(&s, t), 1050.0), "{what}: table moved up");
            assert_on(
                &s,
                b,
                t,
                Point3::new(lx, ly, 750.0),
                &format!("moved, {what}"),
            );
            let c = instance(&s, t).point;
            run(
                &mut s,
                "rotate_elements",
                json!({"elements": [t], "center": p(c.x, c.y, c.z), "angle": std::f64::consts::FRAC_PI_6}),
            );
            assert_on(
                &s,
                b,
                t,
                Point3::new(lx, ly, 750.0),
                &format!("rotated, {what}"),
            );
            run(
                &mut s,
                "set_family_type",
                json!({"type": table[0], "values": {"Height": 1050}}),
            );
            assert_on(
                &s,
                b,
                t,
                Point3::new(lx, ly, 1050.0),
                &format!("type edited, {what}"),
            );
        }
    }
}

/// Box on a shelf on a table, ids in the reverse order: box < shelf < table.
fn reversed_chain(su: &mut Setup) -> (ElementId, ElementId, ElementId) {
    let s = &mut su.s;
    let stand = boxed(s, [0.0, 0.0, 0.0], 3000.0, 3000.0, 100.0);
    let top = top_of(s, stand);
    let bx = id(&run(
        s,
        "place_family_instance",
        json!({"type": su.block[0], "point": p(1000.0, 1000.0, 100.0), "host": {"element": stand, "face": top}}),
    ));
    let shelf = id(&run(
        s,
        "place_family_instance",
        json!({"type": su.block[0], "point": p(1000.0, 1000.0, 100.0), "host": {"element": stand, "face": top}}),
    ));
    let table = id(&run(
        s,
        "place_family_instance",
        json!({"type": su.table[0], "point": p(1000.0, 1000.0, 0.0), "level": su.level}),
    ));
    assert!(bx < shelf && shelf < table, "document order reversed");
    let top = top_of(s, table);
    run(
        s,
        "set_family_instance",
        json!({"element": shelf, "host": {"element": table, "face": top}}),
    );
    let top = top_of(s, shelf);
    run(
        s,
        "set_family_instance",
        json!({"element": bx, "host": {"element": shelf, "face": top}}),
    );
    (bx, shelf, table)
}

#[test]
fn a_chain_of_three_regenerates_hosts_first_in_reversed_document_order() {
    let mut su = setup();
    let (bx, shelf, table) = reversed_chain(&mut su);
    let s = &mut su.s;
    assert!(tol::eq_len(instance(s, shelf).point.z, 750.0));
    assert!(tol::eq_len(instance(s, bx).point.z, 1050.0));
    run(
        s,
        "move_elements",
        json!({"elements": [table], "vector": {"x": 500, "y": 0, "z": 300}}),
    );
    assert_on(
        s,
        shelf,
        table,
        Point3::new(0.0, 0.0, 750.0),
        "shelf after the move",
    );
    assert_on(
        s,
        bx,
        shelf,
        Point3::new(0.0, 0.0, 300.0),
        "box after the move",
    );
    assert!(tol::eq_len(instance(s, bx).point.z, 1350.0));
    assert!(tol::eq_len(instance(s, bx).point.x, 1500.0));
    let table_type = su.table[0];
    run(
        s,
        "set_family_type",
        json!({"type": table_type, "values": {"Height": 1050}}),
    );
    assert!(tol::eq_len(instance(s, bx).point.z, 1650.0), "table type");
    run(
        s,
        "set_family_type",
        json!({"type": su.block[0], "values": {"Height": 500}}),
    );
    assert!(tol::eq_len(instance(s, bx).point.z, 1850.0), "shelf type");
    assert!(tol::eq_len(instance(s, shelf).point.z, 1350.0));
}

#[test]
fn a_hosting_cycle_is_refused_and_regeneration_still_ends() {
    let mut su = setup();
    let (bx, shelf, _) = reversed_chain(&mut su);
    let s = &mut su.s;
    let before = snapshot(s);
    let top_bx = top_of(s, bx);
    for (e, host, face) in [(shelf, bx, top_bx), (bx, bx, top_bx)] {
        let f = try_run(
            s,
            "set_family_instance",
            json!({"element": e, "host": {"element": host, "face": face}}),
        )
        .unwrap_err();
        assert_eq!(f[0].code, codes::WRONG_HOST, "{e} on {host}");
    }
    assert_eq!(snapshot(s), before, "rolled back");

    // A cycle read from elsewhere (a file): a warning, no hang.
    let mut doc = s.doc().clone();
    let mut e = doc.get(shelf).cloned().unwrap();
    if let ElementBody::FamilyInstance(i) = &mut e.body {
        if let Some(h) = &mut i.host {
            h.element = bx;
            h.face = Some(top_bx);
        }
    }
    doc.put(e);
    let r = generate::regenerate(&doc);
    let cyc: Vec<ElementId> = r
        .issues
        .iter()
        .filter(|i| i.code == codes::WRONG_HOST)
        .map(|i| i.element)
        .collect();
    assert_eq!(
        cyc,
        vec![shelf, bx],
        "both cycle members warn, host chain order"
    );
    assert!(r.issues.iter().all(|i| !i.is_error));
    let again = generate::regenerate(&doc);
    assert_eq!(again.locations, r.locations, "deterministic");
}

#[test]
fn host_order_puts_hosts_first_keeps_free_instances_in_order_and_flags_cycles() {
    let mut su = setup();
    let (bx, shelf, table) = reversed_chain(&mut su);
    let doc = su.s.doc();
    let els: Vec<&crate::model::Element> = [bx, shelf, table]
        .iter()
        .filter_map(|&e| doc.get(e))
        .collect();
    let (order, cyc) = family_instance::host_order(&els);
    assert_eq!(order, vec![2, 1, 0]);
    assert_eq!(cyc, vec![false; 3]);
    // Degenerate: nothing, and one instance hosted by itself.
    assert_eq!(family_instance::host_order(&[]), (vec![], vec![]));
    let mut me = doc.get(bx).cloned().unwrap();
    if let ElementBody::FamilyInstance(i) = &mut me.body {
        if let Some(h) = &mut i.host {
            h.element = bx;
        }
    }
    assert_eq!(family_instance::host_order(&[&me]), (vec![0], vec![true]));
    assert!(family_instance::would_host_cycle(doc, bx, bx));
    assert!(family_instance::would_host_cycle(doc, table, bx));
    assert!(!family_instance::would_host_cycle(doc, bx, table));
}

#[test]
fn a_deleted_host_instance_orphans_its_instance_and_the_chain_above_stays() {
    let mut su = setup();
    let (bx, shelf, table) = reversed_chain(&mut su);
    let s = &mut su.s;
    let o = run(s, "delete_elements", json!({"elements": [table]}));
    assert!(o.warnings.iter().any(|w| w.code == codes::HOST_LOST));
    let i = instance(s, shelf);
    assert!(i.host.is_none());
    assert!(tol::eq_len(i.point.z, 750.0), "orphaned in place");
    assert_on(
        s,
        bx,
        shelf,
        Point3::new(0.0, 0.0, 300.0),
        "box stays on the shelf",
    );
    // Tolerance edge: the box follows its now-free shelf by a few tolerances.
    let dz = tol::VERTEX_TOL * 3.0;
    run(
        s,
        "move_elements",
        json!({"elements": [shelf], "vector": {"x": 0, "y": 0, "z": dz}}),
    );
    let z = instance(s, bx).point.z;
    assert!(
        !tol::eq_len(z, 1050.0) && tol::eq_len(z, 1050.0 + dz),
        "z {z}"
    );
}
