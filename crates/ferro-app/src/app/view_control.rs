//! State behind the View Control Bar (ADR 0021): the app state of each
//! View tab (temporary hide / isolate, reveal hidden elements) and the
//! user's active workset (ADR 0020 §2.5), plus the bar's actions on view
//! state, each one `set_view`.
//!
//! App state is never saved, never in undo and never written to the
//! document; it is keyed by the view's id (`None` = the in-memory default
//! view) and dropped with the file.

use super::FerroApp;
use ferro_core::model::text_note::annotation_scope;
use ferro_core::model::workset::takes_user_workset;
use ferro_core::model::{
    Category, CropRegion, DetailLevel, Document, Element, ViewType, WorksetVisibility,
    WorksharingDisplay,
};
use ferro_core::ops::view_commands::SetView;
use ferro_core::ops::workset_commands::{CreateWorkset, SetElementWorkset};
use ferro_core::{AnyCommand, BoundingBox3, ElementId};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Temporary hide / isolate and reveal hidden elements of one View tab
/// (ADR 0021 §4, §5).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TemporaryView {
    /// Elements hidden for now (Revit *Hide element*).
    pub hidden_elements: BTreeSet<ElementId>,
    /// Categories hidden for now (Revit *Hide category*).
    pub hidden_categories: BTreeSet<Category>,
    /// While some: only these elements are shown (*Isolate element*).
    pub isolated_elements: Option<BTreeSet<ElementId>>,
    /// While some: only these categories are shown (*Isolate category*).
    pub isolated_categories: Option<BTreeSet<Category>>,
    /// Reveal hidden elements mode (the light bulb).
    pub reveal: bool,
}

impl TemporaryView {
    /// `true` while anything is temporarily hidden (the cyan frame).
    pub fn is_active(&self) -> bool {
        !self.hidden_elements.is_empty()
            || !self.hidden_categories.is_empty()
            || self.isolated_elements.is_some()
            || self.isolated_categories.is_some()
    }

    /// `true` if `e` is temporarily hidden.
    pub fn hides(&self, e: &Element) -> bool {
        self.hidden_elements.contains(&e.id)
            || self.hidden_categories.contains(&e.category)
            || self
                .isolated_elements
                .as_ref()
                .is_some_and(|s| !s.contains(&e.id))
            || self
                .isolated_categories
                .as_ref()
                .is_some_and(|s| !s.contains(&e.category))
    }

    /// Hide elements; hides add up.
    pub fn hide_elements(&mut self, ids: impl IntoIterator<Item = ElementId>) {
        self.hidden_elements.extend(ids);
    }

    /// Hide categories; hides add up.
    pub fn hide_categories(&mut self, cats: impl IntoIterator<Item = Category>) {
        self.hidden_categories.extend(cats);
    }

    /// Show only `ids`; replaces the temporary state.
    pub fn isolate_elements(&mut self, ids: impl IntoIterator<Item = ElementId>) {
        let reveal = self.reveal;
        *self = TemporaryView {
            isolated_elements: Some(ids.into_iter().collect()),
            reveal,
            ..Default::default()
        };
    }

    /// Show only elements of `cats`; replaces the temporary state.
    pub fn isolate_categories(&mut self, cats: impl IntoIterator<Item = Category>) {
        let reveal = self.reveal;
        *self = TemporaryView {
            isolated_categories: Some(cats.into_iter().collect()),
            reveal,
            ..Default::default()
        };
    }

    /// *Reset temporary hide / isolate* (reveal mode stays as it is).
    pub fn reset(&mut self) {
        let reveal = self.reveal;
        *self = TemporaryView {
            reveal,
            ..Default::default()
        };
    }

    /// Elements created while an isolate is active join it (ADR 0021 §4
    /// rule 3).
    pub fn adopt(&mut self, created: &[ElementId]) {
        if let Some(s) = &mut self.isolated_elements {
            s.extend(created.iter().copied());
        }
    }

    /// Drop elements that no longer exist.
    pub fn forget_missing(&mut self, doc: &Document) {
        self.hidden_elements.retain(|id| doc.contains(*id));
        if let Some(s) = &mut self.isolated_elements {
            s.retain(|id| doc.contains(*id));
        }
    }

    /// Unhide one temporarily hidden element (reveal mode's *Unhide
    /// element*): removed from the hidden set, or added to the isolate (a
    /// category isolate takes the element's category).
    pub fn unhide_element(&mut self, e: &Element) {
        self.hidden_elements.remove(&e.id);
        if let Some(s) = &mut self.isolated_elements {
            s.insert(e.id);
        }
        if let Some(s) = &mut self.isolated_categories {
            s.insert(e.category);
        }
    }

    /// Unhide a temporarily hidden category.
    pub fn unhide_category(&mut self, c: Category) {
        self.hidden_categories.remove(&c);
        if let Some(s) = &mut self.isolated_categories {
            s.insert(c);
        }
    }

    /// *Apply hide / isolate to view*: what one `set_view` must hide so the
    /// view shows what is shown now (elements, categories).
    pub fn to_view(&self, doc: &Document) -> (Vec<ElementId>, Vec<Category>) {
        let mut ids: BTreeSet<ElementId> = self
            .hidden_elements
            .iter()
            .copied()
            .filter(|id| doc.get(*id).is_some_and(is_hideable))
            .collect();
        if let Some(keep) = &self.isolated_elements {
            ids.extend(
                doc.elements()
                    .filter(|e| is_hideable(e) && !keep.contains(&e.id))
                    .map(|e| e.id),
            );
        }
        let mut cats: BTreeSet<Category> = self
            .hidden_categories
            .iter()
            .copied()
            .filter(Category::is_hideable)
            .collect();
        if let Some(keep) = &self.isolated_categories {
            cats.extend(
                Category::ALL
                    .iter()
                    .copied()
                    .filter(|c| c.is_hideable() && !keep.contains(c)),
            );
        }
        (ids.into_iter().collect(), cats.into_iter().collect())
    }
}

/// `true` for elements a view can hide (`set_view` `hide`): drawn in the
/// model, datums and annotation.
pub fn is_hideable(e: &Element) -> bool {
    e.geometry().is_some() || e.category.is_datum() || annotation_scope(e).is_some()
}

/// Why an element is hidden in a view (reveal mode's label and actions).
#[derive(Debug, Clone, PartialEq)]
pub enum HiddenBy {
    /// The view's hidden elements.
    Element,
    /// The view's hidden categories.
    Category(Category),
    /// A hidden tag.
    Tag(String),
    /// A workset hidden in the view.
    Workset(ElementId),
}

/// The View Control Bar's app state.
#[derive(Debug, Default)]
pub struct ViewControlState {
    /// App state per View tab.
    tabs: HashMap<Option<ElementId>, TemporaryView>,
    /// The workset new elements go to (per user, app state).
    active_workset: Option<ElementId>,
    /// `Document::next_element_id` when new elements were last looked for.
    seen_next_id: u64,
    /// The View tab active last frame (reveal mode ends on a tab switch).
    last_tab: Option<Option<ElementId>>,
    /// Name typed for a new workset (Project Browser › Worksets).
    new_workset: String,
    /// Workset being renamed and the name typed.
    rename_workset: Option<(ElementId, String)>,
    /// Worksets this user closed (ADR 0020 §2.7: per user, never in the
    /// document).
    closed_worksets: BTreeSet<ElementId>,
}

/// The crop region the app proposes for `view`: what it draws plus 5 % per
/// side (at least 500 mm), in the view's own frame (plan: model x / y;
/// section: its right / up). `None` for a 3D view or when nothing is drawn.
pub fn auto_crop(
    view: &ferro_core::model::View,
    level_elevation_mm: f64,
    bounds: Option<BoundingBox3>,
) -> Option<CropRegion> {
    ferro_scene::crop::CropFrame::of(view, level_elevation_mm)?.region_round(&bounds?, 0.05, 500.0)
}

impl FerroApp {
    fn tab_key(&self) -> Option<ElementId> {
        self.active_view()
    }

    /// The active View tab's temporary state.
    pub(crate) fn temporary_view(&self) -> TemporaryView {
        self.view_control
            .tabs
            .get(&self.tab_key())
            .cloned()
            .unwrap_or_default()
    }

    fn edit_temporary(&mut self, f: impl FnOnce(&mut TemporaryView)) {
        let key = self.tab_key();
        f(self.view_control.tabs.entry(key).or_default());
    }

    /// Once per frame: new elements join an active isolate, deleted ones
    /// leave every tab's sets, closed tabs lose their state.
    pub(crate) fn sync_view_control(&mut self) {
        let doc = self.session.doc();
        let next = doc.next_element_id();
        if next != self.view_control.seen_next_id {
            let from = self.view_control.seen_next_id;
            let created: Vec<ElementId> = doc
                .elements()
                .filter(|e| e.id.0 >= from && from > 0)
                .map(|e| e.id)
                .collect();
            for t in self.view_control.tabs.values_mut() {
                t.adopt(&created);
                t.forget_missing(doc);
            }
            self.view_control.seen_next_id = next;
        }
        let tab = self.tab_key();
        if let Some(last) = self.view_control.last_tab.filter(|l| *l != tab) {
            if let Some(t) = self.view_control.tabs.get_mut(&last) {
                t.reveal = false;
            }
        }
        self.view_control.last_tab = Some(tab);
        let open: HashSet<ElementId> = self.view_tabs().iter().map(|t| t.view).collect();
        self.view_control
            .tabs
            .retain(|k, _| k.is_none_or(|v| open.contains(&v)));
        if self
            .view_control
            .active_workset
            .is_some_and(|w| doc.get(w).and_then(|e| e.as_workset()).is_none())
        {
            self.view_control.active_workset = None;
        }
        self.view_control
            .closed_worksets
            .retain(|w| doc.get(*w).and_then(|e| e.as_workset()).is_some());
        self.sync_closed_worksets();
    }

    /// Hand the closed worksets to the scene, which leaves their elements
    /// out of every view and of picking.
    fn sync_closed_worksets(&mut self) {
        let closed = &self.view_control.closed_worksets;
        if self.scene.closed_worksets.len() != closed.len()
            || !closed
                .iter()
                .all(|w| self.scene.closed_worksets.contains(w))
        {
            self.scene.closed_worksets = closed.iter().copied().collect();
        }
    }

    /// Forget all View tab app state (new or opened file).
    pub(crate) fn reset_view_control(&mut self) {
        self.view_control = ViewControlState::default();
    }

    /// The active view's element data, if a view element is active.
    fn active_view_data(&self) -> Option<ferro_core::model::View> {
        let id = self.active_view()?;
        if let Some(copy) = self.temporary_properties_of(id) {
            return Some(copy.clone());
        }
        self.session.doc().get(id)?.as_view().cloned()
    }

    /// The categories the active view hides (Hide Category), sorted.
    pub(crate) fn view_hidden_categories(&self) -> Vec<Category> {
        self.active_view_data()
            .map(|v| v.hidden_categories)
            .unwrap_or_default()
    }

    /// Why `e` is hidden by the active view's own settings (not the
    /// temporary state); `None` when the view shows it.
    pub(crate) fn hidden_by_view(&self, e: &Element) -> Option<HiddenBy> {
        if self.hidden.contains(&e.id) {
            return Some(HiddenBy::Element);
        }
        if let Some(t) = Self::tags_of(e)
            .iter()
            .find(|t| self.hidden_tags.contains(*t))
        {
            return Some(HiddenBy::Tag(t.clone()));
        }
        let v = self.active_view_data()?;
        if v.hides_category(e.category) {
            return Some(HiddenBy::Category(e.category));
        }
        if let Some(w) = e.workset {
            if !self.session.doc().workset_shown_in(&v, w) {
                return Some(HiddenBy::Workset(w));
            }
        }
        None
    }

    /// Elements hidden by the active view's categories and workset
    /// visibility (the parts of view state that are not element ids).
    pub(crate) fn hidden_by_view_settings(&self) -> HashSet<ElementId> {
        let Some(v) = self.active_view_data() else {
            return HashSet::new();
        };
        let doc = self.session.doc();
        if v.hidden_categories.is_empty() && !doc.is_workshared() {
            return HashSet::new();
        }
        doc.elements()
            .filter(|e| {
                v.hides_category(e.category)
                    || e.workset.is_some_and(|w| !doc.workset_shown_in(&v, w))
            })
            .map(|e| e.id)
            .collect()
    }

    /// Elements temporarily hidden in the active View tab.
    pub(crate) fn temporarily_hidden(&self) -> HashSet<ElementId> {
        let t = self.temporary_view();
        if !t.is_active() {
            return HashSet::new();
        }
        self.doc()
            .elements()
            .filter(|e| t.hides(e))
            .map(|e| e.id)
            .collect()
    }

    /// `true` while reveal hidden elements is on in the active View tab.
    pub(crate) fn revealing(&self) -> bool {
        self.temporary_view().reveal
    }

    /// Selected elements that can be hidden.
    fn selected_hideable(&self) -> Vec<ElementId> {
        let doc = self.doc();
        let mut v: Vec<ElementId> = self
            .interaction
            .selection()
            .iter()
            .copied()
            .filter(|id| doc.get(*id).is_some_and(is_hideable))
            .collect();
        v.sort();
        v
    }

    fn selected_categories(&self) -> BTreeSet<Category> {
        let doc = self.doc();
        self.interaction
            .selection()
            .iter()
            .filter_map(|id| doc.get(*id))
            .filter(|e| is_hideable(e))
            .map(|e| e.category)
            .collect()
    }

    /// Temporary hide / isolate (ADR 0021 §4): `isolate` replaces the
    /// state, a hide adds to it; `category` acts on the selection's
    /// categories. The selection leaves what is hidden.
    pub(crate) fn temporary_hide(&mut self, isolate: bool, category: bool) {
        let ids = self.selected_hideable();
        if ids.is_empty() {
            self.say("Select elements first", true);
            return;
        }
        let cats = self.selected_categories();
        self.edit_temporary(|t| match (isolate, category) {
            (true, true) => t.isolate_categories(cats),
            (true, false) => t.isolate_elements(ids),
            (false, true) => t.hide_categories(cats),
            (false, false) => t.hide_elements(ids),
        });
        if !isolate {
            self.interaction.selection_mut().clear();
        }
        self.say(
            "Temporary Hide/Isolate: not saved; Reset or Apply to view from the sunglasses",
            false,
        );
    }

    /// Hide the selection's categories in the view (`VH`): one `set_view`.
    pub(crate) fn hide_selected_categories(&mut self) {
        let cats: Vec<Category> = self
            .selected_categories()
            .into_iter()
            .filter(Category::is_hideable)
            .collect();
        if cats.is_empty() {
            self.say("Select elements first", true);
            return;
        }
        if self.edit_view(|c| c.settings.hide_categories = cats) {
            self.interaction.selection_mut().clear();
        }
    }

    /// *Reset temporary hide / isolate*.
    pub(crate) fn reset_temporary_hide(&mut self) {
        self.edit_temporary(TemporaryView::reset);
    }

    /// *Apply hide / isolate to view*: one `set_view`, then reset.
    pub(crate) fn apply_temporary_hide(&mut self) {
        let t = self.temporary_view();
        if !t.is_active() {
            return;
        }
        let (hide, cats) = t.to_view(self.session.doc());
        let ok = self.edit_view(|c| {
            c.hide = hide;
            c.settings.hide_categories = cats;
        });
        if ok {
            self.reset_temporary_hide();
        }
    }

    /// Toggle reveal hidden elements (`RH`); leaving it clears the
    /// selection of hidden elements.
    pub(crate) fn toggle_reveal_hidden(&mut self) {
        let on = !self.revealing();
        self.edit_temporary(|t| t.reveal = on);
        if !on {
            let hidden: HashSet<ElementId> = self.hidden_elements();
            self.interaction
                .selection_mut()
                .retain(|id| !hidden.contains(id));
        }
    }

    /// Leave reveal mode (Esc with no tool, tab switch).
    pub(crate) fn leave_reveal_hidden(&mut self) {
        if self.revealing() {
            self.toggle_reveal_hidden();
        }
    }

    /// Reveal mode: unhide the selected hidden elements (one `set_view`
    /// for view-hidden ones; temporary ones change app state only).
    pub(crate) fn unhide_selected(&mut self, category: bool) {
        let doc = self.session.doc().clone();
        let picked: Vec<&Element> = self
            .interaction
            .selection()
            .iter()
            .filter_map(|id| doc.get(*id))
            .collect();
        let mut ids = Vec::new();
        let mut cats = Vec::new();
        let mut tags = Vec::new();
        let mut shown_worksets = Vec::new();
        let temp = self.temporary_view();
        let mut temp_after = temp.clone();
        for e in &picked {
            match self.hidden_by_view(e) {
                Some(HiddenBy::Element) if !category => ids.push(e.id),
                Some(HiddenBy::Element) => cats.push(e.category),
                Some(HiddenBy::Category(c)) => cats.push(c),
                Some(HiddenBy::Tag(t)) => tags.push(t),
                Some(HiddenBy::Workset(w)) => shown_worksets.push(w),
                None => {}
            }
            if temp.hides(e) {
                if category {
                    temp_after.unhide_category(e.category);
                } else {
                    temp_after.unhide_element(e);
                }
            }
        }
        cats.sort();
        cats.dedup();
        if !ids.is_empty() || !cats.is_empty() || !tags.is_empty() || !shown_worksets.is_empty() {
            let mut keep_tags: Vec<String> = self
                .hidden_tags
                .iter()
                .filter(|t| !tags.contains(t))
                .cloned()
                .collect();
            keep_tags.sort();
            let vis = self.active_view_data().map(|v| {
                let mut list = v.workset_visibility.clone();
                list.retain(|o| !shown_worksets.contains(&o.workset));
                list.extend(shown_worksets.iter().map(|w| WorksetVisibility {
                    workset: *w,
                    shown: true,
                }));
                list
            });
            self.edit_view(|c| {
                c.unhide = ids;
                c.settings.unhide_categories = cats;
                if !tags.is_empty() {
                    c.hidden_tags = Some(keep_tags);
                }
                if !shown_worksets.is_empty() {
                    c.settings.workset_visibility = vis;
                }
            });
        }
        if temp_after != temp {
            self.edit_temporary(|t| *t = temp_after);
        }
    }

    /// The view's scale `n` of 1 : n (default view: 100).
    pub(crate) fn view_scale(&self) -> u32 {
        self.active_view_data()
            .map_or(ferro_core::model::view::DEFAULT_VIEW_SCALE, |v| v.scale)
    }

    /// The view's detail level.
    pub(crate) fn view_detail_level(&self) -> DetailLevel {
        self.active_view_data()
            .map_or(DetailLevel::Medium, |v| v.detail_level)
    }

    /// The active view's type name (`None` = the in-memory default 3D view).
    pub(crate) fn active_view_type(&self) -> Option<ViewType> {
        self.active_view_data().map(|v| v.view_type)
    }

    /// Set the view scale: one `set_view` ("Scale").
    pub(crate) fn set_view_scale(&mut self, n: u32) {
        if n != self.view_scale() {
            self.edit_view(|c| c.settings.scale = Some(n));
        }
    }

    /// Set the detail level: one `set_view`.
    pub(crate) fn set_view_detail_level(&mut self, d: DetailLevel) {
        if d != self.view_detail_level() {
            self.edit_view(|c| c.settings.detail_level = Some(d));
        }
    }

    /// Crop view and show crop region of the active plan / section view.
    pub(crate) fn crop_state(&self) -> (bool, bool) {
        self.active_view_data()
            .map_or((false, false), |v| (v.crop_view, v.show_crop_region))
    }

    /// Turn crop view (`region = false`) or show crop region on or off:
    /// one `set_view`; the first time, a region round what the view draws
    /// plus 5 % per side goes in the same step (ADR 0021 §3).
    pub(crate) fn set_crop(&mut self, region: bool, on: bool) {
        let Some(v) = self.active_view_data() else {
            return;
        };
        if !v.has_crop() {
            return;
        }
        let needs = on && v.crop_region.is_none();
        let auto = if needs {
            let hidden = self.hidden_elements();
            let bounds = self
                .doc()
                .elements()
                .filter(|e| e.geometry().is_some() && !hidden.contains(&e.id))
                .filter_map(|e| e.bounding_box())
                .reduce(|a, b| a.union(b));
            let level = self
                .active_view()
                .and_then(|id| self.doc().get(id))
                .map_or(0.0, |e| {
                    ferro_core::model::generate::level_elevation(self.doc(), e.level_id)
                });
            match auto_crop(&v, level, bounds) {
                Some(r) => Some(r),
                None => {
                    self.say("Nothing drawn to crop", true);
                    return;
                }
            }
        } else {
            None
        };
        self.edit_view(|c| {
            if let Some(r) = auto {
                c.settings.crop_region = Some(Some(r));
            }
            if region {
                c.settings.show_crop_region = Some(on);
            } else {
                c.settings.crop_view = Some(on);
            }
        });
    }

    /// The view's worksharing display.
    pub(crate) fn worksharing_display(&self) -> WorksharingDisplay {
        self.active_view_data()
            .map_or(WorksharingDisplay::Off, |v| v.worksharing_display)
    }

    /// Set the worksharing display: one `set_view` (view state, ADR 0020
    /// §2.8).
    pub(crate) fn set_worksharing_display(&mut self, w: WorksharingDisplay) {
        if w != self.worksharing_display() {
            self.edit_view(|c| c.settings.worksharing_display = Some(w));
        }
    }

    /// The workset new elements go to: the user's pick, else the default.
    pub(crate) fn active_workset(&self) -> Option<ElementId> {
        let doc = self.session.doc();
        self.view_control
            .active_workset
            .filter(|w| doc.get(*w).and_then(|e| e.as_workset()).is_some())
            .or_else(|| doc.default_workset())
    }

    /// Pick the active workset (app state, never in the document); a
    /// closed workset is opened first.
    pub(crate) fn set_active_workset(&mut self, w: ElementId) {
        self.view_control.closed_worksets.remove(&w);
        self.sync_closed_worksets();
        self.view_control.active_workset = Some(w);
    }

    /// `true` when this user closed workset `w`.
    pub(crate) fn workset_closed(&self, w: ElementId) -> bool {
        self.view_control.closed_worksets.contains(&w)
    }

    /// Open or close workset `w` for this user (Revit *Open* / *Close*):
    /// app state, no undo step. The active workset cannot be closed.
    pub(crate) fn set_workset_open(&mut self, w: ElementId, open: bool) -> bool {
        if open {
            let opened = self.view_control.closed_worksets.remove(&w);
            self.sync_closed_worksets();
            return opened;
        }
        if self.active_workset() == Some(w) {
            return false;
        }
        let closed = self.view_control.closed_worksets.insert(w);
        self.sync_closed_worksets();
        if closed {
            let gone = self.closed_workset_elements();
            self.interaction
                .selection_mut()
                .retain(|id| !gone.contains(id));
        }
        closed
    }

    /// Elements on a closed workset (the scene's rule): hidden in every
    /// view and overlay, never revealed (ADR 0020 §2.7, ADR 0021 §5).
    pub(crate) fn closed_workset_elements(&self) -> HashSet<ElementId> {
        ferro_scene::workset::closed_elements(self.session.doc(), &self.scene.closed_worksets)
    }

    /// *Enable worksharing* (Revit's first *Worksets…*): "Workset1" and
    /// "Shared Levels and Grids", datums moved to the second; one undo step.
    pub(crate) fn enable_worksharing(&mut self) {
        if self.session.doc().is_workshared() {
            return;
        }
        let opened = self.session.begin_group("Enable worksharing", self.ctx());
        let mk = |name: &str| -> AnyCommand {
            CreateWorkset {
                name: name.into(),
                visible_by_default: true,
            }
            .into()
        };
        let first = self.exec_view(mk("Workset1")).is_some();
        let datums = self
            .exec_view(mk("Shared Levels and Grids"))
            .and_then(|o| o.output["element"].as_u64())
            .map(ElementId);
        let mut ok = first && datums.is_some();
        if let Some(w) = datums {
            let ids: Vec<ElementId> = self
                .session
                .doc()
                .elements()
                .filter(|e| e.category.is_datum() && takes_user_workset(e))
                .map(|e| e.id)
                .collect();
            if !ids.is_empty() {
                ok &= self
                    .exec_view(
                        SetElementWorkset {
                            elements: ids,
                            workset: w,
                        }
                        .into(),
                    )
                    .is_some();
            }
        }
        if opened {
            if ok {
                self.session.end_group();
                self.autosave();
            } else {
                self.session.cancel_group();
            }
        }
        if ok {
            self.say(
                "Worksharing enabled: Workset1 holds the model, levels and grids are in Shared Levels and Grids",
                false,
            );
        }
    }

    /// Properties › Workset (Revit *Workset* parameter): a combo of the user
    /// worksets for an element that takes one; one `set_element_workset`
    /// per change. Derived worksets are shown as text.
    pub(crate) fn workset_row(&mut self, ui: &mut eframe::egui::Ui, e: &Element) {
        let doc = self.session.doc();
        if !doc.is_workshared() {
            return;
        }
        ui.label("Workset");
        if !takes_user_workset(e) {
            let label = match ferro_core::model::workset::workset_of(e) {
                ferro_core::model::WorksetRef::View(v) => {
                    format!(
                        "View: {}",
                        doc.get(v).map(|x| x.label()).unwrap_or_default()
                    )
                }
                ferro_core::model::WorksetRef::Family(f) => {
                    format!(
                        "Family: {}",
                        doc.get(f).map(|x| x.label()).unwrap_or_default()
                    )
                }
                _ => "Project Standards".to_string(),
            };
            ui.label(label);
            ui.end_row();
            return;
        }
        let list: Vec<(ElementId, String)> =
            doc.worksets().iter().map(|w| (w.id, w.label())).collect();
        let mut chosen = e.workset;
        let current = chosen
            .and_then(|w| doc.get(w))
            .map(|w| w.label())
            .unwrap_or_default();
        eframe::egui::ComboBox::from_id_salt("workset")
            .selected_text(current)
            .show_ui(ui, |ui| {
                for (w, name) in &list {
                    ui.selectable_value(&mut chosen, Some(*w), name);
                }
            });
        ui.end_row();
        if let (Some(w), true) = (chosen, chosen != e.workset) {
            self.run(
                SetElementWorkset {
                    elements: vec![e.id],
                    workset: w,
                }
                .into(),
            );
        }
    }

    /// Project Browser › Worksets (Revit *Worksets* dialog, first part):
    /// enable worksharing, new, rename, visible in all views, default,
    /// delete (its elements move to the default workset). Each change is
    /// one command.
    pub(crate) fn worksets_ui(&mut self, ui: &mut eframe::egui::Ui) {
        use eframe::egui;
        use ferro_core::ops::workset_commands::{DeleteWorkset, SetWorkset};
        let doc = self.session.doc();
        if !doc.is_workshared() {
            ui.label(egui::RichText::new("Not workshared.").weak());
            if ui
                .button("Enable worksharing")
                .on_hover_text("Workset1 for the model, Shared Levels and Grids for datums")
                .clicked()
            {
                self.enable_worksharing();
            }
            return;
        }
        let default = doc.default_workset();
        let rows: Vec<(ElementId, String, bool)> = doc
            .worksets()
            .iter()
            .map(|e| {
                let vis = e.as_workset().is_none_or(|w| w.visible_by_default);
                (e.id, e.label(), vis)
            })
            .collect();
        let active = self.active_workset();
        let mut cmds: Vec<AnyCommand> = Vec::new();
        for (id, name, vis) in &rows {
            ui.horizontal(|ui| {
                let is_default = default == Some(*id);
                if ui
                    .radio(active == Some(*id), "")
                    .on_hover_text("Active workset: new elements go here")
                    .clicked()
                {
                    self.view_control.active_workset = Some(*id);
                }
                match &mut self.view_control.rename_workset {
                    Some((r, text)) if r == id => {
                        let resp = ui.add(egui::TextEdit::singleline(text).desired_width(110.0));
                        if resp.lost_focus() {
                            cmds.push(
                                SetWorkset {
                                    workset: *id,
                                    name: Some(text.clone()),
                                    visible_by_default: None,
                                    is_default: None,
                                }
                                .into(),
                            );
                            self.view_control.rename_workset = None;
                        }
                    }
                    _ => {
                        let label = if is_default {
                            format!("{name} (default)")
                        } else {
                            name.clone()
                        };
                        if ui
                            .label(label)
                            .on_hover_text("Double-click to rename")
                            .double_clicked()
                        {
                            self.view_control.rename_workset = Some((*id, name.clone()));
                        }
                    }
                }
                let mut v = *vis;
                if ui
                    .checkbox(&mut v, "")
                    .on_hover_text("Visible in all views")
                    .changed()
                {
                    cmds.push(
                        SetWorkset {
                            workset: *id,
                            name: None,
                            visible_by_default: Some(v),
                            is_default: None,
                        }
                        .into(),
                    );
                }
                if ui
                    .add_enabled(!is_default, egui::Button::new("Default").small())
                    .on_hover_text("Make this the default workset")
                    .on_disabled_hover_text("Already the default")
                    .clicked()
                {
                    cmds.push(
                        SetWorkset {
                            workset: *id,
                            name: None,
                            visible_by_default: None,
                            is_default: Some(true),
                        }
                        .into(),
                    );
                }
                if ui
                    .add_enabled(!is_default, egui::Button::new("Delete").small())
                    .on_hover_text("Delete; its elements move to the default workset")
                    .on_disabled_hover_text("Make another workset the default first")
                    .clicked()
                {
                    cmds.push(
                        DeleteWorkset {
                            workset: *id,
                            move_to: default,
                        }
                        .into(),
                    );
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.view_control.new_workset)
                    .hint_text("workset name")
                    .desired_width(110.0),
            );
            let name = self.view_control.new_workset.trim().to_string();
            if ui
                .add_enabled(!name.is_empty(), egui::Button::new("New workset"))
                .clicked()
            {
                cmds.push(
                    CreateWorkset {
                        name,
                        visible_by_default: true,
                    }
                    .into(),
                );
                self.view_control.new_workset.clear();
            }
        });
        for c in cmds {
            self.run(c);
        }
    }

    /// Section box on / off for the bar: the stored box limits the view.
    pub(crate) fn section_box_on(&self) -> bool {
        self.section_state()
            .is_some_and(|s| s.box_active && s.section_box.is_some())
    }

    /// Turn the active 3D view's stored section box on or off without
    /// losing it (`section_box_active`, ADR 0021 §3): one `set_view`.
    pub(crate) fn set_section_box_active(&mut self, on: bool) -> bool {
        let ok = self.edit_view(|c: &mut SetView| c.settings.section_box_active = Some(on));
        if ok {
            self.views.section_hidden = false;
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::model::{ElementBody, Form};
    use ferro_core::topo::Body;

    fn el(id: u64, c: Category) -> Element {
        Element {
            id: ElementId(id),
            uid: ferro_core::model::Uid::v7(1, id as u128),
            category: c,
            name: None,
            type_id: None,
            level_id: None,
            host_id: None,
            design_option: None,
            phase_created: None,
            phase_demolished: None,
            params: Default::default(),
            body: ElementBody::Form(Form::new(Body::default())),
            pinned: false,
            workset: None,
        }
    }

    #[test]
    fn reference_lines_and_points_are_hideable() {
        let mut s = ferro_core::Session::new(
            ferro_core::model::Document::new("t"),
            Box::new(ferro_core::ops::SequentialIds::new(1)),
        );
        for (tool, args) in [
            (
                "create_reference_line",
                serde_json::json!({"name": "RL",
                "origin": {"x": 0, "y": 0, "z": 0}, "direction": {"x": 1, "y": 0, "z": 0}}),
            ),
            (
                "create_reference_point",
                serde_json::json!({"name": "RP",
                "point": {"x": 1000, "y": 0, "z": 0}}),
            ),
        ] {
            let cmd = ferro_core::AnyCommand::from_tool(tool, &args).expect("command json");
            s.execute(cmd, &ferro_core::ops::ExecContext::user())
                .expect("datum created");
        }
        let datums: Vec<&Element> = s
            .doc()
            .elements()
            .filter(|e| e.category == Category::ReferencePlanes)
            .collect();
        assert_eq!(datums.len(), 2);
        assert!(datums.iter().all(|e| is_hideable(e)));
    }

    #[test]
    fn temporary_hide_adds_up_and_isolate_replaces() {
        let (a, b, c) = (
            el(1, Category::Walls),
            el(2, Category::Furniture),
            el(3, Category::Walls),
        );
        let mut t = TemporaryView::default();
        assert!(!t.is_active());
        t.hide_elements([a.id]);
        t.hide_categories([Category::Furniture]);
        assert!(t.is_active());
        assert!(t.hides(&a) && t.hides(&b) && !t.hides(&c));
        t.isolate_elements([c.id]);
        assert!(
            t.hides(&a) && t.hides(&b) && !t.hides(&c),
            "isolate replaces"
        );
        assert!(t.hidden_elements.is_empty());
        t.adopt(&[ElementId(9)]);
        assert!(!t.hides(&el(9, Category::Floors)), "new elements join");
        t.isolate_categories([Category::Walls]);
        assert!(!t.hides(&a) && t.hides(&b));
        t.reveal = true;
        t.reset();
        assert!(!t.is_active() && t.reveal, "reset keeps reveal mode");
    }

    #[test]
    fn reveal_hidden_unhide_edits_the_temporary_state() {
        let (a, b) = (el(1, Category::Walls), el(2, Category::Furniture));
        let mut t = TemporaryView::default();
        t.isolate_elements([a.id]);
        t.unhide_element(&b);
        assert!(!t.hides(&b));
        let mut t = TemporaryView::default();
        t.hide_categories([Category::Furniture]);
        t.unhide_category(Category::Furniture);
        assert!(!t.is_active());
    }

    fn crop_region_bounds() -> BoundingBox3 {
        use ferro_core::Point3;
        BoundingBox3 {
            min: Point3::new(0.0, 0.0, 0.0),
            max: Point3::new(20_000.0, 10_000.0, 3000.0),
        }
    }

    #[test]
    fn crop_region_of_a_plan_pads_model_x_y_five_percent() {
        use ferro_core::model::{View, ViewCamera, ViewRange, ViewType};
        let plan = View::new(
            ViewType::PlanView {
                view_range: ViewRange::default(),
            },
            ViewCamera::plan(0.0, 0.0, 3300.0),
        );
        let Some(r) = auto_crop(&plan, 0.0, Some(crop_region_bounds())) else {
            panic!("a region");
        };
        assert!((r.min[0] + 1000.0).abs() < 1e-9);
        assert!((r.max[0] - 21_000.0).abs() < 1e-9);
        assert!((r.min[1] + 500.0).abs() < 1e-9);
        assert!((r.max[1] - 10_500.0).abs() < 1e-9);
        assert!(auto_crop(&plan, 0.0, None).is_none());
    }

    #[test]
    fn crop_region_of_a_section_view_spans_its_right_and_up() {
        use ferro_core::model::{SectionPlane, View, ViewCamera, ViewType};
        use ferro_core::{Length, Point3, UnitVec3};
        let plane = SectionPlane {
            point: Point3::new(10_000.0, 0.0, 0.0),
            normal: UnitVec3::X,
        };
        let section = View::new(
            ViewType::SectionView {
                section_plane: plane,
                depth: Length::from_mm(5000.0),
            },
            ViewCamera::section(&plane),
        );
        let b = crop_region_bounds();
        let Some(r) = auto_crop(&section, 0.0, Some(b)) else {
            panic!("a region");
        };
        let Some(f) = ferro_scene::crop::CropFrame::of(&section, 0.0) else {
            panic!("a frame");
        };
        let Some(rr) = f.region_round(&b, 0.05, 500.0) else {
            panic!("region_round");
        };
        for k in 0..2 {
            assert!((rr.min[k] - r.min[k]).abs() < 1e-9 && (rr.max[k] - r.max[k]).abs() < 1e-9);
        }
        // Seen along x the box is 10 m wide (y) and 3 m high (z), not 20 × 10.
        let (w, h) = (r.max[0] - r.min[0], r.max[1] - r.min[1]);
        assert!((w - 11_000.0).abs() < 1e-6, "width {w}");
        assert!((h - 4000.0).abs() < 1e-6, "height {h}");
        let three_d = View::new(
            ViewType::View3D {
                section_plane: None,
                section_box: None,
            },
            ViewCamera::default_3d(),
        );
        assert!(auto_crop(&three_d, 0.0, Some(b)).is_none());
    }
}
