//! The Ferro logo (ADR 0010 §1): an iron-orange "F" built from three
//! extruded steel bars (a stem and two flanges, seen as blocks with a lit
//! top and a shaded side) on a dark steel rounded square.
//!
//! The drawing is one list of shapes in a unit square ([`shapes`]). The
//! same list is painted with egui shapes ([`paint_logo`], [`paint_logo_in`]:
//! Ribbon, Start screen, About) and rasterised here without any image
//! dependency ([`rasterize`]: the window / Dock icon, and the PNGs that
//! `packaging/make-icns.sh` turns into `packaging/Ferro.icns`).

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, Vec2};

/// Brand colour: warm iron orange (#D9622B), the front of the "F".
pub const BRAND: Color32 = Color32::from_rgb(0xD9, 0x62, 0x2B);
/// Lit top faces of the bars.
pub const BRAND_LIGHT: Color32 = Color32::from_rgb(0xF4, 0x8E, 0x52);
/// Shaded side faces of the bars.
pub const BRAND_DARK: Color32 = Color32::from_rgb(0x9C, 0x3E, 0x17);
/// Dark steel (#2B2F36), the tile behind the "F".
pub const STEEL: Color32 = Color32::from_rgb(0x2B, 0x2F, 0x36);
/// The tile's bevelled rim.
const STEEL_RIM: Color32 = Color32::from_rgb(0x45, 0x4C, 0x57);

/// One shape of the logo, in unit coordinates (0..1, y down).
#[derive(Debug, Clone, PartialEq)]
pub enum LogoShape {
    /// A filled rounded rectangle `[min, max]` with corner `radius`.
    RoundRect {
        min: [f32; 2],
        max: [f32; 2],
        radius: f32,
        color: Color32,
    },
    /// A filled convex polygon (any winding).
    Polygon {
        points: Vec<[f32; 2]>,
        color: Color32,
    },
}

/// The logo, back to front, in the unit square (y down). Every polygon is
/// convex, so it paints with `Shape::convex_polygon` and rasterises with a
/// half-plane test.
pub fn shapes() -> Vec<LogoShape> {
    // The F's front face: stem and two flanges (y down); the bars are
    // extruded backwards, which projects up and to the right by `d`.
    let (ox, oy) = (-0.018_f32, 0.018_f32);
    let p = |x: f32, y: f32| [x + ox, y + oy];
    let d = 0.085;
    let e = 0.01; // back faces tuck under the front ones (no seams)
    let (x0, x1) = (0.25, 0.41); // stem
    let (yt, yb) = (0.25, 0.80);
    let (top_r, top_b) = (0.70, 0.39); // top flange right, bottom
    let (mid_r, mid_t, mid_b) = (0.62, 0.48, 0.60); // middle flange
    let poly = |pts: &[[f32; 2]], color| LogoShape::Polygon {
        points: pts.iter().map(|q| p(q[0], q[1])).collect(),
        color,
    };
    let rect = |a: [f32; 2], b: [f32; 2], color| LogoShape::RoundRect {
        min: p(a[0], a[1]),
        max: p(b[0], b[1]),
        radius: 0.0,
        color,
    };
    vec![
        // The tile: rim, then face.
        LogoShape::RoundRect {
            min: [0.0, 0.0],
            max: [1.0, 1.0],
            radius: 0.22,
            color: STEEL_RIM,
        },
        LogoShape::RoundRect {
            min: [0.028, 0.028],
            max: [0.972, 0.972],
            radius: 0.195,
            color: STEEL,
        },
        // Shaded sides: stem below the middle flange, stem between the
        // flanges, top flange end, middle flange end.
        poly(
            &[
                [x1 - e, mid_b],
                [x1 + d, mid_b - d],
                [x1 + d, yb - d],
                [x1 - e, yb],
            ],
            BRAND_DARK,
        ),
        poly(
            &[
                [x1 - e, top_b],
                [x1 + d, top_b - d],
                [x1 + d, mid_t - d],
                [x1 - e, mid_t],
            ],
            BRAND_DARK,
        ),
        poly(
            &[
                [top_r - e, yt],
                [top_r + d, yt - d],
                [top_r + d, top_b - d],
                [top_r - e, top_b],
            ],
            BRAND_DARK,
        ),
        poly(
            &[
                [mid_r - e, mid_t],
                [mid_r + d, mid_t - d],
                [mid_r + d, mid_b - d],
                [mid_r - e, mid_b],
            ],
            BRAND_DARK,
        ),
        // Lit tops: top flange (over the stem too), middle flange.
        poly(
            &[
                [x0, yt + e],
                [top_r, yt + e],
                [top_r + d, yt - d],
                [x0 + d, yt - d],
            ],
            BRAND_LIGHT,
        ),
        poly(
            &[
                [x1, mid_t + e],
                [mid_r, mid_t + e],
                [mid_r + d, mid_t - d],
                [x1 + d, mid_t - d],
            ],
            BRAND_LIGHT,
        ),
        // The front of the F.
        rect([x0, yt], [x1, yb], BRAND),
        rect([x0, yt], [top_r, top_b], BRAND),
        rect([x0, mid_t], [mid_r, mid_b], BRAND),
    ]
}

/// Allocate a `size` × `size` point square in `ui` and draw the logo in it.
///
/// The response senses clicks (the Ribbon uses it as the Home button).
pub fn paint_logo(ui: &mut egui::Ui, size: f32) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
    paint_logo_in(ui.painter(), rect);
    resp
}

/// Draw the logo into the largest square centred in `rect` (any painter).
pub fn paint_logo_in(painter: &egui::Painter, rect: Rect) {
    let s = rect.width().min(rect.height());
    if s <= 0.0 {
        return;
    }
    let r = Rect::from_center_size(rect.center(), Vec2::splat(s));
    let at = |q: [f32; 2]| Pos2::new(r.min.x + q[0] * s, r.min.y + q[1] * s);
    for shape in shapes() {
        match shape {
            LogoShape::RoundRect {
                min,
                max,
                radius,
                color,
            } => {
                let cr = CornerRadius::same((radius * s).round().clamp(0.0, 255.0) as u8);
                painter.rect_filled(Rect::from_min_max(at(min), at(max)), cr, color);
            }
            LogoShape::Polygon { points, color } => {
                let pts = points.into_iter().map(at).collect();
                painter.add(Shape::convex_polygon(pts, color, Stroke::NONE));
            }
        }
    }
}

/// Whether unit point `q` lies in `shape`.
fn contains(shape: &LogoShape, q: [f32; 2]) -> bool {
    match shape {
        LogoShape::RoundRect {
            min, max, radius, ..
        } => {
            let c = [(min[0] + max[0]) * 0.5, (min[1] + max[1]) * 0.5];
            let h = [(max[0] - min[0]) * 0.5, (max[1] - min[1]) * 0.5];
            let r = radius.min(h[0]).min(h[1]).max(0.0);
            let dx = (q[0] - c[0]).abs() - (h[0] - r);
            let dy = (q[1] - c[1]).abs() - (h[1] - r);
            let outside = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
            outside + dx.max(dy).min(0.0) <= r
        }
        LogoShape::Polygon { points, .. } => {
            let n = points.len();
            if n < 3 {
                return false;
            }
            let (mut pos, mut neg) = (false, false);
            for i in 0..n {
                let a = points[i];
                let b = points[(i + 1) % n];
                let cross = (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
                pos |= cross > 0.0;
                neg |= cross < 0.0;
                if pos && neg {
                    return false;
                }
            }
            true
        }
    }
}

fn color_of(shape: &LogoShape) -> Color32 {
    match shape {
        LogoShape::RoundRect { color, .. } | LogoShape::Polygon { color, .. } => *color,
    }
}

/// The logo as `size` × `size` RGBA pixels (straight alpha, rows top to
/// bottom), anti-aliased with 4 × 4 samples per pixel, with a transparent
/// `margin` (fraction of `size`, clamped to 0..0.4) on every side: macOS
/// app icons keep about 10 % free around the tile. `size` 0 gives an empty
/// buffer.
pub fn rasterize(size: u32, margin: f32) -> Vec<u8> {
    let m = margin.clamp(0.0, 0.4);
    let scale = 1.0 / (1.0 - 2.0 * m);
    const N: u32 = 4;
    let shapes = shapes();
    let mut out = Vec::with_capacity((size as usize).pow(2) * 4);
    let inv = 1.0 / (size.max(1) * N) as f32;
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0_f32; 4]; // premultiplied
            for sy in 0..N {
                for sx in 0..N {
                    let q = [
                        (((px * N + sx) as f32 + 0.5) * inv - m) * scale,
                        (((py * N + sy) as f32 + 0.5) * inv - m) * scale,
                    ];
                    // Shapes are opaque: the topmost one containing q wins.
                    if let Some(s) = shapes.iter().rev().find(|s| contains(s, q)) {
                        let c = color_of(s);
                        acc[0] += c.r() as f32;
                        acc[1] += c.g() as f32;
                        acc[2] += c.b() as f32;
                        acc[3] += 255.0;
                    }
                }
            }
            let k = (N * N) as f32;
            let a = acc[3] / k;
            if a <= 0.0 {
                out.extend_from_slice(&[0, 0, 0, 0]);
            } else {
                let un = |v: f32| (v / acc[3] * 255.0).round().clamp(0.0, 255.0) as u8;
                out.extend_from_slice(&[un(acc[0]), un(acc[1]), un(acc[2]), a.round() as u8]);
            }
        }
    }
    out
}

/// Margin of the app icon (window, Dock, `Ferro.icns`), as on macOS.
pub const ICON_MARGIN: f32 = 0.09;

/// The window / Dock icon (`size` × `size`, with [`ICON_MARGIN`]).
pub fn icon_data(size: u32) -> egui::IconData {
    egui::IconData {
        rgba: rasterize(size, ICON_MARGIN),
        width: size,
        height: size,
    }
}

/// A minimal PNG encoder (RGBA8, stored deflate blocks) for the icon
/// generator; `packaging/make-icns.sh` recompresses the files with `sips`.
#[cfg(test)]
pub(crate) fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(bytes: &[u8]) -> u32 {
        let mut c = 0xFFFF_FFFF_u32;
        for &b in bytes {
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
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend_from_slice(&body);
        out.extend_from_slice(&crc32(&body).to_be_bytes());
    }
    let row = width as usize * 4;
    let mut raw = Vec::with_capacity((row + 1) * height as usize);
    for y in 0..height as usize {
        raw.push(0); // filter: none
        raw.extend_from_slice(&rgba[y * row..(y + 1) * row]);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65_535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push(u8::from(i + 1 == blocks.len()));
        let len = b.len() as u16;
        z.extend_from_slice(&len.to_le_bytes());
        z.extend_from_slice(&(!len).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut b) = (1_u32, 0_u32);
    for &x in &raw {
        a = (a + x as u32) % 65_521;
        b = (b + a) % 65_521;
    }
    z.extend_from_slice(&((b << 16) | a).to_be_bytes());
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn px(buf: &[u8], size: u32, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * size + x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    }

    #[test]
    fn shapes_fit_the_unit_square_and_polygons_are_convex() {
        for s in shapes() {
            if let LogoShape::Polygon { points, .. } = &s {
                assert!(points.len() >= 3);
                for q in points {
                    assert!((0.0..=1.0).contains(&q[0]) && (0.0..=1.0).contains(&q[1]));
                }
                // Convex: all edge turns have one sign.
                let n = points.len();
                let turns: Vec<f32> = (0..n)
                    .map(|i| {
                        let (a, b, c) = (points[i], points[(i + 1) % n], points[(i + 2) % n]);
                        (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0])
                    })
                    .collect();
                assert!(turns.iter().all(|t| *t >= 0.0) || turns.iter().all(|t| *t <= 0.0));
            }
        }
    }

    #[test]
    fn raster_has_transparent_corners_steel_tile_and_orange_f() {
        let size = 64;
        let buf = rasterize(size, 0.0);
        assert_eq!(buf.len(), (size * size * 4) as usize);
        // Rounded corners are transparent.
        assert_eq!(px(&buf, size, 0, 0)[3], 0);
        assert_eq!(px(&buf, size, size - 1, size - 1)[3], 0);
        // The tile is steel near its lower right.
        assert_eq!(px(&buf, size, 54, 56), [0x2B, 0x2F, 0x36, 255]);
        // The stem of the F is brand orange.
        let stem = px(
            &buf,
            size,
            (0.30 * size as f32) as u32,
            (0.65 * size as f32) as u32,
        );
        assert_eq!(stem, [0xD9, 0x62, 0x2B, 255]);
    }

    #[test]
    fn raster_degenerate_and_tiny_sizes() {
        assert!(rasterize(0, 0.0).is_empty());
        let one = rasterize(1, 0.0);
        assert_eq!(one.len(), 4);
        assert!(one[3] > 0);
        let icon = icon_data(16);
        assert_eq!(icon.rgba.len(), 16 * 16 * 4);
        // The margin leaves the border transparent, the centre opaque.
        let m = rasterize(32, ICON_MARGIN);
        assert_eq!(px(&m, 32, 0, 16)[3], 0);
        assert_eq!(px(&m, 32, 16, 16)[3], 255);
        // An absurd margin is clamped (still some logo in the middle).
        let big = rasterize(10, 5.0);
        assert!(px(&big, 10, 5, 5)[3] > 0);
    }

    #[test]
    fn png_has_signature_and_chunks() {
        let png = encode_png(2, 2, &[255; 16]);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        assert_eq!(&png[12..16], b"IHDR");
        assert_eq!(&png[png.len() - 8..png.len() - 4], b"IEND");
    }

    /// Writes the macOS iconset PNGs (16 … 1024) to `$FERRO_ICON_DIR`
    /// (used by `packaging/make-icns.sh`).
    #[test]
    #[ignore]
    fn write_icon_pngs() {
        let Some(dir) = std::env::var_os("FERRO_ICON_DIR").map(std::path::PathBuf::from) else {
            return;
        };
        std::fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("{e}"));
        for base in [16_u32, 32, 128, 256, 512] {
            for (scale, suffix) in [(1, ""), (2, "@2x")] {
                let size = base * scale;
                let png = encode_png(size, size, &rasterize(size, ICON_MARGIN));
                let name = format!("icon_{base}x{base}{suffix}.png");
                std::fs::write(dir.join(name), png).unwrap_or_else(|e| panic!("{e}"));
            }
        }
    }
}
