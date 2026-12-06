//! Revit link (D-75, milestone 3): everything that decides *how* a Ferro
//! document maps to Revit lives here, so the C# add-in only executes simple
//! operations (Foundation Spec §7.2 rule 3: no geometry logic in C#).
//!
//! * [`plan`]: Ferro → Revit. Given the document and what the Revit model
//!   already holds (by Ferro uid + signature), returns the operations that
//!   bring Revit up to date. Unchanged elements produce no operation.
//! * [`import`]: Revit → Ferro. Applies a snapshot of the Revit model to a
//!   session as commands (creates, updates, deletes) and returns the uids of
//!   new Ferro elements so the add-in can tag them.
//! * [`work_plane`]: work planes as `SketchPlane`s and the views that use
//!   them.
//! * [`parameters`]: project parameter definitions as shared parameters
//!   bound under their group's `GroupTypeId`.
//! * [`worksets`]: user worksets and element assignments to and from a
//!   workshared Revit document (ADR 0020 §10).
//! * `annotation`: text notes, dimensions and tags in plan views (ADR 0016 §7);
//!   [`import`] brings them back from Revit plan views.
//!
//! This module is a unit edge (D-01): Revit works in decimal **feet** and
//! radians; everything crossing to the add-in is in feet.

mod annotation;
mod direct_family;
mod envelope;
mod import;
mod mep;
mod parameters;
mod plan;
mod work_plane;
mod worksets;

pub use annotation::{
    OpAnnotationTag, OpDimension, OpDimensionReference, OpDimensionType, OpLeader, OpTextNote,
    OpTextNoteType, ANNOTATION_NOT_SENT, DIMENSION_NOT_SENT, MODEL_TEXT_NOT_SENT,
};
pub use direct_family::{OpDirectFamily, OpFamilyInstance, OpMesh};
pub use envelope::{OpRoofEdge, OpSlope};
pub use import::{
    import, ImportReport, RevitAnnotation, RevitCurve, RevitDimension, RevitDimensionReference,
    RevitFamilyInstance, RevitFloor, RevitLayer, RevitLeader, RevitLevel, RevitOpening,
    RevitSnapshot, RevitTag, RevitTextNote, RevitTextNoteType, RevitType, RevitView, RevitWall,
    RevitWorkset,
};
pub use mep::{
    OpConnectorRef, OpMepConnection, OpMepCurve, OpMepFitting, OpMepSystem, OpMepSystemType,
};
pub use parameters::PARAMETER_UID_PREFIX;
pub use plan::{plan, RevitOp, RevitRecord, RevitState};
pub use work_plane::{OpSketchPlane, OpViewRef};
pub use worksets::{OpAssignment, OpWorkset, OpWorksetAssignments, WORKSET_ASSIGNMENTS_UID};

/// Millimetres per foot.
pub const MM_PER_FT: f64 = 304.8;

/// mm → ft.
pub fn ft(mm: f64) -> f64 {
    mm / MM_PER_FT
}

/// ft → mm.
pub fn mm(ft: f64) -> f64 {
    ft * MM_PER_FT
}

/// Stable 64-bit FNV-1a hash as hex, used for change signatures.
pub(crate) fn signature(text: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}
