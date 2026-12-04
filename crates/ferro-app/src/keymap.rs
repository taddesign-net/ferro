//! Keyboard shortcuts as data (ADR 0004 §7, M5-11).
//!
//! Three schemes: **SketchUp** (one key per modelling tool), **Revit**
//! (two-letter codes typed in sequence, Autodesk's defaults) and **Ferro**
//! (both). Letters typed in the app open type-to-search
//! (`ui::command_search`), which lists a key's target first: Enter
//! runs it, and a Revit code typed within [`SEQUENCE_WINDOW_S`] runs at
//! once when no other command's name starts with its letters. Space,
//! Delete and Shift+letter bindings act at once. [`KeyResolver::letter`]
//! keeps the sequence rule for tests and future single-key schemes.
//!
//! Users can override any binding in `~/.ferro/keymap.json`
//! (`{"scheme": "ferro", "bindings": {"WA": "wall", "K": "tape"}}`).

use crate::tools::ToolKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Seconds within which a second letter makes a two-letter code.
pub const SEQUENCE_WINDOW_S: f64 = 0.8;

/// What a shortcut does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    Select,
    Line,
    Rectangle,
    Circle,
    Arc,
    Polygon,
    Freehand,
    PushPull,
    Offset,
    Move,
    Rotate,
    Scale,
    /// Mirror and Align (ADR 0017): Revit's `MM` and `AL`.
    Mirror,
    Align,
    Eraser,
    Paint,
    Tape,
    Protractor,
    Axes,
    Section,
    Wall,
    Floor,
    Door,
    Window,
    /// Hide the selection (view state).
    Hide,
    /// Show everything hidden.
    UnhideAll,
    /// Temporary hide / isolate of the View tab (ADR 0021 §4, app state):
    /// Revit `HH`, `HI`, `HC`, `IC`, `HR`.
    TemporaryHide,
    TemporaryIsolate,
    TemporaryHideCategory,
    TemporaryIsolateCategory,
    ResetTemporaryHide,
    /// Reveal hidden elements (ADR 0021 §5; Revit `RH`).
    RevealHidden,
    /// Hide the selection's categories in the view (view state; Revit `VH`).
    HideCategory,
    /// The Visibility/Graphics window (ADR 0021 §3; Revit `VG`).
    VisibilityGraphics,
    ZoomExtents,
    Delete,
    /// Pin the selection (ADR 0008; Revit `PN`).
    Pin,
    /// Unpin the selection (Revit `UP`).
    Unpin,
    /// Solid tools (ADR 0007, M5-5.3).
    Subtract,
    Unite,
    Intersect,
    OuterShell,
    IntersectFaces,
    ChamferEdges,
    FilletEdges,
    ThickenFaces,
    FollowMe,
    Trim,
    Split,
    CutGeometry,
    /// Join tools (M5-5.2): Revit's `JG` / `UJ`, and `SJ` (free) for
    /// Switch Join Order.
    JoinGeometry,
    UnjoinGeometry,
    SwitchJoinOrder,
    /// Element tools with drawing methods (ADR 0012 §11).
    Level,
    Column,
    Foundation,
    Beam,
    Grid,
    ReferencePlane,
    /// Set Work Plane (Revit `WP`).
    WorkPlane,
    Roof,
    Ceiling,
    Stair,
    Railing,
    Room,
    TextNote,
    Dimension,
    /// Tag by Category (Revit `TG`).
    AnnotationTag,
    /// Finish what is in progress: a sketch, chain, waiting ghost, command
    /// or edit mode (Enter too; Esc always cancels). Ferro's `FE`.
    Finish,
    /// Model Line and the curve edit tools (ADR 0014 §8).
    ModelCurve,
    CurveTrim,
    CurveSplit,
    CurveExtend,
    CurveMerge,
    CurveFillet,
    CurveChamfer,
    CurveBlend,
    CurveOffset,
    CurveRebuild,
    CurveDivide,
    /// MEP routing tools (ADR 0019 §13): Revit `PI`, `DT`, `CT`, `CN`, `FP`, `FD`.
    Pipe,
    Duct,
    CableTray,
    Conduit,
    FlexPipe,
    FlexDuct,
    FamilyPlace,
    /// *Go Home*: the View Cube's Home view (ADR 0028 §2).
    GoHome,
    /// *Save View*: a 3D view from the screen.
    SaveView,
    /// *Lock to Selection*: orbit and cube clicks centre on the selection.
    LockToSelection,
    /// *Perspective* projection in the active view.
    Perspective,
    /// *Orthographic* (parallel) projection in the active view.
    Orthographic,
    /// *Set Current View as Home*.
    SetHomeView,
    /// *Set View as Front*: the cube's FRONT faces the view direction.
    SetFrontView,
    /// *Reset Front*: the cube's FRONT faces −Y again.
    ResetFront,
    /// *Show Compass* under the View Cube.
    ShowCompass,
    /// *Orient to a Plane…*: the next click picks a face, reference plane or level.
    OrientToPlane,
    /// The View Cube's *Options…* window.
    ViewCubeOptions,
    /// Roll the view 90° clockwise about the view direction (cube roll arrow).
    RollClockwise,
    /// Roll the view 90° counterclockwise (cube roll arrow).
    RollCounterclockwise,
    /// A plugin command (ADR 0009), by its slot in the app's list of loaded
    /// plugin commands. Bound only by [`Keymap::bind_plugin`], never read
    /// from or written to `keymap.json` (slots change on every reload).
    #[serde(skip)]
    Plugin(u16),
    /// A palette entry that creates an element with default parameters, by
    /// its index in `ui::palette_create::ENTRIES`. Never bound to a key.
    #[serde(skip)]
    Create(u16),
}

impl Target {
    #[cfg_attr(not(test), allow(dead_code))]
    pub const ALL: [Target; 100] = [
        Target::Select,
        Target::Line,
        Target::Rectangle,
        Target::Circle,
        Target::Arc,
        Target::Polygon,
        Target::Freehand,
        Target::PushPull,
        Target::Offset,
        Target::Move,
        Target::Rotate,
        Target::Scale,
        Target::Mirror,
        Target::Align,
        Target::Eraser,
        Target::Paint,
        Target::Tape,
        Target::Protractor,
        Target::Axes,
        Target::Section,
        Target::Wall,
        Target::Floor,
        Target::Door,
        Target::Window,
        Target::Hide,
        Target::UnhideAll,
        Target::TemporaryHide,
        Target::TemporaryIsolate,
        Target::TemporaryHideCategory,
        Target::TemporaryIsolateCategory,
        Target::ResetTemporaryHide,
        Target::RevealHidden,
        Target::HideCategory,
        Target::VisibilityGraphics,
        Target::ZoomExtents,
        Target::GoHome,
        Target::SaveView,
        Target::LockToSelection,
        Target::Perspective,
        Target::Orthographic,
        Target::SetHomeView,
        Target::SetFrontView,
        Target::ResetFront,
        Target::ShowCompass,
        Target::OrientToPlane,
        Target::ViewCubeOptions,
        Target::RollClockwise,
        Target::RollCounterclockwise,
        Target::Delete,
        Target::Pin,
        Target::Unpin,
        Target::Subtract,
        Target::Unite,
        Target::Intersect,
        Target::OuterShell,
        Target::IntersectFaces,
        Target::ChamferEdges,
        Target::FilletEdges,
        Target::ThickenFaces,
        Target::FollowMe,
        Target::Trim,
        Target::Split,
        Target::CutGeometry,
        Target::JoinGeometry,
        Target::UnjoinGeometry,
        Target::SwitchJoinOrder,
        Target::Level,
        Target::Column,
        Target::Foundation,
        Target::Beam,
        Target::Grid,
        Target::ReferencePlane,
        Target::WorkPlane,
        Target::Roof,
        Target::Ceiling,
        Target::Stair,
        Target::Railing,
        Target::Room,
        Target::TextNote,
        Target::Dimension,
        Target::AnnotationTag,
        Target::Finish,
        Target::ModelCurve,
        Target::CurveTrim,
        Target::CurveSplit,
        Target::CurveExtend,
        Target::CurveMerge,
        Target::CurveFillet,
        Target::CurveChamfer,
        Target::CurveBlend,
        Target::CurveOffset,
        Target::CurveRebuild,
        Target::CurveDivide,
        Target::Pipe,
        Target::Duct,
        Target::CableTray,
        Target::Conduit,
        Target::FlexPipe,
        Target::FlexDuct,
        Target::FamilyPlace,
    ];

    /// The tool this target activates, if it is a tool.
    pub fn tool(self) -> Option<ToolKind> {
        Some(match self {
            Target::Select => ToolKind::Select,
            Target::Line => ToolKind::Line,
            Target::Rectangle => ToolKind::Rectangle,
            Target::Circle => ToolKind::Circle,
            Target::Arc => ToolKind::Arc,
            Target::Polygon => ToolKind::Polygon,
            Target::Freehand => ToolKind::Freehand,
            Target::PushPull => ToolKind::PushPull,
            Target::Offset => ToolKind::Offset,
            Target::Move => ToolKind::Move,
            Target::Rotate => ToolKind::Rotate,
            Target::Scale => ToolKind::Scale,
            Target::Mirror => ToolKind::Mirror,
            Target::Align => ToolKind::Align,
            Target::Eraser => ToolKind::Eraser,
            Target::Paint => ToolKind::Paint,
            Target::Tape => ToolKind::Tape,
            Target::Protractor => ToolKind::Protractor,
            Target::Axes => ToolKind::Axes,
            Target::Section => ToolKind::Section,
            Target::Wall => ToolKind::Wall,
            Target::Floor => ToolKind::Floor,
            Target::Door => ToolKind::Door,
            Target::Window => ToolKind::Window,
            Target::Subtract => ToolKind::Subtract,
            Target::Unite => ToolKind::Unite,
            Target::Intersect => ToolKind::Intersect,
            Target::OuterShell => ToolKind::OuterShell,
            Target::IntersectFaces => ToolKind::IntersectFaces,
            Target::ChamferEdges => ToolKind::ChamferEdges,
            Target::FilletEdges => ToolKind::FilletEdges,
            Target::ThickenFaces => ToolKind::ThickenFaces,
            Target::FollowMe => ToolKind::FollowMe,
            Target::Trim => ToolKind::Trim,
            Target::Split => ToolKind::Split,
            Target::CutGeometry => ToolKind::CutGeometry,
            Target::JoinGeometry => ToolKind::JoinGeometry,
            Target::UnjoinGeometry => ToolKind::UnjoinGeometry,
            Target::SwitchJoinOrder => ToolKind::SwitchJoinOrder,
            Target::Level => ToolKind::Level,
            Target::Column => ToolKind::Column,
            Target::Foundation => ToolKind::Foundation,
            Target::Beam => ToolKind::Beam,
            Target::Grid => ToolKind::Grid,
            Target::ReferencePlane => ToolKind::ReferencePlane,
            Target::WorkPlane => ToolKind::WorkPlane,
            Target::Roof => ToolKind::Roof,
            Target::Ceiling => ToolKind::Ceiling,
            Target::Stair => ToolKind::Stair,
            Target::Railing => ToolKind::Railing,
            Target::Room => ToolKind::Room,
            Target::TextNote => ToolKind::TextNote,
            Target::Dimension => ToolKind::Dimension,
            Target::AnnotationTag => ToolKind::AnnotationTag,
            Target::ModelCurve => ToolKind::ModelCurve,
            Target::CurveTrim => ToolKind::CurveTrim,
            Target::CurveSplit => ToolKind::CurveSplit,
            Target::CurveExtend => ToolKind::CurveExtend,
            Target::CurveMerge => ToolKind::CurveMerge,
            Target::CurveFillet => ToolKind::CurveFillet,
            Target::CurveChamfer => ToolKind::CurveChamfer,
            Target::CurveBlend => ToolKind::CurveBlend,
            Target::CurveOffset => ToolKind::CurveOffset,
            Target::CurveRebuild => ToolKind::CurveRebuild,
            Target::CurveDivide => ToolKind::CurveDivide,
            Target::Pipe => ToolKind::Pipe,
            Target::Duct => ToolKind::Duct,
            Target::CableTray => ToolKind::CableTray,
            Target::Conduit => ToolKind::Conduit,
            Target::FlexPipe => ToolKind::FlexPipe,
            Target::FlexDuct => ToolKind::FlexDuct,
            Target::FamilyPlace => ToolKind::FamilyPlace,
            Target::Hide
            | Target::UnhideAll
            | Target::TemporaryHide
            | Target::TemporaryIsolate
            | Target::TemporaryHideCategory
            | Target::TemporaryIsolateCategory
            | Target::ResetTemporaryHide
            | Target::RevealHidden
            | Target::HideCategory
            | Target::VisibilityGraphics
            | Target::ZoomExtents
            | Target::GoHome
            | Target::SaveView
            | Target::LockToSelection
            | Target::Perspective
            | Target::Orthographic
            | Target::SetHomeView
            | Target::SetFrontView
            | Target::ResetFront
            | Target::ShowCompass
            | Target::OrientToPlane
            | Target::ViewCubeOptions
            | Target::RollClockwise
            | Target::RollCounterclockwise
            | Target::Delete
            | Target::Pin
            | Target::Unpin
            | Target::Finish
            | Target::Plugin(_)
            | Target::Create(_) => return None,
        })
    }

    /// The target that activates a tool.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn from_tool(k: ToolKind) -> Target {
        Target::ALL
            .into_iter()
            .find(|t| t.tool() == Some(k))
            .unwrap_or(Target::Select)
    }

    /// Label for menus and the command palette.
    pub fn label(self) -> &'static str {
        match self.tool() {
            Some(t) => t.label(),
            None => match self {
                Target::Hide => "Hide in view",
                Target::UnhideAll => "Unhide all",
                Target::TemporaryHide => "Temporary hide element",
                Target::TemporaryIsolate => "Temporary isolate element",
                Target::TemporaryHideCategory => "Temporary hide category",
                Target::TemporaryIsolateCategory => "Temporary isolate category",
                Target::ResetTemporaryHide => "Reset temporary hide / isolate",
                Target::RevealHidden => "Reveal hidden elements",
                Target::HideCategory => "Hide category in view",
                Target::VisibilityGraphics => "Visibility/Graphics",
                Target::ZoomExtents => "Zoom extents",
                Target::GoHome => "Go Home",
                Target::SaveView => "Save View",
                Target::LockToSelection => "Lock to Selection",
                Target::Perspective => "Perspective",
                Target::Orthographic => "Orthographic",
                Target::SetHomeView => "Set Current View as Home",
                Target::SetFrontView => "Set View as Front",
                Target::ResetFront => "Reset Front",
                Target::ShowCompass => "Show Compass",
                Target::OrientToPlane => "Orient to a Plane",
                Target::ViewCubeOptions => "View Cube Options",
                Target::RollClockwise => "Roll view clockwise",
                Target::RollCounterclockwise => "Roll view counterclockwise",
                Target::Pin => "Pin",
                Target::Unpin => "Unpin",
                Target::Finish => "Finish",
                Target::Plugin(_) => "Plugin",
                Target::Create(i) => crate::ui::palette_create::label(i),
                _ => "Delete",
            },
        }
    }
}

/// Built-in shortcut sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyScheme {
    #[serde(rename = "sketchup")]
    SketchUp,
    Revit,
    #[default]
    Ferro,
}

impl KeyScheme {
    pub const ALL: [KeyScheme; 3] = [KeyScheme::Ferro, KeyScheme::SketchUp, KeyScheme::Revit];
}

/// Ferro's own codes for the View Cube commands (Revit has none).
const VIEW_CUBE: &[(&str, Target)] = &[
    ("GH", Target::GoHome),
    ("SV", Target::SaveView),
    ("LS", Target::LockToSelection),
    ("PE", Target::Perspective),
    ("OR", Target::Orthographic),
    ("SH", Target::SetHomeView),
    ("SF", Target::SetFrontView),
    ("RT", Target::ResetFront),
    ("CP", Target::ShowCompass),
    ("OP", Target::OrientToPlane),
    ("CW", Target::RollClockwise),
    ("CC", Target::RollCounterclockwise),
    ("VO", Target::ViewCubeOptions),
];

/// SketchUp defaults, plus Ferro's own keys for tools SketchUp has no key for.
const SKETCHUP: &[(&str, Target)] = &[
    ("SPACE", Target::Select),
    ("L", Target::Line),
    ("R", Target::Rectangle),
    ("C", Target::Circle),
    ("A", Target::Arc),
    ("P", Target::PushPull),
    ("F", Target::Offset),
    ("M", Target::Move),
    ("Q", Target::Rotate),
    ("S", Target::Scale),
    ("E", Target::Eraser),
    ("B", Target::Paint),
    ("T", Target::Tape),
    ("Z", Target::ZoomExtents),
    // Ferro additions (no SketchUp default).
    ("G", Target::Polygon),
    ("J", Target::Section),
    ("H", Target::Hide),
    ("SHIFT+H", Target::UnhideAll),
    ("SHIFT+F", Target::Freehand),
    ("SHIFT+T", Target::Protractor),
    ("SHIFT+A", Target::Axes),
    ("DELETE", Target::Delete),
];

/// Autodesk's default Revit codes for the targets Ferro has.
const REVIT: &[(&str, Target)] = &[
    ("WA", Target::Wall),
    ("DR", Target::Door),
    ("WN", Target::Window),
    ("SB", Target::Floor),
    ("LI", Target::Line),
    ("MV", Target::Move),
    ("RO", Target::Rotate),
    ("OF", Target::Offset),
    ("RE", Target::Scale),
    ("MM", Target::Mirror),
    ("AL", Target::Align),
    ("PT", Target::Paint),
    ("DE", Target::Delete),
    ("HH", Target::TemporaryHide),
    ("HI", Target::TemporaryIsolate),
    ("HC", Target::TemporaryHideCategory),
    ("IC", Target::TemporaryIsolateCategory),
    ("HR", Target::ResetTemporaryHide),
    ("RH", Target::RevealHidden),
    ("EH", Target::Hide),
    ("VH", Target::HideCategory),
    ("VG", Target::VisibilityGraphics),
    ("ZE", Target::ZoomExtents),
    ("ZF", Target::ZoomExtents),
    ("ZX", Target::ZoomExtents),
    ("PN", Target::Pin),
    ("UP", Target::Unpin),
    // Revit's Cut Geometry code; Revit has no codes for the booleans, so
    // Ferro adds free two-letter codes: SU(btract), UN(ite), IN(tersect).
    ("CG", Target::CutGeometry),
    ("SU", Target::Subtract),
    ("UN", Target::Unite),
    ("IN", Target::Intersect),
    // Outer Shell has no SketchUp or Revit code; OS is free.
    ("OS", Target::OuterShell),
    ("IF", Target::IntersectFaces),
    ("EC", Target::ChamferEdges),
    ("EF", Target::FilletEdges),
    ("TF", Target::ThickenFaces),
    ("FM", Target::FollowMe),
    // SketchUp's Trim and Split have no codes; TM and SP are free.
    ("TM", Target::Trim),
    ("SP", Target::Split),
    // Revit's Join / Unjoin Geometry codes; Switch Join Order has no Revit
    // code, SJ is free.
    ("JG", Target::JoinGeometry),
    ("UJ", Target::UnjoinGeometry),
    ("SJ", Target::SwitchJoinOrder),
    // Revit's codes for grids, reference planes, rooms and text; Revit's LL
    // would break L L (Line twice) and DI is Ferro's Tape, so the level
    // takes LV and the dimension DM; the others have no Revit code.
    ("LV", Target::Level),
    ("GR", Target::Grid),
    ("RP", Target::ReferencePlane),
    ("WP", Target::WorkPlane),
    ("RM", Target::Room),
    ("TX", Target::TextNote),
    ("DM", Target::Dimension),
    ("TG", Target::AnnotationTag),
    ("CL", Target::Column),
    ("FT", Target::Foundation),
    ("BM", Target::Beam),
    ("RF", Target::Roof),
    ("CE", Target::Ceiling),
    ("ST", Target::Stair),
    ("RA", Target::Railing),
    // Ferro's Finish (Revit's ribbon has a Finish button but no code).
    ("FE", Target::Finish),
    // Curve tools (ADR 0014 §8): Revit's Trim/Extend (TR) and Split (SL)
    // codes; the others are free two-letter codes.
    ("CV", Target::ModelCurve),
    ("TR", Target::CurveTrim),
    ("SL", Target::CurveSplit),
    ("EX", Target::CurveExtend),
    ("MG", Target::CurveMerge),
    ("FI", Target::CurveFillet),
    ("CH", Target::CurveChamfer),
    ("BL", Target::CurveBlend),
    ("OC", Target::CurveOffset),
    ("RB", Target::CurveRebuild),
    ("DV", Target::CurveDivide),
    // Revit's MEP codes (ADR 0019 §13).
    ("PI", Target::Pipe),
    ("DT", Target::Duct),
    ("CT", Target::CableTray),
    ("CN", Target::Conduit),
    ("FP", Target::FlexPipe),
    ("FD", Target::FlexDuct),
    // Revit Component.
    ("CM", Target::FamilyPlace),
    ("DELETE", Target::Delete),
];

/// User file `~/.ferro/keymap.json`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct KeymapFile {
    #[serde(default)]
    pub scheme: KeyScheme,
    /// Key (`"K"`, `"SHIFT+H"`) or two-letter code (`"WA"`) → target.
    #[serde(default)]
    pub bindings: BTreeMap<String, Target>,
}

/// The active bindings: keys (one letter or a named key) and two-letter codes.
#[derive(Debug, Clone, PartialEq)]
pub struct Keymap {
    pub scheme: KeyScheme,
    bindings: BTreeMap<String, Target>,
}

impl Keymap {
    /// The bindings of a preset.
    pub fn scheme(scheme: KeyScheme) -> Keymap {
        let mut bindings = BTreeMap::new();
        let sets: &[&[(&str, Target)]] = match scheme {
            KeyScheme::SketchUp => &[SKETCHUP],
            KeyScheme::Revit => &[REVIT],
            KeyScheme::Ferro => &[SKETCHUP, REVIT, VIEW_CUBE],
        };
        for set in sets {
            for (k, t) in set.iter() {
                bindings.insert((*k).to_string(), *t);
            }
        }
        Keymap { scheme, bindings }
    }

    /// A preset with the user's overrides applied. Invalid keys are
    /// returned (and skipped) so the app can say which ones.
    pub fn from_file(f: &KeymapFile) -> (Keymap, Vec<String>) {
        let mut k = Keymap::scheme(f.scheme);
        let mut bad = Vec::new();
        for (key, t) in &f.bindings {
            let key = key.trim().to_ascii_uppercase();
            if valid_key(&key) {
                k.bindings.insert(key, *t);
            } else {
                bad.push(key);
            }
        }
        (k, bad)
    }

    /// Target bound to a key or code.
    pub fn get(&self, key: &str) -> Option<Target> {
        self.bindings.get(key).copied()
    }

    /// Bind a plugin command's two-letter code unless the key is taken
    /// (the built-in, or an earlier plugin, keeps it). Returns whether it
    /// was bound.
    pub fn bind_plugin(&mut self, key: &str, slot: u16) -> bool {
        let key = key.trim().to_ascii_uppercase();
        if !valid_key(&key) || self.bindings.contains_key(&key) {
            return false;
        }
        self.bindings.insert(key, Target::Plugin(slot));
        true
    }

    /// Remove every plugin binding (before plugins are reloaded).
    pub fn clear_plugins(&mut self) {
        self.bindings.retain(|_, t| !matches!(t, Target::Plugin(_)));
    }

    /// Keys and codes for a target, single keys first (for labels).
    pub fn keys_for(&self, t: Target) -> Vec<&str> {
        let mut v: Vec<&str> = self
            .bindings
            .iter()
            .filter(|(_, x)| **x == t)
            .map(|(k, _)| k.as_str())
            .collect();
        v.sort_by_key(|k| (k.len(), *k));
        v
    }

    /// Shortest label for a target's shortcut, e.g. "L" or "WA".
    pub fn label_for(&self, t: Target) -> String {
        self.keys_for(t)
            .first()
            .map(|k| match *k {
                "SPACE" => "Space".to_string(),
                k => k.to_string(),
            })
            .unwrap_or_default()
    }
}

/// A key name: one letter A–Z, a two-letter code, or a named key.
fn valid_key(k: &str) -> bool {
    let letters = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_uppercase());
    match k {
        "SPACE" | "DELETE" => true,
        _ if k.len() <= 2 && letters(k) => true,
        _ => k
            .strip_prefix("SHIFT+")
            .is_some_and(|r| r.len() == 1 && letters(r)),
    }
}

/// Turns key presses into targets, handling two-letter codes.
#[derive(Debug, Default)]
pub struct KeyResolver {
    last: Option<(char, f64)>,
}

impl KeyResolver {
    /// A letter (A–Z, any case) pressed at time `t` (seconds). Returns the
    /// target to run now, if any: a two-letter code when the previous letter
    /// was pressed within [`SEQUENCE_WINDOW_S`], else the letter's own binding.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn letter(&mut self, keymap: &Keymap, c: char, t: f64) -> Option<Target> {
        let c = c.to_ascii_uppercase();
        if !c.is_ascii_uppercase() {
            self.last = None;
            return None;
        }
        if let Some((p, t0)) = self.last {
            let dt = t - t0;
            if (0.0..=SEQUENCE_WINDOW_S).contains(&dt) {
                if let Some(target) = keymap.get(&format!("{p}{c}")) {
                    self.last = None;
                    return Some(target);
                }
            }
        }
        self.last = Some((c, t));
        keymap.get(&c.to_string())
    }

    /// A non-letter key (Space, Delete, Shift+letter) breaks a sequence.
    pub fn named(&mut self, keymap: &Keymap, name: &str) -> Option<Target> {
        self.last = None;
        keymap.get(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(k: &Keymap, keys: &[(char, f64)]) -> Vec<Option<Target>> {
        let mut r = KeyResolver::default();
        keys.iter().map(|(c, t)| r.letter(k, *c, *t)).collect()
    }

    #[test]
    fn sketchup_single_keys_act_at_once() {
        let k = Keymap::scheme(KeyScheme::SketchUp);
        assert_eq!(feed(&k, &[('l', 0.0)]), [Some(Target::Line)]);
        // No codes in the SketchUp preset: "W" "A" is nothing, then Arc.
        assert_eq!(
            feed(&k, &[('w', 0.0), ('a', 0.1)]),
            [None, Some(Target::Arc)]
        );
    }

    #[test]
    fn revit_codes_need_both_letters_in_time() {
        let k = Keymap::scheme(KeyScheme::Revit);
        assert_eq!(
            feed(&k, &[('w', 0.0), ('a', 0.3)]),
            [None, Some(Target::Wall)]
        );
        // Too slow: the second letter starts a new sequence.
        assert_eq!(feed(&k, &[('w', 0.0), ('a', 0.9)]), [None, None]);
        // Exactly at the window edge still counts.
        assert_eq!(
            feed(&k, &[('d', 0.0), ('r', SEQUENCE_WINDOW_S)]),
            [None, Some(Target::Door)]
        );
    }

    #[test]
    fn ferro_lets_a_revit_code_override_the_first_letter() {
        let k = Keymap::scheme(KeyScheme::Ferro);
        // S = Scale at once; S B = Floor.
        assert_eq!(
            feed(&k, &[('s', 0.0), ('b', 0.2)]),
            [Some(Target::Scale), Some(Target::Floor)]
        );
        // L then L (not a code): Line twice.
        assert_eq!(
            feed(&k, &[('l', 0.0), ('l', 0.2)]),
            [Some(Target::Line), Some(Target::Line)]
        );
        // After a code, the next letter starts fresh: W A then A = Arc.
        assert_eq!(
            feed(&k, &[('w', 0.0), ('a', 0.1), ('a', 0.2)]),
            [None, Some(Target::Wall), Some(Target::Arc)]
        );
        // Non-letters reset the sequence.
        let mut r = KeyResolver::default();
        assert_eq!(r.letter(&k, 'w', 0.0), None);
        assert_eq!(r.named(&k, "SPACE"), Some(Target::Select));
        assert_eq!(r.letter(&k, 'a', 0.1), Some(Target::Arc));
        assert_eq!(r.letter(&k, '1', 0.2), None);
    }

    #[test]
    fn every_target_has_a_shortcut_in_ferro_and_presets_do_not_clash() {
        let k = Keymap::scheme(KeyScheme::Ferro);
        for tool in ToolKind::ALL {
            assert_eq!(Target::from_tool(tool).tool(), Some(tool));
        }
        for t in Target::ALL {
            assert!(!k.keys_for(t).is_empty(), "{t:?} has no key");
        }
        // Each key / code is bound once per preset table.
        for set in [SKETCHUP, REVIT, VIEW_CUBE] {
            let mut keys: Vec<&str> = set.iter().map(|(k, _)| *k).collect();
            keys.sort();
            let n = keys.len();
            keys.dedup();
            assert_eq!(keys.len(), n, "duplicate key in a preset");
            assert!(set.iter().all(|(k, _)| valid_key(k)));
        }
        for (key, _) in VIEW_CUBE {
            assert!(
                !SKETCHUP.iter().chain(REVIT).any(|(k, _)| k == key),
                "View Cube code {key} shadows a preset key"
            );
        }
        assert_eq!(k.label_for(Target::Select), "Space");
        assert_eq!(k.label_for(Target::Wall), "WA");
        assert_eq!(k.label_for(Target::Line), "L");
        assert_eq!(k.label_for(Target::Pin), "PN");
        assert_eq!(k.label_for(Target::Unpin), "UP");
        assert_eq!(k.label_for(Target::CutGeometry), "CG");
        assert_eq!(k.label_for(Target::Subtract), "SU");
        assert_eq!(k.label_for(Target::Unite), "UN");
        assert_eq!(k.label_for(Target::Intersect), "IN");
        assert_eq!(k.label_for(Target::JoinGeometry), "JG");
        assert_eq!(k.label_for(Target::UnjoinGeometry), "UJ");
        assert_eq!(k.label_for(Target::SwitchJoinOrder), "SJ");
        assert_eq!(k.label_for(Target::Finish), "FE");
    }

    #[test]
    fn fe_finishes_in_the_revit_and_ferro_presets() {
        for scheme in [KeyScheme::Revit, KeyScheme::Ferro] {
            let k = Keymap::scheme(scheme);
            assert_eq!(
                feed(&k, &[('f', 0.0), ('e', 0.3)])[1],
                Some(Target::Finish),
                "{scheme:?}"
            );
        }
        assert_eq!(Target::Finish.tool(), None);
        assert_eq!(Target::Finish.label(), "Finish");
    }

    #[test]
    fn pin_codes_win_over_their_first_letter() {
        let k = Keymap::scheme(KeyScheme::Ferro);
        // P = Push/Pull at once, P N = Pin; U is unbound, U P = Unpin.
        assert_eq!(
            feed(&k, &[('p', 0.0), ('n', 0.3)]),
            [Some(Target::PushPull), Some(Target::Pin)]
        );
        assert_eq!(
            feed(&k, &[('u', 0.0), ('p', 0.3)]),
            [None, Some(Target::Unpin)]
        );
        assert_eq!(Target::Pin.label(), "Pin");
        assert_eq!(Target::Unpin.tool(), None);
    }

    #[test]
    fn plugin_keys_never_take_a_built_in_key() {
        let mut k = Keymap::scheme(KeyScheme::Ferro);
        assert!(!k.bind_plugin("WA", 0), "Wall keeps WA");
        assert_eq!(k.get("WA"), Some(Target::Wall));
        assert!(k.bind_plugin("bx", 0));
        assert!(!k.bind_plugin("BX", 1), "the first plugin keeps it");
        assert!(!k.bind_plugin("B1", 2));
        assert_eq!(k.get("BX"), Some(Target::Plugin(0)));
        // B = Paint at once; B X within the window = the plugin command.
        assert_eq!(
            feed(&k, &[('b', 0.0), ('x', 0.3)]),
            [Some(Target::Paint), Some(Target::Plugin(0))]
        );
        assert_eq!(k.label_for(Target::Plugin(0)), "BX");
        assert_eq!(Target::Plugin(0).tool(), None);
        k.clear_plugins();
        assert_eq!(k.get("BX"), None);
        assert_eq!(k.get("WA"), Some(Target::Wall));
        // Plugin slots are not keymap.json targets.
        let file = r#"{"bindings": {"BX": {"plugin": 0}}}"#;
        assert!(serde_json::from_str::<KeymapFile>(file).is_err());
    }

    #[test]
    fn user_file_overrides_and_reports_bad_keys() {
        let f: KeymapFile = serde_json::from_str(
            r#"{"scheme": "sketchup", "bindings": {"k": "tape", "WA": "wall", "CTRL+X": "move", "ABC": "line"}}"#,
        )
        .unwrap();
        let (k, bad) = Keymap::from_file(&f);
        assert_eq!(k.get("K"), Some(Target::Tape));
        assert_eq!(k.get("WA"), Some(Target::Wall));
        assert_eq!(k.get("L"), Some(Target::Line));
        assert_eq!(bad, ["ABC", "CTRL+X"]);
        // Empty file: the Ferro preset.
        let (k, bad) = Keymap::from_file(&KeymapFile::default());
        assert_eq!((k.scheme, bad.len()), (KeyScheme::Ferro, 0));
    }
}
