//! The Ferro logo (ADR 0010 §1, ADR 0011): an iron ingot in isometric view
//! that is also the element tile of iron: **Fe** cut out of the front face,
//! a small **26** in the corner of the top face, a rust spot in the front
//! face's corner.
//!
//! The drawing is a list of [`Mark`]s in a 64 × 64 box (y down), so the
//! same shapes are painted with egui ([`paint_logo`]), rasterised for the
//! window / Dock icon ([`app_icon`]) and written as SVG to `brand/logo/`
//! (see `brand/README.md`). Detail drops with the drawn size, like the
//! TaD mark: 26 from 48 px, e from 25 px, below that a bold F and the spot.

use crate::theme::{self, LogoInks};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};

/// Side of the logo box, in box units.
const BOX: f32 = 64.0;
/// Drawn size (px) from which the top face shows 26.
const FULL_PX: f32 = 48.0;
/// Drawn size (px) up to which the small mark is used (bold F, no e).
const SMALL_PX: f32 = 24.0;

/// What the logo is drawn on; picks its [`LogoInks`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ground {
    /// A light background.
    Light,
    /// A dark background.
    Dark,
    /// The green app tile ([`theme::APP_TILE`]).
    App,
}

impl Ground {
    fn inks(self) -> &'static LogoInks {
        match self {
            Ground::Light => &theme::LOGO_LIGHT,
            Ground::Dark => &theme::LOGO_DARK,
            Ground::App => &theme::LOGO_APP,
        }
    }
}

/// One drawn element of the logo, in box units.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    /// A filled convex polygon.
    Fill(Vec<[f32; 2]>, Color32),
    /// A round-capped polyline of the given width.
    Line(Vec<[f32; 2]>, f32, Color32),
}

/// The block: an iron ingot in 30° isometric view, with a wide front face
/// like the element tile of F-04. Front edge `A` (32 units), depth `B`
/// (16 units), height 24 units.
const TOP_LEFT: [f32; 2] = [11.2, 16.0];
const A: [f32; 2] = [27.713, 16.0];
const B: [f32; 2] = [13.856, -8.0];
const H: f32 = 24.0;

/// A plane of the block with its own 2D units: `(x, y)` → box point.
#[derive(Clone, Copy)]
struct Plane {
    origin: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Plane {
    /// The front face, 32 × 24 units, origin at its top-left corner,
    /// x along the front edge, y down.
    const FRONT: Plane = Plane {
        origin: TOP_LEFT,
        x: [A[0] / 32.0, A[1] / 32.0],
        y: [0.0, 1.0],
    };
    /// The top face, 32 × 16 units, origin at its back-left corner, x
    /// along the front edge (the reading direction), y towards the front.
    const TOP: Plane = Plane {
        origin: [TOP_LEFT[0] + B[0], TOP_LEFT[1] + B[1]],
        x: [A[0] / 32.0, A[1] / 32.0],
        y: [-B[0] / 16.0, -B[1] / 16.0],
    };

    fn at(self, x: f32, y: f32) -> [f32; 2] {
        [
            self.origin[0] + x * self.x[0] + y * self.y[0],
            self.origin[1] + x * self.x[1] + y * self.y[1],
        ]
    }

    fn rect(self, x0: f32, x1: f32, y0: f32, y1: f32) -> Vec<[f32; 2]> {
        vec![
            self.at(x0, y0),
            self.at(x1, y0),
            self.at(x1, y1),
            self.at(x0, y1),
        ]
    }

    fn map(self, pts: &[[f32; 2]]) -> Vec<[f32; 2]> {
        pts.iter().map(|p| self.at(p[0], p[1])).collect()
    }
}

fn add(p: [f32; 2], q: [f32; 2]) -> [f32; 2] {
    [p[0] + q[0], p[1] + q[1]]
}

/// Points of a circular arc in plane units, angles in degrees (y down, so
/// negative angles turn upwards).
fn arc(cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<[f32; 2]> {
    const N: usize = 28;
    (0..=N)
        .map(|i| {
            let a = (a0 + (a1 - a0) * i as f32 / N as f32).to_radians();
            [cx + r * a.cos(), cy + r * a.sin()]
        })
        .collect()
}

/// The glyph e beside the F, in front-face units.
fn glyph_e() -> Vec<Vec<[f32; 2]>> {
    let (cx, cy, r) = (19.6, 14.4, 4.6);
    vec![
        vec![[cx - r, cy], [cx + r, cy]],
        arc(cx, cy, r, 0.0, -318.0),
    ]
}

/// The small 26 in the back-left corner of the top face, in top-face units.
fn glyphs_26() -> Vec<Vec<[f32; 2]>> {
    let k = 8.0;
    let at = |pts: Vec<[f32; 2]>| -> Vec<[f32; 2]> {
        pts.iter()
            .map(|p| [2.6 + p[0] * k, 0.6 + p[1] * k])
            .collect()
    };
    let mut two = arc(0.27, 0.40, 0.13, -170.0, 35.0);
    two.extend([[0.13, 0.74], [0.43, 0.74]]);
    vec![
        at(two),
        at(arc(0.70, 0.60, 0.14, 0.0, 360.0)),
        at(arc(0.86, 0.60, 0.30, -95.0, -180.0)),
    ]
}

/// The logo's marks with `inks`, for a drawing `px` pixels wide, back to
/// front.
pub fn marks(inks: &LogoInks, px: f32) -> Vec<Mark> {
    let tl = TOP_LEFT;
    let tr = add(tl, A);
    let down = [0.0, H];
    let mut m = vec![
        Mark::Fill(vec![tl, add(tl, B), add(tr, B), tr], inks.soft),
        Mark::Fill(
            vec![tr, add(tr, B), add(add(tr, B), down), add(tr, down)],
            inks.deep,
        ),
        Mark::Fill(vec![tl, tr, add(tr, down), add(tl, down)], inks.ink),
    ];
    let f = Plane::FRONT;
    if px <= SMALL_PX {
        // Bold F and a large spot: the e and 26 would be mush.
        m.push(Mark::Fill(f.rect(6.0, 11.0, 4.0, 20.0), inks.cut));
        m.push(Mark::Fill(f.rect(6.0, 18.0, 4.0, 9.0), inks.cut));
        m.push(Mark::Fill(f.rect(6.0, 16.0, 10.5, 15.0), inks.cut));
        m.push(Mark::Fill(f.rect(22.0, 28.5, 4.0, 10.5), inks.accent));
        return m;
    }
    m.push(Mark::Fill(f.rect(4.0, 7.4, 5.0, 19.0), inks.cut));
    m.push(Mark::Fill(f.rect(4.0, 12.5, 5.0, 8.4), inks.cut));
    m.push(Mark::Fill(f.rect(4.0, 11.0, 10.6, 13.8), inks.cut));
    for g in glyph_e() {
        m.push(Mark::Line(f.map(&g), 2.8, inks.cut));
    }
    if px >= FULL_PX {
        for g in glyphs_26() {
            m.push(Mark::Line(Plane::TOP.map(&g), 1.2, inks.ink));
        }
    }
    m.push(Mark::Fill(f.rect(26.0, 29.6, 3.0, 6.6), inks.accent));
    m
}

// ------------------------------------------------------------- egui

/// Allocate a `size` × `size` point square in `ui` and draw the logo in it.
///
/// The response senses clicks (the ribbon uses it as the Home button).
pub fn paint_logo(ui: &mut egui::Ui, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    paint_logo_in(ui.painter(), rect);
    resp
}

/// Draw the logo into `rect` (any painter: viewport overlays, About), in
/// the inks of the painter's light or dark mode.
pub fn paint_logo_in(painter: &egui::Painter, rect: Rect) {
    let ground = if painter.ctx().global_style().visuals.dark_mode {
        Ground::Dark
    } else {
        Ground::Light
    };
    paint_on(painter, rect, ground);
}

/// Draw the logo on `ground` into the square centred in `rect`.
pub fn paint_on(painter: &egui::Painter, rect: Rect, ground: Ground) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::splat(s));
    let k = s / BOX;
    let at = |p: &[f32; 2]| Pos2::new(r.min.x + p[0] * k, r.min.y + p[1] * k);
    let px = s * painter.ctx().pixels_per_point();
    for mark in marks(ground.inks(), px) {
        match mark {
            Mark::Fill(pts, c) => {
                painter.add(Shape::convex_polygon(
                    pts.iter().map(at).collect(),
                    c,
                    Stroke::NONE,
                ));
            }
            Mark::Line(pts, w, c) => {
                painter.add(Shape::line(
                    pts.iter().map(at).collect(),
                    Stroke::new(w * k, c),
                ));
            }
        }
    }
}

// ------------------------------------------------------------- raster

/// Box-unit bounds of a mark, grown by half its line width.
fn bounds(m: &Mark) -> [f32; 4] {
    let (pts, pad) = match m {
        Mark::Fill(p, _) => (p, 0.0),
        Mark::Line(p, w, _) => (p, w / 2.0),
    };
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in pts {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    }
    [b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad]
}

/// Is `q` inside the convex polygon `pts` (either winding)?
fn in_convex(pts: &[[f32; 2]], q: [f32; 2]) -> bool {
    let (mut pos, mut neg) = (false, false);
    for i in 0..pts.len() {
        let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
        let cross = (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
        pos |= cross > 0.0;
        neg |= cross < 0.0;
    }
    !(pos && neg)
}

/// Is `q` within `w / 2` of the polyline `pts`?
fn near_line(pts: &[[f32; 2]], w: f32, q: [f32; 2]) -> bool {
    let r2 = (w / 2.0) * (w / 2.0);
    pts.windows(2).any(|s| {
        let (a, b) = (s[0], s[1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (((q[0] - a[0]) * dx + (q[1] - a[1]) * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (ex, ey) = (a[0] + t * dx - q[0], a[1] + t * dy - q[1]);
        ex * ex + ey * ey <= r2
    })
}

/// Is `(x, y)` inside the rounded square at `min` of side `side`?
fn in_round_square(x: f32, y: f32, min: f32, side: f32, radius: f32) -> bool {
    let (lo, hi) = (min + radius, min + side - radius);
    let cx = x.clamp(lo, hi);
    let cy = y.clamp(lo, hi);
    x >= min && y >= min && x <= min + side && y <= min + side && {
        let (dx, dy) = (x - cx, y - cy);
        dx * dx + dy * dy <= radius * radius
    }
}

/// The app icon as straight-alpha RGBA, `size` × `size` pixels: the logo
/// on a rounded green tile with the macOS margin (tile 824 / 1024).
///
/// Pure and deterministic; 4 × 4 samples per pixel. `size` 0 gives an
/// empty buffer.
pub fn app_icon_rgba(size: u32) -> Vec<u8> {
    let n = size as f32;
    let tile_min = n * 100.0 / 1024.0;
    let tile = n * 824.0 / 1024.0;
    let radius = tile * 0.225;
    let box_side = tile * 0.92;
    let box_min = tile_min + (tile - box_side) / 2.0;
    let k = box_side / BOX;
    let marks: Vec<(Mark, [f32; 4])> = marks(Ground::App.inks(), box_side)
        .into_iter()
        .map(|m| {
            let b = bounds(&m);
            (m, b)
        })
        .collect();
    let tile_c = theme::APP_TILE;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    const S: u32 = 4;
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..S {
                for sx in 0..S {
                    let x = px as f32 + (sx as f32 + 0.5) / S as f32;
                    let y = py as f32 + (sy as f32 + 0.5) / S as f32;
                    if !in_round_square(x, y, tile_min, tile, radius) {
                        continue;
                    }
                    let q = [(x - box_min) / k, (y - box_min) / k];
                    let mut c = tile_c;
                    for (m, b) in &marks {
                        if q[0] < b[0] || q[1] < b[1] || q[0] > b[2] || q[1] > b[3] {
                            continue;
                        }
                        match m {
                            Mark::Fill(p, mc) if in_convex(p, q) => c = *mc,
                            Mark::Line(p, w, mc) if near_line(p, *w, q) => c = *mc,
                            _ => {}
                        }
                    }
                    acc[0] += c.r() as f32;
                    acc[1] += c.g() as f32;
                    acc[2] += c.b() as f32;
                    acc[3] += 1.0;
                }
            }
            if acc[3] == 0.0 {
                out.extend([0, 0, 0, 0]);
            } else {
                let a = acc[3];
                out.extend([
                    (acc[0] / a).round() as u8,
                    (acc[1] / a).round() as u8,
                    (acc[2] / a).round() as u8,
                    (a / (S * S) as f32 * 255.0).round() as u8,
                ]);
            }
        }
    }
    out
}

/// The window / Dock icon (256 px app icon).
pub fn app_icon() -> egui::IconData {
    const SIZE: u32 = 256;
    egui::IconData {
        rgba: app_icon_rgba(SIZE),
        width: SIZE,
        height: SIZE,
    }
}

// ------------------------------------------------------------- SVG (brand files, generated by a test)

#[cfg(test)]
fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

#[cfg(test)]
fn points(pts: &[[f32; 2]]) -> String {
    pts.iter()
        .map(|p| format!("{:.2},{:.2}", p[0], p[1]))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The logo on `ground` as an SVG document (viewBox 64 × 64) at the detail
/// of a `px`-pixel drawing. `Ground::App` includes the rounded tile.
#[cfg(test)]
pub fn svg(ground: Ground, px: f32) -> String {
    use std::fmt::Write as _;
    let mut s = String::from(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 64 64\" width=\"512\" height=\"512\">\n",
    );
    let mut body = String::new();
    for m in marks(ground.inks(), px) {
        let _ = match m {
            Mark::Fill(p, c) => writeln!(body, "  <polygon points=\"{}\" fill=\"{}\"/>", points(&p), hex(c)),
            Mark::Line(p, w, c) => writeln!(
                body,
                "  <polyline points=\"{}\" fill=\"none\" stroke=\"{}\" stroke-width=\"{w}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
                points(&p),
                hex(c)
            ),
        };
    }
    if ground == Ground::App {
        let _ = writeln!(
            s,
            "  <rect width=\"64\" height=\"64\" rx=\"14.4\" fill=\"{}\"/>",
            hex(theme::APP_TILE)
        );
        let _ = writeln!(s, " <g transform=\"translate(2.56 2.56) scale(0.92)\">");
        s.push_str(&body);
        s.push_str(" </g>\n");
    } else {
        s.push_str(&body);
    }
    s.push_str("</svg>\n");
    s
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn detail_drops_with_size() {
        let lines = |px| {
            marks(&theme::LOGO_LIGHT, px)
                .iter()
                .filter(|m| matches!(m, Mark::Line(..)))
                .count()
        };
        assert_eq!(lines(64.0), 5, "e (2 strokes) and 26 (3 strokes)");
        assert_eq!(lines(FULL_PX), 5);
        assert_eq!(lines(32.0), 2, "e only");
        assert_eq!(lines(SMALL_PX), 0, "small mark: no strokes");
        assert_eq!(lines(0.0), 0, "degenerate size still draws the small mark");
        // The spot is always last and always the accent.
        for px in [0.0, 16.0, 32.0, 64.0, 1024.0] {
            let m = marks(&theme::LOGO_LIGHT, px);
            assert!(matches!(m.last(), Some(Mark::Fill(_, c)) if *c == theme::LOGO_LIGHT.accent));
        }
    }

    #[test]
    fn every_mark_stays_inside_the_box() {
        for px in [16.0, 32.0, 64.0] {
            for m in marks(&theme::LOGO_LIGHT, px) {
                let b = bounds(&m);
                assert!(
                    b[0] >= 0.0 && b[1] >= 0.0 && b[2] <= BOX && b[3] <= BOX,
                    "{b:?}"
                );
            }
        }
    }

    #[test]
    fn convex_test_handles_edges_and_winding() {
        let sq = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let rev: Vec<_> = sq.iter().rev().copied().collect();
        for p in [&sq, &rev] {
            assert!(in_convex(p, [0.5, 0.5]));
            assert!(in_convex(p, [1.0, 0.5]), "on an edge counts as inside");
            assert!(!in_convex(p, [1.0 + 1e-4, 0.5]));
        }
        assert!(
            near_line(&[[0.0, 0.0], [0.0, 0.0]], 2.0, [0.9, 0.0]),
            "zero-length segment is a dot"
        );
        assert!(!near_line(
            &[[0.0, 0.0], [10.0, 0.0]],
            2.0,
            [5.0, 1.0 + 1e-4]
        ));
    }

    #[test]
    fn app_icon_has_tile_margin_and_rust_spot() {
        let n = 64u32;
        let px = app_icon_rgba(n);
        assert_eq!(px.len(), (n * n * 4) as usize);
        let at = |x: u32, y: u32| {
            let i = ((y * n + x) * 4) as usize;
            [px[i], px[i + 1], px[i + 2], px[i + 3]]
        };
        assert_eq!(at(0, 0)[3], 0, "corner is transparent (margin)");
        let t = theme::APP_TILE;
        assert_eq!(
            at(32, 8),
            [t.r(), t.g(), t.b(), 255],
            "tile above the block"
        );
        // Somewhere the rust spot is drawn.
        let a = theme::LOGO_APP.accent;
        assert!(px.chunks(4).any(|p| p == [a.r(), a.g(), a.b(), 255]));
        assert!(app_icon_rgba(0).is_empty());
        assert_eq!(app_icon_rgba(64), px, "deterministic");
    }

    fn brand_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../brand/logo")
    }

    fn brand_files() -> Vec<(&'static str, String)> {
        vec![
            ("ferro-light.svg", svg(Ground::Light, 512.0)),
            ("ferro-dark.svg", svg(Ground::Dark, 512.0)),
            ("ferro-app.svg", svg(Ground::App, 512.0)),
            ("ferro-light-32.svg", svg(Ground::Light, 32.0)),
            ("ferro-light-16.svg", svg(Ground::Light, 16.0)),
            ("ferro-dark-16.svg", svg(Ground::Dark, 16.0)),
        ]
    }

    /// `brand/logo/*.svg` are generated from [`marks`]. Rewrite them with
    /// `FERRO_BLESS=1`; `brand/make_icons.sh` does that and also writes the
    /// PNG iconset for `packaging/Ferro.icns`.
    #[test]
    fn brand_files_are_current() {
        let dir = brand_dir();
        let bless = std::env::var_os("FERRO_BLESS").is_some();
        for (name, text) in brand_files() {
            let path = dir.join(name);
            if bless {
                std::fs::write(&path, &text).expect("write brand svg");
            } else {
                let on_disk = std::fs::read_to_string(&path).unwrap_or_default();
                assert_eq!(on_disk, text, "{name} is stale: run brand/make_icons.sh");
            }
        }
        if bless {
            let set = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/Ferro.iconset");
            std::fs::create_dir_all(&set).expect("iconset dir");
            for (pt, scale) in [
                (16, 1),
                (16, 2),
                (32, 1),
                (32, 2),
                (128, 1),
                (128, 2),
                (256, 1),
                (256, 2),
                (512, 1),
                (512, 2),
            ] {
                let n = pt * scale;
                let name = if scale == 1 {
                    format!("icon_{pt}x{pt}.png")
                } else {
                    format!("icon_{pt}x{pt}@2x.png")
                };
                std::fs::write(set.join(name), png(n, &app_icon_rgba(n))).expect("write png");
            }
            std::fs::write(
                dir.join("ferro-app-1024.png"),
                png(1024, &app_icon_rgba(1024)),
            )
            .expect("write png");
        }
    }

    fn png(n: u32, rgba: &[u8]) -> Vec<u8> {
        png_wh(n, n, rgba)
    }

    /// A minimal PNG encoder (RGBA8, stored deflate blocks), test-only.
    pub(crate) fn png_wh(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
        fn crc32(data: &[u8]) -> u32 {
            let mut c = 0xFFFF_FFFFu32;
            for &b in data {
                c ^= b as u32;
                for _ in 0..8 {
                    c = if c & 1 != 0 {
                        0xEDB8_8320 ^ (c >> 1)
                    } else {
                        c >> 1
                    };
                }
            }
            !c
        }
        fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
            out.extend((data.len() as u32).to_be_bytes());
            let mut body = kind.to_vec();
            body.extend_from_slice(data);
            out.extend(&body);
            out.extend(crc32(&body).to_be_bytes());
        }
        let mut raw = Vec::new();
        for row in rgba.chunks((w * 4) as usize) {
            raw.push(0);
            raw.extend_from_slice(row);
        }
        let mut z = vec![0x78, 0x01];
        let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
        for (i, b) in blocks.iter().enumerate() {
            z.push(u8::from(i + 1 == blocks.len()));
            let len = b.len() as u16;
            z.extend(len.to_le_bytes());
            z.extend((!len).to_le_bytes());
            z.extend_from_slice(b);
        }
        let (mut a, mut b) = (1u32, 0u32);
        for &x in &raw {
            a = (a + x as u32) % 65_521;
            b = (b + a) % 65_521;
        }
        z.extend(((b << 16) | a).to_be_bytes());
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = Vec::new();
        ihdr.extend(w.to_be_bytes());
        ihdr.extend(h.to_be_bytes());
        ihdr.extend([8, 6, 0, 0, 0]);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", &z);
        chunk(&mut out, b"IEND", &[]);
        out
    }
}
