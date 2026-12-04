//! Follow Me (M7-24.11.7): a profile carried along a path. A path of lines
//! is built exactly here, mitred at each corner; a path with curves goes
//! through solidcore's sweep.

use crate::blend::smooth_rounds;
use crate::solidcore_kernel::failed;
use ferro_core::algo::{assemble_kernel_result, FaceSource, KernelError, KernelFace, KernelResult};
use ferro_core::geom::{Curve, CurveGeom, CurveLoop, Profile};
use ferro_core::math::{tol, Point3, Vec3};
use ferro_core::topo::{Body, FaceId};

/// A loop's points, each with the tag of the curve its next edge comes
/// from (`None` for a line).
type Ring = Vec<(Point3, Option<u32>)>;

/// `profile` carried along `path` (see `Kernel::follow_me`).
pub(crate) fn follow_me(profile: &Profile, path: &[Curve]) -> Result<KernelResult, KernelError> {
    if path.is_empty() {
        return Err(failed("no path to follow"));
    }
    for w in path.windows(2) {
        if w[0].end().distance_to(w[1].start()) > tol::VERTEX_TOL {
            return Err(failed("the path has a gap"));
        }
    }
    if !path.iter().all(|c| matches!(c, Curve::Line(_))) {
        return crate::sweep::sweep_profile_rail(profile, path);
    }
    let mut v: Vec<Point3> = path.iter().map(CurveGeom::start).collect();
    let last = path[path.len() - 1].end();
    let closed = path.len() > 2 && last.distance_to(v[0]) <= tol::VERTEX_TOL;
    if !closed {
        v.push(last);
    }
    let segs = if closed { v.len() } else { v.len() - 1 };
    let mut d: Vec<Vec3> = Vec::with_capacity(segs);
    for i in 0..segs {
        let s = v[(i + 1) % v.len()] - v[i];
        if s.length() < tol::SHORT_CURVE_TOL {
            return Err(failed(format!(
                "path segment {i} is shorter than {} mm",
                tol::SHORT_CURVE_TOL
            )));
        }
        d.push(s * (1.0 / s.length()));
    }
    // The mitre plane at each path point: the bisector of the segments
    // meeting there, or square to the last segment at an open end.
    let mut mitre: Vec<Option<(Point3, Vec3)>> = Vec::with_capacity(v.len());
    for (k, p) in v.iter().enumerate() {
        let (before, after) = match (closed, k) {
            (true, 0) => (Some(d[segs - 1]), Some(d[0])),
            (false, 0) => (None, Some(d[0])),
            (false, k) if k == segs => (Some(d[k - 1]), None),
            (_, k) => (Some(d[k - 1]), Some(d[k])),
        };
        mitre.push(match (before, after) {
            (Some(a), Some(b)) => {
                let m = a + b;
                if m.length() < 1e-9 {
                    return Err(failed(format!(
                        "the path turns back on itself at point {k}"
                    )));
                }
                Some((*p, m * (1.0 / m.length())))
            }
            (Some(a), None) => Some((*p, a)),
            _ => None,
        });
    }
    let n = profile.plane().normal().as_vec();
    let lean = n.dot(d[0]);
    if lean.abs() < 1e-6 {
        return Err(failed("the profile lies along the path"));
    }
    // Every loop wound counter-clockwise about the path, holes the other
    // way, so the faces below face out.
    let loops: Vec<CurveLoop> = std::iter::once(profile.outer())
        .chain(profile.holes())
        .map(|l| if lean < 0.0 { l.reversed() } else { l.clone() })
        .collect();
    let mut tag = 0u32;
    let rings: Vec<Ring> = loops.iter().map(|l| ring(l, &mut tag)).collect();
    let onto = |p: Point3, dir: Vec3, (o, m): (Point3, Vec3)| (o - p).dot(m) / dir.dot(m);
    let project =
        |rs: &[Ring], dir: Vec3, plane: (Point3, Vec3)| -> Result<Vec<Ring>, KernelError> {
            rs.iter()
                .map(|r| {
                    r.iter()
                        .map(|(p, t)| {
                            let s = onto(*p, dir, plane);
                            if s <= tol::VERTEX_TOL {
                                return Err(failed("the path turns too tightly for the profile"));
                            }
                            Ok((*p + dir * s, *t))
                        })
                        .collect()
                })
                .collect()
        };
    // A closed path starts on its closing mitre: the profile slid there
    // along the first segment, whichever side of it the profile lies.
    let start = match mitre[0] {
        Some(plane) => rings
            .iter()
            .map(|r| {
                r.iter()
                    .map(|(p, t)| (*p + d[0] * onto(*p, d[0], plane), *t))
                    .collect()
            })
            .collect(),
        None => rings,
    };
    let mut sections = vec![start];
    for (i, di) in d.iter().enumerate() {
        let next =
            mitre[(i + 1) % v.len()].ok_or_else(|| failed("a path point without a mitre"))?;
        let s = project(&sections[i], *di, next)?;
        sections.push(s);
    }
    if closed {
        let (a, b) = (&sections[0], &sections[segs]);
        let off = a
            .iter()
            .flatten()
            .zip(b.iter().flatten())
            .map(|(p, q)| p.0.distance_to(q.0))
            .fold(0.0, f64::max);
        if off > tol::VERTEX_TOL {
            return Err(failed(format!(
                "the profile comes round the closed path {off:.3} mm off where it started (a twisted path)"
            )));
        }
        sections[segs] = sections[0].clone();
    }
    let mut faces: Vec<KernelFace> = Vec::new();
    for i in 0..segs {
        for (a, b) in sections[i].iter().zip(&sections[i + 1]) {
            for j in 0..a.len() {
                let k = (j + 1) % a.len();
                let sources = a[j]
                    .1
                    .map(|t| vec![FaceSource::FromB(FaceId(1 + t + i as u32 * tag))])
                    .unwrap_or_default();
                faces.push(KernelFace {
                    loops: vec![vec![a[j].0, a[k].0, b[k].0, b[j].0]],
                    sources,
                });
            }
        }
    }
    if !closed {
        let cap = |rs: &[Ring], reverse: bool| KernelFace {
            loops: rs
                .iter()
                .map(|r| {
                    let mut l: Vec<Point3> = r.iter().map(|p| p.0).collect();
                    if reverse {
                        l.reverse();
                    }
                    l
                })
                .collect(),
            sources: Vec::new(),
        };
        faces.push(cap(&sections[0], true));
        faces.push(cap(&sections[segs], false));
    }
    let r = assemble_kernel_result(&Body::default(), &faces)?;
    smooth_rounds(r)
}

/// `l`'s points with the tag of each point's next edge: arcs and curves get
/// a fresh tag from `tag`, lines none.
fn ring(l: &CurveLoop, tag: &mut u32) -> Ring {
    let mut out = Ring::new();
    for c in l.curves() {
        let t = match c {
            Curve::Line(_) => None,
            _ => {
                *tag += 1;
                Some(*tag)
            }
        };
        let pts = c.tessellate();
        out.extend(pts[..pts.len() - 1].iter().map(|p| (*p, t)));
    }
    out
}
