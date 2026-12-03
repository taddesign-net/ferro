//! Revit link for MEP (ADR 0019 §11): system types, pipes, ducts, cable
//! trays, conduits and flex curves, fittings, connections and systems as
//! add-in operations. Lengths in feet.

use crate::ft;
use crate::plan::{p3, r, RevitOp};
use ferro_core::model::mep::{self, connectors_of};
use ferro_core::model::{Category, Document, Element, ElementBody};
use serde::{Deserialize, Serialize};

/// `PipingSystemType` / `MechanicalSystemType` by name, else
/// `PipingSystemType.Create(doc, classification, name)` /
/// `MechanicalSystemType.Create(…)`. Electrical system types are data only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpMepSystemType {
    pub uid: String,
    pub signature: String,
    pub name: String,
    /// `OST_PipingSystem`, `OST_DuctSystem` or `OST_ElectricalCircuit`.
    pub category: String,
    /// `MEPSystemClassification` member name, e.g. `Sanitary`.
    pub classification: String,
    pub abbreviation: String,
}

/// `Pipe.Create(doc, systemTypeId, typeId, levelId, p1, p2)`,
/// `Duct.Create(…)`, `CableTray.Create(doc, typeId, p1, p2, levelId)`,
/// `Conduit.Create(…)`, `FlexPipe.Create(doc, systemTypeId, typeId,
/// levelId, startTangent, endTangent, points)` / `FlexDuct.Create(…)`;
/// then the size parameters and `PipeInsulation.Create` /
/// `DuctInsulation.Create` / `DuctLining.Create`. The curve type is matched
/// by `type_name`, else duplicated from the first of its shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpMepCurve {
    pub uid: String,
    pub signature: String,
    pub name: Option<String>,
    /// `pipe`, `duct`, `cable_tray`, `conduit`, `flex_pipe` or `flex_duct`.
    pub kind: String,
    pub type_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system_type_uid: Option<String>,
    pub level_uid: String,
    /// Node points (two for rigid curves; interpolation points for flex).
    pub points: Vec<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_tangent: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_tangent: Option<[f64; 3]>,
    /// `RBS_PIPE_DIAMETER_PARAM` / `RBS_CURVE_DIAMETER_PARAM` (feet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter: Option<f64>,
    /// `RBS_CURVE_WIDTH_PARAM` (feet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// `RBS_CURVE_HEIGHT_PARAM` (feet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub insulation: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lining: Option<f64>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

/// One connector of a connected element: its Ferro uid and connector index.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpConnectorRef {
    pub uid: String,
    pub connector: u32,
}

/// A fitting: the mapped family when it is loaded in Revit
/// (`NewFamilyInstance` + `Connector.ConnectTo`), otherwise
/// `doc.Create.NewElbowFitting` / `NewTeeFitting` / `NewCrossFitting` /
/// `NewTransitionFitting` / `NewUnionFitting` on the connected curves'
/// connectors, which use the Revit type's own routing preferences; the
/// add-in then reports `ferro.revit.fitting_substituted`. A cap is
/// `NewFamilyInstance` of the mapped cap family or skipped with that
/// warning.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpMepFitting {
    pub uid: String,
    pub signature: String,
    /// `FittingPartType` stable name (`elbow`, `tee`, …).
    pub part_type: String,
    /// `BuiltInCategory` name, e.g. `OST_PipeFitting`.
    pub category: String,
    pub family_name: String,
    pub point: [f64; 3],
    /// The curve connector each fitting connector joins, in connector order.
    pub connected: Vec<Option<OpConnectorRef>>,
}

/// A connection row: `Connector.ConnectTo` between the two elements'
/// connectors (curves are created node to node first). `uid` is the row's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpMepConnection {
    pub uid: String,
    pub signature: String,
    pub a: OpConnectorRef,
    pub b: OpConnectorRef,
}

/// `doc.Create.NewPipingSystem(base, connectors, type)` /
/// `NewMechanicalSystem(…)` with the seeds' connectors; electrical systems
/// are data only until the electrical ADR.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpMepSystem {
    pub uid: String,
    pub signature: String,
    pub name: String,
    pub system_type_uid: String,
    pub seed_uids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_uid: Option<String>,
}

fn kind(c: Category) -> &'static str {
    match c {
        Category::DuctCurves => "duct",
        Category::CableTrays => "cable_tray",
        Category::Conduits => "conduit",
        Category::FlexPipeCurves => "flex_pipe",
        Category::FlexDuctCurves => "flex_duct",
        _ => "pipe",
    }
}

/// `true` for fittings, which go as [`OpMepFitting`] instead of a shape.
pub(crate) fn is_fitting(doc: &Document, e: &Element) -> bool {
    mep::fitting::part_type_of(doc, e).is_some()
}

fn v3(v: ferro_core::Vec3) -> [f64; 3] {
    [r(v.x), r(v.y), r(v.z)]
}

/// Every MEP operation of `doc` in creation order: system types, curves,
/// fittings, connections, systems.
pub(crate) fn mep_ops(doc: &Document, level_uid: &dyn Fn(&Element) -> String) -> Vec<RevitOp> {
    let uid_of = |id: ferro_core::ElementId| doc.get(id).map(|e| e.uid.to_string());
    let mut types = Vec::new();
    let mut curves = Vec::new();
    let mut fittings = Vec::new();
    let mut systems = Vec::new();
    for e in doc.elements() {
        match &e.body {
            ElementBody::MepSystemType(t) => types.push(RevitOp::MepSystemType(OpMepSystemType {
                uid: e.uid.to_string(),
                signature: String::new(),
                name: e.label(),
                category: e.category.revit_builtin().into(),
                classification: t.classification.revit_name().into(),
                abbreviation: t.abbreviation.clone(),
            })),
            ElementBody::MepCurve(c) => {
                let (diameter, width, height) = match c.size {
                    mep::MepSize::Round { diameter } => (Some(r(ft(diameter))), None, None),
                    mep::MepSize::Rectangular { width, height } => {
                        (None, Some(r(ft(width))), Some(r(ft(height))))
                    }
                    mep::MepSize::Oval { oval } => {
                        (None, Some(r(ft(oval.width))), Some(r(ft(oval.height))))
                    }
                };
                let flex = mep::curve::is_flex(e.category);
                let points: Vec<[f64; 3]> = if flex {
                    c.curve
                        .tessellate()
                        .iter()
                        .map(|p| p3(p.x, p.y, p.z))
                        .collect()
                } else {
                    let (a, b) = (c.curve.start(), c.curve.end());
                    vec![p3(a.x, a.y, a.z), p3(b.x, b.y, b.z)]
                };
                let tangents = flex.then(|| mep::curve::end_tangents(&c.curve)).flatten();
                let mm = |k: &str| {
                    e.params
                        .get(k)
                        .and_then(|v| v.as_quantity())
                        .map(|(_, x)| r(ft(x)))
                };
                curves.push(RevitOp::MepCurve(OpMepCurve {
                    uid: e.uid.to_string(),
                    signature: String::new(),
                    name: e.name.clone(),
                    kind: kind(e.category).into(),
                    type_name: e
                        .type_id
                        .and_then(|t| doc.get(t))
                        .map(|t| t.label())
                        .unwrap_or_default(),
                    system_type_uid: c.system_type.and_then(uid_of),
                    level_uid: level_uid(e),
                    points,
                    start_tangent: tangents.map(|t| v3(t.0.as_vec())),
                    end_tangent: tangents.map(|t| v3(t.1.as_vec())),
                    diameter,
                    width,
                    height,
                    insulation: mm(mep::keys::INSULATION_THICKNESS),
                    lining: mm(mep::keys::LINING_THICKNESS),
                    pinned: e.pinned,
                }));
            }
            ElementBody::FamilyInstance(fi) if is_fitting(doc, e) => {
                let part = mep::fitting::part_type_of(doc, e)
                    .map(|p| p.name())
                    .unwrap_or_default();
                let family_name = ferro_core::model::family_type::definition_of(doc, e)
                    .map(|d| d.name.clone())
                    .unwrap_or_default();
                let connected = connectors_of(doc, e)
                    .iter()
                    .map(|c| {
                        mep::resolve::connected_to(doc, e.id, c.index)
                            .first()
                            .and_then(|(o, i)| {
                                Some(OpConnectorRef {
                                    uid: uid_of(*o)?,
                                    connector: *i,
                                })
                            })
                    })
                    .collect();
                fittings.push(RevitOp::MepFitting(OpMepFitting {
                    uid: e.uid.to_string(),
                    signature: String::new(),
                    part_type: part.into(),
                    category: e.category.revit_builtin().into(),
                    family_name,
                    point: p3(fi.point.x, fi.point.y, fi.point.z),
                    connected,
                }));
            }
            ElementBody::MepSystem(s) => {
                let Some(t) = e.type_id.and_then(uid_of) else {
                    continue;
                };
                systems.push(RevitOp::MepSystem(OpMepSystem {
                    uid: e.uid.to_string(),
                    signature: String::new(),
                    name: e.label(),
                    system_type_uid: t,
                    seed_uids: s.seeds.iter().filter_map(|x| uid_of(*x)).collect(),
                    base_uid: s.base_equipment.and_then(uid_of),
                }));
            }
            _ => {}
        }
    }
    let mut connections = Vec::new();
    for row in doc.relationships() {
        let (Some(idx), [a, b]) = (row.connectors, row.elements.as_slice()) else {
            continue;
        };
        let (Some(ua), Some(ub)) = (uid_of(*a), uid_of(*b)) else {
            continue;
        };
        connections.push(RevitOp::MepConnection(OpMepConnection {
            uid: row.uid.to_string(),
            signature: String::new(),
            a: OpConnectorRef {
                uid: ua,
                connector: idx[0],
            },
            b: OpConnectorRef {
                uid: ub,
                connector: idx[1],
            },
        }));
    }
    types
        .into_iter()
        .chain(curves)
        .chain(fittings)
        .chain(connections)
        .chain(systems)
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::plan::{plan, RevitOp, RevitState};
    use ferro_core::model::mep::fitting::BUILTIN_FITTINGS;
    use ferro_core::model::Document;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::{json, Value};

    /// The MEP ops of a riser and a tilted elbow route, with `elbow` loaded
    /// as the pipe elbow family first.
    fn route_ops(elbow: Value) -> Vec<RevitOp> {
        let mut s = Session::new(Document::new("P"), Box::new(SequentialIds::new(1)));
        let run = |s: &mut Session, tool: &str, args: Value| {
            let cmd = AnyCommand::from_tool(tool, &args).unwrap();
            s.execute(cmd, &ExecContext::user())
                .unwrap_or_else(|f| panic!("{tool}: {f:?}"))
                .output
        };
        run(&mut s, "load_family", json!({ "family": elbow }));
        run(
            &mut s,
            "create_pipe",
            json!({"points": [[0, 0, 500], [2000, 0, 500], [2000, 0, 3000]], "size": {"diameter": 50}}),
        );
        run(
            &mut s,
            "create_pipe",
            json!({"points": [[0, 5000, 500], [2000, 5000, 500], [3000, 5000, 1500]], "size": {"diameter": 50}}),
        );
        plan(s.doc(), &RevitState::default(), None)
            .into_iter()
            .filter(|o| {
                matches!(
                    o,
                    RevitOp::MepFitting(_) | RevitOp::MepCurve(_) | RevitOp::MepConnection(_)
                )
            })
            .collect()
    }

    #[test]
    fn work_plane_fittings_export_like_the_face_hosted_version_1() {
        let (_, _, text) = BUILTIN_FITTINGS
            .iter()
            .find(|(d, p, _)| *d == "pipe" && *p == "elbow")
            .unwrap();
        let v2: Value = serde_json::from_str(text).unwrap();
        assert_eq!(
            (&v2["family"]["host"], &v2["family"]["version"]),
            (&json!("work_plane"), &json!(2))
        );
        let mut v1 = v2.clone();
        v1["family"]["version"] = json!(1);
        v1["family"]["host"] = json!("face");
        let old = route_ops(v1);
        let new = route_ops(v2);
        let fittings = |ops: &[RevitOp]| {
            ops.iter()
                .filter(|o| matches!(o, RevitOp::MepFitting(_)))
                .count()
        };
        assert_eq!(fittings(&new), 2, "{new:?}");
        assert_eq!(new, old);
        for o in &new {
            if let RevitOp::MepFitting(f) = o {
                assert_eq!(
                    (f.part_type.as_str(), f.category.as_str()),
                    ("elbow", "OST_PipeFitting")
                );
                assert!(f.connected.iter().all(Option::is_some), "{f:?}");
            }
        }
    }
}
