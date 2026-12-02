import json,sys
# Generates qa/ui/push_pull_new_start.json (M7-24.5, ADR 0030 amendment 1 §10):
#   python3 qa/ui/push_pull_new_start.py qa/ui/push_pull_new_start.json
# Ctrl pressed with the drag turns on Push/Pull's new starting face: the box
# top pulled up 500 gains a ring of four side faces; the prompt shows (on).
# A second Ctrl press turns it off and the next pull stretches.
TOP=[675,470]; UP=[675,390]; TOP2=[675,462]; UP2=[675,400]
def W(n=6): return {"do":"wait_frames","n":n}
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"run_command","command":{"command":"set_project_name","name":"New start"}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"click_registry","id":"push_pull"},W(4),
   {"do":"move","at":TOP},W(4),{"do":"screenshot","name":"01-pp-prompt-off"},
   {"do":"press","at":TOP,"modifiers":["ctrl"]},{"do":"move","at":UP},W(4),
   {"do":"text","text":"500"},W(4),
   {"do":"screenshot","name":"02-ctrl-drag-held-ghost"},
   {"do":"assert","undo_label":"Set project name"},
   {"do":"release","at":UP},W(6),
   {"do":"assert","undo_label":"Push/Pull","tool_active":"push_pull"},
   {"do":"move","at":[700,520]},W(4),{"do":"screenshot","name":"03-new-start-ring-prompt-on"},
   {"do":"key","name":"F12","mods":["ctrl"]},W(4),
   {"do":"move","at":TOP2},W(4),{"do":"screenshot","name":"04-ctrl-again-prompt-off"},
   {"do":"press","at":TOP2},{"do":"move","at":UP2},W(4),{"do":"text","text":"300"},W(4),
   {"do":"release","at":UP2},W(6),
   {"do":"assert","undo_label":"Push/Pull","tool_active":"push_pull"},
   {"do":"move","at":[700,520]},W(4),{"do":"screenshot","name":"05-plain-pull-stretches"},
   {"do":"key","name":"Escape"},W(4),
   {"do":"assert","no_panic":True},{"do":"quit"}]
json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
