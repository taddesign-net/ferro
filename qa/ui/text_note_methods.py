import json, sys
# Generates qa/ui/text_note_methods.json (M7-7.13.8.1, ADR 0016 §9):
#   python3 qa/ui/text_note_methods.py qa/ui/text_note_methods.json
# The Text tool's four methods in Tab order, typed in the in-place editor:
# 1 click and type two lines (Enter new line, Cmd+Enter places it);
# Esc drops a note; 2 a box (wrapped); 3 a leader; 4 on a box face.
# The Text tool keeps its method when restarted: one Tab per next method.
# The first note also creates its default type (+2 elements).
CAL = len(sys.argv) > 2
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
def text(t): return [{"do": "text", "text": t}, W(2)]
PLACE = [{"do": "key", "name": "Enter", "mods": ["cmd"]}, {"do": "wait_idle"}]
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_box", "origin": [3000, 3000, 0], "width": 3000, "depth": 1500, "height": 2500}},
     {"do": "wait_idle"}, {"do": "key", "name": "Escape"}, W(2),
     W(6)] + shot("00-start")
if not CAL:
    P1, DROP, B1, B2, LEND, LTXT, FACE, OUT = [480, 640], [560, 720], [420, 430], [620, 390], [800, 500], [690, 420], [830, 490], [450, 770]
    S += [{"do": "click_registry", "id": "tab:annotate"}, W(4), {"do": "click_registry", "id": "text_note"}, W(6), {"do": "assert", "tool_active": "text_note"},
          {"do": "click", "at": P1}, W(6)] + text("Kitchen") + [{"do": "key", "name": "Enter"}, W(2)] + text("12 m2 fe") + shot("01-editor-two-lines")
    S += PLACE + [{"do": "assert", "element_count": 4}] + shot("02-click-placed")
    S += [{"do": "click_registry", "id": "tab:annotate"}, W(4), {"do": "click_registry", "id": "text_note"}, W(6), {"do": "click", "at": DROP}, W(6)] + text("draft") + [
          {"do": "key", "name": "Escape"}, W(4), {"do": "assert", "element_count": 4, "tool_active": "text_note"}] + shot("03-esc-dropped")
    S += [{"do": "key", "name": "Tab"}, W(4), {"do": "click", "at": B1}, W(4), {"do": "click", "at": B2}, W(6)] + text("A box note wraps at the width of the box") + PLACE + [
          {"do": "assert", "element_count": 5}] + shot("04-box-placed")
    S += [{"do": "click_registry", "id": "tab:annotate"}, W(4), {"do": "click_registry", "id": "text_note"}, W(6), {"do": "key", "name": "Tab"}, W(4),
          {"do": "click", "at": LEND}, W(4), {"do": "click", "at": LTXT}, W(6)] + text("Leader") + [{"do": "click", "at": OUT}, {"do": "wait_idle"},
          {"do": "assert", "element_count": 6}] + shot("05-leader-placed")
    S += [{"do": "click_registry", "id": "tab:annotate"}, W(4), {"do": "click_registry", "id": "text_note"}, W(6)] + [{"do": "key", "name": "Tab"}, W(4)] + [
          {"do": "click", "at": FACE}, W(6)] + text("NORTH") + PLACE + [{"do": "assert", "element_count": 7}] + shot("06-face-placed")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)
