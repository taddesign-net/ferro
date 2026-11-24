//! Beams (ADR 0015 §5, category `structural_framing`): a 3D line or arc,
//! its type's profile swept along it with the section kept upright.
//! Geometry is a regenerated cache.

use super::column::section_plane;
use super::generate::{level_elevation, GenIssue};
use super::{Document, Element, ElementBody, ElementId};
use crate::algo::extrude_profile;
use crate::geom::{Curve, Plane, ProfileShape};
use crate::math::{tol, Angle, Length, Point2, Point3, Vec3};
use crate::topo::{Body, FaceSpec, VertexId};
use serde::{Deserialize, Serialize};

/// Profile of a beam with no type: 300 mm wide, 600 mm deep.
pub fn default_beam_profile() -> ProfileShape {
    ProfileShape::Rectangle {
        w: Length::from_mm(300.0),
        d: Length::from_mm(600.0),
    }
}

/// What a framing member does (Revit `StructuralType`). Stable name `beam`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BeamUsage {
    #[default]
    Beam,
}

/// Where the section sits vertically on the beam's curve (Revit
/// z-justification): `top` (default), `center` or `bottom` of the section
/// on the curve.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZJustification {
    #[default]
    Top,
    Center,
    Bottom,
}

/// Where the section sits across the curve (Revit y-justification), looking
/// from start to end: `left` puts the section's left face on the curve,
/// `center` (default) its middle, `right` its right face.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum YJustification {
    Left,
    #[default]
    Center,
    Right,
}

/// A beam type (ADR 0015 §1, Profile kind): the section and its material.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BeamType {
    pub profile: ProfileShape,
    #[serde(default)]
    pub material: Option<ElementId>,
}

/// A beam instance. Reference level = `Element::level_id`, type =
/// `Element::type_id`. `curve` is a 3D line or arc whose z is measured from
/// the level (the slope follows the points). `rotation` rolls the section
/// about the curve (radians). `mirrored` reflects the section across its v
/// axis (Revit *Mirrored*, set by `mirror_elements`, ADR 0017 §1.6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Beam {
    pub curve: Curve,
    #[serde(default)]
    pub usage: BeamUsage,
    #[serde(default)]
    pub z_justification: ZJustification,
    #[serde(default)]
    pub y_justification: YJustification,
    #[serde(default)]
    pub rotation: Angle,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub mirrored: bool,
    /// Derived geometry (regenerated).
    #[serde(default)]
    pub geometry: Body,
}

impl Beam {
    /// Points that place the beam: ends, and the middle of an arc.
    pub fn placement_points(&self) -> Vec<Point3> {
        match &self.curve {
            Curve::Line(_) => vec![self.curve.start(), self.curve.end()],
            _ => vec![
                self.curve.start(),
                self.curve.point_at(0.5),
                self.curve.end(),
            ],
        }
    }
}

/// Section of a beam from its type; the default profile without one.
pub fn beam_profile(doc: &Document, e: &Element) -> ProfileShape {
    match e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body) {
        Some(ElementBody::BeamType(t)) => t.profile.clone(),
        _ => default_beam_profile(),
    }
}

/// Upright section frame `(u left, v up)` for direction `d`, rolled by
/// `roll` radians; `None` when `d` is vertical.
fn upright_frame(d: Vec3, roll: f64) -> Option<(Vec3, Vec3)> {
    let t = d.normalize()?.as_vec();
    let up = Vec3::Z - t * t.z;
    if up.length() < 1e-6 {
        return None;
    }
    let v0 = up.normalize()?.as_vec();
    let u0 = v0.cross(t);
    let (s, c) = roll.sin_cos();
    Some((u0 * c + v0 * s, v0 * c - u0 * s))
}

/// Offset of the section centre from the curve in section coordinates.
fn justification(b: &Beam, profile: &ProfileShape) -> Point2 {
    let (w, d) = profile.extent();
    let u = match b.y_justification {
        YJustification::Left => -w / 2.0,
        YJustification::Center => 0.0,
        YJustification::Right => w / 2.0,
    };
    let v = match b.z_justification {
        ZJustification::Top => -d / 2.0,
        ZJustification::Center => 0.0,
        ZJustification::Bottom => d / 2.0,
    };
    Point2::new(u, v)
}

fn unsupported(e: &Element, why: &str) -> GenIssue {
    GenIssue::error(
        "ferro.beam.curve_unsupported",
        format!("{}: {why}", e.label()),
        e.id,
    )
}

/// Build a beam body: its type's section, justified and rolled, swept along
/// the curve (raised by the level elevation). Fails with
/// `ferro.beam.too_short` (curve under 0.5 mm),
/// `ferro.beam.curve_unsupported` (a closed curve, or a vertical tangent:
/// use a structural column) or the profile's `ferro.geom.*` code.
pub fn beam_body(doc: &Document, e: &Element, b: &Beam) -> Result<Body, GenIssue> {
    let len = b.curve.length();
    if !len.is_finite() || len + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
        return Err(GenIssue::error(
            "ferro.beam.too_short",
            format!("{}: a beam must be at least 0.5 mm long", e.label()),
            e.id,
        ));
    }
    if b.curve.is_closed() {
        return Err(unsupported(e, "a closed curve cannot carry a beam"));
    }
    let z = level_elevation(doc, e.level_id);
    let lift = Vec3::new(0.0, 0.0, z);
    let shape_err = |err: crate::geom::ProfileShapeError| {
        GenIssue::error(err.code(), format!("{}: {err}", e.label()), e.id)
    };
    let mut profile = beam_profile(doc, e);
    if b.mirrored {
        profile = profile.mirrored_u().map_err(shape_err)?;
    }
    let off = justification(b, &profile);
    let pts: Vec<Point3> = b.curve.tessellate().into_iter().map(|p| p + lift).collect();
    if let Curve::Line(_) = b.curve {
        let (s, t) = (pts[0], pts[pts.len() - 1]);
        let (u, v) = upright_frame(t - s, b.rotation.rad())
            .ok_or_else(|| unsupported(e, "a vertical beam: use a structural column"))?;
        let origin = s + u * off.x + v * off.y;
        let plane = section_plane(origin, t - s, u)
            .ok_or_else(|| unsupported(e, "the section has no plane"))?;
        let pr = profile.profile(&plane).map_err(shape_err)?;
        let (body, _) = extrude_profile(&pr, len)
            .map_err(|err| GenIssue::error(err.code(), err.to_string(), e.id))?;
        return Ok(body);
    }
    let pr = profile.profile(&Plane::XY).map_err(shape_err)?;
    let loops: Vec<Vec<Point2>> = std::iter::once(pr.outer())
        .chain(pr.holes())
        .map(|l| {
            l.local_polygon(&Plane::XY)
                .into_iter()
                .map(|q| Point2::new(q.x + off.x, q.y + off.y))
                .collect()
        })
        .collect();
    sweep(&loops, &pts, b.rotation.rad())
        .ok_or_else(|| unsupported(e, "the curve turns vertical or folds back"))?
        .map_err(|err| GenIssue::error(err.code(), err.to_string(), e.id))
}

/// Sweep section loops (outer counter-clockwise, holes clockwise, in
/// `(u, v)`) along a polyline with upright, mitred sections. `None` when a
/// segment is vertical or two segments fold back on each other.
fn sweep(
    loops: &[Vec<Point2>],
    pts: &[Point3],
    roll: f64,
) -> Option<Result<Body, crate::topo::TopoError>> {
    let n = pts.len().checked_sub(1).filter(|n| *n > 0)?;
    let dirs: Vec<Vec3> = (0..n)
        .map(|k| (pts[k + 1] - pts[k]).normalize().map(|d| d.as_vec()))
        .collect::<Option<_>>()?;
    let frames: Vec<(Vec3, Vec3)> = dirs
        .iter()
        .map(|d| upright_frame(*d, roll))
        .collect::<Option<_>>()?;
    let mut body = Body::default();
    // rings[station][loop][point]
    let mut rings: Vec<Vec<Vec<VertexId>>> = Vec::with_capacity(n + 1);
    for i in 0..=n {
        // The incoming segment (the first one at the start).
        let k = i.saturating_sub(1);
        let (u, v) = frames[k];
        let d = dirs[k];
        let mut station = Vec::new();
        for l in loops {
            let mut ring = Vec::new();
            for q in l {
                let start = pts[k] + u * q.x + v * q.y;
                let p = if i == 0 {
                    start
                } else if i == n {
                    start + d * pts[n].distance_to(pts[n - 1])
                } else {
                    let m = (dirs[i - 1] + dirs[i]).normalize()?.as_vec();
                    let den = d.dot(m);
                    if den.abs() < 1e-6 {
                        return None;
                    }
                    start + d * ((pts[i] - start).dot(m) / den)
                };
                ring.push(body.add_vertex(p));
            }
            station.push(ring);
        }
        rings.push(station);
    }
    let mut specs = Vec::new();
    let rev = |r: &[VertexId]| r.iter().rev().copied().collect::<Vec<_>>();
    let mut base = FaceSpec::new(rev(&rings[0][0]));
    base.holes = rings[0][1..].iter().map(|r| rev(r)).collect();
    let mut cap = FaceSpec::new(rings[n][0].clone());
    cap.holes = rings[n][1..].to_vec();
    specs.push(base);
    specs.push(cap);
    for li in 0..loops.len() {
        let m = loops[li].len();
        for i in 0..n {
            let (a, b) = (&rings[i][li], &rings[i + 1][li]);
            for j in 0..m {
                let jn = (j + 1) % m;
                let quad = [a[j], a[jn], b[jn], b[j]];
                if quad_is_planar(&body, quad) {
                    specs.push(FaceSpec::new(quad.to_vec()));
                } else {
                    // A curve that is not in a horizontal plane twists the
                    // upright section between stations: split the quad.
                    specs.push(FaceSpec::new(vec![quad[0], quad[1], quad[2]]));
                    specs.push(FaceSpec::new(vec![quad[0], quad[2], quad[3]]));
                }
            }
        }
    }
    let verts = body.vertex_map();
    Some(body.rebuild(verts, specs).map(|_| body))
}

/// `true` when the fourth corner of a side quad lies within a quarter of
/// `VERTEX_TOL` of the plane through the first three.
fn quad_is_planar(body: &Body, q: [VertexId; 4]) -> bool {
    let Some([a, b, c, d]) = q
        .iter()
        .map(|v| body.point(*v))
        .collect::<Option<Vec<_>>>()
        .and_then(|v| <[Point3; 4]>::try_from(v).ok())
    else {
        return false;
    };
    match (b - a).cross(c - a).normalize() {
        Some(n) => (d - a).dot(n.as_vec()).abs() <= tol::VERTEX_TOL * 0.25,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Line};
    use crate::model::{Category, Uid};

    fn element(b: Beam) -> (Document, Element) {
        let d = Document::new("t");
        let e = Element {
            id: ElementId(1),
            uid: Uid(1),
            category: Category::StructuralFraming,
            name: None,
            type_id: None,
            level_id: None,
            host_id: None,
            design_option: None,
            phase_created: None,
            phase_demolished: None,
            params: Default::default(),
            body: ElementBody::Beam(b),
            pinned: false,
            workset: None,
        };
        (d, e)
    }

    fn beam(curve: Curve) -> Beam {
        Beam {
            curve,
            usage: BeamUsage::Beam,
            z_justification: ZJustification::Top,
            y_justification: YJustification::Center,
            rotation: Angle::ZERO,
            mirrored: false,
            geometry: Body::default(),
        }
    }

    fn line(a: Point3, b: Point3) -> Curve {
        Curve::Line(Line::from_points(a, b).expect("line"))
    }

    fn body(b: &Beam) -> Result<Body, GenIssue> {
        let (d, e) = element(b.clone());
        beam_body(&d, &e, b)
    }

    #[test]
    fn straight_beam_hangs_below_its_curve() {
        let b = beam(line(
            Point3::new(0.0, 0.0, 3000.0),
            Point3::new(6000.0, 0.0, 3000.0),
        ));
        let g = body(&b).expect("body");
        assert!(g.is_closed());
        assert!((g.volume() - 300.0 * 600.0 * 6000.0).abs() < 1e-2);
        let bb = g.bounding_box().expect("bbox");
        assert!((bb.max.z - 3000.0).abs() < 1e-9 && (bb.min.z - 2400.0).abs() < 1e-9);
        assert!((bb.max.y - 150.0).abs() < 1e-9 && (bb.min.y + 150.0).abs() < 1e-9);
    }

    #[test]
    fn justification_and_roll_move_the_section() {
        let mut b = beam(line(
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(6000.0, 0.0, 0.0),
        ));
        b.z_justification = ZJustification::Bottom;
        b.y_justification = YJustification::Left;
        let bb = body(&b).expect("body").bounding_box().expect("bbox");
        // Left face on the curve: the section lies to the right (-y).
        assert!((bb.min.z).abs() < 1e-9 && (bb.max.z - 600.0).abs() < 1e-9);
        assert!((bb.max.y).abs() < 1e-9 && (bb.min.y + 300.0).abs() < 1e-9);
        b.z_justification = ZJustification::Center;
        b.y_justification = YJustification::Center;
        b.rotation = Angle::from_deg(90.0);
        let bb = body(&b).expect("body").bounding_box().expect("bbox");
        assert!((bb.max.z - 150.0).abs() < 1e-6 && (bb.max.y - 300.0).abs() < 1e-6);
    }

    #[test]
    fn two_3d_points_give_a_sloped_beam() {
        let (s, t) = (
            Point3::new(0.0, 0.0, 3000.0),
            Point3::new(4000.0, 3000.0, 4000.0),
        );
        let g = body(&beam(line(s, t))).expect("body");
        let len = s.distance_to(t);
        assert!((g.volume() - 300.0 * 600.0 * len).abs() < 1e-1);
        // 30° slope.
        let len30 = 6000.0;
        let t30 = Point3::new(
            len30 * 30f64.to_radians().cos(),
            0.0,
            len30 * 30f64.to_radians().sin(),
        );
        let g = body(&beam(line(Point3::ORIGIN, t30))).expect("body");
        assert!((g.volume() - 300.0 * 600.0 * len30).abs() < 1e-1);
    }

    #[test]
    fn arc_beam_sweeps_with_constant_section() {
        let arc = Arc::from_three_points(
            Point3::new(0.0, 0.0, 3000.0),
            Point3::new(3000.0, 1500.0, 3000.0),
            Point3::new(6000.0, 0.0, 3000.0),
        )
        .expect("arc");
        let mut b = beam(Curve::Arc(arc));
        b.z_justification = ZJustification::Center;
        let g = body(&b).expect("body");
        assert!(g.is_closed());
        g.validate_solid().expect("solid");
        let exact = 300.0 * 600.0 * arc.length();
        assert!(
            (g.volume() - exact).abs() < exact * 5e-3,
            "{} vs {exact}",
            g.volume()
        );
    }

    #[test]
    fn tilted_arc_beam_is_a_valid_solid() {
        // An arc rising 1 m: the upright section twists between stations,
        // so side quads split into planar triangles.
        let arc = Arc::from_three_points(
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(3000.0, 2000.0, 500.0),
            Point3::new(6000.0, 0.0, 1000.0),
        )
        .expect("arc");
        let mut b = beam(Curve::Arc(arc));
        b.rotation = Angle::from_rad(0.1);
        // Centred on the curve, so the volume is area × curve length
        // (Pappus); a hanging section would sweep a longer or shorter path.
        b.z_justification = ZJustification::Center;
        let g = body(&b).expect("body");
        g.validate().expect("valid");
        g.validate_solid().expect("solid");
        let exact = 300.0 * 600.0 * arc.length();
        assert!(
            (g.volume() - exact).abs() < exact * 1e-2,
            "{} vs {exact}",
            g.volume()
        );
    }

    #[test]
    fn degenerate_beams_fail_with_their_codes() {
        let up = beam(line(Point3::ORIGIN, Point3::new(0.0, 0.0, 3000.0)));
        assert_eq!(body(&up).unwrap_err().code, "ferro.beam.curve_unsupported");
        let circle = Arc::circle(Plane::XY, 2000.0).expect("circle");
        assert_eq!(
            body(&beam(Curve::Arc(circle))).unwrap_err().code,
            "ferro.beam.curve_unsupported"
        );
    }

    #[test]
    fn tolerance_edges_and_five_km() {
        for d in [0.005, 0.01, 0.02] {
            let ok = beam(line(Point3::ORIGIN, Point3::new(0.5 + d, 0.0, 0.0)));
            assert!(body(&ok).is_ok(), "{d}");
        }
        // A line under 0.5 mm cannot be built at all (`ferro.geom.short_curve`).
        assert!(Line::from_points(Point3::ORIGIN, Point3::new(0.495, 0.0, 0.0)).is_err());
        // Nearly vertical (0.01 mm run over 3 m) still has an upright frame.
        let steep = beam(line(Point3::ORIGIN, Point3::new(0.01, 0.0, 3000.0)));
        assert!(body(&steep).is_ok());
        let far = beam(line(
            Point3::new(5.0e6, 5.0e6, 0.0),
            Point3::new(5.0e6 + 6000.0, 5.0e6, 0.0),
        ));
        let g = body(&far).expect("body");
        assert!((g.volume() - 300.0 * 600.0 * 6000.0).abs() < 1.0);
    }
}
