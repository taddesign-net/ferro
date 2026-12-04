//! The `exercise` step of a UI script (ADR 0023): click every registry entry
//! of one place (a Ribbon tab, the Tool Strip, the Quick Access Toolbar) in
//! turn. An enabled entry must run when clicked (the `invoked` check, and
//! the tool for a tool); a disabled one is hovered for its reason tooltip
//! and must not run. Esc ends whatever an entry started before the next.

use super::step::{Checks, Step};
use crate::app::FerroApp;
use crate::ui::drawn;
use crate::ui::registry::{self, Run, Slot, Small};
use crate::ui::ribbon::RibbonTab;
use eframe::egui;

/// Frames for a tooltip to lay out once `hover` has waited its delay.
const TOOLTIP_FRAMES: u32 = 5;

/// One entry to click, and how to reach it.
#[derive(Debug, Clone, PartialEq)]
pub struct Leaf {
    /// Registry id of the entry that must run.
    pub id: &'static str,
    /// Drawn key to click first: a split arrow, a dropdown or combo head.
    pub open: Option<String>,
    /// Drawn key to click (`ribbon:wall`, or a split head for its main part).
    pub click: String,
    /// Caption of the Ribbon group it is in: opened first when the window
    /// is too narrow and the group is collapsed into one dropdown.
    pub group: Option<&'static str>,
    /// The Ribbon tab key to show first (`tab:view`).
    pub tab: Option<String>,
    /// Category to select first (the contextual tab needs a selection).
    pub select: Option<String>,
    /// Screenshot the tooltip of a disabled entry under this name prefix.
    pub shots: Option<String>,
}

/// The Ribbon tab whose drawn key is `key` (`tab:contextual` included).
fn tab_of(key: &str) -> Option<RibbonTab> {
    if key == drawn::tab_key("contextual") {
        return Some(RibbonTab::Contextual);
    }
    RibbonTab::FIXED
        .into_iter()
        .find(|t| drawn::tab_key(t.label()) == key)
}

/// The leaves of one Ribbon slot, in drawing order.
fn slot_leaves(slot: &Slot, out: &mut Vec<(&'static str, Option<String>, String)>) {
    let plain = |id: &'static str| (id, None, format!("ribbon:{id}"));
    let listed = |items: &[&'static str], open: String, out: &mut Vec<_>| {
        for id in items {
            out.push((*id, Some(open.clone()), format!("ribbon:{id}")));
        }
    };
    let split = |head: &'static str, items: &[&'static str], out: &mut Vec<_>| {
        if let Some(first) = items.first() {
            out.push((*first, None, head.to_string()));
        }
        listed(items, drawn::arrow_key(head), out);
    };
    match *slot {
        Slot::Large(id) => out.push(plain(id)),
        Slot::Stack(ids) => out.extend(ids.iter().map(|id| plain(id))),
        Slot::Icons(rows) => out.extend(rows.iter().flat_map(|r| r.iter()).map(|id| plain(id))),
        Slot::Split(head, items) => split(head, items, out),
        Slot::Menu(head, items) => listed(items, head.to_string(), out),
        Slot::Rows(rows) => {
            for r in rows {
                match *r {
                    Small::Button(id) | Small::Check(id) => out.push(plain(id)),
                    Small::Split(head, items) => split(head, items, out),
                    Small::Menu(head, items) | Small::Combo(head, items) => {
                        listed(items, head.to_string(), out)
                    }
                }
            }
        }
        Slot::Separator => {}
    }
}

/// The `entry` steps of an `exercise` of `place`, and a summary for the log.
pub fn expand(
    app: &FerroApp,
    place: &str,
    skip: &[String],
    select: Option<&str>,
    shots: bool,
) -> Result<(Vec<Step>, String), String> {
    let mut raw: Vec<(&'static str, Option<String>, String)> = Vec::new();
    let mut groups_of: Vec<Option<&'static str>> = Vec::new();
    let tab = match place {
        "tool_strip" => {
            for item in registry::TOOL_STRIP {
                match *item {
                    registry::StripItem::Tool(id) => raw.push((id, None, format!("{place}:{id}"))),
                    registry::StripItem::Flyout(head, ids) => {
                        for id in ids {
                            raw.push((id, Some(drawn::arrow_key(head)), format!("{place}:{id}")));
                        }
                    }
                    registry::StripItem::Gap => {}
                }
            }
            None
        }
        "quick_access" => {
            for id in registry::QUICK_ACCESS.iter().flatten() {
                raw.push((id, None, format!("{place}:{id}")));
            }
            None
        }
        _ => {
            let t = tab_of(place).ok_or_else(|| format!("unknown place `{place}`"))?;
            let groups = std::iter::once(&registry::SELECT_GROUP)
                .chain(registry::groups_of(t).iter())
                .filter(|g| (g.when)(app));
            for g in groups {
                let from = raw.len();
                for s in g.slots {
                    slot_leaves(s, &mut raw);
                }
                groups_of.resize(from, None);
                groups_of.resize(raw.len(), Some(g.caption));
            }
            Some(place.to_string())
        }
    };
    groups_of.resize(raw.len(), None);
    let mut seen = std::collections::HashSet::new();
    let mut skipped = Vec::new();
    let mut prefix = place.trim_start_matches("tab:").replace(':', "-");
    if let Some(c) = select {
        prefix = format!("{prefix}-{c}");
    }
    let mut steps = Vec::new();
    for ((id, open, click), group) in raw.into_iter().zip(groups_of) {
        if !seen.insert((id, open.clone(), click.clone())) {
            continue;
        }
        if skip.iter().any(|s| s == id) {
            skipped.push(id);
            continue;
        }
        steps.push(Step::Entry(Leaf {
            id,
            open,
            click,
            group,
            tab: tab.clone(),
            select: select.map(str::to_string),
            shots: shots.then(|| prefix.clone()),
        }));
    }
    let mut said = format!("{} entries", steps.len());
    if !skipped.is_empty() {
        said.push_str(&format!(", skipped {}", skipped.join(" ")));
    }
    Ok((steps, said))
}

/// The plain steps that click `leaf` now, and a word for the log: an
/// enabled entry is clicked and must run; a disabled one is hovered (its
/// reason tooltip) and clicked, and must not run; a widget is opened.
pub fn entry_steps(app: &FerroApp, ctx: &egui::Context, leaf: &Leaf) -> (Vec<Step>, String) {
    // Select first and look at the entry again afterwards: whether it is
    // enabled depends on the selection.
    if let Some(c) = &leaf.select {
        let again = Leaf {
            select: None,
            ..leaf.clone()
        };
        let v = vec![
            Step::Select {
                category: c.clone(),
            },
            Step::Entry(again),
        ];
        return (v, format!("{} (select {c})", leaf.id));
    }
    let e = registry::get(leaf.id).unwrap_or(&registry::BLANK);
    let mut v = Vec::new();
    if let Some(t) = &leaf.tab {
        v.push(Step::ClickRegistry {
            id: t.clone(),
            unless_shown: None,
        });
    }
    let folded = leaf
        .group
        .map(drawn::group_key)
        .filter(|k| drawn::rect_of(ctx, k).is_some());
    // The group's button toggles its slide-out: a slide-out left open by
    // the entry before would close again and hide the entry.
    if let Some(k) = folded {
        v.push(Step::ClickRegistry {
            id: k,
            unless_shown: Some(leaf.open.clone().unwrap_or_else(|| leaf.click.clone())),
        });
    }
    if let Some(o) = &leaf.open {
        v.push(Step::ClickRegistry {
            id: o.clone(),
            unless_shown: None,
        });
    }
    let esc = || Step::Key {
        name: "Escape".into(),
        mods: Vec::new(),
    };
    if let Run::Widget(_) = e.run {
        v.push(Step::ClickRegistry {
            id: leaf.click.clone(),
            unless_shown: None,
        });
        v.push(Step::WaitFrames { n: 3 });
        if let Some(p) = &leaf.shots {
            v.push(Step::Screenshot {
                name: format!("{p}-widget-{}", leaf.id),
            });
        }
        v.push(Step::Assert(Checks {
            no_panic: true,
            ..Default::default()
        }));
        v.push(esc());
        return (v, format!("{} (widget)", leaf.id));
    }
    match e.state(app).enabled {
        Ok(()) => {
            let tool = match e.run {
                Run::Target(t) => t.tool().map(|k| k.label().to_string()),
                _ => None,
            };
            v.push(Step::ClickRegistry {
                id: leaf.click.clone(),
                unless_shown: None,
            });
            v.push(Step::Assert(Checks {
                invoked: Some(leaf.id.to_string()),
                tool_active: tool,
                no_panic: true,
                ..Default::default()
            }));
            v.push(esc());
            v.push(esc());
            (v, format!("{} (enabled)", leaf.id))
        }
        Err(why) => {
            v.push(Step::Hover {
                id: leaf.click.clone(),
            });
            v.push(Step::WaitFrames { n: TOOLTIP_FRAMES });
            if let Some(p) = &leaf.shots {
                v.push(Step::Screenshot {
                    name: format!("{p}-disabled-{}", leaf.id),
                });
            }
            v.push(Step::ClickRegistry {
                id: leaf.click.clone(),
                unless_shown: None,
            });
            v.push(Step::Assert(Checks {
                invoked: Some(String::new()),
                no_panic: true,
                ..Default::default()
            }));
            v.push(esc());
            (v, format!("{} (disabled: {why})", leaf.id))
        }
    }
}
