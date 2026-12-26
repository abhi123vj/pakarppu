import sys; sys.path.insert(0,sys.argv[1])
from common import *
import json,glob,sqlite3,hashlib,random,shutil
COND,N,TASK=sys.argv[4],int(sys.argv[5]),sys.argv[6]; LABEL=(sys.argv[7:]+[COND])[0]; HOME=os.environ['HOME']; APP=os.environ['APP']; BENCH=os.environ['BENCH']
now=lambda:time.monotonic()*1000
def out(**k): print(json.dumps(dict(label=LABEL,n=N,task=TASK,**k)),flush=True)
def js(code,t=60000):
  r=json.loads(bus.call_sync('org.gnome.Shell','/bench/Probe','bench.Probe','Run',GLib.Variant('(s)',(code,)),None,0,t,None).unpack()[0])
  if isinstance(r,dict) and 'error' in r: fin('probe: '+r['error'],1)
  return r
def mem(pid):
  d={l.split(':')[0]:int(l.split()[1])/1024 for l in open('/proc/%d/smaps_rollup'%pid) if l.endswith('kB\n')}
  return dict(rss=round(d['Rss'],1),pss=round(d['Pss'],1),uss=round(d['Private_Clean']+d['Private_Dirty'],1),anon=round(d['Anonymous'],1))
def hwm(pid): return int(next(l for l in open('/proc/%d/status'%pid) if l.startswith('VmHWM')).split()[1])/1024
def cpu(pid): # milliseconds of CPU of all threads
  t=0
  for f in glob.glob('/proc/%d/task/*/schedstat'%pid):
    try: t+=int(open(f).read().split()[0])
    except OSError: pass
  return t/1e6
def wakes(pid): return sum(int(l.split()[1]) for f in glob.glob('/proc/%d/task/*/status'%pid) for l in open(f) if l.startswith('voluntary'))
def tree(pid): # the process and all its descendants: CopyQ runs its clipboard monitor and provider as children
  r=[pid]
  for p in r:
    for f in glob.glob('/proc/%d/task/*/children'%p):
      try: r+=map(int,open(f).read().split())
      except OSError: pass
  return r
def each(f):
  r=[]
  for p in tree(app.pid):
    try: r.append(f(p))
    except (OSError,StopIteration,KeyError): p==app.pid and fin('the program ended',1)
  return r
def reaped(pid): # milliseconds of CPU of children that have ended, in steps of 10
  s=open('/proc/%d/stat'%pid).read().rpartition(')')[2].split(); return (int(s[13])+int(s[14]))*1000/os.sysconf('SC_CLK_TCK')
def appmem(): m=each(mem); return {k:round(sum(x[k] for x in m),1) for k in m[0]}
def appcpu(): return sum(each(cpu))+sum(each(reaped))
def appwakes(): return sum(each(wakes))
random.seed(7); W='alpha river stone window garden project meeting budget launch server client review forest letter number yellow silver market'.split()
def text(i):
  k=i%20
  if k<14: s=' '.join(random.choices(W,k=random.randint(3,25)))
  elif k<19: s='fn item_%d() {\n    let value = compute(%d);\n    println!("{}", value);\n}'%(i,i)
  else: s=' '.join(random.choices(W,k=800))
  return '%s #%d'%(s,i)
def png(i,size=(440,176)):
  from PIL import Image; import io
  b=io.BytesIO(); Image.effect_noise(size,40+i%50).convert('RGB').save(b,'PNG'); return b.getvalue()
IMG='img' in TASK
def seed_pakarppu():
  D=HOME+'/.local/share/pakarppu'; os.makedirs(HOME+'/.config/pakarppu'); open(HOME+'/.config/pakarppu/config.toml','w').write('shortcut-declined = true\nauto-paste = true\nmax-entries = %d\ntray = %s\n'%(max(N,10),os.environ.get('APPENV','').find('NOTRAY')<0 and 'true' or 'false'))
  p=start(); wait(lambda:os.path.exists(D+'/history.db'),10); time.sleep(1); p.terminate(); p.wait(5)
  c=sqlite3.connect(D+'/history.db'); t=int(time.time()*1000)
  for i in range(N):
    if IMG:
      b=png(i); h=hashlib.sha256(b).hexdigest()
      for f in(h,h+'.thumb.png'): open(D+'/images/'+f,'wb').write(png(i,(2560,1600)) if i==0 and 'scroll' in TASK and f==h else b)
      n=c.execute('insert into entries(hash,kind,preview,created_at,last_used_at) values(?,?,?,?,?)',(bytes.fromhex(h),'image','Image 440 × 176',1,t-i*1000)).lastrowid; c.execute("insert into entry_formats(entry_id,mime,data,file) values(?,'image/png',x'',?)",(n,h)); continue
    s=text(i); n=c.execute('insert into entries(hash,kind,preview,created_at,last_used_at,chars) values(?,?,?,?,?,?)',(hashlib.sha256(s.encode()).digest(),'text',s[:300],1,t-i*1000,len(s))).lastrowid
    c.execute('insert into entry_formats(entry_id,mime,data) values(?,?,?)',(n,'text/plain;charset=utf-8',s.encode()))
  c.commit(); c.close()
def seed_copyous():
  D=HOME+'/.local/share/copyous@boerdereinar.dev'; os.makedirs(D+'/images'); e=[]
  for i in range(N):
    k='Text'
    if IMG: f=D+'/images/%d.png'%i; open(f,'wb').write(png(i)); s='file://'+f; k='Image'
    else: s=text(i)
    e.append(dict(type=k,content=s,pinned=False,tag=None,datetime=time.strftime('%Y-%m-%dT%H:%M:%SZ',time.gmtime(time.time()-i)),metadata=None))
  json.dump(dict(version=2,entries=e),open(D+'/clipboard.json','w'))
  S_=HOME+'/.local/share/gnome-shell/extensions/copyous@boerdereinar.dev/schemas'
  for k,v in(('history-length',str(max(N,10))),('clipboard-history','keep-all')): sp.run(['gsettings','--schemadir',S_,'set','org.gnome.shell.extensions.copyous',k,v],check=True)
def qenv(): return dict(os.environ,**wl,DISPLAY=disp,XAUTHORITY=glob.glob(os.environ['XDG_RUNTIME_DIR']+'/.mutter-Xwaylandauth*')[0],TMPDIR=R,**({'QT_QPA_PLATFORM':os.environ['COPYQ_PLATFORM']} if os.environ.get('COPYQ_PLATFORM') else {}))
def copyq(script): # runs a script in the server
  r=sp.run(['copyq','eval','-'],input=script,env=qenv(),capture_output=True,text=True,timeout=60); return r.stdout.strip() if r.returncode==0 else None
def start_copyq():
  p=sp.Popen(['copyq'],env=qenv(),stdout=log,stderr=open(R+'/app.log','a')); procs.append(p)
  wait(lambda:copyq('isClipboardMonitorRunning()')=='true',15) or fin('CopyQ did not start',1); return p
def seed_copyq():
  # Without a tray, as here, CopyQ would minimize its window instead of hiding it.
  p=start_copyq(); s=["config('maxitems',%d);config('hide_main_window',true);config('confirm_exit',false);"%max(N,10)]
  for i in reversed(range(N)):
    if IMG: f=R+'/seed%d.png'%i; open(f,'wb').write(png(i)); s.append("var f=new File(%s);f.openReadOnly();write(0,'image/png',f.readAll());f.close();"%json.dumps(f))
    else: s.append("write(0,'text/plain',%s);"%json.dumps(text(i)))
  copyq('\n'.join(s)); copyq('exit()'); p.wait(20)
def start():
  e=dict(os.environ,**wl,DISPLAY=disp,XAUTHORITY=glob.glob(os.environ['XDG_RUNTIME_DIR']+'/.mutter-Xwaylandauth*')[0]); e.update(x.split('=',1) for x in os.environ.get('APPENV','').split() if '=' in x)
  p=sp.Popen([APP,'--background'],env=e,stdout=log,stderr=open(R+'/app.log','a')); procs.append(p); return p
owner=lambda:bus.call_sync('org.freedesktop.DBus','/','org.freedesktop.DBus','NameHasOwner',GLib.Variant('(s)',('io.github.abhi123vj.Pakarppu',)),None,0,1000,None).unpack()[0]
watching=lambda:open(R+'/app.log').read().count('watching the clipboard') if os.path.exists(R+'/app.log') else 0
wait(lambda:'bench.Probe' in str(bus.call_sync('org.gnome.Shell','/bench/Probe','org.freedesktop.DBus.Introspectable','Introspect',None,None,0,2000,None)) if True else 0,10)
cl=P([sys.executable,BENCH+'/client.py'],**wl); wait(lambda:'up' in cl.o,10); time.sleep(1)
if not any('active True' in o for o in cl.o[-2:]): key(1); time.sleep(1)
key(30); cl('clear',.2)
app=None; COPY=COND=='copyous'; QT=COND=='copyq'; CLASS='copyq' if QT else 'io.github.abhi123vj.Pakarppu'
shell0=cpu(sh.pid)
if COPY:
  seed_copyous(); r=js("return await lib.stall(()=>lib.enable('copyous@boerdereinar.dev'))"); out(metric='start',ms=round(r['ms'],1),shell_stall=round(r['stall'],1))
elif COND=='pakarppu':
  js("lib.Main.extensionManager.enableExtension('pakarppu@abhi123vj.github.io'); await lib.sleep(300)")
  seed_pakarppu(); w=watching(); t=now(); app=start(); wait(lambda:watching()>w,10); out(metric='start',ms=round(now()-t,1),cpu=round(cpu(app.pid),1))
elif QT:
  seed_copyq(); t=now(); app=start_copyq(); out(metric='start',ms=round(now()-t,1),cpu=round(appcpu(),1))
  c=copyq('count()'); c==str(N) or fin('CopyQ has %s entries instead of %d'%(c,N),1)
  # Opening needs a second process, as with a GNOME shortcut. This is its share.
  for i in range(10): t=now(); copyq('1'); out(metric='command',ms=round(now()-t,1))
time.sleep(4)
def snap(name,gc=True):
  if gc: js('lib.gc(); await lib.sleep(500); lib.gc();')
  time.sleep(.5); s=mem(sh.pid); r=dict(shell=s)
  if app: r.update(app=appmem(),hwm=round(sum(each(hwm)),1),threads=sum(each(lambda p:len(os.listdir('/proc/%d/task'%p)))),processes=len(tree(app.pid)))
  out(metric='memory',at=name,**r)
def total(): return cpu(sh.pid),(appcpu() if app else 0)
def span(name,f,**k):
  a=total(); r=f() or {}; b=total(); out(metric=name,shell_cpu=round(b[0]-a[0],1),app_cpu=round(b[1]-a[1],1),**r,**k)
isopen=lambda:js("return lib.copyous().clipboardDialog.visible") if COPY else js("return global.get_window_actors().some(a=>a.visible&&a.meta_window.get_wm_class()==='%s')"%CLASS)
def open_(): r=js("return await lib.stall(()=>lib.%s)"%('openCopyous()' if COPY else 'openCopyq(%s)'%json.dumps({k:v for k,v in qenv().items() if k in('DISPLAY','XAUTHORITY','TMPDIR','QT_QPA_PLATFORM')}) if QT else 'openPakarppu()')); time.sleep(.35); return dict(ms=round(r['ms'],1),shell_stall=round(r['stall'],1))
def close(): key(1); QT and time.sleep(.3); QT and isopen() and key(1); wait(lambda:not isopen(),4); time.sleep(.35)
def shot(n): bus.call_sync('org.gnome.Shell.Screenshot','/org/gnome/Shell/Screenshot','org.gnome.Shell.Screenshot','Screenshot',GLib.Variant('(bbs)',(False,False,R+'/'+n+'.png')),None,0,8000,None)
def idle(sec,name='idle'):
  w=appwakes() if app else 0
  def f(): time.sleep(sec); return {}
  a=total(); f(); b=total(); out(metric=name,seconds=sec,shell_cpu=round(b[0]-a[0],2),app_cpu=round(b[1]-a[1],2),app_wakes=(appwakes()-w) if app else 0)
def flood(n,ms,tag): c=cl.o.count('flooded'); cl('flood %d %d %s'%(n,ms,tag),0); wait(lambda:cl.o.count('flooded')>c,n*ms/1000*3+10); time.sleep(1.5)
bus.call_sync('org.freedesktop.DBus','/','org.freedesktop.DBus','RequestName',GLib.Variant('(su)',('org.gnome.SettingsDaemon.MediaKeys',0)),None,0,2000,None)
def recorded(start): # entries whose text starts like this, so that a program that missed copies is noticed
  if QT: return int(copyq("var n=0;for(var i=0;i<count();++i)if(str(read(i)).indexOf(%s)==0)++n;n"%json.dumps(start)))
  if COND!='pakarppu': return None
  c=sqlite3.connect(HOME+'/.local/share/pakarppu/history.db'); return c.execute('select count(*) from entries where substr(preview,1,?)=?',(len(start),start)).fetchone()[0]
def allow_paste(): # CopyQ's simulated keys make GNOME ask for permission, at the first or second paste
  ask=lambda:js("return global.get_window_actors().some(a=>a.visible&&a.meta_window.get_wm_class()==='xdg-desktop-portal-gnome')")
  for _ in range(3):
    open_(); time.sleep(.2); key(28)
    if wait(ask,2): break
  else: fin('GNOME did not ask for permission to paste',1)
  time.sleep(1); key(57); time.sleep(.5); key(15); key(15); time.sleep(.3); key(28); time.sleep(1); shot('allowed'); ask() and fin('the permission dialog is still open',1)
def main():
  snap('idle, never opened'); idle(10)
  if COND!='none':
    for i in range(8): span('open',open_,i=i); (i==0 and (time.sleep(.5),shot('open'),snap('open',False))); close()
    snap('hidden after 8 openings'); idle(10,'idle-after')
    open_()
    for i,k in enumerate((34,30,19,32,18,49)): # g a r d e n
      span('keystroke',lambda:(key(k),time.sleep(.35)) and {},i=i)
    shot('search'); [key(1) for _ in range(2 if COPY and isopen() else 1)]; time.sleep(.6)
    if isopen(): close()
    if QT and not IMG: allow_paste()
    for i in range(0 if IMG else 6):
      cl('clear',.2); open_(); time.sleep(.2); c=len(cl.o); t=now(); key(28); ok=wait(lambda:any(o.startswith('text') for o in cl.o[c:]),4)
      out(metric='paste',ms=round(float(next(o for o in cl.o[c:] if o.startswith('text')).split()[1])-t,1) if ok else None); time.sleep(.5)
  span('100 copies',lambda:flood(100,50,'one'))
  out(metric='recorded of 100',copies=recorded('one '))
  snap('after 100 copies')
def big():
  global PIC4K
  from PIL import Image, ImageFilter
  PIC4K=R+'/4k.png'; random.seed(7); im=Image.effect_noise((3840,2160),40).convert('RGB').filter(ImageFilter.GaussianBlur(1)); im.save(PIC4K,'PNG')
  snap('before'); key(30)
  for k,a in(('text',10_000_000),('file',PIC4K)):
    peak=[0,0]; stop=[0]
    def watch():
      while not stop[0]: peak[0]=max(peak[0],mem(sh.pid)['anon']); peak[1]=max(peak[1],appmem()['anon'] if app else 0); time.sleep(.02)
    th=threading.Thread(target=watch); th.start(); span(k,lambda:(cl('%s %s'%(k,a),0),time.sleep(10 if k=='file' else 3)) and {}); stop[0]=1; th.join(); out(metric='peak',what=k,shell_anon=peak[0],app_anon=peak[1]); snap('after '+k)
  if COND in('copyq','pakarppu'): out(metric='recorded of 2',copies=(int(copyq('count()')) if QT else sqlite3.connect(HOME+'/.local/share/pakarppu/history.db').execute('select count(*) from entries').fetchone()[0])-N)
def soak():
  snap('0'); 
  for r in range(1,7):
    flood(300,25,'soak%d'%r)
    if COND!='none':
      for _ in range(10): open_(); close()
    snap(str(r*300)+' copies, '+str(r*10)+' openings')
def startonly():
  snap('idle')
  for i in range(6): span('open',open_,i=i); close()
  snap('hidden'); idle(10); open_()
  for i,k in enumerate((34,30,19,32)): span('keystroke',lambda:(key(k),time.sleep(.35)) and {},i=i)
  key(1)
def scale(want):
  D='org.gnome.Mutter.DisplayConfig'; c=lambda m,a=None:bus.call_sync(D,'/org/gnome/Mutter/DisplayConfig',D,m,a,None,0,5000,None).unpack()
  serial,mons,_,_=c('GetCurrentState'); (conn,*_),modes,_=mons[0]; m=next(m for m in modes if m[6].get('is-current')); s=min(m[5],key=lambda x:abs(x-want))
  c('ApplyMonitorsConfig',GLib.Variant('(uua(iiduba(ssa{sv}))a{sv})',(serial,1,[(0,0,s,0,True,[(conn,m[0],{})])],{}))); time.sleep(2); out(metric='display',mode=m[0],scale=round(s,3)); return s
def frames(): # GTK's own report of each frame, from GDK_DEBUG=frames
  r=[]
  for l in open(R+'/app.log'):
    if 'interval=' in l: r.append({k:float(v) for k,v in re.findall(r'(\w+)=\s*(-?[\d.]+)',l)})
  return r
def scroll():
  s=scale(float(os.environ.get('SCALE') or 1)); w,h=map(int,re.match(r'(\d+)x(\d+)',os.environ['MONITOR']).groups()); w,h=w/s,h/s; M=B+'.Session'
  def axis(dy,f=0): call(sess,M,'NotifyPointerAxis',GLib.Variant('(ddu)',(0.,float(dy),f)))
  # The popup opens at the pointer or in the middle, so the middle is over it.
  for _ in range(8):
    x,y,_m=js('return global.get_pointer()'); dx,dy=w/2-x,h/2-y
    if abs(dx)+abs(dy)<20: break
    call(sess,M,'NotifyPointerMotionRelative',GLib.Variant('(dd)',(dx,dy))); time.sleep(.2)
  js('lib.Main.overview.hide(); await lib.sleep(600)')
  for i in range(5): span('open',open_,i=i); close()
  snap('idle'); open_(); time.sleep(.5)
  # The popup opened with its corner at the pointer. Move over the list.
  call(sess,M,'NotifyPointerMotionRelative',GLib.Variant('(dd)',(200.,250.))); time.sleep(.5)
  def go(name,step,n):
    a=len(frames()); t0=total(); t=time.monotonic()
    for i in range(n): step(i); t+=1/165; d=t-time.monotonic(); d>0 and time.sleep(d)
    sec=n/165; b=total(); time.sleep(.3); f=frames()[a:]; iv=sorted(x['interval'] for x in f if 0<x.get('interval',0)<200)
    work=sorted(x['frame_end']-x.get('layout_start',x.get('paint_start',0)) for x in f if 'frame_end' in x)
    q=lambda v,p:round(v[min(len(v)-1,int(len(v)*p))],1) if v else None
    out(metric=name,frames_per_s=round(len(iv)/sec),interval_median=q(iv,.5),interval_p95=q(iv,.95),interval_max=q(iv,1),late_percent=round(100*sum(x>9.1 for x in iv)/max(1,len(iv)),1),work_median=q(work,.5),work_p95=q(work,.95),app_cpu_percent=round((b[1]-t0[1])/sec/10),shell_cpu_percent=round((b[0]-t0[0])/sec/10))
  shot('scroll-start')
  go('scroll down',lambda i:axis(6),660); shot('scroll-down'); go('scroll fast',lambda i:axis(40 if i//110%2 else -40),660); shot('scroll-fast')
  P_='/proc/%d/'%app.pid; fds=[os.readlink(f) for f in glob.glob(P_+'fd/*') if os.path.islink(f)]
  out(metric='NVIDIA',libraries=len({l.split()[-1] for l in open(P_+'maps') if 'nvidia' in l.lower() and '.so' in l}),open_devices=sum('/dev/nvidia' in f for f in fds))
  snap('open'); close(); snap('hidden')
  if IMG:
    open_(); time.sleep(.5)
    go('enlarge a picture',lambda i:i==0 and key(57),200); shot('enlarged'); key(1); time.sleep(.6); close()
{'scroll':scroll,'scrollimg':scroll,'main':main,'mainimg':main,'big':big,'soak':soak,'start':startonly}[TASK]()
if app: out(metric='alive',ok=app.poll() is None)
j=[l for l in open(R+'/shell.log').read().splitlines() if 'JS ERROR' in l]; j and out(metric='js-errors',lines=j[:4])
fin('',0)
