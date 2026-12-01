//! The steps of a UI script (ADR 0023): parsing and the egui events each
//! input step injects, frame by frame. Positions are window points.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use serde::Deserialize;

/// A position in a step: window points, a fraction of the viewport rect,
/// or the centre of a drawn widget.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum At {
    /// `[x, y]` in window points from the top-left corner.
    Window([f32; 2]),
    /// `{"viewport": [fx, fy]}`: 0..1 across and down the viewport.
    Viewport { viewport: [f32; 2] },
    /// `{"drawn": "<id>", "offset": [dx, dy]}`: the centre of the drawn
    /// widget `id` (as `click_registry` takes, e.g. a section grip
    /// `section:box_grip:z_max`), moved by `offset` points.
    Drawn {
        drawn: String,
        #[serde(default)]
        offset: [f32; 2],
    },
}

impl At {
    /// The window point, given the viewport rect (`None` if not shown) and
    /// the on-screen rect of a drawn widget by id.
    pub fn resolve(
        &self,
        viewport: Option<egui::Rect>,
        drawn: &dyn Fn(&str) -> Option<egui::Rect>,
    ) -> Result<Pos2, String> {
        match self {
            At::Window([x, y]) => Ok(Pos2::new(*x, *y)),
            At::Viewport { viewport: [fx, fy] } => {
                let r = viewport.ok_or("the viewport is not shown")?;
                Ok(r.min + Vec2::new(fx * r.width(), fy * r.height()))
            }
            At::Drawn { drawn: id, offset } => drawn(id)
                .map(|r| r.center() + Vec2::new(offset[0], offset[1]))
                .ok_or_else(|| format!("`{id}` is not on screen")),
        }
    }
}

/// A mouse button name in a step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    #[default]
    #[serde(alias = "primary")]
    Left,
    #[serde(alias = "secondary")]
    Right,
    Middle,
}

impl Button {
    /// The egui pointer button.
    pub fn egui(self) -> PointerButton {
        match self {
            Button::Left => PointerButton::Primary,
            Button::Right => PointerButton::Secondary,
            Button::Middle => PointerButton::Middle,
        }
    }
}

/// One check of an `assert` step.
#[derive(Debug, Clone, PartialEq)]
pub enum Check {
    /// Number of selected elements.
    SelectionCount(usize),
    /// Number of elements in the document.
    ElementCount(usize),
    /// Name of the step Undo would undo (`""`: nothing to undo).
    UndoLabel(String),
    /// Name of the step Redo would redo (`""`: nothing to redo).
    RedoLabel(String),
    /// The running tool: its registry id (`wall`) or label (`Wall`).
    ToolActive(String),
    /// The double-click editing state: `none`, `form`, `type` or `element`.
    EditState(String),
    /// The registry entry the latest click ran (`""`: none since the
    /// latest `click_registry` or `click_label`).
    Invoked(String),
    /// No crash report was written since the script started.
    NoPanic,
    /// The document version against one recorded by `mark`.
    DocVersion(DocVersion),
}

/// `doc_version` of an `assert`: exactly one of `equals` (the document is
/// unchanged since `mark` `label`) and `changed_since` (it changed).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocVersion {
    pub equals: Option<String>,
    pub changed_since: Option<String>,
}

impl DocVersion {
    /// The `mark` label and whether the version must still equal it.
    pub fn target(&self) -> Result<(&str, bool), String> {
        match (&self.equals, &self.changed_since) {
            (Some(l), None) => Ok((l, true)),
            (None, Some(l)) => Ok((l, false)),
            _ => Err("doc_version takes exactly one of `equals`, `changed_since`".into()),
        }
    }
}

/// The checks of an `assert` step: `{"do": "assert", "selection_count": 1, ...}`.
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checks {
    pub selection_count: Option<usize>,
    pub element_count: Option<usize>,
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
    pub tool_active: Option<String>,
    pub edit_state: Option<String>,
    pub invoked: Option<String>,
    pub doc_version: Option<DocVersion>,
    /// `true` checks that nothing panicked.
    #[serde(default)]
    pub no_panic: bool,
}

impl Checks {
    /// The checks asked for, in a fixed order.
    pub fn list(&self) -> Vec<Check> {
        let mut v = Vec::new();
        if let Some(n) = self.selection_count {
            v.push(Check::SelectionCount(n));
        }
        if let Some(n) = self.element_count {
            v.push(Check::ElementCount(n));
        }
        if let Some(s) = &self.undo_label {
            v.push(Check::UndoLabel(s.clone()));
        }
        if let Some(s) = &self.redo_label {
            v.push(Check::RedoLabel(s.clone()));
        }
        if let Some(s) = &self.tool_active {
            v.push(Check::ToolActive(s.clone()));
        }
        if let Some(s) = &self.edit_state {
            v.push(Check::EditState(s.clone()));
        }
        if let Some(s) = &self.invoked {
            v.push(Check::Invoked(s.clone()));
        }
        if self.no_panic {
            v.push(Check::NoPanic);
        }
        if let Some(d) = &self.doc_version {
            v.push(Check::DocVersion(d.clone()));
        }
        v
    }
}

/// One step of a UI script, `{"do": "<kind>", ...}`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    /// Let `n` frames pass.
    WaitFrames { n: u32 },
    /// Wait until no script, AI request or AI setup job (detecting,
    /// registering, downloading, starting, testing), drag, scroll or View
    /// Cube animation is running. Frames can be very short (no vsync while
    /// the window is hidden), so wait for idle rather than counting frames.
    /// Fails after `timeout_s` seconds when given, else after 600 frames
    /// and at least 10 s.
    WaitIdle {
        #[serde(default)]
        timeout_s: Option<u64>,
    },
    /// Move the pointer, in `frames` equal steps (default 1; while a
    /// button is held it drags, by default over as many frames as `drag`).
    Move {
        at: At,
        #[serde(default)]
        frames: Option<u32>,
    },
    /// Move to `at` and press `button`; it stays held until `release`.
    Press {
        at: At,
        #[serde(default)]
        button: Button,
        #[serde(default)]
        mods: Vec<String>,
    },
    /// Release the held `button` where the pointer is.
    Release {
        #[serde(default)]
        button: Button,
    },
    /// Record the document version under `label` (`assert doc_version`).
    Mark { label: String },
    /// Press and release a mouse button.
    Click {
        at: At,
        #[serde(default)]
        button: Button,
        #[serde(default)]
        mods: Vec<String>,
    },
    /// Two left clicks.
    DoubleClick {
        at: At,
        #[serde(default)]
        mods: Vec<String>,
    },
    /// Press at `from`, move to `to` over several frames, release.
    Drag {
        from: At,
        to: At,
        #[serde(default)]
        button: Button,
        #[serde(default)]
        mods: Vec<String>,
    },
    /// Mouse wheel at `at`, points (positive `dy` scrolls content down);
    /// `settle` frames follow (default: until smooth scrolling ends).
    /// `trackpad: true` sends it as two-finger trackpad scrolling, split
    /// over `frames` frames (default 1) like a real trackpad.
    Scroll {
        #[serde(default)]
        dx: f32,
        dy: f32,
        at: At,
        #[serde(default)]
        mods: Vec<String>,
        #[serde(default)]
        settle: Option<u32>,
        #[serde(default)]
        trackpad: bool,
        #[serde(default)]
        frames: Option<u32>,
    },
    /// Trackpad pinch at `at`: zoom by `factor` (> 1 zooms in), split over
    /// `frames` frames (default 6); `settle` frames follow (default 2).
    Pinch {
        factor: f32,
        at: At,
        #[serde(default)]
        frames: Option<u32>,
        #[serde(default)]
        settle: Option<u32>,
    },
    /// Start recording frame times (cleared at each `perf_start`).
    PerfStart,
    /// Log frame times since `perf_start` under `label` (also to
    /// `<out>/perf.txt`): build ms (CPU, start of input to end of UI,
    /// viewport render included) and frame interval ms, mean / p95 / max.
    /// Fails when the p95 build time exceeds `max_ms`.
    PerfReport {
        label: String,
        #[serde(default)]
        max_ms: Option<f32>,
    },
    /// Press and release key `name` (egui names: `Z`, `Enter`, `Escape`…).
    Key {
        name: String,
        #[serde(default)]
        mods: Vec<String>,
    },
    /// Type `text` one character per key press (`\n` presses Enter).
    Text { text: String },
    /// Click the drawn button of registry entry `id`, or Ribbon tab `tab:<name>`.
    /// Fails when a window or popup is drawn over it (the click would land there).
    ClickRegistry { id: String },
    /// Click the one drawn registry button or Ribbon tab labelled `label`.
    ClickLabel { label: String },
    /// Move the pointer over registry entry `id` and keep it there for its
    /// tooltip (a disabled button's reason is shown there): the next step
    /// waits egui's tooltip delay in real time.
    Hover { id: String },
    /// Click every entry of `place` in turn and check that each runs:
    /// `tab:<name>` (a Ribbon tab, `tab:contextual` included),
    /// `tool_strip` or `quick_access`. See `ui_script::exercise`.
    Exercise {
        place: String,
        /// Entry ids not to click (native file dialogs, quitting).
        #[serde(default)]
        skip: Vec<String>,
        /// Category re-selected before each entry (for `tab:contextual`).
        #[serde(default)]
        select: Option<String>,
        /// Screenshot each disabled entry's tooltip.
        #[serde(default)]
        shots: bool,
    },
    /// One entry of an `exercise`, written by the driver (never parsed):
    /// it becomes plain steps when it runs, by the entry's state then.
    #[serde(skip)]
    Entry(super::exercise::Leaf),
    /// Select every placed element of `category` (its stable name, `walls`);
    /// `""` clears the selection.
    Select { category: String },
    /// Set the window's inner size, points.
    Resize { size: [f32; 2] },
    /// Run an `AnyCommand` (`{"command": "<verb_noun>", ...}`) as one undo step.
    RunCommand { command: serde_json::Value },
    /// Open a project file (relative to the script's folder).
    Open { path: String },
    /// Save the composited window to `<out>/<name>.png`.
    Screenshot { name: String },
    /// Check app state.
    Assert(Checks),
    /// End the script and close the app.
    Quit,
}

impl Step {
    /// The step kind as written in the script.
    pub fn kind(&self) -> &'static str {
        match self {
            Step::WaitFrames { .. } => "wait_frames",
            Step::WaitIdle { .. } => "wait_idle",
            Step::Move { .. } => "move",
            Step::Press { .. } => "press",
            Step::Release { .. } => "release",
            Step::Mark { .. } => "mark",
            Step::Click { .. } => "click",
            Step::DoubleClick { .. } => "double_click",
            Step::Drag { .. } => "drag",
            Step::Scroll { .. } => "scroll",
            Step::Pinch { .. } => "pinch",
            Step::PerfStart => "perf_start",
            Step::PerfReport { .. } => "perf_report",
            Step::Key { .. } => "key",
            Step::Text { .. } => "text",
            Step::ClickRegistry { .. } => "click_registry",
            Step::ClickLabel { .. } => "click_label",
            Step::Hover { .. } => "hover",
            Step::Exercise { .. } => "exercise",
            Step::Entry(_) => "entry",
            Step::Select { .. } => "select",
            Step::Resize { .. } => "resize",
            Step::RunCommand { .. } => "run_command",
            Step::Open { .. } => "open",
            Step::Screenshot { .. } => "screenshot",
            Step::Assert(_) => "assert",
            Step::Quit => "quit",
        }
    }
}

/// Parse a script (a JSON array of steps, or `{"steps": [...]}`); the error
/// names the first bad step.
pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let raw: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let list = match raw {
        serde_json::Value::Array(v) => v,
        serde_json::Value::Object(mut o) => match o.remove("steps") {
            Some(serde_json::Value::Array(v)) => v,
            _ => return Err("expected an array of steps or {\"steps\": [...]}".into()),
        },
        _ => return Err("expected an array of steps or {\"steps\": [...]}".into()),
    };
    list.into_iter()
        .enumerate()
        .map(|(i, v)| {
            let step = serde_json::from_value::<Step>(v).map_err(|e| format!("step {i}: {e}"))?;
            match &step {
                Step::Assert(c) if c.list().is_empty() => {
                    Err(format!("step {i}: assert checks nothing"))
                }
                Step::Assert(Checks {
                    doc_version: Some(d),
                    ..
                }) if d.target().is_err() => Err(format!("step {i}: {}", d.target().unwrap_err())),
                _ => Ok(step),
            }
        })
        .collect()
}

/// The egui modifiers of names `cmd`, `ctrl`, `shift`, `alt` (`option`).
/// `cmd` is Command on macOS and Ctrl elsewhere.
pub fn modifiers(names: &[String], mac: bool) -> Result<Modifiers, String> {
    let mut m = Modifiers::NONE;
    for n in names {
        match n.to_ascii_lowercase().as_str() {
            "cmd" | "command" => {
                m.command = true;
                if mac {
                    m.mac_cmd = true;
                } else {
                    m.ctrl = true;
                }
            }
            "ctrl" | "control" => {
                m.ctrl = true;
                if !mac {
                    m.command = true;
                }
            }
            "shift" => m.shift = true,
            "alt" | "option" => m.alt = true,
            other => return Err(format!("unknown modifier `{other}`")),
        }
    }
    Ok(m)
}

/// The egui key named `name` (`z`, `Z`, `enter`, `Escape`, `ArrowUp`, `5`…).
pub fn key(name: &str) -> Result<Key, String> {
    if let Some(k) = Key::from_name(name) {
        return Ok(k);
    }
    let mut cs = name.chars();
    let cap: String = match cs.next() {
        Some(c) if name.chars().count() == 1 => c.to_uppercase().collect(),
        Some(c) => c.to_uppercase().chain(cs).collect(),
        None => String::new(),
    };
    Key::from_name(&cap).ok_or_else(|| format!("unknown key `{name}`"))
}

/// Input events per frame, oldest first.
pub type Frames = Vec<Vec<Event>>;

fn button(pos: Pos2, b: PointerButton, pressed: bool, m: Modifiers) -> Event {
    Event::PointerButton {
        pos,
        button: b,
        pressed,
        modifiers: m,
    }
}

fn key_event(k: Key, pressed: bool, m: Modifiers) -> Event {
    Event::Key {
        key: k,
        physical_key: Some(k),
        pressed,
        repeat: false,
        modifiers: m,
    }
}

/// Wrap `frames` in modifier presses: set them first, clear them last.
fn with_mods(m: Modifiers, mut frames: Frames) -> Frames {
    if m.is_none() {
        return frames;
    }
    frames.insert(0, vec![Event::ModifiersChanged(m)]);
    frames.push(vec![Event::ModifiersChanged(Modifiers::NONE)]);
    frames
}

/// Move to `p`, then press and release `b`.
pub fn click(p: Pos2, b: PointerButton, m: Modifiers) -> Frames {
    with_mods(
        m,
        vec![
            vec![Event::PointerMoved(p)],
            vec![button(p, b, true, m)],
            vec![button(p, b, false, m)],
        ],
    )
}

/// Two left clicks at `p`, one event per frame.
pub fn double_click(p: Pos2, m: Modifiers) -> Frames {
    let b = PointerButton::Primary;
    with_mods(
        m,
        vec![
            vec![Event::PointerMoved(p)],
            vec![button(p, b, true, m)],
            vec![button(p, b, false, m)],
            vec![button(p, b, true, m)],
            vec![button(p, b, false, m)],
        ],
    )
}

/// Frames a drag moves over between press and release.
pub const DRAG_STEPS: usize = 12;

/// Press `b` at `a`, move to `z` in [`DRAG_STEPS`] frames, release.
pub fn drag(a: Pos2, z: Pos2, b: PointerButton, m: Modifiers) -> Frames {
    let mut f = vec![vec![Event::PointerMoved(a)], vec![button(a, b, true, m)]];
    for i in 1..=DRAG_STEPS {
        let t = i as f32 / DRAG_STEPS as f32;
        f.push(vec![Event::PointerMoved(a.lerp(z, t))]);
    }
    f.push(vec![button(z, b, false, m)]);
    with_mods(m, f)
}

/// Move to `p`, then one wheel event of `delta` points.
pub fn scroll(p: Pos2, delta: Vec2, m: Modifiers) -> Frames {
    with_mods(
        m,
        vec![
            vec![Event::PointerMoved(p)],
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta,
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: m,
            }],
        ],
    )
}

/// Move to `p`, then two-finger trackpad scrolling of `delta` points in
/// `n` equal events, one per frame, between a start and an end phase.
pub fn trackpad_scroll(p: Pos2, delta: Vec2, n: u32, m: Modifiers) -> Frames {
    let n = n.max(1);
    let wheel = |delta: Vec2, phase| Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta,
        phase,
        source: egui::MouseWheelSource::Trackpad,
        modifiers: m,
    };
    let mut f = vec![
        vec![Event::PointerMoved(p)],
        vec![wheel(Vec2::ZERO, egui::TouchPhase::Start)],
    ];
    for _ in 0..n {
        f.push(vec![wheel(delta / n as f32, egui::TouchPhase::Move)]);
    }
    f.push(vec![wheel(Vec2::ZERO, egui::TouchPhase::End)]);
    with_mods(m, f)
}

/// Move to `p`, then a pinch zooming by `factor` in `n` equal steps, one
/// per frame.
pub fn pinch(p: Pos2, factor: f32, n: u32) -> Frames {
    let n = n.max(1);
    let k = factor.max(0.01).powf(1.0 / n as f32);
    let mut f = vec![vec![Event::PointerMoved(p)]];
    for _ in 0..n {
        f.push(vec![Event::Zoom(k)]);
    }
    f
}

/// Press and release `k`.
pub fn key_press(k: Key, m: Modifiers) -> Frames {
    with_mods(
        m,
        vec![vec![key_event(k, true, m)], vec![key_event(k, false, m)]],
    )
}

/// Type `text`: per character a key press with its text, then the release.
/// `\n` presses Enter; characters without a key send only their text.
pub fn text(text: &str) -> Frames {
    let mut f = Vec::new();
    for c in text.chars() {
        if c == '\n' {
            f.extend(key_press(Key::Enter, Modifiers::NONE));
            continue;
        }
        let shift = c.is_ascii_uppercase();
        let m = if shift {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        let k = Key::from_name(&c.to_uppercase().collect::<String>());
        let mut down = Vec::new();
        if let Some(k) = k {
            down.push(key_event(k, true, m));
        }
        down.push(Event::Text(c.to_string()));
        f.push(down);
        if let Some(k) = k {
            f.push(vec![key_event(k, false, m)]);
        }
    }
    f
}

/// Is `e` user input? The OS's is dropped while a script runs.
pub fn is_user_input(e: &Event) -> bool {
    matches!(
        e,
        Event::PointerMoved(_)
            | Event::MouseMoved(_)
            | Event::PointerButton { .. }
            | Event::PointerGone
            | Event::MouseWheel { .. }
            | Event::Zoom(_)
            | Event::Rotate(_)
            | Event::Touch { .. }
            | Event::Key { .. }
            | Event::Text(_)
            | Event::Ime(_)
            | Event::ModifiersChanged(_)
            | Event::Copy
            | Event::Cut
            | Event::Paste(_)
            | Event::PasteImage(_)
            | Event::MiddleClickPaste { .. }
            | Event::WindowFocused(_)
    )
}
