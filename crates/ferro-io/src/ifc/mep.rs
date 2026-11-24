//! IFC for MEP (ADR 0019 §10): segment and fitting classes with their
//! `PredefinedType`, `IfcDistributionPort`s nested in each element with
//! stable GlobalIds, `IfcRelConnectsPorts` per connection row, and
//! `IfcDistributionSystem` / `IfcDistributionCircuit` groups serving the
//! building.

use super::{derived, ids, s, Writer};
use ferro_core::model::mep::{
    self, connectors_of, ConnectorDomain, FittingPartType, FlowDirection,
};
use ferro_core::model::{Category, Document, Element, ElementBody, ElementId, Uid};
use std::collections::HashMap;

/// The entity of an MEP curve, fitting, accessory or terminal; `None` for
/// other elements.
pub(super) fn entity(
    doc: &Document,
    e: &Element,
    guid: &str,
    name: &str,
    pl: usize,
    shape: usize,
) -> Option<String> {
    let head = |class: &str, object_type: &str, kind: &str| {
        Some(format!(
            "{class}({guid},$,{name},$,{object_type},#{pl},#{shape},$,{kind})"
        ))
    };
    match (&e.body, e.category) {
        (ElementBody::MepCurve(_), c) => match c {
            Category::PipeCurves => head("IFCPIPESEGMENT", "$", ".RIGIDSEGMENT."),
            Category::FlexPipeCurves => head("IFCPIPESEGMENT", "$", ".FLEXIBLESEGMENT."),
            Category::DuctCurves => head("IFCDUCTSEGMENT", "$", ".RIGIDSEGMENT."),
            Category::FlexDuctCurves => head("IFCDUCTSEGMENT", "$", ".FLEXIBLESEGMENT."),
            Category::CableTrays => head("IFCCABLECARRIERSEGMENT", "$", ".CABLETRAYSEGMENT."),
            Category::Conduits => head("IFCCABLECARRIERSEGMENT", "$", ".CONDUITSEGMENT."),
            _ => None,
        },
        (ElementBody::FamilyInstance(_), c) => {
            let part = mep::fitting::part_type_of(doc, e);
            let flow_kind = |p: Option<FittingPartType>| match p {
                Some(FittingPartType::Elbow | FittingPartType::Offset) => (".BEND.", "$"),
                Some(
                    FittingPartType::Tee
                    | FittingPartType::Wye
                    | FittingPartType::Cross
                    | FittingPartType::Tap
                    | FittingPartType::Multiport,
                ) => (".JUNCTION.", "$"),
                Some(FittingPartType::Transition) => (".TRANSITION.", "$"),
                Some(FittingPartType::Union) => (".CONNECTOR.", "$"),
                Some(FittingPartType::Cap) => (".USERDEFINED.", "'CAP'"),
                None => (".NOTDEFINED.", "$"),
            };
            let carrier_kind = |p: Option<FittingPartType>| match p {
                Some(FittingPartType::Elbow | FittingPartType::Offset) => (".BEND.", "$"),
                Some(FittingPartType::Tee | FittingPartType::Wye | FittingPartType::Tap) => {
                    (".TEE.", "$")
                }
                Some(FittingPartType::Cross) => (".CROSS.", "$"),
                Some(FittingPartType::Transition) => (".REDUCER.", "$"),
                Some(FittingPartType::Cap) => (".USERDEFINED.", "'CAP'"),
                Some(_) => (".USERDEFINED.", "$"),
                None => (".NOTDEFINED.", "$"),
            };
            match c {
                Category::PipeFittings => {
                    let (k, o) = flow_kind(part);
                    head("IFCPIPEFITTING", o, k)
                }
                Category::DuctFittings => {
                    let (k, o) = flow_kind(part);
                    head("IFCDUCTFITTING", o, k)
                }
                Category::CableTrayFittings | Category::ConduitFittings => {
                    let (k, o) = carrier_kind(part);
                    head("IFCCABLECARRIERFITTING", o, k)
                }
                Category::PipeAccessories => head("IFCVALVE", "$", ".NOTDEFINED."),
                Category::DuctAccessories => head("IFCDAMPER", "$", ".NOTDEFINED."),
                Category::AirTerminals => head("IFCAIRTERMINAL", "$", ".NOTDEFINED."),
                Category::Sprinklers => head("IFCFIRESUPPRESSIONTERMINAL", "$", ".SPRINKLER."),
                _ => None,
            }
        }
        _ => None,
    }
}

/// The base quantity set name of an MEP curve category.
pub(super) fn qto_name(c: Category) -> &'static str {
    match c {
        Category::DuctCurves | Category::FlexDuctCurves => "Qto_DuctSegmentBaseQuantities",
        Category::CableTrays | Category::Conduits => "Qto_CableCarrierSegmentBaseQuantities",
        _ => "Qto_PipeSegmentBaseQuantities",
    }
}

/// GlobalId seed of connector `index` of element `uid`: stable across
/// exports and unrelated edits.
pub(super) fn port_uid(uid: Uid, index: u32) -> Uid {
    Uid::from_name(&format!("{uid}:port:{index}"))
}

fn port_kind(d: ConnectorDomain) -> &'static str {
    match d {
        ConnectorDomain::Piping => ".PIPE.",
        ConnectorDomain::Duct => ".DUCT.",
        ConnectorDomain::Electrical => ".CABLE.",
        ConnectorDomain::CableTray | ConnectorDomain::Conduit => ".CABLECARRIER.",
    }
}

fn flow(f: FlowDirection) -> &'static str {
    match f {
        FlowDirection::Out => ".SOURCE.",
        FlowDirection::In => ".SINK.",
        FlowDirection::Bidirectional => ".SOURCEANDSINK.",
    }
}

/// Ports, port connections and systems of every exported MEP element.
pub(super) fn write(
    w: &mut Writer,
    doc: &Document,
    ifc_of: &HashMap<ElementId, usize>,
    building: usize,
) {
    let membership = mep::system::membership(doc);
    let system_type = |e: ElementId| {
        let sys = membership.system_of.get(&e)?;
        let t = doc.get(*sys)?.type_id?;
        match &doc.get(t)?.body {
            ElementBody::MepSystemType(st) => Some(
                st.ifc_predefined
                    .clone()
                    .map(|p| format!(".{}.", p.to_uppercase()))
                    .unwrap_or_else(|| format!(".{}.", st.classification.ifc_predefined())),
            ),
            _ => None,
        }
    };
    let mut port_of: HashMap<(ElementId, u32), usize> = HashMap::new();
    for e in doc.elements() {
        let Some(&product) = ifc_of.get(&e.id) else {
            continue;
        };
        let cs = connectors_of(doc, e);
        if cs.is_empty() {
            continue;
        }
        let st = system_type(e.id).unwrap_or_else(|| "$".into());
        let mut ports = Vec::new();
        for c in cs {
            let p = w.point(c.origin.x, c.origin.y, c.origin.z);
            let ax = w.add(format!("IFCAXIS2PLACEMENT3D(#{p},$,$)"));
            let lp = w.add(format!("IFCLOCALPLACEMENT($,#{ax})"));
            let system = if c.domain.has_flow() {
                st.as_str()
            } else {
                "$"
            };
            let port = w.add(format!(
                "IFCDISTRIBUTIONPORT({},$,{},$,$,#{lp},$,{},{},{system})",
                s(&super::ifc_guid(port_uid(e.uid, c.index).0)),
                s(&c.name
                    .clone()
                    .unwrap_or_else(|| format!("Port {}", c.index))),
                flow(c.flow),
                port_kind(c.domain)
            ));
            port_of.insert((e.id, c.index), port);
            ports.push(port);
        }
        w.add(format!(
            "IFCRELNESTS({},$,$,$,#{product},({}))",
            s(&derived(&format!("nests:{}", e.uid))),
            ids(&ports)
        ));
    }
    for r in doc.relationships() {
        let (Some(idx), [a, b]) = (r.connectors, r.elements.as_slice()) else {
            continue;
        };
        let (Some(pa), Some(pb)) = (port_of.get(&(*a, idx[0])), port_of.get(&(*b, idx[1]))) else {
            continue;
        };
        w.add(format!(
            "IFCRELCONNECTSPORTS({},$,$,$,#{pa},#{pb},$)",
            s(&super::ifc_guid(r.uid.0))
        ));
    }
    for e in doc.elements() {
        if !matches!(e.body, ElementBody::MepSystem(_)) {
            continue;
        }
        let Some(ElementBody::MepSystemType(st)) =
            e.type_id.and_then(|t| doc.get(t)).map(|t| &t.body)
        else {
            continue;
        };
        let kind = st
            .ifc_predefined
            .clone()
            .map(|p| p.to_uppercase())
            .unwrap_or_else(|| st.classification.ifc_predefined().to_string());
        let class = if e.category == Category::ElectricalSystems {
            "IFCDISTRIBUTIONCIRCUIT"
        } else {
            "IFCDISTRIBUTIONSYSTEM"
        };
        let sys = w.add(format!(
            "{class}({},$,{},$,$,$,.{kind}.)",
            s(&super::ifc_guid(e.uid.0)),
            s(&e.label())
        ));
        let members: Vec<usize> = membership
            .members
            .get(&e.id)
            .into_iter()
            .flatten()
            .filter_map(|m| ifc_of.get(m).copied())
            .collect();
        if !members.is_empty() {
            w.add(format!(
                "IFCRELASSIGNSTOGROUP({},$,$,$,({}),$,#{sys})",
                s(&derived(&format!("group:{}", e.uid))),
                ids(&members)
            ));
        }
        w.add(format!(
            "IFCRELSERVICESBUILDINGS({},$,$,$,#{sys},(#{building}))",
            s(&derived(&format!("serves:{}", e.uid)))
        ));
    }
}
