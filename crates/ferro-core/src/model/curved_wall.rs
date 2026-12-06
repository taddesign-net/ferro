//! Arc and NURBS wall bodies with their openings cut (ADR 0001 amendment 1):
//! the wall's side faces are faceted between stations along the location
//! curve, the openings' side stations among them, so every jamb is square to
//! the curve and head and sill follow it through the whole thickness.

use super::generate::{Builder, Cut, WallLayout};
use super::join::EndCorners;
use crate::geom::predicates::polygon_is_simple;
use crate::geom::{Curve, TessellationSpec, TESSELLATION_ANGLE};
use crate::math::{tol, Point2, Point3, Vec2, Vec3};
use crate::topo::Body;

/// Smooth groups of the exterior and interior side facets.
const EXT_GROUP: u32 = 1;
const INT_GROUP: u32 = 2;

/// One station of the faceting: plan point on the location curve, unit
/// tangent and left normal.
#[derive(Clone, Copy)]
struct Station {
    u: f64,
    p: Point2,
    d: Vec2,
    n: Vec2,
}

/// Parameters of the uncut wall's faceting: the arc's angle rule of
/// `Curve::tessellate` (so a cut keeps the arc wall's facets), the facet
/// preset for NURBS.
fn facet_params(c: &Curve) -> Vec<f64> {
    match c {
        Curve::Arc(a) => {
            let n = ((a.sweep().rad() / TESSELLATION_ANGLE).ceil() as usize).max(1);
            (0..=n).map(|i| i as f64 / n as f64).collect()
        }
        _ => c.tessellate_params_with(&TessellationSpec::FACET),
    }
}

/// `true` when the wall faces between stations `a` and `b` fold (ADR 0001
/// am. 1 §5): on the inside of a bend a face lies at least the radius of
/// curvature, less `VERTEX_TOL`, from the location curve.
pub(super) fn too_tight(lay: &WallLayout, a: f64, b: f64) -> bool {
    folds_within(lay, a, b, 1.0)
}

/// `true` when somewhere on the whole curve a face inside a bend comes
/// within 10 % of the radius of curvature: the uncut builders may refuse
/// such a wall, so it still goes through them for their exact error.
pub(super) fn near_fold(lay: &WallLayout) -> bool {
    folds_within(lay, 0.0, lay.length(), 0.9)
}

/// `true` when between stations `a` and `b` a face inside a bend lies at
/// least `ratio` × the radius of curvature, less `VERTEX_TOL`, from the
/// location curve.
fn folds_within(lay: &WallLayout, a: f64, b: f64, ratio: f64) -> bool {
    if lay.frame().is_some() {
        return false;
    }
    let (Some(ta), Some(tb)) = (lay.param_at(a), lay.param_at(b)) else {
        return true;
    };
    // Eight samples in every facet interval, so a short sharp bend cannot
    // slip between facet points.
    let mut knots: Vec<f64> = facet_params(&lay.curve)
        .into_iter()
        .filter(|t| *t > ta && *t < tb)
        .collect();
    knots.insert(0, ta);
    knots.push(tb);
    let ts: Vec<f64> = knots
        .windows(2)
        .flat_map(|w| (0..8).map(move |i| w[0] + (w[1] - w[0]) * i as f64 / 8.0))
        .chain([tb])
        .collect();
    ts.iter().any(|&t| {
        let d = lay.curve.derivatives_at(t, 2);
        let (Some(d1), Some(d2)) = (d.first(), d.get(1)) else {
            return true;
        };
        let speed = (d1.x * d1.x + d1.y * d1.y).sqrt();
        if speed < tol::PARAM_TOL {
            return true;
        }
        // Signed plan curvature, positive turning left (towards +offsets).
        let k = (d1.x * d2.y - d1.y * d2.x) / (speed * speed * speed);
        if k.abs() < f64::MIN_POSITIVE {
            return false;
        }
        let r = 1.0 / k.abs();
        [lay.ext, lay.int]
            .iter()
            .any(|off| off * k > 0.0 && off.abs() >= r * ratio - tol::VERTEX_TOL)
    })
}

/// Station ranges (mm) of the exterior and interior faces: the whole
/// curve, or up to the corners of joined ends (ADR 0001 am. 2), which may
/// lie past the curve ends along its end tangents. Square ends when the
/// corners cross.
pub(super) fn face_ranges(lay: &WallLayout, ends: [Option<EndCorners>; 2]) -> [(f64, f64); 2] {
    let len = lay.length();
    let at = |p: Point2, or: f64| lay.station_of(p).unwrap_or(or);
    let (mut e0, mut i0, mut e1, mut i1) = (0.0, 0.0, len, len);
    if let Some((pe, pi)) = ends[0] {
        (e0, i0) = (at(pe, 0.0), at(pi, 0.0));
    }
    if let Some((pe, pi)) = ends[1] {
        (e1, i1) = (at(pe, len), at(pi, len));
    }
    if e1 - e0 < tol::SHORT_CURVE_TOL || i1 - i0 < tol::SHORT_CURVE_TOL {
        return [(0.0, len), (0.0, len)];
    }
    [(e0, e1), (i0, i1)]
}

/// `true` when the plan outline of faces `fe` / `fi` (exterior forward,
/// interior back; a closed wall: each ring) does not cross or touch itself.
fn outline_is_simple(lay: &WallLayout, fe: &[Station], fi: &[Station]) -> bool {
    let ring =
        |st: &[Station], off: f64| -> Vec<Point2> { st.iter().map(|s| s.p + s.n * off).collect() };
    let (e, i) = (ring(fe, lay.ext), ring(fi, lay.int));
    if lay.curve.is_closed() {
        let open = |v: &[Point2]| v[..v.len() - 1].to_vec();
        return polygon_is_simple(&open(&e)) && polygon_is_simple(&open(&i));
    }
    let mut lp = e;
    lp.extend(i.into_iter().rev());
    polygon_is_simple(&lp)
}

/// Why [`curved_wall`] gave no body.
#[derive(Debug)]
pub(super) enum CutFailure {
    /// The plan outline crosses or touches itself: the wall is refused.
    NotSimple,
    /// The body did not build: the wall falls back to its uncut body.
    Build,
}

/// A closed wall's `cuts` with the station `s0` where its body starts: 0
/// unless an opening crosses or touches the seam, else the facet point
/// nearest the middle of the widest gap between openings (the middle when
/// no facet point lies clear inside it, adding one vertex). Each cut is
/// moved by a multiple of the curve length into `s0..s0 + length`, so an
/// opening across the seam is cut on both sides of it as one hole. Sorted
/// by station.
pub(super) fn seam_cuts(lay: &WallLayout, cuts: &[Cut]) -> (Vec<Cut>, f64) {
    let len = lay.length();
    let margin = tol::SHORT_CURVE_TOL * 2.0;
    let clear = cuts.iter().all(|c| c.a >= margin && c.b <= len - margin);
    let s0 = if clear || cuts.is_empty() {
        0.0
    } else {
        let mut iv: Vec<(f64, f64)> = cuts.iter().map(|c| (c.a, c.b)).collect();
        iv.sort_by(|x, y| x.0.total_cmp(&y.0));
        let wrap = iv.last().zip(iv.first()).map(|(l, f)| (l.1, f.0 + len));
        iv.windows(2)
            .map(|w| (w[0].1, w[1].0))
            .chain(wrap)
            .max_by(|x, y| (x.1 - x.0).total_cmp(&(y.1 - y.0)))
            .map_or(0.0, |(a, b)| {
                let mid = (a + b) * 0.5;
                facet_params(&lay.curve)
                    .into_iter()
                    .map(|t| lay.curve.length_between(0.0, t))
                    .flat_map(|u| [u, u + len])
                    .filter(|u| *u > a + margin && *u < b - margin)
                    .min_by(|x, y| (x - mid).abs().total_cmp(&(y - mid).abs()))
                    .unwrap_or(mid)
                    .rem_euclid(len)
            })
    };
    let mut out: Vec<Cut> = cuts
        .iter()
        .map(|c| {
            let d = s0 + (c.a - s0).rem_euclid(len) - c.a;
            Cut {
                a: c.a + d,
                b: c.b + d,
                ..*c
            }
        })
        .collect();
    out.sort_by(|x, y| x.a.total_cmp(&y.a));
    (out, s0)
}

/// Stations of one face over `range`: the curve's facet points inside it,
/// the cuts' side stations and the two ends, facet points closer than twice
/// `SHORT_CURVE_TOL` to another station dropped. Sorted; on a closed curve
/// the last station repeats the first point exactly.
fn face_stations(lay: &WallLayout, range: (f64, f64), sides: &[f64]) -> Option<Vec<Station>> {
    let (u0, u1) = range;
    // Twice the short-curve tolerance: a face inside a bend is shorter
    // than its stations, and its edges must stay above SHORT_CURVE_TOL.
    let gap = tol::SHORT_CURVE_TOL * 2.0;
    let clear = |u: f64| u > u0 + gap && u < u1 - gap && sides.iter().all(|s| (u - s).abs() >= gap);
    let closed = lay.curve.is_closed();
    let len = lay.length();
    let mut ts = facet_params(&lay.curve);
    if closed {
        // The last facet point is the first one again.
        ts.pop();
    }
    let mut out = Vec::new();
    for t in ts {
        let u = lay.curve.length_between(0.0, t);
        let u = if closed && u < u0 { u + len } else { u };
        if clear(u) {
            let (p, d, n) = frame_at(lay, t)?;
            out.push(Station { u, p, d, n });
        }
    }
    for u in sides.iter().copied().chain([u0, u1]) {
        let (p, d, n) = lay.station(u)?;
        out.push(Station { u, p, d, n });
    }
    out.sort_by(|x, y| x.u.total_cmp(&y.u));
    if closed {
        if let (Some(first), Some(last)) = (out.first().copied(), out.last_mut()) {
            *last = Station { u: last.u, ..first };
        }
    }
    (out.len() >= 2).then_some(out)
}

fn frame_at(lay: &WallLayout, t: f64) -> Option<(Point2, Vec2, Vec2)> {
    let p = lay.curve.point_at(t);
    let d = lay.curve.derivatives_at(t, 1).first().copied()?;
    let d = Vec2::new(d.x, d.y);
    let l = d.length();
    if l < tol::PARAM_TOL {
        return None;
    }
    let d = d * (1.0 / l);
    Some((Point2::new(p.x, p.y), d, Vec2::new(-d.y, d.x)))
}

/// Index of the station nearest to `u`.
fn index_of(st: &[Station], u: f64) -> usize {
    st.iter()
        .enumerate()
        .min_by(|x, y| (x.1.u - u).abs().total_cmp(&(y.1.u - u).abs()))
        .map_or(0, |(i, _)| i)
}

fn signed_area(pts: &[Point3]) -> f64 {
    let n = pts.len();
    (0..n)
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            a.x * b.y - b.x * a.y
        })
        .sum::<f64>()
        * 0.5
}

/// Body of an arc or NURBS wall `lay` with `cuts` (accepted, sorted by
/// station, inside both faces) cut through it, its exterior and interior
/// faces over the station ranges `faces` (see [`face_ranges`]).
pub(super) fn curved_wall(
    lay: &WallLayout,
    cuts: &[Cut],
    faces: [(f64, f64); 2],
) -> Result<Body, CutFailure> {
    let bad = || CutFailure::Build;
    let sides: Vec<f64> = cuts.iter().flat_map(|c| [c.a, c.b]).collect();
    let fe = face_stations(lay, faces[0], &sides).ok_or_else(bad)?;
    let fi = face_stations(lay, faces[1], &sides).ok_or_else(bad)?;
    if !outline_is_simple(lay, &fe, &fi) {
        return Err(CutFailure::NotSimple);
    }
    let closed = lay.curve.is_closed();
    let (z0, z1) = (lay.z0, lay.z1);
    let pt = |s: &Station, off: f64, z: f64| {
        let q = s.p + s.n * off;
        Point3::new(q.x, q.y, z)
    };
    let ext = |i: usize, z: f64| pt(&fe[i], lay.ext, z);
    let int = |i: usize, z: f64| pt(&fi[i], lay.int, z);
    let flat = |v: Vec2| Vec3::new(v.x, v.y, 0.0);
    let up = Vec3::new(0.0, 0.0, 1.0);
    let (le, li) = (fe.len() - 1, fi.len() - 1);
    // Each cut's side indices on the exterior and interior faces.
    struct Sides<'a> {
        e: (usize, usize),
        i: (usize, usize),
        c: &'a Cut,
    }
    let sides: Vec<Sides> = cuts
        .iter()
        .map(|c| Sides {
            e: (index_of(&fe, c.a), index_of(&fe, c.b)),
            i: (index_of(&fi, c.a), index_of(&fi, c.b)),
            c,
        })
        .collect();

    let mut b = Builder::default();
    for (st, off, sign, group, ext_face) in [
        (&fe, lay.ext, 1.0, EXT_GROUP, true),
        (&fi, lay.int, -1.0, INT_GROUP, false),
    ] {
        let f = |i: usize, z: f64| pt(&st[i], off, z);
        let span = |s: &Sides| if ext_face { s.e } else { s.i };
        let strip_cut = |k: usize| {
            sides.iter().find(|s| {
                let (ia, ib) = span(s);
                ia <= k && k < ib
            })
        };
        // Heights where a jamb meets this face at station index `i`.
        let jamb_z = |i: usize| -> Vec<f64> {
            sides
                .iter()
                .filter(|s| span(s).0 == i || span(s).1 == i)
                .flat_map(|s| {
                    let mut v = Vec::new();
                    if !s.c.is_notch() {
                        v.push(z0 + s.c.zb);
                    }
                    v.push(z0 + s.c.zt);
                    v
                })
                .collect()
        };
        for k in 0..st.len() - 1 {
            let normal = flat((st[k].n + st[k + 1].n) * sign);
            match strip_cut(k) {
                None => {
                    let mut lp = vec![f(k, z0), f(k + 1, z0)];
                    lp.extend(jamb_z(k + 1).into_iter().map(|z| f(k + 1, z)));
                    lp.extend([f(k + 1, z1), f(k, z1)]);
                    lp.extend(jamb_z(k).into_iter().rev().map(|z| f(k, z)));
                    b.face_in(&lp, &[], normal, Some(group));
                }
                Some(s) => {
                    let (zb, zt) = (z0 + s.c.zb, z0 + s.c.zt);
                    if !s.c.is_notch() {
                        let lp = [f(k, z0), f(k + 1, z0), f(k + 1, zb), f(k, zb)];
                        b.face_in(&lp, &[], normal, Some(group));
                    }
                    let lp = [f(k, zt), f(k + 1, zt), f(k + 1, z1), f(k, z1)];
                    b.face_in(&lp, &[], normal, Some(group));
                }
            }
        }
    }

    // A horizontal face over exterior stations `e` and interior stations
    // `i` (both in order of station).
    let band = |b: &mut Builder, e: &[usize], i: &[usize], z: f64, normal: Vec3| {
        let mut lp: Vec<Point3> = e.iter().map(|&k| ext(k, z)).collect();
        lp.extend(i.iter().rev().map(|&k| int(k, z)));
        b.face(&lp, &[], normal);
    };
    let span = |a: usize, b: usize| (a..=b).collect::<Vec<_>>();
    // A closed wall's ring at `z`: the larger side loop outside, the other a hole.
    let ring = |b: &mut Builder, z: f64, normal: Vec3| {
        let e: Vec<Point3> = (0..le).map(|k| ext(k, z)).collect();
        let n: Vec<Point3> = (0..li).map(|k| int(k, z)).collect();
        if signed_area(&e).abs() >= signed_area(&n).abs() {
            b.face(&e, &[n], normal);
        } else {
            b.face(&n, &[e], normal);
        }
    };

    // Top.
    if closed {
        ring(&mut b, z1, up);
    } else {
        band(&mut b, &span(0, le), &span(0, li), z1, up);
    }
    // Bottom, split by notches.
    let notches: Vec<&Sides> = sides.iter().filter(|s| s.c.is_notch()).collect();
    match (closed, notches.first(), notches.last()) {
        (true, None, _) => ring(&mut b, z0, -up),
        (true, Some(first), Some(last)) => {
            let e: Vec<usize> = (last.e.1..=le).chain(1..=first.e.0).collect();
            let i: Vec<usize> = (last.i.1..=li).chain(1..=first.i.0).collect();
            band(&mut b, &e, &i, z0, -up);
            for w in notches.windows(2) {
                let (e, i) = (span(w[0].e.1, w[1].e.0), span(w[0].i.1, w[1].i.0));
                band(&mut b, &e, &i, z0, -up);
            }
        }
        _ => {
            let (mut fe0, mut fi0) = (0, 0);
            for s in &notches {
                band(&mut b, &span(fe0, s.e.0), &span(fi0, s.i.0), z0, -up);
                (fe0, fi0) = (s.e.1, s.i.1);
            }
            band(&mut b, &span(fe0, le), &span(fi0, li), z0, -up);
        }
    }
    // Ends of an open wall: square, or the plane through a joint's corners.
    if !closed {
        for (e, i, out) in [(0, 0, -flat(fe[0].d)), (le, li, flat(fe[le].d))] {
            let lp = [ext(e, z0), int(i, z0), int(i, z1), ext(e, z1)];
            b.face(&lp, &[], out);
        }
    }
    // Jambs (square to the curve), head and sill.
    for s in &sides {
        let (zb, zt) = (z0 + s.c.zb, z0 + s.c.zt);
        for ((e, i), into) in [
            ((s.e.0, s.i.0), flat(fe[s.e.0].d)),
            ((s.e.1, s.i.1), -flat(fe[s.e.1].d)),
        ] {
            let lp = [ext(e, zb), ext(e, zt), int(i, zt), int(i, zb)];
            b.face(&lp, &[], into);
        }
        let (e, i) = (span(s.e.0, s.e.1), span(s.i.0, s.i.1));
        band(&mut b, &e, &i, zt, -up);
        if !s.c.is_notch() {
            band(&mut b, &e, &i, zb, up);
        }
    }
    b.build().map_err(|_| CutFailure::Build)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Plane};
    use crate::model::bim::OpeningKind;
    use crate::model::ElementId;

    /// A circular (closed) or half-circle wall of radius `r` around (x0, 0),
    /// faces `ext` / `int` from the curve, 3 m high.
    fn layout(r: f64, closed: bool, ext: f64, int: f64, x0: f64) -> WallLayout {
        let pl = Plane::from_frame(Point3::new(x0, 0.0, 0.0), Vec3::X, Vec3::Y).expect("plane");
        let a = if closed {
            Arc::circle(pl, r)
        } else {
            Arc::from_center(
                pl,
                r,
                crate::math::Angle::ZERO,
                crate::math::Angle::from_rad(std::f64::consts::PI),
            )
        }
        .expect("arc");
        WallLayout {
            curve: Curve::Arc(a),
            ext,
            int,
            z0: 0.0,
            z1: 3000.0,
        }
    }

    fn cut(id: u64, a: f64, b: f64, zb: f64, zt: f64) -> Cut {
        Cut {
            id: ElementId(id),
            kind: Some(OpeningKind::Window),
            a,
            b,
            zb,
            zt,
        }
    }

    #[test]
    fn a_closed_arc_wall_with_a_door_and_a_window_is_a_closed_solid() {
        for x0 in [0.0, 5_000_000.0] {
            let lay = layout(3000.0, true, 100.0, -100.0, x0);
            let len = lay.length();
            let plain = curved_wall(&lay, &[], [(0.0, len), (0.0, len)])
                .expect("uncut")
                .volume();
            // No notch, then a notch and a window, then two notches.
            for cuts in [
                vec![cut(1, 1000.0, 2200.0, 900.0, 2100.0)],
                vec![
                    cut(1, 1000.0, 1900.0, 0.0, 2100.0),
                    cut(2, len - 3000.0, len - 1800.0, 900.0, 2100.0),
                ],
                vec![
                    cut(1, 1000.0, 1900.0, 0.0, 2100.0),
                    cut(2, len - 3000.0, len - 2100.0, 0.0, 2100.0),
                ],
            ] {
                let full = [(0.0, len), (0.0, len)];
                let b = curved_wall(&lay, &cuts, full).expect("body");
                b.validate_solid().expect("closed solid");
                let removed: f64 = cuts
                    .iter()
                    .map(|c| (c.b - c.a) * (c.zt - c.zb) * 200.0)
                    .sum();
                let v = plain - removed;
                assert!((b.volume() - v).abs() / v < 1e-3, "{} vs {v}", b.volume());
            }
        }
    }

    /// A wall on a closed NURBS curve through six points of an oval
    /// around (x0, 0) turned by `deg` (below the tool path, which refuses
    /// closed NURBS walls), faces ±100 mm, 3 m high.
    fn closed_nurbs(deg: f64, x0: f64) -> WallLayout {
        let rot = crate::math::Transform::rotation(
            Point3::ORIGIN,
            crate::math::UnitVec3::Z,
            crate::math::Angle::from_deg(deg),
        )
        .then(&crate::math::Transform::translation(Vec3::new(
            x0, 0.0, 0.0,
        )));
        let pts: Vec<Point3> = [
            (4000.0, 0.0),
            (2000.0, 2500.0),
            (-2000.0, 2600.0),
            (-4000.0, 0.0),
            (-2000.0, -2400.0),
            (2000.0, -2500.0),
        ]
        .iter()
        .map(|&(x, y)| rot.apply(Point3::new(x, y, 0.0)))
        .collect();
        let n = crate::algo::interpolate_closed(&pts, 3).expect("closed curve");
        WallLayout {
            curve: Curve::Nurbs(n),
            ext: 100.0,
            int: -100.0,
            z0: 0.0,
            z1: 3000.0,
        }
    }

    #[test]
    fn an_opening_across_the_seam_of_a_closed_wall_is_one_hole() {
        let placements = [(0.0, 0.0), (30.0, 0.0), (45.0, 0.0), (30.0, 5_000_000.0)];
        for (deg, x0) in placements {
            for lay in [
                closed_nurbs(deg, x0),
                layout(3000.0, true, 100.0, -100.0, x0),
            ] {
                let len = lay.length();
                let at = format!("{deg}° / {x0} / {len:.0}");
                let full = [(0.0, len), (0.0, len)];
                let plain = curved_wall(&lay, &[], full).expect("uncut").volume();
                // Centred on the seam, mostly before it, mostly after it,
                // a jamb exactly on it, plus a notch elsewhere.
                for (a, b) in [
                    (-450.0, 450.0),
                    (-800.0, 100.0),
                    (-100.0, 800.0),
                    (0.0, 900.0),
                    (-900.0, 0.0),
                ] {
                    let cuts = [
                        cut(1, a, b, 0.0, 2100.0),
                        cut(2, len * 0.5, len * 0.5 + 900.0, 0.0, 2100.0),
                    ];
                    let (moved, s0) = seam_cuts(&lay, &cuts);
                    assert!(s0 > 0.0 && s0 < len, "{at}: seam origin {s0}");
                    assert!(moved.iter().all(|c| c.a >= s0 && c.b <= s0 + len), "{at}");
                    let faces = [(s0, s0 + len), (s0, s0 + len)];
                    let body = curved_wall(&lay, &moved, faces).expect("body");
                    body.validate_solid().expect("closed solid");
                    let v = plain - 2.0 * 900.0 * 2100.0 * 200.0;
                    assert!(
                        (body.volume() - v).abs() / v < 1e-3,
                        "{at} / {a}: {} vs {v}",
                        body.volume()
                    );
                    // Both jambs, one each side of the seam (or on it).
                    for u in [a, b] {
                        let (p, _, n) = lay.station(u).expect("station");
                        for off in [lay.ext, lay.int] {
                            let q = p + n * off;
                            let q = Point3::new(q.x, q.y, 2100.0);
                            let d = body
                                .vertices()
                                .map(|(_, v)| v.distance_to(q))
                                .fold(f64::INFINITY, f64::min);
                            assert!(d <= tol::VERTEX_TOL, "{at} / {a}: jamb at {u} ({d})");
                        }
                    }
                }
                // No opening near the seam: the body starts at station 0.
                let cuts = [cut(1, 1000.0, 1900.0, 0.0, 2100.0)];
                assert_eq!(seam_cuts(&lay, &cuts).1, 0.0, "{at}");
            }
        }
    }

    #[test]
    fn the_fold_rule_is_the_face_offset_inside_the_bend() {
        // Counter-clockwise: the left (exterior, +offset) side is inside.
        let r = 100.0;
        let len = std::f64::consts::PI * r;
        let (a, b) = (len * 0.4, len * 0.6);
        assert!(too_tight(&layout(r, false, 100.0, -100.0, 0.0), a, b));
        // The edge: the inside face within VERTEX_TOL of the radius.
        let edge = r - tol::VERTEX_TOL;
        assert!(too_tight(&layout(r, false, edge + 1e-4, -100.0, 0.0), a, b));
        assert!(!too_tight(
            &layout(r, false, edge - 1e-4, -100.0, 0.0),
            a,
            b
        ));
        // All of the wall outside the bend never folds.
        assert!(!too_tight(&layout(r, false, 0.0, -200.0, 0.0), a, b));
        assert!(!too_tight(&layout(2500.0, false, 100.0, -100.0, 0.0), a, b));
    }
}
