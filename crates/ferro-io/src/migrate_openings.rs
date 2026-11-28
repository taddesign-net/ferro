//! Format 9 → 10: `opening` elements become instances of the built-in
//! Basic Door / Basic Window (ADR 0013 §8), and their placement and bodies
//! are derived once after the file is assembled.

use crate::IoError;
use ferro_core::math::tol;
use ferro_core::math::{Point2, Point3, QuantitySpec};
use ferro_core::model::family::{self, keys};
use ferro_core::model::generate::{regenerate, set_geometry, set_instance_location};
use ferro_core::model::{
    Document, Element, ElementBody, ElementId, Family, FamilyInstance, FamilyPackage, FamilyType,
    HostReference, ParamValue, Uid,
};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashSet};

/// A family type of the project: its element uid, name and size (mm).
struct SizeType {
    uid: String,
    name: String,
    width: f64,
    height: f64,
}

/// One built-in family as it stands in the migrated file.
struct Target {
    package: FamilyPackage,
    family_uid: Option<String>,
    types: Vec<SizeType>,
}

impl Target {
    fn new(package: FamilyPackage, elements: &[Value]) -> Target {
        let def_uid = package.family.uid.to_string();
        let family_uid = elements
            .iter()
            .find(|v| v["body"]["kind"] == "family" && v["body"]["family"]["uid"] == *def_uid)
            .and_then(|v| v["uid"].as_str())
            .map(str::to_string);
        let types = family_uid
            .as_deref()
            .map(|f| {
                elements
                    .iter()
                    .filter(|v| v["body"]["kind"] == "family_type" && v["body"]["family"] == f)
                    .filter_map(|v| {
                        Some(SizeType {
                            uid: v["uid"].as_str()?.to_string(),
                            name: v["name"].as_str().unwrap_or_default().to_string(),
                            width: length_param(v, keys::WIDTH)?,
                            height: length_param(v, keys::HEIGHT)?,
                        })
                    })
                    .collect()
            })
            .unwrap_or_default();
        Target {
            package,
            family_uid,
            types,
        }
    }

    /// The family element's uid, adding the family element when the file
    /// has none.
    fn family(&mut self, added: &mut Vec<Value>) -> Result<String, IoError> {
        if let Some(u) = &self.family_uid {
            return Ok(u.clone());
        }
        let def = &self.package.family;
        let uid = Uid::from_name(&format!("ferro.io.migrate.v10/family/{}", def.uid));
        added.push(element_value(element(
            uid,
            def.category,
            Some(def.name.clone()),
            ElementBody::Family(Box::new(Family {
                family: def.clone(),
                catalog: self.package.types.clone(),
            })),
        ))?);
        self.family_uid = Some(uid.to_string());
        Ok(uid.to_string())
    }

    /// The uid of a type of this size, adding one named `W × H` (or
    /// `W × H (n)` when that name is taken by another size) when needed.
    fn size_type(
        &mut self,
        width: f64,
        height: f64,
        added: &mut Vec<Value>,
    ) -> Result<String, IoError> {
        if let Some(t) = self
            .types
            .iter()
            .find(|t| tol::eq_len(t.width, width) && tol::eq_len(t.height, height))
        {
            return Ok(t.uid.clone());
        }
        let family_uid = self.family(added)?;
        let base = family::size_type_name(width, height);
        let taken: HashSet<&str> = self.types.iter().map(|t| t.name.as_str()).collect();
        let name = (1..)
            .map(|n| match n {
                1 => base.clone(),
                n => format!("{base} ({n})"),
            })
            .find(|n| !taken.contains(n.as_str()))
            .unwrap_or(base);
        let def = &self.package.family;
        let uid = Uid::from_name(&format!("ferro.io.migrate.v10/type/{}/{name}", def.uid));
        let mut e = element(
            uid,
            def.category,
            Some(name.clone()),
            ElementBody::FamilyType(FamilyType {
                family: ElementId(0),
            }),
        );
        for (key, mm) in [(keys::WIDTH, width), (keys::HEIGHT, height)] {
            let value = def
                .parameter_by_key(key)
                .and_then(|p| family::value_of(p, &family::FamilyValue::Number(mm)).ok())
                .map(|v| v.to_param())
                .unwrap_or_else(|| length(mm));
            e.params.insert(key.into(), value);
        }
        let mut v = element_value(e)?;
        v["body"]["family"] = json!(family_uid);
        added.push(v);
        self.types.push(SizeType {
            uid: uid.to_string(),
            name,
            width,
            height,
        });
        Ok(uid.to_string())
    }
}

fn element(
    uid: Uid,
    category: ferro_core::model::Category,
    name: Option<String>,
    body: ElementBody,
) -> Element {
    Element {
        id: ElementId(0),
        uid,
        category,
        name,
        type_id: None,
        level_id: None,
        host_id: None,
        design_option: None,
        phase_created: None,
        phase_demolished: None,
        params: Default::default(),
        body,
        pinned: false,
        workset: None,
    }
}

fn element_value(e: Element) -> Result<Value, IoError> {
    let mut v = serde_json::to_value(e)?;
    if let Some(o) = v.as_object_mut() {
        o.remove("id");
    }
    Ok(v)
}

fn length(mm: f64) -> ParamValue {
    ParamValue::Quantity {
        spec: QuantitySpec::Length,
        value: mm,
    }
}

fn length_param(v: &Value, key: &str) -> Option<f64> {
    let p: ParamValue = serde_json::from_value(v["params"][key].clone()).ok()?;
    p.as_quantity()
        .filter(|(s, _)| *s == QuantitySpec::Length)
        .map(|(_, mm)| mm)
}

fn schema(uid: &str, what: impl std::fmt::Display) -> IoError {
    IoError::new("ferro.io.schema", format!("opening {uid}: {what}"))
}

/// The saved fields of an `opening` body.
#[derive(Clone, Copy)]
struct OpeningData {
    door: bool,
    width: f64,
    height: f64,
    position: f64,
    sill: f64,
}

impl OpeningData {
    fn read(body: &Value, uid: &str) -> Result<OpeningData, IoError> {
        Ok(OpeningData {
            door: door_kind(&body["opening_kind"], uid)?,
            width: number(&body["width"], "width", uid)?,
            height: number(&body["height"], "height", uid)?,
            position: number(&body["position"], "position", uid)?,
            sill: number(&body["sill"], "sill", uid)?,
        })
    }
}

fn door_kind(v: &Value, uid: &str) -> Result<bool, IoError> {
    match v.as_str() {
        Some("door") => Ok(true),
        Some("window") => Ok(false),
        other => Err(schema(
            uid,
            format_args!("unknown opening kind {}", other.unwrap_or("(none)")),
        )),
    }
}

fn number(v: &Value, key: &str, uid: &str) -> Result<f64, IoError> {
    match v {
        Value::Null if key == "sill" => Ok(0.0),
        v => v
            .as_f64()
            .filter(|x| x.is_finite())
            .ok_or_else(|| schema(uid, format_args!("`{key}` is not a length"))),
    }
}

/// The built-in families and the elements the migration adds for them.
struct Migration {
    door: Target,
    window: Target,
    added: Vec<Value>,
}

impl Migration {
    fn target(&mut self, door: bool) -> &mut Target {
        if door {
            &mut self.door
        } else {
            &mut self.window
        }
    }

    /// `true` when the instance stores its sill as `ferro.family.offset`:
    /// always, unless the sill is 0 and so is the family default (doors).
    /// A window (default 900) keeps a sill of 0 as an explicit 0.
    fn writes_offset(&mut self, o: &OpeningData) -> bool {
        let def = &self.target(o.door).package.family;
        let default = def
            .parameter_by_key(keys::OFFSET)
            .and_then(|p| family::value_of(p, p.default.as_ref()?).ok())
            .and_then(|v| v.mm())
            .unwrap_or(0.0);
        !tol::is_zero_len(o.sill) || !tol::is_zero_len(default)
    }

    fn size_type(&mut self, o: &OpeningData) -> Result<String, IoError> {
        let Migration {
            door,
            window,
            added,
        } = self;
        let t = if o.door { door } else { window };
        t.size_type(o.width, o.height, added)
    }

    /// Rewrite one element whose body is an `opening`; returns what it was.
    fn convert(&mut self, v: &mut Value) -> Result<OpeningData, IoError> {
        let uid = v["uid"].as_str().unwrap_or("?").to_string();
        let o = OpeningData::read(&v["body"], &uid)?;
        let Some(wall) = v["host_id"].as_str().map(str::to_string) else {
            return Err(schema(&uid, "it has no host wall"));
        };
        let type_uid = self.size_type(&o)?;
        let mut instance = serde_json::to_value(ElementBody::FamilyInstance(FamilyInstance {
            point: Point3::ORIGIN,
            rotation: Default::default(),
            up: None,
            flip_facing: false,
            flip_hand: false,
            host: Some(HostReference {
                element: ElementId(0),
                face: None,
                position: Point2::new(o.position, 0.0),
            }),
            geometry: Default::default(),
        }))?;
        instance["host"]["element"] = json!(wall);
        let category = serde_json::to_value(self.target(o.door).package.family.category)?;
        let write_offset = self.writes_offset(&o);
        let obj = v
            .as_object_mut()
            .ok_or_else(|| schema(&uid, "it is not an object"))?;
        obj.insert("body".into(), instance);
        obj.insert("type_id".into(), json!(type_uid));
        obj.insert("category".into(), category);
        if write_offset {
            let params = obj
                .entry("params")
                .or_insert_with(|| Value::Object(Map::new()));
            if let Some(p) = params.as_object_mut() {
                p.insert(keys::OFFSET.into(), serde_json::to_value(length(o.sill))?);
            }
        }
        Ok(o)
    }

    /// Rewrite a design option layer (change format): whole openings it
    /// adds become instances; its edits of an opening's `position`,
    /// `width`, `height`, `sill` or `opening_kind` become edits of the
    /// instance's host position, type, category and offset; edits of an
    /// opening's derived geometry are dropped (regenerated).
    fn convert_layer(
        &mut self,
        changes: &mut Vec<Value>,
        openings: &BTreeMap<String, OpeningData>,
    ) -> Result<(), IoError> {
        let mut edited: BTreeMap<String, OpeningData> = BTreeMap::new();
        let mut moved: HashSet<String> = HashSet::new();
        let mut kept = Vec::with_capacity(changes.len());
        for mut c in changes.drain(..) {
            let path = c["path"].as_str().unwrap_or_default().to_string();
            let seg: Vec<&str> = path.split('/').collect();
            let (Some(&""), Some(&"elements"), Some(uid)) = (seg.first(), seg.get(1), seg.get(2))
            else {
                kept.push(c);
                continue;
            };
            let uid = uid.to_string();
            if seg.len() == 3 {
                if c["op"] == "set" && c["value"]["body"]["kind"] == "opening" {
                    self.convert(&mut c["value"])?;
                }
                kept.push(c);
                continue;
            }
            let Some(base) = openings.get(&uid) else {
                kept.push(c);
                continue;
            };
            if seg.get(3) != Some(&"body") || c["op"] != "set" {
                if seg.get(3) != Some(&"body") {
                    kept.push(c);
                }
                continue;
            }
            let o = edited.entry(uid.clone()).or_insert(*base);
            let v = &c["value"];
            match seg.get(4).copied() {
                Some("position") => {
                    o.position = number(v, "position", &uid)?;
                    moved.insert(uid.clone());
                }
                Some("width") => o.width = number(v, "width", &uid)?,
                Some("height") => o.height = number(v, "height", &uid)?,
                Some("sill") => o.sill = number(v, "sill", &uid)?,
                Some("opening_kind") => o.door = door_kind(v, &uid)?,
                _ => {}
            }
        }
        for (uid, o) in edited {
            let base = openings[&uid];
            let at = |field: &str| format!("/elements/{uid}/{field}");
            if moved.contains(&uid) {
                kept.push(
                    json!({"op": "set", "path": at("body/host/position/x"), "value": o.position}),
                );
            }
            if o.door != base.door
                || !tol::eq_len(o.width, base.width)
                || !tol::eq_len(o.height, base.height)
            {
                let t = self.size_type(&o)?;
                kept.push(json!({"op": "set", "path": at("type_id"), "value": t}));
                if o.door != base.door {
                    let cat = serde_json::to_value(self.target(o.door).package.family.category)?;
                    kept.push(json!({"op": "set", "path": at("category"), "value": cat}));
                }
            }
            let (now, before) = (self.writes_offset(&o), self.writes_offset(&base));
            if !tol::eq_len(o.sill, base.sill) || now != before {
                let p = at(&format!("params/{}", keys::OFFSET));
                if now {
                    let v = serde_json::to_value(length(o.sill))?;
                    kept.push(json!({"op": "set", "path": p, "value": v}));
                } else if before {
                    kept.push(json!({"op": "remove", "path": p}));
                }
            }
        }
        kept.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
        *changes = kept;
        Ok(())
    }
}

/// Rewrite every `opening` element as a Basic Door / Basic Window instance.
/// Each becomes a `family_instance` of Basic Door (`door`) or Basic Window
/// (`window`) on the same wall, keeping its uid,
/// level, phases, workset, pin and parameters; design option layers are
/// rewritten to match ([`Migration::convert_layer`]). The family and one
/// type per size are added before the first opening (or design option)
/// unless the file already has them. Fails with `ferro.io.schema` for an
/// unknown opening kind, a missing size or a missing host wall.
pub(crate) fn openings_to_family_instances(elements: &mut Vec<Value>) -> Result<(), IoError> {
    let has_opening = |v: &Value| {
        v["body"]["kind"] == "opening"
            || (v["body"]["kind"] == "design_option"
                && v["body"]["changes"].to_string().contains("\"opening"))
    };
    let Some(first) = elements.iter().position(has_opening) else {
        return Ok(());
    };
    let builtin = |p: Option<FamilyPackage>| {
        p.ok_or_else(|| IoError::new("ferro.io.schema", "the built-in families do not parse"))
    };
    let mut m = Migration {
        door: Target::new(builtin(family::basic_door())?, elements),
        window: Target::new(builtin(family::basic_window())?, elements),
        added: Vec::new(),
    };
    let mut openings = BTreeMap::new();
    for v in elements.iter_mut().skip(first) {
        if v["body"]["kind"] == "opening" {
            let uid = v["uid"].as_str().unwrap_or("?").to_string();
            openings.insert(uid, m.convert(v)?);
        }
    }
    for v in elements.iter_mut().skip(first) {
        if v["body"]["kind"] == "design_option" {
            if let Some(changes) = v["body"]["changes"].as_array_mut() {
                m.convert_layer(changes, &openings)?;
            }
        }
    }
    elements.splice(first..first, m.added);
    Ok(())
}

/// Derive the placement and body of instances just migrated from openings.
/// Those are the family instances without a body; this leaves every other element as
/// loaded. A document without such instances comes back unchanged.
pub(crate) fn place_migrated(doc: Document) -> Result<Document, IoError> {
    let fresh: HashSet<ElementId> = doc
        .elements()
        .filter(|e| {
            e.as_family_instance()
                .is_some_and(|i| i.geometry.face_count() == 0)
        })
        .map(|e| e.id)
        .collect();
    if fresh.is_empty() {
        return Ok(doc);
    }
    let r = regenerate(&doc);
    let mut elements: Vec<Element> = doc.elements().cloned().collect();
    for e in &mut elements {
        if !fresh.contains(&e.id) {
            continue;
        }
        if let Some((_, p)) = r.locations.iter().find(|(id, _)| *id == e.id) {
            set_instance_location(e, p.clone());
        }
        if let Some((_, b)) = r.updates.iter().find(|(id, _)| *id == e.id) {
            set_geometry(e, b.clone());
        }
    }
    let rows = doc.relationships().cloned().collect();
    Document::from_parts(doc.project().clone(), elements)
        .and_then(|d| d.with_relationships(rows))
        .map_err(|e| IoError::new("ferro.io.schema", e))
}

#[cfg(test)]
#[path = "migrate_openings_tests.rs"]
mod tests;
