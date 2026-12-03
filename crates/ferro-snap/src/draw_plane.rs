//! The draw plane of a pick (ADR 0012 §3): worked out again for every
//! cursor move by the first rule that applies, plus the plane fit of
//! Planar mode. Pure; lengths in mm.

use crate::Ray;
use ferro_core::geom::Plane;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::{Point3, UnitVec3, Vec3};

/// Where a method's cursor point lies before Planar mode fixes a plane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaneRule {
    /// The set work plane, else the active level (Revit-classic).
    WorkPlane,
    /// Horizontal through the last pick (the active level before one).
    Horizontal,
    /// Vertical through the first two picks, or through the first pick
    /// facing the cursor ray.
    Vertical,
    /// Faces and axes first, else horizontal through the last pick.
    Inferred,
}

/// Which rule of ADR 0012 §3 gave the plane (1-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaneSource {
    Planar,
    ShiftFace,
    WorkPlane,
    Face,
    Axis,
    Default,
}

impl PlaneSource {
    /// Whether a snapped point is projected onto the plane (rules 1-3).
    pub fn projects(self) -> bool {
        matches!(
            self,
            PlaneSource::Planar | PlaneSource::ShiftFace | PlaneSource::WorkPlane
        )
    }
}

/// What the rules look at.
#[derive(Debug, Clone, Copy)]
pub struct PlaneInput<'a> {
    /// Rule 1: the fixed plane of Planar mode.
    pub planar: Option<Plane>,
    /// Rule 2: the face plane under the cursor while Shift is held.
    pub shift_face: Option<Plane>,
    /// Rule 3: the method's rule.
    pub rule: PlaneRule,
    /// The set work plane, else the active level plane.
    pub work_plane: Plane,
    /// The active level's elevation (mm): the horizontal plane before a
    /// pick when no other rule applies.
    pub level_z: f64,
    /// Rule 4: the face plane under the cursor.
    pub face: Option<Plane>,
    /// The picks so far.
    pub picks: &'a [Point3],
    /// Rule 5: a locked or inferred axis direction.
    pub axis: Option<UnitVec3>,
    /// The cursor ray (rule 6, `Vertical` with one pick).
    pub ray: Ray,
}

/// The draw plane for the next pick and the rule that gave it.
pub fn infer(i: &PlaneInput) -> (Plane, PlaneSource) {
    if let Some(p) = i.planar {
        return (p, PlaneSource::Planar);
    }
    if let Some(p) = i.shift_face {
        return (p, PlaneSource::ShiftFace);
    }
    if i.rule == PlaneRule::WorkPlane {
        return (i.work_plane, PlaneSource::WorkPlane);
    }
    if let Some(f) = i.face {
        if i.picks
            .iter()
            .all(|p| f.signed_distance_to(*p).abs() <= VERTEX_TOL)
        {
            return (f, PlaneSource::Face);
        }
    }
    if let ([.., a, b], Some(axis)) = (i.picks, i.axis) {
        if let Some(n) = (*b - *a).cross(axis.as_vec()).normalize() {
            return (Plane::from_origin_normal(*b, n), PlaneSource::Axis);
        }
    }
    let horizontal_last = || Plane::horizontal(i.picks.last().map(|p| p.z).unwrap_or(i.level_z));
    let plane = match i.rule {
        PlaneRule::Vertical => vertical(i.picks, &i.ray).unwrap_or_else(horizontal_last),
        _ => horizontal_last(),
    };
    (plane, PlaneSource::Default)
}

/// The vertical plane through the first two picks (their plan line), or
/// through the first pick facing the ray. `None` without picks, or when
/// both the plan line and the ray's plan direction vanish (plan view).
pub fn vertical(picks: &[Point3], ray: &Ray) -> Option<Plane> {
    let first = *picks.first()?;
    let flat = |v: Vec3| Vec3::new(v.x, v.y, 0.0);
    if let [a, b, ..] = picks {
        if let Some(d) = flat(*b - *a).normalize() {
            return Plane::from_frame(*a, d.as_vec(), Vec3::Z).ok();
        }
    }
    let r = flat(ray.dir.as_vec()).normalize()?;
    let u = Vec3::Z.cross(r.as_vec());
    Plane::from_frame(first, u, Vec3::Z).ok()
}

/// The plane of Planar mode: through the first two picks and the first
/// later pick more than `VERTEX_TOL` off their line. `None` while the
/// picks are collinear or fewer than 3.
pub fn planar_plane(picks: &[Point3]) -> Option<Plane> {
    let (a, b) = (*picks.first()?, *picks.get(1)?);
    let ab = (b - a).normalize()?.as_vec();
    picks[2..].iter().find_map(|c| {
        let ac = *c - a;
        let off = (ac - ab * ac.dot(ab)).length();
        if off <= VERTEX_TOL {
            return None;
        }
        Plane::from_frame(a, ab, ac).ok()
    })
}

/// `true` when every point lies on `plane` within `VERTEX_TOL`.
pub fn all_on(plane: &Plane, pts: &[Point3]) -> bool {
    pts.iter()
        .all(|p| plane.signed_distance_to(*p).abs() <= VERTEX_TOL)
}

/// Where `ray` meets `plane` in front of its origin. `None` when the ray
/// runs along the plane or away from it.
pub fn ray_hit(ray: &Ray, plane: &Plane) -> Option<Point3> {
    let n = plane.normal().as_vec();
    let den = ray.dir.as_vec().dot(n);
    if den.abs() <= 1e-12 {
        return None;
    }
    let t = (plane.origin() - ray.origin).dot(n) / den;
    (t > 0.0).then(|| ray.at(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ray_down(x: f64, y: f64) -> Ray {
        Ray {
            origin: Point3::new(x, y, 10_000.0),
            dir: -UnitVec3::Z,
        }
    }
    fn input<'a>(rule: PlaneRule, picks: &'a [Point3]) -> PlaneInput<'a> {
        PlaneInput {
            planar: None,
            shift_face: None,
            rule,
            work_plane: Plane::horizontal(0.0),
            level_z: 0.0,
            face: None,
            picks,
            axis: None,
            ray: ray_down(0.0, 0.0),
        }
    }

    #[test]
    fn rules_apply_in_order() {
        let picks = [Point3::new(0.0, 0.0, 3000.0)];
        let wall = Plane::from_origin_normal(Point3::new(0.0, 0.0, 0.0), UnitVec3::X);
        let mut i = input(PlaneRule::Horizontal, &picks);
        assert_eq!(infer(&i).1, PlaneSource::Default);
        assert!(
            (infer(&i).0.origin().z - 3000.0).abs() < 1e-9,
            "through the last pick"
        );
        i.face = Some(wall);
        assert_eq!(infer(&i).1, PlaneSource::Face, "the face holds the pick");
        i.rule = PlaneRule::WorkPlane;
        assert_eq!(infer(&i).1, PlaneSource::WorkPlane);
        i.shift_face = Some(wall);
        assert_eq!(infer(&i).1, PlaneSource::ShiftFace);
        i.planar = Some(Plane::horizontal(5.0));
        assert_eq!(infer(&i).1, PlaneSource::Planar);
        assert!(PlaneSource::Planar.projects() && !PlaneSource::Face.projects());
    }

    #[test]
    fn a_face_off_the_picks_is_ignored_and_an_axis_spans_a_plane() {
        let picks = [Point3::new(0.0, 0.0, 0.0), Point3::new(1000.0, 0.0, 0.0)];
        let mut i = input(PlaneRule::Inferred, &picks);
        i.face = Some(Plane::from_origin_normal(
            Point3::new(500.0, 0.0, 0.0),
            UnitVec3::X,
        ));
        assert_eq!(infer(&i).1, PlaneSource::Default);
        i.axis = Some(UnitVec3::Z);
        let (p, s) = infer(&i);
        assert_eq!(s, PlaneSource::Axis);
        assert!(p.normal().as_vec().y.abs() > 1.0 - 1e-12, "plane x-z");
        // An axis along the two picks spans nothing: the default applies.
        i.axis = Some(UnitVec3::X);
        assert_eq!(infer(&i).1, PlaneSource::Default);
    }

    #[test]
    fn vertical_through_two_picks_or_facing_the_ray() {
        let picks = [Point3::new(0.0, 0.0, 0.0), Point3::new(0.0, 1000.0, 0.0)];
        let p = vertical(&picks, &ray_down(0.0, 0.0)).unwrap();
        assert!(p.normal().as_vec().x.abs() > 1.0 - 1e-12);
        // One pick: the plane faces the ray's plan direction.
        let ray = Ray {
            origin: Point3::new(0.0, -5000.0, 1000.0),
            dir: Vec3::new(0.0, 1.0, -0.2).normalize().unwrap(),
        };
        let p = vertical(&picks[..1], &ray).unwrap();
        assert!(p.normal().as_vec().y.abs() > 1.0 - 1e-12);
        // Straight down with one pick: no vertical plane (plan view).
        assert!(vertical(&picks[..1], &ray_down(0.0, 0.0)).is_none());
        let i = input(PlaneRule::Vertical, &picks[..1]);
        assert!(infer(&i).0.normal().as_vec().z.abs() > 1.0 - 1e-12);
    }

    #[test]
    fn planar_mode_needs_three_points_off_the_line() {
        let a = Point3::new(0.0, 0.0, 0.0);
        let b = Point3::new(1000.0, 0.0, 0.0);
        assert!(planar_plane(&[a, b]).is_none());
        let near = Point3::new(500.0, VERTEX_TOL * 0.5, 0.0);
        assert!(
            planar_plane(&[a, b, near]).is_none(),
            "within the tolerance"
        );
        let off = Point3::new(500.0, VERTEX_TOL * 2.0, 0.0);
        assert!(planar_plane(&[a, b, off]).is_some());
        // A plane tilted 30° about the x axis holds a point 5 km out.
        let t = 30f64.to_radians();
        let c = Point3::new(0.0, 1000.0 * t.cos(), 1000.0 * t.sin());
        let p = planar_plane(&[a, b, c]).unwrap();
        let far = Point3::new(5.0e6, 2000.0 * t.cos(), 2000.0 * t.sin());
        assert!(all_on(&p, &[far]));
        assert!(!all_on(&p, &[Point3::new(0.0, 0.0, 1.0)]));
        assert!(
            planar_plane(&[a, a, off]).is_none(),
            "coincident first picks"
        );
    }

    #[test]
    fn rays_hit_planes_in_front_only() {
        let p = Plane::horizontal(3000.0);
        let hit = ray_hit(&ray_down(10.0, 20.0), &p).unwrap();
        assert!((hit.z - 3000.0).abs() < 1e-9 && (hit.x - 10.0).abs() < 1e-9);
        assert!(ray_hit(&ray_down(0.0, 0.0), &Plane::horizontal(20_000.0)).is_none());
        let along = Ray {
            origin: Point3::new(0.0, 0.0, 3000.0),
            dir: UnitVec3::X,
        };
        assert!(ray_hit(&along, &p).is_none());
    }
}
