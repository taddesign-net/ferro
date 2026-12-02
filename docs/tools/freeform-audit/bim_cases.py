from gen import *
import sys
fx={"wall":dict(F=[720,540],PP=[690,600],EDGE=[733,414],R=[[650,480],[780,600]],ARC=[[640,397],[800,682],[650,600]],LINE=[[640,397],[800,682]]),
    "floor":dict(F=[690,560],PP=[690,500],EDGE=[634,631],R=[[600,540],[760,590]],ARC=[[534,591],[892,530],[700,560]],LINE=[[534,591],[892,530]]),
    "column":dict(F=[670,520],PP=[630,520],EDGE=[671,286],R=[[650,450],[700,560]],ARC=None,LINE=None)}
for n,d in fx.items():
    F=d["F"]; p=n[0]
    C=[("dbl", dbl(F)+sh(f"{p}01-double-click")),
       ("select", clk(F)+sh(f"{p}02-selected-grips")),
       ("ppclick", dbl(F)+reg("push_pull")+clk(F)+mv(d["PP"])+sh(f"{p}03a-push-pull-ghost")+txt("300\n")+sh(f"{p}03-push-pull-300")),
       ("ppdrag", dbl(F)+reg("push_pull")+drag(F,d["PP"])+sh(f"{p}04-push-pull-drag")),
       ("rect", dbl(F)+reg("rectangle")+clk(d["R"][0])+clk(d["R"][1])+sh(f"{p}05-rectangle-on-face")),
       ("subedge", dbl(F)+reg("rectangle")+clk(d["R"][0])+clk(d["R"][1])+reg("modify")+mv(d["EDGE"])+sh(f"{p}06a-hover-edge")+key("Tab")+sh(f"{p}06b-tab")+clk(d["EDGE"])
            +reg("move")+clk(d["EDGE"])+key("ArrowUp")+mv([d["EDGE"][0],d["EDGE"][1]-60])+sh(f"{p}06c-move-edge-ghost")+txt("500\n")+sh(f"{p}06-move-edge-z-500")),
       ("movenoedit", clk(F)+reg("move")+clk(F)+mv([F[0]+60,F[1]])+sh(f"{p}07-move-element-ghost")),
    ]
    if d["ARC"]:
        a=d["ARC"]; l=d["LINE"]
        C+=[("arc", dbl(F)+reg("arc")+clk(a[0])+clk(a[1])+clk(a[2])+sh(f"{p}08-arc-on-face")),
            ("line", dbl(F)+reg("line")+clk(l[0])+[{"do":"double_click","at":l[1]},{"do":"wait_idle"}]+sh(f"{p}09-line-on-face"))]
    script(f"{n}.fro",C,f"audit_{n}.json")
