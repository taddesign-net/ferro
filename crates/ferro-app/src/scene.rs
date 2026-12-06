//! Turns the display scene (`ferro-scene`) into GPU vertex lists.
//!
//! Meshes come from `ferro_scene::DisplayScene`, which re-meshes only the
//! elements that changed (D-24). This module keeps one vertex chunk per
//! element, rebuilt only when its draw record, its selection state or a
//! presentation style changes; the flat lists are the visible chunks
//! concatenated. Toggling hidden elements or the section plane never
//! re-meshes and never rebuilds chunks. Family instances are drawn at the
//! view's detail level (`SceneCache::detail`); a level the scene has built
//! once is never re-meshed.
//!
//! MEP curves and fittings (ADR 0019 §7.1, §8) draw their coarse part (a
//! single line in the element's colour) at the coarse detail level, and
//! their body with the insulation shell at medium, plus the lining at
//! fine. The shells are translucent and drawn after everything else. A
//! detail-level change rebuilds only MEP chunks and never re-meshes. Open
//! connectors get a cross glyph, built each frame by the viewport
//! ([`SceneCache::open_connector_lines`]) so it keeps a screen minimum.

use crate::render::Vertex;
use ferro_core::algo::{Kernel, Mesh};
use ferro_core::geom::Plane;
use ferro_core::model::view::DetailLevel;
use ferro_core::model::{Document, ElementId, PhaseStatus};
use ferro_core::topo::FaceId;
use ferro_core::{BoundingBox3, Point2, Point3, UnitVec3, Vec3};
use ferro_scene::symbolic::{SymbolicLines, SymbolicSegment, SymbolicView};
use ferro_scene::{DisplayScene, DrawRecord, EdgeKind, EdgeView, MeshId, PartMesh, SharedMesh};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

pub use ferro_scene::same_doc;

pub const EDGE: [f32; 4] = [0.08, 0.09, 0.11, 1.0];
pub const SELECT: [f32; 4] = [0.18, 0.45, 0.95, 1.0];
/// Thick outline of the element being edited, depth-tested like the model
/// (see [`wide_lines`]), so it does not show through what is in front.
pub const EMPHASIS_OUTLINE: [f32; 4] = [0.08, 0.31, 0.86, 1.0];
/// Width of the emphasis outline, screen points.
pub const EMPHASIS_OUTLINE_WIDTH: f32 = 2.5;
/// Share of the accent in the faces of a selected element and of the
/// element being edited (stronger, so it stands out from its type's other
/// instances).
const SELECT_TINT: f32 = 0.3;
const EMPHASIS_TINT: f32 = 0.55;
/// Section cut lines.
pub const CUT: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
/// Layer boundary lines inside a cut (medium and fine detail): lighter than
/// the cut outline.
pub const CUT_LAYER: [f32; 4] = [0.25, 0.25, 0.28, 0.8];
/// Demolished / temporary faces (translucent) and their dashed edges (M5-23).
pub const DEMOLISHED: [f32; 4] = [0.86, 0.32, 0.26, 0.35];
pub const DEMOLISHED_EDGE: [f32; 4] = [0.70, 0.12, 0.08, 1.0];
/// Existing elements: faces blended towards this grey, lighter edges.
pub const EXISTING_GREY: [f32; 4] = [0.72, 0.72, 0.72, 1.0];
pub const EXISTING_EDGE: [f32; 4] = [0.45, 0.46, 0.48, 1.0];
/// Voids (Forms that only cut, M5-5.3): faint translucent faces and dashed
/// edges, so they stay visible and selectable but read as "not built".
pub const VOID: [f32; 4] = [0.95, 0.62, 0.20, 0.15];
pub const VOID_EDGE: [f32; 4] = [0.80, 0.45, 0.10, 1.0];
/// Elements hidden in the view, drawn while Reveal Hidden Elements is on
/// (ADR 0021 §5): translucent magenta faces and magenta edges.
pub const REVEALED: [f32; 4] = [0.86, 0.12, 0.72, 0.45];
pub const REVEALED_EDGE: [f32; 4] = [0.75, 0.0, 0.62, 1.0];
/// Ghost opacity of shown elements while Reveal Hidden Elements is on.
pub const REVEAL_GHOST: f32 = 0.18;
/// Cross glyph on an open MEP connector (ADR 0019 §3).
pub const OPEN_CONNECTOR: [f32; 4] = [0.90, 0.45, 0.08, 1.0];
/// Smallest width of the open-connector cross on screen, points.
pub const OPEN_CONNECTOR_MIN_PT: f64 = 10.0;
/// Dash and gap of demolished edges, mm.
const DASH_MM: f64 = 120.0;
const GAP_MM: f64 = 80.0;
/// Dash and gap of soft and hidden edges, mm: finer, since they are
/// often the short facets of a curved surface.
const SOFT_DASH_MM: f64 = 40.0;
const SOFT_GAP_MM: f64 = 30.0;

/// What every chunk depends on besides its record: origin bits, X-ray,
/// wireframe, hidden line.
type StyleKey = (u64, bool, bool, bool);

/// The per-element view state a chunk is drawn for.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Flags {
    selected: bool,
    emphasis: bool,
    phase: Option<PhaseStatus>,
    void: bool,
    /// Ghost opacity bits (`f32::to_bits`), if ghosted.
    ghost: Option<u32>,
    revealed: bool,
    /// Display colour bits replacing the element's own, if any.
    tint: Option<[u32; 4]>,
}

impl Flags {
    /// Drawn translucent after the opaque elements.
    fn translucent(&self) -> bool {
        self.void
            || self.revealed
            || self.ghost.is_some()
            || matches!(
                self.phase,
                Some(PhaseStatus::Demolished | PhaseStatus::Temporary)
            )
    }
}

/// Vertices of one element, for one record revision and view state.
struct Chunk {
    revision: u64,
    flags: Flags,
    mesh: MeshId,
    tris: Vec<Vertex>,
    lines: Vec<Vertex>,
    /// Translucent shells (insulation, lining), drawn after everything.
    glass: Vec<Vertex>,
}

/// How an element is drawn at the view's detail level.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Look {
    /// No MEP parts: the body.
    Plain,
    /// MEP, coarse: the single line or fitting symbol.
    Coarse,
    /// MEP, medium: the body and the insulation.
    Medium,
    /// MEP, fine: the fine body (when medium draws a lighter one) and the
    /// lining.
    Fine,
}

/// What the flat lists were built for.
#[derive(PartialEq)]
struct ListKey {
    revision: u64,
    detail: DetailLevel,
    style: StyleKey,
    /// Selected elements tinted in the scene lists: the translucent ones
    /// (the others are drawn by the selection lists).
    selection: Vec<ElementId>,
    emphasis: Vec<ElementId>,
    hidden: Vec<ElementId>,
    phase: Vec<(ElementId, PhaseStatus)>,
    voids: Vec<ElementId>,
    ghost: Vec<(ElementId, u32)>,
    revealed: Vec<ElementId>,
    tint: Vec<(ElementId, [u32; 4])>,
}

/// What the cut lines depend on: scene revision, detail level, origin
/// bits, hidden elements, cut plane bits, layers in cut, then the symbolic
/// lines' revision, view bits and selected instances.
type CutKey = (
    u64,
    DetailLevel,
    u64,
    Vec<ElementId>,
    Vec<u64>,
    bool,
    (u64, Vec<u64>, Vec<ElementId>),
);

#[derive(Default)]
pub struct SceneCache {
    /// Derived scene: meshes, colours, instances.
    pub scene: DisplayScene,
    /// Chunks by element and look: an MEP element keeps a chunk per
    /// detail look it was drawn at, so switching back reuses it.
    chunks: HashMap<(ElementId, Look), Chunk>,
    /// Tinted chunks of the selected opaque elements, by element and look.
    selection_chunks: HashMap<(ElementId, Look), Chunk>,
    style: Option<StyleKey>,
    list_key: Option<ListKey>,
    /// What the selection lists were built for: the scene lists' version
    /// and the selected opaque elements.
    selection_key: Option<(u64, Vec<ElementId>)>,
    cut_key: Option<CutKey>,
    /// Bumped whenever `tris` / `lines` change (the renderer re-uploads).
    pub version: u64,
    /// The origin `tris`, `lines` and `cut` are camera-relative to (D-05),
    /// from the last `update`. The frame's view-projection must use the
    /// same origin, or the model is drawn offset.
    pub origin: Option<Point3>,
    pub tris: Vec<Vertex>,
    pub lines: Vec<Vertex>,
    /// Where the translucent faces (ghosted, void, demolished, revealed
    /// elements and MEP shells) start in `tris`: drawn after the selection
    /// so its tint shows through them.
    pub translucent_from: usize,
    /// Bumped whenever `selection_tris` / `selection_lines` change.
    pub selection_version: u64,
    /// The selected opaque elements again, tinted: drawn after `tris` and
    /// `lines` at the same positions, so a selection change never touches
    /// the scene lists.
    pub selection_tris: Vec<Vertex>,
    pub selection_lines: Vec<Vertex>,
    /// Selection chunks rebuilt by the last `update`.
    pub selection_rebuilt: usize,
    /// Translucent faces (X-ray style).
    pub xray: bool,
    /// Edges only (Wireframe style).
    pub wireframe: bool,
    /// Elements not drawn (hidden, or on a hidden Tag). View state only.
    pub hidden: HashSet<ElementId>,
    /// White faces (Hidden line style).
    pub hidden_line: bool,
    /// Section plane (point, normal of the side cut away). View state only.
    pub section: Option<(Point3, UnitVec3)>,
    /// Section box (Revit): only what is inside is drawn. View state only.
    pub section_box: Option<BoundingBox3>,
    /// Draw layer boundary lines in cuts (the view's detail level is medium
    /// or fine; coarse cuts show the outline only). View state only.
    pub layers_in_cut: bool,
    /// Where the section plane and box cut faces (drawn over everything else).
    pub cut: Vec<Vertex>,
    /// Chunks rebuilt by the last `update` (for tests and diagnostics).
    pub rebuilt: usize,
    /// Phase status of elements drawn differently in the view's phase
    /// (existing greyed, demolished / temporary red and dashed). View state.
    pub phase: HashMap<ElementId, PhaseStatus>,
    /// Voids, drawn translucent with dashed edges (M5-5.3). View state.
    pub voids: HashSet<ElementId>,
    /// Ghosted elements and their opacity (0..1): drawn translucent and
    /// desaturated, after opaque ones (Type editing, ADR 0010 §8). View state.
    pub ghost: HashMap<ElementId, f32>,
    /// Hidden elements drawn magenta while Reveal Hidden Elements is on
    /// (ADR 0021 §5). View state.
    pub revealed: HashSet<ElementId>,
    /// Display colours replacing elements' own (worksharing display
    /// *Worksets*, ADR 0020 §2.8). View state only.
    pub tint: HashMap<ElementId, [f32; 4]>,
    /// Closed worksets (per user, ADR 0020 §2.7): their elements are left
    /// out of every view and of picking. App state, set by the Worksets
    /// dialog.
    pub closed_worksets: HashSet<ElementId>,
    /// Glyph atlas key last sent to the renderer for scene text.
    pub text_atlas: Option<u64>,
    /// Open views (`None` = the default 3D view) showing their work plane
    /// grid (*Show Work Plane*, ADR 0037 §1). View state, not saved.
    pub show_work_plane: HashSet<Option<ElementId>>,
    /// Elements being edited: tinted more strongly than the selection (ADR 0010 §8).
    pub emphasis: HashSet<ElementId>,
    /// Placed symbolic lines of family instances (ADR 0013 amendment
    /// *symbolic lines*), synced by the viewport in plan and section views.
    pub symbolic: SymbolicLines,
    /// Where the active view draws symbolic lines; `None` in 3D. View state.
    pub symbolic_view: Option<SymbolicView>,
    /// The symbolic lines drawn by the last `update` (model mm), for picking.
    pub symbolic_segments: Vec<SymbolicSegment>,
    /// The view's detail level: family instances are drawn with the forms
    /// of this level. View state only.
    pub detail: DetailLevel,
    /// Kernel for regenerating family instances at other detail levels.
    pub kernel: Option<Arc<dyn Kernel>>,
}

fn sorted(set: &HashSet<ElementId>) -> Vec<ElementId> {
    let mut v: Vec<ElementId> = set.iter().copied().collect();
    v.sort();
    v
}

impl SceneCache {
    /// Bring the vertex lists up to date with `doc`, the selection and the
    /// view flags. Only changed elements are re-meshed (by the scene) and
    /// only their chunks, plus chunks whose selection changed, are rebuilt.
    pub fn update(&mut self, doc: &Document, origin: Point3, selection: &HashSet<ElementId>) {
        self.rebuilt = 0;
        self.origin = Some(origin);
        self.scene.sync(doc);
        self.scene
            .prepare_detail(self.detail, self.kernel.as_deref());
        let style: StyleKey = (
            origin.x.to_bits()
                ^ origin.y.to_bits().rotate_left(21)
                ^ origin.z.to_bits().rotate_left(42),
            self.xray,
            self.wireframe,
            self.hidden_line,
        );
        let hidden = sorted(&self.hidden);
        self.update_cut(origin, &style, &hidden, selection);
        let (translucent_sel, opaque_sel): (Vec<ElementId>, Vec<ElementId>) = sorted(selection)
            .into_iter()
            .filter(|e| !self.emphasis.contains(e))
            .partition(|e| self.flags(*e, false).translucent());

        let key = ListKey {
            revision: self.scene.revision(),
            detail: self.detail,
            style,
            selection: translucent_sel.clone(),
            emphasis: sorted(&self.emphasis),
            hidden,
            phase: {
                let mut v: Vec<(ElementId, PhaseStatus)> =
                    self.phase.iter().map(|(k, v)| (*k, *v)).collect();
                v.sort();
                v
            },
            voids: sorted(&self.voids),
            ghost: {
                let mut v: Vec<(ElementId, u32)> = self
                    .ghost
                    .iter()
                    .map(|(k, a)| (*k, a.clamp(0.0, 1.0).to_bits()))
                    .collect();
                v.sort();
                v
            },
            revealed: sorted(&self.revealed),
            tint: {
                let mut v: Vec<(ElementId, [u32; 4])> =
                    self.tint.iter().map(|(k, c)| (*k, bits(*c))).collect();
                v.sort();
                v
            },
        };
        if self.list_key.as_ref() != Some(&key) {
            self.update_lists(key, origin, &translucent_sel);
        }
        self.update_selection(origin, opaque_sel);
    }

    /// The view state `id` is drawn with in the scene lists.
    fn flags(&self, id: ElementId, selected: bool) -> Flags {
        let emphasis = self.emphasis.contains(&id);
        Flags {
            selected: selected || emphasis,
            emphasis,
            phase: self.phase.get(&id).copied(),
            void: self.voids.contains(&id),
            ghost: self.ghost.get(&id).map(|a| a.clamp(0.0, 1.0).to_bits()),
            revealed: self.revealed.contains(&id),
            tint: self.tint.get(&id).copied().map(bits),
        }
    }

    /// Rebuild the scene lists (`tris`, `lines`) for `key`; `selected` are
    /// the elements tinted in them.
    fn update_lists(&mut self, key: ListKey, origin: Point3, selected: &[ElementId]) {
        let style = key.style;
        if self.style != Some(style) {
            self.chunks.clear();
            self.selection_chunks.clear();
            self.style = Some(style);
        }
        let scene = &self.scene;
        // Drop chunks of removed elements and of changed records (a look not
        // shown now would otherwise keep an old chunk).
        self.chunks
            .retain(|(id, _), c| scene.record(*id).is_some_and(|r| r.revision == c.revision));
        self.tris.clear();
        self.lines.clear();
        let mut translucent = Vec::new();
        let mut shells = Vec::new();
        let view = (self.xray, self.wireframe, self.hidden_line);
        let detail = self.detail;
        for r in scene.records_at(detail) {
            let r = &r;
            let flags = self.flags(r.element, selected.binary_search(&r.element).is_ok());
            let look = look_of(r, detail);
            let key = (r.element, look);
            let fresh = self
                .chunks
                .get(&key)
                .is_some_and(|c| c.revision == r.revision && c.mesh == r.mesh && c.flags == flags);
            if !fresh {
                if let Some(c) = build_chunk(scene, r, look, flags, origin, view) {
                    self.chunks.insert(key, c);
                    self.rebuilt += 1;
                }
            }
            if self.hidden.contains(&r.element) {
                continue;
            }
            if self.chunks.get(&key).is_some_and(|c| !c.glass.is_empty()) {
                shells.push(key);
            }
            // Translucent (demolished) faces go last so opaque faces behind
            // them are already drawn when they blend.
            if flags.translucent() {
                translucent.push(key);
                continue;
            }
            if let Some(c) = self.chunks.get(&key) {
                self.tris.extend_from_slice(&c.tris);
                self.lines.extend_from_slice(&c.lines);
            }
        }
        self.translucent_from = self.tris.len();
        for key in &translucent {
            if let Some(c) = self.chunks.get(key) {
                self.tris.extend_from_slice(&c.tris);
                self.lines.extend_from_slice(&c.lines);
            }
        }
        for (id, look) in shells {
            if let Some(c) = self.chunks.get(&(id, look)) {
                self.tris.extend_from_slice(&c.glass);
            }
        }
        self.list_key = Some(key);
        self.version += 1;
    }

    /// Rebuild the selection lists for the selected opaque elements; the
    /// scene lists stay as they are.
    fn update_selection(&mut self, origin: Point3, selected: Vec<ElementId>) {
        self.selection_rebuilt = 0;
        let key = (self.version, selected);
        if self.selection_key.as_ref() == Some(&key) {
            return;
        }
        let scene = &self.scene;
        let view = (self.xray, self.wireframe, self.hidden_line);
        let detail = self.detail;
        let want: HashSet<ElementId> = key.1.iter().copied().collect();
        self.selection_chunks.retain(|(id, _), c| {
            want.contains(id)
                && scene
                    .record_at(*id, detail)
                    .is_some_and(|r| r.revision == c.revision && r.mesh == c.mesh)
        });
        self.selection_tris.clear();
        self.selection_lines.clear();
        for &id in &key.1 {
            if self.hidden.contains(&id) {
                continue;
            }
            let Some(r) = scene.record_at(id, detail) else {
                continue;
            };
            let r = &r;
            let flags = Flags {
                selected: true,
                phase: self.phase.get(&id).copied(),
                ..Flags::default()
            };
            let look = look_of(r, detail);
            let k = (id, look);
            let fresh = self
                .selection_chunks
                .get(&k)
                .is_some_and(|c| c.revision == r.revision && c.mesh == r.mesh && c.flags == flags);
            if !fresh {
                if let Some(mut c) = build_chunk(scene, r, look, flags, origin, view) {
                    // X-ray: the tint is opaque, so it covers the element's
                    // translucent face instead of blending over it.
                    if view.0 {
                        for v in &mut c.tris {
                            v.color[3] = 1.0;
                        }
                    }
                    self.selection_chunks.insert(k, c);
                    self.selection_rebuilt += 1;
                }
            }
            if let Some(c) = self.selection_chunks.get(&k) {
                self.selection_tris.extend_from_slice(&c.tris);
                self.selection_lines.extend_from_slice(&c.lines);
            }
        }
        self.selection_key = Some(key);
        self.selection_version += 1;
    }

    fn update_cut(
        &mut self,
        origin: Point3,
        style: &StyleKey,
        hidden: &[ElementId],
        selection: &HashSet<ElementId>,
    ) {
        let planes = cut_planes(self.section, self.section_box);
        let bits: Vec<u64> = planes
            .iter()
            .flat_map(|(p, n)| {
                let n = n.as_vec();
                [p.x, p.y, p.z, n.x, n.y, n.z]
            })
            .map(f64::to_bits)
            .collect();
        let symbolic = (
            self.symbolic.revision(),
            symbolic_view_bits(self.symbolic_view),
            self.symbolic_view
                .map_or_else(Vec::new, |_| sorted(selection)),
        );
        let key = (
            self.scene.revision(),
            self.detail,
            style.0,
            hidden.to_vec(),
            bits,
            self.layers_in_cut,
            symbolic,
        );
        if self.cut_key.as_ref() == Some(&key) {
            return;
        }
        self.cut.clear();
        let rel = |q: Point3| {
            let v = q - origin;
            [v.x as f32, v.y as f32, v.z as f32]
        };
        for (k, (p, n)) in planes.iter().enumerate() {
            for (a, b) in self
                .scene
                .section_segments_at(self.detail, *p, *n, |e| self.hidden.contains(&e))
            {
                // Keep the part inside every other cut (the box's other
                // faces, the plane).
                let others: Vec<(Point3, UnitVec3)> = planes
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != k)
                    .map(|(_, q)| *q)
                    .collect();
                if let Some((a, b)) = clip_to_kept(a, b, &others) {
                    self.cut.push(line_vertex(rel(a), CUT));
                    self.cut.push(line_vertex(rel(b), CUT));
                }
            }
            if self.layers_in_cut {
                let others: Vec<(Point3, UnitVec3)> = planes
                    .iter()
                    .enumerate()
                    .filter(|(j, _)| *j != k)
                    .map(|(_, q)| *q)
                    .collect();
                for (a, b) in self
                    .scene
                    .layer_segments(*p, *n, |e| self.hidden.contains(&e))
                {
                    if let Some((a, b)) = clip_to_kept(a, b, &others) {
                        self.cut.push(line_vertex(rel(a), CUT_LAYER));
                        self.cut.push(line_vertex(rel(b), CUT_LAYER));
                    }
                }
            }
        }
        self.symbolic_segments = match self.symbolic_view {
            Some(view) => self.symbolic.segments(&view, |e| self.hidden.contains(&e)),
            None => Vec::new(),
        };
        // Drawn over the instance's own projection (not depth tested).
        for s in &self.symbolic_segments {
            let c = if selection.contains(&s.element) {
                SELECT
            } else {
                EDGE
            };
            let pieces = if s.dashed {
                dashes(s.a, s.b, DASH_MM, GAP_MM)
            } else {
                vec![(s.a, s.b)]
            };
            for (a, b) in pieces {
                self.cut.push(line_vertex(rel(a), c));
                self.cut.push(line_vertex(rel(b), c));
            }
        }
        self.cut_key = Some(key);
    }

    /// Line vertices of the open-connector crosses for this frame, relative
    /// to `fc.origin`: as wide as each connector and at least
    /// [`OPEN_CONNECTOR_MIN_PT`] on screen; hidden elements skipped.
    pub fn open_connector_lines(&self, fc: &crate::camera::FrameCamera) -> Vec<Vertex> {
        let rel = |q: Point3| {
            let v = q - fc.origin;
            [v.x as f32, v.y as f32, v.z as f32]
        };
        let mut out = Vec::new();
        for o in self.scene.open_connectors() {
            if self.hidden.contains(&o.element) {
                continue;
            }
            let min = fc
                .mm_per_point(o.point)
                .map_or(0.0, |s| s * OPEN_CONNECTOR_MIN_PT);
            for [a, b] in ferro_scene::mep::open_connector_glyph(o, min) {
                out.push(line_vertex(rel(a), OPEN_CONNECTOR));
                out.push(line_vertex(rel(b), OPEN_CONNECTOR));
            }
        }
        out
    }

    /// The element's mesh in model coordinates (a copy; instanced meshes
    /// are stored once in local coordinates). Its stored geometry at every
    /// detail level, so face picks keep the document's face ids.
    pub fn mesh(&self, id: ElementId) -> Option<Mesh> {
        self.scene.world_mesh(id)
    }

    /// The element's draw record at the view's detail level and its local mesh.
    pub fn drawn_mesh(&self, id: ElementId) -> Option<(DrawRecord, &SharedMesh)> {
        let r = self.scene.record_at(id, self.detail)?;
        let m = self.scene.shared_mesh(r.mesh)?;
        Some((r, m))
    }
}

/// Segments (model mm) as screen-width bands of `width` points: two
/// triangles each, facing the eye and lifted towards it by a few points so
/// they win over the faces they lie on. Drawn with the overlay faces, they
/// are depth-tested: the model in front hides them. Camera-relative to
/// `fc.origin`. Zero-length segments and segments seen end-on are skipped.
pub fn wide_lines(
    segments: impl IntoIterator<Item = (Point3, Point3)>,
    fc: &crate::camera::FrameCamera,
    width: f32,
    color: [f32; 4],
) -> Vec<Vertex> {
    /// Lift towards the eye, in screen points of model length.
    const LIFT_PT: f64 = 3.0;
    /// Sine of the angle to the view below which a segment counts as seen
    /// end-on: above the error of the `f32` view-projection behind
    /// `toward_eye`.
    const END_ON_SIN: f64 = 1e-4;
    let rel = |p: Point3| {
        let v = p - fc.origin;
        [v.x as f32, v.y as f32, v.z as f32]
    };
    let half = f64::from(width.max(0.0)) * 0.5;
    let mut out = Vec::new();
    for (a, b) in segments {
        let mid = a + (b - a) * 0.5;
        let (Some(eye), Some(sa), Some(sb)) =
            (fc.toward_eye(mid), fc.mm_per_point(a), fc.mm_per_point(b))
        else {
            continue;
        };
        let d = b - a;
        let c = d.cross(eye.as_vec());
        if c.length() <= d.length() * END_ON_SIN {
            continue;
        }
        let Some(side) = c.normalize() else {
            continue;
        };
        let side = side.as_vec();
        let n = eye.as_vec();
        let la = n * (sa * LIFT_PT);
        let lb = n * (sb * LIFT_PT);
        let quad = [
            a + la - side * (sa * half),
            b + lb - side * (sb * half),
            b + lb + side * (sb * half),
            a + la + side * (sa * half),
        ];
        let normal = [n.x as f32, n.y as f32, n.z as f32];
        for i in [0, 1, 2, 0, 2, 3] {
            out.push(Vertex {
                pos: rel(quad[i]),
                normal,
                color,
            });
        }
    }
    out
}

/// How `r` is drawn at the view's detail level.
fn look_of(r: &DrawRecord, detail: DetailLevel) -> Look {
    match (r.mep, detail) {
        (None, _) => Look::Plain,
        (Some(_), DetailLevel::Coarse) => Look::Coarse,
        (Some(p), DetailLevel::Fine) if p.lining.is_some() || p.medium.is_some() => Look::Fine,
        (Some(_), _) => Look::Medium,
    }
}

/// The chunk of `r` in `look`: its body or MEP part plus the look's shells.
fn build_chunk(
    scene: &DisplayScene,
    r: &DrawRecord,
    look: Look,
    flags: Flags,
    origin: Point3,
    view: (bool, bool, bool),
) -> Option<Chunk> {
    let body = PartMesh {
        mesh: r.mesh,
        offset: r.offset,
    };
    let main = match (r.mep, look) {
        (Some(p), Look::Coarse) => p.coarse,
        (Some(p), Look::Medium) => p.medium.unwrap_or(body),
        _ => body,
    };
    let m = scene.shared_mesh(main.mesh)?;
    let mut c = chunk(
        r,
        (m, main.offset),
        flags,
        origin,
        view,
        look == Look::Coarse,
    );
    if let Some(p) = r.mep {
        let shells = match look {
            Look::Medium => vec![p.insulation],
            Look::Fine => vec![p.insulation, p.lining],
            _ => Vec::new(),
        };
        for (part, color) in shells.into_iter().flatten() {
            if let Some(m) = scene.shared_mesh(part.mesh) {
                shell(&mut c, m, part.offset, origin, color, view.1);
            }
        }
    }
    Some(c)
}

/// A colour's bits, for cache keys.
fn bits(c: [f32; 4]) -> [u32; 4] {
    c.map(f32::to_bits)
}

/// Vertices of one element: faces (unless wireframe) and visible edges,
/// camera-relative to `origin` (D-05).
fn chunk(
    r: &DrawRecord,
    (m, offset): (&SharedMesh, Vec3),
    flags: Flags,
    origin: Point3,
    (xray, wireframe, hidden_line): (bool, bool, bool),
    single_line: bool,
) -> Chunk {
    let Flags {
        selected,
        emphasis,
        phase,
        void,
        ghost,
        revealed,
        tint,
    } = flags;
    let ghost = ghost.map(f32::from_bits);
    // Local → camera-relative: add the part's offset, subtract the origin.
    let shift = offset - (origin - Point3::ORIGIN);
    let rel = |p: Point3| {
        let v = (p - Point3::ORIGIN) + shift;
        [v.x as f32, v.y as f32, v.z as f32]
    };
    let demolished = matches!(
        phase,
        Some(PhaseStatus::Demolished | PhaseStatus::Temporary)
    );
    let own = tint.map_or(r.color, |t| t.map(f32::from_bits));
    let c = match phase {
        _ if revealed => REVEALED,
        _ if void => VOID,
        _ if demolished => DEMOLISHED,
        Some(PhaseStatus::Existing) => {
            let g = EXISTING_GREY;
            let k = 0.25;
            [
                own[0] * k + g[0] * (1.0 - k),
                own[1] * k + g[1] * (1.0 - k),
                own[2] * k + g[2] * (1.0 - k),
                own[3],
            ]
        }
        _ => own,
    };
    let color = if selected {
        let k = if emphasis { EMPHASIS_TINT } else { SELECT_TINT };
        [
            c[0] * (1.0 - k) + k * SELECT[0],
            c[1] * (1.0 - k) + k * SELECT[1],
            c[2] * (1.0 - k) + k * SELECT[2],
            c[3],
        ]
    } else {
        c
    };
    let color = if hidden_line && !revealed {
        [1.0, 1.0, 1.0, 1.0]
    } else {
        color
    };
    let color = if xray {
        [color[0], color[1], color[2], 0.3]
    } else {
        color
    };
    // Ghosted: mostly grey (desaturated, lightened) at the given opacity.
    let color = match ghost {
        Some(a) => {
            let l = 0.299 * color[0] + 0.587 * color[1] + 0.114 * color[2];
            let g = l * 0.4 + 0.6 * 0.85;
            let k = 0.2;
            [
                color[0] * k + g * (1.0 - k),
                color[1] * k + g * (1.0 - k),
                color[2] * k + g * (1.0 - k),
                a,
            ]
        }
        None => color,
    };
    let mut tris = Vec::new();
    if !wireframe {
        let mesh = &m.mesh;
        tris.reserve(mesh.indices.len() * 3);
        for t in &mesh.indices {
            for &i in t {
                let (Some(p), Some(n)) =
                    (mesh.positions.get(i as usize), mesh.normals.get(i as usize))
                else {
                    continue;
                };
                tris.push(Vertex {
                    pos: rel(*p),
                    normal: [n.x as f32, n.y as f32, n.z as f32],
                    color,
                });
            }
        }
    }
    let edge = match (ghost, phase) {
        _ if revealed => REVEALED_EDGE,
        (Some(a), _) => [EDGE[0], EDGE[1], EDGE[2], (a * 1.5).min(1.0) * 0.6],
        _ if selected => SELECT,
        _ if void => VOID_EDGE,
        _ if demolished => DEMOLISHED_EDGE,
        (_, Some(PhaseStatus::Existing)) => EXISTING_EDGE,
        // A single line (coarse MEP) is drawn in the element's colour.
        _ if single_line && !hidden_line => [color[0], color[1], color[2], 1.0],
        _ => EDGE,
    };
    let mut lines = Vec::with_capacity(m.edges.len() * 2);
    for [a, b] in &m.edges {
        if demolished || void {
            for (p, q) in dashes(*a, *b, DASH_MM, GAP_MM) {
                lines.push(line_vertex(rel(p), edge));
                lines.push(line_vertex(rel(q), edge));
            }
        } else {
            lines.push(line_vertex(rel(*a), edge));
            lines.push(line_vertex(rel(*b), edge));
        }
    }
    // Soft and hidden edges (ADR 0030 amendment 4 §4): the edited element
    // shows both, wireframe shows soft ones, always dashed. On the edited
    // element they are dark, since the selection blue vanishes on its faces.
    let soft_edge = if emphasis { EDGE } else { edge };
    let view = if emphasis {
        EdgeView::Editing
    } else if wireframe {
        EdgeView::Wireframe
    } else if hidden_line {
        EdgeView::HiddenLine
    } else {
        EdgeView::Shaded
    };
    for (set, kind) in [
        (&m.soft_edges, EdgeKind::Soft),
        (&m.hidden_edges, EdgeKind::Hidden),
    ] {
        if kind.drawn(view).is_none() {
            continue;
        }
        for [a, b] in set {
            for (p, q) in dashes(*a, *b, SOFT_DASH_MM, SOFT_GAP_MM) {
                lines.push(line_vertex(rel(p), soft_edge));
                lines.push(line_vertex(rel(q), soft_edge));
            }
        }
    }
    Chunk {
        revision: r.revision,
        mesh: r.mesh,
        flags,
        tris,
        lines,
        glass: Vec::new(),
    }
}

/// Add a translucent shell (insulation or lining) to a chunk: its faces in
/// `color` (unless `wireframe`) and its end outlines as edges.
fn shell(
    c: &mut Chunk,
    m: &SharedMesh,
    offset: Vec3,
    origin: Point3,
    color: [f32; 4],
    wireframe: bool,
) {
    let shift = offset - (origin - Point3::ORIGIN);
    let rel = |p: Point3| {
        let v = (p - Point3::ORIGIN) + shift;
        [v.x as f32, v.y as f32, v.z as f32]
    };
    if !wireframe {
        for t in &m.mesh.indices {
            for &i in t {
                let (Some(p), Some(n)) = (
                    m.mesh.positions.get(i as usize),
                    m.mesh.normals.get(i as usize),
                ) else {
                    continue;
                };
                c.glass.push(Vertex {
                    pos: rel(*p),
                    normal: [n.x as f32, n.y as f32, n.z as f32],
                    color,
                });
            }
        }
    }
    let edge = [color[0] * 0.7, color[1] * 0.7, color[2] * 0.7, 1.0];
    for [a, b] in &m.edges {
        c.lines.push(line_vertex(rel(*a), edge));
        c.lines.push(line_vertex(rel(*b), edge));
    }
}

/// Bits of a symbolic-line view, for cache keys (empty for none).
fn symbolic_view_bits(v: Option<SymbolicView>) -> Vec<u64> {
    let f = match v {
        None => return Vec::new(),
        Some(SymbolicView::Plan {
            cut_z,
            bottom_z,
            top_z,
        }) => vec![0.0, cut_z, bottom_z, top_z],
        Some(SymbolicView::Section { point, normal }) => {
            let n = normal.as_vec();
            vec![1.0, point.x, point.y, point.z, n.x, n.y, n.z]
        }
    };
    f.into_iter().map(f64::to_bits).collect()
}

/// Dashes along the edge `a`–`b` (model mm): about `dash` on and `gap`
/// off, scaled so the edge starts and ends with a dash; an edge shorter
/// than one dash and gap stays whole.
/// At most 200 dashes per edge.
fn dashes(a: Point3, b: Point3, dash: f64, gap: f64) -> Vec<(Point3, Point3)> {
    let len = a.distance_to(b);
    let period = dash + gap;
    if len <= period || !len.is_finite() {
        return vec![(a, b)];
    }
    // n dashes and n - 1 gaps, scaled to fit exactly: both ends are dashed.
    let n = (((len + gap) / period).round() as usize).clamp(1, 200);
    let unit = len / (n as f64 * dash + (n - 1) as f64 * gap);
    let (on, step) = (dash * unit, period * unit);
    let d = (b - a) * (1.0 / len);
    (0..n)
        .map(|i| {
            let s = step * i as f64;
            (a + d * s, a + d * (s + on))
        })
        .collect()
}

/// The cuts of a view: its section plane, then the six faces of its
/// section box (each as a point and the normal of the side cut away).
pub fn cut_planes(
    plane: Option<(Point3, UnitVec3)>,
    section_box: Option<BoundingBox3>,
) -> Vec<(Point3, UnitVec3)> {
    let mut v: Vec<(Point3, UnitVec3)> = plane.into_iter().collect();
    if let Some(b) = section_box {
        v.extend([
            (b.min, -UnitVec3::X),
            (b.max, UnitVec3::X),
            (b.min, -UnitVec3::Y),
            (b.max, UnitVec3::Y),
            (b.min, -UnitVec3::Z),
            (b.max, UnitVec3::Z),
        ]);
    }
    v
}

/// The part of segment `a`–`b` on the kept side of every cut (within
/// `VERTEX_TOL`), or `None` when nothing of it is kept.
pub fn clip_to_kept(a: Point3, b: Point3, cuts: &[(Point3, UnitVec3)]) -> Option<(Point3, Point3)> {
    use ferro_core::math::tol::VERTEX_TOL;
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    let d = b - a;
    for (p, n) in cuts {
        let n = n.as_vec();
        // Signed distance beyond the cut at t: s0 + t * ds (kept when <= tol).
        let s0 = n.dot(a - *p) - VERTEX_TOL;
        let ds = n.dot(d);
        if ds.abs() < 1e-12 {
            if s0 > 0.0 {
                return None;
            }
            continue;
        }
        let t = -s0 / ds;
        if ds > 0.0 {
            t1 = t1.min(t);
        } else {
            t0 = t0.max(t);
        }
        if t0 > t1 {
            return None;
        }
    }
    Some((a + d * t0, a + d * t1))
}

/// An edge vertex (drawn over its faces).
pub fn line_vertex(pos: [f32; 3], color: [f32; 4]) -> Vertex {
    Vertex {
        pos,
        normal: [1.0, 0.0, 0.0],
        color,
    }
}

/// A grid / guide vertex: pushed slightly away from the camera, so faces
/// lying on the ground plane (a floor whose top is at 0) hide it instead of
/// z-fighting with it (faint stray lines across the floor when zoomed in).
pub fn guide_vertex(pos: [f32; 3], color: [f32; 4]) -> Vertex {
    Vertex {
        pos,
        normal: [-1.0, 0.0, 0.0],
        color,
    }
}

/// Colour of the work plane grid: light, so the model reads over it.
pub const WORK_PLANE_GRID: [f32; 4] = [0.35, 0.50, 0.85, 0.35];

/// The *Show Work Plane* grid of `plane` for this frame, relative to
/// `fc.origin`: lines over what the view's corners and centre see, pushed
/// behind the model like the ground grid; overlay lines only, so never
/// picked or snapped.
pub fn work_plane_lines(
    plane: &ferro_core::geom::Plane,
    fc: &crate::camera::FrameCamera,
    far: f64,
) -> Vec<Vertex> {
    let [x, y, w, h] = fc.rect;
    let rays: Vec<(Point3, UnitVec3)> = [
        [x, y],
        [x + w, y],
        [x + w, y + h],
        [x, y + h],
        [x + w * 0.5, y + h * 0.5],
    ]
    .into_iter()
    .map(|p| {
        let r = fc.ray(p);
        (r.origin, r.dir)
    })
    .collect();
    let region = ferro_scene::work_plane::visible_region(plane, &rays, far);
    let rel = |p: Point3| {
        let v = p - fc.origin;
        [v.x as f32, v.y as f32, v.z as f32]
    };
    ferro_scene::work_plane::plane_grid(plane, &region)
        .into_iter()
        .flat_map(|[a, b]| {
            [
                guide_vertex(rel(a), WORK_PLANE_GRID),
                guide_vertex(rel(b), WORK_PLANE_GRID),
            ]
        })
        .collect()
}

/// Grid (major every 5 cells) in the XY plane of `frame` (the active
/// view's Axes frame, `Plane::XY` for the model axes) and the red / green /
/// blue axes along its X, Y and normal from its origin.
///
/// Lines are split per cell and any segment reaching behind the camera is
/// dropped, so no primitive crosses the near plane (some drivers rasterise
/// such lines badly).
pub fn grid_lines(
    origin: Point3,
    frame: &Plane,
    center: Point3,
    extent: f64,
    eye: Point3,
    forward: ferro_core::Vec3,
    near: f64,
) -> Vec<Vertex> {
    let mut v = Vec::new();
    // Keep roughly 60 lines per direction whatever the zoom.
    let step = [1000.0, 5000.0, 10_000.0, 50_000.0]
        .into_iter()
        .find(|s| extent / s <= 60.0)
        .unwrap_or(100_000.0);
    let n = (extent / step).ceil() as i64;
    let local = frame.to_local(center);
    let cx = (local.x / step).round() * step;
    let cy = (local.y / step).round() * step;
    let at = |u: f64, v: f64| frame.to_world(Point2::new(u, v));
    let in_front = |p: Point3| (p - eye).dot(forward) > near;
    let seg = |a: Point3, b: Point3, c: [f32; 4], v: &mut Vec<Vertex>| {
        if in_front(a) && in_front(b) {
            let r = |p: Point3| {
                [
                    (p.x - origin.x) as f32,
                    (p.y - origin.y) as f32,
                    (p.z - origin.z) as f32,
                ]
            };
            v.push(guide_vertex(r(a), c));
            v.push(guide_vertex(r(b), c));
        }
    };
    for i in -n..=n {
        let major = ((cx / step) as i64 + i).rem_euclid(5) == 0;
        let c = if major {
            [0.60, 0.63, 0.68, 0.45]
        } else {
            [0.72, 0.74, 0.78, 0.22]
        };
        let x = cx + i as f64 * step;
        let y = cy + i as f64 * step;
        for k in -n..n {
            let t0 = k as f64 * step;
            let t1 = t0 + step;
            seg(at(x, cy + t0), at(x, cy + t1), c, &mut v);
            seg(at(cx + t0, y), at(cx + t1, y), c, &mut v);
        }
    }
    let l = extent * 1.2;
    let pieces = 48;
    for (d, c) in [
        (frame.x_axis().as_vec(), [0.85, 0.15, 0.15, 1.0]),
        (frame.y_axis().as_vec(), [0.15, 0.65, 0.20, 1.0]),
        (frame.normal().as_vec(), [0.15, 0.30, 0.90, 1.0]),
    ] {
        for k in 0..pieces {
            let a = frame.origin() + d * (l * k as f64 / pieces as f64);
            let b = frame.origin() + d * (l * (k + 1) as f64 / pieces as f64);
            seg(a, b, c, &mut v);
        }
    }
    v
}

/// Triangles of one face, for hover highlighting.
pub fn face_triangles(mesh: &Mesh, face: FaceId) -> Vec<[Point3; 3]> {
    mesh.indices
        .iter()
        .zip(&mesh.triangle_faces)
        .filter(|(_, f)| **f == face)
        .map(|(t, _)| t.map(|i| mesh.positions[i as usize]))
        .collect()
}

/// Bounds of everything drawn (bodies, datums, annotation), mm: what Zoom
/// Extents frames.
pub fn doc_bounds(doc: &Document) -> Option<BoundingBox3> {
    let datums = ferro_scene::datum::datum_records(doc)
        .into_iter()
        .filter_map(|r| r.bounding_box());
    let notes = ferro_scene::annotation::annotation_records(doc)
        .into_iter()
        .filter_map(|r| {
            let pts = r.texts.iter().map(|t| t.anchor);
            BoundingBox3::from_points(pts.chain(r.polylines.into_iter().flatten()))
        });
    doc.elements()
        .filter_map(|e| e.bounding_box())
        .chain(datums)
        .chain(notes)
        .reduce(|a, b| a.union(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::json;

    /// Faces in draw order: opaque, then translucent.
    fn faces(c: &SceneCache) -> Vec<Vertex> {
        c.tris.clone()
    }

    fn boxes(n: usize) -> (Session, Vec<ElementId>) {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let mut ids = Vec::new();
        for i in 0..n {
            let (x, y) = ((i % 50) as f64 * 3000.0, (i / 50) as f64 * 3000.0);
            let args = json!({"origin":{"x":x,"y":y,"z":0},"width":1000.0 + i as f64,"depth":1000,"height":3000});
            let out = s
                .execute(
                    AnyCommand::from_tool("create_box", &args).unwrap(),
                    &ExecContext::user(),
                )
                .unwrap()
                .output;
            ids.push(serde_json::from_value(out["element"].clone()).unwrap());
        }
        (s, ids)
    }

    #[test]
    fn scene_tint_recolours_only_the_tinted_element_and_clears() {
        let (s, ids) = boxes(2);
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let own: Vec<[f32; 4]> = c.tris.iter().map(|v| v.color).collect();
        let red = [0.9, 0.1, 0.1, 1.0];
        c.tint.insert(ids[0], red);
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.rebuilt, 1, "only the tinted chunk");
        let first = c.chunks[&(ids[0], Look::Plain)].tris.len();
        assert!(first > 0);
        assert!(c.chunks[&(ids[0], Look::Plain)]
            .tris
            .iter()
            .all(|v| v.color == red));
        assert!(c.chunks[&(ids[1], Look::Plain)]
            .tris
            .iter()
            .all(|v| v.color != red));
        c.tint.clear();
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.tris.iter().map(|v| v.color).collect::<Vec<_>>(), own);
    }

    #[test]
    fn scene_cut_shows_wall_layers_at_medium_and_one_outline_at_coarse() {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let mut run = |tool: &str, args: serde_json::Value| -> serde_json::Value {
            let out = s
                .execute(
                    AnyCommand::from_tool(tool, &args).unwrap(),
                    &ExecContext::user(),
                )
                .unwrap()
                .output;
            out["element"].clone()
        };
        let l = run("create_level", json!({"name": "L", "elevation": 0}));
        let t = run(
            "create_wall_type",
            json!({"name": "Ext 300", "layers": [
                {"function": "finish", "thickness": 20},
                {"function": "structure", "thickness": 260},
                {"function": "finish", "thickness": 20}]}),
        );
        run(
            "create_wall",
            json!({"start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000,
                   "level": l, "wall_type": t}),
        );
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.section = Some((Point3::new(0.0, 0.0, 1200.0), UnitVec3::Z));
        let layer_lines =
            |c: &SceneCache| c.cut.iter().filter(|v| v.color == CUT_LAYER).count() / 2;
        // Coarse: the outline only.
        c.layers_in_cut = false;
        c.update(s.doc(), Point3::ORIGIN, &none);
        let outline = c.cut.len();
        assert!(outline > 0);
        assert_eq!(layer_lines(&c), 0);
        // Medium: the outline and the two layer boundaries.
        c.layers_in_cut = true;
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(layer_lines(&c), 2);
        assert_eq!(c.cut.len(), outline + 4);
        // Back to coarse: rebuilt without them.
        c.layers_in_cut = false;
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.cut.len(), outline);
    }

    #[test]
    fn the_detail_level_picks_family_forms_and_never_re_meshes_a_built_level() {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let mut run = |tool: &str, args: serde_json::Value| {
            s.execute(
                AnyCommand::from_tool(tool, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap()
            .output
        };
        let wall = run(
            "create_wall",
            json!({"start": [-3000, 0, 0], "end": [3000, 0, 0], "height": 3000}),
        )["element"]
            .clone();
        run(
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 1800}),
        );
        run(
            "create_opening",
            json!({"wall": wall, "kind": "window", "position": 4200}),
        );
        let mut c = SceneCache::default();
        let none = HashSet::new();
        let tris = |c: &mut SceneCache, d: DetailLevel| {
            c.detail = d;
            c.update(s.doc(), Point3::ORIGIN, &none);
            (c.tris.len(), c.rebuilt)
        };
        let (fine, _) = tris(&mut c, DetailLevel::Fine);
        let (coarse, rebuilt) = tris(&mut c, DetailLevel::Coarse);
        assert!(coarse < fine, "coarse {coarse} < fine {fine}");
        assert_eq!(rebuilt, 2, "only the door and window chunks");
        let (medium, _) = tris(&mut c, DetailLevel::Medium);
        assert!(
            coarse < medium && medium < fine,
            "{coarse} < {medium} < {fine}"
        );
        let rev = c.scene.revision();
        for d in [DetailLevel::Coarse, DetailLevel::Fine, DetailLevel::Coarse] {
            tris(&mut c, d);
            assert_eq!(c.scene.revision(), rev, "{d:?}: nothing re-meshed");
        }
        assert_eq!(c.tris.len(), coarse);
    }

    #[test]
    fn view_flags_and_selection_rebuild_only_what_they_touch() {
        let (s, ids) = boxes(3);
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.rebuilt, 3);
        assert_eq!(c.tris.len(), 3 * 36);
        assert_eq!(c.lines.len(), 3 * 24);
        let v = c.version;

        // Nothing changed: no new version.
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!((c.version, c.rebuilt), (v, 0));

        // Selecting one element leaves the scene lists alone: its tinted
        // chunk goes to the selection lists.
        let sel: HashSet<ElementId> = [ids[1]].into_iter().collect();
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert_eq!((c.version, c.rebuilt, c.selection_rebuilt), (v, 0, 1));
        assert_eq!((c.selection_tris.len(), c.selection_lines.len()), (36, 24));
        let n = c.tris.len() / 3;
        assert_eq!(
            c.selection_tris.iter().map(|v| v.pos).collect::<Vec<_>>(),
            c.tris[n..2 * n].iter().map(|v| v.pos).collect::<Vec<_>>(),
            "same positions as its scene faces"
        );
        assert!(c.selection_lines.iter().all(|v| v.color == SELECT));
        // Deselecting empties them, still without touching the scene lists.
        let sv = c.selection_version;
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!((c.version, c.rebuilt), (v, 0));
        assert!(c.selection_version > sv && c.selection_tris.is_empty());
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert_eq!(c.selection_tris.len(), 36);

        // Hiding one element drops its vertices without rebuilding anything.
        c.hidden.insert(ids[0]);
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert_eq!(c.rebuilt, 0);
        assert_eq!(c.tris.len(), 2 * 36);

        // A section plane makes cut lines and leaves the lists alone.
        let v = c.version;
        c.section = Some((Point3::new(0.0, 0.0, 1500.0), UnitVec3::Z));
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert_eq!(c.version, v);
        assert_eq!(c.cut.len(), 2 * 8 * 2);

        // A section box whose top is at the same height cuts the same lines
        // (its other faces miss the model), again without a rebuild.
        c.section = None;
        c.section_box = Some(BoundingBox3 {
            min: Point3::new(-1e5, -1e5, -1e5),
            max: Point3::new(1e5, 1e5, 1500.0),
        });
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert_eq!(c.version, v);
        assert_eq!(c.rebuilt, 0);
        assert_eq!(c.cut.len(), 2 * 8 * 2);
        c.section_box = None;

        // A style change rebuilds every chunk, but re-meshes nothing.
        let rev = c.scene.revision();
        c.wireframe = true;
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert_eq!(c.rebuilt, 3);
        assert!(c.tris.is_empty());
        assert!(c.selection_tris.is_empty());
        assert_eq!(c.selection_lines.len(), 24);
        assert_eq!(c.scene.revision(), rev);
    }

    #[test]
    fn xray_selection_is_opaque_so_it_never_blends_twice() {
        let (s, ids) = boxes(2);
        let mut c = SceneCache {
            xray: true,
            ..Default::default()
        };
        let sel: HashSet<ElementId> = [ids[0]].into_iter().collect();
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert!(c.tris.iter().all(|v| (v.color[3] - 0.3).abs() < 1e-6));
        assert_eq!(c.selection_tris.len(), 36);
        assert!(c.selection_tris.iter().all(|v| v.color[3] > 0.99));
    }

    #[test]
    fn a_selected_ghost_or_void_is_tinted_in_the_scene_lists() {
        let (s, ids) = boxes(2);
        let mut c = SceneCache::default();
        c.voids.insert(ids[0]);
        let sel: HashSet<ElementId> = [ids[0]].into_iter().collect();
        c.update(s.doc(), Point3::ORIGIN, &HashSet::new());
        let v = c.version;
        c.update(s.doc(), Point3::ORIGIN, &sel);
        // Translucent: drawn once, tinted where it is, not repeated.
        assert!(c.version > v);
        assert_eq!(c.rebuilt, 1);
        assert!(c.selection_tris.is_empty());
        assert!(c.lines.iter().any(|v| v.color == SELECT));
    }

    #[test]
    fn ghosted_elements_are_translucent_grey_and_drawn_last() {
        let (s, ids) = boxes(2);
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let n = faces(&c).len();
        c.ghost.insert(ids[0], 0.2);
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.rebuilt, 1, "only the ghosted chunk");
        assert_eq!(faces(&c).len(), n);
        // Ghosted faces come last, at the ghost opacity, and grey.
        let last = faces(&c).last().map(|v| v.color).unwrap_or_default();
        assert!((last[3] - 0.2).abs() < 1e-6);
        assert!((last[0] - last[1]).abs() < 0.2 && (last[1] - last[2]).abs() < 0.2);
        assert!(faces(&c)[..n / 2].iter().all(|v| v.color[3] > 0.99));
        // Out of range opacity is clamped; clearing restores the look.
        c.ghost.insert(ids[0], 7.0);
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert!(faces(&c).iter().all(|v| v.color[3] <= 1.0));
        c.ghost.clear();
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert!(faces(&c).iter().all(|v| v.color[3] > 0.99));
    }

    #[test]
    fn the_edited_element_is_tinted_more_than_the_selection() {
        let (s, ids) = boxes(2);
        let mut c = SceneCache::default();
        let both: HashSet<ElementId> = ids.iter().copied().collect();
        c.update(s.doc(), Point3::ORIGIN, &both);
        let blue = |c: &SceneCache, i: usize| {
            let n = c.tris.len() / 2;
            let v = c.tris[i * n].color;
            v[2] - (v[0] + v[1]) / 2.0
        };
        assert!(
            (blue(&c, 0) - blue(&c, 1)).abs() < 1e-6,
            "both selected alike"
        );
        c.emphasis.insert(ids[0]);
        c.update(s.doc(), Point3::ORIGIN, &both);
        assert_eq!(c.rebuilt, 1, "only the emphasised chunk");
        assert!(blue(&c, 0) > blue(&c, 1) + 0.05, "stronger tint");
        // Emphasis alone (Form editing clears the selection) still tints.
        c.update(s.doc(), Point3::ORIGIN, &HashSet::new());
        assert!(blue(&c, 0) > blue(&c, 1) + 0.05);
        c.emphasis.clear();
        c.update(s.doc(), Point3::ORIGIN, &HashSet::new());
        assert!((blue(&c, 0) - blue(&c, 1)).abs() < 1e-6);
    }

    #[test]
    fn voids_are_faint_dashed_and_drawn_last() {
        let (s, ids) = boxes(2);
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let plain_lines = c.lines.len();
        c.voids.insert(ids[0]);
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.rebuilt, 1, "only the void's chunk");
        assert!(c.lines.len() > plain_lines, "dashed edges");
        // The void's faces come last, translucent.
        let last = *faces(&c).last().unwrap();
        assert_eq!(last.color, VOID);
        assert!(faces(&c)[..36].iter().all(|v| v.color != VOID));
    }

    #[test]
    fn phase_looks_grey_existing_and_dash_demolished_last() {
        let (s, ids) = boxes(2);
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let plain_lines = c.lines.len();
        c.phase.insert(ids[0], PhaseStatus::Demolished);
        c.phase.insert(ids[1], PhaseStatus::Existing);
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.rebuilt, 2, "both looks changed");
        // Demolished faces are translucent and drawn after the opaque ones.
        assert_eq!(faces(&c).len(), 2 * 36);
        assert!(faces(&c)[..36].iter().all(|v| v.color[3] > 0.99));
        assert!(faces(&c)[36..].iter().all(|v| v.color == DEMOLISHED));
        assert_eq!(
            c.translucent_from, 36,
            "drawn after the selection from here"
        );
        // Its edges are dashed: more, shorter segments in the edge colour.
        assert!(c.lines.len() > plain_lines);
        assert!(c.lines.iter().any(|v| v.color == DEMOLISHED_EDGE));
        assert!(c.lines.iter().any(|v| v.color == EXISTING_EDGE));
        // Same looks again: nothing rebuilt.
        let v = c.version;
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!((c.version, c.rebuilt), (v, 0));
    }

    #[test]
    fn soft_and_hidden_edges_show_per_style_and_in_editing() {
        let (mut s, ids) = boxes(1);
        let e = ids[0];
        let edge_ids: Vec<_> = s
            .doc()
            .get(e)
            .and_then(|x| x.geometry())
            .map(|b| b.edges().map(|(id, _, _)| id).collect())
            .unwrap_or_default();
        for (tool, id) in [("soften_edges", edge_ids[0]), ("hide_edges", edge_ids[1])] {
            let args = json!({"element": e, "edges": [id]});
            s.execute(
                AnyCommand::from_tool(tool, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap();
        }
        let none = HashSet::new();
        let lines = |wireframe: bool, hidden_line: bool, editing: bool| {
            let mut c = SceneCache {
                wireframe,
                hidden_line,
                ..SceneCache::default()
            };
            if editing {
                c.emphasis.insert(e);
            }
            c.update(s.doc(), Point3::ORIGIN, &none);
            c.lines.len()
        };
        // Shaded and hidden line: the 10 hard edges only, solid.
        assert_eq!(lines(false, false, false), 10 * 2);
        assert_eq!(lines(false, true, false), 10 * 2);
        // Wireframe adds the soft edge's dashes; editing adds the hidden one's too.
        let wire = lines(true, false, false);
        let editing = lines(false, false, true);
        assert!(wire > 10 * 2 + 2, "{wire}");
        assert!(editing > wire, "{editing} vs {wire}");
        assert_eq!(lines(true, false, true), editing);
    }

    #[test]
    fn symbolic_lines_join_the_cut_in_plan_and_take_the_selection_colour() {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let run = |s: &mut Session, tool: &str, args: serde_json::Value| {
            s.execute(
                AnyCommand::from_tool(tool, &args).unwrap(),
                &ExecContext::user(),
            )
            .unwrap()
            .output
        };
        let l1 = run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["element"]
            .clone();
        let w = run(
            &mut s,
            "create_wall",
            json!({"start": {"x": 0, "y": 0, "z": 0}, "end": {"x": 6000, "y": 0, "z": 0},
                   "level": l1, "height": 3000}),
        )["element"]
            .clone();
        let pkg = serde_json::to_value(ferro_core::model::family::basic_door().unwrap()).unwrap();
        let t = run(&mut s, "load_family", json!({"family": pkg}))["types"][0].clone();
        let door: ElementId = serde_json::from_value(
            run(
                &mut s,
                "place_family_instance",
                json!({"type": t, "point": {"x": 3000, "y": 0, "z": 0}, "host": {"element": w}}),
            )["element"]
                .clone(),
        )
        .unwrap();
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let base = c.cut.len();
        assert!(c.symbolic_segments.is_empty(), "3D draws none");
        c.symbolic_view = Some(SymbolicView::Plan {
            cut_z: 1200.0,
            bottom_z: 0.0,
            top_z: 2300.0,
        });
        c.symbolic
            .sync(s.doc(), ferro_core::model::view::DetailLevel::Medium, None);
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert!(!c.symbolic_segments.is_empty());
        assert!(c.symbolic_segments.iter().all(|x| x.element == door));
        assert!(c.cut.len() > base);
        assert!(c.cut[base..].iter().all(|v| v.color == EDGE));
        let sel: HashSet<ElementId> = [door].into_iter().collect();
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert!(c.cut[base..].iter().all(|v| v.color == SELECT));
        // Back in 3D the lines go.
        c.symbolic_view = None;
        c.update(s.doc(), Point3::ORIGIN, &sel);
        assert_eq!(c.cut.len(), base);
    }

    #[test]
    fn dashes_cover_the_edge_from_end_to_end() {
        let a = Point3::ORIGIN;
        let b = Point3::new(1000.0, 0.0, 0.0);
        let d = dashes(a, b, DASH_MM, GAP_MM);
        assert_eq!(d.len(), 5);
        assert!(d[0].0.distance_to(a) < 1e-9);
        assert!(d[4].1.distance_to(b) < 1e-9);
        assert!(d.iter().all(|(p, q)| p.distance_to(*q) < DASH_MM * 1.2));
        // Short and zero-length edges stay whole.
        assert_eq!(
            dashes(a, Point3::new(50.0, 0.0, 0.0), DASH_MM, GAP_MM).len(),
            1
        );
        assert_eq!(dashes(a, a, DASH_MM, GAP_MM), vec![(a, a)]);
        // Very long edges are capped.
        assert_eq!(
            dashes(a, Point3::new(1e9, 0.0, 0.0), DASH_MM, GAP_MM).len(),
            200
        );
    }

    #[test]
    fn update_records_the_origin_of_its_lists() {
        let mut c = SceneCache::default();
        assert_eq!(c.origin, None);
        let o = Point3::new(10_000.0, -20_000.0, 0.0);
        c.update(&Document::new("t"), o, &HashSet::new());
        assert_eq!(c.origin, Some(o));
        let o2 = Point3::new(20_000.0, -20_000.0, 0.0);
        c.update(&Document::new("t"), o2, &HashSet::new());
        assert_eq!(c.origin, Some(o2));
    }

    fn test_camera() -> crate::camera::FrameCamera {
        let cam = crate::camera::OrbitCamera::default();
        crate::camera::FrameCamera::new(&cam, Point3::ORIGIN, [0.0, 0.0, 800.0, 600.0])
    }

    #[test]
    fn work_plane_lines_lie_on_the_plane_behind_the_model() {
        let fc = test_camera();
        let plane = ferro_core::geom::Plane::horizontal(1200.0);
        let v = work_plane_lines(&plane, &fc, 1e6);
        assert!(!v.is_empty() && v.len().is_multiple_of(2));
        for x in &v {
            let z = f64::from(x.pos[2]) + fc.origin.z;
            assert!((z - 1200.0).abs() < 1e-2, "{z}");
            // Guide lines: pushed behind faces like the ground grid.
            assert_eq!(x.normal, [-1.0, 0.0, 0.0]);
            assert_eq!(x.color, WORK_PLANE_GRID);
        }
    }

    #[test]
    fn wide_lines_are_bands_of_the_asked_width() {
        use ferro_snap::Projector;
        let fc = test_camera();
        let (a, b) = (Point3::new(0.0, 0.0, 0.0), Point3::new(4000.0, 0.0, 0.0));
        let v = wide_lines([(a, b)], &fc, 4.0, EMPHASIS_OUTLINE);
        assert_eq!(v.len(), 6);
        assert!(v.iter().all(|x| x.color == EMPHASIS_OUTLINE));
        // Across the band at `a`: 4 points on screen.
        let p = |i: usize| {
            let q = v[i].pos;
            Point3::new(f64::from(q[0]), f64::from(q[1]), f64::from(q[2]))
        };
        let (s0, s3) = (fc.project(p(0)).unwrap(), fc.project(p(5)).unwrap());
        let w = ((s0[0] - s3[0]).powi(2) + (s0[1] - s3[1]).powi(2)).sqrt();
        assert!((w - 4.0).abs() < 0.2, "{w}");
        // Lifted towards the eye, never away from it.
        let eye = crate::camera::OrbitCamera::default().eye();
        assert!(p(0).distance_to(eye) < a.distance_to(eye));
    }

    #[test]
    fn wide_lines_skip_degenerate_segments() {
        let fc = test_camera();
        let a = Point3::new(100.0, 200.0, 0.0);
        // Zero length.
        assert!(wide_lines([(a, a)], &fc, 2.5, EMPHASIS_OUTLINE).is_empty());
        // Seen end-on: along the view direction through `a`.
        let eye = crate::camera::OrbitCamera::default().eye();
        let b = a + (a - eye) * 0.5;
        assert!(wide_lines([(a, b)], &fc, 2.5, EMPHASIS_OUTLINE).is_empty());
        // Behind the eye.
        let c = eye + (eye - a);
        let d = c + ferro_core::Vec3::new(1000.0, 0.0, 0.0);
        assert!(wide_lines([(c, d)], &fc, 2.5, EMPHASIS_OUTLINE).is_empty());
        // Tolerance edge: 1e-3 rad off end-on is drawn, 1e-5 rad is not.
        let view = (a - eye).normalize().unwrap().as_vec();
        let across = view
            .cross(ferro_core::Vec3::Z)
            .normalize()
            .unwrap()
            .as_vec();
        let tilted = |rad: f64| a + (view * rad.cos() + across * rad.sin()) * 2000.0;
        assert_eq!(
            wide_lines([(a, tilted(1e-3))], &fc, 2.5, EMPHASIS_OUTLINE).len(),
            6
        );
        assert!(wide_lines([(a, tilted(1e-5))], &fc, 2.5, EMPHASIS_OUTLINE).is_empty());
        // Zero width: still a (flat) band, no panic.
        let e = Point3::new(2000.0, 200.0, 0.0);
        assert_eq!(wide_lines([(a, e)], &fc, 0.0, EMPHASIS_OUTLINE).len(), 6);
    }

    #[test]
    fn empty_document_gives_empty_lists() {
        let mut c = SceneCache {
            section: Some((Point3::ORIGIN, UnitVec3::Z)),
            ..Default::default()
        };
        c.update(&Document::new("t"), Point3::ORIGIN, &HashSet::new());
        assert!(c.tris.is_empty() && c.lines.is_empty() && c.cut.is_empty());
        assert!(c.scene.is_empty());
    }

    /// Run with `cargo test -p ferro-app --release scene -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn benchmark_vertex_lists_two_thousand_boxes() {
        use std::time::Instant;
        let (s, ids) = boxes(2000);
        let mut c = SceneCache::default();
        let none = HashSet::new();
        let t = Instant::now();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let full = t.elapsed();
        let sel: HashSet<ElementId> = [ids[7]].into_iter().collect();
        let t = Instant::now();
        c.update(s.doc(), Point3::ORIGIN, &sel);
        let select = t.elapsed();
        c.hidden.insert(ids[9]);
        let t = Instant::now();
        c.update(s.doc(), Point3::ORIGIN, &sel);
        let hide = t.elapsed();
        println!("ferro-app vertex lists, 2,000 boxes: full {full:?}, selection change {select:?}, hide one {hide:?}");
    }

    fn run(s: &mut Session, tool: &str, args: serde_json::Value) -> serde_json::Value {
        s.execute(
            AnyCommand::from_tool(tool, &args).unwrap(),
            &ExecContext::user(),
        )
        .unwrap()
        .output
    }

    /// A level and `runs` zig-zag pipe runs of `segments` DN 50 pipes each,
    /// with elbows: (session, curves, fittings).
    fn pipe_runs(runs: usize, segments: usize) -> (Session, Vec<ElementId>, Vec<ElementId>) {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let l = run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        )["element"]
            .clone();
        let (mut curves, mut fittings) = (Vec::new(), Vec::new());
        for k in 0..runs {
            let y0 = k as f64 * 4000.0;
            let pts: Vec<serde_json::Value> = (0..=segments)
                .map(|i| {
                    let y = y0 + if i % 2 == 0 { 0.0 } else { 1500.0 };
                    json!({"x": i as f64 * 2000.0, "y": y, "z": 3000.0})
                })
                .collect();
            let o = run(
                &mut s,
                "create_pipe",
                json!({"level": l, "points": pts, "size": {"diameter": 50}}),
            );
            curves.extend(serde_json::from_value::<Vec<ElementId>>(o["curves"].clone()).unwrap());
            fittings
                .extend(serde_json::from_value::<Vec<ElementId>>(o["fittings"].clone()).unwrap());
        }
        (s, curves, fittings)
    }

    fn count(v: &[Vertex], color: [f32; 4]) -> usize {
        v.iter().filter(|x| x.color == color).count()
    }

    #[test]
    fn mep_detail_level_picks_parts_without_remeshing() {
        let (mut s, curves, fittings) = pipe_runs(1, 2);
        assert_eq!((curves.len(), fittings.len()), (2, 1));
        run(
            &mut s,
            "set_pipe",
            json!({"id": curves[0], "insulation": {"thickness": 25}}),
        );
        let b = run(
            &mut s,
            "create_box",
            json!({"origin":{"x":0,"y":-5000,"z":0},"width":1000,"depth":1000,"height":1000}),
        );
        let _ = b;
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let rev = c.scene.revision();
        let meshes = c.scene.shared_meshes().count();
        let medium_tris = faces(&c).len();
        let ins = ferro_scene::mep::INSULATION_COLOR;
        let medium_glass = count(&faces(&c), ins);
        assert!(medium_glass > 0);
        // The shells come last, after every opaque face.
        assert!(faces(&c)[faces(&c).len() - medium_glass..]
            .iter()
            .all(|v| v.color == ins));

        // Coarse: single lines, no MEP faces; only the 3 MEP chunks rebuild.
        c.detail = DetailLevel::Coarse;
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.rebuilt, 3);
        assert_eq!(c.scene.revision(), rev, "no re-mesh");
        assert_eq!(c.scene.shared_meshes().count(), meshes);
        assert_eq!(faces(&c).len(), 36, "only the box keeps faces");
        let pipe = c.scene.record(curves[0]).unwrap().color;
        let line = [pipe[0], pipe[1], pipe[2], 1.0];
        // Two pipe lines and the elbow's 2 spokes + 2 ticks, two vertices each.
        assert_eq!(count(&c.lines, line), 2 * (2 + 4));

        // Fine: the pipes reuse their medium chunks (no lining); a fitting
        // whose family draws lighter at medium gets its fine body.
        let lighter = c
            .scene
            .records()
            .filter(|r| r.mep.is_some_and(|p| p.medium.is_some()))
            .count();
        c.detail = DetailLevel::Fine;
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.rebuilt, lighter);
        assert!(faces(&c).len() >= medium_tris);
        assert_eq!(lighter == 0, faces(&c).len() == medium_tris);
        assert_eq!(c.scene.revision(), rev);

        // Back to medium: same lists as before.
        c.detail = DetailLevel::Medium;
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(faces(&c).len(), medium_tris);
        // Wireframe: shells keep their outlines but lose their faces.
        c.wireframe = true;
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(count(&faces(&c), ins), 0);
    }

    #[test]
    fn mep_open_connectors_get_a_cross_with_a_screen_minimum_unless_hidden() {
        let (s, curves, _) = pipe_runs(1, 2);
        let mut c = SceneCache::default();
        let none = HashSet::new();
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(count(&c.lines, OPEN_CONNECTOR), 0, "not in the scene lists");
        let width = |fc: &crate::camera::FrameCamera, c: &SceneCache| {
            let v = c.open_connector_lines(fc);
            // Two open ends, a cross (two segments) each.
            assert_eq!(v.len(), 2 * 2 * 2);
            let p =
                |k: usize| Point3::new(v[k].pos[0].into(), v[k].pos[1].into(), v[k].pos[2].into());
            p(0).distance_to(p(1))
        };
        // Far: the cross keeps OPEN_CONNECTOR_MIN_PT on screen.
        let far = crate::camera::OrbitCamera {
            target: Point3::new(2000.0, 750.0, 3000.0),
            distance: 400_000.0,
            ..Default::default()
        };
        let fc = crate::camera::FrameCamera::new(&far, Point3::ORIGIN, [0.0, 0.0, 800.0, 600.0]);
        let w = width(&fc, &c);
        let start = Point3::new(0.0, 0.0, 3000.0);
        let want = fc.mm_per_point(start).unwrap() * OPEN_CONNECTOR_MIN_PT;
        assert!(w > 50.0 && (w / want - 1.0).abs() < 1e-3, "{w} {want}");
        // Near: the connector's own size (DN 50) is larger than the minimum.
        let near = crate::camera::OrbitCamera {
            target: start,
            distance: 600.0,
            ..Default::default()
        };
        let fc = crate::camera::FrameCamera::new(&near, Point3::ORIGIN, [0.0, 0.0, 800.0, 600.0]);
        assert!((width(&fc, &c) - 50.0).abs() < 1e-3);
        // Hidden: its cross goes.
        c.hidden.insert(curves[0]);
        c.update(s.doc(), Point3::ORIGIN, &none);
        assert_eq!(c.open_connector_lines(&fc).len(), 2 * 2);
    }

    /// D-62: 2 000 pipe segments with fittings. Run with
    /// `cargo test -p ferro-app --release scene -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn benchmark_two_thousand_pipe_segments_detail_switch() {
        use std::time::Instant;
        let (s, curves, fittings) = pipe_runs(40, 50);
        assert_eq!(curves.len(), 2000);
        let mut c = SceneCache::default();
        let none = HashSet::new();
        let t = Instant::now();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let full = t.elapsed();
        let rev = c.scene.revision();
        let t = Instant::now();
        c.update(s.doc(), Point3::ORIGIN, &none);
        let idle = t.elapsed();
        // Selection changes (M7-14.20): select one, deselect, a box of 100
        // (pipes and fittings), clear. The scene lists are never rebuilt.
        let one: HashSet<ElementId> = [curves[7]].into_iter().collect();
        let boxed: HashSet<ElementId> = curves[..50]
            .iter()
            .chain(&fittings[..50])
            .copied()
            .collect();
        let version = c.version;
        let mut selects = Vec::new();
        for (name, set) in [
            ("select one", &one),
            ("deselect", &none),
            ("box select 100", &boxed),
            ("clear", &none),
        ] {
            let t = Instant::now();
            c.update(s.doc(), Point3::ORIGIN, set);
            selects.push((name, t.elapsed()));
            assert_eq!(c.rebuilt, 0, "{name}: no heavy chunk rebuilt");
            assert_eq!(c.version, version, "{name}: scene lists untouched");
        }
        let sel = one;
        c.update(s.doc(), Point3::ORIGIN, &sel);
        let medium_vertices = c.tris.len() + c.lines.len();
        let mut switches = Vec::new();
        // The first coarse switch builds the single lines; fine (no lining
        // here), medium and coarse again reuse chunks. Twice, warm.
        let mep = curves.len() + fittings.len();
        // Fittings with lighter medium forms build their fine chunks once.
        let lighter = c
            .scene
            .records()
            .filter(|r| r.mep.is_some_and(|p| p.medium.is_some()))
            .count();
        for (round, coarse, fine) in [(0, mep, lighter), (1, 0, 0)] {
            for (d, n) in [
                (DetailLevel::Coarse, coarse),
                (DetailLevel::Fine, fine),
                (DetailLevel::Medium, 0),
            ] {
                c.detail = d;
                let t = Instant::now();
                c.update(s.doc(), Point3::ORIGIN, &sel);
                switches.push((round, d, t.elapsed()));
                assert_eq!(c.rebuilt, n, "{round} {d:?}");
            }
        }
        assert_eq!(c.scene.revision(), rev, "switching never re-meshes");
        println!(
            "ferro-app MEP, {} pipes + {} fittings ({medium_vertices} vertices at medium, {lighter} lighter fittings): first build {full:?}, idle frame {idle:?}, selection changes {selects:?}, detail switches {switches:?}",
            curves.len(),
            fittings.len()
        );
        // D-62 frame budget (60 fps): an unchanged frame, and in release a
        // warm detail switch (no chunk rebuilt, the lists re-joined) and
        // every selection change.
        assert!(idle.as_secs_f64() < 0.016, "{idle:?}");
        if !cfg!(debug_assertions) {
            for (_, d, t) in switches.iter().filter(|w| w.0 == 1) {
                assert!(t.as_secs_f64() < 0.016, "{d:?}: {t:?}");
            }
            for (name, t) in &selects {
                assert!(t.as_secs_f64() < 0.016, "{name}: {t:?}");
            }
        }
    }

    #[test]
    fn clip_to_kept_trims_segments_to_every_cut() {
        let cuts = cut_planes(
            None,
            Some(BoundingBox3 {
                min: Point3::new(0.0, 0.0, 0.0),
                max: Point3::new(1000.0, 1000.0, 1000.0),
            }),
        );
        assert_eq!(cuts.len(), 6);
        // Across the box: trimmed to its faces (plus the tolerance).
        let (a, b) = clip_to_kept(
            Point3::new(-500.0, 500.0, 500.0),
            Point3::new(1500.0, 500.0, 500.0),
            &cuts,
        )
        .unwrap();
        assert!(
            a.x.abs() < 0.02 && (b.x - 1000.0).abs() < 0.02,
            "{a:?} {b:?}"
        );
        // Wholly outside: nothing.
        assert!(clip_to_kept(
            Point3::new(2000.0, 0.0, 0.0),
            Point3::new(3000.0, 0.0, 0.0),
            &cuts
        )
        .is_none());
        // With a plane too, the plane trims further.
        let mut both = cut_planes(Some((Point3::new(400.0, 0.0, 0.0), UnitVec3::X)), None);
        both.extend(cuts.iter().copied());
        let (_, b) = clip_to_kept(
            Point3::new(-500.0, 500.0, 500.0),
            Point3::new(1500.0, 500.0, 500.0),
            &both,
        )
        .unwrap();
        assert!((b.x - 400.0).abs() < 0.02, "{b:?}");
    }

    #[test]
    fn clip_to_kept_degenerate_and_tolerance_edge() {
        use ferro_core::math::tol::VERTEX_TOL;
        let cut = [(Point3::new(0.0, 0.0, 1000.0), UnitVec3::Z)];
        // A zero-length segment: kept or not as a point.
        let p = Point3::new(1.0, 1.0, 10.0);
        assert_eq!(clip_to_kept(p, p, &cut), Some((p, p)));
        let q = Point3::new(1.0, 1.0, 2000.0);
        assert!(clip_to_kept(q, q, &cut).is_none());
        // A segment lying on the cut is kept (the cut lines themselves).
        let a = Point3::new(0.0, 0.0, 1000.0);
        let b = Point3::new(10.0, 0.0, 1000.0);
        assert_eq!(clip_to_kept(a, b, &cut), Some((a, b)));
        // Within VERTEX_TOL beyond: kept; clearly beyond: dropped.
        let z = 1000.0 + VERTEX_TOL * 0.5;
        assert!(clip_to_kept(Point3::new(0.0, 0.0, z), Point3::new(5.0, 0.0, z), &cut).is_some());
        let z = 1000.0 + VERTEX_TOL * 2.0;
        assert!(clip_to_kept(Point3::new(0.0, 0.0, z), Point3::new(5.0, 0.0, z), &cut).is_none());
        // No cuts: unchanged.
        assert_eq!(clip_to_kept(a, q, &[]), Some((a, q)));
    }

    /// A segment of two model points and its colour.
    type Colored = ([Point3; 2], [f32; 4]);

    /// Grid and axis vertices of `frame` seen from 30 m above a point near
    /// its origin, rendered on a 10 m view origin (mm, model).
    fn grid_of(frame: &Plane) -> (Vec<[Point3; 2]>, Vec<Colored>) {
        let f = frame.origin();
        let center = Point3::new(f.x + 1200.0, f.y - 800.0, f.z);
        let o = Point3::new(
            (center.x / 10_000.0).round() * 10_000.0,
            (center.y / 10_000.0).round() * 10_000.0,
            0.0,
        );
        let v = grid_lines(
            o,
            frame,
            center,
            20_000.0,
            center + ferro_core::Vec3::new(0.0, 0.0, 30_000.0),
            ferro_core::Vec3::new(0.0, 0.0, -1.0),
            50.0,
        );
        let p = |x: &Vertex| {
            o + ferro_core::Vec3::new(x.pos[0] as f64, x.pos[1] as f64, x.pos[2] as f64)
        };
        let (mut grid, mut axes) = (Vec::new(), Vec::new());
        for w in v.chunks(2) {
            let s = [p(&w[0]), p(&w[1])];
            if w[0].color[3] == 1.0 {
                axes.push((s, w[0].color));
            } else {
                grid.push(s);
            }
        }
        (grid, axes)
    }

    /// `true` when `x` is a whole number of `step` within 0.01 mm.
    fn on_step(x: f64, step: f64) -> bool {
        ((x / step).round() * step - x).abs() < 0.01
    }

    fn check_frame(frame: &Plane) {
        let (grid, axes) = grid_of(frame);
        assert!(grid.len() > 1000, "{}", grid.len());
        let (x, y) = (frame.x_axis().as_vec(), frame.y_axis().as_vec());
        for [a, b] in &grid {
            for q in [a, b] {
                assert!(
                    frame.signed_distance_to(*q).abs() < 0.01,
                    "{q:?} off the plane"
                );
                let l = frame.to_local(*q);
                assert!(on_step(l.x, 1000.0) || on_step(l.y, 1000.0), "{l:?}");
            }
            let d = (*b - *a).normalize().expect("segment").as_vec();
            assert!(
                d.cross(x).length() < 1e-5 || d.cross(y).length() < 1e-5,
                "{d:?} not along the frame"
            );
        }
        let n = frame.normal().as_vec();
        for (dir, red) in [(x, 0.85f32), (y, 0.15), (n, 0.15)] {
            let along: Vec<_> = axes
                .iter()
                .filter(|(s, c)| {
                    (c[0] - red).abs() < 1e-6
                        && (s[1] - s[0])
                            .normalize()
                            .is_some_and(|d| d.as_vec().cross(dir).length() < 1e-5)
                })
                .collect();
            assert_eq!(along.len(), 48, "{dir:?}");
            let first = along
                .iter()
                .map(|(s, _)| s[0])
                .fold(None::<Point3>, |m, p| {
                    Some(match m {
                        Some(m)
                            if (m - frame.origin()).length() <= (p - frame.origin()).length() =>
                        {
                            m
                        }
                        _ => p,
                    })
                });
            assert!(
                first.is_some_and(|p| (p - frame.origin()).length() < 0.01),
                "{dir:?} starts at the frame origin"
            );
        }
    }

    #[test]
    fn grid_lines_of_the_model_frame_are_unchanged() {
        check_frame(&Plane::XY);
        let (grid, axes) = grid_of(&Plane::XY);
        // On the ground, on whole metres, along world X / Y.
        for [a, b] in &grid {
            assert!(a.z.abs() < 1e-9 && b.z.abs() < 1e-9);
            assert!(on_step(a.x, 1000.0) && on_step(a.y, 1000.0), "{a:?}");
            assert!((a.x - b.x).abs() < 1e-9 || (a.y - b.y).abs() < 1e-9);
        }
        // Red along +X from the model origin.
        let red: Vec<_> = axes.iter().filter(|(_, c)| c[0] > 0.5).collect();
        assert!(red.iter().all(|(s, _)| s
            .iter()
            .all(|p| p.y.abs() < 1e-9 && p.z.abs() < 1e-9 && p.x >= -1e-9)));
    }

    #[test]
    fn grid_lines_follow_a_30_and_45_degree_axes_frame() {
        for deg in [30.0f64, 45.0] {
            let a = deg.to_radians();
            for origin in [Point3::ORIGIN, Point3::new(3000.0, 2000.0, 0.0)] {
                let frame = Plane::from_frame(
                    origin,
                    ferro_core::Vec3::new(a.cos(), a.sin(), 0.0),
                    ferro_core::Vec3::new(-a.sin(), a.cos(), 0.0),
                )
                .expect("frame");
                check_frame(&frame);
            }
        }
        // Degenerate-adjacent: a tilted frame (a sloped work plane) keeps
        // its grid on that plane and its blue axis on the normal.
        let tilted = Plane::from_frame(
            Point3::new(0.0, 0.0, 1000.0),
            ferro_core::Vec3::new(1.0, 0.0, 0.0),
            ferro_core::Vec3::new(0.0, 0.9, 0.1),
        )
        .expect("frame");
        check_frame(&tilted);
    }

    #[test]
    fn grid_lines_follow_a_30_degree_face_plane_and_a_frame_5_km_out() {
        // A face sloped 30° (a roof plane): X level, Y up the slope.
        let a = 30f64.to_radians();
        let face = Plane::from_frame(
            Point3::new(2000.0, 1000.0, 3000.0),
            ferro_core::Vec3::new(1.0, 0.0, 0.0),
            ferro_core::Vec3::new(0.0, a.cos(), a.sin()),
        )
        .expect("face");
        check_frame(&face);
        // The same turned frame 5 km from the Internal Origin (D-05).
        for deg in [0.0f64, 30.0, 45.0] {
            let b = deg.to_radians();
            let far = Plane::from_frame(
                Point3::new(5_000_000.0, -3000.0, 0.0),
                ferro_core::Vec3::new(b.cos(), b.sin(), 0.0),
                ferro_core::Vec3::new(-b.sin(), b.cos(), 0.0),
            )
            .expect("frame");
            check_frame(&far);
        }
        let far_face = Plane::from_frame(
            Point3::new(5_000_000.0, 0.0, 3000.0),
            ferro_core::Vec3::new(1.0, 0.0, 0.0),
            ferro_core::Vec3::new(0.0, a.cos(), a.sin()),
        )
        .expect("face");
        check_frame(&far_face);
    }
}
