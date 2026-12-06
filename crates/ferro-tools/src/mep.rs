//! MEP tools (ADR 0019 §9): pipes, ducts, cable trays, conduits, flex
//! curves, their types, connections, caps, fittings and systems. Tool
//! schemas, the unit conversion of their nested fields (sizes, segment and
//! routing ranges, coverings in mm or with units; `roll` in degrees; a
//! run's `slope` goes through the envelope slope conversion) and their
//! summary fields.

use ferro_core::model::mep::{self, connectors_of};
use ferro_core::model::{Document, Element, ElementBody};
use serde_json::{json, Map, Value};

use crate::{length, point, tool};

fn id(desc: &str) -> Value {
    json!({"type": "integer", "description": desc})
}

fn ids(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "integer"}, "description": desc})
}

fn size() -> Value {
    json!({"type": "object", "description": "Section size, lengths in mm or with units: {diameter} (round; pipes and conduits take the nominal diameter, e.g. 50 for DN 50), {width, height} (rectangular ducts, cable trays) or {oval: {width, height}}. A size not in the type's list rounds up to the next listed one (warning ferro.mep.size_rounded).",
        "properties": {"diameter": length(), "width": length(), "height": length(),
            "oval": {"type": "object", "properties": {"width": length(), "height": length()}}}})
}

pub(crate) fn connector_ref(desc: &str) -> Value {
    json!({"type": "object", "description": format!("{desc}: {{element, connector?}}. A curve has connectors 0 (start) and 1 (end); a family's are numbered in its definition order; omitted = the nearest open one, or the body of a curve (it is split and gets a tee)."),
        "properties": {"element": {"type": "integer"}, "connector": {"type": "integer", "minimum": 0}}, "required": ["element"]})
}

fn covering(desc: &str) -> Value {
    json!({"type": "object", "description": format!("{desc}: {{thickness, material?}}"), "properties": {"thickness": length(), "material": {"type": "integer"}}, "required": ["thickness"]})
}

fn angle(desc: &str) -> Value {
    json!({"type": ["number", "string"], "description": format!("{desc}, degrees (number) or text with a unit (\"0.5rad\")")})
}

fn type_props(extra: Value) -> Value {
    let mut p = json!({
        "shape": {"type": "string", "enum": ["round", "rectangular", "oval", "ladder", "channel", "solid_bottom", "trough"], "description": "Pipes, conduits, flex pipes: round; ducts: round | rectangular | oval; flex ducts: round | rectangular; cable trays: ladder | channel | solid_bottom | trough"},
        "segments": {"type": "array", "description": "Size lists (Revit pipe segments): [{material, schedule, sizes: [{nominal, inner?, outer?}], min?, max?}], lengths in mm or with units. Pipes and conduits store the nominal size; inner / outer give the body.",
            "items": {"type": "object"}},
        "routing": {"type": "object", "description": "Routing preferences: {elbow, junction, cross, transition, union, cap: [{family_type, min?, max?}], junction_kind: tee | tap}. The first rule whose nominal size range fits wins; a group with no rule leaves the node without a fitting (warning ferro.mep.no_fitting). Each family_type is a fitting family type of the matching part type (ferro.mep.routing_invalid otherwise). Omitted on create: the built-in fittings (no union)."},
        "material": id("Material id"),
        "default_size": size(),
        "standard": {"type": "string", "description": "Conduit standard name (EMT, IMC, …)"},
        "insulation": covering("Default insulation"),
        "lining": covering("Default duct lining"),
        "thickness": length(),
    });
    if let (Some(a), Some(b)) = (p.as_object_mut(), extra.as_object()) {
        for (k, v) in b {
            a.insert(k.clone(), v.clone());
        }
    }
    p
}

fn run_props(system: bool) -> Value {
    let mut p = json!({
        "type": id("Curve type id (default: the category's default type, created on demand with the built-in fittings)"),
        "level": id("Reference level id"),
        "points": {"type": "array", "items": point("Node"), "minItems": 2, "description": "Two points or more, model coordinates (z is the absolute height); one curve per segment, fittings at every inner node"},
        "size": size(),
        "slope": {"type": ["number", "string"], "description": "Slope of the run: \"1%\", \"1:100\" or degrees (number or \"0.5°\"); recomputes the z of every point after the first along the plan distance"},
        "slope_direction": {"type": "string", "enum": ["up", "down"], "description": "Default down"},
        "horizontal_justification": {"type": "string", "enum": ["left", "center", "right"], "description": "Which edge of the body the drawn points are on, looking along the run (default center)"},
        "vertical_justification": {"type": "string", "enum": ["top", "middle", "bottom"], "description": "Default middle"},
        "start": connector_ref("Connect the first node to"),
        "end": connector_ref("Connect the last node to"),
        "roll": angle("Rotation of a rectangular section about the axis"),
        "name": {"type": "string"},
    });
    if system {
        if let Some(o) = p.as_object_mut() {
            o.insert(
                "system_type".into(),
                id("MEP system type id (piping for pipes, duct for ducts)"),
            );
        }
    }
    p
}

fn set_props(system: bool) -> Value {
    let mut p = json!({
        "id": id("Curve id"),
        "start": point("New start node"),
        "end": point("New end node"),
        "size": size(),
        "type": id("Curve type id"),
        "horizontal_justification": {"type": "string", "enum": ["left", "center", "right"]},
        "vertical_justification": {"type": "string", "enum": ["top", "middle", "bottom"]},
        "roll": angle("Section rotation about the axis"),
        "insulation": covering("Insulation"),
        "lining": covering("Lining (ducts)"),
    });
    if system {
        if let Some(o) = p.as_object_mut() {
            o.insert("system_type".into(), id("MEP system type id"));
        }
    }
    p
}

fn flex_props() -> Value {
    json!({
        "type": id("Flex curve type id"),
        "level": id("Reference level id"),
        "points": {"type": "array", "items": point("Point"), "minItems": 2, "description": "The curve is interpolated through these points"},
        "start_tangent": point("Direction at the start (give both tangents or neither)"),
        "end_tangent": point("Direction at the end"),
        "size": size(),
        "system_type": id("MEP system type id"),
        "start": connector_ref("Connect the start to"),
        "end": connector_ref("Connect the end to"),
        "name": {"type": "string"},
    })
}

fn curve_tools(noun: &str, label: &str, system: bool, revit: &str, out: &mut Vec<Value>) {
    out.push(tool(&format!("create_{noun}"), &format!("Create a {label} run (Revit {revit}) through `points`: one curve per segment, and at every inner node the fitting the type's routing preferences give (elbow at the angle between the curves, transition between two sizes in line, tee where a curve ends on another, none and a direct connection for two curves of one size in line). `start` / `end` connect the first / last node to a connector or onto another curve's body. A node with no fitting rule still commits with warning ferro.mep.no_fitting. Fails with ferro.mep.invalid_curve, curve_too_short, size_out_of_range, domain_mismatch, cannot_connect, ferro.model.wrong_type. Returns {{curves, fittings}}."),
        run_props(system), &["points"]));
    out.push(tool(&format!("set_{noun}"), &format!("Change one {label}: move its start / end nodes, size, type, justification, roll, insulation or lining. Connected fittings move with a moved end, the curves beyond them stretch, and the fittings at both ends are re-resolved (resized, or a transition added). Omitted fields keep their value. Returns {{element}}."),
        set_props(system), &["id"]));
    out.push(tool(&format!("create_{noun}_type"), &format!("Create a {label} type (Revit {revit}Type), or duplicate `from_type`; given fields replace the copy's. Names are unique per category. Returns {{element}}."),
        type_props(json!({"name": {"type": "string"}, "from_type": id("Type to copy")})), &["name"]));
    out.push(tool(&format!("set_{noun}_type"), &format!("Edit a {label} type in place (Revit Edit Type): same id, its curves regenerate. Existing fittings stay (run regenerate_mep_fittings to re-apply routing). Returns {{element, instances}}."),
        type_props(json!({"curve_type": id("Type id"), "name": {"type": "string"}})), &["curve_type"]));
}

/// Tool definitions of the MEP commands.
pub fn tools() -> Vec<Value> {
    let mut out = Vec::new();
    curve_tools("pipe", "pipe", true, "Pipe", &mut out);
    curve_tools("duct", "duct", true, "Duct", &mut out);
    curve_tools("cable_tray", "cable tray", false, "CableTray", &mut out);
    curve_tools("conduit", "conduit", false, "Conduit", &mut out);
    for (noun, label, revit) in [
        ("flex_pipe", "flex pipe", "FlexPipe"),
        ("flex_duct", "flex duct", "FlexDuct"),
    ] {
        out.push(tool(&format!("create_{noun}"), &format!("Create one {label} (Revit {revit}) interpolated through `points`, optional end tangents, connected at `start` / `end`. Returns {{element, fittings}}."),
            flex_props(), &["points"]));
        out.push(tool(&format!("set_{noun}"), &format!("Change a {label}: new points (and tangents), size, type or system type. Returns {{element}}."),
            json!({"id": id("Flex curve id"), "points": {"type": "array", "items": point("Point"), "minItems": 2}, "start_tangent": point("Start direction"), "end_tangent": point("End direction"),
                "size": size(), "type": id("Type id"), "system_type": id("MEP system type id")}), &["id"]));
        out.push(tool(
            &format!("create_{noun}_type"),
            &format!("Create a {label} type, or duplicate `from_type`. Returns {{element}}."),
            type_props(json!({"name": {"type": "string"}, "from_type": id("Type to copy")})),
            &["name"],
        ));
        out.push(tool(
            &format!("set_{noun}_type"),
            &format!("Edit a {label} type in place. Returns {{element, instances}}."),
            type_props(json!({"curve_type": id("Type id"), "name": {"type": "string"}})),
            &["curve_type"],
        ));
    }
    out.extend([
        tool("connect_mep", "Connect two MEP elements (Revit Connect Into): coincident compatible connectors get a connection row; two curve ends at one point get the node's fitting (elbow, tee…); a curve end on another curve's body splits it and gets a tee; a curve end on the axis of a fitting or equipment connector moves onto it. Connections are stored as connect relationships with connector indices (list_relationships shows them); delete_relationship disconnects without moving anything. Fails with ferro.mep.cannot_connect (with the failing rule: domain, shape, size, position, direction), not_a_connector, connector_in_use. Returns {fittings} (or {relationship, fittings} between two family connectors).",
            json!({"a": connector_ref("First element"), "b": connector_ref("Second element")}), &["a", "b"]),
        tool("create_mep_caps", "Cap open curve ends (Revit Cap Open Ends) with each curve type's cap rule; `elements` empty = every open curve end. Ends without a cap rule warn ferro.mep.no_fitting. Returns {fittings}.",
            json!({"elements": ids("Curve ids (default all)")}), &[]),
        tool("regenerate_mep_fittings", "Re-apply routing preferences at the nodes of these curves or fittings: their fittings are replaced by what the curve types give now (after set_<noun>_type changed the routing). Returns {fittings}.",
            json!({"elements": ids("Curve or fitting ids")}), &["elements"]),
        tool("upgrade_fitting", "Upgrade an elbow to a tee (Revit + on a fitting); only a 90° elbow upgrades for now: the fitting keeps its id and becomes the curve type's first tee (junction) rule for the size. The curve at c1 stays the main run, the curve at c2 becomes the branch (c3), and the new c2 is left open in line with c1, ready to connect. Returns {element, part: \"tee\", fittings (the fitting first, then a chained transition if any), deleted (transitions removed)}. Fails with ferro.mep.fitting_not_changeable (not a 90° elbow joined to two curves, no rule for the size, or a family that cannot make it) or ferro.model.not_found.",
            json!({"element": crate::id("Elbow fitting id")}), &["element"]),
        tool("downgrade_fitting", "Downgrade a tee to an elbow (Revit - on a fitting): the tee needs exactly one open connector, a run end. The fitting keeps its id and becomes the curve type's first elbow rule for the size, joining the remaining run curve to the branch (with a transition when their sizes differ). Returns {element, part: \"elbow\", fittings (the fitting first, then a chained transition if any), deleted (transitions removed)}. Fails with ferro.mep.fitting_not_changeable (not a tee, open connectors other than one run end, no rule for the size, or a family that cannot make it) or ferro.model.not_found.",
            json!({"element": crate::id("Tee fitting id")}), &["element"]),
        tool("create_mep_system_type", "Create an MEP system type (Revit Piping / Mechanical / Electrical System Type). The category follows the classification: piping (supply_hydronic, return_hydronic, domestic_hot_water, domestic_cold_water, sanitary, vent, storm, fire_protection_wet / dry / pre_action / other, other_pipe), duct (supply_air, return_air, exhaust_air, other_air) or electrical (power, lighting, data, communication, telephone, security, fire_alarm, nurse_call, controls). `material` gives the system colour. Fails with ferro.mep.domain_mismatch (a category that does not fit), ferro.model.duplicate_name. Returns {element}.",
            json!({"name": {"type": "string"}, "classification": {"type": "string"}, "category": {"type": "string", "enum": ["piping_systems", "duct_systems", "electrical_systems"]},
                "abbreviation": {"type": "string"}, "material": id("Material id (system colour)"), "ifc_predefined": {"type": "string", "description": "IfcDistributionSystemEnum override, e.g. CHILLEDWATER"}}), &["name", "classification"]),
        tool("set_mep_system_type", "Edit an MEP system type in place (the classification stays in its category). Returns {element}.",
            json!({"mep_system_type": id("System type id"), "name": {"type": "string"}, "classification": {"type": "string"}, "abbreviation": {"type": "string"}, "material": id("Material id"), "ifc_predefined": {"type": "string"}}), &["mep_system_type"]),
        tool("create_mep_system", "Create a system (Revit Create System) of `system_type` seeded by `elements` (terminals, fixtures, equipment with a connector of the type's domain). Members are derived: every curve, fitting and accessory connected to a seed, stopping at equipment that is not a seed. An element reached by two systems belongs to the first (warning ferro.mep.systems_overlap). Default name `<abbreviation> <n>`; apply_to_curves (default true) writes the system type on member curves. Fails with ferro.mep.not_a_connector, domain_mismatch. Returns {element, name}.",
            json!({"system_type": id("System type id"), "elements": ids("Seed element ids"), "name": {"type": "string"}, "base_equipment": id("Equipment the system starts from"), "apply_to_curves": {"type": "boolean"}}), &["system_type", "elements"]),
        tool("set_mep_system", "Edit a system: rename, add / remove seeds, base equipment, system type; apply_to_curves (default true). A system without seeds stays with warning ferro.mep.system_empty. Returns {element}.",
            json!({"id": id("System id"), "name": {"type": "string"}, "add": ids("Seeds to add"), "remove": ids("Seeds to remove"), "base_equipment": id("Base equipment"), "system_type": id("System type id"), "apply_to_curves": {"type": "boolean"}}), &["id"]),
    ]);
    out
}

fn lengths(o: &mut Map<String, Value>, fields: &[&str]) -> Result<(), String> {
    for f in fields {
        if let Some(v) = o.get(*f).cloned().filter(|v| !v.is_null()) {
            o.insert((*f).into(), json!(crate::parse_length(&v, f)?));
        }
    }
    Ok(())
}

fn size_obj(v: &Value) -> Result<Value, String> {
    let Some(mut o) = v.as_object().cloned() else {
        return Err("size must be {diameter} or {width, height}".into());
    };
    lengths(&mut o, &["diameter", "width", "height"])?;
    if let Some(Value::Object(mut oval)) = o.get("oval").cloned() {
        lengths(&mut oval, &["width", "height"])?;
        o.insert("oval".into(), Value::Object(oval));
    }
    Ok(Value::Object(o))
}

/// Convert the nested MEP fields of a tool call to mm and radians.
pub(crate) fn normalize(obj: &mut Map<String, Value>) -> Result<(), String> {
    for f in ["size", "default_size"] {
        if let Some(v) = obj.get(f).cloned().filter(|v| !v.is_null()) {
            obj.insert(f.into(), size_obj(&v)?);
        }
    }
    if let Some(v) = obj.get("roll").cloned().filter(|v| !v.is_null()) {
        obj.insert("roll".into(), json!(crate::degrees(&v, "roll")?));
    }
    for f in ["start_tangent", "end_tangent"] {
        if let Some(v) = obj.get(f).cloned().filter(|v| !v.is_null()) {
            obj.insert(f.into(), crate::parse_point(&v, f)?);
        }
    }
    for f in ["insulation", "lining"] {
        if let Some(Value::Object(mut c)) = obj.get(f).cloned() {
            lengths(&mut c, &["thickness"])?;
            obj.insert(f.into(), Value::Object(c));
        }
    }
    if let Some(Value::Array(segs)) = obj.get("segments").cloned() {
        let mut out = Vec::new();
        for s in segs {
            let mut s = s
                .as_object()
                .cloned()
                .ok_or("each segment must be an object")?;
            lengths(&mut s, &["min", "max"])?;
            if let Some(Value::Array(sizes)) = s.get("sizes").cloned() {
                let mut conv = Vec::new();
                for z in sizes {
                    let mut z = z
                        .as_object()
                        .cloned()
                        .ok_or("each size must be an object")?;
                    lengths(&mut z, &["nominal", "inner", "outer"])?;
                    conv.push(Value::Object(z));
                }
                s.insert("sizes".into(), Value::Array(conv));
            }
            out.push(Value::Object(s));
        }
        obj.insert("segments".into(), Value::Array(out));
    }
    if let Some(Value::Object(mut r)) = obj.get("routing").cloned() {
        for (_, rules) in r.iter_mut() {
            if let Value::Array(rules) = rules {
                for rule in rules.iter_mut() {
                    if let Value::Object(o) = rule {
                        lengths(o, &["min", "max"])?;
                    }
                }
            }
        }
        obj.insert("routing".into(), Value::Object(r));
    }
    Ok(())
}

fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn connectors_json(doc: &Document, e: &Element) -> Value {
    let cs = connectors_of(doc, e);
    Value::Array(
        cs.iter()
            .map(|c| {
                let to: Vec<Value> = mep::resolve::connected_to(doc, e.id, c.index)
                    .into_iter()
                    .map(|(o, i)| json!({"element": o, "connector": i}))
                    .collect();
                json!({"index": c.index, "name": c.name, "domain": c.domain, "shape": c.shape,
                    "origin_mm": [round(c.origin.x), round(c.origin.y), round(c.origin.z)],
                    "direction": [round(c.direction.as_vec().x), round(c.direction.as_vec().y), round(c.direction.as_vec().z)],
                    "flow": c.flow, "connected_to": to})
            })
            .collect(),
    )
}

/// Summary fields of MEP curves, types, systems, and MEP fields of family
/// instances with connectors.
pub(crate) fn summarize(doc: &Document, e: &Element, m: &mut Map<String, Value>) {
    match &e.body {
        ElementBody::MepCurve(c) => {
            m.insert("type".into(), json!(e.type_id));
            m.insert("size".into(), json!(c.size));
            m.insert("size_label".into(), json!(c.size.label()));
            if let Some(s) = c.system_type {
                m.insert("system_type".into(), json!(s));
            }
            let (ends, _) = mep::curve::effective_ends(doc, e, c);
            m.insert(
                "start_mm".into(),
                json!([
                    round(c.curve.start().x),
                    round(c.curve.start().y),
                    round(c.curve.start().z)
                ]),
            );
            m.insert(
                "end_mm".into(),
                json!([
                    round(c.curve.end().x),
                    round(c.curve.end().y),
                    round(c.curve.end().z)
                ]),
            );
            m.insert(
                "length_mm".into(),
                json!(round(ends[0].distance_to(ends[1]))),
            );
            let d = c.curve.end() - c.curve.start();
            let run = d.x.hypot(d.y);
            m.insert(
                "slope_deg".into(),
                json!(round(d.z.abs().atan2(run).to_degrees())),
            );
            let sys = mep::system::membership(doc);
            if let Some(s) = sys.system_of.get(&e.id) {
                m.insert("system".into(), json!(s));
            }
            m.insert("connectors".into(), connectors_json(doc, e));
        }
        ElementBody::MepCurveType(t) => {
            m.insert("shape".into(), json!(t.shape));
            m.insert("routing".into(), json!(t.routing));
            if !t.segments.is_empty() {
                m.insert("segments".into(), json!(t.segments));
            }
            if let Some(s) = t.default_size {
                m.insert("default_size".into(), json!(s));
            }
        }
        ElementBody::MepSystemType(t) => {
            m.insert("classification".into(), json!(t.classification));
            m.insert("abbreviation".into(), json!(t.abbreviation));
        }
        ElementBody::MepSystem(s) => {
            m.insert("system_type".into(), json!(e.type_id));
            m.insert("seeds".into(), json!(s.seeds));
            let sys = mep::system::membership(doc);
            m.insert(
                "members".into(),
                json!(sys.members.get(&e.id).cloned().unwrap_or_default()),
            );
        }
        ElementBody::FamilyInstance(_) => {
            if let Some(p) = mep::fitting::part_type_of(doc, e) {
                m.insert("part_type".into(), json!(p));
            }
            if !connectors_of(doc, e).is_empty() {
                m.insert("connectors".into(), connectors_json(doc, e));
            }
        }
        _ => {}
    }
}
