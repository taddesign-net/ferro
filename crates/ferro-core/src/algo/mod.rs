//! Algorithms (Foundation Spec §2.7): pure functions over geometry and
//! topology. Each documents its tolerance use and returns explicit results.

mod error;
mod extrude;
mod imprint;
mod kernel;
mod kernel_result;
mod mesh;
mod push_pull;
mod rail_sweep;
mod snap_body;

mod blend;
mod bounded_area;
mod chamfer;
mod construct;
mod divide;
mod extend;
mod fillet;
mod interpolate;
mod intersect;
mod merge;
mod offset;
mod rebuild;
mod split;
mod trim;

pub use error::AlgoError;
pub use extrude::{extrude_profile, ExtrudeFaces};
pub use imprint::{imprint_curves, imprint_face, Imprinted};
pub use kernel::{BooleanOp, FaceSource, Kernel, KernelError, KernelResult};
pub use kernel_result::{
    assemble_imprint_result, assemble_kernel_result, outer_shell_of, shell_nesting, KernelFace,
    NestedShell,
};
pub use mesh::{body_mesh, triangulate_face, Mesh};
pub use push_pull::{
    push_pull_face, push_pull_face_new_start, PushPullMode, NEW_START_INTO_NEIGHBOUR,
};
pub use rail_sweep::sweep_along_rail;
pub use snap_body::snap_body_to_body;

pub use blend::{blend_curves, BlendContinuity};
pub use bounded_area::{bounded_area, BoundedArea};
pub use chamfer::{chamfer_chain_corners, chamfer_curves};
pub use construct::{
    arc_from_start_end_point, arc_tangent_from, circle_from_three_points,
    circle_tangent_tangent_radius, closed_curve_from_control_points, curve_from_control_points,
    curve_from_handles, helix_from_axis, CurveHandle, HelixFit, TangentCircle,
};
pub use divide::{divide_by_count, divide_by_length, param_at_length};
pub use extend::{extend_curve_by_length, extend_curve_to_boundary, CurveEnd, ExtensionStyle};
pub use fillet::{fillet_chain_corners, fillet_curves, CornerCut};
pub use interpolate::{interpolate_closed, interpolate_points};
pub use intersect::{
    intersect_curve_curve, intersect_curve_plane, CurveIntersection, CurvePlaneIntersection,
};
pub use merge::{close_chain, merge_chains, merge_curves};
pub use offset::{offset_chain, offset_chain_both_sides, offset_curve, CornerStyle, Offset};
pub use rebuild::{rebuild_curve, simplify_curve, Rebuilt};
pub use split::{split_chain, split_curve, split_curve_by_curves, CurvePiece};
pub use trim::trim_curve;
