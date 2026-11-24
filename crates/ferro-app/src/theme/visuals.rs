//! egui [`Visuals`] built from a [`Theme`].

use super::Theme;
use eframe::egui::{Stroke, Visuals};

/// egui visuals for `t`: surfaces from the 60 part, widget fills and
/// strokes from the 30 part, selection from the 10 part.
pub(super) fn visuals(t: &Theme, dark: bool) -> Visuals {
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = t.surface;
    v.window_fill = t.bg;
    v.extreme_bg_color = t.bg;
    v.faint_bg_color = t.primary_tint;
    v.code_bg_color = t.primary_tint;
    v.window_stroke = Stroke::new(1.0, t.line);
    v.hyperlink_color = t.primary;
    v.weak_text_color = Some(t.text_weak);

    v.selection.bg_fill = t.accent;
    v.selection.stroke = Stroke::new(1.0, t.on_accent);

    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.surface;
    w.noninteractive.weak_bg_fill = t.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);

    w.inactive.bg_fill = t.primary_tint;
    w.inactive.weak_bg_fill = t.primary_tint;
    w.inactive.fg_stroke = Stroke::new(1.0, t.text);

    w.hovered.bg_fill = t.primary_tint;
    w.hovered.weak_bg_fill = t.primary_tint;
    w.hovered.bg_stroke = Stroke::new(1.0, t.primary);
    w.hovered.fg_stroke = Stroke::new(1.5, t.primary_deep);

    // egui also takes "strong" text from `active`, so its fg is the body
    // text, never a colour that only reads on a filled button.
    w.active.bg_fill = t.primary_tint;
    w.active.weak_bg_fill = t.primary_tint;
    w.active.bg_stroke = Stroke::new(1.5, t.primary_deep);
    w.active.fg_stroke = Stroke::new(2.0, t.text);

    w.open.bg_fill = t.primary_tint;
    w.open.weak_bg_fill = t.primary_tint;
    w.open.bg_stroke = Stroke::new(1.0, t.primary);
    w.open.fg_stroke = Stroke::new(1.0, t.primary_deep);
    v
}
