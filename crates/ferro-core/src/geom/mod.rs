//! Geometry layer (Foundation Spec ch. 2): planes, bounded curves (lines,
//! arcs, NURBS), curve chains and loops, profiles and surfaces. Values
//! only: no identity, no document.

mod arc;
mod curve;
mod curve_chain;
mod curve_loop;
mod error;
mod line;
mod nurbs;
mod plane;
mod profile;
mod surface;
mod tessellate;

pub mod polygon;
pub mod predicates;

pub use arc::Arc;
pub use curve::{plane_through_points, Curve, CurveGeom, TESSELLATION_ANGLE};
pub use curve_chain::CurveChain;
pub use curve_loop::{CurveLoop, Orientation};
pub use error::GeomError;
pub use line::Line;
pub(crate) use nurbs::{basis_ders, find_span, uniform_knots};
pub use nurbs::{NurbsCurve, MAX_DEGREE};
pub use plane::Plane;
pub use profile::Profile;
pub use surface::{Cylinder, Surface};
pub use tessellate::TessellationSpec;

mod profile_shape;
pub use profile_shape::{ProfileShape, ProfileShapeError};
