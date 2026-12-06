//! The `FamilyInstance` body (ADR 0013 §4): one placement of a family type
//! (Revit `FamilyInstance`), and how its placement follows its host.
//!
//! The family origin is `point`; local X is the *hand* direction, local Y
//! the *facing* direction and local Z up. `flip_hand` / `flip_facing`
//! mirror local X / Y. For hosted instances `point`, `rotation` and `up` are
//! derived from the host at regeneration; for level-based instances `point`
//! (x, y) and `rotation` are the source and z is the level elevation plus
//! `ferro.family.offset`.

use super::family::{self, Family, FamilyDefinition, FamilyError, FamilyHost};
use super::generate::{self, GenIssue};
use super::{Document, Element, ElementBody, ElementId};
use crate::geom::Surface;
use crate::math::{Angle, Point2, Point3, Transform, UnitVec3, Vec3};
use crate::topo::{Body, FaceId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Where a hosted instance sits in its host's frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostReference {
    pub element: ElementId,
    /// The host face (face and work-plane hosts), a persistent face id
    /// (D-25).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<FaceId>,
    /// mm in the host's frame: along the location curve for a wall
    /// (`x`), in the face plane's frame for a face.
    #[serde(default)]
    pub position: Point2,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// A placed family type. The type is `Element::type_id`; a host that
/// deletes the instance with it (wall, floor, ceiling, roof) is also
/// `Element::host_id`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyInstance {
    /// The family origin in model coordinates (mm).
    pub point: Point3,
    /// Angle of the hand direction about `up`, from the reference axis
    /// (model X for a vertical `up`).
    #[serde(default)]
    pub rotation: Angle,
    /// Local Z when it is not model Z (face-hosted instances).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<Vec3>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip_facing: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub flip_hand: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<HostReference>,
    /// Derived geometry (regenerated): the family body placed.
    #[serde(default)]
    pub geometry: Body,
}

impl FamilyInstance {
    /// Family frame → model, from the placement last regenerated
    /// (position, rotation, up, flips; the host offset is in `point`).
    pub fn family_to_model(&self) -> Transform {
        transform_for(self.point, self.up.unwrap_or(Vec3::Z), self.rotation, self)
    }

    /// A model point in the family frame (mm).
    pub fn to_family_point(&self, p: Point3) -> Point3 {
        let t = self.family_to_model();
        let d = p.to_vec() - t.origin;
        Point3::new(d.dot(t.basis_x), d.dot(t.basis_y), d.dot(t.basis_z))
    }

    /// A model vector in the family frame (mm).
    pub fn to_family_vector(&self, v: Vec3) -> Vec3 {
        let t = self.family_to_model();
        Vec3::new(v.dot(t.basis_x), v.dot(t.basis_y), v.dot(t.basis_z))
    }

    /// A family-frame point in the model (mm).
    pub fn to_model_point(&self, p: Point3) -> Point3 {
        self.family_to_model().apply(p)
    }

    /// A family-frame vector in the model (mm).
    pub fn to_model_vector(&self, v: Vec3) -> Vec3 {
        self.family_to_model().apply_vec(v)
    }
}

/// The Direct family of instance `e`, for the Form commands that edit a
/// family through its instance (ADR 0030 amendment 3 §11).
///
/// # Errors
/// `ferro.family.not_a_family` when `e` is not an instance of a loaded
/// family, `ferro.family.not_direct` when its family is not Direct.
pub fn direct_family_of<'a>(
    doc: &'a Document,
    e: &Element,
) -> Result<(ElementId, &'a Family), FamilyError> {
    let not_a_family = || {
        FamilyError::new(
            family::codes::NOT_A_FAMILY,
            format!("{} is not a family instance", e.label()),
        )
    };
    if e.as_family_instance().is_none() {
        return Err(not_a_family());
    }
    let fid = super::family_type::family_of(doc, e).ok_or_else(not_a_family)?;
    let fam = doc
        .get(fid)
        .and_then(|f| f.as_family())
        .ok_or_else(not_a_family)?;
    if !fam.family.is_direct() {
        return Err(FamilyError::new(
            family::codes::NOT_DIRECT,
            format!("{} is not Direct; edit it freely first", fam.family.name),
        ));
    }
    Ok((fid, fam))
}

impl Element {
    /// The family instance body, if this is a `FamilyInstance` element.
    pub fn as_family_instance(&self) -> Option<&FamilyInstance> {
        match &self.body {
            ElementBody::FamilyInstance(i) => Some(i),
            _ => None,
        }
    }
}

/// The reference axis rotations are measured from in the plane normal to
/// `up`: model X projected, or model Y when `up` is along X.
pub fn reference_axis(up: Vec3) -> Vec3 {
    let pick = if up.cross(Vec3::X).length() < 1e-6 {
        Vec3::Y
    } else {
        Vec3::X
    };
    let x = pick - up * pick.dot(up);
    x * (1.0 / x.length())
}

/// The hand direction for a rotation about `up`.
pub fn hand_of(up: Vec3, rotation: Angle) -> Vec3 {
    let x = reference_axis(up);
    let y = up.cross(x);
    let (s, c) = rotation.rad().sin_cos();
    x * c + y * s
}

/// The rotation about `up` that gives `hand`.
pub fn rotation_of(up: Vec3, hand: Vec3) -> Angle {
    let x = reference_axis(up);
    let y = up.cross(x);
    Angle::from_rad(hand.dot(y).atan2(hand.dot(x)))
}

/// A resolved placement: the derived fields and the world transform.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceLocation {
    pub point: Point3,
    pub rotation: Angle,
    pub up: Option<Vec3>,
    pub host: Option<HostReference>,
    pub transform: Transform,
}

/// The instances of every type of `family`, in id order (the count shown
/// by the family freeform editing warning, ADR 0030 §1).
pub fn instances_of(doc: &Document, family: ElementId) -> Vec<ElementId> {
    doc.elements()
        .filter(|e| {
            e.as_family_instance().is_some()
                && super::family_type::family_of(doc, e) == Some(family)
        })
        .map(|e| e.id)
        .collect()
}

/// `ferro.family.offset` of an instance (mm): its own value, else the
/// family default, else 0.
pub fn offset_of(def: Option<&FamilyDefinition>, e: &Element) -> f64 {
    let p = def.and_then(|d| d.parameter_by_key(family::keys::OFFSET));
    let own = e
        .params
        .get(family::keys::OFFSET)
        .and_then(|v| v.as_quantity())
        .map(|(_, v)| v);
    own.or_else(|| {
        p.and_then(|p| p.default.as_ref())
            .and_then(|d| family::value_of(p?, d).ok())
            .and_then(|v| v.mm())
    })
    .unwrap_or(0.0)
}

fn transform_for(point: Point3, up: Vec3, rotation: Angle, fi: &FamilyInstance) -> Transform {
    let up_u = up.normalize().unwrap_or(UnitVec3::Z);
    family::location_transform(
        point,
        hand_of(up_u.as_vec(), rotation),
        up_u,
        fi.flip_hand,
        fi.flip_facing,
    )
}

/// The plane of a planar face of `body`.
pub fn face_plane(body: &Body, face: FaceId) -> Option<crate::geom::Plane> {
    match body.face(face).ok()?.surface {
        Surface::Plane(p) => Some(p),
        _ => None,
    }
}

/// Resolve where an instance sits now (ADR 0013 §4). `host_body` gives the
/// current geometry of a host element. Warnings (`host_lost`,
/// `ferro.opening.curved_host`) come back with a placement that keeps the
/// instance in place; errors (`host_required`) fail.
pub fn resolve_placement(
    doc: &Document,
    e: &Element,
    fi: &FamilyInstance,
    def: &FamilyDefinition,
    host_body: &dyn Fn(ElementId) -> Option<Body>,
) -> (Option<InstanceLocation>, Vec<GenIssue>) {
    let mut issues = Vec::new();
    let offset = offset_of(Some(def), e);
    let keep = |fi: &FamilyInstance, host: Option<HostReference>| {
        let up = fi.up.unwrap_or(Vec3::Z);
        InstanceLocation {
            point: fi.point,
            rotation: fi.rotation,
            up: fi.up,
            host,
            transform: transform_for(fi.point, up, fi.rotation, fi),
        }
    };
    let on_level = |fi: &FamilyInstance| {
        let z = generate::level_elevation(doc, e.level_id) + offset;
        let p = Point3::new(fi.point.x, fi.point.y, z);
        InstanceLocation {
            point: p,
            rotation: fi.rotation,
            up: None,
            host: None,
            transform: transform_for(p, Vec3::Z, fi.rotation, fi),
        }
    };
    let lost = |issues: &mut Vec<GenIssue>, what: &str| {
        issues.push(GenIssue::warning(
            family::codes::HOST_LOST,
            format!("{}: {what}", e.label()),
            e.id,
        ));
    };
    match def.host {
        FamilyHost::Level => (Some(on_level(fi)), issues),
        FamilyHost::WorkPlane | FamilyHost::Face => {
            let Some(h) = &fi.host else {
                // An explicit `up` (set by MEP routing) keeps point and up (ADR 0019 am. 7).
                if def.host == FamilyHost::Face || fi.up.is_some() {
                    return (Some(keep(fi, None)), issues);
                }
                return (Some(on_level(fi)), issues);
            };
            let plane = h
                .face
                .and_then(|f| host_body(h.element).and_then(|b| face_plane(&b, f)));
            match plane {
                Some(pl) => {
                    let n = pl.normal().as_vec();
                    let p = pl.to_world(h.position) + n * offset;
                    let placement = InstanceLocation {
                        point: p,
                        rotation: fi.rotation,
                        up: (!n.is_almost_equal(Vec3::Z)).then_some(n),
                        host: Some(h.clone()),
                        transform: transform_for(p, n, fi.rotation, fi),
                    };
                    (Some(placement), issues)
                }
                None if def.host == FamilyHost::WorkPlane => {
                    lost(
                        &mut issues,
                        "its work plane is gone; it falls back to its level",
                    );
                    (Some(on_level(fi)), issues)
                }
                None => {
                    lost(
                        &mut issues,
                        "its host face is gone; it stays in place, unhosted",
                    );
                    (Some(keep(fi, None)), issues)
                }
            }
        }
        FamilyHost::Wall => {
            let Some(h) = &fi.host else {
                issues.push(GenIssue::error(
                    family::codes::HOST_REQUIRED,
                    format!("{} needs a wall", e.label()),
                    e.id,
                ));
                return (None, issues);
            };
            let Some(host) = doc.get(h.element) else {
                lost(&mut issues, "its wall is gone");
                return (Some(keep(fi, None)), issues);
            };
            let Some(w) = host.as_wall() else {
                lost(&mut issues, "its host is not a wall");
                return (Some(keep(fi, Some(h.clone()))), issues);
            };
            let Ok(lay) = generate::wall_layout(doc, host, w) else {
                return (Some(keep(fi, Some(h.clone()))), issues);
            };
            let Some((s, d, n)) = lay.frame() else {
                issues.push(GenIssue::warning(
                    "ferro.opening.curved_host",
                    "family instances in curved walls are not supported yet",
                    e.id,
                ));
                return (Some(keep(fi, Some(h.clone()))), issues);
            };
            let mid = (lay.ext + lay.int) * 0.5;
            let q = s + d * h.position.x + n * mid;
            let p = Point3::new(q.x, q.y, lay.z0 + offset);
            let hand = Vec3::new(d.x, d.y, 0.0);
            let rotation = rotation_of(Vec3::Z, hand);
            let placement = InstanceLocation {
                point: p,
                rotation,
                up: None,
                host: Some(h.clone()),
                transform: transform_for(p, Vec3::Z, rotation, fi),
            };
            (Some(placement), issues)
        }
        FamilyHost::Floor | FamilyHost::Ceiling | FamilyHost::Roof => {
            let Some(h) = &fi.host else {
                issues.push(GenIssue::error(
                    family::codes::HOST_REQUIRED,
                    format!("{} needs a {} host", e.label(), def.host.name()),
                    e.id,
                ));
                return (None, issues);
            };
            let top = host_body(h.element)
                .and_then(|b| b.bounding_box())
                .map(|b| b.max.z);
            match top {
                Some(z) => {
                    let p = Point3::new(fi.point.x, fi.point.y, z + offset);
                    let placement = InstanceLocation {
                        point: p,
                        rotation: fi.rotation,
                        up: None,
                        host: Some(h.clone()),
                        transform: transform_for(p, Vec3::Z, fi.rotation, fi),
                    };
                    (Some(placement), issues)
                }
                None => {
                    lost(&mut issues, "its host has no geometry");
                    (Some(keep(fi, Some(h.clone()))), issues)
                }
            }
        }
    }
}

/// Everything regeneration derives for one instance.
#[derive(Debug, Clone, PartialEq)]
pub struct InstanceRegen {
    pub placement: InstanceLocation,
    /// The family body placed in the model.
    pub body: Body,
    /// The symbolic lines placed in the model, flips included.
    pub symbolic_lines: Vec<family::EvaluatedSymbolicLine>,
    /// The rectangle host cut in the host wall's frame: along the curve
    /// (`a` to `b`) and above the wall base (`zb` to `zt`).
    pub wall_cut: Option<(f64, f64, f64, f64)>,
    /// The `forms` host cut placed in the model.
    pub cut_body: Option<Body>,
}

/// Regenerate one instance: its family body at the instance's values,
/// placed. Problems come back as issues (errors for regeneration failures).
pub fn regenerate_instance(
    doc: &Document,
    e: &Element,
    host_body: &dyn Fn(ElementId) -> Option<Body>,
    kernel: Option<&dyn crate::algo::Kernel>,
    cache: &family::FamilyCache,
) -> (Option<InstanceRegen>, Vec<GenIssue>) {
    regenerate_instance_at(doc, e, host_body, kernel, cache, family::DetailLevel::Fine)
}

/// [`regenerate_instance`] at a detail level; the model keeps Fine.
pub fn regenerate_instance_at(
    doc: &Document,
    e: &Element,
    host_body: &dyn Fn(ElementId) -> Option<Body>,
    kernel: Option<&dyn crate::algo::Kernel>,
    cache: &family::FamilyCache,
    detail: family::DetailLevel,
) -> (Option<InstanceRegen>, Vec<GenIssue>) {
    let Some(fi) = e.as_family_instance() else {
        return (None, Vec::new());
    };
    let Some(def) = super::family_type::definition_of(doc, e) else {
        return (
            None,
            vec![GenIssue::error(
                family::codes::NOT_A_FAMILY,
                format!("{} has no family type", e.label()),
                e.id,
            )],
        );
    };
    let inputs = super::family_type::inputs_of(doc, e);
    let local = match cache.regenerate(def, &inputs, detail, kernel) {
        Ok(b) => b,
        Err(err) => return (None, vec![GenIssue::error(err.code, err.message, e.id)]),
    };
    let mut issues: Vec<GenIssue> = local
        .warnings
        .iter()
        .map(|w| GenIssue::warning(w.code, w.message.clone(), e.id))
        .collect();
    let (placement, more) = resolve_placement(doc, e, fi, def, host_body);
    issues.extend(more);
    let Some(placement) = placement else {
        return (None, issues);
    };
    let mut body = local.body.clone();
    body.transform(&placement.transform);
    let symbolic_lines = local
        .symbolic_lines
        .iter()
        .map(|l| l.transformed(&placement.transform))
        .collect();
    let wall_cut = match (def.host, &local.cut, &placement.host) {
        (FamilyHost::Wall, Some(c), Some(h)) => {
            let offset = offset_of(Some(def), e);
            let (x0, x1) = if fi.flip_hand {
                (-c.x1, -c.x0)
            } else {
                (c.x0, c.x1)
            };
            Some((
                h.position.x + x0,
                h.position.x + x1,
                offset + c.z0,
                offset + c.z1,
            ))
        }
        _ => None,
    };
    let cut_body = local.cut_body.as_ref().map(|b| {
        let mut b = b.clone();
        b.transform(&placement.transform);
        b
    });
    (
        Some(InstanceRegen {
            placement,
            body,
            symbolic_lines,
            wall_cut,
            cut_body,
        }),
        issues,
    )
}

/// The body of instance `e` at `detail`, placed in the model, with hosts
/// read from the document's current geometry; `None` when it does not
/// regenerate (the issues say why).
pub fn instance_body_at(
    doc: &Document,
    e: &Element,
    detail: family::DetailLevel,
    kernel: Option<&dyn crate::algo::Kernel>,
    cache: &family::FamilyCache,
) -> (Option<Body>, Vec<GenIssue>) {
    let host_body = |id: ElementId| {
        let h = doc.get(id)?;
        match &h.body {
            ElementBody::Form(f) => Some(f.body.clone()),
            _ => h.geometry().cloned(),
        }
    };
    let (r, issues) = regenerate_instance_at(doc, e, &host_body, kernel, cache, detail);
    (r.map(|r| r.body), issues)
}

/// The symbolic lines of instance `e` at `detail`, placed in the model,
/// with hosts read from the document's current geometry; `None` when it
/// does not regenerate (the issues say why).
pub fn instance_symbolic_lines_at(
    doc: &Document,
    e: &Element,
    detail: family::DetailLevel,
    kernel: Option<&dyn crate::algo::Kernel>,
    cache: &family::FamilyCache,
) -> (Option<Vec<family::EvaluatedSymbolicLine>>, Vec<GenIssue>) {
    let host_body = |id: ElementId| {
        let h = doc.get(id)?;
        match &h.body {
            ElementBody::Form(f) => Some(f.body.clone()),
            _ => h.geometry().cloned(),
        }
    };
    let (r, issues) = regenerate_instance_at(doc, e, &host_body, kernel, cache, detail);
    (r.map(|r| r.symbolic_lines), issues)
}

/// Whether instance `e`'s family shows different forms at different
/// detail levels (so a view needs a body per level).
pub fn varies_by_detail(doc: &Document, e: &Element) -> bool {
    super::family_type::definition_of(doc, e).is_some_and(FamilyDefinition::varies_by_detail)
}

/// `true` when one of `ids` hosts a family instance by reference (face and
/// work-plane hosts), so changing it moves the instance.
pub fn hosts_any(doc: &Document, ids: &[ElementId]) -> bool {
    doc.elements().any(|e| {
        e.as_family_instance()
            .and_then(|fi| fi.host.as_ref())
            .is_some_and(|h| ids.contains(&h.element))
    })
}

/// The regeneration order of `instances`: indices into it, every host
/// instance before the instances it hosts, otherwise in the given order;
/// and, per index, whether it is in a hosting cycle. O(n).
pub fn host_order(instances: &[&Element]) -> (Vec<usize>, Vec<bool>) {
    let n = instances.len();
    let index: HashMap<ElementId, usize> = instances
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id, i))
        .collect();
    let parent: Vec<Option<usize>> = instances
        .iter()
        .map(|e| {
            let h = e.as_family_instance()?.host.as_ref()?;
            index.get(&h.element).copied()
        })
        .collect();
    const NEW: u8 = 0;
    const ON_PATH: u8 = 1;
    const DONE: u8 = 2;
    let mut state = vec![NEW; n];
    let mut in_cycle = vec![false; n];
    let mut order = Vec::with_capacity(n);
    let mut path: Vec<usize> = Vec::new();
    for start in 0..n {
        path.clear();
        let mut j = start;
        loop {
            if state[j] == DONE {
                break;
            }
            if state[j] == ON_PATH {
                let from = path.iter().position(|&k| k == j).unwrap_or(0);
                for &k in &path[from..] {
                    in_cycle[k] = true;
                }
                break;
            }
            state[j] = ON_PATH;
            path.push(j);
            match parent[j] {
                Some(k) => j = k,
                None => break,
            }
        }
        for &k in path.iter().rev() {
            state[k] = DONE;
            order.push(k);
        }
    }
    (order, in_cycle)
}

/// `true` when hosting `instance` on `host` would make a hosting cycle:
/// `host` is `instance` or is hosted, through any chain, by it.
pub fn would_host_cycle(doc: &Document, instance: ElementId, host: ElementId) -> bool {
    let mut seen = HashSet::new();
    let mut at = host;
    loop {
        if at == instance {
            return true;
        }
        if !seen.insert(at) {
            return false;
        }
        let next = doc
            .get(at)
            .and_then(|e| e.as_family_instance())
            .and_then(|fi| fi.host.as_ref())
            .map(|h| h.element);
        match next {
            Some(h) => at = h,
            None => return false,
        }
    }
}

/// `true` for an instance of a wall-hosted family.
pub fn is_wall_hosted(doc: &Document, e: &Element) -> bool {
    e.as_family_instance().is_some()
        && super::family_type::definition_of(doc, e).is_some_and(|d| d.host == FamilyHost::Wall)
}
