use super::{CommandError, DocumentChanged, Failure};
use crate::algo::{Kernel, KernelError};
use crate::math::{tol, Vec3};
use crate::model::bim::WallTop;
use crate::model::cut::CutCache;
use crate::model::generate;
use crate::model::{
    keys, Category, Document, Element, ElementBody, ElementId, ParamValue, Relationship,
    RelationshipKind, Uid, ViewType, EXTENT_LIMIT_MM,
};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Supplies new `Uid`s. The kernel never reads clocks or randomness itself
/// (D-19): the app passes a time/random-based source, tests a sequential one.
pub trait IdSource {
    fn next_uid(&mut self) -> Uid;
}

/// Deterministic ids: UUID v7 with a fixed timestamp and a counter.
#[derive(Debug, Clone)]
pub struct SequentialIds {
    pub unix_ms: u64,
    pub counter: u128,
}

impl SequentialIds {
    pub fn new(unix_ms: u64) -> Self {
        SequentialIds {
            unix_ms,
            counter: 0,
        }
    }
}

impl IdSource for SequentialIds {
    fn next_uid(&mut self) -> Uid {
        self.counter += 1;
        Uid::v7(self.unix_ms, self.counter)
    }
}

/// An atomic unit of change (§4.3). Commands mutate a working copy; `finish`
/// regenerates, validates and either yields the new version or the errors.
pub struct Transaction<'a> {
    name: String,
    base: Document,
    work: Document,
    ids: &'a mut dyn IdSource,
    kernel: Option<Arc<dyn Kernel>>,
    cut_cache: Option<Arc<CutCache>>,
    ownership: Option<Arc<dyn super::OwnershipCheck>>,
    warnings: Vec<Failure>,
}

/// A finished transaction: the new document, what changed, its warnings and
/// the uids committed offline as unconfirmed (ADR 0020 §3.6).
pub(crate) type Finished = (Document, DocumentChanged, Vec<Failure>, Vec<Uid>);

impl<'a> Transaction<'a> {
    pub fn new(name: impl Into<String>, base: &Document, ids: &'a mut dyn IdSource) -> Self {
        Transaction {
            name: name.into(),
            base: base.clone(),
            work: base.clone(),
            ids,
            kernel: None,
            cut_cache: None,
            ownership: None,
            warnings: Vec::new(),
        }
    }

    /// The same transaction with a geometry kernel (ADR 0007), injected like
    /// the id source: the session passes its own.
    pub fn with_kernel(mut self, kernel: Option<Arc<dyn Kernel>>) -> Self {
        self.kernel = kernel;
        self
    }

    /// The same transaction with an ownership check (ADR 0020 §3.4), asked
    /// at commit; without one everything is granted.
    pub fn with_ownership(mut self, check: Option<Arc<dyn super::OwnershipCheck>>) -> Self {
        self.ownership = check;
        self
    }

    /// The same transaction with a cache of cut results (M5-5.7), shared
    /// with the session: regeneration calls the kernel only for `cut` rows
    /// whose inputs changed. The committed document is the same with or
    /// without it.
    pub fn with_cut_cache(mut self, cache: Option<Arc<CutCache>>) -> Self {
        self.cut_cache = cache;
        self
    }

    /// The session's geometry kernel, for commands that need booleans.
    ///
    /// # Errors
    /// `ferro.kernel.unavailable` when the session has none (tests, minimal
    /// builds).
    pub fn kernel(&self) -> Result<&dyn Kernel, CommandError> {
        self.kernel
            .as_deref()
            .ok_or_else(|| CommandError::from(KernelError::unavailable()))
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// The working copy (reads see this transaction's own changes).
    pub fn doc(&self) -> &Document {
        &self.work
    }

    pub fn element(&self, id: ElementId) -> Result<&Element, CommandError> {
        self.work.get(id).ok_or_else(|| CommandError::not_found(id))
    }

    /// Create an element and return its id. A datum (`Category::is_datum`)
    /// is created pinned while the project's `auto_pin_datums` is on
    /// (ADR 0008 §4).
    pub fn create(
        &mut self,
        category: Category,
        name: Option<String>,
        level_id: Option<ElementId>,
        body: ElementBody,
    ) -> Result<ElementId, CommandError> {
        if let Some(l) = level_id {
            let lvl = self.element(l)?;
            if lvl.category != Category::Levels {
                return Err(CommandError::new(
                    "ferro.model.not_a_level",
                    format!("{l} is not a level"),
                )
                .on(l));
            }
        }
        let id = self.work.alloc_id();
        let uid = self.ids.next_uid();
        let pinned = category.is_datum() && self.work.project().settings.auto_pin_datums;
        self.work.put(Element {
            id,
            uid,
            category,
            name,
            type_id: None,
            level_id,
            host_id: None,
            design_option: None,
            phase_created: None,
            phase_demolished: None,
            params: BTreeMap::new(),
            body,
            pinned,
            workset: None,
        });
        Ok(id)
    }

    /// Duplicate an element with a new id and uid (Q-B7: copies get both).
    /// The copy is not pinned (as Revit), so it can be placed.
    pub fn duplicate(&mut self, id: ElementId) -> Result<ElementId, CommandError> {
        let mut e = self.element(id)?.clone();
        e.id = self.work.alloc_id();
        e.uid = self.ids.next_uid();
        e.pinned = false;
        e.workset = None;
        let new = e.id;
        self.work.put(e);
        Ok(new)
    }

    /// Move an element to another level (Revit Base Constraint / Level): its
    /// offsets are kept, so it moves by the difference in elevation.
    ///
    /// Fails with `ferro.model.not_found`, `ferro.model.not_a_level`, or
    /// `ferro.model.level_from_host` when the element takes its level from
    /// a host (a hosted railing, a wall foundation).
    pub fn set_level(&mut self, id: ElementId, level: ElementId) -> Result<(), CommandError> {
        let e = self.element(id)?;
        if let Some(h) = e.host_id {
            return Err(CommandError::new(
                "ferro.model.level_from_host",
                format!("{} takes its level from its host; move the host", e.label()),
            )
            .on(id)
            .on(h));
        }
        if self.element(level)?.as_level().is_none() {
            return Err(CommandError::new(
                "ferro.model.not_a_level",
                format!("{level} is not a level"),
            )
            .on(level));
        }
        self.modify(id, |e| {
            e.level_id = Some(level);
            Ok(())
        })
    }

    /// Modify an element in place.
    pub fn modify<R>(
        &mut self,
        id: ElementId,
        f: impl FnOnce(&mut Element) -> Result<R, CommandError>,
    ) -> Result<R, CommandError> {
        let mut e = self.element(id)?.clone();
        let r = f(&mut e)?;
        e.id = id; // identity is not editable
        self.work.put(e);
        Ok(r)
    }

    /// Add a relationship row (ADR 0004 §5) with a new uid; returns it.
    /// Fails with the codes of [`Relationship::validate`].
    pub fn add_relationship(
        &mut self,
        kind: RelationshipKind,
        elements: Vec<ElementId>,
        phase: Option<ElementId>,
    ) -> Result<Uid, CommandError> {
        let r = Relationship {
            uid: self.ids.next_uid(),
            kind,
            elements,
            phase,
            connectors: None,
        };
        self.put_relationship(r)
    }

    /// Add an MEP connection row (ADR 0019 §5): a `connect` row joining
    /// connector `ia` of `a` to connector `ib` of `b`. Fails with the codes
    /// of [`Relationship::validate`].
    pub fn add_connection(
        &mut self,
        a: ElementId,
        ia: u32,
        b: ElementId,
        ib: u32,
    ) -> Result<Uid, CommandError> {
        let r = Relationship {
            uid: self.ids.next_uid(),
            kind: RelationshipKind::Connect,
            elements: vec![a, b],
            phase: None,
            connectors: Some([ia, ib]),
        };
        if let Err((code, m)) = crate::model::mep::check_connection(&r, &self.work, true) {
            return Err(CommandError::new(code, m).on(a));
        }
        self.put_relationship(r)
    }

    /// Insert or replace a relationship row (same uid = replace) after
    /// validating it against the working document.
    pub fn put_relationship(&mut self, r: Relationship) -> Result<Uid, CommandError> {
        if let Err(e) = r.validate(&self.work) {
            let first = r.elements.first().copied();
            let mut err = CommandError::new(e.code, e.message);
            if let Some(id) = first {
                err = err.on(id);
            }
            return Err(err);
        }
        let uid = r.uid;
        self.work.put_relationship(r);
        Ok(uid)
    }

    /// Remove a relationship row. Fails with `ferro.model.missing_relationship`.
    pub fn remove_relationship(&mut self, uid: Uid) -> Result<Relationship, CommandError> {
        self.work.remove_relationship(uid).ok_or_else(|| {
            CommandError::new(
                "ferro.model.missing_relationship",
                format!("no relationship {uid}"),
            )
        })
    }

    /// Delete an element. Hosted elements (doors, windows) are deleted with
    /// their host, plan views with their level, view annotation with its
    /// view and annotation tags with their tagged element; dimension
    /// references to it become points (a `dimension_reference_lost`
    /// warning); the element leaves every
    /// view's hidden list (and a deleted phase every view's phase) silently;
    /// other references are cleared and reported as warnings.
    /// Deleting a type that is still used fails with `ferro.model.type_in_use`,
    /// a phase that is still used with `ferro.model.phase_in_use`.
    pub fn delete(&mut self, id: ElementId) -> Result<(), CommandError> {
        let target = self.element(id)?.clone();
        // A family type goes with its instances, a family with its types
        // (ADR 0013 §7.3, Revit delete type).
        let family_users: Vec<ElementId> = match &target.body {
            ElementBody::FamilyType(_) => self
                .work
                .elements()
                .filter(|e| e.type_id == Some(id) && e.as_family_instance().is_some())
                .map(|e| e.id)
                .collect(),
            ElementBody::Family(_) => crate::model::family_type::types_of(&self.work, id)
                .iter()
                .map(|e| e.id)
                .collect(),
            _ => Vec::new(),
        };
        for u in family_users {
            if self.work.contains(u) {
                self.delete(u)?;
            }
        }
        if target.is_definition() {
            if let Some(user) = self
                .work
                .elements()
                .find(|e| e.type_id == Some(id) && e.id != id)
            {
                return Err(CommandError::new(
                    "ferro.model.type_in_use",
                    format!("{} is used by {}", target.label(), user.label()),
                )
                .on(id));
            }
        }
        if target.as_phase().is_some() {
            if let Some(r) = self.work.relationships().find(|r| r.phase == Some(id)) {
                return Err(CommandError::new(
                    "ferro.model.phase_in_use",
                    format!(
                        "{} is used by the {} relationship {}",
                        target.label(),
                        r.kind.name(),
                        r.uid
                    ),
                )
                .on(id));
            }
            if let Some(user) = self.work.elements().find(|e| {
                e.id != id && (e.phase_created == Some(id) || e.phase_demolished == Some(id))
            }) {
                return Err(CommandError::new(
                    "ferro.model.phase_in_use",
                    format!(
                        "{} is used by {}; delete_phase with merge_into moves its elements to a neighbouring phase",
                        target.label(),
                        user.label()
                    ),
                )
                .on(id));
            }
        }
        // Hosted elements go with their host; plan views with their level
        // (Revit behaviour).
        let hosted: Vec<ElementId> = self
            .work
            .elements()
            .filter(|e| {
                e.host_id == Some(id)
                    || (e.level_id == Some(id)
                        && matches!(&e.body, ElementBody::View(v)
                            if matches!(v.view_type, ViewType::PlanView { .. })))
            })
            .map(|e| e.id)
            .chain(crate::model::text_note::view_annotation(&self.work, id))
            .chain(crate::model::annotation_tag::tags_of(&self.work, id))
            .collect();
        for h in hosted {
            if self.work.contains(h) {
                self.delete(h)?;
            }
        }
        self.work.remove(id);
        self.forget_in_views(id);
        super::mep_commands::forget_deleted(self, id)?;
        self.detach_dimensions(id);
        let elevation = target.as_level().map(|l| l.elevation.mm());
        for other in self.work.element_ids() {
            let e = self.work.get(other).expect("listed");
            let top_ref = matches!(&e.body, ElementBody::Wall(w)
                if matches!(w.top, WallTop::Level { level, .. } if level == id))
                || crate::model::stair::top_refers_to(&e.body, id)
                || crate::model::column::column_top_refers_to(&e.body, id);
            if e.level_id == Some(id) || top_ref {
                let mut e = e.clone();
                // Keep walls where they are: resolve heights before the
                // level reference goes away.
                if let (ElementBody::Wall(w), Some(top)) = (&e.body, elevation) {
                    let base =
                        generate::level_elevation(&self.work, e.level_id) + w.base_offset.mm();
                    let base = if e.level_id == Some(id) {
                        top + w.base_offset.mm()
                    } else {
                        base
                    };
                    let top_z = match &w.top {
                        WallTop::Level { level, offset } if *level == id => top + offset.mm(),
                        WallTop::Level { level, offset } => {
                            generate::level_elevation(&self.work, Some(*level)) + offset.mm()
                        }
                        WallTop::Unconnected { height } => base + height.mm(),
                    };
                    let mut w = w.clone();
                    if e.level_id == Some(id) {
                        w.base_offset = crate::math::Length::from_mm(base);
                    }
                    w.top = WallTop::Unconnected {
                        height: crate::math::Length::from_mm(top_z - base),
                    };
                    e.body = ElementBody::Wall(w);
                }
                if let Some(z) = elevation {
                    crate::model::column::release_level(&self.work, &mut e, id, z);
                    crate::model::foundation::release_level(&mut e, id, z);
                }
                if let (ElementBody::Floor(f), Some(z), true) =
                    (&mut e.body, elevation, e.level_id == Some(id))
                {
                    f.offset = crate::math::Length::from_mm(z + f.offset.mm());
                }
                if let Some(z) = elevation {
                    crate::model::stair::keep_in_place(&self.work, &mut e, id, z);
                }
                if e.level_id == Some(id) {
                    e.level_id = None;
                }
                self.warnings.push(Failure::warning(
                    "ferro.model.reference_cleared",
                    format!("{} lost its reference to deleted {id}", e.label()),
                    vec![other],
                ));
                self.work.put(e);
            }
        }
        Ok(())
    }

    /// Turn every dimension reference to deleted `id` into a point at its
    /// last position, with a `ferro.annotation.dimension_reference_lost`
    /// warning per dimension (ADR 0016 §5).
    fn detach_dimensions(&mut self, id: ElementId) {
        use crate::model::dimension::{detach, dimensions_referencing};
        for d in dimensions_referencing(&self.work, id) {
            let Some(mut e) = self.work.get(d).cloned() else {
                continue;
            };
            if let ElementBody::Dimension(dim) = &e.body {
                e.body = ElementBody::Dimension(detach(dim, id));
                self.warnings.push(Failure::warning(
                    "ferro.annotation.dimension_reference_lost",
                    format!(
                        "{} keeps the last position of deleted {id} as a point",
                        e.label()
                    ),
                    vec![d],
                ));
                self.work.put(e);
            }
        }
    }

    /// Step 2b of `finish`: dimensions re-read their element anchors
    /// (ADR 0016 §5). A reference that is lost in this transaction (or on a
    /// dimension this transaction made) keeps its last point and is
    /// reported as a `ferro.annotation.dimension_reference_lost` warning.
    /// Regenerate work planes from their hosts (ADR 0037 §4): a face host
    /// lost in this commit reports `ferro.reference.lost` (a warning).
    fn refresh_work_planes(&mut self) {
        use crate::model::work_plane::refresh;
        let ids: Vec<ElementId> = self
            .work
            .by_category(Category::WorkPlanes)
            .map(|e| e.id)
            .collect();
        for id in ids {
            let Some(mut e) = self.work.get(id).cloned() else {
                continue;
            };
            let ElementBody::WorkPlane(w) = &e.body else {
                continue;
            };
            let Some(r) = refresh(&self.work, w) else {
                continue;
            };
            if r.lost {
                let host = match r.work_plane.host {
                    crate::model::work_plane::WorkPlaneHost::Face(f) => vec![id, f.element],
                    _ => vec![id],
                };
                self.warnings.push(Failure::warning(
                    "ferro.reference.lost",
                    format!("{} lost its host face; it keeps its last plane", e.label()),
                    host,
                ));
            }
            e.body = ElementBody::WorkPlane(r.work_plane);
            self.work.put(e);
        }
    }

    fn refresh_dimensions(&mut self, pre: &DocumentChanged) {
        use crate::model::dimension::refresh;
        if self.work.by_category(Category::Dimensions).next().is_none() {
            return;
        }
        let (changed, lost) = refresh(&self.work);
        for (id, d) in changed {
            if let Some(mut e) = self.work.get(id).cloned() {
                e.body = ElementBody::Dimension(d);
                self.work.put(e);
            }
        }
        if lost.is_empty() {
            return;
        }
        let before = refresh(&self.base).1;
        for l in lost {
            let fresh = pre.added.contains(&l.dimension) || pre.modified.contains(&l.dimension);
            if fresh || !before.contains(&l) {
                self.warnings.push(Failure::warning(
                    "ferro.annotation.dimension_reference_lost",
                    format!(
                        "dimension {} lost its reference {} of {}; it keeps the last position",
                        l.dimension, l.anchor, l.element
                    ),
                    vec![l.dimension, l.element],
                ));
            }
        }
    }

    /// Remove a deleted element from every view: hidden lists, the
    /// reserved design-option list and the view phase (a view whose phase
    /// is deleted shows the last phase). No dangling references remain.
    fn forget_in_views(&mut self, id: ElementId) {
        let users: Vec<ElementId> = self
            .work
            .elements()
            .filter(|e| {
                e.as_view().is_some_and(|v| {
                    v.phase == Some(id)
                        || v.work_plane == Some(id)
                        || v.hides(id)
                        || v.design_options.contains(&id)
                        || v.workset_visibility.iter().any(|o| o.workset == id)
                })
            })
            .map(|e| e.id)
            .collect();
        for u in users {
            if let Some(mut e) = self.work.get(u).cloned() {
                if let ElementBody::View(v) = &mut e.body {
                    v.hidden_elements.retain(|h| *h != id);
                    v.design_options.retain(|h| *h != id);
                    v.workset_visibility.retain(|o| o.workset != id);
                    if v.phase == Some(id) {
                        v.phase = None;
                    }
                    if v.work_plane == Some(id) {
                        v.work_plane = None;
                    }
                }
                self.work.put(e);
            }
        }
    }

    /// Make the working copy equal to `doc` (same ids): elements and
    /// relationship rows missing from `doc` are removed, differing ones
    /// replaced, the project info copied. Used by commands that apply a change list
    /// (`accept_design_option`, `apply_changes`); `doc` is authoritative, so
    /// no reference is cleared and nothing cascades.
    pub(crate) fn replace_with(&mut self, doc: &Document) {
        for id in self.work.element_ids() {
            if !doc.contains(id) {
                self.work.remove(id);
            }
        }
        for e in doc.elements() {
            if self.work.get(e.id) != Some(e) {
                self.work.put(e.clone());
            }
        }
        if self.work.project() != doc.project() {
            *self.work.project_mut() = doc.project().clone();
        }
        let gone: Vec<crate::model::Uid> = self
            .work
            .relationships()
            .filter(|r| doc.relationship(r.uid).is_none())
            .map(|r| r.uid)
            .collect();
        for uid in gone {
            self.work.remove_relationship(uid);
        }
        for r in doc.relationships() {
            if self.work.relationship(r.uid) != Some(r) {
                self.work.put_relationship(r.clone());
            }
        }
    }

    /// Step 0b of `finish` (ADR 0020 §2.3): in a workshared document every
    /// element that takes a user workset and has none goes to the default
    /// workset; elements that take a derived workset carry none. A
    /// reference to something that is not a workset fails with
    /// `ferro.model.invalid_workset`. Without worksets no element may have
    /// one.
    fn settle_worksets(&mut self) -> Result<(), CommandError> {
        use crate::model::workset::takes_user_workset;
        let default = self.work.default_workset();
        let mut fix: Vec<(ElementId, Option<ElementId>)> = Vec::new();
        for e in self.work.elements() {
            let wanted = match (takes_user_workset(e), e.workset, default) {
                (false, None, _) | (true, None, None) => continue,
                (false, Some(_), _) => None,
                (true, None, Some(d)) => Some(d),
                (true, Some(w), _) => {
                    if self.work.get(w).and_then(|x| x.as_workset()).is_none() {
                        return Err(CommandError::new(
                            "ferro.model.invalid_workset",
                            format!("{} names {w}, which is not a workset", e.label()),
                        )
                        .on(e.id));
                    }
                    continue;
                }
            };
            fix.push((e.id, wanted));
        }
        for (id, w) in fix {
            if let Some(mut e) = self.work.get(id).cloned() {
                e.workset = w;
                self.work.put(e);
            }
        }
        Ok(())
    }

    /// Step 0c of `finish` (ADR 0021 §3): a view shows only open design
    /// options, so an option deleted, accepted or archived in this
    /// transaction leaves every view's `design_options`.
    fn settle_view_options(&mut self) {
        use crate::model::design_option::OptionStatus;
        let open = |d: &Document, o: ElementId| {
            d.get(o)
                .and_then(|e| e.as_design_option())
                .is_some_and(|x| x.status == OptionStatus::Open)
        };
        let stale: Vec<ElementId> = self
            .work
            .by_category(Category::Views)
            .filter(|e| {
                e.as_view()
                    .is_some_and(|v| v.design_options.iter().any(|o| !open(&self.work, *o)))
            })
            .map(|e| e.id)
            .collect();
        for id in stale {
            if let Some(mut e) = self.work.get(id).cloned() {
                if let ElementBody::View(v) = &mut e.body {
                    let doc = &self.work;
                    v.design_options.retain(|o| open(doc, *o));
                }
                self.work.put(e);
            }
        }
    }

    pub fn warn(&mut self, f: Failure) {
        self.warnings.push(f);
    }

    pub fn project_name(&mut self, name: String) {
        self.work.project_mut().name = name;
    }

    /// Change the project settings (units, location, currency). The caller
    /// validates (`ops::project_commands`).
    pub fn project_settings(
        &mut self,
        f: impl FnOnce(&mut crate::model::project_settings::ProjectSettings),
    ) {
        f(&mut self.work.project_mut().settings);
    }

    /// Add or replace (by key) a project parameter definition, keeping the
    /// list sorted by key. The caller validates it (`SetParameterDefinition`).
    pub fn put_parameter_definition(&mut self, def: crate::model::ParameterDefinition) {
        let defs = &mut self.work.project_mut().parameter_definitions;
        match defs.binary_search_by(|d| d.key.as_str().cmp(&def.key)) {
            Ok(i) => defs[i] = def,
            Err(i) => defs.insert(i, def),
        }
    }

    /// Regenerate (§4.4), validate and produce the committed version.
    pub(crate) fn finish(mut self) -> Result<Finished, Vec<Failure>> {
        // 0. Pins (ADR 0008 §2), before regeneration so that only what the
        // commands did is judged: elements pinned when the transaction
        // began may not be moved or deleted, nor by an option layer.
        let mut errors = pin_failures(&self.base, &self.work);
        errors.extend(self.pinned_layer_failures());
        if !errors.is_empty() {
            return Err(errors);
        }
        if let Err(e) = self.settle_worksets() {
            return Err(vec![e.into_failure()]);
        }
        self.settle_view_options();

        // 1. Levels whose elevation changed move their dependent Forms.
        let mut level_moves: Vec<(ElementId, f64)> = Vec::new();
        for lvl in self.work.by_category(Category::Levels) {
            if let (Some(new), Some(old)) = (
                lvl.as_level(),
                self.base.get(lvl.id).and_then(|e| e.as_level()),
            ) {
                let d = new.elevation.mm() - old.elevation.mm();
                if d != 0.0 {
                    level_moves.push((lvl.id, d));
                }
            }
        }
        for (lvl, dz) in level_moves {
            let deps: Vec<ElementId> = self
                .work
                .elements()
                .filter(|e| e.level_id == Some(lvl))
                .map(|e| e.id)
                .collect();
            for d in deps {
                let mut e = self.work.get(d).expect("listed").clone();
                if let ElementBody::Form(f) = &mut e.body {
                    f.body
                        .transform(&crate::math::Transform::translation(Vec3::new(
                            0.0, 0.0, dz,
                        )));
                }
                self.work.put(e);
            }
        }

        // 1b. Drives (ADR 0014 §6.3): driven walls follow their model curve,
        // or lose the row when their curve was edited directly.
        let drive_errors = self.apply_drives();
        if !drive_errors.is_empty() {
            return Err(drive_errors);
        }

        // What the commands stored, before derived data is regenerated:
        // only this needs ownership (ADR 0020 §3.5).
        let touched_uids = self
            .ownership
            .is_some()
            .then(|| super::ownership::touched_uids(&self.base, &self.work));

        // 2. Derived BIM geometry (walls, floors, openings).
        let pre = DocumentChanged::between(&self.name, &self.base, &self.work);
        let bim_touched = pre
            .added
            .iter()
            .chain(&pre.modified)
            .filter_map(|id| self.work.get(*id))
            .chain(pre.deleted.iter().filter_map(|id| self.base.get(*id)))
            .any(generate::affects_bim);
        let touched: Vec<ElementId> = pre
            .added
            .iter()
            .chain(&pre.modified)
            .chain(&pre.deleted)
            .copied()
            .collect();
        let family_hosts_touched = crate::model::family_instance::hosts_any(&self.work, &touched);
        if bim_touched || family_hosts_touched || self.cuts_touched(&pre) {
            let regen = generate::regenerate_cached(
                &self.work,
                self.kernel.as_deref(),
                self.cut_cache.as_deref(),
            );
            for (id, body) in regen.updates {
                if let Some(e) = self.work.get(id) {
                    let mut e = e.clone();
                    generate::set_geometry(&mut e, body);
                    self.work.put(e);
                }
            }
            for (id, p) in regen.locations {
                if let Some(e) = self.work.get(id) {
                    let mut e = e.clone();
                    generate::set_instance_location(&mut e, p);
                    self.work.put(e);
                }
            }
            for (id, cut) in regen.cut_updates {
                if let Some(e) = self.work.get(id) {
                    let mut e = e.clone();
                    if let ElementBody::Form(f) = &mut e.body {
                        f.cut_body = cut;
                    }
                    self.work.put(e);
                }
            }
            // Cut problems never fail the transaction (M5-5.3).
            for issue in regen.cut_issues {
                self.warnings.push(Failure::warning(
                    issue.code,
                    issue.message,
                    vec![issue.element],
                ));
            }
            for issue in regen.issues {
                // A wall or opening placed in this very transaction that
                // does not fit is an error, not a warning.
                let fresh =
                    pre.added.contains(&issue.element) && !generate::stays_warning(issue.code);
                let f = if issue.is_error || fresh {
                    Failure::error(issue.code, issue.message, vec![issue.element])
                } else {
                    Failure::warning(issue.code, issue.message, vec![issue.element])
                };
                if f.severity == super::Severity::Error {
                    errors.push(f);
                } else {
                    self.warnings.push(f);
                }
            }
        }

        self.refresh_dimensions(&pre);
        self.refresh_work_planes();

        // 3. Computed parameters and validation of changed elements.
        let changed = DocumentChanged::between(&self.name, &self.base, &self.work);
        for id in changed.added.iter().chain(&changed.modified) {
            let Some(e) = self.work.get(*id) else {
                continue;
            };
            let mut e = e.clone();
            if let ElementBody::ModelCurve(m) = &e.body {
                if let Err(err) = m.validate() {
                    errors.push(Failure::error(err.code(), err.to_string(), vec![*id]));
                    continue;
                }
            }
            if let ElementBody::Form(f) = &e.body {
                if let Err(err) = f.body.validate() {
                    errors.push(Failure::error(err.code(), err.to_string(), vec![*id]));
                    continue;
                }
                // D-06 rule 3: no command may leave an edge shorter than
                // SHORT_CURVE_TOL (tiny circles, slivers from imprint or
                // offset, scaling down).
                let shortest = f
                    .body
                    .edges()
                    .map(|(_, a, b)| a.distance_to(b))
                    .reduce(f64::min);
                if shortest.is_some_and(|m| m + tol::PARAM_TOL < tol::SHORT_CURVE_TOL) {
                    errors.push(Failure::error(
                        "ferro.geom.short_curve",
                        "this would create an edge shorter than 0.5 mm",
                        vec![*id],
                    ));
                    continue;
                }
                if let Some(bb) = f.body.bounding_box() {
                    let far = [bb.min, bb.max].iter().any(|p| {
                        p.x.abs() > EXTENT_LIMIT_MM
                            || p.y.abs() > EXTENT_LIMIT_MM
                            || p.z.abs() > EXTENT_LIMIT_MM
                    });
                    if far {
                        errors.push(Failure::error(
                            "ferro.model.out_of_extent",
                            "geometry must stay within 10 km of the Internal Origin (D-05)",
                            vec![*id],
                        ));
                        continue;
                    }
                }
                // Quantities of what is built: the cut body when cut.
                let g = f.cut_body.as_ref().unwrap_or(&f.body);
                let area: f64 = g.face_ids().filter_map(|fid| g.face_area(fid).ok()).sum();
                e.params
                    .insert(keys::FORM_AREA.into(), ParamValue::Area(area));
                if g.is_closed() {
                    e.params
                        .insert(keys::FORM_VOLUME.into(), ParamValue::Volume(g.volume()));
                } else {
                    e.params.remove(keys::FORM_VOLUME);
                }
            }
            self.bim_params(&mut e);
            if let Some(bb) = e.bounding_box() {
                let far = [bb.min, bb.max].iter().any(|p| {
                    p.x.abs() > EXTENT_LIMIT_MM
                        || p.y.abs() > EXTENT_LIMIT_MM
                        || p.z.abs() > EXTENT_LIMIT_MM
                });
                if far && e.as_form().is_none() {
                    errors.push(Failure::error(
                        "ferro.model.out_of_extent",
                        "geometry must stay within 10 km of the Internal Origin (D-05)",
                        vec![*id],
                    ));
                    continue;
                }
            }
            if self.work.get(*id) != Some(&e) {
                self.work.put(e);
            }
        }

        if !errors.is_empty() {
            return Err(errors);
        }
        let unconfirmed = match (&self.ownership, &touched_uids) {
            (Some(check), Some(t)) if !t.is_empty() => check.check(t).map_err(|f| vec![f])?,
            _ => Vec::new(),
        };
        let changed = DocumentChanged::between(&self.name, &self.base, &self.work);
        self.warn_stale_layers(&changed);
        let rows_changed = !self.base.relationships().eq(self.work.relationships());
        if !changed.is_empty() || rows_changed || self.base.project() != self.work.project() {
            self.work.bump_version();
        }
        Ok((self.work, changed, self.warnings, unconfirmed))
    }

    /// `true` when this transaction can change a `cut` result (M5-5.3): a
    /// cut row was added, changed or removed, or an element linked by a cut
    /// row (cutter or target, before or after) was added, changed or
    /// deleted.
    fn cuts_touched(&self, pre: &DocumentChanged) -> bool {
        // `cut` and `join` rows (M5-5.2) both reshape at regeneration, and
        // MEP connections move curve ends (ADR 0019 §7.4).
        let is_cut = |r: &&Relationship| r.kind.shapes_geometry() || r.connectors.is_some();
        let rows: Vec<&Relationship> = self
            .base
            .relationships()
            .filter(is_cut)
            .chain(self.work.relationships().filter(is_cut))
            .collect();
        if rows.is_empty() {
            return false;
        }
        let row_changed = rows
            .iter()
            .any(|r| self.base.relationship(r.uid) != self.work.relationship(r.uid));
        row_changed
            || pre
                .added
                .iter()
                .chain(&pre.modified)
                .chain(&pre.deleted)
                .any(|id| rows.iter().any(|r| r.involves(*id)))
    }

    /// Step 0 of `finish`, for design options: an option layer this
    /// transaction changed may not move or remove an element pinned in the
    /// shared model (ADR 0008 §2); other overrides are allowed. What the option's old
    /// layer already did (before the element was pinned) is not reported
    /// again.
    fn pinned_layer_failures(&self) -> Vec<Failure> {
        use crate::model::change::apply;
        let mut out = Vec::new();
        for e in self.work.by_category(Category::DesignOptions) {
            let Some(new) = e.as_design_option() else {
                continue;
            };
            let old = self.base.get(e.id).and_then(|b| b.as_design_option());
            if new.changes.is_empty() || old.is_some_and(|o| o.changes == new.changes) {
                continue;
            }
            let Ok(seen) = apply(&self.work, &new.changes) else {
                continue; // an inapplicable layer is reported by its own check
            };
            let before: Vec<ElementId> = old
                .and_then(|o| apply(&self.base, &o.changes).ok())
                .map(|d| {
                    pin_failures(&self.base, &d)
                        .into_iter()
                        .flat_map(|f| f.elements.first().copied())
                        .collect()
                })
                .unwrap_or_default();
            for f in pin_failures(&self.work, &seen) {
                if f.elements.first().is_some_and(|p| before.contains(p)) {
                    continue;
                }
                let mut elements = f.elements.clone();
                elements.push(e.id);
                out.push(Failure::error(
                    "ferro.model.pinned",
                    format!(
                        "design option {} cannot hold this: {}",
                        e.label(),
                        f.message
                    ),
                    elements,
                ));
            }
        }
        out
    }

    /// Step 4 of `finish`: design-option layers (ADR 0006) that this
    /// transaction made inapplicable, e.g. by deleting a shared element an option overrides:
    /// reported as `ferro.model.option_layer_stale` warnings on the option,
    /// never dropped silently. Only layers that mention a changed element
    /// are checked, and only newly broken ones are reported.
    fn warn_stale_layers(&mut self, changed: &DocumentChanged) {
        use crate::model::design_option::{check_layer, OptionStatus};
        if !self.work.has_open_design_options() {
            return;
        }
        let touched: Vec<String> = changed
            .modified
            .iter()
            .filter_map(|id| self.work.get(*id))
            .chain(changed.deleted.iter().filter_map(|id| self.base.get(*id)))
            .filter(|e| e.category != Category::DesignOptions)
            .map(|e| e.uid.to_string())
            .collect();
        if touched.is_empty() {
            return;
        }
        let mut found = Vec::new();
        for e in self.work.by_category(Category::DesignOptions) {
            let Some(o) = e.as_design_option() else {
                continue;
            };
            if o.status != OptionStatus::Open || o.changes.is_empty() {
                continue;
            }
            let text = serde_json::to_string(&o.changes).unwrap_or_default();
            if !touched.iter().any(|u| text.contains(u.as_str())) {
                continue;
            }
            if let Err(err) = check_layer(&self.work, &o.changes) {
                if check_layer(&self.base, &o.changes).is_ok() {
                    found.push(Failure::warning(
                        "ferro.model.option_layer_stale",
                        format!(
                            "design option {} no longer applies: {}",
                            e.label(),
                            err.message
                        ),
                        vec![e.id],
                    ));
                }
            }
        }
        self.warnings.extend(found);
    }

    /// Computed dimensions of walls and floors, parametric or direct
    /// (ADR 0004 §1: quantities come from the solid for every category).
    /// Step 1b of `finish`: apply `model::model_curve::drive_updates`.
    /// A drive may not move a wall pinned when the transaction began
    /// (ADR 0008 §2): one `ferro.model.pinned` error each.
    fn apply_drives(&mut self) -> Vec<Failure> {
        use crate::model::model_curve::drive_updates;
        let u = drive_updates(&self.base, &self.work);
        let pinned: Vec<Failure> = u
            .walls
            .iter()
            .filter(|(w, _)| self.base.get(*w).is_some_and(|e| e.pinned))
            .map(|(w, _)| {
                Failure::error(
                    "ferro.model.pinned",
                    format!("{w} is pinned: unpin it before its model curve moves it"),
                    vec![*w],
                )
            })
            .collect();
        if !pinned.is_empty() {
            return pinned;
        }
        for (uid, driven) in u.removed {
            self.work.remove_relationship(uid);
            self.warnings.push(Failure::warning(
                "ferro.model.drive_removed",
                format!(
                    "{driven}'s curve was edited directly, so its model curve no longer drives it"
                ),
                vec![driven],
            ));
        }
        for (driven, curve) in u.walls {
            let Some(mut e) = self.work.get(driven).cloned() else {
                continue;
            };
            if let ElementBody::Wall(w) = &mut e.body {
                w.curve = curve;
            }
            // A curve the wall cannot be built on leaves it as it is.
            if let Some(i) = e
                .as_wall()
                .and_then(|w| generate::wall_curve_issue(&self.work, &e, w))
            {
                self.warnings.push(Failure::warning(
                    "ferro.model.drive_unsupported",
                    format!("{driven} keeps its last curve: {}", i.message),
                    vec![driven],
                ));
                continue;
            }
            self.work.put(e);
        }
        for (driven, why) in u.unsupported {
            self.warnings.push(Failure::warning(
                "ferro.model.drive_unsupported",
                format!("{driven} keeps its last curve: {why}"),
                vec![driven],
            ));
        }
        Vec::new()
    }

    fn bim_params(&self, e: &mut Element) {
        let snapshot = e.clone();
        let mut out: Vec<(&str, ParamValue)> = Vec::new();
        let mut set = |k: &'static str, v: ParamValue| out.push((k, v));
        let body_volume = |b: &crate::topo::Body| if b.is_closed() { b.volume() } else { 0.0 };
        let len = crate::math::Length::from_mm;
        match &snapshot.body {
            ElementBody::Wall(w) => {
                if let Ok(lay) = generate::wall_layout(&self.work, &snapshot, w) {
                    set(keys::LENGTH, ParamValue::Length(len(lay.length())));
                    set(keys::HEIGHT, ParamValue::Length(len(lay.height())));
                    set(keys::THICKNESS, ParamValue::Length(len(lay.thickness())));
                }
                set(keys::VOLUME, ParamValue::Volume(body_volume(&w.geometry)));
            }
            ElementBody::ModelCurve(m) => {
                set(keys::LENGTH, ParamValue::Length(len(m.length())));
            }
            ElementBody::Floor(f) => {
                let t = generate::floor_structure(&self.work, &snapshot).thickness();
                set(keys::THICKNESS, ParamValue::Length(len(t)));
                let v = body_volume(&f.geometry);
                set(keys::VOLUME, ParamValue::Volume(v));
                if t > 0.0 {
                    set(keys::AREA, ParamValue::Area(v / t));
                }
            }
            ElementBody::Roof(r) => {
                let t = crate::model::roof::roof_structure(&self.work, &snapshot).thickness();
                set(keys::THICKNESS, ParamValue::Length(len(t)));
                set(keys::VOLUME, ParamValue::Volume(body_volume(&r.geometry)));
                if let Some(bb) = r.geometry.bounding_box() {
                    set(keys::HEIGHT, ParamValue::Length(len(bb.max.z - bb.min.z)));
                }
            }
            ElementBody::Ceiling(c) => {
                let t = crate::model::ceiling::ceiling_structure(&self.work, &snapshot).thickness();
                set(keys::THICKNESS, ParamValue::Length(len(t)));
                let v = body_volume(&c.geometry);
                set(keys::VOLUME, ParamValue::Volume(v));
                if t > 0.0 {
                    set(keys::AREA, ParamValue::Area(v / t));
                }
            }
            ElementBody::Form(f) if snapshot.category != Category::Forms => {
                // Direct geometry classified as a building element (its
                // cut body when cut, M5-5.3).
                let b = f.cut_body.as_ref().unwrap_or(&f.body);
                if b.is_closed() {
                    set(keys::VOLUME, ParamValue::Volume(b.volume()));
                }
                if let Some(bb) = b.bounding_box() {
                    set(keys::HEIGHT, ParamValue::Length(len(bb.max.z - bb.min.z)));
                }
                let typed = match snapshot
                    .type_id
                    .and_then(|t| self.work.get(t))
                    .map(|t| &t.body)
                {
                    Some(ElementBody::WallType(t)) => Some(t.structure.thickness()),
                    Some(ElementBody::FloorType(t)) => Some(t.structure.thickness()),
                    _ => None,
                };
                if let Some(t) = typed {
                    set(keys::THICKNESS, ParamValue::Length(len(t)));
                }
                if snapshot.category == Category::Floors {
                    // Plan area: the faces looking up.
                    let up: f64 = b
                        .face_ids()
                        .filter(|fid| {
                            b.face_normal(*fid)
                                .is_ok_and(|n| n.as_vec().z > 1.0 - crate::math::tol::ANGLE_TOL)
                        })
                        .filter_map(|fid| b.face_area(fid).ok())
                        .sum();
                    set(keys::AREA, ParamValue::Area(up));
                }
            }
            ElementBody::Stair(_) | ElementBody::Railing(_) | ElementBody::Room(_) => {
                for (k, v) in crate::model::stair::circulation_params(&self.work, &snapshot) {
                    set(k, v);
                }
            }
            _ => {}
        }
        // Computed keys this element no longer has (e.g. a frozen wall's
        // length) are removed so nothing stale is reported.
        if snapshot.geometry_source() == Some(crate::model::GeometrySource::Direct) {
            for k in [
                keys::LENGTH,
                keys::HEIGHT,
                keys::THICKNESS,
                keys::AREA,
                keys::VOLUME,
            ] {
                if !out.iter().any(|(o, _)| *o == k) {
                    e.params.remove(k);
                }
            }
        }
        for (k, v) in out {
            e.params.insert(k.into(), v);
        }
    }
}

/// Elements pinned in `before` that `after` deletes or moves (ADR 0008 §2,
/// as Revit), one `ferro.model.pinned` error each with the pinned element
/// first (and the deleted host second when the pinned element went with
/// its host). Every other edit is allowed; see `Element::pin_moved`.
///
/// An element pinned when a transaction begins stays protected for the
/// whole transaction, even if the same transaction unpins it: unpinning
/// takes effect from the next transaction.
pub(crate) fn pin_failures(before: &Document, after: &Document) -> Vec<Failure> {
    let mut out = Vec::new();
    for e in before.elements().filter(|e| e.pinned) {
        if before.same_element(after, e.id) {
            continue;
        }
        match after.get(e.id) {
            None => {
                let host = e.host_id.filter(|h| !after.contains(*h));
                let (message, elements) = match host.and_then(|h| before.get(h)) {
                    Some(h) => (
                        format!(
                            "{} cannot be deleted: its hosted {} is pinned (unpin it first)",
                            h.label(),
                            e.label()
                        ),
                        vec![e.id, h.id],
                    ),
                    None => (
                        format!("{} is pinned: unpin it before deleting it", e.label()),
                        vec![e.id],
                    ),
                };
                out.push(Failure::error("ferro.model.pinned", message, elements));
            }
            Some(a) => {
                if e.pin_moved(a) {
                    out.push(Failure::error(
                        "ferro.model.pinned",
                        format!("{} is pinned: unpin it before moving it", e.label()),
                        vec![e.id],
                    ));
                }
            }
        }
    }
    out
}
