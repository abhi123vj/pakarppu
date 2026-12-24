# Phase 2: clipboard engine

Built and tested in the isolated GNOME Shell 50.1 session. Not yet run on the live desktop.

## What it does

- Watches the clipboard through Xwayland and sleeps while nothing happens.
- Stores plain text, HTML, RTF and copied files with their original formats, in SQLite.
- Treats the same text as one entry. A repeated copy moves it to the top and never drops formatting.
- Restores an entry with all its formats, including large ones.
- Pins, deletes, clears, searches the full text, and limits history by count (200 by default) and age.
- Skips copies marked by password managers without reading them. Reads nothing while paused.
- Reconnects if Xwayland restarts.

## Decisions worth knowing

- Any single format over the size limit (16 MB in the test console) is skipped.
- Copied pictures were ignored in this phase; see phase5-settings.md for how they are stored now. A browser picture offers HTML too, but
  storing only that would misrepresent the item.
- Content copied before the engine starts is not captured.
- After an Xwayland restart, GNOME, not this engine, holds the last restored item.
- If two copies happen within a few milliseconds, only the newer one may be stored.
- Deleted content is overwritten in the database file, which has mode 0600. It is not encrypted.

## Layout

| Path | Role |
|---|---|
| `src/clipboard/` | `ClipboardBackend` trait, format selection, X11 backend |
| `src/history/` | Schema and migrations, repository, retention |
| `src/engine.rs` | Connects the two; the interface the UI will use |
| `examples/engine_console.rs` | Test program driven from standard input |
| `spikes/harness/engine.py` | End-to-end test |

## Validation

    cargo fmt --check
    cargo check --all-targets
    cargo clippy --all-targets
    cargo test
    cargo build --examples && spikes/harness/run.sh engine.py

## Not done yet

Images, a settings file, and everything in Phases 3 to 6.
