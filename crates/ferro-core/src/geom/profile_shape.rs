//! Built-in parametric section shapes of profile types (ADR 0015 §1): the
//! cross-section of columns, beams and footings.

use super::{Arc, Curve, CurveLoop, GeomError, Plane, Profile};
use crate::math::{tol, Length, Point2, Point3};
use serde::{Deserialize, Serialize};
use std::fmt;

/// A cross-section in its own frame: `u` across (width `b` / `w`), `v` up
/// (depth `h` / `d`), origin at the centre of the bounding box. Lengths in
/// mm. Stable tags: `rectangle`, `circle`, `i`, `l`, `t`, `c`, `box`,
/// `pipe`, `custom`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum ProfileShape {
    /// Solid rectangle `w` (u) by `d` (v).
    Rectangle { w: Length, d: Length },
    /// Solid circle of diameter `d`.
    Circle { d: Length },
    /// I or H section: depth `h`, flange width `b`, web `tw`, flanges `tf`.
    I {
        h: Length,
        b: Length,
        tw: Length,
        tf: Length,
    },
    /// Angle: leg `h` up, leg `b` across, thickness `t`.
    L { h: Length, b: Length, t: Length },
    /// Tee: depth `h`, flange `b` on top, stem and flange thickness `t`.
    T { h: Length, b: Length, t: Length },
    /// Channel open towards +u: depth `h`, flanges `b`, thickness `t`.
    C { h: Length, b: Length, t: Length },
    /// Rectangular hollow section `b` by `h`, wall `t`.
    Box { h: Length, b: Length, t: Length },
    /// Circular hollow section: outside diameter `d`, wall `t`.
    Pipe { d: Length, t: Length },
    /// Any outline and holes, in section coordinates (mm).
    Custom {
        outer: Vec<Point2>,
        #[serde(default)]
        holes: Vec<Vec<Point2>>,
    },
}

/// Why a [`ProfileShape`] cannot be built: the `ferro.geom.*` code of
/// `kind` plus a message naming the dimension.
#[derive(Debug, Clone, PartialEq)]
pub struct ProfileShapeError {
    pub kind: GeomError,
    pub message: String,
}

impl ProfileShapeError {
    fn new(kind: GeomError, message: impl Into<String>) -> Self {
        ProfileShapeError {
            kind,
            message: message.into(),
        }
    }

    /// Stable failure code (`ferro.geom.degenerate`, `ferro.geom.invalid_profile`, ...).
    pub fn code(&self) -> &'static str {
        self.kind.code()
    }
}

impl fmt::Display for ProfileShapeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for ProfileShapeError {}

/// `x` is a usable size: finite and at least `SHORT_CURVE_TOL`.
fn usable(x: f64) -> bool {
    x.is_finite() && x + tol::PARAM_TOL >= tol::SHORT_CURVE_TOL
}

fn size(name: &str, x: Length) -> Result<f64, ProfileShapeError> {
    if usable(x.mm()) {
        Ok(x.mm())
    } else {
        Err(ProfileShapeError::new(
            GeomError::Degenerate,
            format!("profile {name} must be at least 0.5 mm"),
        ))
    }
}

fn rest(what: &str, x: f64) -> Result<(), ProfileShapeError> {
    if usable(x) {
        Ok(())
    } else {
        Err(ProfileShapeError::new(
            GeomError::InvalidProfile,
            format!("profile walls leave no {what} (at least 0.5 mm)"),
        ))
    }
}

/// Section outline and holes as polygons, or circles by radius.
enum Section {
    Polygons(Vec<Point2>, Vec<Vec<Point2>>),
    Circles(f64, Option<f64>),
}

impl ProfileShape {
    /// Stable shape tag, as in files.
    pub fn name(&self) -> &'static str {
        match self {
            ProfileShape::Rectangle { .. } => "rectangle",
            ProfileShape::Circle { .. } => "circle",
            ProfileShape::I { .. } => "i",
            ProfileShape::L { .. } => "l",
            ProfileShape::T { .. } => "t",
            ProfileShape::C { .. } => "c",
            ProfileShape::Box { .. } => "box",
            ProfileShape::Pipe { .. } => "pipe",
            ProfileShape::Custom { .. } => "custom",
        }
    }

    /// Bounding size `(width along u, depth along v)` in mm.
    pub fn extent(&self) -> (f64, f64) {
        match self {
            ProfileShape::Rectangle { w, d } => (w.mm(), d.mm()),
            ProfileShape::Circle { d } | ProfileShape::Pipe { d, .. } => (d.mm(), d.mm()),
            ProfileShape::I { h, b, .. }
            | ProfileShape::L { h, b, .. }
            | ProfileShape::T { h, b, .. }
            | ProfileShape::C { h, b, .. }
            | ProfileShape::Box { h, b, .. } => (b.mm(), h.mm()),
            ProfileShape::Custom { outer, .. } => {
                let (mut lo, mut hi) = (
                    Point2::new(f64::INFINITY, f64::INFINITY),
                    Point2::new(f64::NEG_INFINITY, f64::NEG_INFINITY),
                );
                for p in outer {
                    lo = Point2::new(lo.x.min(p.x), lo.y.min(p.y));
                    hi = Point2::new(hi.x.max(p.x), hi.y.max(p.y));
                }
                if outer.is_empty() {
                    (0.0, 0.0)
                } else {
                    (hi.x - lo.x, hi.y - lo.y)
                }
            }
        }
    }

    /// Check every dimension. Fails with `ferro.geom.degenerate` (a size
    /// below 0.5 mm, e.g. a zero flange) or `ferro.geom.invalid_profile`
    /// (walls that leave no web, opening or bore).
    pub fn validate(&self) -> Result<(), ProfileShapeError> {
        self.section().map(|_| ())
    }

    fn section(&self) -> Result<Section, ProfileShapeError> {
        let p = Point2::new;
        let rect = |w: f64, d: f64| {
            vec![
                p(-w / 2.0, -d / 2.0),
                p(w / 2.0, -d / 2.0),
                p(w / 2.0, d / 2.0),
                p(-w / 2.0, d / 2.0),
            ]
        };
        Ok(match self {
            ProfileShape::Rectangle { w, d } => {
                Section::Polygons(rect(size("width", *w)?, size("depth", *d)?), vec![])
            }
            ProfileShape::Circle { d } => Section::Circles(size("diameter", *d)? / 2.0, None),
            ProfileShape::I { h, b, tw, tf } => {
                let (h, b) = (size("depth", *h)?, size("width", *b)?);
                let (tw, tf) = (size("web", *tw)?, size("flange", *tf)?);
                rest("flange outstand", (b - tw) / 2.0)?;
                rest("web height", h - 2.0 * tf)?;
                let (x, y, w, f) = (b / 2.0, h / 2.0, tw / 2.0, tf);
                Section::Polygons(
                    vec![
                        p(-x, -y),
                        p(x, -y),
                        p(x, -y + f),
                        p(w, -y + f),
                        p(w, y - f),
                        p(x, y - f),
                        p(x, y),
                        p(-x, y),
                        p(-x, y - f),
                        p(-w, y - f),
                        p(-w, -y + f),
                        p(-x, -y + f),
                    ],
                    vec![],
                )
            }
            ProfileShape::L { h, b, t } => {
                let (h, b, t) = (
                    size("depth", *h)?,
                    size("width", *b)?,
                    size("thickness", *t)?,
                );
                rest("horizontal leg", b - t)?;
                rest("vertical leg", h - t)?;
                let (x, y) = (-b / 2.0, -h / 2.0);
                Section::Polygons(
                    vec![
                        p(x, y),
                        p(x + b, y),
                        p(x + b, y + t),
                        p(x + t, y + t),
                        p(x + t, y + h),
                        p(x, y + h),
                    ],
                    vec![],
                )
            }
            ProfileShape::T { h, b, t } => {
                let (h, b, t) = (
                    size("depth", *h)?,
                    size("width", *b)?,
                    size("thickness", *t)?,
                );
                rest("flange outstand", (b - t) / 2.0)?;
                rest("stem", h - t)?;
                let (x, y, s) = (b / 2.0, h / 2.0, t / 2.0);
                Section::Polygons(
                    vec![
                        p(-s, -y),
                        p(s, -y),
                        p(s, y - t),
                        p(x, y - t),
                        p(x, y),
                        p(-x, y),
                        p(-x, y - t),
                        p(-s, y - t),
                    ],
                    vec![],
                )
            }
            ProfileShape::C { h, b, t } => {
                let (h, b, t) = (
                    size("depth", *h)?,
                    size("width", *b)?,
                    size("thickness", *t)?,
                );
                rest("flange outstand", b - t)?;
                rest("web height", h - 2.0 * t)?;
                let (x, y) = (-b / 2.0, -h / 2.0);
                Section::Polygons(
                    vec![
                        p(x, y),
                        p(x + b, y),
                        p(x + b, y + t),
                        p(x + t, y + t),
                        p(x + t, y + h - t),
                        p(x + b, y + h - t),
                        p(x + b, y + h),
                        p(x, y + h),
                    ],
                    vec![],
                )
            }
            ProfileShape::Box { h, b, t } => {
                let (h, b, t) = (
                    size("depth", *h)?,
                    size("width", *b)?,
                    size("thickness", *t)?,
                );
                rest("opening width", b - 2.0 * t)?;
                rest("opening height", h - 2.0 * t)?;
                Section::Polygons(rect(b, h), vec![rect(b - 2.0 * t, h - 2.0 * t)])
            }
            ProfileShape::Pipe { d, t } => {
                let (d, t) = (size("diameter", *d)?, size("thickness", *t)?);
                rest("bore", d - 2.0 * t)?;
                Section::Circles(d / 2.0, Some(d / 2.0 - t))
            }
            ProfileShape::Custom { outer, holes } => {
                let finite = outer
                    .iter()
                    .chain(holes.iter().flatten())
                    .all(|q| q.x.is_finite() && q.y.is_finite());
                if outer.len() < 3 || !finite || holes.iter().any(|h| h.len() < 3) {
                    return Err(ProfileShapeError::new(
                        GeomError::Degenerate,
                        "a custom profile needs loops of at least 3 finite points",
                    ));
                }
                Section::Polygons(outer.clone(), holes.clone())
            }
        })
    }

    /// The section reflected across its v axis (u → −u; a mirrored column
    /// or beam, ADR 0017 §1.6). Shapes symmetric about v come back
    /// unchanged; `l`, `c` and `custom` come back as a `custom` outline
    /// with its winding kept. Fails as [`ProfileShape::validate`].
    pub fn mirrored_u(&self) -> Result<ProfileShape, ProfileShapeError> {
        if !matches!(
            self,
            ProfileShape::L { .. } | ProfileShape::C { .. } | ProfileShape::Custom { .. }
        ) {
            self.validate()?;
            return Ok(self.clone());
        }
        let flip = |l: &Vec<Point2>| -> Vec<Point2> {
            l.iter().rev().map(|q| Point2::new(-q.x, q.y)).collect()
        };
        Ok(match self.section()? {
            Section::Polygons(o, hs) => ProfileShape::Custom {
                outer: flip(&o),
                holes: hs.iter().map(flip).collect(),
            },
            Section::Circles(..) => self.clone(),
        })
    }

    /// The section on `plane`: `u` along the plane X axis, `v` along its Y
    /// axis, the section origin at the plane origin. Outer loop
    /// counter-clockwise about the plane normal. Fails as
    /// [`ProfileShape::validate`], or with the `ferro.geom.*` code of an
    /// invalid custom outline (self-intersecting, holes outside).
    pub fn profile(&self, plane: &Plane) -> Result<Profile, ProfileShapeError> {
        let geo = |kind: GeomError| {
            let message = kind.to_string();
            ProfileShapeError { kind, message }
        };
        let world =
            |pts: &[Point2]| -> Vec<Point3> { pts.iter().map(|q| plane.to_world(*q)).collect() };
        let circle = |r: f64| -> Result<CurveLoop, ProfileShapeError> {
            let c = Arc::circle(*plane, r).map_err(geo)?;
            CurveLoop::from_curves(vec![Curve::Arc(c)]).map_err(geo)
        };
        let (outer, holes) = match self.section()? {
            Section::Polygons(o, hs) => (
                CurveLoop::from_polygon(&world(&o)).map_err(geo)?,
                hs.iter()
                    .map(|h| CurveLoop::from_polygon(&world(h)).map_err(geo))
                    .collect::<Result<Vec<_>, _>>()?,
            ),
            Section::Circles(r, inner) => (
                circle(r)?,
                inner.map(circle).transpose()?.into_iter().collect(),
            ),
        };
        Profile::from_loops(*plane, outer, holes).map_err(geo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    fn mm(x: f64) -> Length {
        Length::from_mm(x)
    }

    fn area(s: &ProfileShape) -> f64 {
        s.profile(&Plane::XY).expect("valid").area()
    }

    fn all_shapes() -> Vec<ProfileShape> {
        vec![
            ProfileShape::Rectangle {
                w: mm(300.0),
                d: mm(600.0),
            },
            ProfileShape::Circle { d: mm(400.0) },
            ProfileShape::I {
                h: mm(300.0),
                b: mm(150.0),
                tw: mm(7.0),
                tf: mm(10.0),
            },
            ProfileShape::L {
                h: mm(100.0),
                b: mm(80.0),
                t: mm(8.0),
            },
            ProfileShape::T {
                h: mm(120.0),
                b: mm(100.0),
                t: mm(10.0),
            },
            ProfileShape::C {
                h: mm(200.0),
                b: mm(75.0),
                t: mm(8.0),
            },
            ProfileShape::Box {
                h: mm(200.0),
                b: mm(100.0),
                t: mm(5.0),
            },
            ProfileShape::Pipe {
                d: mm(168.3),
                t: mm(6.3),
            },
            ProfileShape::Custom {
                outer: vec![
                    Point2::new(0.0, 0.0),
                    Point2::new(200.0, 0.0),
                    Point2::new(100.0, 150.0),
                ],
                holes: vec![],
            },
        ]
    }

    #[test]
    fn every_shape_builds_with_its_area_and_tag() {
        let expect = [
            300.0 * 600.0,
            std::f64::consts::PI * 200.0 * 200.0,
            2.0 * 150.0 * 10.0 + 7.0 * 280.0,
            100.0 * 8.0 + 72.0 * 8.0,
            100.0 * 10.0 + 110.0 * 10.0,
            2.0 * 75.0 * 8.0 + 8.0 * 184.0,
            200.0 * 100.0 - 190.0 * 90.0,
            std::f64::consts::PI * (84.15f64.powi(2) - 77.85f64.powi(2)),
            200.0 * 150.0 / 2.0,
        ];
        for (s, a) in all_shapes().iter().zip(expect) {
            let got = area(s);
            // Circles are faceted: within 0.5 % of the exact area.
            assert!((got - a).abs() <= a * 5e-3, "{}: {got} vs {a}", s.name());
            assert!(s.validate().is_ok());
        }
        let tags: Vec<&str> = all_shapes().iter().map(|s| s.name()).collect();
        assert_eq!(
            tags,
            [
                "rectangle",
                "circle",
                "i",
                "l",
                "t",
                "c",
                "box",
                "pipe",
                "custom"
            ]
        );
    }

    #[test]
    fn shapes_are_centred_and_follow_the_plane() {
        let s = ProfileShape::Rectangle {
            w: mm(300.0),
            d: mm(600.0),
        };
        let plane =
            Plane::from_frame(Point3::new(1000.0, 0.0, 0.0), Vec3::Y, Vec3::Z).expect("frame");
        let pr = s.profile(&plane).expect("valid");
        let pts = pr.outer().polygon();
        assert!(
            pts.iter().all(|q| (q.x - 1000.0).abs() < 1e-9),
            "on the plane x = 1000"
        );
        let ys: Vec<f64> = pts.iter().map(|q| q.y).collect();
        let zs: Vec<f64> = pts.iter().map(|q| q.z).collect();
        let span = |v: &[f64]| {
            v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min)
        };
        assert!((span(&ys) - 300.0).abs() < 1e-9 && (span(&zs) - 600.0).abs() < 1e-9);
        assert_eq!(s.extent(), (300.0, 600.0));
        let l = ProfileShape::L {
            h: mm(100.0),
            b: mm(80.0),
            t: mm(8.0),
        };
        assert_eq!(l.extent(), (80.0, 100.0));
        let bb = l.profile(&Plane::XY).expect("valid").outer().polygon();
        let minx = bb.iter().map(|q| q.x).fold(f64::MAX, f64::min);
        assert!((minx + 40.0).abs() < 1e-9, "bounding box centred");
    }

    #[test]
    fn degenerate_shapes_fail_with_their_codes() {
        let zero_flange = ProfileShape::I {
            h: mm(300.0),
            b: mm(150.0),
            tw: mm(7.0),
            tf: mm(0.0),
        };
        assert_eq!(
            zero_flange.validate().unwrap_err().code(),
            "ferro.geom.degenerate"
        );
        let web_too_wide = ProfileShape::I {
            h: mm(300.0),
            b: mm(150.0),
            tw: mm(150.0),
            tf: mm(10.0),
        };
        assert_eq!(
            web_too_wide.validate().unwrap_err().code(),
            "ferro.geom.invalid_profile"
        );
        let flanges_meet = ProfileShape::I {
            h: mm(20.0),
            b: mm(150.0),
            tw: mm(7.0),
            tf: mm(10.0),
        };
        assert_eq!(
            flanges_meet.validate().unwrap_err().code(),
            "ferro.geom.invalid_profile"
        );
        let solid_box = ProfileShape::Box {
            h: mm(200.0),
            b: mm(100.0),
            t: mm(50.0),
        };
        assert_eq!(
            solid_box.validate().unwrap_err().code(),
            "ferro.geom.invalid_profile"
        );
        let solid_pipe = ProfileShape::Pipe {
            d: mm(100.0),
            t: mm(50.0),
        };
        assert_eq!(
            solid_pipe.validate().unwrap_err().code(),
            "ferro.geom.invalid_profile"
        );
        let negative = ProfileShape::Rectangle {
            w: mm(-300.0),
            d: mm(600.0),
        };
        assert_eq!(
            negative.validate().unwrap_err().code(),
            "ferro.geom.degenerate"
        );
        let nan = ProfileShape::Circle { d: mm(f64::NAN) };
        assert_eq!(nan.validate().unwrap_err().code(), "ferro.geom.degenerate");
        for s in [
            ProfileShape::L {
                h: mm(8.0),
                b: mm(80.0),
                t: mm(8.0),
            },
            ProfileShape::T {
                h: mm(120.0),
                b: mm(10.0),
                t: mm(10.0),
            },
            ProfileShape::C {
                h: mm(16.0),
                b: mm(75.0),
                t: mm(8.0),
            },
        ] {
            assert_eq!(
                s.validate().unwrap_err().code(),
                "ferro.geom.invalid_profile",
                "{}",
                s.name()
            );
        }
        let line = ProfileShape::Custom {
            outer: vec![
                Point2::new(0.0, 0.0),
                Point2::new(1.0, 0.0),
                Point2::new(2.0, 0.0),
            ],
            holes: vec![],
        };
        assert_eq!(
            line.profile(&Plane::XY).unwrap_err().code(),
            "ferro.geom.degenerate"
        );
        let bow_tie = ProfileShape::Custom {
            outer: vec![
                Point2::new(0.0, 0.0),
                Point2::new(100.0, 100.0),
                Point2::new(100.0, 0.0),
                Point2::new(0.0, 100.0),
            ],
            holes: vec![],
        };
        assert_eq!(
            bow_tie.profile(&Plane::XY).unwrap_err().code(),
            "ferro.geom.self_intersecting_profile"
        );
        let two = ProfileShape::Custom {
            outer: vec![Point2::new(0.0, 0.0), Point2::new(1.0, 0.0)],
            holes: vec![],
        };
        assert_eq!(two.validate().unwrap_err().code(), "ferro.geom.degenerate");
    }

    #[test]
    fn tolerance_edges_around_the_short_curve_limit() {
        // 0.5 mm is the smallest size; 0.005 / 0.01 / 0.02 mm below fails,
        // at or above passes.
        for d in [0.005, 0.01, 0.02] {
            let small = ProfileShape::Rectangle {
                w: mm(0.5 - d),
                d: mm(100.0),
            };
            assert!(small.validate().is_err(), "{d}");
            let ok = ProfileShape::Rectangle {
                w: mm(0.5 + d),
                d: mm(100.0),
            };
            assert!(ok.profile(&Plane::XY).is_ok(), "{d}");
            // The opening of a box: b - 2t around 0.5 mm.
            let thin = ProfileShape::Box {
                h: mm(200.0),
                b: mm(100.0),
                t: mm((100.0 - 0.5 + d) / 2.0),
            };
            assert_eq!(
                thin.validate().unwrap_err().code(),
                "ferro.geom.invalid_profile",
                "{d}"
            );
            let open = ProfileShape::Box {
                h: mm(200.0),
                b: mm(100.0),
                t: mm((100.0 - 0.5 - d) / 2.0),
            };
            assert!(open.profile(&Plane::XY).is_ok(), "{d}");
        }
        let exact = ProfileShape::Rectangle {
            w: mm(0.5),
            d: mm(0.5),
        };
        assert!(exact.profile(&Plane::XY).is_ok());
    }

    #[test]
    fn far_from_the_origin_and_tilted_planes_keep_the_shape() {
        let s = ProfileShape::I {
            h: mm(300.0),
            b: mm(150.0),
            tw: mm(7.0),
            tf: mm(10.0),
        };
        let near = area(&s);
        let far = Plane::from_frame(
            Point3::new(5.0e6, 5.0e6, 0.0),
            Vec3::X,
            Vec3::new(0.0, 1.0, 1.0),
        )
        .expect("frame");
        let a = s.profile(&far).expect("valid").area();
        assert!(
            (a - near).abs() < 1e-3,
            "5 km away, 45° tilt: {a} vs {near}"
        );
    }

    #[test]
    fn serde_tags_are_stable() {
        let s = ProfileShape::I {
            h: mm(300.0),
            b: mm(150.0),
            tw: mm(7.0),
            tf: mm(10.0),
        };
        let j = serde_json::to_value(&s).expect("json");
        assert_eq!(
            j,
            serde_json::json!({"shape": "i", "h": 300.0, "b": 150.0, "tw": 7.0, "tf": 10.0})
        );
        let back: ProfileShape = serde_json::from_value(j).expect("back");
        assert_eq!(back, s);
        let c: ProfileShape = serde_json::from_value(serde_json::json!({"shape": "custom", "outer": [{"x":0,"y":0},{"x":1,"y":0},{"x":0,"y":1}]})).expect("custom");
        assert!(matches!(c, ProfileShape::Custom { ref holes, .. } if holes.is_empty()));
    }
}
