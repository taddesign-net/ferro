//! The kernel seam (ADR 0007, D-78): operations Ferro's own planar
//! algorithms do not cover (booleans; sweeps, pipes, revolves, lofts and
//! curve extrusions, ADR 0014 §5 phase 2; blends and offsets later) go
//! through the [`Kernel`] trait. `ferro-core` only
//! defines the trait and its data; an implementation (the `ferro-kernel`
//! crate, on solidcore) is injected into a `Session` like its `IdSource`.
//! `ferro-core` never depends on a kernel library.

use crate::geom::{Curve, Profile};
use crate::math::{Angle, Point3, UnitVec3, Vec3};
use crate::topo::{Body, EdgeId, FaceId, Lineage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;

/// Which boolean a [`Kernel::boolean`] computes: a value passed to the
/// kernel, not a `Command`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOp {
    /// Everything in `a` or in `b` (Revit: `BooleanOperationsType.Union`).
    Union,
    /// `a` less `b` (Revit: `BooleanOperationsType.Difference`).
    Difference,
    /// What is in both `a` and `b` (Revit: `BooleanOperationsType.Intersect`).
    Intersection,
}

/// One input face an output face came from (D-25 lineage across two
/// operands). An output face with no source is new.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FaceSource {
    /// It lies on face `0` of operand `a` (kept, split from it or merged
    /// from it).
    FromA(FaceId),
    /// It lies on face `0` of operand `b`.
    FromB(FaceId),
}

/// The result of a kernel operation on operand `a` (and `b`).
///
/// `body` lives in `a`'s id space: a face of `a` that survives (whole, or as
/// the largest of its pieces) keeps its id, as do vertices and edges of `a`
/// that survive; everything else gets new ids from `a`'s never-reused
/// counter (D-25). So a command that replaces `a`'s body with `body` keeps
/// the references to `a`'s surviving faces.
#[derive(Debug, Clone, PartialEq)]
pub struct KernelResult {
    /// The result, a closed solid (possibly of several shells) that passes
    /// [`Body::validate_solid`].
    pub body: Body,
    /// Every face of `body`, with the input faces it came from (sorted;
    /// empty for a new face).
    pub faces: BTreeMap<FaceId, Vec<FaceSource>>,
    /// What happened to `a`'s faces: `kept` (same id in `body`), `created`
    /// (new id, with the face of `a` it came from when there is one) and
    /// `deleted`.
    pub lineage: Lineage,
}

/// A kernel failure with a stable code (`ferro.kernel.*`, §5.6) and a human
/// message. Never a panic: implementations map every library error here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KernelError {
    /// Stable code, one of the `KernelError::*` constants.
    pub code: &'static str,
    /// What went wrong, for people and agents.
    pub message: String,
}

impl KernelError {
    /// No kernel is attached to the session (tests, minimal builds).
    pub const UNAVAILABLE: &'static str = "ferro.kernel.unavailable";
    /// An operand is not a closed, valid solid.
    pub const NOT_SOLID: &'static str = "ferro.kernel.not_solid";
    /// The operand or result has geometry the kernel seam does not carry
    /// yet (for example curved faces).
    pub const UNSUPPORTED: &'static str = "ferro.kernel.unsupported";
    /// The result is empty (an intersection of disjoint solids, or a
    /// difference that removes everything).
    pub const EMPTY_RESULT: &'static str = "ferro.kernel.empty_result";
    /// The result is not manifold (solids touching only along an edge or at
    /// a vertex), which a Ferro `Body` cannot hold.
    pub const NON_MANIFOLD_RESULT: &'static str = "ferro.kernel.non_manifold_result";
    /// The result failed Ferro's validation (`Body::validate_solid`).
    pub const INVALID_RESULT: &'static str = "ferro.kernel.invalid_result";
    /// The kernel refused or failed the operation (its message says why).
    pub const FAILED: &'static str = "ferro.kernel.failed";

    /// A failure with `code` (one of the constants above) and `message`.
    pub fn new(code: &'static str, message: impl Into<String>) -> KernelError {
        KernelError {
            code,
            message: message.into(),
        }
    }

    /// `ferro.kernel.unsupported` for an operation `kernel` does not
    /// implement (the default of the phase 2 [`Kernel`] methods).
    pub fn not_implemented(kernel: &str, operation: &str) -> KernelError {
        KernelError::new(
            Self::UNSUPPORTED,
            format!("the {kernel} kernel does not implement {operation}"),
        )
    }

    /// `ferro.kernel.unavailable`: what a kernel command reports when its
    /// session has no kernel.
    pub fn unavailable() -> KernelError {
        KernelError::new(
            Self::UNAVAILABLE,
            "no geometry kernel is attached to this session (booleans need ferro-kernel)",
        )
    }
}

impl fmt::Display for KernelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for KernelError {}

/// A B-rep kernel behind Ferro's seam (ADR 0007). Implementations are pure
/// functions of their inputs: the same operands give the same result, bit
/// for bit, on every call and thread (deterministic, D-19).
///
/// All coordinates are millimetres (D-01). Implementations snap and merge at
/// Ferro's tolerances (D-06, `math::tol`): faces of `b` within `VERTEX_TOL`
/// of a plane of `a` count as flush with it, result vertices closer than
/// `VERTEX_TOL` are one vertex, and neighbouring coplanar faces are one face.
pub trait Kernel: Send + Sync {
    /// A short name for diagnostics (`"solidcore"`).
    fn name(&self) -> &'static str;

    /// `a` `op` `b`, both closed solids. The result keeps `a`'s ids where
    /// `a`'s faces survive (see [`KernelResult`]). A union of disjoint
    /// solids is one body of several shells. An edge on all or part of a
    /// soft edge of either operand, between faces from that edge's two
    /// faces, is soft; every other edge, a cut line included, is hard
    /// ([`KernelResult::keep_operand_soft_edges`]).
    ///
    /// # Errors
    /// `ferro.kernel.not_solid` for an operand that is not a closed valid
    /// solid (a warped face included); `ferro.kernel.empty_result` for an empty intersection or difference;
    /// `ferro.kernel.non_manifold_result` for solids that touch only along an
    /// edge or at a vertex; `ferro.kernel.invalid_result` when the result
    /// fails `Body::validate_solid`; `ferro.kernel.failed` when the kernel
    /// itself refuses.
    fn boolean(&self, op: BooleanOp, a: &Body, b: &Body) -> Result<KernelResult, KernelError>;

    /// The outer shells of `a` united with `b` (SketchUp Outer Shell): each
    /// operand's outer shells ([`super::outer_shell_of`], so an operand with
    /// a void is taken), their union, then
    /// [`KernelResult::keep_outer_shells`]. Keeps `a`'s ids like `boolean`;
    /// `a`'s void faces are in `lineage.deleted`.
    ///
    /// # Errors
    /// As [`Kernel::boolean`] with `BooleanOp::Union`.
    fn outer_shell(&self, a: &Body, b: &Body) -> Result<KernelResult, KernelError> {
        let oa = super::outer_shell_of(a)?;
        let ob = super::outer_shell_of(b)?;
        let mut r = self.boolean(BooleanOp::Union, &oa.body, &ob.body)?;
        r.keep_outer_shells()?;
        let l = &mut r.lineage;
        l.deleted.extend(oa.lineage.deleted);
        l.deleted.sort();
        l.deleted.dedup();
        l.curve_edges_deleted.extend(oa.lineage.curve_edges_deleted);
        l.curve_edges_deleted.sort();
        l.curve_edges_deleted.dedup();
        Ok(r)
    }

    /// `a` and `b` cut into the pieces `[a − b, a ∩ b, b − a]` (SketchUp
    /// Split, the `split_forms` command, ADR 0030). `a − b` and
    /// `a ∩ b` are in `a`'s id space, `b − a` in `b`'s; an empty piece is
    /// `None`.
    ///
    /// # Errors
    /// As [`Kernel::boolean`], except that an empty piece is not an error.
    fn split(&self, a: &Body, b: &Body) -> Result<[Option<KernelResult>; 3], KernelError> {
        let piece = |op, x: &Body, y: &Body| match self.boolean(op, x, y) {
            Ok(r) => Ok(Some(r)),
            Err(e) if e.code == KernelError::EMPTY_RESULT => Ok(None),
            Err(e) => Err(e),
        };
        Ok([
            piece(BooleanOp::Difference, a, b)?,
            piece(BooleanOp::Intersection, a, b)?,
            piece(BooleanOp::Difference, b, a)?,
        ])
    }

    /// `a` and `b` with the lines where their faces cross imprinted on both
    /// (SketchUp Intersect Faces, the `intersect_faces` command, ADR 0030):
    /// `[a, b]`, each operand's faces split along the other's faces, no
    /// volume change, `a` in `a`'s id space and `b` in `b`'s (the largest
    /// piece of a split face keeps its id, the others are new). Coplanar
    /// pieces stay separate faces. Faces flush within `VERTEX_TOL` (`b`
    /// snapped onto `a`, D-06) imprint the outline of their contact;
    /// operands that do not meet come back unchanged.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when not implemented (the default);
    /// `ferro.kernel.not_solid` for an operand that is not a closed valid
    /// solid (a warped face included); `ferro.kernel.invalid_result` when a
    /// result fails `Body::validate_solid`; `ferro.kernel.failed` when the
    /// kernel itself refuses.
    fn intersect_faces(&self, a: &Body, b: &Body) -> Result<[KernelResult; 2], KernelError> {
        let _ = (a, b);
        Err(KernelError::not_implemented(self.name(), "intersect_faces"))
    }

    /// `body` with each of `edges` chamfered `distance` (mm) back along both
    /// of its faces (SketchUp / Revit chamfer, the `chamfer_edges` command,
    /// ADR 0030): the edge becomes a planar face, corners where chamfered
    /// edges meet are bevelled, planar in gives exact planar out. The result
    /// is in `body`'s id space: a face cut back keeps its id, a chamfer face
    /// is new without a source.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when not implemented (the default);
    /// `ferro.kernel.not_solid` for a body that is not a closed valid solid
    /// (a warped face included); `ferro.kernel.failed` for no edges, an edge not in
    /// `body`, a distance not a finite number above `VERTEX_TOL`, or one the
    /// faces have no room for; `ferro.kernel.invalid_result` when the result fails
    /// `Body::validate_solid`.
    fn chamfer_edges(
        &self,
        body: &Body,
        edges: &[EdgeId],
        distance: f64,
    ) -> Result<KernelResult, KernelError> {
        let _ = (body, edges, distance);
        Err(KernelError::not_implemented(self.name(), "chamfer_edges"))
    }

    /// `body` with each of `edges` rounded at `radius` (mm) between its two
    /// faces (SketchUp / Revit fillet, the `fillet_edges` command, ADR 0030):
    /// the exact round faceted at the facet preset (ADR 0014 §2), its facets
    /// one smooth group (D-39); where rounds meet the kernel fills the corner
    /// as one more smooth group. The result is in `body`'s id space: a face
    /// cut back keeps its id, round and corner facets are new without a
    /// source.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when not implemented (the default);
    /// `ferro.kernel.not_solid` for a body that is not a closed valid solid
    /// (a warped face included); `ferro.kernel.failed` for no edges, an edge
    /// not in `body`, a radius not a finite number large enough for its
    /// facets to stay apart at `VERTEX_TOL` (above about 1.2 mm, the figure
    /// for a 90° edge; on a shallow edge a round that small can come back as
    /// one flat face, within tolerance), or one the faces have no room for; `ferro.kernel.invalid_result` when the result
    /// fails `Body::validate_solid`.
    fn fillet_edges(
        &self,
        body: &Body,
        edges: &[EdgeId],
        radius: f64,
    ) -> Result<KernelResult, KernelError> {
        let _ = (body, edges, radius);
        Err(KernelError::not_implemented(self.name(), "fillet_edges"))
    }

    /// `body` with `faces` moved `distance` (mm, signed, + outward) along
    /// their normals as one joined set (SketchUp Joint Push Pull, the
    /// `thicken_faces` command, ADR 0030): the faces around the set are
    /// extended or trimmed to meet it, planar in gives exact planar out. The
    /// result is in `body`'s id space: every face that survives keeps its id.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when not implemented (the default);
    /// `ferro.kernel.not_solid` for a body that is not a closed valid solid
    /// (a warped face included); `ferro.kernel.failed` for no faces, a face
    /// not in `body`, a distance not a finite number more than `VERTEX_TOL`
    /// either way, or one moving faces in past the material behind them;
    /// `ferro.kernel.invalid_result` when the result fails
    /// `Body::validate_solid`.
    fn thicken_faces(
        &self,
        body: &Body,
        faces: &[FaceId],
        distance: f64,
    ) -> Result<KernelResult, KernelError> {
        let _ = (body, faces, distance);
        Err(KernelError::not_implemented(self.name(), "thicken_faces"))
    }

    /// The closed planar `profile` carried along `path` from where it lies
    /// (SketchUp Follow Me, the `follow_me` command, ADR 0030). `path` is a
    /// chain of curves end to end within `VERTEX_TOL` (mm), open or closed.
    /// A path of lines gives an exact solid, mitred at the bisector plane of
    /// each corner, capped at open ends; arcs of the profile are faceted as
    /// `Curve::tessellate` gives them, one smooth group per arc per segment.
    /// A path with a curve goes through [`Kernel::sweep_profile_rail`]. The
    /// union into a Form is the command's. Every face is new.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when not implemented (the default), or as
    /// `sweep_profile_rail` for a curved path; `ferro.kernel.failed` for no
    /// path, a gap, a segment shorter than `SHORT_CURVE_TOL`, a path turning
    /// back on itself or too tightly for the profile, a profile lying along
    /// the path, or a closed path the profile comes round twisted;
    /// `ferro.kernel.invalid_result` when the faces do not close.
    fn follow_me(&self, profile: &Profile, path: &[Curve]) -> Result<KernelResult, KernelError> {
        let _ = (profile, path);
        Err(KernelError::not_implemented(self.name(), "follow_me"))
    }

    /// `profile` swept along `rail` (Rhino Sweep1, Roadlike frame, ADR 0014
    /// §5): the profile is swept where it lies, normally square to the rail
    /// at its start, and its up direction stays in the vertical plane
    /// through the rail's tangent. `rail` is a chain of curves end to end
    /// within `VERTEX_TOL` (mm), open or closed; a closed rail gives a ring
    /// without caps. Phase 2 results (this method and the four below) are
    /// closed solids faceted at the facet preset (chord 0.1 mm, 7.5°), the
    /// facets of one curved face sharing a smooth group, every face new in
    /// `lineage` and without sources in `faces`.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when the kernel does not implement it (the
    /// default) or for a rail running vertical; `ferro.kernel.failed` for
    /// a rail with a gap or a sweep the kernel refuses;
    /// `ferro.kernel.invalid_result` when the facets do not close.
    fn sweep_profile_rail(
        &self,
        profile: &Profile,
        rail: &[Curve],
    ) -> Result<KernelResult, KernelError> {
        let _ = (profile, rail);
        Err(KernelError::not_implemented(
            self.name(),
            "sweep_profile_rail",
        ))
    }

    /// A pipe of `radius` (mm) along `rail` (a round tube, Rhino Pipe): a
    /// circle square to the rail at its start, swept with it.
    ///
    /// # Errors
    /// As [`Kernel::sweep_profile_rail`], and `ferro.kernel.failed` for a
    /// radius below `SHORT_CURVE_TOL` or a radius the rail's bends cannot
    /// take.
    fn pipe_rail(&self, rail: &[Curve], radius: f64) -> Result<KernelResult, KernelError> {
        let _ = (rail, radius);
        Err(KernelError::not_implemented(self.name(), "pipe_rail"))
    }

    /// `profile` turned `angle` (radians, up to a full turn) right-handed
    /// about the axis through `origin` along `axis` (Revit revolve). The
    /// axis lies in the profile's plane and does not cross the profile.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when not implemented; `ferro.kernel.failed`
    /// for an angle outside (0, 2π] or an axis the kernel refuses.
    fn revolve_profile(
        &self,
        profile: &Profile,
        origin: Point3,
        axis: UnitVec3,
        angle: Angle,
    ) -> Result<KernelResult, KernelError> {
        let _ = (profile, origin, axis, angle);
        Err(KernelError::not_implemented(self.name(), "revolve_profile"))
    }

    /// A solid lofted through `profiles` in order (Rhino Loft, Revit blend
    /// for two): at least two closed profiles of one loop each, smooth
    /// across them (degree up to 3), capped at both ends.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when not implemented or for a profile with
    /// holes; `ferro.kernel.failed` for fewer than two profiles or sections
    /// the kernel cannot skin.
    fn loft_profiles(&self, profiles: &[Profile]) -> Result<KernelResult, KernelError> {
        let _ = profiles;
        Err(KernelError::not_implemented(self.name(), "loft_profiles"))
    }

    /// The closed planar `profile` extruded by `direction` (mm; its length
    /// is the distance, it may lean from the profile's normal but not lie
    /// in its plane). Straight only; tapered extrusions come later.
    ///
    /// # Errors
    /// `ferro.kernel.unsupported` when not implemented; `ferro.kernel.failed`
    /// for a direction shorter than `SHORT_CURVE_TOL` or in the profile's
    /// plane.
    fn extrude_curve(
        &self,
        profile: &Profile,
        direction: Vec3,
    ) -> Result<KernelResult, KernelError> {
        let _ = (profile, direction);
        Err(KernelError::not_implemented(self.name(), "extrude_curve"))
    }
}
