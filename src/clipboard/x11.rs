//! Clipboard backend that talks X11 through Xwayland.
//!
//! GNOME offers background Wayland clients no clipboard access, but Mutter
//! mirrors the clipboard to X11 in both directions regardless of focus. This
//! backend is a client without a visible window that receives XFixes events, so
//! it sleeps until something happens.

use std::{
    collections::HashMap,
    io::{PipeReader, PipeWriter, Read, Write},
    os::fd::AsFd,
    panic::{AssertUnwindSafe, catch_unwind},
    rc::Rc,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use tracing::{debug, error, info, warn};
use x11rb::{
    CURRENT_TIME, atom_manager,
    connection::Connection,
    errors::{ConnectError, ConnectionError, ReplyError, ReplyOrIdError},
    protocol::{
        Event,
        res::{ClientIdMask, ClientIdSpec, ConnectionExt as _},
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, CreateWindowAux,
            EventMask, PropMode, Property, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent,
            SelectionRequestEvent, Timestamp, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

use super::{
    Capture, ClipboardBackend, ClipboardError, Format, Rules, SizeLimits, TooLarge,
    formats::{Selection, Wanted, is_image, offered_targets, select},
};

/// Longest silence tolerated from the other side of a transfer.
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(3);
/// Data larger than this is served in pieces.
const CHUNK: usize = 256 * 1024;
const COMMAND_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_RECONNECT_DELAY: Duration = Duration::from_secs(30);
/// Xwayland needs a moment to start, and a few seconds to restart.
const SHORT_INTERRUPTION: Duration = Duration::from_secs(10);

/// Password managers whose copies are never read. Most also mark them, which
/// works for Wayland programs too.
const PASSWORD_MANAGERS: [&str; 8] = [
    "keepassxc",
    "keepass",
    "keepass2",
    "bitwarden",
    "1password",
    "enpass",
    "proton-pass",
    "secrets",
];

atom_manager! {
    Atoms: AtomsCookie {
        CLIPBOARD,
        TARGETS,
        TIMESTAMP,
        INCR,
        TRANSFER: b"PAKARPPU_TRANSFER",
    }
}

enum Command {
    Contents(Vec<Format>, Sender<Result<(), ClipboardError>>),
    Rules(Rules),
}

/// Handle to the backend thread, which stops when this is dropped.
pub struct X11Backend {
    link: Mutex<Option<Link>>,
    outage: Outage,
    thread: Option<thread::JoinHandle<()>>,
}

/// When the connection was lost, or `None` while there is one.
#[derive(Clone)]
struct Outage(Arc<Mutex<Option<Instant>>>);

impl Outage {
    fn lock(&self) -> MutexGuard<'_, Option<Instant>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

struct Link {
    commands: Sender<Command>,
    wake: PipeWriter,
}

impl X11Backend {
    /// Starts watching the clipboard.
    pub fn spawn(
        captures: Sender<Result<Capture, TooLarge>>,
        limits: SizeLimits,
        rules: Rules,
    ) -> Result<Self, ClipboardError> {
        let (commands, receiver) = mpsc::channel();
        let (wake_reader, wake) = std::io::pipe()?;
        let outage = Outage(Arc::new(Mutex::new(Some(Instant::now()))));
        let worker = Worker {
            outage: outage.clone(),
            captures,
            commands: receiver,
            wake: wake_reader,
            limits,
            rules: lowercase(rules),
            postponed: None,
        };
        let thread = thread::Builder::new()
            .name("clipboard".into())
            .spawn(move || worker.run())?;
        Ok(Self {
            link: Mutex::new(Some(Link { commands, wake })),
            outage,
            thread: Some(thread),
        })
    }

    fn link(&self) -> MutexGuard<'_, Option<Link>> {
        self.link.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn send(&self, command: Command) -> Result<(), ClipboardError> {
        let mut link = self.link();
        let link = link.as_mut().ok_or(ClipboardError::Disconnected)?;
        link.commands
            .send(command)
            .map_err(|_| ClipboardError::Disconnected)?;
        link.wake
            .write_all(&[1])
            .map_err(|_| ClipboardError::Disconnected)
    }
}

impl ClipboardBackend for X11Backend {
    fn set_contents(&self, formats: Vec<Format>) -> Result<(), ClipboardError> {
        let (reply, result) = mpsc::channel();
        self.send(Command::Contents(formats, reply))?;
        result
            .recv_timeout(COMMAND_TIMEOUT)
            .map_err(|_| ClipboardError::Disconnected)?
    }

    fn set_rules(&self, rules: Rules) -> Result<(), ClipboardError> {
        self.send(Command::Rules(rules))
    }

    fn is_connected(&self) -> bool {
        self.outage
            .lock()
            .is_none_or(|since| since.elapsed() < SHORT_INTERRUPTION)
    }
}

impl Drop for X11Backend {
    fn drop(&mut self) {
        // Closing the pipe wakes the thread, which then sees the closed channel.
        self.link().take();
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            warn!("clipboard thread panicked");
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum X11Error {
    #[error(transparent)]
    Connect(#[from] ConnectError),
    #[error(transparent)]
    Connection(#[from] ConnectionError),
    #[error(transparent)]
    Reply(#[from] ReplyError),
    #[error(transparent)]
    ReplyOrId(#[from] ReplyOrIdError),
    #[error("waiting for events failed: {0}")]
    Poll(#[from] rustix::io::Errno),
}

/// Why a single read did not produce data.
enum ReadError {
    /// The owner refused or stalled. Other formats may work.
    Skipped(&'static str),
    /// The same, but because of the size limit.
    TooLarge,
    /// A newer copy, a command to replace the content, or a pause arrived.
    Superseded,
    Fatal(X11Error),
}

impl<E: Into<X11Error>> From<E> for ReadError {
    fn from(error: E) -> Self {
        Self::Fatal(error.into())
    }
}

#[derive(PartialEq, Eq)]
enum Wake {
    Event,
    Command,
    Timeout,
}

struct Worker {
    outage: Outage,
    captures: Sender<Result<Capture, TooLarge>>,
    commands: Receiver<Command>,
    wake: PipeReader,
    limits: SizeLimits,
    /// With lowercase program names.
    rules: Rules,
    /// A command that arrived during a read.
    postponed: Option<Command>,
}

fn lowercase(mut rules: Rules) -> Rules {
    for name in &mut rules.excluded {
        *name = name.to_lowercase();
    }
    rules
}

impl Worker {
    fn run(mut self) {
        self.keep_running(|worker| Session::open(worker)?.run());
    }

    /// Repeats `session` until it ends without an error. That reconnects when
    /// Xwayland restarts. A session handles data from other programs, so a
    /// panic in one must not end the recording either.
    fn keep_running(&mut self, session: impl Fn(&mut Self) -> Result<(), X11Error>) {
        let mut delay = Duration::from_secs(1);
        loop {
            let started = Instant::now();
            match catch_unwind(AssertUnwindSafe(|| session(self))) {
                Ok(Ok(())) => return,
                Ok(Err(error)) => warn!(%error, "clipboard connection lost"),
                Err(_) => error!("reading the clipboard panicked, connecting again"),
            }
            self.outage.lock().get_or_insert_with(Instant::now);
            if started.elapsed() > MAX_RECONNECT_DELAY {
                delay = Duration::from_secs(1);
            }
            if !self.wait_while_disconnected(delay) {
                return;
            }
            delay = (delay * 2).min(MAX_RECONNECT_DELAY);
        }
    }

    fn next_command(&mut self) -> Result<Command, TryRecvError> {
        self.postponed
            .take()
            .map_or_else(|| self.commands.try_recv(), Ok)
    }

    /// Handles commands that arrive while content is being read. Returns
    /// whether the read can go on.
    fn may_continue(&mut self) -> bool {
        loop {
            match self.next_command() {
                Ok(Command::Rules(rules)) => {
                    self.rules = lowercase(rules);
                    if self.rules.paused {
                        return false;
                    }
                }
                Ok(command) => {
                    self.postponed = Some(command);
                    return false;
                }
                Err(TryRecvError::Empty) => return true,
                Err(TryRecvError::Disconnected) => return false,
            }
        }
    }

    /// Returns false when the backend is shutting down.
    fn wait_while_disconnected(&mut self, delay: Duration) -> bool {
        let deadline = Instant::now() + delay;
        loop {
            match self
                .commands
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(Command::Rules(rules)) => self.rules = lowercase(rules),
                Ok(Command::Contents(_, reply)) => {
                    let _ = reply.send(Err(ClipboardError::Disconnected));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return true,
                Err(mpsc::RecvTimeoutError::Disconnected) => return false,
            }
        }
    }
}

/// Content this process currently offers to other applications.
struct Owned {
    targets: Vec<(Atom, usize)>,
    formats: Vec<Rc<Format>>,
    since: Timestamp,
}

/// A chunked transfer to another application.
struct Outgoing {
    target: Atom,
    content: Rc<Format>,
    sent: usize,
    last_activity: Instant,
}

struct Session<'a> {
    worker: &'a mut Worker,
    conn: RustConnection,
    atoms: Atoms,
    root: Window,
    window: Window,
    pending: Vec<Event>,
    owned: Option<Owned>,
    outgoing: HashMap<(Window, Atom), Outgoing>,
}

impl<'a> Session<'a> {
    fn open(worker: &'a mut Worker) -> Result<Self, X11Error> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atoms = Atoms::new(&conn)?.reply()?;
        let window = conn.generate_id()?;
        create_hidden_window(&conn, root, window)?;
        conn.xfixes_query_version(5, 0)?.reply()?;
        conn.xfixes_select_selection_input(
            window,
            atoms.CLIPBOARD,
            SelectionEventMask::SET_SELECTION_OWNER,
        )?
        .check()?;
        *worker.outage.lock() = None;
        info!("watching the clipboard");
        Ok(Self {
            worker,
            conn,
            atoms,
            root,
            window,
            pending: Vec::new(),
            owned: None,
            outgoing: HashMap::new(),
        })
    }

    /// Runs until shutdown (`Ok`) or until the connection breaks.
    fn run(&mut self) -> Result<(), X11Error> {
        loop {
            if !self.run_commands()? {
                return Ok(());
            }
            self.drain_connection()?;
            if self.pending.is_empty() {
                let timeout = (!self.outgoing.is_empty()).then_some(TRANSFER_TIMEOUT);
                self.wait(timeout)?;
                self.outgoing
                    .retain(|_, t| t.last_activity.elapsed() < TRANSFER_TIMEOUT);
                continue;
            }
            let event = self.pending.remove(0);
            self.handle(event)?;
        }
    }

    fn handle(&mut self, event: Event) -> Result<(), X11Error> {
        match event {
            Event::XfixesSelectionNotify(e) if e.owner == self.window => {
                if let Some(owned) = &mut self.owned {
                    owned.since = e.selection_timestamp;
                }
            }
            Event::XfixesSelectionNotify(e) => {
                self.owned = None;
                // Only the newest owner can still be read.
                if e.owner != x11rb::NONE && !self.worker.rules.paused && !self.newer_copy_pending()
                {
                    let source = self.program_of(e.owner)?;
                    if source.as_ref().is_some_and(|s| self.is_excluded(s)) {
                        debug!("skipped a copy from an excluded program");
                        return Ok(());
                    }
                    self.capture(source)?;
                }
            }
            Event::SelectionRequest(e) => self.serve(&e)?,
            Event::PropertyNotify(e) if e.state == Property::DELETE => {
                self.send_next_chunk(e.window, e.atom)?;
            }
            // Windows of other applications can vanish at any time.
            Event::Error(e) => debug!(kind = ?e.error_kind, "ignored X11 error"),
            _ => {}
        }
        Ok(())
    }

    // --- Commands -----------------------------------------------------------

    /// Returns false when the backend handle was dropped.
    fn run_commands(&mut self) -> Result<bool, X11Error> {
        loop {
            match self.worker.next_command() {
                Ok(Command::Rules(rules)) => self.worker.rules = lowercase(rules),
                Ok(Command::Contents(formats, reply)) => {
                    let result = self.take_ownership(formats)?;
                    let _ = reply.send(result);
                }
                Err(TryRecvError::Empty) => return Ok(true),
                Err(TryRecvError::Disconnected) => return Ok(false),
            }
        }
    }

    fn take_ownership(
        &mut self,
        formats: Vec<Format>,
    ) -> Result<Result<(), ClipboardError>, X11Error> {
        let mut targets = Vec::new();
        for (index, format) in formats.iter().enumerate() {
            for name in offered_targets(&format.mime) {
                targets.push((self.atom(name)?, index));
            }
        }
        self.conn
            .set_selection_owner(self.window, self.atoms.CLIPBOARD, CURRENT_TIME)?
            .check()?;
        let owner = self
            .conn
            .get_selection_owner(self.atoms.CLIPBOARD)?
            .reply()?
            .owner;
        if owner != self.window {
            return Ok(Err(ClipboardError::OwnershipLost));
        }
        // Anything still queued describes a copy older than this one.
        self.drain_connection()?;
        self.pending
            .retain(|e| !matches!(e, Event::XfixesSelectionNotify(n) if n.owner != self.window));
        self.owned = Some(Owned {
            targets,
            formats: formats.into_iter().map(Rc::new).collect(),
            since: CURRENT_TIME,
        });
        Ok(Ok(()))
    }

    fn atom(&self, name: &str) -> Result<Atom, X11Error> {
        Ok(self.conn.intern_atom(false, name.as_bytes())?.reply()?.atom)
    }

    // --- Reading ------------------------------------------------------------

    /// The program behind an X11 window. For Wayland applications the window
    /// belongs to GNOME Shell, which says nothing about the source.
    fn program_of(&self, window: Window) -> Result<Option<Program>, X11Error> {
        let spec = ClientIdSpec {
            client: window,
            mask: ClientIdMask::LOCAL_CLIENT_PID,
        };
        let reply = match self.conn.res_query_client_ids(&[spec])?.reply() {
            Ok(reply) => reply,
            // The window may be gone already.
            Err(ReplyError::X11Error(_)) => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let pid = reply.ids.first().and_then(|id| id.value.first());
        Ok(pid
            .and_then(|pid| Program::from_pid(*pid))
            .filter(|p| p.name != "gnome-shell"))
    }

    fn is_excluded(&self, program: &Program) -> bool {
        let excluded = |name: &str| {
            let name = name.to_lowercase();
            PASSWORD_MANAGERS.contains(&name.as_str()) || self.worker.rules.excluded.contains(&name)
        };
        excluded(&program.name) || excluded(&program.title)
    }

    fn capture(&mut self, source: Option<Program>) -> Result<(), X11Error> {
        // A window per capture means late replies to an abandoned one cannot
        // be mistaken for current data.
        let window = self.conn.generate_id()?;
        create_hidden_window(&self.conn, self.root, window)?;
        let result = self.read_all(window, source.as_ref().map(|s| s.name.clone()));
        self.conn.destroy_window(window)?;
        self.conn.flush()?;
        match result {
            // The rules can change during a read.
            Ok(Some(_)) if source.is_some_and(|s| self.is_excluded(&s)) => Ok(()),
            Ok(Some(capture)) => {
                // A closed receiver means the application is shutting down.
                let _ = self.worker.captures.send(Ok(capture));
                Ok(())
            }
            Ok(None) | Err(ReadError::Superseded) => Ok(()),
            Err(ReadError::Skipped(reason)) => {
                debug!(reason, "copy not captured");
                Ok(())
            }
            Err(ReadError::TooLarge) => {
                info!("skipped a picture above the size limit");
                let _ = self.worker.captures.send(Err(TooLarge));
                Ok(())
            }
            Err(ReadError::Fatal(error)) => Err(error),
        }
    }

    fn read_all(
        &mut self,
        window: Window,
        source_app: Option<String>,
    ) -> Result<Option<Capture>, ReadError> {
        let limits = self.worker.limits;
        let raw = self.read_target(window, self.atoms.TARGETS, limits.text)?;
        let mut offered = Vec::new();
        for bytes in raw.as_chunks::<4>().0 {
            let atom = Atom::from_ne_bytes(*bytes);
            // Owners may list atoms that do not exist.
            match self.conn.get_atom_name(atom)?.reply() {
                Ok(reply) => offered.push(String::from_utf8_lossy(&reply.name).into_owned()),
                Err(ReplyError::X11Error(_)) => {}
                Err(error) => return Err(error.into()),
            }
        }
        let wanted = match select(&offered, self.worker.rules.images) {
            Selection::Capture(wanted) => wanted,
            Selection::Sensitive => {
                info!("skipped a copy marked as sensitive");
                return Ok(None);
            }
            Selection::Unsupported => return Ok(None),
        };
        let mut formats = Vec::with_capacity(wanted.len());
        for Wanted { target, mime } in wanted {
            let atom = self.atom(target).map_err(ReadError::Fatal)?;
            let limit = if is_image(mime) {
                limits.image
            } else {
                limits.text
            };
            match self.read_target(window, atom, limit) {
                Ok(data) if data.is_empty() => {}
                Ok(data) => formats.push(Format::new(mime, data)),
                // The other formats only describe the picture.
                Err(error @ (ReadError::Skipped(_) | ReadError::TooLarge)) if is_image(mime) => {
                    return Err(error);
                }
                Err(ReadError::Skipped(reason)) => debug!(mime, reason, "format not captured"),
                Err(ReadError::TooLarge) => debug!(mime, "format above the size limit"),
                Err(error) => return Err(error),
            }
        }
        // Without this check, formats from two different copies could mix.
        self.drain_connection().map_err(ReadError::Fatal)?;
        if self.newer_copy_pending() {
            return Err(ReadError::Superseded);
        }
        Ok((!formats.is_empty()).then_some(Capture {
            formats,
            source_app,
        }))
    }

    fn read_target(
        &mut self,
        window: Window,
        target: Atom,
        limit: usize,
    ) -> Result<Vec<u8>, ReadError> {
        let property = self.atoms.TRANSFER;
        self.conn.convert_selection(
            window,
            self.atoms.CLIPBOARD,
            target,
            property,
            CURRENT_TIME,
        )?;
        let reply = self.next_matching(|e| match e {
            Event::SelectionNotify(n) if n.requestor == window && n.target == target => {
                Some(n.property)
            }
            _ => None,
        })?;
        if reply == x11rb::NONE {
            return Err(ReadError::Skipped("refused by the owner"));
        }
        // Deleting the property below starts a chunked transfer, so
        // notifications from before that point must not count as chunks.
        self.pending
            .retain(|e| !matches!(e, Event::PropertyNotify(n) if n.window == window));
        let (kind, first) = self.take_property(window, limit)?;
        if kind != self.atoms.INCR {
            return Ok(first);
        }
        let mut data = Vec::new();
        loop {
            self.next_matching(|e| match e {
                Event::PropertyNotify(n)
                    if n.window == window
                        && n.atom == property
                        && n.state == Property::NEW_VALUE =>
                {
                    Some(())
                }
                _ => None,
            })?;
            let (_, chunk) = self.take_property(window, limit)?;
            if chunk.is_empty() {
                return Ok(data);
            }
            if data.len() + chunk.len() > limit {
                return Err(ReadError::TooLarge);
            }
            data.extend(chunk);
        }
    }

    /// Reads and deletes the transfer property, refusing oversized content
    /// before it is copied into this process.
    fn take_property(
        &mut self,
        window: Window,
        limit: usize,
    ) -> Result<(Atom, Vec<u8>), ReadError> {
        let words = u32::try_from(limit.div_ceil(4)).unwrap_or(u32::MAX);
        let reply = self
            .conn
            .get_property(true, window, self.atoms.TRANSFER, AtomEnum::ANY, 0, words)?
            .reply()?;
        if reply.bytes_after > 0 || reply.value.len() > limit {
            self.conn.delete_property(window, self.atoms.TRANSFER)?;
            return Err(ReadError::TooLarge);
        }
        self.conn.flush()?;
        Ok((reply.type_, reply.value))
    }

    /// Waits for one event, keeping all others for later.
    fn next_matching<T>(&mut self, matches: impl Fn(&Event) -> Option<T>) -> Result<T, ReadError> {
        let deadline = Instant::now() + TRANSFER_TIMEOUT;
        loop {
            self.drain_connection().map_err(ReadError::Fatal)?;
            if self.newer_copy_pending() {
                return Err(ReadError::Superseded);
            }
            if let Some((index, found)) = self
                .pending
                .iter()
                .enumerate()
                .find_map(|(i, e)| matches(e).map(|found| (i, found)))
            {
                self.pending.remove(index);
                return Ok(found);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            match self.wait(Some(left)).map_err(ReadError::Fatal)? {
                Wake::Event => {}
                Wake::Command if self.worker.may_continue() => {}
                Wake::Command => return Err(ReadError::Superseded),
                Wake::Timeout => return Err(ReadError::Skipped("timed out")),
            }
        }
    }

    fn newer_copy_pending(&self) -> bool {
        self.pending
            .iter()
            .any(|e| matches!(e, Event::XfixesSelectionNotify(_)))
    }

    // --- Serving ------------------------------------------------------------

    /// Answers another application that is pasting. The optional `MULTIPLE`
    /// target is refused; toolkits ask for one target at a time.
    fn serve(&mut self, request: &SelectionRequestEvent) -> Result<(), X11Error> {
        // Very old clients leave the property empty and expect the target name.
        let property = if request.property == x11rb::NONE {
            request.target
        } else {
            request.property
        };
        let served = self.write_target(request, property)?;
        let reply = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property: if served { property } else { x11rb::NONE },
        };
        self.conn
            .send_event(false, request.requestor, EventMask::NO_EVENT, reply)?;
        self.conn.flush()?;
        Ok(())
    }

    fn write_target(
        &mut self,
        request: &SelectionRequestEvent,
        property: Atom,
    ) -> Result<bool, X11Error> {
        let Some(owned) = &self.owned else {
            return Ok(false);
        };
        let requestor = request.requestor;
        if request.target == self.atoms.TARGETS {
            let mut targets = vec![self.atoms.TARGETS, self.atoms.TIMESTAMP];
            targets.extend(owned.targets.iter().map(|(atom, _)| atom));
            self.conn.change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                AtomEnum::ATOM,
                &targets,
            )?;
            return Ok(true);
        }
        if request.target == self.atoms.TIMESTAMP {
            self.conn.change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                AtomEnum::INTEGER,
                &[owned.since],
            )?;
            return Ok(true);
        }
        let Some(format) = owned
            .targets
            .iter()
            .find(|(atom, _)| *atom == request.target)
            .and_then(|(_, index)| owned.formats.get(*index))
        else {
            return Ok(false);
        };
        if format.data.len() <= CHUNK {
            self.conn.change_property8(
                PropMode::REPLACE,
                requestor,
                property,
                request.target,
                &format.data,
            )?;
            return Ok(true);
        }
        // Chunks are sent as the requestor deletes the property.
        self.conn.change_window_attributes(
            requestor,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
        )?;
        let size = u32::try_from(format.data.len()).unwrap_or(u32::MAX);
        self.conn.change_property32(
            PropMode::REPLACE,
            requestor,
            property,
            self.atoms.INCR,
            &[size],
        )?;
        self.outgoing.insert(
            (requestor, property),
            Outgoing {
                target: request.target,
                content: Rc::clone(format),
                sent: 0,
                last_activity: Instant::now(),
            },
        );
        Ok(true)
    }

    fn send_next_chunk(&mut self, requestor: Window, property: Atom) -> Result<(), X11Error> {
        let Some(transfer) = self.outgoing.get_mut(&(requestor, property)) else {
            return Ok(());
        };
        let data = &transfer.content.data;
        let end = (transfer.sent + CHUNK).min(data.len());
        let chunk = &data[transfer.sent..end];
        // An empty chunk marks the end of the transfer.
        let finished = chunk.is_empty();
        self.conn.change_property8(
            PropMode::REPLACE,
            requestor,
            property,
            transfer.target,
            chunk,
        )?;
        self.conn.flush()?;
        transfer.sent = end;
        transfer.last_activity = Instant::now();
        if finished {
            self.outgoing.remove(&(requestor, property));
        }
        Ok(())
    }

    // --- Waiting ------------------------------------------------------------

    fn drain_connection(&mut self) -> Result<(), X11Error> {
        while let Some(event) = self.conn.poll_for_event()? {
            self.pending.push(event);
        }
        Ok(())
    }

    /// Sleeps until X11 traffic, a command, or the timeout. Call only after
    /// `drain_connection`, because buffered events do not wake the socket.
    fn wait(&mut self, timeout: Option<Duration>) -> Result<Wake, X11Error> {
        self.conn.flush()?;
        let timeout = timeout.map(|t| Timespec {
            tv_sec: i64::try_from(t.as_secs()).unwrap_or(i64::MAX),
            tv_nsec: t.subsec_nanos().into(),
        });
        let mut fds = [
            PollFd::new(self.conn.stream(), PollFlags::IN),
            PollFd::from_borrowed_fd(self.worker.wake.as_fd(), PollFlags::IN),
        ];
        match poll(&mut fds, timeout.as_ref()) {
            Ok(0) => return Ok(Wake::Timeout),
            Ok(_) => {}
            Err(rustix::io::Errno::INTR) => return Ok(Wake::Event),
            Err(error) => return Err(error.into()),
        }
        if fds[1].revents().is_empty() {
            return Ok(Wake::Event);
        }
        // The bytes only wake the thread; the channel holds the commands.
        if let Err(error) = self.worker.wake.read(&mut [0; 64]) {
            debug!(%error, "wake pipe read failed");
        }
        Ok(Wake::Command)
    }
}

struct Program {
    /// File name of the executable.
    name: String,
    /// Name the process gave itself. It differs for scripts and wrappers.
    title: String,
}

impl Program {
    fn from_pid(pid: u32) -> Option<Self> {
        let process = std::path::PathBuf::from(format!("/proc/{pid}"));
        let title = std::fs::read_to_string(process.join("comm")).ok()?;
        let title = title.trim().to_owned();
        let name = std::fs::read_link(process.join("exe"))
            .ok()
            .and_then(|exe| {
                let name = exe.file_name()?.to_str()?;
                // Added when an update replaced the running program.
                Some(name.strip_suffix(" (deleted)").unwrap_or(name).to_owned())
            })
            .unwrap_or_else(|| title.clone());
        Some(Self { name, title })
    }
}

fn create_hidden_window(
    conn: &RustConnection,
    root: Window,
    window: Window,
) -> Result<(), X11Error> {
    conn.create_window(
        0,
        window,
        root,
        -1,
        -1,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?
    .check()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, error::Error};

    use super::*;

    #[test]
    fn a_panic_does_not_end_the_recording() -> Result<(), Box<dyn Error>> {
        let (captures, _) = mpsc::channel();
        let (_commands, receiver) = mpsc::channel();
        let (wake, _) = std::io::pipe()?;
        let mut worker = Worker {
            outage: Outage(Arc::default()),
            captures,
            commands: receiver,
            wake,
            limits: SizeLimits::default(),
            rules: Rules::default(),
            postponed: None,
        };
        let sessions = Cell::new(0);
        worker.keep_running(|worker| {
            sessions.set(sessions.get() + 1);
            assert!(sessions.get() > 1, "the first session panics");
            assert!(worker.outage.lock().is_some());
            Ok(())
        });
        assert_eq!(sessions.get(), 2);
        Ok(())
    }
}
