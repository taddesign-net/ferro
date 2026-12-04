//! Dimensions (ADR 0003 §2, ADR 0016 §5): a measured distance or angle
//! between [`DimensionReference`]s, drawn with a [`DimensionType`].
//!
//! A reference is a free point or an element plus a named, stable anchor
//! (`location_start`, `face_exterior`, `datum`, `center`…), never a
//! topological index. Each element reference keeps its last resolved point
//! (`at`): [`refresh`] re-reads the anchors at every regeneration, and a
//! reference whose anchor is gone keeps that point and is reported as
//! `ferro.annotation.dimension_reference_lost` (a warning). The measured
//! value is always derived ([`Dimension::values`]), never stored.

use super::generate;
use super::text_note::{
    check_extent, check_height, AnnotationError, AnnotationScope, Arrowhead, TextFormat,
    TextFormatOverride, TextSizeBasis, DEFAULT_FONT,
};
use super::{Category, Document, Element, ElementBody, ElementId};
use crate::math::{tol, Length, Point2, Point3, Transform, Vec3};
use serde::{Deserialize, Serialize};

/// Anchors of a wall: location curve ends, finish faces and core faces
/// (face points stay where they were along the wall, at its base).
pub const WALL_ANCHORS: [&str; 6] = [
    "location_start",
    "location_end",
    "face_exterior",
    "face_interior",
    "core_exterior",
    "core_interior",
];
/// Anchor of a level or grid: its datum.
pub const DATUM_ANCHORS: [&str; 1] = ["datum"];
/// Anchors of a door or window: centre and the edges towards the host
/// wall's start (`edge_left`) and end (`edge_right`), at the sill.
pub const OPENING_ANCHORS: [&str; 3] = ["center", "edge_left", "edge_right"];

/// What a dimension measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DimensionKind {
    /// The true distance between consecutive references, in the dimension
    /// plane (ADR 0003).
    #[default]
    Aligned,
    /// The distance along `direction` (e.g. plan X or Y).
    Linear,
    /// The angle at the first reference between the other two.
    Angular,
}

/// A witness point of a dimension: a free point or an element anchor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DimensionReference {
    /// A fixed point, mm.
    Point { at: Point3 },
    /// An element and a named anchor; `at` is the last resolved point (mm),
    /// kept when the anchor is gone.
    Element {
        element: ElementId,
        anchor: String,
        #[serde(default)]
        at: Point3,
    },
}

impl DimensionReference {
    /// The current witness point, mm.
    pub fn at(&self) -> Point3 {
        match self {
            DimensionReference::Point { at } | DimensionReference::Element { at, .. } => *at,
        }
    }
    /// The referenced element, for an element reference.
    pub fn element(&self) -> Option<ElementId> {
        match self {
            DimensionReference::Element { element, .. } => Some(*element),
            DimensionReference::Point { .. } => None,
        }
    }
}

/// A dimension type (system type, Revit `DimensionType`; category
/// `Dimensions`): text and tick settings. Units and rounding come from
/// the project units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DimensionType {
    pub font: String,
    pub height: Length,
    pub size_basis: TextSizeBasis,
    #[serde(default)]
    pub format: TextFormat,
    /// Mark at the dimension line ends (`arrow`, `tick`, `dot`).
    #[serde(default)]
    pub tick_mark: Arrowhead,
    /// Gap between a witness point and its witness line, mm.
    pub witness_gap: Length,
    /// How far witness lines run past the dimension line, mm.
    pub witness_extension: Length,
}

impl DimensionType {
    /// The bundled font at this height and basis, ticks, 2 mm gap and
    /// extension.
    pub fn new(height_mm: f64, size_basis: TextSizeBasis) -> Self {
        DimensionType {
            font: DEFAULT_FONT.into(),
            height: Length::from_mm(height_mm),
            size_basis,
            format: TextFormat::default(),
            tick_mark: Arrowhead::Tick,
            witness_gap: Length::from_mm(2.0),
            witness_extension: Length::from_mm(2.0),
        }
    }
    /// Fails with `ferro.annotation.invalid_text_height` (height) or
    /// `ferro.annotation.invalid_dimension` (a negative or infinite gap or
    /// extension).
    pub fn validate(&self) -> Result<(), AnnotationError> {
        check_height(self.height, self.size_basis)?;
        for (what, v) in [
            ("witness_gap", self.witness_gap),
            ("witness_extension", self.witness_extension),
        ] {
            if !v.mm().is_finite() || v.mm() < 0.0 {
                return Err(AnnotationError::new(
                    "ferro.annotation.invalid_dimension",
                    format!("{what} must be a length of 0 or more"),
                ));
            }
        }
        Ok(())
    }
}

/// Default dimension types created on first use: name, height (mm), basis.
pub const DEFAULT_DIMENSION_TYPES: [(&str, f64, TextSizeBasis); 2] = [
    ("Linear 2.5 mm", 2.5, TextSizeBasis::Paper),
    ("Model 250 mm", 250.0, TextSizeBasis::Model),
];

/// A dimension (category `Dimensions`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Dimension {
    /// Serialised as `dimension_kind`: `kind` is the element body's own tag.
    #[serde(default, rename = "dimension_kind")]
    pub kind: DimensionKind,
    /// Aligned and linear: two or more (a chain); angular: exactly three
    /// (vertex, then one point on each arm).
    pub references: Vec<DimensionReference>,
    pub scope: AnnotationScope,
    /// Normal of the dimension plane (any length); default +Z (plan).
    #[serde(default = "up")]
    pub normal: Vec3,
    /// Linear only: the measured direction (any length), in the plane.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Vec3>,
    /// Signed distance from the witness points to the dimension line, in
    /// the plane, mm (angular: the arc radius when positive).
    #[serde(default)]
    pub offset: Length,
    /// Replaces the measured text (Revit *Replace with text*).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_override: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prefix: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub suffix: String,
    #[serde(default, skip_serializing_if = "TextFormatOverride::is_empty")]
    pub format: TextFormatOverride,
    /// Text height override, mm; `None` = the type's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<Length>,
}

fn up() -> Vec3 {
    Vec3::Z
}

impl Dimension {
    /// Witness points, mm, in reference order.
    pub fn points(&self) -> Vec<Point3> {
        self.references.iter().map(|r| r.at()).collect()
    }

    /// The unit plane normal, `None` when zero or not finite.
    pub fn unit_normal(&self) -> Option<Vec3> {
        finite(self.normal)
            .then(|| self.normal.normalize())
            .flatten()
            .map(|u| u.as_vec())
    }

    /// The measured direction of each segment: `direction` (linear), else
    /// the segment's own direction projected into the plane.
    fn axis(&self, a: Point3, b: Point3) -> Option<Vec3> {
        let n = self.unit_normal()?;
        let d = match (self.kind, self.direction) {
            (DimensionKind::Linear, Some(d)) => d,
            _ => b - a,
        };
        let d = d - n * d.dot(n);
        d.normalize().map(|u| u.as_vec())
    }

    /// Measured values, derived: one distance (mm) per consecutive pair of
    /// references for aligned and linear, one angle (radians) for angular.
    pub fn values(&self) -> Vec<f64> {
        let p = self.points();
        match self.kind {
            DimensionKind::Angular => {
                if p.len() != 3 {
                    return Vec::new();
                }
                (p[1] - p[0]).angle_to(p[2] - p[0]).into_iter().collect()
            }
            _ => p
                .windows(2)
                .map(|w| match self.axis(w[0], w[1]) {
                    Some(d) => (w[1] - w[0]).dot(d).abs(),
                    None => 0.0,
                })
                .collect(),
        }
    }

    /// The dimension line of each segment (aligned, linear): its two ends,
    /// mm, offset from the witness points by `offset` in the plane.
    pub fn segments(&self) -> Vec<[Point3; 2]> {
        let p = self.points();
        if self.kind == DimensionKind::Angular || p.len() < 2 {
            return Vec::new();
        }
        let (Some(n), Some(d)) = (self.unit_normal(), self.axis(p[0], p[p.len() - 1])) else {
            return Vec::new();
        };
        let side = n.cross(d);
        let base = p[0] + side * self.offset.mm();
        let along = |q: Point3| base + d * (q - base).dot(d);
        p.windows(2).map(|w| [along(w[0]), along(w[1])]).collect()
    }

    /// The text of segment `i`: the override, else prefix + value in the
    /// project's units (degrees for angles) + suffix.
    pub fn label(&self, doc: &Document, i: usize) -> String {
        if let Some(t) = &self.text_override {
            return t.clone();
        }
        let v = self.values().get(i).copied().unwrap_or(f64::NAN);
        let units = &doc.project().settings.units;
        let shown = match self.kind {
            DimensionKind::Angular => units.format(crate::math::QuantitySpec::Angle, v),
            _ => units.format(crate::math::QuantitySpec::Length, v),
        };
        format!("{}{}{}", self.prefix, shown, self.suffix)
    }

    /// Every rule of ADR 0016 §5 on the stored references: count for the
    /// kind, plane, direction, coincident points, extent, height for
    /// `basis`. Fails with `ferro.annotation.invalid_dimension`,
    /// `ferro.annotation.invalid_text_height` or `ferro.model.out_of_extent`.
    pub fn validate(&self, basis: TextSizeBasis) -> Result<(), AnnotationError> {
        let bad = |m: &str| {
            Err(AnnotationError::new(
                "ferro.annotation.invalid_dimension",
                m,
            ))
        };
        let p = self.points();
        check_extent(&p)?;
        let n = self.references.len();
        match self.kind {
            DimensionKind::Angular if n != 3 => {
                return bad("an angular dimension needs three references (vertex, two arms)")
            }
            DimensionKind::Aligned | DimensionKind::Linear if n < 2 => {
                return bad("a dimension needs at least two references")
            }
            _ => {}
        }
        if n > 256 {
            return bad("at most 256 references");
        }
        let Some(normal) = self.unit_normal() else {
            return bad("the plane normal must be non-zero");
        };
        if !self.offset.mm().is_finite() {
            return bad("offset must be finite");
        }
        match (self.kind, self.direction) {
            (DimensionKind::Linear, None) => return bad("a linear dimension needs a direction"),
            (DimensionKind::Linear, Some(d)) => {
                if !finite(d) || d.is_zero() || d.is_parallel(normal) {
                    return bad("direction must be non-zero and lie in the dimension plane");
                }
            }
            (_, Some(_)) => return bad("only a linear dimension takes a direction"),
            _ => {}
        }
        if self.kind == DimensionKind::Angular {
            if p[1].distance_to(p[0]) <= tol::VERTEX_TOL
                || p[2].distance_to(p[0]) <= tol::VERTEX_TOL
                || (p[1] - p[0]).is_parallel(p[2] - p[0]) && (p[1] - p[0]).dot(p[2] - p[0]) > 0.0
            {
                return bad("the arms of an angular dimension must differ");
            }
        } else if self.values().iter().any(|v| *v <= tol::VERTEX_TOL) {
            return bad("consecutive witness points must be more than 0.01 mm apart");
        }
        if let Some(h) = self.height {
            check_height(h, basis)?;
        }
        Ok(())
    }

    /// Apply a rigid transform to the free points and the plane; element
    /// references follow their elements at the next regeneration.
    pub fn transform(&mut self, t: &Transform) {
        for r in &mut self.references {
            match r {
                DimensionReference::Point { at } => *at = t.apply(*at),
                DimensionReference::Element { at, .. } => *at = t.apply(*at),
            }
        }
        self.normal = t.apply_vec(self.normal);
        self.direction = self.direction.map(|d| t.apply_vec(d));
    }
}

fn finite(v: Vec3) -> bool {
    v.x.is_finite() && v.y.is_finite() && v.z.is_finite()
}

/// Anchor names accepted on element `e`, by its body.
pub fn anchors_for(doc: &Document, e: &Element) -> &'static [&'static str] {
    match &e.body {
        ElementBody::Wall(_) => &WALL_ANCHORS,
        ElementBody::Level(_) => &DATUM_ANCHORS,
        _ if e.category == Category::Grids => &DATUM_ANCHORS,
        _ if super::opening::opening_kind(doc, e).is_some() => &OPENING_ANCHORS,
        _ => &[],
    }
}

/// The point of `anchor` on `element` now (mm), or `None` when the element
/// or the anchor is gone (or the anchor cannot be placed: a face anchor on
/// a curved wall). `last` is the reference's previous point: a level datum
/// keeps its plan position and takes the level's elevation.
pub fn resolve_anchor(
    doc: &Document,
    element: ElementId,
    anchor: &str,
    last: Point3,
) -> Option<Point3> {
    let e = doc.get(element)?;
    match &e.body {
        ElementBody::Level(l) if anchor == "datum" => {
            Some(Point3::new(last.x, last.y, l.elevation.mm()))
        }
        ElementBody::Wall(w) => {
            let lay = generate::wall_layout(doc, e, w).ok()?;
            let z = lay.z0;
            match anchor {
                "location_start" => {
                    let s = lay.curve.start();
                    Some(Point3::new(s.x, s.y, z))
                }
                "location_end" => {
                    let s = lay.curve.end();
                    Some(Point3::new(s.x, s.y, z))
                }
                _ => {
                    let (s, d, n) = lay.frame()?;
                    let off = match anchor {
                        "face_exterior" => lay.ext,
                        "face_interior" => lay.int,
                        "core_exterior" | "core_interior" => {
                            let (a, b) = core_bounds(&generate::wall_structure(doc, e));
                            lay.ext - if anchor == "core_exterior" { a } else { b }
                        }
                        _ => return None,
                    };
                    // The witness point stays where it was along the
                    // wall (on the wall), only its face moves.
                    let e2 = lay.curve.end();
                    let len = (Point2::new(e2.x, e2.y) - s).length();
                    let u = (Point2::new(last.x, last.y) - s).dot(d).clamp(0.0, len);
                    let q = s + d * u + n * off;
                    Some(Point3::new(q.x, q.y, z))
                }
            }
        }
        _ => {
            let o = super::opening::opening_size(doc, e)?;
            let host = doc.get(o.host?)?;
            let lay = generate::wall_layout(doc, host, host.as_wall()?).ok()?;
            let (s, d, _) = lay.frame()?;
            let u = o.position
                + match anchor {
                    "center" => 0.0,
                    "edge_left" => -o.width * 0.5,
                    "edge_right" => o.width * 0.5,
                    _ => return None,
                };
            let q = s + d * u;
            Some(Point3::new(q.x, q.y, lay.z0 + o.sill))
        }
    }
}

/// Distances from the exterior face to the exterior and interior sides of
/// the structural core (the structure layers); the whole wall without one.
fn core_bounds(st: &super::bim::CompoundStructure) -> (f64, f64) {
    let mut d = 0.0;
    let mut core: Option<(f64, f64)> = None;
    for l in &st.layers {
        if l.function == super::bim::LayerFunction::Structure {
            let a = core.map_or(d, |c| c.0);
            core = Some((a, d + l.thickness.mm()));
        }
        d += l.thickness.mm();
    }
    core.unwrap_or((0.0, d))
}

/// A dimension reference whose anchor could not be resolved.
#[derive(Debug, Clone, PartialEq)]
pub struct LostReference {
    pub dimension: ElementId,
    pub element: ElementId,
    pub anchor: String,
}

/// Re-read every element anchor of every dimension (regeneration). Returns
/// the dimensions whose points changed (new bodies) and the references
/// that are lost (their last point kept).
pub fn refresh(doc: &Document) -> (Vec<(ElementId, Dimension)>, Vec<LostReference>) {
    let mut changed = Vec::new();
    let mut lost = Vec::new();
    for e in doc.by_category(Category::Dimensions) {
        let ElementBody::Dimension(d) = &e.body else {
            continue;
        };
        let mut new = d.clone();
        for r in &mut new.references {
            if let DimensionReference::Element {
                element,
                anchor,
                at,
            } = r
            {
                match resolve_anchor(doc, *element, anchor, *at) {
                    Some(p) => *at = p,
                    None => lost.push(LostReference {
                        dimension: e.id,
                        element: *element,
                        anchor: anchor.clone(),
                    }),
                }
            }
        }
        if new != *d {
            changed.push((e.id, new));
        }
    }
    (changed, lost)
}

/// Dimensions referencing `element`.
pub fn dimensions_referencing(doc: &Document, element: ElementId) -> Vec<ElementId> {
    doc.by_category(Category::Dimensions)
        .filter(|e| match &e.body {
            ElementBody::Dimension(d) => d.references.iter().any(|r| r.element() == Some(element)),
            _ => false,
        })
        .map(|e| e.id)
        .collect()
}

/// The dimension with every reference to `element` turned into a point at
/// its last position.
pub fn detach(d: &Dimension, element: ElementId) -> Dimension {
    let mut d = d.clone();
    for r in &mut d.references {
        if r.element() == Some(element) {
            *r = DimensionReference::Point { at: r.at() };
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pt(x: f64, y: f64) -> DimensionReference {
        DimensionReference::Point {
            at: Point3::new(x, y, 0.0),
        }
    }

    fn dim(kind: DimensionKind, refs: Vec<DimensionReference>) -> Dimension {
        Dimension {
            kind,
            references: refs,
            scope: AnnotationScope::Model,
            normal: Vec3::Z,
            direction: None,
            offset: Length::from_mm(500.0),
            text_override: None,
            prefix: String::new(),
            suffix: String::new(),
            format: TextFormatOverride::default(),
            height: None,
        }
    }

    #[test]
    fn aligned_linear_and_angular_values() {
        let a = dim(
            DimensionKind::Aligned,
            vec![pt(0.0, 0.0), pt(3000.0, 4000.0)],
        );
        assert!((a.values()[0] - 5000.0).abs() < 1e-9);
        let mut l = a.clone();
        l.kind = DimensionKind::Linear;
        l.direction = Some(Vec3::X);
        assert!((l.values()[0] - 3000.0).abs() < 1e-9);
        assert!(l.validate(TextSizeBasis::Paper).is_ok());
        let g = dim(
            DimensionKind::Angular,
            vec![pt(0.0, 0.0), pt(1000.0, 0.0), pt(866.0254037844386, 500.0)],
        );
        assert!((g.values()[0] - 30f64.to_radians()).abs() < 1e-9);
        assert!(g.validate(TextSizeBasis::Paper).is_ok());
        // Chain: one value per pair.
        let c = dim(
            DimensionKind::Aligned,
            vec![pt(0.0, 0.0), pt(1000.0, 0.0), pt(2500.0, 0.0)],
        );
        assert_eq!(c.values().len(), 2);
        assert_eq!(c.segments().len(), 2);
        assert!(
            (c.segments()[0][0].y - 500.0).abs() < 1e-9,
            "offset to the left"
        );
    }

    #[test]
    fn degenerate_dimensions_are_refused() {
        let code = |d: &Dimension| d.validate(TextSizeBasis::Paper).unwrap_err().code;
        let one = dim(DimensionKind::Aligned, vec![pt(0.0, 0.0)]);
        assert_eq!(code(&one), "ferro.annotation.invalid_dimension");
        let same = dim(DimensionKind::Aligned, vec![pt(0.0, 0.0), pt(0.005, 0.0)]);
        assert_eq!(code(&same), "ferro.annotation.invalid_dimension");
        let edge = dim(DimensionKind::Aligned, vec![pt(0.0, 0.0), pt(0.01, 0.0)]);
        assert!(edge.validate(TextSizeBasis::Paper).is_err());
        let ok = dim(DimensionKind::Aligned, vec![pt(0.0, 0.0), pt(0.02, 0.0)]);
        assert!(ok.validate(TextSizeBasis::Paper).is_ok());
        let mut flat = ok.clone();
        flat.normal = Vec3::ZERO;
        assert_eq!(code(&flat), "ferro.annotation.invalid_dimension");
        let mut lin = ok.clone();
        lin.kind = DimensionKind::Linear;
        assert_eq!(code(&lin), "ferro.annotation.invalid_dimension");
        lin.direction = Some(Vec3::Z);
        assert_eq!(code(&lin), "ferro.annotation.invalid_dimension");
        let far = dim(
            DimensionKind::Aligned,
            vec![pt(0.0, 0.0), pt(5_000_000.0, 0.0)],
        );
        assert!(far.validate(TextSizeBasis::Paper).is_ok(), "5 km is inside");
        let out = dim(
            DimensionKind::Aligned,
            vec![pt(0.0, 0.0), pt(10_000_001.0, 0.0)],
        );
        assert_eq!(code(&out), "ferro.model.out_of_extent");
    }

    #[test]
    fn core_bounds_of_a_layered_wall() {
        use super::super::bim::{CompoundLayer, CompoundStructure, LayerFunction};
        let l = |f, t| CompoundLayer {
            function: f,
            thickness: Length::from_mm(t),
            material: None,
        };
        let st = CompoundStructure {
            layers: vec![
                l(LayerFunction::Finish, 20.0),
                l(LayerFunction::Structure, 200.0),
                l(LayerFunction::Finish, 15.0),
            ],
        };
        assert_eq!(core_bounds(&st), (20.0, 220.0));
        let none = CompoundStructure {
            layers: vec![l(LayerFunction::Finish, 50.0)],
        };
        assert_eq!(core_bounds(&none), (0.0, 50.0));
    }
}
