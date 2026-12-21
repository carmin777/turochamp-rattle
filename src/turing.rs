//! As regras de Turing, como estão em "Digital Computers Applied to Games",
//! Faster Than Thought (org. B. V. Bowden, 1953), pp. 290-293.
//!
//! O texto fala de "branco" (a máquina) e "preto". Aqui `me` é a cor da máquina.

use crate::board::*;

pub const MATE: f64 = 1.0e6;
const EPS: f64 = 1e-9;

/// Lances analisados por inteiro antes de seguir só os "consideráveis".
const FULL_PLIES: u32 = 2;

/// O valor de "afogamento" (empate): Turing não trata; usamos 1, a razão de material igual.
const STALEMATE: f64 = 1.0;

/// Raiz quadrada arredondada a uma casa, como na tabela que Turing usou à mão.
pub fn sqrt1(n: u32) -> f64 {
    ((n as f64).sqrt() * 10.0).round() / 10.0
}

/// Valor de uma posição morta: W/B, o material da máquina dividido pelo do adversário.
/// Turing não diz o que fazer quando B = 0; aqui vira um valor maior que qualquer razão possível.
pub fn material_value(p: &Position, me: u8) -> f64 {
    let w = p.mat[me as usize] as f64;
    let b = p.mat[(me ^ 1) as usize] as f64;
    if b != 0.0 {
        w / b
    } else if w == 0.0 {
        1.0
    } else {
        1000.0 + w / 10.0
    }
}

/// Captura "considerável" sem olhar o lance anterior: peça indefesa,
/// ou peça de valor maior tomada por uma de valor menor.
fn good_capture(p: &Position, m: Move) -> bool {
    let mover = p.side;
    let (vsq, victim) = if m.flags & F_EP != 0 {
        (if mover == WHITE { m.to - 8 } else { m.to + 8 }, PAWN)
    } else {
        (m.to, kind(p.sq[m.to as usize]))
    };
    let attacker = kind(p.sq[m.from as usize]);
    let av = if attacker == KING { 10_000 } else { VALUE[attacker as usize] };
    VALUE[victim as usize] > av || !p.attacked(vsq, mover ^ 1)
}

/// Os lances a seguir numa posição, e quantos lances legais ela tem.
struct Lines {
    moves: Vec<Move>,
    legal: usize,
}

/// Nos primeiros lances, todos os legais. Depois, só os "consideráveis": recaptura,
/// captura boa e mate. `prev` é a casa do lance anterior, se ele foi captura.
fn lines(p: &mut Position, full: bool, prev: Option<u8>) -> Lines {
    let mover = p.side;
    let mut all = Vec::with_capacity(64);
    p.gen_pseudo(&mut all);
    let mut moves = Vec::with_capacity(all.len());
    let mut legal = 0;
    // As capturas vão primeiro: não muda o resultado, só ajuda a poda.
    for captures in [true, false] {
        for &m in &all {
            if m.is_capture() != captures {
                continue;
            }
            let mut ok = full || (captures && (prev == Some(m.to) || good_capture(p, m)));
            let u = p.make(m);
            if !p.in_check(mover) {
                legal += 1;
                if !ok && p.in_check(mover ^ 1) {
                    ok = !p.has_legal_move();
                }
                if ok {
                    moves.push(m);
                }
            }
            p.unmake(u);
        }
    }
    Lines { moves, legal }
}

pub struct Search {
    pub nodes: u64,
    /// A cor da máquina.
    pub me: u8,
}

impl Search {
    /// Valor de uma posição na análise, do ponto de vista da máquina.
    /// `ply` = lances desde a posição no tabuleiro.
    /// Minimax de Turing com poda alfa-beta (mesmo resultado).
    pub fn value(&mut self, p: &mut Position, ply: u32, prev: Option<u8>, alpha: f64, beta: f64) -> f64 {
        self.nodes += 1;
        let maximizing = p.side == self.me;
        let full = ply < FULL_PLIES;
        let l = lines(p, full, prev);
        if l.legal == 0 {
            if !p.in_check(p.side) {
                return STALEMATE;
            }
            return if maximizing { -MATE + ply as f64 } else { MATE - ply as f64 };
        }

        let (mut alpha, mut beta) = (alpha, beta);
        let mut best = if maximizing { f64::NEG_INFINITY } else { f64::INFINITY };
        // Ficar com o valor da posição como se fosse morta: Turing omite isso
        // quando todos os lances são consideráveis.
        if !full && l.moves.len() < l.legal {
            best = material_value(p, self.me);
            if maximizing {
                alpha = alpha.max(best);
            } else {
                beta = beta.min(best);
            }
            if alpha >= beta {
                return best;
            }
        }

        for &m in &l.moves {
            let u = p.make(m);
            let next = if m.is_capture() { Some(m.to) } else { None };
            let v = self.value(p, ply + 1, next, alpha, beta);
            p.unmake(u);
            if maximizing {
                best = best.max(v);
                alpha = alpha.max(best);
            } else {
                best = best.min(v);
                beta = beta.min(best);
            }
            if alpha >= beta {
                break;
            }
        }
        best
    }
}

/// Mobilidade de uma dama posta na casa `s`: captura conta 2 (para a segurança do rei, regra d).
fn queen_mobility(p: &Position, s: u8, me: u8) -> u32 {
    let mut n = 0;
    for d in 0..8 {
        n += p.ray_mobility(d, s, me);
    }
    n
}

/// Detalhe do valor posicional.
#[derive(Clone, Copy)]
pub struct Ppv {
    pub mobility: f64,
    pub defence: f64,
    pub king_safety: f64,
    pub castling: f64,
    pub pawns: f64,
    pub check: f64,
    pub mate_threat: f64,
}

impl Ppv {
    pub fn total(&self) -> f64 {
        self.mobility + self.defence + self.king_safety + self.castling + self.pawns + self.check + self.mate_threat
    }
}

/// (e) Rocar vale 3 pontos. Antes disso, 1 se ainda é possível, e mais 1 se já no próximo lance.
fn castling_term(p: &Position, me: u8, castled: bool, can_castle: bool) -> f64 {
    if castled {
        return 3.0;
    }
    let rights = p.castling & if me == WHITE { 3 } else { 12 };
    let mut v = 0.0;
    if rights != 0 {
        v += 1.0;
    }
    if can_castle {
        v += 1.0;
    }
    v
}

/// (b) Se não for dama: 1 se defendida, mais 0,5 se defendida duas vezes.
fn defence_term(p: &Position, s: u8, me: u8) -> f64 {
    match p.attackers(s, me, true) {
        0 => 0.0,
        1 => 1.0,
        _ => 1.5,
    }
}

/// (f) 0,2 por fileira avançada; (g) 0,3 se defendido por peça (não peão).
fn pawn_term(p: &Position, s: u8, me: u8) -> f64 {
    let advanced = if me == WHITE { s / 8 - 1 } else { 6 - s / 8 };
    let v = 0.2 * advanced as f64;
    if p.attackers(s, me, false) >= 1 { v + 0.3 } else { v }
}

/// Rei adversário: (i) 0,5 pelo xeque, (h) 1 pela ameaça de mate.
fn enemy_king(p: &mut Position, me: u8, moves: &[Move], r: &mut Ppv) {
    let opp = me ^ 1;
    if p.in_check(opp) {
        r.check = 0.5;
        return;
    }
    for &m in moves {
        let u = p.make(m);
        let mate = p.in_check(opp) && !p.has_legal_move();
        p.unmake(u);
        if mate {
            r.mate_threat = 1.0;
            return;
        }
    }
}

/// Valor posicional (position-play value) das peças da máquina e do rei adversário,
/// com a máquina a jogar. `castled` diz se o lance que levou a esta posição foi um roque.
pub fn ppv(pos: &Position, me: u8, castled: bool) -> Ppv {
    let mut p = pos.clone();
    if p.side != me {
        p.side = me;
        p.ep = None;
    }
    let moves = p.legal_moves();
    let mut count = [0u32; 64];
    let mut can_castle = false;
    for m in &moves {
        if m.is_castle() {
            can_castle = true;
        } else {
            count[m.from as usize] += if m.is_capture() { 2 } else { 1 };
        }
    }

    let mut r = Ppv { mobility: 0.0, defence: 0.0, king_safety: 0.0, castling: 0.0, pawns: 0.0, check: 0.0, mate_threat: 0.0 };
    for s in 0..64u8 {
        let pc = p.sq[s as usize];
        if pc == 0 || color(pc) != me {
            continue;
        }
        let k = kind(pc);
        if k == PAWN {
            r.pawns += pawn_term(&p, s, me);
            continue;
        }
        // (a) e (c): raiz do número de lances, captura conta 2, fora o roque
        r.mobility += sqrt1(count[s as usize]);
        if k == KING {
            // (d) vulnerabilidade: uma dama no lugar do rei, subtraindo
            r.king_safety -= sqrt1(queen_mobility(&p, s, me));
            r.castling = castling_term(&p, me, castled, can_castle);
        } else if k != QUEEN {
            r.defence += defence_term(&p, s, me);
        }
    }
    // No original, a en passant não entra na ameaça de mate.
    p.ep = None;
    enemy_king(&mut p, me, &moves, &mut r);
    r
}

pub struct Candidate {
    pub mv: Move,
    pub value: f64,
    pub total: f64,
}

pub struct Choice {
    pub mv: Move,
    pub value: f64,
    /// Valor posicional depois e antes do lance (o livro anota o aumento).
    pub total: f64,
    pub before: f64,
    /// Lances que empataram no valor (o desempate foi o valor posicional).
    pub tied: Vec<Candidate>,
    pub nodes: u64,
}

/// A regra de jogo: o lance de maior valor e, entre esses, o de maior valor posicional.
/// Empate restante: o primeiro na ordem de geração (a "condição arbitrária" que Turing permite).
pub fn choose(pos: &Position) -> Option<Choice> {
    let me = pos.side;
    let mut p = pos.clone();
    let moves = p.legal_moves();
    if moves.is_empty() {
        return None;
    }
    let before = ppv(&p, me, false).total();
    let mut s = Search { nodes: 0, me };
    let mut best = f64::NEG_INFINITY;
    let mut cands: Vec<Candidate> = Vec::new();
    for &m in &moves {
        let u = p.make(m);
        let next = if m.is_capture() { Some(m.to) } else { None };
        let v = s.value(&mut p, 1, next, best - EPS, f64::INFINITY);
        if v >= best - EPS {
            let total = ppv(&p, me, m.is_castle()).total();
            if v > best + EPS {
                best = v;
            }
            cands.push(Candidate { mv: m, value: v, total });
        }
        p.unmake(u);
    }
    let mut tied: Vec<Candidate> = Vec::new();
    let mut pick = 0;
    for c in cands {
        if c.value < best - EPS {
            continue;
        }
        if !tied.is_empty() && c.total > tied[pick].total + EPS {
            pick = tied.len();
        }
        tied.push(c);
    }
    let (mv, value, total) = (tied[pick].mv, tied[pick].value, tied[pick].total);
    Some(Choice { mv, value, total, before, tied, nodes: s.nodes })
}

/// Aumento do valor posicional causado pelo lance `m` (o número que Turing anota).
pub fn ppv_delta(pos: &Position, m: Move) -> f64 {
    let me = pos.side;
    let before = ppv(pos, me, false).total();
    let mut p = pos.clone();
    p.make(m);
    ppv(&p, me, m.is_castle()).total() - before
}
