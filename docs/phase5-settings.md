# Phase 5: images, preferences, privacy, start at login, tray icon

Tested in the isolated GNOME Shell 50.1 session with real clicks and keys. Not yet run on the live desktop.

## Images

- A copied picture is stored when no plain text is offered with it. Its original data is kept in one
  format, the first available of PNG, WebP, JPEG, GIF, TIFF and BMP, plus HTML if present.
- Files are in `~/.local/share/pakarppu/images` (directory 0700, files 0600), not in the
  database. They are deleted with their entry. Leftovers from a crash are removed at the next start.
- Pictures over 64 MB, text over 16 MB and data that cannot be decoded are not stored. SVG is not supported.
- Existing databases are upgraded at the first start and keep their entries. An older version of the
  application refuses to open an upgraded database.

## Settings

Everything is in Preferences (popup menu or tray icon). The file is
`~/.config/pakarppu/config.toml`; edits by hand are read at the next start.

| Key | Meaning |
|---|---|
| `max-entries` | 10 to 1000, default 200. Pinned entries are kept and do not count |
| `max-age-days` | Deletes unpinned entries unused for that long. 0 (default) never does |
| `paused` | Stays on across restarts |
| `excluded-apps` | Program names that are not recorded |
| `images` | Records pictures |
| `tray` | Shows the icon |
| `theme` | `system`, `light` or `dark` |

Limits are applied when Preferences closes, whenever something is copied, and once an hour if there is an age limit.

Each setting is read on its own, so a mistake in one does not reset the others. An invalid limit deletes as little
as possible. An invalid `paused`, `excluded-apps` or `images` starts the application paused. The popup names the
invalid settings, and the file is kept as `config.toml.invalid`.

Start at login is the file `~/.config/autostart/io.github.abhi123vj.Pakarppu.desktop`. It names the program
that was running when it was turned on, so turn it on from the installed copy.

## Privacy limits

- **Ignored programs work for X11 programs only.** Copies from Wayland applications reach us through
  GNOME Shell, which does not say where they came from. The name of a program is shown in its rows
  after the time, for example "Just now · probe". Browsers and sandboxed applications may use another
  name than expected.
- Copies marked by a password manager (`x-kde-passwordManagerHint`) are skipped. Unmarked passwords
  cannot be recognised and are stored like any text. Use Pause Recording for these.
- The history is not encrypted. Deleted files are not overwritten on the disk.
- Nothing is sent over the network and clipboard contents are not logged.

## Tray icon

It uses StatusNotifierItem, which GNOME shows through the AppIndicator extension that Ubuntu includes.
Without the extension there is no icon and everything else works.

## Validation

    cargo fmt --check && cargo clippy --all-targets && cargo test
    cargo build --all-targets
    spikes/harness/run.sh settings.py window
    spikes/harness/run.sh settings.py tray
    spikes/harness/run.sh portal.py keys
    spikes/harness/run.sh portal.py shortcut
    spikes/harness/run.sh portal.py paste
    spikes/harness/run.sh ui.py
    spikes/harness/run.sh engine.py

`PROBE` must point to the built `spikes/probe` binary.
