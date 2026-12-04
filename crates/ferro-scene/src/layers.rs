//! Layer lines in a cut (ADR 0021 §3 `detail_level`, D-69): at medium and
//! fine detail a layered wall or floor cut by a section shows the boundary
//! between each pair of its `CompoundLayer`s. Bodies stay one solid; each
//! boundary is a thin ribbon surface (a wall's location curve offset to the
//! boundary, extruded over its height; a floor's horizontal plane), cut by
//! the section plane and kept only inside the element's own cut outline,
//! which already follows joins, slopes and openings.

use crate::section::section_segments;
use crate::{DisplayScene, DrawRecord};
use ferro_core::algo::Mesh;
use ferro_core::model::generate::{floor_structure, wall_layout, wall_structure};
use ferro_core::model::{Document, Element, ElementBody, ElementId};
use ferro_core::{Point3, UnitVec3, Vec3};

/// The ribbon runs past a wall's ends by this many times its thickness, so
/// mitred joins are covered before the outline trims it.
const END_REACH: f64 = 2.0;

impl DisplayScene {
    /// Layer boundary lines (model mm) of the layered walls and floors the
    /// plane through `point` with normal `normal` cuts, for elements where
    /// `skip` is false; empty without a synced document.
    pub fn layer_segments(
        &self,
        point: Point3,
        normal: UnitVec3,
        skip: impl Fn(ElementId) -> bool,
    ) -> Vec<(Point3, Point3)> {
        let Some(doc) = self.doc.as_ref() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for r in self.records.values() {
            if skip(r.element) {
                continue;
            }
            let Some(e) = doc.get(r.element) else {
                continue;
            };
            let ribbons = boundary_ribbons(doc, e, r);
            if ribbons.is_empty() {
                continue;
            }
            let outline = self.record_cut(r, point, normal);
            if outline.is_empty() {
                continue;
            }
            for ribbon in &ribbons {
                for (a, b) in join_collinear(section_segments(ribbon, point, normal)) {
                    out.extend(inside(a, b, &outline, normal));
                }
            }
        }
        out
    }

    /// The cut of one record's mesh (model mm).
    fn record_cut(&self, r: &DrawRecord, point: Point3, normal: UnitVec3) -> Vec<(Point3, Point3)> {
        let Some(m) = self.meshes.get(&r.mesh) else {
            return Vec::new();
        };
        section_segments(&m.mesh, point - r.offset, normal)
            .into_iter()
            .map(|(a, b)| (a + r.offset, b + r.offset))
            .collect()
    }
}

/// Offsets (mm from the exterior side) of the boundaries between layers of
/// thicknesses `layers`, exterior first; empty for one layer.
pub fn boundary_depths(layers: &[f64]) -> Vec<f64> {
    let mut d = 0.0;
    let mut out = Vec::new();
    for t in layers.iter().take(layers.len().saturating_sub(1)) {
        d += t;
        out.push(d);
    }
    out
}

/// `segs` with collinear pieces that share an end joined into one (the
/// cut of a ribbon crosses its triangles' diagonals).
fn join_collinear(mut segs: Vec<(Point3, Point3)>) -> Vec<(Point3, Point3)> {
    let near = |p: Point3, q: Point3| p.distance_to(q) < 1e-6;
    let collinear = |a: (Point3, Point3), b: (Point3, Point3)| {
        let (u, v) = (a.1 - a.0, b.1 - b.0);
        u.cross(v).length() <= 1e-9 * u.length() * v.length()
    };
    let mut i = 0;
    while i < segs.len() {
        let mut j = i + 1;
        let mut joined = false;
        while j < segs.len() {
            let (a, b) = (segs[i], segs[j]);
            let ends = if near(a.1, b.0) {
                Some((a.0, b.1))
            } else if near(a.1, b.1) {
                Some((a.0, b.0))
            } else if near(a.0, b.1) {
                Some((b.0, a.1))
            } else if near(a.0, b.0) {
                Some((b.1, a.1))
            } else {
                None
            };
            match ends {
                Some(e) if collinear(a, b) => {
                    segs[i] = e;
                    segs.swap_remove(j);
                    joined = true;
                }
                _ => j += 1,
            }
        }
        if !joined {
            i += 1;
        }
    }
    segs
}

/// One ribbon mesh per layer boundary of a layered wall or floor.
fn boundary_ribbons(doc: &Document, e: &Element, r: &DrawRecord) -> Vec<Mesh> {
    match &e.body {
        ElementBody::Wall(w) => {
            let st = wall_structure(doc, e);
            let layers: Vec<f64> = st.layers.iter().map(|l| l.thickness.mm()).collect();
            let depths = boundary_depths(&layers);
            if depths.is_empty() {
                return Vec::new();
            }
            let Ok(lay) = wall_layout(doc, e, w) else {
                return Vec::new();
            };
            let reach = lay.thickness() * END_REACH + 100.0;
            depths
                .iter()
                .filter_map(|d| {
                    let path = offset_path(&lay.curve.tessellate(), lay.ext - d, reach);
                    wall_ribbon(&path, lay.z0 - 1.0, lay.z1 + 1.0)
                })
                .collect()
        }
        ElementBody::Floor(_) => {
            let st = floor_structure(doc, e);
            let layers: Vec<f64> = st.layers.iter().map(|l| l.thickness.mm()).collect();
            let Some(b) = r.bounds else {
                return Vec::new();
            };
            boundary_depths(&layers)
                .iter()
                .map(|d| floor_ribbon(&b, b.max.z - d))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// `pts` (a plan polyline) moved `off` mm to its left, its ends carried on
/// by `reach` mm along their directions.
fn offset_path(pts: &[Point3], off: f64, reach: f64) -> Vec<Point3> {
    let n = pts.len();
    if n < 2 {
        return Vec::new();
    }
    let dir = |i: usize| {
        let v = pts[i + 1] - pts[i];
        let v = Vec3::new(v.x, v.y, 0.0);
        let l = v.length();
        if l > 1e-9 {
            v * (1.0 / l)
        } else {
            Vec3::X
        }
    };
    let left = |d: Vec3| Vec3::new(-d.y, d.x, 0.0);
    let mut out = Vec::with_capacity(n + 2);
    for (i, p) in pts.iter().enumerate() {
        let d = match i {
            0 => dir(0),
            _ if i == n - 1 => dir(n - 2),
            _ => {
                let s = dir(i - 1) + dir(i);
                let l = s.length();
                if l > 1e-9 {
                    s * (1.0 / l)
                } else {
                    dir(i)
                }
            }
        };
        out.push(*p + left(d) * off);
    }
    let (d0, d1) = (dir(0), dir(n - 2));
    out.insert(0, out[0] - d0 * reach);
    let last = out[out.len() - 1];
    out.push(last + d1 * reach);
    out
}

/// A vertical ribbon over `path` from `z0` to `z1`.
fn wall_ribbon(path: &[Point3], z0: f64, z1: f64) -> Option<Mesh> {
    if path.len() < 2 {
        return None;
    }
    let mut m = Mesh::default();
    for p in path {
        m.positions.push(Point3::new(p.x, p.y, z0));
        m.positions.push(Point3::new(p.x, p.y, z1));
    }
    for i in 0..path.len() as u32 - 1 {
        let (a, b, c, d) = (2 * i, 2 * i + 1, 2 * i + 2, 2 * i + 3);
        m.indices.push([a, c, d]);
        m.indices.push([a, d, b]);
    }
    Some(m)
}

/// A horizontal rectangle at `z` covering `b` with a margin.
fn floor_ribbon(b: &ferro_core::BoundingBox3, z: f64) -> Mesh {
    let (x0, y0, x1, y1) = (
        b.min.x - 100.0,
        b.min.y - 100.0,
        b.max.x + 100.0,
        b.max.y + 100.0,
    );
    Mesh {
        positions: vec![
            Point3::new(x0, y0, z),
            Point3::new(x1, y0, z),
            Point3::new(x1, y1, z),
            Point3::new(x0, y1, z),
        ],
        indices: vec![[0, 1, 2], [0, 2, 3]],
        ..Mesh::default()
    }
}

/// Two axes spanning the plane with normal `n`.
fn plane_axes(n: UnitVec3) -> (Vec3, Vec3) {
    let n = n.as_vec();
    let a = if n.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let u = a.cross(n);
    let u = u * (1.0 / u.length());
    (u, n.cross(u))
}

/// The pieces of segment `a`–`b` inside the closed `outline` (segments in
/// the same plane, normal `n`), by the even-odd rule.
pub fn inside(
    a: Point3,
    b: Point3,
    outline: &[(Point3, Point3)],
    n: UnitVec3,
) -> Vec<(Point3, Point3)> {
    let (u, v) = plane_axes(n);
    let flat = |p: Point3| {
        let d = p - Point3::ORIGIN;
        (d.dot(u), d.dot(v))
    };
    let (pa, pb) = (flat(a), flat(b));
    let edges: Vec<((f64, f64), (f64, f64))> =
        outline.iter().map(|(p, q)| (flat(*p), flat(*q))).collect();
    // Where the segment crosses the outline, as parameters along it.
    let mut ts = vec![0.0, 1.0];
    let (dx, dy) = (pb.0 - pa.0, pb.1 - pa.1);
    for (p, q) in &edges {
        let (ex, ey) = (q.0 - p.0, q.1 - p.1);
        let den = dx * ey - dy * ex;
        if den.abs() < 1e-12 {
            continue;
        }
        let (wx, wy) = (p.0 - pa.0, p.1 - pa.1);
        let t = (wx * ey - wy * ex) / den;
        let s = (wx * dy - wy * dx) / den;
        if (0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&s) {
            ts.push(t);
        }
    }
    ts.sort_by(f64::total_cmp);
    let holds = |x: f64, y: f64| {
        let mut odd = false;
        for (p, q) in &edges {
            if (p.1 > y) != (q.1 > y) {
                let cx = p.0 + (y - p.1) * (q.0 - p.0) / (q.1 - p.1);
                if cx > x {
                    odd = !odd;
                }
            }
        }
        odd
    };
    let at = |t: f64| a + (b - a) * t;
    // Kept pieces as parameter spans; touching spans merge (an outline
    // vertex on the segment splits nothing).
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for w in ts.windows(2) {
        if w[1] - w[0] < 1e-9 {
            continue;
        }
        let m = (w[0] + w[1]) * 0.5;
        if holds(pa.0 + dx * m, pa.1 + dy * m) {
            match spans.last_mut() {
                Some(last) if (last.1 - w[0]).abs() < 1e-9 => last.1 = w[1],
                _ => spans.push((w[0], w[1])),
            }
        }
    }
    spans.into_iter().map(|(t0, t1)| (at(t0), at(t1))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;
    use serde_json::{json, Value};

    fn run(s: &mut Session, tool: &str, args: Value) -> Value {
        let cmd = AnyCommand::from_tool(tool, &args).unwrap();
        s.execute(cmd, &ExecContext::user())
            .unwrap_or_else(|e| panic!("{tool}: {e:?}"))
            .output
    }

    fn id(v: &Value) -> ElementId {
        serde_json::from_value(v["element"].clone()).unwrap()
    }

    /// A level, a 20 / 260 / 20 mm wall type and one 6 m wall of it along x.
    fn layered_wall(s: &mut Session) -> ElementId {
        let l = id(&run(
            s,
            "create_level",
            json!({"name": "L", "elevation": 0}),
        ));
        let t = id(&run(
            s,
            "create_wall_type",
            json!({"name": "Ext 300", "layers": [
                {"function": "finish", "thickness": 20},
                {"function": "structure", "thickness": 260},
                {"function": "finish", "thickness": 20}]}),
        ));
        id(&run(
            s,
            "create_wall",
            json!({"start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000, "level": l, "wall_type": t}),
        ))
    }

    #[test]
    fn layers_in_a_plan_cut_of_a_three_layer_wall_are_two_lines_along_it() {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let w = layered_wall(&mut s);
        let scene = DisplayScene::from_document(s.doc());
        let z = Point3::new(0.0, 0.0, 1200.0);
        let segs = scene.layer_segments(z, UnitVec3::Z, |_| false);
        assert!(!segs.is_empty());
        // Every piece lies at a layer boundary, 130 mm either side of the
        // centre line, inside the wall's 6 m length.
        let mut ys: Vec<i64> = segs
            .iter()
            .flat_map(|(a, b)| [a, b])
            .map(|p| {
                assert!((p.z - 1200.0).abs() < 1e-6);
                assert!(p.x > -1.0 && p.x < 6001.0, "{p:?}");
                p.y.round() as i64
            })
            .collect();
        ys.sort();
        ys.dedup();
        assert_eq!(ys, vec![-130, 130]);
        let len: f64 = segs.iter().map(|(a, b)| a.distance_to(*b)).sum();
        assert!((len - 2.0 * 6000.0).abs() < 1.0, "{len}");
        // Skipped (hidden) or not cut: nothing.
        assert!(scene.layer_segments(z, UnitVec3::Z, |e| e == w).is_empty());
        let above = Point3::new(0.0, 0.0, 5000.0);
        assert!(scene
            .layer_segments(above, UnitVec3::Z, |_| false)
            .is_empty());
    }

    #[test]
    fn layers_in_a_section_across_the_wall_are_vertical_lines() {
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        layered_wall(&mut s);
        let scene = DisplayScene::from_document(s.doc());
        let segs = scene.layer_segments(Point3::new(3000.0, 0.0, 0.0), UnitVec3::X, |_| false);
        assert_eq!(segs.len(), 2, "{segs:?}");
        for (a, b) in &segs {
            assert!((a.x - 3000.0).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6);
            assert!(
                ((a.z - b.z).abs() - 3000.0).abs() < 1.0,
                "full height: {a:?} {b:?}"
            );
        }
    }

    #[test]
    fn layers_of_a_single_layer_wall_draw_nothing() {
        assert!(boundary_depths(&[200.0]).is_empty());
        assert_eq!(boundary_depths(&[20.0, 260.0, 20.0]), vec![20.0, 280.0]);
        assert!(boundary_depths(&[]).is_empty());
        let mut s = Session::new(Document::new("t"), Box::new(SequentialIds::new(1)));
        let l = id(&run(
            &mut s,
            "create_level",
            json!({"name": "L", "elevation": 0}),
        ));
        run(
            &mut s,
            "create_wall",
            json!({"start": [0, 0, 0], "end": [6000, 0, 0], "height": 3000, "level": l}),
        );
        let scene = DisplayScene::from_document(s.doc());
        assert!(scene
            .layer_segments(Point3::new(0.0, 0.0, 1200.0), UnitVec3::Z, |_| false)
            .is_empty());
    }

    #[test]
    fn layers_inside_keeps_the_part_within_the_outline_at_its_edge() {
        let sq = |x0: f64, x1: f64| {
            let p = |x: f64, y: f64| Point3::new(x, y, 0.0);
            vec![
                (p(x0, 0.0), p(x1, 0.0)),
                (p(x1, 0.0), p(x1, 100.0)),
                (p(x1, 100.0), p(x0, 100.0)),
                (p(x0, 100.0), p(x0, 0.0)),
            ]
        };
        let a = Point3::new(-50.0, 50.0, 0.0);
        let b = Point3::new(250.0, 50.0, 0.0);
        let k = inside(a, b, &sq(0.0, 200.0), UnitVec3::Z);
        assert_eq!(k.len(), 1);
        assert!(k[0].0.distance_to(Point3::new(0.0, 50.0, 0.0)) < 1e-9);
        assert!(k[0].1.distance_to(Point3::new(200.0, 50.0, 0.0)) < 1e-9);
        // Entirely outside, and a sliver just inside the tolerance edge.
        assert!(inside(
            a,
            Point3::new(-10.0, 50.0, 0.0),
            &sq(0.0, 200.0),
            UnitVec3::Z
        )
        .is_empty());
        let thin = inside(a, b, &sq(0.0, 1e-6), UnitVec3::Z);
        assert!(thin.iter().all(|(p, q)| p.distance_to(*q) < 1e-5));
    }
}
