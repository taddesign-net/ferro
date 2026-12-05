//! The Properties palette's rows in Revit's layout (ADR 0029 §1–§4): every
//! row of a selected element (read-only values, generated grid rows and
//! the panel's own widgets) with its group and its Revit name, in the
//! palette's group order. Pure: the panel draws what [`entries`] lists.

use super::Row;
use crate::units;
use ferro_core::model::project_settings::ProjectUnits;
use ferro_core::model::{keys, Category, Document, ElementBody, ParameterGroup};
use ferro_core::{Element, ElementId, ParamValue};
use ParameterGroup as G;

/// A panel control drawn in a palette row (edits that are not grid rows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowControl {
    /// The element's name (`set_name`).
    Name,
    /// A Form's category (`set_category`).
    Category,
    /// Parametric / Direct and its switch (`set_geometry_source`).
    Geometry,
    /// The element's workset (`set_element_workset`).
    Workset,
    /// Layer thicknesses of a wall or floor type.
    Layers,
    /// U-value, mass, GWP and cost of a wall or floor type.
    TypeQuantities,
    /// A view's type, style and hidden elements.
    View,
    /// An annotation's shown text and text style.
    Annotation,
    /// Phase Created / Phase Demolished / Phase Status.
    Phases,
    /// Pinned (`set_pinned`).
    Pinned,
    /// Comments (`set_parameter`).
    Comments,
}

/// What one palette row shows.
#[derive(Debug, Clone, PartialEq)]
pub enum RowContent {
    /// A read-only value, already in display units.
    Info(String),
    /// Row `i` of the element's generated grid rows.
    Grid(usize),
    /// A panel control.
    Control(RowControl),
}

/// One palette row.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    /// The group it is drawn under.
    pub group: ParameterGroup,
    /// Revit's name of the parameter.
    pub label: String,
    /// Hover text of the name: description and `ferro.*` key, if any.
    pub tip: String,
    /// What the value cell shows.
    pub item: RowContent,
}

/// Position of `g` in the palette's group order.
pub fn group_rank(g: ParameterGroup) -> usize {
    G::ALL.iter().position(|x| *x == g).unwrap_or(G::ALL.len())
}

/// The rows of `e` in palette order (groups in Revit's order, rows in
/// their order within a group); `rows` are its generated grid rows.
pub fn entries(doc: &Document, u: &ProjectUnits, e: &Element, rows: &[Row]) -> Vec<Entry> {
    let mut out = Vec::new();
    let mut info = |group: ParameterGroup, label: &str, value: String| {
        out.push(Entry {
            group,
            label: label.to_string(),
            tip: String::new(),
            item: RowContent::Info(value),
        });
    };
    let length = |k: &str| match e.param(k) {
        Some(ParamValue::Length(l)) => Some(units::length(u, l.mm())),
        _ => None,
    };
    let area = |k: &str| match e.param(k) {
        Some(ParamValue::Area(a)) => Some(units::area(u, *a)),
        _ => None,
    };
    let volume = |k: &str| match e.param(k) {
        Some(ParamValue::Volume(v)) => Some(units::volume(u, *v)),
        _ => None,
    };
    let name_of = |id: Option<ElementId>| id.and_then(|i| doc.get(i)).map(|x| x.label());

    // A level the grid edits is a grid row; otherwise it is shown.
    let edited = rows.iter().any(|r| r.is_level());
    if let (false, Some(level)) = (edited, name_of(e.level_id)) {
        info(G::Constraints, level_label(e), level);
    }
    match &e.body {
        ElementBody::Form(f) => {
            info(
                G::Dimensions,
                "Faces",
                format!(
                    "{}{}",
                    f.body.face_count(),
                    if f.body.is_closed() { "  (solid)" } else { "" }
                ),
            );
            if let Some(bb) = f.body.bounding_box() {
                let s = bb.size();
                info(G::Dimensions, "Size", units::lengths(u, &[s.x, s.y, s.z]));
            }
        }
        ElementBody::Level(l) => info(
            G::Constraints,
            "Elevation",
            units::length(u, l.elevation.mm()),
        ),
        ElementBody::Wall(w) => {
            if let Some(v) = length(keys::LENGTH) {
                info(G::Dimensions, "Length", v);
            }
            // The grid's Unconnected Height row edits an unconnected top.
            if !matches!(w.top, ferro_core::model::bim::WallTop::Unconnected { .. }) {
                if let Some(v) = length(keys::HEIGHT) {
                    info(G::Dimensions, "Height", v);
                }
            }
            if let Some(v) = length(keys::THICKNESS) {
                info(G::Dimensions, "Width", v);
            }
        }
        ElementBody::Floor(_) | ElementBody::Roof(_) | ElementBody::Ceiling(_) => {
            if let Some(v) = length(keys::LENGTH) {
                info(G::Dimensions, "Perimeter", v);
            }
            if let Some(v) = length(keys::HEIGHT) {
                info(G::Dimensions, "Height", v);
            }
            if let Some(v) = length(keys::THICKNESS) {
                info(G::Dimensions, "Thickness", v);
            }
        }
        ElementBody::Opening(_) => {
            if let Some(h) = name_of(e.host_id) {
                info(G::Constraints, "Host", h);
            }
        }
        ElementBody::WallType(ferro_core::model::bim::WallType { structure })
        | ElementBody::FloorType(ferro_core::model::bim::FloorType { structure }) => {
            info(
                G::Construction,
                "Thickness",
                units::length(u, structure.thickness()),
            );
        }
        ElementBody::RoofType(ferro_core::model::RoofType { structure })
        | ElementBody::CeilingType(ferro_core::model::CeilingType { structure }) => {
            info(
                G::Construction,
                "Thickness",
                units::length(u, structure.thickness()),
            );
        }
        ElementBody::Material(m) => {
            let [r, g, b] = m.color.map(|c| (c * 255.0).round() as u8);
            info(G::Graphics, "Color", format!("RGB {r} {g} {b}"));
        }
        ElementBody::Phase(p) => {
            info(
                G::Phasing,
                "Start",
                p.start_date.clone().unwrap_or_else(|| "—".into()),
            );
            info(
                G::Phasing,
                "End",
                p.end_date.clone().unwrap_or_else(|| "—".into()),
            );
        }
        ElementBody::DesignOption(o) => {
            info(G::Data, "Status", o.status.as_str().to_string());
            info(G::Data, "Changes", o.changes.len().to_string());
        }
        ElementBody::Family(f) => {
            info(G::Data, "Host", f.family.host.name().to_string());
            info(G::IdentityData, "Version", f.family.version.to_string());
            info(
                G::Data,
                "Types",
                ferro_core::model::family_type::types_of(doc, e.id)
                    .len()
                    .to_string(),
            );
        }
        ElementBody::FamilyType(t) => {
            info(
                G::IdentityData,
                "Family",
                name_of(Some(t.family)).unwrap_or_default(),
            );
        }
        ElementBody::FamilyInstance(i) => {
            let host = i.host.as_ref().and_then(|h| doc.get(h.element));
            info(
                G::Constraints,
                "Host",
                host.map(crate::ui::element_label)
                    .unwrap_or_else(|| "—".into()),
            );
        }
        ElementBody::Stair(st) => {
            if let Ok(l) = ferro_core::model::stair::stair_layout(doc, e, st) {
                info(
                    G::Dimensions,
                    "Actual Number of Risers",
                    format!("{} × {}", l.riser_count, units::length(u, l.riser_height)),
                );
            }
            if let Some(v) = length(keys::LENGTH) {
                info(G::Dimensions, "Length", v);
            }
        }
        ElementBody::Railing(_) | ElementBody::Room(_) | ElementBody::RoomSeparationLine(_) => {
            if let Some(v) = length(keys::LENGTH) {
                info(
                    G::Dimensions,
                    if matches!(e.body, ElementBody::Room(_)) {
                        "Perimeter"
                    } else {
                        "Length"
                    },
                    v,
                );
            }
            if let Some(v) = length(keys::HEIGHT) {
                info(G::Dimensions, "Height", v);
            }
        }
        ElementBody::ModelCurve(m) => {
            info(G::Dimensions, "Length", units::length(u, m.length()));
            info(G::Dimensions, "Segments", m.curves().len().to_string());
            info(
                G::Dimensions,
                "Closed",
                if m.is_closed() { "Yes" } else { "No" }.into(),
            );
        }
        ElementBody::MepCurve(c) => {
            let (ends, _) = ferro_core::model::mep::curve::effective_ends(doc, e, c);
            info(G::Dimensions, "Size", c.size.label());
            info(
                G::Dimensions,
                "Length",
                units::length(u, ends[0].distance_to(ends[1])),
            );
            let base = e
                .level_id
                .and_then(|l| doc.get(l))
                .and_then(|l| l.as_level())
                .map(|l| l.elevation.mm())
                .unwrap_or(0.0);
            let [a, b] = ends;
            info(
                G::Constraints,
                "Start Middle Elevation",
                units::length(u, a.z - base),
            );
            info(
                G::Constraints,
                "End Middle Elevation",
                units::length(u, b.z - base),
            );
            let run = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            if run > ferro_core::math::tol::VERTEX_TOL {
                info(
                    G::Mep,
                    "Slope",
                    format!("{:.2} %", (b.z - a.z).abs() / run * 100.0),
                );
            }
        }
        _ => {}
    }
    for (group, label, value) in crate::ui::structure_props::structure_info(doc, u, e) {
        info(group, label, value);
    }
    if let Some(v) = area(keys::AREA) {
        info(G::Dimensions, "Area", v);
    }
    if let Some(v) = volume(keys::VOLUME) {
        info(G::Dimensions, "Volume", v);
    }
    if let Some(v) = area(keys::FORM_AREA) {
        info(G::Dimensions, "Surface Area", v);
    }
    if let Some(v) = volume(keys::FORM_VOLUME) {
        info(G::Dimensions, "Volume", v);
    }
    // Quantity parameters of the project's own definitions (ADR 0004 §2),
    // named after their key; the family's own parameters are grid rows.
    let family_keys: Vec<String> = ferro_core::model::family_type::definition_of(doc, e)
        .map(|d| d.parameters.iter().map(|p| p.key.clone()).collect())
        .unwrap_or_default();
    let defs = &doc.project().parameter_definitions;
    for (k, p) in e.params.iter().filter(|(k, p)| {
        !k.starts_with("ferro.")
            && p.spec().is_some()
            && !family_keys.iter().any(|f| f == k.as_str())
    }) {
        let def = defs.iter().find(|d| d.key == k.as_str());
        let value = match p.as_quantity() {
            Some((spec, v)) => units::quantity(u, spec, v),
            None => p.display(),
        };
        let tip = match def
            .map(|d| d.description.as_str())
            .filter(|d| !d.is_empty())
        {
            Some(d) => format!("{d}\n{k}"),
            None => k.to_string(),
        };
        out.push(Entry {
            group: def.map(|d| d.group).unwrap_or(G::Data),
            label: readable_key(k),
            tip,
            item: RowContent::Info(value),
        });
    }

    for (i, r) in rows.iter().enumerate() {
        out.push(Entry {
            group: r.group,
            label: r.label.clone(),
            tip: String::new(),
            item: RowContent::Grid(i),
        });
    }

    let mut widget = |group: ParameterGroup, label: &str, w: RowControl| {
        out.push(Entry {
            group,
            label: label.to_string(),
            tip: String::new(),
            item: RowContent::Control(w),
        });
    };
    match &e.body {
        ElementBody::WallType(_) | ElementBody::FloorType(_) => {
            widget(G::Construction, "Structure", RowControl::Layers);
            widget(G::Analysis, "Quantities", RowControl::TypeQuantities);
        }
        ElementBody::View(_) => widget(G::Graphics, "View", RowControl::View),
        ElementBody::TextNote(_)
        | ElementBody::TextNoteType(_)
        | ElementBody::Dimension(_)
        | ElementBody::DimensionType(_)
        | ElementBody::AnnotationTag(_)
        | ElementBody::AnnotationTagType(_) => {
            widget(G::Text, "Annotation", RowControl::Annotation)
        }
        _ => {}
    }
    if !super::edits_name(e) {
        widget(G::IdentityData, "Name", RowControl::Name);
    }
    if e.as_form().is_some() {
        widget(G::IdentityData, "Category", RowControl::Category);
    } else {
        out.push(Entry {
            group: G::IdentityData,
            label: "Category".into(),
            tip: String::new(),
            item: RowContent::Info(crate::ui::category_label(e.category).to_string()),
        });
    }
    out.push(Entry {
        group: G::IdentityData,
        label: "Id".into(),
        tip: String::new(),
        item: RowContent::Info(format!("{}  ·  {}", e.id, &e.uid.to_string()[..8])),
    });
    let mut widget = |group: ParameterGroup, label: &str, w: RowControl| {
        out.push(Entry {
            group,
            label: label.to_string(),
            tip: String::new(),
            item: RowContent::Control(w),
        });
    };
    if doc.is_workshared() {
        widget(G::IdentityData, "Workset", RowControl::Workset);
    }
    widget(G::IdentityData, "Comments", RowControl::Comments);
    if ferro_core::model::phase::is_phased_category(e) && !doc.phases().is_empty() {
        widget(G::Phasing, "Phase Created", RowControl::Phases);
    }
    if e.geometry_source().is_some() {
        widget(G::Data, "Geometry", RowControl::Geometry);
    }
    widget(G::Data, "Pinned", RowControl::Pinned);
    out.sort_by_key(|x| group_rank(x.group));
    out
}

/// The Revit name of the level row of `e` ("Base Constraint" of a wall).
fn level_label(e: &Element) -> &'static str {
    match &e.body {
        ElementBody::Wall(_) => "Base Constraint",
        ElementBody::Column(_) => "Base Level",
        ElementBody::Beam(_) => "Reference Level",
        ElementBody::MepCurve(_) => "Reference Level",
        _ => "Level",
    }
}

/// A parameter key shown as a name: `acme.thermal.u_value` → `U Value`.
pub fn readable_key(key: &str) -> String {
    let last = key.rsplit('.').next().unwrap_or(key);
    last.split(['_', '-'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The types `e` can switch to in the Type Selector, sorted by name, with
/// its own; `None` when it has no type to choose.
pub fn type_choices(doc: &Document, e: &Element) -> Option<Vec<(ElementId, String)>> {
    let layered = match (&e.body, e.category) {
        (ElementBody::Wall(_), _) | (ElementBody::Form(_), Category::Walls) => Some(true),
        (ElementBody::Floor(_), _) | (ElementBody::Form(_), Category::Floors) => Some(false),
        _ => None,
    };
    if let Some(is_wall) = layered {
        let mut v: Vec<(ElementId, String)> = doc
            .elements()
            .filter(|t| {
                if is_wall {
                    matches!(t.body, ElementBody::WallType(_))
                } else {
                    matches!(t.body, ElementBody::FloorType(_))
                }
            })
            .map(|t| (t.id, t.label()))
            .collect();
        v.sort_by(|a, b| a.1.cmp(&b.1));
        return Some(v);
    }
    let t = doc.get(e.type_id?)?;
    let kind = match &t.body {
        ElementBody::FoundationType(f) => Some(f.kind),
        _ => None,
    };
    let mut v = super::sibling_types(doc, t);
    if kind.is_some() {
        v.retain(|(id, _)| {
            matches!(doc.get(*id).map(|x| &x.body), Some(ElementBody::FoundationType(f)) if Some(f.kind) == kind)
        });
    }
    if !v.iter().any(|(id, _)| *id == t.id) {
        v.push((t.id, t.label()));
    }
    Some(v)
}

/// The palette's filter text for `n` selected elements of `categories`:
/// "Walls (1)", or "Common (3)" for mixed categories.
pub fn filter_label(categories: &[Category]) -> String {
    let n = categories.len();
    match categories.first() {
        Some(c) if categories.iter().all(|x| x == c) => {
            format!("{} ({n})", crate::ui::category_label(*c))
        }
        _ => format!("Common ({n})"),
    }
}
