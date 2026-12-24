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


loop=GLib.MainLoop(); PD='org.freedesktop.portal.Desktop'; PP='/org/freedesktop/portal/desktop'; IF='org.freedesktop.portal.'
bus.call_sync('org.freedesktop.DBus','/','org.freedesktop.DBus','RequestName',GLib.Variant('(su)',('org.gnome.SettingsDaemon.MediaKeys',0)),None,0,2000,None)
def shot(n):
  try: bus.call_sync('org.gnome.Shell.Screenshot','/org/gnome/Shell/Screenshot','org.gnome.Shell.Screenshot','Screenshot',GLib.Variant('(bbs)',(False,False,R+'/'+n+'.png')),None,0,8000,None)
  except Exception as e: print('  shot failed',e)
sig=[]
bus.signal_subscribe(PD,None,None,None,None,0,lambda c,s_,p,i,m,a:sig.append((time.time(),p,m,a.unpack())))
def pump(f,t):
  e=time.time()+t
  while time.time()<e:
    while GLib.MainContext.default().iteration(False): pass
    r=f()
    if r: return r
    time.sleep(.02)
V=GLib.Variant; cnt=[0]
def pc(iface,m,sg,args,opts,keys=None,name=None,t=12):
  cnt[0]+=1; tok='t%d'%cnt[0]; o=dict(opts); o['handle_token']=V('s',tok)
  if m=='CreateSession': o['session_handle_token']=V('s','s'+tok)
  h=bus.call_sync(PD,PP,IF+iface,m,V(sg,tuple(args)+(o,)),None,0,8000,None).unpack()[0]
  f=lambda:next((x[3] for x in sig if x[1]==h and x[2]=='Response'),None)
  r=pump(f,1.5)
  if r is None and name:
    shot(name)
    n=0
    for k in keys or []:
      key(*k); r=pump(f,.6); shot(name+'-%d'%(len(k)*0+n)) if not r else None; n+=1
      if r: print('  dialog accepted at key',k); break
    else: shot(name+'-after')
  return r or pump(f,2)
os.makedirs(os.environ['HOME']+'/.local/share/applications',exist_ok=True)
open(os.environ['HOME']+'/.local/share/applications/org.probe.Clip.desktop','w').write('[Desktop Entry]\nType=Application\nName=Probe Clip\nExec=true\n')
def reg():
  try: bus.call_sync(PD,PP,'org.freedesktop.host.portal.Registry','Register',V('(sa{sv})',('org.probe.Clip',{})),None,0,15000,None); print('registry: registered')
  except Exception as e: print('registry:',e)
reg()
def mk():
  global a
  a=P([sys.executable,S+'/harness/app.py','A'],**wl); wait(lambda:a.o,10); time.sleep(.7)

def start(tok=None,name='rd'):
  o={'types':V('u',1),'persist_mode':V('u',2)}
  if tok: o['restore_token']=V('s',tok)
  t=time.time(); se=pc('RemoteDesktop','CreateSession','(a{sv})',(),{})[1]['session_handle']
  print('select',pc('RemoteDesktop','SelectDevices','(oa{sv})',(se,),o)[0])
  r=pc('RemoteDesktop','Start','(osa{sv})',(se,''),{},[(15,),(57,),(15,),(15,),(57,)],name); print('start',r and (r[0],{k:(v if k!='restore_token' else '<token>') for k,v in r[1].items()}),'%.0fms'%((time.time()-t)*1000)); return se,(r or (0,{}))[1].get('restore_token')
try:
  se,tok=start(); mk()
  def ctrlv(se):
    for k,st in((29,1),(47,1),(47,0),(29,0)): bus.call_sync(PD,PP,IF+'RemoteDesktop','NotifyKeyboardKeycode',V('(oa{sv}iu)',(se,{},k,st)),None,0,3000,None)
  if tok:
    bus.call_sync(PD,se,IF+'Session','Close',None,None,0,3000,None); time.sleep(.5)
    se,tok2=start(tok,'rd2'); a('copy PORTAL-PASTE'); a('clear'); print(a('get')); ctrlv(se); time.sleep(.5); print('after portal Ctrl+V',a('get'))
except Exception as e: print('ERR',e)
fin('elapsed %.0fs'%(time.time()-T0))
