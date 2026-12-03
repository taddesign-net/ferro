//! Face offsets on solidcore: faces of a solid moved along their normals as
//! one joined set (M7-24.11.6), with solidcore's face history read back as
//! Ferro lineage.

use crate::record::{body_to_record, record_faces};
use crate::solidcore_kernel::{failed, fixes, from_solidcore, on_kernel_thread, sources};
use ferro_core::algo::{assemble_kernel_result, FaceSource, KernelError, KernelFace, KernelResult};
use ferro_core::math::{tol, Transform, Vec3};
use ferro_core::topo::{Body, FaceId};
use solidcore_ops::history::{recorded, Made};

/// `body` with `faces` moved `distance` mm along their outward normals as
/// one set (see `Kernel::thicken_faces`).
pub(crate) fn thicken_faces(
    body: &Body,
    faces: &[FaceId],
    distance: f64,
) -> Result<KernelResult, KernelError> {
    if let Err(e) = fixes() {
        return Err(failed(format!("upstream fixes refused: {e}")));
    }
    if faces.is_empty() {
        return Err(failed("no faces to thicken"));
    }
    if !(distance.is_finite() && distance.abs() > tol::VERTEX_TOL) {
        return Err(failed(format!(
            "the thicken distance must be a finite number more than {} mm either way, not {distance}",
            tol::VERTEX_TOL
        )));
    }
    // solidcore refuses offsets 5 km out as having no room: offset near the
    // origin, moved by whole metres so the move is exact, and move back.
    let to = body.bounding_box().map_or(Vec3::new(0.0, 0.0, 0.0), |b| {
        let m = |x: f64| (x / 1000.0).round() * 1000.0;
        Vec3::new(m(b.min.x), m(b.min.y), m(b.min.z))
    });
    let mut near = body.clone();
    near.transform(&Transform::translation(-to));
    let body = &near;
    let rec = body_to_record(body)?;
    let mut picked: Vec<usize> = Vec::with_capacity(faces.len());
    for f in faces {
        let i = rec
            .faces
            .iter()
            .position(|g| g == f)
            .ok_or_else(|| failed(format!("{f:?} is not a face of the body")))?;
        if !picked.contains(&i) {
            picked.push(i);
        }
    }
    let (brep, ids) = (rec.brep, rec.faces);
    let out = on_kernel_thread(move || {
        use solidcore_ops::Body as ScBody;
        // Trusted: solidcore's healer widens edge tolerances past the
        // body's, and offset's solid check then refuses even its own box.
        let (sb, order) =
            ScBody::from_record(&brep, true).map_err(|e| failed(format!("body: {e}")))?;
        let h = recorded(&sb, &order, Made::Plain, || {
            solidcore_ops::offset::offset_faces(&sb, &order, &picked, distance)
        })
        .map_err(from_solidcore)?;
        let (out, _) = sb.to_record().map_err(from_solidcore)?;
        if h.faces.len() != out.faces.len() {
            return Err(failed("the offset history does not match its result"));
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
    let mut r = assemble_kernel_result(body, &out)?;
    r.body.transform(&Transform::translation(to));
    Ok(r)
}
