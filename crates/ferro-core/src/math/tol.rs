//! Global tolerances (D-06). Never compare `f64` with `==`; use these.

/// Two points closer than this (mm) are the same point.
pub const VERTEX_TOL: f64 = 0.01;
/// Shortest allowed edge or curve (mm). Revit: `ShortCurveTolerance` ≈ 0.8 mm.
pub const SHORT_CURVE_TOL: f64 = 0.5;
/// Two directions within this angle (radians) are parallel.
pub const ANGLE_TOL: f64 = 1e-6;
/// Curve parameter equality on the normalised range [0, 1].
pub const PARAM_TOL: f64 = 1e-9;
/// Relative tolerance for quantity values other than lengths and angles
/// (density, stress, U-value…, ADR 0004 §2). Unitless.
pub const QUANTITY_REL_TOL: f64 = 1e-9;

/// `true` if two lengths (mm) are equal within [`VERTEX_TOL`].
pub fn eq_len(a: f64, b: f64) -> bool {
    (a - b).abs() <= VERTEX_TOL
}

/// `true` if a length (mm) is zero within [`VERTEX_TOL`].
pub fn is_zero_len(a: f64) -> bool {
    a.abs() <= VERTEX_TOL
}

/// `true` if two angles (radians) are equal within [`ANGLE_TOL`].
pub fn eq_angle(a: f64, b: f64) -> bool {
    (a - b).abs() <= ANGLE_TOL
}

/// `true` if two normalised curve parameters are equal within [`PARAM_TOL`].
pub fn eq_param(a: f64, b: f64) -> bool {
    (a - b).abs() <= PARAM_TOL
}

/// `true` if two quantity values in the same storage unit are equal within
/// [`QUANTITY_REL_TOL`] relative to the larger magnitude (absolute below 1).
pub fn eq_quantity(a: f64, b: f64) -> bool {
    (a - b).abs() <= QUANTITY_REL_TOL * a.abs().max(b.abs()).max(1.0)
}

/// Segments of at most `step` radians that cover a turn of `sweep` radians,
/// at least 1; a sweep within [`ANGLE_TOL`] above a whole number of steps
/// takes that number.
pub fn angle_segments(sweep: f64, step: f64) -> usize {
    let q = (sweep.abs() - ANGLE_TOL) / step;
    if step > 0.0 && q.is_finite() {
        q.ceil().max(1.0) as usize
    } else {
        1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sweep a rounding error above or below a whole number of steps
    /// gets that number; one beyond `ANGLE_TOL` above gets one more.
    #[test]
    fn angle_segments_ignore_rounding_at_whole_steps() {
        let step = std::f64::consts::PI / 24.0;
        for k in [1_usize, 2, 12, 24, 48] {
            let sweep = step * k as f64;
            for d in [0.0, 1e-12, -1e-12, 1e-9, -1e-9, 0.5 * ANGLE_TOL] {
                assert_eq!(angle_segments(sweep + d, step), k, "{k} steps {d:+e}");
            }
            assert_eq!(angle_segments(sweep + 2.0 * ANGLE_TOL, step), k + 1);
            assert_eq!(angle_segments(sweep - 0.5 * step, step), k);
        }
        assert_eq!(angle_segments(-step * 3.0, step), 3);
        assert_eq!(angle_segments(0.0, step), 1);
        assert_eq!(angle_segments(1.0, 0.0), 1);
        assert_eq!(angle_segments(f64::NAN, step), 1);
    }

    #[test]
    fn eq_len_accepts_values_inside_tolerance() {
        assert!(eq_len(1000.0, 1000.0 + VERTEX_TOL * 0.5));
    }

    #[test]
    fn eq_len_rejects_values_outside_tolerance() {
        assert!(!eq_len(1000.0, 1000.0 + VERTEX_TOL * 2.0));
    }

    #[test]
    fn eq_len_boundary_is_inclusive() {
        assert!(eq_len(0.0, VERTEX_TOL));
        assert!(is_zero_len(-VERTEX_TOL));
    }

    #[test]
    fn eq_quantity_is_relative_for_large_values() {
        assert!(eq_quantity(35e6, 35e6 * (1.0 + 0.5 * QUANTITY_REL_TOL)));
        assert!(!eq_quantity(35e6, 35e6 * (1.0 + 2.0 * QUANTITY_REL_TOL)));
        assert!(eq_quantity(0.0, QUANTITY_REL_TOL));
        assert!(!eq_quantity(0.0, 2.0 * QUANTITY_REL_TOL));
    }
}
