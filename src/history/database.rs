//! Opening and migrating the database.

use std::{
    fs::{DirBuilder, OpenOptions, Permissions},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::Path,
    time::Duration,
};

use rusqlite::{Connection, functions::FunctionFlags};

use super::{HistoryError, models::strip_tags, search::contains_words};
use crate::clipboard::HTML;

/// Each step upgrades the schema by one version. Released steps never change.
const MIGRATIONS: [&str; 3] = [
    "
    CREATE TABLE entries (
        id           INTEGER PRIMARY KEY AUTOINCREMENT,
        hash         BLOB    NOT NULL UNIQUE,
        kind         TEXT    NOT NULL,
        preview      TEXT    NOT NULL,
        created_at   INTEGER NOT NULL,
        last_used_at INTEGER NOT NULL,
        pinned       INTEGER NOT NULL DEFAULT 0,
        source_app   TEXT
    ) STRICT;
    CREATE INDEX entries_by_use ON entries (last_used_at DESC);
    CREATE TABLE entry_formats (
        entry_id INTEGER NOT NULL REFERENCES entries (id) ON DELETE CASCADE,
        mime     TEXT    NOT NULL,
        data     BLOB    NOT NULL,
        PRIMARY KEY (entry_id, mime)
    ) STRICT;
",
    // Images live in files; `data` is then empty.
    "ALTER TABLE entry_formats ADD COLUMN file TEXT;",
    // `chars` is the length of the plain text. Entries with a `trash` number
    // were deleted but can still be brought back.
    "ALTER TABLE entries ADD COLUMN chars INTEGER;
     ALTER TABLE entries ADD COLUMN trash INTEGER;
     UPDATE entries SET chars = (
         SELECT length(CAST(data AS TEXT)) FROM entry_formats
         WHERE entry_id = entries.id AND mime = 'text/plain;charset=utf-8');",
];

/// Opens the database, readable only by the current user.
pub(super) fn open(path: &Path) -> Result<Connection, HistoryError> {
    if let Some(dir) = path.parent()
        && !dir.as_os_str().is_empty()
    {
        DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    }
    // SQLite gives its journal the permissions of this file.
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(path)?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    drop(file);
    prepare(Connection::open(path)?)
}

pub(super) fn prepare(mut conn: Connection) -> Result<Connection, HistoryError> {
    conn.busy_timeout(Duration::from_secs(3))?;
    // secure_delete overwrites deleted clipboard content instead of leaving it
    // in free pages.
    conn.execute_batch(
        "PRAGMA journal_mode = TRUNCATE; PRAGMA foreign_keys = ON; PRAGMA secure_delete = ON;",
    )?;
    // SQLite's own LIKE only ignores case for ASCII letters.
    conn.create_scalar_function(
        "contains_words",
        3,
        FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
        |ctx| {
            let data = ctx.get_raw(0).as_bytes()?;
            let mime = ctx.get_raw(1).as_str()?;
            let words = ctx.get_raw(2).as_str()?;
            let text = String::from_utf8_lossy(data);
            Ok(if mime == HTML {
                contains_words(&strip_tags(&text), words)
            } else {
                contains_words(&text, words)
            })
        },
    )?;
    check(&conn)?;
    migrate(&mut conn)?;
    Ok(conn)
}

/// Finds damage that would otherwise show only when a certain entry is read or
/// written. Takes a few milliseconds for a normal history.
fn check(conn: &Connection) -> Result<(), HistoryError> {
    let result: String = conn.query_row("PRAGMA quick_check(1)", [], |r| r.get(0))?;
    if result == "ok" {
        Ok(())
    } else {
        Err(HistoryError::Damaged(result))
    }
}

fn migrate(conn: &mut Connection) -> Result<(), HistoryError> {
    let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
    let done = usize::try_from(version).map_err(|_| HistoryError::NewerSchema(version))?;
    let steps = MIGRATIONS
        .get(done..)
        .ok_or(HistoryError::NewerSchema(version))?;
    if steps.is_empty() {
        return Ok(());
    }
    let tx = conn.transaction()?;
    for step in steps {
        tx.execute_batch(step)?;
    }
    tx.execute_batch(&format!("PRAGMA user_version = {}", MIGRATIONS.len()))?;
    tx.commit()?;
    Ok(())
}
