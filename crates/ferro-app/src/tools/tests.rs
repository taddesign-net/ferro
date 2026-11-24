use super::*;

#[test]
fn arcs_pass_through_the_bulge_point() {
    let pl = DrawPlane::horizontal(0.0, None);
    let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
    let near = |a: Point3, b: Point3| a.distance_to(b) < 1e-6;
    // Half circle above the chord, and below it.
    for m in [p(0.0, 1000.0), p(0.0, -1000.0)] {
        let pts = arc_points(&pl, p(-1000.0, 0.0), p(1000.0, 0.0), m).unwrap();
        assert!(near(pts[0], p(-1000.0, 0.0)) && near(*pts.last().unwrap(), p(1000.0, 0.0)));
        assert!(pts.iter().any(|q| near(*q, m)));
        assert!(pts
            .iter()
            .all(|q| (q.distance_to(p(0.0, 0.0)) - 1000.0).abs() < 1e-6));
    }
    // Major arc: the apex is 3000 from the chord wherever along it `m` is.
    let pts = arc_points(&pl, p(-1000.0, 0.0), p(1000.0, 0.0), p(700.0, 3000.0)).unwrap();
    assert!(pts.iter().any(|q| near(*q, p(0.0, 3000.0))));
    // Wider than the chord (radius 1667), never below it.
    assert!(pts.iter().any(|q| q.x > 1600.0) && pts.iter().all(|q| q.y > -1e-6));
    // Shallow bulge still gives a few segments; a straight line gives none.
    assert!(
        arc_points(&pl, p(0.0, 0.0), p(1000.0, 0.0), p(500.0, 0.01)).is_some_and(|v| v.len() >= 3)
    );
    assert!(arc_points(&pl, p(0.0, 0.0), p(1000.0, 0.0), p(500.0, 0.0)).is_none());
    assert!(arc_points(&pl, p(0.0, 0.0), p(0.0, 0.0), p(500.0, 50.0)).is_none());
}

#[test]
fn solid_tools_pick_the_target_then_the_other() {
    use ferro_core::model::RelationshipKind;
    match solid_command(ToolKind::CutGeometry, ElementId(1), ElementId(2)) {
        AnyCommand::CreateRelationship(c) => {
            assert_eq!(c.kind, RelationshipKind::Cut);
            assert_eq!(c.elements, [ElementId(2), ElementId(1)], "[cutter, cut]");
            assert_eq!(c.phase, None);
        }
        other => panic!("{other:?}"),
    }
    assert!(matches!(
        solid_command(ToolKind::Subtract, ElementId(1), ElementId(2)),
        AnyCommand::SubtractForms(SubtractForms {
            target: ElementId(1),
            cutter: ElementId(2),
            keep_cutter: false
        })
    ));
    assert!(matches!(
        solid_command(ToolKind::Unite, ElementId(1), ElementId(2)),
        AnyCommand::UniteForms(UniteForms {
            target: ElementId(1),
            other: ElementId(2),
            keep_other: false
        })
    ));
    assert!(matches!(
        solid_command(ToolKind::Intersect, ElementId(1), ElementId(2)),
        AnyCommand::IntersectForms(IntersectForms {
            target: ElementId(1),
            other: ElementId(2),
            ..
        })
    ));
    assert!(ToolKind::ALL.iter().filter(|k| k.is_solid()).count() == 7);
    let t = ToolState::new(ToolKind::Unite);
    assert!(!t.is_active());
    assert!(t.hint().contains("keep"));
}

#[test]
fn join_tools_create_unjoin_and_switch_the_pair_row() {
    use ferro_core::model::RelationshipKind;
    use ferro_core::ops::{ExecContext, SequentialIds};
    let mut s = ferro_core::Session::new(Document::new("Joins"), Box::new(SequentialIds::new(1)));
    let mut boxed = |x: f64| {
        let args =
            serde_json::json!({"origin": [x, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
        let cmd = AnyCommand::from_tool("create_box", &args).unwrap();
        let o = s.execute(cmd, &ExecContext::user()).unwrap();
        serde_json::from_value::<ElementId>(o.output["element"].clone()).unwrap()
    };
    let (a, b) = (boxed(0.0), boxed(500.0));
    // Nothing joined yet: unjoin / switch explain instead of failing.
    assert!(join_command(ToolKind::UnjoinGeometry, a, b, s.doc()).is_err());
    let join = join_command(ToolKind::JoinGeometry, a, b, s.doc()).unwrap();
    match &join {
        AnyCommand::CreateRelationship(c) => {
            assert_eq!(c.kind, RelationshipKind::Join);
            assert_eq!(c.elements, [a, b], "the first pick wins");
        }
        other => panic!("{other:?}"),
    }
    s.execute(join, &ExecContext::user()).unwrap();
    // Picked in either order, the pair's row is found.
    assert!(matches!(
        join_command(ToolKind::SwitchJoinOrder, b, a, s.doc()).unwrap(),
        AnyCommand::SetRelationship(r) if r.reverse
    ));
    assert!(matches!(
        join_command(ToolKind::UnjoinGeometry, a, b, s.doc()).unwrap(),
        AnyCommand::DeleteRelationship(_)
    ));
    let t = ToolState::new(ToolKind::JoinGeometry);
    assert!(t.hint().contains("wins"));
}

/// A context with a snap at `point` of `kind` on `element`.
fn ctx_at<'a>(
    doc: &'a Document,
    sel: &'a HashSet<ElementId>,
    snap: SnapResult,
    copy: bool,
) -> ToolCtx<'a> {
    ToolCtx {
        doc,
        snap: Some(snap),
        ray: Ray {
            origin: Point3::new(0.0, 0.0, 10_000.0),
            dir: -UnitVec3::Z,
        },
        selection: sel,
        level: None,
        copy,
        near_first_px: None,
        material: None,
        editing: None,
        sub: &[],
    }
}

fn snap(point: Point3, kind: SnapKind, element: Option<ElementId>) -> SnapResult {
    SnapResult {
        point,
        kind,
        element,
        face: None,
        normal: None,
        edge_dir: None,
    }
}

fn box_session() -> (ferro_core::Session, ElementId) {
    use ferro_core::ops::{ExecContext, SequentialIds};
    let mut s = ferro_core::Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
    let args =
        serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
    let cmd = AnyCommand::from_tool("create_box", &args).unwrap();
    let o = s.execute(cmd, &ExecContext::user()).unwrap();
    let id = serde_json::from_value::<ElementId>(o.output["element"].clone()).unwrap();
    (s, id)
}

#[test]
fn mirror_picks_the_element_then_two_axis_points_and_ctrl_copies() {
    let (s, bx) = box_session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Mirror);
    let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
    // Nothing selected: the first click picks the element under it.
    let ev = t.click(
        &ctx_at(
            s.doc(),
            &none,
            snap(p(500.0, 500.0), SnapKind::OnFace, Some(bx)),
            false,
        ),
        false,
    );
    assert!(matches!(ev, ToolEvent::None) && t.is_active());
    t.click(
        &ctx_at(
            s.doc(),
            &none,
            snap(p(2000.0, 0.0), SnapKind::Ground, None),
            false,
        ),
        false,
    );
    let c = ctx_at(
        s.doc(),
        &none,
        snap(p(2000.0, 1000.0), SnapKind::Ground, None),
        true,
    );
    assert!(t.measurement(&c).contains("90"));
    match t.click(&c, false) {
        ToolEvent::Commit(AnyCommand::MirrorElements(m)) => {
            assert_eq!(m.elements, [bx]);
            assert!(m.copy, "Ctrl copies");
            let a = m.axis.expect("axis");
            assert!(a.start.distance_to(p(2000.0, 0.0)) < 1e-9);
            assert!(a.end.distance_to(p(2000.0, 1000.0)) < 1e-9);
        }
        _ => panic!("expected a mirror"),
    }
    assert!(!t.is_active());
}

#[test]
fn mirror_about_a_picked_edge_with_a_selection() {
    let (s, bx) = box_session();
    let sel: HashSet<ElementId> = [bx].into_iter().collect();
    let mut t = ToolState::new(ToolKind::Mirror);
    // On the box's top edge x = 1000: one click mirrors about it.
    let e = snap(
        Point3::new(1000.0, 400.0, 1000.0),
        SnapKind::OnEdge,
        Some(bx),
    );
    let c = ctx_at(s.doc(), &sel, e, false);
    assert!(matches!(t.preview(&c), Some(AnyCommand::MirrorElements(_))));
    match t.click(&c, false) {
        ToolEvent::Commit(AnyCommand::MirrorElements(m)) => {
            let a = m.axis.expect("axis");
            assert!((a.start.x - 1000.0).abs() < 1e-9 && (a.end.x - 1000.0).abs() < 1e-9);
            assert!(!m.copy);
        }
        _ => panic!("expected a mirror"),
    }
    // A vertical edge has no axis in plan: it starts a drawn axis instead.
    let v = snap(
        Point3::new(1000.0, 1000.0, 500.0),
        SnapKind::OnEdge,
        Some(bx),
    );
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &sel, v, false), false),
        ToolEvent::None
    ));
    assert!(t.pivot.is_some());
}

#[test]
fn mirror_options_copy_and_draw_axis() {
    let (s, bx) = box_session();
    let sel: HashSet<ElementId> = [bx].into_iter().collect();
    let mut t = ToolState::new(ToolKind::Mirror);
    t.opts.copy = true;
    t.opts.mirror_draw = true;
    // Draw axis: an edge is not picked, it gives the first point.
    let e = snap(
        Point3::new(1000.0, 400.0, 1000.0),
        SnapKind::OnEdge,
        Some(bx),
    );
    let c = ctx_at(s.doc(), &sel, e, false);
    assert!(t.preview(&c).is_none());
    assert!(matches!(t.click(&c, false), ToolEvent::None));
    assert!(t.pivot.is_some());
    let end = snap(Point3::new(1000.0, 2000.0, 1000.0), SnapKind::Ground, None);
    match t.click(&ctx_at(s.doc(), &sel, end, false), false) {
        ToolEvent::Commit(AnyCommand::MirrorElements(m)) => {
            assert!(m.copy, "the Copy option copies without Ctrl");
        }
        _ => panic!("expected a mirror"),
    }
    assert_eq!(
        ToolKind::Mirror.options(),
        &[ToolOption::Copy, ToolOption::MirrorAxis]
    );
}

#[test]
fn align_multiple_keeps_the_reference() {
    let (s, bx) = box_session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Align);
    t.opts.multiple = true;
    let mut face = snap(
        Point3::new(1000.0, 500.0, 500.0),
        SnapKind::OnFace,
        Some(bx),
    );
    face.normal = Some(UnitVec3::X);
    t.click(&ctx_at(s.doc(), &none, face, false), false);
    let edge = snap(Point3::new(0.0, 500.0, 1000.0), SnapKind::OnEdge, Some(bx));
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &none, edge, false), false),
        ToolEvent::Commit(AnyCommand::AlignElements(_))
    ));
    assert!(t.is_active(), "Multiple keeps the reference");
    assert!(ToolKind::Align.repeats(&t.opts));
}

#[test]
fn align_picks_a_reference_face_then_a_target_edge() {
    let (s, bx) = box_session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Align);
    // A bare corner is no reference.
    let corner = snap(Point3::new(0.0, 0.0, 0.0), SnapKind::Endpoint, Some(bx));
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &none, corner, false), false),
        ToolEvent::Message(_)
    ));
    let mut face = snap(
        Point3::new(1000.0, 500.0, 500.0),
        SnapKind::OnFace,
        Some(bx),
    );
    face.normal = Some(UnitVec3::X);
    t.click(&ctx_at(s.doc(), &none, face, false), false);
    assert!(t.is_active());
    assert!(t.typed("50", &ctx_at(s.doc(), &none, face, false)).is_ok());
    let edge = snap(Point3::new(0.0, 500.0, 1000.0), SnapKind::OnEdge, Some(bx));
    match t.click(&ctx_at(s.doc(), &none, edge, false), false) {
        ToolEvent::Commit(AnyCommand::AlignElements(a)) => {
            assert_eq!(a.elements, [bx]);
            assert!(!a.lock);
            assert!((a.offset.mm() - 50.0).abs() < 1e-9);
            assert!(a.target_reference.direction.is_some());
            let v = a.vector().expect("parallel");
            assert!((v.x - 1050.0).abs() < 1e-9);
        }
        _ => panic!("expected an align"),
    }
    assert!(!t.is_active(), "without Ctrl the reference is dropped");
}

#[test]
fn value_box_parsing() {
    use crate::units::parse_lengths;
    let u = ferro_core::model::project_settings::ProjectUnits::default();
    assert_eq!(parse_lengths(&u, "4000,3000"), Ok(vec![4000.0, 3000.0]));
    assert_eq!(parse_lengths(&u, "4m; 3m"), Ok(vec![4000.0, 3000.0]));
    assert!(parse_lengths(&u, "abc").is_err());
    assert!(parse_lengths(&u, "  ").is_err());
}

#[test]
fn face_planes_have_a_right_handed_frame() {
    for n in [Vec3::Z, Vec3::X, -Vec3::Y, Vec3::new(1.0, 1.0, 1.0)] {
        let n = n.normalize().unwrap();
        let p = DrawPlane::on_face(Point3::new(1.0, 2.0, 3.0), n, None);
        assert!(p.u.dot(n.as_vec()).abs() < 1e-12);
        assert!((p.u.cross(p.v) - n.as_vec()).length() < 1e-12);
        let q = p.at(10.0, 20.0);
        let (a, b) = p.local(q);
        assert!((a - 10.0).abs() < 1e-9 && (b - 20.0).abs() < 1e-9);
    }
}

#[test]
fn offset_distance_is_to_the_nearest_edge() {
    let plane = DrawPlane::horizontal(0.0, None);
    let sq = [
        Point3::new(0.0, 0.0, 0.0),
        Point3::new(1000.0, 0.0, 0.0),
        Point3::new(1000.0, 1000.0, 0.0),
        Point3::new(0.0, 1000.0, 0.0),
    ];
    assert!(
        (distance_to_boundary(&plane, Point3::new(100.0, 500.0, 0.0), &sq) - 100.0).abs() < 1e-9
    );
}

#[test]
fn offset_polyline_mitres_corners_to_the_left() {
    // Open L drawn up then right: left is -x on the first leg, +y on the second.
    let pts = [
        Point2::new(0.0, 0.0),
        Point2::new(0.0, 1000.0),
        Point2::new(1000.0, 1000.0),
    ];
    let o = offset_polyline(&pts, false, 100.0).unwrap();
    assert!(o[0].is_almost_equal(Point2::new(-100.0, 0.0)), "{o:?}");
    assert!(o[1].is_almost_equal(Point2::new(-100.0, 1100.0)), "{o:?}");
    assert!(o[2].is_almost_equal(Point2::new(1000.0, 1100.0)), "{o:?}");
    // A clockwise square grows outwards.
    let sq = [
        Point2::new(0.0, 0.0),
        Point2::new(0.0, 1000.0),
        Point2::new(1000.0, 1000.0),
        Point2::new(1000.0, 0.0),
    ];
    let o = offset_polyline(&sq, true, 50.0).unwrap();
    assert!(o[0].is_almost_equal(Point2::new(-50.0, -50.0)), "{o:?}");
    assert!(o[2].is_almost_equal(Point2::new(1050.0, 1050.0)), "{o:?}");
    // Negative goes the other way.
    let o = offset_polyline(&sq, true, -50.0).unwrap();
    assert!(o[0].is_almost_equal(Point2::new(50.0, 50.0)), "{o:?}");
}

#[test]
fn offset_polyline_degenerate_and_tolerance_edge() {
    use ferro_core::math::tol::VERTEX_TOL;
    assert!(offset_polyline(&[], false, 10.0).is_none());
    assert!(offset_polyline(&[Point2::new(1.0, 1.0)], false, 10.0).is_none());
    // Two points within the tolerance are one point.
    let near = [Point2::new(0.0, 0.0), Point2::new(VERTEX_TOL * 0.5, 0.0)];
    assert!(offset_polyline(&near, false, 10.0).is_none());
    // Just beyond it they make a segment.
    let apart = [Point2::new(0.0, 0.0), Point2::new(VERTEX_TOL * 2.0, 0.0)];
    let o = offset_polyline(&apart, false, 10.0).unwrap();
    assert!((o[0].y - 10.0).abs() < 1e-9 && (o[1].y - 10.0).abs() < 1e-9);
    // Collinear middle point and a duplicate: plain shift, no blow-up.
    let line = [
        Point2::new(0.0, 0.0),
        Point2::new(500.0, 0.0),
        Point2::new(500.0, 0.0),
        Point2::new(1000.0, 0.0),
    ];
    let o = offset_polyline(&line, false, 20.0).unwrap();
    assert_eq!(o.len(), 3);
    assert!(o.iter().all(|p| (p.y - 20.0).abs() < 1e-9), "{o:?}");
    // Zero distance returns the points.
    let o = offset_polyline(&line, false, 0.0).unwrap();
    assert!(o[2].is_almost_equal(Point2::new(1000.0, 0.0)));
}

#[test]
fn constrain_keeps_the_largest_component() {
    let v = constrained(Vec3::new(30.0, -400.0, 10.0));
    assert_eq!((v.x, v.y, v.z), (0.0, -400.0, 0.0));
    let v = constrained(Vec3::new(5.0, 5.0, 1.0));
    assert_eq!((v.x, v.y, v.z), (5.0, 0.0, 0.0));
    let v = constrained(Vec3::ZERO);
    assert_eq!(v.length(), 0.0);
}

#[test]
fn commands_end_after_one_use_unless_chain_or_multiple() {
    let mut o = ToolOptions::default();
    assert!(ToolKind::Select.repeats(&o));
    assert!(!ToolKind::Wall.repeats(&o));
    assert!(!ToolKind::Move.repeats(&o));
    assert!(!ToolKind::Rectangle.repeats(&o));
    o.chain = true;
    assert!(ToolKind::Wall.repeats(&o) && ToolKind::Line.repeats(&o));
    assert!(!ToolKind::Move.repeats(&o), "Chain is not Multiple");
    o.multiple = true;
    assert!(ToolKind::Move.repeats(&o) && ToolKind::Door.repeats(&o));
    assert!(!ToolKind::Rectangle.repeats(&o), "no option, no repeat");
    for k in ToolKind::ALL {
        if k != ToolKind::Select {
            assert!(ToolState::new(k).prompt().contains("Esc: cancel"));
        }
    }
}
