//! Room commands (ADR 0015 §5): `create_room`, `set_room`,
//! `create_room_separation_lines`. Lengths in mm; each `NAME` is also the
//! MCP tool name.

use super::commands::{Command, CommandOutput};
use super::stair_commands::{check_length, check_level, top_of, update_top};
use super::{CommandError, Transaction};
use crate::geom::{Curve, Line};
use crate::math::{Length, Point2, Point3};
use crate::model::room::{room_boundary, RoomResult, DEFAULT_ROOM_HEIGHT};
use crate::model::{Category, ElementBody, ElementId, Room, RoomSeparationLine};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn check_point(p: Point3) -> Result<Point2, CommandError> {
    if !p.x.is_finite() || !p.y.is_finite() {
        return Err(err("ferro.geom.degenerate", "the point must be finite"));
    }
    Ok(Point2::new(p.x, p.y))
}

/// Whether the room regenerates enclosed, and its plan area (mm²) and
/// bounding elements, from the transaction's current document.
fn summary(tx: &Transaction, id: ElementId) -> serde_json::Value {
    let Ok(e) = tx.element(id) else {
        return json!({ "element": id });
    };
    let ElementBody::Room(r) = &e.body else {
        return json!({ "element": id });
    };
    match room_boundary(tx.doc(), e, r, &BTreeMap::new()) {
        RoomResult::Enclosed(b) => json!({
            "element": id,
            "enclosed": true,
            "area_mm2": b.area(),
            "bounded_by": b.bounding,
        }),
        RoomResult::NotEnclosed => json!({ "element": id, "enclosed": false }),
    }
}

/// Place a room at `point` (z ignored) on `level` (Revit `NewRoom(level,
/// UV)`): its boundary is found from the room-bounding walls, columns,
/// room separation lines… around the point and follows them. Upper limit:
/// `top_level` (+ `top_offset`), else `height` above the base (default
/// 3 m). A point in no enclosed region still makes the room, with the
/// warning `ferro.room.not_enclosed`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRoom {
    pub point: Point3,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub base_offset: Length,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Length,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub number: Option<String>,
}

impl Command for CreateRoom {
    const NAME: &'static str = "create_room";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let point = check_point(self.point)?;
        check_length("base_offset", self.base_offset.abs(), 0.0)?;
        let upper_limit = top_of(
            tx,
            self.top_level,
            self.top_offset,
            self.height,
            DEFAULT_ROOM_HEIGHT,
        )?;
        let number = match &self.number {
            Some(n) => n.clone(),
            None => {
                let count = tx.doc().by_category(Category::Rooms).count();
                (count + 1).to_string()
            }
        };
        let id = tx.create(
            Category::Rooms,
            Some(self.name.clone().unwrap_or_else(|| "Room".into())),
            self.level,
            ElementBody::Room(Room {
                point,
                base_offset: self.base_offset,
                upper_limit,
                number,
                geometry: Default::default(),
            }),
        )?;
        Ok(summary(tx, id))
    }
}

/// Change a room; omitted fields keep their value. Moving the point may
/// put the room in another region. Top arguments work as in `set_wall`.
/// The name changes with `set_name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetRoom {
    pub room: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub point: Option<Point3>,
    #[serde(default)]
    pub base_offset: Option<Length>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_level: Option<ElementId>,
    #[serde(default)]
    pub top_offset: Option<Length>,
    #[serde(default)]
    pub number: Option<String>,
}

impl Command for SetRoom {
    const NAME: &'static str = "set_room";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let point = self.point.map(check_point).transpose()?;
        if let Some(l) = self.top_level {
            check_level(tx, l)?;
        }
        if let Some(b) = self.base_offset {
            check_length("base_offset", b.abs(), 0.0)?;
        }
        let s = self.clone();
        tx.modify(self.room, |e| match &mut e.body {
            ElementBody::Room(r) => {
                r.point = point.unwrap_or(r.point);
                r.base_offset = s.base_offset.unwrap_or(r.base_offset);
                update_top(&mut r.upper_limit, s.top_level, s.top_offset, s.height);
                if let Some(n) = s.number {
                    r.number = n;
                }
                Ok(())
            }
            _ => Err(err("ferro.model.not_a_room", "element is not a room").on(e.id)),
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.room, l)?;
        }
        Ok(summary(tx, self.room))
    }
}

/// Draw room separation lines through `points` on `level` (z ignored;
/// Revit `NewRoomBoundaryLines`): one element per segment, like
/// `create_walls`; `closed` adds the closing line. They bound rooms like
/// walls. Returns {elements}.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRoomSeparationLines {
    pub points: Vec<Point3>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub level: Option<ElementId>,
}

impl Command for CreateRoomSeparationLines {
    const NAME: &'static str = "create_room_separation_lines";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let flat = |p: Point3| Point3::new(p.x, p.y, 0.0);
        let n = self.points.len();
        if n < 2 || (self.closed && n < 3) {
            return Err(err(
                "ferro.geom.degenerate",
                "room separation lines need 2 points (3 when closed)",
            ));
        }
        let mut pairs: Vec<(Point3, Point3)> =
            self.points.windows(2).map(|w| (w[0], w[1])).collect();
        if self.closed {
            pairs.push((self.points[n - 1], self.points[0]));
        }
        let curves = pairs
            .into_iter()
            .map(|(a, b)| Ok(Curve::Line(Line::from_points(flat(a), flat(b))?)))
            .collect::<Result<Vec<_>, CommandError>>()?;
        let mut ids = Vec::with_capacity(curves.len());
        for curve in curves {
            ids.push(tx.create(
                Category::RoomSeparationLines,
                None,
                self.level,
                ElementBody::RoomSeparationLine(RoomSeparationLine {
                    curve,
                    geometry: Default::default(),
                }),
            )?);
        }
        Ok(json!({ "elements": ids }))
    }
}
