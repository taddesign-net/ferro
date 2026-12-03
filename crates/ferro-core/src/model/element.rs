use super::bim::{Floor, FloorType, Material, Opening, Wall, WallType};
use super::{Category, ElementId, ParamValue, Uid};
use crate::math::{BoundingBox3, Length, Point3};
use crate::topo::Body;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A named elevation (D-16). `is_building_storey` marks real storeys
/// (`IfcBuildingStorey`), as in Q-E2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Level {
    pub elevation: Length,
    pub is_building_storey: bool,
}

/// Free-form geometry edited directly (D-12, D-38). Geometry is stored in
/// model coordinates (relative to the Internal Origin).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Form {
    /// The body as drawn: the source that commands edit.
    pub body: Body,
    /// Derived (regenerated, M5-5.3): `body` less the cutters of the `cut`
    /// relationship rows whose target is this element (`model::cut`);
    /// `None` when no cut applies. [`Element::geometry`] returns it when
    /// present. Omitted from files when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cut_body: Option<Body>,
}

impl Form {
    /// A Form with this body and no cut.
    pub fn new(body: Body) -> Form {
        Form {
            body,
            cut_body: None,
        }
    }
}

/// Where an element's geometry comes from (ADR 0004 §1). The geometric
/// variants of [`ElementBody`] are the source: `Wall`, `Floor` and `Opening`
/// carry the parameters their geometry is generated from; `Form` is geometry
/// edited directly, whatever the element's category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeometrySource {
    Parametric,
    Direct,
}

/// Category-specific data of an element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ElementBody {
    Level(Level),
    Form(Form),
    /// Boxed: a material with assets is much larger than other bodies.
    Material(Box<Material>),
    WallType(WallType),
    FloorType(FloorType),
    Wall(Wall),
    Floor(Floor),
    Opening(Opening),
    /// A construction stage (category `Phases`, ADR 0006).
    Phase(super::phase::Phase),
    /// A view: camera, cut, style, hidden elements, phase (category
    /// `Views`, D-33).
    View(super::view::View),
    /// An option set (category `DesignOptions`, ADR 0006).
    OptionSet(super::design_option::OptionSet),
    /// A design option: a layer of changes over the shared model (category
    /// `DesignOptions`, hosted by its option set; ADR 0006).
    DesignOption(super::design_option::DesignOption),
    /// A loaded family: its definition and type catalog (ADR 0013).
    /// Boxed: a definition is much larger than other bodies.
    Family(Box<super::family::Family>),
    /// A type of a loaded family (Revit `FamilySymbol`).
    FamilyType(super::family_type::FamilyType),
    /// A placed family type (Revit `FamilyInstance`).
    FamilyInstance(super::family_instance::FamilyInstance),
    /// A column type: profile and material (ADR 0015 §5).
    ColumnType(super::column::ColumnType),
    /// An architectural or structural column (ADR 0015 §5).
    Column(super::column::Column),
    /// A beam type: profile and material (ADR 0015 §5).
    BeamType(super::beam::BeamType),
    /// A beam along a 3D line or arc (ADR 0015 §5).
    Beam(super::beam::Beam),
    /// A grid datum (ADR 0015 §5).
    Grid(super::grid::Grid),
    /// A reference plane datum (ADR 0015 §5).
    ReferencePlane(super::reference_plane::ReferencePlane),
    /// A work plane (category `WorkPlanes`, ADR 0037).
    WorkPlane(super::work_plane::WorkPlane),
    /// An infinite alignment line (category `ReferencePlanes`, ADR 0003 §1).
    ReferenceLine(super::reference_line::ReferenceLine),
    /// An alignment point (category `ReferencePlanes`, ADR 0003 §1).
    ReferencePoint(super::reference_line::ReferencePoint),
    /// A roof by footprint or extrusion (category `Roofs`, ADR 0015 §5).
    Roof(super::roof::Roof),
    /// A roof type (category `Roofs`).
    RoofType(super::roof::RoofType),
    /// A ceiling (category `Ceilings`, ADR 0015 §5).
    Ceiling(super::ceiling::Ceiling),
    /// A ceiling type (category `Ceilings`).
    CeilingType(super::ceiling::CeilingType),
    /// A stair by component (category `Stairs`, ADR 0015 §5).
    Stair(super::stair::Stair),
    /// A stair type (category `Stairs`).
    StairType(super::stair::StairType),
    /// A railing along a path or a host (category `Railings`).
    Railing(super::railing::Railing),
    /// A railing type (category `Railings`).
    RailingType(super::railing::RailingType),
    /// A room: placement point, derived boundary (category `Rooms`).
    Room(super::room::Room),
    /// A room separation line (category `RoomSeparationLines`).
    RoomSeparationLine(super::room::RoomSeparationLine),
    /// A text note (category `TextNotes`, ADR 0016 §3).
    TextNote(super::text_note::TextNote),
    /// A text note type (category `TextNotes`).
    TextNoteType(super::text_note::TextNoteType),
    /// A dimension (category `Dimensions`, ADR 0016 §5).
    Dimension(super::dimension::Dimension),
    /// A dimension type (category `Dimensions`).
    DimensionType(super::dimension::DimensionType),
    /// An annotation tag (category `AnnotationTags`, ADR 0016 §6).
    AnnotationTag(super::annotation_tag::AnnotationTag),
    /// An annotation tag type (category `AnnotationTags`).
    AnnotationTagType(super::annotation_tag::AnnotationTagType),
    /// A model line: a chain of curves (category `ModelLines`, ADR 0014
    /// §4.1).
    ModelCurve(super::model_curve::ModelCurve),
    /// A foundation type (category `StructuralFoundation`, ADR 0015 §5).
    FoundationType(super::foundation::FoundationType),
    /// An isolated, wall or slab foundation (category
    /// `StructuralFoundation`, ADR 0015 §5).
    Foundation(super::foundation::Foundation),
    /// A pipe, duct, cable tray, conduit, flex pipe or flex duct (ADR 0019
    /// §7.1; the category says which).
    MepCurve(super::mep::MepCurve),
    /// A type of an MEP curve category (ADR 0019 §7.1).
    MepCurveType(super::mep::MepCurveType),
    /// An MEP system (category `piping_systems`, `duct_systems` or
    /// `electrical_systems`, ADR 0019 §6).
    MepSystem(super::mep::MepSystem),
    /// An MEP system type (ADR 0019 §6).
    MepSystemType(super::mep::MepSystemType),
    /// A user workset (category `Worksets`, ADR 0020 §2.1).
    Workset(super::workset::Workset),
}

impl ElementBody {
    /// Stable name of the body kind, as written in files (the `kind` tag):
    /// `level`, `form`, `material`, `wall_type`, `floor_type`, `wall`,
    /// `floor`, `opening`, `phase`.
    pub fn kind(&self) -> &'static str {
        match self {
            ElementBody::Level(_) => "level",
            ElementBody::Form(_) => "form",
            ElementBody::Material(_) => "material",
            ElementBody::WallType(_) => "wall_type",
            ElementBody::FloorType(_) => "floor_type",
            ElementBody::Wall(_) => "wall",
            ElementBody::Floor(_) => "floor",
            ElementBody::Opening(_) => "opening",
            ElementBody::Phase(_) => "phase",
            ElementBody::View(_) => "view",
            ElementBody::OptionSet(_) => "option_set",
            ElementBody::DesignOption(_) => "design_option",
            ElementBody::Family(_) => "family",
            ElementBody::FamilyType(_) => "family_type",
            ElementBody::FamilyInstance(_) => "family_instance",
            ElementBody::ColumnType(_) => "column_type",
            ElementBody::Column(_) => "column",
            ElementBody::BeamType(_) => "beam_type",
            ElementBody::Beam(_) => "beam",
            ElementBody::Grid(_) => "grid",
            ElementBody::ReferencePlane(_) => "reference_plane",
            ElementBody::WorkPlane(_) => "work_plane",
            ElementBody::ReferenceLine(_) => "reference_line",
            ElementBody::ReferencePoint(_) => "reference_point",
            ElementBody::Roof(_) => "roof",
            ElementBody::RoofType(_) => "roof_type",
            ElementBody::Ceiling(_) => "ceiling",
            ElementBody::CeilingType(_) => "ceiling_type",
            ElementBody::Stair(_) => "stair",
            ElementBody::StairType(_) => "stair_type",
            ElementBody::Railing(_) => "railing",
            ElementBody::RailingType(_) => "railing_type",
            ElementBody::Room(_) => "room",
            ElementBody::RoomSeparationLine(_) => "room_separation_line",
            ElementBody::TextNote(_) => "text_note",
            ElementBody::TextNoteType(_) => "text_note_type",
            ElementBody::Dimension(_) => "dimension",
            ElementBody::DimensionType(_) => "dimension_type",
            ElementBody::AnnotationTag(_) => "annotation_tag",
            ElementBody::AnnotationTagType(_) => "annotation_tag_type",
            ElementBody::ModelCurve(_) => "model_curve",
            ElementBody::FoundationType(_) => "foundation_type",
            ElementBody::Foundation(_) => "foundation",
            ElementBody::MepCurve(_) => "mep_curve",
            ElementBody::MepCurveType(_) => "mep_curve_type",
            ElementBody::MepSystem(_) => "mep_system",
            ElementBody::MepSystemType(_) => "mep_system_type",
            ElementBody::Workset(_) => "workset",
        }
    }
}

/// Anything in the document with identity (Foundation Spec §3.2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Element {
    pub id: ElementId,
    pub uid: Uid,
    pub category: Category,
    pub name: Option<String>,
    /// `FamilyType` (reserved until families land in milestone 2).
    pub type_id: Option<ElementId>,
    /// Home level (D-16, Q-E2).
    pub level_id: Option<ElementId>,
    /// Hosting element (doors in walls; reserved).
    pub host_id: Option<ElementId>,
    /// Design option membership (D-32, ADR 0006): always `None` in the
    /// shared model, whose options are layers of changes; in a document
    /// resolved for a combination, the option whose layer added the element
    /// (a derived index, `model::design_option::apply_layers`).
    pub design_option: Option<ElementId>,
    /// Phase the element is built in (Revit: *Phase Created*; ADR 0006).
    /// `None` = existing in every phase (`model::phase::phase_status`).
    pub phase_created: Option<ElementId>,
    /// Phase the element is demolished in (Revit: *Phase Demolished*); the
    /// same phase as `phase_created` or a later one. `None` = never.
    pub phase_demolished: Option<ElementId>,
    pub params: BTreeMap<String, ParamValue>,
    pub body: ElementBody,
    /// A pinned element cannot be moved or deleted (ADR 0008, Revit
    /// `Element.Pinned`); every other edit stays allowed. See
    /// [`Element::pin_moved`]. Omitted from files when `false`.
    #[serde(default, skip_serializing_if = "is_false")]
    pub pinned: bool,
    /// The user workset (ADR 0020 §2.3), set only for elements whose
    /// `workset_of` is a user workset in a workshared document. Omitted
    /// from files when `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workset: Option<ElementId>,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// `true` when `after` is `before` moved as a whole: same number of points
/// (paired by index), at least one moved by more than `VERTEX_TOL`, and
/// every distance to three anchor points kept within `VERTEX_TOL` (a
/// translation, rotation or mirror). A reshape (some points move, others
/// stay, or distances change) is not a move.
fn rigid_motion(before: &[Point3], after: &[Point3]) -> bool {
    use crate::math::tol::VERTEX_TOL;
    if before.len() != after.len() || before.is_empty() {
        return false;
    }
    let moved = before
        .iter()
        .zip(after)
        .any(|(p, q)| p.distance_to(*q) > VERTEX_TOL);
    if !moved {
        return false;
    }
    let a = before[0];
    let far = |key: &dyn Fn(Point3) -> f64| {
        (0..before.len())
            .max_by(|i, j| key(before[*i]).total_cmp(&key(before[*j])))
            .unwrap_or(0)
    };
    let i1 = far(&|p| p.distance_to(a));
    let b = before[i1];
    let i2 = far(&|p| (p - a).cross(b - a).length());
    let anchors = [0, i1, i2];
    before.iter().zip(after).all(|(p, q)| {
        anchors
            .iter()
            .all(|&j| (p.distance_to(before[j]) - q.distance_to(after[j])).abs() <= VERTEX_TOL)
    })
}

/// `true` when any paired point moved by more than `VERTEX_TOL`, or the
/// number of points changed.
fn points_moved(a: &[Point3], b: &[Point3]) -> bool {
    use crate::math::tol::VERTEX_TOL;
    a.len() != b.len() || a.iter().zip(b).any(|(p, q)| p.distance_to(*q) > VERTEX_TOL)
}

/// Points that place a wall's curve: ends, and the middle of an arc.
fn curve_points(c: &crate::geom::Curve) -> Vec<Point3> {
    match c {
        crate::geom::Curve::Line(_) => vec![c.start(), c.end()],
        crate::geom::Curve::Arc(_) => vec![c.start(), c.point_at(0.5), c.end()],
        crate::geom::Curve::Nurbs(n) => n.control_points().to_vec(),
    }
}

/// A floor's outline and holes as points (plan, z = 0).
fn outline_points(f: &Floor) -> Vec<Point3> {
    f.outer
        .iter()
        .chain(f.holes.iter().flatten())
        .map(|p| Point3::new(p.x, p.y, 0.0))
        .collect()
}

/// A floor's loops each reversed with its first vertex kept (how
/// `mirror_elements` keeps a reflected loop's winding), as points.
fn reversed_outline_points(f: &Floor) -> Vec<Point3> {
    std::iter::once(&f.outer)
        .chain(f.holes.iter())
        .flat_map(|l| l.first().into_iter().chain(l.iter().skip(1).rev()))
        .map(|p| Point3::new(p.x, p.y, 0.0))
        .collect()
}

/// A body's vertices in id order, or `None` when the two bodies do not
/// have the same vertex ids (the topology changed: a reshape).
fn paired_vertices(a: &Body, b: &Body) -> Option<(Vec<Point3>, Vec<Point3>)> {
    let pa: Vec<_> = a.vertices().collect();
    let pb: Vec<_> = b.vertices().collect();
    let same_ids = pa.len() == pb.len() && pa.iter().zip(&pb).all(|(x, y)| x.0 == y.0);
    same_ids.then(|| {
        (
            pa.into_iter().map(|x| x.1).collect(),
            pb.into_iter().map(|x| x.1).collect(),
        )
    })
}

impl Element {
    pub fn as_form(&self) -> Option<&Form> {
        match &self.body {
            ElementBody::Form(f) => Some(f),
            _ => None,
        }
    }
    pub fn as_level(&self) -> Option<&Level> {
        match &self.body {
            ElementBody::Level(l) => Some(l),
            _ => None,
        }
    }
    /// Model geometry of the element, if it has any (Forms, walls, floors,
    /// openings), with its `cut` relationships applied (a Form's
    /// `cut_body` when it has one).
    pub fn geometry(&self) -> Option<&Body> {
        match &self.body {
            ElementBody::Form(f) => Some(f.cut_body.as_ref().unwrap_or(&f.body)),
            ElementBody::Wall(w) => Some(&w.geometry),
            ElementBody::Floor(f) => Some(&f.geometry),
            ElementBody::Opening(o) => Some(&o.geometry),
            ElementBody::FamilyInstance(i) => Some(&i.geometry),
            ElementBody::Column(c) => Some(&c.geometry),
            ElementBody::Beam(b) => Some(&b.geometry),
            ElementBody::Roof(r) => Some(&r.geometry),
            ElementBody::Ceiling(c) => Some(&c.geometry),
            ElementBody::Stair(s) => Some(&s.geometry),
            ElementBody::Railing(r) => Some(&r.geometry),
            ElementBody::Room(r) => Some(&r.geometry),
            ElementBody::RoomSeparationLine(l) => Some(&l.geometry),
            ElementBody::Foundation(f) => Some(&f.geometry),
            ElementBody::MepCurve(c) => Some(&c.geometry),
            _ => None,
        }
    }
    /// Source of the element's geometry; `None` when it has none (levels,
    /// types, materials).
    pub fn geometry_source(&self) -> Option<GeometrySource> {
        match &self.body {
            ElementBody::Form(_) => Some(GeometrySource::Direct),
            ElementBody::Wall(_) | ElementBody::Floor(_) | ElementBody::Opening(_) => {
                Some(GeometrySource::Parametric)
            }
            ElementBody::FamilyInstance(_) => Some(GeometrySource::Parametric),
            ElementBody::Column(_) | ElementBody::Beam(_) | ElementBody::Foundation(_) => {
                Some(GeometrySource::Parametric)
            }
            ElementBody::Roof(_) | ElementBody::Ceiling(_) => Some(GeometrySource::Parametric),
            ElementBody::Stair(_) | ElementBody::Railing(_) => Some(GeometrySource::Parametric),
            ElementBody::ModelCurve(_) => Some(GeometrySource::Direct),
            ElementBody::MepCurve(_) => Some(GeometrySource::Parametric),
            _ => None,
        }
    }
    /// `true` for type and material definitions (not placed in the model).
    pub fn is_definition(&self) -> bool {
        matches!(
            self.body,
            ElementBody::Material(_)
                | ElementBody::WallType(_)
                | ElementBody::FloorType(_)
                | ElementBody::Family(_)
                | ElementBody::FamilyType(_)
                | ElementBody::ColumnType(_)
                | ElementBody::BeamType(_)
                | ElementBody::FoundationType(_)
                | ElementBody::RoofType(_)
                | ElementBody::CeilingType(_)
                | ElementBody::StairType(_)
                | ElementBody::RailingType(_)
                | ElementBody::TextNoteType(_)
                | ElementBody::DimensionType(_)
                | ElementBody::AnnotationTagType(_)
                | ElementBody::MepCurveType(_)
                | ElementBody::MepSystemType(_)
        )
    }
    pub fn as_wall(&self) -> Option<&Wall> {
        match &self.body {
            ElementBody::Wall(w) => Some(w),
            _ => None,
        }
    }
    pub fn param(&self, key: &str) -> Option<&ParamValue> {
        self.params.get(key)
    }
    pub fn bounding_box(&self) -> Option<BoundingBox3> {
        self.geometry().and_then(|b| b.bounding_box())
    }
    /// `true` when `after` is this element moved (ADR 0008 §2, as Revit):
    /// a level's elevation changed; a wall's location curve changed (moved,
    /// rotated or an end dragged); a door or window slid along its wall or
    /// put in another; a Form's body or a floor's outline moved as a whole
    /// (translation, rotation, mirror, also with each floor loop reversed as
    /// `mirror_elements` does; see `rigid_motion`). Everything else
    /// is not a move and stays allowed on a pinned element: parameters,
    /// type, level and offsets, name, phase, category, editing a Form's
    /// shape (push / pull, moving some of its vertices, scaling) or a
    /// floor's profile, and regenerated values. Changes below `VERTEX_TOL`
    /// are not moves.
    pub fn pin_moved(&self, after: &Element) -> bool {
        use crate::math::tol::VERTEX_TOL;
        match (&self.body, &after.body) {
            (ElementBody::Level(a), ElementBody::Level(b)) => {
                (a.elevation.mm() - b.elevation.mm()).abs() > VERTEX_TOL
            }
            (ElementBody::Wall(a), ElementBody::Wall(b)) => {
                let (pa, pb) = (curve_points(&a.curve), curve_points(&b.curve));
                pa.len() != pb.len()
                    || pa
                        .iter()
                        .zip(&pb)
                        .any(|(p, q)| p.distance_to(*q) > VERTEX_TOL)
            }
            (ElementBody::Opening(a), ElementBody::Opening(b)) => {
                self.host_id != after.host_id
                    || (a.position.mm() - b.position.mm()).abs() > VERTEX_TOL
            }
            (ElementBody::Floor(a), ElementBody::Floor(b)) => {
                let pa = outline_points(a);
                rigid_motion(&pa, &outline_points(b))
                    || rigid_motion(&pa, &reversed_outline_points(b))
            }
            (ElementBody::Form(a), ElementBody::Form(b)) => {
                paired_vertices(&a.body, &b.body).is_some_and(|(pa, pb)| rigid_motion(&pa, &pb))
            }
            (ElementBody::FamilyInstance(a), ElementBody::FamilyInstance(b)) => {
                let host = |i: &super::family_instance::FamilyInstance| {
                    i.host.as_ref().map(|h| (h.element, h.face))
                };
                let slid = match (&a.host, &b.host) {
                    (Some(x), Some(y)) => x.position.distance_to(y.position) > VERTEX_TOL,
                    _ => false,
                };
                host(a) != host(b)
                    || slid
                    || (a.host.is_none()
                        && (a.point.distance_to(b.point) > VERTEX_TOL
                            || !crate::math::tol::eq_angle(a.rotation.rad(), b.rotation.rad())))
            }
            (ElementBody::Roof(a), ElementBody::Roof(b)) => {
                let (pa, pb) = (super::roof::roof_points(a), super::roof::roof_points(b));
                let mut rb = pb.clone();
                if rb.len() > 1 {
                    rb[1..].reverse();
                }
                rigid_motion(&pa, &pb) || rigid_motion(&pa, &rb)
            }
            (ElementBody::Ceiling(a), ElementBody::Ceiling(b)) => {
                let pts = |c: &super::ceiling::Ceiling, rev: bool| -> Vec<Point3> {
                    std::iter::once(&c.outer)
                        .chain(c.holes.iter())
                        .flat_map(|l| {
                            let mut v = l.clone();
                            if rev && v.len() > 1 {
                                v[1..].reverse();
                            }
                            v
                        })
                        .map(|p| Point3::new(p.x, p.y, 0.0))
                        .collect()
                };
                let pa = pts(a, false);
                rigid_motion(&pa, &pts(b, false)) || rigid_motion(&pa, &pts(b, true))
            }
            (ElementBody::Stair(a), ElementBody::Stair(b)) => rigid_motion(
                &super::stair::stair_points(a),
                &super::stair::stair_points(b),
            ),
            (ElementBody::Railing(a), ElementBody::Railing(b)) => rigid_motion(
                &super::railing::railing_points(a),
                &super::railing::railing_points(b),
            ),
            (ElementBody::Room(a), ElementBody::Room(b)) => {
                a.point.distance_to(b.point) > VERTEX_TOL
            }
            (ElementBody::RoomSeparationLine(a), ElementBody::RoomSeparationLine(b)) => {
                rigid_motion(&curve_points(&a.curve), &curve_points(&b.curve))
            }
            (a, b) if super::text_note::annotation_points(a).is_some() => {
                match (
                    super::text_note::annotation_points(a),
                    super::text_note::annotation_points(b),
                ) {
                    (Some(pa), Some(pb)) => {
                        pa.len() != pb.len()
                            || pa
                                .iter()
                                .zip(&pb)
                                .any(|(p, q)| p.distance_to(*q) > VERTEX_TOL)
                    }
                    _ => false,
                }
            }
            (ElementBody::ModelCurve(a), ElementBody::ModelCurve(b)) => {
                let pts = |m: &super::model_curve::ModelCurve| -> Vec<Point3> {
                    m.curves().iter().flat_map(curve_points).collect()
                };
                rigid_motion(&pts(a), &pts(b))
            }
            (ElementBody::Column(a), ElementBody::Column(b)) => {
                a.mirrored != b.mirrored || points_moved(&a.plan_points(), &b.plan_points())
            }
            (ElementBody::Beam(a), ElementBody::Beam(b)) => {
                a.mirrored != b.mirrored
                    || points_moved(&a.placement_points(), &b.placement_points())
            }
            (ElementBody::Foundation(a), ElementBody::Foundation(b)) => {
                (a.rotation.rad() - b.rotation.rad()).abs() > crate::math::tol::ANGLE_TOL
                    || points_moved(&a.placement_points(), &b.placement_points())
            }
            (ElementBody::Grid(a), ElementBody::Grid(b)) => {
                points_moved(&a.placement_points(), &b.placement_points())
            }
            (ElementBody::ReferencePlane(a), ElementBody::ReferencePlane(b)) => {
                a.origin.distance_to(b.origin) > VERTEX_TOL
                    || !a.normal.is_almost_equal(b.normal)
                    || !a.x_dir.is_almost_equal(b.x_dir)
            }
            (ElementBody::ReferenceLine(a), ElementBody::ReferenceLine(b)) => {
                a.origin.distance_to(b.origin) > VERTEX_TOL
                    || !a.direction.is_almost_equal(b.direction)
            }
            (ElementBody::ReferencePoint(a), ElementBody::ReferencePoint(b)) => {
                a.point.distance_to(b.point) > VERTEX_TOL
            }
            _ => false,
        }
    }
    /// Display label: name, else category and id.
    pub fn label(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| format!("{} {}", self.category, self.id))
    }
}

#[cfg(test)]
mod tests {
    use super::rigid_motion;
    use crate::math::tol::VERTEX_TOL;
    use crate::math::{Angle, Point3, Transform, UnitVec3, Vec3};

    fn square() -> Vec<Point3> {
        [(0.0, 0.0), (1000.0, 0.0), (1000.0, 500.0), (0.0, 500.0)]
            .iter()
            .map(|(x, y)| Point3::new(*x, *y, 0.0))
            .collect()
    }

    #[test]
    fn rigid_motions_are_moves_and_reshapes_are_not() {
        let a = square();
        let moved = |t: &Transform| a.iter().map(|p| t.apply(*p)).collect::<Vec<_>>();
        let t = Transform::translation(Vec3::new(10.0, -5.0, 3.0));
        assert!(rigid_motion(&a, &moved(&t)));
        let r = Transform::rotation(
            Point3::new(500.0, 250.0, 0.0),
            UnitVec3::Z,
            Angle::from_deg(30.0),
        );
        assert!(rigid_motion(&a, &moved(&r)));
        // Mirror (x -> -x) keeps every distance: a move too.
        let m: Vec<Point3> = a.iter().map(|p| Point3::new(-p.x, p.y, p.z)).collect();
        assert!(rigid_motion(&a, &m));
        // One corner dragged: a reshape.
        let mut s = a.clone();
        s[2] = Point3::new(1200.0, 500.0, 0.0);
        assert!(!rigid_motion(&a, &s));
        // Scaled: a reshape.
        let sc: Vec<Point3> = a.iter().map(|p| Point3::new(p.x * 2.0, p.y, p.z)).collect();
        assert!(!rigid_motion(&a, &sc));
    }

    #[test]
    fn degenerate_and_tolerance_edges() {
        let a = square();
        assert!(!rigid_motion(&a, &a), "unchanged");
        assert!(!rigid_motion(&[], &[]));
        assert!(!rigid_motion(&a, &a[..3]), "different point counts");
        let p = [Point3::new(1.0, 2.0, 3.0)];
        assert!(rigid_motion(&p, &[Point3::new(5.0, 2.0, 3.0)]), "one point");
        let nudge = |d: f64| {
            a.iter()
                .map(|p| Point3::new(p.x + d, p.y, p.z))
                .collect::<Vec<_>>()
        };
        assert!(
            !rigid_motion(&a, &nudge(VERTEX_TOL * 0.5)),
            "within tolerance"
        );
        assert!(rigid_motion(&a, &nudge(VERTEX_TOL * 2.0)));
    }
}
