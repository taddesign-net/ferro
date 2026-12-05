//! Direct families to Revit (ADR 0030 §1): a family whose geometry became
//! Direct goes as a loadable family built from its solids (family
//! free-form solids), and its instances as instances of it, so the family
//! and its type names round-trip.

use crate::plan::{p3, r, RevitOp};
use ferro_core::algo::body_mesh;
use ferro_core::model::family_type::{family_of, types_of};
use ferro_core::model::{Document, Element, ElementBody};
use ferro_core::Category;
use serde::{Deserialize, Serialize};

/// A triangle mesh in feet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpMesh {
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
}

/// A Direct family as a Revit loadable family: a family document from the
/// `template` (`door`, `window` or `generic`) in the family's category, its
/// solids as `FreeFormElement`s (family frame, feet), one family type per
/// name, then loaded into the project. `uid` is the Ferro family's.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpDirectFamily {
    pub uid: String,
    pub signature: String,
    /// The family name in Revit.
    pub name: String,
    /// `BuiltInCategory` name, e.g. `OST_Doors`.
    pub category: String,
    /// `door`, `window` or `generic`.
    pub template: String,
    /// The family's type names.
    pub types: Vec<String>,
    /// The Direct form's solids.
    pub solid: OpMesh,
    /// Width and height of a door's or window's host cut, feet; the
    /// template's opening is set to it in every type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opening: Option<[f64; 2]>,
}

/// An instance of a Direct family that no wall hosts:
/// `NewFamilyInstance(point, symbol, level)`, turned by `rotation` about Z,
/// then flipped. `point` is at the level's elevation; `offset` lifts it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpFamilyInstance {
    pub uid: String,
    pub signature: String,
    pub name: String,
    pub family_uid: String,
    pub type_name: String,
    /// `BuiltInCategory` name.
    pub category: String,
    pub level_uid: String,
    /// Feet.
    pub point: [f64; 3],
    /// Above the level, feet.
    pub offset: f64,
    /// Radians about Z, counter-clockwise from model X.
    pub rotation: f64,
    /// Mirrored across the family's hand axis (Revit `flipHand()`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_hand: bool,
    /// Mirrored across the family's facing axis (Revit `flipFacing()`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub flip_facing: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_created: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase_demolished: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub pinned: bool,
}

/// Where an instance of a Direct family points: its family and type.
pub(crate) struct DirectRef {
    pub family_uid: String,
    pub family_name: String,
    pub type_name: String,
    /// Host cut width and height, mm (doors and windows).
    pub size: Option<(f64, f64)>,
}

/// The Direct family of instance `e`, if its family is Direct.
pub(crate) fn direct_ref(doc: &Document, e: &Element) -> Option<DirectRef> {
    if !matches!(e.body, ElementBody::FamilyInstance(_)) {
        return None;
    }
    let fam = doc.get(family_of(doc, e)?)?;
    let def = &fam.as_family()?.family;
    if !def.is_direct() {
        return None;
    }
    let t = doc.get(e.type_id?)?;
    Some(DirectRef {
        family_uid: fam.uid.to_string(),
        family_name: def.name.clone(),
        type_name: t.label(),
        size: def.direct_opening_size(),
    })
}

fn template(c: Category) -> &'static str {
    match c {
        Category::Doors => "door",
        Category::Windows => "window",
        _ => "generic",
    }
}

/// One [`OpDirectFamily`] per Direct family that has an instance to send
/// (MEP fittings go their own way, ADR 0019 §11).
pub(crate) fn direct_family_ops(doc: &Document) -> Vec<RevitOp> {
    let mut out = Vec::new();
    for fam in doc.elements() {
        let Some(f) = fam.as_family() else { continue };
        let def = &f.family;
        let Some(body) = def.direct_body() else {
            continue;
        };
        let used = doc.elements().any(|e| {
            matches!(e.body, ElementBody::FamilyInstance(_))
                && family_of(doc, e) == Some(fam.id)
                && !crate::mep::is_fitting(doc, e)
        });
        if !used {
            continue;
        }
        let Ok(m) = body_mesh(body) else { continue };
        if m.indices.is_empty() {
            continue;
        }
        let opening = matches!(def.category, Category::Doors | Category::Windows)
            .then(|| def.direct_opening_size())
            .flatten()
            .map(|(w, h)| [r(crate::ft(w)), r(crate::ft(h))]);
        out.push(RevitOp::DirectFamily(OpDirectFamily {
            uid: fam.uid.to_string(),
            signature: String::new(),
            name: def.name.clone(),
            category: def.category.revit_builtin().into(),
            template: template(def.category).into(),
            types: types_of(doc, fam.id).iter().map(|t| t.label()).collect(),
            solid: OpMesh {
                vertices: m.positions.iter().map(|p| p3(p.x, p.y, p.z)).collect(),
                triangles: m.indices.clone(),
            },
            opening,
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::import::{
        import, RevitCurve, RevitFamilyInstance, RevitLayer, RevitLevel, RevitOpening,
        RevitSnapshot, RevitType, RevitWall,
    };
    use crate::plan::{plan, RevitRecord, RevitState};
    use ferro_core::model::opening::opening_size;
    use ferro_core::model::ElementId;
    use ferro_core::ops::{AnyCommand, ExecContext};
    use ferro_core::Session;
    use serde_json::{json, Value};

    fn run(s: &mut Session, name: &str, args: Value) -> Value {
        s.execute(
            AnyCommand::from_tool(name, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"))
        .output
    }

    fn door(s: &Session) -> ElementId {
        s.doc()
            .elements()
            .find(|e| e.category == Category::Doors && e.as_family_instance().is_some())
            .unwrap()
            .id
    }

    /// The house with its door's family made Direct and its top face
    /// pulled up 100 mm (the family's form, so every instance).
    fn edited_house() -> Session {
        let mut s = crate::plan::tests_support::house();
        let d = door(&s);
        run(
            &mut s,
            "set_geometry_source",
            json!({"element": d, "source": "direct"}),
        );
        let body = &s
            .doc()
            .get(d)
            .unwrap()
            .as_family_instance()
            .unwrap()
            .geometry;
        let top = body
            .face_ids()
            .max_by(|a, b| {
                let z = |f| body.face_normal(f).map(|n| n.as_vec().z).unwrap_or(-2.0);
                z(*a).total_cmp(&z(*b))
            })
            .unwrap();
        run(
            &mut s,
            "push_pull_face",
            json!({"element": d, "face": top, "distance": 100}),
        );
        s
    }

    fn direct_family_op(ops: &[RevitOp]) -> &OpDirectFamily {
        ops.iter()
            .find_map(|o| match o {
                RevitOp::DirectFamily(f) => Some(f),
                _ => None,
            })
            .expect("a direct_family op")
    }

    /// Enclosed volume of a closed mesh, ft³ (divergence theorem).
    fn volume(m: &OpMesh) -> f64 {
        m.triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.vertices[i as usize]);
                (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                    + a[2] * (b[0] * c[1] - b[1] * c[0]))
                    / 6.0
            })
            .sum::<f64>()
            .abs()
    }

    /// What Revit would report after applying `ops` (the add-in tags each
    /// element with its Ferro uid; families by name).
    fn snapshot(ops: &[RevitOp]) -> RevitSnapshot {
        let mut snap = RevitSnapshot::default();
        let family_names: std::collections::HashMap<&str, &str> = ops
            .iter()
            .filter_map(|o| match o {
                RevitOp::DirectFamily(f) => Some((f.uid.as_str(), f.name.as_str())),
                _ => None,
            })
            .collect();
        for op in ops {
            match op {
                RevitOp::Level {
                    uid,
                    name,
                    elevation,
                    ..
                } => snap.levels.push(RevitLevel {
                    unique_id: format!("r-{uid}"),
                    ferro_uid: Some(uid.clone()),
                    name: name.clone(),
                    elevation: *elevation,
                    pinned: None,
                    workset: None,
                }),
                RevitOp::WallType {
                    uid, name, layers, ..
                } => snap.wall_types.push(RevitType {
                    unique_id: format!("r-{uid}"),
                    ferro_uid: Some(uid.clone()),
                    name: name.clone(),
                    layers: layers
                        .iter()
                        .map(|l| RevitLayer {
                            function: l.function.clone(),
                            width: l.width,
                            material_name: None,
                        })
                        .collect(),
                }),
                RevitOp::Wall {
                    uid,
                    type_uid,
                    level_uid,
                    curve,
                    base_offset,
                    height,
                    top_level_uid,
                    top_offset,
                    location_line,
                    ..
                } => snap.walls.push(RevitWall {
                    unique_id: format!("r-{uid}"),
                    ferro_uid: Some(uid.clone()),
                    name: None,
                    type_unique_id: format!("r-{type_uid}"),
                    level_unique_id: format!("r-{level_uid}"),
                    curve: RevitCurve {
                        start: curve.start,
                        end: curve.end,
                        mid: curve.mid,
                    },
                    base_offset: *base_offset,
                    height: *height,
                    top_level_unique_id: top_level_uid.as_ref().map(|u| format!("r-{u}")),
                    top_offset: *top_offset,
                    location_line: *location_line,
                    pinned: None,
                    workset: None,
                }),
                RevitOp::Opening {
                    uid,
                    name,
                    kind,
                    host_uid,
                    point,
                    width,
                    height,
                    sill,
                    family_uid,
                    type_name,
                    ..
                } => snap.openings.push(RevitOpening {
                    unique_id: format!("r-{uid}"),
                    ferro_uid: Some(uid.clone()),
                    name: name.clone(),
                    kind: kind.clone(),
                    host_unique_id: format!("r-{host_uid}"),
                    point: *point,
                    width: *width,
                    height: *height,
                    sill: *sill,
                    family_name: family_uid
                        .as_deref()
                        .and_then(|f| family_names.get(f))
                        .map(|n| n.to_string()),
                    type_name: type_name.clone(),
                    pinned: None,
                    workset: None,
                }),
                // Revit's `HandFlipped` / `FacingFlipped` after `flipHand()` /
                // `flipFacing()`.
                RevitOp::FamilyInstance(fi) => snap.family_instances.push(RevitFamilyInstance {
                    unique_id: format!("r-{}", fi.uid),
                    ferro_uid: Some(fi.uid.clone()),
                    family_name: family_names
                        .get(fi.family_uid.as_str())
                        .map(|n| n.to_string()),
                    type_name: Some(fi.type_name.clone()),
                    flip_hand: fi.flip_hand,
                    flip_facing: fi.flip_facing,
                    pinned: Some(fi.pinned),
                    workset: None,
                }),
                _ => {}
            }
        }
        snap
    }

    fn names(s: &Session, d: ElementId) -> (String, String, bool) {
        let doc = s.doc();
        let e = doc.get(d).unwrap();
        let t = doc.get(e.type_id.unwrap()).unwrap();
        let f = doc.get(family_of(doc, e).unwrap()).unwrap();
        let def = &f.as_family().unwrap().family;
        (def.name.clone(), t.label(), def.is_direct())
    }

    #[test]
    fn a_freely_edited_door_round_trips_with_its_family_and_type_names() {
        let mut s = edited_house();
        let d = door(&s);
        let before = names(&s, d);
        assert!(before.2, "the door's family is Direct");
        let ops = plan(s.doc(), &RevitState::default(), None);
        let fam = direct_family_op(&ops);
        assert_eq!(fam.name, before.0);
        assert!(fam.types.contains(&before.1), "{:?}", fam.types);
        assert_eq!(
            (fam.category.as_str(), fam.template.as_str()),
            ("OST_Doors", "door")
        );
        assert!(fam.opening.is_some());
        assert!(!fam.solid.triangles.is_empty());
        // The edited shape goes: the family solid holds more than the unedited one.
        let plain = {
            let mut p = crate::plan::tests_support::house();
            let pd = door(&p);
            run(
                &mut p,
                "set_geometry_source",
                json!({"element": pd, "source": "direct"}),
            );
            volume(&direct_family_op(&plan(p.doc(), &RevitState::default(), None)).solid)
        };
        assert!(
            volume(&fam.solid) > plain + 1e-6,
            "edited {} plain {plain}",
            volume(&fam.solid)
        );
        let door_uid = s.doc().get(d).unwrap().uid.to_string();
        let opening = ops
            .iter()
            .find(|o| matches!(o, RevitOp::Opening { uid, .. } if *uid == door_uid))
            .unwrap();
        let RevitOp::Opening {
            family_uid,
            type_name,
            width,
            ..
        } = opening
        else {
            unreachable!()
        };
        assert_eq!(family_uid.as_deref(), Some(fam.uid.as_str()));
        assert_eq!(type_name.as_deref(), Some(before.1.as_str()));
        assert!(*width > 0.0);
        // Ordered before the instances that place it.
        let at = |f: &dyn Fn(&RevitOp) -> bool| ops.iter().position(f).unwrap();
        assert!(
            at(&|o| matches!(o, RevitOp::DirectFamily(_)))
                < at(&|o| matches!(o, RevitOp::Opening { .. }))
        );

        // Revit holds it now: planning again sends nothing new.
        let state = RevitState {
            elements: ops
                .iter()
                .filter(|o| !o.uid().is_empty())
                .map(|o| RevitRecord {
                    ferro_uid: o.uid().to_string(),
                    unique_id: format!("r-{}", o.uid()),
                    signature: o.signature().to_string(),
                })
                .collect(),
        };
        let again = plan(s.doc(), &state, None);
        assert!(
            again.iter().all(|o| matches!(o, RevitOp::Warning { .. })),
            "{again:?}"
        );

        // And back: importing what Revit reports changes nothing and keeps
        // the family, its type and its Direct geometry.
        let geometry = s.doc().get(d).unwrap().geometry().unwrap().clone();
        let snap = snapshot(&ops);
        let report = import(&mut s, &ExecContext::user(), &snap);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(report.updated, 0, "{report:?}");
        assert_eq!(names(&s, d), before);
        assert_eq!(s.doc().get(d).unwrap().geometry(), Some(&geometry));
    }

    #[test]
    fn a_direct_door_moved_or_swapped_in_revit_keeps_its_family() {
        let mut s = edited_house();
        let d = door(&s);
        let before = names(&s, d);
        let size = opening_size(s.doc(), s.doc().get(d).unwrap()).unwrap();
        let ops = plan(s.doc(), &RevitState::default(), None);
        let mut snap = snapshot(&ops);
        let o = &mut snap.openings[0];
        // Moved 1 ft along its wall (the wall runs along +Y).
        o.point[1] += 1.0;
        o.width = 99.0;
        let report = import(&mut s, &ExecContext::user(), &snap);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(report.updated, 1);
        let moved = opening_size(s.doc(), s.doc().get(d).unwrap()).unwrap();
        assert!((moved.position - size.position - 304.8).abs() < 1e-6);
        assert!(
            (moved.width - size.width).abs() < 1e-9,
            "the shape is the family's"
        );
        assert_eq!(names(&s, d), before);

        snap.openings[0].type_name = Some("Revit 813 x 2032".into());
        let report = import(&mut s, &ExecContext::user(), &snap);
        assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
        assert!(report.warnings[0].contains("kept"));
        assert_eq!(names(&s, d), before);
    }

    #[test]
    fn a_free_standing_instance_of_a_direct_family_is_placed_as_that_family() {
        let mut s = crate::plan::tests_support::house();
        let pkg =
            ferro_core::model::family::builtin(ferro_core::model::family::BUILTIN_FURNITURE[0].1)
                .unwrap();
        let o = run(&mut s, "load_family", json!({ "family": pkg }));
        let t: Vec<ElementId> = serde_json::from_value(o["types"].clone()).unwrap();
        let o = run(
            &mut s,
            "place_family_instance",
            json!({"type": t[0], "point": {"x": 2000, "y": 1000, "z": 0}, "level": 1}),
        );
        let bed: ElementId = serde_json::from_value(o["element"].clone()).unwrap();
        let shape = |s: &Session| {
            let ops = plan(s.doc(), &RevitState::default(), None);
            let uid = s.doc().get(bed).unwrap().uid.to_string();
            ops.into_iter().find(|o| o.uid() == uid).unwrap()
        };
        assert!(matches!(shape(&s), RevitOp::DirectShape { .. }));
        run(
            &mut s,
            "set_geometry_source",
            json!({"element": bed, "source": "direct"}),
        );
        let RevitOp::FamilyInstance(fi) = shape(&s) else {
            panic!("a family_instance op")
        };
        let (family, type_name, _) = names(&s, bed);
        assert_eq!(fi.type_name, type_name);
        let ops = plan(s.doc(), &RevitState::default(), None);
        let fam = direct_family_op(&ops);
        assert_eq!(
            (fam.uid.as_str(), fam.name.as_str()),
            (fi.family_uid.as_str(), family.as_str())
        );
        assert_eq!(fam.template, "generic");
        assert!(fam.opening.is_none());
        assert_eq!(fi.point, [r(crate::ft(2000.0)), r(crate::ft(1000.0)), 0.0]);
        assert_eq!((fi.offset, fi.rotation), (0.0, 0.0));
    }

    /// The house with a bed of a Direct family placed at `at` (mm), turned
    /// by `degrees` and flipped as asked.
    fn flipped_bed(at: [f64; 2], degrees: f64, hand: bool, facing: bool) -> (Session, ElementId) {
        let mut s = crate::plan::tests_support::house();
        let pkg =
            ferro_core::model::family::builtin(ferro_core::model::family::BUILTIN_FURNITURE[0].1)
                .unwrap();
        let o = run(&mut s, "load_family", json!({ "family": pkg }));
        let t: Vec<ElementId> = serde_json::from_value(o["types"].clone()).unwrap();
        let o = run(
            &mut s,
            "place_family_instance",
            json!({"type": t[0], "point": {"x": at[0], "y": at[1], "z": 0}, "level": 1,
                   "rotation": degrees.to_radians()}),
        );
        let bed: ElementId = serde_json::from_value(o["element"].clone()).unwrap();
        run(
            &mut s,
            "set_geometry_source",
            json!({"element": bed, "source": "direct"}),
        );
        if hand || facing {
            run(
                &mut s,
                "set_family_instance",
                json!({"element": bed, "flip_hand": hand, "flip_facing": facing}),
            );
        }
        (s, bed)
    }

    fn instance_op(s: &Session, e: ElementId) -> (Vec<RevitOp>, OpFamilyInstance) {
        let ops = plan(s.doc(), &RevitState::default(), None);
        let uid = s.doc().get(e).unwrap().uid.to_string();
        let fi = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::FamilyInstance(f) if f.uid == uid => Some(f.clone()),
                _ => None,
            })
            .expect("a family_instance op");
        (ops, fi)
    }

    fn flips(s: &Session, e: ElementId) -> (bool, bool) {
        let fi = s
            .doc()
            .get(e)
            .unwrap()
            .as_family_instance()
            .unwrap()
            .clone();
        (fi.flip_hand, fi.flip_facing)
    }

    #[test]
    fn a_flipped_free_standing_direct_instance_sends_and_imports_its_flips() {
        for degrees in [0.0, 30.0, 45.0] {
            for at in [[2000.0, 1000.0], [5_000_000.0, -5_000_000.0]] {
                for (hand, facing) in [(true, false), (false, true), (true, true)] {
                    let case = format!("{degrees}° at {at:?} hand {hand} facing {facing}");
                    let (mut s, bed) = flipped_bed(at, degrees, hand, facing);
                    let (ops, fi) = instance_op(&s, bed);
                    assert_eq!((fi.flip_hand, fi.flip_facing), (hand, facing), "{case}");
                    let text = serde_json::to_value(RevitOp::FamilyInstance(fi.clone())).unwrap();
                    assert_eq!(text.get("flip_hand").is_some(), hand, "{case}: {text}");
                    assert_eq!(text.get("flip_facing").is_some(), facing, "{case}: {text}");
                    let rot = s
                        .doc()
                        .get(bed)
                        .unwrap()
                        .as_family_instance()
                        .unwrap()
                        .rotation;
                    assert!(
                        (fi.rotation - crate::envelope::rad(rot.rad())).abs() < 1e-12,
                        "{case}"
                    );

                    // Back from Revit as sent: nothing changes.
                    let geometry = s.doc().get(bed).unwrap().geometry().unwrap().clone();
                    let report = import(&mut s, &ExecContext::user(), &snapshot(&ops));
                    assert!(report.warnings.is_empty(), "{case}: {:?}", report.warnings);
                    assert_eq!(report.updated, 0, "{case}: {report:?}");
                    assert_eq!(flips(&s, bed), (hand, facing), "{case}");
                    assert_eq!(
                        s.doc().get(bed).unwrap().geometry(),
                        Some(&geometry),
                        "{case}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_flip_made_in_revit_imports_as_one_step_that_undoes() {
        let (mut s, bed) = flipped_bed([2000.0, 1000.0], 30.0, false, false);
        let (ops, _) = instance_op(&s, bed);
        let mut snap = snapshot(&ops);
        snap.family_instances[0].flip_hand = true;
        let depth = s.undo_depth();
        let report = import(&mut s, &ExecContext::user(), &snap);
        assert!(report.warnings.is_empty(), "{:?}", report.warnings);
        assert_eq!(report.updated, 1);
        assert_eq!(flips(&s, bed), (true, false));
        assert!(instance_op(&s, bed).1.flip_hand);
        assert_eq!(s.undo_depth(), depth + 1);
        s.undo();
        assert_eq!(flips(&s, bed), (false, false));
    }

    #[test]
    fn an_unflipped_instance_sends_nothing_new() {
        let (s, bed) = flipped_bed([2000.0, 1000.0], 45.0, false, false);
        let (_, fi) = instance_op(&s, bed);
        let text = serde_json::to_value(RevitOp::FamilyInstance(fi.clone())).unwrap();
        assert!(
            text.get("flip_hand").is_none() && text.get("flip_facing").is_none(),
            "{text}"
        );
        // An add-in's op without the keys reads as unflipped.
        let back: RevitOp = serde_json::from_value(text).unwrap();
        assert_eq!(back, RevitOp::FamilyInstance(fi));
    }

    #[test]
    fn unknown_or_swapped_instances_from_revit_change_nothing() {
        let (mut s, bed) = flipped_bed([2000.0, 1000.0], 0.0, true, false);
        let (ops, _) = instance_op(&s, bed);
        let mut snap = snapshot(&ops);
        let mut stranger = snap.family_instances[0].clone();
        stranger.unique_id = "r-stranger".into();
        stranger.ferro_uid = Some("not-a-ferro-uid".into());
        stranger.flip_hand = false;
        snap.family_instances.push(stranger);
        snap.family_instances[0].type_name = Some("Revit Queen".into());
        let report = import(&mut s, &ExecContext::user(), &snap);
        assert_eq!(report.updated, 0, "{report:?}");
        assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
        assert!(report.warnings[0].contains("kept"));
        assert_eq!(flips(&s, bed), (true, false));
    }

    #[test]
    fn a_swapped_family_keeps_ferros_flips() {
        for (degrees, at) in [(0.0, [2000.0, 1000.0]), (30.0, [5_000_000.0, 5_000_000.0])] {
            let (mut s, bed) = flipped_bed(at, degrees, true, false);
            let (ops, _) = instance_op(&s, bed);
            let mut snap = snapshot(&ops);
            let r = &mut snap.family_instances[0];
            r.family_name = Some("Revit Bed".into());
            r.flip_hand = false;
            r.flip_facing = true;
            let depth = s.undo_depth();
            let report = import(&mut s, &ExecContext::user(), &snap);
            assert_eq!(report.updated, 0, "{degrees}°: {report:?}");
            assert_eq!(report.warnings.len(), 1, "{:?}", report.warnings);
            assert!(report.warnings[0].contains("kept"));
            assert_eq!(flips(&s, bed), (true, false), "{degrees}°");
            assert_eq!(s.undo_depth(), depth, "{degrees}°");
        }
    }
}
