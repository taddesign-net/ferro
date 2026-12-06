//! Family commands (ADR 0013 §7): load a family, create and edit its types,
//! place and edit instances. Each `NAME` is also the MCP tool name. Values
//! are given by parameter name: numbers in storage units (mm, rad), text
//! with a unit (`"0.9m"`, `"30°"`), booleans.

use super::commands::{Command, CommandOutput};
use super::{CommandError, Failure, Transaction};
use crate::math::{tol, Angle, Length, Point2, Point3, Transform, Vec3};
use crate::model::family::{
    self, codes, CatalogType, FamilyDefinition, FamilyError, FamilyHost, FamilyPackage, FamilyValue,
};
use crate::model::family_instance::{self, FamilyInstance, HostReference};
use crate::model::family_type::{self, FamilyType};
use crate::model::{generate, ElementBody, ElementId, ParamValue};
use crate::topo::FaceId;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};

fn err(code: &str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn fam_err(e: FamilyError) -> CommandError {
    CommandError::new(e.code, e.message)
}

fn not_a_family(id: ElementId, what: &str) -> CommandError {
    err(codes::NOT_A_FAMILY, format!("{id} is not a {what}")).on(id)
}

/// The definition of a `Family` element.
fn family_def(tx: &Transaction, id: ElementId) -> Result<FamilyDefinition, CommandError> {
    tx.element(id)?
        .as_family()
        .map(|f| f.family.clone())
        .ok_or_else(|| not_a_family(id, "family"))
}

/// Typed parameters for `values` (by parameter name). `None` removes the
/// value (back to the type value or default). Parameters with a formula
/// are read-only.
fn params_of(
    def: &FamilyDefinition,
    values: &BTreeMap<String, Option<FamilyValue>>,
) -> Result<Vec<(String, Option<ParamValue>)>, CommandError> {
    let mut out = Vec::new();
    for (name, v) in values {
        let p = def.parameter(name).ok_or_else(|| {
            err(
                codes::UNKNOWN_REFERENCE,
                format!("{name:?} is not a parameter of {}", def.name),
            )
        })?;
        if p.formula.is_some() {
            return Err(err(
                "ferro.model.read_only_parameter",
                format!("{name} is computed by its formula and read-only"),
            ));
        }
        let pv = match v {
            None => None,
            Some(v) => Some(family::value_of(p, v).map_err(fam_err)?.to_param()),
        };
        out.push((p.key.clone(), pv));
    }
    Ok(out)
}

fn some_values(values: &BTreeMap<String, FamilyValue>) -> BTreeMap<String, Option<FamilyValue>> {
    values
        .iter()
        .map(|(k, v)| (k.clone(), Some(v.clone())))
        .collect()
}

fn apply_params(
    tx: &mut Transaction,
    id: ElementId,
    params: Vec<(String, Option<ParamValue>)>,
) -> Result<(), CommandError> {
    tx.modify(id, |e| {
        for (k, v) in params {
            match v {
                Some(v) => {
                    e.params.insert(k, v);
                }
                None => {
                    e.params.remove(&k);
                }
            }
        }
        Ok(())
    })
}

/// The in-plane axes `[u, v]` of a profile drawn on a plane of `normal`.
fn profile_axes(normal: family::Axis) -> [family::Axis; 2] {
    use family::Axis;
    match normal {
        Axis::X => [Axis::Y, Axis::Z],
        Axis::Y => [Axis::X, Axis::Z],
        Axis::Z => [Axis::X, Axis::Y],
    }
}

/// Refuse a form or symbolic line whose coordinates name something that is
/// neither a reference plane nor a parameter, or a plane of the wrong
/// normal, with `ferro.family.unknown_reference` (as regeneration would).
fn check_plane_references(def: &FamilyDefinition) -> Result<(), CommandError> {
    use crate::model::family::{Axis, Expr, ProfileVertex, SymbolicPlane, SymbolicPoint};
    use crate::model::formula::Formula;
    let planes: BTreeMap<&str, Axis> = family::ORIGIN_PLANES
        .iter()
        .map(|(n, a)| (*n, *a))
        .chain(
            def.reference_planes
                .iter()
                .map(|p| (p.name.as_str(), p.normal)),
        )
        .collect();
    let params: BTreeSet<&str> = def.parameters.iter().map(|p| p.name.as_str()).collect();
    let unknown = |item: &str, m: String| err(codes::UNKNOWN_REFERENCE, format!("{item} {m}"));
    // A value: every name its formula reads is a parameter.
    let value = |item: &str, e: &Expr| -> Result<(), CommandError> {
        let Expr::Text(t) = e else { return Ok(()) };
        // A formula that does not parse fails with its own code at regeneration.
        let Ok(f) = Formula::parse(t) else {
            return Ok(());
        };
        match f.names().into_iter().find(|n| !params.contains(n.as_str())) {
            Some(n) => Err(unknown(
                item,
                format!("names {n:?}, which is neither a reference plane nor a parameter"),
            )),
            None => Ok(()),
        }
    };
    // A coordinate along `axis`: a plane of that normal, or a value.
    let coord = |item: &str, e: &Expr, axis: Axis| -> Result<(), CommandError> {
        if let Expr::Text(t) = e {
            if let Some(a) = planes.get(t.as_str()) {
                if *a != axis {
                    return Err(unknown(
                        item,
                        format!("binds {t} along {axis:?}, but it is a plane of normal {a:?}"),
                    ));
                }
                return Ok(());
            }
        }
        value(item, e)
    };
    let plane = |item: &str, n: &str| -> Result<(), CommandError> {
        if planes.contains_key(n) {
            Ok(())
        } else {
            Err(unknown(
                item,
                format!("names {n:?}, which is not a reference plane"),
            ))
        }
    };
    let pair = |item: &str, e: &[Expr; 2], [u, v]: [Axis; 2]| -> Result<(), CommandError> {
        coord(item, &e[0], u)?;
        coord(item, &e[1], v)
    };
    for f in &def.forms {
        let item = format!("form {}", f.name);
        let normal = f.normal.unwrap_or(Axis::Z);
        let uv = profile_axes(normal);
        for vtx in f.profile.iter().chain(&f.top_profile) {
            match vtx {
                ProfileVertex::Point(at) => pair(&item, at, uv)?,
                ProfileVertex::Arc { at, through } => {
                    pair(&item, at, uv)?;
                    pair(&item, through, uv)?;
                }
            }
        }
        for e in [&f.start, &f.end].into_iter().flatten() {
            coord(&item, e, normal)?;
        }
        for e in [&f.start_angle, &f.end_angle].into_iter().flatten() {
            value(&item, e)?;
        }
        for p in &f.path {
            coord(&item, &p[0], Axis::X)?;
            coord(&item, &p[1], Axis::Y)?;
            coord(&item, &p[2], Axis::Z)?;
        }
        for n in f
            .axis
            .iter()
            .chain(f.rotate.as_ref().map(|r| &r.axis))
            .flatten()
        {
            plane(&item, n)?;
        }
        if let Some(r) = &f.rotate {
            value(&item, &r.angle)?;
        }
    }
    for l in &def.symbolic_lines {
        let item = format!("symbolic line {}", l.name);
        let uv = match l.plane {
            SymbolicPlane::Plan => [Axis::X, Axis::Y],
            SymbolicPlane::Front => [Axis::X, Axis::Z],
        };
        for p in &l.points {
            match p {
                SymbolicPoint::Point(at) => pair(&item, at, uv)?,
                SymbolicPoint::Arc { at, through } => {
                    pair(&item, at, uv)?;
                    pair(&item, through, uv)?;
                }
            }
        }
    }
    Ok(())
}

fn check_loadable(def: &FamilyDefinition) -> Result<(), CommandError> {
    if def.kind == family::FamilyKind::Annotation {
        return Err(err(
            codes::INVALID_DEFINITION,
            "annotation families are reserved for ADR 0016",
        ));
    }
    if !family::is_loadable(def.category) && !family::is_profile_category(def.category) {
        return Err(err(
            codes::CATEGORY_NOT_LOADABLE,
            format!("a {} family cannot be loaded", def.category),
        ));
    }
    Ok(())
}

fn create_type(
    tx: &mut Transaction,
    family: ElementId,
    def: &FamilyDefinition,
    name: &str,
    params: Vec<(String, Option<ParamValue>)>,
) -> Result<ElementId, CommandError> {
    if name.trim().is_empty() {
        return Err(err("ferro.model.invalid_name", "a type needs a name"));
    }
    if family_type::types_of(tx.doc(), family)
        .iter()
        .any(|t| t.name.as_deref() == Some(name))
    {
        return Err(err(
            codes::DUPLICATE_TYPE_NAME,
            format!("{} already has a type named {name:?}", def.name),
        )
        .on(family));
    }
    let id = tx.create(
        def.category,
        Some(name.to_string()),
        None,
        ElementBody::FamilyType(FamilyType { family }),
    )?;
    apply_params(tx, id, params)?;
    Ok(id)
}

/// How a reload treats the values of types that exist in the project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReloadValues {
    /// Keep the project's type values (Revit default).
    #[default]
    Keep,
    /// Take the file's catalog values.
    Overwrite,
}

/// Load a family (definition and type catalog), or reload one with the same
/// `uid` (ADR 0013 §7.1). `types` picks catalog types to load (default
/// all). A reload keeps instance uids; values of parameters that are gone
/// are dropped with `ferro.family.parameter_dropped`. Fails with
/// `ferro.family.category_not_loadable`, `invalid_definition`,
/// `name_conflict`, `duplicate_type_name`, `unknown_reference`, or any
/// regeneration code (the load is rolled back).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LoadFamily {
    /// Boxed: a definition is much larger than other command arguments.
    pub family: Box<FamilyPackage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub types: Option<Vec<String>>,
    #[serde(default)]
    pub values: ReloadValues,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub as_name: Option<String>,
}

impl Command for LoadFamily {
    const NAME: &'static str = "load_family";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let mut def = self.family.family.clone();
        if let Some(n) = &self.as_name {
            def.name = n.clone();
        }
        def.validate().map_err(fam_err)?;
        check_plane_references(&def)?;
        check_loadable(&def)?;
        let mut seen = BTreeSet::new();
        for t in &self.family.types {
            if !seen.insert(t.name.as_str()) {
                return Err(err(
                    codes::DUPLICATE_TYPE_NAME,
                    format!("the catalog of {} lists {:?} twice", def.name, t.name),
                ));
            }
        }
        let wanted: Vec<&CatalogType> = match &self.types {
            None => self.family.types.iter().collect(),
            Some(names) => names
                .iter()
                .map(|n| {
                    self.family
                        .types
                        .iter()
                        .find(|t| t.name == *n)
                        .ok_or_else(|| {
                            err(
                                codes::UNKNOWN_REFERENCE,
                                format!("the catalog of {} has no type {n:?}", def.name),
                            )
                        })
                })
                .collect::<Result<_, _>>()?,
        };
        let existing = tx
            .doc()
            .elements()
            .find(|e| e.as_family().is_some_and(|f| f.family.uid == def.uid))
            .map(|e| e.id);
        if let Some(other) = tx.doc().elements().find(|e| {
            e.as_family()
                .is_some_and(|f| f.family.uid != def.uid && f.family.name == def.name)
        }) {
            return Err(err(
                codes::NAME_CONFLICT,
                format!(
                    "another family is named {:?}; load it with as_name",
                    def.name
                ),
            )
            .on(other.id));
        }
        let catalog = self.family.types.clone();
        let Some(fid) = existing else {
            let fid = tx.create(
                def.category,
                Some(def.name.clone()),
                None,
                ElementBody::Family(Box::new(family::Family {
                    family: def.clone(),
                    catalog,
                })),
            )?;
            let mut types = Vec::new();
            for t in wanted {
                let params = params_of(&def, &some_values(&t.values))?;
                types.push(create_type(tx, fid, &def, &t.name, params)?);
            }
            return Ok(json!({ "family": fid, "types": types, "reloaded": false }));
        };
        let old = family_def(tx, fid)?;
        let old_catalog = tx
            .element(fid)?
            .as_family()
            .map(|f| f.catalog.clone())
            .unwrap_or_default();
        if old == def && old_catalog == catalog {
            return Ok(json!({ "family": fid, "types": [], "reloaded": false }));
        }
        if old.category != def.category {
            return Err(err(
                codes::INVALID_DEFINITION,
                format!(
                    "{} is a {} family; a reload cannot change it to {}",
                    old.name, old.category, def.category
                ),
            )
            .on(fid));
        }
        // Keys that moved (same definition uid) and keys that are gone.
        let mut moved: BTreeMap<String, String> = BTreeMap::new();
        for p in &old.parameters {
            let new = p
                .uid
                .and_then(|u| def.parameters.iter().find(|q| q.uid == Some(u)))
                .or_else(|| def.parameter_by_key(&p.key));
            if let Some(q) = new {
                if q.key != p.key {
                    moved.insert(p.key.clone(), q.key.clone());
                }
            }
        }
        let gone: BTreeSet<String> = old
            .parameters
            .iter()
            .filter(|p| !moved.contains_key(&p.key) && def.parameter_by_key(&p.key).is_none())
            .map(|p| p.key.clone())
            .collect();
        let name = def.name.clone();
        tx.modify(fid, |e| {
            e.name = Some(name);
            e.body = ElementBody::Family(Box::new(family::Family {
                family: def.clone(),
                catalog: catalog.clone(),
            }));
            Ok(())
        })?;
        let users: Vec<ElementId> = tx
            .doc()
            .elements()
            .filter(|e| family_type::family_of(tx.doc(), e) == Some(fid) && e.id != fid)
            .map(|e| e.id)
            .collect();
        let mut dropped: BTreeSet<String> = BTreeSet::new();
        for u in &users {
            let (moved, gone) = (moved.clone(), gone.clone());
            let lost = tx.modify(*u, |e| {
                let mut lost = Vec::new();
                for (from, to) in &moved {
                    if let Some(v) = e.params.remove(from) {
                        e.params.insert(to.clone(), v);
                    }
                }
                for k in &gone {
                    if e.params.remove(k).is_some() {
                        lost.push(k.clone());
                    }
                }
                Ok(lost)
            })?;
            dropped.extend(lost);
        }
        if !dropped.is_empty() {
            tx.warn(Failure::warning(
                codes::PARAMETER_DROPPED,
                format!(
                    "{}: values of removed parameters were dropped: {}",
                    def.name,
                    dropped.into_iter().collect::<Vec<_>>().join(", ")
                ),
                vec![fid],
            ));
        }
        let mut types = Vec::new();
        for t in wanted {
            let found = family_type::types_of(tx.doc(), fid)
                .iter()
                .find(|e| e.name.as_deref() == Some(t.name.as_str()))
                .map(|e| e.id);
            match found {
                Some(id) if self.values == ReloadValues::Overwrite => {
                    let params = params_of(&def, &some_values(&t.values))?;
                    apply_params(tx, id, params)?;
                    types.push(id);
                }
                Some(id) => types.push(id),
                None => {
                    let params = params_of(&def, &some_values(&t.values))?;
                    types.push(create_type(tx, fid, &def, &t.name, params)?);
                }
            }
        }
        Ok(json!({ "family": fid, "types": types, "reloaded": true }))
    }
}

/// Create a type of a loaded family (Revit Duplicate): from `from_type`
/// when given, else from the catalog type of that name, else from the
/// defaults; then `values`. Fails with `ferro.family.not_a_family`,
/// `duplicate_type_name`, `unknown_reference`,
/// `ferro.model.read_only_parameter`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateFamilyType {
    pub family: ElementId,
    pub name: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Option<FamilyValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_type: Option<ElementId>,
}

impl Command for CreateFamilyType {
    const NAME: &'static str = "create_family_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let def = family_def(tx, self.family)?;
        let mut params: Vec<(String, Option<ParamValue>)> = match self.from_type {
            Some(t) => {
                let te = tx.element(t)?;
                if te.as_family_type().map(|x| x.family) != Some(self.family) {
                    return Err(not_a_family(t, "type of this family"));
                }
                te.params
                    .iter()
                    .map(|(k, v)| (k.clone(), Some(v.clone())))
                    .collect()
            }
            None => {
                let cat = tx
                    .element(self.family)?
                    .as_family()
                    .and_then(|f| f.catalog.iter().find(|c| c.name == self.name).cloned());
                match cat {
                    Some(c) => params_of(&def, &some_values(&c.values))?,
                    None => Vec::new(),
                }
            }
        };
        params.extend(params_of(&def, &self.values)?);
        let id = create_type(tx, self.family, &def, &self.name, params)?;
        Ok(json!({ "element": id }))
    }
}

/// Set type parameter values of a family type (a type edit, ADR 0018) and
/// optionally rename it; every instance regenerates in the same
/// transaction, which rolls back if one fails. `null` resets a value to
/// the default.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetFamilyType {
    #[serde(rename = "type")]
    pub family_type: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub values: BTreeMap<String, Option<FamilyValue>>,
}

impl Command for SetFamilyType {
    const NAME: &'static str = "set_family_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let te = tx.element(self.family_type)?;
        let fid = te
            .as_family_type()
            .map(|t| t.family)
            .ok_or_else(|| not_a_family(self.family_type, "family type"))?;
        let def = family_def(tx, fid)?;
        if let Some(n) = &self.name {
            if n.trim().is_empty() {
                return Err(err("ferro.model.invalid_name", "a type needs a name"));
            }
            if family_type::types_of(tx.doc(), fid)
                .iter()
                .any(|t| t.id != self.family_type && t.name.as_deref() == Some(n.as_str()))
            {
                return Err(err(
                    codes::DUPLICATE_TYPE_NAME,
                    format!("{} already has a type named {n:?}", def.name),
                )
                .on(self.family_type));
            }
            let n = n.clone();
            tx.modify(self.family_type, |e| {
                e.name = Some(n);
                Ok(())
            })?;
        }
        let params = params_of(&def, &self.values)?;
        apply_params(tx, self.family_type, params)?;
        let instances = tx
            .doc()
            .elements()
            .filter(|e| e.type_id == Some(self.family_type) && e.as_family_instance().is_some())
            .count();
        Ok(json!({ "element": self.family_type, "instances": instances }))
    }
}

/// A host given to a placement: an element and, for faces, a face id.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HostArgument {
    pub element: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub face: Option<FaceId>,
}

/// Resolve a host for `def` at `point`: the host reference, the host id to
/// store in `Element::host_id` (hosts that delete the instance), and the
/// point projected onto the host where that matters.
fn resolve_host(
    tx: &Transaction,
    def: &FamilyDefinition,
    host: Option<&HostArgument>,
    point: Point3,
) -> Result<(Option<HostReference>, Option<ElementId>), CommandError> {
    let required = |what: &str| {
        err(
            codes::HOST_REQUIRED,
            format!("{} is placed on a {what}: give host", def.name),
        )
    };
    match def.host {
        FamilyHost::Level => Ok((None, None)),
        FamilyHost::WorkPlane | FamilyHost::Face => {
            let Some(h) = host else {
                if def.host == FamilyHost::Face {
                    return Err(required("face"));
                }
                return Ok((None, None));
            };
            let Some(face) = h.face else {
                return Err(required("face"));
            };
            let he = tx.element(h.element)?;
            let body = match &he.body {
                ElementBody::Form(f) => Some(f.body.clone()),
                _ => he.geometry().cloned(),
            };
            let plane = body
                .as_ref()
                .and_then(|b| family_instance::face_plane(b, face))
                .ok_or_else(|| {
                    err(
                        codes::WRONG_HOST,
                        format!("{} has no planar face {face}", he.label()),
                    )
                    .on(h.element)
                })?;
            Ok((
                Some(HostReference {
                    element: h.element,
                    face: Some(face),
                    position: plane.to_local(point),
                }),
                None,
            ))
        }
        FamilyHost::Wall => {
            let h = host.ok_or_else(|| required("wall"))?;
            let he = tx.element(h.element)?;
            let Some(w) = he.as_wall() else {
                return Err(err(
                    codes::WRONG_HOST,
                    format!("{} is placed on walls, not on {}", def.name, he.label()),
                )
                .on(h.element));
            };
            let lay = generate::wall_layout(tx.doc(), he, w)
                .map_err(|i| CommandError::new(i.code, i.message).on(h.element))?;
            let (s, d, _) = lay.frame().ok_or_else(|| {
                err(
                    "ferro.opening.curved_host",
                    "family instances in curved walls are not supported yet",
                )
                .on(h.element)
            })?;
            let u = (Point2::new(point.x, point.y) - s).dot(d);
            Ok((
                Some(HostReference {
                    element: h.element,
                    face: None,
                    position: Point2::new(u, 0.0),
                }),
                Some(h.element),
            ))
        }
        FamilyHost::Floor | FamilyHost::Ceiling | FamilyHost::Roof => {
            let h = host.ok_or_else(|| required(def.host.name()))?;
            let he = tx.element(h.element)?;
            let want = def.host.host_category();
            if Some(he.category) != want || he.geometry().is_none() {
                return Err(err(
                    codes::WRONG_HOST,
                    format!(
                        "{} is placed on {}, not on {}",
                        def.name,
                        def.host.name(),
                        he.label()
                    ),
                )
                .on(h.element));
            }
            Ok((
                Some(HostReference {
                    element: h.element,
                    face: h.face,
                    position: Point2::new(point.x, point.y),
                }),
                Some(h.element),
            ))
        }
    }
}

/// Place one instance of a family type at `point` (ADR 0013 §4, §7). The
/// type is `type`, or `family` + `type_name` (a catalog type not loaded yet
/// is created in the same transaction). Hosts follow the family: `level`
/// (z = level + `offset`, default from `point.z`), `work_plane` / `face`
/// (`host` with `face`), `wall` (`host`: position along the wall from
/// `point`, `offset` above the base), `floor` / `ceiling` / `roof`
/// (`host`). Fails with `ferro.family.not_a_family`,
/// `category_not_loadable`, `host_required`, `wrong_host`, the
/// regeneration codes and, for host cuts, `ferro.opening.*`. `connect`
/// joins its connectors to others by the `connect_mep` rules in the same
/// transaction (ADR 0019 §12.3), failing with its `ferro.mep.*` codes; two
/// connectors on the body of a line curve (no target connector) split it
/// and drop the piece between (amendment 6). `up` tilts a hostless
/// work-plane instance (local Z, normalised; regeneration keeps it,
/// amendment 7; +Z is stored as no `up`, so it follows its level); zero, not finite, with a `host`, or on another host kind:
/// `ferro.model.invalid_parameter_value`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaceFamilyInstance {
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub family_type: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    pub point: Point3,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotation: Option<Angle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<HostArgument>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Length>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub values: BTreeMap<String, Option<FamilyValue>>,
    #[serde(default)]
    pub flip_facing: bool,
    #[serde(default)]
    pub flip_hand: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub connect: Vec<PlaceConnect>,
    /// Local Z of a hostless work-plane instance (model coordinates, any
    /// length but zero); kept on regeneration (ADR 0019 amendment 7).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub up: Option<Vec3>,
}

/// One connection made by `place_family_instance` (ADR 0019 §12.3): the new
/// instance's connector `connector` joined to `target` by the
/// `connect_mep` rules.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PlaceConnect {
    pub connector: u32,
    pub target: super::mep_commands::ConnectorRef,
}

fn type_for(
    tx: &mut Transaction,
    family_type: Option<ElementId>,
    family: Option<ElementId>,
    type_name: Option<&str>,
) -> Result<ElementId, CommandError> {
    if let Some(t) = family_type {
        if tx.element(t)?.as_family_type().is_none() {
            return Err(not_a_family(t, "family type"));
        }
        return Ok(t);
    }
    let (Some(f), Some(n)) = (family, type_name) else {
        return Err(err(
            "ferro.model.invalid_arguments",
            "give type, or family and type_name",
        ));
    };
    let def = family_def(tx, f)?;
    if let Some(t) = family_type::types_of(tx.doc(), f)
        .iter()
        .find(|t| t.name.as_deref() == Some(n))
    {
        return Ok(t.id);
    }
    let cat = tx
        .element(f)?
        .as_family()
        .and_then(|x| x.catalog.iter().find(|c| c.name == n).cloned())
        .ok_or_else(|| {
            err(
                codes::UNKNOWN_REFERENCE,
                format!("{} has no type {n:?}", def.name),
            )
        })?;
    let params = params_of(&def, &some_values(&cat.values))?;
    create_type(tx, f, &def, n, params)
}

impl Command for PlaceFamilyInstance {
    const NAME: &'static str = "place_family_instance";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let t = type_for(tx, self.family_type, self.family, self.type_name.as_deref())?;
        let te = tx.element(t)?.clone();
        let def = family_type::definition_of(tx.doc(), &te)
            .cloned()
            .ok_or_else(|| not_a_family(t, "family type"))?;
        if !family::is_loadable(def.category) {
            return Err(err(
                codes::CATEGORY_NOT_LOADABLE,
                format!(
                    "{} families are the look of a profile type; place them with their element command",
                    def.category
                ),
            )
            .on(t));
        }
        let (host, host_id) = resolve_host(tx, &def, self.host.as_ref(), self.point)?;
        let up = match self.up {
            None => None,
            Some(u) => {
                let bad = |m: &str| err("ferro.model.invalid_parameter_value", m.to_string());
                if def.host != FamilyHost::WorkPlane || host.is_some() {
                    return Err(bad("`up` is for a work-plane family placed without a host"));
                }
                let n = u
                    .normalize()
                    .filter(|_| u.x.is_finite() && u.y.is_finite() && u.z.is_finite())
                    .ok_or_else(|| bad("`up` must be a finite, non-zero direction"))?;
                // Upright is the default: stored as none, it keeps following its level.
                (!n.as_vec().is_almost_equal(Vec3::Z)).then(|| n.as_vec())
            }
        };
        let mut level = self.level;
        if let Some(h) = host_id {
            level = level.or(tx.element(h)?.level_id);
        }
        if let Some(l) = level {
            if tx.element(l)?.as_level().is_none() {
                return Err(err("ferro.model.not_a_level", format!("{l} is not a level")).on(l));
            }
        }
        let mut params = params_of(&def, &self.values)?;
        let offset = match (self.offset, def.host) {
            (Some(o), _) => Some(o.mm()),
            (None, FamilyHost::Level) | (None, FamilyHost::WorkPlane) if host.is_none() => {
                Some(self.point.z - generate::level_elevation(tx.doc(), level))
            }
            _ => None,
        };
        if let Some(o) = offset {
            if !o.is_finite() {
                return Err(err(
                    "ferro.model.invalid_parameter_value",
                    "offset must be finite",
                ));
            }
            params.push((
                family::keys::OFFSET.to_string(),
                Some(ParamValue::Quantity {
                    spec: crate::math::QuantitySpec::Length,
                    value: o,
                }),
            ));
        }
        let id = tx.create(
            def.category,
            self.name.clone(),
            level,
            ElementBody::FamilyInstance(FamilyInstance {
                point: self.point,
                rotation: self.rotation.unwrap_or_default(),
                up,
                flip_facing: self.flip_facing,
                flip_hand: self.flip_hand,
                host,
                geometry: Default::default(),
            }),
        )?;
        tx.modify(id, |e| {
            e.type_id = Some(t);
            e.host_id = host_id;
            Ok(())
        })?;
        apply_params(tx, id, params)?;
        let points: BTreeMap<u32, Point3> = {
            let e = tx.element(id)?;
            crate::model::mep::fitting::instance_connectors(tx.doc(), e)
                .into_iter()
                .map(|c| (c.index, c.origin))
                .collect()
        };
        let mut inline: BTreeMap<ElementId, Vec<(f64, u32)>> = BTreeMap::new();
        let mut direct = Vec::new();
        for c in &self.connect {
            let hit = points
                .get(&c.connector)
                .and_then(|p| super::mep_commands::inline_param(tx.doc(), &c.target, *p));
            match hit {
                Some(t) => inline
                    .entry(c.target.element)
                    .or_default()
                    .push((t?, c.connector)),
                None => direct.push(*c),
            }
        }
        for (curve, mut at) in inline {
            at.sort_by(|a, b| a.0.total_cmp(&b.0));
            let [a, b] = at[..] else {
                return Err(err(
                    "ferro.mep.cannot_connect",
                    "an inline split takes two connectors on the curve",
                )
                .on(curve));
            };
            super::mep_commands::split_inline(tx, curve, id, [a, b])?;
        }
        for c in &direct {
            super::mep_commands::ConnectMep {
                a: super::mep_commands::ConnectorRef {
                    element: id,
                    connector: Some(c.connector),
                },
                b: c.target,
            }
            .execute(tx)?;
        }
        Ok(json!({ "element": id, "type": t }))
    }
}

/// Change a family instance: re-host it at its current place (`host`),
/// flip it, or set instance values (`null` resets one). Moving stays
/// `move_elements`; the type stays `set_element_type`. A host that is the
/// instance or an instance it hosts fails with `ferro.family.wrong_host`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetFamilyInstance {
    pub element: ElementId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<HostArgument>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip_facing: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flip_hand: Option<bool>,
    #[serde(default)]
    pub values: BTreeMap<String, Option<FamilyValue>>,
}

impl Command for SetFamilyInstance {
    const NAME: &'static str = "set_family_instance";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let e = tx.element(self.element)?.clone();
        let fi = e
            .as_family_instance()
            .cloned()
            .ok_or_else(|| not_a_family(self.element, "family instance"))?;
        let def = family_type::definition_of(tx.doc(), &e)
            .cloned()
            .ok_or_else(|| not_a_family(self.element, "family instance"))?;
        let params = params_of(&def, &self.values)?;
        if let Some(h) = &self.host {
            if family_instance::would_host_cycle(tx.doc(), self.element, h.element) {
                return Err(err(
                    codes::WRONG_HOST,
                    format!(
                        "{} cannot be hosted by itself or by an instance it hosts",
                        e.label()
                    ),
                )
                .on(h.element));
            }
        }
        let rehost = match &self.host {
            Some(h) => Some(resolve_host(tx, &def, Some(h), fi.point)?),
            None => None,
        };
        let (ff, fh) = (self.flip_facing, self.flip_hand);
        tx.modify(self.element, |e| {
            if let Some((host, host_id)) = rehost {
                e.host_id = host_id;
                if let ElementBody::FamilyInstance(i) = &mut e.body {
                    i.host = host;
                }
            }
            if let ElementBody::FamilyInstance(i) = &mut e.body {
                i.flip_facing = ff.unwrap_or(i.flip_facing);
                i.flip_hand = fh.unwrap_or(i.flip_hand);
            }
            Ok(())
        })?;
        apply_params(tx, self.element, params)?;
        Ok(json!({ "element": self.element }))
    }
}

/// Give family instance `id` family type `ty` (`set_element_type`, ADR 0013
/// §7). A type of another family must have the instance's category
/// (`ferro.model.wrong_type`) and accept its current host as placement
/// would: the same host kind, or a kind `place_family_instance` accepts
/// with that host and that keeps it hosted (`ferro.family.wrong_host`).
/// Instance values move to the new family's instance parameter of the same
/// uid, then key; the rest are dropped with `ferro.family.parameter_dropped`.
/// Uid, point, rotation, flips and host are kept.
pub(super) fn set_instance_type(
    tx: &mut Transaction,
    id: ElementId,
    ty: ElementId,
) -> Result<(), CommandError> {
    let e = tx.element(id)?.clone();
    let fi = e
        .as_family_instance()
        .cloned()
        .ok_or_else(|| not_a_family(id, "family instance"))?;
    let te = tx.element(ty)?.clone();
    let wrong_type = |why: &str| {
        err(
            "ferro.model.wrong_type",
            format!("{} cannot take type {}: {why}", e.label(), te.label()),
        )
        .on(id)
    };
    let new_family = te
        .as_family_type()
        .map(|t| t.family)
        .ok_or_else(|| wrong_type("not a family type"))?;
    let new_def = family_def(tx, new_family)?;
    if new_def.category != e.category {
        return Err(wrong_type(&format!(
            "{} is a {} family, not {}",
            new_def.name, new_def.category, e.category
        )));
    }
    let old_def = family_type::definition_of(tx.doc(), &e).cloned();
    let same_family = family_type::family_of(tx.doc(), &e) == Some(new_family);
    let (mut host, mut host_id) = (fi.host.clone(), e.host_id);
    let mut moved: Vec<(String, String)> = Vec::new();
    let mut dropped: Vec<(String, String)> = Vec::new();
    if let (false, Some(old)) = (same_family, old_def.as_ref()) {
        if old.host != new_def.host {
            let wrong_host = |why: String| {
                err(
                    codes::WRONG_HOST,
                    format!(
                        "{} is placed on {}, {} on {}: {why}",
                        old.name,
                        old.host.name(),
                        new_def.name,
                        new_def.host.name()
                    ),
                )
                .on(id)
            };
            let arg = fi.host.as_ref().map(|h| HostArgument {
                element: h.element,
                face: h.face,
            });
            let (h, hid) = resolve_host(tx, &new_def, arg.as_ref(), fi.point)
                .map_err(|c| wrong_host(c.message))?;
            if fi.host.is_some() && h.is_none() {
                return Err(wrong_host("it would lose its host".into()));
            }
            if fi.host.is_none() && fi.up.is_some() && new_def.host != FamilyHost::WorkPlane {
                return Err(wrong_host("only a work-plane family keeps its tilt".into()));
            }
            (host, host_id) = (h, hid);
        }
        for p in &old.parameters {
            if p.key == family::keys::OFFSET {
                continue;
            }
            let Some(v) = e.params.get(&p.key) else {
                continue;
            };
            let q = p
                .uid
                .and_then(|u| new_def.parameters.iter().find(|q| q.uid == Some(u)))
                .or_else(|| new_def.parameter_by_key(&p.key))
                .filter(|q| {
                    q.scope == family::ParameterScope::Instance
                        && q.formula.is_none()
                        && q.data_type.accepts(v)
                });
            match q {
                Some(q) if q.key != p.key => moved.push((p.key.clone(), q.key.clone())),
                Some(_) => {}
                None => dropped.push((p.key.clone(), p.name.clone())),
            }
        }
    }
    let (m, d) = (moved, dropped.clone());
    tx.modify(id, |e| {
        e.type_id = Some(ty);
        e.host_id = host_id;
        if let ElementBody::FamilyInstance(i) = &mut e.body {
            i.host = host;
        }
        for (k, _) in &d {
            e.params.remove(k);
        }
        let values: Vec<(String, Option<ParamValue>)> = m
            .iter()
            .map(|(from, to)| (to.clone(), e.params.remove(from)))
            .collect();
        for (to, v) in values {
            if let Some(v) = v {
                e.params.insert(to, v);
            }
        }
        Ok(())
    })?;
    if !dropped.is_empty() {
        tx.warn(Failure::warning(
            codes::PARAMETER_DROPPED,
            format!(
                "{}: {} has no instance parameter for these values, dropped: {}",
                e.label(),
                new_def.name,
                dropped
                    .iter()
                    .map(|(_, n)| n.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            vec![id],
        ));
    }
    Ok(())
}

/// Move an instance with a rigid transform (`move_elements`,
/// `rotate_elements`): wall-hosted instances slide along their wall,
/// face-hosted ones move in their face, the rest move freely (their offset
/// takes the vertical part).
pub(super) fn transform_instance(
    tx: &mut Transaction,
    id: ElementId,
    t: &Transform,
) -> Result<(), CommandError> {
    let e = tx.element(id)?.clone();
    let Some(fi) = e.as_family_instance().cloned() else {
        return Ok(());
    };
    let def = family_type::definition_of(tx.doc(), &e).cloned();
    let up = fi.up.unwrap_or(Vec3::Z);
    let hand = family_instance::hand_of(up, fi.rotation);
    let p = t.apply(fi.point);
    let new_hand = t.apply_vec(hand);
    let mut new = fi.clone();
    let mut offset_delta = 0.0;
    match (&fi.host, def.as_ref().map(|d| d.host)) {
        (Some(h), Some(FamilyHost::Wall)) => {
            let host = tx.element(h.element)?;
            let frame = host
                .as_wall()
                .and_then(|w| generate::wall_layout(tx.doc(), host, w).ok())
                .and_then(|l| l.frame());
            let Some((s, d, _)) = frame else {
                return Err(err(
                    "ferro.opening.no_host",
                    "a wall-hosted instance moves along its straight host wall",
                )
                .on(id));
            };
            let u = (Point2::new(p.x, p.y) - s).dot(d);
            if let Some(hr) = &mut new.host {
                hr.position = Point2::new(u, 0.0);
            }
        }
        (Some(h), Some(FamilyHost::Face | FamilyHost::WorkPlane)) => {
            let he = tx.element(h.element)?;
            let body = match &he.body {
                ElementBody::Form(f) => Some(f.body.clone()),
                _ => he.geometry().cloned(),
            };
            let plane = h.face.and_then(|f| {
                body.as_ref()
                    .and_then(|b| family_instance::face_plane(b, f))
            });
            if let (Some(pl), Some(hr)) = (plane, &mut new.host) {
                hr.position = pl.to_local(p);
            }
            new.rotation = family_instance::rotation_of(up, new_hand);
        }
        _ => {
            new.point = p;
            new.rotation = family_instance::rotation_of(Vec3::Z, new_hand);
            offset_delta = p.z - fi.point.z;
        }
    }
    let offset = family_instance::offset_of(def.as_ref(), &e) + offset_delta;
    let changed_offset = offset_delta.abs() > tol::PARAM_TOL;
    tx.modify(id, |e| {
        e.body = ElementBody::FamilyInstance(new);
        if changed_offset {
            e.params.insert(
                family::keys::OFFSET.to_string(),
                ParamValue::Quantity {
                    spec: crate::math::QuantitySpec::Length,
                    value: offset,
                },
            );
        }
        Ok(())
    })
}

/// Mirror an instance (ADR 0017, ADR 0013 §4): it toggles `flip_hand` and
/// moves its point; the local body is never mirrored.
pub(super) fn mirror_instance(
    tx: &mut Transaction,
    id: ElementId,
    m: &Transform,
) -> Result<(), CommandError> {
    let e = tx.element(id)?.clone();
    let Some(fi) = e.as_family_instance().cloned() else {
        return Ok(());
    };
    let up = fi.up.unwrap_or(Vec3::Z);
    let hand = family_instance::hand_of(up, fi.rotation);
    // Reflected hand reversed, plus the flip, gives the mirrored frame.
    let mirrored = -m.apply_vec(hand);
    let rigid = Transform::translation(m.apply(fi.point) - fi.point);
    transform_instance(tx, id, &rigid)?;
    tx.modify(id, |e| {
        if let ElementBody::FamilyInstance(i) = &mut e.body {
            i.flip_hand = !i.flip_hand;
            if i.host.is_none() {
                i.rotation = family_instance::rotation_of(up, mirrored);
            }
        }
        Ok(())
    })
}

/// Hosted instances of a mirrored wall: their position runs from the other
/// end and their hand flips.
pub(super) fn mirror_wall_hosted(
    tx: &mut Transaction,
    wall: ElementId,
    len: f64,
) -> Result<(), CommandError> {
    let hosted: Vec<ElementId> = tx
        .doc()
        .elements()
        .filter(|e| e.host_id == Some(wall) && e.as_family_instance().is_some())
        .map(|e| e.id)
        .collect();
    for h in hosted {
        tx.modify(h, |e| {
            if let ElementBody::FamilyInstance(i) = &mut e.body {
                if let Some(hr) = &mut i.host {
                    hr.position = Point2::new(len - hr.position.x, hr.position.y);
                }
                i.flip_hand = !i.flip_hand;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// The command that puts a built-in Basic Door (`door`) or Basic Window in
/// the middle of the first straight wall on `level`: `load_family` while the
/// family is not loaded, then `place_family_instance` of its default type.
/// `None` without a level or a wall long enough.
pub fn builtin_placement(
    doc: &crate::model::Document,
    level: Option<ElementId>,
    door: bool,
) -> Option<super::AnyCommand> {
    let pkg = if door {
        family::basic_door()?
    } else {
        family::basic_window()?
    };
    let level = level?;
    let loaded = doc.elements().find(|e| {
        e.as_family()
            .is_some_and(|f| f.family.uid == pkg.family.uid)
    });
    let Some(fam) = loaded else {
        return Some(
            LoadFamily {
                family: Box::new(pkg),
                types: None,
                values: ReloadValues::Keep,
                as_name: None,
            }
            .into(),
        );
    };
    let t = family_type::types_of(doc, fam.id).first().map(|t| t.id)?;
    let (wall, mid) = doc.elements().find_map(|w| {
        let wl = w.as_wall().filter(|_| w.level_id == Some(level))?;
        let lay = generate::wall_layout(doc, w, wl).ok()?;
        let (s, d, _) = lay.frame()?;
        let m = s + d * (lay.length() * 0.5);
        Some((w.id, m))
    })?;
    Some(
        PlaceFamilyInstance {
            family_type: Some(t),
            family: None,
            type_name: None,
            point: Point3::new(mid.x, mid.y, 0.0),
            rotation: None,
            host: Some(HostArgument {
                element: wall,
                face: None,
            }),
            level: None,
            offset: None,
            values: BTreeMap::new(),
            flip_facing: false,
            flip_hand: false,
            name: None,
            connect: Vec::new(),
            up: None,
        }
        .into(),
    )
}
