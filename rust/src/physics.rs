//! The game's rules: one snake move and everything it sets off (pushes, eating
//! and growth, falling, spikes, portals, the goal), until the board is resolved.
//!
//! Ported from the game's own logic (GridLogic, Snake, Portal, WormGoal, Spike,
//! Food, BoxLogic in Assembly-CSharp.dll); docs/001 lists the rules and docs/002
//! where this port deliberately simplifies the game's per-frame ordering.
//!
//! Object ids: snakes are `0..snakes.len()`, boxes follow.
//!
//! `State` is a fixed-size `Copy` value and `Sim` keeps its scratch buffers, so a
//! step does not allocate (docs/004).

use crate::level::{Cell, Dir, Level, flag};
use std::hash::{Hash, Hasher};

/// `State::recv` value for "no object".
pub const NO_OBJ: u8 = 0xFF;
pub const MAX_SNAKES: usize = 4;
/// Longest snake, including every fruit it could eat.
pub const MAX_LEN: usize = 32;
pub const MAX_BOXES: usize = 12;
pub const MAX_PORTALS: usize = 4;
pub const MAX_OBJECTS: usize = MAX_SNAKES + MAX_BOXES;

/// A snake's cells, head first; empty once it has left through the goal.
#[derive(Clone, Copy)]
pub struct Body {
    len: u8,
    cells: [Cell; MAX_LEN],
}

impl Body {
    pub const EMPTY: Body = Body { len: 0, cells: [0; MAX_LEN] };

    pub fn from_slice(c: &[Cell]) -> Body {
        assert!(c.len() <= MAX_LEN, "snake longer than {MAX_LEN}");
        let mut b = Body::EMPTY;
        b.cells[..c.len()].copy_from_slice(c);
        b.len = c.len() as u8;
        b
    }

    pub fn push(&mut self, c: Cell) {
        self.cells[self.len as usize] = c;
        self.len += 1;
    }

    pub fn clear(&mut self) {
        self.len = 0;
    }
}

impl std::ops::Deref for Body {
    type Target = [Cell];
    fn deref(&self) -> &[Cell] {
        &self.cells[..self.len as usize]
    }
}

impl std::ops::DerefMut for Body {
    fn deref_mut(&mut self) -> &mut [Cell] {
        &mut self.cells[..self.len as usize]
    }
}

impl PartialEq for Body {
    fn eq(&self, o: &Body) -> bool {
        **self == **o
    }
}

impl Eq for Body {}

impl Hash for Body {
    fn hash<H: Hasher>(&self, h: &mut H) {
        (**self).hash(h)
    }
}

impl std::fmt::Debug for Body {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_list().entries(self.iter()).finish()
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct State {
    n_snakes: u8,
    n_boxes: u8,
    n_portals: u8,
    snakes: [Body; MAX_SNAKES],
    /// Anchor cell; `None` once the box fell off the level.
    boxes: [Option<Cell>; MAX_BOXES],
    /// Bit i set: fruit i is still there.
    pub fruit: u64,
    /// Per portal: the object it is currently "receiving" (Portal.m_CurrentRecieving):
    /// an object that entered it and has not fully left yet is not teleported again.
    recv: [u8; MAX_PORTALS],
}

impl State {
    /// No snakes, boxes or receiving portals yet; sized for a level.
    pub fn blank(n_snakes: usize, n_boxes: usize, n_portals: usize) -> State {
        assert!(n_snakes <= MAX_SNAKES && n_boxes <= MAX_BOXES && n_portals <= MAX_PORTALS);
        State {
            n_snakes: n_snakes as u8,
            n_boxes: n_boxes as u8,
            n_portals: n_portals as u8,
            snakes: [Body::EMPTY; MAX_SNAKES],
            boxes: [None; MAX_BOXES],
            fruit: 0,
            recv: [NO_OBJ; MAX_PORTALS],
        }
    }

    /// The level's start as placed in the editor (before it settles; nothing received).
    pub fn raw_start(lv: &Level) -> State {
        let mut st = State::blank(lv.snakes.len(), lv.boxes.len(), lv.portals.len());
        for (i, s) in lv.snakes.iter().enumerate() {
            st.snakes[i] = Body::from_slice(&s.body);
        }
        for (i, b) in lv.boxes.iter().enumerate() {
            st.boxes[i] = Some(b.start);
        }
        st.fruit = if lv.fruits.len() == 64 { u64::MAX } else { (1u64 << lv.fruits.len()) - 1 };
        st
    }

    pub fn snakes(&self) -> &[Body] {
        &self.snakes[..self.n_snakes as usize]
    }

    pub fn snakes_mut(&mut self) -> &mut [Body] {
        &mut self.snakes[..self.n_snakes as usize]
    }

    pub fn boxes(&self) -> &[Option<Cell>] {
        &self.boxes[..self.n_boxes as usize]
    }

    pub fn boxes_mut(&mut self) -> &mut [Option<Cell>] {
        &mut self.boxes[..self.n_boxes as usize]
    }

    pub fn recv(&self) -> &[u8] {
        &self.recv[..self.n_portals as usize]
    }

    pub fn recv_mut(&mut self) -> &mut [u8] {
        &mut self.recv[..self.n_portals as usize]
    }

    pub fn alive_snakes(&self) -> usize {
        self.snakes().iter().filter(|s| !s.is_empty()).count()
    }

    pub fn is_won(&self) -> bool {
        self.fruit == 0 && self.alive_snakes() == 0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// The game refuses the move; nothing changes.
    Invalid,
    /// A snake died (spike, fell below deathY); the game undoes the whole move.
    Dead,
    Moved(State),
    Won(State),
}

enum Step {
    Invalid,
    Dead,
    Ok,
}

/// Simulator with reusable scratch space. Not thread-safe; use one per thread.
pub struct Sim<'a> {
    pub lv: &'a Level,
    /// Per cell: 0 = empty, else object id + 1. Always mirrors the state being simulated.
    occ: Vec<u8>,
    pending_teleports: Vec<(usize, usize, i32)>,
    /// Snake entering the open goal and whether it entered vertically.
    sucking: Option<(usize, bool)>,
    dead: bool,
    /// Moves that touched the grid border: the margin was too small (should stay 0).
    pub bounds_hits: u64,
    /// Situations the port does not model (see docs/002); such moves are refused.
    pub quirks: u64,
    buf_a: Vec<Cell>,
    buf_b: Vec<Cell>,
    buf_c: Vec<Cell>,
    standing: Vec<(u8, u8)>,
}

/// Ids of the set bits of an object mask, ascending.
fn bits(mut m: u32) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if m == 0 {
            return None;
        }
        let i = m.trailing_zeros() as usize;
        m &= m - 1;
        Some(i)
    })
}

impl<'a> Sim<'a> {
    pub fn new(lv: &'a Level) -> Sim<'a> {
        assert!(lv.snakes.len() <= MAX_SNAKES, "more than {MAX_SNAKES} snakes");
        assert!(lv.boxes.len() <= MAX_BOXES, "more than {MAX_BOXES} boxes");
        assert!(lv.portals.len() <= MAX_PORTALS, "more than {MAX_PORTALS} portals");
        assert!(lv.max_len <= MAX_LEN, "snakes can grow longer than {MAX_LEN}");
        Sim {
            lv,
            occ: vec![0; lv.flags.len()],
            pending_teleports: Vec::new(),
            sucking: None,
            dead: false,
            bounds_hits: 0,
            quirks: 0,
            buf_a: Vec::with_capacity(MAX_LEN),
            buf_b: Vec::with_capacity(MAX_LEN),
            buf_c: Vec::with_capacity(MAX_LEN * MAX_OBJECTS),
            standing: Vec::with_capacity(64),
        }
    }

    /// The level's start, settled the way the game settles it on load.
    pub fn initial_state(&mut self) -> Result<State, String> {
        let lv = self.lv;
        let mut st = State::raw_start(lv);
        // Portal.LoadDone: a portal starts out receiving the snake that covers it.
        for (p, portal) in lv.portals.iter().enumerate() {
            if let Some(s) = st.snakes().iter().position(|b| b.contains(&portal.cell)) {
                st.recv[p] = s as u8;
            }
        }
        self.reset();
        self.place_all(&st);
        let r = self.resolve(&mut st);
        self.unplace_all(&st);
        match r {
            Step::Ok => Ok(st),
            Step::Dead => Err("a snake dies while the level settles".into()),
            Step::Invalid => Err("the level does not settle".into()),
        }
    }

    /// Move snake `k` one cell in `d` and resolve everything that follows.
    pub fn step(&mut self, st0: &State, k: usize, d: Dir) -> Outcome {
        if st0.snakes[k].is_empty() {
            return Outcome::Invalid;
        }
        let mut st = *st0;
        self.reset();
        self.place_all(&st);
        let r = self.step_inner(&mut st, k, d);
        self.unplace_all(&st);
        match r {
            Step::Invalid => Outcome::Invalid,
            Step::Dead => Outcome::Dead,
            Step::Ok if st.is_won() => Outcome::Won(st),
            Step::Ok => Outcome::Moved(st),
        }
    }

    fn reset(&mut self) {
        self.pending_teleports.clear();
        self.sucking = None;
        self.dead = false;
    }

    fn is_snake(&self, id: usize) -> bool {
        id < self.lv.snakes.len()
    }

    fn pushable(&self, id: usize) -> bool {
        // Every snake's DynamicOccupier has m_Pushable set.
        self.is_snake(id) || self.lv.boxes[id - self.lv.snakes.len()].pushable
    }

    fn fruit_present(&self, st: &State, c: Cell) -> bool {
        self.lv.flags[c as usize] & flag::FRUIT != 0 && st.fruit >> self.lv.fruit_at[c as usize] & 1 != 0
    }

    /// Cells of object `id` (empty if it is gone).
    fn cells_into(&self, st: &State, id: usize, out: &mut Vec<Cell>) {
        out.clear();
        let ns = self.lv.snakes.len();
        if id < ns {
            out.extend_from_slice(&st.snakes[id]);
        } else if let Some(a) = st.boxes[id - ns] {
            out.extend(self.lv.boxes[id - ns].offsets.iter().map(|&o| (a as i32 + o) as Cell));
        }
    }

    fn alive(&self, st: &State, id: usize) -> bool {
        let ns = self.lv.snakes.len();
        if id < ns { !st.snakes[id].is_empty() } else { st.boxes[id - ns].is_some() }
    }

    fn place(&mut self, cells: &[Cell], id: usize) {
        for &c in cells {
            self.occ[c as usize] = id as u8 + 1;
        }
    }

    fn unplace(&mut self, cells: &[Cell]) {
        for &c in cells {
            self.occ[c as usize] = 0;
        }
    }

    fn place_object(&mut self, st: &State, id: usize) {
        let mut buf = std::mem::take(&mut self.buf_a);
        self.cells_into(st, id, &mut buf);
        self.place(&buf, id);
        self.buf_a = buf;
    }

    fn unplace_object(&mut self, st: &State, id: usize) {
        let mut buf = std::mem::take(&mut self.buf_a);
        self.cells_into(st, id, &mut buf);
        self.unplace(&buf);
        self.buf_a = buf;
    }

    fn place_all(&mut self, st: &State) {
        for id in 0..self.lv.n_objects() {
            self.place_object(st, id);
        }
    }

    fn unplace_all(&mut self, st: &State) {
        for id in 0..self.lv.n_objects() {
            self.unplace_object(st, id);
        }
    }

    /// Shift a whole object by a cell offset, in the state only.
    fn shift_object(&self, st: &mut State, id: usize, off: i32) {
        let ns = self.lv.snakes.len();
        if id < ns {
            for c in st.snakes[id].iter_mut() {
                *c = (*c as i32 + off) as Cell;
            }
        } else if let Some(a) = st.boxes[id - ns].as_mut() {
            *a = (*a as i32 + off) as Cell;
        }
    }

    /// Notifications for object `id`, which moved uniformly by `off`.
    fn after_shift(&mut self, st: &mut State, id: usize, off: i32) {
        let mut new = std::mem::take(&mut self.buf_a);
        let mut old = std::mem::take(&mut self.buf_b);
        self.cells_into(st, id, &mut new);
        old.clear();
        old.extend(new.iter().map(|&c| (c as i32 - off) as Cell));
        let from = if self.is_snake(id) { Some(old[0]) } else { None };
        self.after_move(st, id, &old, &new, from, None);
        self.buf_a = new;
        self.buf_b = old;
    }

    /// Object leaves the board (into the goal, or a box falling off the level).
    fn remove(&mut self, st: &mut State, id: usize) {
        self.unplace_object(st, id);
        let ns = self.lv.snakes.len();
        if id < ns {
            st.snakes[id].clear();
        } else {
            st.boxes[id - ns] = None;
        }
        // The game keeps a stale reference here; for every rule it behaves like "none".
        for r in st.recv_mut() {
            if *r as usize == id {
                *r = NO_OBJ;
            }
        }
    }

    fn step_inner(&mut self, st: &mut State, k: usize, d: Dir) -> Step {
        let lv = self.lv;
        let off = lv.offset(d);
        let body = st.snakes[k];
        let n = body.len();
        let head = body[0];
        let target = (head as i32 + off) as Cell;
        // Snake.Move: the head may not enter any cell of its own body, tail included.
        if body.contains(&target) {
            return Step::Invalid;
        }
        // GridLogic.TryMoveNewShape: nor go to y <= deathY.
        if lv.flags[target as usize] & flag::DEAD != 0 {
            return Step::Invalid;
        }
        let mut new_body = Body::EMPTY;
        new_body.push(target);
        for &c in &body[..n - 1] {
            new_body.push(c);
        }

        // MayMoveToCellNewShapeImpl: collect everything pushed; any wall, spike or
        // unpushable object in the way refuses the move. Fruit stops pushed objects
        // but not the moving snake (it eats it).
        let mut set: u32 = 1 << k;
        let mut order = [0u8; MAX_OBJECTS];
        let mut n_set = 1;
        order[0] = k as u8;
        for &c in new_body.iter() {
            let f = lv.flags[c as usize];
            if f & flag::BORDER != 0 {
                self.bounds_hits += 1;
                return Step::Invalid;
            }
            if f & (flag::WALL | flag::SPIKE) != 0 {
                return Step::Invalid;
            }
            let o = self.occ[c as usize];
            if o != 0 && (o - 1) as usize != k {
                let o = (o - 1) as usize;
                if !self.pushable(o) {
                    return Step::Invalid;
                }
                if set >> o & 1 == 0 {
                    set |= 1 << o;
                    order[n_set] = o as u8;
                    n_set += 1;
                }
            }
        }
        let mut buf = std::mem::take(&mut self.buf_a);
        let mut i = 1;
        while i < n_set {
            let o = order[i] as usize;
            self.cells_into(st, o, &mut buf);
            for &c in &buf {
                let c2 = (c as i32 + off) as Cell;
                let f = lv.flags[c2 as usize];
                if f & flag::BORDER != 0 {
                    self.bounds_hits += 1;
                    self.buf_a = buf;
                    return Step::Invalid;
                }
                if f & (flag::WALL | flag::SPIKE) != 0 || self.fruit_present(st, c2) {
                    self.buf_a = buf;
                    return Step::Invalid;
                }
                let p = self.occ[c2 as usize];
                if p != 0 && (p - 1) as usize != k {
                    let p = (p - 1) as usize;
                    if !self.pushable(p) {
                        self.buf_a = buf;
                        return Step::Invalid;
                    }
                    if set >> p & 1 == 0 {
                        set |= 1 << p;
                        order[n_set] = p as u8;
                        n_set += 1;
                    }
                }
            }
            i += 1;
        }
        self.buf_a = buf;
        let pushed = set & !(1 << k);
        // The moved objects' new cells must not overlap.
        if pushed != 0 {
            let mut all = std::mem::take(&mut self.buf_c);
            let mut tmp = std::mem::take(&mut self.buf_a);
            all.clear();
            all.extend_from_slice(&new_body);
            for o in bits(pushed) {
                self.cells_into(st, o, &mut tmp);
                all.extend(tmp.iter().map(|&c| (c as i32 + off) as Cell));
            }
            all.sort_unstable();
            let overlap = all.windows(2).any(|w| w[0] == w[1]);
            self.buf_c = all;
            self.buf_a = tmp;
            if overlap {
                return Step::Invalid;
            }
        }

        // Apply: pushed objects first, then the snake (TryMoveNewShape order).
        for o in bits(pushed) {
            self.unplace_object(st, o);
        }
        self.unplace(&body);
        for o in bits(pushed) {
            self.shift_object(st, o, off);
        }
        st.snakes[k] = new_body;
        for o in bits(pushed) {
            self.place_object(st, o);
        }
        self.place(&new_body, k);
        for o in bits(pushed) {
            self.after_shift(st, o, off);
        }
        self.after_move(st, k, &body, &new_body, Some(head), None);

        // Snake.PerformMove: eat the fruit under the new head; Snake.Grow then adds a
        // segment where the tail was before the move.
        if self.fruit_present(st, target) {
            st.fruit &= !(1u64 << lv.fruit_at[target as usize]);
            let tail = body[n - 1];
            if self.occ[tail as usize] != 0 {
                // Something was pushed into the vacated tail cell; the game would overlap.
                self.quirks += 1;
                return Step::Invalid;
            }
            let old = st.snakes[k];
            st.snakes[k].push(tail);
            self.occ[tail as usize] = k as u8 + 1;
            let new = st.snakes[k];
            self.after_move(st, k, &old, &new, Some(target), Some(tail));
        }
        self.resolve(st)
    }

    /// Cell-entered / cell-left notifications for an object that moved from `old`
    /// to `new` (spike, goal, portals). `head_from` is where a snake's head was.
    /// `grown_tail` marks the cell a growing snake gained (entered with no origin).
    fn after_move(
        &mut self,
        st: &mut State,
        id: usize,
        old: &[Cell],
        new: &[Cell],
        head_from: Option<Cell>,
        grown_tail: Option<Cell>,
    ) {
        let lv = self.lv;
        if self.is_snake(id) {
            // Spike.Entered: a snake entering a spike cell dies.
            if new.iter().any(|&c| lv.flags[c as usize] & flag::SPIKE != 0) {
                self.dead = true;
            }
            // WormGoal.Entered: the head entering the open goal starts the exit.
            if let Some(g) = lv.goal {
                if st.fruit == 0 && new[0] == g && self.sucking.is_none() {
                    let vertical = head_from.is_some_and(|f| (f as i32 / lv.w) != (g as i32 / lv.w));
                    self.sucking = Some((id, vertical));
                }
            }
        }
        for p in 0..lv.portals.len() {
            let pc = lv.portals[p].cell;
            let in_new = new.contains(&pc);
            // Portal.Left: an object no longer covering the portal releases it
            // (whichever object it was receiving).
            if !in_new && old.contains(&pc) && st.recv[p] != NO_OBJ {
                st.recv[p] = NO_OBJ;
            }
            if in_new {
                if st.recv[p] as usize == id {
                    continue;
                }
                if grown_tail == Some(pc) {
                    st.recv[p] = id as u8;
                    continue;
                }
                // Portal.Entered: teleport if the paired portal can take the whole
                // object, placed so that the entering cell lands on the exit.
                let shift = lv.portals[lv.portals[p].exit].cell as i32 - pc as i32;
                if self.accommodates(st, id, new, shift) {
                    self.pending_teleports.push((p, id, shift));
                } else {
                    st.recv[p] = id as u8;
                }
            }
        }
    }

    /// Portal.Accomodates / GridLogic.MayOccupy: no static or dynamic object other
    /// than `id` in any shifted cell.
    fn accommodates(&mut self, st: &State, id: usize, cells: &[Cell], shift: i32) -> bool {
        for &c in cells {
            let t = (c as i32 + shift) as Cell;
            let f = self.lv.flags[t as usize];
            if f & flag::BORDER != 0 {
                self.bounds_hits += 1;
                return false;
            }
            if f & (flag::WALL | flag::SPIKE) != 0 || self.fruit_present(st, t) {
                return false;
            }
            let o = self.occ[t as usize];
            if o != 0 && (o - 1) as usize != id {
                return false;
            }
        }
        true
    }

    /// GridLogic.Update after a move: teleports, goal exits and gravity, until
    /// nothing changes any more.
    fn resolve(&mut self, st: &mut State) -> Step {
        let lv = self.lv;
        loop {
            if self.dead {
                return Step::Dead;
            }
            if !self.pending_teleports.is_empty() {
                let list = std::mem::take(&mut self.pending_teleports);
                for &(p, id, shift) in &list {
                    if !self.alive(st, id) {
                        continue;
                    }
                    let exit = lv.portals[p].exit;
                    // Portal.Grab: the exit receives the object, then it moves there.
                    st.recv[exit] = id as u8;
                    self.unplace_object(st, id);
                    self.shift_object(st, id, shift);
                    let mut new = std::mem::take(&mut self.buf_a);
                    self.cells_into(st, id, &mut new);
                    let blocked = new.iter().any(|&c| self.occ[c as usize] != 0);
                    self.buf_a = new;
                    if blocked {
                        self.quirks += 1;
                        return Step::Invalid;
                    }
                    self.place_object(st, id);
                    self.after_shift(st, id, shift);
                }
                // Keep the list's allocation; teleports queued meanwhile follow.
                let mut list = list;
                list.clear();
                list.append(&mut self.pending_teleports);
                self.pending_teleports = list;
                continue;
            }
            // A horizontal entry is sucked in at once and freezes everything else;
            // a vertical one waits until the board has settled.
            if let Some((s, false)) = self.sucking {
                self.remove(st, s);
                self.sucking = None;
                continue;
            }
            let falling = self.falling(st);
            if falling == 0 {
                if let Some((s, true)) = self.sucking {
                    self.remove(st, s);
                    self.sucking = None;
                    continue;
                }
                return Step::Ok;
            }
            // ApplyGravity: an unsupported object already at y <= deathY is killed.
            let mut movers = 0u32;
            let mut buf = std::mem::take(&mut self.buf_a);
            for id in bits(falling) {
                self.cells_into(st, id, &mut buf);
                if buf.iter().any(|&c| lv.flags[c as usize] & flag::DEAD != 0) {
                    if self.is_snake(id) {
                        self.buf_a = buf;
                        return Step::Dead;
                    }
                    self.remove(st, id);
                } else {
                    movers |= 1 << id;
                }
            }
            self.buf_a = buf;
            for id in bits(movers) {
                self.unplace_object(st, id);
            }
            for id in bits(movers) {
                self.shift_object(st, id, -lv.w);
            }
            for id in bits(movers) {
                let mut new = std::mem::take(&mut self.buf_a);
                self.cells_into(st, id, &mut new);
                if new.iter().any(|&c| lv.flags[c as usize] & flag::BORDER != 0) {
                    self.bounds_hits += 1;
                }
                self.place(&new, id);
                self.buf_a = new;
            }
            for id in bits(movers) {
                self.after_shift(st, id, -lv.w);
            }
        }
    }

    /// GridLogic.ApplyGravity / FindSupportingFall: the objects (as a bit mask)
    /// with no support chain down to something static.
    fn falling(&mut self, st: &State) -> u32 {
        let lv = self.lv;
        let mut alive = 0u32;
        let mut supported = 0u32;
        self.standing.clear();
        let goal_open = st.fruit == 0;
        let mut cells = std::mem::take(&mut self.buf_c);
        for id in 0..lv.n_objects() {
            if !self.alive(st, id) {
                continue;
            }
            alive |= 1 << id;
            self.cells_into(st, id, &mut cells);
            let snake = self.is_snake(id);
            if snake && goal_open && Some(cells[0]) == lv.goal {
                supported |= 1 << id;
                continue;
            }
            for &c in &cells {
                let b = (c as i32 - lv.w) as Cell;
                if cells.contains(&b) {
                    continue;
                }
                let f = lv.flags[b as usize];
                if f & flag::BORDER != 0 {
                    self.bounds_hits += 1;
                    supported |= 1 << id;
                }
                // Walls and fruit hold everything; spikes hold everything but snakes.
                if f & flag::WALL != 0 || self.fruit_present(st, b) || (f & flag::SPIKE != 0 && !snake) {
                    supported |= 1 << id;
                }
                let o = self.occ[b as usize];
                if o != 0 && (o - 1) as usize != id {
                    self.standing.push((id as u8, o - 1));
                }
            }
        }
        self.buf_c = cells;
        let mut changed = true;
        while changed {
            changed = false;
            for &(a, b) in &self.standing {
                if supported >> b & 1 != 0 && supported >> a & 1 == 0 {
                    supported |= 1 << a;
                    changed = true;
                }
            }
        }
        alive & !supported
    }
}

/// Render a state as text (game y up), cropped to the level content plus a frame.
pub fn render(lv: &Level, st: &State) -> String {
    let (mut x0, mut y0, mut x1, mut y1) = lv.content_bounds();
    let mut objs: Vec<(char, Vec<Cell>)> = Vec::new();
    for (i, b) in st.snakes().iter().enumerate() {
        if !b.is_empty() {
            let letter = ['R', 'G', 'B', 'Y', 'P'][lv.colour(i)];
            objs.push((letter, b.to_vec()));
        }
    }
    for (i, b) in st.boxes().iter().enumerate() {
        if let Some(a) = b {
            let digit = char::from_digit(((i % 9) + 1) as u32, 10).unwrap();
            objs.push((digit, lv.boxes[i].offsets.iter().map(|&o| (*a as i32 + o) as Cell).collect()));
        }
    }
    for (_, cells) in &objs {
        for &c in cells {
            let (x, y) = lv.xy(c);
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    x0 -= 1;
    x1 += 1;
    y1 += 1;
    y0 = y0.min((lv.death_y.floor() as i32) + 1) - 1;
    let mut out = String::new();
    for y in (y0..=y1).rev() {
        for x in x0..=x1 {
            if x < lv.ox || y < lv.oy || x >= lv.ox + lv.w || y >= lv.oy + lv.h {
                out.push(' ');
                continue;
            }
            let c = lv.cell(x, y);
            let mut ch = '.';
            let f = lv.flags[c as usize];
            if f & flag::DEAD != 0 {
                ch = '~';
            }
            if f & flag::WALL != 0 {
                ch = '#';
            }
            if f & flag::SPIKE != 0 {
                ch = '^';
            }
            if f & flag::GOAL != 0 {
                ch = if st.fruit == 0 { '@' } else { '%' };
            }
            if f & flag::PORTAL != 0 {
                ch = 'O';
            }
            if f & flag::FRUIT != 0 && st.fruit >> lv.fruit_at[c as usize] & 1 != 0 {
                ch = 'o';
            }
            for (letter, cells) in &objs {
                if let Some(pos) = cells.iter().position(|&q| q == c) {
                    ch = if letter.is_ascii_uppercase() && pos > 0 { letter.to_ascii_lowercase() } else { *letter };
                }
            }
            out.push(ch);
        }
        out.push('\n');
    }
    out
}
