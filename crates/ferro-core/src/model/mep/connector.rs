//! Connectors (ADR 0019 §3): the points where a flow, a cable or a duct
//! enters or leaves an MEP element. Connectors are derived at regeneration
//! and never saved; only their indices are stored, in `connect` rows.

use super::system::SystemClassification;
use crate::math::{tol, Point3, UnitVec3, Vec3};
use serde::{Deserialize, Serialize};

/// What runs through a connector (Revit `Domain`). Stable strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorDomain {
    Piping,
    Duct,
    Electrical,
    CableTray,
    Conduit,
}

impl ConnectorDomain {
    /// Stable snake_case name.
    pub fn name(self) -> &'static str {
        match self {
            ConnectorDomain::Piping => "piping",
            ConnectorDomain::Duct => "duct",
            ConnectorDomain::Electrical => "electrical",
            ConnectorDomain::CableTray => "cable_tray",
            ConnectorDomain::Conduit => "conduit",
        }
    }

    /// `true` for domains that carry a flow and a system (piping, duct).
    pub fn has_flow(self) -> bool {
        matches!(self, ConnectorDomain::Piping | ConnectorDomain::Duct)
    }
}

/// Section of a connector (mm). `none` connects only to `none`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum ConnectorShape {
    Round { diameter: f64 },
    Rectangular { width: f64, height: f64 },
    Oval { width: f64, height: f64 },
    None,
}

impl ConnectorShape {
    /// Stable shape name: `round`, `rectangular`, `oval`, `none`.
    pub fn name(&self) -> &'static str {
        match self {
            ConnectorShape::Round { .. } => "round",
            ConnectorShape::Rectangular { .. } => "rectangular",
            ConnectorShape::Oval { .. } => "oval",
            ConnectorShape::None => "none",
        }
    }

    /// The governing size (mm): the diameter, else the larger side.
    pub fn nominal(&self) -> f64 {
        match self {
            ConnectorShape::Round { diameter } => *diameter,
            ConnectorShape::Rectangular { width, height }
            | ConnectorShape::Oval { width, height } => width.max(*height),
            ConnectorShape::None => 0.0,
        }
    }
}

/// Flow through a connector, seen from its element (Revit
/// `FlowDirectionType`). Cable carriers and electrical connectors are
/// `bidirectional`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FlowDirection {
    In,
    Out,
    #[default]
    Bidirectional,
}

/// A connection point of an MEP element (Revit `Connector`, IFC
/// `IfcDistributionPort`), in model coordinates (mm).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Connector {
    /// Stable within its owner: definition order in a family, 0 = start /
    /// 1 = end on an MEP curve.
    pub index: u32,
    /// Family connectors only: unique name, used to match on reload.
    pub name: Option<String>,
    pub domain: ConnectorDomain,
    pub shape: ConnectorShape,
    pub origin: Point3,
    /// Points out of the element, into what it connects to.
    pub direction: UnitVec3,
    /// Rectangular and oval only: the height axis.
    pub up: Option<UnitVec3>,
    pub flow: FlowDirection,
    /// Fixed by the family (a WC's sanitary outlet); `None` takes the
    /// system's.
    pub classification: Option<SystemClassification>,
}

/// Why two connectors cannot connect (`ferro.mep.cannot_connect`), with
/// the failing rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CannotConnect(pub String);

/// `true` when the two sizes match within `VERTEX_TOL`; rectangular and oval
/// sections also match with width and height swapped when `swapped`.
fn same_size(a: &ConnectorShape, b: &ConnectorShape, swapped: bool) -> bool {
    let eq = tol::eq_len;
    match (a, b) {
        (ConnectorShape::Round { diameter: x }, ConnectorShape::Round { diameter: y }) => {
            eq(*x, *y)
        }
        (
            ConnectorShape::Rectangular {
                width: w1,
                height: h1,
            },
            ConnectorShape::Rectangular {
                width: w2,
                height: h2,
            },
        )
        | (
            ConnectorShape::Oval {
                width: w1,
                height: h1,
            },
            ConnectorShape::Oval {
                width: w2,
                height: h2,
            },
        ) => {
            if swapped {
                eq(*w1, *h2) && eq(*h1, *w2)
            } else {
                eq(*w1, *w2) && eq(*h1, *h2)
            }
        }
        (ConnectorShape::None, ConnectorShape::None) => true,
        _ => false,
    }
}

/// `true` when two directions are opposite within `ANGLE_TOL`.
pub fn opposite(a: UnitVec3, b: UnitVec3) -> bool {
    1.0 + a.dot(b) <= (1.0 - tol::ANGLE_TOL.cos()).max(1e-12)
}

/// `true` when two directions are parallel and the same way within
/// `ANGLE_TOL`.
pub fn same_way(a: UnitVec3, b: UnitVec3) -> bool {
    opposite(a, -b)
}

/// The size rule of ADR 0019 §3 alone: equal domains, equal shapes, equal
/// sizes within `VERTEX_TOL` (rectangular and oval also with width and
/// height swapped when the `up` axes are perpendicular).
pub fn sizes_match(a: &Connector, b: &Connector) -> Result<(), CannotConnect> {
    if a.domain != b.domain {
        return Err(CannotConnect(format!(
            "a {} connector cannot connect to a {} connector",
            a.domain.name(),
            b.domain.name()
        )));
    }
    if a.shape.name() != b.shape.name() {
        return Err(CannotConnect(format!(
            "a {} connector cannot connect to a {} connector",
            a.shape.name(),
            b.shape.name()
        )));
    }
    let swapped = match (a.up, b.up) {
        (Some(u), Some(v)) => u.dot(v).abs() < 0.5,
        _ => false,
    };
    if !same_size(&a.shape, &b.shape, swapped) {
        return Err(CannotConnect(format!(
            "sizes differ ({} and {} mm)",
            crate::math::format_number(a.shape.nominal()),
            crate::math::format_number(b.shape.nominal())
        )));
    }
    Ok(())
}

/// Check two connectors against ADR 0019 §3: [`sizes_match`], origins
/// within `VERTEX_TOL` and directions opposite within `ANGLE_TOL`. Returns
/// `Ok(true)` when the flows conflict (`in` to `in` or `out` to `out`: the
/// warning `ferro.mep.flow_conflict`), `Ok(false)` otherwise.
pub fn compatible(a: &Connector, b: &Connector) -> Result<bool, CannotConnect> {
    sizes_match(a, b)?;
    if a.origin.distance_to(b.origin) > tol::VERTEX_TOL {
        return Err(CannotConnect(format!(
            "the connectors are {} mm apart",
            crate::math::format_number(a.origin.distance_to(b.origin))
        )));
    }
    if !opposite(a.direction, b.direction) {
        return Err(CannotConnect(
            "the connectors do not face each other".into(),
        ));
    }
    Ok(matches!(
        (a.flow, b.flow),
        (FlowDirection::In, FlowDirection::In) | (FlowDirection::Out, FlowDirection::Out)
    ))
}

/// A unit vector perpendicular to `d`: horizontal for a non-vertical `d`
/// (the right-hand side looking along it), model X for a vertical one.
pub fn side_of(d: UnitVec3) -> UnitVec3 {
    d.as_vec().cross(Vec3::Z).normalize().unwrap_or(UnitVec3::X)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(origin: Point3, dir: Vec3, d: f64) -> Connector {
        Connector {
            index: 0,
            name: None,
            domain: ConnectorDomain::Piping,
            shape: ConnectorShape::Round { diameter: d },
            origin,
            direction: dir.normalize().expect("dir"),
            up: None,
            flow: FlowDirection::Bidirectional,
            classification: None,
        }
    }

    fn rotated(v: Vec3, deg: f64) -> Vec3 {
        let (s, c) = deg.to_radians().sin_cos();
        Vec3::new(v.x * c - v.y * s, v.x * s + v.y * c, v.z)
    }

    #[test]
    fn compatible_pairs_at_any_angle_and_far_away() {
        for deg in [0.0, 30.0, 45.0] {
            for at in [Point3::ORIGIN, Point3::new(5.0e6, 5.0e6, 3000.0)] {
                let d = rotated(Vec3::X, deg);
                let a = round(at, d, 50.0);
                let b = round(at, -d, 50.0);
                assert_eq!(compatible(&a, &b), Ok(false), "{deg} {at:?}");
            }
        }
    }

    #[test]
    fn size_at_the_tolerance_edge() {
        let a = round(Point3::ORIGIN, Vec3::X, 50.0);
        let ok = round(Point3::ORIGIN, -Vec3::X, 50.0 + tol::VERTEX_TOL * 0.99);
        assert!(compatible(&a, &ok).is_ok());
        let bad = round(Point3::ORIGIN, -Vec3::X, 50.0 + tol::VERTEX_TOL * 1.01);
        assert!(compatible(&a, &bad).is_err());
        let apart = round(Point3::new(0.02, 0.0, 0.0), -Vec3::X, 50.0);
        assert!(compatible(&a, &apart).is_err());
        let same_way = round(Point3::ORIGIN, Vec3::X, 50.0);
        assert!(compatible(&a, &same_way).is_err());
    }

    #[test]
    fn rectangles_with_swapped_axes_match() {
        let rect = |dir: Vec3, w: f64, h: f64, up: Vec3| Connector {
            domain: ConnectorDomain::Duct,
            shape: ConnectorShape::Rectangular {
                width: w,
                height: h,
            },
            up: up.normalize(),
            ..round(Point3::ORIGIN, dir, 1.0)
        };
        let a = rect(Vec3::X, 400.0, 200.0, Vec3::Z);
        let b = rect(-Vec3::X, 200.0, 400.0, Vec3::Y);
        assert!(compatible(&a, &b).is_ok());
        let c = rect(-Vec3::X, 200.0, 400.0, Vec3::Z);
        assert!(compatible(&a, &c).is_err());
        let d = rect(-Vec3::X, 400.0, 200.0, Vec3::Z);
        assert!(compatible(&a, &d).is_ok());
    }

    #[test]
    fn flow_conflict_and_domain_mismatch() {
        let mut a = round(Point3::ORIGIN, Vec3::X, 50.0);
        let mut b = round(Point3::ORIGIN, -Vec3::X, 50.0);
        a.flow = FlowDirection::Out;
        b.flow = FlowDirection::Out;
        assert_eq!(compatible(&a, &b), Ok(true));
        b.domain = ConnectorDomain::Duct;
        assert!(compatible(&a, &b).is_err());
        b.domain = ConnectorDomain::Piping;
        b.shape = ConnectorShape::None;
        assert!(compatible(&a, &b).is_err());
    }
}
