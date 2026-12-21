//! As regras de Claude Shannon, "Programming a Computer for Playing Chess",
//! Philosophical Magazine, ser. 7, vol. 41, n. 314 (1950). Ele nunca publicou um programa pronto:
//! o artigo dá a fórmula de avaliação (seção 3) e duas estratégias, A (seção 4) e B (seção 6).
//!
//! O que o texto não define e foi decidido aqui está marcado com "Escolha nossa".

use crate::board::*;
use crate::moderna::Outcome;

/// Centésimos de peão. Rei = 200, "anything greater than the maximum of all other terms would do".
const KING_VALUE: i32 = 20_000;
/// Peão 1, cavalo 3, bispo 3, torre 5, dama 9.
const WORTH: [i32; 7] = [0, 100, 300, 300, 500, 900, KING_VALUE];
const INF: i32 = 1_000_000;

/// "At least two moves" para cada lado, como na fórmula (1).
const LEAST: u32 = 4;
/// "And never more than, say, 10": dez lances de cada lado.
const MOST: u32 = 20;
/// Escolha nossa: "nearly equal" é até 0,1, o peso de um único lance de mobilidade.
const NEARLY_EQUAL: i32 = 10;

/// Escolha nossa: posições examinadas por primeiro lance antes de parar de estender as linhas, que então
/// valem como no tipo A. Sem isso, os xeques seguidos em posições abertas levariam minutos.
const PATIENCE: u64 = 10_000;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Todos os lances, até dois de cada lado, e para.
    A,
    /// O mesmo, e daí segue os lances de força até a posição ficar estável.
    B,
}

/// D + S + I: peões dobrados, atrasados e isolados. O artigo só dá os nomes. Escolha nossa:
/// - dobrado: cada peão além do primeiro na coluna;
/// - isolado: sem peão amigo nas colunas vizinhas;
/// - atrasado: tem vizinho, mas todos já passaram dele, e um peão adversário controla a casa à frente.
pub fn weak_pawns(p: &Position, c: u8) -> i32 {
    let mut files = [0i32; 8];
    // A fileira do peão mais recuado de cada coluna, contada do lado de `c`.
    let mut rear = [9i32; 8];
    let rank = |s: usize| if c == WHITE { s as i32 / 8 } else { 7 - s as i32 / 8 };
    for s in 0..64usize {
        if p.sq[s] == piece(c, PAWN) {
            files[s % 8] += 1;
            rear[s % 8] = rear[s % 8].min(rank(s));
        }
    }
    let mut n = 0;
    for f in 0..8usize {
        n += (files[f] - 1).max(0);
    }
    let foe = piece(c ^ 1, PAWN);
    for s in 0..64usize {
        if p.sq[s] != piece(c, PAWN) {
            continue;
        }
        let f = s % 8;
        let left = if f > 0 { rear[f - 1] } else { 9 };
        let right = if f < 7 { rear[f + 1] } else { 9 };
        if left == 9 && right == 9 {
            n += 1;
        } else if left.min(right) > rank(s) && rank(s) < 5 {
            // Os peões que controlam a casa à frente estão duas fileiras adiante, nas colunas vizinhas.
            let two = if c == WHITE { s + 16 } else { s - 16 };
            if (f > 0 && p.sq[two - 1] == foe) || (f < 7 && p.sq[two + 1] == foe) {
                n += 1;
            }
        }
    }
    n
}

/// M: "the number of legal moves available". Para quem não está na vez, conta como se estivesse.
fn mobility(p: &mut Position, c: u8) -> i32 {
    let (side, ep) = (p.side, p.ep);
    if side != c {
        p.side = c;
        p.ep = None;
    }
    let mut n = 0;
    for m in p.legal_moves() {
        if kind(p.sq[m.to as usize]) != KING {
            n += 1;
        }
    }
    p.side = side;
    p.ep = ep;
    n
}

/// f(P) = 200(K−K') + 9(Q−Q') + 5(R−R') + 3(B−B'+N−N') + (P−P') − 0,5(D−D'+S−S'+I−I') + 0,1(M−M'),
/// do ponto de vista de quem joga. O rei só pesa no mate, tratado na busca.
pub fn evaluate(p: &mut Position) -> i32 {
    let (me, opp) = (p.side, p.side ^ 1);
    let mut v = 0;
    for &pc in &p.sq {
        if pc != 0 && kind(pc) != KING {
            v += if color(pc) == me { WORTH[kind(pc) as usize] } else { -WORTH[kind(pc) as usize] };
        }
    }
    v - 50 * (weak_pawns(p, me) - weak_pawns(p, opp)) + 10 * (mobility(p, me) - mobility(p, opp))
}

/// Para a versão melhorada: a mesma f(P), mas a mobilidade conta também os lances que deixariam o
/// rei em xeque (é mais rápido). Testamos os termos do apêndice com pesos nossos: em 96 partidas, não ajudaram.
pub fn fast_evaluate(p: &mut Position) -> i32 {
    let (me, opp, ep) = (p.side, p.side ^ 1, p.ep);
    let mut v = 0;
    for &pc in &p.sq {
        if pc != 0 && kind(pc) != KING {
            v += if color(pc) == me { WORTH[kind(pc) as usize] } else { -WORTH[kind(pc) as usize] };
        }
    }
    let mut moves = Vec::with_capacity(96);
    p.gen_pseudo(&mut moves);
    let mine = moves.len() as i32;
    moves.clear();
    (p.side, p.ep) = (opp, None);
    p.gen_pseudo(&mut moves);
    (p.side, p.ep) = (me, ep);
    v + 10 * (mine - moves.len() as i32) - 50 * (weak_pawns(p, me) - weak_pawns(p, opp))
}

/// g(P) = 1 "if any piece is attacked by a piece of lower value or by more pieces than defences or if any
/// check exists on a square controlled by the opponent". Escolha nossa: qualquer xeque é instável,
/// porque a seção 6 critica parar a conta "even though it or the opponent be in check".
pub fn unstable(p: &Position) -> bool {
    if p.in_check(p.side) {
        return true;
    }
    for s in 0..64u8 {
        let pc = p.sq[s as usize];
        if pc == 0 || kind(pc) == KING {
            continue;
        }
        let (c, foe) = (color(pc), color(pc) ^ 1);
        let n = p.attackers(s, foe, true);
        if n > 0 && (n > p.attackers(s, c, true) || p.least_attacker(s, foe).is_some_and(|k| WORTH[k as usize] < WORTH[kind(pc) as usize])) {
            return true;
        }
    }
    false
}

/// Marca de lance quieto, antes de ordenar.
const QUIET: i32 = -INF;

fn slot(m: Move) -> usize {
    m.from as usize * 64 + m.to as usize
}

struct Search {
    kind: Kind,
    nodes: u64,
    /// Com tantas posições examinadas, as linhas deixam de ser estendidas.
    tired: u64,
    /// Os lances quietos que mais cortaram, por casa de saída e chegada, e os últimos de cada nível.
    /// Só mudam a ordem do exame, não o valor.
    history: Vec<i32>,
    killers: [Option<Move>; MOST as usize + 1],
    /// Valores já calculados: chave (posição e nível), valor e tipo (0 exato, 1 pelo menos, 2 no máximo).
    known: Vec<(u64, i32, u8)>,
}

const KNOWN: usize = 1 << 18;

impl Search {
    /// Minimax (a fórmula (1) do artigo) com poda alfa-beta, que não muda o resultado.
    fn value(&mut self, p: &mut Position, ply: u32, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        let check = p.in_check(p.side);
        if !p.has_legal_move() {
            // O rei vale 200. Escolha nossa: afogamento é 0 e o mate mais próximo vale um pouco mais.
            return if check { ply as i32 - KING_VALUE } else { 0 };
        }
        // O artigo guarda a contagem dos 50 lances e ignora de propósito a repetição.
        if p.halfmove >= 100 {
            return 0;
        }
        if ply >= LEAST && (self.kind == Kind::A || ply >= MOST || self.nodes >= self.tired || !unstable(p)) {
            return evaluate(p);
        }
        // A mesma posição no mesmo nível tem o mesmo valor; perto dos 50 lances a contagem também importa.
        let fifty = if p.halfmove >= 80 { p.halfmove as u64 + 1 } else { 0 };
        let key = (crate::moderna::hash(p) ^ (fifty << 8 | ply as u64)).wrapping_mul(0x9E3779B97F4A7C15) | 1;
        let place = (key >> 40) as usize % KNOWN;
        let (k, v, bound) = self.known[place];
        if k == key && (bound == 0 || (bound == 1 && v >= beta) || (bound == 2 && v <= alpha)) {
            return v;
        }
        let low = alpha;
        let mut best = -INF;
        let mut skipped = false;
        let mut chosen: Vec<(i32, Move)> = Vec::with_capacity(48);
        // h(P, M): o artigo pede valores altos para lances de força e exigência crescente, sem números.
        // Escolha nossa: todos os lances nos dois primeiros de cada lado; depois só capturas, promoções
        // e xeques, e todas as saídas de um xeque.
        let all = ply < LEAST || check;
        for m in p.legal_moves() {
            let gain = if m.is_capture() || m.promo != 0 {
                10 * (WORTH[kind(p.sq[m.to as usize]) as usize] + WORTH[m.promo as usize]) - WORTH[kind(p.sq[m.from as usize]) as usize]
            } else {
                QUIET
            };
            if !all && gain == QUIET {
                let u = p.make(m);
                let gives = p.in_check(p.side);
                p.unmake(u);
                if !gives {
                    skipped = true;
                    continue;
                }
            }
            chosen.push((gain, m));
        }
        // Escolha nossa: se algum lance ficou de fora, quem joga pode ficar com o valor da posição.
        // Sem isso, seria obrigado a uma captura ruim só porque é a única examinada.
        if skipped {
            best = evaluate(p);
            if best >= beta {
                return best;
            }
            alpha = alpha.max(best);
        }
        for x in chosen.iter_mut() {
            if x.0 == QUIET {
                x.0 = if self.killers[ply as usize] == Some(x.1) { -1 } else { self.history[slot(x.1)] - INF };
            }
        }
        chosen.sort_by_key(|x| -x.0);
        for (gain, m) in chosen {
            let u = p.make(m);
            let v = -self.value(p, ply + 1, -beta, -alpha);
            p.unmake(u);
            best = best.max(v);
            alpha = alpha.max(v);
            if alpha >= beta {
                if gain < 0 {
                    self.killers[ply as usize] = Some(m);
                    let h = &mut self.history[slot(m)];
                    *h = (*h + 1).min(INF / 2);
                }
                break;
            }
        }
        // Cortado pelo limite de posições, o valor não serve para os outros primeiros lances.
        if self.kind == Kind::A || self.nodes < self.tired {
            self.known[place] = (key, best, if best >= beta { 1 } else if best <= low { 2 } else { 0 });
        }
        best
    }
}

/// O lance de maior valor. "Whenever there are two or more moves which are of nearly equal value [...]
/// it chooses from them at random": `seed` decide qual.
pub fn choose(pos: &Position, kind: Kind, seed: u64) -> Option<Outcome> {
    let mut p = pos.clone();
    let mut s = Search { kind, nodes: 0, tired: 0, history: vec![0; 4096], killers: [None; MOST as usize + 1], known: vec![(0, 0, 0); KNOWN] };
    let mut found: Vec<(Move, i32)> = Vec::new();
    let mut best = -INF;
    let mut moves = p.legal_moves();
    // Os que dão a melhor posição de imediato vêm primeiro.
    moves.sort_by_cached_key(|&m| {
        let u = p.make(m);
        let v = evaluate(&mut p);
        p.unmake(u);
        v
    });
    for m in moves {
        s.tired = s.nodes + PATIENCE;
        let u = p.make(m);
        let floor = if best == -INF { -INF } else { best - NEARLY_EQUAL - 1 };
        let v = -s.value(&mut p, 1, -INF, -floor);
        p.unmake(u);
        best = best.max(v);
        found.push((m, v));
    }
    // Com o mate à vista não há sorteio: joga o mais rápido.
    let margin = if best > KING_VALUE - 100 { 0 } else { NEARLY_EQUAL };
    found.retain(|x| x.1 >= best - margin);
    let mut x = seed ^ crate::moderna::hash(pos);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D049BB133111EB);
    x ^= x >> 31;
    let n = found.len();
    if n == 0 {
        return None;
    }
    let (mv, v) = found[(x % n as u64) as usize];
    let score = if v.abs() > KING_VALUE - 100 {
        let plies = KING_VALUE - v.abs();
        format!("mate {}", if v > 0 { (plies + 1) / 2 } else { -(plies / 2) })
    } else {
        format!("cp {v}")
    };
    Some(Outcome { mv, depth: LEAST, nodes: s.nodes, score, ratio: 0.0 })
}
