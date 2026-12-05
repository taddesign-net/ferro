# Generates qa/ui/worksharing_retention.json (M7-15.2.22, ADR 0020 §13):
#   python3 qa/ui/worksharing_retention.py qa/ui/worksharing_retention.json
# Save as Central asks how many compactions keep their archived history:
# the dialog opens on 10, a non-number turns OK off, 3 is typed and the
# central is made keeping 3 (the status line says so); Compact Central runs.
import json, sys
def W(n=6): return {"do": "wait_frames", "n": n}
def reg(i): return [{"do": "click_registry", "id": i}, W(6)]
def shot(n): return [W(4), {"do": "screenshot", "name": n}]
def field(i, text): return reg(i) + [{"do": "key", "name": "A", "mods": ["cmd"]}, W(2), {"do": "text", "text": text}, W(4)]
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/house.fro"}, {"do": "wait_idle"}]
S += reg("tab:collaborate") + reg("save_as_central") + field("ws:user", "An") + shot("00-save-as-central-keeps-10")
S += field("ws:retain", "three") + shot("01-not-a-number-ok-off")
S += reg("ws:keep_all") + shot("02-keep-all")
S += reg("ws:keep_count") + field("ws:retain", "3") + shot("03-keep-3")
S += reg("ws:ok") + [{"do": "wait_idle"}] + shot("04-saved-as-central-keeps-3")
S += reg("compact_central") + shot("05-compacted")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)
