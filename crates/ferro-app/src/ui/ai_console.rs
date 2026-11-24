//! The AI Console (glossary, ADR 0010 §9): the terminal-styled dock panel
//! for chatting with an agent. It uses the chat backend in `app.rs`
//! (`send_chat`, `poll_chat`) and Ferro Link, so the agent's changes go
//! through commands and arrive as a proposal (or apply directly).
//!
//! Layout: a header row (connection dot, provider · model, settings gear),
//! the scrollback (prompts `›`, answers, tool calls `⚙ name {args}` that
//! expand to their JSON, results ✓ / ✗, errors, the open proposal with
//! inline *Accept* / *Reject*), and a prompt line at the bottom.
//!
//! Keys in the prompt line: Enter sends, Shift+Enter starts a new line,
//! ↑ / ↓ recall earlier input, Esc clears. Lines starting with `/` are
//! console commands ([`Slash`]): `/help`, `/clear`, `/model`, `/connect`,
//! `/agents`, `/settings`.

use crate::ai::{AiSettings, Provider};
use crate::app::{ChatLine, FerroApp};
use crate::ui::icons::{self, Icon};
use eframe::egui::{self, Color32, FontId, Key, Modifiers, RichText, Stroke};
use ferro_tools::link::LinkRequest;
use serde_json::Value;

// ------------------------------------------------------------ palette

/// Terminal background (the console stays dark in both themes).
const BG: Color32 = Color32::from_rgb(22, 24, 28);
/// Header strip background.
const HEADER_BG: Color32 = Color32::from_rgb(32, 35, 41);
/// Default text.
const FG: Color32 = Color32::from_rgb(214, 217, 222);
/// Secondary text (notes, hints).
const DIM: Color32 = Color32::from_rgb(130, 137, 148);
/// The user's prompt lines.
const PROMPT: Color32 = Color32::from_rgb(112, 172, 255);
/// Tool calls.
const TOOL: Color32 = Color32::from_rgb(196, 160, 255);
/// Successful results / connected.
const OK: Color32 = Color32::from_rgb(96, 202, 128);
/// Errors and failed results.
const ERR: Color32 = Color32::from_rgb(240, 104, 94);
/// Proposals and "busy".
const AMBER: Color32 = Color32::from_rgb(232, 168, 76);

/// Text size of the console, in points.
const FONT_SIZE: f32 = 12.5;
/// Longest argument summary on a tool-call line, in characters.
const SUMMARY_CHARS: usize = 96;
/// Longest JSON shown when a tool call is expanded, in characters.
const JSON_CHARS: usize = 6000;
/// Most prompt-line rows shown before the input scrolls.
const MAX_INPUT_ROWS: usize = 6;

fn mono() -> FontId {
    FontId::monospace(FONT_SIZE)
}

fn text(s: impl Into<String>, c: Color32) -> RichText {
    RichText::new(s).font(mono()).color(c)
}

// ------------------------------------------------------------ state

/// Console state kept on the app between frames.
#[derive(Debug, Default)]
pub struct ConsoleState {
    /// Earlier prompt-line input for ↑ / ↓ recall.
    pub history: InputHistory,
    /// External agents that have called Ferro Link in this session.
    pub agents: Vec<SeenAgent>,
    /// Move keyboard focus to the prompt line on the next frame.
    pub focus_input: bool,
}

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

/// Name the in-app chat uses on Ferro Link (`send_chat`); not listed by
/// `/agents` as an external agent.
const CHAT_AGENT: &str = "Ferro chat";

impl ConsoleState {
    /// Record a Ferro Link request from an external agent at `now_ms`
    /// (ms since the Unix epoch). Requests from the console itself are
    /// ignored.
    pub fn note_agent(&mut self, req: &LinkRequest, now_ms: u64) {
        let (name, version) = match &req.agent {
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
                a.last_tool = req.tool.clone();
                a.last_ms = now_ms;
            }
            None => self.agents.push(SeenAgent {
                name,
                version,
                last_tool: req.tool.clone(),
                calls: 1,
                last_ms: now_ms,
            }),
        }
    }
}

/// Prompt-line history with shell-style ↑ / ↓ recall.
///
/// `up` walks back from the newest entry, remembering the unsent text as a
/// draft; `down` walks forward and finally returns the draft.
#[derive(Debug, Default, Clone)]
pub struct InputHistory {
    entries: Vec<String>,
    pos: Option<usize>,
    draft: String,
}

impl InputHistory {
    /// Most entries kept.
    pub const MAX: usize = 200;

    /// Add a sent line (trimmed; blank lines and repeats of the last entry
    /// are skipped) and leave recall mode.
    pub fn push(&mut self, line: &str) {
        let line = line.trim();
        if !line.is_empty() && self.entries.last().map(String::as_str) != Some(line) {
            self.entries.push(line.to_string());
            if self.entries.len() > Self::MAX {
                let extra = self.entries.len() - Self::MAX;
                self.entries.drain(..extra);
            }
        }
        self.reset();
    }

    /// The previous entry (↑), or `None` when there is nothing older.
    /// `current` is the prompt-line text, kept as the draft on the first step.
    pub fn up(&mut self, current: &str) -> Option<String> {
        let next = match self.pos {
            None if self.entries.is_empty() => return None,
            None => {
                self.draft = current.to_string();
                self.entries.len() - 1
            }
            Some(0) => return None,
            Some(i) => i - 1,
        };
        self.pos = Some(next);
        self.entries.get(next).cloned()
    }

    /// The next entry (↓); past the newest it returns the draft and leaves
    /// recall mode. `None` when not recalling.
    pub fn down(&mut self) -> Option<String> {
        let i = self.pos?;
        if i + 1 < self.entries.len() {
            self.pos = Some(i + 1);
            self.entries.get(i + 1).cloned()
        } else {
            self.pos = None;
            Some(std::mem::take(&mut self.draft))
        }
    }

    /// Leave recall mode and forget the draft.
    pub fn reset(&mut self) {
        self.pos = None;
        self.draft.clear();
    }
}

// ------------------------------------------------------------ slash commands

/// A console command typed on the prompt line (a line starting with `/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slash {
    /// `/help`: list commands and keys.
    Help,
    /// `/clear`: clear the scrollback and the conversation.
    Clear,
    /// `/model [name]`: show the provider and model, or switch the model.
    Model(Option<String>),
    /// `/connect`: open the *Connect an AI agent* window.
    Connect,
    /// `/agents`: list agents connected through Ferro Link.
    Agents,
    /// `/settings`: open *Chat settings*.
    Settings,
    /// Anything else starting with `/` (the command word, without `/`).
    Unknown(String),
}

/// Parse `line` as a console command. `None` when it is a message for the
/// model (does not start with `/`, or is only `/`).
pub fn parse_slash(line: &str) -> Option<Slash> {
    let rest = line.trim().strip_prefix('/')?;
    let mut parts = rest.splitn(2, char::is_whitespace);
    let word = parts.next().unwrap_or("").to_ascii_lowercase();
    let arg = parts
        .next()
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_string);
    Some(match word.as_str() {
        "" => return None,
        "help" | "?" => Slash::Help,
        "clear" | "cls" => Slash::Clear,
        "model" => Slash::Model(arg),
        "connect" => Slash::Connect,
        "agents" => Slash::Agents,
        "settings" | "config" => Slash::Settings,
        _ => Slash::Unknown(word),
    })
}

/// Text of `/help`.
const HELP: &str = "\
Commands
  /help             this list
  /clear            clear the console and start a new conversation
  /model [name]     show the provider and model, or switch to <name>
  /settings         open Chat settings (provider, model, endpoint, key)
  /connect          connect an external AI agent (MCP) through Ferro Link
  /agents           agents connected through Ferro Link
Keys
  Enter send · Shift+Enter new line · ↑ / ↓ history · Esc clear";

// ------------------------------------------------------------ formatting

/// The one-line form of a tool call: `name {key: value, …}` (the console
/// paints a gear before it: the default fonts lack ⚙), with the
/// argument summary cut at `max_chars` characters (see [`args_summary`]).
pub fn tool_call_summary(name: &str, args: &Value, max_chars: usize) -> String {
    let name = if name.is_empty() { "tool" } else { name };
    format!("{name} {}", args_summary(args, max_chars))
}

/// A compact, readable summary of tool arguments: objects as
/// `{key: value, …}` with short strings, numbers without trailing zeros,
/// small arrays inline and larger ones as `[n items]`; cut with `…` at
/// `max_chars` characters.
pub fn args_summary(args: &Value, max_chars: usize) -> String {
    let s = match args {
        Value::Object(m) => {
            let parts: Vec<String> = m
                .iter()
                .map(|(k, v)| format!("{k}: {}", value_summary(v, 1)))
                .collect();
            format!("{{{}}}", parts.join(", "))
        }
        Value::Null => "{}".to_string(),
        v => value_summary(v, 0),
    };
    truncate(&s, max_chars)
}

fn value_summary(v: &Value, depth: usize) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => number(f),
            _ => n.to_string(),
        },
        Value::String(s) => format!("\"{}\"", truncate(s, 24)),
        Value::Array(a) => {
            let scalar = a.iter().all(|x| !x.is_array() && !x.is_object());
            if a.len() <= 4 && (scalar || depth < 2) {
                let inner: Vec<String> = a.iter().map(|x| value_summary(x, depth + 1)).collect();
                format!("[{}]", inner.join(", "))
            } else {
                format!("[{} items]", a.len())
            }
        }
        Value::Object(m) if depth < 2 && m.len() <= 3 => {
            let inner: Vec<String> = m
                .iter()
                .map(|(k, x)| format!("{k}: {}", value_summary(x, depth + 1)))
                .collect();
            format!("{{{}}}", inner.join(", "))
        }
        Value::Object(_) => "{…}".into(),
    }
}

/// `f` with at most three decimals and no trailing zeros.
fn number(f: f64) -> String {
    let s = format!("{f:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" {
        "0".into()
    } else {
        s.to_string()
    }
}

/// `s` cut to `max` characters, ending in `…` when cut.
fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

/// Pretty JSON for an expanded tool call (strings that hold JSON are
/// unpacked first), cut at [`JSON_CHARS`].
fn pretty(v: &Value) -> String {
    let unpacked;
    let v = match v {
        Value::String(s) => match serde_json::from_str::<Value>(s) {
            Ok(inner) if inner.is_object() || inner.is_array() => {
                unpacked = inner;
                &unpacked
            }
            _ => return truncate(s, JSON_CHARS),
        },
        v => v,
    };
    truncate(
        &serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string()),
        JSON_CHARS,
    )
}

fn provider_name(p: Provider) -> &'static str {
    match p {
        Provider::Anthropic => "Anthropic",
        Provider::OpenaiCompatible => "OpenAI-compatible",
    }
}

// ------------------------------------------------------------ commands

/// What the user asked for from the console this frame.
enum Action {
    Submit,
    Accept,
    Reject,
    Clear,
}

/// Run a console command.
fn run_slash(app: &mut FerroApp, cmd: Slash) {
    let note = |app: &mut FerroApp, s: String| app.chat.lines.push(ChatLine::Note(s));
    match cmd {
        Slash::Help => note(app, HELP.to_string()),
        Slash::Clear => clear(app),
        Slash::Model(None) => {
            let s = &app.chat.settings;
            let m = format!(
                "provider  {}\nmodel     {}\nendpoint  {}\nstatus    {}",
                provider_name(s.provider),
                if s.model.is_empty() {
                    "(none)"
                } else {
                    &s.model
                },
                s.base_url,
                if s.is_ready() {
                    "ready"
                } else {
                    "not connected (add a key or endpoint in /settings)"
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
            note(app, format!("model set to {name} ({saved})"));
        }
        Slash::Connect => {
            app.show_agents = true;
            note(app, "Opened Connect an AI agent.".into());
        }
        Slash::Agents => {
            let link = match app.link.port() {
                Some(p) => format!("Ferro Link on 127.0.0.1:{p}"),
                None => "Ferro Link is off (agents work on their own copy)".into(),
            };
            let mut m = link;
            if app.console.agents.is_empty() {
                m.push_str(
                    "\nNo external agent has called Ferro Link yet. Type /connect to set one up.",
                );
            } else {
                let now = crate::app::now_ms();
                for a in &app.console.agents {
                    let ago = now.saturating_sub(a.last_ms) / 1000;
                    let v = if a.version.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", a.version)
                    };
                    m.push_str(&format!(
                        "\n  ● {}{v}  {} call(s), last {} {}s ago",
                        a.name, a.calls, a.last_tool, ago
                    ));
                }
            }
            note(app, m);
        }
        Slash::Settings => {
            app.chat.show_settings = true;
        }
        Slash::Unknown(w) => app
            .chat
            .lines
            .push(ChatLine::Error(format!("unknown command /{w}; type /help"))),
    }
}

/// Clear the scrollback and the conversation (not while an answer is on
/// its way: the worker holds the conversation).
fn clear(app: &mut FerroApp) {
    if app.chat.busy {
        app.chat.lines.push(ChatLine::Note(
            "Wait for the current answer before clearing.".into(),
        ));
        return;
    }
    app.chat.lines.clear();
    if let Ok(mut h) = app.chat.history.try_lock() {
        h.clear();
    }
}

/// Send the prompt line: a console command, or a message for the model.
fn submit(app: &mut FerroApp, ctx: &egui::Context) {
    let line = app.chat.input.trim().to_string();
    if line.is_empty() {
        return;
    }
    if let Some(cmd) = parse_slash(&line) {
        app.console.history.push(&line);
        app.chat.input.clear();
        if cmd != Slash::Clear {
            app.chat.lines.push(ChatLine::User(line));
        }
        run_slash(app, cmd);
        return;
    }
    if app.chat.busy {
        // Keep the text; it can be sent once the answer is in.
        return;
    }
    app.console.history.push(&line);
    if !app.chat.settings.is_ready() {
        app.chat.input.clear();
        app.chat.lines.push(ChatLine::User(line));
        app.chat.lines.push(ChatLine::Error(
            "No model connected. Open /settings (or the gear) to add your Anthropic key or an OpenAI-compatible endpoint such as a local Ollama.".into(),
        ));
        return;
    }
    app.chat.input = line;
    app.send_chat(ctx);
}

// ------------------------------------------------------------ drawing

/// Draw the AI Console panel into `ui` (the AI Console dock tab).
pub fn ai_console(app: &mut FerroApp, ui: &mut egui::Ui) {
    *ui.visuals_mut() = terminal_visuals();
    let mut actions: Vec<Action> = Vec::new();

    egui::Panel::top("ai_console_header")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(HEADER_BG)
                .inner_margin(egui::Margin::symmetric(8, 4)),
        )
        .show(ui, |ui| header(app, ui, &mut actions));

    egui::Panel::bottom("ai_console_input")
        .resizable(false)
        .show_separator_line(false)
        .frame(
            egui::Frame::new()
                .fill(BG)
                .stroke(Stroke::new(1.0, HEADER_BG))
                .inner_margin(egui::Margin::symmetric(8, 6)),
        )
        .show(ui, |ui| input_line(app, ui, &mut actions));

    egui::CentralPanel::default()
        .frame(
            egui::Frame::new()
                .fill(BG)
                .inner_margin(egui::Margin::symmetric(8, 6)),
        )
        .show(ui, |ui| scrollback(app, ui, &mut actions));

    let ctx = ui.ctx().clone();
    for a in actions {
        match a {
            Action::Submit => submit(app, &ctx),
            Action::Clear => clear(app),
            Action::Accept => {
                if let Some(p) = &app.proposal {
                    let m = format!("accepted {} change(s) from {}", p.steps, p.agent);
                    app.accept_proposal();
                    if app.proposal.is_none() {
                        app.chat.lines.push(ChatLine::Note(m));
                    }
                }
            }
            Action::Reject => {
                if let Some(p) = &app.proposal {
                    let m = format!("rejected the proposal from {}", p.agent);
                    app.reject_proposal();
                    if app.proposal.is_none() {
                        app.chat.lines.push(ChatLine::Note(m));
                    }
                }
            }
        }
    }
}

/// Dark widget visuals for the console, whatever the app theme.
fn terminal_visuals() -> egui::Visuals {
    let mut v = egui::Visuals::dark();
    v.panel_fill = BG;
    v.extreme_bg_color = BG;
    v.override_text_color = None;
    v.selection.bg_fill = PROMPT.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, PROMPT);
    v
}

fn header(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        let s = &app.chat.settings;
        let (dot, status) = if !s.is_ready() {
            (DIM, "Not connected: add a key or endpoint in Chat settings")
        } else if app.chat.busy {
            (AMBER, "Working…")
        } else {
            (OK, "Ready")
        };
        let (r, resp) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 4.0, dot);
        resp.on_hover_text(status);
        let model = if s.model.is_empty() {
            "no model"
        } else {
            &s.model
        };
        ui.label(text(provider_name(s.provider), DIM));
        ui.label(text("·", DIM));
        ui.label(text(model, FG).strong())
            .on_hover_text(format!("{}\n{}", s.base_url, status));
        if !app.console.agents.is_empty() {
            ui.label(text(
                format!("· {} agent(s) on Ferro Link", app.console.agents.len()),
                DIM,
            ))
            .on_hover_text("Type /agents for details");
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if icon_button(ui, Icon::Settings)
                .on_hover_text("Chat settings (/settings)")
                .clicked()
            {
                app.chat.show_settings = true;
            }
            let clear = ui
                .add_enabled(
                    !app.chat.busy && !app.chat.lines.is_empty(),
                    egui::Button::new(text("clear", DIM)).frame(false),
                )
                .on_hover_text("Clear the console and start a new conversation (/clear)");
            if clear.clicked() {
                actions.push(Action::Clear);
            }
            if app.chat.busy {
                ui.add(egui::Spinner::new().size(12.0).color(AMBER));
            }
        });
    });
}

/// A small frameless icon button drawn with the app's vector icons.
fn icon_button(ui: &mut egui::Ui, icon: Icon) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
    let fg = if resp.hovered() { FG } else { DIM };
    if resp.hovered() {
        ui.painter()
            .rect_filled(rect, 3.0, Color32::from_white_alpha(18));
    }
    icons::paint_mono(ui.painter(), rect.shrink(3.0), icon, fg);
    resp
}

fn scrollback(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            if app.chat.lines.is_empty() {
                welcome(app, ui);
            }
            for (i, l) in app.chat.lines.iter().enumerate() {
                line(ui, i, l);
            }
            if app.chat.busy {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(11.0).color(AMBER));
                    ui.label(text("thinking…", DIM));
                });
            }
            if let Some(p) = &app.proposal {
                ui.add_space(4.0);
                egui::Frame::new()
                    .stroke(Stroke::new(1.0, AMBER.gamma_multiply(0.6)))
                    .fill(AMBER.gamma_multiply(0.08))
                    .corner_radius(3.0)
                    .inner_margin(egui::Margin::symmetric(8, 5))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(text("◆ proposal", AMBER).strong());
                            ui.label(text(
                                format!("{} change(s) from {} wait for review", p.steps, p.agent),
                                FG,
                            ));
                            if ui
                                .button(text("Accept", OK))
                                .on_hover_text("Keep the agent's changes (one undo step)")
                                .clicked()
                            {
                                actions.push(Action::Accept);
                            }
                            if ui
                                .button(text("Reject", ERR))
                                .on_hover_text("Undo the agent's changes")
                                .clicked()
                            {
                                actions.push(Action::Reject);
                            }
                        });
                    });
            }
        });
}

fn welcome(app: &FerroApp, ui: &mut egui::Ui) {
    ui.label(text("Ferro AI Console", FG).strong());
    if app.chat.settings.is_ready() {
        ui.label(text(
            "Describe what to model, e.g. \"Draw a 10 × 8 m house with 3 m walls, a door and two windows\".",
            DIM,
        ));
    } else {
        ui.label(text(
            "Connect a model to chat: your own Anthropic key, or any OpenAI-compatible endpoint such as a local Ollama. Type /settings or click the gear.",
            DIM,
        ));
    }
    ui.label(text("Type /help for commands.", DIM));
    ui.add_space(4.0);
}

fn line(ui: &mut egui::Ui, i: usize, l: &ChatLine) {
    let wrapped = |ui: &mut egui::Ui, t: RichText| {
        ui.add(egui::Label::new(t).wrap().selectable(true));
    };
    match l {
        ChatLine::User(t) => {
            ui.add_space(4.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.label(text("›", PROMPT).strong());
                wrapped(ui, text(t, PROMPT));
            });
        }
        ChatLine::Assistant(t) => wrapped(ui, text(t, FG)),
        ChatLine::Note(t) => wrapped(ui, text(t, DIM)),
        ChatLine::Error(m) => {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                mark(ui, false);
                wrapped(ui, text(m, ERR));
            });
        }
        ChatLine::Tool {
            name,
            ok,
            args,
            result,
        } => tool_line(ui, i, name, *ok, args, result),
    }
}

/// Side of a painted glyph that sits in a line of console text.
fn glyph_size(ui: &egui::Ui) -> f32 {
    ui.text_style_height(&egui::TextStyle::Monospace)
        .max(FONT_SIZE)
}

/// A painted ✓ (ok) or ✗ (failed) the size of a text line (egui's
/// default fonts have neither glyph).
fn mark(ui: &mut egui::Ui, ok: bool) {
    let h = glyph_size(ui);
    let (r, _) = ui.allocate_exact_size(egui::vec2(h, h), egui::Sense::hover());
    let icon = if ok { Icon::Accept } else { Icon::Reject };
    icons::paint(ui.painter(), r.shrink(1.5), icon, FG);
}

/// A tool call row `▸ ⚙ ✓ name {args}`; a click shows its JSON.
fn tool_line(ui: &mut egui::Ui, i: usize, name: &str, ok: bool, args: &Value, result: &Value) {
    let id = egui::Id::unique(("ai_console_tool", i));
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(text(if open { "▾" } else { "▸" }, DIM));
        let h = glyph_size(ui);
        let (r, _) = ui.allocate_exact_size(egui::vec2(h, h), egui::Sense::hover());
        icons::paint_mono(ui.painter(), r.shrink(1.0), Icon::Settings, TOOL);
        mark(ui, ok);
        ui.add(
            egui::Label::new(text(tool_call_summary(name, args, SUMMARY_CHARS), TOOL))
                .truncate()
                .selectable(false),
        );
    });
    let resp = row
        .response
        .interact(egui::Sense::click())
        .on_hover_text(if open {
            "Hide the JSON"
        } else {
            "Show the arguments and the result as JSON"
        });
    if resp.hovered() {
        ui.painter()
            .rect_filled(resp.rect.expand(1.0), 2.0, Color32::from_white_alpha(10));
    }
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    if open {
        ui.indent(id, |ui| {
            ui.label(text("arguments", DIM));
            json_block(ui, &pretty(args));
            ui.label(text(if ok { "result" } else { "error" }, DIM));
            json_block(ui, &pretty(result));
        });
    }
}

fn json_block(ui: &mut egui::Ui, s: &str) {
    egui::Frame::new()
        .fill(Color32::from_white_alpha(8))
        .corner_radius(3.0)
        .inner_margin(egui::Margin::symmetric(6, 4))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(text(s, FG.gamma_multiply(0.85)).size(FONT_SIZE - 1.0))
                    .wrap()
                    .selectable(true),
            );
        });
}

fn input_line(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
    let id = egui::Id::unique("ai_console_input_line");
    let focused = ui.memory(|m| m.has_focus(id));
    // Keys the prompt line handles itself, taken before the text box sees
    // them (Enter would insert a newline, Esc would drop focus).
    let mut recalled: Option<String> = None;
    if focused {
        let single_line = !app.chat.input.contains('\n');
        let (enter, esc, up, down) = ui.input_mut(|i| {
            let shift = i.modifiers.shift;
            let enter = !shift && i.consume_key(Modifiers::NONE, Key::Enter);
            let esc = i.consume_key(Modifiers::NONE, Key::Escape);
            let up = single_line && i.consume_key(Modifiers::NONE, Key::ArrowUp);
            let down = single_line && i.consume_key(Modifiers::NONE, Key::ArrowDown);
            (enter, esc, up, down)
        });
        if enter {
            actions.push(Action::Submit);
        }
        if esc {
            // Esc clears the line; on an empty line it leaves the console.
            if app.chat.input.is_empty() {
                ui.memory_mut(|m| m.surrender_focus(id));
            }
            app.chat.input.clear();
            app.console.history.reset();
        }
        if up {
            recalled = app.console.history.up(&app.chat.input);
        }
        if down {
            recalled = app.console.history.down();
        }
        if let Some(t) = &recalled {
            app.chat.input = t.clone();
        }
    }
    let rows = (app.chat.input.lines().count() + usize::from(app.chat.input.ends_with('\n')))
        .clamp(1, MAX_INPUT_ROWS);
    let busy = app.chat.busy;
    let out = ui
        .horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.label(text("›", if busy { DIM } else { PROMPT }).strong());
            egui::TextEdit::multiline(&mut app.chat.input)
                .id(id)
                .frame(egui::Frame::NONE)
                .font(mono())
                .text_color(FG)
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                // Keep focus on Esc and ↑ / ↓: the prompt line uses them.
                .event_filter(egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    tab: false,
                    escape: true,
                })
                .hint_text(text(
                    if busy {
                        "waiting for the answer… (/ commands still work)"
                    } else {
                        "Ask the model, or type /help"
                    },
                    DIM,
                ))
                .show(ui)
        })
        .inner;
    if app.console.focus_input {
        app.console.focus_input = false;
        out.response.request_focus();
    }
    if let Some(t) = recalled {
        // Put the cursor at the end of the recalled text.
        let mut state = out.state;
        let end = egui::text::CCursor::new(t.chars().count());
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(end)));
        state.store(ui.ctx(), id);
    }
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
            egui::Grid::new("ai_settings")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("Provider");
                    let before = s.provider;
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
                    if s.provider != before {
                        *s = match s.provider {
                            Provider::Anthropic => AiSettings::default(),
                            Provider::OpenaiCompatible => AiSettings {
                                provider: Provider::OpenaiCompatible,
                                model: "llama3.1".into(),
                                api_key: String::new(),
                                base_url: "http://localhost:11434/v1".into(),
                            },
                        };
                    }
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
                    "The key is stored in plain text in ~/.ferro/settings.json on this computer.",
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
    use serde_json::json;

    #[test]
    fn history_walks_back_and_forward_with_draft() {
        let mut h = InputHistory::default();
        assert_eq!(h.up("x"), None);
        h.push("one");
        h.push("two");
        h.push("two"); // repeat skipped
        h.push("   "); // blank skipped
        assert_eq!(h.entries.len(), 2);
        assert_eq!(h.up("draft").as_deref(), Some("two"));
        assert_eq!(h.up("ignored").as_deref(), Some("one"));
        assert_eq!(h.up("ignored"), None); // oldest: stays
        assert_eq!(h.down().as_deref(), Some("two"));
        assert_eq!(h.down().as_deref(), Some("draft"));
        assert_eq!(h.down(), None); // not recalling any more
    }

    #[test]
    fn history_push_leaves_recall_and_caps() {
        let mut h = InputHistory::default();
        h.push("a");
        h.push("b");
        let _ = h.up("");
        h.push("c");
        assert_eq!(h.up("").as_deref(), Some("c"));
        let mut h = InputHistory::default();
        for i in 0..(InputHistory::MAX + 5) {
            h.push(&format!("l{i}"));
        }
        assert_eq!(h.entries.len(), InputHistory::MAX);
        assert_eq!(
            h.up("").as_deref(),
            Some(format!("l{}", InputHistory::MAX + 4).as_str())
        );
    }

    #[test]
    fn slash_commands_parse() {
        assert_eq!(parse_slash("/help"), Some(Slash::Help));
        assert_eq!(parse_slash("  /CLEAR  "), Some(Slash::Clear));
        assert_eq!(parse_slash("/model"), Some(Slash::Model(None)));
        assert_eq!(
            parse_slash("/model  claude-x  "),
            Some(Slash::Model(Some("claude-x".into())))
        );
        assert_eq!(parse_slash("/connect"), Some(Slash::Connect));
        assert_eq!(parse_slash("/agents"), Some(Slash::Agents));
        assert_eq!(parse_slash("/settings"), Some(Slash::Settings));
        assert_eq!(parse_slash("/frob x"), Some(Slash::Unknown("frob".into())));
        // Not commands: messages for the model.
        assert_eq!(parse_slash("draw a wall"), None);
        assert_eq!(parse_slash("/"), None);
        assert_eq!(parse_slash("a/b"), None);
        assert_eq!(parse_slash(""), None);
    }

    #[test]
    fn tool_call_summary_is_compact() {
        let args = json!({"start": [0.0, 0.0, 0.0], "end": [5000.0, 0.0, 0.0], "height": 3000.5});
        assert_eq!(
            tool_call_summary("create_wall", &args, 200),
            "create_wall {end: [5000, 0, 0], height: 3000.5, start: [0, 0, 0]}"
        );
        assert_eq!(tool_call_summary("undo", &json!({}), 50), "undo {}");
        assert_eq!(tool_call_summary("undo", &Value::Null, 50), "undo {}");
        assert_eq!(tool_call_summary("", &json!({}), 50), "tool {}");
        // Long strings and arrays are shortened.
        let args = json!({"name": "a".repeat(40), "ids": [1, 2, 3, 4, 5]});
        let s = args_summary(&args, 200);
        assert!(s.contains("ids: [5 items]"), "{s}");
        assert!(s.contains(&format!("\"{}…\"", "a".repeat(23))), "{s}");
    }

    #[test]
    fn tool_call_summary_cuts_at_max() {
        let args = json!({"points": [[0, 0], [1, 1]], "label": "long label text here"});
        let s = args_summary(&args, 20);
        assert_eq!(s.chars().count(), 20);
        assert!(s.ends_with('…'));
        // Degenerate: max 0 / 1.
        assert_eq!(args_summary(&args, 1), "…");
        assert_eq!(number(-0.0001), "0");
        assert_eq!(number(1.250), "1.25");
    }

    #[test]
    fn pretty_unpacks_json_strings() {
        let v = Value::String("{\"ok\":true}".into());
        assert!(pretty(&v).contains("\"ok\": true"));
        assert_eq!(pretty(&Value::String("plain".into())), "plain");
    }

    #[test]
    fn agents_are_noted_but_not_the_console() {
        let mut c = ConsoleState::default();
        let req = |name: &str, tool: &str| LinkRequest {
            token: String::new(),
            tool: tool.into(),
            args: Value::Null,
            agent: Some(ferro_tools::link::AgentInfo {
                name: name.into(),
                version: "1".into(),
            }),
            prompt: None,
        };
        c.note_agent(&req("Claude Code", "create_wall"), 10);
        c.note_agent(&req("Claude Code", "get_selection"), 20);
        c.note_agent(&req(CHAT_AGENT, "create_wall"), 30);
        assert_eq!(c.agents.len(), 1);
        assert_eq!(c.agents[0].calls, 2);
        assert_eq!(c.agents[0].last_tool, "get_selection");
        assert_eq!(c.agents[0].last_ms, 20);
    }

    /// Every glyph the console prints exists in egui's default fonts (no
    /// tofu boxes).
    #[test]
    fn console_glyphs_exist() {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();
        let missing: Vec<char> = ctx.fonts_mut(|f| {
            "›▸▾◆●·…×↑↓"
                .chars()
                .filter(|c| !f.has_glyph(&mono(), *c))
                .collect()
        });
        assert!(missing.is_empty(), "missing glyphs: {missing:?}");
    }

    /// Draws the console headless with every line kind, an open proposal,
    /// an expanded tool call and slash commands typed on the prompt line.
    /// Ignored like `ui_smoke` (starts Ferro Link, sets `FERRO_HOME`):
    /// `cargo test -p ferro-app ai_console_smoke -- --ignored`.
    #[test]
    #[ignore]
    fn ai_console_smoke() {
        let home = std::env::temp_dir().join(format!("ferro-ai-console-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&home);
        std::env::set_var("FERRO_HOME", &home);
        let ctx = egui::Context::default();
        let mut app = FerroApp::with_context(&ctx, None);
        app.chat.lines = vec![
            ChatLine::User("draw a wall".into()),
            ChatLine::Assistant("Drawing a 5 m wall.".into()),
            ChatLine::Tool {
                name: "create_wall".into(),
                ok: true,
                args: serde_json::json!({"start": [0, 0], "end": [5000, 0]}),
                result: Value::String("{\"created\":[1]}".into()),
            },
            ChatLine::Tool {
                name: "set_wall".into(),
                ok: false,
                args: Value::Null,
                result: serde_json::json!({"error": "no wall"}),
            },
            ChatLine::Error("rate limited".into()),
            ChatLine::Note("note".into()),
        ];
        app.proposal = Some(crate::app::Proposal {
            agent: "Ferro chat".into(),
            steps: 2,
            targets: Vec::new(),
        });
        app.console.focus_input = true;
        ctx.data_mut(|d| d.insert_temp(egui::Id::unique(("ai_console_tool", 2usize)), true));
        let frame = |app: &mut FerroApp, events: Vec<egui::Event>| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(700.0, 400.0),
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
        // Type /help, Enter: the command runs and the line is in history.
        frame(&mut app, vec![egui::Event::Text("/help".into())]);
        assert_eq!(app.chat.input, "/help");
        frame(&mut app, vec![key(Key::Enter)]);
        assert!(app.chat.input.is_empty());
        assert!(
            matches!(app.chat.lines.last(), Some(ChatLine::Note(n)) if n.starts_with("Commands"))
        );
        // ↑ recalls it, Esc clears.
        frame(&mut app, vec![key(Key::ArrowUp)]);
        assert_eq!(app.chat.input, "/help");
        frame(&mut app, vec![key(Key::Escape)]);
        assert!(app.chat.input.is_empty());
        // /agents and /clear.
        frame(&mut app, vec![egui::Event::Text("/agents".into())]);
        frame(&mut app, vec![key(Key::Enter)]);
        assert!(
            matches!(app.chat.lines.last(), Some(ChatLine::Note(n)) if n.contains("Ferro Link"))
        );
        frame(&mut app, vec![egui::Event::Text("/clear".into())]);
        frame(&mut app, vec![key(Key::Enter)]);
        assert!(app.chat.lines.is_empty());
        frame(&mut app, vec![]);
    }
}
