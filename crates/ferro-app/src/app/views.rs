//! Views in the app (D-33, M5-22): the screen shows the *active view*, an
//! element of category `Views`; the Views panel creates, renames, switches
//! and deletes views.
//!
//! Rules:
//! * The app keeps working copies of the view state (camera, display
//!   style, hidden elements and tags, cut, phase, phase filter) and reloads
//!   them whenever the active view element changes (undo / redo, agents).
//! * Every user change to the view state except the camera is one
//!   `set_view` command = one undo step.
//! * Orbit / pan / zoom never create undo steps (Revit does not undo the
//!   camera): the camera is written to the view only by *Save camera*.
//!   Switching to another view remembers where the user left the old one
//!   in app state for the session, and coming back restores it.
//! * A document without views shows a default 3D view that lives in
//!   memory only, so opening and looking at a file never changes it. The
//!   first view change (style, hide, section, phase...) creates it as a
//!   real view "3D View" in the same undo step. Undoing that step goes
//!   back to the in-memory default.
//! * Plan views cut at their view range (level + cut height) and section
//!   views at their plane; the free section tools work on 3D views.

use super::FerroApp;
use crate::camera::OrbitCamera;
use crate::tools::SectionPlane;
use eframe::egui;
use ferro_core::math::tol;
use ferro_core::math::BoundingBox3;
use ferro_core::model::{DisplayStyle, PhaseFilter, Projection, View, ViewCamera, ViewType};
use ferro_core::ops::view_commands::{CreateView, DeleteView, SetView, ViewTypeName};
use ferro_core::ops::Outcome;
use ferro_core::{Angle, AnyCommand, Document, ElementId, UnitVec3, Vec3};

/// View state of the app (not saved itself: views are elements).
#[derive(Default)]
pub struct ViewState {
    /// The active view element; `None` = the in-memory default 3D view
    /// (only while the document has no views).
    active: Option<ElementId>,
    /// The view data last applied to the screen, to notice changes made by
    /// undo, redo or agents.
    loaded: Option<View>,
    /// Name typed for the active view.
    rename: Option<(ElementId, String)>,
    /// Where the user left the camera of each view this session when
    /// switching away (app state, never saved, never undone).
    cameras: std::collections::HashMap<ElementId, ViewCamera>,
    /// The View tabs: open views in tab order (app state, never saved).
    open: Vec<ElementId>,
    /// The section indicator's Hide: the active 3D view's cut is kept but
    /// not drawn (app state, never saved; shown again when the view or its
    /// cut changes).
    pub(super) section_hidden: bool,
    /// Temporary view properties (ADR 0021 §6): the view they belong to
    /// and the edited copy of its state the screen draws from.
    temp: Option<(ElementId, View)>,
}

/// What the section indicator shows for the active 3D view: its
/// `SectionPlane` and / or `SectionBox`, and whether the cut is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SectionState {
    /// The view's section plane (mm, model coordinates), if any.
    pub plane: Option<SectionPlane>,
    /// The view's section box (mm), if any, kept while it is off.
    pub section_box: Option<BoundingBox3>,
    /// Whether the section box limits the view (`View.section_box_active`).
    pub box_active: bool,
    /// `false` while the indicator's Hide is on.
    pub shown: bool,
}

/// One View tab: the view, its label and its short type label.
#[derive(Debug, Clone, PartialEq)]
pub struct ViewTab {
    /// The view element.
    pub view: ElementId,
    /// The view's name.
    pub label: String,
    /// "3D", "Plan" or "Section".
    pub kind: &'static str,
}

/// Why plan and section views have no perspective (ADR 0028 §4).
pub const ORTHOGRAPHIC_ONLY: &str = "Plan and section views are orthographic";

/// The app's orbit camera as a view camera (eye / target / up, mm).
pub fn camera_to_view(c: &OrbitCamera) -> ViewCamera {
    // Straight down / up: the up direction follows the yaw, as in
    // `OrbitCamera::view_proj`.
    let up = if c.roll.abs() > tol::ANGLE_TOL {
        c.axes().1.normalize().unwrap_or(UnitVec3::Z)
    } else if c.pitch.abs() > 1.54 {
        Vec3::new(-c.yaw.cos(), -c.yaw.sin(), 0.0)
            .normalize()
            .unwrap_or(UnitVec3::Y)
    } else {
        UnitVec3::Z
    };
    ViewCamera {
        eye: c.eye(),
        target: c.target,
        up,
        projection: if c.parallel {
            Projection::Parallel
        } else {
            Projection::Perspective
        },
        fov_y: Angle::from_rad(c.fov_y),
    }
}

/// A view camera as the app's orbit camera. Pitch is limited to ±1.55 rad
/// like orbiting; for a camera looking straight down the yaw comes from
/// the up direction.
pub fn camera_from_view(v: &ViewCamera) -> OrbitCamera {
    let d = v.eye - v.target;
    let distance = d.length().max(50.0);
    let pitch = (d.z / distance).clamp(-1.0, 1.0).asin();
    let horizontal = (d.x * d.x + d.y * d.y).sqrt();
    let yaw = if horizontal > tol::VERTEX_TOL {
        d.y.atan2(d.x)
    } else {
        let u = v.up.as_vec();
        (-u.y).atan2(-u.x)
    };
    let mut cam = OrbitCamera {
        target: v.target,
        yaw,
        pitch: pitch.clamp(-1.55, 1.55),
        distance,
        fov_y: v.fov_y.rad(),
        parallel: v.projection == Projection::Parallel,
        roll: 0.0,
    };
    if horizontal > tol::VERTEX_TOL {
        let roll = cam.roll_for_up(v.up.as_vec());
        if roll.abs() > tol::ANGLE_TOL {
            cam.roll = roll;
        }
    }
    cam
}

/// `true` if two cameras are the same within the tolerances (VERTEX_TOL on
/// points, ANGLE_TOL on directions and field of view).
pub fn same_camera(a: &ViewCamera, b: &ViewCamera) -> bool {
    a.eye.is_almost_equal(b.eye)
        && a.target.is_almost_equal(b.target)
        && (a.up.as_vec() - b.up.as_vec()).length() <= tol::ANGLE_TOL
        && a.projection == b.projection
        && tol::eq_angle(a.fov_y.rad(), b.fov_y.rad())
}

/// Display style from the app's three style switches (hidden line wins,
/// then wireframe, then X-ray).
pub fn style_of(xray: bool, wireframe: bool, hidden_line: bool) -> DisplayStyle {
    if hidden_line {
        DisplayStyle::HiddenLine
    } else if wireframe {
        DisplayStyle::Wireframe
    } else if xray {
        DisplayStyle::XRay
    } else {
        DisplayStyle::Shaded
    }
}

/// `base`, or `base 2`, `base 3`… : the first name no view has.
pub fn unique_view_name(doc: &Document, base: &str) -> String {
    let taken = |n: &str| doc.views().iter().any(|v| v.name.as_deref() == Some(n));
    if !taken(base) {
        return base.to_string();
    }
    (2..)
        .map(|i| format!("{base} {i}"))
        .find(|n| !taken(n))
        .unwrap_or_else(|| base.to_string())
}

/// Short label of a view type for the list.
fn type_label(t: &ViewType) -> &'static str {
    match t {
        ViewType::View3D { .. } => "3D",
        ViewType::PlanView { .. } => "Plan",
        ViewType::SectionView { .. } => "Section",
    }
}

impl FerroApp {
    /// Forget the active view (new / opened document): the next frame
    /// picks the document's first view, or the in-memory default.
    pub(crate) fn reset_views(&mut self) {
        self.views = ViewState::default();
        self.reset_view_control();
        self.apply_default_view_state();
    }

    /// Default view state (in-memory view): everything shown, shaded, no
    /// cut, last phase. The camera is kept.
    fn apply_default_view_state(&mut self) {
        self.hidden.clear();
        self.hidden_tags.clear();
        self.section = None;
        self.scene.xray = false;
        self.scene.wireframe = false;
        self.hidden_line = false;
        self.phasing.pick = None;
        self.phasing.filter = PhaseFilter::ShowAll;
    }

    /// Display style currently on screen.
    pub(crate) fn display_style(&self) -> DisplayStyle {
        style_of(self.scene.xray, self.scene.wireframe, self.hidden_line)
    }

    /// Once per frame: follow the active view element. Reloads the screen
    /// state when the view changed (camera only if the view's camera did).
    pub(crate) fn sync_view(&mut self) {
        let doc = self.session.doc();
        let is_view = |id: ElementId| doc.get(id).and_then(|e| e.as_view()).is_some();
        self.views.open.retain(|v| is_view(*v));
        let open = &self.views.open;
        let active = self.views.active.filter(|v| is_view(*v)).or_else(|| {
            if let Some(first) = open.first() {
                return Some(*first);
            }
            let views = doc.views();
            views
                .iter()
                .find(|e| matches!(e.as_view(), Some(v) if matches!(v.view_type, ViewType::View3D { .. })))
                .or(views.first())
                .map(|e| e.id)
        });
        if active != self.views.active {
            self.views.active = active;
            self.views.rename = None;
        }
        if let Some(id) = active {
            if !self.views.open.contains(&id) {
                self.views.open.push(id);
            }
        }
        let Some(id) = active else {
            if self.views.loaded.take().is_some() {
                // The last view went away (deleted, or its creation undone):
                // back to the in-memory default, which is perspective.
                self.apply_default_view_state();
                self.camera.parallel = false;
            }
            return;
        };
        let Some(e) = doc.get(id) else { return };
        let Some(mut v) = e.as_view().cloned() else {
            return;
        };
        if let Some((_, copy)) = self.views.temp.as_ref().filter(|(t, _)| *t == id) {
            let camera = v.camera;
            v = copy.clone();
            v.camera = camera;
        }
        if self.views.loaded.as_ref() == Some(&v) {
            return;
        }
        let cut = v.cut_plane(ferro_core::model::generate::level_elevation(
            doc, e.level_id,
        ));
        let same_cut = self.views.loaded.is_some() && cut == self.section;
        if !same_cut {
            self.views.section_hidden = false;
        }
        let camera_changed = self
            .views
            .loaded
            .as_ref()
            .is_none_or(|l| !same_camera(&l.camera, &v.camera));
        self.hidden = v.hidden_elements.iter().copied().collect();
        self.hidden_tags = v.hidden_tags.iter().cloned().collect();
        self.section = cut;
        let s = v.display_style;
        self.scene.xray = s == DisplayStyle::XRay;
        self.scene.wireframe = s == DisplayStyle::Wireframe;
        self.hidden_line = s == DisplayStyle::HiddenLine;
        self.phasing.pick = v.phase;
        self.phasing.filter = v.phase_filter;
        if camera_changed {
            self.camera = camera_from_view(&v.camera);
            if !matches!(v.view_type, ViewType::View3D { .. }) {
                self.camera.parallel = true;
            }
            // A saved camera (or an agent, undo) wins over the remembered one.
            if self.views.loaded.is_some() {
                self.views.cameras.remove(&id);
            }
        }
        self.views.loaded = Some(v);
    }

    /// Execute a view command without touching the selection; errors are
    /// shown in the status bar. Autosaves outside groups.
    pub(crate) fn exec_view(&mut self, cmd: AnyCommand) -> Option<Outcome> {
        if self.python.is_some() {
            self.hold_for_script(super::python::UserAction::ExecView(cmd));
            return None;
        }
        if self.proposal.is_some() {
            self.accept_proposal();
        }
        let name = cmd.name();
        let ctx = self.ctx();
        match self.session.execute(cmd, &ctx) {
            Ok(o) => {
                crate::report::record(format!("{name} ok"));
                self.autosave();
                Some(o)
            }
            Err(f) => {
                crate::report::record(format!(
                    "{name} failed {}",
                    f.iter()
                        .map(|x| x.code.as_str())
                        .collect::<Vec<_>>()
                        .join(",")
                ));
                self.say(super::failure_text(&f), true);
                None
            }
        }
    }

    /// Create a view of `kind` from what is on screen (camera, style, cut,
    /// hidden elements and tags, phase). Returns its id.
    fn create_view_from_screen(&mut self, kind: ViewTypeName, name: String) -> Option<ElementId> {
        let mut cmd = CreateView::view_3d(name, camera_to_view(&self.camera));
        cmd.view_type = kind;
        cmd.display_style = Some(self.display_style());
        cmd.phase = self.phasing.pick;
        cmd.phase_filter = Some(self.phasing.filter);
        match kind {
            ViewTypeName::View3D => cmd.section_plane = self.section.map(Box::new),
            ViewTypeName::SectionView => {
                cmd.section_plane = self.section.map(Box::new);
                cmd.camera = self.section.map(|p| Box::new(ViewCamera::section(&p)));
            }
            ViewTypeName::PlanView => {
                let (level, z) = self.level_info()?;
                cmd.level = Some(level);
                cmd.view_range = Some(Box::default());
                cmd.camera = Some(Box::new(ViewCamera::plan(
                    self.camera.target.x,
                    self.camera.target.y,
                    z,
                )));
                cmd.display_style = Some(DisplayStyle::HiddenLine);
            }
        }
        let opened = self
            .session
            .begin_group(super::history::create_view_label(kind), self.ctx());
        let made = self
            .exec_view(cmd.into())
            .and_then(|o| o.output["element"].as_u64())
            .map(ElementId);
        let ok = match made {
            Some(v) if !self.hidden.is_empty() || !self.hidden_tags.is_empty() => {
                let mut set = SetView::new(v);
                set.hide = self.hidden_elements_by_id();
                let mut tags: Vec<String> = self.hidden_tags.iter().cloned().collect();
                tags.sort();
                set.hidden_tags = Some(tags);
                self.exec_view(set.into()).is_some()
            }
            Some(_) => true,
            None => false,
        };
        if opened {
            if ok {
                self.session.end_group();
                self.autosave();
            } else {
                self.session.cancel_group();
            }
        }
        made.filter(|_| ok)
    }

    /// Hidden elements that still exist and can be hidden, sorted.
    fn hidden_elements_by_id(&self) -> Vec<ElementId> {
        let doc = self.session.doc();
        let mut ids: Vec<ElementId> = self
            .hidden
            .iter()
            .copied()
            .filter(|id| {
                doc.get(*id)
                    .is_some_and(|e| e.geometry().is_some() || e.as_level().is_some())
            })
            .collect();
        ids.sort();
        ids
    }

    /// Change the active view as one undo step. Without views, the
    /// in-memory default is first created as "3D View" in the same step.
    pub(crate) fn edit_view(&mut self, f: impl FnOnce(&mut SetView)) -> bool {
        if self.temporary_properties_on() {
            return self.edit_temporary_properties(f);
        }
        if let Some(v) = self.views.active {
            let mut cmd = SetView::new(v);
            f(&mut cmd);
            return self.exec_view(cmd.into()).is_some();
        }
        let opened = self.session.begin_group("set_view", self.ctx());
        let name = unique_view_name(self.session.doc(), "3D View");
        let ok = match self.create_view_from_screen(ViewTypeName::View3D, name) {
            Some(v) => {
                let mut cmd = SetView::new(v);
                f(&mut cmd);
                let ok = self.exec_view(cmd.into()).is_some();
                if ok {
                    self.views.active = Some(v);
                }
                ok
            }
            None => false,
        };
        if opened {
            if ok {
                self.session.end_group();
                self.autosave();
            } else {
                self.session.cancel_group();
            }
        }
        ok
    }

    /// Whether temporary view properties are on for the active view.
    pub(crate) fn temporary_properties_on(&self) -> bool {
        self.views
            .temp
            .as_ref()
            .is_some_and(|(v, _)| Some(*v) == self.views.active)
    }

    /// The temporary copy of view `id`'s state, while it is on.
    pub(crate) fn temporary_properties_of(&self, id: ElementId) -> Option<&View> {
        self.views
            .temp
            .as_ref()
            .filter(|(v, _)| *v == id)
            .map(|(_, c)| c)
    }

    /// Why temporary view properties cannot start now, if they cannot.
    pub(crate) fn temporary_properties_blocked(&self) -> Option<&'static str> {
        match self.active_view() {
            None => Some("Change a view setting first, so the view exists"),
            Some(_) => None,
        }
    }

    /// *Enable temporary view properties*: copy the active view's state;
    /// later view changes edit the copy only, with no undo step.
    pub(crate) fn enable_temporary_properties(&mut self) {
        let Some(id) = self.active_view() else { return };
        let Some(v) = self
            .session
            .doc()
            .get(id)
            .and_then(|e| e.as_view())
            .cloned()
        else {
            return;
        };
        self.views.temp = Some((id, v));
        crate::report::record("temporary view properties on".to_string());
    }

    /// *Restore view properties*: drop the copy; the view's own state is
    /// back on screen.
    pub(crate) fn restore_view_properties(&mut self) {
        if self.views.temp.take().is_some() {
            crate::report::record("temporary view properties restored".to_string());
        }
    }

    /// *Apply temporary properties to view*: one `set_view` with the
    /// differences, then leave the mode.
    pub(crate) fn apply_temporary_properties(&mut self) {
        let Some((id, copy)) = self.views.temp.clone() else {
            return;
        };
        let Some(base) = self
            .session
            .doc()
            .get(id)
            .and_then(|e| e.as_view())
            .cloned()
        else {
            self.views.temp = None;
            return;
        };
        match view_difference(id, &base, &copy) {
            Some(cmd) => {
                if self.exec_view(cmd.into()).is_some() {
                    self.views.temp = None;
                }
            }
            None => self.views.temp = None,
        }
    }

    /// Run `f`'s `set_view` on the temporary copy: on a scratch session of
    /// the document whose view first gets the copy's state, so the command
    /// validates as usual. The real document is not touched.
    fn edit_temporary_properties(&mut self, f: impl FnOnce(&mut SetView)) -> bool {
        let Some((id, copy)) = self.views.temp.clone() else {
            return false;
        };
        let doc = self.session.doc().clone();
        let Some(base) = doc.get(id).and_then(|e| e.as_view()).cloned() else {
            self.views.temp = None;
            return false;
        };
        let mut scratch =
            ferro_core::ops::Session::new(doc, Box::new(ferro_core::ops::SequentialIds::new(1)));
        let ctx = self.ctx();
        if let Some(seed) = view_difference(id, &base, &copy) {
            if let Err(f) = scratch.execute(seed.into(), &ctx) {
                self.say(super::failure_text(&f), true);
                return false;
            }
        }
        let mut cmd = SetView::new(id);
        f(&mut cmd);
        if let Err(f) = scratch.execute(cmd.into(), &ctx) {
            self.say(super::failure_text(&f), true);
            return false;
        }
        match scratch.doc().get(id).and_then(|e| e.as_view()) {
            Some(v) => {
                self.views.temp = Some((id, v.clone()));
                true
            }
            None => false,
        }
    }

    /// Set the display style of the active view.
    pub(crate) fn set_display_style(&mut self, s: DisplayStyle) {
        if s != self.display_style() {
            self.edit_view(|c| c.display_style = Some(s));
        }
    }

    /// Hide elements in the active view (only elements drawn in the model).
    pub(crate) fn hide_in_view(&mut self, ids: Vec<ElementId>) {
        let doc = self.session.doc();
        let mut ids: Vec<ElementId> = ids
            .into_iter()
            .filter(|id| {
                doc.get(*id)
                    .is_some_and(|e| e.geometry().is_some() || e.as_level().is_some())
            })
            .collect();
        ids.sort();
        if !ids.is_empty() {
            self.edit_view(|c| c.hide = ids);
        }
    }

    /// Show every element and category hidden in the active view.
    pub(crate) fn unhide_all_in_view(&mut self) {
        let cats = self.view_hidden_categories();
        if self.hidden.is_empty() && cats.is_empty() {
            return;
        }
        let elements = !self.hidden.is_empty();
        self.edit_view(|c| {
            c.unhide_all = elements;
            c.settings.unhide_categories = cats;
        });
    }

    /// Hide or show the elements with `tag` in the active view.
    pub(crate) fn set_tag_hidden(&mut self, tag: &str, hidden: bool) {
        let mut tags: Vec<String> = self.hidden_tags.iter().cloned().collect();
        tags.retain(|t| t != tag);
        if hidden {
            tags.push(tag.to_string());
        }
        tags.sort();
        self.edit_view(|c| c.hidden_tags = Some(tags));
    }

    /// Cut the active view with `p` (or remove its cut). 3D views take any
    /// plane; a section view's plane can move but not go; plan views cut
    /// at their view range.
    pub(crate) fn set_view_section(&mut self, p: Option<SectionPlane>) -> bool {
        let kind = self.views.loaded.as_ref().map(|v| v.view_type.clone());
        match (kind, p) {
            (Some(ViewType::PlanView { .. }), _) => {
                self.say(
                    "Plan views cut at their view range; use a 3D view for a free section",
                    true,
                );
                false
            }
            (Some(ViewType::SectionView { .. }), None) => {
                self.say("A section view always cuts; switch to a 3D view", true);
                false
            }
            _ => self.edit_view(|c| c.section_plane = Some(p.map(Box::new))),
        }
    }

    /// Set (or with `None` remove) the active 3D view's section box: one
    /// `set_view` step. Plan and section views have none.
    pub(crate) fn set_view_section_box(&mut self, b: Option<BoundingBox3>) -> bool {
        match self.views.loaded.as_ref().map(|v| &v.view_type) {
            Some(ViewType::PlanView { .. }) | Some(ViewType::SectionView { .. }) => {
                self.say("Only 3D views have a section box", true);
                false
            }
            _ => {
                let ok = self.edit_view(|c| {
                    if b.is_some() {
                        c.settings.section_box_active = Some(true);
                    }
                    c.section_box = Some(b.map(Box::new));
                });
                if ok {
                    self.views.section_hidden = false;
                }
                ok
            }
        }
    }

    /// The section indicator's state: `Some` while the active view is a 3D
    /// view (or the in-memory default) with a section plane or box.
    pub(crate) fn section_state(&self) -> Option<SectionState> {
        let (section_box, box_active) = match self.views.loaded.as_ref() {
            Some(v) => match v.view_type {
                ViewType::View3D { section_box, .. } => (section_box, v.section_box_active),
                _ => return None,
            },
            None => (None, true),
        };
        if self.section.is_none() && section_box.is_none() {
            return None;
        }
        Some(SectionState {
            plane: self.section,
            section_box,
            box_active,
            shown: !self.views.section_hidden,
        })
    }

    /// The section plane to draw: the view's cut, unless the section
    /// indicator's Hide is on in a 3D view.
    pub(crate) fn shown_section(&self) -> Option<SectionPlane> {
        match self.section_state() {
            Some(s) if !s.shown => None,
            _ => self.section,
        }
    }

    /// Hide or show the active 3D view's cut without changing the view
    /// (app state, no undo step).
    pub(crate) fn set_section_shown(&mut self, shown: bool) {
        if self.section_state().is_some() {
            self.views.section_hidden = !shown;
        }
    }

    /// The active 3D view's stored section box while it is turned off
    /// (`section_box_active` false); turning it on again restores it.
    pub(crate) fn parked_section_box(&self) -> Option<BoundingBox3> {
        match self.views.loaded.as_ref() {
            Some(v) if !v.section_box_active => match v.view_type {
                ViewType::View3D { section_box, .. } => section_box,
                _ => None,
            },
            _ => None,
        }
    }

    /// Remove the active 3D view's section plane and section box: one
    /// `set_view` step. Returns `false` when there was nothing to clear or
    /// the command failed.
    pub(crate) fn clear_section(&mut self) -> bool {
        let Some(s) = self.section_state() else {
            return false;
        };
        let ok = self.edit_view(|c| {
            if s.plane.is_some() {
                c.section_plane = Some(None);
            }
            if s.section_box.is_some() {
                c.section_box = Some(None);
            }
        });
        if ok {
            self.views.section_hidden = false;
            self.say("Section cleared (Undo restores it)", false);
        }
        ok
    }

    /// Show `phase` in the active view (`None` = the last phase).
    pub(crate) fn set_view_phase(&mut self, phase: Option<ElementId>) {
        if phase != self.phasing.pick {
            self.edit_view(|c| c.phase = Some(phase));
        }
    }

    /// Set the active view's phase filter (M5-23.8).
    pub(crate) fn set_view_phase_filter(&mut self, f: PhaseFilter) {
        if f != self.phasing.filter {
            self.edit_view(|c| c.phase_filter = Some(f));
        }
    }

    /// Why the active view's projection cannot change, if it cannot.
    pub(crate) fn projection_locked(&self) -> Option<&'static str> {
        match self.active_view_type() {
            None | Some(ViewType::View3D { .. }) => None,
            Some(_) => Some(ORTHOGRAPHIC_ONLY),
        }
    }

    /// *Perspective* / *Orthographic*: the active view's `camera.projection`
    /// in one `set_view` (one undo step). The target and the visible
    /// height at it stay, so the model does not jump. `false` when refused.
    pub(crate) fn set_projection(&mut self, orthographic: bool) -> bool {
        if orthographic == self.camera.parallel {
            return true;
        }
        if let Some(why) = self.projection_locked() {
            self.say(why, true);
            return false;
        }
        let mut cam = self.camera.clone();
        cam.parallel = orthographic;
        let vc = camera_to_view(&cam);
        if !self.edit_view(|c| c.camera = Some(Box::new(vc))) {
            return false;
        }
        self.camera = cam;
        if let Some(v) = self.views.active {
            self.views.cameras.remove(&v);
        }
        true
    }

    /// Write the camera into the active view (Save camera). One undo step.
    pub(crate) fn save_view_camera(&mut self) {
        let cam = camera_to_view(&self.camera);
        if let Err(m) = cam.validate() {
            self.say(m, true);
            return;
        }
        if self.edit_view(|c| c.camera = Some(Box::new(cam))) {
            if let Some(v) = self.views.active {
                self.views.cameras.remove(&v);
            }
            self.say("Camera saved in the view", false);
        }
    }

    /// The camera moved since the active view was loaded.
    fn camera_moved(&self) -> bool {
        match (&self.views.loaded, self.views.active) {
            (Some(v), Some(_)) => !same_camera(&v.camera, &camera_to_view(&self.camera)),
            _ => false,
        }
    }

    /// Make `id` the active view. The view left keeps the camera the user
    /// left it with in app state (no undo step, nothing written: only
    /// *Save camera* writes the camera); coming back restores it.
    fn switch_view(&mut self, id: ElementId) {
        if Some(id) == self.views.active {
            return;
        }
        if let Some(old) = self.views.active {
            if self.camera_moved() {
                self.views.cameras.insert(old, camera_to_view(&self.camera));
            } else {
                self.views.cameras.remove(&old);
            }
        }
        self.views.active = Some(id);
        self.views.loaded = None;
        self.views.rename = None;
        self.sync_view();
        if let Some(cam) = self.views.cameras.get(&id) {
            self.camera = camera_from_view(cam);
        }
    }

    /// The View tabs, in order (empty while only the in-memory default view exists).
    pub(crate) fn view_tabs(&self) -> Vec<ViewTab> {
        let doc = self.session.doc();
        self.views
            .open
            .iter()
            .filter_map(|id| {
                let e = doc.get(*id)?;
                Some(ViewTab {
                    view: *id,
                    label: e.label(),
                    kind: type_label(&e.as_view()?.view_type),
                })
            })
            .collect()
    }

    /// The active view element (`None` = the in-memory default 3D view).
    pub(crate) fn active_view(&self) -> Option<ElementId> {
        self.views.active
    }

    /// Name of the view on screen.
    pub(crate) fn active_view_label(&self) -> String {
        self.views
            .active
            .and_then(|id| self.session.doc().get(id))
            .map(|e| e.label())
            .unwrap_or_else(|| "3D View".into())
    }

    /// Show view `id` (a click on its View tab or in the Project Browser).
    pub(crate) fn activate_view(&mut self, id: ElementId) {
        self.switch_view(id);
    }

    /// Close the View tab of `id` (the last tab stays); the active one passes to a neighbour.
    pub(crate) fn close_view_tab(&mut self, id: ElementId) {
        let Some(i) = self.views.open.iter().position(|v| *v == id) else {
            return;
        };
        if self.views.open.len() < 2 {
            return;
        }
        if self.views.active == Some(id) {
            let open = &self.views.open;
            let next = open
                .get(i + 1)
                .or_else(|| i.checked_sub(1).and_then(|j| open.get(j)))
                .copied();
            if let Some(next) = next {
                self.switch_view(next);
            }
        }
        self.views.open.retain(|v| *v != id);
    }

    /// Create a 3D view from the screen (`create_view`), orthographic
    /// (Revit's default 3D view), and show it in a new View tab.
    pub(crate) fn new_3d_view(&mut self) {
        let name = unique_view_name(self.session.doc(), "3D View");
        let was = self.camera.parallel;
        self.camera.parallel = true;
        match self.create_view_from_screen(ViewTypeName::View3D, name) {
            Some(v) => self.switch_view(v),
            None => self.camera.parallel = was,
        }
    }

    /// Create a 3D view named `name` from the screen (View Cube *Save
    /// View*: projection kept) and show it.
    pub(crate) fn save_view_as(&mut self, name: String) {
        if let Some(v) = self.create_view_from_screen(ViewTypeName::View3D, name) {
            self.switch_view(v);
        }
    }

    /// Side panel section: the views of the project.
    pub(crate) fn views_ui(&mut self, ui: &mut egui::Ui) {
        let doc = self.session.doc();
        let rows: Vec<(ElementId, String, &'static str)> = doc
            .views()
            .iter()
            .filter_map(|e| Some((e.id, e.label(), type_label(&e.as_view()?.view_type))))
            .collect();
        if rows.is_empty() {
            crate::ui::panel::list_row(
                ui,
                "view_default",
                crate::ui::panel::ListRow {
                    badge: Some("3D"),
                    label: "3D View",
                    detail: Some("not saved"),
                    selected: true,
                    ..Default::default()
                },
                |_| {},
            )
            .on_hover_text(
                "Default 3D view (not saved). Changing the style, hiding or cutting saves it as a view.",
            );
        }
        let active = self.views.active;
        let mut switch = None;
        let mut delete = None;
        for (id, name, kind) in &rows {
            let r = crate::ui::panel::list_row(
                ui,
                ("view", *id),
                crate::ui::panel::ListRow {
                    badge: Some(kind),
                    label: name,
                    selected: active == Some(*id),
                    ..Default::default()
                },
                |ui| {
                    if crate::ui::panel::icon_button(ui, "Delete", "Delete this view").clicked() {
                        delete = Some(*id);
                    }
                },
            );
            if r.clicked() {
                switch = Some(*id);
            }
        }
        if let Some(id) = active {
            let current = rows
                .iter()
                .find(|r| r.0 == id)
                .map(|r| r.1.clone())
                .unwrap_or_default();
            let edit = match &mut self.views.rename {
                Some((v, s)) if *v == id => s,
                _ => {
                    self.views.rename = Some((id, current.clone()));
                    match &mut self.views.rename {
                        Some((_, s)) => s,
                        None => return,
                    }
                }
            };
            let mut commit = None;
            ui.add_space(crate::theme::spacing::GAP_Y);
            crate::ui::panel::table(ui, "view_name", |ui| {
                crate::ui::panel::label(ui, "View name");
                let r = ui.text_edit_singleline(edit);
                if r.lost_focus() && edit.trim() != current && !edit.trim().is_empty() {
                    commit = Some(edit.trim().to_string());
                }
                ui.end_row();
            });
            if let Some(name) = commit {
                self.views.rename = None;
                self.edit_view(|c| c.name = Some(name));
            }
        }
        crate::ui::panel::toolbar(ui, |ui| {
            if ui
                .button("New 3D")
                .on_hover_text("New 3D view from what is on screen")
                .clicked()
            {
                self.new_3d_view();
            }
            let level = self.level_info();
            if ui
                .add_enabled(level.is_some(), egui::Button::new("New plan"))
                .on_hover_text("Plan of the active level, cut 1200 mm above it")
                .on_disabled_hover_text("Pick an active level first")
                .clicked()
            {
                let lname = level
                    .and_then(|(l, _)| self.session.doc().get(l))
                    .map(|e| e.label())
                    .unwrap_or_default();
                let name = unique_view_name(self.session.doc(), &format!("Plan {lname}"));
                if let Some(v) = self.create_view_from_screen(ViewTypeName::PlanView, name) {
                    self.switch_view(v);
                }
            }
            let free_cut = self.section.is_some()
                && !matches!(
                    self.views.loaded.as_ref().map(|v| &v.view_type),
                    Some(ViewType::PlanView { .. })
                );
            if ui
                .add_enabled(free_cut, egui::Button::new("New section"))
                .on_hover_text("Section view from the current section plane")
                .on_disabled_hover_text("Cut the view with the Section tool first")
                .clicked()
            {
                let name = unique_view_name(self.session.doc(), "Section");
                if let Some(v) = self.create_view_from_screen(ViewTypeName::SectionView, name) {
                    self.switch_view(v);
                }
            }
            if ui
                .button("Save camera")
                .on_hover_text(
                    "Orbiting does not change the view; this stores the camera in it (undoable)",
                )
                .clicked()
            {
                self.save_view_camera();
            }
        });
        if let Some(id) = switch {
            self.switch_view(id);
        }
        if let Some(id) = delete {
            self.exec_view(DeleteView { view: id }.into());
        }
    }

    /// Properties rows of a view element.
    pub(crate) fn view_rows(&self, ui: &mut egui::Ui, v: &View) {
        ui.label("View type");
        ui.label(type_label(&v.view_type));
        ui.end_row();
        ui.label("Style");
        ui.label(v.display_style.label());
        ui.end_row();
        ui.label("Hidden");
        ui.label(format!(
            "{} element(s), {} tag(s)",
            v.hidden_elements.len(),
            v.hidden_tags.len()
        ));
        ui.end_row();
    }
}

/// The `set_view` that turns view `id`'s state `from` into `to` (camera,
/// name and design options excluded); `None` when nothing differs.
pub(crate) fn view_difference(id: ElementId, from: &View, to: &View) -> Option<SetView> {
    let mut c = SetView::new(id);
    let mut any = false;
    let mut set = |changed: bool| {
        any |= changed;
        changed
    };
    if set(from.display_style != to.display_style) {
        c.display_style = Some(to.display_style);
    }
    match (&from.view_type, &to.view_type) {
        (
            ViewType::View3D {
                section_plane: p0,
                section_box: b0,
            },
            ViewType::View3D {
                section_plane: p1,
                section_box: b1,
            },
        ) => {
            if set(p0 != p1) {
                c.section_plane = Some(p1.map(Box::new));
            }
            if set(b0 != b1) {
                c.section_box = Some(b1.map(Box::new));
            }
        }
        (ViewType::PlanView { view_range: r0 }, ViewType::PlanView { view_range: r1 }) => {
            if set(r0 != r1) {
                c.view_range = Some(Box::new(*r1));
            }
        }
        (
            ViewType::SectionView {
                section_plane: p0,
                depth: d0,
            },
            ViewType::SectionView {
                section_plane: p1,
                depth: d1,
            },
        ) => {
            if set(p0 != p1) {
                c.section_plane = Some(Some(Box::new(*p1)));
            }
            if set(d0 != d1) {
                c.depth = Some(*d1);
            }
        }
        _ => {}
    }
    c.hide = to
        .hidden_elements
        .iter()
        .filter(|e| !from.hidden_elements.contains(e))
        .copied()
        .collect();
    c.unhide = from
        .hidden_elements
        .iter()
        .filter(|e| !to.hidden_elements.contains(e))
        .copied()
        .collect();
    set(!c.hide.is_empty() || !c.unhide.is_empty());
    if set(from.hidden_tags != to.hidden_tags) {
        c.hidden_tags = Some(to.hidden_tags.clone());
    }
    if set(from.phase != to.phase) {
        c.phase = Some(to.phase);
    }
    if set(from.phase_filter != to.phase_filter) {
        c.phase_filter = Some(to.phase_filter);
    }
    let s = &mut c.settings;
    if set(from.scale != to.scale) {
        s.scale = Some(to.scale);
    }
    if set(from.detail_level != to.detail_level) {
        s.detail_level = Some(to.detail_level);
    }
    if set(from.crop_region != to.crop_region) {
        s.crop_region = Some(to.crop_region);
    }
    if set(from.crop_view != to.crop_view) {
        s.crop_view = Some(to.crop_view);
    }
    if set(from.show_crop_region != to.show_crop_region) {
        s.show_crop_region = Some(to.show_crop_region);
    }
    if set(from.section_box_active != to.section_box_active) {
        s.section_box_active = Some(to.section_box_active);
    }
    s.hide_categories = to
        .hidden_categories
        .iter()
        .filter(|k| !from.hidden_categories.contains(k))
        .copied()
        .collect();
    s.unhide_categories = from
        .hidden_categories
        .iter()
        .filter(|k| !to.hidden_categories.contains(k))
        .copied()
        .collect();
    set(!s.hide_categories.is_empty() || !s.unhide_categories.is_empty());
    if set(from.workset_visibility != to.workset_visibility) {
        s.workset_visibility = Some(to.workset_visibility.clone());
    }
    if set(from.worksharing_display != to.worksharing_display) {
        s.worksharing_display = Some(to.worksharing_display);
    }
    any.then_some(c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{ExecContext, SequentialIds};
    use ferro_core::{Point3, Session};
    use serde_json::json;

    #[test]
    fn the_view_difference_turns_the_view_into_the_temporary_copy() {
        let mut s = Session::new(
            Document::new("T"),
            Box::new(SequentialIds::new(1_764_000_000_000)),
        );
        let ctx = ExecContext::user();
        let cam = camera_to_view(&OrbitCamera::default());
        let Some(id) = s
            .execute(CreateView::view_3d("3D", cam).into(), &ctx)
            .ok()
            .and_then(|o| o.output["element"].as_u64())
            .map(ElementId)
        else {
            panic!("create_view");
        };
        let view = |s: &Session| s.doc().get(id).and_then(|e| e.as_view()).cloned();
        let Some(base) = view(&s) else { panic!("view") };
        assert!(view_difference(id, &base, &base).is_none(), "untouched");
        let mut copy = base.clone();
        copy.display_style = DisplayStyle::Wireframe;
        copy.phase_filter = PhaseFilter::ShowNew;
        copy.hidden_categories = vec![ferro_core::model::Category::Walls];
        copy.detail_level = ferro_core::model::DetailLevel::Fine;
        let Some(cmd) = view_difference(id, &base, &copy) else {
            panic!("a difference");
        };
        assert!(s.execute(cmd.into(), &ctx).is_ok());
        assert_eq!(view(&s), Some(copy.clone()), "one set_view makes the copy");
        let Some(back) = view_difference(id, &copy, &base) else {
            panic!("the way back");
        };
        assert!(s.execute(back.into(), &ctx).is_ok());
        assert_eq!(view(&s), Some(base));
    }

    #[test]
    fn camera_round_trips_through_the_view() {
        let c = OrbitCamera {
            target: Point3::new(1000.0, -2000.0, 500.0),
            yaw: 0.7,
            pitch: 0.4,
            distance: 12_000.0,
            fov_y: 0.9,
            parallel: true,
            roll: 0.0,
        };
        let v = camera_to_view(&c);
        v.validate().unwrap();
        let back = camera_from_view(&v);
        assert!(same_camera(&camera_to_view(&back), &v));
        assert!((back.yaw - 0.7).abs() < 1e-9 && (back.pitch - 0.4).abs() < 1e-9);
        assert!(back.parallel);
        // A rolled view (View Cube roll arrows) keeps its roll.
        let rolled = OrbitCamera {
            roll: std::f64::consts::FRAC_PI_2,
            ..c
        };
        let back = camera_from_view(&camera_to_view(&rolled));
        assert!((back.roll - rolled.roll).abs() < 1e-9, "{}", back.roll);
    }

    #[test]
    fn top_down_cameras_keep_their_up_direction() {
        // A plan camera (straight down, north up) becomes a top orbit view
        // whose screen-up is +Y.
        let plan = ViewCamera::plan(0.0, 0.0, 3000.0);
        let o = camera_from_view(&plan);
        assert!(
            (o.pitch - 1.55).abs() < 1e-12,
            "pitch limited like orbiting"
        );
        let v = camera_to_view(&o);
        assert!((v.up.as_vec() - Vec3::Y).length() < 1e-9, "{:?}", v.up);
        // Degenerate: a zero-distance view camera still gives a usable orbit.
        let mut z = plan;
        z.eye = z.target;
        assert!(camera_from_view(&z).distance >= 50.0);
    }

    #[test]
    fn styles_and_names() {
        assert_eq!(style_of(false, false, false), DisplayStyle::Shaded);
        assert_eq!(style_of(true, false, false), DisplayStyle::XRay);
        assert_eq!(style_of(true, true, false), DisplayStyle::Wireframe);
        assert_eq!(style_of(true, true, true), DisplayStyle::HiddenLine);
        let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
        assert_eq!(unique_view_name(s.doc(), "3D View"), "3D View");
        for n in ["3D View", "3D View 2"] {
            s.execute(
                AnyCommand::from_tool("create_view", &json!({"name": n, "view_type": "view_3d"}))
                    .unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        }
        assert_eq!(unique_view_name(s.doc(), "3D View"), "3D View 3");
    }

    #[test]
    fn camera_tolerance_edge() {
        let a = ViewCamera::default_3d();
        let mut b = a;
        b.eye.x += tol::VERTEX_TOL * 0.5;
        assert!(same_camera(&a, &b));
        b.eye.x += tol::VERTEX_TOL * 2.0;
        assert!(!same_camera(&a, &b));
    }
}
