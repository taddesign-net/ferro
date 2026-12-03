//! Workset display (ADR 0020 §2.6–§2.8): which elements a view leaves out
//! because their workset is hidden in it or closed, and the colour each
//! user workset gets under worksharing display *Worksets*.

use ferro_core::model::{Document, Element, ElementId, View};
use std::collections::HashSet;

/// Colours (RGBA 0–1, written to the screen as they are, like element
/// colours) given to user worksets in order, repeating after the last; also
/// the swatches of the Worksets dialog.
pub const WORKSET_PALETTE: [[f32; 4]; 8] = [
    [0.20, 0.45, 0.80, 1.0],
    [0.85, 0.45, 0.15, 1.0],
    [0.25, 0.65, 0.30, 1.0],
    [0.75, 0.25, 0.55, 1.0],
    [0.85, 0.75, 0.15, 1.0],
    [0.20, 0.70, 0.75, 1.0],
    [0.55, 0.35, 0.20, 1.0],
    [0.50, 0.40, 0.80, 1.0],
];

/// Why a view leaves an element out because of its workset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorksetHide {
    /// The workset is closed (per user: hidden in every view, not picked).
    Closed,
    /// The workset is hidden in this view (*Reveal hidden elements* shows it).
    HiddenInView,
}

/// Whether `e` is left out of `view` because of its workset: closed
/// worksets (`closed`) first, then the view's workset visibility. Elements
/// on derived worksets, and every element of a document that is not
/// workshared, are never left out.
pub fn workset_hide(
    doc: &Document,
    view: Option<&View>,
    closed: &HashSet<ElementId>,
    e: &Element,
) -> Option<WorksetHide> {
    let w = e.workset?;
    if closed.contains(&w) {
        return Some(WorksetHide::Closed);
    }
    match view {
        Some(v) if !doc.workset_shown_in(v, w) => Some(WorksetHide::HiddenInView),
        _ => None,
    }
}

/// The elements of the closed worksets `closed`; empty when none is
/// closed.
pub fn closed_elements(doc: &Document, closed: &HashSet<ElementId>) -> HashSet<ElementId> {
    if closed.is_empty() {
        return HashSet::new();
    }
    doc.elements()
        .filter(|e| e.workset.is_some_and(|w| closed.contains(&w)))
        .map(|e| e.id)
        .collect()
}

/// The elements `view` hides through its workset visibility (not the
/// closed ones).
pub fn hidden_in_view(doc: &Document, view: &View) -> HashSet<ElementId> {
    if !doc.is_workshared() {
        return HashSet::new();
    }
    doc.elements()
        .filter(|e| e.workset.is_some_and(|w| !doc.workset_shown_in(view, w)))
        .map(|e| e.id)
        .collect()
}

/// The colour of user workset `ws`: its place among the document's
/// worksets in the palette. `None` for an id that is not a user workset.
pub fn workset_color(doc: &Document, ws: ElementId) -> Option<[f32; 4]> {
    let i = doc.worksets().iter().position(|e| e.id == ws)?;
    Some(WORKSET_PALETTE[i % WORKSET_PALETTE.len()])
}

/// Each user workset and its colour, in order.
pub fn workset_colors(doc: &Document) -> Vec<(ElementId, [f32; 4])> {
    doc.worksets()
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id, WORKSET_PALETTE[i % WORKSET_PALETTE.len()]))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::model::{View, ViewCamera, ViewType, WorksetVisibility};
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::{json, Value};

    fn run(s: &mut Session, tool: &str, args: Value) -> ElementId {
        let cmd = AnyCommand::from_tool(tool, &args).unwrap();
        let out = s
            .execute(cmd, &ExecContext::user())
            .unwrap_or_else(|e| panic!("{tool}: {e:?}"))
            .output;
        serde_json::from_value(out["element"].clone()).unwrap()
    }

    fn cube(s: &mut Session, x: f64) -> ElementId {
        run(
            s,
            "create_box",
            json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
        )
    }

    /// Two boxes, worksets "Workset1" (default) and "Shell" with the second
    /// box on Shell.
    fn workshared() -> (Session, [ElementId; 2], [ElementId; 2]) {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let a = cube(&mut s, 0.0);
        let b = cube(&mut s, 2000.0);
        let w1 = run(&mut s, "create_workset", json!({"name": "Workset1"}));
        let w2 = run(&mut s, "create_workset", json!({"name": "Shell"}));
        let cmd = AnyCommand::from_tool(
            "set_element_workset",
            &json!({"elements": [b], "workset": w2}),
        )
        .unwrap();
        s.execute(cmd, &ExecContext::user()).unwrap();
        (s, [a, b], [w1, w2])
    }

    fn view3d() -> View {
        let t = ViewType::View3D {
            section_plane: None,
            section_box: None,
        };
        View::new(t, ViewCamera::default_3d())
    }

    fn view_hiding(ws: ElementId) -> View {
        let mut v = view3d();
        v.workset_visibility = vec![WorksetVisibility {
            workset: ws,
            shown: false,
        }];
        v
    }

    #[test]
    fn workset_hidden_in_a_view_leaves_its_elements_out_of_that_view_only() {
        let (s, [a, b], [_, w2]) = workshared();
        let doc = s.doc();
        let hiding = view_hiding(w2);
        let other = view3d();
        let none = HashSet::new();
        assert_eq!(hidden_in_view(doc, &hiding), HashSet::from([b]));
        assert!(hidden_in_view(doc, &other).is_empty());
        let eb = doc.get(b).unwrap();
        assert_eq!(
            workset_hide(doc, Some(&hiding), &none, eb),
            Some(WorksetHide::HiddenInView)
        );
        assert_eq!(workset_hide(doc, Some(&other), &none, eb), None);
        assert_eq!(
            workset_hide(doc, Some(&hiding), &none, doc.get(a).unwrap()),
            None
        );
        assert_eq!(workset_hide(doc, None, &none, eb), None);
    }

    #[test]
    fn workset_closed_leaves_its_elements_out_of_every_view() {
        let (s, [a, b], [w1, w2]) = workshared();
        let doc = s.doc();
        let closed = HashSet::from([w2]);
        assert_eq!(closed_elements(doc, &closed), HashSet::from([b]));
        assert!(closed_elements(doc, &HashSet::new()).is_empty());
        let eb = doc.get(b).unwrap();
        for v in [None, Some(view3d()), Some(view_hiding(w2))] {
            assert_eq!(
                workset_hide(doc, v.as_ref(), &closed, eb),
                Some(WorksetHide::Closed),
                "closed wins over the view"
            );
        }
        assert_eq!(workset_hide(doc, None, &closed, doc.get(a).unwrap()), None);
        // Closing the default too leaves nothing but derived elements.
        let both = HashSet::from([w1, w2]);
        assert_eq!(closed_elements(doc, &both), HashSet::from([a, b]));
    }

    #[test]
    fn workset_display_of_an_unworkshared_document_hides_and_colours_nothing() {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let a = cube(&mut s, 0.0);
        let doc = s.doc();
        let v = view3d();
        assert!(hidden_in_view(doc, &v).is_empty());
        assert_eq!(
            workset_hide(doc, Some(&v), &HashSet::from([a]), doc.get(a).unwrap()),
            None
        );
        assert!(workset_colors(doc).is_empty());
        assert_eq!(workset_color(doc, a), None);
    }

    #[test]
    fn workset_colours_follow_the_workset_order_and_repeat() {
        let (mut s, [a, _], [w1, w2]) = workshared();
        assert_eq!(workset_color(s.doc(), w1), Some(WORKSET_PALETTE[0]));
        assert_eq!(workset_color(s.doc(), w2), Some(WORKSET_PALETTE[1]));
        assert_eq!(workset_color(s.doc(), a), None, "not a workset");
        assert_ne!(WORKSET_PALETTE[0], WORKSET_PALETTE[1]);
        let mut ids = vec![w1, w2];
        for i in 2..=WORKSET_PALETTE.len() {
            ids.push(run(
                &mut s,
                "create_workset",
                json!({"name": format!("W{i}")}),
            ));
        }
        let all = workset_colors(s.doc());
        assert_eq!(all.len(), WORKSET_PALETTE.len() + 1);
        assert_eq!(all.iter().map(|(w, _)| *w).collect::<Vec<_>>(), ids);
        assert_eq!(all[WORKSET_PALETTE.len()].1, WORKSET_PALETTE[0], "repeats");
    }
}
