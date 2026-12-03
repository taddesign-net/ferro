import json,subprocess,sys
# Generates qa/ui/axes_frame.json (M7-24.10.2):
#   python3 qa/ui/axes_frame.py qa/ui/axes_frame.json
# and checks the saved model after the run:
#   python3 qa/ui/axes_frame.py --check ui-out/<out>/empty.fro
# 1. Axes: origin, a point on red, a point toward green (a turned frame).
# 2. Rectangle by two corners: its sides follow the turned red and green
#    (a polygon, not an axis-aligned rectangle).
# 3. Reset Axes, Rectangle again: axis-aligned.
# 4. A reference line (create_reference_line along model Y through the
#    origin, drawn over the green axis): the Line tool's cursor snaps
#    "On Reference Line" near it (shot 04).
O=[592,452]; RED=[850,470]; GREEN=[700,380]
def W(n=6): return {"do":"wait_frames","n":n}
def click(at): return [{"do":"move","at":at},W(6),{"do":"click","at":at},W(20)]
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"set_project_name","name":"Axes"}},
   {"do":"run_command","command":{"command":"create_reference_line","origin":{"x":0,"y":0,"z":0},"direction":{"x":0,"y":1,"z":0}}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"click_registry","id":"construction:arrow"},W(20),{"do":"click_registry","id":"tool_strip:axes"},W(20),{"do":"assert","tool_active":"axes"}]
S+=click(O)+click(RED)+[{"do":"move","at":GREEN},W(4),{"do":"screenshot","name":"01-axes-green-pick"},{"do":"click","at":GREEN},W(6)]
S+=[{"do":"assert","tool_active":"Modify"},{"do":"click_registry","id":"rectangle"},W(20),{"do":"assert","tool_active":"rectangle"}]
S+=click([640,520])+[{"do":"move","at":[820,560]},W(4),{"do":"screenshot","name":"02-rectangle-on-turned-axes"},{"do":"click","at":[820,560]},W(6),
   {"do":"assert","undo_label":"Rectangle"},{"do":"key","name":"Escape"},W(4)]
S+=[{"do":"click_registry","id":"construction:arrow"},W(20),{"do":"screenshot","name":"03a-construction-reset-axes"},{"do":"click_registry","id":"tool_strip:reset_axes"},W(20),{"do":"key","name":"Escape"},W(6),{"do":"click_registry","id":"rectangle"},W(20)]
S+=click([900,600])+[{"do":"move","at":[1000,650]},W(4),{"do":"screenshot","name":"03-rectangle-after-reset"},{"do":"click","at":[1000,650]},W(6),
   {"do":"assert","undo_label":"Rectangle"},{"do":"key","name":"Escape"},W(4)]
S+=[{"do":"select","category":""},{"do":"wait_idle"},{"do":"click_registry","id":"line"},W(20),{"do":"assert","tool_active":"line"},{"do":"move","at":[762,428]},W(6),{"do":"screenshot","name":"04-line-cursor-near-reference-line"},
   {"do":"key","name":"Escape"},W(4),{"do":"assert","no_panic":True},{"do":"quit"}]
if sys.argv[1]=="--check":
    out=subprocess.run(["cargo","run","-q","-p","ferro-cli","--","call","list_elements",'{}',"--in",sys.argv[2]],capture_output=True,text=True,check=True).stdout
    forms=[e for e in json.loads(out)["result"]["elements"] if e["body"]=="form"]
    assert len(forms)==2, forms
    turned=[]
    for f in forms:
        g=json.loads(subprocess.run(["cargo","run","-q","-p","ferro-cli","--","call","get_element",json.dumps({"element":f["id"]}),"--in",sys.argv[2]],capture_output=True,text=True,check=True).stdout)["result"]
        b=g["bounding_box_mm"]; box=(b["max"][0]-b["min"][0])*(b["max"][1]-b["min"][1])/1e6
        area=max(x["area_m2"] for x in g["faces"])
        turned.append(area < 0.95*box)
        print(f"element {f['id']}: face {area:.3f} m², bounding box {box:.3f} m², turned {turned[-1]}")
    assert turned==[True,False], "first rectangle follows the turned axes, the second the model axes"
    print("check: ok")
else:
    json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
