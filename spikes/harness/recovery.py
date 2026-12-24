from common import *
# Starts with damaged or unusable files and lost connections: the application must record again or say why not.
# PANIC_APP=<build whose clipboard thread panics on the text "make-it-panic"> also tests that.
import glob,sqlite3,stat
bad=[]; APP=os.environ['APP']; D=os.environ['HOME']+'/.local/share/pakarppu'; DB=D+'/history.db'
env=dict(wl,DISPLAY=disp,XAUTHORITY=glob.glob(os.environ['XDG_RUNTIME_DIR']+'/.mutter-Xwaylandauth*')[0])
bus.call_sync('org.freedesktop.DBus','/','org.freedesktop.DBus','RequestName',GLib.Variant('(su)',('org.gnome.SettingsDaemon.MediaKeys',0)),None,0,2000,None)
def shot(n):
  time.sleep(.5); bus.call_sync('org.gnome.Shell.Screenshot','/org/gnome/Shell/Screenshot','org.gnome.Shell.Screenshot','Screenshot',GLib.Variant('(bbs)',(False,False,R+'/'+n+'.png')),None,0,8000,None)
def check(n,ok,info=''): print('PASS' if ok else 'FAIL',n,'' if ok else info); ok or bad.append(n)
def names():
  c=sqlite3.connect('file:'+DB+'?mode=ro',uri=True); r=[x[0] for x in c.execute('select preview from entries order by last_used_at desc')]; c.close(); return r
def start(app=APP,**e): p=P([app,'--background'],**dict(env,**e)); time.sleep(1.5); return p
def stop(p): p.p.terminate(); p.p.wait(8)
def run(*o): return sp.run([APP,*o],env=dict(os.environ,**env),timeout=10).returncode
a=P([sys.executable,S+'/harness/app.py','A'],**wl); wait(lambda:a.o,10); time.sleep(.8)
active=lambda:'active True' in str(a('get',.12))
def records(t): key(30); a('copy '+t,.1); return wait(lambda:names()[:1]==[t],4)
if not active(): key(1); wait(active,3)
CONF=os.environ['HOME']+'/.config/pakarppu'; os.makedirs(CONF,exist_ok=True); open(CONF+'/config.toml','w').write('shortcut-declined = true\n')
u=start(); check('records at first',records('before')); stop(u)

b=bytearray(open(DB,'rb').read()); b[4096:len(b)//2]=b'U'*(len(b)//2-4096); open(DB,'wb').write(b)
u=start(); check('starts and records with a damaged database',u.p.poll() is None and records('after damage')); check('the damaged file is kept unchanged',open(DB+'.damaged-1','rb').read()==b)
run('--toggle'); wait(lambda:not active(),5); shot('damaged'); key(1); wait(active,5); stop(u)
u=start(); check('the next start keeps the new history','after damage' in names() and not os.path.exists(DB+'.damaged-2')); stop(u)

open(D+'/images/leftover','w').write('x'); os.chmod(D+'/images',0o500)
u=start(); check('starts and records with an image that cannot be deleted',u.p.poll() is None and records('after leftover')); stop(u); os.chmod(D+'/images',0o700)

c=sqlite3.connect(DB); v=c.execute('pragma user_version').fetchone()[0]; c.execute('pragma user_version=99'); c.commit(); before=open(DB,'rb').read()
u=start(); check('a failed start stays to show a message',u.p.poll() is None and wait(lambda:not active(),4)); shot('failure'); check('nothing is replaced then',open(DB,'rb').read()==before and not os.path.exists(DB+'.damaged-2'))
c.execute('pragma user_version=%d'%v); c.commit(); c.close(); r=run('--background'); time.sleep(.8); check('the next attempt works and closes the message',r==0 and wait(active,5) and records('after failure'),r); stop(u)
c=sqlite3.connect(DB); c.execute('pragma user_version=99'); c.commit(); u=start(); wait(lambda:not active(),4); key(1); check('ends when the message is closed',wait(lambda:u.p.poll() is not None,8)); c.execute('pragma user_version=%d'%v); c.commit(); c.close()

u=start(DISPLAY=':99'); run('--toggle'); wait(lambda:not active(),5); shot('starting'); key(1); wait(active,5); time.sleep(11); run('--toggle'); wait(lambda:not active(),5); shot('disconnected'); key(1); wait(active,5); stop(u)
if os.environ.get('PANIC_APP'):
  u=start(os.environ['PANIC_APP']); a('copy make-it-panic',1.8); check('records again after a panic in the clipboard thread',records('after panic') and 'panicked' in open(R+'/err.log').read()); stop(u)
print('elapsed %.0fs'%(time.time()-T0)); fin('%d failed'%len(bad),1 if bad else 0)
