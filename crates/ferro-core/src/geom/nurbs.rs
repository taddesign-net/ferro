use super::{Arc, GeomError, Line};
use crate::math::{tol, BoundingBox3, Point3, Transform, Vec3};
use serde::{Deserialize, Serialize};
use std::f64::consts::FRAC_PI_2;

/// Highest degree a [`NurbsCurve`] may have (Rhino's maximum).
pub const MAX_DEGREE: usize = 11;

/// Newton iterations allowed in a closest-point search.
const NEWTON_STEPS: usize = 40;

/// Gauss–Legendre abscissae and weights on [-1, 1], 8 points.
const GAUSS_X: [f64; 8] = [
    -0.960_289_856_497_536_3,
    -0.796_666_477_413_626_7,
    -0.525_532_409_916_329,
    -0.183_434_642_495_649_8,
    0.183_434_642_495_649_8,
    0.525_532_409_916_329,
    0.796_666_477_413_626_7,
    0.960_289_856_497_536_3,
];
const GAUSS_W: [f64; 8] = [
    0.101_228_536_290_376_26,
    0.222_381_034_453_374_47,
    0.313_706_645_877_887_3,
    0.362_683_783_378_362,
    0.362_683_783_378_362,
    0.313_706_645_877_887_3,
    0.222_381_034_453_374_47,
    0.101_228_536_290_376_26,
];

/// A NURBS curve (ADR 0014 §1): degree 1–11, control points (mm), one
/// positive weight per control point and the full clamped knot vector.
/// The public parameter `t ∈ [0, 1]` maps linearly onto
/// `[knots[degree], knots[n]]`; it is not arc length. Revit: `NurbSpline`;
/// IFC: `IfcBSplineCurveWithKnots` / `IfcRationalBSplineCurveWithKnots`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "NurbsRecord", into = "NurbsRecord")]
pub struct NurbsCurve {
    degree: usize,
    control_points: Vec<Point3>,
    weights: Vec<f64>,
    knots: Vec<f64>,
}

/// File shape of a [`NurbsCurve`]: weights omitted when all are 1.
#[derive(Serialize, Deserialize)]
struct NurbsRecord {
    degree: usize,
    control_points: Vec<Point3>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    weights: Option<Vec<f64>>,
    knots: Vec<f64>,
}

impl TryFrom<NurbsRecord> for NurbsCurve {
    type Error = GeomError;
    fn try_from(r: NurbsRecord) -> Result<NurbsCurve, GeomError> {
        let n = r.control_points.len();
        NurbsCurve::from_parts(
            r.degree,
            r.control_points,
            r.weights.unwrap_or_else(|| vec![1.0; n]),
            r.knots,
        )
    }
}

impl From<NurbsCurve> for NurbsRecord {
    fn from(c: NurbsCurve) -> NurbsRecord {
        let rational = c.is_rational();
        NurbsRecord {
            degree: c.degree,
            control_points: c.control_points,
            weights: rational.then_some(c.weights),
            knots: c.knots,
        }
    }
}

/// Homogeneous control point `[w·x, w·y, w·z, w]`.
type Hpt = [f64; 4];

fn lerp4(a: Hpt, b: Hpt, s: f64) -> Hpt {
    [
        a[0] + (b[0] - a[0]) * s,
        a[1] + (b[1] - a[1]) * s,
        a[2] + (b[2] - a[2]) * s,
        a[3] + (b[3] - a[3]) * s,
    ]
}

fn binom(n: usize, k: usize) -> f64 {
    (0..k).fold(1.0, |acc, i| acc * (n - i) as f64 / (i + 1) as f64)
}

impl NurbsCurve {
    /// Validated constructor (ADR 0014 §1.2). Fails with `InvalidNurbs`
    /// for a degree outside 1–11, fewer than `degree + 1` control points, a
    /// weight count that differs, a weight ≤ 0, knots that are not
    /// `n + degree + 1` non-decreasing values clamped at both ends with
    /// inner multiplicity ≤ `degree`, or a non-finite value; with
    /// `ShortCurve` when the curve is shorter than `SHORT_CURVE_TOL`.
    pub fn from_parts(
        degree: usize,
        control_points: Vec<Point3>,
        weights: Vec<f64>,
        knots: Vec<f64>,
    ) -> Result<NurbsCurve, GeomError> {
        let c = Self::checked(degree, control_points, weights, knots)?;
        if c.length() < tol::SHORT_CURVE_TOL {
            return Err(GeomError::ShortCurve);
        }
        Ok(c)
    }

    /// Non-rational curve with clamped uniform knots on [0, 1]. Fails as
    /// [`NurbsCurve::from_parts`].
    pub fn clamped_uniform(
        degree: usize,
        control_points: Vec<Point3>,
    ) -> Result<NurbsCurve, GeomError> {
        if degree == 0 || control_points.len() <= degree {
            return Err(GeomError::InvalidNurbs);
        }
        let n = control_points.len();
        let knots = uniform_knots(degree, n);
        Self::from_parts(degree, control_points, vec![1.0; n], knots)
    }

    fn checked(
        degree: usize,
        control_points: Vec<Point3>,
        weights: Vec<f64>,
        knots: Vec<f64>,
    ) -> Result<NurbsCurve, GeomError> {
        let n = control_points.len();
        let bad = !(1..=MAX_DEGREE).contains(&degree)
            || n < degree + 1
            || weights.len() != n
            || knots.len() != n + degree + 1
            || weights.iter().any(|w| !w.is_finite() || *w <= 0.0)
            || knots.iter().any(|k| !k.is_finite())
            || control_points
                .iter()
                .any(|p| !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()))
            || knots.windows(2).any(|w| w[1] < w[0]);
        if bad {
            return Err(GeomError::InvalidNurbs);
        }
        let (k0, k1) = (knots[0], knots[knots.len() - 1]);
        let range = k1 - k0;
        if range <= 0.0 {
            return Err(GeomError::InvalidNurbs);
        }
        let same = |a: f64, b: f64| (a - b).abs() <= tol::PARAM_TOL * range;
        let clamped = knots[..=degree].iter().all(|k| same(*k, k0))
            && knots[n..].iter().all(|k| same(*k, k1));
        if !clamped || same(knots[degree + 1], k0) || same(knots[n - 1], k1) && n > degree + 1 {
            return Err(GeomError::InvalidNurbs);
        }
        let mut run = 1;
        for w in knots[degree + 1..n].windows(2) {
            run = if same(w[0], w[1]) { run + 1 } else { 1 };
            if run > degree {
                return Err(GeomError::InvalidNurbs);
            }
        }
        Ok(NurbsCurve {
            degree,
            control_points,
            weights,
            knots,
        })
    }

    fn from_homogeneous(degree: usize, pw: &[Hpt], knots: Vec<f64>) -> NurbsCurve {
        NurbsCurve {
            degree,
            control_points: pw
                .iter()
                .map(|h| Point3::new(h[0] / h[3], h[1] / h[3], h[2] / h[3]))
                .collect(),
            weights: pw.iter().map(|h| h[3]).collect(),
            knots,
        }
    }

    fn homogeneous(&self) -> Vec<Hpt> {
        self.control_points
            .iter()
            .zip(&self.weights)
            .map(|(p, w)| [p.x * w, p.y * w, p.z * w, *w])
            .collect()
    }

    /// Degree (1–11).
    pub fn degree(&self) -> usize {
        self.degree
    }
    /// Control points (mm).
    pub fn control_points(&self) -> &[Point3] {
        &self.control_points
    }
    /// Weights, one per control point (all 1 for a non-rational curve).
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }
    /// Full clamped knot vector.
    pub fn knots(&self) -> &[f64] {
        &self.knots
    }
    /// `true` when some weight differs from 1.
    pub fn is_rational(&self) -> bool {
        self.weights.iter().any(|w| (w - 1.0).abs() > 1e-12)
    }

    /// Knot domain `[knots[degree], knots[n]]`.
    pub fn domain(&self) -> (f64, f64) {
        (
            self.knots[self.degree],
            self.knots[self.control_points.len()],
        )
    }

    fn u_of(&self, t: f64) -> f64 {
        let (a, b) = self.domain();
        a + (b - a) * t.clamp(0.0, 1.0)
    }
    fn t_of(&self, u: f64) -> f64 {
        let (a, b) = self.domain();
        ((u - a) / (b - a)).clamp(0.0, 1.0)
    }

    /// Normalised parameters of the distinct inner knots (span joints,
    /// Rhino knot snaps), increasing.
    pub fn knot_params(&self) -> Vec<f64> {
        self.span_bounds()
            .iter()
            .map(|u| self.t_of(*u))
            .filter(|t| *t > tol::PARAM_TOL && *t < 1.0 - tol::PARAM_TOL)
            .collect()
    }

    /// Distinct knot values over the domain, both ends included.
    fn span_bounds(&self) -> Vec<f64> {
        let (a, b) = self.domain();
        let eps = tol::PARAM_TOL * (b - a);
        let mut out = vec![a];
        for k in &self.knots[self.degree + 1..self.control_points.len()] {
            if *k - out[out.len() - 1] > eps && b - *k > eps {
                out.push(*k);
            }
        }
        out.push(b);
        out
    }

    fn find_span(&self, u: f64) -> usize {
        find_span(&self.knots, self.control_points.len(), self.degree, u)
    }

    fn basis_ders(&self, span: usize, u: f64, nd: usize) -> Vec<Vec<f64>> {
        basis_ders(&self.knots, self.degree, span, u, nd)
    }

    /// The point (index 0, as a vector from the origin) and derivatives up
    /// to order `d` with respect to the knot parameter `u`
    /// (The NURBS Book A3.2 / A4.2).
    fn ders_u(&self, u: f64, d: usize) -> Vec<Vec3> {
        let span = self.find_span(u);
        let p = self.degree;
        let nd = d.min(p);
        let b = self.basis_ders(span, u, nd);
        let mut aw = vec![Vec3::ZERO; d + 1];
        let mut w = vec![0.0; d + 1];
        for k in 0..=nd {
            for (j, bkj) in b[k].iter().enumerate().take(p + 1) {
                let i = span - p + j;
                let wi = self.weights[i] * bkj;
                aw[k] += self.control_points[i].to_vec() * wi;
                w[k] += wi;
            }
        }
        let mut ck = vec![Vec3::ZERO; d + 1];
        for k in 0..=d {
            let mut v = aw[k];
            for i in 1..=k {
                v -= ck[k - i] * (binom(k, i) * w[i]);
            }
            ck[k] = v / w[0];
        }
        ck
    }

    fn point_u(&self, u: f64) -> Point3 {
        let v = self.ders_u(u, 0)[0];
        Point3::new(v.x, v.y, v.z)
    }

    /// Point at normalised parameter `t` ∈ [0, 1] (clamped).
    pub fn point_at(&self, t: f64) -> Point3 {
        self.point_u(self.u_of(t))
    }
    /// First point.
    pub fn start(&self) -> Point3 {
        self.control_points[0]
    }
    /// Last point.
    pub fn end(&self) -> Point3 {
        self.control_points[self.control_points.len() - 1]
    }
    /// `true` when the ends meet within `VERTEX_TOL`.
    pub fn is_closed(&self) -> bool {
        self.start().is_almost_equal(self.end())
    }

    /// Derivatives of orders 1..=`order` with respect to the normalised
    /// parameter `t` (index 0 is the first derivative, mm per unit `t`).
    pub fn derivatives_at(&self, t: f64, order: usize) -> Vec<Vec3> {
        let (a, b) = self.domain();
        let s = b - a;
        let d = self.ders_u(self.u_of(t), order);
        let mut f = 1.0;
        d.into_iter()
            .skip(1)
            .map(|v| {
                f *= s;
                v * f
            })
            .collect()
    }

    /// Arc length (mm), adaptive Gauss–Legendre per knot span.
    pub fn length(&self) -> f64 {
        let (a, b) = self.domain();
        self.length_u(a, b)
    }

    /// Arc length (mm) between normalised parameters `t0` and `t1`
    /// (negative when `t1 < t0`).
    pub fn length_between(&self, t0: f64, t1: f64) -> f64 {
        if t1 < t0 {
            return -self.length_between(t1, t0);
        }
        self.length_u(self.u_of(t0), self.u_of(t1))
    }

    fn length_u(&self, ua: f64, ub: f64) -> f64 {
        let bounds = self.span_bounds();
        let mut total = 0.0;
        for w in bounds.windows(2) {
            let (lo, hi) = (w[0].max(ua), w[1].min(ub));
            if hi > lo {
                let whole = self.gauss(lo, hi);
                total += self.adaptive(lo, hi, whole, 0);
            }
        }
        total
    }

    fn speed(&self, u: f64) -> f64 {
        self.ders_u(u, 1)[1].length()
    }

    fn gauss(&self, a: f64, b: f64) -> f64 {
        let h = 0.5 * (b - a);
        let m = 0.5 * (a + b);
        GAUSS_X
            .iter()
            .zip(GAUSS_W)
            .map(|(x, w)| w * self.speed(m + h * x))
            .sum::<f64>()
            * h
    }

    fn adaptive(&self, a: f64, b: f64, whole: f64, depth: u32) -> f64 {
        let m = 0.5 * (a + b);
        let (l, r) = (self.gauss(a, m), self.gauss(m, b));
        if depth >= 12 || (l + r - whole).abs() <= 1e-11 * (l + r) + 1e-12 {
            l + r
        } else {
            self.adaptive(a, m, l, depth + 1) + self.adaptive(m, b, r, depth + 1)
        }
    }

    /// Normalised parameter of the point nearest `p`: samples on every knot
    /// span, then Newton from the best local minima, iteration-capped and
    /// deterministic.
    pub fn closest_param(&self, p: Point3) -> f64 {
        let bounds = self.span_bounds();
        let per = 2 * self.degree + 4;
        let mut us = Vec::with_capacity(bounds.len() * per);
        for w in bounds.windows(2) {
            for i in 0..per {
                us.push(w[0] + (w[1] - w[0]) * i as f64 / per as f64);
            }
        }
        us.push(bounds[bounds.len() - 1]);
        let d: Vec<f64> = us.iter().map(|u| self.point_u(*u).distance_to(p)).collect();
        let mut cands: Vec<usize> = (0..us.len())
            .filter(|&i| (i == 0 || d[i] <= d[i - 1]) && (i + 1 == us.len() || d[i] <= d[i + 1]))
            .collect();
        cands.sort_by(|a, b| d[*a].total_cmp(&d[*b]));
        cands.truncate(4);
        let mut best = (us[0], d[0]);
        for i in cands {
            let u = self.newton_closest(p, us[i]);
            let dist = self.point_u(u).distance_to(p);
            if dist < best.1 {
                best = (u, dist);
            }
        }
        self.t_of(best.0)
    }

    /// Like [`NurbsCurve::closest_param`] but searching only from the
    /// normalised parameter `t_guess` (a local minimum near it).
    pub fn closest_param_near(&self, p: Point3, t_guess: f64) -> f64 {
        self.t_of(self.newton_closest(p, self.u_of(t_guess)))
    }

    fn newton_closest(&self, p: Point3, u0: f64) -> f64 {
        let (a, b) = self.domain();
        let mut u = u0;
        let mut best = (u, self.point_u(u).distance_to(p));
        for _ in 0..NEWTON_STEPS {
            let d = self.ders_u(u, 2);
            let diff = Vec3::new(d[0].x - p.x, d[0].y - p.y, d[0].z - p.z);
            let f = d[1].dot(diff);
            let mut fp = d[2].dot(diff) + d[1].length_squared();
            if fp <= 0.0 {
                fp = d[1].length_squared().max(1e-300);
            }
            let next = (u - f / fp).clamp(a, b);
            let dist = self.point_u(next).distance_to(p);
            if dist < best.1 {
                best = (next, dist);
            }
            if (next - u).abs() <= 1e-15 * (b - a) {
                break;
            }
            u = next;
        }
        best.0
    }

    /// Same curve traversed the other way.
    pub fn reversed(&self) -> NurbsCurve {
        let (k0, k1) = (self.knots[0], self.knots[self.knots.len() - 1]);
        NurbsCurve {
            degree: self.degree,
            control_points: self.control_points.iter().rev().copied().collect(),
            weights: self.weights.iter().rev().copied().collect(),
            knots: self.knots.iter().rev().map(|k| k0 + k1 - k).collect(),
        }
    }

    /// Exact image under any affine transform. Fails with `ShortCurve` when
    /// the image is shorter than `SHORT_CURVE_TOL`.
    pub fn transformed(&self, t: &Transform) -> Result<NurbsCurve, GeomError> {
        Self::from_parts(
            self.degree,
            self.control_points.iter().map(|p| t.apply(*p)).collect(),
            self.weights.clone(),
            self.knots.clone(),
        )
    }

    /// Box of the control hull (contains the curve).
    pub fn bounding_box(&self) -> BoundingBox3 {
        let first = self.control_points[0];
        self.control_points[1..].iter().fold(
            BoundingBox3 {
                min: first,
                max: first,
            },
            |b, p| b.including(*p),
        )
    }

    fn multiplicity(&self, u: f64) -> usize {
        let (a, b) = self.domain();
        let eps = tol::PARAM_TOL * (b - a);
        self.knots.iter().filter(|k| (**k - u).abs() <= eps).count()
    }

    /// Snap `u` onto an existing knot within the knot tolerance.
    fn snap_knot(&self, u: f64) -> f64 {
        let (a, b) = self.domain();
        let eps = tol::PARAM_TOL * (b - a);
        self.knots
            .iter()
            .copied()
            .find(|k| (*k - u).abs() <= eps)
            .unwrap_or(u)
    }

    /// Insert knot `u` `r` times (The NURBS Book A5.1); the shape does not
    /// change. `u` must lie strictly inside the domain and the resulting
    /// multiplicity must not exceed the degree.
    fn insert_knot(&self, u: f64, r: usize) -> NurbsCurve {
        if r == 0 {
            return self.clone();
        }
        let p = self.degree;
        let pw = self.homogeneous();
        let np = pw.len() - 1;
        let k = self.find_span(u);
        let s = self.multiplicity(u);
        let uk = &self.knots;
        let mut knots = Vec::with_capacity(uk.len() + r);
        knots.extend_from_slice(&uk[..=k]);
        knots.extend(std::iter::repeat_n(u, r));
        knots.extend_from_slice(&uk[k + 1..]);
        let mut q = vec![[0.0; 4]; np + 1 + r];
        q[..=k - p].copy_from_slice(&pw[..=k - p]);
        q[k - s + r..=np + r].copy_from_slice(&pw[k - s..=np]);
        let mut rw: Vec<Hpt> = (0..=p - s).map(|i| pw[k - p + i]).collect();
        let mut l = k - p;
        for j in 1..=r {
            l = k - p + j;
            for i in 0..=p - j - s {
                let alpha = (u - uk[l + i]) / (uk[i + k + 1] - uk[l + i]);
                rw[i] = lerp4(rw[i], rw[i + 1], alpha);
            }
            q[l] = rw[0];
            q[k + r - j - s] = rw[p - j - s];
        }
        if l + 1 < k - s {
            q[l + 1..k - s].copy_from_slice(&rw[1..k - s - l]);
        }
        Self::from_homogeneous(p, &q, knots)
    }

    /// Split at normalised parameter `t` by knot insertion (A5.1). Fails with
    /// `Degenerate` when `t` is not strictly inside (0, 1) and `ShortCurve`
    /// when a piece would be shorter than `SHORT_CURVE_TOL`.
    pub fn split_at(&self, t: f64) -> Result<(NurbsCurve, NurbsCurve), GeomError> {
        if !(t > tol::PARAM_TOL && t < 1.0 - tol::PARAM_TOL) {
            return Err(GeomError::Degenerate);
        }
        let u = self.snap_knot(self.u_of(t));
        let p = self.degree;
        let s = self.multiplicity(u);
        let c = self.insert_knot(u, p.saturating_sub(s));
        let (a, b) = c.domain();
        let eps = tol::PARAM_TOL * (b - a);
        let below = c.knots.iter().filter(|k| **k < u - eps).count();
        let above = c.knots.iter().filter(|k| **k > u + eps).count();
        let pw = c.homogeneous();
        let mut lk: Vec<f64> = c.knots[..below].to_vec();
        lk.extend(std::iter::repeat_n(u, p + 1));
        let mut rk: Vec<f64> = vec![u; p + 1];
        rk.extend_from_slice(&c.knots[c.knots.len() - above..]);
        let left = Self::from_homogeneous(p, &pw[..below], lk);
        let right = Self::from_homogeneous(p, &pw[pw.len() - above..], rk);
        let check =
            |c: NurbsCurve| Self::from_parts(c.degree, c.control_points, c.weights, c.knots);
        Ok((check(left)?, check(right)?))
    }

    /// The part between normalised parameters `t0 < t1`. Fails with
    /// `Degenerate` when `t0 ≥ t1` and `ShortCurve` when the part is shorter
    /// than `SHORT_CURVE_TOL`.
    pub fn sub_curve(&self, t0: f64, t1: f64) -> Result<NurbsCurve, GeomError> {
        let (t0, t1) = (t0.clamp(0.0, 1.0), t1.clamp(0.0, 1.0));
        if t1 - t0 <= tol::PARAM_TOL {
            return Err(GeomError::Degenerate);
        }
        if self.length_between(t0, t1) < tol::SHORT_CURVE_TOL {
            return Err(GeomError::ShortCurve);
        }
        let mut c = self.clone();
        if t1 < 1.0 - tol::PARAM_TOL {
            c = c.split_at(t1)?.0;
        }
        if t0 > tol::PARAM_TOL {
            let u0 = self.u_of(t0);
            let tt = c.t_of(u0);
            c = c.split_at(tt)?.1;
        }
        Ok(c)
    }

    /// The Bezier pieces (homogeneous points and their knot interval) of the
    /// curve, by inserting every inner knot up to the degree.
    fn bezier_pieces(&self) -> Vec<(Vec<Hpt>, f64, f64)> {
        let p = self.degree;
        let bounds = self.span_bounds();
        let mut c = self.clone();
        for u in &bounds[1..bounds.len() - 1] {
            let s = c.multiplicity(*u);
            c = c.insert_knot(*u, p.saturating_sub(s));
        }
        let pw = c.homogeneous();
        bounds
            .windows(2)
            .enumerate()
            .map(|(i, w)| (pw[i * p..=i * p + p].to_vec(), w[0], w[1]))
            .collect()
    }

    fn from_bezier_pieces(degree: usize, pieces: &[(Vec<Hpt>, f64, f64)]) -> NurbsCurve {
        let mut pw: Vec<Hpt> = Vec::new();
        let mut knots = vec![pieces[0].1; degree + 1];
        for (i, (pts, _, b)) in pieces.iter().enumerate() {
            let skip = usize::from(i > 0);
            pw.extend_from_slice(&pts[skip..]);
            let mult = if i + 1 == pieces.len() {
                degree + 1
            } else {
                degree
            };
            knots.extend(std::iter::repeat_n(*b, mult));
        }
        Self::from_homogeneous(degree, &pw, knots)
    }

    /// The same shape at a higher `degree` (Bezier decomposition and
    /// elevation); inner knots get multiplicity `degree`. Fails with
    /// `InvalidNurbs` when `degree` is below the current one or above
    /// [`MAX_DEGREE`].
    pub fn elevated(&self, degree: usize) -> Result<NurbsCurve, GeomError> {
        if degree < self.degree || degree > MAX_DEGREE {
            return Err(GeomError::InvalidNurbs);
        }
        if degree == self.degree {
            return Ok(self.clone());
        }
        let mut pieces = self.bezier_pieces();
        for piece in &mut pieces {
            for q in self.degree..degree {
                let old = &piece.0;
                let mut new = Vec::with_capacity(q + 2);
                new.push(old[0]);
                for i in 1..=q {
                    let a = i as f64 / (q + 1) as f64;
                    new.push(lerp4(old[i], old[i - 1], a));
                }
                new.push(old[q]);
                piece.0 = new;
            }
        }
        Ok(Self::from_bezier_pieces(degree, &pieces))
    }

    /// Joined with `other`, which must start where this curve ends (within
    /// `VERTEX_TOL`); the lower degree is elevated first. The joint is a
    /// knot of multiplicity `degree` (G0 at least). Fails with
    /// `LoopNotConnected` when the ends do not meet.
    pub fn joined(&self, other: &NurbsCurve) -> Result<NurbsCurve, GeomError> {
        if !self.end().is_almost_equal(other.start()) {
            return Err(GeomError::LoopNotConnected);
        }
        let p = self.degree.max(other.degree);
        let a = self.elevated(p)?;
        let b = other.elevated(p)?;
        let (a0, a1) = a.domain();
        let (b0, b1) = b.domain();
        let scale = (a1 - a0) * (b.length() / a.length().max(tol::VERTEX_TOL)) / (b1 - b0);
        let map = |k: f64| a1 + (k - b0) * scale;
        let wa = a.weights[a.weights.len() - 1];
        let wb = b.weights[0];
        let mut pts = a.control_points.clone();
        pts.extend_from_slice(&b.control_points[1..]);
        let mut weights = a.weights.clone();
        weights.extend(b.weights[1..].iter().map(|w| w * wa / wb));
        let mut knots = a.knots[..a.knots.len() - (p + 1)].to_vec();
        knots.extend(std::iter::repeat_n(a1, p));
        knots.extend(b.knots[p + 1..].iter().map(|k| map(*k)));
        Self::from_parts(p, pts, weights, knots)
    }

    /// The polynomial continuation of the last knot span past the end, as
    /// a Bezier curve starting at [`NurbsCurve::end`] and reaching `s` times
    /// the last span's parameter length further (de Casteljau
    /// extrapolation, so joining it to the curve is smooth to every order).
    /// Fails with `Degenerate` for `s` not finite and positive and
    /// `InvalidNurbs` when a weight would not stay positive (a rational
    /// curve continued too far).
    pub fn end_extension(&self, s: f64) -> Result<NurbsCurve, GeomError> {
        if !(s.is_finite() && s > 0.0) {
            return Err(GeomError::Degenerate);
        }
        let p = self.degree;
        let pieces = self.bezier_pieces();
        let Some((q, _, _)) = pieces.last() else {
            return Err(GeomError::Degenerate);
        };
        let casteljau = |pts: &[Hpt], lam: f64| -> (Vec<Hpt>, Vec<Hpt>) {
            let mut row = pts.to_vec();
            let mut left = vec![row[0]];
            let mut right = vec![row[row.len() - 1]];
            for _ in 1..pts.len() {
                row = row.windows(2).map(|w| lerp4(w[0], w[1], lam)).collect();
                left.push(row[0]);
                right.push(row[row.len() - 1]);
            }
            right.reverse();
            (left, right)
        };
        let lam = 1.0 + s;
        let (whole, _) = casteljau(q, lam);
        let (_, ext) = casteljau(&whole, 1.0 / lam);
        let mut knots = vec![0.0; p + 1];
        knots.extend(vec![1.0; p + 1]);
        if ext.iter().any(|h| !(h[3].is_finite() && h[3] > 0.0)) {
            return Err(GeomError::InvalidNurbs);
        }
        let c = Self::from_homogeneous(p, &ext, knots);
        Self::from_parts(c.degree, c.control_points, c.weights, c.knots)
    }

    /// Exact NURBS of a line: degree 1, two control points.
    pub fn from_line(l: &Line) -> NurbsCurve {
        NurbsCurve {
            degree: 1,
            control_points: vec![l.start(), l.end()],
            weights: vec![1.0, 1.0],
            knots: vec![0.0, 0.0, 1.0, 1.0],
        }
    }

    /// Exact rational quadratic NURBS of an arc, at most 90° per span
    /// (The NURBS Book A7.1). Its parameter is not proportional to angle.
    pub fn from_arc(a: &Arc) -> NurbsCurve {
        let sweep = a.sweep().rad();
        let spans = ((sweep / FRAC_PI_2) - 1e-9).ceil().max(1.0) as usize;
        let dt = sweep / spans as f64;
        let w1 = (0.5 * dt).cos();
        let plane = a.plane();
        let a0 = a.start_angle().rad();
        let at = |ang: f64, r: f64| {
            plane.to_world(crate::math::Point2::new(r * ang.cos(), r * ang.sin()))
        };
        let r = a.radius();
        let mut pts = vec![at(a0, r)];
        let mut weights = vec![1.0];
        let mut knots = vec![0.0; 3];
        for i in 1..=spans {
            let mid = a0 + (i as f64 - 0.5) * dt;
            pts.push(at(mid, r / w1));
            pts.push(at(a0 + i as f64 * dt, r));
            weights.extend([w1, 1.0]);
            let k = i as f64 / spans as f64;
            knots.extend(if i == spans {
                [k; 3].to_vec()
            } else {
                vec![k, k]
            });
        }
        NurbsCurve {
            degree: 2,
            control_points: pts,
            weights,
            knots,
        }
    }
}

/// Knot span index of `u` for `n` control points of degree `p`
/// (The NURBS Book A2.1).
pub(crate) fn find_span(knots: &[f64], n: usize, p: usize, u: f64) -> usize {
    let n = n - 1;
    if u >= knots[n + 1] {
        return n;
    }
    if u <= knots[p] {
        return p;
    }
    let (mut low, mut high) = (p, n + 1);
    let mut mid = (low + high) / 2;
    while u < knots[mid] || u >= knots[mid + 1] {
        if u < knots[mid] {
            high = mid;
        } else {
            low = mid;
        }
        mid = (low + high) / 2;
    }
    mid
}

/// Basis functions and their derivatives up to `nd` (capped at `p`) at `u`
/// in span `span` (The NURBS Book A2.3): `ders[k][j]` is the k-th
/// derivative of basis `span - p + j`.
pub(crate) fn basis_ders(knots: &[f64], p: usize, span: usize, u: f64, nd: usize) -> Vec<Vec<f64>> {
    let k = knots;
    let mut ndu = vec![vec![0.0; p + 1]; p + 1];
    let mut left = vec![0.0; p + 1];
    let mut right = vec![0.0; p + 1];
    ndu[0][0] = 1.0;
    for j in 1..=p {
        left[j] = u - k[span + 1 - j];
        right[j] = k[span + j] - u;
        let mut saved = 0.0;
        for r in 0..j {
            ndu[j][r] = right[r + 1] + left[j - r];
            let temp = ndu[r][j - 1] / ndu[j][r];
            ndu[r][j] = saved + right[r + 1] * temp;
            saved = left[j - r] * temp;
        }
        ndu[j][j] = saved;
    }
    let nd = nd.min(p);
    let mut ders = vec![vec![0.0; p + 1]; nd + 1];
    for j in 0..=p {
        ders[0][j] = ndu[j][p];
    }
    let mut a = [vec![0.0; p + 1], vec![0.0; p + 1]];
    for r in 0..=p {
        let (mut s1, mut s2) = (0usize, 1usize);
        a[0][0] = 1.0;
        for kk in 1..=nd {
            let mut d = 0.0;
            let rk = r as isize - kk as isize;
            let pk = p - kk;
            if r >= kk {
                a[s2][0] = a[s1][0] / ndu[pk + 1][rk as usize];
                d = a[s2][0] * ndu[rk as usize][pk];
            }
            let j1 = if rk >= -1 { 1 } else { (-rk) as usize };
            let j2 = if r as isize - 1 <= pk as isize {
                kk - 1
            } else {
                p - r
            };
            for j in j1..=j2 {
                let idx = (rk + j as isize) as usize;
                a[s2][j] = (a[s1][j] - a[s1][j - 1]) / ndu[pk + 1][idx];
                d += a[s2][j] * ndu[idx][pk];
            }
            if r <= pk {
                a[s2][kk] = -a[s1][kk - 1] / ndu[pk + 1][r];
                d += a[s2][kk] * ndu[r][pk];
            }
            ders[kk][r] = d;
            std::mem::swap(&mut s1, &mut s2);
        }
    }
    let mut f = p as f64;
    for (kk, row) in ders.iter_mut().enumerate().skip(1) {
        row.iter_mut().for_each(|v| *v *= f);
        f *= (p - kk) as f64;
    }
    ders
}

/// Clamped uniform knots on [0, 1] for `n` control points.
pub(crate) fn uniform_knots(degree: usize, n: usize) -> Vec<f64> {
    let inner = n - degree - 1;
    let mut k = vec![0.0; degree + 1];
    k.extend((1..=inner).map(|i| i as f64 / (inner + 1) as f64));
    k.extend(vec![1.0; degree + 1]);
    k
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::Plane;
    use crate::math::{Angle, UnitVec3};

    fn cubic() -> NurbsCurve {
        NurbsCurve::clamped_uniform(
            3,
            vec![
                Point3::new(0.0, 0.0, 0.0),
                Point3::new(1000.0, 2000.0, 0.0),
                Point3::new(3000.0, -1000.0, 0.0),
                Point3::new(4000.0, 1000.0, 500.0),
                Point3::new(6000.0, 0.0, 0.0),
            ],
        )
        .unwrap()
    }

    fn frames() -> Vec<Transform> {
        let far = Transform::translation(Vec3::new(5.0e6, -5.0e6, 0.0));
        [0.0, 30.0, 45.0]
            .iter()
            .flat_map(|deg| {
                let r = Transform::rotation(Point3::ORIGIN, UnitVec3::Z, Angle::from_deg(*deg));
                [r, r.then(&far)]
            })
            .collect()
    }

    #[test]
    fn bezier_point_and_derivatives_match_closed_form() {
        // Quadratic Bezier (0,0) (1000,2000) (2000,0): C(t) = 2t(1-t)P1 + t²P2.
        let c = NurbsCurve::clamped_uniform(
            2,
            vec![
                Point3::ORIGIN,
                Point3::new(1000.0, 2000.0, 0.0),
                Point3::new(2000.0, 0.0, 0.0),
            ],
        )
        .unwrap();
        assert!(c
            .point_at(0.5)
            .is_almost_equal(Point3::new(1000.0, 1000.0, 0.0)));
        let d = c.derivatives_at(0.25, 2);
        // C'(t) = 2(1-2t)P1 + 2tP2, C'' = -4P1 + 2P2.
        assert!(d[0].is_almost_equal(Vec3::new(2000.0, 2000.0, 0.0)));
        assert!(d[1].is_almost_equal(Vec3::new(0.0, -8000.0, 0.0)));
    }

    #[test]
    fn circle_as_rational_nurbs_equals_arc() {
        for t in frames() {
            let plane = Plane::XY.transformed(&t).unwrap();
            for sweep in [90.0, 135.0, 360.0] {
                let arc =
                    Arc::from_center(plane, 1500.0, Angle::from_deg(20.0), Angle::from_deg(sweep))
                        .unwrap();
                let n = NurbsCurve::from_arc(&arc);
                assert!(n.start().is_almost_equal(arc.start()));
                assert!(n.end().is_almost_equal(arc.end()));
                assert!(tol::eq_len(n.length(), arc.length()), "{}", n.length());
                for i in 0..=64 {
                    let p = n.point_at(i as f64 / 64.0);
                    assert!(tol::eq_len(p.distance_to(arc.center()), 1500.0));
                    let q = arc.point_at(arc.closest_param(p));
                    assert!(p.distance_to(q) <= tol::VERTEX_TOL);
                    let back = arc.point_at(i as f64 / 64.0);
                    assert!(n.point_at(n.closest_param(back)).distance_to(back) <= tol::VERTEX_TOL);
                }
                if sweep >= 360.0 {
                    assert!(n.is_closed());
                }
            }
        }
    }

    #[test]
    fn invalid_parts_fail() {
        let pts = vec![
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(2000.0, 1000.0, 0.0),
        ];
        let bad = |d, p: Vec<Point3>, w: Vec<f64>, k: Vec<f64>| {
            NurbsCurve::from_parts(d, p, w, k).unwrap_err().code()
        };
        let k = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        let w = vec![1.0; 3];
        assert_eq!(
            bad(0, pts.clone(), w.clone(), k.clone()),
            "ferro.geom.invalid_nurbs"
        );
        assert_eq!(
            bad(12, pts.clone(), w.clone(), k.clone()),
            "ferro.geom.invalid_nurbs"
        );
        assert_eq!(
            bad(3, pts.clone(), w.clone(), k.clone()),
            "ferro.geom.invalid_nurbs"
        );
        assert_eq!(
            bad(2, pts.clone(), vec![1.0; 2], k.clone()),
            "ferro.geom.invalid_nurbs"
        );
        assert_eq!(
            bad(2, pts.clone(), vec![1.0, 0.0, 1.0], k.clone()),
            "ferro.geom.invalid_nurbs"
        );
        assert_eq!(
            bad(2, pts.clone(), vec![1.0, -2.0, 1.0], k.clone()),
            "ferro.geom.invalid_nurbs"
        );
        // Decreasing, unclamped, wrong count.
        assert_eq!(
            bad(
                2,
                pts.clone(),
                w.clone(),
                vec![0.0, 0.0, 0.0, 1.0, 0.5, 1.0]
            ),
            "ferro.geom.invalid_nurbs"
        );
        assert_eq!(
            bad(
                2,
                pts.clone(),
                w.clone(),
                vec![0.0, 0.0, 0.5, 1.0, 1.0, 1.0]
            ),
            "ferro.geom.invalid_nurbs"
        );
        assert_eq!(
            bad(2, pts.clone(), w.clone(), vec![0.0, 0.0, 0.0, 1.0, 1.0]),
            "ferro.geom.invalid_nurbs"
        );
        assert_eq!(
            bad(
                2,
                pts.clone(),
                w.clone(),
                vec![0.0, 0.0, 0.0, f64::NAN, 1.0, 1.0]
            ),
            "ferro.geom.invalid_nurbs"
        );
        // Inner multiplicity above the degree.
        let p5: Vec<Point3> = (0..5)
            .map(|i| Point3::new(i as f64 * 1000.0, 0.0, 0.0))
            .collect();
        assert_eq!(
            bad(
                1,
                p5.clone(),
                vec![1.0; 5],
                vec![0.0, 0.0, 0.5, 0.5, 0.5, 1.0, 1.0]
            ),
            "ferro.geom.invalid_nurbs"
        );
        let tiny = vec![Point3::ORIGIN, Point3::new(0.4, 0.0, 0.0)];
        assert_eq!(
            bad(1, tiny, vec![1.0; 2], vec![0.0, 0.0, 1.0, 1.0]),
            "ferro.geom.short_curve"
        );
    }

    #[test]
    fn split_halves_join_back_into_the_curve() {
        for t in frames() {
            let c = cubic().transformed(&t).unwrap();
            for s in [0.1, 0.5, 0.5 + 1e-10, 0.73] {
                let (a, b) = c.split_at(s).unwrap();
                assert!(a.end().is_almost_equal(c.point_at(s)));
                assert!(b.start().is_almost_equal(c.point_at(s)));
                assert!(tol::eq_len(a.length() + b.length(), c.length()));
                for i in 0..=20 {
                    let q = a.point_at(i as f64 / 20.0);
                    assert!(c.point_at(c.closest_param(q)).distance_to(q) <= 1e-6);
                    let q = b.point_at(i as f64 / 20.0);
                    assert!(c.point_at(c.closest_param(q)).distance_to(q) <= 1e-6);
                }
                let j = a.joined(&b).unwrap();
                for i in 0..=40 {
                    let q = j.point_at(i as f64 / 40.0);
                    assert!(c.point_at(c.closest_param(q)).distance_to(q) <= 1e-6);
                }
            }
            assert_eq!(c.split_at(0.0), Err(GeomError::Degenerate));
            assert_eq!(c.split_at(1.0), Err(GeomError::Degenerate));
        }
    }

    #[test]
    fn split_near_end_is_a_short_curve() {
        let l = NurbsCurve::from_line(
            &Line::from_points(Point3::ORIGIN, Point3::new(1000.0, 0.0, 0.0)).unwrap(),
        );
        assert_eq!(l.split_at(0.0004).unwrap_err(), GeomError::ShortCurve);
        assert!(l.split_at(0.0006).is_ok());
    }

    #[test]
    fn closest_param_finds_the_global_minimum() {
        let c = cubic();
        for i in 0..=50 {
            let t = i as f64 / 50.0;
            let p = c.point_at(t);
            let found = c.closest_param(p);
            assert!(
                c.point_at(found).distance_to(p) <= 1e-7,
                "t {t} found {found}"
            );
        }
        // Off the curve: the found point is no farther than any sample.
        let p = Point3::new(2500.0, 3000.0, 100.0);
        let d = c.point_at(c.closest_param(p)).distance_to(p);
        for i in 0..=2000 {
            assert!(d <= c.point_at(i as f64 / 2000.0).distance_to(p) + 1e-9);
        }
    }

    #[test]
    fn reversed_elevated_and_transformed_keep_shape() {
        let c = cubic();
        let r = c.reversed();
        assert!(r.start().is_almost_equal(c.end()));
        assert!(r.point_at(0.3).is_almost_equal(c.point_at(0.7)));
        let e = c.elevated(5).unwrap();
        for i in 0..=30 {
            let t = i as f64 / 30.0;
            assert!(e.point_at(t).distance_to(c.point_at(t)) <= 1e-6);
        }
        assert_eq!(c.elevated(2), Err(GeomError::InvalidNurbs));
        // Non-conformal scale is exact for NURBS.
        let s = Transform {
            basis_x: Vec3::new(2.0, 0.0, 0.0),
            ..Transform::IDENTITY
        };
        let sc = c.transformed(&s).unwrap();
        for i in 0..=10 {
            let t = i as f64 / 10.0;
            assert!(sc.point_at(t).is_almost_equal(s.apply(c.point_at(t))));
        }
        let b = c.bounding_box();
        for i in 0..=50 {
            assert!(b.contains(c.point_at(i as f64 / 50.0)));
        }
    }

    #[test]
    fn length_matches_a_fine_polyline() {
        let c = cubic();
        let n = 20_000;
        let poly: f64 = (0..n)
            .map(|i| {
                c.point_at(i as f64 / n as f64)
                    .distance_to(c.point_at((i + 1) as f64 / n as f64))
            })
            .sum();
        assert!((c.length() - poly).abs() < 1e-3, "{} {}", c.length(), poly);
        assert!(tol::eq_len(
            c.length_between(0.0, 0.4) + c.length_between(0.4, 1.0),
            c.length()
        ));
    }

    #[test]
    fn serde_omits_unit_weights_and_validates() {
        let c = cubic();
        let s = serde_json::to_value(&c).unwrap();
        assert!(s.get("weights").is_none());
        let back: NurbsCurve = serde_json::from_value(s).unwrap();
        assert_eq!(back, c);
        let arc = NurbsCurve::from_arc(&Arc::circle(Plane::XY, 100.0).unwrap());
        let s = serde_json::to_value(&arc).unwrap();
        assert!(s.get("weights").is_some());
        assert_eq!(serde_json::from_value::<NurbsCurve>(s).unwrap(), arc);
        let bad = serde_json::json!({
            "degree": 2,
            "control_points": [{"x":0.0,"y":0.0,"z":0.0},{"x":1000.0,"y":0.0,"z":0.0}],
            "knots": [0.0, 0.0, 1.0, 1.0]
        });
        assert!(serde_json::from_value::<NurbsCurve>(bad).is_err());
    }

    #[test]
    fn tolerance_edges_on_closure() {
        let base = vec![
            Point3::ORIGIN,
            Point3::new(1000.0, 0.0, 0.0),
            Point3::new(1000.0, 1000.0, 0.0),
        ];
        for (gap, closed) in [(0.005, true), (0.01, true), (0.02, false)] {
            let mut pts = base.clone();
            pts.push(Point3::new(gap, 0.0, 0.0));
            let c = NurbsCurve::clamped_uniform(3, pts).unwrap();
            assert_eq!(c.is_closed(), closed, "gap {gap}");
        }
    }
}
