import subprocess as sp,sys,os,time,re,threading
from gi.repository import Gio,GLib
S,R=sys.argv[1:3]; T0=time.time()
log=open(R+'/shell.log','w+')
sh=sp.Popen(['gnome-shell','--headless','--wayland','--virtual-monitor','1280x800','--wayland-display','wl-probe'],stdout=log,stderr=log)
procs=[sh]
def fin(m,rc=0):
  print(m); [p.terminate() for p in reversed(procs) if p.poll() is None]
  try: sh.wait(5)
  except Exception: sh.kill()
  sys.exit(rc)
def wait(f,t=15):
  e=time.time()+t
  while time.time()<e:
    r=f()
    if r: return r
    time.sleep(.05)
disp=wait(lambda:(re.search(r"X11 display (:\d+)",open(R+'/shell.log').read()) or [0,0])[1])
if not disp or not wait(lambda:os.path.exists(os.environ['XDG_RUNTIME_DIR']+'/wl-probe')): fin('shell did not start\n'+open(R+'/shell.log').read()[-3000:],1)
bus=Gio.bus_get_sync(Gio.BusType.SESSION)
def call(path,iface,m,a=None):
  return bus.call_sync('org.gnome.Mutter.RemoteDesktop',path,iface,m,a,None,0,5000,None)
time.sleep(3)
B='org.gnome.Mutter.RemoteDesktop'
sess=call('/org/gnome/Mutter/RemoteDesktop',B,'CreateSession').unpack()[0]; call(sess,B+'.Session','Start')
def key(*ks):
  for k in ks: call(sess,B+'.Session','NotifyKeyboardKeycode',GLib.Variant('(ub)',(k,True)));time.sleep(.02)
  for k in reversed(ks): call(sess,B+'.Session','NotifyKeyboardKeycode',GLib.Variant('(ub)',(k,False)));time.sleep(.02)
class P:
  def __init__(s,cmd,**env):
    s.o=[]; e=dict(os.environ); e.update(env)
    s.p=sp.Popen(cmd,stdin=sp.PIPE,stdout=sp.PIPE,stderr=open(R+'/err.log','a'),text=True,env=e); procs.append(s.p)
    threading.Thread(target=lambda:[s.o.append(l.strip()) for l in s.p.stdout],daemon=True).start()
  def __call__(s,l,w=.7):
    n=len(s.o); s.p.stdin.write(l+'\n'); s.p.stdin.flush(); time.sleep(w); return s.o[n:]
wl=dict(WAYLAND_DISPLAY='wl-probe',GDK_BACKEND='wayland'); wl0=dict(wl)
key(1);time.sleep(.5)  # leave overview
print('X display',disp)
import glob
auth=glob.glob(os.environ['XDG_RUNTIME_DIR']+'/.mutter-Xwaylandauth*')[0]
mon=P([os.environ.get('PROBE') or S+'/probe/target/release/probe'],DISPLAY=disp,XAUTHORITY=auth)
if not wait(lambda:mon.o,10): fin('probe failed: '+open(R+'/err.log').read(),1)
a=P([sys.executable,S+'/harness/app.py','A'],**wl); print('app:',wait(lambda:a.o,10)); time.sleep(1)
def ev(label,l):
  key(30); n=len(mon.o); a(l,.1); wait(lambda:len(mon.o)>n,6); time.sleep(.3); print(f'[{label}]',mon.o[n:] or 'NO EVENT')
print('focus:',a('get'))
ev('T1 first copy','copy hello-one'); ev('T1b second copy','copy hello-two'); ev('T1c same again','copy hello-two')
ev('T2 html','html'); ev('T3 password hint','secret hunter2'); ev('T4 1MB image','img 1000000'); ev('T4b 20MB image','img 20000000'); 
# restore + popup + focus return + injected paste
a('clear'); mon('set RESTORED-ITEM'); print('[T5 probe owns]',mon.o[-1])
a('popup',1); print('[T6 popup focus without token]',a('pget'),a('get')); a('pclose',.5); print('[T6b after popup close]',a('get'))
key(29,47); time.sleep(.5); print('[T7 injected Ctrl+V into Wayland app]',a('get'))
print('elapsed %.0fs'%(time.time()-T0)); fin('done')
