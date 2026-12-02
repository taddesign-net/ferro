//! Model curve commands (ADR 0014 §7, M7-7.11.6): `create_model_curve` and
//! `set_model_curve`. Points are mm in model coordinates (z kept: model
//! curves are 3D).
//!
//! A chain is given one of three ways: `curves` (exact lines, and arcs
//! through a `mid` point, end to end), `through_points` (an interpolated
//! curve) or `control_points` (a control-point curve), the last two with a
//! `degree` (default 3). Degree 1 is the polyline through the points; higher
//! degrees are one NURBS curve (interpolated: Rhino InterpCrv; control
//! points: Rhino Curve, periodic when `closed`).

use super::{Command, CommandError, CommandOutput, Transaction};
use crate::algo;
use crate::geom::{Arc, Curve, Line};
use crate::math::Point3;
use crate::model::{Category, ElementBody, ElementId, ModelCurve};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Highest degree a curve may have (Rhino's maximum, ADR 0014 §1.1).
pub const MAX_DEGREE: u32 = 11;

/// One curve of a chain by its points: a line `start` → `end`, or the arc
/// from `start` through `mid` to `end` (mm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CurvePoints {
    pub start: Point3,
    pub end: Point3,
    #[serde(default)]
    pub mid: Option<Point3>,
}

impl CurvePoints {
    /// The exact curve.
    ///
    /// # Errors
    /// `ferro.geom.short_curve` for a line shorter than `SHORT_CURVE_TOL`;
    /// `ferro.geom.degenerate` for collinear or coincident arc points.
    pub fn curve(&self) -> Result<Curve, CommandError> {
        match self.mid {
            None => Ok(Curve::Line(Line::from_points(self.start, self.end)?)),
            Some(m) => {
                let a = Arc::from_three_points(self.start, m, self.end)?;
                Ok(Curve::Arc(if a.start().is_almost_equal(self.start) {
                    a
                } else {
                    a.reversed()
                }))
            }
        }
    }
}

fn degenerate(message: impl Into<String>) -> CommandError {
    CommandError::new("ferro.geom.degenerate", message)
}

/// The chain the arguments describe (see the module doc).
///
/// # Errors
/// `ferro.model.invalid_curve_input` when not exactly one of `curves`,
/// `through_points` and `control_points` is given; `ferro.geom.degenerate`
/// for fewer than 2 points (3 when `closed`), two consecutive points within
/// `VERTEX_TOL` or a degree outside 1 to [`MAX_DEGREE`]; the codes of
/// [`ModelCurve::from_curves`] and [`CurvePoints::curve`].
fn chain(
    curves: &[CurvePoints],
    through_points: &[Point3],
    control_points: &[Point3],
    degree: Option<u32>,
    closed: bool,
) -> Result<ModelCurve, CommandError> {
    let given = [
        !curves.is_empty(),
        !through_points.is_empty(),
        !control_points.is_empty(),
    ];
    if given.iter().filter(|g| **g).count() != 1 {
        return Err(CommandError::new(
            "ferro.model.invalid_curve_input",
            "give exactly one of curves, through_points or control_points",
        ));
    }
    if !curves.is_empty() {
        let cs = curves
            .iter()
            .map(CurvePoints::curve)
            .collect::<Result<Vec<_>, _>>()?;
        return Ok(ModelCurve::from_curves(cs)?);
    }
    let points = if through_points.is_empty() {
        control_points
    } else {
        through_points
    };
    let degree = degree.unwrap_or(3);
    if degree == 0 || degree > MAX_DEGREE {
        return Err(degenerate(format!(
            "a curve's degree is 1 to {MAX_DEGREE}, not {degree}"
        )));
    }
    let n = points.len();
    if n < 2 || (closed && n < 3) {
        return Err(degenerate(
            "a curve through points needs 2 points (3 when closed)",
        ));
    }
    if degree > 1 {
        let d = degree as usize;
        let c = match (through_points.is_empty(), closed) {
            (false, false) => algo::interpolate_points(points, d, None)?,
            (false, true) => algo::interpolate_closed(points, d)?,
            (true, false) => algo::curve_from_control_points(points, d)?,
            (true, true) => algo::closed_curve_from_control_points(points, d)?,
        };
        return Ok(ModelCurve::from_curves(vec![Curve::Nurbs(c)])?);
    }
    let segs = if closed { n } else { n - 1 };
    let cs = (0..segs)
        .map(|i| Line::from_points(points[i], points[(i + 1) % n]).map(Curve::Line))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(ModelCurve::from_curves(cs)?)
}

/// Create a `ModelCurve` (category `ModelLines`, ADR 0014 §4.1) from
/// `curves`, `through_points` or `control_points` (+ `degree`, `closed`).
/// `level` is its home level; `host` is the Form being edited when it is
/// drawn inside one (it is deleted with that Form). Output: `element`,
/// `length_mm`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateModelCurve {
    #[serde(default)]
    pub curves: Vec<CurvePoints>,
    #[serde(default)]
    pub through_points: Vec<Point3>,
    #[serde(default)]
    pub control_points: Vec<Point3>,
    #[serde(default)]
    pub degree: Option<u32>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub host: Option<ElementId>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateModelCurve {
    const NAME: &'static str = "create_model_curve";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let m = chain(
            &self.curves,
            &self.through_points,
            &self.control_points,
            self.degree,
            self.closed,
        )?;
        if let Some(h) = self.host {
            if tx.element(h)?.as_form().is_none() {
                return Err(CommandError::new(
                    "ferro.model.not_a_form",
                    format!(
                        "{h} is not a Form: a model curve is hosted by the Form it is drawn in"
                    ),
                )
                .on(h));
            }
        }
        let length = m.length();
        let id = tx.create(
            Category::ModelLines,
            self.name.clone(),
            self.level,
            ElementBody::ModelCurve(m),
        )?;
        if let Some(h) = self.host {
            tx.modify(id, |e| {
                e.host_id = Some(h);
                Ok(())
            })?;
        }
        Ok(json!({ "element": id, "length_mm": length }))
    }
}

/// Replace a model curve's chain (grip and control-point edits) from
/// `curves`, `through_points` or `control_points` as in
/// [`CreateModelCurve`], and / or `reverse` its direction. Walls it drives
/// follow in the same transaction. Output: `element`, `length_mm`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetModelCurve {
    pub model_curve: ElementId,
    #[serde(default)]
    pub curves: Vec<CurvePoints>,
    #[serde(default)]
    pub through_points: Vec<Point3>,
    #[serde(default)]
    pub control_points: Vec<Point3>,
    #[serde(default)]
    pub degree: Option<u32>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub reverse: bool,
}

impl Command for SetModelCurve {
    const NAME: &'static str = "set_model_curve";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.model_curve;
        let ElementBody::ModelCurve(old) = &tx.element(id)?.body else {
            return Err(CommandError::new(
                "ferro.model.not_a_model_curve",
                format!("{id} is not a model curve"),
            )
            .on(id));
        };
        let reshaped = !(self.curves.is_empty()
            && self.through_points.is_empty()
            && self.control_points.is_empty());
        let mut m = if reshaped {
            chain(
                &self.curves,
                &self.through_points,
                &self.control_points,
                self.degree,
                self.closed,
            )?
        } else {
            old.clone()
        };
        if self.reverse {
            m = m.reversed();
        }
        let length = m.length();
        tx.modify(id, |e| {
            e.body = ElementBody::ModelCurve(m);
            Ok(())
        })?;
        Ok(json!({ "element": id, "length_mm": length }))
    }
}
