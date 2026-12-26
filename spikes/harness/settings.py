from common import *

# Images in the popup, preferences, pause, autostart and the tray icon, using real clicks.
import glob,sqlite3
H=os.environ['HOME']; bad=[]; APP=os.environ['APP']; DB=H+'/.local/share/pakarppu/history.db'; CONF=H+'/.config/pakarppu/config.toml'; AUTO=H+'/.config/autostart/io.github.abhi123vj.Pakarppu.desktop'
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
def conf(): return open(CONF).read()
a=P([sys.executable,S+'/harness/app.py','A'],**wl); wait(lambda:a.o,10); time.sleep(.8)
def active(): return 'active True' in str(a('get',.12))
def do(l,n): key(30); a(l,.1); return wait(lambda:os.path.exists(DB) and names()[:1]==[n],5)
def run(*o): return sp.run([APP,*o],env=dict(os.environ,**env),timeout=10).returncode
def opened(): return wait(lambda:not active(),5)
def closed(): return wait(active,5)
def read(m):
  n=len(a.o); a('read '+m,0); wait(lambda:len(a.o)>n,6); return ' '.join(a.o[n:])
def move(x,y):
  M=B+'.Session'
  for dx,dy in((5000,5000),(x-1279,y-799)): call(sess,M,'NotifyPointerMotionRelative',GLib.Variant('(dd)',(dx,dy))); time.sleep(.05)
def click(x,y,b=272):
  move(x,y)
  for s_ in(True,False): call(sess,B+'.Session','NotifyPointerButton',GLib.Variant('(ib)',(b,s_))); time.sleep(.05)
def scroll(n):
  for _ in range(abs(n)): call(sess,B+'.Session','NotifyPointerAxisDiscrete',GLib.Variant('(ui)',(0,1 if n>0 else -1))); time.sleep(.03)
  time.sleep(.5)
move(640,700); time.sleep(.8)
if not active(): key(1); wait(active,3)
ENTER,ESC=28,1
os.makedirs(os.path.dirname(CONF),exist_ok=True); open(CONF,'w').write('shortcut-declined = true\n')
def start():
  u=P([APP,'--background'],**env); time.sleep(1.5); return u
u=start()
MENU=[200,232,277,322,354,386]
def menu(n): click(863,145); time.sleep(.5); click(855,MENU[n]); time.sleep(.6)
def prefs(end=False): run('--toggle'); opened(); menu(4); time.sleep(.6); move(640,500); time.sleep(.4 if end else 0); [scroll(10) for _ in range(3)] if end else None
def leave(): key(ESC); ok=closed(); time.sleep(.4); return ok
def ends(f): return wait(f,4)
UP,DOWN,TAB,CTRL=103,108,15,29
def ticks(): f=open('/proc/%d/stat'%u.p.pid).read().split(); return int(f[13])+int(f[14])
def tray():
  global u
  do('copy from before','from before')
  # The extension starts after the application here, as it may at login.
  sp.run(['gsettings','set','org.gnome.shell','enabled-extensions',"['ubuntu-appindicators@ubuntu.com']"]); time.sleep(2)
  def pick(y): click(1152,14); time.sleep(.8); shot('tray%d'%y); click(1110,y); time.sleep(.8)
  pick(65); check('tray opens the history with focus',not active()); shot('tray-open'); key(ESC); check('Escape closes it',closed())
  pick(104); check('tray pauses','paused = true' in conf(),conf()); shot('tray-paused'); pick(104); check('tray resumes','paused = false' in conf(),conf())
  pick(143); check('tray opens the preferences',not active()); shot('tray-prefs')
  click(825,248); check('icon can be turned off',ends(lambda:'tray = false' in conf())); time.sleep(.6); shot('tray-off')
  click(825,248); check('and on again',ends(lambda:'tray = true' in conf())); time.sleep(.8); leave()
  c=ticks(); time.sleep(3); check('no CPU while hidden',ticks()==c,ticks()-c)
  # On hybrid laptops the driver wakes the sleeping GPU to close it, which takes a second or more.
  gone=lambda:wait(lambda:u.p.poll() is not None,6)
  pick(201); gone(); check('tray quits the application',u.p.poll()==0,u.p.poll())
  u=start(); check('history is still there',names()==['from before'],names())
  sp.run(['gapplication','action','io.github.abhi123vj.Pakarppu','quit'],timeout=5); gone(); check('quits from the command line',u.p.poll()==0,u.p.poll())
def again():
  # choosing Preferences while they are open already, behind the popup
  do('copy some text','some text'); toggled=lambda y,s:(click(825,y),ends(lambda:s in conf()))[1]
  prefs(); check('preferences open',toggled(248,'tray = false'),conf())
  for i,s in enumerate(('true','false','true')):
    run('--toggle'); time.sleep(1); menu(4); time.sleep(.8); shot('again%d'%i); check('chosen again, they come to the front %d'%(i+1),toggled(248,'tray = '+s),conf())
  move(640,500); scroll(30); shot('again-end'); check('and can be scrolled',toggled(345,'images = false'),conf())
  run('--toggle'); time.sleep(1); menu(4); time.sleep(.8); check('their contents stay as they were',toggled(345,'images = true'),conf())
  key(ESC); check('Escape closes them, and the popup is gone too',closed()); prefs(); check('they open again',toggled(248,'tray = false'),conf()); leave()
def window():
  global u,h,pr,before
  do('copy some text','some text'); key(30); h=a('png 1600 700',.8)[0].split()[-1]; ends(lambda:names()[0]=='Image 1600 × 700'); do('png 24 24','Image 24 × 24')
  run('--toggle'); opened(); shot('images'); key(DOWN); key(ENTER); closed(); g=read('image/png'); check('picked image arrives unchanged',h in g,g[:90])
  pr=P([os.environ['PROBE']],DISPLAY=disp,XAUTHORITY=env['XAUTHORITY']); wait(lambda:pr.o,5)
  # pause
  run('--toggle'); opened(); menu(1); check('menu pauses',ends(lambda:'paused = true' in conf())); shot('paused'); key(ESC); closed(); key(30); a("copy hidden one",.8); check('nothing recorded while paused','hidden one' not in names(),names())
  u.p.terminate(); u.p.wait(5); u=start(); key(30); a('copy hidden two',.8); check('still paused after a restart','hidden two' not in names(),names())
  run('--toggle'); opened(); click(837,224); check('Resume button works',ends(lambda:'paused = false' in conf())); key(ESC); closed(); check('recording again',do('copy visible','visible'),names())
  # general
  prefs(); click(825,193); ok=ends(lambda:os.path.exists(AUTO)); t=open(AUTO).read() if ok else ''; v=sp.run(['desktop-file-validate',AUTO],capture_output=True,text=True)
  check('start at login writes a valid entry',ok and '--background' in t and APP.split('/')[-1] in t and v.returncode==0 and not v.stdout,(t,v.stdout))
  click(825,193); check('and removes it',ends(lambda:not os.path.exists(AUTO)))
  click(815,534); time.sleep(.5); key(DOWN); key(ENTER); check('paste keys can be chosen',ends(lambda:'paste-keys = "ctrl-shift-v"' in conf()),conf())
  click(825,477); time.sleep(1.2); shot('autopaste'); key(ESC); time.sleep(.6); check('automatic paste stays off when cancelled','auto-paste = false' in conf(),conf()); shot('autopaste-after')
  for _ in range(3):
    if not active(): key(ESC); time.sleep(.5)
  check('windows close',active())
  prefs(); click(825,303); time.sleep(.4); key(DOWN); key(DOWN); key(ENTER); check('theme can be chosen',ends(lambda:'theme = "dark"' in conf()),conf()); leave()
  prefs(True); click(825,345); check('pictures can be turned off',ends(lambda:'images = false' in conf()),conf()); leave(); n=len(rows()); key(30); a('png 30 30',.8); check('and are not recorded then',len(rows())==n,names()); check('text still is',do('copy textual','textual'),names()); prefs(True); click(825,345); ends(lambda:'images = true' in conf()); leave()
  # limits
  for i in range(14): do('copy n%d'%i,'n%d'%i)
  run('--toggle'); opened(); key(108,103); key(DOWN); key(CTRL,25); ends(lambda:rows()[0][1]); key(ESC); closed(); before=rows()
  prefs(); click(749,673); key(CTRL,30); key(2); key(11); key(TAB); time.sleep(.5); shot('limit'); check('typing a limit deletes nothing yet',rows()==before,len(rows())); leave()
  check('limit applies on closing',ends(lambda:len(rows())==11) and rows()[0][1]==1 and 'max-entries = 10\n' in conf(),(len(rows()),conf()))
  # privacy
  prefs(True); shot('privacy'); click(600,617); time.sleep(.3)
  for k in(25,19,24,48,18): key(k)
  key(ENTER); check('ignored programs are saved',ends(lambda:'excluded-apps = ["probe"]' in conf()),conf()); leave()
  pr('set from-ignored'); time.sleep(.6); check('ignored program is not recorded','from-ignored' not in names(),names())
  u.p.terminate(); u.p.wait(5); u=start(); pr('set again-ignored'); time.sleep(.6); check('still ignored after a restart','again-ignored' not in names(),names())
  prefs(True); click(640,690); time.sleep(.6); shot('delete'); key(ESC); time.sleep(.5); check('cancelling keeps the history',len(rows())==11,len(rows()))
  click(640,690); time.sleep(.6); key(TAB); key(ENTER); check('delete all removes everything',ends(lambda:rows()==[]),rows()); leave()
  check('image files are gone',os.listdir(os.path.dirname(DB)+'/images')==[])
{'tray':tray,'window':window,'again':again}[sys.argv[3]]()
# zbus may report its closed connection when the tray icon goes away on quit.
log=''.join(l for l in open(R+'/err.log') if 'file monitor' not in l and 'Failed to parse `NameLost` signal' not in l); check('no warnings or clipboard text in the log',not re.search('CRITICAL|WARN|panicked|visible|from before|ignored',log),log[-1500:])
print('elapsed %.0fs'%(time.time()-T0)); fin('%d failed'%len(bad),1 if bad else 0)
