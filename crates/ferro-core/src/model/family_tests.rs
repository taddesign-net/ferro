//! Family definitions and regeneration (ADR 0013 §2, §3): every
//! `ferro.family.*` regeneration code, form kinds, tolerance edges,
//! determinism and the cache.

use super::*;
use serde_json::json;

fn table() -> FamilyDefinition {
    serde_json::from_value(json!({
        "uid": "01934d2c-0000-7000-8000-000000000001",
        "name": "Table", "category": "furniture", "host": "level", "version": 1,
        "parameters": [
            {"name": "Width", "key": "ferro.family.width", "scope": "type",
             "data_type": {"quantity": "length"}, "default": 1200, "min": 600, "max": 3000},
            {"name": "Depth", "key": "ferro.family.depth", "scope": "type",
             "data_type": {"quantity": "length"}, "default": 800},
            {"name": "Height", "key": "ferro.family.height", "scope": "type",
             "data_type": {"quantity": "length"}, "default": 750},
            {"name": "Top", "key": "family.top", "scope": "type",
             "data_type": {"quantity": "length"}, "formula": "Height - 40mm"},
            {"name": "Show top", "key": "family.show_top", "scope": "instance",
             "data_type": "bool", "default": true}
        ],
        "reference_planes": [
            {"name": "left", "normal": "x", "from": "center_lr", "value": "-Width / 2", "equal": "w"},
            {"name": "right", "normal": "x", "from": "center_lr", "value": "Width / 2", "equal": "w"},
            {"name": "front", "normal": "y", "from": "center_fb", "value": "-Depth / 2"},
            {"name": "back", "normal": "y", "from": "center_fb", "value": "Depth / 2"},
            {"name": "top", "normal": "z", "from": "ref_level", "value": "Height"},
            {"name": "under", "normal": "z", "from": "top", "value": -40}
        ],
        "forms": [
            {"name": "top", "kind": "extrusion", "normal": "z",
             "profile": [["left", "front"], ["right", "front"], ["right", "back"], ["left", "back"]],
             "start": "under", "end": "top", "visible": "Show top"},
            {"name": "leg", "kind": "extrusion", "normal": "z",
             "profile": [[-20, -20], [20, -20], [20, 20], [-20, 20]],
             "start": 0, "end": "Top", "detail": ["medium", "fine"]}
        ]
    }))
    .expect("table definition")
}

fn regen(def: &FamilyDefinition) -> Result<FamilyBody, FamilyError> {
    regenerate_family(def, &FamilyInputs::default(), DetailLevel::Fine, None)
}

fn with_type(key: &str, mm: f64) -> FamilyInputs {
    let mut i = FamilyInputs::default();
    i.type_values.insert(
        key.into(),
        ParamValue::Quantity {
            spec: QuantitySpec::Length,
            value: mm,
        },
    );
    i
}

#[test]
fn a_table_regenerates_from_defaults_and_flexes() {
    let def = table();
    let r = regen(&def).unwrap();
    let bb = r.body.bounding_box().unwrap();
    assert!(tol::eq_len(bb.min.x, -600.0) && tol::eq_len(bb.max.x, 600.0));
    assert!(tol::eq_len(bb.max.z, 750.0));
    // Two closed boxes; the leg touches the top (forms are not united
    // without a kernel).
    assert!(r.body.is_closed());
    assert_eq!(r.body.face_count(), 12, "two boxes");
    assert!(tol::eq_len(r.values["Top"].mm().unwrap(), 710.0));
    // Flex: a wider type moves the labelled planes; faces keep their ids.
    let wide = regenerate_family(
        &def,
        &with_type(keys::WIDTH, 2000.0),
        DetailLevel::Fine,
        None,
    )
    .unwrap();
    let wb = wide.body.bounding_box().unwrap();
    assert!(tol::eq_len(wb.max.x, 1000.0));
    let ids = |b: &Body| b.face_ids().collect::<Vec<_>>();
    assert_eq!(
        ids(&r.body),
        ids(&wide.body),
        "face ids are stable while flexing"
    );
    // Coarse detail skips the leg; a false visibility skips the top.
    let coarse =
        regenerate_family(&def, &FamilyInputs::default(), DetailLevel::Coarse, None).unwrap();
    assert_eq!(coarse.body.face_count(), 6);
    let mut hidden = FamilyInputs::default();
    hidden
        .instance_values
        .insert("family.show_top".into(), ParamValue::Bool(false));
    let h = regenerate_family(&def, &hidden, DetailLevel::Fine, None).unwrap();
    assert_eq!(h.body.face_count(), 6);
}

#[test]
fn instance_values_win_over_type_values_and_defaults() {
    let def = table();
    let mut i = with_type(keys::WIDTH, 2000.0);
    i.instance_values.insert(
        keys::WIDTH.into(),
        ParamValue::Quantity {
            spec: QuantitySpec::Length,
            value: 900.0,
        },
    );
    let v = evaluate_parameters(&def, &i).unwrap();
    assert!(tol::eq_len(v["Width"].mm().unwrap(), 900.0));
    let v = evaluate_parameters(&def, &with_type(keys::WIDTH, 2000.0)).unwrap();
    assert!(tol::eq_len(v["Width"].mm().unwrap(), 2000.0));
}

#[test]
fn every_regeneration_code_is_reported() {
    let code = |f: &dyn Fn(&mut FamilyDefinition)| {
        let mut d = table();
        f(&mut d);
        regen(&d).unwrap_err().code
    };
    assert_eq!(
        code(&|d| d.parameters[3].formula = Some("Height -".into())),
        codes::FORMULA_SYNTAX
    );
    assert_eq!(
        code(&|d| d.parameters[3].formula = Some("Height * Width".into())),
        codes::FORMULA_UNITS
    );
    assert_eq!(
        code(&|d| d.parameters[3].formula = Some("Height / (Width - Width)".into())),
        codes::FORMULA_INVALID
    );
    assert_eq!(
        code(&|d| {
            d.parameters[2].formula = Some("Top + 40mm".into());
        }),
        codes::PARAMETER_CYCLE
    );
    assert_eq!(
        code(&|d| {
            d.reference_planes[4].from = "under".into();
        }),
        codes::PLANE_CYCLE
    );
    assert_eq!(
        code(&|d| d.reference_planes[0].from = "nowhere".into()),
        codes::UNKNOWN_REFERENCE
    );
    assert_eq!(
        code(&|d| d.parameters[3].formula = Some("Height - Thickness".into())),
        codes::UNKNOWN_REFERENCE
    );
    assert_eq!(
        code(&|d| d.forms[1].profile.truncate(2)),
        codes::INVALID_PROFILE
    );
    assert_eq!(
        code(&|d| {
            // A bow-tie.
            d.forms[1].profile =
                serde_json::from_value(json!([[-20, -20], [20, 20], [20, -20], [-20, 20]]))
                    .unwrap();
        }),
        codes::INVALID_PROFILE
    );
    assert_eq!(
        code(&|d| d.forms[1].end = Some(Expr::Number(0.2))),
        codes::EMPTY_FORM
    );
    assert_eq!(
        code(&|d| d.parameters[0].default = Some(FamilyValue::Number(500.0))),
        codes::VALUE_OUT_OF_RANGE
    );
    assert_eq!(
        code(&|d| d.forms[0].name = "leg".into()),
        codes::INVALID_DEFINITION
    );
}

#[test]
fn tolerance_edges_of_ranges_and_extrusions() {
    let def = table();
    // min 600: 599.995 is within VERTEX_TOL, 599.98 is not.
    for (w, ok) in [
        (599.995, true),
        (599.99, true),
        (599.98, false),
        (3000.005, true),
    ] {
        let r = regenerate_family(&def, &with_type(keys::WIDTH, w), DetailLevel::Fine, None);
        assert_eq!(r.is_ok(), ok, "width {w}");
    }
    // An extrusion of exactly 0.5 mm is kept; just below fails.
    let mut d = table();
    d.forms[1].end = Some(Expr::Number(0.5));
    assert!(regen(&d).is_ok());
    d.forms[1].end = Some(Expr::Number(0.49));
    assert_eq!(regen(&d).unwrap_err().code, codes::EMPTY_FORM);
    // 5 km wide still builds, far from the origin.
    let mut d = table();
    d.parameters[0].max = None;
    let far = regenerate_family(
        &d,
        &with_type(keys::WIDTH, 5_000_000.0),
        DetailLevel::Fine,
        None,
    )
    .unwrap();
    assert!(tol::eq_len(
        far.body.bounding_box().unwrap().max.x,
        2_500_000.0
    ));
}

#[test]
fn same_inputs_give_identical_bodies_and_the_cache_changes_nothing() {
    let def = table();
    let a = regen(&def).unwrap();
    let b = regen(&def).unwrap();
    assert_eq!(a, b);
    let cache = FamilyCache::new();
    let c1 = cache
        .regenerate(&def, &FamilyInputs::default(), DetailLevel::Fine, None)
        .unwrap();
    let c2 = cache
        .regenerate(&def, &FamilyInputs::default(), DetailLevel::Fine, None)
        .unwrap();
    assert_eq!(cache.hits(), 1);
    assert_eq!(c1, a);
    assert_eq!(c2, a);
    let other = cache
        .regenerate(
            &def,
            &with_type(keys::WIDTH, 2000.0),
            DetailLevel::Fine,
            None,
        )
        .unwrap();
    assert_ne!(other.body, a.body, "other values miss the cache");
}

#[test]
fn blend_revolve_sweep_fixed_and_rotate_build_closed_solids() {
    let mut d = table();
    d.forms = serde_json::from_value(json!([
        {"name": "blend", "kind": "blend", "normal": "z",
         "profile": [[-100, -100], [100, -100], [100, 100], [-100, 100]],
         "top_profile": [[-50, -50], [50, -50], [50, 50], [-50, 50]],
         "start": 0, "end": 300},
        {"name": "knob", "kind": "revolve", "normal": "y",
         "profile": [[1000, 0], [1100, 0], [1100, 100], [1000, 100]],
         "axis": ["center_lr", "center_fb"]},
        {"name": "half", "kind": "revolve", "normal": "y",
         "profile": [[2000, 0], [2100, 0], [2100, 100]],
         "axis": ["center_lr", "center_fb"], "start_angle": 0, "end_angle": "90°"},
        {"name": "rail", "kind": "sweep", "normal": "z",
         "profile": [[-10, -10], [10, -10], [10, 10], [-10, 10]],
         "path": [[0, 3000, 0], [1000, 3000, 0], [1000, 4000, 0]]},
        {"name": "arched", "kind": "extrusion", "normal": "y",
         "profile": [[5000, 0], [5600, 0], {"at": [5600, 600], "through": [5300, 900]}, [5000, 600]],
         "start": 0, "end": 50,
         "rotate": {"axis": ["center_lr", "ref_level"], "angle": "0°"}}
    ]))
    .unwrap();
    let r = regen(&d).unwrap();
    assert!(r.body.validate().is_ok(), "{:?}", r.body.validate());
    assert!(r.body.is_closed());
    assert!(r.body.volume() > 0.0);
    // A fixed form keeps the given body.
    let mut f = table();
    f.parameters.clear();
    f.reference_planes.clear();
    f.forms = vec![FamilyForm {
        name: "fixed".into(),
        kind: FormKind::Fixed,
        body: Some(r.body.clone()),
        ..d.forms[0].clone()
    }];
    let fr = regen(&f).unwrap();
    assert!((fr.body.volume() - r.body.volume()).abs() < 1.0);
    // A revolve touching its axis fails.
    let mut t = table();
    t.forms = serde_json::from_value(json!([
        {"name": "bad", "kind": "revolve", "normal": "y",
         "profile": [[0, 0], [100, 0], [100, 100]], "axis": ["center_lr", "center_fb"]}
    ]))
    .unwrap();
    assert_eq!(regen(&t).unwrap_err().code, codes::INVALID_PROFILE);
}

#[test]
fn voids_need_a_kernel_and_warn_without_one() {
    let mut d = table();
    d.forms.push(
        serde_json::from_value(json!({"name": "hole", "kind": "extrusion", "void": true,
            "normal": "z", "profile": [[-10, -10], [10, -10], [10, 10], [-10, 10]],
            "start": 600, "end": 800}))
        .unwrap(),
    );
    let r = regen(&d).unwrap();
    assert_eq!(r.warnings.len(), 1);
    assert_eq!(r.warnings[0].code, "ferro.kernel.unavailable");
    assert_eq!(r.body.face_count(), 12, "void skipped");
}

#[test]
fn built_in_door_and_window_parse_and_cut_a_rectangle() {
    for (pkg, w, h) in [
        (basic_door().expect("door"), 900.0, 2100.0),
        (basic_window().expect("window"), 1200.0, 1200.0),
    ] {
        assert!(pkg.family.validate().is_ok());
        assert_eq!(pkg.family.host, FamilyHost::Wall);
        let r = regen(&pkg.family).unwrap();
        let c = r.cut.unwrap();
        assert!(tol::eq_len(c.x1 - c.x0, w) && tol::eq_len(c.z1 - c.z0, h));
        assert_eq!(pkg.types[0].name, size_type_name(w, h));
    }
    assert_eq!(size_type_name(900.0, 2100.0), "900 × 2100");
    assert_eq!(size_type_name(812.345, 2100.0), "812.3 × 2100");
}

#[test]
fn built_in_door_and_window_add_a_frame_at_medium_and_a_handle_at_fine() {
    let size = |w: f64, h: f64| {
        let mut i = with_type("ferro.family.width", w);
        i.type_values.insert(
            "ferro.family.height".into(),
            ParamValue::Quantity {
                spec: QuantitySpec::Length,
                value: h,
            },
        );
        i
    };
    for (pkg, framed_faces, handle_faces) in [
        (basic_door().expect("door"), 10 + 6, 2 * 8),
        (basic_window().expect("window"), 10 + 6 + 6, 8),
    ] {
        assert_eq!(pkg.family.version, 3);
        for (w, h) in [
            (900.0, 2100.0),
            (60.0, 60.0),
            (300.0, 2400.0),
            (5000.0, 3500.0),
        ] {
            for (detail, faces) in [
                (DetailLevel::Coarse, 6),
                (DetailLevel::Medium, framed_faces),
                (DetailLevel::Fine, framed_faces + handle_faces),
            ] {
                let what = format!("{} {w} × {h} {detail:?}", pkg.family.name);
                let r = regenerate_family(&pkg.family, &size(w, h), detail, None)
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert!(r.body.is_closed(), "{what}");
                r.body
                    .validate_solid()
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert_eq!(r.body.face_ids().count(), faces, "{what}");
                let c = r.cut.expect("host cut");
                assert!(
                    tol::eq_len(c.x1 - c.x0, w) && tol::eq_len(c.z1 - c.z0, h),
                    "{what}: the opening stays Width × Height"
                );
            }
        }
    }
}

#[test]
fn keys_and_loadable_categories() {
    assert!(valid_family_key("family.frame_width"));
    assert!(valid_family_key("ferro.family.width"));
    assert!(valid_family_key("acme.door.leaf"));
    assert!(!valid_family_key("ferro.wall.width"));
    assert!(!valid_family_key("Family.x"));
    assert!(!valid_family_key("width"));
    assert!(is_loadable(Category::Doors) && is_loadable(Category::GenericModels));
    assert!(!is_loadable(Category::Walls) && !is_loadable(Category::Columns));
    assert!(is_profile_category(Category::StructuralFraming));
}

const ACCESSORIES: [&str; 4] = [
    include_str!("../../../../library/standard/mep/pipe_accessories/gate_valve.ffa"),
    include_str!("../../../../library/standard/mep/pipe_accessories/ball_valve.ffa"),
    include_str!("../../../../library/standard/mep/duct_accessories/round_volume_damper.ffa"),
    include_str!("../../../../library/standard/mep/duct_accessories/rectangular_volume_damper.ffa"),
];

/// A catalog type's values as regeneration inputs (by parameter key, mm).
fn catalog_inputs(def: &FamilyDefinition, t: &CatalogType) -> FamilyInputs {
    let mut i = FamilyInputs::default();
    for (name, v) in &t.values {
        let p = def.parameter(name).expect("catalog parameter");
        let mm = value_of(p, v).ok().and_then(|e| e.mm()).expect("a length");
        i.type_values.insert(
            p.key.clone(),
            ParamValue::Quantity {
                spec: QuantitySpec::Length,
                value: mm,
            },
        );
    }
    i
}

#[test]
fn bundled_accessories_are_valid_solids_at_every_level_for_every_type() {
    for text in ACCESSORIES {
        let pkg = builtin(text).expect("accessory parses");
        let def = &pkg.family;
        assert_eq!(def.host, FamilyHost::WorkPlane, "{}", def.name);
        assert!(matches!(
            def.category,
            Category::PipeAccessories | Category::DuctAccessories
        ));
        def.validate()
            .unwrap_or_else(|e| panic!("{}: {e:?}", def.name));
        crate::model::mep::fitting::validate_mep(def)
            .unwrap_or_else(|e| panic!("{}: {e:?}", def.name));
        assert!(def.varies_by_detail(), "{}", def.name);
        assert!(pkg.types.len() >= 6, "{}", def.name);
        for t in &pkg.types {
            let inputs = catalog_inputs(def, t);
            let mut faces = Vec::new();
            for detail in [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine] {
                let what = format!("{} {} {detail:?}", def.name, t.name);
                let r = regenerate_family(def, &inputs, detail, None)
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert!(r.body.is_closed(), "{what}");
                r.body
                    .validate_solid()
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                faces.push(r.body.face_ids().count());
            }
            assert!(
                faces[0] < faces[1] && faces[1] < faces[2],
                "{} {}: each level adds parts {faces:?}",
                def.name,
                t.name
            );
        }
    }
}

#[test]
fn bundled_accessories_have_two_connectors_on_one_axis_of_their_type_size() {
    use crate::model::mep::ConnectorShape;
    use crate::ops::{AnyCommand, ExecContext, SequentialIds};
    use crate::{Document, Session};
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
    let run = |s: &mut Session, tool: &str, args: serde_json::Value| {
        let cmd = AnyCommand::from_tool(tool, &args).expect("arguments");
        s.execute(cmd, &ExecContext::user())
            .unwrap_or_else(|e| panic!("{tool}: {e:?}"))
            .output
    };
    let level = run(&mut s, "create_level", json!({"name": "L1", "elevation": 0}))["element"].clone();
    for (k, text) in ACCESSORIES.iter().enumerate() {
        let pkg = builtin(text).expect("accessory parses");
        let o = run(&mut s, "load_family", json!({"family": serde_json::to_value(&pkg).unwrap()}));
        let types: Vec<ElementId> = serde_json::from_value(o["types"].clone()).unwrap();
        assert_eq!(types.len(), pkg.types.len());
        for (j, (tid, t)) in types.iter().zip(&pkg.types).enumerate() {
            let what = format!("{} {}", pkg.family.name, t.name);
            let at = Point3::new(1000.0 * j as f64, 5000.0 * k as f64, 3000.0);
            let o = run(
                &mut s,
                "place_family_instance",
                json!({"type": tid, "point": at, "level": level}),
            );
            let e: ElementId = serde_json::from_value(o["element"].clone()).unwrap();
            let doc = s.doc();
            let cs = crate::model::mep::connectors_of(doc, doc.get(e).unwrap());
            assert_eq!(cs.len(), 2, "{what}");
            let (a, b) = (&cs[0], &cs[1]);
            for c in [a, b] {
                assert!(
                    tol::eq_len(c.origin.y, at.y) && tol::eq_len(c.origin.z, at.z),
                    "{what}: connector {} on the run axis",
                    c.index
                );
            }
            assert!(
                tol::eq_len(at.x - a.origin.x, b.origin.x - at.x) && b.origin.x - a.origin.x > 50.0,
                "{what}: connectors either side of the point"
            );
            assert!(a.direction.as_vec().dot(Vec3::X) < -0.999, "{what}");
            assert!(b.direction.as_vec().dot(Vec3::X) > 0.999, "{what}");
            let mm = |n: &str| {
                let p = pkg.family.parameter(n).unwrap();
                value_of(p, &t.values[n]).ok().and_then(|e| e.mm()).unwrap()
            };
            let want = match a.shape {
                ConnectorShape::Round { .. } => {
                    let n = if pkg.family.parameter("Diameter").is_some() {
                        "Diameter"
                    } else {
                        "Nominal diameter"
                    };
                    ConnectorShape::Round { diameter: mm(n) }
                }
                ConnectorShape::Rectangular { .. } => ConnectorShape::Rectangular {
                    width: mm("Width"),
                    height: mm("Height"),
                },
                ref other => panic!("{what}: shape {other:?}"),
            };
            assert_eq!(a.shape, want, "{what}");
            assert_eq!(b.shape, want, "{what}");
        }
    }
}
