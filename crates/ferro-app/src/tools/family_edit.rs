//! Family freeform editing (ADR 0030 amendment 3 §11): editing an instance
//! of a parametric family first warns once (`Interaction` asks; its
//! *Continue* makes the family Direct and edits the instance).

pub use ferro_interaction::tools::family_edit::FamilyEditWarning;
