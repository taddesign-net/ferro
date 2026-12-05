//! The Start screen (glossary, ADR 0010 §2; Revit Home / SketchUp
//! Welcome): shown instead of the workspace while `app.show_start` (on
//! launch without a file, and after *File → Home* or a click on the logo).
//!
//! It offers *New from template* (each [`ProjectTemplate`] is a recipe of
//! commands run on a fresh `Document` through the normal command path),
//! *Open…* and the *Recent projects* (`app.settings.recent_projects`).
//! Leaving it: `new_document` and a successful `open_path` set
//! `show_start = false`.

use crate::app::{FerroApp, ReportDraft, Workspace};
use crate::app_settings::OrbitStyle;
use crate::ui::icons::{self, Icon};
use crate::ui::ribbon::RibbonTab;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Layout, Pos2, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2,
};
use ferro_core::model::bim::{CompoundLayer, LayerFunction};
use ferro_core::model::ElementBody;
use ferro_core::ops::bim_commands::{CreateFloorType, CreateMaterial, CreateWallType};
use ferro_core::ops::commands::CreateLevel;
use ferro_core::{AnyCommand, Document, ElementId, Length};
use std::path::PathBuf;

const REPO_URL: &str = "https://github.com/ktsdatpham/ferro";
const DOCS_URL: &str = "https://github.com/ktsdatpham/ferro/tree/main/docs";

/// Width of the Start screen's left column (points).
const SIDE_WIDTH: f32 = 272.0;
/// Height of the footer (points).
const FOOTER_HEIGHT: f32 = 30.0;
/// Size of one template card (points).
const CARD: Vec2 = Vec2::new(168.0, 176.0);

// ------------------------------------------------------------ templates

/// A project template (glossary): a recipe of commands run on a new
/// `Document` (levels, materials, wall and floor types), plus the
/// workspace it opens in. Never a file: the recipe is the template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProjectTemplate {
    /// Levels Ground / Level 1 / Roof, brick and partition walls, a slab.
    Architectural,
    /// Four storeys of concrete walls and slabs.
    Structural,
    /// One storey with a ceiling level, partitions and floor finishes.
    Interior,
    /// SketchUp-style: no levels, Massing tab, SketchUp orbit.
    Massing,
    /// A blank document.
    Empty,
}

impl ProjectTemplate {
    /// Every template, in Start screen order.
    pub const ALL: [ProjectTemplate; 5] = [
        ProjectTemplate::Architectural,
        ProjectTemplate::Structural,
        ProjectTemplate::Interior,
        ProjectTemplate::Massing,
        ProjectTemplate::Empty,
    ];

    /// Card title (UI label).
    pub fn label(self) -> &'static str {
        match self {
            ProjectTemplate::Architectural => "Architectural",
            ProjectTemplate::Structural => "Structural",
            ProjectTemplate::Interior => "Interior",
            ProjectTemplate::Massing => "Massing",
            ProjectTemplate::Empty => "Empty",
        }
    }

    /// One-line description under the title.
    pub fn description(self) -> &'static str {
        match self {
            ProjectTemplate::Architectural => "3 levels, brick and partition walls, slabs",
            ProjectTemplate::Structural => "4 storeys, concrete walls and slabs",
            ProjectTemplate::Interior => "Room height, partitions, floor finishes",
            ProjectTemplate::Massing => "SketchUp-style: draw, push/pull forms",
            ProjectTemplate::Empty => "A blank project, nothing set up",
        }
    }

    /// Materials the types refer to: `(name, "#rrggbb")`.
    fn materials(self) -> &'static [(&'static str, &'static str)] {
        match self {
            ProjectTemplate::Architectural => &[
                ("Brick", "#a3543a"),
                ("Concrete", "#a7a49d"),
                ("Plaster", "#ece7dd"),
                ("Timber", "#b8875a"),
            ],
            ProjectTemplate::Structural => &[("Concrete", "#a7a49d"), ("Steel", "#8a9099")],
            ProjectTemplate::Interior => &[
                ("Plaster", "#ece7dd"),
                ("Oak", "#c49a6c"),
                ("Tile", "#d8d4cc"),
            ],
            ProjectTemplate::Massing | ProjectTemplate::Empty => &[],
        }
    }

    /// Levels: `(name, elevation in mm, is a building storey)`.
    fn levels(self) -> &'static [(&'static str, f64, bool)] {
        match self {
            ProjectTemplate::Architectural => &[
                ("Ground", 0.0, true),
                ("Level 1", 3200.0, true),
                ("Roof", 6400.0, true),
            ],
            ProjectTemplate::Structural => &[
                ("Ground", 0.0, true),
                ("Level 1", 3600.0, true),
                ("Level 2", 7200.0, true),
                ("Roof", 10800.0, true),
            ],
            ProjectTemplate::Interior => &[("Ground", 0.0, true), ("Ceiling", 2700.0, false)],
            ProjectTemplate::Massing | ProjectTemplate::Empty => &[],
        }
    }

    /// The whole recipe for a fresh document. `material` finds a material
    /// created by the first steps by name (types refer to it by id), so
    /// the commands are produced in two passes: [`Self::first_commands`]
    /// then this.
    fn type_commands(self, material: &dyn Fn(&str) -> Option<ElementId>) -> Vec<AnyCommand> {
        use LayerFunction::*;
        let layer = |function, mm: f64, mat: &str| CompoundLayer {
            function,
            thickness: Length::from_mm(mm),
            material: material(mat),
        };
        let wall = |name: &str, layers: Vec<CompoundLayer>| -> AnyCommand {
            CreateWallType {
                name: name.into(),
                thickness: None,
                material: None,
                layers: Some(layers),
            }
            .into()
        };
        let floor = |name: &str, layers: Vec<CompoundLayer>| -> AnyCommand {
            CreateFloorType {
                name: name.into(),
                thickness: None,
                material: None,
                layers: Some(layers),
            }
            .into()
        };
        match self {
            ProjectTemplate::Architectural => vec![
                wall(
                    "Exterior - Brick 300",
                    vec![
                        layer(Finish, 102.0, "Brick"),
                        layer(Insulation, 60.0, ""),
                        layer(Structure, 128.0, "Concrete"),
                        layer(Finish, 10.0, "Plaster"),
                    ],
                ),
                wall(
                    "Interior - Partition 100",
                    vec![
                        layer(Finish, 12.5, "Plaster"),
                        layer(Structure, 75.0, "Timber"),
                        layer(Finish, 12.5, "Plaster"),
                    ],
                ),
                floor(
                    "Floor - Concrete 250",
                    vec![
                        layer(Finish, 20.0, "Timber"),
                        layer(Substrate, 50.0, "Concrete"),
                        layer(Structure, 180.0, "Concrete"),
                    ],
                ),
            ],
            ProjectTemplate::Structural => vec![
                wall(
                    "Concrete Wall 200",
                    vec![layer(Structure, 200.0, "Concrete")],
                ),
                wall(
                    "Concrete Wall 300",
                    vec![layer(Structure, 300.0, "Concrete")],
                ),
                floor(
                    "Slab - Concrete 200",
                    vec![layer(Structure, 200.0, "Concrete")],
                ),
                floor(
                    "Slab - Concrete 300",
                    vec![layer(Structure, 300.0, "Concrete")],
                ),
            ],
            ProjectTemplate::Interior => vec![
                wall(
                    "Partition - Gypsum 100",
                    vec![
                        layer(Finish, 12.5, "Plaster"),
                        layer(Structure, 75.0, ""),
                        layer(Finish, 12.5, "Plaster"),
                    ],
                ),
                wall(
                    "Partition - Gypsum 150",
                    vec![
                        layer(Finish, 12.5, "Plaster"),
                        layer(Structure, 125.0, ""),
                        layer(Finish, 12.5, "Plaster"),
                    ],
                ),
                floor("Finish - Oak 20", vec![layer(Finish, 20.0, "Oak")]),
                floor("Finish - Tile 15", vec![layer(Finish, 15.0, "Tile")]),
            ],
            ProjectTemplate::Massing | ProjectTemplate::Empty => Vec::new(),
        }
    }

    /// The first pass of the recipe: materials and levels.
    fn first_commands(self) -> Vec<AnyCommand> {
        let mut v: Vec<AnyCommand> = self
            .materials()
            .iter()
            .map(|(name, color)| {
                CreateMaterial {
                    name: (*name).into(),
                    color: (*color).into(),
                    ..Default::default()
                }
                .into()
            })
            .collect();
        v.extend(self.levels().iter().map(|(name, mm, storey)| {
            AnyCommand::from(CreateLevel {
                name: (*name).into(),
                elevation: Length::from_mm(*mm),
                is_building_storey: *storey,
            })
        }));
        v
    }

    /// The workspace and Ribbon tab the project opens in (`None`: keep
    /// the current ones).
    fn opens_in(self) -> Option<(Workspace, RibbonTab)> {
        match self {
            ProjectTemplate::Massing => Some((Workspace::Sketch, RibbonTab::Massing)),
            ProjectTemplate::Empty => None,
            _ => Some((Workspace::Bim, RibbonTab::Architecture)),
        }
    }
}

/// The material named `name` in `doc`, if any.
fn material_named(doc: &Document, name: &str) -> Option<ElementId> {
    doc.elements()
        .find(|e| matches!(e.body, ElementBody::Material(_)) && e.name.as_deref() == Some(name))
        .map(|e| e.id)
}

/// Start a new project from `t`: a fresh document (asking to discard
/// unsaved changes), then the template's commands as one undo step
/// through `app.run`. The result counts as unsaved-free (nothing to lose
/// yet). Does nothing when the user keeps the current project.
pub fn new_from_template(app: &mut FerroApp, t: ProjectTemplate) {
    app.new_document();
    if app.show_start {
        return; // kept the current project (or a script holds the action)
    }
    let first = t.first_commands();
    if !first.is_empty() {
        let opened = app
            .session
            .begin_group(format!("New from template {}", t.label()), app.ctx());
        let mut ok = true;
        for c in first {
            ok &= app.run(c);
        }
        let types = {
            let doc = app.doc();
            t.type_commands(&|n| material_named(doc, n))
        };
        for c in types {
            ok &= app.run(c);
        }
        if opened {
            app.session.end_group();
        }
        // The template is the project's starting state, not an undo step
        // (Revit: a new project has nothing to undo).
        app.session.clear_history();
        if !ok {
            app.say(
                format!("The {} template was only partly applied", t.label()),
                true,
            );
        }
    }
    app.interaction.selection_mut().clear();
    app.saved = app.session.doc().clone();
    app.active_level = app.doc().levels().first().map(|e| e.id);
    app.suggest_level_name();
    if let Some((workspace, tab)) = t.opens_in() {
        app.workspace = workspace;
        app.ribbon.tab = tab;
    }
    if t == ProjectTemplate::Massing && app.settings.orbit_style != OrbitStyle::SketchUp {
        app.settings.orbit_style = OrbitStyle::SketchUp;
        if let Err(e) = app.settings.save() {
            crate::report::record(format!("settings not saved: {}", e.len()));
        }
    }
    app.say(
        format!("New project from the {} template", t.label()),
        false,
    );
}

// ------------------------------------------------------------ screen

/// "just now", "5 minutes ago", "yesterday", "3 months ago"… for a time
/// `then_ms` before `now_ms` (both ms since the Unix epoch).
pub fn relative_time(now_ms: u64, then_ms: u64) -> String {
    let s = now_ms.saturating_sub(then_ms) / 1000;
    let plural = |n: u64, unit: &str| {
        if n == 1 {
            format!("1 {unit} ago")
        } else {
            format!("{n} {unit}s ago")
        }
    };
    match s {
        0..=59 => "just now".into(),
        60..=3_599 => plural(s / 60, "minute"),
        3_600..=86_399 => plural(s / 3_600, "hour"),
        86_400..=172_799 => "yesterday".into(),
        172_800..=2_591_999 => plural(s / 86_400, "day"),
        2_592_000..=31_535_999 => plural(s / 2_592_000, "month"),
        _ => plural(s / 31_536_000, "year"),
    }
}

/// What the user picked on the Start screen this frame (applied after
/// drawing, so no borrow of the settings is held).
enum Action {
    Template(ProjectTemplate),
    Open,
    OpenRecent(PathBuf),
    Forget(PathBuf),
    ReturnToModel,
    ConnectAgent,
    Report,
}

/// Draw the Start screen filling `ui`.
pub fn start_screen(app: &mut FerroApp, ui: &mut egui::Ui) {
    let full = ui.max_rect();
    let v = ui.visuals().clone();
    let side_fill = if v.dark_mode {
        Color32::from_rgb(30, 32, 37)
    } else {
        Color32::from_rgb(236, 237, 240)
    };
    let main_fill = if v.dark_mode {
        Color32::from_rgb(40, 43, 49)
    } else {
        Color32::from_rgb(248, 248, 250)
    };
    let footer = Rect::from_min_max(Pos2::new(full.min.x, full.max.y - FOOTER_HEIGHT), full.max);
    let side = Rect::from_min_max(full.min, Pos2::new(full.min.x + SIDE_WIDTH, footer.min.y));
    let main = Rect::from_min_max(
        Pos2::new(side.max.x, full.min.y),
        Pos2::new(full.max.x, footer.min.y),
    );
    let p = ui.painter();
    p.rect_filled(main, 0.0, main_fill);
    p.rect_filled(side, 0.0, side_fill);
    p.rect_filled(footer, 0.0, side_fill);
    let line = v.widgets.noninteractive.bg_stroke;
    p.hline(full.x_range(), footer.min.y, line);
    p.vline(side.max.x, side.y_range(), line);

    let mut action = None;
    let mut child = |r: Rect, f: &mut dyn FnMut(&mut egui::Ui)| {
        ui.scope_builder(
            egui::UiBuilder::new()
                .max_rect(r)
                .layout(Layout::top_down(Align::Min)),
            |ui| {
                ui.set_clip_rect(r);
                f(ui)
            },
        );
    };
    child(side.shrink2(Vec2::new(24.0, 28.0)), &mut |ui| {
        if let Some(a) = sidebar(app, ui) {
            action = Some(a);
        }
    });
    child(main.shrink2(Vec2::new(36.0, 28.0)), &mut |ui| {
        if let Some(a) = main_area(app, ui) {
            action = Some(a);
        }
    });
    child(footer.shrink2(Vec2::new(16.0, 0.0)), &mut |ui| {
        if let Some(a) = footer_row(ui) {
            action = Some(a);
        }
    });

    match action {
        Some(Action::Template(t)) => new_from_template(app, t),
        Some(Action::Open) => app.open_dialog(),
        Some(Action::OpenRecent(p)) => {
            if app.confirm_discard() {
                app.open_path(p);
            }
        }
        Some(Action::Forget(p)) => {
            app.settings.recent_projects.retain(|r| r.path != p);
            if let Err(e) = app.settings.save() {
                app.say(format!("Could not save settings: {e}"), true);
            }
        }
        Some(Action::ReturnToModel) => app.show_start = false,
        Some(Action::ConnectAgent) => {
            app.show_start = false;
            crate::ui::ai::open(app);
        }
        Some(Action::Report) => app.report = Some(ReportDraft::new(String::new(), None)),
        None => {}
    }
}

/// Left column: logo, name, Open…, back to the model, connect an agent.
fn sidebar(app: &FerroApp, ui: &mut egui::Ui) -> Option<Action> {
    let mut action = None;
    ui.horizontal(|ui| {
        crate::logo::paint_logo(ui, 56.0);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.add_space(4.0);
            ui.label(RichText::new("Ferro").font(crate::theme::typography::display()));
            ui.label(RichText::new("BIM-grade 3D design").weak());
        });
    });
    ui.add_space(28.0);
    let w = ui.available_width();
    let has_model = app.path.is_some() || app.doc().elements().next().is_some();
    if has_model {
        let name = app
            .path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Untitled".into());
        if side_button(ui, w, Icon::ViewIso, "Return to model", &name, true).clicked() {
            action = Some(Action::ReturnToModel);
        }
        ui.add_space(4.0);
    }
    if side_button(ui, w, Icon::New, "New blank project", "Ctrl+N", !has_model).clicked() {
        action = Some(Action::Template(ProjectTemplate::Empty));
    }
    ui.add_space(4.0);
    if side_button(ui, w, Icon::Open, "Open…", "Ctrl+O", false).clicked() {
        action = Some(Action::Open);
    }
    ui.add_space(4.0);
    if side_button(ui, w, Icon::Ai, "Connect an AI…", "AI panel", false).clicked() {
        action = Some(Action::ConnectAgent);
    }
    ui.add_space(24.0);
    ui.label(
        RichText::new("TIPS")
            .font(crate::theme::typography::caption_strong())
            .weak(),
    );
    ui.add_space(2.0);
    for tip in [
        "Double-click an element to edit it or its type.",
        "Drag any panel tab to dock it anywhere.",
        "Ctrl+K opens the command palette.",
    ] {
        ui.label(
            RichText::new(tip)
                .font(crate::theme::typography::caption())
                .weak(),
        );
    }
    action
}

/// A full-width button of the left column: icon, label, hint at the right.
fn side_button(
    ui: &mut egui::Ui,
    width: f32,
    icon: Icon,
    label: &str,
    hint: &str,
    primary: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 36.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let v = ui.visuals();
    let (fill, fg) = if primary {
        let th = crate::theme::of(ui);
        let f = if resp.hovered() {
            th.primary_deep
        } else {
            th.accent
        };
        (f, th.on_accent)
    } else if resp.hovered() {
        (v.widgets.hovered.weak_bg_fill, v.strong_text_color())
    } else {
        (Color32::TRANSPARENT, v.text_color())
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(5), fill);
    let ir = Rect::from_center_size(
        Pos2::new(rect.min.x + 20.0, rect.center().y),
        Vec2::splat(20.0),
    );
    if primary {
        icons::paint_mono(p, ir, icon, fg);
    } else {
        icons::paint(p, ir, icon, fg);
    }
    p.text(
        Pos2::new(rect.min.x + 40.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        crate::theme::typography::heading(),
        fg,
    );
    p.text(
        Pos2::new(rect.max.x - 10.0, rect.center().y),
        Align2::RIGHT_CENTER,
        hint,
        crate::theme::typography::caption(),
        fg.gamma_multiply(0.6),
    );
    resp
}

/// Template cards, then the recent projects.
fn main_area(app: &FerroApp, ui: &mut egui::Ui) -> Option<Action> {
    let mut action = None;
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(s) = &app.status {
                if s.error && s.at.elapsed().as_secs() < 10 {
                    ui.label(RichText::new(&s.text).color(icons::RED));
                    ui.add_space(8.0);
                }
            }
            ui.label(crate::theme::typography::title_text("New from template"));
            ui.label(RichText::new("Each template sets up levels, materials and types.").weak());
            ui.add_space(12.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(14.0, 14.0);
                for t in ProjectTemplate::ALL {
                    if template_card(ui, t).clicked() {
                        action = Some(Action::Template(t));
                    }
                }
            });
            ui.add_space(30.0);
            ui.horizontal(|ui| {
                ui.label(crate::theme::typography::title_text("Recent projects"));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new("Open…").min_size(Vec2::new(84.0, 26.0)))
                        .on_hover_text("Open a project (Ctrl+O)")
                        .clicked()
                    {
                        action = Some(Action::Open);
                    }
                });
            });
            ui.add_space(8.0);
            if app.settings.recent_projects.is_empty() {
                ui.label(RichText::new("Projects you open or save appear here.").weak());
            }
            let now = crate::app::now_ms();
            for r in &app.settings.recent_projects {
                if let Some(a) = recent_row(ui, &r.path, &relative_time(now, r.opened_ms)) {
                    action = Some(a);
                }
            }
        });
    action
}

/// One template card: illustration, title, description.
fn template_card(ui: &mut egui::Ui, t: ProjectTemplate) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(CARD, Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(format!("New project from the {} template", t.label()));
    let v = ui.visuals();
    let hovered = resp.hovered();
    let card_fill = if v.dark_mode {
        Color32::from_rgb(50, 54, 61)
    } else {
        Color32::WHITE
    };
    let border = if hovered {
        Stroke::new(1.5, crate::theme::of(ui).accent)
    } else {
        v.widgets.noninteractive.bg_stroke
    };
    let p = ui.painter();
    p.rect(
        rect,
        CornerRadius::same(8),
        card_fill,
        border,
        StrokeKind::Inside,
    );
    let thumb = Rect::from_min_size(rect.min + Vec2::splat(6.0), Vec2::new(CARD.x - 12.0, 104.0));
    let thumb_fill = if v.dark_mode {
        Color32::from_rgb(36, 39, 45)
    } else {
        Color32::from_rgb(238, 240, 244)
    };
    p.rect_filled(thumb, CornerRadius::same(5), thumb_fill);
    let ink = if v.dark_mode {
        Color32::from_gray(185)
    } else {
        Color32::from_gray(90)
    };
    illustration(p, thumb, t, ink);
    p.text(
        Pos2::new(rect.min.x + 10.0, thumb.max.y + 10.0),
        Align2::LEFT_TOP,
        t.label(),
        crate::theme::typography::heading(),
        v.strong_text_color(),
    );
    let galley = p.layout(
        t.description().to_string(),
        crate::theme::typography::caption(),
        v.weak_text_color(),
        CARD.x - 20.0,
    );
    p.galley(
        Pos2::new(rect.min.x + 10.0, thumb.max.y + 30.0),
        galley,
        v.weak_text_color(),
    );
    resp
}

/// The small drawing on a template card.
fn illustration(p: &egui::Painter, r: Rect, t: ProjectTemplate, ink: Color32) {
    let brand = crate::theme::of_painter(p).accent;
    let sage = crate::theme::LOGO_LIGHT;
    let at = |x: f32, y: f32| Pos2::new(r.min.x + x * r.width(), r.min.y + y * r.height());
    let thin = Stroke::new(1.0, ink.gamma_multiply(0.5));
    let pen = Stroke::new(1.6, ink);
    let level = |y: f32, name: &str| {
        let a = at(0.08, y);
        let b = at(0.78, y);
        p.add(egui::Shape::dashed_line(&[a, b], thin, 4.0, 3.0));
        let head = at(0.84, y);
        p.circle_stroke(head, 3.5, Stroke::new(1.0, brand));
        p.text(
            head + Vec2::new(6.0, 0.0),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(8.0),
            ink.gamma_multiply(0.8),
        );
    };
    match t {
        ProjectTemplate::Architectural => {
            level(0.82, "0");
            level(0.52, "1");
            level(0.24, "R");
            // Elevation of a house: walls, gable, windows, door.
            let wall = Rect::from_min_max(at(0.22, 0.30), at(0.66, 0.82));
            p.rect_stroke(wall, 0.0, pen, StrokeKind::Middle);
            p.line_segment([at(0.18, 0.32), at(0.44, 0.10)], pen);
            p.line_segment([at(0.44, 0.10), at(0.70, 0.32)], pen);
            for (x, y) in [(0.28, 0.36), (0.50, 0.36), (0.28, 0.60)] {
                let w =
                    Rect::from_min_size(at(x, y), Vec2::new(r.width() * 0.10, r.height() * 0.12));
                p.rect_filled(w, 1.0, brand.gamma_multiply(0.85));
            }
            let door = Rect::from_min_max(at(0.50, 0.60), at(0.59, 0.82));
            p.rect_filled(door, 1.0, ink.gamma_multiply(0.7));
        }
        ProjectTemplate::Structural => {
            let ys = [0.86, 0.62, 0.38, 0.14];
            for (i, y) in ys.iter().enumerate() {
                level(*y, ["0", "1", "2", "R"][i]);
            }
            let xs = [0.18, 0.43, 0.68];
            for x in xs {
                p.line_segment([at(x, ys[0]), at(x, ys[3])], Stroke::new(3.0, ink));
            }
            for y in &ys[1..] {
                p.line_segment(
                    [at(xs[0] - 0.02, *y), at(xs[2] + 0.02, *y)],
                    Stroke::new(3.5, brand),
                );
            }
            // Bracing in one bay.
            p.line_segment([at(xs[0], ys[0]), at(xs[1], ys[1])], thin);
            p.line_segment([at(xs[1], ys[0]), at(xs[0], ys[1])], thin);
        }
        ProjectTemplate::Interior => {
            // Plan of a room: thick walls, a door swing, a sofa, a table.
            let wall = Stroke::new(4.0, ink);
            let (a, b, c, d) = (
                at(0.14, 0.14),
                at(0.86, 0.14),
                at(0.86, 0.86),
                at(0.14, 0.86),
            );
            p.add(egui::Shape::line(
                vec![at(0.38, 0.86), c, b, a, d, at(0.20, 0.86)],
                wall,
            ));
            let hinge = at(0.20, 0.86);
            let len = r.width() * 0.18;
            p.line_segment([hinge, hinge + Vec2::new(0.0, -len)], pen);
            let arc: Vec<Pos2> = (0..=12)
                .map(|i| {
                    let a = std::f32::consts::FRAC_PI_2 * i as f32 / 12.0;
                    hinge + Vec2::new(a.sin() * len, -a.cos() * len)
                })
                .collect();
            p.add(egui::Shape::line(arc, thin));
            let sofa = Rect::from_min_max(at(0.50, 0.22), at(0.80, 0.36));
            p.rect_filled(sofa, 3.0, brand.gamma_multiply(0.85));
            let table = Rect::from_center_size(
                at(0.62, 0.56),
                Vec2::new(r.width() * 0.16, r.height() * 0.14),
            );
            p.rect_stroke(table, 2.0, pen, StrokeKind::Middle);
            p.circle_stroke(at(0.30, 0.40), r.height() * 0.07, thin);
        }
        ProjectTemplate::Massing => {
            // An isometric block being pushed up.
            let c = at(0.5, 0.74);
            let (w, h) = (r.width() * 0.22, r.height() * 0.13);
            let up = Vec2::new(0.0, -r.height() * 0.30);
            let base = [
                c + Vec2::new(0.0, h),
                c + Vec2::new(w, 0.0),
                c + Vec2::new(0.0, -h),
                c + Vec2::new(-w, 0.0),
            ];
            let left = vec![base[3], base[0], base[0] + up, base[3] + up];
            let right = vec![base[0], base[1], base[1] + up, base[0] + up];
            let top: Vec<Pos2> = base.iter().map(|q| *q + up).collect();
            p.add(egui::Shape::convex_polygon(left, sage.deep, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(right, sage.ink, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(top, sage.soft, pen));
            // Push/Pull arrow above the far corner of the top face.
            let from = c + up + Vec2::new(0.0, -h - 3.0);
            p.arrow(
                from,
                Vec2::new(0.0, -r.height() * 0.20),
                Stroke::new(1.8, ink),
            );
        }
        ProjectTemplate::Empty => {
            let box_ =
                Rect::from_center_size(r.center(), Vec2::new(r.width() * 0.5, r.height() * 0.6));
            let pts = [
                box_.left_top(),
                box_.right_top(),
                box_.right_bottom(),
                box_.left_bottom(),
                box_.left_top(),
            ];
            p.add(egui::Shape::dashed_line(&pts, thin, 5.0, 4.0));
            let c = r.center();
            p.line_segment(
                [c - Vec2::new(10.0, 0.0), c + Vec2::new(10.0, 0.0)],
                Stroke::new(2.0, brand),
            );
            p.line_segment(
                [c - Vec2::new(0.0, 10.0), c + Vec2::new(0.0, 10.0)],
                Stroke::new(2.0, brand),
            );
        }
    }
}

/// One recent project: file name, folder, time; × forgets it. A missing
/// file is greyed out and cannot be opened.
fn recent_row(ui: &mut egui::Ui, path: &std::path::Path, when: &str) -> Option<Action> {
    let missing = !path.exists();
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), Sense::click());
    let v = ui.visuals().clone();
    let close = Rect::from_center_size(
        Pos2::new(rect.max.x - 18.0, rect.center().y),
        Vec2::splat(20.0),
    );
    let close_resp = ui
        .interact(close, resp.id.with("forget"), Sense::click())
        .on_hover_text("Remove from the list");
    let hovered = resp.hovered() || close_resp.hovered();
    let resp = if missing {
        resp.on_hover_text(format!("Not found: {}", path.display()))
    } else {
        resp.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(path.display().to_string())
    };
    let p = ui.painter();
    if hovered {
        p.rect_filled(rect, CornerRadius::same(5), v.widgets.hovered.weak_bg_fill);
    }
    let alpha = if missing { 0.45 } else { 1.0 };
    let ir = Rect::from_center_size(
        Pos2::new(rect.min.x + 22.0, rect.center().y),
        Vec2::splat(26.0),
    );
    let mut faded = p.clone();
    faded.multiply_opacity(alpha);
    crate::logo::paint_logo_in(&faded, ir);
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    let folder = path.parent().map(short_folder).unwrap_or_default();
    let x = rect.min.x + 46.0;
    p.text(
        Pos2::new(x, rect.center().y - 8.0),
        Align2::LEFT_CENTER,
        &name,
        crate::theme::typography::heading(),
        v.strong_text_color().gamma_multiply(alpha),
    );
    let sub = if missing {
        format!("{folder}  (missing)")
    } else {
        folder
    };
    p.text(
        Pos2::new(x, rect.center().y + 9.0),
        Align2::LEFT_CENTER,
        sub,
        crate::theme::typography::caption(),
        v.weak_text_color().gamma_multiply(alpha),
    );
    p.text(
        Pos2::new(close.min.x - 12.0, rect.center().y),
        Align2::RIGHT_CENTER,
        when,
        crate::theme::typography::caption(),
        v.weak_text_color().gamma_multiply(alpha),
    );
    if hovered || missing {
        let c = close.center();
        let col = if close_resp.hovered() {
            icons::RED
        } else {
            v.weak_text_color()
        };
        let k = 4.5;
        p.line_segment(
            [c - Vec2::splat(k), c + Vec2::splat(k)],
            Stroke::new(1.5, col),
        );
        p.line_segment(
            [c + Vec2::new(-k, k), c + Vec2::new(k, -k)],
            Stroke::new(1.5, col),
        );
    }
    if close_resp.clicked() {
        return Some(Action::Forget(path.to_path_buf()));
    }
    if resp.clicked() && !missing {
        return Some(Action::OpenRecent(path.to_path_buf()));
    }
    None
}

/// `dir` for display, with the home folder shown as `~`.
fn short_folder(dir: &std::path::Path) -> String {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    match home.and_then(|h| dir.strip_prefix(h).ok().map(|r| r.to_path_buf())) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => dir.display().to_string(),
    }
}

/// Version, licence and links.
fn footer_row(ui: &mut egui::Ui) -> Option<Action> {
    let mut action = None;
    ui.horizontal_centered(|ui| {
        ui.label(
            RichText::new(format!(
                "Ferro {} · MPL-2.0 · open source",
                env!("CARGO_PKG_VERSION")
            ))
            .font(crate::theme::typography::caption())
            .weak(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui.small_button("Report a problem…").clicked() {
                action = Some(Action::Report);
            }
            ui.hyperlink_to(
                RichText::new("Documentation").font(crate::theme::typography::caption()),
                DOCS_URL,
            );
            ui.hyperlink_to(
                RichText::new("GitHub").font(crate::theme::typography::caption()),
                REPO_URL,
            );
        });
    });
    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_times() {
        let m = 60_000;
        assert_eq!(relative_time(1_000, 5_000), "just now"); // clock skew
        assert_eq!(relative_time(59_000, 0), "just now");
        assert_eq!(relative_time(m, 0), "1 minute ago");
        assert_eq!(relative_time(5 * m, 0), "5 minutes ago");
        assert_eq!(relative_time(60 * m, 0), "1 hour ago");
        assert_eq!(relative_time(24 * 60 * m, 0), "yesterday");
        assert_eq!(relative_time(3 * 24 * 60 * m, 0), "3 days ago");
        assert_eq!(relative_time(40 * 24 * 60 * m, 0), "1 month ago");
        assert_eq!(relative_time(800 * 24 * 60 * m, 0), "2 years ago");
    }

    /// Every template's recipe runs on a fresh document through commands
    /// (no failures) and leaves the expected levels and types.
    #[test]
    fn templates_apply_through_commands() {
        use ferro_core::ops::ExecContext;
        for t in ProjectTemplate::ALL {
            let mut s = ferro_core::Session::new(Document::new("t"), Box::new(ferro_io::SystemIds));
            let ctx = ExecContext::user();
            for c in t.first_commands() {
                assert!(s.execute(c, &ctx).is_ok(), "{t:?}");
            }
            let types = {
                let doc = s.doc();
                t.type_commands(&|n| material_named(doc, n))
            };
            for c in types {
                assert!(s.execute(c, &ctx).is_ok(), "{t:?}");
            }
            let doc = s.doc();
            assert_eq!(doc.levels().len(), t.levels().len(), "{t:?}");
            let types = doc
                .elements()
                .filter(|e| matches!(e.body, ElementBody::WallType(_) | ElementBody::FloorType(_)))
                .count();
            match t {
                ProjectTemplate::Massing | ProjectTemplate::Empty => assert_eq!(types, 0),
                _ => assert!(types >= 3, "{t:?}"),
            }
        }
        // Architectural levels are Ground 0 / Level 1 3200 / Roof 6400.
        let lv = ProjectTemplate::Architectural.levels();
        assert_eq!(lv[1], ("Level 1", 3200.0, true));
        assert_eq!(lv[2], ("Roof", 6400.0, true));
    }

    /// Headless frames of the Start screen with recent projects (one
    /// missing), a project from a template, File → Home back to the Start
    /// screen, then a second template. Ignored like `ui_smoke`
    /// (starts Ferro Link, sets `FERRO_HOME`):
    /// `cargo test -p ferro-app start_screen_smoke -- --ignored`.
    #[test]
    #[ignore]
    fn start_screen_smoke() {
        use eframe::App as _;
        let home = std::env::temp_dir().join(format!("ferro-start-smoke-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        let mut frame = eframe::Frame::_new_kittest();
        let mut frames = |app: &mut FerroApp, n: usize| {
            for _ in 0..n {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear();
            }
        };
        let real = home.join("real.fro");
        let _ = std::fs::write(&real, b"");
        app.note_recent(&home.join("missing.fro"));
        app.note_recent(&real);
        assert!(app.show_start);
        frames(&mut app, 3);
        new_from_template(&mut app, ProjectTemplate::Architectural);
        assert!(!app.show_start);
        assert_eq!(app.doc().levels().len(), 3);
        assert!(!app.dirty());
        assert!(app.active_level.is_some());
        assert_eq!(app.ribbon.tab, RibbonTab::Architecture);
        frames(&mut app, 2);
        use crate::ui::registry::{self, MenuItem, FILE_MENU};
        assert!(matches!(FILE_MENU.first(), Some(MenuItem::Entry("home"))));
        let home_entry = registry::get("home").expect("registry entry `home`");
        assert!(home_entry.state(&app).enabled.is_ok());
        registry::invoke(&mut app, home_entry);
        assert!(app.show_start, "File → Home reopens the Start screen");
        assert_eq!(app.doc().levels().len(), 3, "Home keeps the project");
        assert!(!app.dirty());
        frames(&mut app, 2);
        assert!(app.show_start);
        new_from_template(&mut app, ProjectTemplate::Massing);
        assert!(app.doc().levels().is_empty());
        assert_eq!(app.ribbon.tab, RibbonTab::Massing);
        assert_eq!(app.settings.orbit_style, OrbitStyle::SketchUp);
        frames(&mut app, 2);
        let _ = std::fs::remove_dir_all(&home);
    }
}
