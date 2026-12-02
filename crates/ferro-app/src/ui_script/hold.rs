//! A mouse button a script holds across steps (ADR 0023 amendment 2):
//! `press`, then `move` drags and `key` / `text` reach the tool while held,
//! then `release`.

use super::step::{Frames, DRAG_STEPS};
use eframe::egui::{Event, Modifiers, PointerButton, Pos2};

/// The button held down, its modifiers and the `press` step's number.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Held {
    pub button: PointerButton,
    pub mods: Modifiers,
    pub step: usize,
}

/// The script's pointer: its last position and the held button, if any.
#[derive(Debug, Default)]
pub struct Hold {
    pointer: Option<Pos2>,
    held: Option<Held>,
}

impl Hold {
    /// The held button, if any.
    pub fn held(&self) -> Option<Held> {
        self.held
    }

    /// Record where `frames` leave the pointer.
    pub fn note(&mut self, frames: &Frames) {
        for e in frames.iter().flatten() {
            match e {
                Event::PointerMoved(p) | Event::PointerButton { pos: p, .. } => {
                    self.pointer = Some(*p)
                }
                _ => {}
            }
        }
    }

    /// Step `step` presses `b` at `p` and keeps it held.
    pub fn press(
        &mut self,
        step: usize,
        p: Pos2,
        b: PointerButton,
        m: Modifiers,
    ) -> Result<Frames, String> {
        if let Some(h) = self.held {
            return Err(format!(
                "{:?} is still held since step {}",
                h.button, h.step
            ));
        }
        self.held = Some(Held {
            button: b,
            mods: m,
            step,
        });
        let mut f = Vec::new();
        if !m.is_none() {
            f.push(vec![Event::ModifiersChanged(m)]);
        }
        f.push(vec![Event::PointerMoved(p)]);
        f.push(vec![Event::PointerButton {
            pos: p,
            button: b,
            pressed: true,
            modifiers: m,
        }]);
        Ok(f)
    }

    /// Move the pointer to `p` in `frames` equal steps (default: one, or
    /// [`DRAG_STEPS`] while a button is held, as `drag` moves).
    pub fn move_to(&self, p: Pos2, frames: Option<u32>) -> Frames {
        let n = frames.unwrap_or(if self.held.is_some() {
            DRAG_STEPS as u32
        } else {
            1
        });
        let n = n.max(1);
        let a = self.pointer.unwrap_or(p);
        (1..=n)
            .map(|i| vec![Event::PointerMoved(a.lerp(p, i as f32 / n as f32))])
            .collect()
    }

    /// Drag to `to` (if given) and release `b` where the pointer ends.
    pub fn release(&mut self, b: PointerButton, to: Option<Pos2>) -> Result<Frames, String> {
        let h = match self.held {
            Some(h) if h.button == b => h,
            Some(h) => {
                return Err(format!(
                    "{b:?} is not held; {:?} is (step {})",
                    h.button, h.step
                ))
            }
            None => return Err(format!("{b:?} is not held")),
        };
        let mut f = match to {
            Some(p) => self.move_to(p, None),
            None => Vec::new(),
        };
        let pos = to.or(self.pointer).ok_or("the pointer has not moved yet")?;
        self.held = None;
        f.push(vec![Event::PointerButton {
            pos,
            button: b,
            pressed: false,
            modifiers: h.mods,
        }]);
        if !h.mods.is_none() {
            f.push(vec![Event::ModifiersChanged(Modifiers::NONE)]);
        }
        Ok(f)
    }

    /// Why step kind `kind` cannot run while a button is held, if it cannot:
    /// steps that press a button themselves or open another document.
    pub fn blocks(&self, kind: &str) -> Option<String> {
        let h = self.held?;
        matches!(
            kind,
            "click"
                | "double_click"
                | "drag"
                | "click_registry"
                | "click_label"
                | "hover"
                | "exercise"
                | "open"
        )
        .then(|| {
            format!(
                "{:?} is held since step {}: `release` it before `{kind}`",
                h.button, h.step
            )
        })
    }

    /// `frames` of a key step, with the held modifiers set again where the
    /// step clears its own.
    pub fn keep_mods(&self, mut frames: Frames) -> Frames {
        if let Some(h) = self.held.filter(|h| !h.mods.is_none()) {
            if frames
                .iter()
                .flatten()
                .any(|e| matches!(e, Event::ModifiersChanged(_)))
            {
                frames.push(vec![Event::ModifiersChanged(h.mods)]);
            }
        }
        frames
    }

    /// The failure when the script ends with a button held.
    pub fn left_held(&self) -> Option<String> {
        self.held.map(|h| {
            format!(
                "{:?} pressed at step {} is still held at the end",
                h.button, h.step
            )
        })
    }
}
