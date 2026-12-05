//! `set_element_type` on a family instance (M7-7.12.41, ADR 0013 §7): a
//! type of the same family, or of another family of the instance's category
//! that fits its host; instance values kept by uid then key, or dropped.

use super::family_tests::{door, fixture, instance, load};
use super::scenario_common_tests::*;
use super::*;
use crate::math::{tol, Point3, Vec3};
use crate::model::family::{self, codes};
use crate::model::{ElementId, ParamValue};
use serde_json::{json, Value};

const FINISH_UID: &str = "01934d2c-0000-7000-8000-0000000000d1";
const LEGS_UID: &str = "01934d2c-0000-7000-8000-0000000000d2";

/// A furniture family on `host`: a `Width` × 800 × `Height` block, types
/// `(name, width, height)`, plus extra parameters.
fn furniture(
    uid: &str,
    name: &str,
    host: &str,
    types: &[(&str, f64, f64)],
    extra: &[Value],
) -> Value {
    let mut params = vec![
        json!({"name": "Width", "key": "ferro.family.width", "scope": "type",
               "data_type": {"quantity": "length"}, "default": 1200}),
        json!({"name": "Height", "key": "ferro.family.height", "scope": "type",
               "data_type": {"quantity": "length"}, "default": 750}),
    ];
    params.extend(extra.iter().cloned());
    let types: Vec<Value> = types
        .iter()
        .map(|(n, w, h)| json!({"name": n, "values": {"Width": w, "Height": h}}))
        .collect();
    json!({
        "family": {
            "uid": uid, "name": name, "category": "furniture", "version": 1, "host": host,
            "parameters": params,
            "reference_planes": [
                {"name": "left", "normal": "x", "from": "center_lr", "value": "-Width / 2"},
                {"name": "right", "normal": "x", "from": "center_lr", "value": "Width / 2"},
                {"name": "top", "normal": "z", "from": "ref_level", "value": "Height"}
            ],
            "forms": [{"name": "block", "kind": "extrusion", "normal": "y",
                       "profile": [["left", "ref_level"], ["right", "ref_level"], ["right", "top"], ["left", "top"]],
                       "start": -400, "end": 400}]
        },
        "types": types
    })
}

/// Swap Table: level-based, 1200 / 1600 × 750 / 1050, instance `Finish`
/// (uid), `Legs` (uid) and `Note` (no uid).
fn table() -> Value {
    furniture(
        "01934d2c-0000-7000-8000-0000000000c1",
        "Swap Table",
        "level",
        &[
            ("1200", 1200.0, 750.0),
            ("1600", 1600.0, 750.0),
            ("1600 high", 1600.0, 1050.0),
            ("1200 high", 1200.0, 1050.0),
        ],
        &[
            json!({"name": "Finish", "key": "family.finish", "uid": FINISH_UID, "scope": "instance",
                   "data_type": "text", "default": "oak"}),
            json!({"name": "Legs", "key": "family.legs", "uid": LEGS_UID, "scope": "instance",
                   "data_type": "integer", "default": 4}),
            json!({"name": "Note", "key": "family.note", "scope": "instance",
                   "data_type": "text", "default": ""}),
        ],
    )
}

/// Swap Desk: level-based, 1400 × 760; `Finish`'s uid under another key
/// (`Surface`), `Note` by key, no `Legs`.
fn desk() -> Value {
    furniture(
        "01934d2c-0000-7000-8000-0000000000c2",
        "Swap Desk",
        "level",
        &[("1400", 1400.0, 760.0)],
        &[
            json!({"name": "Surface", "key": "family.surface", "uid": FINISH_UID, "scope": "instance",
                   "data_type": "text", "default": "ash"}),
            json!({"name": "Note", "key": "family.note", "scope": "instance",
                   "data_type": "text", "default": ""}),
        ],
    )
}

/// Swap Block: face-hosted, 400 × 300.
fn block() -> Value {
    furniture(
        "01934d2c-0000-7000-8000-0000000000c3",
        "Swap Block",
        "face",
        &[("400", 400.0, 300.0), ("600", 600.0, 300.0)],
        &[],
    )
}

/// Swap Stool: work-plane-based, 400 × 450.
fn stool() -> Value {
    furniture(
        "01934d2c-0000-7000-8000-0000000000c4",
        "Swap Stool",
        "work_plane",
        &[("400", 400.0, 450.0)],
        &[],
    )
}

struct Setup {
    s: Session,
    level: ElementId,
    wall: ElementId,
    table: Vec<ElementId>,
    desk: Vec<ElementId>,
    block: Vec<ElementId>,
    stool: Vec<ElementId>,
}

fn setup() -> Setup {
    let (mut s, level, wall) = fixture();
    let (_, table) = load(&mut s, table());
    let (_, desk) = load(&mut s, desk());
    let (_, block) = load(&mut s, block());
    let (_, stool) = load(&mut s, stool());
    Setup {
        s,
        level,
        wall,
        table,
        desk,
        block,
        stool,
    }
}

fn swap(s: &mut Session, e: ElementId, t: ElementId) -> Outcome {
    run(
        s,
        "set_element_type",
        json!({"element": e, "element_type": t}),
    )
}

fn swap_err(s: &mut Session, e: ElementId, t: ElementId) -> String {
    let before = s.doc().clone();
    let f = try_run(
        s,
        "set_element_type",
        json!({"element": e, "element_type": t}),
    )
    .unwrap_err();
    assert_eq!(*s.doc(), before, "a refused swap changes nothing");
    f[0].code.clone()
}

/// The model X extent of an unrotated instance's body (mm).
fn width(s: &Session, e: ElementId) -> f64 {
    geometry(s, e)
        .bounding_box()
        .map_or(f64::NAN, |b| b.max.x - b.min.x)
}

fn text(s: &Session, e: ElementId, key: &str) -> Option<String> {
    match s.doc().get(e)?.params.get(key)? {
        ParamValue::Text(t) => Some(t.clone()),
        _ => None,
    }
}

#[test]
fn same_family_type_resizes_the_body_and_keeps_placement_and_uid() {
    for far in [0.0, 5_000_000.0] {
        for deg in [0.0_f64, 30.0] {
            let Setup {
                mut s,
                level,
                table,
                ..
            } = setup();
            let what = format!("{deg}° at {far} mm");
            let t = id(&run(
                &mut s,
                "place_family_instance",
                json!({"type": table[0], "point": p(far + 1000.0, far, 120.0), "level": level,
                       "rotation": deg.to_radians(), "flip_hand": true,
                       "values": {"Finish": "walnut"}}),
            ));
            let before = s.doc().get(t).cloned().unwrap();
            let vol = geometry(&s, t).volume();
            let o = swap(&mut s, t, table[2]);
            assert!(o.warnings.is_empty(), "{what}: {:?}", o.warnings);
            let e = s.doc().get(t).unwrap();
            assert_eq!(e.type_id, Some(table[2]), "{what}");
            assert_eq!(e.uid, before.uid, "{what}");
            let (i, i0) = (instance(&s, t), before.as_family_instance().unwrap());
            assert!(i.point.is_almost_equal(i0.point), "{what}: point kept");
            assert!(tol::eq_angle(i.rotation.rad(), i0.rotation.rad()), "{what}");
            assert!(i.flip_hand && !i.flip_facing, "{what}: flips kept");
            assert_eq!(text(&s, t, "family.finish").as_deref(), Some("walnut"));
            let f = 1600.0 / 1200.0 * 1050.0 / 750.0;
            assert!(
                (geometry(&s, t).volume() - vol * f).abs() < 1e-6 * vol * f,
                "{what}: volume follows Width × Height"
            );
            let top = geometry(&s, t).bounding_box().map_or(f64::NAN, |b| b.max.z);
            assert!(
                tol::eq_len(top, 120.0 + 1050.0),
                "{what}: offset kept, top at {top}"
            );
            // Degenerate: the type it already has changes nothing.
            let a = s.doc().clone();
            let o = swap(&mut s, t, table[2]);
            assert!(o.warnings.is_empty() && *s.doc() == a, "{what}");
        }
    }
}

#[test]
fn another_family_of_the_category_keeps_values_by_uid_then_key_and_drops_the_rest() {
    let Setup {
        mut s,
        level,
        table,
        desk,
        ..
    } = setup();
    let t = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": table[0], "point": p(0.0, 0.0, 0.0), "level": level,
               "values": {"Finish": "walnut", "Legs": 3, "Note": "by the window"}}),
    ));
    let o = swap(&mut s, t, desk[0]);
    let w: Vec<&Failure> = o
        .warnings
        .iter()
        .filter(|w| w.code == codes::PARAMETER_DROPPED)
        .collect();
    assert_eq!(w.len(), 1, "{:?}", o.warnings);
    assert!(w[0].message.contains("Legs") && !w[0].message.contains("Note"));
    assert_eq!(w[0].elements, vec![t]);
    let e = s.doc().get(t).unwrap();
    assert!(!e.params.contains_key("family.legs") && !e.params.contains_key("family.finish"));
    assert_eq!(
        text(&s, t, "family.surface").as_deref(),
        Some("walnut"),
        "by uid"
    );
    assert_eq!(
        text(&s, t, "family.note").as_deref(),
        Some("by the window"),
        "by key"
    );
    assert!(tol::eq_len(width(&s, t), 1400.0));
    // Back again: nothing to drop, `Surface` goes back to `Finish` by uid.
    let o = swap(&mut s, t, table[1]);
    assert!(o.warnings.is_empty(), "{:?}", o.warnings);
    assert_eq!(text(&s, t, "family.finish").as_deref(), Some("walnut"));
    assert!(tol::eq_len(width(&s, t), 1600.0));
}

#[test]
fn level_and_hostless_work_plane_families_swap_both_ways() {
    let Setup {
        mut s,
        level,
        table,
        stool,
        ..
    } = setup();
    let t = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": table[0], "point": p(500.0, 500.0, 200.0), "level": level}),
    ));
    swap(&mut s, t, stool[0]);
    let i = instance(&s, t);
    assert!(i.host.is_none() && i.up.is_none());
    assert!(tol::eq_len(i.point.z, 200.0), "offset kept");
    assert!(tol::eq_len(width(&s, t), 400.0));
    swap(&mut s, t, table[0]);
    assert!(tol::eq_len(width(&s, t), 1200.0));
}

#[test]
fn wrong_category_and_wrong_types_are_refused() {
    let Setup {
        mut s,
        level,
        wall,
        table,
        ..
    } = setup();
    let (_, door_t) = door(&mut s);
    let t = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": table[0], "point": p(0.0, 2000.0, 0.0), "level": level}),
    ));
    let d = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": door_t, "point": p(1500.0, 0.0, 0.0), "host": {"element": wall}}),
    ));
    let wall_type = s.doc().get(wall).and_then(|w| w.type_id).unwrap();
    assert_eq!(swap_err(&mut s, t, door_t), "ferro.model.wrong_type");
    assert_eq!(swap_err(&mut s, d, table[0]), "ferro.model.wrong_type");
    assert_eq!(swap_err(&mut s, t, wall_type), "ferro.model.wrong_type");
    assert_eq!(swap_err(&mut s, wall, table[0]), "ferro.model.wrong_type");
    assert_eq!(swap_err(&mut s, t, level), "ferro.model.wrong_type");
    let missing = ElementId(999_999);
    assert_eq!(swap_err(&mut s, t, missing), "ferro.model.not_found");
}

#[test]
fn a_host_kind_that_does_not_fit_is_refused() {
    let Setup {
        mut s,
        level,
        table,
        block,
        stool,
        ..
    } = setup();
    let t = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": table[0], "point": p(0.0, 2000.0, 0.0), "level": level}),
    ));
    // Level → face: placement needs a face host.
    assert_eq!(swap_err(&mut s, t, block[0]), codes::WRONG_HOST);
    let top = face_towards(&geometry(&s, t), Vec3::Z);
    let b = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": block[0], "point": p(0.0, 2000.0, 750.0), "host": {"element": t, "face": top}}),
    ));
    // Face → level: it would lose its host.
    assert_eq!(swap_err(&mut s, b, table[0]), codes::WRONG_HOST);
    // Face → work plane on the same face: placement accepts that host.
    swap(&mut s, b, stool[0]);
    let i = instance(&s, b);
    assert_eq!(
        i.host.as_ref().map(|h| (h.element, h.face)),
        Some((t, Some(top)))
    );
    assert!(tol::eq_len(i.point.z, 750.0));
    swap(&mut s, b, block[1]);
    assert!(tol::eq_len(width(&s, b), 600.0));
}

#[test]
fn a_door_type_swap_recuts_the_wall_opening() {
    use crate::model::family::{builtin, BUILTIN_DOORS_WINDOWS};
    let (mut s, _, wall) = fixture();
    let full = geometry(&s, wall).volume();
    let thickness = full / (6000.0 * 3000.0);
    let (_, basic) = load(
        &mut s,
        serde_json::to_value(family::basic_door().unwrap()).unwrap(),
    );
    let double = BUILTIN_DOORS_WINDOWS
        .iter()
        .find(|(_, n, _)| *n == "double_swing_door")
        .map(|(_, _, t)| builtin(t).unwrap())
        .unwrap();
    let (_, double) = load(&mut s, serde_json::to_value(&double).unwrap());
    let d = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": basic[1], "point": p(3000.0, 0.0, 0.0), "host": {"element": wall}}),
    ));
    let cut = |s: &Session| full - geometry(s, wall).volume();
    let lost = |w: f64, h: f64| w * h * thickness;
    assert!((cut(&s) - lost(700.0, 2200.0)).abs() < 1.0, "700 × 2200");
    swap(&mut s, d, basic[0]);
    assert!((cut(&s) - lost(900.0, 2100.0)).abs() < 1.0, "900 × 2100");
    swap(&mut s, d, double[2]);
    assert!((cut(&s) - lost(1600.0, 2400.0)).abs() < 1.0, "1600 × 2400");
    let e = s.doc().get(d).unwrap();
    assert_eq!(e.host_id, Some(wall));
    assert!(tol::eq_len(instance(&s, d).point.x, 3000.0));
    // Undo puts the narrower opening back.
    s.undo();
    assert!((cut(&s) - lost(900.0, 2100.0)).abs() < 1.0, "undo");
}

#[test]
fn a_face_hosted_child_stays_on_the_new_top() {
    let Setup {
        mut s,
        level,
        table,
        block,
        ..
    } = setup();
    let t = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": table[0], "point": p(1000.0, 1000.0, 0.0), "level": level,
               "rotation": 30_f64.to_radians()}),
    ));
    let top = face_towards(&geometry(&s, t), Vec3::Z);
    let b = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": block[0], "point": p(1100.0, 1050.0, 750.0), "host": {"element": t, "face": top}}),
    ));
    let local = instance(&s, t).to_family_point(instance(&s, b).point);
    swap(&mut s, t, table[3]);
    let (ti, bi) = (instance(&s, t), instance(&s, b));
    let got = ti.to_family_point(bi.point);
    assert!(
        got.is_almost_equal(Point3::new(local.x, local.y, 1050.0)),
        "child at {got:?}, was {local:?}"
    );
    let bottom = geometry(&s, b).bounding_box().map_or(f64::NAN, |x| x.min.z);
    assert!(
        tol::eq_len(bottom, 1050.0),
        "the child's body follows: {bottom}"
    );
}

#[test]
fn undo_and_redo_restore_exact_documents() {
    let Setup {
        mut s,
        level,
        table,
        desk,
        ..
    } = setup();
    let t = id(&run(
        &mut s,
        "place_family_instance",
        json!({"type": table[0], "point": p(0.0, 0.0, 0.0), "level": level,
               "values": {"Legs": 3}}),
    ));
    for ty in [table[1], desk[0]] {
        let a = s.doc().clone();
        swap(&mut s, t, ty);
        let b = s.doc().clone();
        s.undo();
        assert_eq!(*s.doc(), a, "undo");
        s.redo();
        assert_eq!(*s.doc(), b, "redo");
    }
    s.undo();
    assert!(s.doc().get(t).unwrap().params.contains_key("family.legs"));
}
