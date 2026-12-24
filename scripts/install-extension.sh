#!/bin/bash
# Installs the optional GNOME Shell extension for the current user.
# Usage: scripts/install-extension.sh [--uninstall]
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
uuid=pakarppu@abhi123vj.github.io
target=${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$uuid

if [ "${1:-}" = --uninstall ]; then
    gnome-extensions disable "$uuid" 2>/dev/null || true
    rm -f "$target/extension.js" "$target/metadata.json"
    [ ! -d "$target" ] || rmdir "$target"
    echo "Removed."
    exit
fi
install -D -m 644 -t "$target" "extension/$uuid/extension.js" "extension/$uuid/metadata.json"
echo "Installed. Log out and in again, then run: gnome-extensions enable $uuid"
