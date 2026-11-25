//! Enforcement tests of the command registry (ADR 0022 §4): function and UI
//! never separate.

use super::*;
use crate::tools::ToolKind;
use std::collections::{BTreeMap, BTreeSet};

/// Most `Elsewhere::Gap` rows allowed: the gap list may only shrink.
const MAX_GAPS: usize = 68;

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
    let strip = TOOL_STRIP.iter().flatten().copied();
    for id in placed.keys().copied().chain(strip) {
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
    for t in RIBBON {
        for g in t.groups {
            assert!(!g.caption.is_empty());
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
                    Slot::Menu(head, ids) => {
                        assert!(is_menu(head), "{head}: menu head must be Run::Menu");
                        assert!(!ids.is_empty() && ids.iter().all(|id| !is_menu(id)));
                    }
                }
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
