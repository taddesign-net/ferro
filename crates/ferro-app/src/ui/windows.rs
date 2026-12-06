//! Floating windows: command palette, problem report, project settings,
//! About, *Connect an AI agent*, the account and Marketplace windows, and
//! the family edit warning.

use crate::app::FerroApp;
use eframe::egui::{self, Key, RichText, Vec2};

/// `w` first opened centred over the window, as Revit opens its dialogs
/// (egui's default is the top-left corner, over the Ribbon).
pub fn centred<'a>(w: egui::Window<'a>, ctx: &egui::Context) -> egui::Window<'a> {
    w.pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
}

/// Closes one dialog.
type CloseDialog = fn(&mut FerroApp);

/// The dialogs Esc closes (Revit's Cancel), by window title, and how each
/// closes. *Report a problem* is left out: Esc must not drop a typed report.
const DIALOGS: &[(&str, CloseDialog)] = &[
    ("Load Family", |a| a.manage.load_family_open = false),
    ("Phases", |a| a.manage.phases_open = false),
    ("Project Parameters", |a| a.manage.parameters_open = false),
    ("Tag All Not Tagged", |a| a.manage.close_tag_all()),
    ("Project settings", |a| a.project_settings = None),
    ("About Ferro", |a| a.show_about = false),
    ("Connect an AI agent", |a| a.show_agents = false),
    ("AI settings (advanced)", |a| a.chat.show_settings = false),
    ("New plugin", |a| a.plugins.new_name = None),
    ("Plugins", |a| a.plugins.show_window = false),
    ("Ferro account", |a| a.close_account_window()),
    ("Marketplace", |a| a.close_marketplace()),
    ("Save as Central", |a| a.close_create_dialog()),
    ("Create Local", |a| a.close_create_dialog()),
    ("Synchronize with Central", |a| a.close_sync_dialog()),
    ("Editing Requests", |a| a.close_requests_window()),
    ("View Cube Options", |a| {
        crate::ui::view_cube::close_options(&a.egui_ctx)
    }),
];

impl FerroApp {
    /// Esc with a dialog shown: close the topmost one and take the key, so
    /// the same Esc does not also end the tool or clear the selection.
    /// `false` when no dialog was shown.
    pub(crate) fn escape_closes_dialog(&mut self, ctx: &egui::Context) -> bool {
        if !ctx.input(|i| i.key_pressed(Key::Escape)) {
            return false;
        }
        if self.text_edit.is_some() {
            self.cancel_text_edit();
            ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
            return true;
        }
        let top = ctx.memory(|m| {
            m.layer_ids()
                .filter(|l| m.areas().visible_last_frame(l))
                // egui keys a window's area by `Id::unique(title.text())`.
                .filter_map(|l| {
                    DIALOGS
                        .iter()
                        .find(|(t, _)| egui::Id::unique(Some(*t)) == l.id)
                })
                .last()
        });
        let Some((_, close)) = top else {
            return false;
        };
        close(self);
        ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
        true
    }

    /// The Project settings window: its edits run as commands (undoable).
    pub(crate) fn project_settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.project_settings.take() else {
            return;
        };
        let mut open = true;
        let mut cmds = Vec::new();
        centred(egui::Window::new("Project settings"), ctx)
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| cmds = draft.ui(ui, self.doc()));
        for c in cmds {
            self.run(c);
        }
        if open {
            self.project_settings = Some(draft);
        }
    }

    /// Review and send a problem report. Nothing leaves the computer unless
    /// the user presses "Open GitHub issue" (and then submits it there).
    pub(crate) fn report_ui(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.report.take() else {
            return;
        };
        let mut keep = true;
        let crash = d.crash_file.is_some();
        centred(
            egui::Window::new(if crash {
                "Ferro closed unexpectedly last time"
            } else {
                "Report a problem"
            }),
            ctx,
        )
        .collapsible(false)
        .default_width(560.0)
        .show(ctx, |ui| {
            ui.label("Describe what you were doing. The report below holds the app version, your system and the recent commands — no model data. Read it before sending.");
            ui.add(
                egui::TextEdit::multiline(&mut d.what)
                    .hint_text("What happened? What did you expect?")
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut d.body)
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );
            });
            ui.horizontal(|ui| {
                let full = format!("{}

{}", d.what.trim(), d.body);
                if ui.button("Open GitHub issue").clicked() {
                    let saved = crate::report::save(&full, "report");
                    let title = if crash { "Crash report" } else { "Problem report" };
                    match crate::report::open_url(&crate::report::issue_url(title, &full)) {
                        Ok(()) => self.say(
                            match saved {
                                Some(p) => format!("Report saved to {}", p.display()),
                                None => "Opened the issue page".into(),
                            },
                            false,
                        ),
                        Err(e) => self.say(format!("Could not open the browser: {e}"), true),
                    }
                    keep = false;
                }
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(full.clone());
                }
                if ui.button("Save file").clicked() {
                    if let Some(p) = crate::report::save(&full, "report") {
                        self.say(format!("Report saved to {}", p.display()), false);
                    }
                }
                if ui.button(if crash { "Don't send" } else { "Cancel" }).clicked() {
                    keep = false;
                }
            });
        });
        if keep {
            self.report = Some(d);
        } else if let Some(p) = &d.crash_file {
            crate::report::dismiss(p);
        }
    }

    /// Ctrl+K: the command palette. The same catalogue and matching as
    /// type-to-search ([`super::command_search`]); Enter runs the first match.
    pub(crate) fn palette_ui(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.palette.take() else {
            return;
        };
        let mut open = true;
        let mut run = None;
        let hits = super::command_search::rank(
            super::command_search::catalogue(self),
            &q,
            super::command_search::MAX_RESULTS * 2,
        );
        egui::Window::new("Command palette")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 80.0))
            .show(ctx, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut q)
                        .hint_text("tool, command, view, level or element, e.g. wall or WA")
                        .desired_width(320.0),
                );
                r.request_focus();
                for e in &hits {
                    let label = format!("{:<28} {:>4}  {}", e.label, e.shortcut(), e.kind.label());
                    if ui
                        .selectable_label(false, RichText::new(label).monospace())
                        .clicked()
                    {
                        run = Some(e.action);
                    }
                }
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    run = hits.first().map(|e| e.action);
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    open = false;
                }
            });
        match run {
            Some(a) => self.run_search_action(a),
            None if open => self.palette = Some(q),
            None => {}
        }
    }

    /// The modal warning before a parametric family becomes Direct (ADR 0030
    /// amendment 3 §11): Continue converts and edits, Cancel changes nothing.
    /// Enter and Esc are handled in the shortcuts.
    pub(crate) fn family_warning_ui(&mut self, ctx: &egui::Context) {
        let Some(w) = self.family_warning() else {
            return;
        };
        let count = w.count_text();
        let mut pick = None;
        egui::Modal::new(egui::Id::unique("family_edit_warning")).show(ctx, |ui| {
            ui.set_max_width(380.0);
            ui.label(RichText::new("Edit family freely?").strong().size(15.0));
            ui.add_space(4.0);
            ui.label(
                "Parametric parameters of this family will be lost, and every other \
                 instance of this family and its types will change shape too.",
            );
            ui.add_space(4.0);
            ui.label(RichText::new(count).strong());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let r = ui.button("Continue");
                crate::ui::drawn::note(ui, "family_edit:continue", "Continue", r.rect);
                if r.clicked() {
                    pick = Some(true);
                }
                let r = ui.button("Cancel");
                crate::ui::drawn::note(ui, "family_edit:cancel", "Cancel", r.rect);
                if r.clicked() {
                    pick = Some(false);
                }
            });
        });
        if let Some(go_on) = pick {
            self.answer_family_warning(go_on);
        }
    }

    pub(crate) fn windows(&mut self, ctx: &egui::Context) {
        self.family_warning_ui(ctx);
        self.text_edit_ui(ctx);
        self.project_settings_window(ctx);
        self.manage_windows(ctx);
        self.collaborate_windows(ctx);
        self.plugins_windows(ctx);
        self.account_window(ctx);
        self.marketplace_window(ctx);
        centred(egui::Window::new("About Ferro"), ctx).open(&mut self.show_about).resizable(false).show(ctx, |ui| {
            ui.horizontal(|ui| {
                crate::logo::paint_logo(ui, 48.0);
                ui.vertical(|ui| {
                    ui.heading("Ferro");
                    ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).weak());
                });
            });
            ui.add_space(4.0);
            ui.label("Open-source, AI-native 3D design tool for architects.");
            ui.label("Licence: MPL-2.0 · github.com/ktsdatpham/ferro");
            ui.label("Sketch modelling, levels, push/pull, walls, floors, doors and windows with types and materials, .fro files, OBJ/glTF export, MCP agents, Ferro Link and the AI Console.");
        });
        let mcp = std::env::current_exe()
            .ok()
            .and_then(|p| {
                p.parent().map(|d| {
                    d.join(if cfg!(windows) {
                        "ferro-mcp.exe"
                    } else {
                        "ferro-mcp"
                    })
                })
            })
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "ferro-mcp".into());
        let link_note = match self.link.port() {
            Some(p) => format!("Ferro Link is on (127.0.0.1:{p})."),
            None => "Ferro Link could not start; agents will work on their own copy.".into(),
        };
        centred(egui::Window::new("Connect an AI agent"), ctx).open(&mut self.show_agents).resizable(true).show(ctx, |ui| {
            ui.label(RichText::new(&link_note).font(crate::theme::typography::strong()));
            ui.label("Ferro speaks MCP. Add this server to Claude Desktop, Claude Code, Cursor or any MCP client:");
            let cfg = serde_json::json!({"mcpServers": {"ferro": {"command": mcp}}});
            let mut text = serde_json::to_string_pretty(&cfg).unwrap_or_default();
            ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_rows(6));
            ui.label("While this window is open, the agent edits the model you are looking at (Ferro Link). Its changes appear as a proposal you accept or reject; switch to \"Apply directly\" in the Ribbon's AI tab to skip the review.");
            ui.label(RichText::new("Without the app open, ferro-mcp works on its own copy and saves .fro files.").italics());
        });
    }
}
