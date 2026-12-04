//! Dimension tool: references picked on walls and openings (ADR 0016 §5).

use super::method::{MethodInput, Pick};
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::dimension::{anchors_for, resolve_anchor, OPENING_ANCHORS};
use ferro_core::model::{Document, ElementBody};
use ferro_core::{AnyCommand, Point3, Vec3};
use serde_json::{json, Value};

type Built = Result<Option<Vec<AnyCommand>>, String>;

/// One picked reference: the JSON for `create_dimension`, its point now
/// (mm) and the measuring direction it brings (a wall's normal).
struct Reference {
    json: Value,
    at: Point3,
    across: Option<Vec3>,
}

/// The reference a pick makes: the clicked (else nearer) finish face of a
/// wall, the nearest anchor of a door or window; `None` off those
/// elements.
fn reference(doc: &Document, p: &Pick) -> Option<Reference> {
    let id = p.element?;
    let e = doc.get(id)?;
    let anchors = anchors_for(doc, e);
    let point = |a: &'static str| resolve_anchor(doc, id, a, p.point).map(|q| (a, q));
    match &e.body {
        ElementBody::Wall(_) => {
            let (_, ext) = point("face_exterior")?;
            let (_, int) = point("face_interior")?;
            let n = Vec3::new(int.x - ext.x, int.y - ext.y, 0.0)
                .normalize()?
                .as_vec();
            let off = |q: Point3| (p.point - q).dot(n).abs();
            // The clicked face says which side (its outward normal); an
            // edge or corner click takes the nearer face.
            let exterior = match p.normal.map(|u| u.as_vec().dot(n)) {
                Some(d) if d.abs() > 0.5 => d < 0.0,
                _ => off(ext) <= off(int),
            };
            let (anchor, at) = if exterior {
                ("face_exterior", ext)
            } else {
                ("face_interior", int)
            };
            Some(Reference {
                json: json!({"kind": "element", "element": id, "anchor": anchor, "at": at}),
                at,
                across: Some(n),
            })
        }
        _ if anchors == OPENING_ANCHORS => {
            let (anchor, at) = anchors.iter().filter_map(|a| point(a)).min_by(|a, b| {
                a.1.distance_to(p.point)
                    .total_cmp(&b.1.distance_to(p.point))
            })?;
            Some(Reference {
                json: json!({"kind": "element", "element": id, "anchor": anchor}),
                at,
                across: None,
            })
        }
        _ => None,
    }
}

/// References picked on walls, openings or points, then a click off them
/// that places the line: a linear dimension across the first wall, else
/// aligned; one segment per pair of references.
pub(super) fn references(i: &MethodInput) -> Built {
    let picks = i.picks;
    let mut refs: Vec<Reference> = picks
        .iter()
        .map(|p| {
            reference(i.doc, p).unwrap_or(Reference {
                json: json!({"kind": "point", "at": p.point}),
                at: p.point,
                across: None,
            })
        })
        .collect();
    // The last pick places the line when it is not on an element and
    // follows at least two references.
    let place = match picks.last() {
        Some(p) if picks.len() >= 3 && reference(i.doc, p).is_none() => {
            refs.pop();
            Some(p.point)
        }
        _ => None,
    };
    if refs.len() < 2 {
        return Ok(None);
    }
    for (k, a) in refs.iter().enumerate() {
        if refs[k + 1..].iter().any(|b| {
            a.json["kind"] == "element"
                && b.json["element"] == a.json["element"]
                && b.json["anchor"] == a.json["anchor"]
        }) {
            return Err("That reference is picked already.".into());
        }
    }
    let across = refs[0].across;
    let dir = match across {
        Some(n) => n,
        None => {
            let d = refs[refs.len() - 1].at - refs[0].at;
            let d = Vec3::new(d.x, d.y, 0.0);
            if d.length() <= VERTEX_TOL {
                return Err("The references are at the same place.".into());
            }
            d * (1.0 / d.length())
        }
    };
    let values = refs.windows(2).map(|w| (w[1].at - w[0].at).dot(dir).abs());
    if values.clone().any(|v| v <= VERTEX_TOL) {
        return Err("Two references are at the same place.".into());
    }
    // Signed like the core: positive on the left of the measured
    // direction seen from above (+Z × direction).
    let side = Vec3::new(0.0, 0.0, 1.0).cross(dir);
    let offset = place.map_or(0.0, |q| (q - refs[0].at).dot(side));
    let mut args = json!({
        "references": refs.iter().map(|r| r.json.clone()).collect::<Vec<_>>(),
        "offset": offset,
    });
    if let Some(n) = across {
        args["kind"] = json!("linear");
        args["direction"] = json!(n);
    }
    AnyCommand::from_tool("create_dimension", &args).map(|c| Some(vec![c]))
}
