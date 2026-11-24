//! Vector icons for the Ribbon and the Tool Strip, drawn with egui shapes
//! (no image files, no font glyphs that may be missing).
//!
//! Every icon is drawn on a 24 × 24 grid scaled into the given rect, with
//! the stroke colour `fg` and a blue accent for the "active" part.

use crate::tools::ToolKind;
use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, Vec2};

/// Accent colour of icons (Revit-like blue).
pub const ACCENT: Color32 = Color32::from_rgb(52, 132, 228);
/// Warm accent (doors, paint, delete).
pub const WARM: Color32 = Color32::from_rgb(222, 120, 48);
/// Red accent (delete, demolish).
pub const RED: Color32 = Color32::from_rgb(214, 64, 56);

/// An icon of the Ribbon or the Tool Strip (some are there for the M7
/// feature modules: Start screen, edit handles).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Select,
    Line,
    Rectangle,
    Circle,
    Arc,
    Polygon,
    PushPull,
    Offset,
    Move,
    Copy,
    Rotate,
    Scale,
    Mirror,
    Align,
    Eraser,
    Paint,
    Tape,
    Section,
    Wall,
    Floor,
    Door,
    Window,
    Roof,
    Column,
    Stair,
    Level,
    Subtract,
    Unite,
    Intersect,
    Cut,
    Join,
    Unjoin,
    SwitchJoin,
    Delete,
    Pin,
    Unpin,
    Hide,
    Unhide,
    Undo,
    Redo,
    Save,
    Open,
    New,
    Paste,
    ZoomExtents,
    ViewIso,
    ViewTop,
    ViewFront,
    Parallel,
    Panels,
    ResetLayout,
    Settings,
    Materials,
    Phases,
    Options,
    Keyboard,
    Palette,
    Ai,
    Agent,
    Accept,
    Reject,
    Plugin,
    Reload,
    Existing,
    Demolish,
    NewConstruction,
    EditType,
    Orbit,
}

impl Icon {
    /// The icon of a tool.
    pub fn of_tool(k: ToolKind) -> Icon {
        match k {
            ToolKind::Select => Icon::Select,
            ToolKind::Line => Icon::Line,
            ToolKind::Rectangle => Icon::Rectangle,
            ToolKind::Circle => Icon::Circle,
            ToolKind::Arc => Icon::Arc,
            ToolKind::Polygon => Icon::Polygon,
            ToolKind::PushPull => Icon::PushPull,
            ToolKind::Offset => Icon::Offset,
            ToolKind::Move => Icon::Move,
            ToolKind::Rotate => Icon::Rotate,
            ToolKind::Scale => Icon::Scale,
            ToolKind::Eraser => Icon::Eraser,
            ToolKind::Paint => Icon::Paint,
            ToolKind::Tape => Icon::Tape,
            ToolKind::Section => Icon::Section,
            ToolKind::Wall => Icon::Wall,
            ToolKind::Floor => Icon::Floor,
            ToolKind::Door => Icon::Door,
            ToolKind::Window => Icon::Window,
            ToolKind::Subtract => Icon::Subtract,
            ToolKind::Unite => Icon::Unite,
            ToolKind::Intersect => Icon::Intersect,
            ToolKind::CutGeometry => Icon::Cut,
            ToolKind::JoinGeometry => Icon::Join,
            ToolKind::UnjoinGeometry => Icon::Unjoin,
            ToolKind::SwitchJoinOrder => Icon::SwitchJoin,
        }
    }
}

/// Maps the 24-unit icon grid into a rect.
struct Pen<'a> {
    painter: &'a egui::Painter,
    min: Pos2,
    k: f32,
    fg: Color32,
}

impl Pen<'_> {
    fn p(&self, x: f32, y: f32) -> Pos2 {
        Pos2::new(self.min.x + x * self.k, self.min.y + y * self.k)
    }
    fn w(&self) -> f32 {
        (1.6 * self.k).max(1.0)
    }
    fn stroke(&self) -> Stroke {
        Stroke::new(self.w(), self.fg)
    }
    fn line(&self, pts: &[(f32, f32)]) {
        self.line_c(pts, self.fg);
    }
    fn line_c(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::line(v, Stroke::new(self.w(), c)));
    }
    fn closed(&self, pts: &[(f32, f32)]) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::closed_line(v, self.stroke()));
    }
    fn fill(&self, pts: &[(f32, f32)], c: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| self.p(*x, *y)).collect();
        self.painter.add(Shape::convex_polygon(v, c, Stroke::NONE));
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.closed(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    }
    fn rect_fill(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: Color32) {
        self.painter
            .rect_filled(Rect::from_min_max(self.p(x0, y0), self.p(x1, y1)), 0.0, c);
    }
    fn circle(&self, x: f32, y: f32, r: f32) {
        self.painter
            .circle_stroke(self.p(x, y), r * self.k, self.stroke());
    }
    fn circle_c(&self, x: f32, y: f32, r: f32, c: Color32) {
        self.painter
            .circle_stroke(self.p(x, y), r * self.k, Stroke::new(self.w(), c));
    }
    fn dot(&self, x: f32, y: f32, r: f32, c: Color32) {
        self.painter.circle_filled(self.p(x, y), r * self.k, c);
    }
    /// Arc from angle `a0` to `a1` (radians, y down), centre (x, y).
    fn arc(&self, x: f32, y: f32, r: f32, a0: f32, a1: f32, c: Color32) {
        let n = 20;
        let pts: Vec<(f32, f32)> = (0..=n)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / n as f32;
                (x + r * a.cos(), y + r * a.sin())
            })
            .collect();
        self.line_c(&pts, c);
    }
    /// Arrow head at (x, y) pointing along (dx, dy).
    fn head(&self, x: f32, y: f32, dx: f32, dy: f32, c: Color32) {
        let l = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (ux, uy) = (dx / l, dy / l);
        let (px, py) = (-uy, ux);
        let s = 3.2;
        self.fill(
            &[
                (x + ux * s, y + uy * s),
                (x - ux * s + px * s, y - uy * s + py * s),
                (x - ux * s - px * s, y - uy * s - py * s),
            ],
            c,
        );
    }
    fn dashed(&self, a: (f32, f32), b: (f32, f32), c: Color32) {
        let v = [self.p(a.0, a.1), self.p(b.0, b.1)];
        self.painter.extend(Shape::dashed_line(
            &v,
            Stroke::new(self.w() * 0.8, c),
            2.5 * self.k,
            2.0 * self.k,
        ));
    }
}

/// Draw `icon` into `rect` (square-fitted) with stroke colour `fg`.
pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, fg: Color32) {
    let s = rect.width().min(rect.height());
    let r = Rect::from_center_size(rect.center(), Vec2::splat(s));
    let pen = Pen {
        painter,
        min: r.min,
        k: s / 24.0,
        fg,
    };
    let a = ACCENT;
    let faint = fg.gamma_multiply(0.35);
    match icon {
        Icon::Select => {
            pen.fill(&[(6.0, 3.0), (6.0, 19.0), (10.0, 15.0)], fg);
            pen.fill(&[(6.0, 3.0), (10.0, 15.0), (17.5, 14.0)], fg);
            pen.line(&[(11.0, 15.0), (14.5, 21.0)]);
        }
        Icon::Line => {
            pen.line(&[(4.0, 20.0), (20.0, 4.0)]);
            pen.dot(4.0, 20.0, 2.0, a);
            pen.dot(20.0, 4.0, 2.0, a);
        }
        Icon::Rectangle => {
            pen.rect(4.0, 6.0, 20.0, 18.0);
            pen.dot(4.0, 6.0, 1.8, a);
            pen.dot(20.0, 18.0, 1.8, a);
        }
        Icon::Circle => {
            pen.circle(12.0, 12.0, 8.0);
            pen.dot(12.0, 12.0, 1.6, a);
            pen.line_c(&[(12.0, 12.0), (20.0, 12.0)], a);
        }
        Icon::Arc => {
            pen.arc(
                12.0,
                16.0,
                9.0,
                std::f32::consts::PI,
                2.0 * std::f32::consts::PI,
                fg,
            );
            pen.dot(3.0, 16.0, 1.8, a);
            pen.dot(21.0, 16.0, 1.8, a);
            pen.dot(12.0, 7.0, 1.8, a);
        }
        Icon::Polygon => {
            let pts: Vec<(f32, f32)> = (0..6)
                .map(|i| {
                    let t = std::f32::consts::PI / 3.0 * i as f32 - std::f32::consts::FRAC_PI_2;
                    (12.0 + 8.5 * t.cos(), 12.0 + 8.5 * t.sin())
                })
                .collect();
            pen.closed(&pts);
            pen.dot(12.0, 12.0, 1.6, a);
        }
        Icon::PushPull => {
            // A box with its top face pulled up.
            pen.closed(&[(4.0, 15.0), (12.0, 19.0), (20.0, 15.0), (12.0, 11.0)]);
            pen.line(&[
                (4.0, 15.0),
                (4.0, 19.0),
                (12.0, 23.0),
                (20.0, 19.0),
                (20.0, 15.0),
            ]);
            pen.line(&[(12.0, 19.0), (12.0, 23.0)]);
            pen.line_c(&[(12.0, 14.0), (12.0, 4.0)], a);
            pen.head(12.0, 3.5, 0.0, -1.0, a);
        }
        Icon::Offset => {
            pen.rect(3.0, 3.0, 21.0, 21.0);
            pen.painter.rect_stroke(
                Rect::from_min_max(pen.p(8.0, 8.0), pen.p(16.0, 16.0)),
                0.0,
                Stroke::new(pen.w(), a),
                egui::StrokeKind::Middle,
            );
        }
        Icon::Move => {
            pen.line(&[(12.0, 3.0), (12.0, 21.0)]);
            pen.line(&[(3.0, 12.0), (21.0, 12.0)]);
            pen.head(12.0, 3.0, 0.0, -1.0, a);
            pen.head(12.0, 21.0, 0.0, 1.0, a);
            pen.head(3.0, 12.0, -1.0, 0.0, a);
            pen.head(21.0, 12.0, 1.0, 0.0, a);
        }
        Icon::Copy => {
            pen.rect(3.0, 3.0, 15.0, 15.0);
            pen.rect_fill(9.0, 9.0, 21.0, 21.0, a.gamma_multiply(0.35));
            pen.rect(9.0, 9.0, 21.0, 21.0);
        }
        Icon::Rotate => {
            pen.arc(12.0, 12.0, 8.0, -2.6, 2.2, fg);
            let (x, y) = (12.0 + 8.0 * 2.2f32.cos(), 12.0 + 8.0 * 2.2f32.sin());
            pen.head(x, y, -0.9, -0.5, a);
            pen.dot(12.0, 12.0, 1.6, a);
        }
        Icon::Scale => {
            pen.rect(3.0, 9.0, 15.0, 21.0);
            pen.dashed((3.0, 3.0), (21.0, 3.0), faint);
            pen.dashed((21.0, 3.0), (21.0, 21.0), faint);
            pen.line_c(&[(11.0, 13.0), (19.0, 5.0)], a);
            pen.head(19.5, 4.5, 1.0, -1.0, a);
        }
        Icon::Mirror => {
            pen.dashed((12.0, 2.0), (12.0, 22.0), a);
            pen.closed(&[(9.0, 6.0), (9.0, 18.0), (3.0, 18.0)]);
            pen.fill(
                &[(15.0, 6.0), (21.0, 18.0), (15.0, 18.0)],
                fg.gamma_multiply(0.5),
            );
        }
        Icon::Align => {
            pen.line_c(&[(4.0, 3.0), (4.0, 21.0)], a);
            pen.rect(8.0, 5.0, 20.0, 10.0);
            pen.rect(8.0, 14.0, 16.0, 19.0);
            pen.head(6.5, 7.5, -1.0, 0.0, fg);
        }
        Icon::Eraser => {
            pen.fill(
                &[(10.0, 6.0), (18.0, 14.0), (13.0, 19.0), (5.0, 11.0)],
                WARM,
            );
            pen.closed(&[(10.0, 6.0), (14.0, 2.0), (22.0, 10.0), (18.0, 14.0)]);
            pen.closed(&[(10.0, 6.0), (18.0, 14.0), (13.0, 19.0), (5.0, 11.0)]);
            pen.line(&[(4.0, 21.0), (20.0, 21.0)]);
        }
        Icon::Paint => {
            pen.closed(&[(5.0, 10.0), (12.0, 3.0), (19.0, 10.0), (12.0, 17.0)]);
            pen.fill(&[(5.0, 10.0), (19.0, 10.0), (12.0, 17.0)], WARM);
            pen.dot(20.0, 17.0, 2.2, WARM);
            pen.line(&[(20.0, 12.0), (20.0, 15.0)]);
        }
        Icon::Tape => {
            pen.closed(&[(2.0, 15.0), (15.0, 2.0), (22.0, 9.0), (9.0, 22.0)]);
            for i in 0..5 {
                let t = 4.0 + i as f32 * 2.6;
                let l = if i % 2 == 0 { 3.5 } else { 2.0 };
                pen.line_c(&[(t, 15.0 - (t - 2.0)), (t + l, 15.0 - (t - 2.0) + l)], a);
            }
        }
        Icon::Section => {
            pen.closed(&[(4.0, 8.0), (14.0, 4.0), (20.0, 14.0), (10.0, 18.0)]);
            pen.line_c(&[(2.0, 20.0), (22.0, 12.0)], RED);
            pen.head(7.0, 18.0, 0.4, 1.0, RED);
            pen.head(17.0, 14.0, 0.4, 1.0, RED);
        }
        Icon::Wall => {
            // Brick wall in a slight perspective.
            pen.rect_fill(3.0, 7.0, 21.0, 19.0, WARM.gamma_multiply(0.30));
            pen.rect(3.0, 7.0, 21.0, 19.0);
            pen.line(&[(3.0, 11.0), (21.0, 11.0)]);
            pen.line(&[(3.0, 15.0), (21.0, 15.0)]);
            for (x, y0, y1) in [
                (9.0, 7.0, 11.0),
                (15.0, 7.0, 11.0),
                (6.0, 11.0, 15.0),
                (12.0, 11.0, 15.0),
                (18.0, 11.0, 15.0),
                (9.0, 15.0, 19.0),
                (15.0, 15.0, 19.0),
            ] {
                pen.line(&[(x, y0), (x, y1)]);
            }
        }
        Icon::Floor => {
            pen.fill(
                &[(2.0, 14.0), (12.0, 9.0), (22.0, 14.0), (12.0, 19.0)],
                a.gamma_multiply(0.35),
            );
            pen.closed(&[(2.0, 14.0), (12.0, 9.0), (22.0, 14.0), (12.0, 19.0)]);
            pen.line(&[
                (2.0, 14.0),
                (2.0, 16.0),
                (12.0, 21.0),
                (22.0, 16.0),
                (22.0, 14.0),
            ]);
        }
        Icon::Door => {
            pen.line(&[(3.0, 21.0), (21.0, 21.0)]);
            pen.rect(5.0, 3.0, 15.0, 21.0);
            pen.fill(
                &[(5.0, 3.0), (11.0, 5.0), (11.0, 23.0), (5.0, 21.0)],
                WARM.gamma_multiply(0.6),
            );
            pen.dot(9.5, 13.0, 1.0, fg);
        }
        Icon::Window => {
            pen.rect_fill(4.0, 4.0, 20.0, 20.0, a.gamma_multiply(0.25));
            pen.rect(4.0, 4.0, 20.0, 20.0);
            pen.line(&[(12.0, 4.0), (12.0, 20.0)]);
            pen.line(&[(4.0, 12.0), (20.0, 12.0)]);
        }
        Icon::Roof => {
            pen.closed(&[(2.0, 13.0), (12.0, 4.0), (22.0, 13.0)]);
            pen.rect(5.0, 13.0, 19.0, 21.0);
        }
        Icon::Column => {
            pen.rect(9.0, 5.0, 15.0, 19.0);
            pen.line(&[(6.0, 3.0), (18.0, 3.0), (18.0, 5.0), (6.0, 5.0), (6.0, 3.0)]);
            pen.line(&[
                (6.0, 19.0),
                (18.0, 19.0),
                (18.0, 21.0),
                (6.0, 21.0),
                (6.0, 19.0),
            ]);
        }
        Icon::Stair => {
            pen.line(&[
                (3.0, 21.0),
                (3.0, 17.0),
                (8.0, 17.0),
                (8.0, 12.0),
                (13.0, 12.0),
                (13.0, 7.0),
                (18.0, 7.0),
                (18.0, 3.0),
                (21.0, 3.0),
            ]);
        }
        Icon::Level => {
            pen.line_c(&[(2.0, 12.0), (16.0, 12.0)], a);
            pen.fill(&[(16.0, 12.0), (20.0, 8.0), (20.0, 16.0)], a);
            pen.dashed((2.0, 19.0), (22.0, 19.0), faint);
            pen.dashed((2.0, 5.0), (22.0, 5.0), faint);
        }
        Icon::Subtract => {
            pen.rect(3.0, 3.0, 15.0, 15.0);
            pen.circle_c(15.0, 15.0, 6.0, a);
            pen.line_c(&[(9.0, 20.0), (21.0, 20.0)], RED);
        }
        Icon::Unite => {
            pen.rect_fill(3.0, 3.0, 15.0, 15.0, a.gamma_multiply(0.35));
            pen.painter
                .circle_filled(pen.p(15.0, 15.0), 6.0 * pen.k, a.gamma_multiply(0.35));
            pen.rect(3.0, 3.0, 15.0, 15.0);
            pen.circle(15.0, 15.0, 6.0);
        }
        Icon::Intersect => {
            pen.rect(3.0, 3.0, 15.0, 15.0);
            pen.circle(15.0, 15.0, 6.0);
            pen.rect_fill(10.0, 10.0, 15.0, 15.0, a);
        }
        Icon::Cut => {
            pen.rect(3.0, 8.0, 21.0, 20.0);
            pen.rect_fill(9.0, 4.0, 15.0, 14.0, a.gamma_multiply(0.45));
            pen.painter.rect_stroke(
                Rect::from_min_max(pen.p(9.0, 4.0), pen.p(15.0, 14.0)),
                0.0,
                Stroke::new(pen.w(), a),
                egui::StrokeKind::Middle,
            );
        }
        Icon::Join => {
            pen.rect(3.0, 6.0, 13.0, 18.0);
            pen.rect(11.0, 6.0, 21.0, 18.0);
            pen.rect_fill(11.0, 6.0, 13.0, 18.0, a);
        }
        Icon::Unjoin => {
            pen.rect(2.0, 6.0, 10.0, 18.0);
            pen.rect(14.0, 6.0, 22.0, 18.0);
            pen.dashed((12.0, 3.0), (12.0, 21.0), RED);
        }
        Icon::SwitchJoin => {
            pen.rect(3.0, 6.0, 13.0, 18.0);
            pen.rect(11.0, 6.0, 21.0, 18.0);
            pen.arc(
                12.0,
                6.0,
                4.0,
                std::f32::consts::PI,
                2.0 * std::f32::consts::PI,
                a,
            );
            pen.head(16.0, 6.5, 0.0, 1.0, a);
        }
        Icon::Delete => {
            pen.line_c(&[(5.0, 5.0), (19.0, 19.0)], RED);
            pen.line_c(&[(19.0, 5.0), (5.0, 19.0)], RED);
        }
        Icon::Pin => {
            pen.fill(&[(8.0, 3.0), (16.0, 3.0), (15.0, 11.0), (9.0, 11.0)], a);
            pen.fill(&[(5.0, 11.0), (19.0, 11.0), (19.0, 13.0), (5.0, 13.0)], fg);
            pen.line(&[(12.0, 13.0), (12.0, 22.0)]);
        }
        Icon::Unpin => {
            pen.closed(&[(8.0, 3.0), (16.0, 3.0), (15.0, 11.0), (9.0, 11.0)]);
            pen.line(&[(5.0, 12.0), (19.0, 12.0)]);
            pen.line(&[(12.0, 13.0), (12.0, 22.0)]);
            pen.line_c(&[(3.0, 21.0), (21.0, 3.0)], RED);
        }
        Icon::Hide | Icon::Unhide => {
            pen.arc(12.0, 18.0, 11.0, -2.6, -0.54, fg);
            pen.arc(12.0, 6.0, 11.0, 0.54, 2.6, fg);
            pen.circle_c(12.0, 12.0, 3.0, a);
            if icon == Icon::Hide {
                pen.line_c(&[(4.0, 20.0), (20.0, 4.0)], RED);
            }
        }
        Icon::Undo | Icon::Redo => {
            let flip = icon == Icon::Redo;
            let x = |v: f32| if flip { 24.0 - v } else { v };
            pen.arc(
                x(12.0),
                13.0,
                7.0,
                if flip {
                    -0.2
                } else {
                    std::f32::consts::PI + 0.2
                },
                if flip {
                    -std::f32::consts::PI * 0.9
                } else {
                    std::f32::consts::PI * 1.9
                },
                fg,
            );
            pen.line(&[(x(5.0), 13.0), (x(5.0), 19.0)]);
            pen.head(x(5.0), 7.5, 0.0, -1.0, a);
        }
        Icon::Save => {
            pen.closed(&[
                (4.0, 4.0),
                (17.0, 4.0),
                (20.0, 7.0),
                (20.0, 20.0),
                (4.0, 20.0),
            ]);
            pen.rect_fill(7.0, 4.0, 15.0, 9.0, a);
            pen.rect(7.0, 13.0, 17.0, 20.0);
        }
        Icon::Open => {
            pen.closed(&[
                (3.0, 6.0),
                (9.0, 6.0),
                (11.0, 8.0),
                (20.0, 8.0),
                (20.0, 19.0),
                (3.0, 19.0),
            ]);
            pen.fill(
                &[(5.0, 11.0), (22.0, 11.0), (20.0, 19.0), (3.0, 19.0)],
                WARM.gamma_multiply(0.7),
            );
        }
        Icon::New => {
            pen.closed(&[
                (5.0, 3.0),
                (14.0, 3.0),
                (19.0, 8.0),
                (19.0, 21.0),
                (5.0, 21.0),
            ]);
            pen.line(&[(14.0, 3.0), (14.0, 8.0), (19.0, 8.0)]);
            pen.line_c(&[(12.0, 11.0), (12.0, 18.0)], a);
            pen.line_c(&[(8.5, 14.5), (15.5, 14.5)], a);
        }
        Icon::Paste => {
            pen.rect(5.0, 5.0, 19.0, 21.0);
            pen.rect_fill(9.0, 3.0, 15.0, 7.0, a);
            pen.line(&[(8.0, 11.0), (16.0, 11.0)]);
            pen.line(&[(8.0, 15.0), (16.0, 15.0)]);
        }
        Icon::ZoomExtents => {
            for (x, y, dx, dy) in [
                (3.0, 3.0, 1.0, 0.0),
                (21.0, 3.0, 0.0, 1.0),
                (21.0, 21.0, -1.0, 0.0),
                (3.0, 21.0, 0.0, -1.0),
            ] {
                pen.line_c(&[(x, y), (x + dx * 5.0, y + dy * 5.0)], a);
            }
            pen.line_c(&[(3.0, 3.0), (3.0, 8.0)], a);
            pen.line_c(&[(21.0, 3.0), (16.0, 3.0)], a);
            pen.line_c(&[(21.0, 21.0), (21.0, 16.0)], a);
            pen.line_c(&[(3.0, 21.0), (8.0, 21.0)], a);
            pen.circle(11.0, 11.0, 4.5);
            pen.line(&[(14.5, 14.5), (18.0, 18.0)]);
        }
        Icon::ViewIso => {
            pen.closed(&[(12.0, 3.0), (20.0, 7.5), (12.0, 12.0), (4.0, 7.5)]);
            pen.line(&[
                (4.0, 7.5),
                (4.0, 16.5),
                (12.0, 21.0),
                (20.0, 16.5),
                (20.0, 7.5),
            ]);
            pen.line(&[(12.0, 12.0), (12.0, 21.0)]);
            pen.fill(
                &[(12.0, 3.0), (20.0, 7.5), (12.0, 12.0), (4.0, 7.5)],
                a.gamma_multiply(0.4),
            );
        }
        Icon::ViewTop => {
            pen.rect_fill(5.0, 5.0, 19.0, 19.0, a.gamma_multiply(0.4));
            pen.rect(5.0, 5.0, 19.0, 19.0);
            pen.dot(12.0, 12.0, 1.5, fg);
        }
        Icon::ViewFront => {
            pen.rect(5.0, 7.0, 19.0, 19.0);
            pen.rect_fill(5.0, 7.0, 19.0, 19.0, a.gamma_multiply(0.4));
            pen.line(&[(5.0, 7.0), (9.0, 3.0), (23.0, 3.0), (19.0, 7.0)]);
        }
        Icon::Parallel => {
            pen.line(&[(4.0, 6.0), (20.0, 6.0)]);
            pen.line(&[(4.0, 12.0), (20.0, 12.0)]);
            pen.line(&[(4.0, 18.0), (20.0, 18.0)]);
            pen.head(20.0, 12.0, 1.0, 0.0, a);
        }
        Icon::Panels => {
            pen.rect(3.0, 4.0, 21.0, 20.0);
            pen.line(&[(15.0, 4.0), (15.0, 20.0)]);
            pen.line(&[(15.0, 12.0), (21.0, 12.0)]);
            pen.rect_fill(15.0, 4.0, 21.0, 12.0, a.gamma_multiply(0.5));
        }
        Icon::ResetLayout => {
            pen.rect(3.0, 4.0, 21.0, 20.0);
            pen.line(&[(15.0, 4.0), (15.0, 20.0)]);
            pen.arc(9.0, 12.0, 3.5, -2.5, 2.5, a);
            pen.head(6.0, 10.0, 0.3, -1.0, a);
        }
        Icon::Settings => {
            pen.circle(12.0, 12.0, 3.0);
            for i in 0..8 {
                let t = std::f32::consts::FRAC_PI_4 * i as f32;
                pen.line(&[
                    (12.0 + 6.0 * t.cos(), 12.0 + 6.0 * t.sin()),
                    (12.0 + 9.0 * t.cos(), 12.0 + 9.0 * t.sin()),
                ]);
            }
            pen.circle(12.0, 12.0, 6.0);
        }
        Icon::Materials => {
            pen.painter
                .circle_filled(pen.p(9.0, 9.0), 5.0 * pen.k, WARM);
            pen.painter.circle_filled(pen.p(15.0, 9.0), 5.0 * pen.k, a);
            pen.painter.circle_filled(
                pen.p(12.0, 15.0),
                5.0 * pen.k,
                Color32::from_rgb(90, 170, 90),
            );
        }
        Icon::Phases => {
            pen.line(&[(3.0, 12.0), (21.0, 12.0)]);
            pen.dot(5.0, 12.0, 2.2, faint);
            pen.dot(12.0, 12.0, 2.2, a);
            pen.dot(19.0, 12.0, 2.2, WARM);
        }
        Icon::Options => {
            pen.line(&[(4.0, 12.0), (10.0, 12.0)]);
            pen.line(&[(10.0, 12.0), (18.0, 5.0)]);
            pen.line(&[(10.0, 12.0), (18.0, 19.0)]);
            pen.dot(18.0, 5.0, 2.2, a);
            pen.dot(18.0, 19.0, 2.2, WARM);
        }
        Icon::Keyboard => {
            pen.rect(2.0, 6.0, 22.0, 18.0);
            for y in [9.5, 12.5] {
                for i in 0..6 {
                    pen.dot(5.0 + i as f32 * 2.8, y, 0.8, fg);
                }
            }
            pen.line_c(&[(7.0, 15.5), (17.0, 15.5)], a);
        }
        Icon::Palette => {
            pen.rect(3.0, 5.0, 21.0, 19.0);
            pen.line_c(&[(6.0, 9.0), (9.0, 12.0), (6.0, 15.0)], a);
            pen.line(&[(11.0, 15.0), (17.0, 15.0)]);
        }
        Icon::Ai => {
            // A spark: four-point star with a small one.
            pen.fill(&[(12.0, 2.0), (14.0, 10.0), (12.0, 12.0), (10.0, 10.0)], a);
            pen.fill(&[(22.0, 12.0), (14.0, 14.0), (12.0, 12.0), (14.0, 10.0)], a);
            pen.fill(&[(12.0, 22.0), (10.0, 14.0), (12.0, 12.0), (14.0, 14.0)], a);
            pen.fill(&[(2.0, 12.0), (10.0, 10.0), (12.0, 12.0), (10.0, 14.0)], a);
            pen.dot(19.0, 5.0, 1.6, WARM);
        }
        Icon::Agent => {
            pen.rect(4.0, 7.0, 20.0, 19.0);
            pen.dot(9.0, 13.0, 1.6, a);
            pen.dot(15.0, 13.0, 1.6, a);
            pen.line(&[(12.0, 7.0), (12.0, 3.0)]);
            pen.dot(12.0, 3.0, 1.4, WARM);
        }
        Icon::Accept => {
            pen.line_c(
                &[(4.0, 13.0), (10.0, 19.0), (20.0, 6.0)],
                Color32::from_rgb(60, 170, 90),
            );
        }
        Icon::Reject => {
            pen.line_c(&[(6.0, 6.0), (18.0, 18.0)], RED);
            pen.line_c(&[(18.0, 6.0), (6.0, 18.0)], RED);
        }
        Icon::Plugin => {
            pen.closed(&[
                (4.0, 8.0),
                (9.0, 8.0),
                (9.0, 5.0),
                (13.0, 5.0),
                (13.0, 8.0),
                (18.0, 8.0),
                (18.0, 12.0),
                (21.0, 12.0),
                (21.0, 16.0),
                (18.0, 16.0),
                (18.0, 20.0),
                (4.0, 20.0),
            ]);
            pen.rect_fill(6.0, 10.0, 16.0, 18.0, a.gamma_multiply(0.4));
        }
        Icon::Reload => {
            pen.arc(12.0, 12.0, 7.5, -1.2, 4.3, fg);
            pen.head(
                12.0 + 7.5 * (-1.2f32).cos(),
                12.0 + 7.5 * (-1.2f32).sin(),
                1.0,
                0.3,
                a,
            );
        }
        Icon::Existing => {
            pen.rect_fill(4.0, 6.0, 20.0, 18.0, Color32::from_gray(150));
            pen.rect(4.0, 6.0, 20.0, 18.0);
        }
        Icon::Demolish => {
            pen.dashed((4.0, 6.0), (20.0, 6.0), RED);
            pen.dashed((20.0, 6.0), (20.0, 18.0), RED);
            pen.dashed((20.0, 18.0), (4.0, 18.0), RED);
            pen.dashed((4.0, 18.0), (4.0, 6.0), RED);
            pen.line_c(&[(7.0, 9.0), (17.0, 15.0)], RED);
        }
        Icon::NewConstruction => {
            pen.rect_fill(4.0, 6.0, 20.0, 18.0, a.gamma_multiply(0.45));
            pen.rect(4.0, 6.0, 20.0, 18.0);
            pen.line_c(&[(12.0, 9.0), (12.0, 15.0)], fg);
            pen.line_c(&[(9.0, 12.0), (15.0, 12.0)], fg);
        }
        Icon::EditType => {
            pen.rect(3.0, 3.0, 13.0, 13.0);
            pen.rect(7.0, 7.0, 17.0, 17.0);
            pen.line_c(&[(13.0, 21.0), (21.0, 13.0)], a);
            pen.fill(&[(12.0, 22.0), (13.0, 19.0), (15.0, 21.0)], a);
        }
        Icon::Orbit => {
            pen.circle(12.0, 12.0, 3.0);
            pen.arc(12.0, 12.0, 9.0, 0.3, 2.8, a);
            pen.arc(12.0, 12.0, 9.0, 3.4, 5.9, a);
            pen.head(
                12.0 + 9.0 * 2.8f32.cos(),
                12.0 + 9.0 * 2.8f32.sin(),
                -0.3,
                -1.0,
                a,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_an_icon() {
        for k in ToolKind::ALL {
            let _ = Icon::of_tool(k);
        }
    }
}
