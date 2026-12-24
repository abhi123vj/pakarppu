# Native Wayland client. Prints when text arrives; copies many texts in a row.
import sys,threading,time,gi
gi.require_version('Gtk','4.0')
from gi.repository import Gtk,Gdk,GLib,Gio
app=Gtk.Application(application_id='org.bench.Client',flags=Gio.ApplicationFlags.NON_UNIQUE); keep=[]
def say(*a): print(*a,flush=True)
def put(mime,b): win.get_clipboard().set_content(Gdk.ContentProvider.new_for_bytes(mime,GLib.Bytes.new(b)))
T='text/plain;charset=utf-8'
def cmd(l):
  k,_,a=l.partition(' ')
  if k=='flood':
    n,ms,tag=a.split(); n=int(n); i=[0]
    def step():
      put(T,('%s %d the quick brown fox jumps over the lazy dog'%(tag,i[0])).encode()); i[0]+=1
      if i[0]<n: return True
      say('flooded'); return False
    GLib.timeout_add(int(ms),step)
  elif k=='text': put(T,b'0123456789abcde\n'*(int(a)//16)); say('copied')
  elif k=='file': put('image/png',open(a,'rb').read()); say('copied')
  elif k=='clear': ent.set_text(''); say('cleared')
  return False
def rd():
  for l in sys.stdin: GLib.idle_add(cmd,l.rstrip('\n'))
def act(a):
  global win,ent
  win=Gtk.ApplicationWindow(application=app,title='client',default_width=500,default_height=300); ent=Gtk.Entry(); win.set_child(ent)
  ent.connect('changed',lambda e:e.get_text() and say('text',time.monotonic()*1000,len(e.get_text())))
  win.connect('notify::is-active',lambda *_:say('active',win.is_active(),time.monotonic()*1000)); win.present(); ent.grab_focus(); say('up'); threading.Thread(target=rd,daemon=True).start()
app.connect('activate',act); app.run([])
