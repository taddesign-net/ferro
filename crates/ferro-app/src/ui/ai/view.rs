//! The AI Console conversation: message bubbles (the user's on the right,
//! Ferro AI's on the left with the logo), tool-call steps, the open
//! proposal, the empty state with suggested prompts, *Connect your AI* and
//! *Connected agents*.

use super::connect::AgentApp;
use super::{composer, markdown, Request};
use crate::app::{ChatEntry, ChatLine, FerroApp, ToolStatus};
use crate::theme;
use crate::ui::icons::{self, Icon};
use eframe::egui::{self, RichText, Stroke};
use ferro_core::ElementId;
use serde_json::Value;

/// Prompts offered on an empty conversation.
pub const SUGGESTIONS: [&str; 6] = [
    "Tạo tường 5 m",
    "Đếm sàn theo tầng",
    "Draw a 10 × 8 m house with 3 m walls, a door and two windows",
    "List the walls on each level",
    "What is selected?",
    "Add a level 3.3 m above the top one",
];

/// Longest argument summary on a tool step, in characters.
const SUMMARY_CHARS: usize = 90;
/// Longest JSON shown when a tool step is expanded, in characters.
const JSON_CHARS: usize = 6000;
/// Width of the avatar column, in points.
const AVATAR: f32 = 22.0;

// ------------------------------------------------------------ formatting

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
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

/// Pretty JSON for an expanded step (strings that hold JSON are unpacked
/// first), cut at [`JSON_CHARS`].
pub fn pretty(v: &Value) -> String {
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

/// Keys whose integer values are element ids in tool arguments and results.
const ID_KEYS: [&str; 9] = [
    "element", "elements", "created", "updated", "id", "ids", "level", "host", "view",
];

/// Element ids named in a tool call's arguments and result (in order, no
/// repeats, at most 12).
pub fn element_refs(args: &Value, result: &Value) -> Vec<u64> {
    fn walk(v: &Value, under_id: bool, out: &mut Vec<u64>) {
        match v {
            Value::Number(n) if under_id => {
                if let Some(i) = n.as_u64() {
                    if !out.contains(&i) {
                        out.push(i);
                    }
                }
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, under_id, out)),
            Value::Object(m) => {
                for (k, x) in m {
                    walk(x, ID_KEYS.contains(&k.as_str()), out);
                }
            }
            Value::String(s) if s.starts_with('{') => {
                if let Ok(inner) = serde_json::from_str::<Value>(s) {
                    walk(&inner, false, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    walk(args, false, &mut out);
    walk(result, false, &mut out);
    out.truncate(12);
    out
}

/// "just now", "5 min ago", "3 h ago" or "2 days ago" for `at_ms` seen at `now_ms`.
pub fn ago(now_ms: u64, at_ms: u64) -> String {
    let s = now_ms.saturating_sub(at_ms) / 1000;
    match s {
        0..=44 => "just now".into(),
        45..=3599 => format!("{} min ago", (s / 60).max(1)),
        3600..=86_399 => format!("{} h ago", s / 3600),
        _ => format!("{} days ago", s / 86_400),
    }
}

// ------------------------------------------------------------ scrollback

/// Draw the conversation.
pub(super) fn scrollback(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.add_space(4.0);
            if !app.console.agents.is_empty() {
                agents_strip(app, ui);
            }
            let first_run = !app.chat.settings.is_ready() && app.console.agents.is_empty();
            if app.console.show_connect || (first_run && app.chat.lines.is_empty()) {
                connect_card(app, ui, actions);
            }
            if app.chat.lines.is_empty() {
                empty_state(app, ui, actions);
            }
            let now = crate::app::now_ms();
            let last_user = app
                .chat
                .lines
                .iter()
                .rposition(|e| matches!(e.line, ChatLine::User { .. }));
            let n = app.chat.lines.len();
            let mut i = 0;
            let mut avatar_shown = false;
            while i < n {
                let at = app.chat.lines[i].at_ms;
                let is_last = i + 1 == n;
                let can_retry = !app.chat.busy && last_user.is_some_and(|u| u < i);
                match app.chat.lines[i].line.clone() {
                    ChatLine::User {
                        text, attachments, ..
                    } => {
                        avatar_shown = false;
                        user_bubble(app, ui, &text, &attachments, now, at);
                    }
                    ChatLine::Assistant(t) => {
                        let streaming = app.chat.streaming == Some(i);
                        assistant_row(ui, !avatar_shown, |ui| {
                            assistant_bubble(
                                ui,
                                &t,
                                streaming,
                                now,
                                at,
                                is_last && can_retry,
                                actions,
                            )
                        });
                        avatar_shown = true;
                    }
                    ChatLine::Tool { .. } => {
                        let end = (i..n)
                            .find(|&j| !matches!(app.chat.lines[j].line, ChatLine::Tool { .. }))
                            .unwrap_or(n);
                        let group: Vec<ChatEntry> = app.chat.lines[i..end].to_vec();
                        let live = app.chat.busy && end == n;
                        assistant_row(ui, !avatar_shown, |ui| {
                            tool_group(app, ui, i, &group, live, actions)
                        });
                        avatar_shown = true;
                        i = end;
                        continue;
                    }
                    ChatLine::Error(m) => {
                        assistant_row(ui, !avatar_shown, |ui| {
                            error_bubble(ui, &m, is_last && can_retry, actions)
                        });
                        avatar_shown = true;
                    }
                    ChatLine::Note(m) => note(ui, &m),
                }
                i += 1;
            }
            if app.chat.busy && app.chat.streaming.is_none() {
                assistant_row(ui, !avatar_shown, thinking);
            }
            if app.proposal.is_some() {
                proposal_card(app, ui, actions);
            }
            ui.add_space(6.0);
        });
}

/// The small Ferro avatar (the logo on a soft tile).
fn avatar(ui: &mut egui::Ui) {
    let t = theme::of(ui);
    let (r, _) = ui.allocate_exact_size(egui::vec2(AVATAR, AVATAR), egui::Sense::hover());
    ui.painter().rect_filled(r, 6.0, t.primary_tint);
    crate::logo::paint_logo_in(ui.painter(), r.shrink(3.0));
}

/// A left-side row: the avatar (or its space) and `add` beside it.
fn assistant_row(ui: &mut egui::Ui, with_avatar: bool, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if with_avatar {
            avatar(ui);
        } else {
            ui.add_space(AVATAR);
        }
        ui.vertical(|ui| {
            ui.set_max_width((ui.available_width() * 0.96).max(80.0));
            add(ui);
        });
    });
}

fn user_bubble(
    app: &mut FerroApp,
    ui: &mut egui::Ui,
    text: &str,
    attachments: &[super::attach::Attachment],
    now: u64,
    at: u64,
) {
    let t = theme::of(ui);
    let avail = ui.available_width();
    let max_w = (avail * 0.85).max(60.0);
    if !attachments.is_empty() {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            for a in attachments.iter().rev() {
                composer::chip(ui, &mut app.console, a, 96.0);
            }
        });
    }
    if text.trim().is_empty() {
        return;
    }
    let font = egui::FontId::proportional(markdown::TEXT_SIZE);
    let galley = ui.fonts_mut(|f| f.layout(text.to_string(), font.clone(), t.text, max_w - 22.0));
    let w = galley.size().x.ceil() + 1.0;
    let resp = ui
        .horizontal_top(|ui| {
            ui.add_space((avail - w - 22.0).max(0.0));
            egui::Frame::new()
                .fill(t.primary.gamma_multiply(0.12))
                .corner_radius(10.0)
                .inner_margin(egui::Margin::symmetric(11, 8))
                .show(ui, |ui| {
                    ui.set_max_width(w);
                    ui.add(
                        egui::Label::new(RichText::new(text).font(font).color(t.text))
                            .wrap()
                            .selectable(true),
                    );
                })
                .response
        })
        .inner;
    if ui.rect_contains_pointer(resp.rect) {
        resp.on_hover_text(ago(now, at));
    }
}

fn assistant_bubble(
    ui: &mut egui::Ui,
    text: &str,
    streaming: bool,
    now: u64,
    at: u64,
    retry: bool,
    actions: &mut Vec<Request>,
) {
    let t = theme::of(ui);
    let r = egui::Frame::new()
        .fill(t.surface)
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(11, 8))
        .show(ui, |ui| {
            markdown::show(ui, text);
            if streaming {
                ui.add(egui::Spinner::new().size(10.0));
            }
        })
        .response;
    if streaming {
        return;
    }
    let row = egui::Rect::from_min_size(
        r.rect.left_bottom(),
        egui::vec2(r.rect.width().max(200.0), 18.0),
    );
    let show = retry || ui.rect_contains_pointer(r.rect.union(row));
    ui.horizontal(|ui| {
        ui.set_height(14.0);
        ui.spacing_mut().item_spacing.x = 10.0;
        if !show {
            return;
        }
        ui.label(RichText::new(ago(now, at)).small().color(t.text_weak));
        if small_link(ui, "Copy")
            .on_hover_text("Copy the answer")
            .clicked()
        {
            ui.ctx().copy_text(text.to_string());
        }
        if retry && small_link(ui, "Retry").on_hover_text("Ask again").clicked() {
            actions.push(Request::Retry);
        }
    });
}

fn small_link(ui: &mut egui::Ui, s: &str) -> egui::Response {
    let t = theme::of(ui);
    ui.add(egui::Button::new(RichText::new(s).small().color(t.primary)).frame(false))
}

fn error_bubble(ui: &mut egui::Ui, m: &str, retry: bool, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    let err = ui.visuals().error_fg_color;
    egui::Frame::new()
        .fill(t.surface)
        .stroke(Stroke::new(1.0, err.gamma_multiply(0.6)))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(11, 8))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(m).color(err))
                    .wrap()
                    .selectable(true),
            );
            if retry && small_link(ui, "Retry").on_hover_text("Ask again").clicked() {
                actions.push(Request::Retry);
            }
        });
}

fn note(ui: &mut egui::Ui, m: &str) {
    let t = theme::of(ui);
    egui::Frame::new()
        .stroke(Stroke::new(1.0, t.line))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            markdown::show(ui, m);
        });
}

fn thinking(ui: &mut egui::Ui) {
    let t = theme::of(ui);
    let dots = (ui.input(|i| i.time) * 2.5) as usize % 4;
    ui.horizontal(|ui| {
        ui.add(egui::Spinner::new().size(12.0).color(t.accent));
        ui.label(
            RichText::new(format!("Ferro AI is thinking{}", ".".repeat(dots))).color(t.text_weak),
        );
    });
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(400));
}

/// A painted status mark the size of a text line.
fn status_mark(ui: &mut egui::Ui, status: ToolStatus) {
    let t = theme::of(ui);
    let h = 14.0;
    if status == ToolStatus::Running {
        ui.add(egui::Spinner::new().size(h).color(t.accent));
        return;
    }
    let (r, _) = ui.allocate_exact_size(egui::vec2(h, h), egui::Sense::hover());
    let (icon, c) = match status {
        ToolStatus::Ok => (Icon::Accept, t.primary),
        _ => (Icon::Reject, ui.visuals().error_fg_color),
    };
    icons::paint_mono(ui.painter(), r.shrink(1.0), icon, c);
}

fn tool_group(
    app: &FerroApp,
    ui: &mut egui::Ui,
    first: usize,
    group: &[ChatEntry],
    live: bool,
    actions: &mut Vec<Request>,
) {
    let t = theme::of(ui);
    let failed = group
        .iter()
        .filter(|e| {
            matches!(
                e.line,
                ChatLine::Tool {
                    status: ToolStatus::Failed,
                    ..
                }
            )
        })
        .count();
    let id = egui::Id::unique(("ai_steps", first, group.first().map(|e| e.at_ms)));
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(live);
    let n = group.len();
    let mut head = format!(
        "{} {}",
        if live { "Working:" } else { "Did" },
        if n == 1 {
            "1 step".to_string()
        } else {
            format!("{n} steps")
        }
    );
    if failed > 0 {
        head.push_str(&format!(" · {failed} failed"));
    }
    let r = ui
        .add(
            egui::Label::new(RichText::new(head).small().color(t.text_weak))
                .sense(egui::Sense::click()),
        )
        .on_hover_text(if open {
            "Hide the steps"
        } else {
            "Show the steps"
        });
    if r.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    if !open {
        return;
    }
    let top = ui.cursor().min;
    ui.horizontal_top(|ui| {
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            for (k, e) in group.iter().enumerate() {
                if let ChatLine::Tool {
                    name,
                    status,
                    args,
                    result,
                } = &e.line
                {
                    tool_step(
                        app,
                        ui,
                        (first + k, e.at_ms),
                        name,
                        *status,
                        args,
                        result,
                        actions,
                    );
                }
            }
        });
    });
    let bottom = ui.min_rect().bottom();
    ui.painter().line_segment(
        [
            egui::pos2(top.x + 1.0, top.y),
            egui::pos2(top.x + 1.0, bottom),
        ],
        Stroke::new(2.0, t.line),
    );
}

#[allow(clippy::too_many_arguments)]
fn tool_step(
    app: &FerroApp,
    ui: &mut egui::Ui,
    key: (usize, u64),
    name: &str,
    status: ToolStatus,
    args: &Value,
    result: &Value,
    actions: &mut Vec<Request>,
) {
    let t = theme::of(ui);
    let id = egui::Id::unique(("ai_step", key));
    let open = ui.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        status_mark(ui, status);
        ui.label(
            RichText::new(if name.is_empty() { "tool" } else { name })
                .monospace()
                .color(t.primary_deep),
        );
        ui.add(
            egui::Label::new(
                RichText::new(args_summary(args, SUMMARY_CHARS))
                    .small()
                    .color(t.text_weak),
            )
            .truncate()
            .selectable(false),
        );
    });
    let resp = row
        .response
        .interact(egui::Sense::click())
        .on_hover_text(if open {
            "Hide the details"
        } else {
            "Show the arguments, the result and the elements"
        });
    if resp.hovered() {
        ui.painter().rect_filled(
            resp.rect.expand(1.0),
            4.0,
            t.primary_tint.gamma_multiply(0.6),
        );
    }
    if resp.clicked() {
        ui.data_mut(|d| d.insert_temp(id, !open));
    }
    let refs: Vec<ElementId> = element_refs(args, result)
        .into_iter()
        .map(ElementId)
        .filter(|id| app.doc().contains(*id))
        .collect();
    if !refs.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(19.0);
            for e in &refs {
                let label = app.doc().get(*e).map(|el| el.label()).unwrap_or_default();
                if ui
                    .add(
                        egui::Button::new(RichText::new(label).small().color(t.primary))
                            .corner_radius(6.0),
                    )
                    .on_hover_text("Select and zoom to this element")
                    .clicked()
                {
                    actions.push(Request::ShowElement(*e));
                }
            }
        });
    }
    if open {
        ui.indent(id, |ui| {
            ui.label(RichText::new("arguments").small().color(t.text_weak));
            json_block(ui, &pretty(args));
            if status != ToolStatus::Running {
                ui.label(
                    RichText::new(if status == ToolStatus::Ok {
                        "result"
                    } else {
                        "error"
                    })
                    .small()
                    .color(t.text_weak),
                );
                json_block(ui, &pretty(result));
            }
        });
    }
}

fn json_block(ui: &mut egui::Ui, s: &str) {
    let t = theme::of(ui);
    egui::Frame::new()
        .fill(t.primary_tint)
        .corner_radius(6.0)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.add(
                egui::Label::new(RichText::new(s).monospace().size(11.0).color(t.text))
                    .wrap()
                    .selectable(true),
            );
        });
}

fn proposal_card(app: &FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let Some(p) = &app.proposal else { return };
    let t = theme::of(ui);
    egui::Frame::new()
        .stroke(Stroke::new(1.0, t.accent))
        .fill(t.accent.gamma_multiply(0.08))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::symmetric(11, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Proposal").strong().color(t.accent));
            ui.label(
                RichText::new(format!(
                    "{} change(s) from {} wait for your review.",
                    p.steps, p.agent
                ))
                .color(t.text),
            );
            ui.horizontal(|ui| {
                let accept = egui::Button::new(RichText::new("Accept").color(t.on_accent))
                    .fill(t.accent)
                    .corner_radius(6.0);
                if ui
                    .add(accept)
                    .on_hover_text("Keep the changes (one undo step)")
                    .clicked()
                {
                    actions.push(Request::Accept);
                }
                if ui
                    .add(egui::Button::new("Reject").corner_radius(6.0))
                    .on_hover_text("Undo the changes")
                    .clicked()
                {
                    actions.push(Request::Reject);
                }
            });
        });
}

fn empty_state(app: &FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    ui.add_space(12.0);
    ui.vertical_centered(|ui| {
        crate::logo::paint_logo(ui, 44.0);
        ui.label(RichText::new("Ferro AI").size(17.0).color(t.text));
        ui.label(
            RichText::new(
                "Describe what to model or ask about the project. Changes come back as a proposal you accept or reject.",
            )
            .color(t.text_weak),
        );
    });
    ui.add_space(6.0);
    let ready = app.chat.settings.is_ready();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for s in SUGGESTIONS {
            let b = egui::Button::new(RichText::new(s).color(t.primary_deep))
                .fill(t.primary_tint)
                .corner_radius(8.0);
            let r = ui.add(b).on_hover_text(if ready {
                "Send this"
            } else {
                "Put this in the input (connect a model to send)"
            });
            if r.clicked() {
                actions.push(Request::Suggest(s.to_string()));
            }
        }
    });
}

fn agents_strip(app: &FerroApp, ui: &mut egui::Ui) {
    let t = theme::of(ui);
    let now = crate::app::now_ms();
    egui::Frame::new()
        .fill(t.surface)
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::CollapsingHeader::new(
                RichText::new(format!("Connected agents ({})", app.console.agents.len()))
                    .small()
                    .color(t.text),
            )
            .id_salt("ai_agents")
            .default_open(true)
            .show(ui, |ui| {
                for a in &app.console.agents {
                    let live = now.saturating_sub(a.last_ms) < super::LIVE_MS;
                    ui.horizontal(|ui| {
                        let (r, _) =
                            ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                        ui.painter().circle_filled(
                            r.center(),
                            4.0,
                            if live { t.primary } else { t.line },
                        );
                        ui.label(RichText::new(&a.name).color(t.text));
                        if !a.version.is_empty() {
                            ui.label(RichText::new(&a.version).small().color(t.text_weak));
                        }
                        ui.label(
                            RichText::new(format!("{} calls · {}", a.calls, ago(now, a.last_ms)))
                                .small()
                                .color(t.text_weak),
                        );
                    });
                    for c in app
                        .console
                        .activity
                        .iter()
                        .rev()
                        .filter(|c| c.agent == a.name)
                        .take(5)
                    {
                        ui.horizontal(|ui| {
                            ui.add_space(16.0);
                            status_mark(
                                ui,
                                if c.ok {
                                    ToolStatus::Ok
                                } else {
                                    ToolStatus::Failed
                                },
                            );
                            ui.label(
                                RichText::new(&c.tool)
                                    .monospace()
                                    .small()
                                    .color(t.primary_deep),
                            );
                            ui.label(RichText::new(ago(now, c.at_ms)).small().color(t.text_weak));
                        });
                    }
                }
            });
        });
}

/// One big choice button of *Connect your AI*.
fn big_button(ui: &mut egui::Ui, title: &str, sub: &str) -> egui::Response {
    let t = theme::of(ui);
    egui::Frame::new()
        .fill(t.bg)
        .stroke(Stroke::new(1.0, t.line))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).color(t.primary_deep).size(13.5));
            ui.label(RichText::new(sub).small().color(t.text_weak));
        })
        .response
        .interact(egui::Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn connect_card(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    egui::Frame::new()
        .fill(t.surface)
        .stroke(Stroke::new(1.0, t.line))
        .corner_radius(10.0)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("Connect your AI").size(15.0).color(t.text));
                if app.console.show_connect {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if small_link(ui, "Close").clicked() {
                            app.console.show_connect = false;
                        }
                    });
                }
            });
            let det = app.console.detected.clone().unwrap_or_default();
            if big_button(
                ui,
                "Use my Claude subscription",
                "Add Ferro to Claude Code or Claude Desktop, then chat there: Claude drives this Ferro.",
            )
            .clicked()
            {
                app.console.connect_open = Some(AgentApp::ClaudeCode);
            }
            if app.console.connect_open == Some(AgentApp::ClaudeCode) {
                ui.indent("ai_connect_claude", |ui| {
                    register_row(app, ui, AgentApp::ClaudeCode, det.claude_cli.as_deref(), actions);
                    match &det.desktop_config {
                        Some(p) => {
                            ui.label(RichText::new(format!("Claude Desktop: {}", p.display())).small().color(t.text_weak));
                            if app.console.desktop_preview.is_none() {
                                if ui.button("Add Ferro to Claude Desktop…").clicked() {
                                    actions.push(Request::PreviewDesktop);
                                }
                            } else {
                                desktop_preview(app, ui, actions);
                            }
                        }
                        None => {
                            ui.label(RichText::new("Claude Desktop not found.").small().color(t.text_weak));
                        }
                    }
                });
            }
            if big_button(
                ui,
                "Use my ChatGPT subscription",
                "Add Ferro to the Codex CLI, then chat there: Codex drives this Ferro.",
            )
            .clicked()
            {
                app.console.connect_open = Some(AgentApp::Codex);
            }
            if app.console.connect_open == Some(AgentApp::Codex) {
                ui.indent("ai_connect_codex", |ui| {
                    register_row(app, ui, AgentApp::Codex, det.codex_cli.as_deref(), actions);
                });
            }
            if big_button(
                ui,
                "API key",
                "Chat here with your own Anthropic or OpenAI key, or a local model (Ollama).",
            )
            .clicked()
            {
                app.chat.show_settings = true;
            }
            if let Some((ok, m)) = &app.console.connect_note {
                let c = if *ok { t.primary } else { ui.visuals().error_fg_color };
                ui.add(egui::Label::new(RichText::new(m).small().color(c)).wrap());
            }
            ui.label(
                RichText::new(
                    "Ferro never signs in to claude.ai or ChatGPT: your subscription stays in Anthropic's or OpenAI's own app, which talks to Ferro through MCP and Ferro Link.",
                )
                .small()
                .italics()
                .color(t.text_weak),
            );
        });
}

fn register_row(
    app: &FerroApp,
    ui: &mut egui::Ui,
    which: AgentApp,
    cli: Option<&std::path::Path>,
    actions: &mut Vec<Request>,
) {
    let t = theme::of(ui);
    let Some(cli) = cli else {
        let how = match which {
            AgentApp::Codex => "Codex CLI not found. Install it (npm i -g @openai/codex), sign in with ChatGPT, then press Detect again.",
            _ => "Claude Code not found. Install it (claude.ai/download or npm i -g @anthropic-ai/claude-code), then press Detect again.",
        };
        ui.label(RichText::new(how).small().color(t.text_weak));
        if ui.small_button("Detect again").clicked() {
            actions.push(Request::Detect);
        }
        return;
    };
    let call = match which {
        AgentApp::Codex => super::connect::codex_add(cli, &super::connect::mcp_server_path()),
        _ => super::connect::claude_code_add(cli, &super::connect::mcp_server_path()),
    };
    ui.label(
        RichText::new(call.display())
            .monospace()
            .small()
            .color(t.text),
    );
    let busy = app.console.registering;
    if ui
        .add_enabled(
            !busy,
            egui::Button::new(format!("Add Ferro to {}", which.label())),
        )
        .on_hover_text("Runs the command above once")
        .clicked()
    {
        actions.push(Request::Register(which));
    }
}

fn desktop_preview(app: &FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let Some((path, text)) = &app.console.desktop_preview else {
        return;
    };
    let t = theme::of(ui);
    ui.label(
        RichText::new(format!(
            "This will be written to {} (the old file is kept as .bak):",
            path.display()
        ))
        .small()
        .color(t.text_weak),
    );
    egui::ScrollArea::vertical()
        .id_salt("ai_desktop_preview")
        .max_height(160.0)
        .show(ui, |ui| json_block(ui, text));
    ui.horizontal(|ui| {
        if ui.button("Write").clicked() {
            actions.push(Request::WriteDesktop);
        }
        if ui.button("Cancel").clicked() {
            actions.push(Request::CancelDesktop);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn args_summary_is_compact() {
        let args = json!({"start": [0.0, 0.0, 0.0], "end": [5000.0, 0.0, 0.0], "height": 3000.5});
        assert_eq!(
            args_summary(&args, 200),
            "{end: [5000, 0, 0], height: 3000.5, start: [0, 0, 0]}"
        );
        assert_eq!(args_summary(&json!({}), 50), "{}");
        assert_eq!(args_summary(&Value::Null, 50), "{}");
        let args = json!({"name": "a".repeat(40), "ids": [1, 2, 3, 4, 5]});
        let s = args_summary(&args, 200);
        assert!(s.contains("ids: [5 items]"), "{s}");
        assert!(s.contains(&format!("\"{}…\"", "a".repeat(23))), "{s}");
    }

    #[test]
    fn args_summary_cuts_at_max() {
        let args = json!({"points": [[0, 0], [1, 1]], "label": "long label text here"});
        let s = args_summary(&args, 20);
        assert_eq!(s.chars().count(), 20);
        assert!(s.ends_with('…'));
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
    fn element_refs_come_from_id_keys() {
        let args = json!({"elements": [3, 4], "vector": [1000, 0, 0]});
        let result = json!({"result": {"created": [9], "count": 2, "element": 3}});
        assert_eq!(element_refs(&args, &result), vec![3, 4, 9]);
        let packed = Value::String("{\"element\": 12}".into());
        assert_eq!(element_refs(&Value::Null, &packed), vec![12]);
        assert!(element_refs(&json!({"distance": 5}), &json!({"error": "x"})).is_empty());
        let many = json!({"ids": (0..40).collect::<Vec<u64>>()});
        assert_eq!(element_refs(&many, &Value::Null).len(), 12);
    }

    #[test]
    fn ago_reads_well() {
        assert_eq!(ago(10_000, 10_000), "just now");
        assert_eq!(ago(100_000, 0), "1 min ago");
        assert_eq!(ago(3_600_000, 0), "1 h ago");
        assert_eq!(ago(3 * 86_400_000, 0), "3 days ago");
        assert_eq!(ago(0, 5_000), "just now");
    }
}
