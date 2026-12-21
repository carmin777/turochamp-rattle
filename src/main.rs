mod board;
mod moderna;
mod shannon;
mod turing;

use board::*;
use moderna::{Eval, Limits, Memory};
use std::io::{self, BufRead, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use turing::{choose, MATE};

// ---------- Notação algébrica (SAN) ----------

fn letter(k: u8) -> char {
    b" PNBRQK"[k as usize] as char
}

pub fn san(p: &mut Position, m: Move) -> String {
    let pc = p.sq[m.from as usize];
    let k = kind(pc);
    let mut s = String::new();
    if m.is_castle() {
        s.push_str(if m.to % 8 == 6 { "O-O" } else { "O-O-O" });
    } else if k == PAWN {
        if m.is_capture() {
            s.push((b'a' + m.from % 8) as char);
            s.push('x');
        }
        s.push_str(&sq_name(m.to));
        if m.promo != 0 {
            s.push('=');
            s.push(letter(m.promo));
        }
    } else {
        s.push(letter(k));
        let others: Vec<Move> = p
            .legal_moves()
            .into_iter()
            .filter(|o| o.to == m.to && o.from != m.from && p.sq[o.from as usize] == pc)
            .collect();
        if !others.is_empty() {
            let same_file = others.iter().any(|o| o.from % 8 == m.from % 8);
            let same_rank = others.iter().any(|o| o.from / 8 == m.from / 8);
            if !same_file {
                s.push((b'a' + m.from % 8) as char);
            } else if !same_rank {
                s.push((b'1' + m.from / 8) as char);
            } else {
                s.push_str(&sq_name(m.from));
            }
        }
        if m.is_capture() {
            s.push('x');
        }
        s.push_str(&sq_name(m.to));
    }
    let u = p.make(m);
    if p.in_check(p.side) {
        s.push(if p.has_legal_move() { '+' } else { '#' });
    }
    p.unmake(u);
    s
}

fn clean(s: &str) -> String {
    s.trim().replace(['+', '#', '!', '?'], "").replace('0', "O")
}

/// Aceita "e2e4", "e7e8q" ou SAN ("Nf3", "exd5", "O-O", "e8=Q").
pub fn parse_move(p: &mut Position, input: &str) -> Option<Move> {
    let moves = p.legal_moves();
    let t = input.trim();
    let lower = t.to_ascii_lowercase();
    for &m in &moves {
        let u = m.uci();
        if u == lower || (m.promo == QUEEN && u[..4] == lower) {
            return Some(m);
        }
    }
    let want = clean(t);
    moves.into_iter().find(|&m| clean(&san(p, m)) == want)
}

// ---------- Tabuleiro na tela ----------

fn draw(p: &Position, white_bottom: bool, ascii: bool, last: Option<Move>) {
    let glyph = |pc: u8| -> String {
        if ascii {
            let c = letter(kind(pc));
            return if color(pc) == WHITE { c.to_string() } else { c.to_ascii_lowercase().to_string() };
        }
        ["", "♟", "♞", "♝", "♜", "♛", "♚"][kind(pc) as usize].to_string()
    };
    let ranks: Vec<u8> = if white_bottom { (0..8).rev().collect() } else { (0..8).collect() };
    let files: Vec<u8> = if white_bottom { (0..8).collect() } else { (0..8).rev().collect() };
    println!();
    for &r in &ranks {
        print!(" {} ", r + 1);
        for &f in &files {
            let s = r * 8 + f;
            let pc = p.sq[s as usize];
            let lit = last.is_some_and(|m| m.from == s || m.to == s);
            if ascii {
                let c = if pc == 0 { if (r + f) % 2 == 0 { ".".into() } else { " ".into() } } else { glyph(pc) };
                print!("{}{} ", if lit { "*" } else { " " }, c);
            } else {
                let bg = match ((r + f) % 2 == 0, lit) {
                    (true, false) => "\x1b[48;5;137m",
                    (false, false) => "\x1b[48;5;180m",
                    (true, true) => "\x1b[48;5;143m",
                    (false, true) => "\x1b[48;5;186m",
                };
                let fg = if pc != 0 && color(pc) == WHITE { "\x1b[1;97m" } else { "\x1b[30m" };
                let c = if pc == 0 { " ".to_string() } else { glyph(pc) };
                print!("{bg}{fg} {c} \x1b[0m");
            }
        }
        println!();
    }
    print!("   ");
    for &f in &files {
        print!(" {} ", (b'a' + f) as char);
    }
    println!("\n");
}

fn fmt_value(v: f64) -> String {
    if v == MATE {
        "mate".into()
    } else if v == -MATE {
        "leva mate".into()
    } else {
        format!("{v:.3}")
    }
}

// ---------- Fim de jogo ----------

fn game_over(p: &mut Position, keys: &[String]) -> Option<(String, &'static str)> {
    if !p.has_legal_move() {
        return Some(if p.in_check(p.side) {
            let res = if p.side == WHITE { "0-1" } else { "1-0" };
            (format!("Xeque-mate. {} vencem.", if p.side == WHITE { "Pretas" } else { "Brancas" }), res)
        } else {
            ("Afogamento: empate.".into(), "1/2-1/2")
        });
    }
    if p.halfmove >= 100 {
        return Some(("Regra dos 50 lances: empate.".into(), "1/2-1/2"));
    }
    let k = p.key();
    if keys.iter().filter(|x| **x == k).count() >= 3 {
        return Some(("Tripla repetição: empate.".into(), "1/2-1/2"));
    }
    if p.insufficient() {
        return Some(("Material insuficiente: empate.".into(), "1/2-1/2"));
    }
    None
}

fn pgn(sans: &[String], engine: &str, start_black: bool, first_no: u32, result: &str, human_white: bool) -> String {
    let (w, b) = if human_white { ("Você", engine) } else { (engine, "Você") };
    let mut s = format!("[White \"{w}\"]\n[Black \"{b}\"]\n[Result \"{result}\"]\n\n");
    let mut no = first_no;
    let mut white_turn = !start_black;
    if start_black && !sans.is_empty() {
        s.push_str(&format!("{no}... "));
    }
    for m in sans {
        if white_turn {
            s.push_str(&format!("{no}. "));
        }
        s.push_str(m);
        s.push(' ');
        if !white_turn {
            no += 1;
        }
        white_turn = !white_turn;
    }
    s.push_str(result);
    s
}

// ---------- Modo jogar ----------

fn play(human: u8, fen: Option<String>, ascii: bool, motor: Motor) {
    let mut p = match fen {
        Some(f) => Position::from_fen(&f).unwrap_or_else(|e| {
            eprintln!("FEN inválida: {e}");
            std::process::exit(1)
        }),
        None => Position::startpos(),
    };
    let start = p.clone();
    let mut memory = Memory::new();
    let mut hist: Vec<Undo> = Vec::new();
    let mut sans: Vec<String> = Vec::new();
    let mut keys = vec![p.key()];
    let stdin = io::stdin();
    println!("{} — em Rattle.", motor.name());
    println!("Você joga de {}. Lances: e2e4, Nf3, exd5, O-O. Digite 'ajuda' para os comandos.", if human == WHITE { "brancas" } else { "pretas" });

    loop {
        draw(&p, human == WHITE, ascii, hist.last().map(|u| u.mv));
        if let Some((msg, res)) = game_over(&mut p, &keys) {
            println!("{msg}\n\n{}", pgn(&sans, motor.name(), start.side == BLACK, start.fullmove, res, human == WHITE));
            return;
        }
        if p.side == human {
            if p.in_check(human) {
                println!("Você está em xeque.");
            }
            print!("Seu lance: ");
            io::stdout().flush().ok();
            let mut line = String::new();
            if stdin.lock().read_line(&mut line).unwrap_or(0) == 0 {
                return;
            }
            let cmd = line.trim();
            match cmd {
                "" => continue,
                "sair" | "quit" => {
                    println!("\n{}", pgn(&sans, motor.name(), start.side == BLACK, start.fullmove, "*", human == WHITE));
                    return;
                }
                "ajuda" | "help" => {
                    println!("Comandos: voltar (desfaz seu último lance), lances (lista os legais), fen, pgn, sair.");
                    continue;
                }
                "fen" => {
                    println!("{}", p.to_fen());
                    continue;
                }
                "pgn" => {
                    println!("{}", pgn(&sans, motor.name(), start.side == BLACK, start.fullmove, "*", human == WHITE));
                    continue;
                }
                "lances" => {
                    let ms = p.legal_moves();
                    let list: Vec<String> = ms.into_iter().map(|m| san(&mut p, m)).collect();
                    println!("{}", list.join(" "));
                    continue;
                }
                "voltar" | "undo" => {
                    let n = if hist.len() >= 2 && p.side == human { 2 } else { 0 };
                    if n == 0 {
                        println!("Nada para voltar.");
                    }
                    for _ in 0..n {
                        p.unmake(hist.pop().unwrap());
                        sans.pop();
                        keys.pop();
                    }
                    continue;
                }
                _ => {}
            }
            match parse_move(&mut p, cmd) {
                Some(m) => {
                    sans.push(san(&mut p, m));
                    hist.push(p.make(m));
                    keys.push(p.key());
                }
                None => println!("Lance inválido: {cmd}"),
            }
        } else {
            print!("Pensando...");
            io::stdout().flush().ok();
            let t = std::time::Instant::now();
            let (s, mv);
            if motor == Motor::Fiel {
                let c = choose(&p).expect("sem lances");
                s = san(&mut p, c.mv);
                mv = c.mv;
                print!("\r");
                println!(
                    "Turochamp: {s}   (valor {}, posicional {:+.1}, {} empatados no valor, {} posições, {:.2}s)",
                    fmt_value(c.value),
                    c.total - c.before,
                    c.tied.len(),
                    c.nodes,
                    t.elapsed().as_secs_f64()
                );
            } else {
                let mut q = start.clone();
                let mut seen = Vec::new();
                for u in &hist {
                    seen.push(moderna::hash(&q));
                    q.make(u.mv);
                }
                let limits = Limits::parse(&["go", "movetime", "1000"], p.side);
                let o = motor.think(&p, &seen, limits, &mut memory, &AtomicBool::new(false), &mut |_| {}).expect("sem lances");
                s = san(&mut p, o.mv);
                mv = o.mv;
                print!("\r");
                println!("{}: {s}   ({}, {} lances à frente, {} posições, {:.2}s)", motor.name(), o.score, o.depth, o.nodes, t.elapsed().as_secs_f64());
            }
            sans.push(s);
            hist.push(p.make(mv));
            keys.push(p.key());
        }
    }
}

// ---------- UCI ----------

/// Quem escolhe os lances, no terminal e no UCI.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Motor {
    /// As regras do livro.
    Fiel,
    /// As regras de Turing com mais lances à frente.
    Busca,
    /// Busca moderna e valor posicional no fim das linhas; o número é o peso dele.
    Melhorada(i32),
    /// A mesma busca moderna com a avaliação de Shannon.
    ShannonMelhorada,
    /// As regras de Claude Shannon (1950), tipo A ou B, e a semente do sorteio dele.
    Shannon(shannon::Kind, u64),
}

impl Motor {
    /// O nome de um motor, ou de um executável terminado nele (`turochamp-busca`, `shannon-a`).
    fn parse(s: &str) -> Motor {
        let name = s.rsplit('/').next().unwrap_or("");
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
        if name.ends_with("shannon") || name.ends_with("shannon-b") {
            return Motor::Shannon(shannon::Kind::B, seed);
        }
        if name.ends_with("shannon-melhorada") {
            return Motor::ShannonMelhorada;
        }
        if name.ends_with("shannon-a") {
            return Motor::Shannon(shannon::Kind::A, seed);
        }
        match name.rsplit('-').next().unwrap_or("") {
            "busca" => Motor::Busca,
            "melhorada" => Motor::Melhorada(moderna::PESO),
            _ => Motor::Fiel,
        }
    }
    /// A escolha de todos, menos o fiel, que responde por `choose`. Shannon também não usa relógio.
    fn think(&self, p: &Position, keys: &[u64], limits: Limits, memory: &mut Memory, stop: &AtomicBool, info: &mut dyn FnMut(&moderna::Outcome)) -> Option<moderna::Outcome> {
        match self {
            Motor::Melhorada(w) => moderna::melhorada(p, keys, limits, Eval::Turing(*w), memory, stop, info),
            Motor::ShannonMelhorada => moderna::melhorada(p, keys, limits, Eval::Shannon, memory, stop, info),
            Motor::Shannon(kind, seed) => {
                let o = shannon::choose(p, *kind, *seed)?;
                info(&o);
                Some(o)
            }
            _ => moderna::busca(p, keys, limits, stop, info),
        }
    }
    fn name(&self) -> &'static str {
        match self {
            Motor::Fiel => "Turochamp (Turing 1953)",
            Motor::Busca => "Turochamp Busca (regras de Turing, mais lances)",
            Motor::Melhorada(_) => "Turochamp Melhorada (inspirada em Turing)",
            Motor::ShannonMelhorada => "Shannon Melhorada (inspirada em Shannon)",
            Motor::Shannon(shannon::Kind::A, _) => "Shannon tipo A (1950)",
            Motor::Shannon(shannon::Kind::B, _) => "Shannon tipo B (1950)",
        }
    }
    fn author(&self) -> &'static str {
        if matches!(self, Motor::Shannon(..) | Motor::ShannonMelhorada) { "Claude Shannon" } else { "Alan Turing" }
    }
}

/// `position startpos|fen ... [moves ...]`: a posição e as chaves das anteriores.
fn parse_position(t: &[&str]) -> Result<(Position, Vec<u64>), String> {
    let mi = t.iter().position(|&x| x == "moves");
    let head = &t[1..mi.unwrap_or(t.len())];
    let mut p = if head.first() == Some(&"fen") { Position::from_fen(&head[1..].join(" "))? } else { Position::startpos() };
    let mut keys = Vec::new();
    for mv in mi.map_or(&[][..], |i| &t[i + 1..]) {
        let Some(m) = parse_move(&mut p, mv) else { return Err(format!("lance ilegal {mv}")) };
        keys.push(moderna::hash(&p));
        p.make(m);
    }
    Ok((p, keys))
}

fn uci(motor: Motor) {
    let stdin = io::stdin();
    let (mut p, mut keys) = (Position::startpos(), Vec::new());
    let stop = Arc::new(AtomicBool::new(false));
    let mut thinking: Option<JoinHandle<()>> = None;
    let memory = Arc::new(Mutex::new(Memory::new()));
    let mut infinite = false;
    let finish = |thinking: &mut Option<JoinHandle<()>>, stop: &AtomicBool| {
        stop.store(true, Relaxed);
        if let Some(h) = thinking.take() {
            let _ = h.join();
        }
        stop.store(false, Relaxed);
    };
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let t: Vec<&str> = line.split_whitespace().collect();
        match t.first().copied() {
            Some("uci") => {
                println!("id name {}", motor.name());
                println!("id author {}; implementacao em Rattle", motor.author());
                println!("uciok");
            }
            Some("isready") => println!("readyok"),
            Some("ucinewgame") => {
                finish(&mut thinking, &stop);
                *memory.lock().unwrap() = Memory::new();
                (p, keys) = (Position::startpos(), Vec::new());
            }
            Some("position") => {
                match parse_position(&t) {
                    Ok(x) => (p, keys) = x,
                    Err(e) => println!("info string posicao recusada: {e}"),
                }
            }
            Some("go") => {
                finish(&mut thinking, &stop);
                if motor == Motor::Fiel {
                    match choose(&p) {
                        Some(c) => {
                            println!("info nodes {} string valor {} posicional {:.1}", c.nodes, fmt_value(c.value), c.total);
                            println!("bestmove {}", c.mv.uci());
                        }
                        None => println!("bestmove 0000"),
                    }
                } else {
                    let (p, keys, stop, memory) = (p.clone(), keys.clone(), stop.clone(), memory.clone());
                    let limits = Limits::parse(&t, p.side);
                    // Shannon tem profundidade fixa: responde na hora, como o fiel.
                    infinite = t.contains(&"infinite") && !matches!(motor, Motor::Shannon(..));
                    thinking = Some(std::thread::spawn(move || {
                        let start = std::time::Instant::now();
                        let mut info = |o: &moderna::Outcome| {
                            let ms = start.elapsed().as_millis().max(1);
                            println!("info depth {} score {} nodes {} nps {} time {ms} pv {}",
                                o.depth, o.score, o.nodes, o.nodes as u128 * 1000 / ms, o.mv.uci());
                            if motor == Motor::Busca {
                                println!("info string valor W/B {:.4}", o.ratio);
                            }
                            io::stdout().flush().ok();
                        };
                        let o = motor.think(&p, &keys, limits, &mut memory.lock().unwrap(), &stop, &mut info);
                        // Em `go infinite` o UCI só aceita a resposta depois de `stop`.
                        while infinite && !stop.load(Relaxed) {
                            std::thread::sleep(std::time::Duration::from_millis(5));
                        }
                        println!("bestmove {}", o.map_or("0000".into(), |o| o.mv.uci()));
                        io::stdout().flush().ok();
                    }));
                }
            }
            Some("stop") => finish(&mut thinking, &stop),
            Some("quit") => {
                finish(&mut thinking, &stop);
                return;
            }
            _ => {}
        }
        io::stdout().flush().ok();
    }
    // A entrada acabou sem `quit` (um pipe): espera a resposta em curso, se ela tiver fim.
    if !infinite {
        if let Some(h) = thinking.take() {
            let _ = h.join();
        }
    }
}

// ---------- A partida de 1951 do livro ----------

const GAME_1951: [&str; 58] = [
    "e4", "e5", "Nc3", "Nf6", "d4", "Bb4", "Nf3", "d6", "Bd2", "Nc6", "d5", "Nd4", "h4", "Bg4", "a4", "Nxf3+",
    "gxf3", "Bh5", "Bb5+", "c6", "dxc6", "O-O", "cxb7", "Rb8", "Ba6", "Qa5", "Qe2", "Nd7", "Rg1", "Nc5", "Rg5", "Bg6",
    "Bb5", "Nxb7", "O-O-O", "Nc5", "Bc6", "Rfc8", "Bd5", "Bxc3", "Bxc3", "Qxa4", "Kd2", "Ne6", "Rg4", "Nd4", "Qd3",
    "Nb5", "Bb3", "Qa6", "Bc4", "Bh5", "Rg3", "Qa4", "Bxb5", "Qxb5", "Qxd6", "Rd8",
];

/// Aumento do valor posicional anotado por Turing (None onde ele não anotou).
const BOOK_PPV: [Option<&str>; 29] = [
    Some("4.2*"), Some("3.1*"), Some("2.6*"), Some("2.0"), Some("3.5*"), Some("0.2"), Some("1.1*"), Some("1.0*"), None,
    Some("2.4*"), None, None, Some("-1.5"), Some("0.6"), Some("1.2*"), None, Some("0.4"), Some("3.2*"), None, None,
    Some("0.7"), None, Some("-0.3"), None, None, None, None, None, None,
];

fn game_1951() {
    let mut p = Position::startpos();
    let mut agree = 0;
    println!("{:>3}  {:<8} {:>6}   {:<8} {:>6}  {}", "nº", "livro", "Δpos", "engine", "Δpos", "");
    for (i, pair) in GAME_1951.chunks(2).enumerate() {
        let book = parse_move(&mut p, pair[0]).unwrap_or_else(|| panic!("lance do livro ilegal: {}", pair[0]));
        let book_delta = turing::ppv_delta(&p, book);
        let c = choose(&p).unwrap();
        let eng = san(&mut p, c.mv);
        let same = c.mv == book;
        if same {
            agree += 1;
        }
        println!(
            "{:>3}. {:<8} {:>+6.1}   {:<8} {:>+6.1}  {}  (livro: {})",
            i + 1,
            pair[0],
            book_delta,
            eng,
            c.total - c.before,
            if same { "=" } else { "≠" },
            BOOK_PPV[i].unwrap_or("-")
        );
        p.make(book);
        if let Some(b) = pair.get(1) {
            let m = parse_move(&mut p, b).unwrap_or_else(|| panic!("lance do livro ilegal: {b}"));
            p.make(m);
        }
    }
    println!("\nA engine escolheu o lance do livro em {agree} de 29.");
}

/// Os aumentos que o próprio Turing anotou no livro.
const TURING_VALUES: [(usize, &str, f64); 16] = [
    (1, "e4", 4.2), (2, "Nc3", 3.1), (3, "d4", 2.6), (4, "Nf3", 2.0), (5, "Bd2", 3.5), (6, "d5", 0.2),
    (7, "h4", 1.1), (8, "a4", 1.0), (10, "Bb5+", 2.4), (13, "Ba6", -1.5), (14, "Qe2", 0.6),
    (15, "Rg1", 1.2), (17, "Bb5", 0.4), (18, "O-O-O", 3.2), (21, "Bxc3", 0.7), (23, "Rg4", -0.3),
];

/// As 29 posições com as brancas a jogar.
fn positions_1951() -> Vec<Position> {
    let mut p = Position::startpos();
    let mut v = Vec::new();
    for pair in GAME_1951.chunks(2) {
        v.push(p.clone());
        for s in pair {
            let m = parse_move(&mut p, s).unwrap();
            p.make(m);
        }
    }
    v
}

fn values() {
    let pos = positions_1951();
    let mut hits = 0;
    for &(n, mv, want) in &TURING_VALUES {
        let mut p = pos[n - 1].clone();
        let m = parse_move(&mut p, mv).unwrap();
        let got = turing::ppv_delta(&p, m);
        let ok = (got - want).abs() < 0.051;
        if ok {
            hits += 1;
        }
        println!("{n:>2}. {mv:<6} Turing {want:>+5.1}  nosso {got:>+5.1} {}", if ok { "=" } else { "" });
    }
    println!("{hits} de 16 valores iguais aos do livro");
}

// ---------- Comandos ----------

fn fen_arg(args: &[String]) -> Position {
    let fen = args.join(" ");
    if fen.is_empty() {
        return Position::startpos();
    }
    match Position::from_fen(&fen) {
        Ok(p) => p,
        Err(e) => {
            eprintln!("FEN inválida: {e}");
            std::process::exit(1)
        }
    }
}

fn show_move(args: &[String]) {
    let mut p = fen_arg(args);
    let Some(c) = choose(&p) else {
        println!("sem lances");
        return;
    };
    println!("{}  valor {}  posicional {:.1} ({:+.1})  nos {}", san(&mut p, c.mv), fmt_value(c.value), c.total, c.total - c.before, c.nodes);
    for t in &c.tied {
        println!("  {:<8} valor {:.5}  posicional {:.1}", san(&mut p, t.mv), t.value, t.total);
    }
}

/// f(P) e g(P) de Shannon para quem joga, com os peões fracos das brancas e das pretas.
fn shannon_terms(args: &[String]) {
    let mut p = fen_arg(args);
    let (w, b) = (shannon::weak_pawns(&p, WHITE), shannon::weak_pawns(&p, BLACK));
    println!("f {} g {} peoes {w} {b}", shannon::evaluate(&mut p), shannon::unstable(&p) as u8);
}

/// A engine contra ela mesma, a partir da posição inicial. Serve para comparar compiladores.
fn self_play(n: u32, motor: Motor) {
    let mut p = Position::startpos();
    // Sem sorteio, para os dois compiladores jogarem a mesma partida.
    let motor = if let Motor::Shannon(kind, _) = motor { Motor::Shannon(kind, 0) } else { motor };
    if motor != Motor::Fiel {
        let limits = Limits { depth: Some(if motor == Motor::Busca { 4 } else { 7 }), ..Default::default() };
        let (stop, mut keys, mut memory) = (AtomicBool::new(false), Vec::new(), Memory::new());
        for _ in 0..n {
            let Some(o) = motor.think(&p, &keys, limits, &mut memory, &stop, &mut |_| {}) else { break };
            println!("{} {} {}", o.mv.uci(), o.score, o.nodes);
            keys.push(moderna::hash(&p));
            p.make(o.mv);
        }
        println!("{}", p.to_fen());
        return;
    }
    for _ in 0..n {
        let Some(c) = choose(&p) else { break };
        println!("{} {:.5} {:.1} {}", c.mv.uci(), c.value, c.total, c.nodes);
        p.make(c.mv);
    }
    println!("{}", p.to_fen());
}

fn number(args: &[String], default: u32) -> u32 {
    match args.get(1) {
        Some(x) => x.parse().unwrap_or(default),
        None => default,
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = match args.first() {
        Some(a) => a.as_str(),
        None => "",
    };
    // `--motor busca|melhorada|shannon|shannon-a|shannon-melhorada`, ou um executável com esse final no nome.
    let program = std::env::args().next().unwrap_or_default();
    let motor = match args.iter().position(|a| a == "--motor").and_then(|i| args.get(i + 1)) {
        Some(m) => Motor::parse(m),
        None => Motor::parse(&program),
    };
    match cmd {
        "uci" => uci(motor),
        "perft" => {
            let d = number(&args, 4);
            let mut p = fen_arg(if args.len() > 2 { &args[2..] } else { &[] });
            println!("perft({d}) = {}", perft(&mut p, d));
        }
        "lance" => show_move(&args[1..]),
        "partida-1951" => game_1951(),
        "avaliar" => shannon_terms(&args[1..]),
        "valores" => values(),
        "sozinha" => self_play(number(&args, 60), motor),
        // Chamado por um programa (GUI), sem terminal: fala UCI direto.
        _ if !io::stdin().is_terminal() => uci(motor),
        _ => {
            let flag = |f: &str| args.iter().any(|a| a == f);
            let fen = args.iter().position(|a| a == "--fen").and_then(|i| args.get(i + 1).cloned());
            play(if flag("--pretas") { BLACK } else { WHITE }, fen, flag("--ascii"), motor)
        }
    }
}
