//! App settings (ADR 0010): the dock layout, recent projects and the
//! `OrbitStyle`, stored under the `app` key of `~/.ferro/settings.json`
//! (beside the chat settings under `ai`).
//!
//! These are per-computer preferences, never part of a document. Writing
//! one key keeps the others: [`write_key`] merges into the existing file.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// How many recent projects the Start screen lists (ADR 0010 §2).
pub const MAX_RECENT: usize = 12;

/// How mouse buttons orbit / pan the camera (glossary: `OrbitStyle`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OrbitStyle {
    /// Shift + middle drag orbits, middle drag pans, wheel zooms to cursor.
    Revit,
    /// Middle drag orbits, Shift + middle drag pans (the app's original
    /// behaviour, so the default).
    #[default]
    SketchUp,
}

impl OrbitStyle {
    /// Both styles, in menu order.
    pub const ALL: [OrbitStyle; 2] = [OrbitStyle::SketchUp, OrbitStyle::Revit];

    /// UI label.
    pub fn label(self) -> &'static str {
        match self {
            OrbitStyle::Revit => "Revit",
            OrbitStyle::SketchUp => "SketchUp",
        }
    }
}

/// A project opened or saved recently (Start screen list).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecentProject {
    /// The `.fro` file.
    pub path: PathBuf,
    /// When it was last opened or saved, ms since the Unix epoch.
    pub opened_ms: u64,
}

/// The app's own settings (`app` key of `settings.json`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AppSettings {
    /// Saved dock tree (serde of `egui_dock::DockState<DockPanel>`);
    /// `None` = the default layout.
    #[serde(default)]
    pub dock_layout: Option<Value>,
    /// Default-layout version `dock_layout` was saved from (`dock::LAYOUT_VERSION`).
    #[serde(default)]
    pub dock_layout_version: u32,
    /// Most recent first, at most [`MAX_RECENT`].
    #[serde(default)]
    pub recent_projects: Vec<RecentProject>,
    /// Camera mouse mapping.
    #[serde(default)]
    pub orbit_style: OrbitStyle,
    /// The View Cube's Home view (*Set current view as Home*); `None` =
    /// the default 3D view, zoomed to the model's extents.
    #[serde(default)]
    pub home_view: Option<HomeView>,
    /// The last drawing method used per tool (tool label → method key,
    /// ADR 0012 §2): a tool opens on it.
    #[serde(default)]
    pub tool_methods: std::collections::BTreeMap<String, String>,
    /// View Cube preferences (ADR 0028 §2).
    #[serde(default)]
    pub view_cube: ViewCubeSettings,
    /// The user name a local copy edits as (ADR 0020 §3.2); `None` =
    /// `FERRO_USER`, else the OS user.
    #[serde(default)]
    pub worksharing_user: Option<String>,
}

/// The View Cube's preferences (ADR 0028 §2): compass and redefined fronts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ViewCubeSettings {
    /// Draw the compass ring under the cube (*Show Compass*).
    #[serde(default = "yes")]
    pub show_compass: bool,
    /// *Set View as Front*: view key (`#<view id>`, `default` for the
    /// unsaved 3D view) → radians the cube's FRONT is turned about Z.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub fronts: std::collections::BTreeMap<String, f64>,
    /// The cube's size on screen.
    #[serde(default)]
    pub size: ViewCubeSize,
    /// Opacity of the cube while the pointer is away, 0 to 1.
    #[serde(default = "idle_opacity")]
    pub idle_opacity: f32,
    /// The viewport corner the cube sits in.
    #[serde(default)]
    pub position: ViewCubePosition,
    /// Dragging the cube never turns the scene upside down.
    #[serde(default = "yes")]
    pub keep_upright: bool,
    /// On releasing a cube drag, turn to the closest face, edge or corner view.
    #[serde(default)]
    pub snap_to_closest: bool,
    /// Zoom to the model after a cube click or *Go Home*.
    #[serde(default)]
    pub fit_on_change: bool,
}

/// The View Cube's size on screen (Revit's names).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewCubeSize {
    Tiny,
    Small,
    #[default]
    Normal,
    Large,
}

impl ViewCubeSize {
    /// Every size, smallest first.
    pub const ALL: [ViewCubeSize; 4] = [
        ViewCubeSize::Tiny,
        ViewCubeSize::Small,
        ViewCubeSize::Normal,
        ViewCubeSize::Large,
    ];

    /// Scale of the cube's drawing against Normal.
    pub fn scale(self) -> f32 {
        match self {
            ViewCubeSize::Tiny => 0.6,
            ViewCubeSize::Small => 0.8,
            ViewCubeSize::Normal => 1.0,
            ViewCubeSize::Large => 1.3,
        }
    }

    /// UI label.
    pub fn label(self) -> &'static str {
        match self {
            ViewCubeSize::Tiny => "Tiny",
            ViewCubeSize::Small => "Small",
            ViewCubeSize::Normal => "Normal",
            ViewCubeSize::Large => "Large",
        }
    }
}

/// The viewport corner the View Cube sits in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewCubePosition {
    #[default]
    TopRight,
    TopLeft,
    BottomRight,
    BottomLeft,
}

impl ViewCubePosition {
    /// Every corner, in Revit's order.
    pub const ALL: [ViewCubePosition; 4] = [
        ViewCubePosition::TopRight,
        ViewCubePosition::TopLeft,
        ViewCubePosition::BottomRight,
        ViewCubePosition::BottomLeft,
    ];

    /// UI label.
    pub fn label(self) -> &'static str {
        match self {
            ViewCubePosition::TopRight => "Top right",
            ViewCubePosition::TopLeft => "Top left",
            ViewCubePosition::BottomRight => "Bottom right",
            ViewCubePosition::BottomLeft => "Bottom left",
        }
    }
}

fn idle_opacity() -> f32 {
    0.72
}

fn yes() -> bool {
    true
}

impl Default for ViewCubeSettings {
    fn default() -> Self {
        ViewCubeSettings {
            show_compass: true,
            fronts: Default::default(),
            size: ViewCubeSize::Normal,
            idle_opacity: idle_opacity(),
            position: ViewCubePosition::TopRight,
            keep_upright: true,
            snap_to_closest: false,
            fit_on_change: false,
        }
    }
}

/// A saved camera pose: the View Cube's Home view.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HomeView {
    /// Radians from +X, counter-clockwise seen from above.
    pub yaw: f64,
    /// Radians above the horizon.
    pub pitch: f64,
    /// Orbit centre, model coordinates in mm.
    pub target: [f64; 3],
    /// Eye distance from the target, mm.
    pub distance: f64,
}

/// `~/.ferro/settings.json` (or `$FERRO_HOME/settings.json`).
pub fn settings_path() -> Option<PathBuf> {
    ferro_tools::link::ferro_dir().map(|d| d.join("settings.json"))
}

/// The whole settings file as JSON (an empty object when missing or
/// unreadable).
fn read_file(p: &Path) -> serde_json::Map<String, Value> {
    std::fs::read_to_string(p)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| match v {
            Value::Object(m) => Some(m),
            _ => None,
        })
        .unwrap_or_default()
}

/// Replace one top-level key of `settings.json`, keeping the others.
///
/// Fails (with a message for the user) when there is no home folder or
/// the file cannot be written.
pub fn write_key(key: &str, value: Value) -> Result<PathBuf, String> {
    let p = settings_path().ok_or("no home folder")?;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let mut all = read_file(&p);
    all.insert(key.to_string(), value);
    let text = serde_json::to_string_pretty(&Value::Object(all)).map_err(|e| e.to_string())?;
    std::fs::write(&p, text).map_err(|e| e.to_string())?;
    Ok(p)
}

/// One top-level key of `settings.json`, if present.
pub fn read_key(key: &str) -> Option<Value> {
    let p = settings_path()?;
    read_file(&p).remove(key)
}

impl AppSettings {
    /// The saved settings, or the defaults.
    pub fn load() -> AppSettings {
        read_key("app")
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    }

    /// Write these settings (other keys of the file stay).
    pub fn save(&self) -> Result<(), String> {
        let v = serde_json::to_value(self).map_err(|e| e.to_string())?;
        write_key("app", v).map(|_| ())
    }

    /// Put `path` first in the recent projects (once), keeping at most
    /// [`MAX_RECENT`]. `now_ms` is ms since the Unix epoch.
    pub fn note_recent(&mut self, path: &Path, now_ms: u64) {
        self.recent_projects.retain(|r| r.path != path);
        self.recent_projects.insert(
            0,
            RecentProject {
                path: path.to_path_buf(),
                opened_ms: now_ms,
            },
        );
        self.recent_projects.truncate(MAX_RECENT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_projects_are_unique_newest_first_and_capped() {
        let mut s = AppSettings::default();
        for i in 0..20 {
            s.note_recent(Path::new(&format!("/p/{i}.fro")), i);
        }
        s.note_recent(Path::new("/p/5.fro"), 99);
        assert_eq!(s.recent_projects.len(), MAX_RECENT);
        assert_eq!(s.recent_projects[0].path, Path::new("/p/5.fro"));
        assert_eq!(
            s.recent_projects
                .iter()
                .filter(|r| r.path == Path::new("/p/5.fro"))
                .count(),
            1
        );
    }

    #[test]
    fn view_cube_settings_default_to_todays_cube_and_load_from_old_files() {
        let old: Result<ViewCubeSettings, _> =
            serde_json::from_value(serde_json::json!({ "show_compass": false }));
        let Ok(old) = old else {
            panic!("an old view_cube block must load");
        };
        let d = ViewCubeSettings::default();
        assert!(!old.show_compass);
        assert_eq!(old.size, ViewCubeSize::Normal);
        assert_eq!(old.position, ViewCubePosition::TopRight);
        assert!((old.idle_opacity - 0.72).abs() < 1e-6);
        assert!(old.keep_upright && !old.snap_to_closest && !old.fit_on_change);
        assert_eq!(
            ViewCubeSettings {
                show_compass: true,
                ..old
            },
            d
        );
        assert!((ViewCubeSize::Normal.scale() - 1.0).abs() < 1e-6);
        assert_eq!(
            serde_json::to_value(ViewCubePosition::BottomLeft).ok(),
            Some(Value::from("bottom_left"))
        );
        assert_eq!(
            serde_json::to_value(ViewCubeSize::Tiny).ok(),
            Some(Value::from("tiny"))
        );
    }

    #[test]
    fn view_cube_settings_round_trip_keeps_changed_values() {
        let s = ViewCubeSettings {
            size: ViewCubeSize::Large,
            idle_opacity: 0.25,
            position: ViewCubePosition::BottomLeft,
            keep_upright: false,
            snap_to_closest: true,
            fit_on_change: true,
            ..ViewCubeSettings::default()
        };
        let back = serde_json::to_value(&s)
            .ok()
            .and_then(|v| serde_json::from_value::<ViewCubeSettings>(v).ok());
        assert_eq!(back, Some(s));
    }

    #[test]
    fn orbit_style_keys_are_stable() {
        assert_eq!(
            serde_json::to_value(OrbitStyle::SketchUp).ok(),
            Some(Value::from("sketchup"))
        );
        assert_eq!(
            serde_json::to_value(OrbitStyle::Revit).ok(),
            Some(Value::from("revit"))
        );
        // Missing fields fall back to defaults.
        let s: AppSettings = serde_json::from_str("{}").unwrap_or_else(|_| AppSettings {
            orbit_style: OrbitStyle::Revit,
            ..Default::default()
        });
        assert_eq!(s.orbit_style, OrbitStyle::SketchUp);
    }
}
