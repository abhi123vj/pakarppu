# Phase 3: popup

The popup was redesigned later. See `phase7-redesign.md` for its current keys and behaviour.

Built and tested in the isolated GNOME Shell 50.1 session, in light and dark mode. Not yet run on the
live desktop.

## Try it

    cargo run --release                          # start and open the popup
    target/release/pakarppu --toggle     # open or close it
    target/release/pakarppu --background # start without opening it

One process runs in the background; later commands are passed to it. History is stored in
`~/.local/share/pakarppu/history.db`.

## Keys

| Key | Action |
|---|---|
| Up / Down | Move between entries |
| Enter or click | Put the item on the clipboard and close |
| Type, or Ctrl+F | Search |
| Delete | Delete the selected item (edits the text while searching) |
| Ctrl+P | Pin or unpin |
| Escape | Close |

The popup also closes when another window gets focus.

## Decisions worth knowing

- Pinned items are listed first, so they are also selected first when the popup opens.
- All database and clipboard work runs away from the UI thread.
- The window must stay resizable. libadwaita opens dialogs of fixed-size windows as separate windows,
  which would take the focus and close the popup.
- Moving the mouse over a row highlights it but does not select it, so Delete and Ctrl+P always act on
  the row chosen by keyboard or click.
- Search covers the whole history; at most 500 entries are listed.
- GNOME decides where the popup appears. In the tests it was centred.

## Validation

    cargo fmt --check && cargo clippy --all-targets && cargo test
    cargo build --all-targets
    (cd spikes/probe && cargo build --release)       # used by ui.py as a second app
    spikes/harness/run.sh ui.py
    SCHEME=prefer-dark spikes/harness/run.sh ui.py
    spikes/harness/run.sh engine.py

## Not done yet

Global shortcut and automatic paste (Phase 4); images, settings, pause control, autostart and tray
(Phase 5); packaging (Phase 6).
