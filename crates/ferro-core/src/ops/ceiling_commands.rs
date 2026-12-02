//! Ceiling commands (ADR 0015 §5): `create_ceiling_type`,
//! `set_ceiling_type`, `create_ceiling`, `set_ceiling`. Lengths in mm,
//! angles in radians; each `NAME` is also the MCP tool name.

use super::bim_commands::{check_unique_name, set_system_type, structure};
use super::commands::{Command, CommandOutput};
use super::roof_commands::{find_or_create, present};
use super::{CommandError, Transaction};
use crate::math::{Length, Point2};
use crate::model::bim::{CompoundLayer, CompoundStructure};
use crate::model::ceiling::DEFAULT_CEILING_THICKNESS;
use crate::model::{Category, Ceiling, CeilingType, Element, ElementBody, ElementId, Slope};
use serde::{Deserialize, Serialize};
use serde_json::json;

/// Name of the ceiling type created on demand when none is given.
pub const DEFAULT_CEILING_TYPE: &str = "Generic - 25mm";
/// Default height of a ceiling's underside above its level (mm).
pub const DEFAULT_CEILING_OFFSET: f64 = 2700.0;

fn err(code: &'static str, msg: impl Into<String>) -> CommandError {
    CommandError::new(code, msg)
}

fn is_ceiling_type(e: &Element) -> bool {
    matches!(e.body, ElementBody::CeilingType(_))
}

fn default_offset() -> Length {
    Length::from_mm(DEFAULT_CEILING_OFFSET)
}

/// Create a ceiling type: one layer of `thickness` (+ `material`) or
/// `layers` listed from top to bottom. Fails with
/// `ferro.model.duplicate_name`, `ferro.model.invalid_structure`,
/// `ferro.model.not_a_material`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateCeilingType {
    pub name: String,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub layers: Option<Vec<CompoundLayer>>,
}

impl Command for CreateCeilingType {
    const NAME: &'static str = "create_ceiling_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        check_unique_name(tx, &self.name, is_ceiling_type)?;
        let st = structure(tx, &self.layers, self.thickness, self.material)?;
        let id = tx.create(
            Category::Ceilings,
            Some(self.name.clone()),
            None,
            ElementBody::CeilingType(CeilingType { structure: st }),
        )?;
        Ok(json!({ "element": id }))
    }
}

/// Edit a ceiling type in place (ADR 0018), like `set_floor_type`: same id
/// and uid, every ceiling of the type regenerates. Layers top to bottom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetCeilingType {
    pub ceiling_type: ElementId,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub thickness: Option<Length>,
    #[serde(default)]
    pub material: Option<ElementId>,
    #[serde(default)]
    pub layers: Option<Vec<CompoundLayer>>,
}

impl Command for SetCeilingType {
    const NAME: &'static str = "set_ceiling_type";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        set_system_type(
            tx,
            self.ceiling_type,
            "ceiling type",
            is_ceiling_type,
            &self.name,
            self.thickness,
            self.material,
            &self.layers,
        )
    }
}

/// Create a ceiling from a plan outline (mm) with optional holes. Its
/// underside sits at level + `offset` (default 2700) and it extends up by
/// the type thickness; `slope` tilts it from one outline edge. Default
/// type "Generic - 25mm". Regeneration fails with
/// `ferro.ceiling.open_outline`, `ferro.ceiling.slope_edge`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreateCeiling {
    pub points: Vec<Point2>,
    #[serde(default)]
    pub holes: Vec<Vec<Point2>>,
    #[serde(default)]
    pub level: Option<ElementId>,
    #[serde(default = "default_offset")]
    pub offset: Length,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slope: Option<Slope>,
    #[serde(default)]
    pub ceiling_type: Option<ElementId>,
    #[serde(default)]
    pub name: Option<String>,
}

impl Command for CreateCeiling {
    const NAME: &'static str = "create_ceiling";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        if let Some(l) = self.level {
            if tx.element(l)?.as_level().is_none() {
                return Err(err("ferro.model.not_a_level", format!("{l} is not a level")).on(l));
            }
        }
        let type_id = find_or_create(
            tx,
            self.ceiling_type,
            "ceiling type",
            is_ceiling_type,
            DEFAULT_CEILING_TYPE,
            || {
                (
                    Category::Ceilings,
                    ElementBody::CeilingType(CeilingType {
                        structure: CompoundStructure::single(Length::from_mm(
                            DEFAULT_CEILING_THICKNESS,
                        )),
                    }),
                )
            },
        )?;
        let id = tx.create(
            Category::Ceilings,
            self.name.clone(),
            self.level,
            ElementBody::Ceiling(Ceiling {
                outer: self.points.clone(),
                holes: self.holes.clone(),
                offset: self.offset,
                slope: self.slope,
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

/// Change a ceiling's outline, holes, offset or slope (`null` makes it
/// flat); omitted fields keep their value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetCeiling {
    pub ceiling: ElementId,
    /// Move to this level (Revit Base Constraint / Level); offsets are kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<ElementId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub points: Option<Vec<Point2>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<Vec<Point2>>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offset: Option<Length>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub slope: Option<Option<Slope>>,
}

impl Command for SetCeiling {
    const NAME: &'static str = "set_ceiling";
    fn execute(&self, tx: &mut Transaction) -> Result<CommandOutput, CommandError> {
        tx.modify(self.ceiling, |e| match &mut e.body {
            ElementBody::Ceiling(c) => {
                if let Some(p) = &self.points {
                    c.outer = p.clone();
                }
                if let Some(h) = &self.holes {
                    c.holes = h.clone();
                }
                c.offset = self.offset.unwrap_or(c.offset);
                if let Some(s) = self.slope {
                    c.slope = s;
                }
                Ok(())
            }
            _ => Err(err("ferro.model.not_a_ceiling", "element is not a ceiling").on(e.id)),
        })?;
        if let Some(l) = self.level {
            tx.set_level(self.ceiling, l)?;
        }
        Ok(json!({ "element": self.ceiling }))
    }
}
