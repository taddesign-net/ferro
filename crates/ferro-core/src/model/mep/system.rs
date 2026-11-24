//! MEP systems (ADR 0019 §6): system types with a classification, systems
//! seeded by terminals, fixtures and equipment, and their derived
//! membership walked along MEP connection rows.

use super::connector::ConnectorDomain;
use crate::model::generate::GenIssue;
use crate::model::{Category, Document, Element, ElementBody, ElementId};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// What a system carries (Revit `MEPSystemClassification`). Stable strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemClassification {
    SupplyHydronic,
    ReturnHydronic,
    DomesticHotWater,
    DomesticColdWater,
    Sanitary,
    Vent,
    Storm,
    FireProtectionWet,
    FireProtectionDry,
    FireProtectionPreAction,
    FireProtectionOther,
    OtherPipe,
    SupplyAir,
    ReturnAir,
    ExhaustAir,
    OtherAir,
    Power,
    Lighting,
    Data,
    Communication,
    Telephone,
    Security,
    FireAlarm,
    NurseCall,
    Controls,
}

impl SystemClassification {
    /// Every classification, in declaration order.
    pub const ALL: [SystemClassification; 25] = [
        SystemClassification::SupplyHydronic,
        SystemClassification::ReturnHydronic,
        SystemClassification::DomesticHotWater,
        SystemClassification::DomesticColdWater,
        SystemClassification::Sanitary,
        SystemClassification::Vent,
        SystemClassification::Storm,
        SystemClassification::FireProtectionWet,
        SystemClassification::FireProtectionDry,
        SystemClassification::FireProtectionPreAction,
        SystemClassification::FireProtectionOther,
        SystemClassification::OtherPipe,
        SystemClassification::SupplyAir,
        SystemClassification::ReturnAir,
        SystemClassification::ExhaustAir,
        SystemClassification::OtherAir,
        SystemClassification::Power,
        SystemClassification::Lighting,
        SystemClassification::Data,
        SystemClassification::Communication,
        SystemClassification::Telephone,
        SystemClassification::Security,
        SystemClassification::FireAlarm,
        SystemClassification::NurseCall,
        SystemClassification::Controls,
    ];

    /// The connector domain of the classification.
    pub fn domain(self) -> ConnectorDomain {
        use SystemClassification as S;
        match self {
            S::SupplyAir | S::ReturnAir | S::ExhaustAir | S::OtherAir => ConnectorDomain::Duct,
            S::Power
            | S::Lighting
            | S::Data
            | S::Communication
            | S::Telephone
            | S::Security
            | S::FireAlarm
            | S::NurseCall
            | S::Controls => ConnectorDomain::Electrical,
            _ => ConnectorDomain::Piping,
        }
    }

    /// The system category of the classification.
    pub fn category(self) -> Category {
        match self.domain() {
            ConnectorDomain::Duct => Category::DuctSystems,
            ConnectorDomain::Electrical => Category::ElectricalSystems,
            _ => Category::PipingSystems,
        }
    }

    /// IFC4 `IfcDistributionSystemEnum` value (ADR 0019 §6).
    pub fn ifc_predefined(self) -> &'static str {
        use SystemClassification as S;
        match self {
            S::SupplyHydronic | S::ReturnHydronic => "HEATING",
            S::DomesticHotWater => "DOMESTICHOTWATER",
            S::DomesticColdWater => "DOMESTICCOLDWATER",
            S::Sanitary => "WASTEWATER",
            S::Vent => "VENT",
            S::Storm => "STORMWATER",
            S::FireProtectionWet
            | S::FireProtectionDry
            | S::FireProtectionPreAction
            | S::FireProtectionOther
            | S::FireAlarm => "FIREPROTECTION",
            S::OtherPipe | S::OtherAir => "USERDEFINED",
            S::SupplyAir | S::ReturnAir => "VENTILATION",
            S::ExhaustAir => "EXHAUST",
            S::Power => "ELECTRICAL",
            S::Lighting => "LIGHTING",
            S::Data => "DATA",
            S::Communication => "COMMUNICATION",
            S::Telephone => "TELEPHONE",
            S::Security => "SECURITY",
            S::NurseCall => "SIGNAL",
            S::Controls => "CONTROL",
        }
    }

    /// Revit `MEPSystemClassification` member name.
    pub fn revit_name(self) -> &'static str {
        use SystemClassification as S;
        match self {
            S::SupplyHydronic => "SupplyHydronic",
            S::ReturnHydronic => "ReturnHydronic",
            S::DomesticHotWater => "DomesticHotWater",
            S::DomesticColdWater => "DomesticColdWater",
            S::Sanitary => "Sanitary",
            S::Vent => "Vent",
            S::Storm => "Storm",
            S::FireProtectionWet => "FireProtectWet",
            S::FireProtectionDry => "FireProtectDry",
            S::FireProtectionPreAction => "FireProtectPreaction",
            S::FireProtectionOther => "FireProtectOther",
            S::OtherPipe => "OtherPipe",
            S::SupplyAir => "SupplyAir",
            S::ReturnAir => "ReturnAir",
            S::ExhaustAir => "ExhaustAir",
            S::OtherAir => "OtherAir",
            S::Power => "PowerCircuit",
            S::Lighting => "Lighting",
            S::Data => "DataCircuit",
            S::Communication => "Communication",
            S::Telephone => "Telephone",
            S::Security => "Security",
            S::FireAlarm => "FireAlarm",
            S::NurseCall => "NurseCall",
            S::Controls => "Controls",
        }
    }

    /// Default abbreviation of a system type of this classification.
    pub fn abbreviation(self) -> &'static str {
        use SystemClassification as S;
        match self {
            S::SupplyHydronic => "HWS",
            S::ReturnHydronic => "HWR",
            S::DomesticHotWater => "DHW",
            S::DomesticColdWater => "DCW",
            S::Sanitary => "SAN",
            S::Vent => "V",
            S::Storm => "ST",
            S::FireProtectionWet => "FPW",
            S::FireProtectionDry => "FPD",
            S::FireProtectionPreAction => "FPP",
            S::FireProtectionOther => "FPO",
            S::OtherPipe => "OP",
            S::SupplyAir => "SA",
            S::ReturnAir => "RA",
            S::ExhaustAir => "EA",
            S::OtherAir => "OA",
            S::Power => "PWR",
            S::Lighting => "LTG",
            S::Data => "DAT",
            S::Communication => "COM",
            S::Telephone => "TEL",
            S::Security => "SEC",
            S::FireAlarm => "FA",
            S::NurseCall => "NC",
            S::Controls => "CTL",
        }
    }
}

/// A system type (body kind `mep_system_type`; Revit `PipingSystemType` /
/// `MechanicalSystemType` / `ElectricalSystemType`). The name is the
/// element's name; the category follows the classification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MepSystemType {
    pub classification: SystemClassification,
    #[serde(default)]
    pub abbreviation: String,
    /// Graphics: the material whose colour draws the system.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<ElementId>,
    /// Overrides the classification's IFC `PredefinedType`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ifc_predefined: Option<String>,
}

/// A system (body kind `mep_system`; Revit `PipingSystem` /
/// `MechanicalSystem` / `ElectricalSystem`). Its type is
/// `Element::type_id`; membership is derived from `seeds`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MepSystem {
    /// The terminals, fixtures and equipment the user put in the system.
    #[serde(default)]
    pub seeds: Vec<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_equipment: Option<ElementId>,
}

/// The classification of a system type element, if it is one.
pub fn classification_of_type(doc: &Document, t: ElementId) -> Option<SystemClassification> {
    match doc.get(t).map(|e| &e.body) {
        Some(ElementBody::MepSystemType(s)) => Some(s.classification),
        _ => None,
    }
}

/// The classification of a system element, from its type.
pub fn classification_of_system(doc: &Document, e: &Element) -> Option<SystemClassification> {
    classification_of_type(doc, e.type_id?)
}

/// `true` for elements a membership walk passes through: MEP curves and
/// family instances of fitting and accessory categories.
fn passes_through(e: &Element) -> bool {
    matches!(e.body, ElementBody::MepCurve(_))
        || matches!(
            e.category,
            Category::PipeFittings
                | Category::PipeAccessories
                | Category::DuctFittings
                | Category::DuctAccessories
                | Category::CableTrayFittings
                | Category::ConduitFittings
        )
}

/// Neighbours of each element through MEP connection rows (rows with
/// connector indices), in uid order of the rows.
pub fn connection_graph(doc: &Document) -> BTreeMap<ElementId, Vec<ElementId>> {
    let mut g: BTreeMap<ElementId, Vec<ElementId>> = BTreeMap::new();
    for r in doc.relationships() {
        if r.connectors.is_none() || r.elements.len() != 2 {
            continue;
        }
        let (a, b) = (r.elements[0], r.elements[1]);
        g.entry(a).or_default().push(b);
        g.entry(b).or_default().push(a);
    }
    g
}

/// Derived membership (ADR 0019 §6): for each system in uid order, the
/// elements reached from its seeds through curves, fittings and accessories,
/// stopping at equipment that is not a seed. An element reached by two
/// systems belongs to the first in uid order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Membership {
    /// System of each member.
    pub system_of: BTreeMap<ElementId, ElementId>,
    /// Members of each system, in id order.
    pub members: BTreeMap<ElementId, Vec<ElementId>>,
    /// Elements reached by more than one system, with every system reaching
    /// them.
    pub overlaps: BTreeMap<ElementId, Vec<ElementId>>,
}

/// Compute the [`Membership`] of every system of `doc`.
pub fn membership(doc: &Document) -> Membership {
    let graph = connection_graph(doc);
    let mut systems: Vec<&Element> = doc
        .elements()
        .filter(|e| matches!(e.body, ElementBody::MepSystem(_)))
        .collect();
    systems.sort_by_key(|e| e.uid);
    let mut out = Membership::default();
    let mut reached: BTreeMap<ElementId, Vec<ElementId>> = BTreeMap::new();
    for s in systems {
        let ElementBody::MepSystem(sys) = &s.body else {
            continue;
        };
        let seeds: BTreeSet<ElementId> = sys
            .seeds
            .iter()
            .chain(sys.base_equipment.iter())
            .copied()
            .filter(|id| doc.contains(*id))
            .collect();
        let mut seen: BTreeSet<ElementId> = BTreeSet::new();
        let mut queue: VecDeque<ElementId> = seeds.iter().copied().collect();
        while let Some(id) = queue.pop_front() {
            let Some(e) = doc.get(id) else { continue };
            // Equipment that is not a seed bounds the system.
            if seen.contains(&id) || (!seeds.contains(&id) && !passes_through(e)) {
                continue;
            }
            seen.insert(id);
            for n in graph.get(&id).into_iter().flatten() {
                if !seen.contains(n) {
                    queue.push_back(*n);
                }
            }
        }
        for id in seen {
            reached.entry(id).or_default().push(s.id);
        }
        out.members.insert(s.id, Vec::new());
    }
    for (id, systems) in reached {
        let first = systems[0];
        out.system_of.insert(id, first);
        out.members.entry(first).or_default().push(id);
        if systems.len() > 1 {
            out.overlaps.insert(id, systems);
        }
    }
    out
}

/// System warnings of ADR 0019 §6: `ferro.mep.system_empty` for a system
/// without seeds, `ferro.mep.systems_overlap` for an element reached by two
/// systems, and `ferro.mep.classification_mismatch` for a member curve whose
/// system type differs from its system's.
pub fn system_issues(doc: &Document, m: &Membership) -> Vec<GenIssue> {
    let mut out = Vec::new();
    for e in doc.elements() {
        let ElementBody::MepSystem(s) = &e.body else {
            continue;
        };
        if !s.seeds.iter().any(|id| doc.contains(*id)) {
            out.push(GenIssue::warning(
                "ferro.mep.system_empty",
                format!("{} has no elements left", e.label()),
                e.id,
            ));
        }
    }
    for (id, systems) in &m.overlaps {
        let names: Vec<String> = systems.iter().map(|s| s.to_string()).collect();
        out.push(GenIssue::warning(
            "ferro.mep.systems_overlap",
            format!(
                "{id} is reached by systems {}; it belongs to {}",
                names.join(", "),
                systems[0]
            ),
            *id,
        ));
    }
    for (id, sys) in &m.system_of {
        let (Some(e), Some(s)) = (doc.get(*id), doc.get(*sys)) else {
            continue;
        };
        if let ElementBody::MepCurve(c) = &e.body {
            if c.system_type.is_some() && c.system_type != s.type_id {
                out.push(GenIssue::warning(
                    "ferro.mep.classification_mismatch",
                    format!(
                        "{} has another system type than its system {}",
                        e.label(),
                        s.label()
                    ),
                    *id,
                ));
            }
        }
    }
    out
}
