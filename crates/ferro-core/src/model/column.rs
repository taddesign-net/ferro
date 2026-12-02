//! Columns (ADR 0015 §5): architectural (`columns`) and structural
//! (`structural_columns`, optionally slanted), swept along their axis from
//! the profile of their `ColumnType`. Geometry is a regenerated cache.

use super::bim::WallTop;
use super::generate::{level_elevation, GenIssue};
use super::{Document, Element, ElementBody, ElementId};
use crate::algo::extrude_profile;
use crate::geom::{Plane, ProfileShape};
use crate::math::{tol, Angle, Length, Point3, Vec3};
use crate::topo::Body;
use serde::{Deserialize, Serialize};

/// Smallest angle between a slanted column's axis and the horizontal
/// (degrees); flatter axes fail with `ferro.column.slant_too_flat`.
pub const MIN_SLANT_ANGLE_DEG: f64 = 30.0;

/// Profile of a column with no type: a 400 × 400 mm rectangle.
pub fn default_column_profile() -> ProfileShape {
    ProfileShape::Rectangle {
        w: Length::from_mm(400.0),
        d: Length::from_mm(400.0),
    }
}

/// A column type (ADR 0015 §1, Profile kind): the section and its material.
/// Its category is the category of the columns it serves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ColumnType {
    pub profile: ProfileShape,
    #[serde(default)]
    pub material: Option<ElementId>,
}

/// Top of a slanted column: its plan position (mm); the elevation comes
/// from the column's `top`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ColumnSlant {
    pub top: Point3,
}

/// A column instance. Base level = `Element::level_id`, type =
/// `Element::type_id`. `location` is the base point in plan (its z is
/// ignored; the base sits at level + `base_offset`). `rotation` turns the
/// section's u axis from +X about +Z (radians). `top` is a fixed height or
/// a level + offset. `slant` (structural columns only) moves the top in plan.
/// `mirrored` reflects the section across its v axis (Revit *Mirrored*,
/// set by `mirror_elements`, ADR 0017 §1.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Column {
    pub location: Point3,
    #[serde(default)]
    pub rotation: Angle,
    #[serde(default)]
    pub base_offset: Length,
    pub top: WallTop,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slant: Option<ColumnSlant>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirrored: bool,
    /// Derived geometry (regenerated).
    #[serde(default)]
    pub geometry: Body,
}

impl Column {
    /// Plan points that place the column: base and, when slanted, top.
    pub fn plan_points(&self) -> Vec<Point3> {
        let flat = |p: Point3| Point3::new(p.x, p.y, 0.0);
        std::iter::once(flat(self.location))
            .chain(self.slant.map(|s| flat(s.top)))
            .collect()
    }
}

/// Section of a column from its type; the default profile without one.
pub fn column_profile(doc: &Document, e: &Element) -> ProfileShape {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::ColumnType(t)) => t.profile.clone(),
        _ => default_column_profile(),
    }
}

/// Base and top points of a column's axis (mm). Fails with
/// `ferro.column.no_height` (top not at least 0.5 mm above the base) or
/// `ferro.column.slant_too_flat` (axis flatter than
/// [`MIN_SLANT_ANGLE_DEG`]).
pub fn column_axis(doc: &Document, e: &Element, c: &Column) -> Result<(Point3, Point3), GenIssue> {
    let z0 = level_elevation(doc, e.level_id) + c.base_offset.mm();
    let z1 = match &c.top {
        WallTop::Unconnected { height } => z0 + height.mm(),
        WallTop::Level { level, offset } => level_elevation(doc, Some(*level)) + offset.mm(),
    };
    if !(z1 - z0).is_finite() || z1 - z0 + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.column.no_height",
            format!(
                "{}: the top must be at least 0.5 mm above the base",
                e.label()
            ),
            e.id,
        ));
    }
    let base = Point3::new(c.location.x, c.location.y, z0);
    let top = match c.slant {
        Some(s) => Point3::new(s.top.x, s.top.y, z1),
        None => Point3::new(c.location.x, c.location.y, z1),
    };
    let run = ((top.x - base.x).powi(2) + (top.y - base.y).powi(2)).sqrt();
    let angle = (z1 - z0).atan2(run);
    if angle + tol::ANGLE_TOL < MIN_SLANT_ANGLE_DEG.to_radians() {
        return Err(GenIssue::error(
            "ferro.column.slant_too_flat",
            format!(
                "{}: the axis is {:.2}° from horizontal, flatter than {MIN_SLANT_ANGLE_DEG}°; use a beam or brace",
                e.label(),
                angle.to_degrees()
            ),
            e.id,
        ));
    }
    Ok((base, top))
}

/// Section plane at `origin` normal to `axis`, its x axis `u_hint`
/// projected onto it (`None` when `u_hint` is along the axis).
pub(crate) fn section_plane(origin: Point3, axis: Vec3, u_hint: Vec3) -> Option<Plane> {
    let t = axis.normalize()?.as_vec();
    let u = (u_hint - t * u_hint.dot(t)).normalize()?.as_vec();
    Plane::from_frame(origin, u, t.cross(u)).ok()
}

/// Build a column body: its type's section on the base plane (u along
/// `rotation`), swept along the axis to the top. Fails as
/// [`column_axis`], or with the profile's `ferro.geom.*` code.
pub fn column_body(doc: &Document, e: &Element, c: &Column) -> Result<Body, GenIssue> {
    let (base, top) = column_axis(doc, e, c)?;
    let axis = top - base;
    let r = c.rotation.rad();
    let u_hint = Vec3::new(r.cos(), r.sin(), 0.0);
    let plane = section_plane(base, axis, u_hint).ok_or_else(|| {
        GenIssue::error(
            "ferro.geom.degenerate",
            "column axis has no section plane",
            e.id,
        )
    })?;
    let mut shape = column_profile(doc, e);
    if c.mirrored {
        shape = shape
            .mirrored_u()
            .map_err(|err| GenIssue::error(err.code(), format!("{}: {err}", e.label()), e.id))?;
    }
    let profile = shape
        .profile(&plane)
        .map_err(|err| GenIssue::error(err.code(), format!("{}: {err}", e.label()), e.id))?;
    let (body, _) = extrude_profile(&profile, axis.length())
        .map_err(|err| GenIssue::error(err.code(), err.to_string(), e.id))?;
    Ok(body)
}

/// `true` when a column's top refers to `level`.
pub(crate) fn column_top_refers_to(body: &ElementBody, level: ElementId) -> bool {
    matches!(body, ElementBody::Column(c) if matches!(c.top, WallTop::Level { level: l, .. } if l == level))
}

/// Keep a column where it is when `level` (at `elevation`, mm) is deleted:
/// the base offset absorbs a deleted base level, a top on it becomes a
/// fixed height.
pub(crate) fn release_level(doc: &Document, e: &mut Element, level: ElementId, elevation: f64) {
    let base_level = e.level_id;
    let ElementBody::Column(c) = &mut e.body else {
        return;
    };
    let base = if base_level == Some(level) {
        elevation + c.base_offset.mm()
    } else {
        level_elevation(doc, base_level) + c.base_offset.mm()
    };
    let top = match &c.top {
        WallTop::Level { level: l, offset } if *l == level => Some(elevation + offset.mm()),
        _ => None,
    };
    if base_level == Some(level) {
        c.base_offset = Length::from_mm(base);
    }
    if let Some(top) = top {
        c.top = WallTop::Unconnected {
            height: Length::from_mm(top - base),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Category, Level};
    use crate::topo::Body;

    fn doc_with(c: Column) -> (Document, Element) {
        let mut d = Document::new("t");
        let e = Element {
            id: ElementId(1),
            uid: crate::model::Uid(1),
            category: Category::StructuralColumns,
            name: None,
            type_id: None,
            level_id: None,
            host_id: None,
            design_option: None,
            phase_created: None,
            phase_demolished: None,
            params: Default::default(),
            body: ElementBody::Column(c),
            pinned: false,
            workset: None,
        };
        d.put(e.clone());
        (d, e)
    }

    fn column(x: f64, y: f64, height: f64) -> Column {
        Column {
            location: Point3::new(x, y, 0.0),
            rotation: Angle::ZERO,
            base_offset: Length::ZERO,
            top: WallTop::Unconnected {
                height: Length::from_mm(height),
            },
            slant: None,
            mirrored: false,
            geometry: Body::default(),
        }
    }

    fn body(c: Column) -> Result<Body, GenIssue> {
        let (d, e) = doc_with(c.clone());
        column_body(&d, &e, &c)
    }

    #[test]
    fn vertical_column_is_a_closed_400_square_prism() {
        let b = body(column(1000.0, 2000.0, 3000.0)).expect("body");
        assert!(b.is_closed());
        assert!((b.volume() - 400.0 * 400.0 * 3000.0).abs() < 1e-3);
        let bb = b.bounding_box().expect("bbox");
        assert!((bb.min.x - 800.0).abs() < 1e-9 && (bb.max.y - 2200.0).abs() < 1e-9);
        assert!((bb.max.z - 3000.0).abs() < 1e-9);
    }

    #[test]
    fn rotation_turns_the_section_about_z() {
        let mut c = column(0.0, 0.0, 3000.0);
        c.rotation = Angle::from_deg(30.0);
        let b = body(c).expect("body");
        let bb = b.bounding_box().expect("bbox");
        let half = 200.0 * (30f64.to_radians().cos() + 30f64.to_radians().sin());
        assert!((bb.max.x - half).abs() < 1e-6, "{}", bb.max.x);
        assert!((b.volume() - 400.0 * 400.0 * 3000.0).abs() < 1e-3);
    }

    #[test]
    fn slanted_column_keeps_its_section_normal_to_the_axis() {
        let mut c = column(0.0, 0.0, 3000.0);
        c.slant = Some(ColumnSlant {
            top: Point3::new(1000.0, 0.0, 0.0),
        });
        let b = body(c).expect("body");
        let len = (3000.0f64.powi(2) + 1000.0f64.powi(2)).sqrt();
        assert!((b.volume() - 400.0 * 400.0 * len).abs() < 1e-2);
    }

    #[test]
    fn degenerate_columns_fail_with_their_codes() {
        let flat = body(column(0.0, 0.0, 0.0)).unwrap_err();
        assert_eq!(flat.code, "ferro.column.no_height");
        let down = body(column(0.0, 0.0, -100.0)).unwrap_err();
        assert_eq!(down.code, "ferro.column.no_height");
        let mut c = column(0.0, 0.0, 1000.0);
        c.slant = Some(ColumnSlant {
            top: Point3::new(5000.0, 0.0, 0.0),
        });
        assert_eq!(body(c).unwrap_err().code, "ferro.column.slant_too_flat");
    }

    #[test]
    fn tolerance_edges_height_and_slant() {
        for d in [0.005, 0.01, 0.02] {
            assert!(body(column(0.0, 0.0, 0.5 - d)).is_err(), "{d}");
            assert!(body(column(0.0, 0.0, 0.5 + d)).is_ok(), "{d}");
        }
        // Exactly 30° from horizontal passes; a hair flatter fails.
        let at = |deg: f64| {
            let mut c = column(0.0, 0.0, 3000.0);
            c.slant = Some(ColumnSlant {
                top: Point3::new(3000.0 / deg.to_radians().tan(), 0.0, 0.0),
            });
            body(c)
        };
        assert!(at(30.0).is_ok());
        assert!(at(30.0 + 1e-3).is_ok());
        assert_eq!(
            at(30.0 - 1e-3).unwrap_err().code,
            "ferro.column.slant_too_flat"
        );
    }

    #[test]
    fn five_km_away_and_on_a_level() {
        let (mut d, mut e) = doc_with(column(5.0e6, -5.0e6, 3000.0));
        let lvl = Element {
            id: ElementId(2),
            uid: crate::model::Uid(2),
            category: Category::Levels,
            name: Some("L2".into()),
            type_id: None,
            level_id: None,
            host_id: None,
            design_option: None,
            phase_created: None,
            phase_demolished: None,
            params: Default::default(),
            body: ElementBody::Level(Level {
                elevation: Length::from_mm(4000.0),
                is_building_storey: true,
            }),
            pinned: false,
            workset: None,
        };
        d.put(lvl);
        e.level_id = Some(ElementId(2));
        let ElementBody::Column(c) = e.body.clone() else {
            unreachable!()
        };
        let b = column_body(&d, &e, &c).expect("body");
        let bb = b.bounding_box().expect("bbox");
        assert!((bb.min.z - 4000.0).abs() < 1e-9 && (bb.max.x - 5.0e6 - 200.0).abs() < 1e-6);
        assert!((b.volume() - 400.0 * 400.0 * 3000.0).abs() < 1.0);
        // Deleting L2 keeps the column where it is.
        release_level(&d, &mut e, ElementId(2), 4000.0);
        let ElementBody::Column(c) = &e.body else {
            unreachable!()
        };
        assert!((c.base_offset.mm() - 4000.0).abs() < 1e-9);
    }
}
