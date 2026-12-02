from gen import *
terms=["freehand","follow","protractor","axes","3dtext","shell","soften","walk","lookaround","zoomwindow","previous","flip","rotated","guide"]
C=[("strip", sh("g00-tool-strip"))]
for t in terms:
    C.append((t, txt(t)+[W(10)]+sh("g-"+t)+key("Escape")+key("Escape")))
script("form.fro",C,"audit_gaps.json")
