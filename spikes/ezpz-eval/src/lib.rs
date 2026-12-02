//! ezpz constraint solver spike (TREE M5-31, ADR 0026 decision 6). Units: mm and radians.
//!
//! Every case builds a sketch, solves it with ezpz, then re-checks every constraint with
//! an independent checker against Ferro's `math::tol` (copied below, the spike is outside
//! the workspace). The same code runs natively (`src/main.rs`) and on wasm32 (`src/wasm.rs`).

use ezpz::datatypes::inputs::{DatumCircularArc, DatumLineSegment, DatumPoint};
use ezpz::datatypes::{Angle, AngleKind};
use ezpz::{Config, Constraint, ConstraintRequest, Id, IdGenerator};
use std::fmt::Write as _;

#[cfg(target_arch = "wasm32")]
mod wasm;

/// Ferro `math::tol::VERTEX_TOL`, mm.
pub const VERTEX_TOL: f64 = 0.01;
/// Ferro `math::tol::ANGLE_TOL`, radians.
pub const ANGLE_TOL: f64 = 1e-6;

/// One independent re-check of a constraint on the solved values.
#[derive(Clone, Copy, Debug)]
enum Check {
    Fixed(Id, f64),
    Coincident(DatumPoint, DatumPoint),
    Horizontal(DatumLineSegment),
    Vertical(DatumLineSegment),
    Distance(DatumPoint, DatumPoint, f64),
    HDistance(DatumPoint, DatumPoint, f64),
    VDistance(DatumPoint, DatumPoint, f64),
    /// Angle between line directions modulo pi, radians.
    Angle(DatumLineSegment, DatumLineSegment, f64),
    EqualLength(DatumLineSegment, DatumLineSegment),
    Symmetric(DatumLineSegment, DatumPoint, DatumPoint),
    #[allow(dead_code)]
    Midpoint(DatumLineSegment, DatumPoint),
    /// Signed distance, positive on the left of p0 -> p1, mm.
    PointLine(DatumPoint, DatumLineSegment, f64),
    ArcRadius(DatumCircularArc, f64),
    /// Arc start tangent to the line: radius at start is perpendicular to the line.
    TangentAtStart(DatumCircularArc, DatumLineSegment),
    TangentAtEnd(DatumCircularArc, DatumLineSegment),
    /// Not a real constraint (bad-input cases): nothing to re-check.
    None,
}

/// A sketch under construction: geometry, guesses, requests and their re-checks.
#[derive(Default)]
pub struct Sketch {
    ids: IdGenerator,
    guesses: Vec<(Id, f64)>,
    reqs: Vec<ConstraintRequest>,
    checks: Vec<Check>,
    entities: usize,
}

impl Sketch {
    fn point(&mut self, x: f64, y: f64) -> DatumPoint {
        let p = DatumPoint::new(&mut self.ids);
        self.guesses.push((p.id_x(), x));
        self.guesses.push((p.id_y(), y));
        self.entities += 1;
        p
    }
    fn line(&mut self, a: DatumPoint, b: DatumPoint) -> DatumLineSegment {
        self.entities += 1;
        DatumLineSegment::new(a, b)
    }
    fn arc(&mut self, center: DatumPoint, start: DatumPoint, end: DatumPoint) -> DatumCircularArc {
        self.entities += 1;
        DatumCircularArc { center, start, end }
    }
    fn add(&mut self, c: Constraint, check: Check) {
        self.add_p(c, check, 0);
    }
    fn add_p(&mut self, c: Constraint, check: Check, priority: u32) {
        self.reqs.push(ConstraintRequest::new(c, priority));
        self.checks.push(check);
    }
    fn fix(&mut self, p: DatumPoint, x: f64, y: f64) {
        self.add(Constraint::Fixed(p.id_x(), x), Check::Fixed(p.id_x(), x));
        self.add(Constraint::Fixed(p.id_y(), y), Check::Fixed(p.id_y(), y));
    }
    fn coincident(&mut self, a: DatumPoint, b: DatumPoint) {
        self.add(Constraint::PointsCoincident(a, b), Check::Coincident(a, b));
    }
    fn horizontal(&mut self, l: DatumLineSegment) {
        self.add(Constraint::Horizontal(l), Check::Horizontal(l));
    }
    fn vertical(&mut self, l: DatumLineSegment) {
        self.add(Constraint::Vertical(l), Check::Vertical(l));
    }
    fn distance(&mut self, a: DatumPoint, b: DatumPoint, d: f64) {
        self.add(Constraint::Distance(a, b, d), Check::Distance(a, b, d));
    }
    /// b.x - a.x = d.
    fn hdist(&mut self, a: DatumPoint, b: DatumPoint, d: f64) {
        self.add(
            Constraint::HorizontalDistance(b, a, d),
            Check::HDistance(a, b, d),
        );
    }
    /// b.y - a.y = d.
    fn vdist(&mut self, a: DatumPoint, b: DatumPoint, d: f64) {
        self.add(
            Constraint::VerticalDistance(b, a, d),
            Check::VDistance(a, b, d),
        );
    }
    fn angle(&mut self, l0: DatumLineSegment, l1: DatumLineSegment, rad: f64) {
        self.add(
            Constraint::LinesAtAngle(l0, l1, AngleKind::Other(Angle::from_radians(rad))),
            Check::Angle(l0, l1, rad),
        );
    }
    fn perpendicular(&mut self, l0: DatumLineSegment, l1: DatumLineSegment) {
        self.add(
            Constraint::LinesAtAngle(l0, l1, AngleKind::Perpendicular),
            Check::Angle(l0, l1, std::f64::consts::FRAC_PI_2),
        );
    }
    #[allow(dead_code)]
    fn parallel(&mut self, l0: DatumLineSegment, l1: DatumLineSegment) {
        self.add(
            Constraint::LinesAtAngle(l0, l1, AngleKind::Parallel),
            Check::Angle(l0, l1, 0.0),
        );
    }
    fn equal_length(&mut self, l0: DatumLineSegment, l1: DatumLineSegment) {
        self.add(
            Constraint::LinesEqualLength(l0, l1),
            Check::EqualLength(l0, l1),
        );
    }
    fn symmetric(&mut self, axis: DatumLineSegment, a: DatumPoint, b: DatumPoint) {
        self.add(
            Constraint::Symmetric(axis, a, b),
            Check::Symmetric(axis, a, b),
        );
    }
    #[allow(dead_code)]
    fn midpoint(&mut self, l: DatumLineSegment, p: DatumPoint) {
        self.add(Constraint::Midpoint(l, p), Check::Midpoint(l, p));
    }
    fn point_line(&mut self, p: DatumPoint, l: DatumLineSegment, d: f64) {
        self.add(
            Constraint::PointLineDistance(p, l, d),
            Check::PointLine(p, l, d),
        );
    }
    fn arc_radius(&mut self, a: DatumCircularArc, r: f64) {
        self.add(Constraint::ArcRadius(a, r), Check::ArcRadius(a, r));
    }
    /// Rectangle from 4 lines with separate endpoints joined by coincident constraints.
    /// Returns the four lines bottom, right, top, left (counter-clockwise).
    fn rectangle_free(
        &mut self,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        jitter: f64,
    ) -> [DatumLineSegment; 4] {
        let c = [(x, y), (x + w, y), (x + w, y + h), (x, y + h)];
        let mut lines = Vec::with_capacity(4);
        for i in 0..4 {
            let (ax, ay) = c[i];
            let (bx, by) = c[(i + 1) % 4];
            let j = jitter * (i as f64 + 1.0);
            let a = self.point(ax + j, ay - 0.5 * j);
            let b = self.point(bx - 0.7 * j, by + j);
            lines.push(self.line(a, b));
        }
        for i in 0..4 {
            self.coincident(lines[i].p1, lines[(i + 1) % 4].p0);
        }
        self.horizontal(lines[0]);
        self.vertical(lines[1]);
        self.horizontal(lines[2]);
        self.vertical(lines[3]);
        [lines[0], lines[1], lines[2], lines[3]]
    }
}

fn pt(v: &[f64], p: DatumPoint) -> (f64, f64) {
    (v[p.id_x() as usize], v[p.id_y() as usize])
}
fn sub(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    (a.0 - b.0, a.1 - b.1)
}
fn len(a: (f64, f64)) -> f64 {
    a.0.hypot(a.1)
}
fn cross(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.1 - a.1 * b.0
}
fn dot(a: (f64, f64), b: (f64, f64)) -> f64 {
    a.0 * b.0 + a.1 * b.1
}
fn dir(v: &[f64], l: DatumLineSegment) -> (f64, f64) {
    sub(pt(v, l.p1), pt(v, l.p0))
}
/// Angle from u to w folded into [0, pi), radians.
fn angle_mod_pi(u: (f64, f64), w: (f64, f64)) -> f64 {
    let a = cross(u, w).atan2(dot(u, w));
    a.rem_euclid(std::f64::consts::PI)
}

impl Check {
    /// (residual, is_angle): mm for lengths, radians for angles.
    fn residual(&self, v: &[f64]) -> (f64, bool) {
        use std::f64::consts::PI;
        match *self {
            Check::Fixed(id, x) => ((v[id as usize] - x).abs(), false),
            Check::Coincident(a, b) => (len(sub(pt(v, a), pt(v, b))), false),
            Check::Horizontal(l) => (dir(v, l).1.abs(), false),
            Check::Vertical(l) => (dir(v, l).0.abs(), false),
            Check::Distance(a, b, d) => ((len(sub(pt(v, b), pt(v, a))) - d).abs(), false),
            Check::HDistance(a, b, d) => ((pt(v, b).0 - pt(v, a).0 - d).abs(), false),
            Check::VDistance(a, b, d) => ((pt(v, b).1 - pt(v, a).1 - d).abs(), false),
            Check::Angle(l0, l1, rad) => {
                let got = angle_mod_pi(dir(v, l0), dir(v, l1));
                let want = rad.rem_euclid(PI);
                let e = (got - want).abs();
                (e.min(PI - e), true)
            }
            Check::EqualLength(l0, l1) => ((len(dir(v, l0)) - len(dir(v, l1))).abs(), false),
            Check::Symmetric(axis, a, b) => {
                let p = pt(v, axis.p0);
                let d = dir(v, axis);
                let n = len(d);
                let u = (d.0 / n, d.1 / n);
                let ap = sub(pt(v, a), p);
                let along = dot(ap, u);
                let refl = (
                    2.0 * along * u.0 - ap.0 + p.0,
                    2.0 * along * u.1 - ap.1 + p.1,
                );
                (len(sub(refl, pt(v, b))), false)
            }
            Check::Midpoint(l, p) => {
                let (a, b) = (pt(v, l.p0), pt(v, l.p1));
                (
                    len(sub(((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0), pt(v, p))),
                    false,
                )
            }
            Check::PointLine(p, l, d) => {
                let u = dir(v, l);
                let s = cross(u, sub(pt(v, p), pt(v, l.p0))) / len(u);
                ((s - d).abs(), false)
            }
            Check::ArcRadius(a, r) => {
                let c = pt(v, a.center);
                let e0 = (len(sub(pt(v, a.start), c)) - r).abs();
                let e1 = (len(sub(pt(v, a.end), c)) - r).abs();
                (e0.max(e1), false)
            }
            Check::TangentAtStart(a, l) | Check::TangentAtEnd(a, l) => {
                let tip = if matches!(self, Check::TangentAtStart(..)) {
                    a.start
                } else {
                    a.end
                };
                let radial = sub(pt(v, tip), pt(v, a.center));
                let u = dir(v, l);
                let c = dot(radial, u) / (len(radial) * len(u));
                ((PI / 2.0 - c.clamp(-1.0, 1.0).acos()).abs(), true)
            }
            Check::None => (0.0, false),
        }
    }
}

/// One spike case.
pub struct Case {
    /// Stable case name.
    pub name: &'static str,
    /// Expected outcome, printed next to the actual one.
    pub expect: &'static str,
    build: fn() -> Built,
}

/// A built case: one or more solves in sequence (later solves may warm-start).
struct Built {
    sketch: Sketch,
    /// Extra solves after the first: replace request `i` with this constraint and
    /// warm-start from the previous solution (dragging a dimension).
    flex: Vec<(usize, Constraint, Check, &'static str)>,
    config: Config,
}

fn built(sketch: Sketch) -> Built {
    Built {
        sketch,
        flex: Vec::new(),
        config: Config::default(),
    }
}

/// Rectangle: 4 lines, coincident, horizontal / vertical, width and height.
fn rectangle() -> Built {
    let mut s = Sketch::default();
    let [b, r, _, _] = s.rectangle_free(0.0, 0.0, 1100.0, 750.0, 13.0);
    s.fix(b.p0, 0.0, 0.0);
    s.distance(b.p0, b.p1, 1200.0);
    s.distance(r.p0, r.p1, 800.0);
    built(s)
}

/// Same rectangle 5 km from the origin (D-06 large coordinates).
fn rectangle_5km() -> Built {
    let o = 5_000_000.0;
    let mut s = Sketch::default();
    let [b, r, _, _] = s.rectangle_free(o, o, 1100.0, 750.0, 13.0);
    s.fix(b.p0, o, o);
    s.distance(b.p0, b.p1, 1200.0);
    s.distance(r.p0, r.p1, 800.0);
    built(s)
}

/// Tangent arc (fillet r = 300) between a horizontal and a vertical line.
fn tangent_arc() -> Built {
    let mut s = Sketch::default();
    let a0 = s.point(0.0, 0.0);
    let a1 = s.point(1650.0, 20.0);
    let b0 = s.point(2020.0, 380.0);
    let b1 = s.point(1990.0, 1500.0);
    let c = s.point(1690.0, 310.0);
    let la = s.line(a0, a1);
    let lb = s.line(b0, b1);
    let arc = s.arc(c, a1, b0);
    s.fix(a0, 0.0, 0.0);
    s.horizontal(la);
    s.vertical(lb);
    s.hdist(a0, b0, 2000.0);
    s.vdist(a0, b1, 1500.0);
    s.arc_radius(arc, 300.0);
    // Tangency: the endpoint lies on the line (shared point) and the centre is r from it.
    s.point_line(c, la, 300.0);
    s.point_line(c, lb, 300.0);
    s.checks.push(Check::TangentAtStart(arc, la));
    s.checks.push(Check::TangentAtEnd(arc, lb));
    built(s)
}

/// Dimension-driven gable profile: base, two equal rafters at 30 degrees, symmetric
/// about a vertical axis, wall height by distance.
fn profile_dims() -> Built {
    let mut s = Sketch::default();
    let p0 = s.point(0.0, 0.0);
    let p1 = s.point(5800.0, 30.0);
    let p2 = s.point(5900.0, 2900.0);
    let apex = s.point(3100.0, 4700.0);
    let p4 = s.point(-40.0, 3050.0);
    let ax0 = s.point(2950.0, -100.0);
    let ax1 = s.point(3020.0, 5000.0);
    let base = s.line(p0, p1);
    let wall_r = s.line(p1, p2);
    let rafter_r = s.line(p2, apex);
    let rafter_l = s.line(apex, p4);
    let _wall_l = s.line(p4, p0);
    let axis = s.line(ax0, ax1);
    let eave = s.line(p4, p2);
    s.fix(p0, 0.0, 0.0);
    s.horizontal(base);
    s.distance(p0, p1, 6000.0);
    s.perpendicular(base, wall_r);
    s.distance(p1, p2, 3000.0);
    s.vertical(axis);
    s.symmetric(axis, p0, p1);
    s.symmetric(axis, p4, p2);
    s.point_line(apex, axis, 0.0);
    s.equal_length(rafter_l, rafter_r);
    s.angle(eave, rafter_r, std::f64::consts::PI - 30f64.to_radians());
    built(s)
}

/// Door frame (ADR 0013): opening reference lines, EQ about the centre plane,
/// labelled width 900 flexed to 600 / 1200 (warm start), height 2100.
fn door_frame() -> Built {
    let mut s = Sketch::default();
    // Reference planes as long lines; the left / right planes are the labelled width.
    let c0 = s.point(10.0, -200.0);
    let c1 = s.point(-5.0, 2400.0);
    let l0 = s.point(-430.0, -200.0);
    let l1 = s.point(-470.0, 2400.0);
    let r0 = s.point(470.0, -200.0);
    let r1 = s.point(430.0, 2400.0);
    let f0 = s.point(-600.0, 0.0);
    let f1 = s.point(600.0, 20.0);
    let h0 = s.point(-600.0, 2080.0);
    let h1 = s.point(600.0, 2110.0);
    let centre = s.line(c0, c1);
    let left = s.line(l0, l1);
    let right = s.line(r0, r1);
    let floor = s.line(f0, f1);
    let head = s.line(h0, h1);
    // Frame profile: 50 mm jambs inside the opening.
    let jl0 = s.point(-400.0, 10.0);
    let jl1 = s.point(-410.0, 2040.0);
    let jr0 = s.point(400.0, 0.0);
    let jr1 = s.point(395.0, 2060.0);
    let jamb_l = s.line(jl0, jl1);
    let jamb_r = s.line(jr0, jr1);
    let lintel = s.line(jl1, jr1);
    s.fix(c0, 0.0, -200.0);
    s.vertical(centre);
    s.vertical(left);
    s.vertical(right);
    s.horizontal(floor);
    s.horizontal(head);
    s.add(
        Constraint::Fixed(f0.id_y(), 0.0),
        Check::Fixed(f0.id_y(), 0.0),
    );
    s.add(
        Constraint::Fixed(f0.id_x(), -600.0),
        Check::Fixed(f0.id_x(), -600.0),
    );
    s.add(
        Constraint::Fixed(h0.id_x(), -600.0),
        Check::Fixed(h0.id_x(), -600.0),
    );
    s.hdist(f0, f1, 1200.0);
    s.hdist(h0, h1, 1200.0);
    s.vdist(c0, c1, 2600.0);
    s.vdist(l0, l1, 2600.0);
    s.vdist(r0, r1, 2600.0);
    s.add(
        Constraint::Fixed(l0.id_y(), -200.0),
        Check::Fixed(l0.id_y(), -200.0),
    );
    s.add(
        Constraint::Fixed(r0.id_y(), -200.0),
        Check::Fixed(r0.id_y(), -200.0),
    );
    // EQ: left and right planes symmetric about the centre plane.
    s.symmetric(centre, l0, r0);
    // Labelled width (request index recorded for flexing).
    let width_idx = s.reqs.len();
    s.hdist(l0, r0, 900.0);
    // Height: head plane 2100 above the floor plane.
    s.vdist(f0, h0, 2100.0);
    // Jambs: vertical, 50 mm inside the planes, from floor to 50 mm under head.
    s.vertical(jamb_l);
    s.vertical(jamb_r);
    s.hdist(l0, jl0, 50.0);
    s.hdist(jr0, r0, 50.0);
    s.vdist(f0, jl0, 0.0);
    s.vdist(f0, jr0, 0.0);
    s.vdist(jl1, h0, 50.0);
    s.horizontal(lintel);
    let flex = vec![
        (
            width_idx,
            Constraint::HorizontalDistance(r0, l0, 600.0),
            Check::HDistance(l0, r0, 600.0),
            "width 600 (min)",
        ),
        (
            width_idx,
            Constraint::HorizontalDistance(r0, l0, 1200.0),
            Check::HDistance(l0, r0, 1200.0),
            "width 1200 (max)",
        ),
        (
            width_idx,
            Constraint::HorizontalDistance(r0, l0, 900.0),
            Check::HDistance(l0, r0, 900.0),
            "width 900 (back)",
        ),
    ];
    Built {
        sketch: s,
        flex,
        config: Config::default(),
    }
}

/// Rectangle plus a diagonal that agrees with it: redundant but consistent.
fn over_consistent() -> Built {
    let mut b = rectangle();
    let s = &mut b.sketch;
    let p0 = DatumPoint::new_xy(0, 1);
    let p2 = DatumPoint::new_xy(8, 9);
    s.distance(p0, p2, 1442.220_510_185_595_9);
    b
}

/// Rectangle plus a diagonal that contradicts it.
fn over_conflicting() -> Built {
    let mut b = rectangle();
    let s = &mut b.sketch;
    let p0 = DatumPoint::new_xy(0, 1);
    let p2 = DatumPoint::new_xy(8, 9);
    s.distance(p0, p2, 1600.0);
    b
}

/// Conflict resolved by priority: the rectangle is priority 0 (highest), the
/// contradicting diagonal priority 1 gives way.
fn over_priority() -> Built {
    let mut b = rectangle();
    let s = &mut b.sketch;
    let p0 = DatumPoint::new_xy(0, 1);
    let p2 = DatumPoint::new_xy(8, 9);
    s.add_p(Constraint::Distance(p0, p2, 1600.0), Check::None, 1);
    b
}

/// The same conflict with the priorities reversed: the diagonal (0) wins and the
/// rectangle (1) is dropped as a whole level; ezpz still reports "satisfied".
fn over_priority_reversed() -> Built {
    let mut b = rectangle();
    let s = &mut b.sketch;
    let p0 = DatumPoint::new_xy(0, 1);
    let p2 = DatumPoint::new_xy(8, 9);
    for r in &mut s.reqs {
        *r = ConstraintRequest::new(*r.constraint(), 1);
    }
    s.add_p(Constraint::Distance(p0, p2, 1600.0), Check::None, 0);
    b
}

/// Tangent arc with a tighter residual tolerance (1e-12 instead of 1e-8).
fn tangent_arc_tight() -> Built {
    let mut b = tangent_arc();
    b.config = Config::default().with_convergence_tolerance(1e-12);
    b
}

/// The 200-constraint sketch from a rough first guess (corners off by up to ~500 mm).
fn sketch_200_rough() -> Built {
    let mut s = Sketch::default();
    let mut prev: Option<DatumPoint> = None;
    for i in 0..17 {
        let x = 1500.0 * i as f64;
        let w = 1000.0 + 20.0 * i as f64;
        let h = 600.0 + 15.0 * (i % 5) as f64;
        let [b, r, _, _] = s.rectangle_free(x + 130.0, -90.0, w - 240.0, h + 210.0, 120.0);
        match prev {
            None => s.fix(b.p0, 0.0, 0.0),
            Some(p) => {
                s.hdist(p, b.p0, 1500.0);
                s.vdist(p, b.p0, 0.0);
            }
        }
        s.distance(b.p0, b.p1, w);
        s.distance(r.p0, r.p1, h);
        prev = Some(b.p0);
    }
    built(s)
}

/// Rectangle without its width and without the anchor's x: two DOF left.
fn under_constrained() -> Built {
    let mut s = Sketch::default();
    let [b, r, _, _] = s.rectangle_free(0.0, 0.0, 1100.0, 750.0, 13.0);
    s.add(
        Constraint::Fixed(b.p0.id_y(), 0.0),
        Check::Fixed(b.p0.id_y(), 0.0),
    );
    s.distance(r.p0, r.p1, 800.0);
    built(s)
}

/// 40 entities: a closed rectilinear polygon of 20 lines on 20 shared points.
fn sketch_40() -> Built {
    let mut s = Sketch::default();
    // Staircase outline: 9 steps up-right, then back along the bottom and left.
    let mut corners = Vec::new();
    let (mut x, mut y) = (0.0, 0.0);
    corners.push((x, y));
    for i in 0..9 {
        let run = 300.0 + 10.0 * i as f64;
        x += run;
        corners.push((x, y));
        y += 180.0;
        corners.push((x, y));
    }
    corners.push((x, 0.0 - 400.0));
    let n = corners.len();
    // Jittered guesses so the solver has to work.
    let pts: Vec<DatumPoint> = corners
        .iter()
        .enumerate()
        .map(|(i, &(cx, cy))| {
            s.point(
                cx + 7.0 * ((i * 7) % 5) as f64,
                cy - 5.0 * ((i * 3) % 4) as f64,
            )
        })
        .collect();
    let mut lines = Vec::new();
    for i in 0..n {
        let l = s.line(pts[i], pts[(i + 1) % n]);
        lines.push(l);
    }
    s.fix(pts[0], 0.0, 0.0);
    for (i, l) in lines.iter().enumerate() {
        let (a, b) = (corners[i], corners[(i + 1) % n]);
        if (a.1 - b.1).abs() < 1e-9 {
            s.horizontal(*l);
            s.hdist(l.p0, l.p1, b.0 - a.0);
        } else if (a.0 - b.0).abs() < 1e-9 {
            s.vertical(*l);
            s.vdist(l.p0, l.p1, b.1 - a.1);
        } else {
            // Closing diagonal: free, fixed by the rest.
        }
    }
    built(s)
}

/// 200 constraints: 17 free-endpoint rectangles in a row (12 constraints each, 204 total).
fn sketch_200() -> Built {
    let mut s = Sketch::default();
    let mut prev: Option<DatumPoint> = None;
    for i in 0..17 {
        let x = 1500.0 * i as f64;
        let w = 1000.0 + 20.0 * i as f64;
        let h = 600.0 + 15.0 * (i % 5) as f64;
        let [b, r, _, _] = s.rectangle_free(x + 30.0, 25.0, w - 40.0, h + 35.0, 9.0);
        match prev {
            None => s.fix(b.p0, 0.0, 0.0),
            Some(p) => {
                s.hdist(p, b.p0, 1500.0);
                s.vdist(p, b.p0, 0.0);
            }
        }
        s.distance(b.p0, b.p1, w);
        s.distance(r.p0, r.p1, h);
        prev = Some(b.p0);
    }
    let mut out = built(s);
    // Drag: change the first width, warm-start from the solution (tool feedback).
    let idx = 10;
    let (a, b) = (DatumPoint::new_xy(0, 1), DatumPoint::new_xy(2, 3));
    out.flex.push((
        idx,
        Constraint::Distance(a, b, 1050.0),
        Check::Distance(a, b, 1050.0),
        "drag width 1000 -> 1050",
    ));
    out
}

fn bad(f: fn(&mut Sketch)) -> Built {
    let mut s = Sketch::default();
    f(&mut s);
    built(s)
}

/// Every case, in report order.
pub fn cases() -> Vec<Case> {
    vec![
        Case {
            name: "rectangle",
            expect: "satisfied",
            build: rectangle,
        },
        Case {
            name: "rectangle_5km",
            expect: "satisfied",
            build: rectangle_5km,
        },
        Case {
            name: "tangent_arc",
            expect: "satisfied",
            build: tangent_arc,
        },
        Case {
            name: "tangent_arc_tight",
            expect: "satisfied, tangency within ANGLE_TOL",
            build: tangent_arc_tight,
        },
        Case {
            name: "profile_dims",
            expect: "satisfied",
            build: profile_dims,
        },
        Case {
            name: "door_frame",
            expect: "satisfied, flexes",
            build: door_frame,
        },
        Case {
            name: "over_consistent",
            expect: "satisfied (redundant)",
            build: over_consistent,
        },
        Case {
            name: "over_conflicting",
            expect: "unsatisfied listed",
            build: over_conflicting,
        },
        Case {
            name: "over_priority",
            expect: "rectangle (0) holds, diagonal (1) dropped",
            build: over_priority,
        },
        Case {
            name: "over_priority_reversed",
            expect: "diagonal (0) holds, rectangle (1) dropped",
            build: over_priority_reversed,
        },
        Case {
            name: "under_constrained",
            expect: "satisfied, free vars",
            build: under_constrained,
        },
        Case {
            name: "sketch_40",
            expect: "satisfied",
            build: sketch_40,
        },
        Case {
            name: "sketch_200",
            expect: "satisfied, < 16 ms",
            build: sketch_200,
        },
        Case {
            name: "sketch_200_rough",
            expect: "satisfied, < 16 ms",
            build: sketch_200_rough,
        },
        Case {
            name: "bad_nan_guess",
            expect: "no panic",
            build: || {
                bad(|s| {
                    let p = s.point(f64::NAN, 0.0);
                    let q = s.point(100.0, 0.0);
                    s.fix(p, 0.0, 0.0);
                    s.distance(p, q, 500.0);
                })
            },
        },
        Case {
            name: "bad_nan_value",
            expect: "no panic",
            build: || {
                bad(|s| {
                    let p = s.point(0.0, 0.0);
                    let q = s.point(100.0, 0.0);
                    s.fix(p, 0.0, 0.0);
                    s.distance(p, q, f64::NAN);
                })
            },
        },
        Case {
            name: "bad_inf_value",
            expect: "no panic",
            build: || {
                bad(|s| {
                    let p = s.point(0.0, 0.0);
                    let q = s.point(100.0, 0.0);
                    s.fix(p, 0.0, f64::INFINITY);
                    s.distance(p, q, 500.0);
                })
            },
        },
        Case {
            name: "bad_zero_length_line",
            expect: "no panic, degenerate",
            build: || {
                bad(|s| {
                    let p = s.point(10.0, 10.0);
                    let q = s.point(10.0, 10.0);
                    let a = s.point(0.0, 0.0);
                    let b = s.point(100.0, 0.0);
                    let l = s.line(p, q);
                    let m = s.line(a, b);
                    s.fix(a, 0.0, 0.0);
                    s.fix(b, 100.0, 0.0);
                    s.angle(l, m, 0.5);
                    s.equal_length(l, m);
                })
            },
        },
        Case {
            name: "bad_zero_length_axis",
            expect: "no panic",
            build: || {
                bad(|s| {
                    let p = s.point(0.0, 0.0);
                    let q = s.point(0.0, 0.0);
                    let a = s.point(-50.0, 0.0);
                    let b = s.point(50.0, 0.0);
                    let axis = s.line(p, q);
                    s.symmetric(axis, a, b);
                    s.point_line(a, axis, 10.0);
                })
            },
        },
        Case {
            name: "bad_contradiction",
            expect: "unsatisfied listed",
            build: || {
                bad(|s| {
                    let p = s.point(0.0, 0.0);
                    let q = s.point(100.0, 0.0);
                    s.fix(p, 0.0, 0.0);
                    s.distance(p, q, 100.0);
                    s.distance(p, q, 200.0);
                })
            },
        },
        Case {
            name: "bad_missing_guess",
            expect: "error MissingGuess",
            build: || {
                bad(|s| {
                    let p = s.point(0.0, 0.0);
                    let ghost = DatumPoint::new_xy(40, 41);
                    s.add(Constraint::Distance(p, ghost, 100.0), Check::None);
                })
            },
        },
        Case {
            name: "bad_duplicate_guess",
            expect: "no panic",
            build: || {
                bad(|s| {
                    let p = s.point(0.0, 0.0);
                    let q = s.point(100.0, 0.0);
                    s.guesses.push((q.id_x(), 7.0));
                    s.distance(p, q, 300.0);
                })
            },
        },
        Case {
            name: "bad_sparse_huge_id",
            expect: "no panic (memory O(max id))",
            build: || {
                bad(|s| {
                    let p = s.point(0.0, 0.0);
                    let q = DatumPoint::new_xy(5_000_000, 5_000_001);
                    s.guesses.push((q.id_x(), 100.0));
                    s.guesses.push((q.id_y(), 0.0));
                    s.add(Constraint::Distance(p, q, 300.0), Check::None);
                })
            },
        },
        Case {
            name: "bad_negative_distance",
            expect: "no panic",
            build: || {
                bad(|s| {
                    let p = s.point(0.0, 0.0);
                    let q = s.point(100.0, 0.0);
                    s.fix(p, 0.0, 0.0);
                    s.distance(p, q, -100.0);
                })
            },
        },
        Case {
            name: "bad_no_constraints",
            expect: "no panic",
            build: || {
                bad(|s| {
                    s.point(1.0, 2.0);
                })
            },
        },
    ]
}

/// Number of cases.
pub fn case_count() -> usize {
    cases().len()
}

/// Result of one solve, as plain data.
struct SolveReport {
    outcome: String,
    priority_solved: u32,
    iterations: usize,
    unsatisfied: Vec<usize>,
    warnings: usize,
    free: Vec<Id>,
    values: Vec<f64>,
    max_len_err: f64,
    max_ang_err: f64,
    ok: bool,
}

fn solve_once(
    reqs: &[ConstraintRequest],
    guesses: &[(Id, f64)],
    checks: &[Check],
    config: Config,
) -> SolveReport {
    match ezpz::solve_analysis(reqs, guesses.to_vec(), config) {
        Ok(out) => {
            let o = &out.outcome;
            let values = o.final_values().to_vec();
            // final_values is indexed by guess position; rebuild an id-indexed vector.
            let max_id = guesses.iter().map(|g| g.0 as usize).max().unwrap_or(0);
            let mut by_id = vec![f64::NAN; max_id + 1];
            for (i, (id, _)) in guesses.iter().enumerate() {
                if let Some(v) = values.get(i) {
                    by_id[*id as usize] = *v;
                }
            }
            let (mut le, mut ae) = (0.0f64, 0.0f64);
            let mut nan = false;
            for c in checks {
                let (r, is_angle) = c.residual(&by_id);
                if r.is_nan() {
                    nan = true;
                } else if is_angle {
                    ae = ae.max(r);
                } else {
                    le = le.max(r);
                }
            }
            let ok = !nan && o.is_satisfied() && le <= VERTEX_TOL && ae <= ANGLE_TOL;
            SolveReport {
                outcome: if o.is_satisfied() {
                    "satisfied".into()
                } else {
                    "unsatisfied".into()
                },
                priority_solved: o.priority_solved(),
                iterations: o.iterations(),
                unsatisfied: o.unsatisfied().to_vec(),
                warnings: o.warnings().len(),
                free: out.analysis.underconstrained().to_vec(),
                values: by_id,
                max_len_err: if nan { f64::NAN } else { le },
                max_ang_err: if nan { f64::NAN } else { ae },
                ok,
            }
        }
        Err(e) => SolveReport {
            outcome: format!("error: {}", e.error),
            priority_solved: 0,
            iterations: 0,
            unsatisfied: Vec::new(),
            warnings: e.warnings.len(),
            free: Vec::new(),
            values: Vec::new(),
            max_len_err: f64::NAN,
            max_ang_err: f64::NAN,
            ok: false,
        },
    }
}

fn bits_hash(v: &[f64]) -> u64 {
    // FNV-1a over the raw bits: equal hash means bit-identical values.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for x in v {
        for b in x.to_bits().to_le_bytes() {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

/// Runs case `i` and returns its report block. `now_ms` is a monotonic clock in ms.
/// `reps` timed repetitions (median and max reported).
pub fn run_case(i: usize, now_ms: &dyn Fn() -> f64, reps: usize) -> String {
    let all = cases();
    let Some(case) = all.get(i) else {
        return String::new();
    };
    let b = (case.build)();
    let mut out = String::new();
    let s = &b.sketch;
    let eqs = s.reqs.len();
    let _ = writeln!(
        out,
        "CASE {} | expect: {} | entities {} vars {} constraints {}",
        case.name,
        case.expect,
        s.entities,
        s.guesses.len(),
        eqs
    );
    let first = solve_once(&s.reqs, &s.guesses, &s.checks, b.config);
    let again = solve_once(&s.reqs, &s.guesses, &s.checks, b.config);
    let same =
        bits_hash(&first.values) == bits_hash(&again.values) && first.outcome == again.outcome;
    let mut times = Vec::with_capacity(reps);
    for _ in 0..reps {
        let t0 = now_ms();
        let r = ezpz::solve_analysis(&s.reqs, s.guesses.clone(), b.config);
        let t1 = now_ms();
        std::hint::black_box(&r);
        times.push(t1 - t0);
    }
    report_solve(&mut out, "solve", &first, &times, same);
    // Warm-started flex solves (dimension drag).
    let mut reqs = s.reqs.clone();
    let mut checks = s.checks.clone();
    let mut prev = first;
    for (k, (idx, c, chk, label)) in b.flex.iter().enumerate() {
        reqs[*idx] = ConstraintRequest::new(*c, reqs[*idx].priority());
        checks[*idx] = *chk;
        let warm: Vec<(Id, f64)> = s
            .guesses
            .iter()
            .map(|(id, g)| {
                (
                    *id,
                    prev.values
                        .get(*id as usize)
                        .copied()
                        .filter(|v| v.is_finite())
                        .unwrap_or(*g),
                )
            })
            .collect();
        let r = solve_once(&reqs, &warm, &checks, b.config);
        let mut times = Vec::with_capacity(reps);
        for _ in 0..reps {
            let t0 = now_ms();
            let x = ezpz::solve_analysis(&reqs, warm.clone(), b.config);
            let t1 = now_ms();
            std::hint::black_box(&x);
            times.push(t1 - t0);
        }
        let r2 = solve_once(&reqs, &warm, &checks, b.config);
        let same = bits_hash(&r.values) == bits_hash(&r2.values);
        report_solve(
            &mut out,
            &format!("flex{} {}", k + 1, label),
            &r,
            &times,
            same,
        );
        prev = r;
    }
    out
}

fn report_solve(out: &mut String, label: &str, r: &SolveReport, times: &[f64], same: bool) {
    let mut t = times.to_vec();
    t.sort_by(f64::total_cmp);
    let med = t.get(t.len() / 2).copied().unwrap_or(f64::NAN);
    let max = t.last().copied().unwrap_or(f64::NAN);
    let free: Vec<String> = r.free.iter().map(|i| i.to_string()).collect();
    let _ = writeln!(
        out,
        "  {label}: {} | priority solved {} | iterations {} | unsatisfied {:?} | warnings {} | free vars [{}] | max err {:.3e} mm {:.3e} rad | within math::tol {} | repeat bit-identical {} | time median {:.4} ms max {:.4} ms (n={})",
        r.outcome, r.priority_solved, r.iterations, r.unsatisfied, r.warnings, free.join(","), r.max_len_err, r.max_ang_err, r.ok, same, med, max, times.len()
    );
    let _ = writeln!(out, "  {label}: values-hash {:016x}", bits_hash(&r.values));
    for (id, v) in r.values.iter().enumerate() {
        if v.is_finite() {
            let _ = writeln!(out, "V {label} {id} {:016x} {v:.9}", v.to_bits());
        }
    }
}

/// Deterministic LCG for the fuzz cases.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    /// A coordinate or dimension, sometimes garbage (NaN, inf, 0, huge, negative).
    fn value(&mut self) -> f64 {
        match self.below(20) {
            0 => f64::NAN,
            1 => f64::INFINITY,
            2 => f64::NEG_INFINITY,
            3 => 0.0,
            4 => 1e300,
            5 => -1e-300,
            6 => -(self.below(5000) as f64),
            _ => self.below(20_000) as f64 - 10_000.0 + self.below(1000) as f64 * 1e-3,
        }
    }
}

/// One random sketch with garbage values. `wild_ids`: datums may name ids with no guess.
/// Returns a one-word outcome; a panic propagates to the caller.
pub fn fuzz_one(seed: u64, wild_ids: bool) -> &'static str {
    let mut r = Lcg(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let n = 2 + r.below(7) as u32;
    let guesses: Vec<(Id, f64)> = (0..2 * n).map(|id| (id, r.value())).collect();
    let p = |r: &mut Lcg| {
        let lim = if wild_ids { 2 * n + 4 } else { n };
        let k = r.below(lim as u64) as u32;
        if k < n {
            DatumPoint::new_xy(2 * k, 2 * k + 1)
        } else {
            DatumPoint::new_xy(2 * k + 1, 2 * k)
        }
    };
    let m = 1 + r.below(12);
    let mut reqs = Vec::new();
    for _ in 0..m {
        let (a, b, c, d) = (p(&mut r), p(&mut r), p(&mut r), p(&mut r));
        let (l0, l1) = (DatumLineSegment::new(a, b), DatumLineSegment::new(c, d));
        let arc = DatumCircularArc {
            center: a,
            start: b,
            end: c,
        };
        let v = r.value();
        let ang = Angle::from_radians(r.value());
        let con = match r.below(18) {
            0 => Constraint::Distance(a, b, v),
            1 => Constraint::HorizontalDistance(a, b, v),
            2 => Constraint::VerticalDistance(a, b, v),
            3 => Constraint::Horizontal(l0),
            4 => Constraint::Vertical(l0),
            5 => Constraint::LinesAtAngle(l0, l1, AngleKind::Other(ang)),
            6 => Constraint::LinesAtAngle(l0, l1, AngleKind::Parallel),
            7 => Constraint::LinesAtAngle(l0, l1, AngleKind::Perpendicular),
            8 => Constraint::Fixed(a.id_x(), v),
            9 => Constraint::PointsCoincident(a, b),
            10 => Constraint::LinesEqualLength(l0, l1),
            11 => Constraint::ArcRadius(arc, v),
            12 => Constraint::Arc(arc),
            13 => Constraint::Midpoint(l0, c),
            14 => Constraint::PointLineDistance(c, l0, v),
            15 => Constraint::Symmetric(l0, c, d),
            16 => Constraint::PointArcCoincident(arc, d),
            _ => Constraint::ArcAngle(arc, ang),
        };
        reqs.push(ConstraintRequest::new(con, r.below(3) as u32));
    }
    match ezpz::solve_analysis(&reqs, guesses, Config::default()) {
        Ok(o) if o.outcome.is_satisfied() => "satisfied",
        Ok(_) => "unsatisfied",
        Err(_) => "error",
    }
}

/// Runs `count` fuzz sketches from `seed0`; returns "satisfied/unsatisfied/error" counts.
pub fn fuzz_batch(seed0: u64, count: u64, wild_ids: bool) -> [u64; 3] {
    let mut c = [0u64; 3];
    for s in seed0..seed0 + count {
        match fuzz_one(s, wild_ids) {
            "satisfied" => c[0] += 1,
            "unsatisfied" => c[1] += 1,
            _ => c[2] += 1,
        }
    }
    c
}
