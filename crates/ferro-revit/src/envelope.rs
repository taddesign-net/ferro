//! Roofs, ceilings and floor slopes → Revit operations (ADR 0015 §5):
//! `NewFootPrintRoof`, `NewExtrusionRoof`, `Ceiling.Create` and the floor
//! slope arrow. Lengths in feet, angles in radians.

use crate::ft;
use crate::plan::{p3, r, signed_area, RevitOp};
use ferro_core::model::{Ceiling, Roof, RoofShape, Slope};
use ferro_core::Point2;
use serde::{Deserialize, Serialize};

/// One footprint edge for `FootPrintRoof`: `slope` in radians (the add-in
/// sets `SlopeAngle` to its tangent), `overhang` in feet.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OpRoofEdge {
    pub defines_slope: bool,
    pub slope: f64,
    pub overhang: f64,
}

/// A slope arrow on an outline edge: index into the first loop as sent and
/// angle in radians (positive rises into the outline).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OpSlope {
    pub edge: usize,
    pub angle: f64,
}

/// Fields every roof and ceiling operation carries.
pub(crate) struct Common {
    pub uid: String,
    pub name: Option<String>,
    pub type_uid: String,
    pub level_uid: String,
    pub phase_created: Option<String>,
    pub phase_demolished: Option<String>,
    pub pinned: bool,
}

/// Rounded radians so signatures ignore float noise.
pub(crate) fn rad(a: f64) -> f64 {
    (a * 1e12).round() / 1e12
}

/// The slope of an outline as sent: when the outline is sent reversed
/// (`ccw` false), edge `i` becomes edge `n - 2 - i`.
pub(crate) fn op_slope(s: &Slope, outer: &[Point2], ccw: bool) -> OpSlope {
    let n = outer.len().max(1);
    let edge = if ccw {
        s.edge
    } else {
        (2 * n - 2 - s.edge % n) % n
    };
    OpSlope {
        edge,
        angle: rad(s.angle.rad()),
    }
}

/// The operation for a roof at level elevation `z` (mm).
pub(crate) fn roof_op(rf: &Roof, z: f64, c: Common) -> RevitOp {
    match &rf.shape {
        RoofShape::Footprint {
            points,
            edges,
            cut_off,
        } => {
            let mut pts: Vec<Point2> = points.clone();
            let mut eds = edges.clone();
            if signed_area(&pts) < 0.0 {
                let n = pts.len();
                pts.reverse();
                let old = eds.clone();
                for (k, e) in eds.iter_mut().enumerate() {
                    if let Some(o) = old.get((2 * n - 2 - k) % n.max(1)) {
                        *e = *o;
                    }
                }
            }
            RevitOp::FootprintRoof {
                uid: c.uid,
                signature: String::new(),
                name: c.name,
                type_uid: c.type_uid,
                level_uid: c.level_uid,
                footprint: pts.iter().map(|p| p3(p.x, p.y, z)).collect(),
                edges: eds
                    .iter()
                    .map(|e| OpRoofEdge {
                        defines_slope: e.defines_slope,
                        slope: rad(e.slope.rad()),
                        overhang: r(ft(e.overhang.mm())),
                    })
                    .collect(),
                base_offset: r(ft(rf.base_offset.mm())),
                cut_off: cut_off.map(|h| r(ft(h.mm()))),
                phase_created: c.phase_created,
                phase_demolished: c.phase_demolished,
                pinned: c.pinned,
            }
        }
        RoofShape::Extrusion {
            profile,
            start,
            end,
        } => {
            let base = z + rf.base_offset.mm();
            let (first, last) = (profile.first(), profile.last());
            let normal = match (first, last) {
                (Some(a), Some(b)) => {
                    let (dx, dy) = (b.x - a.x, b.y - a.y);
                    let l = (dx * dx + dy * dy).sqrt().max(f64::MIN_POSITIVE);
                    [rad(dy / l), rad(-dx / l), 0.0]
                }
                _ => [0.0, 0.0, 0.0],
            };
            RevitOp::ExtrusionRoof {
                uid: c.uid,
                signature: String::new(),
                name: c.name,
                type_uid: c.type_uid,
                level_uid: c.level_uid,
                profile: profile.iter().map(|p| p3(p.x, p.y, base + p.z)).collect(),
                normal,
                start: r(ft(start.mm())),
                end: r(ft(end.mm())),
                phase_created: c.phase_created,
                phase_demolished: c.phase_demolished,
                pinned: c.pinned,
            }
        }
    }
}

/// The operation for a ceiling at level elevation `z` (mm).
pub(crate) fn ceiling_op(ce: &Ceiling, z: f64, c: Common) -> RevitOp {
    let ring = |pts: &[Point2], ccw: bool| -> Vec<[f64; 3]> {
        let mut v: Vec<[f64; 3]> = pts.iter().map(|p| p3(p.x, p.y, z)).collect();
        if (signed_area(pts) > 0.0) != ccw {
            v.reverse();
        }
        v
    };
    let mut loops = vec![ring(&ce.outer, true)];
    loops.extend(ce.holes.iter().map(|h| ring(h, false)));
    RevitOp::Ceiling {
        uid: c.uid,
        signature: String::new(),
        name: c.name,
        type_uid: c.type_uid,
        level_uid: c.level_uid,
        loops,
        offset: r(ft(ce.offset.mm())),
        slope: ce
            .slope
            .map(|s| op_slope(&s, &ce.outer, signed_area(&ce.outer) > 0.0)),
        phase_created: c.phase_created,
        phase_demolished: c.phase_demolished,
        pinned: c.pinned,
    }
}

#[cfg(test)]
mod tests {
    use crate::plan::tests_support::house;
    use crate::{plan, RevitOp, RevitState};
    use ferro_core::ops::{AnyCommand, ExecContext};
    use serde_json::json;

    fn run(s: &mut ferro_core::Session, name: &str, args: serde_json::Value) {
        s.execute(
            AnyCommand::from_tool(name, &args).expect("args"),
            &ExecContext::user(),
        )
        .unwrap_or_else(|f| panic!("{name}: {f:?}"));
    }

    #[test]
    fn roofs_ceilings_and_floor_slopes_become_native_operations() {
        let mut s = house();
        // A clockwise footprint with a gable on its first edge.
        run(
            &mut s,
            "create_roof",
            json!({"points": [{"x":0,"y":0},{"x":0,"y":3048},{"x":6096,"y":3048},{"x":6096,"y":0}],
                   "level": 2, "slope": 0.5, "overhang": 304.8,
                   "edges": [{"defines_slope": false}, {}, {"defines_slope": false}, {}]}),
        );
        run(
            &mut s,
            "create_roof",
            json!({"profile": [{"x":0,"y":5000,"z":0},{"x":0,"y":6524,"z":1000},{"x":0,"y":8048,"z":0}],
                   "extrusion_end": 3048, "level": 2}),
        );
        run(
            &mut s,
            "create_ceiling",
            json!({"points": [{"x":0,"y":0},{"x":6096,"y":0},{"x":6096,"y":3048},{"x":0,"y":3048}],
                   "level": 1, "offset": 2438.4, "slope": {"edge": 1, "angle": 0.1}}),
        );
        let floor = s
            .doc()
            .elements()
            .find(|e| matches!(e.body, ferro_core::model::ElementBody::Floor(_)))
            .map(|e| e.id)
            .expect("floor");
        run(
            &mut s,
            "set_floor",
            json!({"floor": floor, "slope": {"edge": 0, "angle": 0.05}}),
        );
        let first = |pred: fn(&ferro_core::model::ElementBody) -> bool| {
            s.doc()
                .elements()
                .find(|e| pred(&e.body))
                .map(|e| (e.id, e.uid.to_string()))
                .expect("element")
        };
        let (wall, wall_uid) = first(|b| matches!(b, ferro_core::model::ElementBody::Wall(_)));
        let (roof_id, roof_uid) = first(|b| matches!(b, ferro_core::model::ElementBody::Roof(_)));
        run(
            &mut s,
            "create_relationship",
            json!({"kind": "attach", "elements": [wall, roof_id]}),
        );
        let ops = plan(s.doc(), &RevitState::default(), None);
        assert!(ops.iter().any(|o| matches!(o,
            RevitOp::Wall { uid, attach_top_uid: Some(r), .. } if *uid == wall_uid && *r == roof_uid)));
        assert_eq!(
            ops.iter()
                .filter(|o| matches!(
                    o,
                    RevitOp::Wall {
                        attach_top_uid: Some(_),
                        ..
                    }
                ))
                .count(),
            1
        );
        let roof = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::FootprintRoof {
                    footprint, edges, ..
                } => Some((footprint.clone(), edges.clone())),
                _ => None,
            })
            .expect("footprint roof");
        // Sent counter-clockwise: the gables (edges 0 and 2) stay gables.
        assert_eq!(roof.0[1], [20.0, 10.0, 10.0]);
        assert_eq!(
            roof.1.iter().map(|e| e.defines_slope).collect::<Vec<_>>(),
            [false, true, false, true]
        );
        assert!((roof.1[1].overhang - 1.0).abs() < 1e-9);
        let x = ops
            .iter()
            .find_map(|o| match o {
                RevitOp::ExtrusionRoof {
                    normal,
                    end,
                    profile,
                    ..
                } => Some((*normal, *end, profile.clone())),
                _ => None,
            })
            .expect("extrusion roof");
        assert_eq!(x.0, [1.0, 0.0, 0.0]);
        assert!((x.1 - 10.0).abs() < 1e-9);
        assert!((x.2[0][2] - 10.0).abs() < 1e-9, "absolute z in feet");
        assert!(ops.iter().any(|o| matches!(o,
            RevitOp::Ceiling { slope: Some(sl), offset, .. } if sl.edge == 1 && (offset - 8.0).abs() < 1e-9)));
        assert!(ops.iter().any(|o| matches!(o,
            RevitOp::Floor { slope: Some(sl), .. } if sl.edge == 0)));
        assert!(ops.iter().any(|o| matches!(o, RevitOp::RoofType { .. })));
        assert!(ops.iter().any(|o| matches!(o, RevitOp::CeilingType { .. })));
    }
}
