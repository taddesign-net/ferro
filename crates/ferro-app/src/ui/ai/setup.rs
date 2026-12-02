//! The guided setup of the AI Console (ADR 0010, third AI amendment):
//! connecting an AI happens inside the chat, as messages from Ferro with
//! big buttons, one step at a time (detect, one click, a test call,
//! success), and stays until it works. [`next`] is the pure state machine;
//! the panel performs the side effects each event asks for.

use super::connect::{self, AgentApp};
use super::view::{assistant_row, big_button, small_link, tag};
use super::Request;
use crate::ai::{AiSettings, Route};
use crate::app::FerroApp;
use crate::local_ai::manifest::{self, ModelEntry};
use crate::local_ai::probe::{self, size_text, Hardware, Recommendation};
use crate::local_ai::InstallEvent;
use crate::theme;
use eframe::egui::{self, RichText, Stroke};

/// Where a subscription route is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sub {
    /// Looking for the agent apps (the login shell's `PATH` is read once).
    Detecting,
    /// The agent app was not found; the panel looks again every few seconds.
    Missing,
    /// The agent app was found; one click adds Ferro to it.
    Found,
    /// The registration command is running.
    Registering,
    /// Ferro was added to this app and checked; waiting for the agent's
    /// first call.
    Waiting(AgentApp),
    /// The registration failed.
    Failed(String),
}

/// What the local AI setup offers after probing this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Manifest id of the model to download.
    pub model: &'static str,
    /// Why the fit is weak, if it is.
    pub warning: Option<String>,
    /// A model of the user's running Ollama, if one is usable.
    pub ollama: Option<String>,
    /// Bytes still to download (model and runtime).
    pub need: u64,
    /// Free disk space, if known.
    pub free: Option<u64>,
    /// Bytes of an interrupted download that will be kept.
    pub resumable: u64,
    /// The model and runtime are already installed.
    pub installed: bool,
}

/// Where the local AI route is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Local {
    /// Looking at memory, GPU, disk and Ollama.
    Probing,
    /// The recommendation, waiting for the user's click.
    Plan(Plan),
    /// No model runs acceptably here.
    TooWeak {
        /// What to use instead.
        why: String,
        /// A model of the user's Ollama, if any.
        ollama: Option<String>,
    },
    /// Downloading `what` ("runtime" or "model") of model `model`.
    Downloading {
        /// Manifest id.
        model: &'static str,
        /// "runtime" or "model".
        what: &'static str,
        /// Bytes done.
        done: u64,
        /// File size.
        total: u64,
    },
    /// Checking a file's sha256 or unpacking the runtime.
    Verifying(&'static str),
    /// The download was paused (or dropped); it resumes from where it was.
    Paused {
        /// Manifest id.
        model: &'static str,
        /// What happened.
        message: String,
    },
    /// The model server is loading.
    Starting(&'static str),
    /// The test call is on its way (route Local or Ollama).
    Testing(Route),
    /// Something failed.
    Failed(String),
}

/// Where the API key route is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyForm {
    /// The form is shown.
    Enter,
    /// The test call is on its way.
    Testing,
    /// The test call failed.
    Failed(String),
}

/// The setup's current step.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// The four choices.
    Choose,
    /// Claude or Codex through MCP registration.
    Sub(Route, Sub),
    /// Local AI.
    Local(Local),
    /// API key.
    ApiKey(KeyForm),
    /// Connected through this route; the setup is hidden.
    Done(Route),
}

/// What happened (a click, or a finished background job).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// The user picked a route.
    Pick(Route),
    /// Back to the choices.
    Back,
    /// "Change AI" from the status pill.
    Change,
    /// The agent app was (or was not) found.
    Detected(bool),
    /// "Add Ferro to …" for this app.
    Register(AgentApp),
    /// The registration and its checks finished.
    Registered(Result<AgentApp, String>),
    /// An external agent called Ferro Link, with its MCP client name.
    AgentSeen(String),
    /// *Repair* on a broken registration in this app.
    Repair(AgentApp),
    /// The local plan is ready.
    Probed(Plan),
    /// No local model fits.
    ProbedTooWeak {
        /// What to use instead.
        why: String,
        /// A model of the user's Ollama.
        ollama: Option<String>,
    },
    /// "Download" / "Resume".
    Download,
    /// "Pause".
    Pause,
    /// Install progress.
    Progress(InstallEvent),
    /// Model and runtime are installed and verified.
    Installed,
    /// The download stopped and can resume.
    Paused(String),
    /// The download failed for good.
    DownloadFailed(String),
    /// "Use my Ollama" with this model.
    UseOllama(String),
    /// The model server started (or failed to).
    ServerUp(Result<(), String>),
    /// "Connect" on the API key form.
    TestKey,
    /// The test call finished: the reply, or why it failed.
    Tested(Result<String, String>),
}

impl Step {
    /// The step to open with: connected routes are done; an API key set
    /// before the guided setup existed counts as the API key route.
    pub fn initial(s: &AiSettings) -> Step {
        match s.route {
            Some(Route::Local) if manifest::model(&s.local_model).is_some() => {
                Step::Done(Route::Local)
            }
            Some(Route::Local) => Step::Choose,
            Some(r @ (Route::Claude | Route::Codex)) => Step::Done(r),
            Some(r) if s.is_ready() => Step::Done(r),
            Some(_) => Step::Choose,
            None if s.is_ready() && !s.api_key.trim().is_empty() => Step::Done(Route::ApiKey),
            None => Step::Choose,
        }
    }

    /// Whether the setup is showing (not done).
    pub fn open(&self) -> bool {
        !matches!(self, Step::Done(_))
    }

    /// Whether a background job is running for this step.
    pub fn busy(&self) -> bool {
        matches!(
            self,
            Step::Sub(_, Sub::Registering)
                | Step::Local(
                    Local::Probing
                        | Local::Downloading { .. }
                        | Local::Verifying(_)
                        | Local::Starting(_)
                        | Local::Testing(_)
                )
                | Step::ApiKey(KeyForm::Testing)
        )
    }
}

/// The step after `ev` in `step`. Events that do not apply are ignored.
pub fn next(step: Step, ev: Event) -> Step {
    use Event as E;
    match (step, ev) {
        (s, E::Back) if s.busy() => s,
        (_, E::Back | E::Change) => Step::Choose,
        (s, E::Pick(_)) if s.busy() => s,
        (_, E::Pick(r @ (Route::Claude | Route::Codex))) => Step::Sub(r, Sub::Detecting),
        (_, E::Pick(Route::Local | Route::Ollama)) => Step::Local(Local::Probing),
        (_, E::Pick(Route::ApiKey)) => Step::ApiKey(KeyForm::Enter),

        (Step::Sub(r, Sub::Detecting | Sub::Missing | Sub::Found), E::Detected(found)) => {
            Step::Sub(r, if found { Sub::Found } else { Sub::Missing })
        }
        // Claude Desktop needs no CLI, so it can be added while the CLI is missing.
        (Step::Sub(r, Sub::Missing), E::Register(AgentApp::ClaudeDesktop))
        | (Step::Sub(r, Sub::Found | Sub::Failed(_)), E::Register(_)) => {
            Step::Sub(r, Sub::Registering)
        }
        (s, E::Repair(a)) if !s.busy() => Step::Sub(route_of(a), Sub::Registering),
        (Step::Sub(r, Sub::Registering), E::Registered(Ok(a))) => Step::Sub(r, Sub::Waiting(a)),
        (Step::Sub(r, Sub::Registering), E::Registered(Err(m))) => Step::Sub(r, Sub::Failed(m)),
        // Success needs a real call from the app Ferro was added to.
        (Step::Sub(r, Sub::Waiting(a)), E::AgentSeen(n)) if a.is_client(&n) => Step::Done(r),
        (Step::Sub(r, Sub::Found | Sub::Missing), E::AgentSeen(n))
            if APPS.iter().any(|a| route_of(*a) == r && a.is_client(&n)) =>
        {
            Step::Done(r)
        }

        (Step::Local(Local::Probing | Local::Plan(_)), E::Probed(p)) => {
            if p.installed {
                Step::Local(Local::Starting(p.model))
            } else {
                Step::Local(Local::Plan(p))
            }
        }
        (Step::Local(Local::Probing), E::ProbedTooWeak { why, ollama }) => {
            Step::Local(Local::TooWeak { why, ollama })
        }
        (Step::Local(Local::Plan(p)), E::Download) if probe::fits_on_disk(p.free, p.need) => {
            Step::Local(Local::Downloading {
                model: p.model,
                what: "runtime",
                done: 0,
                total: 0,
            })
        }
        (Step::Local(Local::Paused { model, .. }), E::Download) => {
            Step::Local(Local::Downloading {
                model,
                what: "runtime",
                done: 0,
                total: 0,
            })
        }
        (
            Step::Local(Local::Downloading { model, .. } | Local::Verifying(model)),
            E::Progress(p),
        ) => Step::Local(match p {
            InstallEvent::Bytes { what, done, total } => Local::Downloading {
                model,
                what,
                done,
                total,
            },
            InstallEvent::Verifying(_) | InstallEvent::Unpacking => Local::Verifying(model),
        }),
        (Step::Local(Local::Downloading { model, .. } | Local::Verifying(model)), E::Installed) => {
            Step::Local(Local::Starting(model))
        }
        (Step::Local(Local::Downloading { model, .. } | Local::Verifying(model)), E::Paused(m)) => {
            Step::Local(Local::Paused { model, message: m })
        }
        (Step::Local(Local::Downloading { .. } | Local::Verifying(_)), E::DownloadFailed(m)) => {
            Step::Local(Local::Failed(m))
        }
        (Step::Local(Local::Starting(_)), E::ServerUp(Ok(()))) => {
            Step::Local(Local::Testing(Route::Local))
        }
        (Step::Local(Local::Starting(_)), E::ServerUp(Err(m))) => Step::Local(Local::Failed(m)),
        (Step::Local(Local::Plan(_) | Local::TooWeak { .. }), E::UseOllama(_)) => {
            Step::Local(Local::Testing(Route::Ollama))
        }
        (Step::Local(Local::Testing(r)), E::Tested(Ok(_))) => Step::Done(r),
        (Step::Local(Local::Testing(_)), E::Tested(Err(m))) => Step::Local(Local::Failed(m)),

        (Step::ApiKey(KeyForm::Enter | KeyForm::Failed(_)), E::TestKey) => {
            Step::ApiKey(KeyForm::Testing)
        }
        (Step::ApiKey(KeyForm::Testing), E::Tested(Ok(_))) => Step::Done(Route::ApiKey),
        (Step::ApiKey(KeyForm::Testing), E::Tested(Err(m))) => Step::ApiKey(KeyForm::Failed(m)),

        (s, _) => s,
    }
}

/// Every agent app Ferro can be added to.
const APPS: [AgentApp; 3] = [
    AgentApp::ClaudeCode,
    AgentApp::ClaudeDesktop,
    AgentApp::Codex,
];

/// The setup route an agent app belongs to.
pub fn route_of(a: AgentApp) -> Route {
    match a {
        AgentApp::Codex => Route::Codex,
        AgentApp::ClaudeCode | AgentApp::ClaudeDesktop => Route::Claude,
    }
}

/// The local plan for `model` on `hw`, with the user's Ollama model and
/// what is already on disk (`resumable` bytes of the model, `installed`).
pub fn plan_for(
    model: &'static ModelEntry,
    warning: Option<String>,
    hw: &Hardware,
    ollama: Option<String>,
    resumable: u64,
    runtime_bytes: u64,
    installed: bool,
) -> Plan {
    Plan {
        model: model.id,
        warning,
        ollama,
        need: model.size_bytes.saturating_sub(resumable) + runtime_bytes,
        free: hw.disk_free,
        resumable,
        installed,
    }
}

/// The event for a probe result: a plan for the recommended model (or
/// `chosen`, when the user picked another), or too weak.
pub fn probed_event(
    hw: &Hardware,
    ollama: Option<String>,
    chosen: Option<&'static ModelEntry>,
    on_disk: &dyn Fn(&'static ModelEntry) -> (u64, u64, bool),
) -> Event {
    let (model, warning) = match (chosen, probe::recommend(hw)) {
        (Some(m), _) => (m, None),
        (None, Recommendation::Model { model, warning }) => (model, warning),
        (None, Recommendation::TooWeak(why)) => return Event::ProbedTooWeak { why, ollama },
    };
    let (resumable, runtime_bytes, installed) = on_disk(model);
    Event::Probed(plan_for(
        model,
        warning,
        hw,
        ollama,
        resumable,
        runtime_bytes,
        installed,
    ))
}

/// Text of the status pill in the chat header and whether it shows as
/// connected.
pub fn pill(step: &Step, s: &AiSettings, local_running: bool, agents: usize) -> (String, bool) {
    let model_label = |s: &AiSettings| match s.route {
        Some(Route::Local) => manifest::model(&s.local_model)
            .map(|m| m.label.to_string())
            .unwrap_or_else(|| "Local AI".into()),
        _ => s.model.clone(),
    };
    match step {
        Step::Done(Route::Claude) => (
            if agents > 0 {
                "Claude · connected".into()
            } else {
                "Claude · chat in Claude".into()
            },
            true,
        ),
        Step::Done(Route::Codex) => (
            if agents > 0 {
                "ChatGPT · connected".into()
            } else {
                "ChatGPT · chat in Codex".into()
            },
            true,
        ),
        Step::Done(Route::Local) if !local_running => {
            (format!("{} · starting…", model_label(s)), false)
        }
        Step::Done(Route::Local) => (format!("{} · local", model_label(s)), true),
        Step::Done(Route::Ollama) => (format!("{} · Ollama", model_label(s)), true),
        Step::Done(Route::ApiKey) => (model_label(s), true),
        _ if agents > 0 => ("Agents connected".into(), true),
        _ => ("Set up AI".into(), false),
    }
}

/// The agent apps whose Ferro entry is broken, with why; an app being
/// repaired right now is left out.
pub fn needs_repair<'a>(
    health: &'a [(AgentApp, connect::Health)],
    step: &Step,
) -> Vec<(AgentApp, &'a str)> {
    health
        .iter()
        .filter_map(|(a, h)| match h {
            connect::Health::NeedsRepair(m) => Some((*a, m.as_str())),
            _ => None,
        })
        .filter(|(a, _)| {
            !matches!(step, Step::Sub(r, Sub::Registering | Sub::Waiting(_)) if *r == route_of(*a))
        })
        .collect()
}

/// A card per broken registration: "<app> · needs repair", why, and
/// *Repair* (re-register with a backup, check the link, then wait for the
/// app's first call).
pub(super) fn repair_cards(app: &FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    for (a, why) in needs_repair(&app.console.health, &app.console.setup) {
        ferro_says(ui, |ui| {
            ui.label(RichText::new(format!("{} · needs repair", a.label())).strong());
            ui.label(format!(
                "Ferro's connection in {} is broken: {why}.",
                a.label()
            ));
            ui.label(
                RichText::new("Repair adds this Ferro again (the old settings are kept as a .bak file) and checks that it works.")
                    .small()
                    .color(t.text_weak),
            );
            let busy = app.console.setup.busy();
            if primary_button_as(ui, "Repair", &format!("Repair {}", a.label()), !busy) {
                actions.push(Request::Setup(Event::Repair(a)));
            }
        });
    }
}

/// A user's choice shown as their own bubble on the right.
fn choice_bubble(ui: &mut egui::Ui, text: &str) {
    let t = theme::of(ui);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
        egui::Frame::new()
            .fill(t.primary.gamma_multiply(0.12))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(11, 8))
            .show(ui, |ui| {
                ui.label(RichText::new(text).color(t.text));
            });
    });
}

/// A message from Ferro: a bubble on the left.
fn ferro_says(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let t = theme::of(ui);
    assistant_row(ui, true, |ui| {
        egui::Frame::new()
            .fill(t.surface)
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(11, 9))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                add(ui);
            });
    });
}

/// A large filled button for the one action of a step.
fn primary_button(ui: &mut egui::Ui, text: &str, enabled: bool) -> bool {
    primary_button_as(ui, text, text, enabled)
}

/// [`primary_button`] recorded for the UI script driver as `key` (for a
/// label that carries a changing size).
fn primary_button_as(ui: &mut egui::Ui, text: &str, key: &str, enabled: bool) -> bool {
    let t = theme::of(ui);
    let r = ui.add_enabled(
        enabled,
        egui::Button::new(RichText::new(text).size(14.0).color(t.on_accent))
            .fill(t.accent)
            .corner_radius(8.0)
            .min_size(egui::vec2(ui.available_width().min(320.0), 34.0)),
    );
    tag(ui, &r, key).clicked()
}

/// A plain button, recorded for the UI script driver.
fn button(ui: &mut egui::Ui, text: &str) -> egui::Response {
    let r = ui.button(text);
    tag(ui, &r, text)
}

fn spinner_line(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(14.0));
        ui.add(egui::Label::new(text).wrap());
    });
}

fn error_text(ui: &mut egui::Ui, m: &str) {
    let c = ui.visuals().error_fg_color;
    ui.add(egui::Label::new(RichText::new(m).color(c)).wrap());
}

fn route_label(r: Route) -> &'static str {
    match r {
        Route::Claude => "Use Claude",
        Route::Codex => "Use ChatGPT",
        Route::Local | Route::Ollama => "Local AI",
        Route::ApiKey => "API key",
    }
}

fn back_link(ui: &mut egui::Ui, step: &Step, actions: &mut Vec<Request>) {
    if step.busy() {
        return;
    }
    let t = theme::of(ui);
    let text = "← Other ways to connect";
    let r = ui.add(egui::Button::new(RichText::new(text).size(11.0).color(t.primary)).frame(false));
    if tag(ui, &r, text).clicked() {
        actions.push(Request::Setup(Event::Back));
    }
}

/// An "Advanced" fold with technical details.
fn advanced(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    let t = theme::of(ui);
    let r = egui::CollapsingHeader::new(RichText::new("Advanced").small().color(t.text_weak))
        .id_salt(("ai_setup_advanced", id))
        .default_open(false)
        .show(ui, add);
    tag(ui, &r.header_response, "Advanced");
}

/// Draw the setup as chat messages.
pub(super) fn show(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let step = app.console.setup.clone();
    ferro_says(ui, |ui| {
        ui.label(RichText::new("Hi! Let's connect an AI to Ferro.").size(15.0));
        ui.label("Pick one. I'll walk you through it and check that it works.");
        if !matches!(step, Step::Choose) {
            return;
        }
        let choices: [(Route, &str, &str); 4] = [
            (
                Route::Claude,
                "Use Claude",
                "With your Claude subscription, through Claude Code or Claude Desktop.",
            ),
            (
                Route::Codex,
                "Use ChatGPT",
                "With your ChatGPT subscription, through the Codex app.",
            ),
            (
                Route::Local,
                "Local AI (free, offline)",
                "A small model that runs on this computer. One download, no account.",
            ),
            (
                Route::ApiKey,
                "API key",
                "Your own Anthropic or OpenAI key; you pay per use.",
            ),
        ];
        for (r, title, sub) in choices {
            if big_button(ui, title, sub).clicked() {
                actions.push(Request::Setup(Event::Pick(r)));
            }
        }
    });
    match &step {
        Step::Choose | Step::Done(_) => {}
        Step::Sub(r, sub) => {
            choice_bubble(ui, route_label(*r));
            subscription(app, ui, *r, sub, actions);
        }
        Step::Local(l) => {
            choice_bubble(ui, route_label(Route::Local));
            local(app, ui, l, actions);
        }
        Step::ApiKey(k) => {
            choice_bubble(ui, route_label(Route::ApiKey));
            api_key(app, ui, k, actions);
        }
    }
    if !matches!(step, Step::Choose) {
        ui.horizontal(|ui| {
            ui.add_space(28.0);
            back_link(ui, &step, actions);
        });
    }
}

fn subscription(
    app: &mut FerroApp,
    ui: &mut egui::Ui,
    r: Route,
    sub: &Sub,
    actions: &mut Vec<Request>,
) {
    let det = app.console.detected.clone().unwrap_or_default();
    let (cli_app, cli) = match r {
        Route::Codex => (AgentApp::Codex, det.codex_cli.clone()),
        _ => (AgentApp::ClaudeCode, det.claude_cli.clone()),
    };
    let has_desktop = r == Route::Claude && det.desktop_config.is_some();
    let restarting = app.console.restarting;
    let t = theme::of(ui);
    ferro_says(ui, |ui| match sub {
        Sub::Detecting => spinner_line(
            ui,
            &format!("Looking for {} on this computer…", cli_app.label()),
        ),
        Sub::Missing => {
            if has_desktop {
                ui.label("I found Claude Desktop. One click adds Ferro to it.");
                if primary_button(ui, "Add Ferro to Claude Desktop", true) {
                    actions.push(Request::Setup(Event::Register(AgentApp::ClaudeDesktop)));
                }
                ui.label(
                    RichText::new(format!("Or install {} to chat there:", cli_app.label()))
                        .color(t.text_weak),
                );
            } else {
                ui.label(format!(
                    "I couldn't find {} on this computer.",
                    cli_app.label()
                ));
            }
            install_steps(ui, cli_app, !has_desktop);
            if r == Route::Claude
                && !has_desktop
                && button(ui, "Get Claude Desktop instead (no Terminal)").clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(
                    AgentApp::ClaudeDesktop.install_page(),
                ));
            }
            spinner_line(ui, "I'll notice as soon as it is installed.");
        }
        Sub::Found | Sub::Failed(_) => {
            ui.label(format!(
                "I found {}. One click adds Ferro to it and checks that it works.",
                cli_app.label()
            ));
            if let Sub::Failed(m) = sub {
                error_text(ui, m);
            }
            if primary_button(ui, &format!("Add Ferro to {}", cli_app.label()), true) {
                actions.push(Request::Setup(Event::Register(cli_app)));
            }
            if has_desktop && button(ui, "Add Ferro to Claude Desktop").clicked() {
                actions.push(Request::Setup(Event::Register(AgentApp::ClaudeDesktop)));
            }
            if let Some(cli) = &cli {
                advanced(ui, "sub", |ui| {
                    let mcp = connect::mcp_server_path();
                    let env = connect::server_env();
                    let calls = match r {
                        Route::Codex => [
                            connect::codex_remove(cli),
                            connect::codex_add(cli, &mcp, &env),
                            connect::codex_get(cli),
                        ],
                        _ => [
                            connect::claude_code_remove(cli),
                            connect::claude_code_add(cli, &mcp, &env),
                            connect::claude_code_get(cli),
                        ],
                    };
                    ui.label(RichText::new("Runs:").small().color(t.text_weak));
                    for c in calls {
                        ui.label(RichText::new(c.display()).monospace().small());
                    }
                    if small_link(ui, "Manual MCP setup…").clicked() {
                        app.show_agents = true;
                    }
                });
            }
        }
        Sub::Registering => spinner_line(ui, "Adding Ferro and checking that it works…"),
        Sub::Waiting(a) => {
            ui.label(RichText::new(format!("Ferro is in {}.", a.label())).strong());
            if *a == AgentApp::ClaudeDesktop {
                ui.label(format!(
                    "Restart Claude Desktop so it loads Ferro, then say: \"{}\".",
                    connect::FIRST_PROMPT
                ));
                if det.desktop_app.is_some()
                    && primary_button(ui, "Restart Claude Desktop", !restarting)
                {
                    actions.push(Request::RestartDesktop);
                }
            } else {
                ui.label(format!(
                    "Open {} and say: \"{}\".",
                    a.label(),
                    connect::FIRST_PROMPT
                ));
            }
            spinner_line(ui, &format!("Waiting for {}…", a.label()));
        }
    });
    if let Some((ok, m)) = &app.console.connect_note {
        let c = if *ok {
            t.primary
        } else {
            ui.visuals().error_fg_color
        };
        ui.add(egui::Label::new(RichText::new(m).small().color(c)).wrap());
    }
}

/// How to install a missing agent app: the official page and its one-line
/// command, with Copy. The panel looks for the app again on its own.
fn install_steps(ui: &mut egui::Ui, a: AgentApp, primary: bool) {
    let t = theme::of(ui);
    let open = if primary {
        primary_button(ui, &format!("Install {}", a.label()), true)
    } else {
        button(ui, &format!("Install {}", a.label())).clicked()
    };
    if open {
        ui.ctx().open_url(egui::OpenUrl::new_tab(a.install_page()));
    }
    if let Some(cmd) = a.install_command() {
        let shell = if cfg!(windows) {
            "PowerShell"
        } else {
            "Terminal"
        };
        ui.label(
            RichText::new(format!(
                "Or paste this one line in {shell} and press Enter:"
            ))
            .small()
            .color(t.text_weak),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(cmd).monospace().small());
            if ui.small_button("Copy").clicked() {
                ui.ctx().copy_text(cmd.to_string());
            }
        });
    }
}

fn model_of(id: &str) -> &'static ModelEntry {
    manifest::model(id).unwrap_or(&manifest::QWEN35_4B)
}

fn local(app: &mut FerroApp, ui: &mut egui::Ui, l: &Local, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    ferro_says(ui, |ui| match l {
        Local::Probing => spinner_line(ui, "Checking what this computer can run…"),
        Local::Plan(p) => {
            let m = model_of(p.model);
            ui.label(RichText::new(format!("{} fits this computer.", m.label)).strong());
            ui.label(format!(
                "It runs offline and costs nothing. Download once: {} ({}).",
                size_text(p.need),
                m.licence
            ));
            if let Some(w) = &p.warning {
                ui.label(RichText::new(w).color(t.text_weak));
            }
            let fits = probe::fits_on_disk(p.free, p.need);
            if !fits {
                error_text(
                    ui,
                    &format!(
                        "Not enough disk space: {} needed, {} free. Free some space, then press Check again.",
                        size_text(p.need + manifest::GB),
                        size_text(p.free.unwrap_or(0))
                    ),
                );
            }
            let label = if p.resumable > 0 {
                format!(
                    "Resume download ({} of {})",
                    size_text(p.resumable),
                    size_text(m.size_bytes)
                )
            } else {
                format!("Download local AI ({})", size_text(p.need))
            };
            if primary_button_as(ui, &label, "Download local AI", fits) {
                actions.push(Request::Setup(Event::Download));
            }
            if !fits && button(ui, "Check again").clicked() {
                actions.push(Request::Setup(Event::Pick(Route::Local)));
            }
            if let Some(o) = &p.ollama {
                if button(ui, &format!("Use my Ollama instead ({o})"))
                    .on_hover_text("Ollama is running on this computer")
                    .clicked()
                {
                    actions.push(Request::Setup(Event::UseOllama(o.clone())));
                }
            }
            advanced(ui, "local", |ui| {
                ui.label(RichText::new("Model").small().color(t.text_weak));
                for e in manifest::MODELS.iter() {
                    let label = format!("{} · {}", e.label, size_text(e.size_bytes));
                    let r = ui.radio(e.id == p.model, label);
                    if tag(ui, &r, e.label).clicked() && e.id != p.model {
                        actions.push(Request::LocalModel(e.id));
                    }
                }
                ui.label(
                    RichText::new(format!(
                        "Runtime: llama.cpp {} (MIT). Files go to {}.",
                        manifest::RUNTIME_BUILD,
                        crate::local_ai::models_dir()
                            .map(|d| d.display().to_string())
                            .unwrap_or_else(|| "~/.ferro/models".into())
                    ))
                    .small()
                    .color(t.text_weak),
                );
            });
        }
        Local::TooWeak { why, ollama } => {
            ui.label(why.as_str());
            if let Some(o) = ollama {
                if primary_button(ui, &format!("Use my Ollama ({o})"), true) {
                    actions.push(Request::Setup(Event::UseOllama(o.clone())));
                }
            }
        }
        Local::Downloading {
            model,
            what,
            done,
            total,
        } => {
            let m = model_of(model);
            let name = if *what == "runtime" {
                "the runtime".to_string()
            } else {
                m.label.to_string()
            };
            ui.label(format!("Downloading {name}…"));
            let frac = if *total > 0 {
                *done as f32 / *total as f32
            } else {
                0.0
            };
            ui.add(
                egui::ProgressBar::new(frac)
                    .desired_width(ui.available_width().min(320.0))
                    .text(format!("{} of {}", size_text(*done), size_text(*total))),
            );
            ui.label(
                RichText::new("You can keep working. If it stops, it continues where it left off.")
                    .small()
                    .color(t.text_weak),
            );
            if button(ui, "Pause").clicked() {
                actions.push(Request::Setup(Event::Pause));
            }
        }
        Local::Verifying(_) => spinner_line(ui, "Checking the files…"),
        Local::Paused { message, .. } => {
            ui.label(message.as_str());
            if primary_button(ui, "Resume download", true) {
                actions.push(Request::Setup(Event::Download));
            }
        }
        Local::Starting(model) => spinner_line(
            ui,
            &format!(
                "Starting {} (the first start can take a minute)…",
                model_of(model).label
            ),
        ),
        Local::Testing(_) => spinner_line(ui, "Saying hello to the model…"),
        Local::Failed(m) => {
            error_text(ui, m);
            if primary_button(ui, "Try again", true) {
                actions.push(Request::Setup(Event::Pick(Route::Local)));
            }
        }
    });
    let _ = app;
}

/// Presets of the API key form: label, settings.
fn key_presets() -> [(&'static str, AiSettings); 2] {
    [
        ("Anthropic", AiSettings::default()),
        (
            "OpenAI",
            AiSettings {
                provider: crate::ai::Provider::OpenaiCompatible,
                model: "gpt-5".into(),
                base_url: "https://api.openai.com/v1".into(),
                ..AiSettings::default()
            },
        ),
    ]
}

fn api_key(app: &mut FerroApp, ui: &mut egui::Ui, k: &KeyForm, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    ferro_says(ui, |ui| {
        if *k == KeyForm::Testing {
            spinner_line(ui, "Checking the key…");
            return;
        }
        ui.label("Paste your key. It stays on this computer.");
        let s = &mut app.chat.settings;
        ui.horizontal(|ui| {
            for (label, preset) in key_presets() {
                let on = s.base_url == preset.base_url;
                if ui.selectable_label(on, label).clicked() && !on {
                    let key = std::mem::take(&mut s.api_key);
                    *s = AiSettings {
                        api_key: key,
                        ..preset
                    };
                }
            }
        });
        ui.add(
            egui::TextEdit::singleline(&mut s.api_key)
                .password(true)
                .hint_text("API key")
                .desired_width(ui.available_width().min(320.0)),
        );
        if let KeyForm::Failed(m) = k {
            error_text(ui, m);
        }
        let ready = !s.api_key.trim().is_empty();
        if primary_button(ui, "Connect", ready) {
            actions.push(Request::Setup(Event::TestKey));
        }
        ui.label(
            RichText::new("Stored in plain text in ~/.ferro/settings.json.")
                .small()
                .color(t.text_weak),
        );
        advanced(ui, "key", |ui| {
            egui::Grid::new("ai_key_advanced")
                .num_columns(2)
                .show(ui, |ui| {
                    ui.label("Model");
                    ui.text_edit_singleline(&mut s.model);
                    ui.end_row();
                    ui.label("Endpoint");
                    ui.text_edit_singleline(&mut s.base_url);
                    ui.end_row();
                });
            ui.label(
                RichText::new(
                    "Any OpenAI-compatible endpoint works (LM Studio, vLLM, a company proxy).",
                )
                .small()
                .color(t.text_weak),
            );
        });
    });
}

/// The frame around the setup in the scrollback.
pub(super) fn frame(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let t = theme::of(ui);
    egui::Frame::new()
        .stroke(Stroke::new(1.0, t.line))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 8.0;
            add(ui);
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_ai::manifest::{GB, QWEN35_4B, QWEN35_9B};

    fn plan(free: Option<u64>, installed: bool) -> Plan {
        Plan {
            model: QWEN35_9B.id,
            warning: None,
            ollama: None,
            need: QWEN35_9B.size_bytes,
            free,
            resumable: 0,
            installed,
        }
    }

    fn run(events: Vec<Event>) -> Step {
        events.into_iter().fold(Step::Choose, next)
    }

    #[test]
    fn subscription_flow_waits_for_the_first_call() {
        use Event::*;
        let cc = AgentApp::ClaudeCode;
        assert_eq!(
            run(vec![Pick(Route::Claude)]),
            Step::Sub(Route::Claude, Sub::Detecting)
        );
        assert_eq!(
            run(vec![Pick(Route::Claude), Detected(false)]),
            Step::Sub(Route::Claude, Sub::Missing)
        );
        // The panel looks again while missing: an install is noticed.
        assert_eq!(
            run(vec![Pick(Route::Claude), Detected(false), Detected(true)]),
            Step::Sub(Route::Claude, Sub::Found)
        );
        let s = run(vec![Pick(Route::Claude), Detected(true), Register(cc)]);
        assert!(s.busy());
        assert_eq!(next(s.clone(), Back), s, "no going back mid-job");
        let w = next(s.clone(), Registered(Ok(cc)));
        assert_eq!(w, Step::Sub(Route::Claude, Sub::Waiting(cc)));
        assert_eq!(
            next(w.clone(), AgentSeen("claude-code".into())),
            Step::Done(Route::Claude)
        );
        // Another agent's call does not count as this app's success.
        assert_eq!(next(w.clone(), AgentSeen("claude-ai".into())), w);
        assert_eq!(next(w.clone(), AgentSeen("codex-mcp-client".into())), w);
        let f = next(s, Registered(Err("no".into())));
        assert_eq!(f, Step::Sub(Route::Claude, Sub::Failed("no".into())));
        // A failure is not wiped by a later look-up; register again.
        assert_eq!(next(f.clone(), Detected(true)), f);
        assert_eq!(
            next(f, Register(cc)),
            Step::Sub(Route::Claude, Sub::Registering)
        );
        // Codex is its own route; Register is ignored while missing.
        let m = run(vec![
            Pick(Route::Codex),
            Detected(false),
            Register(AgentApp::Codex),
        ]);
        assert_eq!(m, Step::Sub(Route::Codex, Sub::Missing));
        // Claude Desktop needs no CLI: one click while the CLI is missing.
        let d = run(vec![
            Pick(Route::Claude),
            Detected(false),
            Register(AgentApp::ClaudeDesktop),
            Registered(Ok(AgentApp::ClaudeDesktop)),
        ]);
        assert_eq!(
            d,
            Step::Sub(Route::Claude, Sub::Waiting(AgentApp::ClaudeDesktop))
        );
        // Waiting for Claude Desktop: Claude Code calling in is not enough.
        assert_eq!(next(d.clone(), AgentSeen("claude-code".into())), d);
        assert_eq!(
            next(d, AgentSeen("claude-ai".into())),
            Step::Done(Route::Claude)
        );
        // An agent of this route that calls in before the click still
        // completes the setup; one of another route does not.
        assert_eq!(
            run(vec![
                Pick(Route::Claude),
                Detected(false),
                AgentSeen("claude-code".into())
            ]),
            Step::Done(Route::Claude)
        );
        assert_eq!(
            run(vec![
                Pick(Route::Codex),
                Detected(true),
                AgentSeen("claude-code".into())
            ]),
            Step::Sub(Route::Codex, Sub::Found)
        );
    }

    #[test]
    fn repair_registers_again_and_waits_for_that_app() {
        use Event::*;
        let desk = AgentApp::ClaudeDesktop;
        // From a finished setup (the panel shows "needs repair").
        let r = next(Step::Done(Route::Claude), Repair(desk));
        assert_eq!(r, Step::Sub(Route::Claude, Sub::Registering));
        let w = next(r, Registered(Ok(desk)));
        assert_eq!(w, Step::Sub(Route::Claude, Sub::Waiting(desk)));
        assert_eq!(
            next(w, AgentSeen("claude-ai".into())),
            Step::Done(Route::Claude)
        );
        // Codex repairs land on the Codex route; a busy step is left alone.
        assert_eq!(
            next(Step::Choose, Repair(AgentApp::Codex)),
            Step::Sub(Route::Codex, Sub::Registering)
        );
        let busy = Step::Local(Local::Probing);
        assert_eq!(next(busy.clone(), Repair(desk)), busy);
    }

    #[test]
    fn local_flow_downloads_starts_and_tests() {
        use Event::*;
        let s = run(vec![
            Pick(Route::Local),
            Probed(plan(Some(100 * GB), false)),
        ]);
        assert!(matches!(s, Step::Local(Local::Plan(_))));
        let s = next(s, Download);
        assert!(matches!(s, Step::Local(Local::Downloading { done: 0, .. })));
        let s = next(
            s,
            Progress(InstallEvent::Bytes {
                what: "model",
                done: 5,
                total: 10,
            }),
        );
        assert_eq!(
            s,
            Step::Local(Local::Downloading {
                model: QWEN35_9B.id,
                what: "model",
                done: 5,
                total: 10
            })
        );
        let paused = next(s.clone(), Paused("Paused.".into()));
        assert!(matches!(paused, Step::Local(Local::Paused { .. })));
        assert!(matches!(
            next(paused, Download),
            Step::Local(Local::Downloading { .. })
        ));
        let s = next(s, Progress(InstallEvent::Verifying("model")));
        assert_eq!(s, Step::Local(Local::Verifying(QWEN35_9B.id)));
        let s = next(s, Installed);
        assert_eq!(s, Step::Local(Local::Starting(QWEN35_9B.id)));
        let t = next(s.clone(), ServerUp(Ok(())));
        assert_eq!(t, Step::Local(Local::Testing(Route::Local)));
        assert_eq!(
            next(t.clone(), Tested(Ok("OK".into()))),
            Step::Done(Route::Local)
        );
        assert_eq!(
            next(t, Tested(Err("x".into()))),
            Step::Local(Local::Failed("x".into()))
        );
        assert!(matches!(
            next(s, ServerUp(Err("crash".into()))),
            Step::Local(Local::Failed(_))
        ));
    }

    #[test]
    fn local_edges() {
        use Event::*;
        // Not enough disk: Download does nothing.
        let s = run(vec![Pick(Route::Local), Probed(plan(Some(GB), false))]);
        assert_eq!(next(s.clone(), Download), s);
        // Unknown disk space: allowed.
        let s = run(vec![Pick(Route::Local), Probed(plan(None, false))]);
        assert!(matches!(
            next(s, Download),
            Step::Local(Local::Downloading { .. })
        ));
        // Already installed: straight to starting.
        assert_eq!(
            run(vec![Pick(Route::Local), Probed(plan(None, true))]),
            Step::Local(Local::Starting(QWEN35_9B.id))
        );
        // Too weak, then the user's Ollama.
        let w = run(vec![
            Pick(Route::Local),
            ProbedTooWeak {
                why: "weak".into(),
                ollama: Some("qwen3.5:4b".into()),
            },
        ]);
        let o = next(w, UseOllama("qwen3.5:4b".into()));
        assert_eq!(o, Step::Local(Local::Testing(Route::Ollama)));
        assert_eq!(
            next(o, Tested(Ok(String::new()))),
            Step::Done(Route::Ollama)
        );
        // A download error is final until "Try again" (a new Pick).
        let s = run(vec![
            Pick(Route::Local),
            Probed(plan(None, false)),
            Download,
            DownloadFailed("checksum".into()),
        ]);
        assert_eq!(s, Step::Local(Local::Failed("checksum".into())));
        assert_eq!(next(s, Pick(Route::Local)), Step::Local(Local::Probing));
    }

    #[test]
    fn api_key_flow_and_change() {
        use Event::*;
        let s = run(vec![Pick(Route::ApiKey), TestKey]);
        assert_eq!(s, Step::ApiKey(KeyForm::Testing));
        let f = next(s.clone(), Tested(Err("invalid x-api-key".into())));
        assert_eq!(f, Step::ApiKey(KeyForm::Failed("invalid x-api-key".into())));
        assert_eq!(next(f, TestKey), Step::ApiKey(KeyForm::Testing));
        let d = next(s, Tested(Ok("OK".into())));
        assert_eq!(d, Step::Done(Route::ApiKey));
        assert!(!d.open());
        assert_eq!(next(d, Change), Step::Choose);
        // Stray events change nothing.
        assert_eq!(next(Step::Choose, Installed), Step::Choose);
        assert_eq!(next(Step::Choose, Tested(Ok(String::new()))), Step::Choose);
    }

    #[test]
    fn initial_step_from_settings() {
        assert_eq!(Step::initial(&AiSettings::default()), Step::Choose);
        let key = AiSettings {
            api_key: "k".into(),
            ..Default::default()
        };
        assert_eq!(Step::initial(&key), Step::Done(Route::ApiKey));
        assert_eq!(
            Step::initial(&AiSettings::local(QWEN35_4B.id)),
            Step::Done(Route::Local)
        );
        assert_eq!(Step::initial(&AiSettings::local("gone")), Step::Choose);
        let claude = AiSettings {
            route: Some(Route::Claude),
            ..Default::default()
        };
        assert_eq!(Step::initial(&claude), Step::Done(Route::Claude));
        assert_eq!(
            Step::initial(&AiSettings::ollama("qwen3.5:4b")),
            Step::Done(Route::Ollama)
        );
    }

    #[test]
    fn probe_events_and_pill() {
        let hw = Hardware {
            ram: Some(12 * GB),
            gpu: None,
            disk_free: Some(50 * GB),
        };
        let none = |_: &'static ModelEntry| (0, 20_000_000, false);
        match probed_event(&hw, None, None, &none) {
            Event::Probed(p) => {
                assert_eq!(p.model, QWEN35_4B.id);
                assert!(p.warning.is_some());
                assert_eq!(p.need, QWEN35_4B.size_bytes + 20_000_000);
            }
            e => panic!("{e:?}"),
        }
        let half = |m: &'static ModelEntry| (m.size_bytes / 2, 0, false);
        match probed_event(&hw, Some("q".into()), Some(&QWEN35_9B), &half) {
            Event::Probed(p) => {
                assert_eq!(p.model, QWEN35_9B.id);
                assert_eq!(p.resumable, QWEN35_9B.size_bytes / 2);
                assert_eq!(p.need, QWEN35_9B.size_bytes - QWEN35_9B.size_bytes / 2);
                assert_eq!(p.ollama.as_deref(), Some("q"));
            }
            e => panic!("{e:?}"),
        }
        let tiny = Hardware {
            ram: Some(2 * GB),
            ..hw
        };
        assert!(matches!(
            probed_event(&tiny, None, None, &none),
            Event::ProbedTooWeak { .. }
        ));
        let s = AiSettings::local(QWEN35_4B.id);
        assert_eq!(
            pill(&Step::Done(Route::Local), &s, true, 0),
            ("Qwen3.5 4B · local".to_string(), true)
        );
        assert!(!pill(&Step::Done(Route::Local), &s, false, 0).1);
        assert_eq!(pill(&Step::Choose, &s, false, 0).0, "Set up AI");
        assert_eq!(pill(&Step::Choose, &s, false, 2).0, "Agents connected");
        assert_eq!(
            pill(&Step::Done(Route::Claude), &s, false, 1).0,
            "Claude · connected"
        );
    }
}
