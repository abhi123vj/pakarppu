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


# End-to-end test of the shortcut and paste portals, with their real consent dialogs.
import glob,sqlite3
bad=[]; APP=os.environ['APP']; DB=os.environ['HOME']+'/.local/share/pakarppu/history.db'
env=dict(wl,DISPLAY=disp,XAUTHORITY=glob.glob(os.environ['XDG_RUNTIME_DIR']+'/.mutter-Xwaylandauth*')[0])
if os.environ.get('SCHEME'): env['ADW_DEBUG_COLOR_SCHEME']=os.environ['SCHEME']
bus.call_sync('org.freedesktop.DBus','/','org.freedesktop.DBus','RequestName',GLib.Variant('(su)',('org.gnome.SettingsDaemon.MediaKeys',0)),None,0,2000,None)
def shot(n):
  time.sleep(.35)
  try: bus.call_sync('org.gnome.Shell.Screenshot','/org/gnome/Shell/Screenshot','org.gnome.Shell.Screenshot','Screenshot',GLib.Variant('(bbs)',(False,False,R+'/'+n+'.png')),None,0,8000,None)
  except Exception as e: print('no screenshot',e)
def check(n,ok,info=''):
  print('PASS' if ok else 'FAIL',n,'' if ok else info)
  if not ok: bad.append(n); shot('fail%d'%len(bad))
def rows():
  c=sqlite3.connect('file:'+DB+'?mode=ro',uri=True); r=c.execute('select preview,pinned from entries where trash is null order by pinned desc,last_used_at desc').fetchall(); c.close(); return r
def names(): return [r[0] for r in rows()]
a=P([sys.executable,S+'/harness/app.py','A'],**wl); wait(lambda:a.o,10); time.sleep(.8)
def active(): return 'active True' in str(a('get',.12))
def do(l,n): key(30); a(l,.1); return wait(lambda:os.path.exists(DB) and names()[:1]==[n],5)
def run(*o): return sp.run([APP,*o],env=dict(os.environ,**env),timeout=10).returncode
def opened():
  # GNOME deactivates the old window at the key press, before the popup is ready
  ok=wait(lambda:not active(),5); time.sleep(.45); return ok and not active()
def closed(): return wait(active,5)
def clip():
  n=len(a.o); a('read text/plain;charset=utf-8',0); wait(lambda:len(a.o)>n,6); return ' '.join(a.o[n:])

def move(x,y):
  M=B+'.Session'
  for dx,dy in((5000,5000),(x-1279,y-799)): call(sess,M,'NotifyPointerMotionRelative',GLib.Variant('(dd)',(dx,dy))); time.sleep(.05)
def click(x,y):
  move(x,y)
  for s_ in(True,False): call(sess,B+'.Session','NotifyPointerButton',GLib.Variant('(ib)',(272,s_))); time.sleep(.05)
move(640,700); time.sleep(.8)  # the virtual pointer first appears in the hot corner
if not active(): key(1); wait(active,3)
ENTER,ESC,TAB,SPACE,DOWN,CTRL,SUPER,V=28,1,15,57,108,29,125,47
CONF=os.environ['HOME']+'/.config/pakarppu/config.toml'; TOKEN=os.environ['HOME']+'/.local/share/pakarppu/paste-permission'
def conf(): return open(CONF).read() if os.path.exists(CONF) else ''
def act(n): bus.call_sync('io.github.abhi123vj.Pakarppu','/io/github/abhi123vj/Pakarppu','org.gtk.Actions','Activate',GLib.Variant('(sava{sv})',(n,[],{})),None,0,5000,None)
def text(): return re.search(r"text '(.*)' active",str(a('get',.12))).group(1)
def tray(): return sp.run(['gsettings','get','org.gnome.shell.keybindings','toggle-message-tray'],capture_output=True,text=True).stdout.strip()
def appname(): return u.p.poll() is None
def start():
  global u; u=P([APP,'--background'],**env); time.sleep(1.5)

PART=sys.argv[3]  # shortcut or paste
def pick(): key(DOWN); time.sleep(.1); key(ENTER)
def paste_check(n):
  want=names()[1]; a('clear'); show(); pick(); t=time.time(); ok=wait(lambda:text()==want,4); check(n,ok,(want,text()))
  if ok: print('  pasted after %.0f ms including the test client'%((time.time()-t)*1000))
def gnome_shortcut_dialog(accept): click(848 if accept else 431,333)
def menu(item): click(863,145); time.sleep(.6); click(855,200+32*item); time.sleep(.8)  # real clicks: opening the menu moves the focus
def allow_paste():
  menu(0); shot('ask-paste'); click(711,522); time.sleep(4); shot('gnome-paste')
  click(885,323); time.sleep(.4); click(926,190); ok=wait(lambda:'auto-paste = true' in conf(),4); check('automatic paste is authorised',ok,conf()); time.sleep(.6); shot('paste-on'); key(ESC); closed()
def restart_portal():
  pids=sp.run(['pgrep','-f','libexec/xdg-desktop-portal(-gnome)?$'],capture_output=True,text=True).stdout.split()
  mine=[p for p in pids if ('XDG_RUNTIME_DIR='+os.environ['XDG_RUNTIME_DIR']).encode() in open('/proc/%s/environ'%p,'rb').read()]
  for p in mine: os.kill(int(p),15)
  time.sleep(3.5); return bool(mine)
def restart_app(): u.p.terminate(); u.p.wait(5); start(); time.sleep(.5)
# A custom shortcut on the same keys, as other clipboard managers set up.
MK='org.gnome.settings-daemon.plugins.media-keys'; CP='/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/copyq/'
def gs(*x): return sp.run(['gsettings',*x],capture_output=True,text=True).stdout.strip()
if PART=='shortcut':
  gs('set',MK,'custom-keybindings',"['%s']"%CP)
  for k_,v_ in(('name','CopyQ'),('command','true'),('binding','<Super>v')): gs('set',MK+'.custom-keybinding:'+CP,k_,v_)
def custom(): return gs('get',MK+'.custom-keybinding:'+CP,'binding')
start(); do('copy first','first'); do('copy second','second'); a('clear')
if PART=='shortcut':
  show=lambda:(key(SUPER,V),opened())
  run('--toggle'); opened(); shot('banner'); click(837,224); time.sleep(.6); shot('conflict')
  key(56,TAB); closed(); time.sleep(.5); check('leaving the question open declines nothing','shortcut-declined = true' not in conf(),conf())
  run('--toggle'); opened(); click(837,224); time.sleep(.6)
  key(ESC); time.sleep(.5); check('declining changes nothing',"<Super>v" in tray() and 'shortcut = true' not in conf() and 'shortcut-declined = true' in conf(),(tray(),conf()))
  act('shortcut'); time.sleep(.6); key(ENTER); time.sleep(2); shot('gnome-shortcut'); check('keys are released for the portal',"<Super>v" not in tray() and custom()=="''",(tray(),custom()))
  gnome_shortcut_dialog(False); time.sleep(.9); check('cancelling in GNOME restores the old shortcuts',"<Super>v" in tray() and custom()=="'<Super>v'" and 'shortcut = true' not in conf(),(tray(),conf())); shot('cancelled')
  act('shortcut'); time.sleep(.6); key(ENTER); time.sleep(2); gnome_shortcut_dialog(True)
  ok=wait(lambda:'shortcut = true' in conf(),4); time.sleep(.5); check('shortcut is set up',ok and custom()=="''",(conf(),custom())); shot('ready'); key(ESC); closed()
  key(SUPER,V); check('Super+V opens the popup',opened()); shot('opened')
  key(SUPER,V); check('Super+V closes it again',closed()); time.sleep(.6); check('and it stays closed',active())
  show(); pick(); closed(); time.sleep(.6); check('without permission nothing is typed',text()=='',text())
  key(CTRL,V); time.sleep(.3); check('manual paste works',text()=='first',text())
  restart_app(); key(SUPER,V); check('shortcut returns after an app restart without a dialog',opened()); key(ESC); closed()
  # another application takes the keys later
  sp.run(['gsettings','set','org.gnome.shell.keybindings','toggle-message-tray',"['<Super>v']"]); time.sleep(.5)
  run('--toggle'); opened(); shot('taken')
  act('shortcut'); time.sleep(.6); key(ENTER); time.sleep(1.6); key(ESC); closed(); key(SUPER,V); check('a later conflict can be fixed',"<Super>v" not in tray() and opened(),tray()); key(ESC); closed()
  ok=restart_portal(); key(SUPER,V); check('shortcut returns after a portal restart',ok and opened()); key(ESC); closed()
elif sys.argv[3]=='keys':
  show=lambda:(run('--toggle'),opened())
  show(); allow_paste()
  for name,combo in(('ctrl-shift-v','<Shift><Control>v'),('shift-insert','<Shift>Insert'),('ctrl-v','<Control>v')):
    c=conf(); c=re.sub('paste-keys = .*','paste-keys = "%s"'%name,c); open(os.environ['HOME']+'/.config/pakarppu/config.toml','w').write(c); restart_app(); want=names()[1]
    a('clear'); show(); pick(); closed(); time.sleep(.8); k=str(a('keys',.2)); check(name+' is sent to the window',combo in k,(k,text()))
    if name!='ctrl-shift-v': check(name+' pastes',text()==want,(want,text()))
else:
  show=lambda:(run('--toggle'),opened())
  a('size 760 300'); show(); click(863,145); time.sleep(.6); check('popup stays open under its menu',not active()); key(ESC); time.sleep(.5); check('Escape closes only the menu',not active())
  click(863,145); time.sleep(.6); click(1100,480); time.sleep(.5); click(1100,480); check('clicking another window with the menu open closes the popup',closed()); a('size 500 300')
  show(); menu(0); key(ESC); time.sleep(.4); check('cancelling leaves automatic paste off','auto-paste = true' not in conf()); allow_paste()
  check('permission file is private',os.path.exists(TOKEN) and os.stat(TOKEN).st_mode&0o777==0o600)
  for i in range(3): paste_check('automatic paste %d'%(i+1))
  time.sleep(.5); shot('after-paste')
  a('clear'); show(); key(31); time.sleep(.1); key(18); key(ENTER); check('paste from search',wait(lambda:text()=='second',4),text())
  a('clear'); show(); key(ESC); closed(); time.sleep(.6); check('Escape pastes nothing',text()=='',text())
  restart_app(); paste_check('paste works after an app restart')
  ok=restart_portal(); check('portal restarted',ok); paste_check('paste works after a portal restart')
  show(); menu(0); key(ESC); closed(); check('automatic paste can be turned off','auto-paste = false' in conf() and not os.path.exists(TOKEN),conf())
  a('clear'); show(); pick(); closed(); time.sleep(.6); check('nothing is typed once off',text()=='',text())
def ticks(): f=open('/proc/%d/stat'%u.p.pid).read().split(); return int(f[13])+int(f[14])
time.sleep(1); c=ticks(); time.sleep(3); check('no CPU while hidden',ticks()==c,ticks()-c)
log=''.join(l for l in open(R+'/err.log') if 'file monitor' not in l); check('clean log',not re.search('CRITICAL|WARN|panicked','\n'.join(l for l in log.splitlines() if 'portal stopped' not in l)),log[-1800:])
print('elapsed %.0fs'%(time.time()-T0)); fin('%d failed'%len(bad),1 if bad else 0)
