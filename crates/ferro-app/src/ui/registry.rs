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
use crate::camera::CameraTool;
use crate::keymap::{KeyScheme, Target};
use crate::tools::ToolKind;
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

/// What the Work Plane panel does to the active view's work plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkPlaneAction {
    /// *Clear Work Plane* (ADR 0037 §5): the view draws on its level again.
    Clear,
    /// *Show Work Plane* (ADR 0037 §1): toggle its grid in this open view.
    Show,
}

/// A Collaborate command of a workshared model (ADR 0020 §4, Revit's *Collaborate* tab).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CollaborateAction {
    /// *Save as Central*: the open model becomes a central and its first local copy.
    SaveAsCentral,
    /// *Create Local*: a new local copy of a central, opened.
    CreateLocal,
    /// *Synchronize and Modify Settings*: the Synchronize with Central dialog.
    SynchronizeDialog,
    /// *Synchronize Now*: synchronize, relinquishing everything.
    SynchronizeNow,
    /// *Reload Latest*: take the others' changes without writing.
    ReloadLatest,
    /// *Relinquish All Mine*: give back every element and workset this copy owns.
    RelinquishAllMine,
    /// *Compact Central*: archive the change sets older than the central's base.
    CompactCentral,
    /// The Editing Requests window: ask for elements, grant or deny requests.
    EditingRequests,
}

impl CollaborateAction {
    /// Every Collaborate command.
    pub const ALL: [CollaborateAction; 8] = [
        CollaborateAction::SaveAsCentral,
        CollaborateAction::CreateLocal,
        CollaborateAction::SynchronizeDialog,
        CollaborateAction::SynchronizeNow,
        CollaborateAction::ReloadLatest,
        CollaborateAction::RelinquishAllMine,
        CollaborateAction::CompactCentral,
        CollaborateAction::EditingRequests,
    ];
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
    /// Open a dock panel (Materials, Library).
    Panel(super::dock::DockPanel),
    Phases,
    DesignOptions,
    Renovate(RenovationStatus),
    AiConsole,
    ManagePlugins,
    ReloadPlugins,
    NewPlugin,
    /// Enable worksharing, or open the Worksets window (ADR 0020).
    Worksets,
    /// Cap the open ends of the selected MEP curves, else of all (ADR 0019).
    MepCaps,
    /// Place the fittings again at the ends of the selected MEP curves.
    RegenerateMepFittings,
    /// Revit's `+` on a fitting: the selected elbow becomes a tee.
    UpgradeFitting,
    /// Revit's `−` on a fitting: the selected tee becomes an elbow.
    DowngradeFitting,
    /// Close every View tab but the active one (Revit Close Inactive).
    CloseInactiveViews,
    /// Tag All Not Tagged in the active view (`create_annotation_tags`).
    TagAll,
    /// The Load Family window: the bundled library and the user folder.
    LoadFamily,
    /// The Project Parameters window (`set_parameter_definition`).
    ProjectParameters,
    /// The Marketplace window: search, install and buy plugins.
    Marketplace,
    /// Flip the selection along the red (0), green (1) or blue (2) axis
    /// about its centre (SketchUp *Flip Along*, `mirror_elements`).
    FlipAlong(u8),
    /// *Reset Axes*: the active view's axis frame back to the model axes.
    ResetAxes,
    /// The active view's work plane (ADR 0037): *Clear* or *Show*.
    WorkPlane(WorkPlaneAction),
    /// A SketchUp camera tool (ADR 0030 §8).
    Camera(CameraTool),
    /// *Previous*: the view before the last orbit, pan, zoom or camera tool.
    PreviousView,
    /// Select by type in editing: faces (0), edges (1) or corners (2) of
    /// the edited element (ADR 0030 amendment 3 §10).
    SelectSub(u8),
    /// Open the System Browser (ADR 0019 §13).
    SystemBrowser,
    /// Revit *Create System*: a system from the selected fixtures,
    /// terminals or equipment.
    CreateSystem,
    /// A Collaborate command (ADR 0020 §4).
    Collaborate(CollaborateAction),
}

/// The selected MEP curves, in id order.
fn selected_mep_curves(app: &FerroApp) -> Vec<ferro_core::ElementId> {
    let doc = app.doc();
    let mut v: Vec<_> = app
        .interaction
        .selection()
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

/// The one selected pipe, duct, cable tray or conduit fitting.
fn selected_fitting(app: &FerroApp) -> Option<ferro_core::ElementId> {
    single_selected(app).filter(|id| {
        app.doc().get(*id).is_some_and(|e| {
            e.as_family_instance().is_some()
                && ferro_core::model::mep::fitting::is_fitting_category(e.category)
        })
    })
}

/// Whether the one selected fitting can change by `plan`.
fn fitting_changes(
    app: &FerroApp,
    plan: fn(
        &ferro_core::model::Document,
        ferro_core::ElementId,
    ) -> Result<ferro_core::model::mep::resolve::ChangePlan, String>,
) -> bool {
    selected_fitting(app).is_some_and(|id| plan(app.doc(), id).is_ok())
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
    let mut it = app.interaction.selection().iter();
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
            C::Panel(_) => 32,
            C::Phases => 33,
            C::DesignOptions => 34,
            C::Renovate(_) => 35,
            C::AiConsole => 36,
            C::ManagePlugins => 37,
            C::ReloadPlugins => 38,
            C::NewPlugin => 39,
            C::Worksets => 40,
            C::MepCaps => 41,
            C::RegenerateMepFittings => 42,
            C::CloseInactiveViews => 43,
            C::TagAll => 44,
            C::LoadFamily => 45,
            C::ProjectParameters => 46,
            C::Marketplace => 47,
            C::FlipAlong(_) => 48,
            C::ResetAxes => 49,
            C::Camera(_) => 50,
            C::PreviousView => 51,
            C::SelectSub(_) => 52,
            C::SystemBrowser => 53,
            C::CreateSystem => 54,
            C::WorkPlane(_) => 55,
            C::UpgradeFitting => 56,
            C::DowngradeFitting => 57,
            C::Collaborate(_) => 58,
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
            C::Panel(super::dock::DockPanel::Materials),
            C::Panel(super::dock::DockPanel::Library),
            C::Phases,
            C::DesignOptions,
            C::AiConsole,
            C::ManagePlugins,
            C::ReloadPlugins,
            C::NewPlugin,
            C::Worksets,
            C::MepCaps,
            C::RegenerateMepFittings,
            C::UpgradeFitting,
            C::DowngradeFitting,
            C::CloseInactiveViews,
            C::TagAll,
            C::LoadFamily,
            C::ProjectParameters,
            C::Marketplace,
            C::ResetAxes,
            C::WorkPlane(WorkPlaneAction::Clear),
            C::WorkPlane(WorkPlaneAction::Show),
            C::PreviousView,
            C::SystemBrowser,
            C::CreateSystem,
        ];
        v.extend(CollaborateAction::ALL.map(C::Collaborate));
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
        v.extend([0, 1, 2].map(C::FlipAlong));
        v.extend(
            [
                CameraTool::ZoomWindow,
                CameraTool::PositionCamera,
                CameraTool::Walk,
                CameraTool::LookAround,
            ]
            .map(C::Camera),
        );
        v.extend([0, 1, 2].map(C::SelectSub));
        v
    }

    /// `Ok` when the command can run now, else why not.
    pub fn available(self, app: &FerroApp) -> Result<(), &'static str> {
        use AppCommand as C;
        let any = !app.interaction.selection().is_empty();
        match self {
            C::Copy | C::CopyToClipboard | C::Renovate(_) | C::FlipAlong(_) => {
                ok_if(any, SELECT_FIRST)
            }
            C::Paste => ok_if(!app.clipboard.is_empty(), "Copy elements first"),
            C::EditInPlace => ok_if(single_selected(app).is_some(), "Select one element"),
            C::Undo => ok_if(app.can_undo_now(), "Nothing to undo"),
            C::Redo => ok_if(app.can_redo_now(), "Nothing to redo"),
            C::FlipSection => ok_if(app.section.is_some(), "No section plane"),
            C::ResetAxes => ok_if(app.axis_frame().is_some(), "The axes are the model axes"),
            C::WorkPlane(_) => ok_if(app.has_work_plane(), "No work plane in this view"),
            C::SelectSub(_) => ok_if(
                app.sub_editing().is_some(),
                "Edit an element first (double-click it)",
            ),
            C::ClearSection => ok_if(
                app.section_state().is_some(),
                "No section plane or box in this 3D view",
            ),
            C::CreateSystem => {
                let sel: Vec<_> = app.interaction.selection().iter().copied().collect();
                super::system_browser::create_system_command(app.doc(), &sel, None).map(|_| ())
            }
            C::RegenerateMepFittings => ok_if(
                !selected_mep_curves(app).is_empty(),
                "Select pipes, ducts, cable trays or conduits first",
            ),
            C::UpgradeFitting => ok_if(
                fitting_changes(app, ferro_core::model::mep::resolve::upgrade_plan),
                "Select an elbow joined to two curves, with a tee rule for its size",
            ),
            C::DowngradeFitting => ok_if(
                fitting_changes(app, ferro_core::model::mep::resolve::downgrade_plan),
                "Select a tee whose only open end is a run end, with an elbow rule for its size",
            ),
            C::CloseInactiveViews => ok_if(app.view_tabs().len() > 1, "Only one view is open"),
            C::TagAll => ok_if(app.active_view().is_some(), "Open a view first"),
            C::Parallel => app.projection_locked().map_or(Ok(()), Err),
            C::PreviousView => ok_if(app.camera_tools.has_previous(), "No earlier view"),
            C::Collaborate(a) => app.collaborate_available(a),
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
            C::Camera(t) => app.camera_tools.tool == Some(t),
            C::WorkPlane(WorkPlaneAction::Show) => app.show_work_plane(),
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
                app.interaction.selection().len()
            )),
            // Named as the button reads now (Edit type / Edit Form).
            C::EditInPlace => self
                .label_now(app)
                .map(|l| format!("{l}: edit in place (same as a double-click)")),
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
    /// Starts a tool on one drawing method, by the method's stable key
    /// (Structural Column → `column.structural`, ADR 0038 §6).
    ToolMethod(ToolKind, &'static str),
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
            Run::ToolMethod(tool, key) => Some(SearchAction::ToolMethod(tool, key)),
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
            Run::Create(_) | Run::ToolMethod(..) | Run::Menu | Run::Widget(_) | Run::Bar => {
                (Ok(()), false)
            }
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
        let running = app.interaction.tool().kind == k;
        let gate = tool_strip::tool_drawable(app, k);
        return (ok_if(running || gate, DRAW_GATE), running);
    }
    let any = !app.interaction.selection().is_empty();
    let pinned = |p: bool| {
        let doc = app.doc();
        app.interaction
            .selection()
            .iter()
            .any(|id| doc.get(*id).is_some_and(|e| e.pinned == p))
    };
    let enabled = match t {
        Target::Hide => ok_if(any, SELECT_FIRST),
        Target::UnhideAll => ok_if(
            !app.hidden.is_empty() || !app.view_hidden_categories().is_empty(),
            "Nothing is hidden in this view",
        ),
        Target::Delete => ok_if(
            any || !app.interaction.sub_selection().is_empty(),
            SELECT_FIRST,
        ),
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
        Target::Finish => ok_if(finishing(app), "Nothing to finish"),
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
    if let Some(run) = &mut app.ui_script {
        run.note_invoked(e.id);
    }
    app.ribbon.invoked += 1;
    if let Run::Target(t) = e.run {
        if let Some(k) = t.tool() {
            if app.interaction.tool().kind == k && t != Target::Select {
                app.restart_tool();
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
                let mut v: Vec<_> = self.interaction.selection().iter().copied().collect();
                v.sort();
                self.clipboard = v;
                self.paste();
            }
            C::CopyToClipboard => {
                let mut v: Vec<_> = self.interaction.selection().iter().copied().collect();
                v.sort();
                let n = v.len();
                self.clipboard = v;
                self.say(format!("Copied {n} element(s)"), false);
            }
            C::Paste => self.paste(),
            C::SelectAll => {
                let ids = self
                    .doc()
                    .elements()
                    .filter(|e| e.geometry().is_some())
                    .map(|e| e.id)
                    .collect();
                self.select_by_id(ids);
            }
            C::ClearSelection => self.interaction.selection_mut().clear(),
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
            C::Parallel => {
                self.set_projection(!self.camera.parallel);
            }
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
            C::Panel(p) => super::dock::open_panel(self, p),
            C::Collaborate(a) => self.collaborate(a),
            C::SystemBrowser => {
                super::dock::open_panel(self, super::dock::DockPanel::SystemBrowser)
            }
            C::CreateSystem => {
                super::system_browser::create_system(self, None);
                super::dock::open_panel(self, super::dock::DockPanel::SystemBrowser);
            }
            C::Phases => self.manage.phases_open = true,
            C::DesignOptions => {
                super::dock::open_panel(self, super::dock::DockPanel::ProjectBrowser)
            }
            C::TagAll => self.manage.open_tag_all(),
            C::LoadFamily => self.manage.load_family_open = true,
            C::ProjectParameters => self.manage.parameters_open = true,
            C::FlipAlong(axis) => {
                let sel: Vec<_> = self.interaction.selection().iter().copied().collect();
                let label = ["Flip Along Red", "Flip Along Green", "Flip Along Blue"]
                    .get(usize::from(axis))
                    .copied();
                match crate::tools::flip_along(
                    self.doc(),
                    &sel,
                    usize::from(axis),
                    self.axis_frame().as_ref(),
                ) {
                    Ok(cmd) => {
                        self.run_as(cmd, label);
                    }
                    Err(m) => self.say(m, true),
                }
            }
            C::ResetAxes => self.reset_axes(),
            C::WorkPlane(WorkPlaneAction::Clear) => self.clear_work_plane(),
            C::WorkPlane(WorkPlaneAction::Show) => self.toggle_show_work_plane(),
            C::Camera(t) => self.camera_tools.tool = Some(t),
            C::PreviousView => {
                self.camera_tools.previous(&mut self.camera);
            }
            C::SelectSub(k) => {
                use crate::tools::sub::SubKind;
                let kind = [SubKind::Face, SubKind::Edge, SubKind::Corner]
                    .get(usize::from(k))
                    .copied()
                    .unwrap_or(SubKind::Face);
                self.select_sub_kind(kind);
            }
            C::Renovate(s) => self.renovate(s),
            C::AiConsole => super::ai::open(self),
            C::ManagePlugins => self.plugins.show_window = true,
            C::Marketplace => self.open_marketplace(),
            C::ReloadPlugins => {
                self.reload_plugins();
                self.say("Plugins reloaded", false);
            }
            C::NewPlugin => self.plugins.new_name = Some(String::new()),
            C::Worksets => {
                if self.session.doc().is_workshared() {
                    self.open_worksets_window();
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
            C::CloseInactiveViews => {
                let active = self.active_view();
                for t in self.view_tabs() {
                    if Some(t.view) != active {
                        self.close_view_tab(t.view);
                    }
                }
            }
            C::UpgradeFitting | C::DowngradeFitting => {
                let Some(element) = selected_fitting(self) else {
                    return;
                };
                let tool = if c == C::UpgradeFitting {
                    "upgrade_fitting"
                } else {
                    "downgrade_fitting"
                };
                if let Ok(cmd) = ferro_core::AnyCommand::from_tool(
                    tool,
                    &serde_json::json!({ "element": element }),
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
use Run::{App, Bar, Create, Menu, Pending, ToolMethod, Widget};

const fn tool(id: &'static str, label: &'static str, icon: Icon, t: Target) -> RegistryEntry {
    RegistryEntry {
        id,
        label,
        icon,
        run: Run::Target(t),
        ..E
    }
}

/// The head of a split button or dropdown: its label, icon and tooltip.
const fn head(
    id: &'static str,
    label: &'static str,
    icon: Icon,
    tip: &'static str,
) -> RegistryEntry {
    RegistryEntry {
        id,
        label,
        icon,
        tip,
        run: Menu,
        ..E
    }
}

/// Why *Clean Up* and *Make Faces* are not available yet.
const EDGE_EDITING: &str = "Runs on the edited Form once the edge editing tools land (M7-24.12.5)";

/// A function Revit has and Ferro does not yet: shown disabled with `why`.
const fn pending(
    id: &'static str,
    label: &'static str,
    icon: Icon,
    why: &'static str,
) -> RegistryEntry {
    RegistryEntry {
        id,
        label,
        icon,
        run: Pending(why),
        ..E
    }
}

// Disabled reasons shared by several pending entries.
const BY_FACE: &str = "Hosting elements on mass faces needs an ADR (Model by Face)";
const CURTAIN: &str = "Curtain walls need their own ADR (systems, grids and mullions)";
const AREA: &str = "Areas and area plans need their own ADR (ADR 0015 follow-up)";
const OPENING: &str =
    "Openings by face, shaft, wall, vertical and dormer need an opening ADR (doors and windows cut their own)";
const FRAMING: &str = "Trusses and braces need structural framing types (ADR 0015 follow-up)";
const REINFORCEMENT: &str = "Reinforcement needs its own ADR (structural detailing)";
const FITTING: &str =
    "Fittings are placed at run ends automatically; placing one by hand needs fitting families (ADR 0019)";
const MEP_FAMILY: &str =
    "MEP equipment needs loadable MEP families with connectors (ADR 0019 follow-up)";
const DIMENSIONS: &str = "Angular, radial and spot dimensions need an ADR 0016 amendment";
const SITE: &str = "Site modelling needs its own ADR";

/// Every user-facing function. Order is the palette's tie order.
pub const ENTRIES: &[RegistryEntry] = &[
    // Select
    RegistryEntry {
        tip: "Modify: end the command and select (Esc)",
        ..tool("modify", "Modify", Icon::Select, Target::Select)
    },
    // Mode (drawing-tools, ADR 0012 §6 amendment)
    RegistryEntry {
        tip: "Finish the sketch, chain, waiting ghost, command or edit mode (Enter); Esc cancels",
        ..tool("finish", "Finish", Icon::Accept, Target::Finish)
    },
    // Sketch tools
    RegistryEntry {
        tip: "Draw edges; closed loops make faces",
        aliases: &["L", "PL"],
        mcp: &["imprint_face"],
        ..tool("line", "Line", Icon::Line, Target::Line)
    },
    RegistryEntry {
        tip: "Draw a rectangular face; Tab: rotated, by 3 points",
        aliases: &["REC"],
        mcp: &["create_rectangle", "create_polygon"],
        ..tool("rectangle", "Rectangle", Icon::Rectangle, Target::Rectangle)
    },
    RegistryEntry {
        tip: "Draw a circular face (type 24s for 24 segments)",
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
        tip: "Draw a polygon face by points; Tab: regular, inscribed or circumscribed (type 6s for 6 sides)",
        aliases: &["POL"],
        mcp: &["create_polygon"],
        ..tool("polygon", "Polygon", Icon::Polygon, Target::Polygon)
    },
    RegistryEntry {
        tip: "Draw a freehand stroke: click, move, click; on a face it splits it",
        aliases: &["FH"],
        mcp: &["imprint_face", "create_polygon"],
        ..tool("freehand", "Freehand", Icon::Freehand, Target::Freehand)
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
        mcp: &["rotate_elements", "rotate_geometry"],
        ..tool("rotate", "Rotate", Icon::Rotate, Target::Rotate)
    },
    RegistryEntry {
        tip: "Scale the selection about a base point",
        aliases: &["SC"],
        mcp: &["scale_elements", "scale_geometry"],
        ..tool("scale", "Scale", Icon::Scale, Target::Scale)
    },
    RegistryEntry {
        tip: "Mirror the selection: pick an axis edge, or two axis points",
        aliases: &["MI", "MM"],
        mcp: &["mirror_elements"],
        ..tool("mirror", "Mirror", Icon::Mirror, Target::Mirror)
    },
    RegistryEntry {
        id: "select_faces",
        label: "Faces",
        long: "Select faces",
        icon: Icon::Select,
        tip: "Editing: select every face, or keep only the faces of the selection, or the faces touching it",
        run: App(A::SelectSub(0)),
        ..E
    },
    RegistryEntry {
        id: "select_edges",
        label: "Edges",
        long: "Select edges",
        icon: Icon::Select,
        tip: "Editing: select every edge, or keep only the edges of the selection, or the edges touching it",
        run: App(A::SelectSub(1)),
        ..E
    },
    RegistryEntry {
        id: "select_corners",
        label: "Corners",
        long: "Select corners",
        icon: Icon::Select,
        tip: "Editing: select every corner, or keep only the corners of the selection, or the corners touching it",
        run: App(A::SelectSub(2)),
        ..E
    },
    RegistryEntry {
        id: "flip_red",
        label: "Flip Along Red",
        icon: Icon::FlipAlong,
        tip: "Flip the selection along the red (X) axis about its centre",
        run: App(A::FlipAlong(0)),
        ..E
    },
    RegistryEntry {
        id: "flip_green",
        label: "Flip Along Green",
        icon: Icon::FlipAlong,
        tip: "Flip the selection along the green (Y) axis about its centre",
        run: App(A::FlipAlong(1)),
        ..E
    },
    RegistryEntry {
        id: "flip_blue",
        label: "Flip Along Blue",
        icon: Icon::FlipAlong,
        tip: "Flip the selection along the blue (Z) axis about its centre",
        run: App(A::FlipAlong(2)),
        ..E
    },
    head(
        "flip_along",
        "Flip Along",
        Icon::FlipAlong,
        "Flip the selection along the red, green or blue axis about its centre",
    ),
    head(
        "shapes",
        "Shapes",
        Icon::Rectangle,
        "Draw a rectangle, circle or polygon",
    ),
    head(
        "push_pull_tools",
        "Push/Pull Tools",
        Icon::PushPull,
        "Push or pull one face, or several together",
    ),
    head(
        "construction",
        "Construction",
        Icon::Tape,
        "Measure, dimension, label and place the drawing axes",
    ),
    head(
        "solid_tools",
        "Solid Tools",
        Icon::Subtract,
        "Combine, cut and imprint Forms",
    ),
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
        tip: "Measure distances; from an edge place a guide line, from a point a guide point (Ctrl measures only); type a length after measuring to rescale Forms",
        aliases: &["DI"],
        mcp: &["create_reference_line", "create_reference_point"],
        ..tool("tape", "Tape Measure", Icon::Tape, Target::Tape)
    },
    RegistryEntry {
        tip: "Place a reference line at an angle: centre, reference direction, then the angle (snaps every 15°)",
        mcp: &["create_reference_line"],
        ..tool("protractor", "Protractor", Icon::Protractor, Target::Protractor)
    },
    RegistryEntry {
        tip: "Set this view's red, green and blue axes: origin, red, green; Tab: align to a face",
        ..tool("axes", "Axes", Icon::Axes, Target::Axes)
    },
    RegistryEntry {
        id: "reset_axes",
        label: "Reset Axes",
        icon: Icon::Axes,
        tip: "This view's axes back to the model axes",
        run: App(A::ResetAxes),
        ..E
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
        run: ToolMethod(ToolKind::Roof, "roof.extrusion"),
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
        long: "Room separation lines",
        icon: Icon::RoomSeparation,
        tip: "Room separation lines (bound rooms without walls)",
        run: ToolMethod(ToolKind::Room, "room.separator"),
        mcp: &["create_room_separation_lines"],
        ..E
    },
    RegistryEntry {
        id: "model_line",
        label: "Line 5 m",
        long: "Model line, 5 m along X",
        icon: Icon::ModelLine,
        tip: "A 5 m model line on the active level",
        run: Create("model_line"),
        mcp: &["create_model_curve"],
        ..E
    },
    // Curve tools (ADR 0014 §8, drawing-tools): Model Line draws model
    // curves by methods; each edit is a pick tool with Options Bar values.
    RegistryEntry {
        tip: "Model line: lines, arcs, circles and curves in 3D (Tab: next method)",
        mcp: &["create_model_curve"],
        ..tool("model_curve", "Model Line", Icon::ModelLine, Target::ModelCurve)
    },
    RegistryEntry {
        long: "Trim curves",
        tip: "Click a cutting model line, then the part of another to remove",
        mcp: &["trim_curves"],
        ..tool("curve_trim", "Trim", Icon::CurveTrim, Target::CurveTrim)
    },
    RegistryEntry {
        long: "Split curves",
        tip: "Click a model line where it is split in two",
        mcp: &["split_curves"],
        ..tool("curve_split", "Split", Icon::CurveSplit, Target::CurveSplit)
    },
    RegistryEntry {
        long: "Extend curves",
        tip: "Extend a model line to a boundary line, or by a length (Tab)",
        mcp: &["extend_curves"],
        ..tool("curve_extend", "Extend", Icon::CurveExtend, Target::CurveExtend)
    },
    RegistryEntry {
        long: "Merge curves",
        tip: "Click touching model lines and finish: they become one",
        mcp: &["merge_curves"],
        ..tool("curve_merge", "Merge", Icon::CurveMerge, Target::CurveMerge)
    },
    RegistryEntry {
        long: "Fillet curves",
        tip: "Click two model lines near a corner: an arc of the Options Bar radius rounds it",
        mcp: &["fillet_curves"],
        ..tool("curve_fillet", "Fillet", Icon::CurveFillet, Target::CurveFillet)
    },
    RegistryEntry {
        long: "Chamfer curves",
        tip: "Click two model lines near a corner: a line cuts it at the Options Bar distances",
        mcp: &["chamfer_curves"],
        ..tool("curve_chamfer", "Chamfer", Icon::CurveChamfer, Target::CurveChamfer)
    },
    RegistryEntry {
        long: "Blend curves",
        tip: "Click two model line ends: a smooth G1 / G2 curve joins them",
        mcp: &["blend_curves"],
        ..tool("curve_blend", "Blend", Icon::CurveBlend, Target::CurveBlend)
    },
    RegistryEntry {
        long: "Offset curves",
        tip: "Click a model line, then the side: the distance follows the cursor or is typed",
        mcp: &["offset_curves"],
        ..tool("curve_offset", "Offset Curve", Icon::CurveOffset, Target::CurveOffset)
    },
    RegistryEntry {
        long: "Rebuild curves",
        tip: "Click a model line: it is rebuilt with the Options Bar points and degree",
        mcp: &["rebuild_curves"],
        ..tool("curve_rebuild", "Rebuild", Icon::CurveRebuild, Target::CurveRebuild)
    },
    RegistryEntry {
        long: "Divide curves",
        tip: "Click a model line: it is divided by the Options Bar count or length",
        mcp: &["divide_curves"],
        ..tool("curve_divide", "Divide", Icon::CurveDivide, Target::CurveDivide)
    },
    head(
        "curve_more",
        "More",
        Icon::CurveRebuild,
        "Rebuild or divide a model line",
    ),
    RegistryEntry {
        tip: "Place a loaded family type: click a wall, face or level; Space rotates 90°, type a width for that type",
        long: "Place a Component",
        mcp: &["place_family_instance"],
        ..tool("family_place", "Component", Icon::FamilyPlace, Target::FamilyPlace)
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
        run: ToolMethod(ToolKind::Column, "column.structural"),
        mcp: &["create_column"],
        ..E
    },
    RegistryEntry {
        tip: "Beam: on the level, by 2 points in 3D, or as a chain",
        mcp: &["create_beam"],
        ..tool("beam", "Beam", Icon::Beam, Target::Beam)
    },
    RegistryEntry {
        tip: "Foundation: isolated footings, wall foundations or a slab",
        mcp: &["create_foundation"],
        ..tool("foundation", "Foundation", Icon::Foundation, Target::Foundation)
    },
    RegistryEntry {
        id: "foundation_isolated",
        label: "Isolated",
        long: "Foundation: isolated footing",
        icon: Icon::Foundation,
        tip: "Isolated footing: click, or a window over the grids",
        run: ToolMethod(ToolKind::Foundation, "foundation.isolated"),
        mcp: &["create_foundation"],
        ..E
    },
    RegistryEntry {
        id: "foundation_wall",
        label: "Wall",
        long: "Foundation: wall",
        icon: Icon::Foundation,
        tip: "Wall foundation: pick walls",
        run: ToolMethod(ToolKind::Foundation, "foundation.wall"),
        mcp: &["create_foundation"],
        ..E
    },
    RegistryEntry {
        id: "foundation_slab",
        label: "Slab",
        long: "Foundation: slab",
        icon: Icon::Foundation,
        tip: "Foundation slab: sketch, or click inside walls",
        run: ToolMethod(ToolKind::Foundation, "foundation.slab_sketch"),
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
        long: "Tag by Category",
        tip: "Tag by Category: click an element (Tab: with a leader)",
        mcp: &["create_annotation_tag"],
        ..tool("annotation_tag", "Tag", Icon::Tag, Target::AnnotationTag)
    },
    // M7-17.6..17.9 (Properties and registry gaps)
    RegistryEntry {
        id: "tag_all",
        label: "Tag All",
        long: "Tag All Not Tagged",
        icon: Icon::TagAll,
        tip: "Tag every untagged element of the chosen categories in the active view",
        run: App(A::TagAll),
        mcp: &["create_annotation_tags"],
        ..E
    },
    RegistryEntry {
        id: "load_family",
        label: "Load Family",
        icon: Icon::LoadFamily,
        tip: "Load a family from the bundled library or your families folder",
        run: App(A::LoadFamily),
        mcp: &["load_family"],
        ..E
    },
    RegistryEntry {
        id: "project_parameters",
        label: "Project Parameters",
        icon: Icon::ProjectParameters,
        tip: "Define project parameters: key, data type, group, instance or type binding",
        run: App(A::ProjectParameters),
        mcp: &["set_parameter_definition"],
        ..E
    },
    // Systems (ADR 0019 §12, §13): the MEP routing tools.
    RegistryEntry {
        tip: "Duct: click points of a run (fittings are placed at the turns); a + connector or a duct joins it",
        mcp: &["create_duct"],
        ..tool("duct", "Duct", Icon::Duct, Target::Duct)
    },
    RegistryEntry {
        tip: "Pipe: click points of a run (elbows and tees are placed for you); a + connector or a pipe joins it",
        mcp: &["create_pipe"],
        ..tool("pipe", "Pipe", Icon::Pipe, Target::Pipe)
    },
    RegistryEntry {
        tip: "Cable tray: click points of a run; fittings at the turns",
        mcp: &["create_cable_tray"],
        ..tool("cable_tray", "Cable Tray", Icon::CableTray, Target::CableTray)
    },
    RegistryEntry {
        tip: "Conduit: click points of a run; bends at the turns",
        mcp: &["create_conduit"],
        ..tool("conduit", "Conduit", Icon::Conduit, Target::Conduit)
    },
    RegistryEntry {
        tip: "Flex duct: a spline through clicked points, tangent to the connectors it joins",
        mcp: &["create_flex_duct"],
        ..tool("flex_duct", "Flex Duct", Icon::FlexDuct, Target::FlexDuct)
    },
    RegistryEntry {
        tip: "Flex pipe: a spline through clicked points, tangent to the connectors it joins",
        mcp: &["create_flex_pipe"],
        ..tool("flex_pipe", "Flex Pipe", Icon::FlexPipe, Target::FlexPipe)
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
        id: "create_mep_system",
        label: "Create System",
        icon: Icon::Fixture,
        tip: "Put the selected fixtures, terminals or equipment in a new system",
        run: App(A::CreateSystem),
        mcp: &["create_mep_system"],
        ..E
    },
    RegistryEntry {
        id: "system_browser",
        label: "System Browser",
        icon: Icon::Panels,
        tip: "Open the System Browser: systems, their members and warnings",
        run: App(A::SystemBrowser),
        ..E
    },
    RegistryEntry {
        id: "upgrade_fitting",
        label: "Upgrade",
        long: "Upgrade fitting",
        icon: Icon::FittingUpgrade,
        tip: "Turn the selected elbow into a tee, the new end left open (Revit +)",
        run: App(A::UpgradeFitting),
        mcp: &["upgrade_fitting"],
        ..E
    },
    RegistryEntry {
        id: "downgrade_fitting",
        label: "Downgrade",
        long: "Downgrade fitting",
        icon: Icon::FittingDowngrade,
        tip: "Turn the selected tee with one open run end back into an elbow (Revit −)",
        run: App(A::DowngradeFitting),
        mcp: &["downgrade_fitting"],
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
        tip: "Enable worksharing, or manage worksets: new, rename, delete, open / close",
        run: App(A::Worksets),
        mcp: &["create_workset"],
        ..E
    },
    RegistryEntry {
        id: "save_as_central",
        label: "Save as Central",
        icon: Icon::Central,
        tip: "Make the open model a central on a shared folder; this file becomes its first local copy",
        run: App(A::Collaborate(CollaborateAction::SaveAsCentral)),
        mcp: &["create_central"],
        ..E
    },
    RegistryEntry {
        id: "create_local",
        label: "Create Local",
        icon: Icon::CreateLocal,
        tip: "Make your own local copy of a central and open it",
        run: App(A::Collaborate(CollaborateAction::CreateLocal)),
        mcp: &["create_local"],
        ..E
    },
    RegistryEntry {
        id: "compact_central",
        label: "Compact Central",
        icon: Icon::Compact,
        tip: "Archive the central's change sets older than its latest base",
        run: App(A::Collaborate(CollaborateAction::CompactCentral)),
        mcp: &["compact_central"],
        ..E
    },
    RegistryEntry {
        id: "synchronize",
        label: "Synchronize",
        long: "Synchronize with Central",
        icon: Icon::Synchronize,
        tip: "Send your changes to the central and take the others'",
        run: Menu,
        ..E
    },
    RegistryEntry {
        id: "synchronize_modify",
        label: "Synchronize and Modify Settings",
        icon: Icon::Synchronize,
        tip: "Synchronize with Central with a comment, choosing what to relinquish",
        run: App(A::Collaborate(CollaborateAction::SynchronizeDialog)),
        mcp: &["synchronize_central"],
        ..E
    },
    RegistryEntry {
        id: "synchronize_now",
        label: "Synchronize Now",
        icon: Icon::Synchronize,
        tip: "Synchronize with Central now, relinquishing everything you borrowed",
        run: App(A::Collaborate(CollaborateAction::SynchronizeNow)),
        ..E
    },
    RegistryEntry {
        id: "reload_latest",
        label: "Reload Latest",
        icon: Icon::Reload,
        tip: "Take the others' synchronized changes; yours stay unsynchronized",
        run: App(A::Collaborate(CollaborateAction::ReloadLatest)),
        mcp: &["reload_central"],
        ..E
    },
    RegistryEntry {
        id: "relinquish_all_mine",
        label: "Relinquish All Mine",
        icon: Icon::Relinquish,
        tip: "Give back every element and workset you own that has no unsynchronized change",
        run: App(A::Collaborate(CollaborateAction::RelinquishAllMine)),
        mcp: &["relinquish_elements"],
        ..E
    },
    RegistryEntry {
        id: "editing_requests",
        label: "Editing Requests",
        icon: Icon::EditingRequests,
        tip: "Ask owners for the selected elements; grant or deny requests made to you",
        run: App(A::Collaborate(CollaborateAction::EditingRequests)),
        mcp: &["request_elements", "set_editing_request"],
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
        long: "Trim Forms",
        tip: "Cut one Form with another; the cutter Form stays",
        mcp: &["subtract_forms"],
        ..tool("trim", "Trim", Icon::Subtract, Target::Trim)
    },
    RegistryEntry {
        long: "Split Forms",
        tip: "Split two Forms into their difference, overlap and remainder",
        mcp: &["split_forms"],
        ..tool("split_forms", "Split", Icon::Split, Target::Split)
    },
    RegistryEntry {
        long: "Outer Shell",
        tip: "Keep only the outer skin of overlapping Forms",
        mcp: &["outer_shell"],
        ..tool("outer_shell", "Outer Shell", Icon::Unite, Target::OuterShell)
    },
    RegistryEntry {
        tip: "Imprint the lines where two Forms' faces cross onto both (SketchUp Intersect Faces); no volume changes",
        mcp: &["intersect_faces"],
        ..tool(
            "intersect_faces",
            "Intersect Faces",
            Icon::IntersectFaces,
            Target::IntersectFaces,
        )
    },
    RegistryEntry {
        tip: "Cut solid edges back to a flat face a distance along both faces",
        mcp: &["chamfer_edges"],
        ..tool(
            "chamfer_edges",
            "Chamfer Edges",
            Icon::EdgeChamfer,
            Target::ChamferEdges,
        )
    },
    RegistryEntry {
        tip: "Round solid edges to a radius",
        mcp: &["fillet_edges"],
        ..tool(
            "fillet_edges",
            "Fillet Edges",
            Icon::EdgeFillet,
            Target::FilletEdges,
        )
    },
    RegistryEntry {
        long: "Clean up (merge coplanar faces)",
        tip: "Erase the edges between faces in one plane on the edited Form (SketchUp CleanUp)",
        mcp: &["merge_coplanar_faces"],
        ..pending("clean_up", "Clean Up", Icon::FaceMerge, EDGE_EDITING)
    },
    RegistryEntry {
        tip: "Give each closed planar loop of open edges on the edited Form a face (SketchUp Make Faces)",
        mcp: &["create_faces"],
        ..pending("make_faces", "Make Faces", Icon::FaceFromEdges, EDGE_EDITING)
    },
    RegistryEntry {
        tip: "Move several faces together along their normals, out or in; the faces around them follow (SketchUp Joint Push Pull)",
        mcp: &["thicken_faces"],
        ..tool(
            "thicken_faces",
            "Thicken Faces",
            Icon::FaceThicken,
            Target::ThickenFaces,
        )
    },
    RegistryEntry {
        tip: "Sweep a flat face along a path of edges or a model curve (SketchUp Follow Me)",
        mcp: &["follow_me"],
        ..tool("follow_me", "Follow Me", Icon::FollowMe, Target::FollowMe)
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
        id: "account",
        label: "Sign in…",
        long: "Ferro account",
        icon: Icon::About,
        tip: "Sign in, your licences, Sign out",
        run: Widget(super::ribbon::account_widget),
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
        id: "zoom_window",
        label: "Zoom Window",
        icon: Icon::ZoomWindow,
        tip: "Drag a rectangle to zoom to it (Revit Zoom in Region)",
        run: App(A::Camera(CameraTool::ZoomWindow)),
        aliases: &["ZR", "ZW"],
        ..E
    },
    RegistryEntry {
        id: "previous_view",
        label: "Previous",
        long: "Previous view",
        icon: Icon::PreviousView,
        tip: "Back to the view before the last orbit, pan, zoom or camera tool",
        run: App(A::PreviousView),
        aliases: &["ZP"],
        ..E
    },
    RegistryEntry {
        id: "position_camera",
        label: "Position Camera",
        icon: Icon::PositionCamera,
        tip: "Click where to stand (eye 1600 mm above it), or drag from there to where to look; then Look Around",
        run: App(A::Camera(CameraTool::PositionCamera)),
        ..E
    },
    RegistryEntry {
        id: "walk",
        label: "Walk",
        long: "Camera Walk",
        icon: Icon::Walk,
        tip: "Drag up / down to walk, left / right to turn; Shift sidesteps and rises, Ctrl runs",
        run: App(A::Camera(CameraTool::Walk)),
        ..E
    },
    RegistryEntry {
        id: "look_around",
        label: "Look Around",
        icon: Icon::LookAround,
        tip: "Drag to turn the view about the eye",
        run: App(A::Camera(CameraTool::LookAround)),
        ..E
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
        label: "Orthographic",
        long: "Orthographic / Perspective toggle",
        icon: Icon::Parallel,
        tip: "Orthographic projection (off = Perspective)",
        run: App(A::Parallel),
        ..E
    },
    head(
        "view_cube",
        "View Cube",
        Icon::ViewIso,
        "The View Cube's commands: Home, Front, projection, compass, orient and roll",
    ),
    RegistryEntry {
        tip: "The View Cube's Home view",
        ..tool("cube_go_home", "Go Home", Icon::Home, Target::GoHome)
    },
    RegistryEntry {
        long: "Save View (View Cube)",
        tip: "Save the screen as a new 3D view",
        ..tool("cube_save_view", "Save View", Icon::Save, Target::SaveView)
    },
    RegistryEntry {
        tip: "Orbiting and View Cube clicks centre on the selection (toggle)",
        ..tool("cube_lock_to_selection", "Lock to Selection", Icon::Pin, Target::LockToSelection)
    },
    RegistryEntry {
        long: "Perspective projection",
        tip: "Show the active view in perspective",
        ..tool("projection_perspective", "Perspective", Icon::ViewIso, Target::Perspective)
    },
    RegistryEntry {
        long: "Orthographic (Parallel Projection)",
        tip: "Show the active view without perspective (parallel projection)",
        ..tool("projection_orthographic", "Orthographic", Icon::Parallel, Target::Orthographic)
    },
    RegistryEntry {
        tip: "Make the current view the View Cube's Home",
        ..tool("cube_set_home", "Set Current View as Home", Icon::Home, Target::SetHomeView)
    },
    RegistryEntry {
        tip: "Turn the View Cube so FRONT faces the current view direction",
        ..tool("cube_set_front", "Set View as Front", Icon::ViewFront, Target::SetFrontView)
    },
    RegistryEntry {
        tip: "FRONT faces −Y again in this view",
        ..tool("cube_reset_front", "Reset Front", Icon::ViewFront, Target::ResetFront)
    },
    RegistryEntry {
        tip: "Show or hide the compass ring under the View Cube",
        ..tool("cube_show_compass", "Show Compass", Icon::Protractor, Target::ShowCompass)
    },
    RegistryEntry {
        long: "Orient to a Plane…",
        tip: "Look straight at a face, reference plane or level: click it next",
        ..tool("cube_orient_to_plane", "Orient to a Plane", Icon::WorkPlane, Target::OrientToPlane)
    },
    RegistryEntry {
        long: "Roll view 90° clockwise",
        tip: "Roll the view 90° clockwise about the view direction",
        ..tool("cube_roll_clockwise", "Roll Clockwise", Icon::Rotate, Target::RollClockwise)
    },
    RegistryEntry {
        long: "Roll view 90° counterclockwise",
        tip: "Roll the view 90° counterclockwise about the view direction",
        ..tool("cube_roll_counterclockwise", "Roll Counterclockwise", Icon::Rotate, Target::RollCounterclockwise)
    },
    RegistryEntry {
        long: "View Cube Options…",
        tip: "Compass, orbit style, Home and Front",
        ..tool("cube_options", "View Cube Options", Icon::Options, Target::ViewCubeOptions)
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
        id: "family_library",
        label: "Library",
        long: "Family Library",
        icon: Icon::FamilyPlace,
        tip: "Open the Library panel: search the family library and click a family to place it",
        run: App(A::Panel(super::dock::DockPanel::Library)),
        mcp: &["list_library_families"],
        ..E
    },
    RegistryEntry {
        id: "materials",
        label: "Materials",
        icon: Icon::Materials,
        tip: "Open the Materials panel",
        run: App(A::Panel(super::dock::DockPanel::Materials)),
        ..E
    },
    RegistryEntry {
        id: "phases",
        label: "Phases",
        icon: Icon::Phases,
        tip: "Phases: rename, reorder, dates, delete with merge",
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
        tip: "Try view settings without changing the view; restore them, or apply them as one undo step",
        run: Bar,
        mcp: &["set_view"],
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
        id: "marketplace",
        label: "Marketplace",
        icon: Icon::Plugin,
        tip: "Search, install and buy plugins",
        run: App(A::Marketplace),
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
    },    // Revit ribbon layout (ADR 0022 amendment 2): split-button heads,
    // window commands and the functions Revit shows that Ferro does not
    // have yet, each disabled with its reason.
    head("walls", "Wall", Icon::Wall, "Wall: architectural, structural or by face"),
    pending(
        "wall_structural",
        "Structural Wall",
        Icon::Wall,
        "Structural walls need a structural usage parameter on walls (ADR 0015 follow-up)",
    ),
    pending("wall_by_face", "Wall by Face", Icon::ByFace, BY_FACE),
    head(
        "components",
        "Component",
        Icon::FamilyPlace,
        "Place a component: a door or window family, or one loaded from the library",
    ),
    head("columns", "Column", Icon::Column, "Column: architectural or structural"),
    pending("roof_by_face", "Roof by Face", Icon::ByFace, BY_FACE),
    head("floors", "Floor", Icon::Floor, "Floor: architectural, structural or slab edge"),
    pending(
        "floor_structural",
        "Structural Floor",
        Icon::Floor,
        "Structural floors need a structural usage parameter on floors (ADR 0015 follow-up)",
    ),
    pending(
        "floor_slab_edge",
        "Slab Edge",
        Icon::SlabEdge,
        "Slab edges need a profile swept along floor edges (ADR 0015 wave C)",
    ),
    pending("curtain_system", "Curtain System", Icon::Curtain, CURTAIN),
    pending("curtain_grid", "Curtain Grid", Icon::CurtainGrid, CURTAIN),
    pending("mullion", "Mullion", Icon::Mullion, CURTAIN),
    head("railings", "Railing", Icon::Railing, "Railing: sketch its path or place it on a host"),
    pending(
        "railing_on_host",
        "Place on Host",
        Icon::Railing,
        "Placing a railing on a stair or ramp needs railing hosts (ADR 0015 follow-up)",
    ),
    pending(
        "ramp",
        "Ramp",
        Icon::Ramp,
        "Ramps need their own element (ADR 0015 follow-up)",
    ),
    pending("model_text", "Model Text", Icon::ModelText, "Needs a model-text ADR"),
    pending(
        "model_group",
        "Model Group",
        Icon::Group,
        "No group concept: Form types replace groups (D-71)",
    ),
    pending("area", "Area", Icon::Area, AREA),
    pending("area_boundary", "Area Boundary", Icon::RoomSeparation, AREA),
    pending("opening_by_face", "By Face", Icon::Opening, OPENING),
    pending("opening_shaft", "Shaft", Icon::Shaft, OPENING),
    pending("opening_wall", "Wall", Icon::Opening, OPENING),
    pending("opening_vertical", "Vertical", Icon::Shaft, OPENING),
    pending("opening_dormer", "Dormer", Icon::Opening, OPENING),
    RegistryEntry {
        long: "Set Work Plane",
        tip: "Pick the plane new elements are drawn on: a level, reference plane, face or three points (Tab)",
        mcp: &["create_work_plane", "set_work_plane"],
        ..tool("work_plane_set", "Set", Icon::WorkPlane, Target::WorkPlane)
    },
    RegistryEntry {
        id: "work_plane_clear",
        label: "Clear",
        long: "Clear Work Plane",
        icon: Icon::WorkPlane,
        tip: "Forget this view's work plane; tools draw on the active level again",
        run: App(A::WorkPlane(WorkPlaneAction::Clear)),
        ..E
    },
    RegistryEntry {
        id: "work_plane_show",
        label: "Show",
        long: "Show Work Plane",
        icon: Icon::WorkPlane,
        tip: "Show the work plane grid in this view",
        run: App(A::WorkPlane(WorkPlaneAction::Show)),
        ..E
    },
    pending("truss", "Truss", Icon::Truss, FRAMING),
    pending("brace", "Brace", Icon::Brace, FRAMING),
    pending("rebar", "Rebar", Icon::Rebar, REINFORCEMENT),
    pending("area_reinforcement", "Area", Icon::Rebar, REINFORCEMENT),
    pending("path_reinforcement", "Path", Icon::Rebar, REINFORCEMENT),
    pending("duct_fitting", "Duct Fitting", Icon::Fitting, FITTING),
    pending("air_terminal", "Air Terminal", Icon::AirTerminal, MEP_FAMILY),
    pending("pipe_fitting", "Pipe Fitting", Icon::Fitting, FITTING),
    pending("plumbing_fixture", "Plumbing Fixture", Icon::Fixture, MEP_FAMILY),
    pending("electrical_equipment", "Equipment", Icon::Equipment, MEP_FAMILY),
    pending("lighting_fixture", "Lighting Fixture", Icon::Light, MEP_FAMILY),
    pending(
        "link_revit",
        "Link Revit",
        Icon::Link,
        "Revit models come in through Ferro Link (ADR 0002); a Manage Links window is pending",
    ),
    pending(
        "link_ifc",
        "Link IFC",
        Icon::Link,
        "Linking IFC needs an IFC reader (ADR 0002 follow-up); Ferro writes IFC today",
    ),
    pending(
        "import_cad",
        "Import CAD",
        Icon::Import,
        "Importing DWG or DXF needs a CAD reader (interop follow-up)",
    ),
    head("dimensions", "Dimension", Icon::Dimension, "Dimension: aligned, angular, radial or spot elevation"),
    pending("dimension_angular", "Angular", Icon::Angle, DIMENSIONS),
    pending("dimension_radial", "Radial", Icon::Radius, DIMENSIONS),
    pending("spot_elevation", "Spot Elevation", Icon::Level, DIMENSIONS),
    head("tags", "Tag", Icon::Tag, "Tag one element, or every untagged one"),
    pending("toposolid", "Toposolid", Icon::Toposolid, SITE),
    pending("site_component", "Site Component", Icon::FamilyPlace, SITE),
    RegistryEntry {
        tip: "Show or hide categories and worksets in this view",
        mcp: &["set_view"],
        ..tool(
            "visibility_graphics",
            "Visibility/ Graphics",
            Icon::VisibilityGraphics,
            Target::VisibilityGraphics,
        )
    },
    pending(
        "thin_lines",
        "Thin Lines",
        Icon::ThinLines,
        "Thin Lines needs lineweights in the renderer (viewport-render follow-up)",
    ),
    head("views_3d", "3D View", Icon::NewView, "New 3D view from what is on screen, or a camera"),
    pending(
        "camera",
        "Camera",
        Icon::Camera,
        "Camera views need a perspective view type (ADR 0021 follow-up)",
    ),
    pending(
        "callout",
        "Callout",
        Icon::Callout,
        "Callouts need plan and section views with crop regions (ADR 0021 follow-up)",
    ),
    RegistryEntry {
        id: "switch_windows",
        label: "Switch Windows",
        icon: Icon::SwitchWindows,
        tip: "Show another open view",
        run: Widget(super::ribbon::switch_windows_widget),
        ..E
    },
    RegistryEntry {
        id: "close_inactive",
        label: "Close Inactive",
        long: "Close inactive views",
        icon: Icon::CloseInactive,
        tip: "Close every View tab but the active one",
        run: App(A::CloseInactiveViews),
        ..E
    },
    pending(
        "tile_views",
        "Tile Views",
        Icon::Tile,
        "Ferro shows one view at a time; tiled views need several viewports",
    ),
    head("orbit_styles", "Orbit", Icon::Orbit, "How the mouse orbits and pans"),
    pending(
        "cut_to_clipboard",
        "Cut",
        Icon::Scissors,
        "Cut needs a clipboard that keeps removed elements (it holds ids today)",
    ),
    pending(
        "match_type",
        "Match Type",
        Icon::MatchType,
        "Match Type Properties needs a pick-the-target tool (drawing-tools)",
    ),
    head("joins", "Join", Icon::Join, "Join geometry, unjoin, or switch the join order"),
    pending(
        "trim_extend",
        "Trim/Extend",
        Icon::Trim,
        "M7-7.11.11 Trim needs a pick-the-part tool (drawing-tools)",
    ),
    pending(
        "split_element",
        "Split Element",
        Icon::Split,
        "Split Element needs a pick-the-point tool for walls and lines (drawing-tools)",
    ),
    pending(
        "array",
        "Array",
        Icon::Array,
        "Array needs its own ADR (linear and radial copies with a count)",
    ),
    head("hide_in_view", "Hide in View", Icon::Hide, "Hide the selected elements or their categories in this view"),
    pending(
        "create_similar",
        "Create Similar",
        Icon::CreateSimilar,
        "Create Similar needs each element's tool to start from its type (drawing-tools)",
    ),
];

// ------------------------------------------------------------ placements

/// One column of a Ribbon group, in Revit's control kinds.
///
/// The kinds are set in ADR 0022 amendment 2.
#[derive(Debug, Clone, Copy)]
pub enum Slot {
    /// A large button: 32 pt icon over its label.
    Large(&'static str),
    /// One to three small buttons stacked: 16 pt icon and label.
    Stack(&'static [&'static str]),
    /// A large dropdown headed by a [`Run::Menu`] entry listing entries.
    Menu(&'static str, &'static [&'static str]),
    /// A large split button headed by a [`Run::Menu`] entry (label and
    /// icon): the top runs the first entry, the arrow lists them all.
    Split(&'static str, &'static [&'static str]),
    /// One to three rows of small controls of any kind.
    Rows(&'static [Small]),
    /// One to three rows of icon-only small buttons, up to six a row.
    Icons(&'static [&'static [&'static str]]),
    /// A thin vertical line between columns of a group.
    Separator,
}

/// One row of a [`Slot::Rows`] column.
#[derive(Debug, Clone, Copy)]
pub enum Small {
    /// A small button: icon and label.
    Button(&'static str),
    /// A small split button headed by a [`Run::Menu`] entry: the main part
    /// runs the first entry, the arrow lists them all.
    Split(&'static str, &'static [&'static str]),
    /// A small dropdown headed by a [`Run::Menu`] entry.
    Menu(&'static str, &'static [&'static str]),
    /// A combo box captioned by a [`Run::Menu`] entry: shows the entry
    /// that is on and runs the one picked.
    Combo(&'static str, &'static [&'static str]),
    /// A check box of an entry with an on state (a toggle).
    Check(&'static str),
}

impl Small {
    /// Every entry id the row shows.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn ids(&self) -> Vec<&'static str> {
        match *self {
            Small::Button(id) | Small::Check(id) => vec![id],
            Small::Split(head, ids) | Small::Menu(head, ids) | Small::Combo(head, ids) => {
                std::iter::once(head).chain(ids.iter().copied()).collect()
            }
        }
    }
}

impl Slot {
    /// Every entry id the slot shows.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn ids(&self) -> Vec<&'static str> {
        match *self {
            Slot::Large(id) => vec![id],
            Slot::Stack(ids) => ids.to_vec(),
            Slot::Menu(head, ids) | Slot::Split(head, ids) => {
                std::iter::once(head).chain(ids.iter().copied()).collect()
            }
            Slot::Rows(rows) => rows.iter().flat_map(|r| r.ids()).collect(),
            Slot::Icons(rows) => rows.iter().flat_map(|r| r.iter().copied()).collect(),
            Slot::Separator => Vec::new(),
        }
    }

    /// The entry whose icon stands for the slot (a collapsed group's icon).
    pub fn first(&self) -> Option<&'static str> {
        match *self {
            Slot::Large(id) | Slot::Menu(id, _) | Slot::Split(id, _) => Some(id),
            Slot::Stack(ids) => ids.first().copied(),
            Slot::Rows(rows) => rows.first().and_then(|r| r.ids().first().copied()),
            Slot::Icons(rows) => rows.first().and_then(|r| r.first().copied()),
            Slot::Separator => None,
        }
    }
}

/// A Ribbon group (Revit *panel*): caption, columns and title bar.
///
/// It is shown when `when` holds; `launcher` is the entry the ↘ arrow of
/// its title bar runs (Revit dialog launcher).
#[derive(Clone, Copy)]
pub struct RibbonGroup {
    pub caption: &'static str,
    pub slots: &'static [Slot],
    pub when: fn(&FerroApp) -> bool,
    pub launcher: Option<&'static str>,
}

impl RibbonGroup {
    /// The same group, shown only when `f` holds.
    const fn when(self, f: fn(&FerroApp) -> bool) -> Self {
        RibbonGroup { when: f, ..self }
    }

    /// The same group with a dialog launcher that runs entry `id`.
    const fn launcher(self, id: &'static str) -> Self {
        RibbonGroup {
            launcher: Some(id),
            ..self
        }
    }
}

fn always(_: &FerroApp) -> bool {
    true
}

/// Select by type in editing (ADR 0030 amendment 3 §10), shown while
/// editing an element.
const SELECT_BY_TYPE: RibbonGroup = group(
    "Select by type",
    &[Stack(&["select_faces", "select_edges", "select_corners"])],
);

fn sub_editing(app: &FerroApp) -> bool {
    app.sub_editing().is_some()
}

fn wall_selected(app: &FerroApp) -> bool {
    app.selected_wall().is_some()
}

fn mep_selected(app: &FerroApp) -> bool {
    !selected_mep_curves(app).is_empty()
}

fn mep_or_fitting_selected(app: &FerroApp) -> bool {
    mep_selected(app) || selected_fitting(app).is_some()
}

fn curves_selected(app: &FerroApp) -> bool {
    let doc = app.doc();
    app.interaction.selection().iter().any(|id| {
        doc.get(*id)
            .is_some_and(|e| matches!(e.body, ferro_core::ElementBody::ModelCurve(_)))
    })
}

const fn group(caption: &'static str, slots: &'static [Slot]) -> RibbonGroup {
    RibbonGroup {
        caption,
        slots,
        when: always,
        launcher: None,
    }
}

/// The groups of one Ribbon tab.
#[derive(Clone, Copy)]
pub struct TabLayout {
    pub tab: RibbonTab,
    pub groups: &'static [RibbonGroup],
}

use Slot::{Icons, Large, Rows, Separator, Split, Stack};

/// The group at the start of every tab: Modify ends the running command.
pub const SELECT_GROUP: RibbonGroup = group("Select", &[Large("modify")]);

/// Something is in progress that Finish (FE, Enter) would finish.
pub fn finishing(app: &FerroApp) -> bool {
    app.command_active() || app.interaction.editing().is_some()
}

/// Revit's *Mode* group after Select while a command or edit mode runs: Finish.
pub const MODE_GROUP: RibbonGroup = group("Mode", &[Large("finish")]).when(finishing);

// Groups shared by several tabs, in Revit's order of the Modify tab.

const PROPERTIES: RibbonGroup = group("Properties", &[Large("edit_in_place")]);

const CLIPBOARD: RibbonGroup = group(
    "Clipboard",
    &[
        Large("paste"),
        Stack(&["cut_to_clipboard", "copy_to_clipboard", "match_type"]),
    ],
);

const GEOMETRY: RibbonGroup = group(
    "Geometry",
    &[
        Rows(&[
            Small::Button("cut_geometry"),
            Small::Split(
                "joins",
                &["join_geometry", "unjoin_geometry", "switch_join_order"],
            ),
        ]),
        Stack(&["paint", "renovate_demolish"]),
        Separator,
        Stack(&["subtract", "unite", "intersect"]),
        Stack(&["trim", "split_forms", "outer_shell"]),
        Stack(&["intersect_faces", "chamfer_edges", "fillet_edges"]),
        Stack(&["follow_me", "clean_up", "make_faces"]),
    ],
);

const MODIFY: RibbonGroup = group(
    "Modify",
    &[
        Large("align"),
        Stack(&["move", "copy", "rotate"]),
        Icons(&[
            &["offset", "mirror", "trim_extend"],
            &["split_element", "array", "scale"],
            &["pin", "unpin", "delete"],
        ]),
    ],
);

const VIEW: RibbonGroup = group(
    "View",
    &[
        Split("hide_in_view", &["hide", "hide_category"]),
        Stack(&["unhide_all", "reveal_hidden"]),
    ],
);

const MEASURE: RibbonGroup = group("Measure", &[Stack(&["tape", "dimension"])]);

const CREATE: RibbonGroup = group("Create", &[Stack(&["create_similar", "model_group"])]);

/// The curve edit tools (ADR 0014 §8.4): Modify tab, and the contextual
/// tab when model lines are selected.
const CURVES: RibbonGroup = group(
    "Curves",
    &[
        Stack(&["curve_trim", "curve_extend", "curve_split"]),
        Stack(&["curve_fillet", "curve_chamfer", "curve_blend"]),
        Rows(&[
            Small::Button("curve_offset"),
            Small::Button("curve_merge"),
            Small::Menu("curve_more", &["curve_rebuild", "curve_divide"]),
        ]),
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
    &[Large("level"), Large("grid"), Large("create_level")],
);

const WORK_PLANE: RibbonGroup = group(
    "Work Plane",
    &[
        Large("work_plane_set"),
        Stack(&["work_plane_show", "reference_plane", "work_plane_clear"]),
    ],
);

/// Every Ribbon tab and its groups, the contextual tab last.
///
/// Panel by panel in Revit's order, with Ferro's names and icons.
pub const RIBBON: &[TabLayout] = &[
    TabLayout {
        tab: RibbonTab::Architecture,
        groups: &[
            group(
                "Build",
                &[
                    Split("walls", &["wall", "wall_structural", "wall_by_face"]),
                    Large("door"),
                    Large("window"),
                    Slot::Menu(
                        "components",
                        &[
                            "family_place",
                            "family_library",
                            "place_basic_door",
                            "place_basic_window",
                            "load_family",
                        ],
                    ),
                    Split("columns", &["column", "structural_column"]),
                    Split(
                        "roof",
                        &["roof_by_footprint", "roof_extrusion", "roof_by_face"],
                    ),
                    Large("ceiling"),
                    Split("floors", &["floor", "floor_structural", "floor_slab_edge"]),
                    Stack(&["curtain_system", "curtain_grid", "mullion"]),
                ],
            ),
            group(
                "Circulation",
                &[
                    Split("railings", &["railing", "railing_on_host"]),
                    Large("ramp"),
                    Large("stair"),
                ],
            ),
            group(
                "Model",
                &[Stack(&["model_text", "model_curve", "model_group"])],
            ),
            group(
                "Room & Area",
                &[
                    Large("room"),
                    Stack(&["room_separation", "area", "area_boundary"]),
                ],
            ),
            group(
                "Opening",
                &[
                    Large("opening_by_face"),
                    Large("opening_shaft"),
                    Stack(&["opening_wall", "opening_vertical", "opening_dormer"]),
                ],
            ),
            DATUM,
            WORK_PLANE,
        ],
    },
    TabLayout {
        tab: RibbonTab::Structure,
        groups: &[
            group(
                "Structure",
                &[
                    Large("beam"),
                    Split("walls", &["wall", "wall_structural", "wall_by_face"]),
                    Split("columns", &["structural_column", "column"]),
                    Split("floors", &["floor", "floor_structural", "floor_slab_edge"]),
                    Stack(&["truss", "brace"]),
                ],
            ),
            group(
                "Foundation",
                &[
                    Large("foundation"),
                    Stack(&["foundation_isolated", "foundation_wall", "foundation_slab"]),
                ],
            ),
            group(
                "Reinforcement",
                &[
                    Large("rebar"),
                    Stack(&["area_reinforcement", "path_reinforcement"]),
                ],
            ),
            DATUM,
            WORK_PLANE,
        ],
    },
    TabLayout {
        tab: RibbonTab::Systems,
        groups: &[
            group(
                "HVAC",
                &[
                    Large("duct"),
                    Stack(&["duct_fitting", "flex_duct", "air_terminal"]),
                ],
            ),
            group(
                "Plumbing & Piping",
                &[
                    Large("pipe"),
                    Stack(&["pipe_fitting", "flex_pipe", "plumbing_fixture"]),
                ],
            ),
            group(
                "Electrical",
                &[
                    Large("cable_tray"),
                    Large("conduit"),
                    Stack(&["electrical_equipment", "lighting_fixture"]),
                ],
            ),
            group(
                "Fittings",
                &[
                    Stack(&["mep_caps", "regenerate_mep_fittings"]),
                    Stack(&["upgrade_fitting", "downgrade_fitting"]),
                ],
            ),
            group(
                "Systems",
                &[Large("create_mep_system"), Large("system_browser")],
            ),
            WORK_PLANE,
        ],
    },
    TabLayout {
        tab: RibbonTab::Insert,
        groups: &[
            group("Link", &[Large("link_revit"), Large("link_ifc")]),
            group("Import", &[Large("import_cad")]),
            group(
                "Load from Library",
                &[Large("family_library"), Large("load_family")],
            ),
        ],
    },
    TabLayout {
        tab: RibbonTab::Annotate,
        groups: &[
            group(
                "Dimension",
                &[Split(
                    "dimensions",
                    &[
                        "dimension",
                        "dimension_angular",
                        "dimension_radial",
                        "spot_elevation",
                    ],
                )],
            ),
            group("Text", &[Large("text_note")]),
            group("Tag", &[Split("tags", &["annotation_tag", "tag_all"])]),
        ],
    },
    TabLayout {
        tab: RibbonTab::Massing,
        groups: &[
            group(
                "Curves",
                &[
                    Large("model_curve"),
                    Stack(&["curve_trim", "curve_split", "curve_extend"]),
                    Stack(&["curve_fillet", "curve_offset", "model_line"]),
                ],
            ),
            group(
                "Model by Face",
                &[Stack(&["roof_by_face", "curtain_system", "wall_by_face"])],
            ),
            group("Model Site", &[Stack(&["toposolid", "site_component"])]),
        ],
    },
    TabLayout {
        tab: RibbonTab::Collaborate,
        groups: &[
            group(
                "Manage Collaboration",
                &[
                    Large("worksets"),
                    Stack(&["save_as_central", "create_local", "compact_central"]),
                ],
            ),
            group(
                "Synchronize",
                &[
                    Split("synchronize", &["synchronize_modify", "synchronize_now"]),
                    Large("reload_latest"),
                    Large("relinquish_all_mine"),
                    Large("editing_requests"),
                ],
            ),
        ],
    },
    TabLayout {
        tab: RibbonTab::View,
        groups: &[
            group(
                "Graphics",
                &[
                    Large("visibility_graphics"),
                    Stack(&["style_shaded", "style_xray", "style_wireframe"]),
                    Rows(&[
                        Small::Button("style_hidden_line"),
                        Small::Button("thin_lines"),
                        Small::Check("show_voids"),
                    ]),
                    Rows(&[Small::Check("parallel")]),
                ],
            ),
            group(
                "Create",
                &[
                    Split("views_3d", &["new_3d_view", "camera"]),
                    Large("section"),
                    Large("callout"),
                    Large("section_box"),
                    Stack(&["plan_section", "flip_section", "clear_section"]),
                ],
            ),
            group(
                "Navigate",
                &[
                    Large("zoom_extents"),
                    Stack(&["zoom_window", "previous_view"]),
                    Stack(&["position_camera", "walk", "look_around"]),
                    Icons(&[
                        &["view_iso", "view_top", "view_front"],
                        &["view_right", "view_back", "view_left"],
                    ]),
                    Rows(&[Small::Combo(
                        "orbit_styles",
                        &["orbit_sketchup", "orbit_revit"],
                    )]),
                    Slot::Menu(
                        "view_cube",
                        &[
                            "cube_go_home",
                            "cube_save_view",
                            "cube_lock_to_selection",
                            "projection_perspective",
                            "projection_orthographic",
                            "cube_set_home",
                            "cube_set_front",
                            "cube_reset_front",
                            "cube_show_compass",
                            "cube_orient_to_plane",
                            "cube_roll_clockwise",
                            "cube_roll_counterclockwise",
                            "cube_options",
                        ],
                    ),
                ],
            ),
            group(
                "Windows",
                &[
                    Large("switch_windows"),
                    Stack(&["close_inactive", "tile_views", "reset_layout"]),
                    Large("panels"),
                ],
            ),
        ],
    },
    TabLayout {
        tab: RibbonTab::Manage,
        groups: &[
            group(
                "Settings",
                &[
                    Large("materials"),
                    Large("project_settings"),
                    Stack(&["project_parameters"]),
                    Rows(&[
                        Small::Combo(
                            "shortcuts",
                            &["scheme_ferro", "scheme_sketchup", "scheme_revit"],
                        ),
                        Small::Button("palette"),
                    ]),
                ],
            )
            .launcher("project_settings"),
            group(
                "Phasing",
                &[
                    Large("phases"),
                    Stack(&["renovate_existing", "renovate_demolish", "renovate_new"]),
                ],
            ),
            group("Design Options", &[Large("design_options")]),
        ],
    },
    TabLayout {
        tab: RibbonTab::AddIns,
        groups: &[
            group(
                "Plugins",
                &[
                    Large("plugins_menu"),
                    Stack(&["manage_plugins", "reload_plugins", "new_plugin"]),
                ],
            ),
            group("Marketplace", &[Large("marketplace")]),
            group("Commands", &[Large("plugin_commands")]),
        ],
    },
    TabLayout {
        tab: RibbonTab::Modify,
        groups: &[
            PROPERTIES,
            CLIPBOARD,
            GEOMETRY,
            MODIFY,
            VIEW,
            MEASURE,
            CREATE,
            CURVES,
            group("Selection", &[Stack(&["select_all", "palette"])]),
            SELECT_BY_TYPE.when(sub_editing),
        ],
    },
    TabLayout {
        tab: RibbonTab::Contextual,
        groups: &[
            PROPERTIES,
            CLIPBOARD,
            GEOMETRY,
            MODIFY,
            VIEW,
            MEASURE,
            CREATE,
            group("Wall", &[Stack(&["wall_joins"])]).when(wall_selected),
            group(
                "Fittings",
                &[
                    Stack(&["mep_caps", "regenerate_mep_fittings"]),
                    Stack(&["upgrade_fitting", "downgrade_fitting"]),
                ],
            )
            .when(mep_or_fitting_selected),
            CURVES.when(curves_selected),
            RENOVATION,
            group("Selection", &[Stack(&["clear_selection"])]),
            SELECT_BY_TYPE.when(sub_editing),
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
    "parallel",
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

/// One place of the Tool Strip.
#[derive(Debug, Clone, Copy)]
pub enum StripItem {
    /// One tool button.
    Tool(&'static str),
    /// A flyout headed by a [`Run::Menu`] entry: the button runs the member
    /// last used, its corner arrow lists the members.
    Flyout(&'static str, &'static [&'static str]),
    /// A separator line.
    Gap,
}

impl StripItem {
    /// The entry ids of this place: the head first, then the members.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn ids(&self) -> Vec<&'static str> {
        match *self {
            StripItem::Tool(id) => vec![id],
            StripItem::Flyout(head, ids) => {
                std::iter::once(head).chain(ids.iter().copied()).collect()
            }
            StripItem::Gap => Vec::new(),
        }
    }
}

/// The Tool Strip: SketchUp's shape tools, which edit shape after creation
/// (ADR 0030 §7): drawing, push / pull, modify, construction, edit.
pub const TOOL_STRIP: &[StripItem] = &[
    StripItem::Tool("line"),
    StripItem::Tool("freehand"),
    StripItem::Tool("arc"),
    StripItem::Flyout("shapes", &["rectangle", "circle", "polygon"]),
    StripItem::Gap,
    StripItem::Flyout("push_pull_tools", &["push_pull", "thicken_faces"]),
    StripItem::Tool("follow_me"),
    StripItem::Tool("offset"),
    StripItem::Gap,
    StripItem::Tool("move"),
    StripItem::Tool("rotate"),
    StripItem::Tool("scale"),
    StripItem::Flyout("flip_along", &["flip_red", "flip_green", "flip_blue"]),
    StripItem::Gap,
    StripItem::Flyout(
        "construction",
        &[
            "tape",
            "dimension",
            "protractor",
            "text_note",
            "axes",
            "reset_axes",
        ],
    ),
    StripItem::Tool("section"),
    StripItem::Gap,
    StripItem::Tool("eraser"),
    StripItem::Tool("paint"),
    StripItem::Flyout(
        "solid_tools",
        &[
            "subtract",
            "unite",
            "intersect",
            "trim",
            "split_forms",
            "outer_shell",
            "intersect_faces",
        ],
    ),
];

/// Tool Strip tools that create BIM annotation elements, so they are also
/// in the Ribbon's Annotate tab (ADR 0030 §7: the Ribbon creates elements).
#[cfg_attr(not(test), allow(dead_code))]
pub const STRIP_ANNOTATION: &[&str] = &["dimension", "text_note"];

/// The Ribbon tabs whose panels create elements (ADR 0030 §7).
#[cfg_attr(not(test), allow(dead_code))]
pub const CREATE_TABS: &[RibbonTab] = &[
    RibbonTab::Architecture,
    RibbonTab::Structure,
    RibbonTab::Systems,
    RibbonTab::Insert,
    RibbonTab::Annotate,
    RibbonTab::Massing,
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
    MenuItem::Entry("account"),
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
    /// Run by a modifier or step of this tool (Eraser + Ctrl softens).
    Tool(&'static str),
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
const PHASES: Elsewhere = Elsewhere::Panel("Phases window");

#[cfg_attr(not(test), allow(dead_code))]
const MEP_TOOLS_GAP: Elsewhere =
    Elsewhere::Gap("M7-14.14 MEP drawing tools: Connect Into, method 4 (ADR 0019 §12)");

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
    ("set_phase", PHASES),
    ("delete_phase", PHASES),
    ("set_opening", PROPS),
    ("set_column", PROPS),
    ("set_beam", PROPS),
    ("set_grid", PROPS),
    ("set_reference_plane", PROPS),
    ("set_roof", PROPS),
    ("set_ceiling", PROPS),
    ("set_stair", PROPS),
    ("set_railing", PROPS),
    ("set_room", PROPS),
    ("set_text_note", PROPS),
    ("set_dimension", PROPS),
    ("set_annotation_tag", PROPS),
    ("set_model_curve", PROPS),
    ("set_family_instance", PROPS),
    ("create_column_type", TYPE),
    ("set_column_type", TYPE),
    ("create_beam_type", TYPE),
    ("set_beam_type", TYPE),
    ("create_roof_type", TYPE),
    ("set_roof_type", TYPE),
    ("create_ceiling_type", TYPE),
    ("set_ceiling_type", TYPE),
    ("create_stair_type", TYPE),
    ("create_railing_type", TYPE),
    ("set_stair_type", TYPE),
    ("set_railing_type", TYPE),
    ("create_text_note_type", TYPE),
    ("set_text_note_type", TYPE),
    ("create_dimension_type", TYPE),
    ("set_dimension_type", TYPE),
    ("create_annotation_tag_type", TYPE),
    ("set_annotation_tag_type", TYPE),
    ("create_family_type", TYPE),
    ("set_family_type", TYPE),
    ("create_foundation_type", TYPE),
    ("set_foundation_type", TYPE),
    ("set_foundation", PROPS),
    ("list_worksets", Elsewhere::Query),
    (
        "soften_edges",
        Elsewhere::Tool("Eraser + Ctrl (M7-24.12.5)"),
    ),
    ("hide_edges", Elsewhere::Tool("Eraser + Shift (M7-24.12.5)")),
    ("set_workset", BROWSER),
    ("delete_workset", BROWSER),
    ("set_pipe", PROPS),
    ("set_duct", PROPS),
    ("set_cable_tray", PROPS),
    ("set_conduit", PROPS),
    ("set_flex_pipe", PROPS),
    ("set_flex_duct", PROPS),
    ("create_pipe_type", TYPE),
    ("set_pipe_type", TYPE),
    ("create_duct_type", TYPE),
    ("set_duct_type", TYPE),
    ("create_cable_tray_type", TYPE),
    ("set_cable_tray_type", TYPE),
    ("create_conduit_type", TYPE),
    ("set_conduit_type", TYPE),
    ("create_flex_pipe_type", TYPE),
    ("set_flex_pipe_type", TYPE),
    ("create_flex_duct_type", TYPE),
    ("set_flex_duct_type", TYPE),
    ("create_mep_system_type", TYPE),
    ("set_mep_system_type", TYPE),
    ("connect_mep", MEP_TOOLS_GAP),
    ("set_mep_system", PROPS),
    ("get_element_ownership", Elsewhere::Query),
    ("list_editing_requests", Elsewhere::Query),
    ("get_element_history", Elsewhere::Query),
    ("get_blame", Elsewhere::Query),
];

#[cfg(test)]
mod tests;
