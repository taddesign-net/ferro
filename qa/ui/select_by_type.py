import json,sys
# Generates qa/ui/select_by_type.json (M7-24.13, ADR 0030 amendment 3 §10):
#   python3 qa/ui/select_by_type.py qa/ui/select_by_type.json
# Double-click a box: Form editing. The Modify tab's Select by type
# group: Edges (all 12), then the top face clicked and Corners (its 4);
# the right-click menu's Select faces (its first item, at [718,487]) keeps the face of a face + edges pick.
TOP=[675,470]
def W(n=6): return {"do":"wait_frames","n":n}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"double_click","at":TOP},W(10),
   {"do":"assert","edit_state":"form"},
   {"do":"click","at":[1000,800]},W(4),
   {"do":"click_registry","id":"tab:modify"},W(4),
   {"do":"click_registry","id":"group:select by type"},W(4),{"do":"click_registry","id":"select_edges"},W(6),
   {"do":"screenshot","name":"01-all-edges"},
   {"do":"click","at":TOP},W(4),
   {"do":"click_registry","id":"group:select by type"},W(4),{"do":"click_registry","id":"select_corners"},W(6),
   {"do":"screenshot","name":"02-corners-of-the-top"},
   {"do":"double_click","at":TOP},W(6),
   {"do":"click","at":TOP,"button":"right"},W(6),
   W(20),{"do":"screenshot","name":"03-right-click-menu"},
   {"do":"click","at":[718,487]},W(6),
   {"do":"screenshot","name":"04-faces-keeps-the-top"},
   {"do":"key","name":"Escape"},W(4),{"do":"key","name":"Escape"},W(4),
   {"do":"assert","element_count":2},
   {"do":"assert","no_panic":True},{"do":"quit"}]
json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
