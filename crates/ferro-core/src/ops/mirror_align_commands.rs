//! Mirror and align (ADR 0017): `mirror_elements` reflects elements across a
//! plane keeping BIM handedness rules; `align_elements` translates elements
//! so a picked edge or face lies on a reference plane. Each `NAME` is also
//! the MCP tool name.

use super::commands::{transform_elements, Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::geom::Curve;
use crate::math::{tol, Angle, Length, Point2, Point3, Transform, UnitVec3, Vec3};
use crate::model::beam::YJustification;
use crate::model::railing::RailingSide;
use crate::model::{generate, slab, ElementBody, ElementId, RunLocationLine, StairLanding};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

/// A mirror plane through `point` with normal `normal` (mm; any length).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MirrorPlane {
    pub point: Point3,
    pub normal: Vec3,
}

/// A mirror axis in plan from `start` to `end` (mm; z ignored): the mirror
/// plane is vertical through it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MirrorAxis {
    pub start: Point3,
    pub end: Point3,
}

/// Mirror elements across a plane (Revit *Mirror*, ADR 0017 §1). Give
/// exactly one of `plane` or `axis`. Walls are reversed so their exterior
/// lands on the mirrored side, hosted doors and windows follow, floors keep
/// their winding, Forms keep outward faces and their face ids; the bodies
/// of ADR 0015 follow §1.6 (mirrored columns and beams, stairs that keep
/// climbing). With `copy` the originals stay and copies are mirrored.
/// Returns `{elements}`.
///
/// Fails with `ferro.ops.invalid_mirror_plane`,
/// `ferro.ops.mirror_plane_not_vertical` (anything but Forms, model
/// curves, reference planes and annotations),
/// `ferro.ops.nothing_selected`, `ferro.model.not_movable`,
/// `ferro.opening.no_host`, `ferro.model.not_found` and
/// `ferro.model.pinned`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MirrorElements {
    pub elements: Vec<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plane: Option<MirrorPlane>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<MirrorAxis>,
    #[serde(default)]
    pub copy: bool,
}

impl MirrorElements {
    /// The mirror plane (point, unit normal) from `plane` or `axis`.
    pub fn mirror_plane(&self) -> Result<(Point3, UnitVec3), CommandError> {
        match (self.plane, self.axis) {
            (Some(p), None) => {
                let n = p.normal.normalize().ok_or_else(|| {
                    err(
                        "ferro.ops.invalid_mirror_plane",
                        "the mirror plane normal is zero",
                    )
                })?;
                Ok((p.point, n))
            }
            (None, Some(a)) => {
                let d = Vec3::new(a.end.x - a.start.x, a.end.y - a.start.y, 0.0);
                if d.length() <= tol::VERTEX_TOL {
                    return Err(err(
                        "ferro.ops.invalid_mirror_plane",
                        "the mirror axis is too short in plan",
                    ));
                }
                let n = Vec3::new(-d.y, d.x, 0.0).normalize().ok_or_else(|| {
                    err(
                        "ferro.ops.invalid_mirror_plane",
                        "the mirror axis is too short in plan",
                    )
                })?;
                Ok((a.start, n))
            }
            _ => Err(err(
                "ferro.ops.invalid_mirror_plane",
                "give exactly one of plane or axis",
            )),
        }
    }
}

impl Command for MirrorElements {
    const NAME: &'static str = "mirror_elements";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        if self.elements.is_empty() {
            return Err(err("ferro.ops.nothing_selected", "no elements to mirror"));
        }
        let (origin, normal) = self.mirror_plane()?;
        let m = Transform::mirror(origin, normal);
        let vertical = normal.as_vec().z.abs() <= tol::ANGLE_TOL;
        let ids = unique(&self.elements);
        let set: BTreeSet<ElementId> = ids.iter().copied().collect();
        for id in &ids {
            tx.element(*id)?;
        }
        if !self.copy {
            mirror_elements(tx, &ids, &set, &m, vertical)?;
            return Ok(json!({ "elements": ids }));
        }
        let mut created = Vec::new();
        let mut mirrored = Vec::new();
        for id in &ids {
            if tx.element(*id)?.host_id.is_some_and(|h| set.contains(&h)) {
                continue;
            }
            let hosted: Vec<ElementId> = tx
                .doc()
                .elements()
                .filter(|o| o.host_id == Some(*id))
                .map(|o| o.id)
                .collect();
            let new = tx.duplicate(*id)?;
            created.push(new);
            mirrored.push(new);
            super::datum_commands::rename_copied_grid(tx, new)?;
            for h in hosted {
                let c = tx.duplicate(h)?;
                tx.modify(c, |e| {
                    e.host_id = Some(new);
                    if let ElementBody::FamilyInstance(i) = &mut e.body {
                        if let Some(r) = &mut i.host {
                            r.element = new;
                        }
                    }
                    Ok(())
                })?;
                created.push(c);
            }
        }
        let copies: BTreeSet<ElementId> = mirrored.iter().copied().collect();
        mirror_elements(tx, &mirrored, &copies, &m, vertical)?;
        Ok(json!({ "elements": created }))
    }
}

/// `ids` without repeats, in first-seen order (a repeated id is mirrored or
/// aligned once).
fn unique(ids: &[ElementId]) -> Vec<ElementId> {
    let mut seen = BTreeSet::new();
    ids.iter().copied().filter(|id| seen.insert(*id)).collect()
}

/// Plan length of a wall's location curve (mm), the measure of opening
/// positions.
fn plan_length(c: &Curve) -> f64 {
    match c {
        Curve::Line(l) => {
            let (a, b) = (l.start(), l.end());
            ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt()
        }
        Curve::Arc(a) => a.length(),
        Curve::Nurbs(n) => n.length(),
    }
}

fn not_vertical(id: ElementId) -> CommandError {
    err(
        "ferro.ops.mirror_plane_not_vertical",
        "only Forms, model curves, reference planes and annotations mirror across a plane that is not vertical",
    )
    .on(id)
}

/// Mirror `ids` in place with `m`; `set` holds every mirrored id (openings
/// whose host is in it follow the host).
fn mirror_elements(
    tx: &mut Transaction,
    ids: &[ElementId],
    set: &BTreeSet<ElementId>,
    m: &Transform,
    vertical: bool,
) -> Result<(), CommandError> {
    for id in ids {
        let e = tx.element(*id)?.clone();
        match &e.body {
            ElementBody::FamilyInstance(fi) => {
                if !vertical {
                    return Err(not_vertical(*id));
                }
                let host = fi.host.as_ref().map(|h| h.element).or(e.host_id);
                if host.is_some_and(|h| set.contains(&h)) {
                    continue;
                }
                super::family_commands::mirror_instance(tx, *id, m)?;
            }
            ElementBody::Opening(o) => {
                if !vertical {
                    return Err(not_vertical(*id));
                }
                let Some(h) = e.host_id else {
                    return Err(err(
                        "ferro.opening.no_host",
                        "a door or window mirrors along its host wall",
                    )
                    .on(*id));
                };
                if set.contains(&h) {
                    continue;
                }
                let host = tx.element(h)?;
                let frame = host
                    .as_wall()
                    .and_then(|w| generate::wall_layout(tx.doc(), host, w).ok())
                    .and_then(|l| l.frame());
                let Some((s, d, _)) = frame else {
                    return Err(err(
                        "ferro.opening.no_host",
                        "a door or window mirrors along a straight host wall",
                    )
                    .on(*id));
                };
                let c = s + d * o.position.mm();
                let q = m.apply(Point3::new(c.x, c.y, 0.0));
                let u = (Point2::new(q.x, q.y) - s).dot(d);
                tx.modify(*id, |e| {
                    if let ElementBody::Opening(o) = &mut e.body {
                        o.position = Length::from_mm(u);
                    }
                    Ok(())
                })?;
            }
            ElementBody::Wall(w) => {
                if !vertical {
                    return Err(not_vertical(*id));
                }
                let curve = w.curve.transformed(m)?.reversed();
                let len = plan_length(&curve);
                tx.modify(*id, |e| {
                    if let ElementBody::Wall(w) = &mut e.body {
                        w.curve = curve;
                        std::mem::swap(&mut w.join_start, &mut w.join_end);
                    }
                    Ok(())
                })?;
                let hosted: Vec<ElementId> = tx
                    .doc()
                    .elements()
                    .filter(|o| o.host_id == Some(*id))
                    .map(|o| o.id)
                    .collect();
                for h in hosted {
                    tx.modify(h, |e| {
                        if let ElementBody::Opening(o) = &mut e.body {
                            o.position = Length::from_mm(len - o.position.mm());
                        }
                        Ok(())
                    })?;
                }
                super::family_commands::mirror_wall_hosted(tx, *id, len)?;
            }
            ElementBody::Floor(_) => {
                if !vertical {
                    return Err(not_vertical(*id));
                }
                tx.modify(*id, |e| {
                    if let ElementBody::Floor(f) = &mut e.body {
                        f.outer = mirror_loop(&f.outer, m);
                        f.holes = f.holes.iter().map(|h| mirror_loop(h, m)).collect();
                        if let Some(s) = &mut f.slope {
                            s.edge = slab::mirrored_edge(s.edge, f.outer.len());
                        }
                    }
                    Ok(())
                })?;
            }
            ElementBody::Ceiling(_) => {
                if !vertical {
                    return Err(not_vertical(*id));
                }
                tx.modify(*id, |e| {
                    if let ElementBody::Ceiling(c) = &mut e.body {
                        c.outer = mirror_loop(&c.outer, m);
                        c.holes = c.holes.iter().map(|h| mirror_loop(h, m)).collect();
                        if let Some(s) = &mut c.slope {
                            s.edge = slab::mirrored_edge(s.edge, c.outer.len());
                        }
                    }
                    Ok(())
                })?;
            }
            ElementBody::Roof(_) => {
                if !vertical {
                    return Err(not_vertical(*id));
                }
                tx.modify(*id, |e| {
                    if let ElementBody::Roof(r) = &mut e.body {
                        mirror_roof(r, m);
                    }
                    Ok(())
                })?;
            }
            ElementBody::Form(_) => {
                tx.modify(*id, |e| {
                    if let ElementBody::Form(f) = &mut e.body {
                        f.body.transform(m);
                    }
                    Ok(())
                })?;
            }
            ElementBody::ModelCurve(c) => {
                let mirrored = c.transformed(m)?;
                tx.modify(*id, |e| {
                    e.body = ElementBody::ModelCurve(mirrored);
                    Ok(())
                })?;
            }
            ElementBody::Column(_)
            | ElementBody::Beam(_)
            | ElementBody::Grid(_)
            | ElementBody::Stair(_)
            | ElementBody::Railing(_)
            | ElementBody::Room(_)
            | ElementBody::RoomSeparationLine(_) => {
                if !vertical {
                    return Err(not_vertical(*id));
                }
                tx.modify(*id, |e| mirror_plan_body(&mut e.body, m))?;
                if matches!(e.body, ElementBody::Stair(_)) {
                    let railings: Vec<ElementId> = tx
                        .doc()
                        .elements()
                        .filter(|o| o.host_id == Some(*id))
                        .map(|o| o.id)
                        .collect();
                    for r in railings {
                        tx.modify(r, |e| {
                            if let ElementBody::Railing(r) = &mut e.body {
                                r.side = match r.side {
                                    RailingSide::Left => RailingSide::Right,
                                    RailingSide::Right => RailingSide::Left,
                                };
                            }
                            Ok(())
                        })?;
                    }
                }
            }
            ElementBody::Foundation(_) if e.host_id.is_some() => {
                // A wall foundation follows its wall.
            }
            ElementBody::Foundation(_) => {
                if !vertical {
                    return Err(not_vertical(*id));
                }
                tx.modify(*id, |e| {
                    if let ElementBody::Foundation(f) = &mut e.body {
                        let q = m.apply(Point3::new(f.location.x, f.location.y, 0.0));
                        f.location = Point3::new(q.x, q.y, 0.0);
                        let r = f.rotation.rad();
                        let u = m.apply_vec(Vec3::new(r.cos(), r.sin(), 0.0));
                        f.rotation = Angle::from_rad(u.y.atan2(u.x));
                        if !f.outline.is_empty() {
                            f.outline = mirror_loop(&f.outline, m);
                        }
                        f.holes = f.holes.iter().map(|h| mirror_loop(h, m)).collect();
                    }
                    Ok(())
                })?;
            }
            ElementBody::ReferencePlane(_) => {
                tx.modify(*id, |e| {
                    if let ElementBody::ReferencePlane(r) = &mut e.body {
                        super::datum_commands::transform_reference_plane(r, m);
                    }
                    Ok(())
                })?;
            }
            ElementBody::ReferenceLine(_) | ElementBody::ReferencePoint(_) => {
                tx.modify(*id, |e| {
                    match &mut e.body {
                        ElementBody::ReferenceLine(r) => {
                            super::datum_commands::transform_reference_line(r, m)
                        }
                        ElementBody::ReferencePoint(r) => r.point = m.apply(r.point),
                        _ => {}
                    }
                    Ok(())
                })?;
            }
            ElementBody::Level(_) => {
                return Err(err(
                    "ferro.model.not_movable",
                    "levels move with set_level_elevation",
                )
                .on(*id))
            }
            ElementBody::TextNote(_)
            | ElementBody::Dimension(_)
            | ElementBody::AnnotationTag(_) => {
                tx.modify(*id, |e| {
                    match &mut e.body {
                        ElementBody::TextNote(n) => n.transform(m),
                        ElementBody::Dimension(d) => d.transform(m),
                        ElementBody::AnnotationTag(g) => g.transform(m),
                        _ => {}
                    }
                    Ok(())
                })?;
            }
            _ => {
                return Err(err(
                    "ferro.model.not_movable",
                    "types, materials, phases, views and design options have no location",
                )
                .on(*id))
            }
        }
    }
    Ok(())
}

/// Reflect a body placed in plan by the vertical-plane mirror `m` (ADR 0017
/// §1.6): columns and beams toggle `mirrored` and turn their section with
/// the reflected axis, beams also swap left / right justification and
/// negate their roll; grids, rooms and separation lines reflect their
/// points; stair runs keep climbing the same way and swap a left / right
/// location line; a free railing reflects its rail (a hosted one stays on
/// its host; its stair swaps its side).
fn mirror_plan_body(body: &mut ElementBody, m: &Transform) -> Result<(), CommandError> {
    match body {
        ElementBody::Column(c) => {
            let flat = |p: Point3| {
                let q = m.apply(Point3::new(p.x, p.y, 0.0));
                Point3::new(q.x, q.y, p.z)
            };
            c.location = flat(c.location);
            if let Some(s) = &mut c.slant {
                s.top = flat(s.top);
            }
            let r = c.rotation.rad();
            let u = m.apply_vec(Vec3::new(r.cos(), r.sin(), 0.0));
            c.rotation = Angle::from_rad((-u.y).atan2(-u.x));
            c.mirrored = !c.mirrored;
        }
        ElementBody::Beam(b) => {
            b.curve = b.curve.transformed(m)?;
            b.rotation = Angle::from_rad(-b.rotation.rad());
            b.y_justification = match b.y_justification {
                YJustification::Left => YJustification::Right,
                YJustification::Right => YJustification::Left,
                YJustification::Center => YJustification::Center,
            };
            b.mirrored = !b.mirrored;
        }
        ElementBody::Grid(g) => super::datum_commands::transform_grid(g, m, 0.0)?,
        ElementBody::Stair(s) => {
            for r in &mut s.runs {
                r.path = super::stair_commands::transform_path(&r.path, m, true)?;
                r.location_line = match r.location_line {
                    RunLocationLine::Left => RunLocationLine::Right,
                    RunLocationLine::Right => RunLocationLine::Left,
                    RunLocationLine::Center => RunLocationLine::Center,
                };
            }
            for l in &mut s.landings {
                if let StairLanding::Outline { outline } = l {
                    *outline = mirror_loop(outline, m);
                }
            }
        }
        ElementBody::Railing(r) => {
            if !r.rail.is_empty() {
                r.rail = super::stair_commands::transform_path(&r.rail, m, false)?;
            }
        }
        ElementBody::Room(r) => {
            let q = m.apply(Point3::new(r.point.x, r.point.y, 0.0));
            r.point = Point2::new(q.x, q.y);
        }
        ElementBody::RoomSeparationLine(l) => {
            let c = super::stair_commands::transform_path(std::slice::from_ref(&l.curve), m, true)?;
            if let Some(c) = c.into_iter().next() {
                l.curve = c;
            }
        }
        _ => {}
    }
    Ok(())
}

/// A roof reflected by a vertical plane: a footprint keeps its winding
/// (reversed, first point kept, edge settings following their edges); an
/// extrusion keeps its profile order, so its depth range flips sides.
fn mirror_roof(r: &mut crate::model::Roof, m: &Transform) {
    match &mut r.shape {
        crate::model::RoofShape::Footprint { points, edges, .. } => {
            let n = points.len();
            *points = mirror_loop(points, m);
            if edges.len() == n {
                let old = edges.clone();
                for (k, e) in edges.iter_mut().enumerate() {
                    *e = old[slab::mirrored_edge(k, n)];
                }
            }
        }
        crate::model::RoofShape::Extrusion {
            profile,
            start,
            end,
        } => {
            for p in profile.iter_mut() {
                let q = m.apply(Point3::new(p.x, p.y, 0.0));
                *p = Point3::new(q.x, q.y, p.z);
            }
            let (s, e) = (*start, *end);
            *start = Length::from_mm(-e.mm());
            *end = Length::from_mm(-s.mm());
        }
    }
}

/// A plan loop reflected by `m` and reversed (first vertex kept), so its
/// winding is unchanged.
fn mirror_loop(pts: &[Point2], m: &Transform) -> Vec<Point2> {
    let f = |p: &Point2| {
        let q = m.apply(Point3::new(p.x, p.y, 0.0));
        Point2::new(q.x, q.y)
    };
    let mut out: Vec<Point2> = pts.iter().map(f).collect();
    if out.len() > 1 {
        out[1..].reverse();
    }
    out
}

/// An align reference (ADR 0017 §2): a point plus a face `normal` or an
/// edge `direction` (mm; any length), or a bare point for a target.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AlignReference {
    pub point: Point3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<Vec3>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<Vec3>,
}

fn invalid_reference(msg: &str) -> CommandError {
    err("ferro.ops.invalid_reference", msg.to_string())
}

impl AlignReference {
    /// Unit normal of the alignment plane this reference defines.
    pub fn plane_normal(&self) -> Result<UnitVec3, CommandError> {
        match (self.normal, self.direction) {
            (Some(n), None) => n
                .normalize()
                .ok_or_else(|| invalid_reference("the reference normal is zero")),
            (None, Some(d)) => {
                let d = d
                    .normalize()
                    .ok_or_else(|| invalid_reference("the reference edge direction is zero"))?;
                UnitVec3::Z.cross(d).ok_or_else(|| {
                    invalid_reference("a vertical reference edge needs a face normal instead")
                })
            }
            _ => Err(invalid_reference(
                "give exactly one of normal (face) or direction (edge) for the reference",
            )),
        }
    }
}

/// Align elements to a reference (Revit *Align*, ADR 0017 §2): translate
/// them along the reference plane's normal so `target_reference` lies on
/// the plane shifted by `offset` (mm). Returns `{elements, vector,
/// distance}` (mm); a distance within `VERTEX_TOL` changes nothing.
///
/// Fails with `ferro.ops.invalid_reference`, `ferro.ops.not_parallel`,
/// `ferro.ops.lock_not_supported` (`lock: true`),
/// `ferro.ops.nothing_selected`, `ferro.model.not_movable`,
/// `ferro.model.not_found` and `ferro.model.pinned`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlignElements {
    pub elements: Vec<ElementId>,
    pub reference: AlignReference,
    pub target_reference: AlignReference,
    #[serde(default)]
    pub offset: Length,
    #[serde(default)]
    pub lock: bool,
}

impl AlignElements {
    /// The translation (mm) that aligns the target to the reference.
    pub fn vector(&self) -> Result<Vec3, CommandError> {
        let n = self.reference.plane_normal()?;
        let t = &self.target_reference;
        match (t.normal, t.direction) {
            (Some(_), Some(_)) => {
                return Err(invalid_reference(
                    "give at most one of normal or direction for the target",
                ))
            }
            (Some(tn), None) => {
                let tn = tn
                    .normalize()
                    .ok_or_else(|| invalid_reference("the target normal is zero"))?;
                if !tn.is_parallel(n) {
                    return Err(err(
                        "ferro.ops.not_parallel",
                        "the target face is not parallel to the reference",
                    ));
                }
            }
            (None, Some(td)) => {
                let td = td
                    .normalize()
                    .ok_or_else(|| invalid_reference("the target edge direction is zero"))?;
                if td.dot(n).abs() > tol::ANGLE_TOL {
                    return Err(err(
                        "ferro.ops.not_parallel",
                        "the target edge is not parallel to the reference",
                    ));
                }
            }
            (None, None) => {}
        }
        let dist = (self.reference.point - t.point).dot(n.as_vec()) + self.offset.mm();
        Ok(n.as_vec() * dist)
    }
}

impl Command for AlignElements {
    const NAME: &'static str = "align_elements";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        if self.lock {
            return Err(err(
                "ferro.ops.lock_not_supported",
                "align locks need constraints, which Ferro does not have yet",
            ));
        }
        if self.elements.is_empty() {
            return Err(err("ferro.ops.nothing_selected", "no elements to align"));
        }
        let v = self.vector()?;
        let ids = unique(&self.elements);
        for id in &ids {
            tx.element(*id)?;
        }
        let n = self.reference.plane_normal()?;
        let dist = v.dot(n.as_vec());
        if v.length() <= tol::VERTEX_TOL {
            return Ok(json!({ "elements": ids, "vector": Vec3::ZERO, "distance": 0.0 }));
        }
        transform_elements(tx, &ids, &Transform::translation(v))?;
        Ok(json!({ "elements": ids, "vector": v, "distance": dist }))
    }
}
