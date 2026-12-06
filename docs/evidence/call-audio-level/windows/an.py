import sys,re
tag=sys.argv[1]
w=open(f'watch_{tag}.log').read().splitlines()
t=open(f'test_{tag}.log').read()
ev={m.group(1):int(m.group(2)) for m in re.finditer(r'DUCK (recording=true playing=true|ending|dropped)[^\n]*epoch=(\d+)',t)}
rows=[(int(l.split()[1]),float(l.split()[2])) for l in w if l.startswith('F2 ')]
on=ev['recording=true playing=true']; off=ev['dropped']
print(ev, 'rows',len(rows))
def m(sel):
    v=[x for _,x in sel]; return (sum(v)/len(v),min(v),max(v),len(v)) if v else None
base=[r for r in rows if r[0]<on-300]
run=[r for r in rows if on+500<r[0]<off-300]
aft=[r for r in rows if r[0]>off+1000]
print('baseline',m(base)); print('during',m(run)); print('after',m(aft))
for e,x in rows:
    if on-1500<e<on+2500 or off-500<e<off+2500: print(e-on, x)
