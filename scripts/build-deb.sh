#!/bin/bash
# Builds target/deb/pakarppu_<version>_<architecture>.deb.
# Set DEB_MAINTAINER="Name <address>" before giving the package to others.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
id=io.github.abhi123vj.Pakarppu
name=pakarppu
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(dpkg --print-architecture)
out=target/deb
root=$out/root
package=$out/${name}_${version}_$arch.deb

cargo build --release --locked
rm -rf "$root"
install -D -m 755 "target/release/$name" "$root/usr/bin/$name"
install -D -m 644 "data/$id.desktop" "$root/usr/share/applications/$id.desktop"
(cd data/icons && find hicolor -type f -exec install -D -m 644 {} "$OLDPWD/$root/usr/share/icons/{}" \;)
install -D -m 644 LICENSE "$root/usr/share/doc/$name/copyright"
install -D -m 644 README.md "$root/usr/share/doc/$name/README.md"

# dpkg-shlibdeps finds the libraries and their minimum versions. It expects a
# source package around it.
mkdir -p "$out/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: any\n' "$name" "$name" > "$out/debian/control"
depends=$(cd "$out" && dpkg-shlibdeps -O "root/usr/bin/$name" | sed -n 's/^shlibs:Depends=//p')
[ -n "$depends" ]

mkdir -p "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: $name
Version: $version
Architecture: $arch
Maintainer: ${DEB_MAINTAINER:-Local build <root@localhost>}
Installed-Size: $(du -sk --exclude=DEBIAN "$root" | cut -f1)
Depends: $depends
Recommends: xdg-desktop-portal-gnome, xwayland, gnome-shell-ubuntu-extensions
Conflicts: ubuntu-clipboard
Replaces: ubuntu-clipboard
Section: utils
Priority: optional
Description: clipboard history for GNOME
 Keeps a searchable history of copied text, files and images on this
 computer, opens with a keyboard shortcut, and can paste the chosen item.
CONTROL
(cd "$root" && find usr -type f -exec md5sum {} + > DEBIAN/md5sums)
chmod -R u=rwX,go=rX "$root"
dpkg-deb --root-owner-group --build "$root" "$package"
