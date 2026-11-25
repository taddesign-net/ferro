//! Screen rects of the registry buttons and Ribbon tabs drawn in the last
//! frames, so the UI script driver (ADR 0023) can click them by id or label.
//! Nothing is recorded until [`enable`] is called.

use eframe::egui::{self, Id, Rect};
use std::collections::HashMap;

/// One recorded widget: its label, rect (points), the layer it was drawn
/// on and the pass it was drawn in.
#[derive(Clone, Debug)]
struct Drawn {
    label: String,
    rect: Rect,
    layer: egui::LayerId,
    pass: u64,
}

/// The recorded widgets, kept in the context's temporary data.
#[derive(Clone, Debug, Default)]
struct DrawnRects {
    on: bool,
    map: HashMap<String, Drawn>,
}

/// A widget counts as on screen when drawn in one of this many latest passes.
const FRESH_PASSES: u64 = 2;

fn key() -> Id {
    Id::unique("ferro_drawn_rects")
}

/// Start recording drawn widgets on `ctx`.
pub fn enable(ctx: &egui::Context) {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<DrawnRects>(key()).on = true);
}

/// The key of Ribbon tab `label`: `tab:` and its first word in lower case
/// (`tab:structure`, `tab:massing` for *Massing & Site*, `tab:add-ins`).
pub fn tab_key(label: &str) -> String {
    let word = label.split_whitespace().next().unwrap_or_default();
    format!("tab:{}", word.to_lowercase())
}

/// The key of the arrow (list) part of split button `head`
/// (`wall_split:arrow`); the main part is keyed by `head` itself.
pub fn arrow_key(head: &str) -> String {
    format!("{head}:arrow")
}

/// The key of Options Bar control `label`: `opt:` and the label in lower
/// case with `_` for spaces (`opt:multiple`, `opt:apply_angle`).
pub fn option_key(label: &str) -> String {
    format!("opt:{}", label.to_lowercase().replace(' ', "_"))
}

/// The key of Ribbon group `caption` collapsed into one dropdown
/// (`group:build`).
pub fn group_key(caption: &str) -> String {
    format!("group:{}", caption.to_lowercase())
}

/// Record that the widget `id` labelled `label` was drawn at `rect` (points),
/// clipped to what `ui` shows. Does nothing unless [`enable`]d.
pub fn note(ui: &egui::Ui, id: &str, label: &str, rect: Rect) {
    let shown = rect.intersect(ui.clip_rect());
    if !shown.is_positive() {
        return;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    let layer = ui.layer_id();
    ui.ctx().data_mut(|d| {
        let r = d.get_temp_mut_or_default::<DrawnRects>(key());
        if r.on {
            r.map.insert(
                id.to_string(),
                Drawn {
                    label: label.to_string(),
                    rect: shown,
                    layer,
                    pass,
                },
            );
        }
    });
}

/// [`note`], and also under `<place>:<id>` with no label, so a script can
/// click the copy in one place (`tool_strip:move`, `ribbon:move`) when the
/// same entry is drawn in several.
pub fn note_in(ui: &egui::Ui, place: &str, id: &str, label: &str, rect: Rect) {
    note(ui, id, label, rect);
    note(ui, &format!("{place}:{id}"), "", rect);
}

fn fresh(ctx: &egui::Context) -> Vec<(String, Drawn)> {
    let now = ctx.cumulative_pass_nr();
    ctx.data(|d| {
        d.get_temp::<DrawnRects>(key())
            .map(|r| {
                r.map
                    .iter()
                    .filter(|(_, w)| now.saturating_sub(w.pass) <= FRESH_PASSES)
                    .map(|(k, w)| (k.clone(), w.clone()))
                    .collect()
            })
            .unwrap_or_default()
    })
}

/// The on-screen rect of widget `id`, if it was drawn in the latest passes.
pub fn rect_of(ctx: &egui::Context, id: &str) -> Option<Rect> {
    fresh(ctx)
        .into_iter()
        .find(|(k, _)| k == id)
        .map(|(_, w)| w.rect)
}

/// The window or popup drawn over the centre of widget `id`, when one is
/// (a click there would land on it, not on the widget): its id.
pub fn covered_by(ctx: &egui::Context, id: &str) -> Option<Id> {
    let w = fresh(ctx).into_iter().find(|(k, _)| k == id)?.1;
    let top = ctx.layer_id_at(w.rect.center())?;
    (top != w.layer).then_some(top.id)
}

/// The on-screen widget whose label is `label` (ignoring case): its id and
/// rect, or the ids of every match when there is not exactly one.
pub fn find_label(ctx: &egui::Context, label: &str) -> Result<(String, Rect), Vec<String>> {
    let mut hits: Vec<(String, Drawn)> = fresh(ctx)
        .into_iter()
        .filter(|(_, w)| w.label.eq_ignore_ascii_case(label))
        .collect();
    hits.sort_by(|a, b| a.0.cmp(&b.0));
    match hits.as_slice() {
        [(id, w)] => Ok((id.clone(), w.rect)),
        _ => Err(hits.into_iter().map(|(k, _)| k).collect()),
    }
}
