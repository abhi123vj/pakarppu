//! Storage and search costs, with an allocator that counts.
//! engine-bench <directory on the disk to test>
use pakarppu::{clipboard::{Capture, Format, TEXT}, history::{Filter, NewEntry, Repository, Retention}};
use std::{alloc::{GlobalAlloc, Layout, System}, path::Path, sync::atomic::{AtomicUsize, Ordering::Relaxed}, time::Instant};
struct Count;
static N: AtomicUsize = AtomicUsize::new(0);
static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
fn add(n: usize) { N.fetch_add(1, Relaxed); let l = LIVE.fetch_add(n, Relaxed) + n; PEAK.fetch_max(l, Relaxed); }
unsafe impl GlobalAlloc for Count {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 { add(l.size()); unsafe { System.alloc(l) } }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) { LIVE.fetch_sub(l.size(), Relaxed); unsafe { System.dealloc(p, l) } }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 { LIVE.fetch_sub(l.size(), Relaxed); add(n); unsafe { System.realloc(p, l, n) } }
}
#[global_allocator]
static A: Count = Count;
fn text(s: String) -> Capture { Capture { formats: vec![Format::new(TEXT, s)], source_app: None } }
/// Median time, and allocations and peak extra memory of one call.
fn measure<T>(name: &str, times: usize, mut f: impl FnMut(usize) -> T) {
    let mut t = Vec::new(); let (mut n, mut p) = (0, 0);
    for i in 0..times { let (n0, l0) = (N.load(Relaxed), LIVE.load(Relaxed)); PEAK.store(l0, Relaxed); let s = Instant::now(); let r = f(i); t.push(s.elapsed()); n = N.load(Relaxed) - n0; p = PEAK.load(Relaxed) - l0; drop(r); }
    t.sort(); println!("{name:<44} median {:>9.3} ms  max {:>9.3} ms  {n:>7} allocs  peak {:>8.1} KB", t[times / 2].as_secs_f64() * 1e3, t[times - 1].as_secs_f64() * 1e3, p as f64 / 1024.0);
}
fn body(i: usize, size: usize) -> String { let w = ["alpha", "river", "stone", "window", "garden", "project", "Meeting", "budget"]; let mut s = format!("#{i} "); let mut k = i; while s.len() < size { k = k.wrapping_mul(1103515245).wrapping_add(12345); s.push_str(w[(k >> 16) % 8]); s.push(' '); } s }
fn store(r: &mut Repository, c: Capture, keep: u32) { let mut e = NewEntry::new(c).unwrap(); if r.refresh(&e).unwrap().is_none() { assert!(e.load_image()); r.insert(&e).unwrap(); } r.prune(Retention { max_entries: keep, max_age: None }).unwrap(); }
fn main() {
    let dir = std::env::args().nth(1).expect("directory");
    for (n, size) in [(200, 100), (1000, 100), (200, 10_000), (1000, 10_000), (200, 1_000_000)] {
        let d = format!("{dir}/{n}-{size}"); let path = Path::new(&d).join("history.db"); drop(Repository::open(&path).unwrap());
        // Filled directly, without one synchronised write for each entry.
        let mut c = rusqlite::Connection::open(&path).unwrap(); let tx = c.transaction().unwrap();
        for i in 0..n { let s = body(i, size); let p: String = s.chars().take(300).collect(); tx.execute("INSERT INTO entries(hash,kind,preview,created_at,last_used_at,chars) VALUES(?1,'text',?2,1,?3,?4)", rusqlite::params![format!("{i:032}").as_bytes(), p, i as i64, s.len() as i64]).unwrap(); tx.execute("INSERT INTO entry_formats(entry_id,mime,data) VALUES(?1,?2,?3)", rusqlite::params![tx.last_insert_rowid(), TEXT, s.as_bytes()]).unwrap(); }
        tx.commit().unwrap(); drop(c);
        println!("--- {n} entries of {size} bytes");
        measure("open database", 5, |_| Repository::open(&path).unwrap());
        let mut r = Repository::open(&path).unwrap();
        measure("list", 30, |_| r.list("", Filter::All, 1000).unwrap());
        let times = if size > 100_000 { 5 } else { 30 };
        measure("search, common word", times, |_| r.list("garden", Filter::All, 1000).unwrap());
        measure("search, no match", times, |_| r.list("zzqqx", Filter::All, 1000).unwrap());
        measure("store a copy, history not full", 20, |i| store(&mut r, text(format!("new {i}")), 5000));
        measure("store a copy, history full", 20, |i| store(&mut r, text(format!("full {i}")), n as u32));
    }
    let d = format!("{dir}/images"); let mut r = Repository::open(&Path::new(&d).join("history.db")).unwrap();
    println!("--- large copies");
    measure("prepare 16 MB text", 5, |i| NewEntry::new(text(body(i, 16_000_000))).unwrap());
    let png = std::fs::read(std::env::args().nth(2).expect("png")).unwrap();
    measure("decode and shrink a 4K picture", 3, |_| { let mut e = NewEntry::new(Capture { formats: vec![Format::new("image/png", png.clone())], source_app: None }).unwrap(); assert!(e.load_image()); });
    measure("store a 4K picture", 1, |_| store(&mut r, Capture { formats: vec![Format::new("image/png", png.clone())], source_app: None }, 200));
}
