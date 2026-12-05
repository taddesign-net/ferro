//! `ferro-cli fingerprint`: a canonical description of a model for the
//! regression corpus (M5-17, SolidCraft's naming corpus).
//!
//! Elements are keyed by their local id, which is deterministic for a script
//! (uids are random, so they are left out). For every element with geometry
//! the fingerprint lists each face by its persistent id with its vertex
//! count, area and normal, plus counts, volume and bounding box. A kernel
//! change that renames faces, loses lineage or changes a quantity shows up
//! as a difference. Annotation (text notes, dimensions, tags) lists its
//! scope, placement and what it shows: the shown text, the dimension values
//! and labels, the tag label. MEP elements list their connectors (index,
//! domain, shape, origin, direction), a curve its size and system type, a
//! fitting its part type, a system its derived members, and connect rows
//! their connector indices. Lengths in mm, areas in mm², volumes in mm³,
//! angles in radians.

use ferro_core::math::Point3;
use ferro_core::model::annotation_tag::{annotation_tag_type, tag_label};
use ferro_core::model::mep::{self, fitting::part_type_of, system::Membership};
use ferro_core::model::text_note::{display_text, text_note_type, AnnotationScope};
use ferro_core::model::{DimensionKind, DimensionReference, Document, Element, ElementBody};
use serde_json::{json, Map, Value};

/// Relative tolerance used by `--expect` (numbers are rounded to 0.001 too).
pub const TOLERANCE: f64 = 1e-6;

/// Numbers are rounded to this many decimals so the text is stable across
/// platforms; [`same`] compares with a tolerance on top.
fn r(x: f64) -> f64 {
    let v = (x * 1e3).round() / 1e3;
    if v == 0.0 {
        0.0
    } else {
        v
    }
}

fn element(doc: &Document, e: &Element, systems: &Membership) -> Value {
    let mut m = Map::new();
    m.insert("category".into(), json!(e.category));
    m.insert("body".into(), json!(e.body.kind()));
    if let Some(n) = &e.name {
        m.insert("name".into(), json!(n));
    }
    if e.pinned {
        m.insert("pinned".into(), json!(true));
    }
    for (k, v) in [
        ("level", e.level_id),
        ("type", e.type_id),
        ("host", e.host_id),
        ("phase_created", e.phase_created),
        ("phase_demolished", e.phase_demolished),
        ("workset", e.workset),
    ] {
        if let Some(id) = v {
            m.insert(k.into(), json!(id));
        }
    }
    if let Some(v) = e.as_view() {
        m.insert("hidden".into(), json!(v.hidden_elements));
        m.insert("display_style".into(), json!(v.display_style));
        m.insert("projection".into(), json!(v.camera.projection));
        if !v.workset_visibility.is_empty() {
            m.insert("workset_visibility".into(), json!(v.workset_visibility));
        }
        if let Some(w) = v.work_plane {
            m.insert("work_plane".into(), json!(w));
        }
    }
    if let Some(w) = e.as_workset() {
        m.insert(
            "workset_settings".into(),
            json!({"order": w.order, "visible_by_default": w.visible_by_default, "is_default": w.is_default}),
        );
    }
    if let ferro_core::model::ElementBody::WorkPlane(wp) = &e.body {
        use ferro_core::model::work_plane::WorkPlaneHost;
        let host = match &wp.host {
            WorkPlaneHost::Level(id) => json!({"kind": "level", "element": id}),
            WorkPlaneHost::ReferencePlane(id) => json!({"kind": "reference_plane", "element": id}),
            WorkPlaneHost::Face(f) => {
                json!({"kind": "face", "element": f.element, "face": f.face, "status": f.status})
            }
            WorkPlaneHost::Free(_) => json!({"kind": "free"}),
        };
        let v = |u: ferro_core::math::UnitVec3| {
            let u = u.as_vec();
            json!([r(u.x), r(u.y), r(u.z)])
        };
        let o = wp.plane.origin();
        m.insert(
            "work_plane".into(),
            json!({
                "host": host,
                "offset": r(wp.offset.mm()),
                "origin": [r(o.x), r(o.y), r(o.z)],
                "x_axis": v(wp.plane.x_axis()),
                "normal": v(wp.plane.normal()),
            }),
        );
    }
    if let Some(o) = e.as_design_option() {
        // The option layer by path (values left out: they hold uids).
        let paths: Vec<String> = o
            .changes
            .iter()
            .map(|c| {
                let p = c.path();
                // `/elements/<uid>/…` → `/elements/*/…`: uids are random.
                let mut parts: Vec<&str> = p.split('/').collect();
                if parts.len() > 2 {
                    parts[2] = "*";
                }
                parts.join("/")
            })
            .collect();
        m.insert(
            "option".into(),
            json!({"primary": o.is_primary, "status": o.status, "changes": paths}),
        );
    }
    if let Some(a) = annotation(doc, e) {
        m.insert("annotation".into(), a);
    }
    mep_fields(doc, e, systems, &mut m);
    if let Some(g) = e.geometry() {
        let faces: Vec<Value> = g
            .face_ids()
            .map(|f| {
                let n = g.face_normal(f).map(|u| u.as_vec()).unwrap_or_default();
                json!({
                    "face": f,
                    "vertices": g.face_points(f).map(|p| p.len()).unwrap_or(0),
                    "area": r(g.face_area(f).unwrap_or(0.0)),
                    "normal": [r(n.x), r(n.y), r(n.z)],
                })
            })
            .collect();
        m.insert("faces".into(), Value::Array(faces));
        m.insert(
            "counts".into(),
            json!({"faces": g.face_count(), "edges": g.edge_count(), "vertices": g.vertex_count()}),
        );
        let (soft, hidden) = (g.soft_edges().count(), g.hidden_edges().count());
        if soft > 0 {
            m.insert("soft_edges".into(), json!(soft));
        }
        if hidden > 0 {
            m.insert("hidden_edges".into(), json!(hidden));
        }
        m.insert("closed".into(), json!(g.is_closed()));
        if g.is_closed() {
            m.insert("volume".into(), json!(r(g.volume())));
        }
        if let Some(b) = g.bounding_box() {
            m.insert(
                "bounding_box".into(),
                json!([
                    [r(b.min.x), r(b.min.y), r(b.min.z)],
                    [r(b.max.x), r(b.max.y), r(b.max.z)]
                ]),
            );
        }
    }
    let rels: Vec<Value> = doc
        .relationships_of(e.id)
        .map(|x| match x.connectors {
            Some(c) => json!({"kind": x.kind.name(), "elements": x.elements, "connectors": c}),
            None => json!({"kind": x.kind.name(), "elements": x.elements}),
        })
        .collect();
    if !rels.is_empty() {
        m.insert("relationships".into(), Value::Array(rels));
    }
    Value::Object(m)
}

fn pt(p: Point3) -> Value {
    json!([r(p.x), r(p.y), r(p.z)])
}

fn scope(s: &AnnotationScope) -> Value {
    match s.view() {
        Some(v) => json!({"view": v}),
        None => json!("model"),
    }
}

/// What a text note, dimension or tag shows, `None` for other elements.
fn annotation(doc: &Document, e: &Element) -> Option<Value> {
    Some(match &e.body {
        ElementBody::TextNote(t) => {
            let base = text_note_type(doc, e).map(|x| x.format).unwrap_or_default();
            let format = t.format.resolve(&base);
            json!({
                "scope": scope(&t.scope),
                "origin": pt(t.origin),
                "facing": t.facing,
                "content": t.content,
                "shown": display_text(&t.content, format.case),
                "format": format,
                "leaders": t.leaders.len(),
            })
        }
        ElementBody::Dimension(d) => {
            let refs: Vec<Value> = d
                .references
                .iter()
                .map(|x| match x {
                    DimensionReference::Point { at } => json!({"point": pt(*at)}),
                    DimensionReference::Element {
                        element,
                        anchor,
                        at,
                    } => json!({"element": element, "anchor": anchor, "at": pt(*at)}),
                })
                .collect();
            let values = d.values();
            // Radians need more decimals than the mm rounding keeps.
            let round = |v: f64| match d.kind {
                DimensionKind::Angular => (v * 1e9).round() / 1e9,
                _ => r(v),
            };
            let labels: Vec<String> = (0..values.len()).map(|i| d.label(doc, i)).collect();
            json!({
                "scope": scope(&d.scope),
                "kind": d.kind,
                "references": refs,
                "values": values.iter().map(|v| round(*v)).collect::<Vec<_>>(),
                "labels": labels,
            })
        }
        ElementBody::AnnotationTag(t) => {
            let base = annotation_tag_type(doc, e)
                .map(|x| x.format)
                .unwrap_or_default();
            let format = t.format.resolve(&base);
            json!({
                "scope": scope(&t.scope),
                "tagged": t.tagged,
                "head": pt(t.head),
                "leader": t.leader,
                "label": tag_label(doc, e),
                "shown": display_text(&tag_label(doc, e), format.case),
            })
        }
        _ => return None,
    })
}

/// Connectors, curve size and system type, fitting part type, system members.
fn mep_fields(doc: &Document, e: &Element, systems: &Membership, m: &mut Map<String, Value>) {
    let cs: Vec<Value> = mep::connectors_of(doc, e)
        .iter()
        .map(|c| {
            let d = c.direction.as_vec();
            json!({
                "index": c.index,
                "domain": c.domain,
                "shape": c.shape,
                "origin": [r(c.origin.x), r(c.origin.y), r(c.origin.z)],
                "direction": [r(d.x), r(d.y), r(d.z)],
            })
        })
        .collect();
    if !cs.is_empty() {
        m.insert("connectors".into(), Value::Array(cs));
    }
    if let ElementBody::MepCurve(c) = &e.body {
        m.insert("size".into(), json!(c.size));
        if let Some(t) = c.system_type {
            m.insert("system_type".into(), json!(t));
        }
    }
    if let Some(p) = part_type_of(doc, e) {
        m.insert("part_type".into(), json!(p));
    }
    if let Some(members) = systems.members.get(&e.id) {
        m.insert("members".into(), json!(members));
    }
}

/// The fingerprint of a document: `{elements: {"<id>": {...}}}` in id
/// order, plus the project's settings.
pub fn fingerprint(doc: &Document) -> Value {
    let mut els = Map::new();
    let systems = mep::system::membership(doc);
    for e in doc.elements() {
        els.insert(e.id.0.to_string(), element(doc, e, &systems));
    }
    json!({
        "elements": Value::Object(els),
        "settings": doc.project().settings,
    })
}

/// Differences between two fingerprints as `path: expected → actual` lines;
/// numbers equal within `tol` (absolute, or relative for big values) count
/// as the same. Empty = same.
pub fn differences(expected: &Value, actual: &Value, tol: f64) -> Vec<String> {
    let mut out = Vec::new();
    walk("", expected, actual, tol, &mut out);
    out
}

fn walk(path: &str, a: &Value, b: &Value, tol: f64, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let keys: std::collections::BTreeSet<&String> = x.keys().chain(y.keys()).collect();
            for k in keys {
                let p = format!("{path}/{k}");
                match (x.get(k), y.get(k)) {
                    (Some(u), Some(v)) => walk(&p, u, v, tol, out),
                    (Some(u), None) => out.push(format!("{p}: {u} → (missing)")),
                    (None, Some(v)) => out.push(format!("{p}: (missing) → {v}")),
                    (None, None) => {}
                }
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                out.push(format!("{path}: {} items → {}", x.len(), y.len()));
            }
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                walk(&format!("{path}/{i}"), u, v, tol, out);
            }
        }
        (Value::Number(x), Value::Number(y)) => {
            let (u, v) = (
                x.as_f64().unwrap_or(f64::NAN),
                y.as_f64().unwrap_or(f64::NAN),
            );
            let same = (u - v).abs() <= tol * u.abs().max(v.abs()).max(1.0);
            if !same {
                out.push(format!("{path}: {u} → {v}"));
            }
        }
        _ if a == b => {}
        _ => out.push(format!("{path}: {a} → {b}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_compare_with_tolerance_and_structure_exactly() {
        let a = json!({"x": 1000.0, "f": [1, 2], "k": "a"});
        assert!(
            differences(&a, &json!({"x": 1000.0000001, "f": [1, 2], "k": "a"}), 1e-9).is_empty()
        );
        let d = differences(&a, &json!({"x": 1001.0, "f": [1], "k": "b", "n": 1}), 1e-9);
        assert_eq!(d.len(), 4, "{d:?}");
        assert_eq!(r(-0.0001), 0.0, "no negative zero");
    }
}
