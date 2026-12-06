use super::*;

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
    assert!(matches!(
        solid_command(ToolKind::Trim, ElementId(1), ElementId(2)),
        AnyCommand::SubtractForms(SubtractForms {
            target: ElementId(1),
            cutter: ElementId(2),
            keep_cutter: true
        })
    ));
    assert!(matches!(
        solid_command(ToolKind::Split, ElementId(1), ElementId(2)),
        AnyCommand::SplitForms(ferro_core::ops::solid_commands::SplitForms {
            target: ElementId(1),
            other: ElementId(2)
        })
    ));
    assert!(matches!(
        solid_command(ToolKind::IntersectFaces, ElementId(1), ElementId(2)),
        AnyCommand::IntersectFaces(ferro_core::ops::solid_commands::IntersectFaces {
            target: ElementId(1),
            other: ElementId(2)
        })
    ));
    for k in [ToolKind::Trim, ToolKind::Split, ToolKind::IntersectFaces] {
        let t = ToolState::new(k);
        assert!(
            t.hint().contains("first") || t.hint().contains("target"),
            "{k:?}"
        );
    }
    assert!(ToolKind::ALL.iter().filter(|k| k.is_solid()).count() == 11);
    assert!(!ToolKind::ChamferEdges.is_solid());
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
        connector: None,
        frame: None,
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
    assert!(matches!(t.click(&c, false), ToolEvent::None));
    assert!(
        t.awaiting_confirm(),
        "the ghost waits for a confirming click"
    );
    let away = ctx_at(
        s.doc(),
        &none,
        snap(p(9000.0, 9000.0), SnapKind::Ground, None),
        false,
    );
    match t.click(&away, false) {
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
    assert_eq!(t.marks(&c).len(), 1, "the hovered edge is highlighted");
    assert!(matches!(t.click(&c, false), ToolEvent::None));
    // Esc drops the axis and keeps the command; the edge picks again.
    assert!(t.cancel_pending());
    assert!(!t.awaiting_confirm() && t.is_active());
    assert!(matches!(t.click(&c, false), ToolEvent::None));
    assert!(matches!(t.marks(&c)[..], [(RefMark::Edge(..), true)]));
    match t.typed("", &c) {
        Ok(ToolEvent::Commit(AnyCommand::MirrorElements(m))) => {
            let a = m.axis.expect("axis");
            assert!((a.start.x - 1000.0).abs() < 1e-9 && (a.end.x - 1000.0).abs() < 1e-9);
            assert!(!m.copy);
        }
        _ => panic!("Enter confirms the mirror"),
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
    t.click(&ctx_at(s.doc(), &sel, end, false), false);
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
    t.click(&ctx_at(s.doc(), &none, edge, false), false);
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
    let ec = ctx_at(s.doc(), &none, edge, false);
    let marks = t.marks(&ec);
    assert!(marks[0].1, "the picked reference stays highlighted");
    assert!(
        matches!(marks.last(), Some((RefMark::Edge(..), false))),
        "the hovered target edge is highlighted: {marks:?}"
    );
    assert!(matches!(t.click(&ec, false), ToolEvent::None));
    assert!(
        t.awaiting_confirm(),
        "the ghost waits; nothing is committed yet"
    );
    let (from, to) = t.align_arrow(&ec).expect("an arrow of the motion");
    assert!((to.x - from.x - 1050.0).abs() < 1e-9);
    match t.click(&ec, false) {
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
    // Shape tools stay active (ADR 0030 amendment 1 §2).
    for k in [
        ToolKind::Line,
        ToolKind::Arc,
        ToolKind::Rectangle,
        ToolKind::Circle,
        ToolKind::Polygon,
        ToolKind::PushPull,
        ToolKind::Offset,
        ToolKind::Freehand,
        ToolKind::Tape,
        ToolKind::Protractor,
    ] {
        assert!(k.repeats(&o), "{k:?} stays active");
    }
    assert!(!ToolKind::Rotate.repeats(&o) && !ToolKind::Scale.repeats(&o));
    o.chain = true;
    assert!(ToolKind::Wall.repeats(&o) && ToolKind::Line.repeats(&o));
    assert!(!ToolKind::Move.repeats(&o), "Chain is not Multiple");
    o.multiple = true;
    assert!(ToolKind::Move.repeats(&o) && ToolKind::Door.repeats(&o));
    assert!(!ToolKind::Section.repeats(&o), "no option, no repeat");
    for k in ToolKind::ALL {
        if k != ToolKind::Select {
            assert!(ToolState::new(k).prompt().contains("Esc: cancel"));
        }
    }
}

/// A target point with an optional face normal.
fn tr(point: Point3, normal: Option<Vec3>) -> AlignReference {
    AlignReference {
        point,
        normal,
        direction: None,
    }
}

#[test]
fn align_edge_direction_is_the_perpendicular_from_the_target() {
    let close = |v: Vec3, x: f64, y: f64, z: f64| {
        (v.x - x).abs() < 1e-9 && (v.y - y).abs() < 1e-9 && (v.z - z).abs() < 1e-9
    };
    let plan = Some(-Vec3::Z);
    // Plan: an edge along y at x = 0; a target at x = 500, higher up,
    // moves only in plan (Revit: the work plane), towards the edge.
    let n = align_edge_normal(
        Point3::new(0.0, 0.0, 0.0),
        Vec3::Y * 3.0,
        &tr(Point3::new(500.0, 200.0, 2700.0), None),
        plan,
    )
    .unwrap();
    assert!(close(n, -1.0, 0.0, 0.0), "{n:?}");
    // A diagonal edge at 30°: the normal is perpendicular to it.
    let d = Vec3::new(30f64.to_radians().cos(), 30f64.to_radians().sin(), 0.0);
    let n = align_edge_normal(
        Point3::ORIGIN,
        d,
        &tr(Point3::new(0.0, 1000.0, 0.0), None),
        plan,
    )
    .unwrap();
    assert!(n.dot(d).abs() < 1e-12 && (n.length() - 1.0).abs() < 1e-12);
    // 3D: a horizontal edge straight above the target aligns heights.
    let n = align_edge_normal(
        Point3::new(0.0, 0.0, 3000.0),
        Vec3::X,
        &tr(Point3::new(500.0, 0.0, 1000.0), None),
        Some(Vec3::new(-1.0, -1.0, -1.0)),
    )
    .unwrap();
    assert!(close(n, 0.0, 0.0, 1.0), "{n:?}");
    // A vertical reference edge (refused before): horizontal motion.
    let n = align_edge_normal(
        Point3::new(1000.0, 0.0, 0.0),
        Vec3::Z,
        &tr(Point3::new(0.0, 0.0, 500.0), None),
        Some(Vec3::new(-1.0, -1.0, -1.0)),
    )
    .unwrap();
    assert!(close(n, 1.0, 0.0, 0.0), "{n:?}");
    // A target face perpendicular to the edge slides along its normal.
    let n = align_edge_normal(
        Point3::ORIGIN,
        Vec3::Y,
        &tr(Point3::new(400.0, 300.0, 0.0), Some(Vec3::X * 2.0)),
        None,
    )
    .unwrap();
    assert!(close(n, 1.0, 0.0, 0.0));
}

#[test]
fn align_edge_direction_degenerate_and_tolerance_edge() {
    use ferro_core::math::tol::VERTEX_TOL;
    // Zero direction: no plane.
    assert!(
        align_edge_normal(Point3::ORIGIN, Vec3::ZERO, &tr(Point3::ORIGIN, None), None).is_none()
    );
    // Target on the line: a plane through it all the same (no motion).
    let n = align_edge_normal(
        Point3::ORIGIN,
        Vec3::X,
        &tr(Point3::new(700.0, 0.0, 0.0), None),
        None,
    )
    .unwrap();
    assert!(n.dot(Vec3::X).abs() < 1e-12);
    let v = align_edge_normal(Point3::ORIGIN, Vec3::Z, &tr(Point3::ORIGIN, None), None).unwrap();
    assert!(v.dot(Vec3::Z).abs() < 1e-12, "vertical edge, target on it");
    // Within VERTEX_TOL of the line counts as on it; twice off does not.
    let near = align_edge_normal(
        Point3::ORIGIN,
        Vec3::X,
        &tr(Point3::new(0.0, VERTEX_TOL * 0.5, 0.0), None),
        Some(-Vec3::Z),
    )
    .unwrap();
    let off = align_edge_normal(
        Point3::ORIGIN,
        Vec3::X,
        &tr(Point3::new(0.0, VERTEX_TOL * 2.0, 0.0), None),
        Some(-Vec3::Z),
    )
    .unwrap();
    assert!(near.dot(Vec3::X).abs() < 1e-12);
    assert!((off.y + 1.0).abs() < 1e-12, "{off:?}");
    // A target face not perpendicular to the edge is not used.
    let n = align_edge_normal(
        Point3::ORIGIN,
        Vec3::Y,
        &tr(Point3::new(400.0, 0.0, 0.0), Some(Vec3::Y)),
        Some(-Vec3::Z),
    )
    .unwrap();
    assert!((n.x + 1.0).abs() < 1e-12);
}

#[test]
fn align_to_an_edge_moves_the_target_edge_onto_it_in_plan() {
    let (s, bx) = box_session();
    let none = HashSet::new();
    let mut t = ToolState::new(ToolKind::Align);
    // Reference: the vertical edge at (1000, 1000) of the box itself.
    let r = snap(
        Point3::new(1000.0, 1000.0, 500.0),
        SnapKind::OnEdge,
        Some(bx),
    );
    let mut c = ctx_at(s.doc(), &none, r, false);
    t.click(&c, false);
    // Target: the box's top edge along y at x = 0 (plan view ray).
    let e = snap(Point3::new(0.0, 500.0, 1000.0), SnapKind::OnEdge, Some(bx));
    c.snap = Some(e);
    let Some(AnyCommand::AlignElements(a)) = t.preview(&c) else {
        panic!("a ghost of the align");
    };
    let v = a.vector().expect("parallel");
    assert!((v.x - 1000.0).abs() < 1e-9 && v.y.abs() < 1e-9 && v.z.abs() < 1e-9);
}

#[test]
fn move_waits_as_a_ghost_until_a_click_enter_or_esc() {
    let (s, bx) = box_session();
    let sel: HashSet<ElementId> = [bx].into_iter().collect();
    let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
    let at = |x: f64, y: f64, copy: bool| {
        ctx_at(s.doc(), &sel, snap(p(x, y), SnapKind::Ground, None), copy)
    };
    let mut t = ToolState::new(ToolKind::Move);
    assert!(matches!(
        t.click(&at(0.0, 0.0, false), false),
        ToolEvent::None
    ));
    // The destination click sets the result; nothing is committed.
    assert!(matches!(
        t.click(&at(3000.0, 0.0, false), false),
        ToolEvent::None
    ));
    assert!(t.awaiting_confirm() && t.is_active());
    assert!(t.hint().contains("confirm"));
    // The ghost stays where it was set while the cursor moves on.
    match t.preview(&at(9000.0, 9000.0, false)) {
        Some(AnyCommand::MoveElements(m)) => {
            assert!((m.vector.x - 3000.0).abs() < 1e-9 && m.vector.y.abs() < 1e-9)
        }
        other => panic!("{other:?}"),
    }
    // Esc goes back one step: the ghost follows the cursor again.
    assert!(t.cancel_pending());
    assert!(!t.awaiting_confirm() && t.is_active());
    match t.preview(&at(0.0, 2000.0, false)) {
        Some(AnyCommand::MoveElements(m)) => assert!((m.vector.y - 2000.0).abs() < 1e-9),
        other => panic!("{other:?}"),
    }
    // Set it again; Ctrl at the confirming click copies; then the tool is idle.
    t.click(&at(0.0, 2000.0, false), false);
    match t.click(&at(5.0, 5.0, true), false) {
        ToolEvent::Commit(AnyCommand::CopyElements(c)) => {
            assert_eq!(c.elements, [bx]);
            assert!((c.vector.y - 2000.0).abs() < 1e-9);
        }
        _ => panic!("the confirming click commits"),
    }
    assert!(!t.is_active() && !t.awaiting_confirm());
    // A typed distance commits at once, without a confirmation.
    t.click(&at(0.0, 0.0, false), false);
    match t.typed("1000", &at(10.0, 0.0, false)) {
        Ok(ToolEvent::Commit(AnyCommand::MoveElements(m))) => {
            assert!((m.vector.x - 1000.0).abs() < 1e-9)
        }
        _ => panic!("typed distance commits"),
    }
    assert!(!t.is_active());
}

#[test]
fn rotate_and_scale_wait_as_a_ghost_until_confirmed() {
    let (s, bx) = box_session();
    let sel: HashSet<ElementId> = [bx].into_iter().collect();
    let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
    let at = |x: f64, y: f64| ctx_at(s.doc(), &sel, snap(p(x, y), SnapKind::Ground, None), false);
    let mut r = ToolState::new(ToolKind::Rotate);
    r.click(&at(0.0, 0.0), false);
    r.click(&at(1000.0, 0.0), false);
    assert!(matches!(r.click(&at(0.0, 1000.0), false), ToolEvent::None));
    assert!(r.awaiting_confirm());
    match r.typed("", &at(-500.0, -500.0)) {
        Ok(ToolEvent::Commit(AnyCommand::RotateElements(c))) => {
            assert!((c.angle.rad() - std::f64::consts::FRAC_PI_2).abs() < 1e-9)
        }
        _ => panic!("Enter confirms the rotation"),
    }
    assert!(!r.is_active());
    // A typed angle while the ghost waits commits that angle instead.
    r.click(&at(0.0, 0.0), false);
    r.click(&at(1000.0, 0.0), false);
    r.click(&at(0.0, 1000.0), false);
    match r.typed("45", &at(0.0, 1000.0)) {
        Ok(ToolEvent::Commit(AnyCommand::RotateElements(c))) => {
            assert!((c.angle.rad() - std::f64::consts::FRAC_PI_4).abs() < 1e-9)
        }
        _ => panic!("typed angle commits"),
    }
    assert!(!r.awaiting_confirm() && !r.is_active());

    let mut sc = ToolState::new(ToolKind::Scale);
    sc.click(&at(0.0, 0.0), false);
    sc.click(&at(1000.0, 0.0), false);
    assert!(matches!(sc.click(&at(2000.0, 0.0), false), ToolEvent::None));
    assert!(sc.awaiting_confirm());
    assert!(sc.cancel_pending() && sc.is_active(), "Esc: back one step");
    sc.click(&at(2000.0, 0.0), false);
    match sc.click(&at(-7000.0, 3.0), false) {
        ToolEvent::Commit(AnyCommand::ScaleElements(c)) => {
            assert!((c.factor.unwrap_or(0.0) - 2.0).abs() < 1e-9)
        }
        _ => panic!("the confirming click scales"),
    }
}

#[test]
fn ctrl_presses_toggle_push_pull_new_start_and_cancel_keeps_it() {
    let mut t = ToolState::new(ToolKind::PushPull);
    assert!(!t.new_start);
    t.ctrl(true, false);
    assert!(t.new_start);
    t.ctrl(true, false);
    assert!(t.new_start, "held, not pressed again");
    t.cancel();
    assert!(t.new_start, "Esc keeps the toggle for the tool");
    t.ctrl(false, false);
    t.ctrl(true, false);
    assert!(!t.new_start);
    // A shortcut (Ctrl+Z) undoes its press's toggle, in the same frame or later.
    t.ctrl(false, false);
    t.ctrl(true, true);
    assert!(!t.new_start, "Ctrl+Z in one frame");
    t.ctrl(false, false);
    t.ctrl(true, false);
    t.ctrl(true, true);
    t.ctrl(true, true);
    assert!(!t.new_start, "Z pressed a frame later, and again");
    t.ctrl(false, false);
    let mut m = ToolState::new(ToolKind::Move);
    m.ctrl(true, false);
    assert!(!m.new_start, "Ctrl on Move is copy, not this toggle");
    assert!(!m.prompt().contains("new starting face"));
}

#[test]
fn distance_along_takes_point_snaps_off_the_face_plane() {
    let start = Point3::new(0.0, 0.0, 1000.0);
    // A ray along X at z = 1300 passes the normal line (Z through start)
    // 300 mm above the face.
    let ray = Ray {
        origin: Point3::new(-5000.0, 0.0, 1300.0),
        dir: UnitVec3::X,
    };
    let free = distance_along(start, UnitVec3::Z, None, &ray).unwrap();
    assert!((free - 300.0).abs() < 1e-9);
    // Another element's corner at z = 1500 sets 500 mm.
    let corner = snap(Point3::new(4000.0, 0.0, 1500.0), SnapKind::Endpoint, None);
    let t = distance_along(start, UnitVec3::Z, Some(corner), &ray).unwrap();
    assert!((t - 500.0).abs() < 1e-9);
    // A face or ground snap, and a corner in the face's own plane (or within
    // 1 mm of it), leave the cursor ray in charge.
    for s in [
        snap(Point3::new(4000.0, 0.0, 1500.0), SnapKind::OnFace, None),
        snap(Point3::new(4000.0, 0.0, 1000.0), SnapKind::Endpoint, None),
        snap(Point3::new(4000.0, 0.0, 1000.9), SnapKind::Endpoint, None),
    ] {
        let t = distance_along(start, UnitVec3::Z, Some(s), &ray).unwrap();
        assert!((t - 300.0).abs() < 1e-9, "{:?}", s.kind);
    }
    let just_off = snap(Point3::new(4000.0, 0.0, 1001.0), SnapKind::Endpoint, None);
    let t = distance_along(start, UnitVec3::Z, Some(just_off), &ray).unwrap();
    assert!((t - 1.0).abs() < 1e-9);
    // A ray parallel to the normal line gives nothing without a snap.
    let up = Ray {
        origin: Point3::new(500.0, 0.0, 0.0),
        dir: UnitVec3::Z,
    };
    assert!(distance_along(start, UnitVec3::Z, None, &up).is_none());
}

#[test]
fn shift_on_a_face_freezes_its_plane_until_released() {
    let on = |p: Point3, n: UnitVec3| SnapResult {
        face: Some(FaceId(3)),
        normal: Some(n),
        ..snap(p, SnapKind::OnFace, Some(ElementId(9)))
    };
    let mut t = ToolState::new(ToolKind::Rectangle);
    let front = on(Point3::new(0.0, 0.0, 500.0), -UnitVec3::Y);
    t.hold_shift(true, Some(front), true);
    let f = *t.shift_face().expect("frozen");
    assert!(f.n.as_vec().dot(-Vec3::Y) > 0.999);
    assert_eq!(f.face, Some((ElementId(9), FaceId(3))));
    // Another face under the cursor while held does not replace it.
    t.hold_shift(
        true,
        Some(on(Point3::new(0.0, 0.0, 2000.0), UnitVec3::Z)),
        true,
    );
    assert!(t.shift_face().unwrap().n.as_vec().dot(-Vec3::Y) > 0.999);
    t.hold_shift(false, Some(front), true);
    assert!(t.shift_face().is_none(), "released");
    // Held off a face: nothing; not a Form: no host face to imprint on.
    t.hold_shift(
        true,
        Some(snap(Point3::ORIGIN, SnapKind::Ground, None)),
        false,
    );
    assert!(t.shift_face().is_none());
    t.hold_shift(false, None, false);
    t.hold_shift(true, Some(front), false);
    assert_eq!(t.shift_face().unwrap().face, None);
    // Line keeps Shift as the inference lock.
    let mut line = ToolState::new(ToolKind::Line);
    line.hold_shift(true, Some(front), true);
    assert!(line.shift_face().is_none());
}

#[test]
fn outer_shell_cleans_one_form_or_unites_two() {
    use ferro_core::ops::solid_commands::OuterShell;
    let (s, a) = box_session();
    let b = ElementId(a.0 + 100);
    let sel = HashSet::new();
    let doc = s.doc();
    let at = |e| {
        ctx_at(
            doc,
            &sel,
            snap(Point3::ORIGIN, SnapKind::OnFace, Some(e)),
            false,
        )
    };
    let shell = |ev: ToolEvent| match ev {
        ToolEvent::Commit(AnyCommand::OuterShell(c)) => c,
        _ => panic!("not an outer_shell commit"),
    };
    let mut t = ToolState::new(ToolKind::OuterShell);
    assert!(t.hint().contains("target"));
    // Target, then another Form: one outer shell, the other deleted.
    assert!(matches!(t.click(&at(a), false), ToolEvent::None));
    assert!(t.is_active() && t.hint().contains("Enter"));
    let c = shell(t.click(&at(b), false));
    assert_eq!(
        c,
        OuterShell {
            target: a,
            other: Some(b),
            keep_other: false
        }
    );
    assert!(!t.is_active());
    // The target clicked again cleans it alone.
    t.click(&at(a), false);
    assert_eq!(shell(t.click(&at(a), false)).other, None);
    // Enter after the target does the same.
    t.click(&at(a), false);
    let c = shell(t.typed("", &at(a)).expect("enter"));
    assert_eq!((c.target, c.other), (a, None));
    // A click on nothing picks nothing; Enter with no target does nothing.
    let empty = ctx_at(
        doc,
        &sel,
        snap(Point3::ORIGIN, SnapKind::Ground, None),
        false,
    );
    assert!(matches!(t.click(&empty, false), ToolEvent::None));
    assert!(!matches!(t.typed("", &empty), Ok(ToolEvent::Commit(_))));
    // Esc drops the target.
    t.click(&at(a), false);
    t.cancel();
    assert!(!t.is_active());
    // The command runs: a plain box is its own outer shell.
    let mut s = s;
    let cmd = outer_shell_command(a, None);
    let o = s
        .execute(cmd, &ferro_core::ops::ExecContext::user())
        .expect("runs");
    assert_eq!(o.output["element"], serde_json::json!(a));
}

#[test]
fn rotate_and_scale_act_on_the_picked_sub_elements_in_editing() {
    use ferro_core::ops::ExecContext;
    let (mut s, e) = box_session();
    let body = s
        .doc()
        .get(e)
        .and_then(|x| x.geometry())
        .expect("box")
        .clone();
    let top = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
        .expect("top");
    let sub = [SubPick::Face(top)];
    let sel = HashSet::new();
    let at = |doc, p: Point3| ToolCtx {
        editing: Some(e),
        sub: &sub,
        ..ctx_at(doc, &sel, snap(p, SnapKind::OnFace, Some(e)), false)
    };
    let centre = Point3::new(500.0, 500.0, 1000.0);

    // Rotate: centre, reference, typed angle → rotate_geometry of the face.
    let mut t = ToolState::new(ToolKind::Rotate);
    let doc = s.doc().clone();
    assert!(matches!(t.click(&at(&doc, centre), false), ToolEvent::None));
    t.click(&at(&doc, Point3::new(1000.0, 500.0, 1000.0)), false);
    let c = match t.typed("45", &at(&doc, centre)) {
        Ok(ToolEvent::Commit(AnyCommand::RotateGeometry(c))) => c,
        _ => panic!("not a rotate_geometry commit"),
    };
    assert_eq!(
        (c.element, c.faces.clone(), c.center),
        (e, vec![top], centre)
    );
    assert!(c.vertices.is_empty() && c.edges.is_empty() && c.axis.is_none());
    assert!((c.angle.rad() - 45f64.to_radians()).abs() < 1e-12);
    // The side faces fold with the twisted top; one step.
    let depth = s.undo_depth();
    s.execute(AnyCommand::RotateGeometry(c), &ExecContext::user())
        .expect("a twisted top folds its sides");
    assert_eq!(s.undo_depth(), depth + 1);
    s.undo().expect("undo");

    // Scale: fixed point, reference, typed factor → scale_geometry of the face.
    let mut t = ToolState::new(ToolKind::Scale);
    t.click(&at(&doc, centre), false);
    t.click(&at(&doc, Point3::new(1000.0, 1000.0, 1000.0)), false);
    let c = match t.typed("0.5", &at(&doc, centre)) {
        Ok(ToolEvent::Commit(AnyCommand::ScaleGeometry(c))) => c,
        _ => panic!("not a scale_geometry commit"),
    };
    assert_eq!((c.faces.clone(), c.factor), (vec![top], Some(0.5)));
    s.execute(AnyCommand::ScaleGeometry(c), &ExecContext::user())
        .expect("a smaller top makes a frustum");
    let v = s
        .doc()
        .get(e)
        .and_then(|x| x.geometry())
        .expect("box")
        .volume();
    // Frustum of a 1000 mm square base and a 500 mm square top, 1000 mm high.
    assert!(
        (v - 1000.0 * (1.0e6 + 2.5e5 + 5.0e5) / 3.0).abs() < 1.0,
        "{v}"
    );

    // A click on nothing in editing picks nothing; outside editing the
    // element is rotated whole.
    let empty_sub: [SubPick; 0] = [];
    let mut t = ToolState::new(ToolKind::Rotate);
    let miss = ToolCtx {
        editing: Some(e),
        sub: &empty_sub,
        ..ctx_at(&doc, &sel, snap(centre, SnapKind::Ground, None), false)
    };
    t.click(&miss, false);
    assert!(!t.is_active());
    let mut t = ToolState::new(ToolKind::Rotate);
    let whole = ctx_at(&doc, &sel, snap(centre, SnapKind::OnFace, Some(e)), false);
    t.click(&whole, false);
    t.click(
        &ctx_at(
            &doc,
            &sel,
            snap(
                Point3::new(1000.0, 500.0, 1000.0),
                SnapKind::OnFace,
                Some(e),
            ),
            false,
        ),
        false,
    );
    assert!(matches!(
        t.typed("90", &whole),
        Ok(ToolEvent::Commit(AnyCommand::RotateElements(_)))
    ));
}

#[test]
fn intersect_faces_tool_picks_two_forms_and_imprints_both() {
    use ferro_core::ops::{ExecContext, SequentialIds};
    let mut s = ferro_core::Session::new(Document::new("Imprint"), Box::new(SequentialIds::new(1)))
        .with_kernel(std::sync::Arc::new(ferro_kernel::SolidcoreKernel::new()));
    let mut boxed = |o: [f64; 3]| {
        let args = serde_json::json!({"origin": o, "width": 1000, "depth": 1000, "height": 1000});
        let cmd = AnyCommand::from_tool("create_box", &args).unwrap();
        let out = s.execute(cmd, &ExecContext::user()).unwrap();
        serde_json::from_value::<ElementId>(out.output["element"].clone()).unwrap()
    };
    // Corner cubes: each pokes into the other.
    let (a, b) = (boxed([0.0, 0.0, 0.0]), boxed([500.0, 500.0, 500.0]));
    let faces = |s: &ferro_core::Session, e: ElementId| {
        s.doc()
            .get(e)
            .and_then(|x| x.geometry())
            .map(|g| g.face_ids().count())
            .unwrap_or(0)
    };
    let (fa, fb) = (faces(&s, a), faces(&s, b));
    let sel = HashSet::new();
    let mut t = ToolState::new(ToolKind::IntersectFaces);
    let on = |e| snap(Point3::new(0.0, 0.0, 0.0), SnapKind::OnFace, Some(e));
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &sel, on(a), false), false),
        ToolEvent::None
    ));
    assert!(t.hint().contains("other"));
    // The same Form again restarts with it as the first pick.
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &sel, on(a), false), false),
        ToolEvent::None
    ));
    let ToolEvent::Commit(cmd) = t.click(&ctx_at(s.doc(), &sel, on(b), false), false) else {
        panic!("no command")
    };
    let out = s.execute(cmd, &ExecContext::user()).expect("imprints");
    assert!(faces(&s, a) > fa && faces(&s, b) > fb, "{}", out.output);
    assert_eq!(s.undo_name(), Some("intersect_faces"));
}

#[test]
fn chamfer_edges_tool_picks_edges_then_takes_the_typed_distance() {
    use ferro_core::ops::{ExecContext, SequentialIds};
    let mut s = ferro_core::Session::new(Document::new("Chamfer"), Box::new(SequentialIds::new(1)))
        .with_kernel(std::sync::Arc::new(ferro_kernel::SolidcoreKernel::new()));
    let args =
        serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
    let out = s
        .execute(
            AnyCommand::from_tool("create_box", &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
    let e: ElementId = serde_json::from_value(out.output["element"].clone()).unwrap();
    let sel = HashSet::new();
    let mut t = ToolState::new(ToolKind::ChamferEdges);
    assert!(t.hint().contains("edges"));
    let on = |p: Point3| snap(p, SnapKind::OnEdge, Some(e));
    // Two parallel top edges; the second clicked twice drops and re-adds it.
    let front = Point3::new(500.0, 0.0, 1000.0);
    let back = Point3::new(500.0, 1000.0, 1000.0);
    for p in [front, back, back, back] {
        assert!(matches!(
            t.click(&ctx_at(s.doc(), &sel, on(p), false), false),
            ToolEvent::None
        ));
    }
    assert!(t.is_active() && t.hint().contains("distance"));
    let c = ctx_at(s.doc(), &sel, on(back), false);
    assert_eq!(t.marks(&c).iter().filter(|(_, picked)| *picked).count(), 2);
    let ToolEvent::Commit(cmd) = t.typed("100", &c).expect("typed") else {
        panic!("no command")
    };
    assert!(!t.is_active());
    s.execute(cmd, &ExecContext::user()).expect("chamfers");
    let b = s.doc().get(e).and_then(|x| x.geometry()).expect("body");
    assert_eq!(b.face_count(), 8);
    assert!((b.volume() - (1e9 - 1e7)).abs() < 1.0, "{}", b.volume());
    assert_eq!(s.undo_name(), Some("chamfer_edges"));
    // Typed with nothing picked: a message, nothing committed.
    let mut t = ToolState::new(ToolKind::ChamferEdges);
    assert!(t
        .typed("100", &ctx_at(s.doc(), &sel, on(front), false))
        .is_err());
}

#[test]
fn fillet_edges_tool_shares_the_edge_pick_and_takes_the_typed_radius() {
    use ferro_core::ops::{ExecContext, SequentialIds};
    let mut s = ferro_core::Session::new(Document::new("Fillet"), Box::new(SequentialIds::new(1)))
        .with_kernel(std::sync::Arc::new(ferro_kernel::SolidcoreKernel::new()));
    let args =
        serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
    let out = s
        .execute(
            AnyCommand::from_tool("create_box", &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
    let e: ElementId = serde_json::from_value(out.output["element"].clone()).unwrap();
    let sel = HashSet::new();
    let mut t = ToolState::new(ToolKind::FilletEdges);
    assert!(t.hint().contains("round"));
    let on = snap(Point3::new(500.0, 0.0, 1000.0), SnapKind::OnEdge, Some(e));
    let c = ctx_at(s.doc(), &sel, on, false);
    assert!(matches!(t.click(&c, false), ToolEvent::None));
    assert!(t.hint().contains("radius"));
    let ToolEvent::Commit(cmd) = t.typed("100", &c).expect("typed") else {
        panic!("no command")
    };
    match &cmd {
        AnyCommand::FilletEdges(f) => {
            assert_eq!(f.element, e);
            assert_eq!(f.edges.len(), 1);
            assert!((f.radius.mm() - 100.0).abs() < 1e-9);
        }
        other => panic!("{other:?}"),
    }
    s.execute(cmd, &ExecContext::user()).expect("fillets");
    let b = s.doc().get(e).and_then(|x| x.geometry()).expect("body");
    b.validate_solid().expect("solid");
    // A quarter round of 100 mm takes (1 - pi/4) * 100^2 * 1000 mm3.
    let cut = (1.0 - std::f64::consts::FRAC_PI_4) * 1e4 * 1000.0;
    assert!(
        (b.volume() - (1e9 - cut)).abs() < 0.01 * cut,
        "{}",
        b.volume()
    );
    assert_eq!(s.undo_name(), Some("fillet_edges"));
}

#[test]
fn thicken_faces_tool_picks_faces_then_takes_a_typed_or_dragged_distance() {
    use ferro_core::ops::{ExecContext, SequentialIds};
    let mut s = ferro_core::Session::new(Document::new("Thicken"), Box::new(SequentialIds::new(1)))
        .with_kernel(std::sync::Arc::new(ferro_kernel::SolidcoreKernel::new()));
    let args =
        serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
    let out = s
        .execute(
            AnyCommand::from_tool("create_box", &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
    let e: ElementId = serde_json::from_value(out.output["element"].clone()).unwrap();
    let face = |s: &ferro_core::Session, n: [f64; 3]| {
        let b = s.doc().get(e).and_then(|x| x.geometry()).expect("body");
        b.face_ids()
            .find(|f| {
                b.face_area_vector(*f)
                    .ok()
                    .and_then(|v| v.normalize())
                    .is_some_and(|u| u.as_vec().dot(Vec3::new(n[0], n[1], n[2])) > 0.99)
            })
            .expect("face")
    };
    let on = |p: Point3, f, n: UnitVec3| {
        let mut x = snap(p, SnapKind::OnFace, Some(e));
        x.face = Some(f);
        x.normal = Some(n);
        x
    };
    let volume = |s: &ferro_core::Session| {
        s.doc()
            .get(e)
            .and_then(|x| x.geometry())
            .expect("body")
            .volume()
    };
    let sel = HashSet::new();
    // Typed: the top and, Shift+clicked, the +X side out 200 mm together.
    let (top, side) = (face(&s, [0.0, 0.0, 1.0]), face(&s, [1.0, 0.0, 0.0]));
    let top_at = on(Point3::new(500.0, 500.0, 1000.0), top, UnitVec3::Z);
    let side_at = on(Point3::new(1000.0, 500.0, 500.0), side, UnitVec3::X);
    let mut t = ToolState::new(ToolKind::ThickenFaces);
    assert!(ToolKind::ThickenFaces.stays_active());
    assert!(t.hint().contains("Click a face"));
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &sel, top_at, false), false),
        ToolEvent::None
    ));
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &sel, side_at, false), true),
        ToolEvent::None
    ));
    let c = ctx_at(s.doc(), &sel, side_at, false);
    assert_eq!(t.marks(&c).iter().filter(|(_, picked)| *picked).count(), 2);
    let ToolEvent::Commit(cmd) = t.typed("200", &c).expect("typed") else {
        panic!("no command")
    };
    s.execute(cmd, &ExecContext::user()).expect("thickens");
    assert!(
        (volume(&s) - 1200.0 * 1000.0 * 1200.0).abs() < 1.0,
        "{}",
        volume(&s)
    );
    assert_eq!(s.undo_name(), Some("thicken_faces"));
    s.undo().expect("undo");
    // Dragged: the top picked, the cursor 300 mm below it, a click pushes it in.
    let mut t = ToolState::new(ToolKind::ThickenFaces);
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &sel, top_at, false), false),
        ToolEvent::None
    ));
    let mut c = ctx_at(s.doc(), &sel, top_at, false);
    c.snap = None;
    c.ray = Ray {
        origin: Point3::new(-5000.0, 500.0, 700.0),
        dir: UnitVec3::X,
    };
    assert!(matches!(t.preview(&c), Some(AnyCommand::ThickenFaces(_))));
    let ToolEvent::Commit(cmd) = t.click(&c, false) else {
        panic!("no drag commit")
    };
    s.execute(cmd, &ExecContext::user()).expect("pushes in");
    assert!((volume(&s) - 0.7e9).abs() < 1.0, "{}", volume(&s));
    // Shift+click on a picked face drops it; the empty pick ends.
    let mut t = ToolState::new(ToolKind::ThickenFaces);
    let top_at = on(
        Point3::new(500.0, 500.0, 700.0),
        face(&s, [0.0, 0.0, 1.0]),
        UnitVec3::Z,
    );
    t.click(&ctx_at(s.doc(), &sel, top_at, false), false);
    t.click(&ctx_at(s.doc(), &sel, top_at, false), true);
    assert!(!t.is_active());
}

#[test]
fn follow_me_tool_picks_a_flat_face_then_a_model_curve_or_path_edges() {
    use ferro_core::ops::{ExecContext, SequentialIds};
    let mut s = ferro_core::Session::new(Document::new("Follow"), Box::new(SequentialIds::new(1)))
        .with_kernel(std::sync::Arc::new(ferro_kernel::SolidcoreKernel::new()));
    let run = |s: &mut ferro_core::Session, tool: &str, args: serde_json::Value| -> ElementId {
        let out = s
            .execute(
                AnyCommand::from_tool(tool, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        serde_json::from_value(out.output["element"].clone()).unwrap()
    };
    let e = run(
        &mut s,
        "create_box",
        serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000}),
    );
    let path = run(
        &mut s,
        "create_model_curve",
        serde_json::json!({"curves": [
            {"start": [500, 0, 500], "end": [500, -2000, 500]},
            {"start": [500, -2000, 500], "end": [2500, -2000, 500]}]}),
    );
    let b = s.doc().get(e).and_then(|x| x.geometry()).expect("body");
    let front = b
        .face_ids()
        .find(|f| {
            b.face_area_vector(*f)
                .ok()
                .and_then(|v| v.normalize())
                .is_some_and(|u| u.as_vec().dot(Vec3::new(0.0, -1.0, 0.0)) > 0.99)
        })
        .expect("front face");
    let mut front_at = snap(Point3::new(500.0, 0.0, 500.0), SnapKind::OnFace, Some(e));
    front_at.face = Some(front);
    front_at.normal = Some(-UnitVec3::Y);
    let volume = |s: &ferro_core::Session| {
        s.doc()
            .get(e)
            .and_then(|x| x.geometry())
            .expect("body")
            .volume()
    };
    let sel = HashSet::new();
    // A model curve: the face, then a click on the curve sweeps at once.
    let mut t = ToolState::new(ToolKind::FollowMe);
    assert!(t.hint().contains("flat face"));
    assert!(matches!(
        t.click(&ctx_at(s.doc(), &sel, front_at, false), false),
        ToolEvent::None
    ));
    assert!(t.hint().contains("model curve"));
    let on_curve = snap(
        Point3::new(500.0, -1000.0, 500.0),
        SnapKind::OnEdge,
        Some(path),
    );
    let c = ctx_at(s.doc(), &sel, on_curve, false);
    assert!(matches!(t.preview(&c), Some(AnyCommand::FollowMe(_))));
    let ToolEvent::Commit(cmd) = t.click(&c, false) else {
        panic!("no curve commit")
    };
    s.execute(cmd, &ExecContext::user())
        .expect("follows the curve");
    assert!((volume(&s) - 5.0e9).abs() < 1e3, "{}", volume(&s));
    assert_eq!(s.undo_name(), Some("follow_me"));
    assert!(!t.is_active());
    s.undo().expect("undo");
    // Path edges: the face, an edge clicked twice drops it, then Enter.
    let mut t = ToolState::new(ToolKind::FollowMe);
    t.click(&ctx_at(s.doc(), &sel, front_at, false), false);
    let on_edge = snap(Point3::new(0.0, 500.0, 0.0), SnapKind::OnEdge, Some(e));
    let c = ctx_at(s.doc(), &sel, on_edge, false);
    for _ in 0..3 {
        assert!(matches!(t.click(&c, false), ToolEvent::None));
    }
    assert!(t.hint().contains("Enter"));
    let ToolEvent::Commit(AnyCommand::FollowMe(f)) = t.typed("", &c).expect("enter") else {
        panic!("no edge commit")
    };
    assert!(
        matches!(&f.path, ferro_core::ops::solid_commands::FollowPath::Edges { edges } if edges.len() == 1)
    );
    s.execute(AnyCommand::FollowMe(f), &ExecContext::user())
        .expect("follows its own edge");
    assert!((volume(&s) - 1.0e9).abs() < 1e3, "{}", volume(&s));
    // Enter with no path says what to do.
    let mut t = ToolState::new(ToolKind::FollowMe);
    let c = ctx_at(s.doc(), &sel, front_at, false);
    t.click(&c, false);
    assert!(t.typed("", &c).is_err());
}

#[test]
fn push_pull_amend_keeps_the_committed_push_direction() {
    let (s, e) = box_session();
    let doc = s.doc().clone();
    let body = doc.get(e).and_then(|x| x.geometry()).expect("body");
    let top = body
        .face_ids()
        .find(|f| body.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
        .expect("top");
    let sel = HashSet::new();
    let centre = Point3::new(500.0, 500.0, 1000.0);
    let on_top = SnapResult {
        face: Some(top),
        normal: Some(UnitVec3::Z),
        ..snap(centre, SnapKind::OnFace, Some(e))
    };
    // A horizontal ray at height `z` passes the normal line there (a face
    // snap leaves the ray in charge).
    let ray_at = |z: f64| ToolCtx {
        ray: Ray {
            origin: Point3::new(-5000.0, 500.0, z),
            dir: UnitVec3::X,
        },
        ..ctx_at(&doc, &sel, on_top, false)
    };
    let mut t = ToolState::new(ToolKind::PushPull);
    t.click(&ctx_at(&doc, &sel, on_top, false), false);
    let pushed = match t.click(&ray_at(200.0), false) {
        ToolEvent::Commit(AnyCommand::PushPullFace(c)) => c.distance.mm(),
        _ => panic!("the second click pushes"),
    };
    assert!((pushed + 800.0).abs() < 1e-9);
    t.committed(1);
    // The cursor now sits above the face; the amend still pushes in.
    for (text, want) in [("300", -300.0), ("-300", 300.0)] {
        match t.clone().typed(text, &ray_at(1500.0)) {
            Ok(ToolEvent::Amend(c)) => match *c {
                AnyCommand::PushPullFace(c) => {
                    assert!((c.distance.mm() - want).abs() < 1e-9, "{text}")
                }
                _ => panic!("amends with push_pull_face"),
            },
            _ => panic!("{text} amends the push"),
        }
    }
}
