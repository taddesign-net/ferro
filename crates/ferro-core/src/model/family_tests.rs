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
        (basic_door().expect("door"), 6, 10 + 6, 2 * 6, 2 * 8),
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

/// A single swing door's symbolic lines (ADR 0013 amendment *symbolic
/// lines*): the open leaf and its arc in plan, a dashed sash triangle in
/// front.
fn swing() -> FamilyDefinition {
    serde_json::from_value(json!({
        "uid": "01934d2c-0000-7000-8000-000000000002",
        "name": "Swing", "category": "doors", "host": "level", "version": 1,
        "parameters": [
            {"name": "Width", "key": "ferro.family.width", "scope": "type",
             "data_type": {"quantity": "length"}, "default": 900},
            {"name": "Height", "key": "ferro.family.height", "scope": "type",
             "data_type": {"quantity": "length"}, "default": 2100},
            {"name": "Show sash", "key": "family.show_sash", "scope": "instance",
             "data_type": "bool", "default": true}
        ],
        "reference_planes": [
            {"name": "leaf_left", "normal": "x", "from": "center_lr", "value": "-Width / 2"},
            {"name": "leaf_right", "normal": "x", "from": "center_lr", "value": "Width / 2"},
            {"name": "head", "normal": "z", "from": "ref_level", "value": "Height"}
        ],
        "forms": [
            {"name": "panel", "kind": "extrusion", "normal": "y",
             "profile": [["leaf_left", 0], ["leaf_right", 0], ["leaf_right", "head"], ["leaf_left", "head"]],
             "start": -20, "end": 20}
        ],
        "symbolic_lines": [
            {"name": "leaf", "plane": "plan",
             "points": [["leaf_left", 0], ["leaf_left", "Width"]]},
            {"name": "swing", "plane": "plan",
             "points": [["leaf_left", "Width"],
                        {"at": ["leaf_right", 0],
                         "through": ["-Width / 2 + Width * cos(45°)", "Width * sin(45°)"]}]},
            {"name": "sash", "plane": "front", "closed": true, "dashed": true,
             "points": [["leaf_left", 0], ["leaf_right", "Height / 2"], ["leaf_left", "head"]],
             "visible": "Show sash", "detail": ["medium", "fine"]}
        ]
    }))
    .expect("swing definition")
}

fn line<'a>(b: &'a FamilyBody, name: &str) -> &'a EvaluatedSymbolicLine {
    b.symbolic_lines
        .iter()
        .find(|l| l.name == name)
        .expect("symbolic line")
}

fn near(a: Point3, b: Point3) -> bool {
    a.distance_to(b) < tol::VERTEX_TOL
}

#[test]
fn symbolic_lines_regenerate_in_their_frames_and_flex() {
    let def = swing();
    def.validate().unwrap();
    assert!(def.varies_by_detail(), "the sash shows from medium");
    let r = regen(&def).unwrap();
    assert_eq!(r.body.face_count(), 6, "lines are not in the body");
    let leaf = line(&r, "leaf");
    assert_eq!(leaf.plane, SymbolicPlane::Plan);
    assert_eq!(
        leaf.edges,
        vec![SymbolicEdge::Line {
            start: Point3::new(-450.0, 0.0, 0.0),
            end: Point3::new(-450.0, 900.0, 0.0),
        }]
    );
    let SymbolicEdge::Arc {
        start,
        through,
        end,
    } = line(&r, "swing").edges[0]
    else {
        panic!("the swing is an arc");
    };
    let h = 900.0 * std::f64::consts::FRAC_1_SQRT_2;
    assert!(near(start, Point3::new(-450.0, 900.0, 0.0)));
    assert!(near(through, Point3::new(-450.0 + h, h, 0.0)));
    assert!(near(end, Point3::new(450.0, 0.0, 0.0)));
    // Front: u = X, v = Z on center_fb; closed gives three edges.
    let sash = line(&r, "sash");
    assert!(sash.closed && sash.dashed);
    assert_eq!(sash.edges.len(), 3);
    assert!(near(sash.edges[1].start(), Point3::new(450.0, 0.0, 1050.0)));
    assert!(near(sash.edges[2].end(), Point3::new(-450.0, 0.0, 0.0)));
    // Flex: a wider type moves every bound point.
    let wide = regenerate_family(
        &def,
        &with_type(keys::WIDTH, 1200.0),
        DetailLevel::Fine,
        None,
    )
    .unwrap();
    assert!(near(
        line(&wide, "swing").edges[0].end(),
        Point3::new(600.0, 0.0, 0.0)
    ));
    // Coarse skips the sash; a false visibility skips it too.
    let coarse =
        regenerate_family(&def, &FamilyInputs::default(), DetailLevel::Coarse, None).unwrap();
    assert_eq!(coarse.symbolic_lines.len(), 2);
    let mut hidden = FamilyInputs::default();
    hidden
        .instance_values
        .insert("family.show_sash".into(), ParamValue::Bool(false));
    let h = regenerate_family(&def, &hidden, DetailLevel::Fine, None).unwrap();
    assert!(h.symbolic_lines.iter().all(|l| l.name != "sash"));
    // Deterministic, and the cache changes nothing.
    let cache = FamilyCache::new();
    let a = cache
        .regenerate(&def, &FamilyInputs::default(), DetailLevel::Fine, None)
        .unwrap();
    let b = cache
        .regenerate(&def, &FamilyInputs::default(), DetailLevel::Fine, None)
        .unwrap();
    assert_eq!(a.symbolic_lines, r.symbolic_lines);
    assert_eq!(a, b);
    assert_eq!(cache.hits(), 1);
}

#[test]
fn symbolic_line_codes_and_schema_rules() {
    let code = |f: &dyn Fn(&mut FamilyDefinition)| {
        let mut d = swing();
        f(&mut d);
        regen(&d).unwrap_err().code
    };
    assert_eq!(
        code(&|d| d.symbolic_lines[0].points[1] =
            serde_json::from_value(json!(["nowhere", 0])).unwrap()),
        codes::UNKNOWN_REFERENCE
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[0].points[1] =
            serde_json::from_value(json!(["head", 0])).unwrap()),
        codes::UNKNOWN_REFERENCE,
        "a plane of the wrong normal"
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[0].points.truncate(1)),
        codes::EMPTY_FORM
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[0].points.clear()),
        codes::EMPTY_FORM
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[0].points[1] =
            serde_json::from_value(json!(["leaf_left", 0.005])).unwrap()),
        codes::EMPTY_FORM,
        "two points within VERTEX_TOL are one"
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[2].points.truncate(2)),
        codes::EMPTY_FORM,
        "a closed line needs three points"
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[0].name = "panel".into()),
        codes::INVALID_DEFINITION,
        "names are unique among forms and lines"
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[1].name = "leaf".into()),
        codes::INVALID_DEFINITION
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[0].points[0] =
            serde_json::from_value(json!({"at": ["leaf_left", 0], "through": [0, 10]})).unwrap()),
        codes::INVALID_DEFINITION,
        "an open line's first point has no arriving edge"
    );
    assert_eq!(
        code(&|d| d.symbolic_lines[2].visible = Some("Width".into())),
        codes::UNKNOWN_REFERENCE
    );
    // left / right frames are reserved.
    let mut v = serde_json::to_value(swing()).unwrap();
    v["symbolic_lines"][0]["plane"] = json!("left");
    assert!(serde_json::from_value::<FamilyDefinition>(v).is_err());
}

#[test]
fn a_collapsed_arc_becomes_a_line() {
    let arc = |through: Value| {
        let mut d = swing();
        d.symbolic_lines[1].points[1] =
            serde_json::from_value(json!({"at": ["leaf_right", 0], "through": through})).unwrap();
        regen(&d).map(|r| line(&r, "swing").edges.clone())
    };
    let straight = |e: &[SymbolicEdge]| matches!(e, [SymbolicEdge::Line { .. }]);
    // Collinear with the ends (the leaf runs from (-450, 900) to (450, 0)).
    assert!(straight(&arc(json!([0, 450])).unwrap()));
    // Collinear but past an end, on an end, within VERTEX_TOL of the line.
    assert!(straight(&arc(json!([900, -450])).unwrap()));
    assert!(straight(&arc(json!(["leaf_right", 0])).unwrap()));
    assert!(straight(&arc(json!([-450, 899.995])).unwrap()));
    let off = 0.5 * tol::VERTEX_TOL * std::f64::consts::FRAC_1_SQRT_2;
    assert!(straight(&arc(json!([off, 450.0 + off])).unwrap()));
    // At twice VERTEX_TOL off the line it stays an arc.
    let off = 2.0 * tol::VERTEX_TOL * std::f64::consts::FRAC_1_SQRT_2;
    assert!(matches!(
        arc(json!([off, 450.0 + off])).unwrap()[..],
        [SymbolicEdge::Arc { .. }]
    ));
    // A flex extreme collapses the whole door: the leaf and arc fail, not panic.
    let zero = regenerate_family(
        &swing(),
        &with_type(keys::WIDTH, 0.0),
        DetailLevel::Fine,
        None,
    );
    assert!(zero.is_err());
    // A zero-length edge inside a line is dropped.
    let mut d = swing();
    d.symbolic_lines[0]
        .points
        .push(serde_json::from_value(json!(["leaf_left", "Width"])).unwrap());
    assert_eq!(line(&regen(&d).unwrap(), "leaf").edges.len(), 1);
}

#[test]
fn symbolic_lines_follow_the_placement_and_flips_at_any_angle_far_away() {
    use crate::model::FamilyInstance;
    let r = regen(&swing()).unwrap();
    let swing_line = line(&r, "swing");
    let leaf = line(&r, "leaf");
    for deg in [0.0, 30.0, 45.0] {
        for (flip_hand, flip_facing) in [(false, false), (true, false), (false, true), (true, true)]
        {
            let fi = FamilyInstance {
                point: Point3::new(5.0e6, -5.0e6, 3150.0),
                rotation: Angle::from_deg(deg),
                up: None,
                flip_facing,
                flip_hand,
                host: None,
                geometry: Default::default(),
            };
            let t = fi.family_to_model();
            let placed = swing_line.transformed(&t);
            // Placed points are the local points mapped like the body.
            let (sx, sy) = (
                if flip_hand { -1.0 } else { 1.0 },
                if flip_facing { -1.0 } else { 1.0 },
            );
            let (c, s) = (deg.to_radians().cos(), deg.to_radians().sin());
            let model = |p: Point3| {
                let (x, y) = (p.x * sx, p.y * sy);
                Point3::new(5.0e6 + x * c - y * s, -5.0e6 + x * s + y * c, 3150.0 + p.z)
            };
            let SymbolicEdge::Arc {
                start,
                through,
                end,
            } = placed.edges[0]
            else {
                panic!("an arc stays an arc");
            };
            let SymbolicEdge::Arc {
                start: s0,
                through: t0,
                end: e0,
            } = swing_line.edges[0]
            else {
                panic!("the swing is an arc");
            };
            assert!(near(start, model(s0)), "{deg} {flip_hand} {flip_facing}");
            assert!(near(through, model(t0)));
            assert!(near(end, model(e0)));
            // Seen in the unflipped frame, the hinge (leaf start) moves to
            // the other jamb with a hand flip and the leaf opens to the
            // other side with a facing flip.
            let unflipped = FamilyInstance {
                flip_hand: false,
                flip_facing: false,
                ..fi.clone()
            };
            let placed_leaf = leaf.transformed(&t);
            let hinge = unflipped.to_family_point(placed_leaf.edges[0].start());
            assert!(tol::eq_len(hinge.x, -450.0 * sx));
            let tip = unflipped.to_family_point(placed_leaf.edges[0].end());
            assert!(tol::eq_len(tip.y, 900.0 * sy));
            // Rigid map: the radius is kept.
            assert!(tol::eq_len(
                start.distance_to(model(Point3::new(-450.0, 0.0, 0.0))),
                900.0
            ));
            // The plan frame's normal stays model Z.
            assert!((t.apply_vec(SymbolicPlane::Plan.normal()) - Vec3::Z).length() < 1e-9);
        }
    }
}

#[test]
fn a_direct_family_keeps_its_symbolic_lines_as_constants() {
    let fam = Family {
        family: swing(),
        catalog: vec![CatalogType {
            name: "900".into(),
            values: BTreeMap::new(),
        }],
    };
    let d = make_direct(&fam, &with_type(keys::WIDTH, 1000.0), None).unwrap();
    let def = &d.family.family;
    assert!(
        def.parameter("Width").is_none(),
        "Width only drove geometry"
    );
    assert_eq!(def.symbolic_lines.len(), 3);
    assert!(def.symbolic_lines.iter().all(|l| l.visible.is_none()));
    let r = regen(def).unwrap();
    assert!(near(
        line(&r, "swing").edges[0].end(),
        Point3::new(500.0, 0.0, 0.0)
    ));
    assert_eq!(r.symbolic_lines.len(), 3);
    // A line hidden at the edited values is left out.
    let mut hidden = with_type(keys::WIDTH, 1000.0);
    hidden
        .instance_values
        .insert("family.show_sash".into(), ParamValue::Bool(false));
    let d = make_direct(&fam, &hidden, None).unwrap();
    assert_eq!(d.family.family.symbolic_lines.len(), 2);
}

#[test]
fn symbolic_lines_round_trip_in_key_order_and_skip_defaults() {
    let def = swing();
    let text = serde_json::to_string(&def.symbolic_lines[2]).unwrap();
    assert_eq!(
        text,
        r#"{"name":"sash","plane":"front","points":[["leaf_left",0.0],["leaf_right","Height / 2"],["leaf_left","head"]],"closed":true,"dashed":true,"visible":"Show sash","detail":["medium","fine"]}"#
    );
    let leaf = serde_json::to_value(&def.symbolic_lines[0]).unwrap();
    assert!(leaf.get("closed").is_none() && leaf.get("dashed").is_none());
    let back: FamilyDefinition =
        serde_json::from_value(serde_json::to_value(&def).unwrap()).unwrap();
    assert_eq!(back, def);
    // A definition without lines writes no key.
    assert!(serde_json::to_value(table())
        .unwrap()
        .get("symbolic_lines")
        .is_none());
}

fn bundled(name: &str) -> FamilyPackage {
    let (_, _, text) = BUILTIN_DOORS_WINDOWS
        .iter()
        .find(|(_, n, _)| *n == name)
        .expect("bundled door or window");
    builtin(text).expect("parses")
}

fn levels() -> [DetailLevel; 3] {
    [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine]
}

#[test]
fn bundled_basic_door_draws_its_90_degree_swing_in_plan_at_every_level() {
    let pkg = bundled("basic_door");
    for w in [900.0, 600.0, 1200.0, 50.0] {
        for d in levels() {
            let r = regenerate_family(&pkg.family, &with_type(keys::WIDTH, w), d, None)
                .unwrap_or_else(|e| panic!("{w} {d:?}: {e:?}"));
            assert_eq!(r.symbolic_lines.len(), 2, "{w} {d:?}");
            assert!(r
                .symbolic_lines
                .iter()
                .all(|l| l.plane == SymbolicPlane::Plan && !l.dashed));
            let (hinge_x, latch_x) = (r.planes["leaf_left"].1, r.planes["leaf_right"].1);
            let len = latch_x - hinge_x;
            assert!(len > 0.0);
            let hinge = Point3::new(hinge_x, 0.0, 0.0);
            // The open leaf stands at 90° from the hinge, towards +Y (facing).
            let leaf = &line(&r, "swing_leaf").edges;
            assert!(matches!(leaf[..], [SymbolicEdge::Line { .. }]));
            assert!(near(leaf[0].start(), hinge));
            assert!(near(
                line(&r, "swing_leaf").edges[0].end(),
                Point3::new(hinge_x, len, 0.0)
            ));
            // The arc: from the leaf's end, through 45°, to the latch jamb,
            // every point at the leaf's length from the hinge.
            let SymbolicEdge::Arc {
                start,
                through,
                end,
            } = line(&r, "swing_arc").edges[0]
            else {
                panic!("{w} {d:?}: the swing is an arc");
            };
            assert!(near(start, Point3::new(hinge_x, len, 0.0)));
            assert!(near(end, Point3::new(latch_x, 0.0, 0.0)));
            for p in [start, through, end] {
                assert!(tol::eq_len(p.distance_to(hinge), len), "{w} {d:?}");
            }
            assert!(tol::eq_len(through.x - hinge_x, through.y));
        }
    }
}

#[test]
fn the_basic_door_swing_follows_the_flips_at_any_angle_far_away() {
    use crate::model::FamilyInstance;
    let pkg = bundled("basic_door");
    let r = regen(&pkg.family).unwrap();
    let leaf = line(&r, "swing_leaf");
    let arc = line(&r, "swing_arc");
    let hinge_x = r.planes["leaf_left"].1;
    for deg in [0.0, 30.0, 45.0] {
        for (flip_hand, flip_facing) in [(false, false), (true, false), (false, true), (true, true)]
        {
            let fi = FamilyInstance {
                point: Point3::new(5.0e6, 5.0e6, 0.0),
                rotation: Angle::from_deg(deg),
                up: None,
                flip_facing,
                flip_hand,
                host: None,
                geometry: Default::default(),
            };
            let unflipped = FamilyInstance {
                flip_hand: false,
                flip_facing: false,
                ..fi.clone()
            };
            let t = fi.family_to_model();
            let back = |p: Point3| unflipped.to_family_point(p);
            let placed = leaf.transformed(&t);
            let (sx, sy) = (
                if flip_hand { -1.0 } else { 1.0 },
                if flip_facing { -1.0 } else { 1.0 },
            );
            // A hand flip moves the hinge to the other jamb, a facing flip
            // opens the leaf to the other side.
            assert!(tol::eq_len(back(placed.edges[0].start()).x, hinge_x * sx));
            assert!(
                back(placed.edges[0].end()).y * sy > 0.0,
                "{deg} {flip_hand} {flip_facing}"
            );
            let a = arc.transformed(&t);
            assert!(matches!(a.edges[..], [SymbolicEdge::Arc { .. }]));
            assert!(tol::eq_len(back(a.edges[0].end()).x, -hinge_x * sx));
            assert!(tol::eq_len(back(a.edges[0].end()).z, 0.0));
        }
    }
}

#[test]
fn bundled_casement_and_sliding_windows_mark_their_sashes_in_front() {
    let casement = bundled("casement_window");
    for d in levels() {
        let r = regenerate_family(&casement.family, &FamilyInputs::default(), d, None).unwrap();
        assert_eq!(r.symbolic_lines.len(), 2);
        for (name, outer) in [("sash_left", -1.0), ("sash_right", 1.0)] {
            let l = line(&r, name);
            assert!(l.plane == SymbolicPlane::Front && l.closed && l.dashed);
            assert_eq!(l.edges.len(), 3, "a triangle");
            // The apex (second point) is on the hinge side: the outer jamb,
            // at mid-height of the glass.
            let apex = l.edges[0].end();
            let base = l.edges[0].start();
            assert!(
                apex.x * outer > base.x * outer,
                "{name}: apex on the hinge side"
            );
            assert!(tol::eq_len(apex.y, 0.0));
            assert!(tol::eq_len(apex.z, (base.z + l.edges[1].end().z) / 2.0));
        }
    }
    let sliding = bundled("sliding_window");
    for d in levels() {
        let r = regenerate_family(&sliding.family, &FamilyInputs::default(), d, None).unwrap();
        assert_eq!(r.symbolic_lines.len(), 4);
        for (name, k) in [("arrow_inner", 1.0), ("arrow_outer", -1.0)] {
            let shaft = line(&r, name);
            assert!(shaft.plane == SymbolicPlane::Front && !shaft.dashed);
            let (tail, tip) = (shaft.edges[0].start(), shaft.edges[0].end());
            // Each pane's arrow points towards the other pane.
            assert!((tip.x - tail.x) * k > 0.0, "{name}");
            assert!(tail.x * k < 0.0);
            let head = line(&r, &format!("{name}_head"));
            assert_eq!(head.edges.len(), 2);
            assert!(near(head.edges[0].end(), tip));
        }
    }
}

#[test]
fn only_the_families_that_gained_lines_carry_them_and_bumped_their_version() {
    for (_, name, text) in BUILTIN_DOORS_WINDOWS {
        let def = builtin(text).expect("parses").family;
        let expected = match name {
            "basic_door" => Some(6),
            "casement_window" | "sliding_window" | "double_swing_door" | "sliding_door" => Some(2),
            _ => None,
        };
        match expected {
            Some(v) => {
                assert!(!def.symbolic_lines.is_empty(), "{name}");
                assert_eq!(def.version, v, "{name}");
            }
            None => assert!(def.symbolic_lines.is_empty(), "{name}"),
        }
    }
}

#[test]
fn bundled_double_swing_door_draws_two_swings_hinged_at_both_jambs() {
    let pkg = bundled("double_swing_door");
    for w in [1000.0, 1400.0, 3200.0] {
        for d in levels() {
            let r = regenerate_family(&pkg.family, &with_type(keys::WIDTH, w), d, None)
                .unwrap_or_else(|e| panic!("{w} {d:?}: {e:?}"));
            assert_eq!(r.symbolic_lines.len(), 4, "{w} {d:?}");
            for side in ["swing_left", "swing_right"] {
                let leaf = line(&r, &format!("{side}_leaf")).edges[0];
                let SymbolicEdge::Arc {
                    start,
                    through,
                    end,
                } = line(&r, &format!("{side}_arc")).edges[0]
                else {
                    panic!("{side}: an arc");
                };
                let hinge = leaf.start();
                let len = leaf.start().distance_to(leaf.end());
                assert!(
                    tol::eq_len(hinge.y, 0.0) && leaf.end().y > 0.0,
                    "opens to +Y"
                );
                // Hinged at the jamb, closing on the middle of the door.
                assert!(hinge.x.abs() > end.x.abs(), "{side}");
                assert!(end.x.abs() < 10.0, "{side}: latch in the middle");
                assert!(near(start, leaf.end()));
                for p in [start, through, end] {
                    assert!(tol::eq_len(p.distance_to(hinge), len), "{side} {w} {d:?}");
                }
                assert!(tol::eq_len((through.x - hinge.x).abs(), through.y));
            }
            // The two swings mirror each other about center_lr.
            let l = line(&r, "swing_left_leaf").edges[0].start();
            let rr = line(&r, "swing_right_leaf").edges[0].start();
            assert!(tol::eq_len(l.x, -rr.x));
        }
    }
}

#[test]
fn bundled_sliding_door_draws_an_arrow_along_the_moving_leafs_track() {
    let pkg = bundled("sliding_door");
    for w in [1200.0, 1800.0, 4000.0] {
        for d in levels() {
            let r = regenerate_family(&pkg.family, &with_type(keys::WIDTH, w), d, None).unwrap();
            assert_eq!(r.symbolic_lines.len(), 2, "no arc");
            assert!(r
                .symbolic_lines
                .iter()
                .all(|l| l.plane == SymbolicPlane::Plan
                    && l.edges
                        .iter()
                        .all(|e| matches!(e, SymbolicEdge::Line { .. }))));
            let shaft = line(&r, "slide").edges[0];
            let (tail, tip) = (shaft.start(), shaft.end());
            assert!(tip.x < tail.x, "slides towards -X");
            assert!(tail.x > 0.0, "on the outer leaf's half");
            // On the outer (facing side) leaf's track, at its middle.
            assert!(tol::eq_len(tip.y, 21.0) && tol::eq_len(tail.y, 21.0));
            assert!(near(line(&r, "slide_head").edges[0].end(), tip));
        }
    }
}

/// Every combination of the min and max of a family's type length
/// parameters, plus its catalog types.
fn types_and_extremes(pkg: &FamilyPackage) -> Vec<(String, FamilyInputs)> {
    let def = &pkg.family;
    let mut cases: Vec<(String, FamilyInputs)> = pkg
        .types
        .iter()
        .map(|t| (t.name.clone(), catalog_inputs(def, t)))
        .collect();
    let ranged: Vec<(String, f64, f64)> = def
        .parameters
        .iter()
        .filter(|p| p.scope == ParameterScope::Type)
        .filter_map(|p| {
            let mm = |v: &FamilyValue| value_of(p, v).ok().and_then(|e| e.mm());
            Some((p.key.clone(), mm(p.min.as_ref()?)?, mm(p.max.as_ref()?)?))
        })
        .collect();
    for corner in 0..1u32 << ranged.len() {
        let mut i = FamilyInputs::default();
        for (k, (key, lo, hi)) in ranged.iter().enumerate() {
            let v = if corner >> k & 1 == 0 { *lo } else { *hi };
            i.type_values.extend(with_type(key, v).type_values);
        }
        cases.push((format!("extreme {corner:b}"), i));
    }
    cases
}

/// `true` when `p` lies on a planar face of `body` whose outward normal is
/// `dir`, inside the face's bounds.
fn on_face_facing(body: &crate::topo::Body, p: Point3, dir: Vec3) -> bool {
    body.face_ids().any(|f| {
        let (Ok(n), Ok(pts)) = (body.face_normal(f), body.face_points(f)) else {
            return false;
        };
        if n.as_vec().dot(dir) < 1.0 - 1e-9 || pts.is_empty() {
            return false;
        }
        let on_plane = tol::eq_len((p - pts[0]).dot(n.as_vec()), 0.0);
        let within = |a: fn(&Point3) -> f64| {
            let lo = pts.iter().map(a).fold(f64::INFINITY, f64::min);
            let hi = pts.iter().map(a).fold(f64::NEG_INFINITY, f64::max);
            a(&p) > lo - tol::VERTEX_TOL && a(&p) < hi + tol::VERTEX_TOL
        };
        on_plane && within(|q| q.x) && within(|q| q.y) && within(|q| q.z)
    })
}

#[test]
fn bundled_terminals_and_fixtures_flex_all_types_and_extremes_with_their_connectors_on_the_body() {
    use crate::model::mep::{fitting, ConnectorDomain, FlowDirection, SystemClassification};
    for (folder, name, text) in BUILTIN_MEP_TERMINALS.iter().chain(&BUILTIN_MEP_EQUIPMENT) {
        let pkg = builtin(text).unwrap_or_else(|| panic!("{name} parses"));
        let def = &pkg.family;
        def.validate().unwrap_or_else(|e| panic!("{name}: {e:?}"));
        let (category, host) = match *folder {
            "mep/air_terminals" => (Category::AirTerminals, FamilyHost::WorkPlane),
            "mep/sprinklers" => (Category::Sprinklers, FamilyHost::WorkPlane),
            "mep/mechanical_equipment" => (Category::MechanicalEquipment, FamilyHost::Level),
            "mep/lighting_fixtures" => (Category::LightingFixtures, FamilyHost::WorkPlane),
            "mep/electrical_equipment" => (Category::ElectricalEquipment, FamilyHost::Level),
            _ => (Category::PlumbingFixtures, FamilyHost::Level),
        };
        assert_eq!((def.category, def.host), (category, host), "{name}");
        let mep = def.mep.as_ref().expect("connectors");
        assert!(
            !mep.connectors.is_empty() && mep.part_type.is_none(),
            "{name}"
        );
        for c in &mep.connectors {
            let want: &[ConnectorDomain] = match category {
                Category::AirTerminals => &[ConnectorDomain::Duct],
                Category::MechanicalEquipment => &[ConnectorDomain::Duct, ConnectorDomain::Piping],
                Category::LightingFixtures | Category::ElectricalEquipment => {
                    &[ConnectorDomain::Electrical]
                }
                _ => &[ConnectorDomain::Piping],
            };
            assert!(want.contains(&c.domain), "{name} {}", c.name);
            let electrical = c.domain == ConnectorDomain::Electrical;
            let both = c.flow == FlowDirection::Bidirectional;
            assert_eq!(both, electrical, "{name} {}", c.name);
            let none = c.shape == fitting::ConnectorShapeKind::None;
            assert_eq!(none, electrical, "{name} {}", c.name);
            assert!(c.classification.is_some(), "{name} {}", c.name);
        }
        assert!(pkg.types.len() >= 2, "{name}");
        for (case, inputs) in types_and_extremes(&pkg) {
            let mut faces = Vec::new();
            for detail in [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine] {
                let what = format!("{name} {case} {detail:?}");
                let r = regenerate_family(def, &inputs, detail, None)
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                assert!(r.body.is_closed(), "{what}");
                r.body
                    .validate_solid()
                    .unwrap_or_else(|e| panic!("{what}: {e:?}"));
                let local = fitting::local_directions(def, &inputs).expect("connectors");
                for ((o, d), c) in local.iter().zip(&mep.connectors) {
                    assert!(
                        on_face_facing(&r.body, *o, d.as_vec()),
                        "{what}: connector {} at {o:?} sits on a face facing {d:?}",
                        c.name
                    );
                }
                faces.push(r.body.face_ids().count());
            }
            assert!(
                faces[0] < faces[1] && faces[1] < faces[2],
                "{name} {case}: each level adds parts {faces:?}"
            );
        }
    }
    let class = |name: &str, c: &str| {
        let text = BUILTIN_MEP_TERMINALS
            .iter()
            .chain(&BUILTIN_MEP_EQUIPMENT)
            .find(|f| f.1 == name)
            .expect(name)
            .2;
        let def = builtin(text).expect(name).family;
        let m = def.mep.expect("connectors");
        let c = m.connectors.into_iter().find(|x| x.name == c).expect(c);
        (c.flow, c.classification)
    };
    use FlowDirection::{In, Out};
    use SystemClassification as S;
    assert_eq!(class("supply_diffuser", "supply"), (In, Some(S::SupplyAir)));
    assert_eq!(class("return_grille", "return"), (Out, Some(S::ReturnAir)));
    assert_eq!(
        class("pendent_sprinkler", "inlet"),
        (In, Some(S::FireProtectionWet))
    );
    assert_eq!(class("wc", "waste"), (Out, Some(S::Sanitary)));
    assert_eq!(class("sink", "hot_water"), (In, Some(S::DomesticHotWater)));
    assert_eq!(class("floor_drain", "outlet"), (Out, Some(S::Sanitary)));
    assert_eq!(
        class("fan_coil_unit", "supply_air"),
        (Out, Some(S::SupplyAir))
    );
    assert_eq!(
        class("fan_coil_unit", "return_air"),
        (In, Some(S::ReturnAir))
    );
    assert_eq!(
        class("air_handling_unit", "chilled_water_supply"),
        (In, Some(S::SupplyHydronic))
    );
    assert_eq!(
        class("air_handling_unit", "chilled_water_return"),
        (Out, Some(S::ReturnHydronic))
    );
    let both = FlowDirection::Bidirectional;
    assert_eq!(
        class("recessed_panel_light", "power"),
        (both, Some(S::Lighting))
    );
    assert_eq!(class("panel_board", "power"), (both, Some(S::Power)));
}

#[test]
fn bundled_sprinklers_hang_below_or_stand_above_their_inlet() {
    for (name, below) in [("pendent_sprinkler", true), ("upright_sprinkler", false)] {
        let text = BUILTIN_MEP_TERMINALS
            .iter()
            .find(|f| f.1 == name)
            .expect(name)
            .2;
        let def = builtin(text).expect(name).family;
        let inputs = FamilyInputs::default();
        let b = regenerate_family(&def, &inputs, DetailLevel::Fine, None)
            .expect("regenerates")
            .body
            .bounding_box()
            .expect("bounds");
        let (o, d) = crate::model::mep::fitting::local_directions(&def, &inputs).expect("inlet")[0];
        assert!(tol::eq_len(o.z, 0.0), "{name}: inlet at the origin");
        if below {
            assert!(
                tol::eq_len(b.max.z, 0.0) && b.min.z < -50.0,
                "{name}: {b:?}"
            );
            assert!(d.as_vec().is_almost_equal(Vec3::Z), "{name}: pipe above");
        } else {
            assert!(tol::eq_len(b.min.z, 0.0) && b.max.z > 50.0, "{name}: {b:?}");
            assert!(d.as_vec().is_almost_equal(-Vec3::Z), "{name}: pipe below");
        }
    }
}

#[test]
fn bundled_fixture_drains_follow_tcvn_4474_and_nothing_else_claims_a_standard() {
    let size = |def: &FamilyDefinition, values: &BTreeMap<String, FamilyValue>, n: &str| {
        let p = def.parameter(n).expect(n);
        let v = values.get(n).or(p.default.as_ref()).expect("a value");
        value_of(p, v).ok().and_then(|e| e.mm()).expect("a length")
    };
    for (folder, name, text) in BUILTIN_MEP_TERMINALS.iter().chain(&BUILTIN_MEP_EQUIPMENT) {
        let pkg = builtin(text).expect(name);
        let def = &pkg.family;
        if *folder != "plumbing" {
            assert!(def.standards.is_empty(), "{name}: nominal sizes");
            continue;
        }
        assert_eq!(def.standards, ["TCVN 4474:1987"], "{name}");
        let (param, allowed): (&str, &[f64]) = match *name {
            "sink" => ("Waste diameter", &[50.0]),
            "wc" => ("Waste diameter", &[100.0]),
            _ => ("Outlet diameter", &[50.0, 75.0, 100.0]),
        };
        let empty = BTreeMap::new();
        let all = pkg.types.iter().map(|t| &t.values).chain([&empty]);
        for values in all {
            let d = size(def, values, param);
            assert!(
                allowed.iter().any(|a| tol::eq_len(*a, d)),
                "{name}: {param} {d} is a TCVN 4474 drain size"
            );
        }
    }
}

#[test]
fn vn_pack_types_defaults_and_bounds_meet_the_standards_their_family_names() {
    let standard = |name: &str| {
        BUILTIN_DOORS_WINDOWS
            .iter()
            .find(|f| f.1 == name)
            .map(|f| builtin(f.2).expect("standard family").family)
            .expect(name)
    };
    for (_, file, text) in BUILTIN_VN_PACK {
        let name = if file == "single_door" {
            "basic_door"
        } else {
            file
        };
        let pkg = builtin(text).unwrap_or_else(|| panic!("{name} parses"));
        let def = &pkg.family;
        def.validate().unwrap_or_else(|e| panic!("{name}: {e:?}"));
        assert!(!def.standards.is_empty(), "{name} names a standard");
        let base = standard(name);
        assert_ne!(def.uid, base.uid, "{name}: its own uid");
        assert_eq!(
            (&def.forms, &def.symbolic_lines, &def.host_cut, def.category),
            (
                &base.forms,
                &base.symbolic_lines,
                &base.host_cut,
                base.category
            ),
            "{name}: the standard family's geometry"
        );
        let door = def.category == Category::Doors;
        let length = |n: &str, v: Option<&FamilyValue>| {
            let p = def.parameter(n).expect(n);
            value_of(
                p,
                v.unwrap_or_else(|| panic!("{name}: {n} has a value, min and max")),
            )
            .ok()
            .and_then(|e| e.mm())
            .expect("a length")
        };
        let bound = |n: &str| {
            let p = def.parameter(n).expect(n);
            (
                length(n, p.default.as_ref()),
                length(n, p.min.as_ref()),
                length(n, p.max.as_ref()),
            )
        };
        let ((w0, w_lo, w_hi), (h0, h_lo, h_hi)) = (bound("Width"), bound("Height"));
        let leaf = def
            .parameter("Leaf thickness")
            .map_or(0.0, |p| length("Leaf thickness", p.default.as_ref()));
        let mut cases: Vec<(String, f64, f64)> = pkg
            .types
            .iter()
            .map(|t| {
                let (w, h) = (
                    length("Width", t.values.get("Width")),
                    length("Height", t.values.get("Height")),
                );
                (t.name.clone(), w, h)
            })
            .collect();
        cases.push(("default".into(), w0, h0));
        for (w, h) in [(w_lo, h_lo), (w_lo, h_hi), (w_hi, h_lo), (w_hi, h_hi)] {
            cases.push((format!("bound {w} × {h}"), w, h));
        }
        for (case, w, h) in cases {
            let what = format!("{} {case}", def.name);
            let mut inputs = with_type("ferro.family.width", w);
            inputs
                .type_values
                .extend(with_type("ferro.family.height", h).type_values);
            let frame = 50.0_f64.min(w / 4.0).min(h / 4.0);
            let clear_height = h - frame;
            // Clear width with the leaves open (QCVN 06 §3.2.9): a swing leaf at 90°
            // takes its thickness; a double door counts its one opening leaf (jamb to
            // the middle); a sliding leaf covers the other half less the lap.
            let clear_width = match name {
                "basic_door" => w - 2.0 * frame - leaf,
                "double_swing_door" => w / 2.0 - frame - leaf,
                "sliding_door" => (w - 2.0 * frame) / 2.0 - 25.0_f64.min(w / 20.0),
                _ => 0.0,
            };
            for s in &def.standards {
                let ok = match (s.as_str(), door) {
                    ("QCVN 06:2022/BXD", true) => clear_width >= 800.0 && clear_height >= 1900.0,
                    ("QCVN 10:2024/BXD", true) => clear_width >= 800.0,
                    ("TCVN 9366-2:2012", true) => w <= 2000.0 && h <= 2400.0,
                    ("TCVN 9366-2:2012", false) => {
                        w <= 1600.0 && h <= 1800.0 && 2.0 * (w + h) <= 8800.0
                    }
                    other => panic!("{what}: no check for {other:?}"),
                };
                assert!(ok, "{what}: {s} (clear {clear_width} × {clear_height})");
            }
            for detail in [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine] {
                let r = regenerate_family(def, &inputs, detail, None)
                    .unwrap_or_else(|e| panic!("{what} {detail:?}: {e:?}"));
                assert!(r.body.is_closed(), "{what} {detail:?}");
                r.body
                    .validate_solid()
                    .unwrap_or_else(|e| panic!("{what} {detail:?}: {e:?}"));
                let c = r.cut.expect("host cut");
                assert!(
                    tol::eq_len(c.x1 - c.x0, w) && tol::eq_len(c.z1 - c.z0, h),
                    "{what}: the opening is Width × Height"
                );
            }
        }
        if name == "basic_door" {
            let entrance = pkg
                .types
                .iter()
                .any(|t| length("Width", t.values.get("Width")) - 100.0 - leaf >= 900.0);
            assert!(
                entrance,
                "a type for an accessible entrance (QCVN 10 §2.3.1)"
            );
        }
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
