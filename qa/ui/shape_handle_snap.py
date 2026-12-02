import json,subprocess,sys
# Generates qa/ui/shape_handle_snap.json (M7-24.8.1, ADR 0030 §4):
#   python3 qa/ui/shape_handle_snap.py qa/ui/shape_handle_snap.json
# and checks the saved model after the run (fails unless the drag snapped):
#   python3 qa/ui/shape_handle_snap.py --check ui-out/shape_handle_snap/empty.fro
# Box A 3000 × 3000 × 2000 is selected; its top shape handle is dragged onto
# the top corner of box B (height 3000). Held, the label reads "· Endpoint";
# released, A's top is at 3000 mm exactly with 6 faces.
TOP=[676,469]; MID=[740,480]; CORNER=[783,490]
def W(n=6): return {"do":"wait_frames","n":n}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":5000,"y":0,"z":0},"width":1000,"depth":1000,"height":3000}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"click","at":[675,470]},{"do":"wait_idle"},W(),
   {"do":"assert","selection_count":1,"undo_label":"Push/Pull"},
   {"do":"screenshot","name":"01-box-selected-handles"},
   {"do":"move","at":TOP},W(4),{"do":"press","at":TOP},
   {"do":"move","at":MID},W(4),{"do":"move","at":CORNER},W(4),
   {"do":"assert","undo_label":"Push/Pull"},
   {"do":"screenshot","name":"02-held-snapped-endpoint"},
   {"do":"release","at":CORNER},W(6),
   {"do":"assert","undo_label":"Move","selection_count":1},
   {"do":"screenshot","name":"03-released-top-at-corner"},
   {"do":"assert","no_panic":True},{"do":"quit"}]
if sys.argv[1]=="--check":
    out=subprocess.run(["cargo","run","-q","-p","ferro-cli","--","call","get_element",'{"element":2}',"--in",sys.argv[2]],capture_output=True,text=True,check=True).stdout
    r=json.loads(out)["result"]
    faces=len(r["faces"]); top=r["bounding_box_mm"]["max"][2]
    print(f"faces {faces}, top {top} mm")
    assert faces==6, "the handle drag changed the face count"
    assert abs(top-3000.0)<1e-6, "the handle did not snap to the other box's corner"
    print("check: ok")
else:
    json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
