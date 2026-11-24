//! Text notes (ADR 0016 §3) and the annotation data shared by text notes,
//! dimensions and annotation tags (§2): [`AnnotationScope`], [`TextFacing`],
//! [`TextFormat`], [`TextSizeBasis`] and [`Leader`].
//!
//! Annotation elements have no solid, no materials and no phases. The
//! document stores no text extent: core has no font metrics, so the app
//! measures the shown text ([`display_text`]) itself.

use super::{Category, Document, Element, ElementBody, ElementId};
use crate::math::{tol, Length, Point3, Transform, Vec3};
use serde::{Deserialize, Serialize};

/// Most characters in a text note's content (after trimming trailing
/// whitespace).
pub const MAX_TEXT_CHARS: usize = 4096;
/// Most leaders on one text note.
pub const MAX_LEADERS: usize = 16;
/// Paper text height limits, mm (inclusive).
pub const PAPER_HEIGHT_MM: (f64, f64) = (0.5, 100.0);
/// Model text height limits, mm (inclusive): 1 mm to 100 m.
pub const MODEL_HEIGHT_MM: (f64, f64) = (1.0, 100_000.0);

/// A refused annotation value: a stable `ferro.annotation.*` (or
/// `ferro.model.*`) code and a message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnnotationError {
    pub code: &'static str,
    pub message: String,
}

impl AnnotationError {
    /// An error with this code and message.
    pub fn new(code: &'static str, message: impl Into<String>) -> Self {
        AnnotationError {
            code,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for AnnotationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

/// Where an annotation element lives (ADR 0016 §2): in one view (Revit
/// `OwnerViewId`; deleted with the view) or in the model (every view).
/// Written `{"view": id}` or `"model"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnnotationScope {
    View(ElementId),
    Model,
}

impl AnnotationScope {
    /// The owner view of a view-scope annotation.
    pub fn view(&self) -> Option<ElementId> {
        match self {
            AnnotationScope::View(v) => Some(*v),
            AnnotationScope::Model => None,
        }
    }
    /// The default size basis: paper for view scope, model for model scope.
    pub fn default_basis(&self) -> TextSizeBasis {
        match self {
            AnnotationScope::View(_) => TextSizeBasis::Paper,
            AnnotationScope::Model => TextSizeBasis::Model,
        }
    }
}

/// How a text faces the viewer: always upright towards the screen, or lying
/// in the plane spanned by `x_dir` (baseline) and `up`.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TextFacing {
    #[default]
    Camera,
    Plane {
        x_dir: Vec3,
        up: Vec3,
    },
}

impl TextFacing {
    /// Fails with `ferro.annotation.invalid_text_frame` when `x_dir` or `up`
    /// is zero or not finite, or the two are parallel.
    pub fn validate(&self) -> Result<(), AnnotationError> {
        if let TextFacing::Plane { x_dir, up } = self {
            let finite = [x_dir.x, x_dir.y, x_dir.z, up.x, up.y, up.z]
                .iter()
                .all(|v| v.is_finite());
            if !finite || x_dir.is_zero() || up.is_zero() || x_dir.is_parallel(*up) {
                return Err(AnnotationError::new(
                    "ferro.annotation.invalid_text_frame",
                    "x_dir and up must be non-zero and not parallel",
                ));
            }
        }
        Ok(())
    }

    /// The facing after a rigid transform: a plane frame turns with it, a
    /// camera facing is unchanged. With a reflection the baseline is
    /// reversed, so the text stays readable (never mirrored glyphs).
    pub fn transformed(&self, t: &Transform) -> TextFacing {
        match self {
            TextFacing::Camera => TextFacing::Camera,
            TextFacing::Plane { x_dir, up } => {
                let x = t.apply_vec(*x_dir);
                TextFacing::Plane {
                    x_dir: if t.has_reflection() { -x } else { x },
                    up: t.apply_vec(*up),
                }
            }
        }
    }
}

/// Horizontal alignment: which side of the text box is at the origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HorizontalAlign {
    #[default]
    Left,
    Center,
    Right,
}

/// Vertical alignment: which edge of the text box is at the origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Which point of the text box is at the origin (Revit Horizontal /
/// Vertical Align). Default: top left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TextAlign {
    #[serde(default)]
    pub horizontal: HorizontalAlign,
    #[serde(default)]
    pub vertical: VerticalAlign,
}

/// The case shown (a display transform; content is never rewritten).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextCase {
    #[default]
    AsTyped,
    Upper,
    Lower,
    Title,
}

/// Bold, italic, underline and case of a whole text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TextFormat {
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub case: TextCase,
}

/// Per-element overrides of a type's [`TextFormat`]; unset fields come from
/// the type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct TextFormatOverride {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<TextCase>,
}

impl TextFormatOverride {
    /// The format shown: each set override, else the type's value.
    pub fn resolve(&self, base: &TextFormat) -> TextFormat {
        TextFormat {
            bold: self.bold.unwrap_or(base.bold),
            italic: self.italic.unwrap_or(base.italic),
            underline: self.underline.unwrap_or(base.underline),
            case: self.case.unwrap_or(base.case),
        }
    }
    /// `true` when nothing is overridden.
    pub fn is_empty(&self) -> bool {
        *self == TextFormatOverride::default()
    }
}

/// What a text height means: printed mm (constant screen size until views
/// have a scale) or real mm in the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextSizeBasis {
    #[default]
    Paper,
    Model,
}

/// The side of the text a leader leaves from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaderSide {
    Left,
    Right,
    #[default]
    Auto,
}

/// A line from a text to what it points at (Revit `Leader`): a free end
/// and an optional elbow, model coordinates (mm).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Leader {
    pub end: Point3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub elbow: Option<Point3>,
    #[serde(default)]
    pub side: LeaderSide,
}

/// The mark at a leader end or a dimension line end.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Arrowhead {
    #[default]
    Arrow,
    Dot,
    Tick,
    /// No mark (written `none`).
    #[serde(rename = "none")]
    Omitted,
}

/// Whether the text box hides what is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextBackground {
    Opaque,
    #[default]
    Transparent,
}

/// Font name the app always has (bundled); unknown names fall back to it.
pub const DEFAULT_FONT: &str = "Noto Sans";

/// A text note type (system type, Revit `TextNoteType`; category
/// `TextNotes`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextNoteType {
    pub font: String,
    pub height: Length,
    pub size_basis: TextSizeBasis,
    #[serde(default)]
    pub format: TextFormat,
    #[serde(default)]
    pub leader_arrowhead: Arrowhead,
    #[serde(default)]
    pub background: TextBackground,
}

impl TextNoteType {
    /// A type with the bundled font, this height and basis, no format.
    pub fn new(height_mm: f64, size_basis: TextSizeBasis) -> Self {
        TextNoteType {
            font: DEFAULT_FONT.into(),
            height: Length::from_mm(height_mm),
            size_basis,
            format: TextFormat::default(),
            leader_arrowhead: Arrowhead::Arrow,
            background: TextBackground::Transparent,
        }
    }
}

/// Paper types every document gets on first use (ISO 3098 heights): name
/// and height in mm. The first is the default for view text.
pub const DEFAULT_PAPER_TYPES: [(&str, f64); 3] = [("2.5 mm", 2.5), ("3.5 mm", 3.5), ("5 mm", 5.0)];
/// The model-basis type used by default for model text: name and height in
/// mm.
pub const DEFAULT_MODEL_TYPE: (&str, f64) = ("Model 250 mm", 250.0);

/// A text note (Revit `TextNote`, category `TextNotes`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextNote {
    /// Text as typed (UTF-8, `\n` for line breaks), trailing whitespace
    /// trimmed.
    pub content: String,
    pub scope: AnnotationScope,
    /// Anchor point, mm; the text box is placed around it by `align`.
    pub origin: Point3,
    #[serde(default)]
    pub facing: TextFacing,
    #[serde(default)]
    pub align: TextAlign,
    /// Wrap width, mm (paper or model as the height); `None` = no wrap.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<Length>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leaders: Vec<Leader>,
    #[serde(default, skip_serializing_if = "TextFormatOverride::is_empty")]
    pub format: TextFormatOverride,
    /// Height override, mm; `None` = the type's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Length>,
}

/// The string shown for `content` in `case`: Unicode case mapping for upper
/// and lower (Vietnamese diacritics included); `title` upper-cases the first
/// letter of each whitespace-separated word and keeps the rest as typed.
pub fn display_text(content: &str, case: TextCase) -> String {
    match case {
        TextCase::AsTyped => content.to_string(),
        TextCase::Upper => content.to_uppercase(),
        TextCase::Lower => content.to_lowercase(),
        TextCase::Title => {
            let mut out = String::with_capacity(content.len());
            let mut start = true;
            for c in content.chars() {
                if c.is_whitespace() {
                    start = true;
                    out.push(c);
                } else if start {
                    out.extend(c.to_uppercase());
                    start = false;
                } else {
                    out.push(c);
                }
            }
            out
        }
    }
}

/// `content` with trailing whitespace trimmed. Fails with
/// `ferro.annotation.empty_text` (nothing left) or
/// `ferro.annotation.text_too_long` (more than [`MAX_TEXT_CHARS`]).
pub fn clean_content(content: &str) -> Result<String, AnnotationError> {
    let t = content.trim_end();
    if t.trim().is_empty() {
        return Err(AnnotationError::new(
            "ferro.annotation.empty_text",
            "a text note needs some text",
        ));
    }
    let n = t.chars().count();
    if n > MAX_TEXT_CHARS {
        return Err(AnnotationError::new(
            "ferro.annotation.text_too_long",
            format!("{n} characters; at most {MAX_TEXT_CHARS}"),
        ));
    }
    Ok(t.to_string())
}

/// Fails with `ferro.annotation.invalid_text_height` when `height` is
/// outside the limits of `basis` ([`PAPER_HEIGHT_MM`],
/// [`MODEL_HEIGHT_MM`]) or not finite.
pub fn check_height(height: Length, basis: TextSizeBasis) -> Result<(), AnnotationError> {
    let (lo, hi) = match basis {
        TextSizeBasis::Paper => PAPER_HEIGHT_MM,
        TextSizeBasis::Model => MODEL_HEIGHT_MM,
    };
    let h = height.mm();
    if !h.is_finite() || h < lo - tol::PARAM_TOL || h > hi + tol::PARAM_TOL {
        let what = match basis {
            TextSizeBasis::Paper => "paper",
            TextSizeBasis::Model => "model",
        };
        return Err(AnnotationError::new(
            "ferro.annotation.invalid_text_height",
            format!("{what} text height must be {lo} to {hi} mm, not {h}"),
        ));
    }
    Ok(())
}

/// Fails with `ferro.annotation.invalid_text_width` when a wrap width is
/// not finite or not more than `VERTEX_TOL` (mm).
pub fn check_width(width: Option<Length>) -> Result<(), AnnotationError> {
    if let Some(w) = width {
        if !w.mm().is_finite() || w.mm() <= tol::VERTEX_TOL {
            return Err(AnnotationError::new(
                "ferro.annotation.invalid_text_width",
                "a wrap width must be a positive length",
            ));
        }
    }
    Ok(())
}

/// Fails with `ferro.annotation.too_many_leaders` (more than
/// [`MAX_LEADERS`]) or `ferro.annotation.leader_too_short` (an end or
/// elbow within `VERTEX_TOL` of `origin`).
pub fn check_leaders(origin: Point3, leaders: &[Leader]) -> Result<(), AnnotationError> {
    if leaders.len() > MAX_LEADERS {
        return Err(AnnotationError::new(
            "ferro.annotation.too_many_leaders",
            format!("{} leaders; at most {MAX_LEADERS}", leaders.len()),
        ));
    }
    for l in leaders {
        let first = l.elbow.unwrap_or(l.end);
        let short = first.distance_to(origin) <= tol::VERTEX_TOL
            || l.end.distance_to(origin) <= tol::VERTEX_TOL
            || (l.elbow.is_some() && l.end.distance_to(first) <= tol::VERTEX_TOL);
        if short {
            return Err(AnnotationError::new(
                "ferro.annotation.leader_too_short",
                "a leader end must be more than 0.01 mm from the text and its elbow",
            ));
        }
    }
    Ok(())
}

/// Fails with `ferro.model.out_of_extent` when a point is not finite or
/// further than `EXTENT_LIMIT_MM` from the Internal Origin on any axis.
pub fn check_extent(points: &[Point3]) -> Result<(), AnnotationError> {
    let lim = super::EXTENT_LIMIT_MM;
    for p in points {
        let ok = [p.x, p.y, p.z]
            .iter()
            .all(|v| v.is_finite() && v.abs() <= lim);
        if !ok {
            return Err(AnnotationError::new(
                "ferro.model.out_of_extent",
                "annotation must stay within 10 km of the Internal Origin (D-05)",
            ));
        }
    }
    Ok(())
}

impl TextNote {
    /// Every rule of ADR 0016 §3 on this body (content, frame, width,
    /// height for `basis`, leaders, extent), with the first failure's code.
    pub fn validate(&self, basis: TextSizeBasis) -> Result<(), AnnotationError> {
        if clean_content(&self.content)? != self.content {
            return Err(AnnotationError::new(
                "ferro.annotation.empty_text",
                "content must have no trailing whitespace",
            ));
        }
        self.facing.validate()?;
        check_width(self.width)?;
        if let Some(h) = self.height {
            check_height(h, basis)?;
        }
        check_leaders(self.origin, &self.leaders)?;
        check_extent(&self.points())
    }

    /// Placement points: origin, then each leader's elbow and end.
    pub fn points(&self) -> Vec<Point3> {
        let mut v = vec![self.origin];
        for l in &self.leaders {
            v.extend(l.elbow);
            v.push(l.end);
        }
        v
    }

    /// Apply a rigid transform: origin and leader points move, a plane
    /// facing turns (readable after a mirror).
    pub fn transform(&mut self, t: &Transform) {
        self.origin = t.apply(self.origin);
        for l in &mut self.leaders {
            l.end = t.apply(l.end);
            l.elbow = l.elbow.map(|p| t.apply(p));
        }
        self.facing = self.facing.transformed(t);
    }
}

/// The text note type of `e` (a text note), if it has one.
pub fn text_note_type<'a>(doc: &'a Document, e: &Element) -> Option<&'a TextNoteType> {
    match doc.get(e.type_id?).map(|t| &t.body) {
        Some(ElementBody::TextNoteType(t)) => Some(t),
        _ => None,
    }
}

/// Elements whose annotation scope names `view`: they are deleted with it.
pub fn view_annotation(doc: &Document, view: ElementId) -> Vec<ElementId> {
    doc.elements()
        .filter(|e| annotation_scope(e).and_then(|s| s.view()) == Some(view))
        .map(|e| e.id)
        .collect()
}

/// The scope of an annotation element (text note, dimension, tag).
pub fn annotation_scope(e: &Element) -> Option<AnnotationScope> {
    match &e.body {
        ElementBody::TextNote(t) => Some(t.scope),
        ElementBody::Dimension(d) => Some(d.scope),
        ElementBody::AnnotationTag(t) => Some(t.scope),
        _ => None,
    }
}

/// Placement points of an annotation element (what a move moves), or
/// `None` for other elements.
pub fn annotation_points(body: &ElementBody) -> Option<Vec<Point3>> {
    match body {
        ElementBody::TextNote(t) => Some(t.points()),
        ElementBody::Dimension(d) => Some(d.points()),
        ElementBody::AnnotationTag(t) => Some(t.points()),
        _ => None,
    }
}

/// The level of a model annotation at height `z` (ADR 0012 §8): the highest
/// level whose elevation is at most `z + VERTEX_TOL`, else the lowest
/// level; `None` without levels.
pub fn level_for_z(doc: &Document, z: f64) -> Option<ElementId> {
    let mut levels: Vec<(f64, ElementId)> = doc
        .by_category(Category::Levels)
        .filter_map(|l| l.as_level().map(|lv| (lv.elevation.mm(), l.id)))
        .collect();
    levels.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    levels
        .iter()
        .rev()
        .find(|(e, _)| *e <= z + tol::VERTEX_TOL)
        .or(levels.first())
        .map(|(_, id)| *id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_text_cases_including_vietnamese() {
        let s = "Phòng khách tầng 2\nđường ống";
        assert_eq!(display_text(s, TextCase::AsTyped), s);
        assert_eq!(
            display_text(s, TextCase::Upper),
            "PHÒNG KHÁCH TẦNG 2\nĐƯỜNG ỐNG"
        );
        assert_eq!(display_text("ĐIỆN Ảnh", TextCase::Lower), "điện ảnh");
        assert_eq!(
            display_text(s, TextCase::Title),
            "Phòng Khách Tầng 2\nĐường Ống"
        );
        // Title keeps the rest as typed (CSS capitalize).
        assert_eq!(
            display_text("mcDonald iPHONE", TextCase::Title),
            "McDonald IPHONE"
        );
        assert_eq!(display_text("", TextCase::Upper), "");
    }

    #[test]
    fn content_rules() {
        assert_eq!(clean_content("Hi \n  ").as_deref(), Ok("Hi"));
        assert_eq!(
            clean_content("  \n ").unwrap_err().code,
            "ferro.annotation.empty_text"
        );
        assert!(clean_content(&"ư".repeat(MAX_TEXT_CHARS)).is_ok());
        assert_eq!(
            clean_content(&"a".repeat(MAX_TEXT_CHARS + 1))
                .unwrap_err()
                .code,
            "ferro.annotation.text_too_long"
        );
    }

    #[test]
    fn height_limits() {
        let p = TextSizeBasis::Paper;
        let m = TextSizeBasis::Model;
        assert!(check_height(Length::from_mm(0.5), p).is_ok());
        assert!(check_height(Length::from_mm(100.0), p).is_ok());
        assert!(check_height(Length::from_mm(0.49), p).is_err());
        assert!(check_height(Length::from_mm(100.01), p).is_err());
        assert!(check_height(Length::from_mm(1.0), m).is_ok());
        assert!(check_height(Length::from_mm(100_000.0), m).is_ok());
        assert!(check_height(Length::from_mm(0.99), m).is_err());
        assert!(check_height(Length::from_mm(f64::NAN), m).is_err());
    }

    #[test]
    fn frames() {
        let ok = TextFacing::Plane {
            x_dir: Vec3::X,
            up: Vec3::new(30f64.to_radians().cos(), 30f64.to_radians().sin(), 0.0),
        };
        assert!(
            ok.validate().is_ok(),
            "30° between baseline and up is a frame"
        );
        for (x, u) in [(Vec3::ZERO, Vec3::Z), (Vec3::X, Vec3::X * -2.0)] {
            let f = TextFacing::Plane { x_dir: x, up: u };
            assert_eq!(
                f.validate().unwrap_err().code,
                "ferro.annotation.invalid_text_frame"
            );
        }
        assert!(TextFacing::Camera.validate().is_ok());
    }

    #[test]
    fn leader_tolerance_edges() {
        let o = Point3::ORIGIN;
        let at = |d: f64| Leader {
            end: Point3::new(d, 0.0, 0.0),
            elbow: None,
            side: LeaderSide::Auto,
        };
        assert!(check_leaders(o, &[at(0.005)]).is_err());
        assert!(check_leaders(o, &[at(0.01)]).is_err());
        assert!(check_leaders(o, &[at(0.02)]).is_ok());
        assert!(check_leaders(o, &vec![at(10.0); MAX_LEADERS]).is_ok());
        assert_eq!(
            check_leaders(o, &vec![at(10.0); MAX_LEADERS + 1])
                .unwrap_err()
                .code,
            "ferro.annotation.too_many_leaders"
        );
    }

    #[test]
    fn mirror_keeps_text_readable() {
        let f = TextFacing::Plane {
            x_dir: Vec3::X,
            up: Vec3::Y,
        };
        let m = Transform::mirror(Point3::ORIGIN, crate::math::UnitVec3::X);
        let TextFacing::Plane { x_dir, up } = f.transformed(&m) else {
            panic!("plane stays a plane");
        };
        // Same handedness as before: x × up still points up (+Z).
        assert!(x_dir.cross(up).z > 0.0);
    }
}
