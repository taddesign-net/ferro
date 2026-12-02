use super::EdgeId;
use crate::geom::Curve;
use serde::{Deserialize, Serialize};

/// A run of body edges that facet one exact curve (an `Arc` today), kept with
/// that curve; picked, snapped and dimensioned as one edge (ADR 0030 §5,
/// amendment 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurveEdge {
    /// The exact curve, running from the first edge to the last.
    pub curve: Curve,
    /// Contiguous edges in curve order; a closed curve's last edge meets the first.
    pub edges: Vec<EdgeId>,
}
