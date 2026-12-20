//! Solution notations and replay.
//!
//! The short one, for the command line: a solution is a string of `U D L R` moves for the selected snake; a digit
//! `1`-`9` selects a snake (1-based, in level order) and is not a move. With a
//! single snake the digits are omitted. Whitespace is ignored.
//! Example: `1RRU2LL1D` = snake 1 right, right, up; snake 2 left, left; snake 1 down.
//!
//! The one in solution files, as in the Breadbox archive (docs/014): an arrow is a
//! move, a coloured square selects the snake of that colour ([`format_arrows`]).
//! [`parse_for`] reads both.

use crate::level::{Dir, Level};
use crate::physics::{Outcome, Sim, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub snake: usize,
    pub dir: Dir,
}

/// Squares that select a snake, by colour index ([`Level::colour`]).
pub const SQUARES: [char; 5] = ['🟥', '🟩', '🟦', '🟨', '🟪'];

/// Arrows and squares on one line of a solution file.
const LINE: usize = 32;

/// Parse either notation. Squares need the level, see [`parse_for`].
pub fn parse(s: &str) -> Result<Vec<Move>, String> {
    parse_with(s, |_| Err("a coloured square needs the level it belongs to".into()))
}

/// Parse either notation for a level, whose snakes the coloured squares name.
pub fn parse_for(lv: &Level, s: &str) -> Result<Vec<Move>, String> {
    parse_with(s, |colour| {
        (0..lv.snakes.len()).find(|&i| lv.colour(i) == colour).ok_or_else(|| format!("{} has no {} snake", lv.name, SQUARES[colour]))
    })
}

fn parse_with(s: &str, snake_of: impl Fn(usize) -> Result<usize, String>) -> Result<Vec<Move>, String> {
    let mut snake = 0;
    let mut out = Vec::new();
    for c in s.chars() {
        if c.is_whitespace() {
            continue;
        }
        if let Some(d) = c.to_digit(10) {
            if d == 0 {
                return Err("snake numbers start at 1".into());
            }
            snake = d as usize - 1;
        } else if let Some(colour) = SQUARES.iter().position(|&q| q == c) {
            snake = snake_of(colour)?;
        } else if let Some(dir) = Dir::from_letter(c).or_else(|| Dir::from_arrow(c)) {
            out.push(Move { snake, dir });
        } else {
            return Err(format!("unexpected {c:?} in move string"));
        }
    }
    Ok(out)
}

pub fn format(moves: &[Move], n_snakes: usize) -> String {
    let mut s = String::new();
    let mut cur = usize::MAX;
    for m in moves {
        if n_snakes > 1 && m.snake != cur {
            s.push(char::from_digit(m.snake as u32 + 1, 10).unwrap());
            cur = m.snake;
        }
        s.push(m.dir.letter());
    }
    s
}

/// The notation of solution files: lines of arrows, a coloured square wherever the
/// snake changes (none in a level with one snake). A run of one snake's moves stays
/// on one line unless it is longer than a line.
pub fn format_arrows(lv: &Level, moves: &[Move]) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut used = LINE;
    for run in moves.chunk_by(|a, b| a.snake == b.snake) {
        let mut glyphs: Vec<char> = Vec::new();
        if lv.snakes.len() > 1 {
            glyphs.push(SQUARES[lv.colour(run[0].snake)]);
        }
        glyphs.extend(run.iter().map(|m| m.dir.arrow()));
        for part in glyphs.chunks(LINE) {
            let text = part.iter().map(char::to_string).collect::<Vec<_>>().join(" ");
            if used + part.len() <= LINE {
                let line = lines.last_mut().unwrap();
                line.push_str("  ");
                line.push_str(&text);
                used += part.len();
            } else {
                lines.push(text);
                used = part.len();
            }
        }
    }
    lines.join("\n")
}

#[derive(Debug)]
pub struct Replay {
    pub states: Vec<State>,
    pub won: bool,
}

/// Replay moves from the start. Fails on a refused or fatal move, or on a move
/// after the level is already won.
pub fn replay(lv: &Level, moves: &[Move]) -> Result<Replay, String> {
    let mut sim = Sim::new(lv);
    let mut st = sim.initial_state()?;
    let mut states = vec![st];
    let mut won = false;
    for (i, m) in moves.iter().enumerate() {
        if won {
            return Err(format!("move {} after the level was won", i + 1));
        }
        if m.snake >= lv.snakes.len() {
            return Err(format!("move {}: no snake {}", i + 1, m.snake + 1));
        }
        match sim.step(&st, m.snake, m.dir) {
            Outcome::Invalid => return Err(format!("move {} ({}{}) is refused", i + 1, m.snake + 1, m.dir.letter())),
            Outcome::Dead => return Err(format!("move {} ({}{}) kills a snake", i + 1, m.snake + 1, m.dir.letter())),
            Outcome::Moved(s) => st = s,
            Outcome::Won(s) => {
                st = s;
                won = true;
            }
        }
        states.push(st);
    }
    Ok(Replay { states, won })
}
