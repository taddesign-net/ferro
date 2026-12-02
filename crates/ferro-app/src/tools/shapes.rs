//! Shape helpers of the SketchUp tool gaps (ADR 0030 §8): tool variants
//! cycled by Tab, rotated rectangles, regular polygons, Freehand strokes,
//! Flip Along, Paint replace-all and Tape rescale. Pure functions of their
//! inputs; the tools in `mod.rs` turn them into one command.

use super::draw_plane::DrawPlane;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::{keys, Document, ElementId, ParamValue};
use ferro_core::ops::commands::SetParameter;
use ferro_core::ops::datum_commands::{CreateReferenceLine, CreateReferencePoint};
use ferro_core::ops::form_commands::ScaleElements;
use ferro_core::ops::mirror_align_commands::{MirrorElements, MirrorPlane};
use ferro_core::{AnyCommand, Point3, Vec3};

/// The key and label of a drawing method run by the tool's own state
/// (Rotated Rectangle, regular Polygon, Arc variants by Tab).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MethodName {
    /// Stable key `<tool>.<method>`, remembered like a method key.
    pub key: &'static str,
    /// Label shown in the prompt.
    pub label: &'static str,
}

/// Rectangle: two corners, or three points (rotated: an edge, then the depth).
pub const RECTANGLE_METHODS: [MethodName; 2] = [
    MethodName {
        key: "rectangle.corners",
        label: "2 corners",
    },
    MethodName {
        key: "rectangle.rotated",
        label: "Rotated, 3 points",
    },
];

/// Polygon: points, or regular with N sides inscribed in / circumscribed
/// about the radius.
pub const POLYGON_METHODS: [MethodName; 3] = [
    MethodName {
        key: "polygon.points",
        label: "Points",
    },
    MethodName {
        key: "polygon.inscribed",
        label: "Regular, inscribed",
    },
    MethodName {
        key: "polygon.circumscribed",
        label: "Regular, circumscribed",
    },
];

/// Sides of a regular polygon until `Ns` is typed (SketchUp's default).
pub const DEFAULT_SIDES: u32 = 6;

/// Spacing of Freehand samples along the stroke, mm.
pub const FREEHAND_STEP: f64 = 20.0;

/// Freehand points closer than this to the simplified stroke are dropped, mm.
pub const FREEHAND_TOL: f64 = 2.0;

/// `Ns` typed in the value box: a count of 3 to 360 (sides or segments).
pub fn parse_count(text: &str) -> Option<u32> {
    let n: u32 = text.trim().strip_suffix(['s', 'S'])?.trim().parse().ok()?;
    (3..=360).contains(&n).then_some(n)
}

/// The rectangle with edge `a`→`b` and its depth through `c` (projected
/// across the edge in `plane`), wound counter-clockwise about the plane's
/// normal. `None` when the edge or the depth is under 1 mm.
pub fn rotated_rectangle(
    plane: &DrawPlane,
    a: Point3,
    b: Point3,
    c: Point3,
) -> Option<[Point3; 4]> {
    let n = plane.n.as_vec();
    let e = b - a;
    let e = e - n * e.dot(n);
    if e.length() < 1.0 {
        return None;
    }
    let eu = e.normalize()?.as_vec();
    let w = c - b;
    let w = w - n * w.dot(n);
    let w = w - eu * w.dot(eu);
    if w.length() < 1.0 {
        return None;
    }
    let b = a + e;
    let pts = [a, b, b + w, a + w];
    Some(if e.cross(w).dot(n) < 0.0 {
        [pts[3], pts[2], pts[1], pts[0]]
    } else {
        pts
    })
}

/// The rectangle of [`rotated_rectangle`] with its depth set to `depth` mm
/// on the side of `c`.
pub fn rotated_rectangle_depth(
    plane: &DrawPlane,
    a: Point3,
    b: Point3,
    c: Point3,
    depth: f64,
) -> Option<[Point3; 4]> {
    let n = plane.n.as_vec();
    let eu = (b - a).normalize()?.as_vec();
    let side = n.cross(eu);
    let s = if (c - b).dot(side) < 0.0 { -1.0 } else { 1.0 };
    rotated_rectangle(plane, a, b, b + side * (s * depth))
}

/// The `sides` corners of a regular polygon centred on `c` in `plane`,
/// counter-clockwise about its normal. `toward` sets the radius and the
/// direction of the first corner (inscribed) or of the first edge's middle
/// (circumscribed: the radius is the distance to the edges). `None` under
/// 1 mm or below three sides.
pub fn regular_polygon(
    plane: &DrawPlane,
    c: Point3,
    toward: Point3,
    sides: u32,
    circumscribed: bool,
) -> Option<Vec<Point3>> {
    let n = plane.n.as_vec();
    let d = toward - c;
    let d = d - n * d.dot(n);
    regular_polygon_radius(plane, c, d, d.length(), sides, circumscribed)
}

/// [`regular_polygon`] with the radius `r` mm and the first direction `dir`
/// (in the plane; the plane's u axis when it is zero).
pub fn regular_polygon_radius(
    plane: &DrawPlane,
    c: Point3,
    dir: Vec3,
    r: f64,
    sides: u32,
    circumscribed: bool,
) -> Option<Vec<Point3>> {
    if sides < 3 || r < 1.0 {
        return None;
    }
    let n = plane.n.as_vec();
    let u = (dir - n * dir.dot(n))
        .normalize()
        .map(|x| x.as_vec())
        .unwrap_or(plane.u);
    let v = n.cross(u);
    let step = std::f64::consts::TAU / sides as f64;
    let (r, start) = if circumscribed {
        (r / (step / 2.0).cos(), -step / 2.0)
    } else {
        (r, 0.0)
    };
    Some(
        (0..sides)
            .map(|i| {
                let a = start + step * i as f64;
                c + u * (r * a.cos()) + v * (r * a.sin())
            })
            .collect(),
    )
}

/// Add the cursor point `p` to a Freehand stroke when it is at least
/// [`FREEHAND_STEP`] from the last sample. Returns whether it was added.
pub fn freehand_sample(stroke: &mut Vec<Point3>, p: Point3) -> bool {
    match stroke.last() {
        Some(l) if l.distance_to(p) < FREEHAND_STEP => false,
        _ => {
            stroke.push(p);
            true
        }
    }
}

/// The stroke without the points that lie within `tol` mm of the line
/// through their neighbours kept (Ramer-Douglas-Peucker). The ends stay.
pub fn simplify(pts: &[Point3], tol: f64) -> Vec<Point3> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0usize, pts.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        if j <= i + 1 {
            continue;
        }
        let (a, b) = (pts[i], pts[j]);
        let ab = b - a;
        let len2 = ab.length_squared();
        let far = (i + 1..j)
            .map(|k| {
                let p = pts[k];
                let d = if len2 < VERTEX_TOL * VERTEX_TOL {
                    p.distance_to(a)
                } else {
                    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
                    (a + ab * t).distance_to(p)
                };
                (k, d)
            })
            .fold((i, -1.0), |m, x| if x.1 > m.1 { x } else { m });
        if far.1 > tol {
            keep[far.0] = true;
            stack.push((i, far.0));
            stack.push((far.0, j));
        }
    }
    pts.iter()
        .zip(keep)
        .filter_map(|(p, k)| k.then_some(*p))
        .collect()
}

/// The centre of the bounding box of `elements`' geometry, mm.
pub fn bounds_centre(doc: &Document, elements: &[ElementId]) -> Option<Point3> {
    let mut lo = Point3::new(f64::MAX, f64::MAX, f64::MAX);
    let mut hi = Point3::new(f64::MIN, f64::MIN, f64::MIN);
    let mut any = false;
    for e in elements {
        let Some(body) = doc.get(*e).and_then(|x| x.geometry()) else {
            continue;
        };
        for (_, p) in body.vertices() {
            any = true;
            lo = Point3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Point3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
    }
    any.then(|| {
        Point3::new(
            (lo.x + hi.x) / 2.0,
            (lo.y + hi.y) / 2.0,
            (lo.z + hi.z) / 2.0,
        )
    })
}

/// Flip Along the red (0), green (1) or blue (2) axis of `frame` (the
/// view's axis frame; `None`: model X, Y, Z): mirror the elements with
/// geometry about the plane through their bounding-box centre across that
/// axis (SketchUp *Flip Along*).
pub fn flip_along(
    doc: &Document,
    elements: &[ElementId],
    axis: usize,
    frame: Option<&ferro_core::geom::Plane>,
) -> Result<AnyCommand, String> {
    let mut els: Vec<ElementId> = elements
        .iter()
        .copied()
        .filter(|e| doc.get(*e).is_some_and(|x| x.geometry().is_some()))
        .collect();
    els.sort();
    if els.is_empty() {
        return Err("Select the elements to flip first".into());
    }
    let normal = match axis {
        0 => ferro_snap::Axis::X,
        1 => ferro_snap::Axis::Y,
        2 => ferro_snap::Axis::Z,
        _ => return Err("flip along red, green or blue".into()),
    }
    .dir_in(frame)
    .as_vec();
    let point = bounds_centre(doc, &els).ok_or("the selection has no geometry")?;
    Ok(MirrorElements {
        elements: els,
        plane: Some(MirrorPlane { point, normal }),
        axis: None,
        copy: false,
    }
    .into())
}

/// The material assigned to `element`, if any.
pub fn material_of(doc: &Document, element: ElementId) -> Option<ElementId> {
    match doc.get(element)?.param(keys::MATERIAL)? {
        ParamValue::ElementRef(m) => Some(*m),
        _ => None,
    }
}

/// Paint with Shift: `material` on every element that has the clicked
/// element's material (only the clicked one when it has none).
pub fn paint_replace_all(
    doc: &Document,
    clicked: ElementId,
    material: ElementId,
) -> Vec<AnyCommand> {
    let targets: Vec<ElementId> = match material_of(doc, clicked) {
        Some(old) => {
            let mut v: Vec<ElementId> = doc
                .elements()
                .filter(|e| material_of(doc, e.id) == Some(old))
                .map(|e| e.id)
                .collect();
            v.sort();
            v
        }
        None => vec![clicked],
    };
    targets
        .into_iter()
        .filter(|e| material_of(doc, *e) != Some(material))
        .map(|element| {
            SetParameter {
                element,
                key: keys::MATERIAL.into(),
                value: ParamValue::ElementRef(material),
            }
            .into()
        })
        .collect()
}

/// Tape rescale (SketchUp): a length typed after a measurement scales
/// `forms` about the measurement's start so the measured distance becomes
/// `length` mm.
pub fn rescale(
    forms: &[ElementId],
    measured: (Point3, Point3),
    length: f64,
) -> Result<AnyCommand, String> {
    let d = measured.0.distance_to(measured.1);
    if d < 1.0 {
        return Err("measure a distance of at least 1 mm first".into());
    }
    if !length.is_finite() || length < 1.0 {
        return Err("type the new length, at least 1 mm".into());
    }
    if forms.is_empty() {
        return Err("Rescale works on Forms: edit a Form or select Forms, then measure".into());
    }
    let mut els = forms.to_vec();
    els.sort();
    Ok(ScaleElements {
        elements: els,
        center: measured.0,
        factor: Some(length / d),
        factors: None,
    }
    .into())
}

/// Tape guide (SketchUp; ADR 0030 amendment 1 §8): measured from an edge
/// along `edge`, a reference line through `to` parallel to it; from a
/// point, a reference point at `to`. `None` under 1 mm.
pub fn tape_guide(from: Point3, edge: Option<Vec3>, to: Point3) -> Option<AnyCommand> {
    if from.distance_to(to) < 1.0 {
        return None;
    }
    Some(match edge.and_then(|d| d.normalize()) {
        Some(d) => CreateReferenceLine {
            origin: Some(to),
            direction: Some(d.as_vec()),
            points: None,
            name: None,
        }
        .into(),
        None => CreateReferencePoint {
            point: Some(to),
            name: None,
        }
        .into(),
    })
}

/// Where a Tape guide `length` mm away lands: across the edge (toward the
/// cursor) when measured from an edge, else along `from` → cursor.
pub fn tape_offset(
    from: Point3,
    edge: Option<Vec3>,
    cursor: Point3,
    length: f64,
) -> Option<Point3> {
    let mut d = cursor - from;
    if let Some(e) = edge.and_then(|e| e.normalize()) {
        d = d - e.as_vec() * d.dot(e.as_vec());
    }
    Some(from + d.normalize()?.as_vec() * length)
}

/// Protractor: the signed angle from `reference` to `p` about `centre` in
/// the plane of normal `n`, radians, snapped to 15° within 1.5°.
pub fn protractor_angle(n: Vec3, centre: Point3, reference: Point3, p: Point3) -> Option<f64> {
    let flat = |q: Point3| {
        let d = q - centre;
        d - n * d.dot(n)
    };
    let (a, b) = (
        flat(reference).normalize()?.as_vec(),
        flat(p).normalize()?.as_vec(),
    );
    let angle = a.cross(b).dot(n).atan2(a.dot(b));
    let step = 15f64.to_radians();
    let snapped = (angle / step).round() * step;
    Some(if (angle - snapped).abs() < 1.5f64.to_radians() {
        snapped
    } else {
        angle
    })
}

/// Protractor guide: the reference line through `centre` at `angle`
/// radians from `reference`, turning about `n` (counter-clockwise).
pub fn protractor_guide(
    n: Vec3,
    centre: Point3,
    reference: Point3,
    angle: f64,
) -> Option<AnyCommand> {
    let n = n.normalize()?.as_vec();
    let d = reference - centre;
    let a = (d - n * d.dot(n)).normalize()?.as_vec();
    let b = n.cross(a);
    let dir = a * angle.cos() + b * angle.sin();
    Some(
        CreateReferenceLine {
            origin: Some(centre),
            direction: Some(dir),
            points: None,
            name: None,
        }
        .into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::UnitVec3;

    fn ground() -> DrawPlane {
        DrawPlane::horizontal(0.0, None)
    }

    fn close(a: Point3, b: Point3) -> bool {
        a.distance_to(b) < 1e-6
    }

    #[test]
    fn counts_parse_only_from_3_to_360() {
        assert_eq!(parse_count("6s"), Some(6));
        assert_eq!(parse_count(" 24S "), Some(24));
        assert_eq!(parse_count("2s"), None);
        assert_eq!(parse_count("361s"), None);
        assert_eq!(parse_count("6"), None);
        assert_eq!(parse_count("s"), None);
        assert_eq!(parse_count("1.5s"), None);
    }

    #[test]
    fn rotated_rectangle_follows_its_first_edge() {
        let a = Point3::new(0.0, 0.0, 0.0);
        let b = Point3::new(3000.0, 4000.0, 0.0);
        let c = Point3::new(3000.0 - 800.0, 4000.0 + 600.0, 0.0);
        let r = rotated_rectangle(&ground(), a, b, c).expect("rectangle");
        let e1 = r[1] - r[0];
        let e2 = r[2] - r[1];
        assert!(e1.dot(e2).abs() < 1e-6, "right angle");
        assert!((e1.length() - 5000.0).abs() < 1e-6 || (e2.length() - 5000.0).abs() < 1e-6);
        assert!(
            (e1.length() * e2.length() - 5000.0 * 1000.0).abs() < 1e-3,
            "area 5 m × 1 m"
        );
        assert!(e1.cross(e2).z > 0.0, "counter-clockwise from above");
    }

    #[test]
    fn rotated_rectangle_on_either_side_winds_the_same_way() {
        let (a, b) = (Point3::new(0.0, 0.0, 0.0), Point3::new(1000.0, 0.0, 0.0));
        for c in [
            Point3::new(1000.0, 500.0, 0.0),
            Point3::new(1000.0, -500.0, 0.0),
        ] {
            let r = rotated_rectangle(&ground(), a, b, c).expect("rectangle");
            assert!((r[1] - r[0]).cross(r[2] - r[1]).z > 0.0);
        }
    }

    #[test]
    fn rotated_rectangle_degenerate_is_refused() {
        let a = Point3::new(0.0, 0.0, 0.0);
        assert!(rotated_rectangle(&ground(), a, a, Point3::new(0.0, 100.0, 0.0)).is_none());
        let b = Point3::new(1000.0, 0.0, 0.0);
        assert!(rotated_rectangle(&ground(), a, b, Point3::new(2000.0, 0.5, 0.0)).is_none());
        // Height off the plane does not count as depth.
        assert!(rotated_rectangle(&ground(), a, b, Point3::new(1000.0, 0.0, 900.0)).is_none());
    }

    #[test]
    fn rotated_rectangle_typed_depth_keeps_the_cursor_side() {
        let (a, b) = (Point3::new(0.0, 0.0, 0.0), Point3::new(2000.0, 0.0, 0.0));
        let r = rotated_rectangle_depth(&ground(), a, b, Point3::new(0.0, -10.0, 0.0), 750.0)
            .expect("rectangle");
        let ys: Vec<f64> = r.iter().map(|p| p.y).collect();
        assert!(ys.iter().any(|y| (y + 750.0).abs() < 1e-6), "{ys:?}");
    }

    #[test]
    fn rotated_rectangle_on_a_vertical_face_stays_in_it() {
        let plane = DrawPlane::on_face(Point3::new(0.0, 0.0, 0.0), UnitVec3::Y, None);
        let r = rotated_rectangle(
            &plane,
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1000.0, 0.0, 1000.0),
            Point3::new(0.0, 0.0, 2000.0),
        )
        .expect("rectangle");
        assert!(r.iter().all(|p| p.y.abs() < 1e-9));
    }

    #[test]
    fn rotated_rectangle_at_5_km_keeps_its_size() {
        let o = Point3::new(5.0e6, 5.0e6, 0.0);
        let r = rotated_rectangle(
            &ground(),
            o,
            o + Vec3::new(1000.0, 1000.0, 0.0),
            o + Vec3::new(0.0, 2000.0, 0.0),
        )
        .expect("rectangle");
        let e = (r[1] - r[0]).length() * (r[2] - r[1]).length();
        assert!((e - 2.0e6).abs() < 1e-3, "√2 m × √2 m, {e}");
    }

    #[test]
    fn inscribed_hexagon_has_a_corner_at_the_cursor() {
        let c = Point3::new(0.0, 0.0, 0.0);
        let p =
            regular_polygon(&ground(), c, Point3::new(0.0, 1000.0, 0.0), 6, false).expect("hex");
        assert_eq!(p.len(), 6);
        assert!(close(p[0], Point3::new(0.0, 1000.0, 0.0)));
        assert!(p.iter().all(|q| (q.distance_to(c) - 1000.0).abs() < 1e-6));
        let e = (p[1] - p[0]).cross(p[2] - p[1]);
        assert!(e.z > 0.0, "counter-clockwise");
    }

    #[test]
    fn circumscribed_square_has_its_edges_at_the_radius() {
        let c = Point3::new(0.0, 0.0, 0.0);
        let p =
            regular_polygon(&ground(), c, Point3::new(500.0, 0.0, 0.0), 4, true).expect("square");
        let mid = Point3::new((p[0].x + p[1].x) / 2.0, (p[0].y + p[1].y) / 2.0, 0.0);
        assert!(close(mid, Point3::new(500.0, 0.0, 0.0)), "{p:?}");
        assert!(p
            .iter()
            .all(|q| (q.distance_to(c) - 500.0 * 2f64.sqrt()).abs() < 1e-6));
    }

    #[test]
    fn regular_polygon_degenerate_is_refused() {
        let c = Point3::new(0.0, 0.0, 0.0);
        assert!(regular_polygon(&ground(), c, c, 6, false).is_none());
        assert!(regular_polygon(&ground(), c, Point3::new(100.0, 0.0, 0.0), 2, false).is_none());
        assert!(regular_polygon(&ground(), c, Point3::new(0.4, 0.0, 0.0), 6, false).is_none());
    }

    #[test]
    fn regular_polygon_by_radius_without_direction_uses_the_plane_axis() {
        let c = Point3::new(10.0, 0.0, 0.0);
        let p = regular_polygon_radius(&ground(), c, Vec3::ZERO, 200.0, 3, false).expect("tri");
        assert!(close(p[0], Point3::new(210.0, 0.0, 0.0)));
    }

    #[test]
    fn freehand_samples_every_step() {
        let mut s = Vec::new();
        assert!(freehand_sample(&mut s, Point3::new(0.0, 0.0, 0.0)));
        assert!(!freehand_sample(
            &mut s,
            Point3::new(FREEHAND_STEP / 2.0, 0.0, 0.0)
        ));
        assert!(freehand_sample(
            &mut s,
            Point3::new(FREEHAND_STEP, 0.0, 0.0)
        ));
        assert_eq!(s.len(), 2);
    }

    #[test]
    fn simplify_drops_collinear_and_keeps_corners() {
        let mut pts: Vec<Point3> = (0..=10)
            .map(|i| Point3::new(i as f64 * 100.0, 0.0, 0.0))
            .collect();
        pts.extend((1..=10).map(|i| Point3::new(1000.0, i as f64 * 100.0 + 0.5, 0.0)));
        let s = simplify(&pts, FREEHAND_TOL);
        assert_eq!(s.len(), 3, "{s:?}");
        assert!(close(s[1], Point3::new(1000.0, 0.0, 0.0)));
    }

    #[test]
    fn simplify_keeps_short_and_degenerate_strokes() {
        let a = Point3::new(0.0, 0.0, 0.0);
        assert_eq!(simplify(&[a], 1.0), vec![a]);
        assert_eq!(simplify(&[a, a, a], 1.0).len(), 2);
    }

    #[test]
    fn rescale_scales_forms_about_the_measure_start() {
        let f = ElementId(7);
        let c = rescale(
            &[f],
            (Point3::new(0.0, 0.0, 0.0), Point3::new(2000.0, 0.0, 0.0)),
            3000.0,
        )
        .expect("command");
        match c {
            AnyCommand::ScaleElements(s) => {
                assert_eq!(s.factor, Some(1.5));
                assert!(close(s.center, Point3::new(0.0, 0.0, 0.0)));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn rescale_refuses_nothing_to_scale_and_zero_lengths() {
        let m = (Point3::new(0.0, 0.0, 0.0), Point3::new(1000.0, 0.0, 0.0));
        assert!(rescale(&[], m, 2000.0).is_err());
        let f = [ElementId(1)];
        assert!(rescale(&f, m, 0.0).is_err());
        assert!(rescale(&f, (m.0, m.0), 2000.0).is_err());
    }

    #[test]
    fn tape_guides_from_an_edge_and_from_a_point() {
        let from = Point3::new(0.0, 0.0, 0.0);
        let to = Point3::new(0.0, 900.0, 0.0);
        match tape_guide(from, Some(Vec3::X * 3.0), to) {
            Some(AnyCommand::CreateReferenceLine(l)) => {
                assert_eq!(l.origin, Some(to));
                assert_eq!(l.direction, Some(Vec3::X));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            tape_guide(from, None, to),
            Some(AnyCommand::CreateReferencePoint(_))
        ));
        assert!(
            tape_guide(from, None, Point3::new(0.5, 0.0, 0.0)).is_none(),
            "under 1 mm"
        );
        let p = tape_offset(from, Some(Vec3::X), Point3::new(700.0, 300.0, 0.0), 1200.0).unwrap();
        assert!(
            p.distance_to(Point3::new(0.0, 1200.0, 0.0)) < 1e-9,
            "across the edge: {p:?}"
        );
        let p = tape_offset(from, None, Point3::new(3.0, 4.0, 0.0), 500.0).unwrap();
        assert!(p.distance_to(Point3::new(300.0, 400.0, 0.0)) < 1e-9);
        assert!(
            tape_offset(from, Some(Vec3::X), Point3::new(800.0, 0.0, 0.0), 10.0).is_none(),
            "on the edge's line"
        );
    }

    #[test]
    fn protractor_snaps_to_15_degrees_and_turns_counter_clockwise() {
        let c = Point3::new(0.0, 0.0, 0.0);
        let r = Point3::new(1000.0, 0.0, 0.0);
        let a = protractor_angle(Vec3::Z, c, r, Point3::new(707.0, 714.0, 0.0)).unwrap();
        assert!((a - 45f64.to_radians()).abs() < 1e-12, "snapped to 45°");
        let a = protractor_angle(Vec3::Z, c, r, Point3::new(1000.0, -364.0, 50.0)).unwrap();
        assert!(
            (a.to_degrees() + 20.0).abs() < 0.1,
            "clockwise is negative, {}",
            a.to_degrees()
        );
        assert!(protractor_angle(Vec3::Z, c, c, r).is_none());
        let Some(AnyCommand::CreateReferenceLine(l)) =
            protractor_guide(Vec3::Z, c, r, 30f64.to_radians())
        else {
            panic!("a line")
        };
        let d = l.direction.unwrap();
        assert!((d.x - 30f64.to_radians().cos()).abs() < 1e-12 && (d.y - 0.5).abs() < 1e-12);
        assert_eq!(l.origin, Some(c));
    }
}
