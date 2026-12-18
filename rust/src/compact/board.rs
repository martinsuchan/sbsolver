//! The rules of `physics::Sim`, worked in place, for levels without fruit and
//! portals (docs/013). `Sim` stays the reference: `tests/compact.rs` compares the
//! two move by move.
//!
//! `Sim::step` copies the state and stamps every object onto its grid for each
//! move it tries. Here one state is loaded once and all its moves are tried on it:
//! a refused move touches nothing, and a move that leaves everything supported
//! never writes to the grid.

use super::places::{GONE, MAX_CELLS, Places, Pos};
use crate::level::flag;
use crate::physics::MAX_OBJECTS;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    Refused,
    /// A snake died; the game undoes the move.
    Dead,
    /// The new state is in `Board::next`.
    Moved,
    Won,
}

/// Objects are named by slot; a set of them is a bit mask.
pub struct Board<'a> {
    p: &'a Places,
    /// Per cell: 0 = empty, else slot + 1. Mirrors `state` between moves.
    occ: Vec<u8>,
    state: Pos,
    /// After `Moved` or `Won`: the state the move led to.
    pub next: Pos,
    pushable: u32,
    /// In `state`: the objects there, those resting on something static, and what
    /// else each one stands on.
    alive: u32,
    grounded: u32,
    on: [u32; MAX_OBJECTS],
    /// As `Sim::bounds_hits`: must stay 0.
    pub bounds_hits: u64,
}

/// The lowest member of a set, taken out of it.
#[inline(always)]
fn pop(set: &mut u32) -> usize {
    let id = set.trailing_zeros() as usize;
    *set &= *set - 1;
    id
}

/// Everything held by `held`, directly or through other objects.
#[inline(always)]
fn spread(mut held: u32, on: &[u32; MAX_OBJECTS], alive: u32) -> u32 {
    loop {
        let before = held;
        let mut rest = alive & !held;
        while rest != 0 {
            let id = pop(&mut rest);
            if on[id] & held != 0 {
                held |= 1 << id;
            }
        }
        if held == before {
            return held;
        }
    }
}

impl<'a> Board<'a> {
    pub fn new(p: &'a Places) -> Board<'a> {
        let pushable = (0..p.objects).filter(|&i| p.kinds[p.kind_of[i]].pushable).fold(0, |m, i| m | 1 << i);
        Board {
            p,
            occ: vec![0; p.flags.len()],
            state: Pos::EMPTY,
            next: Pos::EMPTY,
            pushable,
            alive: 0,
            grounded: 0,
            on: [0; MAX_OBJECTS],
            bounds_hits: 0,
        }
    }

    /// An object's cells and how many there are (0 if it is gone).
    #[inline(always)]
    fn cells(&self, s: &Pos, id: usize) -> ([u16; MAX_CELLS], usize) {
        let place = self.p.place(s, id);
        let mut out = [0; MAX_CELLS];
        if place.cell == GONE {
            return (out, 0);
        }
        let k = &self.p.kinds[self.p.kind_of[id]];
        for (c, &o) in out.iter_mut().zip(&k.offsets[place.links as usize]) {
            *c = place.cell.wrapping_add_signed(o);
        }
        (out, k.cells)
    }

    #[inline(always)]
    fn stamp(&mut self, s: &Pos, id: usize, v: u8) {
        let (cells, n) = self.cells(s, id);
        for &c in &cells[..n] {
            self.occ[c as usize] = v;
        }
    }

    /// What these cells of object `id` stand on: something static, and which others.
    #[inline(always)]
    fn under(&self, id: usize, cells: &[u16]) -> (bool, u32) {
        let hold = if id < self.p.snakes { flag::WALL } else { flag::WALL | flag::SPIKE };
        let (mut f, mut on) = (0, 0);
        for &c in cells {
            let below = c as usize - self.p.w as usize;
            f |= self.p.flags[below];
            let o = self.occ[below];
            if o != 0 && o as usize != id + 1 {
                on |= 1 << (o - 1);
            }
        }
        (f & hold != 0, on)
    }

    /// Takes a settled state to try moves on.
    pub fn load(&mut self, s: &Pos) {
        let old = self.state;
        for id in 0..self.p.objects {
            self.stamp(&old, id, 0);
        }
        for id in 0..self.p.objects {
            self.stamp(s, id, id as u8 + 1);
        }
        self.state = *s;
        (self.alive, self.grounded) = (0, 0);
        for id in 0..self.p.objects {
            let (cells, n) = self.cells(s, id);
            if n != 0 {
                let (held, on) = self.under(id, &cells[..n]);
                self.alive |= 1 << id;
                self.grounded |= u32::from(held) << id;
                self.on[id] = on;
            }
        }
    }

    /// Moves the snake in slot `k` one cell in direction `d` (`Dir` order) and
    /// resolves everything that follows. The loaded state stays loaded.
    #[inline]
    pub fn step(&mut self, k: usize, d: usize) -> Outcome {
        let p = self.p;
        let head = self.state.at[k];
        if head == GONE {
            return Outcome::Refused;
        }
        let off = p.step[d];
        let target = (head as i32 + off) as usize;
        let me = k as u8 + 1;
        let there = self.occ[target];
        let f = p.flags[target];
        if f & (flag::WALL | flag::SPIKE | flag::DEAD | flag::BORDER) != 0 || there == me {
            self.bounds_hits += u64::from(f & flag::BORDER != 0);
            return Outcome::Refused;
        }
        let kind = &p.kinds[p.kind_of[k]];
        let (body, n) = self.cells(&self.state, k);
        let tail = body[n - 1] as usize;
        let mask = (kind.offsets.len() - 1) as u16;
        self.next = self.state;
        self.next.at[k] = target as u16;
        self.next.links[k] = ((self.state.links[k] << 2) | (d ^ 1) as u16) & mask;
        let mut entering = if target == p.goal as usize { Some((k, d < 2)) } else { None };

        if there == 0 {
            // Nothing is pushed. Only the snake's own support can change, and that of
            // what stands on the cell it leaves or enters. If all still holds, done.
            if entering.is_none() && self.still_held(k, &body[..n], target, tail) {
                return Outcome::Moved;
            }
            self.occ[tail] = 0;
            self.occ[target] = me;
            return self.settle(entering, 1 << k);
        }

        // Everything the move pushes, found from the target cell on.
        let first = there as usize - 1;
        if self.pushable >> first & 1 == 0 {
            return Outcome::Refused;
        }
        let mut pushed = 1u32 << first;
        let mut todo = pushed;
        while todo != 0 {
            let id = pop(&mut todo);
            let (cells, m) = self.cells(&self.state, id);
            for &c in &cells[..m] {
                let to = (c as i32 + off) as usize;
                let f = p.flags[to];
                if f & (flag::WALL | flag::SPIKE | flag::BORDER) != 0 {
                    self.bounds_hits += u64::from(f & flag::BORDER != 0);
                    return Outcome::Refused;
                }
                let o = self.occ[to];
                if o == 0 || pushed >> (o - 1) & 1 != 0 {
                    continue;
                }
                if o == me {
                    // Only the cell the tail leaves is free.
                    if to != tail {
                        return Outcome::Refused;
                    }
                    continue;
                }
                let bit = 1u32 << (o - 1);
                if self.pushable & bit == 0 {
                    return Outcome::Refused;
                }
                pushed |= bit;
                todo |= bit;
            }
        }
        let old = self.state;
        let mut rest = pushed;
        while rest != 0 {
            self.stamp(&old, pop(&mut rest), 0);
        }
        self.occ[tail] = 0;
        self.occ[target] = me;
        let mut rest = pushed;
        while rest != 0 {
            let id = pop(&mut rest);
            self.next.at[id] = (self.next.at[id] as i32 + off) as u16;
            let next = self.next;
            self.stamp(&next, id, id as u8 + 1);
            if id < p.snakes && next.at[id] == p.goal {
                entering = Some((id, d < 2));
            }
        }
        self.settle(entering, pushed | 1 << k)
    }

    /// For a move that pushes nothing: whether every object is still supported.
    /// `body` is the snake before the move; the grid has not been changed yet.
    #[inline(always)]
    fn still_held(&self, k: usize, body: &[u16], target: usize, tail: usize) -> bool {
        let w = self.p.w as usize;
        let me = k as u8 + 1;
        let bit = 1u32 << k;
        // The new body is the target cell and the old body without its tail.
        let (held, mut on_k) = self.under(k, &body[..body.len() - 1]);
        let below = target - w;
        let held = held || self.p.flags[below] & flag::WALL != 0;
        let o = self.occ[below];
        if o != 0 && o != me {
            on_k |= 1 << (o - 1);
        }
        let above_tail = self.occ[tail + w];
        let left = above_tail != 0 && above_tail != me && tail + w != target;
        if held && !left {
            return true;
        }
        let grounded = (self.grounded & !bit) | (u32::from(held) << k);
        let mut on = self.on;
        on[k] = on_k;
        let above_target = self.occ[target + w];
        if above_target != 0 && above_target != me {
            on[above_target as usize - 1] |= bit;
        }
        if left {
            // Does the object above the old tail cell still stand on the snake?
            let id = above_tail as usize - 1;
            let (cells, n) = self.cells(&self.state, id);
            let stands = cells[..n].iter().any(|&c| {
                let below = c as usize - w;
                below == target || (self.occ[below] == me && below != tail)
            });
            if !stands {
                on[id] &= !bit;
            }
        }
        spread(grounded, &on, self.alive) == self.alive
    }

    /// Goal exits and gravity until nothing changes. `entering` is the snake whose
    /// head has reached the goal and whether it came vertically. `moved` are the
    /// objects whose cells on the grid differ from `state`; afterwards they go back.
    fn settle(&mut self, mut entering: Option<(usize, bool)>, mut moved: u32) -> Outcome {
        let p = self.p;
        let mut s = self.next;
        let mut dead = false;
        loop {
            // Coming in sideways the snake leaves at once; vertically, once all is at rest.
            if let Some((id, false)) = entering {
                self.leave(&mut s, id);
                entering = None;
                continue;
            }
            let (mut alive, mut held) = (0u32, 0u32);
            let mut on = [0u32; MAX_OBJECTS];
            for id in 0..p.objects {
                let (cells, n) = self.cells(&s, id);
                if n == 0 {
                    continue;
                }
                alive |= 1 << id;
                let (ground, others) = self.under(id, &cells[..n]);
                // The open goal holds a snake by its head.
                let hangs = id < p.snakes && s.at[id] == p.goal;
                held |= u32::from(ground || hangs) << id;
                on[id] = others;
            }
            let mut falling = alive & !spread(held, &on, alive);
            if falling == 0 {
                if let Some((id, _)) = entering {
                    self.leave(&mut s, id);
                    entering = None;
                    continue;
                }
                break;
            }
            // What is already below deathY is lost, everything else falls by one cell.
            let mut movers = 0u32;
            while falling != 0 {
                let id = pop(&mut falling);
                moved |= 1 << id;
                let (cells, n) = self.cells(&s, id);
                if cells[..n].iter().any(|&c| p.flags[c as usize] & flag::DEAD != 0) {
                    dead |= id < p.snakes;
                    if dead {
                        break;
                    }
                    self.leave(&mut s, id);
                } else {
                    movers |= 1 << id;
                }
            }
            if dead {
                break;
            }
            let mut rest = movers;
            while rest != 0 {
                self.stamp(&s, pop(&mut rest), 0);
            }
            let mut rest = movers;
            while rest != 0 {
                let id = pop(&mut rest);
                s.at[id] = (s.at[id] as i32 - p.w) as u16;
                self.stamp(&s, id, id as u8 + 1);
                if id < p.snakes {
                    let (cells, n) = self.cells(&s, id);
                    dead |= cells[..n].iter().any(|&c| p.flags[c as usize] & flag::SPIKE != 0);
                    if s.at[id] == p.goal && entering.is_none() {
                        entering = Some((id, true));
                    }
                }
            }
            if dead {
                break;
            }
        }
        // Put the grid back.
        let mut rest = moved;
        while rest != 0 {
            self.stamp(&s, pop(&mut rest), 0);
        }
        let old = self.state;
        let mut rest = moved;
        while rest != 0 {
            let id = pop(&mut rest);
            self.stamp(&old, id, id as u8 + 1);
        }
        self.next = s;
        if dead {
            Outcome::Dead
        } else if s.at[..p.snakes].iter().all(|&h| h == GONE) {
            Outcome::Won
        } else {
            Outcome::Moved
        }
    }

    /// Takes an object off the board: into the goal, or below the level.
    fn leave(&mut self, s: &mut Pos, id: usize) {
        self.stamp(s, id, 0);
        s.at[id] = GONE;
        if id < self.p.snakes {
            s.links[id] = 0;
        }
    }
}
