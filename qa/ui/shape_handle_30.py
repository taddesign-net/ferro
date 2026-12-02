import json,subprocess,sys
# Generates qa/ui/shape_handle_30.json (M7-24.8, ADR 0030 §3):
#   python3 qa/ui/shape_handle_30.py qa/ui/shape_handle_30.json
# and checks the saved model after the run (fails unless the face moved):
#   python3 qa/ui/shape_handle_30.py --check ui-out/shape_handle_30/empty.fro
# A 3000 × 3000 × 2000 box turned 30° about Z: its front face is a 30° face.
# Selected, it shows one shape handle per face turned to the eye. The front
# handle is pressed, dragged, 200 typed while held, released: one
# move_geometry, still 6 faces, volume 18 → 19.2 m³.
FRONT=[677,571]; OUT=[677,610]
def W(n=6): return {"do":"wait_frames","n":n}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"run_command","command":{"command":"rotate_elements","elements":[2],"center":{"x":1500,"y":1500,"z":0},"angle":0.5235987755982988}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"pinch","factor":2.4,"at":[677,510]},{"do":"wait_idle"},
   {"do":"click","at":[675,470]},{"do":"wait_idle"},W(),
   {"do":"assert","selection_count":1,"undo_label":"Rotate"},
   {"do":"screenshot","name":"01-shape-handles-30deg"},
   {"do":"move","at":FRONT},W(4),{"do":"press","at":FRONT},
   {"do":"move","at":OUT},W(4),{"do":"text","text":"200"},W(4),
   {"do":"assert","undo_label":"Rotate"},
   {"do":"screenshot","name":"02-held-typed-200-ghost"},
   {"do":"release","at":OUT},W(6),
   {"do":"assert","undo_label":"Move","selection_count":1},
   {"do":"screenshot","name":"03-released-face-moved"},
   {"do":"assert","no_panic":True},{"do":"quit"}]
if sys.argv[1]=="--check":
    out=subprocess.run(["cargo","run","-q","-p","ferro-cli","--","call","get_element",'{"element":2}',"--in",sys.argv[2]],capture_output=True,text=True,check=True).stdout
    r=json.loads(out)["result"]
    faces=len(r["faces"]); vol=r["volume_m3"]
    print(f"faces {faces}, volume {vol} m3")
    assert faces==6, "the handle drag changed the face count"
    assert abs(vol-19.2)<1e-6, "the 30° face did not move 200 mm along its normal"
    print("check: ok")
else:
    json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
