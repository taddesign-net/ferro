//! The Dock (ADR 0010 §5): every panel is a tab of an `egui_dock` tree.
//! Tabs can be dragged to any side, stacked, split, floated, closed and
//! reopened from *View → Panels*. The layout is saved in the app settings
//! (`dock_layout`) and *View → Reset layout* restores the default.
//!
//! Panels never open or close the tree directly while it is drawn: they
//! call [`open_panel`] / [`close_panel`] / [`reset_layout`], which queue a
//! request applied before the next frame's dock.

use crate::app::FerroApp;
use crate::app_settings::AppSettings;
use eframe::egui::{self, Margin};
use egui_dock::{DockArea, DockState, NodeIndex, Style, TabViewer};
use serde::{Deserialize, Serialize};

/// A panel of the Dock (glossary: Dock / dock panel). The serde names are
/// stored in `settings.json` (`dock_layout`) and stay stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DockPanel {
    /// The 3D view with the Tool Strip. Never closed.
    Viewport,
    /// Properties of the selection.
    Properties,
    /// The Type panel (type editing, ADR 0010 §8).
    Type,
    /// Project, levels, views, phases, design options, tags.
    ProjectBrowser,
    /// Materials and the material editor.
    Materials,
    /// MEP systems and their members (ADR 0019 §13).
    SystemBrowser,
    /// The family library: browse, search and place families (ADR 0013 §12).
    Library,
    /// Terminal-styled agent chat.
    AiConsole,
    /// Every status message of the session.
    Messages,
}

impl DockPanel {
    /// Every panel, in *View → Panels* order.
    pub const ALL: [DockPanel; 9] = [
        DockPanel::Viewport,
        DockPanel::Properties,
        DockPanel::Type,
        DockPanel::ProjectBrowser,
        DockPanel::Materials,
        DockPanel::SystemBrowser,
        DockPanel::Library,
        DockPanel::AiConsole,
        DockPanel::Messages,
    ];

    /// Tab title (UI label, glossary term).
    pub fn title(self) -> &'static str {
        match self {
            DockPanel::Viewport => "Viewport",
            DockPanel::Properties => "Properties",
            DockPanel::Type => "Type",
            DockPanel::ProjectBrowser => "Project Browser",
            DockPanel::Materials => "Materials",
            DockPanel::SystemBrowser => "System Browser",
            DockPanel::Library => "Library",
            DockPanel::AiConsole => "AI Console",
            DockPanel::Messages => "Messages",
        }
    }

    /// Panels a reopened panel joins as a tab, best first (its default
    /// neighbours).
    fn neighbours(self) -> &'static [DockPanel] {
        match self {
            DockPanel::Viewport => &[],
            DockPanel::Properties | DockPanel::Type => &[
                DockPanel::Properties,
                DockPanel::Type,
                DockPanel::ProjectBrowser,
                DockPanel::Materials,
            ],
            DockPanel::ProjectBrowser
            | DockPanel::Materials
            | DockPanel::SystemBrowser
            | DockPanel::Library => &[
                DockPanel::ProjectBrowser,
                DockPanel::Materials,
                DockPanel::SystemBrowser,
                DockPanel::Library,
                DockPanel::Properties,
                DockPanel::Type,
            ],
            DockPanel::AiConsole | DockPanel::Messages => {
                &[DockPanel::AiConsole, DockPanel::Messages]
            }
        }
    }
}

/// A queued change to the dock tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DockOp {
    Open(DockPanel),
    Close(DockPanel),
    Reset,
}

/// The dock tree and the requests queued for it.
pub struct DockLayout {
    /// The tree (`None` only while it is being drawn).
    state: Option<DockState<DockPanel>>,
    ops: Vec<DockOp>,
    /// The JSON last written to the settings (to save only on change).
    saved: String,
}

/// Version of [`default_layout`]; a saved layout of another version is replaced once.
pub const LAYOUT_VERSION: u32 = 3;

/// The default layout: panels column left, viewport centre, AI Console over Messages right.
pub fn default_layout() -> DockState<DockPanel> {
    let mut state = DockState::new(vec![DockPanel::Viewport]);
    let tree = state.main_surface_mut();
    let [centre, right] = tree.split_right(NodeIndex::root(), 0.79, vec![DockPanel::AiConsole]);
    tree.split_below(right, 0.86, vec![DockPanel::Messages]);
    let [_, left] = tree.split_left(centre, 0.24, vec![DockPanel::Properties, DockPanel::Type]);
    tree.split_below(
        left,
        0.6,
        vec![
            DockPanel::ProjectBrowser,
            DockPanel::Materials,
            DockPanel::SystemBrowser,
            DockPanel::Library,
        ],
    );
    state
}

/// A loaded layout is used only if it holds the viewport once and no
/// panel twice.
fn valid(state: &DockState<DockPanel>) -> bool {
    let tabs: Vec<DockPanel> = state.iter_all_tabs().map(|(_, t)| *t).collect();
    let mut seen = std::collections::HashSet::new();
    tabs.iter().all(|t| seen.insert(*t)) && tabs.contains(&DockPanel::Viewport)
}

impl DockLayout {
    /// The saved layout from the app settings, or the default.
    pub fn from_settings(s: &AppSettings) -> DockLayout {
        let current = s.dock_layout_version == LAYOUT_VERSION;
        let loaded = s
            .dock_layout
            .clone()
            .filter(|_| current)
            .and_then(|v| serde_json::from_value::<DockState<DockPanel>>(v).ok())
            .filter(valid);
        let saved = s
            .dock_layout
            .as_ref()
            .filter(|_| current)
            .map(|v| v.to_string())
            .unwrap_or_default();
        DockLayout {
            state: Some(loaded.unwrap_or_else(default_layout)),
            ops: Vec::new(),
            saved,
        }
    }

    /// Whether `p` is a tab somewhere in the tree.
    pub fn is_open(&self, p: DockPanel) -> bool {
        self.state
            .as_ref()
            .is_some_and(|s| s.find_tab(&p).is_some())
    }

    fn apply(&mut self) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        for op in std::mem::take(&mut self.ops) {
            match op {
                DockOp::Reset => *state = default_layout(),
                DockOp::Close(DockPanel::Viewport) => {}
                DockOp::Close(p) => {
                    if let Some(path) = state.find_tab(&p) {
                        state.remove_tab(path);
                    }
                }
                DockOp::Open(p) => {
                    if let Some(path) = state.find_tab(&p) {
                        let _ = state.set_active_tab(path);
                        continue;
                    }
                    let home = p.neighbours().iter().find_map(|n| state.find_tab(n));
                    match home {
                        Some(path) => {
                            if let Ok(leaf) = state.leaf_mut(path.node_path()) {
                                leaf.append_tab(p);
                            }
                            if let Some(path) = state.find_tab(&p) {
                                let _ = state.set_active_tab(path);
                            }
                        }
                        None => {
                            let tree = state.main_surface_mut();
                            match p {
                                DockPanel::AiConsole | DockPanel::Messages => {
                                    tree.split_right(NodeIndex::root(), 0.79, vec![p]);
                                }
                                _ => {
                                    tree.split_left(NodeIndex::root(), 0.2, vec![p]);
                                }
                            }
                        }
                    }
                }
            }
        }
        // The View tabs are the viewport's own tab bar (Revit's document
        // tabs), so its dock tab bar shows only when other panels share it.
        if let Some(path) = state.find_tab(&DockPanel::Viewport) {
            if let Ok(leaf) = state.leaf_mut(path.node_path()) {
                leaf.tab_bar_hidden = leaf.tabs.len() == 1;
            }
        }
    }
}

/// Show `p` (open it beside its default neighbours if closed) and make it
/// the active tab of its stack. Applied before the next dock frame.
pub fn open_panel(app: &mut FerroApp, p: DockPanel) {
    app.dock.ops.push(DockOp::Open(p));
}

/// Close `p` (the viewport is never closed). Applied before the next frame.
pub fn close_panel(app: &mut FerroApp, p: DockPanel) {
    app.dock.ops.push(DockOp::Close(p));
}

/// Open `p` if closed, close it if open (*View → Panels*).
pub fn toggle_panel(app: &mut FerroApp, p: DockPanel) {
    if app.dock.is_open(p) {
        close_panel(app, p);
    } else {
        open_panel(app, p);
    }
}

/// Restore the default layout (*View → Reset layout*).
pub fn reset_layout(app: &mut FerroApp) {
    app.dock.ops.push(DockOp::Reset);
}

/// Write the layout to the app settings if it changed since last saved.
pub fn save_layout(app: &mut FerroApp) {
    let Some(state) = app.dock.state.as_ref() else {
        return;
    };
    let Ok(v) = serde_json::to_value(state) else {
        return;
    };
    let text = v.to_string();
    if text == app.dock.saved {
        return;
    }
    app.settings.dock_layout = Some(v);
    app.settings.dock_layout_version = LAYOUT_VERSION;
    if app.settings.save().is_ok() {
        app.dock.saved = text;
    }
}

/// Draws each tab.
struct Viewer<'a> {
    app: &'a mut FerroApp,
    frame: &'a mut eframe::Frame,
}

impl TabViewer for Viewer<'_> {
    type Tab = DockPanel;

    fn title(&mut self, tab: &mut DockPanel) -> egui::WidgetText {
        tab.title().into()
    }

    fn id(&mut self, tab: &mut DockPanel) -> egui::Id {
        egui::Id::unique(("ferro_dock_tab", *tab))
    }

    fn ui(&mut self, ui: &mut egui::Ui, tab: &mut DockPanel) {
        let app = &mut *self.app;
        match tab {
            DockPanel::Viewport => {
                egui::Panel::top("view_tabs")
                    .resizable(false)
                    .exact_size(super::view_tabs::HEIGHT)
                    .frame(super::view_tabs::frame(ui.style()))
                    .show(ui, |ui| super::view_tabs::view_tabs(app, ui));
                egui::Panel::bottom("view_control_bar")
                    .resizable(false)
                    .exact_size(super::view_control_bar::HEIGHT)
                    .frame(super::view_control_bar::frame(ui.style()))
                    .show(ui, |ui| super::view_control_bar::view_control_bar(app, ui));
                egui::Panel::left("tool_strip")
                    .resizable(false)
                    .exact_size(super::tool_strip::WIDTH)
                    .frame(super::tool_strip::frame(ui.style()))
                    .show(ui, |ui| super::tool_strip::tool_strip(app, ui));
                egui::CentralPanel::no_frame().show(ui, |ui| {
                    app.viewport(ui, self.frame);
                    if let Some(r) = app.viewport_rect {
                        super::view_control_bar::frames(app, ui, r);
                    }
                });
            }
            // Panel actions are dimmed while a command runs.
            DockPanel::Properties
            | DockPanel::Type
            | DockPanel::ProjectBrowser
            | DockPanel::Materials
            | DockPanel::SystemBrowser
            | DockPanel::Library => {
                let dim = super::options_bar::dim_now(app);
                app.dimmed.panels = dim;
                // Picking another family while the Component tool is armed re-arms it.
                let live = *tab == DockPanel::Library
                    && app.interaction.tool().kind == crate::tools::ToolKind::FamilyPlace;
                ui.add_enabled_ui(!dim || live, |ui| match tab {
                    // Revit's palette always shows its scroll bar: a short dock
                    // never looks cut off.
                    DockPanel::Properties => {
                        ui.spacing_mut().scroll = egui::style::ScrollStyle {
                            bar_width: 8.0,
                            foreground_color: true,
                            dormant_handle_opacity: 0.3,
                            active_handle_opacity: 0.45,
                            interact_handle_opacity: 0.6,
                            ..egui::style::ScrollStyle::solid()
                        };
                        egui::ScrollArea::vertical()
                            .id_salt("ferro_properties_scroll")
                            .auto_shrink(false)
                            .scroll_bar_visibility(
                                egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                            )
                            .show(ui, |ui| app.properties_ui(ui));
                    }
                    DockPanel::Type => super::type_edit::type_panel(app, ui),
                    DockPanel::ProjectBrowser => app.project_browser(ui),
                    DockPanel::SystemBrowser => super::system_browser::system_browser(app, ui),
                    DockPanel::Library => super::library_panel::library_panel(app, ui),
                    _ => app.materials_ui(ui),
                });
            }
            DockPanel::AiConsole => super::ai::ai_console(app, ui),
            DockPanel::Messages => super::messages::messages_panel(app, ui),
        }
    }

    fn is_closeable(&self, tab: &DockPanel) -> bool {
        *tab != DockPanel::Viewport
    }

    fn allowed_in_windows(&self, tab: &mut DockPanel) -> bool {
        *tab != DockPanel::Viewport
    }

    fn clear_background(&self, tab: &DockPanel) -> bool {
        *tab != DockPanel::Viewport
    }

    fn scroll_bars(&self, tab: &DockPanel) -> [bool; 2] {
        match tab {
            DockPanel::Viewport
            | DockPanel::AiConsole
            | DockPanel::Messages
            | DockPanel::Properties => [false, false],
            _ => [false, true],
        }
    }

    fn tab_style_override(
        &self,
        tab: &DockPanel,
        global: &egui_dock::TabStyle,
    ) -> Option<egui_dock::TabStyle> {
        (*tab == DockPanel::Viewport).then(|| {
            let mut s = global.clone();
            s.tab_body.inner_margin = Margin::ZERO;
            s.tab_body.stroke = egui::Stroke::NONE;
            s
        })
    }
}

/// The dock style (VS-like tool windows): each leaf is a card on the
/// panel colour, its tab bar on the surface, the active tab merged into a
/// field-coloured body, the others weak text until hovered.
fn style(ui: &egui::Ui) -> Style {
    use crate::theme::spacing;
    let t = crate::theme::of(ui);
    let mut s = Style::from_egui(ui.style().as_ref());
    // The gutter between cards also runs under the options bar and above
    // the status bar.
    let gutter = 4;
    s.dock_area_padding = Some(Margin {
        left: 0,
        right: 0,
        top: gutter,
        bottom: gutter,
    });
    s.main_surface_border_stroke = egui::Stroke::NONE;

    s.separator.width = f32::from(gutter);
    s.separator.extra_interact_width = 2.0;
    // The smallest a panel may be dragged or laid out to (egui_dock's 175
    // kept Messages from its default share under the AI Console).
    s.separator.extra = 96.0;
    s.separator.color_idle = t.surface;
    s.separator.color_hovered = t.line;
    s.separator.color_dragged = t.primary;

    s.tab_bar.height = spacing::TAB_BAR;
    s.tab_bar.bg_fill = t.surface;
    s.tab_bar.hline_color = t.line;
    s.tab_bar.corner_radius = egui::CornerRadius::ZERO;
    s.tab_bar.inner_margin = Margin {
        left: 2,
        right: 2,
        top: 4,
        bottom: 0,
    };

    let top = egui::CornerRadius {
        nw: spacing::RADIUS,
        ne: spacing::RADIUS,
        sw: 0,
        se: 0,
    };
    let look = |fill: egui::Color32, outline: egui::Color32, text: egui::Color32| {
        egui_dock::TabInteractionStyle {
            outline_color: outline,
            corner_radius: top,
            bg_fill: fill,
            text_color: text,
        }
    };
    let active = look(t.bg, t.line, t.text);
    let idle = look(t.surface, egui::Color32::TRANSPARENT, t.text_weak);
    let hover = look(t.primary_tint, egui::Color32::TRANSPARENT, t.text);
    s.tab.active = active.clone();
    s.tab.focused = active.clone();
    s.tab.active_with_kb_focus = active.clone();
    s.tab.focused_with_kb_focus = active;
    s.tab.inactive = idle.clone();
    s.tab.inactive_with_kb_focus = idle;
    s.tab.hovered = hover;
    s.tab.hline_below_active_tab_name = false;
    s.tab.spacing = 1.0;
    s.tab.minimum_width = Some(72.0);
    s.tab.tab_body.bg_fill = t.bg;
    s.tab.tab_body.stroke = egui::Stroke::new(1.0, t.line);
    s.tab.tab_body.corner_radius = egui::CornerRadius::ZERO;
    let pad = spacing::PANEL_PAD as i8;
    s.tab.tab_body.inner_margin = Margin::symmetric(pad, pad - 2);

    s.buttons.close_tab_color = t.text_weak;
    s.buttons.close_tab_active_color = t.text;
    s.buttons.close_tab_bg_fill = t.primary_tint;
    // A hidden tab bar (the viewport's) leaves no "show" triangle behind.
    s.buttons.show_tab_bar_size = 0.0;
    s.buttons.show_tab_bar_hover_expand = 0.0;
    s.buttons.show_tab_bar_color = egui::Color32::TRANSPARENT;
    s.buttons.show_tab_bar_active_color = egui::Color32::TRANSPARENT;
    s
}

/// Draw the Dock filling `ui` (the central area under the Ribbon).
pub fn show(app: &mut FerroApp, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
    app.dock.apply();
    let Some(mut state) = app.dock.state.take() else {
        return;
    };
    let style = style(ui);
    DockArea::new(&mut state)
        .id(egui::Id::unique("ferro_dock"))
        .style(style)
        .show_leaf_collapse_buttons(false)
        .show_leaf_close_all_buttons(false)
        .show_add_buttons(false)
        .hidable_tab_bars(true)
        .show_inside(ui, &mut Viewer { app, frame });
    app.dock.state = Some(state);
    // A layout change ends with a release (drag, close, split).
    if ui.input(|i| i.pointer.any_released()) {
        save_layout(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_layout_holds_every_panel_once() {
        let s = default_layout();
        assert!(valid(&s));
        for p in DockPanel::ALL {
            assert!(s.find_tab(&p).is_some(), "{p:?}");
        }
    }

    #[test]
    fn layout_round_trips_through_settings_json() {
        let s = default_layout();
        let v = serde_json::to_value(&s).ok();
        let settings = AppSettings {
            dock_layout: v,
            dock_layout_version: LAYOUT_VERSION,
            ..Default::default()
        };
        let l = DockLayout::from_settings(&settings);
        assert!(DockPanel::ALL.iter().all(|p| l.is_open(*p)));
        assert!(!l.saved.is_empty());
    }

    #[test]
    fn a_version_2_layout_opens_as_version_3_once() {
        // A user's v2 layout, moved around (Messages beside the AI Console).
        let mut v2 = DockState::new(vec![DockPanel::Viewport]);
        let tree = v2.main_surface_mut();
        let [_, right] = tree.split_right(NodeIndex::root(), 0.7, vec![DockPanel::AiConsole]);
        tree.split_right(right, 0.5, vec![DockPanel::Messages]);
        let mut settings = AppSettings {
            dock_layout: serde_json::to_value(&v2).ok(),
            dock_layout_version: 2,
            ..Default::default()
        };
        let mut first = DockLayout::from_settings(&settings);
        assert!(first.saved.is_empty(), "v2 is replaced by the default");
        assert!(DockPanel::ALL.iter().all(|p| first.is_open(*p)));
        // The default's viewport shows the View tabs, not a dock tab bar.
        first.apply();
        let state = first.state.as_mut().expect("layout");
        let path = state.find_tab(&DockPanel::Viewport).expect("viewport");
        assert!(
            state
                .leaf_mut(path.node_path())
                .expect("leaf")
                .tab_bar_hidden
        );
        // Saved as v3, it is loaded as saved next time, not replaced again.
        settings.dock_layout = serde_json::to_value(&*state).ok();
        settings.dock_layout_version = LAYOUT_VERSION;
        assert_eq!(LAYOUT_VERSION, 3);
        let second = DockLayout::from_settings(&settings);
        assert!(!second.saved.is_empty(), "a v3 layout is loaded as saved");
        assert_eq!(
            second.saved,
            settings
                .dock_layout
                .as_ref()
                .map(|v| v.to_string())
                .unwrap_or_default()
        );
    }

    #[test]
    fn a_layout_saved_from_an_older_default_is_replaced_once() {
        let mut old = DockState::new(vec![DockPanel::Viewport]);
        old.main_surface_mut()
            .split_right(NodeIndex::root(), 0.8, vec![DockPanel::Properties]);
        let settings = AppSettings {
            dock_layout: serde_json::to_value(&old).ok(),
            dock_layout_version: 0,
            ..Default::default()
        };
        let l = DockLayout::from_settings(&settings);
        assert!(DockPanel::ALL.iter().all(|p| l.is_open(*p)));
        assert!(
            l.saved.is_empty(),
            "the new default is written on next save"
        );
        let s: AppSettings =
            serde_json::from_value(serde_json::json!({"dock_layout": null})).unwrap_or_default();
        assert_eq!(s.dock_layout_version, 0);
    }

    #[test]
    fn closed_panels_reopen_beside_their_neighbours_and_reset_restores() {
        let mut l = DockLayout::from_settings(&AppSettings::default());
        l.ops.push(DockOp::Close(DockPanel::Materials));
        l.ops.push(DockOp::Close(DockPanel::Viewport));
        l.apply();
        assert!(!l.is_open(DockPanel::Materials));
        assert!(l.is_open(DockPanel::Viewport));
        l.ops.push(DockOp::Open(DockPanel::Materials));
        l.apply();
        let st = l.state.as_ref().map(|s| {
            (
                s.find_tab(&DockPanel::Materials).map(|p| p.node_path()),
                s.find_tab(&DockPanel::ProjectBrowser)
                    .map(|p| p.node_path()),
            )
        });
        assert!(matches!(st, Some((Some(a), Some(b))) if a == b));
        l.ops.push(DockOp::Close(DockPanel::Properties));
        l.ops.push(DockOp::Reset);
        l.apply();
        assert!(DockPanel::ALL.iter().all(|p| l.is_open(*p)));
    }

    #[test]
    fn a_broken_saved_layout_falls_back_to_the_default() {
        let settings = AppSettings {
            dock_layout: Some(serde_json::json!({"nonsense": true})),
            ..Default::default()
        };
        let l = DockLayout::from_settings(&settings);
        assert!(l.is_open(DockPanel::Viewport));
        assert!(l.is_open(DockPanel::Properties));
    }
}
