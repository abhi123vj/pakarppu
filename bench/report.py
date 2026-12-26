#!/usr/bin/env python3
"""Medians (and ranges) of the runs in the given folders."""
import sys,json,glob,collections,statistics as st
v=collections.defaultdict(list)
for d in sys.argv[1:]:
  for f in sorted(glob.glob(d+'/*.jsonl')):
    seen=collections.defaultdict(int); rows=[json.loads(l) for l in open(f) if l.startswith('{')]
    if not rows: print('EMPTY',f); continue
    for r in rows:
      k=(r['task'],r['label'],r['n']); m=r['metric']
      if m=='memory':
        for p in('shell','app'):
          if p in r:
            for q,x in r[p].items(): v[k+('mem %s | %s %s'%(r['at'],p,q),)].append(x)
        for q in('hwm','threads','processes'):
          if q in r: v[k+('mem %s | %s'%(r['at'],q),)].append(r[q])
      elif m in('alive','js-errors'): (m=='alive' and not r['ok']) and print('DIED',f)
      else:
        if m=='open': m='open first' if r['i']==0 else 'open again'
        if m=='keystroke': m='key first' if r['i']==0 else 'key next'
        if m=='peak': m='peak '+r['what']
        for q,x in r.items():
          if q not in('label','n','task','metric','i','what','seconds','mode'): v[k+(m+' '+q,)].append(x)
last=None
for k in sorted(v,key=lambda k:(k[0],k[2],k[1])):
  if k[:3]!=last: last=k[:3]; print('\n== %s %s n=%d'%last)
  x=[a for a in v[k] if a is not None]
  print('  %-52s %8.1f  [%.1f – %.1f] x%d%s'%(k[3],st.median(x),min(x),max(x),len(x),'' if len(x)==len(v[k]) else ' MISSING %d'%(len(v[k])-len(x))) if x else '  %s: all missing'%k[3])
