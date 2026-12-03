//! Roofs, ceilings and floor slopes at the tool edge (ADR 0015 §4): slopes
//! arrive in degrees, as a ratio `"1:2"` (rise : run) or a grade `"50%"`,
//! and leave in radians; nested lengths and points are converted too.

use super::{parse_length, parse_point};
use ferro_core::Angle;
use serde_json::{json, Map, Value};

/// A slope in user units → radians: a number is degrees; text is degrees
/// with a unit (`"30°"`), a ratio `"rise:run"` or a grade `"p%"`.
pub(crate) fn slope_radians(v: &Value, field: &str) -> Result<f64, String> {
    match v {
        Value::Number(n) => n
            .as_f64()
            .map(|d| Angle::from_deg(d).rad())
            .ok_or(format!("{field} must be a number")),
        Value::String(s) => {
            let s = s.trim();
            let num = |t: &str| {
                t.trim()
                    .parse::<f64>()
                    .ok()
                    .filter(|x| x.is_finite())
                    .ok_or(format!("cannot read {field} {s:?}"))
            };
            if let Some((rise, run)) = s.split_once(':') {
                let (rise, run) = (num(rise)?, num(run)?);
                if run <= 0.0 {
                    return Err(format!("{field} {s:?}: the run must be positive"));
                }
                Ok((rise / run).atan())
            } else if let Some(p) = s.strip_suffix('%') {
                Ok((num(p)? / 100.0).atan())
            } else {
                Angle::parse(s)
                    .map(|a| a.rad())
                    .ok_or(format!("cannot read {field} {s:?}"))
            }
        }
        _ => Err(format!("{field} must be degrees, \"rise:run\" or \"p%\"")),
    }
}

/// Converts the envelope arguments of `obj` in place: `cut_off` (`null`
/// kept), `slope` (an angle, or `{edge, angle}`) and `profile` points.
/// Roof `edges` are converted by [`roof_edges_to_core`].
pub(crate) fn normalize(obj: &mut Map<String, Value>) -> Result<(), String> {
    if let Some(v) = obj.get("cut_off").cloned().filter(|v| !v.is_null()) {
        obj.insert("cut_off".into(), json!(parse_length(&v, "cut_off")?));
    }
    match obj.get("slope").cloned() {
        Some(Value::Object(mut s)) => {
            if let Some(a) = s.get("angle").cloned() {
                s.insert("angle".into(), json!(slope_radians(&a, "slope.angle")?));
            }
            obj.insert("slope".into(), Value::Object(s));
        }
        Some(v @ (Value::Number(_) | Value::String(_))) => {
            obj.insert("slope".into(), json!(slope_radians(&v, "slope")?));
        }
        _ => {}
    }
    if let Some(Value::Array(pts)) = obj.get("profile").cloned() {
        let conv = pts
            .iter()
            .map(|p| parse_point(p, "profile"))
            .collect::<Result<Vec<_>, _>>()?;
        obj.insert("profile".into(), Value::Array(conv));
    }
    Ok(())
}

/// Converts the roof edge settings of `create_roof` / `set_roof` in place:
/// `edges[].slope` and `edges[].overhang`. Other tools' `edges` are edge
/// ids and are not touched.
pub(crate) fn roof_edges_to_core(obj: &mut Value) -> Result<(), String> {
    if let Some(Value::Array(edges)) = obj.get("edges").cloned() {
        let mut out = Vec::with_capacity(edges.len());
        for e in edges {
            let Value::Object(mut e) = e else {
                return Err("each edge must be an object".into());
            };
            if let Some(v) = e.get("slope").cloned() {
                e.insert("slope".into(), json!(slope_radians(&v, "edges.slope")?));
            }
            if let Some(v) = e.get("overhang").cloned() {
                e.insert(
                    "overhang".into(),
                    json!(parse_length(&v, "edges.overhang")?),
                );
            }
            out.push(Value::Object(e));
        }
        obj["edges"] = Value::Array(out);
    }
    Ok(())
}

/// Schema of a slope angle in user units.
pub(crate) fn slope() -> Value {
    json!({"type": ["number", "string"], "description": "Slope: degrees (30, \"30°\"), a ratio \"rise:run\" (\"1:2\") or a grade (\"50%\")."})
}

/// Schema of a floor / ceiling slope (Revit slope arrow on an edge).
pub(crate) fn edge_slope() -> Value {
    json!({"type": ["object", "null"], "description": "The surface rises from outline edge `edge` (edge i runs from point i to the next; it stays at the element's height) at `angle`, into the outline; negative falls. null = flat.",
           "properties": {"edge": {"type": "integer", "minimum": 0}, "angle": slope()}, "required": ["edge", "angle"]})
}

/// Schema of the per-edge settings of a roof footprint.
pub(crate) fn roof_edges() -> Value {
    json!({"type": "array", "description": "One entry per footprint edge (edge i runs from point i to the next). Omitted fields take the call's slope / overhang.",
           "items": {"type": "object", "properties": {
               "defines_slope": {"type": "boolean", "description": "true (default) = a roof plane rises from this edge; false = a vertical gable end"},
               "slope": slope(),
               "overhang": {"type": ["number", "string"], "description": "How far the roof reaches past the edge (length, not negative)"}}}})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slopes_read_degrees_ratios_and_grades() {
        let r = |v: Value| slope_radians(&v, "slope");
        let close = |a: f64, b: f64| (a - b).abs() < 1e-12;
        assert!(close(r(json!(30)).unwrap(), 30f64.to_radians()));
        assert!(close(r(json!("30°")).unwrap(), 30f64.to_radians()));
        assert!(close(r(json!("1:2")).unwrap(), 0.5f64.atan()));
        assert!(close(r(json!("50%")).unwrap(), 0.5f64.atan()));
        assert!(r(json!("1:0")).is_err());
        assert!(r(json!("steep")).is_err());
        assert!(r(json!(true)).is_err());
    }

    #[test]
    fn nested_slopes_edges_and_profiles_convert() {
        let mut o = json!({"slope": {"edge": 1, "angle": 45},
                           "edges": [{"slope": "1:1", "overhang": "0.6m"}, {"defines_slope": false}],
                           "profile": [[0, 0, 0], ["1m", 0, "2m"]]})
        .as_object()
        .cloned()
        .unwrap_or_default();
        normalize(&mut o).unwrap();
        let mut o = Value::Object(o);
        roof_edges_to_core(&mut o).unwrap();
        let q = std::f64::consts::FRAC_PI_4;
        assert!((o["slope"]["angle"].as_f64().unwrap() - q).abs() < 1e-12);
        assert!((o["edges"][0]["slope"].as_f64().unwrap() - q).abs() < 1e-12);
        assert_eq!(o["edges"][0]["overhang"], json!(600.0));
        assert_eq!(o["profile"][1], json!({"x": 1000.0, "y": 0.0, "z": 2000.0}));
        assert!(roof_edges_to_core(&mut json!({"edges": [3]})).is_err());
        // Edge ids of other tools are not roof edges.
        let mut ids = json!({"edges": [3, 4]})
            .as_object()
            .cloned()
            .unwrap_or_default();
        normalize(&mut ids).unwrap();
        assert_eq!(ids["edges"], json!([3, 4]));
    }
}
