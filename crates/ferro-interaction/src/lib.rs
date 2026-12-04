//! Headless interaction layer (ADR 0038): the state and logic between user
//! input and commands. Depends on `ferro-core` and `ferro-snap` only; no
//! window, no GPU, no clock.

pub mod interaction;
pub mod projection;
pub mod tools;
pub mod units;

pub use interaction::{Input, Interaction, Output};
pub use projection::Projection;
