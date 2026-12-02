//! Sub-element editing (ADR 0030 §2): the vertex, edge and face candidates
//! under the cursor (Tab cycles them), selection by click modifiers, box,
//! Ctrl+A, double- and triple-click, and the marks that highlight them.

use super::{RefMark, SubPick};
use ferro_core::model::{Document, ElementId};
use ferro_core::topo::{Body, EdgeId, FaceId, VertexId};
use ferro_core::Point3;
use ferro_snap::{SnapKind, SnapResult};

/// Points closer than this are the same vertex, mm.
const SAME: f64 = 0.5;

/// How a click changes the sub-selection (ADR 0030 amendment 1 §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubOp {
    /// Click: the pick alone.
    Set,
    /// Ctrl+click: add the pick.
    Add,
    /// Shift+click: add or remove the pick.
    Toggle,
    /// Ctrl+Shift+click: remove the pick.
    Remove,
}

impl SubOp {
    /// The operation for a click with `ctrl` (Cmd on macOS) and `shift` held.
    pub fn from_mods(ctrl: bool, shift: bool) -> SubOp {
        match (ctrl, shift) {
            (false, false) => SubOp::Set,
            (true, false) => SubOp::Add,
            (false, true) => SubOp::Toggle,
            (true, true) => SubOp::Remove,
        }
    }
}

/// Apply `op` with `picks` to the sub-selection `sel`.
pub fn apply(sel: &mut Vec<SubPick>, op: SubOp, picks: &[SubPick]) {
    match op {
        SubOp::Set => {
            sel.clear();
            sel.extend_from_slice(picks);
        }
        SubOp::Add => {
            for p in picks {
                if !sel.contains(p) {
                    sel.push(*p);
                }
            }
        }
        SubOp::Toggle => {
            for p in picks {
                match sel.iter().position(|x| x == p) {
                    Some(i) => {
                        sel.remove(i);
                    }
                    None => sel.push(*p),
                }
            }
        }
        SubOp::Remove => sel.retain(|x| !picks.contains(x)),
    }
}

fn body(doc: &Document, element: ElementId) -> Option<&Body> {
    doc.get(element)?.geometry()
}

/// The vertex of `b` at `p`, if any.
fn vertex_at(b: &Body, p: Point3) -> Option<VertexId> {
    b.vertices()
        .find(|(_, q)| q.distance_to(p) <= SAME)
        .map(|(v, _)| v)
}

/// Distance from `p` to the segment `a`–`b`, mm.
fn to_segment(p: Point3, a: Point3, b: Point3) -> f64 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    (a + ab * t).distance_to(p)
}

/// The ends of edge `e` of `b`.
fn edge_ends(b: &Body, e: EdgeId) -> Option<(Point3, Point3)> {
    b.edges()
        .find(|(id, _, _)| *id == e)
        .map(|(_, a, z)| (a, z))
}

/// The edges of face `f` (its outer loop and holes), by their end points.
pub fn face_edges(b: &Body, f: FaceId) -> Vec<EdgeId> {
    let Ok(face) = b.face(f) else {
        return Vec::new();
    };
    let mut segs = Vec::new();
    for l in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
        let pts = b.loop_points(l);
        for i in 0..pts.len() {
            segs.push((pts[i], pts[(i + 1) % pts.len()]));
        }
    }
    let same = |p: Point3, q: Point3| p.distance_to(q) <= SAME;
    b.edges()
        .filter(|(_, a, z)| {
            segs.iter()
                .any(|(p, q)| (same(*a, *p) && same(*z, *q)) || (same(*a, *q) && same(*z, *p)))
        })
        .map(|(e, _, _)| e)
        .collect()
}

/// The faces that have edge `e`.
fn edge_faces(b: &Body, e: EdgeId) -> Vec<FaceId> {
    b.face_ids()
        .filter(|f| face_edges(b, *f).contains(&e))
        .collect()
}

/// The sub-element candidates under the snap, in Tab order (ADR 0030 §2):
/// the default pick first (vertex, else edge, else face), then the face →
/// its nearest edge → that edge's nearest vertex cycle from there.
pub fn candidates(doc: &Document, element: ElementId, s: &SnapResult) -> Vec<SubPick> {
    if s.element != Some(element) {
        return Vec::new();
    }
    let Some(b) = body(doc, element) else {
        return Vec::new();
    };
    let p = s.point;
    let nearest_edge = |es: &[EdgeId]| {
        es.iter()
            .filter_map(|e| edge_ends(b, *e).map(|(a, z)| (*e, to_segment(p, a, z))))
            .min_by(|x, y| x.1.total_cmp(&y.1))
            .map(|x| x.0)
    };
    let nearest_vertex = |e: EdgeId| {
        let (a, z) = edge_ends(b, e)?;
        vertex_at(
            b,
            if a.distance_to(p) <= z.distance_to(p) {
                a
            } else {
                z
            },
        )
    };
    let on_vertex = matches!(s.kind, SnapKind::Endpoint)
        .then(|| vertex_at(b, p))
        .flatten();
    // A vertex inside a curve edge (between two facets of one arc) is not
    // a corner: it picks the arc.
    let inside_curve = on_vertex.and_then(|v| {
        let q = b.point(v)?;
        let at: Vec<EdgeId> = b
            .edges()
            .filter(|(_, a, z)| a.distance_to(q) <= SAME || z.distance_to(q) <= SAME)
            .map(|(e, _, _)| e)
            .collect();
        let c = b.curve_edge_of(*at.first()?)?;
        let ends = b.curve_edge_vertices(c)?;
        let interior = at.len() == 2
            && at.iter().all(|e| b.curve_edge_of(*e) == Some(c))
            && ends.first() != Some(&v)
            && ends.last() != Some(&v);
        interior.then_some(at[0])
    });
    let on_vertex = if inside_curve.is_some() {
        None
    } else {
        on_vertex
    };
    let on_edge = || {
        b.edges()
            .filter(|(_, a, z)| to_segment(p, *a, *z) <= SAME)
            .map(|(e, _, _)| e)
            .next()
    };
    let face = s.face.or_else(|| {
        let e = on_edge()?;
        edge_faces(b, e).into_iter().next()
    });
    let mut cycle = Vec::new();
    if let Some(f) = face {
        cycle.push(SubPick::Face(f));
        if let Some(e) = nearest_edge(&face_edges(b, f)) {
            cycle.push(SubPick::Edge(e));
            if let Some(v) = nearest_vertex(e) {
                cycle.push(SubPick::Vertex(v));
            }
        }
    } else if let Some(e) = on_edge() {
        cycle.push(SubPick::Edge(e));
        if let Some(v) = nearest_vertex(e) {
            cycle.push(SubPick::Vertex(v));
        }
    }
    let first = match (on_vertex, s.kind) {
        _ if inside_curve.is_some() => inside_curve.map(SubPick::Edge),
        (Some(v), _) => Some(SubPick::Vertex(v)),
        (None, SnapKind::OnEdge | SnapKind::Midpoint) => on_edge().map(SubPick::Edge),
        _ => None,
    };
    if let Some(f) = first {
        if !cycle.contains(&f) {
            cycle.insert(0, f);
        } else if let Some(i) = cycle.iter().position(|x| *x == f) {
            cycle.rotate_left(i);
        }
    }
    cycle
}

/// A face and its edges (double-click, SketchUp).
pub fn face_with_edges(doc: &Document, element: ElementId, f: FaceId) -> Vec<SubPick> {
    let Some(b) = body(doc, element) else {
        return Vec::new();
    };
    std::iter::once(SubPick::Face(f))
        .chain(face_edges(b, f).into_iter().map(SubPick::Edge))
        .collect()
}

/// Every face and edge of the element (Ctrl+A, triple-click: one body is
/// all connected).
pub fn all(doc: &Document, element: ElementId) -> Vec<SubPick> {
    let Some(b) = body(doc, element) else {
        return Vec::new();
    };
    b.face_ids()
        .map(SubPick::Face)
        .chain(b.edges().map(|(e, _, _)| SubPick::Edge(e)))
        .collect()
}

/// A sub-element kind for select by type in editing (ADR 0030 amendment 3 §10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubKind {
    Face,
    Edge,
    Corner,
}

impl SubKind {
    /// Whether `p` is of this kind.
    pub fn has(self, p: SubPick) -> bool {
        matches!(
            (self, p),
            (SubKind::Face, SubPick::Face(_))
                | (SubKind::Edge, SubPick::Edge(_))
                | (SubKind::Corner, SubPick::Vertex(_))
        )
    }
    /// The plural for menus and messages ("faces").
    pub fn plural(self) -> &'static str {
        match self {
            SubKind::Face => "faces",
            SubKind::Edge => "edges",
            SubKind::Corner => "corners",
        }
    }
}

/// The corners of edge `e` of `b`.
fn edge_corners(b: &Body, e: EdgeId) -> Vec<VertexId> {
    b.edge_vertices(e)
        .map(|(a, z)| vec![a, z])
        .unwrap_or_default()
}

/// Select by type in editing: with nothing sub-selected, every `kind` of the
/// element; with some of `kind` sub-selected, only those; otherwise the
/// `kind` touching the sub-selection (a face's edges and corners, an edge's
/// corners and faces, the edges and faces at a corner).
pub fn of_kind(doc: &Document, element: ElementId, sel: &[SubPick], kind: SubKind) -> Vec<SubPick> {
    let Some(b) = body(doc, element) else {
        return Vec::new();
    };
    let every: Vec<SubPick> = match kind {
        SubKind::Face => b.face_ids().map(SubPick::Face).collect(),
        SubKind::Edge => b.edges().map(|(e, _, _)| SubPick::Edge(e)).collect(),
        SubKind::Corner => b.vertices().map(|(v, _)| SubPick::Vertex(v)).collect(),
    };
    if sel.is_empty() {
        return every;
    }
    let kept: Vec<SubPick> = sel.iter().copied().filter(|p| kind.has(*p)).collect();
    if !kept.is_empty() {
        return kept;
    }
    let corners_of = |p: &SubPick| -> Vec<VertexId> {
        match p {
            SubPick::Face(f) => face_edges(b, *f)
                .into_iter()
                .flat_map(|e| edge_corners(b, e))
                .collect(),
            SubPick::Edge(e) => edge_corners(b, *e),
            SubPick::Vertex(v) => vec![*v],
        }
    };
    let edges_of = |p: &SubPick| -> Vec<EdgeId> {
        match p {
            SubPick::Face(f) => face_edges(b, *f),
            SubPick::Edge(e) => vec![*e],
            SubPick::Vertex(v) => b
                .edges()
                .map(|(e, _, _)| e)
                .filter(|e| edge_corners(b, *e).contains(v))
                .collect(),
        }
    };
    let touching = |q: &SubPick| -> bool {
        sel.iter().any(|p| match (p, q) {
            (_, SubPick::Vertex(v)) => corners_of(p).contains(v),
            (_, SubPick::Edge(e)) => edges_of(p).contains(e),
            (SubPick::Face(f), SubPick::Face(g)) => f == g,
            (_, SubPick::Face(g)) => {
                let fe = face_edges(b, *g);
                edges_of(p).iter().any(|e| fe.contains(e))
            }
        })
    };
    every.into_iter().filter(|q| touching(q)).collect()
}

/// The faces and edges in a selection box: `inside` tells whether a model
/// point projects into it. A window (`window`) takes what lies wholly
/// inside, a crossing what has any point inside.
pub fn in_box(
    doc: &Document,
    element: ElementId,
    inside: impl Fn(Point3) -> bool,
    window: bool,
) -> Vec<SubPick> {
    let Some(b) = body(doc, element) else {
        return Vec::new();
    };
    let take = |pts: &[Point3]| {
        if window {
            !pts.is_empty() && pts.iter().all(|p| inside(*p))
        } else {
            pts.iter().any(|p| inside(*p))
        }
    };
    let mut v: Vec<SubPick> = b
        .face_ids()
        .filter(|f| b.face_points(*f).is_ok_and(|pts| take(&pts)))
        .map(SubPick::Face)
        .collect();
    v.extend(
        b.edges()
            .filter(|(_, a, z)| take(&[*a, *z]))
            .map(|(e, _, _)| SubPick::Edge(e)),
    );
    v
}

/// The picks with every edge of a curve edge whose facet was picked: an
/// arc is one edge for selection (ADR 0030 §5, amendment 2).
pub fn expand(doc: &Document, element: ElementId, picks: &[SubPick]) -> Vec<SubPick> {
    let Some(b) = body(doc, element) else {
        return picks.to_vec();
    };
    let mut out = Vec::new();
    for p in picks {
        let run = match p {
            SubPick::Edge(e) => b
                .curve_edge_of(*e)
                .and_then(|c| b.curve_edge(c).ok())
                .map(|c| c.edges.clone()),
            _ => None,
        };
        match run {
            Some(edges) => {
                for e in edges {
                    if !out.contains(&SubPick::Edge(e)) {
                        out.push(SubPick::Edge(e));
                    }
                }
            }
            None if !out.contains(p) => out.push(*p),
            None => {}
        }
    }
    out
}

/// What to highlight for sub-element `p`: every facet of its curve edge.
pub fn marks(doc: &Document, element: ElementId, p: SubPick) -> Vec<RefMark> {
    expand(doc, element, &[p])
        .into_iter()
        .filter_map(|q| mark(doc, element, q))
        .collect()
}

/// What to highlight for sub-element `p`.
pub fn mark(doc: &Document, element: ElementId, p: SubPick) -> Option<RefMark> {
    let b = body(doc, element)?;
    match p {
        SubPick::Face(f) => b.face(f).ok().map(|_| RefMark::Face(element, f)),
        SubPick::Edge(e) => edge_ends(b, e).map(|(a, z)| RefMark::Edge(a, z)),
        SubPick::Vertex(v) => b.point(v).map(RefMark::Point),
    }
}

/// The name of a candidate for the status bar: "Arc" for a facet of a
/// curve edge.
pub fn name_in(doc: &Document, element: ElementId, p: SubPick) -> &'static str {
    match (p, body(doc, element)) {
        (SubPick::Edge(e), Some(b)) if b.curve_edge_of(e).is_some() => "Arc",
        _ => name(p),
    }
}

/// The name of a candidate for the status bar.
pub fn name(p: SubPick) -> &'static str {
    match p {
        SubPick::Face(_) => "Face",
        SubPick::Edge(_) => "Edge",
        SubPick::Vertex(_) => "Corner",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{ExecContext, SequentialIds};
    use ferro_core::{AnyCommand, Session, UnitVec3};

    fn boxed() -> (Session, ElementId) {
        let mut s = Session::new(Document::new("Sub"), Box::new(SequentialIds::new(1)));
        let args =
            serde_json::json!({"origin": [0, 0, 0], "width": 1000, "depth": 1000, "height": 1000});
        let o = s
            .execute(
                AnyCommand::from_tool("create_box", &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        let id = serde_json::from_value(o.output["element"].clone()).unwrap();
        (s, id)
    }

    fn top(doc: &Document, e: ElementId) -> FaceId {
        let b = body(doc, e).unwrap();
        b.face_ids()
            .find(|f| b.face_normal(*f).is_ok_and(|n| n.as_vec().z > 0.9))
            .unwrap()
    }

    fn snap(e: ElementId, p: Point3, kind: SnapKind, face: Option<FaceId>) -> SnapResult {
        SnapResult {
            point: p,
            kind,
            element: Some(e),
            face,
            normal: face.map(|_| UnitVec3::Z),
            edge_dir: None,
        }
    }

    #[test]
    fn a_face_cycles_to_its_nearest_edge_then_that_edges_nearest_corner() {
        let (s, e) = boxed();
        let doc = s.doc();
        let f = top(doc, e);
        let c = candidates(
            doc,
            e,
            &snap(
                e,
                Point3::new(900.0, 600.0, 1000.0),
                SnapKind::OnFace,
                Some(f),
            ),
        );
        assert_eq!(c.len(), 3, "{c:?}");
        assert_eq!(c[0], SubPick::Face(f));
        let b = body(doc, e).unwrap();
        let SubPick::Edge(edge) = c[1] else {
            panic!("{c:?}")
        };
        let (a, z) = edge_ends(b, edge).unwrap();
        assert!(
            (a.x - 1000.0).abs() < 1e-9 && (z.x - 1000.0).abs() < 1e-9,
            "the x = 1000 edge"
        );
        let SubPick::Vertex(v) = c[2] else {
            panic!("{c:?}")
        };
        let q = b.point(v).unwrap();
        assert!(
            q.distance_to(Point3::new(1000.0, 1000.0, 1000.0)) < 1e-9,
            "{q:?}"
        );
    }

    #[test]
    fn a_corner_snap_starts_on_the_corner_and_an_edge_snap_on_the_edge() {
        let (s, e) = boxed();
        let doc = s.doc();
        let corner = Point3::new(1000.0, 1000.0, 1000.0);
        let c = candidates(doc, e, &snap(e, corner, SnapKind::Endpoint, None));
        assert!(matches!(c[0], SubPick::Vertex(_)), "{c:?}");
        assert!(c.iter().any(|x| matches!(x, SubPick::Face(_))));
        let c = candidates(
            doc,
            e,
            &snap(e, Point3::new(500.0, 0.0, 1000.0), SnapKind::Midpoint, None),
        );
        assert!(matches!(c[0], SubPick::Edge(_)), "{c:?}");
        assert_eq!(c.len(), 3);
    }

    #[test]
    fn another_element_or_nothing_gives_no_candidates() {
        let (s, e) = boxed();
        let mut sn = snap(e, Point3::new(0.0, 0.0, 0.0), SnapKind::Ground, None);
        sn.element = Some(ElementId(999));
        assert!(candidates(s.doc(), e, &sn).is_empty());
        sn.element = Some(e);
        sn.point = Point3::new(5000.0, 5000.0, 5000.0);
        assert!(
            candidates(s.doc(), e, &sn).is_empty(),
            "far from every edge, no face"
        );
    }

    #[test]
    fn click_modifiers_set_add_toggle_and_remove() {
        let (a, b, c) = (
            SubPick::Face(FaceId(1)),
            SubPick::Edge(EdgeId(2)),
            SubPick::Vertex(VertexId(3)),
        );
        let mut sel = vec![];
        apply(&mut sel, SubOp::from_mods(false, false), &[a]);
        apply(&mut sel, SubOp::from_mods(true, false), &[b]);
        apply(&mut sel, SubOp::from_mods(true, false), &[b]);
        assert_eq!(sel, [a, b], "Ctrl adds once");
        apply(&mut sel, SubOp::from_mods(false, true), &[a, c]);
        assert_eq!(sel, [b, c], "Shift toggles");
        apply(&mut sel, SubOp::from_mods(true, true), &[c]);
        assert_eq!(sel, [b], "Ctrl+Shift removes");
        apply(&mut sel, SubOp::Set, &[a]);
        assert_eq!(sel, [a]);
    }

    #[test]
    fn a_top_face_has_four_edges_and_a_box_twelve() {
        let (s, e) = boxed();
        let doc = s.doc();
        let f = top(doc, e);
        assert_eq!(face_with_edges(doc, e, f).len(), 5);
        let everything = all(doc, e);
        assert_eq!(
            everything
                .iter()
                .filter(|x| matches!(x, SubPick::Face(_)))
                .count(),
            6
        );
        assert_eq!(
            everything
                .iter()
                .filter(|x| matches!(x, SubPick::Edge(_)))
                .count(),
            12
        );
    }

    #[test]
    fn a_window_takes_what_is_inside_and_a_crossing_what_it_touches() {
        let (s, e) = boxed();
        let doc = s.doc();
        let top_half = |p: Point3| p.z > 999.0;
        let w = in_box(doc, e, top_half, true);
        assert_eq!(
            w.iter().filter(|x| matches!(x, SubPick::Face(_))).count(),
            1,
            "the top face"
        );
        assert_eq!(
            w.iter().filter(|x| matches!(x, SubPick::Edge(_))).count(),
            4
        );
        let c = in_box(doc, e, top_half, false);
        assert_eq!(
            c.iter().filter(|x| matches!(x, SubPick::Face(_))).count(),
            5,
            "all but the bottom"
        );
        assert!(in_box(doc, e, |_| false, false).is_empty());
    }

    #[test]
    fn marks_follow_the_sub_element_kind() {
        let (s, e) = boxed();
        let doc = s.doc();
        let f = top(doc, e);
        assert!(matches!(
            mark(doc, e, SubPick::Face(f)),
            Some(RefMark::Face(_, _))
        ));
        let c = candidates(
            doc,
            e,
            &snap(
                e,
                Point3::new(900.0, 600.0, 1000.0),
                SnapKind::OnFace,
                Some(f),
            ),
        );
        assert!(matches!(mark(doc, e, c[1]), Some(RefMark::Edge(_, _))));
        assert!(matches!(mark(doc, e, c[2]), Some(RefMark::Point(_))));
        assert_eq!(name(c[2]), "Corner");
    }

    #[test]
    fn select_by_type_takes_all_keeps_or_touches() {
        let (s, e) = boxed();
        let doc = s.doc();
        let count = |v: &[SubPick], k: SubKind| v.iter().filter(|p| k.has(**p)).count();
        // Nothing sub-selected: every face, edge or corner of the box.
        for (k, n) in [
            (SubKind::Face, 6),
            (SubKind::Edge, 12),
            (SubKind::Corner, 8),
        ] {
            let v = of_kind(doc, e, &[], k);
            assert_eq!((v.len(), count(&v, k)), (n, n), "{k:?}");
        }
        // The top with its edges: only its face, or only its 4 edges.
        let f = top(doc, e);
        let sel = face_with_edges(doc, e, f);
        assert_eq!(of_kind(doc, e, &sel, SubKind::Face), vec![SubPick::Face(f)]);
        assert_eq!(of_kind(doc, e, &sel, SubKind::Edge).len(), 4);
        // The top alone: its 4 edges and its 4 corners, all at z = 1000.
        let b = body(doc, e).unwrap();
        let only = [SubPick::Face(f)];
        assert_eq!(of_kind(doc, e, &only, SubKind::Edge).len(), 4);
        let c = of_kind(doc, e, &only, SubKind::Corner);
        assert_eq!(c.len(), 4);
        for p in &c {
            let SubPick::Vertex(v) = p else {
                panic!("{p:?}")
            };
            assert!((b.point(*v).unwrap().z - 1000.0).abs() < 1e-9);
        }
        // One corner: its 3 edges and 3 faces.
        let one = [c[0]];
        assert_eq!(of_kind(doc, e, &one, SubKind::Edge).len(), 3);
        assert_eq!(of_kind(doc, e, &one, SubKind::Face).len(), 3);
        // One edge: its 2 faces and 2 corners.
        let SubPick::Edge(edge) = of_kind(doc, e, &only, SubKind::Edge)[0] else {
            panic!()
        };
        let one = [SubPick::Edge(edge)];
        assert_eq!(of_kind(doc, e, &one, SubKind::Face).len(), 2);
        assert_eq!(of_kind(doc, e, &one, SubKind::Corner).len(), 2);
        // Degenerate: an element without a body gives nothing.
        assert!(of_kind(doc, ElementId(999), &[], SubKind::Face).is_empty());
    }
}
