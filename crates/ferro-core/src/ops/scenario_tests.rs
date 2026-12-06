//! Scenario audit of every command (M5-15.1, M5-15.2): basic, degenerate
//! and tolerance-edge cases through the tool path (`from_tool` + `execute`),
//! rollback on failure, and exact undo / redo.

use super::scenario_common_tests::*;
use super::*;
use crate::math::Vec3;
use crate::model::{ElementId, GeometrySource};
use crate::topo::FaceId;
use serde_json::{json, Value};

/// A document with one element of every kind.
struct Fx {
    s: Session,
    l1: ElementId,
    l2: ElementId,
    mat: ElementId,
    wt: ElementId,
    ft: ElementId,
    /// Straight wall (0,0)→(6000,0) on L1, 3 m high, type `wt`.
    wall: ElementId,
    /// Wall (6000,0)→(6000,4000) joined to `wall`, top attached to L2.
    wall2: ElementId,
    door: ElementId,
    window: ElementId,
    floor: ElementId,
    arc: ElementId,
    /// 2 m cube at (10 m, 0, 0).
    bx: ElementId,
    /// Open 1 m square sheet at (20 m, 0, 0) and its face.
    sheet: ElementId,
    sheet_face: FaceId,
    /// Phases "Existing" and "New Construction" (used by no element).
    ph_old: ElementId,
    ph_new: ElementId,
    /// A `connect` relationship between `wall` and `bx` (its uid).
    rel: String,
    /// A 3D view hiding nothing (M5-22).
    view: ElementId,
    /// Option set "Roof" with options A (primary, empty) and B (wall
    /// renamed in its layer).
    opt_set: ElementId,
    opt_a: ElementId,
    opt_b: ElementId,
    /// 500 mm cube at (30 m, 0, 0), apart from everything (a boolean cutter).
    cut: ElementId,
    /// 500 mm cube inside `bx` (an intersection operand).
    inner: ElementId,
    /// 1 m cube at (60 m, 0, 0), its top split in two by a line, no bottom
    /// (`merge_coplanar_faces` and `create_faces` change it).
    clean: ElementId,
    /// A loaded table family (furniture, level-based), its type "1200" and
    /// an instance on L1 at (40 m, 0); a Basic Door instance in `wall2`.
    fam: ElementId,
    fam_type: ElementId,
    fam_inst: ElementId,
    door_inst: ElementId,
    /// Structural column type "HEB 300" and a column of it at (40 m, 0) on
    /// L1 up to L2.
    ct: ElementId,
    col: ElementId,
    /// Beam type "IPE 300" and a beam (40 m, 0) → (46 m, 0) on L2.
    bt: ElementId,
    beam: ElementId,
    /// Grid "1" along x = 40 m and reference plane "RP" (normal +X).
    grid: ElementId,
    rp: ElementId,
    /// Roof type "Roof 250" and a hip roof on L2 over the walls (300 mm
    /// overhang).
    rt: ElementId,
    roof: ElementId,
    /// A gable roof by extrusion at (40 m, 0, 0) on L1.
    xroof: ElementId,
    /// Ceiling type "Board 20" and a ceiling 2700 above L1 over the walls.
    ceil_t: ElementId,
    ceiling: ElementId,
    /// Straight stair at (40 m, 5 m) from L1 to L2.
    stair: ElementId,
    /// Railing on the left of `stair`.
    railing: ElementId,
    /// Room in the corner of `wall` / `wall2`, closed by `sep_lines`.
    room: ElementId,
    sep_lines: Vec<ElementId>,
    /// Worksets "Workset1" (default, holds the model) and "Shell" (empty).
    ws: ElementId,
    ws2: ElementId,
    /// A work plane on `l1` (ADR 0037).
    wp: ElementId,
    /// Text note "Note" in `view` (default "2.5 mm" type).
    text: ElementId,
    /// Model dimension from `wall`'s location start to its end.
    dim: ElementId,
    /// Tag on `door` in `view` (default "Doors Tag" type).
    tag: ElementId,
    /// Model curve along `wall2`'s location line (ADR 0014 §4.1).
    mc: ElementId,
    /// Model curve crossing `mc` at (6000, 2000) (curve edit cutters).
    mc2: ElementId,
    /// Model curve from `mc`'s end, (6000, 4000) to (7000, 4000).
    mc3: ElementId,
    /// Isolated footing on `l1` (default type).
    pad: ElementId,
    /// MEP (ADR 0019), apart at y = 60 m: an L pipe run `pipe` → `pipe2`
    /// with its elbow, a sanitary system type and a system seeded by
    /// `pipe`; a duct, a cable tray, a conduit, a flex pipe starting at
    /// `pipe2`'s open end (not connected) and a flex duct.
    pipe: ElementId,
    pipe2: ElementId,
    sys_type: ElementId,
    system: ElementId,
    duct: ElementId,
    tray: ElementId,
    conduit: ElementId,
    flex_pipe: ElementId,
    flex_duct: ElementId,
    /// A tee at y = 74 m from an upgraded elbow: its `c2` is open.
    tee: ElementId,
}

impl Fx {
    fn new() -> Fx {
        let mut s = kernel_session();
        let l1 = id(&run(
            &mut s,
            "create_level",
            json!({"name": "L1", "elevation": 0}),
        ));
        let l2 = id(&run(
            &mut s,
            "create_level",
            json!({"name": "L2", "elevation": 3000}),
        ));
        let mat = id(&run(
            &mut s,
            "create_material",
            json!({"name": "Concrete", "color": "#808080"}),
        ));
        let wt = id(&run(
            &mut s,
            "create_wall_type",
            json!({"name": "Ext 300", "layers": [
                {"function": "finish", "thickness": 20, "material": mat},
                {"function": "structure", "thickness": 260, "material": mat},
                {"function": "finish", "thickness": 20}]}),
        ));
        let ft = id(&run(
            &mut s,
            "create_floor_type",
            json!({"name": "Slab 250", "thickness": 250, "material": mat}),
        ));
        let wall = id(&run(
            &mut s,
            "create_wall",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "level": l1, "wall_type": wt, "height": 3000, "name": "South"}),
        ));
        let wall2 = id(&run(
            &mut s,
            "create_wall",
            json!({"start": p(6000.0, 0.0, 0.0), "end": p(6000.0, 4000.0, 0.0), "level": l1, "wall_type": wt, "top_level": l2}),
        ));
        let door = id(&run(
            &mut s,
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 1500}),
        ));
        let window = id(&run(
            &mut s,
            "create_opening",
            json!({"wall": wall, "kind": "window", "position": 4000}),
        ));
        let floor = id(&run(
            &mut s,
            "create_floor",
            json!({"points": [{"x":0,"y":0},{"x":6000,"y":0},{"x":6000,"y":4000},{"x":0,"y":4000}],
                   "holes": [[{"x":1000,"y":1000},{"x":1000,"y":2000},{"x":2000,"y":2000},{"x":2000,"y":1000}]],
                   "level": l1, "floor_type": ft}),
        ));
        let arc = id(&run(
            &mut s,
            "create_arc_wall",
            json!({"start": p(0.0, 8000.0, 0.0), "mid": p(3000.0, 9000.0, 0.0), "end": p(6000.0, 8000.0, 0.0)}),
        ));
        let bx = boxed(&mut s, [10_000.0, 0.0, 0.0], 2000.0, 2000.0, 2000.0);
        let o = run(
            &mut s,
            "create_rectangle",
            json!({"origin": p(20_000.0, 0.0, 0.0), "width": 1000, "depth": 1000}),
        );
        let (sheet, sheet_face) = (id(&o), face_of(&o));
        let ph_old = id(&run(&mut s, "create_phase", json!({"name": "Existing"})));
        let ph_new = id(&run(
            &mut s,
            "create_phase",
            json!({"name": "New Construction"}),
        ));
        let rel = run(
            &mut s,
            "create_relationship",
            json!({"kind": "connect", "elements": [wall, bx]}),
        )
        .output["relationship"]
            .as_str()
            .expect("uid")
            .to_string();
        let view = id(&run(
            &mut s,
            "create_view",
            json!({"name": "3D", "view_type": "view_3d"}),
        ));
        let o = run(&mut s, "create_option_set", json!({"name": "Roof"}));
        let opt_set = id(&o);
        let opt_a: ElementId = serde_json::from_value(o.output["option"].clone()).expect("option");
        let opt_b = id(&run(
            &mut s,
            "create_design_option",
            json!({"set": opt_set, "name": "B"}),
        ));
        let wall_uid = s
            .doc()
            .get(wall)
            .map(|e| e.uid.to_string())
            .unwrap_or_default();
        run(
            &mut s,
            "set_design_option",
            json!({"option": opt_b, "changes": [{"op": "set", "path": format!("/elements/{wall_uid}/name"), "value": "South B"}]}),
        );
        let cut = boxed(&mut s, [30_000.0, 0.0, 0.0], 500.0, 500.0, 500.0);
        let inner = boxed(&mut s, [10_500.0, 500.0, 500.0], 500.0, 500.0, 500.0);
        let o = run(&mut s, "load_family", json!({"family": table_family(1)}));
        let fam: ElementId = serde_json::from_value(o.output["family"].clone()).expect("family");
        let fam_type: ElementId =
            serde_json::from_value(o.output["types"][0].clone()).expect("type");
        let fam_inst = id(&run(
            &mut s,
            "place_family_instance",
            json!({"type": fam_type, "point": p(40_000.0, 0.0, 0.0), "level": l1}),
        ));
        // `create_opening` above loaded the built-in Basic Door.
        let pkg = serde_json::to_value(crate::model::family::basic_door()).expect("door");
        let o = run(&mut s, "load_family", json!({ "family": pkg }));
        let door_family: ElementId =
            serde_json::from_value(o.output["family"].clone()).expect("family");
        let door_inst = id(&run(
            &mut s,
            "place_family_instance",
            json!({"family": door_family, "type_name": "900 × 2100",
                   "point": p(6000.0, 2000.0, 0.0), "host": {"element": wall2}}),
        ));
        let ct = id(&run(
            &mut s,
            "create_column_type",
            json!({"name": "HEB 300", "category": "structural_columns",
                   "profile": {"shape": "i", "h": 300, "b": 300, "tw": 11, "tf": 19}, "material": mat}),
        ));
        let col = id(&run(
            &mut s,
            "create_column",
            json!({"location": p(40_000.0, 0.0, 0.0), "level": l1, "top_level": l2,
                   "category": "structural_columns", "column_type": ct}),
        ));
        let bt = id(&run(
            &mut s,
            "create_beam_type",
            json!({"name": "IPE 300", "profile": {"shape": "i", "h": 300, "b": 150, "tw": 7.1, "tf": 10.7}}),
        ));
        let beam = id(&run(
            &mut s,
            "create_beam",
            json!({"start": p(40_000.0, 0.0, 0.0), "end": p(46_000.0, 0.0, 0.0), "level": l2, "beam_type": bt}),
        ));
        let grid = id(&run(
            &mut s,
            "create_grid",
            json!({"start": p(40_000.0, -5000.0, 0.0), "end": p(40_000.0, 5000.0, 0.0)}),
        ));
        let rp = id(&run(
            &mut s,
            "create_reference_plane",
            json!({"origin": p(50_000.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0), "name": "RP"}),
        ));
        let rt = id(&run(
            &mut s,
            "create_roof_type",
            json!({"name": "Roof 250", "thickness": 250, "material": mat}),
        ));
        let roof = id(&run(
            &mut s,
            "create_roof",
            json!({"points": [{"x":0,"y":0},{"x":6000,"y":0},{"x":6000,"y":4000},{"x":0,"y":4000}],
                   "level": l2, "overhang": 300, "slope": 0.5, "roof_type": rt, "name": "Hip"}),
        ));
        let xroof = id(&run(
            &mut s,
            "create_roof",
            json!({"profile": [p(40_000.0, 0.0, 0.0), p(43_000.0, 0.0, 1500.0), p(46_000.0, 0.0, 0.0)],
                   "extrusion_start": 0, "extrusion_end": 5000, "level": l1}),
        ));
        let ceil_t = id(&run(
            &mut s,
            "create_ceiling_type",
            json!({"name": "Board 20", "thickness": 20}),
        ));
        let ceiling = id(&run(
            &mut s,
            "create_ceiling",
            json!({"points": [{"x":0,"y":0},{"x":6000,"y":0},{"x":6000,"y":4000},{"x":0,"y":4000}],
                   "level": l1, "offset": 2700, "ceiling_type": ceil_t}),
        ));
        let stair = id(&run(
            &mut s,
            "create_stair",
            json!({"runs": [{"start": p(40_000.0, 5000.0, 0.0), "end": p(44_480.0, 5000.0, 0.0), "width": 1200}], "level": l1, "top_level": l2}),
        ));
        let railing = id(&run(
            &mut s,
            "create_railing",
            json!({"host": stair, "side": "left"}),
        ));
        let sep_lines: Vec<ElementId> = serde_json::from_value(
            run(
                &mut s,
                "create_room_separation_lines",
                json!({"points": [p(6000.0, 4000.0, 0.0), p(0.0, 4000.0, 0.0), p(0.0, 0.0, 0.0)], "level": l1}),
            )
            .output["elements"]
                .clone(),
        )
        .expect("separation lines");
        let room = id(&run(
            &mut s,
            "create_room",
            json!({"point": p(3000.0, 2500.0, 0.0), "level": l1, "name": "Office", "number": "101"}),
        ));
        let text = id(&run(
            &mut s,
            "create_text_note",
            json!({"content": "Note", "scope": {"view": view}, "origin": p(3000.0, -1500.0, 0.0)}),
        ));
        let dim = id(&run(
            &mut s,
            "create_dimension",
            json!({"references": [
                {"kind": "element", "element": wall, "anchor": "location_start"},
                {"kind": "element", "element": wall, "anchor": "location_end"}], "offset": -1000}),
        ));
        let tag = id(&run(
            &mut s,
            "create_annotation_tag",
            json!({"tagged": door, "scope": {"view": view}}),
        ));
        let mc = id(&run(
            &mut s,
            "create_model_curve",
            json!({"curves": [{"start": p(6000.0, 0.0, 0.0), "end": p(6000.0, 4000.0, 0.0)}]}),
        ));
        let mc2 = id(&run(
            &mut s,
            "create_model_curve",
            json!({"curves": [{"start": p(5000.0, 2000.0, 0.0), "end": p(7000.0, 2000.0, 0.0)}]}),
        ));
        let mc3 = id(&run(
            &mut s,
            "create_model_curve",
            json!({"curves": [{"start": p(6000.0, 4000.0, 0.0), "end": p(7000.0, 4000.0, 0.0)}]}),
        ));
        let pad = id(&run(
            &mut s,
            "create_foundation",
            json!({"kind": "isolated", "location": p(-3000.0, -3000.0, 0.0), "level": l1}),
        ));
        let sys_type = id(&run(
            &mut s,
            "create_mep_system_type",
            json!({"name": "Sanitary", "classification": "sanitary"}),
        ));
        let run_out = run(
            &mut s,
            "create_pipe",
            json!({"level": l1, "points": [p(0.0, 60_000.0, 3000.0), p(4000.0, 60_000.0, 3000.0), p(4000.0, 64_000.0, 3000.0)],
                   "size": {"diameter": 50}, "system_type": sys_type}),
        );
        let curves: Vec<ElementId> =
            serde_json::from_value(run_out.output["curves"].clone()).expect("curves");
        let (pipe, pipe2) = (curves[0], curves[1]);
        let system = id(&run(
            &mut s,
            "create_mep_system",
            json!({"system_type": sys_type, "elements": [pipe]}),
        ));
        let first = |o: Outcome| -> ElementId {
            serde_json::from_value(o.output["curves"][0].clone()).expect("curve")
        };
        let duct = first(run(
            &mut s,
            "create_duct",
            json!({"level": l1, "points": [p(0.0, 66_000.0, 3000.0), p(4000.0, 66_000.0, 3000.0)], "size": {"width": 400, "height": 200}}),
        ));
        let tray = first(run(
            &mut s,
            "create_cable_tray",
            json!({"level": l1, "points": [p(0.0, 68_000.0, 3000.0), p(4000.0, 68_000.0, 3000.0)]}),
        ));
        let conduit = first(run(
            &mut s,
            "create_conduit",
            json!({"level": l1, "points": [p(0.0, 70_000.0, 3000.0), p(4000.0, 70_000.0, 3000.0)]}),
        ));
        let flex_pipe = id(&run(
            &mut s,
            "create_flex_pipe",
            json!({"level": l1, "points": [p(4000.0, 64_000.0, 3000.0), p(4000.0, 65_000.0, 3000.0), p(4500.0, 65_500.0, 3000.0)],
                   "start_tangent": {"x": 0, "y": 1, "z": 0}, "end_tangent": {"x": 1, "y": 0, "z": 0}}),
        ));
        let flex_duct = id(&run(
            &mut s,
            "create_flex_duct",
            json!({"level": l1, "points": [p(0.0, 72_000.0, 3000.0), p(1000.0, 72_500.0, 3000.0), p(2000.0, 72_000.0, 3000.0)], "size": {"diameter": 200}}),
        ));
        let clean = boxed(&mut s, [60_000.0, 0.0, 0.0], 1000.0, 1000.0, 1000.0);
        let top = face_towards(&geometry(&s, clean), Vec3::Z);
        run(
            &mut s,
            "imprint_face",
            json!({"element": clean, "face": top, "points": [p(60_400.0, 0.0, 1000.0), p(60_400.0, 1000.0, 1000.0)]}),
        );
        let bottom = face_towards(&geometry(&s, clean), -Vec3::Z);
        run(
            &mut s,
            "erase_faces",
            json!({"element": clean, "faces": [bottom]}),
        );
        let tee_run = run(
            &mut s,
            "create_pipe",
            json!({"level": l1, "points": [p(0.0, 74_000.0, 3000.0), p(2000.0, 74_000.0, 3000.0), p(2000.0, 76_000.0, 3000.0)], "size": {"diameter": 50}}),
        );
        let tee: ElementId =
            serde_json::from_value(tee_run.output["fittings"][0].clone()).expect("elbow");
        run(&mut s, "upgrade_fitting", json!({"element": tee}));
        let ws = id(&run(&mut s, "create_workset", json!({"name": "Workset1"})));
        let ws2 = id(&run(&mut s, "create_workset", json!({"name": "Shell"})));
        let wp = id(&run(
            &mut s,
            "create_work_plane",
            json!({"host": {"level": l1}, "name": "L1 deck"}),
        ));
        check_document(s.doc()).expect("fixture is valid");
        Fx {
            s,
            l1,
            l2,
            mat,
            wt,
            ft,
            wall,
            wall2,
            door,
            window,
            floor,
            arc,
            bx,
            sheet,
            sheet_face,
            ph_old,
            ph_new,
            rel,
            view,
            opt_set,
            opt_a,
            opt_b,
            cut,
            inner,
            clean,
            fam,
            fam_type,
            fam_inst,
            door_inst,
            ct,
            col,
            bt,
            beam,
            grid,
            rp,
            rt,
            roof,
            xroof,
            ceil_t,
            ceiling,
            stair,
            railing,
            room,
            sep_lines,
            text,
            dim,
            tag,
            mc,
            mc2,
            mc3,
            pad,
            pipe,
            pipe2,
            sys_type,
            system,
            duct,
            tray,
            conduit,
            flex_pipe,
            flex_duct,
            tee,
            ws,
            ws2,
            wp,
        }
    }

    fn top(&self, e: ElementId) -> FaceId {
        face_towards(&geometry(&self.s, e), Vec3::Z)
    }
    fn side(&self, e: ElementId, d: Vec3) -> FaceId {
        face_towards(&geometry(&self.s, e), d)
    }
    /// Every element id in the fixture plus one that does not exist.
    fn all_ids(&self) -> Vec<u64> {
        let mut v: Vec<u64> = self.s.doc().elements().map(|e| e.id.0).collect();
        v.push(9999);
        v
    }
}

// ------------------------------------------------------------ 1. failures

/// Degenerate inputs, wrong / missing elements, wrong kinds: each fails
/// with its documented code and leaves the document untouched.
#[test]
fn every_command_rejects_degenerate_and_wrong_inputs_with_rollback() {
    let mut f = Fx::new();
    let (wall, floor, bx, sheet, arc) = (f.wall, f.floor, f.bx, f.sheet, f.arc);
    let (l1, l2, mat, wt, ft) = (f.l1, f.l2, f.mat, f.wt, f.ft);
    let bx_top = f.top(bx);
    let floor_side = f.side(floor, Vec3::X);
    let wall_top = f.top(wall);
    let sq = |x: f64| {
        json!([
            p(x, 0.0, 0.0),
            p(x + 1000.0, 0.0, 0.0),
            p(x + 1000.0, 1000.0, 0.0),
            p(x, 1000.0, 0.0)
        ])
    };
    let cases: Vec<(&str, Value, &str)> = vec![
        // levels
        (
            "create_level",
            json!({"name": "L1", "elevation": 500}),
            "ferro.model.duplicate_name",
        ),
        (
            "set_level_elevation",
            json!({"level": wall, "elevation": 100}),
            "ferro.model.not_a_level",
        ),
        (
            "set_level_elevation",
            json!({"level": 9999, "elevation": 100}),
            "ferro.model.not_found",
        ),
        // wall2's top is attached to L2: moving L2 below L1 inverts it.
        (
            "set_level_elevation",
            json!({"level": l2, "elevation": -100}),
            "ferro.wall.no_height",
        ),
        // rectangles / polygons / boxes
        (
            "create_rectangle",
            json!({"origin": p(0.0, 0.0, 0.0), "width": 0, "depth": 1000}),
            "ferro.geom.short_curve",
        ),
        (
            "create_rectangle",
            json!({"origin": p(0.0, 0.0, 0.0), "width": 1000, "depth": 0.49}),
            "ferro.geom.short_curve",
        ),
        (
            "create_rectangle",
            json!({"origin": p(0.0, 0.0, 0.0), "width": 1000, "depth": 1000, "level": bx}),
            "ferro.model.not_a_level",
        ),
        (
            "create_rectangle",
            json!({"origin": p(0.0, 0.0, 0.0), "width": 1000, "depth": 1000, "level": 9999}),
            "ferro.model.not_found",
        ),
        (
            "create_rectangle",
            json!({"origin": p(9_999_500.0, 0.0, 0.0), "width": 1000, "depth": 1000}),
            "ferro.model.out_of_extent",
        ),
        (
            "create_polygon",
            json!({"points": [p(0.0,0.0,0.0), p(1000.0,0.0,0.0)]}),
            "ferro.geom.degenerate",
        ),
        (
            "create_polygon",
            json!({"points": [p(0.0,0.0,0.0), p(1000.0,0.0,0.0), p(2000.0,0.0,0.0)]}),
            "ferro.geom.degenerate",
        ),
        (
            "create_polygon",
            json!({"points": [p(0.0,0.0,0.0), p(1000.0,0.0,0.0), p(1000.0,1000.0,0.1), p(0.0,1000.0,0.0)]}),
            "ferro.geom.not_planar",
        ),
        (
            "create_polygon",
            json!({"points": [p(0.0,0.0,0.0), p(1000.0,0.0,0.0), p(1000.0,0.005,0.0), p(1000.0,1000.0,0.0)]}),
            "ferro.geom.short_curve",
        ),
        (
            "create_polygon",
            json!({"points": [p(0.0,0.0,0.0), p(1000.0,0.0,0.0), p(1000.0,0.02,0.0), p(1000.0,1000.0,0.0)]}),
            "ferro.geom.short_curve",
        ),
        (
            "create_polygon",
            json!({"points": sq(0.0), "level": wall, "relative_to_level": true}),
            "ferro.model.not_a_level",
        ),
        (
            "create_box",
            json!({"origin": p(0.0,0.0,0.0), "width": 1000, "depth": 1000, "height": 0}),
            "ferro.algo.zero_distance",
        ),
        (
            "create_box",
            json!({"origin": p(0.0,0.0,0.0), "width": 1000, "depth": 1000, "height": 0.49}),
            "ferro.algo.zero_distance",
        ),
        (
            "create_box",
            json!({"origin": p(0.0,0.0,9_999_500.0), "width": 1000, "depth": 1000, "height": 1000}),
            "ferro.model.out_of_extent",
        ),
        // push / pull
        (
            "push_pull_face",
            json!({"element": bx, "face": bx_top, "distance": 0.49}),
            "ferro.algo.zero_distance",
        ),
        (
            "push_pull_face",
            json!({"element": bx, "face": bx_top, "distance": -0.49}),
            "ferro.algo.zero_distance",
        ),
        (
            "push_pull_face",
            json!({"element": bx, "face": 9999, "distance": 100}),
            "ferro.topo.not_found",
        ),
        (
            "push_pull_face",
            json!({"element": 9999, "face": 1, "distance": 100}),
            "ferro.model.not_found",
        ),
        (
            "push_pull_face",
            json!({"element": bx, "face": bx_top, "distance": -2000}),
            "ferro.algo.collapse",
        ),
        (
            "push_pull_face",
            json!({"element": bx, "face": bx_top, "distance": -2500}),
            "ferro.algo.collapse",
        ),
        (
            "push_pull_face",
            json!({"element": l1, "face": 1, "distance": 100}),
            "ferro.model.no_geometry",
        ),
        (
            "push_pull_face",
            json!({"element": mat, "face": 1, "distance": 100}),
            "ferro.model.no_geometry",
        ),
        (
            "push_pull_face",
            json!({"element": floor, "face": floor_side, "distance": 100}),
            "ferro.ops.unsupported_push_pull",
        ),
        (
            "push_pull_face",
            json!({"element": wall, "face": wall_top, "distance": -3000}),
            "ferro.wall.no_height",
        ),
        (
            "push_pull_face",
            json!({"element": wall, "face": wall_top, "distance": 500, "new_start_face": true}),
            "ferro.model.wrong_type",
        ),
        (
            "push_pull_face",
            json!({"element": bx, "face": bx_top, "distance": 1e7}),
            "ferro.model.out_of_extent",
        ),
        // edits
        (
            "move_elements",
            json!({"elements": [l1], "vector": p(0.0,0.0,100.0)}),
            "ferro.model.not_movable",
        ),
        (
            "move_elements",
            json!({"elements": [mat], "vector": p(100.0,0.0,0.0)}),
            "ferro.model.not_movable",
        ),
        (
            "move_elements",
            json!({"elements": [wt], "vector": p(100.0,0.0,0.0)}),
            "ferro.model.not_movable",
        ),
        (
            "move_elements",
            json!({"elements": [bx, 9999], "vector": p(100.0,0.0,0.0)}),
            "ferro.model.not_found",
        ),
        (
            "move_elements",
            json!({"elements": [bx], "vector": p(1e7,0.0,0.0)}),
            "ferro.model.out_of_extent",
        ),
        (
            "move_elements",
            json!({"elements": [wall], "vector": p(1e7,0.0,0.0)}),
            "ferro.model.out_of_extent",
        ),
        (
            "rotate_elements",
            json!({"elements": [l1], "center": p(0.0,0.0,0.0), "angle": 0.5}),
            "ferro.model.not_movable",
        ),
        (
            "rotate_elements",
            json!({"elements": [9999], "center": p(0.0,0.0,0.0), "angle": 0.5}),
            "ferro.model.not_found",
        ),
        (
            "copy_elements",
            json!({"elements": [bx], "vector": p(100.0,0.0,0.0), "count": 0}),
            "ferro.ops.invalid_count",
        ),
        (
            "copy_elements",
            json!({"elements": [bx], "vector": p(100.0,0.0,0.0), "count": 1001}),
            "ferro.ops.invalid_count",
        ),
        (
            "copy_elements",
            json!({"elements": [9999], "vector": p(100.0,0.0,0.0)}),
            "ferro.model.not_found",
        ),
        (
            "copy_elements",
            json!({"elements": [l1], "vector": p(100.0,0.0,0.0)}),
            "ferro.model.not_movable",
        ),
        (
            "copy_elements",
            json!({"elements": [bx], "vector": p(5e6,0.0,0.0), "count": 3}),
            "ferro.model.out_of_extent",
        ),
        (
            "delete_elements",
            json!({"elements": [9999]}),
            "ferro.model.not_found",
        ),
        (
            "delete_elements",
            json!({"elements": [bx, 9999]}),
            "ferro.model.not_found",
        ),
        (
            "delete_elements",
            json!({"elements": [wt]}),
            "ferro.model.type_in_use",
        ),
        (
            "delete_elements",
            json!({"elements": [ft]}),
            "ferro.model.type_in_use",
        ),
        // data
        (
            "set_name",
            json!({"element": 9999, "name": "x"}),
            "ferro.model.not_found",
        ),
        (
            "set_parameter",
            json!({"element": bx, "key": "nokey", "value": {"type": "number", "value": 1}}),
            "ferro.model.invalid_parameter_key",
        ),
        (
            "set_parameter",
            json!({"element": bx, "key": "ferro.form.volume", "value": {"type": "number", "value": 1}}),
            "ferro.model.read_only_parameter",
        ),
        (
            "set_parameter",
            json!({"element": 9999, "key": "acme.x.y", "value": {"type": "number", "value": 1}}),
            "ferro.model.not_found",
        ),
        (
            "set_parameter",
            json!({"element": bx, "key": "acme.x.y", "value": {"type": "element_ref", "value": 9999}}),
            "ferro.model.not_found",
        ),
        (
            "set_category",
            json!({"element": bx, "category": "levels"}),
            "ferro.model.invalid_category",
        ),
        (
            "set_category",
            json!({"element": wall, "category": "walls"}),
            "ferro.model.not_a_form",
        ),
        (
            "set_category",
            json!({"element": 9999, "category": "walls"}),
            "ferro.model.not_found",
        ),
        (
            "set_geometry_source",
            json!({"element": l1, "source": "direct"}),
            "ferro.model.no_geometry",
        ),
        (
            "set_geometry_source",
            json!({"element": bx, "source": "parametric"}),
            "ferro.model.not_recognised",
        ),
        (
            "set_geometry_source",
            json!({"element": 9999, "source": "direct"}),
            "ferro.model.not_found",
        ),
        // materials and types
        (
            "set_material",
            json!({"material": wall, "color": "#ffffff"}),
            "ferro.model.not_a_material",
        ),
        (
            "set_material",
            json!({"material": 9999, "color": "#ffffff"}),
            "ferro.model.not_found",
        ),
        (
            "set_material",
            json!({"material": mat, "color": "red"}),
            "ferro.model.invalid_color",
        ),
        (
            "set_material",
            json!({"material": mat, "roughness": 1.5}),
            "ferro.model.invalid_material",
        ),
        (
            "set_material",
            json!({"material": mat, "thermal": {"conductivity_w_mk": -1}}),
            "ferro.model.invalid_material",
        ),
        (
            "set_material",
            json!({"material": mat, "thermal": {"conductivity": 1}}),
            "ferro.model.invalid_material",
        ),
        (
            "set_material",
            json!({"material": mat, "thermal": 3}),
            "ferro.model.invalid_material",
        ),
        (
            "set_parameter_definition",
            json!({"key": "bad key", "data_type": "text"}),
            "ferro.model.invalid_parameter_key",
        ),
        (
            "set_parameter_definition",
            json!({"key": "ferro.common.comments", "data_type": "text"}),
            "ferro.model.builtin_parameter_definition",
        ),
        (
            "set_parameter_definition",
            json!({"key": "acme.x.y", "data_type": "text", "ifc": {"property_set": " ", "property": "P"}}),
            "ferro.model.invalid_parameter_definition",
        ),
        (
            "create_material",
            json!({"name": "Concrete", "color": "#ffffff"}),
            "ferro.model.duplicate_name",
        ),
        (
            "create_material",
            json!({"name": "Bad", "color": "#12345"}),
            "ferro.model.invalid_color",
        ),
        (
            "create_material",
            json!({"name": "Bad", "color": "#gg0000"}),
            "ferro.model.invalid_color",
        ),
        (
            "create_material",
            json!({"name": "Bad", "color": "#ééé"}),
            "ferro.model.invalid_color",
        ),
        (
            "create_wall_type",
            json!({"name": "Ext 300", "thickness": 100}),
            "ferro.model.duplicate_name",
        ),
        (
            "create_wall_type",
            json!({"name": "T0", "thickness": 0.49}),
            "ferro.model.invalid_structure",
        ),
        (
            "create_wall_type",
            json!({"name": "T0"}),
            "ferro.model.invalid_structure",
        ),
        (
            "create_wall_type",
            json!({"name": "T0", "layers": []}),
            "ferro.model.invalid_structure",
        ),
        (
            "create_wall_type",
            json!({"name": "T0", "layers": [{"function": "structure", "thickness": -10}, {"function": "finish", "thickness": 300}]}),
            "ferro.model.invalid_structure",
        ),
        (
            "create_wall_type",
            json!({"name": "T0", "thickness": 100, "material": wall}),
            "ferro.model.not_a_material",
        ),
        (
            "create_wall_type",
            json!({"name": "T0", "thickness": 100, "material": 9999}),
            "ferro.model.not_found",
        ),
        (
            "create_floor_type",
            json!({"name": "Slab 250", "thickness": 100}),
            "ferro.model.duplicate_name",
        ),
        (
            "create_floor_type",
            json!({"name": "F0", "thickness": 0}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_wall_type",
            json!({"wall_type": ft, "thickness": 100}),
            "ferro.model.wrong_type",
        ),
        (
            "set_wall_type",
            json!({"wall_type": 9999, "thickness": 100}),
            "ferro.model.not_found",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "layers": []}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_wall_type",
            json!({"wall_type": wt, "thickness": 0.49}),
            "ferro.model.invalid_structure",
        ),
        (
            "set_floor_type",
            json!({"floor_type": wt, "thickness": 100}),
            "ferro.model.wrong_type",
        ),
        (
            "set_floor_type",
            json!({"floor_type": ft, "name": "  "}),
            "ferro.model.invalid_name",
        ),
        // walls
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(0.0,0.0,0.0)}),
            "ferro.geom.short_curve",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(0.49,0.0,0.0)}),
            "ferro.geom.short_curve",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(0.0,0.0,3000.0)}),
            "ferro.geom.short_curve",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(1000.0,0.0,0.0), "height": 0}),
            "ferro.wall.no_height",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(1000.0,0.0,0.0), "height": 0.49}),
            "ferro.wall.no_height",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(1000.0,0.0,0.0), "wall_type": ft}),
            "ferro.model.wrong_type",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(1000.0,0.0,0.0), "wall_type": 9999}),
            "ferro.model.not_found",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(1000.0,0.0,0.0), "level": bx}),
            "ferro.model.not_a_level",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(1000.0,0.0,0.0), "top_level": bx}),
            "ferro.model.not_a_level",
        ),
        (
            "create_wall",
            json!({"start": p(0.0,0.0,0.0), "end": p(1000.0,0.0,0.0), "level": l2, "top_level": l1}),
            "ferro.wall.no_height",
        ),
        (
            "create_wall",
            json!({"start": p(9_999_000.0,0.0,0.0), "end": p(10_000_500.0,0.0,0.0)}),
            "ferro.model.out_of_extent",
        ),
        (
            "create_walls",
            json!({"points": [p(0.0,0.0,0.0)]}),
            "ferro.geom.degenerate",
        ),
        (
            "create_walls",
            json!({"points": [p(0.0,0.0,0.0), p(1000.0,0.0,0.0)], "closed": true}),
            "ferro.geom.degenerate",
        ),
        (
            "create_walls",
            json!({"points": [p(0.0,0.0,0.0), p(1000.0,0.0,0.0), p(1000.0,0.005,0.0)]}),
            "ferro.geom.short_curve",
        ),
        (
            "create_arc_wall",
            json!({"start": p(0.0,0.0,0.0), "mid": p(500.0,0.0,0.0), "end": p(1000.0,0.0,0.0)}),
            "ferro.geom.degenerate",
        ),
        (
            "create_arc_wall",
            json!({"start": p(0.0,0.0,0.0), "mid": p(0.0,0.0,0.0), "end": p(1000.0,0.0,0.0)}),
            "ferro.geom.degenerate",
        ),
        (
            "set_wall_height",
            json!({"wall": wall, "height": 0}),
            "ferro.wall.no_height",
        ),
        (
            "set_wall_height",
            json!({"wall": wall, "height": -100}),
            "ferro.wall.no_height",
        ),
        (
            "set_wall_height",
            json!({"wall": bx, "height": 1000}),
            "ferro.model.not_a_wall",
        ),
        (
            "set_wall_height",
            json!({"wall": 9999, "height": 1000}),
            "ferro.model.not_found",
        ),
        // the door is 2100 high: a 2 m wall no longer holds it.
        (
            "set_element_type",
            json!({"element": wall, "element_type": ft}),
            "ferro.model.wrong_type",
        ),
        (
            "set_element_type",
            json!({"element": floor, "element_type": wt}),
            "ferro.model.wrong_type",
        ),
        (
            "set_element_type",
            json!({"element": bx, "element_type": wt}),
            "ferro.model.wrong_type",
        ),
        (
            "set_element_type",
            json!({"element": wall, "element_type": 9999}),
            "ferro.model.not_found",
        ),
        (
            "set_element_type",
            json!({"element": wall, "element_type": mat}),
            "ferro.model.wrong_type",
        ),
        // floors
        (
            "create_floor",
            json!({"points": [{"x":0,"y":0},{"x":1000,"y":0}]}),
            "ferro.geom.degenerate",
        ),
        (
            "create_floor",
            json!({"points": [{"x":0,"y":0},{"x":1000,"y":0},{"x":2000,"y":0}]}),
            // Same code as create_polygon (M5-15.12).
            "ferro.geom.degenerate",
        ),
        (
            "create_floor",
            json!({"points": [{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":0.005},{"x":0,"y":1000}]}),
            "ferro.geom.short_curve",
        ),
        (
            "create_floor",
            json!({"points": [{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":1000}], "floor_type": wt}),
            "ferro.model.wrong_type",
        ),
        (
            "create_floor",
            json!({"points": [{"x":0,"y":0},{"x":1000,"y":0},{"x":1000,"y":1000}], "level": bx}),
            "ferro.model.not_a_level",
        ),
        (
            "set_floor",
            json!({"floor": floor, "points": [{"x":0,"y":0},{"x":1000,"y":0}]}),
            "ferro.geom.degenerate",
        ),
        (
            "set_floor",
            json!({"floor": wall, "offset": 100}),
            "ferro.model.not_a_floor",
        ),
        (
            "set_floor",
            json!({"floor": 9999, "offset": 100}),
            "ferro.model.not_found",
        ),
        // openings
        (
            "create_opening",
            json!({"wall": bx, "kind": "door", "position": 500}),
            "ferro.model.not_a_wall",
        ),
        (
            "create_opening",
            json!({"wall": 9999, "kind": "door", "position": 500}),
            "ferro.model.not_found",
        ),
        (
            "create_opening",
            json!({"wall": arc, "kind": "window", "position": 99999}),
            "ferro.opening.outside_host",
        ),
        (
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 5900}),
            "ferro.opening.outside_host",
        ),
        (
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": -500}),
            "ferro.opening.outside_host",
        ),
        (
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 1600}),
            "ferro.opening.overlap",
        ),
        (
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 3000, "height": 3500}),
            "ferro.opening.too_tall",
        ),
        (
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 3000, "width": 0}),
            "ferro.opening.too_small",
        ),
        (
            "create_opening",
            json!({"wall": wall, "kind": "door", "position": 3000, "width": -900}),
            "ferro.opening.too_small",
        ),
        (
            "set_opening",
            json!({"opening": wall, "width": 100}),
            "ferro.model.not_an_opening",
        ),
        (
            "set_opening",
            json!({"opening": 9999, "width": 100}),
            "ferro.model.not_found",
        ),
        (
            "set_wall",
            json!({"wall": wall, "start": p(0.0,0.0,0.0)}),
            "ferro.model.invalid_location",
        ),
        (
            "set_wall",
            json!({"wall": wall, "start": p(0.0,0.0,0.0), "end": p(0.0,0.0,0.0)}),
            "ferro.geom.short_curve",
        ),
        (
            "set_wall",
            json!({"wall": wall, "top_level": bx}),
            "ferro.model.not_a_level",
        ),
        (
            "set_wall",
            json!({"wall": floor, "height": 1000}),
            "ferro.model.not_a_wall",
        ),
        (
            "set_wall",
            json!({"wall": wall, "height": -5}),
            "ferro.wall.no_height",
        ),
        // Forms
        (
            "imprint_face",
            json!({"element": wall, "face": 1, "points": [p(0.0,0.0,0.0), p(1.0,0.0,0.0)]}),
            "ferro.model.not_a_form",
        ),
        (
            "imprint_face",
            json!({"element": bx, "face": 9999, "points": [p(10_500.0,500.0,2000.0), p(11_000.0,500.0,2000.0)]}),
            "ferro.topo.not_found",
        ),
        (
            "create_circle",
            json!({"center": p(0.0,0.0,0.0), "radius": 0}),
            "ferro.geom.short_curve",
        ),
        (
            "create_circle",
            json!({"center": p(0.0,0.0,0.0), "radius": 0.49}),
            "ferro.geom.short_curve",
        ),
        (
            "create_circle",
            json!({"center": p(0.0,0.0,0.0), "radius": 100, "normal": p(0.0,0.0,0.0)}),
            "ferro.geom.degenerate",
        ),
        (
            "create_circle",
            json!({"center": p(0.0,0.0,0.0), "radius": 100, "element": wall, "face": 1}),
            "ferro.model.not_a_form",
        ),
        (
            "create_circle",
            json!({"center": p(0.0,0.0,0.0), "radius": 100, "level": bx}),
            "ferro.model.not_a_level",
        ),
        (
            "offset_face",
            json!({"element": bx, "face": bx_top, "distance": 0}),
            "ferro.geom.short_curve",
        ),
        (
            "offset_face",
            json!({"element": bx, "face": bx_top, "distance": 0.49}),
            "ferro.geom.short_curve",
        ),
        (
            "offset_face",
            json!({"element": bx, "face": bx_top, "distance": -100}),
            "ferro.geom.short_curve",
        ),
        (
            "offset_face",
            json!({"element": bx, "face": bx_top, "distance": 1000}),
            "ferro.geom.offset_too_large",
        ),
        (
            "offset_face",
            json!({"element": wall, "face": 1, "distance": 10}),
            "ferro.model.not_a_form",
        ),
        (
            "move_geometry",
            json!({"element": bx, "vector": p(100.0,0.0,0.0)}),
            "ferro.ops.nothing_selected",
        ),
        (
            "move_geometry",
            json!({"element": bx, "edges": [9999], "vector": p(100.0,0.0,0.0)}),
            "ferro.topo.not_found",
        ),
        (
            "move_geometry",
            json!({"element": bx, "faces": [9999], "vector": p(100.0,0.0,0.0)}),
            "ferro.topo.not_found",
        ),
        (
            "move_geometry",
            json!({"element": bx, "faces": [bx_top], "vector": p(0.0,0.0,-2000.0)}),
            "ferro.geom.degenerate",
        ),
        (
            "move_geometry",
            json!({"element": bx, "faces": [bx_top], "vector": p(0.0,0.0,-3000.0)}),
            "ferro.algo.collapse",
        ),
        (
            "move_geometry",
            json!({"element": wall, "faces": [1], "vector": p(0.0,0.0,100.0)}),
            "ferro.model.not_a_form",
        ),
        (
            "rotate_geometry",
            json!({"element": bx, "faces": [bx_top], "center": p(0.0,0.0,0.0), "axis": p(0.0,0.0,0.0), "angle": 0.5}),
            "ferro.geom.degenerate",
        ),
        (
            "rotate_geometry",
            json!({"element": bx, "center": p(0.0,0.0,0.0), "angle": 0.5}),
            "ferro.ops.nothing_selected",
        ),
        (
            "scale_geometry",
            json!({"element": bx, "faces": [bx_top], "center": p(0.0,0.0,0.0), "factor": 0.0}),
            "ferro.ops.invalid_scale",
        ),
        (
            "scale_geometry",
            json!({"element": bx, "faces": [bx_top], "center": p(0.0,0.0,0.0)}),
            "ferro.ops.invalid_scale",
        ),
        (
            "scale_elements",
            json!({"elements": [bx], "center": p(0.0,0.0,0.0)}),
            "ferro.ops.invalid_scale",
        ),
        (
            "scale_elements",
            json!({"elements": [bx], "center": p(0.0,0.0,0.0), "factor": 0}),
            "ferro.ops.invalid_scale",
        ),
        (
            "scale_elements",
            json!({"elements": [bx], "center": p(0.0,0.0,0.0), "factors": [1, 1, 0]}),
            "ferro.ops.invalid_scale",
        ),
        (
            "scale_elements",
            json!({"elements": [wall], "center": p(0.0,0.0,0.0), "factor": 2}),
            "ferro.ops.not_scalable",
        ),
        (
            "scale_elements",
            json!({"elements": [9999], "center": p(0.0,0.0,0.0), "factor": 2}),
            "ferro.model.not_found",
        ),
        (
            "scale_elements",
            json!({"elements": [bx], "center": p(0.0,0.0,0.0), "factor": 1e4}),
            "ferro.model.out_of_extent",
        ),
        (
            "erase_edges",
            json!({"element": bx, "edges": [9999]}),
            "ferro.topo.not_found",
        ),
        (
            "erase_edges",
            json!({"element": wall, "edges": [1]}),
            "ferro.model.not_a_form",
        ),
        (
            "erase_faces",
            json!({"element": bx, "faces": [9999]}),
            "ferro.topo.not_found",
        ),
        (
            "soften_edges",
            json!({"element": bx, "edges": [9999]}),
            "ferro.topo.not_found",
        ),
        (
            "soften_edges",
            json!({"element": wall, "edges": [1]}),
            "ferro.model.not_a_form",
        ),
        (
            "soften_edges",
            json!({"element": bx, "edges": []}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "hide_edges",
            json!({"element": bx, "edges": [9999]}),
            "ferro.topo.not_found",
        ),
        (
            "merge_coplanar_faces",
            json!({"element": floor}),
            "ferro.model.not_a_form",
        ),
        (
            "merge_coplanar_faces",
            json!({"element": bx, "faces": [9999]}),
            "ferro.topo.not_found",
        ),
        (
            "create_faces",
            json!({"element": bx}),
            "ferro.kernel.empty_result",
        ),
        (
            "erase_faces",
            json!({"element": floor, "faces": [1]}),
            "ferro.model.not_a_form",
        ),
        (
            "erase_faces",
            json!({"element": sheet, "faces": [9999]}),
            "ferro.topo.not_found",
        ),
        (
            "create_option_set",
            json!({"name": "Roof"}),
            "ferro.model.duplicate_name",
        ),
        (
            "set_option_set",
            json!({"set": f.opt_a, "name": "x"}),
            "ferro.model.not_an_option_set",
        ),
        (
            "delete_option_set",
            json!({"set": wall}),
            "ferro.model.not_an_option_set",
        ),
        (
            "create_design_option",
            json!({"set": f.opt_set, "name": ""}),
            "ferro.model.invalid_name",
        ),
        (
            "set_design_option",
            json!({"option": f.opt_a, "is_primary": false}),
            "ferro.model.primary_required",
        ),
        (
            "set_design_option",
            json!({"option": f.opt_b, "changes": [{"op": "set", "path": "/project/name", "value": "x"}]}),
            "ferro.model.invalid_option_layer",
        ),
        (
            "delete_design_option",
            json!({"option": f.opt_a}),
            "ferro.model.option_is_primary",
        ),
        (
            "accept_design_option",
            json!({"option": f.opt_set}),
            "ferro.model.not_a_design_option",
        ),
        (
            "apply_changes",
            json!({"changes": [{"op": "remove", "path": "elements"}]}),
            "ferro.change.bad_path",
        ),
        // relationships and joins (M5-5.2)
        (
            "set_relationship",
            json!({"relationship": "x", "reverse": true}),
            "ferro.model.invalid_uid",
        ),
        (
            "set_relationship",
            json!({"relationship": f.rel.clone(), "elements": [wall, wall]}),
            "ferro.model.invalid_relationship",
        ),
        (
            "create_relationship",
            json!({"kind": "join", "elements": [f.door, bx]}),
            "ferro.model.invalid_relationship",
        ),
        // booleans (M5-16); the fixture's kernel answers only apart operands
        (
            "subtract_forms",
            json!({"target": bx, "cutter": bx}),
            "ferro.ops.same_element",
        ),
        (
            "subtract_forms",
            json!({"target": bx, "cutter": wall}),
            "ferro.model.not_a_form",
        ),
        (
            "subtract_forms",
            json!({"target": bx, "cutter": sheet}),
            "ferro.kernel.not_solid",
        ),
        (
            "subtract_forms",
            json!({"target": bx, "cutter": 9999}),
            "ferro.model.not_found",
        ),
        (
            "split_forms",
            json!({"target": bx, "other": bx}),
            "ferro.ops.same_element",
        ),
        (
            "split_forms",
            json!({"target": bx, "other": wall}),
            "ferro.model.not_a_form",
        ),
        (
            "split_forms",
            json!({"target": bx, "other": sheet}),
            "ferro.kernel.not_solid",
        ),
        (
            "intersect_faces",
            json!({"target": bx, "other": bx}),
            "ferro.ops.same_element",
        ),
        (
            "intersect_faces",
            json!({"target": bx, "other": wall}),
            "ferro.model.not_a_form",
        ),
        (
            "intersect_faces",
            json!({"target": bx, "other": sheet}),
            "ferro.kernel.not_solid",
        ),
        (
            "chamfer_edges",
            json!({"element": bx, "edges": [], "distance": 50}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "chamfer_edges",
            json!({"element": bx, "edges": [53], "distance": 0}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "chamfer_edges",
            json!({"element": wall, "edges": [53], "distance": 50}),
            "ferro.model.not_a_form",
        ),
        (
            "chamfer_edges",
            json!({"element": bx, "edges": [99999], "distance": 50}),
            "ferro.kernel.failed",
        ),
        (
            "fillet_edges",
            json!({"element": bx, "edges": [], "radius": 50}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "fillet_edges",
            json!({"element": bx, "edges": [53], "radius": 0}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "fillet_edges",
            json!({"element": wall, "edges": [53], "radius": 50}),
            "ferro.model.not_a_form",
        ),
        (
            "fillet_edges",
            json!({"element": bx, "edges": [99999], "radius": 50}),
            "ferro.kernel.failed",
        ),
        (
            "thicken_faces",
            json!({"element": bx, "faces": [], "distance": 50}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "thicken_faces",
            json!({"element": bx, "faces": [5], "distance": 0}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "thicken_faces",
            json!({"element": wall, "faces": [5], "distance": 50}),
            "ferro.model.not_a_form",
        ),
        (
            "thicken_faces",
            json!({"element": bx, "faces": [99999], "distance": 50}),
            "ferro.kernel.failed",
        ),
        (
            "follow_me",
            json!({"element": bx, "face": 99999, "path": {"edges": [53]}}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "follow_me",
            json!({"element": bx, "face": 29, "path": {"edges": []}}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "follow_me",
            json!({"element": bx, "face": 29, "path": {"edges": [99999]}}),
            "ferro.model.invalid_parameter_value",
        ),
        (
            "follow_me",
            json!({"element": bx, "face": 29, "path": {"curve": wall}}),
            "ferro.model.wrong_type",
        ),
        (
            "follow_me",
            json!({"element": wall, "face": 29, "path": {"edges": [53]}}),
            "ferro.model.not_a_form",
        ),
        (
            "outer_shell",
            json!({"target": bx, "other": bx}),
            "ferro.ops.same_element",
        ),
        (
            "outer_shell",
            json!({"target": wall}),
            "ferro.model.not_a_form",
        ),
        (
            "outer_shell",
            json!({"target": bx, "other": sheet}),
            "ferro.kernel.not_solid",
        ),
        (
            "outer_shell",
            json!({"target": sheet}),
            "ferro.kernel.not_solid",
        ),
        (
            "unite_forms",
            json!({"target": bx, "other": bx}),
            "ferro.ops.same_element",
        ),
        (
            "unite_forms",
            json!({"target": bx, "other": wall}),
            "ferro.model.not_a_form",
        ),
        (
            "unite_forms",
            json!({"target": bx, "other": sheet}),
            "ferro.kernel.not_solid",
        ),
        (
            "intersect_forms",
            json!({"target": bx, "other": bx}),
            "ferro.ops.same_element",
        ),
        (
            "intersect_forms",
            json!({"target": bx, "other": sheet}),
            "ferro.kernel.not_solid",
        ),
        (
            "intersect_forms",
            json!({"target": bx, "other": 9999}),
            "ferro.model.not_found",
        ),
        // MEP (ADR 0019)
        (
            "create_pipe",
            json!({"points": [p(0.0, 80_000.0, 0.0)]}),
            "ferro.mep.invalid_curve",
        ),
        (
            "create_pipe",
            json!({"points": [p(0.0, 80_000.0, 0.0), p(0.3, 80_000.0, 0.0)]}),
            "ferro.mep.curve_too_short",
        ),
        (
            "create_pipe",
            json!({"points": [p(0.0, 80_000.0, 0.0), p(1000.0, 80_000.0, 0.0)], "size": {"diameter": 5000}}),
            "ferro.mep.size_out_of_range",
        ),
        (
            "create_pipe",
            json!({"points": [p(0.0, 80_000.0, 0.0), p(1000.0, 80_000.0, 0.0)], "type": wt}),
            "ferro.model.wrong_type",
        ),
        (
            "create_duct",
            json!({"points": [p(0.0, 80_000.0, 0.0), p(1000.0, 80_000.0, 0.0)], "system_type": f.sys_type}),
            "ferro.mep.domain_mismatch",
        ),
        (
            "set_pipe",
            json!({"id": f.duct, "size": {"diameter": 50}}),
            "ferro.model.wrong_type",
        ),
        ("set_pipe", json!({"id": 9999}), "ferro.model.not_found"),
        (
            "create_pipe_type",
            json!({"name": "Bad", "routing": {"elbow": [{"family_type": wt}]}}),
            "ferro.mep.routing_invalid",
        ),
        (
            "create_duct_type",
            json!({"name": "Bad", "shape": "ladder"}),
            "ferro.mep.invalid_curve",
        ),
        (
            "connect_mep",
            json!({"a": {"element": f.pipe, "connector": 0}, "b": {"element": f.duct, "connector": 0}}),
            "ferro.mep.cannot_connect",
        ),
        (
            "connect_mep",
            json!({"a": {"element": f.pipe, "connector": 5}, "b": {"element": f.pipe2}}),
            "ferro.mep.not_a_connector",
        ),
        (
            "create_mep_system",
            json!({"system_type": f.sys_type, "elements": [bx]}),
            "ferro.mep.not_a_connector",
        ),
        (
            "create_mep_system",
            json!({"system_type": wt, "elements": [f.pipe]}),
            "ferro.model.wrong_type",
        ),
        (
            "create_mep_system_type",
            json!({"name": "", "classification": "vent"}),
            "ferro.model.invalid_name",
        ),
        (
            "regenerate_mep_fittings",
            json!({"elements": [bx]}),
            "ferro.model.wrong_type",
        ),
        (
            "create_work_plane",
            json!({"host": {"points": [p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0), p(2.0, 0.0, 0.0)]}}),
            "ferro.work_plane.degenerate",
        ),
        (
            "create_work_plane",
            json!({"host": {"level": bx}}),
            "ferro.model.not_a_level",
        ),
        (
            "create_work_plane",
            json!({"host": {"level": f.l1}, "name": "l1 deck"}),
            "ferro.work_plane.name_taken",
        ),
        (
            "set_work_plane",
            json!({"work_plane": bx, "offset": 10}),
            "ferro.model.wrong_type",
        ),
        (
            "set_view",
            json!({"view": f.view, "work_plane": bx}),
            "ferro.model.wrong_type",
        ),
        (
            "upgrade_fitting",
            json!({"element": f.tee}),
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "upgrade_fitting",
            json!({"element": f.pipe}),
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "downgrade_fitting",
            json!({"element": fixture_elbow(&f)}),
            "ferro.mep.fitting_not_changeable",
        ),
        (
            "downgrade_fitting",
            json!({"element": 9999}),
            "ferro.model.not_found",
        ),
    ];
    let mut failures = Vec::new();
    for (tool, args, code) in cases {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            expect_code(&mut f.s, tool, args.clone(), code)
        }));
        if r.is_err() {
            failures.push(format!("{tool} {args}"));
        }
    }
    assert!(
        failures.is_empty(),
        "failing cases:\n{}",
        failures.join("\n")
    );
}

// ------------------------------------------------- 1b. tolerance edges

/// Values just below a tolerance fail; just above succeed.
#[test]
fn tolerance_edges_accept_just_above_the_limit() {
    let mut f = Fx::new();
    let bx = f.bx;
    let top = f.top(bx);
    let ok: Vec<(&str, Value)> = vec![
        (
            "create_rectangle",
            json!({"origin": p(0.0, 20_000.0, 0.0), "width": 0.51, "depth": 1000}),
        ),
        (
            "create_box",
            json!({"origin": p(0.0, 22_000.0, 0.0), "width": 1000, "depth": 1000, "height": 0.51}),
        ),
        (
            "push_pull_face",
            json!({"element": bx, "face": top, "distance": 0.51}),
        ),
        (
            "push_pull_face",
            json!({"element": bx, "face": top, "distance": -0.51}),
        ),
        (
            "create_wall",
            json!({"start": p(0.0, 30_000.0, 0.0), "end": p(1000.0, 30_000.0, 0.0), "height": 0.51}),
        ),
        (
            "create_wall_type",
            json!({"name": "Thin", "thickness": 0.51}),
        ),
        (
            "create_floor_type",
            json!({"name": "Thin", "thickness": 0.51}),
        ),
        (
            "set_floor_type",
            json!({"floor_type": f.ft, "thickness": 0.51}),
        ),
        (
            "offset_face",
            json!({"element": bx, "face": top, "distance": 0.51}),
        ),
        // Coplanar within VERTEX_TOL: a 0.005 mm wobble is the same plane.
        (
            "create_polygon",
            json!({"points": [p(0.0,40_000.0,0.0), p(1000.0,40_000.0,0.0), p(1000.0,41_000.0,0.005), p(0.0,41_000.0,0.0)]}),
        ),
        // An edge just over 0.5 mm is allowed.
        (
            "create_polygon",
            json!({"points": [p(0.0,50_000.0,0.0), p(1000.0,50_000.0,0.0), p(1000.0,50_000.51,0.0), p(0.0,51_000.0,0.0)]}),
        ),
        (
            "create_rectangle",
            json!({"origin": p(9_998_000.0, 0.0, 0.0), "width": 1000, "depth": 1000}),
        ),
    ];
    for (tool, args) in ok {
        expect_ok(&mut f.s, tool, args);
    }
}

/// D-06 rule 3: no command may create an edge shorter than 0.5 mm. A circle
/// of radius 1 mm with 360 segments would have 0.017 mm edges.
#[test]
fn circles_never_create_edges_below_short_curve_tolerance() {
    let mut f = Fx::new();
    expect_code(
        &mut f.s,
        "create_circle",
        json!({"center": p(0.0, 60_000.0, 0.0), "radius": 1, "segments": 360}),
        "ferro.geom.short_curve",
    );
    let top = f.top(f.bx);
    expect_code(
        &mut f.s,
        "create_circle",
        json!({"center": p(11_000.0, 1000.0, 2000.0), "radius": 2, "segments": 360, "element": f.bx, "face": top}),
        "ferro.geom.short_curve",
    );
    // Segment length 2 r sin(pi / n) >= 0.5 mm is fine.
    expect_ok(
        &mut f.s,
        "create_circle",
        json!({"center": p(0.0, 60_000.0, 0.0), "radius": 100, "segments": 360}),
    );
}

/// Scaling must not shrink edges below 0.5 mm either (D-06 rule 3).
#[test]
fn scaling_never_creates_edges_below_short_curve_tolerance() {
    let mut f = Fx::new();
    // 2000 mm × 1e-4 = 0.2 mm edges.
    expect_code(
        &mut f.s,
        "scale_elements",
        json!({"elements": [f.bx], "center": p(10_000.0, 0.0, 0.0), "factor": 1e-4}),
        "ferro.geom.short_curve",
    );
    expect_ok(
        &mut f.s,
        "scale_elements",
        json!({"elements": [f.bx], "center": p(10_000.0, 0.0, 0.0), "factor": 0.001}),
    );
}

/// An offset past the middle of a face mirrors the outline through its
/// centre (same orientation, every edge reversed): it is too large, not an
/// imprint that misses the face.
#[test]
fn offset_past_the_middle_is_too_large() {
    let mut f = Fx::new();
    let top = f.top(f.bx);
    for d in [1500.0, 5000.0] {
        expect_code(
            &mut f.s,
            "offset_face",
            json!({"element": f.bx, "face": top, "distance": d}),
            "ferro.geom.offset_too_large",
        );
    }
}

/// Offsetting to within less than 0.5 mm of the opposite side would leave a
/// sliver face with short edges.
#[test]
fn offset_leaving_a_sliver_is_rejected() {
    let mut f = Fx::new();
    let top = f.top(f.bx);
    // 2000 wide: an inset of 999.9 leaves a 0.2 mm square.
    expect_code(
        &mut f.s,
        "offset_face",
        json!({"element": f.bx, "face": top, "distance": 999.9}),
        "ferro.geom.short_curve",
    );
}

/// Imprinting near existing vertices: within VERTEX_TOL a point is the
/// vertex; 0.02 mm away it is a distinct point and the 0.02 mm edge is
/// rejected.
#[test]
fn imprint_points_snap_within_vertex_tolerance() {
    let mut f = Fx::new();
    let bx = f.bx;
    let top = f.top(bx);
    // A line across the top from corner (10000,0) to the far edge, the
    // start 0.005 mm off the corner: it must be treated as the corner.
    let o = expect_ok(
        &mut f.s,
        "imprint_face",
        json!({"element": bx, "face": top, "points": [p(10_000.005, 0.0, 2000.0), p(12_000.0, 2000.0, 2000.0)]}),
    );
    let b = geometry(&f.s, bx);
    assert_eq!(b.vertex_count(), 8, "{}", o.output);
    assert_eq!(b.face_count(), 7);
    // 0.02 mm from a corner: an edge of 0.02 mm would appear.
    let mut f = Fx::new();
    let top = f.top(f.bx);
    let r = checked(
        &mut f.s,
        "imprint_face",
        json!({"element": f.bx, "face": top, "points": [p(10_000.02, 0.0, 2000.0), p(12_000.0, 2000.0, 2000.0)]}),
    );
    assert!(r.is_err(), "a 0.02 mm edge was created");
}

// ------------------------------------------------------- 1c. JSON parsing

/// Missing required arguments, wrong types or non-object arguments give a
/// clean error from `from_tool`, never a panic.
#[test]
fn bad_tool_arguments_are_clean_errors() {
    let bad: Vec<(&str, Value)> = vec![
        ("create_level", json!({"elevation": 0})),
        ("create_level", json!({"name": "L", "elevation": "3m"})),
        ("create_level", json!({"name": 5, "elevation": 0})),
        (
            "create_rectangle",
            json!({"origin": p(0.0, 0.0, 0.0), "width": null, "depth": 1}),
        ),
        (
            "create_box",
            json!({"origin": p(0.0, 0.0, 0.0), "width": 1, "depth": 1}),
        ),
        (
            "push_pull_face",
            json!({"element": -1, "face": 1, "distance": 10}),
        ),
        (
            "push_pull_face",
            json!({"element": 1.5, "face": 1, "distance": 10}),
        ),
        (
            "push_pull_face",
            json!({"element": 1, "face": 1, "distance": true}),
        ),
        (
            "move_elements",
            json!({"elements": 1, "vector": p(0.0, 0.0, 0.0)}),
        ),
        (
            "move_elements",
            json!({"elements": [1], "vector": {"x": "a"}}),
        ),
        (
            "rotate_elements",
            json!({"elements": [1], "center": p(0.0, 0.0, 0.0)}),
        ),
        (
            "copy_elements",
            json!({"elements": [1], "vector": p(0.0, 0.0, 0.0), "count": -1}),
        ),
        (
            "copy_elements",
            json!({"elements": [1], "vector": p(0.0, 0.0, 0.0), "count": 1e20}),
        ),
        (
            "set_parameter",
            json!({"element": 1, "key": "a.b.c", "value": 3}),
        ),
        (
            "set_parameter",
            json!({"element": 1, "key": "a.b.c", "value": {"type": "colour", "value": 3}}),
        ),
        (
            "set_category",
            json!({"element": 1, "category": "spaceships"}),
        ),
        (
            "set_geometry_source",
            json!({"element": 1, "source": "magic"}),
        ),
        (
            "create_wall_type",
            json!({"name": "T", "layers": [{"function": "glue", "thickness": 10}]}),
        ),
        (
            "create_wall_type",
            json!({"name": "T", "layers": [{"thickness": 10}]}),
        ),
        ("create_wall", json!({"start": p(0.0, 0.0, 0.0)})),
        (
            "create_wall",
            json!({"start": p(0.0, 0.0, 0.0), "end": p(1.0, 0.0, 0.0), "location_line": "middle"}),
        ),
        ("create_floor", json!({"points": "square"})),
        (
            "create_opening",
            json!({"wall": 1, "kind": "hatch", "position": 1}),
        ),
        ("create_opening", json!({"wall": 1, "position": 1})),
        (
            "scale_elements",
            json!({"elements": [1], "center": p(0.0, 0.0, 0.0), "factors": [1, 2]}),
        ),
        ("erase_edges", json!({"element": 1})),
        (
            "imprint_face",
            json!({"element": 1, "face": 1, "points": [1, 2]}),
        ),
        ("set_project_name", json!({"name": 5})),
        ("set_project_name", json!({"auto_pin_datums": "yes"})),
        ("set_pinned", json!({"elements": [1]})),
        ("set_pinned", json!({"elements": 1, "pinned": true})),
        ("set_pinned", json!({"pinned": false})),
        // `name` is required (null clears); a missing one used to clear the
        // name silently (M5-15.12).
        ("set_name", json!({"element": 1})),
        ("set_name", json!({"element": 1, "name": 5})),
        ("create_box", json!(null)),
        ("create_box", json!("box")),
    ];
    for (tool, args) in bad {
        assert!(
            AnyCommand::from_tool(tool, &args).is_err(),
            "{tool} {args} was accepted"
        );
    }
    assert!(AnyCommand::from_tool("", &json!({})).is_err());
    assert!(AnyCommand::from_tool("CREATE_BOX", &json!({})).is_err());
    // An argument named "command" cannot redirect to another command.
    let c = AnyCommand::from_tool(
        "set_project_name",
        &json!({"name": "x", "command": "delete_elements"}),
    )
    .expect("command key is overwritten by the tool name");
    assert_eq!(c.name(), "set_project_name");
}

/// Every tool given empty or junk arguments: no panic, either a clean
/// argument error or a clean command failure.
#[test]
fn every_tool_survives_empty_and_junk_arguments() {
    let junk = [
        json!({}),
        json!(null),
        json!([]),
        json!({"element": 9999, "elements": [9999], "face": 9999, "wall": 9999, "floor": 9999, "opening": 9999, "level": 9999}),
    ];
    for name in AnyCommand::NAMES {
        for args in &junk {
            if let Ok(cmd) = AnyCommand::from_tool(name, args) {
                let mut f = Fx::new();
                let before = snapshot(&f.s);
                if let Err(fails) = f.s.execute(cmd, &ExecContext::user()) {
                    assert!(fails.iter().all(|x| x.code.starts_with("ferro.")));
                    assert_eq!(snapshot(&f.s), before);
                }
            }
        }
    }
}

// ----------------------------------------------- 1d. wrong element kinds

/// One valid call per command (built on the fixture).
/// The fixture's elbow, between `pipe` and `pipe2`.
fn fixture_elbow(f: &Fx) -> ElementId {
    crate::model::mep::resolve::connected_to(f.s.doc(), f.pipe, 1)
        .first()
        .map(|(e, _)| *e)
        .expect("elbow")
}

fn valid_calls(f: &Fx) -> Vec<(&'static str, Value)> {
    let bx_top = f.top(f.bx);
    let wall_top = f.top(f.wall);
    let bx_edge = geometry(&f.s, f.bx).edges().next().expect("edge").0;
    let top_pts = geometry(&f.s, f.bx).face_points(bx_top).expect("top");
    let n = top_pts.len() as f64;
    let top_mid = p(
        top_pts.iter().map(|q| q.x).sum::<f64>() / n,
        top_pts.iter().map(|q| q.y).sum::<f64>() / n,
        top_pts[0].z,
    );
    let (stair_t, railing_t) = (type_of(f, f.stair), type_of(f, f.railing));
    vec![
        (
            "create_level",
            json!({"name": "L3", "elevation": 6000, "is_building_storey": false}),
        ),
        (
            "set_level_elevation",
            json!({"level": f.l2, "elevation": 3300}),
        ),
        (
            "create_rectangle",
            json!({"origin": p(0.0, -5000.0, 0.0), "width": 1000, "depth": -2000, "level": f.l2, "name": "R"}),
        ),
        (
            "create_polygon",
            json!({"points": [p(0.0,-9000.0,100.0), p(1000.0,-9000.0,100.0), p(500.0,-8000.0,100.0)], "level": f.l2, "relative_to_level": true}),
        ),
        (
            "create_box",
            json!({"origin": p(0.0, -12_000.0, 0.0), "width": -1000, "depth": 1000, "height": 500, "level": f.l1}),
        ),
        (
            "push_pull_face",
            json!({"element": f.bx, "face": bx_top, "distance": 500}),
        ),
        (
            "push_pull_face",
            json!({"element": f.bx, "face": bx_top, "distance": 300, "new_start_face": true}),
        ),
        (
            "move_elements",
            json!({"elements": [f.bx, f.wall, f.floor, f.door], "vector": p(100.0, 200.0, 0.0)}),
        ),
        (
            "rotate_elements",
            json!({"elements": [f.bx, f.wall, f.door, f.window], "center": p(0.0, 0.0, 0.0), "angle": 0.3}),
        ),
        (
            "copy_elements",
            json!({"elements": [f.wall, f.bx], "vector": p(0.0, -20_000.0, 0.0), "count": 2}),
        ),
        ("delete_elements", json!({"elements": [f.l2, f.wall]})),
        ("set_name", json!({"element": f.wall, "name": null})),
        (
            "set_parameter",
            json!({"element": f.wall, "key": "acme.notes.ref", "value": {"type": "element_ref", "value": f.floor}}),
        ),
        (
            "set_category",
            json!({"element": f.bx, "category": "walls"}),
        ),
        ("set_project_name", json!({"name": "Renamed"})),
        (
            "create_material",
            json!({"name": "Brick", "color": "a0522d", "roughness": 7.0}),
        ),
        (
            "create_wall_type",
            json!({"name": "Int 100", "thickness": 100, "material": f.mat}),
        ),
        (
            "create_floor_type",
            json!({"name": "Deck", "layers": [{"function": "finish", "thickness": 20}, {"function": "structure", "thickness": 180}]}),
        ),
        (
            "set_wall_type",
            json!({"wall_type": f.wt, "name": "Ext 340", "layers": [
                {"function": "finish", "thickness": 20, "material": f.mat},
                {"function": "structure", "thickness": 300, "material": f.mat},
                {"function": "finish", "thickness": 20}]}),
        ),
        (
            "set_floor_type",
            json!({"floor_type": f.ft, "thickness": 300, "material": f.mat}),
        ),
        (
            "create_wall",
            json!({"start": p(0.0, 20_000.0, 0.0), "end": p(0.0, 25_000.0, 0.0), "level": f.l1, "top_level": f.l2, "top_offset": -100, "base_offset": 50, "location_line": "finish_exterior"}),
        ),
        (
            "create_walls",
            json!({"points": [p(0.0,30_000.0,0.0), p(5000.0,30_000.0,0.0), p(5000.0,34_000.0,0.0)], "closed": true, "wall_type": f.wt}),
        ),
        (
            "create_arc_wall",
            json!({"start": p(0.0, 40_000.0, 0.0), "mid": p(2000.0, 42_000.0, 0.0), "end": p(4000.0, 40_000.0, 0.0), "height": 2500}),
        ),
        ("set_wall_height", json!({"wall": f.wall2, "height": 4000})),
        (
            "set_element_type",
            json!({"element": f.arc, "element_type": f.wt}),
        ),
        (
            "create_floor",
            json!({"points": [{"x":0,"y":-30_000},{"x":3000,"y":-30_000},{"x":0,"y":-27_000}], "offset": 300}),
        ),
        (
            "create_opening",
            json!({"wall": f.wall, "kind": "window", "position": 2900, "width": 600, "height": 600, "sill": 1200, "name": "W2"}),
        ),
        (
            "set_opening",
            json!({"opening": f.window, "width": 1000, "sill": 1000}),
        ),
        (
            "set_wall",
            json!({"wall": f.wall, "start": p(-500.0, 0.0, 0.0), "end": p(6000.0, 0.0, 0.0), "location_line": "core_centerline"}),
        ),
        (
            "set_floor",
            json!({"floor": f.floor, "holes": [], "offset": -50}),
        ),
        (
            "imprint_face",
            json!({"element": f.bx, "face": bx_top, "points": [p(10_500.0,500.0,2000.0), p(11_500.0,500.0,2000.0), p(11_500.0,1500.0,2000.0), p(10_500.0,1500.0,2000.0)], "closed": true}),
        ),
        (
            "create_circle",
            json!({"center": p(11_000.0, 1000.0, 2000.0), "radius": 400, "segments": 16, "element": f.bx, "face": bx_top}),
        ),
        (
            "offset_face",
            json!({"element": f.bx, "face": bx_top, "distance": 300}),
        ),
        (
            "move_geometry",
            json!({"element": f.bx, "faces": [bx_top], "vector": p(0.0, 0.0, 100.0)}),
        ),
        (
            "rotate_geometry",
            json!({"element": f.bx, "faces": [bx_top], "center": top_mid, "angle": 0.1}),
        ),
        (
            "scale_geometry",
            json!({"element": f.bx, "faces": [bx_top], "center": top_mid, "factor": 1.1}),
        ),
        (
            "scale_elements",
            json!({"elements": [f.bx, f.sheet], "center": p(0.0, 0.0, 0.0), "factors": [1.5, 1.0, 0.5]}),
        ),
        ("erase_edges", json!({"element": f.bx, "edges": [bx_edge]})),
        ("soften_edges", json!({"element": f.bx, "edges": [bx_edge]})),
        ("hide_edges", json!({"element": f.bx, "edges": [bx_edge]})),
        ("merge_coplanar_faces", json!({"element": f.clean})),
        ("create_faces", json!({"element": f.clean})),
        (
            "erase_faces",
            json!({"element": f.sheet, "faces": [f.sheet_face]}),
        ),
        ("subtract_forms", json!({"target": f.bx, "cutter": f.cut})),
        (
            "unite_forms",
            json!({"target": f.bx, "other": f.cut, "keep_other": true}),
        ),
        (
            "intersect_forms",
            json!({"target": f.bx, "other": f.inner, "keep_other": true}),
        ),
        (
            "outer_shell",
            json!({"target": f.bx, "other": f.cut, "keep_other": true}),
        ),
        ("split_forms", json!({"target": f.bx, "other": f.inner})),
        ("intersect_faces", json!({"target": f.bx, "other": f.cut})),
        (
            "chamfer_edges",
            json!({"element": f.bx, "edges": [53], "distance": 50}),
        ),
        (
            "fillet_edges",
            json!({"element": f.bx, "edges": [53], "radius": 50}),
        ),
        (
            "thicken_faces",
            json!({"element": f.bx, "faces": [5], "distance": 50}),
        ),
        (
            "follow_me",
            json!({"element": f.bx, "face": 29, "path": {"edges": [54]}}),
        ),
        (
            "follow_me",
            json!({"element": f.bx, "face": 29, "path": {"curve": f.mc}}),
        ),
        (
            "set_geometry_source",
            json!({"element": f.wall, "source": "direct"}),
        ),
        (
            "set_material",
            json!({"material": f.mat, "color": "#909090", "thermal": {"conductivity_w_mk": 1.8}}),
        ),
        (
            "set_parameter_definition",
            json!({"key": "acme.fire.rating", "data_type": "text", "description": "Fire rating"}),
        ),
        (
            "set_project_units",
            json!({"spec": "length", "unit": "m", "decimals": 2}),
        ),
        (
            "set_site_location",
            json!({"latitude": 0.28, "longitude": 1.89, "utc_offset_minutes": 420}),
        ),
        ("set_project_currency", json!({"currency": "VND"})),
        // phases (M5-23)
        (
            "create_phase",
            json!({"name": "Stage 2", "before": f.ph_new, "start_date": "2027-01-01"}),
        ),
        (
            "set_phase",
            json!({"phase": f.ph_new, "name": "Works", "position": 0, "end_date": "2027-06-30"}),
        ),
        ("delete_phase", json!({"phase": f.ph_new})),
        (
            "set_element_phase",
            json!({"elements": [f.wall], "created": f.ph_old, "demolished": f.ph_new}),
        ),
        (
            "set_renovation_status",
            json!({"elements": [f.bx, f.door], "status": "demolish"}),
        ),
        // relationships (M5-5)
        (
            "create_relationship",
            json!({"kind": "join", "elements": [f.wall2, f.bx], "phase": f.ph_new}),
        ),
        (
            "set_relationship",
            json!({"relationship": f.rel, "reverse": true}),
        ),
        ("delete_relationship", json!({"relationship": f.rel})),
        // joins (M5-5.2)
        (
            "set_wall",
            json!({"wall": f.wall2, "join_start": "disallow", "join_end": "auto"}),
        ),
        // views (M5-22)
        (
            "create_view",
            json!({"name": "L1 plan", "view_type": "plan_view", "level": f.l1, "phase": f.ph_old}),
        ),
        (
            "set_view",
            json!({"view": f.view, "hide": [f.bx], "display_style": "wireframe", "phase": f.ph_new, "work_plane": f.wp}),
        ),
        ("delete_view", json!({"view": f.view})),
        // work planes (ADR 0037)
        (
            "create_work_plane",
            json!({"host": {"reference_plane": f.rp}, "offset": 100, "view": f.view}),
        ),
        (
            "set_work_plane",
            json!({"work_plane": f.wp, "name": "Deck", "offset": 300}),
        ),
        // design options (M5-23.9) and change lists (M5-26.2)
        ("create_option_set", json!({"name": "Facade"})),
        (
            "set_option_set",
            json!({"set": f.opt_set, "name": "Roofs", "position": 0}),
        ),
        ("delete_option_set", json!({"set": f.opt_set})),
        (
            "create_design_option",
            json!({"set": f.opt_set, "name": "C", "copy_from": f.opt_b}),
        ),
        (
            "set_design_option",
            json!({"option": f.opt_b, "is_primary": true, "name": "Flat"}),
        ),
        ("delete_design_option", json!({"option": f.opt_b})),
        ("accept_design_option", json!({"option": f.opt_b})),
        (
            "apply_changes",
            json!({"changes": [{"op": "set", "path": format!("/elements/{}/name", f.s.doc().get(f.bx).map(|e| e.uid.to_string()).unwrap_or_default()), "value": "Cube"}]}),
        ),
        // a semantic push / pull on a wall (height)
        (
            "push_pull_face",
            json!({"element": f.wall, "face": wall_top, "distance": 200}),
        ),
        // pins (ADR 0008)
        (
            "set_pinned",
            json!({"elements": [f.bx, f.wall, f.l1], "pinned": true}),
        ),
        ("set_project_name", json!({"auto_pin_datums": true})),
        // mirror and align (ADR 0017)
        (
            "mirror_elements",
            json!({"elements": [f.bx, f.wall, f.door, f.floor, f.arc], "axis": {"start": p(-1000.0, 0.0, 0.0), "end": p(-1000.0, 10.0, 0.0)}}),
        ),
        (
            "mirror_elements",
            json!({"elements": [f.bx, f.wall, f.floor], "plane": {"point": p(-1000.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0)}, "copy": true}),
        ),
        (
            "align_elements",
            json!({"elements": [f.bx], "reference": {"point": p(13_000.0, 0.0, 0.0), "normal": p(1.0, 0.0, 0.0)},
                   "target_reference": {"point": p(12_000.0, 500.0, 500.0), "normal": p(1.0, 0.0, 0.0)}}),
        ),
        ("load_family", json!({"family": table_family(2)})),
        (
            "create_family_type",
            json!({"family": f.fam, "name": "1600", "values": {"Width": "1.6m"}}),
        ),
        (
            "set_family_type",
            json!({"type": f.fam_type, "values": {"Height": 800}}),
        ),
        (
            "place_family_instance",
            json!({"type": f.fam_type, "point": p(42_000.0, 0.0, 0.0), "level": f.l1, "rotation": 0.5}),
        ),
        (
            "set_family_instance",
            json!({"element": f.door_inst, "flip_facing": true, "values": {"Offset": 0}}),
        ),
        (
            "set_family_instance",
            json!({"element": f.fam_inst, "flip_hand": true}),
        ),
        (
            "create_column_type",
            json!({"name": "Round 500", "profile": {"shape": "circle", "d": 500}, "material": f.mat}),
        ),
        (
            "set_column_type",
            json!({"column_type": f.ct, "name": "HEB 320", "profile": {"shape": "i", "h": 320, "b": 300, "tw": 11.5, "tf": 20.5}}),
        ),
        (
            "create_column",
            json!({"location": p(42_000.0, 3000.0, 0.0), "level": f.l1, "height": 2800, "rotation": 0.3,
                   "category": "structural_columns", "slant_top": p(42_500.0, 3000.0, 0.0)}),
        ),
        (
            "set_column",
            json!({"column": f.col, "rotation": 0.5, "base_offset": 100, "top_offset": -50}),
        ),
        (
            "create_beam_type",
            json!({"name": "Box 200", "profile": {"shape": "box", "h": 200, "b": 100, "t": 6}}),
        ),
        (
            "set_beam_type",
            json!({"beam_type": f.bt, "profile": {"shape": "c", "h": 300, "b": 100, "t": 10}}),
        ),
        (
            "create_beam",
            json!({"start": p(40_000.0, 0.0, 0.0), "mid": p(43_000.0, 2000.0, 500.0), "end": p(46_000.0, 0.0, 1000.0),
                   "level": f.l2, "z_justification": "center", "y_justification": "right", "rotation": 0.1}),
        ),
        (
            "set_beam",
            json!({"beam": f.beam, "z_justification": "bottom", "rotation": 0.2}),
        ),
        (
            "create_grid",
            json!({"points": [p(38_000.0, 0.0, 0.0), p(44_000.0, 0.0, 0.0), p(48_000.0, 4000.0, 0.0)],
                   "extent": {"bottom": -500, "top": 9000}}),
        ),
        ("set_grid", json!({"grid": f.grid, "name": "A1"})),
        (
            "create_reference_plane",
            json!({"points": [p(50_000.0, 0.0, 0.0), p(54_000.0, 0.0, 0.0), p(50_000.0, 0.0, 3000.0)]}),
        ),
        (
            "set_reference_plane",
            json!({"reference_plane": f.rp, "name": "Axis", "half_size": {"u": 1000, "v": 2000}}),
        ),
        (
            "create_reference_line",
            json!({"origin": p(50_000.0, 1000.0, 0.0), "direction": {"x": 1, "y": 1, "z": 0}}),
        ),
        (
            "create_reference_point",
            json!({"point": p(50_000.0, 2000.0, 1500.0)}),
        ),
        // envelope (ADR 0015 §5)
        (
            "create_roof_type",
            json!({"name": "Roof 300", "layers": [
                {"function": "finish", "thickness": 20},
                {"function": "structure", "thickness": 280, "material": f.mat}]}),
        ),
        (
            "set_roof_type",
            json!({"roof_type": f.rt, "thickness": 300}),
        ),
        (
            "create_roof",
            json!({"points": [{"x":0,"y":-20_000},{"x":8000,"y":-20_000},{"x":8000,"y":-14_000},{"x":0,"y":-14_000}],
                   "edges": [{"defines_slope": true}, {"defines_slope": false}, {"defines_slope": true}, {"defines_slope": false, "overhang": 0}],
                   "slope": 0.6, "overhang": 500, "level": f.l1, "base_offset": 3000, "name": "Gable"}),
        ),
        (
            "set_roof",
            json!({"roof": f.roof, "edges": [{"defines_slope": true}, {"defines_slope": false}, {"defines_slope": true}, {"defines_slope": false}], "overhang": 600, "cut_off": 1000}),
        ),
        (
            "set_roof",
            json!({"roof": f.xroof, "extrusion_end": 6000, "base_offset": 200}),
        ),
        (
            "create_ceiling_type",
            json!({"name": "Board 15", "thickness": 15}),
        ),
        (
            "set_ceiling_type",
            json!({"ceiling_type": f.ceil_t, "thickness": 30}),
        ),
        (
            "create_ceiling",
            json!({"points": [{"x":0,"y":-30_000},{"x":4000,"y":-30_000},{"x":4000,"y":-27_000},{"x":0,"y":-27_000}],
                   "level": f.l1, "slope": {"edge": 0, "angle": 0.2}}),
        ),
        (
            "set_ceiling",
            json!({"ceiling": f.ceiling, "offset": 2600, "slope": {"edge": 1, "angle": -0.1}}),
        ),
        (
            "set_floor",
            json!({"floor": f.floor, "slope": {"edge": 0, "angle": 0.05}}),
        ),
        (
            "create_stair_type",
            json!({"name": "Concrete stair", "max_riser": 175, "min_tread": 260, "stringer_width": 50, "stringer_depth": 250}),
        ),
        (
            "create_stair",
            json!({"runs": [{"start": p(40_000.0, 9000.0, 0.0), "end": p(42_000.0, 9000.0, 0.0)}, {"start": p(42_600.0, 9600.0, 0.0), "end": p(42_600.0, 11_600.0, 0.0)}],
                   "level": f.l1, "top_level": f.l2, "riser_count": 18}),
        ),
        (
            "set_stair",
            json!({"stair": f.stair, "riser_count": 18, "run": 0, "run_width": 1000}),
        ),
        (
            "set_stair_type",
            json!({"stair_type": stair_t, "max_riser": 185, "stringer_width": 60, "stringer_depth": 240}),
        ),
        (
            "set_railing_type",
            json!({"railing_type": railing_t, "name": "Rail 1100", "height": 1100}),
        ),
        (
            "create_railing_type",
            json!({"name": "Glass 1100", "height": 1100, "baluster_spacing": 110}),
        ),
        (
            "create_railing",
            json!({"host": f.stair, "side": "right", "offset": 80}),
        ),
        (
            "set_railing",
            json!({"railing": f.railing, "offset": 100, "side": "right"}),
        ),
        (
            "create_room",
            json!({"point": p(20_000.0, 20_000.0, 0.0), "level": f.l1, "name": "Yard"}),
        ),
        (
            "set_room",
            json!({"room": f.room, "number": "A-01", "height": 2700}),
        ),
        (
            "create_room_separation_lines",
            json!({"points": [p(0.0, 6000.0, 0.0), p(6000.0, 6000.0, 0.0)], "level": f.l1}),
        ),
        (
            "create_text_note",
            json!({"content": "Ghi chú\nline 2", "scope": {"view": f.view}, "origin": p(1000.0, -2000.0, 0.0),
                   "leaders": [{"end": p(0.0, 0.0, 0.0)}], "format": {"bold": true}}),
        ),
        (
            "set_text_note",
            json!({"text_note": f.text, "content": "Changed", "format": {"italic": true, "bold": null}, "height": 3.5}),
        ),
        (
            "create_text_note_type",
            json!({"name": "7 mm", "height": 7}),
        ),
        (
            "set_text_note_type",
            json!({"text_note_type": type_of(f, f.text), "height": 3.0, "format": {"bold": true}}),
        ),
        (
            "create_dimension",
            json!({"start": p(0.0, -1000.0, 0.0), "end": p(6000.0, -1000.0, 0.0), "offset": 500}),
        ),
        (
            "set_dimension",
            json!({"dimension": f.dim, "offset": 800, "prefix": "~ "}),
        ),
        (
            "create_dimension_type",
            json!({"name": "Arch 3.5", "height": 3.5, "tick_mark": "arrow"}),
        ),
        (
            "set_dimension_type",
            json!({"dimension_type": type_of(f, f.dim), "witness_gap": 3}),
        ),
        (
            "create_annotation_tag",
            json!({"tagged": f.window, "scope": {"view": f.view}}),
        ),
        (
            "create_annotation_tags",
            json!({"view": f.view, "categories": ["doors", "windows"]}),
        ),
        (
            "set_annotation_tag",
            json!({"annotation_tag": f.tag, "leader": true, "format": {"case": "upper"}}),
        ),
        (
            "create_annotation_tag_type",
            json!({"name": "Wall tag", "tagged_category": "walls"}),
        ),
        (
            "set_annotation_tag_type",
            json!({"annotation_tag_type": type_of(f, f.tag), "frame": "box"}),
        ),
        // model curves (ADR 0014 §7)
        (
            "create_model_curve",
            json!({"curves": [{"start": p(0.0, -3000.0, 0.0), "end": p(3000.0, -3000.0, 0.0)},
                              {"start": p(3000.0, -3000.0, 0.0), "mid": p(4000.0, -2000.0, 500.0), "end": p(3000.0, -1000.0, 1000.0)}]}),
        ),
        (
            "set_model_curve",
            json!({"model_curve": f.mc, "control_points": [p(6000.0, 0.0, 0.0), p(6000.0, 2000.0, 0.0), p(5000.0, 4000.0, 0.0)], "degree": 1}),
        ),
        (
            "create_relationship",
            json!({"kind": "drive", "elements": [f.mc, f.wall2]}),
        ),
        // curve edits (ADR 0014 §7)
        ("split_curves", json!({"curves": [f.mc], "params": [0.25]})),
        // foundations (ADR 0015 §5)
        (
            "create_foundation_type",
            json!({"name": "Pad 1200", "kind": "isolated", "profile": {"shape": "rectangle", "w": 1200, "d": 1200}, "thickness": 400}),
        ),
        (
            "set_foundation_type",
            json!({"foundation_type": type_of(f, f.pad), "thickness": 700}),
        ),
        ("create_foundation", json!({"kind": "wall", "wall": f.wall})),
        (
            "set_foundation",
            json!({"foundation": f.pad, "offset": -300}),
        ),
        (
            "trim_curves",
            json!({"picks": [{"curve": f.mc, "point": p(6000.0, 3000.0, 0.0)}], "cutters": [f.mc2]}),
        ),
        (
            "extend_curves",
            json!({"curves": [f.mc], "curve_end": "end", "length": 500}),
        ),
        ("merge_curves", json!({"curves": [f.mc, f.mc3]})),
        (
            "fillet_curves",
            json!({"curves": [f.mc, f.mc2], "radius": 300, "picks": [p(6000.0, 500.0, 0.0), p(5500.0, 2000.0, 0.0)]}),
        ),
        (
            "chamfer_curves",
            json!({"curves": [f.mc, f.mc2], "distance": 300, "picks": [p(6000.0, 500.0, 0.0), p(5500.0, 2000.0, 0.0)]}),
        ),
        (
            "blend_curves",
            json!({"first": {"curve": f.mc, "end": "end"}, "second": {"curve": f.mc2, "end": "end"}}),
        ),
        ("offset_curves", json!({"curves": [f.mc], "distance": 300})),
        (
            "rebuild_curves",
            json!({"curves": [f.mc], "point_count": 5}),
        ),
        (
            "divide_curves",
            json!({"curves": [f.mc], "count": 4, "split": true}),
        ),
        // MEP (ADR 0019 §9)
        (
            "create_pipe",
            json!({"level": f.l1, "points": [p(10_000.0, 60_000.0, 3000.0), p(14_000.0, 60_000.0, 3000.0), p(14_000.0, 63_000.0, 4000.0)],
                   "size": {"diameter": 32}, "system_type": f.sys_type, "vertical_justification": "bottom"}),
        ),
        ("set_pipe", json!({"id": f.pipe2, "size": {"diameter": 40}})),
        (
            "create_pipe_type",
            json!({"name": "Copper", "from_type": type_of(f, f.pipe)}),
        ),
        (
            "set_pipe_type",
            json!({"curve_type": type_of(f, f.pipe), "name": "Steel DN"}),
        ),
        (
            "create_duct",
            json!({"level": f.l1, "points": [p(10_000.0, 66_000.0, 3000.0), p(14_000.0, 66_000.0, 3000.0), p(14_000.0, 69_000.0, 3000.0)],
                   "size": {"width": 500, "height": 250}}),
        ),
        (
            "set_duct",
            json!({"id": f.duct, "size": {"width": 500, "height": 250}}),
        ),
        (
            "create_duct_type",
            json!({"name": "Spiral", "shape": "round"}),
        ),
        (
            "set_duct_type",
            json!({"curve_type": type_of(f, f.duct), "default_size": {"width": 600, "height": 300}}),
        ),
        (
            "create_cable_tray",
            json!({"level": f.l1, "points": [p(10_000.0, 68_000.0, 3000.0), p(14_000.0, 68_000.0, 3000.0)], "size": {"width": 450, "height": 100}}),
        ),
        ("set_cable_tray", json!({"id": f.tray, "roll": 0.1})),
        (
            "create_cable_tray_type",
            json!({"name": "Channel", "shape": "channel", "thickness": 3}),
        ),
        (
            "set_cable_tray_type",
            json!({"curve_type": type_of(f, f.tray), "thickness": 2.5}),
        ),
        (
            "create_conduit",
            json!({"level": f.l1, "points": [p(10_000.0, 70_000.0, 3000.0), p(14_000.0, 70_000.0, 3000.0), p(14_000.0, 70_000.0, 5000.0)]}),
        ),
        (
            "set_conduit",
            json!({"id": f.conduit, "end": p(5000.0, 70_000.0, 3000.0)}),
        ),
        (
            "create_conduit_type",
            json!({"name": "EMT", "standard": "EMT"}),
        ),
        (
            "set_conduit_type",
            json!({"curve_type": type_of(f, f.conduit), "standard": "IMC"}),
        ),
        (
            "create_flex_pipe",
            json!({"level": f.l1, "points": [p(20_000.0, 60_000.0, 3000.0), p(21_000.0, 61_000.0, 3000.0), p(22_000.0, 60_000.0, 3000.0)]}),
        ),
        (
            "set_flex_pipe",
            json!({"id": f.flex_pipe, "size": {"diameter": 40}}),
        ),
        ("create_flex_pipe_type", json!({"name": "Braided"})),
        (
            "set_flex_pipe_type",
            json!({"curve_type": type_of(f, f.flex_pipe), "name": "Flex 2"}),
        ),
        (
            "create_flex_duct",
            json!({"level": f.l1, "points": [p(20_000.0, 72_000.0, 3000.0), p(21_000.0, 72_000.0, 3500.0)], "size": {"diameter": 250}}),
        ),
        (
            "set_flex_duct",
            json!({"id": f.flex_duct, "points": [p(0.0, 72_000.0, 3000.0), p(2000.0, 72_000.0, 3000.0)]}),
        ),
        (
            "create_flex_duct_type",
            json!({"name": "Flex Rect", "shape": "rectangular"}),
        ),
        (
            "set_flex_duct_type",
            json!({"curve_type": type_of(f, f.flex_duct), "name": "Flex R"}),
        ),
        (
            "connect_mep",
            json!({"a": {"element": f.flex_pipe, "connector": 0}, "b": {"element": f.pipe2, "connector": 1}}),
        ),
        ("create_mep_caps", json!({"elements": [f.pipe]})),
        ("regenerate_mep_fittings", json!({"elements": [f.pipe]})),
        ("upgrade_fitting", json!({"element": fixture_elbow(f)})),
        ("downgrade_fitting", json!({"element": f.tee})),
        (
            "create_mep_system_type",
            json!({"name": "Supply air", "classification": "supply_air", "abbreviation": "SA"}),
        ),
        (
            "set_mep_system_type",
            json!({"mep_system_type": f.sys_type, "abbreviation": "SN"}),
        ),
        (
            "create_mep_system",
            json!({"system_type": f.sys_type, "elements": [f.pipe2], "name": "SAN 2"}),
        ),
        (
            "set_mep_system",
            json!({"id": f.system, "name": "SAN 9", "add": [f.pipe2]}),
        ),
        // worksets (ADR 0020 §2)
        ("create_workset", json!({"name": "Site"})),
        (
            "set_workset",
            json!({"workset": f.ws2, "name": "Envelope", "visible_by_default": false, "is_default": true}),
        ),
        ("delete_workset", json!({"workset": f.ws2, "move_to": f.ws})),
        (
            "set_element_workset",
            json!({"elements": [f.bx, f.wall], "workset": f.ws2}),
        ),
    ]
}

#[test]
fn valid_calls_cover_every_command() {
    let f = Fx::new();
    let calls = valid_calls(&f);
    for name in AnyCommand::NAMES {
        assert!(
            calls.iter().any(|(t, _)| t == name),
            "{name} has no scenario"
        );
    }
}

/// ADR 0008 §2 on every command (pins as Revit): with every element of the
/// fixture pinned, each valid call either fails with `ferro.model.pinned`
/// and changes nothing, or neither moves nor deletes any element that
/// existed before. Both lists are asserted, so the test cannot pass by
/// refusing everything or by refusing nothing.
#[test]
fn pinned_fixture_refuses_moves_and_deletes_only() {
    let base = Fx::new();
    let mut f = Fx::new();
    let all: Vec<ElementId> = f.s.doc().elements().map(|e| e.id).collect();
    run(
        &mut f.s,
        "set_pinned",
        json!({"elements": all, "pinned": true}),
    );
    assert!(f.s.doc().elements().all(|e| e.pinned));
    let pinned = f.s.doc().clone();
    let mut allowed: Vec<&str> = Vec::new();
    let mut refused: Vec<&str> = Vec::new();
    for (tool, args) in valid_calls(&base) {
        f.s.replace_document(pinned.clone());
        let before = snapshot(&f.s);
        match try_run(&mut f.s, tool, args.clone()) {
            Err(fails) => {
                assert_eq!(
                    fails[0].code, "ferro.model.pinned",
                    "{tool} {args}: {fails:?}"
                );
                assert!(
                    fails[0].elements.iter().all(|e| pinned.contains(*e)),
                    "{tool}: the failure names the pinned element"
                );
                assert_eq!(snapshot(&f.s), before, "{tool}: rolled back");
                refused.push(tool);
            }
            Ok(_) => {
                for e in pinned.elements() {
                    let after = f.s.doc().get(e.id);
                    let after = after.unwrap_or_else(|| panic!("{tool} deleted pinned {}", e.id));
                    assert!(!e.pin_moved(after), "{tool} {args} moved pinned {}", e.id);
                }
                allowed.push(tool);
            }
        }
    }
    refused.sort();
    refused.dedup();
    assert_eq!(
        refused, PINNED_REFUSED,
        "calls refused with everything pinned"
    );
    assert!(
        allowed.len() > 3 * refused.len(),
        "most edits stay allowed: {allowed:?}"
    );
}

/// Valid calls refused with every fixture element pinned: they move or
/// delete a pinned element (or the host of one). Everything else in
/// `valid_calls` (parameters, types, phases, shape edits, copies, option
/// layers that do not move or delete) passes.
/// (`erase_faces` erases the sheet's only face, which deletes it;
/// `subtract_forms` deletes its cutter; `split_forms` deletes the inner box,
/// whose own piece comes out empty; this `set_wall` drags an end;
/// `regenerate_mep_fittings` replaces the pinned elbow.)
const PINNED_REFUSED: &[&str] = &[
    "align_elements",
    "delete_design_option",
    "delete_elements",
    "delete_option_set",
    "delete_phase",
    "delete_view",
    "delete_workset",
    "erase_faces",
    "merge_curves",
    "mirror_elements",
    "move_elements",
    "regenerate_mep_fittings",
    "rotate_elements",
    "set_level_elevation",
    "set_wall",
    "split_forms",
    "subtract_forms",
];

/// Each element-id argument of each command replaced by every element of
/// the fixture (every kind) and by a missing id: either a valid commit or a
/// clean `ferro.*` failure with rollback. Never a panic.
#[test]
fn every_id_argument_accepts_any_element_kind_without_panicking() {
    let id_fields = [
        "element",
        "level",
        "wall",
        "opening",
        "floor",
        "wall_type",
        "floor_type",
        "top_level",
        "material",
        "element_type",
        "phase",
        "before",
        "merge_into",
        "created",
        "demolished",
        "view",
        "set",
        "option",
        "copy_from",
        "target",
        "cutter",
        "column",
        "column_type",
        "beam",
        "beam_type",
        "grid",
        "reference_plane",
        "foundation",
        "foundation_type",
        "workset",
        "move_to",
    ];
    let base = Fx::new();
    let all = base.all_ids();
    let pristine = base.s.doc().clone();
    // Every (tool, arguments) variant, then split over threads: each runs
    // its share in its own session on the fixture document.
    let mut cases: Vec<(&str, String, Value)> = Vec::new();
    for (tool, args) in valid_calls(&base) {
        let obj = args.as_object().expect("object");
        for field in id_fields.iter().filter(|k| obj.contains_key(**k)) {
            for v in &all {
                let mut a = obj.clone();
                a.insert((*field).into(), json!(v));
                cases.push((tool, format!("{field} = {v}"), Value::Object(a)));
            }
        }
        if let Some(Value::Array(_)) = obj.get("elements") {
            for v in &all {
                let mut a = obj.clone();
                a.insert("elements".into(), json!([v]));
                cases.push((tool, format!("elements = [{v}]"), Value::Object(a)));
            }
        }
    }
    let tried = cases.len();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    // Threads take the next case as they go: case costs vary per tool.
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let (pristine, cases, next) = (&pristine, &cases, &next);
            scope.spawn(move || {
                let mut s = kernel_session();
                s.replace_document(pristine.clone());
                while let Some((tool, what, args)) =
                    cases.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        checked(&mut s, tool, args.clone()).is_ok()
                    }));
                    assert!(r.is_ok(), "{tool} with {what} panicked");
                    // Back to the fixture: undo restores the exact previous
                    // document (even after a commit that changed nothing)
                    // and keeps the session's cut cache (keyed by content,
                    // so results are the same as a fresh session).
                    if r.unwrap_or(false) && s.undo().is_none() {
                        s.replace_document(pristine.clone());
                    }
                    assert!(same_document(s.doc(), pristine), "{tool}: fixture restored");
                }
            });
        }
    });
    assert!(tried > 300, "{tried}");
}

// ------------------------------------------------------- 2. undo / redo

/// Every command: execute, undo gives the exact previous document, redo the
/// exact after state; a second undo / redo cycle is stable.
#[test]
fn undo_and_redo_restore_exact_documents_for_every_command() {
    let base = Fx::new();
    for (tool, args) in valid_calls(&base) {
        let mut f = Fx::new();
        let before = snapshot(&f.s);
        let journal = f.s.journal().len();
        expect_ok(&mut f.s, tool, args.clone());
        let after = snapshot(&f.s);
        assert_ne!(before, after, "{tool} changed nothing");
        assert_eq!(f.s.journal().len(), journal + 1);
        assert_eq!(f.s.undo_name(), Some(tool));
        f.s.undo().expect("undo");
        assert_eq!(snapshot(&f.s), before, "{tool}: undo");
        f.s.redo().expect("redo");
        assert_eq!(snapshot(&f.s), after, "{tool}: redo");
        f.s.undo().expect("undo again");
        assert_eq!(snapshot(&f.s), before, "{tool}: second undo");
        f.s.redo().expect("redo again");
        assert_eq!(snapshot(&f.s), after, "{tool}: second redo");
        // A new command after undo clears redo.
        f.s.undo();
        run(&mut f.s, "set_project_name", json!({"name": "branch"}));
        assert!(!f.s.can_redo(), "{tool}: redo survived a new command");
    }
}

/// Undoing the whole fixture history returns the empty document; redoing it
/// all returns the same document.
#[test]
fn full_history_undo_redo_roundtrip() {
    let mut f = Fx::new();
    let full = snapshot(&f.s);
    let n = f.s.journal().len();
    for _ in 0..n {
        f.s.undo().expect("undo");
    }
    assert!(f.s.doc().is_empty());
    assert!(f.s.undo().is_none());
    for _ in 0..n {
        f.s.redo().expect("redo");
    }
    assert!(f.s.redo().is_none());
    assert_eq!(snapshot(&f.s), full);
}

/// A failed command in the middle of history does not disturb undo / redo.
#[test]
fn failures_do_not_touch_redo() {
    let mut f = Fx::new();
    run(&mut f.s, "set_project_name", json!({"name": "A"}));
    f.s.undo();
    assert!(f.s.can_redo());
    expect_code(
        &mut f.s,
        "set_wall_height",
        json!({"wall": f.wall, "height": 0}),
        "ferro.wall.no_height",
    );
    assert!(f.s.can_redo(), "a failed command cleared redo");
    assert_eq!(f.s.redo_name(), Some("set_project_name"));
}

// ------------------------------------------------------- semantics

/// Moving the fixture by a vector and back gives the same geometry within
/// tolerance; rotating 4 × 90° does too.
#[test]
fn move_and_rotate_are_reversible() {
    let mut f = Fx::new();
    let els = json!([f.bx, f.wall, f.wall2, f.floor, f.arc, f.sheet]);
    let before = geometry(&f.s, f.bx).bounding_box().expect("bbox");
    expect_ok(
        &mut f.s,
        "move_elements",
        json!({"elements": els, "vector": p(1234.5, -987.25, 0.0)}),
    );
    expect_ok(
        &mut f.s,
        "move_elements",
        json!({"elements": els, "vector": p(-1234.5, 987.25, 0.0)}),
    );
    let back = geometry(&f.s, f.bx).bounding_box().expect("bbox");
    assert!(before.min.is_almost_equal(back.min) && before.max.is_almost_equal(back.max));
    let vol = geometry(&f.s, f.wall).volume();
    for _ in 0..4 {
        expect_ok(
            &mut f.s,
            "rotate_elements",
            json!({"elements": els, "center": p(3000.0, 2000.0, 0.0), "angle": std::f64::consts::FRAC_PI_2}),
        );
    }
    let back = geometry(&f.s, f.bx).bounding_box().expect("bbox");
    assert!(
        before.min.distance_to(back.min) < 1e-6 && before.max.distance_to(back.max) < 1e-6,
        "{before:?} vs {back:?}"
    );
    assert!((geometry(&f.s, f.wall).volume() - vol).abs() < 1.0);
}

/// Frozen (direct) wall: Form commands work on it, parametric ones refuse.
#[test]
fn frozen_wall_takes_form_commands_and_refuses_wall_commands() {
    let mut f = Fx::new();
    expect_ok(
        &mut f.s,
        "set_geometry_source",
        json!({"element": f.wall, "source": "direct"}),
    );
    let e = f.s.doc().get(f.wall).expect("wall");
    assert_eq!(e.geometry_source(), Some(GeometrySource::Direct));
    expect_code(
        &mut f.s,
        "set_wall_height",
        json!({"wall": f.wall, "height": 1000}),
        "ferro.model.not_a_wall",
    );
    expect_code(
        &mut f.s,
        "create_opening",
        json!({"wall": f.wall, "kind": "door", "position": 3000}),
        "ferro.model.not_a_wall",
    );
    let top = f.top(f.wall);
    expect_ok(
        &mut f.s,
        "push_pull_face",
        json!({"element": f.wall, "face": top, "distance": 300}),
    );
    expect_ok(
        &mut f.s,
        "scale_elements",
        json!({"elements": [f.wall], "center": p(0.0, 0.0, 0.0), "factor": 1.1}),
    );
    // Deleting the frozen wall's type is still refused.
    expect_code(
        &mut f.s,
        "delete_elements",
        json!({"elements": [f.wt]}),
        "ferro.model.type_in_use",
    );
}

/// Deleting levels keeps walls and floors where they were.
#[test]
fn deleting_levels_keeps_geometry_in_place() {
    let mut f = Fx::new();
    run(
        &mut f.s,
        "set_level_elevation",
        json!({"level": f.l1, "elevation": 500}),
    );
    let w2 = geometry(&f.s, f.wall2).bounding_box().expect("bbox");
    let fl = geometry(&f.s, f.floor).bounding_box().expect("bbox");
    let o = expect_ok(
        &mut f.s,
        "delete_elements",
        json!({"elements": [f.l1, f.l2]}),
    );
    assert!(o
        .warnings
        .iter()
        .all(|w| w.code == "ferro.model.reference_cleared"));
    let w2b = geometry(&f.s, f.wall2).bounding_box().expect("bbox");
    let flb = geometry(&f.s, f.floor).bounding_box().expect("bbox");
    assert!(w2.min.is_almost_equal(w2b.min) && w2.max.is_almost_equal(w2b.max));
    assert!(fl.min.is_almost_equal(flb.min) && fl.max.is_almost_equal(flb.max));
}

/// `preview` gives the same document `execute` commits, without changing
/// the session.
#[test]
fn preview_matches_execute() {
    let base = Fx::new();
    for (tool, args) in valid_calls(&base) {
        let mut f = Fx::new();
        let cmd = AnyCommand::from_tool(tool, &args).expect("args");
        let before = snapshot(&f.s);
        let (doc, _) = f.s.preview(&cmd).expect("preview");
        assert_eq!(
            snapshot(&f.s),
            before,
            "{tool}: preview changed the session"
        );
        f.s.execute(cmd, &ExecContext::user()).expect("execute");
        // Uids differ (preview uses its own id source); compare the shape.
        let strip = |d: &crate::model::Document| {
            d.elements()
                .map(|e| (e.id, e.category, e.name.clone(), e.geometry().cloned()))
                .collect::<Vec<_>>()
        };
        assert_eq!(strip(&doc), strip(f.s.doc()), "{tool}");
    }
}

/// A self-intersecting (bow-tie) outline is not a valid face or floor
/// (M5-15.10).
#[test]
fn self_intersecting_outlines_are_rejected() {
    let mut f = Fx::new();
    let bow = [(0.0, 0.0), (3000.0, 1000.0), (3000.0, 0.0), (0.0, 2000.0)];
    expect_code(
        &mut f.s,
        "create_polygon",
        json!({"points": bow.iter().map(|(x, y)| p(*x, *y + 70_000.0, 0.0)).collect::<Vec<_>>()}),
        "ferro.geom.self_intersecting_profile",
    );
    // Vertical bow-tie (any plane) and a figure eight through a repeated point.
    expect_code(
        &mut f.s,
        "create_polygon",
        json!({"points": bow.iter().map(|(x, z)| p(*x, 70_000.0, *z)).collect::<Vec<_>>()}),
        "ferro.geom.self_intersecting_profile",
    );
    let eight = [
        (0.0, 0.0),
        (1000.0, 0.0),
        (1000.0, 1000.0),
        (2000.0, 1000.0),
        (2000.0, 2000.0),
        (1000.0, 2000.0),
        (1000.0, 1000.0),
        (0.0, 1000.0),
    ];
    expect_code(
        &mut f.s,
        "create_polygon",
        json!({"points": eight.iter().map(|(x, y)| p(*x, *y + 70_000.0, 0.0)).collect::<Vec<_>>()}),
        "ferro.geom.self_intersecting_profile",
    );
    // Tolerance edge: a notch whose tip stops 1 mm short of the opposite
    // edge is simple; reaching it is not.
    let notch = |tip: f64| {
        [
            (0.0, 0.0),
            (3000.0, 0.0),
            (3000.0, 2000.0),
            (1600.0, 2000.0),
            (1500.0, tip),
            (1400.0, 2000.0),
            (0.0, 2000.0),
        ]
        .iter()
        .map(|(x, y)| p(*x, *y + 80_000.0, 0.0))
        .collect::<Vec<_>>()
    };
    expect_ok(&mut f.s, "create_polygon", json!({ "points": notch(1.0) }));
    expect_code(
        &mut f.s,
        "create_polygon",
        json!({ "points": notch(0.0) }),
        "ferro.geom.self_intersecting_profile",
    );
}

/// A self-intersecting (bow-tie) floor outline is rejected (M5-15.10), and so
/// are holes outside the outline, touching it, or overlapping each other.
#[test]
fn self_intersecting_floor_outlines_are_rejected() {
    let mut f = Fx::new();
    let xy = |pts: &[(f64, f64)]| {
        pts.iter()
            .map(|(x, y)| json!({"x": x, "y": y + 70_000.0}))
            .collect::<Vec<_>>()
    };
    let bow = [(0.0, 0.0), (3000.0, 1000.0), (3000.0, 0.0), (0.0, 2000.0)];
    expect_code(
        &mut f.s,
        "create_floor",
        json!({ "points": xy(&bow) }),
        "ferro.geom.self_intersecting_profile",
    );
    let sq = |x: f64, y: f64, s: f64| xy(&[(x, y), (x + s, y), (x + s, y + s), (x, y + s)]);
    let outer = sq(0.0, 0.0, 6000.0);
    for holes in [
        json!([sq(7000.0, 0.0, 500.0)]), // outside
        json!([sq(0.0, 1000.0, 500.0)]), // touching the outline
        json!([sq(1000.0, 1000.0, 1000.0), sq(1500.0, 1500.0, 1000.0)]), // overlapping
        json!([xy(&[
            (1000.0, 1000.0),
            (2000.0, 1300.0),
            (2000.0, 1000.0),
            (1000.0, 1600.0)
        ])]), // bow-tie hole
    ] {
        assert!(
            checked(
                &mut f.s,
                "create_floor",
                json!({"points": outer, "holes": holes})
            )
            .is_err(),
            "{holes}"
        );
    }
    expect_ok(
        &mut f.s,
        "create_floor",
        json!({"points": outer, "holes": [sq(1000.0, 1000.0, 1000.0), sq(3000.0, 3000.0, 1000.0)]}),
    );
}

/// Collinear outlines give the same code from `create_polygon` and
/// `create_floor` (M5-15.12).
#[test]
fn collinear_outlines_fail_with_the_same_code() {
    let mut f = Fx::new();
    let line = [(0.0, 0.0), (1000.0, 0.0), (2500.0, 0.0)];
    expect_code(
        &mut f.s,
        "create_polygon",
        json!({"points": line.iter().map(|(x, y)| p(*x, *y + 70_000.0, 0.0)).collect::<Vec<_>>()}),
        "ferro.geom.degenerate",
    );
    expect_code(
        &mut f.s,
        "create_floor",
        json!({"points": line.iter().map(|(x, y)| json!({"x": x, "y": y + 70_000.0})).collect::<Vec<_>>()}),
        "ferro.geom.degenerate",
    );
}

/// A closed imprint curve that crosses itself (bow-tie) is refused with the
/// self-intersection code; a closed curve repeating its first point is still
/// fine (M5-15.10).
#[test]
fn imprinting_a_bow_tie_is_refused() {
    let mut f = Fx::new();
    let e = boxed(&mut f.s, [0.0, 70_000.0, 0.0], 4000.0, 3000.0, 1000.0);
    let top = face_towards(&geometry(&f.s, e), Vec3::Z);
    expect_code(
        &mut f.s,
        "imprint_face",
        json!({"element": e, "face": top, "closed": true, "points": [
            p(1000.0, 71_000.0, 1000.0), p(3000.0, 72_000.0, 1000.0),
            p(3000.0, 71_000.0, 1000.0), p(1000.0, 72_000.0, 1000.0)]}),
        "ferro.geom.self_intersecting_profile",
    );
    expect_ok(
        &mut f.s,
        "imprint_face",
        json!({"element": e, "face": top, "closed": true, "points": [
            p(1000.0, 71_000.0, 1000.0), p(3000.0, 71_000.0, 1000.0),
            p(3000.0, 72_000.0, 1000.0), p(1000.0, 72_000.0, 1000.0),
            p(1000.0, 71_000.0, 1000.0)]}),
    );
}

/// A level-based table family; `version` 2 adds a type.
fn table_family(version: u32) -> Value {
    let mut types = vec![json!({"name": "1200", "values": {"Width": 1200}})];
    if version > 1 {
        types.push(json!({"name": "1800", "values": {"Width": 1800}}));
    }
    json!({
        "family": {
            "uid": "01934d2c-0000-7000-8000-0000000000f1",
            "name": "Table", "category": "furniture", "version": version,
            "parameters": [
                {"name": "Width", "key": "ferro.family.width", "scope": "type",
                 "data_type": {"quantity": "length"}, "default": 1200, "min": 400},
                {"name": "Height", "key": "ferro.family.height", "scope": "type",
                 "data_type": {"quantity": "length"}, "default": 750}
            ],
            "reference_planes": [
                {"name": "left", "normal": "x", "from": "center_lr", "value": "-Width / 2"},
                {"name": "right", "normal": "x", "from": "center_lr", "value": "Width / 2"},
                {"name": "top", "normal": "z", "from": "ref_level", "value": "Height"}
            ],
            "forms": [{"name": "block", "kind": "extrusion", "normal": "y",
                       "profile": [["left", "ref_level"], ["right", "ref_level"], ["right", "top"], ["left", "top"]],
                       "start": -400, "end": 400}]
        },
        "types": types
    })
}

/// The fixture's room is enclosed by two walls and two separation lines,
/// and the railing follows the stair.
#[test]
fn fixture_room_and_railing_regenerate() {
    let f = Fx::new();
    let b = crate::model::room::room_boundary_of(f.s.doc(), f.room).expect("enclosed");
    assert!(b.bounding.contains(&f.wall) && b.bounding.contains(&f.wall2));
    assert!(f.sep_lines.iter().all(|l| b.bounding.contains(l)));
    assert!(geometry(&f.s, f.railing).face_count() > 0);
    assert!(geometry(&f.s, f.stair).face_count() > 0);
}

/// The type of a fixture element (annotation types are created on first
/// use, so their ids come from the instances).
fn type_of(f: &Fx, e: ElementId) -> ElementId {
    f.s.doc()
        .get(e)
        .and_then(|e| e.type_id)
        .expect("element has a type")
}
