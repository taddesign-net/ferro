//! Double-click editing (ADR 0010 §8 and amendment §6, Revit Edit Group):
//! Form editing, Type editing and element editing (glossary), the Type
//! panel, the viewport banner and the ghosting hook.
//!
//! - A double-click on a Form enters *Form editing* (drawing tools draw
//!   into it, the rest of the model is faded, SketchUp group editing).
//! - A double-click on a typed element (a wall or floor, parametric or a
//!   Form of that category) enters *Type editing*: the Type panel lists
//!   every type of the category as cards with an instance count and a
//!   layer swatch, the edited type's instances are highlighted and every
//!   other element is ghosted.
//! - A double-click on any other element (a door, a window, an untyped
//!   wall…) enters *element editing*: it stays selected with its grips,
//!   everything else is ghosted.
//!
//! While editing only the edited element (or the type's instances) can be
//! picked. The banner's Finish (FE, Enter) leaves; Cancel (Esc) also
//! undoes every step made since editing started.
//!
//! Every change is a command run through `FerroApp::run`:
//! `set_wall_type` / `set_floor_type` (rename, layers; the type keeps its
//! id and uid, ADR 0018), `set_parameter`, `set_element_type`,
//! `create_wall_type` / `create_floor_type` (Duplicate).

use crate::app::FerroApp;
use crate::ui::dock::{open_panel, DockPanel};
use crate::ui::icons;
use crate::units;
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Sense, Stroke, Vec2};
use ferro_core::model::bim::{CompoundLayer, CompoundStructure, LayerFunction};
use ferro_core::model::{keys, Category, Document, Element, ElementBody};
use ferro_core::ops::bim_commands::{
    CreateFloorType, CreateWallType, SetElementType, SetFloorType, SetWallType,
};
use ferro_core::ops::commands::{AnyCommand, SetParameter};
use ferro_core::{ElementId, ParamValue};
use std::collections::{HashMap, HashSet};

/// Opacity of elements ghosted during Type editing.
pub const GHOST_TYPE: f32 = 0.15;
/// Opacity of the rest of the model during Form editing (faded, as in
/// SketchUp group editing).
pub const GHOST_FORM: f32 = 0.35;

/// What a double-click is editing (`app.editing`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditState {
    /// A Form is edited in place: faces / edges / corners pick, drawing
    /// tools draw into it (SketchUp group editing).
    Form(ElementId),
    /// A `FamilyType` is edited: its instances highlighted, the rest
    /// ghosted, the Type panel lists the category's types.
    Type {
        /// Category of the edited type's instances (walls, floors, …).
        category: Category,
        /// The edited type element.
        type_id: ElementId,
    },
    /// Any other element edited in place: selected with its grips, the
    /// rest ghosted.
    Element(ElementId),
}

// ------------------------------------------------------------ pure helpers

/// Categories whose elements have types today (system family types,
/// D-70). Doors and windows have none yet.
pub const TYPED_CATEGORIES: [Category; 2] = [Category::Walls, Category::Floors];

/// Whether `e` is a type of `category` (a wall type for walls, a floor
/// type for floors).
pub fn is_type_of(e: &Element, category: Category) -> bool {
    matches!(
        (category, &e.body),
        (Category::Walls, ElementBody::WallType(_)) | (Category::Floors, ElementBody::FloorType(_))
    )
}

/// The category whose types `e` is one of, if `e` is a type.
pub fn type_category(e: &Element) -> Option<Category> {
    TYPED_CATEGORIES.into_iter().find(|c| is_type_of(e, *c))
}

/// Whether `e` can take a type of `category` (`set_element_type`): a
/// parametric wall / floor, or a Form classified as that category.
pub fn takes_type_of(e: &Element, category: Category) -> bool {
    match (&e.body, category) {
        (ElementBody::Wall(_), Category::Walls) | (ElementBody::Floor(_), Category::Floors) => true,
        (ElementBody::Form(_), c) => e.category == c && TYPED_CATEGORIES.contains(&c),
        _ => false,
    }
}

/// The compound structure of a wall or floor type.
pub fn structure_of(e: &Element) -> Option<&CompoundStructure> {
    match &e.body {
        ElementBody::WallType(t) => Some(&t.structure),
        ElementBody::FloorType(t) => Some(&t.structure),
        _ => None,
    }
}

/// Every type of `category` in `doc`, sorted by name (then id).
pub fn types_of(doc: &Document, category: Category) -> Vec<ElementId> {
    let mut v: Vec<(String, ElementId)> = doc
        .elements()
        .filter(|e| is_type_of(e, category))
        .map(|e| (e.label().to_lowercase(), e.id))
        .collect();
    v.sort();
    v.into_iter().map(|(_, id)| id).collect()
}

/// The instances of type `type_id`: elements (not definitions) whose
/// `type_id` is it, sorted by id.
pub fn instances_of(doc: &Document, type_id: ElementId) -> Vec<ElementId> {
    let mut v: Vec<ElementId> = doc
        .elements()
        .filter(|e| e.type_id == Some(type_id) && !e.is_definition())
        .map(|e| e.id)
        .collect();
    v.sort();
    v
}

/// Number of instances of every type that has at least one, in one pass.
pub fn instance_counts(doc: &Document) -> HashMap<ElementId, usize> {
    let mut m = HashMap::new();
    for e in doc.elements().filter(|e| !e.is_definition()) {
        if let Some(t) = e.type_id {
            *m.entry(t).or_insert(0) += 1;
        }
    }
    m
}

/// Double-click: Form editing for a Form, Element editing for any other
/// element with geometry (ADR 0030 amendment 1 §1), Type editing for a
/// type or a typed element without geometry. *Edit Type* opens Type
/// editing ([`type_target`]).
pub fn edit_target(doc: &Document, element: ElementId) -> Option<EditState> {
    let e = doc.get(element)?;
    if e.as_form().is_some() || type_category(e).is_some() {
        return typed_target(doc, element);
    }
    if e.geometry().is_some() && !e.is_definition() {
        return Some(EditState::Element(element));
    }
    typed_target(doc, element)
}

/// The Type editing that *Edit Type* opens for `element`, if it is typed.
pub fn type_target(doc: &Document, element: ElementId) -> Option<EditState> {
    match typed_target(doc, element)? {
        t @ EditState::Type { .. } => Some(t),
        _ => None,
    }
}

/// Form or Type editing for `element`, if it is a Form or typed.
fn typed_target(doc: &Document, element: ElementId) -> Option<EditState> {
    let e = doc.get(element)?;
    if e.as_form().is_some() {
        return Some(EditState::Form(element));
    }
    if let Some(category) = type_category(e) {
        return Some(EditState::Type {
            category,
            type_id: element,
        });
    }
    let category = TYPED_CATEGORIES
        .into_iter()
        .find(|c| takes_type_of(e, *c))?;
    let type_id = e
        .type_id
        .filter(|t| doc.get(*t).is_some_and(|t| is_type_of(t, category)))?;
    Some(EditState::Type { category, type_id })
}

/// A type name of `category` not used yet: `base`, else `base 2`,
/// `base 3`, …
pub fn unique_type_name(doc: &Document, category: Category, base: &str) -> String {
    let taken: HashSet<String> = doc
        .elements()
        .filter(|e| is_type_of(e, category))
        .filter_map(|e| e.name.clone())
        .collect();
    if !taken.contains(base) {
        return base.to_string();
    }
    (2..)
        .map(|n| format!("{base} {n}"))
        .find(|n| !taken.contains(n))
        .unwrap_or_else(|| base.to_string())
}

/// The type of `category` named `name`, if any.
fn type_named(doc: &Document, category: Category, name: &str) -> Option<ElementId> {
    doc.elements()
        .find(|e| is_type_of(e, category) && e.name.as_deref() == Some(name))
        .map(|e| e.id)
}

/// `create_wall_type` / `create_floor_type` with explicit layers.
fn create_type_cmd(category: Category, name: String, layers: Vec<CompoundLayer>) -> AnyCommand {
    if category == Category::Floors {
        CreateFloorType {
            name,
            thickness: None,
            material: None,
            layers: Some(layers),
        }
        .into()
    } else {
        CreateWallType {
            name,
            thickness: None,
            material: None,
            layers: Some(layers),
        }
        .into()
    }
}

/// `set_wall_type` / `set_floor_type`: edit `type_id` in place (new name
/// and / or layers).
pub fn set_type_cmd(
    category: Category,
    type_id: ElementId,
    name: Option<String>,
    layers: Option<Vec<CompoundLayer>>,
) -> AnyCommand {
    if category == Category::Floors {
        SetFloorType {
            floor_type: type_id,
            name,
            thickness: None,
            material: None,
            layers,
        }
        .into()
    } else {
        SetWallType {
            wall_type: type_id,
            name,
            thickness: None,
            material: None,
            layers,
        }
        .into()
    }
}

/// Record `r` for the UI script driver under `id` (ADR 0023) and return it.
fn noted(ui: &egui::Ui, r: egui::Response, id: &str, label: &str) -> egui::Response {
    crate::ui::drawn::note(ui, id, label, r.rect);
    r
}

/// The singular noun before "types" ("Wall types", "Floor types").
fn type_noun(category: Category) -> String {
    match category {
        Category::Walls => "Wall".into(),
        Category::Floors => "Floor".into(),
        c => crate::ui::category_label(c),
    }
}

/// "now uses" for one element, "now use" for several.
fn uses(n: usize) -> &'static str {
    if n == 1 {
        "now uses"
    } else {
        "now use"
    }
}

fn plural(n: usize, one: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {one}s")
    }
}

// ------------------------------------------------------------ entering

/// The viewport calls this when `element` is double-clicked while no
/// command runs (the contextual tab's *Edit type / Edit Form* too). A Form
/// enters Form editing; a wall / floor (or a type) enters Type editing
/// with the element selected; anything else enters element editing.
pub fn on_double_click(app: &mut FerroApp, element: ElementId) {
    // A ghosted element cannot be picked while editing, so it cannot be
    // double-clicked into either (Revit Edit Group): editing it would
    // carry this edit's steps into the next one.
    if app.editing.is_some() && !editable(app, element) {
        app.say(
            "Finish (FE) or cancel (Esc) this edit before editing another element",
            false,
        );
        return;
    }
    if app.family_edit_entry(element) {
        return;
    }
    // A text note edits its text in place (ADR 0016 §9), not its type.
    if app.editing.is_none() && app.open_text_edit(element) {
        return;
    }
    let target = edit_target(app.doc(), element);
    if target.is_some() {
        app.end_command();
        app.begin_edit_history();
        app.section_grip.selected = false;
    }
    match target {
        Some(EditState::Form(e)) => {
            app.editing = Some(EditState::Form(e));
            app.sub_sel.clear();
            app.selection.clear();
            app.say(
                "Editing the Form: click faces, edges or corners; Move stretches them; FE or Enter finishes, Esc cancels",
                false,
            );
        }
        Some(EditState::Type { category, type_id }) => {
            enter_type(app, category, type_id);
            if app
                .doc()
                .get(element)
                .is_some_and(|e| e.type_id == Some(type_id))
            {
                app.selection = std::iter::once(element).collect();
            }
        }
        Some(EditState::Element(e)) => {
            app.editing = Some(EditState::Element(e));
            app.sub_sel.clear();
            app.selection = std::iter::once(e).collect();
            // Its grips and Properties edit it: show Properties, not a
            // Type panel left open by an earlier type edit.
            open_panel(app, DockPanel::Properties);
            let opening = app
                .doc()
                .get(e)
                .is_some_and(|x| matches!(x.body, ElementBody::Opening(_)));
            let name = edited_label(app, e);
            app.say(
                if opening {
                    format!("Editing {name}: grips and Properties act on it (doors and windows have no types yet); FE or Enter finishes, Esc cancels")
                } else {
                    format!("Editing {name}: grips and Properties act on it; FE or Enter finishes, Esc cancels")
                },
                false,
            );
        }
        None => {}
    }
}

/// Whether `element` may be picked while editing: the edited Form or
/// element, or an instance of the edited type. Anything when not editing.
pub fn editable(app: &FerroApp, element: ElementId) -> bool {
    match app.editing {
        None => true,
        Some(EditState::Form(f)) | Some(EditState::Element(f)) => element == f,
        Some(EditState::Type { type_id, .. }) => app
            .doc()
            .get(element)
            .is_some_and(|e| e.type_id == Some(type_id)),
    }
}

/// Leave editing and undo every step made since it started (the banner's
/// Cancel, Revit Edit Group *Cancel*). The undone steps stay on the redo
/// list.
pub fn cancel(app: &mut FerroApp) {
    let n = app.edit_steps();
    if n > 0 {
        // Unfinished input first, so undo goes straight to the steps.
        app.tool.cancel();
        crate::ui::handles::cancel(app);
        app.undo_steps(n);
    }
    leave(app);
    if n > 0 {
        app.say(
            format!(
                "Editing cancelled: {} undone ({} brings them back)",
                plural(n, "change"),
                crate::ui::registry::platform_shortcut("Ctrl+Shift+Z", cfg!(target_os = "macos"))
            ),
            false,
        );
    }
}

/// Enter (or switch) Type editing of `type_id` and focus the Type panel.
pub fn enter_type(app: &mut FerroApp, category: Category, type_id: ElementId) {
    let was = app.editing;
    app.begin_edit_history();
    app.editing = Some(EditState::Type { category, type_id });
    app.sub_sel.clear();
    open_panel(app, DockPanel::Type);
    if !matches!(was, Some(EditState::Type { .. })) {
        let name = app
            .doc()
            .get(type_id)
            .map(|e| e.label())
            .unwrap_or_default();
        app.say(
            format!("Editing type {name}: FE, Enter or Finish keeps the changes, Esc cancels"),
            false,
        );
    }
}

/// Leave editing, keeping the changes as one undo step named for the
/// edit ("Edit Form Box", "Edit type Generic 200", "Edit Door 1"; Revit
/// Edit Group *Finish*).
pub fn finish(app: &mut FerroApp) {
    let n = app.edit_steps();
    if n > 0 {
        let name = edit_step_name(app);
        app.session.assimilate(n, name);
    }
    leave(app);
}

/// The undo step name of the current edit.
fn edit_step_name(app: &FerroApp) -> String {
    let name = match app.editing {
        Some(EditState::Form(e)) | Some(EditState::Element(e)) => {
            format!("Edit {}", edited_label(app, e))
        }
        Some(EditState::Type { type_id, .. }) => {
            let t = app
                .doc()
                .get(type_id)
                .map(|e| e.label())
                .unwrap_or_default();
            format!("Edit type {t}")
        }
        None => "Edit".to_string(),
    };
    name.trim_end().to_string()
}

/// How the banner, messages and undo step name the edited element:
/// "Form Box" / "Form #12" for a Form, else its name or "Walls #6".
fn edited_label(app: &FerroApp, id: ElementId) -> String {
    let Some(e) = app.doc().get(id) else {
        return String::new();
    };
    let form = e.as_form().is_some() && app.converted_direct != Some(id);
    match &e.name {
        Some(n) if form => format!("Form {n}"),
        None if form => format!("Form {}", e.id),
        Some(n) => n.clone(),
        None => crate::ui::element_label(e),
    }
}

/// Leave editing without touching the undo steps (the edited element is
/// gone, a new document).
pub fn leave(app: &mut FerroApp) {
    app.editing = None;
    app.edit_base = Default::default();
    app.converted_direct = None;
    app.sub_sel.clear();
}

/// Drop a Type editing state whose type no longer exists (undo, delete).
fn validate(app: &mut FerroApp) {
    let gone = match app.editing {
        Some(EditState::Type { category, type_id }) => !app
            .doc()
            .get(type_id)
            .is_some_and(|e| is_type_of(e, category)),
        Some(EditState::Form(e)) | Some(EditState::Element(e)) => !app.doc().contains(e),
        None => false,
    };
    if gone {
        leave(app);
    }
}

// ------------------------------------------------------------ viewport

/// Opacity to draw `element` with while something is edited (`Some(a)`,
/// `a` in 0..1 = ghosted: translucent and desaturated), or `None` to draw
/// it normally. Consulted by the viewport only while `app.editing` is set.
///
/// Type editing: instances of the edited type and selected elements are
/// drawn normally, everything else at [`GHOST_TYPE`]. Form and element
/// editing: the edited element is drawn normally, the rest at
/// [`GHOST_FORM`].
pub fn ghost_alpha(app: &FerroApp, element: ElementId) -> Option<f32> {
    match app.editing? {
        EditState::Form(f) | EditState::Element(f) => (element != f).then_some(GHOST_FORM),
        EditState::Type { type_id, .. } => {
            let instance = app
                .doc()
                .get(element)
                .is_some_and(|e| e.type_id == Some(type_id));
            (!instance && !app.selection.contains(&element)).then_some(GHOST_TYPE)
        }
    }
}

/// Elements the viewport tints with the accent colour: during Type
/// editing the selection plus the edited type's instances; otherwise
/// `None` (the selection alone).
pub fn highlighted(app: &FerroApp) -> Option<HashSet<ElementId>> {
    let Some(EditState::Type { type_id, .. }) = app.editing else {
        return None;
    };
    let mut set = app.selection.clone();
    set.extend(instances_of(app.doc(), type_id));
    Some(set)
}

/// The edited element(s) to emphasise: the Form or element, or the selected instances in Type editing.
pub fn emphasized(app: &FerroApp) -> HashSet<ElementId> {
    match app.editing {
        None => HashSet::new(),
        Some(EditState::Form(e)) | Some(EditState::Element(e)) => std::iter::once(e).collect(),
        Some(EditState::Type { type_id, .. }) => app
            .selection
            .iter()
            .copied()
            .filter(|e| {
                app.doc()
                    .get(*e)
                    .is_some_and(|x| x.type_id == Some(type_id))
            })
            .collect(),
    }
}

/// The one edited parametric wall, floor, roof or ceiling that the banner's *Edit freely* would freeze.
pub fn free_target(app: &FerroApp) -> Option<ElementId> {
    let e = match app.editing? {
        EditState::Form(_) => return None,
        EditState::Element(e) => e,
        EditState::Type { .. } => {
            let picked = emphasized(app);
            if picked.len() != 1 {
                return None;
            }
            picked.into_iter().next()?
        }
    };
    let el = app.doc().get(e)?;
    (el.geometry_source() == Some(ferro_core::model::GeometrySource::Parametric)).then_some(e)
}

/// `Ok` when *Edit freely* can convert the element to Direct, otherwise
/// the reason it cannot (the refusal `set_geometry_source` would give).
pub fn edit_free_state(doc: &ferro_core::model::Document, e: ElementId) -> Result<(), String> {
    ferro_core::ops::geometry_source::can_convert_to_direct(doc, e).map_err(|f| {
        match (f.code.as_str(), doc.get(e)) {
            // The core message names the element by its key ("pipe_curves #21").
            ("ferro.model.no_geometry", Some(el)) => format!(
                "{} can't be edited freely",
                crate::ui::category_label(el.category)
            ),
            _ => f.message,
        }
    })
}

/// Tools whose first click on the edited parametric element converts it to Direct ([`auto_edit_freely`]).
pub fn edits_directly(k: crate::tools::ToolKind) -> bool {
    use crate::tools::ToolKind as K;
    matches!(
        k,
        K::Line
            | K::Rectangle
            | K::Circle
            | K::Arc
            | K::Polygon
            | K::Freehand
            | K::PushPull
            | K::Offset
            | K::Move
    )
}

/// Before the first click of a direct-edit tool on the edited parametric
/// element: [`edit_freely`] it (one undo step) so the click draws or pushes
/// on it as on a Form. Returns whether it converted.
pub fn auto_edit_freely(app: &mut FerroApp, snap: Option<ferro_snap::SnapResult>) -> bool {
    let Some(e) = free_target(app) else {
        return false;
    };
    if !edits_directly(app.tool.kind) || app.tool.is_active() {
        return false;
    }
    // Move converts only to move vertices, edges or faces (ADR 0030
    // amendment 1 §1); with nothing sub-selected it moves the element.
    if app.tool.kind == crate::tools::ToolKind::Move && app.sub_sel.is_empty() {
        return false;
    }
    if snap.and_then(|s| s.element) != Some(e) || edit_free_state(app.doc(), e).is_err() {
        return false;
    }
    let tool = app.tool.fresh();
    // The body keeps its ids when frozen: the sub-selection stays.
    let sub = app.sub_sel.clone();
    edit_freely(app, e);
    if app.editing_form() != Some(e) {
        return false;
    }
    app.sub_sel = sub;
    app.tool = tool;
    true
}

/// Banner *Edit freely*: `set_geometry_source` direct (D-76), then Form editing of the element.
pub fn edit_freely(app: &mut FerroApp, element: ElementId) {
    if app.family_edit_entry(element) {
        return;
    }
    // A family instance is edited as an element: its family is shared.
    if app
        .doc()
        .get(element)
        .is_some_and(|e| e.as_family_instance().is_some())
    {
        on_double_click(app, element);
        return;
    }
    let cmd = ferro_core::ops::geometry_source::SetGeometrySource {
        element,
        source: ferro_core::model::GeometrySource::Direct,
    };
    if app.run(cmd.into()) {
        app.editing = Some(EditState::Form(element));
        app.converted_direct = Some(element);
        app.selection.clear();
        app.sub_sel.clear();
        app.say(
            "Converted to Direct: draw on its faces, push / pull, move faces and edges; category, type and data stay; Properties › Make parametric reverts; FE finishes, Esc cancels",
            false,
        );
    }
}

/// The banner at the top centre of the viewport while something is
/// edited: "Editing type <name> — changes apply to N elements · Finish" or
/// "Editing Form <name> — Finish (Esc)". Its Finish button leaves.
pub fn banner(app: &mut FerroApp, ui: &mut egui::Ui, viewport_rect: egui::Rect) {
    let accent = crate::theme::of(ui).accent;
    validate(app);
    let text = match app.editing {
        None => return,
        Some(EditState::Form(e)) if app.converted_direct == Some(e) => format!(
            "Editing {}  —  Converted to Direct · Make parametric to revert  —",
            edited_label(app, e)
        ),
        Some(EditState::Form(e)) | Some(EditState::Element(e)) => {
            format!("Editing {}  —", edited_label(app, e))
        }
        Some(EditState::Type { type_id, .. }) => {
            let n = instances_of(app.doc(), type_id).len();
            format!(
                "Editing type {}  —  changes apply to {}  ·",
                app.doc()
                    .get(type_id)
                    .map(|x| x.label())
                    .unwrap_or_default(),
                plural(n, "element")
            )
        }
    };
    let button = "Finish (FE)";
    let cancel_label = "Cancel (Esc)";
    let free = free_target(app);
    let free_label = "Edit freely";
    let edit_type = match app.editing {
        Some(EditState::Element(e)) => type_target(app.doc(), e),
        _ => None,
    };
    let type_label = "Edit Type";
    let font = crate::theme::typography::heading();
    let text_w = ui
        .painter()
        .layout_no_wrap(text.clone(), font.clone(), Color32::WHITE)
        .size()
        .x;
    let button_w = ui
        .painter()
        .layout_no_wrap(button.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x
        + 30.0;
    let cancel_w = ui
        .painter()
        .layout_no_wrap(cancel_label.to_string(), font.clone(), Color32::WHITE)
        .size()
        .x
        + 18.0;
    let free_w = if free.is_some() {
        ui.painter()
            .layout_no_wrap(free_label.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
            + 24.0
    } else {
        0.0
    };
    let type_w = if edit_type.is_some() {
        ui.painter()
            .layout_no_wrap(type_label.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
            + 24.0
    } else {
        0.0
    };
    let size = Vec2::new(text_w + type_w + free_w + button_w + cancel_w + 48.0, 30.0);
    let top = viewport_rect.top() + 10.0;
    // Centred in the part left of the View Cube when it fits there.
    let left_of_cube =
        crate::ui::view_cube::cube_box(viewport_rect, &app.settings.view_cube).left() - 8.0;
    let cx = if left_of_cube - viewport_rect.left() >= size.x + 8.0 {
        (viewport_rect.left() + left_of_cube) / 2.0
    } else {
        viewport_rect.center().x
    };
    let rect = egui::Rect::from_min_size(egui::pos2(cx - size.x / 2.0, top), size)
        .intersect(viewport_rect.shrink(4.0));
    if rect.width() < 40.0 {
        return;
    }
    let painter = ui.painter_at(viewport_rect);
    let theme = crate::theme::of(ui);
    painter.rect(
        rect,
        CornerRadius::same(15),
        theme.primary_deep.gamma_multiply(0.95),
        Stroke::new(1.0, accent),
        egui::StrokeKind::Inside,
    );
    painter.text(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        egui::Align2::LEFT_CENTER,
        text,
        font.clone(),
        theme.on_accent,
    );
    let c_rect = egui::Rect::from_min_size(
        egui::pos2(rect.right() - cancel_w - 8.0, rect.top() + 4.0),
        Vec2::new(cancel_w, rect.height() - 8.0),
    );
    let b_rect = egui::Rect::from_min_size(
        egui::pos2(c_rect.left() - button_w - 6.0, rect.top() + 4.0),
        Vec2::new(button_w, rect.height() - 8.0),
    );
    let resp = ui
        .put(
            b_rect,
            egui::Button::new(
                RichText::new(format!("    {button}"))
                    .color(theme.on_accent)
                    .strong(),
            )
            .fill(accent)
            .corner_radius(CornerRadius::same(11)),
        )
        .on_hover_text("Leave editing and keep the changes (FE or Enter)");
    let resp = noted(ui, resp, "edit:finish", button);
    // A check mark drawn as lines (the UI font may lack the glyph).
    let c = egui::pos2(b_rect.left() + 13.0, b_rect.center().y);
    painter.line(
        vec![
            c + Vec2::new(-4.0, 0.0),
            c + Vec2::new(-1.0, 3.0),
            c + Vec2::new(5.0, -4.0),
        ],
        Stroke::new(2.0, theme.on_accent),
    );
    if resp.clicked() {
        finish(app);
    }
    let f_rect = egui::Rect::from_min_size(
        egui::pos2(b_rect.left() - free_w - 6.0, rect.top() + 4.0),
        Vec2::new(free_w, rect.height() - 8.0),
    );
    if let Some(EditState::Type { category, type_id }) = edit_type {
        let left = if free.is_some() {
            f_rect.left()
        } else {
            b_rect.left()
        };
        let t_rect = egui::Rect::from_min_size(
            egui::pos2(left - type_w - 6.0, rect.top() + 4.0),
            Vec2::new(type_w, rect.height() - 8.0),
        );
        let r = ui
            .put(
                t_rect,
                egui::Button::new(RichText::new(type_label).color(theme.on_accent))
                    .fill(theme.primary)
                    .corner_radius(CornerRadius::same(11)),
            )
            .on_hover_text("Edit this element's type: changes apply to every element of the type");
        let r = noted(ui, r, "edit:type", type_label);
        if r.clicked() {
            // The element edit ends first, as its own undo step, so its
            // changes are not merged into (or cancelled with) the type edit.
            finish(app);
            enter_type(app, category, type_id);
        }
    }
    if let Some(e) = free {
        let state = edit_free_state(app.doc(), e);
        let r = ui
            .add_enabled_ui(state.is_ok(), |ui| {
                ui.put(
                    f_rect,
                    egui::Button::new(RichText::new(free_label).color(theme.on_accent))
                        .fill(theme.primary)
                        .corner_radius(CornerRadius::same(11)),
                )
            })
            .inner
            .on_hover_text(
                "Freeze this element's shape and edit it like a Form: draw on its faces, push / pull, move faces and edges (category, type and data stay; Properties › Make parametric goes back)",
            )
            .on_disabled_hover_text(state.err().unwrap_or_default());
        let r = noted(ui, r, "edit:free", free_label);
        if r.clicked() {
            edit_freely(app, e);
        }
    }
    let cancel = ui
        .put(
            c_rect,
            egui::Button::new(RichText::new(cancel_label).color(theme.on_accent))
                .fill(theme.primary)
                .corner_radius(CornerRadius::same(11)),
        )
        .on_hover_text("Leave editing and undo the changes made while editing (Esc)");
    let cancel = noted(ui, cancel, "edit:cancel", cancel_label);
    if cancel.clicked() {
        self::cancel(app);
    }
}

/// Bottom of the banner drawn by [`banner`] in a viewport whose top is
/// `top`, or `top` when nothing is edited (the command prompt goes below).
pub fn banner_bottom(app: &FerroApp, top: f32) -> f32 {
    if app.editing.is_some() {
        top + 44.0
    } else {
        top
    }
}

// ------------------------------------------------------------ Type panel

/// Unapplied edits of one type's layers and name, kept in egui memory.
#[derive(Clone, Default)]
struct Draft {
    /// The structure the draft was started from (reset when it changes).
    base: Option<CompoundStructure>,
    layers: Vec<CompoundLayer>,
    /// Rename buffer while renaming.
    rename: Option<String>,
}

fn draft_id(type_id: ElementId) -> egui::Id {
    egui::Id::unique(("ferro_type_draft", type_id))
}

/// Browsed category when nothing is edited.
fn browse_id() -> egui::Id {
    egui::Id::unique("ferro_type_browse")
}

/// Draw the Type panel (the Type dock tab): the cards of every type of the
/// edited (or browsed) category; the edited type expanded with its data.
pub fn type_panel(app: &mut FerroApp, ui: &mut egui::Ui) {
    let accent = crate::theme::of(ui).accent;
    validate(app);
    let editing = match app.editing {
        Some(EditState::Type { category, type_id }) => Some((category, type_id)),
        _ => None,
    };
    let sel: Vec<ElementId> = app.selection.iter().copied().collect();
    if let Some(t) = editing
        .is_none()
        .then(|| crate::ui::routing_editor::target(app.doc(), &sel))
        .flatten()
    {
        egui::ScrollArea::vertical()
            .id_salt("ferro_routing_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                crate::ui::routing_editor::routing_editor(app, ui, t)
            });
        return;
    }
    let category = match editing {
        Some((c, _)) => c,
        None => ui
            .ctx()
            .data(|d| d.get_temp::<Category>(browse_id()))
            .unwrap_or(Category::Walls),
    };
    // Header (the panel template), then the category chips.
    let title = match editing {
        Some(_) => format!("Editing {} types", type_noun(category)),
        None => "Types".to_string(),
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(crate::theme::typography::heading()));
        if editing.is_some() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add(
                        egui::Button::new(RichText::new("Finish").color(Color32::WHITE))
                            .fill(accent),
                    )
                    .on_hover_text("Leave type editing and keep the changes (FE or Enter)")
                    .clicked()
                {
                    finish(app);
                }
            });
        }
    });
    crate::ui::panel::hairline(ui);
    if editing.is_none() {
        crate::ui::panel::toolbar(ui, |ui| {
            for c in TYPED_CATEGORIES {
                let label = crate::ui::category_label(c);
                let r = ui.selectable_label(c == category, &label);
                if noted(ui, r, &format!("types:{c}"), &label).clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(browse_id(), c));
                }
            }
        });
        ui.label(crate::theme::typography::caption_text(
            "Double-click a wall or floor (or click a card) to edit its type. \
             Doors and windows have no types yet.",
        ));
        ui.add_space(crate::theme::spacing::GAP_Y);
    }

    let types = types_of(app.doc(), category);
    let counts = instance_counts(app.doc());
    if types.is_empty() {
        crate::ui::panel::empty(
            ui,
            &format!("No {} types in this project yet.", type_noun(category)),
            None,
        );
        return;
    }
    let mut switch_to = None;
    egui::ScrollArea::both()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for t in types {
                let edited = editing.is_some_and(|(_, e)| e == t);
                let n = counts.get(&t).copied().unwrap_or(0);
                if type_card(app, ui, category, t, n, edited) {
                    switch_to = Some(t);
                }
                ui.add_space(4.0);
            }
        });
    if let Some(t) = switch_to {
        enter_type(app, category, t);
    }
}

/// One type card; returns true when its header was clicked.
fn type_card(
    app: &mut FerroApp,
    ui: &mut egui::Ui,
    category: Category,
    type_id: ElementId,
    count: usize,
    edited: bool,
) -> bool {
    let accent = crate::theme::of(ui).accent;
    let Some(e) = app.doc().get(type_id).cloned() else {
        return false;
    };
    let u = app.doc().project().settings.units.clone();
    let structure = structure_of(&e).cloned();
    let v = ui.visuals().clone();
    let stroke = if edited {
        Stroke::new(1.5, accent)
    } else {
        Stroke::new(1.0, v.widgets.noninteractive.bg_stroke.color)
    };
    let fill = if edited {
        accent.gamma_multiply(if v.dark_mode { 0.12 } else { 0.08 })
    } else {
        crate::theme::of(ui).bg
    };
    let mut clicked = false;
    egui::Frame::new()
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(crate::theme::spacing::RADIUS_POPUP))
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let header = ui.horizontal(|ui| {
                let (sw, _) = ui.allocate_exact_size(Vec2::new(46.0, 30.0), Sense::hover());
                if let Some(st) = &structure {
                    paint_swatch(ui.painter(), sw, st, category, app.doc());
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new(e.label()).font(crate::theme::typography::strong()));
                    let thick = structure
                        .as_ref()
                        .map(|s| units::length(&u, s.thickness()))
                        .unwrap_or_default();
                    let layers = structure.as_ref().map(|s| s.layers.len()).unwrap_or(0);
                    ui.label(
                        RichText::new(format!(
                            "{thick}  ·  {}  ·  {}",
                            plural(layers, "layer"),
                            plural(count, "instance")
                        ))
                        .weak()
                        .small(),
                    );
                });
            });
            let r = ui.interact(
                header.response.rect,
                egui::Id::unique(("ferro_type_card", type_id)),
                Sense::click(),
            );
            let r = noted(ui, r, &format!("type:{}", e.label()), &e.label());
            if r.clicked() && !edited {
                clicked = true;
            }
            if !edited {
                r.on_hover_text("Edit this type (its instances are highlighted)");
            }
            if edited {
                ui.add_space(4.0);
                edited_body(app, ui, category, &e, count);
            }
        });
    clicked
}

/// Colour of a layer: its material's colour, else one per function.
fn layer_color(doc: &Document, l: &CompoundLayer) -> Color32 {
    let rgb = l
        .material
        .and_then(|m| match &doc.get(m)?.body {
            ElementBody::Material(mat) => Some(mat.color),
            _ => None,
        })
        .unwrap_or(match l.function {
            LayerFunction::Structure => [0.62, 0.62, 0.64],
            LayerFunction::Substrate => [0.76, 0.68, 0.55],
            LayerFunction::Insulation => [0.96, 0.86, 0.45],
            LayerFunction::Finish => [0.90, 0.89, 0.86],
            LayerFunction::Membrane => [0.35, 0.55, 0.78],
        });
    let [r, g, b] = rgb.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    Color32::from_rgb(r, g, b)
}

/// The layer build-up drawn to scale in `rect`: walls left (exterior) to
/// right (interior), floors top to bottom; each layer in its colour.
fn paint_swatch(
    painter: &egui::Painter,
    rect: egui::Rect,
    st: &CompoundStructure,
    category: Category,
    doc: &Document,
) {
    let total = st.thickness();
    let edge = Color32::from_gray(40);
    if total <= 0.0 || !total.is_finite() {
        painter.rect_filled(rect, 2.0, Color32::from_gray(128));
        return;
    }
    let along = |r: egui::Rect| {
        if category == Category::Floors {
            r.height()
        } else {
            r.width()
        }
    };
    let span = along(rect);
    let mut at = 0.0f32;
    for l in &st.layers {
        let w = (l.thickness.mm() / total) as f32 * span;
        let r = if category == Category::Floors {
            egui::Rect::from_min_size(
                egui::pos2(rect.left(), rect.top() + at),
                Vec2::new(rect.width(), w),
            )
        } else {
            egui::Rect::from_min_size(
                egui::pos2(rect.left() + at, rect.top()),
                Vec2::new(w, rect.height()),
            )
        };
        painter.rect_filled(r, 0.0, layer_color(doc, l));
        if at > 0.0 {
            let (a, b) = if category == Category::Floors {
                (r.left_top(), r.right_top())
            } else {
                (r.left_top(), r.left_bottom())
            };
            painter.line_segment([a, b], Stroke::new(0.5, edge));
        }
        at += w;
    }
    painter.rect_stroke(rect, 1.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
}

const FUNCTIONS: [LayerFunction; 5] = [
    LayerFunction::Structure,
    LayerFunction::Substrate,
    LayerFunction::Insulation,
    LayerFunction::Finish,
    LayerFunction::Membrane,
];

fn function_name(f: LayerFunction) -> &'static str {
    match f {
        LayerFunction::Structure => "Structure",
        LayerFunction::Substrate => "Substrate",
        LayerFunction::Insulation => "Insulation",
        LayerFunction::Finish => "Finish",
        LayerFunction::Membrane => "Membrane",
    }
}

/// The expanded part of the edited type's card: actions, layers, type
/// parameters and quantities.
fn edited_body(
    app: &mut FerroApp,
    ui: &mut egui::Ui,
    category: Category,
    e: &Element,
    count: usize,
) {
    let accent = crate::theme::of(ui).accent;
    let type_id = e.id;
    let Some(structure) = structure_of(e).cloned() else {
        return;
    };
    let u = app.doc().project().settings.units.clone();
    let did = draft_id(type_id);
    let mut draft: Draft = ui.ctx().data(|d| d.get_temp(did)).unwrap_or_default();
    if draft.base.as_ref() != Some(&structure) {
        draft.base = Some(structure.clone());
        draft.layers = structure.layers.clone();
    }

    // Actions.
    let swappable: Vec<ElementId> = {
        let doc = app.doc();
        let mut v: Vec<ElementId> = app
            .selection
            .iter()
            .copied()
            .filter(|id| {
                doc.get(*id)
                    .is_some_and(|x| takes_type_of(x, category) && x.type_id != Some(type_id))
            })
            .collect();
        v.sort();
        v
    };
    let mut duplicate = false;
    let mut swap = false;
    let mut focus_rename = false;
    ui.horizontal_wrapped(|ui| {
        let r = ui.button("Duplicate").on_hover_text(
            "Create a copy of this type (create_wall_type / create_floor_type) and edit it",
        );
        if noted(ui, r, "type:duplicate", "Duplicate").clicked() {
            duplicate = true;
        }
        let r = ui
            .selectable_label(draft.rename.is_some(), "Rename")
            .on_hover_text("Rename this type (set_wall_type / set_floor_type)");
        if noted(ui, r, "type:rename", "Rename").clicked() {
            draft.rename = match draft.rename {
                Some(_) => None,
                None => Some(e.name.clone().unwrap_or_default()),
            };
            focus_rename = draft.rename.is_some();
        }
        let tip = if swappable.is_empty() {
            format!("Select {category} of another type first")
        } else {
            format!(
                "Give {} this type (set_element_type)",
                plural(swappable.len(), "selected element")
            )
        };
        let r = ui
            .add_enabled(
                !swappable.is_empty(),
                egui::Button::new("Swap selected instances to this type"),
            )
            .on_hover_text(&tip)
            .on_disabled_hover_text(&tip);
        if noted(ui, r, "type:swap", "Swap selected instances to this type").clicked() {
            swap = true;
        }
    });
    let mut rename_to = None;
    if let Some(buf) = draft.rename.as_mut() {
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(buf).desired_width(160.0));
            if focus_rename {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ok = ui.button("OK");
            if noted(ui, ok, "type:rename_ok", "OK").clicked() || enter {
                rename_to = Some(buf.trim().to_string());
            }
            if ui.button("Cancel").clicked() {
                rename_to = Some(String::new());
            }
        });
    }

    // Layers.
    ui.add_space(4.0);
    let outer = if category == Category::Floors {
        "Top"
    } else {
        "Exterior"
    };
    let inner = if category == Category::Floors {
        "Bottom"
    } else {
        "Interior"
    };
    ui.label(
        RichText::new(format!("Layers  ({outer} → {inner})"))
            .font(crate::theme::typography::strong()),
    );
    let materials: Vec<(ElementId, String, Color32)> = app
        .doc()
        .elements()
        .filter_map(|m| match &m.body {
            ElementBody::Material(mat) => {
                let [r, g, b] = mat.color.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
                Some((m.id, m.label(), Color32::from_rgb(r, g, b)))
            }
            _ => None,
        })
        .collect();
    let mut remove = None;
    let mut swap_rows = None;
    let n_layers = draft.layers.len();
    egui::Grid::new(("ferro_type_layers", type_id))
        .num_columns(5)
        .spacing([6.0, 4.0])
        .striped(true)
        .show(ui, |ui| {
            for (i, l) in draft.layers.iter_mut().enumerate() {
                let (sw, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                ui.painter().rect_filled(sw, 2.0, layer_color(app.doc(), l));
                egui::ComboBox::from_id_salt(("ferro_layer_fn", type_id, i))
                    .width(84.0)
                    .selected_text(function_name(l.function))
                    .show_ui(ui, |ui| {
                        for f in FUNCTIONS {
                            ui.selectable_value(&mut l.function, f, function_name(f));
                        }
                    });
                let current = l
                    .material
                    .and_then(|m| materials.iter().find(|x| x.0 == m))
                    .map(|x| x.1.clone())
                    .unwrap_or_else(|| "By category".into());
                egui::ComboBox::from_id_salt(("ferro_layer_mat", type_id, i))
                    .width(96.0)
                    .selected_text(current)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut l.material, None, "By category");
                        for (id, name, c) in &materials {
                            ui.horizontal(|ui| {
                                let (r, _) =
                                    ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                                ui.painter().rect_filled(r, 2.0, *c);
                                ui.selectable_value(&mut l.material, Some(*id), name);
                            });
                        }
                    });
                let mut mm = l.thickness.mm();
                if units::length_drag(ui, &u, &mut mm).changed() {
                    l.thickness = ferro_core::Length::from_mm(mm.max(0.0));
                }
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(i > 0, egui::Button::new("↑").small())
                        .on_hover_text("Move towards the exterior / top")
                        .clicked()
                    {
                        swap_rows = Some((i - 1, i));
                    }
                    if ui
                        .add_enabled(i + 1 < n_layers, egui::Button::new("↓").small())
                        .on_hover_text("Move towards the interior / bottom")
                        .clicked()
                    {
                        swap_rows = Some((i, i + 1));
                    }
                    if ui
                        .add_enabled(n_layers > 1, egui::Button::new("×").small())
                        .on_hover_text("Remove this layer")
                        .clicked()
                    {
                        remove = Some(i);
                    }
                });
                ui.end_row();
            }
        });
    if let Some((a, b)) = swap_rows {
        draft.layers.swap(a, b);
    }
    if let Some(i) = remove {
        draft.layers.remove(i);
    }
    let total: f64 = draft.layers.iter().map(|l| l.thickness.mm()).sum();
    let changed = draft.layers != structure.layers;
    let mut apply = false;
    ui.horizontal(|ui| {
        let r = ui
            .small_button("+ Layer")
            .on_hover_text("Add a finish layer on the interior / bottom side");
        if noted(ui, r, "type:add_layer", "+ Layer").clicked() {
            draft.layers.push(CompoundLayer {
                function: LayerFunction::Finish,
                thickness: ferro_core::Length::from_mm(10.0),
                material: None,
            });
        }
        ui.label(RichText::new(format!("Total {}", units::length(&u, total))).weak());
    });
    if changed {
        ui.horizontal(|ui| {
            let tip = format!(
                "Edit the type in place (set_wall_type / set_floor_type): its {} \
                 regenerate, one undo step",
                plural(count, "instance")
            );
            let r = ui
                .add(
                    egui::Button::new(RichText::new("Apply layers").color(Color32::WHITE))
                        .fill(accent),
                )
                .on_hover_text(tip);
            if noted(ui, r, "type:apply", "Apply layers").clicked() {
                apply = true;
            }
            if ui.button("Revert").clicked() {
                draft.layers = structure.layers.clone();
            }
            ui.label(
                RichText::new(format!("changes {}", plural(count, "element")))
                    .color(icons::WARM)
                    .small(),
            );
        });
    }

    // Type parameters.
    ui.add_space(4.0);
    crate::ui::panel::section(
        ui,
        ("ferro_type_params", type_id),
        "Type parameters",
        None,
        true,
        |ui| type_params(app, ui, e),
    );

    if rename_to.is_some() {
        draft.rename = None;
    }
    ui.ctx().data_mut(|d| d.insert_temp(did, draft.clone()));

    // Actions after drawing (they change the document).
    if let Some(name) = rename_to.filter(|n| !n.is_empty()) {
        rename(app, category, type_id, &name);
    }
    if duplicate {
        duplicate_type(app, category, type_id, draft.layers.clone());
    }
    if swap {
        swap_to(app, type_id, &swappable);
    }
    if apply {
        apply_layers(app, category, type_id, draft.layers);
    }
}

/// Comments, custom parameters and structure quantities of the type.
fn type_params(app: &mut FerroApp, ui: &mut egui::Ui, e: &Element) {
    let u = app.doc().project().settings.units.clone();
    let type_id = e.id;
    crate::ui::panel::table(ui, ("ferro_type_param_grid", type_id), |ui| {
        ui.label("Comments");
        let current = match e.param(keys::COMMENTS) {
            Some(ParamValue::Text(t)) => t.clone(),
            _ => String::new(),
        };
        let id = egui::Id::unique(("ferro_type_comment", type_id));
        let mut buf: String = ui
            .ctx()
            .data(|d| d.get_temp(id))
            .unwrap_or_else(|| current.clone());
        let r = ui.text_edit_singleline(&mut buf);
        if r.lost_focus() {
            ui.ctx().data_mut(|d| d.remove::<String>(id));
            if buf != current {
                app.run(
                    SetParameter {
                        element: type_id,
                        key: keys::COMMENTS.into(),
                        value: ParamValue::Text(buf),
                    }
                    .into(),
                );
            }
        } else if r.has_focus() {
            ui.ctx().data_mut(|d| d.insert_temp(id, buf));
        }
        ui.end_row();
        for (k, p) in e.params.iter().filter(|(k, _)| !k.starts_with("ferro.")) {
            ui.label(k.as_str());
            ui.label(match p.as_quantity() {
                Some((spec, v)) => units::quantity(&u, spec, v),
                None => p.display(),
            });
            ui.end_row();
        }
        app.type_quantities_ui(ui, type_id);
    });
}

// ------------------------------------------------------------ actions

/// Run `cmds` as one undo step named `name`, keeping the selection; all
/// or nothing. Returns whether every command succeeded.
fn run_group(app: &mut FerroApp, name: &str, cmds: Vec<AnyCommand>) -> bool {
    in_group(app, name, |app| cmds.into_iter().all(|c| app.run(c)))
}

/// Run `f` as one undo step named `name`, keeping the selection; all or
/// nothing (`f` returns whether it succeeded).
fn in_group(app: &mut FerroApp, name: &str, f: impl FnOnce(&mut FerroApp) -> bool) -> bool {
    if app.python.is_some() {
        app.say("Wait for the running script to finish", true);
        return false;
    }
    let keep = app.selection.clone();
    let opened = app.session.begin_group(name, app.ctx());
    let ok = f(app);
    if opened {
        if ok {
            app.end_group();
        } else {
            app.session.cancel_group();
        }
        app.refresh_view();
    }
    app.selection = keep;
    ok
}

fn rename(app: &mut FerroApp, category: Category, type_id: ElementId, name: &str) {
    let doc = app.doc();
    if doc.get(type_id).and_then(|e| e.name.as_deref()) == Some(name) {
        return;
    }
    if type_named(doc, category, name).is_some() {
        app.say(
            format!("A {} type named {name} already exists", type_noun(category)),
            true,
        );
        return;
    }
    run_group(
        app,
        "Rename type",
        vec![set_type_cmd(
            category,
            type_id,
            Some(name.to_string()),
            None,
        )],
    );
}

fn duplicate_type(
    app: &mut FerroApp,
    category: Category,
    type_id: ElementId,
    layers: Vec<CompoundLayer>,
) {
    let base = app
        .doc()
        .get(type_id)
        .map(|e| e.label())
        .unwrap_or_default();
    let name = unique_type_name(app.doc(), category, &format!("{base} 2"));
    // As in Revit, the selected instances take the new type.
    let mut picked: Vec<ElementId> = {
        let doc = app.doc();
        app.selection
            .iter()
            .copied()
            .filter(|id| doc.get(*id).is_some_and(|e| e.type_id == Some(type_id)))
            .collect()
    };
    picked.sort();
    let made = in_group(app, "Duplicate type", |app| {
        if !app.run(create_type_cmd(category, name.clone(), layers)) {
            return false;
        }
        let Some(t) = type_named(app.doc(), category, &name) else {
            return false;
        };
        picked.iter().all(|e| {
            app.run(
                SetElementType {
                    element: *e,
                    element_type: t,
                }
                .into(),
            )
        })
    });
    if made {
        if let Some(t) = type_named(app.doc(), category, &name) {
            enter_type(app, category, t);
            app.say(
                if picked.is_empty() {
                    format!("Created type {name}")
                } else {
                    format!(
                        "Created type {name}; {} {} it",
                        plural(picked.len(), "selected element"),
                        uses(picked.len())
                    )
                },
                false,
            );
        }
    }
}

fn swap_to(app: &mut FerroApp, type_id: ElementId, elements: &[ElementId]) {
    let cmds = elements
        .iter()
        .map(|e| {
            SetElementType {
                element: *e,
                element_type: type_id,
            }
            .into()
        })
        .collect();
    if run_group(app, "Swap type", cmds) {
        app.say(
            format!(
                "{} {} this type",
                plural(elements.len(), "element"),
                uses(elements.len())
            ),
            false,
        );
    }
}

/// Give `type_id` new `layers` in place (`set_wall_type` /
/// `set_floor_type`): it keeps its id, uid, name and parameters, and its
/// instances regenerate, in one undo step.
fn apply_layers(
    app: &mut FerroApp,
    category: Category,
    type_id: ElementId,
    layers: Vec<CompoundLayer>,
) {
    let Some(base) = app.doc().get(type_id).map(|e| e.label()) else {
        return;
    };
    let n = instances_of(app.doc(), type_id).len();
    if run_group(
        app,
        "Edit type",
        vec![set_type_cmd(category, type_id, None, Some(layers))],
    ) {
        app.say(
            format!("Type {base} updated: {} changed", plural(n, "element")),
            false,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::{json, Value};

    fn run(s: &mut Session, tool: &str, args: Value) -> ElementId {
        let out = s
            .execute(
                AnyCommand::from_tool(tool, &args).expect("args"),
                &ExecContext::user(),
            )
            .expect("runs")
            .output;
        serde_json::from_value(out["element"].clone()).expect("element id")
    }

    /// Two wall types (one used by two walls), a floor type used by a
    /// floor, a box Form, a door.
    fn project() -> (Session, [ElementId; 8]) {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let thick = run(
            &mut s,
            "create_wall_type",
            json!({"name":"Wall 300","thickness":300}),
        );
        let thin = run(
            &mut s,
            "create_wall_type",
            json!({"name":"Wall 100","thickness":100}),
        );
        let w1 = run(
            &mut s,
            "create_wall",
            json!({"start":{"x":0,"y":0,"z":0},"end":{"x":5000,"y":0,"z":0},"wall_type":thick}),
        );
        let w2 = run(
            &mut s,
            "create_wall",
            json!({"start":{"x":0,"y":3000,"z":0},"end":{"x":5000,"y":3000,"z":0},"wall_type":thick}),
        );
        let ft = run(
            &mut s,
            "create_floor_type",
            json!({"name":"Slab","thickness":250}),
        );
        let f = run(
            &mut s,
            "create_floor",
            json!({"points":[{"x":0,"y":0},{"x":4000,"y":0},{"x":4000,"y":4000}],"floor_type":ft}),
        );
        let b = run(
            &mut s,
            "create_box",
            json!({"origin":{"x":9000,"y":0,"z":0},"width":1000,"depth":1000,"height":1000}),
        );
        let d = run(
            &mut s,
            "create_opening",
            json!({"wall":w1,"kind":"door","position":1500}),
        );
        (s, [thick, thin, w1, w2, ft, f, b, d])
    }

    #[test]
    fn types_are_listed_per_category_sorted_by_name() {
        let (s, [thick, thin, .., ft, _, _, _]) = project();
        assert_eq!(types_of(s.doc(), Category::Walls), vec![thin, thick]);
        assert_eq!(types_of(s.doc(), Category::Floors), vec![ft]);
        assert!(types_of(s.doc(), Category::Doors).is_empty());
    }

    #[test]
    fn instances_are_counted_per_type() {
        let (s, [thick, thin, w1, w2, ft, f, ..]) = project();
        assert_eq!(instances_of(s.doc(), thick), vec![w1, w2]);
        assert!(instances_of(s.doc(), thin).is_empty());
        let counts = instance_counts(s.doc());
        assert_eq!(counts.get(&thick), Some(&2));
        assert_eq!(counts.get(&ft), Some(&1));
        assert_eq!(counts.get(&thin), None);
        assert_eq!(instances_of(s.doc(), ft), vec![f]);
    }

    #[test]
    fn double_click_targets() {
        let (s, [thick, _, w1, _, ft, f, b, d]) = project();
        let doc = s.doc();
        // A double-click edits the element; Edit Type edits its type.
        assert_eq!(edit_target(doc, w1), Some(EditState::Element(w1)));
        assert_eq!(edit_target(doc, f), Some(EditState::Element(f)));
        assert_eq!(
            type_target(doc, w1),
            Some(EditState::Type {
                category: Category::Walls,
                type_id: thick
            })
        );
        assert_eq!(
            type_target(doc, f),
            Some(EditState::Type {
                category: Category::Floors,
                type_id: ft
            })
        );
        assert_eq!(type_target(doc, b), None, "a Form has no type");
        // A type itself, a Form, a door (no types yet: element editing), nothing.
        assert_eq!(
            edit_target(doc, ft),
            Some(EditState::Type {
                category: Category::Floors,
                type_id: ft
            })
        );
        assert_eq!(edit_target(doc, b), Some(EditState::Form(b)));
        assert_eq!(edit_target(doc, d), Some(EditState::Element(d)));
        assert_eq!(edit_target(doc, ElementId(9999)), None);
    }

    #[test]
    fn unique_names_skip_taken_ones() {
        let (s, _) = project();
        let doc = s.doc();
        assert_eq!(unique_type_name(doc, Category::Walls, "New"), "New");
        assert_eq!(
            unique_type_name(doc, Category::Walls, "Wall 300"),
            "Wall 300 2"
        );
        // Names are per category: a floor type may be called like a wall type.
        assert_eq!(
            unique_type_name(doc, Category::Floors, "Wall 300"),
            "Wall 300"
        );
    }

    #[test]
    fn edited_type_keeps_id_uid_and_instances() {
        // The commands of `apply_layers` and `rename`.
        let (mut s, [thick, _, w1, w2, ft, f, ..]) = project();
        let uid = s.doc().get(thick).map(|e| e.uid);
        let layers = vec![
            CompoundLayer {
                function: LayerFunction::Finish,
                thickness: ferro_core::Length::from_mm(20.0),
                material: None,
            },
            CompoundLayer {
                function: LayerFunction::Structure,
                thickness: ferro_core::Length::from_mm(200.0),
                material: None,
            },
        ];
        let ctx = ExecContext::user();
        let edit = set_type_cmd(Category::Walls, thick, None, Some(layers));
        s.execute(edit, &ctx).expect("layers");
        let rename = set_type_cmd(Category::Walls, thick, Some("Wall 220".into()), None);
        s.execute(rename, &ctx).expect("rename");
        let floor = set_type_cmd(Category::Floors, ft, Some("Slab 2".into()), None);
        s.execute(floor, &ctx).expect("floor rename");
        let doc = s.doc();
        assert_eq!(type_named(doc, Category::Walls, "Wall 220"), Some(thick));
        assert_eq!(doc.get(thick).map(|e| e.uid), uid);
        assert_eq!(instances_of(doc, thick), vec![w1, w2]);
        let st = doc.get(thick).and_then(structure_of).expect("structure");
        assert!((st.thickness() - 220.0).abs() < 1e-9);
        assert_eq!(type_named(doc, Category::Floors, "Slab 2"), Some(ft));
        assert_eq!(instances_of(doc, ft), vec![f]);
    }

    /// The whole app headless (no GPU): double-click a wall, ghosting and
    /// highlight, Type panel frames, Duplicate, Apply layers, Swap, Esc.
    /// Ignored like `ui_smoke` (starts Ferro Link, sets `FERRO_HOME`); run
    /// it with `cargo test -p ferro-app type_editing_flow -- --ignored`.
    #[test]
    #[ignore]
    fn type_editing_flow() {
        use crate::app::FerroApp;
        use eframe::App as _;
        let home = std::env::temp_dir().join(format!("ferro-type-edit-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        let mut frame = eframe::Frame::_new_kittest();
        let mut frames = |app: &mut FerroApp, n: usize| {
            for _ in 0..n {
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1440.0, 900.0),
                    )),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(input, |ui| app.ui(ui, &mut frame));
                out.textures_delta.clear();
            }
        };
        app.new_document();
        let cmd = |tool: &str, args: Value| AnyCommand::from_tool(tool, &args).expect("args");
        assert!(app.run(cmd("create_wall_type", json!({"name":"A","thickness":200}))));
        assert!(app.run(cmd("create_wall_type", json!({"name":"B","thickness":100}))));
        let a = type_named(app.doc(), Category::Walls, "A").expect("A");
        let b = type_named(app.doc(), Category::Walls, "B").expect("B");
        for y in [0.0, 3000.0] {
            assert!(app.run(cmd(
                "create_wall",
                json!({"start":{"x":0,"y":y,"z":0},"end":{"x":4000,"y":y,"z":0},"wall_type":a})
            )));
        }
        assert!(app.run(cmd(
            "create_wall",
            json!({"start":{"x":0,"y":6000,"z":0},"end":{"x":4000,"y":6000,"z":0},"wall_type":b})
        )));
        let walls_a = instances_of(app.doc(), a);
        let wall_b = instances_of(app.doc(), b)[0];
        app.selection.clear();
        // A double-click edits the element; Edit Type edits its type.
        on_double_click(&mut app, walls_a[0]);
        assert_eq!(app.editing, Some(EditState::Element(walls_a[0])));
        finish(&mut app);
        enter_type(&mut app, Category::Walls, a);
        assert_eq!(
            app.editing,
            Some(EditState::Type {
                category: Category::Walls,
                type_id: a
            })
        );
        frames(&mut app, 3);
        // Instances drawn normally and tinted, the other wall ghosted.
        assert_eq!(ghost_alpha(&app, walls_a[1]), None);
        assert_eq!(ghost_alpha(&app, wall_b), Some(GHOST_TYPE));
        assert!(highlighted(&app).is_some_and(|h| h.contains(&walls_a[1])));
        assert_eq!(app.scene.ghost.get(&wall_b), Some(&GHOST_TYPE));
        // A ghosted wall of another type cannot be double-clicked into.
        on_double_click(&mut app, wall_b);
        assert_eq!(
            app.editing,
            Some(EditState::Type {
                category: Category::Walls,
                type_id: a
            }),
            "still editing type A"
        );

        // Apply new layers: same name, instances moved, one undo step.
        apply_layers(
            &mut app,
            Category::Walls,
            a,
            vec![
                CompoundLayer {
                    function: LayerFunction::Finish,
                    thickness: ferro_core::Length::from_mm(15.0),
                    material: None,
                },
                CompoundLayer {
                    function: LayerFunction::Structure,
                    thickness: ferro_core::Length::from_mm(250.0),
                    material: None,
                },
            ],
        );
        let thick = |app: &FerroApp| {
            app.doc()
                .get(a)
                .and_then(structure_of)
                .map(|s| s.thickness())
                .unwrap_or_default()
        };
        assert_eq!(type_named(app.doc(), Category::Walls, "A"), Some(a));
        assert!((thick(&app) - 265.0).abs() < 1e-9);
        assert_eq!(instances_of(app.doc(), a), walls_a);
        assert_eq!(
            app.editing,
            Some(EditState::Type {
                category: Category::Walls,
                type_id: a
            })
        );
        frames(&mut app, 2);
        app.undo();
        frames(&mut app, 2);
        assert!((thick(&app) - 200.0).abs() < 1e-9, "one undo step");
        assert_eq!(
            app.editing,
            Some(EditState::Type {
                category: Category::Walls,
                type_id: a
            }),
            "the type survives undo, so editing goes on"
        );

        // Duplicate, then swap the B wall to the copy.
        enter_type(&mut app, Category::Walls, a);
        let layers = app
            .doc()
            .get(a)
            .and_then(structure_of)
            .expect("st")
            .layers
            .clone();
        app.selection = [walls_a[0]].into_iter().collect();
        let depth = app.session.undo_depth();
        duplicate_type(&mut app, Category::Walls, a, layers);
        let copy = type_named(app.doc(), Category::Walls, "A 2").expect("copy");
        assert!(matches!(app.editing, Some(EditState::Type { type_id, .. }) if type_id == copy));
        assert_eq!(
            instances_of(app.doc(), copy),
            vec![walls_a[0]],
            "the selected instance takes the copy, as in Revit"
        );
        assert_eq!(app.session.undo_depth(), depth + 1, "one undo step");
        app.selection = [wall_b].into_iter().collect();
        swap_to(&mut app, copy, &[wall_b]);
        let mut both = vec![walls_a[0], wall_b];
        both.sort();
        assert_eq!(instances_of(app.doc(), copy), both);
        assert!(app.selection.contains(&wall_b), "selection kept");
        frames(&mut app, 2);

        // Esc leaves.
        app.selection.clear();
        finish(&mut app);
        frames(&mut app, 2);
        assert!(app.scene.ghost.is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }
}
