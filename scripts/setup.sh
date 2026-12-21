#!/usr/bin/env bash
# Põe em ./rattle-src o código oficial da Rattle e um compilador já pronto.
#
# A Anthropic só publica o código. O compilador vem de uma compilação da comunidade, aceita
# só se tiver o SHA-256 que compilações independentes do mesmo commit publicaram:
#   github.com/CS21B043/rattle-bench (GitHub Actions, com log público)
#   github.com/mikamika06/rattleup
set -euo pipefail
cd "$(dirname "$0")/.."

commit=3237c1496bb7566637d2bacf51c67d8c984d4e56
compiler=f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0
archive=rattle-3237c1496-x86_64-linux

mkdir -p rattle-src
git -C rattle-src init -q
git -C rattle-src fetch -q --depth 1 https://github.com/anthropics/rattle "$commit"
git -C rattle-src checkout -q --detach FETCH_HEAD

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
curl -fsSL --retry 3 -o "$work/a.tar.zst" \
  "https://github.com/CS21B043/rattle-bench/releases/download/rattle-3237c1496/$archive.tar.zst"
tar --zstd -xf "$work/a.tar.zst" -C "$work" --no-same-owner "$archive/rattle"
echo "$compiler  $work/$archive/rattle" | sha256sum -c -
mkdir -p rattle-src/rattle/build
install -m 755 "$work/$archive/rattle" rattle-src/rattle/build/rattle
