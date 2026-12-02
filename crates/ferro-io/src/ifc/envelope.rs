//! IFC for roofs (ADR 0015 §3): an `IfcRoof` aggregating one `IfcSlab`
//! `.ROOF.` per roof plane through `IfcRelAggregates`. Ceilings need no
//! more than their `IfcCovering` `.CEILING.` entity.

use super::{derived, f, ids, s, Writer};
use crate::IoError;
use ferro_core::algo::body_mesh;
use ferro_core::model::{roof, Document, Element, ElementBody};

/// The `IfcRoof` entity of a roof element, without its own representation
/// (its geometry is in the aggregated slabs).
pub(super) fn roof_entity(
    guid: &str,
    name: &str,
    pl: usize,
    r: &ferro_core::model::Roof,
) -> String {
    format!(
        "IFCROOF({guid},$,{name},$,$,#{pl},$,$,{})",
        roof::ifc_roof_type(r)
    )
}

/// One tessellated `IfcSlab` `.ROOF.` per plane of roof `e`, aggregated by
/// its exported `IfcRoof` (`roof_id`). Returns the slab ids.
pub(super) fn roof_parts(
    w: &mut Writer,
    doc: &Document,
    e: &Element,
    roof_id: usize,
    body_ctx: usize,
    style: Option<usize>,
) -> Result<Vec<usize>, IoError> {
    let ElementBody::Roof(r) = &e.body else {
        return Ok(Vec::new());
    };
    let Ok(parts) = roof::roof_planes(doc, e, r) else {
        return Ok(Vec::new());
    };
    let mut slabs = Vec::new();
    for (i, g) in parts.iter().enumerate() {
        let mesh = body_mesh(g).map_err(|err| IoError::new("ferro.io.mesh", err.to_string()))?;
        if mesh.indices.is_empty() {
            continue;
        }
        let pts: Vec<String> = mesh
            .positions
            .iter()
            .map(|p| format!("({},{},{})", f(p.x), f(p.y), f(p.z)))
            .collect();
        let tris: Vec<String> = mesh
            .indices
            .iter()
            .map(|t| format!("({},{},{})", t[0] + 1, t[1] + 1, t[2] + 1))
            .collect();
        let list = w.add(format!("IFCCARTESIANPOINTLIST3D(({}),$)", pts.join(",")));
        let faces = w.add(format!(
            "IFCTRIANGULATEDFACESET(#{list},$,.T.,({}),$)",
            tris.join(",")
        ));
        if let Some(st) = style {
            w.add(format!("IFCSTYLEDITEM(#{faces},(#{st}),$)"));
        }
        let rep = w.add(format!(
            "IFCSHAPEREPRESENTATION(#{body_ctx},'Body','Tessellation',(#{faces}))"
        ));
        let shape = w.add(format!("IFCPRODUCTDEFINITIONSHAPE($,$,(#{rep}))"));
        let pl = w.placement(None, 0.0);
        let guid = s(&derived(&format!("roofplane:{}:{i}", e.uid)));
        let name = s(&format!("{} plane {}", e.label(), i + 1));
        slabs.push(w.add(format!(
            "IFCSLAB({guid},$,{name},$,$,#{pl},#{shape},$,.ROOF.)"
        )));
    }
    if !slabs.is_empty() {
        w.add(format!(
            "IFCRELAGGREGATES({},$,$,$,#{roof_id},({}))",
            s(&derived(&format!("roofparts:{}", e.uid))),
            ids(&slabs)
        ));
    }
    Ok(slabs)
}

#[cfg(test)]
mod tests {
    use super::super::export_ifc;
    use super::super::tests::house;
    use ferro_core::ops::{AnyCommand, ExecContext};
    use serde_json::json;

    fn run(s: &mut ferro_core::Session, name: &str, args: serde_json::Value) {
        s.execute(
            AnyCommand::from_tool(name, &args).expect("args"),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"));
    }

    #[test]
    fn roofs_aggregate_one_roof_slab_per_plane_and_ceilings_are_coverings() {
        let mut s = house();
        run(
            &mut s,
            "create_roof_type",
            json!({"name": "Mái 250", "thickness": 250}),
        );
        run(
            &mut s,
            "create_roof",
            json!({"points": [{"x":0,"y":0},{"x":8000,"y":0},{"x":8000,"y":6000},{"x":0,"y":6000}],
                   "level": 2, "overhang": 500, "name": "Hip"}),
        );
        run(
            &mut s,
            "create_roof",
            json!({"points": [{"x":20000,"y":0},{"x":28000,"y":0},{"x":28000,"y":6000},{"x":20000,"y":6000}],
                   "level": 2, "edges": [{}, {"defines_slope": false}, {}, {"defines_slope": false}]}),
        );
        run(
            &mut s,
            "create_ceiling",
            json!({"points": [{"x":100,"y":100},{"x":7900,"y":100},{"x":7900,"y":5900},{"x":100,"y":5900}], "level": 1}),
        );
        let text = export_ifc(s.doc(), None).expect("export");
        assert_eq!(text.matches("IFCROOF(").count(), 2);
        assert!(text.contains(".HIP_ROOF.)") && text.contains(".GABLE_ROOF.)"));
        // 4 hip planes + 2 gable planes, each an IfcSlab .ROOF.
        assert_eq!(text.matches(",.ROOF.)").count(), 6);
        assert!(text.matches("IFCRELAGGREGATES(").count() >= 2);
        assert!(text.contains("IFCCOVERING(") && text.contains(",.CEILING.)"));
        assert!(text.contains("IFCCOVERINGTYPE(") && text.contains("IFCROOFTYPE("));
        assert!(text.contains("'Qto_RoofBaseQuantities'"));
        assert!(text.contains("'Qto_CoveringBaseQuantities'"));
    }
}
