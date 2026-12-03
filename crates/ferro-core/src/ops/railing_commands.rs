//! Railing commands (ADR 0015 §5): `create_railing_type`,
//! `set_railing_type`, `create_railing`, `set_railing`. Lengths in mm; each `NAME` is also the
//! MCP tool name.

use super::commands::{Command, CommandOutput};
use super::stair_commands::{
    check_length, check_unique_type_name, find_or_create_type, instances_of_type, rename_type,
};
use super::{CommandError, Transaction};
use crate::geom::{Curve, Line};
use crate::math::{tol, Length, Point3};
use crate::model::railing::DEFAULT_RAILING_HEIGHT;
use crate::model::{Category, Element, ElementBody, ElementId, Railing, RailingSide, RailingType};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Name of the railing type created on demand when none is given.
pub const DEFAULT_RAILING_TYPE: &str = "Railing - 1000mm";

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn is_railing_type(e: &Element) -> bool {
    matches!(e.body, ElementBody::RailingType(_))
}

/// Create a railing type: height of the top rail, its diameter, baluster
/// size and spacing. Omitted values take the defaults (1000, 50, 20,
/// 120 mm).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRailingType {
    pub name: String,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_rail_diameter: Option<Length>,
    #[serde(default)]
    pub baluster_width: Option<Length>,
    #[serde(default)]
    pub baluster_spacing: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for CreateRailingType {
    const NAME: &'static str = "create_railing_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_unique_type_name(tx, &self.name, is_railing_type)?;
        let d = RailingType::default();
        let ty = RailingType {
            height: self
                .height
                .unwrap_or(Length::from_mm(DEFAULT_RAILING_HEIGHT)),
            top_rail_diameter: self.top_rail_diameter.unwrap_or(d.top_rail_diameter),
            baluster_width: self.baluster_width.unwrap_or(d.baluster_width),
            baluster_spacing: self.baluster_spacing.unwrap_or(d.baluster_spacing),
            material: self.material,
        };
        check_railing_type(tx, &ty)?;
        let id = tx.create(
            Category::Railings,
            Some(self.name.clone()),
            None,
            ElementBody::RailingType(ty),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// The value rules of a railing type, shared by `create_railing_type` and
/// `set_railing_type`: a top rail that fits under the height, balusters no
/// wider than their spacing, and a material id that is a material.
fn check_railing_type(tx: &Transaction, ty: &RailingType) -> Result<(), CommandError> {
    check_length(
        "top_rail_diameter",
        ty.top_rail_diameter,
        2.0 * tol::SHORT_CURVE_TOL,
    )?;
    check_length(
        "height",
        ty.height,
        ty.top_rail_diameter.mm() + tol::SHORT_CURVE_TOL,
    )?;
    check_length("baluster_width", ty.baluster_width, 0.0)?;
    check_length(
        "baluster_spacing",
        ty.baluster_spacing,
        ty.baluster_width.mm(),
    )?;
    if let Some(m) = ty.material {
        if !matches!(tx.element(m)?.body, ElementBody::Material(_)) {
            return Err(err(
                "ferro.model.not_a_material",
                format!("{m} is not a material"),
            )
            .on(m));
        }
    }
    Ok(())
}

/// Edit a railing type in place (ADR 0018): it keeps its id and uid, and
/// every railing of the type regenerates. Omitted fields keep their value.
/// Fails with `ferro.model.wrong_type`, `ferro.model.invalid_name`,
/// `ferro.model.duplicate_name` and the codes of [`CreateRailingType`].
/// Returns `{element, instances}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetRailingType {
    pub railing_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub height: Option<Length>,
    #[serde(default)]
    pub top_rail_diameter: Option<Length>,
    #[serde(default)]
    pub baluster_width: Option<Length>,
    #[serde(default)]
    pub baluster_spacing: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
}

impl Command for SetRailingType {
    const NAME: &'static str = "set_railing_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let id = self.railing_type;
        let ElementBody::RailingType(old) = &tx.element(id)?.body else {
            return Err(err(
                "ferro.model.wrong_type",
                format!("{id} is not a railing type"),
            )
            .on(id));
        };
        let mut ty = old.clone();
        let name = match &self.name {
            Some(n) => Some(rename_type(tx, id, n, is_railing_type)?),
            None => None,
        };
        ty.height = self.height.unwrap_or(ty.height);
        ty.top_rail_diameter = self.top_rail_diameter.unwrap_or(ty.top_rail_diameter);
        ty.baluster_width = self.baluster_width.unwrap_or(ty.baluster_width);
        ty.baluster_spacing = self.baluster_spacing.unwrap_or(ty.baluster_spacing);
        if self.material.is_some() {
            ty.material = self.material;
        }
        check_railing_type(tx, &ty).map_err(|e| e.on(id))?;
        tx.modify(id, |e| {
            if let Some(n) = name {
                e.name = Some(n);
            }
            e.body = ElementBody::RailingType(ty);
            Ok(())
        })?;
        Ok(json!({ "element": id, "instances": instances_of_type(tx, id) }))
    }
}

/// A rail of straight segments through `points` (z kept: relative to the
/// level); `closed` adds the closing segment. Fails with
/// `ferro.railing.too_short` (fewer than 2 points) or
/// `ferro.geom.short_curve` (a segment under 0.5 mm).
fn path_of(points: &[Point3], closed: bool) -> Result<Vec<Curve>, CommandError> {
    if points.len() < 2 || (closed && points.len() < 3) {
        return Err(err(
            "ferro.railing.too_short",
            "a railing path needs 2 points (3 when closed)",
        ));
    }
    let mut out = Vec::with_capacity(points.len());
    for w in points.windows(2) {
        out.push(Curve::Line(Line::from_points(w[0], w[1])?));
    }
    if closed {
        let (a, b) = (points[points.len() - 1], points[0]);
        out.push(Curve::Line(Line::from_points(a, b)?));
    }
    Ok(out)
}

/// The host of a hosted railing must be a stair or a floor.
fn check_host(tx: &Transaction, host: ElementId) -> Result<Option<ElementId>, CommandError> {
    let h = tx.element(host)?;
    match h.body {
        ElementBody::Stair(_) | ElementBody::Floor(_) => Ok(h.level_id),
        _ => Err(err(
            "ferro.railing.no_host",
            format!(
                "{} cannot host a railing (stairs and floors can)",
                h.label()
            ),
        )
        .on(host)),
    }
}

/// Create a railing (Revit `Railing.Create`): along `points` (z relative
/// to the level; `closed` closes the loop), or on a `host` (a stair: along
/// its runs and landings; a floor: around its edge) on its `side`, `offset`
/// in from the host's edge (default 50 mm). A hosted railing follows its
/// host on every change and is deleted with it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRailing {
    #[serde(default)]
    pub points: Vec<Point3>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub host: Option<ElementId>,
    #[serde(default)]
    pub side: RailingSide,
    #[serde(default)]
    pub offset: Option<Length>,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub railing_type: Option<ElementId>,
    #[serde(default)]
    pub name: Option<String>,
}

/// Default distance of a hosted railing from its host's edge (mm).
pub const DEFAULT_RAILING_OFFSET: f64 = 50.0;

impl Command for CreateRailing {
    const NAME: &'static str = "create_railing";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let offset = self
            .offset
            .unwrap_or(Length::from_mm(DEFAULT_RAILING_OFFSET));
        check_length("offset", offset.abs(), 0.0)?;
        let (path, level) = match (self.host, self.points.is_empty()) {
            (Some(_), false) => {
                return Err(err(
                    "ferro.model.invalid_location",
                    "give points or a host, not both",
                ))
            }
            (Some(h), true) => (Vec::new(), check_host(tx, h)?),
            (None, _) => (path_of(&self.points, self.closed)?, self.level),
        };
        let type_id = find_or_create_type(
            tx,
            self.railing_type,
            is_railing_type,
            "railing type",
            Category::Railings,
            DEFAULT_RAILING_TYPE,
            || ElementBody::RailingType(RailingType::default()),
        )?;
        let id = tx.create(
            Category::Railings,
            self.name.clone(),
            level,
            ElementBody::Railing(Railing {
                rail: path,
                side: self.side,
                offset,
                geometry: Default::default(),
            }),
        )?;
        let host = self.host;
        tx.modify(id, |e| {
            e.type_id = Some(type_id);
            e.host_id = host;
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

/// Change a railing; omitted fields keep their value. `points` gives it its
/// own rail (and detaches it from a host); `host` puts it on a stair or
/// floor (its own rail is cleared). `side` and `offset` place a hosted
/// railing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetRailing {
    pub railing: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub points: Option<Vec<Point3>>,
    #[serde(default)]
    pub closed: bool,
    #[serde(default)]
    pub host: Option<ElementId>,
    #[serde(default)]
    pub side: Option<RailingSide>,
    #[serde(default)]
    pub offset: Option<Length>,
}

impl Command for SetRailing {
    const NAME: &'static str = "set_railing";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        if !matches!(tx.element(self.railing)?.body, ElementBody::Railing(_)) {
            return Err(
                err("ferro.model.not_a_railing", "element is not a railing").on(self.railing)
            );
        }
        if let Some(o) = self.offset {
            check_length("offset", o.abs(), 0.0)?;
        }
        let path = match (&self.points, self.host) {
            (Some(_), Some(_)) => {
                return Err(err(
                    "ferro.model.invalid_location",
                    "give points or a host, not both",
                ))
            }
            (Some(p), None) => Some(path_of(p, self.closed)?),
            _ => None,
        };
        let host_level = match self.host {
            Some(h) if h == self.railing => {
                return Err(err("ferro.railing.no_host", "a railing cannot host itself").on(h))
            }
            Some(h) => Some(check_host(tx, h)?),
            None => None,
        };
        let s = self.clone();
        tx.modify(self.railing, |e| {
            if let ElementBody::Railing(r) = &mut e.body {
                if let Some(p) = path {
                    r.rail = p;
                    e.host_id = None;
                }
                if let (Some(h), Some(level)) = (s.host, host_level) {
                    r.rail.clear();
                    e.host_id = Some(h);
                    e.level_id = level;
                }
                r.side = s.side.unwrap_or(r.side);
                r.offset = s.offset.unwrap_or(r.offset);
            }
            Ok(())
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.railing, l)?;
        }
        Ok(json!({ "element": self.railing }))
    }
}
