import re,sys
cur=None; rows={}; order=[]
for l in open(sys.argv[1]):
    m=re.search(r'screenshot: ok \(.*/(\S+)\.png',l)
    if m: cur=m.group(1); order.append(cur); rows[cur]={}; continue
    m=re.search(r'FAIL (\w+): expected "[?9]+", got "([^"]*)"',l)
    if m and cur: rows[cur][m.group(1)]=m.group(2); continue
    if 'FAIL' in l or 'PASS' in l: print(l.strip())
for k in order:
    if k.startswith('_case'): continue
    r=rows[k]; print(f"{k:34s} edit={r.get('edit_state','')!s:7s} tool={r.get('tool_active','')!s:10s} undo={r.get('undo_label','')!s:12s} sel={r.get('selection_count','')}")
