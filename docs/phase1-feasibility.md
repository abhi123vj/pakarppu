# Phase 1: environment and feasibility

Date: 2026-12-24. "Tested" means run against this machine's GNOME Shell 50.1 binary in an
isolated headless session (`spikes/harness`). Nothing here has been tested in the live desktop session yet.

## 1. Environment

| Item | Finding |
|---|---|
| OS | Ubuntu 26.04.1 LTS, kernel 7.0 |
| Desktop | GNOME Shell / Mutter 50.1, Wayland session, Xwayland running |
| Rust | rustc and cargo 1.100.1 |
| GTK4 / libadwaita | runtime 4.22.4 / 1.9.1; development packages were missing, installed during Phase 2 |
| Portals | xdg-desktop-portal 1.21.1: GlobalShortcuts v1, RemoteDesktop v2, Clipboard v1, Background v2 |
| Tray | `ubuntu-appindicators` enabled, StatusNotifierWatcher present |
| Super+V | **already bound to `copyq toggle`; CopyQ is running** |

Mutter advertises neither `ext-data-control`, `wlr-data-control` nor `layer-shell`.

## 2. Clipboard monitoring: feasible

The method is a windowless X11 client that subscribes to XFixes selection events through Xwayland.
Mutter mirrors every Wayland clipboard change to X11 and back, without a focus check
(`src/x11/meta-x11-selection.c`, 50.1).

| Test (Wayland GTK4 app, unfocused Rust client) | Result |
|---|---|
| Copy text | Event received, read in about 2.5 ms |
| Text plus HTML | Both MIME types visible; only the text was read back |
| 1 MB / 20 MB image payload | Received; the 20 MB one in about 0.2 s through chunked (INCR) transfer |
| `x-kde-passwordManagerHint` | Visible before the content is read |
| Rust client sets clipboard, Wayland app pastes | Works |

- No polling is needed.
- Most copies produced two events, so deduplicating by hash is required.
- The app must stay running to serve a restored item. If it exits, Mutter keeps only one MIME type.
- This depends on Xwayland. The backend must reconnect if Xwayland restarts.

Rejected routes: a data-control client (protocol absent), `wl_data_device` (needs focus), and the
Clipboard portal (needs a permanently open RemoteDesktop session). A GNOME Shell extension is the
fallback if Xwayland is ever dropped.

## 3. Global shortcut: feasible through the GlobalShortcuts portal

Tested: bind after one consent dialog, `Activated` received with an activation token, silent
re-bind after closing and reopening the session (about 50 ms).

**Conflicts are silent.** With GNOME's default settings, Super+V belongs to the notification list.
The portal still reported a successful bind, but the shortcut never fired. It worked once that default
was released. This machine has already released it, but CopyQ now holds the key.

So the app must check `toggle-message-tray` and the custom keybindings, explain any conflict, and
change them only with the user's agreement. A `--toggle` command stays available, so the user can
bind it by hand in GNOME Settings.

## 4. Automatic paste: feasible, opt-in

| Step | Result |
|---|---|
| Popup takes focus when opened | Works |
| Focus returns to the previous window when it closes | Works |
| Ctrl+V through the RemoteDesktop portal | Works |
| Consent | One dialog; later sessions reopened silently in about 75 ms |

Limitations:

- The consent dialog is titled "Remote Desktop", and the user must switch on "Allow Remote Interaction".
- GNOME shows an orange remote-control indicator while a session is open. Open one per paste and close it.
- Terminals usually expect Ctrl+Shift+V. GNOME denies ordinary apps access to the window list
  (`Access denied`, checked live), so the app cannot tell when a terminal is focused. The paste key must be a setting.
- The app cannot confirm that a paste landed.

Fallback: restore the item, close the popup, and let the user press Ctrl+V. This is the default until
consent is given, and it works independently of the portal.

## 5. Reference projects

| Project | Conclusion |
|---|---|
| Clippy (linked repo) | **404.** Reviewed `CharanMunur/Clippy` instead (Rust, GTK4, libadwaita, MIT). It polls every 400 ms, prints the first 30 characters of copied text to stdout, and has no automatic paste. Useful as a UI reference only |
| cliphist | Relies on `wl-paste --watch`, which needs data-control. GPL-3, so no code reuse. Skipping "sensitive" items is a good idea to keep |
| wl-clipboard-rs | Requires data-control, so it does not work here. Possible later backend for KDE and wlroots |
| arboard | X11 fallback works here, but it has no change events and exposes a fixed set of formats. Not used |
| gtk-rs | Use `gtk4` and `libadwaita` |

## 6. Dependencies

| Crate | Version | Reason |
|---|---|---|
| x11rb (`xfixes`) | 0.14 | Clipboard backend; pure Rust; tested |
| rusqlite (`bundled`) | 0.44 | Storage, no system SQLite needed |
| sha2 | 0.11 | Deduplication |
| gtk4 / libadwaita | 0.11 / 0.9 | UI |
| ashpd | 0.14 | Portals. The tests called D-Bus directly, so ashpd itself is still to be verified |
| ksni | 0.3 | Tray icon |
| image | 0.25 | Thumbnails, limited to the formats needed |
| async-channel | 2.5 | Clipboard thread to GTK main loop |
| serde, toml | 1 / 1 | Settings |
| thiserror, tracing | 2 / 0.1 | Errors and logs, never clipboard content |

## 7. Architecture

One process, running in the background, with three parts:

    clipboard thread (x11rb) --new item--> storage thread (SQLite) --changed--> GTK main thread (popup)
            ^                                                                       |
            +------------------------------ restore item --------------------------+--> paste (portal)

Changes to the suggested layout:

- `clipboard/` holds a small `ClipboardBackend` trait and `x11.rs`. No `wayland.rs` until a second backend exists.
- Portal code lives in `shortcut/` and `paste/`.
- Library plus thin binary, so the engine is testable without GTK.

Storage:

- `entries`: hash (unique), kind, preview, created and last-used times, pinned, optional source app.
- `entry_formats`: entry, MIME type, and either inline data or a file path. This keeps rich content intact.
- Images are files under `~/.local/share`, with thumbnails, readable only by the user.
- A repeated copy moves the existing entry to the top. Cleanup skips pinned items.

## 8. Privacy

- Items carrying the password-manager hint are skipped before their content is read. Apps that do not
  set the hint cannot be recognised.
- The source app of a Wayland copy is not available: X11 sees Mutter as the owner. Per-app exclusion can
  therefore cover only X11 apps.
- The database is unencrypted, so any program running as the user can read it. File mode will be 0600.

## 9. Risks

| Risk | Mitigation |
|---|---|
| Xwayland removed or restarted | Reconnect; backend trait; extension as fallback |
| Super+V conflict | Detect and explain it, as in section 3 |
| Popup position | Wayland apps cannot place their own windows, so it cannot open at the cursor. Mutter decides |
| Large or stalled transfers | Size cap and timeout per read |
| Two clipboard managers running | Stop CopyQ while testing on the live desktop |
| Portal app identity | Install the `.desktop` file first. Registration failed in one run where that file had only just been written |

## 10. Plan

1. **Phase 2, engine:** X11 backend (monitor, read, restore, INCR both ways), SQLite repository,
   dedup, retention, password hint, unit tests, plus the harness as integration test. Needs no new system packages.
2. **Phase 3, UI:** popup, list, search, keyboard, pin and delete. Needs `libgtk-4-dev` and `libadwaita-1-dev`.
3. **Phase 4, integration:** shortcut and conflict check, focus, paste portal, then live desktop tests.
4. **Phase 5:** images, thumbnails, settings, pause, autostart, tray.
5. **Phase 6:** `.deb`, icon, desktop entry, docs.

## Reproducing

    cd spikes/probe && cargo build --release && cd ..
    harness/run.sh clipboard.py
    FREE_SUPER_V=1 harness/run.sh shortcut.py    # without the variable, shows the conflict
    harness/run.sh remote_paste.py

The harness needs `python3-gi` and the GTK4 introspection data, both already installed here.
