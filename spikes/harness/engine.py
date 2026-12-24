from common import *
# End-to-end test of the engine: real Wayland app, real Mutter, real database.
import glob,hashlib,signal
def auth(): return max(glob.glob(os.environ['XDG_RUNTIME_DIR']+'/.mutter-Xwaylandauth*'),key=os.path.getmtime)
DB=R+'/data/history.db'; bad=[]
def engine():
  e=P([os.environ['ENGINE'],DB],DISPLAY=disp,XAUTHORITY=auth())
  if not wait(lambda:'ready' in e.o,10): fin('engine failed: '+open(R+'/err.log').read(),1)
  wait(lambda:open(R+'/err.log').read().count('watching the clipboard')>=len([p for p in procs if p.args[0]==os.environ['ENGINE']]),5); return e
def ask(e,l,t=8):
  n=len(e.o); e(l,0); wait(lambda:len(e.o)>n and (e.o[-1]=='ok' or e.o[-1].startswith('error')),t); return e.o[n:]
def rows(e,q=''): return [x.split('|') for x in ask(e,('list '+q).strip())[:-1]]
def tops(e): return [r[3].strip('"') for r in rows(e)]
def check(n,ok,info=''):
  print('PASS' if ok else 'FAIL',n,'' if ok else info)
  if not ok: bad.append(n)
def until(e,f,t=6): return wait(lambda:f(tops(e)),t)
a=P([sys.executable,S+'/harness/app.py','A'],**wl); wait(lambda:a.o,10); time.sleep(1)
def do(l): key(30); a(l,.1)
def read(m):
  n=len(a.o); a('read '+m,0); wait(lambda:len(a.o)>n,8); return ' '.join(a.o[n:])
e=engine()
do('copy one'); check('copy is stored',until(e,lambda t:t==['one']),tops(e))
do('copy two'); do('copy one'); check('duplicate moves up',until(e,lambda t:t==['one','two']),tops(e))
do('html'); check('html item stored',until(e,lambda t:t[0]=='x'),tops(e))
do('secret hunter2'); time.sleep(.6); check('password hint skipped','hunter2' not in str(tops(e)),tops(e))
do('img 50000'); time.sleep(.6); check('broken image skipped',len(tops(e))==3,tops(e))
big=(b'0123456789abcdef'*(3000000//16)); h=hashlib.sha256(big).hexdigest()[:12]
do('big 3000000'); check('3 MB text stored',until(e,lambda t:t[0].startswith('0123')),tops(e))
do('big 20000000'); time.sleep(1.5); check('copy over the size limit skipped',len(tops(e))==4,tops(e))
def rid(p): return next(r[0] for r in rows(e) if r[3].strip('"').startswith(p))
i=rid('x'); r=ask(e,'restore '+i); g=read('text/html'); check('restore keeps html',r==['ok'] and "<b>x</b>" in g,(r,g))
g=read('text/plain;charset=utf-8'); check('restore keeps text',"b'x'" in g,g)
ask(e,'restore '+rid('0123')); g=read('text/plain;charset=utf-8'); check('restore 3 MB through chunks',h in g,g[:90])
ask(e,'restore '+rid('two')); a('clear',.1); key(29,47); time.sleep(.4); g=a('get',.2); check('Ctrl+V pastes the restored item',"'two'" in str(g),g)
check('restored item moves to the top',tops(e)[0]=='two',tops(e)); check('restoring adds no entry',len(tops(e))==4,tops(e))
IM=R+'/data/images'; nf=lambda:len(os.listdir(IM))
key(30); h=a('png 1200 800',1)[0].split()[-1]; check('image stored',until(e,lambda t:t[0]=='Image 1200 × 800'),tops(e)); check('image and thumbnail are files',nf()==2,os.listdir(IM))
check('database stays small',os.path.getsize(DB)<4_000_000,os.path.getsize(DB))
do('png 1200 800'); time.sleep(1); check('same image is not stored twice',len(tops(e))==5 and nf()==2,tops(e))
do('copy between'); until(e,lambda t:t[0]=='between'); r=ask(e,'restore '+rid('Image')); g=read('image/png'); check('restored image is identical',r==['ok'] and h in g,(r,g[:90]))
g=read('text/html'); check('restored image keeps its html','img src' in g,g)
ask(e,'delete '+rid('Image')); check('deleting an image deletes its files',nf()==0,os.listdir(IM)); ask(e,'delete '+rid('between'))
pr=P([os.environ['PROBE']],DISPLAY=disp,XAUTHORITY=auth()); wait(lambda:pr.o,5)
ask(e,'exclude keepass, Probe'.replace(', ',',')); pr('set from-excluded'); time.sleep(.8); check('excluded X11 program is ignored','from-excluded' not in tops(e),tops(e))
do('copy from-wayland'); check('other programs still recorded',until(e,lambda t:t[0]=='from-wayland'),tops(e)); ask(e,'delete '+rid('from-wayland'))
ask(e,'exclude keepass'); pr('set from-allowed'); check('recorded again once allowed',until(e,lambda t:t[0]=='from-allowed'),tops(e)); ask(e,'delete '+rid('from-allowed')); do('copy two'); until(e,lambda t:t[0]=='two')
ask(e,'pause'); do('copy paused-text'); time.sleep(.6); check('nothing stored while paused',len(tops(e))==4,tops(e))
ask(e,'resume'); do('copy three'); check('resume works',until(e,lambda t:t[0]=='three'),tops(e))
for k in range(8): a('copy burst%d'%k,.03)
check('last of a rapid burst is stored',until(e,lambda t:t[0]=='burst7'),tops(e))
ask(e,'pin '+rid('one')); ask(e,'clear'); check('clear keeps pinned',tops(e)==['one'],tops(e))
def ticks(): f=open('/proc/%d/stat'%e.p.pid).read().split(); return int(f[13])+int(f[14])
def sw(): return sum(int(l.split()[1]) for t in os.listdir('/proc/%d/task'%e.p.pid) for l in open('/proc/%d/task/%s/status'%(e.p.pid,t)) if l.startswith('voluntary'))
c,w=ticks(),sw(); time.sleep(4); check('idle engine never wakes',ticks()==c and sw()==w,(ticks()-c,sw()-w))
e.p.stdin.close(); e.p.wait(5); check('clean exit',e.p.returncode==0,e.p.returncode)
e=engine(); check('history survives restart',tops(e)==['one'],tops(e))
# Xwayland of this sandbox only: a child of the shell started above
x=[p for p in sp.run(['pgrep','-P',str(sh.pid),'Xwayland'],capture_output=True,text=True).stdout.split()]
if x:
  n=open(R+'/err.log').read().count('watching the clipboard'); os.kill(int(x[0]),signal.SIGKILL)
  ok=wait(lambda:open(R+'/err.log').read().count('watching the clipboard')>n,12)
  do('copy after-restart'); check('recovers when Xwayland restarts',ok and until(e,lambda t:t==['one','after-restart']),(ok,tops(e),sh.poll()))
else: check('found sandbox Xwayland',False)
log=open(R+'/err.log').read(); check('no clipboard text in logs',not any(s in log for s in('hunter2','burst','three','0123456789')))
print('elapsed %.0fs'%(time.time()-T0)); fin('%d failed'%len(bad),1 if bad else 0)
