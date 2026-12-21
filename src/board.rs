//! Tabuleiro, geração de lances e FEN. Representação 8x8 (a1 = 0, h8 = 63)
//! com tabelas de ataque pré-calculadas e make/unmake sem alocação.

use std::sync::OnceLock;

pub const WHITE: u8 = 0;
pub const BLACK: u8 = 1;

pub const PAWN: u8 = 1;
pub const KNIGHT: u8 = 2;
pub const BISHOP: u8 = 3;
pub const ROOK: u8 = 4;
pub const QUEEN: u8 = 5;
pub const KING: u8 = 6;

pub const F_CAPTURE: u8 = 1;
pub const F_EP: u8 = 2;
pub const F_CASTLE: u8 = 4;
pub const F_DOUBLE: u8 = 8;

/// Valores de Turing, em décimos: P = 1, Kt = 3, B = 3½, R = 5, Q = 10.
/// O rei não entra no material.
pub const VALUE: [i32; 7] = [0, 10, 30, 35, 50, 100, 0];

#[inline]
pub fn kind(p: u8) -> u8 {
    p & 7
}
#[inline]
pub fn color(p: u8) -> u8 {
    p >> 3
}
#[inline]
pub fn piece(c: u8, k: u8) -> u8 {
    (c << 3) | k
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move {
    pub from: u8,
    pub to: u8,
    pub promo: u8,
    pub flags: u8,
}

impl Move {
    #[inline]
    pub fn is_capture(&self) -> bool {
        self.flags & F_CAPTURE != 0
    }
    #[inline]
    pub fn is_castle(&self) -> bool {
        self.flags & F_CASTLE != 0
    }
    pub fn uci(&self) -> String {
        let mut s = sq_name(self.from) + &sq_name(self.to);
        if self.promo != 0 {
            s.push(b" pnbrqk"[self.promo as usize] as char);
        }
        s
    }
}

pub fn sq_name(s: u8) -> String {
    format!("{}{}", (b'a' + s % 8) as char, (b'1' + s / 8) as char)
}

pub fn parse_sq(s: &str) -> Option<u8> {
    let b = s.as_bytes();
    if b.len() != 2 || !(b'a'..=b'h').contains(&b[0]) || !(b'1'..=b'8').contains(&b[1]) {
        return None;
    }
    Some((b[1] - b'1') * 8 + (b[0] - b'a'))
}

struct Tables {
    knight: Vec<Vec<u8>>,
    king: Vec<Vec<u8>>,
    /// rays[dir][sq]: 0..4 torre (N, S, L, O), 4..8 bispo.
    rays: Vec<Vec<Vec<u8>>>,
}

const DIRS: [(i32, i32); 8] = [(0, 1), (0, -1), (1, 0), (-1, 0), (1, 1), (1, -1), (-1, 1), (-1, -1)];

fn jumps(s: i32, d: &[(i32, i32)]) -> Vec<u8> {
    let (f, r) = (s % 8, s / 8);
    d.iter()
        .map(|&(df, dr)| (f + df, r + dr))
        .filter(|&(f, r)| (0..8).contains(&f) && (0..8).contains(&r))
        .map(|(f, r)| (r * 8 + f) as u8)
        .collect()
}

fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let kn = [(1, 2), (2, 1), (2, -1), (1, -2), (-1, -2), (-2, -1), (-2, 1), (-1, 2)];
        let knight = (0..64).map(|s| jumps(s, &kn)).collect();
        let king = (0..64).map(|s| jumps(s, &DIRS)).collect();
        let rays = DIRS
            .iter()
            .map(|&(df, dr)| {
                (0..64)
                    .map(|s| {
                        let (mut f, mut r) = (s % 8 + df, s / 8 + dr);
                        let mut v = Vec::new();
                        while (0..8).contains(&f) && (0..8).contains(&r) {
                            v.push((r * 8 + f) as u8);
                            f += df;
                            r += dr;
                        }
                        v
                    })
                    .collect()
            })
            .collect();
        Tables { knight, king, rays }
    })
}

/// Direitos de roque que sobram quando uma peça sai de ou chega a cada casa.
fn castle_mask(s: u8) -> u8 {
    match s {
        0 => !2,
        7 => !1,
        4 => !3,
        56 => !8,
        63 => !4,
        60 => !12,
        _ => 0xff,
    }
}

#[derive(Clone, Debug)]
pub struct Position {
    pub sq: [u8; 64],
    pub side: u8,
    /// bits: 1 = K branco, 2 = D branco, 4 = K preto, 8 = D preto.
    pub castling: u8,
    pub ep: Option<u8>,
    pub halfmove: u32,
    pub fullmove: u32,
    pub king: [u8; 2],
    /// Material de cada lado em décimos (sem o rei).
    pub mat: [i32; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Undo {
    pub mv: Move,
    captured: u8,
    castling: u8,
    ep: Option<u8>,
    halfmove: u32,
}

pub const START_FEN: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

impl Position {
    pub fn startpos() -> Position {
        Position::from_fen(START_FEN).unwrap()
    }

    pub fn from_fen(fen: &str) -> Result<Position, String> {
        let parts: Vec<&str> = fen.split_whitespace().collect();
        if parts.len() < 4 {
            return Err("FEN incompleta".into());
        }
        let mut p = Position {
            sq: [0; 64],
            side: WHITE,
            castling: 0,
            ep: None,
            halfmove: 0,
            fullmove: 1,
            king: [64, 64],
            mat: [0, 0],
        };
        let (mut f, mut r) = (0i32, 7i32);
        for ch in parts[0].chars() {
            match ch {
                '/' => {
                    r -= 1;
                    f = 0;
                }
                '1'..='8' => f += ch as i32 - '0' as i32,
                _ => {
                    let k = match ch.to_ascii_lowercase() {
                        'p' => PAWN,
                        'n' => KNIGHT,
                        'b' => BISHOP,
                        'r' => ROOK,
                        'q' => QUEEN,
                        'k' => KING,
                        _ => return Err(format!("peça inválida: {ch}")),
                    };
                    if !(0..8).contains(&f) || !(0..8).contains(&r) {
                        return Err("FEN fora do tabuleiro".into());
                    }
                    if k == PAWN && (r == 0 || r == 7) {
                        return Err("peão na primeira ou na última fileira".into());
                    }
                    let c = if ch.is_ascii_uppercase() { WHITE } else { BLACK };
                    let s = (r * 8 + f) as u8;
                    if k == KING && p.king[c as usize] != 64 {
                        return Err("mais de um rei da mesma cor".into());
                    }
                    p.sq[s as usize] = piece(c, k);
                    p.mat[c as usize] += VALUE[k as usize];
                    if k == KING {
                        p.king[c as usize] = s;
                    }
                    f += 1;
                }
            }
        }
        if p.king[0] == 64 || p.king[1] == 64 {
            return Err("falta um rei".into());
        }
        p.side = match parts[1] {
            "w" => WHITE,
            "b" => BLACK,
            _ => return Err("lado inválido".into()),
        };
        for ch in parts[2].chars() {
            p.castling |= match ch {
                'K' => 1,
                'Q' => 2,
                'k' => 4,
                'q' => 8,
                _ => 0,
            };
        }
        // Direito de roque sem rei ou torre no lugar não vale.
        for (bit, k, rook, c) in [(1, 4, 7, WHITE), (2, 4, 0, WHITE), (4, 60, 63, BLACK), (8, 60, 56, BLACK)] {
            if p.sq[k] != piece(c, KING) || p.sq[rook] != piece(c, ROOK) {
                p.castling &= !bit;
            }
        }
        // O alvo en passant só vale logo atrás de um peão adversário que acabou de andar duas casas.
        p.ep = match parse_sq(parts[3]) {
            Some(s) if s / 8 == if p.side == WHITE { 5 } else { 2 } => {
                let (pawn, from) = if p.side == WHITE { (s - 8, s + 8) } else { (s + 8, s - 8) };
                let ok = p.sq[pawn as usize] == piece(p.side ^ 1, PAWN) && p.sq[s as usize] == 0 && p.sq[from as usize] == 0;
                if ok { Some(s) } else { None }
            }
            _ => None,
        };
        if p.in_check(p.side ^ 1) {
            return Err("o lado que não joga está em xeque".into());
        }
        if let Some(h) = parts.get(4) {
            p.halfmove = h.parse().unwrap_or(0);
        }
        if let Some(n) = parts.get(5) {
            p.fullmove = n.parse().unwrap_or(1);
        }
        Ok(p)
    }

    /// Na repetição só importa um alvo en passant se há uma captura legal.
    /// A FEN original mantém o alvo mesmo quando o peão está cravado.
    pub fn key(&self) -> String {
        let mut p = self.clone();
        if p.ep.is_some() && !p.legal_moves().iter().any(|m| m.flags & F_EP != 0) {
            p.ep = None;
        }
        let f = p.to_fen();
        f.split_whitespace().take(4).collect::<Vec<_>>().join(" ")
    }

    pub fn to_fen(&self) -> String {
        let mut s = String::new();
        for r in (0..8).rev() {
            let mut empty = 0;
            for f in 0..8 {
                let p = self.sq[r * 8 + f];
                if p == 0 {
                    empty += 1;
                    continue;
                }
                if empty > 0 {
                    s.push((b'0' + empty) as char);
                    empty = 0;
                }
                let ch = b" pnbrqk"[kind(p) as usize] as char;
                s.push(if color(p) == WHITE { ch.to_ascii_uppercase() } else { ch });
            }
            if empty > 0 {
                s.push((b'0' + empty) as char);
            }
            if r > 0 {
                s.push('/');
            }
        }
        s.push_str(if self.side == WHITE { " w " } else { " b " });
        let mut c = String::new();
        for (bit, ch) in [(1, 'K'), (2, 'Q'), (4, 'k'), (8, 'q')] {
            if self.castling & bit != 0 {
                c.push(ch);
            }
        }
        s.push_str(if c.is_empty() { "-" } else { &c });
        s.push(' ');
        s.push_str(&self.ep.map(sq_name).unwrap_or("-".into()));
        s.push_str(&format!(" {} {}", self.halfmove, self.fullmove));
        s
    }

    /// A casa `s` é atacada por alguma peça da cor `by`?
    pub fn attacked(&self, s: u8, by: u8) -> bool {
        self.attackers(s, by, true) > 0
    }

    /// Quantas peças da cor `by` atacam `s` (sem raios X). `pawns = false` ignora os peões.
    pub fn attackers(&self, s: u8, by: u8, pawns: bool) -> u32 {
        let t = tables();
        let mut n = 0;
        let (f, r) = (s % 8, s / 8);
        if pawns {
            let pw = piece(by, PAWN);
            if by == WHITE && r >= 1 {
                if f > 0 && self.sq[(s - 9) as usize] == pw {
                    n += 1;
                }
                if f < 7 && self.sq[(s - 7) as usize] == pw {
                    n += 1;
                }
            } else if by == BLACK && r <= 6 {
                if f < 7 && self.sq[(s + 9) as usize] == pw {
                    n += 1;
                }
                if f > 0 && self.sq[(s + 7) as usize] == pw {
                    n += 1;
                }
            }
        }
        for &x in &t.knight[s as usize] {
            if self.sq[x as usize] == piece(by, KNIGHT) {
                n += 1;
            }
        }
        for &x in &t.king[s as usize] {
            if self.sq[x as usize] == piece(by, KING) {
                n += 1;
            }
        }
        for d in 0..8 {
            let slider = if d < 4 { ROOK } else { BISHOP };
            for &x in &t.rays[d][s as usize] {
                let p = self.sq[x as usize];
                if p == 0 {
                    continue;
                }
                if color(p) == by && (kind(p) == slider || kind(p) == QUEEN) {
                    n += 1;
                }
                break;
            }
        }
        n
    }

    /// O tipo da peça de menor valor da cor `by` que ataca `s`, na ordem peão, cavalo, bispo, torre, dama, rei.
    pub fn least_attacker(&self, s: u8, by: u8) -> Option<u8> {
        if self.attackers(s, by, true) > self.attackers(s, by, false) {
            return Some(PAWN);
        }
        let t = tables();
        if t.knight[s as usize].iter().any(|&x| self.sq[x as usize] == piece(by, KNIGHT)) {
            return Some(KNIGHT);
        }
        let mut least = None;
        for d in 0..8 {
            let slider = if d < 4 { ROOK } else { BISHOP };
            for &x in &t.rays[d][s as usize] {
                let p = self.sq[x as usize];
                if p == 0 {
                    continue;
                }
                let k = kind(p);
                if color(p) == by && (k == slider || k == QUEEN) && least.is_none_or(|l| k < l) {
                    least = Some(k);
                }
                break;
            }
        }
        if least.is_none() && t.king[s as usize].iter().any(|&x| self.sq[x as usize] == piece(by, KING)) {
            least = Some(KING);
        }
        least
    }

    /// Lances de uma peça de longo alcance de `me` em `s` na direção `d`; captura conta 2.
    pub fn ray_mobility(&self, d: usize, s: u8, me: u8) -> u32 {
        let t = tables();
        let mut n = 0;
        for &x in &t.rays[d][s as usize] {
            let q = self.sq[x as usize];
            if q == 0 {
                n += 1;
            } else {
                if color(q) != me {
                    n += 2;
                }
                break;
            }
        }
        n
    }

    /// Casas que uma peça do tipo `k` da cor `c` alcança a partir de `s`, com captura valendo 2,
    /// sem olhar xeques. A casa do rei adversário não conta.
    pub fn mobility(&self, s: u8, k: u8, c: u8) -> u32 {
        let t = tables();
        let count = |to: u8| match self.sq[to as usize] {
            0 => 1,
            q if color(q) != c && kind(q) != KING => 2,
            _ => 0,
        };
        match k {
            KNIGHT => t.knight[s as usize].iter().map(|&x| count(x)).sum(),
            KING => t.king[s as usize].iter().map(|&x| if self.attacked(x, c ^ 1) { 0 } else { count(x) }).sum(),
            _ => {
                let dirs = match k {
                    ROOK => 0..4,
                    BISHOP => 4..8,
                    _ => 0..8,
                };
                let mut n = 0;
                for d in dirs {
                    for &x in &t.rays[d][s as usize] {
                        n += count(x);
                        if self.sq[x as usize] != 0 {
                            break;
                        }
                    }
                }
                n
            }
        }
    }

    #[inline]
    pub fn in_check(&self, c: u8) -> bool {
        self.attacked(self.king[c as usize], c ^ 1)
    }

    /// Lances pseudo-legais do lado a jogar.
    pub fn gen_pseudo(&self, out: &mut Vec<Move>) {
        let t = tables();
        let me = self.side;
        let opp = me ^ 1;
        let push = |out: &mut Vec<Move>, from: u8, to: u8, flags: u8| {
            out.push(Move { from, to, promo: 0, flags })
        };
        for s in 0..64u8 {
            let p = self.sq[s as usize];
            if p == 0 || color(p) != me {
                continue;
            }
            match kind(p) {
                PAWN => {
                    let (dir, start, last): (i32, u8, u8) = if me == WHITE { (8, 1, 7) } else { (-8, 6, 0) };
                    let one = (s as i32 + dir) as u8;
                    let promote = |out: &mut Vec<Move>, to: u8, flags: u8| {
                        if to / 8 == last {
                            for k in [QUEEN, KNIGHT, ROOK, BISHOP] {
                                out.push(Move { from: s, to, promo: k, flags });
                            }
                        } else {
                            out.push(Move { from: s, to, promo: 0, flags });
                        }
                    };
                    if self.sq[one as usize] == 0 {
                        promote(out, one, 0);
                        let two = (s as i32 + 2 * dir) as u8;
                        if s / 8 == start && self.sq[two as usize] == 0 {
                            push(out, s, two, F_DOUBLE);
                        }
                    }
                    for df in [-1i32, 1] {
                        let f = (s % 8) as i32 + df;
                        if !(0..8).contains(&f) {
                            continue;
                        }
                        let to = (one as i32 + df) as u8;
                        let q = self.sq[to as usize];
                        if q != 0 && color(q) == opp {
                            promote(out, to, F_CAPTURE);
                        } else if self.ep == Some(to) {
                            push(out, s, to, F_CAPTURE | F_EP);
                        }
                    }
                }
                KNIGHT | KING => {
                    let list = if kind(p) == KNIGHT { &t.knight[s as usize] } else { &t.king[s as usize] };
                    for &to in list {
                        let q = self.sq[to as usize];
                        if q == 0 {
                            push(out, s, to, 0);
                        } else if color(q) == opp {
                            push(out, s, to, F_CAPTURE);
                        }
                    }
                }
                k => {
                    let ds = match k {
                        BISHOP => 4..8,
                        ROOK => 0..4,
                        _ => 0..8,
                    };
                    for d in ds {
                        for &to in &t.rays[d][s as usize] {
                            let q = self.sq[to as usize];
                            if q == 0 {
                                push(out, s, to, 0);
                            } else {
                                if color(q) == opp {
                                    push(out, s, to, F_CAPTURE);
                                }
                                break;
                            }
                        }
                    }
                }
            }
        }
        // Roque
        let (ks, qs, k0) = if me == WHITE { (1, 2, 4u8) } else { (4, 8, 60u8) };
        if self.castling & (ks | qs) != 0 && self.sq[k0 as usize] == piece(me, KING) && !self.attacked(k0, opp) {
            let e = |x: u8| self.sq[x as usize] == 0;
            let safe = |x: u8| !self.attacked(x, opp);
            if self.castling & ks != 0
                && self.sq[(k0 + 3) as usize] == piece(me, ROOK)
                && e(k0 + 1)
                && e(k0 + 2)
                && safe(k0 + 1)
                && safe(k0 + 2)
            {
                push(out, k0, k0 + 2, F_CASTLE);
            }
            if self.castling & qs != 0
                && self.sq[(k0 - 4) as usize] == piece(me, ROOK)
                && e(k0 - 1)
                && e(k0 - 2)
                && e(k0 - 3)
                && safe(k0 - 1)
                && safe(k0 - 2)
            {
                push(out, k0, k0 - 2, F_CASTLE);
            }
        }
    }

    pub fn make(&mut self, m: Move) -> Undo {
        let me = self.side;
        let opp = me ^ 1;
        let p = self.sq[m.from as usize];
        let victim_sq = if m.flags & F_EP != 0 {
            if me == WHITE { m.to - 8 } else { m.to + 8 }
        } else {
            m.to
        };
        let captured = self.sq[victim_sq as usize];
        let u = Undo { mv: m, captured, castling: self.castling, ep: self.ep, halfmove: self.halfmove };

        self.halfmove = if kind(p) == PAWN || captured != 0 { 0 } else { self.halfmove + 1 };
        if captured != 0 {
            self.sq[victim_sq as usize] = 0;
            self.mat[opp as usize] -= VALUE[kind(captured) as usize];
        }
        self.sq[m.from as usize] = 0;
        if m.promo != 0 {
            self.sq[m.to as usize] = piece(me, m.promo);
            self.mat[me as usize] += VALUE[m.promo as usize] - VALUE[PAWN as usize];
        } else {
            self.sq[m.to as usize] = p;
        }
        if kind(p) == KING {
            self.king[me as usize] = m.to;
            if m.flags & F_CASTLE != 0 {
                let (rf, rt) = if m.to > m.from { (m.from + 3, m.from + 1) } else { (m.from - 4, m.from - 1) };
                self.sq[rt as usize] = self.sq[rf as usize];
                self.sq[rf as usize] = 0;
            }
        }
        self.castling &= castle_mask(m.from) & castle_mask(m.to);
        self.ep = if m.flags & F_DOUBLE != 0 { Some((m.from + m.to) / 2) } else { None };
        if me == BLACK {
            self.fullmove += 1;
        }
        self.side = opp;
        u
    }

    pub fn unmake(&mut self, u: Undo) {
        let opp = self.side;
        let me = opp ^ 1;
        self.side = me;
        let m = u.mv;
        let p = self.sq[m.to as usize];
        if m.promo != 0 {
            self.sq[m.from as usize] = piece(me, PAWN);
            self.mat[me as usize] -= VALUE[m.promo as usize] - VALUE[PAWN as usize];
        } else {
            self.sq[m.from as usize] = p;
        }
        if m.flags & F_EP != 0 {
            self.sq[m.to as usize] = 0;
            let v = if me == WHITE { m.to - 8 } else { m.to + 8 };
            self.sq[v as usize] = u.captured;
        } else {
            self.sq[m.to as usize] = u.captured;
        }
        if u.captured != 0 {
            self.mat[opp as usize] += VALUE[kind(u.captured) as usize];
        }
        if kind(p) == KING && m.promo == 0 {
            self.king[me as usize] = m.from;
            if m.flags & F_CASTLE != 0 {
                let (rf, rt) = if m.to > m.from { (m.from + 3, m.from + 1) } else { (m.from - 4, m.from - 1) };
                self.sq[rf as usize] = self.sq[rt as usize];
                self.sq[rt as usize] = 0;
            }
        }
        self.castling = u.castling;
        self.ep = u.ep;
        self.halfmove = u.halfmove;
        if me == BLACK {
            self.fullmove -= 1;
        }
    }

    pub fn legal_moves(&mut self) -> Vec<Move> {
        let mut v = Vec::with_capacity(64);
        self.gen_pseudo(&mut v);
        let me = self.side;
        v.retain(|&m| {
            let u = self.make(m);
            let ok = !self.in_check(me);
            self.unmake(u);
            ok
        });
        v
    }

    pub fn has_legal_move(&mut self) -> bool {
        let mut v = Vec::with_capacity(64);
        self.gen_pseudo(&mut v);
        let me = self.side;
        for m in v {
            let u = self.make(m);
            let ok = !self.in_check(me);
            self.unmake(u);
            if ok {
                return true;
            }
        }
        false
    }

    /// Material insuficiente para dar mate (rei contra rei, ou com uma peça menor).
    pub fn insufficient(&self) -> bool {
        let mut minors = 0;
        for &p in &self.sq {
            match kind(p) {
                0 | KING => {}
                KNIGHT | BISHOP => minors += 1,
                _ => return false,
            }
        }
        minors <= 1
    }
}

pub fn perft(p: &mut Position, depth: u32) -> u64 {
    if depth == 0 {
        return 1;
    }
    let moves = p.legal_moves();
    if depth == 1 {
        return moves.len() as u64;
    }
    let mut n = 0;
    for m in moves {
        let u = p.make(m);
        n += perft(p, depth - 1);
        p.unmake(u);
    }
    n
}
