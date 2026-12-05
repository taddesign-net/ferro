//! Arc and NURBS wall bodies with their openings cut (ADR 0001 amendment 1):
//! the wall's side faces are faceted between stations along the location
//! curve, the openings' side stations among them, so every jamb is square to
//! the curve and head and sill follow it through the whole thickness.

use super::generate::{topo_issue, Builder, Cut, GenIssue, WallLayout};
use super::ElementId;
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
            .any(|off| off * k > 0.0 && off.abs() >= r - tol::VERTEX_TOL)
    })
}

/// Stations of the faceting: the curve's facet points with the cuts' side
/// stations added, facet points closer than `SHORT_CURVE_TOL` to a side
/// dropped. Sorted by station; a closed curve's last station repeats the
/// first point exactly.
fn stations(lay: &WallLayout, cuts: &[Cut], id: ElementId) -> Result<Vec<Station>, GenIssue> {
    let bad = || GenIssue::error("ferro.wall.too_short", "wall curve is degenerate", id);
    let sides: Vec<f64> = cuts.iter().flat_map(|c| [c.a, c.b]).collect();
    let mut us: Vec<(f64, f64)> = facet_params(&lay.curve)
        .into_iter()
        .map(|t| (lay.curve.length_between(0.0, t), t))
        .filter(|(u, _)| sides.iter().all(|s| (u - s).abs() >= tol::SHORT_CURVE_TOL))
        .collect();
    for s in &sides {
        us.push((*s, lay.param_at(*s).ok_or_else(bad)?));
    }
    us.sort_by(|x, y| x.0.total_cmp(&y.0));
    let mut out = Vec::with_capacity(us.len());
    for (u, t) in us {
        let (p, d, n) = frame_at(lay, t).ok_or_else(bad)?;
        out.push(Station { u, p, d, n });
    }
    if lay.curve.is_closed() {
        if let (Some(first), Some(last)) = (out.first().copied(), out.last_mut()) {
            *last = Station { u: last.u, ..first };
        }
    }
    if out.len() < 2 {
        return Err(bad());
    }
    Ok(out)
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
/// station, inside the curve) cut through it.
pub(super) fn curved_wall(lay: &WallLayout, cuts: &[Cut], id: ElementId) -> Result<Body, GenIssue> {
    let st = stations(lay, cuts, id)?;
    let last = st.len() - 1;
    let closed = lay.curve.is_closed();
    let (z0, z1) = (lay.z0, lay.z1);
    let at = |i: usize, off: f64, z: f64| {
        let q = st[i].p + st[i].n * off;
        Point3::new(q.x, q.y, z)
    };
    let ext = |i: usize, z: f64| at(i, lay.ext, z);
    let int = |i: usize, z: f64| at(i, lay.int, z);
    let flat = |v: Vec2| Vec3::new(v.x, v.y, 0.0);
    let up = Vec3::new(0.0, 0.0, 1.0);
    // Station indices of each cut's sides, and the cut each strip lies in.
    let sides: Vec<(usize, usize, &Cut)> = cuts
        .iter()
        .map(|c| (index_of(&st, c.a), index_of(&st, c.b), c))
        .collect();
    let strip_cut = |k: usize| sides.iter().find(|(ia, ib, _)| *ia <= k && k < *ib);
    // Heights where a jamb meets the side face at station `i`, ascending.
    let jamb_z = |i: usize| -> Vec<f64> {
        sides
            .iter()
            .filter(|(ia, ib, _)| *ia == i || *ib == i)
            .flat_map(|(_, _, c)| {
                let mut v = Vec::new();
                if !c.is_notch() {
                    v.push(z0 + c.zb);
                }
                v.push(z0 + c.zt);
                v
            })
            .collect()
    };

    let mut b = Builder::default();
    for (f, sign, group) in [
        (&ext as &dyn Fn(usize, f64) -> Point3, 1.0, EXT_GROUP),
        (&int as &dyn Fn(usize, f64) -> Point3, -1.0, INT_GROUP),
    ] {
        for k in 0..last {
            let normal = flat((st[k].n + st[k + 1].n) * sign);
            match strip_cut(k) {
                None => {
                    let mut lp = vec![f(k, z0), f(k + 1, z0)];
                    lp.extend(jamb_z(k + 1).into_iter().map(|z| f(k + 1, z)));
                    lp.extend([f(k + 1, z1), f(k, z1)]);
                    lp.extend(jamb_z(k).into_iter().rev().map(|z| f(k, z)));
                    b.face_in(&lp, &[], normal, Some(group));
                }
                Some((_, _, c)) => {
                    let (zb, zt) = (z0 + c.zb, z0 + c.zt);
                    if !c.is_notch() {
                        let lp = [f(k, z0), f(k + 1, z0), f(k + 1, zb), f(k, zb)];
                        b.face_in(&lp, &[], normal, Some(group));
                    }
                    let lp = [f(k, zt), f(k + 1, zt), f(k + 1, z1), f(k, z1)];
                    b.face_in(&lp, &[], normal, Some(group));
                }
            }
        }
    }

    // A horizontal face between the two sides over stations `idx` (in order).
    let band = |b: &mut Builder, idx: &[usize], z: f64, normal: Vec3| {
        let mut lp: Vec<Point3> = idx.iter().map(|&i| ext(i, z)).collect();
        lp.extend(idx.iter().rev().map(|&i| int(i, z)));
        b.face(&lp, &[], normal);
    };
    // A closed wall's ring at `z`: the larger side loop outside, the other a hole.
    let ring = |b: &mut Builder, z: f64, normal: Vec3| {
        let e: Vec<Point3> = (0..last).map(|i| ext(i, z)).collect();
        let n: Vec<Point3> = (0..last).map(|i| int(i, z)).collect();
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
        band(&mut b, &(0..=last).collect::<Vec<_>>(), z1, up);
    }
    // Bottom, split by notches.
    let notches: Vec<(usize, usize)> = sides
        .iter()
        .filter(|(_, _, c)| c.is_notch())
        .map(|(ia, ib, _)| (*ia, *ib))
        .collect();
    match (closed, notches.first(), notches.last()) {
        (true, None, _) => ring(&mut b, z0, -up),
        (true, Some(&(first_a, _)), Some(&(_, last_b))) => {
            let wrap: Vec<usize> = (last_b..=last).chain(1..=first_a).collect();
            band(&mut b, &wrap, z0, -up);
            for w in notches.windows(2) {
                band(&mut b, &(w[0].1..=w[1].0).collect::<Vec<_>>(), z0, -up);
            }
        }
        _ => {
            let mut from = 0;
            for (ia, ib) in &notches {
                band(&mut b, &(from..=*ia).collect::<Vec<_>>(), z0, -up);
                from = *ib;
            }
            band(&mut b, &(from..=last).collect::<Vec<_>>(), z0, -up);
        }
    }
    // Ends of an open wall.
    if !closed {
        for (i, out) in [(0, -flat(st[0].d)), (last, flat(st[last].d))] {
            let lp = [ext(i, z0), int(i, z0), int(i, z1), ext(i, z1)];
            b.face(&lp, &[], out);
        }
    }
    // Jambs (square to the curve), head and sill.
    for (ia, ib, c) in &sides {
        let (zb, zt) = (z0 + c.zb, z0 + c.zt);
        for (i, into) in [(*ia, flat(st[*ia].d)), (*ib, -flat(st[*ib].d))] {
            let lp = [ext(i, zb), ext(i, zt), int(i, zt), int(i, zb)];
            b.face(&lp, &[], into);
        }
        let span: Vec<usize> = (*ia..=*ib).collect();
        band(&mut b, &span, zt, -up);
        if !c.is_notch() {
            band(&mut b, &span, zb, up);
        }
    }
    b.build().map_err(|e| topo_issue(e, id))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Plane};
    use crate::model::bim::OpeningKind;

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
            let plain = curved_wall(&lay, &[], ElementId(9))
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
                let b = curved_wall(&lay, &cuts, ElementId(9)).expect("body");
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
