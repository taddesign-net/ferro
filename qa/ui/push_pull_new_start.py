import json,subprocess,sys
# Generates qa/ui/push_pull_new_start.json (M7-24.5, ADR 0030 amendment 1 §10):
#   python3 qa/ui/push_pull_new_start.py qa/ui/push_pull_new_start.json
# and checks the saved model after the run (fails unless the toggle worked):
#   python3 qa/ui/push_pull_new_start.py --check ui-out/<out>/empty.fro
# A Ctrl+click on the box top (no motion: click-move-click) picks the face
# and turns on the new starting face; Ctrl is released before typing (a key
# pressed with Ctrl held is a shortcut and cancels the toggle). Typed 500 +
# Enter adds a ring of four side faces: 10 faces (shot 02 reads "(on)").
# A second Ctrl+click turns it off (shot 04 "(off)"); typed 300 stretches:
# still 10 faces, top at 2800 mm.
TOP=[675,470]; UP=[675,390]; TOP2=[675,462]; UP2=[675,400]
def W(n=6): return {"do":"wait_frames","n":n}
def ctrl_click(at): return [{"do":"move","at":at},W(4),{"do":"press","at":at,"modifiers":["ctrl"]},{"do":"release","at":at},W(4)]
def typed(at,v): return [{"do":"move","at":at},W(4),{"do":"text","text":v},W(4),{"do":"key","name":"Enter"},W(6)]
S=[{"do":"resize","size":[1400,900]},{"do":"key","name":"Escape"},W(2),{"do":"key","name":"Escape"},W(2),
   {"do":"open","path":"fixtures/empty.fro"},{"do":"wait_idle"},
   {"do":"run_command","command":{"command":"create_box","origin":{"x":0,"y":0,"z":0},"width":3000,"depth":3000,"height":2000}},
   {"do":"run_command","command":{"command":"set_project_name","name":"New start"}},
   {"do":"select","category":""},{"do":"wait_idle"},
   {"do":"click_registry","id":"push_pull"},W(4),
   {"do":"move","at":TOP},W(4),{"do":"screenshot","name":"01-pp-prompt-off"}]
S+=ctrl_click(TOP)+[{"do":"move","at":UP},W(4),{"do":"screenshot","name":"02-ctrl-click-prompt-on-ghost"},
   {"do":"assert","undo_label":"Set project name"}]
S+=typed(UP,"500")+[{"do":"assert","undo_label":"Push/Pull","tool_active":"push_pull"},
   {"do":"move","at":[700,520]},W(4),{"do":"screenshot","name":"03-new-start-ring"}]
S+=ctrl_click(TOP2)+[{"do":"move","at":UP2},W(4),{"do":"screenshot","name":"04-ctrl-click-again-prompt-off"}]
S+=typed(UP2,"300")+[{"do":"assert","undo_label":"Push/Pull","tool_active":"push_pull"},
   {"do":"move","at":[700,520]},W(4),{"do":"screenshot","name":"05-plain-pull-stretches"},
   {"do":"key","name":"Escape"},W(4),
   {"do":"assert","no_panic":True},{"do":"quit"}]
if sys.argv[1]=="--check":
    out=subprocess.run(["cargo","run","-q","-p","ferro-cli","--","call","get_element",'{"element":2}',"--in",sys.argv[2]],capture_output=True,text=True,check=True).stdout
    r=json.loads(out)["result"]
    faces=len(r["faces"]); top=r["bounding_box_mm"]["max"][2]
    print(f"faces {faces}, top {top} mm")
    assert faces==10, "the Ctrl+click pull did not add a ring of four faces"
    assert abs(top-2800.0)<1e-6, "the plain pull did not stretch to 2800 mm"
    print("check: ok")
else:
    json.dump({"steps":S},open(sys.argv[1],"w"),indent=1)
