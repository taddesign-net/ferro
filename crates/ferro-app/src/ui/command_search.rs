//! Type-to-search (AutoCAD dynamic input): typing a letter while no text
//! field has focus opens a list next to the cursor and a command line in
//! the status bar. ↑ / ↓ pick, Enter runs, Esc closes, Backspace edits,
//! Space types a space (two-word searches such as "rotated rectangle").
//! The list comes from [`catalogue`], which the command palette (Ctrl+K)
//! uses too: tools, ribbon commands, plugin commands, views,
//! levels, elements and settings, matched by name, by keymap shortcut and
//! by AutoCAD alias ([`aliases`]). Built-in entries come from the command
//! registry (ADR 0022).
//!
//! A Revit two-letter code typed within [`SEQUENCE_WINDOW_S`] still runs at
//! once when no other command's name starts with those letters (`WA` runs
//! Wall; `RE` waits, because Rectangle also starts with "re").
//!
//! While a command waits for a value, digits and anything typed after a
//! digit go to the value box, not here.

pub use super::registry::AppCommand;
use super::registry::{self, Run};
use crate::app::FerroApp;
use crate::keymap::{Target, SEQUENCE_WINDOW_S};
use crate::tools::ToolKind;
use eframe::egui::{self, Key, Modifiers, Pos2, RichText, Vec2};
use ferro_core::ElementId;

/// Most entries listed at once.
pub const MAX_RESULTS: usize = 10;

/// What kind of thing an entry is (shown as a tag, and orders ties).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryKind {
    Tool,
    Command,
    Plugin,
    View,
    Level,
    Setting,
    Element,
}

impl EntryKind {
    /// Short tag shown beside the entry.
    pub fn label(self) -> &'static str {
        match self {
            EntryKind::Tool => "tool",
            EntryKind::Command => "command",
            EntryKind::Plugin => "plugin",
            EntryKind::View => "view",
            EntryKind::Level => "level",
            EntryKind::Setting => "setting",
            EntryKind::Element => "element",
        }
    }
}

/// What running an entry does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchAction {
    /// A keymap target (tools, Hide, Pin, plugin commands…).
    Target(Target),
    Command(AppCommand),
    /// Show this view.
    View(ElementId),
    /// Make this level active.
    Level(ElementId),
    /// Select this element.
    Element(ElementId),
    /// Start this tool on the drawing method with this stable key.
    ToolMethod(ToolKind, &'static str),
}

/// One searchable entry.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub label: String,
    pub kind: EntryKind,
    pub action: SearchAction,
    /// Keymap keys and codes ("WA", "L").
    pub keys: Vec<String>,
    /// AutoCAD aliases ("L", "PL").
    pub aliases: Vec<&'static str>,
}

impl Entry {
    fn new(label: impl Into<String>, kind: EntryKind, action: SearchAction) -> Entry {
        Entry {
            label: label.into(),
            kind,
            action,
            keys: Vec::new(),
            aliases: Vec::new(),
        }
    }

    /// The shortcut shown beside the label: the shortest key, else alias.
    pub fn shortcut(&self) -> String {
        let mut all: Vec<&str> = self
            .keys
            .iter()
            .map(String::as_str)
            .chain(self.aliases.iter().copied())
            .collect();
        all.sort_by_key(|k| (k.len(), *k));
        all.first()
            .map(|k| match *k {
                "SPACE" => "Space".to_string(),
                k => k.to_string(),
            })
            .unwrap_or_default()
    }
}

/// Every AutoCAD alias of the registry and what it runs.
#[cfg(test)]
pub fn aliases() -> Vec<(&'static str, SearchAction)> {
    registry::ENTRIES
        .iter()
        .filter_map(|e| e.action().map(|a| (e, a)))
        .flat_map(|(e, a)| e.aliases.iter().map(move |k| (*k, a)))
        .collect()
}

/// Every built-in command entry (no document content), generated from the
/// command registry: tools, ribbon commands and settings.
fn command_entries() -> Vec<Entry> {
    registry::ENTRIES
        .iter()
        .filter_map(|e| {
            let action = e.action()?;
            let kind = match e.run {
                Run::Target(t) if t.tool().is_some() => EntryKind::Tool,
                Run::App(
                    AppCommand::ProjectSettings
                    | AppCommand::ResetLayout
                    | AppCommand::KeyScheme(_)
                    | AppCommand::Orbit(_),
                ) => EntryKind::Setting,
                _ => EntryKind::Command,
            };
            let mut entry = Entry::new(e.search_label(), kind, action);
            entry.aliases = e.aliases.to_vec();
            Some(entry)
        })
        .collect()
}

/// The whole catalogue for `app`: commands with their keymap keys, plugin
/// commands, views, levels and elements of the document.
pub fn catalogue(app: &FerroApp) -> Vec<Entry> {
    let mut v = command_entries();
    for e in &mut v {
        if let SearchAction::Target(t) = e.action {
            e.keys = app
                .keymap
                .keys_for(t)
                .into_iter()
                .map(str::to_string)
                .collect();
        }
    }
    for (t, _) in app.plugins.targets() {
        let label = match t {
            Target::Plugin(i) => app
                .plugins
                .slot(i)
                .map(|s| s.label.clone())
                .unwrap_or_default(),
            _ => continue,
        };
        let mut e = Entry::new(label, EntryKind::Plugin, SearchAction::Target(t));
        e.keys = app
            .keymap
            .keys_for(t)
            .into_iter()
            .map(str::to_string)
            .collect();
        v.push(e);
    }
    let doc = app.doc();
    for e in doc.elements() {
        if e.as_view().is_some() {
            v.push(Entry::new(
                format!("View {}", e.label()),
                EntryKind::View,
                SearchAction::View(e.id),
            ));
        } else if e.as_level().is_some() {
            v.push(Entry::new(
                format!("Level {}", e.label()),
                EntryKind::Level,
                SearchAction::Level(e.id),
            ));
        } else if e.geometry().is_some() && !e.is_definition() {
            let label = match &e.name {
                Some(n) => format!("{n} {}", e.id),
                None => e.label(),
            };
            v.push(Entry::new(
                label,
                EntryKind::Element,
                SearchAction::Element(e.id),
            ));
        }
    }
    v
}

/// How well `text` matches `query` as a fuzzy subsequence (every query
/// character in order, case-insensitive): higher is better, `None` when
/// some character is missing. Consecutive runs and word starts score more.
pub fn fuzzy(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query.to_lowercase().chars().collect();
    if q.is_empty() {
        return Some(0);
    }
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut qi, mut score, mut prev) = (0usize, 0i32, None::<usize>);
    for (i, c) in t.iter().enumerate() {
        if qi < q.len() && *c == q[qi] {
            let word_start = i == 0 || !t[i - 1].is_alphanumeric();
            score += 10;
            if word_start {
                score += 15;
            }
            if prev == Some(i.wrapping_sub(1)) {
                score += 10;
            }
            prev = Some(i);
            qi += 1;
        }
    }
    (qi == q.len()).then(|| score - t.len() as i32)
}

/// Score of entry `e` for `query` (higher is better), `None` when it does
/// not match. Exact shortcut or alias > name prefix > word prefix >
/// substring > fuzzy subsequence.
pub fn score(query: &str, e: &Entry) -> Option<i32> {
    let q = query.trim();
    if q.is_empty() {
        return Some(0);
    }
    let up = q.to_ascii_uppercase();
    let low = q.to_lowercase();
    let label = e.label.to_lowercase();
    let mut best: Option<i32> = None;
    let mut take = |s: i32| best = Some(best.map_or(s, |b| b.max(s)));
    if e.keys.contains(&up) {
        take(1000);
    }
    if e.aliases.contains(&up.as_str()) {
        take(950);
    }
    if label == low {
        take(900);
    } else if label.starts_with(&low) {
        take(800 - label.len() as i32);
    } else if label
        .split(|c: char| !c.is_alphanumeric())
        .any(|w| w.starts_with(&low))
    {
        take(600 - label.len() as i32);
    } else if label.contains(&low) {
        take(400 - label.len() as i32);
    } else if let Some(f) = fuzzy(&low, &label) {
        take(200 + f.min(150));
    }
    // Elements also match their id ("#12" or "12").
    if let SearchAction::Element(id) = e.action {
        if low.trim_start_matches('#') == id.0.to_string() {
            take(850);
        }
    }
    best
}

/// The entries of `cat` matching `query`, best first (ties: tools, then
/// commands, plugins, views, levels, settings, elements; then by label).
pub fn rank(cat: Vec<Entry>, query: &str, max: usize) -> Vec<Entry> {
    let mut hits: Vec<(i32, Entry)> = cat
        .into_iter()
        .filter_map(|e| score(query, &e).map(|s| (s, e)))
        .collect();
    hits.sort_by(|(sa, a), (sb, b)| {
        sb.cmp(sa)
            .then(a.kind.cmp(&b.kind))
            .then(a.label.cmp(&b.label))
    });
    hits.into_iter().take(max).map(|(_, e)| e).collect()
}

/// The search shown now (app state).
#[derive(Debug, Default)]
pub struct SearchState {
    /// The typed text; the popup is open while it is not empty.
    pub query: String,
    /// Highlighted row.
    pub sel: usize,
    /// Where the popup is drawn (the cursor when typing started).
    pub anchor: Option<Pos2>,
    /// When each character of `query` was typed (seconds).
    times: Vec<f64>,
    /// Results for `results_for`.
    results: Vec<Entry>,
    results_for: Option<String>,
}

impl SearchState {
    /// Whether the popup is open.
    pub fn is_open(&self) -> bool {
        !self.query.is_empty()
    }

    /// Close the popup.
    pub fn close(&mut self) {
        self.query.clear();
        self.times.clear();
        self.sel = 0;
        self.results_for = None;
    }

    /// Add a character typed at `now` (seconds) to the open search; a space
    /// separates words, so it never starts the query or doubles.
    pub fn type_char(&mut self, c: char, now: f64) {
        if c == ' ' && (self.query.is_empty() || self.query.ends_with(' ')) {
            return;
        }
        self.query.push(c);
        self.times.push(now);
    }

    /// What `key` does to the open search: Enter runs the highlighted row;
    /// Space is typed through [`SearchState::type_char`], never runs.
    fn key(&mut self, key: Key) -> KeyStep {
        match key {
            Key::Backspace => {
                self.query.pop();
                self.times.pop();
            }
            Key::ArrowDown => self.sel += 1,
            Key::ArrowUp => self.sel = self.sel.saturating_sub(1),
            Key::Enter => return KeyStep::Run,
            Key::Escape => self.close(),
            Key::Space => {}
            _ => return KeyStep::Ignored,
        }
        KeyStep::Used
    }
}

/// What a key press did to the open search.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum KeyStep {
    /// Run the highlighted row.
    Run,
    /// The search used the key.
    Used,
    /// Not a search key.
    Ignored,
}

impl FerroApp {
    /// The current search results (recomputed when the query changes).
    pub(crate) fn search_results(&mut self) -> Vec<Entry> {
        if self.search.results_for.as_deref() != Some(self.search.query.as_str()) {
            let cat = catalogue(self);
            self.search.results = rank(cat, &self.search.query, MAX_RESULTS);
            self.search.results_for = Some(self.search.query.clone());
            self.search.sel = 0;
        }
        self.search.results.clone()
    }

    /// Run a catalogue entry's action.
    pub(crate) fn run_search_action(&mut self, a: SearchAction) {
        match a {
            SearchAction::Target(t) => self.run_target(t),
            SearchAction::View(id) => self.activate_view(id),
            SearchAction::Level(id) => {
                self.active_level = Some(id);
                let name = self.doc().get(id).map(|e| e.label()).unwrap_or_default();
                self.say(format!("Active level: {name}"), false);
            }
            SearchAction::Element(id) => {
                self.end_command();
                *self.interaction.selection_mut() = std::iter::once(id).collect();
            }
            SearchAction::Command(c) => self.run_app_command(c),
            SearchAction::ToolMethod(tool, key) => self.set_tool_method(tool, key),
        }
    }
}

/// Whether a typed character starts a search (rather than going to the
/// value box or to nothing).
fn starts_search(app: &FerroApp, c: char) -> bool {
    if !app.vcb.is_empty() || app.text_entry() {
        return false;
    }
    if app.command_active() {
        return c.is_alphabetic();
    }
    if app.last_copy.is_some() && (c.is_ascii_digit() || "xX*/".contains(c)) {
        return false;
    }
    c.is_alphanumeric() || c == '#'
}

/// The two-letter keymap code just typed, to run at once: both letters
/// within [`SEQUENCE_WINDOW_S`], and no other command's name starts with
/// them.
fn quick_code(app: &FerroApp) -> Option<Target> {
    let s = &app.search;
    if s.query.chars().count() != 2 || s.times.len() != 2 {
        return None;
    }
    let dt = s.times[1] - s.times[0];
    if !(0.0..=SEQUENCE_WINDOW_S).contains(&dt) {
        return None;
    }
    let code = s.query.to_ascii_uppercase();
    if !code.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let t = app.keymap.get(&code)?;
    let low = s.query.to_lowercase();
    let clash = command_entries()
        .iter()
        .any(|e| e.action != SearchAction::Target(t) && e.label.to_lowercase().starts_with(&low));
    (!clash).then_some(t)
}

/// Keyboard input for the search, called by `shortcuts()` when no text
/// field has focus. Returns `true` when it used this frame's keys.
pub fn handle_keys(app: &mut FerroApp, ctx: &egui::Context) -> bool {
    let (events, now, pointer, shift) = ctx.input(|i| {
        (
            i.events.clone(),
            i.time,
            i.pointer.latest_pos(),
            i.modifiers.shift,
        )
    });
    let mut used = false;
    let mut run = None;
    for ev in &events {
        match ev {
            egui::Event::Text(t) => {
                let mut to_vcb = false;
                for c in t.chars() {
                    if to_vcb {
                        app.vcb.push(c);
                    } else if c == '=' && app.search.is_open() && app.command_active() {
                        // A field name typed during a command (`o=3000`,
                        // `h=2400`, ADR 0012 §5) is a value, not a search.
                        app.vcb = std::mem::take(&mut app.search.query);
                        app.vcb.push('=');
                        app.search.close();
                        to_vcb = true;
                        used = true;
                    } else if app.search.is_open() {
                        app.search.type_char(c, now);
                        used = true;
                    } else if starts_search(app, c) {
                        // Shift+letter keeps its own binding (Shift+H).
                        let named = format!("SHIFT+{}", c.to_ascii_uppercase());
                        if shift && app.keymap.get(&named).is_some() {
                            continue;
                        }
                        app.search.close();
                        app.search.query.push(c);
                        app.search.times.push(now);
                        app.search.anchor = pointer;
                        used = true;
                    }
                }
            }
            egui::Event::Key {
                key, pressed: true, ..
            } if app.search.is_open() => match app.search.key(*key) {
                KeyStep::Run => {
                    run = Some(app.search.sel);
                    used = true;
                }
                KeyStep::Used => used = true,
                KeyStep::Ignored => {}
            },
            _ => {}
        }
    }
    if !used {
        return false;
    }
    for k in [
        Key::Enter,
        Key::Escape,
        Key::Backspace,
        Key::ArrowUp,
        Key::ArrowDown,
        Key::Space,
    ] {
        ctx.input_mut(|i| {
            i.consume_key(Modifiers::NONE, k);
            i.consume_key(Modifiers::SHIFT, k);
        });
    }
    if let Some(t) = quick_code(app) {
        app.search.close();
        app.run_target(t);
        return true;
    }
    let results = if app.search.is_open() {
        app.search_results()
    } else {
        Vec::new()
    };
    app.search.sel = app.search.sel.min(results.len().saturating_sub(1));
    if let Some(i) = run {
        let pick = results.get(i).map(|e| e.action);
        app.search.close();
        if let Some(a) = pick {
            app.run_search_action(a);
        }
    }
    true
}

/// The popup next to the cursor while a search is open; a click on a row
/// runs it.
pub fn popup(app: &mut FerroApp, ctx: &egui::Context) {
    if !app.search.is_open() {
        return;
    }
    let results = app.search_results();
    let at = app
        .search
        .anchor
        .or_else(|| app.viewport_rect.map(|r| r.center()))
        .unwrap_or(Pos2::new(200.0, 200.0));
    let theme = crate::theme::for_mode(ctx.global_style().visuals.dark_mode);
    let mut run = None;
    egui::Area::new(egui::Id::unique("ferro_command_search"))
        .order(egui::Order::Foreground)
        .fixed_pos(at + Vec2::new(16.0, 18.0))
        .constrain(true)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(260.0);
                ui.set_max_width(380.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(">").monospace().color(theme.accent));
                    ui.label(RichText::new(format!("{}_", app.search.query)).monospace());
                });
                ui.separator();
                if results.is_empty() {
                    ui.label(RichText::new("No match").weak());
                }
                egui::Grid::new("ferro_search_rows")
                    .num_columns(3)
                    .spacing(Vec2::new(10.0, 2.0))
                    .show(ui, |ui| {
                        for (i, e) in results.iter().enumerate() {
                            let selected = i == app.search.sel;
                            let text = if selected {
                                RichText::new(&e.label).color(theme.on_accent)
                            } else {
                                RichText::new(&e.label)
                            };
                            let r = ui.selectable_label(selected, text);
                            if r.clicked() {
                                run = Some(e.action);
                            }
                            ui.label(RichText::new(e.shortcut()).monospace().color(theme.accent));
                            ui.label(RichText::new(e.kind.label()).weak().small());
                            ui.end_row();
                        }
                    });
                ui.label(
                    RichText::new("Up / Down pick · Enter runs · Esc closes")
                        .weak()
                        .small(),
                );
            });
        });
    if let Some(a) = run {
        app.search.close();
        app.run_search_action(a);
    }
}

/// Tools in the catalogue for tests: their entry's action.
#[cfg(test)]
fn tool_action(k: crate::tools::ToolKind) -> SearchAction {
    SearchAction::Target(Target::from_tool(k))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keymap::{KeyScheme, Keymap};
    use crate::tools::ToolKind;

    fn cat() -> Vec<Entry> {
        let km = Keymap::scheme(KeyScheme::Ferro);
        let mut v = command_entries();
        for e in &mut v {
            if let SearchAction::Target(t) = e.action {
                e.keys = km.keys_for(t).into_iter().map(str::to_string).collect();
            }
        }
        v
    }

    #[test]
    fn wa_lists_wall_first_and_mi_mirror() {
        let r = rank(cat(), "wa", 5);
        assert_eq!(r[0].action, tool_action(ToolKind::Wall), "{r:?}");
        let r = rank(cat(), "MI", 5);
        assert_eq!(r[0].action, tool_action(ToolKind::Mirror));
        let r = rank(cat(), "MM", 5);
        assert_eq!(r[0].action, tool_action(ToolKind::Mirror));
        let r = rank(cat(), "AL", 5);
        assert_eq!(r[0].action, tool_action(ToolKind::Align));
        let r = rank(cat(), "l", 5);
        assert_eq!(r[0].action, tool_action(ToolKind::Line));
        let r = rank(cat(), "rec", 5);
        assert_eq!(r[0].action, tool_action(ToolKind::Rectangle));
        let r = rank(cat(), "co", 5);
        assert_eq!(r[0].action, SearchAction::Command(AppCommand::Copy));
    }

    #[test]
    fn every_create_entry_is_found_by_its_label() {
        for (i, e) in super::super::palette_create::ENTRIES.iter().enumerate() {
            let want = SearchAction::Target(Target::Create(u16::try_from(i).unwrap_or(u16::MAX)));
            let r = rank(cat(), e.label, 50);
            assert!(r.iter().any(|x| x.action == want), "{}: {r:?}", e.label);
        }
        for q in [
            "column",
            "beam",
            "grid",
            "roof",
            "ceiling",
            "stair",
            "railing",
            "room",
            "text note",
            "dimension",
            "door",
            "model line",
        ] {
            let r = rank(cat(), q, 5);
            assert!(
                r.iter().any(|x| match x.action {
                    SearchAction::Target(Target::Create(_)) => true,
                    SearchAction::Target(t) => t.tool().is_some(),
                    _ => false,
                }),
                "{q}: {r:?}"
            );
        }
    }

    #[test]
    fn fuzzy_matches_in_order_and_prefers_word_starts() {
        assert!(fuzzy("pp", "push/pull").is_some());
        assert!(fuzzy("zx", "push/pull").is_none());
        assert_eq!(fuzzy("", "anything"), Some(0));
        assert!(fuzzy("a", "").is_none());
        // "sb" hits the word starts of "Section Box" better than "Subtract".
        assert!(fuzzy("sb", "section box") > fuzzy("sb", "subtract"));
        // Case does not matter.
        assert_eq!(fuzzy("WALL", "wall"), fuzzy("wall", "WALL"));
        // A typo with an extra letter does not match.
        assert!(fuzzy("walll", "wall").is_none());
    }

    #[test]
    fn score_orders_shortcut_prefix_substring_fuzzy() {
        let e = Entry::new(
            "Section Box",
            EntryKind::Command,
            SearchAction::Command(AppCommand::SectionBox),
        );
        let prefix = score("sec", &e).unwrap();
        let word = score("box", &e).unwrap();
        let fuzzy_hit = score("sbx", &e).unwrap();
        assert!(
            prefix > word && word > fuzzy_hit,
            "{prefix} {word} {fuzzy_hit}"
        );
        assert!(score("zzz", &e).is_none());
        assert_eq!(score("  ", &e), Some(0));
        let mut k = e.clone();
        k.keys = vec!["BX".into()];
        assert!(score("bx", &k).unwrap() > score("section box", &k).unwrap());
    }

    #[test]
    fn alias_table_maps_only_to_what_ferro_has() {
        let all = aliases();
        let mut keys: Vec<&str> = all.iter().map(|(k, _)| *k).collect();
        let n = keys.len();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), n, "an alias is listed twice");
        for (k, a) in &all {
            assert!(k.chars().all(|c| c.is_ascii_uppercase()), "{k}");
            match a {
                SearchAction::Target(t) => assert!(Target::ALL.contains(t), "{k}"),
                SearchAction::Command(_) => {}
                _ => panic!("{k} maps to document content"),
            }
        }
        for missing in ["TR", "EX", "F"] {
            assert!(
                !all.iter().any(|(k, _)| *k == missing),
                "{missing} has no Ferro tool"
            );
        }
        let find = |k: &str| all.iter().find(|(a, _)| *a == k).map(|(_, x)| *x);
        assert_eq!(find("L"), Some(tool_action(ToolKind::Line)));
        assert_eq!(find("RO"), Some(tool_action(ToolKind::Rotate)));
        assert_eq!(find("SC"), Some(tool_action(ToolKind::Scale)));
        assert_eq!(find("O"), Some(tool_action(ToolKind::Offset)));
        assert_eq!(find("DI"), Some(tool_action(ToolKind::Tape)));
        assert_eq!(find("MI"), Some(tool_action(ToolKind::Mirror)));
        assert_eq!(find("MM"), Some(tool_action(ToolKind::Mirror)));
        assert_eq!(find("AL"), Some(tool_action(ToolKind::Align)));
    }

    /// The events of one Space press (egui sends the key and its text).
    fn press_space(s: &mut SearchState, now: f64) -> KeyStep {
        let step = s.key(Key::Space);
        s.type_char(' ', now);
        step
    }

    #[test]
    fn search_space_types_a_space_and_only_enter_runs() {
        let mut s = SearchState::default();
        for (i, c) in "rotated".chars().enumerate() {
            s.type_char(c, i as f64);
        }
        assert_eq!(press_space(&mut s, 8.0), KeyStep::Used, "Space never runs");
        assert_eq!(press_space(&mut s, 9.0), KeyStep::Used);
        for c in "rectangle".chars() {
            s.type_char(c, 10.0);
        }
        assert!(s.is_open(), "a two-word query keeps the box open");
        assert_eq!(s.query, "rotated rectangle", "one space, not two");
        assert_eq!(s.times.len(), s.query.chars().count());
        assert_eq!(s.key(Key::Enter), KeyStep::Run);
        assert_eq!(s.key(Key::Tab), KeyStep::Ignored);
        let mut empty = SearchState::default();
        empty.type_char(' ', 0.0);
        assert!(!empty.is_open(), "a space never opens the search");
    }

    #[test]
    fn search_two_word_queries_find_their_entries() {
        for (q, label) in [("text note", "Text Note"), ("model line", "Model Line")] {
            let r = rank(cat(), q, 5);
            assert!(
                r.iter().any(|e| e.label.eq_ignore_ascii_case(label)),
                "{q}: {r:?}"
            );
        }
    }

    #[test]
    fn every_tool_is_in_the_catalogue() {
        let c = cat();
        for k in ToolKind::ALL {
            assert!(
                c.iter().any(|e| e.action == tool_action(k)),
                "{k:?} missing"
            );
        }
    }
}
