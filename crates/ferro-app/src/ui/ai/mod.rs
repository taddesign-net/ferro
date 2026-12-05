//! The AI Console (glossary, ADR 0010 §9 and its second amendment): the
//! dock panel for chatting with agents. It is a chat: the user's messages
//! on the right, Ferro AI's answers on the left (Markdown, streamed), tool
//! calls as steps with links to the elements they touched, the open
//! proposal with *Accept* / *Reject*, and a composer with attachments,
//! `/` commands and `@` mentions.
//!
//! The in-app chat uses the backend in `app.rs` (`send_chat`, `poll_chat`)
//! with the user's own API key, their Ollama, or the local model Ferro
//! downloaded; its tool calls go through Ferro Link like any agent's.
//! Connecting is a guided setup inside the chat ([`setup`]): Claude or
//! ChatGPT through MCP registration in their own apps, Local AI, or an API
//! key. External agents show under *Connected agents* with their live
//! tool calls.

pub mod attach;
pub mod composer;
pub mod connect;
pub mod markdown;
pub mod setup;
pub mod view;

use crate::ai::{AiSettings, Provider, Route};
use crate::app::{ChatLine, FerroApp};
use crate::local_ai::{self, server::LocalServer, InstallEvent};
use crate::theme;
use attach::Attachment;
use composer::{parse_slash, InputHistory, Slash};
use connect::{AgentApp, Detected, Health};
use eframe::egui::{self, ColorImage, RichText, Stroke};
use ferro_core::ElementId;
use ferro_tools::link::AgentInfo;
use setup::{Event, Step};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Name the in-app chat uses on Ferro Link; not listed as an external agent.
pub const CHAT_AGENT: &str = "Ferro chat";
/// An agent counts as live this long after its last call, in ms.
pub const LIVE_MS: u64 = 120_000;
/// Most agent calls kept for *Connected agents*.
const MAX_ACTIVITY: usize = 100;

// ------------------------------------------------------------ state

/// An external agent (MCP client) seen on Ferro Link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SeenAgent {
    /// The name the agent reported (or "agent").
    pub name: String,
    /// Its reported version (may be empty).
    pub version: String,
    /// The last tool it called.
    pub last_tool: String,
    /// Number of calls so far.
    pub calls: usize,
    /// Time of the last call, ms since the Unix epoch.
    pub last_ms: u64,
}

/// One tool call of an external agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCall {
    /// The agent's name.
    pub agent: String,
    /// The tool it called.
    pub tool: String,
    /// Whether the call succeeded.
    pub ok: bool,
    /// When, ms since the Unix epoch.
    pub at_ms: u64,
}

/// Work finished off the UI thread.
enum Job {
    /// An attachment is ready (or was refused).
    Attached(Result<Attachment, String>),
    /// A window screenshot to crop to the viewport (points rect, pixels per point).
    Shot(Arc<ColorImage>, egui::Rect, f32),
    /// The agent apps were looked up.
    Detected(Detected),
    /// A one-click connection and its checks finished.
    Registered(Result<connect::Registered, String>),
    /// Claude Desktop was restarted (or could not be).
    Restarted(Result<(), String>),
    /// Ferro's entries in the agent apps were checked.
    Health(Detected, Vec<(AgentApp, Health)>),
    /// What this computer can run, and the user's Ollama models.
    Probed(local_ai::probe::Hardware, Option<Vec<String>>),
    /// Local AI install progress.
    Install(InstallEvent),
    /// The local AI install finished.
    Installed(Result<local_ai::Installed, local_ai::download::DownloadError>),
    /// The local model server started.
    ServerUp(Result<LocalServer, String>),
    /// A connection test finished.
    Tested(Result<String, String>),
}

/// AI Console state kept on the app between frames.
pub struct ConsoleState {
    /// Earlier input for ↑ / ↓ recall.
    pub history: InputHistory,
    /// External agents that have called Ferro Link in this session.
    pub agents: Vec<SeenAgent>,
    /// Their recent calls, oldest first.
    pub activity: VecDeque<AgentCall>,
    /// Move keyboard focus to the input on the next frame.
    pub focus_input: bool,
    /// The guided setup's step.
    pub setup: Step,
    /// `setup` was read from the saved settings.
    pub setup_loaded: bool,
    /// Agent apps found on this computer (looked up by the setup).
    pub detected: Option<Detected>,
    /// What the last probe found (kept to re-plan for another model).
    pub hardware: Option<local_ai::probe::Hardware>,
    /// The user's Ollama model found by the last probe.
    pub ollama: Option<String>,
    /// The running local model server.
    pub local_server: Option<LocalServer>,
    /// The local model server is starting.
    pub local_starting: bool,
    /// Set to pause the local AI download.
    pub install_cancel: Arc<AtomicBool>,
    /// Outcome of the last registration: success and message.
    pub connect_note: Option<(bool, String)>,
    /// A registration command is running.
    pub registering: bool,
    /// The agent apps are being looked up.
    pub detecting: bool,
    /// When they were last looked up (the setup looks again while missing).
    pub detected_at: Option<std::time::Instant>,
    /// Claude Desktop is restarting.
    pub restarting: bool,
    /// Ferro's entry in each agent app found, from the last check.
    pub health: Vec<(AgentApp, Health)>,
    /// The entries were checked (or are being checked) since the console opened.
    pub health_checked: bool,
    /// Highlighted entry of the open popup.
    pub popup_sel: usize,
    /// Input text the popup was closed for (Esc); it reopens when the text changes.
    pub popup_dismissed: Option<String>,
    /// Cursor in the input (char index), from the last frame.
    pub cursor: Option<usize>,
    /// Attachments being prepared.
    pub pending: usize,
    /// A message above the composer (a refused attachment, a hint).
    pub notice: Option<String>,
    /// Scroll the chat to the top on the next frame, so the setup's first
    /// screen shows its greeting.
    pub scroll_top: bool,
    /// Scroll the chat to its end on the next frame (a setup screen after
    /// the choices, which a taller first screen left scrolled to the top).
    pub scroll_bottom: bool,
    jobs_tx: Sender<Job>,
    jobs_rx: Receiver<Job>,
    textures: HashMap<u64, egui::TextureHandle>,
}

impl Default for ConsoleState {
    fn default() -> Self {
        let (jobs_tx, jobs_rx) = channel();
        ConsoleState {
            history: InputHistory::default(),
            agents: Vec::new(),
            activity: VecDeque::new(),
            focus_input: false,
            setup: Step::Choose,
            setup_loaded: false,
            detected: None,
            hardware: None,
            ollama: None,
            local_server: None,
            local_starting: false,
            install_cancel: Arc::new(AtomicBool::new(false)),
            connect_note: None,
            registering: false,
            detecting: false,
            detected_at: None,
            restarting: false,
            health: Vec::new(),
            health_checked: false,
            popup_sel: 0,
            popup_dismissed: None,
            cursor: None,
            pending: 0,
            notice: None,
            scroll_top: true,
            scroll_bottom: false,
            jobs_tx,
            jobs_rx,
            textures: HashMap::new(),
        }
    }
}

impl ConsoleState {
    /// Record a Ferro Link call of `tool` by `agent` at `now_ms` and its
    /// outcome. Calls from the in-app chat are ignored.
    pub fn note_agent(&mut self, agent: Option<&AgentInfo>, tool: &str, ok: bool, now_ms: u64) {
        let (name, version) = match agent {
            Some(a) => (a.name.clone(), a.version.clone()),
            None => ("agent".to_string(), String::new()),
        };
        if name == CHAT_AGENT || name == connect::CHECK_CLIENT {
            return;
        }
        match self
            .agents
            .iter_mut()
            .find(|a| a.name == name && a.version == version)
        {
            Some(a) => {
                a.calls += 1;
                a.last_tool = tool.to_string();
                a.last_ms = now_ms;
            }
            None => self.agents.push(SeenAgent {
                name: name.clone(),
                version,
                last_tool: tool.to_string(),
                calls: 1,
                last_ms: now_ms,
            }),
        }
        self.activity.push_back(AgentCall {
            agent: name,
            tool: tool.to_string(),
            ok,
            at_ms: now_ms,
        });
        while self.activity.len() > MAX_ACTIVITY {
            self.activity.pop_front();
        }
    }

    /// The texture of a thumbnail, uploaded once per attachment.
    pub fn texture(
        &mut self,
        ctx: &egui::Context,
        id: u64,
        img: &Arc<ColorImage>,
    ) -> egui::TextureHandle {
        self.textures
            .entry(id)
            .or_insert_with(|| {
                ctx.load_texture(
                    format!("ai_attachment_{id}"),
                    img.as_ref().clone(),
                    egui::TextureOptions::LINEAR,
                )
            })
            .clone()
    }

    /// Prepare the file at `path` as an attachment on a worker thread.
    fn attach_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.pending += 1;
        let (tx, ctx) = (self.jobs_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Job::Attached(Attachment::from_path(&path)));
            ctx.request_repaint();
        });
    }

    /// Prepare a pasted or captured image on a worker thread.
    fn attach_image(&mut self, ctx: &egui::Context, name: &str, img: Arc<ColorImage>) {
        self.pending += 1;
        let (tx, ctx, name) = (self.jobs_tx.clone(), ctx.clone(), name.to_string());
        std::thread::spawn(move || {
            let _ = tx.send(Job::Attached(Attachment::from_color_image(&name, &img)));
            ctx.request_repaint();
        });
    }
}

/// Open (or focus) the AI Console and put the cursor in its input.
pub fn open(app: &mut FerroApp) {
    crate::ui::dock::open_panel(app, crate::ui::dock::DockPanel::AiConsole);
    app.console.focus_input = true;
}

// ------------------------------------------------------------ actions

/// What the user asked for in the panel this frame.
pub(super) enum Request {
    Submit,
    Accept,
    Reject,
    Clear,
    Retry,
    Stop,
    PickFiles,
    Capture,
    Suggest(String),
    ShowElement(ElementId),
    Setup(Event),
    LocalModel(&'static str),
    RestartDesktop,
}

fn provider_name(p: Provider) -> &'static str {
    match p {
        Provider::Anthropic => "Anthropic",
        Provider::OpenaiCompatible => "OpenAI-compatible",
    }
}

/// Run a console command.
fn run_slash(app: &mut FerroApp, ctx: &egui::Context, cmd: Slash) {
    let note = |app: &mut FerroApp, s: String| app.chat.push(ChatLine::Note(s));
    match cmd {
        Slash::Help => note(app, composer::HELP.to_string()),
        Slash::Clear => clear(app),
        Slash::Model(None) => {
            let s = &app.chat.settings;
            let m = format!(
                "**Model**\n- provider: {}\n- model: `{}`\n- endpoint: {}\n- images: {}\n- status: {}",
                provider_name(s.provider),
                if s.model.is_empty() { "(none)" } else { &s.model },
                s.base_url,
                if crate::ai::sees_images(s) { "yes" } else { "no (text only)" },
                if s.is_ready() {
                    "ready"
                } else {
                    "not connected (/connect)"
                }
            );
            note(app, m);
        }
        Slash::Model(Some(name)) => {
            app.chat.settings.model = name.clone();
            let saved = match app.chat.settings.save() {
                Ok(()) => "saved".to_string(),
                Err(e) => format!("not saved: {e}"),
            };
            note(app, format!("Model set to `{name}` ({saved})."));
        }
        Slash::Connect => setup_event(app, ctx, Event::Change),
        Slash::Capture => capture(app, ctx),
        Slash::Agents => {
            let mut m = match app.link.port() {
                Some(p) => format!("Ferro Link is on 127.0.0.1:{p}."),
                None => "Ferro Link is off (agents work on their own copy).".into(),
            };
            if app.console.agents.is_empty() {
                m.push_str(
                    "\nNo external agent has called Ferro Link yet. Type /connect to set one up.",
                );
            } else {
                let now = crate::app::now_ms();
                for a in &app.console.agents {
                    m.push_str(&format!(
                        "\n- **{}** {}: {} call(s), last `{}` {}",
                        a.name,
                        a.version,
                        a.calls,
                        a.last_tool,
                        view::ago(now, a.last_ms)
                    ));
                }
            }
            note(app, m);
        }
        Slash::Settings => app.chat.show_settings = true,
        Slash::Unknown(w) => app.chat.push(ChatLine::Error(format!(
            "Unknown command /{w}; type /help."
        ))),
    }
}

/// Clear the conversation (not while an answer is on its way: the worker
/// holds the conversation).
fn clear(app: &mut FerroApp) {
    if app.chat.busy {
        app.console.notice = Some("Wait for the answer (or Stop it) before clearing.".into());
        return;
    }
    app.chat.lines.clear();
    app.chat.streaming = None;
    app.chat.usage = (0, 0);
    if let Ok(mut h) = app.chat.history.try_lock() {
        h.clear();
    }
}

/// Send the input: a console command, or a message for the model.
fn submit(app: &mut FerroApp, ctx: &egui::Context) {
    let line = app.chat.input.trim().to_string();
    if line.is_empty() && app.chat.attachments.is_empty() {
        return;
    }
    if let Some(cmd) = parse_slash(&line) {
        app.console.history.push(&line);
        app.chat.input.clear();
        run_slash(app, ctx, cmd);
        return;
    }
    if app.chat.busy {
        app.console.notice = Some("Ferro AI is still answering; send when it is done.".into());
        return;
    }
    app.console.history.push(&line);
    app.console.notice = None;
    if !app.chat.settings.is_ready() {
        let m = match app.console.setup {
            Step::Done(Route::Claude) => "You connected Claude: type your request in Claude Code or Claude Desktop and its steps show here. To chat here instead, click the status at the top and choose Change AI.",
            Step::Done(Route::Codex) => "You connected ChatGPT: type your request in Codex and its steps show here. To chat here instead, click the status at the top and choose Change AI.",
            Step::Done(Route::Local) => "The local model is still starting; send again in a moment.",
            _ => "Connect an AI first: pick one of the choices above.",
        };
        app.chat.push(ChatLine::Error(m.into()));
        return;
    }
    let attachments = std::mem::take(&mut app.chat.attachments);
    if attachments.iter().any(Attachment::is_image) && !crate::ai::sees_images(&app.chat.settings) {
        app.console.notice = Some(format!(
            "{} may not see images; only the text was sent.",
            app.chat.settings.model
        ));
    }
    let cands = composer::mention_candidates(app.doc());
    let context = composer::mention_context(&line, &cands);
    let turn = attach::user_turn(&line, &attachments, context.as_deref());
    app.chat.input.clear();
    app.send_chat(ctx, line, attachments, turn);
}

/// Ask for a screenshot of the window, cropped to the viewport when it arrives.
fn capture(app: &mut FerroApp, ctx: &egui::Context) {
    let Some(rect) = app.viewport_rect else {
        app.console.notice = Some("Show the Viewport to capture it.".into());
        return;
    };
    let ppp = ctx.pixels_per_point();
    let (tx, repaint) = (app.console.jobs_tx.clone(), ctx.clone());
    app.console.pending += 1;
    ctx.request_screenshot(move |img| {
        let _ = tx.send(Job::Shot(img, rect, ppp));
        repaint.request_repaint();
    });
}

/// Apply finished background work.
fn poll_jobs(app: &mut FerroApp, ctx: &egui::Context) {
    let jobs: Vec<Job> = app.console.jobs_rx.try_iter().collect();
    for j in jobs {
        match j {
            Job::Attached(r) => {
                app.console.pending = app.console.pending.saturating_sub(1);
                match r.and_then(|a| attach::add(&mut app.chat.attachments, a)) {
                    Ok(()) => app.console.notice = None,
                    Err(m) => app.console.notice = Some(m),
                }
            }
            Job::Shot(img, rect, ppp) => {
                app.console.pending = app.console.pending.saturating_sub(1);
                let cropped = Arc::new(img.region(&rect, Some(ppp)));
                app.console.attach_image(ctx, "viewport.png", cropped);
            }
            Job::Detected(det) => {
                app.console.detecting = false;
                app.console.detected_at = Some(std::time::Instant::now());
                let found = match app.console.setup {
                    Step::Sub(Route::Codex, _) => det.codex_cli.is_some(),
                    _ => det.claude_cli.is_some(),
                };
                app.console.detected = Some(det);
                setup_event(app, ctx, Event::Detected(found));
            }
            Job::Registered(r) => {
                app.console.registering = false;
                app.console.health_checked = false;
                let ev = match r {
                    Ok(reg) => {
                        app.console.connect_note = Some((true, reg.note));
                        Event::Registered(Ok(reg.app))
                    }
                    Err(m) => {
                        app.console.connect_note = None;
                        Event::Registered(Err(m))
                    }
                };
                setup_event(app, ctx, ev);
            }
            Job::Health(det, h) => {
                if app.console.detected.is_none() {
                    app.console.detected = Some(det);
                }
                app.console.health = h;
            }
            Job::Restarted(r) => {
                app.console.restarting = false;
                app.console.connect_note = Some(match r {
                    Ok(()) => (
                        true,
                        format!(
                            "Claude Desktop restarted. Say \"{}\" there.",
                            connect::FIRST_PROMPT
                        ),
                    ),
                    Err(m) => (false, format!("Could not restart Claude Desktop: {m}")),
                });
            }
            Job::Probed(hw, models) => {
                app.console.hardware = Some(hw);
                app.console.ollama = models.and_then(|m| local_ai::server::pick_ollama_model(&m));
                let ev = setup::probed_event(&hw, app.console.ollama.clone(), None, &on_disk);
                setup_event(app, ctx, ev);
            }
            Job::Install(e) => setup_event(app, ctx, Event::Progress(e)),
            Job::Installed(Ok(_)) => setup_event(app, ctx, Event::Installed),
            Job::Installed(Err(local_ai::download::DownloadError::Cancelled)) => {
                let m = local_ai::download::DownloadError::Cancelled.to_string();
                setup_event(app, ctx, Event::Paused(m));
            }
            Job::Installed(Err(e @ local_ai::download::DownloadError::Network(_))) => {
                setup_event(app, ctx, Event::Paused(e.to_string()));
            }
            Job::Installed(Err(e)) => setup_event(app, ctx, Event::DownloadFailed(e.to_string())),
            Job::ServerUp(r) => {
                app.console.local_starting = false;
                let ok = match r {
                    Ok(server) => {
                        app.chat.settings.base_url = server.base_url();
                        app.console.local_server = Some(server);
                        Ok(())
                    }
                    Err(m) => Err(m),
                };
                if matches!(app.console.setup, Step::Local(setup::Local::Starting(_))) {
                    setup_event(app, ctx, Event::ServerUp(ok));
                } else if let Err(m) = ok {
                    app.console.setup =
                        Step::Local(setup::Local::Failed(format!("Local AI did not start: {m}")));
                }
            }
            Job::Tested(r) => setup_event(app, ctx, Event::Tested(r)),
        }
    }
}

/// Bytes of `m` already downloaded, bytes of runtime still to fetch, and
/// whether model and runtime are both installed.
fn on_disk(m: &'static local_ai::manifest::ModelEntry) -> (u64, u64, bool) {
    let Some(dir) = local_ai::models_dir() else {
        return (0, 0, false);
    };
    let rt = local_ai::manifest::this_runtime();
    let rt_bytes = match rt {
        Some(rt) if local_ai::server::installed_binary(&dir, rt).is_none() => rt.size_bytes,
        _ => 0,
    };
    let installed = rt.is_some_and(|rt| local_ai::installed(&dir, m, rt).is_some());
    let model = local_ai::model_path(&dir, m);
    (
        local_ai::download::resumable_bytes(&model),
        rt_bytes,
        installed,
    )
}

/// Apply a setup event and start the work it asks for.
fn setup_event(app: &mut FerroApp, ctx: &egui::Context, ev: Event) {
    let before = app.console.setup.clone();
    let after = setup::next(before.clone(), ev.clone());
    app.console.setup = after.clone();
    if after == Step::Choose && before != Step::Choose {
        app.console.scroll_top = true;
    }
    if before == Step::Choose && after != Step::Choose {
        app.console.scroll_bottom = true;
    }
    let spawn = |app: &FerroApp, f: Box<dyn FnOnce() -> Job + Send>| {
        let (tx, repaint) = (app.console.jobs_tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(f());
            repaint.request_repaint();
        });
    };
    match (&ev, &after) {
        (Event::Back, Step::Choose) | (Event::Change, Step::Choose) => {
            app.console.connect_note = None;
            if !matches!(before, Step::Done(_)) {
                restore_settings(app);
            }
        }
        (Event::Pick(Route::Claude | Route::Codex), Step::Sub(..)) => {
            app.console.connect_note = None;
            detect_agents(app, ctx);
        }
        (Event::Register(which) | Event::Repair(which), Step::Sub(_, setup::Sub::Registering)) => {
            let (which, det) = (*which, app.console.detected.clone().unwrap_or_default());
            app.console.registering = true;
            app.console.connect_note = None;
            spawn(
                app,
                Box::new(move || {
                    Job::Registered(connect::register(which, &det, &connect::mcp_server_path()))
                }),
            );
        }
        (Event::Registered(Ok(_)), Step::Sub(r, _)) => {
            app.chat.settings.route = Some(*r);
            save_settings(app);
        }
        (Event::Pick(Route::Local), Step::Local(setup::Local::Probing)) => {
            spawn(
                app,
                Box::new(|| {
                    let dir = local_ai::models_dir().unwrap_or_default();
                    Job::Probed(
                        local_ai::probe::probe(&dir),
                        local_ai::server::detect_ollama(),
                    )
                }),
            );
        }
        (Event::Download, Step::Local(setup::Local::Downloading { model, .. })) => {
            let (Some(dir), Some(rt), Some(m)) = (
                local_ai::models_dir(),
                local_ai::manifest::this_runtime(),
                local_ai::manifest::model(model),
            ) else {
                app.console.setup = setup::next(
                    app.console.setup.clone(),
                    Event::DownloadFailed(
                        "Local AI is not available for this computer yet.".into(),
                    ),
                );
                return;
            };
            let cancel = app.console.install_cancel.clone();
            cancel.store(false, Ordering::Relaxed);
            let (tx, repaint) = (app.console.jobs_tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let free = local_ai::probe::free_space(&dir)
                    .or_else(|| dir.parent().and_then(local_ai::probe::free_space));
                let mut last = std::time::Instant::now();
                let r = local_ai::install(&dir, m, rt, free, &mut |e| {
                    let urgent = !matches!(e, InstallEvent::Bytes { .. });
                    if urgent || last.elapsed().as_millis() > 150 {
                        last = std::time::Instant::now();
                        let _ = tx.send(Job::Install(e));
                        repaint.request_repaint();
                    }
                    !cancel.load(Ordering::Relaxed)
                });
                let _ = tx.send(Job::Installed(r));
                repaint.request_repaint();
            });
        }
        (Event::Pause, _) => app.console.install_cancel.store(true, Ordering::Relaxed),
        (_, Step::Local(setup::Local::Starting(model)))
            if !matches!(before, Step::Local(setup::Local::Starting(_))) =>
        {
            start_local_server(app, ctx, model);
        }
        (Event::ServerUp(Ok(())), Step::Local(setup::Local::Testing(_))) => {
            let mut cfg = AiSettings::local(
                app.console
                    .local_server
                    .as_ref()
                    .map_or("", |s| s.model_id.as_str()),
            );
            cfg.base_url = app.chat.settings.base_url.clone();
            app.chat.settings = cfg.clone();
            spawn(
                app,
                Box::new(move || Job::Tested(crate::ai::ping(&cfg, &crate::ai::http_post))),
            );
        }
        (Event::UseOllama(m), Step::Local(setup::Local::Testing(_))) => {
            let cfg = AiSettings::ollama(m);
            app.chat.settings = cfg.clone();
            spawn(
                app,
                Box::new(move || Job::Tested(crate::ai::ping(&cfg, &crate::ai::http_post))),
            );
        }
        (Event::TestKey, Step::ApiKey(setup::KeyForm::Testing)) => {
            let mut cfg = app.chat.settings.clone();
            cfg.route = Some(Route::ApiKey);
            cfg.local_model.clear();
            app.chat.settings = cfg.clone();
            spawn(
                app,
                Box::new(move || Job::Tested(crate::ai::ping(&cfg, &crate::ai::http_post))),
            );
        }
        (Event::Tested(Ok(_)) | Event::AgentSeen(_), Step::Done(r)) => {
            if matches!(r, Route::ApiKey | Route::Local | Route::Ollama) {
                app.chat.settings.route = Some(*r);
                save_settings(app);
            }
            if *r != Route::Local {
                app.console.local_server = None;
            }
            let (label, _) =
                setup::pill(&after, &app.chat.settings, true, app.console.agents.len());
            let m = match r {
                Route::Claude => "**Claude is connected.** Your requests in Claude now work on this model; its steps show here.".to_string(),
                Route::Codex => "**ChatGPT is connected.** Your requests in Codex now work on this model; its steps show here.".to_string(),
                _ => format!(
                    "**Connected: {label}.** Ask me to model something, e.g. \"Tạo tường 5 m\" or \"Add a level 3.3 m above the top one\"."
                ),
            };
            app.chat.push(ChatLine::Note(m));
        }
        _ => {}
    }
}

/// Check Ferro's entry in every agent app in the background: the panel
/// shows a broken one as "needs repair". A test run with the user's real
/// `HOME` leaves the user's agent apps alone.
fn check_health(app: &mut FerroApp, ctx: &egui::Context) {
    app.console.health_checked = true;
    if connect::registration_refusal(&connect::run_facts()).is_some() {
        return;
    }
    let (tx, repaint) = (app.console.jobs_tx.clone(), ctx.clone());
    std::thread::spawn(move || {
        let det = connect::detect();
        let h = connect::check_health(&det);
        let _ = tx.send(Job::Health(det, h));
        repaint.request_repaint();
    });
}

/// Look for the agent apps in the background (once at a time).
fn detect_agents(app: &mut FerroApp, ctx: &egui::Context) {
    if app.console.detecting {
        return;
    }
    app.console.detecting = true;
    let (tx, repaint) = (app.console.jobs_tx.clone(), ctx.clone());
    std::thread::spawn(move || {
        let _ = tx.send(Job::Detected(connect::detect()));
        repaint.request_repaint();
    });
}

/// While the agent app is missing, look again every few seconds so an
/// install is noticed without a click.
fn poll_missing_agent(app: &mut FerroApp, ctx: &egui::Context) {
    if !matches!(app.console.setup, Step::Sub(_, setup::Sub::Missing)) {
        return;
    }
    let every = std::time::Duration::from_secs(3);
    if app.console.detected_at.is_none_or(|t| t.elapsed() >= every) {
        detect_agents(app, ctx);
    }
    ctx.request_repaint_after(every);
}

/// Start the local model server for `model_id` in the background.
fn start_local_server(app: &mut FerroApp, ctx: &egui::Context, model_id: &str) {
    if app.console.local_starting {
        return;
    }
    let (Some(dir), Some(rt), Some(m)) = (
        local_ai::models_dir(),
        local_ai::manifest::this_runtime(),
        local_ai::manifest::model(model_id),
    ) else {
        let _ = app.console.jobs_tx.send(Job::ServerUp(Err(
            "Local AI is not available for this computer yet.".into(),
        )));
        return;
    };
    let Some(inst) = local_ai::installed(&dir, m, rt) else {
        let _ = app.console.jobs_tx.send(Job::ServerUp(Err(
            "the local model is not downloaded".into()
        )));
        return;
    };
    app.console.local_starting = true;
    app.console.local_server = None;
    let (tx, repaint, id) = (app.console.jobs_tx.clone(), ctx.clone(), m.id.to_string());
    std::thread::spawn(move || {
        let log = dir.join("llama-server.log");
        let r = local_ai::server::start(
            &inst.binary,
            &inst.model,
            &id,
            &log,
            std::time::Duration::from_secs(180),
        );
        let _ = tx.send(Job::ServerUp(r));
        repaint.request_repaint();
    });
}

/// Keep a connected local model's server running while the panel shows.
fn ensure_local_server(app: &mut FerroApp, ctx: &egui::Context) {
    if app.console.setup != Step::Done(Route::Local) || app.console.local_starting {
        return;
    }
    if let Some(s) = app.console.local_server.as_mut() {
        if s.alive() {
            return;
        }
        app.console.local_server = None;
        app.chat.settings.base_url.clear();
    }
    let id = app.chat.settings.local_model.clone();
    if local_ai::manifest::model(&id).is_some() {
        start_local_server(app, ctx, &id);
    }
}

/// Saved settings back in place (with the local server's URL if one runs).
fn restore_settings(app: &mut FerroApp) {
    app.chat.settings = AiSettings::load();
    if app.chat.settings.route == Some(Route::Local) {
        if let Some(s) = &app.console.local_server {
            app.chat.settings.base_url = s.base_url();
        }
    }
}

fn save_settings(app: &mut FerroApp) {
    let mut s = app.chat.settings.clone();
    if s.route == Some(Route::Local) {
        s.base_url.clear();
    }
    if let Err(e) = s.save() {
        app.console.notice = Some(format!("Settings not saved: {e}"));
    }
}

fn run_action(app: &mut FerroApp, ctx: &egui::Context, a: Request) {
    match a {
        Request::Submit => submit(app, ctx),
        Request::Clear => clear(app),
        Request::Retry => app.retry_chat(ctx),
        Request::Stop => app
            .chat
            .cancel
            .store(true, std::sync::atomic::Ordering::Relaxed),
        Request::Accept => {
            if let Some(p) = &app.proposal {
                let m = format!("Accepted {} change(s) from {}.", p.steps, p.agent);
                app.accept_proposal();
                if app.proposal.is_none() {
                    app.chat.push(ChatLine::Note(m));
                }
            }
        }
        Request::Reject => {
            if let Some(p) = &app.proposal {
                let m = format!("Rejected the proposal from {}.", p.agent);
                app.reject_proposal();
                if app.proposal.is_none() {
                    app.chat.push(ChatLine::Note(m));
                }
            }
        }
        Request::PickFiles => {
            let files = rfd::FileDialog::new()
                .add_filter(
                    "Images and text",
                    &["png", "jpg", "jpeg", "txt", "md", "csv", "json"],
                )
                .add_filter("All files", &["*"])
                .pick_files()
                .unwrap_or_default();
            for f in files {
                app.console.attach_path(ctx, f);
            }
        }
        Request::Capture => capture(app, ctx),
        Request::Suggest(s) => {
            app.chat.input = s;
            if app.chat.settings.is_ready() && !app.chat.busy {
                submit(app, ctx);
            } else {
                app.console.focus_input = true;
            }
        }
        Request::ShowElement(id) => {
            if let Some(bb) = app.doc().get(id).map(|e| e.bounding_box()) {
                *app.interaction.selection_mut() = std::iter::once(id).collect();
                if bb.is_some() {
                    app.camera.zoom_extents(bb);
                }
            }
        }
        Request::Setup(ev) => setup_event(app, ctx, ev),
        Request::LocalModel(id) => {
            if let (Some(hw), Some(m)) = (app.console.hardware, local_ai::manifest::model(id)) {
                let ev = setup::probed_event(&hw, app.console.ollama.clone(), Some(m), &on_disk);
                setup_event(app, ctx, ev);
            }
        }
        Request::RestartDesktop => {
            let Some(path) = app
                .console
                .detected
                .as_ref()
                .and_then(|d| d.desktop_app.clone())
            else {
                return;
            };
            if app.console.restarting {
                return;
            }
            app.console.restarting = true;
            let (tx, repaint) = (app.console.jobs_tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Job::Restarted(connect::restart_desktop(&path)));
                repaint.request_repaint();
            });
        }
    }
}

// ------------------------------------------------------------ drawing

/// Draw the AI Console panel into `ui` (the AI Console dock tab).
pub fn ai_console(app: &mut FerroApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    if !app.console.setup_loaded {
        app.console.setup_loaded = true;
        app.console.setup = Step::initial(&app.chat.settings);
    }
    poll_jobs(app, &ctx);
    ensure_local_server(app, &ctx);
    poll_missing_agent(app, &ctx);
    let seen = app
        .console
        .agents
        .iter()
        .map(|a| Event::AgentSeen(a.name.clone()))
        .find(|ev| setup::next(app.console.setup.clone(), ev.clone()) != app.console.setup);
    if let Some(ev) = seen {
        setup_event(app, &ctx, ev);
    }
    if !app.console.health_checked {
        check_health(app, &ctx);
    }
    let t = theme::of(ui);
    let panel = ui.max_rect();
    let mut actions: Vec<Request> = Vec::new();

    egui::Panel::top("ai_console_header")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.surface)
                .inner_margin(egui::Margin::symmetric(8, 5)),
        )
        .show(ui, |ui| header(app, ui, &mut actions));

    egui::Panel::bottom("ai_console_composer")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(t.bg)
                .inner_margin(egui::Margin::symmetric(10, 8)),
        )
        .show(ui, |ui| composer::composer(app, ui, &mut actions));

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(t.bg)
                .inner_margin(egui::Margin::symmetric(10, 4)),
        )
        .show(ui, |ui| view::scrollback(app, ui, &mut actions));

    files_and_paste(app, ui, panel);
    for a in actions {
        run_action(app, &ctx, a);
    }
}

/// Dropped files over the panel and images pasted into the input.
fn files_and_paste(app: &mut FerroApp, ui: &mut egui::Ui, panel: egui::Rect) {
    let ctx = ui.ctx().clone();
    let over = ctx
        .input(|i| i.pointer.latest_pos())
        .is_some_and(|p| panel.contains(p));
    let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
    if hovering && over {
        let t = theme::of(ui);
        let p = ui.painter_at(panel);
        p.rect_filled(panel.shrink(4.0), 12.0, t.bg.gamma_multiply(0.85));
        p.rect_stroke(
            panel.shrink(6.0),
            12.0,
            Stroke::new(2.0, t.primary),
            egui::StrokeKind::Inside,
        );
        p.text(
            panel.center(),
            egui::Align2::CENTER_CENTER,
            "Drop images or text files to attach",
            egui::FontId::proportional(14.0),
            t.primary_deep,
        );
    }
    if over {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .filter(|p| !p.as_os_str().is_empty())
                .filter(|p| !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")))
                .collect()
        });
        for p in dropped {
            app.console.attach_path(&ctx, p);
        }
    }
    let focused = ctx.memory(|m| m.has_focus(egui::Id::unique("ai_console_input")));
    if focused {
        let images: Vec<Arc<ColorImage>> = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::PasteImage(img) => Some(img.clone()),
                    _ => None,
                })
                .collect()
        });
        for img in images {
            app.console.attach_image(&ctx, "pasted.png", img);
        }
    }
}

fn header(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        crate::logo::paint_logo(ui, 18.0);
        ui.label(RichText::new("Ferro AI").color(t.text));
        status_pill(app, ui, actions);
        let (inp, out) = app.chat.usage;
        if inp + out > 0 {
            ui.label(
                RichText::new(format!("{} tokens", inp + out))
                    .small()
                    .color(t.text_weak),
            )
            .on_hover_text(format!("This conversation: {inp} in, {out} out"));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let clear = ui
                .add_enabled(
                    !app.chat.busy && !app.chat.lines.is_empty(),
                    egui::Button::new(RichText::new("New chat").size(11.0).color(t.primary))
                        .frame(false),
                )
                .on_hover_text("Clear the conversation (/clear)");
            if view::tag(ui, &clear, "New chat").clicked() {
                actions.push(Request::Clear);
            }
        });
    });
}

/// The connection status as a pill; a click opens Change AI, the
/// advanced settings and how agent changes apply.
fn status_pill(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    let running = app.console.local_server.is_some();
    let (label, connected) = setup::pill(
        &app.console.setup,
        &app.chat.settings,
        running,
        app.console.agents.len(),
    );
    let dot = if app.chat.busy {
        t.accent
    } else if connected {
        t.primary
    } else {
        t.line
    };
    let text = RichText::new(format!("● {label}")).size(11.0).color(t.text);
    let button = egui::Button::new(text)
        .fill(t.primary_tint)
        .stroke(Stroke::new(1.0, dot))
        .corner_radius(10.0);
    let resp = ui
        .add(button)
        .on_hover_text("Connected AI: click to change");
    egui::Popup::menu(&resp)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClick)
        .show(|ui| {
            ui.set_min_width(200.0);
            if ui.button("Change AI…").clicked() {
                actions.push(Request::Setup(Event::Change));
            }
            ui.separator();
            ui.label(RichText::new("Agent changes").small().color(t.text_weak));
            let propose = app.autonomy == crate::app::Autonomy::Propose;
            if ui
                .radio(propose, "Wait for my review")
                .on_hover_text("Changes arrive as a proposal you accept or reject")
                .clicked()
            {
                app.autonomy = crate::app::Autonomy::Propose;
            }
            if ui
                .radio(!propose, "Apply directly")
                .on_hover_text("Each change applies at once and is one undo step")
                .clicked()
            {
                app.autonomy = crate::app::Autonomy::Apply;
            }
            ui.separator();
            if ui.button("Advanced settings…").clicked() {
                app.chat.show_settings = true;
            }
            if ui.button("Manual MCP setup…").clicked() {
                app.show_agents = true;
            }
        });
}

/// The advanced AI settings window (provider, model, endpoint, key), shown
/// while `app.chat.show_settings`.
pub fn chat_settings_window(app: &mut FerroApp, ctx: &egui::Context) {
    let mut show = app.chat.show_settings;
    crate::ui::windows::centred(egui::Window::new("AI settings (advanced)"), ctx)
        .open(&mut show)
        .resizable(false)
        .show(ctx, |ui| {
            let s = &mut app.chat.settings;
            ui.horizontal(|ui| {
                ui.label("Start from:");
                if ui.button("Anthropic").clicked() {
                    *s = AiSettings {
                        api_key: s.api_key.clone(),
                        route: Some(Route::ApiKey),
                        ..AiSettings::default()
                    };
                }
                if ui.button("OpenAI").clicked() {
                    *s = AiSettings {
                        provider: Provider::OpenaiCompatible,
                        model: "gpt-5".into(),
                        base_url: "https://api.openai.com/v1".into(),
                        route: Some(Route::ApiKey),
                        ..AiSettings::default()
                    };
                }
                if ui.button("Ollama").clicked() {
                    *s = AiSettings::ollama("qwen3.5:9b");
                }
            });
            egui::Grid::new("ai_settings")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("Provider");
                    egui::ComboBox::from_id_salt("provider")
                        .selected_text(provider_name(s.provider))
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut s.provider, Provider::Anthropic, "Anthropic");
                            ui.selectable_value(
                                &mut s.provider,
                                Provider::OpenaiCompatible,
                                "OpenAI-compatible",
                            );
                        });
                    ui.end_row();
                    ui.label("Model");
                    ui.text_edit_singleline(&mut s.model);
                    ui.end_row();
                    ui.label("Endpoint");
                    ui.text_edit_singleline(&mut s.base_url);
                    ui.end_row();
                    ui.label("API key");
                    ui.add(egui::TextEdit::singleline(&mut s.api_key).password(true));
                    ui.end_row();
                });
            ui.label(
                RichText::new(
                    "The key is stored in plain text in ~/.ferro/settings.json on this computer. The guided setup in the AI Console (status pill → Change AI) is the easier way.",
                )
                .small()
                .italics(),
            );
            if ui.button("Save").clicked() {
                app.chat.settings_note = match app.chat.settings.save() {
                    Ok(()) => "Saved.".into(),
                    Err(e) => format!("Could not save: {e}"),
                };
                app.console.setup = Step::initial(&app.chat.settings);
            }
            if !app.chat.settings_note.is_empty() {
                ui.label(&app.chat.settings_note);
            }
        });
    app.chat.show_settings = show;
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ai::ChatEvent;
    use crate::app::ToolStatus;
    use eframe::egui::{Key, Modifiers};
    use serde_json::{json, Value};

    #[test]
    fn agents_are_noted_but_not_the_chat() {
        let mut c = ConsoleState::default();
        let info = |name: &str| AgentInfo {
            name: name.into(),
            version: "1".into(),
        };
        c.note_agent(Some(&info("Claude Code")), "create_wall", true, 10);
        c.note_agent(Some(&info("Claude Code")), "get_selection", false, 20);
        c.note_agent(Some(&info(CHAT_AGENT)), "create_wall", true, 30);
        c.note_agent(None, "link_status", true, 40);
        assert_eq!(c.agents.len(), 2);
        assert_eq!(c.agents[0].calls, 2);
        assert_eq!(c.agents[0].last_tool, "get_selection");
        assert_eq!(c.agents[0].last_ms, 20);
        assert_eq!(c.agents[1].name, "agent");
        assert_eq!(c.activity.len(), 3);
        assert!(!c.activity[1].ok);
        for i in 0..(MAX_ACTIVITY + 5) {
            c.note_agent(None, "x", true, i as u64);
        }
        assert_eq!(c.activity.len(), MAX_ACTIVITY);
    }

    /// Every glyph the panel prints exists in the built-in fonts (no tofu
    /// boxes). User and model text in other scripts (the Vietnamese
    /// suggestions) comes from the system font fallback (`system_fonts`).
    #[test]
    fn panel_glyphs_exist() {
        let ctx = egui::Context::default();
        crate::theme::install(&ctx);
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let proportional = format!("•·…×{}", composer::HELP);
        let missing: Vec<char> = ctx.fonts_mut(|f| {
            let mut m: Vec<char> = proportional
                .chars()
                .filter(|c| !c.is_whitespace())
                .filter(|c| !f.has_glyph(&egui::FontId::proportional(13.0), *c))
                .collect();
            m.extend(
                "▸▾"
                    .chars()
                    .filter(|c| !f.has_glyph(&egui::FontId::monospace(13.0), *c)),
            );
            m
        });
        assert!(missing.is_empty(), "missing glyphs: {missing:?}");
    }

    #[test]
    fn streamed_events_build_lines() {
        let mut chat = crate::app::Chat::new(AiSettings::default());
        chat.busy = true;
        for e in [
            ChatEvent::Delta("Hel".into()),
            ChatEvent::Delta("lo".into()),
            ChatEvent::Assistant("Hello.".into()),
            ChatEvent::ToolStart {
                name: "create_wall".into(),
                args: json!({}),
            },
            ChatEvent::Tool {
                name: "create_wall".into(),
                ok: true,
                args: json!({}),
                result: json!({"element": 1}),
            },
            ChatEvent::ToolStart {
                name: "list_elements".into(),
                args: json!({}),
            },
            ChatEvent::Usage {
                input: 5,
                output: 6,
            },
            ChatEvent::Done,
        ] {
            chat.apply(e);
        }
        let lines: Vec<&ChatLine> = chat.lines.iter().map(|e| &e.line).collect();
        assert_eq!(lines.len(), 3);
        assert!(matches!(lines[0], ChatLine::Assistant(t) if t == "Hello."));
        assert!(matches!(
            lines[1],
            ChatLine::Tool {
                status: ToolStatus::Ok,
                ..
            }
        ));
        // A tool still running when the turn ends is marked failed.
        assert!(matches!(
            lines[2],
            ChatLine::Tool {
                status: ToolStatus::Failed,
                ..
            }
        ));
        assert_eq!(chat.usage, (5, 6));
        assert!(!chat.busy);
    }

    /// Draws the panel headless with every line kind, an open proposal, an
    /// expanded step and commands typed in the composer. Ignored like
    /// `ui_smoke` (starts Ferro Link, sets `FERRO_HOME`):
    /// `cargo test -p ferro-app ai_console_smoke -- --ignored`.
    #[test]
    #[ignore]
    fn ai_console_smoke() {
        let home = std::env::temp_dir().join(format!("ferro-ai-console-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        let png = {
            let img = ColorImage::new([4, 4], vec![egui::Color32::from_rgb(9, 90, 9); 16]);
            Attachment::from_color_image("a.png", &img).ok()
        };
        app.chat.push(ChatLine::User {
            text: "draw a wall".into(),
            attachments: png.into_iter().collect(),
            turn: crate::ai::UserTurn::text("draw a wall"),
            mark: 0,
        });
        for line in [
            ChatLine::Assistant("Drawing a **5 m** wall:\n- start `0,0`\n```json\n{}\n```".into()),
            ChatLine::Tool {
                name: "create_wall".into(),
                status: ToolStatus::Ok,
                args: json!({"start": [0, 0], "end": [5000, 0]}),
                result: Value::String("{\"created\":[1]}".into()),
            },
            ChatLine::Tool {
                name: "set_wall".into(),
                status: ToolStatus::Failed,
                args: Value::Null,
                result: json!({"error": "no wall"}),
            },
            ChatLine::Error("rate limited".into()),
            ChatLine::Note("note".into()),
        ] {
            app.chat.push(line);
        }
        app.proposal = Some(crate::app::Proposal {
            agent: "Ferro chat".into(),
            steps: 2,
            targets: Vec::new(),
        });
        app.console.note_agent(
            Some(&AgentInfo {
                name: "Claude Code".into(),
                version: "2".into(),
            }),
            "create_wall",
            true,
            crate::app::now_ms(),
        );
        app.console.setup_loaded = true;
        app.console.setup = Step::Sub(Route::Claude, setup::Sub::Found);
        app.console.focus_input = true;
        let frame = |app: &mut FerroApp, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 700.0),
                )),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| ai_console(app, ui));
            out.textures_delta.clear();
        };
        frame(&mut app, vec![]);
        frame(&mut app, vec![]);
        // Every setup step draws.
        let plan = setup::Plan {
            model: crate::local_ai::manifest::QWEN35_9B.id,
            warning: Some("slow".into()),
            ollama: Some("qwen3.5:4b".into()),
            need: 6_000_000_000,
            free: Some(1),
            resumable: 10,
            installed: false,
        };
        for st in [
            Step::Choose,
            Step::Sub(Route::Codex, setup::Sub::Missing),
            Step::Sub(Route::Claude, setup::Sub::Registering),
            Step::Sub(Route::Claude, setup::Sub::Detecting),
            Step::Sub(Route::Claude, setup::Sub::Missing),
            Step::Sub(
                Route::Claude,
                setup::Sub::Waiting(connect::AgentApp::ClaudeCode),
            ),
            Step::Sub(
                Route::Claude,
                setup::Sub::Waiting(connect::AgentApp::ClaudeDesktop),
            ),
            Step::Sub(Route::Claude, setup::Sub::Failed("x".into())),
            Step::Local(setup::Local::Probing),
            Step::Local(setup::Local::Plan(plan)),
            Step::Local(setup::Local::TooWeak {
                why: "weak".into(),
                ollama: None,
            }),
            Step::Local(setup::Local::Downloading {
                model: "qwen3.5-4b-q4km",
                what: "model",
                done: 1,
                total: 4,
            }),
            Step::Local(setup::Local::Verifying("qwen3.5-4b-q4km")),
            Step::Local(setup::Local::Paused {
                model: "qwen3.5-4b-q4km",
                message: "Paused.".into(),
            }),
            Step::Local(setup::Local::Starting("qwen3.5-4b-q4km")),
            Step::Local(setup::Local::Testing(Route::Local)),
            Step::Local(setup::Local::Failed("bad".into())),
            Step::ApiKey(setup::KeyForm::Enter),
            Step::ApiKey(setup::KeyForm::Failed("invalid".into())),
            Step::ApiKey(setup::KeyForm::Testing),
        ] {
            app.console.setup = st;
            frame(&mut app, vec![]);
        }
        app.console.setup = Step::Done(Route::Claude);
        let key = |k: Key| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        // "/he" opens the popup; Enter runs /help.
        frame(&mut app, vec![egui::Event::Text("/he".into())]);
        assert_eq!(app.chat.input, "/he");
        frame(&mut app, vec![key(Key::Enter)]);
        frame(&mut app, vec![]);
        assert!(app.chat.input.is_empty(), "{}", app.chat.input);
        assert!(
            matches!(app.chat.lines.last().map(|e| &e.line), Some(ChatLine::Note(n)) if n.contains("Commands"))
        );
        // ↑ recalls it, Esc clears.
        frame(&mut app, vec![key(Key::ArrowUp)]);
        assert_eq!(app.chat.input, "/help");
        frame(&mut app, vec![key(Key::Escape)]);
        frame(&mut app, vec![key(Key::Escape)]);
        assert!(app.chat.input.is_empty());
        // A message without a model asks to connect.
        app.chat.settings.api_key.clear();
        app.console.focus_input = true;
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("Tạo tường 5 m".into())]);
        frame(&mut app, vec![key(Key::Enter)]);
        assert!(matches!(
            app.chat.lines.last().map(|e| &e.line),
            Some(ChatLine::Error(_))
        ));
        assert_eq!(
            app.chat.input, "Tạo tường 5 m",
            "the text waits for a model"
        );
        // /agents and /clear.
        app.chat.input.clear();
        app.console.focus_input = true;
        frame(&mut app, vec![]);
        frame(&mut app, vec![egui::Event::Text("/agents ".into())]);
        frame(&mut app, vec![key(Key::Enter)]);
        assert!(
            matches!(app.chat.lines.last().map(|e| &e.line), Some(ChatLine::Note(n)) if n.contains("Claude Code"))
        );
        frame(&mut app, vec![egui::Event::Text("/clear ".into())]);
        frame(&mut app, vec![key(Key::Enter)]);
        assert!(app.chat.lines.is_empty());
        frame(&mut app, vec![]);
    }

    /// The one-click Claude Code connection through the panel's own code,
    /// against the real `claude` CLI, started the way the Finder starts an
    /// app: `PATH=/usr/bin:/bin`, so `claude` is only found in the user's
    /// install folders. Needs `FERRO_E2E_HOME`: a scratch home whose
    /// `.local/bin/claude` links to a real Claude Code (its `~/.claude.json`
    /// is written there, not in the real home), and a built `ferro-mcp`
    /// (`cargo build -p ferro-mcp`). Skips without it:
    /// `FERRO_E2E_HOME=… cargo test -p ferro-app one_click_claude_code -- --ignored`.
    #[cfg(unix)]
    #[test]
    #[ignore]
    fn one_click_claude_code_end_to_end() {
        let Some(home) = std::env::var_os("FERRO_E2E_HOME").map(PathBuf::from) else {
            eprintln!("FERRO_E2E_HOME is not set: skipped");
            return;
        };
        // ferro-mcp is looked for next to the running binary (here deps/).
        let exe = std::env::current_exe().unwrap();
        let deps = exe.parent().unwrap();
        let mcp = deps.join("ferro-mcp");
        let built = deps.parent().unwrap().join("ferro-mcp");
        assert!(built.is_file(), "build ferro-mcp first");
        let _ = std::fs::remove_file(&mcp);
        std::os::unix::fs::symlink(&built, &mcp).unwrap();
        std::env::set_var("HOME", &home);
        std::env::set_var("FERRO_HOME", home.join("fh"));
        std::env::set_var("PATH", "/usr/bin:/bin");
        std::env::set_var("SHELL", "/bin/sh");
        let _ = std::process::Command::new(home.join(".local/bin/claude"))
            .args(["mcp", "remove", "--scope", "user", "ferro"])
            .output();
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        app.console.setup_loaded = true;
        let frame = |app: &mut FerroApp| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(420.0, 700.0),
                )),
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| ai_console(app, ui));
            out.textures_delta.clear();
        };
        let wait = |app: &mut FerroApp, done: &dyn Fn(&Step) -> bool| {
            let t = std::time::Instant::now();
            while !done(&app.console.setup) && t.elapsed().as_secs() < 120 {
                frame(app);
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
        };
        setup_event(&mut app, &ctx, Event::Pick(Route::Claude));
        wait(&mut app, &|s| {
            !matches!(s, Step::Sub(_, setup::Sub::Detecting))
        });
        assert_eq!(
            app.console.setup,
            Step::Sub(Route::Claude, setup::Sub::Found)
        );
        let cli = app
            .console
            .detected
            .as_ref()
            .and_then(|d| d.claude_cli.clone());
        assert_eq!(cli, Some(home.join(".local/bin/claude")));
        run_action(
            &mut app,
            &ctx,
            Request::Setup(Event::Register(connect::AgentApp::ClaudeCode)),
        );
        wait(&mut app, &|s| !s.busy());
        let note = app.console.connect_note.clone();
        eprintln!("step: {:?}\nnote: {note:?}", app.console.setup);
        assert_eq!(
            app.console.setup,
            Step::Sub(
                Route::Claude,
                setup::Sub::Waiting(connect::AgentApp::ClaudeCode)
            )
        );
        let note = note.map(|n| n.1).unwrap_or_default();
        assert!(note.contains("Claude Code lists Ferro"), "{note}");
        assert!(note.contains("Ferro Link answers"), "{note}");
        // Registered with FERRO_HOME so it reaches this window.
        let out = std::process::Command::new(home.join(".local/bin/claude"))
            .args(["mcp", "get", "ferro"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        eprintln!("{text}");
        assert!(text.contains("FERRO_HOME="), "{text}");
        assert!(text.contains("Connected"), "{text}");
        // Clicking again replaces the entry instead of failing.
        setup_event(&mut app, &ctx, Event::Back);
        setup_event(&mut app, &ctx, Event::Pick(Route::Claude));
        wait(&mut app, &|s| {
            !matches!(s, Step::Sub(_, setup::Sub::Detecting))
        });
        run_action(
            &mut app,
            &ctx,
            Request::Setup(Event::Register(connect::AgentApp::ClaudeCode)),
        );
        wait(&mut app, &|s| !s.busy());
        assert!(matches!(
            app.console.setup,
            Step::Sub(_, setup::Sub::Waiting(_))
        ));
        let _ = std::fs::remove_file(&mcp);
    }
}
