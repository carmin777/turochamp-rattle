mod board;
mod turing;

use board::*;
use std::io::{self, BufRead, IsTerminal, Write};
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
    if v >= MATE / 2.0 {
        format!("mate em {}", ((MATE - v) as i64 + 1) / 2)
    } else if v <= -MATE / 2.0 {
        format!("leva mate em {}", ((v + MATE) as i64) / 2)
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

fn pgn(sans: &[String], start_black: bool, first_no: u32, result: &str, human_white: bool) -> String {
    let (w, b) = if human_white { ("Você", "Turochamp") } else { ("Turochamp", "Você") };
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

fn play(human: u8, fen: Option<String>, ascii: bool) {
    let mut p = match fen {
        Some(f) => Position::from_fen(&f).unwrap_or_else(|e| {
            eprintln!("FEN inválida: {e}");
            std::process::exit(1)
        }),
        None => Position::startpos(),
    };
    let start = p.clone();
    let mut hist: Vec<Undo> = Vec::new();
    let mut sans: Vec<String> = Vec::new();
    let mut keys = vec![p.key()];
    let stdin = io::stdin();
    println!("Turochamp — as regras de xadrez de Alan Turing (1948).");
    println!("Você joga de {}. Lances: e2e4, Nf3, exd5, O-O. Digite 'ajuda' para os comandos.", if human == WHITE { "brancas" } else { "pretas" });

    loop {
        draw(&p, human == WHITE, ascii, hist.last().map(|u| u.mv));
        if let Some((msg, res)) = game_over(&mut p, &keys) {
            println!("{msg}\n\n{}", pgn(&sans, start.side == BLACK, start.fullmove, res, human == WHITE));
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
                    println!("\n{}", pgn(&sans, start.side == BLACK, start.fullmove, "*", human == WHITE));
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
                    println!("{}", pgn(&sans, start.side == BLACK, start.fullmove, "*", human == WHITE));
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
            print!("Turochamp pensando...");
            io::stdout().flush().ok();
            let t = std::time::Instant::now();
            let c = choose(&p).expect("sem lances");
            let s = san(&mut p, c.mv);
            print!("\r");
            println!(
                "Turochamp: {s}   (valor {}, posicional {:+.1}, {} empatados no valor, {} posições, {:.2}s)",
                fmt_value(c.value),
                c.total - c.before,
                c.tied.len(),
                c.nodes,
                t.elapsed().as_secs_f64()
            );
            sans.push(s);
            hist.push(p.make(c.mv));
            keys.push(p.key());
        }
    }
}

// ---------- UCI ----------

fn uci() {
    let stdin = io::stdin();
    let mut p = Position::startpos();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let t: Vec<&str> = line.split_whitespace().collect();
        match t.first().copied() {
            Some("uci") => {
                println!("id name Turochamp (Turing 1948)");
                println!("id author Alan Turing; implementacao em Rattle");
                println!("uciok");
            }
            Some("isready") => println!("readyok"),
            Some("ucinewgame") => p = Position::startpos(),
            Some("position") => {
                let mi = t.iter().position(|&x| x == "moves");
                let head = &t[1..mi.unwrap_or(t.len())];
                p = if head.first() == Some(&"fen") {
                    match Position::from_fen(&head[1..].join(" ")) {
                        Ok(x) => x,
                        Err(_) => continue,
                    }
                } else {
                    Position::startpos()
                };
                if let Some(i) = mi {
                    for mv in &t[i + 1..] {
                        match parse_move(&mut p, mv) {
                            Some(m) => {
                                p.make(m);
                            }
                            None => break,
                        }
                    }
                }
            }
            Some("go") => match choose(&p) {
                Some(c) => {
                    println!("info nodes {} string valor {} posicional {:.1}", c.nodes, fmt_value(c.value), c.total);
                    println!("bestmove {}", c.mv.uci());
                }
                None => println!("bestmove 0000"),
            },
            Some("quit") => break,
            _ => {}
        }
        io::stdout().flush().ok();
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

/// A engine contra ela mesma, a partir da posição inicial. Serve para comparar compiladores.
fn self_play(n: u32) {
    let mut p = Position::startpos();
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
    match cmd {
        "uci" => uci(),
        "perft" => {
            let d = number(&args, 4);
            let mut p = fen_arg(if args.len() > 2 { &args[2..] } else { &[] });
            println!("perft({d}) = {}", perft(&mut p, d));
        }
        "lance" => show_move(&args[1..]),
        "partida-1951" => game_1951(),
        "valores" => values(),
        "sozinha" => self_play(number(&args, 60)),
        // Chamado por um programa (GUI), sem terminal: fala UCI direto.
        _ if !io::stdin().is_terminal() => uci(),
        _ => {
            let flag = |f: &str| args.iter().any(|a| a == f);
            let fen = args.iter().position(|a| a == "--fen").and_then(|i| args.get(i + 1).cloned());
            play(if flag("--pretas") { BLACK } else { WHITE }, fen, flag("--ascii"))
        }
    }
}
