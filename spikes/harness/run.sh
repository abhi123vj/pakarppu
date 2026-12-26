#!/bin/bash
# popup.py look|pick|delete|select|filters|image|edit|menu|small|long|reopen|longselect|damaged|quick|meanwhile|load tests one part of the popup.
# Run at most three tests at once: each one draws a whole desktop in software.
# Usage: run.sh portal.py shortcut|paste|keys, run.sh settings.py window|tray|again, or run.sh ui.py|engine.py|clipboard.py|shortcut.py|remote_paste.py
# Runs a test in a headless GNOME Shell with private runtime dir, home, session
# bus and system bus, so the real desktop and clipboard are not touched.
# DEB_ROOT=<unpacked package> tests the package instead of a build from target/debug.
# OLD_APP=<ubuntu-clipboard program> is needed by rename.py, which tests moving from the old name.
# companion.py place|paste|fallback turns on the GNOME Shell extension, from extension/ or DEB_ROOT, inside the sandbox.
# update.py tests replacing the program while it runs.
# recovery.py tests starting with damaged files; PANIC_APP=<see there>.
# FREE_SUPER_V=1 releases GNOME's default Super+V binding inside the sandbox.
S=$(dirname "$(dirname "$(readlink -f "$0")")"); R=$(mktemp -d); mkdir -m700 "$R/rt" "$R/home"
# The portals identify the application by its installed desktop file.
[ -n "$DEB_ROOT" ] && APP=$DEB_ROOT/usr/bin/pakarppu
A=$R/home/.local/share/applications; mkdir -p "$A"
[ -n "$DEB_ROOT" ] || sed "s#^Exec=.*#Exec=${APP:-$(readlink -f "$S/../target/debug/pakarppu")}#" "$S/../data/io.github.abhi123vj.Pakarppu.desktop" > "$A/io.github.abhi123vj.Pakarppu.desktop"
[ -n "$DEB_ROOT" ] || { mkdir -p "$R/home/.local/share/icons"; cp -r "$S/../data/icons/hicolor" "$R/home/.local/share/icons/"; }
EXT=; [ "$1" = companion.py ] && { EXT=pakarppu@abhi123vj.github.io
 [ -n "$DEB_ROOT" ] || { mkdir -p "$R/home/.local/share/gnome-shell/extensions"; cp -r "$S/../extension/$EXT" "$R/home/.local/share/gnome-shell/extensions/"; }
 printf '[Desktop Entry]\nType=Application\nName=Term\nExec=true\nCategories=System;TerminalEmulator;\n' > "$A/org.probe.Term.desktop"; }
env -i EXT="$EXT" PATH=${DEB_ROOT:+$DEB_ROOT/usr/bin:}/usr/bin:/bin HOME="$R/home" USER="$USER" LANG=C.UTF-8 PROBE="$PROBE" ENGINE="${ENGINE:-$S/../target/debug/examples/engine_console}" OLD_APP="$OLD_APP" APP="${APP:-$S/../target/debug/pakarppu}" PANIC_APP="$PANIC_APP" SCHEME="$SCHEME" FREE_SUPER_V="$FREE_SUPER_V" XDG_RUNTIME_DIR="$R/rt" XDG_DATA_DIRS=${DEB_ROOT:+$DEB_ROOT/usr/share:}/usr/share \
 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME LIBGL_ALWAYS_SOFTWARE=1 \
 timeout -k 5 90 dbus-run-session -- bash -c 'export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
   [ -n "$FREE_SUPER_V" ] && gsettings set org.gnome.shell.keybindings toggle-message-tray "[\"<Super>m\"]"
   [ -n "$EXT" ] && gsettings set org.gnome.shell enabled-extensions "[\"$EXT\"]"
   exec python3 -u "$@"' _ "$S/harness/$1" "$S" "$R" "$2" 2>"$R/bus.log"
echo "rc=$? logs=$R"
