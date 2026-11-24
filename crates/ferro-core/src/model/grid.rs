//! Grids (ADR 0015 §5, D-16): named vertical datum planes through a line,
//! an arc or a connected chain of them in plan. No body geometry.

use super::generate::GenIssue;
use super::{Category, Document, Element, ElementBody, EXTENT_LIMIT_MM};
use crate::geom::Curve;
use crate::math::{tol, Length, Point3};
use serde::{Deserialize, Serialize};

/// Vertical extent of a grid: bottom and top elevations (mm).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GridExtent {
    pub bottom: Length,
    pub top: Length,
}

/// A grid instance: `curves` is a connected chain (one curve for a plain
/// grid) in plan; z is ignored. Its name (`Element::name`) is unique among
/// grids. Without `extent` it spans every level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub curves: Vec<Curve>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extent: Option<GridExtent>,
}

impl Grid {
    /// Plan length of the chain (mm).
    pub fn length(&self) -> f64 {
        self.curves.iter().map(Curve::length).sum()
    }

    /// Points that place the grid: each curve's ends and arc middles.
    pub fn placement_points(&self) -> Vec<Point3> {
        let mut out = Vec::new();
        for c in &self.curves {
            out.push(c.start());
            if !matches!(c, Curve::Line(_)) {
                out.push(c.point_at(0.5));
            }
            out.push(c.end());
        }
        out
    }
}

/// Problems of a grid: `ferro.grid.too_short` (no curve or under 0.5 mm in
/// all), `ferro.geom.loop_not_connected` (a gap in the chain),
/// `ferro.geom.degenerate` (top of the extent not above its bottom),
/// `ferro.model.out_of_extent` (beyond 10 km). All are errors.
pub fn grid_issues(e: &Element, g: &Grid) -> Vec<GenIssue> {
    let mut out = Vec::new();
    if g.curves.is_empty() || g.length() + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
        out.push(GenIssue::error(
            "ferro.grid.too_short",
            format!("{}: a grid must be at least 0.5 mm long", e.label()),
            e.id,
        ));
    }
    let flat = |p: Point3| Point3::new(p.x, p.y, 0.0);
    if g.curves
        .windows(2)
        .any(|w| !flat(w[0].end()).is_almost_equal(flat(w[1].start())))
    {
        out.push(GenIssue::error(
            "ferro.geom.loop_not_connected",
            format!("{}: grid segments must connect end to start", e.label()),
            e.id,
        ));
    }
    if let Some(x) = g.extent {
        if x.top.mm() - x.bottom.mm() + tol::PARAM_TOL < tol::SHORT_CURVE_TOL {
            out.push(GenIssue::error(
                "ferro.geom.degenerate",
                format!("{}: the grid top must be above its bottom", e.label()),
                e.id,
            ));
        }
    }
    let far = g.placement_points().iter().any(|p| {
        !p.x.is_finite()
            || !p.y.is_finite()
            || p.x.abs() > EXTENT_LIMIT_MM
            || p.y.abs() > EXTENT_LIMIT_MM
    }) || g.extent.is_some_and(|x| {
        x.bottom.mm().abs() > EXTENT_LIMIT_MM || x.top.mm().abs() > EXTENT_LIMIT_MM
    });
    if far {
        out.push(GenIssue::error(
            "ferro.model.out_of_extent",
            "geometry must stay within 10 km of the Internal Origin (D-05)",
            e.id,
        ));
    }
    out
}

/// The name after `name` in its sequence: `1` → `2`, `A` → `B`, `Z` →
/// `AA`, `A9` → `A10`; anything else gets `.1` appended.
fn successor(name: &str) -> String {
    let digits = name.len() - name.trim_end_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0 {
        let (head, num) = name.split_at(name.len() - digits);
        if let Ok(n) = num.parse::<u64>() {
            return format!("{head}{}", n.saturating_add(1));
        }
    }
    if !name.is_empty() && name.chars().all(|c| c.is_ascii_uppercase()) {
        let mut chars: Vec<u8> = name.bytes().collect();
        let mut i = chars.len();
        loop {
            if i == 0 {
                chars.insert(0, b'A');
                break;
            }
            i -= 1;
            if chars[i] == b'Z' {
                chars[i] = b'A';
            } else {
                chars[i] += 1;
                break;
            }
        }
        return String::from_utf8(chars).unwrap_or_else(|_| format!("{name}.1"));
    }
    format!("{name}.1")
}

/// `true` when a grid other than `except` is named `name`.
pub fn grid_name_taken(doc: &Document, name: &str, except: Option<super::ElementId>) -> bool {
    doc.by_category(Category::Grids).any(|e| {
        Some(e.id) != except
            && matches!(e.body, ElementBody::Grid(_))
            && e.name.as_deref() == Some(name)
    })
}

/// Name for a new grid (Revit): the successor of the last created grid's
/// name (`1, 2, 3` or `A, B, C`), skipping names in use; `1` for the
/// first grid.
pub fn next_grid_name(doc: &Document) -> String {
    let last = doc
        .by_category(Category::Grids)
        .filter(|e| matches!(e.body, ElementBody::Grid(_)))
        .max_by_key(|e| e.id)
        .and_then(|e| e.name.clone());
    let mut name = match last {
        Some(n) => successor(&n),
        None => "1".to_string(),
    };
    while grid_name_taken(doc, &name, None) {
        name = successor(&name);
    }
    name
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::{Arc, Line};
    use crate::model::{ElementId, Uid};

    fn element(g: Grid) -> Element {
        Element {
            id: ElementId(1),
            uid: Uid(1),
            category: Category::Grids,
            name: Some("1".into()),
            type_id: None,
            level_id: None,
            host_id: None,
            design_option: None,
            phase_created: None,
            phase_demolished: None,
            params: Default::default(),
            body: ElementBody::Grid(g.clone()),
            pinned: false,
            workset: None,
        }
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> Curve {
        Curve::Line(
            Line::from_points(Point3::new(a.0, a.1, 0.0), Point3::new(b.0, b.1, 0.0))
                .expect("line"),
        )
    }

    fn codes(g: Grid) -> Vec<&'static str> {
        grid_issues(&element(g.clone()), &g)
            .iter()
            .map(|i| i.code)
            .collect()
    }

    #[test]
    fn names_follow_numbers_and_letters() {
        assert_eq!(successor("1"), "2");
        assert_eq!(successor("9"), "10");
        assert_eq!(successor("A"), "B");
        assert_eq!(successor("Z"), "AA");
        assert_eq!(successor("AZ"), "BA");
        assert_eq!(successor("A9"), "A10");
        assert_eq!(successor("Grid"), "Grid.1");
        assert_eq!(successor(""), ".1");
    }

    #[test]
    fn valid_chains_and_arcs_have_no_issues() {
        let plain = Grid {
            curves: vec![line((0.0, 0.0), (0.0, 10_000.0))],
            extent: None,
        };
        assert!(codes(plain).is_empty());
        let arc = Arc::from_three_points(
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(5000.0, 2000.0, 0.0),
            Point3::new(10_000.0, 0.0, 0.0),
        )
        .expect("arc");
        let chain = Grid {
            curves: vec![line((-3000.0, 0.0), (0.0, 0.0)), Curve::Arc(arc)],
            extent: Some(GridExtent {
                bottom: Length::from_mm(-1000.0),
                top: Length::from_mm(12_000.0),
            }),
        };
        assert!(codes(chain.clone()).is_empty());
        assert_eq!(chain.placement_points().len(), 5);
    }

    #[test]
    fn degenerate_grids_fail_with_their_codes() {
        assert_eq!(
            codes(Grid {
                curves: vec![],
                extent: None
            }),
            ["ferro.grid.too_short"]
        );
        let gap = Grid {
            curves: vec![
                line((0.0, 0.0), (1000.0, 0.0)),
                line((1000.0, 50.0), (2000.0, 0.0)),
            ],
            extent: None,
        };
        assert_eq!(codes(gap), ["ferro.geom.loop_not_connected"]);
        let upside_down = Grid {
            curves: vec![line((0.0, 0.0), (1000.0, 0.0))],
            extent: Some(GridExtent {
                bottom: Length::from_mm(3000.0),
                top: Length::from_mm(0.0),
            }),
        };
        assert_eq!(codes(upside_down), ["ferro.geom.degenerate"]);
    }

    #[test]
    fn tolerance_edges_gaps_and_five_km() {
        // Chain ends 0.005 mm apart connect; 0.02 mm apart do not.
        for (d, ok) in [(0.005, true), (0.01, true), (0.02, false)] {
            let g = Grid {
                curves: vec![
                    line((0.0, 0.0), (1000.0, 0.0)),
                    line((1000.0 + d, 0.0), (2000.0, 0.0)),
                ],
                extent: None,
            };
            assert_eq!(codes(g).is_empty(), ok, "{d}");
        }
        let five_km = Grid {
            curves: vec![line((0.0, 0.0), (5.0e6, 0.0))],
            extent: None,
        };
        assert!(codes(five_km).is_empty());
        let beyond = Grid {
            curves: vec![line((0.0, 0.0), (EXTENT_LIMIT_MM + 1.0, 0.0))],
            extent: None,
        };
        assert_eq!(codes(beyond), ["ferro.model.out_of_extent"]);
    }
}
