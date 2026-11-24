//! The active 3D view's section plane in the viewport (Revit section box
//! grips): a faint outline where the plane cuts the model's bounds and a
//! grip with an arrow along the normal. Clicking the outline or the grip
//! selects the plane; dragging the grip moves it along its normal, live,
//! and writes it to the view on release (one `set_view` step). Esc cancels
//! a drag or clears the selection.

use crate::app::FerroApp;
use crate::scene;
use crate::tools::{SectionPlane, ToolKind};
use eframe::egui::{self, CursorIcon, Pos2, Rect, Sense, Shape, Stroke, Vec2};
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::math::BoundingBox3;
use ferro_core::{Document, Point3, UnitVec3, Vec3};
use ferro_snap::{Projector, Ray};

/// Pick distance to the outline, points.
const EDGE_PICK_PX: f32 = 6.0;
/// Grip radius, points.
const GRIP_R: f32 = 5.0;
/// Length of the grip's arrow, points.
const ARROW_PX: f32 = 26.0;
/// The outline extends past the model's bounds by this share of its size…
const MARGIN_SHARE: f64 = 0.05;
/// …and by at least this much, mm.
const MARGIN_MIN_MM: f64 = 200.0;

/// Viewport state of the section plane's outline and grip (app state).
#[derive(Default)]
pub struct SectionGripState {
    /// The plane was clicked: drawn stronger until Esc or a click elsewhere.
    pub(crate) selected: bool,
    /// The grip being dragged.
    pub(crate) drag: Option<SectionDrag>,
    /// Ignore the pointer until the button is released (after Esc in a drag).
    swallow: bool,
    /// Model bounds of the last document seen.
    bounds: Option<(Document, Option<BoundingBox3>)>,
}

/// A grip drag in progress.
pub(crate) struct SectionDrag {
    /// The plane when the drag started.
    start: SectionPlane,
    /// Where the pointer ray met the normal line at the start, mm along it.
    t0: f64,
    /// The plane under the pointer now (drawn and cutting live).
    pub(crate) now: SectionPlane,
}

/// The outline of a section plane: a rectangle on the plane covering the
/// model's bounds, and its centre, where the grip is (mm, model coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlaneOutline {
    /// Corners in order around the rectangle.
    pub corners: [Point3; 4],
    /// The rectangle's centre, on the plane.
    pub center: Point3,
}

/// `true` when all of `b` lies on the side of `plane` that is cut away
/// (more than `VERTEX_TOL` beyond it). A box touching the plane is not.
pub fn cut_away(plane: &SectionPlane, b: &BoundingBox3) -> bool {
    let n = plane.normal.as_vec();
    corners(b)
        .iter()
        .all(|c| n.dot(*c - plane.point) > VERTEX_TOL)
}

/// The eight corners of `b`.
fn corners(b: &BoundingBox3) -> [Point3; 8] {
    let (lo, hi) = (b.min, b.max);
    [
        Point3::new(lo.x, lo.y, lo.z),
        Point3::new(hi.x, lo.y, lo.z),
        Point3::new(lo.x, hi.y, lo.z),
        Point3::new(hi.x, hi.y, lo.z),
        Point3::new(lo.x, lo.y, hi.z),
        Point3::new(hi.x, lo.y, hi.z),
        Point3::new(lo.x, hi.y, hi.z),
        Point3::new(hi.x, hi.y, hi.z),
    ]
}

/// Two unit directions spanning `plane` (horizontal first when the plane
/// is not horizontal).
fn plane_axes(n: UnitVec3) -> (Vec3, Vec3) {
    let n = n.as_vec();
    let u = n
        .cross(Vec3::Z)
        .normalize()
        .or_else(|| n.cross(Vec3::X).normalize())
        .map(|u| u.as_vec())
        .unwrap_or(Vec3::X);
    (u, n.cross(u))
}

/// The rectangle drawn for `plane`: the model's bounds `b` projected onto
/// the plane, grown by 5 % of its size (at least 200 mm) on every side.
/// A plane outside the bounds still gets its rectangle, so it can be found.
pub fn outline(plane: &SectionPlane, b: &BoundingBox3) -> PlaneOutline {
    let n = plane.normal.as_vec();
    let on_plane = |q: Point3| q - n * n.dot(q - plane.point);
    let center = on_plane(b.center());
    let (u, v) = plane_axes(plane.normal);
    let (mut u0, mut u1, mut v0, mut v1) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
    for c in corners(b) {
        let d = c - center;
        let (a, e) = (d.dot(u), d.dot(v));
        u0 = u0.min(a);
        u1 = u1.max(a);
        v0 = v0.min(e);
        v1 = v1.max(e);
    }
    let mu = ((u1 - u0) * MARGIN_SHARE).max(MARGIN_MIN_MM);
    let mv = ((v1 - v0) * MARGIN_SHARE).max(MARGIN_MIN_MM);
    let (u0, u1, v0, v1) = (u0 - mu, u1 + mu, v0 - mv, v1 + mv);
    let at = |a: f64, e: f64| center + u * a + v * e;
    PlaneOutline {
        corners: [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)],
        center,
    }
}

/// Where `ray` passes closest to the line through `c` along `n`, in mm
/// along `n` from `c`. `None` when the ray runs along the line (looking
/// straight along the normal), where dragging cannot tell a distance.
pub fn along_normal(c: Point3, n: UnitVec3, ray: &Ray) -> Option<f64> {
    let (d, r) = (n.as_vec(), ray.dir.as_vec());
    let w = ray.origin - c;
    let (dr, dw, rw) = (d.dot(r), d.dot(w), r.dot(w));
    let den = 1.0 - dr * dr;
    (den > 1e-6).then(|| (dw - dr * rw) / den)
}

/// `plane` moved by `d` mm along its normal.
pub fn moved(plane: &SectionPlane, d: f64) -> SectionPlane {
    SectionPlane {
        point: plane.point + plane.normal.as_vec() * d,
        normal: plane.normal,
    }
}

/// `v` scaled to length 1; `None` when it is shorter than 1 point.
fn unit(v: Vec2) -> Option<Vec2> {
    (v.length() >= 1.0).then(|| v.normalized())
}

/// Distance from `p` to the segment `a`–`b`, points.
fn segment_distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 > 0.0 {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    p.distance(a + ab * t)
}

impl FerroApp {
    /// The section plane being dragged, which cuts the view live.
    pub(crate) fn section_drag_preview(&self) -> Option<SectionPlane> {
        self.section_grip.drag.as_ref().map(|d| d.now)
    }

    /// Model bounds, recomputed only when the document changed.
    fn model_bounds(&mut self) -> Option<BoundingBox3> {
        let doc = self.session.doc();
        match &self.section_grip.bounds {
            Some((d, b)) if scene::same_doc(d, doc) => *b,
            _ => {
                let b = scene::doc_bounds(doc);
                self.section_grip.bounds = Some((doc.clone(), b));
                b
            }
        }
    }
}

/// Draw the active 3D view's section plane and handle its grip. Called by
/// the viewport after the edit handles (`others_busy` = they have the
/// pointer). Returns `true` while the outline or grip has the pointer, so
/// tools and picking ignore it.
pub fn section_grip(app: &mut FerroApp, ui: &mut egui::Ui, rect: Rect, others_busy: bool) -> bool {
    let ctx = ui.ctx().clone();
    let (pointer, down, clicked, esc) = ctx.input(|i| {
        (
            i.pointer.latest_pos(),
            i.pointer.primary_down(),
            i.pointer.primary_clicked(),
            i.key_pressed(egui::Key::Escape),
        )
    });
    if app.section_grip.swallow {
        if !down {
            app.section_grip.swallow = false;
        }
        return true;
    }
    let plane = app
        .section_state()
        .filter(|s| s.shown)
        .and_then(|s| s.plane)
        .filter(|_| app.tool.kind != ToolKind::Section);
    let Some(plane) = plane else {
        app.section_grip.drag = None;
        app.section_grip.selected = false;
        return false;
    };
    let Some(bounds) = app.model_bounds() else {
        app.section_grip.drag = None;
        return false;
    };
    let interactive = !others_busy
        && app.tool.kind == ToolKind::Select
        && !app.tool.is_active()
        && app.editing.is_none();
    let fc = app.frame_camera(rect);
    let painter = ui.painter_at(rect);
    let accent = crate::theme::of_painter(&painter).accent;

    // A drag owns the pointer until release; Esc cancels it.
    if let Some(d) = &mut app.section_grip.drag {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        if let Some(t) = pointer
            .map(|p| fc.ray([p.x, p.y]))
            .and_then(|r| along_normal(d.start.point, d.start.normal, &r))
        {
            d.now = moved(&d.start, t - d.t0);
        }
        if esc {
            app.section_grip.drag = None;
            app.section_grip.swallow = down;
        } else if !down {
            if let Some(d) = app.section_grip.drag.take() {
                if d.now.point.distance_to(d.start.point) > VERTEX_TOL
                    && app.set_view_section(Some(d.now))
                {
                    app.say("Section plane moved (Undo puts it back)", false);
                }
            }
        }
        ctx.request_repaint();
    }
    let dragging = app.section_grip.drag.is_some();
    let shown = app.section_drag_preview().unwrap_or(plane);
    let o = outline(&shown, &bounds);

    let pts: Vec<Option<Pos2>> = o
        .corners
        .iter()
        .map(|c| fc.project(*c).map(|q| Pos2::new(q[0], q[1])))
        .collect();
    let edges: Vec<(Pos2, Pos2)> = (0..4)
        .filter_map(|i| Some((pts[i]?, pts[(i + 1) % 4]?)))
        .collect();
    let edge_hot = interactive
        && !dragging
        && pointer.is_some_and(|p| {
            rect.contains(p)
                && edges
                    .iter()
                    .any(|(a, b)| segment_distance(p, *a, *b) <= EDGE_PICK_PX)
        });

    // Grip at the centre, with an arrow towards the cut-away side.
    let center = fc.project(o.center).map(|q| Pos2::new(q[0], q[1]));
    let mut grip_hot = false;
    if let Some(c) = center.filter(|c| rect.shrink(2.0).contains(*c)) {
        let reach = (app.camera.distance * 0.05).max(100.0);
        let tip = fc
            .project(o.center + shown.normal.as_vec() * reach)
            .map(|q| Pos2::new(q[0], q[1]))
            .and_then(|t| unit(t - c))
            .map(|dir| c + dir * ARROW_PX);
        if interactive || dragging {
            let mut area = Rect::from_center_size(c, Vec2::splat(GRIP_R * 2.0 + 8.0));
            if let Some(t) = tip {
                area = area.union(Rect::from_center_size(t, Vec2::splat(10.0)));
            }
            let resp = ui
                .interact(
                    area,
                    ui.scope_id().with("section_grip"),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::Grab)
                .on_hover_text("Section plane: drag along the arrow to move it");
            grip_hot = resp.hovered() || resp.dragged() || dragging;
            if resp.clicked() {
                app.section_grip.selected = true;
            }
            if resp.drag_started() && !dragging {
                let t0 = resp
                    .interact_pointer_pos()
                    .or(pointer)
                    .map(|p| fc.ray([p.x, p.y]))
                    .and_then(|r| along_normal(plane.point, plane.normal, &r));
                match t0 {
                    Some(t0) => {
                        app.section_grip.selected = true;
                        app.section_grip.drag = Some(SectionDrag {
                            start: plane,
                            t0,
                            now: plane,
                        });
                    }
                    None => app.say("Turn the view to drag the section plane", false),
                }
            }
        }
        let hot = grip_hot || app.section_grip.selected;
        let stroke = Stroke::new(if hot { 2.0 } else { 1.5 }, accent);
        if let Some(t) = tip {
            painter.line_segment([c, t], stroke);
            if let Some(dir) = unit(t - c) {
                let side = Vec2::new(-dir.y, dir.x) * 4.0;
                painter.add(Shape::convex_polygon(
                    vec![t + dir * 6.0, t + side, t - side],
                    accent,
                    Stroke::NONE,
                ));
            }
        }
        let fill = if hot {
            accent
        } else {
            ui.visuals().extreme_bg_color
        };
        painter.circle(c, GRIP_R, fill, stroke);
    }

    if edge_hot && clicked {
        app.section_grip.selected = true;
    } else if interactive && clicked && !grip_hot && pointer.is_some_and(|p| rect.contains(p)) {
        app.section_grip.selected = false;
    }
    if esc && !dragging {
        app.section_grip.selected = false;
    }
    let strong = app.section_grip.selected || edge_hot || grip_hot;
    if pts.iter().all(|p| p.is_some()) {
        let poly: Vec<Pos2> = pts.iter().flatten().copied().collect();
        painter.add(Shape::convex_polygon(
            poly,
            accent.gamma_multiply(if strong { 0.10 } else { 0.05 }),
            Stroke::NONE,
        ));
    }
    let edge_stroke = Stroke::new(
        if strong { 1.5 } else { 1.0 },
        accent.gamma_multiply(if strong { 0.9 } else { 0.45 }),
    );
    for (a, b) in &edges {
        painter.line_segment([*a, *b], edge_stroke);
    }
    if edge_hot {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
    }
    dragging || grip_hot || edge_hot
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bb(min: [f64; 3], max: [f64; 3]) -> BoundingBox3 {
        BoundingBox3 {
            min: Point3::new(min[0], min[1], min[2]),
            max: Point3::new(max[0], max[1], max[2]),
        }
    }

    fn plane(p: [f64; 3], n: UnitVec3) -> SectionPlane {
        SectionPlane {
            point: Point3::new(p[0], p[1], p[2]),
            normal: n,
        }
    }

    #[test]
    fn cut_away_needs_the_whole_box_beyond_the_plane() {
        let s = plane([0.0, 8355.0, 0.0], UnitVec3::Y);
        assert!(cut_away(
            &s,
            &bb([0.0, 9000.0, 0.0], [1000.0, 10_000.0, 1000.0])
        ));
        assert!(!cut_away(
            &s,
            &bb([0.0, 8000.0, 0.0], [1000.0, 9000.0, 1000.0])
        ));
        assert!(!cut_away(
            &s,
            &bb([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0])
        ));
        // The other side is cut away when the normal flips.
        let f = plane([0.0, 8355.0, 0.0], -UnitVec3::Y);
        assert!(cut_away(&f, &bb([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0])));
    }

    #[test]
    fn cut_away_degenerate_and_tolerance_edge() {
        let s = plane([0.0, 0.0, 1000.0], UnitVec3::Z);
        // A flat box lying on the plane is not cut away…
        assert!(!cut_away(&s, &bb([0.0, 0.0, 1000.0], [10.0, 10.0, 1000.0])));
        // …nor one within VERTEX_TOL beyond it…
        let z = 1000.0 + VERTEX_TOL * 0.5;
        assert!(!cut_away(&s, &bb([0.0, 0.0, z], [10.0, 10.0, z + 5.0])));
        // …but one clearly beyond it is, even a single point.
        let z = 1000.0 + VERTEX_TOL * 2.0;
        assert!(cut_away(&s, &bb([0.0, 0.0, z], [0.0, 0.0, z])));
    }

    #[test]
    fn outline_covers_the_bounds_on_the_plane() {
        let b = bb([0.0, 0.0, 0.0], [10_000.0, 20_000.0, 3000.0]);
        let s = plane([0.0, 8355.0, 0.0], UnitVec3::Y);
        let o = outline(&s, &b);
        for c in o.corners.iter().chain([&o.center]) {
            assert!((c.y - 8355.0).abs() < 1e-9, "on the plane: {c:?}");
        }
        assert!((o.center.x - 5000.0).abs() < 1e-9 && (o.center.z - 1500.0).abs() < 1e-9);
        let xs: Vec<f64> = o.corners.iter().map(|c| c.x).collect();
        let zs: Vec<f64> = o.corners.iter().map(|c| c.z).collect();
        let (x0, x1) = (
            xs.iter().cloned().fold(f64::MAX, f64::min),
            xs.iter().cloned().fold(f64::MIN, f64::max),
        );
        let (z0, z1) = (
            zs.iter().cloned().fold(f64::MAX, f64::min),
            zs.iter().cloned().fold(f64::MIN, f64::max),
        );
        assert!(
            (x0 + 500.0).abs() < 1e-9 && (x1 - 10_500.0).abs() < 1e-9,
            "{x0} {x1}"
        );
        assert!(
            (z0 + 200.0).abs() < 1e-9 && (z1 - 3200.0).abs() < 1e-9,
            "{z0} {z1}"
        );
        // A plane outside the bounds still gets its rectangle.
        let far = outline(&plane([0.0, 50_000.0, 0.0], UnitVec3::Y), &b);
        assert!((far.center.y - 50_000.0).abs() < 1e-9);
    }

    #[test]
    fn outline_degenerate_bounds_and_slanted_planes() {
        // A single point gets the minimum margin square.
        let p = bb([100.0, 100.0, 100.0], [100.0, 100.0, 100.0]);
        let o = outline(&plane([0.0, 0.0, 0.0], UnitVec3::Z), &p);
        let side = o.corners[0].distance_to(o.corners[1]);
        assert!((side - 2.0 * MARGIN_MIN_MM).abs() < 1e-9, "{side}");
        assert!(o.center.z.abs() < 1e-9);
        // A slanted plane: corners stay on it.
        let n = Vec3::new(1.0, 1.0, 1.0).normalize().unwrap();
        let s = SectionPlane {
            point: Point3::new(500.0, 0.0, 0.0),
            normal: n,
        };
        let o = outline(&s, &bb([0.0, 0.0, 0.0], [1000.0, 1000.0, 1000.0]));
        for c in o.corners {
            assert!(n.as_vec().dot(c - s.point).abs() < 1e-6);
        }
    }

    #[test]
    fn dragging_follows_the_normal_and_refuses_looking_along_it() {
        let c = Point3::new(0.0, 1000.0, 0.0);
        // A ray across the normal line at y = 1500.
        let r = Ray {
            origin: Point3::new(-5000.0, 1500.0, 2000.0),
            dir: UnitVec3::X,
        };
        let t = along_normal(c, UnitVec3::Y, &r).unwrap();
        assert!((t - 500.0).abs() < 1e-9, "{t}");
        let m = moved(
            &SectionPlane {
                point: c,
                normal: UnitVec3::Y,
            },
            t,
        );
        assert!(m.point.is_almost_equal(Point3::new(0.0, 1500.0, 0.0)));
        // Looking straight along the normal: no distance.
        let along = Ray {
            origin: Point3::new(0.0, -5000.0, 0.0),
            dir: UnitVec3::Y,
        };
        assert!(along_normal(c, UnitVec3::Y, &along).is_none());
        // Nearly along it, just past the tolerance, still works.
        let d = Vec3::new(0.01, 1.0, 0.0).normalize().unwrap();
        let near = Ray {
            origin: Point3::new(-10.0, 0.0, 0.0),
            dir: d,
        };
        assert!(along_normal(c, UnitVec3::Y, &near).is_some());
    }
}
