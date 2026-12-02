//! Project parameters → Revit shared parameters (ADR 0004 §2.3, ADR 0029 §3).
//! A project definition becomes a shared parameter whose GUID is the
//! definition `Uid`, bound under its group's `GroupTypeId` to the categories
//! of the sent elements that carry a value. Revit built-ins and Ferro's own
//! `ferro.*` keys are not sent.

use crate::plan::RevitOp;
use ferro_core::model::{Document, ParameterBinding, ParameterDataType, ParameterDefinition};
use std::collections::{BTreeMap, BTreeSet};

/// Prefix of the tracking uid of a shared parameter (`ferro:parameter:<guid>`).
/// Such records are never deleted: removing a definition in Ferro leaves the
/// Revit parameter and its values alone.
pub const PARAMETER_UID_PREFIX: &str = "ferro:parameter:";

/// Revit categories (`BuiltInCategory` names) of the sent elements, per
/// parameter key they carry.
pub(crate) type CategoriesByKey = BTreeMap<String, BTreeSet<&'static str>>;

/// Name of the Revit `SpecTypeId` member for a data type, nested classes
/// dotted (`"String.Text"`); `None` when Revit has no matching spec.
pub(crate) fn revit_spec(t: ParameterDataType) -> Option<&'static str> {
    match t {
        ParameterDataType::Quantity(s) => Some(s.revit_spec()),
        ParameterDataType::Integer => Some("Int.Integer"),
        ParameterDataType::Bool => Some("Boolean.YesNo"),
        ParameterDataType::Text | ParameterDataType::Tags => Some("String.Text"),
        ParameterDataType::ElementRef => None,
    }
}

/// `parameter_definition` ops for the project definitions with values on
/// sent elements, in key order, plus one `ferro.revit.parameter_not_sent`
/// warning naming those Revit has no spec for.
pub(crate) fn parameter_ops(doc: &Document, categories: &CategoriesByKey) -> Vec<RevitOp> {
    let mut ops = Vec::new();
    let mut not_sent = Vec::new();
    let mut defs: Vec<&ParameterDefinition> = doc
        .project()
        .parameter_definitions
        .iter()
        .filter(|d| d.revit_builtin.is_none() && !ParameterDefinition::is_builtin_key(&d.key))
        .collect();
    defs.sort_by(|a, b| a.key.cmp(&b.key));
    for d in defs {
        let Some(cats) = categories.get(&d.key).filter(|c| !c.is_empty()) else {
            continue;
        };
        let Some(spec) = revit_spec(d.data_type) else {
            not_sent.push(d.key.clone());
            continue;
        };
        let guid = d.uid.to_string();
        ops.push(RevitOp::ParameterDefinition {
            uid: format!("{PARAMETER_UID_PREFIX}{guid}"),
            signature: String::new(),
            guid,
            name: d.key.clone(),
            description: d.description.clone(),
            spec: spec.into(),
            group: d.group.revit_group().into(),
            binding: match d.binding {
                ParameterBinding::Instance => "instance".into(),
                ParameterBinding::Type => "type".into(),
            },
            categories: cats.iter().map(|c| c.to_string()).collect(),
        });
    }
    if !not_sent.is_empty() {
        ops.insert(
            0,
            RevitOp::Warning {
                code: "ferro.revit.parameter_not_sent".into(),
                message: format!(
                    "Revit has no shared parameter type for element references; not sent: {}",
                    not_sent.join(", ")
                ),
            },
        );
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::tests_support::house;
    use crate::plan::{plan, RevitRecord, RevitState};
    use ferro_core::ops::{AnyCommand, ExecContext};
    use ferro_core::Session;
    use serde_json::{json, Value};

    fn exec(s: &mut Session, name: &str, args: Value) {
        s.execute(
            AnyCommand::from_tool(name, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"));
    }

    fn define(s: &mut Session, key: &str, data_type: Value, group: &str, binding: &str) {
        exec(
            s,
            "set_parameter_definition",
            json!({"key": key, "data_type": data_type, "group": group, "binding": binding}),
        );
    }

    fn set(s: &mut Session, element: u64, key: &str, value: Value) {
        exec(
            s,
            "set_parameter",
            json!({"element": element, "key": key, "value": value}),
        );
    }

    fn defs(ops: &[RevitOp]) -> Vec<Value> {
        ops.iter()
            .filter(|o| matches!(o, RevitOp::ParameterDefinition { .. }))
            .map(|o| serde_json::to_value(o).unwrap())
            .collect()
    }

    #[test]
    fn new_groups_map_to_their_group_type_ids() {
        let mut s = house();
        for (key, group) in [
            ("acme.p.phasing", "phasing"),
            ("acme.p.construction", "construction"),
            ("acme.p.graphics", "graphics"),
            ("acme.p.text", "text"),
            ("acme.p.mep", "mep"),
        ] {
            define(&mut s, key, json!("text"), group, "instance");
            set(&mut s, 5, key, json!({"type": "text", "value": "x"}));
        }
        let ops = defs(&plan(s.doc(), &RevitState::default(), None));
        let groups: Vec<(&str, &str)> = ops
            .iter()
            .map(|o| (o["name"].as_str().unwrap(), o["group"].as_str().unwrap()))
            .collect();
        assert_eq!(
            groups,
            [
                ("acme.p.construction", "Construction"),
                ("acme.p.graphics", "Graphics"),
                ("acme.p.mep", "Mechanical"),
                ("acme.p.phasing", "Phasing"),
                ("acme.p.text", "Text"),
            ]
        );
        for o in &ops {
            assert_eq!(o["spec"], "String.Text");
            assert_eq!(o["binding"], "instance");
            assert_eq!(o["categories"], json!(["OST_Walls"]));
            let guid = ParameterDefinition::uid_for_key(o["name"].as_str().unwrap()).to_string();
            assert_eq!(o["guid"], json!(guid));
            assert_eq!(o["uid"], json!(format!("{PARAMETER_UID_PREFIX}{guid}")));
        }
    }

    #[test]
    fn every_group_has_a_revit_group_type_id() {
        use ferro_core::model::ParameterGroup;
        // GroupTypeId members of the Revit 2025 API.
        let revit = [
            "Constraints",
            "Construction",
            "Graphics",
            "Text",
            "Materials",
            "Geometry",
            "Structural",
            "Mechanical",
            "EnergyAnalysis",
            "IdentityData",
            "Phasing",
            "Data",
        ];
        for g in ParameterGroup::ALL {
            assert!(revit.contains(&g.revit_group()), "{g:?}");
        }
    }

    #[test]
    fn specs_bindings_categories_and_what_is_not_sent() {
        let mut s = house();
        define(
            &mut s,
            "acme.energy.u",
            json!({"quantity": "u_value"}),
            "analysis",
            "type",
        );
        define(&mut s, "acme.count.n", json!("integer"), "data", "instance");
        define(&mut s, "acme.flag.b", json!("bool"), "graphics", "instance");
        define(
            &mut s,
            "acme.ref.host",
            json!("element_ref"),
            "data",
            "instance",
        );
        // Defined but no value anywhere: nothing to bind.
        define(
            &mut s,
            "acme.unused.x",
            json!("text"),
            "phasing",
            "instance",
        );
        set(
            &mut s,
            4,
            "acme.energy.u",
            json!({"type": "quantity", "value": {"spec": "u_value", "value": 0.3}}),
        );
        set(
            &mut s,
            5,
            "acme.count.n",
            json!({"type": "integer", "value": 2}),
        );
        set(
            &mut s,
            1,
            "acme.count.n",
            json!({"type": "integer", "value": 3}),
        );
        set(
            &mut s,
            5,
            "acme.flag.b",
            json!({"type": "bool", "value": true}),
        );
        set(
            &mut s,
            5,
            "acme.ref.host",
            json!({"type": "element_ref", "value": 1}),
        );
        let all = plan(s.doc(), &RevitState::default(), None);
        let ops = defs(&all);
        let by = |k: &str| ops.iter().find(|o| o["name"] == k).cloned();
        let u = by("acme.energy.u").unwrap();
        assert_eq!(
            (u["spec"].as_str(), u["binding"].as_str()),
            (Some("HeatTransferCoefficient"), Some("type"))
        );
        assert_eq!(u["group"], "EnergyAnalysis");
        let n = by("acme.count.n").unwrap();
        assert_eq!(n["spec"], "Int.Integer");
        assert_eq!(n["categories"], json!(["OST_Levels", "OST_Walls"]));
        assert_eq!(by("acme.flag.b").unwrap()["spec"], "Boolean.YesNo");
        assert!(by("acme.ref.host").is_none());
        assert!(by("acme.unused.x").is_none());
        assert!(all.iter().any(|o| matches!(o,
            RevitOp::Warning { code, message } if code == "ferro.revit.parameter_not_sent" && message.contains("acme.ref.host"))));
        // Definitions come before the elements carrying their values.
        let first_def = all
            .iter()
            .position(|o| matches!(o, RevitOp::ParameterDefinition { .. }))
            .unwrap();
        let first_wall = all
            .iter()
            .position(|o| matches!(o, RevitOp::Wall { .. }))
            .unwrap();
        assert!(first_def < first_wall);
    }

    #[test]
    fn unchanged_definitions_are_not_resent_and_never_deleted() {
        let mut s = house();
        define(&mut s, "acme.p.stage", json!("text"), "phasing", "instance");
        set(
            &mut s,
            5,
            "acme.p.stage",
            json!({"type": "text", "value": "A"}),
        );
        let ops = plan(s.doc(), &RevitState::default(), None);
        let state = RevitState {
            elements: ops
                .iter()
                .filter(|o| !o.uid().is_empty())
                .map(|o| RevitRecord {
                    ferro_uid: o.uid().into(),
                    unique_id: format!("r-{}", o.uid()),
                    signature: o.signature().into(),
                })
                .collect(),
        };
        let again = plan(s.doc(), &state, None);
        assert!(defs(&again).is_empty(), "{again:?}");
        // Group change: same GUID, new signature, resent.
        define(
            &mut s,
            "acme.p.stage",
            json!("text"),
            "construction",
            "instance",
        );
        let changed = defs(&plan(s.doc(), &state, None));
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0]["group"], "Construction");
        // Definition gone (a model without it): the Revit parameter stays.
        let after = plan(house().doc(), &state, None);
        assert!(!after.iter().any(|o| matches!(o, RevitOp::Delete { ferro_uid, .. } if ferro_uid.starts_with(PARAMETER_UID_PREFIX))));
    }
}
