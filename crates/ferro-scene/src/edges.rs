//! Edges to draw for a body.

use ferro_core::topo::{Body, EdgeId};
use ferro_core::Point3;

/// The set an edge of a body is in (ADR 0030 amendment 4): neither, soft
/// or hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EdgeKind {
    /// In neither set: drawn in every style.
    Hard,
    /// A soft edge: drawn dashed only in wireframe and in editing.
    Soft,
    /// A hidden edge: drawn dashed, and picked, only in editing.
    Hidden,
}

/// Where edges are drawn: a display style, or the element being edited.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeView {
    /// Shaded (and X-ray) faces.
    Shaded,
    /// Hidden line: white faces, black edges.
    HiddenLine,
    /// Edges only.
    Wireframe,
    /// The element is being edited (any style).
    Editing,
}

impl EdgeKind {
    /// How an edge of this kind shows in `view`: `None` when it is not
    /// drawn, else whether it is dashed (ADR 0030 amendment 4 §4).
    pub fn drawn(self, view: EdgeView) -> Option<bool> {
        match (self, view) {
            (EdgeKind::Hard, _) => Some(false),
            (EdgeKind::Soft, EdgeView::Wireframe | EdgeView::Editing) => Some(true),
            (EdgeKind::Hidden, EdgeView::Editing) => Some(true),
            _ => None,
        }
    }

    /// Whether an edge of this kind can be picked: a hidden edge only in
    /// editing.
    pub fn pickable(self, editing: bool) -> bool {
        self != EdgeKind::Hidden || editing
    }
}

/// The kind of edge `e` of `body`.
pub fn edge_kind(body: &Body, e: EdgeId) -> EdgeKind {
    if body.is_hidden(e) {
        EdgeKind::Hidden
    } else if body.is_soft(e) {
        EdgeKind::Soft
    } else {
        EdgeKind::Hard
    }
}

/// Every edge of the body with its kind (model coordinates, mm), in the
/// body's edge order (deterministic). Loose edges and edges of open bodies
/// are hard.
pub fn body_edges(body: &Body) -> Vec<(Point3, Point3, EdgeKind)> {
    body.edges()
        .map(|(e, a, b)| (a, b, edge_kind(body, e)))
        .collect()
}

/// The edges of `body` drawn in `view`, each with whether it is dashed.
pub fn drawn_edges(body: &Body, view: EdgeView) -> Vec<(Point3, Point3, bool)> {
    body_edges(body)
        .into_iter()
        .filter_map(|(a, b, k)| k.drawn(view).map(|dashed| (a, b, dashed)))
        .collect()
}

/// The edges of `body` that can be picked (`editing`: the body is being
/// edited), in id order.
pub fn pick_edges(body: &Body, editing: bool) -> Vec<EdgeId> {
    body.edges()
        .map(|(e, _, _)| e)
        .filter(|e| edge_kind(body, *e).pickable(editing))
        .collect()
}

/// The hard edges (model coordinates, mm): what the shaded and hidden-line
/// styles draw. Output follows the body's edge order.
pub fn visible_edges(body: &Body) -> Vec<(Point3, Point3)> {
    body_edges(body)
        .into_iter()
        .filter(|(_, _, k)| *k == EdgeKind::Hard)
        .map(|(a, b, _)| (a, b))
        .collect()
}
