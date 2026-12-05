//! Symbolic lines in plan and section views (ADR 0013 amendment *symbolic
//! lines* §5).

use super::symbolic::*;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::family::{self, BUILTIN_DOORS_WINDOWS};
use ferro_core::model::view::{DetailLevel, View, ViewCamera, ViewRange, ViewType};
use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
use ferro_core::{Document, ElementId, Length, Point3, Session, Vec3};
use serde_json::{json, Value};

fn run(s: &mut Session, tool: &str, args: Value) -> Value {
    let cmd = AnyCommand::from_tool(tool, &args).expect("command");
    s.execute(cmd, &ExecContext::user()).expect("runs").output
}

fn id(v: &Value, key: &str) -> ElementId {
    serde_json::from_value(v[key].clone()).expect("id")
}

fn p(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z})
}

/// A level at 0, a 6 m wall from `o` at `deg` and an instance of the
/// bundled family `name` at its middle: the session, the wall's
/// direction and the instance.
fn hosted(name: &str, o: [f64; 2], deg: f64) -> (Session, Vec3, ElementId) {
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
    let l1 = id(
        &run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        ),
        "element",
    );
    let (sn, cs) = deg.to_radians().sin_cos();
    let r = 6000.0;
    run(
        &mut s,
        "create_wall",
        json!({"start": p(o[0], o[1], 0.0), "end": p(o[0] + r * cs, o[1] + r * sn, 0.0),
               "level": l1, "height": 3000}),
    );
    let wall = s.doc().elements().last().map(|e| e.id).expect("wall");
    let (_, _, text) = BUILTIN_DOORS_WINDOWS
        .iter()
        .find(|(_, n, _)| *n == name)
        .expect("bundled");
    let pkg = serde_json::to_value(family::builtin(text).expect("parses")).expect("json");
    let o2 = run(&mut s, "load_family", json!({"family": pkg}));
    let types: Vec<ElementId> = serde_json::from_value(o2["types"].clone()).expect("types");
    let at = p(
        o[0] + 0.5 * r * cs,
        o[1] + 0.5 * r * sn,
        if name.contains("window") { 900.0 } else { 0.0 },
    );
    let e = id(
        &run(
            &mut s,
            "place_family_instance",
            json!({"type": types[0], "point": at, "host": {"element": wall}}),
        ),
        "element",
    );
    (s, Vec3::new(cs, sn, 0.0), e)
}

fn plan(cut: f64) -> SymbolicView {
    let range = ViewRange {
        cut_height: Length::from_mm(cut),
        ..ViewRange::default()
    };
    let v = View::new(
        ViewType::PlanView { view_range: range },
        ViewCamera::default_3d(),
    );
    SymbolicView::of(&v, 0.0).expect("a plan draws lines")
}

fn lines(s: &Session, view: &SymbolicView, detail: DetailLevel) -> Vec<SymbolicSegment> {
    let mut l = SymbolicLines::default();
    l.sync(s.doc(), detail, None);
    l.segments(view, |_| false)
}

#[test]
fn a_door_draws_its_swing_in_plan_at_the_cut_height_at_every_level() {
    let (s, _, door) = hosted("basic_door", [0.0, 0.0], 0.0);
    for d in [DetailLevel::Coarse, DetailLevel::Medium, DetailLevel::Fine] {
        let seg = lines(&s, &plan(1200.0), d);
        assert!(seg.len() > 2, "{d:?}: a leaf and an arc in pieces");
        assert!(seg.iter().all(|x| x.element == door && !x.dashed));
        assert!(seg
            .iter()
            .all(|x| (x.a.z - 1200.0).abs() < VERTEX_TOL && (x.b.z - 1200.0).abs() < VERTEX_TOL));
    }
    // A plan whose range is above the door shows none.
    let high = SymbolicView::Plan {
        cut_z: 5000.0,
        bottom_z: 4000.0,
        top_z: 6000.0,
    };
    assert!(lines(&s, &high, DetailLevel::Medium).is_empty());
}

#[test]
fn three_d_views_draw_none() {
    let v = View::new(
        ViewType::View3D {
            section_box: None,
            section_plane: None,
        },
        ViewCamera::default_3d(),
    );
    assert!(SymbolicView::of(&v, 0.0).is_none());
}

#[test]
fn a_window_draws_its_sash_marks_in_a_section_along_its_facing_only() {
    for (o, deg) in [
        ([0.0, 0.0], 0.0),
        ([0.0, 0.0], 30.0),
        ([5.0e6, 5.0e6], 45.0),
    ] {
        let (s, along, win) = hosted("casement_window", o, deg);
        // The wall's normal is the window's local Y (either sense).
        let n = Vec3::new(-along.y, along.x, 0.0).normalize().expect("unit");
        let mid = Point3::new(o[0] + 3000.0 * along.x, o[1] + 3000.0 * along.y, 0.0);
        for normal in [n, -n] {
            // The normal points to the side cut away; the window is kept.
            let point = mid + normal.as_vec() * 2000.0;
            let view = SymbolicView::Section { point, normal };
            let seg = lines(&s, &view, DetailLevel::Medium);
            assert!(!seg.is_empty(), "{deg}° {o:?}");
            assert!(
                seg.iter().all(|x| x.element == win && x.dashed),
                "casement marks are dashed"
            );
            // Projected onto the section plane.
            assert!(seg
                .iter()
                .all(|x| (x.a - point).dot(normal.as_vec()).abs() < VERTEX_TOL));
        }
        // A section across the wall (along it) draws none; a plan draws none for a window.
        let across = SymbolicView::Section {
            point: mid + along * 4000.0,
            normal: along.normalize().expect("unit"),
        };
        assert!(lines(&s, &across, DetailLevel::Medium).is_empty(), "{deg}°");
        assert!(lines(&s, &plan(1200.0), DetailLevel::Medium).is_empty());
    }
}

#[test]
fn the_door_swing_follows_the_wall_at_30_and_45_degrees_5_km_out() {
    for deg in [0.0, 30.0, 45.0] {
        let o = [5.0e6, -5.0e6];
        let (s, along, door) = hosted("basic_door", o, deg);
        let seg = lines(&s, &plan(1200.0), DetailLevel::Fine);
        assert!(!seg.is_empty(), "{deg}°");
        let mid = Point3::new(o[0] + 3000.0 * along.x, o[1] + 3000.0 * along.y, 1200.0);
        // Every point lies within the door's swing radius of its middle.
        assert!(
            seg.iter()
                .all(|x| x.element == door && x.a.distance_to(mid) < 2000.0),
            "{deg}°"
        );
    }
}

#[test]
fn hidden_instances_are_skipped_and_an_unchanged_document_keeps_the_lines() {
    let (mut s, _, door) = hosted("sliding_door", [0.0, 0.0], 0.0);
    let mut l = SymbolicLines::default();
    assert!(l.sync(s.doc(), DetailLevel::Medium, None));
    let rev = l.revision();
    assert!(!l.sync(s.doc(), DetailLevel::Medium, None));
    assert_eq!(l.revision(), rev);
    assert!(!l.segments(&plan(1200.0), |_| false).is_empty());
    assert!(l.segments(&plan(1200.0), |e| e == door).is_empty());
    // An unrelated change keeps the door's lines without regenerating it.
    run(
        &mut s,
        "create_level",
        json!({"name": "L2", "elevation": 4000}),
    );
    l.sync(s.doc(), DetailLevel::Medium, None);
    assert!(!l.segments(&plan(1200.0), |_| false).is_empty());
}

#[test]
fn an_empty_document_draws_nothing() {
    let doc = Document::new("t");
    let mut l = SymbolicLines::default();
    assert!(!l.sync(&doc, DetailLevel::Fine, None));
    assert!(l.segments(&plan(1200.0), |_| false).is_empty());
}

#[test]
fn local_axes_count_as_parallel_within_the_angle_tolerance_only() {
    use ferro_core::math::tol::ANGLE_TOL;
    let z = Vec3::Z;
    assert!(super::symbolic::parallel(z, z) && super::symbolic::parallel(-z, z));
    let tilt = |k: f64| Vec3::new((k * ANGLE_TOL).sin(), 0.0, (k * ANGLE_TOL).cos());
    assert!(super::symbolic::parallel(tilt(0.5), z));
    assert!(!super::symbolic::parallel(tilt(2.0), z));
    // A face-hosted family on a wall: local Z horizontal, no plan lines.
    assert!(!super::symbolic::parallel(Vec3::Y, z));
    assert!(!super::symbolic::parallel(Vec3::new(0.0, 0.0, 0.0), z));
}
