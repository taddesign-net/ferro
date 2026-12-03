use crate::{document_from_json, document_to_json, load_fro, save_fro};
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::math::{Point3, Vec3};
use ferro_core::model::family::{self, keys};
use ferro_core::model::generate::regenerate;
use ferro_core::model::{Combination, Document, Element, ElementId};
use ferro_core::ops::design_option_commands::resolve;
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds, Session};
use ferro_core::topo::Body;
use serde_json::{json, Value};

/// Format 9 model: four 6 m walls (0°, 30°, 45° and one 5 km from the
/// origin), each with a 900 × 2100 door at 1.5 m and a 1200 × 1500 window
/// (sill 900) at 4 m; an 812.345 × 2050 door; a phase, a pin and a
/// workset on some of them; option *Entry / Option 1* (primary) adds a
/// 600 × 600 window and edits a door (position 2500, width 1000) and a
/// window (sill 0).
const V9: &str = include_str!("../tests/fixtures/openings.v9.fro.json");

const DOOR0: &str = "00000000-0001-7007-8000-000000000000";
const WINDOW0: &str = "00000000-0001-7008-8000-000000000000";
const PHASED_DOOR: &str = "00000000-0001-7009-8000-000000000000";
const PINNED_WINDOW: &str = "00000000-0001-700a-8000-000000000000";
const ODD_DOOR: &str = "00000000-0001-700f-8000-000000000000";

fn raw() -> Value {
    serde_json::from_str(V9).expect("fixture parses")
}

fn by_uid<'a>(doc: &'a Document, uid: &str) -> &'a Element {
    doc.elements()
        .find(|e| e.uid.to_string() == uid)
        .unwrap_or_else(|| panic!("{uid} kept"))
}

fn raw_element<'a>(root: &'a Value, uid: &str) -> &'a Value {
    root["elements"]
        .as_array()
        .and_then(|a| a.iter().find(|e| e["uid"] == uid))
        .expect("raw element")
}

fn type_name(doc: &Document, e: &Element) -> String {
    e.type_id
        .and_then(|t| doc.get(t))
        .map(|t| t.label())
        .unwrap_or_default()
}

fn family_name(doc: &Document, e: &Element) -> String {
    ferro_core::model::family_type::definition_of(doc, e)
        .map(|d| d.name.clone())
        .unwrap_or_default()
}

/// Every vertex of `a` has one of `b` within `VERTEX_TOL` and the other
/// way round.
fn same_body(a: &Body, b: &Body) -> bool {
    let near = |p: Point3, q: &Body| q.vertices().any(|(_, v)| v.distance_to(p) <= VERTEX_TOL);
    a.vertex_count() == b.vertex_count()
        && a.vertices().all(|(_, p)| near(p, b))
        && b.vertices().all(|(_, p)| near(p, a))
        && (a.volume() - b.volume()).abs() <= VERTEX_TOL * a.volume().abs().max(1.0).sqrt()
}

fn with_elements(elements: Vec<Value>) -> String {
    let mut root = raw();
    root["elements"] = Value::Array(elements);
    root.to_string()
}

#[test]
fn migrate_v9_openings_become_basic_door_and_window_instances() {
    let doc = document_from_json(V9).expect("format 9 opens");
    assert!(!document_to_json(&doc).unwrap().contains("\"opening_kind\""));
    let instances: Vec<&Element> = doc
        .elements()
        .filter(|e| e.as_family_instance().is_some())
        .collect();
    assert_eq!(instances.len(), 9);
    let door = family::basic_door().unwrap().family;
    let window = family::basic_window().unwrap().family;
    let families: Vec<_> = doc
        .elements()
        .filter_map(|e| e.as_family())
        .map(|f| f.family.uid)
        .collect();
    assert_eq!(families, vec![door.uid, window.uid]);
    let mut types: Vec<String> = doc
        .elements()
        .filter(|e| e.as_family_type().is_some())
        .map(|t| format!("{}: {}", family_name(&doc, t), t.label()))
        .collect();
    types.sort();
    assert_eq!(
        types,
        [
            "Basic Door: 1000 × 2100",
            "Basic Door: 812.3 × 2050",
            "Basic Door: 900 × 2100",
            "Basic Window: 1200 × 1500",
            "Basic Window: 600 × 600",
        ]
    );
    let root = raw();
    for e in &instances {
        let was = raw_element(&root, &e.uid.to_string());
        let kind = was["body"]["opening_kind"].as_str().unwrap();
        let want = if kind == "door" { &door } else { &window };
        assert_eq!(family_name(&doc, e), want.name);
        assert_eq!(e.category, want.category);
        assert_eq!(
            e.host_id.map(|h| doc.get(h).unwrap().uid.to_string()),
            was["host_id"].as_str().map(str::to_string)
        );
        let fi = e.as_family_instance().unwrap();
        assert_eq!(fi.host.as_ref().map(|h| h.element), e.host_id);
        assert!(fi.geometry.face_count() > 0, "body derived on load");
        let sill = was["body"]["sill"].as_f64().unwrap();
        let offset = e
            .params
            .get(keys::OFFSET)
            .and_then(|p| p.as_quantity())
            .map(|(_, v)| v);
        let want = (kind == "window" || sill != 0.0).then_some(sill);
        assert_eq!(offset, want, "{}", e.label());
    }
    // Uid, level, phase, workset, pin and name are kept.
    let phased = by_uid(&doc, PHASED_DOOR);
    assert_eq!(
        phased
            .phase_created
            .and_then(|p| doc.get(p))
            .map(|p| p.label()),
        Some("New Construction".to_string())
    );
    assert!(by_uid(&doc, PINNED_WINDOW).pinned);
    let odd = by_uid(&doc, ODD_DOOR);
    assert_eq!(odd.name.as_deref(), Some("Odd door"));
    assert_eq!(type_name(&doc, odd), "812.3 × 2050");
    assert!(odd.level_id.is_some());
    assert!(instances.iter().all(|e| e.workset.is_some()));
    assert_eq!(
        odd.workset.and_then(|w| doc.get(w)).map(|w| w.label()),
        Some("Doors".to_string())
    );
    assert!(doc
        .elements()
        .filter(|e| e.as_family().is_some() || e.as_family_type().is_some())
        .all(|e| e.workset.is_none()));
}

#[test]
fn migrate_keeps_wall_bodies_within_vertex_tol_at_0_30_45_degrees_and_5_km() {
    let root = raw();
    let doc = document_from_json(V9).unwrap();
    let r = regenerate(&doc);
    assert!(
        r.issues.iter().all(|i| !i.is_error),
        "{:?}",
        r.issues.iter().map(|i| i.code).collect::<Vec<_>>()
    );
    let walls: Vec<&Element> = doc.elements().filter(|e| e.as_wall().is_some()).collect();
    assert_eq!(walls.len(), 4);
    for w in walls {
        let old: Body = serde_json::from_value(
            raw_element(&root, &w.uid.to_string())["body"]["geometry"].clone(),
        )
        .unwrap();
        let new = r
            .updates
            .iter()
            .find(|(id, _)| *id == w.id)
            .map(|(_, b)| b.clone())
            .unwrap_or_else(|| w.geometry().unwrap().clone());
        assert!(same_body(&old, &new), "{}", w.label());
    }
    // Nothing else is stale after the load.
    let fresh: Vec<_> = r
        .updates
        .iter()
        .filter(|(id, _)| doc.get(*id).unwrap().as_family_instance().is_some())
        .collect();
    assert!(fresh.is_empty(), "instance bodies were derived on load");
    assert!(
        r.locations.is_empty(),
        "instance placements were derived on load"
    );
}

#[test]
fn migrate_writes_what_place_family_instance_writes() {
    let doc = document_from_json(V9).unwrap();
    let ids: Vec<ElementId> = doc
        .elements()
        .filter(|e| e.as_family_instance().is_some())
        .map(|e| e.id)
        .collect();
    for id in ids {
        let e = doc.get(id).unwrap();
        // The migrated instance makes way for the placed one (same place).
        let mut s = Session::new(doc.clone(), Box::new(SequentialIds::new(90_000)));
        for (tool, args) in [
            ("set_pinned", json!({"elements": [id], "pinned": false})),
            ("delete_elements", json!({"elements": [id]})),
        ] {
            s.execute(
                AnyCommand::from_tool(tool, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{tool}: {f:?}"));
        }
        let fi = e.as_family_instance().unwrap();
        let wall = e.host_id.unwrap();
        let offset = e.params.get(keys::OFFSET).and_then(|p| p.as_quantity());
        let mut args = json!({"type": e.type_id, "point": fi.point, "host": {"element": wall}});
        if let Some((_, o)) = offset {
            args["offset"] = json!(o);
        }
        let out = s
            .execute(
                AnyCommand::from_tool("place_family_instance", &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap_or_else(|f| panic!("{}: {f:?}", e.label()));
        let placed: ElementId = serde_json::from_value(out.output["element"].clone()).unwrap();
        let p = s.doc().get(placed).unwrap();
        let pi = p.as_family_instance().unwrap();
        assert_eq!(p.category, e.category);
        assert_eq!(p.type_id, e.type_id);
        assert_eq!(p.level_id, e.level_id);
        assert_eq!(p.params, e.params, "{}", e.label());
        let (h0, h1) = (fi.host.as_ref().unwrap(), pi.host.as_ref().unwrap());
        assert_eq!(h0.element, h1.element);
        assert!((h0.position - h1.position).length() <= VERTEX_TOL);
        assert!(pi.point.distance_to(fi.point) <= VERTEX_TOL);
        assert!((pi.rotation.rad() - fi.rotation.rad()).abs() <= 1e-9);
        assert!(same_body(&pi.geometry, &fi.geometry), "{}", e.label());
    }
}

#[test]
fn migrate_places_instances_on_their_wall_at_the_saved_position() {
    let root = raw();
    let doc = document_from_json(V9).unwrap();
    for e in doc.elements().filter(|e| e.as_family_instance().is_some()) {
        let was = raw_element(&root, &e.uid.to_string());
        let wall = doc.get(e.host_id.unwrap()).unwrap();
        let curve = &wall.as_wall().unwrap().curve;
        let (a, b) = (curve.start(), curve.end());
        let dir = (b - a) * (1.0 / (b - a).length());
        let fi = e.as_family_instance().unwrap();
        let along = (fi.point - a).dot(dir);
        assert!(
            (along - was["body"]["position"].as_f64().unwrap()).abs() <= VERTEX_TOL,
            "{}: {along}",
            e.label()
        );
        let off_line = (fi.point - a) - dir * along;
        assert!(Vec3::new(off_line.x, off_line.y, 0.0).length() <= VERTEX_TOL);
    }
}

#[test]
fn migrate_design_option_layer_follows_the_instances() {
    let doc = document_from_json(V9).unwrap();
    let opt = doc
        .elements()
        .find_map(|e| e.as_design_option())
        .expect("option");
    assert!(opt
        .changes
        .iter()
        .all(|c| !c.path().contains("/body/width") && !c.path().contains("/body/sill")));
    let (_, rejected) =
        ferro_core::model::change::partition_applicable(&doc, &opt.changes).unwrap();
    assert!(rejected.is_empty(), "{rejected:?}");
    let primary = resolve(&doc, &Combination::primary(), None).expect("primary resolves");
    let d = by_uid(&primary, DOOR0);
    assert_eq!(type_name(&primary, d), "1000 × 2100");
    let x = d
        .as_family_instance()
        .unwrap()
        .host
        .as_ref()
        .unwrap()
        .position
        .x;
    assert!((x - 2500.0).abs() <= VERTEX_TOL);
    let w = by_uid(&primary, WINDOW0);
    assert_eq!(
        w.params
            .get(keys::OFFSET)
            .and_then(|p| p.as_quantity())
            .map(|(_, v)| v),
        Some(0.0),
        "sill 0 in the option stays 0, not the Basic Window default 900"
    );
    assert!(by_uid(&doc, WINDOW0).params.contains_key(keys::OFFSET));
    let added: Vec<_> = primary
        .elements()
        .filter(|e| e.as_family_instance().is_some() && doc.find_uid(e.uid).is_none())
        .collect();
    assert_eq!(added.len(), 1);
    assert_eq!(type_name(&primary, added[0]), "600 × 600");
    assert_eq!(family_name(&primary, added[0]), "Basic Window");
}

#[test]
fn migrate_saves_as_format_10_and_is_deterministic() {
    let doc = document_from_json(V9).unwrap();
    let text = document_to_json(&doc).unwrap();
    assert!(text.contains(&format!("\"format_version\": {}", crate::FORMAT_VERSION)));
    assert!(!text.contains("\"kind\": \"opening\""));
    assert_eq!(document_from_json(&text).unwrap(), doc, "reopens equal");
    let again = document_to_json(&document_from_json(V9).unwrap()).unwrap();
    assert_eq!(again, text, "the same file migrates the same way");
}

#[test]
fn migrate_v9_fro_file_opens_and_a_failed_one_is_left_untouched() {
    let dir = std::env::temp_dir().join(format!("ferro-migrate-openings-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let write_v9 = |path: &std::path::Path, elements: &[Value]| {
        save_fro(path, &Document::new("x"), &[]).unwrap();
        let conn = rusqlite::Connection::open(path).unwrap();
        conn.execute("DELETE FROM elements", []).unwrap();
        for (i, e) in elements.iter().enumerate() {
            conn.execute(
                "INSERT INTO elements (uid, ord, json) VALUES (?1, ?2, ?3)",
                rusqlite::params![e["uid"].as_str().unwrap(), i as i64, e.to_string()],
            )
            .unwrap();
        }
        conn.execute(
            "UPDATE meta SET value = ?1 WHERE key = 'project'",
            [raw()["project"].to_string()],
        )
        .unwrap();
        conn.execute(
            "UPDATE meta SET value = '9' WHERE key = 'format_version'",
            [],
        )
        .unwrap();
    };
    let elements = raw()["elements"].as_array().unwrap().clone();
    let good = dir.join("good.fro");
    write_v9(&good, &elements);
    let (loaded, _) = load_fro(&good).expect("format 9 .fro opens");
    assert_eq!(loaded, document_from_json(V9).unwrap());

    let mut bad = elements.clone();
    let i = bad.iter().position(|e| e["uid"] == DOOR0).unwrap();
    bad[i]["body"]["opening_kind"] = json!("skylight");
    let path = dir.join("bad.fro");
    write_v9(&path, &bad);
    let err = load_fro(&path).unwrap_err();
    assert_eq!(err.code, "ferro.io.schema");
    assert!(err.message.contains("skylight"), "{}", err.message);
    let conn = rusqlite::Connection::open(&path).unwrap();
    let version: String = conn
        .query_row(
            "SELECT value FROM meta WHERE key = 'format_version'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let openings: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM elements WHERE json LIKE '%\"kind\":\"opening\"%'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    // Nine openings and the option layer that adds one.
    assert_eq!(
        (version.as_str(), openings),
        ("9", 10),
        "file data not touched"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn migrate_refuses_broken_openings_without_panicking() {
    let elements = raw()["elements"].as_array().unwrap().clone();
    let i = elements.iter().position(|e| e["uid"] == DOOR0).unwrap();
    for (what, edit) in [
        ("unknown opening kind", json!({"opening_kind": "hatch"})),
        ("unknown opening kind", json!({"opening_kind": null})),
        ("`width` is not a length", json!({"width": "wide"})),
        ("`position` is not a length", json!({"position": null})),
    ] {
        let mut e = elements.clone();
        for (k, v) in edit.as_object().unwrap() {
            e[i]["body"][k] = v.clone();
        }
        let err = document_from_json(&with_elements(e)).unwrap_err();
        assert_eq!(err.code, "ferro.io.schema", "{what}");
        assert!(err.message.contains(what), "{}", err.message);
    }
    let mut e = elements.clone();
    e[i]["host_id"] = Value::Null;
    let err = document_from_json(&with_elements(e)).unwrap_err();
    assert!(err.message.contains("no host wall"), "{}", err.message);
}

#[test]
fn migrate_without_openings_adds_no_family() {
    let elements: Vec<Value> = raw()["elements"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["body"]["kind"] != "opening" && e["body"]["kind"] != "design_option")
        .cloned()
        .collect();
    let n = elements.len();
    let doc = document_from_json(&with_elements(elements)).unwrap();
    assert_eq!(doc.len(), n);
    assert!(!doc.elements().any(|e| e.as_family().is_some()));
}

#[test]
fn migrate_reuses_a_loaded_basic_door_and_its_matching_type() {
    // Load Basic Door with its catalog type 900 × 2100 changed to 950 wide,
    // then put the openings back as format 9.
    let base = document_from_json(V9).unwrap();
    let mut s = Session::new(
        Document::new("loaded"),
        Box::new(SequentialIds::new(500_000)),
    );
    let mut pkg = family::basic_door().unwrap();
    pkg.types[0]
        .values
        .insert("Width".into(), family::FamilyValue::Number(950.0));
    pkg.types.push(family::CatalogType {
        name: "Wide".into(),
        values: [
            ("Width".to_string(), family::FamilyValue::Number(1200.0)),
            ("Height".to_string(), family::FamilyValue::Number(2050.0)),
        ]
        .into(),
    });
    s.execute(
        AnyCommand::from_tool("load_family", &json!({"family": pkg})).unwrap(),
        &ExecContext::user(),
    )
    .unwrap();
    let loaded: Vec<Value> = serde_json::from_str::<Value>(&document_to_json(s.doc()).unwrap())
        .unwrap()["elements"]
        .as_array()
        .unwrap()
        .clone();
    let family_uid = loaded[0]["uid"].as_str().unwrap().to_string();
    let wide_uid = loaded
        .iter()
        .find(|e| e["name"] == "Wide")
        .and_then(|e| e["uid"].as_str())
        .expect("the Wide type")
        .to_string();
    let mut elements = loaded;
    let mut openings = raw()["elements"].as_array().unwrap().clone();
    let odd = openings.iter().position(|e| e["uid"] == ODD_DOOR).unwrap();
    openings[odd]["body"]["width"] = json!(1200.004);
    elements.extend(openings);
    let doc = document_from_json(&with_elements(elements)).unwrap();
    assert_eq!(
        doc.elements().filter(|e| e.as_family().is_some()).count(),
        2,
        "the loaded Basic Door and the new Basic Window"
    );
    let odd = by_uid(&doc, ODD_DOOR);
    assert_eq!(
        odd.type_id.map(|t| doc.get(t).unwrap().uid.to_string()),
        Some(wide_uid),
        "1200.004 is within VERTEX_TOL of 1200"
    );
    let d = by_uid(&doc, DOOR0);
    assert_eq!(
        type_name(&doc, d),
        "900 × 2100 (2)",
        "the name is taken by 950"
    );
    let fam = ferro_core::model::family_type::family_of(&doc, d).unwrap();
    assert_eq!(doc.get(fam).unwrap().uid.to_string(), family_uid);
    assert!(base.len() < doc.len());
}

#[test]
fn migrate_window_with_sill_0_keeps_sill_0_not_the_family_default() {
    let mut elements = raw()["elements"].as_array().unwrap().clone();
    let i = elements.iter().position(|e| e["uid"] == WINDOW0).unwrap();
    elements[i]["body"]["sill"] = json!(0.0);
    let doc = document_from_json(&with_elements(elements)).unwrap();
    let w = by_uid(&doc, WINDOW0);
    let offset = w.params.get(keys::OFFSET).and_then(|p| p.as_quantity());
    assert_eq!(offset.map(|(_, v)| v), Some(0.0));
    let fi = w.as_family_instance().unwrap();
    assert!(
        fi.point.z.abs() <= VERTEX_TOL,
        "on the wall base: {}",
        fi.point.z
    );
    let bottom = fi.geometry.bounding_box().unwrap().min.z;
    assert!(bottom < 900.0 - VERTEX_TOL, "not lifted to 900: {bottom}");
    // A door with sill 0 still has no offset value (its default is 0).
    assert!(!by_uid(&doc, DOOR0).params.contains_key(keys::OFFSET));
    let r = regenerate(&doc);
    assert!(r.locations.is_empty() && r.issues.iter().all(|i| !i.is_error));
}
