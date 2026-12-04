//! Drawing methods (ADR 0012 §2): the ways a tool gathers its picks,
//! cycled by Tab, and the shared engine that runs them: inferred draw
//! plane per pick, Planar mode, finish gestures, auto-close and typed
//! values. A method supplies only its picks, plane rules and `build`.

use super::{ToolCtx, ToolEvent, ToolKind, ToolOptions, ToolState};
use ferro_core::geom::Plane;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::{Document, ElementId};
use ferro_core::topo::FaceId;
use ferro_core::{AnyCommand, Point3, UnitVec3, Vec3};
pub use ferro_snap::draw_plane::PlaneRule;
use ferro_snap::draw_plane::{self, PlaneInput, PlaneSource};
use ferro_snap::level_infer::LevelRef;
use ferro_snap::vcb::{self, FieldValue, VcbValue};
use ferro_snap::{SnapKind, SnapResult};
use std::collections::BTreeMap;

/// What an element pick must hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickTarget {
    /// An edge of any element's geometry.
    Edges,
    /// A face of any element's geometry.
    Faces,
}

/// How many picks a method takes and what they must hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PickRule {
    /// Commits by itself at `n` picks.
    Fixed(usize),
    /// Open or closed chain; finishes on a finish gesture (§6).
    Chain { min: usize, region: bool },
    /// Element / face / edge picks; multi-pick, then finish.
    Elements(PickTarget),
}

/// One pick: the point and what it hit.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pick {
    pub point: Point3,
    pub kind: SnapKind,
    pub element: Option<ElementId>,
    pub face: Option<FaceId>,
    pub normal: Option<UnitVec3>,
    /// The connector index when the pick is an open MEP connector of
    /// `element` (ADR 0019 §12).
    pub connector: Option<u32>,
}

impl Pick {
    /// A typed point (`[x,y,z]`, `<dx,dy,dz>`, a length).
    pub fn at(point: Point3) -> Pick {
        Pick {
            point,
            kind: SnapKind::Endpoint,
            element: None,
            face: None,
            normal: None,
            connector: None,
        }
    }
}

/// Named fields typed in the value box (`h=3000`), the array count and a
/// text note's content. Kept across Tab (§7).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Fields {
    pub values: BTreeMap<String, FieldValue>,
    /// `*n`: copies.
    pub array: Option<u32>,
    /// Typed text that is not a value (text notes).
    pub text: Option<String>,
    /// Bold, italic and underline of the text note being typed.
    pub format: ferro_core::model::text_note::TextFormatOverride,
}

impl Fields {
    /// A length field, mm.
    pub fn length(&self, key: &str) -> Option<f64> {
        self.values.get(key).and_then(|v| v.length)
    }
    /// An angle field, radians (a bare number is read as degrees).
    pub fn angle(&self, key: &str) -> Option<f64> {
        self.values.get(key).and_then(|v| v.angle)
    }
    /// A count field.
    pub fn count(&self, key: &str) -> Option<u32> {
        self.values
            .get(key)
            .and_then(|v| v.number)
            .filter(|n| *n >= 0.0 && n.fract() == 0.0 && *n <= u32::MAX as f64)
            .map(|n| n as u32)
    }
}

/// What `build` sees.
pub struct MethodInput<'a> {
    pub doc: &'a Document,
    /// The picks; while previewing, the last one is the cursor.
    pub picks: &'a [Pick],
    /// The active level (id, elevation mm).
    pub level: Option<(ElementId, f64)>,
    pub opts: &'a ToolOptions,
    pub fields: &'a Fields,
    /// The Form being edited, if any (curves drawn in it are hosted by it).
    pub editing: Option<ElementId>,
    /// The active view element (`None`: the default 3D view).
    pub view: Option<ElementId>,
}

impl MethodInput<'_> {
    /// The pick points.
    pub fn points(&self) -> Vec<Point3> {
        self.picks.iter().map(|p| p.point).collect()
    }
    /// Every level, for level inference (§8).
    pub fn levels(&self) -> Vec<LevelRef> {
        levels(self.doc)
    }
}

/// Every level of `doc` with its elevation.
pub fn levels(doc: &Document) -> Vec<LevelRef> {
    doc.levels()
        .iter()
        .filter_map(|e| {
            Some(LevelRef {
                id: e.id,
                elevation: e.as_level()?.elevation.mm(),
            })
        })
        .collect()
}

/// The commands for the picks so far: `Ok(None)` while more picks are
/// needed, `Err` with the refusal shown in the preview.
pub type Build = fn(&MethodInput) -> Result<Option<Vec<AnyCommand>>, String>;

/// One way to gather picks for a tool, cycled by Tab (ADR 0012).
pub struct DrawingMethod {
    /// Stable key `<tool>.<method>`, e.g. `wall.length_height`.
    pub key: &'static str,
    /// Short label shown by the cursor and in the Options Bar.
    pub label: &'static str,
    /// How many picks and what they must hit.
    pub picks: PickRule,
    /// Plane rule per pick index; the last one repeats.
    pub plane: &'static [PlaneRule],
    /// What to do at each pick index; the last one repeats.
    pub prompts: &'static [&'static str],
    /// Command for the picks so far plus the cursor.
    pub build: Build,
}

impl DrawingMethod {
    /// The plane rule of pick `i`.
    pub fn plane_at(&self, i: usize) -> PlaneRule {
        self.plane
            .get(i)
            .or(self.plane.last())
            .copied()
            .unwrap_or(PlaneRule::Inferred)
    }
    /// The prompt for pick `i`.
    pub fn prompt_at(&self, i: usize) -> &'static str {
        self.prompts
            .get(i)
            .or(self.prompts.last())
            .copied()
            .unwrap_or("")
    }
    /// The longest prefix of `n` picks this method keeps on Tab (§7).
    fn keeps(&self, n: usize, from_elements: bool) -> usize {
        match self.picks {
            PickRule::Fixed(k) if !from_elements => n.min(k.saturating_sub(1)),
            PickRule::Chain { .. } if !from_elements => n,
            PickRule::Elements(_) if from_elements => n,
            _ => 0,
        }
    }
}

/// The method state of a running tool.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MethodRun {
    /// Index into the tool's methods.
    pub index: usize,
    pub picks: Vec<Pick>,
    /// Planar mode's fixed plane.
    pub planar: Option<Plane>,
    pub fields: Fields,
}

/// The snap kinds that give a point used as it is (§3).
fn is_point_snap(k: SnapKind) -> bool {
    k.is_point()
}

fn hits(target: PickTarget, ctx: &ToolCtx) -> Option<Pick> {
    let s = ctx.snap?;
    let e = s.element?;
    let ok = match target {
        PickTarget::Edges => matches!(
            s.kind,
            SnapKind::OnEdge | SnapKind::Midpoint | SnapKind::Endpoint
        ),
        PickTarget::Faces => s.face.is_some() && s.normal.is_some(),
    };
    ok.then_some(Pick {
        point: s.point,
        kind: s.kind,
        element: Some(e),
        face: s.face,
        normal: s.normal,
        connector: None,
    })
}

impl ToolState {
    /// A text note waits for its text: every point of its method is picked.
    pub fn awaits_text(&self) -> bool {
        self.kind == ToolKind::TextNote
            && matches!(self.method().map(|m| m.picks), Some(PickRule::Fixed(n)) if self.run.picks.len() == n)
    }

    /// Where the in-place editor of a waiting text note sits: the box's
    /// first corner, else the text point (the last pick).
    pub fn text_anchor(&self) -> Option<Point3> {
        if !self.awaits_text() {
            return None;
        }
        let first = self.method().is_some_and(|m| m.key == "text_note.box");
        let pick = if first {
            self.run.picks.first()
        } else {
            self.run.picks.last()
        };
        pick.map(|p| p.point)
    }

    /// The format (bold, italic, underline) of the text note being typed.
    pub fn note_format_mut(&mut self) -> &mut ferro_core::model::text_note::TextFormatOverride {
        &mut self.run.fields.format
    }

    /// Drop the text note being typed: its picks, text and format (Esc);
    /// the tool stays.
    pub fn cancel_note(&mut self) {
        self.cancel();
        self.run.fields.text = None;
        self.run.fields.format = Default::default();
    }

    /// The running drawing method, for tools that declare methods.
    pub fn method(&self) -> Option<&'static DrawingMethod> {
        self.kind.methods().get(self.run.index)
    }

    /// The method picks so far.
    pub fn picks(&self) -> &[Pick] {
        &self.run.picks
    }

    /// Planar mode's fixed plane, if on.
    pub fn planar(&self) -> Option<Plane> {
        self.run.planar
    }

    /// Start on method `index` (the last one used, from app settings).
    pub fn set_method(&mut self, index: usize) {
        let n = self.kind.methods().len();
        if n > 0 {
            self.switch_method(index % n);
        }
    }

    /// Tab / Shift+Tab: the next or previous method, keeping the picks
    /// the new method accepts (§7). Returns the new method's key.
    pub fn cycle_method(&mut self, back: bool) -> Option<&'static str> {
        let n = self.kind.methods().len();
        if n < 2 {
            return self.cycle_variant(back);
        }
        let i = if back {
            (self.run.index + n - 1) % n
        } else {
            (self.run.index + 1) % n
        };
        self.switch_method(i);
        self.method().map(|m| m.key)
    }

    fn switch_method(&mut self, i: usize) {
        let from_elements = matches!(self.method().map(|m| m.picks), Some(PickRule::Elements(_)));
        self.run.index = i;
        if let Some(m) = self.method() {
            let keep = m.keeps(self.run.picks.len(), from_elements);
            self.run.picks.truncate(keep);
        }
        self.refresh_planar();
    }

    fn refresh_planar(&mut self) {
        let region = matches!(
            self.method().map(|m| m.picks),
            Some(PickRule::Chain { region: true, .. })
        );
        let pts: Vec<Point3> = self.run.picks.iter().map(|p| p.point).collect();
        self.run.planar = if region {
            draw_plane::planar_plane(&pts)
        } else {
            None
        };
    }

    /// The cursor's snap, without a vertical axis inference while the
    /// method's rule for this pick is `Horizontal`: the next point lies
    /// on the horizontal through the last pick, so a point straight above
    /// or below it would collapse onto it (in a perspective Top view every
    /// cursor on the line through the view centre infers the Blue axis).
    fn usable_snap(&self, ctx: &ToolCtx) -> Option<SnapResult> {
        let m = self.method()?;
        let horizontal = m.plane_at(self.run.picks.len()) == PlaneRule::Horizontal;
        ctx.snap.filter(|s| match s.kind {
            SnapKind::OnAxis(a) if horizontal && !self.run.picks.is_empty() => {
                a.dir_in(ctx.frame.as_ref()).as_vec().z.abs() < 1.0 - 1e-9
            }
            _ => true,
        })
    }

    /// The draw plane of the next pick and the rule that gave it.
    pub fn draw_plane(&self, ctx: &ToolCtx) -> Option<(Plane, PlaneSource)> {
        let m = self.method()?;
        let pts: Vec<Point3> = self.run.picks.iter().map(|p| p.point).collect();
        let snap = self.usable_snap(ctx);
        let face = snap.and_then(|s| match (s.kind, s.normal) {
            (SnapKind::OnFace, Some(n)) => Some(Plane::from_origin_normal(s.point, n)),
            _ => None,
        });
        let axis = snap.and_then(|s| match s.kind {
            SnapKind::OnAxis(a) => Some(a.dir_in(ctx.frame.as_ref())),
            _ => None,
        });
        let level_z = ctx.level.map(|l| l.1).unwrap_or(0.0);
        let work_plane = match super::mep::work_z(self, level_z) {
            Some(z) => Plane::horizontal(z),
            None => super::work_plane::active(ctx.doc, self.view)
                .map_or(Plane::horizontal(level_z), |(_, p)| p),
        };
        Some(draw_plane::infer(&PlaneInput {
            planar: self.run.planar,
            shift_face: self
                .shift_face()
                .map(|f| Plane::from_origin_normal(f.origin, f.n)),
            rule: m.plane_at(pts.len()),
            work_plane,
            level_z,
            face,
            picks: &pts,
            axis,
            ray: ctx.ray,
        }))
    }

    /// The pick the cursor would make now.
    pub fn cursor_pick(&self, ctx: &ToolCtx) -> Option<Pick> {
        let m = self.method()?;
        if let PickRule::Elements(t) = m.picks {
            return hits(t, ctx);
        }
        if let Some(p) = super::mep::cursor_pick(self, ctx) {
            return Some(p);
        }
        let (plane, source) = self.draw_plane(ctx)?;
        let s = self.usable_snap(ctx);
        // An axis along the plane's normal projects onto the anchor itself
        // (a vertical axis on a level work plane): the cursor ray decides.
        let across = |s: &SnapResult| match s.kind {
            SnapKind::OnAxis(a) => {
                a.dir_in(ctx.frame.as_ref())
                    .as_vec()
                    .dot(plane.normal().as_vec())
                    .abs()
                    > 1.0 - 1e-9
            }
            _ => false,
        };
        let point = match s.filter(|s| is_point_snap(s.kind) && !(source.projects() && across(s))) {
            Some(s) if source.projects() => plane.project(s.point),
            Some(s) => s.point,
            None => draw_plane::ray_hit(&ctx.ray, &plane)
                .or_else(|| s.map(|s| plane.project(s.point)))?,
        };
        Some(Pick {
            point,
            kind: s.map(|s| s.kind).unwrap_or(SnapKind::Ground),
            element: s.and_then(|s| s.element),
            face: s.and_then(|s| s.face),
            normal: s.and_then(|s| s.normal),
            connector: None,
        })
    }

    fn input<'a>(&'a self, ctx: &'a ToolCtx, picks: &'a [Pick]) -> MethodInput<'a> {
        MethodInput {
            doc: ctx.doc,
            picks,
            level: ctx.level,
            opts: &self.opts,
            fields: &self.run.fields,
            editing: ctx.editing,
            view: self.view,
        }
    }

    /// The picks plus the cursor, as the preview sees them.
    fn with_cursor(&self, ctx: &ToolCtx) -> Vec<Pick> {
        let mut picks = self.run.picks.clone();
        let Some(m) = self.method() else {
            return picks;
        };
        let complete = matches!(m.picks, PickRule::Fixed(n) if picks.len() >= n);
        if matches!(m.picks, PickRule::Elements(_)) || complete {
            return picks;
        }
        if let Some(c) = self.cursor_pick(ctx) {
            if picks
                .last()
                .is_none_or(|l| l.point.distance_to(c.point) > VERTEX_TOL)
            {
                picks.push(c);
            }
        }
        picks
    }

    /// The method's preview: its commands for the picks plus the cursor,
    /// or the refusal text.
    pub fn method_preview(&self, ctx: &ToolCtx) -> Result<Option<Vec<AnyCommand>>, String> {
        let Some(m) = self.method() else {
            return Ok(None);
        };
        let picks = self.with_cursor(ctx);
        if picks.is_empty() {
            return Ok(None);
        }
        (m.build)(&self.input(ctx, &picks))
    }

    /// The method's commands for the committed picks alone (no cursor).
    /// Shown while the cursor makes the preview refuse, so a run typed
    /// past the cursor keeps its curves and fittings on screen.
    pub fn picks_preview(&self, ctx: &ToolCtx) -> Result<Option<Vec<AnyCommand>>, String> {
        match self.method() {
            Some(m) if !self.run.picks.is_empty() => (m.build)(&self.input(ctx, &self.run.picks)),
            _ => Ok(None),
        }
    }

    /// Why the preview cannot be committed, if it cannot.
    pub fn refusal(&self, ctx: &ToolCtx) -> Option<String> {
        self.method_preview(ctx).err()
    }

    /// Whether a finish gesture would commit now (the ✓ button shows).
    pub fn can_finish(&self) -> bool {
        match self.method().map(|m| m.picks) {
            Some(PickRule::Chain { min, .. }) => self.run.picks.len() >= min,
            Some(PickRule::Elements(_)) => !self.run.picks.is_empty(),
            _ => false,
        }
    }

    fn commit(&mut self, ctx: &ToolCtx) -> ToolEvent {
        let Some(m) = self.method() else {
            return ToolEvent::None;
        };
        let picks = self.run.picks.clone();
        let built = (m.build)(&self.input(ctx, &picks));
        if self.kind == ToolKind::WorkPlane && matches!(built, Ok(Some(_))) {
            if self.view.is_none() {
                self.work_plane_pending = super::work_plane::host(m.key, &self.input(ctx, &picks));
            }
            self.work_plane_set = true;
            self.run.picks.clear();
        }
        match built {
            Ok(Some(mut cmds)) if !cmds.is_empty() => {
                self.run.picks.clear();
                self.run.planar = None;
                self.run.fields.text = None;
                if cmds.len() == 1 {
                    cmds.pop().map(ToolEvent::Commit).unwrap_or(ToolEvent::None)
                } else {
                    ToolEvent::CommitAll(cmds)
                }
            }
            Ok(_) => ToolEvent::None,
            Err(e) => ToolEvent::Message(e),
        }
    }

    /// Finish gesture (✓, double-click, empty Enter, click on the first
    /// pick): commit the chain or the element picks. Regions auto-close.
    pub fn finish(&mut self, ctx: &ToolCtx) -> ToolEvent {
        if !self.can_finish() {
            return ToolEvent::None;
        }
        self.commit(ctx)
    }

    /// Start the run with `pick` already made (a run drawn on from a `+`
    /// glyph); nothing commits.
    pub fn seed_pick(&mut self, pick: Pick) {
        if self.method().is_some() && self.run.picks.is_empty() {
            self.run.picks.push(pick);
            self.refresh_planar();
        }
    }

    /// Add `pick`; a `Fixed` method commits at its count. A pick within
    /// `VERTEX_TOL` of the previous one is dropped.
    pub(super) fn add_pick(&mut self, ctx: &ToolCtx, pick: Pick) -> ToolEvent {
        let Some(m) = self.method() else {
            return ToolEvent::None;
        };
        if self
            .run
            .picks
            .last()
            .is_some_and(|l| l.point.distance_to(pick.point) <= VERTEX_TOL)
        {
            return ToolEvent::None;
        }
        self.run.picks.push(pick);
        self.refresh_planar();
        if let PickRule::Fixed(n) = m.picks {
            if self.run.picks.len() >= n {
                let ev = self.commit(ctx);
                if let ToolEvent::Message(_) = ev {
                    self.run.picks.pop();
                    self.refresh_planar();
                }
                return ev;
            }
        }
        ToolEvent::None
    }

    /// A click while a method runs.
    pub(super) fn method_click(&mut self, ctx: &ToolCtx) -> ToolEvent {
        let Some(m) = self.method() else {
            return ToolEvent::None;
        };
        if let PickRule::Elements(t) = m.picks {
            let Some(p) = hits(t, ctx) else {
                return ToolEvent::Message("Nothing to pick here for this method.".into());
            };
            let same = |q: &Pick| match t {
                PickTarget::Faces => q.element == p.element && q.face == p.face,
                PickTarget::Edges => q.point.distance_to(p.point) <= VERTEX_TOL,
            };
            match self.run.picks.iter().position(same) {
                Some(i) => {
                    self.run.picks.remove(i);
                }
                None => self.run.picks.push(p),
            }
            return ToolEvent::None;
        }
        if matches!(m.picks, PickRule::Chain { .. })
            && self.run.picks.len() >= 3
            && ctx.near_first_px.is_some_and(|d| d <= 10.0)
        {
            let first = self.run.picks[0];
            if !matches!(m.picks, PickRule::Chain { region: true, .. }) {
                self.run.picks.push(first);
            }
            return self.commit(ctx);
        }
        match self.cursor_pick(ctx) {
            Some(p) => self.add_pick(ctx, p),
            None => ToolEvent::None,
        }
    }

    /// Backspace: drop the last pick (Planar mode ends below 3 picks).
    pub(super) fn method_backspace(&mut self) {
        self.run.picks.pop();
        self.refresh_planar();
    }

    /// The draw plane's in-plane direction at `angle` from its u axis.
    fn plane_dir(&self, ctx: &ToolCtx, angle: f64) -> Option<Vec3> {
        let (plane, _) = self.draw_plane(ctx)?;
        Some(plane.x_axis().as_vec() * angle.cos() + plane.y_axis().as_vec() * angle.sin())
    }

    /// Fields typed in the value box but not entered (`*3 s=1200`, `w=1000`)
    /// when the viewport is clicked: they apply to that click, as if Enter
    /// had been pressed first. `true` when `text` was only fields (and was
    /// taken); a point, a length or a parse error leaves everything as is.
    pub fn take_typed_fields(&mut self, text: &str, ctx: &ToolCtx) -> bool {
        if !self.kind.has_methods() || text.trim().is_empty() {
            return false;
        }
        let units = &ctx.doc.project().settings.units;
        let length = |t: &str| crate::units::parse_length(units, t);
        let angle = |t: &str| crate::units::parse_angle(units, t);
        let Ok(values) = vcb::parse(
            text,
            &vcb::Units {
                length: &length,
                angle: &angle,
            },
        ) else {
            return false;
        };
        let fields_only = values
            .iter()
            .all(|v| matches!(v, VcbValue::Field { .. } | VcbValue::Array(_)));
        if values.is_empty() || !fields_only {
            return false;
        }
        for v in values {
            match v {
                VcbValue::Field { key, value } => {
                    self.run.fields.values.insert(key, value);
                }
                VcbValue::Array(n) => self.run.fields.array = Some(n),
                _ => {}
            }
        }
        true
    }

    /// Enter in the value box while a method runs (§5).
    pub(super) fn method_typed(&mut self, text: &str, ctx: &ToolCtx) -> Result<ToolEvent, String> {
        let text = match super::mep::pretyped(self, text, ctx)? {
            super::mep::Typed::Rest(t) => t,
            super::mep::Typed::Done(ev) => return Ok(*ev),
        };
        let text = text.as_str();
        let units = &ctx.doc.project().settings.units;
        let length = |t: &str| crate::units::parse_length(units, t);
        let angle = |t: &str| crate::units::parse_angle(units, t);
        let parsed = vcb::parse(
            text,
            &vcb::Units {
                length: &length,
                angle: &angle,
            },
        );
        let values = match parsed {
            Ok(v) => v,
            Err(e) => {
                let wants_text = self.kind == ToolKind::TextNote && !self.run.picks.is_empty();
                if wants_text {
                    self.run.fields.text = Some(text.trim().to_string());
                    return Ok(self.commit(ctx));
                }
                return Err(e);
            }
        };
        if values.is_empty() {
            return Ok(self.finish(ctx));
        }
        if self.kind == ToolKind::TextNote && !self.run.picks.is_empty() {
            self.run.fields.text = Some(text.trim().to_string());
            return Ok(self.commit(ctx));
        }
        if self.kind == ToolKind::Level {
            if let Some(ev) = super::elements::level_typed(self, ctx, &values)? {
                return Ok(ev);
            }
        }
        if self.kind == ToolKind::FamilyPlace {
            if let Some(ev) = super::family_place::typed(self, ctx.doc, &values) {
                return Ok(ev);
            }
        }
        if let Some(ev) = super::curves::typed(self, ctx, &values)? {
            return Ok(ev);
        }
        let mut ev = ToolEvent::None;
        for v in values {
            let last = self.run.picks.last().map(|p| p.point);
            let need_last = || last.ok_or_else(|| "click the first point first".to_string());
            let pick = match v {
                VcbValue::Field { key, value } => {
                    self.run.fields.values.insert(key, value);
                    None
                }
                VcbValue::Array(n) => {
                    self.run.fields.array = Some(n);
                    None
                }
                VcbValue::Segments(n) => {
                    self.run.fields.values.insert(
                        "segments".into(),
                        FieldValue {
                            number: Some(n as f64),
                            length: None,
                            angle: None,
                        },
                    );
                    None
                }
                VcbValue::Divide(_) => return Err("/n divides a Move copy".into()),
                VcbValue::Absolute(p) => Some(p),
                VcbValue::Relative(d) => Some(need_last()? + d),
                VcbValue::Length(l) => {
                    let a = need_last()?;
                    let c = self
                        .cursor_pick(ctx)
                        .ok_or("move the cursor to set a direction")?;
                    let d = (c.point - a)
                        .normalize()
                        .ok_or("move the cursor to set a direction")?;
                    Some(a + d * l)
                }
                VcbValue::Angle { length, angle } => {
                    let a = need_last()?;
                    let d = self.plane_dir(ctx, angle).ok_or("no draw plane yet")?;
                    let l = match length {
                        Some(l) => l,
                        None => self
                            .cursor_pick(ctx)
                            .map(|c| c.point.distance_to(a))
                            .filter(|l| *l > VERTEX_TOL)
                            .ok_or("type a length too, e.g. 3000<45")?,
                    };
                    Some(a + d * l)
                }
                VcbValue::Pair(x, y) => {
                    let a = need_last()?;
                    let key = self.method().map(|m| m.key).unwrap_or("");
                    let c = self.cursor_pick(ctx).map(|c| c.point).unwrap_or(a);
                    let sx = if c.x < a.x { -1.0 } else { 1.0 };
                    let sy = if c.y < a.y { -1.0 } else { 1.0 };
                    if key.ends_with(".rectangle") {
                        Some(Point3::new(a.x + sx * x, a.y + sy * y, a.z))
                    } else if key == "wall.length_height" && self.run.picks.len() == 1 {
                        let d = (Vec3::new(c.x - a.x, c.y - a.y, 0.0))
                            .normalize()
                            .map(|d| d.as_vec())
                            .unwrap_or(Vec3::X);
                        let end = a + d * x;
                        ev = self.add_pick(ctx, Pick::at(end));
                        Some(end + Vec3::Z * y)
                    } else {
                        return Err("this step takes one length".into());
                    }
                }
            };
            if let Some(p) = pick {
                ev = self.add_pick(ctx, Pick::at(p));
                if matches!(ev, ToolEvent::Message(_)) {
                    return Ok(ev);
                }
            }
        }
        Ok(ev)
    }

    /// The chain drawn so far and the rubber band to the cursor. None for
    /// an element-pick method: its picks are edges or faces, not a path
    /// (lines between the clicked points drew a shape that is not built).
    pub(super) fn method_rubber_band(&self, ctx: &ToolCtx) -> Vec<(Point3, Point3)> {
        if self.picks_elements() {
            return Vec::new();
        }
        let picks = self.with_cursor(ctx);
        let mut segs: Vec<(Point3, Point3)> =
            picks.windows(2).map(|w| (w[0].point, w[1].point)).collect();
        let region = matches!(
            self.method().map(|m| m.picks),
            Some(PickRule::Chain { region: true, .. })
        );
        if region && picks.len() >= 3 {
            segs.push((picks[picks.len() - 1].point, picks[0].point));
        }
        segs
    }

    /// Whether the running method picks edges or faces (`PickRule::Elements`).
    fn picks_elements(&self) -> bool {
        matches!(self.method().map(|m| m.picks), Some(PickRule::Elements(_)))
    }

    /// Distance from the last pick to the cursor (none for element picks).
    pub(super) fn method_measurement(&self, ctx: &ToolCtx) -> Option<f64> {
        if self.picks_elements() {
            return None;
        }
        let last = self.run.picks.last()?.point;
        Some(self.cursor_pick(ctx)?.point.distance_to(last))
    }

    /// The method's hint for the next pick, with its label.
    pub(super) fn method_hint(&self) -> String {
        let Some(m) = self.method() else {
            return String::new();
        };
        let n = self.kind.methods().len();
        let tab = if n > 1 {
            format!(" ({}/{n}, Tab: next method)", self.run.index + 1)
        } else {
            String::new()
        };
        let planar = if self.run.planar.is_some() {
            " · Planar"
        } else {
            ""
        };
        format!(
            "{}{tab}{planar}: {}",
            m.label,
            m.prompt_at(self.run.picks.len())
        )
    }
}
