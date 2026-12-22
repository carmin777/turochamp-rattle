#!/usr/bin/env bash
# Gera as seis engines para Android (64 bits), para usar no DroidFish. Sai em android/.
# Usa o rustc comum e o NDK (ANDROID_NDK_HOME): o código é o mesmo, mas estes não passam pela prova da Rattle.
#
# O DroidFish copia a engine escolhida para "engine.exe", então o nome do arquivo se perde e cada uma
# leva seu motor fixo. Ele também só refaz a cópia se o tamanho ou a data mudarem: por isso os tamanhos são diferentes.
set -euo pipefail
cd "$(dirname "$0")/.."
target=aarch64-linux-android
ls "$(dirname "$ANDROID_NDK_HOME")"; echo "$ANDROID_NDK_HOME"
cc="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/${target}24-clang"
rustup target add "$target"
rm -rf android && mkdir android
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
line='std::env::args().next().unwrap_or_default()'
[ "$(grep -cF "$line" src/main.rs)" = 1 ]
n=0
while read -r name motor; do
  rm -rf "$tmp/src" && cp -r src "$tmp/src"
  sed -i "s/std::env::args().next().unwrap_or_default()/String::from(\"$motor\")/" "$tmp/src/main.rs"
  rustc --edition 2024 -O --target "$target" -C linker="$cc" -C target-feature=+crt-static -C strip=symbols \
    -C link-arg=-Wl,-z,max-page-size=16384 "$tmp/src/main.rs" -o "android/$name"
  size=$(stat -c %s "android/$name")
  truncate -s $(((size / 4096 + 1) * 4096 + n * 4096)) "android/$name"
  n=$((n + 1))
done <<'LIST'
turing-fiel fiel
turing-busca busca
turing-melhorada melhorada
shannon-a shannon-a
shannon-b shannon
shannon-melhorada shannon-melhorada
LIST
[ "$(stat -c %s android/* | sort -u | wc -l)" = 6 ]
ls -l android
