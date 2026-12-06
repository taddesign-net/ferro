use super::mep::{axes_meet, open_connector_glyph, MIN_TICK};
use super::*;
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
use ferro_core::{Document, Session};
use serde_json::{json, Value};
use std::time::Instant;

fn session() -> Session {
    Session::new(Document::new("t"), Box::new(SequentialIds::new(1)))
}

fn run(s: &mut Session, tool: &str, args: Value) -> Value {
    let cmd = AnyCommand::from_tool(tool, &args).unwrap();
    s.execute(cmd, &ExecContext::user()).unwrap().output
}

fn id(v: &Value) -> ElementId {
    serde_json::from_value(v["element"].clone()).unwrap()
}

fn list(v: &Value) -> Vec<ElementId> {
    serde_json::from_value(v.clone()).unwrap_or_default()
}

fn p(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z})
}

fn level(s: &mut Session) -> ElementId {
    let have = s
        .doc()
        .elements()
        .find(|e| e.category == Category::Levels)
        .map(|e| e.id);
    have.unwrap_or_else(|| {
        id(&run(
            s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        ))
    })
}

/// An L of two DN 50 pipes at z = 3000 with its corner at (3000, 0):
/// (curves, fittings).
fn l_run(s: &mut Session, extra: Value) -> (Vec<ElementId>, Vec<ElementId>) {
    let l = level(s);
    let mut args = json!({"level": l, "size": {"diameter": 50},
        "points": [p(0.0, 0.0, 3000.0), p(3000.0, 0.0, 3000.0), p(3000.0, 2000.0, 3000.0)]});
    if let (Some(a), Some(x)) = (args.as_object_mut(), extra.as_object()) {
        a.extend(x.clone());
    }
    let o = run(s, "create_pipe", args);
    (list(&o["curves"]), list(&o["fittings"]))
}

fn world_edges(sc: &DisplayScene, part: PartMesh) -> Vec<[Point3; 2]> {
    let m = sc.shared_mesh(part.mesh).expect("part mesh");
    m.edges
        .iter()
        .map(|[a, b]| [*a + part.offset, *b + part.offset])
        .collect()
}

fn near(a: Point3, b: Point3, tol: f64) -> bool {
    a.distance_to(b) <= tol
}

#[test]
fn mep_coarse_centre_line_runs_between_effective_ends_and_elbow_draws_its_symbol() {
    let mut s = session();
    let (c, f) = l_run(&mut s, json!({}));
    assert_eq!((c.len(), f.len()), (2, 1));
    let sc = DisplayScene::from_document(s.doc());
    let corner = Point3::new(3000.0, 0.0, 3000.0);

    // The first pipe: one line from the run start to the elbow's connector,
    // short of the corner (the elbow takes the rest).
    let r = sc.record(c[0]).expect("pipe record");
    let parts = r.mep.expect("pipe parts");
    let e = world_edges(&sc, parts.coarse);
    assert_eq!(e.len(), 1);
    assert!(near(e[0][0], Point3::new(0.0, 0.0, 3000.0), 1e-6), "{e:?}");
    assert!(
        e[0][1].x < 3000.0 - 1.0 && (e[0][1].y).abs() < 1e-6,
        "{e:?}"
    );
    // The body is still there for medium and fine.
    assert!(!sc
        .shared_mesh(r.mesh)
        .expect("body")
        .mesh
        .indices
        .is_empty());
    assert!(parts.insulation.is_none() && parts.lining.is_none());

    // The elbow: two lines from the corner to its connectors (meeting the
    // pipes' lines) and a tick across each connector.
    let parts = sc.record(f[0]).and_then(|r| r.mep).expect("elbow parts");
    let e = world_edges(&sc, parts.coarse);
    assert_eq!(e.len(), 4, "{e:?}");
    let spokes: Vec<_> = e.iter().filter(|s| near(s[0], corner, 1e-3)).collect();
    assert_eq!(spokes.len(), 2, "{e:?}");
    let pipe_end = world_edges(&sc, sc.record(c[0]).and_then(|r| r.mep).unwrap().coarse)[0][1];
    assert!(spokes.iter().any(|s| near(s[1], pipe_end, 1e-6)));
    let ticks: Vec<_> = e.iter().filter(|s| !near(s[0], corner, 1e-3)).collect();
    for t in ticks {
        let len = t[0].distance_to(t[1]);
        assert!((len - MIN_TICK.max(50.0)).abs() < 1e-6, "{len}");
    }
}

#[test]
fn mep_insulation_shell_wraps_the_body_and_lining_sits_inside() {
    let mut s = session();
    let (c, _) = l_run(&mut s, json!({}));
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[0], "insulation": {"thickness": 25}}),
    );
    let sc = DisplayScene::from_document(s.doc());
    let r = sc.record(c[0]).unwrap();
    let (shell, color) = r.mep.unwrap().insulation.expect("insulation");
    assert_eq!(color, mep::INSULATION_COLOR);
    let m = sc.shared_mesh(shell.mesh).unwrap();
    // DN 50 steel: outer 60.3 mm; the shell is 25 mm out, so its radius is
    // 30.15 + 25 (the 24-gon's vertices lie on the circle).
    let axis_y = 0.0;
    let axis_z = 3000.0;
    let rmax = m
        .mesh
        .positions
        .iter()
        .map(|q| {
            let w = *q + shell.offset;
            ((w.y - axis_y).powi(2) + (w.z - axis_z).powi(2)).sqrt()
        })
        .fold(0.0f64, f64::max);
    assert!((rmax - (30.15 + 25.0)).abs() < 1e-6, "{rmax}");
    assert_eq!(m.edges.len(), 2 * 24);
    assert!(r.mep.unwrap().lining.is_none());
    // The body (geometry) is unchanged by the insulation.
    let body = sc.world_mesh(c[0]).unwrap();
    let bmax = body
        .positions
        .iter()
        .map(|q| ((q.y - axis_y).powi(2) + (q.z - axis_z).powi(2)).sqrt())
        .fold(0.0f64, f64::max);
    assert!((bmax - 30.15).abs() < 1e-6, "{bmax}");

    // A rectangular duct lined 25 mm: the lining is 25 mm inside each side.
    let l = level(&mut s);
    let o = run(
        &mut s,
        "create_duct",
        json!({"level": l, "size": {"width": 400, "height": 300},
               "points": [p(0.0, 5000.0, 3000.0), p(4000.0, 5000.0, 3000.0)]}),
    );
    let d = list(&o["curves"])[0];
    run(
        &mut s,
        "set_duct",
        json!({"id": d, "lining": {"thickness": 25}}),
    );
    let sc = DisplayScene::from_document(s.doc());
    let (lin, _) = sc.record(d).unwrap().mep.unwrap().lining.expect("lining");
    let m = sc.shared_mesh(lin.mesh).unwrap();
    let w = m.bounds.unwrap();
    assert!(((w.max.y - w.min.y) - 350.0).abs() < 1e-6, "{w:?}");
    assert!(((w.max.z - w.min.z) - 250.0).abs() < 1e-6, "{w:?}");
    assert!(((w.max.x - w.min.x) - 4000.0).abs() < 1e-6, "{w:?}");
    // Every face of the shell faces away from the axis.
    for t in &m.mesh.indices {
        let [a, b, c2] = t.map(|i| m.mesh.positions[i as usize] + lin.offset);
        let n = (b - a).cross(c2 - a);
        let mid = a + ((b - a) + (c2 - a)) * (1.0 / 3.0);
        let out = Vec3::new(0.0, mid.y - 5000.0, mid.z - 3000.0);
        assert!(n.dot(out) > 0.0);
    }
}

#[test]
fn mep_system_colour_paints_curves_and_their_fittings() {
    let mut s = session();
    let red = id(&run(
        &mut s,
        "create_material",
        json!({"name": "Red", "color": "#ff0000"}),
    ));
    let st = id(&run(
        &mut s,
        "create_mep_system_type",
        json!({"name": "Cold", "classification": "domestic_cold_water", "material": red}),
    ));
    let (c, f) = l_run(&mut s, json!({"system_type": st}));
    let plain = {
        let mut t = session();
        let (_, f) = l_run(&mut t, json!({}));
        let sc = DisplayScene::from_document(t.doc());
        sc.record(f[0]).unwrap().color
    };
    let sc = DisplayScene::from_document(s.doc());
    for e in c.iter().chain(&f) {
        assert_eq!(sc.record(*e).unwrap().color, [1.0, 0.0, 0.0, 1.0], "{e}");
    }
    assert_ne!(plain, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn mep_open_connectors_are_the_free_ends_and_follow_connections() {
    let mut s = session();
    let (c, f) = l_run(&mut s, json!({}));
    let mut sc = DisplayScene::from_document(s.doc());
    let open = sc.open_connectors().to_vec();
    assert_eq!(open.len(), 2, "{open:?}");
    assert!(open.iter().all(|o| c.contains(&o.element)));
    assert!(!open.iter().any(|o| o.element == f[0]));
    let start = open.iter().find(|o| o.element == c[0]).unwrap();
    assert!(near(start.point, Point3::new(0.0, 0.0, 3000.0), 1e-9));
    assert!(start.direction.as_vec().x < -0.99);
    assert!((start.size - 50.0).abs() < 1e-9);
    // The glyph is a cross across the direction, as wide as the size.
    let g = open_connector_glyph(start, 0.0);
    for [a, b] in g {
        assert!((a.distance_to(b) - 50.0).abs() < 1e-9);
        assert!((b - a).dot(start.direction.as_vec()).abs() < 1e-9);
    }
    // A larger minimum wins over the size.
    for [a, b] in open_connector_glyph(start, 400.0) {
        assert!((a.distance_to(b) - 400.0).abs() < 1e-9);
    }

    // Capping both ends: nothing is open, and the scene says it changed.
    let rev = sc.revision();
    run(&mut s, "create_mep_caps", json!({"elements": [c[0], c[1]]}));
    sc.sync(s.doc());
    assert!(
        sc.open_connectors().is_empty(),
        "{:?}",
        sc.open_connectors()
    );
    assert!(sc.revision() > rev);
    // A cap's symbol is the tick across its one connector.
    let caps: Vec<ElementId> = s
        .doc()
        .elements()
        .filter(|e| {
            e.category == Category::PipeFittings
                && matches!(e.body, ElementBody::FamilyInstance(_))
                && !f.contains(&e.id)
        })
        .map(|e| e.id)
        .collect();
    assert_eq!(caps.len(), 2);
    let e = world_edges(&sc, sc.record(caps[0]).and_then(|r| r.mep).unwrap().coarse);
    assert_eq!(e.len(), 1, "{e:?}");

    // Undo: open again.
    s.undo().unwrap();
    sc.sync(s.doc());
    assert_eq!(sc.open_connectors().len(), 2);
}

#[test]
fn mep_parts_release_their_meshes() {
    let mut s = session();
    let (c, _) = l_run(&mut s, json!({}));
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[0], "insulation": {"thickness": 25}}),
    );
    let mut sc = DisplayScene::from_document(s.doc());
    let before = sc.shared_meshes().count();
    // Bodies and coarse parts of 2 pipes and an elbow, and one shell.
    assert!(before >= 7, "{before}");
    let all: Vec<ElementId> = s
        .doc()
        .elements()
        .filter(|e| {
            matches!(
                e.body,
                ElementBody::MepCurve(_) | ElementBody::FamilyInstance(_)
            )
        })
        .map(|e| e.id)
        .collect();
    run(&mut s, "delete_elements", json!({ "elements": all }));
    sc.sync(s.doc());
    assert_eq!(sc.shared_meshes().count(), 0);
    assert!(sc.open_connectors().is_empty());
}

#[test]
fn mep_axes_meet_at_the_corner_mean_or_far_out() {
    let x = UnitVec3::X;
    let y = UnitVec3::Y;
    // Perpendicular axes (lines y = 0 and x = 3000): their crossing.
    let m = axes_meet(&[
        (Point3::new(2900.0, 0.0, 0.0), -x),
        (Point3::new(3000.0, 100.0, 0.0), -y),
    ])
    .unwrap();
    assert!(near(m, Point3::new(3000.0, 0.0, 0.0), 1e-3), "{m:?}");
    // 45° and 5 km out.
    let o = Point3::new(5_000_000.0, -5_000_000.0, 3000.0);
    let d = Vec3::new(1.0, 1.0, 0.0).normalize().unwrap();
    let m = axes_meet(&[(o - x.as_vec() * 80.0, x), (o + d.as_vec() * 80.0, d)]).unwrap();
    assert!(near(m, o, 1e-3), "{m:?}");
    // Parallel axes (a transition): the mean.
    let m = axes_meet(&[
        (Point3::new(0.0, 0.0, 0.0), -x),
        (Point3::new(100.0, 0.0, 0.0), x),
    ])
    .unwrap();
    assert!(near(m, Point3::new(50.0, 0.0, 0.0), 1e-3), "{m:?}");
    // One axis (a cap): its origin. None: nothing.
    let m = axes_meet(&[(Point3::new(7.0, 8.0, 9.0), y)]).unwrap();
    assert!(near(m, Point3::new(7.0, 8.0, 9.0), 1e-6));
    assert!(axes_meet(&[]).is_none());
}

/// D-62 budget for MEP. Run with
/// `cargo test -p ferro-scene --release -- --ignored --nocapture`.
#[test]
#[ignore]
fn benchmark_two_thousand_pipe_segments_with_fittings() {
    let mut s = session();
    let l = level(&mut s);
    // 40 zig-zag runs of 50 segments: 2 000 pipes, 1 960 elbows.
    let t = Instant::now();
    for k in 0..40 {
        let y0 = k as f64 * 4000.0;
        let pts: Vec<Value> = (0..=50)
            .map(|i| {
                p(
                    i as f64 * 2000.0,
                    y0 + if i % 2 == 0 { 0.0 } else { 1500.0 },
                    3000.0,
                )
            })
            .collect();
        run(
            &mut s,
            "create_pipe",
            json!({"level": l, "points": pts, "size": {"diameter": 50}}),
        );
    }
    let build = t.elapsed();
    let t = Instant::now();
    let sc = DisplayScene::from_document(s.doc());
    let full = t.elapsed();
    let pipes = s
        .doc()
        .elements()
        .filter(|e| matches!(e.body, ElementBody::MepCurve(_)))
        .count();
    let fittings = s
        .doc()
        .elements()
        .filter(|e| {
            e.category == Category::PipeFittings && matches!(e.body, ElementBody::FamilyInstance(_))
        })
        .count();
    assert_eq!(pipes, 2000);
    // An unchanged document syncs without work (the idle frame).
    let mut sc = sc;
    let t = Instant::now();
    sc.sync(s.doc());
    let idle = t.elapsed();
    // Where a fitting's cost goes: meshing its fine body, regenerating its
    // medium body.
    let elbows: Vec<&ferro_core::Element> = s
        .doc()
        .elements()
        .filter(|e| {
            e.category == Category::PipeFittings && matches!(e.body, ElementBody::FamilyInstance(_))
        })
        .collect();
    let t = Instant::now();
    for e in &elbows {
        let _ = e.geometry().map(ferro_core::algo::body_mesh);
    }
    let fine_mesh = t.elapsed();
    let t = Instant::now();
    let mut cache = mep::MediumCache::default();
    for e in &elbows {
        let _ = mep::medium_body(s.doc(), e, &mut cache);
    }
    let medium = t.elapsed();
    println!(
        "ferro-scene MEP: {pipes} pipes + {fittings} fittings: document {build:?}, scene {full:?} (fitting fine meshes {fine_mesh:?}, medium bodies {medium:?}), idle sync {idle:?}, {} open connectors, {} shared meshes",
        sc.open_connectors().len(),
        sc.shared_meshes().count()
    );
    // D-62: the scene builds in under a second and an unchanged document
    // costs nothing measurable, in release.
    if !cfg!(debug_assertions) {
        assert!(full.as_secs_f64() < 1.0, "scene {full:?}");
        assert!(idle.as_secs_f64() < 0.016, "idle {idle:?}");
    }
}

#[test]
fn mep_fittings_carry_a_medium_body_exactly_when_their_family_has_a_lighter_one() {
    use ferro_core::model::family::{regenerate_family, DetailLevel};
    let mut s = session();
    let (_, f) = l_run(&mut s, json!({}));
    let sc = DisplayScene::from_document(s.doc());
    let e = s.doc().get(f[0]).unwrap();
    let def = ferro_core::model::family_type::definition_of(s.doc(), e).unwrap();
    let inputs = ferro_core::model::family_type::inputs_of(s.doc(), e);
    let medium = regenerate_family(def, &inputs, DetailLevel::Medium, None)
        .unwrap()
        .body;
    let fine = e.geometry().unwrap();
    let parts = sc.record(f[0]).and_then(|r| r.mep).unwrap();
    assert_eq!(
        parts.medium.is_some(),
        medium.vertex_count() < fine.vertex_count(),
        "{} vs {}",
        medium.vertex_count(),
        fine.vertex_count()
    );
    if let Some(m) = parts.medium {
        // Placed like the fine body: inside its bounds (grown 1 mm).
        let b = sc.shared_mesh(m.mesh).unwrap().bounds.unwrap();
        let fb = fine.bounding_box().unwrap();
        for p in [b.min + m.offset, b.max + m.offset] {
            for (v, lo, hi) in [
                (p.x, fb.min.x, fb.max.x),
                (p.y, fb.min.y, fb.max.y),
                (p.z, fb.min.z, fb.max.z),
            ] {
                assert!(v >= lo - 1.0 && v <= hi + 1.0, "{p:?} {fb:?}");
            }
        }
    }
    // Curves never carry one.
    assert!(sc
        .records()
        .filter(|r| r.category == Category::PipeCurves)
        .all(|r| r.mep.unwrap().medium.is_none()));
}

#[test]
fn mep_insulation_without_material_on_the_element_has_none() {
    let mut s = session();
    let felt = id(&run(
        &mut s,
        "create_material",
        json!({"name": "Felt", "color": "#00ff00"}),
    ));
    let l = level(&mut s);
    let ty = id(&run(
        &mut s,
        "create_pipe_type",
        json!({"name": "Insulated", "insulation": {"thickness": 20, "material": felt}}),
    ));
    let o = run(
        &mut s,
        "create_pipe",
        json!({"level": l, "type": ty, "size": {"diameter": 50},
               "points": [p(0.0, 0.0, 0.0), p(2000.0, 0.0, 0.0)]}),
    );
    let c = list(&o["curves"]);
    let colour = |s: &Session, e: ElementId| {
        let sc = DisplayScene::from_document(s.doc());
        sc.record(e).unwrap().mep.unwrap().insulation.map(|x| x.1)
    };
    // The type default: its material.
    assert_eq!(colour(&s, c[0]), Some([0.0, 1.0, 0.0, mep::SHELL_ALPHA]));
    // The element's own covering, written whole without a material: none,
    // not the type's.
    run(
        &mut s,
        "set_pipe",
        json!({"id": c[0], "insulation": {"thickness": 30}}),
    );
    assert_eq!(colour(&s, c[0]), Some(mep::INSULATION_COLOR));
}

#[test]
fn mep_system_member_without_a_system_colour_takes_the_neutral_colour() {
    let mut s = session();
    let red = id(&run(
        &mut s,
        "create_material",
        json!({"name": "Red", "color": "#ff0000"}),
    ));
    let own = id(&run(
        &mut s,
        "create_mep_system_type",
        json!({"name": "Cold", "classification": "domestic_cold_water", "material": red}),
    ));
    let plain = id(&run(
        &mut s,
        "create_mep_system_type",
        json!({"name": "Plain", "classification": "domestic_cold_water"}),
    ));
    let (c, _) = l_run(&mut s, json!({"system_type": own}));
    // The curve's own system type is red, so on its own it is red.
    let sc = DisplayScene::from_document(s.doc());
    assert_eq!(sc.record(c[0]).unwrap().color, [1.0, 0.0, 0.0, 1.0]);
    // Make it a member of a system whose type has no colour: the system
    // wins, so the neutral pipe colour, not red.
    let sys = id(&run(
        &mut s,
        "create_mep_system",
        json!({"system_type": plain, "elements": [c[0]], "apply_to_curves": false}),
    ));
    let m = ferro_core::model::mep::system::membership(s.doc());
    assert_eq!(m.system_of.get(&c[0]), Some(&sys));
    let sc = DisplayScene::from_document(s.doc());
    assert_eq!(
        sc.record(c[0]).unwrap().color,
        color::category_color(Category::PipeCurves)
    );
}

/// World positions of a part's mesh.
fn part_points(sc: &DisplayScene, part: PartMesh) -> Vec<Point3> {
    let m = sc.shared_mesh(part.mesh).unwrap();
    m.mesh.positions.iter().map(|p| *p + part.offset).collect()
}

/// Distance from `p` to the nearest point of a triangle mesh (mm).
fn to_mesh(p: Point3, m: &ferro_core::algo::Mesh) -> f64 {
    fn seg(p: Point3, a: Point3, b: Point3) -> f64 {
        let ab = b - a;
        let t = ((p - a).dot(ab) / ab.dot(ab).max(1e-12)).clamp(0.0, 1.0);
        (p - (a + ab * t)).length()
    }
    m.indices
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| m.positions[i as usize]);
            let n = (b - a).cross(c - a);
            let len = n.length();
            let mut best = seg(p, a, b).min(seg(p, b, c)).min(seg(p, c, a));
            if len > 1e-12 {
                let n = n * (1.0 / len);
                let d = (p - a).dot(n);
                let q = p - n * d;
                let inside = [(a, b), (b, c), (c, a)]
                    .iter()
                    .all(|(u, v)| (*v - *u).cross(q - *u).dot(n) >= -1e-9);
                if inside {
                    best = best.min(d.abs());
                }
            }
            best
        })
        .fold(f64::INFINITY, f64::min)
}

#[test]
fn mep_fitting_insulation_is_a_shell_25_mm_outside_its_body_from_its_own_params() {
    let mut s = session();
    let (c, f) = l_run(&mut s, json!({}));
    let before = s.doc().get(f[0]).unwrap().geometry().cloned().unwrap();
    // No covering: no shell.
    let sc = DisplayScene::from_document(s.doc());
    let parts = sc.record(f[0]).unwrap().mep.unwrap();
    assert!(parts.insulation.is_none() && parts.lining.is_none());

    // Insulating the pipes writes the covering onto the elbow (M7-14.22).
    for id in &c {
        run(
            &mut s,
            "set_pipe",
            json!({"id": id, "insulation": {"thickness": 25}}),
        );
    }
    let e = s.doc().get(f[0]).unwrap();
    assert!(
        e.param(ferro_core::model::mep::keys::INSULATION_THICKNESS)
            .is_some(),
        "the fitting carries it"
    );
    // The fitting's body and quantities are unchanged.
    let body = e.geometry().unwrap();
    assert_eq!(body.vertex_count(), before.vertex_count());
    assert_eq!(body.bounding_box(), before.bounding_box());
    let fine = ferro_core::algo::body_mesh(body).unwrap();

    let sc = DisplayScene::from_document(s.doc());
    let (ins, color) = sc
        .record(f[0])
        .unwrap()
        .mep
        .unwrap()
        .insulation
        .expect("shell");
    assert_eq!(color, mep::INSULATION_COLOR);
    assert!(color[3] < 1.0, "translucent");
    let pts = part_points(&sc, ins);
    assert!(!pts.is_empty());
    for p in &pts {
        let d = to_mesh(*p, &fine);
        // Mitred corners lie a little further than 25 mm; on the inside of
        // the faceted bend a vertex comes a little nearer the next facet.
        assert!(d > 25.0 - 0.5 && d < 25.0 * 1.2, "{p:?} at {d}");
    }
    // Open at its connectors: no shell face on a connector plane.
    let m = sc.shared_mesh(ins.mesh).unwrap();
    for t in &m.mesh.indices {
        let tri = t.map(|i| m.mesh.positions[i as usize] + ins.offset);
        for c in ferro_core::model::mep::fitting::instance_connectors(s.doc(), e) {
            let on = tri
                .iter()
                .all(|p| (*p - c.origin).dot(c.direction.as_vec()).abs() < 0.5);
            assert!(!on, "a cap at {:?}", c.origin);
        }
    }
    // Removing the insulation from the pipes removes the fitting's shell.
    for id in &c {
        run(
            &mut s,
            "set_pipe",
            json!({"id": id, "insulation": {"thickness": 0}}),
        );
    }
    let sc = DisplayScene::from_document(s.doc());
    assert!(sc.record(f[0]).unwrap().mep.unwrap().insulation.is_none());
}

#[test]
fn mep_duct_fitting_lining_is_an_inner_shell() {
    let mut s = session();
    let l = level(&mut s);
    let o = run(
        &mut s,
        "create_duct",
        json!({"level": l, "size": {"width": 400, "height": 300},
               "points": [p(0.0, 0.0, 3000.0), p(4000.0, 0.0, 3000.0), p(4000.0, 3000.0, 3000.0)]}),
    );
    let (c, f) = (list(&o["curves"]), list(&o["fittings"]));
    assert_eq!(f.len(), 1);
    for id in &c {
        run(
            &mut s,
            "set_duct",
            json!({"id": id, "lining": {"thickness": 25}}),
        );
    }
    let e = s.doc().get(f[0]).unwrap();
    let body = e.geometry().unwrap();
    let mut fine = ferro_core::algo::body_mesh(body).unwrap();
    // The body's side faces: the inner shell's rims lie in its end faces.
    let conns = ferro_core::model::mep::fitting::instance_connectors(s.doc(), e);
    let pos = fine.positions.clone();
    fine.indices.retain(|t| {
        !conns.iter().any(|c| {
            t.iter()
                .all(|&i| (pos[i as usize] - c.origin).dot(c.direction.as_vec()).abs() < 0.5)
        })
    });
    let bb = body.bounding_box().unwrap();
    let sc = DisplayScene::from_document(s.doc());
    let parts = sc.record(f[0]).unwrap().mep.unwrap();
    assert!(parts.insulation.is_none());
    let (lin, color) = parts.lining.expect("lining");
    assert_eq!(color, mep::LINING_COLOR);
    for p in part_points(&sc, lin) {
        assert!(
            p.x > bb.min.x - 1e-6
                && p.x < bb.max.x + 1e-6
                && p.y > bb.min.y - 1e-6
                && p.y < bb.max.y + 1e-6
                && p.z > bb.min.z - 1e-6
                && p.z < bb.max.z + 1e-6,
            "inside the body: {p:?}"
        );
        let d = to_mesh(p, &fine);
        assert!(d > 25.0 - 1e-3 && d < 25.0 * 1.5, "{p:?} at {d}");
    }
}

#[test]
fn mep_offset_shell_mitres_a_box_corner() {
    // A unit cube's corner moves t along each of its three normals.
    let n = [Vec3::X, Vec3::Y, Vec3::Z];
    let v = mep::mitre(&n, 10.0);
    assert!((v - Vec3::new(10.0, 10.0, 10.0)).length() < 1e-3, "{v:?}");
    let v = mep::mitre(&n[..2], 10.0);
    assert!((v - Vec3::new(10.0, 10.0, 0.0)).length() < 1e-9, "{v:?}");
    let v = mep::mitre(&n[..1], -5.0);
    assert!((v - Vec3::new(-5.0, 0.0, 0.0)).length() < 1e-9);
    assert_eq!(mep::mitre(&[], 5.0), Vec3::new(0.0, 0.0, 0.0));
}
