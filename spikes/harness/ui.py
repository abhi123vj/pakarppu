from common import *
# End-to-end test of the popup: real app, real Mutter, real key presses and clicks.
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
c_=os.environ['HOME']+'/.config/pakarppu'; os.makedirs(c_,exist_ok=True); open(c_+'/config.toml','w').write('shortcut-declined = true\n')
u=P([APP,'--background'],**env); time.sleep(1.2)
check('starts in background without a window',u.p.poll() is None and active(),u.p.poll())
run('--toggle'); check('opens when empty',opened()); shot('empty'); key(ESC); check('Escape closes',closed())
items=['https://gtk-rs.org/gtk4-rs/stable/latest/book/','fn main() {\\n    let app = adw::Application::builder();\\n    app.run()\\n}','Meeting moved to Thursday at 14:30, room 4.02. Please bring the draft of the quarterly report and the list of open questions we collected last week, thanks!','cargo clippy','alpha note','beta note']
for i in items: do('copy '+i,i.replace('\\n','\n'))
check('copies recorded',len(rows())==6,rows())
t=time.time(); run('--toggle'); ok=opened(); print('open took %.0f ms including the test client'%((time.time()-t)*1000)); check('toggle opens and takes focus',ok); shot('list')
run('--toggle'); check('toggle closes and focus returns',closed())
run('--toggle'); opened(); key(DOWN); key(DOWN); key(UP); key(ENTER); check('arrows and Enter pick the second item',closed() and "alpha note" in clip(),clip())
check('picked item moves to the top',names()[0]=='alpha note',names())
run('--toggle'); opened()
for k in(46,38,23,25): key(k)  # c l i p
key(ENTER); check('typing searches, Enter picks the match',closed() and 'cargo clippy' in clip(),clip())
run('--toggle'); opened()
for k in(48,18,20,30): key(k)  # b e t a
time.sleep(.4); shot('search'); key(DOWN); key(DEL); wait(lambda:'beta note' not in names(),3); check('Delete removes the found item only','beta note' not in names() and len(rows())==5,names())
key(ESC); closed(); run('--toggle'); opened(); key(DOWN); key(CTRL,25); wait(lambda:rows()[0][1],3); check('Ctrl+P pins the selected item',rows()[0]==('alpha note',1),rows()); shot('pinned')
key(CTRL,25); wait(lambda:not rows()[0][1],3); check('selection follows, Ctrl+P unpins',not any(r[1] for r in rows()),rows()); key(CTRL,25); time.sleep(.2)
key(CTRL,33); 
for k in(44,44,44): key(k)
time.sleep(.4); shot('nomatch'); n=len(rows()); key(DEL); time.sleep(.2); check('Delete in an unmatched search removes nothing',len(rows())==n,rows()); key(ESC); check('Escape closes from search',closed())
run('--toggle'); opened(); 
pr=P([os.environ['PROBE']],DISPLAY=disp,XAUTHORITY=env['XAUTHORITY']); wait(lambda:pr.o,5); pr('set live-item'); wait(lambda:'live-item' in names(),4); check('copy by another app is recorded while open','live-item' in names(),names()); shot('live')
key(ESC); closed()
# mouse: positions relative to the centred 500x600 window
X,Y=[float(v) for v in os.environ.get('ORIGIN','390,116').split(',')]
run('--toggle'); opened(); time.sleep(.4)
click(X+427,Y+234); wait(lambda:rows()[0]==('live-item',1),3); check('pin button pins its own row',rows()[0]==('live-item',1),rows()); time.sleep(.4)
click(X+427,Y+150); wait(lambda:rows()[0]==('alpha note',1),3); check('pin button unpins',('live-item',0) in rows(),rows()); time.sleep(.4)
click(X+451,Y+234); wait(lambda:'live-item' not in names(),3); check('delete button deletes its own row','live-item' not in names() and len(rows())==5,names()); key(ESC); closed()
c=sqlite3.connect(DB)
for i in range(195):
  v='seeded %d '%i+'lorem ipsum dolor '*12; n=c.execute('insert into entries(hash,kind,preview,created_at,last_used_at) values(?,?,?,?,?)',(b'%032d'%i,'text',v[:300],i,i)).lastrowid; c.execute('insert into entry_formats(entry_id,mime,data) values(?,?,?)',(n,'text/plain;charset=utf-8',v.encode()))
c.commit(); c.close()
t=time.time(); run('--toggle'); opened(); print('open with 200 items took %.0f ms including the test client'%((time.time()-t)*1000)); time.sleep(.4)
key(107); time.sleep(.5); shot('end'); before=names(); key(DEL); wait(lambda:len(rows())<len(before),3); time.sleep(.4); shot('enddel'); check('Delete hits the focused item, not the one under the pointer',names()==before[:-1],names()[-3:]); key(102); time.sleep(.3)
menu(); time.sleep(.5); shot('clear'); key(ESC); time.sleep(.4); check('Escape cancels the clear dialog only',not active() and len(rows())>1,rows())
menu(); time.sleep(.5); key(15); key(ENTER); wait(lambda:len(rows())==1,3); check('clear keeps the pinned item',rows()==[('alpha note',1)],rows()); 
click(X+150,Y+139); check('mouse click picks an item',closed() and 'alpha note' in clip(),clip())
run('--toggle'); opened(); key(56,15); check('closes when another window gets focus',closed())
def ticks(): f=open('/proc/%d/stat'%u.p.pid).read().split(); return int(f[13])+int(f[14])
time.sleep(1); c=ticks(); time.sleep(4); check('no CPU while hidden',ticks()-c==0,ticks()-c)
print('memory %d MB'%(int(next(l for l in open('/proc/%d/status'%u.p.pid) if l.startswith('RssAnon')).split()[1])//1024))
check('still running',u.p.poll() is None)
log=''.join(l for l in open(R+'/err.log') if 'file monitor' not in l); check('no GTK warnings or clipboard text in the log',not re.search('CRITICAL|WARN|alpha note|panicked',log),log[-1500:])
print('elapsed %.0fs'%(time.time()-T0)); fin('%d failed'%len(bad),1 if bad else 0)
