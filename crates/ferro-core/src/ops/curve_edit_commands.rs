//! Curve edit commands (ADR 0014 §7, M7-7.11.7) on model curves: split,
//! trim, extend, merge, fillet, chamfer, blend, offset, rebuild and divide.
//! Lengths are mm, points model coordinates; each `NAME` is also the MCP
//! tool name.
//!
//! A command that cuts a model curve into pieces keeps the element for the
//! first piece (so its relationships stay) and makes a copy of it for each
//! other piece. Positions along a chain are fractions of its length or the
//! nearest point to a given point.

use super::{Command, CommandError, CommandOutput, Transaction};
use crate::algo::{
    self, BlendContinuity, CornerStyle, CurveEnd, CurveIntersection, ExtensionStyle,
};
use crate::geom::{Curve, CurveChain, GeomError, Plane};
use crate::math::{tol, Length, Point3, Vec3};
use crate::model::{ElementBody, ElementId, ModelCurve};
use serde::{Deserialize, Serialize};
use serde_json::json;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn invalid(msg: impl Into<String>) -> CommandError {
    err("ferro.model.invalid_curve_input", msg)
}

/// The chain of model curve `id`. Fails with `ferro.model.not_found` or
/// `ferro.model.not_a_model_curve`.
fn chain_of(tx: &Transaction, id: ElementId) -> Result<CurveChain, CommandError> {
    match &tx.element(id)?.body {
        ElementBody::ModelCurve(m) => Ok(CurveChain::from_curves(m.curves().to_vec())?),
        _ => Err(err(
            "ferro.model.not_a_model_curve",
            format!("{id} is not a model curve"),
        )
        .on(id)),
    }
}

/// Replace the chain of model curve `id`.
fn put(tx: &mut Transaction, id: ElementId, curves: Vec<Curve>) -> Result<(), CommandError> {
    let m = ModelCurve::from_curves(curves).map_err(|e| CommandError::from(e).on(id))?;
    tx.modify(id, |e| {
        e.body = ElementBody::ModelCurve(m);
        Ok(())
    })
}

/// A new model curve like `like` (category, level, host, name,
/// parameters) along `curves`.
fn spawn(
    tx: &mut Transaction,
    like: ElementId,
    curves: Vec<Curve>,
) -> Result<ElementId, CommandError> {
    let m = ModelCurve::from_curves(curves).map_err(|e| CommandError::from(e).on(like))?;
    let id = tx.duplicate(like)?;
    tx.modify(id, |e| {
        e.body = ElementBody::ModelCurve(m);
        Ok(())
    })?;
    Ok(id)
}

/// Store `pieces` as model curves: `id` keeps the first, copies take the
/// others; no piece deletes `id`. Returns the ids holding pieces.
fn store_pieces(
    tx: &mut Transaction,
    id: ElementId,
    pieces: Vec<Vec<Curve>>,
) -> Result<Vec<ElementId>, CommandError> {
    let mut it = pieces.into_iter();
    let Some(first) = it.next() else {
        tx.delete(id)?;
        return Ok(Vec::new());
    };
    put(tx, id, first)?;
    let mut out = vec![id];
    for p in it {
        out.push(spawn(tx, id, p)?);
    }
    Ok(out)
}

/// Parameter of `c` at arc length `s` (mm) from its start.
fn param_at(c: &Curve, s: f64) -> f64 {
    let l = c.length();
    if s <= 0.0 || l <= 0.0 {
        0.0
    } else if s >= l {
        1.0
    } else {
        algo::param_at_length(c, s).unwrap_or(s / l)
    }
}

/// Arc length (mm) from the chain start to parameter `t` of curve `i`.
fn length_to(chain: &CurveChain, i: usize, t: f64) -> f64 {
    let cs = chain.curves();
    cs[..i].iter().map(Curve::length).sum::<f64>() + cs[i].length_between(0.0, t)
}

/// Arc length (mm) along the chain of the point nearest `p`.
fn length_at_point(chain: &CurveChain, p: Point3) -> f64 {
    let mut best = (f64::INFINITY, 0.0);
    for (i, c) in chain.curves().iter().enumerate() {
        let t = c.closest_param(p);
        let d = c.point_at(t).distance_to(p);
        if d < best.0 {
            best = (d, length_to(chain, i, t));
        }
    }
    best.1
}

/// The part of `chain` between arc lengths `s0` < `s1` (mm); pieces
/// shorter than `SHORT_CURVE_TOL` at its ends are dropped.
fn sub_chain(chain: &CurveChain, s0: f64, s1: f64) -> Result<Vec<Curve>, GeomError> {
    let mut out = Vec::new();
    let mut start = 0.0;
    for c in chain.curves() {
        let l = c.length();
        let (a, b) = ((s0 - start).max(0.0), (s1 - start).min(l));
        start += l;
        if b - a < tol::SHORT_CURVE_TOL {
            continue;
        }
        if a <= tol::VERTEX_TOL && b >= l - tol::VERTEX_TOL {
            out.push(c.clone());
        } else {
            out.push(c.sub_curve(param_at(c, a), param_at(c, b))?);
        }
    }
    Ok(out)
}

/// `chain` cut at the arc lengths `cuts` (mm, any order). Cuts within
/// `SHORT_CURVE_TOL` of each other or of an open chain's ends are dropped.
/// An open chain cut k times gives k + 1 pieces, a closed one k (its seam
/// is not a cut).
fn cut_chain(chain: &CurveChain, cuts: &[f64]) -> Result<Vec<Vec<Curve>>, GeomError> {
    let total = chain.length();
    let closed = chain.is_closed();
    let mut cs: Vec<f64> = cuts
        .iter()
        .copied()
        .filter(|s| s.is_finite())
        .map(|s| s.clamp(0.0, total))
        .collect();
    cs.sort_by(f64::total_cmp);
    let mut kept: Vec<f64> = Vec::new();
    for s in cs {
        let near_end = !closed && (s < tol::SHORT_CURVE_TOL || total - s < tol::SHORT_CURVE_TOL);
        let near_prev = kept.last().is_some_and(|p| s - p < tol::SHORT_CURVE_TOL);
        if !near_end && !near_prev {
            kept.push(s);
        }
    }
    if closed && kept.len() > 1 && kept[0] + total - kept[kept.len() - 1] < tol::SHORT_CURVE_TOL {
        kept.pop();
    }
    if kept.is_empty() {
        return Ok(vec![chain.curves().to_vec()]);
    }
    if closed {
        let s0 = kept[0];
        let mut rotated = sub_chain(chain, s0, total)?;
        rotated.extend(sub_chain(chain, 0.0, s0)?);
        let open = CurveChain::from_curves(rotated)?;
        let rest: Vec<f64> = kept[1..].iter().map(|s| s - s0).collect();
        let mut bounds = vec![0.0];
        bounds.extend(rest);
        bounds.push(open.length());
        return bounds
            .windows(2)
            .map(|w| sub_chain(&open, w[0], w[1]))
            .filter(|p| p.as_ref().map_or(true, |v| !v.is_empty()))
            .collect();
    }
    let mut bounds = vec![0.0];
    bounds.extend(kept);
    bounds.push(total);
    bounds
        .windows(2)
        .map(|w| sub_chain(chain, w[0], w[1]))
        .filter(|p| p.as_ref().map_or(true, |v| !v.is_empty()))
        .collect()
}

/// Arc lengths (mm) along `chain` where `cutters` meet it.
fn cuts_by(chain: &CurveChain, cutters: &[Curve]) -> Vec<f64> {
    let mut out = Vec::new();
    for (i, c) in chain.curves().iter().enumerate() {
        for k in cutters {
            for x in algo::intersect_curve_curve(c, k) {
                match x {
                    CurveIntersection::Crossing { t_a, .. }
                    | CurveIntersection::Tangent { t_a, .. } => out.push(length_to(chain, i, t_a)),
                    CurveIntersection::Overlap { a, .. } => {
                        out.push(length_to(chain, i, a.0));
                        out.push(length_to(chain, i, a.1));
                    }
                }
            }
        }
    }
    out
}

/// The curves of the model curves `ids` (cutters, boundaries).
fn curves_of(tx: &Transaction, ids: &[ElementId]) -> Result<Vec<Curve>, CommandError> {
    let mut out = Vec::new();
    for id in ids {
        out.extend(chain_of(tx, *id)?.into_curves());
    }
    Ok(out)
}

fn need_some(ids: &[ElementId]) -> Result<(), CommandError> {
    if ids.is_empty() {
        return Err(err("ferro.ops.nothing_selected", "no model curves given"));
    }
    Ok(())
}

// ------------------------------------------------------------------ split

/// Split model curves (Rhino Split / Explode): at `params` (fractions of
/// each curve's length in (0, 1)), at the points of the curve nearest
/// `points`, or where the model curves `cutters` meet them. With none of
/// these, each chain is split into its curves. Output: `elements` (every
/// piece; each input keeps its first piece).
///
/// Fails with `ferro.ops.nothing_selected`, `ferro.model.not_found`,
/// `ferro.model.not_a_model_curve`, `ferro.geom.short_curve` (a piece under
/// 0.5 mm) and `ferro.model.invalid_curve_input` (a param outside (0, 1)).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplitCurves {
    pub curves: Vec<ElementId>,
    #[serde(default)]
    pub params: Vec<f64>,
    #[serde(default)]
    pub points: Vec<Point3>,
    #[serde(default)]
    pub cutters: Vec<ElementId>,
}

impl Command for SplitCurves {
    const NAME: &'static str = "split_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        need_some(&self.curves)?;
        if self
            .params
            .iter()
            .any(|t| !(t.is_finite() && *t > 0.0 && *t < 1.0))
        {
            return Err(invalid(
                "split params are fractions of the length in (0, 1)",
            ));
        }
        let cutters = curves_of(tx, &self.cutters)?;
        let explode = self.params.is_empty() && self.points.is_empty() && self.cutters.is_empty();
        let mut out = Vec::new();
        for id in &self.curves {
            let chain = chain_of(tx, *id)?;
            let pieces = if explode {
                chain.curves().iter().map(|c| vec![c.clone()]).collect()
            } else {
                let total = chain.length();
                let mut cuts: Vec<f64> = self.params.iter().map(|t| t * total).collect();
                cuts.extend(self.points.iter().map(|p| length_at_point(&chain, *p)));
                let others: Vec<Curve> = if self.cutters.contains(id) {
                    curves_of(
                        tx,
                        &self
                            .cutters
                            .iter()
                            .copied()
                            .filter(|c| c != id)
                            .collect::<Vec<_>>(),
                    )?
                } else {
                    cutters.clone()
                };
                cuts.extend(cuts_by(&chain, &others));
                cut_chain(&chain, &cuts).map_err(|e| CommandError::from(e).on(*id))?
            };
            out.extend(store_pieces(tx, *id, pieces)?);
        }
        Ok(json!({ "elements": out }))
    }
}

// ------------------------------------------------------------------ trim

/// One trim: the model curve and a point on the part to remove.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvePick {
    pub curve: ElementId,
    pub point: Point3,
}

/// Trim model curves (Rhino Trim): each pick removes the part of its curve
/// nearest `point`, the parts being bounded by where the `cutters` meet the
/// curve. A curve left with nothing is deleted. Output: `elements` (the
/// curves holding the kept parts), `deleted`.
///
/// Fails with `ferro.geom.no_intersection` (no cutter meets the curve away
/// from its ends), `ferro.ops.nothing_selected`, `ferro.model.not_found`
/// and `ferro.model.not_a_model_curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TrimCurves {
    pub picks: Vec<CurvePick>,
    pub cutters: Vec<ElementId>,
}

impl Command for TrimCurves {
    const NAME: &'static str = "trim_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        if self.picks.is_empty() || self.cutters.is_empty() {
            return Err(err(
                "ferro.ops.nothing_selected",
                "trim needs picks and cutters",
            ));
        }
        let mut cutters = Vec::new();
        for c in &self.cutters {
            cutters.push((*c, chain_of(tx, *c)?.into_curves()));
        }
        let (mut kept, mut deleted) = (Vec::new(), Vec::new());
        for pick in &self.picks {
            let id = pick.curve;
            if deleted.contains(&id) {
                continue;
            }
            let chain = chain_of(tx, id)?;
            let others: Vec<Curve> = cutters
                .iter()
                .filter(|(c, _)| *c != id)
                .flat_map(|(_, cs)| cs.iter().cloned())
                .collect();
            let cuts = cuts_by(&chain, &others);
            let pieces = cut_chain(&chain, &cuts).map_err(|e| CommandError::from(e).on(id))?;
            if pieces.len() < 2 {
                return Err(err(
                    "ferro.geom.no_intersection",
                    "no cutter meets the curve away from its ends",
                )
                .on(id));
            }
            let probe = pieces_chains(&pieces)?;
            let remove = probe
                .iter()
                .enumerate()
                .map(|(i, c)| (i, distance_to_chain(c, pick.point)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map_or(0, |(i, _)| i);
            let rest: Vec<Vec<Curve>> = pieces
                .into_iter()
                .enumerate()
                .filter(|(i, _)| *i != remove)
                .map(|(_, p)| p)
                .collect();
            let ids = store_pieces(tx, id, rest)?;
            if ids.is_empty() {
                deleted.push(id);
                kept.retain(|k| *k != id);
            } else {
                for k in ids {
                    if !kept.contains(&k) {
                        kept.push(k);
                    }
                }
            }
        }
        Ok(json!({ "elements": kept, "deleted": deleted }))
    }
}

fn pieces_chains(pieces: &[Vec<Curve>]) -> Result<Vec<CurveChain>, CommandError> {
    pieces
        .iter()
        .map(|p| CurveChain::from_curves(p.clone()).map_err(CommandError::from))
        .collect()
}

fn distance_to_chain(chain: &CurveChain, p: Point3) -> f64 {
    chain
        .curves()
        .iter()
        .map(|c| c.point_at(c.closest_param(p)).distance_to(p))
        .fold(f64::INFINITY, f64::min)
}

// ------------------------------------------------------------------ extend

/// Extend model curves at `curve_end` (`start` or `end`; Rhino Extend):
/// by `length` (mm), or to
/// the first of the model curves `boundaries` the extension meets, in
/// `style` (`line`, `arc` or `smooth`, default `smooth`). Output: `elements`.
///
/// Fails with `ferro.model.invalid_curve_input` (not exactly one of
/// `length` and `boundaries`), `ferro.geom.no_intersection` (no boundary
/// met), `ferro.geom.degenerate` (a closed curve, a length not positive),
/// `ferro.ops.nothing_selected`, `ferro.model.not_found` and
/// `ferro.model.not_a_model_curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExtendCurves {
    pub curves: Vec<ElementId>,
    pub curve_end: CurveEnd,
    #[serde(default)]
    pub length: Option<Length>,
    #[serde(default)]
    pub boundaries: Vec<ElementId>,
    #[serde(default = "smooth")]
    pub style: ExtensionStyle,
}

fn smooth() -> ExtensionStyle {
    ExtensionStyle::Smooth
}

impl Command for ExtendCurves {
    const NAME: &'static str = "extend_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        need_some(&self.curves)?;
        if self.length.is_some() == !self.boundaries.is_empty() {
            return Err(invalid("give exactly one of length or boundaries"));
        }
        for id in &self.curves {
            let chain = chain_of(tx, *id)?;
            if chain.is_closed() {
                return Err(err("ferro.geom.degenerate", "a closed curve has no end").on(*id));
            }
            let mut cs = chain.into_curves();
            let k = match self.curve_end {
                CurveEnd::Start => 0,
                CurveEnd::End => cs.len() - 1,
            };
            let bounds: Vec<Curve> = curves_of(
                tx,
                &self
                    .boundaries
                    .iter()
                    .copied()
                    .filter(|b| b != id)
                    .collect::<Vec<_>>(),
            )?;
            let ext = match self.length {
                Some(l) => algo::extend_curve_by_length(&cs[k], self.curve_end, l.mm(), self.style),
                None => algo::extend_curve_to_boundary(&cs[k], self.curve_end, &bounds, self.style),
            }
            .map_err(|e| CommandError::from(e).on(*id))?;
            cs[k] = ext;
            put(tx, *id, cs)?;
        }
        Ok(json!({ "elements": self.curves }))
    }
}

// ------------------------------------------------------------------ merge

/// Merge touching model curves into chains (Rhino Join; `join` is a
/// relationship in Ferro): ends within `VERTEX_TOL` are merged, curves
/// reversed as needed, closed curves left alone. Each chain keeps the
/// first of its curves' elements; the others are deleted. Output:
/// `elements` (the merged curves), `deleted`.
///
/// Fails with `ferro.ops.nothing_selected`, `ferro.model.not_found` and
/// `ferro.model.not_a_model_curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MergeCurves {
    pub curves: Vec<ElementId>,
}

impl Command for MergeCurves {
    const NAME: &'static str = "merge_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        need_some(&self.curves)?;
        let mut ids = Vec::new();
        for id in &self.curves {
            if !ids.contains(id) {
                ids.push(*id);
            }
        }
        let chains = ids
            .iter()
            .map(|id| chain_of(tx, *id))
            .collect::<Result<Vec<_>, _>>()?;
        let merged = algo::merge_chains(&chains)?;
        let (mut kept, mut deleted) = (Vec::new(), Vec::new());
        for (chain, members) in merged {
            let keep = ids[members[0]];
            if members.len() > 1 {
                put(tx, keep, chain.into_curves())?;
            }
            kept.push(keep);
            for m in &members[1..] {
                tx.delete(ids[*m])?;
                deleted.push(ids[*m]);
            }
        }
        Ok(json!({ "elements": kept, "deleted": deleted }))
    }
}

// ------------------------------------------------------------------ corners

/// The index of the curve of `chain` nearest `p`.
fn nearest_curve(chain: &CurveChain, p: Point3) -> usize {
    chain
        .curves()
        .iter()
        .enumerate()
        .map(|(i, c)| (i, c.point_at(c.closest_param(p)).distance_to(p)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map_or(0, |(i, _)| i)
}

/// What a two-curve fillet or chamfer cuts: the curves, their picks and
/// the curve index picked in each chain.
struct Corner {
    a: (ElementId, CurveChain, usize, Point3),
    b: (ElementId, CurveChain, usize, Point3),
}

fn corner(
    tx: &Transaction,
    curves: &[ElementId],
    picks: &[Point3],
) -> Result<Corner, CommandError> {
    let [a, b] = curves else {
        return Err(invalid("give one model curve (its corners) or two"));
    };
    if a == b {
        return Err(invalid(
            "give two different model curves, or one for its corners",
        ));
    }
    if !(picks.is_empty() || picks.len() == 2) {
        return Err(invalid("give no picks or one pick per curve"));
    }
    let side =
        |id: ElementId, k: usize| -> Result<(ElementId, CurveChain, usize, Point3), CommandError> {
            let ch = chain_of(tx, id)?;
            let p = picks.get(k).copied().unwrap_or_else(|| ch.point_at(0.5));
            let i = nearest_curve(&ch, p);
            Ok((id, ch, i, p))
        };
    Ok(Corner {
        a: side(*a, 0)?,
        b: side(*b, 1)?,
    })
}

/// Store a two-curve corner cut: each curve replaced by its trimmed part,
/// the corner piece a new model curve (or, with `join`, everything merged
/// into the first curve, the second deleted).
fn store_corner(
    tx: &mut Transaction,
    c: Corner,
    cut: algo::CornerCut,
    join: bool,
) -> Result<CommandOutput, CommandError> {
    let (ida, cha, ia, _) = c.a;
    let (idb, chb, ib, _) = c.b;
    let mut ca = cha.into_curves();
    ca[ia] = cut.first;
    let mut cb = chb.into_curves();
    cb[ib] = cut.second;
    if join {
        let mut parts = vec![CurveChain::from_curves(ca)?, CurveChain::from_curves(cb)?];
        if let Some(k) = cut.corner {
            parts.insert(1, CurveChain::from_curves(vec![k])?);
        }
        let merged = algo::merge_chains(&parts)?;
        let [(chain, _)] = merged.as_slice() else {
            return Err(err(
                "ferro.geom.loop_not_connected",
                "the trimmed curves do not meet end to end, so they cannot be joined",
            )
            .on(ida));
        };
        put(tx, ida, chain.curves().to_vec())?;
        tx.delete(idb)?;
        return Ok(json!({ "elements": [ida], "deleted": [idb] }));
    }
    put(tx, ida, ca)?;
    put(tx, idb, cb)?;
    let mut out = vec![ida];
    if let Some(k) = cut.corner {
        out.push(spawn(tx, ida, vec![k])?);
    }
    out.push(idb);
    Ok(json!({ "elements": out, "deleted": [] }))
}

/// A plane for corner and offset commands: through `point` with `normal`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurvePlane {
    pub point: Point3,
    pub normal: Vec3,
}

impl CurvePlane {
    fn plane(&self) -> Result<Plane, CommandError> {
        let n = self
            .normal
            .normalize()
            .ok_or_else(|| err("ferro.geom.degenerate", "the plane normal is zero"))?;
        Ok(Plane::from_origin_normal(self.point, n))
    }
}

/// Fillet model curves (Rhino Fillet / FilletCorners): two curves are
/// trimmed (lines extended when they do not reach) and joined by an arc of
/// `radius` tangent to both, at the corner nearest the `picks` (default:
/// each curve's middle); one curve has every sharp corner filleted. A
/// radius of 0 trims the curves to meet. `plane` defaults to the curves'
/// own. With `join` the result is one model curve. Output: `elements`
/// (first curve, the arc, second curve), `deleted`.
///
/// Fails with `ferro.geom.no_intersection`, `ferro.geom.fillet_too_large`,
/// `ferro.geom.not_planar`, `ferro.geom.invalid_radius`,
/// `ferro.geom.loop_not_connected` (a trimmed curve inside a chain),
/// `ferro.model.invalid_curve_input`, `ferro.model.not_found` and
/// `ferro.model.not_a_model_curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FilletCurves {
    pub curves: Vec<ElementId>,
    pub radius: Length,
    #[serde(default)]
    pub picks: Vec<Point3>,
    #[serde(default)]
    pub plane: Option<CurvePlane>,
    #[serde(default)]
    pub join: bool,
}

impl Command for FilletCurves {
    const NAME: &'static str = "fillet_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        need_some(&self.curves)?;
        let plane = self.plane.map(|p| p.plane()).transpose()?;
        if let [id] = self.curves[..] {
            let chain = chain_of(tx, id)?;
            let r = algo::fillet_chain_corners(&chain, self.radius.mm(), plane.as_ref())
                .map_err(|e| CommandError::from(e).on(id))?;
            put(tx, id, r.into_curves())?;
            return Ok(json!({ "elements": [id], "deleted": [] }));
        }
        let c = corner(tx, &self.curves, &self.picks)?;
        let cut = algo::fillet_curves(
            &c.a.1.curves()[c.a.2],
            &c.b.1.curves()[c.b.2],
            self.radius.mm(),
            c.a.3,
            c.b.3,
            plane.as_ref(),
        )?;
        store_corner(tx, c, cut, self.join)
    }
}

/// Chamfer model curves (Rhino Chamfer): as [`FilletCurves`], with a line
/// cutting `distance` mm along the first curve and `second_distance`
/// (default `distance`) along the second from their corner. Fails as
/// [`FilletCurves`], `ferro.geom.degenerate` for a negative distance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChamferCurves {
    pub curves: Vec<ElementId>,
    pub distance: Length,
    #[serde(default)]
    pub second_distance: Option<Length>,
    #[serde(default)]
    pub picks: Vec<Point3>,
    #[serde(default)]
    pub join: bool,
}

impl Command for ChamferCurves {
    const NAME: &'static str = "chamfer_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        need_some(&self.curves)?;
        let d1 = self.distance.mm();
        let d2 = self.second_distance.map_or(d1, |d| d.mm());
        if let [id] = self.curves[..] {
            let chain = chain_of(tx, id)?;
            let r = algo::chamfer_chain_corners(&chain, d1, d2)
                .map_err(|e| CommandError::from(e).on(id))?;
            put(tx, id, r.into_curves())?;
            return Ok(json!({ "elements": [id], "deleted": [] }));
        }
        let c = corner(tx, &self.curves, &self.picks)?;
        let cut = algo::chamfer_curves(
            &c.a.1.curves()[c.a.2],
            &c.b.1.curves()[c.b.2],
            d1,
            d2,
            c.a.3,
            c.b.3,
        )?;
        store_corner(tx, c, cut, self.join)
    }
}

// ------------------------------------------------------------------ blend

/// One end of a model curve.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurveEndRef {
    pub curve: ElementId,
    pub end: CurveEnd,
}

/// Add a blend curve (Rhino BlendCrv) from the `first` curve end to the
/// `second`, leaving and entering along the curves with `continuity` `g1`
/// (cubic) or `g2` (quintic, default); `bulges` (default `[1, 1]`) scale
/// how far it runs along each end tangent. The blend is a new model curve
/// like the first. Output: `element`, `length_mm`.
///
/// Fails with `ferro.geom.degenerate` (the ends coincide, a bulge not
/// positive), `ferro.model.invalid_curve_input` (a closed curve),
/// `ferro.model.not_found` and `ferro.model.not_a_model_curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BlendCurves {
    pub first: CurveEndRef,
    pub second: CurveEndRef,
    #[serde(default = "g2")]
    pub continuity: BlendContinuity,
    #[serde(default)]
    pub bulges: Option<[f64; 2]>,
}

fn g2() -> BlendContinuity {
    BlendContinuity::G2
}

impl Command for BlendCurves {
    const NAME: &'static str = "blend_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let end_curve = |r: &CurveEndRef| -> Result<Curve, CommandError> {
            let ch = chain_of(tx, r.curve)?;
            if ch.is_closed() {
                return Err(invalid("a closed curve has no end to blend from").on(r.curve));
            }
            let cs = ch.into_curves();
            Ok(match r.end {
                CurveEnd::Start => cs[0].clone(),
                CurveEnd::End => cs[cs.len() - 1].clone(),
            })
        };
        let (a, b) = (end_curve(&self.first)?, end_curve(&self.second)?);
        let [ba, bb] = self.bulges.unwrap_or([1.0, 1.0]);
        let n = algo::blend_curves(
            &a,
            self.first.end,
            &b,
            self.second.end,
            self.continuity,
            ba,
            bb,
        )?;
        let id = spawn(tx, self.first.curve, vec![Curve::Nurbs(n)])?;
        tx.modify(id, |e| {
            e.name = None;
            Ok(())
        })?;
        let length = chain_of(tx, id)?.length();
        Ok(json!({ "element": id, "length_mm": length }))
    }
}

// ------------------------------------------------------------------ offset

/// Offset model curves on a plane (Rhino OffsetCrv): by `distance` mm
/// (positive: to the left looking along the curve, with the plane normal
/// up), or to both sides with `both_sides` (and `cap` to close an open
/// curve's offsets into one loop). Corners where the offsets part are
/// joined by `corners` (`sharp` default, `round`, `chamfer`). `plane`
/// defaults to the curve's own plane with its normal pointing up (+Z side),
/// or the horizontal plane through a straight curve. NURBS offsets are fitted within `fit_tol` (default
/// 0.01 mm). The offsets are new model curves. Output: `elements`.
///
/// Fails with `ferro.geom.not_planar`, `ferro.geom.offset_too_large`,
/// `ferro.geom.fit_failed`, `ferro.geom.degenerate` (a distance of 0),
/// `ferro.ops.nothing_selected`, `ferro.model.not_found` and
/// `ferro.model.not_a_model_curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OffsetCurves {
    pub curves: Vec<ElementId>,
    pub distance: Length,
    #[serde(default)]
    pub plane: Option<CurvePlane>,
    #[serde(default)]
    pub both_sides: bool,
    #[serde(default)]
    pub cap: bool,
    #[serde(default = "sharp")]
    pub corners: CornerStyle,
    #[serde(default)]
    pub fit_tol: Option<Length>,
}

fn sharp() -> CornerStyle {
    CornerStyle::Sharp
}

impl Command for OffsetCurves {
    const NAME: &'static str = "offset_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        need_some(&self.curves)?;
        let fit = self.fit_tol.map_or(tol::VERTEX_TOL, |f| f.mm());
        let mut out = Vec::new();
        for id in &self.curves {
            let chain = chain_of(tx, *id)?;
            let plane = match &self.plane {
                Some(p) => p.plane()?,
                None => match chain.plane() {
                    Ok(p) if p.normal().as_vec().z < 0.0 => p.reversed(),
                    Ok(p) => p,
                    Err(GeomError::Degenerate) => {
                        Plane::from_origin_normal(chain.start(), crate::math::UnitVec3::Z)
                    }
                    Err(e) => return Err(CommandError::from(e).on(*id)),
                },
            };
            let d = self.distance.mm();
            let results = if self.both_sides {
                algo::offset_chain_both_sides(&chain, d, &plane, self.corners, self.cap, fit)
            } else {
                algo::offset_chain(&chain, d, &plane, self.corners, fit).map(|c| vec![c])
            }
            .map_err(|e| CommandError::from(e).on(*id))?;
            for r in results {
                out.push(spawn(tx, *id, r.into_curves())?);
            }
        }
        Ok(json!({ "elements": out }))
    }
}

// ------------------------------------------------------------------ rebuild

/// Rebuild model curves (Rhino Rebuild / SimplifyCrv): each curve of a
/// chain becomes a NURBS curve of `degree` (default 3) with `point_count`
/// control points, ends kept; or with `simplify`, a curve within `fit_tol`
/// (default 0.01 mm) of a line or arc becomes that exact line or arc.
/// Output: `elements`, `deviation_mm` (largest deviation found).
///
/// Fails with `ferro.model.invalid_curve_input` (no `point_count` without
/// `simplify`), `ferro.geom.invalid_nurbs`, `ferro.geom.degenerate`,
/// `ferro.ops.nothing_selected`, `ferro.model.not_found` and
/// `ferro.model.not_a_model_curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RebuildCurves {
    pub curves: Vec<ElementId>,
    #[serde(default)]
    pub point_count: Option<u32>,
    #[serde(default)]
    pub degree: Option<u32>,
    #[serde(default)]
    pub simplify: bool,
    #[serde(default)]
    pub fit_tol: Option<Length>,
}

impl Command for RebuildCurves {
    const NAME: &'static str = "rebuild_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        need_some(&self.curves)?;
        if !self.simplify && self.point_count.is_none() {
            return Err(invalid("give point_count, or simplify"));
        }
        let fit = self.fit_tol.map_or(tol::VERTEX_TOL, |f| f.mm());
        let mut deviation: f64 = 0.0;
        for id in &self.curves {
            let chain = chain_of(tx, *id)?;
            let mut cs = Vec::new();
            for c in chain.curves() {
                if self.simplify {
                    cs.push(
                        algo::simplify_curve(c, fit).map_err(|e| CommandError::from(e).on(*id))?,
                    );
                } else {
                    let n = self.point_count.unwrap_or(4) as usize;
                    let d = self.degree.unwrap_or(3) as usize;
                    let r =
                        algo::rebuild_curve(c, n, d).map_err(|e| CommandError::from(e).on(*id))?;
                    deviation = deviation.max(r.deviation);
                    cs.push(Curve::Nurbs(r.curve));
                }
            }
            put(tx, *id, cs)?;
        }
        Ok(json!({ "elements": self.curves, "deviation_mm": deviation }))
    }
}

// ------------------------------------------------------------------ divide

/// Divide model curves (Rhino Divide / DivideByLength) into `count` parts
/// of equal length, or every `length` mm from the start. Returns the
/// division `points` per curve (both ends included for `count`; marks for
/// snaps and arrays; ADR 0014 §6.4); with `split` the curves are also split
/// there. Output: `points` (one list per curve), `elements` (with `split`).
///
/// Fails with `ferro.model.invalid_curve_input` (not exactly one of `count`
/// and `length`), `ferro.geom.degenerate` (a count of 0, a length not above
/// 0.01 mm), `ferro.ops.nothing_selected`, `ferro.model.not_found` and
/// `ferro.model.not_a_model_curve`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DivideCurves {
    pub curves: Vec<ElementId>,
    #[serde(default)]
    pub count: Option<u32>,
    #[serde(default)]
    pub length: Option<Length>,
    #[serde(default)]
    pub split: bool,
}

impl Command for DivideCurves {
    const NAME: &'static str = "divide_curves";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        need_some(&self.curves)?;
        if self.count.is_some() == self.length.is_some() {
            return Err(invalid("give exactly one of count or length"));
        }
        let (mut points, mut elements) = (Vec::new(), Vec::new());
        for id in &self.curves {
            let chain = chain_of(tx, *id)?;
            let total = chain.length();
            let marks: Vec<f64> = match (self.count, self.length) {
                (Some(0), _) => {
                    return Err(err("ferro.geom.degenerate", "divide into at least 1 part").on(*id))
                }
                (Some(n), _) => {
                    let n = n as usize;
                    let last = if chain.is_closed() { n - 1 } else { n };
                    (0..=last).map(|k| total * k as f64 / n as f64).collect()
                }
                (None, Some(l)) => {
                    let l = l.mm();
                    if !(l.is_finite() && l > tol::VERTEX_TOL) {
                        return Err(err(
                            "ferro.geom.degenerate",
                            "divide length must be above 0.01 mm",
                        )
                        .on(*id));
                    }
                    let steps = ((total + tol::VERTEX_TOL) / l).floor() as usize;
                    if steps > 100_000 {
                        return Err(err("ferro.geom.degenerate", "too many divisions").on(*id));
                    }
                    (0..=steps).map(|k| l * k as f64).collect()
                }
                (None, None) => Vec::new(),
            };
            let pts: Vec<Point3> = marks.iter().map(|s| point_at_length(&chain, *s)).collect();
            points.push(pts);
            if self.split {
                let pieces =
                    cut_chain(&chain, &marks).map_err(|e| CommandError::from(e).on(*id))?;
                elements.extend(store_pieces(tx, *id, pieces)?);
            }
        }
        if self.split {
            Ok(json!({ "points": points, "elements": elements }))
        } else {
            Ok(json!({ "points": points }))
        }
    }
}

/// The point at arc length `s` (mm) along the chain.
fn point_at_length(chain: &CurveChain, s: f64) -> Point3 {
    let mut left = s.max(0.0);
    let cs = chain.curves();
    for (i, c) in cs.iter().enumerate() {
        let l = c.length();
        if left <= l || i + 1 == cs.len() {
            return c.point_at(param_at(c, left.min(l)));
        }
        left -= l;
    }
    chain.end()
}
