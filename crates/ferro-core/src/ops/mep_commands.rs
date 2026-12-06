//! MEP commands (ADR 0019 §9): pipes, ducts, cable trays, conduits and flex
//! curves with their types, connections, caps, fittings and systems. Every
//! command that creates or changes MEP curves resolves the nodes it touched
//! (§7.5) and makes connected elements follow (§7.6) in its transaction.
//! Lengths mm, angles radians; each `NAME` is also the MCP tool name.

use super::commands::{Command, CommandOutput};
use super::family_commands::{LoadFamily, ReloadValues};
use super::{CommandError, Failure, Transaction};
use crate::geom::{Curve, Line};
use crate::math::{tol, Angle, Point3, Vec3};
use crate::model::family_instance::FamilyInstance;
use crate::model::mep::curve::{
    allowed_shapes, domain_of, fitting_category, is_flex, resolve_size, MepSize, WidthHeight,
};
use crate::model::mep::fitting::{builtin_fitting, builtin_set, part_type_of};
use crate::model::mep::resolve::{self, node_of, node_point, NodeEnd, NodePlan, Target};
use crate::model::mep::{
    self, connectors_of, keys, Covering, FittingPartType, HorizontalJustification, JunctionKind,
    MepCurve, MepCurveType, MepSegment, MepShape, MepSystem, MepSystemType, Routing, RoutingRule,
    SegmentSize, SystemClassification, VerticalJustification,
};
use crate::model::{Category, Document, ElementBody, ElementId, ParamValue};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

// ---------------------------------------------------------------- defaults

/// Default name of the type created on demand for a curve category and
/// size shape.
pub fn default_type_name(cat: Category, shape: MepShape) -> &'static str {
    match (cat, shape) {
        (Category::DuctCurves, MepShape::Round) => "Round Duct",
        (Category::DuctCurves, MepShape::Oval) => "Oval Duct",
        (Category::DuctCurves, _) => "Rectangular Duct",
        (Category::FlexDuctCurves, MepShape::Rectangular) => "Flex Rectangular",
        (Category::FlexDuctCurves, _) => "Flex Round",
        (Category::FlexPipeCurves, _) => "Flex Pipe",
        (Category::CableTrays, _) => "Ladder Cable Tray",
        (Category::Conduits, _) => "Conduit",
        _ => "Standard",
    }
}

/// Default size of a new curve of this category and shape (mm).
pub fn default_size(cat: Category, shape: MepShape) -> MepSize {
    match (cat, shape) {
        (Category::DuctCurves | Category::FlexDuctCurves, MepShape::Round) => {
            MepSize::Round { diameter: 200.0 }
        }
        (Category::DuctCurves | Category::FlexDuctCurves, MepShape::Oval) => MepSize::Oval {
            oval: WidthHeight {
                width: 400.0,
                height: 200.0,
            },
        },
        (Category::DuctCurves | Category::FlexDuctCurves, _) => MepSize::Rectangular {
            width: 400.0,
            height: 200.0,
        },
        (Category::CableTrays, _) => MepSize::Rectangular {
            width: 300.0,
            height: 100.0,
        },
        (Category::Conduits, _) => MepSize::Round { diameter: 20.0 },
        _ => MepSize::Round { diameter: 50.0 },
    }
}

fn shape_of_size(s: &MepSize) -> MepShape {
    match s {
        MepSize::Round { .. } => MepShape::Round,
        MepSize::Rectangular { .. } => MepShape::Rectangular,
        MepSize::Oval { .. } => MepShape::Oval,
    }
}

/// Steel pipe segment (ISO 65 medium): DN 15 to DN 300 with outer and
/// inner diameters (mm).
pub fn default_pipe_segment() -> MepSegment {
    let rows = [
        (15.0, 21.3, 2.6),
        (20.0, 26.9, 2.6),
        (25.0, 33.7, 3.2),
        (32.0, 42.4, 3.2),
        (40.0, 48.3, 3.2),
        (50.0, 60.3, 3.6),
        (65.0, 76.1, 3.6),
        (80.0, 88.9, 4.0),
        (100.0, 114.3, 4.5),
        (125.0, 139.7, 5.0),
        (150.0, 168.3, 5.0),
        (200.0, 219.1, 6.3),
        (250.0, 273.0, 6.3),
        (300.0, 323.9, 7.1),
    ];
    MepSegment {
        material: "Steel".into(),
        schedule: "Medium".into(),
        sizes: rows
            .iter()
            .map(|(n, o, t)| SegmentSize {
                nominal: *n,
                inner: Some(o - 2.0 * t),
                outer: Some(*o),
            })
            .collect(),
        min: None,
        max: None,
    }
}

/// Drainage pipe segment (PVC-U): nominal diameters 50 to 150 (50, 75
/// and 100 from TCVN 4474) as PVC-U pipes per TCVN 8491-2 PN6 (outer
/// diameter and wall, mm); mapping provisional, see
/// docs/families/tcvn-sources.md.
pub fn drainage_pipe_segment() -> MepSegment {
    let rows = [
        (50.0, 50.0, 1.6),
        (75.0, 75.0, 2.3),
        (100.0, 110.0, 2.7),
        (125.0, 125.0, 3.1),
        (150.0, 160.0, 4.0),
    ];
    MepSegment {
        material: "PVC-U".into(),
        schedule: "PN 6".into(),
        sizes: rows
            .iter()
            .map(|(n, o, t)| SegmentSize {
                nominal: *n,
                inner: Some(o - 2.0 * t),
                outer: Some(*o),
            })
            .collect(),
        min: None,
        max: None,
    }
}

/// Conduit sizes 16 to 50 mm.
pub fn default_conduit_segment() -> MepSegment {
    MepSegment {
        material: "PVC".into(),
        schedule: "Medium".into(),
        sizes: [16.0, 20.0, 25.0, 32.0, 40.0, 50.0]
            .iter()
            .map(|n| SegmentSize {
                nominal: *n,
                inner: Some(n - 3.0),
                outer: Some(*n),
            })
            .collect(),
        min: None,
        max: None,
    }
}

/// The `Standard` type of a built-in fitting family, loading the family
/// in this transaction when it is not loaded yet.
fn builtin_type(
    tx: &mut Transaction,
    cat: Category,
    shape: MepShape,
    part: FittingPartType,
) -> Result<Option<ElementId>, CommandError> {
    let Some(pkg) = builtin_fitting(builtin_set(cat, shape), part) else {
        return Ok(None);
    };
    let uid = pkg.family.uid;
    let find = |doc: &Document| {
        doc.elements()
            .find(|e| e.as_family().is_some_and(|f| f.family.uid == uid))
            .map(|e| e.id)
    };
    let fam = match find(tx.doc()) {
        Some(f) => f,
        None => {
            LoadFamily {
                family: Box::new(pkg),
                types: None,
                values: ReloadValues::Keep,
                as_name: None,
            }
            .execute(tx)?;
            find(tx.doc())
                .ok_or_else(|| err("ferro.family.invalid_definition", "built-in fitting"))?
        }
    };
    Ok(crate::model::family_type::types_of(tx.doc(), fam)
        .first()
        .map(|t| t.id))
}

/// Routing preferences that use the built-in fittings of the category and
/// shape: elbow, tee, cross, transition and cap (no union, so in-line
/// curves of one size join directly).
pub fn builtin_routing(
    tx: &mut Transaction,
    cat: Category,
    shape: MepShape,
) -> Result<Routing, CommandError> {
    let mut rule = |p| -> Result<Vec<RoutingRule>, CommandError> {
        Ok(builtin_type(tx, cat, shape, p)?
            .map(|family_type| RoutingRule {
                family_type,
                min: None,
                max: None,
            })
            .into_iter()
            .collect())
    };
    Ok(Routing {
        elbow: rule(FittingPartType::Elbow)?,
        junction: rule(FittingPartType::Tee)?,
        junction_kind: JunctionKind::Tee,
        cross: rule(FittingPartType::Cross)?,
        transition: rule(FittingPartType::Transition)?,
        union: Vec::new(),
        cap: rule(FittingPartType::Cap)?,
    })
}

fn default_segments(cat: Category) -> Vec<MepSegment> {
    match cat {
        Category::PipeCurves => vec![default_pipe_segment()],
        Category::Conduits => vec![default_conduit_segment()],
        _ => Vec::new(),
    }
}

fn default_shape(cat: Category) -> MepShape {
    match cat {
        Category::DuctCurves => MepShape::Rectangular,
        Category::CableTrays => MepShape::Ladder,
        _ => MepShape::Round,
    }
}

fn is_curve_type_of(e: &crate::model::Element, cat: Category) -> bool {
    matches!(e.body, ElementBody::MepCurveType(_)) && e.category == cat
}

/// The type a new curve uses: `requested` (checked), else the default type
/// of the category for the size's shape, created on demand with the
/// built-in fittings.
fn find_or_create_type(
    tx: &mut Transaction,
    cat: Category,
    requested: Option<ElementId>,
    size: Option<&MepSize>,
) -> Result<ElementId, CommandError> {
    if let Some(t) = requested {
        if !is_curve_type_of(tx.element(t)?, cat) {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{t} is not a {} type", noun(cat)),
            )
            .on(t));
        }
        return Ok(t);
    }
    let mut shape = size.map(shape_of_size).unwrap_or(default_shape(cat));
    if cat == Category::CableTrays {
        shape = MepShape::Ladder;
    }
    if !allowed_shapes(cat).contains(&shape) {
        shape = default_shape(cat);
    }
    let name = default_type_name(cat, shape);
    if let Some(e) = tx
        .doc()
        .elements()
        .find(|e| is_curve_type_of(e, cat) && e.name.as_deref() == Some(name))
    {
        return Ok(e.id);
    }
    tx.create(
        cat,
        Some(name.into()),
        None,
        ElementBody::MepCurveType(MepCurveType {
            shape,
            segments: default_segments(cat),
            default_size: Some(default_size(cat, shape)),
            builtin_routing: true,
            ..Default::default()
        }),
    )
}

/// Fill the routing of the curve types of `curves` that still wait for the
/// built-in fittings (`MepCurveType::builtin_routing`), loading those
/// families in this transaction. Runs before a node is resolved.
fn prepare_routing(tx: &mut Transaction, curves: &[ElementId]) -> Result<(), CommandError> {
    let mut types: Vec<ElementId> = curves
        .iter()
        .filter_map(|c| tx.doc().get(*c)?.type_id)
        .collect();
    types.sort();
    types.dedup();
    for t in types {
        let (cat, shape) = match tx.doc().get(t) {
            Some(e) => match &e.body {
                ElementBody::MepCurveType(ct) if ct.builtin_routing => (e.category, ct.shape),
                _ => continue,
            },
            None => continue,
        };
        let routing = builtin_routing(tx, cat, shape)?;
        tx.modify(t, |e| {
            if let ElementBody::MepCurveType(ct) = &mut e.body {
                ct.routing = routing;
                ct.builtin_routing = false;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// The command noun of a curve category (`pipe`, `duct`, …).
pub fn noun(cat: Category) -> &'static str {
    match cat {
        Category::DuctCurves => "duct",
        Category::FlexDuctCurves => "flex duct",
        Category::FlexPipeCurves => "flex pipe",
        Category::CableTrays => "cable tray",
        Category::Conduits => "conduit",
        _ => "pipe",
    }
}

// ------------------------------------------------------------ plan apply

fn warn_all(tx: &mut Transaction, plan: &NodePlan, near: &[ElementId]) {
    for (code, m) in &plan.warnings {
        tx.warn(Failure::warning(code, m.clone(), near.to_vec()));
    }
}

/// Apply a node plan: create (or update in place) its fittings, then add
/// its connection rows. Returns the fittings.
fn apply_plan(tx: &mut Transaction, plan: &NodePlan) -> Result<Vec<ElementId>, CommandError> {
    let mut ids = Vec::new();
    for f in &plan.fittings {
        let id = match f.reuse {
            Some(r) => {
                let params = f.params.clone();
                let (p, rot, up, t) = (f.point, f.rotation, f.up, f.family_type);
                tx.modify(r, |e| {
                    e.type_id = Some(t);
                    if let ElementBody::FamilyInstance(fi) = &mut e.body {
                        fi.point = p;
                        fi.rotation = rot;
                        fi.up = Some(up);
                        // The plan places the fitting unflipped, as new ones.
                        fi.flip_facing = false;
                        fi.flip_hand = false;
                    }
                    e.params.extend(params);
                    Ok(())
                })?;
                r
            }
            None => {
                let id = tx.create(
                    f.category,
                    None,
                    f.level,
                    ElementBody::FamilyInstance(FamilyInstance {
                        point: f.point,
                        rotation: f.rotation,
                        up: Some(f.up),
                        flip_facing: false,
                        flip_hand: false,
                        host: None,
                        geometry: Default::default(),
                    }),
                )?;
                let (t, params) = (f.family_type, f.params.clone());
                tx.modify(id, |e| {
                    e.type_id = Some(t);
                    e.params.extend(params);
                    Ok(())
                })?;
                id
            }
        };
        ids.push(id);
    }
    let resolve_t = |t: Target| match t {
        Target::Element(id, i) => (id, i),
        Target::New(k, i) => (ids[k], i),
    };
    for (a, b) in &plan.rows {
        let (a, ia) = resolve_t(*a);
        let (b, ib) = resolve_t(*b);
        let exists = tx.doc().relationships().any(|r| {
            r.connectors.is_some()
                && ((r.elements == [a, b] && r.connectors == Some([ia, ib]))
                    || (r.elements == [b, a] && r.connectors == Some([ib, ia])))
        });
        if !exists {
            tx.add_connection(a, ia, b, ib)?;
        }
    }
    // Fittings follow their curves' covering (ADR 0019 amendment 5) on
    // every resolve: new fittings take it; a kept fitting only for a kind it
    // has none of, so a `set_parameter` override survives.
    if !ids.is_empty() {
        let mut curves: Vec<ElementId> = plan
            .rows
            .iter()
            .flat_map(|(a, b)| [*a, *b])
            .filter_map(|t| match t {
                Target::Element(id, _) => Some(id),
                Target::New(..) => None,
            })
            .filter(|id| {
                tx.doc()
                    .get(*id)
                    .is_some_and(|e| matches!(e.body, ElementBody::MepCurve(_)))
            })
            .collect();
        curves.sort();
        curves.dedup();
        let kept: BTreeSet<ElementId> = plan.fittings.iter().filter_map(|f| f.reuse).collect();
        for f in &ids {
            let lacks = |k: &str| {
                !kept.contains(f) || tx.doc().get(*f).is_some_and(|e| e.param(k).is_none())
            };
            let (ins, lin) = (
                lacks(keys::INSULATION_THICKNESS),
                lacks(keys::LINING_THICKNESS),
            );
            write_covering(tx, &curves, &[*f], ins, lin, false)?;
        }
    }
    Ok(ids)
}

/// Rows with connectors that involve `id`, by uid.
fn rows_of(doc: &Document, id: ElementId) -> Vec<crate::model::Uid> {
    doc.relationships()
        .filter(|r| r.connectors.is_some() && r.involves(id))
        .map(|r| r.uid)
        .collect()
}

/// Re-resolve the node of curve end `at` (ADR 0019 §7.6 step 3): the
/// fitting there (and a transition chained to it) and its rows are taken
/// out, then [`resolve::resolve_node`] runs again on the same curve ends.
/// With `keep`, a fitting of the same family type keeps its element.
fn reresolve(
    tx: &mut Transaction,
    at: NodeEnd,
    keep: bool,
) -> Result<Vec<ElementId>, CommandError> {
    let (ends, fitting) = node_of(tx.doc(), at);
    let point = match tx.element(at.curve)?.body {
        ElementBody::MepCurve(ref c) => node_point(c, at.end),
        _ => return Ok(Vec::new()),
    };
    prepare_routing(tx, &ends.iter().map(|e| e.curve).collect::<Vec<_>>())?;
    if let Some(change) = fitting.and_then(|f| resolve::open_tee_plan(tx.doc(), f, keep)) {
        return apply_change(tx, &change);
    }
    let mut gone: Vec<ElementId> = Vec::new();
    if let Some(f) = fitting {
        // Transitions chained after this fitting go too.
        for (o, _) in rows_of(tx.doc(), f)
            .iter()
            .filter_map(|u| tx.doc().relationship(*u))
            .filter_map(|r| r.elements.iter().find(|x| **x != f).copied())
            .map(|o| (o, ()))
            .collect::<Vec<_>>()
        {
            let chained = tx.doc().get(o).is_some_and(|oe| {
                part_type_of(tx.doc(), oe) == Some(FittingPartType::Transition)
                    && !matches!(oe.body, ElementBody::MepCurve(_))
            });
            if chained {
                gone.push(o);
            }
        }
        gone.push(f);
    }
    for g in &gone {
        for u in rows_of(tx.doc(), *g) {
            tx.remove_relationship(u)?;
        }
    }
    // Direct rows between the node's curve ends.
    let end_set: BTreeSet<NodeEnd> = ends.iter().copied().collect();
    let direct: Vec<crate::model::Uid> = tx
        .doc()
        .relationships()
        .filter(|r| match (r.connectors, r.elements.as_slice()) {
            (Some([i, j]), [a, b]) => {
                end_set.contains(&NodeEnd { curve: *a, end: i })
                    && end_set.contains(&NodeEnd { curve: *b, end: j })
            }
            _ => false,
        })
        .map(|r| r.uid)
        .collect();
    for u in direct {
        tx.remove_relationship(u)?;
    }
    let reuse = if keep { fitting } else { None };
    prepare_routing(tx, &ends.iter().map(|e| e.curve).collect::<Vec<_>>())?;
    let plan = resolve::resolve_node(tx.doc(), point, &ends, reuse);
    let kept = plan
        .fittings
        .iter()
        .filter_map(|f| f.reuse)
        .collect::<Vec<_>>();
    for g in gone {
        if !kept.contains(&g) && tx.doc().contains(g) {
            tx.delete(g)?;
        }
    }
    let near: Vec<ElementId> = ends.iter().map(|e| e.curve).collect();
    warn_all(tx, &plan, &near);
    apply_plan(tx, &plan)
}

/// Connected elements follow moved MEP elements (ADR 0019 §7.6): a fitting
/// joined to a moved curve end moves with it, the other curves joined to
/// that fitting stretch, and each touched node is re-resolved keeping its
/// fittings. A moved fitting stretches the curves joined to it. One level
/// deep.
pub(super) fn follow(
    tx: &mut Transaction,
    moved: &[ElementId],
    before: &Document,
) -> Result<(), CommandError> {
    let set: BTreeSet<ElementId> = moved.iter().copied().collect();
    let mut touched: BTreeSet<NodeEnd> = BTreeSet::new();
    let mut shifted: BTreeSet<ElementId> = BTreeSet::new();
    let end_moves = |doc: &Document, id: ElementId| -> Vec<(u32, Vec3)> {
        let (Some(a), Some(b)) = (before.get(id), doc.get(id)) else {
            return Vec::new();
        };
        match (&a.body, &b.body) {
            (ElementBody::MepCurve(x), ElementBody::MepCurve(y)) => (0..2u32)
                .map(|k| (k, node_point(y, k) - node_point(x, k)))
                .filter(|(_, v)| v.length() > tol::VERTEX_TOL)
                .collect(),
            _ => Vec::new(),
        }
    };
    for id in moved {
        let is_curve = matches!(
            tx.doc().get(*id).map(|e| &e.body),
            Some(ElementBody::MepCurve(_))
        );
        if is_curve {
            for (k, v) in end_moves(tx.doc(), *id) {
                for (o, oi) in resolve::connected_to(before, *id, k) {
                    if set.contains(&o) || !tx.doc().contains(o) {
                        continue;
                    }
                    let is_fitting = tx
                        .doc()
                        .get(o)
                        .is_some_and(|e| e.as_family_instance().is_some());
                    if is_fitting {
                        if shifted.insert(o) {
                            tx.modify(o, |e| {
                                if let ElementBody::FamilyInstance(fi) = &mut e.body {
                                    fi.point += v;
                                }
                                Ok(())
                            })?;
                            for (c, ci) in fitting_curves(before, o) {
                                if c != *id && !set.contains(&c) {
                                    stretch(tx, c, ci, v)?;
                                    touched.insert(NodeEnd { curve: c, end: ci });
                                }
                            }
                        }
                    } else {
                        stretch(tx, o, oi, v)?;
                        touched.insert(NodeEnd { curve: o, end: oi });
                    }
                }
                touched.insert(NodeEnd { curve: *id, end: k });
            }
        } else if let (Some(a), Some(b)) = (
            before.get(*id).and_then(|e| e.as_family_instance()),
            tx.doc().get(*id).and_then(|e| e.as_family_instance()),
        ) {
            let v = b.point - a.point;
            if v.length() > tol::VERTEX_TOL {
                for (c, ci) in fitting_curves(before, *id) {
                    if !set.contains(&c) {
                        stretch(tx, c, ci, v)?;
                        touched.insert(NodeEnd { curve: c, end: ci });
                    }
                }
            }
        }
    }
    let mut done: BTreeSet<NodeEnd> = BTreeSet::new();
    for at in touched {
        if done.contains(&at) || !tx.doc().contains(at.curve) {
            continue;
        }
        let (ends, _) = node_of(tx.doc(), at);
        done.extend(ends);
        reresolve(tx, at, true)?;
    }
    Ok(())
}

/// The curve ends joined to a fitting, by its connector order.
fn fitting_curves(doc: &Document, f: ElementId) -> Vec<(ElementId, u32)> {
    let mut out: Vec<(u32, ElementId, u32)> = Vec::new();
    for r in doc.relationships() {
        let (Some(idx), Some(pos)) = (r.connectors, r.elements.iter().position(|x| *x == f)) else {
            continue;
        };
        let o = r.elements[1 - pos];
        if doc
            .get(o)
            .is_some_and(|e| matches!(e.body, ElementBody::MepCurve(_)))
        {
            out.push((idx[pos], o, idx[1 - pos]));
        }
    }
    out.sort();
    out.into_iter().map(|(_, c, k)| (c, k)).collect()
}

/// Move end `k` of curve `c` by `v` (the curve stretches).
fn stretch(tx: &mut Transaction, c: ElementId, k: u32, v: Vec3) -> Result<(), CommandError> {
    let ElementBody::MepCurve(m) = &tx.element(c)?.body else {
        return Ok(());
    };
    let (mut s, mut e) = (m.curve.start(), m.curve.end());
    if k == 0 {
        s += v;
    } else {
        e += v;
    }
    let line = line_of(s, e).map_err(|x| x.on(c))?;
    tx.modify(c, |el| {
        if let ElementBody::MepCurve(m) = &mut el.body {
            m.curve = line;
        }
        Ok(())
    })
}

fn line_of(a: Point3, b: Point3) -> Result<Curve, CommandError> {
    if a.distance_to(b) + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
        return Err(err(
            "ferro.mep.curve_too_short",
            "an MEP curve must be at least 0.5 mm long",
        ));
    }
    Ok(Curve::Line(Line::from_points(a, b)?))
}

// ------------------------------------------------------------- arguments

/// A connector of an element; `connector` omitted = the nearest open one.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ConnectorRef {
    pub element: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connector: Option<u32>,
}

/// Which way a sloped run goes from its first point.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlopeDirection {
    Up,
    #[default]
    Down,
}

/// Points of a sloped run: after the first, each point's z follows the
/// slope along the plan distance; vertical segments keep their rise.
fn sloped(points: &[Point3], slope: f64, dir: SlopeDirection) -> Vec<Point3> {
    let sign = match dir {
        SlopeDirection::Up => 1.0,
        SlopeDirection::Down => -1.0,
    };
    let mut out = vec![points[0]];
    for w in points.windows(2) {
        let prev = *out.last().unwrap_or(&w[0]);
        let run = (w[1].x - w[0].x).hypot(w[1].y - w[0].y);
        let dz = if run < tol::VERTEX_TOL {
            w[1].z - w[0].z
        } else {
            sign * slope.tan() * run
        };
        out.push(Point3::new(w[1].x, w[1].y, prev.z + dz));
    }
    out
}

/// Section roll of each segment of a run (radians): `roll` for every
/// segment, plus, on a vertical segment, the turn that keeps the width axis
/// of the nearest non-vertical segment, so a rectangular section stays
/// continuous through risers and drops (their own frame is arbitrary).
fn vertical_rolls(points: &[Point3], roll: f64) -> Vec<f64> {
    use crate::model::mep::curve::section_frame;
    let dirs: Vec<Option<crate::math::UnitVec3>> = points
        .windows(2)
        .map(|w| (w[1] - w[0]).normalize())
        .collect();
    let vertical = |d: &Option<crate::math::UnitVec3>| {
        d.is_some_and(|d| d.as_vec().x.hypot(d.as_vec().y) < 1e-9)
    };
    (0..dirs.len())
        .map(|k| {
            let Some(d) = dirs[k].filter(|_| vertical(&dirs[k])) else {
                return roll;
            };
            let near = (0..k)
                .rev()
                .chain(k + 1..dirs.len())
                .find_map(|i| dirs[i].filter(|_| !vertical(&dirs[i])));
            let Some(n) = near else { return roll };
            let target = section_frame(n, roll).0;
            let (s0, u0) = section_frame(d, 0.0);
            target.dot(u0).atan2(target.dot(s0))
        })
        .collect()
}

/// Centre-line points of a run drawn with a justification: the body's
/// left or right edge, or its top or bottom, on the drawn line.
fn justified(
    points: &[Point3],
    h: HorizontalJustification,
    v: VerticalJustification,
    size: &MepSize,
) -> Vec<Point3> {
    let (w, ht) = match size {
        MepSize::Round { diameter } => (*diameter, *diameter),
        MepSize::Rectangular { width, height } => (*width, *height),
        MepSize::Oval { oval } => (oval.width, oval.height),
    };
    let dz = match v {
        VerticalJustification::Top => -ht * 0.5,
        VerticalJustification::Middle => 0.0,
        VerticalJustification::Bottom => ht * 0.5,
    };
    let side = match h {
        HorizontalJustification::Left => w * 0.5,
        HorizontalJustification::Center => 0.0,
        HorizontalJustification::Right => -w * 0.5,
    };
    let right = |a: Point3, b: Point3| -> Option<Vec3> {
        Vec3::new(b.y - a.y, -(b.x - a.x), 0.0)
            .normalize()
            .map(|u| u.as_vec())
    };
    let n = points.len();
    (0..n)
        .map(|i| {
            let p = points[i];
            let prev = (i > 0).then(|| right(points[i - 1], p)).flatten();
            let next = (i + 1 < n).then(|| right(p, points[i + 1])).flatten();
            let off = match (prev, next) {
                (Some(a), Some(b)) => {
                    let m = a + b;
                    let c = m.length() * 0.5;
                    if c < 1e-6 {
                        a
                    } else {
                        m * (1.0 / (2.0 * c * c))
                    }
                }
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => Vec3::ZERO,
            };
            p + off * side + Vec3::new(0.0, 0.0, dz)
        })
        .collect()
}

fn check_system_type(
    tx: &Transaction,
    cat: Category,
    st: Option<ElementId>,
) -> Result<(), CommandError> {
    let Some(st) = st else { return Ok(()) };
    let e = tx.element(st)?;
    let ElementBody::MepSystemType(t) = &e.body else {
        return Err(err(
            "ferro.model.wrong_type",
            format!("{st} is not an MEP system type"),
        )
        .on(st));
    };
    if t.classification.domain() != domain_of(cat) {
        return Err(err(
            "ferro.mep.domain_mismatch",
            format!(
                "a {} system type cannot go on a {}",
                t.classification.domain().name(),
                noun(cat)
            ),
        )
        .on(st));
    }
    Ok(())
}

fn size_or_default(
    tx: &Transaction,
    type_id: ElementId,
    cat: Category,
    size: Option<MepSize>,
) -> Result<(MepSize, bool), CommandError> {
    let t = match &tx.element(type_id)?.body {
        ElementBody::MepCurveType(t) => t.clone(),
        _ => return Err(err("ferro.model.wrong_type", "not an MEP curve type")),
    };
    let size = size
        .or(t.default_size)
        .unwrap_or(default_size(cat, t.shape));
    let r = resolve_size(Some(&t), &size).map_err(|e| err(e.code, e.message))?;
    Ok((r.size, r.rounded))
}

fn covering_params(
    e: &mut crate::model::Element,
    insulation: Option<Covering>,
    lining: Option<Covering>,
) {
    let q = |v: f64| ParamValue::Quantity {
        spec: crate::math::QuantitySpec::Length,
        value: v,
    };
    if let Some(c) = insulation {
        e.params
            .insert(keys::INSULATION_THICKNESS.into(), q(c.thickness));
        match c.material {
            Some(m) => {
                e.params
                    .insert(keys::INSULATION_MATERIAL.into(), ParamValue::ElementRef(m));
            }
            None => {
                e.params.remove(keys::INSULATION_MATERIAL);
            }
        }
    }
    if let Some(c) = lining {
        e.params
            .insert(keys::LINING_THICKNESS.into(), q(c.thickness));
        match c.material {
            Some(m) => {
                e.params
                    .insert(keys::LINING_MATERIAL.into(), ParamValue::ElementRef(m));
            }
            None => {
                e.params.remove(keys::LINING_MATERIAL);
            }
        }
    }
}

/// Connect curve end `at` to `target` (the `start` / `end` of a create
/// command, or `connect_mep`): see [`ConnectMep`].
fn connect_end(
    tx: &mut Transaction,
    at: NodeEnd,
    target: ConnectorRef,
) -> Result<Vec<ElementId>, CommandError> {
    let te = tx.element(target.element)?.clone();
    let mine_el = tx.element(at.curve)?;
    let my_domain = domain_of(mine_el.category);
    let ElementBody::MepCurve(mine) = &mine_el.body else {
        return Err(err("ferro.mep.cannot_connect", "not an MEP curve").on(at.curve));
    };
    let p = node_point(mine, at.end);
    if let ElementBody::MepCurve(other) = &te.body {
        // The node resolver makes nothing across domains, so refuse here.
        let theirs = domain_of(te.category);
        if theirs != my_domain {
            return Err(err(
                "ferro.mep.cannot_connect",
                format!(
                    "a {} connector cannot connect to a {} connector",
                    my_domain.name(),
                    theirs.name()
                ),
            )
            .on(te.id));
        }
        // Another curve: an end at the same point, or its body.
        let pick = match target.connector {
            Some(i) if i <= 1 => Some(i),
            Some(i) => {
                return Err(err(
                    "ferro.mep.not_a_connector",
                    format!("{} has no connector {i}", te.label()),
                )
                .on(te.id))
            }
            None => (0..2u32).find(|k| node_point(other, *k).distance_to(p) <= tol::VERTEX_TOL),
        };
        if let Some(k) = pick {
            if node_point(other, k).distance_to(p) > tol::VERTEX_TOL {
                return Err(
                    err("ferro.mep.cannot_connect", "the two curve ends do not meet").on(te.id),
                );
            }
            let mut ends = vec![at];
            let (others, _) = node_of(
                tx.doc(),
                NodeEnd {
                    curve: te.id,
                    end: k,
                },
            );
            ends.extend(others);
            // Clear the node first, then resolve it with the new end.
            let first = ends[1];
            let mut fitting_ids = reresolve_with(tx, first, &ends)?;
            fitting_ids.sort();
            return Ok(fitting_ids);
        }
        return split_into(tx, at, te.id, p);
    }
    let cs = connectors_of(tx.doc(), &te);
    let c = match target.connector {
        Some(i) => cs.into_iter().find(|c| c.index == i).ok_or_else(|| {
            err(
                "ferro.mep.not_a_connector",
                format!("{} has no connector {i}", te.label()),
            )
            .on(te.id)
        })?,
        None => cs
            .into_iter()
            .filter(|c| resolve::connected_to(tx.doc(), te.id, c.index).is_empty())
            .min_by(|a, b| a.origin.distance_to(p).total_cmp(&b.origin.distance_to(p)))
            .ok_or_else(|| {
                err(
                    "ferro.mep.cannot_connect",
                    format!("{} has no open connector", te.label()),
                )
                .on(te.id)
            })?,
    };
    // An end away from the connector but on its axis moves onto it.
    if c.origin.distance_to(p) > tol::VERTEX_TOL {
        let ElementBody::MepCurve(m) = &tx.element(at.curve)?.body else {
            return Ok(Vec::new());
        };
        let far = node_point(m, 1 - at.end);
        let d = c.direction.as_vec();
        let v = p - c.origin;
        let off = (v - d * v.dot(d)).length();
        if off > tol::VERTEX_TOL {
            return Err(err(
                "ferro.mep.cannot_connect",
                format!(
                    "connector {} of {} is not on the curve's line",
                    c.index,
                    te.label()
                ),
            )
            .on(te.id));
        }
        let line = if at.end == 0 {
            line_of(c.origin, far)?
        } else {
            line_of(far, c.origin)?
        };
        tx.modify(at.curve, |e| {
            if let ElementBody::MepCurve(m) = &mut e.body {
                m.curve = line;
            }
            Ok(())
        })?;
    }
    tx.add_connection(at.curve, at.end, te.id, c.index)
        .map_err(|e| e.on(te.id))?;
    Ok(Vec::new())
}

/// Resolve a node made of `ends` after clearing what the node of `first`
/// held (its fitting and rows).
fn reresolve_with(
    tx: &mut Transaction,
    first: NodeEnd,
    ends: &[NodeEnd],
) -> Result<Vec<ElementId>, CommandError> {
    let (_, fitting) = node_of(tx.doc(), first);
    if let Some(f) = fitting {
        for u in rows_of(tx.doc(), f) {
            tx.remove_relationship(u)?;
        }
        tx.delete(f)?;
    }
    let set: BTreeSet<NodeEnd> = ends.iter().copied().collect();
    let direct: Vec<crate::model::Uid> = tx
        .doc()
        .relationships()
        .filter(|r| match (r.connectors, r.elements.as_slice()) {
            (Some([i, j]), [a, b]) => {
                set.contains(&NodeEnd { curve: *a, end: i })
                    || set.contains(&NodeEnd { curve: *b, end: j })
            }
            _ => false,
        })
        .map(|r| r.uid)
        .collect();
    for u in direct {
        tx.remove_relationship(u)?;
    }
    let ElementBody::MepCurve(c) = &tx.element(ends[0].curve)?.body else {
        return Ok(Vec::new());
    };
    let point = node_point(c, ends[0].end);
    prepare_routing(tx, &ends.iter().map(|e| e.curve).collect::<Vec<_>>())?;
    let plan = resolve::resolve_node(tx.doc(), point, ends, None);
    let near: Vec<ElementId> = ends.iter().map(|e| e.curve).collect();
    warn_all(tx, &plan, &near);
    apply_plan(tx, &plan)
}

/// Move the connection rows at curve `from`'s end (connector 1) to `to`'s
/// end, after a split made `to` the far half.
fn move_end_rows(tx: &mut Transaction, from: ElementId, to: ElementId) -> Result<(), CommandError> {
    let moved: Vec<crate::model::Relationship> = tx
        .doc()
        .relationships()
        .filter(|r| {
            r.connectors.is_some_and(|idx| {
                r.elements
                    .iter()
                    .zip(idx)
                    .any(|(x, i)| *x == from && i == 1)
            })
        })
        .cloned()
        .collect();
    for mut r in moved {
        for (k, x) in r.elements.iter_mut().enumerate() {
            if *x == from && r.connectors.is_some_and(|c| c[k] == 1) {
                *x = to;
            }
        }
        tx.put_relationship(r)?;
    }
    Ok(())
}

/// A curve end onto another curve's body: split the target at the foot
/// point (ADR 0019 §7.5 last row), then resolve the three-curve node.
fn split_into(
    tx: &mut Transaction,
    at: NodeEnd,
    target: ElementId,
    p: Point3,
) -> Result<Vec<ElementId>, CommandError> {
    let te = tx.element(target)?.clone();
    let ElementBody::MepCurve(tc) = &te.body else {
        return Ok(Vec::new());
    };
    let Curve::Line(l) = &tc.curve else {
        return Err(err(
            "ferro.mep.cannot_connect",
            "a branch cannot split a flex curve",
        )
        .on(target));
    };
    let t = l.closest_param(p);
    let foot = l.point_at(t);
    if foot.distance_to(p) > tol::VERTEX_TOL
        || foot.distance_to(l.start()) < tol::SHORT_CURVE_TOL
        || foot.distance_to(l.end()) < tol::SHORT_CURVE_TOL
    {
        return Err(err(
            "ferro.mep.cannot_connect",
            format!("the curve end is not on the body of {}", te.label()),
        )
        .on(target));
    }
    let (s, e) = (l.start(), l.end());
    // The far half becomes a new curve; rows at the old end move to it.
    let first = line_of(s, foot)?;
    let second = line_of(foot, e)?;
    let new_id = tx.duplicate(target)?;
    tx.modify(target, |el| {
        if let ElementBody::MepCurve(m) = &mut el.body {
            m.curve = first;
        }
        Ok(())
    })?;
    tx.modify(new_id, |el| {
        if let ElementBody::MepCurve(m) = &mut el.body {
            m.curve = second;
        }
        Ok(())
    })?;
    move_end_rows(tx, target, new_id)?;
    let ends = [
        NodeEnd {
            curve: target,
            end: 1,
        },
        NodeEnd {
            curve: new_id,
            end: 0,
        },
        at,
    ];
    prepare_routing(tx, &[target, new_id, at.curve])?;
    let plan = resolve::resolve_node(tx.doc(), foot, &ends, None);
    warn_all(tx, &plan, &[target, new_id, at.curve]);
    let mut ids = apply_plan(tx, &plan)?;
    ids.push(new_id);
    Ok(ids)
}

/// Where a family connector at `p` meets the body of the curve `target`
/// (ADR 0019 amendment 6): `None` when this is not a body target (a given
/// connector, not an MEP curve, or `p` nearest one of its ends), else the
/// line parameter, or `ferro.mep.cannot_connect` for a flex curve, a point
/// off the axis or one within `SHORT_CURVE_TOL` of an end.
pub(crate) fn inline_param(
    doc: &Document,
    target: &ConnectorRef,
    p: Point3,
) -> Option<Result<f64, CommandError>> {
    if target.connector.is_some() {
        return None;
    }
    let te = doc.get(target.element)?;
    let ElementBody::MepCurve(c) = &te.body else {
        return None;
    };
    let foot = c.curve.closest_point(p);
    let (s, e) = (c.curve.start(), c.curve.end());
    if foot.distance_to(s) <= tol::VERTEX_TOL || foot.distance_to(e) <= tol::VERTEX_TOL {
        return None;
    }
    let refuse = |m: String| Some(Err(err("ferro.mep.cannot_connect", m).on(target.element)));
    let Curve::Line(l) = &c.curve else {
        return refuse(format!("{} is flexible and cannot be split", te.label()));
    };
    if foot.distance_to(p) > tol::VERTEX_TOL {
        return refuse(format!("the connector is off the axis of {}", te.label()));
    }
    if foot.distance_to(s) <= tol::SHORT_CURVE_TOL || foot.distance_to(e) <= tol::SHORT_CURVE_TOL {
        return refuse(format!(
            "the connector is too close to an end of {}",
            te.label()
        ));
    }
    Some(Ok(l.closest_param(p)))
}

/// Split the line curve `target` at parameters `t[0] < t[1]`, drop the
/// piece between, and join the two halves to the instance connectors at
/// those points (ADR 0019 amendment 6). The far half is a new curve that
/// keeps the old far-end rows. Returns the new curve.
pub(crate) fn split_inline(
    tx: &mut Transaction,
    target: ElementId,
    instance: ElementId,
    at: [(f64, u32); 2],
) -> Result<ElementId, CommandError> {
    let te = tx.element(target)?.clone();
    let ElementBody::MepCurve(tc) = &te.body else {
        return Err(err("ferro.mep.cannot_connect", "not an MEP curve").on(target));
    };
    let Curve::Line(l) = &tc.curve else {
        return Err(err("ferro.mep.cannot_connect", "a flex curve cannot be split").on(target));
    };
    let [(t0, c0), (t1, c1)] = at;
    let first = line_of(l.start(), l.point_at(t0))?;
    let second = line_of(l.point_at(t1), l.end())?;
    let new_id = tx.duplicate(target)?;
    for (id, curve) in [(target, first), (new_id, second)] {
        tx.modify(id, |el| {
            if let ElementBody::MepCurve(m) = &mut el.body {
                m.curve = curve;
            }
            Ok(())
        })?;
    }
    move_end_rows(tx, target, new_id)?;
    for (curve, end, connector) in [(target, 1, c0), (new_id, 0, c1)] {
        ConnectMep {
            a: ConnectorRef {
                element: curve,
                connector: Some(end),
            },
            b: ConnectorRef {
                element: instance,
                connector: Some(connector),
            },
        }
        .execute(tx)?;
    }
    Ok(new_id)
}

// ------------------------------------------------------------- create run

/// The shared body of `create_pipe`, `create_duct`, `create_cable_tray`
/// and `create_conduit`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRunArgs {
    /// The curve type; omitted = the default type of the category.
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub curve_type: Option<ElementId>,
    #[serde(default)]
    pub level: Option<ElementId>,
    /// Two points or more (model coordinates, mm); one curve per segment.
    pub points: Vec<Point3>,
    #[serde(default)]
    pub size: Option<MepSize>,
    #[serde(default)]
    pub system_type: Option<ElementId>,
    /// Angle to the horizontal (radians); recomputes the z of every point
    /// after the first.
    #[serde(default)]
    pub slope: Option<Angle>,
    #[serde(default)]
    pub slope_direction: SlopeDirection,
    #[serde(default)]
    pub horizontal_justification: HorizontalJustification,
    #[serde(default)]
    pub vertical_justification: VerticalJustification,
    #[serde(default)]
    pub start: Option<ConnectorRef>,
    #[serde(default)]
    pub end: Option<ConnectorRef>,
    #[serde(default)]
    pub roll: Option<Angle>,
    #[serde(default)]
    pub name: Option<String>,
}

fn create_run(
    tx: &mut Transaction,
    cat: Category,
    a: &CreateRunArgs,
) -> Result<CommandOutput, CommandError> {
    if a.points.len() < 2 {
        return Err(err(
            "ferro.mep.invalid_curve",
            format!("a {} needs at least two points", noun(cat)),
        ));
    }
    if !matches!(cat, Category::PipeCurves | Category::DuctCurves) && a.system_type.is_some() {
        return Err(err(
            "ferro.mep.domain_mismatch",
            format!("a {} carries no system type", noun(cat)),
        ));
    }
    check_system_type(tx, cat, a.system_type)?;
    let type_id = find_or_create_type(tx, cat, a.curve_type, a.size.as_ref())?;
    let (size, rounded) = size_or_default(tx, type_id, cat, a.size)?;
    let mut pts = a.points.clone();
    if let Some(s) = a.slope {
        if s.rad().abs() > tol::ANGLE_TOL {
            pts = sloped(&pts, s.rad().abs(), a.slope_direction);
        }
    }
    let pts = justified(
        &pts,
        a.horizontal_justification,
        a.vertical_justification,
        &size,
    );
    let mut curves = Vec::new();
    let rolls = vertical_rolls(&pts, a.roll.unwrap_or(Angle::ZERO).rad());
    for (k, w) in pts.windows(2).enumerate() {
        let curve = line_of(w[0], w[1])?;
        let id = tx.create(
            cat,
            a.name.clone(),
            a.level,
            ElementBody::MepCurve(MepCurve {
                curve,
                size,
                system_type: a.system_type,
                horizontal_justification: a.horizontal_justification,
                vertical_justification: a.vertical_justification,
                roll: Angle::from_rad(rolls[k]),
                geometry: Default::default(),
            }),
        )?;
        tx.modify(id, |e| {
            e.type_id = Some(type_id);
            Ok(())
        })?;
        curves.push(id);
    }
    if rounded {
        let label = a.size.map(|s| s.label()).unwrap_or_default();
        tx.warn(Failure::warning(
            "ferro.mep.size_rounded",
            format!("size {label} is not listed; it uses {}", size.label()),
            curves.clone(),
        ));
    }
    let mut fittings = Vec::new();
    if curves.len() > 1 {
        prepare_routing(tx, &curves)?;
    }
    for k in 1..curves.len() {
        let ends = [
            NodeEnd {
                curve: curves[k - 1],
                end: 1,
            },
            NodeEnd {
                curve: curves[k],
                end: 0,
            },
        ];
        let plan = resolve::resolve_node(tx.doc(), pts[k], &ends, None);
        warn_all(tx, &plan, &[curves[k - 1], curves[k]]);
        fittings.extend(apply_plan(tx, &plan)?);
    }
    if let (Some(s), Some(c)) = (a.start, curves.first()) {
        fittings.extend(connect_end(tx, NodeEnd { curve: *c, end: 0 }, s)?);
    }
    if let (Some(e), Some(c)) = (a.end, curves.last()) {
        fittings.extend(connect_end(tx, NodeEnd { curve: *c, end: 1 }, e)?);
    }
    fittings.retain(|f| !curves.contains(f));
    Ok(json!({ "curves": curves, "fittings": fittings }))
}

// --------------------------------------------------------------- set run

/// The shared body of `set_pipe`, `set_duct`, `set_cable_tray` and
/// `set_conduit`. Omitted fields keep their value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetCurveArgs {
    pub id: ElementId,
    /// New start node point.
    #[serde(default)]
    pub start: Option<Point3>,
    /// New end node point.
    #[serde(default)]
    pub end: Option<Point3>,
    #[serde(default)]
    pub size: Option<MepSize>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub curve_type: Option<ElementId>,
    #[serde(default)]
    pub system_type: Option<ElementId>,
    #[serde(default)]
    pub horizontal_justification: Option<HorizontalJustification>,
    #[serde(default)]
    pub vertical_justification: Option<VerticalJustification>,
    #[serde(default)]
    pub roll: Option<Angle>,
    #[serde(default)]
    pub insulation: Option<Covering>,
    #[serde(default)]
    pub lining: Option<Covering>,
}

fn check_curve_of(tx: &Transaction, id: ElementId, cat: Category) -> Result<(), CommandError> {
    let e = tx.element(id)?;
    if !matches!(e.body, ElementBody::MepCurve(_)) || e.category != cat {
        return Err(err(
            "ferro.model.wrong_type",
            format!("{id} is not a {}", noun(cat)),
        )
        .on(id));
    }
    Ok(())
}

fn set_curve(
    tx: &mut Transaction,
    cat: Category,
    a: &SetCurveArgs,
) -> Result<CommandOutput, CommandError> {
    let id = a.id;
    check_curve_of(tx, id, cat)?;
    check_system_type(tx, cat, a.system_type)?;
    if let Some(t) = a.curve_type {
        if !is_curve_type_of(tx.element(t)?, cat) {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{t} is not a {} type", noun(cat)),
            )
            .on(t));
        }
    }
    if a.insulation.is_some_and(|c| c.thickness < 0.0)
        || a.lining.is_some_and(|c| c.thickness < 0.0)
    {
        return Err(err(
            "ferro.model.invalid_value",
            "insulation and lining thickness cannot be negative",
        )
        .on(id));
    }
    let before = tx.doc().clone();
    let e = tx.element(id)?.clone();
    let ElementBody::MepCurve(old) = &e.body else {
        return Ok(json!({}));
    };
    let type_id = a.curve_type.or(e.type_id);
    let size = match a.size {
        Some(s) => {
            let t = type_id.and_then(|t| match &tx.doc().get(t)?.body {
                ElementBody::MepCurveType(t) => Some(t.clone()),
                _ => None,
            });
            let r = resolve_size(t.as_ref(), &s).map_err(|x| err(x.code, x.message).on(id))?;
            if r.rounded {
                tx.warn(Failure::warning(
                    "ferro.mep.size_rounded",
                    format!(
                        "size {} is not listed; it uses {}",
                        s.label(),
                        r.size.label()
                    ),
                    vec![id],
                ));
            }
            Some(r.size)
        }
        None => None,
    };
    let curve = if a.start.is_some() || a.end.is_some() {
        if is_flex(cat) {
            return Err(err(
                "ferro.mep.invalid_curve",
                "move a flex curve's points with its points field",
            )
            .on(id));
        }
        Some(line_of(
            a.start.unwrap_or(old.curve.start()),
            a.end.unwrap_or(old.curve.end()),
        )?)
    } else {
        None
    };
    let s = a.clone();
    tx.modify(id, |el| {
        el.type_id = type_id;
        if let ElementBody::MepCurve(m) = &mut el.body {
            if let Some(c) = curve {
                m.curve = c;
            }
            if let Some(z) = size {
                m.size = z;
            }
            if s.system_type.is_some() {
                m.system_type = s.system_type;
            }
            m.horizontal_justification = s
                .horizontal_justification
                .unwrap_or(m.horizontal_justification);
            m.vertical_justification = s.vertical_justification.unwrap_or(m.vertical_justification);
            m.roll = s.roll.unwrap_or(m.roll);
        }
        covering_params(el, s.insulation, s.lining);
        Ok(())
    })?;
    follow(tx, &[id], &before)?;
    // A new size or type re-sizes the fittings at both ends.
    if a.size.is_some() || a.curve_type.is_some() || a.roll.is_some() {
        for k in 0..2 {
            if tx.doc().contains(id) {
                reresolve(tx, NodeEnd { curve: id, end: k }, true)?;
            }
        }
    }
    if a.insulation.is_some() || a.lining.is_some() {
        cover_fittings(tx, id, a.insulation.is_some(), a.lining.is_some())?;
    }
    Ok(json!({ "element": id }))
}

/// A curve's covering (insulation, or lining with `lining`): its stored
/// thickness and material (written whole by `set_<noun>`), else its type's
/// default.
fn curve_covering(doc: &Document, c: ElementId, lining: bool) -> Option<Covering> {
    let e = doc.get(c)?;
    let (tk, mk) = if lining {
        (keys::LINING_THICKNESS, keys::LINING_MATERIAL)
    } else {
        (keys::INSULATION_THICKNESS, keys::INSULATION_MATERIAL)
    };
    match e.param(tk).and_then(|v| v.as_quantity()) {
        Some((_, t)) => Some(Covering {
            thickness: t,
            material: match e.param(mk) {
                Some(ParamValue::ElementRef(m)) => Some(*m),
                _ => None,
            },
        }),
        None => {
            let t = mep::curve::curve_type(doc, e)?;
            if lining {
                t.lining
            } else {
                t.insulation
            }
        }
    }
}

/// Fittings follow their curves (ADR 0019 amendment 5): the fittings at
/// both nodes of curve `id` (the node's fitting and chained transitions)
/// take the thickest covering among the node's curves, with that curve's
/// material, or lose it when no curve has one.
fn cover_fittings(
    tx: &mut Transaction,
    id: ElementId,
    insulation: bool,
    lining: bool,
) -> Result<(), CommandError> {
    for k in 0..2 {
        if !tx.doc().contains(id) {
            break;
        }
        let (ends, fitting) = node_of(tx.doc(), NodeEnd { curve: id, end: k });
        let mut fittings: BTreeSet<ElementId> = fitting.into_iter().collect();
        for end in &ends {
            for (o, _) in resolve::connected_to(tx.doc(), end.curve, end.end) {
                if tx
                    .doc()
                    .get(o)
                    .is_some_and(|oe| part_type_of(tx.doc(), oe).is_some())
                {
                    fittings.insert(o);
                }
            }
        }
        if fittings.is_empty() {
            continue;
        }
        let mut curves: Vec<ElementId> = ends.iter().map(|e| e.curve).collect();
        curves.sort();
        curves.dedup();
        let fittings: Vec<ElementId> = fittings.into_iter().collect();
        write_covering(tx, &curves, &fittings, insulation, lining, true)?;
    }
    Ok(())
}

/// Write on `fittings` the thickest covering among `curves` (insulation
/// and / or lining), with that curve's material. With `clear`, a kind no
/// curve has is removed from the fittings; without, they keep theirs.
fn write_covering(
    tx: &mut Transaction,
    curves: &[ElementId],
    fittings: &[ElementId],
    insulation: bool,
    lining: bool,
    clear: bool,
) -> Result<(), CommandError> {
    for (on, is_lining, tk, mk) in [
        (
            insulation,
            false,
            keys::INSULATION_THICKNESS,
            keys::INSULATION_MATERIAL,
        ),
        (lining, true, keys::LINING_THICKNESS, keys::LINING_MATERIAL),
    ] {
        if !on {
            continue;
        }
        let best = curves
            .iter()
            .filter_map(|c| curve_covering(tx.doc(), *c, is_lining))
            .filter(|c| c.thickness > tol::VERTEX_TOL)
            .fold(None::<Covering>, |b, c| match b {
                Some(b) if b.thickness >= c.thickness => Some(b),
                _ => Some(c),
            });
        if best.is_none() && !clear {
            continue;
        }
        for f in fittings {
            tx.modify(*f, |e| {
                match best {
                    Some(c) => {
                        e.params.insert(
                            tk.into(),
                            ParamValue::Quantity {
                                spec: crate::math::QuantitySpec::Length,
                                value: c.thickness,
                            },
                        );
                        match c.material {
                            Some(m) => {
                                e.params.insert(mk.into(), ParamValue::ElementRef(m));
                            }
                            None => {
                                e.params.remove(mk);
                            }
                        }
                    }
                    None => {
                        e.params.remove(tk);
                        e.params.remove(mk);
                    }
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- flex

/// The shared body of `create_flex_pipe` and `create_flex_duct`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFlexArgs {
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub curve_type: Option<ElementId>,
    #[serde(default)]
    pub level: Option<ElementId>,
    /// Two points or more; the curve is interpolated through them.
    pub points: Vec<Point3>,
    #[serde(default)]
    pub start_tangent: Option<Vec3>,
    #[serde(default)]
    pub end_tangent: Option<Vec3>,
    #[serde(default)]
    pub size: Option<MepSize>,
    #[serde(default)]
    pub system_type: Option<ElementId>,
    #[serde(default)]
    pub start: Option<ConnectorRef>,
    #[serde(default)]
    pub end: Option<ConnectorRef>,
    #[serde(default)]
    pub name: Option<String>,
}

fn flex_curve(
    points: &[Point3],
    t0: Option<Vec3>,
    t1: Option<Vec3>,
) -> Result<Curve, CommandError> {
    if points.len() < 2 {
        return Err(err(
            "ferro.mep.invalid_curve",
            "a flex curve needs at least two points",
        ));
    }
    let tangents = match (t0, t1) {
        (Some(a), Some(b)) => match (a.normalize(), b.normalize()) {
            (Some(a), Some(b)) => Some((a, b)),
            _ => return Err(err("ferro.mep.invalid_curve", "a tangent has no direction")),
        },
        (None, None) => None,
        _ => {
            return Err(err(
                "ferro.mep.invalid_curve",
                "give both tangents or neither",
            ))
        }
    };
    if points.len() == 2 && tangents.is_none() {
        return line_of(points[0], points[1]);
    }
    let n = crate::algo::interpolate_points(points, 3, tangents)?;
    Ok(Curve::Nurbs(n))
}

fn create_flex(
    tx: &mut Transaction,
    cat: Category,
    a: &CreateFlexArgs,
) -> Result<CommandOutput, CommandError> {
    check_system_type(tx, cat, a.system_type)?;
    let curve = flex_curve(&a.points, a.start_tangent, a.end_tangent)?;
    let type_id = find_or_create_type(tx, cat, a.curve_type, a.size.as_ref())?;
    let (size, _) = size_or_default(tx, type_id, cat, a.size)?;
    let id = tx.create(
        cat,
        a.name.clone(),
        a.level,
        ElementBody::MepCurve(MepCurve {
            curve,
            size,
            system_type: a.system_type,
            horizontal_justification: HorizontalJustification::Center,
            vertical_justification: VerticalJustification::Middle,
            roll: Angle::ZERO,
            geometry: Default::default(),
        }),
    )?;
    tx.modify(id, |e| {
        e.type_id = Some(type_id);
        Ok(())
    })?;
    let mut fittings = Vec::new();
    if let Some(s) = a.start {
        fittings.extend(connect_end(tx, NodeEnd { curve: id, end: 0 }, s)?);
    }
    if let Some(e) = a.end {
        fittings.extend(connect_end(tx, NodeEnd { curve: id, end: 1 }, e)?);
    }
    Ok(json!({ "element": id, "fittings": fittings }))
}

/// The shared body of `set_flex_pipe` and `set_flex_duct`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetFlexArgs {
    pub id: ElementId,
    #[serde(default)]
    pub points: Option<Vec<Point3>>,
    #[serde(default)]
    pub start_tangent: Option<Vec3>,
    #[serde(default)]
    pub end_tangent: Option<Vec3>,
    #[serde(default)]
    pub size: Option<MepSize>,
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub curve_type: Option<ElementId>,
    #[serde(default)]
    pub system_type: Option<ElementId>,
}

fn set_flex(
    tx: &mut Transaction,
    cat: Category,
    a: &SetFlexArgs,
) -> Result<CommandOutput, CommandError> {
    let id = a.id;
    check_curve_of(tx, id, cat)?;
    check_system_type(tx, cat, a.system_type)?;
    if let Some(t) = a.curve_type {
        if !is_curve_type_of(tx.element(t)?, cat) {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{t} is not a {} type", noun(cat)),
            )
            .on(t));
        }
    }
    let curve = match &a.points {
        Some(p) => Some(flex_curve(p, a.start_tangent, a.end_tangent).map_err(|e| e.on(id))?),
        None => None,
    };
    let e = tx.element(id)?.clone();
    let type_id = a.curve_type.or(e.type_id);
    let size = match a.size {
        Some(s) => {
            let t = type_id.and_then(|t| match &tx.doc().get(t)?.body {
                ElementBody::MepCurveType(t) => Some(t.clone()),
                _ => None,
            });
            Some(
                resolve_size(t.as_ref(), &s)
                    .map_err(|x| err(x.code, x.message).on(id))?
                    .size,
            )
        }
        None => None,
    };
    let st = a.system_type;
    tx.modify(id, |el| {
        el.type_id = type_id;
        if let ElementBody::MepCurve(m) = &mut el.body {
            if let Some(c) = curve {
                m.curve = c;
            }
            if let Some(z) = size {
                m.size = z;
            }
            if st.is_some() {
                m.system_type = st;
            }
        }
        Ok(())
    })?;
    Ok(json!({ "element": id }))
}

// ---------------------------------------------------------------- types

/// The shared body of the six `create_<noun>_type` commands. `from_type`
/// copies an existing type of the category; given fields replace its own.
/// Without `routing` the built-in fittings are used.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateTypeArgs {
    pub name: String,
    #[serde(default)]
    pub from_type: Option<ElementId>,
    #[serde(default)]
    pub shape: Option<MepShape>,
    #[serde(default)]
    pub segments: Option<Vec<MepSegment>>,
    #[serde(default)]
    pub routing: Option<Routing>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub default_size: Option<MepSize>,
    #[serde(default)]
    pub standard: Option<String>,
    #[serde(default)]
    pub insulation: Option<Covering>,
    #[serde(default)]
    pub lining: Option<Covering>,
    #[serde(default)]
    pub thickness: Option<f64>,
}

/// The shared body of the six `set_<noun>_type` commands (edit in place,
/// ADR 0018). Omitted fields keep their value; existing fittings stay
/// (`regenerate_mep_fittings` re-applies routing).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetTypeArgs {
    pub curve_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub shape: Option<MepShape>,
    #[serde(default)]
    pub segments: Option<Vec<MepSegment>>,
    #[serde(default)]
    pub routing: Option<Routing>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub default_size: Option<MepSize>,
    #[serde(default)]
    pub standard: Option<String>,
    #[serde(default)]
    pub insulation: Option<Covering>,
    #[serde(default)]
    pub lining: Option<Covering>,
    #[serde(default)]
    pub thickness: Option<f64>,
}

fn type_name(
    tx: &Transaction,
    cat: Category,
    name: &str,
    except: Option<ElementId>,
) -> Result<String, CommandError> {
    if name.trim().is_empty() {
        return Err(err("ferro.model.invalid_name", "a type needs a name"));
    }
    if tx.doc().elements().any(|e| {
        Some(e.id) != except && is_curve_type_of(e, cat) && e.name.as_deref() == Some(name)
    }) {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{name:?} already exists"),
        ));
    }
    Ok(name.to_string())
}

/// Check a type against its category (ADR 0019 §7.2, §7.3): an allowed
/// shape, segments with positive sizes, routing rules naming fitting types
/// of the category's fitting category with the matching part type, and a
/// material that is a material.
fn check_type(tx: &Transaction, cat: Category, t: &MepCurveType) -> Result<(), CommandError> {
    if !allowed_shapes(cat).contains(&t.shape) {
        return Err(err(
            "ferro.mep.invalid_curve",
            format!("a {} type cannot be {:?}", noun(cat), t.shape),
        ));
    }
    for s in &t.segments {
        if s.sizes
            .iter()
            .any(|z| z.nominal.is_nan() || z.nominal <= 0.0 || !z.nominal.is_finite())
        {
            return Err(err(
                "ferro.mep.size_out_of_range",
                "segment sizes must be above 0",
            ));
        }
    }
    if let Some(s) = &t.default_size {
        resolve_size(Some(t), s).map_err(|e| err(e.code, e.message))?;
    }
    let fit_cat = fitting_category(cat);
    for (g, r) in t.routing.rules() {
        let bad = |m: String| err("ferro.mep.routing_invalid", m);
        let Some(fe) = tx.doc().get(r.family_type) else {
            return Err(bad(format!("{g} rule: {} does not exist", r.family_type)));
        };
        if fe.as_family_type().is_none() || fe.category != fit_cat {
            return Err(bad(format!(
                "{g} rule: {} is not a {} family type",
                fe.label(),
                fit_cat
            )));
        }
        let part = crate::model::family_type::definition_of(tx.doc(), fe)
            .and_then(|d| d.mep.as_ref())
            .and_then(|m| m.part_type);
        let ok = matches!(
            (g, part),
            ("elbow", Some(FittingPartType::Elbow))
                | (
                    "junction",
                    Some(FittingPartType::Tee | FittingPartType::Tap)
                )
                | ("cross", Some(FittingPartType::Cross))
                | ("transition", Some(FittingPartType::Transition))
                | ("union", Some(FittingPartType::Union))
                | ("cap", Some(FittingPartType::Cap))
        );
        if !ok {
            return Err(bad(format!(
                "{g} rule: {} is a {} fitting",
                fe.label(),
                part.map(|p| p.name()).unwrap_or("non")
            )));
        }
    }
    for m in [
        t.material,
        t.insulation.and_then(|c| c.material),
        t.lining.and_then(|c| c.material),
    ]
    .into_iter()
    .flatten()
    {
        if !matches!(tx.element(m)?.body, ElementBody::Material(_)) {
            return Err(err(
                "ferro.model.not_a_material",
                format!("{m} is not a material"),
            )
            .on(m));
        }
    }
    if t.thickness
        .is_some_and(|x| x.is_nan() || x < tol::SHORT_CURVE_TOL)
    {
        return Err(err(
            "ferro.mep.size_out_of_range",
            "a tray thickness is at least 0.5 mm",
        ));
    }
    Ok(())
}

fn create_type(
    tx: &mut Transaction,
    cat: Category,
    a: &CreateTypeArgs,
) -> Result<CommandOutput, CommandError> {
    let name = type_name(tx, cat, &a.name, None)?;
    let mut t = match a.from_type {
        Some(f) => match &tx.element(f)?.body {
            ElementBody::MepCurveType(t) if tx.element(f)?.category == cat => t.clone(),
            _ => {
                return Err(err(
                    "ferro.model.wrong_type",
                    format!("{f} is not a {} type", noun(cat)),
                )
                .on(f))
            }
        },
        None => MepCurveType {
            shape: a.shape.unwrap_or(default_shape(cat)),
            segments: default_segments(cat),
            ..Default::default()
        },
    };
    if let Some(s) = a.shape {
        t.shape = s;
    }
    if !allowed_shapes(cat).contains(&t.shape) {
        return Err(err(
            "ferro.mep.invalid_curve",
            format!("a {} type cannot be {:?}", noun(cat), t.shape),
        ));
    }
    if let Some(s) = &a.segments {
        t.segments = s.clone();
    }
    match (&a.routing, a.from_type) {
        (Some(r), _) => {
            t.routing = r.clone();
            t.builtin_routing = false;
        }
        (None, Some(_)) => {}
        (None, None) => t.builtin_routing = true,
    }
    t.material = a.material.or(t.material);
    t.default_size = a
        .default_size
        .or(t.default_size)
        .or(Some(default_size(cat, t.shape)));
    if t.default_size
        .is_some_and(|s| s.shape_name() != t.shape.size_shape())
    {
        t.default_size = Some(default_size(cat, t.shape));
    }
    t.standard = a.standard.clone().or(t.standard);
    t.insulation = a.insulation.or(t.insulation);
    t.lining = a.lining.or(t.lining);
    t.thickness = a.thickness.or(t.thickness);
    check_type(tx, cat, &t)?;
    let id = tx.create(cat, Some(name), None, ElementBody::MepCurveType(t))?;
    Ok(json!({ "element": id }))
}

fn set_type(
    tx: &mut Transaction,
    cat: Category,
    a: &SetTypeArgs,
) -> Result<CommandOutput, CommandError> {
    let id = a.curve_type;
    let e = tx.element(id)?;
    let ElementBody::MepCurveType(old) = &e.body else {
        return Err(err(
            "ferro.model.wrong_type",
            format!("{id} is not a {} type", noun(cat)),
        )
        .on(id));
    };
    if e.category != cat {
        return Err(err(
            "ferro.model.wrong_type",
            format!("{id} is not a {} type", noun(cat)),
        )
        .on(id));
    }
    let mut t = old.clone();
    let name = match &a.name {
        Some(n) => Some(type_name(tx, cat, n, Some(id)).map_err(|e| e.on(id))?),
        None => None,
    };
    if let Some(s) = a.shape {
        t.shape = s;
    }
    if let Some(s) = &a.segments {
        t.segments = s.clone();
    }
    if let Some(r) = &a.routing {
        t.routing = r.clone();
        t.builtin_routing = false;
    }
    t.material = a.material.or(t.material);
    t.default_size = a.default_size.or(t.default_size);
    t.standard = a.standard.clone().or(t.standard);
    t.insulation = a.insulation.or(t.insulation);
    t.lining = a.lining.or(t.lining);
    t.thickness = a.thickness.or(t.thickness);
    check_type(tx, cat, &t).map_err(|e| e.on(id))?;
    tx.modify(id, |el| {
        if let Some(n) = name {
            el.name = Some(n);
        }
        el.body = ElementBody::MepCurveType(t);
        Ok(())
    })?;
    let n = tx
        .doc()
        .elements()
        .filter(|e| e.type_id == Some(id) && e.id != id)
        .count();
    Ok(json!({ "element": id, "instances": n }))
}

macro_rules! curve_commands {
    ($cat:expr, $create:ident, $create_name:literal, $set:ident, $set_name:literal,
     $ct:ident, $ct_name:literal, $st:ident, $st_name:literal) => {
        #[doc = concat!("`", $create_name, "` (ADR 0019 §9): a run through `points` (one curve per segment) with its fittings resolved at every node; `start` / `end` connect the first / last node. Fails with `ferro.mep.invalid_curve`, `ferro.mep.curve_too_short`, `ferro.mep.size_out_of_range`, `ferro.mep.domain_mismatch`, `ferro.mep.cannot_connect`, `ferro.model.wrong_type`; missing fittings are `ferro.mep.no_fitting` warnings.")]
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $create(pub Box<CreateRunArgs>);
        impl Command for $create {
            const NAME: &'static str = $create_name;
            fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
                create_run(tx, $cat, &self.0)
            }
        }
        #[doc = concat!("`", $set_name, "` (ADR 0019 §9): edit one curve; connected fittings follow and the nodes are re-resolved. Fails like the create command and with `ferro.model.wrong_type`.")]
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $set(pub Box<SetCurveArgs>);
        impl Command for $set {
            const NAME: &'static str = $set_name;
            fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
                set_curve(tx, $cat, &self.0)
            }
        }
        curve_type_commands!($cat, $ct, $ct_name, $st, $st_name);
    };
}

macro_rules! curve_type_commands {
    ($cat:expr, $ct:ident, $ct_name:literal, $st:ident, $st_name:literal) => {
        #[doc = concat!("`", $ct_name, "` (ADR 0019 §7): create or duplicate a type. Fails with `ferro.model.invalid_name`, `ferro.model.duplicate_name`, `ferro.mep.invalid_curve` (shape), `ferro.mep.routing_invalid`, `ferro.mep.size_out_of_range`, `ferro.model.not_a_material`.")]
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $ct(pub Box<CreateTypeArgs>);
        impl Command for $ct {
            const NAME: &'static str = $ct_name;
            fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
                create_type(tx, $cat, &self.0)
            }
        }
        #[doc = concat!("`", $st_name, "` (ADR 0018, ADR 0019 §7.3): edit a type in place; its curves regenerate, existing fittings stay.")]
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $st(pub Box<SetTypeArgs>);
        impl Command for $st {
            const NAME: &'static str = $st_name;
            fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
                set_type(tx, $cat, &self.0)
            }
        }
    };
}

curve_commands!(
    Category::PipeCurves,
    CreatePipe,
    "create_pipe",
    SetPipe,
    "set_pipe",
    CreatePipeType,
    "create_pipe_type",
    SetPipeType,
    "set_pipe_type"
);
curve_commands!(
    Category::DuctCurves,
    CreateDuct,
    "create_duct",
    SetDuct,
    "set_duct",
    CreateDuctType,
    "create_duct_type",
    SetDuctType,
    "set_duct_type"
);
curve_commands!(
    Category::CableTrays,
    CreateCableTray,
    "create_cable_tray",
    SetCableTray,
    "set_cable_tray",
    CreateCableTrayType,
    "create_cable_tray_type",
    SetCableTrayType,
    "set_cable_tray_type"
);
curve_commands!(
    Category::Conduits,
    CreateConduit,
    "create_conduit",
    SetConduit,
    "set_conduit",
    CreateConduitType,
    "create_conduit_type",
    SetConduitType,
    "set_conduit_type"
);
curve_type_commands!(
    Category::FlexPipeCurves,
    CreateFlexPipeType,
    "create_flex_pipe_type",
    SetFlexPipeType,
    "set_flex_pipe_type"
);
curve_type_commands!(
    Category::FlexDuctCurves,
    CreateFlexDuctType,
    "create_flex_duct_type",
    SetFlexDuctType,
    "set_flex_duct_type"
);

macro_rules! flex_commands {
    ($cat:expr, $create:ident, $create_name:literal, $set:ident, $set_name:literal) => {
        #[doc = concat!("`", $create_name, "` (ADR 0019 §9): one flex curve interpolated through `points`, optional end tangents, connected at `start` / `end`. Fails with `ferro.mep.invalid_curve`, `ferro.mep.size_out_of_range`, `ferro.mep.cannot_connect`.")]
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $create(pub Box<CreateFlexArgs>);
        impl Command for $create {
            const NAME: &'static str = $create_name;
            fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
                create_flex(tx, $cat, &self.0)
            }
        }
        #[doc = concat!("`", $set_name, "` (ADR 0019 §9): edit a flex curve's points, tangents, size, type or system type.")]
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $set(pub Box<SetFlexArgs>);
        impl Command for $set {
            const NAME: &'static str = $set_name;
            fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
                set_flex(tx, $cat, &self.0)
            }
        }
    };
}

flex_commands!(
    Category::FlexPipeCurves,
    CreateFlexPipe,
    "create_flex_pipe",
    SetFlexPipe,
    "set_flex_pipe"
);
flex_commands!(
    Category::FlexDuctCurves,
    CreateFlexDuct,
    "create_flex_duct",
    SetFlexDuct,
    "set_flex_duct"
);

// ----------------------------------------------------------- connections

/// Connect two MEP elements (ADR 0019 §9, verb `connect`, Revit *Connect
/// Into*): coincident compatible connectors get a connection row; two curve
/// ends at one point get the node's fitting; a curve end on another curve's
/// body splits it and gets a junction; a curve end on the axis of a
/// fitting or equipment connector moves onto it. `a` must be a curve end
/// when `b` is a curve. Fails with `ferro.mep.cannot_connect`,
/// `ferro.mep.not_a_connector`, `ferro.mep.connector_in_use`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectMep {
    pub a: ConnectorRef,
    pub b: ConnectorRef,
}

impl Command for ConnectMep {
    const NAME: &'static str = "connect_mep";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let (mut a, mut b) = (self.a, self.b);
        let is_curve = |tx: &Transaction, id| {
            tx.element(id)
                .map(|e| matches!(e.body, ElementBody::MepCurve(_)))
        };
        if !is_curve(tx, a.element)? && is_curve(tx, b.element)? {
            std::mem::swap(&mut a, &mut b);
        }
        if !is_curve(tx, a.element)? {
            // Two family connectors: they must coincide.
            let ea = tx.element(a.element)?.clone();
            let eb = tx.element(b.element)?.clone();
            let ca = connectors_of(tx.doc(), &ea);
            let cb = connectors_of(tx.doc(), &eb);
            let pick = |cs: &[mep::Connector], r: ConnectorRef, other: &[mep::Connector]| match r
                .connector
            {
                Some(i) => cs.iter().find(|c| c.index == i).cloned(),
                None => cs
                    .iter()
                    .find(|c| {
                        other
                            .iter()
                            .any(|o| o.origin.distance_to(c.origin) <= tol::VERTEX_TOL)
                    })
                    .cloned(),
            };
            let (Some(x), Some(y)) = (pick(&ca, a, &cb), pick(&cb, b, &ca)) else {
                return Err(err(
                    "ferro.mep.not_a_connector",
                    "no matching connectors on these elements",
                )
                .on(ea.id));
            };
            let uid = tx.add_connection(ea.id, x.index, eb.id, y.index)?;
            return Ok(json!({ "relationship": uid.to_string(), "fittings": [] }));
        }
        // `a` is a curve: pick its end.
        let ElementBody::MepCurve(c) = &tx.element(a.element)?.body else {
            return Ok(json!({}));
        };
        let end = match a.connector {
            Some(i) if i <= 1 => i,
            Some(i) => {
                return Err(err(
                    "ferro.mep.not_a_connector",
                    format!("an MEP curve has connectors 0 and 1, not {i}"),
                )
                .on(a.element))
            }
            None => {
                let te = tx.element(b.element)?.clone();
                let targets: Vec<Point3> = match &te.body {
                    ElementBody::MepCurve(o) => vec![node_point(o, 0), node_point(o, 1)],
                    _ => connectors_of(tx.doc(), &te)
                        .iter()
                        .map(|c| c.origin)
                        .collect(),
                };
                let dist = |k: u32| {
                    targets
                        .iter()
                        .map(|t| t.distance_to(node_point(c, k)))
                        .fold(f64::INFINITY, f64::min)
                };
                if dist(0) <= dist(1) {
                    0
                } else {
                    1
                }
            }
        };
        let fittings = connect_end(
            tx,
            NodeEnd {
                curve: a.element,
                end,
            },
            b,
        )?;
        Ok(json!({ "fittings": fittings }))
    }
}

/// Cap open curve ends (ADR 0019 §9, Revit *Cap Open Ends*) with the cap
/// rule of each curve's type; `elements` empty = every open curve end.
/// Ends without a cap rule are `ferro.mep.no_fitting` warnings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateMepCaps {
    #[serde(default)]
    pub elements: Vec<ElementId>,
}

impl Command for CreateMepCaps {
    const NAME: &'static str = "create_mep_caps";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let ids: Vec<ElementId> = if self.elements.is_empty() {
            tx.doc()
                .elements()
                .filter(|e| matches!(e.body, ElementBody::MepCurve(_)))
                .map(|e| e.id)
                .collect()
        } else {
            for id in &self.elements {
                if !matches!(tx.element(*id)?.body, ElementBody::MepCurve(_)) {
                    return Err(err(
                        "ferro.model.wrong_type",
                        format!("{id} is not an MEP curve"),
                    )
                    .on(*id));
                }
            }
            self.elements.clone()
        };
        let mut caps = Vec::new();
        for id in ids {
            for k in 0..2u32 {
                if !resolve::connected_to(tx.doc(), id, k).is_empty() {
                    continue;
                }
                prepare_routing(tx, &[id])?;
                match resolve::cap_plan(tx.doc(), NodeEnd { curve: id, end: k }) {
                    Some(plan) => caps.extend(apply_plan(tx, &plan)?),
                    None => tx.warn(Failure::warning(
                        "ferro.mep.no_fitting",
                        format!("no cap for end {k} of {id}: the type has no cap rule"),
                        vec![id],
                    )),
                }
            }
        }
        Ok(json!({ "fittings": caps }))
    }
}

/// Re-apply routing preferences (ADR 0019 §7.3) at the nodes of
/// `elements` (curves or fittings): their fittings are replaced by what
/// the curve types give now.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegenerateMepFittings {
    pub elements: Vec<ElementId>,
}

impl Command for RegenerateMepFittings {
    const NAME: &'static str = "regenerate_mep_fittings";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let mut nodes: Vec<NodeEnd> = Vec::new();
        for id in &self.elements {
            let e = tx.element(*id)?;
            match &e.body {
                ElementBody::MepCurve(_) => {
                    nodes.push(NodeEnd { curve: *id, end: 0 });
                    nodes.push(NodeEnd { curve: *id, end: 1 });
                }
                ElementBody::FamilyInstance(_) if part_type_of(tx.doc(), e).is_some() => {
                    if let Some((c, k)) = fitting_curves(tx.doc(), *id).first() {
                        nodes.push(NodeEnd { curve: *c, end: *k });
                    }
                }
                _ => {
                    return Err(err(
                        "ferro.model.wrong_type",
                        format!("{id} is not an MEP curve or fitting"),
                    )
                    .on(*id))
                }
            }
        }
        let mut done: BTreeSet<NodeEnd> = BTreeSet::new();
        let mut out = Vec::new();
        for at in nodes {
            if done.contains(&at) || !tx.doc().contains(at.curve) {
                continue;
            }
            let (ends, _) = node_of(tx.doc(), at);
            if ends.len() < 2 {
                continue;
            }
            done.extend(ends);
            out.extend(reresolve(tx, at, false)?);
        }
        Ok(json!({ "fittings": out }))
    }
}

/// Change a fitting in place by a [`resolve::ChangePlan`] (ADR 0019
/// amendment 4): the fitting keeps its id; its rows and chained
/// transitions go, its old family's instance parameters are dropped, and
/// the plan gives its new type, placement and rows.
fn change_fitting(
    tx: &mut Transaction,
    element: ElementId,
    planner: fn(&Document, ElementId) -> Result<resolve::ChangePlan, String>,
) -> Result<CommandOutput, CommandError> {
    tx.element(element)?;
    let curves: Vec<ElementId> = fitting_curves(tx.doc(), element)
        .into_iter()
        .map(|(c, _)| c)
        .collect();
    prepare_routing(tx, &curves)?;
    let change = planner(tx.doc(), element)
        .map_err(|why| err("ferro.mep.fitting_not_changeable", why).on(element))?;
    let fittings = apply_change(tx, &change)?;
    let part = change.plan.fittings.first().map(|f| f.part);
    Ok(json!({
        "element": element,
        "part": part,
        "fittings": fittings,
        "deleted": change.gone,
    }))
}

/// Apply a [`resolve::ChangePlan`]: the fitting's rows and the chained
/// transitions go, its old family's instance parameters are dropped when
/// its type changes, then the plan is applied. Returns the fittings.
fn apply_change(
    tx: &mut Transaction,
    change: &resolve::ChangePlan,
) -> Result<Vec<ElementId>, CommandError> {
    let element = change.fitting;
    let old_type = tx.element(element)?.type_id;
    let new_type = change.plan.fittings.first().map(|f| f.family_type);
    let old_keys: Vec<String> = tx
        .doc()
        .get(element)
        .and_then(|e| {
            let te = tx.doc().get(e.type_id?)?;
            crate::model::family_type::definition_of(tx.doc(), te)
        })
        .map(|d| d.parameters.iter().map(|p| p.key.clone()).collect())
        .unwrap_or_default();
    for g in change.gone.iter().chain(std::iter::once(&element)) {
        for u in rows_of(tx.doc(), *g) {
            tx.remove_relationship(u)?;
        }
    }
    for g in &change.gone {
        tx.delete(*g)?;
    }
    if old_type != new_type {
        tx.modify(element, |e| {
            e.params.retain(|k, _| !old_keys.contains(k));
            Ok(())
        })?;
    }
    apply_plan(tx, &change.plan)
}

/// Upgrade an elbow to a tee (Revit `+` on a fitting, ADR 0019 amendment
/// 4): the fitting keeps its id and becomes the first `junction` rule of
/// the curve type at its `c1` that fits the size; the curve at `c1` stays
/// the main run, the curve at `c2` becomes the branch `c3`, and the new
/// `c2` is left open, in line with `c1`. Fails with
/// `ferro.mep.fitting_not_changeable` (not an elbow joined to two curves,
/// no rule for the size, or a family that cannot make it) or
/// `ferro.model.not_found`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UpgradeFitting {
    pub element: ElementId,
}

impl Command for UpgradeFitting {
    const NAME: &'static str = "upgrade_fitting";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        change_fitting(tx, self.element, resolve::upgrade_plan)
    }
}

/// Downgrade a tee to an elbow (Revit `−` on a fitting, ADR 0019 amendment
/// 4): the tee needs exactly one open connector, a run end; the fitting
/// keeps its id and becomes the first `elbow` rule that fits the size,
/// joining the remaining run curve to the branch (with a transition when
/// their sizes differ). Fails with `ferro.mep.fitting_not_changeable` (not
/// a tee, open connectors other than one run end, no rule for the size, or
/// a family that cannot make it) or `ferro.model.not_found`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DowngradeFitting {
    pub element: ElementId,
}

impl Command for DowngradeFitting {
    const NAME: &'static str = "downgrade_fitting";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        change_fitting(tx, self.element, resolve::downgrade_plan)
    }
}

// --------------------------------------------------------------- systems

/// Create an MEP system type (ADR 0019 §6). The category follows the
/// classification; a given `category` must match it. Fails with
/// `ferro.model.invalid_name`, `ferro.model.duplicate_name`,
/// `ferro.mep.domain_mismatch`, `ferro.model.not_a_material`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateMepSystemType {
    #[serde(default)]
    pub category: Option<Category>,
    pub name: String,
    pub classification: SystemClassification,
    #[serde(default)]
    pub abbreviation: Option<String>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub ifc_predefined: Option<String>,
}

fn system_type_name(
    tx: &Transaction,
    cat: Category,
    name: &str,
    except: Option<ElementId>,
) -> Result<String, CommandError> {
    if name.trim().is_empty() {
        return Err(err(
            "ferro.model.invalid_name",
            "a system type needs a name",
        ));
    }
    if tx.doc().elements().any(|e| {
        Some(e.id) != except
            && e.category == cat
            && matches!(e.body, ElementBody::MepSystemType(_))
            && e.name.as_deref() == Some(name)
    }) {
        return Err(err(
            "ferro.model.duplicate_name",
            format!("{name:?} already exists"),
        ));
    }
    Ok(name.to_string())
}

fn check_material(tx: &Transaction, m: Option<ElementId>) -> Result<(), CommandError> {
    if let Some(m) = m {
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

impl Command for CreateMepSystemType {
    const NAME: &'static str = "create_mep_system_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let cat = self.classification.category();
        if self.category.is_some_and(|c| c != cat) {
            return Err(err(
                "ferro.mep.domain_mismatch",
                format!("classification {:?} belongs to {cat}", self.classification),
            ));
        }
        let name = system_type_name(tx, cat, &self.name, None)?;
        check_material(tx, self.material)?;
        let id = tx.create(
            cat,
            Some(name),
            None,
            ElementBody::MepSystemType(MepSystemType {
                classification: self.classification,
                abbreviation: self
                    .abbreviation
                    .clone()
                    .unwrap_or_else(|| self.classification.abbreviation().into()),
                material: self.material,
                ifc_predefined: self.ifc_predefined.clone(),
            }),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Edit an MEP system type in place. A new classification must stay in the
/// type's category. Omitted fields keep their value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetMepSystemType {
    pub mep_system_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub classification: Option<SystemClassification>,
    #[serde(default)]
    pub abbreviation: Option<String>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub ifc_predefined: Option<String>,
}

impl Command for SetMepSystemType {
    const NAME: &'static str = "set_mep_system_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.mep_system_type;
        let e = tx.element(id)?;
        let cat = e.category;
        if !matches!(e.body, ElementBody::MepSystemType(_)) {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{id} is not an MEP system type"),
            )
            .on(id));
        }
        if self.classification.is_some_and(|c| c.category() != cat) {
            return Err(err(
                "ferro.mep.domain_mismatch",
                format!("the classification must stay in {cat}"),
            )
            .on(id));
        }
        let name = match &self.name {
            Some(n) => Some(system_type_name(tx, cat, n, Some(id)).map_err(|e| e.on(id))?),
            None => None,
        };
        check_material(tx, self.material)?;
        let s = self.clone();
        tx.modify(id, |el| {
            if let Some(n) = name {
                el.name = Some(n);
            }
            if let ElementBody::MepSystemType(t) = &mut el.body {
                if let Some(c) = s.classification {
                    t.classification = c;
                }
                if let Some(a) = s.abbreviation {
                    t.abbreviation = a;
                }
                if s.material.is_some() {
                    t.material = s.material;
                }
                if s.ifc_predefined.is_some() {
                    t.ifc_predefined = s.ifc_predefined;
                }
            }
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

/// Check system seeds: elements with a connector of the system's domain.
fn check_seeds(
    tx: &Transaction,
    st: &MepSystemType,
    seeds: &[ElementId],
) -> Result<(), CommandError> {
    let domain = st.classification.domain();
    for id in seeds {
        let e = tx.element(*id)?;
        let cs = connectors_of(tx.doc(), e);
        if cs.is_empty() {
            return Err(err(
                "ferro.mep.not_a_connector",
                format!("{} has no connectors", e.label()),
            )
            .on(*id));
        }
        if !cs.iter().any(|c| c.domain == domain) {
            return Err(err(
                "ferro.mep.domain_mismatch",
                format!("{} has no {} connector", e.label(), domain.name()),
            )
            .on(*id));
        }
    }
    Ok(())
}

fn system_type_of(tx: &Transaction, id: ElementId) -> Result<MepSystemType, CommandError> {
    match &tx.element(id)?.body {
        ElementBody::MepSystemType(t) => Ok(t.clone()),
        _ => Err(err(
            "ferro.model.wrong_type",
            format!("{id} is not an MEP system type"),
        )
        .on(id)),
    }
}

/// Write the system's type on the curves it holds (`apply_to_curves`).
fn apply_to_curves(tx: &mut Transaction, system: ElementId) -> Result<(), CommandError> {
    let m = mep::system::membership(tx.doc());
    let st = tx.element(system)?.type_id;
    let members: Vec<ElementId> = m.members.get(&system).cloned().unwrap_or_default();
    for id in members {
        let is_flow_curve = tx.doc().get(id).is_some_and(|e| {
            matches!(e.body, ElementBody::MepCurve(_)) && domain_of(e.category).has_flow()
        });
        if is_flow_curve {
            tx.modify(id, |e| {
                if let ElementBody::MepCurve(c) = &mut e.body {
                    c.system_type = st;
                }
                Ok(())
            })?;
        }
    }
    Ok(())
}

/// Create a system (ADR 0019 §6, Revit *Create System*) of `system_type`
/// seeded by `elements` (terminals, fixtures, equipment). Without a name
/// it is `<abbreviation> <n>`. Fails with `ferro.model.wrong_type`,
/// `ferro.mep.not_a_connector`, `ferro.mep.domain_mismatch`,
/// `ferro.model.duplicate_name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateMepSystem {
    pub system_type: ElementId,
    pub elements: Vec<ElementId>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub base_equipment: Option<ElementId>,
    #[serde(default = "yes")]
    pub apply_to_curves: bool,
}

fn yes() -> bool {
    true
}

fn system_name(
    tx: &Transaction,
    cat: Category,
    st: &MepSystemType,
    name: Option<&str>,
    except: Option<ElementId>,
) -> Result<String, CommandError> {
    let taken = |n: &str| {
        tx.doc().elements().any(|e| {
            Some(e.id) != except
                && e.category == cat
                && matches!(e.body, ElementBody::MepSystem(_))
                && e.name.as_deref() == Some(n)
        })
    };
    match name {
        Some(n) if n.trim().is_empty() => {
            Err(err("ferro.model.invalid_name", "a system needs a name"))
        }
        Some(n) if taken(n) => Err(err(
            "ferro.model.duplicate_name",
            format!("{n:?} already exists"),
        )),
        Some(n) => Ok(n.to_string()),
        None => Ok((1..)
            .map(|k| format!("{} {k}", st.abbreviation))
            .find(|n| !taken(n))
            .unwrap_or_default()),
    }
}

impl Command for CreateMepSystem {
    const NAME: &'static str = "create_mep_system";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let st = system_type_of(tx, self.system_type)?;
        let cat = tx.element(self.system_type)?.category;
        check_seeds(tx, &st, &self.elements)?;
        if let Some(b) = self.base_equipment {
            check_seeds(tx, &st, &[b])?;
        }
        let name = system_name(tx, cat, &st, self.name.as_deref(), None)?;
        let mut seeds = self.elements.clone();
        seeds.dedup();
        let id = tx.create(
            cat,
            Some(name.clone()),
            None,
            ElementBody::MepSystem(MepSystem {
                seeds,
                base_equipment: self.base_equipment,
            }),
        )?;
        let t = self.system_type;
        tx.modify(id, |e| {
            e.type_id = Some(t);
            Ok(())
        })?;
        if self.apply_to_curves {
            apply_to_curves(tx, id)?;
        }
        Ok(json!({ "element": id, "name": name }))
    }
}

/// Edit a system: rename, add or remove seeds, change base equipment or
/// type; `apply_to_curves` (default true) writes the system type on its
/// curves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetMepSystem {
    pub id: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub add: Vec<ElementId>,
    #[serde(default)]
    pub remove: Vec<ElementId>,
    #[serde(default)]
    pub base_equipment: Option<ElementId>,
    #[serde(default)]
    pub system_type: Option<ElementId>,
    #[serde(default = "yes")]
    pub apply_to_curves: bool,
}

impl Command for SetMepSystem {
    const NAME: &'static str = "set_mep_system";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.id;
        let e = tx.element(id)?.clone();
        if !matches!(e.body, ElementBody::MepSystem(_)) {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{id} is not an MEP system"),
            )
            .on(id));
        }
        let type_id = self.system_type.or(e.type_id).ok_or_else(|| {
            err("ferro.model.wrong_type", format!("{id} has no system type")).on(id)
        })?;
        let st = system_type_of(tx, type_id)?;
        if tx.element(type_id)?.category != e.category {
            return Err(err(
                "ferro.mep.domain_mismatch",
                "a system keeps the category of its type",
            )
            .on(id));
        }
        check_seeds(tx, &st, &self.add)?;
        if let Some(b) = self.base_equipment {
            check_seeds(tx, &st, &[b])?;
        }
        let name = match &self.name {
            Some(n) => Some(system_name(tx, e.category, &st, Some(n), Some(id))?),
            None => None,
        };
        let s = self.clone();
        tx.modify(id, |el| {
            el.type_id = Some(type_id);
            if let Some(n) = name {
                el.name = Some(n);
            }
            if let ElementBody::MepSystem(m) = &mut el.body {
                m.seeds.retain(|x| !s.remove.contains(x));
                for a in &s.add {
                    if !m.seeds.contains(a) {
                        m.seeds.push(*a);
                    }
                }
                if s.base_equipment.is_some() {
                    m.base_equipment = s.base_equipment;
                }
            }
            Ok(())
        })?;
        if self.apply_to_curves {
            apply_to_curves(tx, id)?;
        }
        Ok(json!({ "element": id }))
    }
}

/// Drop deleted elements from systems (seeds, base equipment) and from
/// curves' system types, silently: an emptied system reports
/// `ferro.mep.system_empty` at regeneration.
pub(super) fn forget_deleted(tx: &mut Transaction, id: ElementId) -> Result<(), CommandError> {
    let users: Vec<ElementId> = tx
        .doc()
        .elements()
        .filter(|e| match &e.body {
            ElementBody::MepSystem(s) => s.seeds.contains(&id) || s.base_equipment == Some(id),
            ElementBody::MepCurve(c) => c.system_type == Some(id),
            _ => false,
        })
        .map(|e| e.id)
        .collect();
    for u in users {
        tx.modify(u, |e| {
            match &mut e.body {
                ElementBody::MepSystem(s) => {
                    s.seeds.retain(|x| *x != id);
                    if s.base_equipment == Some(id) {
                        s.base_equipment = None;
                    }
                }
                ElementBody::MepCurve(c) => c.system_type = None,
                _ => {}
            }
            Ok(())
        })?;
    }
    Ok(())
}
