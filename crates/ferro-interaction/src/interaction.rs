//! `Interaction`: the headless state between user input and commands
//! (ADR 0038 §1, §4).

use crate::tools::{ToolKind, ToolState};
use ferro_core::model::Document;
use ferro_core::ops::Failure;

/// One abstract user event (ADR 0038 §3).
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// Start `tool`, on the drawing method or variant with stable key
    /// `method` if given (`wall.chain`).
    StartTool {
        tool: ToolKind,
        method: Option<String>,
    },
}

/// What one input produced (ADR 0038 §4).
#[derive(Debug, Clone, Default)]
pub struct Output {
    /// Why the input was not valid now, with a stable code.
    pub refusal: Option<Failure>,
}

/// The running tool with its drawing method, options and picks.
pub struct Interaction {
    tool: ToolState,
}

impl Default for Interaction {
    fn default() -> Self {
        Interaction {
            tool: ToolState::new(ToolKind::Select),
        }
    }
}

impl Interaction {
    /// Idle, with the Select tool.
    pub fn new() -> Self {
        Self::default()
    }

    /// The running tool.
    pub fn tool(&self) -> &ToolState {
        &self.tool
    }

    /// Apply one input against `doc`. Never mutates `doc`.
    pub fn input(&mut self, _doc: &Document, input: Input) -> Output {
        match input {
            Input::StartTool { tool, method } => {
                let mut t = ToolState::new(tool);
                if let Some(key) = method {
                    if !t.set_method_key(&key) {
                        return Output {
                            refusal: Some(Failure::error(
                                "ferro.interaction.unknown_method",
                                format!("{tool:?} has no drawing method {key:?}"),
                                Vec::new(),
                            )),
                            ..Output::default()
                        };
                    }
                }
                self.tool = t;
                Output::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn start(i: &mut Interaction, tool: ToolKind, method: Option<&str>) -> Output {
        i.input(
            &Document::new("T"),
            Input::StartTool {
                tool,
                method: method.map(str::to_string),
            },
        )
    }

    #[test]
    fn start_tool_runs_the_tool_on_the_named_method() {
        let mut i = Interaction::new();
        assert_eq!(i.tool().kind, ToolKind::Select);
        let key = ToolKind::Wall.methods()[1].key;
        let out = start(&mut i, ToolKind::Wall, Some(key));
        assert!(out.refusal.is_none());
        assert_eq!(i.tool().kind, ToolKind::Wall);
        assert_eq!(i.tool().method().map(|m| m.key), Some(key));
        let out = start(&mut i, ToolKind::Line, None);
        assert!(out.refusal.is_none());
        assert_eq!(i.tool().kind, ToolKind::Line);
    }

    #[test]
    fn an_unknown_method_is_refused_and_keeps_the_running_tool() {
        let mut i = Interaction::new();
        start(&mut i, ToolKind::Line, None);
        let out = start(&mut i, ToolKind::Wall, Some("wall.nope"));
        let f = out.refusal.expect("refused");
        assert_eq!(f.code, "ferro.interaction.unknown_method");
        assert_eq!(i.tool().kind, ToolKind::Line);
        let out = start(&mut i, ToolKind::Wall, Some(""));
        assert!(out.refusal.is_some(), "an empty key is no method");
    }
}
