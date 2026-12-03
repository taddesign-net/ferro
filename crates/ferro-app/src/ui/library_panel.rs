//! The Library dock panel (ADR 0013 §12): the family library by category,
//! family and type, with search, previews and *Update available*. A click
//! loads the family unless the project has it, then starts placement
//! through [`FerroApp::start_family_placement`].

use crate::app::FerroApp;
use base64::Engine as _;
use eframe::egui::{self, Pos2, RichText, Stroke, Vec2};
use ferro_core::model::family::{FamilyHost, FamilyPackage};
use ferro_core::model::{Category, Document, ElementBody};
use ferro_core::{AnyCommand, ElementId};
use ferro_io::{LibraryFamily, LibraryIndex, LibraryQuery};
use serde_json::json;
use std::collections::HashMap;

/// Thumbnail edge length of a family row, in points.
const THUMB: f32 = 48.0;

/// The panel's scanned index, filters and thumbnail cache.
#[derive(Default)]
pub struct LibraryPanel {
    /// Scanned on first show and on *Refresh*.
    index: Option<LibraryIndex>,
    /// The search box text.
    pub(crate) query: String,
    category: Option<Category>,
    thumbs: HashMap<String, Thumb>,
}

/// A family's picture: its preview PNG, else its edges.
enum Thumb {
    Image(egui::TextureHandle),
    Edges(Vec<[[f32; 2]; 2]>),
    Missing,
}

/// What a click in the panel asks for, applied after drawing.
enum Action {
    Place {
        id: String,
        type_name: Option<String>,
    },
    Update(String),
    Refresh,
}

impl LibraryPanel {
    /// The index, scanned from the library folders on first use.
    fn index(&mut self) -> &LibraryIndex {
        self.index
            .get_or_insert_with(|| ferro_io::scan_library(&ferro_io::library_sources()))
    }

    /// Forget the index and thumbnails; the next show scans again.
    pub fn refresh(&mut self) {
        self.index = None;
        self.thumbs.clear();
    }

    /// The families passing the search and category filter, marked against `doc`.
    pub fn rows(&mut self, doc: &Document) -> Vec<LibraryFamily> {
        let q = LibraryQuery {
            query: Some(self.query.trim().to_string()).filter(|s| !s.is_empty()),
            category: self.category,
            host: None,
        };
        ferro_io::list_library_families(self.index(), doc, &q)
    }

    /// The thumbnail of `f`, built once.
    fn thumb(&mut self, ctx: &egui::Context, f: &LibraryFamily) -> &Thumb {
        self.thumbs
            .entry(f.id.clone())
            .or_insert_with(|| preview_texture(ctx, f).unwrap_or_else(|| edges_of(&f.id)))
    }
}

/// The texture of `f`'s preview PNG data URL, if it decodes.
fn preview_texture(ctx: &egui::Context, f: &LibraryFamily) -> Option<Thumb> {
    let data = f.preview.as_deref()?.split_once("base64,")?.1;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data.trim())
        .ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    Some(Thumb::Image(ctx.load_texture(
        format!("library_preview_{}", f.id),
        color,
        egui::TextureOptions::LINEAR,
    )))
}

/// The library family with this id, read from the library folders.
fn package_of(id: &str) -> Option<FamilyPackage> {
    let args = ferro_io::resolve_load_family(&json!({ "library": id }), &ferro_io::library_roots())
        .ok()?;
    serde_json::from_value(args.get("family")?.clone()).ok()
}

/// The edge thumbnail of the library family `id`.
fn edges_of(id: &str) -> Thumb {
    match package_of(id).map(|p| super::manage_windows::thumbnail(&p)) {
        Some(e) if !e.is_empty() => Thumb::Edges(e),
        _ => Thumb::Missing,
    }
}

/// The `load_family` command for the library family `id` (also a reload).
pub fn load_command(id: &str) -> Result<AnyCommand, String> {
    let args = ferro_io::resolve_load_family(&json!({ "library": id }), &ferro_io::library_roots())
        .map_err(|e| e.message)?;
    AnyCommand::from_tool("load_family", &args).map_err(|e| e.to_string())
}

/// The project's family with library `uid`, if loaded.
fn project_family(doc: &Document, uid: ferro_core::model::Uid) -> Option<ElementId> {
    doc.elements()
        .find(|e| e.as_family().is_some_and(|f| f.family.uid == uid))
        .map(|e| e.id)
}

/// The type named `name` of the project family `family`, else its first.
fn family_type(doc: &Document, family: ElementId, name: Option<&str>) -> Option<ElementId> {
    let types = ferro_core::model::family_type::types_of(doc, family);
    name.and_then(|n| types.iter().find(|t| t.label() == n))
        .or_else(|| types.first())
        .map(|t| t.id)
}

/// Draw the panel.
pub fn library_panel(app: &mut FerroApp, ui: &mut egui::Ui) {
    let mut action = None;
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::singleline(&mut app.library.query)
                .hint_text("Search families")
                .desired_width((ui.available_width() - 70.0).max(80.0)),
        );
        super::drawn::note(ui, "library:search", "Search families", r.rect);
        if ui
            .button("Refresh")
            .on_hover_text("Scan the library folders again")
            .clicked()
        {
            action = Some(Action::Refresh);
        }
    });
    let all = app.library.rows(app.session.doc());
    let filtering = !app.library.query.trim().is_empty() || app.library.category.is_some();
    let mut cats: Vec<Category> = Vec::new();
    for f in app.library.index().families.iter().map(|f| f.category) {
        if !cats.contains(&f) {
            cats.push(f);
        }
    }
    cats.sort_by_key(|c| super::category_label(*c));
    let shown = app
        .library
        .category
        .map_or_else(|| "All categories".to_string(), super::category_label);
    egui::ComboBox::from_id_salt("library_category")
        .selected_text(shown)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut app.library.category, None, "All categories");
            for c in cats {
                ui.selectable_value(&mut app.library.category, Some(c), super::category_label(c));
            }
        });
    ui.separator();
    let u = app.doc().project().settings.units.clone();
    let ink = ui.visuals().text_color();
    let card = ui.visuals().extreme_bg_color;
    let accent = crate::theme::of(ui).accent;
    egui::ScrollArea::vertical()
        .id_salt("library_scroll")
        .auto_shrink(false)
        .show(ui, |ui| {
            if all.is_empty() {
                ui.label(RichText::new("No families match").weak());
            }
            let mut i = 0;
            while i < all.len() {
                let cat = all[i].category;
                let n = all[i..].iter().take_while(|f| f.category == cat).count();
                let group = &all[i..i + n];
                i += n;
                egui::CollapsingHeader::new(format!("{} ({n})", super::category_label(cat)))
                    .id_salt(("library_cat", super::category_label(cat)))
                    .default_open(false)
                    .open(filtering.then_some(true))
                    .show(ui, |ui| {
                        for f in group {
                            if let Some(a) = family_row(app, ui, f, &u, ink, card, accent) {
                                action = Some(a);
                            }
                        }
                    });
            }
            let failures = app.library.index().failures.len();
            if failures > 0 {
                let list = app
                    .library
                    .index()
                    .failures
                    .iter()
                    .map(|x| format!("{}: {}", x.path, x.message))
                    .collect::<Vec<_>>()
                    .join("\n");
                ui.label(RichText::new(format!("{failures} library file(s) skipped")).weak())
                    .on_hover_text(list);
            }
        });
    match action {
        Some(Action::Place { id, type_name }) => app.place_from_library(&id, type_name.as_deref()),
        Some(Action::Update(id)) => {
            app.load_library_family(&id);
        }
        Some(Action::Refresh) => app.library.refresh(),
        None => {}
    }
}

/// One family: thumbnail, name, source and badges, then its types.
fn family_row(
    app: &mut FerroApp,
    ui: &mut egui::Ui,
    f: &LibraryFamily,
    u: &ferro_core::model::project_settings::ProjectUnits,
    ink: egui::Color32,
    card: egui::Color32,
    accent: egui::Color32,
) -> Option<Action> {
    let mut action = None;
    let place_tip = "Click to place (the family loads into the project first if needed)";
    ui.horizontal(|ui| {
        let (rect, thumb) = ui.allocate_exact_size(Vec2::splat(THUMB), egui::Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, card);
        let inner = rect.shrink(5.0);
        match app.library.thumb(ui.ctx(), f) {
            Thumb::Image(t) => {
                painter.image(
                    t.id(),
                    inner,
                    egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    egui::Color32::WHITE,
                );
            }
            Thumb::Edges(edges) => {
                let at = |q: [f32; 2]| {
                    Pos2::new(
                        inner.min.x + q[0] * inner.width(),
                        inner.min.y + q[1] * inner.height(),
                    )
                };
                for [a, b] in edges {
                    painter.line_segment([at(*a), at(*b)], Stroke::new(1.0, ink));
                }
            }
            Thumb::Missing => {
                super::icons::paint(&painter, inner, super::icons::Icon::FamilyPlace, ink);
            }
        }
        if thumb.on_hover_text(place_tip).clicked() {
            action = Some(Action::Place {
                id: f.id.clone(),
                type_name: None,
            });
        }
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                let name = ui
                    .add(egui::Button::new(RichText::new(&f.name).font(crate::theme::typography::strong())).frame(false))
                    .on_hover_text(place_tip);
                super::drawn::note(ui, &format!("library:{}", f.id), &f.name, name.rect);
                if name.clicked() {
                    action = Some(Action::Place {
                        id: f.id.clone(),
                        type_name: None,
                    });
                }
                if f.update_available {
                    let b = ui
                        .button(RichText::new("Update available").color(accent))
                        .on_hover_text(format!(
                            "The library has version {}, the project {}: click to reload it (the project's type values stay)",
                            f.version,
                            f.project_version.unwrap_or(0)
                        ));
                    super::drawn::note(ui, &format!("library_update:{}", f.id), "Update available", b.rect);
                    if b.clicked() {
                        action = Some(Action::Update(f.id.clone()));
                    }
                } else if f.project_version.is_some() {
                    ui.label(RichText::new("In project").weak());
                }
            });
            let source = match f.source {
                ferro_io::LibrarySource::Bundled => "Bundled",
                ferro_io::LibrarySource::User => "Your families",
            };
            let pack = f.pack.as_deref().unwrap_or("");
            ui.label(
                RichText::new(if pack.is_empty() {
                    format!("{source} · hosted by {}", host_label(f.host))
                } else {
                    format!("{source} · {pack} · hosted by {}", host_label(f.host))
                })
                .weak(),
            );
            if f.types.len() > 1 {
                ui.horizontal_wrapped(|ui| {
                    for t in &f.types {
                        let size = match (t.width, t.height) {
                            (Some(w), Some(h)) => format!(" {}", crate::units::lengths(u, &[w, h])),
                            (Some(w), None) => format!(" {}", crate::units::length(u, w)),
                            _ => String::new(),
                        };
                        if ui
                            .small_button(format!("{}{size}", t.name))
                            .on_hover_text("Place this type")
                            .clicked()
                        {
                            action = Some(Action::Place {
                                id: f.id.clone(),
                                type_name: Some(t.name.clone()),
                            });
                        }
                    }
                });
            }
        });
    });
    action
}

/// What hosts a family, in UI words.
fn host_label(h: FamilyHost) -> &'static str {
    match h {
        FamilyHost::Level => "a level",
        FamilyHost::WorkPlane => "a work plane",
        FamilyHost::Face => "a face",
        FamilyHost::Wall => "a wall",
        FamilyHost::Floor => "a floor",
        FamilyHost::Ceiling => "a ceiling",
        FamilyHost::Roof => "a roof",
    }
}

impl FerroApp {
    /// Load or reload the library family `id` (one undo step); `false` and a
    /// message when it cannot be read or loaded.
    pub(crate) fn load_library_family(&mut self, id: &str) -> bool {
        match load_command(id) {
            Ok(cmd) => self.run(cmd),
            Err(e) => {
                self.say(format!("Could not load {id}: {e}"), true);
                false
            }
        }
    }

    /// Place the library family `id`: the project's family when it has one
    /// (ADR 0013 §12 precedence), else loaded first; then placement of
    /// `type_name`, else the family's first type.
    pub(crate) fn place_from_library(&mut self, id: &str, type_name: Option<&str>) {
        let Some(uid) = self
            .library
            .index()
            .families
            .iter()
            .find(|f| f.id == id)
            .map(|f| f.uid)
        else {
            return;
        };
        if project_family(self.session.doc(), uid).is_none() && !self.load_library_family(id) {
            return;
        }
        let doc = self.session.doc();
        let Some(t) = project_family(doc, uid).and_then(|f| family_type(doc, f, type_name)) else {
            self.say("The family has no type to place", true);
            return;
        };
        self.start_family_placement(t);
    }

    /// Start placing instances of `family_type`. The family placement tool
    /// (M7-7.3.13.1) takes over here; until then one instance is placed in
    /// the first wall on the active level, else any wall (wall-hosted), or at the active
    /// level's origin, and selected so it can be moved.
    pub(crate) fn start_family_placement(&mut self, family_type: ElementId) {
        let doc = self.session.doc();
        let Some(fam) = doc
            .get(family_type)
            .and_then(|t| ferro_core::model::family_type::family_of(doc, t))
            .and_then(|f| doc.get(f))
        else {
            return;
        };
        let Some((name, host)) = fam
            .as_family()
            .map(|f| (f.family.name.clone(), f.family.host))
        else {
            return;
        };
        let level = self.active_level;
        let (point, host_arg) = match host {
            FamilyHost::Wall => {
                let mid = |on_level: bool| {
                    doc.elements().find_map(|w| {
                        let wl = w.as_wall().filter(|_| !on_level || w.level_id == level)?;
                        let lay = ferro_core::model::generate::wall_layout(doc, w, wl).ok()?;
                        let (s, d, _) = lay.frame()?;
                        Some((w.id, s + d * (lay.length() * 0.5)))
                    })
                };
                let wall = mid(true).or_else(|| mid(false));
                let Some((w, m)) = wall else {
                    self.say(format!("{name} goes in a wall: draw a wall first"), true);
                    return;
                };
                ([m.x, m.y, 0.0], Some(json!({ "element": w })))
            }
            FamilyHost::Level | FamilyHost::WorkPlane => ([0.0, 0.0, 0.0], None),
            other => {
                self.say(
                    format!(
                        "{name} is hosted by {}: pick the host with the placement tool",
                        host_label(other)
                    ),
                    true,
                );
                return;
            }
        };
        let mut args = json!({ "type": family_type, "point": point });
        if let Some(h) = host_arg {
            args["host"] = h;
        } else if let Some(l) = level {
            args["level"] = json!(l);
        }
        let Ok(cmd) = AnyCommand::from_tool("place_family_instance", &args) else {
            return;
        };
        let before: std::collections::HashSet<ElementId> =
            self.session.doc().elements().map(|e| e.id).collect();
        if !self.run(cmd) {
            return;
        }
        let placed: Vec<ElementId> = self
            .session
            .doc()
            .elements()
            .filter(|e| !before.contains(&e.id) && matches!(e.body, ElementBody::FamilyInstance(_)))
            .map(|e| e.id)
            .collect();
        if !placed.is_empty() {
            self.selection.clear();
            self.selection.extend(placed);
            self.say(format!("Placed {name}: move it where you want it"), false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn door(rows: &[LibraryFamily]) -> &LibraryFamily {
        rows.iter()
            .find(|f| f.id == "standard/doors/basic_door")
            .expect("the bundled Basic Door")
    }

    #[test]
    fn the_panel_lists_the_bundled_library_by_category_and_filters() {
        let mut p = LibraryPanel::default();
        let doc = Document::new("t");
        let rows = p.rows(&doc);
        assert_eq!(door(&rows).category, Category::Doors);
        assert!(rows.iter().any(|f| f.category == Category::Windows));
        assert!(rows
            .windows(2)
            .all(|w| format!("{:?}", w[0].category) <= format!("{:?}", w[1].category)));
        p.query = "basic door".into();
        let rows = p.rows(&doc);
        assert!(!rows.is_empty() && rows.iter().all(|f| f.name.to_lowercase().contains("door")));
        p.query.clear();
        p.category = Some(Category::Windows);
        assert!(p.rows(&doc).iter().all(|f| f.category == Category::Windows));
    }

    #[test]
    fn a_bundled_family_has_an_edge_thumbnail() {
        assert!(matches!(edges_of("standard/doors/basic_door"), Thumb::Edges(e) if e.len() >= 12));
        assert!(matches!(edges_of("standard/nope/missing"), Thumb::Missing));
    }
}
