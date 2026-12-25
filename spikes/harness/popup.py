from common import *
# The redesigned popup: content types, filters, search, quick pick, undo, selection, editing, image preview.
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

PART=sys.argv[3]
CONF=os.environ['HOME']+'/.config/pakarppu'; os.makedirs(CONF,exist_ok=True); open(CONF+'/config.toml','w').write('shortcut-declined = true\n'+'max-entries = 10\n'*(PART=='meanwhile'))
u=P([APP,'--background'],**env); time.sleep(1.5)
import datetime
def seed():
  items=['Meeting moved to Thursday at 14:30, room 4.02. Please bring the draft of the quarterly report and the list of open questions we collected last week, and tell Dana that the numbers from the northern region are still missing.','https://gtk-rs.org/gtk4-rs/stable/latest/book/list_widgets.html','cargo clippy --all-targets -- -D warnings','/home/me/Projects/pakarppu/src/ui/popup.rs','fn main() {\\n    let app = adw::Application::builder();\\n    app.run()\\n}']
  for i in items: do('copy '+i,i.replace('\\n','\n'))
  key(30); a('png 1600 700',.8); wait(lambda:names()[0]=='Image 1600 × 700',4); do('png 24 24','Image 24 × 24'); do('copy Thanks, see you tomorrow!','Thanks, see you tomorrow!')
  c=sqlite3.connect(DB); now=int(time.time()*1000)
  for i,(t,d) in enumerate([('Release checklist',1),('docker compose up -d',1),('The quick brown fox jumps over the lazy dog',3),('https://www.example.org/some/very/long/path/that/keeps/going/and/going/until/it/no/longer/fits/index.html?query=1',4)]):
    n=c.execute('insert into entries(hash,kind,preview,created_at,last_used_at,chars) values(?,?,?,?,?,?)',(b'%032d'%i,'text',t,1,now-d*86400000,len(t))).lastrowid; c.execute('insert into entry_formats(entry_id,mime,data) values(?,?,?)',(n,'text/plain;charset=utf-8',t.encode()))
  c.execute("update entries set pinned=1 where preview='Release checklist'"); c.commit(); c.close()
def look():
  seed(); run('--toggle'); opened(); time.sleep(.6); shot('list')
  for k in(46,38,23,25): key(k)  # c l i p
  time.sleep(.4); shot('x'); key(44); key(44); time.sleep(.4); shot('none')
  key(ESC); closed()
def show(): run('--toggle'); ok=opened(); time.sleep(.5); return ok
def simple(*v):
  for i in v: do('copy '+i,i)
def count(): c=sqlite3.connect('file:'+DB+'?mode=ro',uri=True); n=c.execute('select count(*) from entries').fetchone()[0]; c.close(); return n
TAB,SHIFT,SPACE,P_,E_,A_,Z_,C_,F_,END=15,42,57,25,18,30,44,46,33,107
X,Y=390,116
def pick():
  simple('one','two','three','four'); c=sqlite3.connect(DB); c.execute("update entries set pinned=1 where preview='one'"); c.commit(); c.close()
  show(); key(ENTER); check('the newest entry is selected, not the pinned one',closed() and "b'four'" in clip(),clip())
  show(); key(CTRL,2); check('Ctrl+1 picks the first row',closed() and "b'one'" in clip(),clip())
  show(); key(CTRL,5); check('Ctrl+4 picks the fourth row',closed() and "b'two'" in clip(),(clip(),names()))
  show(); key(CTRL,10); time.sleep(.4); check('Ctrl+9 without a ninth row does nothing',not active()); key(ESC); closed()
  key(30); a('html',.8); show(); key(SHIFT,ENTER); closed(); n=len(a.o); a('read text/html',1); check('Shift+Enter leaves the formatting out','failed' in str(a.o[n:]) and "b'x'" in clip(),a.o[n:])
  show(); key(ENTER); closed(); n=len(a.o); a('read text/html',1); check('Enter keeps the formatting',"<b>x</b>" in str(a.o[n:]),a.o[n:])
  show(); key(DOWN); w=names()[2]; key(CTRL,C_); check('Ctrl+C copies the selected entry',closed() and w in clip(),(w,clip()))
  # typing and Enter without waiting for results
  show()
  for k in(20,35,19): key(k)
  key(ENTER); check('typing works at once and Enter takes the match',closed() and "b'three'" in clip(),clip())
  show()
  for k in(20,35): key(k)
  time.sleep(.3); key(CTRL,Z_); key(UP); time.sleep(.2); key(DOWN); key(UP); key(UP); key(19); time.sleep(.3); key(ENTER); check('Up from the first row returns to the search',closed() and "b'three'" in clip(),clip())
  a('clear'); show(); key(ESC); closed(); check('nothing was typed into the other window',"text ''" in str(a('get',.12)),a('get',.12))
def delete():
  simple('one','two','three'); show(); key(DEL); ok=wait(lambda:'three' not in names(),3); shot('undo'); check('Delete hides the entry',ok and count()==3,(names(),count()))
  key(CTRL,Z_); check('Ctrl+Z brings it back',wait(lambda:names()==['three','two','one'],3),names())
  key(DEL); wait(lambda:len(names())==2,3); check('after undo the neighbour stays selected',names()==['three','one'],names()); time.sleep(.6); click(X+380,Y+519); check('Undo button works',wait(lambda:len(names())==3,2),names())
  key(DEL); wait(lambda:len(names())==2,3); key(ESC); closed(); check('deleted for good after a few seconds, with the popup closed',wait(lambda:count()==2,10),count())
  show(); key(DEL); wait(lambda:len(names())==1,3); key(ESC); closed(); do('copy two','two'); time.sleep(7); check('copying a deleted item again keeps it','two' in names(),names())
  n=len(names()); show(); key(DEL); wait(lambda:len(names())<n,3); left,full=len(names()),count(); sp.run(['gapplication','action','io.github.abhi123vj.Pakarppu','quit'],env=dict(os.environ,**env),timeout=5); wait(lambda:u.p.poll() is not None,8); check('quitting empties the trash',u.p.poll()==0 and full==count()+1==left+1,(u.p.poll(),full,left,count()))
def select():
  global u
  simple('a1','a2','a3','a4','a5'); show(); key(DOWN); key(SHIFT,DOWN); key(SHIFT,DOWN); time.sleep(.3); shot('select')
  key(CTRL,P_); check('Ctrl+P pins all selected',wait(lambda:{n for n,p in rows() if p}=={'a4','a3','a2'},3),rows()); time.sleep(.4); shot('select-pinned')
  key(CTRL,P_); check('and unpins them',wait(lambda:not any(p for n,p in rows()),3),rows()); time.sleep(.4)
  key(DEL); check('Delete removes all selected',wait(lambda:names()==['a5','a1'],3),names()); key(CTRL,Z_); check('one undo restores all',wait(lambda:len(names())==5,3),names()); time.sleep(.3)
  key(CTRL,A_); time.sleep(.3); shot('all'); key(DEL); check('Ctrl+A selects everything',wait(lambda:names()==[],3),names()); time.sleep(.3); shot('empty'); key(CTRL,Z_); check('undo from an empty list',wait(lambda:len(names())==5,3),names()); time.sleep(.4)
  click(X+100,Y+150)if 0 else None
  call(sess,B+'.Session','NotifyKeyboardKeycode',GLib.Variant('(ub)',(CTRL,True))); click(X+100,Y+187); click(X+100,Y+243); call(sess,B+'.Session','NotifyKeyboardKeycode',GLib.Variant('(ub)',(CTRL,False))); time.sleep(.3); shot('ctrl-click'); check('Ctrl+click does not close the popup',not active())
  key(ESC); closed(); show(); key(DOWN); key(CTRL,P_); wait(lambda:rows()[0][1],3); before=rows(); key(ESC); closed()
  u.p.terminate(); u.p.wait(5); u=P([APP,'--background'],**env); time.sleep(1.5); check('pins and history survive a restart',rows()==before,(before,rows()))
def filters():
  seed(); show(); key(TAB); time.sleep(.3); shot('f-text'); key(TAB); time.sleep(.3); shot('f-images'); key(ENTER); closed(); n=len(a.o); a('read image/png',1.2); check('Tab filters pictures, Enter takes the newest','983' in str(a.o[n:]),a.o[n:])
  show()
  for _ in range(3): key(TAB)
  time.sleep(.3); shot('f-links'); key(ENTER); closed(); check('links',"https://gtk-rs" in clip(),clip())
  show(); key(SHIFT,TAB); time.sleep(.3); shot('f-code'); key(ENTER); closed(); check('Shift+Tab goes back to code',"fn main" in clip(),clip())
  show(); key(TAB);key(TAB);key(TAB);key(TAB); time.sleep(.3); shot('f-files'); key(ENTER); closed(); check('files',"/home/me" in clip(),clip())
  show(); key(TAB)
  for k in(25,24,25): key(k)  # pop: only the path has it
  time.sleep(.4); shot('f-none'); key(ENTER); time.sleep(.3); check('search respects the filter',not active()); key(ESC); closed()
  show()
  for k in(18,45,24,19,34): key(k)  # exorg, for example.org
  time.sleep(.4); shot('fuzzy'); key(ENTER); closed(); check('letters can be skipped',"https://www.example.org" in clip(),clip())
  show()
  for k in(49,24,19,20,35): key(k)  # north, deep in the long text
  time.sleep(.4); shot('deep'); key(ENTER); closed(); check('search finds the end of a long text',"Meeting" in clip(),clip())
def image():
  key(30); a('png 1600 700',.8); wait(lambda:names()==['Image 1600 × 700'],4); do('png 300 900','Image 300 × 900'); show(); key(SPACE); time.sleep(.9); shot('preview'); check('preview keeps the popup open',not active())
  key(SPACE); time.sleep(.5); shot('preview-closed'); key(DOWN); key(SPACE); time.sleep(.9); shot('preview2'); key(ESC); time.sleep(.5); check('Escape closes only the preview',not active())
  key(SPACE); time.sleep(.8); key(16); key(ENTER); check('Enter in the preview takes the picture',closed() and names()[0]=='Image 1600 × 700',names())
def edit():
  simple('first text'); key(30); a('html',.8); simple('hello'); show(); key(CTRL,E_); time.sleep(.7); shot('edit'); key(END); key(2); time.sleep(.2); key(56,15); time.sleep(1); check('another window can be used while editing',active()); shot('edit-away'); key(56,15); time.sleep(.6)
  key(ESC); time.sleep(.5); shot('discard'); check('original is kept until saving',names()[0]=='hello',names()); key(ESC); time.sleep(.4); key(CTRL,ENTER); check('Ctrl+Enter saves',wait(lambda:names()[0]=='hello1',3) and len(names())==3,names()); time.sleep(.6); shot('saved'); key(ESC); closed(); check('saved text is on the clipboard',"b'hello1'" in clip(),clip())
  show(); key(CTRL,E_); time.sleep(.6); key(ESC); time.sleep(.4); check('an unchanged editor closes at once',not active()); key(ESC); check('then the popup',closed())
def menu():
  simple('one'); show(); key(68); time.sleep(.6); shot('menu'); key(ESC); time.sleep(.4); check('F10 opens the menu, Escape closes only that',not active()); run('--toggle'); closed()
  show(); sp.run(['gapplication','action','io.github.abhi123vj.Pakarppu','preferences'],env=dict(os.environ,**env),timeout=5); time.sleep(1.2); shot('prefs'); move(640,500)
  for _ in range(20): call(sess,B+'.Session','NotifyPointerAxisDiscrete',GLib.Variant('(ui)',(0,1))); time.sleep(.03)
  time.sleep(.5); shot('prefs-end'); key(ESC); time.sleep(.6)
  sp.run(['gapplication','action','io.github.abhi123vj.Pakarppu','pause'],env=dict(os.environ,**env),timeout=5); time.sleep(.3); show(); shot('paused')
def many():
  # 500 entries, more than the list holds at first
  c=sqlite3.connect(DB); now=int(time.time()*1000); T='text/plain;charset=utf-8'
  def fill():
    c.execute('delete from entries')
    for i in range(500):
      t='item %03d'%i; n=c.execute('insert into entries(hash,kind,preview,created_at,last_used_at,chars) values(?,?,?,?,?,?)',(b'%032d'%i,'text',t,1,now-i*1000,8)).lastrowid; c.execute('insert into entry_formats(entry_id,mime,data) values(?,?,?)',(n,T,t.encode()))
    c.commit()
  def picked(n,i): check(n,closed() and "b'item %03d'"%i in clip(),clip())
  return c,fill,picked
def long():
  c,fill,picked=many()
  fill(); show(); shot('long'); key(END); time.sleep(.4); shot('long-end'); key(ENTER); picked('End goes to the last of 500 entries',499)
  fill(); show(); key(END); time.sleep(.5); click(X+100,Y+529); picked('and shows it',499)
  fill(); show(); [key(DOWN) for _ in range(120)]; time.sleep(.3); key(ENTER); picked('Down goes past the first rows, one at a time',120)
  fill(); show(); [(key(109),time.sleep(.05)) for _ in range(120)]; time.sleep(.3); key(ENTER); picked('Page Down reaches the last entry',499)
  fill(); show(); move(X+100,Y+250)
  for _ in range(700): call(sess,B+'.Session','NotifyPointerAxisDiscrete',GLib.Variant('(ui)',(0,1))); time.sleep(.004)
  time.sleep(1); shot('long-wheel'); click(X+100,Y+440); check('the wheel reaches the end',closed() and re.search("b'item 49",clip()),clip())
  c.close()
def reopen():
  # However the list was left, it must open at the top, with its heading
  c,fill,picked=many(); fill(); from gi.repository import GdkPixbuf
  def top(n):
    show(); move(20,20); time.sleep(.3); shot(n); p=GdkPixbuf.Pixbuf.new_from_file(R+'/'+n+'.png').new_subpixbuf(X,Y-20,490,480); b=p.get_pixels(); s,k=p.get_rowstride(),p.get_n_channels()
    return [b[y*s+x*k:y*s+x*k+3] for y in range(0,480,3) for x in range(0,440,3)]
  def same(n,m): q=top(n); d=sum(max(abs(i-j) for i,j in zip(u_,v_))>60 for u_,v_ in zip(first,q)); check(m,d<150,d); key(ESC); closed(); time.sleep(.4)
  first=top('reopen-first'); key(ESC); closed(); time.sleep(.4)
  same('reopen-again','opens the same way a second time')
  show(); key(END); time.sleep(.5); key(ESC); closed(); time.sleep(.4); same('reopen-end','opens at the top after End')
  show(); move(X+100,Y+250)
  for _ in range(60): call(sess,B+'.Session','NotifyPointerAxisDiscrete',GLib.Variant('(ui)',(0,1))); time.sleep(.01)
  key(ESC); closed(); time.sleep(.4); same('reopen-wheel','opens at the top after scrolling')
  show(); key(END); time.sleep(.5); key(ENTER); picked('picked the last entry',499); time.sleep(.4); show(); key(ENTER); picked('which is the newest at the next opening',499)
def longselect():
  c,fill,picked=many(); w=names
  fill(); show(); [key(DOWN) for _ in range(60)]; key(SHIFT,DOWN); time.sleep(.2); key(CTRL,P_); check('several entries far down are pinned',wait(lambda:{n for n,p in rows() if p}=={'item 060','item 061'},3)); time.sleep(.4); shot('long-pinned')
  key(CTRL,P_); check('they stay selected and are unpinned again',wait(lambda:not any(p for n,p in rows()),3)); time.sleep(.5); shot('long-unpinned'); key(DEL); check('and are deleted, nothing else',wait(lambda:len(w())==498 and not {'item 060','item 061'}&set(w()),3)); key(CTRL,Z_); wait(lambda:len(w())==500,3); time.sleep(.4)
  key(ESC); closed(); show(); [key(k) for k in (23,20,18,50)]; time.sleep(.5); key(CTRL,A_) ; key(DOWN); key(END); time.sleep(.4); key(ENTER); picked('End works in search results',499)
  fill(); show(); key(CTRL,A_); time.sleep(.5); shot('long-all'); key(DEL); check('Ctrl+A covers all 500 entries',wait(lambda:w()==[],4),len(w())); key(CTRL,Z_); check('and undo restores them',wait(lambda:len(w())==500,4),len(w()))
  c.execute('update entries set pinned=1 where last_used_at<=(select max(last_used_at) from entries)-400000'); c.commit(); time.sleep(.4); key(ESC); closed(); show(); shot('long-many-pinned'); key(ENTER); picked('the newest is selected below 100 pinned entries',0); c.close()
def small(): seed(); show(); shot('small'); key(TAB); key(SHIFT,TAB); key(CTRL,E_); time.sleep(.6); shot('small-edit'); key(ESC); time.sleep(.4); key(ESC); check('works on a small screen',closed())
def damaged():
  global u
  simple('kept'); u.p.terminate(); u.p.wait(5); bad_='max-entries = 1000\nexcluded-apps = "x"\ntheme = "dark"\n'; open(CONF+'/config.toml','w').write(bad_)
  u=P([APP,'--background'],**env); time.sleep(1.5); key(30); a('copy unwanted',.8); check('nothing is recorded while the exclusions are unreadable',names()==['kept'],names())
  show(); shot('damaged'); key(ESC); closed(); check('a copy of the damaged file is kept',open(CONF+'/config.toml.invalid').read()==bad_)
  sp.run(['gapplication','action','io.github.abhi123vj.Pakarppu','pause'],env=dict(os.environ,**env),timeout=5); time.sleep(.4); t=open(CONF+'/config.toml').read(); check('the valid settings survive the next save','max-entries = 1000' in t and 'theme = "dark"' in t and 'paused = false' in t,t); check('recording can be resumed',do('copy wanted','wanted'),names())
def fast(*ks):
  for d,o in((True,ks),(False,ks[::-1])):
    for k in o: call(sess,B+'.Session','NotifyKeyboardKeycode',GLib.Variant('(ub)',(k,d)))
def quick():
  # keys that arrive before the list has caught up with the one before
  lost=[]
  for i in range(4):
    simple('one%d'%i,'two%d'%i,'three%d'%i); show(); n=names(); fast(DEL); fast(DEL); time.sleep(.8); gone=len(n)-len(names()); key(CTRL,Z_); time.sleep(.6); left=len(n)-len(names()); key(ESC); closed()
    if left!=gone-1: lost.append((gone,left))  # the last deletion comes back
  check('a double Delete can be undone',not lost,lost)
  simple('three','two','one'); show()
  for k in(20,35,19): fast(k)
  fast(CTRL,2); check('Ctrl+1 right after typing takes the match',closed() and "b'three" in clip(),clip())
  simple('https://example.org','plain'); show(); [(key(TAB),time.sleep(.3)) for _ in range(2)]; fast(TAB); fast(ENTER); check('Enter right after Tab takes the link',closed() and "b'https" in clip(),clip())
  simple('old','new'); c=sqlite3.connect(DB); c.execute("update entries set pinned=1 where preview='old'"); c.commit(); c.close()
  show(); fast(TAB); fast(ENTER); check('and never a pinned entry instead of the newest',closed() and "b'new'" in clip(),clip())
def meanwhile():
  # things that happen while a dialog is open
  pr=P([os.environ['PROBE']],DISPLAY=disp,XAUTHORITY=env['XAUTHORITY']); wait(lambda:pr.o,5)
  key(30); a('png 1600 700',.8); wait(lambda:names()==['Image 1600 × 700'],4); show(); key(SPACE); time.sleep(.9); pr('set arrived'); wait(lambda:names()[0]=='arrived',4); time.sleep(.5)
  key(ENTER); check('Enter takes the previewed picture, not a newer copy',closed() and wait(lambda:names()[0]=='Image 1600 × 700',3),names())
  simple('precious'); show(); key(CTRL,E_); time.sleep(.8); key(END); key(2); time.sleep(.3); key(56,TAB); time.sleep(1)
  for i in range(11): do('copy filler%d'%i,'filler%d'%i)
  gone='precious' not in names(); key(56,TAB); time.sleep(.8); key(CTRL,ENTER); check('an edited text is saved although its entry was removed',gone and wait(lambda:names()[0]=='precious1',3),(gone,names())); time.sleep(.6); shot('resaved'); key(ESC); closed(); check('and copied',"b'precious1'" in clip(),clip())
  show(); key(CTRL,E_); time.sleep(.8); key(CTRL,30); key(14); key(CTRL,ENTER); time.sleep(.6); shot('not-saved'); check('a blank text is not saved and the editor stays',names()[0]=='precious1' and not active(),names()); key(3); key(CTRL,ENTER); check('and can be saved after a correction',wait(lambda:names()[0]=='2',3),names()); time.sleep(.6); shot('corrected'); key(ESC); closed()
  key(30); a('file',1); check('a file with a picture is shown by its name','cat.png' in names()[0],repr(names()[0])[:200]); show(); shot('file'); key(ESC); closed()
  key(30); a('nul',1); show(); key(CTRL,E_); time.sleep(.8); shot('nul'); run('--toggle'); check('text that cannot be edited leaves the popup working',closed())
def load():
  import zlib,struct
  # 200 pictures of 1280x520, stored like the application does
  from PIL import Image,ImageDraw
  import hashlib,io
  D=os.path.dirname(DB)+'/images/'; c=sqlite3.connect(DB); now=int(time.time()*1000)
  for i in range(200):
    im=Image.effect_noise((440,176),40+i%50).convert('RGB'); b=io.BytesIO(); im.save(b,'PNG'); h=hashlib.sha256(b'%d'%i).hexdigest()
    for f in(h,h+'.thumb.png'): open(D+f,'wb').write(b.getvalue())
    n=c.execute('insert into entries(hash,kind,preview,created_at,last_used_at) values(?,?,?,?,?)',(bytes.fromhex(h),'image','Image 1280 × 520',1,now-i*1000)).lastrowid; c.execute("insert into entry_formats(entry_id,mime,data,file) values(?,?,x'',?)",(n,'image/png',h))
  c.commit(); c.close()
  mem=lambda:int(next(l for l in open('/proc/%d/status'%u.p.pid) if l.startswith('RssAnon')).split()[1])//1024
  cpu=lambda:sum(map(int,open('/proc/%d/stat'%u.p.pid).read().split()[13:15]))*10
  print('hidden before: %d MB'%mem()); m,c0=0,cpu()
  t=time.time(); run('--toggle'); opened(); print('open with 200 pictures: %.0f ms, app CPU %d ms'%((time.time()-t)*1000,cpu()-c0)); time.sleep(1); print('open: %d MB'%mem()); shot('pictures')
  c0=cpu(); do_=time.time(); key(CTRL,P_); wait(lambda:rows()[0][1],3); time.sleep(1); print('pin: app CPU %d ms'%(cpu()-c0))
  key(END); time.sleep(.8); shot('pictures-end'); print('at the end: %d MB'%mem()); key(ESC); closed(); time.sleep(1); print('hidden after: %d MB'%mem())
  c0=cpu(); time.sleep(4); check('no CPU while hidden',cpu()==c0,cpu()-c0)
{'look':look,'pick':pick,'delete':delete,'select':select,'filters':filters,'image':image,'edit':edit,'load':load,'menu':menu,'small':small,'long':long,'reopen':reopen,'longselect':longselect,'damaged':damaged,'quick':quick,'meanwhile':meanwhile}[PART]()
check('still running',PART=='delete' or u.p.poll() is None)
log=''.join(l for l in open(R+'/err.log') if 'file monitor' not in l and 'Failed to parse `NameLost` signal' not in l and 'ignoring invalid settings' not in l); check('no warnings in the log',not re.search('CRITICAL|WARN|panicked',log),log[-1500:])
print('elapsed %.0fs'%(time.time()-T0)); fin('%d failed'%len(bad),1 if bad else 0)
