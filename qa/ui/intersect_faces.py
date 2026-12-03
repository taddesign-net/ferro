import json,subprocess,sys
# Generates qa/ui/intersect_faces.json (M7-24.11.3.2):
#   python3 qa/ui/intersect_faces.py qa/ui/intersect_faces.json
# and checks the saved model (both Forms gain the imprinted faces, volumes kept):
#   python3 qa/ui/intersect_faces.py --check ui-out/<out>/empty.fro
# Two boxes poking into each other; Intersect Faces: click one, then the other.
A=[520,470]
B=[850,520]
def W(n=6): return {"do":"wait_frames","n":n}
def box(x,z): return {"do":"run_command","command":{"command":"create_box","origin":{"x":x,"y":500,"z":z},"width":2000,"depth":2000,"height":1000}}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   box(0,0),box(1500,500),{"do":"wait_idle"},
   {"do":"click_registry","id":"tab:view"},W(4),{"do":"click_registry","id":"zoom_extents"},W(10),
   {"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"assert","element_count":3},
   {"do":"screenshot","name":"01-two-boxes"},
   {"do":"click_registry","id":"tab:massing"},W(4),
   {"do":"click_registry","id":"intersect_faces"},W(4),
   {"do":"assert","tool_active":"intersect_faces"},
   {"do":"click","at":A},W(6),{"do":"screenshot","name":"02-first-picked-prompt-other"},
   {"do":"click","at":B},W(10),
   {"do":"assert","element_count":3,"undo_label":"Intersect Faces"},
   {"do":"key","name":"Escape"},W(4),
   {"do":"screenshot","name":"03-lines-imprinted-on-both"},
   {"do":"assert","no_panic":True},{"do":"quit"}]
if sys.argv[1]=="--check":
    for e,vol in [(2,4.0),(3,4.0)]:
        out=subprocess.run(["cargo","run","-q","-p","ferro-cli","--","call","get_element",json.dumps({"element":e}),"--in",sys.argv[2]],capture_output=True,text=True,check=True).stdout
        r=json.loads(out)["result"]
        print(f"element {e}: faces {len(r['faces'])}, volume {r['volume_m3']} m3")
        assert len(r["faces"])>6, f"element {e} got no imprinted faces"
        assert abs(r["volume_m3"]-vol)<1e-9, f"element {e} volume changed"
    print("check: ok")
else:
    json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
