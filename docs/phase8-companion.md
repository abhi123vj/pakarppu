# Phase 8: companion extension (prototype)

An optional GNOME Shell extension for the three things a Wayland application cannot do. History, images,
search and the popup stay in the application, so a fault there cannot stop the desktop.

Tested in the isolated GNOME Shell 50.1 session. It is also turned on on one live desktop, but was not
tested there systematically.

## How it works

The application calls two methods on `org.gnome.Shell`, at `/io/github/abhi123vj/Pakarppu/Companion`:

- **`Prepare`**, right before the popup opens: notes the focused window and whether it is a terminal, and moves
  the next Pakarppu window to the mouse, inside the work area of that screen.
- **`Paste`**, after an item was picked: waits up to a second until the noted window has the focus and Shift,
  Ctrl, Alt and Super are released, then presses the keys. Otherwise it types nothing.

If the extension is missing, GNOME places the popup and pasting uses the portal as before. If the portal was
never allowed, nothing is typed and no permission dialog appears.

## Installation

The package puts it in `/usr/share/gnome-shell/extensions`. GNOME finds it there after the next login and leaves it off
until the user turns it on. A copy in the home folder, from `scripts/install-extension.sh`, takes precedence.

## Security

- Only the program that owns Pakarppu's name on the session bus is answered. This keeps out sandboxed
  applications, but not a program that runs unsandboxed and takes the name while Pakarppu is not running.
- `Paste` can only press Ctrl+V, Ctrl+Shift+V or Shift+Insert, and only in the noted window.
- The extension does not read the clipboard and is off on the lock screen.

## Limits

- Made for GNOME 50 only. Each new version must be tested and added to `metadata.json`.
- Terminals are recognised by the `TerminalEmulator` category of their desktop file, or if the focused text field
  says that it is a terminal. A terminal inside an editor may do neither.
- Not yet done: ignoring Wayland programs, and opening at the text cursor.
- Tested with one screen, a scale of 100 % and a US keyboard layout.

## Validation

    cargo build
    spikes/harness/run.sh companion.py place
    spikes/harness/run.sh companion.py paste
    spikes/harness/run.sh companion.py fallback

With `DEB_ROOT` and `APP` set, these test the extension from an unpacked package.
