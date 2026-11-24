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
use crate::app::{Autonomy, FerroApp};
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
    ChatSettings,
    ConnectAgent,
    AutonomyPropose,
    AutonomyApply,
    AcceptProposal,
    RejectProposal,
    ManagePlugins,
    ReloadPlugins,
    NewPlugin,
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
            C::ChatSettings => 37,
            C::ConnectAgent => 38,
            C::AutonomyPropose => 39,
            C::AutonomyApply => 40,
            C::AcceptProposal => 41,
            C::RejectProposal => 42,
            C::ManagePlugins => 43,
            C::ReloadPlugins => 44,
            C::NewPlugin => 45,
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
            C::ChatSettings,
            C::ConnectAgent,
            C::AutonomyPropose,
            C::AutonomyApply,
            C::AcceptProposal,
            C::RejectProposal,
            C::ManagePlugins,
            C::ReloadPlugins,
            C::NewPlugin,
        ];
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
            C::Undo => ok_if(app.session.can_undo(), "Nothing to undo"),
            C::Redo => ok_if(app.session.can_redo(), "Nothing to redo"),
            C::FlipSection => ok_if(app.section.is_some(), "No section plane"),
            C::ClearSection => ok_if(
                app.section_state().is_some(),
                "No section plane or box in this 3D view",
            ),
            C::AcceptProposal | C::RejectProposal => {
                ok_if(app.proposal.is_some(), "No open proposal")
            }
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
            C::AutonomyPropose => app.autonomy == Autonomy::Propose,
            C::AutonomyApply => app.autonomy == Autonomy::Apply,
            _ => false,
        }
    }

    /// A tooltip that depends on the app state, else `None`.
    fn tip_now(self, app: &FerroApp) -> Option<String> {
        use AppCommand as C;
        match self {
            C::Undo => app.session.undo_name().map(|n| format!("Undo {n}")),
            C::Redo => app.session.redo_name().map(|n| format!("Redo {n}")),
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

    /// Enabled state and selected state now.
    pub fn state(&self, app: &FerroApp) -> EntryState {
        let (enabled, on) = match self.run {
            Run::Target(t) => target_state(app, t),
            Run::App(c) => (c.available(app), c.is_on(app)),
            Run::Pending(why) => (Err(why), false),
            Run::Create(_) | Run::Menu | Run::Widget(_) => (Ok(()), false),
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
            (true, false) => self.shortcut.to_string(),
            (false, false) => format!("{key}, {}", self.shortcut),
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
        _ => Ok(()),
    };
    (enabled, false)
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
            C::AiConsole => {
                super::dock::open_panel(self, super::dock::DockPanel::AiConsole);
                self.console.focus_input = true;
            }
            C::ChatSettings => self.chat.show_settings = true,
            C::ConnectAgent => self.show_agents = true,
            C::AutonomyPropose => self.autonomy = Autonomy::Propose,
            C::AutonomyApply => self.autonomy = Autonomy::Apply,
            C::AcceptProposal => self.accept_proposal(),
            C::RejectProposal => self.reject_proposal(),
            C::ManagePlugins => self.plugins.show_window = true,
            C::ReloadPlugins => {
                self.reload_plugins();
                self.say("Plugins reloaded", false);
            }
            C::NewPlugin => self.plugins.new_name = Some(String::new()),
        }
    }
}

// ------------------------------------------------------------ entries

use AppCommand as A;
use Run::{App, Create, Menu, Pending, Widget};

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
        tip: "Roof by footprint or by extrusion",
        run: Menu,
        ..E
    },
    RegistryEntry {
        id: "roof_hip",
        label: "Roof by Footprint",
        icon: Icon::Roof,
        tip: "Hip roof over the walls of the active level (30°)",
        run: Create("roof_hip"),
        mcp: &["create_roof"],
        ..E
    },
    RegistryEntry {
        id: "roof_extrusion",
        label: "Roof by Extrusion",
        icon: Icon::RoofExtrusion,
        tip: "Gable roof extruded from a profile",
        run: Create("roof_extrusion"),
        mcp: &["create_roof"],
        ..E
    },
    RegistryEntry {
        id: "ceiling",
        label: "Ceiling",
        icon: Icon::Ceiling,
        tip: "Ceiling at 2700 over the active level",
        run: Create("ceiling"),
        mcp: &["create_ceiling"],
        ..E
    },
    RegistryEntry {
        id: "column",
        label: "Column",
        icon: Icon::Column,
        tip: "Architectural column on the active level",
        run: Create("column"),
        mcp: &["create_column"],
        ..E
    },
    RegistryEntry {
        id: "stair",
        label: "Stair",
        icon: Icon::Stair,
        tip: "Straight stair to the next level",
        run: Create("stair"),
        mcp: &["create_stair"],
        ..E
    },
    RegistryEntry {
        id: "railing",
        label: "Railing",
        icon: Icon::Railing,
        tip: "Railing on the last stair, else a 3 m run",
        run: Create("railing"),
        mcp: &["create_railing"],
        ..E
    },
    RegistryEntry {
        id: "room",
        label: "Room",
        icon: Icon::Room,
        tip: "Room in the space bounded by walls and separation lines",
        run: Create("room"),
        mcp: &["create_room"],
        ..E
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
        label: "Level",
        icon: Icon::Level,
        tip: "Create a level",
        run: Widget(super::ribbon::level_widget),
        mcp: &["create_level"],
        ..E
    },
    RegistryEntry {
        id: "grid",
        label: "Grid",
        icon: Icon::Grid,
        tip: "A grid line on the active level",
        run: Create("grid"),
        mcp: &["create_grid"],
        ..E
    },
    RegistryEntry {
        id: "reference_plane",
        label: "Ref Plane",
        long: "Reference plane",
        icon: Icon::ReferencePlane,
        tip: "A reference plane on the active level",
        run: Create("reference_plane"),
        mcp: &["create_reference_plane"],
        ..E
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
        id: "beam",
        label: "Beam",
        icon: Icon::Beam,
        tip: "Beam on the active level",
        run: Create("beam"),
        mcp: &["create_beam"],
        ..E
    },
    RegistryEntry {
        id: "foundation",
        label: "Foundation",
        icon: Icon::Foundation,
        run: Pending("Isolated and wall foundations arrive with ADR 0015 wave B (no create command yet)"),
        ..E
    },
    // Annotate
    RegistryEntry {
        id: "dimension",
        label: "Dimension",
        icon: Icon::Dimension,
        tip: "Aligned dimension",
        run: Create("dimension"),
        mcp: &["create_dimension"],
        ..E
    },
    RegistryEntry {
        id: "text_note",
        label: "Text",
        long: "Text note",
        icon: Icon::TextNote,
        tip: "Text note",
        run: Create("text_note"),
        mcp: &["create_text_note"],
        ..E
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
        run: Pending("Duct tool arrives with MEP (ADR 0019)"),
        ..E
    },
    RegistryEntry {
        id: "pipe",
        label: "Pipe",
        icon: Icon::Pipe,
        run: Pending("Pipe tool arrives with MEP (ADR 0019)"),
        ..E
    },
    RegistryEntry {
        id: "cable_tray",
        label: "Cable Tray",
        icon: Icon::CableTray,
        run: Pending("Cable Tray tool arrives with MEP (ADR 0019)"),
        ..E
    },
    RegistryEntry {
        id: "conduit",
        label: "Conduit",
        icon: Icon::Conduit,
        run: Pending("Conduit tool arrives with MEP (ADR 0019)"),
        ..E
    },
    // Collaborate (ADR 0020)
    RegistryEntry {
        id: "worksets",
        label: "Worksets",
        icon: Icon::Worksets,
        run: Pending("Worksets arrive with worksharing phase 1 (ADR 0020)"),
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
        label: "AI Console",
        icon: Icon::Ai,
        tip: "Chat with an AI model in the AI Console panel",
        run: App(A::AiConsole),
        ..E
    },
    RegistryEntry {
        id: "chat_settings",
        label: "Chat settings",
        icon: Icon::Settings,
        tip: "Provider, model, endpoint and key",
        run: App(A::ChatSettings),
        ..E
    },
    RegistryEntry {
        id: "connect_agent",
        label: "Connect agent",
        long: "Connect an AI agent",
        icon: Icon::Agent,
        tip: "Connect an AI agent (MCP) to this model through Ferro Link",
        run: App(A::ConnectAgent),
        ..E
    },
    RegistryEntry {
        id: "autonomy_propose",
        label: "Propose",
        long: "Agent changes: Propose",
        icon: Icon::Accept,
        tip: "Agent changes wait for your review (Accept / Reject)",
        run: App(A::AutonomyPropose),
        ..E
    },
    RegistryEntry {
        id: "autonomy_apply",
        label: "Apply directly",
        long: "Agent changes: Apply directly",
        icon: Icon::Agent,
        tip: "Agent changes apply at once (each is one undo step)",
        run: App(A::AutonomyApply),
        ..E
    },
    RegistryEntry {
        id: "accept_proposal",
        label: "Accept",
        long: "Accept proposal",
        icon: Icon::Accept,
        tip: "Accept the agent's proposal",
        run: App(A::AcceptProposal),
        ..E
    },
    RegistryEntry {
        id: "reject_proposal",
        label: "Reject",
        long: "Reject proposal",
        icon: Icon::Reject,
        tip: "Reject the agent's proposal",
        run: App(A::RejectProposal),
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
    &[Large("create_level"), Stack(&["grid", "reference_plane"])],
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
                    Slot::Menu("roof", &["roof_hip", "roof_extrusion"]),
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
                    Large("foundation"),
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
            group("Visibility", &[Stack(&["hide", "unhide_all"])]),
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
        tab: RibbonTab::Ai,
        groups: &[
            group("Console", &[Large("ai_console"), Large("chat_settings")]),
            group("Agents", &[Large("connect_agent")]),
            group(
                "Agent changes",
                &[Stack(&["autonomy_propose", "autonomy_apply"])],
            ),
            group(
                "Proposal",
                &[Large("accept_proposal"), Large("reject_proposal")],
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
                    Stack(&["hide", "unhide_all"]),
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

/// The Quick Access Toolbar; `None` is a divider. Undo stays live while a
/// command runs.
pub const QUICK_ACCESS: &[Option<&str>] = &[
    Some("open"),
    Some("save"),
    None,
    Some("undo"),
    Some("redo"),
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
];

#[cfg(test)]
mod tests;
