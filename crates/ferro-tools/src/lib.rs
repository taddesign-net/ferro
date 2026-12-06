//! Shared tool surface (D-17, D-44) for MCP and Ferro Link: every kernel
//! command is a tool with the same name, plus read-only tools. Descriptions are written
//! for an AI reader. User units are converted here, at the edge (D-01, D-02):
//! lengths accept numbers (mm) or strings ("3m", "300cm", "10'"), angles are
//! in degrees, points are [x, y, z] in mm.

use ferro_core::model::structure_quantities::StructureQuantities;
use ferro_core::model::{keys, Category, ElementBody};
use ferro_core::ops::{AnyCommand, ExecContext, Failure};
use ferro_core::{Angle, Document, ElementId, Length, Session};
use serde_json::{json, Map, Value};

mod annotation;
mod design_option;
mod envelope;
pub mod link;
mod mep;
mod model_curve;
mod parameter;
mod structure;
pub mod worksharing;

pub use parameter::param_value;

const LENGTH_FIELDS: &[&str] = &[
    "radius",
    "width",
    "depth",
    "height",
    "elevation",
    "distance",
    "position",
    "sill",
    "offset",
    "top_offset",
    "base_offset",
    "thickness",
    "overhang",
    "extrusion_start",
    "extrusion_end",
    "max_riser",
    "min_tread",
    "tread_depth",
    "run_thickness",
    "landing_thickness",
    "stringer_width",
    "stringer_depth",
    "run_width",
    "top_rail_diameter",
    "baluster_width",
    "baluster_spacing",
];
const POINT_FIELDS: &[&str] = &[
    "origin",
    "center",
    "vector",
    "start",
    "end",
    "mid",
    "normal",
    "point",
    "point",
    "head",
    "elbow",
    "direction",
];

fn length() -> Value {
    json!({"type": ["number", "string"], "description": "Length: number = millimetres, or a string with units such as \"3m\", \"300cm\", \"10'\"."})
}
fn point(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": ["number", "string"]}, "minItems": 2, "maxItems": 3, "description": format!("{desc} [x, y, z] (z optional): numbers in millimetres or strings with units (\"3m\"). Z is up, X east, Y north.")})
}
/// The `host` argument of the work plane tools: exactly one key.
fn work_plane_host() -> Value {
    json!({"type": "object", "description": "Exactly one of level, reference_plane, face, plane, points", "properties": {
        "level": id("Level id: its plane, x along model X"),
        "reference_plane": id("Reference plane id: its frame"),
        "face": {"type": "object", "description": "A planar face of an element", "properties": {"element": id("Element id"), "face": id("Face id")}, "required": ["element", "face"]},
        "plane": {"type": "object", "description": "An explicit frame", "properties": {"origin": point("Origin"), "x_axis": {"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"In-plane X direction [x, y, z], any length"}, "y_axis": {"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"In-plane Y direction [x, y, z], any length, not parallel to x_axis"}}, "required": ["origin", "x_axis", "y_axis"]},
        "points": {"type": "array", "items": point("Point"), "minItems": 3, "maxItems": 3, "description": "Three points on the plane; x along the first to the second"}},
        "minProperties": 1, "maxProperties": 1})
}

/// The points of a work plane `host` in mm.
fn work_plane_host_to_mm(host: &mut Value) -> Result<(), String> {
    if let Some(Value::Object(p)) = host.get_mut("plane") {
        for f in ["origin", "x_axis", "y_axis"] {
            if let Some(v) = p.get(f).cloned() {
                p.insert(f.into(), parse_point(&v, f)?);
            }
        }
    }
    if let Some(Value::Array(pts)) = host.get_mut("points") {
        for v in pts.iter_mut() {
            *v = parse_point(v, "points")?;
        }
    }
    Ok(())
}

/// The `element` of the Form editing tools: a Form or an instance of a Direct family.
fn form_or_direct_instance() -> Value {
    id("Form id, or the id of an instance of a Direct family (edits the family)")
}

/// The `level` argument of the `set_*` tools of level-hosted elements.
fn set_level() -> Value {
    id("Move to this level (Revit Base Constraint); offsets are kept, so the element moves by the difference in elevation. Fails with ferro.model.not_a_level, or ferro.model.level_from_host for an element that takes its level from its host (a hosted railing, a wall foundation)")
}
fn id(desc: &str) -> Value {
    json!({"type": "integer", "description": desc})
}
fn ids(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "integer"}, "description": desc})
}
fn layers() -> Value {
    json!({"type":"array","items":{"type":"object","properties":{"function":{"type":"string","enum":["structure","substrate","insulation","finish","membrane"]},"thickness": length(),"material": id("Material id")},"required":["function","thickness"]}})
}
fn wall_props(mut extra: Value) -> Value {
    let common = json!({"level": id("Base level id"), "wall_type": id("Wall type id"), "height": length(), "top_level": id("Level the top is attached to"), "top_offset": length(), "base_offset": length(), "location_line": {"type":"string","enum":["wall_centerline","core_centerline","finish_exterior","finish_interior"]}, "name": {"type":"string"}});
    if let (Some(e), Some(c)) = (extra.as_object_mut(), common.as_object()) {
        for (k, v) in c {
            e.insert(k.clone(), v.clone());
        }
    }
    extra
}
/// Material asset properties (`create_material`, `set_material`) added to
/// `base`. With `partial`, no asset field is required (merge patch).
fn material_props(mut base: Value, partial: bool) -> Value {
    let num = |d: &str| json!({"type": ["number", "null"], "description": d});
    let unit = json!({"type":"string","enum":["m3","kg","m2"],"description":"Per cubic metre, kilogram or square metre of material"});
    let image = json!({"type":["object","null"],"description":"Image laid on faces at real-world size (placeholder, not rendered yet)","properties":{"path":{"type":"string"},"width_mm":{"type":"number"},"height_mm":{"type":"number"},"rotation_rad":{"type":"number"}},"required":["path","width_mm","height_mm"]});
    let req = |r: &[&str]| -> Value {
        if partial {
            json!([])
        } else {
            json!(r)
        }
    };
    let assets = json!({
        "appearance": {"type":"object","description":"OpenPBR surface parameters beyond colour (= base_color) and roughness (= specular_roughness)","properties":{
            "base_metalness": num("0..1, OpenPBR base_metalness"),
            "specular_ior": num("Index of refraction, default 1.5"),
            "transmission_weight": num("0..1, glass ≈ 1"),
            "emission_color": {"type":["array","null"],"items":{"type":"number"},"minItems":3,"maxItems":3,"description":"sRGB 0..1"},
            "emission_luminance": num("cd/m² (nits)"),
            "geometry_opacity": num("0..1, 1 = opaque"),
            "coat_weight": num("0..1, varnish / lacquer"),
            "base_color_image": image.clone(),
            "normal_image": image}},
        "physical": {"type":"object","description":"Mechanical data, SI units","properties":{
            "density_kg_m3": num("kg/m³"),
            "youngs_modulus_pa": num("Young's modulus, Pa (concrete ≈ 3.1e10)"),
            "poisson_ratio": num("-1..0.5"),
            "compressive_strength_pa": num("Pa"),
            "tensile_strength_pa": num("Pa"),
            "thermal_expansion_per_k": num("1/K")}},
        "thermal": {"type":"object","description":"Thermal data, SI units; conductivity gives wall / floor U-values","properties":{
            "conductivity_w_mk": num("λ, W/(m·K), > 0"),
            "specific_heat_j_kgk": num("J/(kg·K)"),
            "density_kg_m3": num("kg/m³ (used when physical has none)"),
            "emissivity": num("0..1"),
            "solar_absorptance": num("0..1"),
            "vapour_resistance_factor": num("μ, ≥ 1")}},
        "environmental": {"type":"object","description":"Embodied carbon (GWP-total, EN 15804 stages) in kg CO2e per declared unit","properties":{
            "declared_unit": unit.clone(),
            "gwp_a1_a3": num("Product stage A1-A3"),
            "gwp_a4": num("A4 transport"),
            "gwp_a5": num("A5 installation"),
            "gwp_b": num("B1-B7 use"),
            "gwp_c": num("C1-C4 end of life"),
            "gwp_d": num("D beyond system boundary"),
            "epd_source": {"type":["string","null"],"description":"EPD number / database"}},
            "required": req(&["declared_unit"])},
        "cost": {"type":"object","description":"Unit price","properties":{
            "unit_price": {"type":"number"},
            "currency": {"type":"string","description":"ISO 4217, e.g. VND, USD"},
            "unit": unit},
            "required": req(&["unit_price", "currency", "unit"])},
    });
    if let (Some(b), Some(a)) = (base.as_object_mut(), assets.as_object()) {
        for (k, v) in a {
            b.insert(k.clone(), v.clone());
        }
    }
    base
}

/// Comma-separated quantity spec ids, for tool descriptions.
fn spec_ids() -> String {
    ferro_core::QuantitySpec::ALL
        .iter()
        .map(|s| s.id())
        .collect::<Vec<_>>()
        .join(", ")
}

/// View properties shared by `create_view` and `set_view`, added to `base`.
fn view_props(mut base: Value) -> Value {
    let plane = json!({"type":["object","null"],"description":"Cutting plane: geometry on the side the normal points to is not drawn","properties":{"point": point("A point on the plane"), "normal": point("Normal of the side cut away")},"required":["point","normal"]});
    let common = json!({
        "camera": {"type":"object","description":"Camera; points in mm","properties":{"eye": point("Camera position"), "target": point("Point looked at"), "up": point("Up direction"), "projection": {"type":"string","enum":["perspective","parallel"]}, "fov_y": {"type":["number","string"],"description":"Vertical field of view, degrees (default 45)"}},"required":["eye","target","up"]},
        "section_plane": plane,
        "section_box": {"type":["object","null"],"description":"3D views: only what is inside is drawn while section_box_active","properties":{"min": point("Lowest corner"), "max": point("Highest corner")},"required":["min","max"]},
        "view_range": {"type":"object","description":"Plan views (Revit View Range), offsets from the level; view_depth ≤ bottom ≤ cut_height ≤ top","properties":{"top": length(), "cut_height": length(), "bottom": length(), "view_depth": length()},"required":["top","cut_height","bottom","view_depth"]},
        "depth": length(),
        "display_style": {"type":"string","enum":["shaded","x_ray","wireframe","hidden_line"]},
        "phase": {"type":["integer","null"],"description":"Phase shown by the view (null = the last phase)"},
        "phase_filter": {"type":"string","enum":["show_all","show_complete","show_new","show_previous_and_demo","show_previous_and_new","show_demo_and_new","no_overrides"],"description":"Revit phase filter: which statuses are shown and with status graphics (default show_all)"},
        "scale": {"type":"integer","minimum":1,"maximum":100000,"description":"The n of the view scale 1:n (default 100)"},
        "detail_level": {"type":"string","enum":["coarse","medium","fine"],"description":"Revit detail level (default medium)"},
        "crop_region": {"type":["object","null"],"description":"Plan and section views: crop rectangle in the view plane, mm (plan: model x / y)","properties":{"min": {"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}, "max": {"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}},"required":["min","max"]},
        "crop_view": {"type":"boolean","description":"Plan and section views: clip to the crop region (needs crop_region)"},
        "show_crop_region": {"type":"boolean","description":"Plan and section views: draw the crop region frame (needs crop_region)"},
        "section_box_active": {"type":"boolean","description":"3D views: whether the stored section_box limits the view; false keeps the box (Revit Section Box check box)"},
        "hide_categories": {"type":"array","items":{"type":"string"},"description":"Categories to hide in the view (e.g. walls, furniture); not views, phases, materials, design_options, worksets"},
        "unhide_categories": {"type":"array","items":{"type":"string"},"description":"Categories to show again"},
        "workset_visibility": {"type":"array","description":"Replaces the view's workset overrides: [{workset, shown}]; a workset left out uses its visible_by_default","items":{"type":"object","properties":{"workset": id("Workset id"), "shown": {"type":"boolean"}},"required":["workset","shown"]}},
        "worksharing_display": {"type":"string","enum":["off","worksets","checkout_status","owners","model_updates"],"description":"Colour elements by worksharing data (worksets in phase 1)"},
    });
    if let (Some(b), Some(c)) = (base.as_object_mut(), common.as_object()) {
        for (k, v) in c {
            b.insert(k.clone(), v.clone());
        }
    }
    base
}

fn tool(name: &str, description: &str, props: Value, required: &[&str]) -> Value {
    json!({"name": name, "description": description, "inputSchema": {"type": "object", "properties": props, "required": required}})
}

/// Tool definitions (name, description, JSON schema) for commands and the
/// read-only tools.
pub fn list() -> Vec<Value> {
    vec![
        tool("create_level", "Create a level (named elevation, e.g. a storey). Elements placed on a level move with it.",
            json!({"name": {"type":"string"}, "elevation": length(), "is_building_storey": {"type":"boolean","description":"Default true."}}), &["name", "elevation"]),
        tool("set_level_elevation", "Change a level's elevation. Elements on that level move with it.",
            json!({"level": id("Level element id"), "elevation": length()}), &["level", "elevation"]),
        tool("create_rectangle", "Draw a horizontal rectangular face (SketchUp Rectangle tool). Returns {element, face}. With `level`, origin z is relative to the level elevation.",
            json!({"origin": point("Corner"), "width": length(), "depth": length(), "level": id("Optional level id"), "name": {"type":"string"}}), &["origin", "width", "depth"]),
        tool("create_polygon", "Draw a planar polygon face from 3+ points. Returns {element, face}.",
            json!({"points": {"type":"array","items": point("Vertex"), "minItems": 3}, "level": id("Optional level id"), "name": {"type":"string"}, "relative_to_level": {"type":"boolean"}}), &["points"]),
        tool("create_box", "Create a box (rectangle pulled up). Fastest way to block out a volume. Returns {element}.",
            json!({"origin": point("Bottom corner"), "width": length(), "depth": length(), "height": length(), "level": id("Optional level id"), "name": {"type":"string"}}), &["origin", "width", "depth", "height"]),
        tool("push_pull_face", "Push / pull a face along its normal (SketchUp Push/Pull). Negative distance pushes inward. On a Form, or an instance of a Direct family, it edits geometry (a Direct family's edit goes to the family: every instance changes, one undo step); on a wall, floor, door or window it edits parameters instead (top face → height, end face → length, side face → moves the wall, opening edges → size). Get face ids from get_element.",
            json!({"element": form_or_direct_instance(), "face": id("Face id within the Form"), "distance": length(),
                   "new_start_face": {"type":"boolean","default":false,"description":"Start from a new face: keep the face's boundary as a ring and add new side faces (SketchUp Ctrl). Forms only; refused with ferro.model.wrong_type on walls, floors and other parametric elements."}}), &["element", "face", "distance"]),
        tool("move_elements", "Move elements by a vector.",
            json!({"elements": ids("Element ids"), "vector": point("Displacement")}), &["elements", "vector"]),
        tool("rotate_elements", "Rotate elements about a vertical axis through `center`. Angle in degrees, counter-clockwise positive.",
            json!({"elements": ids("Element ids"), "center": point("Axis point"), "angle": {"type":"number","description":"Degrees"}}), &["elements", "center", "angle"]),
        tool("mirror_elements", "Mirror elements across a plane (Revit Mirror). Give exactly one of `axis` (a line in plan: the mirror plane is vertical through it, z ignored; Revit MM / DM) or `plane` (any plane: point + normal). Mirrored walls keep their exterior on the mirrored side (the wall is reversed, its doors / windows follow, join states swap), floors keep their outline winding, Forms keep outward faces and face ids; columns and beams become mirrored instances (L / C sections reflected), stairs keep climbing and their railings change side; grids, rooms, ceilings, roofs, family instances, annotations and model curves are reflected. Only Forms, model curves, reference planes and annotations take a plane that is not vertical (ferro.ops.mirror_plane_not_vertical). copy: true keeps the originals and mirrors copies. Pinned elements refuse a mirror without copy (ferro.model.pinned). Returns {elements} (the new ids with copy).",
            json!({"elements": ids("Element ids"),
                   "axis": {"type":"object","description":"Mirror axis in plan","properties":{"start": point("Axis start"), "end": point("Axis end")},"required":["start","end"]},
                   "plane": {"type":"object","description":"Mirror plane","properties":{"point": point("A point on the plane"), "normal": point("Plane normal (any length)")},"required":["point","normal"]},
                   "copy": {"type":"boolean","description":"Keep the originals and mirror copies (default false)"}}), &["elements"]),
        tool("align_elements", "Align elements to a reference (Revit Align): translate them along the reference plane's normal so the target edge / face / point lies on it, plus `offset`. A reference is {point, normal} (a face or datum plane) or {point, direction} (an edge: the vertical plane through it). target_reference is {point, normal} (must be parallel to the reference plane), {point, direction} (must lie parallel to it) or {point}. Fails with ferro.ops.not_parallel, ferro.ops.invalid_reference, ferro.ops.lock_not_supported (lock must be false: Ferro has no constraints yet), ferro.model.pinned. Returns {elements, vector, distance} in mm.",
            json!({"elements": ids("Element ids to move"),
                   "reference": {"type":"object","description":"What stays: a face / plane (normal) or an edge (direction)","properties":{"point": point("A point on the reference"), "normal": point("Face normal"), "direction": point("Edge direction")},"required":["point"]},
                   "target_reference": {"type":"object","description":"The edge, face or point of the elements that moves onto the reference","properties":{"point": point("A point on the target"), "normal": point("Face normal"), "direction": point("Edge direction")},"required":["point"]},
                   "offset": length(),
                   "lock": {"type":"boolean","description":"Must be false (no constraints yet)"}}), &["elements", "reference", "target_reference"]),
        tool("copy_elements", "Copy elements offset by a vector; count > 1 makes a linear array. Returns new ids.",
            json!({"elements": ids("Element ids"), "vector": point("Offset per copy"), "count": {"type":"integer","minimum":1,"maximum":1000}}), &["elements", "vector"]),
        tool("delete_elements", "Delete elements. References from other elements are cleared with a warning.",
            json!({"elements": ids("Element ids")}), &["elements"]),
        tool("set_name", "Rename an element (null clears).",
            json!({"element": id("Element id"), "name": {"type":["string","null"]}}), &["element", "name"]),
        tool("set_parameter", &format!("Set a typed parameter. Key format namespace.group.name (e.g. ferro.common.comments, acme.energy.conductivity). Value forms: (1) a quantity with a unit as text: \"0.8 W/mK\", \"1200 kg/m3\", \"35 MPa\", \"0.25 W/m2K\", \"20 °C\", \"120 kgCO2e\", \"3m\" (if the key has a quantity definition, a bare number in text uses its default unit); (2) {{\"spec\": \"density\", \"value\": 1200, \"unit\": \"kg/m3\"}} (no unit = SI storage unit; length mm, angle rad); (3) {{\"type\": \"text\"|\"integer\"|\"bool\"|\"tags\"|\"element_ref\"|\"number\", \"value\": ...}}; also plain numbers, booleans and string arrays (tags). Specs: {}. Fails if the key's definition has another type. Computed keys (ferro.form.*, ferro.dimensions.*) are read-only.", spec_ids()),
            json!({"element": id("Element id"), "key": {"type":"string"}, "value": {"type":["object","string","number","boolean","array"]}}), &["element", "key", "value"]),
        tool("set_parameter_definition", "Define a project parameter key (like a Revit shared parameter): data type, group, instance / type binding, description and optional IFC property set mapping. Values set later must fit the type. Built-in ferro.* keys cannot be defined. Returns {key, uid}; pass `uid` (a Revit shared parameter GUID) to match an existing Revit parameter.",
            json!({"key": {"type":"string"},
                   "data_type": {"type":["string","object"], "description": format!("\"text\"|\"integer\"|\"bool\"|\"tags\"|\"element_ref\" or {{\"quantity\": \"<spec>\"}}, e.g. {{\"quantity\": \"u_value\"}}. Specs: {}", spec_ids())},
                   "group": {"type":"string","enum": parameter_groups()},
                   "binding": {"type":"string","enum":["instance","type"]},
                   "description": {"type":"string"},
                   "uid": {"type":"string","description":"Optional UUID (8-4-4-4-12)"},
                   "ifc": {"type":"object","properties":{"property_set":{"type":"string"},"property":{"type":"string"}},"required":["property_set","property"]}}),
            &["key", "data_type"]),
        tool("set_category", "Classify directly edited geometry (a Form, or a frozen wall / floor) as a BIM category: a free-form wall keeps its shape and becomes a Wall with type, materials and parameters, exported to Revit / IFC as a wall. A type that no longer fits is removed.",
            json!({"element": id("Element with direct geometry"), "category": {"type":"string","enum": Category::ALL.iter().filter(|c| c.classifiable_form()).map(|c| c.to_string()).collect::<Vec<_>>()}}), &["element", "category"]),
        tool("set_geometry_source", "Switch where an element's geometry comes from. 'direct': freeze a parametric wall, floor, roof, ceiling, column, beam, foundation, stair or railing so it can be edited freely like a SketchUp group (keeps category, type, level and parameters; quantities then come from the solid). Elements shaped by their host freeze with it in the same step: doors, windows, openings and wall foundations of a wall; railings of a stair or floor. Family instances and MEP curves are refused. 'parametric': turn a directly edited wall (rectangular box) or floor (flat slab with vertical sides) back into a parametric one, using a type of the same thickness; other categories have no parametric form yet. Fails with ferro.model.not_recognised or ferro.model.no_matching_type. Returns {element, changed}.",
            json!({"element": id("Element id"), "source": {"type":"string","enum":["direct","parametric"]}}), &["element", "source"]),
        tool("set_project_units", "Choose how a quantity is shown and typed in this project, e.g. {spec: length, unit: m, decimals: 2}. unit null = back to the default (mm for length). Values are always stored in mm / SI; this changes display only.",
            json!({"spec": {"type":"string","enum": ferro_core::QuantitySpec::ALL.iter().map(|s| s.id()).collect::<Vec<_>>()}, "unit": {"type":["string","null"],"description":"A unit of that quantity, e.g. mm, m, ft, W/(m·K)"}, "decimals": {"type":["integer","null"],"minimum":0,"maximum":9}}), &["spec"]),
        tool("set_site_location", "Set where the project is (sun, energy, weather): latitude / longitude in degrees (north / east positive), elevation of the internal origin above sea level (length), UTC offset in minutes (Vietnam 420), place name, weather file (EPW). Omitted fields keep their value; clear: true removes the location.",
            json!({"latitude": {"type":"number","description":"Degrees, -90..90"}, "longitude": {"type":"number","description":"Degrees, -180..180"}, "elevation": length(), "utc_offset_minutes": {"type":"integer"}, "place": {"type":"string"}, "weather_file": {"type":"string"}, "clear": {"type":"boolean"}}), &[]),
        tool("set_project_currency", "Set the currency for costs (ISO 4217, e.g. VND, USD); null clears it.",
            json!({"currency": {"type":["string","null"]}}), &[]),
        tool("set_project_name", "Rename the project and / or switch auto-pinning: with auto_pin_datums true new levels are created pinned (default false, as Revit). Omitted fields keep their value.", json!({"name":{"type":"string"}, "auto_pin_datums": {"type":"boolean","description":"New levels (datums) are created pinned"}}), &[]),
        tool("set_pinned", "Pin or unpin elements (Revit Pin / Unpin). As in Revit, a pinned element cannot be moved (move, rotate, dragging it or its ends, a level's elevation, a door's position) or deleted, nor can the wall hosting a pinned door be deleted (ferro.model.pinned); everything else stays editable: parameters, type, name, phase, shape and profile, copying. Unpin first to move it. Returns {elements, changed}.",
            json!({"elements": ids("Element ids"), "pinned": {"type":"boolean","description":"true = pin, false = unpin"}}), &["elements", "pinned"]),
        // BIM elements (milestone 2).
        tool("create_material", "Create a material with a base colour and optional assets (all optional, SI units named in each field): appearance (OpenPBR), physical, thermal, environmental (GWP from an EPD), cost. Wall / floor types using it then report U-value, mass, carbon and cost per m² (get_element on the type). Returns {element}.",
            material_props(json!({"name": {"type":"string"}, "color": {"type":"string","description":"#rrggbb"}, "roughness": {"type":"number","minimum":0,"maximum":1,"description":"OpenPBR specular_roughness, default 0.8"}}), false), &["name", "color"]),
        tool("set_material", "Edit a material; omitted fields keep their value. Each asset is a partial update: given fields are set, fields set to null are cleared, others kept (e.g. {\"material\": 3, \"thermal\": {\"conductivity_w_mk\": 0.8}}). `clear` removes whole assets. Unknown field names fail.",
            material_props(json!({"material": id("Material id"), "color": {"type":"string","description":"#rrggbb"}, "roughness": {"type":"number","minimum":0,"maximum":1}, "clear": {"type":"array","items":{"type":"string","enum":["appearance","physical","thermal","environmental","cost"]},"description":"Assets to remove before applying the updates"}}), true), &["material"]),
        tool("create_wall_type", "Create a wall type: either one layer of `thickness` (+ optional material id) or `layers` listed from the exterior face to the interior face, each {function: structure|substrate|insulation|finish|membrane, thickness, material?}.",
            json!({"name": {"type":"string"}, "thickness": length(), "material": id("Optional material id"), "layers": layers()}), &["name"]),
        tool("create_floor_type", "Create a floor type (layers from top to bottom), like create_wall_type.",
            json!({"name": {"type":"string"}, "thickness": length(), "material": id("Optional material id"), "layers": layers()}), &["name"]),
        tool("set_wall_type", "Edit a wall type in place (Revit Edit Type): it keeps its id and uid, and every wall of this type regenerates (one undo step). Omitted fields keep their value. Give either `layers` (the full new list, exterior face to interior face) or `thickness` (+ optional material id) for one layer, not both. Fails with ferro.model.wrong_type, ferro.model.invalid_structure (no layers, both given, negative layer, total under 0.5 mm), ferro.model.not_a_material, ferro.model.invalid_name, ferro.model.duplicate_name. Returns {element, instances}.",
            json!({"wall_type": id("Wall type id"), "name": {"type":"string"}, "thickness": length(), "material": id("Optional material id (with thickness)"), "layers": layers()}), &["wall_type"]),
        tool("set_floor_type", "Edit a floor type in place (layers from top to bottom), like set_wall_type: same id and uid, every floor of this type regenerates. Returns {element, instances}.",
            json!({"floor_type": id("Floor type id"), "name": {"type":"string"}, "thickness": length(), "material": id("Optional material id (with thickness)"), "layers": layers()}), &["floor_type"]),
        tool("create_wall", "Create a straight wall from start to end (z ignored; the base is the level elevation + base_offset). The exterior face is on the LEFT of the direction of travel, so draw outer walls clockwise seen from above (as in Revit). Height: top_level (+ top_offset), else height (default 3 m). Default type \"Generic - 200mm\". Returns {element}.",
            wall_props(json!({"start": point("Start"), "end": point("End")})), &["start", "end"]),
        tool("create_walls", "Create a chain of walls through points (closed adds the closing wall). Corners are mitred automatically. Returns {elements}.",
            wall_props(json!({"points": {"type":"array","items": point("Vertex"), "minItems": 2}, "closed": {"type":"boolean"}})), &["points"]),
        tool("create_arc_wall", "Create a curved wall along the arc start → mid → end. Openings in curved walls are not supported yet.",
            wall_props(json!({"start": point("Start"), "mid": point("A point on the arc"), "end": point("End")})), &["start", "mid", "end"]),
        tool("set_wall_height", "Give a wall a fixed (unconnected) height.",
            json!({"wall": id("Wall id"), "height": length()}), &["wall", "height"]),
        tool("set_element_type", "Change the type of a wall (wall type), floor (floor type), column (column type of the same category) or beam (beam type).",
            json!({"element": id("Wall, floor, column or beam id"), "element_type": id("Type id")}), &["element", "element_type"]),
        tool("create_floor", "Create a floor slab from a plan outline: points [x, y] in mm, optional holes. Its top sits at level elevation + offset; it extends down by the type thickness. Returns {element}.",
            json!({"points": {"type":"array","items": point("Vertex (z ignored)"), "minItems": 3}, "holes": {"type":"array","items":{"type":"array","items": point("Vertex")}}, "level": id("Optional level id"), "offset": length(), "floor_type": id("Optional floor type id"), "name": {"type":"string"}}), &["points"]),
        tool("create_opening", "Place a door or window in a straight wall. position = distance from the wall start to the opening centre. Defaults: door 900 × 2100; window 1200 × 1200 with 900 sill. Fails if it does not fit. Returns {element}.",
            json!({"wall": id("Host wall id"), "kind": {"type":"string","enum":["door","window"]}, "position": length(), "width": length(), "height": length(), "sill": length(), "name": {"type":"string"}}), &["wall", "kind", "position"]),
        tool("set_opening", "Change a door or window: position along the wall, width, height, sill. Omitted fields keep their value.",
            json!({"opening": id("Door or window id"), "position": length(), "width": length(), "height": length(), "sill": length()}), &["opening"]),
        tool("set_wall", "Change a wall: start + end (+ mid for a curved wall), base_offset, height (fixed top) or top_level (+ top_offset), location_line, join_start / join_end. Walls whose ends meet join automatically (L mitre, T); join_start / join_end = \"disallow\" keeps that end square and unjoined (Revit Disallow Join), \"auto\" allows it again. Omitted fields keep their value. `level` moves it to another level with its offsets kept (Revit Base Constraint).",
            json!({"wall": id("Wall id"), "level": crate::set_level(), "start": point("Start"), "end": point("End"), "mid": point("Point on the arc (curved walls)"), "base_offset": length(), "height": length(), "top_level": id("Level the top attaches to"), "top_offset": length(), "location_line": {"type":"string","enum":["wall_centerline","core_centerline","finish_exterior","finish_interior"]}, "join_start": {"type":"string","enum":["auto","disallow"],"description":"Join state at the start"}, "join_end": {"type":"string","enum":["auto","disallow"],"description":"Join state at the end"}}), &["wall"]),
        tool("set_floor", "Change a floor's outline (points [x, y]), holes, offset or slope (null = flat). Omitted fields keep their value. `level` moves it to another level with its offsets kept (Revit Base Constraint).",
            json!({"floor": id("Floor id"), "level": crate::set_level(), "points": {"type":"array","items": point("Vertex"), "minItems": 3}, "holes": {"type":"array","items":{"type":"array","items": point("Vertex")}}, "offset": length(), "slope": envelope::edge_slope()}), &["floor"]),
        // SketchUp-style Form editing.
        tool("imprint_face", "Draw on a face of a Form (lines or a closed shape on the face plane): the face splits, like drawing on a face in SketchUp. Give exactly one of `points` (a polyline, `closed` closes it) or `curves` (lines and arcs end to end; each arc stays one curve edge, smooth when pulled). Returns new_faces, ready for push_pull_face (push in to make a pocket, push to the opposite face to cut a hole), and curve_edges. Fails with ferro.model.invalid_curve_input (a curve not {start, end, mid?}), ferro.geom.loop_not_connected (a gap in `curves`), ferro.geom.short_curve, ferro.geom.not_planar (a point or curve off the face's plane) or ferro.geom.degenerate (the line or curve does not split the face). `element` may also be an instance of a Direct family: the edit goes to the family, every instance changes, one undo step (ferro.family.not_direct when its family is not Direct).",
            json!({"element": form_or_direct_instance(), "face": id("Face id"), "points": {"type":"array","items": point("Point on the face"), "minItems": 2}, "closed": {"type":"boolean","description":"points: close the polyline back to the first point"}, "curves": model_curve::curves_prop(), "segments": {"type":"integer","minimum":3,"maximum":360,"description":"Facets per full turn for arcs in curves"}}), &["element", "face"]),
        tool("create_circle", "Draw a circle (segments, default 24). With element + face it is drawn on that face; otherwise a new circular face (normal defaults to up). Pulling it gives a smooth cylinder.",
            json!({"center": point("Centre"), "radius": length(), "normal": point("Normal direction"), "segments": {"type":"integer","minimum":3,"maximum":360}, "element": id("Form id"), "face": id("Face id"), "level": id("Optional level id"), "name": {"type":"string"}}), &["center", "radius"]),
        tool("offset_face", "Offset a face's outline inwards by a distance (SketchUp Offset); the inner copy splits the face. `element` may also be an instance of a Direct family: the edit goes to the family, every instance changes, one undo step (ferro.family.not_direct when its family is not Direct).",
            json!({"element": form_or_direct_instance(), "face": id("Face id"), "distance": length()}), &["element", "face", "distance"]),
        tool("move_geometry", "Move vertices, edges or faces of a Form, e.g. move a top edge sideways to make a sloped roof. Vertex, edge and face ids come from get_element (edges lists each edge with its vertices). Connected faces stretch; a face bent out of its plane folds into flat pieces joined by soft edges. Returns element, moved_vertices, folded_faces, lineage. Fails with ferro.ops.nothing_selected, ferro.topo.not_found, ferro.model.not_a_form, ferro.geom.degenerate (a face would collapse), ferro.geom.not_planar (a bent face with holes, or a curved face bent), ferro.topo.self_intersecting (the solid would cross itself), ferro.algo.collapse (the solid turns inside out). `element` may also be an instance of a Direct family: the edit goes to the family, every instance changes, one undo step (ferro.family.not_direct when its family is not Direct).",
            json!({"element": form_or_direct_instance(), "vertices": ids("Vertex ids"), "edges": ids("Edge ids"), "faces": ids("Face ids"), "vector": point("Displacement")}), &["element", "vector"]),
        tool("rotate_geometry", "Rotate vertices, edges or faces of a Form about an axis through `center` (SketchUp Rotate on selected geometry), e.g. twist or tilt a top face. Vertex, edge and face ids come from get_element. Angle in degrees, counter-clockwise about `axis` (default up, +Z). Connected faces stretch; a face bent out of its plane folds into flat pieces joined by soft edges. Returns element, moved_vertices, folded_faces, lineage. Fails with ferro.ops.nothing_selected, ferro.topo.not_found, ferro.model.not_a_form, ferro.geom.degenerate (a face would collapse; an axis without length), ferro.geom.not_planar (a bent face with holes, or a curved face bent), ferro.topo.self_intersecting (the solid would cross itself), ferro.algo.collapse (the solid turns inside out).",
            json!({"element": id("Form id"), "vertices": ids("Vertex ids"), "edges": ids("Edge ids"), "faces": ids("Face ids"), "center": point("A point on the rotation axis"), "axis": {"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"Axis direction [x, y, z], any length (default [0, 0, 1])"}, "angle": {"type":["number","string"],"description":"Degrees, counter-clockwise about axis"}}), &["element", "center", "angle"]),
        tool("scale_geometry", "Scale vertices, edges or faces of a Form about `center` (SketchUp Scale on selected geometry), e.g. shrink a top face to make a frustum: factor (uniform) or factors [x, y, z] along the model axes. Vertex, edge and face ids come from get_element. Connected faces stretch; a face bent out of its plane folds into flat pieces joined by soft edges. Returns element, moved_vertices, folded_faces, lineage. Fails with ferro.ops.invalid_scale (no factor, zero or not finite), ferro.ops.nothing_selected, ferro.topo.not_found, ferro.model.not_a_form, ferro.geom.degenerate (a face would collapse), ferro.geom.not_planar (a bent face with holes, or a curved face bent), ferro.topo.self_intersecting (the solid would cross itself), ferro.algo.collapse (the solid turns inside out).",
            json!({"element": id("Form id"), "vertices": ids("Vertex ids"), "edges": ids("Edge ids"), "faces": ids("Face ids"), "center": point("Centre"), "factor": {"type":"number"}, "factors": {"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3}}), &["element", "center"]),
        tool("scale_elements", "Scale Forms about a centre: factor (uniform) or factors [x, y, z].",
            json!({"elements": ids("Form ids"), "center": point("Centre"), "factor": {"type":"number"}, "factors": {"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3}}), &["elements", "center"]),
        tool("erase_edges", "Erase edges of a Form: an edge between faces in one plane merges them; other edges remove their faces. Edge ids come from get_element (its edges). `element` may also be an instance of a Direct family: the edit goes to the family, every instance changes, one undo step (ferro.family.not_direct when its family is not Direct).",
            json!({"element": form_or_direct_instance(), "edges": ids("Edge ids")}), &["element", "edges"]),
        tool("erase_faces", "Erase faces of a Form (it becomes open); erasing all faces deletes it. `element` may also be an instance of a Direct family: the edit goes to the family, every instance changes, one undo step (ferro.family.not_direct when its family is not Direct).",
            json!({"element": form_or_direct_instance(), "faces": ids("Face ids")}), &["element", "faces"]),
        tool("soften_edges", "Soften edges of a Form (SketchUp soften and smooth; `soft: false` makes them hard again). Faces joined through soft edges shade as one smooth group; softening a hidden edge shows it. Edge ids come from get_element (its edges, with soft and hidden flags). Returns element, edges, and with soft false still_soft (edges made hard whose faces stay one group through other soft edges). Fails with ferro.model.invalid_parameter_value (no edges, or an edge without a different face on each side) or ferro.topo.not_found (an unknown edge).",
            json!({"element": id("Form id"), "edges": ids("Edge ids, each with a face on both sides"), "soft": {"type":"boolean","default":true,"description":"true softens, false makes hard"}}), &["element", "edges"]),
        tool("hide_edges", "Hide edges of a Form (SketchUp Hide on an edge; `hidden: false` shows them again). A hidden edge stays in the body and its booleans and is drawn only while editing; hiding a soft edge makes it hard. Not view hiding. Edge ids come from get_element (its edges, with soft and hidden flags). Returns element, edges. Fails with ferro.model.invalid_parameter_value (no edges) or ferro.topo.not_found (an unknown edge).",
            json!({"element": id("Form id"), "edges": ids("Edge ids"), "hidden": {"type":"boolean","default":true,"description":"true hides, false shows"}}), &["element", "edges"]),
        tool("merge_coplanar_faces", "Clean up a Form (SketchUp CleanUp): erase every edge between two adjacent faces in one plane, only among `faces` when given, and drop vertices left between two collinear edges. The merged face keeps the id of its largest piece; edges with a face on one side only stay. Nothing to merge changes nothing. Returns element, faces (merged-into ids) and lineage. Fails with ferro.topo.not_found (an unknown face) or a ferro.topo.* code when the result would not be a valid body.",
            json!({"element": id("Form id"), "faces": ids("Optional: only merge among these face ids")}), &["element"]),
        tool("create_faces", "Make Faces on a Form (SketchUp Make Faces): each closed planar loop of open edges (a face on one side only), only of `edges` when given (edge ids from get_element; an open edge has a null face), gets a face; a loop inside a new face in the same plane becomes its hole. Non-planar loops are skipped and listed. Returns element, faces (new ids) and skipped (the edges of each skipped loop). Fails with ferro.kernel.empty_result (no closed loop), ferro.model.invalid_parameter_value (a given edge has faces on both sides) or ferro.topo.not_found (an unknown edge).",
            json!({"element": id("Form id"), "edges": ids("Optional: only loops of these open edge ids")}), &["element"]),
        tool("subtract_forms", "Cut one Form out of another (solid boolean difference): the target becomes target minus cutter, e.g. a box pushed into a wall makes a niche or an opening. Both must be closed solids with flat faces. The cutter is deleted unless keep_cutter is true. Faces of the target that survive keep their ids; returns lineage (kept / created / deleted faces) and faces (each result face with the input faces it came from: from_a = target, from_b = cutter). Fails with ferro.kernel.empty_result when nothing is left, ferro.kernel.unavailable when no geometry kernel is attached.",
            json!({"target": id("Form to cut"), "cutter": id("Form to cut away"), "keep_cutter": {"type":"boolean","description":"Keep the cutter Form (default false: it is deleted)"}}), &["target", "cutter"]),
        tool("unite_forms", "Unite two Forms (solid boolean union): the target becomes target plus other, in one body (several shells when they do not touch). Both must be closed solids with flat faces. The other Form is deleted unless keep_other is true. Faces of the target that survive keep their ids; returns lineage and faces (from_a = target, from_b = other). Fails with ferro.kernel.non_manifold_result when they touch only along an edge, ferro.kernel.unavailable when no geometry kernel is attached.",
            json!({"target": id("Form to grow"), "other": id("Form to add"), "keep_other": {"type":"boolean","description":"Keep the other Form (default false: it is deleted)"}}), &["target", "other"]),
        tool("intersect_forms", "Intersect two Forms (solid boolean intersection): the target becomes what lies in both. Both must be closed solids with flat faces. The other Form is deleted unless keep_other is true. Returns lineage and faces as unite_forms. Fails with ferro.kernel.empty_result when they do not overlap.",
            json!({"target": id("Form to trim"), "other": id("Form to intersect with"), "keep_other": {"type":"boolean","description":"Keep the other Form (default false: it is deleted)"}}), &["target", "other"]),
        tool("chamfer_edges", "Chamfer solid edges of a Form (SketchUp / Revit chamfer): each edge becomes a flat face `distance` back along both of its faces; where chamfered edges meet, the corner is bevelled. Faces cut back keep their ids; chamfer faces are new. Closed solids with flat faces only. Edge ids come from get_element (its edges). Returns element, lineage and faces (the new chamfer faces). Fails with ferro.model.invalid_parameter_value (no edges, or a distance not above 0.01 mm), ferro.model.not_a_form, ferro.kernel.unavailable, or ferro.kernel.failed (an edge not in the body, or a distance the faces have no room for).",
            json!({"element": id("Form id"), "edges": ids("Edge ids"), "distance": length()}), &["element", "edges", "distance"]),
        tool("fillet_edges", "Round solid edges of a Form (SketchUp / Revit fillet): each edge becomes a round of `radius` between its two faces, faceted and smooth (one smooth group); where rounds meet, the corner is filled too. Faces cut back keep their ids; round and corner facets are new. Closed solids with flat faces only. Edge ids come from get_element (its edges). Returns element, lineage and faces (the new round and corner facets). Fails with ferro.model.invalid_parameter_value (no edges, or a radius not above 0.01 mm), ferro.model.not_a_form, ferro.kernel.unavailable, or ferro.kernel.failed (an edge not in the body, a radius too small for its facets, or one the faces have no room for).",
            json!({"element": id("Form id"), "edges": ids("Edge ids"), "radius": length()}), &["element", "edges", "radius"]),
        tool("thicken_faces", "Move faces of a Form together along their normals (SketchUp Joint Push Pull): `distance` is signed (+ outward, - inward), the faces move as one set and the faces around them are extended or trimmed to meet them. Every face that survives keeps its id. Closed solids with flat faces only; get face ids from get_element. Returns element, lineage and faces (new faces, if any). Fails with ferro.model.invalid_parameter_value (no faces, or a distance within 0.01 mm of 0), ferro.model.not_a_form, ferro.kernel.unavailable, or ferro.kernel.failed (a face not in the body, or a distance moving faces in past the material behind them).",
            json!({"element": id("Form id"), "faces": ids("Face ids"), "distance": length()}), &["element", "faces", "distance"]),
        tool("follow_me", "Sweep a flat face of a Form along a path and unite the result into the same Form (SketchUp Follow Me). path is exactly one of {edges: [edge ids of the same Form, end to end in any order, open or closed]} or {curve: model curve id, followed as drawn}. Straight edges give a mitred solid; a curved path uses the kernel's sweep. Face and edge ids come from get_element (its faces and edges). Returns element, lineage and faces (the new faces). Fails with ferro.model.invalid_parameter_value (a face not in the Form or not flat, no path edges, an edge not in the Form or given twice, a path that branches or falls apart), ferro.model.wrong_type (a curve that is not a model curve), ferro.model.not_a_form, ferro.kernel.unavailable, or ferro.kernel.failed (a path turning too tightly for the profile, or a profile lying along it).",
            json!({"element": id("Form id"), "face": {"type": "integer", "description": "Face of the Form to sweep (the profile)"}, "path": {"type": "object", "description": "Exactly one of edges or curve", "properties": {"edges": ids("Path edge ids"), "curve": id("Model curve id")}}}), &["element", "face", "path"]),
        tool("outer_shell", "Keep only the outer shell of a Form (SketchUp Outer Shell): with other, the target becomes the outer skin of target plus other; without it, the target alone is cleaned. Void shells and solids inside a void are dropped. Closed solids with flat faces only. The other Form is deleted unless keep_other is true. Faces of the target that survive keep their ids; returns element, other_deleted, lineage and faces as unite_forms. Fails with ferro.ops.same_element, ferro.model.not_a_form, ferro.kernel.unavailable (with other only) or the kernel's codes.",
            json!({"target": id("Form to keep the outer shell of"), "other": id("Optional Form to add first"), "keep_other": {"type":"boolean","description":"Keep the other Form (default false: it is deleted)"}}), &["target"]),
        tool("split_forms", "Split two overlapping Forms into three (SketchUp Split): the target becomes target minus other, the other becomes other minus target, and a new Form holds the common part (with the target's category, level, phase, workset, design option and material). A side piece that comes out empty deletes its element. Closed solids with flat faces only. Returns element (target), other, common (the new Form), deleted (ids of empty pieces removed) and lineage {element, common, other} (target and common in the target's face ids, other in its own; null for a deleted piece). Fails with ferro.kernel.empty_result when they do not overlap, ferro.ops.same_element, ferro.model.not_a_form, ferro.kernel.unavailable or the kernel's codes.",
            json!({"target": id("Form to split"), "other": id("Form it overlaps")}), &["target", "other"]),
        tool("intersect_faces", "Imprint the lines where two Forms' faces cross onto both (SketchUp Intersect Faces): each Form's faces split along the other's, in its own face ids. Not a boolean, no volume changes (for the common part use intersect_forms). Closed solids with flat faces only. Returns element (target), other, edges {element, other} (the new imprinted edges of each, not the pieces of split edges) and lineage {element, other}. Fails with ferro.kernel.empty_result when no faces cross, ferro.ops.same_element, ferro.model.not_a_form, ferro.kernel.unavailable or the kernel's codes.",
            json!({"target": id("First Form"), "other": id("Second Form")}), &["target", "other"]),
        // Worksets (ADR 0020 §2).
        tool("create_workset", "Create a user workset (Revit Worksets > New). The first workset of a project becomes the default and every model element is assigned to it (worksharing is enabled). Names are unique ignoring case. Returns {element, default}.",
            json!({"name": {"type":"string"}, "visible_by_default": {"type":"boolean","description":"Shown in views that do not override it (default true)"}}), &["name"]),
        tool("set_workset", "Rename a workset, change visible_by_default, or make it the default (is_default: true; exactly one workset is the default).",
            json!({"workset": id("Workset id"), "name": {"type":"string"}, "visible_by_default": {"type":"boolean"}, "is_default": {"type":"boolean"}}), &["workset"]),
        tool("delete_workset", "Delete a workset. Its elements move to `move_to` first (required when it has elements). The default workset cannot be deleted until another is made default. Fails with ferro.model.workset_in_use.",
            json!({"workset": id("Workset id"), "move_to": id("Workset that takes its elements")}), &["workset"]),
        tool("set_element_workset", "Move elements to a user workset (Revit Workset parameter). Views, view annotation, families, types, materials and phases belong to derived worksets and are refused (ferro.model.workset_not_user). Hosted elements do not follow their host.",
            json!({"elements": ids("Element ids"), "workset": id("Workset id")}), &["elements", "workset"]),
        tool("list_worksets", "User worksets in order: [{workset, name, default, visible_by_default, kind, elements}] (elements = how many belong to it); empty when the project is not workshared.",
            json!({}), &[]),
        // Phases (ADR 0006).
        tool("create_phase", "Create a construction phase (Revit Phase), appended at the end or inserted before `before`. Phases are ordered; elements are created / demolished in phases. Dates are YYYY-MM-DD. Returns {element, phases}.",
            json!({"name": {"type":"string"}, "before": id("Optional phase to insert before"), "start_date": {"type":"string","description":"YYYY-MM-DD"}, "end_date": {"type":"string","description":"YYYY-MM-DD"}}), &["name"]),
        tool("set_phase", "Rename a phase, move it to `position` (0 = first) or change its dates (\"\" clears a date). Fails with ferro.model.invalid_phase_order if some element would be demolished before it is created.",
            json!({"phase": id("Phase id"), "name": {"type":"string"}, "position": {"type":"integer","minimum":0}, "start_date": {"type":"string"}, "end_date": {"type":"string"}}), &["phase"]),
        tool("delete_phase", "Delete a phase. A phase used by elements needs `merge_into`: the phase just before or after it, which its elements then use (Revit: combine with previous / next).",
            json!({"phase": id("Phase id"), "merge_into": id("Neighbouring phase that takes over its elements")}), &["phase"]),
        tool("set_element_phase", "Set the phase elements are created in and / or demolished in (Revit Phase Created / Phase Demolished). Omit a field to keep it, null clears it. Demolished must be the same phase as created or later. Elements without a created phase count as existing in every phase.",
            json!({"elements": ids("Element ids (walls, floors, doors, windows, Forms)"), "created": {"type":["integer","null"],"description":"Phase id"}, "demolished": {"type":["integer","null"],"description":"Phase id"}}), &["elements"]),
        tool("set_renovation_status", "Simple renovation mode (ArchiCAD-like): mark elements existing, to be demolished, or new. Uses the first and last phase; creates \"Existing\" and \"New Construction\" if the project has fewer than two phases.",
            json!({"elements": ids("Element ids"), "status": {"type":"string","enum":["existing","demolish","new"]}}), &["elements", "status"]),
        tool("get_phase_quantities", "Quantities in the view of a phase, per category split by status (existing / new / demolished / temporary): count, volume (m³) and area (m²; floors plan area, walls gross length × height). The basis for demolition and new-build costs. A cut relationship made in a phase (an opening in an existing wall) counts the removed part as demolished volume in that phase; before it the element is uncut. `phase` defaults to the last phase.",
            json!({"phase": id("Phase id (default: last phase)")}), &[]),
        // Relationships (ADR 0004 §5).
        tool("create_relationship", "Link elements with a relationship row (stored as data, saved, undoable). Order of `elements` by kind: join [first, second] (Revit Join Geometry between walls, floors and Forms: first wins where they overlap, second shows its body minus first's, regenerated through the kernel; between two walls whose ends meet it makes a butt corner where first runs through), cut [cutter, cut] (non-destructive void: the cut element, a wall, floor or Form, shows its body minus the cutter's, regenerated when either changes; a Form used only as a cutter becomes a hidden void), host [host, hosted], attach [attached, target], bounds [space, boundary], connect [a, b], aggregate [whole, part, ...], drive [model curve, wall] (the wall's location curve follows the model curve, which must be one horizontal line or arc; editing the wall's curve directly removes the row with the warning ferro.model.drive_removed). Only elements with geometry. `phase`: the phase it is made in. Returns {relationship: uid}. Fails with ferro.model.invalid_relationship, missing_element or duplicate_relationship.",
            json!({"kind": {"type":"string","enum":["join","cut","host","attach","bounds","connect","aggregate","drive"]}, "elements": ids("Element ids, ordered as the kind says"), "phase": id("Optional phase id")}), &["kind", "elements"]),
        tool("delete_relationship", "Remove a relationship row by uid; the elements stay. Deleting an element removes its rows automatically.",
            json!({"relationship": {"type":"string","description":"Relationship uid (from create_relationship or list_relationships)"}}), &["relationship"]),
        tool("set_relationship", "Change a relationship row in place (its uid stays): `elements` replaces the linked elements, or `reverse: true` swaps a two-element row; for a join that is Revit's Switch Join Order (the other element wins). Returns {relationship, elements}. Fails with ferro.model.invalid_uid, missing_relationship, invalid_relationship, missing_element or duplicate_relationship.",
            json!({"relationship": {"type":"string","description":"Relationship uid"}, "elements": ids("New element ids, ordered as the kind says"), "reverse": {"type":"boolean","description":"Swap the two elements (Switch Join Order)"}}), &["relationship"]),
        // Design options (ADR 0006) and change lists (M5-26).
    ]
    .into_iter()
    .chain(design_option::tools())
    .chain(structure::tools())
    .chain(mep::tools())
    .chain(vec![
        tool("list_relationships", "Relationship rows, all or those linking `element`: [{relationship, kind, elements, phase}].",
            json!({"element": id("Optional element id")}), &[]),
        // Views (D-33, M5-22).
        tool("create_view", "Create a view (Revit View): `view_3d` (camera, optional section plane / section box), `plan_view` (needs `level`; cut at view_range.cut_height above it, default 1200 mm) or `section_view` (needs `section_plane`; shows `depth` beyond it, default 10 m). View names are unique. A view keeps camera, display style, hidden elements / tags and its phase; the Ferro app shows the active view. Returns {element}.",
            view_props(json!({"name": {"type":"string"}, "view_type": {"type":"string","enum":["view_3d","plan_view","section_view"]}, "level": id("Level of a plan view")})), &["name", "view_type"]),
        tool("set_view", "Change a view. Omit a field to keep it. `section_plane`, `section_box` and `phase` accept null to clear (a section view keeps its plane). `hide` / `unhide` add / remove elements from the view's hidden list (`unhide_all` empties it first); `hidden_tags` replaces the tags hidden in the view. `design_options` replaces the design option combination the view shows: at most one option per option set (stored sorted); a set not named shows its primary option, and [] shows every set's primary. Deleting an element removes it from every view; closing a design option (accept / delete) removes it from every view's list. `work_plane` sets the view's work plane (a work plane id; null clears it, ferro.model.wrong_type for another element); deleting the work plane clears it from every view. Fails with ferro.model.invalid_view (a design_options id that is not an open design option, or two options of one set).",
            view_props(json!({"view": id("View id"), "work_plane": {"type":["integer","null"],"description":"Work plane id for this view (null clears it)"}, "name": {"type":"string"}, "hide": ids("Elements to hide in the view"), "unhide": ids("Elements to show again"), "unhide_all": {"type":"boolean"}, "hidden_tags": {"type":"array","items":{"type":"string"},"description":"Tags whose elements are not shown"}, "design_options": ids("Design option ids shown in the view, at most one per option set ([] = primaries)")})), &["view"]),
        tool("delete_view", "Delete a view (deleting a level also deletes its plan views).",
            json!({"view": id("View id")}), &["view"]),
        // Work planes (ADR 0037).
        tool("create_work_plane", "Create a work plane (Revit Set Work Plane / SketchPlane): the plane new elements are drawn on. `host` is exactly one of {level: id}, {reference_plane: id}, {face: {element, face}} (a planar face; it follows the face), {plane: {origin, x_axis, y_axis}} (an explicit frame) or {points: [a, b, c]} (through three points, x along a to b). `offset` moves it along its normal. With `view`, it also becomes that view's work plane in the same undo step. Without `name` it takes the host's name, made unique (L1, then L1 2); a blank name fails with ferro.model.invalid_name. Returns {element, plane {origin, x_axis, y_axis}}. Fails with ferro.work_plane.degenerate (collinear points, a zero or parallel axis), ferro.work_plane.host_not_planar (a curved face), ferro.work_plane.name_taken, ferro.model.invalid_name, ferro.reference.invalid (a face not in the element), ferro.model.not_found, ferro.model.not_a_level, ferro.model.wrong_type, ferro.model.not_a_view.",
            json!({"host": work_plane_host(), "offset": length(), "name": {"type":"string"}, "view": id("Optional view: make this its work plane")}), &["host"]),
        tool("set_work_plane", "Change a work plane: name, host (as create_work_plane) or offset; omitted fields keep their value. The plane is resolved again from the host (a face host becomes exact again). Returns {element, plane}. Fails as create_work_plane (a blank name: ferro.model.invalid_name), and with ferro.model.wrong_type when work_plane is not a work plane.",
            json!({"work_plane": id("Work plane id"), "name": {"type":"string"}, "host": work_plane_host(), "offset": length()}), &["work_plane"]),
        tool("load_family", "Load a loadable family (ADR 0013) into the project, or reload one with the same uid. `family` is the .ffa content: {family: definition, types: catalog}; hosts that read files also take `path` (an .ffa file) or `library` (a library id) instead. `types` picks catalog types (default all). A reload keeps instance uids; `values`: keep (default, the project's type values) or overwrite (the file's). Values of removed parameters are dropped with warning ferro.family.parameter_dropped; if any instance fails to regenerate the load is rolled back. Doors, windows, furniture and generic models can be placed. Fails with ferro.family.category_not_loadable, invalid_definition, name_conflict (use as_name), duplicate_type_name, unknown_reference and the regeneration codes (formula_syntax, formula_units, formula_invalid, parameter_cycle, plane_cycle, invalid_profile, empty_form, value_out_of_range). Returns {family, types, reloaded}.",
            json!({"family": {"type":"object","description":"The .ffa content: {family: {uid, name, category, host, version, parameters, reference_planes, forms, symbolic_lines, host_cut}, types: [{name, values}]}; symbolic_lines as get_family returns them"}, "path": {"type":"string","description":"An .ffa file (hosts that read files)"}, "library": {"type":"string","description":"A library id, e.g. standard/doors/basic_door (hosts that read files)"}, "types": {"type":"array","items":{"type":"string"},"description":"Catalog type names to load (default all)"}, "values": {"type":"string","enum":["keep","overwrite"]}, "as_name": {"type":"string","description":"Load under another name"}}), &[]),
        tool("create_family_type", "Create a type of a loaded family (Revit Duplicate): from `from_type` when given, else the catalog type of that name, else the defaults; then `values` by parameter name (lengths in mm or with units like \"0.9m\", angles in degrees). Fails with ferro.family.not_a_family, duplicate_type_name, unknown_reference, ferro.model.read_only_parameter (a parameter with a formula). Returns {element}.",
            json!({"family": id("Family id"), "name": {"type":"string"}, "values": family_values_schema(), "from_type": id("Type to copy")}), &["family", "name"]),
        tool("set_family_type", "Edit a family type in place (Revit Edit Type): rename it and / or set type parameter values by name (null resets to the default). Every instance regenerates in the same step; a value that makes any instance fail rolls back (e.g. ferro.family.value_out_of_range). Returns {element, instances}.",
            json!({"type": id("Family type id"), "name": {"type":"string"}, "values": family_values_schema()}), &["type"]),
        tool("place_family_instance", "Place one instance of a family type at `point`. Give `type`, or `family` + `type_name` (a catalog type not loaded yet is created). Hosts follow the family: level-based (z = level + offset; offset defaults to point z above the level), work_plane / face (`host` {element, face}), wall (`host` {element}: position along the wall from point, offset above the wall base, e.g. a window sill; a door or window cuts the wall), floor / ceiling / roof (`host` {element}). rotation in degrees about Z; flip_hand / flip_facing mirror the family. Fails with ferro.family.not_a_family, category_not_loadable, host_required, wrong_host, the regeneration codes, and for doors and windows ferro.opening.outside_host / too_tall / overlap / curved_host. `connect` joins the new instance's connectors to other MEP elements in the same undo step, by the connect_mep rules (each {connector: index in the family's definition order, target}); if any pair fails with its ferro.mep.* code (e.g. cannot_connect, connector_in_use), nothing is placed. Returns {element, type}.",
            json!({"type": id("Family type id"), "family": id("Family id (with type_name)"), "type_name": {"type":"string"}, "point": point("Insertion point"), "rotation": {"type":["number","string"],"description":"Degrees about Z"}, "up": {"type":"array","items":{"type":"number"},"minItems":3,"maxItems":3,"description":"Up direction [x, y, z] of a work-plane family placed without a host (model coordinates, any non-zero length); tilts the instance, e.g. a valve on a sloped pipe"}, "host": {"type":"object","description":"{element, face?}"}, "level": id("Level id"), "offset": length(), "values": family_values_schema(), "flip_facing": {"type":"boolean"}, "flip_hand": {"type":"boolean"}, "name": {"type":"string"}, "connect": {"type":"array","description":"Connections made with the placement (ADR 0019 §12.3)","items":{"type":"object","properties":{"connector":{"type":"integer","minimum":0,"description":"Connector of the new instance (family definition order)"},"target": mep::connector_ref("What it connects to")},"required":["connector","target"]}}}), &["point"]),
        tool("set_family_instance", "Change a family instance: re-host it where it is (`host` {element, face?}), flip it (flip_hand, flip_facing) or set instance values by parameter name (null resets). Move it with move_elements; change its type with set_element_type. Returns {element}.",
            json!({"element": id("Family instance id"), "host": {"type":"object","description":"{element, face?}"}, "flip_facing": {"type":"boolean"}, "flip_hand": {"type":"boolean"}, "values": family_values_schema()}), &["element"]),
        tool("get_family", "A loaded family as .ffa JSON: {format, format_version (2), family, types} with the project's type values (loaded types first, then catalog types not loaded). `family` carries its forms and its symbolic_lines: 2D lines drawn only in plan (u = local X, v = local Y) or front (u = local X, v = local Z) views, never in the body; each {name, plane: plan | front, points: [[u, v] or {at: [u, v], through: [u, v]} for a 3-point arc], closed?, dashed?, visible? (a yes/no parameter name), detail? (coarse | medium | fine)}, coordinates as plane names or formulas in mm; the key is left out when there are none. Edit it and pass it back to load_family.",
            json!({"family": id("Family, family type or family instance id")}), &["family"]),
        tool("list_library_families", "The family library (read-only): the families shipped with Ferro and the user library ~/.ferro/families, one entry per family uid (a user family overrides the bundled one). Filters: `query` words that must all appear in the name, id or category (any case), `category` (e.g. doors, windows, furniture), `host`. Each family: id (pass it to load_family as `library`), uid, name, category, host, version, source (bundled | user), pack, types [{name, width, height in mm}], preview (PNG data URL), project_version (the loaded version, if any) and update_available (the library version is higher; nothing is reloaded until you call load_family). Files that cannot be read are listed in `failures` {path, code, message} and skipped. Returns {families, failures}.",
            json!({"query": {"type":"string","description":"Search words, e.g. \"door 900\""}, "category": {"type":"string","description":"Category name, e.g. doors"}, "host": {"type":"string","enum":["level","work_plane","face","wall","floor","ceiling","roof"]}}), &[]),
        tool("create_roof_type", "Create a roof type: one layer of `thickness` (+ optional material id) or `layers` listed from top to bottom, each {function, thickness, material?}. Returns {element}.",
            json!({"name": {"type":"string"}, "thickness": length(), "material": id("Optional material id"), "layers": layers()}), &["name"]),
        tool("set_roof_type", "Edit a roof type in place (layers from top to bottom), like set_floor_type: same id and uid, every roof of this type regenerates. Returns {element, instances}.",
            json!({"roof_type": id("Roof type id"), "name": {"type":"string"}, "thickness": length(), "material": id("Optional material id (with thickness)"), "layers": layers()}), &["roof_type"]),
        tool("create_roof", "Create a roof (Revit roof by footprint / by extrusion). By footprint: `points` [x, y] give a convex plan outline (e.g. the outer faces of the walls); every edge defines a slope (hip roof) unless `edges` sets defines_slope false for some (two opposite gable edges = gable roof, one sloped edge = shed, none = flat). The underside of each sloped plane passes through its edge at the roof base (level elevation + base_offset); the type thickness sits on top. overhang reaches past the edges; cut_off cuts the roof flat at that height above the base. By extrusion: `profile` points [x, y, z] (z above the roof base) in one vertical plane give the top of the roof as an open chain, swept from extrusion_start to extrusion_end along the horizontal normal on the right of the chain (first to last point). Defaults: slope 30 degrees, overhang 0, type \"Generic - 300mm\". Fails with ferro.roof.open_footprint, ferro.roof.self_intersecting, ferro.roof.concave_footprint (split into convex roofs), ferro.roof.no_slope, ferro.roof.profile_closed, ferro.roof.zero_depth, ferro.geom.not_planar, ferro.geom.short_curve. Returns {element}.",
            json!({"points": {"type":"array","items": point("Footprint vertex (z ignored)"), "minItems": 3}, "edges": envelope::roof_edges(), "slope": envelope::slope(), "overhang": length(), "cut_off": length(),
                   "profile": {"type":"array","items": point("Profile point [x, y, z]"), "minItems": 2}, "extrusion_start": length(), "extrusion_end": length(),
                   "level": id("Base level id"), "base_offset": length(), "roof_type": id("Optional roof type id"), "name": {"type":"string"}}), &[]),
        tool("set_roof", "Change a roof; omitted fields keep their value. points replaces the footprint (edge settings kept when the count matches, else every edge slopes); edges replaces the edge settings (e.g. [{}, {\"defines_slope\": false}, {}, {\"defines_slope\": false}] turns a hip into a gable); slope sets every slope-defining edge; overhang sets every edge; cut_off null removes the cut-off. profile, extrusion_start, extrusion_end edit a roof by extrusion. Returns {element}. `level` moves it to another level with its offsets kept (Revit Base Constraint).",
            json!({"roof": id("Roof id"), "level": crate::set_level(), "points": {"type":"array","items": point("Footprint vertex"), "minItems": 3}, "edges": envelope::roof_edges(), "slope": envelope::slope(), "overhang": length(), "cut_off": {"type":["number","string","null"],"description":"Length, or null to remove"},
                   "profile": {"type":"array","items": point("Profile point [x, y, z]"), "minItems": 2}, "extrusion_start": length(), "extrusion_end": length(), "base_offset": length()}), &["roof"]),
        tool("create_ceiling_type", "Create a ceiling type: one layer of `thickness` (+ optional material id) or `layers` listed from top to bottom. Returns {element}.",
            json!({"name": {"type":"string"}, "thickness": length(), "material": id("Optional material id"), "layers": layers()}), &["name"]),
        tool("set_ceiling_type", "Edit a ceiling type in place (layers from top to bottom), like set_floor_type: same id and uid, every ceiling of this type regenerates. Returns {element, instances}.",
            json!({"ceiling_type": id("Ceiling type id"), "name": {"type":"string"}, "thickness": length(), "material": id("Optional material id (with thickness)"), "layers": layers()}), &["ceiling_type"]),
        tool("create_ceiling", "Create a ceiling from a plan outline (points [x, y], e.g. a room's inner wall faces), optional holes. Its underside sits at level elevation + offset (default 2700 mm) and it extends up by the type thickness (default type \"Generic - 25mm\"); slope tilts it from one outline edge. Fails with ferro.ceiling.open_outline, ferro.ceiling.slope_edge. Returns {element}.",
            json!({"points": {"type":"array","items": point("Vertex (z ignored)"), "minItems": 3}, "holes": {"type":"array","items":{"type":"array","items": point("Vertex")}}, "level": id("Level id"), "offset": length(), "slope": envelope::edge_slope(), "ceiling_type": id("Optional ceiling type id"), "name": {"type":"string"}}), &["points"]),
        tool("set_ceiling", "Change a ceiling's outline (points [x, y]), holes, offset or slope (null = flat). Omitted fields keep their value. Returns {element}. `level` moves it to another level with its offsets kept (Revit Base Constraint).",
            json!({"ceiling": id("Ceiling id"), "level": crate::set_level(), "points": {"type":"array","items": point("Vertex"), "minItems": 3}, "holes": {"type":"array","items":{"type":"array","items": point("Vertex")}}, "offset": length(), "slope": envelope::edge_slope()}), &["ceiling"]),
        // Circulation and rooms (ADR 0015 §5).
        tool("create_stair_type", "Create a stair type (Revit stair type): code limits max_riser (default 180 mm) and min_tread (250 mm) that make a stair warn ferro.stair.too_steep, target tread_depth (280 mm) for laying out runs, run_thickness (waist, 150 mm), landing_thickness (200 mm), optional stringers (stringer_width + stringer_depth together). Returns {element}.",
            json!({"name": {"type":"string"}, "max_riser": length(), "min_tread": length(), "tread_depth": length(), "run_thickness": length(), "landing_thickness": length(), "stringer_width": length(), "stringer_depth": length(), "material": id("Material id")}), &["name"]),
        tool("set_stair_type", "Edit a stair type in place (ADR 0018): same id and uid, every stair of this type regenerates (and warns ferro.stair.too_steep against the new limits). Omitted fields keep their value. stringer_width / stringer_depth change the stringers (give both on a type without stringers); monolithic true removes them. Fails with ferro.model.wrong_type, invalid_name, duplicate_name, invalid_parameter_value, not_a_material. Returns {element, instances}.",
            json!({"stair_type": id("Stair type id"), "name": {"type":"string"}, "max_riser": length(), "min_tread": length(), "tread_depth": length(), "run_thickness": length(), "landing_thickness": length(), "stringer_width": length(), "stringer_depth": length(), "monolithic": {"type":"boolean"}, "material": id("Material id")}), &["stair_type"]),
        tool("create_stair", "Create a stair by component (Revit Stairs with runs and landings). Each run goes from start to end in plan (z ignored), walked upwards; give mid for a spiral (arc) run. Runs climb in order from the level + base_offset to top_level + top_offset, or height (default 3 m). Risers: riser_count, or omitted / 0 = height / the type's max riser, rounded up; they are spread over the runs by length. Landings between runs are automatic, or landings[i] = {type: outline, outline: [[x,y],...]}. Warns ferro.stair.too_steep when a riser is above the type's max or a tread under its min. Returns {element, risers, riser_height_mm, runs: [{risers, tread_mm}]}. Fails with ferro.stair.invalid_run, no_height, too_few_risers, run_overlap.",
            json!({"runs": {"type":"array","minItems":1,"items":{"type":"object","properties":{"start": point("Run start"), "end": point("Run end"), "mid": point("A point on a spiral run"), "width": length(), "location_line": {"type":"string","enum":["center","left","right"]}},"required":["start","end"]}},
                   "landings": {"type":"array","items":{"type":"object","properties":{"type":{"type":"string","enum":["auto","outline"]},"outline":{"type":"array","items": point("Landing corner")}},"required":["type"]}},
                   "level": id("Base level id"), "base_offset": length(), "height": length(), "top_level": id("Top level id"), "top_offset": length(), "riser_count": {"type":"integer","minimum":0}, "stair_type": id("Stair type id"), "name": {"type":"string"}}), &["runs"]),
        tool("set_stair", "Change a stair; omitted fields keep their value. runs replaces every run (landings every landing); run + run_width changes the width of one run (0 = first). riser_count 0 derives the count again. height makes the top unconnected; top_level attaches it. Railings on the stair follow it. Returns as create_stair. `level` moves it to another level with its offsets kept (Revit Base Constraint).",
            json!({"stair": id("Stair id"), "level": crate::set_level(), "runs": {"type":"array","items":{"type":"object","properties":{"start": point("Run start"), "end": point("Run end"), "mid": point("A point on a spiral run"), "width": length(), "location_line": {"type":"string","enum":["center","left","right"]}},"required":["start","end"]}},
                   "landings": {"type":"array","items":{"type":"object"}}, "run": {"type":"integer","minimum":0}, "run_width": length(), "base_offset": length(), "height": length(), "top_level": id("Top level id"), "top_offset": length(), "riser_count": {"type":"integer","minimum":0}}), &["stair"]),
        tool("create_railing_type", "Create a railing type: height of the top rail's top above the rail line it follows (default 1000 mm), top_rail_diameter (50 mm), square baluster_width (20 mm) and baluster_spacing between centres (120 mm). Returns {element}.",
            json!({"name": {"type":"string"}, "height": length(), "top_rail_diameter": length(), "baluster_width": length(), "baluster_spacing": length(), "material": id("Material id")}), &["name"]),
        tool("set_railing_type", "Edit a railing type in place (ADR 0018): same id and uid, every railing of this type regenerates. Omitted fields keep their value: height, top_rail_diameter, baluster_width, baluster_spacing (not below the baluster width), material. Fails with ferro.model.wrong_type, invalid_name, duplicate_name, invalid_parameter_value, not_a_material. Returns {element, instances}.",
            json!({"railing_type": id("Railing type id"), "name": {"type":"string"}, "height": length(), "top_rail_diameter": length(), "baluster_width": length(), "baluster_spacing": length(), "material": id("Material id")}), &["railing_type"]),
        tool("create_railing", "Create a railing (top rail and balusters): along points (z relative to the level; closed closes the loop), or on a host: a stair (along its runs and landings) or a floor (around its edge), on side left / right (looking up the stair), offset in from the host's edge (default 50 mm). A hosted railing follows its host and is deleted with it. Returns {element}. Fails with ferro.railing.too_short or ferro.railing.no_host.",
            json!({"points": {"type":"array","items": point("Rail point")}, "closed": {"type":"boolean"}, "host": id("Stair or floor id"), "side": {"type":"string","enum":["left","right"]}, "offset": length(), "level": id("Level id"), "railing_type": id("Railing type id"), "name": {"type":"string"}}), &[]),
        tool("set_railing", "Change a railing; omitted fields keep their value. points gives it its own rail (detached from any host); host puts it on a stair or floor. side and offset place a hosted railing. `level` moves it to another level with its offsets kept (Revit Base Constraint); a railing on a stair or floor takes its level from its host (ferro.model.level_from_host).",
            json!({"railing": id("Railing id"), "level": crate::set_level(), "points": {"type":"array","items": point("Rail point")}, "closed": {"type":"boolean"}, "host": id("Stair or floor id"), "side": {"type":"string","enum":["left","right"]}, "offset": length()}), &["railing"]),
        tool("create_room", "Place a room at a point (z ignored) on a level (Revit Room): its boundary comes from the room-bounding walls, columns and room separation lines around the point (parameter ferro.element.room_bounding turns an element off) and follows them; area and volume are computed. Upper limit: top_level + top_offset, else height (default 3 m). A point in no closed region still makes the room, with the warning ferro.room.not_enclosed; a second room in a region warns ferro.room.redundant. Returns {element, enclosed, area_mm2, bounded_by}.",
            json!({"point": point("Placement point"), "level": id("Level id"), "base_offset": length(), "height": length(), "top_level": id("Upper limit level id"), "top_offset": length(), "name": {"type":"string","description":"Default Room"}, "number": {"type":"string","description":"Default: next number"}}), &["point"]),
        tool("set_room", "Change a room; omitted fields keep their value: point (may put it in another region), base_offset, upper limit (height or top_level + top_offset), number. Rename with set_name. `level` moves it to another level with its offsets kept (Revit Base Constraint).",
            json!({"room": id("Room id"), "level": crate::set_level(), "point": point("Placement point"), "base_offset": length(), "height": length(), "top_level": id("Upper limit level id"), "top_offset": length(), "number": {"type":"string"}}), &["room"]),
        tool("create_room_separation_lines", "Draw room separation lines through points on a level (Revit Room Separator): one element per segment; closed adds the closing line. They split and close rooms like walls. Returns {elements}.",
            json!({"points": {"type":"array","items": point("Point"), "minItems": 2}, "closed": {"type":"boolean"}, "level": id("Level id")}), &["points"]),
        annotation::create_text_note(),
        annotation::set_text_note(),
        annotation::create_text_note_type(),
        annotation::set_text_note_type(),
        annotation::create_dimension(),
        annotation::set_dimension(),
        annotation::create_dimension_type(),
        annotation::set_dimension_type(),
        annotation::create_annotation_tag(),
        annotation::create_annotation_tags(),
        annotation::set_annotation_tag(),
        annotation::create_annotation_tag_type(),
        annotation::set_annotation_tag_type(),
        // App-only (needs the Ferro app open, through Ferro Link).
        tool("get_selection", "Elements the user has selected in the Ferro app, with their summaries. Use it for requests like \"make the selected wall taller\".", json!({}), &[]),
        tool("select_elements", "Select elements in the Ferro app so the user sees what you mean.", json!({"elements": ids("Element ids (empty clears)")}), &["elements"]),
        // Revit link (used by the Ferro add-in for Revit).
        tool("get_document_version", "Version number of the open document; it increases with every change. Revit polls it to pull changes live.", json!({}), &[]),
        tool("revit_plan", "Ferro → Revit: the operations (in feet) that bring a Revit model up to date. `state` lists the Revit elements already tagged with Ferro uids and their signatures.",
            json!({"state": {"type":"object","description":"{elements: [{ferro_uid, unique_id, signature}]}"}}), &[]),
        tool("revit_import", "Revit → Ferro: apply a snapshot of the Revit model (levels, types, walls, floors, doors, windows; lengths in feet). Returns the Ferro uids of created elements.",
            json!({"snapshot": {"type":"object"}}), &["snapshot"]),
        // Read-only and session tools.
        tool("list_elements", "Summarise the model: id, uid, name, category, level, faces, area (m²), volume (m³). Optional category filter. `combination` shows the model as seen with design options (elements added by an option carry design_option).",
            json!({"category": {"type":"string"}, "combination": design_option::combination_schema("Optional view (default: the shared model)")}), &[]),
        tool("get_element", "Full detail of one element, including each face id with its normal, area and centre (use for push_pull_face). An element whose body is a Form (a free Form, or one switched to direct geometry) also lists edges: each edge id with faces (the two face ids on its sides: faces[0] is the face whose boundary runs start_mm -> end_mm, faces[1] the other, null for an open side), vertices (its two vertex ids), start_mm, end_mm, soft and hidden (use for the edge tools and move_geometry). Edges and their face ids are the drawn body's, before any cut relationship; faces lists the body as cut, so a cut Form can show faces that no edge names and edges naming faces it does not list. An edge keeps its id while its two vertices stay; a command that splits or joins edges (imprint_face, merge_coplanar_faces, booleans) makes new ids, so read edges again after one.",
            json!({"element": id("Element id")}), &["element"]),
        tool("undo", "Undo the last change.", json!({}), &[]),
        tool("redo", "Redo the last undone change.", json!({}), &[]),
        tool("get_journal", "Recent history: who changed what, with which commands.", json!({"limit":{"type":"integer"}}), &[]),
    ])
    .chain(model_curve_tail())
    .map(with_option_argument)
    .map(with_workset_argument)
    .collect()
}

/// The model curve tools, listed after the others.
fn model_curve_tail() -> Vec<Value> {
    model_curve::tools()
}

/// Command tools that create elements take an optional `workset`: the new
/// elements go to that user workset (ADR 0020 §2.5).
fn with_workset_argument(mut t: Value) -> Value {
    if t["name"].as_str().is_some_and(creates_elements) {
        if let Some(p) = t["inputSchema"]["properties"].as_object_mut() {
            p.insert(
                "workset".into(),
                json!({"type": "integer", "description": WORKSET_DOC}),
            );
        }
    }
    t
}

/// Schema text of the `workset` argument of creating commands.
pub const WORKSET_DOC: &str = "User workset the new elements go to. Omitted: the active workset in the Ferro app, else the project's default workset. Ignored inside a design option and in a project that is not workshared";

/// Whether the command tool `name` creates elements and so takes
/// `workset` (`create_*`, `place_*`, `copy_*`, `load_*` commands except
/// those that create worksets, views, phases or option sets).
pub fn creates_elements(name: &str) -> bool {
    AnyCommand::NAMES.contains(&name)
        && ["create_", "place_", "copy_", "mirror_"]
            .iter()
            .any(|p| name.starts_with(p))
        && !matches!(
            name,
            "create_workset"
                | "create_view"
                | "create_phase"
                | "create_option_set"
                | "create_design_option"
                | "create_relationship"
        )
}

/// Apply the user's active workset (ADR 0020 §2.5): when `name` creates
/// elements and `args` names no `workset`, the returned arguments name
/// `active` (`None` leaves them unchanged: the default workset).
pub fn with_default_workset(name: &str, args: &Value, active: Option<ElementId>) -> Value {
    let mut args = args.clone();
    if let (true, Some(w), Some(m)) = (creates_elements(name), active, args.as_object_mut()) {
        if m.get("workset").is_none_or(Value::is_null) {
            m.insert("workset".into(), json!(w.0));
        }
    }
    args
}

/// `list_worksets`: the user worksets in order with their element counts.
fn list_worksets(doc: &Document) -> Value {
    let default = doc.default_workset();
    let rows: Vec<Value> = doc
        .worksets()
        .iter()
        .map(|e| {
            let n = doc.elements().filter(|x| x.workset == Some(e.id)).count();
            let vis = e.as_workset().is_none_or(|w| w.visible_by_default);
            json!({"workset": e.id, "name": e.name, "default": default == Some(e.id), "visible_by_default": vis, "kind": "user", "elements": n})
        })
        .collect();
    json!({"worksets": rows})
}

/// Every command tool takes an optional `in_design_option`: run it inside
/// that design option (the change goes into the option's layer, the shared
/// model is untouched).
fn with_option_argument(mut t: Value) -> Value {
    let is_command = t["name"]
        .as_str()
        .is_some_and(|n| AnyCommand::NAMES.contains(&n) && !DESIGN_OPTION_COMMANDS.contains(&n));
    if is_command {
        if let Some(p) = t["inputSchema"]["properties"].as_object_mut() {
            p.insert(
                "in_design_option".into(),
                json!({"type": ["integer", "string"], "description": IN_DESIGN_OPTION_DOC}),
            );
        }
    }
    t
}

/// Schema text of the `in_design_option` argument (ADR 0006 implementation
/// note: one target rule for agent commands and scripts).
pub const IN_DESIGN_OPTION_DOC: &str = "Where the change lands: a design option id (the change goes into that option's layer), or \"shared\" for the shared model. Omitted (or null): the option the user is editing in the Ferro app, else the shared model";

/// Value of `in_design_option` naming the shared model explicitly.
pub const SHARED: &str = "shared";

/// Whether the command tool `name` takes `in_design_option` (every command
/// except those on option sets themselves).
pub fn runs_in_design_option(name: &str) -> bool {
    AnyCommand::NAMES.contains(&name) && !DESIGN_OPTION_COMMANDS.contains(&name)
}

/// Read an `in_design_option` argument. `Ok(None)`: not given (absent or
/// `null`), so the host's default applies; `Ok(Some(None))`: `"shared"`,
/// the shared model; `Ok(Some(Some(id)))`: that design option. Fails on
/// anything else (a message for the caller).
pub fn design_option_argument(v: Option<&Value>) -> Result<Option<Option<ElementId>>, String> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) if s == SHARED => Ok(Some(None)),
        Some(v) => match v.as_u64() {
            Some(n) => Ok(Some(Some(ElementId(n)))),
            None => Err(format!(
                "in_design_option must be a design option id or \"{SHARED}\", not {v}"
            )),
        },
    }
}

/// Apply the default target of a command tool call (ADR 0006: while the
/// user edits a design option, agent commands and scripts go into it):
/// when `name` runs in design options and `args` names no target, the
/// returned arguments name `default` (`None` leaves them unchanged, so the
/// command lands in the shared model). An explicit id or `"shared"` is kept.
/// Also returns where the call will land (`None` = the shared model), or
/// an error message when `in_design_option` is malformed.
pub fn with_default_design_option(
    name: &str,
    args: &Value,
    default: Option<ElementId>,
) -> Result<(Value, Option<ElementId>), String> {
    if !runs_in_design_option(name) {
        return Ok((args.clone(), None));
    }
    match design_option_argument(args.get("in_design_option"))? {
        Some(target) => Ok((args.clone(), target)),
        None => {
            let mut args = args.clone();
            if let (Some(o), Some(m)) = (default, args.as_object_mut()) {
                m.insert("in_design_option".into(), json!(o.0));
            }
            Ok((args, default))
        }
    }
}

/// Commands on option sets themselves, which cannot run inside an option.
const DESIGN_OPTION_COMMANDS: [&str; 8] = [
    "create_option_set",
    "set_option_set",
    "delete_option_set",
    "create_design_option",
    "set_design_option",
    "delete_design_option",
    "accept_design_option",
    "apply_changes",
];

/// Convert agent-friendly arguments to kernel units.
pub fn normalize(args: &Value) -> Result<Value, String> {
    let mut obj = args.as_object().cloned().unwrap_or_default();
    for &f in LENGTH_FIELDS {
        if let Some(v) = obj.get(f).cloned() {
            obj.insert(f.into(), json!(parse_length(&v, f)?));
        }
    }
    for &f in POINT_FIELDS {
        if let Some(v) = obj.get(f).cloned() {
            // An MEP connector reference ({element, connector}) is not a
            // point (ADR 0019 §9).
            if v.get("element").is_some() {
                continue;
            }
            obj.insert(f.into(), parse_point(&v, f)?);
        }
    }
    if let Some(Value::Array(pts)) = obj.get("points").cloned() {
        let conv = pts
            .iter()
            .map(|p| parse_point(p, "points"))
            .collect::<Result<Vec<_>, _>>()?;
        obj.insert("points".into(), Value::Array(conv));
    }
    if let Some(Value::Array(holes)) = obj.get("holes").cloned() {
        let mut conv = Vec::new();
        for h in holes {
            let Value::Array(pts) = h else {
                return Err("holes must be lists of points".into());
            };
            conv.push(Value::Array(
                pts.iter()
                    .map(|p| parse_point(p, "holes"))
                    .collect::<Result<Vec<_>, _>>()?,
            ));
        }
        obj.insert("holes".into(), Value::Array(conv));
    }
    if let Some(Value::Array(layers)) = obj.get("layers").cloned() {
        let mut conv = Vec::new();
        for l in layers {
            let mut l = l
                .as_object()
                .cloned()
                .ok_or("each layer must be an object")?;
            if let Some(t) = l.get("thickness").cloned() {
                l.insert("thickness".into(), json!(parse_length(&t, "thickness")?));
            }
            conv.push(Value::Object(l));
        }
        obj.insert("layers".into(), Value::Array(conv));
    }
    // Views (M5-22), mirror and align (ADR 0017): points, lengths and the
    // field of view inside nested objects.
    for (key, lengths, points) in [
        ("camera", &[][..], &["eye", "target", "up"][..]),
        ("section_plane", &[][..], &["point", "normal"][..]),
        ("plane", &[][..], &["point", "normal"][..]),
        ("axis", &[][..], &["start", "end"][..]),
        ("reference", &[][..], &["point", "normal", "direction"][..]),
        (
            "target_reference",
            &[][..],
            &["point", "normal", "direction"][..],
        ),
        ("section_box", &[][..], &["min", "max"][..]),
        (
            "view_range",
            &["top", "cut_height", "bottom", "view_depth"][..],
            &[][..],
        ),
    ] {
        let Some(Value::Object(mut inner)) = obj.get(key).cloned() else {
            continue;
        };
        for f in lengths {
            if let Some(v) = inner.get(*f).cloned() {
                inner.insert((*f).into(), json!(parse_length(&v, f)?));
            }
        }
        for f in points {
            if let Some(v) = inner.get(*f).cloned() {
                inner.insert((*f).into(), parse_point(&v, f)?);
            }
        }
        if let Some(v) = inner.get("fov_y").cloned() {
            inner.insert("fov_y".into(), json!(degrees(&v, "fov_y")?));
        }
        obj.insert(key.into(), Value::Object(inner));
    }
    envelope::normalize(&mut obj)?;
    // Stair runs and landing outlines (ADR 0015 §5).
    if let Some(Value::Array(runs)) = obj.get("runs").cloned() {
        let mut conv = Vec::new();
        for r in runs {
            let mut r = r.as_object().cloned().ok_or("each run must be an object")?;
            for f in ["start", "end", "mid"] {
                if let Some(v) = r.get(f).cloned() {
                    r.insert(f.into(), parse_point(&v, f)?);
                }
            }
            if let Some(v) = r.get("width").cloned() {
                r.insert("width".into(), json!(parse_length(&v, "width")?));
            }
            conv.push(Value::Object(r));
        }
        obj.insert("runs".into(), Value::Array(conv));
    }
    if let Some(Value::Array(landings)) = obj.get("landings").cloned() {
        let mut conv = Vec::new();
        for l in landings {
            let mut l = l
                .as_object()
                .cloned()
                .ok_or("each landing must be an object")?;
            if let Some(Value::Array(pts)) = l.get("outline").cloned() {
                let pts = pts
                    .iter()
                    .map(|p| parse_point(p, "outline"))
                    .collect::<Result<Vec<_>, _>>()?;
                l.insert("outline".into(), Value::Array(pts));
            }
            conv.push(Value::Object(l));
        }
        obj.insert("landings".into(), Value::Array(conv));
    }
    annotation::normalize(&mut obj)?;
    model_curve::normalize(&mut obj)?;
    structure::normalize(&mut obj)?;
    mep::normalize(&mut obj)?;
    // Angles are degrees at this edge, radians inside (D-02).
    for f in ["angle", "latitude", "longitude", "rotation"] {
        if let Some(v) = obj.get(f).cloned() {
            let deg = match &v {
                Value::Number(n) => n.as_f64().ok_or(format!("{f} must be a number"))?,
                Value::String(s) => Angle::parse(s)
                    .ok_or(format!("cannot read {f} {s:?}"))?
                    .deg(),
                _ => return Err(format!("{f} must be degrees")),
            };
            obj.insert(f.into(), json!(Angle::from_deg(deg).rad()));
        }
    }
    Ok(Value::Object(obj))
}

/// Degrees (number or text with a unit) → radians.
fn degrees(v: &Value, f: &str) -> Result<f64, String> {
    let deg = match v {
        Value::Number(n) => n.as_f64().ok_or(format!("{f} must be a number"))?,
        Value::String(s) => Angle::parse(s)
            .ok_or(format!("cannot read {f} {s:?}"))?
            .deg(),
        _ => return Err(format!("{f} must be degrees")),
    };
    Ok(Angle::from_deg(deg).rad())
}

fn parse_length(v: &Value, field: &str) -> Result<f64, String> {
    match v {
        Value::Number(n) => n.as_f64().ok_or_else(|| format!("bad number for {field}")),
        Value::String(s) => Length::parse(s)
            .map(|l| l.mm())
            .ok_or_else(|| format!("cannot read length {s:?} for {field}")),
        _ => Err(format!("{field} must be a length")),
    }
}

fn parse_point(v: &Value, field: &str) -> Result<Value, String> {
    // Coordinates accept the same forms as lengths: 1200 or "1.2m".
    let get = |x: &Value| parse_length(x, field);
    match v {
        Value::Array(a) if a.len() == 3 => {
            Ok(json!({"x": get(&a[0])?, "y": get(&a[1])?, "z": get(&a[2])?}))
        }
        Value::Array(a) if a.len() == 2 => {
            Ok(json!({"x": get(&a[0])?, "y": get(&a[1])?, "z": 0.0}))
        }
        Value::Object(o) => Ok(json!({
            "x": get(o.get("x").unwrap_or(&json!(0)))?,
            "y": get(o.get("y").unwrap_or(&json!(0)))?,
            "z": get(o.get("z").unwrap_or(&json!(0)))?,
        })),
        _ => Err(format!("{field} must be [x, y, z]")),
    }
}

fn family_values_schema() -> Value {
    json!({"type": "object", "description": "Values by parameter name: lengths as numbers (mm) or strings with units (\"0.9m\"), angles in degrees, yes / no as booleans, text as strings; null resets one."})
}

/// The family definition behind a family command's arguments.
fn family_of_command<'a>(
    doc: &'a Document,
    name: &str,
    args: &Value,
) -> Option<&'a ferro_core::model::FamilyDefinition> {
    use ferro_core::model::family_type::definition_of;
    let get = |k: &str| {
        args.get(k)
            .and_then(Value::as_u64)
            .and_then(|i| doc.get(ElementId(i)))
    };
    let e = match name {
        "create_family_type" => get("family"),
        "set_family_type" => get("type"),
        "place_family_instance" => get("type").or_else(|| get("family")),
        "set_family_instance" => get("element"),
        _ => None,
    }?;
    definition_of(doc, e)
}

/// Angle values of family commands: degrees at this edge, radians inside
/// (D-02). Other values pass through (lengths in mm or with units are read
/// by the command).
fn family_values_to_core(doc: &Document, name: &str, args: &mut Value) -> Result<(), String> {
    use ferro_core::model::ParameterDataType;
    let Some(def) = family_of_command(doc, name, args) else {
        return Ok(());
    };
    let Some(values) = args.get_mut("values").and_then(Value::as_object_mut) else {
        return Ok(());
    };
    for (k, v) in values.iter_mut() {
        let is_angle = def.parameter(k).is_some_and(|p| {
            p.data_type == ParameterDataType::Quantity(ferro_core::math::QuantitySpec::Angle)
        });
        if is_angle && v.is_number() {
            *v = json!(degrees(v, k)?);
        }
    }
    Ok(())
}

/// `list_library_families`: the library under `roots` (plus the compiled-in
/// families) filtered by `args`, marked against `doc`.
pub fn list_library_families(
    doc: &Document,
    args: &Value,
    roots: &[ferro_io::LibraryRoot],
) -> Result<Value, String> {
    let mut q = args.clone();
    if let Some(o) = q.as_object_mut() {
        o.retain(|k, v| matches!(k.as_str(), "query" | "category" | "host") && !v.is_null());
    }
    let q: ferro_io::LibraryQuery =
        serde_json::from_value(q).map_err(|e| format!("invalid filter: {e}"))?;
    let index = ferro_io::scan_library(roots);
    Ok(json!({
        "families": ferro_io::list_library_families(&index, doc, &q),
        "failures": index.failures,
    }))
}

/// `get_family`: a loaded family as `.ffa` JSON with the project's types.
pub fn get_family(doc: &Document, id: ElementId) -> Result<Value, String> {
    use ferro_core::model::family::{value_from_param, CatalogType};
    use ferro_core::model::family_type::{family_of, types_of};
    let e = doc.get(id).ok_or(format!("element {id} not found"))?;
    let fid = family_of(doc, e).ok_or(format!(
        "{id} is not a family, family type or family instance (ferro.family.not_a_family)"
    ))?;
    let fam = doc
        .get(fid)
        .and_then(|f| f.as_family())
        .ok_or(format!("{fid} is not a family (ferro.family.not_a_family)"))?;
    let def = &fam.family;
    let mut types: Vec<CatalogType> = types_of(doc, fid)
        .iter()
        .map(|t| CatalogType {
            name: t.name.clone().unwrap_or_default(),
            values: def
                .parameters
                .iter()
                .filter_map(|p| {
                    let v = value_from_param(p, t.params.get(&p.key)?)?;
                    Some((p.name.clone(), v.to_family_value()))
                })
                .collect(),
        })
        .collect();
    for c in &fam.catalog {
        if !types.iter().any(|t| t.name == c.name) {
            types.push(c.clone());
        }
    }
    Ok(json!({
        "format": ferro_io::FFA_FORMAT,
        "format_version": ferro_io::FFA_FORMAT_VERSION,
        "family": def,
        "types": types,
    }))
}

/// Failures as JSON for tool results.
pub fn failures_json(f: &[Failure]) -> Value {
    json!(f.iter().map(|x| json!({"severity": x.severity, "code": x.code, "message": x.message, "elements": x.elements})).collect::<Vec<_>>())
}

/// Model summary (`list_elements`).
pub fn summary(doc: &Document, category: Option<&str>) -> Value {
    summary_of(doc, category, None)
}

/// Summary restricted to some elements (selection).
pub fn summary_of(doc: &Document, category: Option<&str>, only: Option<&[ElementId]>) -> Value {
    let items: Vec<Value> = doc
        .elements()
        .filter(|e| category.is_none_or(|c| e.category.to_string() == c))
        .filter(|e| only.is_none_or(|ids| ids.contains(&e.id)))
        .map(|e| {
            let mut m = Map::new();
            m.insert("id".into(), json!(e.id));
            m.insert("uid".into(), json!(e.uid.to_string()));
            m.insert("name".into(), json!(e.name));
            m.insert("category".into(), json!(e.category));
            m.insert("body".into(), json!(e.body.kind()));
            m.insert("level".into(), json!(e.level_id));
            if e.pinned {
                m.insert("pinned".into(), json!(true));
            }
            if e.design_option.is_some() {
                m.insert("design_option".into(), json!(e.design_option));
            }
            if e.phase_created.is_some() || e.phase_demolished.is_some() {
                m.insert("phase_created".into(), json!(e.phase_created));
                m.insert("phase_demolished".into(), json!(e.phase_demolished));
            }
            match &e.body {
                ElementBody::Level(l) => {
                    m.insert("elevation_mm".into(), json!(l.elevation.mm()));
                }
                ElementBody::Form(f) => {
                    // A frozen wall, column… keeps its type (set_geometry_source).
                    if e.type_id.is_some() {
                        m.insert("type".into(), json!(e.type_id));
                    }
                    m.insert("faces".into(), json!(f.body.face_count()));
                    m.insert("closed".into(), json!(f.body.is_closed()));
                    if let Some(ferro_core::ParamValue::Area(a)) = e.param(keys::FORM_AREA) {
                        m.insert("area_m2".into(), json!((a / 1e6 * 1000.0).round() / 1000.0));
                    }
                    if let Some(ferro_core::ParamValue::Volume(v)) = e.param(keys::FORM_VOLUME) {
                        m.insert(
                            "volume_m3".into(),
                            json!((v / 1e9 * 1000.0).round() / 1000.0),
                        );
                    }
                }
                ElementBody::Material(mat) => {
                    let [r, g, b] = mat.color.map(|c| (c * 255.0).round() as u8);
                    m.insert("color".into(), json!(format!("#{r:02x}{g:02x}{b:02x}")));
                    m.insert("roughness".into(), json!(mat.roughness));
                    // Assets as stored (SI units named in each field).
                    if let Ok(Value::Object(all)) = serde_json::to_value(mat) {
                        for (k, v) in all {
                            if k != "color" && k != "roughness" {
                                m.insert(k, v);
                            }
                        }
                    }
                }
                ElementBody::WallType(t) => {
                    m.insert("thickness_mm".into(), json!(t.structure.thickness()));
                    m.insert("layers".into(), json!(t.structure.layers));
                    type_quantities(doc, e.id, &mut m);
                }
                ElementBody::FloorType(t) => {
                    m.insert("thickness_mm".into(), json!(t.structure.thickness()));
                    m.insert("layers".into(), json!(t.structure.layers));
                    type_quantities(doc, e.id, &mut m);
                }
                ElementBody::Wall(w) => {
                    m.insert("type".into(), json!(e.type_id));
                    m.insert("curve".into(), json!(w.curve));
                    m.insert("top".into(), json!(w.top));
                    m.insert("base_offset_mm".into(), json!(w.base_offset.mm()));
                    m.insert("location_line".into(), json!(w.location_line));
                    bim_dims(e, &mut m);
                }
                ElementBody::Floor(f) => {
                    m.insert("type".into(), json!(e.type_id));
                    m.insert("outline_mm".into(), json!(f.outer));
                    m.insert("offset_mm".into(), json!(f.offset.mm()));
                    bim_dims(e, &mut m);
                }
                ElementBody::OptionSet(s) => {
                    m.insert("order".into(), json!(s.order));
                    m.insert("primary".into(), json!(doc.primary_option(e.id)));
                }
                ElementBody::DesignOption(o) => {
                    let c = ferro_core::model::design_option::layer_counts(doc, &o.changes);
                    m.insert("set".into(), json!(e.host_id));
                    m.insert("is_primary".into(), json!(o.is_primary));
                    m.insert("status".into(), json!(o.status.as_str()));
                    m.insert("changes".into(), json!(o.changes.len()));
                    m.insert("added".into(), json!(c.added));
                    m.insert("removed".into(), json!(c.removed));
                    m.insert("overridden".into(), json!(c.overridden));
                }
                ElementBody::Workset(w) => {
                    m.insert("order".into(), json!(w.order));
                    m.insert("visible_by_default".into(), json!(w.visible_by_default));
                    m.insert("default".into(), json!(w.is_default));
                }
                ElementBody::Phase(p) => {
                    m.insert("order".into(), json!(doc.phase_index(e.id)));
                    m.insert("start_date".into(), json!(p.start_date));
                    m.insert("end_date".into(), json!(p.end_date));
                }
                ElementBody::View(v) => {
                    m.insert("view_type".into(), json!(v.view_type));
                    let c = &v.camera;
                    m.insert("camera".into(), json!({"eye": [c.eye.x, c.eye.y, c.eye.z], "target": [c.target.x, c.target.y, c.target.z], "up": c.up, "projection": c.projection, "fov_y_deg": round(c.fov_y.deg())}));
                    m.insert("display_style".into(), json!(v.display_style));
                    m.insert("hidden_elements".into(), json!(v.hidden_elements));
                    m.insert("hidden_tags".into(), json!(v.hidden_tags));
                    m.insert("phase".into(), json!(v.phase));
                    m.insert("phase_filter".into(), json!(v.phase_filter));
                    m.insert("design_options".into(), json!(v.design_options));
                    m.insert("scale".into(), json!(v.scale));
                    m.insert("detail_level".into(), json!(v.detail_level));
                    m.insert("hidden_categories".into(), json!(v.hidden_categories));
                    m.insert("worksharing_display".into(), json!(v.worksharing_display));
                    m.insert("workset_visibility".into(), json!(v.workset_visibility));
                    if v.has_crop() {
                        m.insert("crop_region".into(), json!(v.crop_region));
                        m.insert("crop_view".into(), json!(v.crop_view));
                        m.insert("show_crop_region".into(), json!(v.show_crop_region));
                    } else {
                        m.insert("section_box_active".into(), json!(v.section_box_active));
                    }
                }
                ElementBody::Opening(o) => {
                    m.insert("host".into(), json!(e.host_id));
                    m.insert("kind".into(), json!(o.kind));
                    m.insert("position_mm".into(), json!(o.position.mm()));
                    m.insert("width_mm".into(), json!(o.width.mm()));
                    m.insert("height_mm".into(), json!(o.height.mm()));
                    m.insert("sill_mm".into(), json!(o.sill.mm()));
                }
                ElementBody::Family(f) => {
                    m.insert("host".into(), json!(f.family.host));
                    m.insert("version".into(), json!(f.family.version));
                    m.insert("family_uid".into(), json!(f.family.uid.to_string()));
                    let types: Vec<ElementId> =
                        ferro_core::model::family_type::types_of(doc, e.id)
                            .iter()
                            .map(|t| t.id)
                            .collect();
                    m.insert("types".into(), json!(types));
                    m.insert(
                        "catalog".into(),
                        json!(f.catalog.iter().map(|c| &c.name).collect::<Vec<_>>()),
                    );
                }
                ElementBody::FamilyType(t) => {
                    m.insert("family".into(), json!(t.family));
                    m.insert("values".into(), family_values(doc, e));
                }
                ElementBody::FamilyInstance(i) => {
                    m.insert("type".into(), json!(e.type_id));
                    m.insert("host".into(), json!(i.host.as_ref().map(|h| h.element)));
                    m.insert(
                        "point_mm".into(),
                        json!([round(i.point.x), round(i.point.y), round(i.point.z)]),
                    );
                    m.insert("rotation_deg".into(), json!(round(i.rotation.deg())));
                    if i.flip_hand {
                        m.insert("flip_hand".into(), json!(true));
                    }
                    if i.flip_facing {
                        m.insert("flip_facing".into(), json!(true));
                    }
                    m.insert("values".into(), family_values(doc, e));
                    mep::summarize(doc, e, &mut m);
                }
                ElementBody::ColumnType(_)
                | ElementBody::Column(_)
                | ElementBody::FoundationType(_)
                | ElementBody::Foundation(_)
                | ElementBody::BeamType(_)
                | ElementBody::Beam(_)
                | ElementBody::Grid(_)
                | ElementBody::ReferencePlane(_)
                | ElementBody::ReferenceLine(_)
                | ElementBody::ReferencePoint(_) => structure::summarize(doc, e, &mut m),
                // Work planes (ADR 0037): host, offset and resolved plane.
                ElementBody::WorkPlane(w) => {
                    m.insert("host".into(), json!(w.host));
                    m.insert("offset_mm".into(), json!(w.offset.mm()));
                    m.insert("plane".into(), json!(w.plane));
                }
                ElementBody::RoofType(t) => {
                    m.insert("thickness_mm".into(), json!(t.structure.thickness()));
                    m.insert("layers".into(), json!(t.structure.layers));
                }
                ElementBody::CeilingType(t) => {
                    m.insert("thickness_mm".into(), json!(t.structure.thickness()));
                    m.insert("layers".into(), json!(t.structure.layers));
                }
                ElementBody::Roof(r) => {
                    m.insert("type".into(), json!(e.type_id));
                    m.insert("shape".into(), json!(r.shape));
                    m.insert("base_offset_mm".into(), json!(r.base_offset.mm()));
                    bim_dims(e, &mut m);
                }
                ElementBody::Ceiling(c) => {
                    m.insert("type".into(), json!(e.type_id));
                    m.insert("outline_mm".into(), json!(c.outer));
                    m.insert("offset_mm".into(), json!(c.offset.mm()));
                    m.insert("slope".into(), json!(c.slope));
                    bim_dims(e, &mut m);
                }
                ElementBody::Stair(st) => {
                    m.insert("type".into(), json!(e.type_id));
                    m.insert("top".into(), json!(st.top));
                    m.insert("base_offset_mm".into(), json!(st.base_offset.mm()));
                    m.insert("runs".into(), json!(st.runs.len()));
                    if let Ok(l) = ferro_core::model::stair::stair_layout(doc, e, st) {
                        m.insert("risers".into(), json!(l.riser_count));
                        m.insert("riser_height_mm".into(), json!(round(l.riser_height)));
                        m.insert(
                            "treads_mm".into(),
                            json!(l.runs.iter().map(|r| round(r.tread)).collect::<Vec<_>>()),
                        );
                    }
                    bim_dims(e, &mut m);
                }
                ElementBody::StairType(t) => {
                    m.insert("max_riser_mm".into(), json!(t.max_riser.mm()));
                    m.insert("min_tread_mm".into(), json!(t.min_tread.mm()));
                    m.insert("tread_depth_mm".into(), json!(t.tread_depth.mm()));
                }
                ElementBody::Railing(r) => {
                    m.insert("type".into(), json!(e.type_id));
                    m.insert("host".into(), json!(e.host_id));
                    m.insert("side".into(), json!(r.side));
                    m.insert("offset_mm".into(), json!(r.offset.mm()));
                    bim_dims(e, &mut m);
                }
                ElementBody::RailingType(t) => {
                    m.insert("height_mm".into(), json!(t.height.mm()));
                    m.insert("baluster_spacing_mm".into(), json!(t.baluster_spacing.mm()));
                }
                ElementBody::Room(r) => {
                    m.insert("number".into(), json!(r.number));
                    m.insert("point_mm".into(), json!([r.point.x, r.point.y]));
                    m.insert("upper_limit".into(), json!(r.upper_limit));
                    m.insert(
                        "bounded_by".into(),
                        json!(ferro_core::model::room::room_bounds(doc, e.id)),
                    );
                    bim_dims(e, &mut m);
                }
                ElementBody::RoomSeparationLine(l) => {
                    m.insert("curve".into(), json!(l.curve));
                }
                ElementBody::TextNote(_)
                | ElementBody::TextNoteType(_)
                | ElementBody::Dimension(_)
                | ElementBody::DimensionType(_)
                | ElementBody::AnnotationTag(_)
                | ElementBody::AnnotationTagType(_) => annotation::summary(doc, e, &mut m),
                ElementBody::ModelCurve(c) => model_curve::summary(c, &mut m),
                ElementBody::MepCurve(_)
                | ElementBody::MepCurveType(_)
                | ElementBody::MepSystem(_)
                | ElementBody::MepSystemType(_) => mep::summarize(doc, e, &mut m),
            }
            Value::Object(m)
        })
        .collect();
    json!({"project": doc.project().name, "elements": items})
}

/// Evaluated family values of a type or an instance by parameter name:
/// lengths in mm, angles in degrees.
fn family_values(doc: &Document, e: &ferro_core::Element) -> Value {
    use ferro_core::model::family::Evaluated;
    let Some(vals) = ferro_core::model::family_type::evaluated(doc, e) else {
        return Value::Null;
    };
    let mut m = Map::new();
    for (k, v) in vals {
        let j = match v {
            Evaluated::Number {
                value,
                spec: ferro_core::math::QuantitySpec::Angle,
            } => json!(round(value.to_degrees())),
            Evaluated::Number { value, .. } => json!(round(value)),
            Evaluated::Integer(i) => json!(i),
            Evaluated::Bool(b) => json!(b),
            Evaluated::Text(t) => json!(t),
            Evaluated::Ref(r) => json!(r),
        };
        m.insert(k, j);
    }
    Value::Object(m)
}

/// Computed, read-only quantities of a wall / floor type from its layer
/// materials: U-value (W/m²K, ISO 6946 surface resistances), mass (kg/m²),
/// GWP A1–A3 (kg CO2e/m²), cost per m², and the layers that lack data.
/// A value is null when some layer lacks the data for it.
fn type_quantities(doc: &Document, id: ElementId, m: &mut Map<String, Value>) {
    if let Some(q) = StructureQuantities::from_type(doc, id) {
        let r = |x: Option<f64>, k: f64| x.map(|v| (v * k).round() / k);
        m.insert(
            "quantities".into(),
            json!({
                "u_value_w_m2k": r(q.u_value_w_m2k, 1e4),
                "thermal_resistance_m2k_w": r(q.thermal_resistance_m2k_w, 1e4),
                "heat_flow": q.heat_flow,
                "mass_kg_m2": r(q.mass_kg_m2, 1e3),
                "gwp_a1_a3_kgco2e_m2": r(q.gwp_a1_a3_kgco2e_m2, 1e3),
                "cost_per_m2": r(q.cost_per_m2, 1e2),
                "currency": q.currency,
                "missing": q.gaps,
            }),
        );
    }
}

/// Computed dimensions of walls and floors in metres.
fn bim_dims(e: &ferro_core::Element, m: &mut Map<String, Value>) {
    use ferro_core::ParamValue;
    for (k, label) in [
        (keys::LENGTH, "length_m"),
        (keys::HEIGHT, "height_m"),
        (keys::THICKNESS, "thickness_m"),
    ] {
        if let Some(ParamValue::Length(l)) = e.param(k) {
            m.insert(label.into(), json!((l.m() * 1000.0).round() / 1000.0));
        }
    }
    if let Some(ParamValue::Area(a)) = e.param(keys::AREA) {
        m.insert("area_m2".into(), json!((a / 1e6 * 1000.0).round() / 1000.0));
    }
    if let Some(ParamValue::Volume(v)) = e.param(keys::VOLUME) {
        m.insert(
            "volume_m3".into(),
            json!((v / 1e9 * 1000.0).round() / 1000.0),
        );
    }
}

/// Edges of a Form's drawn body (before cuts) for `get_element`: id, the
/// faces on its two sides (`null` for an open side), its vertices, end points
/// in mm, soft and hidden.
fn form_edges(body: &ferro_core::topo::Body) -> Value {
    let p = |q: ferro_core::Point3| json!([round(q.x), round(q.y), round(q.z)]);
    let edges: Vec<Value> = body
        .edges()
        .map(|(eid, a, b)| {
            let faces = body.edge_faces(eid).unwrap_or([None, None]);
            let vertices = body.edge_vertices(eid).map(|(va, vb)| json!([va, vb]));
            json!({
                "edge": eid,
                "faces": faces,
                "vertices": vertices,
                "start_mm": p(a),
                "end_mm": p(b),
                "soft": body.is_soft(eid),
                "hidden": body.is_hidden(eid),
            })
        })
        .collect();
    json!(edges)
}

/// Full element detail (`get_element`).
pub fn detail(doc: &Document, id: ElementId) -> Result<Value, String> {
    let e = doc
        .get(id)
        .ok_or_else(|| format!("element {id} not found"))?;
    // Start from the summary row: type data, material assets, quantities.
    let mut v = summary_of(doc, None, Some(&[id]))["elements"]
        .get(0)
        .cloned()
        .unwrap_or_else(|| summary_one(e));
    if let Some(g) = e.geometry() {
        let faces: Vec<Value> = g
            .face_ids()
            .map(|fid| {
                let n = g.face_normal(fid).map(|u| u.as_vec()).unwrap_or_default();
                let pts = g.face_points(fid).unwrap_or_default();
                let c = ferro_core::Point3::centroid(&pts).unwrap_or_default();
                json!({"face": fid, "normal": [round(n.x), round(n.y), round(n.z)], "area_m2": (g.face_area(fid).unwrap_or(0.0) / 1e6 * 1000.0).round() / 1000.0, "center_mm": [round(c.x), round(c.y), round(c.z)]})
            })
            .collect();
        v["faces"] = json!(faces);
        if let Some(f) = e.as_form() {
            v["edges"] = form_edges(&f.body);
        }
        if let Some(bb) = g.bounding_box() {
            v["bounding_box_mm"] = json!({"min": [bb.min.x, bb.min.y, bb.min.z], "max": [bb.max.x, bb.max.y, bb.max.z]});
        }
    }
    v["parameters"] = json!(e.params);
    if doc.is_workshared() {
        v["workset"] = json!(e.workset);
        v["workset_ref"] = json!(ferro_core::model::workset::workset_of(e));
    }
    // Quantities in display units, e.g. "0.8 W/(m·K)" (key order, deterministic).
    let shown: Map<String, Value> = e
        .params
        .iter()
        .filter(|(_, p)| p.spec().is_some())
        .map(|(k, p)| (k.clone(), json!(p.display())))
        .collect();
    if !shown.is_empty() {
        v["parameters_display"] = Value::Object(shown);
    }
    Ok(v)
}

/// `list_relationships`: rows (all, or those linking `element`), in uid
/// order.
fn relationships(doc: &Document, args: &Value) -> Value {
    let only = args.get("element").and_then(Value::as_u64).map(ElementId);
    let rows: Vec<Value> = doc
        .relationships()
        .filter(|r| only.is_none_or(|e| r.involves(e)))
        .map(|r| {
            json!({"relationship": r.uid.to_string(), "kind": r.kind.name(), "elements": r.elements, "phase": r.phase})
        })
        .collect();
    json!({ "relationships": rows })
}

/// `get_phase_quantities`: [`PhaseQuantities`] in m³ / m², keyed by category
/// then status. `phase` defaults to the last phase.
///
/// [`PhaseQuantities`]: ferro_core::model::PhaseQuantities
pub fn phase_quantities(doc: &Document, args: &Value) -> Result<Value, String> {
    phase_quantities_with(doc, args, None)
}

/// [`phase_quantities`] with the session's kernel: phased cuts count the
/// body in the phase and the removed part as demolished volume (ADR 0006
/// §5, `PhaseQuantities::from_document_with_kernel`).
pub fn phase_quantities_with(
    doc: &Document,
    args: &Value,
    kernel: Option<&dyn ferro_core::algo::Kernel>,
) -> Result<Value, String> {
    let phase = match args.get("phase").and_then(Value::as_u64) {
        Some(p) => ElementId(p),
        None => doc
            .phases()
            .last()
            .map(|p| p.id)
            .ok_or("the project has no phases yet")?,
    };
    let q = ferro_core::model::PhaseQuantities::from_document_with_kernel(doc, phase, kernel)
        .ok_or_else(|| format!("{phase} is not a phase"))?;
    let totals = |t: &ferro_core::model::phase_quantities::StatusTotals| json!({"count": t.count, "volume_m3": (t.volume_mm3 / 1e9 * 1000.0).round() / 1000.0, "area_m2": (t.area_mm2 / 1e6 * 1000.0).round() / 1000.0});
    let mut cats = Map::new();
    for (c, by) in &q.categories {
        let mut m = Map::new();
        for (st, t) in by {
            m.insert(st.as_str().into(), totals(t));
        }
        cats.insert(c.to_string(), Value::Object(m));
    }
    let mut total = Map::new();
    for st in ferro_core::model::PhaseStatus::ALL
        .iter()
        .filter(|s| s.is_shown())
    {
        total.insert(st.as_str().into(), totals(&q.total(*st)));
    }
    let name = doc.get(phase).map(|e| e.label());
    Ok(json!({"phase": phase, "phase_name": name, "categories": cats, "total": total}))
}

fn summary_one(e: &ferro_core::Element) -> Value {
    json!({"id": e.id, "uid": e.uid.to_string(), "name": e.name, "category": e.category, "body": e.body.kind(), "level": e.level_id})
}

fn round(x: f64) -> f64 {
    (x * 1000.0).round() / 1000.0
}

/// Run a command or read-only tool against a session. Ok = JSON result,
/// Err = JSON with `error` and optional `failures`. Returns `None` for tools
/// this function does not handle (file tools, link tools).
pub fn call(
    session: &mut Session,
    ctx: &ExecContext,
    name: &str,
    args: &Value,
) -> Option<Result<Value, Value>> {
    let err = |m: String| Err(json!({"error": m}));
    if AnyCommand::NAMES.contains(&name) {
        let mut args = args.clone();
        let given = args
            .as_object_mut()
            .and_then(|o| o.remove("in_design_option"));
        // The workset commands name their own `workset` argument.
        let own = matches!(
            name,
            "set_workset" | "delete_workset" | "set_element_workset"
        );
        let generic = if own {
            None
        } else {
            args.as_object_mut().and_then(|o| o.remove("workset"))
        };
        let workset = match generic {
            None | Some(Value::Null) => None,
            Some(v) => match v.as_u64() {
                Some(n) if creates_elements(name) => Some(ElementId(n)),
                Some(_) => {
                    return Some(err(format!(
                        "{name} creates no elements; workset does not apply"
                    )))
                }
                None => return Some(err(format!("workset must be a workset id, not {v}"))),
            },
        };
        // Not given or "shared": the shared model (hosts apply their own
        // default before calling, see `with_default_design_option`).
        let in_option = match design_option_argument(given.as_ref()) {
            Ok(None | Some(None)) => None,
            Ok(Some(Some(_))) if DESIGN_OPTION_COMMANDS.contains(&name) => {
                return Some(err(format!("{name} cannot run inside a design option")))
            }
            Ok(Some(Some(o))) => Some(o),
            Err(m) => return Some(err(m)),
        };
        let mut norm = match normalize(&args) {
            Ok(v) => v,
            Err(m) => return Some(err(m)),
        };
        // `position` of a phase / option set is an index, not a length.
        if matches!(name, "set_phase" | "set_option_set") {
            if let Some(p) = args.get("position") {
                norm["position"] = p.clone();
            }
        }
        if name == "imprint_face" {
            if let Err(f) = model_curve::imprint_curves(&mut norm) {
                return Some(Err(
                    json!({"error": "command failed; nothing was changed", "failures": failures_json(&[f])}),
                ));
            }
        }
        if matches!(name, "create_work_plane" | "set_work_plane") {
            if let Some(h) = norm.get_mut("host") {
                if let Err(m) = work_plane_host_to_mm(h) {
                    return Some(err(m));
                }
            }
        }
        // `axis` of `rotate_geometry` is a direction; `mirror_elements` uses
        // the same key for a line.
        if name == "rotate_geometry" {
            if let Some(a) = args.get("axis") {
                match parse_point(a, "axis") {
                    Ok(v) => norm["axis"] = v,
                    Err(m) => return Some(err(m)),
                }
            }
        }
        if matches!(name, "create_roof" | "set_roof") {
            if let Err(m) = envelope::roof_edges_to_core(&mut norm) {
                return Some(err(m));
            }
        }
        if let Err(m) = family_values_to_core(session.doc(), name, &mut norm) {
            return Some(err(m));
        }
        if name == "set_parameter" {
            let key = norm
                .get("key")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(v) = norm.get("value").cloned() {
                match param_value(session.doc(), &key, &v) {
                    Ok(v) => norm["value"] = v,
                    Err(m) => return Some(err(m)),
                }
            }
        }
        let cmd = match AnyCommand::from_tool(name, &norm) {
            Ok(c) => c,
            Err(m) => return Some(err(m)),
        };
        let result = match (in_option, workset) {
            (Some(o), _) => {
                session.execute_in_option(o, &ferro_core::model::Combination::primary(), cmd, ctx)
            }
            (None, Some(w)) if session.doc().is_workshared() => {
                session.execute_in_workset(w, cmd, ctx)
            }
            (None, _) => session.execute(cmd, ctx),
        };
        return Some(match result {
            Ok(o) => Ok(
                json!({"result": o.output, "changed": o.changed, "warnings": failures_json(&o.warnings)}),
            ),
            Err(f) => Err(
                json!({"error": "command failed; nothing was changed", "failures": failures_json(&f)}),
            ),
        });
    }
    Some(match name {
        "list_elements" => {
            let combo = match design_option::combination_arg(args.get("combination"), true) {
                Ok(c) => c,
                Err(m) => return Some(err(m)),
            };
            let category = args.get("category").and_then(Value::as_str);
            match combo {
                None => Ok(summary(session.doc(), category)),
                Some(_) => design_option::seen(session, &combo)
                    .map(|d| summary(&d, category)),
            }
        }
        "list_design_options" => Ok(design_option::list_design_options(session)),
        "diff_documents" => design_option::diff_documents(session, args),
        "get_element" => match args.get("element").and_then(Value::as_u64) {
            Some(id) => detail(session.doc(), ElementId(id)).map_err(|m| {
                json!({"error": m, "failures": [{"severity": "error", "code": "ferro.model.not_found", "message": m, "elements": [id]}]})
            }),
            None => err("missing element".into()),
        },
        "get_phase_quantities" => phase_quantities_with(
            session.doc(),
            args,
            session.kernel().map(|k| k.as_ref()),
        )
        .or_else(err),
        "list_relationships" => Ok(relationships(session.doc(), args)),
        "list_worksets" => Ok(list_worksets(session.doc())),
        "get_family" => match args.get("family").and_then(Value::as_u64) {
            Some(id) => get_family(session.doc(), ElementId(id)).or_else(err),
            None => err("missing family".into()),
        },
        "list_library_families" => {
            list_library_families(session.doc(), args, &ferro_io::library_sources()).or_else(err)
        }
        "undo" => match session.undo() {
            Some(c) => Ok(json!({"changed": c})),
            None => err("nothing to undo".into()),
        },
        "redo" => match session.redo() {
            Some(c) => Ok(json!({"changed": c})),
            None => err("nothing to redo".into()),
        },
        "get_document_version" => {
            Ok(json!({"version": session.doc().version(), "project": session.doc().project().name}))
        }
        "revit_plan" => {
            let state: ferro_revit::RevitState = match args.get("state") {
                Some(v) if !v.is_null() => match serde_json::from_value(v.clone()) {
                    Ok(s) => s,
                    Err(e) => return Some(err(format!("invalid state: {e}"))),
                },
                _ => Default::default(),
            };
            Ok(
                json!({"version": session.doc().version(), "ops": ferro_revit::plan(session.doc(), &state, session.kernel())}),
            )
        }
        "revit_import" => {
            let snap: ferro_revit::RevitSnapshot =
                match serde_json::from_value(args.get("snapshot").cloned().unwrap_or_default()) {
                    Ok(s) => s,
                    Err(e) => return Some(err(format!("invalid snapshot: {e}"))),
                };
            Ok(json!({"report": ferro_revit::import(session, ctx, &snap)}))
        }
        "get_journal" => {
            let n = args.get("limit").and_then(Value::as_u64).unwrap_or(20) as usize;
            let j = session.journal();
            Ok(json!(j[j.len().saturating_sub(n)..]))
        }
        "get_selection" | "select_elements" => {
            err("this tool needs the Ferro app open (Ferro Link)".into())
        }
        _ => return None,
    })
}

/// File tools offered by a standalone tool host (ferro-mcp without an open app).
pub fn file_tools() -> Vec<Value> {
    vec![
        tool(
            "new_document",
            "Start a new empty project.",
            json!({"name":{"type":"string"}}),
            &[],
        ),
        tool(
            "open_document",
            "Open a .fro or .fro.json file.",
            json!({"path":{"type":"string"}}),
            &["path"],
        ),
        tool(
            "save_document",
            "Save to .fro (SQLite) or .fro.json. Without path, saves to the opened file.",
            json!({"path":{"type":"string"}}),
            &[],
        ),
        tool(
            "export_obj",
            "Export the model geometry to Wavefront OBJ (Y-up, metres).",
            json!({"path":{"type":"string"}}),
            &["path"],
        ),
        tool(
            "export_glb",
            "Export the model geometry to binary glTF (Y-up, metres).",
            json!({"path":{"type":"string"}}),
            &["path"],
        ),
        tool(
            "export_ifc",
            "Export to IFC4 (walls, slabs, doors, windows with openings, types with material layers, storeys, base quantities, model text notes and dimensions as IfcAnnotation; millimetres).",
            json!({
                "path":{"type":"string"},
                "view_annotation":{"type":"boolean","default":false,"description":"Also export view-scope text notes, dimensions and annotation tags (IFC has no views)"}
            }),
            &["path"],
        ),
    ]
}

/// Every parameter group's stable key (`identity_data`, `mep`…), in the
/// palette's display order.
fn parameter_groups() -> Vec<Value> {
    ferro_core::model::ParameterGroup::ALL
        .iter()
        .filter_map(|g| serde_json::to_value(g).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    /// The set_parameter_definition schema lists every parameter group.
    #[test]
    fn parameter_definition_groups_match_the_model() {
        let all = super::list();
        let t = all
            .iter()
            .find(|t| t["name"] == "set_parameter_definition")
            .unwrap();
        let listed = t["inputSchema"]["properties"]["group"]["enum"].clone();
        assert_eq!(
            listed,
            serde_json::json!([
                "constraints",
                "construction",
                "graphics",
                "text",
                "materials",
                "dimensions",
                "structural",
                "mep",
                "analysis",
                "identity_data",
                "phasing",
                "data"
            ])
        );
    }

    use super::*;
    use ferro_core::ops::SequentialIds;
    use ferro_core::QuantitySpec;

    fn session() -> Session {
        Session::new(Document::new("T"), Box::new(SequentialIds::new(1)))
    }

    fn ok(s: &mut Session, name: &str, args: Value) -> Value {
        call(s, &ExecContext::user(), name, &args)
            .expect("handled")
            .unwrap_or_else(|e| panic!("{name}: {e}"))
    }

    /// M7-7.3.12: an agent lists the library, sees a user override and
    /// *Update available* against the loaded family, and loads by `id`.
    #[test]
    fn agent_lists_library_families_with_user_override_and_update_available() {
        let user = tempfile::tempdir().unwrap();
        let mut door: Value =
            serde_json::from_str(ferro_core::model::family::BASIC_DOOR_FFA).unwrap();
        let bundled = door["family"]["version"]
            .as_u64()
            .expect("bundled door version");
        door["family"]["version"] = json!(bundled + 1);
        door["family"]["name"] = json!("My Door");
        std::fs::create_dir_all(user.path().join("doors")).unwrap();
        std::fs::write(user.path().join("doors/my_door.ffa"), door.to_string()).unwrap();
        std::fs::write(user.path().join("broken.ffa"), "{ nope").unwrap();
        let roots = [ferro_io::LibraryRoot {
            path: user.path().into(),
            source: ferro_io::LibrarySource::User,
        }];
        let mut s = session();
        let r = list_library_families(s.doc(), &json!({"category": "doors"}), &roots).unwrap();
        let fams = r["families"].as_array().unwrap();
        let doors = ferro_core::model::family::BUILTIN_DOORS_WINDOWS
            .iter()
            .chain(&ferro_core::model::family::BUILTIN_VN_PACK)
            .filter(|(folder, _, _)| *folder == "doors")
            .count();
        assert_eq!(fams.len(), doors, "the user door replaces Basic Door: {r}");
        let d = fams
            .iter()
            .find(|f| f["id"] == "doors/my_door")
            .expect("the user door is listed");
        assert_eq!(
            (&d["name"], &d["source"], &d["id"], &d["update_available"]),
            (
                &json!("My Door"),
                &json!("user"),
                &json!("doors/my_door"),
                &json!(false)
            )
        );
        assert!(d.get("project_version").is_none());
        assert_eq!(r["failures"][0]["code"], "ferro.family.invalid_definition");

        let builtin: Value =
            serde_json::from_str(ferro_core::model::family::BASIC_DOOR_FFA).unwrap();
        ok(&mut s, "load_family", json!({"family": builtin}));
        let version = s.doc().version();
        let r = list_library_families(s.doc(), &json!({"query": "MY door", "host": null}), &roots)
            .unwrap();
        let d = &r["families"][0];
        assert_eq!(
            (&d["version"], &d["project_version"]),
            (&json!(bundled + 1), &json!(bundled))
        );
        assert_eq!(d["update_available"], true);
        assert_eq!(s.doc().version(), version, "listing never reloads");

        let r = list_library_families(s.doc(), &json!({"host": "roof"}), &[]).unwrap();
        assert_eq!(r["families"], json!([]));
        let e = list_library_families(s.doc(), &json!({"category": "nope"}), &[]).unwrap_err();
        assert!(e.starts_with("invalid filter"), "{e}");
        let e = call(
            &mut s,
            &ExecContext::user(),
            "list_library_families",
            &json!({"host": 3}),
        )
        .expect("handled");
        assert!(e.is_err());
    }

    fn swing_family(lines: Value) -> Value {
        json!({"family": {
            "uid": "01934d2c-0000-7000-8000-0000000a5001", "name": "Swing", "category": "generic_models",
            "host": "level", "version": 1,
            "parameters": [{"name": "Width", "key": "ferro.family.width", "scope": "type",
                "data_type": {"quantity": "length"}, "default": 900}],
            "reference_planes": [
                {"name": "leaf_left", "normal": "x", "from": "center_lr", "value": "-Width / 2"},
                {"name": "leaf_right", "normal": "x", "from": "center_lr", "value": "Width / 2"}],
            "forms": [{"name": "panel", "kind": "extrusion", "normal": "z",
                "profile": [["leaf_left", -20], ["leaf_right", -20], ["leaf_right", 20], ["leaf_left", 20]],
                "start": 0, "end": 2100}],
            "symbolic_lines": lines
        }, "types": [{"name": "Standard"}]})
    }

    /// M7-7.12.24 (ADR 0013 amendment *symbolic lines*): get_family writes
    /// `.ffa` format 2 and carries the lines; load_family takes them back;
    /// bad lines are refused and roll back.
    #[test]
    fn get_family_carries_symbolic_lines_and_load_family_takes_them_back() {
        use ferro_core::model::family::{DetailLevel, FamilyCache, SymbolicEdge};
        let lines = json!([
            {"name": "leaf", "plane": "plan", "points": [["leaf_left", 0], ["leaf_left", "Width"]]},
            {"name": "swing", "plane": "plan", "points": [["leaf_left", "Width"],
                {"at": ["leaf_right", 0], "through": ["-Width / 2 + Width * cos(45°)", "Width * sin(45°)"]}]},
            {"name": "ray", "plane": "plan", "dashed": true,
                "points": [["leaf_left", 0], ["-Width / 2 + Width * cos(30°)", "Width * sin(30°)"]]},
            {"name": "flat", "plane": "plan", "points": [["leaf_left", 0], {"at": ["leaf_right", 0], "through": [0, 0]}]},
            {"name": "sash", "plane": "front", "closed": true, "dashed": true,
                "points": [["leaf_left", 0], ["leaf_right", 1050], ["leaf_left", 2100]], "detail": ["medium", "fine"]}
        ]);
        let mut s = session();
        let l = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["result"]["element"]
            .clone();
        let fam = ok(
            &mut s,
            "load_family",
            json!({"family": swing_family(lines.clone())}),
        )["result"]["family"]
            .clone();
        let t = s
            .doc()
            .elements()
            .find(|e| e.as_family_type().is_some())
            .map(|e| e.id)
            .expect("type");
        let i = ok(
            &mut s,
            "place_family_instance",
            json!({"type": t, "point": [5000000, 0, 0], "level": l, "rotation": 30}),
        )["result"]["element"]
            .clone();

        // Asked by family or by instance: format 2, the lines in their order.
        for id in [&fam, &i] {
            let r = ok(&mut s, "get_family", json!({"family": id})).clone();
            assert_eq!(
                (&r["format"], &r["format_version"]),
                (&json!("ferro-family"), &json!(2))
            );
            let got = &r["family"]["symbolic_lines"];
            let names: Vec<_> = got
                .as_array()
                .unwrap()
                .iter()
                .map(|l| l["name"].clone())
                .collect();
            assert_eq!(names, ["leaf", "swing", "ray", "flat", "sash"]);
            let keys: std::collections::BTreeSet<_> =
                got[4].as_object().unwrap().keys().cloned().collect();
            assert_eq!(
                keys,
                ["closed", "dashed", "detail", "name", "plane", "points"]
                    .map(String::from)
                    .into()
            );
            assert!(
                got[0].get("dashed").is_none() && got[0].get("closed").is_none(),
                "defaults are skipped"
            );
            assert!(got[1]["points"][1]["through"].is_array());
        }

        // Placed 5 km out and turned 30°: the 45° arc stays an arc, the
        // collinear one becomes a straight line.
        let placed = {
            let e = s.doc().get(ElementId(i.as_u64().unwrap())).unwrap();
            ferro_core::model::family_instance::instance_symbolic_lines_at(
                s.doc(),
                e,
                DetailLevel::Fine,
                None,
                &FamilyCache::new(),
            )
            .0
            .expect("regenerates")
        };
        let by = |n: &str| placed.iter().find(|l| l.name == n).expect("line");
        let SymbolicEdge::Arc { start, end, .. } = by("swing").edges[0] else {
            panic!("swing is an arc")
        };
        let (c, sn) = (30f64.to_radians().cos(), 30f64.to_radians().sin());
        let hinge = |u: f64, v: f64| (5_000_000.0 + u * c - v * sn, u * sn + v * c);
        let near =
            |p: ferro_core::math::Point3, (x, y): (f64, f64)| (p.x - x).hypot(p.y - y) < 1e-6;
        assert!(near(start, hinge(-450.0, 900.0)), "{start:?}");
        assert!(near(end, hinge(450.0, 0.0)), "{end:?}");
        assert!(matches!(by("flat").edges[..], [SymbolicEdge::Line { .. }]));
        assert!(near(
            by("ray").edges[0].end(),
            hinge(-450.0 + 900.0 * c, 900.0 * sn)
        ));

        // Round trip: what get_family gives equals the loaded definition.
        let before = ok(&mut s, "get_family", json!({"family": fam})).clone();
        let r = ok(
            &mut s,
            "load_family",
            json!({"family": {"family": before["family"], "types": before["types"]}}),
        );
        assert_eq!(
            r["result"]["reloaded"], false,
            "nothing was lost on the way"
        );
        assert_eq!(ok(&mut s, "get_family", json!({"family": fam})), before);

        // Refusals change nothing: one point, a two-point closed line, an
        // unknown plane name, a reserved frame (refused as it is read).
        let bad = [
            (
                json!([{"name": "dot", "plane": "plan", "points": [[0, 0]]}]),
                "ferro.family.empty_form",
            ),
            (
                json!([{"name": "tri", "plane": "plan", "closed": true, "points": [[0, 0], [100, 0]]}]),
                "ferro.family.empty_form",
            ),
            (
                json!([{"name": "x", "plane": "plan", "points": [["nowhere", 0], [100, 0]]}]),
                "ferro.family.unknown_reference",
            ),
            (
                json!([{"name": "x", "plane": "left", "points": [[0, 0], [100, 0]]}]),
                "unknown variant `left`",
            ),
        ];
        for (lines, code) in bad {
            let v = s.doc().version();
            let e = call(
                &mut s,
                &ExecContext::user(),
                "load_family",
                &json!({"family": swing_family(lines)}),
            )
            .expect("handled")
            .expect_err("refused");
            assert!(e.to_string().contains(code), "{code}: {e}");
            assert_eq!(s.doc().version(), v, "{code} rolls back");
            assert_eq!(ok(&mut s, "get_family", json!({"family": fam})), before);
        }

        // A family without lines leaves the key out.
        let d = ok(&mut s, "load_family", json!({"family": duct_family("AHU", "01934d2c-0000-7000-8000-0000000a5002", "generic_models", "+x", "out")}))["result"]["family"].clone();
        let r = ok(&mut s, "get_family", json!({"family": d})).clone();
        assert!(r["family"].get("symbolic_lines").is_none());
    }

    fn duct_family(name: &str, uid: &str, category: &str, dir: &str, flow: &str) -> Value {
        json!({"family": {
            "uid": uid, "name": name, "category": category, "host": "level", "version": 1,
            "parameters": [{"name": "Duct size", "key": "ferro.mep.diameter", "scope": "type",
                "data_type": {"quantity": "length"}, "default": 300}],
            "forms": [{"name": "box", "kind": "extrusion", "normal": "z",
                "profile": [[-400, -400], [400, -400], [400, 400], [-400, 400]], "start": 2400, "end": 2600}],
            "mep": {"connectors": [{"name": "c1", "domain": "duct", "shape": "round",
                "origin": [0, 0, 2800], "direction": dir, "size": {"diameter": "Duct size"}, "flow": flow}]}
        }, "types": [{"name": "Standard"}]})
    }

    /// `place_family_instance` `connect` (ADR 0019 §12.3): the AHU placed at
    /// a duct's start joins it in the same step; joining the same duct end
    /// again fails and places nothing.
    /// `up` tilts a hostless work-plane instance and is stored normalised;
    /// a zero `up` or `up` on a level-based family is refused.
    #[test]
    fn place_family_instance_takes_up() {
        let mut s = session();
        let l = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["result"]["element"]
            .clone();
        let load = |s: &mut Session, uid: &str, host: &str| {
            let mut fam = duct_family(host, uid, "generic_models", "+x", "out");
            fam["family"]["host"] = json!(host);
            ok(s, "load_family", json!({ "family": fam }))["result"]["types"][0].clone()
        };
        let wp = load(&mut s, "01934d2c-0000-7000-8000-0000000a4101", "work_plane");
        let lv = load(&mut s, "01934d2c-0000-7000-8000-0000000a4102", "level");
        let v = ok(
            &mut s,
            "place_family_instance",
            json!({"type": wp, "point": [0, 0, 0], "level": l, "up": [0, 3, 3]}),
        )["result"]["element"]
            .clone();
        let up = match &s
            .doc()
            .get(serde_json::from_value(v).unwrap())
            .unwrap()
            .body
        {
            ferro_core::model::ElementBody::FamilyInstance(fi) => fi.up.unwrap(),
            b => panic!("{b:?}"),
        };
        let h = std::f64::consts::FRAC_1_SQRT_2;
        assert!((up.y - h).abs() < 1e-9 && (up.z - h).abs() < 1e-9, "{up:?}");
        for (t, up) in [(&wp, json!([0, 0, 0])), (&lv, json!([0, 0, 1]))] {
            let e = call(
                &mut s,
                &ExecContext::user(),
                "place_family_instance",
                &json!({"type": t, "point": [0, 0, 0], "level": l, "up": up}),
            )
            .expect("handled")
            .unwrap_err();
            assert_eq!(
                e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
                "{e}"
            );
        }
    }

    #[test]
    fn place_family_instance_connects_in_one_step() {
        let mut s = session();
        let l = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["result"]["element"]
            .clone();
        ok(
            &mut s,
            "load_family",
            json!({"family": duct_family("AHU", "01934d2c-0000-7000-8000-0000000a4001", "generic_models", "+x", "out")}),
        );
        let t = s
            .doc()
            .elements()
            .find(|e| e.as_family_type().is_some() && e.category == Category::GenericModels)
            .map(|e| e.id)
            .expect("type");
        let duct = ok(
            &mut s,
            "create_duct",
            json!({"level": l, "points": [[0, 0, "2.8m"], ["3m", 0, "2.8m"]], "size": {"diameter": 300}}),
        )["result"]["curves"][0]
            .clone();
        let connect = json!([{"connector": 0, "target": {"element": duct, "connector": 0}}]);
        ok(
            &mut s,
            "place_family_instance",
            json!({"type": t, "point": [0, 0, 0], "level": l, "connect": connect}),
        );
        let n = s.doc().len();
        let e = call(
            &mut s,
            &ExecContext::user(),
            "place_family_instance",
            &json!({"type": t, "point": [0, 0, 0], "level": l, "connect": connect}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(
            e["failures"][0]["code"], "ferro.mep.connector_in_use",
            "{e}"
        );
        assert_eq!(s.doc().len(), n, "nothing placed");
    }

    /// ADR 0019 §9 (M7-14.10): an agent routes a duct from an AHU connector
    /// to two air terminals with create_duct and connect_mep; sizes in
    /// units, the tee and the elbow come by themselves.
    #[test]
    fn agent_routes_a_duct_from_an_ahu_to_two_terminals() {
        let mut s = session();
        let l = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["result"]["element"]
            .clone();
        ok(
            &mut s,
            "load_family",
            json!({"family": duct_family("AHU", "01934d2c-0000-7000-8000-0000000a4001", "generic_models", "+x", "out")}),
        );
        ok(
            &mut s,
            "load_family",
            json!({"family": duct_family("Diffuser", "01934d2c-0000-7000-8000-0000000a4002", "air_terminals", "-x", "in")}),
        );
        let type_of = |s: &Session, family: &str| {
            s.doc()
                .elements()
                .find(|e| {
                    e.as_family_type().is_some()
                        && ferro_core::model::family_type::definition_of(s.doc(), e)
                            .is_some_and(|d| d.name == family)
                })
                .map(|e| e.id)
                .expect("type")
        };
        let (ahu_t, diff_t) = (type_of(&s, "AHU"), type_of(&s, "Diffuser"));
        let place = |s: &mut Session, t, x: &str, y: &str| {
            ok(
                s,
                "place_family_instance",
                json!({"type": t, "point": [x, y, 0], "level": l}),
            )["result"]["element"]
                .clone()
        };
        let ahu = place(&mut s, ahu_t, "0", "0");
        let t1 = place(&mut s, diff_t, "6m", "0");
        let t2 = place(&mut s, diff_t, "6m", "3m");
        let main = ok(
            &mut s,
            "create_duct",
            json!({"level": l, "points": [[0, 0, "2.8m"], ["3m", 0, "2.8m"], ["6m", 0, "2.8m"]], "size": {"diameter": "300mm"},
                   "start": {"element": ahu}, "end": {"element": t1}}),
        );
        let main_curves = main["result"]["curves"].clone();
        let branch = ok(
            &mut s,
            "create_duct",
            json!({"level": l, "points": [["3m", 0, "2.8m"], ["3m", "3m", "2.8m"], ["6m", "3m", "2.8m"]], "size": {"diameter": 300},
                   "start": {"element": main_curves[0]}}),
        );
        let last = branch["result"]["curves"][1].clone();
        ok(
            &mut s,
            "connect_mep",
            json!({"a": {"element": last, "connector": 1}, "b": {"element": t2}}),
        );
        let parts: Vec<String> = s
            .doc()
            .elements()
            .filter_map(|e| ferro_core::model::mep::fitting::part_type_of(s.doc(), e))
            .map(|p| p.name().to_string())
            .collect();
        assert_eq!(parts, ["elbow", "tee"], "{parts:?}");
        for t in [&ahu, &t1, &t2] {
            let row = ok(&mut s, "get_element", json!({"element": t}));
            let to = &row["connectors"][0]["connected_to"];
            assert_eq!(to.as_array().map(Vec::len), Some(1), "{row}");
        }
        let row = ok(&mut s, "get_element", json!({"element": main_curves[0]}));
        assert_eq!(row["size_label"], "Ø300");
    }

    /// A frozen wall (direct geometry) still shows the type it keeps; a
    /// free Form has none.
    #[test]
    fn get_element_shows_the_type_of_direct_geometry() {
        let mut s = session();
        ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        );
        ok(
            &mut s,
            "create_walls",
            json!({"points": [[0, 0], ["4m", 0]]}),
        );
        ok(
            &mut s,
            "create_box",
            json!({"origin": [0, "9m", 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let all = ok(&mut s, "list_elements", json!({}));
        let rows = all["elements"].as_array().unwrap();
        let wall = rows.iter().find(|e| e["body"] == "wall").unwrap();
        let free = rows.iter().find(|e| e["body"] == "form").unwrap();
        let ty = wall["type"].clone();
        assert!(ty.is_u64(), "{wall}");
        ok(
            &mut s,
            "set_geometry_source",
            json!({"element": wall["id"], "source": "direct"}),
        );
        let d = ok(&mut s, "get_element", json!({"element": wall["id"]}));
        assert_eq!((&d["body"], &d["type"]), (&json!("form"), &ty), "{d}");
        let d = ok(&mut s, "get_element", json!({"element": free["id"]}));
        assert!(d.get("type").is_none(), "{d}");
    }

    #[test]
    fn summaries_name_the_body_kind_and_missing_elements_have_a_code() {
        let mut s = session();
        ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        );
        ok(
            &mut s,
            "create_walls",
            json!({"points": [[0, 0], ["4m", 0]]}),
        );
        ok(
            &mut s,
            "create_box",
            json!({"origin": [0, "9m", 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let all = ok(&mut s, "list_elements", json!({}));
        let kinds: std::collections::BTreeSet<&str> = all["elements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["body"].as_str().expect("every row has a body kind"))
            .collect();
        for k in ["level", "wall", "wall_type", "form"] {
            assert!(kinds.contains(k), "{k} in {kinds:?}");
        }
        for e in all["elements"].as_array().unwrap() {
            let d = ok(&mut s, "get_element", json!({"element": e["id"]}));
            assert_eq!(d["body"], e["body"]);
        }
        let r = call(
            &mut s,
            &ExecContext::user(),
            "get_element",
            &json!({"element": 999}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(r["failures"][0]["code"], "ferro.model.not_found");
    }

    /// `push_pull_face` `new_start_face`: a Form gains a segment, a wall refuses.
    #[test]
    fn push_pull_new_start_face_on_forms_only() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let faces = |s: &mut Session, id: &Value| {
            ok(s, "get_element", json!({"element": id}))["faces"]
                .as_array()
                .unwrap()
                .clone()
        };
        let top = faces(&mut s, &id)
            .iter()
            .find(|f| f["normal"][2].as_f64() == Some(1.0))
            .unwrap()["face"]
            .clone();
        ok(
            &mut s,
            "push_pull_face",
            json!({"element": id, "face": top, "distance": "50cm", "new_start_face": true}),
        );
        assert_eq!(faces(&mut s, &id).len(), 10, "four new side faces");

        ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        );
        let w = ok(
            &mut s,
            "create_walls",
            json!({"points": [[0, "5m"], ["4m", "5m"]]}),
        );
        let wall = w["result"]["elements"][0].clone();
        let face = faces(&mut s, &wall)[0]["face"].clone();
        let r = call(
            &mut s,
            &ExecContext::user(),
            "push_pull_face",
            &json!({"element": wall, "face": face, "distance": 100, "new_start_face": true}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(r["failures"][0]["code"], "ferro.model.wrong_type", "{r}");
    }

    /// M7-24.12.13: the `imprint_face` description lists the codes the
    /// command returns for an off-plane point and a line that splits nothing.
    #[test]
    fn imprint_face_description_lists_not_planar_and_degenerate() {
        let t = list()
            .into_iter()
            .find(|t| t["name"] == "imprint_face")
            .expect("imprint_face");
        let d = t["description"].as_str().unwrap_or_default();
        for code in ["ferro.geom.not_planar", "ferro.geom.degenerate"] {
            assert!(d.contains(code), "{code} missing: {d}");
        }
    }

    /// `imprint_face` `curves` as {start, end, mid?}: the arc splits the top
    /// face and stays one curve edge; a gap or both inputs fail cleanly.
    #[test]
    fn imprint_face_takes_curves_by_points() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "4m", "depth": "3m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let top = ok(&mut s, "get_element", json!({"element": id}))["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["normal"][2].as_f64() == Some(1.0))
            .unwrap()["face"]
            .clone();
        let arc =
            json!([{"start": ["1m", 0, "1m"], "mid": ["2m", "1m", "1m"], "end": ["3m", 0, "1m"]}]);
        let r = ok(
            &mut s,
            "imprint_face",
            json!({"element": id, "face": top, "curves": arc}),
        );
        assert_eq!(r["result"]["new_faces"].as_array().unwrap().len(), 1, "{r}");
        assert_eq!(
            r["result"]["curve_edges"].as_array().unwrap().len(),
            1,
            "{r}"
        );

        let fail = |s: &mut Session, args: Value| {
            call(s, &ExecContext::user(), "imprint_face", &args)
                .expect("handled")
                .unwrap_err()
        };
        let gap = json!([{"start": ["1m", 0, "1m"], "end": ["2m", "1m", "1m"]},
                         {"start": ["2m", "1.1m", "1m"], "end": ["3m", 0, "1m"]}]);
        let e = fail(&mut s, json!({"element": id, "face": top, "curves": gap}));
        assert_eq!(
            e["failures"][0]["code"], "ferro.geom.loop_not_connected",
            "{e}"
        );
        let e = fail(
            &mut s,
            json!({"element": id, "face": top, "curves": [{"start": [0, 0, 0]}]}),
        );
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_curve_input",
            "{e}"
        );
        let both = json!({"element": id, "face": top, "curves": arc, "points": [[0, 0, "1m"], ["1m", "1m", "1m"]]});
        assert!(fail(&mut s, both)["error"].as_str().is_some());
    }

    /// `outer_shell` on one Form needs no kernel: a plain box keeps its
    /// faces; the same Form twice fails.
    #[test]
    fn outer_shell_cleans_one_form_without_a_kernel() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "2m", "depth": "2m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let r = ok(&mut s, "outer_shell", json!({"target": id}));
        assert_eq!(r["result"]["element"], id, "{r}");
        assert_eq!(r["result"]["other_deleted"], false, "{r}");
        assert_eq!(
            r["result"]["lineage"]["kept"].as_array().map(Vec::len),
            Some(6),
            "{r}"
        );
        let e = call(
            &mut s,
            &ExecContext::user(),
            "outer_shell",
            &json!({"target": id, "other": id}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(e["failures"][0]["code"], "ferro.ops.same_element", "{e}");
    }

    /// `rotate_geometry` (degrees, optional axis) tilts the top of a box;
    /// `scale_geometry` shrinks it to a frustum; bad input fails cleanly.
    #[test]
    fn rotate_and_scale_geometry_reshape_a_top_face() {
        let mut s = session();
        let make = |s: &mut Session| {
            let b = ok(
                s,
                "create_box",
                json!({"origin": [0, 0, 0], "width": "4m", "depth": "3m", "height": "1m"}),
            );
            let id = b["result"]["element"].clone();
            let top = ok(s, "get_element", json!({"element": id}))["faces"]
                .as_array()
                .unwrap()
                .iter()
                .find(|f| f["normal"][2].as_f64() == Some(1.0))
                .unwrap()["face"]
                .clone();
            (id, top)
        };
        let volume = |s: &mut Session, id: &Value| {
            ok(s, "get_element", json!({"element": id}))["volume_m3"]
                .as_f64()
                .unwrap()
        };
        let (a, top) = make(&mut s);
        let r = ok(
            &mut s,
            "rotate_geometry",
            json!({"element": a, "faces": [top], "center": ["2m", "1.5m", "1m"], "axis": [1, 0, 0], "angle": 10}),
        );
        assert_eq!(r["result"]["moved_vertices"], 4, "{r}");
        let want = 4.0 * 1.5 * (1.0 + 10f64.to_radians().cos());
        assert!(
            (volume(&mut s, &a) - want).abs() < 0.01,
            "{}",
            volume(&mut s, &a)
        );
        ok(
            &mut s,
            "rotate_geometry",
            json!({"element": a, "faces": [top], "center": ["2m", "1.5m", "1m"], "angle": "-10deg"}),
        );

        let (b, top) = make(&mut s);
        ok(
            &mut s,
            "scale_geometry",
            json!({"element": b, "faces": [top], "center": ["2m", "1.5m", "1m"], "factor": 0.5}),
        );
        assert!(
            (volume(&mut s, &b) - 7.0).abs() < 0.01,
            "{}",
            volume(&mut s, &b)
        );

        let fail = |s: &mut Session, name: &str, args: Value| {
            call(s, &ExecContext::user(), name, &args)
                .expect("handled")
                .unwrap_err()
        };
        let e = fail(
            &mut s,
            "scale_geometry",
            json!({"element": b, "faces": [top], "center": [0, 0, 0]}),
        );
        assert_eq!(e["failures"][0]["code"], "ferro.ops.invalid_scale", "{e}");
        let e = fail(
            &mut s,
            "rotate_geometry",
            json!({"element": b, "faces": [top], "center": [0, 0, 0], "axis": [0, 0, 0], "angle": 5}),
        );
        assert_eq!(e["failures"][0]["code"], "ferro.geom.degenerate", "{e}");
        let e = fail(
            &mut s,
            "rotate_geometry",
            json!({"element": b, "center": [0, 0, 0], "angle": 5}),
        );
        assert_eq!(
            e["failures"][0]["code"], "ferro.ops.nothing_selected",
            "{e}"
        );
    }

    /// `split_forms` needs the kernel: without one it fails cleanly, and the
    /// same Form twice is refused first.
    #[test]
    fn split_forms_refuses_the_same_form_and_needs_a_kernel() {
        let mut s = session();
        let make = |s: &mut Session, x: &str| {
            ok(
                s,
                "create_box",
                json!({"origin": [x, 0, 0], "width": "2m", "depth": "2m", "height": "1m"}),
            )["result"]["element"]
                .clone()
        };
        let a = make(&mut s, "0");
        let b = make(&mut s, "1m");
        let fail = |s: &mut Session, args: Value| {
            call(s, &ExecContext::user(), "split_forms", &args)
                .expect("handled")
                .unwrap_err()
        };
        let e = fail(&mut s, json!({"target": a, "other": a}));
        assert_eq!(e["failures"][0]["code"], "ferro.ops.same_element", "{e}");
        let e = fail(&mut s, json!({"target": a, "other": b}));
        assert_eq!(e["failures"][0]["code"], "ferro.kernel.unavailable", "{e}");
    }

    /// Edge ids reach the Form edit tools: `edges` is not read as roof edge
    /// settings unless its items are objects.
    #[test]
    fn edge_id_tools_take_edges() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let body = s
            .doc()
            .get(serde_json::from_value(id.clone()).unwrap())
            .and_then(|e| e.as_form())
            .map(|f| f.body.clone())
            .unwrap();
        let top = body
            .edges()
            .find(|(_, a, b)| a.z > 999.0 && b.z > 999.0)
            .map(|(e, _, _)| e)
            .unwrap();
        let r = ok(
            &mut s,
            "move_geometry",
            json!({"element": id, "edges": [top], "vector": [0, 0, 100]}),
        );
        assert_eq!(r["result"]["moved_vertices"], 2, "{r}");
        ok(
            &mut s,
            "erase_edges",
            json!({"element": id, "edges": [top]}),
        );
    }

    /// `get_element` of a Form lists its edges (id, faces, vertices, ends in
    /// mm, soft, hidden), and those ids work in the edge tools, at 5 km too;
    /// an element switched to direct geometry lists them, a parametric one
    /// does not.
    #[test]
    fn get_element_lists_form_edges_that_the_edge_tools_take() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [5_000_000, 5_000_000, 0], "width": "1m", "depth": "2m", "height": "3m"}),
        );
        let id = b["result"]["element"].clone();
        let d = ok(&mut s, "get_element", json!({"element": id}));
        let edges = d["edges"].as_array().expect("edges").clone();
        assert_eq!(edges.len(), 12, "{d}");
        let faces: Vec<Value> = d["faces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f["face"].clone())
            .collect();
        for e in &edges {
            let fs = e["faces"].as_array().unwrap();
            assert_eq!(fs.len(), 2, "{e}");
            assert!(fs.iter().all(|f| faces.contains(f)), "{e}");
            assert_ne!(fs[0], fs[1], "{e}");
            assert_eq!(e["vertices"].as_array().map(Vec::len), Some(2), "{e}");
            assert_eq!((&e["soft"], &e["hidden"]), (&json!(false), &json!(false)));
            for end in ["start_mm", "end_mm"] {
                let p: Vec<f64> = serde_json::from_value(e[end].clone()).unwrap();
                let on = |v: f64, lo: f64, hi: f64| (v - lo).abs() < 1e-6 || (v - hi).abs() < 1e-6;
                assert!(
                    on(p[0], 5e6, 5e6 + 1000.0)
                        && on(p[1], 5e6, 5e6 + 2000.0)
                        && on(p[2], 0.0, 3000.0),
                    "{e}"
                );
            }
        }
        let top: Vec<Value> = edges
            .iter()
            .filter(|e| e["start_mm"][2] == json!(3000.0) && e["end_mm"][2] == json!(3000.0))
            .map(|e| e["edge"].clone())
            .collect();
        assert_eq!(top.len(), 4, "{d}");
        ok(
            &mut s,
            "soften_edges",
            json!({"element": id, "edges": [top[0]]}),
        );
        ok(
            &mut s,
            "hide_edges",
            json!({"element": id, "edges": [top[1]]}),
        );
        let d = ok(&mut s, "get_element", json!({"element": id}));
        let row = |e: &Value| {
            d["edges"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["edge"] == *e)
                .cloned()
                .unwrap()
        };
        assert_eq!(
            (&row(&top[0])["soft"], &row(&top[0])["hidden"]),
            (&json!(true), &json!(false))
        );
        assert_eq!(
            (&row(&top[1])["soft"], &row(&top[1])["hidden"]),
            (&json!(false), &json!(true))
        );
        let top_face = d["faces"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["normal"] == json!([0.0, 0.0, 1.0]))
            .map(|f| f["face"].clone())
            .unwrap();
        ok(
            &mut s,
            "erase_faces",
            json!({"element": id, "faces": [top_face]}),
        );
        let d = ok(&mut s, "get_element", json!({"element": id}));
        let open = d["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["faces"].as_array().unwrap().contains(&Value::Null))
            .count();
        assert_eq!(open, 4, "an open box has four edges with one face: {d}");
        assert_eq!(
            d["edges"].as_array().map(Vec::len),
            Some(12),
            "no open edge dropped: {d}"
        );

        ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        );
        ok(
            &mut s,
            "create_walls",
            json!({"points": [[0, 0], ["4m", 0]]}),
        );
        let rows = ok(&mut s, "list_elements", json!({}));
        let wall = rows["elements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| e["body"] == "wall")
            .map(|e| e["id"].clone())
            .unwrap();
        let d = ok(&mut s, "get_element", json!({"element": wall}));
        assert!(
            d.get("edges").is_none(),
            "a parametric wall has no edges: {d}"
        );
        ok(
            &mut s,
            "set_geometry_source",
            json!({"element": wall, "source": "direct"}),
        );
        let d = ok(&mut s, "get_element", json!({"element": wall}));
        let e = d["edges"][0]["edge"].clone();
        assert_eq!(d["edges"].as_array().map(Vec::len), Some(12), "{d}");
        ok(&mut s, "hide_edges", json!({"element": wall, "edges": [e]}));
    }

    /// Every tool that takes edge or vertex ids names get_element, and
    /// get_element's description says it lists edges with their vertices.
    #[test]
    fn edge_tools_name_get_element_as_the_source_of_edge_ids() {
        let tools = list();
        let get = tools.iter().find(|t| t["name"] == "get_element").unwrap();
        let d = get["description"].as_str().unwrap();
        for k in ["edges", "vertices", "start_mm", "end_mm", "soft", "hidden"] {
            assert!(d.contains(k), "get_element description lacks {k}: {d}");
        }
        let is_ids = |v: &Value| v["type"] == "array" && v["items"]["type"] == "integer";
        let mut checked = 0;
        for t in &tools {
            let props = &t["inputSchema"]["properties"];
            let takes = ["edges", "vertices"]
                .iter()
                .any(|k| is_ids(&props[k]) || is_ids(&props["path"]["properties"][k]));
            if takes {
                checked += 1;
                let desc = t["description"].as_str().unwrap_or("");
                assert!(
                    desc.contains("get_element"),
                    "{} takes ids but does not name get_element",
                    t["name"]
                );
            }
        }
        assert!(checked >= 10, "edge-id tools found: {checked}");
    }

    /// The edge clean-up tools (ADR 0030 amendment 4) take edge and face
    /// ids: `edges` is not read as roof edge settings, and each is one undo
    /// step or a refusal that changes nothing.
    #[test]
    fn edge_cleanup_tools_take_edge_and_face_ids() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let el: ElementId = serde_json::from_value(id.clone()).unwrap();
        let body = |s: &Session| {
            s.doc()
                .get(el)
                .and_then(|e| e.as_form())
                .unwrap()
                .body
                .clone()
        };
        let top = body(&s)
            .edges()
            .find(|(_, a, b)| a.z > 999.0 && b.z > 999.0)
            .map(|(e, _, _)| e)
            .unwrap();
        let depth = s.undo_depth();
        let r = ok(
            &mut s,
            "soften_edges",
            json!({"element": id, "edges": [top]}),
        );
        assert_eq!(r["result"]["edges"], json!([top]), "{r}");
        assert_eq!(s.undo_depth(), depth + 1);
        let r = ok(
            &mut s,
            "soften_edges",
            json!({"element": id, "edges": [top], "soft": false}),
        );
        assert!(r["result"]["still_soft"].is_array(), "{r}");
        let r = ok(&mut s, "hide_edges", json!({"element": id, "edges": [top]}));
        assert_eq!(r["result"]["edges"], json!([top]), "{r}");
        ok(
            &mut s,
            "hide_edges",
            json!({"element": id, "edges": [top], "hidden": false}),
        );
        let depth = s.undo_depth();
        let r = ok(&mut s, "merge_coplanar_faces", json!({"element": id}));
        assert_eq!(r["result"]["faces"], json!([]), "{r}");
        assert_eq!(s.undo_depth(), depth, "nothing to merge, no undo step");
        let fail = |s: &mut Session, name: &str, args: Value| {
            let before = body(s);
            let e = call(s, &ExecContext::user(), name, &args)
                .expect("handled")
                .expect_err("refused");
            assert_eq!(body(s), before, "{name} refused, nothing changed");
            e
        };
        let e = fail(&mut s, "create_faces", json!({"element": id}));
        assert_eq!(e["failures"][0]["code"], "ferro.kernel.empty_result", "{e}");
        let e = fail(&mut s, "soften_edges", json!({"element": id, "edges": []}));
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
            "{e}"
        );
        let e = fail(
            &mut s,
            "hide_edges",
            json!({"element": id, "edges": [99999]}),
        );
        assert_eq!(e["failures"][0]["code"], "ferro.topo.not_found", "{e}");
        let e = fail(
            &mut s,
            "create_faces",
            json!({"element": id, "edges": [top]}),
        );
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
            "{e}"
        );
    }

    /// `chamfer_edges` checks its arguments before the kernel: no edges or a
    /// zero distance fail with invalid_parameter_value; valid ones need a
    /// kernel.
    #[test]
    fn chamfer_edges_checks_arguments_and_needs_a_kernel() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let fail = |s: &mut Session, args: Value| {
            call(s, &ExecContext::user(), "chamfer_edges", &args)
                .expect("handled")
                .unwrap_err()
        };
        let e = fail(
            &mut s,
            json!({"element": id, "edges": [], "distance": "5cm"}),
        );
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
            "{e}"
        );
        let e = fail(&mut s, json!({"element": id, "edges": [5], "distance": 0}));
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
            "{e}"
        );
        let e = fail(
            &mut s,
            json!({"element": id, "edges": [5], "distance": "5cm"}),
        );
        assert_eq!(e["failures"][0]["code"], "ferro.kernel.unavailable", "{e}");
    }

    /// `intersect_faces` needs the kernel: without one it fails cleanly, and
    /// the same Form twice is refused first.
    #[test]
    fn intersect_faces_refuses_the_same_form_and_needs_a_kernel() {
        let mut s = session();
        let make = |s: &mut Session, x: &str| {
            ok(
                s,
                "create_box",
                json!({"origin": [x, 0, 0], "width": "2m", "depth": "2m", "height": "1m"}),
            )["result"]["element"]
                .clone()
        };
        let a = make(&mut s, "0");
        let b = make(&mut s, "1m");
        let fail = |s: &mut Session, args: Value| {
            call(s, &ExecContext::user(), "intersect_faces", &args)
                .expect("handled")
                .unwrap_err()
        };
        let e = fail(&mut s, json!({"target": a, "other": a}));
        assert_eq!(e["failures"][0]["code"], "ferro.ops.same_element", "{e}");
        let e = fail(&mut s, json!({"target": a, "other": b}));
        assert_eq!(e["failures"][0]["code"], "ferro.kernel.unavailable", "{e}");
    }

    /// `fillet_edges` checks its arguments before the kernel: no edges or a
    /// zero radius fail with invalid_parameter_value; valid ones need a
    /// kernel.
    #[test]
    fn fillet_edges_checks_arguments_and_needs_a_kernel() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let fail = |s: &mut Session, args: Value| {
            call(s, &ExecContext::user(), "fillet_edges", &args)
                .expect("handled")
                .unwrap_err()
        };
        let e = fail(&mut s, json!({"element": id, "edges": [], "radius": "5cm"}));
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
            "{e}"
        );
        let e = fail(&mut s, json!({"element": id, "edges": [5], "radius": 0}));
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
            "{e}"
        );
        let e = fail(
            &mut s,
            json!({"element": id, "edges": [5], "radius": "5cm"}),
        );
        assert_eq!(e["failures"][0]["code"], "ferro.kernel.unavailable", "{e}");
    }

    /// `thicken_faces` checks its arguments before the kernel: no faces or a
    /// zero distance fail with invalid_parameter_value; a negative distance
    /// is valid and needs a kernel.
    #[test]
    fn thicken_faces_checks_arguments_and_needs_a_kernel() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let fail = |s: &mut Session, args: Value| {
            call(s, &ExecContext::user(), "thicken_faces", &args)
                .expect("handled")
                .unwrap_err()
        };
        let e = fail(
            &mut s,
            json!({"element": id, "faces": [], "distance": "5cm"}),
        );
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
            "{e}"
        );
        let e = fail(&mut s, json!({"element": id, "faces": [1], "distance": 0}));
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.invalid_parameter_value",
            "{e}"
        );
        let e = fail(
            &mut s,
            json!({"element": id, "faces": [1], "distance": "-5cm"}),
        );
        assert_eq!(e["failures"][0]["code"], "ferro.kernel.unavailable", "{e}");
    }

    /// `follow_me` refuses bad paths before the kernel and takes both path
    /// shapes; a valid edge path needs a kernel.
    #[test]
    fn follow_me_checks_paths_and_needs_a_kernel() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let id = b["result"]["element"].clone();
        let wall = ok(
            &mut s,
            "create_wall",
            json!({"start": [0, "5m"], "end": ["3m", "5m"], "height": "3m"}),
        )["result"]["element"]
            .clone();
        let body = s
            .doc()
            .get(serde_json::from_value(id.clone()).unwrap())
            .and_then(|e| e.as_form())
            .map(|f| f.body.clone())
            .unwrap();
        let face = body.face_ids().next().unwrap();
        let (edge, _, _) = body.edges().next().unwrap();
        let fail = |s: &mut Session, path: Value| {
            call(
                s,
                &ExecContext::user(),
                "follow_me",
                &json!({"element": id, "face": face, "path": path}),
            )
            .expect("handled")
            .unwrap_err()["failures"][0]["code"]
                .clone()
        };
        assert_eq!(
            fail(&mut s, json!({"edges": []})),
            "ferro.model.invalid_parameter_value"
        );
        assert_eq!(
            fail(&mut s, json!({"curve": wall})),
            "ferro.model.wrong_type"
        );
        assert_eq!(
            fail(&mut s, json!({"edges": [edge]})),
            "ferro.kernel.unavailable"
        );
    }

    /// Work planes through the tool surface: hosted by a level (offset in
    /// metres), by three points, moved with `set_work_plane`, set on a view
    /// and cleared; a degenerate host fails cleanly.
    #[test]
    fn work_plane_tools_create_set_and_attach_to_a_view() {
        let mut s = session();
        let l1 = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": "3m"}),
        )["result"]["element"]
            .clone();
        let r = ok(
            &mut s,
            "create_work_plane",
            json!({"host": {"level": l1}, "offset": "1m"}),
        );
        let wp = r["result"]["element"].clone();
        assert_eq!(
            r["result"]["plane"]["origin"]["z"].as_f64(),
            Some(4000.0),
            "{r}"
        );
        let r = ok(
            &mut s,
            "create_work_plane",
            json!({"host": {"points": [[0, 0, 0], ["1m", 0, 0], [0, 0, "1m"]]}, "name": "Front"}),
        );
        assert_eq!(
            r["result"]["plane"]["y_axis"]["z"].as_f64(),
            Some(1.0),
            "{r}"
        );
        let r = ok(
            &mut s,
            "set_work_plane",
            json!({"work_plane": wp, "host": {"plane": {"origin": [0, 0, "2m"], "x_axis": [1, 0, 0], "y_axis": [0, 1, 0]}}, "offset": 0}),
        );
        assert_eq!(
            r["result"]["plane"]["origin"]["z"].as_f64(),
            Some(2000.0),
            "{r}"
        );
        let summary = ok(&mut s, "get_element", json!({"element": wp}));
        assert_eq!(summary["offset_mm"].as_f64(), Some(0.0), "{summary}");
        let v = ok(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d"}),
        )["result"]["element"]
            .clone();
        ok(&mut s, "set_view", json!({"view": v, "work_plane": wp}));
        ok(&mut s, "set_view", json!({"view": v, "work_plane": null}));
        let e = call(
            &mut s,
            &ExecContext::user(),
            "create_work_plane",
            &json!({"host": {"points": [[0, 0, 0], ["1m", 0, 0], ["2m", 0, 0]]}}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(
            e["failures"][0]["code"], "ferro.work_plane.degenerate",
            "{e}"
        );
    }

    /// `level` on a `set_*` tool moves the element to that level; a wall
    /// foundation refuses it (its level comes from the wall).
    #[test]
    fn set_tools_take_level() {
        let mut s = session();
        let l1 = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["result"]["element"]
            .clone();
        let l2 = ok(
            &mut s,
            "create_level",
            json!({"name": "L2", "elevation": "3m"}),
        )["result"]["element"]
            .clone();
        let w = ok(
            &mut s,
            "create_wall",
            json!({"start": [0, 0], "end": ["5m", 0], "level": l1, "height": "2.5m"}),
        )["result"]["element"]
            .clone();
        ok(&mut s, "set_wall", json!({"wall": w, "level": l2}));
        assert_eq!(
            ok(&mut s, "get_element", json!({"element": w}))["level"],
            l2
        );
        let f = ok(
            &mut s,
            "create_foundation",
            json!({"kind": "wall", "wall": w}),
        )["result"]["element"]
            .clone();
        let e = call(
            &mut s,
            &ExecContext::user(),
            "set_foundation",
            &json!({"foundation": f, "level": l1}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(
            e["failures"][0]["code"], "ferro.model.level_from_host",
            "{e}"
        );
    }

    /// `upgrade_fitting` turns a pipe's elbow into a tee with the same id,
    /// `downgrade_fitting` turns it back; a pipe is refused.
    #[test]
    fn upgrade_and_downgrade_fitting_round_trip() {
        let mut s = session();
        let l1 = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["result"]["element"]
            .clone();
        let pipe = ok(
            &mut s,
            "create_pipe",
            json!({"level": l1, "points": [[0, 0, "3m"], ["2m", 0, "3m"], ["2m", "2m", "3m"]], "size": {"diameter": 50}}),
        );
        let elbow = pipe["result"]["fittings"][0].clone();
        let up = ok(&mut s, "upgrade_fitting", json!({"element": elbow}));
        assert_eq!(up["result"]["element"], elbow, "{up}");
        assert_eq!(up["result"]["part"], "tee", "{up}");
        assert_eq!(up["result"]["fittings"][0], elbow, "{up}");
        let down = ok(&mut s, "downgrade_fitting", json!({"element": elbow}));
        assert_eq!(down["result"]["part"], "elbow", "{down}");
        let e = call(
            &mut s,
            &ExecContext::user(),
            "upgrade_fitting",
            &json!({"element": pipe["result"]["curves"][0]}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(
            e["failures"][0]["code"], "ferro.mep.fitting_not_changeable",
            "{e}"
        );
    }

    /// ADR 0008 through the tool surface: pins show in summaries, block
    /// moves, agents unpin like anyone, auto-pin is opt-in.
    #[test]
    fn pin_tools_through_mcp() {
        let mut s = session();
        let l = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["result"]["element"]
            .clone();
        let row = ok(&mut s, "get_element", json!({"element": l}));
        assert!(row.get("pinned").is_none(), "not auto-pinned: {row}");
        let agent = ExecContext {
            actor: ferro_core::ops::Actor::agent("bot", "m"),
            prompt: None,
            timestamp_ms: 0,
        };
        let set = |p: bool| json!({"elements": [l], "pinned": p});
        call(&mut s, &agent, "set_pinned", &set(true))
            .expect("handled")
            .expect("an agent may pin");
        let row = ok(&mut s, "get_element", json!({"element": l}));
        assert_eq!(row["pinned"], true);
        let r = call(
            &mut s,
            &ExecContext::user(),
            "set_level_elevation",
            &json!({"level": l, "elevation": "1m"}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(r["failures"][0]["code"], "ferro.model.pinned");
        ok(&mut s, "set_name", json!({"element": l, "name": "Ground"}));
        call(&mut s, &agent, "set_pinned", &set(false))
            .expect("handled")
            .expect("an agent may unpin");
        ok(
            &mut s,
            "set_level_elevation",
            json!({"level": l, "elevation": "1m"}),
        );
        ok(&mut s, "set_project_name", json!({"auto_pin_datums": true}));
        let l2 = ok(
            &mut s,
            "create_level",
            json!({"name": "L2", "elevation": "3m"}),
        )["result"]["element"]
            .clone();
        let row = ok(&mut s, "get_element", json!({"element": l2}));
        assert_eq!(row["pinned"], true);
        let t = list();
        let t = t
            .iter()
            .find(|t| t["name"] == "set_pinned")
            .expect("schema");
        assert_eq!(t["inputSchema"]["required"], json!(["elements", "pinned"]));
    }

    /// ADR 0017 through the tool surface: nested points take user units.
    #[test]
    fn mirror_and_align_take_metres_in_nested_points() {
        let mut s = session();
        let o = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        );
        let bx = o["result"]["element"].clone();
        let r = ok(
            &mut s,
            "mirror_elements",
            json!({"elements": [bx], "axis": {"start": ["2m", 0], "end": ["2m", "1m"]}}),
        );
        assert_eq!(r["result"]["elements"], json!([bx]));
        let r = ok(
            &mut s,
            "align_elements",
            json!({"elements": [bx], "reference": {"point": ["5m", 0, 0], "normal": [1, 0, 0]},
                   "target_reference": {"point": ["4m", 0, 0], "normal": [-1, 0, 0]}, "offset": "10cm"}),
        );
        assert!((r["result"]["distance"].as_f64().expect("distance") - 1100.0).abs() < 1e-9);
        for name in ["mirror_elements", "align_elements"] {
            assert!(list().iter().any(|t| t["name"] == name), "{name}");
        }
    }

    #[test]
    fn relationship_tools_round_trip_through_mcp() {
        let tools = list();
        let t = tools
            .iter()
            .find(|t| t["name"] == "create_relationship")
            .expect("schema");
        assert_eq!(
            t["inputSchema"]["properties"]["kind"]["enum"],
            json!([
                "join",
                "cut",
                "host",
                "attach",
                "bounds",
                "connect",
                "aggregate",
                "drive"
            ])
        );
        let mut s = session();
        let mut b = || {
            ok(
                &mut s,
                "create_box",
                json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
            )["result"]["element"]
                .as_u64()
                .unwrap()
        };
        let (x, y, z) = (b(), b(), b());
        let u = ok(
            &mut s,
            "create_relationship",
            json!({"kind": "join", "elements": [x, y]}),
        )["result"]["relationship"]
            .as_str()
            .unwrap()
            .to_string();
        ok(
            &mut s,
            "create_relationship",
            json!({"kind": "connect", "elements": [y, z]}),
        );
        let all = ok(&mut s, "list_relationships", json!({}));
        assert_eq!(all["relationships"].as_array().unwrap().len(), 2);
        let of_x = ok(&mut s, "list_relationships", json!({"element": x}));
        assert_eq!(
            of_x["relationships"],
            json!([{"relationship": u, "kind": "join", "elements": [x, y], "phase": null}])
        );
        // Switch join order keeps the uid.
        let sw = ok(
            &mut s,
            "set_relationship",
            json!({"relationship": u, "reverse": true}),
        );
        assert_eq!(sw["result"]["elements"], json!([y, x]));
        ok(&mut s, "delete_relationship", json!({"relationship": u}));
        let of_x = ok(&mut s, "list_relationships", json!({"element": x}));
        assert_eq!(of_x["relationships"], json!([]));
        // A bad kind is an argument error, not a crash.
        let r = call(
            &mut s,
            &ExecContext::user(),
            "create_relationship",
            &json!({"kind": "glue", "elements": [x, y]}),
        )
        .expect("handled");
        assert!(r.is_err());
    }

    #[test]
    fn phase_tools_have_schemas_and_quantities_in_metres() {
        let tools = list();
        for name in [
            "create_phase",
            "set_phase",
            "delete_phase",
            "set_element_phase",
            "set_renovation_status",
            "get_phase_quantities",
        ] {
            let t = tools.iter().find(|t| t["name"] == name).expect(name);
            assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        }
        let t = tools
            .iter()
            .find(|t| t["name"] == "set_renovation_status")
            .unwrap();
        assert_eq!(
            t["inputSchema"]["properties"]["status"]["enum"],
            json!(["existing", "demolish", "new"])
        );
        let mut s = session();
        let r = call(
            &mut s,
            &ExecContext::user(),
            "get_phase_quantities",
            &json!({}),
        )
        .expect("handled")
        .unwrap_err();
        assert!(r["error"].as_str().unwrap().contains("no phases"), "{r}");
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "2m", "height": "1m"}),
        )["result"]["element"]
            .as_u64()
            .unwrap();
        ok(
            &mut s,
            "set_renovation_status",
            json!({"elements": [b], "status": "demolish"}),
        );
        let q = ok(&mut s, "get_phase_quantities", json!({}));
        assert_eq!(q["phase_name"], "New Construction");
        assert_eq!(q["categories"]["forms"]["demolished"]["volume_m3"], 2.0);
        assert_eq!(q["total"]["demolished"]["count"], 1);
        let d = detail(s.doc(), ElementId(b)).unwrap();
        assert!(d["phase_demolished"].is_u64(), "{d}");
    }

    #[test]
    fn workset_argument_lands_new_elements_and_list_worksets_counts() {
        let tools = list();
        let wall = tools.iter().find(|t| t["name"] == "create_wall").unwrap();
        assert!(wall["inputSchema"]["properties"]["workset"].is_object());
        let mv = tools.iter().find(|t| t["name"] == "move_elements").unwrap();
        assert!(mv["inputSchema"]["properties"]["workset"].is_null());
        assert!(tools.iter().any(|t| t["name"] == "list_worksets"));
        let mut s = session();
        assert_eq!(
            ok(&mut s, "list_worksets", json!({}))["worksets"],
            json!([])
        );
        let w1 = ok(&mut s, "create_workset", json!({"name": "Workset1"}))["result"]["element"]
            .as_u64()
            .unwrap();
        let w2 = ok(&mut s, "create_workset", json!({"name": "Facade"}))["result"]["element"]
            .as_u64()
            .unwrap();
        let bx = json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"});
        let a = ok(&mut s, "create_box", bx.clone())["result"]["element"]
            .as_u64()
            .unwrap();
        let args = with_default_workset("create_box", &bx, Some(ElementId(w2)));
        assert_eq!(args["workset"], json!(w2));
        let b = ok(&mut s, "create_box", args)["result"]["element"]
            .as_u64()
            .unwrap();
        let mut given = bx.clone();
        given["workset"] = json!(w1);
        let kept = with_default_workset("create_box", &given, Some(ElementId(w2)));
        assert_eq!(kept["workset"], json!(w1), "an explicit workset is kept");
        let ws = |id: u64| s.doc().get(ElementId(id)).unwrap().workset;
        assert_eq!(ws(a), Some(ElementId(w1)), "default workset");
        assert_eq!(ws(b), Some(ElementId(w2)), "active workset");
        let l = ok(&mut s, "list_worksets", json!({}));
        assert_eq!(l["worksets"][0]["default"], true);
        assert_eq!(l["worksets"][1]["elements"], 1);
        let d = ok(&mut s, "get_element", json!({"element": b}));
        assert_eq!(d["workset"], json!(w2));
        assert_eq!(d["workset_ref"]["kind"], "user");
        let r = call(
            &mut s,
            &ExecContext::user(),
            "move_elements",
            &json!({"elements": [a], "vector": [1, 0, 0], "workset": w1}),
        )
        .expect("handled");
        assert!(r.is_err(), "workset only on creating commands");
        // The workset commands keep their own `workset` argument.
        ok(
            &mut s,
            "set_element_workset",
            json!({"elements": [a], "workset": w2}),
        );
        let ws_of = |s: &Session, id: u64| s.doc().get(ElementId(id)).and_then(|e| e.workset);
        assert_eq!(ws_of(&s, a), Some(ElementId(w2)));
        ok(
            &mut s,
            "set_workset",
            json!({"workset": w2, "name": "Envelope"}),
        );
        ok(
            &mut s,
            "delete_workset",
            json!({"workset": w2, "move_to": w1}),
        );
        assert_eq!(ws_of(&s, a), Some(ElementId(w1)));
    }

    #[test]
    fn view_tools_take_user_units_and_report_views() {
        let tools = list();
        for name in ["create_view", "set_view", "delete_view"] {
            let t = tools.iter().find(|t| t["name"] == name).expect(name);
            assert_eq!(t["inputSchema"]["type"], "object", "{name}");
        }
        let mut s = session();
        let l = ok(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": "3m"}),
        )["result"]["element"]
            .as_u64()
            .unwrap();
        let p = ok(
            &mut s,
            "create_view",
            json!({"name": "Plan", "view_type": "plan_view", "level": l,
                   "view_range": {"top": "2.5m", "cut_height": "1.1m", "bottom": 0, "view_depth": 0}}),
        )["result"]["element"]
            .as_u64()
            .unwrap();
        let v = ok(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d",
                   "camera": {"eye": ["10m", 0, "2m"], "target": [0, 0, 0], "up": [0, 0, 1], "fov_y": 60},
                   "section_plane": {"point": [0, 0, "1.2m"], "normal": [0, 0, 1]}}),
        )["result"]["element"]
            .as_u64()
            .unwrap();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        )["result"]["element"]
            .as_u64()
            .unwrap();
        ok(&mut s, "set_view", json!({"view": v, "hide": [b]}));
        let doc = s.doc();
        let view = doc.get(ElementId(v)).unwrap().as_view().unwrap();
        assert!((view.camera.eye.x - 10_000.0).abs() < 1e-9);
        assert!(
            (view.camera.fov_y.deg() - 60.0).abs() < 1e-9,
            "degrees at the edge"
        );
        let cut = doc.view_cut_plane(doc.get(ElementId(p)).unwrap()).unwrap();
        assert!((cut.point.z - 4100.0).abs() < 1e-9, "3 m + 1.1 m");
        let d = detail(doc, ElementId(v)).unwrap();
        assert_eq!(d["hidden_elements"], json!([b]), "{d}");
        assert_eq!(d["camera"]["fov_y_deg"], 60.0);
        assert_eq!(d["view_type"]["type"], "view_3d");
        ok(&mut s, "delete_view", json!({"view": v}));
        assert!(s.doc().get(ElementId(v)).is_none());
    }

    #[test]
    fn set_parameter_takes_quantities_with_units_and_definitions() {
        let mut s = session();
        let b = ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "1m", "depth": "1m", "height": "1m"}),
        )["result"]["element"]
            .as_u64()
            .unwrap();
        ok(
            &mut s,
            "set_parameter",
            json!({"element": b, "key": "acme.energy.k", "value": "0.8 W/mK"}),
        );
        ok(
            &mut s,
            "set_parameter_definition",
            json!({"key": "acme.energy.u", "data_type": {"quantity": "u_value"}}),
        );
        // Bare number in text = default unit of the defined spec.
        ok(
            &mut s,
            "set_parameter",
            json!({"element": b, "key": "acme.energy.u", "value": "0.25"}),
        );
        let e = s.doc().get(ElementId(b)).unwrap();
        assert_eq!(
            e.param("acme.energy.u").and_then(|p| p.as_quantity()),
            Some((QuantitySpec::UValue, 0.25))
        );
        // A unit of another spec is refused at the edge.
        let r = call(
            &mut s,
            &ExecContext::user(),
            "set_parameter",
            &json!({"element": b, "key": "acme.energy.u", "value": "1200 kg/m3"}),
        )
        .expect("handled")
        .unwrap_err();
        assert!(r["error"].as_str().unwrap().contains("W/(m²·K)"), "{r}");
        let d = detail(s.doc(), ElementId(b)).unwrap();
        assert_eq!(
            d["parameters_display"]["acme.energy.k"],
            json!("0.8 W/(m·K)")
        );
        assert_eq!(
            d["parameters_display"]["acme.energy.u"],
            json!("0.25 W/(m²·K)")
        );
    }

    /// `set_view` takes the view's design option combination and
    /// `get_element` shows it; two options of one set are refused.
    #[test]
    fn set_view_design_options_round_trip() {
        let tools = list();
        let schema = |n: &str| {
            tools.iter().find(|t| t["name"] == n).unwrap()["inputSchema"]["properties"]
                ["design_options"]
                .clone()
        };
        assert_eq!(schema("set_view")["items"]["type"], "integer");
        assert!(schema("create_view").is_null());
        let mut s = session();
        let set = ok(&mut s, "create_option_set", json!({"name": "Roof"}))["result"]["element"]
            .as_u64()
            .unwrap();
        let b = ok(&mut s, "create_design_option", json!({"set": set}))["result"]["element"]
            .as_u64()
            .unwrap();
        let a = ok(&mut s, "list_design_options", json!({}))["sets"][0]["primary"]
            .as_u64()
            .unwrap();
        assert_ne!(a, b);
        let v = ok(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d"}),
        )["result"]["element"]
            .as_u64()
            .unwrap();
        let shown =
            |s: &mut Session| ok(s, "get_element", json!({"element": v}))["design_options"].clone();
        assert_eq!(shown(&mut s), json!([]));
        ok(
            &mut s,
            "set_view",
            json!({"view": v, "design_options": [b]}),
        );
        assert_eq!(shown(&mut s), json!([b]));
        let e = call(
            &mut s,
            &ExecContext::user(),
            "set_view",
            &json!({"view": v, "design_options": [a, b]}),
        )
        .expect("handled")
        .unwrap_err();
        assert_eq!(e["failures"][0]["code"], "ferro.model.invalid_view", "{e}");
        assert_eq!(shown(&mut s), json!([b]), "nothing changed");
        ok(&mut s, "set_view", json!({"view": v, "design_options": []}));
        assert_eq!(shown(&mut s), json!([]));
    }

    #[test]
    fn agents_edit_inside_design_options_and_diff_combinations() {
        let tools = list();
        let wall = tools.iter().find(|t| t["name"] == "create_box").unwrap();
        assert!(wall["inputSchema"]["properties"]["in_design_option"].is_object());
        let acc = tools
            .iter()
            .find(|t| t["name"] == "accept_design_option")
            .unwrap();
        assert!(acc["inputSchema"]["properties"]["in_design_option"].is_null());
        let mut s = session();
        let o = ok(&mut s, "create_option_set", json!({"name": "Roof"}));
        let set = o["result"]["element"].as_u64().unwrap();
        let b = ok(&mut s, "create_design_option", json!({"set": set}))["result"]["element"]
            .as_u64()
            .unwrap();
        ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "2m", "depth": "2m", "height": "2m", "in_design_option": b}),
        );
        assert_eq!(
            s.doc().len(),
            3,
            "shared model has the set and two options only"
        );
        let l = ok(&mut s, "list_design_options", json!({}));
        assert_eq!(l["sets"][0]["options"][1]["added"], 1, "{l}");
        assert_eq!(l["failures"], json!([]));
        let seen = ok(&mut s, "list_elements", json!({"combination": [b]}));
        let forms: Vec<&Value> = seen["elements"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["category"] == "forms")
            .collect();
        assert_eq!(forms.len(), 1);
        assert_eq!(forms[0]["design_option"], b);
        let d = ok(&mut s, "diff_documents", json!({"to": [b]}));
        assert_eq!(d["count"], 1, "{d}");
        let none = ok(&mut s, "diff_documents", json!({}));
        assert_eq!(none["count"], 0, "primary option is empty");
        // Position is an index, not a length.
        ok(&mut s, "set_option_set", json!({"set": set, "position": 0}));
        let e = call(
            &mut s,
            &ExecContext::user(),
            "accept_design_option",
            &json!({"option": b, "in_design_option": b}),
        )
        .unwrap()
        .unwrap_err();
        assert!(e["error"].as_str().unwrap().contains("cannot run inside"));
        // Applying the diff to the shared model reproduces the option.
        ok(&mut s, "apply_changes", json!({"changes": d["changes"]}));
        assert_eq!(s.doc().len(), 4);
    }

    #[test]
    fn the_default_design_option_applies_only_when_no_target_is_named() {
        let o = Some(ElementId(7));
        let box_args = json!({"origin": [0, 0, 0], "width": 1, "depth": 1, "height": 1});
        // Not named: the default (the option the user edits) is filled in.
        let (a, t) = with_default_design_option("create_box", &box_args, o).unwrap();
        assert_eq!(a["in_design_option"], 7);
        assert_eq!(t, o);
        let mut null = box_args.clone();
        null["in_design_option"] = Value::Null;
        assert_eq!(
            with_default_design_option("create_box", &null, o)
                .unwrap()
                .1,
            o
        );
        // No default: the shared model, arguments unchanged.
        let (a, t) = with_default_design_option("create_box", &box_args, None).unwrap();
        assert_eq!(a, box_args);
        assert_eq!(t, None);
        // Named: kept, "shared" included.
        let mut shared = box_args.clone();
        shared["in_design_option"] = json!(SHARED);
        let (a, t) = with_default_design_option("create_box", &shared, o).unwrap();
        assert_eq!(a["in_design_option"], SHARED);
        assert_eq!(t, None);
        let mut other = box_args.clone();
        other["in_design_option"] = json!(9);
        assert_eq!(
            with_default_design_option("create_box", &other, o)
                .unwrap()
                .1,
            Some(ElementId(9))
        );
        // Option commands and read-only tools never get a target.
        let (a, t) =
            with_default_design_option("create_design_option", &json!({"set": 1}), o).unwrap();
        assert!(a.get("in_design_option").is_none());
        assert_eq!(t, None);
        assert_eq!(
            with_default_design_option("list_elements", &json!({}), o)
                .unwrap()
                .1,
            None
        );
        // Malformed.
        let mut bad = box_args.clone();
        bad["in_design_option"] = json!("main");
        assert!(with_default_design_option("create_box", &bad, o).is_err());
        assert!(design_option_argument(Some(&json!(-1))).is_err());
        assert_eq!(design_option_argument(None), Ok(None));
    }

    #[test]
    fn shared_names_the_shared_model_in_a_command() {
        let mut s = session();
        let set = ok(&mut s, "create_option_set", json!({"name": "Roof"}))["result"]["element"]
            .as_u64()
            .unwrap();
        let b = ok(&mut s, "create_design_option", json!({"set": set}))["result"]["element"]
            .as_u64()
            .unwrap();
        let options_only = s.doc().len();
        ok(
            &mut s,
            "create_box",
            json!({"origin": [0, 0, 0], "width": "2m", "depth": "2m", "height": "2m", "in_design_option": "shared"}),
        );
        assert_eq!(
            s.doc().len(),
            options_only + 1,
            "the box is in the shared model"
        );
        // The host default (the option the user edits) when nothing is named.
        let bx = json!({"origin": [0, 0, 0], "width": 1, "depth": 1, "height": 1});
        let (args, target) =
            with_default_design_option("create_box", &bx, Some(ElementId(b))).unwrap();
        assert_eq!(target, Some(ElementId(b)));
        ok(&mut s, "create_box", args);
        assert_eq!(s.doc().len(), options_only + 1, "shared model unchanged");
        let l = ok(&mut s, "list_design_options", json!({}));
        assert_eq!(l["sets"][0]["options"][1]["added"], 1, "{l}");
        let e = call(
            &mut s,
            &ExecContext::user(),
            "create_box",
            &json!({"origin": [0, 0, 0], "width": 1, "depth": 1, "height": 1, "in_design_option": "x"}),
        )
        .unwrap()
        .unwrap_err();
        assert!(e["error"].as_str().unwrap().contains("\"shared\""), "{e}");
    }
}
