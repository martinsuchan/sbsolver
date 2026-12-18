//! Where the snakes and boxes of a level can rest, and numberings of those places
//! that turn a whole state into one integer (docs/013).
//!
//! Objects stand in *slots*: the snakes sorted by length, then the boxes sorted by
//! kind. Interchangeable objects are one [`Kind`] and hold neighbouring slots; a
//! state stores them as a sorted set (docs/010).

use crate::level::{Level, flag};
use crate::physics::{MAX_OBJECTS, MAX_SNAKES, State};
use std::collections::VecDeque;
use std::sync::OnceLock;

/// `Pos::at` of a snake that has left or a box that has fallen off the level.
pub const GONE: u16 = u16::MAX;
/// Most cells one object may have.
pub const MAX_CELLS: usize = 12;
/// Longest snake. The tables hold an entry for every cell and body shape.
pub const MAX_SNAKE: usize = 8;
/// No number of moves gets there.
pub const NEVER: u8 = u8::MAX;

const SOLID: u8 = flag::WALL | flag::SPIKE | flag::BORDER;

/// Where every object stands, by slot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pos {
    /// A snake's head or a box's anchor.
    pub at: [u16; MAX_OBJECTS],
    /// A snake's body: 2 bits per link, the direction (`Dir`) from one cell to the
    /// next, the link at the head lowest.
    pub links: [u16; MAX_SNAKES],
}

impl Pos {
    pub const EMPTY: Pos = Pos { at: [GONE; MAX_OBJECTS], links: [0; MAX_SNAKES] };
}

/// One object's position. A box has no links.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    pub cell: u16,
    pub links: u16,
}

/// A set of interchangeable objects: snakes of one length, or identical boxes.
pub struct Kind {
    pub snake: bool,
    pub pushable: bool,
    /// Cells of one object.
    pub cells: usize,
    /// Its slots are `first..first + count`.
    pub first: usize,
    pub count: usize,
    /// By link code (a box has only code 0): every cell relative to `Place::cell`.
    pub offsets: Vec<[i16; MAX_CELLS]>,
    /// By link code: a dense number, or `u32::MAX` for a body that crosses itself.
    shape_of: Vec<u32>,
    shapes: usize,
    /// Every place an object of this kind can rest in.
    pub places: Vec<Place>,
    /// Made when first needed; the same for every goal.
    graph: OnceLock<Graph>,
}

impl Kind {
    /// Index of a place into a table over all cells and shapes.
    #[inline(always)]
    fn index(&self, p: Place) -> usize {
        p.cell as usize * self.shapes + self.shape_of[p.links as usize] as usize
    }

    fn cells_at(&self, p: Place) -> impl Iterator<Item = usize> + Clone + '_ {
        self.offsets[p.links as usize][..self.cells].iter().map(move |&o| (p.cell as i32 + o as i32) as usize)
    }
}

/// What a search looks for.
#[derive(Clone, Copy, Debug)]
pub enum Goal {
    /// Every snake has left.
    Exit,
    /// This very state.
    State(Pos),
}

/// The level as the compact search sees it.
pub struct Places {
    pub w: i32,
    /// Cell offsets of the four directions, in `Dir` order.
    pub step: [i32; 4],
    pub flags: Vec<u8>,
    /// `GONE` if the level has no goal.
    pub goal: u16,
    pub snakes: usize,
    pub objects: usize,
    pub kinds: Vec<Kind>,
    pub kind_of: [usize; MAX_OBJECTS],
    /// Per slot: the level's snake or box that stands in it.
    source: [usize; MAX_OBJECTS],
}

/// Whether the compact search can take this level, and if not, why.
pub fn supports(lv: &Level) -> Result<(), String> {
    if !lv.fruits.is_empty() {
        return Err("the level has fruit".into());
    }
    if !lv.portals.is_empty() {
        return Err("the level has portals".into());
    }
    if lv.snakes.iter().any(|s| s.body.len() > MAX_SNAKE) {
        return Err(format!("a snake is longer than {MAX_SNAKE}"));
    }
    if lv.boxes.iter().any(|b| b.offsets.len() > MAX_CELLS) {
        return Err(format!("a box has more than {MAX_CELLS} cells"));
    }
    if lv.snakes.len() > MAX_SNAKES || lv.n_objects() - lv.snakes.len() > MAX_OBJECTS - MAX_SNAKES {
        return Err("too many objects".into());
    }
    Ok(())
}

impl Places {
    /// `start` is the settled start state of a level that [`supports`] accepts.
    pub fn new(lv: &Level, start: &State) -> Places {
        let w = lv.w;
        let step = [w, -w, -1, 1];
        let mut p = Places {
            w,
            step,
            flags: lv.flags.clone(),
            goal: lv.goal.unwrap_or(GONE),
            snakes: lv.snakes.len(),
            objects: lv.n_objects(),
            kinds: Vec::new(),
            kind_of: [0; MAX_OBJECTS],
            source: [0; MAX_OBJECTS],
        };
        let mut order: Vec<usize> = (0..lv.snakes.len()).collect();
        order.sort_by_key(|&i| lv.snakes[i].body.len());
        for i in order {
            let len = lv.snakes[i].body.len();
            p.add_slot(i, |k| k.snake && k.cells == len, || snake_kind(len, step));
        }
        // Identical means the same cells around the anchor, as in `key::Codec`.
        let shape = |i: usize| {
            let mut offsets = lv.boxes[i].offsets.clone();
            offsets.sort_unstable();
            (offsets, lv.boxes[i].pushable)
        };
        let mut order: Vec<usize> = (0..lv.boxes.len()).collect();
        order.sort_by_key(|&i| shape(i));
        for i in order {
            let (offsets, pushable) = shape(i);
            let mut row = [0i16; MAX_CELLS];
            for (r, &o) in row.iter_mut().zip(&offsets) {
                *r = o as i16;
            }
            let same = |k: &Kind| !k.snake && k.cells == offsets.len() && k.offsets[0] == row && k.pushable == pushable;
            p.add_slot(i, same, || Kind {
                snake: false,
                pushable,
                cells: offsets.len(),
                first: 0,
                count: 0,
                offsets: vec![row],
                shape_of: vec![0],
                shapes: 1,
                places: Vec::new(),
                graph: OnceLock::new(),
            });
        }
        let start = p.pos(start);
        let support = Support::new(lv);
        for k in 0..p.kinds.len() {
            let places = p.rest_places(&p.kinds[k], &start, &support);
            p.kinds[k].places = places;
        }
        p
    }

    /// Puts object `source` into the next slot, in the last kind if it matches.
    fn add_slot(&mut self, source: usize, same: impl Fn(&Kind) -> bool, new: impl FnOnce() -> Kind) {
        let slot = self.kinds.iter().map(|k| k.count).sum();
        if !self.kinds.last().is_some_and(same) {
            self.kinds.push(Kind { first: slot, ..new() });
        }
        self.kinds.last_mut().unwrap().count += 1;
        self.kind_of[slot] = self.kinds.len() - 1;
        self.source[slot] = source;
    }

    #[inline(always)]
    pub fn place(&self, s: &Pos, slot: usize) -> Place {
        Place { cell: s.at[slot], links: if slot < self.snakes { s.links[slot] } else { 0 } }
    }

    /// A state of the reference physics, by slot.
    pub fn pos(&self, st: &State) -> Pos {
        let mut s = Pos::EMPTY;
        for slot in 0..self.snakes {
            let body = &st.snakes()[self.source[slot]];
            if body.is_empty() {
                continue;
            }
            s.at[slot] = body[0];
            for j in 1..body.len() {
                let d = self.step.iter().position(|&o| body[j] as i32 - body[j - 1] as i32 == o).expect("a broken body");
                s.links[slot] |= (d as u16) << (2 * (j - 1));
            }
        }
        for slot in self.snakes..self.objects {
            s.at[slot] = st.boxes()[self.source[slot]].unwrap_or(GONE);
        }
        s
    }

    /// The same state with interchangeable objects in a fixed order.
    pub fn canonical(&self, s: &Pos) -> Pos {
        let mut out = *s;
        for k in &self.kinds {
            let mut places: Vec<(u16, u16)> = (k.first..k.first + k.count).map(|i| self.place(s, i)).map(|p| (p.cell, p.links)).collect();
            places.sort_unstable();
            for (slot, (cell, links)) in (k.first..).zip(places) {
                out.at[slot] = cell;
                if k.snake {
                    out.links[slot] = links;
                }
            }
        }
        out
    }

    /// Calls `visit` with every place an object could be in one move later, and
    /// with its cells, if no other object were in the way and it could stop at any
    /// height of a fall. In a real move an object shifts by one cell at most and
    /// then only falls, so its next place is always among these.
    fn relaxed_moves(&self, k: &Kind, p: Place, mut visit: impl FnMut(Place, &[usize])) {
        let mut cells = [0usize; MAX_CELLS];
        let cells = &mut cells[..k.cells];
        let mask = (k.offsets.len() - 1) as u16;
        for d in 0..4 {
            for own_step in [true, false] {
                let cell = (p.cell as i32 + self.step[d]) as u16;
                let mut q = Place { cell, links: p.links };
                if own_step {
                    if !k.snake || k.cells_at(p).any(|c| c == cell as usize) {
                        continue;
                    }
                    q.links = ((p.links << 2) | (d ^ 1) as u16) & mask;
                }
                loop {
                    for (c, x) in cells.iter_mut().zip(k.cells_at(q)) {
                        *c = x;
                    }
                    if cells.iter().any(|&c| self.flags[c] & SOLID != 0) {
                        break;
                    }
                    visit(q, cells);
                    // Below deathY a falling object is lost.
                    if cells.iter().any(|&c| self.flags[c] & flag::DEAD != 0) {
                        break;
                    }
                    q.cell = (q.cell as i32 - self.w) as u16;
                }
            }
        }
    }

    /// Every place an object of kind `k` can rest in: a flood fill from the start
    /// over `relaxed_moves`, keeping places that something could hold up.
    fn rest_places(&self, k: &Kind, start: &Pos, support: &Support) -> Vec<Place> {
        let mut seen = vec![false; self.flags.len() * k.shapes];
        let mut places = Vec::new();
        let mut queue = VecDeque::new();
        for slot in k.first..k.first + k.count {
            let p = self.place(start, slot);
            if p.cell != GONE && !std::mem::replace(&mut seen[k.index(p)], true) {
                places.push(p);
                queue.push_back(p);
            }
        }
        while let Some(p) = queue.pop_front() {
            self.relaxed_moves(k, p, |q, cells| {
                if !seen[k.index(q)] && support.can_hold(self, k, cells) {
                    seen[k.index(q)] = true;
                    places.push(q);
                    queue.push_back(q);
                }
            });
        }
        places
    }

    /// Per kind and place: a lower bound on the moves until an object of that kind
    /// is where `goal` wants it (`NEVER`: it cannot get there). Over a state, the
    /// largest of its objects' bounds is a bound too. It is admissible because
    /// `relaxed_moves` covers everything one real move can do to one object.
    /// Empty for kinds the goal says nothing about.
    pub fn distances(&self, goal: &Goal) -> Vec<Vec<u8>> {
        self.kinds.iter().map(|k| self.kind_distances(k, goal)).collect()
    }

    fn relaxed_graph(&self, k: &Kind) -> Graph {
        let goes = |p: Place, cells: &[usize]| {
            if k.snake { p.cell == self.goal } else { cells.iter().any(|&c| self.flags[c] & flag::DEAD != 0) }
        };
        let mut number = vec![u32::MAX; self.flags.len() * k.shapes];
        for (i, &p) in k.places.iter().enumerate() {
            number[k.index(p)] = i as u32;
        }
        let mut back: Vec<Vec<u32>> = vec![Vec::new(); k.places.len()];
        let mut can_go = Vec::with_capacity(k.places.len());
        for (i, &p) in k.places.iter().enumerate() {
            // A box held below deathY can be lost without moving.
            let mut leaves = !k.snake && goes(p, &k.cells_at(p).collect::<Vec<_>>());
            self.relaxed_moves(k, p, |q, cells| {
                leaves |= goes(q, cells);
                let j = number[k.index(q)];
                if j != u32::MAX {
                    back[j as usize].push(i as u32);
                }
            });
            can_go.push(leaves);
        }
        Graph { back, can_go }
    }

    fn kind_distances(&self, k: &Kind, goal: &Goal) -> Vec<u8> {
        // The places to reach, and whether an object of this kind may end up gone.
        let (targets, may_go): (Vec<Place>, bool) = match goal {
            Goal::Exit if !k.snake => return Vec::new(),
            Goal::Exit => (Vec::new(), true),
            Goal::State(t) => {
                let all: Vec<Place> = (k.first..k.first + k.count).map(|i| self.place(t, i)).collect();
                (all.iter().copied().filter(|p| p.cell != GONE).collect(), all.iter().any(|p| p.cell == GONE))
            }
        };
        let graph = k.graph.get_or_init(|| self.relaxed_graph(k));
        let mut dist = vec![NEVER; k.places.len()];
        let mut queue = VecDeque::new();
        for (i, p) in k.places.iter().enumerate() {
            if targets.contains(p) {
                dist[i] = 0;
                queue.push_front(i);
            } else if may_go && graph.can_go[i] {
                dist[i] = 1;
                queue.push_back(i);
            }
        }
        // Distances 0 stand before distances 1 in the queue, so this is a BFS.
        while let Some(i) = queue.pop_front() {
            for &j in &graph.back[i] {
                let j = j as usize;
                if dist[j] == NEVER {
                    dist[j] = (dist[i] + 1).min(NEVER - 1);
                    queue.push_back(j);
                }
            }
        }
        dist
    }
}

/// How single objects of one kind could move, by index in `Kind::places`.
struct Graph {
    /// The places from which each place is one relaxed move away.
    back: Vec<Vec<u32>>,
    /// Whether one move could take the object off the board: a snake into the goal,
    /// a box below the level.
    can_go: Vec<bool>,
}

fn snake_kind(len: usize, step: [i32; 4]) -> Kind {
    let codes = 1usize << (2 * (len - 1));
    let mut k = Kind {
        snake: true,
        pushable: true,
        cells: len,
        first: 0,
        count: 0,
        offsets: vec![[0; MAX_CELLS]; codes],
        shape_of: vec![u32::MAX; codes],
        shapes: 0,
        places: Vec::new(),
        graph: OnceLock::new(),
    };
    for code in 0..codes {
        let mut body = vec![(0i32, 0i32)];
        let mut crosses = false;
        let mut offset = 0;
        for i in 1..len {
            let d = code >> (2 * (i - 1)) & 3;
            let (x, y) = body[i - 1];
            let next = [(x, y + 1), (x, y - 1), (x - 1, y), (x + 1, y)][d];
            crosses |= body.contains(&next);
            body.push(next);
            offset += step[d];
            k.offsets[code][i] = offset as i16;
        }
        if !crosses {
            k.shape_of[code] = k.shapes as u32;
            k.shapes += 1;
        }
    }
    k
}

/// How far from the ground an object can be held. Whatever does not stand on
/// something static stands on a chain of other objects that ends there, and that
/// chain has no more cells than those objects have together.
struct Support {
    /// Per cell: cells in the shortest chain from here down to something static.
    chain: Vec<u32>,
    /// Cells of all objects.
    total: usize,
}

impl Support {
    fn new(lv: &Level) -> Support {
        // A box with a gap in its shape carries the chain across the gap, even
        // through a wall. It then counts as long as its bounding box is wide and high.
        let gaps = lv.boxes.iter().any(|b| !connected(&b.shape));
        let length = |shape: &[(i32, i32)]| {
            let span = |f: fn(&(i32, i32)) -> i32| shape.iter().map(f).max().unwrap() - shape.iter().map(f).min().unwrap();
            shape.len().max((span(|p| p.0) + span(|p| p.1)) as usize + 1)
        };
        let total = lv.snakes.iter().map(|s| s.body.len()).sum::<usize>() + lv.boxes.iter().map(|b| length(&b.shape)).sum::<usize>();
        let (w, n) = (lv.w as usize, lv.flags.len());
        let is_static = |c: usize| lv.flags[c] & (flag::WALL | flag::SPIKE) != 0;
        let mut chain = vec![u32::MAX; n];
        let mut queue = VecDeque::new();
        for (below, length) in chain[w..].iter_mut().enumerate() {
            if is_static(below) && !is_static(below + w) {
                *length = 1;
                queue.push_back(below + w);
            }
        }
        while let Some(c) = queue.pop_front() {
            if lv.flags[c] & flag::BORDER != 0 {
                continue;
            }
            for t in [c + w, c - w, c - 1, c + 1] {
                if chain[t] == u32::MAX && (gaps || !is_static(t)) {
                    chain[t] = chain[c] + 1;
                    queue.push_back(t);
                }
            }
        }
        Support { chain, total }
    }

    /// Whether an object could rest with these cells.
    fn can_hold(&self, p: &Places, k: &Kind, cells: &[usize]) -> bool {
        let others = (self.total - k.cells) as u32;
        cells.iter().any(|&c| {
            let below = c - p.w as usize;
            let f = p.flags[below];
            // Spikes hold boxes but not snakes.
            if f & flag::WALL != 0 || (f & flag::SPIKE != 0 && !k.snake) {
                return true;
            }
            !cells.contains(&below) && f & (flag::SPIKE | flag::BORDER) == 0 && self.chain[below] <= others
        })
    }
}

fn connected(shape: &[(i32, i32)]) -> bool {
    let mut seen = vec![shape[0]];
    let mut i = 0;
    while i < seen.len() {
        let (x, y) = seen[i];
        for q in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
            if shape.contains(&q) && !seen.contains(&q) {
                seen.push(q);
            }
        }
        i += 1;
    }
    seen.len() == shape.len()
}

/// Place numbers by slot, sorted within each kind; 0 = gone.
pub type Ids = [u32; MAX_OBJECTS];

/// Numbers some or all places of every kind, and states made of them: the sorted
/// numbers of one kind give a rank among all such sets, and the ranks of all kinds
/// together one integer below `space`.
pub struct Numbering {
    kinds: Vec<Numbers>,
    pub space: u64,
    /// Bytes that hold a key.
    pub width: usize,
}

struct Numbers {
    first: usize,
    count: usize,
    snake: bool,
    /// By `Kind::index`: the place's number, 0 if it has none.
    number: Vec<u32>,
    /// The place with number i + 1, and its index in `Kind::places`.
    places: Vec<Place>,
    index: Vec<u32>,
    /// `sets[j][v]`: how many sorted sets of j + 1 numbers are all below v.
    sets: Vec<Vec<u64>>,
    /// By number: the lower bound from `Places::distances` (0 for "gone").
    left: Vec<u8>,
}

impl Numbers {
    fn size(&self) -> u64 {
        self.sets[self.count - 1][self.places.len() + 1]
    }
}

/// How many sorted sets of `count` numbers there are with `n` places (and "gone").
pub fn sets_of(n: usize, count: usize) -> f64 {
    (0..count).map(|i| (n + 1 + i) as f64 / (i + 1) as f64).product()
}

impl Numbering {
    /// `keep` lists the places of each kind to number, in order (indices into
    /// `Kind::places`). `None` if the keys would not fit into 63 bits.
    pub fn new(p: &Places, keep: Vec<Vec<u32>>, distances: &[Vec<u8>]) -> Option<Numbering> {
        let mut kinds = Vec::new();
        let mut space = 1u64;
        for ((k, index), dist) in p.kinds.iter().zip(keep).zip(distances) {
            let places: Vec<Place> = index.iter().map(|&i| k.places[i as usize]).collect();
            let mut number = vec![0; p.flags.len() * k.shapes];
            for (i, &q) in places.iter().enumerate() {
                number[k.index(q)] = i as u32 + 1;
            }
            if sets_of(places.len(), k.count) * space as f64 >= (1u64 << 63) as f64 {
                return None;
            }
            let n = places.len() + 1;
            let mut sets: Vec<Vec<u64>> = vec![(0..=n as u64).collect()];
            for j in 1..k.count {
                let mut row = vec![0u64; n + 1];
                for v in 1..=n {
                    row[v] = row[v - 1] + sets[j - 1][v];
                }
                sets.push(row);
            }
            let mut left = vec![0];
            if !dist.is_empty() {
                left.extend(index.iter().map(|&i| dist[i as usize]));
            }
            let numbers = Numbers { first: k.first, count: k.count, snake: k.snake, number, places, index, sets, left };
            space *= numbers.size();
            kinds.push(numbers);
        }
        let bits = 64 - space.leading_zeros() as usize;
        Some(Numbering { kinds, space, width: bits.div_ceil(8) })
    }

    /// Every place, in the order of `Kind::places`.
    pub fn full(p: &Places, distances: &[Vec<u8>]) -> Option<Numbering> {
        Numbering::new(p, p.kinds.iter().map(|k| (0..k.places.len() as u32).collect()).collect(), distances)
    }

    /// `None` if some object stands in a place without a number.
    #[inline]
    pub fn ids(&self, p: &Places, s: &Pos) -> Option<Ids> {
        let mut ids = [0; MAX_OBJECTS];
        for (k, n) in p.kinds.iter().zip(&self.kinds) {
            let slots = n.first..n.first + n.count;
            for slot in slots.clone() {
                let place = p.place(s, slot);
                if place.cell != GONE {
                    let id = n.number[k.index(place)];
                    if id == 0 {
                        return None;
                    }
                    ids[slot] = id;
                }
            }
            if n.count > 1 {
                sort(&mut ids[slots]);
            }
        }
        Some(ids)
    }

    #[inline]
    pub fn key(&self, ids: &Ids) -> u64 {
        let mut key = 0;
        for n in &self.kinds {
            let rank: u64 = n.sets.iter().zip(&ids[n.first..]).map(|(row, &id)| row[id as usize]).sum();
            key = key * n.size() + rank;
        }
        key
    }

    /// A lower bound on the moves this state needs, or `None` if it cannot get there.
    #[inline]
    pub fn moves_left(&self, ids: &Ids) -> Option<u32> {
        let mut most = 0;
        for n in self.kinds.iter().filter(|n| n.left.len() > 1) {
            for &id in &ids[n.first..n.first + n.count] {
                most = most.max(n.left[id as usize]);
            }
        }
        if most == NEVER { None } else { Some(most as u32) }
    }

    #[inline]
    pub fn ids_of_key(&self, mut key: u64) -> Ids {
        let mut ids = [0; MAX_OBJECTS];
        for n in self.kinds.iter().rev() {
            let mut rank = key % n.size();
            key /= n.size();
            for j in (0..n.count).rev() {
                let id = if j == 0 { rank as usize } else { n.sets[j].partition_point(|&x| x <= rank) - 1 };
                ids[n.first + j] = id as u32;
                rank -= n.sets[j][id];
            }
        }
        ids
    }

    #[inline]
    pub fn pos(&self, key: u64) -> Pos {
        let ids = self.ids_of_key(key);
        let mut s = Pos::EMPTY;
        for n in &self.kinds {
            for slot in n.first..n.first + n.count {
                if ids[slot] != 0 {
                    let place = n.places[ids[slot] as usize - 1];
                    s.at[slot] = place.cell;
                    if n.snake {
                        s.links[slot] = place.links;
                    }
                }
            }
        }
        s
    }

    /// Counts, per kind and index in `Kind::places`, the places a state uses.
    pub fn count_places(&self, key: u64, counts: &mut [Vec<u64>]) {
        let ids = self.ids_of_key(key);
        for (n, c) in self.kinds.iter().zip(counts) {
            for &id in ids[n.first..n.first + n.count].iter().filter(|&&id| id != 0) {
                c[n.index[id as usize - 1] as usize] += 1;
            }
        }
    }

    /// Places numbered, per kind.
    pub fn sizes(&self) -> Vec<usize> {
        self.kinds.iter().map(|n| n.places.len()).collect()
    }
}

#[inline(always)]
fn sort(v: &mut [u32]) {
    for i in 1..v.len() {
        let mut j = i;
        while j > 0 && v[j - 1] > v[j] {
            v.swap(j - 1, j);
            j -= 1;
        }
    }
}
