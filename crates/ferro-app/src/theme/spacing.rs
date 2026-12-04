//! The layout grid (`brand/README.md`, Type and grid): gaps, paddings, row heights and corner
//! radii, in points, on a 4-point grid (2-point half steps inside rows).

use eframe::egui::{style::ScrollStyle, Margin, Style, Vec2};

/// The grid step (points).
pub const GRID: f32 = 4.0;
/// Height of a control row: buttons, fields, tree and list rows (points).
pub const ROW: f32 = 22.0;
/// Height of a dock tab bar and of the view tab bar (points).
pub const TAB_BAR: f32 = 32.0;
/// Height of the status bar (points).
pub const STATUS_BAR: f32 = 26.0;
/// Horizontal gap between controls in a row (points).
pub const GAP_X: f32 = 8.0;
/// Length of a slider's rail, points (30 grid steps).
pub const SLIDER_WIDTH: f32 = 30.0 * GRID;
/// Vertical gap between rows (points).
pub const GAP_Y: f32 = 4.0;
/// Inner margin of a dock panel's body (points).
pub const PANEL_PAD: f32 = 10.0;
/// Column and row gap of a property grid: rows sit close, as in Revit's
/// Properties palette, so a wall's rows fit without scrolling (points).
pub const GRID_GAP: Vec2 = Vec2::new(12.0, 2.0);
/// Corner radius of controls (points).
pub const RADIUS: u8 = 3;
/// Corner radius of menus, popups and windows (points).
pub const RADIUS_POPUP: u8 = 6;

/// Put the grid on `style`'s spacing.
pub fn apply(style: &mut Style) {
    let s = &mut style.spacing;
    s.item_spacing = Vec2::new(GAP_X, GAP_Y);
    s.button_padding = Vec2::new(GAP_X, 3.0);
    s.interact_size = Vec2::new(40.0, ROW);
    s.indent = 4.0 * GRID;
    s.icon_width = 14.0;
    s.icon_width_inner = 8.0;
    s.icon_spacing = 6.0;
    s.window_margin = Margin::same(12);
    s.menu_margin = Margin::same(4);
    s.menu_spacing = 2.0;
    s.combo_height = 320.0;
    s.tooltip_width = 360.0;
    s.text_edit_width = 200.0;
    s.scroll = ScrollStyle::floating();
    s.scroll.bar_width = 8.0;
    s.scroll.floating_width = 2.0;
}
