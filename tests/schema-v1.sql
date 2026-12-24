-- A database as version 1 of the schema left it.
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
INSERT INTO entries (hash, kind, preview, created_at, last_used_at, pinned)
VALUES (x'01', 'text', 'old pinned', 1, 1, 1), (x'02', 'text', 'old recent', 2, 2, 0);
INSERT INTO entry_formats (entry_id, mime, data)
VALUES (1, 'text/plain;charset=utf-8', CAST('old pinned' AS BLOB)),
       (2, 'text/plain;charset=utf-8', CAST('old recent' AS BLOB));
PRAGMA user_version = 1;
