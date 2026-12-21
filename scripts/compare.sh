#!/usr/bin/env bash
# Compara dois executáveis do Turochamp: scripts/compare.sh RATTLE RUST
# O mesmo código, compilado pela Rattle e pelo rustc, tem que responder igual.
set -euo pipefail
a=$1 b=$2
kiwipete='r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1'
check() {
  if diff <("$a" "$@" </dev/null) <("$b" "$@" </dev/null); then echo "igual: $*"; else echo "DIFERENTE: $*"; exit 1; fi
}
[ "$("$a" perft 4)" = "perft(4) = 197281" ]
[ "$("$a" perft 3 $kiwipete)" = "perft(3) = 97862" ]
[ "$("$a" perft 5 '8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1')" = "perft(5) = 674624" ]
echo "perft confere com os valores conhecidos"
check partida-1951
check valores
check sozinha 80
check lance $kiwipete
diff <(printf 'uci\nposition startpos moves e2e4 e7e5\ngo\nquit\n' | "$a") <(printf 'uci\nposition startpos moves e2e4 e7e5\ngo\nquit\n' | "$b") && echo "igual: uci"
