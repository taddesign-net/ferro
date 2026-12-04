//! The selection history: the selection before and after each undo step,
//! so undo and redo restore what was being worked on (Revit; ADR 0010
//! amendment "Undo and redo", ADR 0038 §5).

use ferro_core::ElementId;
use std::collections::HashSet;

/// The selection around one undo step.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SelectionStep {
    /// The step's name in the session, to notice a stack changed elsewhere.
    name: String,
    before: Vec<ElementId>,
    after: Vec<ElementId>,
}

/// The selection before and after each undo step, by undo depth, so undo
/// and redo restore it. Steps are noticed by watching the undo depth
/// after commands run, which covers every path that runs a command.
#[derive(Debug, Clone, Default)]
pub struct SelectionSteps {
    /// Entry `i` belongs to the step that made the undo depth `i + 1`.
    steps: Vec<Option<SelectionStep>>,
    seen_depth: usize,
    seen: Vec<ElementId>,
}

fn sorted(sel: &HashSet<ElementId>) -> Vec<ElementId> {
    let mut v: Vec<ElementId> = sel.iter().copied().collect();
    v.sort();
    v
}

impl SelectionSteps {
    /// Record the steps added since the last call (`names` most recent
    /// first, as [`Session::undo_names`]), with the selection then and now.
    ///
    /// [`Session::undo_names`]: ferro_core::Session::undo_names
    pub fn observe(&mut self, names: &[&str], sel: &HashSet<ElementId>) {
        let depth = names.len();
        let now = sorted(sel);
        if depth > self.seen_depth {
            self.steps.truncate(self.seen_depth);
            for d in self.seen_depth..depth {
                self.steps.push(Some(SelectionStep {
                    name: names[depth - 1 - d].to_string(),
                    before: self.seen.clone(),
                    after: now.clone(),
                }));
            }
        } else if depth < self.seen_depth {
            self.steps.truncate(depth);
        }
        self.seen_depth = depth;
        self.seen = now;
    }

    /// Accept the undo depth and selection after an undo or redo without
    /// recording a step (the entries stay for redo).
    pub fn moved(&mut self, depth: usize, sel: &HashSet<ElementId>) {
        self.seen_depth = depth;
        self.seen = sorted(sel);
    }

    /// The selection to show after undoing back to `depth`: the one before
    /// the step that made `depth + 1`, when that step is `name`.
    pub fn before(&self, depth: usize, name: &str) -> Option<&[ElementId]> {
        match self.steps.get(depth) {
            Some(Some(s)) if s.name == name => Some(&s.before),
            _ => None,
        }
    }

    /// The selection to show after redoing up to `depth` (≥ 1): the one
    /// after the step that made it, when that step is `name`.
    pub fn after(&self, depth: usize, name: &str) -> Option<&[ElementId]> {
        match self.steps.get(depth.checked_sub(1)?) {
            Some(Some(s)) if s.name == name => Some(&s.after),
            _ => None,
        }
    }

    /// The undo depth seen by the last [`observe`](Self::observe) or
    /// [`moved`](Self::moved).
    pub fn depth(&self) -> usize {
        self.seen_depth
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sel(ids: &[u64]) -> HashSet<ElementId> {
        ids.iter().map(|i| ElementId(*i)).collect()
    }

    #[test]
    fn selection_steps_restore_before_on_undo_and_after_on_redo() {
        let mut s = SelectionSteps::default();
        s.observe(&[], &sel(&[1]));
        // Delete of 1: the selection empties in the same frame.
        s.observe(&["delete_elements"], &sel(&[]));
        assert_eq!(s.before(0, "delete_elements"), Some(&[ElementId(1)][..]));
        assert_eq!(s.after(1, "delete_elements"), Some(&[][..]));
        // A step from elsewhere with the same depth is not trusted.
        assert_eq!(s.before(0, "move_elements"), None);
        // Undo then redo keep the entries; a new step replaces them.
        s.moved(0, &sel(&[1]));
        s.moved(1, &sel(&[]));
        s.moved(0, &sel(&[1]));
        s.observe(&["move_elements"], &sel(&[1]));
        assert_eq!(s.before(0, "delete_elements"), None);
        assert_eq!(s.before(0, "move_elements"), Some(&[ElementId(1)][..]));
    }

    #[test]
    fn selection_steps_degenerate_depths() {
        let mut s = SelectionSteps::default();
        assert_eq!(s.after(0, "x"), None);
        assert_eq!(s.before(5, "x"), None);
        // Two steps in one frame share the frame's selections.
        s.observe(&["b", "a"], &sel(&[2]));
        assert_eq!(s.before(0, "a"), Some(&[][..]));
        assert_eq!(s.after(2, "b"), Some(&[ElementId(2)][..]));
        // Steps merged away (depth drops without undo) are forgotten.
        s.observe(&["merged"], &sel(&[2]));
        assert_eq!(s.after(2, "b"), None);
        assert_eq!(s.depth(), 1);
    }
}
