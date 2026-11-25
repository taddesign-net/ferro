//! The command registry (ADR 0022): every user-facing function of the app is
//! one [`RegistryEntry`] in [`ENTRIES`], with its stable id, label, icon,
//! tooltip, keymap target, AutoCAD aliases, enabled rule and what it runs.
//! The Ribbon ([`RIBBON`]), the Tool Strip ([`TOOL_STRIP`]), the Quick
//! Access Toolbar ([`QUICK_ACCESS`]), the File menu ([`FILE_MENU`]), the
//! command palette and type-to-search are all drawn from this one table.
//!
//! The tests at the bottom fail the build when a tool, a keymap target, a
//! palette create entry, an app command or a user-verb MCP tool has no entry
//! with a Ribbon placement, or when a placement names no entry.

use super::command_search::SearchAction;
use super::icons::Icon;
use super::ribbon::RibbonTab;
use super::tool_strip;
use crate::app::FerroApp;
use crate::app_settings::OrbitStyle;
use crate::keymap::{KeyScheme, Target};
use eframe::egui;
use ferro_core::model::DisplayStyle;
use ferro_core::ops::phase_commands::RenovationStatus;

/// One of the six standard 3D view directions of the View tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StandardView {
    Iso,
    Top,
    Front,
    Right,
    Back,
    Left,
}

impl StandardView {
    /// Camera yaw and pitch, degrees.
    pub fn yaw_pitch(self) -> (f64, f64) {
        match self {
            StandardView::Iso => (-60.0, 30.0),
            StandardView::Top => (-90.0, 89.9),
            StandardView::Front => (-90.0, 0.0),
            StandardView::Right => (0.0, 0.0),
            StandardView::Back => (90.0, 0.0),
            StandardView::Left => (180.0, 0.0),
        }
    }
}

/// An app function that is neither a tool nor a keymap target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppCommand {
    /// Revit Copy: the copy follows the cursor, click to place.
    Copy,
    CopyToClipboard,
    Paste,
    SelectAll,
    ClearSelection,
    /// Double-click equivalent: Form editing or type editing.
    EditInPlace,
    Undo,
    Redo,
    Save,
    SaveAs,
    Open,
    NewProject,
    Home,
    ExportObj,
    ExportGltf,
    ExportIfc,
    ProjectSettings,
    ReportProblem,
    About,
    SectionBox,
    ClearSection,
    PlanSection,
    FlipSection,
    New3dView,
    ResetLayout,
    ShowVoids,
    Parallel,
    StandardView(StandardView),
    DisplayStyle(DisplayStyle),
    Orbit(OrbitStyle),
    KeyScheme(KeyScheme),
    Palette,
    Materials,
    Phases,
    DesignOptions,
    Renovate(RenovationStatus),
    AiConsole,
    ManagePlugins,
    ReloadPlugins,
    NewPlugin,
    /// A model curve edit on the selection with default values (ADR 0014 §7).
    CurveEdit(CurveEdit),
    /// Enable worksharing, or open the Project Browser's Worksets (ADR 0020).
    Worksets,
    /// Cap the open ends of the selected MEP curves, else of all (ADR 0019).
    MepCaps,
    /// Place the fittings again at the ends of the selected MEP curves.
    RegenerateMepFittings,
}

/// A model curve edit of the Curves menu: each runs its `verb_curves`
/// command on the selected model lines with the defaults below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurveEdit {
    /// Split at the middle.
    Split,
    /// Extend the end by 1000 mm.
    Extend,
    /// Merge into one curve.
    Merge,
    /// Fillet two curves with a 500 mm radius.
    Fillet,
    /// Chamfer two curves by 500 mm.
    Chamfer,
    /// Blend the end of the first into the start of the second.
    Blend,
    /// Offset by 500 mm.
    Offset,
    /// Rebuild through 10 points.
    Rebuild,
    /// Divide into 4 equal curves.
    Divide,
}

impl CurveEdit {
    /// Every curve edit, in menu order.
    pub const ALL: [CurveEdit; 9] = [
        CurveEdit::Split,
        CurveEdit::Extend,
        CurveEdit::Merge,
        CurveEdit::Fillet,
        CurveEdit::Chamfer,
        CurveEdit::Blend,
        CurveEdit::Offset,
        CurveEdit::Rebuild,
        CurveEdit::Divide,
    ];

    /// How many model lines it needs: (fewest, most).
    fn arity(self) -> (usize, usize) {
        match self {
            CurveEdit::Fillet | CurveEdit::Chamfer | CurveEdit::Blend => (2, 2),
            CurveEdit::Merge => (2, usize::MAX),
            _ => (1, usize::MAX),
        }
    }

    /// The command for `curves` (mm).
    fn command(self, curves: &[ferro_core::ElementId]) -> Option<ferro_core::AnyCommand> {
        use serde_json::json;
        let (name, args) = match self {
            CurveEdit::Split => ("split_curves", json!({"curves": curves, "params": [0.5]})),
            CurveEdit::Extend => (
                "extend_curves",
                json!({"curves": curves, "curve_end": "end", "length": 1000.0}),
            ),
            CurveEdit::Merge => ("merge_curves", json!({ "curves": curves })),
            CurveEdit::Fillet => ("fillet_curves", json!({"curves": curves, "radius": 500.0})),
            CurveEdit::Chamfer => (
                "chamfer_curves",
                json!({"curves": curves, "distance": 500.0}),
            ),
            CurveEdit::Blend => (
                "blend_curves",
                json!({"first": {"curve": curves.first()?, "end": "end"},
                       "second": {"curve": curves.get(1)?, "end": "start"}}),
            ),
            CurveEdit::Offset => (
                "offset_curves",
                json!({"curves": curves, "distance": 500.0}),
            ),
            CurveEdit::Rebuild => (
                "rebuild_curves",
                json!({"curves": curves, "point_count": 10}),
            ),
            CurveEdit::Divide => (
                "divide_curves",
                json!({"curves": curves, "count": 4, "split": true}),
            ),
        };
        ferro_core::AnyCommand::from_tool(name, &args).ok()
    }
}

/// The selected model lines, in id order.
fn selected_model_curves(app: &FerroApp) -> Vec<ferro_core::ElementId> {
    let doc = app.doc();
    let mut v: Vec<_> = app
        .selection
        .iter()
        .copied()
        .filter(|id| {
            doc.get(*id)
                .is_some_and(|e| matches!(e.body, ferro_core::ElementBody::ModelCurve(_)))
        })
        .collect();
    v.sort();
    v
}

/// The selected MEP curves, in id order.
fn selected_mep_curves(app: &FerroApp) -> Vec<ferro_core::ElementId> {
    let doc = app.doc();
    let mut v: Vec<_> = app
        .selection
        .iter()
        .copied()
        .filter(|id| {
            doc.get(*id)
                .is_some_and(|e| matches!(e.body, ferro_core::ElementBody::MepCurve(_)))
        })
        .collect();
    v.sort();
    v
}

/// Disabled reason shared by commands that act on the selection.
const SELECT_FIRST: &str = "Select elements first";

/// Disabled reason of drawing tools outside a Form with a selection.
pub const DRAW_GATE: &str =
    "Draws when nothing is selected or inside a Form being edited (double-click a Form, or Edit freely in the banner of an edited wall or floor)";

fn ok_if(cond: bool, why: &'static str) -> Result<(), &'static str> {
    if cond {
        Ok(())
    } else {
        Err(why)
    }
}

/// The one selected element, if exactly one is selected.
pub fn single_selected(app: &FerroApp) -> Option<ferro_core::ElementId> {
    let mut it = app.selection.iter();
    match (it.next(), it.next()) {
        (Some(id), None) => Some(*id),
        _ => None,
    }
}

impl AppCommand {
    /// Variant number, one per variant (the registry test checks that
    /// [`AppCommand::all`] covers every number).
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn ordinal(self) -> u8 {
        use AppCommand as C;
        match self {
            C::Copy => 0,
            C::CopyToClipboard => 1,
            C::Paste => 2,
            C::SelectAll => 3,
            C::ClearSelection => 4,
            C::EditInPlace => 5,
            C::Undo => 6,
            C::Redo => 7,
            C::Save => 8,
            C::SaveAs => 9,
            C::Open => 10,
            C::NewProject => 11,
            C::Home => 12,
            C::ExportObj => 13,
            C::ExportGltf => 14,
            C::ExportIfc => 15,
            C::ProjectSettings => 16,
            C::ReportProblem => 17,
            C::About => 18,
            C::SectionBox => 19,
            C::ClearSection => 20,
            C::PlanSection => 21,
            C::FlipSection => 22,
            C::New3dView => 23,
            C::ResetLayout => 24,
            C::ShowVoids => 25,
            C::Parallel => 26,
            C::StandardView(_) => 27,
            C::DisplayStyle(_) => 28,
            C::Orbit(_) => 29,
            C::KeyScheme(_) => 30,
            C::Palette => 31,
            C::Materials => 32,
            C::Phases => 33,
            C::DesignOptions => 34,
            C::Renovate(_) => 35,
            C::AiConsole => 36,
            C::ManagePlugins => 37,
            C::ReloadPlugins => 38,
            C::NewPlugin => 39,
            C::CurveEdit(_) => 40,
            C::Worksets => 41,
            C::MepCaps => 42,
            C::RegenerateMepFittings => 43,
        }
    }

    /// Every app command, parameters expanded.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn all() -> Vec<AppCommand> {
        use AppCommand as C;
        let mut v = vec![
            C::Copy,
            C::CopyToClipboard,
            C::Paste,
            C::SelectAll,
            C::ClearSelection,
            C::EditInPlace,
            C::Undo,
            C::Redo,
            C::Save,
            C::SaveAs,
            C::Open,
            C::NewProject,
            C::Home,
            C::ExportObj,
            C::ExportGltf,
            C::ExportIfc,
            C::ProjectSettings,
            C::ReportProblem,
            C::About,
            C::SectionBox,
            C::ClearSection,
            C::PlanSection,
            C::FlipSection,
            C::New3dView,
            C::ResetLayout,
            C::ShowVoids,
            C::Parallel,
            C::Palette,
            C::Materials,
            C::Phases,
            C::DesignOptions,
            C::AiConsole,
            C::ManagePlugins,
            C::ReloadPlugins,
            C::NewPlugin,
            C::Worksets,
            C::MepCaps,
            C::RegenerateMepFittings,
        ];
        v.extend(CurveEdit::ALL.map(C::CurveEdit));
        v.extend(
            [
                StandardView::Iso,
                StandardView::Top,
                StandardView::Front,
                StandardView::Right,
                StandardView::Back,
                StandardView::Left,
            ]
            .map(C::StandardView),
        );
        v.extend(DisplayStyle::ALL.map(C::DisplayStyle));
        v.extend(OrbitStyle::ALL.map(C::Orbit));
        v.extend(KeyScheme::ALL.map(C::KeyScheme));
        v.extend(
            [
                RenovationStatus::Existing,
                RenovationStatus::Demolish,
                RenovationStatus::New,
            ]
            .map(C::Renovate),
        );
        v
    }

    /// `Ok` when the command can run now, else why not.
    pub fn available(self, app: &FerroApp) -> Result<(), &'static str> {
        use AppCommand as C;
        let any = !app.selection.is_empty();
        match self {
            C::Copy | C::CopyToClipboard | C::Renovate(_) => ok_if(any, SELECT_FIRST),
            C::Paste => ok_if(!app.clipboard.is_empty(), "Copy elements first"),
            C::EditInPlace => ok_if(single_selected(app).is_some(), "Select one element"),
            C::Undo => ok_if(app.can_undo_now(), "Nothing to undo"),
            C::Redo => ok_if(app.can_redo_now(), "Nothing to redo"),
            C::FlipSection => ok_if(app.section.is_some(), "No section plane"),
            C::ClearSection => ok_if(
                app.section_state().is_some(),
                "No section plane or box in this 3D view",
            ),
            C::CurveEdit(c) => {
                let (lo, hi) = c.arity();
                let n = selected_model_curves(app).len();
                match (lo, hi) {
                    (2, 2) => ok_if(n == 2, "Select two model lines"),
                    (2, _) => ok_if(n >= 2, "Select two or more model lines"),
                    _ => ok_if(n >= 1, "Select model lines first"),
                }
            }
            C::RegenerateMepFittings => ok_if(
                !selected_mep_curves(app).is_empty(),
                "Select pipes, ducts, cable trays or conduits first",
            ),
            _ => Ok(()),
        }
    }

    /// Whether the command's toggle or choice is on now.
    pub fn is_on(self, app: &FerroApp) -> bool {
        use AppCommand as C;
        match self {
            C::SectionBox => app
                .section_state()
                .is_some_and(|s| s.box_active && s.section_box.is_some()),
            C::Parallel => app.camera.parallel,
            C::ShowVoids => app.show_voids,
            C::DisplayStyle(s) => app.display_style() == s,
            C::Orbit(s) => app.settings.orbit_style == s,
            C::KeyScheme(s) => app.keymap.scheme == s,
            _ => false,
        }
    }

    /// A tooltip that depends on the app state, else `None`.
    fn tip_now(self, app: &FerroApp) -> Option<String> {
        use AppCommand as C;
        match self {
            C::Undo => app.undo_list().first().map(|n| format!("Undo {n}")),
            C::Redo => app.redo_list().first().map(|n| format!("Redo {n}")),
            C::SectionBox if self.is_on(app) => {
                Some("Turn the section box of this 3D view off".into())
            }
            C::ClearSelection => Some(format!(
                "Clear the selection ({} selected, Esc)",
                app.selection.len()
            )),
            _ => None,
        }
    }

    /// A label that depends on the app state, else `None`.
    fn label_now(self, app: &FerroApp) -> Option<&'static str> {
        match self {
            AppCommand::EditInPlace => {
                let form = single_selected(app)
                    .is_some_and(|id| app.doc().get(id).is_some_and(|e| e.as_form().is_some()));
                Some(if form { "Edit Form" } else { "Edit type" })
            }
            _ => None,
        }
    }
}

/// What an entry runs.
#[derive(Clone, Copy)]
pub enum Run {
    /// A tool or a keymap command (Hide, Pin, Delete…).
    Target(Target),
    /// A palette create entry, by its stable id (`palette_create::ENTRIES`).
    Create(&'static str),
    /// An app command.
    App(AppCommand),
    /// Heads a dropdown of other entries ([`Slot::Menu`]); runs nothing.
    Menu,
    /// Draws its own control (a dropdown or a list that changes at run
    /// time); not in the palette.
    Widget(fn(&mut FerroApp, &mut egui::Ui, &RegistryEntry)),
    /// A control of the View Control Bar ([`VIEW_CONTROL_BAR`]), drawn by
    /// the bar with this entry's icon and tooltip; not in the palette.
    Bar,
    /// Shown disabled with this reason until the feature lands.
    Pending(&'static str),
}

/// One user-facing function and everything its UI needs.
#[derive(Clone, Copy)]
pub struct RegistryEntry {
    /// Stable id (snake_case), never renamed once released.
    pub id: &'static str,
    /// Ribbon and Tool Strip label (glossary wording).
    pub label: &'static str,
    /// Palette and type-to-search name when it differs from `label`.
    pub long: &'static str,
    pub icon: Icon,
    /// Tooltip; the keymap shortcut is appended when there is one.
    pub tip: &'static str,
    pub run: Run,
    /// AutoCAD command aliases (upper case).
    pub aliases: &'static [&'static str],
    /// MCP tools (the same `verb_noun` commands) this function runs.
    #[cfg_attr(not(test), allow(dead_code))]
    pub mcp: &'static [&'static str],
    /// A fixed app shortcut shown beside it (Ctrl+S), not from the keymap.
    pub shortcut: &'static str,
}

const E: RegistryEntry = RegistryEntry {
    id: "",
    label: "",
    long: "",
    icon: Icon::Select,
    tip: "",
    run: Run::Pending(""),
    aliases: &[],
    mcp: &[],
    shortcut: "",
};

/// An entry with no id: what a lookup of a missing id falls back to.
pub const BLANK: RegistryEntry = E;

/// What an entry looks like now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryState {
    /// `Err(reason)` when the entry is disabled.
    pub enabled: Result<(), &'static str>,
    /// Shown selected (the running tool, a toggle that is on).
    pub on: bool,
}

impl RegistryEntry {
    /// The palette and type-to-search name.
    pub fn search_label(&self) -> &'static str {
        if let Run::Create(id) = self.run {
            if let Some(i) = super::palette_create::index_of(id) {
                return super::palette_create::label(i);
            }
        }
        if self.long.is_empty() {
            self.label
        } else {
            self.long
        }
    }

    /// The label to draw now.
    pub fn label_now(&self, app: &FerroApp) -> &'static str {
        match self.run {
            Run::App(c) => c.label_now(app).unwrap_or(self.label),
            _ => self.label,
        }
    }

    /// The keymap target, for tools, keymap commands and create entries.
    pub fn target(&self) -> Option<Target> {
        match self.run {
            Run::Target(t) => Some(t),
            Run::Create(id) => super::palette_create::index_of(id).map(Target::Create),
            _ => None,
        }
    }

    /// What the palette runs for this entry; `None` for menus, widgets and
    /// pending entries (not listed).
    pub fn action(&self) -> Option<SearchAction> {
        match self.run {
            Run::App(c) => Some(SearchAction::Command(c)),
            _ => self.target().map(SearchAction::Target),
        }
    }

    /// The fixed shortcut as this platform writes it: Cmd for Ctrl on
    /// macOS ("Cmd+Z"), else as written ("Ctrl+Z").
    pub fn shortcut_now(&self) -> String {
        platform_shortcut(self.shortcut, cfg!(target_os = "macos"))
    }

    /// Enabled state and selected state now.
    pub fn state(&self, app: &FerroApp) -> EntryState {
        let (enabled, on) = match self.run {
            Run::Target(t) => target_state(app, t),
            Run::App(c) => (c.available(app), c.is_on(app)),
            Run::Pending(why) => (Err(why), false),
            Run::Create(_) | Run::Menu | Run::Widget(_) | Run::Bar => (Ok(()), false),
        };
        EntryState { enabled, on }
    }

    /// Tooltip with the shortcut: "Wall (WA)".
    pub fn tooltip(&self, app: &FerroApp) -> String {
        let base = match self.run {
            Run::App(c) => c.tip_now(app),
            _ => None,
        }
        .unwrap_or_else(|| {
            if self.tip.is_empty() {
                self.label.to_string()
            } else {
                self.tip.to_string()
            }
        });
        let key = match self.target() {
            Some(t) => app.keymap.label_for(t),
            None => String::new(),
        };
        let key = match (key.is_empty(), self.shortcut.is_empty()) {
            (true, true) => return base,
            (false, true) => key,
            (true, false) => self.shortcut_now(),
            (false, false) => format!("{key}, {}", self.shortcut_now()),
        };
        format!("{base} ({key})")
    }
}

/// Enabled and selected state of a keymap target.
fn target_state(app: &FerroApp, t: Target) -> (Result<(), &'static str>, bool) {
    if let Some(k) = t.tool() {
        let running = app.tool.kind == k;
        let gate = tool_strip::tool_drawable(app, k);
        return (ok_if(running || gate, DRAW_GATE), running);
    }
    let any = !app.selection.is_empty();
    let pinned = |p: bool| {
        let doc = app.doc();
        app.selection
            .iter()
            .any(|id| doc.get(*id).is_some_and(|e| e.pinned == p))
    };
    let enabled = match t {
        Target::Hide => ok_if(any, SELECT_FIRST),
        Target::UnhideAll => ok_if(!app.hidden.is_empty(), "Nothing is hidden in this view"),
        Target::Delete => ok_if(any || !app.sub_sel.is_empty(), SELECT_FIRST),
        Target::Pin => ok_if(pinned(false), "Select unpinned elements first"),
        Target::Unpin => ok_if(pinned(true), "Select pinned elements first"),
        Target::HideCategory
        | Target::TemporaryHide
        | Target::TemporaryIsolate
        | Target::TemporaryHideCategory
        | Target::TemporaryIsolateCategory => ok_if(any, SELECT_FIRST),
        Target::ResetTemporaryHide => ok_if(
            app.temporary_view().is_active(),
            "Nothing is temporarily hidden",
        ),
        _ => Ok(()),
    };
    let on = t == Target::RevealHidden && app.temporary_view().reveal;
    (enabled, on)
}

/// `shortcut` with Cmd for Ctrl when `mac` ("Ctrl+Shift+Z" → "Cmd+Shift+Z").
pub fn platform_shortcut(shortcut: &str, mac: bool) -> String {
    if mac {
        shortcut.replace("Ctrl+", "Cmd+")
    } else {
        shortcut.to_string()
    }
}

/// The entry with stable id `id`.
pub fn get(id: &str) -> Option<&'static RegistryEntry> {
    ENTRIES.iter().find(|e| e.id == id)
}

/// The entry that runs keymap target `t` (tools included).
#[cfg_attr(not(test), allow(dead_code))]
pub fn of_target(t: Target) -> Option<&'static RegistryEntry> {
    ENTRIES.iter().find(|e| e.target() == Some(t))
}

/// Run entry `e` as a click on its button does.
pub fn invoke(app: &mut FerroApp, e: &RegistryEntry) {
    if e.state(app).enabled.is_err() {
        return;
    }
    if let Run::Target(t) = e.run {
        if let Some(k) = t.tool() {
            if app.tool.kind == k && t != Target::Select {
                return;
            }
        }
    }
    if let Some(a) = e.action() {
        app.run_search_action(a);
    }
}

impl FerroApp {
    /// Run an app command (from a button, the palette or type-to-search).
    pub(crate) fn run_app_command(&mut self, c: AppCommand) {
        use AppCommand as C;
        if !matches!(c, C::Undo | C::Redo) {
            self.end_command();
        }
        match c {
            C::Copy => {
                let mut v: Vec<_> = self.selection.iter().copied().collect();
                v.sort();
                self.clipboard = v;
                self.paste();
            }
            C::CopyToClipboard => {
                let mut v: Vec<_> = self.selection.iter().copied().collect();
                v.sort();
                let n = v.len();
                self.clipboard = v;
                self.say(format!("Copied {n} element(s)"), false);
            }
            C::Paste => self.paste(),
            C::SelectAll => {
                self.selection = self
                    .doc()
                    .elements()
                    .filter(|e| e.geometry().is_some())
                    .map(|e| e.id)
                    .collect();
            }
            C::ClearSelection => self.selection.clear(),
            C::EditInPlace => {
                if let Some(id) = single_selected(self) {
                    super::type_edit::on_double_click(self, id);
                }
            }
            C::Undo => self.undo(),
            C::Redo => self.redo(),
            C::Save => self.save(),
            C::SaveAs => self.save_as(),
            C::Open => self.open_dialog(),
            C::NewProject => self.new_document(),
            C::Home => self.show_start = true,
            C::ExportObj => self.export(false),
            C::ExportGltf => self.export(true),
            C::ExportIfc => self.export_ifc(),
            C::ProjectSettings => {
                self.project_settings.get_or_insert_with(Default::default);
            }
            C::ReportProblem => {
                self.report = Some(crate::app::ReportDraft::new(String::new(), None));
            }
            C::About => self.show_about = true,
            C::SectionBox => self.toggle_section_box(),
            C::ClearSection => {
                self.clear_section();
            }
            C::PlanSection => self.plan_section(),
            C::FlipSection => {
                if let Some(mut p) = self.section {
                    p.normal = -p.normal;
                    self.set_section(Some(p));
                }
            }
            C::New3dView => self.new_3d_view(),
            C::ResetLayout => super::dock::reset_layout(self),
            C::ShowVoids => self.show_voids = !self.show_voids,
            C::Parallel => self.camera.parallel = !self.camera.parallel,
            C::StandardView(v) => {
                let (yaw, pitch) = v.yaw_pitch();
                self.camera.set_view(yaw, pitch);
            }
            C::DisplayStyle(s) => self.set_display_style(s),
            C::Orbit(s) => {
                self.settings.orbit_style = s;
                if let Err(e) = self.settings.save() {
                    self.say(format!("Could not save the settings: {e}"), true);
                }
            }
            C::KeyScheme(s) => self.set_scheme(s),
            C::Palette => self.palette = Some(String::new()),
            C::Materials => super::dock::open_panel(self, super::dock::DockPanel::Materials),
            C::Phases | C::DesignOptions => {
                super::dock::open_panel(self, super::dock::DockPanel::ProjectBrowser)
            }
            C::Renovate(s) => self.renovate(s),
            C::AiConsole => super::ai::open(self),
            C::ManagePlugins => self.plugins.show_window = true,
            C::ReloadPlugins => {
                self.reload_plugins();
                self.say("Plugins reloaded", false);
            }
            C::NewPlugin => self.plugins.new_name = Some(String::new()),
            C::CurveEdit(c) => {
                let curves = selected_model_curves(self);
                if let Some(cmd) = c.command(&curves) {
                    self.run(cmd);
                }
            }
            C::Worksets => {
                if self.session.doc().is_workshared() {
                    super::dock::open_panel(self, super::dock::DockPanel::ProjectBrowser);
                } else {
                    self.enable_worksharing();
                }
            }
            C::MepCaps => {
                let elements = selected_mep_curves(self);
                if let Ok(cmd) = ferro_core::AnyCommand::from_tool(
                    "create_mep_caps",
                    &serde_json::json!({ "elements": elements }),
                ) {
                    self.run(cmd);
                }
            }
            C::RegenerateMepFittings => {
                let elements = selected_mep_curves(self);
                if let Ok(cmd) = ferro_core::AnyCommand::from_tool(
                    "regenerate_mep_fittings",
                    &serde_json::json!({ "elements": elements }),
                ) {
                    self.run(cmd);
                }
            }
        }
    }
}

// ------------------------------------------------------------ entries

use AppCommand as A;
use Run::{App, Bar, Create, Menu, Pending, Widget};

const fn tool(id: &'static str, label: &'static str, icon: Icon, t: Target) -> RegistryEntry {
    RegistryEntry {
        id,
        label,
        icon,
        run: Run::Target(t),
        ..E
    }
}

/// Every user-facing function. Order is the palette's tie order.
pub const ENTRIES: &[RegistryEntry] = &[
    // Select
    RegistryEntry {
        tip: "Modify: end the command and select (Esc)",
        ..tool("modify", "Modify", Icon::Select, Target::Select)
    },
    // Sketch tools
    RegistryEntry {
        tip: "Draw edges; closed loops make faces",
        aliases: &["L", "PL"],
        mcp: &["imprint_face"],
        ..tool("line", "Line", Icon::Line, Target::Line)
    },
    RegistryEntry {
        tip: "Draw a rectangular face",
        aliases: &["REC"],
        mcp: &["create_rectangle"],
        ..tool("rectangle", "Rectangle", Icon::Rectangle, Target::Rectangle)
    },
    RegistryEntry {
        tip: "Draw a circular face",
        aliases: &["C"],
        mcp: &["create_circle"],
        ..tool("circle", "Circle", Icon::Circle, Target::Circle)
    },
    RegistryEntry {
        tip: "Draw an arc by start, end and bulge",
        aliases: &["A"],
        ..tool("arc", "Arc", Icon::Arc, Target::Arc)
    },
    RegistryEntry {
        tip: "Draw a regular polygon face",
        aliases: &["POL"],
        mcp: &["create_polygon"],
        ..tool("polygon", "Polygon", Icon::Polygon, Target::Polygon)
    },
    RegistryEntry {
        tip: "Push or pull a face along its normal",
        aliases: &["EXT"],
        mcp: &["push_pull_face", "create_box"],
        ..tool("push_pull", "Push/Pull", Icon::PushPull, Target::PushPull)
    },
    // Modify tools
    RegistryEntry {
        tip: "Offset a face's edges inward or outward",
        aliases: &["O"],
        mcp: &["offset_face"],
        ..tool("offset", "Offset", Icon::Offset, Target::Offset)
    },
    RegistryEntry {
        tip: "Move the selection (Ctrl copies)",
        aliases: &["M"],
        mcp: &["move_elements", "move_geometry"],
        ..tool("move", "Move", Icon::Move, Target::Move)
    },
    RegistryEntry {
        tip: "Rotate the selection about a vertical axis",
        aliases: &["RO"],
        mcp: &["rotate_elements"],
        ..tool("rotate", "Rotate", Icon::Rotate, Target::Rotate)
    },
    RegistryEntry {
        tip: "Scale the selection about a base point",
        aliases: &["SC"],
        mcp: &["scale_elements"],
        ..tool("scale", "Scale", Icon::Scale, Target::Scale)
    },
    RegistryEntry {
        tip: "Mirror the selection: pick an axis edge, or two axis points",
        aliases: &["MI", "MM"],
        mcp: &["mirror_elements"],
        ..tool("mirror", "Mirror", Icon::Mirror, Target::Mirror)
    },
    RegistryEntry {
        tip: "Align: pick the reference edge or face, then the edge or face to move",
        aliases: &["AL"],
        mcp: &["align_elements"],
        ..tool("align", "Align", Icon::Align, Target::Align)
    },
    RegistryEntry {
        tip: "Erase edges and faces (inside a Form) or elements",
        aliases: &["E"],
        mcp: &["erase_edges", "erase_faces"],
        ..tool("eraser", "Eraser", Icon::Eraser, Target::Eraser)
    },
    RegistryEntry {
        tip: "Paint a material on faces or elements",
        ..tool("paint", "Paint", Icon::Paint, Target::Paint)
    },
    RegistryEntry {
        tip: "Measure distances and draw guides",
        aliases: &["DI"],
        ..tool("tape", "Tape Measure", Icon::Tape, Target::Tape)
    },
    RegistryEntry {
        tip: "Place a section plane on a face",
        ..tool("section", "Section Plane", Icon::Section, Target::Section)
    },
    // Building elements
    RegistryEntry {
        tip: "Draw walls (exterior face on the left of the direction)",
        mcp: &["create_wall", "create_walls"],
        ..tool("wall", "Wall", Icon::Wall, Target::Wall)
    },
    RegistryEntry {
        tip: "Draw a floor by its boundary",
        mcp: &["create_floor"],
        ..tool("floor", "Floor", Icon::Floor, Target::Floor)
    },
    RegistryEntry {
        tip: "Place a door in a wall",
        mcp: &["create_opening"],
        ..tool("door", "Door", Icon::Door, Target::Door)
    },
    RegistryEntry {
        tip: "Place a window in a wall",
        mcp: &["create_opening"],
        ..tool("window", "Window", Icon::Window, Target::Window)
    },
    RegistryEntry {
        id: "roof",
        label: "Roof",
        icon: Icon::Roof,
        tip: "Roof by footprint (pick walls, or sketch in 3D) or by extrusion",
        run: Menu,
        ..E
    },
    RegistryEntry {
        tip: "Roof by footprint: pick walls (o= overhang, s= slope) or sketch the outline in 3D",
        mcp: &["create_roof"],
        ..tool("roof_by_footprint", "Roof", Icon::Roof, Target::Roof)
    },
    RegistryEntry {
        id: "roof_extrusion",
        label: "Roof by Extrusion",
        icon: Icon::RoofExtrusion,
        tip: "Gable roof extruded from a profile",
        run: Create("roof_extrusion"),
        ..E
    },
    RegistryEntry {
        tip: "Ceiling: click inside a room (h= height) or sketch in 3D",
        mcp: &["create_ceiling"],
        ..tool("ceiling", "Ceiling", Icon::Ceiling, Target::Ceiling)
    },
    RegistryEntry {
        tip: "Architectural column: click a point (top at the next level), a window over grids, or slanted in 3D",
        mcp: &["create_column"],
        ..tool("column", "Column", Icon::Column, Target::Column)
    },
    RegistryEntry {
        tip: "Stair: run from bottom to top in 3D (n= risers) or on the level",
        mcp: &["create_stair"],
        ..tool("stair", "Stair", Icon::Stair, Target::Stair)
    },
    RegistryEntry {
        tip: "Railing: draw its path on the level or in 3D",
        mcp: &["create_railing"],
        ..tool("railing", "Railing", Icon::Railing, Target::Railing)
    },
    RegistryEntry {
        tip: "Room: click inside a space bounded by walls and separation lines",
        mcp: &["create_room"],
        ..tool("room", "Room", Icon::Room, Target::Room)
    },
    RegistryEntry {
        id: "room_separation",
        label: "Room Separator",
        icon: Icon::RoomSeparation,
        tip: "Room separation lines (bound rooms without walls)",
        run: Create("room_separation"),
        mcp: &["create_room_separation_lines"],
        ..E
    },
    RegistryEntry {
        id: "model_line",
        label: "Model Line",
        icon: Icon::ModelLine,
        tip: "A model line on the active level",
        run: Create("model_line"),
        mcp: &["create_model_curve"],
        ..E
    },
    RegistryEntry {
        id: "curve_edits",
        label: "Curves",
        long: "Curve edits",
        icon: Icon::ModelLine,
        tip: "Split, extend, merge, fillet, chamfer, blend, offset, rebuild or divide the selected model lines",
        run: Menu,
        ..E
    },
    RegistryEntry {
        id: "curve_split",
        label: "Split",
        long: "Split curves",
        icon: Icon::Cut,
        tip: "Split the selected model lines at their middle",
        run: App(A::CurveEdit(CurveEdit::Split)),
        mcp: &["split_curves"],
        ..E
    },
    RegistryEntry {
        id: "curve_extend",
        label: "Extend",
        long: "Extend curves",
        icon: Icon::ModelLine,
        tip: "Extend the end of the selected model lines by 1000 mm",
        run: App(A::CurveEdit(CurveEdit::Extend)),
        mcp: &["extend_curves"],
        ..E
    },
    RegistryEntry {
        id: "curve_merge",
        label: "Merge",
        long: "Merge curves",
        icon: Icon::Join,
        tip: "Merge the selected model lines into one",
        run: App(A::CurveEdit(CurveEdit::Merge)),
        mcp: &["merge_curves"],
        ..E
    },
    RegistryEntry {
        id: "curve_fillet",
        label: "Fillet",
        long: "Fillet curves",
        icon: Icon::Arc,
        tip: "Fillet two model lines with a 500 mm radius",
        run: App(A::CurveEdit(CurveEdit::Fillet)),
        mcp: &["fillet_curves"],
        ..E
    },
    RegistryEntry {
        id: "curve_chamfer",
        label: "Chamfer",
        long: "Chamfer curves",
        icon: Icon::Polygon,
        tip: "Chamfer two model lines by 500 mm",
        run: App(A::CurveEdit(CurveEdit::Chamfer)),
        mcp: &["chamfer_curves"],
        ..E
    },
    RegistryEntry {
        id: "curve_blend",
        label: "Blend",
        long: "Blend curves",
        icon: Icon::Arc,
        tip: "Blend the end of the first model line into the start of the second",
        run: App(A::CurveEdit(CurveEdit::Blend)),
        mcp: &["blend_curves"],
        ..E
    },
    RegistryEntry {
        id: "curve_offset",
        label: "Offset",
        long: "Offset curves",
        icon: Icon::Offset,
        tip: "Offset the selected model lines by 500 mm",
        run: App(A::CurveEdit(CurveEdit::Offset)),
        mcp: &["offset_curves"],
        ..E
    },
    RegistryEntry {
        id: "curve_rebuild",
        label: "Rebuild",
        long: "Rebuild curves",
        icon: Icon::Reload,
        tip: "Rebuild the selected model lines through 10 points",
        run: App(A::CurveEdit(CurveEdit::Rebuild)),
        mcp: &["rebuild_curves"],
        ..E
    },
    RegistryEntry {
        id: "curve_divide",
        label: "Divide",
        long: "Divide curves",
        icon: Icon::Cut,
        tip: "Divide the selected model lines into 4 equal curves",
        run: App(A::CurveEdit(CurveEdit::Divide)),
        mcp: &["divide_curves"],
        ..E
    },
    RegistryEntry {
        id: "place_basic_door",
        label: "Door Family",
        icon: Icon::FamilyPlace,
        tip: "Load the Basic Door family and place it in a wall",
        run: Create("place_basic_door"),
        mcp: &["place_family_instance"],
        ..E
    },
    RegistryEntry {
        id: "place_basic_window",
        label: "Window Family",
        icon: Icon::FamilyPlace,
        tip: "Load the Basic Window family and place it in a wall",
        run: Create("place_basic_window"),
        mcp: &["place_family_instance"],
        ..E
    },
    RegistryEntry {
        id: "create_level",
        label: "Levels",
        long: "Create a level by name and elevation",
        icon: Icon::Level,
        tip: "Create a level by name and elevation",
        run: Widget(super::ribbon::level_widget),
        mcp: &["create_level"],
        ..E
    },
    RegistryEntry {
        tip: "Level: click a height or pick faces (3000 *4 adds four levels above the top one)",
        mcp: &["create_level"],
        ..tool("level", "Level", Icon::Level, Target::Level)
    },
    RegistryEntry {
        tip: "Grid: draw a line, or several in a row",
        mcp: &["create_grid"],
        ..tool("grid", "Grid", Icon::Grid, Target::Grid)
    },
    RegistryEntry {
        tip: "Reference plane: 2 points (vertical) or 3 points",
        mcp: &["create_reference_plane"],
        ..tool("reference_plane", "Reference Plane", Icon::ReferencePlane, Target::ReferencePlane)
    },
    // Structure
    RegistryEntry {
        id: "structural_column",
        label: "Structural Column",
        icon: Icon::StructuralColumn,
        tip: "Structural column from the active level to the next",
        run: Create("structural_column"),
        mcp: &["create_column"],
        ..E
    },
    RegistryEntry {
        tip: "Beam: on the level, by 2 points in 3D, or as a chain",
        mcp: &["create_beam"],
        ..tool("beam", "Beam", Icon::Beam, Target::Beam)
    },
    RegistryEntry {
        id: "foundation",
        label: "Foundation",
        icon: Icon::Foundation,
        tip: "Isolated footing, wall foundation or foundation slab",
        run: Menu,
        ..E
    },
    RegistryEntry {
        id: "foundation_isolated",
        label: "Isolated",
        long: "Isolated foundation",
        icon: Icon::Foundation,
        tip: "Isolated footing 1500 × 1500 on the active level",
        run: Create("foundation_isolated"),
        mcp: &["create_foundation"],
        ..E
    },
    RegistryEntry {
        id: "foundation_wall",
        label: "Wall",
        long: "Wall foundation",
        icon: Icon::Foundation,
        tip: "Wall foundation under the first wall without one",
        run: Create("foundation_wall"),
        mcp: &["create_foundation"],
        ..E
    },
    RegistryEntry {
        id: "foundation_slab",
        label: "Slab",
        long: "Foundation slab",
        icon: Icon::Foundation,
        tip: "Foundation slab 10 × 8 m on the active level",
        run: Create("foundation_slab"),
        mcp: &["create_foundation"],
        ..E
    },
    // Annotate
    RegistryEntry {
        tip: "Aligned dimension: 2 points, then its placement",
        mcp: &["create_dimension"],
        ..tool("dimension", "Dimension", Icon::Dimension, Target::Dimension)
    },
    RegistryEntry {
        long: "Text note",
        tip: "Text note: click, type and press Enter",
        mcp: &["create_text_note"],
        ..tool("text_note", "Text", Icon::TextNote, Target::TextNote)
    },
    RegistryEntry {
        id: "annotation_tag",
        label: "Tag",
        long: "Annotation tag",
        icon: Icon::Tag,
        tip: "Tag an element by category",
        run: Create("annotation_tag"),
        mcp: &["create_annotation_tag"],
        ..E
    },
    // Systems (ADR 0019)
    RegistryEntry {
        id: "duct",
        label: "Duct",
        icon: Icon::Duct,
        tip: "Duct run 400 × 200 with an elbow, 3 m above the active level",
        run: Create("duct"),
        mcp: &["create_duct"],
        ..E
    },
    RegistryEntry {
        id: "pipe",
        label: "Pipe",
        icon: Icon::Pipe,
        tip: "Pipe run DN 50 with an elbow, 2.7 m above the active level",
        run: Create("pipe"),
        mcp: &["create_pipe"],
        ..E
    },
    RegistryEntry {
        id: "cable_tray",
        label: "Cable Tray",
        icon: Icon::CableTray,
        tip: "Cable tray 300 × 100, 3 m above the active level",
        run: Create("cable_tray"),
        mcp: &["create_cable_tray"],
        ..E
    },
    RegistryEntry {
        id: "conduit",
        label: "Conduit",
        icon: Icon::Conduit,
        tip: "Conduit Ø20 run with an elbow, 2.7 m above the active level",
        run: Create("conduit"),
        mcp: &["create_conduit"],
        ..E
    },
    RegistryEntry {
        id: "mep_caps",
        label: "Caps",
        long: "Cap open ends",
        icon: Icon::Pipe,
        tip: "Cap the open ends of the selected MEP curves (all when none is selected)",
        run: App(A::MepCaps),
        mcp: &["create_mep_caps"],
        ..E
    },
    RegistryEntry {
        id: "regenerate_mep_fittings",
        label: "Fittings",
        long: "Regenerate MEP fittings",
        icon: Icon::Reload,
        tip: "Place the fittings again at the ends of the selected MEP curves",
        run: App(A::RegenerateMepFittings),
        mcp: &["regenerate_mep_fittings"],
        ..E
    },
    // Collaborate (ADR 0020)
    RegistryEntry {
        id: "worksets",
        label: "Worksets",
        icon: Icon::Worksets,
        tip: "Enable worksharing, or manage worksets in the Project Browser",
        run: App(A::Worksets),
        mcp: &["create_workset"],
        ..E
    },
    RegistryEntry {
        id: "synchronize",
        label: "Synchronize",
        long: "Synchronize with Central",
        icon: Icon::Synchronize,
        run: Pending("Synchronize with Central arrives with worksharing phase 2 (ADR 0020)"),
        ..E
    },
    // Solid and join tools
    RegistryEntry {
        tip: "Subtract one Form from another",
        aliases: &["SU"],
        mcp: &["subtract_forms"],
        ..tool("subtract", "Subtract", Icon::Subtract, Target::Subtract)
    },
    RegistryEntry {
        tip: "Unite two Forms",
        aliases: &["UNI"],
        mcp: &["unite_forms"],
        ..tool("unite", "Unite", Icon::Unite, Target::Unite)
    },
    RegistryEntry {
        tip: "Keep the common part of two Forms",
        aliases: &["IN"],
        mcp: &["intersect_forms"],
        ..tool("intersect", "Intersect", Icon::Intersect, Target::Intersect)
    },
    RegistryEntry {
        tip: "Cut one element with another; the cutter stays",
        mcp: &["create_relationship"],
        ..tool("cut_geometry", "Cut (keep cutter)", Icon::Cut, Target::CutGeometry)
    },
    RegistryEntry {
        tip: "Join two elements; the first pick wins",
        mcp: &["create_relationship"],
        ..tool("join_geometry", "Join Geometry", Icon::Join, Target::JoinGeometry)
    },
    RegistryEntry {
        tip: "Unjoin two elements",
        mcp: &["delete_relationship"],
        ..tool("unjoin_geometry", "Unjoin Geometry", Icon::Unjoin, Target::UnjoinGeometry)
    },
    RegistryEntry {
        tip: "Switch which of two joined elements wins",
        mcp: &["set_relationship"],
        ..tool(
            "switch_join_order",
            "Switch Join Order",
            Icon::SwitchJoin,
            Target::SwitchJoinOrder,
        )
    },
    // Selection commands
    RegistryEntry {
        tip: "Delete the selection",
        mcp: &["delete_elements"],
        ..tool("delete", "Delete", Icon::Delete, Target::Delete)
    },
    RegistryEntry {
        tip: "Pin: the element cannot be moved or deleted",
        mcp: &["set_pinned"],
        ..tool("pin", "Pin", Icon::Pin, Target::Pin)
    },
    RegistryEntry {
        tip: "Unpin the selection",
        mcp: &["set_pinned"],
        ..tool("unpin", "Unpin", Icon::Unpin, Target::Unpin)
    },
    RegistryEntry {
        tip: "Hide the selection in this view",
        ..tool("hide", "Hide", Icon::Hide, Target::Hide)
    },
    RegistryEntry {
        tip: "Unhide everything hidden in this view",
        ..tool("unhide_all", "Unhide all", Icon::Unhide, Target::UnhideAll)
    },
    RegistryEntry {
        tip: "Hide the categories of the selection in this view",
        mcp: &["set_view"],
        ..tool(
            "hide_category",
            "Hide category in view",
            Icon::Hide,
            Target::HideCategory,
        )
    },
    RegistryEntry {
        tip: "Hide the selection for now (not saved; cyan frame)",
        ..tool(
            "temporary_hide",
            "Hide element",
            Icon::HideIsolate,
            Target::TemporaryHide,
        )
    },
    RegistryEntry {
        tip: "Show only the selection for now (not saved; cyan frame)",
        ..tool(
            "temporary_isolate",
            "Isolate element",
            Icon::HideIsolate,
            Target::TemporaryIsolate,
        )
    },
    RegistryEntry {
        tip: "Hide the categories of the selection for now (not saved)",
        ..tool(
            "temporary_hide_category",
            "Hide category",
            Icon::HideIsolate,
            Target::TemporaryHideCategory,
        )
    },
    RegistryEntry {
        tip: "Show only the categories of the selection for now (not saved)",
        ..tool(
            "temporary_isolate_category",
            "Isolate category",
            Icon::HideIsolate,
            Target::TemporaryIsolateCategory,
        )
    },
    RegistryEntry {
        tip: "End temporary hide / isolate",
        ..tool(
            "reset_temporary_hide",
            "Reset temporary hide / isolate",
            Icon::HideIsolate,
            Target::ResetTemporaryHide,
        )
    },
    RegistryEntry {
        tip: "Reveal hidden elements in magenta (right-click the bulb to unhide)",
        ..tool(
            "reveal_hidden",
            "Reveal hidden elements",
            Icon::RevealHidden,
            Target::RevealHidden,
        )
    },
    RegistryEntry {
        id: "copy",
        label: "Copy",
        icon: Icon::Copy,
        tip: "Copy: the copy follows the cursor, click to place (or Move with Ctrl)",
        run: App(A::Copy),
        aliases: &["CO", "CP"],
        mcp: &["copy_elements"],
        ..E
    },
    RegistryEntry {
        id: "copy_to_clipboard",
        label: "Copy",
        long: "Copy to clipboard",
        icon: Icon::Copy,
        tip: "Copy to the clipboard",
        run: App(A::CopyToClipboard),
        shortcut: "Ctrl+C",
        ..E
    },
    RegistryEntry {
        id: "paste",
        label: "Paste",
        icon: Icon::Paste,
        tip: "Paste: the copy follows the cursor",
        run: App(A::Paste),
        mcp: &["copy_elements"],
        shortcut: "Ctrl+V",
        ..E
    },
    RegistryEntry {
        id: "select_all",
        label: "Select all",
        icon: Icon::Select,
        tip: "Select every element with geometry",
        run: App(A::SelectAll),
        shortcut: "Ctrl+A",
        ..E
    },
    RegistryEntry {
        id: "clear_selection",
        label: "Clear",
        long: "Clear selection",
        icon: Icon::Reject,
        run: App(A::ClearSelection),
        ..E
    },
    RegistryEntry {
        id: "edit_in_place",
        label: "Edit type",
        long: "Edit in place",
        icon: Icon::EditType,
        tip: "Edit in place (same as a double-click)",
        run: App(A::EditInPlace),
        ..E
    },
    RegistryEntry {
        id: "wall_joins",
        label: "Wall joins",
        icon: Icon::Join,
        tip: "Allow or disallow joins at each end of the wall",
        run: Widget(super::ribbon::wall_joins_widget),
        mcp: &["set_wall"],
        ..E
    },
    RegistryEntry {
        id: "renovate_existing",
        label: "Existing",
        icon: Icon::Existing,
        tip: "Mark the selection as existing (created in the first phase)",
        run: App(A::Renovate(RenovationStatus::Existing)),
        mcp: &["set_renovation_status"],
        ..E
    },
    RegistryEntry {
        id: "renovate_demolish",
        label: "Demolish",
        icon: Icon::Demolish,
        tip: "Mark the selection as demolished in the last phase",
        run: App(A::Renovate(RenovationStatus::Demolish)),
        mcp: &["set_renovation_status"],
        ..E
    },
    RegistryEntry {
        id: "renovate_new",
        label: "New",
        long: "New construction",
        icon: Icon::NewConstruction,
        tip: "Mark the selection as new (created in the last phase)",
        run: App(A::Renovate(RenovationStatus::New)),
        mcp: &["set_renovation_status"],
        ..E
    },
    // Quick Access and File
    RegistryEntry {
        id: "undo",
        label: "Undo",
        icon: Icon::Undo,
        run: App(A::Undo),
        aliases: &["U"],
        mcp: &["undo"],
        shortcut: "Ctrl+Z",
        ..E
    },
    RegistryEntry {
        id: "redo",
        label: "Redo",
        icon: Icon::Redo,
        run: App(A::Redo),
        mcp: &["redo"],
        shortcut: "Ctrl+Shift+Z",
        ..E
    },
    // Undo / redo lists (app-ui, M7 wave 4 undo audit)
    RegistryEntry {
        id: "undo_list",
        label: "Undo list",
        icon: Icon::Undo,
        tip: "Recent steps: undo back to a chosen one",
        run: Widget(super::undo_list::undo_list_widget),
        mcp: &["undo"],
        ..E
    },
    RegistryEntry {
        id: "redo_list",
        label: "Redo list",
        icon: Icon::Redo,
        tip: "Undone steps: redo up to a chosen one",
        run: Widget(super::undo_list::redo_list_widget),
        mcp: &["redo"],
        ..E
    },
    RegistryEntry {
        id: "home",
        label: "Home",
        long: "Home (Start screen)",
        icon: Icon::Home,
        tip: "The Start screen",
        run: App(A::Home),
        ..E
    },
    RegistryEntry {
        id: "new_project",
        label: "New",
        long: "New project",
        icon: Icon::New,
        run: App(A::NewProject),
        shortcut: "Ctrl+N",
        ..E
    },
    RegistryEntry {
        id: "open",
        label: "Open…",
        long: "Open",
        icon: Icon::Open,
        run: App(A::Open),
        shortcut: "Ctrl+O",
        ..E
    },
    RegistryEntry {
        id: "recent",
        label: "Recent",
        icon: Icon::Open,
        tip: "Recently opened projects",
        run: Widget(super::ribbon::recent_widget),
        ..E
    },
    RegistryEntry {
        id: "save",
        label: "Save",
        icon: Icon::Save,
        run: App(A::Save),
        shortcut: "Ctrl+S",
        ..E
    },
    RegistryEntry {
        id: "save_as",
        label: "Save As…",
        long: "Save as",
        icon: Icon::Save,
        run: App(A::SaveAs),
        shortcut: "Ctrl+Shift+S",
        ..E
    },
    RegistryEntry {
        id: "export",
        label: "Export",
        icon: Icon::Export,
        tip: "Export OBJ, glTF or IFC4",
        run: Menu,
        ..E
    },
    RegistryEntry {
        id: "export_obj",
        label: "Export OBJ…",
        icon: Icon::Export,
        run: App(A::ExportObj),
        ..E
    },
    RegistryEntry {
        id: "export_gltf",
        label: "Export glTF (.glb)…",
        icon: Icon::Export,
        run: App(A::ExportGltf),
        ..E
    },
    RegistryEntry {
        id: "export_ifc",
        label: "Export IFC4…",
        icon: Icon::Export,
        run: App(A::ExportIfc),
        ..E
    },
    RegistryEntry {
        id: "project_settings",
        label: "Project settings",
        icon: Icon::Settings,
        tip: "Units, site location, currency, pins",
        run: App(A::ProjectSettings),
        aliases: &["LA"],
        ..E
    },
    RegistryEntry {
        id: "report_problem",
        label: "Report a problem…",
        long: "Report a problem",
        icon: Icon::Report,
        run: App(A::ReportProblem),
        ..E
    },
    RegistryEntry {
        id: "about",
        label: "About Ferro",
        icon: Icon::About,
        run: App(A::About),
        ..E
    },
    RegistryEntry {
        id: "quit",
        label: "Quit",
        icon: Icon::Quit,
        run: Widget(super::ribbon::quit_widget),
        ..E
    },
    // View
    RegistryEntry {
        tip: "Zoom extents",
        aliases: &["Z"],
        ..tool(
            "zoom_extents",
            "Zoom extents",
            Icon::ZoomExtents,
            Target::ZoomExtents,
        )
    },
    RegistryEntry {
        id: "view_iso",
        label: "Iso",
        long: "Iso view",
        icon: Icon::ViewIso,
        run: App(A::StandardView(StandardView::Iso)),
        ..E
    },
    RegistryEntry {
        id: "view_top",
        label: "Top",
        long: "Top view",
        icon: Icon::ViewTop,
        run: App(A::StandardView(StandardView::Top)),
        ..E
    },
    RegistryEntry {
        id: "view_front",
        label: "Front",
        long: "Front view",
        icon: Icon::ViewFront,
        run: App(A::StandardView(StandardView::Front)),
        ..E
    },
    RegistryEntry {
        id: "view_right",
        label: "Right",
        long: "Right view",
        icon: Icon::ViewFront,
        run: App(A::StandardView(StandardView::Right)),
        ..E
    },
    RegistryEntry {
        id: "view_back",
        label: "Back",
        long: "Back view",
        icon: Icon::ViewFront,
        run: App(A::StandardView(StandardView::Back)),
        ..E
    },
    RegistryEntry {
        id: "view_left",
        label: "Left",
        long: "Left view",
        icon: Icon::ViewFront,
        run: App(A::StandardView(StandardView::Left)),
        ..E
    },
    RegistryEntry {
        id: "new_3d_view",
        label: "3D View",
        long: "New 3D view",
        icon: Icon::NewView,
        tip: "A new 3D view in a new View tab",
        run: App(A::New3dView),
        mcp: &["create_view"],
        ..E
    },
    RegistryEntry {
        id: "style_shaded",
        label: "Shaded",
        long: "Display style: Shaded",
        icon: Icon::StyleShaded,
        run: App(A::DisplayStyle(DisplayStyle::Shaded)),
        ..E
    },
    RegistryEntry {
        id: "style_xray",
        label: "X-Ray",
        long: "Display style: X-Ray",
        icon: Icon::StyleXRay,
        run: App(A::DisplayStyle(DisplayStyle::XRay)),
        ..E
    },
    RegistryEntry {
        id: "style_wireframe",
        label: "Wireframe",
        long: "Display style: Wireframe",
        icon: Icon::StyleWireframe,
        run: App(A::DisplayStyle(DisplayStyle::Wireframe)),
        ..E
    },
    RegistryEntry {
        id: "style_hidden_line",
        label: "Hidden Line",
        long: "Display style: Hidden Line",
        icon: Icon::StyleHiddenLine,
        run: App(A::DisplayStyle(DisplayStyle::HiddenLine)),
        ..E
    },
    RegistryEntry {
        id: "parallel",
        label: "Parallel",
        long: "Parallel projection",
        icon: Icon::Parallel,
        tip: "Parallel projection (off = perspective)",
        run: App(A::Parallel),
        ..E
    },
    RegistryEntry {
        id: "show_voids",
        label: "Show voids",
        icon: Icon::Cut,
        tip: "Show voids that have cut (hidden by default, as Revit)",
        run: App(A::ShowVoids),
        ..E
    },
    RegistryEntry {
        id: "section_box",
        label: "Section Box",
        icon: Icon::SectionBox,
        tip: "Section box around the selection (or the whole model), 5 % margin; drag its arrows to resize",
        run: App(A::SectionBox),
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "plan_section",
        label: "Plan section",
        icon: Icon::PlanSection,
        tip: "Horizontal cut 1.2 m above the active level",
        run: App(A::PlanSection),
        ..E
    },
    RegistryEntry {
        id: "flip_section",
        label: "Flip section",
        icon: Icon::FlipSection,
        tip: "Flip the section plane",
        run: App(A::FlipSection),
        ..E
    },
    RegistryEntry {
        id: "clear_section",
        label: "Clear section",
        icon: Icon::Delete,
        tip: "Remove the section plane and box of this 3D view",
        run: App(A::ClearSection),
        ..E
    },
    RegistryEntry {
        id: "orbit_sketchup",
        label: "SketchUp",
        long: "Orbit style: SketchUp",
        icon: Icon::Orbit,
        tip: "Orbit style: middle drag orbits, Shift + middle drag pans",
        run: App(A::Orbit(OrbitStyle::SketchUp)),
        ..E
    },
    RegistryEntry {
        id: "orbit_revit",
        label: "Revit",
        long: "Orbit style: Revit",
        icon: Icon::Orbit,
        tip: "Orbit style: Shift + middle drag orbits, middle drag pans",
        run: App(A::Orbit(OrbitStyle::Revit)),
        ..E
    },
    RegistryEntry {
        id: "panels",
        label: "Panels",
        icon: Icon::Panels,
        tip: "Show or hide dock panels",
        run: Widget(super::ribbon::panels_widget),
        ..E
    },
    RegistryEntry {
        id: "reset_layout",
        label: "Reset layout",
        icon: Icon::ResetLayout,
        tip: "Restore the default panel layout",
        run: App(A::ResetLayout),
        ..E
    },
    // Manage
    RegistryEntry {
        id: "materials",
        label: "Materials",
        icon: Icon::Materials,
        tip: "Open the Materials panel",
        run: App(A::Materials),
        ..E
    },
    RegistryEntry {
        id: "phases",
        label: "Phases",
        icon: Icon::Phases,
        tip: "Phases and the view's phase filter (Project Browser)",
        run: App(A::Phases),
        ..E
    },
    RegistryEntry {
        id: "design_options",
        label: "Design options",
        icon: Icon::Options,
        tip: "Option sets and options (Project Browser)",
        run: App(A::DesignOptions),
        ..E
    },
    RegistryEntry {
        id: "shortcuts",
        label: "Shortcuts",
        icon: Icon::Keyboard,
        tip: "Keyboard shortcut scheme (custom keys: ~/.ferro/keymap.json)",
        run: Menu,
        ..E
    },
    RegistryEntry {
        id: "scheme_ferro",
        label: "Ferro (SketchUp + Revit codes)",
        long: "Keyboard shortcuts: Ferro (SketchUp + Revit codes)",
        icon: Icon::Keyboard,
        run: App(A::KeyScheme(KeyScheme::Ferro)),
        ..E
    },
    RegistryEntry {
        id: "scheme_sketchup",
        label: "SketchUp",
        long: "Keyboard shortcuts: SketchUp",
        icon: Icon::Keyboard,
        run: App(A::KeyScheme(KeyScheme::SketchUp)),
        ..E
    },
    RegistryEntry {
        id: "scheme_revit",
        label: "Revit",
        long: "Keyboard shortcuts: Revit",
        icon: Icon::Keyboard,
        run: App(A::KeyScheme(KeyScheme::Revit)),
        ..E
    },
    RegistryEntry {
        id: "palette",
        label: "Palette",
        long: "Command palette",
        icon: Icon::Palette,
        tip: "Command palette",
        run: App(A::Palette),
        shortcut: "Ctrl+K",
        ..E
    },
    // AI
    RegistryEntry {
        id: "ai_console",
        label: "AI",
        long: "AI: connect and chat",
        icon: Icon::Ai,
        tip: "AI: open the AI panel (connect and chat there)",
        run: App(A::AiConsole),
        ..E
    },
    // View Control Bar (ADR 0021 §1)
    RegistryEntry {
        id: "view_scale",
        label: "Scale",
        icon: Icon::ViewScale,
        tip: "View scale: paper text, dimension ticks and tags are drawn at paper size × n",
        run: Bar,
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "detail_level",
        label: "Detail Level",
        icon: Icon::DetailMedium,
        tip: "Detail level of the view",
        run: Bar,
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "display_style",
        label: "Display Style",
        icon: Icon::StyleShaded,
        tip: "Display style of the view",
        run: Bar,
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "sun_path",
        label: "Sun Path",
        icon: Icon::SunPath,
        tip: "Sun path",
        run: Pending(super::view_control_bar::SUN_REASON),
        ..E
    },
    RegistryEntry {
        id: "shadows",
        label: "Shadows",
        icon: Icon::Shadows,
        tip: "Shadows",
        run: Pending(super::view_control_bar::SUN_REASON),
        ..E
    },
    RegistryEntry {
        id: "crop_view",
        label: "Crop View",
        icon: Icon::CropView,
        tip: "Crop view",
        run: Bar,
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "show_crop_region",
        label: "Show Crop Region",
        icon: Icon::CropRegion,
        tip: "Show crop region",
        run: Bar,
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "temporary_view_properties",
        label: "Temporary View Properties",
        icon: Icon::TemporaryViewProperties,
        tip: "Temporary view properties",
        run: Pending(super::view_control_bar::TEMPORARY_PROPERTIES_REASON),
        ..E
    },
    RegistryEntry {
        id: "hide_isolate",
        label: "Temporary Hide/Isolate",
        icon: Icon::HideIsolate,
        tip: "Temporary hide / isolate (not saved)",
        run: Bar,
        ..E
    },
    RegistryEntry {
        id: "apply_temporary_hide",
        label: "Apply Hide/Isolate to View",
        icon: Icon::HideIsolate,
        tip: "Make the temporary hide / isolate permanent in the view (one undo step)",
        run: Bar,
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "worksharing_display",
        label: "Worksharing Display",
        icon: Icon::WorksharingDisplay,
        tip: "Worksharing display",
        run: Bar,
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "analytical_model",
        label: "Analytical Model",
        icon: Icon::AnalyticalModel,
        tip: "Analytical model",
        run: Pending(super::view_control_bar::ANALYTICAL_REASON),
        ..E
    },
    RegistryEntry {
        id: "phase_picker",
        label: "Phase",
        icon: Icon::Phases,
        tip: "Phase and phase filter of the view",
        run: Bar,
        mcp: &["set_view"],
        ..E
    },
    RegistryEntry {
        id: "design_option_picker",
        label: "Design Option",
        icon: Icon::Options,
        tip: "Design options: the combination shown, and the option edited",
        run: Bar,
        ..E
    },
    RegistryEntry {
        id: "active_workset",
        label: "Active Workset",
        icon: Icon::Worksets,
        tip: "Active workset: new elements go to it (yours only, not saved)",
        run: Bar,
        mcp: &["set_element_workset"],
        ..E
    },
    // Plugins
    RegistryEntry {
        id: "plugins_menu",
        label: "Plugins",
        icon: Icon::Plugin,
        tip: "Plugin commands, New / Install / Reload / Manage",
        run: Widget(super::ribbon::plugins_widget),
        ..E
    },
    RegistryEntry {
        id: "manage_plugins",
        label: "Manage…",
        long: "Manage plugins",
        icon: Icon::Settings,
        tip: "Enable, disable and remove plugins",
        run: App(A::ManagePlugins),
        ..E
    },
    RegistryEntry {
        id: "reload_plugins",
        label: "Reload",
        long: "Reload plugins",
        icon: Icon::Reload,
        tip: "Reload plugins from disk",
        run: App(A::ReloadPlugins),
        ..E
    },
    RegistryEntry {
        id: "new_plugin",
        label: "New plugin…",
        long: "New plugin",
        icon: Icon::New,
        tip: "Create a plugin from a template",
        run: App(A::NewPlugin),
        ..E
    },
    RegistryEntry {
        id: "plugin_commands",
        label: "Commands",
        icon: Icon::Plugin,
        tip: "Commands of the loaded plugins",
        run: Widget(super::ribbon::plugin_commands_widget),
        ..E
    },
];

// ------------------------------------------------------------ placements

/// One column of a Ribbon group.
#[derive(Debug, Clone, Copy)]
pub enum Slot {
    /// A large button: icon over label.
    Large(&'static str),
    /// Up to three small buttons stacked.
    Stack(&'static [&'static str]),
    /// A large dropdown headed by a [`Run::Menu`] entry listing entries.
    Menu(&'static str, &'static [&'static str]),
}

impl Slot {
    /// Every entry id the slot shows.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn ids(&self) -> Vec<&'static str> {
        match *self {
            Slot::Large(id) => vec![id],
            Slot::Stack(ids) => ids.to_vec(),
            Slot::Menu(head, ids) => std::iter::once(head).chain(ids.iter().copied()).collect(),
        }
    }
}

/// A Ribbon group: caption and columns, shown when `when` holds.
#[derive(Clone, Copy)]
pub struct RibbonGroup {
    pub caption: &'static str,
    pub slots: &'static [Slot],
    pub when: fn(&FerroApp) -> bool,
}

fn always(_: &FerroApp) -> bool {
    true
}

fn wall_selected(app: &FerroApp) -> bool {
    app.selected_wall().is_some()
}

const fn group(caption: &'static str, slots: &'static [Slot]) -> RibbonGroup {
    RibbonGroup {
        caption,
        slots,
        when: always,
    }
}

/// The groups of one Ribbon tab.
#[derive(Clone, Copy)]
pub struct TabLayout {
    pub tab: RibbonTab,
    pub groups: &'static [RibbonGroup],
}

use Slot::{Large, Stack};

/// The group at the start of every tab: Modify ends the running command.
pub const SELECT_GROUP: RibbonGroup = group("Select", &[Large("modify")]);

const MODIFY: RibbonGroup = group(
    "Modify",
    &[
        Large("move"),
        Large("copy"),
        Large("rotate"),
        Stack(&["mirror", "align", "scale"]),
        Stack(&["offset", "eraser", "delete"]),
    ],
);

const GEOMETRY: RibbonGroup = group(
    "Geometry",
    &[
        Stack(&["join_geometry", "unjoin_geometry", "switch_join_order"]),
        Stack(&["cut_geometry", "subtract", "unite"]),
        Stack(&["intersect"]),
    ],
);

const RENOVATION: RibbonGroup = group(
    "Renovation",
    &[Stack(&[
        "renovate_existing",
        "renovate_demolish",
        "renovate_new",
    ])],
);

const DATUM: RibbonGroup = group(
    "Datum",
    &[
        Large("level"),
        Stack(&["grid", "reference_plane"]),
        Large("create_level"),
    ],
);

/// Every Ribbon tab and its groups (the contextual tab last).
pub const RIBBON: &[TabLayout] = &[
    TabLayout {
        tab: RibbonTab::Architecture,
        groups: &[
            group(
                "Build",
                &[
                    Large("wall"),
                    Large("floor"),
                    Large("door"),
                    Large("window"),
                    Slot::Menu("roof", &["roof_by_footprint", "roof_extrusion"]),
                    Stack(&["ceiling", "column", "model_line"]),
                ],
            ),
            group("Circulation", &[Stack(&["stair", "railing"])]),
            group("Room", &[Stack(&["room", "room_separation"])]),
            DATUM,
            group(
                "Family",
                &[Stack(&["place_basic_door", "place_basic_window"])],
            ),
            RENOVATION,
            group("Material", &[Large("paint"), Large("materials")]),
        ],
    },
    TabLayout {
        tab: RibbonTab::Structure,
        groups: &[
            group(
                "Structure",
                &[
                    Large("structural_column"),
                    Large("beam"),
                    Slot::Menu(
                        "foundation",
                        &["foundation_isolated", "foundation_wall", "foundation_slab"],
                    ),
                ],
            ),
            DATUM,
        ],
    },
    TabLayout {
        tab: RibbonTab::Systems,
        groups: &[
            group("HVAC", &[Large("duct")]),
            group("Plumbing", &[Large("pipe")]),
            group("Electrical", &[Stack(&["cable_tray", "conduit"])]),
            group(
                "Fittings",
                &[Stack(&["mep_caps", "regenerate_mep_fittings"])],
            ),
        ],
    },
    TabLayout {
        tab: RibbonTab::Annotate,
        groups: &[
            group("Dimension", &[Large("dimension")]),
            group("Text", &[Large("text_note")]),
            group("Tag", &[Large("annotation_tag")]),
        ],
    },
    TabLayout {
        tab: RibbonTab::Massing,
        groups: &[
            group(
                "Draw",
                &[
                    Large("line"),
                    Large("rectangle"),
                    Stack(&["circle", "arc", "polygon"]),
                ],
            ),
            group(
                "Edit",
                &[Large("push_pull"), Stack(&["offset", "move", "eraser"])],
            ),
            group("Solid", &[Stack(&["subtract", "unite", "intersect"])]),
            group("Tools", &[Large("tape"), Large("paint"), Large("section")]),
        ],
    },
    TabLayout {
        tab: RibbonTab::Modify,
        groups: &[
            group("Selection", &[Stack(&["select_all", "palette"])]),
            MODIFY,
            group("Clipboard", &[Stack(&["copy_to_clipboard", "paste"])]),
            GEOMETRY,
            group("Pin", &[Stack(&["pin", "unpin"])]),
            group(
                "Visibility",
                &[Stack(&["hide", "hide_category", "unhide_all"])],
            ),
            group(
                "Curves",
                &[Slot::Menu(
                    "curve_edits",
                    &[
                        "curve_split",
                        "curve_extend",
                        "curve_merge",
                        "curve_fillet",
                        "curve_chamfer",
                        "curve_blend",
                        "curve_offset",
                        "curve_rebuild",
                        "curve_divide",
                    ],
                )],
            ),
            RENOVATION,
        ],
    },
    TabLayout {
        tab: RibbonTab::Collaborate,
        groups: &[
            group("Worksets", &[Large("worksets")]),
            group("Synchronize", &[Large("synchronize")]),
        ],
    },
    TabLayout {
        tab: RibbonTab::View,
        groups: &[
            group(
                "Navigate",
                &[
                    Large("zoom_extents"),
                    Stack(&["view_iso", "view_top", "view_front"]),
                    Stack(&["view_right", "view_back", "view_left"]),
                ],
            ),
            group("Views", &[Large("new_3d_view")]),
            group(
                "Display",
                &[
                    Stack(&["style_shaded", "style_xray", "style_wireframe"]),
                    Stack(&["style_hidden_line", "parallel", "show_voids"]),
                ],
            ),
            group(
                "Section",
                &[
                    Large("section"),
                    Large("section_box"),
                    Stack(&["plan_section", "flip_section", "clear_section"]),
                ],
            ),
            group("Orbit", &[Stack(&["orbit_sketchup", "orbit_revit"])]),
            group("Windows", &[Large("panels"), Large("reset_layout")]),
        ],
    },
    TabLayout {
        tab: RibbonTab::Manage,
        groups: &[
            group("Project", &[Large("project_settings"), Large("materials")]),
            group("Phasing", &[Large("phases"), Large("design_options")]),
            group(
                "Keyboard",
                &[
                    Slot::Menu(
                        "shortcuts",
                        &["scheme_ferro", "scheme_sketchup", "scheme_revit"],
                    ),
                    Large("palette"),
                ],
            ),
        ],
    },
    TabLayout {
        tab: RibbonTab::Plugins,
        groups: &[
            group(
                "Plugins",
                &[
                    Large("plugins_menu"),
                    Stack(&["manage_plugins", "reload_plugins", "new_plugin"]),
                ],
            ),
            group("Commands", &[Large("plugin_commands")]),
        ],
    },
    TabLayout {
        tab: RibbonTab::Contextual,
        groups: &[
            MODIFY,
            group(
                "Element",
                &[
                    Large("edit_in_place"),
                    Stack(&["pin", "unpin"]),
                    Stack(&["hide", "hide_category", "unhide_all"]),
                ],
            ),
            RibbonGroup {
                caption: "Wall",
                slots: &[Stack(&["wall_joins"])],
                when: wall_selected,
            },
            GEOMETRY,
            RENOVATION,
            group("Selection", &[Stack(&["clear_selection"])]),
        ],
    },
];

/// The groups of `tab`.
pub fn groups_of(tab: RibbonTab) -> &'static [RibbonGroup] {
    RIBBON
        .iter()
        .find(|t| t.tab == tab)
        .map_or(&[], |t| t.groups)
}

/// The right end of the tab row, on every tab: the one AI button (ADR 0010,
/// third AI amendment).
pub const TAB_ROW: &[&str] = &["ai_console"];

/// The View Control Bar under the viewport, in Revit's order (ADR 0021 §1);
/// the hide / isolate menu lists its entries after its head.
#[cfg_attr(not(test), allow(dead_code))]
pub const VIEW_CONTROL_BAR: &[&str] = &[
    "view_scale",
    "detail_level",
    "display_style",
    "sun_path",
    "shadows",
    "crop_view",
    "show_crop_region",
    "temporary_view_properties",
    "hide_isolate",
    "temporary_isolate_category",
    "temporary_hide_category",
    "temporary_isolate",
    "temporary_hide",
    "reset_temporary_hide",
    "apply_temporary_hide",
    "reveal_hidden",
    "section_box",
    "worksharing_display",
    "analytical_model",
    "phase_picker",
    "design_option_picker",
    "active_workset",
];

/// The Quick Access Toolbar; `None` is a divider. Undo stays live while a
/// command runs.
pub const QUICK_ACCESS: &[Option<&str>] = &[
    Some("open"),
    Some("save"),
    None,
    Some("undo"),
    Some("undo_list"),
    Some("redo"),
    Some("redo_list"),
    None,
    Some("tape"),
];

/// The Tool Strip: modify tools, then drawing tools; `None` is a gap.
pub const TOOL_STRIP: &[Option<&str>] = &[
    Some("move"),
    Some("rotate"),
    Some("scale"),
    Some("mirror"),
    Some("align"),
    Some("offset"),
    Some("eraser"),
    Some("paint"),
    Some("tape"),
    None,
    Some("line"),
    Some("rectangle"),
    Some("circle"),
    Some("arc"),
    Some("polygon"),
    Some("push_pull"),
    None,
];

/// One row of the File (application) menu.
#[derive(Debug, Clone, Copy)]
pub enum MenuItem {
    Entry(&'static str),
    /// A submenu headed by a [`Run::Menu`] entry.
    Sub(&'static str, &'static [&'static str]),
    Separator,
}

/// The File (application) menu.
pub const FILE_MENU: &[MenuItem] = &[
    MenuItem::Entry("home"),
    MenuItem::Separator,
    MenuItem::Entry("new_project"),
    MenuItem::Entry("open"),
    MenuItem::Entry("recent"),
    MenuItem::Separator,
    MenuItem::Entry("save"),
    MenuItem::Entry("save_as"),
    MenuItem::Sub("export", &["export_obj", "export_gltf", "export_ifc"]),
    MenuItem::Separator,
    MenuItem::Entry("project_settings"),
    MenuItem::Separator,
    MenuItem::Entry("report_problem"),
    MenuItem::Entry("about"),
    MenuItem::Separator,
    MenuItem::Entry("quit"),
];

// ------------------------------------------------------------ MCP tools

/// Where a user-reachable MCP tool lives when it has no Ribbon entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(test), allow(dead_code))]
pub enum Elsewhere {
    /// Read-only: agents query, people look.
    Query,
    /// Agent plumbing with no human verb (selection by id, proposals, Revit
    /// round trips through Ferro Link).
    Agent,
    /// Edited in this panel or window, which calls the command.
    Panel(&'static str),
    /// A user verb with no UI yet, and the task that adds it. The registry
    /// test only lets this list shrink.
    Gap(&'static str),
}

#[cfg_attr(not(test), allow(dead_code))]
const PROPS: Elsewhere = Elsewhere::Panel("Properties");
#[cfg_attr(not(test), allow(dead_code))]
const BROWSER: Elsewhere = Elsewhere::Panel("Project Browser");
#[cfg_attr(not(test), allow(dead_code))]
const SETTINGS: Elsewhere = Elsewhere::Panel("Project settings");
#[cfg_attr(not(test), allow(dead_code))]
const MATERIALS: Elsewhere = Elsewhere::Panel("Materials");
#[cfg_attr(not(test), allow(dead_code))]
const TYPE: Elsewhere = Elsewhere::Panel("Type");
#[cfg_attr(not(test), allow(dead_code))]
const PROPS_GAP: Elsewhere = Elsewhere::Gap("M7-17.4 Properties rows for this element (app-ui)");
#[cfg_attr(not(test), allow(dead_code))]
const TYPE_GAP: Elsewhere =
    Elsewhere::Gap("M7-17.5 Type panel duplicate / edit for this type (ADR 0018, app-ui)");

#[cfg_attr(not(test), allow(dead_code))]
const MEP_TOOLS_GAP: Elsewhere =
    Elsewhere::Gap("M7-14.14 MEP drawing tools: flex routing and connect (ADR 0019)");

/// Every MCP tool without a registry entry, and where it lives instead.
#[cfg_attr(not(test), allow(dead_code))]
pub const ELSEWHERE: &[(&str, Elsewhere)] = &[
    ("get_document_version", Elsewhere::Query),
    ("get_element", Elsewhere::Query),
    ("get_family", Elsewhere::Query),
    ("get_journal", Elsewhere::Query),
    ("get_phase_quantities", Elsewhere::Query),
    ("get_selection", Elsewhere::Query),
    ("list_design_options", Elsewhere::Query),
    ("list_elements", Elsewhere::Query),
    ("list_relationships", Elsewhere::Query),
    ("diff_documents", Elsewhere::Query),
    ("select_elements", Elsewhere::Agent),
    ("apply_changes", Elsewhere::Agent),
    ("revit_plan", Elsewhere::Agent),
    ("revit_import", Elsewhere::Agent),
    ("set_wall_height", Elsewhere::Agent),
    ("set_name", PROPS),
    ("set_parameter", PROPS),
    ("set_category", PROPS),
    ("set_geometry_source", PROPS),
    ("set_element_type", PROPS),
    ("set_element_phase", PROPS),
    ("set_floor", PROPS),
    ("set_level_elevation", BROWSER),
    ("delete_view", BROWSER),
    ("create_phase", BROWSER),
    ("create_option_set", BROWSER),
    ("set_option_set", BROWSER),
    ("delete_option_set", BROWSER),
    ("create_design_option", BROWSER),
    ("set_design_option", BROWSER),
    ("delete_design_option", BROWSER),
    ("accept_design_option", BROWSER),
    ("set_project_name", SETTINGS),
    ("set_project_units", SETTINGS),
    ("set_site_location", SETTINGS),
    ("set_project_currency", SETTINGS),
    ("create_material", MATERIALS),
    ("set_material", MATERIALS),
    ("create_wall_type", TYPE),
    ("create_floor_type", TYPE),
    ("set_wall_type", TYPE),
    ("set_floor_type", TYPE),
    (
        "create_arc_wall",
        Elsewhere::Gap("Wall tool arc drawing method (ADR 0012, drawing-tools)"),
    ),
    (
        "create_annotation_tags",
        Elsewhere::Gap("M7-17.6 Tag All Not Tagged (Annotate tab)"),
    ),
    (
        "load_family",
        Elsewhere::Gap("M7-17.7 Load Family from the library (Architecture tab)"),
    ),
    (
        "set_parameter_definition",
        Elsewhere::Gap("M7-17.8 Project Parameters window (Manage tab)"),
    ),
    (
        "set_phase",
        Elsewhere::Gap("M7-17.9 Phases window: rename and reorder"),
    ),
    (
        "delete_phase",
        Elsewhere::Gap("M7-17.9 Phases window: delete with merge"),
    ),
    ("set_opening", PROPS_GAP),
    ("set_column", PROPS_GAP),
    ("set_beam", PROPS_GAP),
    ("set_grid", PROPS_GAP),
    ("set_reference_plane", PROPS_GAP),
    ("set_roof", PROPS_GAP),
    ("set_ceiling", PROPS_GAP),
    ("set_stair", PROPS_GAP),
    ("set_railing", PROPS_GAP),
    ("set_room", PROPS_GAP),
    ("set_text_note", PROPS_GAP),
    ("set_dimension", PROPS_GAP),
    ("set_annotation_tag", PROPS_GAP),
    ("set_model_curve", PROPS_GAP),
    ("set_family_instance", PROPS_GAP),
    ("create_column_type", TYPE_GAP),
    ("set_column_type", TYPE_GAP),
    ("create_beam_type", TYPE_GAP),
    ("set_beam_type", TYPE_GAP),
    ("create_roof_type", TYPE_GAP),
    ("set_roof_type", TYPE_GAP),
    ("create_ceiling_type", TYPE_GAP),
    ("set_ceiling_type", TYPE_GAP),
    ("create_stair_type", TYPE_GAP),
    ("create_railing_type", TYPE_GAP),
    ("create_text_note_type", TYPE_GAP),
    ("set_text_note_type", TYPE_GAP),
    ("create_dimension_type", TYPE_GAP),
    ("set_dimension_type", TYPE_GAP),
    ("create_annotation_tag_type", TYPE_GAP),
    ("set_annotation_tag_type", TYPE_GAP),
    ("create_family_type", TYPE_GAP),
    ("set_family_type", TYPE_GAP),
    ("create_foundation_type", TYPE_GAP),
    ("set_foundation_type", TYPE_GAP),
    ("set_foundation", PROPS_GAP),
    (
        "trim_curves",
        Elsewhere::Gap("M7-7.11.11 Trim needs a pick-the-part tool (drawing-tools)"),
    ),
    ("list_worksets", Elsewhere::Query),
    ("set_workset", BROWSER),
    ("delete_workset", BROWSER),
    ("set_pipe", PROPS_GAP),
    ("set_duct", PROPS_GAP),
    ("set_cable_tray", PROPS_GAP),
    ("set_conduit", PROPS_GAP),
    ("set_flex_pipe", PROPS_GAP),
    ("set_flex_duct", PROPS_GAP),
    ("create_pipe_type", TYPE_GAP),
    ("set_pipe_type", TYPE_GAP),
    ("create_duct_type", TYPE_GAP),
    ("set_duct_type", TYPE_GAP),
    ("create_cable_tray_type", TYPE_GAP),
    ("set_cable_tray_type", TYPE_GAP),
    ("create_conduit_type", TYPE_GAP),
    ("set_conduit_type", TYPE_GAP),
    ("create_flex_pipe_type", TYPE_GAP),
    ("set_flex_pipe_type", TYPE_GAP),
    ("create_flex_duct_type", TYPE_GAP),
    ("set_flex_duct_type", TYPE_GAP),
    ("create_mep_system_type", TYPE_GAP),
    ("set_mep_system_type", TYPE_GAP),
    ("create_flex_pipe", MEP_TOOLS_GAP),
    ("create_flex_duct", MEP_TOOLS_GAP),
    ("connect_mep", MEP_TOOLS_GAP),
    (
        "create_mep_system",
        Elsewhere::Gap("M7-14.16 Systems tab and System Browser: create a system"),
    ),
    (
        "set_mep_system",
        Elsewhere::Gap("M7-14.16 System Browser: edit a system"),
    ),
];

#[cfg(test)]
mod tests;
