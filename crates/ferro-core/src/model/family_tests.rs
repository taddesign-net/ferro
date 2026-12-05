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
    for (pkg, version, framed_faces, pull_faces, handle_faces) in [
        (basic_door().expect("door"), 5, 10 + 6, 2 * 6, 2 * 8),
        (basic_window().expect("window"), 4, 10 + 6 + 6, 0, 8),
    ] {
        assert_eq!(pkg.family.version, version);
        for (w, h) in [
            (900.0, 2100.0),
            (60.0, 60.0),
            (300.0, 2400.0),
            (5000.0, 3500.0),
        ] {
            for (detail, faces) in [
                (DetailLevel::Coarse, 6),
                (DetailLevel::Medium, framed_faces + pull_faces),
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

#[test]
fn family_direct_edit_maps_points_and_vectors_there_and_back() {
    use crate::math::{Angle, Point3, Vec3};
    use crate::model::FamilyInstance;
    let v = Vec3::new(37.0, -1250.5, 812.25);
    let q = Point3::new(-450.0, 120.0, 2100.0);
    let ups = [None, Some(Vec3::new(0.3, -0.2, 1.0))];
    for deg in [0.0, 30.0, 45.0, -135.0] {
        for (flip_hand, flip_facing) in [(false, false), (true, false), (false, true), (true, true)]
        {
            for up in ups {
                let fi = FamilyInstance {
                    point: Point3::new(5.0e6, -5.0e6, 3150.0),
                    rotation: Angle::from_deg(deg),
                    up,
                    flip_facing,
                    flip_hand,
                    host: None,
                    geometry: Default::default(),
                };
                let back = fi.to_model_vector(fi.to_family_vector(v));
                assert!(
                    (back - v).length() < tol::VERTEX_TOL,
                    "{deg} {flip_hand} {flip_facing}"
                );
                let pb = fi.to_model_point(fi.to_family_point(q));
                assert!((pb - q).length() < tol::VERTEX_TOL);
                let pf = fi.to_family_point(fi.to_model_point(q));
                assert!((pf - q).length() < tol::VERTEX_TOL);
                // Lengths survive (rigid map), flips mirror local X / Y.
                assert!(tol::eq_len(fi.to_family_vector(v).length(), v.length()));
                let x = fi.to_model_vector(Vec3::X);
                let hand = crate::model::family_instance::hand_of(
                    fi.up.unwrap_or(Vec3::Z).normalize().unwrap().as_vec(),
                    fi.rotation,
                );
                let sign = if flip_hand { -1.0 } else { 1.0 };
                assert!((x - hand * sign).length() < 1e-9);
            }
        }
    }
}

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
    for (_, _, text) in BUILTIN_ACCESSORIES {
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
fn family_direct_edit_refuses_a_family_that_is_not_direct() {
    let door = basic_door().unwrap();
    let e = door
        .family
        .edit_direct(|_| Ok::<(), FamilyError>(()))
        .unwrap_err();
    assert_eq!(e.code, codes::NOT_DIRECT);
    assert_eq!(door.family.direct_face(crate::topo::FaceId(1)), None);
}

#[test]
fn bundled_doors_and_windows_flex_all_types_and_extremes_at_every_level() {
    for (_, _, text) in BUILTIN_DOORS_WINDOWS {
        let pkg = builtin(text).expect("door or window parses");
        let def = &pkg.family;
        def.validate()
            .unwrap_or_else(|e| panic!("{}: {e:?}", def.name));
        assert_eq!(def.host, FamilyHost::Wall, "{}", def.name);
        assert!(matches!(def.category, Category::Doors | Category::Windows));
        assert!(def.standards.is_empty(), "{}: nominal sizes", def.name);
        let mut cases: Vec<(String, FamilyInputs)> = pkg
            .types
            .iter()
            .map(|t| (t.name.clone(), catalog_inputs(def, t)))
            .collect();
        let range = |n: &str| {
            let p = def.parameter(n).expect("size parameter");
            let mm = |v: &FamilyValue| value_of(p, v).ok().and_then(|e| e.mm());
            Some((mm(p.min.as_ref()?)?, mm(p.max.as_ref()?)?))
        };
        if let (Some((w0, w1)), Some((h0, h1))) = (range("Width"), range("Height")) {
            for (w, h) in [(w0, h0), (w0, h1), (w1, h0), (w1, h1)] {
                let mut i = with_type("ferro.family.width", w);
                i.type_values
                    .extend(with_type("ferro.family.height", h).type_values);
                cases.push((format!("extreme {w} × {h}"), i));
            }
        }
        for (case, inputs) in &cases {
            let size = |k: &str| {
                inputs.type_values.get(k).and_then(|v| match v {
                    ParamValue::Quantity { value, .. } => Some(*value),
                    _ => None,
                })
            };
            let (w, h) = (
                size("ferro.family.width").expect("width"),
                size("ferro.family.height").expect("height"),
            );
            let mut faces = Vec::new();
            for detail in [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine] {
                let what = format!("{} {case} {detail:?}", def.name);
                let r = regenerate_family(def, inputs, detail, None)
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert!(r.body.is_closed(), "{what}");
                r.body
                    .validate_solid()
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                let c = r.cut.expect("host cut");
                assert!(
                    tol::eq_len(c.x1 - c.x0, w) && tol::eq_len(c.z1 - c.z0, h),
                    "{what}: the opening is Width × Height"
                );
                faces.push(r.body.face_ids().count());
            }
            assert!(
                faces[0] < faces[1] && faces[1] < faces[2],
                "{} {case}: each level adds parts {faces:?}",
                def.name
            );
        }
    }
}

/// How far a fine-only part may stand proud of the medium box, mm.
const FINE_PROUD: f64 = 25.0;

#[test]
fn bundled_furniture_and_casework_flex_all_types_and_extremes_at_every_level() {
    let all = BUILTIN_FURNITURE
        .iter()
        .map(|f| (Category::Furniture, f.1))
        .chain(BUILTIN_CASEWORK.iter().map(|f| (Category::Casework, f.1)));
    let mut proud = Vec::new();
    for (category, text) in all {
        let pkg = builtin(text).expect("bundled family parses");
        let def = &pkg.family;
        def.validate()
            .unwrap_or_else(|e| panic!("{}: {e:?}", def.name));
        assert_eq!(def.host, FamilyHost::Level, "{}", def.name);
        assert_eq!(def.category, category, "{}", def.name);
        let lift = match def.parameter_by_key("family.mounting_height") {
            Some(p) => p
                .default
                .as_ref()
                .and_then(|v| value_of(p, v).ok())
                .and_then(|e| e.mm())
                .expect("mounting height"),
            None => 0.0,
        };
        // A round family has a Diameter (the width key) and no Depth.
        let round = def.parameter_by_key("ferro.family.depth").is_none();
        let keys: Vec<&str> = if round {
            vec!["ferro.family.width", "ferro.family.height"]
        } else {
            vec![
                "ferro.family.width",
                "ferro.family.depth",
                "ferro.family.height",
            ]
        };
        let range = |key: &str| {
            let p = def.parameter_by_key(key).expect("size parameter");
            let mm = |v: &FamilyValue| value_of(p, v).ok().and_then(|e| e.mm());
            let default = p.default.as_ref().and_then(mm).expect("default");
            (
                default,
                mm(p.min.as_ref().expect("min")).expect("min"),
                mm(p.max.as_ref().expect("max")).expect("max"),
            )
        };
        let ranges: Vec<_> = keys.iter().map(|k| range(k)).collect();
        let mut cases: Vec<(String, FamilyInputs)> = pkg
            .types
            .iter()
            .map(|t| (t.name.clone(), catalog_inputs(def, t)))
            .collect();
        for corner in 0..1 << keys.len() {
            let mut i = FamilyInputs::default();
            for (k, key) in keys.iter().enumerate() {
                let (_, lo, hi) = ranges[k];
                let v = if corner >> k & 1 == 0 { lo } else { hi };
                i.type_values.extend(with_type(key, v).type_values);
            }
            cases.push((format!("extreme {corner:03b}"), i));
        }
        for (case, inputs) in &cases {
            let size = |k: usize| match inputs.type_values.get(keys[k]) {
                Some(ParamValue::Quantity { value, .. }) => *value,
                _ => ranges[k].0,
            };
            let (w, d, h) = if round {
                (size(0), size(0), size(1))
            } else {
                (size(0), size(1), size(2))
            };
            let mut faces = Vec::new();
            for detail in [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine] {
                let what = format!("{} {case} {detail:?}", def.name);
                let r = regenerate_family(def, inputs, detail, None)
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert!(r.body.is_closed(), "{what}");
                r.body
                    .validate_solid()
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                if detail == DetailLevel::Medium {
                    let b = r.body.bounding_box().expect("bounds");
                    let ok = |a: f64, b: f64| tol::eq_len(a, b);
                    assert!(
                        ok(b.min.x, -w / 2.0)
                            && ok(b.max.x, w / 2.0)
                            && ok(b.min.y, 0.0)
                            && ok(b.max.y, d)
                            && ok(b.min.z, lift)
                            && ok(b.max.z, lift + h),
                        "{what}: back at y = 0, Width × Depth × Height: {b:?}"
                    );
                }
                if detail == DetailLevel::Fine {
                    // Fine-only handles, knobs, pedals and levers stand at most
                    // FINE_PROUD mm proud of the medium box, never behind the
                    // back or below the floor (docs/families/README.md).
                    let b = r.body.bounding_box().expect("bounds");
                    let within = |v: f64, limit: f64| v <= limit + tol::VERTEX_TOL;
                    if !(within(-b.min.x, w / 2.0 + FINE_PROUD)
                        && within(b.max.x, w / 2.0 + FINE_PROUD)
                        && within(-b.min.y, 0.0)
                        && within(b.max.y, d + FINE_PROUD)
                        && within(lift - b.min.z, 0.0)
                        && within(b.max.z, lift + h + FINE_PROUD))
                    {
                        proud.push(format!("{what}: {b:?}"));
                    }
                }
                faces.push(r.body.face_ids().count());
            }
            assert!(
                faces[0] < faces[1] && faces[1] < faces[2],
                "{} {case}: each level adds parts {faces:?}",
                def.name
            );
        }
    }
    assert!(
        proud.is_empty(),
        "fine parts more than {FINE_PROUD} mm proud of the medium box:
{}",
        proud.join(
            "
"
        )
    );
}

#[test]
fn bundled_cabinets_take_one_door_below_600_wide_and_two_from_600() {
    for name in ["base_cabinet", "wall_cabinet"] {
        let text = BUILTIN_CASEWORK
            .iter()
            .find(|(n, _)| *n == name)
            .expect("bundled")
            .1;
        let def = builtin(text).expect("casework parses").family;
        let faces = |w: f64| {
            regenerate_family(
                &def,
                &with_type("ferro.family.width", w),
                DetailLevel::Medium,
                None,
            )
            .unwrap_or_else(|e| panic!("{name} {w}: {e:?}"))
            .body
            .face_ids()
            .count()
        };
        assert_eq!(
            faces(599.0) + 6,
            faces(600.0),
            "{name}: a second door at 600"
        );
        assert_eq!(faces(300.0), faces(599.0), "{name}: one door below 600");
        assert_eq!(faces(600.0), faces(1200.0), "{name}: two doors from 600");
    }
}

/// Counts the forms of `def` shown at `detail` for `inputs`: those of the
/// level whose `visible` parameter (if any) regenerates to yes.
fn visible_forms(def: &FamilyDefinition, inputs: &FamilyInputs, detail: DetailLevel) -> usize {
    let r = regenerate_family(def, inputs, detail, None)
        .unwrap_or_else(|e| panic!("{}: {e:?}", def.name));
    r.body
        .validate_solid()
        .unwrap_or_else(|e| panic!("{}: {e:?}", def.name));
    def.forms
        .iter()
        .filter(|f| f.detail.is_empty() || f.detail.contains(&detail))
        .filter(|f| match &f.visible {
            Some(v) => matches!(r.values.get(v), Some(Evaluated::Bool(true))),
            None => true,
        })
        .count()
}

/// Asserts that `key` of the compiled-in furniture family `name`, with the
/// other sizes at their defaults, shows `step` more fine forms from each of
/// `thresholds` (mm) on, within `tol::VERTEX_TOL`, and the same count between.
fn assert_count_thresholds(name: &str, key: &str, thresholds: [f64; 2], step: usize) {
    let text = BUILTIN_FURNITURE
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("{name} is compiled in"))
        .1;
    let def = builtin(text).expect("family parses").family;
    let count = |mm: f64| visible_forms(&def, &with_type(key, mm), DetailLevel::Fine);
    let p = def.parameter_by_key(key).expect("size parameter");
    let bound = |v: &Option<FamilyValue>| match v {
        Some(FamilyValue::Number(n)) => *n,
        _ => panic!("{name}: {key} bounds"),
    };
    let lo_count = count(bound(&p.min));
    for (k, t) in thresholds.into_iter().enumerate() {
        let below = lo_count + k * step;
        let from = below + step;
        for mm in [t - 1.0, t - 2.0 * tol::VERTEX_TOL] {
            assert_eq!(count(mm), below, "{name} {key} {mm}: below {t}");
        }
        for mm in [
            t - tol::VERTEX_TOL / 2.0,
            t,
            t + tol::VERTEX_TOL / 2.0,
            t + 1.0,
        ] {
            assert_eq!(count(mm), from, "{name} {key} {mm}: from {t}");
        }
    }
    assert_eq!(
        count(bound(&p.max)),
        lo_count + 2 * step,
        "{name} {key} max"
    );
}

#[test]
fn bundled_cube_storage_and_file_cabinets_add_columns_rows_and_drawers_at_their_thresholds() {
    // A column: a divider, two shelves (three rows at the default Height) and a bin.
    assert_count_thresholds("cube_storage", "ferro.family.width", [950.0, 1330.0], 4);
    // A row: one shelf in each of the three columns at the default Width.
    assert_count_thresholds("cube_storage", "ferro.family.height", [950.0, 1330.0], 3);
    // A drawer: its front, handle and label holder.
    for name in ["file_cabinet", "lateral_file_cabinet"] {
        assert_count_thresholds(name, "ferro.family.height", [870.0, 1180.0], 3);
    }
}

/// Asserts that each form of each named compiled-in furniture or decor family names an
/// `element_ref` parameter, and that each size in `keys` regenerates at its
/// bounds (within tolerance) and is refused 1 mm outside them.
fn assert_materials_and_size_bounds(names: &[&str], keys: &[&str]) {
    for &name in names {
        let text = BUILTIN_FURNITURE
            .iter()
            .chain(BUILTIN_DECOR.iter())
            .find(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("{name} is compiled in"))
            .1;
        let pkg = builtin(text).expect("family parses");
        let def = &pkg.family;
        assert!(pkg.types.len() >= 3, "{name}: a full catalog");
        for f in &def.forms {
            let m = f
                .material
                .as_deref()
                .unwrap_or_else(|| panic!("{name} {}: no material", f.name));
            let p = def
                .parameter(m)
                .unwrap_or_else(|| panic!("{name} {}: {m} is not a parameter", f.name));
            assert_eq!(p.data_type, ParameterDataType::ElementRef, "{name} {m}");
        }
        for &key in keys {
            let w = def
                .parameter_by_key(key)
                .unwrap_or_else(|| panic!("{name}: {key} parameter"));
            let bound = |v: &Option<FamilyValue>| match v {
                Some(FamilyValue::Number(n)) => *n,
                _ => panic!("{name}: {key} bounds"),
            };
            let (lo, hi) = (bound(&w.min), bound(&w.max));
            for (mm, ok) in [
                (lo - tol::VERTEX_TOL / 2.0, true),
                (hi + tol::VERTEX_TOL / 2.0, true),
                (lo - 1.0, false),
                (hi + 1.0, false),
            ] {
                let r = regenerate_family(def, &with_type(key, mm), DetailLevel::Fine, None);
                match (ok, r) {
                    (true, Ok(b)) => b
                        .body
                        .validate_solid()
                        .unwrap_or_else(|e| panic!("{name} {key} {mm}: {e:?}")),
                    (false, Err(e)) => {
                        assert_eq!(e.code, codes::VALUE_OUT_OF_RANGE, "{name} {key} {mm}")
                    }
                    (ok, r) => panic!("{name} {key} {mm}: expected ok = {ok}, got {r:?}"),
                }
            }
        }
    }
}

#[test]
fn bundled_tables_name_a_material_parameter_per_form_and_refuse_sizes_out_of_range() {
    let tables = [
        "round_dining_table",
        "trestle_table",
        "coffee_table",
        "coffee_table_round",
        "coffee_table_shelf",
        "side_table",
        "side_table_round",
        "nightstand",
        "nightstand_open",
        "writing_desk",
        "l_desk",
        "conference_table",
        "conference_table_racetrack",
        "conference_table_round",
        "outdoor_table",
        "bistro_table",
        "childrens_table",
        "changing_table",
        "display_table",
    ];
    let round = [
        "round_dining_table",
        "coffee_table_round",
        "side_table_round",
        "conference_table_round",
        "bistro_table",
    ];
    let (round, square): (Vec<&str>, Vec<&str>) = tables.iter().partition(|n| round.contains(n));
    assert_materials_and_size_bounds(
        &square,
        &[
            "ferro.family.width",
            "ferro.family.depth",
            "ferro.family.height",
        ],
    );
    // A round table has a Diameter on the width key and no Depth.
    assert_materials_and_size_bounds(&round, &["ferro.family.width", "ferro.family.height"]);
}

#[test]
fn bundled_beds_name_a_material_parameter_per_form_and_refuse_sizes_out_of_range() {
    let beds = [
        "platform_bed",
        "upholstered_bed",
        "bunk_bed",
        "loft_bed",
        "crib",
        "toddler_bed",
        "daybed",
        "sofa_bed",
        "headboard",
        "divan",
    ];
    assert_materials_and_size_bounds(
        &beds,
        &[
            "ferro.family.width",
            "ferro.family.depth",
            "ferro.family.height",
        ],
    );
}

#[test]
fn bundled_storage_names_a_material_parameter_per_form_and_refuses_sizes_out_of_range() {
    let storage = [
        "ladder_bookcase",
        "cube_storage",
        "shoe_rack",
        "three_door_wardrobe",
        "sliding_wardrobe",
        "dresser",
        "tall_chest",
        "sideboard",
        "tv_stand",
        "entertainment_center",
        "display_cabinet",
        "file_cabinet",
        "lateral_file_cabinet",
        "storage_cabinet",
        "pantry_cabinet",
        "kitchen_cart",
        "jewellery_armoire",
        "hall_tree",
        "makeup_vanity",
        "toy_storage",
        "planter_box",
    ];
    assert_materials_and_size_bounds(
        &storage,
        &[
            "ferro.family.width",
            "ferro.family.depth",
            "ferro.family.height",
        ],
    );
    // The Coat Stand is round: a Diameter on the width key and no Depth.
    assert_materials_and_size_bounds(
        &["coat_stand"],
        &["ferro.family.width", "ferro.family.height"],
    );
}

#[test]
fn bundled_seating_names_a_material_parameter_per_form_and_refuses_sizes_out_of_range() {
    let seating = [
        "loveseat",
        "armchair",
        "club_chair",
        "recliner",
        "modular_sofa_armless",
        "modular_sofa_one_arm",
        "modular_sofa_corner",
        "sectional_sofa",
        "chaise_longue",
        "dining_chair",
        "dining_armchair",
        "office_task_chair",
        "rocking_chair",
        "outdoor_lounge_chair",
        "counter_stool",
        "bench",
        "bench_with_back",
        "outdoor_bench",
        "ottoman",
    ];
    assert_materials_and_size_bounds(
        &seating,
        &[
            "ferro.family.width",
            "ferro.family.depth",
            "ferro.family.height",
        ],
    );
    // The stools and the pouf are round: a Diameter on the width key and no Depth.
    assert_materials_and_size_bounds(
        &["bar_stool", "low_stool", "round_pouf"],
        &["ferro.family.width", "ferro.family.height"],
    );
}

#[test]
fn bundled_utility_objects_name_a_material_parameter_per_form_and_refuse_sizes_out_of_range() {
    assert_materials_and_size_bounds(
        &[
            "trash_can_rect_pedal",
            "bath_mat",
            "towel_stand",
            "clothes_rack",
            "drying_rack",
            "floor_mirror",
            "plant_stand_tiered",
            "display_pedestal",
            "valet_stand",
            "storage_box",
        ],
        &[
            "ferro.family.width",
            "ferro.family.depth",
            "ferro.family.height",
        ],
    );
    assert_materials_and_size_bounds(
        &[
            "trash_can_round_pedal",
            "trash_can_round_swing",
            "soap_dispenser",
            "tumbler",
            "patio_umbrella",
        ],
        &["ferro.family.width", "ferro.family.height"],
    );
}

/// Decor hung on a wall face: Width (or Diameter) on x, Height on y, both
/// centred, Depth out of the face along z.
const WALL_DECOR: [&str; 5] = [
    "picture_frame",
    "wall_mirror",
    "round_wall_mirror",
    "arched_wall_mirror",
    "wall_clock",
];

/// The size keys of `def` that it has, in width, depth, height order.
fn size_keys(def: &FamilyDefinition) -> Vec<&'static str> {
    [
        "ferro.family.width",
        "ferro.family.depth",
        "ferro.family.height",
    ]
    .into_iter()
    .filter(|k| def.parameter_by_key(k).is_some())
    .collect()
}

#[test]
fn bundled_decor_flexes_all_types_and_extremes_at_every_level() {
    let mut proud = Vec::new();
    for (name, text) in BUILTIN_DECOR {
        let pkg = builtin(text).expect("bundled decor parses");
        let def = &pkg.family;
        def.validate()
            .unwrap_or_else(|e| panic!("{}: {e:?}", def.name));
        assert_eq!(def.category, Category::Furniture, "{name}");
        let level = def.host == FamilyHost::Level;
        let wall = WALL_DECOR.contains(&name);
        assert!(
            level || def.host == FamilyHost::Face,
            "{name}: decor is face hosted (ADR 0039 §6), floor items level"
        );
        assert!(
            !name.contains("vase") || def.forms.iter().any(|f| f.kind == FormKind::Revolve),
            "{name}: a vase is a revolve (ADR 0039 §5)"
        );
        let keys = size_keys(def);
        let range = |key: &str| {
            let p = def.parameter_by_key(key).expect("size parameter");
            let mm = |v: &FamilyValue| value_of(p, v).ok().and_then(|e| e.mm());
            (
                p.default.as_ref().and_then(mm).expect("default"),
                mm(p.min.as_ref().expect("min")).expect("min"),
                mm(p.max.as_ref().expect("max")).expect("max"),
            )
        };
        let ranges: Vec<_> = keys.iter().map(|k| range(k)).collect();
        let mut cases: Vec<(String, FamilyInputs)> = pkg
            .types
            .iter()
            .map(|t| (t.name.clone(), catalog_inputs(def, t)))
            .collect();
        for corner in 0..1 << keys.len() {
            let mut i = FamilyInputs::default();
            for (k, key) in keys.iter().enumerate() {
                let (_, lo, hi) = ranges[k];
                let v = if corner >> k & 1 == 0 { lo } else { hi };
                i.type_values.extend(with_type(key, v).type_values);
            }
            cases.push((format!("extreme {corner:03b}"), i));
        }
        for (case, inputs) in &cases {
            let size = |key: &str| {
                let k = keys.iter().position(|k| *k == key)?;
                Some(match inputs.type_values.get(key) {
                    Some(ParamValue::Quantity { value, .. }) => *value,
                    _ => ranges[k].0,
                })
            };
            let w = size("ferro.family.width").expect("width");
            let (d, h) = (size("ferro.family.depth"), size("ferro.family.height"));
            // (x0, x1, y0, y1, z0, z1) of the medium body.
            let want = if wall {
                let (hy, t) = (h.unwrap_or(w) / 2.0, d.expect("depth"));
                (-w / 2.0, w / 2.0, -hy, hy, 0.0, t)
            } else if level {
                (
                    -w / 2.0,
                    w / 2.0,
                    0.0,
                    d.unwrap_or(w),
                    0.0,
                    h.expect("height"),
                )
            } else {
                let hy = d.unwrap_or(w) / 2.0;
                (-w / 2.0, w / 2.0, -hy, hy, 0.0, h.expect("height"))
            };
            let mut faces = Vec::new();
            for detail in [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine] {
                let what = format!("{} {case} {detail:?}", def.name);
                let r = regenerate_family(def, inputs, detail, None)
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert!(r.body.is_closed(), "{what}");
                r.body
                    .validate_solid()
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                let b = r.body.bounding_box().expect("bounds");
                if detail == DetailLevel::Medium {
                    let ok = |a: f64, b: f64| tol::eq_len(a, b);
                    assert!(
                        ok(b.min.x, want.0)
                            && ok(b.max.x, want.1)
                            && ok(b.min.y, want.2)
                            && ok(b.max.y, want.3)
                            && ok(b.min.z, want.4)
                            && ok(b.max.z, want.5),
                        "{what}: medium body {want:?}, got {b:?}"
                    );
                }
                if detail == DetailLevel::Fine {
                    // Never into the host face or behind a level family's back;
                    // at most FINE_PROUD mm proud of the medium body elsewhere.
                    let within = |v: f64, limit: f64| v <= limit + tol::VERTEX_TOL;
                    let back = if level { 0.0 } else { -want.2 + FINE_PROUD };
                    if !(within(-b.min.x, -want.0 + FINE_PROUD)
                        && within(b.max.x, want.1 + FINE_PROUD)
                        && within(-b.min.y, back)
                        && within(b.max.y, want.3 + FINE_PROUD)
                        && within(-b.min.z, 0.0)
                        && within(b.max.z, want.5 + FINE_PROUD))
                    {
                        proud.push(format!("{what}: {b:?}"));
                    }
                }
                faces.push(r.body.face_ids().count());
            }
            assert!(
                faces[0] < faces[1] && faces[1] < faces[2],
                "{} {case}: each level adds parts {faces:?}",
                def.name
            );
        }
    }
    assert!(
        proud.is_empty(),
        "decor parts more than {FINE_PROUD} mm proud of the medium body:\n{}",
        proud.join("\n")
    );
}

#[test]
fn bundled_decor_names_a_material_parameter_per_form_and_refuses_sizes_out_of_range() {
    for (name, text) in BUILTIN_DECOR {
        let def = builtin(text).expect("bundled decor parses").family;
        assert_materials_and_size_bounds(&[name], &size_keys(&def));
    }
}
