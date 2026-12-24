#!/bin/bash
# Installs the application for the current user, without root.
# Usage: scripts/install-user.sh [--uninstall]
# Uninstalling keeps the clipboard history and settings.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
id=io.github.abhi123vj.Pakarppu
bin=$HOME/.local/bin/pakarppu
share=${XDG_DATA_HOME:-$HOME/.local/share}
desktop=$share/applications/$id.desktop
icons=("hicolor/scalable/apps/$id.svg" "hicolor/symbolic/apps/$id-symbolic.svg")

if [ "${1:-}" = --uninstall ]; then
    rm -f "$bin" "$desktop" "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/$id.desktop"
    rm -f "${icons[@]/#/$share/icons/}"
    echo "Removed. A running copy stops when you log out."
    exit
fi
cargo build --release
install -D -m 755 target/release/pakarppu "$bin"
mkdir -p "$(dirname "$desktop")"
# The portals only find the application through an absolute path here.
sed "s#^Exec=.*#Exec=\"$bin\"#" "data/$id.desktop" > "$desktop"
for icon in "${icons[@]}"; do
    install -D -m 644 "data/icons/$icon" "$share/icons/$icon"
done
echo "Installed. Start it with: $bin"
