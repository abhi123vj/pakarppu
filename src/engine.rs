//! Connects the clipboard to the history.

use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc::Receiver},
    thread,
};

use tracing::{error, warn};

use crate::{
    clipboard::{Capture, ClipboardBackend, ClipboardError, Rules, TEXT, TooLarge, is_image},
    history,
    history::{Entry, Filter, HistoryError, NewEntry, Picture, Repository, Retention},
};

#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error(transparent)]
    Clipboard(#[from] ClipboardError),
    #[error(transparent)]
    History(#[from] HistoryError),
    #[error("could not start the history thread: {0}")]
    Start(#[from] std::io::Error),
}

/// The longest text that can be edited, in bytes.
const MAX_EDITED: usize = 1024 * 1024;

/// What happened to a copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Stored,
    /// It is not in the history because of an error.
    Failed,
    /// It was a picture above the size limit and is not in the history.
    TooLarge,
}

/// Except for `set_rules` and `is_connected`, all methods touch the disk or
/// wait for the clipboard, so call them away from a UI thread.
pub struct Engine {
    repository: Arc<Mutex<Repository>>,
    retention: Arc<Mutex<Retention>>,
    backend: Box<dyn ClipboardBackend>,
}

impl Engine {
    /// Stores everything arriving on `captures`. The storage thread ends when
    /// the backend stops sending. `on_change` runs on that thread after each
    /// new copy.
    pub fn start(
        mut repository: Repository,
        backend: Box<dyn ClipboardBackend>,
        captures: Receiver<Result<Capture, TooLarge>>,
        retention: Retention,
        on_change: impl Fn(Change) + Send + 'static,
    ) -> Result<Self, EngineError> {
        if let Err(error) = repository.prune(retention) {
            warn!(%error, "could not apply the limits of the history");
        }
        let repository = Arc::new(Mutex::new(repository));
        let store = Arc::clone(&repository);
        let retention = Arc::new(Mutex::new(retention));
        let limits = Arc::clone(&retention);
        thread::Builder::new()
            .name("history".into())
            .spawn(move || {
                for capture in captures {
                    let Ok(capture) = capture else {
                        on_change(Change::TooLarge);
                        continue;
                    };
                    // Image decoders get untrusted data. A panic in one must
                    // not end the recording of everything after it.
                    let stored =
                        catch_unwind(AssertUnwindSafe(|| store_capture(&store, capture, &limits)));
                    match stored {
                        Ok(Ok(true)) => on_change(Change::Stored),
                        Ok(Ok(false)) => {}
                        Ok(Err(error)) => {
                            error!(%error, "could not store a copy");
                            on_change(Change::Failed);
                        }
                        Err(_) => {
                            error!("storing a copy panicked");
                            on_change(Change::Failed);
                        }
                    }
                }
            })?;
        Ok(Self {
            repository,
            retention,
            backend,
        })
    }

    pub fn list(
        &self,
        search: &str,
        filter: Filter,
        limit: usize,
    ) -> Result<Vec<Entry>, EngineError> {
        Ok(lock(&self.repository).list(search, filter, limit)?)
    }

    /// Puts an entry back on the clipboard and moves it to the top. It gets
    /// all its formats, or only the text if there is any and `plain` is set.
    pub fn restore(&self, id: i64, plain: bool) -> Result<(), EngineError> {
        let mut formats = lock(&self.repository).formats(id)?;
        if plain && formats.iter().any(|f| f.mime == TEXT) {
            formats.retain(|f| f.mime == TEXT);
        }
        self.backend.set_contents(formats)?;
        // The content is on the clipboard, so only the order is wrong now.
        if let Err(error) = lock(&self.repository).mark_used(id) {
            warn!(%error, "could not move an entry to the top");
        }
        Ok(())
    }

    /// The whole text of an entry, or `None` if it cannot be edited.
    pub fn text(&self, id: i64) -> Result<Option<String>, EngineError> {
        let formats = lock(&self.repository).formats(id)?;
        let text = formats.into_iter().find(|f| f.mime == TEXT);
        Ok(text
            .filter(|f| f.data.len() <= MAX_EDITED)
            .and_then(|f| String::from_utf8(f.data).ok())
            // GTK cannot show these.
            .filter(|text| !text.contains('\0')))
    }

    /// Saves an edited text and puts it on the clipboard.
    pub fn replace_text(&self, id: i64, text: &str) -> Result<(), EngineError> {
        let id = lock(&self.repository).replace_text(id, text)?;
        self.restore(id, true)
    }

    /// Decodes the original image of an entry, reduced to `longest` pixels.
    pub fn picture(&self, id: i64, longest: u32) -> Result<Picture, EngineError> {
        let formats = lock(&self.repository).formats(id)?;
        let image = formats.iter().find(|f| is_image(&f.mime));
        let picture = image.and_then(|f| history::picture(&f.data, longest));
        Ok(picture.ok_or(HistoryError::Picture)?)
    }

    pub fn set_pinned(&self, ids: &[i64], pinned: bool) -> Result<(), EngineError> {
        Ok(lock(&self.repository).set_pinned(ids, pinned)?)
    }

    /// Hides entries until `undo_trash` or `empty_trash` with the returned
    /// number, which is `None` when they were hidden already.
    pub fn trash(&self, ids: &[i64]) -> Result<Option<i64>, EngineError> {
        Ok(lock(&self.repository).trash(ids)?)
    }

    pub fn undo_trash(&self, trash: i64) -> Result<(), EngineError> {
        Ok(lock(&self.repository).undo_trash(trash)?)
    }

    pub fn empty_trash(&self, trash: Option<i64>) -> Result<(), EngineError> {
        Ok(lock(&self.repository).empty_trash(trash)?)
    }

    pub fn delete(&self, id: i64) -> Result<(), EngineError> {
        Ok(lock(&self.repository).delete(id)?)
    }

    pub fn clear(&self, keep_pinned: bool) -> Result<usize, EngineError> {
        Ok(lock(&self.repository).clear(keep_pinned)?)
    }

    /// Changes the limits and applies them to the existing history.
    pub fn set_retention(&self, retention: Retention) -> Result<(), EngineError> {
        *lock(&self.retention) = retention;
        self.prune()
    }

    /// Deletes what became too old since the last copy.
    pub fn prune(&self) -> Result<(), EngineError> {
        let retention = *lock(&self.retention);
        lock(&self.repository).prune(retention)?;
        Ok(())
    }

    /// False when copies cannot be recorded for lack of a clipboard
    /// connection. Does not block.
    pub fn is_connected(&self) -> bool {
        self.backend.is_connected()
    }

    pub fn set_rules(&self, rules: Rules) -> Result<(), EngineError> {
        Ok(self.backend.set_rules(rules)?)
    }
}

/// Stands for content that makes a decoder panic.
#[cfg(test)]
const PANIC: &str = "panic";

/// Returns whether the history changed. Images are decoded without holding the
/// lock, so the popup can read the history meanwhile.
fn store_capture(
    repository: &Mutex<Repository>,
    capture: Capture,
    retention: &Mutex<Retention>,
) -> Result<bool, HistoryError> {
    #[cfg(test)]
    assert!(capture.formats[0].data != PANIC.as_bytes());
    let Some(mut entry) = NewEntry::new(capture) else {
        return Ok(false);
    };
    let known = lock(repository).refresh(&entry)?.is_some();
    if !known {
        if !entry.load_image() {
            return Ok(false);
        }
        lock(repository).insert(&entry)?;
    }
    let retention = *lock(retention);
    // The copy is stored, so this must not be reported as a lost copy.
    if let Err(error) = lock(repository).prune(retention) {
        warn!(%error, "could not apply the limits of the history");
    }
    Ok(true)
}

/// Every repository change is a transaction, so a panic elsewhere cannot leave
/// it half done and a poisoned lock is safe to use.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::{error::Error, sync::mpsc, time::Duration};

    use super::*;
    use crate::clipboard::{Format, HTML, TEXT};

    #[derive(Clone, Default)]
    struct FakeClipboard(Arc<Mutex<Vec<Format>>>);

    impl ClipboardBackend for FakeClipboard {
        fn set_contents(&self, formats: Vec<Format>) -> Result<(), ClipboardError> {
            *self.0.lock().unwrap_or_else(PoisonError::into_inner) = formats;
            Ok(())
        }
        fn set_rules(&self, _: Rules) -> Result<(), ClipboardError> {
            Ok(())
        }
        fn is_connected(&self) -> bool {
            true
        }
    }

    #[test]
    fn captures_are_stored_limited_and_restored_in_full() -> Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let clipboard = FakeClipboard::default();
        let (capture, captures) = mpsc::channel();
        let (changed, changes) = mpsc::channel();
        let engine = Engine::start(
            Repository::open(&dir.path().join("h.db"))?,
            Box::new(clipboard.clone()),
            captures,
            Retention {
                max_entries: 2,
                max_age: None,
            },
            move |change| {
                let _ = changed.send(change);
            },
        )?;
        let rich = vec![Format::new(HTML, "<i>2</i>"), Format::new(TEXT, "2")];
        for formats in [
            vec![Format::new(TEXT, "1")],
            rich.clone(),
            vec![Format::new(TEXT, "3")],
        ] {
            capture.send(Ok(Capture {
                formats,
                source_app: None,
            }))?;
            changes.recv_timeout(Duration::from_secs(5))?;
        }
        let entries = engine.list("", Filter::All, 10)?;
        assert_eq!(entries.len(), 2);

        engine.restore(entries[1].id, false)?;
        let mut restored = clipboard
            .0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        restored.sort_by(|a, b| a.mime.cmp(&b.mime));
        assert_eq!(restored, rich);
        assert_eq!(engine.list("", Filter::All, 10)?[0].preview, "2");
        engine.restore(entries[1].id, true)?;
        assert_eq!(*lock(&clipboard.0), [Format::new(TEXT, "2")]);

        engine.set_retention(Retention {
            max_entries: 1,
            max_age: None,
        })?;
        assert_eq!(engine.list("", Filter::All, 10)?.len(), 1);
        Ok(())
    }

    #[test]
    fn a_picture_that_was_left_out_is_reported() -> Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let (capture, captures) = mpsc::channel();
        let (changed, changes) = mpsc::channel();
        let engine = Engine::start(
            Repository::open(&dir.path().join("h.db"))?,
            Box::new(FakeClipboard::default()),
            captures,
            Retention::default(),
            move |change| {
                let _ = changed.send(change);
            },
        )?;
        capture.send(Err(TooLarge))?;
        let change = changes.recv_timeout(Duration::from_secs(5))?;
        assert_eq!(change, Change::TooLarge);
        assert!(engine.list("", Filter::All, 10)?.is_empty());
        Ok(())
    }

    #[test]
    fn only_text_that_can_be_shown_is_edited() -> Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let mut repository = Repository::open(&dir.path().join("h.db"))?;
        let mut add = |text: &str| {
            repository.add(Capture {
                formats: vec![Format::new(TEXT, text)],
                source_app: None,
            })
        };
        let plain = add("plain")?.ok_or("not stored")?;
        let binary = add("before\0after")?.ok_or("not stored")?;
        let engine = Engine::start(
            repository,
            Box::new(FakeClipboard::default()),
            mpsc::channel().1,
            Retention::default(),
            |_| {},
        )?;
        assert_eq!(engine.text(plain)?.as_deref(), Some("plain"));
        assert_eq!(engine.text(binary)?, None);
        Ok(())
    }

    #[test]
    fn recording_goes_on_after_a_failure_and_reports_it() -> Result<(), Box<dyn Error>> {
        let dir = tempfile::tempdir()?;
        let (capture, captures) = mpsc::channel();
        let (changed, changes) = mpsc::channel();
        let engine = Engine::start(
            Repository::open(&dir.path().join("h.db"))?,
            Box::new(FakeClipboard::default()),
            captures,
            Retention::default(),
            move |change| {
                let _ = changed.send(change);
            },
        )?;
        for text in [PANIC, "after"] {
            capture.send(Ok(Capture {
                formats: vec![Format::new(TEXT, text)],
                source_app: None,
            }))?;
        }
        let next = || changes.recv_timeout(Duration::from_secs(5));
        assert_eq!(next()?, Change::Failed);
        assert_eq!(next()?, Change::Stored);
        assert_eq!(engine.list("", Filter::All, 10)?.len(), 1);
        Ok(())
    }
}
