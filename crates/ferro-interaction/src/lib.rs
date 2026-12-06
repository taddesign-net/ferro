//! Headless interaction layer (ADR 0038): the state and logic between user
//! input and commands. Depends on `ferro-core` and `ferro-snap` only; no
//! window, no GPU, no clock.

#[cfg(test)]
mod edit_tests;
pub mod editing;
#[cfg(test)]
mod harness;
pub mod interaction;
pub mod pointer;
#[cfg(test)]
mod pointer_tests;
pub mod projection;
#[cfg(test)]
mod push_pull_tests;
#[cfg(test)]
mod select_tests;
pub mod selection;
pub mod tools;
pub mod units;
#[cfg(test)]
mod wall_tests;

pub use interaction::{Input, Interaction, Output, UndoStep};
pub use pointer::{Pointer, SnapInputs};
pub use projection::Projection;
