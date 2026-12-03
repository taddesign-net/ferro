//! Component tool (ADR 0013 §12, families README *Place and draw UX*):
//! place the armed family type with the free grammar. Host and level come
//! from what is under the cursor; Space rotates 90°, a typed angle sets
//! the rotation, a typed width picks or creates the type of that width.

use super::method::{DrawingMethod, MethodInput, PickRule, PlaneRule};
use super::{ToolEvent, ToolState};
use ferro_core::math::format_number;
use ferro_core::math::tol::VERTEX_TOL;
use ferro_core::model::family::{size_type_name, FamilyHost};
use ferro_core::model::family_type::{definition_of, length_by_key, types_of};
use ferro_core::model::{Document, ElementBody, ElementId};
use ferro_core::AnyCommand;
use ferro_snap::level_infer;
use ferro_snap::vcb::VcbValue;
use serde_json::json;

type Built = Result<Option<Vec<AnyCommand>>, String>;

/// The family width and height parameter keys (built-in doors and windows).
const WIDTH: &str = "ferro.family.width";
const HEIGHT: &str = "ferro.family.height";

/// Component methods, Tab order (ADR 0013 §12: single; along wall, array
/// and two points follow).
pub static FAMILY_PLACE: [DrawingMethod; 1] = [DrawingMethod {
    key: "family_place.single",
    label: "Single",
    picks: PickRule::Fixed(1),
    plane: &[PlaneRule::Inferred],
    prompts: &["Click to place (Space rotates 90°; type <45 for an angle, or a width like 1200 for that type)."],
    build: single,
}];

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

/// What a click places: an existing type, or a new one named by its size
/// (created in the same step from `from`).
enum Placed {
    Type(ElementId),
    New {
        family: ElementId,
        name: String,
        from: ElementId,
        width_name: String,
        width: f64,
    },
}

/// The type for a typed width `w` (mm): the family's type of that width
/// and the armed type's height, else a new one.
fn type_for_width(doc: &Document, armed: ElementId, w: f64) -> Option<Placed> {
    let e = doc.get(armed)?;
    let family = e.as_family_type()?.family;
    let def = definition_of(doc, e)?;
    let width_name = def.parameter_by_key(WIDTH)?.name.clone();
    let h = length_by_key(doc, e, HEIGHT);
    let same = |t: &&ferro_core::Element| {
        length_by_key(doc, t, WIDTH).is_some_and(|x| (x - w).abs() <= VERTEX_TOL)
            && h.is_none_or(|h| {
                length_by_key(doc, t, HEIGHT).is_some_and(|y| (y - h).abs() <= VERTEX_TOL)
            })
    };
    if let Some(t) = types_of(doc, family).into_iter().find(same) {
        return Some(Placed::Type(t.id));
    }
    let name = match h {
        Some(h) => size_type_name(w, h),
        None => format_number(w),
    };
    Some(Placed::New {
        family,
        name,
        from: armed,
        width_name,
        width: w,
    })
}

fn single(i: &MethodInput) -> Built {
    let [p] = i.picks[..] else {
        return Ok(None);
    };
    let armed = armed_type(i.doc, i.opts.family_type)
        .ok_or("Load a family first (Component › Load Family).")?;
    let placed = match i.opts.family_width {
        Some(w) if w > VERTEX_TOL => {
            type_for_width(i.doc, armed, w).ok_or("This family has no width parameter.")?
        }
        _ => Placed::Type(armed),
    };
    let def = i
        .doc
        .get(armed)
        .and_then(|e| definition_of(i.doc, e))
        .ok_or("The armed type has no family.")?;
    let mut args = json!({ "point": p.point });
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
            let level = level_infer::base(&i.levels(), p.point.z)
                .map(|b| b.level)
                .or(i.level.map(|l| l.0));
            if let Some(l) = level {
                args["level"] = json!(l);
            }
            if i.opts.family_rotation.abs() > 1e-12 {
                args["rotation"] = json!(i.opts.family_rotation);
            }
        }
    }
    match placed {
        Placed::Type(t) => {
            args["type"] = json!(t);
            AnyCommand::from_tool("place_family_instance", &args).map(|c| Some(vec![c]))
        }
        Placed::New {
            family,
            name,
            from,
            width_name,
            width,
        } => {
            let create = AnyCommand::from_tool(
                "create_family_type",
                &json!({"family": family, "name": name, "from_type": from, "values": {width_name: width}}),
            )?;
            args["family"] = json!(family);
            args["type_name"] = json!(name);
            let place = AnyCommand::from_tool("place_family_instance", &args)?;
            Ok(Some(vec![create, place]))
        }
    }
}

/// Typed values the Component tool reads: a bare length or `w=` is the
/// width of the type to place (mm), `<45` or `r=45` the rotation.
pub(super) fn typed(t: &mut ToolState, values: &[VcbValue]) -> Option<ToolEvent> {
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
