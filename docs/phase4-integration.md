# Phase 4: shortcut and automatic paste

Tested in the isolated GNOME Shell 50.1 session (private dconf) with GNOME's real consent dialogs. Not yet run on the
live desktop.

## Set up

    scripts/install-user.sh
    ~/.local/bin/pakarppu

GNOME identifies the application by its installed desktop file, so the shortcut and automatic paste do
not work from a build directory alone.

- **Shortcut:** press "Set Up…" in the popup. If Super+V is in use, the popup says by what and offers to
  take it over. GNOME then asks for confirmation. Cancelling there puts the old shortcut back.
- **Automatic paste:** choose it in the popup's menu. In GNOME's "Remote Desktop" dialog, turn on
  "Allow Remote Interaction" and choose Share.

Nothing asks for permission or changes a setting unless it is started from the popup.

## Settings

`~/.config/pakarppu/config.toml`, read when the application starts:

| Key | Meaning |
|---|---|
| `shortcut`, `auto-paste` | Set from the popup |
| `shortcut-declined` | Hides the offer to set up the shortcut |
| `paste-keys` | `ctrl-v` (default), `ctrl-shift-v` for terminals, or `shift-insert` |

## Behaviour worth knowing

- The item is always put on the clipboard first. If pasting fails, Ctrl+V by hand still works.
- The application cannot see which window is focused or whether a paste arrived.
- A session to press keys is opened for each paste and closed right after.
- If opening it takes over a second, GNOME probably asked for permission, so nothing is typed.
- The V key is looked up in the current keyboard layout. Only a US layout was tested.
- `paste-permission` in the data directory lets this application press keys without asking again. It has
  mode 0600 and is deleted when automatic paste is turned off.

## Known limitation

If only `xdg-desktop-portal` restarts, GNOME's portal backend keeps the old session's hold on the keys
and the shortcut stops working until `xdg-desktop-portal-gnome` restarts too, or the next login. When
both restart, the shortcut comes back by itself.

## Validation

    cargo fmt --check && cargo clippy --all-targets && cargo test
    cargo build --all-targets
    spikes/harness/run.sh portal.py shortcut
    spikes/harness/run.sh portal.py paste
    spikes/harness/run.sh ui.py
    spikes/harness/run.sh engine.py

`ctrl-shift-v` and `shift-insert` are tested since phase 5 with `portal.py keys`.

## Fixed after the first live test

Opening the popup's menu moved the focus away from the window, which closed the popup, so automatic
paste could not be turned on. The tests had switched it on without the menu. They now use real clicks.
