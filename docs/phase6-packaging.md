# Phase 6: package, icon, installation

The package was installed and removed in a throwaway dpkg root, and the desktop tests were run on its unpacked
files in the isolated GNOME Shell 50.1 session. It has not been installed on the live system, and a real logout
and login was not tested. See the README for installing, updating and uninstalling.

## Package

`scripts/build-deb.sh` builds `target/deb/pakarppu_<version>_<architecture>.deb` with `dpkg-deb`. Library
dependencies come from `dpkg-shlibdeps`. It contains the program, the desktop entry, a full-colour and a symbolic
icon, and the README. There are no maintainer scripts.

- **Start at login is not installed for everyone.** A clipboard recorder should be turned on by each user, in
  Preferences. The entry has `TryExec`, so the desktop skips it once the program is gone.
- **A running copy is not restarted by an update.** The README has the commands.
- **A copy from `scripts/install-user.sh` hides the package**, so remove it first. That also turns off start at login.

## Known behaviour

- On laptops with a sleeping NVIDIA card, the process can take a second or more to end after Quit, because GTK has
  the card open and the driver wakes it to close it. The icon and windows disappear at once.
- zbus may log ``Failed to parse `NameLost` signal`` when the tray icon goes away. It is harmless.

## The earlier name

The application was called Ubuntu Clipboard until December 2026. The package replaces `ubuntu-clipboard`, and
`src/migration.rs` runs at the first start: it asks the old application to quit, then copies its history, pictures,
settings and start at login. The old folders are only read. The shortcut and automatic paste have to be allowed again,
because GNOME grants them to an application ID. `rename.py` tests this against the old program:

    OLD_APP=<old ubuntu-clipboard program> spikes/harness/run.sh rename.py

## Before publishing

- Keep the ID `io.github.abhi123vj.Pakarppu`. Changing it means setting up the shortcut and automatic paste again.
- Include the notices of the bundled Rust libraries.
- Set `DEB_MAINTAINER="Name <address>"` when building. The default is a local placeholder.
- Check trademark registers for the name and logo. Only package registries, GitHub and the web were searched.

## Validation

    cargo fmt --check && cargo clippy --all-targets && cargo test
    scripts/build-deb.sh
    apt-get install --simulate ./target/deb/pakarppu_0.1.0_amd64.deb
    dpkg-deb -x target/deb/pakarppu_0.1.0_amd64.deb /tmp/debroot
    DEB_ROOT=/tmp/debroot spikes/harness/run.sh settings.py window

With `DEB_ROOT` set, `settings.py tray`, `ui.py` and `portal.py shortcut|paste|keys` test the package too. `PROBE`
must point to the built `spikes/probe` binary. `engine.py` always tests the development build.
