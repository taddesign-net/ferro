//! Edge blends on solidcore: chamfers of planar bodies (M7-24.11.4), with
//! solidcore's face history read back as Ferro lineage.

use crate::record::{body_to_record, record_faces};
use crate::solidcore_kernel::{failed, fixes, from_solidcore, on_kernel_thread, sources};
use ferro_core::algo::{assemble_kernel_result, FaceSource, KernelError, KernelFace, KernelResult};
use ferro_core::math::tol;
use ferro_core::topo::{Body, EdgeId};
use solidcore_ops::blend::ChamferSecond;
use solidcore_ops::history::{recorded, Made};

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
