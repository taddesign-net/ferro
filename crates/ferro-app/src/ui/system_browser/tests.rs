//! System Browser rows, Create System from fixtures, and routing rule
//! edits as one `set_pipe_type` (M7-14.16).

use super::*;
use crate::ui::routing_editor;
use ferro_core::math::tol;
use ferro_core::model::mep::curve::JunctionKind;
use ferro_core::model::mep::fitting::FittingPartType;
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::Session;
use serde_json::{json, Value};

fn exec(s: &mut Session, tool: &str, args: Value) -> Value {
    s.execute(
        AnyCommand::from_tool(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}")),
        &ExecContext::user(),
    )
    .unwrap_or_else(|e| panic!("{tool} {args}: {e:?}"))
    .output
}

fn id(v: &Value) -> ElementId {
    serde_json::from_value(v["element"].clone()).expect("element id")
}

fn ids(v: &Value) -> Vec<ElementId> {
    serde_json::from_value(v.clone()).expect("ids")
}

fn fixture_family() -> Value {
    json!({
        "family": {
            "uid": "01934d2c-0000-7000-8000-00000000f1a0",
            "name": "Basin", "category": "generic_models", "host": "level", "version": 1,
            "parameters": [{"name": "Outlet", "key": "ferro.mep.diameter", "scope": "type",
                            "data_type": {"quantity": "length"}, "default": 50}],
            "forms": [{"name": "bowl", "kind": "extrusion", "normal": "z",
                       "profile": [[-200, -200], [200, -200], [200, 200], [-200, 200]],
                       "start": 100, "end": 500}],
            "mep": {"connectors": [{"name": "outlet", "domain": "piping", "shape": "round",
                "origin": [0, 0, 0], "direction": "-z", "size": {"diameter": "Outlet"},
                "flow": "out", "classification": "sanitary"}]}
        },
        "types": [{"name": "Standard"}]
    })
}

struct Plumbing {
    s: Session,
    sink: ElementId,
    wc: ElementId,
    pipes: Vec<ElementId>,
    fittings: Vec<ElementId>,
    sanitary: ElementId,
}

/// Two fixtures joined by a U of pipe, with a Sanitary and a Domestic
/// Cold Water system type.
fn plumbing() -> Plumbing {
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)))
        .with_kernel(std::sync::Arc::new(ferro_kernel::SolidcoreKernel::new()));
    let l = id(&exec(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let fam = exec(&mut s, "load_family", json!({"family": fixture_family()}));
    let t = ids(&fam["types"])[0];
    let place = |s: &mut Session, x: f64| {
        id(&exec(
            s,
            "place_family_instance",
            json!({"type": t, "point": [x, 0.0, 0.0], "level": l}),
        ))
    };
    let sink = place(&mut s, 0.0);
    let wc = place(&mut s, 3000.0);
    let o = exec(
        &mut s,
        "create_pipe",
        json!({"level": l, "points": [[0, 0, 0], [0, 0, -1000], [3000, 0, -1000], [3000, 0, 0]],
               "start": {"element": sink}, "end": {"element": wc}}),
    );
    let pipes = ids(&o["curves"]);
    let fittings = ids(&o["fittings"]);
    exec(
        &mut s,
        "create_mep_system_type",
        json!({"name": "Domestic Cold Water", "classification": "domestic_cold_water"}),
    );
    let sanitary = id(&exec(
        &mut s,
        "create_mep_system_type",
        json!({"name": "Sanitary", "classification": "sanitary"}),
    ));
    Plumbing {
        s,
        sink,
        wc,
        pipes,
        fittings,
        sanitary,
    }
}

#[test]
fn create_system_from_two_fixtures_is_one_step_and_the_browser_lists_its_members() {
    let mut p = plumbing();
    assert!(rows(p.s.doc()).domains.is_empty());
    let unassigned = rows(p.s.doc()).unassigned.len();
    assert_eq!(unassigned, 2 + p.pipes.len() + p.fittings.len());
    // The fixtures' sanitary connector picks Sanitary over the first by name.
    assert_eq!(system_types_for(p.s.doc(), &[p.sink, p.wc])[0], p.sanitary);
    let cmd = create_system_command(p.s.doc(), &[p.sink, p.wc], None).expect("command");
    let out =
        p.s.execute(cmd, &ExecContext::user())
            .expect("create_mep_system");
    assert_eq!(out.output["name"], "SAN 1");
    let r = rows(p.s.doc());
    assert_eq!(r.domains.len(), 1);
    assert_eq!(r.domains[0].category, Category::PipingSystems);
    let sys = &r.domains[0].systems[0];
    assert_eq!(
        (sys.name.as_str(), sys.type_name.as_str()),
        ("SAN 1", "Sanitary")
    );
    let members: Vec<ElementId> = sys.members.iter().map(|m| m.0).collect();
    for e in [p.sink, p.wc].iter().chain(&p.pipes).chain(&p.fittings) {
        assert!(members.contains(e), "{e} missing from {members:?}");
    }
    assert!(r.unassigned.is_empty(), "{:?}", r.unassigned);
    p.s.undo();
    assert!(
        rows(p.s.doc()).domains.is_empty(),
        "one undo removes the system"
    );
}

#[test]
fn create_system_takes_only_connector_instances_and_honours_the_chosen_type() {
    let p = plumbing();
    let doc = p.s.doc();
    let mut sel = vec![p.sink, p.wc];
    sel.extend(&p.pipes);
    sel.extend(&p.fittings);
    assert_eq!(seeds_of(doc, &sel), vec![p.sink, p.wc]);
    assert!(create_system_command(doc, &p.pipes, None).is_err());
    assert!(create_system_command(doc, &[], None).is_err());
    let dcw = system_types_for(doc, &[p.sink])[1];
    let cmd = create_system_command(doc, &[p.sink], Some(dcw)).expect("command");
    let v = serde_json::to_value(&cmd).expect("json");
    assert!(v
        .to_string()
        .contains(&format!("{}", serde_json::to_value(dcw).expect("id"))));
}

#[test]
fn create_system_without_a_fitting_system_type_says_why() {
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
    let l = id(&exec(
        &mut s,
        "create_level",
        json!({"name": "L1", "elevation": 0}),
    ));
    let fam = exec(&mut s, "load_family", json!({"family": fixture_family()}));
    let t = ids(&fam["types"])[0];
    let sink = id(&exec(
        &mut s,
        "place_family_instance",
        json!({"type": t, "point": [0.0, 0.0, 0.0], "level": l}),
    ));
    exec(
        &mut s,
        "create_mep_system_type",
        json!({"name": "Supply Air", "classification": "supply_air"}),
    );
    let e = create_system_command(s.doc(), &[sink], None).err();
    assert_eq!(
        e,
        Some("No system type fits these connectors: add one in the Type panel")
    );
}

#[test]
fn an_elbow_rule_edit_is_one_set_pipe_type() {
    let mut p = plumbing();
    let t = routing_editor::target(p.s.doc(), &[p.pipes[0]]).expect("pipe type");
    let ElementBody::MepCurveType(ct) = &p.s.doc().get(t).expect("type").body else {
        panic!("not a curve type");
    };
    let mut routing = ct.routing.clone();
    assert_eq!(
        routing.elbow.len(),
        1,
        "the first run filled the built-in rules"
    );
    let elbows =
        routing_editor::candidates(p.s.doc(), Category::PipeCurves, FittingPartType::Elbow);
    assert_eq!(elbows, vec![routing.elbow[0].family_type]);
    assert!(
        routing_editor::candidates(p.s.doc(), Category::DuctCurves, FittingPartType::Elbow)
            .is_empty()
    );
    assert_eq!(
        routing_editor::group_part("junction", JunctionKind::Tap),
        Some(FittingPartType::Tap)
    );
    routing.elbow[0].min = Some(15.0);
    routing.elbow[0].max = Some(150.0);
    let cmd = routing_editor::set_routing_command(p.s.doc(), t, &routing).expect("command");
    let out =
        p.s.execute(cmd, &ExecContext::user())
            .expect("set_pipe_type");
    assert_eq!(out.changed.transaction_name, "set_pipe_type");
    let ElementBody::MepCurveType(ct) = &p.s.doc().get(t).expect("type").body else {
        panic!("not a curve type");
    };
    let rule = &ct.routing.elbow[0];
    assert!(rule.min.is_some_and(|v| tol::eq_len(v, 15.0)), "{rule:?}");
    assert!(rule.max.is_some_and(|v| tol::eq_len(v, 150.0)), "{rule:?}");
    let fittings = |r: &[ferro_core::model::mep::curve::RoutingRule]| -> Vec<ElementId> {
        r.iter().map(|x| x.family_type).collect()
    };
    assert_eq!(
        fittings(&ct.routing.junction),
        fittings(&routing.junction),
        "other groups kept"
    );
    assert!(ct
        .routing
        .junction
        .iter()
        .all(|r| r.min.is_none() && r.max.is_none()));
    p.s.undo();
    let ElementBody::MepCurveType(ct) = &p.s.doc().get(t).expect("type").body else {
        panic!("not a curve type");
    };
    assert!(
        ct.routing.elbow[0].min.is_none(),
        "one undo restores the rule"
    );
    assert_eq!(routing_editor::target(p.s.doc(), &[p.sink]), None);
    assert_eq!(
        routing_editor::target(p.s.doc(), &p.pipes),
        Some(t),
        "one shared type"
    );
    assert_eq!(
        routing_editor::target(p.s.doc(), &[p.pipes[0], p.sink]),
        None
    );
    assert_eq!(routing_editor::target(p.s.doc(), &[]), None);
}
