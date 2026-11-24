//! Floating windows: command palette, problem report, project settings,
//! About and *Connect an AI agent*.

use crate::app::FerroApp;
use crate::keymap::Target;
use eframe::egui::{self, Key, RichText, Vec2};

impl FerroApp {
    /// The Project settings window: its edits run as commands (undoable).
    pub(crate) fn project_settings_window(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.project_settings.take() else {
            return;
        };
        let mut open = true;
        let mut cmds = Vec::new();
        egui::Window::new("Project settings")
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
        egui::Window::new(if crash {
            "Ferro closed unexpectedly last time"
        } else {
            "Report a problem"
        })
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

    /// Ctrl+K: type a tool name or shortcut, Enter runs the first match.
    pub(crate) fn palette_ui(&mut self, ctx: &egui::Context) {
        let Some(mut q) = self.palette.take() else {
            return;
        };
        let mut open = true;
        let mut run = None;
        egui::Window::new("Command palette")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_TOP, Vec2::new(0.0, 80.0))
            .show(ctx, |ui| {
                let r = ui.add(
                    egui::TextEdit::singleline(&mut q)
                        .hint_text("tool name or shortcut, e.g. wall or WA")
                        .desired_width(320.0),
                );
                r.request_focus();
                let needle = q.trim().to_lowercase();
                // Built-in targets, element creation entries, then plugin
                // commands (ADR 0009).
                let label = |t: &Target| match t {
                    Target::Plugin(i) => self
                        .plugins
                        .slot(*i)
                        .map(|s| s.label.clone())
                        .unwrap_or_default(),
                    t => t.label().to_string(),
                };
                let creates = (0..crate::ui::palette_create::ENTRIES.len())
                    .filter_map(|i| u16::try_from(i).ok().map(Target::Create));
                let hits: Vec<Target> = Target::ALL
                    .into_iter()
                    .chain(creates)
                    .chain(self.plugins.targets().map(|(t, _)| t))
                    .filter(|t| {
                        needle.is_empty()
                            || label(t).to_lowercase().contains(&needle)
                            || self
                                .keymap
                                .keys_for(*t)
                                .iter()
                                .any(|k| k.to_lowercase() == needle)
                    })
                    .collect();
                for t in &hits {
                    let label = format!("{:<16} {}", label(t), self.keymap.label_for(*t));
                    if ui
                        .selectable_label(false, RichText::new(label).monospace())
                        .clicked()
                    {
                        run = Some(*t);
                    }
                }
                if ui.input(|i| i.key_pressed(Key::Enter)) {
                    run = hits.first().copied();
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    open = false;
                }
            });
        match run {
            Some(t) => self.run_target(t),
            None if open => self.palette = Some(q),
            None => {}
        }
    }

    pub(crate) fn windows(&mut self, ctx: &egui::Context) {
        self.project_settings_window(ctx);
        self.plugins_windows(ctx);
        egui::Window::new("About Ferro").open(&mut self.show_about).resizable(false).show(ctx, |ui| {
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
        egui::Window::new("Connect an AI agent").open(&mut self.show_agents).resizable(true).show(ctx, |ui| {
            ui.label(RichText::new(&link_note).strong());
            ui.label("Ferro speaks MCP. Add this server to Claude Desktop, Claude Code, Cursor or any MCP client:");
            let cfg = serde_json::json!({"mcpServers": {"ferro": {"command": mcp}}});
            let mut text = serde_json::to_string_pretty(&cfg).unwrap_or_default();
            ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_rows(6));
            ui.label("While this window is open, the agent edits the model you are looking at (Ferro Link). Its changes appear as a proposal you accept or reject; switch to \"Apply directly\" in the Ribbon's AI tab to skip the review.");
            ui.label(RichText::new("Without the app open, ferro-mcp works on its own copy and saves .fro files.").italics());
        });
    }
}
