//! egui [`Visuals`] built from a [`Theme`].

use super::{spacing, Theme};
use eframe::egui::{Color32, CornerRadius, Shadow, Stroke, Visuals};

/// egui visuals for `t`: surfaces from the 60 part, widget fills and
/// strokes from the 30 part, selection from the 10 part. Buttons are
/// outlined on the panel (a field-coloured fill and a `line` border), the
/// primary tint only shows on hover and press.
pub(super) fn visuals(t: &Theme, dark: bool) -> Visuals {
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    v.panel_fill = t.surface;
    v.window_fill = t.bg;
    v.extreme_bg_color = t.bg;
    // Grid stripes and faint wells: a neutral step off the field colour.
    v.faint_bg_color = t.surface;
    v.code_bg_color = t.primary_tint;
    v.window_stroke = Stroke::new(1.0, t.line);
    v.hyperlink_color = t.primary;
    v.weak_text_color = Some(t.text_weak);

    v.selection.bg_fill = t.accent;
    v.selection.stroke = Stroke::new(1.0, t.on_accent);

    let radius = CornerRadius::same(spacing::RADIUS);
    v.window_corner_radius = CornerRadius::same(spacing::RADIUS_POPUP);
    v.menu_corner_radius = CornerRadius::same(spacing::RADIUS_POPUP);
    let shade = |a: u8| Color32::from_black_alpha(if dark { a * 3 } else { a });
    v.window_shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: shade(28),
    };
    v.popup_shadow = Shadow {
        offset: [0, 3],
        blur: 10,
        spread: 0,
        color: shade(22),
    };
    v.collapsing_header_frame = false;
    v.indent_has_left_vline = false;
    // A button's resting fill: the field colour, lifted off the panel.
    let rest = if dark { t.primary_tint } else { t.bg };

    let w = &mut v.widgets;
    for s in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        s.corner_radius = radius;
        s.expansion = 0.0;
    }
    w.noninteractive.bg_fill = t.surface;
    w.noninteractive.weak_bg_fill = t.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, t.line);
    w.noninteractive.fg_stroke = Stroke::new(1.0, t.text);

    w.inactive.bg_fill = rest;
    w.inactive.weak_bg_fill = rest;
    w.inactive.bg_stroke = Stroke::new(1.0, t.line);
    w.inactive.fg_stroke = Stroke::new(1.0, t.text);

    w.hovered.bg_fill = t.primary_tint;
    w.hovered.weak_bg_fill = t.primary_tint;
    w.hovered.bg_stroke = Stroke::new(1.0, t.primary);
    w.hovered.fg_stroke = Stroke::new(1.0, t.primary_deep);

    // egui also takes "strong" text from `active`, so its fg is the body
    // text, never a colour that only reads on a filled button.
    w.active.bg_fill = t.primary_tint;
    w.active.weak_bg_fill = t.primary_tint;
    w.active.bg_stroke = Stroke::new(1.0, t.primary_deep);
    w.active.fg_stroke = Stroke::new(1.0, t.text);

    w.open.bg_fill = t.primary_tint;
    w.open.weak_bg_fill = t.primary_tint;
    w.open.bg_stroke = Stroke::new(1.0, t.primary);
    w.open.fg_stroke = Stroke::new(1.0, t.primary_deep);
    v
}
