from gen import *
T=[690,450]; FL=[620,640]; R=[860,620]; V=[797,563]; E=[618,511]; ER=[866,485]
ed=dbl(T)
C=[
("select", ed+clk(T)+sh("f06-click-face")+clk(FL,["shift"])+sh("f07-shift-click-adds")+clk(E,["ctrl"])+sh("f08-ctrl-click-adds")
   +clk([1000,780])+drag([470,330],[960,820])+sh("f09-box-select")+key("A",["cmd"])+sh("f10-cmd-a")
   +clk([1000,780])+dbl(R)+sh("f11-double-click-face")+clk(R)+sh("f11b-triple-click-face")),
("tab", ed+mv(T)+key("Tab")+sh("f05-tab-once")+key("Tab")+sh("f05b-tab-twice")),
("movevertex", ed+clk(V)+sh("f12-vertex-selected")+reg("move")+clk(V)+key("ArrowUp")+mv([797,470])+sh("f13-move-vertex-z-lock-ghost")+txt("500\n")+sh("f14-move-vertex-500")),
("moveedge", ed+clk(E)+reg("move")+clk(E)+key("ArrowUp")+mv([618,430])+sh("f15a-move-edge-ghost")+txt("500\n")+sh("f15-move-edge-500")),
("moveface", ed+clk(T)+reg("move")+clk(T)+key("ArrowUp")+mv([690,380])+txt("500\n")+sh("f16-move-top-face-500")),
("edgelock", ed+clk(R)+reg("move")+clk(R)+mv(ER)+key("ArrowDown")+mv([930,560])+sh("f17-arrow-down-edge-lock")),
("rotate", ed+clk(T)+reg("rotate")+clk(T)+mv([760,420])+sh("f18-rotate-face-selected")),
("scale", ed+clk(T)+reg("scale")+clk(T)+mv([760,420])+sh("f19-scale-face-selected")),
("ppdrag", ed+reg("push_pull")+drag(T,[690,370])+sh("f20-push-pull-drag-released")+mv([690,330])+sh("f20b-after-release-move")),
("ppclick", ed+reg("push_pull")+clk(T)+mv([690,400])+sh("f21-push-pull-ghost")+txt("500\n")+sh("f22-push-pull-typed-500")+[W(30)]+dbl(FL)+sh("f23-double-click-repeat")),
("ppctrl", ed+reg("push_pull")+clk(T,["ctrl"])+mv([690,400])+txt("300\n")+sh("f24-push-pull-ctrl")),
("line", ed+reg("line")+clk(E)+clk([845,385])+key("Escape")+sh("f25-line-edge-to-edge-top")),
("arc", ed+reg("arc")+key("Tab")+sh("f26-arc-tab")+clk([520,484])+clk([630,729])+clk([600,580])+sh("f27-arc-front-face")
   +reg("modify")+clk([640,690])+sh("f28-arc-piece-selected")+clk([573,590])+sh("f28b-arc-edge-click")),
("rect", ed+reg("rectangle")+key("Tab")+sh("f29a-rect-tab")+clk([640,440])+clk([740,465])+sh("f29-rect-top-face")
   +reg("push_pull")+clk([690,452])+mv([690,400])+txt("300\n")+sh("f30-push-pull-inner-piece")),
("circle", ed+reg("circle")+key("Tab")+sh("f31a-circle-tab")+clk(T)+clk([740,455])+sh("f31-circle-top-face")),
("polygon", ed+reg("polygon")+key("Tab")+sh("f32a-polygon-tab")+clk(T)+clk([740,455])+sh("f32-polygon-top-face")),
("offset", ed+reg("offset")+clk(T)+mv([690,430])+txt("200\n")+sh("f33-offset-top-face")),
("handles", clk(T)+sh("f34-form-selected-handles")),
("handledrag", clk(T)+drag([690,450],[690,380])+sh("f35-handle-drag-top")),
]
script("form.fro",C,"audit_form.json")
