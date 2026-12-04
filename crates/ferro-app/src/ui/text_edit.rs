//! The in-place text editor (ADR 0016 §9): double-clicking a text note
//! opens a multi-line editor over it at its size and alignment. Enter adds
//! a line; Ctrl / Cmd + Enter or a click outside commits one
//! `set_text_note` (`content`); Esc cancels with nothing changed. A commit
//! the command refuses (empty text) keeps the editor open with the reason.

use crate::app::FerroApp;
use crate::ui::drawn::note;
use eframe::egui::{self, Color32, FontId, Key, Modifiers, Rect, RichText};
use ferro_core::model::{Document, ElementBody};
use ferro_core::{AnyCommand, ElementId};

/// The open editor (app state, not saved).
#[derive(Debug, Clone, PartialEq)]
pub struct TextEditState {
    /// The text note being edited.
    pub note: ElementId,
    /// The text as typed so far.
    pub buffer: String,
    /// Why the last commit was refused, if it was.
    pub error: Option<String>,
    /// Focus the text box on the next frame.
    focus: bool,
}

/// Where the edited note is drawn this frame: its text box on screen
/// (points), the text height (points), its horizontal alignment and style.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextPlacement {
    pub rect: Rect,
    pub size: f32,
    pub align: egui::Align,
    pub bold: bool,
    pub italic: bool,
}

/// The egui memory key the annotation overlay writes the edited note and
/// its [`TextPlacement`] under.
pub fn placement_id() -> egui::Id {
    egui::Id::unique("ferro_text_edit_placement")
}

/// The content of text note `id`, if it is one.
pub fn content_of(doc: &Document, id: ElementId) -> Option<String> {
    match &doc.get(id)?.body {
        ElementBody::TextNote(t) => Some(t.content.clone()),
        _ => None,
    }
}

/// The `set_text_note` that writes `text` into note `id`; `None` when the
/// text did not change.
pub fn commit_command(doc: &Document, id: ElementId, text: &str) -> Option<AnyCommand> {
    let old = content_of(doc, id)?;
    if old == text {
        return None;
    }
    AnyCommand::from_tool(
        "set_text_note",
        &serde_json::json!({ "text_note": id, "content": text }),
    )
    .ok()
}

/// How a refused commit reads in the editor: message and code.
fn refusal(f: &[ferro_core::ops::Failure]) -> String {
    f.first()
        .map(|x| format!("{} ({})", x.message, x.code))
        .unwrap_or_else(|| "The text was not changed".into())
}

impl FerroApp {
    /// Open the editor on text note `id`; `false` when it is not one.
    pub(crate) fn open_text_edit(&mut self, id: ElementId) -> bool {
        let Some(text) = content_of(self.doc(), id) else {
            return false;
        };
        *self.interaction.selection_mut() = std::iter::once(id).collect();
        self.text_edit = Some(TextEditState {
            note: id,
            buffer: text,
            error: None,
            focus: true,
        });
        self.say(
            "Editing text: Enter adds a line, Ctrl+Enter or a click outside commits, Esc cancels",
            false,
        );
        true
    }

    /// Close the editor, changing nothing.
    pub(crate) fn cancel_text_edit(&mut self) {
        if self.text_edit.take().is_some() {
            self.say("Text edit cancelled", false);
        }
    }

    /// Commit the editor: one `set_text_note`, or nothing when the text did
    /// not change. A refused commit keeps the editor open with the reason;
    /// returns whether the editor closed.
    pub(crate) fn commit_text_edit(&mut self) -> bool {
        let Some(st) = self.text_edit.clone() else {
            return true;
        };
        let Some(cmd) = commit_command(self.doc(), st.note, &st.buffer) else {
            self.text_edit = None;
            return true;
        };
        if let Err(f) = self.preview_here(&cmd) {
            let why = refusal(&f);
            self.say(why.clone(), true);
            if let Some(s) = self.text_edit.as_mut() {
                s.error = Some(why);
                s.focus = true;
            }
            return false;
        }
        let ok = self.run(cmd);
        if ok {
            self.text_edit = None;
        }
        ok
    }

    /// Draw the editor over its note (each frame while open).
    pub(crate) fn text_edit_ui(&mut self, ctx: &egui::Context) {
        let Some(mut st) = self.text_edit.clone() else {
            return;
        };
        if content_of(self.doc(), st.note).is_none() {
            self.text_edit = None;
            return;
        }
        let placed = ctx
            .data(|d| d.get_temp::<(ElementId, TextPlacement)>(placement_id()))
            .filter(|(n, _)| *n == st.note)
            .map(|(_, p)| p);
        let fallback = self
            .viewport_rect
            .map(|r| r.center())
            .unwrap_or(egui::pos2(400.0, 300.0));
        let place = placed.unwrap_or(TextPlacement {
            rect: Rect::from_min_size(fallback, egui::vec2(160.0, 20.0)),
            size: 14.0,
            align: egui::Align::LEFT,
            bold: false,
            italic: false,
        });
        let size = place.size.clamp(11.0, 72.0);
        let commit_key = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let family = crate::ui::annotation_overlay::face(place.bold, place.italic);
        let lines = st.buffer.lines().count().max(1);
        let width = place.rect.width().max(size * 6.0) + size;
        let area = egui::Area::new(egui::Id::unique("ferro_text_edit_area"))
            .order(egui::Order::Foreground)
            .fixed_pos(place.rect.min - egui::vec2(4.0, 4.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .inner_margin(egui::Margin::same(3))
                    .show(ui, |ui| {
                        let edit = egui::TextEdit::multiline(&mut st.buffer)
                            .font(FontId::new(size, family))
                            .align(egui::Align2([place.align, egui::Align::TOP]))
                            .desired_width(width)
                            .desired_rows(lines)
                            .lock_focus(true)
                            .frame(egui::Frame::NONE);
                        let r = ui.add(edit);
                        note(ui, "text_edit:box", "Text", r.rect);
                        if st.focus {
                            r.request_focus();
                            st.focus = false;
                        }
                        if r.changed() {
                            st.error = None;
                        }
                        ui.horizontal(|ui| {
                            let ok = ui
                                .small_button("✓")
                                .on_hover_text("Commit (Ctrl+Enter or a click outside)");
                            note(ui, "text_edit:commit", "✓", ok.rect);
                            if let Some(e) = &st.error {
                                ui.label(
                                    RichText::new(e)
                                        .small()
                                        .color(Color32::from_rgb(200, 60, 50)),
                                );
                            }
                            ok.clicked()
                        })
                        .inner
                    })
                    .inner
            });
        let clicked_ok = area.inner;
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        self.text_edit = Some(st);
        if commit_key || clicked_ok || outside {
            self.commit_text_edit();
        }
    }
}

#[cfg(test)]
mod tests;
