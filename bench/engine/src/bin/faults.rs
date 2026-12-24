//! What the library does with damaged files and hostile pictures.
use pakarppu::{clipboard::{Capture, Format, TEXT}, history::{Filter, NewEntry, Repository, Retention, open_or_replace}};
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};
fn dir(n: &str) -> PathBuf { let d = PathBuf::from(std::env::args().nth(1).unwrap()).join(n); fs::create_dir_all(&d).unwrap(); d }
fn text(s: &str) -> Capture { Capture { formats: vec![Format::new(TEXT, s)], source_app: None } }
fn png(w: u32, h: u32) -> Vec<u8> { let mut o = std::io::Cursor::new(Vec::new()); image::RgbImage::new(w, h).write_to(&mut o, image::ImageFormat::Png).unwrap(); o.into_inner() }
fn image(b: &[u8]) -> Capture { Capture { formats: vec![Format::new("image/png", b)], source_app: None } }
fn hwm() -> u64 { fs::read_to_string("/proc/self/status").unwrap().lines().find(|l| l.starts_with("VmHWM")).unwrap().split_whitespace().nth(1).unwrap().parse::<u64>().unwrap() / 1024 }
fn main() {
    let d = dir("corrupt"); let p = d.join("history.db"); let mut r = Repository::open(&p).unwrap(); for i in 0..300 { r.add(text(&format!("{i} {}", "x".repeat(300)))).unwrap(); } drop(r);
    let good = fs::read(&p).unwrap();
    let mut b = good.clone(); b[..100].fill(0x55); fs::write(&p, &b).unwrap(); println!("damaged header: open -> {:?}", Repository::open(&p).map(drop));
    let mut b = good.clone(); let n = b.len(); b[4096..n / 2].fill(0x55); fs::write(&p, &b).unwrap();
    match Repository::open(&p) { Err(e) => println!("damaged pages: open -> Err({e})"), Ok(mut r) => println!("damaged pages: open ok, list -> {:?}, add -> {:?}, prune -> {:?}", r.list("", Filter::All, 9999).map(|v| v.len()), r.add(text("new")), r.prune(Retention::default())) }
    println!("damaged pages: open_or_replace -> replaced = {:?}", open_or_replace(&p).map(|(_, replaced)| replaced));
    let d = dir("image"); let p = d.join("history.db"); let mut r = Repository::open(&p).unwrap(); let pic = png(400, 300); let id = r.add(image(&pic)).unwrap().unwrap();
    let f = fs::read_dir(d.join("images")).unwrap().map(|f| f.unwrap().path()).find(|f| !f.to_string_lossy().contains("thumb")).unwrap(); fs::write(&f, &pic[..20]).unwrap();
    r.add(image(&pic)).unwrap(); println!("truncated picture, copied again: repaired = {}", r.formats(id).unwrap()[0].data == pic); drop(r);
    let d = dir("readonly"); let p = d.join("history.db"); drop(Repository::open(&p).unwrap()); fs::write(d.join("images/orphan"), "x").unwrap(); fs::set_permissions(d.join("images"), fs::Permissions::from_mode(0o500)).unwrap();
    println!("one leftover picture that cannot be deleted: open -> {:?}", Repository::open(&p).map(drop)); fs::set_permissions(d.join("images"), fs::Permissions::from_mode(0o700)).unwrap();
    for side in [8000, 13000, 14000] { let b = png(side, side); let base = hwm(); let mut e = NewEntry::new(image(&b)).unwrap(); let ok = e.load_image(); println!("{side}x{side} picture of {} KB: accepted = {ok}, process peak {base} -> {} MB", b.len() / 1024, hwm()); }
}
