//! The View Control Bar (ADR 0021 §1): a one-row strip at the bottom of the
//! Viewport dock tab for the active View, in Revit's order: scale, detail
//! level, display style, sun path, shadows, crop view, show crop region,
//! temporary view properties, temporary hide / isolate, reveal hidden
//! elements, section box, worksharing display, analytical model; then the
//! phase, design option and active workset pickers at the right.
//!
//! View state goes through `set_view` (one undo step per change); temporary
//! hide / isolate, reveal hidden elements and the active workset are app
//! state (`app::view_control`). Controls that do not apply are disabled
//! with their reason, never hidden, so the bar does not move. The frames
//! of the temporary modes are drawn over the viewport by [`frames`].

use crate::app::FerroApp;
use crate::theme;
use crate::ui::icons::{self, Icon};
use crate::ui::registry::{self, RegistryEntry};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, Layout, PopupCloseBehavior, Rect, Sense, Stroke,
    Vec2,
};
use ferro_core::model::{DetailLevel, DisplayStyle, PhaseFilter, ViewType, WorksharingDisplay};
use ferro_core::ElementId;

/// Height of the bar, points (ADR 0021 §1).
pub const HEIGHT: f32 = 24.0;
/// Size of a control, points.
const BUTTON: f32 = 22.0;

/// Frame of the viewport while something is temporarily hidden (Revit
/// cyan; semantic, not a theme colour).
pub const TEMPORARY_HIDE_FRAME: Color32 = Color32::from_rgb(0x00, 0xA8, 0xC8);
/// Frame of the viewport while hidden elements are revealed (Revit magenta).
pub const REVEAL_FRAME: Color32 = Color32::from_rgb(0xC8, 0x10, 0xA8);
/// Text on the frame labels (contrast ≥ 4.5 on both frame colours).
const FRAME_TEXT: Color32 = Color32::WHITE;

/// View scales offered in the menu (Revit's list).
pub const SCALES: [u32; 13] = [1, 2, 5, 10, 20, 25, 50, 100, 200, 500, 1000, 2000, 5000];

/// Reasons shown on disabled controls (app-ui rule).
pub const SUN_REASON: &str =
    "Needs the sun from SiteLocation and a shadow pass in the renderer (later ADR)";
pub const ANALYTICAL_REASON: &str = "Needs the structural analytical model (later ADR)";
const CROP_REASON: &str = "Crop applies to plan and section views";
const SECTION_BOX_REASON: &str = "Section box applies to 3D views";
const PERSPECTIVE_REASON: &str = "Perspective views have no scale";
pub const TEMPLATE_REASON: &str = "Needs view templates (D-33, later ADR)";
/// The frame of temporary view properties (purple, ADR 0021 §6).
pub const TEMPORARY_PROPERTIES_FRAME: Color32 = Color32::from_rgb(0x7A, 0x3C, 0xC8);
const NOT_WORKSHARED: &str = "This project is not workshared";
const CENTRAL_REASON: &str = "Needs a central model (ADR 0020 phase 2)";
const RENDER_STYLE_REASON: &str = "Needs RenderStyle (D-49)";

/// What a click on the bar asks for; applied after drawing.
enum Act {
    Scale(u32),
    Detail(DetailLevel),
    Style(DisplayStyle),
    ToggleProjection,
    Crop(bool, bool),
    Temporary(bool, bool),
    ResetTemporary,
    ApplyTemporary,
    EnableProperties,
    RestoreProperties,
    ApplyProperties,
    Reveal,
    UnhideSelected(bool),
    SectionBox,
    Worksharing(WorksharingDisplay),
    Phase(Option<ElementId>),
    PhaseFilter(PhaseFilter),
    OpenBrowser,
    PickOption(ElementId),
    EditOption(Option<ElementId>),
    Workset(ElementId),
    EnableWorksharing,
}

/// The registry entry of bar control `id` (ADR 0022: every control of the
/// bar is a registry entry listed in `registry::VIEW_CONTROL_BAR`).
fn bar(id: &str) -> &'static RegistryEntry {
    registry::get(id).unwrap_or(&registry::BLANK)
}

/// A bar control whose feature is not built: its entry's pending reason.
fn pending(app: &FerroApp, ui: &mut egui::Ui, e: &RegistryEntry) {
    let why = e.state(app).enabled.err().unwrap_or_default();
    let r = icon_button(ui, e.icon, false, false, e.label, why);
    note(ui, e.id, e.label, &r);
}

/// Record bar control `id` for the UI script driver (ADR 0023) as
/// `vcb:<id>`, so scripts click it without coordinates.
fn note(ui: &egui::Ui, id: &str, label: &str, r: &egui::Response) {
    super::drawn::note(ui, &format!("vcb:{id}"), label, r.rect);
}

/// The bar's frame.
pub fn frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::new()
        .fill(style.visuals.panel_fill)
        .inner_margin(egui::Margin::symmetric(4, 1))
}

/// An icon button; `on` draws the highlighted (active) state.
fn icon_button(
    ui: &mut egui::Ui,
    icon: Icon,
    on: bool,
    enabled: bool,
    tip: &str,
    reason: &str,
) -> egui::Response {
    let resp = ui
        .add_enabled_ui(enabled, |ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::click());
            if ui.is_rect_visible(rect) {
                paint_button(ui, &resp, rect, on);
                let c = if enabled {
                    ui.visuals().text_color()
                } else {
                    ui.visuals().weak_text_color().gamma_multiply(0.6)
                };
                icons::paint(ui.painter(), rect.shrink(3.0), icon, c);
            }
            resp
        })
        .inner;
    resp.on_hover_text(tip).on_disabled_hover_text(reason)
}

fn paint_button(ui: &egui::Ui, resp: &egui::Response, rect: Rect, on: bool) {
    let t = theme::of(ui);
    let v = ui.visuals();
    let (fill, stroke) = if on {
        (t.accent.gamma_multiply(0.25), Stroke::new(1.0, t.accent))
    } else if resp.hovered() && resp.enabled() {
        (v.widgets.hovered.weak_bg_fill, v.widgets.hovered.bg_stroke)
    } else {
        (Color32::TRANSPARENT, Stroke::NONE)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(3),
        fill,
        stroke,
        egui::StrokeKind::Inside,
    );
}

/// A text button (the scale, the pickers); `dim` draws it weak.
fn text_button(ui: &mut egui::Ui, text: &str, dim: bool, enabled: bool) -> egui::Response {
    let font = crate::theme::typography::body();
    let c = if dim || !enabled {
        ui.visuals().weak_text_color()
    } else {
        ui.visuals().text_color()
    };
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, c);
    let w = galley.size().x + 12.0;
    ui.add_enabled_ui(enabled, |ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, BUTTON), Sense::click());
        if ui.is_rect_visible(rect) {
            paint_button(ui, &resp, rect, false);
            ui.painter().galley(
                egui::pos2(rect.left() + 6.0, rect.center().y - galley.size().y / 2.0),
                galley,
                c,
            );
        }
        resp
    })
    .inner
}

fn menu(resp: &egui::Response, content: impl FnOnce(&mut egui::Ui)) {
    egui::Popup::menu(resp)
        .close_behavior(PopupCloseBehavior::CloseOnClick)
        .show(content);
}

/// One menu line; disabled ones carry their reason. Recorded for the UI
/// script driver as `vcb:item:<slug>`: the label in lower case, each run of
/// other characters one `_` (`vcb:item:reset_temporary_hide_isolate`).
fn item(ui: &mut egui::Ui, label: &str, checked: bool, enabled: bool, reason: &str) -> bool {
    let text = if checked {
        format!("● {label}")
    } else {
        format!("   {label}")
    };
    let r = ui
        .add_enabled(enabled, egui::Button::new(text).frame(false))
        .on_disabled_hover_text(reason);
    let key = format!("item:{}", slug(label));
    note(ui, &key, label, &r);
    r.clicked()
}

/// `label` in lower case with each run of non-alphanumerics one `_`.
fn slug(label: &str) -> String {
    let mut out = String::new();
    for c in label.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_string()
}

/// Draw the bar for the active View.
pub fn view_control_bar(app: &mut FerroApp, ui: &mut egui::Ui) {
    let top = ui.max_rect().top();
    ui.painter().hline(
        ui.max_rect().x_range(),
        top + 0.5,
        ui.visuals().widgets.noninteractive.bg_stroke,
    );
    let mut acts: Vec<Act> = Vec::new();
    ui.spacing_mut().item_spacing = Vec2::new(2.0, 0.0);
    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
        left_controls(app, ui, &mut acts);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            pickers(app, ui, &mut acts);
        });
    });
    for a in acts {
        apply(app, a);
    }
}

fn left_controls(app: &FerroApp, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let kind = app.active_view_type();
    let is_3d = matches!(kind, None | Some(ViewType::View3D { .. }));
    let perspective = is_3d && !app.camera.parallel;

    // 1. Scale.
    let scale = app.view_scale();
    let r = text_button(ui, &format!("1:{scale}"), false, !perspective)
        .on_hover_text(bar("view_scale").tip)
        .on_disabled_hover_text(PERSPECTIVE_REASON);
    note(ui, "view_scale", "", &r);
    menu(&r, |ui| {
        for s in SCALES {
            if item(ui, &format!("1:{s}"), s == scale, true, "") {
                acts.push(Act::Scale(s));
            }
        }
    });

    // 2. Detail level.
    let d = app.view_detail_level();
    let r = icon_button(
        ui,
        icons::of_detail_level(d),
        false,
        true,
        &format!("{}: {}", bar("detail_level").label, d.label()),
        "",
    );
    note(ui, "detail_level", bar("detail_level").label, &r);
    menu(&r, |ui| {
        for l in DetailLevel::ALL {
            if item(ui, l.label(), l == d, true, "") {
                acts.push(Act::Detail(l));
            }
        }
    });

    // 3. Display style (the ribbon's View tab calls the same function).
    let s = app.display_style();
    let r = icon_button(
        ui,
        icons::of_display_style(s),
        false,
        true,
        &format!("{}: {}", bar("display_style").label, s.label()),
        "",
    );
    note(ui, "display_style", bar("display_style").label, &r);
    menu(&r, |ui| {
        for st in [
            DisplayStyle::Wireframe,
            DisplayStyle::HiddenLine,
            DisplayStyle::Shaded,
            DisplayStyle::XRay,
        ] {
            if item(ui, st.label(), st == s, true, "") {
                acts.push(Act::Style(st));
            }
        }
        item(ui, "Realistic", false, false, RENDER_STYLE_REASON);
        item(ui, "Consistent colours", false, false, RENDER_STYLE_REASON);
    });

    // Projection: the same entry as the View tab's Orthographic toggle.
    let e = bar("parallel");
    let why = app.projection_locked();
    let r = icon_button(
        ui,
        e.icon,
        app.camera.parallel,
        why.is_none(),
        &format!(
            "{}: {}",
            e.label,
            if app.camera.parallel {
                "on"
            } else {
                "off (Perspective)"
            }
        ),
        why.unwrap_or_default(),
    );
    note(ui, e.id, e.label, &r);
    if r.clicked() {
        acts.push(Act::ToggleProjection);
    }

    // 4, 5. Sun path, shadows: not built.
    pending(app, ui, bar("sun_path"));
    pending(app, ui, bar("shadows"));

    // 6, 7. Crop view, show crop region.
    let (crop, region) = app.crop_state();
    let e = bar("crop_view");
    let r = icon_button(ui, e.icon, crop, !is_3d, e.tip, CROP_REASON);
    note(ui, e.id, e.label, &r);
    if r.clicked() {
        acts.push(Act::Crop(false, !crop));
    }
    let e = bar("show_crop_region");
    let r = icon_button(ui, e.icon, region, !is_3d, e.tip, CROP_REASON);
    note(ui, e.id, e.label, &r);
    if r.clicked() {
        acts.push(Act::Crop(true, !region));
    }

    // 8. Temporary view properties.
    let on = app.temporary_properties_on();
    let e = bar("temporary_view_properties");
    let r = icon_button(ui, e.icon, on, true, e.tip, "");
    note(ui, e.id, e.label, &r);
    menu(&r, |ui| {
        let blocked = app.temporary_properties_blocked();
        if item(
            ui,
            "Enable Temporary View Properties",
            on,
            !on && blocked.is_none(),
            blocked.unwrap_or("Temporary view properties are on"),
        ) {
            acts.push(Act::EnableProperties);
        }
        let off = "Temporary view properties are off";
        if item(ui, "Restore View Properties", false, on, off) {
            acts.push(Act::RestoreProperties);
        }
        if item(ui, "Apply Temporary Properties to View", false, on, off) {
            acts.push(Act::ApplyProperties);
        }
        ui.separator();
        item(
            ui,
            "Temporarily Apply Template…",
            false,
            false,
            TEMPLATE_REASON,
        );
    });

    // 9. Temporary hide / isolate.
    let t = app.temporary_view();
    let picked = !app.interaction.selection().is_empty();
    let e = bar("hide_isolate");
    let r = icon_button(ui, e.icon, t.is_active(), true, e.tip, "");
    note(ui, e.id, e.label, &r);
    menu(&r, |ui| {
        let need = "Select elements first";
        for (id, act) in [
            ("temporary_isolate_category", Act::Temporary(true, true)),
            ("temporary_hide_category", Act::Temporary(false, true)),
            ("temporary_isolate", Act::Temporary(true, false)),
            ("temporary_hide", Act::Temporary(false, false)),
        ] {
            if item(ui, bar(id).label, false, picked, need) {
                acts.push(act);
            }
        }
        ui.separator();
        let off = "Nothing is temporarily hidden";
        if item(
            ui,
            bar("reset_temporary_hide").label,
            false,
            t.is_active(),
            off,
        ) {
            acts.push(Act::ResetTemporary);
        }
        if item(
            ui,
            bar("apply_temporary_hide").label,
            false,
            t.is_active(),
            off,
        ) {
            acts.push(Act::ApplyTemporary);
        }
    });

    // 10. Reveal hidden elements.
    let r = icon_button(
        ui,
        bar("reveal_hidden").icon,
        t.reveal,
        true,
        "Reveal hidden elements (RH): hidden elements in magenta; elements hidden by phase, design option, section box or as voids are not revealed",
        "",
    );
    note(ui, "reveal_hidden", bar("reveal_hidden").label, &r);
    if r.clicked() {
        acts.push(Act::Reveal);
    }
    if t.reveal {
        r.context_menu(|ui| {
            let none = "Select a hidden element first";
            if item(ui, "Unhide element", false, picked, none) {
                acts.push(Act::UnhideSelected(false));
            }
            if item(ui, "Unhide category", false, picked, none) {
                acts.push(Act::UnhideSelected(true));
            }
        });
    }

    // 11. Section box (the same toggle as View > Section Box).
    let on = app.section_box_on();
    let tip = if on {
        "Section box: on (click to turn it off; it keeps its extents)"
    } else {
        "Section box: off"
    };
    let icon = bar("section_box").icon;
    let r = icon_button(ui, icon, on, is_3d, tip, SECTION_BOX_REASON);
    note(ui, "section_box", bar("section_box").label, &r);
    if r.clicked() {
        acts.push(Act::SectionBox);
    }

    // 12. Worksharing display.
    let shared = app.session.doc().is_workshared();
    let w = app.worksharing_display();
    let r = icon_button(
        ui,
        bar("worksharing_display").icon,
        w != WorksharingDisplay::Off,
        shared,
        &format!("{}: {}", bar("worksharing_display").label, w.label()),
        NOT_WORKSHARED,
    );
    note(
        ui,
        "worksharing_display",
        bar("worksharing_display").label,
        &r,
    );
    menu(&r, |ui| {
        for m in WorksharingDisplay::ALL {
            if item(ui, m.label(), m == w, !m.needs_central(), CENTRAL_REASON) {
                acts.push(Act::Worksharing(m));
            }
        }
    });

    // 13. Analytical model: not built.
    pending(app, ui, bar("analytical_model"));
}

fn pickers(app: &FerroApp, ui: &mut egui::Ui, acts: &mut Vec<Act>) {
    let doc = app.session.doc();

    // 16. Active workset (right-most, as Revit's status bar).
    if doc.is_workshared() {
        let active = app.active_workset();
        let name = active
            .and_then(|w| doc.get(w))
            .map(|e| e.label())
            .unwrap_or_default();
        let r = text_button(ui, &format!("Workset: {name}"), false, true)
            .on_hover_text(bar("active_workset").tip);
        menu(&r, |ui| {
            for e in doc.worksets() {
                if item(ui, &e.label(), Some(e.id) == active, true, "") {
                    acts.push(Act::Workset(e.id));
                }
            }
        });
    } else {
        let r = text_button(ui, "Not workshared", true, true)
            .on_hover_text("Worksets: none yet. Click to enable worksharing");
        menu(&r, |ui| {
            if item(ui, "Enable worksharing…", false, true, "") {
                acts.push(Act::EnableWorksharing);
            }
        });
    }

    // 15. Design option.
    let sets = doc.option_sets();
    if sets.is_empty() {
        let r = text_button(ui, "Main model", true, true)
            .on_hover_text("No design options: opens the Project Browser");
        if r.clicked() {
            acts.push(Act::OpenBrowser);
        }
    } else {
        let shown = app.shown_options();
        let editing = app.editing_option();
        let label = match editing.and_then(|o| doc.get(o)) {
            Some(o) => format!("Editing: {}", o.label()),
            None => "Main model".to_string(),
        };
        let r = text_button(ui, &label, false, true).on_hover_text(bar("design_option_picker").tip);
        menu(&r, |ui| {
            for s in &sets {
                ui.label(egui::RichText::new(s.label()).font(crate::theme::typography::strong()));
                for o in doc.design_options(s.id) {
                    let open = o
                        .as_design_option()
                        .is_some_and(|d| d.status == ferro_core::model::OptionStatus::Open);
                    let on = shown.iter().any(|(_, x)| *x == o.id);
                    if item(ui, &o.label(), on, open, "Accepted or archived") {
                        acts.push(Act::PickOption(o.id));
                    }
                }
            }
            ui.separator();
            ui.menu_button("Edit option…", |ui| {
                if item(ui, "Main model", editing.is_none(), true, "") {
                    acts.push(Act::EditOption(None));
                }
                for (_, o) in &shown {
                    let n = doc.get(*o).map(|e| e.label()).unwrap_or_default();
                    if item(ui, &n, editing == Some(*o), true, "") {
                        acts.push(Act::EditOption(Some(*o)));
                    }
                }
            });
        });
    }

    // 14. Phase and phase filter.
    let phases = doc.phases();
    if phases.is_empty() {
        let r = text_button(ui, "No phases", true, true)
            .on_hover_text("No phases yet: opens the Project Browser");
        if r.clicked() {
            acts.push(Act::OpenBrowser);
        }
    } else {
        let pick = app.view_phase();
        let name = pick
            .and_then(|p| doc.get(p))
            .or(phases.last().copied())
            .map(|e| e.label())
            .unwrap_or_default();
        let filter = app.phasing.filter;
        let r = text_button(ui, &format!("{name} · {}", filter.label()), false, true)
            .on_hover_text(bar("phase_picker").tip);
        note(ui, "phase_picker", bar("phase_picker").label, &r);
        menu(&r, |ui| {
            for p in &phases {
                if item(ui, &p.label(), Some(p.id) == pick, true, "") {
                    acts.push(Act::Phase(Some(p.id)));
                }
            }
            ui.separator();
            for f in PhaseFilter::ALL {
                if item(ui, f.label(), f == filter, true, "") {
                    acts.push(Act::PhaseFilter(f));
                }
            }
        });
    }
}

fn apply(app: &mut FerroApp, a: Act) {
    match a {
        Act::Scale(s) => app.set_view_scale(s),
        Act::Detail(d) => app.set_view_detail_level(d),
        Act::Style(s) => app.set_display_style(s),
        Act::ToggleProjection => app.run_app_command(registry::AppCommand::Parallel),
        Act::Crop(region, on) => app.set_crop(region, on),
        Act::Temporary(isolate, category) => app.temporary_hide(isolate, category),
        Act::ResetTemporary => app.reset_temporary_hide(),
        Act::ApplyTemporary => app.apply_temporary_hide(),
        Act::EnableProperties => app.enable_temporary_properties(),
        Act::RestoreProperties => app.restore_view_properties(),
        Act::ApplyProperties => app.apply_temporary_properties(),
        Act::Reveal => app.toggle_reveal_hidden(),
        Act::UnhideSelected(category) => app.unhide_selected(category),
        Act::SectionBox => app.toggle_section_box(),
        Act::Worksharing(w) => app.set_worksharing_display(w),
        Act::Phase(p) => app.set_view_phase(p),
        Act::PhaseFilter(f) => app.set_view_phase_filter(f),
        Act::OpenBrowser => super::dock::open_panel(app, super::dock::DockPanel::ProjectBrowser),
        Act::PickOption(o) => app.pick_option(o),
        Act::EditOption(o) => app.edit_option(o),
        Act::Workset(w) => app.set_active_workset(w),
        Act::EnableWorksharing => app.enable_worksharing(),
    }
}

/// The frames of the temporary modes over the viewport `rect` (ADR 0021
/// §6, §9): purple outside, then magenta, then cyan, each with its label
/// on a filled chip.
pub fn frames(app: &FerroApp, ui: &egui::Ui, rect: Rect) {
    let t = app.temporary_view();
    let mut list: Vec<(Color32, &str)> = Vec::new();
    if app.temporary_properties_on() {
        list.push((TEMPORARY_PROPERTIES_FRAME, "Temporary View Properties"));
    }
    if t.reveal {
        list.push((REVEAL_FRAME, "Reveal Hidden Elements"));
    }
    if t.is_active() {
        list.push((TEMPORARY_HIDE_FRAME, "Temporary Hide/Isolate"));
    }
    let painter = ui.painter_at(rect);
    let mut chip_x = rect.left() + 6.0;
    for (i, (c, label)) in list.iter().enumerate() {
        let r = rect.shrink(1.0 + 2.0 * i as f32);
        painter.rect_stroke(
            r,
            CornerRadius::ZERO,
            Stroke::new(2.0, *c),
            egui::StrokeKind::Inside,
        );
        let font = crate::theme::typography::caption();
        let galley = painter.layout_no_wrap(label.to_string(), font, FRAME_TEXT);
        let chip = Rect::from_min_size(
            egui::pos2(chip_x, rect.top() + 6.0),
            galley.size() + Vec2::new(10.0, 4.0),
        );
        painter.rect_filled(chip, CornerRadius::same(3), *c);
        painter.text(
            chip.center(),
            Align2::CENTER_CENTER,
            *label,
            crate::theme::typography::caption(),
            FRAME_TEXT,
        );
        chip_x = chip.right() + 6.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn view_control_bar_reasons_and_scales() {
        for r in [
            SUN_REASON,
            ANALYTICAL_REASON,
            CROP_REASON,
            SECTION_BOX_REASON,
            PERSPECTIVE_REASON,
            TEMPLATE_REASON,
            NOT_WORKSHARED,
            CENTRAL_REASON,
            RENDER_STYLE_REASON,
        ] {
            assert!(r.len() > 10, "a disabled control says why: {r}");
        }
        assert!(SCALES.windows(2).all(|w| w[0] < w[1]));
        assert!(SCALES.contains(&100) && SCALES.contains(&50));
        assert_eq!(
            slug("Reset temporary hide / isolate"),
            "reset_temporary_hide_isolate"
        );
        assert_eq!(slug("X-Ray"), "x_ray");
        assert_eq!(slug("1:100"), "1_100");
    }
}
