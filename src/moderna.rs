//! Duas versões com a busca melhorada, separadas das leituras fiéis de `turing.rs`.
//!
//! - **Busca:** as regras de Turing sem nenhuma mudança (material W/B, lances consideráveis,
//!   valor posicional só no desempate), com mais lances completos à frente.
//! - **Melhorada:** busca moderna, e os termos (a)–(g) de Turing entram no fim das linhas,
//!   para os dois lados. É inspirada em Turing, não uma leitura do texto dele.

use crate::board::*;
use crate::turing::{ppv, sqrt1, Search, FULL_PLIES, MATE};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const EPS: f64 = 1e-9;
const MAX_PLY: usize = 100;

// ---------- Limites ----------

#[derive(Clone, Copy, Default)]
pub struct Limits {
    pub depth: Option<u32>,
    pub nodes: Option<u64>,
    /// Depois disto não começa outra profundidade.
    pub soft: Option<Duration>,
    /// Depois disto abandona a que está em curso.
    pub hard: Option<Duration>,
}

impl Limits {
    /// Lê os argumentos de `go` do UCI.
    pub fn parse(t: &[&str], side: u8) -> Limits {
        let get = |k: &str| t.iter().position(|x| *x == k).and_then(|i| t.get(i + 1)?.parse::<i64>().ok());
        let ms = |v: i64| Some(Duration::from_millis(v.max(1) as u64));
        let mut l = Limits { depth: get("depth").map(|d| d.max(1) as u32), nodes: get("nodes").map(|n| n.max(1) as u64), ..Default::default() };
        let (time, inc) = if side == WHITE { ("wtime", "winc") } else { ("btime", "binc") };
        if let Some(v) = get("movetime") {
            l.hard = ms(v - 10);
            l.soft = l.hard;
        } else if let Some(left) = get(time) {
            // Reserva para o atraso da rede. Sem `movestogo`, supõe mais 30 lances.
            let left = (left - 100).max(1);
            let plan = left / get("movestogo").unwrap_or(30).clamp(1, 30) + get(inc).unwrap_or(0) * 3 / 4;
            l.soft = ms((plan / 2).min(left / 3));
            l.hard = ms((plan * 2).min(left / 3));
        } else if l.depth.is_none() && l.nodes.is_none() && !t.contains(&"infinite") {
            l.hard = ms(1000);
            l.soft = l.hard;
        }
        l
    }
}

struct Clock<'a> {
    start: Instant,
    limits: Limits,
    stop: &'a AtomicBool,
    out: bool,
    /// Falso até a primeira profundidade terminar. Ela leva poucos milésimos e nunca é
    /// interrompida: sem ela, com o relógio no fim, sobraria o primeiro lance da lista.
    ready: bool,
}

impl Clock<'_> {
    fn check(&mut self, nodes: u64) -> bool {
        if !self.ready {
            return false;
        }
        self.out = self.out
            || self.stop.load(Relaxed)
            || self.limits.nodes.is_some_and(|n| nodes >= n)
            || self.limits.hard.is_some_and(|h| self.start.elapsed() >= h);
        self.out
    }
    fn deepen(&mut self, nodes: u64, depth: u32) -> bool {
        depth <= self.limits.depth.unwrap_or(60).min(60)
            && !self.check(nodes)
            && (!self.ready || self.limits.soft.is_none_or(|s| self.start.elapsed() < s))
    }
}

pub struct Outcome {
    pub mv: Move,
    pub depth: u32,
    pub nodes: u64,
    pub score: String,
    /// W/B (etapa 1); a etapa 2 não usa.
    pub ratio: f64,
}

// ---------- Chave da posição ----------

pub fn hash(p: &Position) -> u64 {
    static Z: OnceLock<[[u64; 64]; 16]> = OnceLock::new();
    let z = Z.get_or_init(|| {
        let mut x = 0x1952_1953_1948_2004u64;
        let mut t = [[0; 64]; 16];
        for v in t.iter_mut().flatten() {
            x = x.wrapping_add(0x9E3779B97F4A7C15);
            let mut y = x;
            y = (y ^ (y >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
            y = (y ^ (y >> 27)).wrapping_mul(0x94D049BB133111EB);
            *v = y ^ (y >> 31);
        }
        t
    });
    let mut h = z[0][p.castling as usize] ^ if p.side == BLACK { z[0][16] } else { 0 };
    for (s, &pc) in p.sq.iter().enumerate() {
        if pc != 0 {
            h ^= z[pc as usize][s];
        }
    }
    // O alvo en passant só conta se houver um peão ao lado para capturar.
    if let Some(e) = p.ep {
        let from = if p.side == WHITE { e - 8 } else { e + 8 };
        let pw = piece(p.side, PAWN);
        if (e % 8 > 0 && p.sq[from as usize - 1] == pw) || (e % 8 < 7 && p.sq[from as usize + 1] == pw) {
            h ^= z[0][20 + e as usize % 8];
        }
    }
    h
}

/// A posição atual (último item) já apareceu desde o último lance irreversível?
fn repeated(keys: &[u64], halfmove: u32) -> bool {
    let n = keys.len();
    let now = keys[n - 1];
    (4..=(halfmove as usize).min(n - 1)).step_by(2).any(|i| keys[n - 1 - i] == now)
}

const EXACT: u8 = 0;
const LOWER: u8 = 1;
const UPPER: u8 = 2;

const NONE: Move = Move { from: 0, to: 0, promo: 0, flags: 0 };

#[derive(Clone, Copy)]
struct Entry<V> {
    key: u64,
    value: V,
    mv: Move,
    depth: u8,
    bound: u8,
}

const TT_BITS: u32 = 20;

fn slot(key: u64) -> usize {
    (key >> (64 - TT_BITS)) as usize
}

// ---------- Etapa 1: só a busca ----------

struct Deep<'a> {
    leaf: Search,
    clock: Clock<'a>,
    tt: Vec<Entry<f64>>,
    keys: Vec<u64>,
    nodes: u64,
}

impl Deep<'_> {
    /// Igual a `Search::value` com `ply + rem` lances completos, com memória de posições,
    /// repetição e 50 lances como empate, e preferência pelo mate mais curto.
    fn node(&mut self, p: &mut Position, rem: u32, ply: u32, prev: Option<u8>, me: u8, mut alpha: f64, mut beta: f64) -> f64 {
        self.nodes += 1;
        if self.nodes & 255 == 0 {
            self.clock.check(self.nodes + self.leaf.nodes);
        }
        if self.clock.out {
            return 0.0;
        }
        if repeated(&self.keys, p.halfmove) || (p.halfmove >= 100 && p.has_legal_move()) {
            return 1.0;
        }
        if rem == 0 {
            return self.leaf.value(p, ply, prev, alpha, beta);
        }
        let key = *self.keys.last().unwrap();
        // Só a mesma profundidade serve, para o resultado ser o do minimax de Turing.
        let e = self.tt[slot(key)];
        let hit = e.key == key && e.bound != 255;
        if hit && e.depth as u32 == rem && e.value.abs() < MATE / 2.0 + 200.0
            && (e.bound == EXACT || (e.bound == LOWER && e.value >= beta) || (e.bound == UPPER && e.value <= alpha))
        {
            return e.value;
        }
        let mut moves = p.legal_moves();
        if moves.is_empty() {
            return self.leaf.value(p, ply, prev, alpha, beta);
        }
        moves.sort_by_key(|m| (!(hit && *m == e.mv), -gain(p, *m)));
        let (a0, b0, max) = (alpha, beta, p.side == me);
        let mut best = if max { f64::NEG_INFINITY } else { f64::INFINITY };
        let mut pick = moves[0];
        for m in moves {
            let u = p.make(m);
            self.keys.push(hash(p));
            let v = self.node(p, rem - 1, ply + 1, if m.is_capture() { Some(m.to) } else { None }, me, alpha, beta);
            self.keys.pop();
            p.unmake(u);
            if self.clock.out {
                return 0.0;
            }
            if (max && v > best) || (!max && v < best) {
                best = v;
                pick = m;
            }
            if max { alpha = alpha.max(best) } else { beta = beta.min(best) }
            if alpha >= beta {
                break;
            }
        }
        let bound = if best >= b0 { LOWER } else if best <= a0 { UPPER } else { EXACT };
        self.tt[slot(key)] = Entry { key, value: best, mv: pick, depth: rem as u8, bound };
        best
    }
}

/// Ordem de análise: promoções e capturas da peça mais valiosa pela menos valiosa.
fn gain(p: &Position, m: Move) -> i32 {
    let victim = if m.flags & F_EP != 0 { PAWN } else { kind(p.sq[m.to as usize]) };
    if victim == 0 && m.promo == 0 {
        return 0;
    }
    1000 + 10 * (VALUE[victim as usize] + VALUE[m.promo as usize]) - kind(p.sq[m.from as usize]) as i32
}

/// Regras de Turing com `n` lances completos, n = 2, 3, 4... até acabar o tempo.
pub fn busca(pos: &Position, history: &[u64], limits: Limits, stop: &AtomicBool, info: &mut dyn FnMut(&Outcome)) -> Option<Outcome> {
    // Na folha nenhum lance é "completo": ali só valem os consideráveis.
    let leaf = Search { nodes: 0, me: pos.side, full_plies: 0, mate_step: 1.0 };
    let mut s = Deep {
        leaf,
        clock: Clock { start: Instant::now(), limits, stop, out: false, ready: false },
        tt: vec![Entry { key: 0, value: 0.0, mv: NONE, depth: 0, bound: 255 }; 1 << TT_BITS],
        keys: with_current(history, pos),
        nodes: 0,
    };
    let mut p = pos.clone();
    let me = p.side;
    let mut roots: Vec<(Move, f64, f64)> = p
        .legal_moves()
        .into_iter()
        .map(|m| {
            let u = p.make(m);
            let q = ppv(&p, me, m.is_castle()).total();
            p.unmake(u);
            (m, q, 0.0)
        })
        .collect();
    // Se o tempo acabar antes da primeira profundidade, decide pelo valor posicional.
    // Em décimos inteiros, para o arredondamento do computador não decidir empates.
    roots.sort_by_key(|r| -(r.1 * 10.0).round() as i64);
    let mut done = Outcome { mv: roots.first()?.0, depth: 0, nodes: 0, score: "cp 0".into(), ratio: 1.0 };
    let mut plies = FULL_PLIES.min(limits.depth.unwrap_or(FULL_PLIES));
    while plies == 1 || s.clock.deepen(s.nodes + s.leaf.nodes, plies) {
        let mut best = f64::NEG_INFINITY;
        for r in roots.iter_mut() {
            let u = p.make(r.0);
            s.keys.push(hash(&p));
            r.2 = s.node(&mut p, plies - 1, 1, if r.0.is_capture() { Some(r.0.to) } else { None }, me, best - EPS, f64::INFINITY);
            s.keys.pop();
            p.unmake(u);
            if s.clock.out {
                break;
            }
            best = best.max(r.2);
        }
        if s.clock.out {
            break;
        }
        // Mesmo critério do original: maior valor, depois maior valor posicional.
        let pick = roots.iter().enumerate().filter(|(_, r)| r.2 >= best - EPS)
            .fold(None::<(usize, f64)>, |a, (i, r)| if a.is_some_and(|a| a.1 >= r.1 - EPS) { a } else { Some((i, r.1)) })
            .unwrap().0;
        done = Outcome { mv: roots[pick].0, depth: plies, nodes: s.nodes + s.leaf.nodes, score: ratio_score(best), ratio: best };
        info(&done);
        s.clock.ready = true;
        roots[..=pick].rotate_right(1);
        if best.abs() > MATE - plies as f64 - 1.0 && best.abs() >= MATE - 60.0 {
            break;
        }
        plies += 1;
    }
    done.nodes = s.nodes + s.leaf.nodes;
    Some(done)
}

/// O UCI pede centipeões ou mate; W/B vira a diferença relativa ao material inicial (41).
fn ratio_score(v: f64) -> String {
    if v.abs() > MATE - 200.0 {
        let n = ((MATE - v.abs()) as i64 + 1) / 2;
        format!("mate {}", if v > 0.0 { n } else { -n })
    } else {
        format!("cp {}", (4100.0 * v.max(0.01).ln()).round().clamp(-9000.0, 9000.0))
    }
}

/// `history` são as posições anteriores da partida; a atual entra no fim.
fn with_current(history: &[u64], p: &Position) -> Vec<u64> {
    let mut k = history.to_vec();
    k.push(hash(p));
    k
}

// ---------- Etapa 2: busca e avaliação ----------

const INF: i32 = 32_000;
const MATED: i32 = 30_000;

/// Quantos centésimos de peão vale 1 ponto da tabela posicional de Turing.
pub const PESO: i32 = 20;

/// De quem é a avaliação no fim das linhas.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Eval {
    /// Turing, com o peso dos termos posicionais.
    Turing(i32),
    /// A fórmula de Shannon.
    Shannon,
}

struct Modern<'a> {
    clock: Clock<'a>,
    tt: Vec<Entry<i32>>,
    keys: Vec<u64>,
    nodes: u64,
    killers: [[Move; 2]; MAX_PLY + 1],
    history: Box<[[i32; 64]; 16]>,
    root: Move,
    eval: Eval,
}

/// Termos (a)–(g) da p. 292 para a cor `c`, em décimos, com mobilidade pseudolegal.
fn positional(p: &Position, c: u8) -> i32 {
    static ROOT: OnceLock<[i32; 64]> = OnceLock::new();
    let root = ROOT.get_or_init(|| std::array::from_fn(|n| (sqrt1(n as u32) * 10.0).round() as i32));
    let mut r = 0;
    for s in 0..64u8 {
        let pc = p.sq[s as usize];
        if pc == 0 || color(pc) != c {
            continue;
        }
        match kind(pc) {
            PAWN => {
                r += 2 * if c == WHITE { s as i32 / 8 - 1 } else { 6 - s as i32 / 8 };
                if p.attackers(s, c, false) > 0 {
                    r += 3;
                }
            }
            KING => {
                r += root[p.mobility(s, KING, c) as usize] - root[p.mobility(s, QUEEN, c) as usize];
                if p.castling & if c == WHITE { 3 } else { 12 } != 0 {
                    r += 10;
                }
            }
            k => {
                r += root[p.mobility(s, k, c) as usize];
                if k != QUEEN {
                    r += [0, 10, 15][p.attackers(s, c, true).min(2) as usize];
                }
            }
        }
    }
    r
}

/// Avaliação em centésimos de peão para o lado a jogar. A vantagem relativa W/B continua
/// mandando: com o mesmo saldo, vale mais ter menos peças no tabuleiro.
fn evaluate(p: &mut Position, eval: Eval) -> i32 {
    let me = p.side;
    let weight = match eval {
        Eval::Turing(w) => w,
        Eval::Shannon => return crate::shannon::fast_evaluate(p) + lone_king(p),
    };
    let (w, b) = (p.mat[me as usize] as f64 / 10.0, p.mat[me as usize ^ 1] as f64 / 10.0);
    let mut v = (6100.0 * ((w + 20.0) / (b + 20.0)).ln()) as i32;
    if weight != 0 {
        v += weight * (positional(p, me) - positional(p, me ^ 1)) / 10;
    }
    v + lone_king(p)
}

/// Para o lado a jogar.
fn lone_king(p: &Position) -> i32 {
    let me = p.side;
    let mut v = 0;
    // Rei sozinho: levar para a borda e aproximar o outro rei. Não vem de Turing nem de Shannon.
    for (c, sign) in [(me, 1), (me ^ 1, -1)] {
        if p.mat[c as usize ^ 1] == 0 && p.mat[c as usize] >= 50 {
            let (k, e) = (p.king[c as usize] as i32, p.king[c as usize ^ 1] as i32);
            let edge = (2 * (e % 8) - 7).abs().max((2 * (e / 8) - 7).abs()) + (2 * (e % 8) - 7).abs() + (2 * (e / 8) - 7).abs();
            let dist = (k % 8 - e % 8).abs() + (k / 8 - e / 8).abs();
            v += sign * (10 * edge + 10 * (14 - dist));
        }
    }
    v
}

impl Modern<'_> {
    fn quiet_search(&mut self, p: &mut Position, ply: usize, mut alpha: i32, beta: i32) -> i32 {
        self.nodes += 1;
        if self.nodes & 1023 == 0 {
            self.clock.check(self.nodes);
        }
        if self.clock.out {
            return 0;
        }
        if p.insufficient() {
            return 0;
        }
        let check = p.in_check(p.side);
        let mut best = -INF;
        if !check || ply >= MAX_PLY {
            best = evaluate(p, self.eval);
            if best >= beta || ply >= MAX_PLY {
                return best;
            }
            alpha = alpha.max(best);
        }
        let stand = best;
        let me = p.side;
        let mut moves = Vec::with_capacity(64);
        p.gen_pseudo(&mut moves);
        if !check {
            moves.retain(|m| m.is_capture() || m.promo == QUEEN);
        }
        moves.sort_by_cached_key(|m| -gain(p, *m));
        let mut legal = false;
        for m in moves {
            if !check {
                let victim = VALUE[if m.flags & F_EP != 0 { PAWN } else { kind(p.sq[m.to as usize]) } as usize];
                let attacker = VALUE[kind(p.sq[m.from as usize]) as usize];
                // Captura que nem no melhor caso alcança alpha, ou que entrega peça defendida.
                if m.promo == 0 && (stand + victim * 20 + 200 <= alpha
                    || (attacker > victim && p.attacked(m.to, me ^ 1) && kind(p.sq[m.from as usize]) != KING))
                {
                    continue;
                }
            }
            let u = p.make(m);
            if p.in_check(me) {
                p.unmake(u);
                continue;
            }
            legal = true;
            let v = -self.quiet_search(p, ply + 1, -beta, -alpha);
            p.unmake(u);
            if self.clock.out {
                return 0;
            }
            if v > best {
                best = v;
                alpha = alpha.max(v);
                if v >= beta {
                    break;
                }
            }
        }
        if check && !legal {
            return ply as i32 - MATED;
        }
        best
    }

    fn node(&mut self, p: &mut Position, mut depth: i32, ply: usize, mut alpha: i32, beta: i32, null: bool) -> i32 {
        let me = p.side;
        let check = p.in_check(me);
        if check {
            depth += 1;
        }
        if depth <= 0 || ply >= MAX_PLY {
            return self.quiet_search(p, ply, alpha, beta);
        }
        self.nodes += 1;
        if self.nodes & 1023 == 0 {
            self.clock.check(self.nodes);
        }
        if self.clock.out {
            return 0;
        }
        if ply > 0 && (repeated(&self.keys, p.halfmove) || p.insufficient() || (p.halfmove >= 100 && p.has_legal_move())) {
            return 0;
        }
        let key = *self.keys.last().unwrap();
        let e = self.tt[slot(key)];
        let hit = e.key == key && e.bound != 255;
        let pv = beta - alpha > 1;
        if hit && !pv && ply > 0 && e.depth as i32 >= depth {
            // O mate é guardado como distância a partir desta posição.
            let v = if e.value > MATED - 200 { e.value - ply as i32 } else if e.value < 200 - MATED { e.value + ply as i32 } else { e.value };
            if e.bound == EXACT || (e.bound == LOWER && v >= beta) || (e.bound == UPPER && v <= alpha) {
                return v;
            }
        }
        // Passar a vez: se nem assim o adversário melhora, a linha já basta. Exige peças (zugzwang).
        if null && !pv && !check && depth >= 3 && p.sq.iter().any(|&x| x != 0 && color(x) == me && !matches!(kind(x), PAWN | KING))
            && evaluate(p, self.eval) >= beta
        {
            let (ep, half) = (p.ep.take(), std::mem::take(&mut p.halfmove));
            p.side ^= 1;
            self.keys.push(hash(p));
            let v = -self.node(p, depth - 3 - depth / 6, ply + 1, -beta, 1 - beta, false);
            self.keys.pop();
            p.side ^= 1;
            (p.ep, p.halfmove) = (ep, half);
            if self.clock.out {
                return 0;
            }
            if v >= beta {
                return if v > MATED - 200 { beta } else { v };
            }
        }
        let mut moves = Vec::with_capacity(64);
        p.gen_pseudo(&mut moves);
        let k = self.killers[ply];
        moves.sort_by_cached_key(|m| {
            -if hit && *m == e.mv {
                1 << 30
            } else if m.is_capture() || m.promo != 0 {
                (1 << 28) + gain(p, *m)
            } else if *m == k[0] {
                1 << 27
            } else if *m == k[1] {
                1 << 26
            } else {
                self.history[p.sq[m.from as usize] as usize][m.to as usize]
            }
        });
        let (a0, mut best, mut pick, mut n) = (alpha, -INF, NONE, 0);
        for m in moves {
            let quiet = !m.is_capture() && m.promo == 0;
            let pc = p.sq[m.from as usize] as usize;
            let u = p.make(m);
            if p.in_check(me) {
                p.unmake(u);
                continue;
            }
            n += 1;
            self.keys.push(hash(p));
            let mut v;
            if n == 1 {
                v = -self.node(p, depth - 1, ply + 1, -beta, -alpha, true);
            } else {
                // Os últimos da ordem são vistos primeiro com menos profundidade.
                let r = if depth >= 3 && n > 3 && quiet && !check { 1 + (n > 10) as i32 + (depth > 6) as i32 } else { 0 };
                v = -self.node(p, depth - 1 - r, ply + 1, -alpha - 1, -alpha, true);
                if v > alpha && r > 0 {
                    v = -self.node(p, depth - 1, ply + 1, -alpha - 1, -alpha, true);
                }
                if v > alpha && v < beta {
                    v = -self.node(p, depth - 1, ply + 1, -beta, -alpha, true);
                }
            }
            self.keys.pop();
            p.unmake(u);
            if self.clock.out {
                return 0;
            }
            if v > best {
                best = v;
                pick = m;
                if v > alpha {
                    alpha = v;
                    if ply == 0 {
                        self.root = m;
                    }
                }
                if v >= beta {
                    if quiet {
                        if k[0] != m {
                            self.killers[ply] = [m, k[0]];
                        }
                        let h = &mut self.history[pc][m.to as usize];
                        *h = (*h + depth * depth).min(1 << 20);
                    }
                    break;
                }
            }
        }
        if n == 0 {
            return if check { ply as i32 - MATED } else { 0 };
        }
        let value = if best > MATED - 200 { best + ply as i32 } else if best < 200 - MATED { best - ply as i32 } else { best };
        let bound = if best >= beta { LOWER } else if best <= a0 { UPPER } else { EXACT };
        self.tt[slot(key)] = Entry { key, value, mv: pick, depth: depth as u8, bound };
        best
    }
}

pub fn melhorada(pos: &Position, history: &[u64], limits: Limits, eval: Eval, stop: &AtomicBool, info: &mut dyn FnMut(&Outcome)) -> Option<Outcome> {
    let mut p = pos.clone();
    let mut s = Modern {
        clock: Clock { start: Instant::now(), limits, stop, out: false, ready: false },
        tt: vec![Entry { key: 0, value: 0, mv: NONE, depth: 0, bound: 255 }; 1 << TT_BITS],
        keys: with_current(history, pos),
        nodes: 0,
        killers: [[NONE; 2]; MAX_PLY + 1],
        history: Box::new([[0; 64]; 16]),
        root: *p.legal_moves().first()?,
        eval,
    };
    let mut done = Outcome { mv: s.root, depth: 0, nodes: 0, score: "cp 0".into(), ratio: 0.0 };
    let mut depth = 1;
    while s.clock.deepen(s.nodes, depth) {
        let v = s.node(&mut p, depth as i32, 0, -INF, INF, false);
        // O melhor lance da profundidade anterior é visto primeiro, então o parcial já serve.
        done.mv = s.root;
        if s.clock.out {
            break;
        }
        let score = if v.abs() > MATED - 200 {
            let n = (MATED - v.abs() + 1) / 2;
            format!("mate {}", if v > 0 { n } else { -n })
        } else {
            format!("cp {v}")
        };
        done = Outcome { mv: s.root, depth, nodes: s.nodes, score, ratio: 0.0 };
        info(&done);
        s.clock.ready = true;
        if v.abs() > MATED - 200 && MATED - v.abs() <= depth as i32 {
            break;
        }
        depth += 1;
    }
    done.nodes = s.nodes;
    Some(done)
}
