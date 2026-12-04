//! Roof commands (ADR 0015 §5): `create_roof_type`, `set_roof_type`,
//! `create_roof`, `set_roof`. Lengths in mm, angles in radians; each
//! `NAME` is also the MCP tool name. Inputs are explicit (level, offsets);
//! nothing is inferred here.

use super::bim_commands::{check_unique_name, set_system_type, structure};
use super::commands::{Command, CommandOutput};
use super::{CommandError, Transaction};
use crate::math::{Angle, Length, Point2, Point3};
use crate::model::bim::{CompoundLayer, CompoundStructure};
use crate::model::roof::{RoofEdge, RoofShape, RoofType, DEFAULT_ROOF_THICKNESS};
use crate::model::{Category, Element, ElementBody, ElementId, Roof};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::json;

/// Name of the roof type created on demand when none is given.
pub const DEFAULT_ROOF_TYPE: &str = "Generic - 300mm";
/// Default slope of slope-defining roof edges: 30° in radians.
pub const DEFAULT_ROOF_SLOPE: f64 = std::f64::consts::PI / 6.0;

/// Reads a present field as `Some`, so `null` becomes `Some(None)` and a
/// missing field (`#[serde(default)]`) stays `None`.
pub(super) fn present<'de, D, T>(d: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(d).map(Some)
}

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

/// A type of the kind `is_kind`: `requested` when given (checked), else
/// the one named `default_name`, created with `thickness` when missing.
pub(super) fn find_or_create(
    tx: &mut Transaction,
    requested: Option<ElementId>,
    what: &str,
    is_kind: fn(&Element) -> bool,
    default_name: &str,
    make: impl FnOnce() -> (Category, ElementBody),
) -> Result<ElementId, CommandError> {
    if let Some(t) = requested {
        if !is_kind(tx.element(t)?) {
            return Err(err("ferro.model.wrong_type", format!("{t} is not a {what}")).on(t));
        }
        return Ok(t);
    }
    if let Some(e) = tx
        .doc()
        .elements()
        .find(|e| is_kind(e) && e.name.as_deref() == Some(default_name))
    {
        return Ok(e.id);
    }
    let (cat, body) = make();
    tx.create(cat, Some(default_name.into()), None, body)
}

fn is_roof_type(e: &Element) -> bool {
    matches!(e.body, ElementBody::RoofType(_))
}

/// Per-edge settings as given to `create_roof` / `set_roof`: omitted
/// fields take the command's `slope` and `overhang`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RoofEdgeArgs {
    #[serde(default = "yes")]
    pub defines_slope: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<Angle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overhang: Option<Length>,
}

fn yes() -> bool {
    true
}

fn edges_from(
    args: &Option<Vec<RoofEdgeArgs>>,
    n: usize,
    slope: Angle,
    overhang: Length,
) -> Result<Vec<RoofEdge>, CommandError> {
    match args {
        None => Ok(vec![
            RoofEdge {
                defines_slope: true,
                slope,
                overhang,
            };
            n
        ]),
        Some(a) if a.len() != n => Err(err(
            "ferro.roof.open_footprint",
            format!("{} edge settings for {n} footprint edges", a.len()),
        )),
        Some(a) => Ok(a
            .iter()
            .map(|e| RoofEdge {
                defines_slope: e.defines_slope,
                slope: e.slope.unwrap_or(slope),
                overhang: e.overhang.unwrap_or(overhang),
            })
            .collect()),
    }
}

/// Create a roof type: one layer of `thickness` (+ `material`) or `layers`
/// listed from top to bottom. Fails with `ferro.model.duplicate_name`,
/// `ferro.model.invalid_structure`, `ferro.model.not_a_material`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRoofType {
    pub name: String,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub layers: Option<Vec<CompoundLayer>>,
}

impl Command for CreateRoofType {
    const NAME: &'static str = "create_roof_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_unique_name(tx, &self.name, is_roof_type)?;
        let st = structure(tx, &self.layers, self.thickness, self.material)?;
        let id = tx.create(
            Category::Roofs,
            Some(self.name.clone()),
            None,
            ElementBody::RoofType(RoofType { structure: st }),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Edit a roof type in place (ADR 0018), like `set_floor_type`: same id and
/// uid, every roof of the type regenerates. Layers top to bottom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetRoofType {
    pub roof_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub layers: Option<Vec<CompoundLayer>>,
}

impl Command for SetRoofType {
    const NAME: &'static str = "set_roof_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        set_system_type(
            tx,
            self.roof_type,
            "roof type",
            is_roof_type,
            &self.name,
            self.thickness,
            self.material,
            &self.layers,
        )
    }
}

/// Create a roof (ADR 0015 §5). Give `points` for a roof by footprint
/// (plan outline; each edge defines a slope unless `edges` says otherwise:
/// all edges sloped = hip, two opposite = gable) or `profile` with
/// `extrusion_start` / `extrusion_end` for a roof by extrusion. The roof base is level elevation +
/// `base_offset`. Defaults: slope 30°, overhang 0, type
/// "Generic - 300mm". Regeneration fails with `ferro.roof.*` codes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateRoof {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<Point2>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<Vec<RoofEdgeArgs>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<Angle>,
    #[serde(default)]
    pub overhang: Length,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_off: Option<Length>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Vec<Point3>>,
    #[serde(default)]
    pub extrusion_start: Length,
    #[serde(default)]
    pub extrusion_end: Length,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default)]
    pub base_offset: Length,
    #[serde(default)]
    pub roof_type: Option<ElementId>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateRoof {
    const NAME: &'static str = "create_roof";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        let slope = self.slope.unwrap_or(Angle::from_rad(DEFAULT_ROOF_SLOPE));
        let shape = match (&self.points, &self.profile) {
            (Some(pts), None) => RoofShape::Footprint {
                points: pts.clone(),
                edges: edges_from(&self.edges, pts.len(), slope, self.overhang)?,
                cut_off: self.cut_off,
            },
            (None, Some(profile)) => RoofShape::Extrusion {
                profile: profile.clone(),
                start: self.extrusion_start,
                end: self.extrusion_end,
            },
            _ => {
                return Err(err(
                    "ferro.geom.degenerate",
                    "give either points (roof by footprint) or profile (roof by extrusion)",
                ))
            }
        };
        if let Some(l) = self.level {
            if tx.element(l)?.as_level().is_none() {
                return Err(err("ferro.model.not_a_level", format!("{l} is not a level")).on(l));
            }
        }
        let type_id = find_or_create(
            tx,
            self.roof_type,
            "roof type",
            is_roof_type,
            DEFAULT_ROOF_TYPE,
            || {
                (
                    Category::Roofs,
                    ElementBody::RoofType(RoofType {
                        structure: CompoundStructure::single(Length::from_mm(
                            DEFAULT_ROOF_THICKNESS,
                        )),
                    }),
                )
            },
        )?;
        let id = tx.create(
            Category::Roofs,
            self.name.clone(),
            self.level,
            ElementBody::Roof(Roof {
                shape,
                base_offset: self.base_offset,
                geometry: Default::default(),
            }),
        )?;
        tx.modify(id, |e| {
            e.type_id = Some(type_id);
            Ok(())
        })?;
        Ok(json!({ "element": id }))
    }
}

/// Change a roof; omitted fields keep their value. `points` replaces the
/// footprint (and makes the roof a footprint roof; its edges are kept when
/// the count matches, else every edge defines a slope); `edges` replaces
/// the edge settings; `slope` sets every slope-defining edge, `overhang`
/// every edge; `cut_off: null` removes the cut-off. `profile`,
/// `extrusion_start`, `extrusion_end` edit (or switch to) a roof by
/// extrusion.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetRoof {
    pub roof: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<Point2>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edges: Option<Vec<RoofEdgeArgs>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<Angle>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overhang: Option<Length>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub cut_off: Option<Option<Length>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<Vec<Point3>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion_start: Option<Length>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub extrusion_end: Option<Length>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_offset: Option<Length>,
}

impl SetRoof {
    fn apply(&self, r: &mut Roof) -> Result<(), CommandError> {
        if self.points.is_some() && self.profile.is_some() {
            return Err(err(
                "ferro.geom.degenerate",
                "give either points (roof by footprint) or profile (roof by extrusion)",
            ));
        }
        if let Some(p) = &self.profile {
            let (s0, e0) = match &r.shape {
                RoofShape::Extrusion { start, end, .. } => (*start, *end),
                RoofShape::Footprint { .. } => (Length::ZERO, Length::ZERO),
            };
            r.shape = RoofShape::Extrusion {
                profile: p.clone(),
                start: s0,
                end: e0,
            };
        }
        if let Some(pts) = &self.points {
            let (old_edges, old_cut) = match &r.shape {
                RoofShape::Footprint { edges, cut_off, .. } => (edges.clone(), *cut_off),
                RoofShape::Extrusion { .. } => (Vec::new(), None),
            };
            let first = old_edges.first().copied();
            let edges = if old_edges.len() == pts.len() {
                old_edges
            } else {
                vec![
                    RoofEdge {
                        defines_slope: true,
                        slope: first
                            .map(|e| e.slope)
                            .unwrap_or(Angle::from_rad(DEFAULT_ROOF_SLOPE)),
                        overhang: first.map(|e| e.overhang).unwrap_or(Length::ZERO),
                    };
                    pts.len()
                ]
            };
            r.shape = RoofShape::Footprint {
                points: pts.clone(),
                edges,
                cut_off: old_cut,
            };
        }
        match &mut r.shape {
            RoofShape::Footprint {
                points,
                edges,
                cut_off,
            } => {
                if self.profile.is_none()
                    && (self.extrusion_start.is_some() || self.extrusion_end.is_some())
                {
                    return Err(err(
                        "ferro.geom.degenerate",
                        "extrusion_start and extrusion_end apply to a roof by extrusion",
                    ));
                }
                if let Some(a) = &self.edges {
                    let first = edges.first().copied();
                    let slope = first
                        .map(|e| e.slope)
                        .unwrap_or(Angle::from_rad(DEFAULT_ROOF_SLOPE));
                    let overhang = first.map(|e| e.overhang).unwrap_or(Length::ZERO);
                    *edges = edges_from(&Some(a.clone()), points.len(), slope, overhang)?;
                }
                if let Some(s) = self.slope {
                    edges
                        .iter_mut()
                        .filter(|e| e.defines_slope)
                        .for_each(|e| e.slope = s);
                }
                if let Some(o) = self.overhang {
                    edges.iter_mut().for_each(|e| e.overhang = o);
                }
                if let Some(c) = self.cut_off {
                    *cut_off = c;
                }
            }
            RoofShape::Extrusion { start, end, .. } => {
                if self.edges.is_some()
                    || self.slope.is_some()
                    || self.overhang.is_some()
                    || self.cut_off.is_some()
                {
                    return Err(err(
                        "ferro.geom.degenerate",
                        "edges, slope, overhang and cut_off apply to a roof by footprint",
                    ));
                }
                *start = self.extrusion_start.unwrap_or(*start);
                *end = self.extrusion_end.unwrap_or(*end);
            }
        }
        if let Some(b) = self.base_offset {
            r.base_offset = b;
        }
        Ok(())
    }
}

impl Command for SetRoof {
    const NAME: &'static str = "set_roof";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        tx.modify(self.roof, |e| match &mut e.body {
            ElementBody::Roof(r) => self.apply(r).map_err(|x| x.on(e.id)),
            _ => Err(err("ferro.model.not_a_roof", "element is not a roof").on(e.id)),
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.roof, l)?;
        }
        Ok(json!({ "element": self.roof }))
    }
}
