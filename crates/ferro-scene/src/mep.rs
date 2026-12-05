//! MEP display parts (ADR 0019 §7.1, §8, §13).
//!
//! An MEP curve or fitting record carries, besides its body, a coarse mesh
//! (edges only): the curve's centre line between its effective ends, or a
//! fitting symbol (lines from the fitting's centre to each connector and a
//! tick across each connector, as Revit single-line). Curves with insulation
//! or lining also carry shell meshes: insulation outside the body, lining
//! inside it. Shells are display only, never part of `geometry`, so cuts
//! and quantities stay unchanged. All parts are built when the element is
//! meshed; picking a detail level only picks which parts to draw.

use ferro_core::algo::Mesh;
use ferro_core::model::mep::connector::side_of;
use ferro_core::model::mep::curve::{
    curve_type, effective_ends, is_flex, resolve_size, section_frame, section_outline, ResolvedSize,
};
use ferro_core::model::mep::fitting::{instance_connectors, is_fitting_category, part_type_of};
use ferro_core::model::mep::keys;
use ferro_core::model::mep::system::{connection_graph, membership, Membership};
use ferro_core::model::mep::{Covering, MepCurve, MepSize};
use ferro_core::model::{Category, Document, ElementBody, ElementId};
use ferro_core::{Element, Point2, Point3, UnitVec3, Vec3};
use std::collections::HashMap;
use std::collections::{BTreeMap, BTreeSet};

/// Shortest tick across a fitting connector (mm).
pub const MIN_TICK: f64 = 50.0;

/// Default insulation colour when no material is set (sRGB + alpha).
pub const INSULATION_COLOR: [f32; 4] = [0.93, 0.89, 0.72, 0.35];

/// Default lining colour when no material is set (sRGB + alpha).
pub const LINING_COLOR: [f32; 4] = [0.85, 0.78, 0.62, 0.35];

/// Opacity of an insulation or lining shell drawn with its material's colour.
pub const SHELL_ALPHA: f32 = 0.35;

/// A mesh with its edges, in model coordinates (mm).
pub(crate) type Part = (Mesh, Vec<[Point3; 2]>);

/// The display parts of one MEP element, in model coordinates.
pub(crate) struct Parts {
    pub coarse: Part,
    pub medium: Option<Part>,
    pub insulation: Option<(Part, [f32; 4])>,
    pub lining: Option<(Part, [f32; 4])>,
}

/// An open connector to mark: an end that connects to nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpenConnector {
    /// The element it belongs to.
    pub element: ElementId,
    /// Its index on that element.
    pub index: u32,
    /// Where it is, model coordinates (mm).
    pub point: Point3,
    /// Out of the element.
    pub direction: UnitVec3,
    /// Nominal size (mm): diameter, or the larger of width and height.
    pub size: f64,
}

/// The display parts of `e` when it is an MEP curve or a fitting;
/// `connectors` are its [`element_connectors`].
pub(crate) fn parts(
    doc: &Document,
    e: &Element,
    connectors: &[OpenConnector],
    medium: &mut MediumCache,
) -> Option<Parts> {
    match &e.body {
        ElementBody::MepCurve(c) => Some(curve_parts(doc, e, c)),
        ElementBody::FamilyInstance(_)
            if is_fitting_category(e.category) && part_type_of(doc, e).is_some() =>
        {
            let (insulation, lining) = fitting_shells(doc, e, connectors);
            Some(Parts {
                coarse: fitting_symbol(connectors),
                medium: medium_body(doc, e, medium),
                insulation,
                lining,
            })
        }
        _ => None,
    }
}

/// A shell part and its colour (sRGB + alpha).
type Shell = (Part, [f32; 4]);

/// A fitting's insulation and lining shells, from its own covering params
/// (ADR 0019 §8, amendment 5): its fine body offset out by the insulation
/// and in by the lining thickness, open at its connectors. Trays get none.
fn fitting_shells(
    doc: &Document,
    e: &Element,
    connectors: &[OpenConnector],
) -> (Option<Shell>, Option<Shell>) {
    if e.category == Category::CableTrayFittings {
        return (None, None);
    }
    let mut mesh = None;
    let mut shell = |thickness: &str, material: &str, sign: f64, default: [f32; 4]| {
        let cover = covering(e, None, thickness, material)
            .filter(|k| k.thickness > ferro_core::math::tol::VERTEX_TOL)?;
        if mesh.is_none() {
            mesh = Some(ferro_core::algo::body_mesh(e.geometry()?).ok()?);
        }
        let part = offset_shell(mesh.as_ref()?, connectors, sign * cover.thickness)?;
        Some((part, material_color(doc, cover.material).unwrap_or(default)))
    };
    let insulation = shell(
        keys::INSULATION_THICKNESS,
        keys::INSULATION_MATERIAL,
        1.0,
        INSULATION_COLOR,
    );
    let lining = shell(
        keys::LINING_THICKNESS,
        keys::LINING_MATERIAL,
        -1.0,
        LINING_COLOR,
    );
    (insulation, lining)
}

/// `mesh` offset by `t` mm along its outward normals (negative: inward),
/// each vertex mitred so it lies `t` off every face plane through it; the
/// faces on a connector's plane are left out, so the shell is open there.
/// Edges: the open rims.
pub(crate) fn offset_shell(mesh: &Mesh, connectors: &[OpenConnector], t: f64) -> Option<Part> {
    /// Distance from a connector plane that counts as on it, mm.
    // Looser than tol::VERTEX_TOL: the end faces come from the tessellated
    // family body, a placed instance's floats drift above 0.01 mm.
    const ON_PLANE: f64 = 0.5;
    let on_cap = |tri: &[u32; 3]| {
        connectors.iter().any(|c| {
            tri.iter().all(|&i| {
                mesh.positions.get(i as usize).is_some_and(|p| {
                    let d = *p - c.point;
                    d.dot(c.direction.as_vec()).abs() < ON_PLANE && d.length() <= c.size.max(1.0)
                })
            })
        })
    };
    let tris: Vec<[u32; 3]> = mesh
        .indices
        .iter()
        .filter(|t| !on_cap(t))
        .copied()
        .collect();
    if tris.is_empty() {
        return None;
    }
    // Weld by position (µm) so each corner sees every face through it.
    let key = |p: Point3| {
        (
            (p.x * 1000.0).round() as i64,
            (p.y * 1000.0).round() as i64,
            (p.z * 1000.0).round() as i64,
        )
    };
    let mut weld: HashMap<(i64, i64, i64), usize> = HashMap::new();
    let mut normals: Vec<Vec<Vec3>> = Vec::new();
    let mut of = vec![usize::MAX; mesh.positions.len()];
    for tri in &tris {
        for &i in tri {
            let i = i as usize;
            let (Some(p), Some(n)) = (mesh.positions.get(i), mesh.normals.get(i)) else {
                return None;
            };
            let w = *weld.entry(key(*p)).or_insert_with(|| {
                normals.push(Vec::new());
                normals.len() - 1
            });
            of[i] = w;
            let ns = &mut normals[w];
            if let Some(n) = n.normalize() {
                let n = n.as_vec();
                if !ns.iter().any(|m| m.dot(n) > 1.0 - 1e-9) {
                    ns.push(n);
                }
            }
        }
    }
    let shift: Vec<Vec3> = normals.iter().map(|ns| mitre(ns, t)).collect();
    let mut out = Mesh::default();
    let mut index: HashMap<u32, u32> = HashMap::new();
    for (k, tri) in tris.iter().enumerate() {
        let mut new = [0u32; 3];
        for (j, &i) in tri.iter().enumerate() {
            new[j] = *index.entry(i).or_insert_with(|| {
                let p = mesh.positions[i as usize] + shift[of[i as usize]];
                out.positions.push(p);
                out.normals.push(mesh.normals[i as usize]);
                (out.positions.len() - 1) as u32
            });
        }
        out.indices.push(new);
        if let Some(f) = mesh.triangle_faces.get(k) {
            out.triangle_faces.push(*f);
        }
    }
    // Open rims: welded edges used by one triangle.
    let mut count: HashMap<(usize, usize), (u32, u32, usize)> = HashMap::new();
    for tri in &tris {
        for (a, b) in [(tri[0], tri[1]), (tri[1], tri[2]), (tri[2], tri[0])] {
            let (wa, wb) = (of[a as usize], of[b as usize]);
            let e = count.entry((wa.min(wb), wa.max(wb))).or_insert((a, b, 0));
            e.2 += 1;
        }
    }
    let mut edges: Vec<[Point3; 2]> = count
        .values()
        .filter(|e| e.2 == 1)
        .map(|&(a, b, _)| {
            [
                mesh.positions[a as usize] + shift[of[a as usize]],
                mesh.positions[b as usize] + shift[of[b as usize]],
            ]
        })
        .collect();
    edges.sort_by(|x, y| {
        (x[0].x, x[0].y, x[0].z)
            .partial_cmp(&(y[0].x, y[0].y, y[0].z))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Some((out, edges))
}

/// The shortest offset lying `t` off every plane with a normal in `ns`
/// (unit, distinct): least squares, slightly regularised so normals in one
/// plane give the in-plane mitre.
pub(crate) fn mitre(ns: &[Vec3], t: f64) -> Vec3 {
    match ns {
        [] => Vec3::new(0.0, 0.0, 0.0),
        [n] => *n * t,
        [a, b] => {
            let d = 1.0 + a.dot(*b);
            if d < 1e-6 {
                *a * t
            } else {
                (*a + *b) * (t / d)
            }
        }
        _ => {
            const EPS: f64 = 1e-6;
            let mut m = [[0.0; 3]; 3];
            let mut r = [0.0; 3];
            for n in ns {
                let v = [n.x, n.y, n.z];
                for i in 0..3 {
                    for j in 0..3 {
                        m[i][j] += v[i] * v[j];
                    }
                    r[i] += v[i] * t;
                }
            }
            for (i, row) in m.iter_mut().enumerate() {
                row[i] += EPS;
            }
            let det = |m: &[[f64; 3]; 3]| {
                m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                    - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                    + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
            };
            let d = det(&m);
            let mut x = [0.0; 3];
            for (k, xk) in x.iter_mut().enumerate() {
                let mut mk = m;
                for i in 0..3 {
                    mk[i][k] = r[i];
                }
                *xk = det(&mk) / d;
            }
            Vec3::new(x[0], x[1], x[2])
        }
    }
}

/// Medium family bodies by family and inputs (local, before placement),
/// shared by the identical fittings of one sync.
pub(crate) type MediumCache =
    std::collections::HashMap<(ferro_core::ElementId, String), Option<ferro_core::topo::Body>>;

/// A family instance's body regenerated at the family's medium detail
/// (its `detail` forms, ADR 0013 §5) and placed like its geometry, which
/// is always regenerated at fine; `None` when the family draws the same at
/// both levels or does not regenerate.
pub(crate) fn medium_body(doc: &Document, e: &Element, cache: &mut MediumCache) -> Option<Part> {
    use ferro_core::model::family::{regenerate_family, DetailLevel};
    let fi = e.as_family_instance()?;
    let def = ferro_core::model::family_type::definition_of(doc, e)?;
    // Medium draws like fine unless some form shows at one and not the other.
    let shows =
        |f: &ferro_core::model::family::FamilyForm, d| f.detail.is_empty() || f.detail.contains(&d);
    if def
        .forms
        .iter()
        .all(|f| shows(f, DetailLevel::Medium) == shows(f, DetailLevel::Fine))
    {
        return None;
    }
    let inputs = ferro_core::model::family_type::inputs_of(doc, e);
    let key = (
        ferro_core::model::family_type::family_of(doc, e)?,
        format!("{inputs:?}"),
    );
    let local = cache
        .entry(key)
        .or_insert_with(|| {
            regenerate_family(def, &inputs, DetailLevel::Medium, None)
                .ok()
                .map(|r| r.body)
        })
        .clone()?;
    let fine = e.geometry()?;
    if local.vertex_count() >= fine.vertex_count() {
        return None;
    }
    let mut body = local;
    let host = |id| doc.get(id).and_then(|h| h.geometry().cloned());
    let (place, _) = ferro_core::model::family_instance::resolve_placement(doc, e, fi, def, &host);
    body.transform(&place?.transform);
    let mesh = ferro_core::algo::body_mesh(&body).ok()?;
    let edges = crate::visible_edges(&body)
        .into_iter()
        .map(|(a, b)| [a, b])
        .collect();
    Some((mesh, edges))
}

/// The centre line a curve's body runs along: between the effective ends,
/// tessellated for flex curves.
fn rail(doc: &Document, e: &Element, c: &MepCurve) -> Vec<Point3> {
    let (ends, _) = effective_ends(doc, e, c);
    if !is_flex(e.category) {
        return ends.to_vec();
    }
    let mut r = c.curve.tessellate();
    if let Some(f) = r.first_mut() {
        *f = ends[0];
    }
    if let Some(l) = r.last_mut() {
        *l = ends[1];
    }
    r
}

fn curve_parts(doc: &Document, e: &Element, c: &MepCurve) -> Parts {
    let rail = rail(doc, e, c);
    let coarse = lines(rail.windows(2).map(|w| [w[0], w[1]]).collect());
    let t = curve_type(doc, e);
    let size = resolve_size(t, &c.size).ok();
    let shell = |cover: Option<Covering>, grow: f64, default: [f32; 4]| {
        let cover = cover.filter(|k| k.thickness > ferro_core::math::tol::VERTEX_TOL)?;
        if e.category == Category::CableTrays {
            return None;
        }
        let r = resized(size.as_ref()?, grow * 2.0 * cover.thickness)?;
        let outline = section_outline(e.category, t, &r);
        let round = matches!(r.size, MepSize::Round { .. } | MepSize::Oval { .. });
        let part = tube(&outline, &rail, c.roll.rad(), round)?;
        Some((part, material_color(doc, cover.material).unwrap_or(default)))
    };
    let insulation = shell(
        covering(
            e,
            t.and_then(|t| t.insulation),
            keys::INSULATION_THICKNESS,
            keys::INSULATION_MATERIAL,
        ),
        1.0,
        INSULATION_COLOR,
    );
    let lining = shell(
        covering(
            e,
            t.and_then(|t| t.lining),
            keys::LINING_THICKNESS,
            keys::LINING_MATERIAL,
        ),
        -1.0,
        LINING_COLOR,
    );
    Parts {
        coarse,
        medium: None,
        insulation,
        lining,
    }
}

/// The element's covering: its stored thickness with its stored material
/// (the element's covering is written whole, so no material param means
/// none), else the type default.
fn covering(
    e: &Element,
    default: Option<Covering>,
    thickness: &str,
    material: &str,
) -> Option<Covering> {
    let t = e
        .param(thickness)
        .and_then(|v| v.as_quantity())
        .map(|q| q.1);
    let m = match e.param(material) {
        Some(ferro_core::ParamValue::ElementRef(m)) => Some(*m),
        _ => None,
    };
    match (t, default) {
        (Some(t), _) => Some(Covering {
            thickness: t,
            material: m,
        }),
        (None, Some(d)) => Some(Covering {
            thickness: d.thickness,
            material: m.or(d.material),
        }),
        (None, None) => None,
    }
}

/// `r` grown by `delta` mm across (negative shrinks); `None` when nothing
/// is left.
fn resized(r: &ResolvedSize, delta: f64) -> Option<ResolvedSize> {
    let min = ferro_core::math::tol::SHORT_CURVE_TOL;
    let size = match r.size {
        MepSize::Round { diameter } => MepSize::Round {
            diameter: r.outer.unwrap_or(diameter) + delta,
        },
        MepSize::Rectangular { width, height } => MepSize::Rectangular {
            width: width + delta,
            height: height + delta,
        },
        MepSize::Oval { mut oval } => {
            oval.width += delta;
            oval.height += delta;
            MepSize::Oval { oval }
        }
    };
    let ok = match size {
        MepSize::Round { diameter } => diameter > min,
        MepSize::Rectangular { width, height } => width.min(height) > min,
        MepSize::Oval { oval } => oval.width.min(oval.height) > min,
    };
    ok.then_some(ResolvedSize {
        size,
        rounded: false,
        inner: None,
        outer: None,
    })
}

fn material_color(doc: &Document, m: Option<ElementId>) -> Option<[f32; 4]> {
    match doc.get(m?).map(|x| &x.body) {
        Some(ElementBody::Material(mat)) => {
            let [r, g, b] = mat.color;
            Some([r, g, b, SHELL_ALPHA])
        }
        _ => None,
    }
}

/// An edges-only part; its positions are the segment ends (for bounds and
/// window selection).
fn lines(edges: Vec<[Point3; 2]>) -> Part {
    let positions: Vec<Point3> = edges.iter().flatten().copied().collect();
    let mesh = Mesh {
        normals: vec![Vec3::Z; positions.len()],
        positions,
        indices: Vec::new(),
        triangle_faces: Vec::new(),
    };
    (mesh, edges)
}

/// The side surface of `outline` (counter-clockwise in the section frame,
/// mm) swept along `rail`, rolled by `roll` radians; edges are the two end
/// outlines. `round` gives smooth normals. `None` for a rail without length.
fn tube(outline: &[Point2], rail: &[Point3], roll: f64, round: bool) -> Option<Part> {
    let n = outline.len();
    if n < 3 || rail.len() < 2 {
        return None;
    }
    let seg: Vec<Option<UnitVec3>> = rail.windows(2).map(|w| (w[1] - w[0]).normalize()).collect();
    let mut rings: Vec<Vec<Point3>> = Vec::with_capacity(rail.len());
    for (i, p) in rail.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|k| seg[k]);
        let after = seg.get(i).copied().flatten();
        let d = match (before, after) {
            (Some(a), Some(b)) => (a.as_vec() + b.as_vec()).normalize().or(Some(b)),
            (a, b) => a.or(b),
        }?;
        let (s, u) = section_frame(d, roll);
        rings.push(outline.iter().map(|q| *p + s * q.x + u * q.y).collect());
    }
    let mut mesh = Mesh::default();
    for k in 0..rings.len() - 1 {
        let (a, b) = (&rings[k], &rings[k + 1]);
        let centre = rail[k] + (rail[k + 1] - rail[k]) * 0.5;
        for j in 0..n {
            let j2 = (j + 1) % n;
            let quad = [a[j], a[j2], b[j2], b[j]];
            let out = |p: Point3, q: Point3| {
                let m = p + (q - p) * 0.5;
                (m - centre)
                    .normalize()
                    .map(|v| v.as_vec())
                    .unwrap_or(Vec3::Z)
            };
            let normals = if round {
                [
                    out(a[j], b[j]),
                    out(a[j2], b[j2]),
                    out(a[j2], b[j2]),
                    out(a[j], b[j]),
                ]
            } else {
                [out(quad[0], quad[2]); 4]
            };
            let base = mesh.positions.len() as u32;
            mesh.positions.extend(quad);
            mesh.normals.extend(normals);
            let facing = (quad[1] - quad[0]).cross(quad[2] - quad[0]);
            if facing.dot(normals[0]) >= 0.0 {
                mesh.indices.push([base, base + 1, base + 2]);
                mesh.indices.push([base, base + 2, base + 3]);
            } else {
                mesh.indices.push([base, base + 2, base + 1]);
                mesh.indices.push([base, base + 3, base + 2]);
            }
        }
    }
    let ring_edges = |r: &Vec<Point3>| (0..n).map(|j| [r[j], r[(j + 1) % n]]).collect::<Vec<_>>();
    let mut edges = ring_edges(&rings[0]);
    edges.extend(ring_edges(&rings[rings.len() - 1]));
    Some((mesh, edges))
}

/// A fitting's single-line symbol: a line from its centre to each
/// connector and a tick across each connector, as long as the connector's
/// size (at least [`MIN_TICK`]).
fn fitting_symbol(cs: &[OpenConnector]) -> Part {
    let axes: Vec<(Point3, UnitVec3)> = cs.iter().map(|c| (c.point, c.direction)).collect();
    let centre = axes_meet(&axes);
    let mut edges = Vec::new();
    for c in cs {
        if let Some(m) = centre {
            if m.distance_to(c.point) > ferro_core::math::tol::VERTEX_TOL {
                edges.push([m, c.point]);
            }
        }
        let half = c.size.max(MIN_TICK) * 0.5;
        let s = side_of(c.direction).as_vec() * half;
        edges.push([c.point - s, c.point + s]);
    }
    lines(edges)
}

/// The point nearest to every connector axis (least squares), pulled
/// slightly towards the mean of the origins so that directions the axes
/// leave free (parallel axes of a transition, the one axis of a cap, the
/// normal of a planar elbow) take the mean.
pub(crate) fn axes_meet(axes: &[(Point3, UnitVec3)]) -> Option<Point3> {
    const PULL: f64 = 1e-6;
    let first = axes.first()?.0;
    let n = axes.len() as f64;
    let mean = axes
        .iter()
        .fold(Vec3::new(0.0, 0.0, 0.0), |acc, (o, _)| acc + (*o - first))
        * (1.0 / n);
    let mean = [mean.x, mean.y, mean.z];
    // Σ (I − d dᵀ) + PULL·I and Σ (I − d dᵀ)(o − first) + PULL·mean.
    let mut m = [[0.0f64; 3]; 3];
    let mut rhs = [0.0f64; 3];
    for i in 0..3 {
        m[i][i] = PULL;
        rhs[i] = PULL * mean[i];
    }
    for (o, d) in axes {
        let d = d.as_vec();
        let d = [d.x, d.y, d.z];
        let v = *o - first;
        let v = [v.x, v.y, v.z];
        for i in 0..3 {
            for j in 0..3 {
                let p = f64::from(u8::from(i == j)) - d[i] * d[j];
                m[i][j] += p;
                rhs[i] += p * v[j];
            }
        }
    }
    let det = |a: &[[f64; 3]; 3]| {
        a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1])
            - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0])
    };
    let d0 = det(&m);
    if d0.abs() < f64::MIN_POSITIVE {
        return Some(first + Vec3::new(mean[0], mean[1], mean[2]));
    }
    let col = |k: usize| {
        let mut a = m;
        for (i, row) in a.iter_mut().enumerate() {
            row[k] = rhs[i];
        }
        det(&a) / d0
    };
    Some(first + Vec3::new(col(0), col(1), col(2)))
}

/// What colours MEP elements by system, computed once per sync.
pub(crate) struct Systems {
    membership: Option<Membership>,
    graph: BTreeMap<ElementId, Vec<ElementId>>,
}

/// The system context of `doc`; `None` when it has no system and no MEP
/// connection.
pub(crate) fn systems(doc: &Document) -> Option<Systems> {
    let has_system = doc
        .elements()
        .any(|e| matches!(e.body, ElementBody::MepSystem(_)));
    let has_rows = doc.relationships().any(|r| r.connectors.is_some());
    if !has_system && !has_rows {
        return None;
    }
    Some(Systems {
        membership: has_system.then(|| membership(doc)),
        graph: if has_rows {
            connection_graph(doc)
        } else {
            BTreeMap::new()
        },
    })
}

/// Display colour of an MEP element from its system (ADR 0019 §13): the
/// colour of its system type's material when it is a member of a system
/// (the neutral category colour when that type has none);
/// a fitting in no system takes the system type colour of the first curve
/// it connects to. `None` leaves the element's own colour.
pub(crate) fn system_color(doc: &Document, e: &Element, s: &Systems) -> Option<[f32; 4]> {
    let type_color = |t: ElementId| match doc.get(t).map(|x| &x.body) {
        Some(ElementBody::MepSystemType(st)) => match doc.get(st.material?).map(|x| &x.body) {
            Some(ElementBody::Material(mat)) => {
                let [r, g, b] = mat.color;
                Some([r, g, b, 1.0])
            }
            _ => None,
        },
        _ => None,
    };
    let member = s
        .membership
        .as_ref()
        .and_then(|m| m.system_of.get(&e.id))
        .and_then(|sys| doc.get(*sys))
        .and_then(|sys| sys.type_id);
    // The system wins for display (ADR 0019 §6): a member whose system
    // type has no material is drawn in the neutral category colour, not
    // in its own system type's.
    if let Some(t) = member {
        return Some(type_color(t).unwrap_or_else(|| crate::color::category_color(e.category)));
    }
    if !is_fitting_category(e.category) {
        return None;
    }
    s.graph.get(&e.id)?.iter().find_map(|n| {
        let st = match doc.get(*n).map(|x| &x.body) {
            Some(ElementBody::MepCurve(c)) => c.system_type?,
            _ => return None,
        };
        type_color(st)
    })
}

/// The connectors of `e` that could be open, in model coordinates: a
/// curve's two drawn ends (an open end has no fitting, so its effective
/// end is the drawn one), a fitting's or other family instance's
/// connectors.
pub(crate) fn element_connectors(doc: &Document, e: &Element) -> Vec<OpenConnector> {
    match &e.body {
        ElementBody::MepCurve(c) => {
            let Some((t0, t1)) = ferro_core::model::mep::curve::end_tangents(&c.curve) else {
                return Vec::new();
            };
            let size = resolve_size(curve_type(doc, e), &c.size)
                .map(|r| r.size)
                .unwrap_or(c.size)
                .nominal();
            vec![
                OpenConnector {
                    element: e.id,
                    index: 0,
                    point: c.curve.start(),
                    direction: -t0,
                    size,
                },
                OpenConnector {
                    element: e.id,
                    index: 1,
                    point: c.curve.end(),
                    direction: t1,
                    size,
                },
            ]
        }
        ElementBody::FamilyInstance(_) => instance_connectors(doc, e)
            .into_iter()
            .map(|c| OpenConnector {
                element: e.id,
                index: c.index,
                point: c.origin,
                direction: c.direction,
                size: c.shape.nominal(),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// `(element, connector index)` of every connector used by a connection row.
pub(crate) fn used_connectors(doc: &Document) -> BTreeSet<(ElementId, u32)> {
    let mut used = BTreeSet::new();
    for r in doc.relationships() {
        let Some(idx) = r.connectors else { continue };
        for (e, i) in r.elements.iter().zip(idx) {
            used.insert((*e, i));
        }
    }
    used
}

/// Whether `e` may have connectors worth caching.
pub(crate) fn has_connectors(e: &Element) -> bool {
    match &e.body {
        ElementBody::MepCurve(_) => true,
        ElementBody::FamilyInstance(_) => ferro_core::model::mep::is_connector_category(e.category),
        _ => false,
    }
}

/// The glyph of an open connector: a cross in the plane across its
/// direction, as wide as its size and at least `min_width` (mm; the
/// renderer passes a screen minimum converted at the connector).
pub fn open_connector_glyph(c: &OpenConnector, min_width: f64) -> [[Point3; 2]; 2] {
    let half = c.size.max(min_width) * 0.5;
    let s = side_of(c.direction).as_vec();
    let u = c.direction.as_vec().cross(s);
    let (s, u) = (s * half, u * half);
    [[c.point - s, c.point + s], [c.point - u, c.point + u]]
}
