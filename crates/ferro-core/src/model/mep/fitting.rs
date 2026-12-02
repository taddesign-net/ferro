//! Connectors on families (ADR 0019 §4, an amendment of ADR 0013 §2): the
//! `mep` block of a family definition, its validation
//! (`ferro.family.mep_invalid`), connectors of placed instances, and the
//! built-in fitting families compiled into core.

use super::connector::{Connector, ConnectorDomain, ConnectorShape, FlowDirection};
use super::system::SystemClassification;
use crate::math::{Point3, UnitVec3, Vec3};
use crate::model::family::{self, Axis, Expr, FamilyDefinition, FamilyError, FamilyPackage};
use crate::model::{Category, Document, Element};
use serde::{Deserialize, Serialize};

/// Failure code of the connector and part type rules of §4.
pub const MEP_INVALID: &str = "ferro.family.mep_invalid";

/// Kind of fitting (Revit `PartType`). Stable strings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FittingPartType {
    Elbow,
    Tee,
    Wye,
    Cross,
    Transition,
    Union,
    Cap,
    Tap,
    Offset,
    Multiport,
}

impl FittingPartType {
    /// Stable snake_case name.
    pub fn name(self) -> &'static str {
        match self {
            FittingPartType::Elbow => "elbow",
            FittingPartType::Tee => "tee",
            FittingPartType::Wye => "wye",
            FittingPartType::Cross => "cross",
            FittingPartType::Transition => "transition",
            FittingPartType::Union => "union",
            FittingPartType::Cap => "cap",
            FittingPartType::Tap => "tap",
            FittingPartType::Offset => "offset",
            FittingPartType::Multiport => "multiport",
        }
    }

    /// `true` when `n` connectors fit the part type (ADR 0019 §4).
    pub fn connector_count_ok(self, n: usize) -> bool {
        match self {
            FittingPartType::Elbow
            | FittingPartType::Transition
            | FittingPartType::Union
            | FittingPartType::Offset => n == 2,
            FittingPartType::Tee | FittingPartType::Wye | FittingPartType::Tap => n == 3,
            FittingPartType::Cross => n == 4,
            FittingPartType::Cap => n == 1,
            FittingPartType::Multiport => n >= 2,
        }
    }
}

/// Section kind of a family connector; its size comes from parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectorShapeKind {
    Round,
    Rectangular,
    Oval,
    None,
}

/// Family parameters that hold a connector's size (Revit linked
/// parameters), by parameter name.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct ConnectorSize {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<String>,
}

/// Direction of a family connector: an axis (`+x`, `-y`, `z`…) or an
/// angle from `+x` in a plane (`{in_plane: "xy", angle: "Angle"}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ConnectorDirection {
    InPlane { in_plane: String, angle: Expr },
    Axis(String),
}

/// A connector of a family definition (family coordinates).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FamilyConnector {
    pub name: String,
    pub domain: ConnectorDomain,
    pub shape: ConnectorShapeKind,
    /// Each coordinate a plane name or a value (mm).
    pub origin: [Expr; 3],
    pub direction: ConnectorDirection,
    #[serde(default)]
    pub size: ConnectorSize,
    #[serde(default)]
    pub flow: FlowDirection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub classification: Option<SystemClassification>,
}

/// The `mep` block of a family definition (ADR 0019 §4).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct FamilyMep {
    /// Required for the four fitting categories, absent otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub part_type: Option<FittingPartType>,
    /// Fittings: the angle parameter (absent = fixed 90°).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle: Option<String>,
    #[serde(default)]
    pub connectors: Vec<FamilyConnector>,
}

/// `true` for the four fitting categories.
pub fn is_fitting_category(c: Category) -> bool {
    matches!(
        c,
        Category::PipeFittings
            | Category::DuctFittings
            | Category::CableTrayFittings
            | Category::ConduitFittings
    )
}

/// `true` for the loadable categories of ADR 0019 §2 (fittings,
/// accessories, terminals, sprinklers).
pub fn is_mep_loadable(c: Category) -> bool {
    is_fitting_category(c)
        || matches!(
            c,
            Category::PipeAccessories
                | Category::DuctAccessories
                | Category::AirTerminals
                | Category::Sprinklers
        )
}

fn invalid(m: String) -> FamilyError {
    FamilyError::new(MEP_INVALID, m)
}

fn axis_dir(s: &str) -> Option<Vec3> {
    let (sign, a) = match s.trim().strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, s.trim().trim_start_matches('+')),
    };
    let v = match a {
        "x" => Vec3::X,
        "y" => Vec3::Y,
        "z" => Vec3::Z,
        _ => return None,
    };
    Some(v * sign)
}

fn plane_axes(p: &str) -> Option<(Vec3, Vec3)> {
    match p {
        "xy" => Some((Vec3::X, Vec3::Y)),
        "xz" => Some((Vec3::X, Vec3::Z)),
        "yz" => Some((Vec3::Y, Vec3::Z)),
        _ => None,
    }
}

/// Check a definition's `mep` block (ADR 0019 §4): MEP categories only;
/// `part_type` present exactly for fitting categories, with its connector
/// count; unique connector names; directions that parse; size parameters
/// that exist, one per section side; an angle parameter that exists. A
/// fitting category without a block also fails.
///
/// # Errors
/// `ferro.family.mep_invalid`.
pub fn validate_mep(def: &FamilyDefinition) -> Result<(), FamilyError> {
    let Some(m) = &def.mep else {
        if is_fitting_category(def.category) {
            return Err(invalid(format!(
                "{}: a {} family needs an mep block with a part type",
                def.name, def.category
            )));
        }
        return Ok(());
    };
    if !is_mep_loadable(def.category) && !super::is_connector_category(def.category) {
        return Err(invalid(format!(
            "{}: a {} family cannot have connectors",
            def.name, def.category
        )));
    }
    match (is_fitting_category(def.category), m.part_type) {
        (true, None) => {
            return Err(invalid(format!(
                "{}: a fitting needs a part type",
                def.name
            )));
        }
        (false, Some(p)) => {
            return Err(invalid(format!(
                "{}: only fittings have a part type, not {}",
                def.name,
                p.name()
            )));
        }
        (true, Some(p)) if !p.connector_count_ok(m.connectors.len()) => {
            return Err(invalid(format!(
                "{}: a {} cannot have {} connectors",
                def.name,
                p.name(),
                m.connectors.len()
            )));
        }
        _ => {}
    }
    let mut names = std::collections::BTreeSet::new();
    for c in &m.connectors {
        if c.name.trim().is_empty() || !names.insert(c.name.as_str()) {
            return Err(invalid(format!(
                "{}: connector name {:?} is empty or repeated",
                def.name, c.name
            )));
        }
        match &c.direction {
            ConnectorDirection::Axis(a) if axis_dir(a).is_none() => {
                return Err(invalid(format!(
                    "{}: connector {} has direction {a:?}; use ±x, ±y or ±z",
                    def.name, c.name
                )));
            }
            ConnectorDirection::InPlane { in_plane, .. } if plane_axes(in_plane).is_none() => {
                return Err(invalid(format!(
                    "{}: connector {} turns in plane {in_plane:?}; use xy, xz or yz",
                    def.name, c.name
                )));
            }
            _ => {}
        }
        let need: &[(&str, &Option<String>)] = match c.shape {
            ConnectorShapeKind::Round => &[("diameter", &c.size.diameter)],
            ConnectorShapeKind::Rectangular | ConnectorShapeKind::Oval => {
                &[("width", &c.size.width), ("height", &c.size.height)]
            }
            ConnectorShapeKind::None => &[],
        };
        for (what, p) in need {
            let Some(p) = p else {
                return Err(invalid(format!(
                    "{}: connector {} needs a {what} parameter",
                    def.name, c.name
                )));
            };
            if def.parameter(p).is_none() {
                return Err(invalid(format!(
                    "{}: connector {} reads {p:?}, which is not a parameter",
                    def.name, c.name
                )));
            }
        }
    }
    if let Some(a) = &m.angle {
        if def.parameter(a).is_none() {
            return Err(invalid(format!(
                "{}: the angle parameter {a:?} does not exist",
                def.name
            )));
        }
    }
    Ok(())
}

/// The local frame of one family connector: origin, direction and, for
/// rectangular and oval sections, the height axis (family Z, or family Y
/// for a vertical connector).
fn local_connector(
    c: &FamilyConnector,
    def: &FamilyDefinition,
    values: &std::collections::BTreeMap<String, family::Evaluated>,
    planes: &std::collections::BTreeMap<String, (Axis, f64)>,
) -> Result<(Point3, Vec3, Option<Vec3>, ConnectorShape), FamilyError> {
    let o = Point3::new(
        family::coord_value(&c.origin[0], Axis::X, planes, values)?,
        family::coord_value(&c.origin[1], Axis::Y, planes, values)?,
        family::coord_value(&c.origin[2], Axis::Z, planes, values)?,
    );
    let d = match &c.direction {
        ConnectorDirection::Axis(a) => axis_dir(a),
        ConnectorDirection::InPlane { in_plane, angle } => {
            let a = family::angle_value(angle, values)?;
            plane_axes(in_plane).map(|(u, v)| u * a.cos() + v * a.sin())
        }
    }
    .ok_or_else(|| {
        invalid(format!(
            "{}: connector {} has no direction",
            def.name, c.name
        ))
    })?;
    let size = |p: &Option<String>| -> f64 {
        p.as_ref()
            .and_then(|n| values.get(n))
            .and_then(|v| v.mm())
            .unwrap_or(0.0)
    };
    let shape = match c.shape {
        ConnectorShapeKind::Round => ConnectorShape::Round {
            diameter: size(&c.size.diameter),
        },
        ConnectorShapeKind::Rectangular => ConnectorShape::Rectangular {
            width: size(&c.size.width),
            height: size(&c.size.height),
        },
        ConnectorShapeKind::Oval => ConnectorShape::Oval {
            width: size(&c.size.width),
            height: size(&c.size.height),
        },
        ConnectorShapeKind::None => ConnectorShape::None,
    };
    let up = match c.shape {
        ConnectorShapeKind::Rectangular | ConnectorShapeKind::Oval => {
            Some(if d.is_parallel(Vec3::Z) {
                Vec3::Y
            } else {
                Vec3::Z
            })
        }
        _ => None,
    };
    Ok((o, d, up, shape))
}

/// The connectors of a family instance (ADR 0019 §4): the definition's
/// `mep` connectors at the instance's values, placed by its transform.
/// Empty when the element is not an instance of a family with connectors
/// or does not regenerate.
pub fn instance_connectors(doc: &Document, e: &Element) -> Vec<Connector> {
    let Some(fi) = e.as_family_instance() else {
        return Vec::new();
    };
    let Some(def) = crate::model::family_type::definition_of(doc, e) else {
        return Vec::new();
    };
    let Some(m) = &def.mep else {
        return Vec::new();
    };
    let Some(values) = crate::model::family_type::evaluated(doc, e) else {
        return Vec::new();
    };
    let Ok(planes) = family::place_planes(def, &values) else {
        return Vec::new();
    };
    let host = |id| doc.get(id).and_then(|h| h.geometry().cloned());
    let (Some(place), _) = crate::model::family_instance::resolve_placement(doc, e, fi, def, &host)
    else {
        return Vec::new();
    };
    let t = place.transform;
    m.connectors
        .iter()
        .enumerate()
        .filter_map(|(i, c)| {
            let (o, d, up, shape) = local_connector(c, def, &values, &planes).ok()?;
            Some(Connector {
                index: i as u32,
                name: Some(c.name.clone()),
                domain: c.domain,
                shape,
                origin: t.apply(o),
                direction: t.apply_vec(d).normalize()?,
                up: up.and_then(|u| t.apply_vec(u).normalize()),
                flow: c.flow,
                classification: c.classification,
            })
        })
        .collect()
}

/// The part type of an instance's family, if it is a fitting.
pub fn part_type_of(doc: &Document, e: &Element) -> Option<FittingPartType> {
    e.as_family_instance()?;
    crate::model::family_type::definition_of(doc, e)?
        .mep
        .as_ref()?
        .part_type
}

/// Local connectors of a definition at default values (family frame):
/// `(origin, direction)` per connector. Used to orient fittings.
pub fn local_directions(
    def: &FamilyDefinition,
    inputs: &family::FamilyInputs,
) -> Option<Vec<(Point3, UnitVec3)>> {
    let m = def.mep.as_ref()?;
    let values = family::evaluate_parameters(def, inputs).ok()?;
    let planes = family::place_planes(def, &values).ok()?;
    m.connectors
        .iter()
        .map(|c| {
            let (o, d, _, _) = local_connector(c, def, &values, &planes).ok()?;
            Some((o, d.normalize()?))
        })
        .collect()
}

macro_rules! builtin_fittings {
    ($($domain:literal / $part:literal),* $(,)?) => {
        /// Built-in fitting families (ADR 0019 §4), the same files as
        /// `library/standard/mep/<domain>/<part>.ffa`: `(domain, part type,
        /// file text)`.
        pub const BUILTIN_FITTINGS: &[(&str, &str, &str)] = &[
            $(($domain, $part, include_str!(concat!(
                "../../../../../library/standard/mep/", $domain, "/", $part, ".ffa"
            ))),)*
        ];
    };
}

builtin_fittings!(
    "pipe" / "elbow",
    "pipe" / "tee",
    "pipe" / "cross",
    "pipe" / "transition",
    "pipe" / "union",
    "pipe" / "cap",
    "round_duct" / "elbow",
    "round_duct" / "tee",
    "round_duct" / "cross",
    "round_duct" / "transition",
    "round_duct" / "union",
    "round_duct" / "cap",
    "rectangular_duct" / "elbow",
    "rectangular_duct" / "tee",
    "rectangular_duct" / "cross",
    "rectangular_duct" / "transition",
    "rectangular_duct" / "union",
    "rectangular_duct" / "cap",
    "cable_tray" / "elbow",
    "cable_tray" / "tee",
    "cable_tray" / "cross",
    "cable_tray" / "transition",
    "cable_tray" / "union",
    "cable_tray" / "cap",
    "conduit" / "elbow",
    "conduit" / "tee",
    "conduit" / "cross",
    "conduit" / "transition",
    "conduit" / "union",
    "conduit" / "cap",
);

/// The built-in fitting set of a curve category and type shape: `pipe`,
/// `round_duct`, `rectangular_duct`, `cable_tray` or `conduit`.
pub fn builtin_set(curve_category: Category, shape: super::curve::MepShape) -> &'static str {
    use super::curve::MepShape;
    match curve_category {
        Category::DuctCurves | Category::FlexDuctCurves => match shape {
            MepShape::Round => "round_duct",
            _ => "rectangular_duct",
        },
        Category::CableTrays => "cable_tray",
        Category::Conduits => "conduit",
        _ => "pipe",
    }
}

/// A built-in fitting family by set and part type; `None` only if the
/// compiled-in text is broken (a test guards it).
pub fn builtin_fitting(set: &str, part: FittingPartType) -> Option<FamilyPackage> {
    BUILTIN_FITTINGS
        .iter()
        .find(|(d, p, _)| *d == set && *p == part.name())
        .and_then(|(_, _, text)| family::builtin(text))
}
