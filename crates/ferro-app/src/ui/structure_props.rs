//! Read-only Properties rows of columns, beams, foundations, their types,
//! grids and reference planes (ADR 0015 §5), in display units, each with
//! its palette group (ADR 0029). The editable rows come from the property
//! grid; the type is chosen in the palette's Type Selector.

use crate::units;
use ferro_core::model::project_settings::ProjectUnits;
use ferro_core::model::{Document, ElementBody, ParameterGroup as G};
use ferro_core::Element;

/// The read-only rows of one structure or datum element: group, Revit
/// name and value.
pub fn structure_info(
    doc: &Document,
    u: &ProjectUnits,
    e: &Element,
) -> Vec<(G, &'static str, String)> {
    let mut out = Vec::new();
    let mut row = |g: G, label: &'static str, value: String| out.push((g, label, value));
    match &e.body {
        ElementBody::ColumnType(ferro_core::model::ColumnType { profile, material })
        | ElementBody::BeamType(ferro_core::model::BeamType { profile, material }) => {
            let (w, d) = profile.extent();
            row(G::Dimensions, "Section Shape", profile.name().to_string());
            row(G::Dimensions, "Size", units::lengths(u, &[w, d]));
            let mat = material
                .and_then(|m| doc.get(m))
                .map(|m| m.label())
                .unwrap_or_else(|| "—".into());
            row(G::Materials, "Structural Material", mat);
        }
        ElementBody::Column(c) => {
            if let Ok((a, b)) = ferro_core::model::column::column_axis(doc, e, c) {
                row(G::Dimensions, "Length", units::length(u, a.distance_to(b)));
            }
            if c.slant.is_some() {
                row(G::Constraints, "Slanted", "Yes".into());
            }
        }
        ElementBody::Beam(b) => {
            row(G::Dimensions, "Length", units::length(u, b.curve.length()));
        }
        ElementBody::FoundationType(t) => {
            row(
                G::Construction,
                "Foundation Kind",
                t.kind.name().to_string(),
            );
            if let Some(p) = &t.profile {
                let (w, d) = p.extent();
                row(G::Dimensions, "Pad Size", units::lengths(u, &[w, d]));
            }
            row(
                G::Dimensions,
                "Foundation Thickness",
                units::length(u, t.depth()),
            );
            if t.kind == ferro_core::model::FoundationKind::Wall {
                match t.width {
                    Some(w) => row(G::Dimensions, "Width", units::length(u, w.mm())),
                    None => row(
                        G::Dimensions,
                        "Heel / Toe",
                        units::lengths(u, &[t.heel.mm(), t.toe.mm()]),
                    ),
                }
            }
        }
        ElementBody::Foundation(f) => {
            row(
                G::Construction,
                "Foundation Kind",
                f.kind.name().to_string(),
            );
            match f.kind {
                ferro_core::model::FoundationKind::Isolated => {}
                ferro_core::model::FoundationKind::Wall => {
                    let host = e
                        .host_id
                        .and_then(|h| doc.get(h))
                        .map(crate::ui::element_label)
                        .unwrap_or_else(|| "—".into());
                    row(G::Constraints, "Host Wall", host);
                }
                ferro_core::model::FoundationKind::Slab => {
                    row(
                        G::Dimensions,
                        "Outline",
                        format!("{} points", f.outline.len()),
                    );
                }
            }
        }
        ElementBody::Grid(g) => {
            row(G::Dimensions, "Length", units::length(u, g.length()));
            row(G::Dimensions, "Segments", g.curves.len().to_string());
        }
        ElementBody::ReferencePlane(r) => {
            row(
                G::Dimensions,
                "Size",
                units::lengths(u, &[2.0 * r.half_size.u.mm(), 2.0 * r.half_size.v.mm()]),
            );
            row(
                G::Data,
                "Normal",
                format!("{:.3}, {:.3}, {:.3}", r.normal.x, r.normal.y, r.normal.z),
            );
        }
        _ => {}
    }
    out
}
