//! The AI Console composer: the multiline input with history, the `/`
//! command popup, the `@` mention popup and the attachment row.
//!
//! Keys: Enter sends, Shift+Enter starts a new line, Up / Down recall earlier
//! input (or move in an open popup), Tab or Enter picks from a popup, Esc
//! closes the popup or clears the input.

use super::attach::{Attachment, AttachmentBody};
use super::{ConsoleState, Request};
use crate::app::FerroApp;
use crate::theme;
use eframe::egui::{self, Key, Modifiers, RichText, Stroke};
use ferro_core::{Category, Document, ElementId};

// ------------------------------------------------------------ history

/// Input history with shell-style ↑ / ↓ recall.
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
    /// `current` is the input text, kept as the draft on the first step.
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

/// A console command typed in the composer (a line starting with `/`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slash {
    /// `/help`: list commands and keys.
    Help,
    /// `/clear`: clear the conversation.
    Clear,
    /// `/model [name]`: show the provider and model, or switch the model.
    Model(Option<String>),
    /// `/connect`: show *Connect your AI*.
    Connect,
    /// `/capture`: attach a capture of the viewport.
    Capture,
    /// `/agents`: list agents connected through Ferro Link.
    Agents,
    /// `/settings`: open *Chat settings*.
    Settings,
    /// Anything else starting with `/` (the command word, without `/`).
    Unknown(String),
}

/// Commands offered by the `/` popup: name and what it does.
pub const SLASH_COMMANDS: [(&str, &str); 7] = [
    ("/help", "Commands and keys"),
    ("/clear", "Clear the conversation"),
    ("/model", "Show or switch the model: /model <name>"),
    ("/connect", "Connect Claude, ChatGPT (Codex) or an API key"),
    ("/capture", "Attach a capture of the viewport"),
    ("/agents", "Agents connected through Ferro Link"),
    ("/settings", "Chat settings: provider, model, endpoint, key"),
];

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
        "clear" | "cls" | "new" => Slash::Clear,
        "model" => Slash::Model(arg),
        "connect" | "login" => Slash::Connect,
        "capture" => Slash::Capture,
        "agents" => Slash::Agents,
        "settings" | "config" => Slash::Settings,
        _ => Slash::Unknown(word),
    })
}

/// Commands matching the input while it is a lone `/word` (no space yet).
pub fn slash_matches(input: &str) -> Vec<(&'static str, &'static str)> {
    if !input.starts_with('/') || input.chars().any(char::is_whitespace) {
        return Vec::new();
    }
    let word = input.to_ascii_lowercase();
    SLASH_COMMANDS
        .iter()
        .copied()
        .filter(|(c, _)| c.starts_with(&word))
        .collect()
}

/// Text of `/help`.
pub const HELP: &str = "\
**Commands**
- `/help` this list
- `/clear` clear the conversation
- `/model [name]` show the provider and model, or switch to *name*
- `/connect` use your Claude or ChatGPT subscription, or an API key
- `/capture` attach a capture of the viewport
- `/agents` agents connected through Ferro Link
- `/settings` chat settings (provider, model, endpoint, key)

**Keys**: Enter send · Shift+Enter new line · Up / Down history · `@` mention an element, level or view · paste or drop images";

// ------------------------------------------------------------ mentions

/// Something the user can `@`-mention: an element, level or view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mention {
    /// Text after `@` (the element's label).
    pub label: String,
    /// Its category.
    pub category: Category,
    /// Its id.
    pub id: ElementId,
}

/// Mentionable elements of `doc`: levels, then views, then the rest
/// (materials, phases and design options left out).
pub fn mention_candidates(doc: &Document) -> Vec<Mention> {
    let rank = |c: Category| match c {
        Category::Levels => 0,
        Category::Views => 1,
        _ => 2,
    };
    let mut v: Vec<Mention> = doc
        .elements()
        .filter(|e| {
            !matches!(
                e.category,
                Category::Materials | Category::Phases | Category::DesignOptions
            )
        })
        .map(|e| Mention {
            label: e.label(),
            category: e.category,
            id: e.id,
        })
        .collect();
    v.sort_by(|a, b| {
        rank(a.category)
            .cmp(&rank(b.category))
            .then(a.id.cmp(&b.id))
    });
    v
}

/// Longest mention query, in characters.
const MAX_QUERY: usize = 40;

/// The `@query` being typed before the cursor (char index): the char index
/// of `@` and the query. `@` must start the text or follow whitespace.
pub fn mention_query(text: &str, cursor: usize) -> Option<(usize, String)> {
    let chars: Vec<char> = text.chars().collect();
    let cursor = cursor.min(chars.len());
    let mut i = cursor;
    while i > 0 {
        i -= 1;
        let c = chars[i];
        if c == '\n' || cursor - i > MAX_QUERY + 1 {
            return None;
        }
        if c == '@' {
            if i > 0 && !chars[i - 1].is_whitespace() {
                return None;
            }
            return Some((i, chars[i + 1..cursor].iter().collect()));
        }
    }
    None
}

/// Candidates whose label contains `query` (case-insensitive), labels that
/// start with it first; at most `max`.
pub fn mention_matches<'a>(cands: &'a [Mention], query: &str, max: usize) -> Vec<&'a Mention> {
    let q = query.to_lowercase();
    let (mut first, mut rest): (Vec<&Mention>, Vec<&Mention>) = cands
        .iter()
        .filter(|m| m.label.to_lowercase().contains(&q))
        .partition(|m| m.label.to_lowercase().starts_with(&q));
    first.append(&mut rest);
    first.truncate(max);
    first
}

/// `text` with the chars `start..cursor` replaced by `@label ` and the new
/// cursor (char index after the inserted space).
pub fn insert_mention(text: &str, start: usize, cursor: usize, label: &str) -> (String, usize) {
    let chars: Vec<char> = text.chars().collect();
    let (start, cursor) = (start.min(chars.len()), cursor.min(chars.len()).max(start));
    let mut out: String = chars[..start].iter().collect();
    out.push('@');
    out.push_str(label);
    out.push(' ');
    let at = out.chars().count();
    out.extend(&chars[cursor..]);
    (out, at)
}

/// A note for the model naming what `@label`s in `text` refer to, longest
/// labels first so `@L10` is not read as `@L1`. `None` without mentions.
pub fn mention_context(text: &str, cands: &[Mention]) -> Option<String> {
    let mut sorted: Vec<&Mention> = cands.iter().collect();
    sorted.sort_by_key(|m| std::cmp::Reverse(m.label.chars().count()));
    let mut rest = text.to_string();
    let mut found: Vec<&Mention> = Vec::new();
    for m in sorted {
        let tag = format!("@{}", m.label);
        if rest.contains(&tag) {
            rest = rest.replace(&tag, " ");
            found.push(m);
        }
    }
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|m| text.find(&format!("@{}", m.label)));
    let parts: Vec<String> = found
        .iter()
        .map(|m| format!("@{} = {} element id {}", m.label, m.category, m.id.0))
        .collect();
    Some(format!("(Mentioned: {}.)", parts.join("; ")))
}

// ------------------------------------------------------------ drawing

/// Most rows of the input before it scrolls.
const MAX_INPUT_ROWS: usize = 8;
/// Most entries in the mention popup.
const MAX_MENTIONS: usize = 8;

/// What an open popup offers.
enum Popup {
    Slash(Vec<(&'static str, &'static str)>),
    Mention(usize, Vec<Mention>),
}

impl Popup {
    fn len(&self) -> usize {
        match self {
            Popup::Slash(v) => v.len(),
            Popup::Mention(_, v) => v.len(),
        }
    }
}

fn open_popup(app: &FerroApp) -> Option<Popup> {
    let c = &app.console;
    if c.popup_dismissed.as_deref() == Some(app.chat.input.as_str()) {
        return None;
    }
    let slash = slash_matches(&app.chat.input);
    if !slash.is_empty() {
        return Some(Popup::Slash(slash));
    }
    let cursor = c.cursor.unwrap_or(app.chat.input.chars().count());
    let (start, q) = mention_query(&app.chat.input, cursor)?;
    let cands = mention_candidates(app.doc());
    let hits: Vec<Mention> = mention_matches(&cands, &q, MAX_MENTIONS)
        .into_iter()
        .cloned()
        .collect();
    (!hits.is_empty()).then_some(Popup::Mention(start, hits))
}

/// Draw the composer (attachments row, popup, input, buttons).
pub(super) fn composer(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    let id = egui::Id::unique("ai_console_input");
    if let Some(n) = &app.console.notice {
        ui.label(RichText::new(n).small().color(ui.visuals().error_fg_color));
    }
    let popup = open_popup(app);
    if let Some(p) = &popup {
        app.console.popup_sel = app.console.popup_sel.min(p.len().saturating_sub(1));
        popup_list(app, ui, p, actions);
    }
    let focused = ui.memory(|m| m.has_focus(id));
    let mut set_cursor: Option<usize> = None;
    if focused {
        let single_line = !app.chat.input.contains('\n');
        let has_popup = popup.as_ref().is_some_and(|p| p.len() > 0);
        let (enter, tab, esc, up, down) = ui.input_mut(|i| {
            let enter = !i.modifiers.shift && i.consume_key(Modifiers::NONE, Key::Enter);
            let tab = has_popup && i.consume_key(Modifiers::NONE, Key::Tab);
            let esc = i.consume_key(Modifiers::NONE, Key::Escape);
            let arrows = has_popup || single_line;
            let up = arrows && i.consume_key(Modifiers::NONE, Key::ArrowUp);
            let down = arrows && i.consume_key(Modifiers::NONE, Key::ArrowDown);
            (enter, tab, esc, up, down)
        });
        if let (Some(p), true) = (&popup, has_popup) {
            let n = p.len();
            if up {
                app.console.popup_sel = (app.console.popup_sel + n - 1) % n;
            }
            if down {
                app.console.popup_sel = (app.console.popup_sel + 1) % n;
            }
            if esc {
                app.console.popup_dismissed = Some(app.chat.input.clone());
            }
            if enter || tab {
                set_cursor = pick(app, p, app.console.popup_sel, enter, actions);
            }
        } else {
            if enter {
                actions.push(Request::Submit);
            }
            if esc {
                if app.chat.input.is_empty() {
                    ui.memory_mut(|m| m.surrender_focus(id));
                }
                app.chat.input.clear();
                app.console.history.reset();
            }
            let recalled = if up {
                app.console.history.up(&app.chat.input)
            } else if down {
                app.console.history.down()
            } else {
                None
            };
            if let Some(r) = recalled {
                set_cursor = Some(r.chars().count());
                app.chat.input = r;
            }
        }
    }
    egui::Frame::new()
        .fill(t.bg)
        .stroke(Stroke::new(1.0, if focused { t.primary } else { t.line }))
        .corner_radius(9.0)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            if !app.chat.attachments.is_empty() || app.console.pending > 0 {
                attachment_row(app, ui);
            }
            let rows = (app.chat.input.lines().count()
                + usize::from(app.chat.input.ends_with('\n')))
            .clamp(1, MAX_INPUT_ROWS);
            let hint = if app.chat.busy {
                "Waiting for the answer… (/ commands still work)"
            } else {
                "Ask Ferro AI, type / for commands, @ to mention"
            };
            let out = egui::TextEdit::multiline(&mut app.chat.input)
                .id(id)
                .frame(egui::Frame::NONE)
                .desired_rows(rows)
                .desired_width(f32::INFINITY)
                .font(egui::FontId::proportional(13.0))
                .event_filter(egui::EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    tab: false,
                    escape: true,
                })
                .hint_text(RichText::new(hint).color(t.text_weak))
                .show(ui);
            if out.response.changed() {
                app.console.popup_dismissed = None;
                app.console.popup_sel = 0;
            }
            app.console.cursor = out.cursor_range.map(|r| r.primary.index.0);
            if app.console.focus_input {
                app.console.focus_input = false;
                out.response.request_focus();
            }
            if let Some(at) = set_cursor {
                let mut state = out.state;
                let c = egui::text::CCursor::new(at);
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(c)));
                state.store(ui.ctx(), id);
                app.console.cursor = Some(at);
                if !out.response.has_focus() {
                    out.response.request_focus();
                }
            }
            ui.horizontal(|ui| buttons(app, ui, actions));
        });
}

/// Apply popup entry `sel`; the new cursor when the text changed in place.
fn pick(
    app: &mut FerroApp,
    p: &Popup,
    sel: usize,
    run: bool,
    actions: &mut Vec<Request>,
) -> Option<usize> {
    match p {
        Popup::Slash(v) => {
            let (cmd, _) = v.get(sel)?;
            if *cmd == "/model" || !run {
                app.chat.input = format!("{cmd} ");
                app.console.popup_dismissed = Some(app.chat.input.clone());
                Some(app.chat.input.chars().count())
            } else {
                app.chat.input = cmd.to_string();
                actions.push(Request::Submit);
                None
            }
        }
        Popup::Mention(start, v) => {
            let m = v.get(sel)?;
            let cursor = app.console.cursor.unwrap_or(app.chat.input.chars().count());
            let (text, at) = insert_mention(&app.chat.input, *start, cursor, &m.label);
            app.chat.input = text;
            app.console.popup_dismissed = Some(app.chat.input.clone());
            Some(at)
        }
    }
}

fn popup_list(app: &mut FerroApp, ui: &mut egui::Ui, p: &Popup, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    let mut clicked = None;
    egui::Frame::new()
        .fill(t.surface)
        .stroke(Stroke::new(1.0, t.line))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::same(4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let rows: Vec<(String, String)> = match p {
                Popup::Slash(v) => v
                    .iter()
                    .map(|(c, d)| (c.to_string(), d.to_string()))
                    .collect(),
                Popup::Mention(_, v) => v
                    .iter()
                    .map(|m| {
                        (
                            format!("@{}", m.label),
                            format!("{} · id {}", m.category, m.id.0),
                        )
                    })
                    .collect(),
            };
            for (i, (name, what)) in rows.iter().enumerate() {
                let sel = i == app.console.popup_sel;
                let r = egui::Frame::new()
                    .fill(if sel { t.primary_tint } else { t.surface })
                    .corner_radius(5.0)
                    .inner_margin(egui::Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(name).monospace().color(t.primary_deep));
                            ui.label(RichText::new(what).small().color(t.text_weak));
                        });
                    })
                    .response
                    .interact(egui::Sense::click());
                if r.clicked() {
                    clicked = Some(i);
                }
                if r.hovered() {
                    app.console.popup_sel = i;
                }
            }
            ui.label(
                RichText::new("Up / Down choose · Tab or Enter pick · Esc close")
                    .small()
                    .color(t.text_weak),
            );
        });
    if let Some(i) = clicked {
        if let Some(at) = pick(app, p, i, true, actions) {
            app.console.cursor = Some(at);
        }
        app.console.focus_input = true;
    }
}

fn attachment_row(app: &mut FerroApp, ui: &mut egui::Ui) {
    let t = theme::of(ui);
    let mut remove = None;
    ui.horizontal_wrapped(|ui| {
        for (i, a) in app.chat.attachments.iter().enumerate() {
            let r = chip(ui, &mut app.console, a, 52.0);
            let x = egui::Rect::from_center_size(
                r.right_top() + egui::vec2(-7.0, 7.0),
                egui::vec2(16.0, 16.0),
            );
            let xr = ui.interact(
                x,
                ui.scope_id().with(("ai_att_x", a.id)),
                egui::Sense::click(),
            );
            ui.painter()
                .circle_filled(x.center(), 8.0, t.text.gamma_multiply(0.75));
            ui.painter().text(
                x.center(),
                egui::Align2::CENTER_CENTER,
                "×",
                egui::FontId::proportional(12.0),
                t.bg,
            );
            if xr.on_hover_text("Remove").clicked() {
                remove = Some(i);
            }
        }
        if app.console.pending > 0 {
            ui.add(egui::Spinner::new().size(14.0));
            ui.label(RichText::new("Preparing…").small().color(t.text_weak));
        }
    });
    if let Some(i) = remove {
        app.chat.attachments.remove(i);
    }
}

/// An attachment chip: the thumbnail of an image (`height` points tall) or
/// a file label. Returns its rect.
pub(super) fn chip(
    ui: &mut egui::Ui,
    console: &mut ConsoleState,
    a: &Attachment,
    height: f32,
) -> egui::Rect {
    let t = theme::of(ui);
    match &a.body {
        AttachmentBody::Image { thumb, .. } => {
            let tex = console.texture(ui.ctx(), a.id, thumb);
            let [w, h] = thumb.size;
            let width = (height * w as f32 / (h.max(1)) as f32).clamp(24.0, height * 2.2);
            let r = ui
                .add(egui::Image::new((tex.id(), egui::vec2(width, height))).corner_radius(7.0))
                .on_hover_text(format!("{} ({})", a.name, a.caption()));
            r.rect
        }
        AttachmentBody::Text(_) => {
            egui::Frame::new()
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.line))
                .corner_radius(7.0)
                .inner_margin(egui::Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_min_height(height.min(28.0));
                    ui.label(RichText::new(&a.name).small().color(t.text));
                    ui.label(RichText::new(a.caption()).small().color(t.text_weak));
                })
                .response
                .rect
        }
    }
}

fn buttons(app: &mut FerroApp, ui: &mut egui::Ui, actions: &mut Vec<Request>) {
    let t = theme::of(ui);
    let small = |s: &str| RichText::new(s).small().color(t.text_weak);
    if ui
        .add(egui::Button::new(small("Attach")).frame(false))
        .on_hover_text("Attach images (PNG, JPEG) or text files; you can also paste or drop them")
        .clicked()
    {
        actions.push(Request::PickFiles);
    }
    let can_capture = app.viewport_rect.is_some();
    if ui
        .add_enabled(
            can_capture,
            egui::Button::new(small("Capture view")).frame(false),
        )
        .on_hover_text("Attach a picture of the viewport (/capture)")
        .on_disabled_hover_text("Show the Viewport to capture it")
        .clicked()
    {
        actions.push(Request::Capture);
    }
    let s = &app.chat.settings;
    let model = if s.model.is_empty() {
        "no model"
    } else {
        &s.model
    };
    if ui
        .add(egui::Button::new(small(model)).frame(false))
        .on_hover_text("Chat settings: provider, model, endpoint, key (/model, /settings)")
        .clicked()
    {
        app.chat.show_settings = true;
    }
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        if app.chat.busy {
            let r = ui
                .add(egui::Button::new(RichText::new("Stop").small()).corner_radius(6.0))
                .on_hover_text("Stop the answer");
            if r.clicked() {
                actions.push(Request::Stop);
            }
        } else {
            let empty = app.chat.input.trim().is_empty() && app.chat.attachments.is_empty();
            let (rect, r) = ui.allocate_exact_size(egui::vec2(28.0, 28.0), egui::Sense::click());
            let fill = if empty { t.line } else { t.accent };
            ui.painter().rect_filled(rect, 8.0, fill);
            let c = rect.center();
            let s = Stroke::new(2.0, t.on_accent);
            ui.painter()
                .line_segment([c + egui::vec2(0.0, 7.0), c + egui::vec2(0.0, -7.0)], s);
            ui.painter()
                .line_segment([c + egui::vec2(-5.0, -2.0), c + egui::vec2(0.0, -7.0)], s);
            ui.painter()
                .line_segment([c + egui::vec2(5.0, -2.0), c + egui::vec2(0.0, -7.0)], s);
            if r.on_hover_text("Send (Enter)").clicked() && !empty {
                actions.push(Request::Submit);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_walks_back_and_forward_with_draft() {
        let mut h = InputHistory::default();
        assert_eq!(h.up("x"), None);
        h.push("one");
        h.push("two");
        h.push("two");
        h.push("   ");
        assert_eq!(h.entries.len(), 2);
        assert_eq!(h.up("draft").as_deref(), Some("two"));
        assert_eq!(h.up("ignored").as_deref(), Some("one"));
        assert_eq!(h.up("ignored"), None);
        assert_eq!(h.down().as_deref(), Some("two"));
        assert_eq!(h.down().as_deref(), Some("draft"));
        assert_eq!(h.down(), None);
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
        assert_eq!(parse_slash("/capture"), Some(Slash::Capture));
        assert_eq!(parse_slash("/agents"), Some(Slash::Agents));
        assert_eq!(parse_slash("/settings"), Some(Slash::Settings));
        assert_eq!(parse_slash("/frob x"), Some(Slash::Unknown("frob".into())));
        assert_eq!(parse_slash("draw a wall"), None);
        assert_eq!(parse_slash("/"), None);
        assert_eq!(parse_slash("a/b"), None);
        assert_eq!(parse_slash(""), None);
    }

    #[test]
    fn slash_popup_matches_prefixes() {
        assert_eq!(slash_matches("/").len(), SLASH_COMMANDS.len());
        let c: Vec<&str> = slash_matches("/c").iter().map(|m| m.0).collect();
        assert_eq!(c, ["/clear", "/connect", "/capture"]);
        assert_eq!(slash_matches("/CAP")[0].0, "/capture");
        assert!(slash_matches("/model x").is_empty());
        assert!(slash_matches("/zzz").is_empty());
        assert!(slash_matches("hi /c").is_empty());
        assert!(slash_matches("").is_empty());
        // Every listed command parses to a known command.
        for (c, _) in SLASH_COMMANDS {
            assert!(
                !matches!(parse_slash(c), Some(Slash::Unknown(_)) | None),
                "{c}"
            );
        }
    }

    fn cands() -> Vec<Mention> {
        let m = |label: &str, category, id| Mention {
            label: label.into(),
            category,
            id: ElementId(id),
        };
        vec![
            m("L1", Category::Levels, 1),
            m("L10", Category::Levels, 2),
            m("3D view", Category::Views, 3),
            m("Walls 7", Category::Walls, 7),
        ]
    }

    #[test]
    fn mention_query_finds_the_at_before_the_cursor() {
        assert_eq!(mention_query("@", 1), Some((0, String::new())));
        assert_eq!(mention_query("move @L1", 8), Some((5, "L1".into())));
        assert_eq!(mention_query("move @3D v", 10), Some((5, "3D v".into())));
        // Cursor before the @, an e-mail address, a new line in between.
        assert_eq!(mention_query("move @L1", 3), None);
        assert_eq!(mention_query("a@b", 3), None);
        assert_eq!(mention_query("@L1\nx", 5), None);
        assert_eq!(mention_query("", 0), None);
        // Cursor past the end is clamped; non-ASCII text counts chars.
        assert_eq!(mention_query("tường @L", 99), Some((6, "L".into())));
        let long = format!("@{}", "x".repeat(MAX_QUERY + 2));
        assert_eq!(mention_query(&long, long.chars().count()), None);
    }

    #[test]
    fn mention_matches_and_insert() {
        let c = cands();
        let hits: Vec<&str> = mention_matches(&c, "l1", 8)
            .iter()
            .map(|m| m.label.as_str())
            .collect();
        assert_eq!(hits, ["L1", "L10"]);
        let hits: Vec<&str> = mention_matches(&c, "view", 8)
            .iter()
            .map(|m| m.label.as_str())
            .collect();
        assert_eq!(hits, ["3D view"]);
        assert_eq!(mention_matches(&c, "", 2).len(), 2);
        assert!(mention_matches(&c, "nothing", 8).is_empty());
        let (t, at) = insert_mention("count on @l now", 9, 11, "L10");
        assert_eq!(t, "count on @L10  now");
        assert_eq!(at, 14);
        let (t, at) = insert_mention("Đếm @", 4, 5, "L1");
        assert_eq!(t, "Đếm @L1 ");
        assert_eq!(at, 8);
    }

    #[test]
    fn mention_context_names_ids_longest_first() {
        let c = cands();
        assert_eq!(
            mention_context("compare @L10 and @L1 in @3D view", &c).as_deref(),
            Some("(Mentioned: @L10 = levels element id 2; @L1 = levels element id 1; @3D view = views element id 3.)")
        );
        assert_eq!(mention_context("no mentions", &c), None);
        assert_eq!(mention_context("@L1", &[]), None);
    }
}
