//! Connector snapping (ADR 0019 §12): the open connectors of MEP elements
//! (curve ends, fittings, equipment, fixtures) as snap candidates for the
//! MEP routing tools, drawn as `+` glyphs and picked within a screen-pixel
//! tolerance like any point snap (D-60). Pure and deterministic.

use crate::{screen_dist, Projector, SAME_PIXEL};
use ferro_core::model::mep::{connectors_of, ConnectorDomain, ConnectorShape};
use ferro_core::model::{Document, ElementId};
use ferro_core::{Point3, UnitVec3};
use std::collections::BTreeSet;

/// An open connector: no MEP connection row uses it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OpenConnector {
    /// Connector origin, model coordinates (mm).
    pub point: Point3,
    pub element: ElementId,
    /// The connector's index on its element (0 / 1 on an MEP curve).
    pub index: u32,
    pub domain: ConnectorDomain,
    /// Points out of the element, into what it connects to.
    pub direction: UnitVec3,
    /// Section and size (mm).
    pub shape: ConnectorShape,
}

/// The open connectors of a document, in element then index order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ConnectorScene {
    pub connectors: Vec<OpenConnector>,
}

impl ConnectorScene {
    /// Every open connector of `doc` except those of `exclude`.
    pub fn from_document(doc: &Document, exclude: &[ElementId]) -> ConnectorScene {
        let used: BTreeSet<(ElementId, u32)> = doc
            .relationships()
            .filter_map(|r| Some((r.connectors?, r)))
            .flat_map(|(idx, r)| r.elements.iter().copied().zip(idx).collect::<Vec<_>>())
            .collect();
        let mut connectors = Vec::new();
        for e in doc.elements() {
            if exclude.contains(&e.id) {
                continue;
            }
            for c in connectors_of(doc, e) {
                if used.contains(&(e.id, c.index)) {
                    continue;
                }
                connectors.push(OpenConnector {
                    point: c.origin,
                    element: e.id,
                    index: c.index,
                    domain: c.domain,
                    direction: c.direction,
                    shape: c.shape,
                });
            }
        }
        ConnectorScene { connectors }
    }

    /// The open connectors of one domain.
    pub fn of_domain(&self, domain: ConnectorDomain) -> impl Iterator<Item = &OpenConnector> {
        self.connectors.iter().filter(move |c| c.domain == domain)
    }
}

/// The open connector of `domain` nearest the cursor within `tolerance_px`
/// screen pixels; among connectors on (almost) the same pixel, the one
/// nearer the camera (`depth` = distance along the view ray) wins. `None`
/// when no connector is close enough or none projects.
pub fn snap_connector(
    scene: &ConnectorScene,
    domain: ConnectorDomain,
    cursor: [f32; 2],
    proj: &dyn Projector,
    depth: &dyn Fn(Point3) -> f64,
    tolerance_px: f32,
) -> Option<OpenConnector> {
    let mut best: Option<(f32, f64, OpenConnector)> = None;
    for c in scene.of_domain(domain) {
        let Some(d) = screen_dist(proj, c.point, cursor).filter(|d| *d <= tolerance_px) else {
            continue;
        };
        let z = depth(c.point);
        let better = best.as_ref().is_none_or(|(bd, bz, _)| {
            if (d - bd).abs() > SAME_PIXEL {
                d < *bd
            } else {
                z < *bz
            }
        });
        if better {
            best = Some((d, z, *c));
        }
    }
    best.map(|(_, _, c)| c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ferro_core::ops::{AnyCommand, ExecContext, SequentialIds};
    use ferro_core::Session;

    /// Plan view, 1 px = 10 mm.
    struct Top;
    impl Projector for Top {
        fn project(&self, p: Point3) -> Option<[f32; 2]> {
            Some([(p.x / 10.0) as f32, (-p.y / 10.0) as f32])
        }
    }

    fn run(s: &mut Session, name: &str, args: serde_json::Value) -> serde_json::Value {
        let c = AnyCommand::from_tool(name, &args).expect("args");
        s.execute(c, &ExecContext::user()).expect("runs").output
    }

    /// An L of two DN 50 pipes (one elbow) and a lone conduit, `x0` out.
    fn doc(x0: f64) -> (Session, Vec<ElementId>) {
        let mut s = Session::new(Document::new("c"), Box::new(SequentialIds::new(1)));
        let l = run(
            &mut s,
            "create_level",
            serde_json::json!({"name": "L", "elevation": 0}),
        );
        let p = |x: f64, y: f64| serde_json::json!([x0 + x, y, 2700.0]);
        let o = run(
            &mut s,
            "create_pipe",
            serde_json::json!({"points": [p(0.0, 0.0), p(4000.0, 0.0), p(4000.0, 3000.0)], "level": l["element"]}),
        );
        run(
            &mut s,
            "create_conduit",
            serde_json::json!({"points": [p(0.0, 5000.0), p(2000.0, 5000.0)], "level": l["element"]}),
        );
        let ids = serde_json::from_value(o["curves"].clone()).expect("ids");
        (s, ids)
    }

    fn flat(_: Point3) -> f64 {
        0.0
    }

    #[test]
    fn only_open_connectors_are_listed() {
        let (s, c) = doc(0.0);
        let scene = ConnectorScene::from_document(s.doc(), &[]);
        let pipes: Vec<(ElementId, u32)> = scene
            .of_domain(ConnectorDomain::Piping)
            .map(|c| (c.element, c.index))
            .collect();
        // The two outer ends; the ends at the elbow and the elbow are joined.
        assert_eq!(pipes, [(c[0], 0), (c[1], 1)]);
        assert_eq!(scene.of_domain(ConnectorDomain::Conduit).count(), 2);
        let none = ConnectorScene::from_document(s.doc(), &[c[0], c[1]]);
        assert_eq!(none.of_domain(ConnectorDomain::Piping).count(), 0);
    }

    #[test]
    fn snaps_within_pixels_by_domain_at_5_km() {
        for x0 in [0.0, 5_000_000.0] {
            let (s, c) = doc(x0);
            let scene = ConnectorScene::from_document(s.doc(), &[]);
            let at = |x: f64, y: f64| Top.project(Point3::new(x0 + x, y, 0.0)).expect("px");
            let pick = |d: ConnectorDomain, px: [f32; 2]| {
                snap_connector(&scene, d, px, &Top, &flat, 12.0).map(|h| (h.element, h.index))
            };
            // 8 px from the open start of the first pipe.
            assert_eq!(
                pick(ConnectorDomain::Piping, at(80.0, 0.0)),
                Some((c[0], 0))
            );
            // 13 px away: outside the tolerance.
            assert_eq!(pick(ConnectorDomain::Piping, at(130.0, 0.0)), None);
            // A conduit end under the cursor is not a pipe connector.
            assert_eq!(pick(ConnectorDomain::Piping, at(0.0, 5000.0)), None);
            assert!(pick(ConnectorDomain::Conduit, at(0.0, 5000.0)).is_some());
        }
    }

    #[test]
    fn the_nearer_connector_wins_and_the_camera_breaks_ties() {
        let a = OpenConnector {
            point: Point3::new(0.0, 0.0, 0.0),
            element: ElementId(1),
            index: 0,
            domain: ConnectorDomain::Piping,
            direction: UnitVec3::X,
            shape: ConnectorShape::Round { diameter: 50.0 },
        };
        let b = OpenConnector {
            point: Point3::new(0.0, 0.0, 3000.0),
            element: ElementId(2),
            ..a
        };
        let c = OpenConnector {
            point: Point3::new(50.0, 0.0, 0.0),
            element: ElementId(3),
            ..a
        };
        let scene = ConnectorScene {
            connectors: vec![a, b, c],
        };
        // Looking down: b (z 3000) is nearer the camera than a at the same pixel.
        let depth = |p: Point3| 10_000.0 - p.z;
        let hit = snap_connector(
            &scene,
            ConnectorDomain::Piping,
            [0.0, 0.0],
            &Top,
            &depth,
            12.0,
        );
        assert_eq!(hit.map(|h| h.element), Some(ElementId(2)));
        // Nearer on screen beats nearer to the camera.
        let hit = snap_connector(
            &scene,
            ConnectorDomain::Piping,
            [4.0, 0.0],
            &Top,
            &depth,
            12.0,
        );
        assert_eq!(hit.map(|h| h.element), Some(ElementId(3)));
        let empty = ConnectorScene::default();
        let none = snap_connector(
            &empty,
            ConnectorDomain::Piping,
            [0.0, 0.0],
            &Top,
            &depth,
            12.0,
        );
        assert_eq!(none, None);
    }
}
