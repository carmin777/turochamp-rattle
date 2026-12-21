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
check sozinha 40 --motor busca
check sozinha 60 --motor melhorada
best() { printf 'uci\nposition fen 7k/8/5KQ1/8/8/8/8/8 w - - 0 1\ngo %s\n' "$2" | timeout 20 "$1" uci --motor "$3" | grep bestmove; }
for motor in fiel busca melhorada; do
  [ "$(best "$a" 'wtime 5000 btime 5000' $motor)" = "bestmove g6g7" ]
  echo "mate em 1 com relógio: $motor"
done
diff <(printf 'uci\nposition startpos moves e2e4 e7e5\ngo\nquit\n' | "$a") <(printf 'uci\nposition startpos moves e2e4 e7e5\ngo\nquit\n' | "$b") && echo "igual: uci"
