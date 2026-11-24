//! Model curve tools (ADR 0014 §7, M7-7.11.6): `create_model_curve`,
//! `set_model_curve`, the unit conversion of their point lists, and the
//! summary fields of a model curve.

use ferro_core::model::ModelCurve;
use serde_json::{json, Map, Value};

use crate::{id, parse_point, point, tool};

fn points(desc: &str) -> Value {
    json!({"type": "array", "items": point("Point"), "description": desc})
}

/// The chain arguments shared by both tools.
fn chain_props(mut extra: Value) -> Value {
    let common = json!({
        "curves": {"type": "array", "description": "Exact curves end to end (each end within 0.01 mm of the next start): a line {start, end} or the arc {start, mid, end} through mid.",
            "items": {"type": "object", "properties": {"start": point("Start"), "end": point("End"), "mid": point("A point on the arc (omit for a line)")}, "required": ["start", "end"]}},
        "through_points": points("Points the curve passes through (interpolated, Rhino InterpCrv)"),
        "control_points": points("Control points (Rhino Curve)"),
        "degree": {"type": "integer", "minimum": 1, "maximum": 11, "description": "Degree for through_points / control_points, default 3. Degree 1 is the polyline through the points; degree 2 and up (NURBS) fail with ferro.model.nurbs_unsupported until NURBS curves land."},
        "closed": {"type": "boolean", "description": "through_points / control_points: close the curve back to the first point"}
    });
    if let (Some(e), Some(c)) = (extra.as_object_mut(), common.as_object()) {
        for (k, v) in c {
            e.insert(k.clone(), v.clone());
        }
    }
    extra
}

/// Tool definitions for model curves.
pub fn tools() -> Vec<Value> {
    vec![
        tool("create_model_curve", "Create a model curve (Revit model line, category model_lines): visible 3D curve geometry, open or closed, planar or not, that can drive a wall's location (create_relationship kind drive). Give exactly one of `curves`, `through_points` or `control_points`. Points are 3D (z kept). `host`: the Form being edited when the curve is drawn in it (deleted with that Form). Returns {element, length_mm}. Fails with ferro.model.invalid_curve_input, ferro.geom.loop_not_connected (a gap in `curves`), ferro.geom.short_curve, ferro.geom.degenerate or ferro.model.nurbs_unsupported.",
            chain_props(json!({"level": id("Home level id"), "host": id("Form id the curve is drawn in"), "name": {"type": "string"}})), &[]),
        tool("set_model_curve", "Replace a model curve's shape (as create_model_curve: exactly one of `curves`, `through_points`, `control_points`) and / or `reverse` its direction. Walls it drives follow in the same step. Returns {element, length_mm}.",
            chain_props(json!({"model_curve": id("Model curve id"), "reverse": {"type": "boolean", "description": "Run the curve the other way"}})), &["model_curve"]),
    ]
}

/// Convert the point lists of the model curve tools to mm (`curves`,
/// `through_points`, `control_points`).
pub(crate) fn normalize(obj: &mut Map<String, Value>) -> Result<(), String> {
    for key in ["through_points", "control_points"] {
        if let Some(Value::Array(pts)) = obj.get(key).cloned() {
            let conv = pts
                .iter()
                .map(|p| parse_point(p, key))
                .collect::<Result<Vec<_>, _>>()?;
            obj.insert(key.into(), Value::Array(conv));
        }
    }
    if let Some(Value::Array(curves)) = obj.get("curves").cloned() {
        let mut conv = Vec::new();
        for c in curves {
            let Value::Object(mut c) = c else {
                return Err("each curve must be an object {start, end, mid?}".into());
            };
            for f in ["start", "end", "mid"] {
                if let Some(v) = c.get(f).cloned() {
                    c.insert(f.into(), parse_point(&v, f)?);
                }
            }
            conv.push(Value::Object(c));
        }
        obj.insert("curves".into(), Value::Array(conv));
    }
    Ok(())
}

/// Summary fields of a model curve: its curves as stored, length, whether
/// it is closed.
pub(crate) fn summary(m: &ModelCurve, out: &mut Map<String, Value>) {
    out.insert("curves".into(), json!(m.curves()));
    out.insert("length_mm".into(), json!(m.length()));
    out.insert("closed".into(), json!(m.is_closed()));
}

#[cfg(test)]
mod tests {
    use crate::normalize;
    use serde_json::json;

    #[test]
    fn curve_points_take_units() {
        let n = normalize(&json!({
            "curves": [{"start": [0, 0], "mid": ["1m", "1m", 0], "end": ["2m", 0, "10cm"]}],
            "through_points": [["1m", 0, 0], [0, "2m", 0]]
        }))
        .unwrap();
        assert_eq!(n["curves"][0]["mid"]["x"], json!(1000.0));
        assert_eq!(n["curves"][0]["end"]["z"], json!(100.0));
        assert_eq!(n["through_points"][1]["y"], json!(2000.0));
        assert!(normalize(&json!({"curves": [3]})).is_err());
        assert!(crate::list()
            .iter()
            .any(|t| t["name"] == "create_model_curve"));
    }
}
