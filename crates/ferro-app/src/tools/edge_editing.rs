//! *Clean up*, *Make Faces* and *Unhide edges* on the edited Form (ADR 0030
//! amendment 4 §5): each one command and one undo step.

use super::SubPick;
use ferro_core::model::ElementId;
use ferro_core::ops::edge_commands::{CreateFaces, HideEdges, MergeCoplanarFaces};
use ferro_core::topo::EdgeId;

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the registry rows that run them land separately")
)]
impl crate::app::FerroApp {
    /// The edited Form, or a message saying `what` needs one.
    fn edited_form_for(&mut self, what: &str) -> Option<ElementId> {
        let e = self.editing_form();
        if e.is_none() {
            self.say(format!("{what} works on the Form being edited"), true);
        }
        e
    }

    /// *Clean up*: erase the edges between faces in one plane on the
    /// edited Form (`merge_coplanar_faces`). `true` when it ran.
    pub(crate) fn clean_up(&mut self) -> bool {
        let Some(element) = self.edited_form_for("Clean up") else {
            return false;
        };
        self.run(
            MergeCoplanarFaces {
                element,
                faces: None,
            }
            .into(),
        )
    }

    /// *Make Faces*: a face for each closed planar loop of open edges of
    /// the edited Form, of the picked edges when edges are picked
    /// (`create_faces`). `true` when it ran.
    pub(crate) fn make_faces(&mut self) -> bool {
        let Some(element) = self.edited_form_for("Make Faces") else {
            return false;
        };
        let picked: Vec<EdgeId> = self
            .interaction
            .sub_selection()
            .iter()
            .filter_map(|p| match p {
                SubPick::Edge(e) => Some(*e),
                _ => None,
            })
            .collect();
        let edges = (!picked.is_empty()).then_some(picked);
        self.run(CreateFaces { element, edges }.into())
    }

    /// *Unhide edges*: show every hidden edge of the edited Form again
    /// (`hide_edges` with `hidden: false`). `true` when it ran.
    pub(crate) fn unhide_edges(&mut self) -> bool {
        let Some(element) = self.edited_form_for("Unhide edges") else {
            return false;
        };
        let edges: Vec<EdgeId> = self
            .doc()
            .get(element)
            .and_then(|x| x.geometry())
            .map(|b| {
                b.edges()
                    .map(|(e, _, _)| e)
                    .filter(|e| b.is_hidden(*e))
                    .collect()
            })
            .unwrap_or_default();
        if edges.is_empty() {
            self.say("The edited Form has no hidden edges", false);
            return false;
        }
        self.run(
            HideEdges {
                element,
                edges,
                hidden: false,
            }
            .into(),
        )
    }
}
