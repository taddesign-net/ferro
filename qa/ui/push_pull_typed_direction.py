import json,sys
# Generates qa/ui/push_pull_typed_direction.json (M7-24.5.6):
#   python3 qa/ui/push_pull_typed_direction.py qa/ui/push_pull_typed_direction.json
# A typed Push/Pull distance follows the ghost's direction (SketchUp):
# 1. Click the box top, move down (ghost pushes in), type 300: the top
#    goes down to 1700 (shots 01 ghost in, 02 pushed in 300).
# 2. Undo; click the top, move up (ghost pulls out), type 300: 2300 (03, 04).
# 3. Undo; click the top, move down, type -300: the minus flips it, 2300 (05).
# 4. Undo; click the top and type 300 without moving: pulls out, 2300 (06).
# Box 3000 x 3000 x 2000 from the origin, default 3D view.
TOP=[675,470]; DOWN=[675,495]; UP=[675,390]; AWAY=[700,700]
def W(n=6): return {"do":"wait_frames","n":n}
def typed(v): return [{"do":"text","text":v},W(4),{"do":"key","name":"Enter"},W(6)]
def shot(name): return [{"do":"move","at":AWAY},W(4),{"do":"screenshot","name":name}]
def undo(): return [{"do":"key","name":"Z","mods":["cmd"]},W(6),
                    {"do":"assert","undo_label":"Set project name","tool_active":"push_pull"}]
def pick(): return [{"do":"move","at":TOP},W(4),{"do":"click","at":TOP},W(4)]
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"run_command","command":{"command":"set_project_name","name":"Typed direction"}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"click_registry","id":"push_pull"},W(4)]
S+=pick()+[{"do":"move","at":DOWN},W(6),{"do":"screenshot","name":"01-ghost-in"}]
S+=typed("300")+[{"do":"assert","undo_label":"Push/Pull","tool_active":"push_pull"}]+shot("02-typed-300-pushed-in")
S+=undo()+pick()+[{"do":"move","at":UP},W(6),{"do":"screenshot","name":"03-ghost-out"}]
S+=typed("300")+[{"do":"assert","undo_label":"Push/Pull"}]+shot("04-typed-300-pulled-out")
S+=undo()+pick()+[{"do":"move","at":DOWN},W(6)]
S+=typed("-300")+[{"do":"assert","undo_label":"Push/Pull"}]+shot("05-ghost-in-typed-minus-300-pulled-out")
S+=undo()+pick()+typed("300")+[{"do":"assert","undo_label":"Push/Pull"}]+shot("06-no-ghost-typed-300-pulled-out")
S+=[{"do":"key","name":"Escape"},W(4),{"do":"assert","no_panic":True},{"do":"quit"}]
json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
