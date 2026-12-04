//! Eraser (`docs/tools/eraser.md`): a click or a stroke deletes elements;
//! with Ctrl, Shift or both it softens, hides or un-softens Form edges
//! (ADR 0030 amendment 4 §5). One command per stroke.

use super::{is_form, pick_sub, SubPick, ToolEvent};
use ferro_core::model::{Document, ElementId};
use ferro_core::ops::commands::DeleteElements;
use ferro_core::ops::edge_commands::{HideEdges, SoftenEdges};
use ferro_core::topo::EdgeId;
use ferro_core::AnyCommand;
use ferro_snap::SnapResult;

/// What an Eraser stroke does, from the modifiers held at its press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EraseMode {
    /// No modifier: delete the elements.
    Delete,
    /// Ctrl: soften the edges.
    Soften,
    /// Ctrl + Shift: make soft edges hard again.
    Unsoften,
    /// Shift: hide the edges (or show hidden ones, picked while editing).
    Hide,
}

impl EraseMode {
    /// The mode for Ctrl (`ctrl`, Cmd on macOS) and Shift held.
    pub fn of(ctrl: bool, shift: bool) -> EraseMode {
        match (ctrl, shift) {
            (false, false) => EraseMode::Delete,
            (true, false) => EraseMode::Soften,
            (true, true) => EraseMode::Unsoften,
            (false, true) => EraseMode::Hide,
        }
    }
}

/// The picks of one click or stroke of the Eraser.
#[derive(Debug, Clone, PartialEq)]
pub struct Stroke {
    /// What the stroke does.
    pub mode: EraseMode,
    /// The elements to delete ([`EraseMode::Delete`]).
    pub elements: Vec<ElementId>,
    /// The Form the stroke changes edges of (its first edge's), and the edges.
    pub edges: Option<(ElementId, Vec<EdgeId>)>,
    /// A Hide stroke that began on a hidden edge shows hidden edges instead.
    pub show: bool,
}

impl Stroke {
    /// An empty stroke in `mode`.
    pub fn new(mode: EraseMode) -> Stroke {
        Stroke {
            mode,
            elements: Vec::new(),
            edges: None,
            show: false,
        }
    }

    /// Add what the snap `s` is on: its element, or its edge of a Form.
    pub fn add(&mut self, doc: &Document, s: &SnapResult) {
        let Some(e) = s.element else { return };
        if self.mode == EraseMode::Delete {
            if !self.elements.contains(&e) {
                self.elements.push(e);
            }
            return;
        }
        if !is_form(doc, e) || self.edges.as_ref().is_some_and(|(f, _)| *f != e) {
            return;
        }
        let Some(SubPick::Edge(edge)) = pick_sub(doc, e, s) else {
            return;
        };
        let hidden = doc
            .get(e)
            .and_then(|x| x.geometry())
            .is_some_and(|b| b.is_hidden(edge));
        let (_, edges) = self.edges.get_or_insert_with(|| (e, Vec::new()));
        if edges.is_empty() {
            self.show = hidden;
        }
        // A Hide stroke hides visible edges, or shows hidden ones: not both.
        if self.mode == EraseMode::Hide && hidden != self.show {
            return;
        }
        if !edges.contains(&edge) {
            edges.push(edge);
        }
    }

    /// The one command the stroke sends; `None` when it picked nothing.
    pub fn command(&self) -> Option<AnyCommand> {
        if self.mode == EraseMode::Delete {
            return (!self.elements.is_empty()).then(|| {
                DeleteElements {
                    elements: self.elements.clone(),
                }
                .into()
            });
        }
        let (element, edges) = self.edges.clone().filter(|(_, v)| !v.is_empty())?;
        Some(match self.mode {
            EraseMode::Hide => HideEdges {
                element,
                edges,
                hidden: !self.show,
            }
            .into(),
            mode => SoftenEdges {
                element,
                edges,
                soft: mode == EraseMode::Soften,
            }
            .into(),
        })
    }

    /// The stroke's command as a tool event.
    pub fn event(&self) -> ToolEvent {
        self.command().map_or(ToolEvent::None, ToolEvent::Commit)
    }
}
