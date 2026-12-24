from common import *
# End-to-end test of the GNOME Shell extension: placement at the mouse and pasting without the portal.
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
def opened(): return wait(lambda:not active(),5)
def closed(): return wait(active,5)
def menu(): click(X+473,Y+29); time.sleep(.6); click(X+465,Y+160)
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
ENTER,ESC,DOWN,UP,DEL,CTRL=28,1,108,103,111,29
EXT='pakarppu@abhi123vj.github.io'; SHIFT=42; CONF=os.environ['HOME']+'/.config/pakarppu/config.toml'
def write(keys='ctrl-v',auto='true'):
  os.makedirs(os.path.dirname(CONF),exist_ok=True); open(CONF,'w').write('shortcut-declined = true\nauto-paste = %s\npaste-keys = "%s"\n'%(auto,keys))
def start():
  global u; u=P([APP,'--background'],**env); time.sleep(1.5)
def restart(**k): u.p.terminate(); u.p.wait(5); write(**k); start()
def text(c=None): return re.search(r"text '(.*)' active",str((c or a)('get',.12))).group(1)
def act(n): bus.call_sync('io.github.abhi123vj.Pakarppu','/io/github/abhi123vj/Pakarppu','org.gtk.Actions','Activate',GLib.Variant('(sava{sv})',(n,[],{})),None,0,5000,None)
def show(): run('--toggle'); ok=opened(); time.sleep(.5); return ok
def pixels(n):
  shot(n); import gi; gi.require_version('GdkPixbuf','2.0'); from gi.repository import GdkPixbuf
  return GdkPixbuf.Pixbuf.new_from_file(R+'/'+n+'.png')
def changed(p,q):
  # The bounding box of what differs between two screenshots, sampled every 4 pixels
  w,h,s,c=p.get_width(),p.get_height(),p.get_rowstride(),p.get_n_channels(); b,d=p.get_pixels(),q.get_pixels(); s2,c2=q.get_rowstride(),q.get_n_channels()
  xy=[(x,y) for y in range(40,h,4) for x in range(0,w,4) if sum(abs(b[y*s+x*c+i]-d[y*s2+x*c2+i]) for i in range(3))>150]
  # Only long runs count: the other window's title bar changes too when it loses the focus
  from collections import Counter
  cx=[x for x,n in Counter(x for x,_ in xy).items() if n>=40]; cy=[y for y,n in Counter(y for _,y in xy).items() if n>=40]
  return (min(cx),min(cy),max(cx),max(cy)) if cx and cy else None
check('extension is loaded without errors',"State: ACTIVE" in sp.run(['gnome-extensions','info',EXT],capture_output=True,text=True).stdout,sp.run(['gnome-extensions','info',EXT],capture_output=True,text=True))
PART=sys.argv[3]; write(auto='false' if PART=='place' else 'true'); start(); do('copy first','first'); do('copy second','second')
if PART=='place':
  # --- access
  def direct(m,p=None):
    try: return bus.call_sync('org.gnome.Shell','/io/github/abhi123vj/Pakarppu/Companion','io.github.abhi123vj.Pakarppu.Companion',m,p,None,0,4000,None).unpack()
    except GLib.Error as e: return e.message
  a('clear'); r=[direct('Prepare'),direct('Paste',GLib.Variant('(s)',('ctrl-v',)))]; check('other programs are refused',all('AccessDenied' in str(x) for x in r) and text()=='',r)
  # --- turning it on
  act('auto-paste'); time.sleep(.6); check('automatic paste turns on without the portal','auto-paste = true' in open(CONF).read() and not os.path.exists(os.environ['HOME']+'/.local/share/pakarppu/paste-permission'),open(CONF).read())
  if not active(): key(ESC); closed()
  # --- placement
  for x,y in((60,120),(300,100),(1200,760)):
    move(x,y); time.sleep(.3); before=pixels('before'); check('opens at %d,%d'%(x,y),show()); box=changed(before,pixels('at-%d-%d'%(x,y))); key(ESC); closed()
    ex,ey=min(x,1280-500),min(y,800-600); check('popup is at the mouse or fits the screen',box and abs(box[0]-ex)<40 and abs(box[1]-ey)<48,(box,(ex,ey)))
  move(640,700)
elif PART=='paste':
  # --- pasting
  for i in range(3):
    want=names()[1]; a('clear'); show(); key(DOWN); key(ENTER); t=time.time(); ok=wait(lambda:text()==want,4); check('paste %d'%(i+1),ok,(want,text()))
    if ok: print('  pasted after %.0f ms including the test client'%((time.time()-t)*1000))
  def hold(k,down): call(sess,B+'.Session','NotifyKeyboardKeycode',GLib.Variant('(ub)',(k,down)))
  want=names()[1]; a('clear'); show(); key(DOWN); hold(SHIFT,True); key(ENTER); closed(); time.sleep(.4); early=text(); hold(SHIFT,False); ok=wait(lambda:text()==want,3); k=str(a('keys',.2)); check('a held Shift does not change the paste keys',ok and early=='' and '<Control>v' in k and '<Shift><Control>v' not in k,(early,text(),k))
  a('clear'); show(); key(ESC); closed(); time.sleep(.6); check('Escape pastes nothing',text()=='',text())
  for keys,want in(('ctrl-shift-v','<Shift><Control>v'),('shift-insert','<Shift>Insert')):
    restart(keys=keys); a('clear'); show(); key(DOWN); key(ENTER); closed(); time.sleep(.6); k=str(a('keys',.2)); check(keys+' is used when chosen',want in k,k)
  # --- terminals
  b=P([sys.executable,S+'/harness/app.py','Term'],**wl); wait(lambda:b.o,10); time.sleep(1)
  def bactive(): return 'active True' in str(b('get',.12))
  if not bactive(): print('  the terminal is not focused'); shot('noterm')
  a('clear'); b('clear'); run('--toggle'); wait(lambda:not bactive(),5); time.sleep(.5); key(DOWN); key(ENTER); wait(bactive,4); time.sleep(.6); k=str(b('keys',.2)); check('a terminal gets Ctrl+Shift+V',"<Shift><Control>v" in k and text()=='',(k,text()))
  # the window goes away while the popup is open
  b('clear'); run('--toggle'); wait(lambda:not bactive(),5); time.sleep(.5); b.p.terminate(); time.sleep(.6); a('clear')
  if not active(): key(DOWN); key(ENTER)
  closed(); time.sleep(1.4); check('nothing is typed into another window',text()=='',text())
else:
  # --- without the extension
  sp.run(['gnome-extensions','disable',EXT]); time.sleep(.6)
  want=names()[1]; a('clear'); check('opens without the extension',show()); key(DOWN); key(ENTER); check('focus returns without the extension',closed()); time.sleep(1); shot('gone'); check('no permission dialog and nothing typed',active() and text()=='',text()); key(CTRL,47); time.sleep(.3); check('manual paste still works',text()==want,(want,text()))
  show(); shot('hint'); key(ESC); closed()
  sp.run(['gnome-extensions','enable',EXT]); time.sleep(.6); a('clear'); want=names()[1]; show(); key(DOWN); key(ENTER); check('works again when it is turned back on',wait(lambda:text()==want,4),text())
def ticks(): f=open('/proc/%d/stat'%u.p.pid).read().split(); return int(f[13])+int(f[14])
time.sleep(1); c=ticks(); time.sleep(3); check('no CPU while hidden',ticks()==c,ticks()-c)
j=open(R+'/shell.log').read(); check('no shell errors from the extension','extension.js' not in j and 'JS ERROR' not in j,[l for l in j.splitlines() if 'JS' in l or 'extension' in l][:8])
log=''.join(l for l in open(R+'/err.log') if 'file monitor' not in l); check('clean log',not re.search('CRITICAL|WARN|panicked',log),log[-1500:])
print('elapsed %.0fs'%(time.time()-T0)); fin('%d failed'%len(bad),1 if bad else 0)
