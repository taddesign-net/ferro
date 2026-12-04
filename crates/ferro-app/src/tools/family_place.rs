//! Component tool (ADR 0013 §12, families README *Place and draw UX*):
//! place the armed family type with the free grammar. Host and level come
//! from what is under the cursor; Space rotates 90°, a typed angle sets
//! the rotation, a typed width picks or creates the type of that width.
//! Tab: single, along a wall, array, two points (size-driven).

use super::method::{DrawingMethod, MethodInput, Pick, PickRule, PlaneRule};
use super::{ToolEvent, ToolState};
use ferro_core::math::format_number;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::family::FamilyDefinition;
use ferro_core::model::family::{size_type_name, FamilyHost};
use ferro_core::model::family_instance;
use ferro_core::model::family_type::{definition_of, length_by_key, types_of};
use ferro_core::model::generate;
use ferro_core::model::{Category, Document, ElementBody, ElementId};
use ferro_core::{AnyCommand, Point3};
use ferro_snap::level_infer;
use ferro_snap::vcb::VcbValue;
use serde_json::{json, Value};

type Built = Result<Option<Vec<AnyCommand>>, String>;

/// The family width and height parameter keys (built-in doors and windows).
const WIDTH: &str = "ferro.family.width";
const HEIGHT: &str = "ferro.family.height";

macro_rules! method {
    ($key:literal, $label:literal, $n:expr, [$($prompt:literal),+], $build:expr) => {
        DrawingMethod {
            key: $key,
            label: $label,
            picks: PickRule::Fixed($n),
            plane: &[PlaneRule::Inferred],
            prompts: &[$($prompt),+],
            build: $build,
        }
    };
}

/// Component methods, Tab order (ADR 0013 §12).
pub static FAMILY_PLACE: [DrawingMethod; 4] = [
    method!("family_place.single", "Single", 1,
        ["Click to place (Space rotates 90°; type <45 for an angle, or a width like 1200 for that type)."],
        single),
    method!("family_place.along_wall", "Along a wall", 1,
        ["Click a wall face: the component's back goes against the wall."],
        along_wall),
    method!("family_place.array", "Array", 2,
        ["Click the first component (type *n for the count, default 2).", "Click the last: n components evenly between."],
        array),
    method!("family_place.two_points", "2 points (size)", 2,
        ["Click one corner on a wall face.", "Click the opposite corner: the type of that width × height is picked or created."],
        two_points),
];

/// The type the tool places: the armed one, else the first loaded family
/// type.
pub fn armed_type(doc: &Document, armed: Option<ElementId>) -> Option<ElementId> {
    armed
        .filter(|id| doc.get(*id).is_some_and(|e| e.as_family_type().is_some()))
        .or_else(|| {
            doc.elements()
                .find(|e| e.as_family_type().is_some())
                .map(|e| e.id)
        })
}

/// What a placement uses: an existing type, or a new one named by its
/// size (created in the same step from `from`).
enum Placed {
    Type(ElementId),
    New {
        family: ElementId,
        name: String,
        from: ElementId,
        values: Value,
    },
}

/// The type of width `w` and height `h` (mm; `None` = the armed type's):
/// the family's type of that size within `VERTEX_TOL`, else a new one.
fn type_for_size(doc: &Document, armed: ElementId, w: f64, h: Option<f64>) -> Option<Placed> {
    let e = doc.get(armed)?;
    let family = e.as_family_type()?.family;
    let def = definition_of(doc, e)?;
    let width_name = def.parameter_by_key(WIDTH)?.name.clone();
    let height_name = def.parameter_by_key(HEIGHT).map(|p| p.name.clone());
    let h = h
        .filter(|_| height_name.is_some())
        .or_else(|| length_by_key(doc, e, HEIGHT));
    let same = |t: &&ferro_core::Element| {
        length_by_key(doc, t, WIDTH).is_some_and(|x| (x - w).abs() <= VERTEX_TOL)
            && h.is_none_or(|h| {
                length_by_key(doc, t, HEIGHT).is_some_and(|y| (y - h).abs() <= VERTEX_TOL)
            })
    };
    if let Some(t) = types_of(doc, family).into_iter().find(same) {
        return Some(Placed::Type(t.id));
    }
    let mut values = json!({ width_name: w });
    let name = match (h, height_name) {
        (Some(h), Some(hn)) => {
            values[hn] = json!(h);
            size_type_name(w, h)
        }
        (Some(h), None) => size_type_name(w, h),
        _ => format_number(w),
    };
    Some(Placed::New {
        family,
        name,
        from: armed,
        values,
    })
}

/// The armed type and its family definition.
fn armed<'a>(i: &'a MethodInput) -> Result<(ElementId, &'a FamilyDefinition), String> {
    let t = armed_type(i.doc, i.opts.family_type)
        .ok_or("Load a family first (Component › Load Family).")?;
    let def = i
        .doc
        .get(t)
        .and_then(|e| definition_of(i.doc, e))
        .ok_or("The armed type has no family.")?;
    Ok((t, def))
}

/// The type to place: the typed width's, else the armed one.
fn typed_type(i: &MethodInput, t: ElementId) -> Result<Placed, String> {
    match i.opts.family_width {
        Some(w) if w > VERTEX_TOL => type_for_size(i.doc, t, w, None)
            .ok_or_else(|| "This family has no width parameter.".into()),
        _ => Ok(Placed::Type(t)),
    }
}

/// `place_family_instance` arguments (without the type) for `p` at
/// `point`: host from the pick by the family's host kind, else the level
/// from the point's height; `rotation` (radians) about the host's normal
/// unless a wall hosts it.
fn placement(
    i: &MethodInput,
    def: &FamilyDefinition,
    p: &Pick,
    point: Point3,
    rotation: f64,
) -> Result<Value, String> {
    let mut args = json!({ "point": point });
    match def.host {
        FamilyHost::Wall => {
            let wall = p
                .element
                .filter(|id| {
                    i.doc
                        .get(*id)
                        .is_some_and(|e| matches!(e.body, ElementBody::Wall(_)))
                })
                .ok_or("Click a wall: this family is hosted by walls.")?;
            args["host"] = json!({ "element": wall });
        }
        FamilyHost::Face => {
            let (Some(element), Some(face)) = (p.element, p.face) else {
                return Err("Click a face: this family is hosted by faces.".into());
            };
            args["host"] = json!({ "element": element, "face": face });
        }
        FamilyHost::Floor | FamilyHost::Ceiling | FamilyHost::Roof => {
            let want = def.host.host_category();
            let host = p
                .element
                .filter(|id| i.doc.get(*id).is_some_and(|e| Some(e.category) == want))
                .ok_or_else(|| {
                    format!(
                        "Click a {0}: this family is hosted by {0}s.",
                        def.host.name()
                    )
                })?;
            args["host"] = json!({ "element": host });
        }
        FamilyHost::Level | FamilyHost::WorkPlane => {
            let level = level_infer::base(&i.levels(), point.z)
                .map(|b| b.level)
                .or(i.level.map(|l| l.0));
            if let Some(l) = level {
                args["level"] = json!(l);
            }
        }
    }
    // About the host face's normal (Z on a level); a wall decides it.
    let tau = std::f64::consts::TAU;
    let r = rotation.rem_euclid(tau);
    if def.host != FamilyHost::Wall && r > 1e-9 && tau - r > 1e-9 {
        args["rotation"] = json!(r);
    }
    Ok(args)
}

/// The commands placing `placed` with each of `args`: `create_family_type`
/// first when the type is new.
fn place_all(placed: Placed, args: Vec<Value>) -> Built {
    let mut out = Vec::new();
    let ty = match placed {
        Placed::Type(t) => json!({ "type": t }),
        Placed::New {
            family,
            name,
            from,
            values,
        } => {
            out.push(AnyCommand::from_tool(
                "create_family_type",
                &json!({"family": family, "name": name, "from_type": from, "values": values}),
            )?);
            json!({ "family": family, "type_name": name })
        }
    };
    for mut a in args {
        if let (Some(a), Some(t)) = (a.as_object_mut(), ty.as_object()) {
            a.extend(t.clone());
        }
        out.push(AnyCommand::from_tool("place_family_instance", &a)?);
    }
    Ok(Some(out))
}

fn single(i: &MethodInput) -> Built {
    let [p] = i.picks else {
        return Ok(None);
    };
    let (t, def) = armed(i)?;
    if let Some(built) = snap_into(i, t, def, p) {
        return built;
    }
    let args = placement(i, def, p, p.point, i.opts.family_rotation)?;
    place_all(typed_type(i, t)?, vec![args])
}

/// Snap-into (ADR 0019 §12.3): a type with two or more MEP connectors
/// clicked on a straight MEP curve sits on the curve's axis, connectors 0
/// and 1 along it, and splits the curve (`connect` to the curve body);
/// `None` when the pick or the type does not snap in.
fn snap_into(i: &MethodInput, t: ElementId, def: &FamilyDefinition, p: &Pick) -> Option<Built> {
    use ferro_core::geom::Curve;
    if !matches!(def.host, FamilyHost::Level | FamilyHost::WorkPlane) {
        return None;
    }
    let curve = p.element?;
    let ElementBody::MepCurve(m) = &i.doc.get(curve)?.body else {
        return None;
    };
    let ty = i.doc.get(t)?;
    let inputs = ferro_core::model::family::FamilyInputs {
        type_values: ty.params.clone(),
        instance_values: Default::default(),
    };
    let local = ferro_core::model::mep::fitting::local_directions(def, &inputs)?;
    let (Some(c0), Some(c1)) = (local.first(), local.get(1)) else {
        return None;
    };
    let Curve::Line(l) = &m.curve else {
        return Some(Err("An accessory snaps into straight runs only.".into()));
    };
    let d = l.direction().as_vec();
    let sloped = d.z.abs() > 1e-6;
    if sloped && def.host != FamilyHost::WorkPlane {
        return Some(Err(
            "Make this family work-plane based to place it on a sloped run.".into(),
        ));
    }
    let v = c1.0 - c0.0;
    if v.x.hypot(v.y) <= VERTEX_TOL || v.z.abs() > VERTEX_TOL {
        return Some(Err(
            "This family's first two connectors are not side by side.".into(),
        ));
    }
    let z = ferro_core::Vec3::Z;
    let square = z - d * d.dot(z);
    let up = if !sloped {
        z
    } else if square.length() > 1e-6 {
        square * (1.0 / square.length())
    } else {
        ferro_core::Vec3::X
    };
    let r = family_instance::rotation_of(up, d).rad() - v.y.atan2(v.x) + i.opts.family_rotation;
    let foot = l.point_at(l.closest_param(p.point));
    let mid = Point3::midpoint(c0.0, c1.0).to_vec();
    let hand = family_instance::hand_of(up, ferro_core::math::Angle::from_rad(r));
    let side = up.cross(hand);
    let point = foot - (hand * mid.x + side * mid.y + up * mid.z);
    let mut args = match placement(i, def, p, point, r) {
        Ok(a) => a,
        Err(e) => return Some(Err(e)),
    };
    if sloped {
        args["up"] = json!([up.x, up.y, up.z]);
    }
    args["connect"] = json!([
        {"connector": 0, "target": {"element": curve}},
        {"connector": 1, "target": {"element": curve}},
    ]);
    let placed = match typed_type(i, t) {
        Ok(pl) => pl,
        Err(e) => return Some(Err(e)),
    };
    Some(place_all(placed, vec![args]))
}

/// A wall's location frame: origin and direction in plan, base height.
fn wall_frame(
    doc: &Document,
    id: ElementId,
) -> Option<(ferro_core::Point2, ferro_core::Vec2, f64)> {
    let e = doc.get(id)?;
    let lay = generate::wall_layout(doc, e, e.as_wall()?).ok()?;
    let (o, d, _) = lay.frame()?;
    Some((o, d, lay.z0))
}

/// Along a wall: a free component's back on the clicked wall face (local
/// Y along the face's outward normal, then the typed or Space rotation);
/// a hosted one as Single.
fn along_wall(i: &MethodInput) -> Built {
    let [p] = i.picks else {
        return Ok(None);
    };
    let (t, def) = armed(i)?;
    let on_wall = p
        .element
        .and_then(|id| i.doc.get(id))
        .is_some_and(|e| matches!(e.body, ElementBody::Wall(_)));
    let n = p.normal.filter(|_| on_wall).ok_or("Click a wall face.")?;
    let n = n.as_vec();
    if n.x.hypot(n.y) <= VERTEX_TOL {
        return Err("Click a vertical wall face.".into());
    }
    let facing = n.y.atan2(n.x) - std::f64::consts::FRAC_PI_2;
    let args = placement(i, def, p, p.point, facing + i.opts.family_rotation)?;
    place_all(typed_type(i, t)?, vec![args])
}

/// Array: `*n` components (default 2) evenly from the first click to the
/// last, in one step.
fn array(i: &MethodInput) -> Built {
    let [p, q] = i.picks else {
        return Ok(None);
    };
    let (t, def) = armed(i)?;
    if p.point.distance_to(q.point) <= VERTEX_TOL {
        return Err("The first and last components are at the same place.".into());
    }
    let n = i.fields.array.unwrap_or(2).max(2) as usize;
    let d = q.point - p.point;
    let args = (0..n)
        .map(|k| {
            let at = p.point + d * (k as f64 / (n - 1) as f64);
            placement(i, def, p, at, i.opts.family_rotation)
        })
        .collect::<Result<Vec<_>, _>>()?;
    place_all(typed_type(i, t)?, args)
}

/// Two points on a wall face: the width along the wall and the height
/// (doors from the wall's base; others from the lower click, which sets
/// the offset) pick or create the type of that size.
fn two_points(i: &MethodInput) -> Built {
    let [p, q] = i.picks else {
        return Ok(None);
    };
    let (t, def) = armed(i)?;
    let wall = p
        .element
        .filter(|id| q.element == Some(*id))
        .ok_or("Click two corners on the same wall.")?;
    let (o, d, z0) = wall_frame(i.doc, wall).ok_or("Two points need a straight wall.")?;
    let u = |x: Point3| (ferro_core::Point2::new(x.x, x.y) - o).dot(d);
    let (u0, u1) = (u(p.point), u(q.point));
    let (lo, hi) = (p.point.z.min(q.point.z), p.point.z.max(q.point.z));
    let door = def.category == Category::Doors;
    let (w, h, base) = (
        (u1 - u0).abs(),
        if door { hi - z0 } else { hi - lo },
        if door { z0 } else { lo },
    );
    if w <= VERTEX_TOL || h <= VERTEX_TOL {
        return Err("The component has no width or no height.".into());
    }
    let mid = o + d * ((u0 + u1) * 0.5);
    let point = Point3::new(mid.x, mid.y, base);
    let mut args = placement(i, def, p, point, i.opts.family_rotation)?;
    if !door && base - z0 > VERTEX_TOL {
        args["offset"] = json!(base - z0);
    }
    let placed =
        type_for_size(i.doc, t, w, Some(h)).ok_or("This family has no width parameter.")?;
    place_all(placed, vec![args])
}

/// Typed values the Component tool reads: a bare length or `w=` is the
/// width of the type to place (mm), `<45` or `r=45` the rotation.
pub(super) fn typed(t: &mut ToolState, doc: &Document, values: &[VcbValue]) -> Option<ToolEvent> {
    let turns = |v: &VcbValue| {
        matches!(v, VcbValue::Angle { length: None, .. })
            || matches!(v, VcbValue::Field { key, .. } if key == "r")
    };
    if values.iter().any(turns) && wall_hosted(doc, t.opts.family_type) {
        return Some(ToolEvent::Message(
            "A wall-hosted component follows its wall: an angle does not turn it.".into(),
        ));
    }
    let mut used = false;
    for v in values {
        match v {
            VcbValue::Length(w) => {
                t.opts.family_width = Some(*w);
                used = true;
            }
            VcbValue::Field { key, value } if key == "w" => {
                t.opts.family_width = value.length;
                used = true;
            }
            VcbValue::Angle {
                length: None,
                angle,
            } => {
                t.opts.family_rotation = *angle;
                used = true;
            }
            VcbValue::Field { key, value } if key == "r" => {
                if let Some(a) = value.angle {
                    t.opts.family_rotation = a;
                    used = true;
                }
            }
            _ => {}
        }
    }
    used.then_some(ToolEvent::None)
}

/// Space while placing (Revit): the rotation turns 90° counter-clockwise.
pub fn rotate_quarter(t: &mut ToolState) {
    let tau = std::f64::consts::TAU;
    t.opts.family_rotation = (t.opts.family_rotation + tau / 4.0).rem_euclid(tau);
}

/// Whether the armed type follows its wall's direction (Space and typed
/// angles do not turn it).
pub fn wall_hosted(doc: &Document, armed: Option<ElementId>) -> bool {
    armed_type(doc, armed)
        .and_then(|t| doc.get(t))
        .and_then(|e| definition_of(doc, e))
        .is_some_and(|d| d.host == FamilyHost::Wall)
}
