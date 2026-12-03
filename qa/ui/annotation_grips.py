import json, sys
# Generates qa/ui/annotation_grips.json (M7-7.13.8.4, ADR 0016):
#   python3 qa/ui/annotation_grips.py qa/ui/annotation_grips.json
# A wrapped text note with a leader and a 4 m dimension. Selected, the note
# shows its move, leader-end and width grips and the dimension its line
# grip; each drag is one set_text_note / set_dimension.
CAL = len(sys.argv) > 2
def W(n=8): return {"do": "wait_frames", "n": n}
def shot(n): return [W(6), {"do": "screenshot", "name": n}]
def xyz(x, y, z=0): return {"x": x, "y": y, "z": z}
PLANE = {"kind": "plane", "x_dir": xyz(1, 0), "up": xyz(0, 1)}
S = [{"do": "resize", "size": [1440, 900]}, {"do": "key", "name": "Escape"}, W(2), {"do": "key", "name": "Escape"}, W(2),
     {"do": "open", "path": "fixtures/empty.fro"}, {"do": "wait_idle"},
     {"do": "run_command", "command": {"command": "create_text_note", "content": "Grip me", "scope": "model",
                                       "origin": xyz(1000, 3000), "facing": PLANE, "width": 3000, "height": 300,
                                       "leaders": [{"end": xyz(0, 1000)}]}},
     {"do": "run_command", "command": {"command": "create_dimension", "scope": "model", "offset": 800,
                                       "references": [{"kind": "point", "at": xyz(0, 0)}, {"kind": "point", "at": xyz(4000, 0)}]}},
     {"do": "wait_idle"}, {"do": "key", "name": "Escape"}, W(2),
     {"do": "select", "category": "text_notes"}, W(6)] + shot("00-note-grips")
if CAL:
    S += [{"do": "select", "category": "dimensions"}, W(6)] + shot("00b-dimension-grips")
else:
    # Grip pixels at 1440 × 900 (default 3D view); each drag goes off its grip.
    LEADER, WIDTH = [[642, 533], [590, 610]], [[810, 539], [887, 564]]
    MOVE, DIM = [[712, 512], [770, 470]], [[702, 556], [665, 610]]
    def drag(a, label):
        return [{"do": "drag", "from": a[0], "to": a[1]}, {"do": "wait_idle"}, W(4), {"do": "assert", "undo_label": label}]
    S += drag(LEADER, "Set text note") + shot("01-leader-end-dragged")
    S += drag(WIDTH, "Set text note") + shot("02-width-dragged")
    S += drag(MOVE, "Set text note") + shot("03-note-moved")
    S += [{"do": "select", "category": "dimensions"}, W(6)] + drag(DIM, "Set dimension") + shot("04-dimension-line-dragged")
S += [{"do": "assert", "no_panic": True}, {"do": "quit"}]
json.dump({"steps": S}, open(sys.argv[1], "w"), indent=1)
