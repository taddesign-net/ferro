//! Shared helpers for the scenario, stress and fuzz tests (M5-15): drive
//! commands through `AnyCommand::from_tool` + `Session::execute` and check
//! the invariants every command must keep.

use super::*;
use crate::math::{tol, Point3, Vec3};
use crate::model::{Document, ElementBody, ElementId};
use crate::topo::{Body, FaceId};
use serde_json::{json, Value};

pub(super) fn session() -> Session {
    Session::new(
        Document::new("Scenario"),
        Box::new(SequentialIds::new(1_764_000_000_000)),
    )
}

/// A point as tool JSON.
pub(super) fn p(x: f64, y: f64, z: f64) -> Value {
    json!({"x": x, "y": y, "z": z})
}

pub(super) fn try_run(s: &mut Session, tool: &str, args: Value) -> Result<Outcome, Vec<Failure>> {
    match AnyCommand::from_tool(tool, &args) {
        Ok(cmd) => s.execute(cmd, &ExecContext::user()),
        Err(m) => panic!("{tool}: arguments rejected: {m} ({args})"),
    }
}

pub(super) fn run(s: &mut Session, tool: &str, args: Value) -> Outcome {
    match try_run(s, tool, args.clone()) {
        Ok(o) => o,
        Err(f) => panic!("{tool} {args} failed: {f:?}"),
    }
}

pub(super) fn id(o: &Outcome) -> ElementId {
    serde_json::from_value(o.output["element"].clone()).expect("element in output")
}

pub(super) fn face_of(o: &Outcome) -> FaceId {
    serde_json::from_value(o.output["face"].clone()).expect("face in output")
}

pub(super) fn new_face(o: &Outcome) -> FaceId {
    serde_json::from_value(o.output["new_faces"][0].clone()).expect("new face in output")
}

/// The document as JSON text: exact comparison of two versions.
pub(super) fn snapshot(s: &Session) -> String {
    serde_json::to_string(s.doc()).expect("document serialises")
}

pub(super) fn geometry(s: &Session, e: ElementId) -> Body {
    s.doc()
        .get(e)
        .and_then(|x| x.geometry())
        .cloned()
        .unwrap_or_else(|| panic!("{e} has no geometry"))
}

/// Face whose normal is closest to `dir`; ties broken by the largest
/// centroid coordinate along `dir`.
pub(super) fn face_towards(b: &Body, dir: Vec3) -> FaceId {
    let mut best: Option<(f64, FaceId)> = None;
    for f in b.face_ids() {
        let n = b.face_normal(f).expect("normal").as_vec();
        let c = Point3::centroid(&b.face_points(f).expect("points")).expect("centroid");
        let score = (n.dot(dir) * 1000.0).round() * 1e9 + c.to_vec().dot(dir);
        if best.is_none_or(|(s, _)| score > s) {
            best = Some((score, f));
        }
    }
    best.expect("a face").1
}

/// Shortest edge of a body (mm).
pub(super) fn min_edge(b: &Body) -> f64 {
    b.edges()
        .map(|(_, a, c)| a.distance_to(c))
        .fold(f64::INFINITY, f64::min)
}

/// Invariants every committed document keeps: Forms are structurally
/// valid, closed bodies are outward-facing solids, no edge is shorter than
/// `SHORT_CURVE_TOL` (D-06 rule 3), all geometry is inside the 10 km
/// extent (D-05), every relationship row is valid, and in a workshared
/// document exactly the elements that take a user workset have one
/// (ADR 0020 §2.3).
pub(super) fn check_document(doc: &Document) -> Result<(), String> {
    check_document_since(doc, None)
}

/// [`check_document`], skipping the per-element checks of elements that
/// share their storage with `valid` (a document that passed them): they are
/// the identical value, and every element check depends on the element
/// alone. Relationship rows are always checked.
fn check_document_since(doc: &Document, valid: Option<&Document>) -> Result<(), String> {
    check_worksets(doc)?;
    for e in doc.elements() {
        if valid.is_some_and(|v| v.same_element(doc, e.id)) {
            continue;
        }
        check_element(e)?;
    }
    // Every relationship row still links existing elements (ADR 0004 §5).
    for r in doc.relationships() {
        r.validate(doc)
            .map_err(|x| format!("relationship {}: {x}", r.uid))?;
    }
    Ok(())
}

/// Workset assignment (ADR 0020 §2.3), checked on every element: it
/// depends on the document (workshared or not), not on the element alone.
pub(super) fn check_worksets(doc: &Document) -> Result<(), String> {
    use crate::model::workset::takes_user_workset;
    let shared = doc.is_workshared();
    for e in doc.elements() {
        match (shared && takes_user_workset(e), e.workset) {
            (true, None) => return Err(format!("{}: no workset", e.label())),
            (false, Some(w)) => return Err(format!("{}: workset {w} it cannot take", e.label())),
            _ => {}
        }
    }
    Ok(())
}

fn check_element(e: &crate::model::Element) -> Result<(), String> {
    let Some(b) = e.geometry() else {
        return Ok(());
    };
    if b.face_count() == 0 {
        return Ok(());
    }
    b.validate().map_err(|x| format!("{}: {x}", e.label()))?;
    if b.is_closed() {
        b.validate_solid()
            .map_err(|x| format!("{} solid: {x}", e.label()))?;
    }
    let m = min_edge(b);
    if m < tol::SHORT_CURVE_TOL - 1e-9 {
        return Err(format!("{}: edge of {m:.4} mm", e.label()));
    }
    if let Some(bb) = b.bounding_box() {
        let lim = crate::model::EXTENT_LIMIT_MM;
        if [bb.min, bb.max]
            .iter()
            .any(|q| q.x.abs() > lim || q.y.abs() > lim || q.z.abs() > lim)
        {
            return Err(format!("{} outside the extent", e.label()));
        }
    }
    if let ElementBody::Form(_) = e.body {
        // Computed parameters follow the body.
        let has_volume = e.param(crate::model::keys::FORM_VOLUME).is_some();
        if has_volume != b.is_closed() {
            return Err(format!("{}: stale volume parameter", e.label()));
        }
    }
    Ok(())
}

thread_local! {
    /// The last document [`checked`] found valid on this thread. Holding it
    /// keeps its elements alive, so a storage match with it is sound.
    static LAST_VALID: std::cell::RefCell<Option<Document>> =
        const { std::cell::RefCell::new(None) };
}

/// `a` and `b` serialise to the same text ([`snapshot`]). The document
/// serialises field by field and elements in id order, so it is compared
/// the same way: elements that share storage are equal without
/// serialising them, any other element is compared as JSON text.
pub(super) fn same_document(a: &Document, b: &Document) -> bool {
    if a.len() != b.len()
        || a.version() != b.version()
        || a.next_element_id() != b.next_element_id()
    {
        return false;
    }
    let text = |e: Option<&crate::model::Element>| e.map(|e| serde_json::to_string(e).ok());
    let elements = a
        .elements()
        .all(|e| a.same_element(b, e.id) || text(Some(e)) == text(b.get(e.id)));
    let rest = |d: &Document| {
        let rels: Vec<_> = d.relationships().collect();
        serde_json::to_string(&(d.project(), rels)).ok()
    };
    elements && rest(a) == rest(b)
}

/// Execute `tool` and check the outcome contract: success keeps the
/// document invariants; failure returns `ferro.*` error codes and leaves the
/// document, undo stack and journal exactly as they were.
pub(super) fn checked(s: &mut Session, tool: &str, args: Value) -> Result<Outcome, Vec<Failure>> {
    let before = s.doc().clone();
    let journal = s.journal().len();
    let undo = s.undo_name().map(str::to_string);
    let r = try_run(s, tool, args.clone());
    match &r {
        Ok(_) => {
            let r = LAST_VALID.with(|v| check_document_since(s.doc(), v.borrow().as_ref()));
            if let Err(m) = r {
                panic!("{tool} {args} committed an invalid document: {m}");
            }
            LAST_VALID.with(|v| *v.borrow_mut() = Some(s.doc().clone()));
        }
        Err(f) => {
            assert!(!f.is_empty(), "{tool}: empty failure list");
            for x in f {
                assert!(
                    x.code.starts_with("ferro.") && x.code.split('.').count() == 3,
                    "{tool}: bad failure code {:?}",
                    x.code
                );
                assert_eq!(x.severity, Severity::Error);
            }
            if !same_document(s.doc(), &before) {
                assert_eq!(
                    snapshot(s),
                    serde_json::to_string(&before).expect("document serialises"),
                    "{tool} {args}: failure changed the document"
                );
            }
            assert_eq!(s.journal().len(), journal, "{tool}: failure journaled");
            assert_eq!(
                s.undo_name().map(str::to_string),
                undo,
                "{tool}: undo stack"
            );
        }
    }
    r
}

/// Execute and expect a failure with `code` (rollback checked).
pub(super) fn expect_code(s: &mut Session, tool: &str, args: Value, code: &str) {
    match checked(s, tool, args.clone()) {
        Ok(_) => panic!("{tool} {args}: expected {code}, it succeeded"),
        Err(f) => assert_eq!(f[0].code, code, "{tool} {args}: {f:?}"),
    }
}

/// Execute and expect success (invariants checked).
pub(super) fn expect_ok(s: &mut Session, tool: &str, args: Value) -> Outcome {
    match checked(s, tool, args.clone()) {
        Ok(o) => o,
        Err(f) => panic!("{tool} {args}: expected success, got {f:?}"),
    }
}

/// Box `w × d × h` with its corner at `(x, y, z)`.
pub(super) fn boxed(s: &mut Session, o: [f64; 3], w: f64, d: f64, h: f64) -> ElementId {
    id(&run(
        s,
        "create_box",
        json!({"origin": p(o[0], o[1], o[2]), "width": w, "depth": d, "height": h}),
    ))
}

/// Tiny deterministic generator (xorshift64*), no dependencies.
pub(super) struct XorShift(pub(super) u64);

impl XorShift {
    pub(super) fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in `[lo, hi)`.
    pub(super) fn range(&mut self, lo: f64, hi: f64) -> f64 {
        let u = (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64;
        lo + (hi - lo) * u
    }
    pub(super) fn pick(&mut self, n: usize) -> usize {
        (self.next_u64() % n.max(1) as u64) as usize
    }
}

/// A stand-in geometry kernel for scenario sessions (the real one lives in
/// `ferro-kernel`, which core does not depend on): it only answers booleans
/// of operands whose bounding boxes are apart, where the answer is exact
/// (a difference keeps `a`, an intersection is empty). Anything else is
/// `ferro.kernel.unsupported`.
pub(super) struct DisjointKernel;

impl crate::algo::Kernel for DisjointKernel {
    fn name(&self) -> &'static str {
        "disjoint-test"
    }
    /// Stand-in thicken: checks the faces, then splits the top face like
    /// the imprint stand-in.
    fn thicken_faces(
        &self,
        body: &Body,
        faces: &[FaceId],
        _distance: f64,
    ) -> Result<crate::algo::KernelResult, crate::algo::KernelError> {
        use crate::algo::KernelError;
        if let Some(f) = faces.iter().find(|f| body.face(**f).is_err()) {
            return Err(KernelError::new(
                KernelError::FAILED,
                format!("{f:?} is not a face"),
            ));
        }
        Self::across_top(body)
    }
    /// Stand-in Follow Me: a 100 mm cube 1 km out along +x from the path's
    /// start, apart from the Form so the stand-in union takes it.
    fn follow_me(
        &self,
        _profile: &crate::geom::Profile,
        path: &[crate::geom::Curve],
    ) -> Result<crate::algo::KernelResult, crate::algo::KernelError> {
        follow_me_cube(path)
    }
    /// Stand-in fillet: as the stand-in chamfer.
    fn fillet_edges(
        &self,
        body: &Body,
        edges: &[crate::topo::EdgeId],
        radius: f64,
    ) -> Result<crate::algo::KernelResult, crate::algo::KernelError> {
        self.chamfer_edges(body, edges, radius)
    }
    /// Stand-in chamfer: checks the edges, then splits the top face like
    /// the imprint stand-in (the real chamfer is `ferro-kernel`'s).
    fn chamfer_edges(
        &self,
        body: &Body,
        edges: &[crate::topo::EdgeId],
        _distance: f64,
    ) -> Result<crate::algo::KernelResult, crate::algo::KernelError> {
        use crate::algo::KernelError;
        if let Some(e) = edges.iter().find(|e| body.edge_vertices(**e).is_none()) {
            return Err(KernelError::new(
                KernelError::FAILED,
                format!("{e:?} is not an edge"),
            ));
        }
        Self::across_top(body)
    }
    /// Stand-in imprint: a line across the top face of each operand along
    /// its bounding box's middle (the real imprint is `ferro-kernel`'s).
    fn intersect_faces(
        &self,
        a: &Body,
        b: &Body,
    ) -> Result<[crate::algo::KernelResult; 2], crate::algo::KernelError> {
        Ok([Self::across_top(a)?, Self::across_top(b)?])
    }
    fn split(
        &self,
        a: &Body,
        b: &Body,
    ) -> Result<[Option<crate::algo::KernelResult>; 3], crate::algo::KernelError> {
        use crate::algo::{BooleanOp, KernelError};
        if Self::holds(a, b) {
            // a − b is `a` with a void, a ∩ b is `b`, b − a is empty.
            let common = self.boolean(BooleanOp::Intersection, a, b)?;
            return Ok([Some(Self::hollowed(a, b)?), Some(common), None]);
        }
        let piece = |op, x: &Body, y: &Body| match self.boolean(op, x, y) {
            Ok(r) => Ok(Some(r)),
            Err(e) if e.code == KernelError::EMPTY_RESULT => Ok(None),
            Err(e) => Err(e),
        };
        Ok([
            piece(BooleanOp::Difference, a, b)?,
            piece(BooleanOp::Intersection, a, b)?,
            piece(BooleanOp::Difference, b, a)?,
        ])
    }
    fn boolean(
        &self,
        op: crate::algo::BooleanOp,
        a: &Body,
        b: &Body,
    ) -> Result<crate::algo::KernelResult, crate::algo::KernelError> {
        use crate::algo::{BooleanOp, FaceSource, KernelError, KernelResult};
        for x in [a, b] {
            x.validate_solid()
                .map_err(|e| KernelError::new(KernelError::NOT_SOLID, e.to_string()))?;
        }
        let apart = match (a.bounding_box(), b.bounding_box()) {
            (Some(ba), Some(bb)) => !ba.intersects(bb),
            _ => false,
        };
        // A box `a` intersected with a body inside it is that body.
        let inside = match (a.bounding_box(), b.bounding_box()) {
            (Some(ba), Some(bb)) => {
                a.face_count() == 6
                    && ba.min.x <= bb.min.x
                    && ba.min.y <= bb.min.y
                    && ba.min.z <= bb.min.z
                    && ba.max.x >= bb.max.x
                    && ba.max.y >= bb.max.y
                    && ba.max.z >= bb.max.z
            }
            _ => false,
        };
        if op == BooleanOp::Intersection && inside {
            return Ok(KernelResult {
                body: b.clone(),
                faces: b
                    .face_ids()
                    .map(|f| (f, vec![FaceSource::FromB(f)]))
                    .collect(),
                lineage: crate::topo::Lineage {
                    deleted: a.face_ids().collect(),
                    ..Default::default()
                },
            });
        }
        if !apart {
            return Err(KernelError::new(
                KernelError::UNSUPPORTED,
                "the test kernel only handles operands that are apart",
            ));
        }
        match op {
            BooleanOp::Difference => Ok(KernelResult {
                body: a.clone(),
                faces: a
                    .face_ids()
                    .map(|f| (f, vec![FaceSource::FromA(f)]))
                    .collect(),
                lineage: crate::topo::Lineage {
                    kept: a.face_ids().collect(),
                    ..Default::default()
                },
            }),
            BooleanOp::Intersection => Err(KernelError::new(
                KernelError::EMPTY_RESULT,
                "the operands are apart",
            )),
            BooleanOp::Union => {
                // Two shells: `a` with its ids, then `b`'s faces with new ids.
                let mut out = a.clone();
                let map: std::collections::BTreeMap<_, _> =
                    b.vertices().map(|(v, p)| (v, out.add_vertex(p))).collect();
                let mut specs = out.face_specs();
                for sp in b.face_specs() {
                    specs.push(crate::topo::FaceSpec {
                        id: None,
                        outer: sp.outer.iter().map(|v| map[v]).collect(),
                        holes: sp
                            .holes
                            .iter()
                            .map(|h| h.iter().map(|v| map[v]).collect())
                            .collect(),
                        surface: sp.surface,
                        smooth_group: None,
                    });
                }
                let verts = out.vertex_map();
                out.rebuild(verts, specs)
                    .map_err(|e| KernelError::new(KernelError::FAILED, e.to_string()))?;
                Ok(KernelResult {
                    faces: out
                        .face_ids()
                        .map(|f| {
                            let src = if a.face(f).is_ok() {
                                vec![FaceSource::FromA(f)]
                            } else {
                                vec![]
                            };
                            (f, src)
                        })
                        .collect(),
                    lineage: crate::topo::Lineage {
                        kept: a.face_ids().collect(),
                        ..Default::default()
                    },
                    body: out,
                })
            }
        }
    }
}

/// A 100 mm cube 1 km out along +x from the start of `path` (the
/// stand-in Follow Me result).
pub(super) fn follow_me_cube(
    path: &[crate::geom::Curve],
) -> Result<crate::algo::KernelResult, crate::algo::KernelError> {
    use crate::algo::{KernelError, KernelResult};
    let start = path
        .first()
        .map(|c| c.start())
        .ok_or_else(|| KernelError::new(KernelError::FAILED, "no path"))?;
    let (mut body, _) = crate::topo::tests_support::box_body(100.0, 100.0, 100.0);
    body.transform(&crate::math::Transform::translation(
        start + crate::math::Vec3::new(1.0e6, 0.0, 0.0) - Point3::ORIGIN,
    ));
    Ok(KernelResult {
        faces: body.face_ids().map(|f| (f, Vec::new())).collect(),
        lineage: crate::topo::Lineage::default(),
        body,
    })
}

impl DisjointKernel {
    fn across_top(x: &Body) -> Result<crate::algo::KernelResult, crate::algo::KernelError> {
        use crate::algo::{KernelError, KernelResult};
        x.validate_solid()
            .map_err(|e| KernelError::new(KernelError::NOT_SOLID, e.to_string()))?;
        let bb = x
            .bounding_box()
            .ok_or_else(|| KernelError::new(KernelError::NOT_SOLID, "empty"))?;
        let y = (bb.min.y + bb.max.y) * 0.5;
        let line = [
            Point3::new(bb.min.x, y, bb.max.z),
            Point3::new(bb.max.x, y, bb.max.z),
        ];
        for f in x.face_ids() {
            let mut out = x.clone();
            if let Ok((imp, mut lineage)) = crate::algo::imprint_face(&mut out, f, &line, false) {
                lineage.kept = out
                    .face_ids()
                    .filter(|g| !imp.faces[1..].contains(g))
                    .collect();
                return Ok(KernelResult {
                    faces: out.face_ids().map(|g| (g, Vec::new())).collect(),
                    lineage,
                    body: out,
                });
            }
        }
        Err(KernelError::new(
            KernelError::UNSUPPORTED,
            "no flat top face",
        ))
    }
    /// A box `a` with `b` strictly inside it.
    fn holds(a: &Body, b: &Body) -> bool {
        match (a.bounding_box(), b.bounding_box()) {
            (Some(ba), Some(bb)) => {
                a.face_count() == 6
                    && ba.min.x < bb.min.x
                    && ba.min.y < bb.min.y
                    && ba.min.z < bb.min.z
                    && ba.max.x > bb.max.x
                    && ba.max.y > bb.max.y
                    && ba.max.z > bb.max.z
            }
            _ => false,
        }
    }

    /// `a` with `b` as an inner void (`b`'s faces reversed, new ids).
    fn hollowed(a: &Body, b: &Body) -> Result<crate::algo::KernelResult, crate::algo::KernelError> {
        use crate::algo::{FaceSource, KernelError, KernelResult};
        let mut out = a.clone();
        let map: std::collections::BTreeMap<_, _> =
            b.vertices().map(|(v, p)| (v, out.add_vertex(p))).collect();
        let mut specs = out.face_specs();
        for sp in b.face_specs() {
            specs.push(crate::topo::FaceSpec {
                id: None,
                outer: sp.outer.iter().rev().map(|v| map[v]).collect(),
                holes: Vec::new(),
                surface: sp.surface,
                smooth_group: None,
            });
        }
        let verts = out.vertex_map();
        out.rebuild(verts, specs)
            .map_err(|e| KernelError::new(KernelError::FAILED, e.to_string()))?;
        Ok(KernelResult {
            faces: out
                .face_ids()
                .map(|f| {
                    let src = if a.face(f).is_ok() {
                        vec![FaceSource::FromA(f)]
                    } else {
                        vec![]
                    };
                    (f, src)
                })
                .collect(),
            lineage: crate::topo::Lineage {
                kept: a.face_ids().collect(),
                ..Default::default()
            },
            body: out,
        })
    }
}

/// A scenario session with the [`DisjointKernel`].
pub(super) fn kernel_session() -> Session {
    session().with_kernel(std::sync::Arc::new(DisjointKernel))
}
