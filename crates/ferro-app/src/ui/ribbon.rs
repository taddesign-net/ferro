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
//! Every former menu item and tool is reachable from here. Buttons call
//! `FerroApp` methods; document changes go through `FerroApp::run`.

use super::dock::{self, DockPanel};
use super::icons::{self, Icon};
use super::tool_strip;
use crate::app::{Autonomy, FerroApp, ReportDraft, Workspace};
use crate::app_settings::OrbitStyle;
use crate::keymap::{KeyScheme, Target};
use crate::scene;
use crate::theme;
use crate::tools::ToolKind;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Margin, PopupCloseBehavior,
    RichText, Sense, Stroke, Vec2,
};
use ferro_core::model::Category;
use ferro_core::ops::commands::CreateLevel;
use ferro_core::{ElementId, Length};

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
    Massing,
    Modify,
    View,
    Manage,
    Ai,
    Plugins,
    /// *Modify | <Category>*, present while something is selected.
    Contextual,
}

impl RibbonTab {
    /// The fixed tabs, in order.
    pub const FIXED: [RibbonTab; 7] = [
        RibbonTab::Architecture,
        RibbonTab::Massing,
        RibbonTab::Modify,
        RibbonTab::View,
        RibbonTab::Manage,
        RibbonTab::Ai,
        RibbonTab::Plugins,
    ];

    /// Tab label.
    pub fn label(self) -> &'static str {
        match self {
            RibbonTab::Architecture => "Architecture",
            RibbonTab::Massing => "Massing",
            RibbonTab::Modify => "Modify",
            RibbonTab::View => "View",
            RibbonTab::Manage => "Manage",
            RibbonTab::Ai => "AI",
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
) {
    let resp = large_impl(ui, icon, label, true, false, true).on_hover_text(tip);
    egui::Popup::menu(&resp).close_behavior(close).show(content);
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

// ------------------------------------------------------------ helpers

/// Tooltip text of a tool: label and shortcut.
fn tool_tip(app: &FerroApp, k: ToolKind) -> String {
    let key = app.keymap.label_for(Target::from_tool(k));
    if key.is_empty() {
        k.label().to_string()
    } else {
        format!("{} ({key})", k.label())
    }
}

fn tool_enabled(app: &FerroApp, k: ToolKind) -> bool {
    !tool_strip::is_drawing_tool(k) || tool_strip::drawing_enabled(app)
}

const DRAW_GATE: &str =
    "Draws when nothing is selected or inside a Form being edited (double-click a Form)";

fn tool_large(app: &mut FerroApp, ui: &mut egui::Ui, k: ToolKind) {
    let on = tool_enabled(app, k);
    if large_button(ui, Icon::of_tool(k), k.label(), on, app.tool.kind == k)
        .on_hover_text(tool_tip(app, k))
        .on_disabled_hover_text(format!("{} — {DRAW_GATE}", tool_tip(app, k)))
        .clicked()
    {
        app.set_tool(k);
    }
}

fn tool_small(app: &mut FerroApp, ui: &mut egui::Ui, k: ToolKind) {
    let on = tool_enabled(app, k);
    if small_button(ui, Icon::of_tool(k), k.label(), on, app.tool.kind == k)
        .on_hover_text(tool_tip(app, k))
        .on_disabled_hover_text(format!("{} — {DRAW_GATE}", tool_tip(app, k)))
        .clicked()
    {
        app.set_tool(k);
    }
}

/// Revit-style Copy: the selection follows the cursor; click to place.
fn copy_selection(app: &mut FerroApp) {
    let mut v: Vec<ElementId> = app.selection.iter().copied().collect();
    v.sort();
    app.clipboard = v;
    app.paste();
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
                    ui.add_enabled_ui(!dim, |ui| match app.ribbon.tab {
                        RibbonTab::Architecture => architecture_tab(app, ui),
                        RibbonTab::Massing => massing_tab(app, ui),
                        RibbonTab::Modify => modify_tab(app, ui),
                        RibbonTab::View => view_tab(app, ui),
                        RibbonTab::Manage => manage_tab(app, ui),
                        RibbonTab::Ai => ai_tab(app, ui),
                        RibbonTab::Plugins => plugins_tab(app, ui),
                        RibbonTab::Contextual => contextual_tab(app, ui),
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
        if tab_button(ui, t.label(), app.ribbon.tab == t, None).clicked() {
            app.ribbon.tab = t;
        }
    }
    if !app.selection.is_empty() {
        let label = contextual_label(app);
        let on = app.ribbon.tab == RibbonTab::Contextual;
        if tab_button(ui, &label, on, Some(theme::of(ui).accent)).clicked() {
            app.ribbon.tab = RibbonTab::Contextual;
        }
    }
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
    group(ui, "Select", |ui| {
        let idle = !app.command_active();
        let key = app.keymap.label_for(Target::Select);
        if large_button(ui, Icon::Select, "Modify", true, idle)
            .on_hover_text(format!("Modify: end the command and select ({key} or Esc)"))
            .clicked()
        {
            app.end_command();
        }
    });
}

/// The Quick Access Toolbar (Revit): Open, Save, Undo, Redo, Measure.
/// Section lives in the View tab only, where a stray click is less likely.
/// While a command runs only Undo stays live.
fn quick_access(app: &mut FerroApp, ui: &mut egui::Ui) {
    let live = !super::options_bar::dim_now(app);
    app.dimmed.quick_access = !live;
    let undo = app
        .session
        .undo_name()
        .map(|n| format!("Undo {n} (Ctrl+Z)"))
        .unwrap_or("Undo (Ctrl+Z)".into());
    let redo = app
        .session
        .redo_name()
        .map(|n| format!("Redo {n} (Ctrl+Shift+Z)"))
        .unwrap_or("Redo (Ctrl+Shift+Z)".into());
    let (can_undo, can_redo) = (app.session.can_undo(), app.session.can_redo());
    if tool_strip::icon_button(ui, Icon::Open, false, live, 22.0)
        .on_hover_text("Open… (Ctrl+O)")
        .clicked()
    {
        app.open_dialog();
    }
    if tool_strip::icon_button(ui, Icon::Save, false, live, 22.0)
        .on_hover_text("Save (Ctrl+S)")
        .clicked()
    {
        app.save();
    }
    qat_divider(ui);
    if tool_strip::icon_button(ui, Icon::Undo, false, can_undo, 22.0)
        .on_hover_text(undo)
        .clicked()
        && can_undo
    {
        app.undo();
    }
    if tool_strip::icon_button(ui, Icon::Redo, false, can_redo && live, 22.0)
        .on_hover_text(redo)
        .clicked()
        && can_redo
        && live
    {
        app.redo();
    }
    qat_divider(ui);
    let k = ToolKind::Tape;
    if tool_strip::icon_button(ui, Icon::of_tool(k), app.tool.kind == k, live, 22.0)
        .on_hover_text(tool_tip(app, k))
        .clicked()
        && live
    {
        app.set_tool(k);
    }
}

/// The File (application) button and its menu: everything of the former
/// File and Help menus.
fn file_button(app: &mut FerroApp, ui: &mut egui::Ui) {
    let t = theme::of(ui);
    let b = egui::Button::new(RichText::new("File").color(t.bg).strong())
        .fill(t.primary)
        .corner_radius(CornerRadius::same(3))
        .min_size(Vec2::new(52.0, 22.0));
    egui::containers::menu::MenuButton::from_button(b).ui(ui, |ui| {
        ui.set_min_width(220.0);
        if ui
            .add(egui::Button::new("Home").shortcut_text(""))
            .clicked()
        {
            app.show_start = true;
            ui.close();
        }
        ui.separator();
        if ui
            .add(egui::Button::new("New").shortcut_text("Ctrl+N"))
            .clicked()
        {
            app.new_document();
            ui.close();
        }
        if ui
            .add(egui::Button::new("Open…").shortcut_text("Ctrl+O"))
            .clicked()
        {
            app.open_dialog();
            ui.close();
        }
        ui.menu_button("Recent", |ui| {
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
        ui.separator();
        if ui
            .add(egui::Button::new("Save").shortcut_text("Ctrl+S"))
            .clicked()
        {
            app.save();
            ui.close();
        }
        if ui
            .add(egui::Button::new("Save As…").shortcut_text("Ctrl+Shift+S"))
            .clicked()
        {
            app.save_as();
            ui.close();
        }
        ui.menu_button("Export", |ui| {
            if ui.button("Export OBJ…").clicked() {
                ui.close();
                app.export(false);
            }
            if ui.button("Export glTF (.glb)…").clicked() {
                ui.close();
                app.export(true);
            }
            if ui.button("Export IFC4…").clicked() {
                ui.close();
                app.export_ifc();
            }
        });
        ui.separator();
        if ui.button("Project settings…").clicked() {
            app.project_settings.get_or_insert_with(Default::default);
            ui.close();
        }
        ui.separator();
        if ui.button("Report a problem…").clicked() {
            app.report = Some(ReportDraft::new(String::new(), None));
            ui.close();
        }
        if ui.button("About Ferro").clicked() {
            app.show_about = true;
            ui.close();
        }
        ui.separator();
        if ui.button("Quit").clicked() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
    });
}

// ------------------------------------------------------------ tabs

fn architecture_tab(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Build", |ui| {
        tool_large(app, ui, ToolKind::Wall);
        tool_large(app, ui, ToolKind::Floor);
        tool_large(app, ui, ToolKind::Door);
        tool_large(app, ui, ToolKind::Window);
        stack(ui, |ui| {
            for k in [ToolKind::Roof, ToolKind::Ceiling, ToolKind::Column] {
                tool_small(app, ui, k);
            }
        });
        stack(ui, |ui| {
            for k in [ToolKind::Beam, ToolKind::Stair, ToolKind::Railing] {
                tool_small(app, ui, k);
            }
        });
    });
    group(ui, "Room", |ui| tool_large(app, ui, ToolKind::Room));
    group(ui, "Datum", |ui| {
        tool_large(app, ui, ToolKind::Level);
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::Grid);
            tool_small(app, ui, ToolKind::ReferencePlane);
        });
        level_dropdown(app, ui);
    });
    group(ui, "Annotate", |ui| {
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::TextNote);
            tool_small(app, ui, ToolKind::Dimension);
        });
    });
    group(ui, "Renovation", |ui| {
        stack(ui, |ui| app.renovation_toolbar(ui))
    });
    group(ui, "Material", |ui| {
        tool_large(app, ui, ToolKind::Paint);
        if large_button(ui, Icon::Materials, "Materials", true, false)
            .on_hover_text("Open the Materials panel")
            .clicked()
        {
            dock::open_panel(app, DockPanel::Materials);
        }
    });
}

/// Level: name, elevation and Create (a `create_level` command).
fn level_dropdown(app: &mut FerroApp, ui: &mut egui::Ui) {
    let u = app.doc().project().settings.units.clone();
    large_dropdown(
        ui,
        Icon::Level,
        "Levels",
        "Create a level by name and elevation",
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

fn massing_tab(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Draw", |ui| {
        tool_large(app, ui, ToolKind::Line);
        tool_large(app, ui, ToolKind::Rectangle);
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::Circle);
            tool_small(app, ui, ToolKind::Arc);
            tool_small(app, ui, ToolKind::Polygon);
        });
    });
    group(ui, "Edit", |ui| {
        tool_large(app, ui, ToolKind::PushPull);
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::Offset);
            tool_small(app, ui, ToolKind::Move);
            tool_small(app, ui, ToolKind::Eraser);
        });
    });
    group(ui, "Solid", |ui| {
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::Subtract);
            tool_small(app, ui, ToolKind::Unite);
            tool_small(app, ui, ToolKind::Intersect);
        });
    });
    group(ui, "Tools", |ui| {
        tool_large(app, ui, ToolKind::Tape);
        tool_large(app, ui, ToolKind::Paint);
        tool_large(app, ui, ToolKind::Section);
    });
}

/// The Modify group: shared by the Modify and contextual tabs.
fn modify_group(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Modify", |ui| {
        tool_large(app, ui, ToolKind::Move);
        let any = !app.selection.is_empty();
        if large_button(ui, Icon::Copy, "Copy", any, false)
            .on_hover_text("Copy: the copy follows the cursor, click to place (or Move with Ctrl)")
            .on_disabled_hover_text("Select elements first")
            .clicked()
        {
            copy_selection(app);
        }
        tool_large(app, ui, ToolKind::Rotate);
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::Mirror);
            tool_small(app, ui, ToolKind::Align);
            tool_small(app, ui, ToolKind::Scale);
        });
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::Offset);
            tool_small(app, ui, ToolKind::Eraser);
            let del = !app.selection.is_empty() || !app.sub_sel.is_empty();
            if small_button(ui, Icon::Delete, "Delete", del, false)
                .on_hover_text("Delete the selection (Delete)")
                .on_disabled_hover_text("Select elements first")
                .clicked()
            {
                app.delete_selection();
            }
        });
    });
}

/// Join / Cut / Boolean tools.
fn geometry_group(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Geometry", |ui| {
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::JoinGeometry);
            tool_small(app, ui, ToolKind::UnjoinGeometry);
            tool_small(app, ui, ToolKind::SwitchJoinOrder);
        });
        stack(ui, |ui| {
            tool_small(app, ui, ToolKind::CutGeometry);
            tool_small(app, ui, ToolKind::Subtract);
            tool_small(app, ui, ToolKind::Unite);
        });
        stack(ui, |ui| tool_small(app, ui, ToolKind::Intersect));
    });
}

fn pin_buttons(app: &mut FerroApp, ui: &mut egui::Ui) {
    let doc = app.doc();
    let any = |p: bool| {
        app.selection
            .iter()
            .any(|id| doc.get(*id).is_some_and(|e| e.pinned == p))
    };
    let (can_pin, can_unpin) = (any(false), any(true));
    if small_button(ui, Icon::Pin, "Pin", can_pin, false)
        .on_hover_text(format!("Pin ({})", app.keymap.label_for(Target::Pin)))
        .on_disabled_hover_text("Select unpinned elements first")
        .clicked()
    {
        app.pin_selection(true);
    }
    if small_button(ui, Icon::Unpin, "Unpin", can_unpin, false)
        .on_hover_text(format!("Unpin ({})", app.keymap.label_for(Target::Unpin)))
        .on_disabled_hover_text("Select pinned elements first")
        .clicked()
    {
        app.pin_selection(false);
    }
}

fn visibility_buttons(app: &mut FerroApp, ui: &mut egui::Ui) {
    let any = !app.selection.is_empty();
    if small_button(ui, Icon::Hide, "Hide", any, false)
        .on_hover_text(format!(
            "Hide in view ({})",
            app.keymap.label_for(Target::Hide)
        ))
        .on_disabled_hover_text("Select elements first")
        .clicked()
    {
        app.hide_selection();
    }
    let hidden = !app.hidden.is_empty();
    if small_button(ui, Icon::Unhide, "Unhide all", hidden, false)
        .on_hover_text(format!(
            "Unhide all in view ({})",
            app.keymap.label_for(Target::UnhideAll)
        ))
        .on_disabled_hover_text("Nothing is hidden in this view")
        .clicked()
    {
        app.unhide_all_in_view();
    }
}

fn modify_tab(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Selection", |ui| {
        stack(ui, |ui| {
            if small_button(ui, Icon::Select, "Select all", true, false)
                .on_hover_text("Select every element with geometry (Ctrl+A)")
                .clicked()
            {
                app.selection = app
                    .doc()
                    .elements()
                    .filter(|e| e.geometry().is_some())
                    .map(|e| e.id)
                    .collect();
            }
            if small_button(ui, Icon::Palette, "Palette", true, false)
                .on_hover_text("Command palette (Ctrl+K)")
                .clicked()
            {
                app.palette = Some(String::new());
            }
        });
    });
    modify_group(app, ui);
    group(ui, "Clipboard", |ui| {
        stack(ui, |ui| {
            let any = !app.selection.is_empty();
            if small_button(ui, Icon::Copy, "Copy", any, false)
                .on_hover_text("Copy to the clipboard (Ctrl+C)")
                .on_disabled_hover_text("Select elements first")
                .clicked()
            {
                let mut v: Vec<ElementId> = app.selection.iter().copied().collect();
                v.sort();
                let n = v.len();
                app.clipboard = v;
                app.say(format!("Copied {n} element(s)"), false);
            }
            let can = !app.clipboard.is_empty();
            if small_button(ui, Icon::Paste, "Paste", can, false)
                .on_hover_text("Paste: the copy follows the cursor (Ctrl+V)")
                .on_disabled_hover_text("Copy elements first")
                .clicked()
            {
                app.paste();
            }
        });
    });
    geometry_group(app, ui);
    group(ui, "Pin", |ui| stack(ui, |ui| pin_buttons(app, ui)));
    group(ui, "Visibility", |ui| {
        stack(ui, |ui| visibility_buttons(app, ui))
    });
    group(ui, "Renovation", |ui| {
        stack(ui, |ui| app.renovation_toolbar(ui))
    });
}

fn view_button(
    app: &mut FerroApp,
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    yaw: f64,
    pitch: f64,
) {
    if small_button(ui, icon, label, true, false)
        .on_hover_text(format!("{label} view"))
        .clicked()
    {
        app.camera.set_view(yaw, pitch);
    }
}

fn view_tab(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Navigate", |ui| {
        if large_button(ui, Icon::ZoomExtents, "Zoom extents", true, false)
            .on_hover_text(format!(
                "Zoom extents ({})",
                app.keymap.label_for(Target::ZoomExtents)
            ))
            .clicked()
        {
            app.camera.zoom_extents(scene::doc_bounds(app.doc()));
        }
        stack(ui, |ui| {
            view_button(app, ui, Icon::ViewIso, "Iso", -60.0, 30.0);
            view_button(app, ui, Icon::ViewTop, "Top", -90.0, 89.9);
            view_button(app, ui, Icon::ViewFront, "Front", -90.0, 0.0);
        });
        stack(ui, |ui| {
            view_button(app, ui, Icon::ViewFront, "Right", 0.0, 0.0);
            view_button(app, ui, Icon::ViewFront, "Back", 90.0, 0.0);
            view_button(app, ui, Icon::ViewFront, "Left", 180.0, 0.0);
        });
    });
    group(ui, "Display", |ui| {
        let style = app.display_style();
        let all = ferro_core::model::DisplayStyle::ALL;
        for chunk in all.chunks(3) {
            stack(ui, |ui| {
                for s in chunk {
                    if small_button(ui, Icon::ViewIso, s.label(), true, style == *s)
                        .on_hover_text(format!("Display style: {}", s.label()))
                        .clicked()
                    {
                        app.set_display_style(*s);
                    }
                }
            });
        }
        stack(ui, |ui| {
            let par = app.camera.parallel;
            if small_button(ui, Icon::Parallel, "Parallel", true, par)
                .on_hover_text("Parallel projection (off = perspective)")
                .clicked()
            {
                app.camera.parallel = !par;
            }
            let voids = app.show_voids;
            if small_button(ui, Icon::Cut, "Show voids", true, voids)
                .on_hover_text("Show voids that have cut (hidden by default, as Revit)")
                .clicked()
            {
                app.show_voids = !voids;
            }
        });
    });
    group(ui, "Section", |ui| {
        tool_large(app, ui, ToolKind::Section);
        let has = app.section.is_some();
        let clearable = app.section_state().is_some();
        let boxed = app.section_state().and_then(|s| s.section_box).is_some();
        if large_button(ui, Icon::ViewIso, "Section Box", true, boxed)
            .on_hover_text(if boxed {
                "Remove the section box of this 3D view"
            } else {
                "Add a section box around the selection (or the whole model), 5 % margin; drag its arrows to resize"
            })
            .clicked()
        {
            app.toggle_section_box();
        }
        stack(ui, |ui| {
            if small_button(ui, Icon::Section, "Plan section", true, false)
                .on_hover_text("Horizontal cut 1.2 m above the active level")
                .clicked()
            {
                app.plan_section();
            }
            if small_button(ui, Icon::SwitchJoin, "Flip section", has, false)
                .on_disabled_hover_text("No section plane")
                .clicked()
            {
                if let Some(mut p) = app.section {
                    p.normal = -p.normal;
                    app.set_section(Some(p));
                }
            }
            if small_button(ui, Icon::Delete, "Clear section", clearable, false)
                .on_disabled_hover_text("No section plane or box in this 3D view")
                .clicked()
            {
                app.clear_section();
            }
        });
    });
    group(ui, "Orbit", |ui| {
        stack(ui, |ui| {
            for s in OrbitStyle::ALL {
                let tip = match s {
                    OrbitStyle::SketchUp => "Middle drag orbits, Shift + middle drag pans",
                    OrbitStyle::Revit => "Shift + middle drag orbits, middle drag pans",
                };
                if small_button(
                    ui,
                    Icon::Orbit,
                    s.label(),
                    true,
                    app.settings.orbit_style == s,
                )
                .on_hover_text(format!("Orbit style: {tip}"))
                .clicked()
                {
                    app.settings.orbit_style = s;
                    if let Err(e) = app.settings.save() {
                        app.say(format!("Could not save the settings: {e}"), true);
                    }
                }
            }
        });
    });
    group(ui, "Windows", |ui| {
        large_dropdown(
            ui,
            Icon::Panels,
            "Panels",
            "Show or hide dock panels",
            PopupCloseBehavior::CloseOnClickOutside,
            |ui| panels_menu(app, ui),
        );
        if large_button(ui, Icon::ResetLayout, "Reset layout", true, false)
            .on_hover_text("Restore the default panel layout")
            .clicked()
        {
            dock::reset_layout(app);
        }
    });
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

fn manage_tab(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Project", |ui| {
        if large_button(ui, Icon::Settings, "Project settings", true, false)
            .on_hover_text("Units, site location, currency, pins")
            .clicked()
        {
            app.project_settings.get_or_insert_with(Default::default);
        }
        if large_button(ui, Icon::Materials, "Materials", true, false)
            .on_hover_text("Open the Materials panel")
            .clicked()
        {
            dock::open_panel(app, DockPanel::Materials);
        }
    });
    group(ui, "Phasing", |ui| {
        if large_button(ui, Icon::Phases, "Phases", true, false)
            .on_hover_text("Phases and the view's phase filter (Project Browser)")
            .clicked()
        {
            dock::open_panel(app, DockPanel::ProjectBrowser);
        }
        if large_button(ui, Icon::Options, "Design options", true, false)
            .on_hover_text("Option sets and options (Project Browser)")
            .clicked()
        {
            dock::open_panel(app, DockPanel::ProjectBrowser);
        }
    });
    group(ui, "Keyboard", |ui| {
        large_dropdown(
            ui,
            Icon::Keyboard,
            "Shortcuts",
            "Keyboard shortcut scheme",
            PopupCloseBehavior::CloseOnClick,
            |ui| {
                for p in KeyScheme::ALL {
                    if ui.radio(app.keymap.scheme == p, p.label()).clicked() {
                        app.set_scheme(p);
                    }
                }
                ui.label(RichText::new("Custom keys: ~/.ferro/keymap.json").weak());
            },
        );
        if large_button(ui, Icon::Palette, "Palette", true, false)
            .on_hover_text("Command palette (Ctrl+K)")
            .clicked()
        {
            app.palette = Some(String::new());
        }
    });
}

fn ai_tab(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Console", |ui| {
        if large_button(ui, Icon::Ai, "AI Console", true, false)
            .on_hover_text("Chat with an AI model in the AI Console panel")
            .clicked()
        {
            dock::open_panel(app, DockPanel::AiConsole);
            app.console.focus_input = true;
        }
        if large_button(ui, Icon::Settings, "Chat settings", true, false)
            .on_hover_text("Provider, model, endpoint and key")
            .clicked()
        {
            app.chat.show_settings = true;
        }
    });
    group(ui, "Agents", |ui| {
        if large_button(ui, Icon::Agent, "Connect agent", true, false)
            .on_hover_text("Connect an AI agent (MCP) to this model through Ferro Link")
            .clicked()
        {
            app.show_agents = true;
        }
    });
    group(ui, "Agent changes", |ui| {
        stack(ui, |ui| {
            let p = app.autonomy == Autonomy::Propose;
            if small_button(ui, Icon::Accept, "Propose", true, p)
                .on_hover_text("Agent changes wait for your review (Accept / Reject)")
                .clicked()
            {
                app.autonomy = Autonomy::Propose;
            }
            if small_button(ui, Icon::Agent, "Apply directly", true, !p)
                .on_hover_text("Agent changes apply at once (each is one undo step)")
                .clicked()
            {
                app.autonomy = Autonomy::Apply;
            }
        });
    });
    group(ui, "Proposal", |ui| {
        let open = app.proposal.is_some();
        if large_button(ui, Icon::Accept, "Accept", open, false)
            .on_disabled_hover_text("No open proposal")
            .clicked()
        {
            app.accept_proposal();
        }
        if large_button(ui, Icon::Reject, "Reject", open, false)
            .on_disabled_hover_text("No open proposal")
            .clicked()
        {
            app.reject_proposal();
        }
    });
}

fn plugins_tab(app: &mut FerroApp, ui: &mut egui::Ui) {
    group(ui, "Plugins", |ui| {
        large_dropdown(
            ui,
            Icon::Plugin,
            "Plugins",
            "Plugin commands, New / Install / Reload / Manage",
            PopupCloseBehavior::CloseOnClick,
            |ui| app.plugins_menu_body(ui),
        );
        stack(ui, |ui| {
            if small_button(ui, Icon::Settings, "Manage…", true, false)
                .on_hover_text("Enable, disable and remove plugins")
                .clicked()
            {
                app.plugins.show_window = true;
            }
            if small_button(ui, Icon::Reload, "Reload", true, false)
                .on_hover_text("Reload plugins from disk")
                .clicked()
            {
                app.reload_plugins();
                app.say("Plugins reloaded", false);
            }
            if small_button(ui, Icon::New, "New plugin…", true, false)
                .on_hover_text("Create a plugin from a template")
                .clicked()
            {
                app.plugins.new_name = Some(String::new());
            }
        });
    });
    group(ui, "Commands", |ui| app.plugins_toolbar(ui));
}

fn contextual_tab(app: &mut FerroApp, ui: &mut egui::Ui) {
    modify_group(app, ui);
    group(ui, "Element", |ui| {
        let single = {
            let mut it = app.selection.iter();
            match (it.next(), it.next()) {
                (Some(id), None) => Some(*id),
                _ => None,
            }
        };
        let form =
            single.is_some_and(|id| app.doc().get(id).is_some_and(|e| e.as_form().is_some()));
        let label = if form { "Edit Form" } else { "Edit type" };
        if large_button(ui, Icon::EditType, label, single.is_some(), false)
            .on_hover_text("Edit in place (same as a double-click)")
            .on_disabled_hover_text("Select one element")
            .clicked()
        {
            if let Some(id) = single {
                super::type_edit::on_double_click(app, id);
            }
        }
        stack(ui, |ui| pin_buttons(app, ui));
        stack(ui, |ui| visibility_buttons(app, ui));
    });
    if app.selected_wall().is_some() {
        group(ui, "Wall", |ui| {
            small_dropdown(
                ui,
                Icon::Join,
                "Wall joins",
                "Allow or disallow joins at each end of the wall",
                PopupCloseBehavior::CloseOnClick,
                |ui| app.join_menu(ui),
            );
        });
    }
    geometry_group(app, ui);
    group(ui, "Renovation", |ui| {
        stack(ui, |ui| app.renovation_toolbar(ui))
    });
    group(ui, "Selection", |ui| {
        stack(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(format!("{} selected", app.selection.len())).weak())
                    .extend(),
            );
            if small_button(ui, Icon::Reject, "Clear", true, false)
                .on_hover_text("Clear the selection (Esc)")
                .clicked()
            {
                app.selection.clear();
            }
        });
    });
}
