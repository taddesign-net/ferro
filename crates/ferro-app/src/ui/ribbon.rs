//! The Ribbon (glossary, ADR 0010 §3), top to bottom as Revit: a slim row
//! with the logo, the File (application) button, the Quick Access Toolbar
//! and the project name centred; the tab row; and the ribbon panel of
//! grouped buttons with their caption beneath. While the selection is
//! non-empty a contextual *Modify | <Category>* tab is added and selected.
//!
//! The Ribbon has a fixed height ([`HEIGHT`]) and never grows, so the
//! viewport below never moves. Groups are Revit panels of large buttons,
//! split buttons, stacks, icon rows, combo boxes and check boxes with a
//! title bar beneath (ADR 0022 amendment 2); when a tab does not fit the
//! window its last groups collapse into one large dropdown each, as Revit
//! does.
//!
//! Tabs, groups, the Quick Access Toolbar and the File menu are drawn from
//! the command registry (ADR 0022, `ui::registry`); this file only draws.

use super::dock::{self, DockPanel};
use super::icons::{self, Icon};
use super::registry::{self, MenuItem, RegistryEntry, RibbonGroup, Run, Slot, Small};
use super::tool_strip;
use crate::app::{FerroApp, Workspace};
use crate::theme::{self, spacing, typography};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, PopupCloseBehavior,
    RichText, Sense, Stroke, Vec2,
};
use ferro_core::model::Category;
use ferro_core::ops::commands::CreateLevel;
use ferro_core::Length;

/// Height of a group's button area, points.
const BODY: f32 = 72.0;
/// Height of a group's caption, points.
const CAPTION: f32 = 18.0;
/// Height of a small (stacked) button.
const SMALL_H: f32 = 23.0;
/// Height of the Quick Access row, points.
pub const QUICK_ROW: f32 = 34.0;
/// Height of the tab row, points.
pub const TAB_ROW: f32 = 28.0;
/// Height of the ribbon panel (groups and captions), points.
pub const PANEL: f32 = BODY + CAPTION + 4.0;
/// The whole Ribbon's fixed height, points.
pub const HEIGHT: f32 = QUICK_ROW + TAB_ROW + 1.0 + PANEL;

/// A tab of the Ribbon, in Revit's order (ADR 0022 amendment 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RibbonTab {
    #[default]
    Architecture,
    Structure,
    Systems,
    Insert,
    Annotate,
    /// *Massing & Site*: the free 3D drawing (SketchUp) tools and site.
    Massing,
    Collaborate,
    View,
    Manage,
    /// *Add-ins*: plugin commands (the Revit tab name; the concept stays
    /// `Plugin`, ADR 0009).
    AddIns,
    Modify,
    /// *Modify | <Category>*, present while something is selected.
    Contextual,
}

impl RibbonTab {
    /// The fixed tabs, in order.
    pub const FIXED: [RibbonTab; 11] = [
        RibbonTab::Architecture,
        RibbonTab::Structure,
        RibbonTab::Systems,
        RibbonTab::Insert,
        RibbonTab::Annotate,
        RibbonTab::Massing,
        RibbonTab::Collaborate,
        RibbonTab::View,
        RibbonTab::Manage,
        RibbonTab::AddIns,
        RibbonTab::Modify,
    ];

    /// Tab label.
    pub fn label(self) -> &'static str {
        match self {
            RibbonTab::Architecture => "Architecture",
            RibbonTab::Structure => "Structure",
            RibbonTab::Systems => "Systems",
            RibbonTab::Insert => "Insert",
            RibbonTab::Annotate => "Annotate",
            RibbonTab::Massing => "Massing & Site",
            RibbonTab::Collaborate => "Collaborate",
            RibbonTab::View => "View",
            RibbonTab::Manage => "Manage",
            RibbonTab::AddIns => "Add-ins",
            RibbonTab::Modify => "Modify",
            RibbonTab::Contextual => "Modify",
        }
    }
}

/// Which tab is shown, and what to go back to when the contextual tab
/// disappears.
#[derive(Debug, Clone, Copy, Default)]
pub struct RibbonState {
    /// The selected tab.
    pub tab: RibbonTab,
    /// The tab selected before the contextual one appeared.
    before: RibbonTab,
    /// Whether the selection was non-empty last frame.
    had_selection: bool,
    /// Points by which the shown tab overflowed the window last frame
    /// (0 when its groups fit, collapsed or not).
    pub overflow: f32,
    /// Registry entries run so far (`registry::invoke`): a collapsed
    /// group's dropdown closes once one inside it has run.
    pub invoked: u64,
}

/// Select the contextual tab when the selection becomes non-empty, and go
/// back to the previous tab when it empties. Called once per frame.
pub fn update_contextual(app: &mut FerroApp) {
    // A placing tool stays after a commit and selects what it made; its
    // tab stays shown (Revit keeps *Modify | Place …*) until it ends.
    let k = app.interaction.tool().kind;
    let placing = k.has_methods() && !k.is_curve();
    let has = !app.interaction.selection().is_empty() && !placing;
    let st = &mut app.ribbon;
    if has && !st.had_selection {
        if st.tab != RibbonTab::Contextual {
            st.before = st.tab;
        }
        st.tab = RibbonTab::Contextual;
    }
    if !has && st.tab == RibbonTab::Contextual {
        st.tab = st.before;
    }
    st.had_selection = has;
}

/// *Modify | <Category>*: the selection's category, or "Multi-Select".
pub fn contextual_label(app: &FerroApp) -> String {
    let mut cats = app
        .interaction
        .selection()
        .iter()
        .filter_map(|id| app.doc().get(*id).map(|e| e.category));
    let first: Option<Category> = cats.next();
    match first {
        Some(c) if cats.all(|x| x == c) => format!("Modify | {}", super::category_label(c)),
        _ => "Modify | Multi-Select".into(),
    }
}

/// The Ribbon's panel frame (no vertical margin: the rows have fixed
/// heights that add up to [`HEIGHT`]).
pub fn frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::new()
        .fill(style.visuals.panel_fill)
        .inner_margin(Margin::ZERO)
}

/// A child `Ui` over the next `h` points of `ui`, clipped to them, so its
/// content can never make the Ribbon taller.
fn fixed_row(
    ui: &mut egui::Ui,
    h: f32,
    layout: Layout,
    add: impl FnOnce(&mut egui::Ui, egui::Rect),
) {
    let w = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child, rect);
}

// ------------------------------------------------------------ widgets

/// Side of a large button's icon, points (Revit 32 px).
const ICON_L: f32 = 32.0;
/// Side of a small button's icon, points (Revit 16 px).
const ICON_S: f32 = 16.0;
/// Width of an icon-only small button.
const ICON_W: f32 = 24.0;
/// Width of the arrow part of a small split button.
const ARROW_W: f32 = 14.0;
/// Width of a combo box of a group.
const COMBO_W: f32 = 104.0;
/// Space between the columns of a group and between groups.
const GAP: f32 = 2.0;
/// Width of the line between two groups, with its margins.
const GROUP_SEP: f32 = 9.0;
/// Font size of large button labels (Revit: the body size).
const LARGE_FONT: f32 = typography::BODY;
/// Font size of small button labels.
const SMALL_FONT: f32 = typography::BODY;
/// Font size of group captions.
const CAPTION_FONT: f32 = typography::CAPTION;

fn fg(ui: &egui::Ui, enabled: bool) -> Color32 {
    if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color().gamma_multiply(0.6)
    }
}

fn text_w(ui: &egui::Ui, s: &str, size: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(s.to_string(), FontId::proportional(size), Color32::WHITE)
        .size()
        .x
}

fn hover_bg(ui: &egui::Ui, resp: &egui::Response, selected: bool) -> (Color32, Stroke) {
    let v = ui.visuals();
    if selected {
        (
            theme::of(ui).accent.gamma_multiply(0.25),
            Stroke::new(1.0, theme::of(ui).accent.gamma_multiply(0.8)),
        )
    } else if resp.is_pointer_button_down_on() {
        (v.widgets.active.weak_bg_fill, v.widgets.active.bg_stroke)
    } else if resp.hovered() && resp.enabled() {
        (v.widgets.hovered.weak_bg_fill, v.widgets.hovered.bg_stroke)
    } else {
        (Color32::TRANSPARENT, Stroke::NONE)
    }
}

fn button_bg(ui: &egui::Ui, rect: egui::Rect, resp: &egui::Response, selected: bool) {
    let (fill, stroke) = hover_bg(ui, resp, selected);
    ui.painter().rect(
        rect,
        CornerRadius::same(3),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
}

/// Small down-pointing caret of dropdown buttons.
fn caret(painter: &egui::Painter, c: egui::Pos2, color: Color32) {
    painter.add(egui::Shape::convex_polygon(
        vec![
            c + Vec2::new(-3.0, -1.5),
            c + Vec2::new(3.0, -1.5),
            c + Vec2::new(0.0, 2.0),
        ],
        color,
        Stroke::NONE,
    ));
}

/// A large button's label on one or two lines: Revit wraps a long label at
/// the space nearest its middle.
fn label_lines(label: &str) -> (&str, Option<&str>) {
    if label.chars().count() <= 10 {
        return (label, None);
    }
    let mid = label.len() / 2;
    match label
        .match_indices(' ')
        .map(|(i, _)| i)
        .min_by_key(|i| i.abs_diff(mid))
    {
        Some(i) => (&label[..i], Some(&label[i + 1..])),
        None => (label, None),
    }
}

/// Width of a large button with `label`.
fn large_w(ui: &egui::Ui, label: &str, dropdown: bool) -> f32 {
    let (a, b) = label_lines(label);
    let second = b.map_or(0.0, |b| {
        text_w(ui, b, LARGE_FONT) + if dropdown { 10.0 } else { 0.0 }
    });
    (text_w(ui, a, LARGE_FONT).max(second) + 10.0).max(44.0)
}

/// Width of a small button with `label`.
fn small_w(ui: &egui::Ui, label: &str, dropdown: bool) -> f32 {
    24.0 + text_w(ui, label, SMALL_FONT) + if dropdown { 16.0 } else { 6.0 }
}

/// Paint a large button's icon, label lines and caret into `rect`.
fn paint_large(
    ui: &egui::Ui,
    rect: egui::Rect,
    icon: Icon,
    label: &str,
    c: Color32,
    dropdown: bool,
) {
    let icon_rect = egui::Rect::from_center_size(
        egui::pos2(rect.center().x, rect.top() + 4.0 + ICON_L / 2.0),
        Vec2::splat(ICON_L),
    );
    icons::paint(ui.painter(), icon_rect, icon, c);
    let font = FontId::proportional(LARGE_FONT);
    let (a, b) = label_lines(label);
    let x = rect.center().x;
    let y1 = rect.top() + 38.0;
    ui.painter()
        .text(egui::pos2(x, y1), Align2::CENTER_TOP, a, font.clone(), c);
    match b {
        Some(b) => {
            let dx = if dropdown { -5.0 } else { 0.0 };
            let r = ui.painter().text(
                egui::pos2(x + dx, y1 + 14.0),
                Align2::CENTER_TOP,
                b,
                font,
                c,
            );
            if dropdown {
                caret(ui.painter(), egui::pos2(r.right() + 6.0, r.center().y), c);
            }
        }
        None if dropdown => caret(ui.painter(), egui::pos2(x, rect.bottom() - 7.0), c),
        None => {}
    }
}

fn large_impl(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
    dropdown: bool,
) -> egui::Response {
    let w = large_w(ui, label, dropdown);
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BODY - 2.0), Sense::click());
        if ui.is_rect_visible(rect) {
            button_bg(ui, rect, &resp, selected);
            paint_large(ui, rect, icon, label, fg(ui, enabled), dropdown);
        }
        resp
    })
    .inner
}

/// Paint a small button's icon and label into `rect`.
fn paint_small(ui: &egui::Ui, rect: egui::Rect, icon: Icon, label: &str, c: Color32) {
    let icon_rect = egui::Rect::from_min_size(
        rect.min + Vec2::new(4.0, (SMALL_H - ICON_S) / 2.0),
        Vec2::splat(ICON_S),
    );
    icons::paint(ui.painter(), icon_rect, icon, c);
    ui.painter().text(
        egui::pos2(rect.left() + 23.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(SMALL_FONT),
        c,
    );
}

fn small_impl(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
    dropdown: bool,
) -> egui::Response {
    let w = small_w(ui, label, dropdown);
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, SMALL_H), Sense::click());
        if ui.is_rect_visible(rect) {
            button_bg(ui, rect, &resp, selected);
            let c = fg(ui, enabled);
            paint_small(ui, rect, icon, label, c);
            if dropdown {
                caret(
                    ui.painter(),
                    egui::pos2(rect.right() - 8.0, rect.center().y),
                    c,
                );
            }
        }
        resp
    })
    .inner
}

/// An icon-only small button (Revit rows of 16 px icons).
fn icon_impl(ui: &mut egui::Ui, icon: Icon, enabled: bool, selected: bool) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(ICON_W, SMALL_H), Sense::click());
        if ui.is_rect_visible(rect) {
            button_bg(ui, rect, &resp, selected);
            let r = egui::Rect::from_center_size(rect.center(), Vec2::splat(ICON_S));
            icons::paint(ui.painter(), r, icon, fg(ui, enabled));
        }
        resp
    })
    .inner
}

/// A split button: the main part runs the default, the arrow part opens
/// the list. Returns (main, arrow).
fn split_impl(
    ui: &mut egui::Ui,
    id: egui::Id,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
    large: bool,
) -> (egui::Response, egui::Response) {
    let size = if large {
        Vec2::new(large_w(ui, label, true), BODY - 2.0)
    } else {
        Vec2::new(small_w(ui, label, false) + ARROW_W, SMALL_H)
    };
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let (main_r, arrow_r) = if large {
        let y = rect.top() + 6.0 + ICON_L;
        (
            egui::Rect::from_min_max(rect.min, egui::pos2(rect.right(), y)),
            egui::Rect::from_min_max(egui::pos2(rect.left(), y), rect.max),
        )
    } else {
        let x = rect.right() - ARROW_W;
        (
            egui::Rect::from_min_max(rect.min, egui::pos2(x, rect.bottom())),
            egui::Rect::from_min_max(egui::pos2(x, rect.top()), rect.max),
        )
    };
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let main = ui.interact(main_r, id.with("main"), sense);
    let arrow = ui.interact(arrow_r, id.with("arrow"), Sense::click());
    if ui.is_rect_visible(rect) {
        let v = ui.visuals();
        if selected {
            ui.painter().rect(
                rect,
                CornerRadius::same(3),
                theme::of(ui).accent.gamma_multiply(0.25),
                Stroke::new(1.0, theme::of(ui).accent.gamma_multiply(0.8)),
                egui::StrokeKind::Inside,
            );
        } else if main.hovered() || arrow.hovered() {
            let part = if arrow.hovered() { arrow_r } else { main_r };
            let down = main.is_pointer_button_down_on() || arrow.is_pointer_button_down_on();
            let w = if down {
                &v.widgets.active
            } else {
                &v.widgets.hovered
            };
            if enabled || arrow.hovered() {
                ui.painter()
                    .rect_filled(part, CornerRadius::same(3), w.weak_bg_fill);
            }
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(3),
                w.bg_stroke,
                egui::StrokeKind::Inside,
            );
        }
        let c = fg(ui, enabled);
        if large {
            paint_large(ui, rect, icon, label, c, true);
        } else {
            paint_small(ui, main_r, icon, label, c);
            caret(ui.painter(), arrow_r.center(), fg(ui, true));
        }
    }
    (main, arrow)
}

/// A large Ribbon button: 32 pt icon over its label. Disabled buttons
/// still show `on_disabled_hover_text`.
pub fn large_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
) -> egui::Response {
    large_impl(ui, icon, label, enabled, selected, false)
}

/// A small Ribbon button (16 pt icon and label on one line), stacked
/// three high in a [`stack`].
pub fn small_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
) -> egui::Response {
    small_impl(ui, icon, label, enabled, selected, false)
}

/// A large button that opens a menu below it.
pub fn large_dropdown(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    close: PopupCloseBehavior,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let resp = large_impl(ui, icon, label, true, false, true).on_hover_text(tip);
    egui::Popup::menu(&resp).close_behavior(close).show(content);
    resp
}

/// A small button that opens a menu below it.
pub fn small_dropdown(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    tip: &str,
    close: PopupCloseBehavior,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let resp = small_impl(ui, icon, label, true, false, true).on_hover_text(tip);
    egui::Popup::menu(&resp).close_behavior(close).show(content);
    resp
}

/// Up to three rows stacked in one column of a group.
pub fn stack(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(Vec2::new(0.0, BODY), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
        add(ui)
    });
}

/// One row of a stack: left to right, [`SMALL_H`] high.
fn row(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(0.0, SMALL_H),
        Layout::left_to_right(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(1.0, 0.0);
            ui.set_min_height(SMALL_H);
            add(ui)
        },
    );
}

/// The dialog launcher of a group's title bar: a small ↘ arrow, painted.
fn launcher_button(ui: &mut egui::Ui, rect: egui::Rect) -> egui::Response {
    let resp = ui.interact(rect, ui.scope_id().with("launcher"), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(2),
            ui.visuals().widgets.hovered.weak_bg_fill,
        );
    }
    let c = ui.visuals().text_color();
    let r = rect.shrink(3.5);
    let s = Stroke::new(1.2, c);
    ui.painter()
        .line_segment([r.left_top(), r.right_bottom()], s);
    ui.painter()
        .line_segment([r.right_bottom(), r.right_top() + Vec2::new(0.0, 2.0)], s);
    ui.painter()
        .line_segment([r.right_bottom(), r.left_bottom() + Vec2::new(2.0, 0.0)], s);
    resp
}

/// A Ribbon group (Revit panel): its buttons, the title bar with the
/// caption (and the dialog launcher when `launcher`) beneath, and a
/// separator line after it. Returns whether the launcher was clicked.
pub fn group(
    ui: &mut egui::Ui,
    caption: &str,
    launcher: bool,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut launched = false;
    let r = ui.allocate_ui_with_layout(
        Vec2::new(0.0, BODY + CAPTION),
        Layout::top_down(Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let body = ui.allocate_ui_with_layout(
                Vec2::new(0.0, BODY),
                Layout::left_to_right(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(GAP, 1.0);
                    ui.set_min_height(BODY);
                    add(ui)
                },
            );
            let extra = if launcher { CAPTION } else { 0.0 };
            let w = body
                .response
                .rect
                .width()
                .max(text_w(ui, caption, CAPTION_FONT) + 8.0 + 2.0 * extra)
                .max(30.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, CAPTION), Sense::hover());
            ui.painter().rect_filled(
                rect.shrink2(Vec2::new(0.0, 1.0)),
                CornerRadius::same(spacing::RADIUS),
                theme::of(ui).surface,
            );
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                caption,
                FontId::proportional(CAPTION_FONT),
                ui.visuals().weak_text_color(),
            );
            if launcher {
                let lr = egui::Rect::from_min_size(
                    egui::pos2(rect.right() - CAPTION, rect.top()),
                    Vec2::splat(CAPTION),
                );
                launched = launcher_button(ui, lr).on_hover_text("Settings").clicked();
            }
        },
    );
    let h = r.response.rect.height();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(GROUP_SEP, h), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(4.0),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    launched
}

// ------------------------------------------------------------ registry entries

/// How an entry is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    Large,
    Small,
    /// Icon only; the label goes in the tooltip.
    Icon,
    /// A row of a dropdown list: small, with the palette name.
    Item,
}

/// The tooltip of entry `e` now, with the disabled reason when there is one.
fn tip_with_reason(app: &FerroApp, e: &RegistryEntry, label: &str, icon_only: bool) -> String {
    let tip = e.tooltip(app);
    let tip = if icon_only && !tip.starts_with(label) {
        format!("{label}: {tip}")
    } else {
        tip
    };
    match e.state(app).enabled {
        Ok(()) => tip,
        Err(why) => format!("{tip} — {why}"),
    }
}

/// Draw registry entry `id` (or its own widget) and run it on click.
fn entry(app: &mut FerroApp, ui: &mut egui::Ui, id: &str, look: Look) {
    let Some(e) = registry::get(id) else {
        return;
    };
    match e.run {
        Run::Widget(draw) => {
            let r = ui.scope(|ui| draw(app, ui, e)).response.rect;
            super::drawn::note_in(ui, "ribbon", e.id, e.label, r);
            return;
        }
        Run::Menu => return,
        _ => {}
    }
    let st = e.state(app);
    let label = match look {
        Look::Item => e.search_label(),
        _ => e.label_now(app),
    };
    let tip = tip_with_reason(app, e, label, look == Look::Icon);
    let on = st.enabled.is_ok();
    let resp = match look {
        Look::Large => large_button(ui, e.icon, label, on, st.on),
        Look::Small | Look::Item => small_button(ui, e.icon, label, on, st.on),
        Look::Icon => icon_impl(ui, e.icon, on, st.on),
    };
    super::drawn::note_in(ui, "ribbon", e.id, label, resp.rect);
    if resp
        .on_hover_text(&tip)
        .on_disabled_hover_text(&tip)
        .clicked()
    {
        registry::invoke(app, e);
    }
}

/// A dropdown headed by entry `head` listing `items`.
fn menu_slot(app: &mut FerroApp, ui: &mut egui::Ui, head: &str, items: &[&str], large: bool) {
    let Some(h) = registry::get(head) else {
        return;
    };
    let tip = h.tooltip(app);
    let list = |ui: &mut egui::Ui| {
        for id in items {
            entry(app, ui, id, Look::Item);
        }
    };
    let close = PopupCloseBehavior::CloseOnClick;
    let resp = if large {
        large_dropdown(ui, h.icon, h.label, &tip, close, list)
    } else {
        small_dropdown(ui, h.icon, h.label, &tip, close, list)
    };
    super::drawn::note(ui, h.id, h.label, resp.rect);
}

/// A split button headed by entry `head`: the main part runs `items[0]`,
/// the arrow lists `items`.
fn split_slot(app: &mut FerroApp, ui: &mut egui::Ui, head: &str, items: &[&str], large: bool) {
    let (Some(h), Some(d)) = (
        registry::get(head),
        items.first().and_then(|id| registry::get(id)),
    ) else {
        return;
    };
    let st = d.state(app);
    let ok = st.enabled.is_ok();
    let id = ui.scope_id().with(("ribbon_split", head));
    let (main, arrow) = split_impl(ui, id, h.icon, h.label, ok, st.on, large);
    super::drawn::note(ui, h.id, h.label, main.rect);
    super::drawn::note(ui, &super::drawn::arrow_key(h.id), "", arrow.rect);
    let tip = tip_with_reason(app, d, d.search_label(), false);
    if main.on_hover_text(tip).clicked() && ok {
        registry::invoke(app, d);
    }
    let arrow = arrow.on_hover_text(h.tooltip(app));
    egui::Popup::menu(&arrow)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            for id in items {
                entry(app, ui, id, Look::Item);
            }
        });
}

/// A combo box captioned by entry `head`: shows the item that is on and
/// runs the one picked.
fn combo_slot(app: &mut FerroApp, ui: &mut egui::Ui, head: &str, items: &[&str]) {
    let Some(h) = registry::get(head) else {
        return;
    };
    let entries: Vec<&RegistryEntry> = items.iter().filter_map(|id| registry::get(id)).collect();
    let current = entries.iter().find(|e| e.state(app).on).map(|e| e.label);
    ui.add_space(4.0);
    ui.label(RichText::new(h.label).size(SMALL_FONT));
    ui.add_space(3.0);
    let mut pick = None;
    let combo = egui::ComboBox::from_id_salt(("ribbon_combo", head))
        .selected_text(current.unwrap_or(h.label))
        .width(COMBO_W)
        .truncate()
        .show_ui(ui, |ui| {
            for e in &entries {
                let r = ui.selectable_label(e.state(app).on, e.search_label());
                super::drawn::note_in(ui, "ribbon", e.id, e.search_label(), r.rect);
                if r.clicked() {
                    pick = Some(*e);
                }
            }
        })
        .response;
    super::drawn::note(ui, h.id, h.label, combo.rect);
    combo.on_hover_text(h.tooltip(app));
    if let Some(e) = pick {
        registry::invoke(app, e);
    }
}

/// A check box of a toggle entry.
fn check_slot(app: &mut FerroApp, ui: &mut egui::Ui, id: &str) {
    let Some(e) = registry::get(id) else {
        return;
    };
    let st = e.state(app);
    let mut on = st.on;
    let tip = tip_with_reason(app, e, e.label, false);
    ui.add_space(4.0);
    let r = ui
        .add_enabled(
            st.enabled.is_ok(),
            egui::Checkbox::new(&mut on, RichText::new(e.label).size(SMALL_FONT)),
        )
        .on_hover_text(&tip)
        .on_disabled_hover_text(&tip);
    super::drawn::note_in(ui, "ribbon", e.id, e.label, r.rect);
    if r.clicked() {
        registry::invoke(app, e);
    }
}

/// One row of a [`Slot::Rows`] column.
fn small_slot(app: &mut FerroApp, ui: &mut egui::Ui, s: &Small) {
    match *s {
        Small::Button(id) => entry(app, ui, id, Look::Small),
        Small::Split(head, ids) => split_slot(app, ui, head, ids, false),
        Small::Menu(head, ids) => menu_slot(app, ui, head, ids, false),
        Small::Combo(head, ids) => combo_slot(app, ui, head, ids),
        Small::Check(id) => check_slot(app, ui, id),
    }
}

/// One column of a group.
fn slot_ui(app: &mut FerroApp, ui: &mut egui::Ui, slot: &Slot) {
    match *slot {
        Slot::Large(id) => entry(app, ui, id, Look::Large),
        Slot::Stack(ids) => stack(ui, |ui| {
            for id in ids {
                entry(app, ui, id, Look::Small);
            }
        }),
        Slot::Menu(head, items) => menu_slot(app, ui, head, items, true),
        Slot::Split(head, items) => split_slot(app, ui, head, items, true),
        Slot::Rows(rows) => stack(ui, |ui| {
            for s in rows {
                row(ui, |ui| small_slot(app, ui, s));
            }
        }),
        Slot::Icons(rows) => stack(ui, |ui| {
            for ids in rows {
                row(ui, |ui| {
                    for id in *ids {
                        entry(app, ui, id, Look::Icon);
                    }
                });
            }
        }),
        Slot::Separator => {
            let (rect, _) = ui.allocate_exact_size(Vec2::new(5.0, BODY), Sense::hover());
            ui.painter().vline(
                rect.center().x,
                rect.y_range().shrink(8.0),
                ui.visuals().widgets.noninteractive.bg_stroke,
            );
        }
    }
}

/// Draw one registry group; returns the width it took (separator and gap
/// included).
fn draw_group(app: &mut FerroApp, ui: &mut egui::Ui, g: &RibbonGroup) -> f32 {
    let x0 = ui.cursor().left();
    let launched = group(ui, g.caption, g.launcher.is_some(), |ui| {
        for slot in g.slots {
            slot_ui(app, ui, slot);
        }
    });
    if launched {
        if let Some(e) = g.launcher.and_then(registry::get) {
            registry::invoke(app, e);
        }
    }
    ui.cursor().left() - x0
}

// ------------------------------------------------------------ collapsing

/// Estimated width of a slot before it has been drawn once.
fn slot_w(ui: &egui::Ui, slot: &Slot) -> f32 {
    let label = |id: &str| registry::get(id).map_or("", |e| e.label);
    let small = |s: &Small| match *s {
        Small::Button(id) => small_w(ui, label(id), false),
        Small::Split(h, _) => small_w(ui, label(h), false) + ARROW_W,
        Small::Menu(h, _) => small_w(ui, label(h), true),
        Small::Combo(h, _) => text_w(ui, label(h), SMALL_FONT) + COMBO_W + 20.0,
        Small::Check(id) => text_w(ui, label(id), SMALL_FONT) + 28.0,
    };
    match *slot {
        Slot::Large(id) => large_w(ui, label(id), false),
        Slot::Menu(h, _) | Slot::Split(h, _) => large_w(ui, label(h), true),
        Slot::Stack(ids) => ids
            .iter()
            .map(|id| small_w(ui, label(id), false))
            .fold(0.0, f32::max),
        Slot::Rows(rows) => rows.iter().map(small).fold(0.0, f32::max),
        Slot::Icons(rows) => rows
            .iter()
            .map(|r| r.len() as f32 * (ICON_W + 1.0))
            .fold(0.0, f32::max),
        Slot::Separator => 5.0,
    }
}

/// Estimated width of a group before it has been drawn once.
fn group_estimate(ui: &egui::Ui, g: &RibbonGroup) -> f32 {
    let body: f32 = g.slots.iter().map(|s| slot_w(ui, s) + GAP).sum::<f32>() - GAP;
    let launcher = if g.launcher.is_some() {
        2.0 * CAPTION
    } else {
        0.0
    };
    body.max(text_w(ui, g.caption, CAPTION_FONT) + 8.0 + launcher)
        .max(30.0)
        + GROUP_SEP
        + GAP
}

/// Width of a group collapsed into one large dropdown.
fn collapsed_w(ui: &egui::Ui, g: &RibbonGroup) -> f32 {
    large_w(ui, g.caption, true) + GROUP_SEP + GAP
}

/// Which groups to collapse so that the tab fits `avail` points: the last
/// groups first, as Revit does, only as many as needed. `full[i]` and
/// `folded[i]` are group `i`'s widths expanded and collapsed.
pub fn collapse_plan(full: &[f32], folded: &[f32], avail: f32) -> Vec<bool> {
    let mut out = vec![false; full.len()];
    let mut total: f32 = full.iter().sum();
    for i in (0..full.len()).rev() {
        if total <= avail {
            break;
        }
        total -= full[i] - folded[i].min(full[i]);
        out[i] = true;
    }
    out
}

/// A collapsed group: one large button with the caption that opens the
/// whole group below it (Revit panels on a narrow window).
fn collapsed_group(app: &mut FerroApp, ui: &mut egui::Ui, g: &RibbonGroup) -> f32 {
    let x0 = ui.cursor().left();
    let icon = g
        .slots
        .iter()
        .find_map(|s| s.first())
        .and_then(registry::get)
        .map_or(registry::BLANK.icon, |e| e.icon);
    let w = large_w(ui, g.caption, true);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BODY + CAPTION), Sense::click());
    if ui.is_rect_visible(rect) {
        button_bg(ui, rect, &resp, false);
        let enabled = ui.is_enabled();
        paint_large(ui, rect, icon, g.caption, fg(ui, enabled), true);
    }
    super::drawn::note(
        ui,
        &super::drawn::group_key(g.caption),
        g.caption,
        resp.rect,
    );
    let resp = resp.on_hover_text(format!(
        "{}: the window is too narrow to show this panel",
        g.caption
    ));
    // Open state of its own, not egui's one open popup: a dropdown inside
    // the group (Curves > More) must open without closing the group.
    let open_id = resp.id.with("group_open");
    let mut open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(false) ^ resp.clicked();
    let before = app.ribbon.invoked;
    egui::Popup::menu(&resp)
        .open_bool(&mut open)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(GAP, 0.0);
                draw_group(app, ui, g);
            });
        });
    // Revit closes the slide-out once a command in it runs.
    let open = open && app.ribbon.invoked == before;
    ui.data_mut(|d| d.insert_temp(open_id, open));
    let (sep, _) = ui.allocate_exact_size(Vec2::new(GROUP_SEP, BODY + CAPTION), Sense::hover());
    ui.painter().vline(
        sep.center().x,
        sep.y_range().shrink(4.0),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    ui.cursor().left() - x0
}

/// The groups of the shown tab, collapsed from the right when they do not
/// fit `avail` points. Returns the width drawn.
fn tab_body(app: &mut FerroApp, ui: &mut egui::Ui, avail: f32) -> f32 {
    let tab = app.ribbon.tab;
    let shown: Vec<(usize, &RibbonGroup)> = registry::groups_of(tab)
        .iter()
        .enumerate()
        .filter(|(_, g)| (g.when)(app))
        .collect();
    let key = |i: usize| egui::Id::unique(("ribbon_group_width", tab, i));
    let full: Vec<f32> = shown
        .iter()
        .map(|(i, g)| {
            ui.ctx()
                .data(|d| d.get_temp::<f32>(key(*i)))
                .unwrap_or_else(|| group_estimate(ui, g))
        })
        .collect();
    let folded: Vec<f32> = shown.iter().map(|(_, g)| collapsed_w(ui, g)).collect();
    let plan = collapse_plan(&full, &folded, avail);
    let mut used = 0.0;
    for ((i, g), fold) in shown.into_iter().zip(plan) {
        if fold {
            used += collapsed_group(app, ui, g);
        } else {
            let w = draw_group(app, ui, g);
            ui.ctx().data_mut(|d| d.insert_temp(key(i), w));
            used += w;
        }
    }
    used
}

// ------------------------------------------------------------ the ribbon

/// Draw the Ribbon (top panel, [`HEIGHT`] points high).
pub fn ribbon(app: &mut FerroApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    fixed_row(
        ui,
        QUICK_ROW,
        Layout::left_to_right(Align::Center),
        |ui, rect| quick_row(app, ui, rect),
    );
    let mut open_tab = None;
    fixed_row(ui, TAB_ROW, Layout::left_to_right(Align::Max), |ui, _| {
        open_tab = tab_row(app, ui)
    });
    // The line under the tabs opens under the shown one, which merges
    // into the panel (Revit, Office).
    fixed_row(ui, 1.0, Layout::left_to_right(Align::Min), |ui, rect| {
        let t = theme::of(ui);
        ui.painter().rect_filled(rect, CornerRadius::ZERO, t.line);
        if let Some(tab) = open_tab {
            let gap = egui::Rect::from_x_y_ranges(tab.x_range().shrink(1.0), rect.y_range());
            ui.painter().rect_filled(gap, CornerRadius::ZERO, t.bg);
        }
    });
    fixed_row(ui, PANEL, Layout::top_down(Align::Min), |ui, rect| {
        let t = theme::of(ui);
        ui.painter().rect_filled(rect, CornerRadius::ZERO, t.bg);
        ui.painter().hline(
            rect.x_range(),
            rect.bottom() - 0.5,
            Stroke::new(1.0, t.line),
        );
        // Groups collapse to fit (Revit); the scroll area is only the last
        // resort of a window narrower than every group collapsed.
        egui::ScrollArea::horizontal()
            .id_salt(("ribbon_body", app.ribbon.tab))
            .max_height(PANEL)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                ui.add_space(2.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing = Vec2::new(GAP, 0.0);
                    // Revit: every tab starts with Modify, which ends the
                    // running command; the rest is dimmed while one runs.
                    let mut select = draw_group(app, ui, &registry::SELECT_GROUP);
                    // Then *Mode* (Finish) while something is in progress.
                    if (registry::MODE_GROUP.when)(app) {
                        select += GAP + draw_group(app, ui, &registry::MODE_GROUP);
                    }
                    let avail = rect.width() - 6.0 - 4.0 - select;
                    let dim = super::options_bar::dim_now(app);
                    app.dimmed.ribbon = dim;
                    let used = ui.add_enabled_ui(!dim, |ui| tab_body(app, ui, avail)).inner;
                    app.ribbon.overflow = (used - avail).max(0.0);
                });
            });
    });
}

/// Logo, File button, Quick Access Toolbar; the project and view name
/// centred; the workspace on the right.
fn quick_row(app: &mut FerroApp, ui: &mut egui::Ui, rect: egui::Rect) {
    ui.spacing_mut().item_spacing = Vec2::new(3.0, 0.0);
    ui.add_space(6.0);
    if crate::logo::paint_logo(ui, 20.0)
        .on_hover_text("Ferro — Home")
        .clicked()
    {
        app.show_start = true;
    }
    ui.add_space(3.0);
    file_button(app, ui);
    ui.add_space(4.0);
    quick_access(app, ui);
    let left_end = ui.min_rect().right();
    let name = app
        .path
        .as_ref()
        .and_then(|p| p.file_name())
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| app.doc().project().name.clone());
    let dirty = if app.dirty() && app.store.is_none() {
        " •"
    } else {
        ""
    };
    let title = format!("{name}{dirty} — {}", app.active_view_label());
    let font = typography::body();
    let galley = ui
        .painter()
        .layout_no_wrap(title.clone(), font.clone(), Color32::WHITE);
    let mut right_start = rect.right();
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(6.0);
        egui::ComboBox::from_id_salt("workspace")
            .selected_text(app.workspace.label())
            .width(130.0)
            .show_ui(ui, |ui| {
                for w in Workspace::ALL {
                    ui.selectable_value(&mut app.workspace, w, w.label());
                }
            })
            .response
            .on_hover_text("Workspace");
        right_start = ui.min_rect().left();
    });
    let half = galley.size().x / 2.0 + 12.0;
    let centre = rect
        .center()
        .x
        .clamp(left_end + half, (right_start - half).max(left_end + half));
    if centre + half <= right_start {
        ui.painter().text(
            egui::pos2(centre, rect.center().y),
            Align2::CENTER_CENTER,
            title,
            font,
            ui.visuals().text_color(),
        );
    }
}

/// The ribbon tabs, and the contextual tab while something is selected.
/// Returns the rect of the shown tab.
fn tab_row(app: &mut FerroApp, ui: &mut egui::Ui) -> Option<egui::Rect> {
    ui.spacing_mut().item_spacing = Vec2::new(1.0, 0.0);
    ui.add_space(6.0);
    let mut open = None;
    for t in RibbonTab::FIXED {
        let on = app.ribbon.tab == t;
        let resp = tab_button(ui, t.label(), on, None);
        super::drawn::note(ui, &super::drawn::tab_key(t.label()), t.label(), resp.rect);
        if on {
            open = Some(resp.rect);
        }
        if resp.clicked() {
            app.ribbon.tab = t;
        }
    }
    if !app.interaction.selection().is_empty() {
        let label = contextual_label(app);
        let on = app.ribbon.tab == RibbonTab::Contextual;
        let resp = tab_button(ui, &label, on, Some(theme::of(ui).accent));
        super::drawn::note(ui, &super::drawn::tab_key("contextual"), &label, resp.rect);
        if on {
            open = Some(resp.rect);
        }
        if resp.clicked() {
            app.ribbon.tab = RibbonTab::Contextual;
        }
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.add_space(8.0);
        for id in registry::TAB_ROW.iter().rev() {
            let Some(e) = registry::get(id) else {
                continue;
            };
            let open = app.dock.is_open(DockPanel::AiConsole);
            let tip = e.tooltip(app);
            let resp = tab_row_button(ui, e, open);
            super::drawn::note(ui, e.id, e.label, resp.rect);
            if resp.on_hover_text(tip).clicked() {
                registry::invoke(app, e);
            }
        }
    });
    open
}

/// A button of the tab row's right end (the AI entry): its icon and label.
fn tab_row_button(ui: &mut egui::Ui, e: &RegistryEntry, open: bool) -> egui::Response {
    let font = typography::body();
    let size = Vec2::new(52.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let t = theme::of(ui);
    let fill = if open || resp.hovered() {
        t.primary_tint
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(spacing::RADIUS),
        fill,
        egui::Stroke::new(1.0, t.line),
        egui::StrokeKind::Inside,
    );
    let icon = egui::Rect::from_center_size(
        egui::pos2(rect.left() + 13.0, rect.center().y),
        Vec2::splat(15.0),
    );
    icons::paint(ui.painter(), icon, e.icon, t.primary_deep);
    ui.painter().text(
        egui::pos2(rect.left() + 24.0, rect.center().y),
        Align2::LEFT_CENTER,
        e.label,
        font,
        ui.visuals().strong_text_color(),
    );
    resp
}

/// A Ribbon tab header. The shown tab is a field-coloured tab with an
/// outline that merges into the panel below, its label semibold; a
/// contextual tab (`tint`) keeps a tinted fill and a tinted top line.
fn tab_button(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    tint: Option<Color32>,
) -> egui::Response {
    let font = if selected {
        typography::strong()
    } else {
        typography::body()
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let size = Vec2::new(galley.size().x + 22.0, TAB_ROW - 3.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let v = ui.visuals();
    let t = theme::of(ui);
    let top = CornerRadius {
        nw: spacing::RADIUS,
        ne: spacing::RADIUS,
        sw: 0,
        se: 0,
    };
    if selected {
        // One point taller so it covers the line under the tab row.
        let r = rect.with_max_y(rect.bottom() + 1.0);
        ui.painter().rect(
            r,
            top,
            t.bg,
            Stroke::new(1.0, t.line),
            egui::StrokeKind::Inside,
        );
        if let Some(c) = tint {
            ui.painter().rect_filled(
                egui::Rect::from_min_max(r.min, egui::pos2(r.right(), r.top() + 2.0)),
                top,
                c,
            );
        }
    } else if let Some(c) = tint {
        ui.painter().rect_filled(rect, top, c.gamma_multiply(0.18));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, top, v.widgets.hovered.weak_bg_fill);
    }
    let c = if selected {
        v.strong_text_color()
    } else {
        v.text_color()
    };
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, label, font, c);
    resp
}

/// A thin vertical divider between Quick Access groups.
fn qat_divider(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(7.0, 18.0), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range(),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

/// The Quick Access Toolbar (Revit), from [`registry::QUICK_ACCESS`].
/// While a command runs only Undo stays live.
fn quick_access(app: &mut FerroApp, ui: &mut egui::Ui) {
    let live = !super::options_bar::dim_now(app);
    app.dimmed.quick_access = !live;
    for item in registry::QUICK_ACCESS {
        let Some(e) = item.and_then(registry::get) else {
            qat_divider(ui);
            continue;
        };
        if let Run::Widget(draw) = e.run {
            let r = ui.scope(|ui| draw(app, ui, e)).response.rect;
            super::drawn::note_in(ui, "quick_access", e.id, e.label, r);
            continue;
        }
        let st = e.state(app);
        let on = st.enabled.is_ok() && (live || e.id == "undo");
        let resp = tool_strip::icon_button(ui, e.icon, st.on, on, 22.0);
        super::drawn::note_in(ui, "quick_access", e.id, e.label, resp.rect);
        if resp.on_hover_text(e.tooltip(app)).clicked() && on {
            registry::invoke(app, e);
        }
    }
}

/// The File (application) button and its menu, from
/// [`registry::FILE_MENU`].
fn file_button(app: &mut FerroApp, ui: &mut egui::Ui) {
    let t = theme::of(ui);
    let b = egui::Button::new(RichText::new("File").font(typography::strong()).color(t.bg))
        .fill(t.primary)
        .stroke(Stroke::NONE)
        .corner_radius(CornerRadius::same(spacing::RADIUS))
        .min_size(Vec2::new(56.0, spacing::ROW));
    let (resp, _) = egui::containers::menu::MenuButton::from_button(b).ui(ui, |ui| {
        ui.set_min_width(220.0);
        for item in registry::FILE_MENU {
            match *item {
                MenuItem::Separator => {
                    ui.separator();
                }
                MenuItem::Entry(id) => menu_entry(app, ui, id),
                MenuItem::Sub(head, items) => {
                    let label = registry::get(head).map_or(head, |e| e.label);
                    ui.menu_button(label, |ui| {
                        for id in items {
                            menu_entry(app, ui, id);
                        }
                    });
                }
            }
        }
    });
    super::drawn::note(ui, "file", "File", resp.rect);
}

/// One File menu row: the entry's label and fixed shortcut.
fn menu_entry(app: &mut FerroApp, ui: &mut egui::Ui, id: &str) {
    let Some(e) = registry::get(id) else {
        return;
    };
    if let Run::Widget(draw) = e.run {
        return draw(app, ui, e);
    }
    let st = e.state(app);
    let b = egui::Button::new(e.label_now(app)).shortcut_text(e.shortcut_now());
    let r = ui
        .add_enabled(st.enabled.is_ok(), b)
        .on_disabled_hover_text(st.enabled.err().unwrap_or_default());
    super::drawn::note_in(ui, "file_menu", e.id, e.label, r.rect);
    if r.clicked() {
        ui.close();
        registry::invoke(app, e);
    }
}

// ------------------------------------------------------------ widgets of entries

/// *Level*: name, elevation and Create (a `create_level` command).
pub fn level_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    let u = app.doc().project().settings.units.clone();
    large_dropdown(
        ui,
        e.icon,
        e.label,
        e.tip,
        PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(220.0);
            egui::Grid::new("ribbon_level")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("Name");
                    ui.add(
                        egui::TextEdit::singleline(&mut app.new_level_name).desired_width(120.0),
                    );
                    ui.end_row();
                    ui.label("Elevation");
                    crate::units::length_drag(ui, &u, &mut app.new_level_elev);
                    ui.end_row();
                });
            ui.horizontal(|ui| {
                if ui.button("Create level").clicked() {
                    let cmd = CreateLevel {
                        name: app.new_level_name.clone(),
                        elevation: Length::from_mm(app.new_level_elev),
                        is_building_storey: true,
                    };
                    if app.run(cmd.into()) {
                        app.suggest_level_name();
                        app.interaction.selection_mut().clear();
                    }
                    ui.close();
                }
                if ui.button("Project Browser").clicked() {
                    dock::open_panel(app, DockPanel::ProjectBrowser);
                    ui.close();
                }
            });
        },
    );
}

/// *Wall joins*: allow or disallow joins at each end of the selected wall.
pub fn wall_joins_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    small_dropdown(
        ui,
        e.icon,
        e.label,
        e.tip,
        PopupCloseBehavior::CloseOnClick,
        |ui| app.join_menu(ui),
    );
}

/// *Panels*: a checkbox per dock panel.
pub fn panels_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    large_dropdown(
        ui,
        e.icon,
        e.label,
        e.tip,
        PopupCloseBehavior::CloseOnClickOutside,
        |ui| panels_menu(app, ui),
    );
}

/// *Plugins*: the plugin commands menu with New / Install / Reload / Manage.
pub fn plugins_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    large_dropdown(
        ui,
        e.icon,
        e.label,
        e.tip,
        PopupCloseBehavior::CloseOnClick,
        |ui| app.plugins_menu_body(ui),
    );
}

/// *Switch Windows*: the open views; picking one shows it (Revit Switch
/// Windows, over Ferro's View tabs).
pub fn switch_windows_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    let tabs = app.view_tabs();
    let active = app.active_view();
    let mut pick = None;
    large_dropdown(
        ui,
        e.icon,
        e.label,
        e.tip,
        PopupCloseBehavior::CloseOnClick,
        |ui| {
            if tabs.is_empty() {
                ui.label(RichText::new("Only the default 3D view is open").weak());
            }
            for t in &tabs {
                let label = format!("{} — {}", t.kind, t.label);
                if ui.selectable_label(active == Some(t.view), label).clicked() {
                    pick = Some(t.view);
                }
            }
        },
    );
    if let Some(v) = pick {
        app.activate_view(v);
    }
}

/// The loaded plugins' panel commands as buttons.
pub fn plugin_commands_widget(app: &mut FerroApp, ui: &mut egui::Ui, _: &RegistryEntry) {
    app.plugins_toolbar(ui);
}

/// *Recent*: the recently opened projects (File menu).
pub fn recent_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    let head = ui.menu_button(e.label, |ui| {
        let recent: Vec<std::path::PathBuf> = app
            .settings
            .recent_projects
            .iter()
            .map(|r| r.path.clone())
            .collect();
        if recent.is_empty() {
            ui.label(RichText::new("No recent projects").weak());
        }
        for p in recent {
            let name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| p.display().to_string());
            let r = ui
                .add_enabled(p.exists(), egui::Button::new(&name))
                .on_hover_text(p.display().to_string())
                .on_disabled_hover_text(format!("Not found: {}", p.display()));
            super::drawn::note(ui, &format!("recent:{name}"), &name, r.rect);
            if r.clicked() {
                ui.close();
                if app.confirm_discard() {
                    app.open_path(p);
                }
            }
        }
    });
    super::drawn::note_in(ui, "file_menu", e.id, e.label, head.response.rect);
}

/// *Quit*: close the window (File menu).
/// *File › Sign in… / Account: name… / Sign out* (the account menu).
pub fn account_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    let top = ui.cursor().min;
    app.account_menu(ui);
    let rect = egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), ui.cursor().min.y));
    super::drawn::note_in(ui, "file_menu", e.id, e.label, rect);
}

pub fn quit_widget(_: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    if ui.button(e.label).clicked() {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
    }
}

/// *View → Panels*: a checkbox per dock panel (the viewport stays).
pub fn panels_menu(app: &mut FerroApp, ui: &mut egui::Ui) {
    for p in DockPanel::ALL {
        let mut open = app.dock.is_open(p);
        let r = ui.add_enabled(
            p != DockPanel::Viewport,
            egui::Checkbox::new(&mut open, p.title()),
        );
        if r.changed() {
            dock::toggle_panel(app, p);
        }
    }
    ui.separator();
    if ui.button("Reset layout").clicked() {
        dock::reset_layout(app);
        ui.close();
    }
}
