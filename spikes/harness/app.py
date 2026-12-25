# Native Wayland GTK4 client; commands on stdin
import hashlib,sys,threading,os,struct,zlib,gi
gi.require_version('Gtk','4.0')
from gi.repository import Gtk,Gdk,GLib,Gio
name=sys.argv[1]; popup=None
app=Gtk.Application(application_id='org.probe.'+name,flags=Gio.ApplicationFlags.NON_UNIQUE)
def say(*a): print(name,*a,flush=True)
def png(w,h):
  # A gradient, so that a preview can be recognised in a screenshot
  row=lambda y:b'\0'+b''.join(bytes((x*255//w,y*255//h,140)) for x in range(w))
  part=lambda t,d:struct.pack('>I',len(d))+t+d+struct.pack('>I',zlib.crc32(t+d))
  return b'\x89PNG\r\n\x1a\n'+part(b'IHDR',struct.pack('>IIBBBBB',w,h,8,2,0,0,0))+part(b'IDAT',zlib.compress(b''.join(row(y) for y in range(h)),1))+part(b'IEND',b'')
def cp(d): return Gdk.ContentProvider.new_union([Gdk.ContentProvider.new_for_bytes(m,GLib.Bytes.new(b)) for m,b in d])
def cmd(l):
  global popup
  k,_,a=l.partition(' '); c=win.get_clipboard()
  if k=='copy': say('copied',c.set_content(cp([('text/plain;charset=utf-8',a.replace('\\n','\n').encode())])))
  elif k=='secret': say('copied',c.set_content(cp([('text/plain;charset=utf-8',a.encode()),('x-kde-passwordManagerHint',b'secret')])))
  elif k=='html': say('copied',c.set_content(cp([('text/html',b'<b>x</b>'),('text/plain;charset=utf-8',b'x')])))
  elif k=='file': say('copied',c.set_content(cp([('image/png',png(60,40)),('text/uri-list',b'file:///home/me/cat.png\r\n')])))
  elif k=='nul': say('copied',c.set_content(cp([('text/plain;charset=utf-8',b'before\0after')])))
  elif k=='img': say('copied',c.set_content(cp([('image/png',os.urandom(int(a)))])))
  elif k=='png':
    b=png(*map(int,a.split())); say('copied',c.set_content(cp([('image/png',b),('text/html',b'<img src="x">')])),hashlib.sha256(b).hexdigest()[:12])
  elif k=='big': say('copied',c.set_content(cp([('text/plain;charset=utf-8',(b'0123456789abcdef'*(int(a)//16)))])))
  elif k=='read':
    def got(c,r):
      try:
        st,m=c.read_finish(r); o=Gio.MemoryOutputStream.new_resizable()
        def done(o,r):
          o.splice_finish(r); b=o.steal_as_bytes().get_data(); say('read',m,len(b),hashlib.sha256(b).hexdigest()[:12],b[:40])
        o.splice_async(st,Gio.OutputStreamSpliceFlags.CLOSE_SOURCE|Gio.OutputStreamSpliceFlags.CLOSE_TARGET,0,None,done)
      except Exception as e: say('read failed',e)
    c.read_async([a],0,None,got)
  elif k=='clear': ent.set_text(''); combos.clear()
  elif k=='keys': say('keys',*combos)
  elif k=='size': win.set_default_size(*map(int,a.split()))
  elif k=='get': say('text',repr(ent.get_text()),'active',win.is_active())
  elif k=='popup':
    popup=Gtk.Window(application=app,title='popup',decorated=False,default_width=300,default_height=300); popup.set_child(Gtk.SearchEntry()); popup.present()
  elif k=='pget': say('popup-active',popup.is_active())
  elif k=='pclose': popup.destroy()
  return False
combos=[]
def pressed(c,v,code,mods):
  combos.append(Gtk.accelerator_name(Gdk.keyval_to_lower(v),mods&Gtk.accelerator_get_default_mod_mask())); return False
def rd():
  for l in sys.stdin: GLib.idle_add(cmd,l.rstrip('\n'))
def act(a):
  global win,ent
  win=Gtk.ApplicationWindow(application=app,title=name,default_width=500,default_height=300); ent=Gtk.Entry(); win.set_child(ent); kc=Gtk.EventControllerKey(propagation_phase=Gtk.PropagationPhase.CAPTURE); kc.connect('key-pressed',pressed); win.add_controller(kc); win.present(); ent.grab_focus()
  say('backend',type(win.get_display()).__name__); threading.Thread(target=rd,daemon=True).start()
app.connect('activate',act); app.run([])
