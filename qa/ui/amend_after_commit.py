import json,subprocess,sys
# Generates qa/ui/amend_after_commit.json (M7-7.4.2, ADR 0012 §5):
#   python3 qa/ui/amend_after_commit.py qa/ui/amend_after_commit.json
# and checks the saved model after the run (fails unless both amends worked):
#   python3 qa/ui/amend_after_commit.py --check ui-out/amend_after_commit/empty.fro
# Push/Pull the box top by a click-move-click, then type 500 + Enter: the
# push is amended to 500 (top 2500 mm, still one Push/Pull step). Rectangle by
# two clicks on the ground, then 3000,2000 + Enter: amended to 3000 × 2000.
TOP=[675,470]; UP=[675,390]; G1=[430,640]; G2=[500,690]
def W(n=6): return {"do":"wait_frames","n":n}
def typed(v): return [{"do":"text","text":v},W(4),{"do":"key","name":"Enter"},W(6)]
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"run_command","command":{"command":"set_project_name","name":"Amend"}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"click_registry","id":"push_pull"},W(4),
   {"do":"move","at":TOP},W(4),{"do":"click","at":TOP},{"do":"move","at":UP},W(4),{"do":"click","at":UP},W(6),
   {"do":"assert","undo_label":"Push/Pull","tool_active":"push_pull"},
   {"do":"screenshot","name":"01-pushed-by-clicks"}]
S+=typed("500")+[{"do":"assert","undo_label":"Push/Pull"},{"do":"screenshot","name":"02-amended-500"},
   {"do":"key","name":"Escape"},W(4),
   {"do":"click_registry","id":"rectangle"},W(4),
   {"do":"move","at":G1},W(4),{"do":"click","at":G1},{"do":"move","at":G2},W(4),{"do":"click","at":G2},W(6),
   {"do":"screenshot","name":"03-rectangle-by-clicks"}]
S+=typed("3000,2000")+[{"do":"screenshot","name":"04-rectangle-amended-3000x2000"},
   {"do":"key","name":"Escape"},W(4),
   {"do":"assert","no_panic":True},{"do":"quit"}]
def get(e):
    out=subprocess.run(["cargo","run","-q","-p","ferro-cli","--","call","get_element",json.dumps({"element":e}),"--in",sys.argv[2]],capture_output=True,text=True,check=True).stdout
    return json.loads(out)["result"]
if sys.argv[1]=="--check":
    top=get(2)["bounding_box_mm"]["max"][2]
    print(f"box top {top} mm")
    assert abs(top-2500.0)<1e-6, "the typed 500 did not amend the push"
    b=get(3)["bounding_box_mm"]; w=b["max"][0]-b["min"][0]; d=b["max"][1]-b["min"][1]
    print(f"rectangle {w} x {d} mm")
    assert abs(w-3000.0)<1e-6 and abs(d-2000.0)<1e-6, "3000,2000 did not amend the rectangle"
    print("check: ok")
else:
    json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
