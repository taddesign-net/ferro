import json,sys
# Generates qa/ui/drag_commit_on_release.json (M7-24.5, ADR 0030 §4):
#   python3 qa/ui/drag_commit_on_release.py qa/ui/drag_commit_on_release.json final
# "final": `release` takes `at` (ADR 0023 amendment 2, 553704b).
SPEC_FINAL = len(sys.argv)>2 and sys.argv[2]=="final"
TOP=[675,470]; UP=[675,390]; FRONT=[645,530]; CORNER=[782,491]
def W(n=6): return {"do":"wait_frames","n":n}
def setup():
    return [{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
      {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
      {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
      {"do":"run_command","command":{"command":"create_box","origin":{"x":5000,"y":0,"z":0},"width":1000,"depth":1000,"height":3000}},
      {"do":"run_command","command":{"command":"set_project_name","name":"Drag"}},
      {"do":"select","category":""},{"do":"wait_idle"}]
def press(p): return [{"do":"move","at":p},W(4),{"do":"press","at":p}]
def mv(p): return [{"do":"move","at":p},W(4)]
def release(p): return ([{"do":"release","at":p}] if SPEC_FINAL else [{"do":"move","at":p},{"do":"release"}])+[W(6)]
def held(label): return [{"do":"assert","undo_label":"Set project name"},{"do":"screenshot","name":label}]
def shot(n,**a): return [W(4),{"do":"screenshot","name":n}]+([dict({"do":"assert"},**a)] if a else [])
pp=[{"do":"click_registry","id":"push_pull"},W(4)]
S=[{"do":"resize","size":[1400,900]}]
S+=setup()+pp+press(TOP)+mv(UP)+held("01-pp-held-ghost")+release(UP)+shot("02-pp-released",undo_label="Push/Pull",tool_active="push_pull")
S+=setup()+pp+press(TOP)+mv([675,430])+[{"do":"text","text":"500"},W(4)]+held("03-pp-typed-while-held")+release([675,430])+shot("04-pp-typed-released",undo_label="Push/Pull",tool_active="push_pull")
S+=[{"do":"wait_frames","n":30},{"do":"double_click","at":FRONT},{"do":"wait_idle"}]+shot("05-double-click-repeats",undo_label="Push/Pull",tool_active="push_pull")
S+=setup()+pp+press(TOP)+mv(UP)+[{"do":"key","name":"Escape"},W(4)]+release(UP)+shot("06-esc-while-held",undo_label="Set project name",tool_active="push_pull")
S+=setup()+pp+press(TOP)+mv([760,480])+mv(CORNER)+held("07-pp-snap-corner-held")+release(CORNER)+shot("08-pp-snapped-to-corner",undo_label="Push/Pull")
S+=setup()+[{"do":"click_registry","id":"move"},W(4)]+press(FRONT)+mv([760,600])+held("09-move-held-ghost")+release([760,600])+shot("10-move-released",undo_label="Move")
S+=setup()+[{"do":"click","at":TOP},{"do":"wait_idle"}]+shot("11-form-selected-grips")
S+=[{"do":"assert","no_panic":True},{"do":"quit"}]
json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
