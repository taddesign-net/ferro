//! Display colour of an element (the compiled material, for now a colour).

use ferro_core::model::{keys, Category, Document, ElementBody, ParamValue};
use ferro_core::Element;

/// Display colour (sRGB + alpha, 0–1): the element's material parameter, else
/// the core-layer material of its wall / floor type or the material of its
/// column / beam / foundation type, else a category colour.
/// Missing or wrong-kind references fall through to the next rule.
pub fn element_color(doc: &Document, e: &Element) -> [f32; 4] {
    if let Some(ParamValue::ElementRef(m)) = e.param(keys::MATERIAL) {
        if let Some(ElementBody::Material(mat)) = doc.get(*m).map(|x| &x.body) {
            let [r, g, b] = mat.color;
            return [r, g, b, 1.0];
        }
    }
    let ty = e.type_id.and_then(|t| doc.get(t));
    let type_material = ty.and_then(|t| match &t.body {
        ElementBody::WallType(w) => w.structure.core_material(),
        ElementBody::FloorType(f) => f.structure.core_material(),
        // Profile types (ADR 0015 §5): the type material.
        ElementBody::ColumnType(c) => c.material,
        ElementBody::BeamType(b) => b.material,
        ElementBody::FoundationType(f) => f.material,
        _ => None,
    });
    // MEP curves (ADR 0019 §13): the system type's material.
    let type_material = type_material.or_else(|| match &e.body {
        ElementBody::MepCurve(c) => match c.system_type.and_then(|s| doc.get(s)).map(|s| &s.body) {
            Some(ElementBody::MepSystemType(st)) => st.material,
            _ => None,
        },
        _ => None,
    });
    let material = type_material
        .and_then(|m| doc.get(m))
        .and_then(|m| match &m.body {
            ElementBody::Material(m) => Some(m.color),
            _ => None,
        });
    match material {
        Some([r, g, b]) => [r, g, b, 1.0],
        None => category_color(e.category),
    }
}

/// The neutral colour of a category (sRGB + alpha).
pub(crate) fn category_color(c: Category) -> [f32; 4] {
    match c {
        Category::Walls => [0.93, 0.90, 0.84, 1.0],
        Category::Floors => [0.82, 0.80, 0.76, 1.0],
        Category::Roofs => [0.72, 0.44, 0.36, 1.0],
        Category::Columns | Category::StructuralColumns => [0.80, 0.80, 0.80, 1.0],
        Category::StructuralFraming => [0.70, 0.70, 0.72, 1.0],
        Category::StructuralFoundation => [0.66, 0.66, 0.64, 1.0],
        Category::Furniture => [0.74, 0.63, 0.50, 1.0],
        Category::Doors => [0.62, 0.45, 0.30, 1.0],
        Category::Windows => [0.62, 0.78, 0.90, 1.0],
        Category::Stairs => [0.78, 0.76, 0.72, 1.0],
        Category::Railings => [0.45, 0.47, 0.50, 1.0],
        // Rooms are volumes to see through, as Revit's room fill.
        Category::Rooms => [0.55, 0.75, 0.95, 0.18],
        Category::RoomSeparationLines => [0.20, 0.45, 0.85, 1.0],
        Category::PipeCurves | Category::FlexPipeCurves | Category::PipeFittings => {
            [0.36, 0.55, 0.78, 1.0]
        }
        Category::DuctCurves | Category::FlexDuctCurves | Category::DuctFittings => {
            [0.66, 0.72, 0.78, 1.0]
        }
        Category::CableTrays | Category::CableTrayFittings => [0.80, 0.62, 0.30, 1.0],
        Category::Conduits | Category::ConduitFittings => [0.58, 0.58, 0.60, 1.0],
        _ => [0.90, 0.90, 0.88, 1.0],
    }
}
