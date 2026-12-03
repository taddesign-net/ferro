//! Phase 2 of ADR 0014 §5: sweeps, pipes, revolves, lofts and curve
//! extrusions on solidcore. solidcore builds the exact B-rep; it is meshed at
//! the facet preset (chord 0.1 mm, 7.5°) and handed back as a Ferro `Body`,
//! the facets of each curved face sharing a smooth group.

use crate::solidcore_kernel::{failed, on_kernel_thread};
use ferro_core::algo::{assemble_kernel_result, FaceSource, KernelError, KernelFace, KernelResult};
use ferro_core::geom::{Arc, Curve, Profile};
use ferro_core::math::{tol, Point3, UnitVec3, Vec3};
use ferro_core::topo::{Body, FaceId, Lineage};
use solidcore_ops::sweep::{Curve as ScCurve, DraftCorner, SweepFrame};
use solidcore_ops::Body as ScBody;
use solidcore_ops::Error as ScError;
use solidcore_record::brep::{Brep, Surface};
use std::collections::BTreeMap;

/// The facet preset's chord (mm, ADR 0014 §2): how far a facet may stand
/// off the exact surface.
pub(crate) const FACET_CHORD: f64 = 0.1;

/// The facet preset's angle (radians, 7.5°, as arcs are faceted in `geom`).
pub(crate) const FACET_ANGLE: f64 = std::f64::consts::PI / 24.0;

fn arr(p: Point3) -> [f64; 3] {
    [p.x, p.y, p.z]
}

fn varr(v: Vec3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

/// The unit tangent of `arc` at its start.
fn arc_start_tangent(arc: &Arc) -> Option<UnitVec3> {
    let r = arc.start() - arc.center();
    arc.normal().as_vec().cross(r).normalize()
}

/// The unit tangent of `c` at its start.
fn start_tangent(c: &Curve) -> Option<UnitVec3> {
    match c {
        Curve::Line(l) => Some(l.direction()),
        Curve::Arc(a) => arc_start_tangent(a),
        Curve::Nurbs(_) => c.tangent_at(0.0),
    }
}

/// A Ferro curve as a solidcore sweep curve (exact: lines, arcs and NURBS,
/// whose control points go as Cartesian `[x, y, z, weight]`).
pub(crate) fn sc_curve(c: &Curve) -> Result<ScCurve, KernelError> {
    Ok(match c {
        Curve::Line(l) => ScCurve::Line {
            start: arr(l.start()),
            end: arr(l.end()),
        },
        Curve::Arc(a) => {
            let reference = (a.start() - a.center())
                .normalize()
                .ok_or_else(|| failed("an arc has no radius"))?;
            ScCurve::Arc {
                center: arr(a.center()),
                axis: varr(a.normal().as_vec()),
                reference: varr(reference.as_vec()),
                radius: a.radius(),
                start: 0.0,
                end: a.sweep().rad(),
            }
        }
        Curve::Nurbs(n) => ScCurve::Nurbs {
            degree: n.degree(),
            points: n
                .control_points()
                .iter()
                .zip(n.weights())
                .map(|(p, w)| [p.x, p.y, p.z, *w])
                .collect(),
            knots: n.knots().to_vec(),
        },
    })
}

/// A profile's loops (outer first, then holes) as solidcore curves.
fn sc_profile(p: &Profile) -> Result<Vec<ScCurve>, KernelError> {
    std::iter::once(p.outer())
        .chain(p.holes())
        .flat_map(|l| l.curves())
        .map(sc_curve)
        .collect()
}

/// A rail as solidcore curves, after checking it is a chain end to end
/// within `VERTEX_TOL`. Ends that meet within it are made to meet exactly
/// (solidcore is stricter): a line's end moves onto its neighbour's.
fn sc_rail(rail: &[Curve]) -> Result<Vec<ScCurve>, KernelError> {
    if rail.is_empty() {
        return Err(failed("the rail has no curve"));
    }
    let mut out = rail.iter().map(sc_curve).collect::<Result<Vec<_>, _>>()?;
    for (i, w) in rail.windows(2).enumerate() {
        let (end, start) = (w[0].end(), w[1].start());
        if end.distance_to(start) > tol::VERTEX_TOL {
            return Err(failed(format!(
                "the rail has a gap after its curve {i}: curves must meet end to end"
            )));
        }
        if let Some(ScCurve::Line { start: s, .. }) = out.get_mut(i + 1) {
            *s = arr(end);
        } else if let Some(ScCurve::Line { end: e, .. }) = out.get_mut(i) {
            *e = arr(start);
        }
    }
    Ok(out)
}

fn from_sc(e: ScError) -> KernelError {
    match e {
        ScError::Empty => KernelError::new(KernelError::EMPTY_RESULT, "the result is empty"),
        ScError::Unsupported(what) => KernelError::new(
            KernelError::UNSUPPORTED,
            format!("solidcore does not support this: {what}"),
        ),
        e => failed(e),
    }
}

/// The diagonal of the box round a record's vertices (mm, at least 1).
fn record_size(rec: &Brep) -> f64 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in &rec.vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(v.point[k]);
            hi[k] = hi[k].max(v.point[k]);
        }
    }
    let d: f64 = (0..3)
        .map(|k| (hi[k] - lo[k]).max(0.0).powi(2))
        .sum::<f64>()
        .sqrt();
    if d.is_finite() {
        d.max(1.0)
    } else {
        1.0
    }
}

/// The facets of a solidcore result, each triangle with its record face.
pub(crate) struct Facets {
    pub(crate) triangles: Vec<[Point3; 3]>,
    pub(crate) tri_face: Vec<u32>,
    pub(crate) curved: Vec<bool>,
}

/// Mesh `body` at the facet preset.
pub(crate) fn facets(body: &ScBody) -> Result<Facets, KernelError> {
    let (rec, _) = body.to_record().map_err(from_sc)?;
    let curved = rec
        .faces
        .iter()
        .map(|f| {
            !matches!(
                f.surface,
                Surface::Plane { .. } | Surface::PlaneThrough { .. }
            )
        })
        .collect();
    let t = solidcore_tess::MeshTolerance {
        chord: FACET_CHORD,
        angle: Some(FACET_ANGLE),
    };
    let (plan, stats) = solidcore_tess::plan(&rec, &t, record_size(&rec))
        .map_err(|e| failed(format!("meshing: {e}")))?;
    if let Some(f) = stats.unmeshed.first() {
        return Err(KernelError::new(
            KernelError::INVALID_RESULT,
            format!(
                "face {} of the result could not be meshed: {}",
                f.face, f.reason
            ),
        ));
    }
    let (mesh, refused) = plan.welded().map_err(|e| failed(format!("meshing: {e}")))?;
    if let Some(f) = refused.first() {
        return Err(KernelError::new(
            KernelError::INVALID_RESULT,
            format!(
                "face {} of the result could not be meshed: {}",
                f.face, f.reason
            ),
        ));
    }
    let p = |i: u32| -> Result<Point3, KernelError> {
        mesh.positions
            .get(i as usize)
            .map(|v| Point3::new(v.x, v.y, v.z))
            .ok_or_else(|| KernelError::new(KernelError::INVALID_RESULT, "a facet index"))
    };
    let triangles = mesh
        .triangles
        .iter()
        .map(|t| Ok([p(t[0])?, p(t[1])?, p(t[2])?]))
        .collect::<Result<Vec<_>, KernelError>>()?;
    Ok(Facets {
        triangles,
        tri_face: mesh.tri_face,
        curved,
    })
}

/// Facets as a Ferro solid: points merged and coplanar facets joined at
/// Ferro tolerances (`assemble_kernel_result`), one smooth group per curved
/// record face, every face new.
pub(crate) fn solid_of(f: &Facets) -> Result<KernelResult, KernelError> {
    // The record face rides along as a source until the smooth groups are set.
    let tag = |i: u32| FaceSource::FromA(FaceId(i.saturating_add(1)));
    let faces: Vec<KernelFace> = f
        .triangles
        .iter()
        .zip(&f.tri_face)
        .map(|(t, i)| KernelFace {
            loops: vec![t.to_vec()],
            sources: vec![tag(*i)],
        })
        .collect();
    let assembled = assemble_kernel_result(&Body::default(), &faces)?;
    let mut body = assembled.body;
    let mut group: BTreeMap<u32, u32> = BTreeMap::new();
    let mut specs = body.face_specs();
    for spec in &mut specs {
        let Some(id) = spec.id else { continue };
        let curved_source = assembled.faces.get(&id).and_then(|s| {
            s.iter().find_map(|src| match src {
                FaceSource::FromA(FaceId(k)) => {
                    let i = k.checked_sub(1)?;
                    f.curved
                        .get(i as usize)
                        .copied()
                        .unwrap_or(false)
                        .then_some(i)
                }
                FaceSource::FromB(_) => None,
            })
        });
        spec.smooth_group =
            curved_source.map(|i| *group.entry(i).or_insert_with(|| body.alloc_smooth_group()));
    }
    let groups: Vec<Option<u32>> = specs.iter().map(|s| s.smooth_group).collect();
    let vertices = body.vertex_map();
    let ids = body.rebuild(vertices, specs).map_err(|e| {
        KernelError::new(
            KernelError::INVALID_RESULT,
            format!("the facets do not make a solid: {e}"),
        )
    })?;
    body.soften_spec_groups(&ids, &groups, &Default::default());
    body.validate_solid().map_err(|e| {
        KernelError::new(
            KernelError::INVALID_RESULT,
            format!("the facets do not make a solid: {e}"),
        )
    })?;
    let faces = ids.iter().map(|id| (*id, Vec::new())).collect();
    let lineage = Lineage {
        kept: Vec::new(),
        created: ids.iter().map(|id| (*id, None)).collect(),
        deleted: Vec::new(),
        ..Default::default()
    };
    Ok(KernelResult {
        body,
        faces,
        lineage,
    })
}

/// Run `make` on the kernel thread and turn its solid into a Ferro body.
fn run(
    make: impl FnOnce() -> solidcore_ops::Result<ScBody> + Send + 'static,
) -> Result<KernelResult, KernelError> {
    if let Err(e) = crate::solidcore_kernel::fixes() {
        return Err(failed(format!("upstream fixes refused: {e}")));
    }
    let f = on_kernel_thread(move || {
        let body = make().map_err(from_sc)?;
        facets(&body)
    })?;
    solid_of(&f)
}

/// The Roadlike sweep of `profile` along `rail` (see `Kernel`).
pub(crate) fn sweep_profile_rail(
    profile: &Profile,
    rail: &[Curve],
) -> Result<KernelResult, KernelError> {
    let p = sc_profile(profile)?;
    let r = sc_rail(rail)?;
    if rail
        .iter()
        .all(|c| matches!(c, Curve::Line(l) if l.direction().as_vec().is_parallel(Vec3::Z)))
    {
        return Err(KernelError::new(
            KernelError::UNSUPPORTED,
            "a rail running vertical has no Roadlike frame; use extrude_curve",
        ));
    }
    run(move || {
        solidcore_ops::sweep::sweep_placed(&p, &r, SweepFrame::Upright([0.0, 0.0, 1.0]), true)
            .map(|(b, _, _)| b)
    })
}

/// A pipe of `radius` along `rail` (see `Kernel`).
pub(crate) fn pipe_rail(rail: &[Curve], radius: f64) -> Result<KernelResult, KernelError> {
    if !radius.is_finite() || radius < tol::SHORT_CURVE_TOL {
        return Err(failed(format!(
            "a pipe radius of {radius} mm is below {} mm",
            tol::SHORT_CURVE_TOL
        )));
    }
    let r = sc_rail(rail)?;
    let first = rail
        .first()
        .ok_or_else(|| failed("the rail has no curve"))?;
    let t = start_tangent(first).ok_or_else(|| failed("the rail starts without a direction"))?;
    let reference = t
        .as_vec()
        .cross(Vec3::Z)
        .normalize()
        .or_else(|| t.as_vec().cross(Vec3::X).normalize())
        .ok_or_else(|| failed("the rail starts without a direction"))?;
    let circle = ScCurve::Arc {
        center: arr(first.start()),
        axis: varr(t.as_vec()),
        reference: varr(reference.as_vec()),
        radius,
        start: 0.0,
        end: std::f64::consts::TAU,
    };
    run(move || {
        solidcore_ops::sweep::sweep_placed(&[circle], &r, SweepFrame::Follow, true)
            .map(|(b, _, _)| b)
    })
}

/// `profile` turned about an axis (see `Kernel`).
pub(crate) fn revolve_profile(
    profile: &Profile,
    origin: Point3,
    axis: UnitVec3,
    angle: f64,
) -> Result<KernelResult, KernelError> {
    if !angle.is_finite()
        || angle <= tol::ANGLE_TOL
        || angle > std::f64::consts::TAU + tol::ANGLE_TOL
    {
        return Err(failed(format!(
            "a revolve angle of {angle} rad is outside (0, 2π]"
        )));
    }
    let p = sc_profile(profile)?;
    let angle = angle.min(std::f64::consts::TAU);
    let (o, a) = (arr(origin), varr(axis.as_vec()));
    run(move || solidcore_ops::sweep::revolve(&p, o, a, angle, true))
}

/// A loft through `profiles` (see `Kernel`).
pub(crate) fn loft_profiles(profiles: &[Profile]) -> Result<KernelResult, KernelError> {
    if profiles.len() < 2 {
        return Err(failed("a loft needs at least two profiles"));
    }
    if profiles.iter().any(|p| !p.holes().is_empty()) {
        return Err(KernelError::new(
            KernelError::UNSUPPORTED,
            "a loft through profiles with holes is not supported",
        ));
    }
    let sections = profiles
        .iter()
        .map(sc_profile)
        .collect::<Result<Vec<_>, _>>()?;
    let degree = u32::try_from(profiles.len() - 1).unwrap_or(3).min(3);
    run(move || solidcore_ops::sweep::loft(&sections, degree, true))
}

/// `profile` extruded by `direction` (see `Kernel`).
pub(crate) fn extrude_curve(
    profile: &Profile,
    direction: Vec3,
) -> Result<KernelResult, KernelError> {
    let distance = direction.length();
    if !distance.is_finite() || distance < tol::SHORT_CURVE_TOL {
        return Err(failed(format!(
            "an extrusion of {distance} mm is below {} mm",
            tol::SHORT_CURVE_TOL
        )));
    }
    let n = profile.plane().normal().as_vec();
    if direction.dot(n).abs() <= distance * 1e-6 {
        return Err(failed(
            "the extrusion direction lies in the profile's plane",
        ));
    }
    let p = sc_profile(profile)?;
    if direction.is_parallel(n) {
        let d = varr(direction * (1.0 / distance));
        return run(move || {
            solidcore_ops::sweep::extrude(&p, d, distance, 0.0, DraftCorner::Tangent, true)
        });
    }
    // Leaning: the straight sweep along the direction.
    let start = profile
        .outer()
        .curves()
        .first()
        .map(|c| c.start())
        .ok_or_else(|| failed("the profile has no curve"))?;
    let path = vec![ScCurve::Line {
        start: arr(start),
        end: arr(start + direction),
    }];
    run(move || {
        solidcore_ops::sweep::sweep_placed(&p, &path, SweepFrame::Translate, true)
            .map(|(b, _, _)| b)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `quarters` quarter turns of a helix of `radius` and `pitch` about Z
    /// from (radius, 0, 0), as cubic Bézier quarters joined C1 (each the
    /// circle approximation with handles 4/3 tan(π/8) of the radius, z
    /// rising evenly); with its unit tangent at the start.
    fn helix(radius: f64, pitch: f64, quarters: u32) -> (ScCurve, Vec3) {
        let k = 4.0 / 3.0 * (std::f64::consts::PI / 8.0).tan();
        let h = pitch / 4.0;
        let mut points = vec![[radius, 0.0, 0.0, 1.0]];
        for q in 0..quarters {
            let a = f64::from(q) * std::f64::consts::FRAC_PI_2;
            let (c, s) = (a.cos(), a.sin());
            let turn = |x: f64, y: f64, z: f64| [c * x - s * y, s * x + c * y, z, 1.0];
            let z0 = f64::from(q) * h;
            points.push(turn(radius, k * radius, z0 + h / 3.0));
            points.push(turn(k * radius, radius, z0 + 2.0 * h / 3.0));
            points.push(turn(0.0, radius, z0 + h));
        }
        let mut knots = vec![0.0; 4];
        for i in 1..quarters {
            knots.extend([f64::from(i); 3]);
        }
        knots.extend([f64::from(quarters); 4]);
        let t = Vec3::new(0.0, k * radius, h / 3.0);
        (
            ScCurve::Nurbs {
                degree: 3,
                points,
                knots,
            },
            t * (1.0 / t.length()),
        )
    }

    /// The point at `s` in [0, 1] of quarter `q` of a [`helix`].
    fn bezier(points: &[[f64; 4]], q: usize, s: f64) -> Point3 {
        let p = |i: usize| {
            let c = points[3 * q + i];
            Vec3::new(c[0], c[1], c[2])
        };
        let u = 1.0 - s;
        let v = p(0) * (u * u * u)
            + p(1) * (3.0 * u * u * s)
            + p(2) * (3.0 * u * s * s)
            + p(3) * (s * s * s);
        Point3::new(v.x, v.y, v.z)
    }

    /// A handrail (a 50 mm round bar) swept on half a turn of a helix (1 m
    /// radius, 3 m pitch) through solidcore with the Roadlike frame: a
    /// valid closed solid whose vertices all lie on the bar's surface
    /// within the facet tolerance, with the bar's volume.
    #[test]
    fn sweep_of_a_handrail_on_a_helix_is_a_valid_solid() {
        let (rail, t) = helix(1000.0, 3000.0, 2);
        let r = 25.0;
        let reference = t.cross(Vec3::Z).normalize().unwrap();
        let bar = ScCurve::Arc {
            center: [1000.0, 0.0, 0.0],
            axis: varr(t),
            reference: varr(reference.as_vec()),
            radius: r,
            start: 0.0,
            end: std::f64::consts::TAU,
        };
        let rail_c = rail.clone();
        let res = run(move || {
            solidcore_ops::sweep::sweep_placed(
                &[bar],
                &[rail_c],
                SweepFrame::Upright([0.0, 0.0, 1.0]),
                true,
            )
            .map(|(b, _, _)| b)
        })
        .unwrap();
        res.body.validate_solid().unwrap();
        assert!(res.body.face_count() > 100);
        assert!(res.lineage.kept.is_empty() && res.lineage.deleted.is_empty());
        assert_eq!(res.lineage.created.len(), res.body.face_count());
        let ScCurve::Nurbs { points, .. } = &rail else {
            unreachable!()
        };
        let samples: Vec<Point3> = (0..2)
            .flat_map(|q| (0..=2000).map(move |i| (q, f64::from(i) / 2000.0)))
            .map(|(q, s)| bezier(points, q, s))
            .collect();
        let mut worst: f64 = 0.0;
        for (_, p) in res.body.vertices() {
            let d = samples
                .iter()
                .map(|s| s.distance_to(p))
                .fold(f64::INFINITY, f64::min);
            worst = worst.max((d - r).abs());
        }
        assert!(worst <= FACET_CHORD, "worst deviation {worst} mm");
        let length: f64 = samples.windows(2).map(|w| w[0].distance_to(w[1])).sum();
        let expected = std::f64::consts::PI * r * r * length;
        let v = res.body.volume();
        assert!((v - expected).abs() / expected < 0.01, "{v} vs {expected}");
    }
}
