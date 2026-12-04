//! Stair commands (ADR 0015 §5): `create_stair_type`, `set_stair_type`,
//! `create_stair`, `set_stair`. Lengths in mm; each `NAME` is also the MCP tool name.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::geom::{Arc, Curve, Line};
use crate::math::{tol, Length, Point2, Point3, Transform};
use crate::model::bim::WallTop;
use crate::model::stair::{
    stair_layout, Stringer, DEFAULT_MAX_RISER, DEFAULT_MIN_TREAD, DEFAULT_RUN_WIDTH,
    DEFAULT_TREAD_DEPTH,
};
use crate::model::{
    Category, Element, ElementBody, ElementId, RunLocationLine, Stair, StairLanding, StairRun,
    StairType,
};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Name of the stair type created on demand when none is given.
pub const DEFAULT_STAIR_TYPE: &str = "Stair - 180 max riser 250 min tread";
/// Default stair height when no top is given (mm).
pub const DEFAULT_STAIR_HEIGHT: f64 = 3000.0;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

/// A path transformed rigidly; with `flatten`, lines are put back on the
/// plan (z = 0), as wall curves are.
pub(crate) fn transform_path(
    path: &[Curve],
    t: &Transform,
    flatten: bool,
) -> Result<Vec<Curve>, CommandError> {
    path.iter()
        .map(|c| {
            let c = c.transformed(t)?;
            Ok(match &c {
                Curve::Line(l) if flatten => {
                    let f = |p: Point3| Point3::new(p.x, p.y, 0.0);
                    Curve::Line(Line::from_points(f(l.start()), f(l.end()))?)
                }
                _ => c,
            })
        })
        .collect()
}

/// Plan points transformed rigidly (z dropped).
pub(crate) fn transform_plan(pts: &mut [Point2], t: &Transform) {
    for p in pts {
        let q = t.apply(Point3::new(p.x, p.y, 0.0));
        *p = Point2::new(q.x, q.y);
    }
}

/// Fails with `ferro.model.not_a_level` unless `l` is a level.
pub(crate) fn check_level(tx: &Transaction, l: ElementId) -> Result<(), CommandError> {
    if tx.element(l)?.as_level().is_none() {
        return Err(err("ferro.model.not_a_level", format!("{l} is not a level")).on(l));
    }
    Ok(())
}

/// A top constraint from tool arguments: `top_level` (+ `top_offset`), else
/// `height`, else `default` mm above the base.
pub(crate) fn top_of(
    tx: &Transaction,
    top_level: Option<ElementId>,
    top_offset: Length,
    height: Option<Length>,
    default: f64,
) -> Result<WallTop, CommandError> {
    Ok(match top_level {
        Some(level) => {
            check_level(tx, level)?;
            WallTop::Level {
                level,
                offset: top_offset,
            }
        }
        None => WallTop::Unconnected {
            height: height.unwrap_or(Length::from_mm(default)),
        },
    })
}

/// Apply `set_*` top arguments to a top constraint, as `set_wall` does.
pub(crate) fn update_top(
    top: &mut WallTop,
    top_level: Option<ElementId>,
    top_offset: Option<Length>,
    height: Option<Length>,
) {
    match (top_level, height) {
        (Some(level), _) => {
            *top = WallTop::Level {
                level,
                offset: top_offset.unwrap_or(Length::ZERO),
            }
        }
        (None, Some(height)) => *top = WallTop::Unconnected { height },
        (None, None) => {
            if let (WallTop::Level { offset, .. }, Some(o)) = (top, top_offset) {
                *offset = o;
            }
        }
    }
}

/// Fails with `ferro.model.invalid_parameter_value` unless `v` is finite
/// and at least `min`.
pub(crate) fn check_length(what: &str, v: Length, min: f64) -> Result<(), CommandError> {
    if !v.mm().is_finite() || v.mm() < min {
        return Err(err(
            "ferro.model.invalid_parameter_value",
            format!("{what} must be a length of at least {min} mm"),
        ));
    }
    Ok(())
}

/// The type to use: `requested` (checked with `is_kind`), else the
/// element named `default_name` of that kind, else a new one.
pub(crate) fn find_or_create_type(
    tx: &mut Transaction,
    requested: Option<ElementId>,
    is_kind: fn(&Element) -> bool,
    what: &str,
    category: Category,
    default_name: &str,
    body: impl FnOnce() -> ElementBody,
) -> Result<ElementId, CommandError> {
    if let Some(t) = requested {
        if !is_kind(tx.element(t)?) {
            return Err(err("ferro.model.wrong_type", format!("{t} is not a {what}")).on(t));
        }
        return Ok(t);
    }
    if let Some(e) = tx
        .doc()
        .elements()
        .find(|e| is_kind(e) && e.name.as_deref() == Some(default_name))
    {
        return Ok(e.id);
    }
    tx.create(category, Some(default_name.into()), None, body())
}

/// Fails with `ferro.model.duplicate_name` when a type of the same kind
/// already has `name`.
pub(crate) fn check_unique_type_name(
    tx: &Transaction,
    name: &str,
    is_kind: fn(&Element) -> bool,
) -> Result<(), CommandError> {
    if tx
        .doc()
        .elements()
        .any(|e| is_kind(e) && e.name.as_deref() == Some(name))
    {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{name:?} already exists"),
        ));
    }
    Ok(())
}

fn is_stair_type(e: &Element) -> bool {
    matches!(e.body, ElementBody::StairType(_))
}

/// Create a stair type: riser and tread limits (code checks), waist and
/// landing thickness, optional stringers. Omitted values take the
/// defaults (max riser 180, min tread 250, tread 280, waist 150, landing
/// 200 mm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateStairType {
    pub name: String,
    #[serde(default)]
    pub max_riser: Option<Length>,
    #[serde(default)]
    pub min_tread: Option<Length>,
    #[serde(default)]
    pub tread_depth: Option<Length>,
    #[serde(default)]
    pub run_thickness: Option<Length>,
    #[serde(default)]
    pub landing_thickness: Option<Length>,
    /// Stringer width and depth; both or neither.
    #[serde(default)]
    pub stringer_width: Option<Length>,
    #[serde(default)]
    pub stringer_depth: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for CreateStairType {
    const NAME: &'static str = "create_stair_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_unique_type_name(tx, &self.name, is_stair_type)?;
        let d = StairType::default();
        let ty = StairType {
            max_riser: self.max_riser.unwrap_or(Length::from_mm(DEFAULT_MAX_RISER)),
            min_tread: self.min_tread.unwrap_or(Length::from_mm(DEFAULT_MIN_TREAD)),
            tread_depth: self
                .tread_depth
                .unwrap_or(Length::from_mm(DEFAULT_TREAD_DEPTH)),
            run_thickness: self.run_thickness.unwrap_or(d.run_thickness),
            landing_thickness: self.landing_thickness.unwrap_or(d.landing_thickness),
            stringer: match (self.stringer_width, self.stringer_depth) {
                (Some(width), Some(depth)) => Some(Stringer { width, depth }),
                (None, None) => None,
                _ => {
                    return Err(err(
                        "ferro.model.invalid_parameter_value",
                        "give stringer_width and stringer_depth together",
                    ))
                }
            },
            material: self.material,
        };
        check_stair_type(tx, &ty)?;
        let id = tx.create(
            Category::Stairs,
            Some(self.name.clone()),
            None,
            ElementBody::StairType(ty),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// The value rules of a stair type, shared by `create_stair_type` and
/// `set_stair_type`: positive riser, tread and landing sizes, stringer
/// sizes, and a material id that is a material.
fn check_stair_type(tx: &Transaction, ty: &StairType) -> Result<(), CommandError> {
    check_length("max_riser", ty.max_riser, tol::SHORT_CURVE_TOL)?;
    check_length("min_tread", ty.min_tread, 0.0)?;
    check_length("tread_depth", ty.tread_depth, tol::SHORT_CURVE_TOL)?;
    check_length("run_thickness", ty.run_thickness, 0.0)?;
    check_length(
        "landing_thickness",
        ty.landing_thickness,
        tol::SHORT_CURVE_TOL,
    )?;
    if let Some(s) = &ty.stringer {
        check_length("stringer_width", s.width, tol::SHORT_CURVE_TOL)?;
        check_length("stringer_depth", s.depth, tol::SHORT_CURVE_TOL)?;
    }
    if let Some(m) = ty.material {
        if !matches!(tx.element(m)?.body, ElementBody::Material(_)) {
            return Err(err(
                "ferro.model.not_a_material",
                format!("{m} is not a material"),
            )
            .on(m));
        }
    }
    Ok(())
}

/// A new name for type `id` of a kind: trimmed, not empty, not taken by
/// another type of that kind. Fails with `ferro.model.invalid_name` or
/// `ferro.model.duplicate_name`.
pub(crate) fn rename_type(
    tx: &Transaction,
    id: ElementId,
    name: &str,
    is_kind: fn(&Element) -> bool,
) -> Result<String, CommandError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(err("ferro.model.invalid_name", "a type needs a name").on(id));
    }
    if tx
        .doc()
        .elements()
        .any(|e| e.id != id && is_kind(e) && e.name.as_deref() == Some(name))
    {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{name:?} already exists"),
        )
        .on(id));
    }
    Ok(name.to_string())
}

/// Number of elements of type `type_id`.
pub(crate) fn instances_of_type(tx: &Transaction, type_id: ElementId) -> usize {
    tx.doc()
        .elements()
        .filter(|e| e.type_id == Some(type_id) && e.id != type_id)
        .count()
}

/// Edit a stair type in place (ADR 0018): it keeps its id and uid, and
/// every stair of the type regenerates. Omitted fields keep their value;
/// `stringer_width` / `stringer_depth` change the stringers (both are
/// needed on a type without stringers) and `monolithic: true` removes
/// them. Fails with `ferro.model.wrong_type`, `ferro.model.invalid_name`,
/// `ferro.model.duplicate_name` and the codes of [`CreateStairType`].
/// Returns `{element, instances}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetStairType {
    pub stair_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub max_riser: Option<Length>,
    #[serde(default)]
    pub min_tread: Option<Length>,
    #[serde(default)]
    pub tread_depth: Option<Length>,
    #[serde(default)]
    pub run_thickness: Option<Length>,
    #[serde(default)]
    pub landing_thickness: Option<Length>,
    #[serde(default)]
    pub stringer_width: Option<Length>,
    #[serde(default)]
    pub stringer_depth: Option<Length>,
    #[serde(default)]
    pub monolithic: bool,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for SetStairType {
    const NAME: &'static str = "set_stair_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.stair_type;
        let ElementBody::StairType(old) = &tx.element(id)?.body else {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{id} is not a stair type"),
            )
            .on(id));
        };
        let mut ty = old.clone();
        let name = match &self.name {
            Some(n) => Some(rename_type(tx, id, n, is_stair_type)?),
            None => None,
        };
        ty.max_riser = self.max_riser.unwrap_or(ty.max_riser);
        ty.min_tread = self.min_tread.unwrap_or(ty.min_tread);
        ty.tread_depth = self.tread_depth.unwrap_or(ty.tread_depth);
        ty.run_thickness = self.run_thickness.unwrap_or(ty.run_thickness);
        ty.landing_thickness = self.landing_thickness.unwrap_or(ty.landing_thickness);
        if self.monolithic {
            if self.stringer_width.is_some() || self.stringer_depth.is_some() {
                return Err(err(
                    "ferro.model.invalid_parameter_value",
                    "monolithic removes the stringers: give no stringer size with it",
                )
                .on(id));
            }
            ty.stringer = None;
        } else {
            ty.stringer = match (ty.stringer.take(), self.stringer_width, self.stringer_depth) {
                (s, None, None) => s,
                (Some(s), w, d) => Some(Stringer {
                    width: w.unwrap_or(s.width),
                    depth: d.unwrap_or(s.depth),
                }),
                (None, Some(width), Some(depth)) => Some(Stringer { width, depth }),
                (None, _, _) => {
                    return Err(err(
                        "ferro.model.invalid_parameter_value",
                        "give stringer_width and stringer_depth together on a stair type without stringers",
                    )
                    .on(id))
                }
            };
        }
        if self.material.is_some() {
            ty.material = self.material;
        }
        check_stair_type(tx, &ty).map_err(|e| e.on(id))?;
        tx.modify(id, |e| {
            if let Some(n) = name {
                e.name = Some(n);
            }
            e.body = ElementBody::StairType(ty);
            Ok(())
        })?;
        Ok(json!({ "element": id, "instances": instances_of_type(tx, id) }))
    }
}

/// One run of `create_stair` / `set_stair`: a straight run from `start` to
/// `end`, or a spiral run through `mid` (z ignored), walked upwards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RunInput {
    pub start: Point3,
    pub end: Point3,
    #[serde(default)]
    pub mid: Option<Point3>,
    /// Default 1200 mm.
    #[serde(default)]
    pub width: Option<Length>,
    #[serde(default)]
    pub location_line: Option<RunLocationLine>,
}

fn flat(p: Point3) -> Point3 {
    Point3::new(p.x, p.y, 0.0)
}

fn runs_of(input: &[RunInput]) -> Result<Vec<StairRun>, CommandError> {
    if input.is_empty() {
        return Err(err(
            "ferro.stair.invalid_run",
            "a stair needs at least one run",
        ));
    }
    input
        .iter()
        .map(|r| {
            let width = r.width.unwrap_or(Length::from_mm(DEFAULT_RUN_WIDTH));
            if !width.mm().is_finite() || width.mm() < tol::SHORT_CURVE_TOL {
                return Err(err(
                    "ferro.stair.invalid_run",
                    "a run must be at least 0.5 mm wide",
                ));
            }
            let curve = match r.mid {
                None => Curve::Line(Line::from_points(flat(r.start), flat(r.end))?),
                Some(m) => {
                    let arc = Arc::from_three_points(flat(r.start), flat(m), flat(r.end))?;
                    Curve::Arc(if arc.start().is_almost_equal(flat(r.start)) {
                        arc
                    } else {
                        arc.reversed()
                    })
                }
            };
            Ok(StairRun {
                path: vec![curve],
                width,
                location_line: r.location_line.unwrap_or_default(),
            })
        })
        .collect()
}

fn check_landings(landings: &[StairLanding], runs: usize) -> Result<(), CommandError> {
    if landings.len() > runs.saturating_sub(1) {
        return Err(err(
            "ferro.stair.invalid_run",
            format!(
                "{} landings given for {runs} runs (one between each pair of runs)",
                landings.len()
            ),
        ));
    }
    for l in landings {
        if let StairLanding::Outline { outline } = l {
            if outline.len() < 3 || outline.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
                return Err(err(
                    "ferro.stair.invalid_run",
                    "a landing outline needs 3 points",
                ));
            }
        }
    }
    Ok(())
}

/// The stair's layout summary for command output, when it regenerates.
fn summary(tx: &Transaction, id: ElementId) -> serde_json::Value {
    let Ok(e) = tx.element(id) else {
        return json!({ "element": id });
    };
    let ElementBody::Stair(s) = &e.body else {
        return json!({ "element": id });
    };
    match stair_layout(tx.doc(), e, s) {
        Ok(l) => json!({
            "element": id,
            "risers": l.riser_count,
            "riser_height_mm": l.riser_height,
            "runs": l.runs.iter().map(|r| json!({"risers": r.risers, "tread_mm": r.tread})).collect::<Vec<_>>(),
        }),
        Err(_) => json!({ "element": id }),
    }
}

/// Create a stair by component (Revit `StairsRun.CreateStraightRun` /
/// `CreateSpiralRun` and automatic landings): runs climb in order from
/// the level + `base_offset` to `top_level` (+ `top_offset`) or `height`
/// (default 3 m). The riser count is `riser_count` (0 or omitted = derived
/// from the type's maximum riser); risers are spread over the runs by
/// length. `landings[i]` joins run `i` to run `i + 1` (default automatic).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateStair {
    pub runs: Vec<RunInput>,
    #[serde(default)]
    pub landings: Vec<StairLanding>,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub base_offset: Length,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Length,
    #[serde(default)]
    pub riser_count: Option<u32>,
    #[serde(default)]
    pub stair_type: Option<ElementId>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateStair {
    const NAME: &'static str = "create_stair";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let runs = runs_of(&self.runs)?;
        check_landings(&self.landings, runs.len())?;
        check_length("base_offset", self.base_offset.abs(), 0.0)?;
        let top = top_of(
            tx,
            self.top_level,
            self.top_offset,
            self.height,
            DEFAULT_STAIR_HEIGHT,
        )?;
        let type_id = find_or_create_type(
            tx,
            self.stair_type,
            is_stair_type,
            "stair type",
            Category::Stairs,
            DEFAULT_STAIR_TYPE,
            || ElementBody::StairType(StairType::default()),
        )?;
        let id = tx.create(
            Category::Stairs,
            self.name.clone(),
            self.level,
            ElementBody::Stair(Stair {
                base_offset: self.base_offset,
                top,
                runs,
                landings: self.landings.clone(),
                riser_count: self.riser_count.filter(|n| *n > 0),
                geometry: Default::default(),
            }),
        )?;
        tx.modify(id, |e| {
            e.type_id = Some(type_id);
            Ok(())
        })?;
        Ok(summary(tx, id))
    }
}

/// Change a stair; omitted fields keep their value. `runs` replaces every
/// run (and `landings` every landing); `run` + `run_width` changes the
/// width of one run (0 = first, creation order). `riser_count` 0 derives
/// the count again. Top arguments work as in `set_wall`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetStair {
    pub stair: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub runs: Option<Vec<RunInput>>,
    #[serde(default)]
    pub landings: Option<Vec<StairLanding>>,
    #[serde(default)]
    pub run: Option<usize>,
    #[serde(default)]
    pub run_width: Option<Length>,
    #[serde(default)]
    pub base_offset: Option<Length>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Option<Length>,
    #[serde(default)]
    pub riser_count: Option<u32>,
}

impl Command for SetStair {
    const NAME: &'static str = "set_stair";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let runs = self.runs.as_deref().map(runs_of).transpose()?;
        if let Some(l) = self.top_level {
            check_level(tx, l)?;
        }
        if let Some(w) = self.run_width {
            if !w.mm().is_finite() || w.mm() < tol::SHORT_CURVE_TOL {
                return Err(err(
                    "ferro.stair.invalid_run",
                    "a run must be at least 0.5 mm wide",
                ));
            }
        }
        let s = self.clone();
        tx.modify(self.stair, |e| match &mut e.body {
            ElementBody::Stair(st) => {
                if let Some(r) = runs {
                    st.runs = r;
                }
                if let Some(l) = s.landings {
                    st.landings = l;
                }
                check_landings(&st.landings, st.runs.len())?;
                match (s.run, s.run_width) {
                    (Some(i), Some(w)) => match st.runs.get_mut(i) {
                        Some(r) => r.width = w,
                        None => {
                            return Err(err(
                                "ferro.stair.invalid_run",
                                format!("the stair has no run {i} (runs count from 0)"),
                            )
                            .on(e.id))
                        }
                    },
                    (None, None) => {}
                    _ => {
                        return Err(err(
                            "ferro.stair.invalid_run",
                            "give run and run_width together",
                        )
                        .on(e.id))
                    }
                }
                st.base_offset = s.base_offset.unwrap_or(st.base_offset);
                update_top(&mut st.top, s.top_level, s.top_offset, s.height);
                if let Some(n) = s.riser_count {
                    st.riser_count = (n > 0).then_some(n);
                }
                Ok(())
            }
            _ => Err(err("ferro.model.not_a_stair", "element is not a stair").on(e.id)),
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.stair, l)?;
        }
        Ok(summary(tx, self.stair))
    }
}
