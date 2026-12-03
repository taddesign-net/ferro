import json,sys
# Generates qa/ui/sub_rotate_scale.json (M7-24.7.2):
#   python3 qa/ui/sub_rotate_scale.py qa/ui/sub_rotate_scale.json
# Double-click a box: Form editing. Click its top face; Rotate: centre and
# reference on the top, type 30: the top twists and the sides fold. Then
# the top again; Scale: fixed point, reference, type 0.5: a frustum.
TOP=[675,470]; REF=[760,470]
def W(n=6): return {"do":"wait_frames","n":n}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"double_click","at":TOP},W(10),
   {"do":"assert","edit_state":"form"},
   {"do":"click","at":TOP},W(4),
   {"do":"click_registry","id":"tab:modify"},W(4),
   {"do":"click_registry","id":"rotate"},W(4),
   {"do":"move","at":TOP},W(4),{"do":"click","at":TOP},W(4),
   {"do":"move","at":REF},W(4),{"do":"click","at":REF},W(4),
   {"do":"text","text":"30"},W(2),{"do":"key","name":"Enter"},W(10),
   {"do":"screenshot","name":"01-top-rotated-30"},
   {"do":"assert","edit_state":"form"},
   {"do":"click","at":TOP},W(4),
   {"do":"click_registry","id":"scale"},W(4),
   {"do":"move","at":TOP},W(4),{"do":"click","at":TOP},W(4),
   {"do":"move","at":REF},W(4),{"do":"click","at":REF},W(4),
   {"do":"text","text":"0.5"},W(2),{"do":"key","name":"Enter"},W(10),
   {"do":"screenshot","name":"02-top-scaled-0.5"},
   {"do":"assert","edit_state":"form"},
   {"do":"assert","element_count":2},
   {"do":"assert","no_panic":True},{"do":"quit"}]
json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
