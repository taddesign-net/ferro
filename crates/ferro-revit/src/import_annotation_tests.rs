use super::super::tests::revit_house;
use super::super::{import, ImportReport, RevitSnapshot};
use super::*;
use ferro_core::model::text_note::{HorizontalAlign, TextNote};
use ferro_core::model::{Document, Element};
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::Session;

fn empty() -> Session {
    Session::new(Document::new("From Revit"), Box::new(SequentialIds::new(7)))
}

fn plan_view(u: &str, level: &str) -> RevitView {
    RevitView {
        unique_id: u.into(),
        name: format!("Plan {level}"),
        kind: "plan".into(),
        level_unique_id: Some(level.into()),
        scale: 100,
    }
}

fn note(u: &str, text: &str, rotation: f64) -> RevitTextNote {
    RevitTextNote {
        unique_id: u.into(),
        ferro_uid: None,
        view_unique_id: "v1".into(),
        type_unique_id: "tt".into(),
        position: [10.0, 4.0, 0.0],
        width: Some(0.25),
        text: text.into(),
        content: None,
        case: None,
        all_caps: false,
        bold: true,
        italic: false,
        underline: false,
        horizontal: "center".into(),
        vertical: "middle".into(),
        rotation,
        leaders: vec![RevitLeader {
            end: [2.0, 5.0, 0.0],
            elbow: Some([6.0, 6.0, 0.0]),
        }],
        pinned: None,
    }
}

fn wall_face_dim(u: &str, anchor_b: &str) -> RevitDimension {
    RevitDimension {
        unique_id: u.into(),
        ferro_uid: None,
        view_unique_id: "v1".into(),
        shape: "linear".into(),
        // A horizontal line from the door on w1 (x = 0) to a point 3 ft out.
        line: [[0.0, 10.0, 0.0], [1.0, 10.0, 0.0]],
        references: vec![
            RevitDimensionReference {
                element_unique_id: "w1".into(),
                anchor: "face_exterior".into(),
            },
            RevitDimensionReference {
                element_unique_id: "w1".into(),
                anchor: anchor_b.into(),
            },
        ],
        prefix: "W=".into(),
        suffix: String::new(),
        text_override: None,
        pinned: None,
    }
}

fn door_tag(u: &str, tagged: &str) -> RevitTag {
    RevitTag {
        unique_id: u.into(),
        ferro_uid: None,
        view_unique_id: "v1".into(),
        tagged_unique_id: Some(tagged.into()),
        head: [3.0, 5.0, 0.0],
        leader: true,
        end: Some([0.5, 5.0, 0.0]),
        elbow: None,
        vertical: false,
        pinned: None,
    }
}

fn annotated() -> RevitSnapshot {
    let mut s = revit_house();
    s.annotation = Some(RevitAnnotation {
        views: vec![
            plan_view("v1", "l1"),
            RevitView {
                unique_id: "s1".into(),
                name: "Section 1".into(),
                kind: "section".into(),
                level_unique_id: None,
                scale: 50,
            },
        ],
        text_note_types: vec![RevitTextNoteType {
            unique_id: "tt".into(),
            ferro_uid: None,
            name: "2.5mm Arial".into(),
            font: "Arial".into(),
            size: 2.5 / 304.8,
            bold: false,
            italic: false,
            underline: false,
            arrowhead: "dot".into(),
            background: "opaque".into(),
        }],
        text_notes: vec![note("n1", "Phòng khách", 0.0)],
        dimensions: vec![wall_face_dim("dm1", "face_interior")],
        tags: vec![door_tag("g1", "d1")],
    });
    s
}

fn by_revit<'a>(s: &'a Session, r: &ImportReport, u: &str) -> Option<&'a Element> {
    let uid = r.created.iter().find(|(a, _)| a == u)?.1.clone();
    s.doc().elements().find(|e| e.uid.to_string() == uid)
}

fn text_note(e: &Element) -> &TextNote {
    match &e.body {
        ElementBody::TextNote(t) => t,
        _ => panic!("not a text note: {:?}", e.category),
    }
}

/// The add-in tags each Revit element with the uid Ferro created for it.
fn tag_back(snap: &mut RevitSnapshot, r: &ImportReport) {
    let uid: HashMap<&str, &str> = r
        .created
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let set = |u: &str, f: &mut Option<String>| {
        if let Some(x) = uid.get(u) {
            *f = Some(x.to_string());
        }
    };
    for l in &mut snap.levels {
        set(&l.unique_id, &mut l.ferro_uid);
    }
    for t in snap
        .wall_types
        .iter_mut()
        .chain(snap.floor_types.iter_mut())
    {
        set(&t.unique_id, &mut t.ferro_uid);
    }
    for w in &mut snap.walls {
        set(&w.unique_id, &mut w.ferro_uid);
    }
    for f in &mut snap.floors {
        set(&f.unique_id, &mut f.ferro_uid);
    }
    for o in &mut snap.openings {
        set(&o.unique_id, &mut o.ferro_uid);
    }
    if let Some(a) = &mut snap.annotation {
        for t in &mut a.text_note_types {
            set(&t.unique_id, &mut t.ferro_uid);
        }
        for n in &mut a.text_notes {
            set(&n.unique_id, &mut n.ferro_uid);
        }
        for d in &mut a.dimensions {
            set(&d.unique_id, &mut d.ferro_uid);
        }
        for t in &mut a.tags {
            set(&t.unique_id, &mut t.ferro_uid);
        }
    }
    snap.known_ferro_uids
        .extend(uid.values().map(|u| u.to_string()));
    snap.known_ferro_uids.sort();
    snap.known_ferro_uids.dedup();
}

#[test]
fn a_plan_text_note_comes_in_as_a_view_text_note_with_type_text_and_leaders() {
    let mut s = empty();
    let r = import(&mut s, &ExecContext::user(), &annotated());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let e = by_revit(&s, &r, "n1").expect("note imported");
    let t = text_note(e);
    assert_eq!(t.content, "Phòng khách");
    // In the Ferro plan view of Level 1, made for it.
    let view = s.doc().get(t.scope.view().expect("view scope")).unwrap();
    let level = by_revit(&s, &r, "l1").unwrap().id;
    assert_eq!(view.level_id, Some(level));
    assert_eq!(view.name.as_deref(), Some("Plan l1"));
    // Its type, made from the Revit type (paper 2.5 mm, dot leaders).
    let ty = s.doc().get(e.type_id.unwrap()).unwrap();
    assert_eq!(Some(ty.id), by_revit(&s, &r, "tt").map(|x| x.id));
    let ElementBody::TextNoteType(tt) = &ty.body else {
        panic!("type")
    };
    assert!((tt.height.mm() - 2.5).abs() < 1e-9);
    assert_eq!(tt.font, "Arial");
    assert!(!tt.format.bold);
    assert_eq!(t.format.bold, Some(true), "bold overrides the type");
    assert_eq!(t.align.horizontal, HorizontalAlign::Center);
    assert!((t.origin.x - 3048.0).abs() < 1e-6 && (t.origin.y - 1219.2).abs() < 1e-6);
    assert!((t.width.unwrap().mm() - 76.2).abs() < 1e-6);
    assert_eq!(t.leaders.len(), 1);
    assert!((t.leaders[0].end.x - 609.6).abs() < 1e-6);
    assert!((t.leaders[0].elbow.unwrap().y - 1828.8).abs() < 1e-6);
}

#[test]
fn a_resolving_dimension_and_tag_come_in() {
    let mut s = empty();
    let r = import(&mut s, &ExecContext::user(), &annotated());
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    let d = by_revit(&s, &r, "dm1").expect("dimension imported");
    let ElementBody::Dimension(dim) = &d.body else {
        panic!("dimension")
    };
    let w1 = by_revit(&s, &r, "w1").unwrap().id;
    assert!(dim.references.iter().all(|x| x.element() == Some(w1)));
    assert_eq!(dim.prefix, "W=");
    // Wall w1 is 8" thick: the face-to-face distance.
    let v = dim.values();
    assert!((v[0] - 203.2).abs() < 1e-6, "{v:?}");
    // The line lies where Revit drew it (y = 10 ft).
    let seg = dim.segments();
    assert!((seg[0][0].y - 3048.0).abs() < 1e-6, "{seg:?}");
    let g = by_revit(&s, &r, "g1").expect("tag imported");
    let ElementBody::AnnotationTag(tag) = &g.body else {
        panic!("tag")
    };
    assert_eq!(Some(tag.tagged), by_revit(&s, &r, "d1").map(|x| x.id));
    let door = s
        .doc()
        .get(tag.tagged)
        .and_then(|x| ferro_core::model::opening::opening_kind(s.doc(), x));
    assert!(door.is_some(), "tags the door");
    assert!(tag.leader && tag.end.is_some());
}

#[test]
fn unresolved_references_and_other_views_are_reported_not_imported() {
    let mut s = empty();
    let mut snap = annotated();
    let a = snap.annotation.as_mut().unwrap();
    // A wall centre line has no Ferro anchor; a grid is not imported.
    a.dimensions.push(wall_face_dim("dm2", ""));
    let mut grid = wall_face_dim("dm3", "face_interior");
    grid.references[1].element_unique_id = "grid-A".into();
    grid.references[1].anchor = "datum".into();
    a.dimensions.push(grid);
    let mut arc = wall_face_dim("dm4", "face_interior");
    arc.shape = "radial".into();
    a.dimensions.push(arc);
    // A room tag (rooms are not imported) and a linked element's tag.
    a.tags.push(door_tag("g2", "room-1"));
    let mut linked = door_tag("g3", "x");
    linked.tagged_unique_id = None;
    a.tags.push(linked);
    // A note in a section, and one in a view that was not read.
    let mut sec = note("n2", "Section text", 0.0);
    sec.view_unique_id = "s1".into();
    a.text_notes.push(sec);
    let mut lost = note("n3", "Lost", 0.0);
    lost.view_unique_id = "v9".into();
    a.text_notes.push(lost);
    let r = import(&mut s, &ExecContext::user(), &snap);
    for u in ["dm2", "dm3", "dm4", "g2", "g3", "n2", "n3"] {
        assert!(by_revit(&s, &r, u).is_none(), "{u} not imported");
        assert!(
            r.warnings.iter().any(|w| w.contains(u)),
            "{u} reported: {:?}",
            r.warnings
        );
    }
    assert_eq!(r.warnings.len(), 7, "{:?}", r.warnings);
    assert!(r.warnings.iter().any(|w| w.contains("grid-A (datum)")));
    assert!(r.warnings.iter().any(|w| w.contains("section view")));
    // The resolving ones still came in.
    for u in ["n1", "dm1", "g1"] {
        assert!(by_revit(&s, &r, u).is_some(), "{u}");
    }
}

#[test]
fn reimport_changes_only_what_changed_and_deletes_what_revit_deleted() {
    let mut s = empty();
    let mut snap = annotated();
    let r = import(&mut s, &ExecContext::user(), &snap);
    tag_back(&mut snap, &r);
    let n1 = by_revit(&s, &r, "n1").unwrap().id;
    let g1 = by_revit(&s, &r, "g1").unwrap().id;
    let count = s.doc().len();
    let again = import(&mut s, &ExecContext::user(), &snap);
    assert_eq!(
        (again.created.len(), again.updated, again.deleted),
        (0, 0, 0),
        "{again:?}"
    );
    assert_eq!(s.doc().len(), count, "no second plan view");
    // In Revit: edit the note's text and move it; delete the tag.
    let a = snap.annotation.as_mut().unwrap();
    a.text_notes[0].text = "Bếp".into();
    a.text_notes[0].position = [12.0, 4.0, 0.0];
    a.tags.clear();
    let r = import(&mut s, &ExecContext::user(), &snap);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert_eq!((r.updated, r.deleted), (1, 1), "{r:?}");
    let t = text_note(s.doc().get(n1).unwrap());
    assert_eq!(t.content, "Bếp");
    assert!((t.origin.x - 12.0 * 304.8).abs() < 1e-6);
    assert!(!s.doc().contains(g1));
}

/// A wall deleted in Revit with its door, dimension and tag: all go in
/// one delete, nothing is reported.
#[test]
fn a_wall_deleted_with_its_annotation_goes_cleanly() {
    let mut s = empty();
    let mut snap = annotated();
    let r = import(&mut s, &ExecContext::user(), &snap);
    tag_back(&mut snap, &r);
    let ids: Vec<_> = ["w1", "d1", "dm1", "g1"]
        .iter()
        .map(|u| by_revit(&s, &r, u).unwrap().id)
        .collect();
    snap.walls.remove(0);
    snap.openings.clear();
    let a = snap.annotation.as_mut().unwrap();
    a.dimensions.clear();
    a.tags.clear();
    let r = import(&mut s, &ExecContext::user(), &snap);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    for id in ids {
        assert!(!s.doc().contains(id), "{id:?} deleted");
    }
}

#[test]
fn an_old_add_in_without_annotation_leaves_ferro_annotation_alone() {
    let mut s = empty();
    let mut snap = annotated();
    let r = import(&mut s, &ExecContext::user(), &snap);
    tag_back(&mut snap, &r);
    let n1 = by_revit(&s, &r, "n1").unwrap().id;
    snap.annotation = None;
    let r = import(&mut s, &ExecContext::user(), &snap);
    assert_eq!(r.deleted, 0, "{r:?}");
    assert!(s.doc().contains(n1));
}

/// The Ferro content and case stored by `revit_plan` come back while
/// Revit still shows them; an edit in Revit wins.
#[test]
fn stored_content_and_case_survive_and_a_revit_edit_wins() {
    let mut n = note("n1", "Living Room", 0.0);
    n.content = Some("living room".into());
    n.case = Some("title".into());
    assert_eq!(
        content_and_case(&n),
        ("living room".into(), TextCase::Title)
    );
    n.text = "Kitchen".into();
    assert_eq!(content_and_case(&n), ("Kitchen".into(), TextCase::AsTyped));
    let mut caps = note("n2", "exit", 0.0);
    caps.all_caps = true;
    assert_eq!(content_and_case(&caps), ("exit".into(), TextCase::Upper));
}

/// Rotation 0°, 30°, 45° and a note 5 km out: plane facing with the
/// baseline at the Revit angle, position exact.
#[test]
fn rotations_and_far_positions_come_in_exactly() {
    for (i, deg) in [0.0_f64, 30.0, 45.0].into_iter().enumerate() {
        let mut s = empty();
        let mut snap = annotated();
        let a = snap.annotation.as_mut().unwrap();
        a.dimensions.clear();
        a.tags.clear();
        a.text_notes = vec![note("n1", "Note", deg.to_radians())];
        a.text_notes[0].position = [5_000_000.0 / 304.8, -5_000_000.0 / 304.8, 0.0];
        a.text_notes[0].leaders.clear();
        let r = import(&mut s, &ExecContext::user(), &snap);
        assert!(r.warnings.is_empty(), "{i}: {:?}", r.warnings);
        let t = text_note(by_revit(&s, &r, "n1").unwrap());
        assert!(same_angle(angle(&t.facing), deg.to_radians()), "{deg}°");
        assert!((t.origin.x - 5_000_000.0).abs() < 1e-6);
        assert!((t.origin.y + 5_000_000.0).abs() < 1e-6);
        // Re-import is a no-op at 5 km too.
        tag_back(&mut snap, &r);
        let again = import(&mut s, &ExecContext::user(), &snap);
        assert_eq!(again.updated, 0, "{deg}°: {again:?}");
    }
}

/// A note Ferro refuses (empty text) is reported and leaves nothing; the
/// rest of the import goes on.
#[test]
fn a_refused_note_is_reported_and_rolled_back() {
    let mut s = empty();
    let mut snap = annotated();
    snap.annotation.as_mut().unwrap().text_notes[0].text = String::new();
    let r = import(&mut s, &ExecContext::user(), &snap);
    assert!(by_revit(&s, &r, "n1").is_none());
    assert!(
        r.warnings
            .iter()
            .any(|w| w.starts_with("create_text_note:")),
        "{:?}",
        r.warnings
    );
    assert!(!s
        .doc()
        .elements()
        .any(|e| matches!(e.body, ElementBody::TextNote(_))));
    assert!(by_revit(&s, &r, "dm1").is_some(), "the rest still imported");
}

/// A height variant `revit_plan` made (`<type uid>:<paper mm>`) maps back
/// to its base type with a height override.
#[test]
fn a_height_variant_type_maps_to_its_base_type_and_a_height() {
    let mut s = empty();
    let mut snap = annotated();
    let r = import(&mut s, &ExecContext::user(), &snap);
    tag_back(&mut snap, &r);
    let base = by_revit(&s, &r, "tt").unwrap();
    let base_id = base.id;
    let base_uid = base.uid.to_string();
    let a = snap.annotation.as_mut().unwrap();
    a.text_note_types.push(RevitTextNoteType {
        unique_id: "tt5".into(),
        ferro_uid: Some(format!("{base_uid}:5")),
        name: "2.5mm Arial 5 mm".into(),
        size: 5.0 / 304.8,
        ..a.text_note_types[0].clone()
    });
    a.text_notes[0].type_unique_id = "tt5".into();
    let r = import(&mut s, &ExecContext::user(), &snap);
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    assert!(r.created.is_empty(), "no new type: {:?}", r.created);
    let n = s
        .doc()
        .elements()
        .find(|e| matches!(e.body, ElementBody::TextNote(_)))
        .unwrap();
    assert_eq!(n.type_id, Some(base_id));
    assert!((text_note(n).height.unwrap().mm() - 5.0).abs() < 1e-9);
}

const CLI_SCRIPT: &str = "tests/scripts/import_annotation.json";

fn cli_script() -> Value {
    json!([{"id": "import", "tool": "revit_import", "args": {"snapshot": annotated()}}])
}

/// The `ferro-cli run` script (then `ferro-cli check` on its output) holds
/// this file's snapshot.
#[test]
fn the_cli_script_holds_the_test_snapshot() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(CLI_SCRIPT);
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let on_disk: Value = serde_json::from_str(&text).unwrap_or_default();
    assert_eq!(
        on_disk,
        cli_script(),
        "regenerate: cargo test -p ferro-revit write_cli_script -- --ignored"
    );
}

#[test]
#[ignore = "writes the ferro-cli script"]
fn write_cli_script() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(CLI_SCRIPT);
    let text = serde_json::to_string_pretty(&cli_script()).unwrap_or_default() + "\n";
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}
