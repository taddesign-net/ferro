//! The Collaborate commands of a workshared model (ADR 0020 §4, Revit's
//! *Collaborate* tab): Save as Central, Create Local, Synchronize with
//! Central (comment and relinquish checkboxes), Synchronize Now, Reload
//! Latest, Relinquish All Mine, Compact Central and Editing Requests. Each
//! runs the worksharing tool of the same name through
//! `ferro_tools::worksharing::call`, the path agents take, so the app and
//! MCP share one implementation; the app holds the local copy
//! (`FerroApp::worksharing`).

use crate::app::FerroApp;
use crate::ui::drawn;
use crate::ui::registry::CollaborateAction;
use eframe::egui;
use ferro_core::ops::ExecContext;
use ferro_tools::worksharing;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Minimum width of the Collaborate dialogs (points).
const WINDOW_MIN_WIDTH: f32 = 440.0;
/// Width of a path or name field (points).
const FIELD_WIDTH: f32 = 380.0;
/// The folder suffix of a central (ADR 0020 §4.1).
const CENTRAL_SUFFIX: &str = ".ferro-central";

/// Open state and edit buffers of the Collaborate dialogs.
#[derive(Debug, Default)]
pub struct CollaborateWindows {
    /// Save as Central or Create Local, while shown.
    create: Option<CreateDraft>,
    /// Synchronize with Central, while shown.
    sync: Option<SyncDraft>,
    /// Editing Requests, while shown.
    requests: Option<RequestsDraft>,
    /// The central made or opened last this session (Create Local's default).
    last_central: Option<PathBuf>,
}

/// Save as Central (`central == true`) or Create Local.
#[derive(Debug)]
struct CreateDraft {
    central: bool,
    folder: String,
    path: String,
    user: String,
    /// The local copy path was typed, so a new user name keeps it.
    path_typed: bool,
    /// Save as Central: keep every compaction's archive (ADR 0020 §13).
    keep_all: bool,
    /// Save as Central: how many compactions keep their archive, as typed.
    retain: String,
}

/// The compactions a new central keeps unless the user picks another count.
const RETAIN_PRESET: u32 = 10;

/// `create_central`'s `retain_compactions` from the dialog: `null` for
/// *Keep all*, else the typed count (a whole number, 0 or more).
pub fn retain_arg(keep_all: bool, typed: &str) -> Result<Value, &'static str> {
    if keep_all {
        return Ok(Value::Null);
    }
    typed
        .trim()
        .parse::<u32>()
        .map(Value::from)
        .map_err(|_| "Type a whole number of compactions, 0 or more")
}

/// The Synchronize with Central dialog (ADR 0020 §4.4).
#[derive(Debug)]
struct SyncDraft {
    comment: String,
    /// Relinquish: borrowed elements, user worksets, standards, view and
    /// family worksets (Revit's checkboxes, all on by default).
    relinquish: [bool; 5],
}

impl Default for SyncDraft {
    fn default() -> Self {
        SyncDraft {
            comment: String::new(),
            relinquish: [true; 5],
        }
    }
}

/// The relinquish checkboxes: `synchronize_central` key and label.
const RELINQUISH: [(&str, &str); 5] = [
    ("borrowed", "Borrowed elements"),
    ("user_worksets", "User-created worksets"),
    ("standards", "Project standards"),
    ("view_worksets", "View worksets"),
    ("family_worksets", "Family worksets"),
];

/// The Editing Requests window: requests read when it opened or refreshed.
#[derive(Debug, Default)]
struct RequestsDraft {
    message: String,
    rows: Vec<RequestRow>,
}

/// One editing request as the window shows it.
#[derive(Debug, Clone)]
struct RequestRow {
    uid: String,
    from: String,
    to: String,
    elements: usize,
    message: String,
    status: String,
    to_me: bool,
    from_me: bool,
}

impl RequestRow {
    fn of(v: &Value) -> Option<RequestRow> {
        let user = |k: &str| v[k]["user"].as_str().unwrap_or("?").to_string();
        Some(RequestRow {
            uid: v["request"].as_str()?.to_string(),
            from: user("from"),
            to: user("to"),
            elements: v["elements"].as_array().map_or(0, Vec::len),
            message: v["message"].as_str().unwrap_or("").to_string(),
            status: v["status"].as_str().unwrap_or("").to_string(),
            to_me: v["to_me"].as_bool().unwrap_or(false),
            from_me: v["from_me"].as_bool().unwrap_or(false),
        })
    }
}

/// `p` with a leading `~/` read as the home folder.
pub fn expand_home(p: &str) -> PathBuf {
    let p = p.trim();
    match (p.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest),
        _ => PathBuf::from(p),
    }
}

/// The user name a new local copy edits as: the app setting, else
/// `FERRO_USER`, else the OS user (ADR 0020 §3.2).
fn default_user(setting: Option<&str>) -> String {
    setting
        .map(str::to_string)
        .into_iter()
        .chain(
            ["FERRO_USER", "USER", "USERNAME"]
                .iter()
                .filter_map(|k| std::env::var(k).ok()),
        )
        .map(|v| v.trim().to_string())
        .find(|v| !v.is_empty())
        .unwrap_or_default()
}

/// The local copy Save as Central and Create Local propose: `<stem>_<user>.fro` by the central.
pub fn local_copy_path(central: &Path, user: &str) -> PathBuf {
    let name = central
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let stem = name.strip_suffix(CENTRAL_SUFFIX).unwrap_or(&name);
    let stem = if stem.is_empty() { "model" } else { stem };
    let user: String = user
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    let file = if user.is_empty() {
        format!("{stem}_local.fro")
    } else {
        format!("{stem}_{user}.fro")
    };
    central.with_file_name(file)
}

/// The central Save as Central proposes: `<stem>.ferro-central` by `path`, else in `home`.
pub fn central_path(path: Option<&Path>, project: &str, home: &Path) -> PathBuf {
    let stem = path
        .and_then(Path::file_stem)
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| project.to_string());
    let dir = path.and_then(Path::parent).unwrap_or(home);
    dir.join(format!("{stem}{CENTRAL_SUFFIX}"))
}

/// The error text of a refused worksharing tool.
fn error_text(body: &Value) -> String {
    body["error"].as_str().unwrap_or("failed").to_string()
}

/// Note `r` under drawn id `id` (scripts click it) and pass it on.
fn noted(ui: &egui::Ui, id: &str, r: egui::Response) -> egui::Response {
    drawn::note(ui, id, "", r.rect);
    r
}

/// How a central's `retain_compactions` reads in a message.
fn retention_text(v: &Value) -> String {
    match v.as_u64() {
        Some(1) => "keeps 1 compaction".into(),
        Some(n) => format!("keeps {n} compactions"),
        None => "keeps all compactions".into(),
    }
}

/// The *Keep archived data* choice of Save as Central: *Keep all*, or a
/// count of compactions (radios noted `ws:keep_all` / `ws:keep_count`, the
/// count `ws:retain`). Returns the `retain_compactions` it gives.
fn retention_ui(
    ui: &mut egui::Ui,
    keep_all: &mut bool,
    retain: &mut String,
) -> Result<Value, &'static str> {
    ui.add_space(crate::theme::spacing::GAP_Y);
    ui.label("Archived history kept after Compact Central");
    ui.horizontal(|ui| {
        let r = ui.radio(!*keep_all, "The last");
        if noted(ui, "ws:keep_count", r).clicked() {
            *keep_all = false;
        }
        let r = ui.add_enabled(
            !*keep_all,
            egui::TextEdit::singleline(retain).desired_width(crate::theme::spacing::SLIDER_WIDTH),
        );
        noted(ui, "ws:retain", r);
        ui.label("compactions");
    });
    let r = ui.radio(*keep_all, "Keep all (never delete)");
    if noted(ui, "ws:keep_all", r).clicked() {
        *keep_all = true;
    }
    let out = retain_arg(*keep_all, retain);
    match out {
        Err(why) => {
            ui.colored_label(ui.visuals().error_fg_color, why);
        }
        Ok(_) if !*keep_all => {
            ui.label(
                egui::RichText::new(
                    "Older archived change sets are deleted; their history shows as removed.",
                )
                .weak(),
            );
        }
        Ok(_) => {}
    }
    out
}

/// A button noted as `id`.
fn button(ui: &mut egui::Ui, id: &str, text: &str) -> egui::Response {
    let r = ui.button(text);
    noted(ui, id, r)
}

/// A labelled one-line text field, noted as `id`.
fn field(ui: &mut egui::Ui, id: &str, label: &str, text: &mut String) -> bool {
    ui.label(label);
    let r = ui.add(egui::TextEdit::singleline(text).desired_width(FIELD_WIDTH));
    noted(ui, id, r).changed()
}

/// OK and Cancel at the bottom of a dialog: `Some(true)` for OK.
fn ok_cancel(ui: &mut egui::Ui, prefix: &str, ok: &str, enabled: bool) -> Option<bool> {
    let mut out = None;
    ui.add_space(crate::theme::spacing::PANEL_PAD);
    ui.horizontal(|ui| {
        let r = ui.add_enabled(enabled, egui::Button::new(ok));
        if noted(ui, &format!("{prefix}:ok"), r).clicked() {
            out = Some(true);
        }
        if button(ui, &format!("{prefix}:cancel"), "Cancel").clicked() {
            out = Some(false);
        }
    });
    out
}

impl FerroApp {
    /// Why a Collaborate command is unavailable now.
    pub(crate) fn collaborate_available(&self, a: CollaborateAction) -> Result<(), &'static str> {
        if self.proposal.is_some() {
            return Err("Accept or reject the AI proposal first");
        }
        match a {
            CollaborateAction::SaveAsCentral if self.worksharing.is_some() => {
                Err("This model already is a local copy of a central")
            }
            CollaborateAction::SaveAsCentral | CollaborateAction::CreateLocal => Ok(()),
            _ if self.worksharing.is_none() => {
                Err("Open a local copy of a central first (Save as Central or Create Local)")
            }
            _ => Ok(()),
        }
    }

    /// Run a Collaborate command from the Ribbon.
    pub(crate) fn collaborate(&mut self, a: CollaborateAction) {
        if let Err(why) = self.collaborate_available(a) {
            self.say(why, true);
            return;
        }
        let user = default_user(self.settings.worksharing_user.as_deref());
        match a {
            CollaborateAction::SaveAsCentral => {
                let home = expand_home("~/");
                let folder = central_path(self.path.as_deref(), &self.doc().project().name, &home);
                self.collaborate.create = Some(CreateDraft {
                    central: true,
                    path: local_copy_path(&folder, &user).display().to_string(),
                    folder: folder.display().to_string(),
                    user,
                    path_typed: false,
                    keep_all: false,
                    retain: RETAIN_PRESET.to_string(),
                });
            }
            CollaborateAction::CreateLocal => {
                let folder = self
                    .worksharing
                    .as_ref()
                    .map(|w| PathBuf::from(&w.local().central))
                    .or_else(|| self.collaborate.last_central.clone());
                self.collaborate.create = Some(CreateDraft {
                    central: false,
                    path: folder
                        .as_deref()
                        .map(|f| local_copy_path(f, &user).display().to_string())
                        .unwrap_or_default(),
                    folder: folder.map(|f| f.display().to_string()).unwrap_or_default(),
                    user,
                    path_typed: false,
                    keep_all: false,
                    retain: RETAIN_PRESET.to_string(),
                });
            }
            CollaborateAction::SynchronizeDialog => {
                self.collaborate.sync = Some(SyncDraft::default());
            }
            CollaborateAction::SynchronizeNow => self.synchronize(json!({})),
            CollaborateAction::ReloadLatest => {
                let ctx = self.ctx();
                match self.run_worksharing("reload_central", &json!({}), &ctx) {
                    Ok(v) => {
                        let n = v["pulled"].as_array().map_or(0, Vec::len);
                        let m = if n == 0 {
                            "Reloaded latest: already up to date".to_string()
                        } else {
                            format!("Reloaded latest: {n} change set(s) from the central")
                        };
                        self.say(m, false);
                    }
                    Err(e) => self.say(format!("Reload Latest: {}", error_text(&e)), true),
                }
            }
            CollaborateAction::RelinquishAllMine => {
                let ctx = self.ctx();
                match self.run_worksharing("relinquish_elements", &json!({}), &ctx) {
                    Ok(v) => {
                        let n = v["released"].as_array().map_or(0, Vec::len);
                        self.say(format!("Relinquished {n} element(s) and workset(s)"), false);
                    }
                    Err(e) => self.say(format!("Relinquish All Mine: {}", error_text(&e)), true),
                }
            }
            CollaborateAction::CompactCentral => {
                let ctx = self.ctx();
                match self.run_worksharing("compact_central", &json!({}), &ctx) {
                    Ok(v) => {
                        let n = v["change_sets"].as_array().map_or(0, Vec::len);
                        let base = v["base_seq"].as_u64().unwrap_or(0);
                        let gone = v["removed"]["change_sets"].as_array().map_or(0, Vec::len);
                        let deleted = if gone == 0 {
                            String::new()
                        } else {
                            format!("; {gone} older change set(s) deleted")
                        };
                        self.say(
                            format!("Compacted the central: {n} change set(s) archived before change set {base}{deleted}"),
                            false,
                        );
                    }
                    Err(e) => self.say(format!("Compact Central: {}", error_text(&e)), true),
                }
            }
            CollaborateAction::EditingRequests => {
                self.collaborate.requests = Some(RequestsDraft::default());
                self.refresh_requests();
            }
        }
    }

    /// Run worksharing tool `name` on the open document as `ctx`'s actor,
    /// then settle the app on what it changed (file, document, autosave).
    pub(crate) fn run_worksharing(
        &mut self,
        name: &str,
        args: &Value,
        ctx: &ExecContext,
    ) -> Result<Value, Value> {
        if self.python.is_some() {
            return Err(json!({"error": "a Python script is running; wait for it to finish"}));
        }
        let writes = matches!(
            name,
            "create_central" | "create_local" | "synchronize_central" | "reload_central"
        );
        // These rewrite the local copy by renaming a new file over it: an
        // autosave connection still open on the old one would corrupt it.
        if writes {
            self.store = None;
        }
        let r = worksharing::call(&mut self.worksharing, &mut self.session, ctx, name, args)
            .unwrap_or_else(|| Err(json!({"error": format!("unknown tool: {name}")})));
        let ok = r.is_ok();
        match name {
            "create_central" | "create_local" if ok => {
                if let Some(w) = &self.worksharing {
                    self.path = Some(w.path().to_path_buf());
                    self.collaborate.last_central = Some(PathBuf::from(&w.local().central));
                }
                if name == "create_local" {
                    self.document_opened();
                } else {
                    self.saved = self.session.doc().clone();
                    self.store = self
                        .path
                        .as_deref()
                        .and_then(|p| ferro_io::FroStore::open(p).ok());
                    if let Some(p) = self.path.clone() {
                        self.note_recent(&p);
                    }
                }
            }
            "synchronize_central" | "reload_central" if ok => {
                self.saved = self.session.doc().clone();
                let doc = self.session.doc().clone();
                self.interaction
                    .selection_mut()
                    .retain(|id| doc.contains(*id));
                self.end_tools_for_new_document();
            }
            _ => {}
        }
        if writes && self.store.is_none() {
            self.store = self
                .path
                .as_deref()
                .and_then(|p| ferro_io::FroStore::open(p).ok());
        }
        r
    }

    /// Synchronize with Central with `args` (comment, relinquish) and say how it went.
    fn synchronize(&mut self, args: Value) {
        let ctx = self.ctx();
        match self.run_worksharing("synchronize_central", &args, &ctx) {
            Ok(v) => {
                let pulled = v["pulled"].as_array().map_or(0, Vec::len);
                let m = match v["written"].as_u64() {
                    Some(seq) => format!(
                        "Synchronized with central: wrote change set {seq}, took {pulled} from others"
                    ),
                    None => format!(
                        "Synchronized with central: nothing to send, took {pulled} change set(s)"
                    ),
                };
                self.say(m, false);
            }
            Err(e) => self.say(
                format!("Synchronize with Central: {}", error_text(&e)),
                true,
            ),
        }
    }

    /// Read the editing requests again into the open Editing Requests window.
    fn refresh_requests(&mut self) {
        let ctx = self.ctx();
        let rows = match self.run_worksharing("list_editing_requests", &json!({}), &ctx) {
            Ok(v) => v["requests"]
                .as_array()
                .map(|a| a.iter().filter_map(RequestRow::of).collect())
                .unwrap_or_default(),
            Err(e) => {
                self.say(format!("Editing Requests: {}", error_text(&e)), true);
                Vec::new()
            }
        };
        if let Some(d) = &mut self.collaborate.requests {
            d.rows = rows;
        }
    }

    /// A Collaborate dialog is shown.
    #[cfg(test)]
    pub(crate) fn collaborate_dialog_open(&self) -> bool {
        let c = &self.collaborate;
        c.create.is_some() || c.sync.is_some() || c.requests.is_some()
    }

    /// Close Save as Central / Create Local.
    pub(crate) fn close_create_dialog(&mut self) {
        self.collaborate.create = None;
    }

    /// Close Synchronize with Central.
    pub(crate) fn close_sync_dialog(&mut self) {
        self.collaborate.sync = None;
    }

    /// Close Editing Requests.
    pub(crate) fn close_requests_window(&mut self) {
        self.collaborate.requests = None;
    }

    /// Draw the open Collaborate dialogs.
    pub(crate) fn collaborate_windows(&mut self, ctx: &egui::Context) {
        self.create_dialog(ctx);
        self.sync_dialog(ctx);
        self.requests_window(ctx);
    }

    fn create_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.collaborate.create.take() else {
            return;
        };
        let title = if d.central {
            "Save as Central"
        } else {
            "Create Local"
        };
        let mut open = true;
        let mut answer = None;
        crate::ui::windows::centred(egui::Window::new(title), ctx)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .min_width(WINDOW_MIN_WIDTH)
            .show(ctx, |ui| {
                ui.label(if d.central {
                    "The model becomes a central on a shared folder. Others make their own local copy of it; this file becomes your first local copy."
                } else {
                    "Your own copy of the central's latest state. You edit it and synchronize with the central."
                });
                ui.add_space(crate::theme::spacing::PANEL_PAD);
                let folder_changed = field(ui, "ws:central", "Central folder", &mut d.folder);
                let user_changed = field(ui, "ws:user", "User name", &mut d.user);
                if field(ui, "ws:path", "Local copy", &mut d.path) {
                    d.path_typed = true;
                }
                if (folder_changed || user_changed) && !d.path_typed {
                    d.path = local_copy_path(&expand_home(&d.folder), d.user.trim())
                        .display()
                        .to_string();
                }
                let retain = if d.central {
                    retention_ui(ui, &mut d.keep_all, &mut d.retain)
                } else {
                    Ok(Value::Null)
                };
                let ready = retain.is_ok()
                    && [&d.folder, &d.user, &d.path]
                        .iter()
                        .all(|s| !s.trim().is_empty());
                answer = ok_cancel(ui, "ws", if d.central { "Save as Central" } else { "Create Local" }, ready);
            });
        match answer {
            // Create Local opens the new copy in place of the open model.
            Some(true) if !d.central && !self.confirm_discard() => {
                self.collaborate.create = Some(d);
            }
            Some(true) => {
                if d.central && !self.doc().is_workshared() {
                    self.enable_worksharing();
                }
                let name = if d.central {
                    "create_central"
                } else {
                    "create_local"
                };
                let mut args = json!({
                    "central": expand_home(&d.folder),
                    "path": expand_home(&d.path),
                    "user": d.user.trim(),
                });
                if d.central {
                    if let Ok(n) = retain_arg(d.keep_all, &d.retain) {
                        args["retain_compactions"] = n;
                    }
                }
                let ctx = self.ctx();
                match self.run_worksharing(name, &args, &ctx) {
                    Ok(v) => {
                        self.settings.worksharing_user = Some(d.user.trim().to_string());
                        if let Err(e) = self.settings.save() {
                            crate::report::record(format!("settings not saved: {}", e.len()));
                        }
                        let path = v["path"].as_str().unwrap_or_default();
                        self.say(
                            if d.central {
                                format!(
                                    "Saved as central ({}); your local copy is {path}",
                                    retention_text(&v["retain_compactions"])
                                )
                            } else {
                                format!("Created and opened local copy {path}")
                            },
                            false,
                        );
                    }
                    Err(e) => {
                        self.say(format!("{title}: {}", error_text(&e)), true);
                        self.collaborate.create = Some(d);
                    }
                }
            }
            Some(false) => {}
            None if open => self.collaborate.create = Some(d),
            None => {}
        }
    }

    fn sync_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.collaborate.sync.take() else {
            return;
        };
        let central = self
            .worksharing
            .as_ref()
            .map(|w| w.local().central.clone())
            .unwrap_or_default();
        let mut open = true;
        let mut answer = None;
        crate::ui::windows::centred(egui::Window::new("Synchronize with Central"), ctx)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .min_width(WINDOW_MIN_WIDTH)
            .show(ctx, |ui| {
                ui.label(format!("Central: {central}"));
                ui.add_space(crate::theme::spacing::PANEL_PAD);
                ui.label("After synchronizing, relinquish:");
                for (i, (key, label)) in RELINQUISH.iter().enumerate() {
                    let r = ui.checkbox(&mut d.relinquish[i], *label);
                    noted(ui, &format!("sync:{key}"), r);
                }
                ui.add_space(crate::theme::spacing::PANEL_PAD);
                ui.label("Comment");
                let r = ui.add(
                    egui::TextEdit::multiline(&mut d.comment)
                        .desired_rows(2)
                        .desired_width(FIELD_WIDTH),
                );
                noted(ui, "sync:comment", r);
                answer = ok_cancel(ui, "sync", "OK", true);
            });
        match answer {
            Some(true) => {
                let relinquish: serde_json::Map<String, Value> = RELINQUISH
                    .iter()
                    .zip(d.relinquish)
                    .map(|((k, _), on)| (k.to_string(), Value::Bool(on)))
                    .collect();
                let mut args = json!({ "relinquish": relinquish });
                if !d.comment.trim().is_empty() {
                    args["comment"] = json!(d.comment.trim());
                }
                self.synchronize(args);
            }
            Some(false) => {}
            None if open => self.collaborate.sync = Some(d),
            None => {}
        }
    }

    fn requests_window(&mut self, ctx: &egui::Context) {
        let Some(mut d) = self.collaborate.requests.take() else {
            return;
        };
        let mut sel: Vec<ferro_core::ElementId> =
            self.interaction.selection().iter().copied().collect();
        sel.sort();
        let mut open = true;
        let mut act: Option<(&'static str, Value)> = None;
        let mut refresh = false;
        crate::ui::windows::centred(egui::Window::new("Editing Requests"), ctx)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .min_width(WINDOW_MIN_WIDTH)
            .show(ctx, |ui| {
                if d.rows.is_empty() {
                    ui.label("No editing requests.");
                }
                egui::Grid::new("editing_requests")
                    .striped(true)
                    .show(ui, |ui| {
                        for (i, r) in d.rows.iter().enumerate() {
                            let who = if r.to_me {
                                format!("{} asks you", r.from)
                            } else if r.from_me {
                                format!("You asked {}", r.to)
                            } else {
                                format!("{} asked {}", r.from, r.to)
                            };
                            ui.label(who);
                            ui.label(format!("{} element(s)", r.elements));
                            ui.label(&r.message);
                            ui.label(&r.status);
                            if r.to_me && r.status == "pending" {
                                if button(ui, &format!("requests:grant:{i}"), "Grant").clicked() {
                                    act = Some((
                                        "set_editing_request",
                                        json!({"request": r.uid, "granted": true}),
                                    ));
                                }
                                if button(ui, &format!("requests:deny:{i}"), "Deny").clicked() {
                                    act = Some((
                                        "set_editing_request",
                                        json!({"request": r.uid, "granted": false}),
                                    ));
                                }
                            }
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.label("Message to the owners");
                let r =
                    ui.add(egui::TextEdit::singleline(&mut d.message).desired_width(FIELD_WIDTH));
                noted(ui, "requests:message", r);
                ui.horizontal(|ui| {
                    let r = ui
                        .add_enabled(
                            !sel.is_empty(),
                            egui::Button::new("Request selected elements"),
                        )
                        .on_disabled_hover_text("Select the elements you need first");
                    if noted(ui, "requests:request", r).clicked() {
                        let mut args = json!({ "elements": sel });
                        if !d.message.trim().is_empty() {
                            args["message"] = json!(d.message.trim());
                        }
                        act = Some(("request_elements", args));
                    }
                    if button(ui, "requests:refresh", "Refresh").clicked() {
                        refresh = true;
                    }
                });
            });
        if !open {
            return;
        }
        self.collaborate.requests = Some(d);
        if let Some((name, args)) = act {
            let ctx = self.ctx();
            match self.run_worksharing(name, &args, &ctx) {
                Ok(v) if name == "request_elements" => {
                    let n = v["requests"].as_array().map_or(0, Vec::len);
                    let m = if n == 0 {
                        "No request needed: the selected elements are free or yours".to_string()
                    } else {
                        format!("Sent {n} editing request(s)")
                    };
                    self.say(m, false);
                }
                Ok(v) => {
                    let m = format!(
                        "Editing request {}",
                        v["status"].as_str().unwrap_or("answered")
                    );
                    self.say(m, false);
                }
                Err(e) => self.say(format!("Editing Requests: {}", error_text(&e)), true),
            }
            refresh = true;
        }
        if refresh {
            self.refresh_requests();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_central_is_proposed_beside_the_open_file_and_a_local_copy_beside_the_central() {
        let home = Path::new("/home/an");
        let c = central_path(Some(Path::new("/work/house.fro")), "House", home);
        assert_eq!(c, Path::new("/work/house.ferro-central"));
        assert_eq!(local_copy_path(&c, "An"), Path::new("/work/house_An.fro"));
        let new = central_path(None, "Project 1", home);
        assert_eq!(new, Path::new("/home/an/Project 1.ferro-central"));
    }

    #[test]
    fn a_local_copy_name_survives_an_empty_or_odd_user_name() {
        let c = Path::new("/w/house.ferro-central");
        assert_eq!(local_copy_path(c, ""), Path::new("/w/house_local.fro"));
        assert_eq!(local_copy_path(c, "a/b c"), Path::new("/w/house_a_b_c.fro"));
        assert_eq!(
            local_copy_path(Path::new("/w/odd"), "An"),
            Path::new("/w/odd_An.fro")
        );
    }

    #[test]
    fn the_retention_count_is_a_whole_number_or_keep_all() {
        assert_eq!(retain_arg(false, "10"), Ok(json!(10)));
        assert_eq!(retain_arg(false, " 3 "), Ok(json!(3)));
        assert_eq!(retain_arg(false, "0"), Ok(json!(0)));
        assert_eq!(retain_arg(true, "anything"), Ok(Value::Null));
        for bad in ["", "-1", "1.5", "ten", "4294967296"] {
            assert!(retain_arg(false, bad).is_err(), "{bad:?}");
        }
        assert_eq!(retention_text(&json!(3)), "keeps 3 compactions");
        assert_eq!(retention_text(&json!(1)), "keeps 1 compaction");
        assert_eq!(retention_text(&Value::Null), "keeps all compactions");
    }

    #[test]
    fn a_leading_tilde_is_the_home_folder() {
        let Some(home) = std::env::var_os("HOME") else {
            return;
        };
        assert_eq!(
            expand_home("~/x/y.fro"),
            PathBuf::from(home).join("x/y.fro")
        );
        assert_eq!(expand_home(" /abs/y.fro "), PathBuf::from("/abs/y.fro"));
        assert_eq!(expand_home("a~/b"), PathBuf::from("a~/b"));
    }
}
