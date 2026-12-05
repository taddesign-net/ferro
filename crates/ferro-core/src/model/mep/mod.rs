//! MEP (ADR 0019): connectors, MEP curves and their types, systems,
//! connectors on families with the built-in fittings, automatic fittings
//! at nodes and connected elements that follow a move.

pub mod connector;
pub mod curve;
pub mod fitting;
pub mod resolve;
pub mod system;

pub use connector::{Connector, ConnectorDomain, ConnectorShape, FlowDirection};
pub use curve::{
    Covering, HorizontalJustification, JunctionKind, MepCurve, MepCurveType, MepSegment, MepShape,
    MepSize, Routing, RoutingRule, SegmentSize, VerticalJustification, WidthHeight,
};
pub use fitting::{FamilyConnector, FamilyMep, FittingPartType};
pub use system::{MepSystem, MepSystemType, SystemClassification};

use super::{Category, Document, Element, ElementBody};

/// Shared MEP parameter keys (ADR 0019 §8). Lengths mm, angles radians.
pub mod keys {
    /// Round curves (nominal) and round fittings.
    pub const DIAMETER: &str = "ferro.mep.diameter";
    /// Derived: inner diameter of a pipe or conduit from its segment.
    pub const INNER_DIAMETER: &str = "ferro.mep.inner_diameter";
    /// Derived: outer diameter of a pipe or conduit from its segment.
    pub const OUTER_DIAMETER: &str = "ferro.mep.outer_diameter";
    /// Rectangular and oval curves, trays.
    pub const WIDTH: &str = "ferro.mep.width";
    /// Rectangular and oval curves, trays.
    pub const HEIGHT: &str = "ferro.mep.height";
    /// Derived: length between the effective ends.
    pub const LENGTH: &str = "ferro.mep.length";
    /// Derived: angle of a rigid curve to the horizontal (never a ratio).
    pub const SLOPE: &str = "ferro.mep.slope";
    /// Derived: offset of the start node from the level.
    pub const MIDDLE_ELEVATION: &str = "ferro.mep.middle_elevation";
    /// Derived: offset of the start node from the level.
    pub const START_OFFSET: &str = "ferro.mep.start_offset";
    /// Derived: offset of the end node from the level.
    pub const END_OFFSET: &str = "ferro.mep.end_offset";
    /// Stored on fittings with an angle.
    pub const ANGLE: &str = "ferro.mep.angle";
    /// Stored: insulation thickness (type default).
    pub const INSULATION_THICKNESS: &str = "ferro.mep.insulation_thickness";
    /// Stored: insulation material (an element reference).
    pub const INSULATION_MATERIAL: &str = "ferro.mep.insulation_material";
    /// Stored: duct lining thickness (type default).
    pub const LINING_THICKNESS: &str = "ferro.mep.lining_thickness";
    /// Stored: duct lining material (an element reference).
    pub const LINING_MATERIAL: &str = "ferro.mep.lining_material";
    /// Keys computed by regeneration; commands may not write them.
    pub const READ_ONLY: [&str; 6] = [
        INNER_DIAMETER,
        OUTER_DIAMETER,
        LENGTH,
        SLOPE,
        START_OFFSET,
        END_OFFSET,
    ];
}

/// `true` for categories whose families may carry connectors (ADR 0019
/// §4): the MEP loadable categories, the wave C equipment categories and
/// generic models.
pub fn is_connector_category(c: Category) -> bool {
    fitting::is_mep_loadable(c)
        || matches!(
            c,
            Category::GenericModels
                | Category::PlumbingFixtures
                | Category::MechanicalEquipment
                | Category::LightingFixtures
                | Category::ElectricalEquipment
        )
}

/// `true` for the three MEP system categories.
pub fn is_system_category(c: Category) -> bool {
    matches!(
        c,
        Category::PipingSystems | Category::DuctSystems | Category::ElectricalSystems
    )
}

/// The connectors of any element (ADR 0019 §3): an MEP curve's two ends, a
/// family instance's `mep` connectors, a frozen curve's stored connectors;
/// empty otherwise. Derived, never saved.
pub fn connectors_of(doc: &Document, e: &Element) -> Vec<Connector> {
    match &e.body {
        ElementBody::MepCurve(c) => curve::curve_connectors(doc, e, c),
        ElementBody::FamilyInstance(_) => fitting::instance_connectors(doc, e),
        _ => Vec::new(),
    }
}

/// Check an MEP connection row against `doc` (ADR 0019 §5): a `connect`
/// row of two elements whose connectors exist and are in no other row;
/// with `fit`, also that they may connect (§3; checked when a command
/// writes the row, while a later edit that pulls them apart keeps the row,
/// §5). A curve end may join a fitting connector that lies on the curve's
/// line (the curve is then trimmed to it, §7.4).
///
/// # Errors
/// `(code, message)` with `ferro.model.invalid_relationship`,
/// `ferro.mep.not_a_connector`, `ferro.mep.connector_in_use` or
/// `ferro.mep.cannot_connect`.
pub fn check_connection(
    r: &super::Relationship,
    doc: &Document,
    fit: bool,
) -> Result<(), (&'static str, String)> {
    let Some(idx) = r.connectors else {
        return Ok(());
    };
    if r.kind != super::RelationshipKind::Connect || r.elements.len() != 2 {
        return Err((
            "ferro.model.invalid_relationship",
            "connector indices belong on a connect row of two elements".into(),
        ));
    }
    let mut cs = Vec::new();
    for (k, &id) in r.elements.iter().enumerate() {
        let e = doc.get(id).ok_or((
            "ferro.model.missing_element",
            format!("element {id} does not exist"),
        ))?;
        let c = connectors_of(doc, e)
            .into_iter()
            .find(|c| c.index == idx[k])
            .ok_or((
                "ferro.mep.not_a_connector",
                format!("{} has no connector {}", e.label(), idx[k]),
            ))?;
        if let Some(o) = doc.relationships().find(|o| {
            o.uid != r.uid
                && o.connectors.is_some_and(|oi| {
                    o.elements
                        .iter()
                        .zip(oi)
                        .any(|(oe, ox)| *oe == id && ox == idx[k])
                })
        }) {
            return Err((
                "ferro.mep.connector_in_use",
                format!(
                    "connector {} of {} is already connected ({})",
                    idx[k],
                    e.label(),
                    o.uid
                ),
            ));
        }
        cs.push((e, c));
    }
    if !fit {
        return Ok(());
    }
    let cannot = |m: String| ("ferro.mep.cannot_connect", m);
    let curve_end = |e: &Element, c: &Connector| -> Option<crate::math::Point3> {
        match &e.body {
            ElementBody::MepCurve(m) => Some(resolve::node_point(m, c.index)),
            _ => None,
        }
    };
    let (a, b) = (&cs[0], &cs[1]);
    match (curve_end(a.0, &a.1), curve_end(b.0, &b.1)) {
        (Some(pa), Some(pb)) => {
            let mut x = a.1.clone();
            let mut y = b.1.clone();
            x.origin = pa;
            y.origin = pb;
            connector::compatible(&x, &y).map_err(|c| cannot(c.0))?;
        }
        (Some(p), None) | (None, Some(p)) => {
            let ((ce, cc), (_, fc)) = if curve_end(a.0, &a.1).is_some() {
                (a, b)
            } else {
                (b, a)
            };
            connector::sizes_match(cc, fc).map_err(|c| cannot(c.0))?;
            if !connector::opposite(cc.direction, fc.direction) {
                return Err(cannot("the connectors do not face each other".into()));
            }
            let ElementBody::MepCurve(m) = &ce.body else {
                return Err(cannot("not a curve".into()));
            };
            let far = resolve::node_point(m, 1 - cc.index.min(1));
            let d = cc.direction.as_vec();
            let v = fc.origin - p;
            let off = (v - d * v.dot(d)).length();
            let reach = (far - p).dot(-d);
            let along = v.dot(-d);
            let on_line = curve::is_flex(ce.category) || off <= crate::math::tol::VERTEX_TOL;
            if !on_line || along > reach - crate::math::tol::SHORT_CURVE_TOL || along < -reach {
                return Err(cannot(format!(
                    "connector {} of the fitting is not on the curve's line",
                    fc.index
                )));
            }
        }
        (None, None) => {
            connector::compatible(&a.1, &b.1).map_err(|c| cannot(c.0))?;
        }
    }
    Ok(())
}
