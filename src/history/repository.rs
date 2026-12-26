use std::{
    collections::HashSet,
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, Row, params, types::Type};
use tracing::warn;

use super::{
    Entry, EntryKind, Filter, HistoryError, ImageInfo, Query,
    content::classify,
    database,
    images::{ImageStore, Thumbnail, thumbnail},
    models::{PREVIEW_CHARS, Summary, describe_image, image_size, summarize},
    search::Rank,
};
use crate::clipboard::{Capture, Format, HTML, TEXT, is_image};

const COLUMNS: &str = "id, kind, preview, created_at, last_used_at, pinned, source_app,
    (SELECT file FROM entry_formats WHERE entry_id = entries.id AND file IS NOT NULL),
    chars";

/// How much unpinned history is kept. Pinned entries are never removed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Retention {
    pub max_entries: u32,
    pub max_age: Option<Duration>,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            max_entries: 200,
            max_age: None,
        }
    }
}

pub struct Repository {
    conn: Connection,
    images: ImageStore,
    /// The number given to the last deletion that can be undone.
    last_trash: i64,
}

/// A capture that is ready to be stored. Preparing it is the slow part and
/// needs no access to the repository.
pub struct NewEntry {
    capture: Capture,
    summary: Summary,
    thumbnail: Option<Thumbnail>,
}

impl NewEntry {
    /// Returns `None` when there is nothing visible to keep.
    pub fn new(capture: Capture) -> Option<Self> {
        Some(Self {
            summary: summarize(&capture)?,
            capture,
            thumbnail: None,
        })
    }

    /// Decodes an image. Returns false when it is damaged or unsupported.
    pub fn load_image(&mut self) -> bool {
        if self.summary.kind != EntryKind::Image || self.thumbnail.is_some() {
            return true;
        }
        self.thumbnail = self
            .capture
            .formats
            .iter()
            .find(|f| is_image(&f.mime))
            .and_then(|f| thumbnail(&f.data));
        if let Some(thumbnail) = &self.thumbnail {
            self.summary.preview = describe_image(thumbnail);
        }
        self.thumbnail.is_some()
    }
}

impl Repository {
    /// Opens the database at `path`. Images are kept in a directory beside it.
    pub fn open(path: &Path) -> Result<Self, HistoryError> {
        let conn = database::open(path)?;
        // Nobody can undo deletions from before a restart.
        conn.execute("DELETE FROM entries WHERE trash IS NOT NULL", [])?;
        let repository = Self {
            conn,
            images: ImageStore::open(path.with_file_name("images"))?,
            last_trash: 0,
        };
        repository.tidy_images()?;
        Ok(repository)
    }

    /// Stores a capture at the top of the history and returns its id, or
    /// `None` when it has no visible content.
    pub fn add(&mut self, capture: Capture) -> Result<Option<i64>, HistoryError> {
        let Some(mut entry) = NewEntry::new(capture) else {
            return Ok(None);
        };
        if let Some(id) = self.refresh(&entry)? {
            return Ok(Some(id));
        }
        if !entry.load_image() {
            return Ok(None);
        }
        self.insert(&entry).map(Some)
    }

    /// Moves the entry with the same content to the top and returns its id, or
    /// `None` if there is none. A copy with formatting replaces the old one.
    pub fn refresh(&mut self, entry: &NewEntry) -> Result<Option<i64>, HistoryError> {
        // An image whose files were lost or cut short has to be stored again.
        let name = ImageStore::name(&entry.summary.hash);
        let image = entry.capture.formats.iter().find(|f| is_image(&f.mime));
        if entry.summary.kind == EntryKind::Image
            && !image.is_some_and(|f| self.images.is_complete(&name, f.data.len()))
        {
            return Ok(None);
        }
        let tx = self.conn.transaction()?;
        let now = next_timestamp(&tx)?;
        let id = tx
            .query_row(
                "UPDATE entries SET last_used_at = ?2, source_app = coalesce(?3, source_app),
                     pinned = pinned AND trash IS NULL, trash = NULL
                 WHERE hash = ?1 RETURNING id",
                params![entry.summary.hash, now, entry.capture.source_app],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(id) = id {
            insert_formats(&tx, id, &entry.capture.formats)?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Stores an entry that `refresh` did not find.
    pub fn insert(&mut self, entry: &NewEntry) -> Result<i64, HistoryError> {
        let NewEntry {
            capture, summary, ..
        } = entry;
        let mut image = None;
        if let Some(thumbnail) = &entry.thumbnail
            && let Some(format) = capture.formats.iter().find(|f| is_image(&f.mime))
        {
            let file = self.images.write(&summary.hash, &format.data, thumbnail)?;
            image = Some((format, file));
        }
        let tx = self.conn.transaction()?;
        let now = next_timestamp(&tx)?;
        let id = tx.query_row(
            "INSERT INTO entries (hash, kind, preview, created_at, last_used_at, source_app, chars)
             VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)
             ON CONFLICT (hash) DO UPDATE SET last_used_at = excluded.last_used_at,
                 pinned = pinned AND trash IS NULL, trash = NULL
             RETURNING id",
            params![
                summary.hash,
                summary.kind.as_str(),
                summary.preview,
                now,
                capture.source_app,
                summary.chars
            ],
            |r| r.get(0),
        )?;
        insert_formats(&tx, id, &capture.formats)?;
        if let Some((format, file)) = image {
            tx.execute(
                "INSERT OR REPLACE INTO entry_formats (entry_id, mime, data, file)
                 VALUES (?1, ?2, x'', ?3)",
                params![id, format.mime, file],
            )?;
        }
        tx.commit()?;
        Ok(id)
    }

    /// Entries for display: pinned first, then most recently used. A search
    /// covers the full text and lists the best matches first.
    pub fn list(
        &self,
        search: &str,
        filter: Filter,
        limit: usize,
    ) -> Result<Vec<Entry>, HistoryError> {
        let query = Query::new(search);
        // Shorter texts are in the preview as a whole. The length of HTML without
        // text is unknown for older entries. HTML is only searched when there is
        // no text, which has the greater name of the two.
        let mut statement = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS}, ?1 <> '' AND kind <> 'image'
                 AND coalesce(chars > ?3, TRUE) AND EXISTS (
                 SELECT 1 FROM entry_formats
                 WHERE entry_id = entries.id AND mime = (
                     SELECT max(mime) FROM entry_formats
                     WHERE entry_id = entries.id AND mime IN (?2, ?4))
                 AND contains_words(data, mime, ?1))
             FROM entries WHERE trash IS NULL
             ORDER BY pinned DESC, last_used_at DESC"
        ))?;
        let mut rows =
            statement.query(params![query.phrase(), TEXT, PREVIEW_CHARS as i64, HTML])?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let entry = self.entry_from_row(row)?;
            if !filter.accepts(entry.content) {
                continue;
            }
            if query.is_empty() {
                found.push((Rank::Phrase, entry));
                if found.len() == limit {
                    break;
                }
                continue;
            }
            let in_full_text = row.get::<_, bool>(9)?.then_some(Rank::Words);
            let by_name = entry.source_app.as_ref().and_then(|app| query.rank(app));
            let ranks = [query.rank(&entry.preview), in_full_text, by_name];
            if let Some(rank) = ranks.into_iter().flatten().min() {
                found.push((rank, entry));
            }
        }
        found.sort_by_key(|(rank, _)| *rank);
        found.truncate(limit);
        Ok(found.into_iter().map(|(_, entry)| entry).collect())
    }

    /// The stored content of an entry in every captured format.
    pub fn formats(&self, id: i64) -> Result<Vec<Format>, HistoryError> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT mime, data, file FROM entry_formats WHERE entry_id = ?1")?;
        let rows = statement
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<Vec<(String, Vec<u8>, Option<String>)>, _>>()?;
        let mut formats = Vec::with_capacity(rows.len());
        for (mime, data, file) in rows {
            let data = match file {
                Some(file) => self.images.read(&file)?,
                None => data,
            };
            formats.push(Format { mime, data });
        }
        if formats.is_empty() {
            return Err(HistoryError::NotFound(id));
        }
        Ok(formats)
    }

    /// Moves an entry to the top.
    pub fn mark_used(&mut self, id: i64) -> Result<(), HistoryError> {
        let now = next_timestamp(&self.conn)?;
        let changed = self.conn.execute(
            "UPDATE entries SET last_used_at = ?2 WHERE id = ?1",
            [id, now],
        )?;
        found(id, changed)
    }

    pub fn set_pinned(&mut self, ids: &[i64], pinned: bool) -> Result<(), HistoryError> {
        let tx = self.conn.transaction()?;
        for id in ids {
            tx.execute(
                "UPDATE entries SET pinned = ?2 WHERE id = ?1",
                params![id, pinned],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Hides entries. The returned number is for `undo_trash` and
    /// `empty_trash`. It is `None` when all of them were hidden already. What
    /// is left after a restart is deleted.
    pub fn trash(&mut self, ids: &[i64]) -> Result<Option<i64>, HistoryError> {
        self.last_trash += 1;
        let tx = self.conn.transaction()?;
        let mut hidden = 0;
        for id in ids {
            hidden += tx.execute(
                "UPDATE entries SET trash = ?2 WHERE id = ?1 AND trash IS NULL",
                [*id, self.last_trash],
            )?;
        }
        tx.commit()?;
        Ok((hidden > 0).then_some(self.last_trash))
    }

    pub fn undo_trash(&mut self, trash: i64) -> Result<(), HistoryError> {
        self.conn
            .execute("UPDATE entries SET trash = NULL WHERE trash = ?1", [trash])?;
        Ok(())
    }

    /// Deletes hidden entries for good, or all of them for `None`.
    pub fn empty_trash(&mut self, trash: Option<i64>) -> Result<(), HistoryError> {
        let removed = self.conn.execute(
            "DELETE FROM entries WHERE trash IS NOT NULL AND trash = coalesce(?1, trash)",
            [trash],
        )?;
        if removed > 0 {
            self.remove_unused_images()?;
        }
        Ok(())
    }

    /// Replaces the content of an entry with plain text and moves it to the
    /// top. An entry that already has this text takes its place. If the entry
    /// was removed meanwhile, the text becomes a new one. Returns its id.
    pub fn replace_text(&mut self, id: i64, text: &str) -> Result<i64, HistoryError> {
        let format = Format::new(TEXT, text);
        let entry = NewEntry::new(Capture {
            formats: vec![format.clone()],
            source_app: None,
        });
        let NewEntry {
            capture, summary, ..
        } = entry.ok_or(HistoryError::NoText)?;
        let tx = self.conn.transaction()?;
        let now = next_timestamp(&tx)?;
        let pinned: Option<bool> = tx
            .query_row("SELECT pinned FROM entries WHERE id = ?1", [id], |r| {
                r.get(0)
            })
            .optional()?;
        let Some(pinned) = pinned else {
            drop(tx);
            return self.add(capture)?.ok_or(HistoryError::NoText);
        };
        let same = tx.query_row(
            "DELETE FROM entries WHERE hash = ?1 AND id <> ?2 RETURNING pinned AND trash IS NULL",
            params![summary.hash, id],
            |r| r.get::<_, bool>(0),
        );
        let pinned = pinned || same.optional()?.unwrap_or(false);
        tx.execute(
            "UPDATE entries SET hash = ?2, kind = ?3, preview = ?4, chars = ?5,
                 last_used_at = ?6, pinned = ?7, trash = NULL
             WHERE id = ?1",
            params![
                id,
                summary.hash,
                summary.kind.as_str(),
                summary.preview,
                summary.chars,
                now,
                pinned
            ],
        )?;
        tx.execute("DELETE FROM entry_formats WHERE entry_id = ?1", [id])?;
        insert_formats(&tx, id, &[format])?;
        tx.commit()?;
        Ok(id)
    }

    pub fn delete(&mut self, id: i64) -> Result<(), HistoryError> {
        let changed = self
            .conn
            .execute("DELETE FROM entries WHERE id = ?1", [id])?;
        found(id, changed)?;
        self.remove_unused_images()
    }

    /// Removes all entries, or all but the pinned ones. Returns the count.
    pub fn clear(&mut self, keep_pinned: bool) -> Result<usize, HistoryError> {
        let removed = self.conn.execute(
            "DELETE FROM entries WHERE trash IS NOT NULL OR NOT (?1 AND pinned)",
            [keep_pinned],
        )?;
        self.remove_unused_images()?;
        Ok(removed)
    }

    /// Applies the retention limits. Returns the number of removed entries.
    pub fn prune(&mut self, retention: Retention) -> Result<usize, HistoryError> {
        let oldest = retention.max_age.map_or(i64::MIN, |age| {
            now_millis().saturating_sub(i64::try_from(age.as_millis()).unwrap_or(i64::MAX))
        });
        let removed = self.conn.execute(
            "DELETE FROM entries WHERE NOT pinned AND trash IS NULL
             AND (last_used_at < ?1 OR id NOT IN (
                 SELECT id FROM entries WHERE NOT pinned AND trash IS NULL
                 ORDER BY last_used_at DESC LIMIT ?2))",
            params![oldest, retention.max_entries],
        )?;
        if removed > 0 {
            self.tidy_images()?;
        }
        Ok(removed)
    }

    /// Like `remove_unused_images`, but only logs files that cannot be deleted.
    /// They must not prevent the start or the recording. When the user deletes
    /// something, that has to be reported instead.
    fn tidy_images(&self) -> Result<(), HistoryError> {
        match self.remove_unused_images() {
            Err(HistoryError::File(error)) => {
                warn!(%error, "unused images remain");
                Ok(())
            }
            result => result,
        }
    }

    fn remove_unused_images(&self) -> Result<(), HistoryError> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT file FROM entry_formats WHERE file IS NOT NULL")?;
        let used = statement
            .query_map([], |r| r.get(0))?
            .collect::<Result<HashSet<String>, _>>()?;
        self.images.retain(&used)
    }

    fn entry_from_row(&self, row: &Row<'_>) -> rusqlite::Result<Entry> {
        let kind: String = row.get(1)?;
        let kind = EntryKind::parse(&kind)
            .ok_or_else(|| rusqlite::Error::InvalidColumnType(1, "kind".into(), Type::Text))?;
        let preview: String = row.get(2)?;
        let file: Option<String> = row.get(7)?;
        let image = file.map(|file| {
            let (width, height) = image_size(&preview).unwrap_or_default();
            ImageInfo {
                thumbnail: self.images.thumbnail(&file),
                width,
                height,
                bytes: self.images.size(&file),
            }
        });
        Ok(Entry {
            id: row.get(0)?,
            kind,
            content: classify(kind, &preview),
            preview,
            created_at: row.get(3)?,
            last_used_at: row.get(4)?,
            pinned: row.get(5)?,
            source_app: row.get(6)?,
            chars: row.get(8)?,
            image,
        })
    }
}

/// Stores all formats but images. Formatting of an earlier copy is only kept
/// when there is no new one, since the two could contradict each other.
fn insert_formats(conn: &Connection, id: i64, formats: &[Format]) -> Result<(), HistoryError> {
    let formats = formats.iter().filter(|f| !is_image(&f.mime));
    if formats.clone().any(|f| f.mime != TEXT) {
        conn.execute(
            "DELETE FROM entry_formats WHERE entry_id = ?1 AND file IS NULL",
            [id],
        )?;
    }
    for format in formats {
        conn.execute(
            "INSERT OR REPLACE INTO entry_formats (entry_id, mime, data) VALUES (?1, ?2, ?3)",
            params![id, format.mime, format.data],
        )?;
    }
    Ok(())
}

fn found(id: i64, changed: usize) -> Result<(), HistoryError> {
    if changed == 0 {
        Err(HistoryError::NotFound(id))
    } else {
        Ok(())
    }
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_millis()).ok())
        .unwrap_or(0)
}

/// The current time, but always later than any stored entry. Order then stays
/// correct for copies in the same millisecond or after the clock moves back.
fn next_timestamp(conn: &Connection) -> Result<i64, HistoryError> {
    let latest: Option<i64> = conn
        .query_row("SELECT MAX(last_used_at) FROM entries", [], |r| r.get(0))
        .optional()?
        .flatten();
    let now = now_millis();
    Ok(latest.map_or(now, |l| now.max(l.saturating_add(1))))
}

#[cfg(test)]
mod tests {
    use std::{error::Error, fs::Permissions, os::unix::fs::PermissionsExt};

    use super::*;
    use crate::{clipboard::HTML, history::images::sample_png};

    type TestResult = Result<(), Box<dyn Error>>;

    /// Without images, no test writes to the directory.
    fn memory() -> Result<Repository, HistoryError> {
        Ok(Repository {
            conn: database::prepare(Connection::open_in_memory()?)?,
            images: ImageStore::open(std::env::temp_dir().join("pakarppu-tests"))?,
            last_trash: 0,
        })
    }

    fn picture(png: Vec<u8>) -> Capture {
        Capture {
            formats: vec![
                Format::new("image/png", png),
                Format::new(HTML, "<img src=x>"),
            ],
            source_app: Some("browser".into()),
        }
    }

    fn files(directory: &Path) -> std::io::Result<usize> {
        Ok(std::fs::read_dir(directory)?.count())
    }

    fn text(value: &str) -> Capture {
        Capture {
            formats: vec![Format::new(TEXT, value)],
            source_app: None,
        }
    }

    fn add(repo: &mut Repository, value: &str) -> Result<i64, Box<dyn Error>> {
        Ok(repo.add(text(value))?.ok_or("not stored")?)
    }

    fn previews(repo: &Repository, search: &str) -> Result<Vec<String>, HistoryError> {
        Ok(repo
            .list(search, Filter::All, 100)?
            .into_iter()
            .map(|e| e.preview)
            .collect())
    }

    #[test]
    fn newest_entries_come_first() -> TestResult {
        let mut repo = memory()?;
        for value in ["a", "b", "c"] {
            add(&mut repo, value)?;
        }
        assert_eq!(previews(&repo, "")?, ["c", "b", "a"]);
        Ok(())
    }

    #[test]
    fn duplicates_move_up_instead_of_repeating() -> TestResult {
        let mut repo = memory()?;
        let first = add(&mut repo, "a")?;
        add(&mut repo, "b")?;
        assert_eq!(add(&mut repo, "a")?, first);
        assert_eq!(previews(&repo, "")?, ["a", "b"]);
        Ok(())
    }

    #[test]
    fn a_plain_duplicate_does_not_lose_formatting() -> TestResult {
        let mut repo = memory()?;
        let rich = Capture {
            formats: vec![Format::new(TEXT, "x"), Format::new(HTML, "<b>x</b>")],
            source_app: None,
        };
        let id = repo.add(rich)?.ok_or("not stored")?;
        add(&mut repo, "x")?;
        let formats = repo.formats(id)?;
        assert_eq!(formats.len(), 2);
        assert!(formats.contains(&Format::new(HTML, "<b>x</b>")));
        Ok(())
    }

    #[test]
    fn new_formatting_replaces_all_of_the_old() -> TestResult {
        let mut repo = memory()?;
        let rich = |formats: &[(&str, &str)]| Capture {
            formats: [(TEXT, "x")]
                .iter()
                .chain(formats)
                .map(|(mime, data)| Format::new(*mime, *data))
                .collect(),
            source_app: None,
        };
        let id = repo.add(rich(&[(HTML, "<b>x</b>"), ("text/rtf", "{\\b x}")]))?;
        assert_eq!(repo.add(rich(&[(HTML, "<i>x</i>")]))?, id);
        let formats = repo.formats(id.ok_or("not stored")?)?;
        assert_eq!(formats.len(), 2);
        assert!(formats.contains(&Format::new(HTML, "<i>x</i>")));
        Ok(())
    }

    #[test]
    fn content_is_returned_unchanged() -> TestResult {
        let mut repo = memory()?;
        let value = format!("  tab\t\r\n{}\u{1F600}  ", "long ".repeat(500));
        let id = add(&mut repo, &value)?;
        assert_eq!(repo.formats(id)?, [Format::new(TEXT, value)]);
        Ok(())
    }

    #[test]
    fn pruning_keeps_pinned_and_recent_entries() -> TestResult {
        let mut repo = memory()?;
        let pinned = add(&mut repo, "pinned")?;
        repo.set_pinned(&[pinned], true)?;
        for value in ["a", "b", "c"] {
            add(&mut repo, value)?;
        }
        let limits = Retention {
            max_entries: 2,
            max_age: None,
        };
        assert_eq!(repo.prune(limits)?, 1);
        assert_eq!(previews(&repo, "")?, ["pinned", "c", "b"]);
        Ok(())
    }

    #[test]
    fn pruning_removes_expired_entries() -> TestResult {
        let mut repo = memory()?;
        let old = add(&mut repo, "old")?;
        repo.conn
            .execute("UPDATE entries SET last_used_at = 1 WHERE id = ?1", [old])?;
        add(&mut repo, "new")?;
        let limits = Retention {
            max_entries: 10,
            max_age: Some(Duration::from_secs(60)),
        };
        assert_eq!(repo.prune(limits)?, 1);
        assert_eq!(previews(&repo, "")?, ["new"]);
        Ok(())
    }

    #[test]
    fn delete_and_clear_remove_the_content_too() -> TestResult {
        let mut repo = memory()?;
        let a = add(&mut repo, "a")?;
        let b = add(&mut repo, "b")?;
        add(&mut repo, "c")?;
        repo.set_pinned(&[b], true)?;
        repo.delete(a)?;
        assert!(matches!(repo.formats(a), Err(HistoryError::NotFound(_))));
        assert!(matches!(repo.delete(a), Err(HistoryError::NotFound(_))));
        assert_eq!(repo.clear(true)?, 1);
        assert_eq!(previews(&repo, "")?, ["b"]);
        assert_eq!(repo.clear(false)?, 1);
        let left: i64 = repo
            .conn
            .query_row("SELECT COUNT(*) FROM entry_formats", [], |r| r.get(0))?;
        assert_eq!(left, 0);
        Ok(())
    }

    #[test]
    fn search_covers_full_text_and_ignores_case() -> TestResult {
        let mut repo = memory()?;
        add(&mut repo, &format!("{} ÜBERSICHT 100%", "x".repeat(1000)))?;
        add(&mut repo, "other")?;
        assert_eq!(previews(&repo, "übersicht")?.len(), 1);
        assert_eq!(previews(&repo, "100%")?.len(), 1);
        assert_eq!(previews(&repo, "%")?.len(), 1);
        assert_eq!(previews(&repo, "missing")?.len(), 0);
        Ok(())
    }

    #[test]
    fn search_covers_html_without_text() -> TestResult {
        let mut repo = memory()?;
        let html = |body: String| Capture {
            formats: vec![Format::new(HTML, body)],
            source_app: None,
        };
        let long = format!("<p class=hidden>{} needle</p>", "word ".repeat(100));
        repo.add(html(long.clone()))?;
        assert_eq!(previews(&repo, "needle")?.len(), 1);
        assert_eq!(previews(&repo, "hidden")?.len(), 0);
        // Older versions did not store the length.
        repo.conn.execute("UPDATE entries SET chars = NULL", [])?;
        assert_eq!(previews(&repo, "needle")?.len(), 1);
        // With text, that is what counts.
        let mut both = html(long);
        both.formats.push(Format::new(TEXT, "x".repeat(400)));
        repo.add(both)?;
        assert_eq!(previews(&repo, "needle")?.len(), 1);
        Ok(())
    }

    #[test]
    fn history_survives_reopening_in_a_private_file() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("data/history.db");
        let mut repo = Repository::open(&path)?;
        let id = add(&mut repo, "kept")?;
        repo.set_pinned(&[id], true)?;
        drop(repo);

        let repo = Repository::open(&path)?;
        let entries = repo.list("", Filter::All, 10)?;
        assert_eq!(entries.len(), 1);
        assert!(entries[0].pinned);
        assert_eq!(repo.formats(id)?, [Format::new(TEXT, "kept")]);
        assert_eq!(path.metadata()?.permissions().mode() & 0o777, 0o600);
        Ok(())
    }

    #[test]
    fn deleted_content_is_wiped_from_the_file() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let mut repo = Repository::open(&path)?;
        let id = add(&mut repo, "very-secret-marker")?;
        let holds_marker = || -> std::io::Result<bool> {
            let bytes = std::fs::read(&path)?;
            Ok(bytes.windows(18).any(|w| w == b"very-secret-marker"))
        };
        assert!(holds_marker()?);
        repo.delete(id)?;
        assert!(!holds_marker()?);
        Ok(())
    }

    #[test]
    fn images_are_stored_as_files_and_deleted_with_their_entry() -> TestResult {
        let dir = tempfile::tempdir()?;
        let images = dir.path().join("images");
        let mut repo = Repository::open(&dir.path().join("history.db"))?;
        let png = sample_png(800, 600);
        let id = repo.add(picture(png.clone()))?.ok_or("not stored")?;
        assert_eq!(repo.add(picture(png.clone()))?, Some(id));
        add(&mut repo, "text")?;

        let entry = repo
            .list("image 800", Filter::Images, 10)?
            .pop()
            .ok_or("not found")?;
        assert_eq!(entry.kind, EntryKind::Image);
        assert_eq!(entry.preview, "Image 800 × 600");
        assert_eq!(entry.source_app.as_deref(), Some("browser"));
        let image = entry.image.ok_or("no image")?;
        assert_eq!((image.width, image.height), (800, 600));
        assert_eq!(image.bytes, png.len() as u64);
        assert!(image.thumbnail.is_some_and(|t| t.is_file()));
        assert!(repo.formats(id)?.contains(&Format::new("image/png", png)));
        assert_eq!(files(&images)?, 2);
        for file in std::fs::read_dir(&images)? {
            assert_eq!(file?.metadata()?.permissions().mode() & 0o777, 0o600);
        }

        repo.delete(id)?;
        assert_eq!(files(&images)?, 0);
        Ok(())
    }

    #[test]
    fn a_lost_image_is_repaired_by_copying_it_again() -> TestResult {
        let dir = tempfile::tempdir()?;
        let mut repo = Repository::open(&dir.path().join("history.db"))?;
        let id = repo.add(picture(sample_png(9, 9)))?.ok_or("not stored")?;
        for file in std::fs::read_dir(dir.path().join("images"))? {
            std::fs::remove_file(file?.path())?;
        }
        assert!(repo.formats(id).is_err());
        assert_eq!(repo.add(picture(sample_png(9, 9)))?, Some(id));
        assert!(repo.formats(id).is_ok());
        Ok(())
    }

    #[test]
    fn an_image_cut_short_by_a_crash_is_repaired_by_copying_it_again() -> TestResult {
        let dir = tempfile::tempdir()?;
        let mut repo = Repository::open(&dir.path().join("history.db"))?;
        let png = sample_png(300, 300);
        let id = repo.add(picture(png.clone()))?.ok_or("not stored")?;
        let hash = NewEntry::new(picture(png.clone())).ok_or("empty")?;
        let file = dir
            .path()
            .join("images")
            .join(ImageStore::name(&hash.summary.hash));
        std::fs::write(&file, &png[..20])?;
        assert_eq!(repo.add(picture(png.clone()))?, Some(id));
        assert_eq!(std::fs::read(&file)?, png);
        assert_eq!(files(&dir.path().join("images"))?, 2);
        Ok(())
    }

    #[test]
    fn an_image_too_large_to_decode_is_kept_without_a_thumbnail() -> TestResult {
        let dir = tempfile::tempdir()?;
        let mut repo = Repository::open(&dir.path().join("history.db"))?;
        let mut png = std::io::Cursor::new(Vec::new());
        image::GrayImage::new(13_000, 13_000).write_to(&mut png, image::ImageFormat::Png)?;
        let png = png.into_inner();
        let id = repo.add(picture(png.clone()))?.ok_or("not stored")?;
        assert_eq!(repo.add(picture(png.clone()))?, Some(id));
        let entry = repo.list("", Filter::All, 10)?.pop().ok_or("not listed")?;
        let image = entry.image.ok_or("no image")?;
        assert_eq!((image.width, image.height), (13_000, 13_000));
        assert_eq!(image.thumbnail, None);
        assert!(repo.formats(id)?.contains(&Format::new("image/png", png)));
        Ok(())
    }

    #[test]
    fn a_folder_among_the_images_is_left_alone() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        std::fs::create_dir_all(dir.path().join("images/mine"))?;
        drop(Repository::open(&path)?);
        assert!(dir.path().join("images/mine").is_dir());
        Ok(())
    }

    #[test]
    fn trash_can_be_undone_until_it_is_emptied() -> TestResult {
        let mut repo = memory()?;
        let a = add(&mut repo, "a")?;
        let b = add(&mut repo, "b")?;
        add(&mut repo, "c")?;
        let first = repo.trash(&[a, b])?.ok_or("nothing hidden")?;
        // A second Delete before the list is updated must not end the undo.
        assert_eq!(repo.trash(&[a])?, None);
        assert_eq!(previews(&repo, "")?, ["c"]);
        repo.undo_trash(first)?;
        assert_eq!(previews(&repo, "")?, ["c", "b", "a"]);

        let second = repo.trash(&[a])?;
        repo.trash(&[b])?;
        repo.empty_trash(second)?;
        repo.undo_trash(second.ok_or("nothing hidden")?)?;
        assert!(repo.formats(a).is_err());
        // Copying a deleted item again brings it back.
        assert_eq!(add(&mut repo, "b")?, b);
        assert_eq!(previews(&repo, "")?, ["b", "c"]);
        Ok(())
    }

    #[test]
    fn a_restart_empties_the_trash() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let mut repo = Repository::open(&path)?;
        let id = repo.add(picture(sample_png(9, 9)))?.ok_or("not stored")?;
        repo.trash(&[id])?;
        assert_eq!(files(&dir.path().join("images"))?, 2);
        drop(repo);
        let mut repo = Repository::open(&path)?;
        assert_eq!(files(&dir.path().join("images"))?, 0);
        repo.undo_trash(1)?;
        assert!(previews(&repo, "")?.is_empty());
        Ok(())
    }

    #[test]
    fn edited_text_replaces_all_formats() -> TestResult {
        let mut repo = memory()?;
        let rich = Capture {
            formats: vec![Format::new(TEXT, "x"), Format::new(HTML, "<b>x</b>")],
            source_app: None,
        };
        let id = repo.add(rich)?.ok_or("not stored")?;
        let other = add(&mut repo, "y")?;
        repo.set_pinned(&[other], true)?;
        assert!(matches!(
            repo.replace_text(id, " \n"),
            Err(HistoryError::NoText)
        ));
        assert_eq!(repo.formats(id)?.len(), 2);
        repo.replace_text(id, "z")?;
        assert_eq!(repo.formats(id)?, [Format::new(TEXT, "z")]);
        // Editing into the text of another entry leaves only one of them.
        repo.replace_text(id, "y")?;
        let entries = repo.list("", Filter::All, 10)?;
        assert_eq!(entries.len(), 1);
        assert!(entries[0].pinned);
        Ok(())
    }

    #[test]
    fn edited_text_of_a_removed_entry_becomes_a_new_one() -> TestResult {
        let mut repo = memory()?;
        let id = add(&mut repo, "x")?;
        repo.delete(id)?;
        let new = repo.replace_text(id, "edited")?;
        assert_eq!(repo.formats(new)?, [Format::new(TEXT, "edited")]);
        assert_eq!(previews(&repo, "")?, ["edited"]);
        Ok(())
    }

    #[test]
    fn searches_rank_and_filter() -> TestResult {
        let mut repo = memory()?;
        add(&mut repo, "ubuntu-clipboard")?;
        add(&mut repo, "a ubclip note")?;
        add(&mut repo, "https://ubclip.org")?;
        assert_eq!(
            previews(&repo, "ubclip")?,
            ["https://ubclip.org", "a ubclip note", "ubuntu-clipboard"]
        );
        let links = repo.list("ubclip", Filter::Links, 10)?;
        assert_eq!(links.len(), 1);
        assert_eq!(links[0].chars, Some(18));
        Ok(())
    }

    #[test]
    fn unreadable_images_are_not_stored() -> TestResult {
        let dir = tempfile::tempdir()?;
        let mut repo = Repository::open(&dir.path().join("history.db"))?;
        assert_eq!(repo.add(picture(b"broken".to_vec()))?, None);
        assert!(repo.list("", Filter::All, 10)?.is_empty());
        Ok(())
    }

    #[test]
    fn pruned_and_abandoned_image_files_are_removed() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let images = dir.path().join("images");
        let mut repo = Repository::open(&path)?;
        repo.add(picture(sample_png(10, 10)))?;
        add(&mut repo, "newer")?;
        repo.prune(Retention {
            max_entries: 1,
            max_age: None,
        })?;
        assert_eq!(files(&images)?, 0);
        drop(repo);
        std::fs::write(images.join("left-by-a-crash"), "x")?;
        Repository::open(&path)?;
        assert_eq!(files(&images)?, 0);
        Ok(())
    }

    #[test]
    fn an_image_file_that_cannot_be_deleted_is_only_reported_to_the_user() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let images = dir.path().join("images");
        let mut repo = Repository::open(&path)?;
        repo.add(picture(sample_png(10, 10)))?;
        std::fs::write(images.join("left-by-a-crash"), "x")?;
        let mode = |mode| std::fs::set_permissions(&images, Permissions::from_mode(mode));
        mode(0o500)?;
        if std::fs::remove_file(images.join("left-by-a-crash")).is_ok() {
            // Permissions do not apply to root.
            return Ok(());
        }
        drop(repo);
        let mut repo = Repository::open(&path)?;
        add(&mut repo, "newer")?;
        let removed = repo.prune(Retention {
            max_entries: 1,
            max_age: None,
        })?;
        assert_eq!(removed, 1);
        let cleared = repo.clear(false);
        mode(0o700)?;
        assert!(matches!(cleared, Err(HistoryError::File(_))));
        repo.clear(false)?;
        assert_eq!(files(&images)?, 0);
        Ok(())
    }

    #[test]
    fn a_database_from_before_images_keeps_its_entries() -> TestResult {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("history.db");
        let old = Connection::open(&path)?;
        old.execute_batch(include_str!("../../tests/schema-v1.sql"))?;
        drop(old);
        let mut repo = Repository::open(&path)?;
        let entries = repo.list("", Filter::All, 10)?;
        assert_eq!(entries.len(), 2);
        assert!(entries[0].pinned);
        assert_eq!(entries[0].chars, Some(10));
        assert_eq!(
            repo.formats(entries[0].id)?,
            [Format::new(TEXT, "old pinned")]
        );
        repo.add(picture(sample_png(4, 4)))?;
        assert_eq!(repo.list("", Filter::All, 10)?.len(), 3);
        Ok(())
    }

    #[test]
    fn a_newer_schema_is_refused() -> TestResult {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch("PRAGMA user_version = 99")?;
        assert!(matches!(
            database::prepare(conn),
            Err(HistoryError::NewerSchema(99))
        ));
        Ok(())
    }
}
