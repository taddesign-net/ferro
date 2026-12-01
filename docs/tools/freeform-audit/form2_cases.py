from gen import *
T=[690,450]; FL=[620,640]; E=[618,511]
ed=dbl(T)
C=[
("line", ed+reg("line")+clk(E)+[{"do":"double_click","at":[845,385]},{"do":"wait_idle"}]+sh("f25-line-edge-to-edge-top")+reg("modify")+clk([760,400])+sh("f25b-line-piece-selected")),
("polygon", ed+reg("polygon")+key("Tab")+sh("f32a-polygon-tab")+clk([640,440])+clk([740,440])+clk([700,480])+clk([640,440])+sh("f32-polygon-top-face")),
("handledrag", clk(T)+drag([704,427],[704,360])+sh("f35-handle-drag-top")),
("pprepeat", ed+reg("push_pull")+clk(T)+mv([690,400])+txt("500\n")+reg("push_pull")+[W(30)]+dbl(FL)+sh("f23-double-click-repeat-tool-active")),
("archover", ed+reg("arc")+clk([520,484])+clk([630,729])+clk([600,580])+reg("modify")+mv([602,607])+sh("f28c-arc-hover")+clk([602,607])+sh("f28d-arc-click")),
("ppdragbig", ed+reg("push_pull")+drag(T,[690,300])+sh("f20c-push-pull-long-drag")),
]
script("form.fro",C,"audit_form2.json")
