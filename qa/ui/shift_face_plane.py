import json,subprocess,sys
# Generates qa/ui/shift_face_plane.json (M7-7.4.2, ADR 0012 §3 rule 2):
#   python3 qa/ui/shift_face_plane.py qa/ui/shift_face_plane.json
# and checks the saved model after the run:
#   python3 qa/ui/shift_face_plane.py --check ui-out/shift_face_plane/empty.fro
# Rectangle tool, Shift held: hover the box top (z = 2000), move off it over
# the ground and click two corners there; the rectangle lies in the top's
# plane (z = 2000), not on the ground. Shift released, the next rectangle
# lands on the ground (z = 0).
TOP=[675,470]; G1=[430,640]; G2=[500,690]; H1=[900,700]; H2=[960,740]
def W(n=6): return {"do":"wait_frames","n":n}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"run_command","command":{"command":"set_project_name","name":"Shift face"}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"click_registry","id":"rectangle"},W(4),
   {"do":"assert","tool_active":"rectangle"},
   {"do":"hold","mods":["shift"]},
   {"do":"move","at":TOP},W(4),{"do":"screenshot","name":"01-shift-on-the-top-face"},
   {"do":"move","at":G1},W(4),{"do":"screenshot","name":"02-off-the-face-plane-stays"},
   {"do":"click","at":G1},{"do":"move","at":G2},W(4),{"do":"click","at":G2},W(6),
   {"do":"unhold"},
   {"do":"assert","undo_label":"Rectangle"},
   {"do":"screenshot","name":"03-rectangle-in-the-top-plane"},
   {"do":"key","name":"Escape"},W(4),
   {"do":"assert","tool_active":"modify"},
   {"do":"click_registry","id":"rectangle"},W(4),
   {"do":"assert","tool_active":"rectangle"},
   {"do":"move","at":H1},W(4),{"do":"click","at":H1},{"do":"move","at":H2},W(4),{"do":"click","at":H2},W(6),
   {"do":"assert","undo_label":"Rectangle","element_count":4},
   {"do":"screenshot","name":"04-released-rectangle-on-the-ground"},
   {"do":"key","name":"Escape"},W(4),
   {"do":"assert","no_panic":True},{"do":"quit"}]
def get(e):
    out=subprocess.run(["cargo","run","-q","-p","ferro-cli","--","call","get_element",json.dumps({"element":e}),"--in",sys.argv[2]],capture_output=True,text=True,check=True).stdout
    return json.loads(out)["result"]
if sys.argv[1]=="--check":
    b=get(3)["bounding_box_mm"]; print(f"shift rectangle z {b['min'][2]}..{b['max'][2]}")
    assert abs(b["min"][2]-2000)<1e-6 and abs(b["max"][2]-2000)<1e-6, "Shift did not freeze the top's plane"
    b=get(4)["bounding_box_mm"]; print(f"plain rectangle z {b['min'][2]}..{b['max'][2]}")
    assert abs(b["max"][2])<1e-6, "the released rectangle is not on the ground"
    print("check: ok")
else:
    json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
