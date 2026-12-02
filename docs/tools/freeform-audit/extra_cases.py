from gen import *
T=[690,450]; V=[797,563]; E=[618,511]
ed=dbl(T)
C=[("hover", ed+mv(V)+sh("x02-hover-vertex")+mv(E)+sh("x03-hover-edge")+mv(T)+sh("x04-hover-face")),
   ("ctrl", ed+clk(T)+clk([620,640],["ctrl"])+sh("x08-ctrl-click")),
   ("archover", ed+reg("arc")+clk([520,484])+clk([630,729])+clk([600,580])+reg("modify")+mv([602,607])+sh("x28-arc-hover")+clk([602,607])+sh("x28b-arc-click"))]
script("form.fro",C,"audit_extra.json")
C=[("free", dbl([670,520])+clk([210,293])+sh("c10-properties-edit-free")),
   ("strip", dbl([670,520])+reg("edit:free")+sh("c11-edit-free-registry"))]
script("column.fro",C,"audit_column2.json")
