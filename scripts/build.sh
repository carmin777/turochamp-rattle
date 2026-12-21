#!/usr/bin/env bash
# Compila dentro do workspace da Rattle: scripts/build.sh turochamp|turochamp_unproved [opções do bazel]
# O executável vai para ./out. Rode scripts/setup.sh antes.
set -euo pipefail
cd "$(dirname "$0")/.."
target=$1
shift
package=rattle-src/rattle/turochamp
rm -rf "$package"
mkdir -p "$package" out
cp -R src "$package/src"
cp package.BUILD.bazel "$package/BUILD.bazel"
(cd rattle-src/rattle && bazel build "$@" "//turochamp:$target")
install -m 755 "rattle-src/rattle/bazel-bin/turochamp/$target" out/
