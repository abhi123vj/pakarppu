#!/bin/bash
# run.sh <none|copyous|copyq|pakarppu> <entries> <task> [label]   One run in a private headless GNOME Shell.
# APP=<program>, target/release/pakarppu by default  COPYOUS=<unpacked extension>  HW=1 uses the real GPU instead of software rendering.
B=$(dirname "$(readlink -f "$0")"); P=$(dirname "$B"); H=${HARNESS:-$P/spikes/harness}; APP=${APP:-$P/target/release/pakarppu}; EXTENSION=${EXTENSION:-$P/extension/pakarppu@abhi123vj.github.io}; DESKTOP=${DESKTOP:-$P/data/io.github.abhi123vj.Pakarppu.desktop}; export PYTHONDONTWRITEBYTECODE=1
[ "$1" != copyous ] || [ -f "$COPYOUS/metadata.json" ] || { echo "COPYOUS must point to the unpacked extension" >&2; exit 2; }
[ "$1" != copyq ] || command -v copyq >/dev/null || { echo "copyq is not installed" >&2; exit 2; }
R=$(mktemp -d ${TMPDIR:-/tmp}/bench.XXXXXX); mkdir -m700 "$R/rt" "$R/home"
E=$R/home/.local/share/gnome-shell/extensions; A=$R/home/.local/share/applications; mkdir -p "$E" "$A"
cp -r "$B/probe@bench.local" "$E/"; [ "$1" = copyous ] && cp -r "$COPYOUS" "$E/copyous@boerdereinar.dev" && glib-compile-schemas "$E/copyous@boerdereinar.dev/schemas"
[ "$1" = pakarppu ] && { cp -r "$EXTENSION" "$E/pakarppu@abhi123vj.github.io"; sed "s#^Exec=.*#Exec=$APP#" "$DESKTOP" > "$A/io.github.abhi123vj.Pakarppu.desktop"; }
[ -n "$HW" ] || SW=LIBGL_ALWAYS_SOFTWARE=1
env -i PATH=/usr/bin:/bin HOME="$R/home" USER="$USER" LANG=C.UTF-8 PYTHONDONTWRITEBYTECODE=1 XDG_RUNTIME_DIR="$R/rt" XDG_DATA_DIRS=/usr/share APP="$APP" APPENV="$APPENV" COPYQ_PLATFORM="${COPYQ_PLATFORM-xcb}" MONITOR="$MONITOR" SCALE="$SCALE" \
 XDG_SESSION_TYPE=wayland XDG_CURRENT_DESKTOP=GNOME BENCH="$B" $SW \
 timeout -k 5 ${LIMIT:-150} dbus-run-session -- bash -c 'export DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS
 [ -n "$SCALE" ] && gsettings set org.gnome.mutter experimental-features "[\"scale-monitor-framebuffer\", \"xwayland-native-scaling\"]"
 gsettings set org.gnome.shell enabled-extensions "[\"probe@bench.local\"]"; gsettings set org.gnome.shell welcome-dialog-last-shown-version 99
 exec python3 -u "$@"' _ "$B/bench.py" "$H" "$R" - "$@" 2>"$R/bus.log" | grep -v '^None$'
echo "# logs $R" >&2
