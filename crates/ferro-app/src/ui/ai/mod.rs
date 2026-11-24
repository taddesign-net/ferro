//! The AI Console (glossary, ADR 0010 §9 and its second amendment): the
//! dock panel for chatting with agents. It is a chat: the user's messages
//! on the right, Ferro AI's answers on the left (Markdown, streamed), tool
//! calls as steps with links to the elements they touched, the open
//! proposal with *Accept* / *Reject*, and a composer with attachments,
//! `/` commands and `@` mentions.
//!
//! The in-app chat uses the backend in `app.rs` (`send_chat`, `poll_chat`)
//! with the user's own API key or a local model; its tool calls go through
//! Ferro Link like any agent's. *Connect your AI* registers Ferro's MCP
//! server in Claude Code, Claude Desktop or the Codex CLI so the user can
//! chat there with their own subscription; those agents show under
//! *Connected agents* with their live tool calls.

pub mod attach;
pub mod composer;
pub mod connect;
pub mod markdown;
pub mod view;

use crate::ai::{AiSettings, Provider};
use crate::app::{ChatLine, FerroApp};
use crate::theme;
use crate::ui::icons::{self, Icon};
use attach::Attachment;
use composer::{parse_slash, InputHistory, Slash};
use connect::{AgentApp, Detected};
use eframe::egui::{self, ColorImage, RichText, Stroke};
use ferro_core::ElementId;
use ferro_tools::link::AgentInfo;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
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
    /// An MCP registration finished.
    Registered(AgentApp, Result<String, String>),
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
    /// Show *Connect your AI* (also shown on first run).
    pub show_connect: bool,
    /// The *Connect your AI* choice opened.
    pub connect_open: Option<AgentApp>,
    /// Agent apps found on this computer (looked up when the card shows).
    pub detected: Option<Detected>,
    /// Outcome of the last registration: success and message.
    pub connect_note: Option<(bool, String)>,
    /// Claude Desktop config shown before writing: path and new text.
    pub desktop_preview: Option<(PathBuf, String)>,
    /// A registration command is running.
    pub registering: bool,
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
            show_connect: false,
            connect_open: None,
            detected: None,
            connect_note: None,
            desktop_preview: None,
            registering: false,
            popup_sel: 0,
            popup_dismissed: None,
            cursor: None,
            pending: 0,
            notice: None,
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
        if name == CHAT_AGENT {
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
    Detect,
    Register(AgentApp),
    PreviewDesktop,
    WriteDesktop,
    CancelDesktop,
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
                    "not connected (/connect or /settings)"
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
        Slash::Connect => app.console.show_connect = true,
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
        app.chat.push(ChatLine::Error(
            "No model connected. Type /connect to use your Claude or ChatGPT subscription, or add an API key or a local model in /settings.".into(),
        ));
        app.console.show_connect = true;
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
            Job::Registered(which, r) => {
                app.console.registering = false;
                app.console.connect_note = Some(match r {
                    Ok(m) => (
                        true,
                        format!(
                            "Ferro was added to {}. Open it and ask, e.g. \"draw a 5 m wall in Ferro\"; its tool calls show under Connected agents. {m}",
                            which.label()
                        ),
                    ),
                    Err(m) => (false, format!("{}: {m}", which.label())),
                });
            }
        }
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
                app.selection = std::iter::once(id).collect();
                if bb.is_some() {
                    app.camera.zoom_extents(bb);
                }
            }
        }
        Request::Detect => app.console.detected = Some(connect::detect()),
        Request::Register(which) => {
            let det = app.console.detected.clone().unwrap_or_default();
            let mcp = connect::mcp_server_path();
            let call = match which {
                AgentApp::Codex => det.codex_cli.map(|c| connect::codex_add(&c, &mcp)),
                _ => det.claude_cli.map(|c| connect::claude_code_add(&c, &mcp)),
            };
            let Some(call) = call else { return };
            app.console.registering = true;
            app.console.connect_note = Some((true, format!("Running {}…", call.display())));
            let (tx, repaint) = (app.console.jobs_tx.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(Job::Registered(which, connect::run(&call)));
                repaint.request_repaint();
            });
        }
        Request::PreviewDesktop => {
            let Some(path) = app
                .console
                .detected
                .as_ref()
                .and_then(|d| d.desktop_config.clone())
            else {
                return;
            };
            let old = std::fs::read_to_string(&path).ok();
            match connect::desktop_config_with_ferro(old.as_deref(), &connect::mcp_server_path()) {
                Ok(text) => app.console.desktop_preview = Some((path, text)),
                Err(m) => app.console.connect_note = Some((false, m)),
            }
        }
        Request::WriteDesktop => {
            if let Some((path, text)) = app.console.desktop_preview.take() {
                app.console.connect_note = Some(match connect::write_with_backup(&path, &text) {
                    Ok(()) => (
                        true,
                        format!(
                            "Ferro was added to {0}. Quit and reopen {0} to load it.",
                            AgentApp::ClaudeDesktop.label()
                        ),
                    ),
                    Err(m) => (false, format!("Could not write {}: {m}", path.display())),
                });
            }
        }
        Request::CancelDesktop => app.console.desktop_preview = None,
    }
}

// ------------------------------------------------------------ drawing

/// Draw the AI Console panel into `ui` (the AI Console dock tab).
pub fn ai_console(app: &mut FerroApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    poll_jobs(app, &ctx);
    if (app.console.show_connect || !app.chat.settings.is_ready()) && app.console.detected.is_none()
    {
        app.console.detected = Some(connect::detect());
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
        let s = &app.chat.settings;
        let (dot, status) = if app.chat.busy {
            (t.accent, "Working…".to_string())
        } else if s.is_ready() {
            (
                t.primary,
                format!("Ready: {} · {}", provider_name(s.provider), s.model),
            )
        } else if !app.console.agents.is_empty() {
            (t.primary, "Agents connected through Ferro Link".to_string())
        } else {
            (t.line, "Not connected: type /connect".to_string())
        };
        let (r, resp) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, dot);
        resp.on_hover_text(&status);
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
            if icon_button(ui, Icon::Settings)
                .on_hover_text("Chat settings (/settings)")
                .clicked()
            {
                app.chat.show_settings = true;
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Connect").small().color(t.primary))
                        .frame(false),
                )
                .on_hover_text("Use your Claude or ChatGPT subscription, or an API key (/connect)")
                .clicked()
            {
                app.console.show_connect = !app.console.show_connect;
            }
            let clear = ui
                .add_enabled(
                    !app.chat.busy && !app.chat.lines.is_empty(),
                    egui::Button::new(RichText::new("New chat").small().color(t.primary))
                        .frame(false),
                )
                .on_hover_text("Clear the conversation (/clear)");
            if clear.clicked() {
                actions.push(Request::Clear);
            }
        });
    });
}

/// A small frameless icon button drawn with the app's vector icons.
fn icon_button(ui: &mut egui::Ui, icon: Icon) -> egui::Response {
    let t = theme::of(ui);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.primary_tint);
    }
    icons::paint_mono(
        ui.painter(),
        rect.shrink(3.0),
        icon,
        if resp.hovered() {
            t.primary_deep
        } else {
            t.text_weak
        },
    );
    resp
}

/// The *Chat settings* window (provider, model, endpoint, key), shown
/// while `app.chat.show_settings`.
pub fn chat_settings_window(app: &mut FerroApp, ctx: &egui::Context) {
    let mut show = app.chat.show_settings;
    egui::Window::new("Chat settings")
        .open(&mut show)
        .resizable(false)
        .show(ctx, |ui| {
            let s = &mut app.chat.settings;
            ui.horizontal(|ui| {
                ui.label("Start from:");
                if ui.button("Anthropic").clicked() {
                    *s = AiSettings {
                        api_key: s.api_key.clone(),
                        ..AiSettings::default()
                    };
                }
                if ui.button("OpenAI").clicked() {
                    *s = AiSettings {
                        provider: Provider::OpenaiCompatible,
                        model: "gpt-5".into(),
                        api_key: String::new(),
                        base_url: "https://api.openai.com/v1".into(),
                    };
                }
                if ui.button("Ollama (local)").clicked() {
                    *s = AiSettings {
                        provider: Provider::OpenaiCompatible,
                        model: "llama3.1".into(),
                        api_key: String::new(),
                        base_url: "http://localhost:11434/v1".into(),
                    };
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
                    "The key is stored in plain text in ~/.ferro/settings.json on this computer. To use a Claude or ChatGPT subscription instead, use Connect in the AI Console.",
                )
                .small()
                .italics(),
            );
            if ui.button("Save").clicked() {
                app.chat.settings_note = match app.chat.settings.save() {
                    Ok(()) => "Saved.".into(),
                    Err(e) => format!("Could not save: {e}"),
                };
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
        app.console.show_connect = true;
        app.console.connect_open = Some(AgentApp::ClaudeCode);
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
}
