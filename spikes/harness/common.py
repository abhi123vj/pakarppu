# Starts the sandbox shell and provides helpers to drive it.
import subprocess as sp,sys,os,time,re,threading
from gi.repository import Gio,GLib
S,R=sys.argv[1:3]; T0=time.time()
log=open(R+'/shell.log','w+')
sh=sp.Popen(['gnome-shell','--headless','--wayland','--virtual-monitor',os.environ.get('MONITOR') or ('800x600' if sys.argv[3:]==['small'] else '1280x800'),'--wayland-display','wl-probe'],stdout=log,stderr=log)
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
