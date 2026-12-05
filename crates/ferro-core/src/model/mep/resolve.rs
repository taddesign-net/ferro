//! Automatic fittings at nodes (ADR 0019 §7.5), as a pure plan: which
//! fittings go at a node, how they sit and which connection rows join them
//! to the curves. Commands apply the plan in their transaction; regeneration
//! never places fittings.

use super::connector::{opposite, Connector};
use super::curve::{
    curve_type, end_tangents, resolve_size, section_frame, MepCurve, MepCurveType, MepSize,
    Routing, RoutingRule,
};
use super::fitting::{self, FittingPartType};
use crate::math::{tol, Angle, Point3, QuantitySpec, UnitVec3, Vec3};
use crate::model::family::{self, Evaluated, FamilyDefinition, FamilyInputs};
use crate::model::{Category, Document, Element, ElementBody, ElementId, ParamValue};
use std::collections::BTreeMap;

/// One curve end at a node: the curve and its connector index (0 start,
/// 1 end).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeEnd {
    pub curve: ElementId,
    pub end: u32,
}

/// One side of a planned connection row: an existing element's connector,
/// or a connector of the `n`th planned fitting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Element(ElementId, u32),
    New(usize, u32),
}

/// A fitting to create (or to update in place when `reuse` is set).
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedFitting {
    pub family_type: ElementId,
    pub category: Category,
    pub part: FittingPartType,
    pub point: Point3,
    pub rotation: Angle,
    pub up: Vec3,
    pub level: Option<ElementId>,
    /// Instance parameters by key (sizes, angle).
    pub params: BTreeMap<String, ParamValue>,
    /// An existing fitting kept with its uid (same family type).
    pub reuse: Option<ElementId>,
}

/// What [`resolve_node`] decided for one node.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct NodePlan {
    pub fittings: Vec<PlannedFitting>,
    pub rows: Vec<(Target, Target)>,
    /// Warnings `(code, message)`: `ferro.mep.no_fitting`,
    /// `ferro.mep.too_many_connections`.
    pub warnings: Vec<(&'static str, String)>,
}

/// What a node knows about one of its curve ends.
#[derive(Debug, Clone)]
struct EndInfo {
    at: NodeEnd,
    element: Element,
    /// From the node into the curve.
    out: UnitVec3,
    size: MepSize,
    /// Section height axis at this end.
    up: Vec3,
    curve_type: Option<MepCurveType>,
}

fn info(doc: &Document, at: NodeEnd) -> Option<EndInfo> {
    let e = doc.get(at.curve)?;
    let ElementBody::MepCurve(c) = &e.body else {
        return None;
    };
    let (t0, t1) = end_tangents(&c.curve)?;
    let out = if at.end == 0 { t0 } else { -t1 };
    let t = curve_type(doc, e);
    let size = resolve_size(t, &c.size).map(|r| r.size).unwrap_or(c.size);
    let along = if at.end == 0 { t0 } else { t1 };
    Some(EndInfo {
        at,
        element: e.clone(),
        out,
        size,
        up: section_frame(along, c.roll.rad()).1,
        curve_type: t.cloned(),
    })
}

/// The drawn point of a curve end.
pub fn node_point(c: &MepCurve, end: u32) -> Point3 {
    if end == 0 {
        c.curve.start()
    } else {
        c.curve.end()
    }
}

fn pick(rules: &[RoutingRule], size: f64) -> Option<ElementId> {
    rules.iter().find(|r| r.fits(size)).map(|r| r.family_type)
}

fn group(r: &Routing, part: FittingPartType) -> &[RoutingRule] {
    match part {
        FittingPartType::Elbow => &r.elbow,
        FittingPartType::Tee | FittingPartType::Tap => &r.junction,
        FittingPartType::Cross => &r.cross,
        FittingPartType::Transition => &r.transition,
        FittingPartType::Union => &r.union,
        FittingPartType::Cap => &r.cap,
        _ => &[],
    }
}

/// The fitting type the routing preferences of `info`'s curve type give for
/// `part` at the curve's size; `None` when no rule fits.
fn rule_for(i: &EndInfo, part: FittingPartType) -> Option<ElementId> {
    let t = i.curve_type.as_ref()?;
    pick(group(&t.routing, part), i.size.nominal())
}

/// As [`rule_for`], skipping rules whose family is not of part type `part`
/// (a tap listed before a tee in the junction group).
fn rule_of_part(doc: &Document, i: &EndInfo, part: FittingPartType) -> Option<ElementId> {
    let t = i.curve_type.as_ref()?;
    group(&t.routing, part)
        .iter()
        .filter(|r| r.fits(i.size.nominal()))
        .map(|r| r.family_type)
        .find(|ft| {
            doc.get(*ft)
                .and_then(|te| crate::model::family_type::definition_of(doc, te))
                .and_then(|d| d.mep.as_ref()?.part_type)
                == Some(part)
        })
}

fn quantity(spec: QuantitySpec, value: f64) -> ParamValue {
    Evaluated::Number { value, spec }.to_param()
}

/// One connector's target: its outward direction from the node (the
/// direction the curve leaves in), size and section up.
#[derive(Debug, Clone, Copy)]
struct Want {
    dir: UnitVec3,
    size: MepSize,
    up: Vec3,
}

impl From<&EndInfo> for Want {
    fn from(i: &EndInfo) -> Want {
        Want {
            dir: i.out,
            size: i.size,
            up: i.up,
        }
    }
}

/// Orthonormal frame `(a, b, a × b)` from a direction and a second,
/// non-parallel reference.
fn frame(a: Vec3, r: Vec3) -> Option<[Vec3; 3]> {
    let a = a.normalize()?.as_vec();
    let b = (r - a * r.dot(a)).normalize()?.as_vec();
    Some([a, b, a.cross(b)])
}

/// The rotation taking local frame `l` to world frame `w`, applied to `v`.
fn rotate(l: &[Vec3; 3], w: &[Vec3; 3], v: Vec3) -> Vec3 {
    w[0] * v.dot(l[0]) + w[1] * v.dot(l[1]) + w[2] * v.dot(l[2])
}

/// Place a fitting of `family_type` at `point` with connector `j` facing
/// `wants[j]` (ADR 0019 §7.5): orientation from the first connector and the
/// first one not parallel to it (else the first curve's section up), sizes
/// written into each connector's size parameters (width and height swapped
/// where the section turns by 90°), the angle parameter set to `angle`.
/// `Err` (a reason) when the family cannot make it: its connectors then do
/// not coincide with the curve lines within `VERTEX_TOL`.
fn place(
    doc: &Document,
    family_type: ElementId,
    point: Point3,
    wants: &[Want],
    angle: Option<f64>,
    level: Option<ElementId>,
) -> Result<PlannedFitting, String> {
    let te = doc
        .get(family_type)
        .ok_or_else(|| format!("fitting type {family_type} is missing"))?;
    let def: &FamilyDefinition = crate::model::family_type::definition_of(doc, te)
        .ok_or_else(|| format!("{} is not a family type", te.label()))?;
    let m = def
        .mep
        .as_ref()
        .ok_or_else(|| format!("{} has no connectors", def.name))?;
    let part = m
        .part_type
        .ok_or_else(|| format!("{} is not a fitting", def.name))?;
    if m.connectors.len() != wants.len() {
        return Err(format!(
            "{} has {} connectors, the node needs {}",
            def.name,
            m.connectors.len(),
            wants.len()
        ));
    }
    let mut params: BTreeMap<String, ParamValue> = BTreeMap::new();
    if let (Some(a), Some(name)) = (angle, &m.angle) {
        let p = def
            .parameter(name)
            .ok_or_else(|| format!("{} has no parameter {name}", def.name))?;
        params.insert(p.key.clone(), quantity(QuantitySpec::Angle, a));
    }
    let inputs = |params: &BTreeMap<String, ParamValue>| FamilyInputs {
        type_values: te.params.clone(),
        instance_values: params.clone(),
    };
    let local = fitting::local_directions(def, &inputs(&params))
        .ok_or_else(|| format!("{} does not regenerate at this angle", def.name))?;
    let l1 = local[0].1.as_vec();
    let w1 = wants[0].dir.as_vec();
    let second = (1..wants.len()).find(|j| !local[*j].1.is_parallel(local[0].1));
    let (lf, wf) = match second {
        Some(j) => (
            frame(l1, local[j].1.as_vec()),
            frame(w1, wants[j].dir.as_vec()),
        ),
        None => {
            let lu = if l1.is_parallel(Vec3::Z) {
                Vec3::Y
            } else {
                Vec3::Z
            };
            (frame(l1, lu), frame(w1, wants[0].up))
        }
    };
    let (Some(lf), Some(wf)) = (lf, wf) else {
        return Err("the node has no orientation".into());
    };
    // Sizes, with the rectangular axes swapped when the fitting's section
    // is turned by 90° against the first curve's (one decision for the
    // whole fitting, so its section stays continuous).
    let local_up = if local[0].1.is_parallel(UnitVec3::Z) {
        Vec3::Y
    } else {
        Vec3::Z
    };
    let swapped = rotate(&lf, &wf, local_up).dot(wants[0].up).abs() < 0.5;
    for (j, c) in m.connectors.iter().enumerate() {
        let (w, h) = match wants[j].size {
            MepSize::Round { diameter } => (diameter, diameter),
            MepSize::Rectangular { width, height } => (width, height),
            MepSize::Oval { oval } => (oval.width, oval.height),
        };
        let (w, h) = if swapped { (h, w) } else { (w, h) };
        let mut set = |name: &Option<String>, v: f64| -> Result<(), String> {
            let Some(name) = name else { return Ok(()) };
            let p = def
                .parameter(name)
                .ok_or_else(|| format!("{} has no parameter {name}", def.name))?;
            let v = quantity(QuantitySpec::Length, v);
            if let Some(old) = params.get(&p.key) {
                if *old != v {
                    return Err(format!("{} cannot take two sizes on {name}", def.name));
                }
            }
            params.insert(p.key.clone(), v);
            Ok(())
        };
        match wants[j].size {
            MepSize::Round { diameter } => set(&c.size.diameter, diameter)?,
            _ => {
                set(&c.size.width, w)?;
                set(&c.size.height, h)?;
            }
        }
    }
    let local = fitting::local_directions(def, &inputs(&params))
        .ok_or_else(|| format!("{} does not regenerate at these sizes", def.name))?;
    for (j, (o, d)) in local.iter().enumerate() {
        let wd = rotate(&lf, &wf, d.as_vec());
        if !wd
            .normalize()
            .is_some_and(|wd| super::connector::same_way(wd, wants[j].dir))
        {
            return Err(format!(
                "{} cannot turn its connector {} onto the curve",
                def.name,
                j + 1
            ));
        }
        let wo = point + rotate(&lf, &wf, o.to_vec());
        let along = (wo - point).dot(wants[j].dir.as_vec());
        let off = ((wo - point) - wants[j].dir.as_vec() * along).length();
        if off > tol::VERTEX_TOL || along < -tol::VERTEX_TOL {
            return Err(format!(
                "connector {} of {} is off the curve",
                j + 1,
                def.name
            ));
        }
    }
    let hand = lf_to_world(&lf, &wf, Vec3::X);
    let up = lf_to_world(&lf, &wf, Vec3::Z);
    Ok(PlannedFitting {
        family_type,
        category: def.category,
        part,
        point,
        rotation: crate::model::family_instance::rotation_of(up, hand),
        up,
        level,
        params,
        reuse: None,
    })
}

fn lf_to_world(lf: &[Vec3; 3], wf: &[Vec3; 3], v: Vec3) -> Vec3 {
    rotate(lf, wf, v)
}

fn same_size(a: &MepSize, b: &MepSize) -> bool {
    match (a, b) {
        (MepSize::Round { diameter: x }, MepSize::Round { diameter: y }) => tol::eq_len(*x, *y),
        (
            MepSize::Rectangular {
                width: w1,
                height: h1,
            },
            MepSize::Rectangular {
                width: w2,
                height: h2,
            },
        ) => tol::eq_len(*w1, *w2) && tol::eq_len(*h1, *h2),
        (MepSize::Oval { oval: a }, MepSize::Oval { oval: b }) => {
            tol::eq_len(a.width, b.width) && tol::eq_len(a.height, b.height)
        }
        _ => false,
    }
}

fn row(a: Target, b: Target) -> (Target, Target) {
    (a, b)
}

fn curve_target(i: &EndInfo) -> Target {
    Target::Element(i.at.curve, i.at.end)
}

fn no_fitting(plan: &mut NodePlan, point: Point3, why: &str) {
    plan.warnings.push((
        "ferro.mep.no_fitting",
        format!(
            "no fitting at ({}, {}, {}): {why}",
            crate::math::format_number(point.x),
            crate::math::format_number(point.y),
            crate::math::format_number(point.z)
        ),
    ));
}

/// Join compatible curve ends directly (collinear, same size), for nodes
/// without a fitting.
fn direct_rows(plan: &mut NodePlan, ends: &[EndInfo]) {
    for i in 0..ends.len() {
        for j in i + 1..ends.len() {
            let (a, b) = (&ends[i], &ends[j]);
            if a.element.category == b.element.category
                && opposite(a.out, b.out)
                && same_size(&a.size, &b.size)
            {
                plan.rows.push(row(curve_target(a), curve_target(b)));
            }
        }
    }
}

/// A transition after a fitting connector `from` (planned fitting
/// `from.0`, connector `from.1`) towards curve end `to`, when its size
/// differs from `size`: the transition goes between them and takes the
/// curve's row. Returns `false` when no transition rule or family fits.
fn chain_transition(
    doc: &Document,
    plan: &mut NodePlan,
    from: (usize, u32),
    at: Point3,
    size: MepSize,
    to: &EndInfo,
) -> bool {
    let Some(ft) = rule_for(to, FittingPartType::Transition) else {
        return false;
    };
    let wants = [
        Want {
            dir: -to.out,
            size,
            up: to.up,
        },
        Want::from(to),
    ];
    match place(doc, ft, at, &wants, None, to.element.level_id) {
        Ok(mut f) => {
            // Slide the transition along the curve so its first connector
            // sits on the fitting connector it follows.
            if let Some(c1) = planned_connector(doc, &f, 0) {
                f.point += at - c1;
            }
            let k = plan.fittings.len();
            plan.fittings.push(f);
            plan.rows
                .push(row(Target::New(from.0, from.1), Target::New(k, 0)));
            plan.rows.push(row(Target::New(k, 1), curve_target(to)));
            true
        }
        Err(_) => false,
    }
}

/// The world origin of connector `j` of a planned fitting.
fn planned_connector(doc: &Document, f: &PlannedFitting, j: usize) -> Option<Point3> {
    let te = doc.get(f.family_type)?;
    let def = crate::model::family_type::definition_of(doc, te)?;
    let local = fitting::local_directions(
        def,
        &FamilyInputs {
            type_values: te.params.clone(),
            instance_values: f.params.clone(),
        },
    )?;
    let t = family::location_transform(
        f.point,
        crate::model::family_instance::hand_of(f.up, f.rotation),
        f.up.normalize()?,
        false,
        false,
    );
    Some(t.apply(local.get(j)?.0))
}

/// Decide the fittings at a node (ADR 0019 §7.5) where the curve ends
/// `ends` meet at `point`, in the given order (the first curve sizes an
/// elbow and picks the routing). Curves of another domain than the first
/// are left out. `reuse` is an existing fitting at the node: when the plan
/// places one fitting of the same family type, it keeps that element.
pub fn resolve_node(
    doc: &Document,
    point: Point3,
    ends: &[NodeEnd],
    reuse: Option<ElementId>,
) -> NodePlan {
    let mut plan = NodePlan::default();
    let infos: Vec<EndInfo> = ends.iter().filter_map(|e| info(doc, *e)).collect();
    let Some(first) = infos.first() else {
        return plan;
    };
    let domain = super::curve::domain_of(first.element.category);
    let infos: Vec<EndInfo> = infos
        .iter()
        .filter(|i| super::curve::domain_of(i.element.category) == domain)
        .cloned()
        .collect();
    let level = first.element.level_id;
    match infos.len() {
        0 | 1 => {}
        2 => {
            let (a, b) = (&infos[0], &infos[1]);
            if opposite(a.out, b.out) {
                if same_size(&a.size, &b.size) {
                    match rule_for(a, FittingPartType::Union).and_then(|ft| {
                        place(doc, ft, point, &[a.into(), b.into()], None, level).ok()
                    }) {
                        Some(f) => {
                            plan.fittings.push(f);
                            plan.rows.push(row(Target::New(0, 0), curve_target(a)));
                            plan.rows.push(row(Target::New(0, 1), curve_target(b)));
                        }
                        None => plan.rows.push(row(curve_target(a), curve_target(b))),
                    }
                } else {
                    let (big, small) = if a.size.nominal() >= b.size.nominal() {
                        (a, b)
                    } else {
                        (b, a)
                    };
                    match rule_for(big, FittingPartType::Transition)
                        .map(|ft| place(doc, ft, point, &[big.into(), small.into()], None, level))
                    {
                        Some(Ok(f)) => {
                            plan.fittings.push(f);
                            plan.rows.push(row(Target::New(0, 0), curve_target(big)));
                            plan.rows.push(row(Target::New(0, 1), curve_target(small)));
                        }
                        Some(Err(why)) => no_fitting(&mut plan, point, &why),
                        None => no_fitting(&mut plan, point, "the type has no transition rule"),
                    }
                }
            } else {
                let theta = (-a.out.dot(b.out)).clamp(-1.0, 1.0).acos();
                let want_b = Want {
                    size: a.size,
                    ..Want::from(b)
                };
                match rule_for(a, FittingPartType::Elbow)
                    .map(|ft| place(doc, ft, point, &[a.into(), want_b], Some(theta), level))
                {
                    Some(Ok(f)) => {
                        plan.fittings.push(f);
                        plan.rows.push(row(Target::New(0, 0), curve_target(a)));
                        if same_size(&a.size, &b.size) {
                            plan.rows.push(row(Target::New(0, 1), curve_target(b)));
                        } else {
                            let at = planned_connector(doc, &plan.fittings[0], 1).unwrap_or(point);
                            if !chain_transition(doc, &mut plan, (0, 1), at, a.size, b) {
                                no_fitting(&mut plan, point, "no transition after the elbow");
                            }
                        }
                    }
                    Some(Err(why)) => no_fitting(&mut plan, point, &why),
                    None => no_fitting(&mut plan, point, "the type has no elbow rule"),
                }
            }
        }
        3 => {
            let pairs = [(0, 1, 2), (0, 2, 1), (1, 2, 0)];
            let main = pairs
                .iter()
                .find(|(i, j, _)| opposite(infos[*i].out, infos[*j].out));
            match main {
                Some(&(i, j, k)) => {
                    let (a, b, br) = (&infos[i], &infos[j], &infos[k]);
                    let want_b = Want {
                        size: a.size,
                        ..Want::from(b)
                    };
                    let kind = a
                        .curve_type
                        .as_ref()
                        .map(|t| t.routing.junction_kind)
                        .unwrap_or_default();
                    let part = match kind {
                        super::curve::JunctionKind::Tee => FittingPartType::Tee,
                        super::curve::JunctionKind::Tap => FittingPartType::Tap,
                    };
                    match rule_for(a, part).map(|ft| {
                        place(doc, ft, point, &[a.into(), want_b, br.into()], None, level)
                    }) {
                        Some(Ok(f)) => {
                            plan.fittings.push(f);
                            plan.rows.push(row(Target::New(0, 0), curve_target(a)));
                            plan.rows.push(row(Target::New(0, 2), curve_target(br)));
                            if same_size(&a.size, &b.size) {
                                plan.rows.push(row(Target::New(0, 1), curve_target(b)));
                            } else {
                                let at =
                                    planned_connector(doc, &plan.fittings[0], 1).unwrap_or(point);
                                if !chain_transition(doc, &mut plan, (0, 1), at, a.size, b) {
                                    no_fitting(&mut plan, point, "no transition after the tee");
                                }
                            }
                        }
                        Some(Err(why)) => {
                            no_fitting(&mut plan, point, &why);
                            direct_rows(&mut plan, &infos);
                        }
                        None => {
                            no_fitting(&mut plan, point, "the type has no junction rule");
                            direct_rows(&mut plan, &infos);
                        }
                    }
                }
                None => {
                    no_fitting(&mut plan, point, "no two curves are in line");
                }
            }
        }
        4 => {
            let mut pairs: Vec<(usize, usize)> = Vec::new();
            for i in 0..4 {
                for j in i + 1..4 {
                    if opposite(infos[i].out, infos[j].out) {
                        pairs.push((i, j));
                    }
                }
            }
            if pairs.len() == 2 {
                let size = |p: (usize, usize)| infos[p.0].size.nominal();
                let (m, br) = if size(pairs[0]) >= size(pairs[1]) {
                    (pairs[0], pairs[1])
                } else {
                    (pairs[1], pairs[0])
                };
                let order = [m.0, m.1, br.0, br.1];
                let ws: Vec<Want> = order.iter().map(|i| Want::from(&infos[*i])).collect();
                match rule_for(&infos[m.0], FittingPartType::Cross)
                    .map(|ft| place(doc, ft, point, &ws, None, level))
                {
                    Some(Ok(f)) => {
                        plan.fittings.push(f);
                        for (c, i) in order.iter().enumerate() {
                            plan.rows
                                .push(row(Target::New(0, c as u32), curve_target(&infos[*i])));
                        }
                    }
                    Some(Err(why)) => {
                        no_fitting(&mut plan, point, &why);
                        direct_rows(&mut plan, &infos);
                    }
                    None => {
                        no_fitting(&mut plan, point, "the type has no cross rule");
                        direct_rows(&mut plan, &infos);
                    }
                }
            } else {
                no_fitting(&mut plan, point, "four curves need two in-line pairs");
            }
        }
        n => {
            plan.warnings.push((
                "ferro.mep.too_many_connections",
                format!("{n} curves meet at one node; a node takes at most 4"),
            ));
            no_fitting(&mut plan, point, "too many curves");
        }
    }
    if let (Some(r), Some(f)) = (reuse, plan.fittings.first_mut()) {
        if doc.get(r).and_then(|e| e.type_id) == Some(f.family_type) {
            f.reuse = Some(r);
        }
    }
    plan
}

/// A cap on an open curve end (Revit *Cap Open Ends*), from the cap rule of
/// its type; `None` when there is no rule or the family cannot make it.
pub fn cap_plan(doc: &Document, at: NodeEnd) -> Option<NodePlan> {
    let i = info(doc, at)?;
    let ElementBody::MepCurve(c) = &i.element.body else {
        return None;
    };
    let point = node_point(c, at.end);
    let ft = rule_for(&i, FittingPartType::Cap)?;
    let f = place(doc, ft, point, &[Want::from(&i)], None, i.element.level_id).ok()?;
    Some(NodePlan {
        fittings: vec![f],
        rows: vec![row(Target::New(0, 0), curve_target(&i))],
        warnings: Vec::new(),
    })
}

/// The connector of `e` connected to curve end `at`, through an MEP
/// connection row: `(element, connector index)`.
pub fn connected_to(doc: &Document, element: ElementId, index: u32) -> Vec<(ElementId, u32)> {
    doc.relationships()
        .filter_map(|r| {
            let idx = r.connectors?;
            let pos = r.elements.iter().position(|x| *x == element)?;
            (idx[pos] == index).then(|| (r.elements[1 - pos], idx[1 - pos]))
        })
        .collect()
}

/// The curve ends at the node of curve end `at` and the fitting there:
/// the ends joined to it directly, or through a fitting (and that fitting's
/// other curves). The fitting's connectors give the order.
pub fn node_of(doc: &Document, at: NodeEnd) -> (Vec<NodeEnd>, Option<ElementId>) {
    let mut ends = vec![at];
    let mut fitting = None;
    for (o, oi) in connected_to(doc, at.curve, at.end) {
        let Some(oe) = doc.get(o) else { continue };
        match &oe.body {
            ElementBody::MepCurve(_) => ends.push(NodeEnd { curve: o, end: oi }),
            ElementBody::FamilyInstance(_) if fitting::part_type_of(doc, oe).is_some() => {
                fitting = Some(o);
                let mut by_index: Vec<(u32, NodeEnd)> = Vec::new();
                let cs: Vec<Connector> = super::connectors_of(doc, oe);
                for c in cs {
                    for (x, xi) in connected_to(doc, o, c.index) {
                        if doc
                            .get(x)
                            .is_some_and(|x| matches!(x.body, ElementBody::MepCurve(_)))
                        {
                            by_index.push((c.index, NodeEnd { curve: x, end: xi }));
                        } else if let Some(xe) = doc.get(x) {
                            // A chained transition: its far curve.
                            if fitting::part_type_of(doc, xe) == Some(FittingPartType::Transition) {
                                for (y, yi) in connected_to(doc, x, 1 - xi.min(1)) {
                                    if doc
                                        .get(y)
                                        .is_some_and(|y| matches!(y.body, ElementBody::MepCurve(_)))
                                    {
                                        by_index.push((c.index, NodeEnd { curve: y, end: yi }));
                                    }
                                }
                            }
                        }
                    }
                }
                by_index.sort();
                ends = by_index.into_iter().map(|(_, e)| e).collect();
            }
            _ => {}
        }
    }
    (ends, fitting)
}

/// A fitting changed in place (ADR 0019 amendment 4): the node plan, whose
/// single fitting reuses `fitting` with a new family type, and the chained
/// transitions that go.
#[derive(Debug, Clone, PartialEq)]
pub struct ChangePlan {
    pub fitting: ElementId,
    pub plan: NodePlan,
    pub gone: Vec<ElementId>,
}

/// What a fitting connector reaches: a curve end (and the transition
/// chained between them), nothing, or another element.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Reach {
    Open,
    Curve(NodeEnd, Option<ElementId>),
    Other,
}

fn reach(doc: &Document, f: ElementId, index: u32) -> Reach {
    let joined = connected_to(doc, f, index);
    let Some(&(o, oi)) = joined.first() else {
        return Reach::Open;
    };
    let Some(oe) = doc.get(o) else {
        return Reach::Other;
    };
    if matches!(oe.body, ElementBody::MepCurve(_)) {
        return Reach::Curve(NodeEnd { curve: o, end: oi }, None);
    }
    if fitting::part_type_of(doc, oe) == Some(FittingPartType::Transition) {
        let far = connected_to(doc, o, 1 - oi.min(1));
        if let Some(&(y, yi)) = far.first() {
            if doc
                .get(y)
                .is_some_and(|y| matches!(y.body, ElementBody::MepCurve(_)))
            {
                return Reach::Curve(NodeEnd { curve: y, end: yi }, Some(o));
            }
        }
    }
    Reach::Other
}

fn reach_info(doc: &Document, r: Reach) -> Option<EndInfo> {
    match r {
        Reach::Curve(at, _) => info(doc, at),
        _ => None,
    }
}

fn chained(rs: &[Reach]) -> Vec<ElementId> {
    rs.iter()
        .filter_map(|r| match r {
            Reach::Curve(_, t) => *t,
            _ => None,
        })
        .collect()
}

fn info_point(i: &EndInfo) -> Point3 {
    match &i.element.body {
        ElementBody::MepCurve(c) => node_point(c, i.at.end),
        _ => Point3::ORIGIN,
    }
}

fn size_text(s: &MepSize) -> String {
    format!("{} mm", crate::math::format_number(s.nominal()))
}

/// The fitting element and part type, `Err` (a reason) when `f` is not a
/// fitting of `want`.
fn fitting_of(doc: &Document, f: ElementId, want: FittingPartType) -> Result<Element, String> {
    let e = doc.get(f).ok_or_else(|| format!("{f} is missing"))?;
    match fitting::part_type_of(doc, e) {
        Some(p) if p == want => Ok(e.clone()),
        _ => Err(format!(
            "{} is not {}",
            e.label(),
            if want == FittingPartType::Elbow {
                "an elbow"
            } else {
                "a tee"
            }
        )),
    }
}

/// Upgrade an elbow to a tee (ADR 0019 amendment 4): the curve at `c1`
/// stays the main run, the curve at `c2` becomes the branch `c3`, and the
/// new `c2` is left open, in line with `c1`. The tee is the first
/// `junction` rule of `c1`'s curve type that fits its size and is a tee. `Err` (a
/// reason) when `f` is not an elbow joined to two curves, when no rule fits
/// or when the family cannot make the tee.
pub fn upgrade_plan(doc: &Document, f: ElementId) -> Result<ChangePlan, String> {
    let e = fitting_of(doc, f, FittingPartType::Elbow)?;
    let rs = [reach(doc, f, 0), reach(doc, f, 1)];
    let (Some(a), Some(b)) = (reach_info(doc, rs[0]), reach_info(doc, rs[1])) else {
        return Err(format!(
            "{} needs a curve on both connectors to become a tee",
            e.label()
        ));
    };
    let ft = rule_of_part(doc, &a, FittingPartType::Tee)
        .ok_or_else(|| format!("the type has no tee rule for {}", size_text(&a.size)))?;
    open_tee(doc, &e, ft, &a, &b, chained(&rs))
}

/// A tee of `family_type` reusing fitting `e`: `c1` on main run end `a`,
/// `c2` open in line with it, `c3` on branch end `b`.
fn open_tee(
    doc: &Document,
    e: &Element,
    family_type: ElementId,
    a: &EndInfo,
    b: &EndInfo,
    gone: Vec<ElementId>,
) -> Result<ChangePlan, String> {
    let run_on = Want {
        dir: -a.out,
        size: a.size,
        up: a.up,
    };
    let mut tee = place(
        doc,
        family_type,
        info_point(a),
        &[a.into(), run_on, b.into()],
        None,
        e.level_id,
    )?;
    tee.reuse = Some(e.id);
    Ok(ChangePlan {
        fitting: e.id,
        plan: NodePlan {
            fittings: vec![tee],
            rows: vec![
                row(Target::New(0, 0), curve_target(a)),
                row(Target::New(0, 2), curve_target(b)),
            ],
            warnings: Vec::new(),
        },
        gone,
    })
}

/// Re-plan a tee whose only open connector is a run end (an upgraded
/// elbow, ADR 0019 amendment 4) when its node is re-resolved (§7.6): it
/// stays a tee with the same id, the joined run end on `c1`, `c2` open and
/// the branch on `c3`. With `keep` the tee keeps its family type, else it
/// takes the first tee rule of the run curve's type. `None` for any other
/// fitting, or when the tee cannot be placed (the node then resolves from
/// its curves).
pub fn open_tee_plan(doc: &Document, f: ElementId, keep: bool) -> Option<ChangePlan> {
    let e = fitting_of(doc, f, FittingPartType::Tee).ok()?;
    let rs = [reach(doc, f, 0), reach(doc, f, 1), reach(doc, f, 2)];
    let run = match rs {
        [Reach::Open, r @ Reach::Curve(..), b @ Reach::Curve(..)]
        | [r @ Reach::Curve(..), Reach::Open, b @ Reach::Curve(..)] => (r, b),
        _ => return None,
    };
    let (a, b) = (reach_info(doc, run.0)?, reach_info(doc, run.1)?);
    let ft = if keep {
        e.type_id?
    } else {
        rule_of_part(doc, &a, FittingPartType::Tee)?
    };
    open_tee(doc, &e, ft, &a, &b, chained(&rs)).ok()
}

/// Downgrade a tee to an elbow (ADR 0019 amendment 4): the tee needs
/// exactly one open connector, a run end (`c1` or `c2`); the elbow is the
/// first `elbow` rule of the remaining run curve's type that fits its size
/// and joins that curve to the branch (through a transition when their
/// sizes differ). `Err` (a reason) otherwise.
pub fn downgrade_plan(doc: &Document, f: ElementId) -> Result<ChangePlan, String> {
    let e = fitting_of(doc, f, FittingPartType::Tee)?;
    let rs = [reach(doc, f, 0), reach(doc, f, 1), reach(doc, f, 2)];
    if rs.contains(&Reach::Other) {
        return Err(format!(
            "{} is joined to an element that is not a curve",
            e.label()
        ));
    }
    let open: Vec<usize> = (0..3).filter(|i| rs[*i] == Reach::Open).collect();
    let run = match open.as_slice() {
        [0] => 1,
        [1] => 0,
        [] => return Err(format!("{} has no open connector", e.label())),
        [2] => return Err(format!("{}'s branch is open, not a run end", e.label())),
        _ => return Err(format!("{} has more than one open connector", e.label())),
    };
    let (Some(r), Some(br)) = (reach_info(doc, rs[run]), reach_info(doc, rs[2])) else {
        return Err(format!("{} is not joined to curves", e.label()));
    };
    let ft = rule_of_part(doc, &r, FittingPartType::Elbow)
        .ok_or_else(|| format!("the type has no elbow rule for {}", size_text(&r.size)))?;
    let point = info_point(&r);
    let theta = (-r.out.dot(br.out)).clamp(-1.0, 1.0).acos();
    let want_br = Want {
        size: r.size,
        ..Want::from(&br)
    };
    let mut elbow = place(
        doc,
        ft,
        point,
        &[(&r).into(), want_br],
        Some(theta),
        e.level_id,
    )?;
    elbow.reuse = Some(f);
    let mut plan = NodePlan {
        fittings: vec![elbow],
        rows: vec![row(Target::New(0, 0), curve_target(&r))],
        warnings: Vec::new(),
    };
    if same_size(&r.size, &br.size) {
        plan.rows.push(row(Target::New(0, 1), curve_target(&br)));
    } else {
        let at = planned_connector(doc, &plan.fittings[0], 1).unwrap_or(point);
        if !chain_transition(doc, &mut plan, (0, 1), at, r.size, &br) {
            return Err(format!(
                "no transition fits between {} and {}",
                size_text(&r.size),
                size_text(&br.size)
            ));
        }
    }
    Ok(ChangePlan {
        fitting: f,
        plan,
        gone: chained(&rs),
    })
}
