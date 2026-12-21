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
check sozinha 60 --motor shannon-a
check sozinha 30 --motor shannon
check sozinha 40 --motor shannon-melhorada
check avaliar $kiwipete
# A posição de Shannon na Scientific American (1950): a máquina dele jogaria 1. Te8+.
printf 'position fen 3r2kr/ppp2n1p/7B/5q1N/1bp5/2Pp4/PP2RPPP/R2Q2K1 w - - 0 1\ngo\n' |
  "$a" uci --motor shannon | grep -q 'bestmove e2e8' && echo "Shannon joga o Te8+ de 1950"
best() { printf 'uci\nposition fen 7k/8/5KQ1/8/8/8/8/8 w - - 0 1\ngo %s\n' "$2" | timeout 20 "$1" uci --motor "$3" | grep bestmove; }
for motor in fiel busca melhorada shannon-a shannon shannon-melhorada; do
  [ "$(best "$a" 'wtime 5000 btime 5000' $motor)" = "bestmove g6g7" ]
  echo "mate em 1 com relógio: $motor"
  # Com o relógio zerado ainda tem que ver a dama solta. FEN impossível é recusada, sem cair.
  printf 'position fen rnb1kbnr/ppp1pppp/8/3q4/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 3\ngo wtime 0 btime 0\n' |
    "$a" uci --motor $motor | grep -q 'bestmove e4d5'
  printf 'position fen P3k3/8/8/8/8/8/8/4K3 w - - 0 1\nisready\n' | "$a" uci --motor $motor | grep -q readyok
done
diff <(printf 'uci\nposition startpos moves e2e4 e7e5\ngo\nquit\n' | "$a") <(printf 'uci\nposition startpos moves e2e4 e7e5\ngo\nquit\n' | "$b") && echo "igual: uci"
