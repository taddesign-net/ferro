from gen import *
F=[690,560]; ed=dbl(F)
C=[("free", ed+reg("edit:free")+sh("f10-edit-free-button")+mv([634,631])+sh("f10b-hover-edge")+clk([634,631])+reg("move")+clk([634,631])+key("ArrowUp")+mv([634,570])+sh("f06c-move-edge-ghost")+txt("500\n")+sh("f06-move-edge-z-500")),
   ("arc", ed+reg("arc")+clk([534,591])+clk([800,476])+clk([620,500])+sh("f08-arc-on-face")),
   ("line", ed+reg("line")+clk([534,591])+[{"do":"double_click","at":[800,476]},{"do":"wait_idle"}]+sh("f09-line-on-face")),
   ("vertex", ed+reg("edit:free")+reg("move")+clk([836,712])+key("ArrowUp")+mv([836,650])+txt("300\n")+sh("f11-move-vertex-z-300"))]
script("floor.fro",C,"audit_floor2.json")
