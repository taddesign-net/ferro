//! Windows that close the M7-17 registry gaps (ADR 0022 amendment 3):
//! *Phases* (rename, reorder, dates, delete with merge), *Project
//! Parameters*, *Load Family* (the bundled library with thumbnails and the
//! user's families folder) and *Tag All Not Tagged*. Every action runs one
//! command, so it is one undo step; the windows hold only edit buffers.

use crate::app::FerroApp;
use eframe::egui::{self, Pos2, RichText, Stroke, Vec2};
use ferro_core::math::QuantitySpec;
use ferro_core::model::family::{DetailLevel, FamilyInputs, FamilyPackage};
use ferro_core::model::{
    Category, ParameterBinding, ParameterDataType, ParameterDefinition, ParameterGroup,
};
use ferro_core::{AnyCommand, ElementId};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// Open state and edit buffers of the windows.
#[derive(Default)]
pub struct ManageWindows {
    pub phases_open: bool,
    /// The Worksets window.
    pub worksets: crate::ui::worksets_window::WorksetsDraft,
    /// The Visibility/Graphics window.
    pub vg: crate::ui::visibility_graphics::VgDraft,
    pub parameters_open: bool,
    pub load_family_open: bool,
    tag_all: Option<TagAllDraft>,
    /// Phase name / date being typed, by phase and field.
    phase_edits: HashMap<(ElementId, u8), String>,
    new_phase: String,
    new_param: ParamDraft,
    /// Description being typed, by parameter key.
    param_edits: HashMap<String, String>,
    /// Families found when the window opened (scanned once per opening).
    library: Option<Vec<LibraryItem>>,
    filter: String,
}

impl ManageWindows {
    /// Open *Tag All Not Tagged* with nothing chosen yet.
    pub fn open_tag_all(&mut self) {
        self.tag_all = Some(TagAllDraft::default());
    }

    /// Close *Tag All Not Tagged* without tagging.
    pub fn close_tag_all(&mut self) {
        self.tag_all = None;
    }
}

#[derive(Default)]
struct TagAllDraft {
    /// Categories chosen; empty until the user ticks some (all present
    /// ones are ticked on the first frame).
    chosen: BTreeSet<Category>,
    started: bool,
    leader: bool,
}

struct ParamDraft {
    key: String,
    data_type: ParameterDataType,
    group: ParameterGroup,
    binding: ParameterBinding,
    description: String,
}

impl Default for ParamDraft {
    fn default() -> Self {
        ParamDraft {
            key: String::new(),
            data_type: ParameterDataType::Text,
            group: ParameterGroup::Data,
            binding: ParameterBinding::Instance,
            description: String::new(),
        }
    }
}

/// Where a library family comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// Compiled into Ferro (`library/standard`).
    Standard,
    /// A library folder (`$FERRO_LIBRARY`, the app resources).
    Library,
    /// The user's families folder (`~/.ferro/families`).
    Mine,
}

impl Source {
    fn label(self) -> &'static str {
        match self {
            Source::Standard => "Standard",
            Source::Library => "Library",
            Source::Mine => "My families",
        }
    }
}

/// One family offered by *Load Family*.
pub struct LibraryItem {
    pub name: String,
    pub category: Category,
    pub source: Source,
    pub package: FamilyPackage,
    /// Thumbnail edges in a unit square (y down), from the family
    /// regenerated with its default values; empty when it cannot be.
    pub edges: Vec<[[f32; 2]; 2]>,
}

/// Edges of `pkg` regenerated with default values, in an isometric view
/// fitted to the unit square.
pub(crate) fn thumbnail(pkg: &FamilyPackage) -> Vec<[[f32; 2]; 2]> {
    let Ok(fb) = ferro_core::model::family::regenerate_family(
        &pkg.family,
        &FamilyInputs::default(),
        DetailLevel::Coarse,
        None,
    ) else {
        return Vec::new();
    };
    let (c, s) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
    let proj = |p: ferro_core::Point3| [(p.x - p.y) * c, (p.x + p.y) * s - p.z];
    let segs: Vec<[[f64; 2]; 2]> = fb
        .body
        .edges()
        .map(|(_, a, b)| [proj(a), proj(b)])
        .collect();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for q in segs.iter().flatten() {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let size = (hi[0] - lo[0]).max(hi[1] - lo[1]);
    if !size.is_finite() || size <= ferro_core::math::tol::VERTEX_TOL {
        return Vec::new();
    }
    let off = [
        (size - (hi[0] - lo[0])) / 2.0,
        (size - (hi[1] - lo[1])) / 2.0,
    ];
    let n = |q: [f64; 2]| {
        [
            ((q[0] - lo[0] + off[0]) / size) as f32,
            ((q[1] - lo[1] + off[1]) / size) as f32,
        ]
    };
    segs.into_iter().map(|[a, b]| [n(a), n(b)]).collect()
}

fn item(package: FamilyPackage, source: Source) -> LibraryItem {
    LibraryItem {
        name: package.family.name.clone(),
        category: package.family.category,
        source,
        edges: thumbnail(&package),
        package,
    }
}

/// `.ffa` files under `dir`, sorted, at most `depth` folders down.
fn ffa_files(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() && depth > 0 {
            ffa_files(&p, depth - 1, out);
        } else if p.extension().is_some_and(|x| x == "ffa") {
            out.push(p);
        }
    }
}

/// The user's families folder: `families` in the Ferro folder (honours
/// `FERRO_HOME`).
pub fn user_families_dir() -> Option<PathBuf> {
    ferro_tools::link::ferro_dir().map(|d| d.join("families"))
}

/// Every family *Load Family* offers: the compiled-in standard ones, the
/// library folders, then the user's folder. A family found twice (same
/// uid) is listed once, from the first place.
pub fn scan_library() -> Vec<LibraryItem> {
    use ferro_core::model::family as fam;
    let mut out: Vec<LibraryItem> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut push = |pkg: FamilyPackage, source: Source, out: &mut Vec<LibraryItem>| {
        if seen.insert(pkg.family.uid) {
            out.push(item(pkg, source));
        }
    };
    let standard = [fam::BASIC_DOOR_FFA, fam::BASIC_WINDOW_FFA]
        .into_iter()
        .chain(
            ferro_core::model::mep::fitting::BUILTIN_FITTINGS
                .iter()
                .map(|(_, _, t)| *t),
        );
    for text in standard {
        if let Some(pkg) = fam::builtin(text) {
            push(pkg, Source::Standard, &mut out);
        }
    }
    let mine = user_families_dir();
    let mut roots: Vec<(PathBuf, Source)> = ferro_io::library_roots()
        .into_iter()
        .map(|r| (r, Source::Library))
        .collect();
    if let Some(m) = &mine {
        roots.retain(|(r, _)| r != m);
        roots.push((m.clone(), Source::Mine));
    }
    for (root, source) in roots {
        let mut files = Vec::new();
        ffa_files(&root, 4, &mut files);
        for f in files {
            if let Ok(file) = ferro_io::load_ffa(&f) {
                push(file.package(), source, &mut out);
            }
        }
    }
    out
}

/// The `load_family` command for `pkg`.
pub fn load_command(pkg: &FamilyPackage) -> Option<AnyCommand> {
    let family = serde_json::to_value(pkg).ok()?;
    AnyCommand::from_tool("load_family", &json!({ "family": family })).ok()
}

/// Every data type offered for a new project parameter.
fn data_types() -> Vec<ParameterDataType> {
    let mut v = vec![
        ParameterDataType::Text,
        ParameterDataType::Integer,
        ParameterDataType::Bool,
        ParameterDataType::Tags,
        ParameterDataType::ElementRef,
    ];
    v.extend(QuantitySpec::ALL.map(ParameterDataType::Quantity));
    v
}

/// The `set_parameter_definition` command for `d` (an upsert by key; the
/// definition keeps its uid).
pub fn definition_command(d: &ParameterDefinition) -> Option<AnyCommand> {
    let mut args = json!({
        "key": d.key,
        "data_type": d.data_type,
        "group": d.group,
        "binding": d.binding,
        "description": d.description,
    });
    if let (Some(ifc), Some(m)) = (&d.ifc, args.as_object_mut()) {
        m.insert("ifc".into(), serde_json::to_value(ifc).ok()?);
    }
    AnyCommand::from_tool("set_parameter_definition", &args).ok()
}

/// A command from a tool name and arguments, if they are valid.
fn cmd(tool: &str, args: Value) -> Option<AnyCommand> {
    AnyCommand::from_tool(tool, &args).ok()
}

/// Narrowest the Phases window gets, in points.
const PHASE_WINDOW_MIN_WIDTH: f32 = 480.0;
/// Phase Name column width bounds, in points.
const PHASE_NAME_WIDTH: (f32, f32) = (120.0, 260.0);
/// Phase Start / End column width bounds, in points.
const PHASE_DATE_WIDTH: (f32, f32) = (80.0, 160.0);
/// Text box margins plus a cursor, added to measured text, in points.
const PHASE_CELL_PAD: f32 = 16.0;
/// Hint shown in an empty Start / End box.
const DATE_HINT: &str = "YYYY-MM-DD";

/// Widths of the Phases window's Name, Start and End columns, in points:
/// the widest of header, content and date hint as `text_width` measures it,
/// plus margins, within the column's bounds (longer names scroll in the box).
fn phase_column_widths(
    names: &[&str],
    dates: &[&str],
    text_width: impl Fn(&str) -> f32,
) -> [f32; 3] {
    let widest = |header: &str, items: &[&str]| {
        items
            .iter()
            .map(|s| text_width(s))
            .fold(text_width(header), f32::max)
            + PHASE_CELL_PAD
    };
    let date = widest(DATE_HINT, dates)
        .max(text_width("Start") + PHASE_CELL_PAD)
        .clamp(PHASE_DATE_WIDTH.0, PHASE_DATE_WIDTH.1);
    [
        widest("Name", names).clamp(PHASE_NAME_WIDTH.0, PHASE_NAME_WIDTH.1),
        date,
        date,
    ]
}

impl FerroApp {
    /// Draw the open manage windows.
    pub(crate) fn manage_windows(&mut self, ctx: &egui::Context) {
        self.phases_window(ctx);
        self.parameters_window(ctx);
        self.load_family_window(ctx);
        self.tag_all_window(ctx);
        self.worksets_window(ctx);
        self.visibility_graphics_window(ctx);
    }

    /// Phases: one row per phase in order, edited in place.
    fn phases_window(&mut self, ctx: &egui::Context) {
        let mut open = self.manage.phases_open;
        if !open {
            return;
        }
        let phases: Vec<(ElementId, String, Option<String>, Option<String>)> = self
            .doc()
            .phases()
            .iter()
            .filter_map(|e| {
                let p = e.as_phase()?;
                Some((e.id, e.label(), p.start_date.clone(), p.end_date.clone()))
            })
            .collect();
        let mut run: Vec<AnyCommand> = Vec::new();
        crate::ui::windows::centred(egui::Window::new("Phases"), ctx)
            .open(&mut open)
            .resizable(true)
            .min_width(PHASE_WINDOW_MIN_WIDTH)
            .show(ctx, |ui| {
                let font = egui::TextStyle::Body.resolve(ui.style());
                let painter = ui.painter().clone();
                let measure = |s: &str| {
                    painter
                        .layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE)
                        .size()
                        .x
                };
                let names: Vec<&str> = phases.iter().map(|p| p.1.as_str()).collect();
                let dates: Vec<&str> = phases
                    .iter()
                    .flat_map(|p| [p.2.as_deref(), p.3.as_deref()])
                    .flatten()
                    .collect();
                let widths = phase_column_widths(&names, &dates, measure);
                let row_h = ui.spacing().interact_size.y;
                ui.label(
                    RichText::new("Phases in construction order. A phase in use is deleted by merging it into the one before or after it.")
                        .weak(),
                );
                egui::Grid::new("ferro_phases")
                    .num_columns(6)
                    .striped(true)
                    .show(ui, |ui| {
                        for h in ["#", "Name", "Start", "End", "Order", ""] {
                            ui.label(RichText::new(h).font(crate::theme::typography::strong()));
                        }
                        ui.end_row();
                        let n = phases.len();
                        for (i, (id, name, start, end)) in phases.iter().enumerate() {
                            ui.label((i + 1).to_string());
                            for (field, current, width) in [
                                (0u8, name.clone(), widths[0]),
                                (1, start.clone().unwrap_or_default(), widths[1]),
                                (2, end.clone().unwrap_or_default(), widths[2]),
                            ] {
                                let buf = self
                                    .manage
                                    .phase_edits
                                    .entry((*id, field))
                                    .or_insert_with(|| current.clone());
                                let cut = measure(buf) + PHASE_CELL_PAD > width;
                                let mut r = ui.add_sized(
                                    [width, row_h],
                                    egui::TextEdit::singleline(buf)
                                        .hint_text(if field == 0 { "" } else { DATE_HINT }),
                                );
                                let field_name = ["name", "start", "end"][field as usize];
                                crate::ui::drawn::note(
                                    ui,
                                    &format!("phases:{}:{field_name}", i + 1),
                                    field_name,
                                    r.rect,
                                );
                                if cut && !r.has_focus() {
                                    r = r.on_hover_text(current.as_str());
                                }
                                if r.lost_focus() {
                                    let typed = buf.trim().to_string();
                                    self.manage.phase_edits.remove(&(*id, field));
                                    if typed != current {
                                        let key = ["name", "start_date", "end_date"][field as usize];
                                        run.extend(cmd("set_phase", json!({"phase": id, key: typed})));
                                    }
                                } else if !r.has_focus() {
                                    // Follow undo / other edits while not typing.
                                    self.manage.phase_edits.insert((*id, field), current);
                                }
                            }
                            let row = i + 1;
                            let noted = |ui: &egui::Ui, r: egui::Response, what: &str, label: &str| {
                                crate::ui::drawn::note(ui, &format!("phases:{row}:{what}"), label, r.rect);
                                r
                            };
                            ui.horizontal(|ui| {
                                let r = ui.add_enabled(i > 0, egui::Button::new("Up").small());
                                if noted(ui, r, "up", "Up").on_hover_text("Move earlier").clicked() {
                                    run.extend(cmd("set_phase", json!({"phase": id, "position": i - 1})));
                                }
                                let r = ui.add_enabled(i + 1 < n, egui::Button::new("Down").small());
                                if noted(ui, r, "down", "Down").on_hover_text("Move later").clicked() {
                                    run.extend(cmd("set_phase", json!({"phase": id, "position": i + 1})));
                                }
                            });
                            ui.horizontal(|ui| {
                                let r = ui.small_button("Delete");
                                if noted(ui, r, "delete", "Delete")
                                    .on_hover_text("Delete the phase (refused while elements use it: merge instead)")
                                    .clicked()
                                {
                                    run.extend(cmd("delete_phase", json!({ "phase": id })));
                                }
                                if i > 0
                                    && {
                                        let r = ui.small_button("Merge back");
                                        noted(ui, r, "merge_back", "Merge back")
                                    }
                                        .on_hover_text("Delete it; its elements and views use the phase before")
                                        .clicked()
                                {
                                    run.extend(cmd(
                                        "delete_phase",
                                        json!({"phase": id, "merge_into": phases[i - 1].0}),
                                    ));
                                }
                                if i + 1 < n
                                    && {
                                        let r = ui.small_button("Merge on");
                                        noted(ui, r, "merge_on", "Merge on")
                                    }
                                        .on_hover_text("Delete it; its elements and views use the phase after")
                                        .clicked()
                                {
                                    run.extend(cmd(
                                        "delete_phase",
                                        json!({"phase": id, "merge_into": phases[i + 1].0}),
                                    ));
                                }
                            });
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.horizontal(|ui| {
                    let r = ui.add(
                        egui::TextEdit::singleline(&mut self.manage.new_phase)
                            .hint_text("New phase name")
                            .desired_width(200.0),
                    );
                    crate::ui::drawn::note(ui, "phases:new", "New phase name", r.rect);
                    let name = self.manage.new_phase.trim().to_string();
                    let r = ui.add_enabled(!name.is_empty(), egui::Button::new("Add phase"));
                    crate::ui::drawn::note(ui, "phases:add", "Add phase", r.rect);
                    if r.clicked() {
                        run.extend(cmd("create_phase", json!({ "name": name })));
                        self.manage.new_phase.clear();
                    }
                });
            });
        self.manage.phases_open = open;
        for c in run {
            self.run(c);
        }
    }

    /// Project Parameters: the project's definitions, editable, and a row
    /// to add one.
    fn parameters_window(&mut self, ctx: &egui::Context) {
        let mut open = self.manage.parameters_open;
        if !open {
            return;
        }
        let defs = self.doc().project().parameter_definitions.clone();
        let mut run: Vec<AnyCommand> = Vec::new();
        crate::ui::windows::centred(egui::Window::new("Project Parameters"), ctx)
            .open(&mut open)
            .resizable(true)
            .default_width(640.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Keys such as acme.energy.rating; built-in ferro.* keys cannot be defined. Values set on elements must fit the data type.")
                        .weak(),
                );
                egui::Grid::new("ferro_project_parameters")
                    .num_columns(5)
                    .striped(true)
                    .show(ui, |ui| {
                        for h in ["Key", "Data type", "Group", "Binding", "Description"] {
                            ui.label(RichText::new(h).font(crate::theme::typography::strong()));
                        }
                        ui.end_row();
                        if defs.is_empty() {
                            ui.label(RichText::new("No project parameters yet.").weak());
                            ui.end_row();
                        }
                        for d in &defs {
                            ui.label(&d.key);
                            let mut edited = d.clone();
                            data_type_combo(ui, &d.key, &mut edited.data_type);
                            group_combo(ui, &d.key, &mut edited.group);
                            binding_combo(ui, &d.key, &mut edited.binding);
                            let buf = self
                                .manage
                                .param_edits
                                .entry(d.key.clone())
                                .or_insert_with(|| d.description.clone());
                            let r = ui.add(egui::TextEdit::singleline(buf).desired_width(180.0));
                            if r.lost_focus() {
                                edited.description = buf.trim().to_string();
                                self.manage.param_edits.remove(&d.key);
                            } else if !r.has_focus() {
                                *buf = d.description.clone();
                            }
                            ui.end_row();
                            if edited != *d {
                                run.extend(definition_command(&edited));
                            }
                        }
                    });
                ui.separator();
                ui.label(RichText::new("New parameter").font(crate::theme::typography::strong()));
                let draft = &mut self.manage.new_param;
                egui::Grid::new("ferro_new_parameter")
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.label("Key");
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut draft.key)
                                .hint_text("company.topic.name")
                                .desired_width(220.0),
                        );
                        crate::ui::drawn::note(ui, "parameters:key", "Key", r.rect);
                        ui.end_row();
                        ui.label("Data type");
                        data_type_combo(ui, "new", &mut draft.data_type);
                        ui.end_row();
                        ui.label("Group");
                        group_combo(ui, "new", &mut draft.group);
                        ui.end_row();
                        ui.label("Binding");
                        binding_combo(ui, "new", &mut draft.binding);
                        ui.end_row();
                        ui.label("Description");
                        ui.add(egui::TextEdit::singleline(&mut draft.description).desired_width(220.0));
                        ui.end_row();
                    });
                let key = draft.key.trim().to_string();
                let r = ui.add_enabled(!key.is_empty(), egui::Button::new("Add parameter"));
                crate::ui::drawn::note(ui, "parameters:add", "Add parameter", r.rect);
                if r.clicked() {
                    run.extend(cmd(
                        "set_parameter_definition",
                        json!({"key": key, "data_type": draft.data_type, "group": draft.group,
                               "binding": draft.binding, "description": draft.description.trim()}),
                    ));
                    *draft = ParamDraft::default();
                }
            });
        self.manage.parameters_open = open;
        for c in run {
            self.run(c);
        }
    }

    /// Load Family: cards with a thumbnail per family, a filter and
    /// *Open file…* for any `.ffa`.
    fn load_family_window(&mut self, ctx: &egui::Context) {
        let mut open = self.manage.load_family_open;
        if !open {
            self.manage.library = None;
            return;
        }
        let items = self.manage.library.get_or_insert_with(scan_library);
        let loaded: BTreeSet<ferro_core::Uid> = self
            .session
            .doc()
            .elements()
            .filter_map(|e| e.as_family().map(|f| f.family.uid))
            .collect();
        let filter = self.manage.filter.to_lowercase();
        let mut load: Option<FamilyPackage> = None;
        let mut pick_file = false;
        let mine = user_families_dir();
        let theme_ink = ctx.global_style().visuals.text_color();
        let card_fill = ctx.global_style().visuals.extreme_bg_color;
        crate::ui::windows::centred(egui::Window::new("Load Family"), ctx)
            .open(&mut open)
            .resizable(true)
            .default_width(620.0)
            .default_height(480.0)
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.manage.filter)
                            .hint_text("Filter by name or category")
                            .desired_width(240.0),
                    );
                    if ui
                        .button("Open file…")
                        .on_hover_text("Load any .ffa family file")
                        .clicked()
                    {
                        pick_file = true;
                    }
                });
                if let Some(m) = &mine {
                    ui.label(
                        RichText::new(format!("Your families folder: {}", m.display())).weak(),
                    );
                }
                egui::ScrollArea::vertical().show(ui, |ui| {
                    let mut last = None;
                    for it in items.iter().filter(|it| {
                        filter.is_empty()
                            || it.name.to_lowercase().contains(&filter)
                            || crate::ui::category_label(it.category)
                                .to_lowercase()
                                .contains(&filter)
                    }) {
                        if last != Some(it.source) {
                            ui.add_space(4.0);
                            ui.label(RichText::new(it.source.label()).font(crate::theme::typography::strong()));
                            last = Some(it.source);
                        }
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(64.0), egui::Sense::hover());
                            let painter = ui.painter_at(rect);
                            painter.rect_filled(rect, 4.0, card_fill);
                            let inner = rect.shrink(6.0);
                            let at = |q: [f32; 2]| {
                                Pos2::new(
                                    inner.min.x + q[0] * inner.width(),
                                    inner.min.y + q[1] * inner.height(),
                                )
                            };
                            if it.edges.is_empty() {
                                crate::ui::icons::paint(
                                    &painter,
                                    inner,
                                    crate::ui::icons::Icon::FamilyPlace,
                                    theme_ink,
                                );
                            }
                            for [a, b] in &it.edges {
                                painter.line_segment([at(*a), at(*b)], Stroke::new(1.0, theme_ink));
                            }
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&it.name).font(crate::theme::typography::strong()));
                                ui.label(
                                    RichText::new(format!(
                                        "{} · {} type(s)",
                                        crate::ui::category_label(it.category),
                                        it.package.types.len().max(1)
                                    ))
                                    .weak(),
                                );
                                let again = loaded.contains(&it.package.family.uid);
                                let r = ui.button(if again { "Reload" } else { "Load" });
                                crate::ui::drawn::note(ui, &format!("load_family:{}", it.name), &it.name, r.rect);
                                if r
                                    .on_hover_text(if again {
                                        "Reload: new parameters and types arrive, the project's type values stay"
                                    } else {
                                        "Load the family and its types into the project"
                                    })
                                    .clicked()
                                {
                                    load = Some(it.package.clone());
                                }
                            });
                        });
                    }
                });
            });
        self.manage.load_family_open = open;
        if pick_file {
            let mut dialog = rfd::FileDialog::new().add_filter("Ferro family", &["ffa"]);
            if let Some(m) = mine.filter(|m| m.is_dir()) {
                dialog = dialog.set_directory(m);
            }
            if let Some(p) = dialog.pick_file() {
                match ferro_io::load_ffa(&p) {
                    Ok(f) => load = Some(f.package()),
                    Err(e) => self.say(format!("Could not read {}: {e}", p.display()), true),
                }
            }
        }
        if let Some(pkg) = load {
            let name = pkg.family.name.clone();
            if let Some(c) = load_command(&pkg) {
                if self.run(c) {
                    self.say(format!("Loaded family {name}"), false);
                }
            }
        }
    }

    /// Tag All Not Tagged: taggable categories present in the model,
    /// all ticked at first, and a leader choice.
    fn tag_all_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.manage.tag_all.take() else {
            return;
        };
        let Some(view) = self.active_view() else {
            self.say("Open a view first", true);
            return;
        };
        let present: BTreeSet<Category> = self
            .doc()
            .elements()
            .map(|e| e.category)
            .filter(|c| ferro_core::model::annotation_tag::is_taggable_category(*c))
            .collect();
        if !d.started {
            d.chosen = present.clone();
            d.started = true;
        }
        let mut open = true;
        let mut go = false;
        let mut cancel = false;
        crate::ui::windows::centred(egui::Window::new("Tag All Not Tagged"), ctx)
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(format!("In the view {}:", self.active_view_label()));
                if present.is_empty() {
                    ui.label(RichText::new("Nothing taggable in the model yet.").weak());
                }
                for c in &present {
                    let mut on = d.chosen.contains(c);
                    let label = crate::ui::category_label(*c);
                    let r = ui.checkbox(&mut on, label.as_str());
                    crate::ui::drawn::note(ui, &format!("tag_all:{label}"), &label, r.rect);
                    if r.changed() {
                        if on {
                            d.chosen.insert(*c);
                        } else {
                            d.chosen.remove(c);
                        }
                    }
                }
                ui.checkbox(&mut d.leader, "Leader");
                ui.horizontal(|ui| {
                    let r = ui.add_enabled(!d.chosen.is_empty(), egui::Button::new("Tag"));
                    crate::ui::drawn::note(ui, "tag_all:tag", "Tag", r.rect);
                    if r.clicked() {
                        go = true;
                    }
                    if ui.button("Cancel").clicked() {
                        cancel = true;
                    }
                });
            });
        if go {
            let cats: Vec<Category> = d.chosen.iter().copied().collect();
            if let Some(c) = cmd(
                "create_annotation_tags",
                json!({"view": view, "categories": cats, "leader": d.leader}),
            ) {
                self.run(c);
            }
            return;
        }
        if open && !cancel {
            self.manage.tag_all = Some(d);
        }
    }
}

fn data_type_name(t: ParameterDataType) -> String {
    match t {
        ParameterDataType::Quantity(s) => format!("Quantity: {}", s.id().replace('_', " ")),
        ParameterDataType::Integer => "Integer".into(),
        ParameterDataType::Bool => "Yes / No".into(),
        ParameterDataType::Text => "Text".into(),
        ParameterDataType::Tags => "Tags".into(),
        ParameterDataType::ElementRef => "Element".into(),
    }
}

fn data_type_combo(ui: &mut egui::Ui, salt: &str, v: &mut ParameterDataType) {
    egui::ComboBox::from_id_salt(format!("ferro_dt_{salt}"))
        .selected_text(data_type_name(*v))
        .height(320.0)
        .show_ui(ui, |ui| {
            for t in data_types() {
                ui.selectable_value(v, t, data_type_name(t));
            }
        });
}

fn group_combo(ui: &mut egui::Ui, salt: &str, v: &mut ParameterGroup) {
    egui::ComboBox::from_id_salt(format!("ferro_pg_{salt}"))
        .selected_text(v.label())
        .show_ui(ui, |ui| {
            for g in ParameterGroup::ALL {
                ui.selectable_value(v, g, g.label());
            }
        });
}

fn binding_combo(ui: &mut egui::Ui, salt: &str, v: &mut ParameterBinding) {
    egui::ComboBox::from_id_salt(format!("ferro_pb_{salt}"))
        .selected_text(match v {
            ParameterBinding::Instance => "Instance",
            ParameterBinding::Type => "Type",
        })
        .show_ui(ui, |ui| {
            ui.selectable_value(v, ParameterBinding::Instance, "Instance");
            ui.selectable_value(v, ParameterBinding::Type, "Type");
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::model::Document;
    use ferro_core::ops::{ExecContext, SequentialIds};
    use ferro_core::Session;

    fn session() -> Session {
        Session::new(Document::new("t"), Box::new(SequentialIds::new(1)))
    }

    fn exec(s: &mut Session, c: AnyCommand) -> Value {
        s.execute(c, &ExecContext::user()).expect("runs").output
    }

    #[test]
    fn the_standard_library_loads_with_thumbnails() {
        let items = scan_library();
        let standard: Vec<&LibraryItem> = items
            .iter()
            .filter(|i| i.source == Source::Standard)
            .collect();
        assert!(standard.len() >= 2 + 24, "door, window and fittings");
        let door = standard
            .iter()
            .find(|i| i.category == Category::Doors)
            .expect("basic door");
        assert!(door.edges.len() >= 12, "a door thumbnail has edges");
        for i in &standard {
            for [a, b] in &i.edges {
                for q in [a, b] {
                    assert!(q.iter().all(|v| (-1e-4..=1.0001).contains(v)), "{}", i.name);
                }
            }
        }
        // Each one loads as one undo step.
        let mut s = session();
        for it in standard.iter().take(3) {
            let before = s.doc().clone();
            exec(&mut s, load_command(&it.package).expect("command"));
            assert!(s.doc().elements().any(|e| e
                .as_family()
                .is_some_and(|f| f.family.uid == it.package.family.uid)));
            s.undo().expect("undo");
            assert_eq!(s.doc().elements().count(), before.elements().count());
            s.redo().expect("redo");
        }
    }

    #[test]
    fn user_folder_families_are_found_once() {
        let dir = std::env::temp_dir().join(format!("ferro-fam-{}", std::process::id()));
        let sub = dir.join("doors");
        std::fs::create_dir_all(&sub).expect("dir");
        // The same door as the standard one is listed once (same uid).
        std::fs::write(
            sub.join("door.ffa"),
            ferro_core::model::family::BASIC_DOOR_FFA,
        )
        .expect("write");
        let mut files = Vec::new();
        ffa_files(&dir, 4, &mut files);
        assert_eq!(files.len(), 1);
        // Too deep is skipped; non-.ffa files are skipped.
        std::fs::write(dir.join("notes.txt"), "x").expect("write");
        let mut files = Vec::new();
        ffa_files(&dir, 0, &mut files);
        assert!(files.is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn project_parameters_round_trip_through_set_parameter_definition() {
        let mut s = session();
        let c = cmd(
            "set_parameter_definition",
            json!({"key": "acme.energy.rating", "data_type": {"quantity": "u_value"},
                   "group": "analysis", "binding": "type", "description": "U"}),
        )
        .expect("command");
        exec(&mut s, c);
        let d = s.doc().project().parameter_definitions[0].clone();
        assert_eq!(
            d.data_type,
            ParameterDataType::Quantity(QuantitySpec::UValue)
        );
        let uid = d.uid;
        // An edit is an upsert keyed by key: same uid, new group.
        let mut e = d.clone();
        e.group = ParameterGroup::Data;
        e.description = "Rating".into();
        exec(&mut s, definition_command(&e).expect("command"));
        let d2 = &s.doc().project().parameter_definitions[0];
        assert_eq!(
            (d2.uid, d2.group, d2.description.as_str()),
            (uid, ParameterGroup::Data, "Rating")
        );
        assert_eq!(s.doc().project().parameter_definitions.len(), 1);
        s.undo().expect("undo");
        assert_eq!(
            s.doc().project().parameter_definitions[0].group,
            ParameterGroup::Analysis
        );
        // Every offered data type is accepted by the command.
        for (i, t) in data_types().into_iter().enumerate() {
            let c = cmd(
                "set_parameter_definition",
                json!({"key": format!("acme.types.t{i}"), "data_type": t}),
            )
            .unwrap_or_else(|| panic!("{t:?}"));
            exec(&mut s, c);
        }
    }

    /// Seven points per character, like a body font.
    fn seven_per_char(s: &str) -> f32 {
        s.chars().count() as f32 * 7.0
    }

    #[test]
    fn phase_columns_fit_their_content_within_bounds() {
        let [name, start, end] = phase_column_widths(&[], &[], seven_per_char);
        assert!(
            (name - PHASE_NAME_WIDTH.0).abs() < 1e-3,
            "empty list: minimum"
        );
        assert!(start >= seven_per_char(DATE_HINT) + PHASE_CELL_PAD - 1e-3);
        assert!((start - end).abs() < 1e-3);

        let [name, ..] =
            phase_column_widths(&["Existing", "New Construction"], &[], seven_per_char);
        assert!(name >= seven_per_char("New Construction") + PHASE_CELL_PAD - 1e-3);

        let long = "x".repeat(60);
        let [name, ..] = phase_column_widths(&[long.as_str()], &[], seven_per_char);
        assert!(
            (name - PHASE_NAME_WIDTH.1).abs() < 1e-3,
            "60 characters: maximum"
        );

        let [w, ..] = phase_column_widths(&["Existing"], &["2026-12-02"], |_| 0.0);
        assert!(w >= PHASE_NAME_WIDTH.0, "never under the minimum");
    }

    #[test]
    fn phases_rename_reorder_and_delete_with_merge() {
        let mut s = session();
        let id =
            |v: Value| -> ElementId { serde_json::from_value(v["element"].clone()).expect("id") };
        let a = id(exec(
            &mut s,
            cmd("create_phase", json!({"name": "Existing"})).expect("c"),
        ));
        let b = id(exec(
            &mut s,
            cmd("create_phase", json!({"name": "New"})).expect("c"),
        ));
        exec(
            &mut s,
            cmd("set_phase", json!({"phase": b, "name": "Stage 2"})).expect("c"),
        );
        exec(
            &mut s,
            cmd("set_phase", json!({"phase": b, "position": 0})).expect("c"),
        );
        let order: Vec<ElementId> = s.doc().phases().iter().map(|e| e.id).collect();
        assert_eq!(order, vec![b, a]);
        assert_eq!(
            s.doc().get(b).and_then(|e| e.name.clone()).as_deref(),
            Some("Stage 2")
        );
        exec(
            &mut s,
            cmd("delete_phase", json!({"phase": a, "merge_into": b})).expect("c"),
        );
        assert_eq!(s.doc().phases().len(), 1);
        s.undo().expect("undo");
        assert_eq!(s.doc().phases().len(), 2);
    }
}
