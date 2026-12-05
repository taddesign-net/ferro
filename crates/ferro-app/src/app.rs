//! The Ferro window's state ([`FerroApp`]) and its non-UI behaviour: running
//! commands, undo, files, shortcuts, the value box, agents and the chat
//! backend. The UI (Ribbon, Tool Strip, Dock panels, viewport, windows)
//! lives in [`crate::ui`] (ADR 0010).

use crate::ai::{self, AiSettings, ChatEvent};
use crate::app_settings::AppSettings;
use crate::camera::{CameraTools, OrbitCamera};
use crate::keymap::{KeyResolver, KeyScheme, Keymap, KeymapFile, Target};
use crate::link::{self, LinkServer};
use crate::material_editor::MaterialDraft;
use crate::render::Renderer;
use crate::scene::{self, SceneCache};
use crate::tools::{SectionPlane, SubPick, ToolCtx, ToolEvent, ToolKind, ToolOptions};
use crate::ui::type_edit::EditState;
use eframe::egui::{self, Key, Pos2, Rect};
use ferro_core::model::keys;
use ferro_core::ops::commands::*;
use ferro_core::ops::Actor;
use ferro_core::ops::{ExecContext, Failure};
use ferro_core::{AnyCommand, Document, ElementId, ParamValue, Point3, Session};
use ferro_interaction::interaction::{
    Change, InputKey, Modifiers, SelectFrom, SelectionOp, ANSWER_CANCEL, ANSWER_CONTINUE,
};
use ferro_interaction::{Input, Interaction, Output};
use ferro_io::FroStore;
use ferro_snap::SnapResult;
use ferro_tools::link::{AgentInfo, LinkRequest, LinkResponse};
use ferro_tools::worksharing::{self, ProposalOwnership, Worksharing};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::Instant;

pub(crate) mod account;
pub(crate) mod design_options;
pub(crate) mod history;
pub(crate) mod joins;
pub(crate) mod marketplace;
pub(crate) mod phases;
pub(crate) mod pins;
pub(crate) mod plugins;
pub(crate) mod python;
pub(crate) mod view_control;
pub(crate) mod views;

/// How much an AI agent may do on its own (D-26 autonomy slider).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Autonomy {
    /// Agent changes collect into one proposal the user accepts or rejects.
    Propose,
    /// Agent changes apply immediately (each is still one undo step).
    Apply,
}

/// Changes an agent made that wait for the user's decision.
pub(crate) struct Proposal {
    pub(crate) agent: String,
    pub(crate) steps: usize,
    /// Where its changes land (`None` = the shared model), shown on the bar.
    pub(crate) targets: Vec<Option<ElementId>>,
}

/// How a tool call shown in the AI Console went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolStatus {
    Running,
    Ok,
    Failed,
}

/// One line of the AI Console conversation.
#[derive(Debug, Clone)]
pub(crate) enum ChatLine {
    /// What the user sent: the text shown, its attachments, what the model
    /// read, and the conversation length before it (for Retry).
    User {
        text: String,
        attachments: Vec<crate::ui::ai::attach::Attachment>,
        turn: ai::UserTurn,
        mark: usize,
    },
    Assistant(String),
    /// A tool call: name, outcome, arguments and answer (shown collapsed).
    Tool {
        name: String,
        status: ToolStatus,
        args: Value,
        result: Value,
    },
    Error(String),
    /// Console output that is not from the model (slash commands, notes).
    Note(String),
}

/// A [`ChatLine`] and when it was added (ms since the Unix epoch).
#[derive(Debug, Clone)]
pub(crate) struct ChatEntry {
    pub(crate) at_ms: u64,
    pub(crate) line: ChatLine,
}

pub(crate) struct Chat {
    pub(crate) input: String,
    pub(crate) lines: Vec<ChatEntry>,
    pub(crate) history: Arc<Mutex<Vec<Value>>>,
    pub(crate) busy: bool,
    pub(crate) rx: Option<Receiver<ChatEvent>>,
    pub(crate) settings: AiSettings,
    pub(crate) show_settings: bool,
    pub(crate) settings_note: String,
    /// Attachments waiting in the composer.
    pub(crate) attachments: Vec<crate::ui::ai::attach::Attachment>,
    /// The assistant line text is streaming into.
    pub(crate) streaming: Option<usize>,
    /// Set to stop the answer on its way.
    pub(crate) cancel: Arc<std::sync::atomic::AtomicBool>,
    /// Tokens used in this conversation: prompt, answer.
    pub(crate) usage: (u64, u64),
}

impl Chat {
    /// An empty conversation with `settings`.
    pub(crate) fn new(settings: AiSettings) -> Chat {
        Chat {
            input: String::new(),
            lines: Vec::new(),
            history: Arc::new(Mutex::new(Vec::new())),
            busy: false,
            rx: None,
            settings,
            show_settings: false,
            settings_note: String::new(),
            attachments: Vec::new(),
            streaming: None,
            cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            usage: (0, 0),
        }
    }

    /// Add `line`, stamped with the current time.
    pub(crate) fn push(&mut self, line: ChatLine) {
        self.lines.push(ChatEntry {
            at_ms: now_ms(),
            line,
        });
    }

    /// Apply one event from the chat worker.
    pub(crate) fn apply(&mut self, e: ChatEvent) {
        let chat = self;
        match e {
            ChatEvent::Delta(piece) => {
                let open = chat.streaming.and_then(|i| match chat.lines.get_mut(i) {
                    Some(ChatEntry {
                        line: ChatLine::Assistant(t),
                        ..
                    }) => Some(t),
                    _ => None,
                });
                match open {
                    Some(t) => t.push_str(&piece),
                    None => {
                        chat.push(ChatLine::Assistant(piece));
                        chat.streaming = Some(chat.lines.len() - 1);
                    }
                }
            }
            ChatEvent::Assistant(t) if t.is_empty() => {
                if let Some(i) = chat.streaming.take() {
                    if matches!(
                        chat.lines.get(i).map(|e| &e.line),
                        Some(ChatLine::Assistant(_))
                    ) {
                        chat.lines.remove(i);
                    }
                }
            }
            ChatEvent::Assistant(t) => {
                match chat.streaming.take().and_then(|i| chat.lines.get_mut(i)) {
                    Some(ChatEntry {
                        line: ChatLine::Assistant(s),
                        ..
                    }) => *s = t,
                    _ => chat.push(ChatLine::Assistant(t)),
                }
            }
            ChatEvent::ToolStart { name, args } => {
                chat.streaming = None;
                chat.push(ChatLine::Tool {
                    name,
                    status: ToolStatus::Running,
                    args,
                    result: Value::Null,
                });
            }
            ChatEvent::Tool {
                name,
                ok,
                args,
                result,
            } => {
                let status = if ok {
                    ToolStatus::Ok
                } else {
                    ToolStatus::Failed
                };
                let running = chat.lines.iter_mut().rev().find_map(|e| match &mut e.line {
                    ChatLine::Tool {
                        name: n,
                        status: s @ ToolStatus::Running,
                        result: r,
                        ..
                    } if *n == name => Some((s, r)),
                    _ => None,
                });
                match running {
                    Some((s, r)) => {
                        *s = status;
                        *r = result;
                    }
                    None => chat.push(ChatLine::Tool {
                        name,
                        status,
                        args,
                        result,
                    }),
                }
            }
            ChatEvent::Usage { input, output } => {
                chat.usage.0 += input;
                chat.usage.1 += output;
            }
            ChatEvent::Error(m) => {
                chat.streaming = None;
                chat.push(ChatLine::Error(m));
            }
            ChatEvent::Done => {
                chat.busy = false;
                chat.rx = None;
                chat.streaming = None;
                for e in &mut chat.lines {
                    if let ChatLine::Tool { status, .. } = &mut e.line {
                        if *status == ToolStatus::Running {
                            *status = ToolStatus::Failed;
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Workspace {
    Sketch,
    Bim,
    Render,
    Presentation,
    Review,
}

impl Workspace {
    pub(crate) const ALL: [Workspace; 5] = [
        Workspace::Sketch,
        Workspace::Bim,
        Workspace::Render,
        Workspace::Presentation,
        Workspace::Review,
    ];
    pub(crate) fn label(self) -> &'static str {
        match self {
            Workspace::Sketch => "Sketch",
            Workspace::Bim => "BIM Modelling",
            Workspace::Render => "Render",
            Workspace::Presentation => "Presentation",
            Workspace::Review => "Review",
        }
    }
    pub(crate) fn roadmap(self) -> Option<&'static str> {
        match self {
            Workspace::Sketch => None,
            Workspace::Bim => Some("Walls, floors, doors and windows are live. Push/Pull a wall's top to change its height, its end to change its length. Roofs, rooms and stairs arrive in milestone 3."),
            Workspace::Render => Some("Materials, sun & sky, PBR, AI render and video timeline arrive in milestone 5."),
            Workspace::Presentation => Some("Boards, diagrams and styles arrive in milestone 4."),
            Workspace::Review => Some("Comments, option comparison and branches arrive in milestone 4."),
        }
    }
}

pub(crate) struct Status {
    pub(crate) text: String,
    pub(crate) error: bool,
    pub(crate) at: Instant,
    /// A link shown after the text that does something about it.
    pub(crate) action: Option<StatusAction>,
}

/// What a status message's link does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StatusAction {
    /// Remove the active 3D view's section (`set_view`).
    ClearSection,
}

impl StatusAction {
    /// The link's label.
    pub(crate) fn label(self) -> &'static str {
        match self {
            StatusAction::ClearSection => "Clear section",
        }
    }
}

pub struct FerroApp {
    pub(crate) session: Session,
    pub(crate) path: Option<PathBuf>,
    pub(crate) store: Option<FroStore>,
    pub(crate) saved: Document,
    /// The open document's local copy of a central (ADR 0020 §4), when workshared.
    pub(crate) worksharing: Option<Worksharing>,
    /// The ownership check of the open agent proposal: its commits are
    /// checked once, at accept (ADR 0020 §3.7).
    pub(crate) proposal_check: Option<Arc<ProposalOwnership>>,
    /// The Collaborate dialogs: Save as Central, Create Local, Synchronize
    /// with Central and Editing Requests.
    pub(crate) collaborate: crate::ui::worksharing_window::CollaborateWindows,
    /// The headless interaction state (ADR 0038): the running tool, the
    /// selection and sub-selection with their history, and editing.
    pub(crate) interaction: Interaction,
    pub(crate) camera: OrbitCamera,
    /// The running camera tool and the views Previous goes back to.
    pub(crate) camera_tools: CameraTools,
    pub(crate) renderer: Option<Renderer>,
    pub(crate) texture: Option<egui::TextureId>,
    pub(crate) scene: SceneCache,
    /// The last tool preview: (view document, command, result). A tool
    /// asks for the same preview every frame while the pointer rests;
    /// regenerating a large model each time costs tens of ms.
    pub(crate) preview_memo: Option<(Document, AnyCommand, design_options::PreviewResult)>,
    /// Open MEP connectors of the snap document, for the MEP tools (ADR 0019 §12).
    pub(crate) connector_scene: Option<(Document, ferro_snap::connector::ConnectorScene)>,
    /// View > Show voids: draw voids that have cut (hidden by default, as
    /// Revit; a void still shows when it or what it cuts is selected).
    pub(crate) show_voids: bool,
    pub(crate) vcb: String,
    pub(crate) status: Option<Status>,
    pub(crate) active_level: Option<ElementId>,
    pub(crate) workspace: Workspace,
    pub(crate) new_level_name: String,
    pub(crate) new_level_elev: f64,
    pub(crate) level_edits: HashMap<ElementId, f64>,
    pub(crate) name_edit: Option<(ElementId, String)>,
    pub(crate) comment_edit: Option<(ElementId, String)>,
    pub(crate) show_about: bool,
    pub(crate) show_agents: bool,
    pub(crate) last_snap: Option<SnapResult>,
    pub(crate) link: LinkServer,
    /// Material the Paint tool applies.
    pub(crate) material: Option<ElementId>,
    pub(crate) new_material_color: [f32; 3],
    pub(crate) new_material_name: String,
    /// Material open in the Materials panel editor.
    pub(crate) material_draft: Option<MaterialDraft>,
    /// The open Project settings window (M5-24.2), if any.
    pub(crate) project_settings: Option<crate::settings_window::ProjectSettingsDraft>,
    /// Phases, Project Parameters, Load Family and Tag All windows.
    pub(crate) manage: crate::ui::manage_windows::ManageWindows,
    /// The Library panel's index, filters and thumbnails.
    pub(crate) library: crate::ui::library_panel::LibraryPanel,
    /// The egui context, for commands that animate or open windows.
    pub(crate) egui_ctx: egui::Context,
    pub(crate) clipboard: Vec<ElementId>,
    /// Last Move-copy, for arrays typed afterwards (`5x`, `/5`).
    pub(crate) last_copy: Option<CopyElements>,
    /// Screen position where a selection window drag started.
    pub(crate) select_drag: Option<Pos2>,
    /// Elements hidden in the active view (copy of the view's list).
    pub(crate) hidden: HashSet<ElementId>,
    /// Tags whose elements are not shown (copy of the active view's).
    pub(crate) hidden_tags: HashSet<String>,
    /// Tag name typed in the Tags panel.
    pub(crate) new_tag: String,
    /// Section plane cutting the view (copy of the active view's cut).
    pub(crate) section: Option<SectionPlane>,
    /// Hidden line style: white faces, black edges.
    pub(crate) hidden_line: bool,
    /// The axis frame of each view this session (the Axes tool; never saved).
    pub(crate) axes: crate::tools::ViewAxes,
    /// Keyboard shortcuts (preset + `~/.ferro/keymap.json`).
    pub(crate) keymap: Keymap,
    pub(crate) keys: KeyResolver,
    /// Command palette query, when open (Ctrl+K).
    pub(crate) palette: Option<String>,
    /// Problem report being reviewed by the user (Help > Report a problem,
    /// or a crash report from the last session).
    pub(crate) report: Option<ReportDraft>,
    pub(crate) autonomy: Autonomy,
    pub(crate) proposal: Option<Proposal>,
    /// The `run_python` script running now, if any (ADR 0005 §5).
    pub(crate) python: Option<python::ScriptRun>,
    /// User actions held while a script runs, and the priority dialog.
    pub(crate) script_wait: python::ScriptWait,
    /// Interpreter and SDK for `run_python` (`FERRO_PYTHON`, `FERRO_PYTHON_SDK`).
    pub(crate) python_config: ferro_mcp::python::PythonConfig,
    /// Loaded plugins and their windows (ADR 0009).
    pub(crate) plugins: plugins::PluginState,
    pub(crate) chat: Chat,
    /// AI Console state: composer, popups, attachments being prepared and
    /// agents seen on Ferro Link.
    pub(crate) console: crate::ui::ai::ConsoleState,
    /// View phase and phase display (M5-23; copy of the active view's).
    pub(crate) phasing: phases::PhaseState,
    /// The active view (M5-22, `views`).
    pub(crate) views: views::ViewState,
    /// View Control Bar app state: temporary hide / isolate, reveal hidden
    /// elements and the active workset (ADR 0021 §2).
    pub(crate) view_control: view_control::ViewControlState,
    /// Design-option combination shown and option edited (M5-23.9; view
    /// state, not saved).
    pub(crate) options: design_options::DesignOptionsState,
    /// The Start screen is shown instead of the workspace (ADR 0010 §2).
    pub(crate) show_start: bool,
    /// Per-computer app settings (dock layout, recent projects, orbit style).
    pub(crate) settings: AppSettings,
    /// The Dock: panel tree and pending open / close requests.
    pub(crate) dock: crate::ui::dock::DockLayout,
    /// The Ribbon's selected tab.
    pub(crate) ribbon: crate::ui::ribbon::RibbonState,
    /// Every status message of the session, oldest first (Messages panel).
    pub(crate) messages: Vec<Message>,
    /// Screen rect of the viewport in the last frame (points), if shown.
    pub(crate) viewport_rect: Option<Rect>,
    /// When the app started (Messages panel times are relative to it).
    pub(crate) started: Instant,
    /// Edit handles: open radial menu, grip being dragged (ADR 0010 §7).
    pub(crate) handles: crate::ui::handles::HandleState,
    /// The section plane's outline and grip in the viewport.
    pub(crate) section_grip: crate::ui::section_grip::SectionGripState,
    /// Options Bar values, kept between commands.
    pub(crate) tool_options: ToolOptions,
    /// Type-to-search popup and command line.
    pub(crate) search: crate::ui::command_search::SearchState,
    /// The in-place text editor, while open (ADR 0016 §9).
    pub(crate) text_edit: Option<crate::ui::text_edit::TextEditState>,
    /// Meshes of a transform tool's result, drawn as a ghost beside the
    /// unchanged original (ADR 0017 amendment), and the ghosted elements.
    pub(crate) ghost: crate::ui::viewport::GhostPreview,
    /// What the last frame drew dimmed while a command was active.
    pub(crate) dimmed: crate::ui::options_bar::Dimmed,
    /// Screen rect of the Options Bar in the last frame (points).
    pub(crate) options_bar_rect: Option<Rect>,
    /// The UI script being replayed (`FERRO_UI_SCRIPT`, ADR 0023), if any.
    pub(crate) ui_script: Option<crate::ui_script::ScriptRun>,
    /// Services: account, licences (ADR 0028).
    account: account::AccountState,
    /// The Marketplace window (ADR 0028).
    market: marketplace::MarketState,
}

/// One line of the Messages panel.
pub(crate) struct Message {
    pub(crate) text: String,
    pub(crate) error: bool,
    /// When it was said.
    pub(crate) at: Instant,
}

/// At most this many lines are kept in the Messages panel.
const MAX_MESSAGES: usize = 500;

pub(crate) fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

impl FerroApp {
    pub fn new(cc: &eframe::CreationContext<'_>, open: Option<PathBuf>) -> Self {
        Self::with_context(&cc.egui_ctx, open)
    }

    /// The app on `ctx` (the window's egui context, or a headless one in
    /// UI tests), opening `open` if given (else the Start screen shows).
    pub(crate) fn with_context(ctx: &egui::Context, open: Option<PathBuf>) -> Self {
        crate::theme::install(ctx);
        let doc = Document::new("Untitled");
        let settings = AppSettings::load();
        let mut app = FerroApp {
            session: Session::new(doc.clone(), Box::new(ferro_io::SystemIds))
                .with_kernel(std::sync::Arc::new(ferro_kernel::SolidcoreKernel::new())),
            path: None,
            store: None,
            saved: doc,
            interaction: Interaction::new(),
            camera: OrbitCamera::default(),
            camera_tools: CameraTools::default(),
            renderer: None,
            texture: None,
            scene: SceneCache::default(),
            preview_memo: None,
            connector_scene: None,
            show_voids: false,
            vcb: String::new(),
            status: None,
            active_level: None,
            workspace: Workspace::Sketch,
            new_level_name: "L2".into(),
            new_level_elev: 3300.0,
            level_edits: HashMap::new(),
            name_edit: None,
            comment_edit: None,
            show_about: false,
            show_agents: false,
            last_snap: None,
            link: LinkServer::start("Untitled", ctx.clone()),
            material: None,
            new_material_color: [0.80, 0.55, 0.40],
            new_material_name: "Material 1".into(),
            material_draft: None,
            project_settings: None,
            manage: Default::default(),
            worksharing: None,
            proposal_check: None,
            collaborate: Default::default(),
            library: Default::default(),
            egui_ctx: ctx.clone(),
            clipboard: Vec::new(),
            last_copy: None,
            select_drag: None,
            hidden: HashSet::new(),
            hidden_tags: HashSet::new(),
            new_tag: String::new(),
            section: None,
            hidden_line: false,
            axes: Default::default(),
            keymap: Keymap::scheme(KeyScheme::Ferro),
            keys: KeyResolver::default(),
            palette: None,
            report: crate::report::pending_crashes().pop().and_then(|p| {
                let text = std::fs::read_to_string(&p).ok()?;
                Some(ReportDraft::new(text, Some(p)))
            }),
            autonomy: Autonomy::Propose,
            proposal: None,
            python: None,
            script_wait: Default::default(),
            python_config: ferro_mcp::python::PythonConfig::from_env(),
            plugins: Default::default(),
            chat: Chat::new(AiSettings::load()),
            console: Default::default(),
            phasing: Default::default(),
            views: Default::default(),
            view_control: Default::default(),
            options: Default::default(),
            show_start: open.is_none(),
            dock: crate::ui::dock::DockLayout::from_settings(&settings),
            settings,
            ribbon: Default::default(),
            messages: Vec::new(),
            viewport_rect: None,
            started: Instant::now(),
            handles: Default::default(),
            section_grip: Default::default(),
            tool_options: ToolOptions::default(),
            search: Default::default(),
            text_edit: None,
            ghost: Default::default(),
            dimmed: Default::default(),
            options_bar_rect: None,
            ui_script: None,
            account: account::AccountState::load_from(ferro_services::ServiceConfig::load()),
            market: Default::default(),
        };
        if let Some(p) = open {
            app.open_path(p);
        }
        app.load_keymap();
        app.reload_plugins();
        app
    }

    // ------------------------------------------------------------ helpers

    pub(crate) fn say(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        if error {
            crate::report::record(format!("error shown: {}", first_code(&text)));
        }
        self.messages.push(Message {
            text: text.clone(),
            error,
            at: Instant::now(),
        });
        if self.messages.len() > MAX_MESSAGES {
            let extra = self.messages.len() - MAX_MESSAGES;
            self.messages.drain(..extra);
        }
        self.status = Some(Status {
            text,
            error,
            at: Instant::now(),
            action: None,
        });
    }

    /// Say `text` with a link that runs `action` (status bar).
    pub(crate) fn say_with_action(&mut self, text: impl Into<String>, action: StatusAction) {
        let text = text.into();
        self.say(format!("{text} — {}", action.label()), false);
        if let Some(s) = &mut self.status {
            s.text = text;
            s.action = Some(action);
        }
    }

    /// Run a status message's link.
    pub(crate) fn run_status_action(&mut self, action: StatusAction) {
        match action {
            StatusAction::ClearSection => {
                self.clear_section();
            }
        }
    }

    /// Tell the user when every element of `added` lies on the cut-away
    /// side of the section plane drawn in the view.
    fn warn_if_cut_away(&mut self, added: &[ElementId]) {
        let Some(plane) = self.shown_section() else {
            return;
        };
        let doc = self.session.doc();
        let boxes: Vec<_> = added
            .iter()
            .filter_map(|id| doc.get(*id).and_then(|e| e.bounding_box()))
            .collect();
        if !boxes.is_empty()
            && boxes
                .iter()
                .all(|b| crate::ui::section_grip::cut_away(&plane, b))
        {
            self.say_with_action(
                "New element is hidden by the section plane",
                StatusAction::ClearSection,
            );
        }
    }

    /// The Form being edited (Form editing), if any.
    pub(crate) fn editing_form(&self) -> Option<ElementId> {
        match self.interaction.editing() {
            Some(EditState::Form(e)) => Some(e),
            _ => None,
        }
    }

    /// Remember `p` in the recent projects (Start screen) and save the
    /// app settings.
    pub(crate) fn note_recent(&mut self, p: &std::path::Path) {
        self.settings.note_recent(p, now_ms());
        if let Err(e) = self.settings.save() {
            crate::report::record(format!("settings not saved: {}", e.len()));
        }
    }

    pub(crate) fn dirty(&self) -> bool {
        !scene::same_doc(&self.saved, self.session.doc())
    }

    pub(crate) fn ctx(&self) -> ExecContext {
        ExecContext {
            timestamp_ms: now_ms(),
            ..ExecContext::user()
        }
    }

    pub(crate) fn run(&mut self, cmd: AnyCommand) -> bool {
        let method = self.interaction.tool().method().map(|m| m.key);
        let label = history::tool_step_label(cmd.name(), self.interaction.tool().kind, method)
            .or_else(|| history::command_step_label(&cmd));
        self.run_as(cmd, label)
    }

    /// Run `cmd` as one undo step named `label` ("Pin", "Unpin") when the
    /// command name alone does not say what was done (`set_pinned` does
    /// both); `None` names it for the command ([`history::step_label`]).
    pub(crate) fn run_as(&mut self, cmd: AnyCommand, label: Option<&str>) -> bool {
        let opened = match label {
            Some(l) if self.python.is_none() && !self.session.in_group() => {
                self.session.begin_group(l, self.ctx())
            }
            _ => false,
        };
        let ok = self.run_inner(cmd, label);
        if opened {
            if ok {
                self.end_group();
            } else {
                self.session.cancel_group();
            }
        }
        ok
    }

    fn run_inner(&mut self, cmd: AnyCommand, label: Option<&str>) -> bool {
        if self.python.is_some() {
            self.hold_for_script(python::UserAction::Run(cmd));
            return false;
        }
        // Editing while a proposal is open accepts it first.
        if self.proposal.is_some() {
            self.accept_proposal();
        }
        self.interaction.sub_selection_mut().clear();
        self.last_copy = match &cmd {
            AnyCommand::CopyElements(c) => Some(c.clone()),
            _ => None,
        };
        // A cut made while phasing is used is made in the view phase
        // (ADR 0006 §5): the removed part is demolished in that phase.
        let cmd = match cmd {
            AnyCommand::CreateRelationship(mut c)
                if c.kind == ferro_core::model::RelationshipKind::Cut && c.phase.is_none() =>
            {
                c.phase = self.phase_for_new_elements();
                AnyCommand::CreateRelationship(c)
            }
            other => other,
        };
        let name = cmd.name();
        // While phasing is used, created elements get the view phase in the
        // same undo step (Revit behaviour, see `phases`).
        let phased = name.starts_with("create_")
            && self.editing_option().is_none()
            && self.phase_for_new_elements().is_some();
        // Inside a step already open (a tool's named step, a group) the
        // phase goes into that step; else the command gets its own group.
        let grouped =
            phased && !self.session.in_group() && self.session.begin_group(name, self.ctx());
        // Revit keeps transformed elements selected, also when Move picked
        // its element by the base-point click instead of a selection.
        let transformed = match &cmd {
            AnyCommand::MoveElements(c) => Some(c.elements.clone()),
            AnyCommand::RotateElements(c) => Some(c.elements.clone()),
            AnyCommand::ScaleElements(c) => Some(c.elements.clone()),
            AnyCommand::MirrorElements(c) if !c.copy => Some(c.elements.clone()),
            _ => None,
        };
        let result = self.execute_here(cmd);
        if phased {
            if let Ok(o) = &result {
                let added: Vec<ElementId> = o.changed.added.clone();
                self.assign_view_phase(&added);
            }
        }
        if grouped {
            match &result {
                Ok(_) => {
                    self.session.end_group();
                    self.refresh_view();
                }
                Err(_) => {
                    self.session.cancel_group();
                }
            }
        }
        crate::report::record(match &result {
            Ok(_) => format!("{name} ok"),
            Err(f) => format!(
                "{name} failed {}",
                f.iter()
                    .map(|x| x.code.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            ),
        });
        match result {
            Ok(o) => {
                let label = label.map_or_else(|| history::step_label(name), str::to_string);
                if let Some(w) = o.warnings.first() {
                    self.say(format!("{label}: {}", w.message), false);
                } else {
                    self.say(format!("Done: {label}"), false);
                }
                // New placed elements become the selection; deleted ones
                // leave it. Types and families (a pipe run loads its fitting
                // families on first use) are never selected.
                self.interaction
                    .selection_mut()
                    .retain(|id| !o.changed.deleted.contains(id));
                let doc = self.session.doc();
                let placed: HashSet<ElementId> = o
                    .changed
                    .added
                    .iter()
                    .copied()
                    .filter(|id| doc.get(*id).is_some_and(|e| !e.is_definition()))
                    .collect();
                if !placed.is_empty() {
                    *self.interaction.selection_mut() = placed;
                    self.warn_if_cut_away(&o.changed.added);
                } else if let Some(moved) = transformed {
                    *self.interaction.selection_mut() = moved.into_iter().collect();
                }
                self.autosave();
                true
            }
            Err(f) => {
                self.say(failure_text(&f), true);
                false
            }
        }
    }

    pub(crate) fn autosave(&mut self) {
        if self.session.in_group() {
            return;
        }
        if let Some(store) = &mut self.store {
            match store.sync(&self.saved, self.session.doc(), self.session.journal()) {
                Ok(_) => self.saved = self.session.doc().clone(),
                Err(e) => {
                    let msg = format!("Autosave failed: {e}");
                    self.say(msg, true);
                }
            }
        }
    }

    /// Start command `k` (or go back to the idle selection for
    /// `ToolKind::Select`), with the Options Bar values.
    pub(crate) fn set_tool(&mut self, k: ToolKind) {
        self.camera_tools.tool = None;
        let method = self.settings.tool_methods.get(k.label()).cloned();
        let out = self.interact(Input::StartTool { tool: k, method });
        if out.refusal.is_some() {
            // A remembered method the tool no longer has: its default.
            self.interact(Input::StartTool {
                tool: k,
                method: None,
            });
        }
        self.interaction.tool_mut().opts = self.tool_options.clone();
        self.vcb.clear();
        self.search.close();
        if k != ToolKind::Select {
            self.section_grip.selected = false;
        }
        if k == ToolKind::Rotate
            && self.tool_options.centre
            && !self.interaction.selection().is_empty()
        {
            let mut elems: Vec<ElementId> = self.interaction.selection().iter().copied().collect();
            elems.sort();
            let bb = elems
                .iter()
                .filter_map(|e| self.doc().get(*e).and_then(|x| x.bounding_box()))
                .reduce(|a, b| a.union(b));
            if let Some(bb) = bb {
                self.interaction.tool_mut().preset_pivot(elems, bb.center());
            }
        }
    }

    /// A command is running (any tool but the idle selection): the
    /// Options Bar shows it and unrelated buttons are dimmed.
    pub(crate) fn command_active(&self) -> bool {
        self.interaction.tool().kind != ToolKind::Select
    }

    /// End the active command (Esc, right-click Cancel, Modify): back to
    /// the idle selection. Picks in progress are dropped.
    pub(crate) fn end_command(&mut self) {
        if self.command_active() {
            self.drop_drawn_selection();
            self.set_tool(ToolKind::Select);
        } else {
            self.interaction.tool_mut().cancel();
            self.vcb.clear();
        }
    }

    /// Send `input` to the interaction (ADR 0038 §4) and apply what the host
    /// owns: an edit that ended keeps or undoes its undo steps, counted and
    /// named here from before the input.
    pub(crate) fn interact(&mut self, input: Input) -> Output {
        let steps = self.edit_steps();
        let name = crate::ui::type_edit::edit_step_name(self);
        let doc = design_options::view_doc(&self.session, &self.options);
        // Editing whose element is gone ends without touching the steps.
        let live = self
            .interaction
            .editing()
            .is_some_and(|e| ferro_interaction::editing::still_there(doc, e));
        let out = self.interaction.input(doc, input);
        for c in &out.changes {
            if let Change::EditingLeft(end) = c {
                if live {
                    crate::ui::type_edit::edit_ended(self, end.keep, steps, &name);
                } else {
                    crate::ui::type_edit::leave(self);
                }
            }
        }
        out
    }

    /// Select `ids` from a list, search or an agent (`SelectFrom::ById`):
    /// kept while editing, unlike a pick in the view.
    pub(crate) fn select_by_id(&mut self, ids: Vec<ElementId>) {
        self.interact(Input::Select {
            ids,
            op: SelectionOp::Set,
            from: SelectFrom::ById,
        });
    }

    /// The family edit warning waiting for *Continue* or *Cancel*.
    pub(crate) fn family_warning(&self) -> Option<&crate::tools::family_edit::FamilyEditWarning> {
        self.interaction.asked()
    }

    /// Answer the family edit warning: *Continue* makes the family Direct
    /// and edits the instance (cancelling the edit undoes that too);
    /// *Cancel* changes nothing.
    pub(crate) fn answer_family_warning(&mut self, go_on: bool) {
        let choice = if go_on {
            ANSWER_CONTINUE
        } else {
            ANSWER_CANCEL
        };
        self.observe_selection_steps();
        let out = self.interact(Input::Answer {
            choice: choice.to_string(),
        });
        crate::ui::type_edit::apply_entry(self, out);
    }

    /// Finish (FE, the Mode group's button): confirm a waiting ghost, finish
    /// the chain or sketch (as an empty Enter), else end the command, else
    /// leave edit mode keeping its changes. Esc never does this.
    pub(crate) fn finish_current(&mut self) {
        if self.interaction.tool().awaiting_confirm()
            || self.interaction.tool().is_active()
            || !self.vcb.is_empty()
        {
            self.apply_vcb();
        } else if self.command_active() {
            self.end_command();
        } else if self.interaction.editing().is_some() {
            crate::ui::type_edit::finish(self);
            self.say("Finished editing", false);
        }
    }

    /// A text note waits for its text: every typed key goes to the value box.
    pub(crate) fn text_entry(&self) -> bool {
        self.interaction.tool().kind == ToolKind::TextNote && self.interaction.tool().is_active()
    }

    /// End the open undo group (one undo step) and autosave.
    pub(crate) fn end_group(&mut self) {
        self.session.end_group();
        self.autosave();
    }

    /// After a command finished one use: it ends, unless its Chain or
    /// Multiple option is ticked (Revit).
    pub(crate) fn command_finished(&mut self) {
        self.interaction
            .tool_mut()
            .committed(self.session.undo_depth());
        if !self
            .interaction
            .tool()
            .kind
            .repeats(&self.interaction.tool().opts)
        {
            self.set_tool(ToolKind::Select);
        }
    }

    /// Copy the Options Bar values into the running command.
    pub(crate) fn apply_tool_options(&mut self) {
        self.interaction.tool_mut().opts = self.tool_options.clone();
    }

    /// Tags of an element (`ferro.common.tags`).
    pub(crate) fn tags_of(e: &ferro_core::Element) -> &[String] {
        match e.params.get(keys::TAGS) {
            Some(ParamValue::Tags(t)) => t,
            _ => &[],
        }
    }

    /// Elements not shown: [`Self::view_hidden_elements`] and closed
    /// worksets' elements; only the latter while reveal hidden elements is
    /// on (the others are drawn and pickable then).
    pub(crate) fn hidden_elements(&self) -> HashSet<ElementId> {
        if self.revealing() {
            return self.closed_workset_elements();
        }
        let mut h = self.view_hidden_elements();
        h.extend(self.closed_workset_elements());
        h
    }

    /// Elements the active view hides: by id, on a hidden Tag, by
    /// category, by workset, and the View tab's temporary hide / isolate.
    pub(crate) fn view_hidden_elements(&self) -> HashSet<ElementId> {
        let mut h: HashSet<ElementId> = self
            .hidden
            .iter()
            .copied()
            .filter(|id| self.doc().get(*id).is_some())
            .collect();
        if !self.hidden_tags.is_empty() {
            for e in self.doc().elements() {
                if Self::tags_of(e)
                    .iter()
                    .any(|t| self.hidden_tags.contains(t))
                {
                    h.insert(e.id);
                }
            }
        }
        h.extend(self.hidden_by_view_settings());
        h.extend(self.temporarily_hidden());
        h
    }

    pub(crate) fn set_section(&mut self, p: Option<SectionPlane>) {
        if self.set_view_section(p) && p.is_some() {
            self.say(
                "Section plane set. Hide or Clear it from the Section chip above the view.",
                false,
            );
        }
    }

    /// Horizontal plan cut 1.2 m above the active level, looking down.
    pub(crate) fn plan_section(&mut self) {
        let z = self.level_info().map(|l| l.1).unwrap_or(0.0) + 1200.0;
        self.set_section(Some(SectionPlane {
            point: Point3::new(self.camera.target.x, self.camera.target.y, z),
            normal: ferro_core::UnitVec3::Z,
        }));
    }

    pub(crate) fn hide_selection(&mut self) {
        let ids: Vec<ElementId> = self.interaction.selection_mut().drain().collect();
        self.hide_in_view(ids);
    }

    /// Add (or remove) `tag` on the selected elements, as one undo step.
    pub(crate) fn tag_selection(&mut self, tag: &str, add: bool) {
        let mut ids: Vec<ElementId> = self.interaction.selection().iter().copied().collect();
        ids.sort();
        let cmds: Vec<AnyCommand> = ids
            .into_iter()
            .filter_map(|id| {
                let e = self.doc().get(id)?;
                let mut tags = Self::tags_of(e).to_vec();
                let has = tags.iter().any(|t| t == tag);
                if add == has {
                    return None;
                }
                if add {
                    tags.push(tag.to_string());
                } else {
                    tags.retain(|t| t != tag);
                }
                Some(
                    SetParameter {
                        element: id,
                        key: keys::TAGS.into(),
                        value: ParamValue::Tags(tags),
                    }
                    .into(),
                )
            })
            .collect();
        if cmds.is_empty() {
            return;
        }
        let name = if add { "Tag" } else { "Untag" };
        let opened = self.session.begin_group(name, self.ctx());
        for c in cmds {
            self.run(c);
        }
        if opened {
            self.end_group();
        }
    }

    /// Tab: switch the running tool's drawing method and remember it.
    pub(crate) fn cycle_method(&mut self, back: bool) {
        if let Some(key) = self.interaction.tool_mut().cycle_method(back) {
            self.settings.tool_methods.insert(
                self.interaction.tool().kind.label().to_string(),
                key.to_string(),
            );
            let _ = self.settings.save();
        }
    }

    /// Pick drawing method `i` of the running tool (Options Bar menu).
    pub(crate) fn choose_method(&mut self, i: usize) {
        self.interaction.tool_mut().set_method(i);
        if let Some(m) = self.interaction.tool().method() {
            self.settings.tool_methods.insert(
                self.interaction.tool().kind.label().to_string(),
                m.key.to_string(),
            );
            let _ = self.settings.save();
        }
    }

    /// Run several commands of one tool use as one undo step; all or none.
    pub(crate) fn run_all(&mut self, cmds: Vec<AnyCommand>) -> bool {
        let name = cmds.first().map(|c| c.name()).unwrap_or("commands");
        let method = self.interaction.tool().method().map(|m| m.key);
        let name =
            history::tool_step_label(name, self.interaction.tool().kind, method).unwrap_or(name);
        let opened = self.session.begin_group(name, self.ctx());
        let before = self.interaction.selection().clone();
        let mut added = Vec::new();
        for c in cmds {
            if !self.run(c) {
                if opened {
                    self.session.cancel_group();
                }
                // The group's elements are gone: selecting them would leave
                // a selection of nothing that still dims the drawing tools.
                *self.interaction.selection_mut() = before;
                let doc = self.session.doc();
                self.interaction
                    .selection_mut()
                    .retain(|id| doc.get(*id).is_some());
                return false;
            }
            added.extend(self.interaction.selection().iter().copied());
        }
        if opened {
            self.end_group();
        }
        *self.interaction.selection_mut() = added.into_iter().collect();
        true
    }

    pub(crate) fn delete_selection(&mut self) {
        if let (Some(e), false) = (
            self.editing_form(),
            self.interaction.sub_selection().is_empty(),
        ) {
            let edges: Vec<_> = self
                .interaction
                .sub_selection()
                .iter()
                .filter_map(|p| match p {
                    SubPick::Edge(x) => Some(*x),
                    _ => None,
                })
                .collect();
            let faces: Vec<_> = self
                .interaction
                .sub_selection()
                .iter()
                .filter_map(|p| match p {
                    SubPick::Face(x) => Some(*x),
                    _ => None,
                })
                .collect();
            if !edges.is_empty() {
                self.run(ferro_core::ops::form_commands::EraseEdges { element: e, edges }.into());
            } else if !faces.is_empty() {
                self.run(ferro_core::ops::form_commands::EraseFaces { element: e, faces }.into());
            }
            if !self.doc().contains(e) {
                self.interaction.set_editing(None);
            }
            return;
        }
        if self.interaction.selection().is_empty() {
            return;
        }
        let mut ids: Vec<ElementId> = self.interaction.selection().iter().copied().collect();
        ids.sort();
        self.run(DeleteElements { elements: ids }.into());
    }

    pub(crate) fn confirm_discard(&self) -> bool {
        !self.dirty()
            || rfd::MessageDialog::new()
                .set_title("Ferro")
                .set_description("Discard unsaved changes?")
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
    }

    pub(crate) fn new_document(&mut self) {
        if self.hold_for_script(python::UserAction::NewDocument) || !self.confirm_discard() {
            return;
        }
        let doc = Document::new("Untitled");
        self.session.replace_document(doc.clone());
        self.session.set_ownership(None);
        self.worksharing = None;
        self.saved = doc;
        self.path = None;
        self.store = None;
        self.interaction.selection_mut().clear();
        self.active_level = None;
        self.camera = OrbitCamera::default();
        self.reset_views();
        self.end_tools_for_new_document();
        self.show_start = false;
    }

    pub(crate) fn open_dialog(&mut self) {
        if !self.confirm_discard() {
            return;
        }
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Ferro project", &["fro"])
            .add_filter("Ferro JSON", &["json"])
            .pick_file()
        {
            self.open_path(p);
        }
    }

    pub(crate) fn open_path(&mut self, p: PathBuf) {
        if self.python.is_some() {
            self.hold_for_script(python::UserAction::Open(p));
            return;
        }
        let is_json = p.to_string_lossy().ends_with(".json");
        let loaded = if is_json {
            std::fs::read_to_string(&p)
                .map_err(|e| e.to_string())
                .and_then(|t| ferro_io::document_from_json(&t).map_err(|e| e.to_string()))
        } else {
            ferro_io::load_fro(&p)
                .map(|(d, _)| d)
                .map_err(|e| e.to_string())
        };
        // A local copy opens with its central's ownership check; one whose
        // central cannot be read is not opened, as saving it as a plain
        // file would drop its `worksharing` table.
        let loaded = loaded.and_then(|doc| {
            let ws = if is_json {
                None
            } else {
                Worksharing::open(&p).map_err(|f| f.message)?
            };
            Ok((doc, ws))
        });
        match loaded {
            Ok((doc, ws)) => {
                self.session.replace_document(doc);
                self.session
                    .set_ownership(ws.as_ref().map(Worksharing::check));
                self.worksharing = ws;
                self.path = if is_json { None } else { Some(p.clone()) };
                self.document_opened();
                self.say(format!("Opened {}", p.display()), false);
            }
            Err(e) => self.say(format!("Could not open {}: {e}", p.display()), true),
        }
    }

    /// Settle the app on a document just opened from `self.path` (or from
    /// JSON when it is `None`): autosave, selection, level, camera, views.
    pub(crate) fn document_opened(&mut self) {
        self.saved = self.session.doc().clone();
        self.store = self.path.as_deref().and_then(|p| FroStore::open(p).ok());
        self.interaction.selection_mut().clear();
        // Work on the first level, as a new project does: level-based
        // Ribbon entries (Structural Column, Roof by Extrusion, the
        // foundations) need one.
        self.active_level = self.doc().levels().first().map(|e| e.id);
        self.camera.zoom_extents(scene::doc_bounds(self.doc()));
        // A file with views opens in its first view.
        self.reset_views();
        self.suggest_level_name();
        self.end_tools_for_new_document();
        self.show_start = false;
        if let Some(p) = self.path.clone() {
            self.note_recent(&p);
        }
    }

    pub(crate) fn save(&mut self) {
        // Never save a half-finished script group.
        if self.hold_for_script(python::UserAction::Save) {
            return;
        }
        match self.path.clone() {
            Some(p) => {
                // Close the autosave connection first: save_fro renames a
                // new file over `p`, and a connection still open on the old
                // one would checkpoint its WAL (`<p>-wal`, named by path)
                // into the new file on close and corrupt it.
                self.store = None;
                self.save_to(&p)
            }
            None => self.save_as(),
        }
    }

    /// Write the document to `p` and reopen the autosave store on it.
    fn save_to(&mut self, p: &std::path::Path) {
        let written = match &self.worksharing {
            // A local copy keeps its `worksharing` table, saved in place.
            Some(w) => w.save(&self.session).map_err(|f| f.message),
            None => ferro_io::save_fro(p, self.session.doc(), self.session.journal())
                .map_err(|e| e.to_string()),
        };
        match written {
            Ok(()) => {
                self.store = FroStore::open(p).ok();
                self.saved = self.session.doc().clone();
                self.note_recent(p);
                self.say(format!("Saved {}", p.display()), false);
            }
            Err(e) => {
                // Keep autosaving to the file still there (never create
                // an empty one).
                self.store = p.exists().then(|| FroStore::open(p).ok()).flatten();
                self.say(format!("Save failed: {e}"), true);
            }
        }
    }

    pub(crate) fn save_as(&mut self) {
        if self.hold_for_script(python::UserAction::SaveAs) {
            return;
        }
        if let Some(w) = &self.worksharing {
            let m = format!(
                "A local copy is saved in place ({}); use Create Local for another copy",
                w.path().display()
            );
            self.say(m, true);
            return;
        }
        let name = format!("{}.fro", self.doc().project().name);
        if let Some(mut p) = rfd::FileDialog::new()
            .add_filter("Ferro project", &["fro"])
            .set_file_name(name)
            .save_file()
        {
            if p.extension().is_none() {
                p.set_extension("fro");
            }
            self.path = Some(p);
            self.save();
        }
    }

    pub(crate) fn export(&mut self, glb: bool) {
        let (ext, label) = if glb {
            ("glb", "glTF binary")
        } else {
            ("obj", "Wavefront OBJ")
        };
        let name = format!("{}.{ext}", self.doc().project().name);
        let Some(p) = rfd::FileDialog::new()
            .add_filter(label, &[ext])
            .set_file_name(name)
            .save_file()
        else {
            return;
        };
        let r = if glb {
            ferro_io::export_glb(self.doc())
                .map_err(|e| e.to_string())
                .and_then(|b| std::fs::write(&p, b).map_err(|e| e.to_string()))
        } else {
            ferro_io::export_obj(self.doc())
                .map_err(|e| e.to_string())
                .and_then(|s| std::fs::write(&p, s).map_err(|e| e.to_string()))
        };
        match r {
            Ok(()) => self.say(format!("Exported {}", p.display()), false),
            Err(e) => self.say(format!("Export failed: {e}"), true),
        }
    }

    pub(crate) fn export_ifc(&mut self) {
        let name = format!("{}.ifc", self.doc().project().name);
        let Some(p) = rfd::FileDialog::new()
            .add_filter("IFC4", &["ifc"])
            .set_file_name(name)
            .save_file()
        else {
            return;
        };
        let r = ferro_io::export_ifc(self.doc(), self.session.kernel())
            .map_err(|e| e.to_string())
            .and_then(|t| std::fs::write(&p, t).map_err(|e| e.to_string()));
        match r {
            Ok(()) => self.say(format!("Exported {}", p.display()), false),
            Err(e) => self.say(format!("Export failed: {e}"), true),
        }
    }

    pub(crate) fn suggest_level_name(&mut self) {
        let levels = design_options::view_doc(&self.session, &self.options).levels();
        self.new_level_name = format!("L{}", levels.len() + 2);
        self.new_level_elev = levels
            .last()
            .and_then(|e| e.as_level())
            .map(|l| l.elevation.mm() + 3300.0)
            .unwrap_or(3300.0);
    }

    /// Paste: the copied elements follow the cursor from their corner; click
    /// to place (a Move-copy).
    pub(crate) fn paste(&mut self) {
        let elems: Vec<ElementId> = self
            .clipboard
            .iter()
            .copied()
            .filter(|e| self.doc().contains(*e))
            .collect();
        if elems.is_empty() {
            return;
        }
        let bb = elems
            .iter()
            .filter_map(|e| self.doc().get(*e).and_then(|x| x.bounding_box()))
            .reduce(|a, b| a.union(b));
        let Some(bb) = bb else { return };
        self.interaction.tool_mut().start_paste(elems, bb.min);
        self.vcb.clear();
        self.say("Click to place the copy", false);
    }

    pub(crate) fn level_info(&self) -> Option<(ElementId, f64)> {
        let id = self.active_level?;
        let e = self.doc().get(id)?;
        Some((id, e.as_level()?.elevation.mm()))
    }

    // ------------------------------------------------------------ input

    pub(crate) fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        if self.escape_closes_dialog(ctx) {
            return;
        }
        // The family edit warning is modal: Enter continues, Esc cancels,
        // no other key acts.
        if self.family_warning().is_some() {
            if pressed(Key::Escape) {
                self.answer_family_warning(false);
            } else if pressed(Key::Enter) {
                self.answer_family_warning(true);
            }
            ctx.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, Key::Escape);
                i.consume_key(egui::Modifiers::NONE, Key::Enter);
            });
            return;
        }
        // Esc twice within a second stops a running script (even in a text
        // box: the user always can).
        if pressed(Key::Escape) && !self.script_wait.asking() {
            self.escape_while_script();
        }
        // Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y (Cmd on macOS), not in a text box.
        match history::take_history_key(ctx) {
            Some(history::HistoryKey::Undo) => self.undo(),
            Some(history::HistoryKey::Redo) => self.redo(),
            None => {}
        }
        if cmd && pressed(Key::S) {
            if shift {
                self.save_as()
            } else {
                self.save()
            }
        }
        if cmd && pressed(Key::O) {
            self.open_dialog();
        }
        if cmd && pressed(Key::N) {
            self.new_document();
        }
        if cmd && pressed(Key::K) {
            self.palette = Some(String::new());
        }
        // egui turns Ctrl+C / Ctrl+V into Copy / Paste events.
        let copy_ev = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        let paste_ev = ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Paste(_))));
        if (copy_ev || cmd && pressed(Key::C)) && !typing {
            let mut v: Vec<ElementId> = self.interaction.selection().iter().copied().collect();
            v.sort();
            // Put a marker on the system clipboard too: egui only reports
            // Ctrl+V when the clipboard holds text.
            ctx.copy_text(format!(
                "ferro-elements:{}",
                v.iter()
                    .map(|e| e.0.to_string())
                    .collect::<Vec<_>>()
                    .join(",")
            ));
            self.clipboard = v;
            let n = self.clipboard.len();
            self.say(format!("Copied {n} element(s)"), false);
        }
        if (paste_ev || cmd && pressed(Key::V)) && !typing {
            self.paste();
        }
        if let (true, Some(e)) = (cmd && pressed(Key::A) && !typing, self.sub_editing()) {
            // In editing, Ctrl+A picks every face and edge of the element.
            *self.interaction.sub_selection_mut() = crate::tools::sub::all(self.session.doc(), e);
        } else if cmd && pressed(Key::A) && !typing {
            *self.interaction.selection_mut() = self
                .session
                .doc()
                .elements()
                .filter(|e| e.geometry().is_some())
                .map(|e| e.id)
                .collect();
        }
        if typing || cmd {
            return;
        }
        // A value typed while a grip is held goes to the value box and is
        // applied on release (ADR 0030 §4), never to type-to-search.
        let grip_held = self.handles.dragging();
        // Letters open the type-to-search list (AutoCAD dynamic input).
        if !grip_held && crate::ui::command_search::handle_keys(self, ctx) {
            return;
        }
        // "Just type" a value while a command runs (SketchUp VCB), or
        // right after a Move-copy (arrays: 5x, /5).
        if self.command_active() || self.last_copy.is_some() || grip_held {
            let text: String = ctx.input(|i| {
                i.events
                    .iter()
                    .filter_map(|e| match e {
                        egui::Event::Text(t) => Some(t.clone()),
                        _ => None,
                    })
                    .collect()
            });
            // After a copy only array input is captured (5x, /5); other keys
            // stay tool shortcuts.
            let array_only = !self.command_active() && !grip_held;
            let text: String = if array_only {
                text.chars()
                    .filter(|c| c.is_ascii_digit() || "xX*/".contains(*c))
                    .collect()
            } else {
                text
            };
            if !text.is_empty() {
                self.vcb.push_str(&text);
                return;
            }
        }
        // Tab / Shift+Tab: the next or previous drawing method (ADR 0012 §7).
        // With no widget focused, Tab never moves keyboard focus either:
        // egui would focus the first button (the Start page), which a
        // following Enter (a typed value, Finish) would press.
        let nothing_focused = ctx.memory(|m| m.focused().is_none());
        if nothing_focused && ctx.input(|i| i.key_pressed(Key::Tab)) {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
            let sub_tab =
                self.interaction.tool().kind == ToolKind::Select && self.sub_editing().is_some();
            if !self.interaction.tool().kind.tab_cycles() && !sub_tab {
                ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::SHIFT, Key::Tab);
                    i.consume_key(egui::Modifiers::NONE, Key::Tab);
                });
            }
        }
        if self.interaction.tool().kind == ToolKind::Select && self.sub_editing().is_some() {
            let tab = ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::SHIFT, Key::Tab) {
                    Some(true)
                } else if i.consume_key(egui::Modifiers::NONE, Key::Tab) {
                    Some(false)
                } else {
                    None
                }
            });
            if let Some(back) = tab {
                self.cycle_sub(back);
            }
        }
        if self.interaction.tool().kind.tab_cycles() {
            let tab = ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::SHIFT, Key::Tab) {
                    Some(true)
                } else if i.consume_key(egui::Modifiers::NONE, Key::Tab) {
                    Some(false)
                } else {
                    None
                }
            });
            if let Some(back) = tab {
                self.cycle_method(back);
            }
        }
        // Arrow keys lock drawing to an axis (press again to release); ↓
        // locks parallel to the reference edge, then perpendicular, then off.
        for (k, key) in [
            (Key::ArrowRight, InputKey::ArrowRight),
            (Key::ArrowLeft, InputKey::ArrowLeft),
            (Key::ArrowUp, InputKey::ArrowUp),
            (Key::ArrowDown, InputKey::ArrowDown),
        ] {
            if pressed(k) {
                self.interact(Input::Key {
                    key,
                    modifiers: Modifiers::default(),
                });
            }
        }
        // Esc first cancels an edit handle drag / radial menu or a section
        // grip drag; then it ends the command; then it leaves editing;
        // then it clears the selection (so Esc twice always clears it).
        // An open dropdown (an Options Bar Type / System / Size list)
        // takes the Esc for itself and closes; the command keeps running.
        if pressed(Key::Escape)
            && !egui::Popup::is_any_open(ctx)
            && !crate::ui::handles::cancel(self)
            && self.camera_tools.tool.take().is_none()
            && self.section_grip.drag.is_none()
            && self.section_grip.box_drag.is_none()
        {
            self.interaction.locks_mut().axis = None;
            let idle = !self.command_active() && !self.interaction.tool().is_active();
            if idle && !self.vcb.is_empty() {
                self.end_command();
            } else if idle && self.interaction.editing().is_none() && self.revealing() {
                self.leave_reveal_hidden();
            } else {
                let was = self.interaction.tool().kind;
                let out = self.interact(Input::Key {
                    key: InputKey::Esc,
                    modifiers: Modifiers::default(),
                });
                if out.changes.contains(&Change::Tool) {
                    self.vcb.clear();
                    if was != self.interaction.tool().kind {
                        self.interaction.tool_mut().opts = self.tool_options.clone();
                        self.search.close();
                    }
                }
                if out.changes.contains(&Change::Selection) {
                    self.section_grip.selected = false;
                }
            }
        }
        if pressed(Key::Backspace) {
            if !self.vcb.is_empty() {
                self.vcb.pop();
            } else if self.interaction.tool().kind.is_chain() && self.interaction.tool().is_active()
            {
                self.interaction.tool_mut().backspace();
            } else if !self.command_active() {
                self.delete_selection();
            }
        }
        // Shortcuts from the keymap: single keys and two-letter codes.
        let presses: Vec<(Key, bool)> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        repeat: false,
                        modifiers,
                        ..
                    } if !modifiers.command && !modifiers.alt => Some((*key, modifiers.shift)),
                    _ => None,
                })
                .collect()
        });
        // Letters go to the type-to-search list; only named keys and
        // Shift+letter bindings act here. Text being typed keeps its keys.
        let presses = if self.text_entry() {
            Vec::new()
        } else {
            presses
        };
        for (key, shift) in presses {
            if key == Key::Space && self.space_rotates() {
                continue;
            }
            let name = key.name();
            let target = match key {
                Key::Space => self.keys.named(&self.keymap, "SPACE"),
                Key::Delete => self.keys.named(&self.keymap, "DELETE"),
                _ if shift && name.len() == 1 && name.chars().all(|c| c.is_ascii_alphabetic()) => {
                    self.keys.named(&self.keymap, &format!("SHIFT+{name}"))
                }
                _ => None,
            };
            if let Some(t) = target {
                if t == Target::Delete && self.command_active() {
                    continue;
                }
                self.run_target(t);
            }
        }
    }

    /// Do what a shortcut or the command palette asks.
    pub(crate) fn run_target(&mut self, t: Target) {
        use crate::ui::view_cube as cube;
        match (t.tool(), t) {
            (Some(ToolKind::Select), _) => self.end_command(),
            (Some(k), _) => self.set_tool(k),
            (None, Target::Hide) => self.hide_selection(),
            (None, Target::UnhideAll) => self.unhide_all_in_view(),
            (None, Target::TemporaryHide) => self.temporary_hide(false, false),
            (None, Target::TemporaryIsolate) => self.temporary_hide(true, false),
            (None, Target::TemporaryHideCategory) => self.temporary_hide(false, true),
            (None, Target::TemporaryIsolateCategory) => self.temporary_hide(true, true),
            (None, Target::ResetTemporaryHide) => self.reset_temporary_hide(),
            (None, Target::RevealHidden) => self.toggle_reveal_hidden(),
            (None, Target::HideCategory) => self.hide_selected_categories(),
            (None, Target::VisibilityGraphics) => self.open_visibility_graphics(),
            (None, Target::ZoomExtents) => self.camera.zoom_extents(scene::doc_bounds(self.doc())),
            (None, Target::Pin) => self.pin_selection(true),
            (None, Target::Unpin) => self.pin_selection(false),
            (None, Target::Plugin(slot)) => self.run_plugin_slot(slot),
            (None, Target::Create(i)) => self.run_create_entry(i),
            (None, Target::Finish) => self.finish_current(),
            (None, Target::GoHome) => cube::go_home(self, &self.egui_ctx.clone()),
            (None, Target::SaveView) => cube::start_save_view(self, &self.egui_ctx),
            (None, Target::LockToSelection) => cube::toggle_lock_to_selection(&self.egui_ctx),
            (None, Target::Perspective) => cube::set_orthographic(self, false),
            (None, Target::Orthographic) => cube::set_orthographic(self, true),
            (None, Target::SetHomeView) => cube::set_home(self),
            (None, Target::SetFrontView) => cube::set_front(self),
            (None, Target::ResetFront) => cube::reset_front(self),
            (None, Target::ShowCompass) => cube::toggle_compass(self),
            (None, Target::OrientToPlane) => {
                cube::start_orient_to_plane(self, &self.egui_ctx.clone())
            }
            (None, Target::ViewCubeOptions) => cube::open_options(&self.egui_ctx),
            (None, Target::RollClockwise) => cube::roll_view(self, &self.egui_ctx.clone(), true),
            (None, Target::RollCounterclockwise) => {
                cube::roll_view(self, &self.egui_ctx.clone(), false)
            }
            (None, _) => self.delete_selection(),
        }
    }

    pub(crate) fn load_keymap(&mut self) {
        let Some(path) = ferro_tools::link::ferro_dir().map(|d| d.join("keymap.json")) else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        match serde_json::from_str::<KeymapFile>(&text) {
            Ok(f) => {
                let (k, bad) = Keymap::from_file(&f);
                self.keymap = k;
                if !bad.is_empty() {
                    self.say(
                        format!("keymap.json: ignored keys {}", bad.join(", ")),
                        true,
                    );
                }
            }
            Err(e) => self.say(format!("keymap.json: {e}"), true),
        }
        self.apply_plugin_keys();
    }

    pub(crate) fn set_scheme(&mut self, p: KeyScheme) {
        self.keymap = Keymap::scheme(p);
        self.apply_plugin_keys();
        if let Some(dir) = ferro_tools::link::ferro_dir() {
            let f = KeymapFile {
                scheme: p,
                bindings: Default::default(),
            };
            if let Ok(text) = serde_json::to_string_pretty(&f) {
                let _ = std::fs::create_dir_all(&dir);
                let _ = std::fs::write(dir.join("keymap.json"), text);
            }
        }
    }

    pub(crate) fn apply_vcb(&mut self) {
        let text = std::mem::take(&mut self.vcb);
        if self.python.is_some() {
            self.hold_for_script(python::UserAction::Value(text));
            return;
        }
        // After a Move-copy: "5x" repeats it 5 times, "/5" divides it in 5.
        let t = text.trim();
        if let Some(copy) = self
            .last_copy
            .clone()
            .filter(|_| !self.interaction.tool().is_active())
        {
            let times = t
                .strip_suffix(['x', 'X', '*'])
                .or_else(|| t.strip_prefix(['x', 'X', '*']));
            let parts = t.strip_prefix('/');
            let array = match (
                times.and_then(|n| n.trim().parse::<u32>().ok()),
                parts.and_then(|n| n.trim().parse::<u32>().ok()),
            ) {
                (Some(n), _) if n >= 1 => Some(CopyElements {
                    count: n,
                    ..copy.clone()
                }),
                (_, Some(n)) if n >= 1 => Some(CopyElements {
                    count: n,
                    vector: copy.vector * (1.0 / n as f64),
                    ..copy.clone()
                }),
                _ => None,
            };
            // Amend only while the copy is still the last step (ADR 0012:
            // undone and committed again as one step); if the array fails
            // the copy comes back.
            let amendable = self.session.undo_name() == Some("copy_elements");
            if let (Some(a), true) = (array, amendable) {
                self.session.undo();
                if !self.run(a.into()) {
                    self.session.redo();
                    self.refresh_view();
                }
                return;
            }
        }
        let Some(ctx_parts) = self.tool_ctx_parts() else {
            return;
        };
        let (ray, snap) = ctx_parts;
        let level = self.level_info();
        let ev = {
            let editing = self.editing_form();
            let frame = self.axis_frame();
            let (tool, selection, sub) = self.interaction.tool_parts_mut();
            let ctx = ToolCtx {
                doc: design_options::view_doc(&self.session, &self.options),
                snap,
                ray,
                selection,
                level,
                copy: false,
                near_first_px: None,
                material: self.material,
                editing,
                sub,
                connector: None,
                frame,
            };
            tool.typed(&text, &ctx)
        };
        // Typed MEP fields (d=, o=, s=, t=) are Options Bar values.
        if crate::tools::MepTool::of(self.interaction.tool().kind).is_some() {
            self.tool_options
                .mep
                .clone_from(&self.interaction.tool().opts.mep);
        }
        match ev {
            Ok(ToolEvent::Commit(c)) => {
                if self.run(c) {
                    self.command_finished();
                }
            }
            Ok(ToolEvent::CommitAll(cmds)) => {
                if self.run_all(cmds) {
                    self.command_finished();
                }
            }
            Ok(ToolEvent::Section(p)) => {
                self.set_section(Some(p));
                self.command_finished();
            }
            Ok(ToolEvent::Amend(c)) => self.amend_last(*c),
            Ok(ToolEvent::Message(m)) => self.say(m, true),
            Ok(_) => {}
            Err(e) => self.say(e, true),
        }
    }

    pub(crate) fn tool_ctx_parts(&self) -> Option<(ferro_snap::Ray, Option<SnapResult>)> {
        // Without a fresh cursor ray, aim from the camera at the last snap
        // (or at the camera target when the cursor never was in the view).
        let eye = self.camera.eye();
        let Some(s) = self.last_snap else {
            let dir = (self.camera.target - eye).normalize()?;
            return Some((ferro_snap::Ray { origin: eye, dir }, None));
        };
        let dir = (s.point - eye).normalize()?;
        Some((ferro_snap::Ray { origin: eye, dir }, Some(s)))
    }

    // ------------------------------------------------------------ agents

    pub(crate) fn accept_proposal(&mut self) {
        if self.hold_for_script(python::UserAction::AcceptProposal) {
            return;
        }
        if let Some(p) = self.proposal.take() {
            let check = self.proposal_check.take();
            let ws = self.worksharing.as_ref();
            match worksharing::accept_proposal(&mut self.session, ws, check.as_deref()) {
                Ok(()) => {
                    self.say(
                        format!("Accepted {} change(s) from {}", p.steps, p.agent),
                        false,
                    );
                    self.autosave();
                }
                Err(f) => {
                    self.keep_selection_in_view();
                    self.say(
                        format!("The proposal from {} was undone: {}", p.agent, f.message),
                        true,
                    );
                }
            }
        }
    }

    /// Open an agent proposal (D-26) for `agent`: its commits are recorded
    /// and checked for ownership once, at accept (ADR 0020 §3.7).
    pub(crate) fn begin_agent_proposal(&mut self, agent: &str, ctx: ExecContext) {
        self.proposal_check = worksharing::begin_proposal(
            &mut self.session,
            self.worksharing.as_ref(),
            format!("AI proposal ({agent})"),
            ctx,
        );
        self.proposal = Some(Proposal {
            agent: agent.to_string(),
            steps: 0,
            targets: Vec::new(),
        });
    }

    /// Drop the open proposal while it holds no step (its first call failed).
    pub(crate) fn drop_empty_proposal(&mut self) {
        if self.proposal.as_ref().is_some_and(|p| p.steps == 0) {
            worksharing::reject_proposal(&mut self.session, self.worksharing.as_ref());
            self.proposal = None;
            self.proposal_check = None;
        }
    }

    /// Keep only the selected elements the view still shows.
    fn keep_selection_in_view(&mut self) {
        self.interaction
            .selection_mut()
            .retain(|id| design_options::view_doc(&self.session, &self.options).contains(*id));
    }

    pub(crate) fn reject_proposal(&mut self) {
        if self.hold_for_script(python::UserAction::RejectProposal) {
            return;
        }
        if let Some(p) = self.proposal.take() {
            self.proposal_check = None;
            worksharing::reject_proposal(&mut self.session, self.worksharing.as_ref());
            self.keep_selection_in_view();
            self.say(format!("Rejected the proposal from {}", p.agent), false);
        }
    }

    /// Answer queued Ferro Link calls (MCP agents and the chat panel).
    pub(crate) fn process_agent_calls(&mut self) {
        let name = self.doc().project().name.clone();
        self.link.set_project(&name);
        for p in self.link.drain() {
            let tool = p.req.tool.clone();
            let resp = if self.is_script_token(&p.req.token)
                && tool == ferro_mcp::python::GET_USER_INPUT
            {
                // `ferro.ask`: answered when the user closes the dialog.
                self.ask_from_script(p.req, p.reply);
                continue;
            } else if self.is_script_token(&p.req.token) {
                self.script_call(p.req)
            } else if tool == ferro_mcp::python::CANCEL_TOOL {
                self.cancel_from_link(&p.req)
            } else if let Some(busy) = self.refuse_while_script(&tool) {
                busy
            } else if tool == ferro_mcp::python::TOOL {
                // Answered when the script ends (`poll_python`).
                self.start_python(p.req, p.reply);
                continue;
            } else {
                let agent = p.req.agent.clone();
                let r = self.agent_call(p.req);
                self.console
                    .note_agent(agent.as_ref(), &tool, r.ok, now_ms());
                r
            };
            // Tool name and outcome code only (no arguments: model data).
            let code = resp.body["failures"][0]["code"].as_str().unwrap_or("");
            crate::report::record(if resp.ok {
                format!("agent {tool} ok")
            } else {
                format!("agent {tool} failed {code}")
            });
            let _ = p.reply.send(resp);
        }
    }

    /// Who sent a Ferro Link request, and the context its changes carry.
    pub(crate) fn agent_ctx(req: &LinkRequest) -> (AgentInfo, ExecContext) {
        let info = req.agent.clone().unwrap_or(AgentInfo {
            name: "agent".into(),
            version: String::new(),
        });
        let ctx = ExecContext {
            actor: Actor::agent(info.name.clone(), info.version.clone()),
            prompt: req.prompt.clone(),
            timestamp_ms: now_ms(),
        };
        (info, ctx)
    }

    pub(crate) fn agent_call(&mut self, req: LinkRequest) -> LinkResponse {
        let (info, ctx) = Self::agent_ctx(&req);
        let answer = |r: Result<Value, Value>| match r {
            Ok(body) => LinkResponse { ok: true, body },
            Err(body) => LinkResponse { ok: false, body },
        };
        let tool = req.tool.as_str();
        match tool {
            "link_status" => {
                return answer(Ok(
                    json!({"linked": true, "project": self.doc().project().name, "autonomy": if self.autonomy == Autonomy::Propose { "propose" } else { "apply" }}),
                ))
            }
            "save_document" => {
                if self.proposal.is_some() {
                    return answer(Err(
                        json!({"error": "the user is still reviewing your proposal; it is saved once accepted"}),
                    ));
                }
                if self.path.is_none() {
                    return answer(Err(
                        json!({"error": "this project has no file yet; ask the user to use File > Save As"}),
                    ));
                }
                self.save();
                return answer(Ok(json!({"saved": self.path})));
            }
            "new_document" | "open_document" | "export_obj" | "export_glb" | "export_ifc" => {
                return answer(Err(
                    json!({"error": format!("{tool} is not available while linked to the open app; ask the user to do it in Ferro")}),
                ));
            }
            "get_selection" => {
                let mut sel: Vec<ElementId> =
                    self.interaction.selection().iter().copied().collect();
                sel.sort();
                return answer(Ok(ferro_tools::summary_of(self.doc(), None, Some(&sel))));
            }
            "select_elements" => {
                let ids: Vec<ElementId> = req
                    .args
                    .get("elements")
                    .and_then(|v| serde_json::from_value(v.clone()).ok())
                    .unwrap_or_default();
                self.select_by_id(ids);
                return answer(Ok(json!({"selected": self.interaction.selection().len()})));
            }
            "undo" | "redo" if self.proposal.is_some() => {
                return answer(Err(
                    json!({"error": "your changes are an open proposal; the user accepts or rejects them"}),
                ));
            }
            t if worksharing::NAMES.contains(&t) => {
                let args = req.args.clone();
                return answer(self.run_worksharing(t, &args, &ctx));
            }
            _ => {}
        }
        // Imports from Revit change the model too: they are proposals.
        let is_command = AnyCommand::NAMES.contains(&tool) || tool == "revit_import";
        if is_command && self.autonomy == Autonomy::Propose && self.proposal.is_none() {
            self.begin_agent_proposal(&info.name, ctx.clone());
        }
        // One rule with scripts (ADR 0006): while the user edits a design
        // option, an agent command lands in it unless it names a target.
        let (args, target) =
            match ferro_tools::with_default_design_option(tool, &req.args, self.editing_option()) {
                Ok(a) => a,
                Err(m) => {
                    self.drop_empty_proposal();
                    return answer(Err(json!({ "error": m })));
                }
            };
        let args = ferro_tools::with_default_workset(tool, &args, self.active_workset());
        let args = if tool == "load_family" {
            match ferro_io::resolve_load_family(&args, &ferro_io::library_roots()) {
                Ok(v) => v,
                Err(e) => {
                    self.drop_empty_proposal();
                    return answer(Err(json!({"error": e.message, "code": e.code})));
                }
            }
        } else {
            args
        };
        let r = ferro_tools::call(&mut self.session, &ctx, tool, &args)
            .unwrap_or_else(|| Err(json!({"error": format!("unknown tool: {tool}")})));
        // An import that changed nothing is not a step.
        let no_op = tool == "revit_import"
            && r.as_ref().is_ok_and(|b| {
                let rep = &b["report"];
                rep["created"].as_array().is_none_or(|a| a.is_empty())
                    && rep["updated"].as_u64() == Some(0)
                    && rep["deleted"].as_u64() == Some(0)
            });
        if no_op {
            self.drop_empty_proposal();
            return answer(r);
        }
        if is_command {
            match (&r, &mut self.proposal) {
                (Ok(_), Some(p)) => {
                    p.steps += 1;
                    python::note_target(&mut p.targets, target);
                    self.say(format!("{} proposes: {tool}", info.name), false);
                }
                (Ok(_), None) => {
                    self.say(format!("{}: {tool}", info.name), false);
                    self.autosave();
                }
                (Err(_), Some(p)) if p.steps == 0 => self.drop_empty_proposal(),
                _ => {}
            }
        }
        answer(r)
    }

    /// Send a message to the chat model: `text` is shown, `turn` is what the
    /// model reads. The answer streams in on a worker thread (`poll_chat`).
    pub(crate) fn send_chat(
        &mut self,
        ctx: &egui::Context,
        text: String,
        attachments: Vec<crate::ui::ai::attach::Attachment>,
        turn: ai::UserTurn,
    ) {
        if self.chat.busy || (text.trim().is_empty() && attachments.is_empty()) {
            return;
        }
        let mark = self.chat.history.try_lock().map(|h| h.len()).unwrap_or(0);
        self.chat.push(ChatLine::User {
            text: text.clone(),
            attachments,
            turn: turn.clone(),
            mark,
        });
        self.chat.busy = true;
        self.chat.streaming = None;
        self.chat
            .cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::channel();
        self.chat.rx = Some(rx);
        let settings = self.chat.settings.clone();
        let history = self.chat.history.clone();
        let cancel = self.chat.cancel.clone();
        let queue = self.link.sender();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let stopped = || cancel.load(std::sync::atomic::Ordering::Relaxed);
            let exec = |name: &str, args: &Value| {
                if stopped() {
                    return Err(json!({"error": "stopped by the user"}));
                }
                let req = LinkRequest {
                    token: String::new(),
                    tool: name.to_string(),
                    args: args.clone(),
                    agent: Some(AgentInfo {
                        name: crate::ui::ai::CHAT_AGENT.into(),
                        version: settings.model.clone(),
                    }),
                    prompt: Some(text.clone()),
                };
                let r = link::ask_ui(&queue, &repaint, req);
                if r.ok {
                    Ok(r.body)
                } else {
                    Err(r.body)
                }
            };
            let post = |url: &str,
                        headers: &[(String, String)],
                        body: &Value,
                        on_data: &mut dyn FnMut(&str) -> bool| {
                if stopped() {
                    return Err("stopped".to_string());
                }
                ai::http_post(url, headers, body, &mut |d| !stopped() && on_data(d))
            };
            let mut emit = |e: ChatEvent| {
                let _ = tx.send(e);
                repaint.request_repaint();
            };
            let result = match history.lock() {
                Ok(mut h) => ai::run_turn(&settings, &mut h, &turn, &post, &exec, &mut emit),
                Err(_) => Err("chat state is unavailable".into()),
            };
            if let Err(m) = result {
                emit(ChatEvent::Error(if stopped() {
                    "Stopped.".to_string()
                } else {
                    m
                }));
                emit(ChatEvent::Done);
            }
        });
    }

    /// Send the last user message again, dropping what came after it.
    pub(crate) fn retry_chat(&mut self, ctx: &egui::Context) {
        if self.chat.busy {
            return;
        }
        let Some(i) = self
            .chat
            .lines
            .iter()
            .rposition(|e| matches!(e.line, ChatLine::User { .. }))
        else {
            return;
        };
        let ChatLine::User {
            text,
            attachments,
            turn,
            mark,
        } = self.chat.lines[i].line.clone()
        else {
            return;
        };
        if let Ok(mut h) = self.chat.history.try_lock() {
            h.truncate(mark);
        }
        self.chat.lines.truncate(i);
        self.send_chat(ctx, text, attachments, turn);
    }

    /// Apply events from the chat worker.
    pub(crate) fn poll_chat(&mut self) {
        let Some(rx) = &self.chat.rx else { return };
        let events: Vec<ChatEvent> = rx.try_iter().collect();
        for e in events {
            self.chat.apply(e);
        }
    }
}

pub(crate) fn failure_text(f: &[Failure]) -> String {
    f.first()
        .map(|x| x.message.clone())
        .unwrap_or_else(|| "failed".into())
}

impl eframe::App for FerroApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.refresh_view();
        self.process_agent_calls();
        self.poll_python(&ctx);
        self.poll_plugins(&ctx);
        self.poll_services(&ctx);
        self.sync_view();
        self.sync_view_control();
        self.poll_chat();
        self.observe_selection_steps();
        self.shortcuts(&ctx);
        let title = format!(
            "Ferro — {}{}",
            self.path
                .as_ref()
                .and_then(|p| p.file_name())
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| self.doc().project().name.clone()),
            if self.dirty() && self.store.is_none() {
                " •"
            } else {
                ""
            }
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        crate::ui::show(self, ui, frame);
        self.observe_selection_steps();
        if let Some(mut run) = self.ui_script.take() {
            run.after_frame(self, &ctx);
            self.ui_script = Some(run);
        }
    }

    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        if let Some(run) = &mut self.ui_script {
            run.raw_input(raw_input);
        }
    }

    fn on_exit(&mut self) {
        if let Some(run) = &mut self.ui_script {
            run.on_exit();
        }
        crate::ui::dock::save_layout(self);
        self.console.local_server = None;
    }
}

/// A problem report the user is reviewing.
pub(crate) struct ReportDraft {
    /// The user's description.
    pub(crate) what: String,
    /// Version, platform, session log (or the saved crash report).
    pub(crate) body: String,
    /// Crash report file this draft came from (dismissed when closed).
    pub(crate) crash_file: Option<PathBuf>,
}

impl ReportDraft {
    pub(crate) fn new(crash_text: String, crash_file: Option<PathBuf>) -> ReportDraft {
        ReportDraft {
            what: String::new(),
            body: if crash_text.is_empty() {
                crate::report::report_text("(see above)")
            } else {
                crash_text
            },
            crash_file,
        }
    }
}

/// The failure code at the start of a status message, if any
/// (`"ferro.model.x: …"`), else a short tag: messages may contain names.
pub(crate) fn first_code(text: &str) -> &str {
    let head = text.split([':', ' ']).next().unwrap_or("");
    if head.starts_with("ferro.") {
        head
    } else {
        "message"
    }
}

#[cfg(test)]
mod save_tests {
    use super::*;
    use serde_json::json;

    /// Open a `.fro`, edit (autosave writes to it), Save, edit again: the
    /// file stays a valid database with every change. Saving used to leave
    /// the autosave connection on the replaced file, whose WAL then
    /// corrupted the new one.
    #[test]
    fn save_after_open_keeps_the_file_readable() {
        let dir = std::env::temp_dir().join(format!("ferro-save-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        std::env::set_var("FERRO_HOME", &dir);
        let path = dir.join("p.fro");
        let _ = std::fs::remove_file(&path);
        let mut s = ferro_core::Session::new(
            ferro_core::model::Document::new("t"),
            Box::new(ferro_core::ops::SequentialIds::new(1)),
        );
        let boxed = |x: f64| {
            AnyCommand::from_tool(
                "create_box",
                &json!({"origin": {"x": x, "y": 0, "z": 0}, "width": 1000, "depth": 1000, "height": 1000}),
            )
            .expect("args")
        };
        for i in 0..40 {
            s.execute(
                boxed(2000.0 * i as f64),
                &ferro_core::ops::ExecContext::user(),
            )
            .expect("box");
        }
        ferro_io::save_fro(&path, s.doc(), s.journal()).expect("fixture");

        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        app.open_path(path.clone());
        assert!(app.store.is_some(), "autosave store open");
        // Autosaved edits leave the old file's pages in its WAL.
        let ids: Vec<ElementId> = app.doc().elements().map(|e| e.id).step_by(2).collect();
        let delete =
            AnyCommand::from_tool("delete_elements", &json!({ "elements": ids })).expect("args");
        assert!(app.run(delete));
        assert!(app.run(boxed(-2000.0)));
        app.save();
        assert!(app.run(boxed(4000.0)));
        app.autosave();
        let n = app.doc().len();
        drop(app);
        FroStore::open(&path)
            .and_then(|st| st.check())
            .expect("the saved file is an intact database");
        let (doc, _) = ferro_io::load_fro(&path).expect("file still loads");
        assert_eq!(doc.len(), n, "every change is in the file");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
