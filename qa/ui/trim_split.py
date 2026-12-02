import json,sys
# Generates qa/ui/trim_split.json (M7-24.11.2.2):
#   python3 qa/ui/trim_split.py qa/ui/trim_split.json
# Two overlapping boxes. Trim: click the left (cut), then the right (kept):
# both stay. Fresh document, the same boxes; Split: three Forms.
A=[520,470]
B=[850,520]
def W(n=6): return {"do":"wait_frames","n":n}
def box(x): return {"do":"run_command","command":{"command":"create_box","origin":{"x":x,"y":0,"z":0},"width":2000,"depth":2000,"height":1000}}
def setup():
    return [{"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
            box(0),box(1500),{"do":"wait_idle"},
            {"do":"click_registry","id":"tab:view"},W(4),{"do":"click_registry","id":"zoom_extents"},W(10),
            {"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
            {"do":"assert","element_count":3},
            {"do":"click_registry","id":"tab:modify"},W(4)]
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2)]
S+=setup()+[
   {"do":"click_registry","id":"trim"},W(4),
   {"do":"click","at":A},W(6),{"do":"click","at":B},W(10),
   {"do":"assert","element_count":3},
   {"do":"click","at":A},W(6),
   {"do":"screenshot","name":"01-trim-left-cut-right-kept"}]
S+=setup()+[
   {"do":"click_registry","id":"split_forms"},W(4),
   {"do":"click","at":A},W(6),{"do":"click","at":B},W(10),
   {"do":"assert","element_count":4},
   {"do":"screenshot","name":"02-split-three-forms"},
   {"do":"assert","no_panic":True},{"do":"quit"}]
json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
