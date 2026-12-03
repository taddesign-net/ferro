import json,sys
# Generates qa/ui/outer_shell.json (M7-24.11.1.2):
#   python3 qa/ui/outer_shell.py qa/ui/outer_shell.json
# Two overlapping boxes; Modify › Geometry › Outer Shell; click the left
# box (target), then the right one: one shell, the other deleted.
A=[520,470]
B=[850,520]
def W(n=6): return {"do":"wait_frames","n":n}
def box(x): return {"do":"run_command","command":{"command":"create_box","origin":{"x":x,"y":0,"z":0},"width":2000,"depth":2000,"height":1000}}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   box(0),box(1500),{"do":"wait_idle"},
   {"do":"click_registry","id":"tab:view"},W(4),{"do":"click_registry","id":"zoom_extents"},W(10),
   {"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"assert","element_count":3},
   {"do":"click_registry","id":"tab:modify"},W(4),
   {"do":"click_registry","id":"outer_shell"},W(4),
   {"do":"screenshot","name":"01-tool-started"},
   {"do":"click","at":A},W(6),
   {"do":"screenshot","name":"02-target-picked"},
   {"do":"click","at":B},W(10),
   {"do":"screenshot","name":"03-one-outer-shell"},
   {"do":"assert","element_count":2},
   {"do":"key","name":"Escape"},W(4),
   {"do":"click","at":A},W(6),
   {"do":"screenshot","name":"04-shell-selected"},
   {"do":"assert","no_panic":True},{"do":"quit"}]
json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
