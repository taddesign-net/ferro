//! Work planes → Revit `SketchPlane` (ADR 0037 §6). A work plane is sent as
//! a sketch plane made from its resolved plane; the views that use it get it
//! as `View.SketchPlane`. Lengths in feet.

use crate::plan::{p3, r, RevitOp};
use ferro_core::model::view::ViewType;
use ferro_core::model::{Document, ElementBody};
use serde::{Deserialize, Serialize};

/// A Revit view, found by name and `ViewType` member (`"FloorPlan"`,
/// `"ThreeD"`, `"Section"`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct OpViewRef {
    pub name: String,
    pub view_type: String,
}

/// `SketchPlane.Create(doc, Plane.CreateByOriginAndBasis(origin, x_axis,
/// y_axis))` (origin in feet, unit axes), named `name`, then
/// `View.SketchPlane` on each of `views`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpSketchPlane {
    pub uid: String,
    pub signature: String,
    pub name: String,
    pub origin: [f64; 3],
    pub x_axis: [f64; 3],
    pub y_axis: [f64; 3],
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub views: Vec<OpViewRef>,
}

/// The Revit `ViewType` member of a view type.
fn revit_view_type(t: &ViewType) -> &'static str {
    match t {
        ViewType::View3D { .. } => "ThreeD",
        ViewType::PlanView { .. } => "FloorPlan",
        ViewType::SectionView { .. } => "Section",
    }
}

/// `sketch_plane` ops for every work plane, in document order, each with the
/// views that use it sorted by name.
pub(crate) fn sketch_plane_ops(doc: &Document) -> Vec<RevitOp> {
    let mut ops = Vec::new();
    for e in doc.elements() {
        let ElementBody::WorkPlane(wp) = &e.body else {
            continue;
        };
        let mut views: Vec<OpViewRef> = doc
            .elements()
            .filter_map(|v| match &v.body {
                ElementBody::View(view) if view.work_plane == Some(e.id) => Some(OpViewRef {
                    name: v.label(),
                    view_type: revit_view_type(&view.view_type).into(),
                }),
                _ => None,
            })
            .collect();
        views.sort();
        let o = wp.plane.origin();
        let unit = |v: ferro_core::Vec3| [r(v.x), r(v.y), r(v.z)];
        ops.push(RevitOp::SketchPlane(OpSketchPlane {
            uid: e.uid.to_string(),
            signature: String::new(),
            name: e.label(),
            origin: p3(o.x, o.y, o.z),
            x_axis: unit(wp.plane.x_axis().as_vec()),
            y_axis: unit(wp.plane.y_axis().as_vec()),
            views,
        }));
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plan::tests_support::house;
    use crate::plan::{plan, RevitRecord, RevitState};
    use crate::MM_PER_FT;
    use ferro_core::ops::{AnyCommand, ExecContext};
    use ferro_core::{ElementId, Session};
    use serde_json::{json, Value};

    fn exec(s: &mut Session, name: &str, args: Value) -> Value {
        s.execute(
            AnyCommand::from_tool(name, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"))
        .output
    }

    fn sketch_planes(ops: &[RevitOp]) -> Vec<&OpSketchPlane> {
        ops.iter()
            .filter_map(|o| match o {
                RevitOp::SketchPlane(p) => Some(p),
                _ => None,
            })
            .collect()
    }

    fn records(ops: &[RevitOp]) -> RevitState {
        RevitState {
            elements: ops
                .iter()
                .filter(|o| !o.uid().is_empty())
                .map(|o| RevitRecord {
                    ferro_uid: o.uid().into(),
                    unique_id: format!("r-{}", o.uid()),
                    signature: o.signature().into(),
                })
                .collect(),
        }
    }

    fn id(v: &Value) -> ElementId {
        serde_json::from_value(v["element"].clone()).unwrap()
    }

    #[test]
    fn work_plane_becomes_a_sketch_plane_in_feet_with_its_views() {
        let mut s = house();
        let wp = id(&exec(
            &mut s,
            "create_work_plane",
            json!({"host": {"level": 1}, "offset": 304.8 * 2.0, "name": "Above L1"}),
        ));
        let plan_view = id(&exec(
            &mut s,
            "create_view",
            json!({"name": "Level 1", "view_type": "plan_view", "level": 1}),
        ));
        exec(
            &mut s,
            "set_view",
            json!({"view": plan_view, "work_plane": wp}),
        );
        let ops = plan(s.doc(), &RevitState::default(), None);
        let sp = sketch_planes(&ops);
        assert_eq!(sp.len(), 1);
        let sp = sp[0];
        assert_eq!(sp.name, "Above L1");
        let level_z = s
            .doc()
            .get(ElementId(1))
            .unwrap()
            .as_level()
            .unwrap()
            .elevation
            .mm();
        assert!(
            (sp.origin[2] - (level_z / MM_PER_FT + 2.0)).abs() < 1e-9,
            "{:?}",
            sp.origin
        );
        assert_eq!((sp.x_axis, sp.y_axis), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        assert_eq!(
            sp.views,
            [OpViewRef {
                name: "Level 1".into(),
                view_type: "FloorPlan".into()
            }]
        );
        let v = serde_json::to_value(
            &ops[ops
                .iter()
                .position(|o| matches!(o, RevitOp::SketchPlane(_)))
                .unwrap()],
        )
        .unwrap();
        assert_eq!(v["op"], "sketch_plane");
        // After the levels and reference planes it may be built on.
        let at = |f: &dyn Fn(&RevitOp) -> bool| ops.iter().position(f).unwrap();
        assert!(
            at(&|o| matches!(o, RevitOp::Level { .. }))
                < at(&|o| matches!(o, RevitOp::SketchPlane(_)))
        );
    }

    #[test]
    fn tilted_plane_far_away_and_resends_only_on_change() {
        let mut s = house();
        let c = std::f64::consts::FRAC_1_SQRT_2;
        let wp = id(&exec(
            &mut s,
            "create_work_plane",
            json!({"host": {"plane": {"origin": {"x": 5.0e6, "y": -5.0e6, "z": 3000},
                   "x_axis": {"x": c, "y": c, "z": 0}, "y_axis": {"x": 0, "y": 0, "z": 1}}}}),
        ));
        let ops = plan(s.doc(), &RevitState::default(), None);
        let sp = sketch_planes(&ops)[0].clone();
        assert!((sp.origin[0] - 5.0e6 / MM_PER_FT).abs() < 1e-6);
        assert!((sp.x_axis[0] - c).abs() < 1e-9 && (sp.x_axis[1] - c).abs() < 1e-9);
        assert_eq!(sp.y_axis, [0.0, 0.0, 1.0]);
        let state = records(&ops);
        assert!(sketch_planes(&plan(s.doc(), &state, None)).is_empty());
        exec(
            &mut s,
            "set_work_plane",
            json!({"work_plane": wp, "offset": 100}),
        );
        let changed = plan(s.doc(), &state, None);
        assert_eq!(sketch_planes(&changed).len(), 1);
        // Deleted in Ferro: deleted in Revit like any synced element.
        exec(&mut s, "delete_elements", json!({"elements": [wp]}));
        let gone = plan(s.doc(), &state, None);
        assert!(gone
            .iter()
            .any(|o| matches!(o, RevitOp::Delete { ferro_uid, .. } if *ferro_uid == sp.uid)));
    }
}
