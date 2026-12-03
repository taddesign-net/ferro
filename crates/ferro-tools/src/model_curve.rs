//! Model curve tools (ADR 0014 §7, M7-7.11.6, M7-7.11.7):
//! `create_model_curve`, `set_model_curve`, the ten curve edit tools, the
//! unit conversion of their arguments, and the summary fields of a model
//! curve.

use ferro_core::geom::CurveChain;
use ferro_core::model::ModelCurve;
use ferro_core::ops::curve_commands::CurvePoints;
use ferro_core::ops::{CommandError, Failure};
use serde_json::{json, Map, Value};

use crate::{id, ids, length, parse_length, parse_point, point, tool};

fn points(desc: &str) -> Value {
    json!({"type": "array", "items": point("Point"), "description": desc})
}

/// The `curves` argument: lines and arcs by their points, end to end.
pub(crate) fn curves_prop() -> Value {
    json!({"type": "array", "description": "Exact curves end to end (each end within 0.01 mm of the next start): a line {start, end} or the arc {start, mid, end} through mid.",
        "items": {"type": "object", "properties": {"start": point("Start"), "end": point("End"), "mid": point("A point on the arc (omit for a line)")}, "required": ["start", "end"]}})
}

/// The chain arguments shared by both tools.
fn chain_props(mut extra: Value) -> Value {
    let common = json!({
        "curves": curves_prop(),
        "through_points": points("Points the curve passes through (interpolated, Rhino InterpCrv)"),
        "control_points": points("Control points (Rhino Curve)"),
        "degree": {"type": "integer", "minimum": 1, "maximum": 11, "description": "Degree for through_points / control_points, default 3. Degree 1 is the polyline through the points; degree 2 and up give one NURBS curve (lowered to fit when there are few points)."},
        "closed": {"type": "boolean", "description": "through_points / control_points: close the curve back to the first point (a closed control-point NURBS curve is periodic)"}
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
        tool("create_model_curve", "Create a model curve (Revit model line, category model_lines): visible 3D curve geometry, open or closed, planar or not, that can drive a wall's location (create_relationship kind drive). Give exactly one of `curves`, `through_points` or `control_points`. Points are 3D (z kept). `host`: the Form being edited when the curve is drawn in it (deleted with that Form). Returns {element, length_mm}. Fails with ferro.model.invalid_curve_input, ferro.geom.loop_not_connected (a gap in `curves`), ferro.geom.short_curve, ferro.geom.degenerate (also two consecutive points within 0.01 mm) or ferro.geom.invalid_nurbs.",
            chain_props(json!({"level": id("Home level id"), "host": id("Form id the curve is drawn in"), "name": {"type": "string"}})), &[]),
        tool("set_model_curve", "Replace a model curve's shape (as create_model_curve: exactly one of `curves`, `through_points`, `control_points`) and / or `reverse` its direction. Walls it drives follow in the same step. Returns {element, length_mm}.",
            chain_props(json!({"model_curve": id("Model curve id"), "reverse": {"type": "boolean", "description": "Run the curve the other way"}})), &["model_curve"]),
        tool("split_curves", "Split model curves (Rhino Split / Explode): at `params` (fractions of each curve's length, 0..1 exclusive), at the points of the curve nearest `points`, or where the model curves `cutters` meet them; with none of these, a chain is split into its separate curves. Each curve keeps its first piece; the other pieces are new model curves. Returns {elements}.",
            json!({"curves": ids("Model curve ids"), "params": {"type": "array", "items": {"type": "number"}, "description": "Fractions of the length, e.g. [0.5]"}, "points": {"type": "array", "items": point("Split point")}, "cutters": ids("Model curves that cut")}), &["curves"]),
        tool("trim_curves", "Trim model curves (Rhino Trim): for each pick, remove the part of its curve nearest the pick point, the parts being bounded by where the `cutters` (model curves) meet it. A curve left with nothing is deleted. Returns {elements, deleted}. Fails with ferro.geom.no_intersection when no cutter meets the curve.",
            json!({"picks": {"type": "array", "items": {"type": "object", "properties": {"curve": id("Model curve id"), "point": point("A point on the part to remove")}, "required": ["curve", "point"]}}, "cutters": ids("Model curves that cut")}), &["picks", "cutters"]),
        tool("extend_curves", "Extend model curves at `curve_end` (start or end; Rhino Extend): by `length`, or to the first of the model curves `boundaries` the extension meets. style: line (along the end tangent), arc (along the end curvature) or smooth (the curve's own continuation, default). An extension under 0.5 mm fails with ferro.geom.short_curve. Returns {elements}.",
            json!({"curves": ids("Model curve ids"), "curve_end": {"type": "string", "enum": ["start", "end"]}, "length": length(), "boundaries": ids("Model curves to extend to"), "style": {"type": "string", "enum": ["line", "arc", "smooth"]}}), &["curves", "curve_end"]),
        tool("merge_curves", "Combine touching model curves into chains (Rhino Join): ends within 0.01 mm are connected, curves reversed as needed. Each chain keeps the first of its curves; the others are deleted. Returns {elements, deleted}.",
            json!({"curves": ids("Model curve ids")}), &["curves"]),
        tool("fillet_curves", "Fillet model curves (Rhino Fillet / FilletCorners): two curves are trimmed (lines extended if needed) and connected by an arc of `radius` at the corner nearest the `picks` (one point per curve, default each curve's middle); one curve gets every sharp corner filleted. radius 0 trims them to meet. join: true makes one curve. Returns {elements, deleted}. Fails with ferro.geom.fillet_too_large, ferro.geom.no_intersection or ferro.geom.not_planar.",
            json!({"curves": ids("One or two model curve ids"), "radius": length(), "picks": {"type": "array", "items": point("Pick"), "maxItems": 2}, "plane": {"type": "object", "properties": {"point": point("Point"), "normal": point("Normal")}, "description": "Fillet plane (default: the curves' plane)"}, "join": {"type": "boolean"}}), &["curves", "radius"]),
        tool("chamfer_curves", "Chamfer model curves (Rhino Chamfer): as fillet_curves with a straight cut `distance` along the first curve and `second_distance` (default the same) along the second from their corner; one curve gets every sharp corner chamfered. Returns {elements, deleted}.",
            json!({"curves": ids("One or two model curve ids"), "distance": length(), "second_distance": length(), "picks": {"type": "array", "items": point("Pick"), "maxItems": 2}, "join": {"type": "boolean"}}), &["curves", "distance"]),
        tool("blend_curves", "Add a smooth blend curve (Rhino BlendCrv) from one model curve end to another, tangent (g1) or tangent and curvature continuous (g2, default). bulges [a, b] (default [1, 1]) stretch it along each end tangent. Returns {element, length_mm}.",
            json!({"first": {"type": "object", "properties": {"curve": id("Model curve id"), "end": {"type": "string", "enum": ["start", "end"]}}, "required": ["curve", "end"]}, "second": {"type": "object", "properties": {"curve": id("Model curve id"), "end": {"type": "string", "enum": ["start", "end"]}}, "required": ["curve", "end"]}, "continuity": {"type": "string", "enum": ["g1", "g2"]}, "bulges": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}}), &["first", "second"]),
        tool("offset_curves", "Offset model curves on a plane (Rhino OffsetCrv) into new model curves: `distance` positive to the left looking along the curve with the plane normal up (default plane: the curve's own, normal towards +Z; a straight curve uses the horizontal plane). both_sides offsets to both sides, cap closes an open curve's two offsets into one loop. corners: sharp (default), round or chamfer. Returns {elements}. Fails with ferro.geom.offset_too_large or ferro.geom.not_planar.",
            json!({"curves": ids("Model curve ids"), "distance": length(), "plane": {"type": "object", "properties": {"point": point("Point"), "normal": point("Normal")}}, "both_sides": {"type": "boolean"}, "cap": {"type": "boolean"}, "corners": {"type": "string", "enum": ["sharp", "round", "chamfer"]}, "fit_tol": length()}), &["curves", "distance"]),
        tool("rebuild_curves", "Rebuild model curves (Rhino Rebuild): each curve becomes a NURBS curve of `degree` (default 3) with `point_count` control points, ends kept; or simplify: true turns curves within fit_tol (default 0.01 mm) of a line or arc into that exact line or arc. Returns {elements, deviation_mm}.",
            json!({"curves": ids("Model curve ids"), "point_count": {"type": "integer", "minimum": 2}, "degree": {"type": "integer", "minimum": 1, "maximum": 11}, "simplify": {"type": "boolean"}, "fit_tol": length()}), &["curves"]),
        tool("divide_curves", "Divide model curves (Rhino Divide / DivideByLength) into `count` equal parts or every `length` from the start. Returns {points} (one list per curve, for snapping or arrays); split: true also splits the curves there (then also {elements}).",
            json!({"curves": ids("Model curve ids"), "count": {"type": "integer", "minimum": 1}, "length": length(), "split": {"type": "boolean"}}), &["curves"]),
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
    for key in ["length", "second_distance", "fit_tol"] {
        if let Some(v) = obj.get(key).cloned() {
            obj.insert(key.into(), json!(parse_length(&v, key)?));
        }
    }
    if let Some(Value::Array(picks)) = obj.get("picks").cloned() {
        let mut conv = Vec::new();
        for p in picks {
            conv.push(match p {
                Value::Object(mut o) => {
                    if let Some(v) = o.get("point").cloned() {
                        o.insert("point".into(), parse_point(&v, "point")?);
                    }
                    Value::Object(o)
                }
                other => parse_point(&other, "picks")?,
            });
        }
        obj.insert("picks".into(), Value::Array(conv));
    }
    if let Some(Value::Array(curves)) = obj.get("curves").cloned() {
        if curves.iter().all(Value::is_number) {
            return Ok(());
        }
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

/// `imprint_face` `curves` given as `{start, end, mid?}` (mm) become the
/// exact `CurveChain` the command reads; a chain already in core form
/// passes through.
///
/// # Errors
/// The failure of the bad curve or gap: `ferro.geom.short_curve`,
/// `ferro.geom.degenerate`, `ferro.geom.loop_not_connected`.
pub(crate) fn imprint_curves(args: &mut Value) -> Result<(), Failure> {
    let Some(Value::Array(given)) = args.get("curves").cloned() else {
        return Ok(());
    };
    let bad = |m: String| Failure::error("ferro.model.invalid_curve_input", m, Vec::new());
    let mut curves = Vec::new();
    for c in given {
        let p: CurvePoints = serde_json::from_value(c)
            .map_err(|e| bad(format!("each curve must be {{start, end, mid?}}: {e}")))?;
        curves.push(p.curve().map_err(|e| failure(&e))?);
    }
    let chain = CurveChain::from_curves(curves).map_err(|e| failure(&CommandError::from(e)))?;
    let wire = serde_json::to_value(chain).map_err(|e| bad(e.to_string()))?;
    args["curves"] = wire;
    Ok(())
}

fn failure(e: &CommandError) -> Failure {
    Failure::error(&e.code, e.message.clone(), e.elements.clone())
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
        assert!(normalize(&json!({"curves": ["x"]})).is_err());
        assert!(crate::list()
            .iter()
            .any(|t| t["name"] == "create_model_curve"));
    }
    #[test]
    fn curve_edit_tools_take_units() {
        let n = normalize(&json!({
            "curves": [3, 4], "length": "1m", "second_distance": "20cm", "fit_tol": "0.1mm",
            "picks": [["1m", 0, 0], {"curve": 3, "point": ["2m", "1m"]}]
        }))
        .unwrap();
        assert_eq!(n["curves"], json!([3, 4]));
        assert_eq!(n["length"], json!(1000.0));
        assert_eq!(n["second_distance"], json!(200.0));
        assert_eq!(n["picks"][0]["x"], json!(1000.0));
        assert_eq!(n["picks"][1]["point"]["y"], json!(1000.0));
        for name in [
            "split_curves",
            "trim_curves",
            "extend_curves",
            "merge_curves",
            "fillet_curves",
            "chamfer_curves",
            "blend_curves",
            "offset_curves",
            "rebuild_curves",
            "divide_curves",
        ] {
            assert!(crate::list().iter().any(|t| t["name"] == name), "{name}");
        }
    }
}
