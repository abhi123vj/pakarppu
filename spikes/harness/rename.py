from common import *
# The first start after the rename, while the application under its old name (OLD_APP) still runs.
import glob,sqlite3,hashlib
bad=[]; H=os.environ['HOME']; APP=os.environ['APP']; OLD=os.environ['OLD_APP']
D={n:H+'/.local/share/'+n for n in('ubuntu-clipboard','pakarppu')}; C={n:H+'/.config/'+n+'/config.toml' for n in D}; AUTO=H+'/.config/autostart/io.github.%s.desktop'
env=dict(wl,DISPLAY=disp,XAUTHORITY=glob.glob(os.environ['XDG_RUNTIME_DIR']+'/.mutter-Xwaylandauth*')[0])
bus.call_sync('org.freedesktop.DBus','/','org.freedesktop.DBus','RequestName',GLib.Variant('(su)',('org.gnome.SettingsDaemon.MediaKeys',0)),None,0,2000,None)
def check(n,ok,info=''):
  print('PASS' if ok else 'FAIL',n,'' if ok else info)
  if not ok: bad.append(n)
def shot(n): bus.call_sync('org.gnome.Shell.Screenshot','/org/gnome/Shell/Screenshot','org.gnome.Shell.Screenshot','Screenshot',GLib.Variant('(bbs)',(False,False,R+'/'+n+'.png')),None,0,8000,None)
def rows(n):
  c=sqlite3.connect('file:'+D[n]+'/history.db?mode=ro',uri=True); r=c.execute('select id,preview,pinned from entries where trash is null order by id').fetchall(); c.close(); return r
def names(n): return [r[1] for r in rows(n)]
def files(n): return {f:hashlib.sha256(open(D[n]+'/images/'+f,'rb').read()).hexdigest() for f in os.listdir(D[n]+'/images')}
def mode(p): return oct(os.stat(p).st_mode&0o777)
a=P([sys.executable,S+'/harness/app.py','A'],**wl); wait(lambda:a.o,10); time.sleep(.8)
def active(): return 'active True' in str(a('get',.12))
for d in((5000,5000),(-639,-99)): call(sess,B+'.Session','NotifyPointerMotionRelative',GLib.Variant('(dd)',d)); time.sleep(.05)
time.sleep(.8)  # the virtual pointer first appears in the hot corner
if not active(): key(1); wait(active,3)
def do(n,l,want): key(30); a(l,.1); return wait(lambda:os.path.exists(D[n]+'/history.db') and want in names(n),5)
old=P([OLD,'--background'],**env); time.sleep(1.5)
# Written only now, or the old application would ask GNOME for its shortcut.
os.makedirs(os.path.dirname(C['ubuntu-clipboard']),exist_ok=True); open(C['ubuntu-clipboard'],'w').write('shortcut-declined = false\nshortcut = true\nauto-paste = true\nmax-entries = 345\ntheme = "dark"\n')
os.makedirs(os.path.dirname(AUTO%'x'),exist_ok=True); open(AUTO%'UbuntuClipboard','w').write('[Desktop Entry]\nType=Application\nName=Ubuntu Clipboard\nExec=x\n')
check('the old application records',do('ubuntu-clipboard','copy first','first') and do('ubuntu-clipboard','copy second','second') and do('ubuntu-clipboard','png 300 200','Image 300 × 200'),os.path.exists(D['ubuntu-clipboard']) and names('ubuntu-clipboard'))
open(D['ubuntu-clipboard']+'/paste-permission','w').write('token')
before,pics=rows('ubuntu-clipboard'),files('ubuntu-clipboard')
new=P([APP,'--background'],**env); wait(lambda:os.path.exists(D['pakarppu']+'/history.db'),15); time.sleep(1.5)
check('the old application has quit',wait(lambda:old.p.poll() is not None,6) and old.p.poll()==0,old.p.poll()); check('the new one runs',new.p.poll() is None)
check('all entries arrive',rows('pakarppu')==before and len(before)==3,rows('pakarppu')); check('and pictures',files('pakarppu')==pics and pics,files('pakarppu'))
check('the original is unchanged',rows('ubuntu-clipboard')==before and files('ubuntu-clipboard')==pics)
check('only the user can read the copy',(mode(D['pakarppu']),mode(D['pakarppu']+'/history.db'),mode(C['pakarppu']))==('0o700','0o600','0o600'),(mode(D['pakarppu']),mode(D['pakarppu']+'/history.db'),mode(C['pakarppu'])))
t=open(C['pakarppu']).read(); check('settings arrive without the permissions','max-entries = 345' in t and 'theme = "dark"' in t and 'shortcut = true' not in t and 'auto-paste = true' not in t,t)
check('the old permission token is not used',not os.path.exists(D['pakarppu']+'/paste-permission'))
check('start at login follows',os.path.exists(AUTO%'abhi123vj.Pakarppu') and not os.path.exists(AUTO%'UbuntuClipboard') and 'Name=Pakarppu' in open(AUTO%'abhi123vj.Pakarppu').read())
check('new copies go to the new history only',do('pakarppu','copy third','third') and rows('ubuntu-clipboard')==before,names('pakarppu'))
sp.run([APP,'--toggle'],env=dict(os.environ,**env),timeout=10); time.sleep(1.2); shot('banner'); key(1); time.sleep(.5)
sp.run(['gapplication','action','io.github.abhi123vj.Pakarppu','quit'],timeout=5); wait(lambda:new.p.poll() is not None,8); here=rows('pakarppu')
new=P([APP,'--background'],**env); time.sleep(2); check('the next start copies nothing again',rows('pakarppu')==here and len(here)==4,rows('pakarppu'))
log=open(R+'/err.log').read(); check('no warnings',not re.search('CRITICAL|panicked|WARN pakarppu',log),log[-1500:])
fin('%d failed'%len(bad),1 if bad else 0)
