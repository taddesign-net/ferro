//! The AI Console (glossary, ADR 0010 §9): the dock panel for chatting
//! with an agent. It uses the chat backend in `app.rs` (`send_chat`,
//! `poll_chat`) and Ferro Link, so the agent's changes arrive as a
//! proposal.
//!
//! M7-6 restyles it as a terminal (monospace, prompt line, ↑ / ↓ history,
//! inline tool calls and proposals); for now it is the former chat window
//! body moved into the panel.

use crate::ai::{AiSettings, Provider};
use crate::app::{ChatLine, FerroApp};
use eframe::egui::{self, Color32, Key, RichText};

/// Draw the AI Console panel into `ui` (the AI Console dock tab).
pub fn ai_console(app: &mut FerroApp, ui: &mut egui::Ui) {
    let mut send = false;
    if !app.chat.settings.is_ready() {
        ui.label("Connect a model to chat: your own Anthropic key, or any OpenAI-compatible endpoint such as a local Ollama.");
        if ui.button("Chat settings…").clicked() {
            app.chat.show_settings = true;
        }
        return;
    }
    ui.horizontal(|ui| {
        ui.label(RichText::new(&app.chat.settings.model).weak());
        if ui.small_button("Settings").clicked() {
            app.chat.show_settings = true;
        }
        if ui
            .add_enabled(!app.chat.busy, egui::Button::new("Clear").small())
            .clicked()
        {
            app.chat.lines.clear();
            if let Ok(mut h) = app.chat.history.lock() {
                h.clear();
            }
        }
    });
    ui.separator();
    let input_h = 64.0;
    egui::ScrollArea::vertical()
        .stick_to_bottom(true)
        .auto_shrink([false, false])
        .max_height((ui.available_height() - input_h).max(40.0))
        .show(ui, |ui| {
            for l in &app.chat.lines {
                match l {
                    ChatLine::User(t) => {
                        ui.label(RichText::new(t).strong());
                    }
                    ChatLine::Assistant(t) => {
                        ui.label(t);
                    }
                    ChatLine::Tool { name, ok, summary } => {
                        let c = if *ok {
                            Color32::from_rgb(40, 140, 70)
                        } else {
                            Color32::from_rgb(200, 40, 40)
                        };
                        ui.label(
                            RichText::new(format!("tool {name} {summary}"))
                                .small()
                                .color(c),
                        );
                    }
                    ChatLine::Error(m) => {
                        ui.label(RichText::new(m).color(Color32::from_rgb(200, 40, 40)));
                    }
                }
                ui.add_space(4.0);
            }
            if app.chat.busy {
                ui.spinner();
            }
        });
    ui.separator();
    ui.horizontal(|ui| {
        let r = ui.add(
            egui::TextEdit::multiline(&mut app.chat.input)
                .desired_rows(2)
                .desired_width(ui.available_width() - 60.0)
                .hint_text("e.g. Draw a 10 × 8 m house with 3 m walls, a door and two windows"),
        );
        let enter = r.has_focus() && ui.input(|i| i.key_pressed(Key::Enter) && !i.modifiers.shift);
        if ui
            .add_enabled(!app.chat.busy, egui::Button::new("Send"))
            .clicked()
            || enter
        {
            send = true;
        }
    });
    if send {
        // Enter leaves a newline in the multiline box; drop it.
        app.chat.input = app.chat.input.trim_end_matches('\n').to_string();
        let ctx = ui.ctx().clone();
        app.send_chat(&ctx);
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
                        .selected_text(match s.provider {
                            Provider::Anthropic => "Anthropic",
                            Provider::OpenaiCompatible => "OpenAI-compatible",
                        })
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
