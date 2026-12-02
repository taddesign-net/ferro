import json,sys
# Generates qa/ui/push_pull_undo_and_typed_ghost.json (M7-24.5, qa-release's
# re-verify of 4beac25):
#   python3 qa/ui/push_pull_undo_and_typed_ghost.py qa/ui/push_pull_undo_and_typed_ghost.json
# 1. Drag the box top up, type 100 while held: the ghost shows 100 (shot
#    02 beside 01, the dragged ghost), release commits 2100.
# 2. Cmd+Z (a shortcut) does not flip "new starting face": the prompt stays
#    "(off)" (shot 04) and the next plain pull 300 adds no faces (the saved
#    model keeps 6 faces, 3 x 3 x 2.3 m; checked with ferro-cli).
TOP=[675,470]; UP=[675,390]
def W(n=6): return {"do":"wait_frames","n":n}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"run_command","command":{"command":"set_project_name","name":"Undo and ghost"}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"click_registry","id":"push_pull"},W(4),
   {"do":"move","at":TOP},W(4),{"do":"press","at":TOP},{"do":"move","at":UP},W(6),
   {"do":"screenshot","name":"01-dragged-ghost"},
   {"do":"text","text":"100"},W(10),
   {"do":"screenshot","name":"02-typed-100-ghost-follows"},
   {"do":"assert","undo_label":"Set project name"},
   {"do":"release","at":UP},W(6),
   {"do":"assert","undo_label":"Push/Pull","tool_active":"push_pull"},
   {"do":"move","at":[700,520]},W(4),{"do":"screenshot","name":"03-committed-2100"},
   {"do":"key","name":"Z","mods":["cmd"]},W(6),
   {"do":"assert","undo_label":"Set project name","tool_active":"push_pull"},
   {"do":"move","at":[700,520]},W(4),{"do":"screenshot","name":"04-after-cmd-z-prompt-off"},
   {"do":"move","at":TOP},W(4),{"do":"press","at":TOP},{"do":"move","at":UP},W(4),
   {"do":"text","text":"300"},W(4),{"do":"release","at":UP},W(6),
   {"do":"assert","undo_label":"Push/Pull"},
   {"do":"move","at":[700,520]},W(4),{"do":"screenshot","name":"05-plain-pull-no-ring"},
   {"do":"key","name":"Escape"},W(4),
   {"do":"assert","no_panic":True},{"do":"quit"}]
json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
