//! Solution notation and replay.
//!
//! A solution is a string of `U D L R` moves for the selected snake; a digit
//! `1`-`9` selects a snake (1-based, in level order) and is not a move. With a
//! single snake the digits are omitted. Whitespace is ignored.
//! Example: `1RRU2LL1D` = snake 1 right, right, up; snake 2 left, left; snake 1 down.

use crate::level::{Dir, Level};
use crate::physics::{Outcome, Sim, State};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Move {
    pub snake: usize,
    pub dir: Dir,
}

pub fn parse(s: &str) -> Result<Vec<Move>, String> {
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
        } else if let Some(dir) = Dir::from_letter(c) {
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
