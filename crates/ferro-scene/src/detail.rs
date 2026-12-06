//! Family instances drawn at a view's detail level (D-69, M7-7.12.15).
//!
//! An element's [`DrawRecord`] holds its stored geometry, which family
//! instances keep at `Fine`. For an instance whose family shows other forms
//! at `Coarse` or `Medium` ([`varies_by_detail`]), the scene keeps one more
//! mesh per level, built the first time a view asks for that level
//! ([`DisplayScene::prepare_detail`]) and kept until the element, its type
//! or its family changes.
//! Which level a view draws is view state: callers pass it to
//! [`DisplayScene::records_at`] and friends; switching levels never re-meshes
//! a level already built.

use crate::{edge_sets, localize, DisplayScene, DrawRecord};
use ferro_core::algo::{body_mesh, Kernel};
use ferro_core::model::family::{DetailLevel as FormLevel, FamilyCache};
use ferro_core::model::family_instance::{instance_body_at, varies_by_detail};
use ferro_core::model::family_type::family_of;
use ferro_core::model::view::DetailLevel;
use ferro_core::model::{Document, ElementId};
use ferro_core::{BoundingBox3, Point3, UnitVec3, Vec3};
use std::collections::BTreeMap;
use std::sync::Arc;

/// One instance's mesh at one detail level.
#[derive(Debug, Clone)]
struct Entry {
    /// `None`: the level did not regenerate; the stored geometry is drawn.
    mesh: Option<crate::MeshId>,
    offset: Vec3,
    bounds: Option<BoundingBox3>,
    revision: u64,
}

/// Meshes of family instances at the levels other than their stored one.
#[derive(Debug, Clone, Default)]
pub(crate) struct DetailStore {
    entries: BTreeMap<(ElementId, FormLevel), Entry>,
    /// Scene revision each level was last prepared at.
    prepared: BTreeMap<FormLevel, u64>,
    /// Family regeneration results, kept across frames (never saved).
    cache: Arc<FamilyCache>,
}

/// The family form level a view level draws.
fn form_level(level: DetailLevel) -> FormLevel {
    match level {
        DetailLevel::Coarse => FormLevel::Coarse,
        DetailLevel::Medium => FormLevel::Medium,
        DetailLevel::Fine => FormLevel::Fine,
    }
}

impl DisplayScene {
    /// Mesh the family instances a view at `level` draws differently from
    /// their stored (`Fine`) geometry, for the document last synced.
    /// Instances already meshed at `level` are kept; returns how many were
    /// meshed now. A body that does not regenerate or triangulate falls back
    /// to the stored geometry.
    pub fn prepare_detail(&mut self, level: DetailLevel, kernel: Option<&dyn Kernel>) -> usize {
        let lv = form_level(level);
        if lv == FormLevel::Fine || self.detail.prepared.get(&lv) == Some(&self.revision) {
            return 0;
        }
        let Some(doc) = self.doc.clone() else {
            return 0;
        };
        let rev = self.revision + 1;
        let mut built = 0;
        let ids: Vec<ElementId> = self.records.keys().copied().collect();
        for id in ids {
            // MEP fittings draw their levels through their MEP parts.
            if self.detail.entries.contains_key(&(id, lv))
                || self.records.get(&id).is_some_and(|r| r.mep.is_some())
            {
                continue;
            }
            let Some(e) = doc.get(id) else {
                continue;
            };
            if e.as_family_instance().is_none() || !varies_by_detail(&doc, e) {
                continue;
            }
            let (body, _issues) = instance_body_at(&doc, e, lv, kernel, &self.detail.cache);
            let meshed = body.and_then(|b| {
                let mesh = body_mesh(&b).ok()?;
                Some((mesh, edge_sets(&b)))
            });
            let entry = match meshed {
                Some((mesh, edges)) => {
                    let (local, offset) = localize(mesh, edges);
                    let bounds = local.bounds.map(|b| BoundingBox3 {
                        min: b.min + offset,
                        max: b.max + offset,
                    });
                    Entry {
                        mesh: Some(self.intern(local)),
                        offset,
                        bounds,
                        revision: rev,
                    }
                }
                None => Entry {
                    mesh: None,
                    offset: Vec3::ZERO,
                    bounds: None,
                    revision: rev,
                },
            };
            self.detail.entries.insert((id, lv), entry);
            built += 1;
        }
        if built > 0 {
            self.revision = rev;
        }
        self.detail.prepared.insert(lv, self.revision);
        built
    }

    /// Drop the element's meshes at every detail level (it changed or went).
    pub(crate) fn forget_detail(&mut self, id: ElementId) {
        let keys: Vec<(ElementId, FormLevel)> = self
            .detail
            .entries
            .range((id, FormLevel::Coarse)..=(id, FormLevel::Fine))
            .map(|(k, _)| *k)
            .collect();
        for k in keys {
            if let Some(m) = self.detail.entries.remove(&k).and_then(|e| e.mesh) {
                self.release(m);
            }
        }
    }

    /// Drop the level meshes of instances whose type or family element
    /// differs between the last synced document and `doc`: a type or family
    /// edit can change a `Coarse` or `Medium` form while the instance itself,
    /// regenerated at `Fine`, stays the same element. Returns `true` if any
    /// were dropped.
    pub(crate) fn forget_detail_of_changed_types(&mut self, doc: &Document) -> bool {
        let Some(prev) = self.doc.clone() else {
            return false;
        };
        let mut dropped = false;
        let mut ids: Vec<ElementId> = self.detail.entries.keys().map(|(id, _)| *id).collect();
        ids.dedup();
        for id in ids {
            let stale = match doc.get(id) {
                Some(e) => {
                    let inputs = [e.type_id, family_of(doc, e)];
                    inputs
                        .iter()
                        .any(|i| i.is_none_or(|i| !prev.same_element(doc, i)))
                }
                None => true,
            };
            if stale {
                self.forget_detail(id);
                dropped = true;
            }
        }
        dropped
    }

    /// `r` as a view at form level `lv` draws it.
    fn at_level(&self, r: &DrawRecord, lv: FormLevel) -> DrawRecord {
        match self.detail.entries.get(&(r.element, lv)) {
            Some(Entry {
                mesh: Some(mesh),
                offset,
                bounds,
                revision,
            }) => DrawRecord {
                mesh: *mesh,
                offset: *offset,
                bounds: *bounds,
                revision: r.revision.max(*revision),
                ..r.clone()
            },
            _ => r.clone(),
        }
    }

    /// Draw record of one element as a view at `level` draws it (after
    /// [`DisplayScene::prepare_detail`]); `None` if it has no geometry.
    pub fn record_at(&self, id: ElementId, level: DetailLevel) -> Option<DrawRecord> {
        let r = self.records.get(&id)?;
        Some(self.at_level(r, form_level(level)))
    }

    /// Draw records as a view at `level` draws them, in `ElementId` order.
    pub fn records_at(&self, level: DetailLevel) -> impl Iterator<Item = DrawRecord> + '_ {
        let lv = form_level(level);
        self.records.values().map(move |r| self.at_level(r, lv))
    }

    /// [`DisplayScene::section_segments`] of the meshes a view at `level`
    /// draws.
    pub fn section_segments_at(
        &self,
        level: DetailLevel,
        point: Point3,
        normal: UnitVec3,
        skip: impl Fn(ElementId) -> bool,
    ) -> Vec<(Point3, Point3)> {
        let lv = form_level(level);
        let mut out = Vec::new();
        for r in self.records.values() {
            if skip(r.element) {
                continue;
            }
            let r = self.at_level(r, lv);
            out.extend(self.record_section(&r, point, normal));
        }
        out
    }
}
