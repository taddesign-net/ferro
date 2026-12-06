# Generates qa/ui/worksharing_collaborate.json (M7-15.2.8.1, ADR 0020 §4):
#   python3 qa/ui/worksharing_collaborate.py qa/ui/worksharing_collaborate.json
# The Collaborate tab on a temporary central beside the opened fixture copy
# (the run's out dir): Save as Central as An, an edit, the Synchronize with
# Central dialog, Create Local as Binh, an edit and Synchronize Now, then
# An's copy again (File > Recent) and Reload Latest takes Binh's box.
import json, sys
def W(n=6): return {"do": "wait_frames", "n": n}
def reg(i): return [{"do": "click_registry", "id": i}, W(6)]
def shot(n): return [W(4), {"do": "screenshot", "name": n}]
def field(i, text): return reg(i) + [{"do": "key", "name": "A", "mods": ["cmd"]}, W(2), {"do": "text", "text": text}, W(4)]
def box(x): return {"do": "run_command", "command": {"command": "create_box", "origin": {"x": x, "y": -9000, "z": 0}, "width": 2000, "depth": 2000, "height": 3000}}
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/house.fro"}, {"do": "wait_idle"},
     {"do": "assert", "element_count": 17}]
S += reg("tab:collaborate") + shot("00-collaborate-tab-not-workshared")
S += reg("save_as_central") + field("ws:user", "An") + shot("01-save-as-central-dialog")
S += reg("ws:ok") + [{"do": "wait_idle"}] + shot("02-saved-as-central-an")
S += [box(0), {"do": "wait_idle"}, {"do": "select", "category": ""}, W(4)] + reg("tab:collaborate") + [{"do": "assert", "element_count": 20}]
S += reg("synchronize") + field("sync:comment", "An: first box") + shot("03-synchronize-dialog")
S += reg("sync:ok") + [{"do": "wait_idle"}] + shot("04-synchronized-an")
S += reg("create_local") + field("ws:user", "Binh") + shot("05-create-local-dialog")
S += reg("ws:ok") + [{"do": "wait_idle"}, {"do": "assert", "element_count": 20}] + shot("06-local-copy-binh")
S += [box(4000), {"do": "wait_idle"}, {"do": "select", "category": ""}, W(4)] + reg("tab:collaborate")
S += reg("synchronize:arrow") + shot("07-synchronize-menu") + reg("synchronize_now") + [{"do": "wait_idle"}] + shot("08-synchronized-binh")
S += reg("file") + reg("recent") + shot("09-recent") + reg("recent:house_An.fro") + [{"do": "wait_idle"}]
S += reg("tab:collaborate") + [{"do": "assert", "element_count": 20}] + shot("10-an-before-reload")
S += reg("reload_latest") + [{"do": "wait_idle"}, {"do": "assert", "element_count": 21}] + shot("11-an-reloaded-binh-box")
S += reg("editing_requests") + [W(15)] + shot("12-editing-requests") + [{"do": "key", "name": "Escape"}, W(4)]
S += reg("relinquish_all_mine") + shot("13-relinquished")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)
