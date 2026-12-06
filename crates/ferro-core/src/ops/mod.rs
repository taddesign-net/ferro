//! Operations layer (Foundation Spec ch. 4): the only way to change a
//! `Document` (D-17).
//!
//! * A [`Command`] is a serialisable intent; its name equals its MCP tool name.
//! * Commands run inside a [`Transaction`] on a working copy; regeneration then
//!   updates dependents and computed parameters (D-18).
//! * Errors roll everything back; warnings are reported and commit.
//! * A [`Session`] owns the current document, undo / redo, transaction groups
//!   (one undo step per gesture) and the journal (D-29).

pub mod bim_commands;
pub mod commands;
pub mod design_option_commands;
pub mod edge_commands;
mod events;
mod failure;
pub mod form_commands;
pub mod geometry_source;
pub mod material_commands;
pub mod mirror_align_commands;
mod ownership;
pub mod parameter_commands;
pub mod phase_commands;
pub mod pin_commands;
pub mod project_commands;
pub mod relationship_commands;
mod session;
pub mod solid_commands;
mod transaction;
pub mod view_commands;
pub mod work_plane_commands;
pub mod workset_commands;

pub mod annotation_commands;
pub mod ceiling_commands;
pub mod curve_commands;
pub mod curve_edit_commands;
pub mod datum_commands;
pub mod family_commands;
pub mod foundation_commands;
pub mod mep_commands;
pub mod railing_commands;
pub mod roof_commands;
pub mod room_commands;
pub mod stair_commands;
pub mod structure_commands;

pub use commands::{AnyCommand, Command, CommandOutput};
pub use events::DocumentChanged;
pub use failure::{CommandError, Failure, Severity};
pub use ownership::{OwnershipCheck, TouchedKind, TouchedUid, UidChange, PROJECT_SETTINGS_KEY};
pub use session::{Actor, ActorKind, ExecContext, JournalEntry, Outcome, Session, SubTransaction};
pub use transaction::{IdSource, SequentialIds, Transaction};
#[cfg(test)]
mod bim_tests;
#[cfg(test)]
mod chamfer_edges_tests;
#[cfg(test)]
mod change_tests;
#[cfg(test)]
mod curved_join_tests;
#[cfg(test)]
mod curved_opening_tests;
#[cfg(test)]
mod cut_tests;
#[cfg(test)]
mod design_option_tests;
#[cfg(test)]
mod edge_commands_tests;
#[cfg(test)]
mod follow_me_tests;
#[cfg(test)]
mod form_tests;
#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod geometry_source_tests;
#[cfg(test)]
mod intersect_faces_tests;
#[cfg(test)]
mod join_tests;
#[cfg(test)]
mod kernel_tests;
#[cfg(test)]
mod material_tests;
#[cfg(test)]
mod mirror_align_tests;
#[cfg(test)]
mod mirror_body_tests;
#[cfg(test)]
mod new_start_face_tests;
#[cfg(test)]
mod nurbs_wall_tests;
#[cfg(test)]
mod opening_tests;
#[cfg(test)]
mod ownership_tests;
#[cfg(test)]
mod phase_tests;
#[cfg(test)]
mod pin_tests;
#[cfg(test)]
mod project_tests;
#[cfg(test)]
mod relationship_tests;
#[cfg(test)]
mod scenario_common_tests;
#[cfg(test)]
mod scenario_tests;
#[cfg(test)]
mod set_level_tests;
#[cfg(test)]
mod solid_commands_tests;
#[cfg(test)]
mod split_forms_tests;
#[cfg(test)]
mod stress_tests;
#[cfg(test)]
mod type_edit_tests;
#[cfg(test)]
mod view_control_tests;
#[cfg(test)]
mod view_tests;
#[cfg(test)]
mod work_plane_tests;

#[cfg(test)]
mod annotation_tests;
#[cfg(test)]
mod circulation_tests;
#[cfg(test)]
mod curve_edit_tests;
#[cfg(test)]
mod curve_tests;
#[cfg(test)]
mod envelope_tests;
#[cfg(test)]
mod family_host_order_tests;
#[cfg(test)]
mod family_push_pull_tests;
#[cfg(test)]
mod family_tests;
#[cfg(test)]
mod family_type_swap_tests;
#[cfg(test)]
mod foundation_tests;
#[cfg(test)]
mod mep_tests;
#[cfg(test)]
mod reference_line_tests;
#[cfg(test)]
mod structure_tests;
