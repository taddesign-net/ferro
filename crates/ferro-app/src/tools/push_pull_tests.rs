//! Push/Pull typed distances as the app's Enter applies them
//! (`ToolState::typed` with real snaps): the value follows the ghost's
//! direction, a leading `-` flips it, no ghost pulls out.

use super::*;
use ferro_core::model::{Document, ElementId};
use ferro_core::ops::{ExecContext, SequentialIds};
use ferro_core::{AnyCommand, Point3, Session, Vec3};
use ferro_interaction::{Pointer, Projection};
use ferro_snap::{snap, SnapScene, SnapSettings};
use std::collections::HashSet;

/// Box size (mm): its top is at `H`.
const W: f64 = 4000.0;
const H: f64 = 2000.0;
const RECT: [f32; 4] = [0.0, 0.0, 1200.0, 800.0];

fn session(o: Point3) -> (Session, ElementId) {
    let mut s = Session::new(Document::new("T"), Box::new(SequentialIds::new(1)));
    let args = serde_json::json!({"origin": [o.x, o.y, o.z], "width": W, "depth": W, "height": H});
    let out = s
        .execute(
            AnyCommand::from_tool("create_box", &args).expect("args"),
            &ExecContext::user(),
        )
        .expect("box");
    let id = serde_json::from_value(out.output["element"].clone()).expect("id");
    (s, id)
}

fn top_z(s: &Session, b: ElementId) -> f64 {
    let body = s.doc().get(b).and_then(|e| e.geometry()).expect("body");
    body.edges()
        .flat_map(|(_, a, c)| [a.z, c.z])
        .fold(f64::MIN, f64::max)
}

/// The box top's push after clicking its centre, hovering `dz` from it on
/// the normal line (`None`: no hover) and typing `text`; seen at azimuth
/// `deg` from box origin `o`.
fn typed_push(o: Point3, deg: f64, dz: Option<f64>, text: &str) -> f64 {
    let (mut s, b) = session(o);
    let (sn, cs) = deg.to_radians().sin_cos();
    let centre = o + Vec3::new(W / 2.0, W / 2.0, H);
    let eye = centre + Vec3::new(-9000.0 * cs, -9000.0 * sn, 7000.0);
    let sel = HashSet::new();
    let mut tool = ToolState::new(ToolKind::PushPull);
    let at = |doc: &Document, p: Point3| {
        let view = Projection::looking(eye, p, Vec3::Z, 0.8, false, RECT).expect("view");
        let pointer = Pointer::at(p, view).expect("in front");
        let ray = pointer.ray().expect("ray");
        let scene = SnapScene::from_document(doc, &[]);
        let hit = snap(
            &scene,
            &ray,
            pointer.cursor,
            &pointer.projection,
            None,
            &SnapSettings::default(),
        );
        (ray, hit)
    };
    let doc = s.doc().clone();
    let ctx = |ray, snap| ToolCtx {
        doc: &doc,
        snap,
        ray,
        selection: &sel,
        level: None,
        copy: false,
        near_first_px: None,
        material: None,
        editing: None,
        sub: &[],
        connector: None,
        frame: None,
    };
    let (ray, hit) = at(&doc, centre);
    tool.click(&ctx(ray, hit), false);
    let p = centre + Vec3::new(0.0, 0.0, dz.unwrap_or(0.0));
    let (ray, hit) = at(&doc, p);
    let cmd = match tool.typed(text, &ctx(ray, hit)) {
        Ok(ToolEvent::Commit(c)) => c,
        Ok(_) => panic!("{text}: no commit"),
        Err(e) => panic!("{text}: {e}"),
    };
    s.execute(cmd, &ExecContext::user()).expect("the push runs");
    top_z(&s, b) - (o.z + H)
}

#[test]
fn push_pull_typed_distance_follows_the_ghost_and_minus_flips_it() {
    for o in [Point3::ORIGIN, Point3::new(5.0e6, -5.0e6, 0.0)] {
        for deg in [0.0, 30.0, 45.0] {
            for (dz, text, want) in [
                (Some(-800.0), "300", -300.0),
                (Some(-800.0), "-300", 300.0),
                (Some(800.0), "300", 300.0),
                (Some(800.0), "-300", -300.0),
                (None, "300", 300.0),
                (None, "-300", -300.0),
            ] {
                let got = typed_push(o, deg, dz, text);
                assert!(
                    (got - want).abs() < 1e-6,
                    "{deg}° ghost {dz:?} typed {text} at {o:?}: {got}"
                );
            }
        }
    }
}
