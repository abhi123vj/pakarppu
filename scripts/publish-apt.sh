#!/bin/bash
# Adds a package to the apt repository on the gh-pages branch, signs the
# repository and pushes it:
#
#   scripts/publish-apt.sh target/deb/pakarppu_<version>_amd64.deb
#
# With --dry-run first, nothing is committed or pushed, and the result is kept
# for a look. The signing key must be in the keyring of gpg.
set -euo pipefail
cd "$(dirname "$(readlink -f "$0")")/.."
key="Pakarppu APT repository"
url=https://abhi123vj.github.io/pakarppu/apt
dry=
if [ "${1:-}" = --dry-run ]; then dry=1; shift; fi
[ $# = 1 ] && [ -f "$1" ] || { echo "Usage: $0 [--dry-run] <package.deb>" >&2; exit 2; }
deb=$(readlink -f "$1")
[ "$(dpkg-deb -f "$deb" Package)" = pakarppu ]
version=$(dpkg-deb -f "$deb" Version)
arch=$(dpkg-deb -f "$deb" Architecture)
[ "$arch" = amd64 ] || { echo "The repository is only for amd64." >&2; exit 1; }
gpg --list-secret-keys "$key" > /dev/null

work=$(mktemp -d)
site=$work/site
repo=$PWD
clean() { cd "$repo"; git worktree remove --force "$site" 2> /dev/null || true; rm -rf "$work"; }
trap clean EXIT
git fetch --quiet origin gh-pages
git worktree add --quiet --detach "$site" origin/gh-pages

# Published packages must never change, because apt remembers their checksums.
target=$site/apt/pool/pakarppu_${version}_$arch.deb
if [ -e "$target" ] && ! cmp -s "$deb" "$target"; then
  echo "Version $version was published with other contents. Raise the version in Cargo.toml." >&2
  exit 1
fi
install -D -m 644 "$deb" "$target"

cd "$site/apt"
suite=dists/stable
index=main/binary-amd64
mkdir -p "$suite/$index/by-hash/SHA256"
dpkg-scanpackages --multiversion --arch amd64 pool > "$suite/$index/Packages"
gzip -9nk -f "$suite/$index/Packages"

# Copies named after their checksum keep updates working while GitHub's caches
# still hold an older Release file.
for file in Packages Packages.gz; do
  cp "$suite/$index/$file" "$suite/$index/by-hash/SHA256/$(sha256sum "$suite/$index/$file" | cut -d' ' -f1)"
done

cat > "$suite/Release" <<RELEASE
Origin: Pakarppu
Label: Pakarppu
Suite: stable
Codename: stable
Date: $(LC_ALL=C date -Ru)
Architectures: amd64
Components: main
Description: Pakarppu, a clipboard history for GNOME
Acquire-By-Hash: yes
SHA256:
$(cd "$suite" && for file in "$index/Packages" "$index/Packages.gz"; do
  printf ' %s %s %s\n' "$(sha256sum "$file" | cut -d' ' -f1)" "$(stat -c %s "$file")" "$file"
done)
RELEASE
rm -f "$suite/InRelease" "$suite/Release.gpg"
gpg --batch --local-user "$key" --clearsign --output "$suite/InRelease" "$suite/Release"
gpg --batch --local-user "$key" --armor --detach-sign --output "$suite/Release.gpg" "$suite/Release"

# The file that users add to apt. It contains the public key.
cat > pakarppu.sources <<SOURCES
Types: deb
URIs: $url
Suites: stable
Components: main
Architectures: amd64
Signed-By:
$(gpg --armor --export "$key" | sed 's/^$/./; s/^/ /')
SOURCES

if [ -n "$dry" ]; then
  trap - EXIT
  echo "Not published. The result is in $site"
  echo "Remove it with: git worktree remove --force $site"
  exit
fi
git add -A .
if git diff --cached --quiet; then echo "Nothing to publish."; exit; fi
git commit --quiet -m "Publish Pakarppu $version to the apt repository"
# The larger buffer sends the package in one piece. GitHub refused it in chunks.
git -c http.postBuffer=67108864 push origin HEAD:gh-pages
# Git can report success after a broken connection, so ask GitHub.
if [ "$(git ls-remote origin refs/heads/gh-pages | cut -f1)" != "$(git rev-parse HEAD)" ]; then
  echo "The push did not arrive. Nothing was published." >&2
  exit 1
fi
echo "Published $version. GitHub needs a minute or two to show it."
