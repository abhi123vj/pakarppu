// Background X11 client: never maps a window, never has focus.
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::{
    io::BufRead,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    protocol::{
        Event,
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::*,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};
fn atom(c: &RustConnection, n: &str) -> Result<u32> {
    Ok(c.intern_atom(false, n.as_bytes())?.reply()?.atom)
}
fn next(c: &RustConnection, q: &mut Vec<Event>, want: impl Fn(&Event) -> bool) -> Result<Event> {
    let t = Instant::now();
    loop {
        while let Some(e) = c.poll_for_event()? {
            if want(&e) {
                return Ok(e);
            }
            q.push(e)
        }
        if t.elapsed() > Duration::from_secs(5) {
            anyhow::bail!("timeout")
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn read(
    c: &RustConnection,
    w: u32,
    clip: u32,
    target: u32,
    prop: u32,
    incr: u32,
    q: &mut Vec<Event>,
) -> Result<(Vec<u8>, bool)> {
    c.delete_property(w, prop)?;
    c.convert_selection(w, clip, target, prop, x11rb::CURRENT_TIME)?;
    c.flush()?;
    let e = next(
        c,
        q,
        |e| matches!(e,Event::SelectionNotify(n) if n.target==target),
    )?;
    if let Event::SelectionNotify(n) = e {
        if n.property == 0 {
            anyhow::bail!("refused")
        }
    }
    let r = c
        .get_property(false, w, prop, AtomEnum::ANY, 0, u32::MAX / 4)?
        .reply()?;
    if r.type_ != incr {
        return Ok((r.value, false));
    }
    let mut out = vec![];
    q.retain(|e| !matches!(e, Event::PropertyNotify(_)));
    c.delete_property(w, prop)?;
    c.flush()?;
    loop {
        next(
            c,
            q,
            |e| matches!(e,Event::PropertyNotify(p) if p.atom==prop&&p.state==Property::NEW_VALUE),
        )?;
        let r = c
            .get_property(true, w, prop, AtomEnum::ANY, 0, u32::MAX / 4)?
            .reply()?;
        c.flush()?;
        if r.value.is_empty() {
            return Ok((out, true));
        }
        out.extend(r.value);
    }
}
fn main() -> Result<()> {
    let (c, s) = x11rb::connect(None).context("connect")?;
    let c = Arc::new(c);
    let root = c.setup().roots[s].root;
    let w = c.generate_id()?;
    c.create_window(
        0,
        w,
        root,
        -1,
        -1,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?
    .check()?;
    let (clip, targets, prop, incr, utf8, plain) = (
        atom(&c, "CLIPBOARD")?,
        atom(&c, "TARGETS")?,
        atom(&c, "PROBE")?,
        atom(&c, "INCR")?,
        atom(&c, "UTF8_STRING")?,
        atom(&c, "text/plain;charset=utf-8")?,
    );
    c.xfixes_query_version(5, 0)?.reply()?;
    c.xfixes_select_selection_input(
        w,
        clip,
        SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE,
    )?
    .check()?;
    let own = Arc::new(Mutex::new(String::new()));
    {
        let (c, own) = (c.clone(), own.clone());
        std::thread::spawn(move || {
            for l in std::io::stdin().lock().lines().map_while(Result::ok) {
                if let Some(t) = l.strip_prefix("set ") {
                    if let Ok(mut o) = own.lock() {
                        *o = t.into()
                    }
                    let _ = c.set_selection_owner(w, clip, x11rb::CURRENT_TIME);
                    let _ = c.flush();
                }
            }
        });
    }
    println!("READY");
    let mut q = vec![];
    loop {
        let e = if q.is_empty() {
            c.wait_for_event()?
        } else {
            q.remove(0)
        };
        match e {
            Event::XfixesSelectionNotify(n) => {
                if n.owner == w {
                    println!("EVENT self-owned");
                    continue;
                }
                if n.owner == 0 {
                    println!("EVENT no-owner");
                    continue;
                }
                let t = Instant::now();
                let (raw, _) = match read(&c, w, clip, targets, prop, incr, &mut q) {
                    Ok(r) => r,
                    Err(e) => {
                        println!("EVENT targets-failed {e}");
                        continue;
                    }
                };
                let mut names = vec![];
                for a in raw.chunks_exact(4) {
                    let id = u32::from_ne_bytes([a[0], a[1], a[2], a[3]]);
                    names.push((
                        id,
                        String::from_utf8_lossy(&c.get_atom_name(id)?.reply()?.name).into_owned(),
                    ));
                }
                let pick = ["image/png", "text/plain;charset=utf-8", "UTF8_STRING"]
                    .iter()
                    .find_map(|m| names.iter().find(|x| x.1 == *m));
                let list = names
                    .iter()
                    .map(|x| x.1.as_str())
                    .collect::<Vec<_>>()
                    .join(",");
                match pick {
                    Some((id, m)) => match read(&c, w, clip, *id, prop, incr, &mut q) {
                        Ok((d, i)) => {
                            let h: String = Sha256::digest(&d)
                                .iter()
                                .take(6)
                                .map(|b| format!("{b:02x}"))
                                .collect();
                            println!(
                                "EVENT mime={m} len={} incr={i} sha={h} us={} targets=[{list}]",
                                d.len(),
                                t.elapsed().as_micros()
                            )
                        }
                        Err(e) => println!("EVENT read-failed {e} [{list}]"),
                    },
                    None => println!("EVENT nothing-readable [{list}]"),
                }
            }
            Event::SelectionRequest(r) => {
                let p = if r.property == 0 {
                    r.target
                } else {
                    r.property
                };
                let mut ok = p;
                if r.target == targets {
                    c.change_property32(
                        PropMode::REPLACE,
                        r.requestor,
                        p,
                        AtomEnum::ATOM,
                        &[targets, utf8, plain],
                    )?;
                } else if r.target == utf8 || r.target == plain {
                    let t = own.lock().map(|x| x.clone()).unwrap_or_default();
                    c.change_property8(PropMode::REPLACE, r.requestor, p, r.target, t.as_bytes())?;
                } else {
                    ok = 0
                }
                c.send_event(
                    false,
                    r.requestor,
                    EventMask::NO_EVENT,
                    SelectionNotifyEvent {
                        response_type: SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: r.time,
                        requestor: r.requestor,
                        selection: r.selection,
                        target: r.target,
                        property: ok,
                    },
                )?;
                c.flush()?;
            }
            _ => {}
        }
    }
}
