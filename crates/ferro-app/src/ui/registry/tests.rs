//! Enforcement tests of the command registry (ADR 0022 §4): function and UI
//! never separate.

use super::*;
use crate::tools::ToolKind;
use std::collections::{BTreeMap, BTreeSet};

/// Most `Elsewhere::Gap` rows allowed: the gap list may only shrink.
// 2 + the 8 worksharing user verbs until M7-15.2.8 gives them their UI.
const MAX_GAPS: usize = 10;

/// Every entry id placed on the Ribbon (tabs, Select group, tab row, Quick
/// Access, File menu) or the View Control Bar, with how many times.
fn placed() -> BTreeMap<&'static str, usize> {
    let mut n = BTreeMap::new();
    let mut add = |id: &'static str| *n.entry(id).or_insert(0) += 1;
    for t in RIBBON {
        for g in t.groups {
            for s in g.slots {
                s.ids().into_iter().for_each(&mut add);
            }
        }
    }
    for s in SELECT_GROUP.slots.iter().chain(MODE_GROUP.slots) {
        s.ids().into_iter().for_each(&mut add);
    }
    QUICK_ACCESS.iter().flatten().copied().for_each(&mut add);
    TOOL_STRIP.iter().flat_map(|i| i.ids()).for_each(&mut add);
    TAB_ROW.iter().copied().for_each(&mut add);
    VIEW_CONTROL_BAR.iter().copied().for_each(&mut add);
    for m in FILE_MENU {
        match *m {
            MenuItem::Entry(id) => add(id),
            MenuItem::Sub(head, ids) => {
                add(head);
                ids.iter().copied().for_each(&mut add);
            }
            MenuItem::Separator => {}
        }
    }
    n
}

fn count(f: impl Fn(&RegistryEntry) -> bool) -> usize {
    ENTRIES.iter().filter(|e| f(e)).count()
}

#[test]
fn ids_are_unique_snake_case_and_labelled() {
    let mut seen = BTreeSet::new();
    for e in ENTRIES {
        assert!(seen.insert(e.id), "{} listed twice", e.id);
        assert!(
            !e.id.is_empty()
                && e.id
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_'),
            "{:?} is not snake_case",
            e.id
        );
        assert!(!e.label.is_empty(), "{} has no label", e.id);
        if let Run::Pending(why) = e.run {
            assert!(why.len() > 10, "{}: a pending entry says why", e.id);
        }
    }
}

#[test]
fn every_tool_has_exactly_one_entry_with_its_label() {
    for k in ToolKind::ALL {
        let t = Target::from_tool(k);
        assert_eq!(
            count(|e| matches!(e.run, Run::Target(x) if x == t)),
            1,
            "{k:?}"
        );
        let e = of_target(t).map(|e| e.label);
        assert_eq!(e, Some(k.label()), "{k:?}: label differs from ToolKind");
    }
}

#[test]
fn every_keymap_target_has_exactly_one_entry() {
    for t in Target::ALL {
        assert_eq!(
            count(|e| matches!(e.run, Run::Target(x) if x == t)),
            1,
            "{t:?}"
        );
    }
}

#[test]
fn every_palette_create_entry_has_exactly_one_entry() {
    for c in super::super::palette_create::ENTRIES {
        assert_eq!(
            count(|e| matches!(e.run, Run::Create(id) if id == c.id)),
            1,
            "{}",
            c.id
        );
    }
    for e in ENTRIES {
        if let Run::Create(id) = e.run {
            assert!(
                super::super::palette_create::index_of(id).is_some(),
                "{}: no palette create entry {id}",
                e.id
            );
        }
    }
}

/// Every `ToolMethod` key is a drawing method of its tool (ADR 0038 §6),
/// and the functions that start a tool on a method keep their method.
#[test]
fn every_tool_method_key_is_a_drawing_method_of_its_tool() {
    let mut n = 0;
    for e in ENTRIES {
        if let Run::ToolMethod(tool, key) = e.run {
            n += 1;
            assert!(
                tool.methods().iter().any(|m| m.key == key),
                "{}: {tool:?} has no drawing method {key}",
                e.id
            );
            assert!(
                crate::tools::ToolState::new(tool).set_method_key(key),
                "{}: {key}",
                e.id
            );
        }
    }
    for (id, tool, key) in [
        ("structural_column", ToolKind::Column, "column.structural"),
        ("roof_extrusion", ToolKind::Roof, "roof.extrusion"),
        ("room_separation", ToolKind::Room, "room.separator"),
        (
            "foundation_isolated",
            ToolKind::Foundation,
            "foundation.isolated",
        ),
        ("foundation_wall", ToolKind::Foundation, "foundation.wall"),
        (
            "foundation_slab",
            ToolKind::Foundation,
            "foundation.slab_sketch",
        ),
    ] {
        let e = get(id).unwrap_or_else(|| panic!("{id}"));
        assert!(
            matches!(e.run, Run::ToolMethod(t, k) if t == tool && k == key),
            "{id}"
        );
        assert_eq!(
            e.action(),
            Some(SearchAction::ToolMethod(tool, key)),
            "{id}"
        );
    }
    assert_eq!(n, 6);
    // The check itself refuses a key the tool does not have.
    assert!(!crate::tools::ToolState::new(ToolKind::Wall).set_method_key("wall.no_such_method"));
}

#[test]
fn every_app_command_has_exactly_one_entry() {
    let all = AppCommand::all();
    let max = all.iter().map(|c| c.ordinal()).max().unwrap_or(0);
    let ords: BTreeSet<u8> = all.iter().map(|c| c.ordinal()).collect();
    assert_eq!(
        ords,
        (0..=max).collect(),
        "AppCommand::all misses a variant"
    );
    for c in all {
        assert_eq!(
            count(|e| matches!(e.run, Run::App(x) if x == c)),
            1,
            "{c:?}"
        );
    }
}

#[test]
fn every_entry_has_a_ribbon_placement_and_every_placement_an_entry() {
    let placed = placed();
    for e in ENTRIES {
        assert!(
            placed.contains_key(e.id),
            "{} has no Ribbon, Quick Access or File menu placement",
            e.id
        );
    }
    for id in placed.keys().copied() {
        assert!(get(id).is_some(), "placement {id} names no entry");
    }
}

#[test]
fn every_tool_is_on_a_ribbon_tab() {
    let mut on_tabs = BTreeSet::new();
    for t in RIBBON.iter().filter(|t| t.tab != RibbonTab::Contextual) {
        for g in t.groups {
            for s in g.slots {
                on_tabs.extend(s.ids());
            }
        }
    }
    on_tabs.extend(SELECT_GROUP.slots.iter().flat_map(|s| s.ids()));
    on_tabs.extend(TOOL_STRIP.iter().flat_map(|i| i.ids()));
    for k in ToolKind::ALL {
        let Some(e) = of_target(Target::from_tool(k)) else {
            panic!("{k:?} has no entry");
        };
        assert!(on_tabs.contains(e.id), "{k:?} is on no fixed tab");
    }
}

#[test]
fn menus_and_slots_are_well_formed() {
    let is_menu = |id: &str| get(id).is_some_and(|e| matches!(e.run, Run::Menu));
    let is_toggle = |id: &str| get(id).is_some_and(|e| matches!(e.run, Run::App(_)));
    let list = |what: &str, head: &str, ids: &[&str]| {
        assert!(is_menu(head), "{what} {head}: its head must be Run::Menu");
        assert!(!ids.is_empty(), "{what} {head}: lists nothing");
        assert!(
            ids.iter().all(|id| !is_menu(id)),
            "{what} {head}: lists a menu head"
        );
    };
    let groups = RIBBON.iter().flat_map(|t| t.groups.iter());
    for g in groups.chain([&SELECT_GROUP]) {
        assert!(!g.caption.is_empty());
        assert!(
            g.launcher
                .is_none_or(|id| get(id).is_some() && !is_menu(id)),
            "{}: launcher names no runnable entry",
            g.caption
        );
        for s in g.slots {
            match *s {
                Slot::Large(id) => assert!(!is_menu(id), "{id}: a menu head as a button"),
                Slot::Stack(ids) => {
                    assert!(
                        (1..=3).contains(&ids.len()),
                        "{}: stacks hold 1–3",
                        g.caption
                    );
                    assert!(ids.iter().all(|id| !is_menu(id)));
                }
                Slot::Menu(head, ids) => list("menu", head, ids),
                Slot::Split(head, ids) => {
                    list("split", head, ids);
                    assert!(ids.len() >= 2, "split {head}: needs a choice");
                }
                Slot::Rows(rows) => {
                    assert!((1..=3).contains(&rows.len()), "{}: rows 1–3", g.caption);
                    for r in rows {
                        match *r {
                            Small::Button(id) => assert!(!is_menu(id), "{id}"),
                            Small::Menu(head, ids) => list("menu", head, ids),
                            Small::Split(head, ids) => {
                                list("split", head, ids);
                                assert!(ids.len() >= 2, "split {head}: needs a choice");
                            }
                            Small::Combo(head, ids) => {
                                list("combo", head, ids);
                                assert!(
                                    ids.iter().all(|id| is_toggle(id)),
                                    "combo {head}: items show which is on"
                                );
                            }
                            Small::Check(id) => {
                                assert!(is_toggle(id), "{id}: a check box needs an on state")
                            }
                        }
                    }
                }
                Slot::Icons(rows) => {
                    assert!((1..=3).contains(&rows.len()), "{}: rows 1–3", g.caption);
                    for r in rows {
                        assert!((1..=6).contains(&r.len()), "{}: 1–6 icons", g.caption);
                        assert!(r.iter().all(|id| !is_menu(id)));
                    }
                }
                Slot::Separator => {}
            }
        }
    }
    for m in FILE_MENU {
        if let MenuItem::Sub(head, _) = m {
            assert!(is_menu(head), "{head}");
        }
    }
    for e in ENTRIES {
        if matches!(e.run, Run::Menu) {
            let used = placed().get(e.id).copied().unwrap_or(0);
            assert!(used > 0, "{}: unused menu head", e.id);
        }
    }
}

/// Every pending entry says why (team rule) and is placed on a tab, the
/// Tool Strip or the View Control Bar, never hidden away (ADR 0022 amendment 2). The live disabled reasons are
/// checked on screen by `ui::tests::viewport_does_not_move_with_the_ribbon`.
#[test]
fn disabled_items_carry_a_reason_and_are_on_a_tab() {
    let mut on_tabs = BTreeSet::new();
    for t in RIBBON {
        for g in t.groups {
            for s in g.slots {
                on_tabs.extend(s.ids());
            }
        }
    }
    on_tabs.extend(VIEW_CONTROL_BAR.iter().copied());
    on_tabs.extend(TOOL_STRIP.iter().flat_map(|i| i.ids()));
    for e in ENTRIES {
        if let Run::Pending(why) = e.run {
            assert!(why.len() > 10, "{}: a pending entry says why", e.id);
            assert!(on_tabs.contains(e.id), "{}: pending but on no tab", e.id);
        }
    }
}

/// The fixed tabs follow Revit's order, the Plugins tab is called
/// Add-ins and Modify comes last (owner, wave 4).
#[test]
fn tabs_follow_revit_order() {
    let labels: Vec<&str> = RibbonTab::FIXED.iter().map(|t| t.label()).collect();
    assert_eq!(
        labels,
        [
            "Architecture",
            "Structure",
            "Systems",
            "Insert",
            "Annotate",
            "Massing & Site",
            "Collaborate",
            "View",
            "Manage",
            "Add-ins",
            "Modify",
        ]
    );
    let captions = |t: RibbonTab| -> Vec<&str> { groups_of(t).iter().map(|g| g.caption).collect() };
    assert_eq!(
        captions(RibbonTab::Architecture),
        [
            "Build",
            "Circulation",
            "Model",
            "Room & Area",
            "Opening",
            "Datum",
            "Work Plane"
        ]
    );
    assert_eq!(
        &captions(RibbonTab::Modify)[..7],
        [
            "Properties",
            "Clipboard",
            "Geometry",
            "Modify",
            "View",
            "Measure",
            "Create"
        ]
    );
    // Wall, Roof and Column are split buttons whose top runs the default.
    let build = groups_of(RibbonTab::Architecture)[0].slots;
    for (head, first) in [
        ("walls", "wall"),
        ("roof", "roof_by_footprint"),
        ("columns", "column"),
    ] {
        assert!(
            build
                .iter()
                .any(|s| matches!(*s, Slot::Split(h, ids) if h == head && ids[0] == first)),
            "{head}"
        );
    }
}

#[test]
fn collapse_plan_folds_the_last_groups_first() {
    use crate::ui::ribbon::collapse_plan;
    let full = [100.0, 200.0, 150.0];
    let folded = [50.0, 60.0, 50.0];
    // Basic: fits, nothing folds; a little short folds only the last.
    assert_eq!(collapse_plan(&full, &folded, 1000.0), [false; 3]);
    assert_eq!(collapse_plan(&full, &folded, 400.0), [false, false, true]);
    assert_eq!(collapse_plan(&full, &folded, 250.0), [false, true, true]);
    // Tolerance edge: an exact fit does not fold.
    assert_eq!(collapse_plan(&full, &folded, 450.0), [false; 3]);
    assert_eq!(collapse_plan(&full, &folded, 449.9), [false, false, true]);
    // Degenerate: no groups; no room folds everything; a "collapsed"
    // width wider than the group never makes it grow.
    assert!(collapse_plan(&[], &[], 0.0).is_empty());
    assert_eq!(collapse_plan(&full, &folded, 0.0), [true; 3]);
    assert_eq!(collapse_plan(&[40.0], &[80.0], 10.0), [true]);
}

#[test]
fn every_ribbon_tab_has_one_layout() {
    for t in RibbonTab::FIXED.into_iter().chain([RibbonTab::Contextual]) {
        assert_eq!(RIBBON.iter().filter(|l| l.tab == t).count(), 1, "{t:?}");
        assert!(!groups_of(t).is_empty(), "{t:?} is empty");
    }
}

#[test]
fn every_user_verb_mcp_tool_has_an_entry_or_a_documented_place() {
    let tools: BTreeSet<String> = ferro_tools::list()
        .iter()
        .chain(ferro_tools::worksharing::tools().iter())
        .filter_map(|t| t.get("name").and_then(|n| n.as_str()).map(str::to_string))
        .collect();
    let on_ribbon: BTreeSet<&str> = ENTRIES.iter().flat_map(|e| e.mcp.iter().copied()).collect();
    let mut elsewhere = BTreeSet::new();
    for (name, _) in ELSEWHERE {
        assert!(elsewhere.insert(*name), "{name} listed twice in ELSEWHERE");
    }
    for t in &tools {
        let (r, s) = (
            on_ribbon.contains(t.as_str()),
            elsewhere.contains(t.as_str()),
        );
        assert!(
            r || s,
            "MCP tool {t} has no registry entry: add one (with a Ribbon placement) \
             or list it in registry::ELSEWHERE with where it lives"
        );
        assert!(!(r && s), "{t} is both on the Ribbon and in ELSEWHERE");
    }
    for name in on_ribbon.iter().chain(elsewhere.iter()) {
        assert!(tools.contains(*name), "{name} is not an MCP tool");
    }
    let gaps = ELSEWHERE
        .iter()
        .filter(|(_, w)| matches!(w, Elsewhere::Gap(_)))
        .count();
    assert!(
        gaps <= MAX_GAPS,
        "{gaps} gaps: give a user verb its UI instead of a new Gap row"
    );
}

#[test]
fn aliases_are_unique_and_upper_case() {
    let mut seen = BTreeSet::new();
    for e in ENTRIES {
        for a in e.aliases {
            assert!(seen.insert(*a), "alias {a} twice");
            assert!(a.chars().all(|c| c.is_ascii_uppercase()), "{a}");
            assert!(
                e.action().is_some(),
                "{}: alias on an entry that never runs",
                e.id
            );
        }
    }
}

/// Number of shapes `icon` paints into a 24 pt square.
fn shapes_of(icon: Icon) -> usize {
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(Default::default(), |ui| {
        let r = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::Vec2::splat(24.0));
        super::super::icons::paint(ui.painter(), r, icon, egui::Color32::BLACK);
    });
    out.textures_delta.clear();
    out.shapes.len()
}

#[test]
fn every_entry_icon_paints() {
    let blank = {
        let ctx = egui::Context::default();
        let mut out = ctx.run_ui(Default::default(), |_| {});
        out.textures_delta.clear();
        out.shapes.len()
    };
    for icon in super::super::icons::ALL {
        assert!(shapes_of(icon) > blank, "{icon:?} paints nothing");
    }
    for e in ENTRIES {
        assert!(super::super::icons::ALL.contains(&e.icon), "{}", e.id);
    }
}

#[test]
fn ribbon_and_tool_strip_have_no_hand_written_buttons() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    for f in ["ui/ribbon.rs", "ui/tool_strip.rs"] {
        let Ok(src) = std::fs::read_to_string(dir.join(f)) else {
            panic!("cannot read {f}");
        };
        assert!(
            !src.contains("Icon::"),
            "{f} names an icon: buttons come from the registry"
        );
    }
    let mut stack = vec![dir];
    while let Some(d) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else {
            continue;
        };
        for p in rd.flatten().map(|e| e.path()) {
            if p.is_dir() {
                stack.push(p);
            } else if p.extension().is_some_and(|x| x == "rs")
                && !p.ends_with("ui/ribbon.rs")
                && !p.ends_with("registry/tests.rs")
            {
                let src = std::fs::read_to_string(&p).unwrap_or_default();
                for call in ["ribbon::small_button(", "ribbon::large_button("] {
                    assert!(
                        !src.contains(call),
                        "{}: a Ribbon button outside the registry",
                        p.display()
                    );
                }
            }
        }
    }
}

#[test]
fn search_labels_keep_revit_codes_fast() {
    for code in ["wa", "dr", "wn", "mm", "al"] {
        let km = crate::keymap::Keymap::scheme(KeyScheme::Ferro);
        let Some(t) = km.get(&code.to_ascii_uppercase()) else {
            panic!("{code} unbound");
        };
        let clash: Vec<&str> = ENTRIES
            .iter()
            .filter(|e| e.action().is_some() && e.target() != Some(t))
            .map(|e| e.search_label())
            .filter(|l| l.to_lowercase().starts_with(code))
            .collect();
        assert!(clash.is_empty(), "{code}: {clash:?} start with it");
    }
}

#[test]
fn the_view_control_bar_draws_every_bar_entry_and_only_those() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let Ok(src) = std::fs::read_to_string(dir.join("ui/view_control_bar.rs")) else {
        panic!("cannot read the bar");
    };
    for id in VIEW_CONTROL_BAR {
        assert!(get(id).is_some(), "bar slot {id} names no entry");
        assert!(
            src.contains(&format!("\"{id}\"")),
            "the View Control Bar does not draw entry {id}"
        );
    }
    for e in ENTRIES.iter().filter(|e| matches!(e.run, Run::Bar)) {
        assert!(
            VIEW_CONTROL_BAR.contains(&e.id),
            "{} runs on the bar but is not in VIEW_CONTROL_BAR",
            e.id
        );
    }
    assert!(
        !src.contains("Icon::"),
        "the bar names an icon: its icons come from the registry"
    );
}

#[test]
fn the_tab_row_has_only_the_ai_button() {
    assert_eq!(TAB_ROW, ["ai_console"]);
    assert!(!RibbonTab::FIXED.iter().any(|t| t.label() == "AI"));
}

#[test]
fn edit_free_is_enabled_on_a_column_and_disabled_with_a_reason_on_a_pipe() {
    use crate::ui::type_edit::edit_free_state;
    use ferro_core::model::Document;
    use ferro_core::ops::{ExecContext, SequentialIds};
    use ferro_core::{AnyCommand, ElementId, Session};
    use serde_json::{json, Value};
    let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
    let mut run = |tool: &str, args: Value| -> Value {
        let c = AnyCommand::from_tool(tool, &args).expect(tool);
        s.execute(c, &ExecContext::user()).expect(tool).output
    };
    let id = |v: &Value| -> ElementId { serde_json::from_value(v.clone()).expect("id") };
    let l1 = id(&run("create_level", json!({"name": "L1", "elevation": 0}))["element"]);
    let l2 = id(&run("create_level", json!({"name": "L2", "elevation": 3000}))["element"]);
    let column = id(&run(
        "create_column",
        json!({"location": {"x": 0, "y": 0, "z": 0}, "level": l1, "top_level": l2}),
    )["element"]);
    let pipe = id(&run(
        "create_pipe",
        json!({"level": l1, "points": [{"x": 0, "y": 0, "z": 2500}, {"x": 4000, "y": 0, "z": 2500}]}),
    )["curves"][0]);
    assert_eq!(edit_free_state(s.doc(), column), Ok(()));
    let reason = edit_free_state(s.doc(), pipe).expect_err("a pipe cannot convert");
    assert_eq!(reason, "Pipes can't be edited freely");
    let entry = ENTRIES
        .iter()
        .find(|e| e.mcp.contains(&"set_geometry_source"));
    let place = ELSEWHERE.iter().find(|(t, _)| *t == "set_geometry_source");
    assert!(
        entry.is_some() || place.is_some(),
        "Edit free has its registry place"
    );
}

#[test]
fn each_flip_axis_keeps_its_own_searchable_entry_under_the_split() {
    for id in ["flip_red", "flip_green", "flip_blue"] {
        let e = get(id);
        assert!(e.is_some_and(|e| e.action().is_some()), "{id} searchable");
    }
    assert!(
        get("flip_along").is_some_and(|e| e.action().is_none()),
        "the split head runs nothing"
    );
}

#[test]
fn no_shape_tool_sits_in_a_ribbon_create_panel() {
    let mut create = BTreeSet::new();
    for t in RIBBON.iter().filter(|t| CREATE_TABS.contains(&t.tab)) {
        for g in t.groups {
            for s in g.slots {
                create.extend(s.ids());
            }
        }
    }
    let strip: Vec<&str> = TOOL_STRIP.iter().flat_map(|i| i.ids()).collect();
    assert!(strip.len() > 20, "the strip carries the shape tools");
    for id in strip {
        if STRIP_ANNOTATION.contains(&id) {
            assert!(create.contains(id), "{id} is created from the Annotate tab");
            continue;
        }
        assert!(
            !create.contains(id),
            "shape tool {id} sits in a Ribbon create panel (ADR 0030 §7)"
        );
    }
}

#[test]
fn every_strip_flyout_is_headed_by_a_menu_entry() {
    for item in TOOL_STRIP {
        if let StripItem::Flyout(head, ids) = *item {
            assert!(
                get(head).is_some_and(|e| e.action().is_none()),
                "{head} runs nothing"
            );
            assert!(ids.len() > 1, "{head} folds several tools");
        }
    }
}

#[test]
fn every_view_cube_command_is_in_the_view_cube_menu_and_searchable() {
    let cube = [
        Target::GoHome,
        Target::SaveView,
        Target::LockToSelection,
        Target::Perspective,
        Target::Orthographic,
        Target::SetHomeView,
        Target::SetFrontView,
        Target::ResetFront,
        Target::ShowCompass,
        Target::OrientToPlane,
        Target::RollClockwise,
        Target::RollCounterclockwise,
        Target::ViewCubeOptions,
    ];
    let menu: Vec<&str> = RIBBON
        .iter()
        .flat_map(|t| t.groups.iter())
        .flat_map(|g| g.slots.iter())
        .filter(|s| matches!(s, Slot::Menu("view_cube", _)))
        .flat_map(|s| s.ids())
        .collect();
    for t in cube {
        let e = ENTRIES
            .iter()
            .find(|e| matches!(e.run, Run::Target(x) if x == t));
        let Some(e) = e else {
            panic!("{t:?} has no entry");
        };
        assert!(
            menu.contains(&e.id),
            "{} is not in the View Cube menu",
            e.id
        );
    }
    let ortho = get("projection_orthographic").map(|e| e.search_label());
    assert!(
        ortho.is_some_and(|l| l.contains("Parallel Projection")),
        "Type to Search finds Orthographic as Parallel Projection"
    );
}
