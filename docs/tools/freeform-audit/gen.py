import json,sys
P={"do":"assert","edit_state":"?","undo_label":"?","selection_count":999,"tool_active":"?"}
def sh(n): return [{"do":"wait_frames","n":4},{"do":"screenshot","name":n},dict(P)]
def W(n=12): return {"do":"wait_frames","n":n}
def clk(p,m=None):
    d={"do":"click","at":p}
    if m: d["mods"]=m
    return [d,W()]
def reg(i): return [{"do":"click_registry","id":i},{"do":"wait_idle"}]
def dbl(p): return [{"do":"double_click","at":p},{"do":"wait_idle"}]
def mv(p): return [{"do":"move","at":p},W(4)]
def txt(t): return [{"do":"text","text":t},{"do":"wait_idle"}]
def key(k,m=None):
    d={"do":"key","name":k}
    if m: d["mods"]=m
    return [d,W(4)]
def drag(a,b): return [{"do":"drag","from":a,"to":b},{"do":"wait_idle"}]
def script(fixture,cases,out):
    s=[{"do":"resize","size":[1400,900]}]
    for name,steps in cases:
        s+=[{"do":"key","name":"Escape"},{"do":"wait_idle"},{"do":"key","name":"Escape"},{"do":"wait_idle"},{"do":"key","name":"Escape"},{"do":"wait_idle"},{"do":"click_registry","id":"modify"},{"do":"wait_idle"},{"do":"open","path":fixture},{"do":"wait_idle"},{"do":"screenshot","name":"_case-"+name}]+steps
    s+=[{"do":"assert","no_panic":True},{"do":"quit"}]
    json.dump({"steps":s},open(out,"w"),indent=0)
