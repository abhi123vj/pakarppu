from common import *
# An update replaces the program while it runs: the popup offers a restart, which starts the new file and keeps the history.
import glob,shutil,sqlite3
bad=[]; HOME=os.environ['HOME']; BIN=HOME+'/bin/pakarppu'; DB=HOME+'/.local/share/pakarppu/history.db'; os.makedirs(HOME+'/bin'); shutil.copy2(os.environ['APP'],BIN)
env=dict(wl,DISPLAY=disp,XAUTHORITY=glob.glob(os.environ['XDG_RUNTIME_DIR']+'/.mutter-Xwaylandauth*')[0])
bus.call_sync('org.freedesktop.DBus','/','org.freedesktop.DBus','RequestName',GLib.Variant('(su)',('org.gnome.SettingsDaemon.MediaKeys',0)),None,0,2000,None)
def shot(n):
  time.sleep(.5); bus.call_sync('org.gnome.Shell.Screenshot','/org/gnome/Shell/Screenshot','org.gnome.Shell.Screenshot','Screenshot',GLib.Variant('(bbs)',(False,False,R+'/'+n+'.png')),None,0,8000,None)
def check(n,ok,info=''): print('PASS' if ok else 'FAIL',n,'' if ok else info); ok or bad.append(n)
def names():
  c=sqlite3.connect('file:'+DB+'?mode=ro',uri=True); r=[x[0] for x in c.execute('select preview from entries where trash is null order by last_used_at desc')]; c.close(); return r
a=P([sys.executable,S+'/harness/app.py','A'],**wl); wait(lambda:a.o,10); time.sleep(.8)
active=lambda:'active True' in str(a('get',.12))
def records(t): key(30); a('copy '+t,.1); return wait(lambda:names()[:1]==[t],4)
CONF=HOME+'/.config/pakarppu'; os.makedirs(CONF); open(CONF+'/config.toml','w').write('shortcut-declined = true\n')
def toggle(): sp.run([BIN,'--toggle'],env=dict(os.environ,**env),timeout=10)
def replace(): shutil.copy2(os.environ['APP'],BIN+'.new'); os.replace(BIN+'.new',BIN) # as dpkg does
exe=lambda:os.readlink('/proc/%d/exe'%u.p.pid)
watching=lambda:open(R+'/err.log').read().count('watching the clipboard')
def move(x,y):
  M=B+'.Session'
  for dx,dy in((5000,5000),(x-1279,y-799)): call(sess,M,'NotifyPointerMotionRelative',GLib.Variant('(dd)',(dx,dy))); time.sleep(.05)
def click(x,y):
  move(x,y)
  for d in(True,False): call(sess,B+'.Session','NotifyPointerButton',GLib.Variant('(ib)',(272,d))); time.sleep(.05)
def act(n): bus.call_sync('io.github.abhi123vj.Pakarppu','/io/github/abhi123vj/Pakarppu','org.gtk.Actions','Activate',GLib.Variant('(sava{sv})',(n,[],{})),None,0,5000,None)
restart=lambda:act('restart')
move(640,700); time.sleep(.8)  # the virtual pointer first appears in the hot corner
if not active(): key(1); wait(active,3)
u=P([BIN,'--background'],**env); time.sleep(1.5); check('records at first',records('before'))
toggle(); wait(lambda:not active(),5); shot('current'); key(1); wait(active,5)
replace(); check('the old file is still running',exe().endswith('(deleted)'),exe())
toggle(); wait(lambda:not active(),5); shot('updated')
for i in range(4):
  n=watching(); click(840,223) if i==0 else restart(); ok=wait(lambda:watching()>n,8); time.sleep(.8); check('restart %d runs the new file'%(i+1),ok and u.p.poll() is None and exe()==BIN,(ok,u.p.poll()))
  shot('restarted%d'%i); shown=not active(); check('the popup is shown again',shown)
  key(1); wait(active,5); check('and records',records('after %d'%i),names()); replace()
check('the history is kept','before' in names(),names())
os.remove(BIN); shutil.copy2(os.environ['APP'],HOME+'/bin/other'); sp.run([HOME+'/bin/other','--toggle'],env=dict(os.environ,**env),timeout=10); wait(lambda:not active(),5); shot('removed'); key(1)
n=open(R+'/err.log').read().count('NameLost'); act('quit'); check('quitting ends it',wait(lambda:u.p.poll() is not None,8)); print('  the tray library complained %d times while quitting'%(open(R+'/err.log').read().count('NameLost')-n))
# The tray library sometimes logs a lost connection during a restart.
log=''.join(l for l in open(R+'/err.log') if 'file monitor' not in l and 'NameLost' not in l); check('clean log',not re.search('CRITICAL|WARN|ERROR|panicked',log),log[-1500:])
print('elapsed %.0fs'%(time.time()-T0)); fin('%d failed'%len(bad),1 if bad else 0)
