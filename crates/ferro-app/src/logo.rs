//! The Ferro logo (ADR 0010 §1, ADR 0011): the isometric block of option
//! F-01, an F cut out of the front (left) face and a rust spot on the right
//! face, with the atomic number of iron, **26**, small in the corner of the
//! top face, drawn in cells of a 20 × 20 grid in that face's plane.
//!
//! The drawing is a list of [`Mark`]s in a 64 × 64 box (y down), so the
//! same shapes are painted with egui ([`paint_logo`]), rasterised for the
//! window / Dock icon ([`app_icon`]) and written as SVG to `brand/logo/`
//! (see `brand/README.md`). The 26 is drawn from 48 px; below that the mark
//! is F-01 alone.

use crate::theme::{self, LogoInks};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Shape, Stroke, Vec2};

/// Side of the logo box, in box units.
const BOX: f32 = 64.0;
/// Drawn size (px) from which the top face shows 26.
const FULL_PX: f32 = 48.0;
/// Cells per face edge (the grid the digits 26 are drawn on).
pub const GRID: usize = 20;
/// How far each digit cell grows past its grid square on every side
/// (fraction of a cell), so neighbouring cells overlap without hairlines.
const OVERLAP: f32 = 0.03;

/// The F on the front face, as face regions (u0, u1, v0, v1).
const F_STEM: [f32; 4] = [0.24, 0.42, 0.18, 0.84];
const F_TOP: [f32; 4] = [0.24, 0.80, 0.18, 0.33];
const F_ARM: [f32; 4] = [0.24, 0.68, 0.45, 0.59];
/// The rust spot on the right face.
const SPOT: [f32; 4] = [0.64, 0.86, 0.62, 0.84];

/// Digit 2 (11 cells).
const GLYPH_2: [&str; 5] = ["XXX", "..X", "XXX", "X..", "XXX"];
/// Digit 6 (12 cells).
const GLYPH_6: [&str; 5] = ["XXX", "X..", "XXX", "X.X", "XXX"];
/// Where each digit's top-left cell sits: (column, row) on the top face.
const AT_2: (usize, usize) = (2, 3);
const AT_6: (usize, usize) = (6, 3);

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
}

/// A face of the cube: unit (u, v) on the face → box point. u runs along
/// the face's reading direction, v down it (on the top face: towards the
/// front). The faces are equal rhombi.
#[derive(Clone, Copy)]
enum Face {
    Left,
    Right,
    Top,
}

impl Face {
    fn at(self, u: f32, v: f32) -> [f32; 2] {
        match self {
            Face::Left => [13.0 + 19.0 * u, 21.0 + 11.0 * u + 22.0 * v],
            Face::Right => [32.0 + 19.0 * u, 32.0 - 11.0 * u + 22.0 * v],
            Face::Top => [32.0 + 19.0 * u - 19.0 * v, 10.0 + 11.0 * u + 11.0 * v],
        }
    }

    /// The face region `[u0, u1, v0, v1]`.
    fn rect(self, [u0, u1, v0, v1]: [f32; 4]) -> Vec<[f32; 2]> {
        vec![
            self.at(u0, v0),
            self.at(u1, v0),
            self.at(u1, v1),
            self.at(u0, v1),
        ]
    }

    /// The whole face.
    fn outline(self) -> Vec<[f32; 2]> {
        self.rect([0.0, 1.0, 0.0, 1.0])
    }

    /// Grid cell (`col`, `row`), grown by `grow` (fraction of a cell) on
    /// every side.
    fn cell(self, col: usize, row: usize, grow: f32) -> Vec<[f32; 2]> {
        let n = GRID as f32;
        let (c, r) = (col as f32, row as f32);
        self.rect([
            (c - grow) / n,
            (c + 1.0 + grow) / n,
            (r - grow) / n,
            (r + 1.0 + grow) / n,
        ])
    }
}

/// Push one mark per `X` of `rows`, with its top-left cell at `at` of
/// `face`'s grid.
fn glyph(m: &mut Vec<Mark>, face: Face, rows: &[&str], at: (usize, usize), c: Color32) {
    for (j, line) in rows.iter().enumerate() {
        for (i, ch) in line.chars().enumerate() {
            if ch == 'X' {
                m.push(Mark::Fill(face.cell(at.0 + i, at.1 + j, OVERLAP), c));
            }
        }
    }
}

/// Rough luminance (0–255), to pick the digit ink that stands out on the
/// top face.
fn luma(c: Color32) -> f32 {
    0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32
}

/// The logo's marks with `inks`, for a drawing `px` pixels wide, back to
/// front.
pub fn marks(inks: &LogoInks, px: f32) -> Vec<Mark> {
    let l = Face::Left;
    let mut m = vec![
        Mark::Fill(Face::Top.outline(), inks.soft),
        Mark::Fill(l.outline(), inks.ink),
        Mark::Fill(Face::Right.outline(), inks.deep),
        Mark::Fill(l.rect(F_STEM), inks.cut),
        Mark::Fill(l.rect(F_TOP), inks.cut),
        Mark::Fill(l.rect(F_ARM), inks.cut),
        Mark::Fill(Face::Right.rect(SPOT), inks.accent),
    ];
    if px >= FULL_PX {
        let soft = luma(inks.soft);
        let digit = if (luma(inks.ink) - soft).abs() >= (luma(inks.deep) - soft).abs() {
            inks.ink
        } else {
            inks.deep
        };
        glyph(&mut m, Face::Top, &GLYPH_2, AT_2, digit);
        glyph(&mut m, Face::Top, &GLYPH_6, AT_6, digit);
    }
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
        let Mark::Fill(pts, c) = mark;
        painter.add(Shape::convex_polygon(
            pts.iter().map(at).collect(),
            c,
            Stroke::NONE,
        ));
    }
}

// ------------------------------------------------------------- raster

/// Box-unit bounds of a mark.
fn bounds(m: &Mark) -> [f32; 4] {
    let Mark::Fill(pts, _) = m;
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for p in pts {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    }
    b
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
                        let Mark::Fill(p, mc) = m;
                        if in_convex(p, q) {
                            c = *mc;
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
        let Mark::Fill(p, c) = m;
        let _ = writeln!(
            body,
            "  <polygon points=\"{}\" fill=\"{}\"/>",
            points(&p),
            hex(c)
        );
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

    /// Marks drawn in colour `c`, faces excluded.
    fn count(m: &[Mark], c: Color32) -> usize {
        m.iter()
            .skip(3)
            .filter(|Mark::Fill(_, mc)| *mc == c)
            .count()
    }

    #[test]
    fn f01_at_every_size_and_26_from_full_detail() {
        let k = &theme::LOGO_LIGHT;
        let digit = k.deep; // stands out more than `ink` on the light top face
        for px in [0.0, 16.0, 32.0, FULL_PX, 64.0, 1024.0] {
            let m = marks(k, px);
            assert_eq!(count(&m, k.cut), 3, "F: stem, top bar, arm");
            assert_eq!(count(&m, k.accent), 1, "one rust spot");
            assert!(m.contains(&Mark::Fill(Face::Right.rect(SPOT), k.accent)));
            let digits = if px >= FULL_PX { 11 + 12 } else { 0 };
            assert_eq!(count(&m, digit), digits, "26 at {px} px");
        }
        // The 26 sits in the back corner, clear of the front edges.
        assert!(AT_2.0 + GLYPH_2[0].len() < AT_6.0 + 1);
        assert!(AT_6.0 + GLYPH_6[0].len() <= GRID / 2 && AT_2.1 + GLYPH_2.len() <= GRID / 2);
    }

    #[test]
    fn digit_cells_are_equal_and_fit() {
        let area = |p: &[[f32; 2]]| {
            let mut s = 0.0;
            for i in 0..p.len() {
                let (a, b) = (p[i], p[(i + 1) % p.len()]);
                s += a[0] * b[1] - b[0] * a[1];
            }
            (s / 2.0).abs()
        };
        let one = area(&Face::Top.cell(0, 0, 0.0));
        for (c, r) in [(0, 0), (3, 7), (GRID - 1, GRID - 1)] {
            assert!((area(&Face::Top.cell(c, r, 0.0)) - one).abs() < 1e-3);
        }
        assert!((area(&Face::Top.outline()) - one * (GRID * GRID) as f32).abs() < 1e-2);
        for (rows, (col, row)) in [(&GLYPH_2[..], AT_2), (&GLYPH_6[..], AT_6)] {
            assert!(row + rows.len() <= GRID && rows.iter().all(|l| col + l.len() <= GRID));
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
