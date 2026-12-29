#!/usr/bin/env bash
# Fetch a headless wlroots compositor (sway) plus helpers into .cache/compositor
# without root. Packages come from the Arch "extra" repo and are checked against
# the SHA-256 sums in the local pacman sync database.
set -euo pipefail
root="$(cd "$(dirname "$0")/.." && pwd)"
out="$root/.cache/compositor"
mirror="${ARCH_MIRROR:-https://geo.mirror.pkgbuild.com}"
db=/var/lib/pacman/sync/extra.db
mkdir -p "$out/pkg" "$out/db"
bsdtar -xf "$db" -C "$out/db"
for name in sway wlroots0.20 libliftoff libdisplay-info grim wtype; do
  desc=$(grep -lx "$name" $(grep -lxA1 '%NAME%' "$out"/db/"$name"-[0-9]*/desc) | head -1)
  file=$(grep -A1 '%FILENAME%' "$desc" | tail -1)
  sum=$(grep -A1 '%SHA256SUM%' "$desc" | tail -1)
  if [ ! -f "$out/pkg/$file" ]; then
    curl -fsSL "$mirror/extra/os/x86_64/$file" -o "$out/pkg/$file"
  fi
  echo "$sum  $out/pkg/$file" | sha256sum -c --quiet
  bsdtar -xf "$out/pkg/$file" -C "$out" usr
  echo "ok $file"
done
rm -rf "$out/db"
