//! Edge blends on solidcore: chamfers (M7-24.11.4) and fillets
//! (M7-24.11.5) of planar bodies, with solidcore's face history read back as
//! Ferro lineage.

use crate::record::Record;
use crate::record::{body_to_record, record_faces};
use crate::solidcore_kernel::{
    failed, fixes, from_solidcore, near_origin, on_kernel_thread, sources,
};
use crate::sweep::{facets, FACET_ANGLE};
use ferro_core::algo::{assemble_kernel_result, FaceSource, KernelError, KernelFace, KernelResult};
use ferro_core::math::{tol, Transform};
use ferro_core::topo::{Body, EdgeId, FaceId};
use solidcore_ops::blend::{Blend, BlendOptions, ChamferSecond, Corners};
use solidcore_ops::history::{recorded, Made};
use std::collections::BTreeMap;

/// The record edge indices of `edges` (each once) and, for each, the
/// record face it runs along first.
fn pick(
    body: &Body,
    rec: &Record,
    edges: &[EdgeId],
) -> Result<(Vec<usize>, Vec<usize>), KernelError> {
    let mut picked: Vec<usize> = Vec::with_capacity(edges.len());
    let mut along: Vec<usize> = Vec::with_capacity(edges.len());
    for e in edges {
        let (a, b) = body
            .edge_vertices(*e)
            .ok_or_else(|| failed(format!("{e:?} is not an edge of the body")))?;
        let i = rec
            .edges
            .iter()
            .position(|&(p, q)| (p, q) == (a, b) || (p, q) == (b, a))
            .ok_or_else(|| failed(format!("{e:?} is not an edge of the body")))?;
        if picked.contains(&i) {
            continue;
        }
        let face = rec.brep.edges[i]
            .uses
            .first()
            .ok_or_else(|| failed(format!("{e:?} has no face")))?
            .face;
        picked.push(i);
        along.push(face as usize);
    }
    Ok((picked, along))
}

/// `body` with `edges` chamfered `distance` mm back along both faces (see
/// `Kernel::chamfer_edges`).
pub(crate) fn chamfer_edges(
    body: &Body,
    edges: &[EdgeId],
    distance: f64,
) -> Result<KernelResult, KernelError> {
    if let Err(e) = fixes() {
        return Err(failed(format!("upstream fixes refused: {e}")));
    }
    if edges.is_empty() {
        return Err(failed("no edges to chamfer"));
    }
    if !(distance.is_finite() && distance > tol::VERTEX_TOL) {
        return Err(failed(format!(
            "the chamfer distance must be more than {} mm, not {distance}",
            tol::VERTEX_TOL
        )));
    }
    let rec = body_to_record(body)?;
    let (picked, along) = pick(body, &rec, edges)?;
    let (brep, ids) = (rec.brep, rec.faces);
    let faces = on_kernel_thread(move || {
        use solidcore_ops::Body as ScBody;
        let (sb, order) =
            ScBody::from_record(&brep, false).map_err(|e| failed(format!("body: {e}")))?;
        let h = recorded(&sb, &order, Made::Plain, || {
            solidcore_ops::blend::chamfer_sides_ordered(
                &sb,
                &order,
                &picked,
                &along,
                distance,
                ChamferSecond::Distance(distance),
            )
        })
        .map_err(from_solidcore)?;
        let (out, _) = sb.to_record().map_err(from_solidcore)?;
        if h.faces.len() != out.faces.len() {
            return Err(failed("the chamfer history does not match its result"));
        }
        let loops = record_faces(&out)?;
        Ok::<_, KernelError>(
            loops
                .into_iter()
                .zip(sources(&h, &ids, FaceSource::FromA))
                .map(|(loops, sources)| KernelFace { loops, sources })
                .collect::<Vec<_>>(),
        )
    })?;
    let r = assemble_kernel_result(body, &faces)?;
    // Past the faces' room solidcore cuts by the chamfer plane instead,
    // removing faces; a chamfer only cuts faces back.
    if !r.lineage.deleted.is_empty() {
        return Err(failed(format!(
            "a chamfer of {distance} mm is wider than the faces it cuts back ({:?} would go)",
            r.lineage.deleted
        )));
    }
    Ok(r)
}

/// `body` with `edges` rounded at `radius` mm (see `Kernel::fillet_edges`):
/// the exact rounds faceted at the facet preset, one smooth group per round.
pub(crate) fn fillet_edges(
    body: &Body,
    edges: &[EdgeId],
    radius: f64,
) -> Result<KernelResult, KernelError> {
    if let Err(e) = fixes() {
        return Err(failed(format!("upstream fixes refused: {e}")));
    }
    if edges.is_empty() {
        return Err(failed("no edges to fillet"));
    }
    // A facet's far corner stands r·θ² off its neighbour's plane; below
    // twice `VERTEX_TOL` neighbours would join as one bent face.
    let least = 2.0 * tol::VERTEX_TOL / (FACET_ANGLE * FACET_ANGLE);
    if !(radius.is_finite() && radius > least) {
        return Err(failed(format!(
            "the fillet radius must be more than {least:.2} mm (its facets must stay apart at the vertex tolerance), not {radius}"
        )));
    }
    // solidcore's blend fails an internal assert (status 1005) on some
    // bodies 5 km out: round near the origin and move back.
    let (near, back) = near_origin(body);
    let body = &near;
    let rec = body_to_record(body)?;
    let (picked, _) = pick(body, &rec, edges)?;
    let (brep, ids) = (rec.brep, rec.faces);
    let faces = on_kernel_thread(move || {
        use solidcore_ops::Body as ScBody;
        let (sb, order) =
            ScBody::from_record(&brep, false).map_err(|e| failed(format!("body: {e}")))?;
        let h = recorded(&sb, &order, Made::Plain, || {
            solidcore_ops::blend::blend_ordered(
                &sb,
                &order,
                Blend::Round,
                &picked,
                &[radius],
                &[],
                Corners::Filled,
                BlendOptions::default(),
            )
            .map(|_| ())
        })
        .map_err(from_solidcore)?;
        let f = facets(&sb)?;
        if h.faces.len() != f.curved.len() {
            return Err(failed("the fillet history does not match its result"));
        }
        let from = sources(&h, &ids, FaceSource::FromA);
        // A curved record face rides along as a `FromB` tag (never an id
        // source) until its smooth group is set.
        f.triangles
            .iter()
            .zip(&f.tri_face)
            .map(|(t, i)| {
                let i = *i as usize;
                let sources = if f.curved.get(i).copied().unwrap_or(false) {
                    vec![FaceSource::FromB(FaceId(i as u32 + 1))]
                } else {
                    from.get(i).cloned().unwrap_or_default()
                };
                Ok(KernelFace {
                    loops: vec![t.to_vec()],
                    sources,
                })
            })
            .collect::<Result<Vec<_>, KernelError>>()
    })?;
    let r = assemble_kernel_result(body, &faces)?;
    if !r.lineage.deleted.is_empty() {
        return Err(failed(format!(
            "a fillet of {radius} mm is larger than the faces it cuts back ({:?} would go)",
            r.lineage.deleted
        )));
    }
    let mut r = smooth_rounds(r)?;
    r.body.transform(&Transform::translation(back));
    Ok(r)
}

/// `r` with one smooth group per `FromB` tag (a curved record face, or a
/// swept arc), the tags dropped.
pub(crate) fn smooth_rounds(r: KernelResult) -> Result<KernelResult, KernelError> {
    let KernelResult {
        mut body,
        mut faces,
        lineage,
    } = r;
    let mut group: BTreeMap<FaceId, u32> = BTreeMap::new();
    let mut specs = body.face_specs();
    let mut groups: Vec<Option<u32>> = vec![None; specs.len()];
    for (spec, round) in specs.iter_mut().zip(&mut groups) {
        let Some(id) = spec.id else { continue };
        let tag = faces.get(&id).and_then(|s| match s.as_slice() {
            [FaceSource::FromB(k), rest @ ..]
                if rest.iter().all(|x| x == &FaceSource::FromB(*k)) =>
            {
                Some(*k)
            }
            _ => None,
        });
        if let Some(k) = tag {
            spec.smooth_group = Some(*group.entry(k).or_insert_with(|| body.alloc_smooth_group()));
            *round = spec.smooth_group;
        }
    }
    let vertices = body.vertex_map();
    let ids = body
        .rebuild(vertices, specs)
        .map_err(|e| KernelError::new(KernelError::INVALID_RESULT, format!("the rounds: {e}")))?;
    body.soften_spec_groups(&ids, &groups, &Default::default());
    body.validate_solid()
        .map_err(|e| KernelError::new(KernelError::INVALID_RESULT, format!("the rounds: {e}")))?;
    for s in faces.values_mut() {
        s.retain(|x| matches!(x, FaceSource::FromA(_)));
    }
    Ok(KernelResult {
        body,
        faces,
        lineage,
    })
}
