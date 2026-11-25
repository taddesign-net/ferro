//! The Ribbon (glossary, ADR 0010 §3), top to bottom as Revit: a slim row
//! with the logo, the File (application) button, the Quick Access Toolbar
//! and the project name centred; the tab row; and the ribbon panel of
//! grouped buttons with their caption beneath. While the selection is
//! non-empty a contextual *Modify | <Category>* tab is added and selected.
//!
//! The Ribbon has a fixed height ([`HEIGHT`]): a tab whose groups do not
//! fit scrolls horizontally (mouse wheel or drag of the scroll bar) and
//! never grows, so the viewport below never moves.
//!
//! Tabs, groups, the Quick Access Toolbar and the File menu are drawn from
//! the command registry (ADR 0022, `ui::registry`); this file only draws.

use super::dock::{self, DockPanel};
use super::icons::{self, Icon};
use super::registry::{self, MenuItem, RegistryEntry, Run, Slot};
use super::tool_strip;
use crate::app::{FerroApp, Workspace};
use crate::theme;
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
const CAPTION: f32 = 16.0;
/// Height of a small (stacked) button.
const SMALL_H: f32 = 23.0;
/// Height of the Quick Access row, points.
pub const QUICK_ROW: f32 = 28.0;
/// Height of the tab row, points.
pub const TAB_ROW: f32 = 24.0;
/// Height of the ribbon panel (groups and captions), points.
pub const PANEL: f32 = BODY + CAPTION + 4.0;
/// The whole Ribbon's fixed height, points.
pub const HEIGHT: f32 = QUICK_ROW + TAB_ROW + 1.0 + PANEL;

/// A tab of the Ribbon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum RibbonTab {
    #[default]
    Architecture,
    Structure,
    Systems,
    Annotate,
    Massing,
    Modify,
    Collaborate,
    View,
    Manage,
    Plugins,
    /// *Modify | <Category>*, present while something is selected.
    Contextual,
}

impl RibbonTab {
    /// The fixed tabs, in order.
    pub const FIXED: [RibbonTab; 10] = [
        RibbonTab::Architecture,
        RibbonTab::Structure,
        RibbonTab::Systems,
        RibbonTab::Annotate,
        RibbonTab::Massing,
        RibbonTab::Modify,
        RibbonTab::Collaborate,
        RibbonTab::View,
        RibbonTab::Manage,
        RibbonTab::Plugins,
    ];

    /// Tab label.
    pub fn label(self) -> &'static str {
        match self {
            RibbonTab::Architecture => "Architecture",
            RibbonTab::Structure => "Structure",
            RibbonTab::Systems => "Systems",
            RibbonTab::Annotate => "Annotate",
            RibbonTab::Collaborate => "Collaborate",
            RibbonTab::Massing => "Massing",
            RibbonTab::Modify => "Modify",
            RibbonTab::View => "View",
            RibbonTab::Manage => "Manage",
            RibbonTab::Plugins => "Plugins",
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
}

/// Select the contextual tab when the selection becomes non-empty, and go
/// back to the previous tab when it empties. Called once per frame.
pub fn update_contextual(app: &mut FerroApp) {
    let has = !app.selection.is_empty();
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
        .selection
        .iter()
        .filter_map(|id| app.doc().get(*id).map(|e| e.category));
    let first: Option<Category> = cats.next();
    match first {
        Some(c) if cats.all(|x| x == c) => format!("Modify | {c}"),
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

fn fg(ui: &egui::Ui, enabled: bool) -> Color32 {
    if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color().gamma_multiply(0.6)
    }
}

fn button_bg(ui: &egui::Ui, resp: &egui::Response, selected: bool) -> (Color32, Stroke) {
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

fn large_impl(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
    dropdown: bool,
) -> egui::Response {
    let font = FontId::proportional(11.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let w = (galley.size().x + 10.0).max(44.0);
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BODY - 2.0), Sense::click());
        if ui.is_rect_visible(rect) {
            let (fill, stroke) = button_bg(ui, &resp, selected);
            ui.painter().rect(
                rect,
                CornerRadius::same(3),
                fill,
                stroke,
                egui::StrokeKind::Inside,
            );
            let c = fg(ui, enabled);
            let icon_rect = egui::Rect::from_center_size(
                egui::pos2(rect.center().x, rect.top() + 21.0),
                Vec2::splat(28.0),
            );
            icons::paint(ui.painter(), icon_rect, icon, c);
            ui.painter().text(
                egui::pos2(rect.center().x, rect.top() + 44.0),
                Align2::CENTER_TOP,
                label,
                font,
                c,
            );
            if dropdown {
                caret(
                    ui.painter(),
                    egui::pos2(rect.center().x, rect.bottom() - 8.0),
                    c,
                );
            }
        }
        resp
    })
    .inner
}

fn small_impl(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    selected: bool,
    dropdown: bool,
) -> egui::Response {
    let font = FontId::proportional(12.5);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let w = 24.0 + galley.size().x + if dropdown { 16.0 } else { 6.0 };
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, SMALL_H), Sense::click());
        if ui.is_rect_visible(rect) {
            let (fill, stroke) = button_bg(ui, &resp, selected);
            ui.painter().rect(
                rect,
                CornerRadius::same(3),
                fill,
                stroke,
                egui::StrokeKind::Inside,
            );
            let c = fg(ui, enabled);
            let icon_rect = egui::Rect::from_min_size(
                rect.min + Vec2::new(3.0, 3.0),
                Vec2::splat(SMALL_H - 6.0),
            );
            icons::paint(ui.painter(), icon_rect, icon, c);
            ui.painter().text(
                egui::pos2(rect.left() + 23.0, rect.center().y),
                Align2::LEFT_CENTER,
                label,
                font,
                c,
            );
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

/// A large Ribbon button: 28 pt icon over its label. Disabled buttons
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

/// A small Ribbon button (icon and label on one line), stacked three
/// high in a [`stack`].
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
) {
    let resp = small_impl(ui, icon, label, true, false, true).on_hover_text(tip);
    egui::Popup::menu(&resp).close_behavior(close).show(content);
}

/// Up to three small buttons stacked in one column of a group.
pub fn stack(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(Vec2::new(0.0, BODY), Layout::top_down(Align::Min), |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(0.0, 1.0);
        add(ui)
    });
}

/// A Ribbon group: its buttons, the caption centred beneath, and a
/// separator line after it.
pub fn group(ui: &mut egui::Ui, caption: &str, add: impl FnOnce(&mut egui::Ui)) {
    let r = ui.allocate_ui_with_layout(
        Vec2::new(0.0, BODY + CAPTION),
        Layout::top_down(Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let body = ui.allocate_ui_with_layout(
                Vec2::new(0.0, BODY),
                Layout::left_to_right(Align::Min),
                |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 1.0);
                    ui.set_min_height(BODY);
                    add(ui)
                },
            );
            let text_w = ui
                .painter()
                .layout_no_wrap(
                    caption.to_string(),
                    FontId::proportional(11.0),
                    Color32::WHITE,
                )
                .size()
                .x;
            let w = body.response.rect.width().max(text_w + 8.0).max(30.0);
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, CAPTION), Sense::hover());
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                caption,
                FontId::proportional(11.0),
                ui.visuals().weak_text_color(),
            );
        },
    );
    let h = r.response.rect.height();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(9.0, h), Sense::hover());
    ui.painter().vline(
        rect.center().x,
        rect.y_range().shrink(4.0),
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
}

// ------------------------------------------------------------ registry entries

/// Draw registry entry `id` as a large or small button (or its own widget)
/// and run it on click.
fn entry(app: &mut FerroApp, ui: &mut egui::Ui, id: &str, large: bool) {
    let Some(e) = registry::get(id) else {
        return;
    };
    match e.run {
        Run::Widget(draw) => return draw(app, ui, e),
        Run::Menu => return,
        _ => {}
    }
    let st = e.state(app);
    let tip = e.tooltip(app);
    let label = e.label_now(app);
    let on = st.enabled.is_ok();
    let resp = if large {
        large_button(ui, e.icon, label, on, st.on)
    } else {
        small_button(ui, e.icon, label, on, st.on)
    };
    super::drawn::note(ui, e.id, label, resp.rect);
    let why = st.enabled.err().unwrap_or_default();
    if resp
        .on_hover_text(&tip)
        .on_disabled_hover_text(format!("{tip} — {why}"))
        .clicked()
    {
        registry::invoke(app, e);
    }
}

/// A large dropdown headed by entry `head` listing `items` as buttons.
fn menu_slot(app: &mut FerroApp, ui: &mut egui::Ui, head: &str, items: &[&str]) {
    let Some(h) = registry::get(head) else {
        return;
    };
    let tip = h.tooltip(app);
    let resp = large_dropdown(
        ui,
        h.icon,
        h.label,
        &tip,
        PopupCloseBehavior::CloseOnClick,
        |ui| {
            for id in items {
                entry(app, ui, id, false);
            }
        },
    );
    super::drawn::note(ui, h.id, h.label, resp.rect);
}

/// Draw one registry group.
fn draw_group(app: &mut FerroApp, ui: &mut egui::Ui, g: &registry::RibbonGroup) {
    if !(g.when)(app) {
        return;
    }
    group(ui, g.caption, |ui| {
        for slot in g.slots {
            match *slot {
                Slot::Large(id) => entry(app, ui, id, true),
                Slot::Stack(ids) => stack(ui, |ui| {
                    for id in ids {
                        entry(app, ui, id, false);
                    }
                }),
                Slot::Menu(head, items) => menu_slot(app, ui, head, items),
            }
        }
    });
}

// ------------------------------------------------------------ the ribbon

/// Draw the Ribbon (top panel, [`HEIGHT`] points high).
pub fn ribbon(app: &mut FerroApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing = Vec2::ZERO;
    fixed_row(
        ui,
        QUICK_ROW,
        Layout::left_to_right(Align::Center),
        |ui, rect| {
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, ui.visuals().faint_bg_color);
            quick_row(app, ui, rect);
        },
    );
    fixed_row(
        ui,
        TAB_ROW,
        Layout::left_to_right(Align::Center),
        |ui, _| tab_row(app, ui),
    );
    fixed_row(ui, 1.0, Layout::left_to_right(Align::Min), |ui, rect| {
        ui.painter().hline(
            rect.x_range(),
            rect.center().y,
            ui.visuals().widgets.noninteractive.bg_stroke,
        );
    });
    fixed_row(ui, PANEL, Layout::top_down(Align::Min), |ui, _| {
        egui::ScrollArea::horizontal()
            .id_salt(("ribbon_body", app.ribbon.tab))
            .max_height(PANEL)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show(ui, |ui| {
                ui.add_space(2.0);
                ui.horizontal_top(|ui| {
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
                    // Revit: every tab starts with Modify, which ends the
                    // running command; the rest is dimmed while one runs.
                    select_group(app, ui);
                    let dim = super::options_bar::dim_now(app);
                    app.dimmed.ribbon = dim;
                    ui.add_enabled_ui(!dim, |ui| {
                        for g in registry::groups_of(app.ribbon.tab) {
                            draw_group(app, ui, g);
                        }
                    });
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
    let font = FontId::proportional(12.5);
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
fn tab_row(app: &mut FerroApp, ui: &mut egui::Ui) {
    ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
    ui.add_space(6.0);
    for t in RibbonTab::FIXED {
        let resp = tab_button(ui, t.label(), app.ribbon.tab == t, None);
        super::drawn::note(ui, &super::drawn::tab_key(t.label()), t.label(), resp.rect);
        if resp.clicked() {
            app.ribbon.tab = t;
        }
    }
    if !app.selection.is_empty() {
        let label = contextual_label(app);
        let on = app.ribbon.tab == RibbonTab::Contextual;
        let resp = tab_button(ui, &label, on, Some(theme::of(ui).accent));
        super::drawn::note(ui, &super::drawn::tab_key("contextual"), &label, resp.rect);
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
}

/// A button of the tab row's right end (the AI entry): its icon and label.
fn tab_row_button(ui: &mut egui::Ui, e: &RegistryEntry, open: bool) -> egui::Response {
    let font = FontId::proportional(13.0);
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
        CornerRadius::same(4),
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

/// A Ribbon tab header: text with an underline when selected.
fn tab_button(
    ui: &mut egui::Ui,
    label: &str,
    selected: bool,
    tint: Option<Color32>,
) -> egui::Response {
    let font = FontId::proportional(13.0);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), Color32::WHITE);
    let size = Vec2::new(galley.size().x + 18.0, 24.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let v = ui.visuals();
    if let Some(t) = tint {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(3), t.gamma_multiply(0.22));
    }
    if selected {
        ui.painter().rect_filled(
            rect,
            CornerRadius {
                nw: 3,
                ne: 3,
                sw: 0,
                se: 0,
            },
            v.faint_bg_color,
        );
        let line = egui::Rect::from_min_max(
            egui::pos2(rect.left() + 4.0, rect.bottom() - 2.5),
            egui::pos2(rect.right() - 4.0, rect.bottom()),
        );
        ui.painter()
            .rect_filled(line, 1.0, tint.unwrap_or(theme::of(ui).primary));
    } else if resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(3), v.widgets.hovered.weak_bg_fill);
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

/// The *Select* group at the start of every tab: Modify ends the running
/// command and goes back to selecting (Revit).
fn select_group(app: &mut FerroApp, ui: &mut egui::Ui) {
    draw_group(app, ui, &registry::SELECT_GROUP);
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
        let st = e.state(app);
        let on = st.enabled.is_ok() && (live || e.id == "undo");
        let resp = tool_strip::icon_button(ui, e.icon, st.on, on, 22.0);
        super::drawn::note(ui, e.id, e.label, resp.rect);
        if resp.on_hover_text(e.tooltip(app)).clicked() && on {
            registry::invoke(app, e);
        }
    }
}

/// The File (application) button and its menu, from
/// [`registry::FILE_MENU`].
fn file_button(app: &mut FerroApp, ui: &mut egui::Ui) {
    let t = theme::of(ui);
    let b = egui::Button::new(RichText::new("File").color(t.bg).strong())
        .fill(t.primary)
        .corner_radius(CornerRadius::same(3))
        .min_size(Vec2::new(52.0, 22.0));
    egui::containers::menu::MenuButton::from_button(b).ui(ui, |ui| {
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
    let b = egui::Button::new(e.label_now(app)).shortcut_text(e.shortcut);
    if ui
        .add_enabled(st.enabled.is_ok(), b)
        .on_disabled_hover_text(st.enabled.err().unwrap_or_default())
        .clicked()
    {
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
                        app.selection.clear();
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

/// The loaded plugins' panel commands as buttons.
pub fn plugin_commands_widget(app: &mut FerroApp, ui: &mut egui::Ui, _: &RegistryEntry) {
    app.plugins_toolbar(ui);
}

/// *Recent*: the recently opened projects (File menu).
pub fn recent_widget(app: &mut FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    ui.menu_button(e.label, |ui| {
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
            if ui
                .add_enabled(p.exists(), egui::Button::new(name))
                .on_hover_text(p.display().to_string())
                .on_disabled_hover_text(format!("Not found: {}", p.display()))
                .clicked()
            {
                ui.close();
                if app.confirm_discard() {
                    app.open_path(p);
                }
            }
        }
    });
}

/// *Quit*: close the window (File menu).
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
