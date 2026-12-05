//! Inference engine (D-60): finds the point the user means under the cursor.
//!
//! Priority (Foundation Spec D-60): points (endpoint, origin,
//! intersection; then midpoint, centre, quadrant, knot; then tangent and
//! perpendicular foot from the anchor) > edges > axis directions from the
//! anchor > faces > ground / work plane. Model curves (ADR 0014 §8.6)
//! snap through [`curves`]; `ReferenceLine` / `ReferencePoint`
//! (ADR 0003 §1.3) snap like edges and points. The axis directions follow
//! the active view's axis frame ([`frame`]).
//! Snap tolerance is in **screen pixels** and never mixed with kernel
//! tolerances (D-06). Pure and deterministic; AI tools can use it too.

pub mod connector;
pub mod curves;
pub mod draw_plane;
pub mod frame;
pub mod level_infer;
pub mod vcb;

pub use curves::SnapCurve;

use ferro_core::algo::body_mesh;
use ferro_core::geom::{Plane, TessellationSpec};
use ferro_core::model::{Document, ElementBody, ElementId};
use ferro_core::topo::FaceId;
use ferro_core::{Point3, UnitVec3, Vec3};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    /// The model axis (red X, green Y, blue Z).
    pub fn dir(self) -> UnitVec3 {
        match self {
            Axis::X => UnitVec3::X,
            Axis::Y => UnitVec3::Y,
            Axis::Z => UnitVec3::Z,
        }
    }
    /// The axis of `frame` (its X, Y, normal), or the model axis without one.
    pub fn dir_in(self, frame: Option<&Plane>) -> UnitVec3 {
        match (self, frame) {
            (Axis::X, Some(f)) => f.x_axis(),
            (Axis::Y, Some(f)) => f.y_axis(),
            (Axis::Z, Some(f)) => f.normal(),
            (a, None) => a.dir(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SnapKind {
    Endpoint,
    Origin,
    Midpoint,
    OnEdge,
    OnAxis(Axis),
    /// On the line from the anchor parallel to the reference edge.
    Parallel,
    /// On the horizontal line from the anchor perpendicular to the
    /// reference edge.
    Perpendicular,
    OnFace,
    Ground,
    /// Where two edges or curves cross, also where they only appear to
    /// cross on screen (the point on the nearer one).
    Intersection,
    /// Centre of an arc or circle.
    Center,
    /// A quadrant point of an arc or circle (its plane's ±X / ±Y).
    Quadrant,
    /// An inner knot of a NURBS curve.
    Knot,
    /// Where the line from the anchor touches a curve.
    Tangent,
    /// Foot of the perpendicular from the anchor onto a curve.
    PerpendicularFoot,
    /// A `ReferencePoint`.
    ReferencePoint,
    /// On a `ReferenceLine` (infinite).
    OnReferenceLine,
}

impl SnapKind {
    /// Label shown next to the cursor (SketchUp style).
    pub fn label(self) -> &'static str {
        match self {
            SnapKind::Endpoint => "Endpoint",
            SnapKind::Origin => "Origin",
            SnapKind::Midpoint => "Midpoint",
            SnapKind::OnEdge => "On Edge",
            SnapKind::OnAxis(Axis::X) => "On Red Axis",
            SnapKind::OnAxis(Axis::Y) => "On Green Axis",
            SnapKind::OnAxis(Axis::Z) => "On Blue Axis",
            SnapKind::Parallel => "Parallel to Edge",
            SnapKind::Perpendicular => "Perpendicular to Edge",
            SnapKind::OnFace => "On Face",
            SnapKind::Ground => "On Ground",
            SnapKind::Intersection => "Intersection",
            SnapKind::Center => "Center",
            SnapKind::Quadrant => "Quadrant",
            SnapKind::Knot => "Knot",
            SnapKind::Tangent => "Tangent",
            SnapKind::PerpendicularFoot => "Perpendicular",
            SnapKind::ReferencePoint => "Reference Point",
            SnapKind::OnReferenceLine => "On Reference Line",
        }
    }
    /// Lower wins (D-60; the curve kinds' rank is recorded in
    /// `docs/tools/curve-snaps.md`).
    fn rank(self) -> u8 {
        match self {
            SnapKind::Endpoint
            | SnapKind::Origin
            | SnapKind::Intersection
            | SnapKind::ReferencePoint => 0,
            SnapKind::Midpoint | SnapKind::Center | SnapKind::Quadrant | SnapKind::Knot => 1,
            SnapKind::Tangent | SnapKind::PerpendicularFoot => 2,
            SnapKind::OnEdge | SnapKind::OnReferenceLine => 3,
            SnapKind::OnAxis(_) | SnapKind::Parallel | SnapKind::Perpendicular => 4,
            SnapKind::OnFace => 5,
            SnapKind::Ground => 6,
        }
    }
    /// Whether a tool uses the snapped point as it is (every kind but
    /// faces and the ground).
    pub fn is_point(self) -> bool {
        !matches!(self, SnapKind::OnFace | SnapKind::Ground)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SnapResult {
    pub point: Point3,
    pub kind: SnapKind,
    pub element: Option<ElementId>,
    pub face: Option<FaceId>,
    /// Normal of the face under the cursor, when there is one.
    pub normal: Option<UnitVec3>,
    /// Direction of the edge snapped to (on-edge and midpoint snaps): the
    /// app keeps it as the reference for parallel / perpendicular inference.
    pub edge_dir: Option<UnitVec3>,
}

/// A picking ray in model space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ray {
    pub origin: Point3,
    pub dir: UnitVec3,
}

impl Ray {
    pub fn at(&self, t: f64) -> Point3 {
        self.origin + self.dir * t
    }
    /// Parameter of the point on the ray closest to `p`.
    pub fn param_of(&self, p: Point3) -> f64 {
        (p - self.origin).dot(self.dir.as_vec())
    }
}

/// Maps model points to screen pixels (supplied by the viewport camera).
pub trait Projector {
    fn project(&self, p: Point3) -> Option<[f32; 2]>;
}

#[derive(Debug, Clone)]
pub struct SnapPoint {
    pub point: Point3,
    pub kind: SnapKind,
    pub element: Option<ElementId>,
    /// For midpoints: the direction of their edge.
    pub edge_dir: Option<UnitVec3>,
}

#[derive(Debug, Clone)]
pub struct SnapEdge {
    pub a: Point3,
    pub b: Point3,
    pub element: ElementId,
}

#[derive(Debug, Clone)]
pub struct SnapTriangle {
    pub tri: [Point3; 3],
    pub element: ElementId,
    pub face: FaceId,
    pub normal: UnitVec3,
}

/// An infinite line through `origin` along `dir`: a `ReferenceLine`, or a
/// `ReferencePlane`'s drawn line.
#[derive(Debug, Clone)]
pub struct SnapLine {
    pub origin: Point3,
    pub dir: UnitVec3,
    pub element: ElementId,
}

/// Snappable geometry extracted from a document.
#[derive(Debug, Clone, Default)]
pub struct SnapScene {
    pub points: Vec<SnapPoint>,
    pub edges: Vec<SnapEdge>,
    pub triangles: Vec<SnapTriangle>,
    /// Exact model curves, for tangent and perpendicular snaps.
    pub curves: Vec<SnapCurve>,
    /// Reference lines.
    pub lines: Vec<SnapLine>,
    /// The element being edited when the scene was built: its hidden
    /// edges are targets (ADR 0030 amendment 4 §4).
    pub editing: Option<ElementId>,
}

impl SnapScene {
    /// Build from every element with geometry and every model curve except
    /// `exclude` (e.g. the element being moved), with nothing edited: hidden
    /// edges are not targets. A model curve gives its points
    /// ([`curves::curve_points`]), its display-preset segments as edges and
    /// its exact curves.
    pub fn from_document(doc: &Document, exclude: &[ElementId]) -> SnapScene {
        SnapScene::from_document_editing(doc, exclude, None)
    }

    /// [`SnapScene::from_document`] while `editing` is edited: the hidden
    /// edges of that element are targets too, as it draws them.
    pub fn from_document_editing(
        doc: &Document,
        exclude: &[ElementId],
        editing: Option<ElementId>,
    ) -> SnapScene {
        let mut s = SnapScene {
            editing,
            ..SnapScene::default()
        };
        s.points.push(SnapPoint {
            point: Point3::ORIGIN,
            kind: SnapKind::Origin,
            element: None,
            edge_dir: None,
        });
        for e in doc.elements() {
            if exclude.contains(&e.id) {
                continue;
            }
            match &e.body {
                ElementBody::ModelCurve(m) => {
                    s.add_curves(m.curves(), e.id);
                    continue;
                }
                ElementBody::ReferenceLine(l) => {
                    if let Some(dir) = l.direction.normalize() {
                        s.lines.push(SnapLine {
                            origin: l.origin,
                            dir,
                            element: e.id,
                        });
                    }
                    continue;
                }
                ElementBody::ReferencePlane(r) => {
                    s.add_reference_plane(r, e.id);
                    continue;
                }
                ElementBody::ReferencePoint(r) => {
                    s.points.push(SnapPoint {
                        point: r.point,
                        kind: SnapKind::ReferencePoint,
                        element: Some(e.id),
                        edge_dir: None,
                    });
                    continue;
                }
                _ => {}
            }
            let Some(g) = e.geometry() else { continue };
            for (_, p) in g.vertices() {
                s.points.push(SnapPoint {
                    point: p,
                    kind: SnapKind::Endpoint,
                    element: Some(e.id),
                    edge_dir: None,
                });
            }
            for (id, a, b) in g.edges() {
                if g.is_hidden(id) && editing != Some(e.id) {
                    continue;
                }
                s.points.push(SnapPoint {
                    point: Point3::midpoint(a, b),
                    kind: SnapKind::Midpoint,
                    element: Some(e.id),
                    edge_dir: (b - a).normalize(),
                });
                s.edges.push(SnapEdge {
                    a,
                    b,
                    element: e.id,
                });
            }
            if let Ok(m) = body_mesh(g) {
                for (k, t) in m.indices.iter().enumerate() {
                    let tri = t.map(|i| m.positions[i as usize]);
                    let face = m.triangle_faces[k];
                    let normal = g.face_normal(face).unwrap_or(UnitVec3::Z);
                    s.triangles.push(SnapTriangle {
                        tri,
                        element: e.id,
                        face,
                        normal,
                    });
                }
            }
        }
        s
    }

    /// Add a reference plane of `element`: its line along `x_dir` through
    /// its origin (the line it was drawn on, infinite) and the edges of its
    /// drawn rectangle.
    pub fn add_reference_plane(
        &mut self,
        r: &ferro_core::model::ReferencePlane,
        element: ElementId,
    ) {
        if let Some(dir) = r.x_dir.normalize() {
            self.lines.push(SnapLine {
                origin: r.origin,
                dir,
                element,
            });
        }
        if let Some(c) = r.corners() {
            for k in 0..4 {
                self.edges.push(SnapEdge {
                    a: c[k],
                    b: c[(k + 1) % 4],
                    element,
                });
            }
        }
    }

    /// Add the curves of one model curve chain of `element`.
    pub fn add_curves(&mut self, cs: &[ferro_core::geom::Curve], element: ElementId) {
        for c in cs {
            self.points.extend(curves::curve_points(c, element));
            let pts = c.tessellate_with(&TessellationSpec::DISPLAY);
            for w in pts.windows(2) {
                self.edges.push(SnapEdge {
                    a: w[0],
                    b: w[1],
                    element,
                });
            }
            self.curves.push(SnapCurve {
                curve: c.clone(),
                element,
            });
        }
    }

    /// Nearest face hit along the ray: (t, triangle index).
    pub fn raycast(&self, ray: &Ray) -> Option<(f64, usize)> {
        let mut best: Option<(f64, usize)> = None;
        for (i, t) in self.triangles.iter().enumerate() {
            if let Some(d) = ray_triangle(ray, &t.tri) {
                if best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, i));
                }
            }
        }
        best
    }
}

/// Snap settings (UI-level).
#[derive(Debug, Clone, Copy)]
pub struct SnapSettings {
    /// Screen-space tolerance in pixels.
    pub tolerance_px: f32,
    /// Elevation of the ground / active work plane (mm).
    pub ground_z: f64,
    /// Infer axis directions from the anchor point.
    pub axes: bool,
    /// Reference edge direction for parallel / perpendicular inference
    /// (usually the last edge the cursor hovered).
    pub reference: Option<UnitVec3>,
    /// The active view's axis frame: red, green, blue are its X, Y and
    /// normal; `None` = the model axes.
    pub frame: Option<Plane>,
}

impl Default for SnapSettings {
    fn default() -> Self {
        SnapSettings {
            tolerance_px: 10.0,
            ground_z: 0.0,
            axes: true,
            reference: None,
            frame: None,
        }
    }
}

/// Candidates of one kind closer than this (pixels) count as the same spot
/// on screen; the one nearer the camera is preferred.
const SAME_PIXEL: f32 = 0.5;

fn screen_dist(proj: &dyn Projector, p: Point3, cursor: [f32; 2]) -> Option<f32> {
    let s = proj.project(p)?;
    Some(((s[0] - cursor[0]).powi(2) + (s[1] - cursor[1]).powi(2)).sqrt())
}

/// Möller–Trumbore ray / triangle intersection; returns the ray parameter.
pub fn ray_triangle(ray: &Ray, tri: &[Point3; 3]) -> Option<f64> {
    let e1 = tri[1] - tri[0];
    let e2 = tri[2] - tri[0];
    let d = ray.dir.as_vec();
    let p = d.cross(e2);
    let det = e1.dot(p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let s = ray.origin - tri[0];
    let u = s.dot(p) * inv;
    if !(-1e-9..=1.0 + 1e-9).contains(&u) {
        return None;
    }
    let q = s.cross(e1);
    let v = d.dot(q) * inv;
    if v < -1e-9 || u + v > 1.0 + 1e-9 {
        return None;
    }
    let t = e2.dot(q) * inv;
    (t > 1e-9).then_some(t)
}

/// Closest points between a ray and an infinite line through `a` along `u`.
/// Returns the point on the line, or `None` when parallel.
fn closest_on_line(ray: &Ray, a: Point3, u: Vec3) -> Option<(Point3, f64)> {
    let d = ray.dir.as_vec();
    let w = ray.origin - a;
    let (uu, ud, dd) = (u.dot(u), u.dot(d), d.dot(d));
    let (uw, dw) = (u.dot(w), d.dot(w));
    let den = uu * dd - ud * ud;
    if den.abs() < 1e-12 {
        return None;
    }
    let s = (dd * uw - ud * dw) / den; // along line
    let t = (ud * uw - uu * dw) / den; // along ray
    Some((a + u * s, t))
}

/// Edges under the cursor kept for intersection and anchor snaps (bounds
/// the pairwise intersection test).
const MAX_NEAR_EDGES: usize = 48;

/// Where edges `e` and `f` cross on screen: the point on the one nearer
/// the camera along `ray`. Edges sharing an end (consecutive segments of a
/// curve) give none.
fn screen_intersection(
    proj: &dyn Projector,
    e: &SnapEdge,
    f: &SnapEdge,
    ray: &Ray,
) -> Option<Point3> {
    let shared = |p: Point3| p.distance_to(f.a) <= 1e-9 || p.distance_to(f.b) <= 1e-9;
    if shared(e.a) || shared(e.b) {
        return None;
    }
    let (p1, p2) = (proj.project(e.a)?, proj.project(e.b)?);
    let (p3, p4) = (proj.project(f.a)?, proj.project(f.b)?);
    let (dx1, dy1) = (f64::from(p2[0] - p1[0]), f64::from(p2[1] - p1[1]));
    let (dx2, dy2) = (f64::from(p4[0] - p3[0]), f64::from(p4[1] - p3[1]));
    let den = dx1 * dy2 - dy1 * dx2;
    if den.abs() < 1e-9 {
        return None;
    }
    let (wx, wy) = (f64::from(p3[0] - p1[0]), f64::from(p3[1] - p1[1]));
    let s = (wx * dy2 - wy * dx2) / den;
    let t = (wx * dy1 - wy * dx1) / den;
    if !(0.0..=1.0).contains(&s) || !(0.0..=1.0).contains(&t) {
        return None;
    }
    if let Some(p) = true_crossing(e, f) {
        return Some(p);
    }
    let q1 = model_at_screen_param(proj, e.a, e.b, s)?;
    let q2 = model_at_screen_param(proj, f.a, f.b, t)?;
    Some(if ray.param_of(q1) <= ray.param_of(q2) {
        q1
    } else {
        q2
    })
}

/// Where the lines of `e` and `f` really meet in 3D (within `VERTEX_TOL`),
/// exactly; `None` when they only cross on screen or are parallel.
fn true_crossing(e: &SnapEdge, f: &SnapEdge) -> Option<Point3> {
    let (u, v, w) = (e.b - e.a, f.b - f.a, e.a - f.a);
    let (uu, uv, vv, uw, vw) = (u.dot(u), u.dot(v), v.dot(v), u.dot(w), v.dot(w));
    let den = uu * vv - uv * uv;
    if den <= 1e-12 * uu * vv {
        return None;
    }
    let s = (uv * vw - vv * uw) / den;
    let t = (uu * vw - uv * uw) / den;
    let (p, q) = (e.a + u * s, f.a + v * t);
    (p.distance_to(q) <= ferro_core::math::tol::VERTEX_TOL).then_some(Point3::midpoint(p, q))
}

/// The point of segment `a`–`b` whose projection lies at fraction `s` of
/// the projected segment (perspective moves it off the model fraction).
fn model_at_screen_param(proj: &dyn Projector, a: Point3, b: Point3, s: f64) -> Option<Point3> {
    let (pa, pb) = (proj.project(a)?, proj.project(b)?);
    let (dx, dy) = (f64::from(pb[0] - pa[0]), f64::from(pb[1] - pa[1]));
    let len2 = dx * dx + dy * dy;
    if len2 < 1e-12 {
        return Some(a);
    }
    let frac = |u: f64| -> Option<f64> {
        let p = proj.project(a + (b - a) * u)?;
        Some((f64::from(p[0] - pa[0]) * dx + f64::from(p[1] - pa[1]) * dy) / len2)
    };
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let m = 0.5 * (lo + hi);
        if frac(m)? < s {
            lo = m;
        } else {
            hi = m;
        }
    }
    Some(a + (b - a) * (0.5 * (lo + hi)))
}

/// Find the snapped point for a cursor position.
pub fn snap(
    scene: &SnapScene,
    ray: &Ray,
    cursor: [f32; 2],
    proj: &dyn Projector,
    anchor: Option<Point3>,
    settings: &SnapSettings,
) -> Option<SnapResult> {
    let hit = scene.raycast(ray);
    // Points and edges a little behind the hovered face (its own boundary
    // seen at a grazing angle) still count as visible: the slack grows with
    // the viewing distance (0.3 %), like the screen-space tolerance does.
    let depth_limit = hit.map(|(t, _)| t * 1.003 + 1.0).unwrap_or(f64::INFINITY);
    let visible = |p: Point3| ray.param_of(p) <= depth_limit;
    let tol = settings.tolerance_px;

    // 1. Points.
    // Same kind at (almost) the same pixel, e.g. a top corner and the
    // bottom corner below it in plan view: the one nearer the camera wins.
    let mut best: Option<(u8, f32, f64, SnapResult)> = None;
    let mut consider = |rank: u8, dist: f32, r: SnapResult| {
        let depth = ray.param_of(r.point);
        let better = best.as_ref().is_none_or(|(br, bd, bdepth, _)| {
            if rank != *br {
                rank < *br
            } else if (dist - bd).abs() > SAME_PIXEL {
                dist < *bd
            } else {
                depth < *bdepth
            }
        });
        if better {
            best = Some((rank, dist, depth, r));
        }
    };
    for p in &scene.points {
        if !visible(p.point) {
            continue;
        }
        if let Some(d) = screen_dist(proj, p.point, cursor).filter(|d| *d <= tol) {
            consider(
                p.kind.rank(),
                d,
                SnapResult {
                    point: p.point,
                    kind: p.kind,
                    element: p.element,
                    face: None,
                    normal: None,
                    edge_dir: p.edge_dir,
                },
            );
        }
    }
    // 2. Edges. Those under the cursor are kept for intersections and
    // anchor snaps.
    let mut near_edges: Vec<(SnapEdge, Point3)> = Vec::new();
    for e in &scene.edges {
        let u = e.b - e.a;
        let Some((q, _)) = closest_on_line(ray, e.a, u) else {
            continue;
        };
        let s = (q - e.a).dot(u) / u.length_squared();
        if !(0.0..=1.0).contains(&s) || !visible(q) {
            continue;
        }
        if let Some(d) = screen_dist(proj, q, cursor).filter(|d| *d <= tol) {
            if near_edges.len() < MAX_NEAR_EDGES {
                near_edges.push((e.clone(), q));
            }
            consider(
                SnapKind::OnEdge.rank(),
                d,
                SnapResult {
                    point: q,
                    kind: SnapKind::OnEdge,
                    element: Some(e.element),
                    face: None,
                    normal: None,
                    edge_dir: u.normalize(),
                },
            );
        }
    }
    // 2a. Reference lines under the cursor; a piece of each around the
    // cursor joins the edges for intersections (with edges and each other).
    let mut near_lines: Vec<SnapEdge> = Vec::new();
    for l in &scene.lines {
        let Some((q, _)) = closest_on_line(ray, l.origin, l.dir.as_vec()) else {
            continue;
        };
        if !visible(q) {
            continue;
        }
        if let Some(d) = screen_dist(proj, q, cursor).filter(|d| *d <= tol) {
            // Half the viewing depth either way stays in front of the eye.
            let half = 0.5 * ray.param_of(q).max(1.0);
            near_lines.push(SnapEdge {
                a: q - l.dir.as_vec() * half,
                b: q + l.dir.as_vec() * half,
                element: l.element,
            });
            consider(
                SnapKind::OnReferenceLine.rank(),
                d,
                SnapResult {
                    point: q,
                    kind: SnapKind::OnReferenceLine,
                    element: Some(l.element),
                    face: None,
                    normal: None,
                    edge_dir: Some(l.dir),
                },
            );
        }
    }
    // 2b. Intersections (true and apparent) of the edges and reference
    // lines under the cursor.
    let crossing: Vec<&SnapEdge> = near_edges
        .iter()
        .map(|(e, _)| e)
        .chain(near_lines.iter())
        .collect();
    for (k, e) in crossing.iter().enumerate() {
        for f in &crossing[k + 1..] {
            let Some(p) = screen_intersection(proj, e, f, ray) else {
                continue;
            };
            if !visible(p) {
                continue;
            }
            if let Some(d) = screen_dist(proj, p, cursor).filter(|d| *d <= tol) {
                consider(
                    SnapKind::Intersection.rank(),
                    d,
                    SnapResult {
                        point: p,
                        kind: SnapKind::Intersection,
                        element: Some(e.element),
                        face: None,
                        normal: None,
                        edge_dir: None,
                    },
                );
            }
        }
    }
    // 2c. Tangent and perpendicular foot from the anchor on the curves
    // under the cursor.
    if let Some(a) = anchor {
        let mut seen: Vec<ElementId> = Vec::new();
        for (e, q) in &near_edges {
            let el = e.element;
            if seen.contains(&el) {
                continue;
            }
            seen.push(el);
            for c in scene.curves.iter().filter(|c| c.element == el) {
                for (kind, p) in curves::anchor_points(&c.curve, a, *q) {
                    if !visible(p) {
                        continue;
                    }
                    if let Some(d) = screen_dist(proj, p, cursor).filter(|d| *d <= tol) {
                        consider(
                            kind.rank(),
                            d,
                            SnapResult {
                                point: p,
                                kind,
                                element: Some(el),
                                face: None,
                                normal: None,
                                edge_dir: None,
                            },
                        );
                    }
                }
            }
        }
    }
    // 3. Axes of the frame from the anchor.
    if let (Some(a), true) = (anchor, settings.axes) {
        let frame = settings.frame.as_ref();
        let axes = [Axis::X, Axis::Y, Axis::Z].map(|ax| ax.dir_in(frame).as_vec());
        let mut lines: Vec<(SnapKind, Vec3)> = [Axis::X, Axis::Y, Axis::Z]
            .into_iter()
            .zip(axes)
            .map(|(ax, d)| (SnapKind::OnAxis(ax), d))
            .collect();
        if let Some(r) = settings.reference {
            let off_axis = |d: Vec3| {
                axes.iter()
                    .all(|ax| d.dot(*ax).abs() < 1.0 - ferro_core::math::tol::ANGLE_TOL)
            };
            let r = r.as_vec();
            if off_axis(r) {
                lines.push((SnapKind::Parallel, r));
            }
            if let Some(p) = r.cross(axes[2]).normalize() {
                if off_axis(p.as_vec()) {
                    lines.push((SnapKind::Perpendicular, p.as_vec()));
                }
            }
        }
        for (kind, dir) in lines {
            // Lines run both ways from the anchor.
            let Some((q, _)) = closest_on_line(ray, a, dir) else {
                continue;
            };
            if q.is_almost_equal(a) {
                continue;
            }
            if let Some(d) = screen_dist(proj, q, cursor).filter(|d| *d <= tol) {
                consider(
                    kind.rank(),
                    d,
                    SnapResult {
                        point: q,
                        kind,
                        element: None,
                        face: None,
                        normal: None,
                        edge_dir: None,
                    },
                );
            }
        }
    }
    if let Some((_, _, _, mut r)) = best {
        // A point or edge of the element under the cursor also reports the
        // face being hovered, so tools know which face the user means.
        if let Some((_, i)) = hit {
            let tri = &scene.triangles[i];
            if r.element == Some(tri.element) && r.face.is_none() {
                r.face = Some(tri.face);
                r.normal = Some(tri.normal);
            }
        }
        return Some(r);
    }
    // 4. Face under the cursor.
    if let Some((t, i)) = hit {
        let tri = &scene.triangles[i];
        return Some(SnapResult {
            point: ray.at(t),
            kind: SnapKind::OnFace,
            element: Some(tri.element),
            face: Some(tri.face),
            normal: Some(tri.normal),
            edge_dir: None,
        });
    }
    // 5. Ground / work plane.
    let dz = ray.dir.as_vec().z;
    if dz.abs() > 1e-9 {
        let t = (settings.ground_z - ray.origin.z) / dz;
        if t > 0.0 {
            return Some(SnapResult {
                point: ray.at(t),
                kind: SnapKind::Ground,
                element: None,
                face: None,
                normal: Some(UnitVec3::Z),
                edge_dir: None,
            });
        }
    }
    None
}

#[cfg(test)]
mod edge_visibility_tests {
    use super::*;

    struct Ortho;
    impl Projector for Ortho {
        fn project(&self, p: Point3) -> Option<[f32; 2]> {
            // Looking along +Y: screen x = model x, screen y = -model z.
            Some([p.x as f32, -p.z as f32])
        }
    }

    #[test]
    fn the_edge_of_the_hovered_face_wins_over_the_face() {
        // A wall face at y = 0 (facing -y); the bottom edge sits 5 mm below
        // where the ray hits the face, within the pixel tolerance.
        let scene = SnapScene {
            points: vec![],
            edges: vec![SnapEdge {
                a: Point3::new(0.0, 0.0, 0.0),
                b: Point3::new(1000.0, 0.0, 0.0),
                element: ElementId(1),
            }],
            triangles: vec![SnapTriangle {
                tri: [
                    Point3::new(0.0, 0.0, 0.0),
                    Point3::new(1000.0, 0.0, 0.0),
                    Point3::new(0.0, 0.0, 1000.0),
                ],
                element: ElementId(1),
                face: FaceId(1),
                normal: -UnitVec3::Y,
            }],
            curves: Vec::new(),
            lines: Vec::new(),
            editing: None,
        };
        // A ray coming down at an angle, hitting the face at z = 5.
        let dir = Vec3::new(0.0, 1.0, -0.6).normalize().unwrap();
        let hit = Point3::new(500.0, 0.0, 5.0);
        let ray = Ray {
            origin: hit - dir.as_vec() * 10_000.0,
            dir,
        };
        let r = snap(
            &scene,
            &ray,
            [500.0, -5.0],
            &Ortho,
            None,
            &SnapSettings::default(),
        )
        .unwrap();
        assert_eq!(r.kind, SnapKind::OnEdge);
        assert_eq!(r.face, Some(FaceId(1)), "the hovered face is reported too");
    }
}

#[cfg(test)]
mod inference_tests {
    use super::*;

    /// Plan view: screen x = model x, screen y = -model y.
    struct Top;
    impl Projector for Top {
        fn project(&self, p: Point3) -> Option<[f32; 2]> {
            Some([p.x as f32, -p.y as f32])
        }
    }

    fn at(x: f64, y: f64, reference: Option<Vec3>) -> SnapResult {
        let ray = Ray {
            origin: Point3::new(x, y, 10_000.0),
            dir: -UnitVec3::Z,
        };
        let settings = SnapSettings {
            reference: reference.and_then(|r| r.normalize()),
            ..Default::default()
        };
        let anchor = Some(Point3::new(0.0, 0.0, 0.0));
        snap(
            &SnapScene::default(),
            &ray,
            [x as f32, -y as f32],
            &Top,
            anchor,
            &settings,
        )
        .unwrap()
    }

    #[test]
    fn parallel_and_perpendicular_to_the_reference_edge() {
        let r = Some(Vec3::new(1.0, 1.0, 0.0));
        // Near the 45° line: parallel, snapped exactly onto it.
        let s = at(1000.0, 1004.0, r);
        assert_eq!(s.kind, SnapKind::Parallel);
        assert!((s.point.x - s.point.y).abs() < 1e-6);
        // Near the -45° line, either side of the anchor: perpendicular.
        for (x, y) in [(1000.0, -996.0), (-1000.0, 1003.0)] {
            let s = at(x, y, r);
            assert_eq!(s.kind, SnapKind::Perpendicular);
            assert!((s.point.x + s.point.y).abs() < 1e-6);
        }
    }

    #[test]
    fn no_reference_or_axis_aligned_reference_gives_only_axes() {
        assert_eq!(at(1000.0, 1004.0, None).kind, SnapKind::Ground);
        // An edge along X: parallel and perpendicular are the red and green axes.
        let x = Some(Vec3::X);
        assert_eq!(at(1000.0, 3.0, x).kind, SnapKind::OnAxis(Axis::X));
        assert_eq!(at(3.0, -1000.0, x).kind, SnapKind::OnAxis(Axis::Y));
        assert_eq!(at(1000.0, 1004.0, x).kind, SnapKind::Ground);
        // Just outside the pixel tolerance: no inference.
        assert_eq!(
            at(1000.0, 1015.0, Some(Vec3::new(1.0, 1.0, 0.0))).kind,
            SnapKind::Ground
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;

    /// Orthographic top view: 1 px = 10 mm, screen y down = model −y.
    struct Top;
    impl Projector for Top {
        fn project(&self, p: Point3) -> Option<[f32; 2]> {
            Some([(p.x / 10.0) as f32, (-p.y / 10.0) as f32])
        }
    }
    fn ray_at(x: f64, y: f64) -> Ray {
        Ray {
            origin: Point3::new(x, y, 100_000.0),
            dir: -UnitVec3::Z,
        }
    }
    fn cursor(x: f64, y: f64) -> [f32; 2] {
        Top.project(Point3::new(x, y, 0.0)).unwrap()
    }

    fn scene() -> SnapScene {
        let mut s = Session::new(
            ferro_core::Document::new("t"),
            Box::new(SequentialIds::new(1)),
        );
        s.execute(
            AnyCommand::from_tool(
                "create_box",
                &serde_json::json!({"origin":{"x":1000,"y":1000,"z":0},"width":4000,"depth":3000,"height":3000}),
            )
            .unwrap(),
            &ExecContext::user(),
        )
        .unwrap();
        SnapScene::from_document(s.doc(), &[])
    }

    #[test]
    fn snaps_to_endpoint_near_corner() {
        let sc = scene();
        let r = snap(
            &sc,
            &ray_at(1050.0, 1040.0),
            cursor(1050.0, 1040.0),
            &Top,
            None,
            &SnapSettings::default(),
        )
        .unwrap();
        assert_eq!(r.kind, SnapKind::Endpoint);
        assert!(r.point.is_almost_equal(Point3::new(1000.0, 1000.0, 3000.0)));
    }

    #[test]
    fn snaps_to_midpoint_and_edge() {
        let sc = scene();
        let r = snap(
            &sc,
            &ray_at(3000.0, 1030.0),
            cursor(3000.0, 1030.0),
            &Top,
            None,
            &SnapSettings::default(),
        )
        .unwrap();
        assert_eq!(r.kind, SnapKind::Midpoint);
        let r = snap(
            &sc,
            &ray_at(2000.0, 1030.0),
            cursor(2000.0, 1030.0),
            &Top,
            None,
            &SnapSettings::default(),
        )
        .unwrap();
        assert_eq!(r.kind, SnapKind::OnEdge);
        assert!((r.point.y - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn face_then_ground() {
        let sc = scene();
        let r = snap(
            &sc,
            &ray_at(3000.0, 2500.0),
            cursor(3000.0, 2500.0),
            &Top,
            None,
            &SnapSettings::default(),
        )
        .unwrap();
        assert_eq!(r.kind, SnapKind::OnFace);
        assert!((r.point.z - 3000.0).abs() < 1e-6);
        assert!(r.normal.unwrap().as_vec().is_almost_equal(Vec3::Z));
        let r = snap(
            &sc,
            &ray_at(-5000.0, -5000.0),
            cursor(-5000.0, -5000.0),
            &Top,
            None,
            &SnapSettings::default(),
        )
        .unwrap();
        assert_eq!(r.kind, SnapKind::Ground);
        assert!(r.point.z.abs() < 1e-6);
    }

    #[test]
    fn axis_inference_from_anchor() {
        let sc = SnapScene::default();
        let anchor = Point3::new(0.0, 0.0, 0.0);
        // Slightly off the X axis, far from any geometry: ray straight down,
        // so the X-axis point is directly below if within tolerance.
        let r = snap(
            &sc,
            &ray_at(5000.0, 40.0),
            cursor(5000.0, 40.0),
            &Top,
            Some(anchor),
            &SnapSettings::default(),
        )
        .unwrap();
        assert_eq!(r.kind, SnapKind::OnAxis(Axis::X));
        assert!(r.point.y.abs() < 1e-6);
    }

    #[test]
    fn hidden_points_do_not_snap() {
        let sc = scene();
        // Bottom corner at (1000,1000,0) is under the box top: hidden from above.
        let mut hidden_only = sc.clone();
        hidden_only.points.retain(|p| p.point.z < 1.0);
        hidden_only.edges.clear();
        let r = snap(
            &hidden_only,
            &ray_at(1010.0, 1010.0),
            cursor(1010.0, 1010.0),
            &Top,
            None,
            &SnapSettings::default(),
        )
        .unwrap();
        assert_eq!(r.kind, SnapKind::OnFace);
    }
}
