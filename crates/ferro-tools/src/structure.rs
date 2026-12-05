//! Structure and datum tools (ADR 0015 §5, WP4): columns, beams,
//! foundations, their types, grids and reference planes. Tool schemas, the unit conversion of
//! their nested fields (profile sizes, extents, half sizes, `rotation` in
//! degrees) and their summary fields.

use ferro_core::model::bim::WallTop;
use ferro_core::model::ElementBody;
use ferro_core::{Angle, Document, Element};
use serde_json::{json, Map, Value};

use crate::{length, point, tool};

fn id(desc: &str) -> Value {
    json!({"type": "integer", "description": desc})
}

fn profile() -> Value {
    json!({"type": "object", "description": "Section shape (lengths in mm or with units): {shape: \"rectangle\", w, d} | {shape: \"circle\", d} | {shape: \"i\", h, b, tw, tf} (I / H) | {shape: \"l\" | \"t\" | \"c\" | \"box\", h, b, t} | {shape: \"pipe\", d, t} | {shape: \"custom\", outer: [[u, v], ...], holes: [[[u, v], ...]]}. u runs across (width b / w), v up (depth h / d), centred.",
        "properties": {"shape": {"type": "string", "enum": ["rectangle", "circle", "i", "l", "t", "c", "box", "pipe", "custom"]},
            "w": length(), "d": length(), "h": length(), "b": length(), "tw": length(), "tf": length(), "t": length(),
            "outer": {"type": "array", "items": point("Outline vertex")}, "holes": {"type": "array", "items": {"type": "array", "items": point("Hole vertex")}}},
        "required": ["shape"]})
}

fn angle(desc: &str) -> Value {
    json!({"type": ["number", "string"], "description": format!("{desc}, degrees (number) or text with a unit (\"0.5rad\")")})
}

fn z_just() -> Value {
    json!({"type": "string", "enum": ["top", "center", "bottom"], "description": "Where the section sits on the curve vertically (default top: the beam hangs below)"})
}

fn y_just() -> Value {
    json!({"type": "string", "enum": ["left", "center", "right"], "description": "Where the section sits across the curve, looking from start to end (default center)"})
}

fn extent() -> Value {
    json!({"type": "object", "description": "Vertical extent: elevations bottom..top (lengths)", "properties": {"bottom": length(), "top": length()}, "required": ["bottom", "top"]})
}

fn half_size() -> Value {
    json!({"type": "object", "description": "Half sizes of the drawn rectangle along the plane's x and y (the plane itself is infinite)", "properties": {"u": length(), "v": length()}, "required": ["u", "v"]})
}

/// Tool definitions for columns, beams, foundations, grids and reference
/// planes.
pub fn tools() -> Vec<Value> {
    let column_category = json!({"type": "string", "enum": ["columns", "structural_columns"], "description": "Architectural (default) or structural column"});
    let kind = json!({"type": "string", "enum": ["isolated", "wall", "slab"], "description": "isolated: pad footing (Revit isolated foundation); wall: strip footing under a wall; slab: foundation slab / raft"});
    let layers = json!({"type": "array", "description": "Slab layers, top to bottom", "items": {"type": "object", "properties": {"function": {"type": "string", "enum": ["structure", "substrate", "insulation", "finish", "membrane"]}, "thickness": length(), "material": id("Material id")}, "required": ["function", "thickness"]}});
    let outline =
        json!({"type": "array", "items": point("Outline vertex (z ignored)"), "minItems": 3});
    let holes = json!({"type": "array", "items": {"type": "array", "items": point("Hole vertex")}});
    vec![
        tool("create_foundation_type", "Create a foundation type (category structural_foundation) of `kind`. isolated: `profile` (the pad in plan, default 1.5 x 1.5 m rectangle) and `thickness` (default 500 mm). wall: `thickness` (default 300) and either `width` (bearing footing centred under the wall, default 900) or `heel` / `toe` (retaining footing reaching heel beyond the wall's interior face and toe beyond its exterior face). slab: `layers`, else one layer of `thickness` (default 300). Fails with ferro.foundation.zero_size (a size under 0.5 mm), ferro.floor.thin (slab layers), ferro.foundation.invalid_input (a size of another kind), ferro.model.duplicate_name. Returns {element}.",
            json!({"name": {"type": "string"}, "kind": kind.clone(), "profile": profile(), "thickness": length(), "width": length(), "heel": length(), "toe": length(), "layers": layers.clone(), "material": id("Optional material id")}), &["name", "kind"]),
        tool("set_foundation_type", "Edit a foundation type in place (Revit Edit Type): same id, uid and kind; its foundations regenerate. Omitted fields keep their value; `width` makes a wall footing bearing, `heel` / `toe` retaining. Returns {element, instances}.",
            json!({"foundation_type": id("Foundation type id"), "name": {"type": "string"}, "profile": profile(), "thickness": length(), "width": length(), "heel": length(), "toe": length(), "layers": layers, "material": id("Material id")}), &["foundation_type"]),
        tool("create_foundation", "Create a foundation (category structural_foundation; IFC IfcFooting / IfcSlab BASESLAB). Its kind is its foundation_type's, else `kind` (a default type is made on demand). isolated: `location` (plan point) and `rotation` (degrees); top at level + offset, hanging down by the type thickness. wall: `wall` (the host: it follows the wall and is deleted with it); top at the wall's base + offset. slab: `outline` (+ `holes`); top at level + offset. Fails with ferro.foundation.invalid_input (no kind, or inputs of another kind), ferro.foundation.no_host (`wall` is not a wall), ferro.model.wrong_type. Returns {element}.",
            json!({"kind": kind, "foundation_type": id("Foundation type id"), "location": point("Pad centre in plan"), "rotation": angle("Pad rotation about Z"), "wall": id("Host wall id"),
                "outline": outline.clone(), "holes": holes.clone(), "level": id("Level id"), "offset": length(), "name": {"type": "string"}}), &[]),
        tool("set_foundation", "Change a foundation; omitted fields keep their value: location / rotation (isolated), wall (wall foundation: move it to another wall), outline / holes (slab), offset. Swap its type with set_element_type (same kind). Moving a pinned foundation is refused (ferro.model.pinned). `level` moves it to another level with its offsets kept (Revit Base Constraint); a wall foundation takes its level from its wall (ferro.model.level_from_host).",
            json!({"foundation": id("Foundation id"), "level": crate::set_level(), "location": point("Pad centre in plan"), "rotation": angle("Pad rotation about Z"), "wall": id("Host wall id"), "outline": outline, "holes": holes, "offset": length()}), &["foundation"]),
        tool("create_column_type", "Create a column type (Revit column family type): a section `profile` and an optional `material`, for `columns` (default) or `structural_columns`. Names are unique per category. Fails with ferro.geom.degenerate (a size under 0.5 mm, e.g. a zero flange), ferro.geom.invalid_profile (walls that leave no web or opening), ferro.model.duplicate_name. Returns {element}.",
            json!({"name": {"type": "string"}, "profile": profile(), "category": column_category.clone(), "material": id("Optional material id")}), &["name", "profile"]),
        tool("set_column_type", "Edit a column type in place (Revit Edit Type): same id and uid, its columns regenerate (one undo step). Omitted fields keep their value. Returns {element, instances}.",
            json!({"column_type": id("Column type id"), "name": {"type": "string"}, "profile": profile(), "material": id("Material id")}), &["column_type"]),
        tool("create_column", "Create a column at `location` (plan point; z ignored): the base sits at the level + base_offset; top at top_level (+ top_offset), else height (default 3 m). category `structural_columns` makes a load-bearing column, which may be slanted with `slant_top` (plan position of the top; at least 30° from horizontal). `rotation` turns the section about Z (degrees). Without column_type a 400 × 400 mm type is used. Fails with ferro.column.no_height, ferro.column.slant_too_flat, ferro.model.invalid_category. Returns {element}.",
            json!({"location": point("Base point in plan"), "level": id("Base level id"), "category": column_category, "column_type": id("Column type id of the same category"),
                "rotation": angle("Section rotation about Z"), "base_offset": length(), "height": length(), "top_level": id("Level the top is attached to"), "top_offset": length(),
                "slant_top": point("Plan position of a slanted structural column's top"), "name": {"type": "string"}}), &["location"]),
        tool("set_column", "Change a column; omitted fields keep their value. `height` makes the top unconnected, `top_level` attaches it; `slant_top` slants a structural column, `vertical: true` straightens it. Moving location / slant_top is refused on a pinned column (ferro.model.pinned). `level` moves it to another level with its offsets kept (Revit Base Constraint).",
            json!({"column": id("Column id"), "level": crate::set_level(), "location": point("Base point in plan"), "rotation": angle("Section rotation about Z"), "base_offset": length(), "height": length(),
                "top_level": id("Level the top is attached to"), "top_offset": length(), "slant_top": point("Plan position of the top"), "vertical": {"type": "boolean"}}), &["column"]),
        tool("create_beam_type", "Create a beam type (category structural_framing): a section `profile` and an optional `material`. Fails like create_column_type. Returns {element}.",
            json!({"name": {"type": "string"}, "profile": profile(), "material": id("Optional material id")}), &["name", "profile"]),
        tool("set_beam_type", "Edit a beam type in place: same id and uid, its beams regenerate. Omitted fields keep their value. Returns {element, instances}.",
            json!({"beam_type": id("Beam type id"), "name": {"type": "string"}, "profile": profile(), "material": id("Material id")}), &["beam_type"]),
        tool("create_beam", "Create a beam (structural framing) from start to end, or along the arc through `mid`. Point z is measured from `level`, so two 3D points give a sloped beam. The section stays upright and hangs below the curve (z_justification top) centred on it; `rotation` rolls it (degrees). Without beam_type a 300 × 600 mm type is used. Connect its ends to columns with create_relationship {kind: connect}. Fails with ferro.beam.too_short, ferro.beam.curve_unsupported (vertical: use a structural column). Returns {element}.",
            json!({"start": point("Start"), "end": point("End"), "mid": point("A point on the arc"), "level": id("Reference level id"), "beam_type": id("Beam type id"),
                "usage": {"type": "string", "enum": ["beam"]}, "z_justification": z_just(), "y_justification": y_just(), "rotation": angle("Section roll about the curve"), "name": {"type": "string"}}), &["start", "end"]),
        tool("set_beam", "Change a beam; omitted fields keep their value. New start / end replace the curve's ends (an arc needs `mid` or `straight: true`); `mid` makes it an arc. Moving it is refused on a pinned beam. `level` moves it to another level with its offsets kept (Revit Base Constraint).",
            json!({"beam": id("Beam id"), "level": crate::set_level(), "start": point("Start"), "end": point("End"), "mid": point("A point on the arc"), "straight": {"type": "boolean"},
                "usage": {"type": "string", "enum": ["beam"]}, "z_justification": z_just(), "y_justification": y_just(), "rotation": angle("Section roll about the curve")}), &["beam"]),
        tool("create_grid", "Create a grid (datum) in plan, z ignored: a line start → end, an arc through `mid`, or a multi-segment grid through `points`. Without `name` it continues the last grid's sequence (1, 2, 3 or A, B, C). Without `extent` it spans every level. Fails with ferro.grid.too_short, ferro.grid.name_taken. Returns {element, name}.",
            json!({"start": point("Start"), "end": point("End"), "mid": point("A point on the arc"), "points": {"type": "array", "items": point("Vertex"), "minItems": 2}, "name": {"type": "string"}, "extent": extent()}), &[]),
        tool("set_grid", "Change a grid: rename (unique), new start / end (+ mid) or points (refused when pinned), extent, or clear_extent: true to span every level again.",
            json!({"grid": id("Grid id"), "name": {"type": "string"}, "start": point("Start"), "end": point("End"), "mid": point("A point on the arc"),
                "points": {"type": "array", "items": point("Vertex"), "minItems": 2}, "extent": extent(), "clear_extent": {"type": "boolean"}}), &["grid"]),
        tool("create_reference_plane", "Create a reference plane (datum, any orientation): `origin` + `normal` (+ in-plane `x_dir`), or three `points` (x along the first two, through the third). Names are unique. Not exported to IFC. Fails with ferro.reference_plane.degenerate (points on one line, zero normal). Returns {element}.",
            json!({"origin": point("A point on the plane"), "normal": point("Normal direction"), "x_dir": point("In-plane x direction"), "points": {"type": "array", "items": point("Point"), "minItems": 3, "maxItems": 3},
                "half_size": half_size(), "name": {"type": "string"}}), &[]),
        tool("create_reference_line", "Create a reference line (a guide line, like SketchUp's Tape Measure guide): an infinite line through `origin` along `direction`, or through two `points`. Used for alignment and snapping; category reference_planes, no body, not exported to IFC; move and erase it like any element. Fails with ferro.geom.degenerate (zero direction, coincident points), ferro.model.invalid_location (neither or both forms), ferro.model.out_of_extent (beyond 10 km). Returns {element}.",
            json!({"origin": point("A point on the line"), "direction": point("Direction (any length, not zero)"), "points": {"type": "array", "items": point("Point"), "minItems": 2, "maxItems": 2}, "name": {"type": "string"}}), &[]),
        tool("create_reference_point", "Create a reference point (a guide point) at `point`, for alignment and snapping. Category reference_planes, no body, not exported to IFC; move and erase it like any element. Fails with ferro.model.out_of_extent (beyond 10 km). Returns {element}.",
            json!({"point": point("Location"), "name": {"type": "string"}}), &["point"]),
        tool("set_reference_plane", "Change a reference plane: name, origin, normal, x_dir, half_size. Moving or turning it is refused when pinned.",
            json!({"reference_plane": id("Reference plane id"), "name": {"type": "string"}, "origin": point("A point on the plane"), "normal": point("Normal direction"), "x_dir": point("In-plane x direction"), "half_size": half_size()}), &["reference_plane"]),
    ]
}

/// Convert the nested user units of these tools: profile sizes and custom
/// outlines, `extent`, `half_size`, `location` / `slant_top` / `x_dir`
/// points (`rotation` goes through the shared angle conversion).
pub(crate) fn normalize(obj: &mut Map<String, Value>) -> Result<(), String> {
    for f in ["location", "slant_top", "x_dir"] {
        if let Some(v) = obj.get(f).cloned() {
            obj.insert(f.into(), crate::parse_point(&v, f)?);
        }
    }
    for f in ["heel", "toe"] {
        if let Some(v) = obj.get(f).cloned() {
            obj.insert(f.into(), json!(crate::parse_length(&v, f)?));
        }
    }
    if let Some(Value::Array(pts)) = obj.get("outline").cloned() {
        let conv = pts
            .iter()
            .map(|p| crate::parse_point(p, "outline"))
            .collect::<Result<Vec<_>, _>>()?;
        obj.insert("outline".into(), Value::Array(conv));
    }
    // `rotation` (degrees → radians) is converted by the shared angle
    // loop in `normalize`.
    for (key, fields) in [
        ("profile", &["w", "d", "h", "b", "tw", "tf", "t"][..]),
        ("extent", &["bottom", "top"][..]),
        ("half_size", &["u", "v"][..]),
    ] {
        let Some(Value::Object(mut inner)) = obj.get(key).cloned() else {
            continue;
        };
        for f in fields {
            if let Some(v) = inner.get(*f).cloned() {
                inner.insert((*f).into(), json!(crate::parse_length(&v, f)?));
            }
        }
        if key == "profile" {
            let pt2 = |p: &Value| -> Result<Value, String> {
                let q = crate::parse_point(p, "profile")?;
                Ok(json!({"x": q["x"], "y": q["y"]}))
            };
            if let Some(Value::Array(pts)) = inner.get("outer").cloned() {
                let conv = pts.iter().map(pt2).collect::<Result<Vec<_>, _>>()?;
                inner.insert("outer".into(), Value::Array(conv));
            }
            if let Some(Value::Array(holes)) = inner.get("holes").cloned() {
                let mut conv = Vec::new();
                for h in holes {
                    let Value::Array(pts) = h else {
                        return Err("profile holes must be lists of points".into());
                    };
                    conv.push(Value::Array(pts.iter().map(pt2).collect::<Result<_, _>>()?));
                }
                inner.insert("holes".into(), Value::Array(conv));
            }
        }
        obj.insert(key.into(), Value::Object(inner));
    }
    Ok(())
}

fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

fn top_json(t: &WallTop) -> Value {
    json!(t)
}

/// Summary fields of a column, beam, foundation, their types, a grid or a
/// reference plane (lengths in mm, angles in degrees). Other bodies add
/// nothing.
pub(crate) fn summarize(doc: &Document, e: &Element, m: &mut Map<String, Value>) {
    match &e.body {
        ElementBody::FoundationType(t) => {
            m.insert("kind".into(), json!(t.kind));
            if let Some(p) = &t.profile {
                m.insert("profile".into(), json!(p));
            }
            m.insert("thickness_mm".into(), json!(t.depth()));
            if t.kind == ferro_core::model::FoundationKind::Wall {
                match t.width {
                    Some(w) => m.insert("width_mm".into(), json!(w.mm())),
                    None => {
                        m.insert("heel_mm".into(), json!(t.heel.mm()));
                        m.insert("toe_mm".into(), json!(t.toe.mm()))
                    }
                };
            }
            if let Some(s) = &t.structure {
                m.insert("layers".into(), json!(s.layers));
            }
            m.insert("material".into(), json!(t.material));
        }
        ElementBody::Foundation(f) => {
            m.insert("type".into(), json!(e.type_id));
            m.insert("kind".into(), json!(f.kind));
            m.insert("offset_mm".into(), json!(f.offset.mm()));
            match f.kind {
                ferro_core::model::FoundationKind::Isolated => {
                    m.insert("location_mm".into(), json!([f.location.x, f.location.y]));
                    m.insert("rotation_deg".into(), json!(round(f.rotation.deg())));
                }
                ferro_core::model::FoundationKind::Wall => {
                    m.insert("wall".into(), json!(e.host_id));
                }
                ferro_core::model::FoundationKind::Slab => {
                    m.insert("outline".into(), json!(f.outline));
                    m.insert("holes".into(), json!(f.holes));
                }
            }
        }
        ElementBody::ColumnType(t) => {
            m.insert("profile".into(), json!(t.profile));
            m.insert("material".into(), json!(t.material));
        }
        ElementBody::BeamType(t) => {
            m.insert("profile".into(), json!(t.profile));
            m.insert("material".into(), json!(t.material));
        }
        ElementBody::Column(c) => {
            m.insert("type".into(), json!(e.type_id));
            m.insert("location_mm".into(), json!([c.location.x, c.location.y]));
            m.insert("rotation_deg".into(), json!(round(c.rotation.deg())));
            m.insert("base_offset_mm".into(), json!(c.base_offset.mm()));
            m.insert("top".into(), top_json(&c.top));
            if let Some(s) = c.slant {
                m.insert("slant_top_mm".into(), json!([s.top.x, s.top.y]));
            }
            if let Ok((a, b)) = ferro_core::model::column::column_axis(doc, e, c) {
                m.insert("length_mm".into(), json!(round(a.distance_to(b))));
            }
        }
        ElementBody::Beam(b) => {
            m.insert("type".into(), json!(e.type_id));
            m.insert("curve".into(), json!(b.curve));
            m.insert("length_mm".into(), json!(round(b.curve.length())));
            m.insert("usage".into(), json!(b.usage));
            m.insert("z_justification".into(), json!(b.z_justification));
            m.insert("y_justification".into(), json!(b.y_justification));
            m.insert(
                "rotation_deg".into(),
                json!(round(Angle::from_rad(b.rotation.rad()).deg())),
            );
        }
        ElementBody::Grid(g) => {
            m.insert("curves".into(), json!(g.curves));
            m.insert("length_mm".into(), json!(round(g.length())));
            m.insert("extent".into(), json!(g.extent));
        }
        ElementBody::ReferencePlane(r) => {
            m.insert(
                "origin_mm".into(),
                json!([r.origin.x, r.origin.y, r.origin.z]),
            );
            m.insert("normal".into(), json!([r.normal.x, r.normal.y, r.normal.z]));
            m.insert("x_dir".into(), json!([r.x_dir.x, r.x_dir.y, r.x_dir.z]));
            m.insert("half_size".into(), json!(r.half_size));
        }
        ElementBody::ReferenceLine(r) => {
            m.insert(
                "origin_mm".into(),
                json!([r.origin.x, r.origin.y, r.origin.z]),
            );
            m.insert(
                "direction".into(),
                json!([r.direction.x, r.direction.y, r.direction.z]),
            );
        }
        ElementBody::ReferencePoint(r) => {
            m.insert("point_mm".into(), json!([r.point.x, r.point.y, r.point.z]));
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use ferro_core::ops::{ExecContext, SequentialIds};
    use ferro_core::{Document, Session};
    use serde_json::{json, Value};

    fn ok(s: &mut Session, name: &str, args: Value) -> Value {
        match crate::call(s, &ExecContext::user(), name, &args) {
            // Commands answer {result, changed, warnings}.
            Some(Ok(v)) => v.get("result").cloned().unwrap_or(v),
            other => panic!("{name}: {other:?}"),
        }
    }

    #[test]
    fn structure_tools_take_user_units() {
        let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
        let l1 = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["element"]
            .clone();
        let ct = ok(
            &mut s,
            "create_column_type",
            json!({"name": "HEB 30", "category": "structural_columns", "profile": {"shape": "i", "h": "30cm", "b": "0.3m", "tw": 11, "tf": 19}}),
        )["element"]
            .clone();
        let c = ok(
            &mut s,
            "create_column",
            json!({"location": ["4m", 0], "level": l1, "height": "3.2m", "rotation": 90, "category": "structural_columns", "column_type": ct}),
        )["element"]
            .clone();
        let col = crate::detail(s.doc(), serde_json::from_value(c).unwrap()).unwrap();
        let text = col.to_string();
        assert!(text.contains("\"rotation_deg\":90.0"), "{text}");
        assert!(text.contains("\"length_mm\":3200.0"), "{text}");
        let g = ok(
            &mut s,
            "create_grid",
            json!({"start": [0, 0], "end": [0, "20m"], "extent": {"bottom": "-1m", "top": "12m"}}),
        );
        assert_eq!(g["name"], "1");
        ok(
            &mut s,
            "create_beam",
            json!({"start": ["4m", 0, "3.2m"], "end": ["10m", 0, "3.2m"], "level": l1, "rotation": "0.1rad"}),
        );
        ok(
            &mut s,
            "create_reference_plane",
            json!({"origin": [0, 0, 0], "normal": [1, 0, 0], "half_size": {"u": "1m", "v": "2m"}}),
        );
        let list = crate::summary(s.doc(), None).to_string();
        assert!(
            list.contains("\"length_mm\":6000.0"),
            "beam length in mm: {list}"
        );
        assert!(
            list.contains("\"half_size\":{\"u\":1000.0,\"v\":2000.0}"),
            "{list}"
        );
        assert!(
            list.contains("\"extent\":{\"bottom\":-1000.0,\"top\":12000.0}"),
            "{list}"
        );
    }
    /// Reference lines (both forms) and points take user units and list
    /// their location; a zero direction has a failure code.
    #[test]
    fn reference_lines_and_points() {
        let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
        let a = ok(
            &mut s,
            "create_reference_line",
            json!({"origin": ["1m", 0, 0], "direction": [0, 2, 0], "name": "Guide A"}),
        )["element"]
            .clone();
        let b = ok(
            &mut s,
            "create_reference_line",
            json!({"points": [[0, 0, 0], ["3m", "4m", 0]]}),
        )["element"]
            .clone();
        let p = ok(
            &mut s,
            "create_reference_point",
            json!({"point": ["2m", "1m", "0.5m"]}),
        )["element"]
            .clone();
        let row = |s: &Session, id: &Value| {
            crate::detail(s.doc(), serde_json::from_value(id.clone()).unwrap()).unwrap()
        };
        let ra = row(&s, &a);
        assert_eq!(ra["origin_mm"], json!([1000.0, 0.0, 0.0]), "{ra}");
        assert_eq!(ra["direction"], json!([0.0, 1.0, 0.0]), "{ra}");
        assert_eq!(ra["name"], "Guide A", "{ra}");
        let rb = row(&s, &b);
        assert_eq!(rb["direction"], json!([0.6, 0.8, 0.0]), "{rb}");
        let rp = row(&s, &p);
        assert_eq!(rp["point_mm"], json!([2000.0, 1000.0, 500.0]), "{rp}");
        let r = crate::call(
            &mut s,
            &ExecContext::user(),
            "create_reference_line",
            &json!({"origin": [0, 0, 0], "direction": [0, 0, 0]}),
        )
        .unwrap();
        assert!(
            r.unwrap_err().to_string().contains("ferro.geom.degenerate"),
            "zero direction"
        );
    }

    #[test]
    fn foundation_tools_take_user_units() {
        let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
        let w = ok(
            &mut s,
            "create_wall",
            json!({"start": [0, 0], "end": ["6m", 0], "height": "3m"}),
        )["element"]
            .clone();
        let t = ok(
            &mut s,
            "create_foundation_type",
            json!({"name": "Retaining", "kind": "wall", "heel": "60cm", "toe": "0.3m", "thickness": "40cm"}),
        )["element"]
            .clone();
        let f = ok(
            &mut s,
            "create_foundation",
            json!({"foundation_type": t, "wall": w}),
        )["element"]
            .clone();
        let text = crate::detail(s.doc(), serde_json::from_value(f).unwrap())
            .unwrap()
            .to_string();
        assert!(text.contains("\"kind\":\"wall\""), "{text}");
        let pad = ok(
            &mut s,
            "create_foundation",
            json!({"kind": "isolated", "location": ["10m", "2m"], "rotation": 45, "offset": "-20cm"}),
        )["element"]
            .clone();
        let text = crate::detail(s.doc(), serde_json::from_value(pad).unwrap())
            .unwrap()
            .to_string();
        assert!(text.contains("\"rotation_deg\":45.0"), "{text}");
        assert!(text.contains("\"offset_mm\":-200.0"), "{text}");
        let slab = ok(
            &mut s,
            "create_foundation",
            json!({"kind": "slab", "outline": [[0, 0], ["4m", 0], ["4m", "3m"], [0, "3m"]]}),
        );
        assert!(slab["element"].is_number());
    }
}
