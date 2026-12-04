//! The dock panel template: every panel body (Properties, Type, Project
//! Browser, Materials, Messages) is built from these parts, so they read as
//! one product (Revit's palettes): a header, collapsible section bars, a
//! two-column property table with a fixed label column, full-width list
//! rows, toolbars and empty states. Panels never style these by hand.

use crate::theme::{self, spacing, typography};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, Rect, Response, Role, Sense, Stroke, Ui,
    Vec2, WidgetInfo,
};
use std::hash::Hash;

/// Share of the table width given to the label column (Revit ≈ 45 %).
pub const LABEL_SHARE: f32 = 0.40;
/// Narrowest and widest label column (points).
pub const LABEL_MIN: f32 = 76.0;
/// Widest label column (points).
pub const LABEL_MAX: f32 = 170.0;
/// Air between a table's outline and its labels (points).
const PAD: f32 = 5.0;
/// Indent of one tree level in a list (points).
pub const INDENT: f32 = 14.0;

/// Width of the label column of a table `w` points wide.
pub fn label_width(w: f32) -> f32 {
    (w * LABEL_SHARE).clamp(LABEL_MIN, LABEL_MAX).min(w * 0.6)
}

/// The panel's title block: `title` (heading) and an optional weak
/// `subtitle` beside it, a hairline under both.
pub fn header(ui: &mut Ui, title: &str, subtitle: Option<&str>) {
    ui.horizontal(|ui| {
        ui.set_min_height(spacing::ROW + 2.0);
        ui.label(egui::RichText::new(title).font(typography::heading()));
        if let Some(s) = subtitle {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(typography::caption_text(s));
            });
        }
    });
    hairline(ui);
}

/// A full-width hairline in the `line` colour.
pub fn hairline(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(
        r.x_range(),
        r.center().y,
        Stroke::new(1.0, theme::of(ui).line),
    );
}

/// A collapsible section bar (Revit's property groups, the Project
/// Browser's branches): chevron, semibold title, optional weak `detail`
/// on the right (a count, an id); `add` draws the body while open. The open state persists per
/// `salt`. Returns the body's value when open.
pub fn section<R>(
    ui: &mut Ui,
    salt: impl Hash + std::fmt::Debug,
    title: &str,
    detail: Option<&str>,
    default_open: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let id = ui.make_persistent_id(("ferro_panel_section", salt));
    let mut state = egui::collapsing_header::CollapsingState::load_with_default_open(
        ui.ctx(),
        id,
        default_open,
    );
    let t = theme::of(ui);
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, spacing::ROW), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
    if resp.clicked() {
        state.toggle(ui);
    }
    let open = state.is_open();
    let fill = if resp.hovered() {
        t.primary_tint
    } else {
        t.surface
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(spacing::RADIUS), fill);
    chevron(
        ui.painter(),
        egui::pos2(rect.left() + 10.0, rect.center().y),
        open,
        t.text_weak,
    );
    ui.painter().text(
        egui::pos2(rect.left() + 20.0, rect.center().y),
        Align2::LEFT_CENTER,
        title,
        typography::strong(),
        t.text,
    );
    if let Some(d) = detail {
        ui.painter().text(
            egui::pos2(rect.right() - 8.0, rect.center().y),
            Align2::RIGHT_CENTER,
            d,
            typography::caption(),
            t.text_weak,
        );
    }
    super::drawn::note(ui, &format!("section:{title}"), title, rect);
    state.store(ui.ctx());
    if !open {
        ui.add_space(2.0);
        return None;
    }
    ui.add_space(spacing::GAP_Y);
    let r = ui
        .scope(|ui| {
            ui.spacing_mut().indent = 0.0;
            add(ui)
        })
        .inner;
    ui.add_space(spacing::GAP_Y + 2.0);
    Some(r)
}

/// A small chevron pointing right (closed) or down (open).
fn chevron(painter: &egui::Painter, c: egui::Pos2, open: bool, color: Color32) {
    let pts = if open {
        vec![
            c + Vec2::new(-3.5, -1.5),
            c + Vec2::new(3.5, -1.5),
            c + Vec2::new(0.0, 2.5),
        ]
    } else {
        vec![
            c + Vec2::new(-1.5, -3.5),
            c + Vec2::new(2.5, 0.0),
            c + Vec2::new(-1.5, 3.5),
        ]
    };
    painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// A property table (Revit's Properties grid): two columns, the labels in
/// a fixed column, a divider between label and value, quiet stripes, an
/// outline, rows [`spacing::ROW`] high. `add` writes the rows of an
/// `egui::Grid` (`label`, value widget, `end_row`). Text fields and combo
/// boxes fill the value column.
pub fn table<R>(
    ui: &mut Ui,
    salt: impl Hash + std::fmt::Debug,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    split_table(ui, salt, None, add)
}

/// A [`table`] whose label column width is kept under `split` and set by
/// dragging the divider; tables given the same `split` share it (Revit's
/// Properties splitter).
pub fn split_table<R>(
    ui: &mut Ui,
    salt: impl Hash + std::fmt::Debug,
    split: Option<egui::Id>,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    ui.add_space(1.0);
    let full = ui.available_width();
    let left = ui.cursor().left();
    // The rows sit `PAD` inside the outline, so labels get a little air.
    let w = full - 2.0 * PAD;
    let gap = spacing::GRID_GAP.x;
    let widest = (w * 0.7).max(LABEL_MIN);
    let lw = split
        .and_then(|id| ui.ctx().data_mut(|d| d.get_persisted::<f32>(id)))
        .map(|x| x.clamp(LABEL_MIN, widest))
        .unwrap_or_else(|| label_width(w));
    let handle = split.map(|_| ui.make_persistent_id(("ferro_panel_split", &salt)));
    let vw = (w - lw - gap).max(48.0);
    let t = theme::of(ui);
    let inner = ui.horizontal_top(|ui| {
        ui.add_space(PAD);
        // Cells cut long text short instead of wrapping: every row keeps
        // its height.
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let s = ui.spacing_mut();
        s.text_edit_width = vw - 4.0;
        s.combo_width =
            (vw - 4.0 - s.icon_width - s.icon_spacing - s.button_padding.x * 2.0).max(40.0);
        s.interact_size.x = 24.0;
        // A slider leaves room for its value box.
        s.slider_width = (vw - 64.0).max(40.0);
        egui::Grid::new(("ferro_panel_table", salt))
            .num_columns(2)
            .striped(true)
            .spacing(spacing::GRID_GAP)
            .min_col_width(lw)
            .max_col_width(vw.max(lw))
            .min_row_height(spacing::ROW)
            .show(ui, add)
    });
    let rows = inner.inner.response.rect;
    let r = Rect::from_min_max(
        egui::pos2(left, rows.top() - 1.0),
        egui::pos2(left + full, rows.bottom() + 1.0),
    );
    if rows.height() > 0.0 {
        let x = rows.left() + lw + gap / 2.0;
        if let (Some(split), Some(handle)) = (split, handle) {
            let grip = Rect::from_x_y_ranges(x - 3.0..=x + 3.0, r.y_range());
            let resp = ui.interact(grip, handle, Sense::drag());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if resp.dragged() {
                let nw = (lw + resp.drag_delta().x).clamp(LABEL_MIN, widest);
                ui.ctx().data_mut(|d| d.insert_persisted(split, nw));
            }
        }
        ui.painter().vline(x, r.y_range(), Stroke::new(1.0, t.line));
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(spacing::RADIUS),
            Stroke::new(1.0, t.line),
            egui::StrokeKind::Inside,
        );
    }
    ui.add_space(1.0);
    inner.inner.inner
}

/// A table label cell: body text, cut short with "…" to the label column.
pub fn label(ui: &mut Ui, text: &str) -> Response {
    ui.add(egui::Label::new(text).truncate())
}

/// What a list row shows.
#[derive(Debug, Clone, Copy, Default)]
pub struct ListRow<'a> {
    /// Tree depth (0 = top).
    pub depth: usize,
    /// A colour swatch before the label (materials).
    pub swatch: Option<Color32>,
    /// A small outlined badge before the label ("3D", "Plan").
    pub badge: Option<&'a str>,
    /// The row's text.
    pub label: &'a str,
    /// Weak text on the right (an elevation, a count).
    pub detail: Option<&'a str>,
    /// Whether the row is the current one.
    pub selected: bool,
}

/// A full-width list or tree row (Revit's Project Browser rows): the whole
/// row is the click target, the current row a primary tint with a primary
/// bar on its left edge. `trailing` draws small controls at the right end
/// (drawn after the row, so they take their own clicks). Returns the row's
/// response.
pub fn list_row(
    ui: &mut Ui,
    salt: impl Hash + std::fmt::Debug,
    row: ListRow<'_>,
    trailing: impl FnOnce(&mut Ui),
) -> Response {
    let t = theme::of(ui);
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, spacing::ROW), Sense::hover());
    let id = ui.make_persistent_id(("ferro_panel_row", salt));
    let resp = ui.interact(rect, id, Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::ListItem, true, row.selected, row.label));
    let painter = ui.painter();
    if row.selected {
        painter.rect_filled(rect, CornerRadius::same(spacing::RADIUS), t.primary_tint);
        painter.rect_filled(
            Rect::from_min_size(rect.min, Vec2::new(2.0, rect.height())),
            CornerRadius::same(1),
            t.primary,
        );
    } else if resp.hovered() {
        painter.rect_filled(rect, CornerRadius::same(spacing::RADIUS), t.surface);
    }
    let mut x = rect.left() + 8.0 + row.depth as f32 * INDENT;
    let cy = rect.center().y;
    if let Some(c) = row.swatch {
        let s = Rect::from_center_size(egui::pos2(x + 7.0, cy), Vec2::splat(14.0));
        painter.rect(
            s,
            CornerRadius::same(2),
            c,
            Stroke::new(1.0, t.line),
            egui::StrokeKind::Inside,
        );
        x += 14.0 + 8.0;
    }
    if let Some(b) = row.badge {
        let g = painter.layout_no_wrap(b.to_string(), typography::caption(), t.text_weak);
        let br = Rect::from_min_size(egui::pos2(x, cy - 8.0), Vec2::new(g.size().x + 8.0, 16.0));
        painter.rect_stroke(
            br,
            CornerRadius::same(spacing::RADIUS),
            Stroke::new(1.0, t.text_weak),
            egui::StrokeKind::Inside,
        );
        painter.galley(br.center() - g.size() / 2.0, g, t.text_weak);
        x = br.right() + 6.0;
    }
    // Trailing controls first (right to left), so the label knows its room.
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect.shrink2(Vec2::new(4.0, 0.0)))
            .layout(Layout::right_to_left(Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 4.0;
    child.spacing_mut().button_padding = Vec2::new(4.0, 1.0);
    if let Some(d) = row.detail {
        child.label(typography::caption_text(d));
    }
    trailing(&mut child);
    let right = child.min_rect().left().min(rect.right()) - 6.0;
    let font = if row.selected {
        typography::strong()
    } else {
        typography::body()
    };
    let text_rect = Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(right, rect.bottom()));
    let galley = ui
        .painter()
        .layout(row.label.to_string(), font, t.text, f32::INFINITY);
    ui.painter().with_clip_rect(text_rect).galley(
        egui::pos2(x, cy - galley.size().y / 2.0),
        galley,
        t.text,
    );
    resp
}

/// A frameless small action (list rows, table cells): caption size in the
/// primary colour, like a link.
pub fn icon_button(ui: &mut Ui, text: &str, tip: &str) -> Response {
    let c = theme::of(ui).primary;
    ui.add(
        egui::Button::new(
            egui::RichText::new(text)
                .font(typography::caption())
                .color(c),
        )
        .frame(false)
        .min_size(Vec2::new(18.0, 18.0)),
    )
    .on_hover_text(tip)
}

/// A toolbar row at the top or bottom of a panel: controls laid out left
/// to right with the grid gap, wrapping on a narrow panel.
pub fn toolbar<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.add_space(2.0);
    let r = ui
        .horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, spacing::GAP_Y);
            add(ui)
        })
        .inner;
    ui.add_space(2.0);
    r
}

/// An empty state: a weak line, and an optional caption hint under it.
pub fn empty(ui: &mut Ui, text: &str, hint: Option<&str>) {
    ui.add_space(spacing::GAP_Y);
    ui.label(egui::RichText::new(text).weak());
    if let Some(h) = hint {
        ui.label(typography::caption_text(h));
    }
    ui.add_space(spacing::GAP_Y);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_column_stays_between_its_bounds() {
        assert_eq!(label_width(1000.0), LABEL_MAX);
        assert!((label_width(300.0) - 300.0 * LABEL_SHARE).abs() < 1e-3);
        assert_eq!(label_width(150.0), LABEL_MIN);
        // Degenerate: a very narrow panel keeps room for the value.
        assert!(label_width(100.0) < 61.0);
    }

    #[test]
    fn rows_and_sections_lay_out_in_a_headless_frame() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut clicked = false;
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            header(ui, "Walls", Some("#6"));
            section(ui, "s", "Constraints", Some("2"), true, |ui| {
                table(ui, "t", |ui| {
                    label(ui, "A very long label that must be cut short");
                    ui.label("value");
                    ui.end_row();
                });
            });
            let r = list_row(
                ui,
                "r",
                ListRow {
                    label: "Level 1",
                    detail: Some("3000 mm"),
                    selected: true,
                    ..Default::default()
                },
                |_| {},
            );
            clicked = r.clicked();
            empty(ui, "Nothing selected.", Some("Select an element."));
        });
        out.textures_delta.clear();
        assert!(!clicked);
    }
}
