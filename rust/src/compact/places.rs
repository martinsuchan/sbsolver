//! Where the snakes and boxes of a level can rest, and numberings of those places
//! that turn a whole state into one integer (docs/013).
//!
//! Objects stand in *slots*: the snakes sorted by length, then the boxes sorted by
//! kind. Interchangeable objects are of one [`Kind`] and hold neighbouring slots, a
//! [`Group`]; a state stores them as a sorted set (docs/010).
//!
//! Fruit changes both the board and the snakes' lengths. Each combination of the
//! fruit left and the lengths is a [`Phase`], and within one phase a level is like
//! one without fruit (docs/016). A level without fruit has a single phase.

use crate::level::{Level, flag};
use crate::physics::{Body, MAX_OBJECTS, MAX_SNAKES, State};
use std::collections::VecDeque;
use std::sync::OnceLock;

/// `Pos::at` of a snake that has left or a box that has fallen off the level.
pub const GONE: u16 = u16::MAX;
/// Most cells one object may have.
pub const MAX_CELLS: usize = 12;
/// Longest snake, after every fruit it could eat. The tables hold an entry for every cell and body shape.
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
    /// Index in `Places::phases`. Once snakes have left, several phases could describe
    /// the state; it is always the one that `Places::phase_for` picks.
    pub phase: u16,
}

impl Pos {
    pub const EMPTY: Pos = Pos { at: [GONE; MAX_OBJECTS], links: [0; MAX_SNAKES], phase: 0 };
}

/// One object's position. A box has no links.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Place {
    pub cell: u16,
    pub links: u16,
}

/// What makes objects interchangeable: snakes of one length, or identical boxes.
pub struct Kind {
    pub snake: bool,
    pub pushable: bool,
    /// Cells of one object.
    pub cells: usize,
    /// By link code (a box has only code 0): every cell relative to `Place::cell`.
    pub offsets: Vec<[i16; MAX_CELLS]>,
    /// By link code: a dense number, or `u32::MAX` for a body that crosses itself.
    shape_of: Vec<u32>,
    shapes: usize,
    /// Every place an object of this kind can rest in.
    pub places: Vec<Place>,
}

/// The objects of one kind in some phase: they hold the slots `first..first + count`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Group {
    pub kind: usize,
    pub first: usize,
    pub count: usize,
}

impl Group {
    pub fn slots(&self) -> std::ops::Range<usize> {
        self.first..self.first + self.count
    }
}

/// The fruit left, and the lengths the snakes have.
pub struct Phase {
    /// Bit i set: fruit i is still there.
    pub fruit: u64,
    /// Snakes by length, then the boxes.
    pub groups: Vec<Group>,
    /// By slot: index in `Places::kinds`.
    pub kind_of: [usize; MAX_OBJECTS],
    /// The level's flags, with `FRUIT` only where fruit is left.
    pub flags: Vec<u8>,
    /// `GONE` while the goal is closed, or if there is none.
    pub goal: u16,
    /// By fruit and snake slot: what happens if that snake eats it.
    eat: Vec<[Meal; MAX_SNAKES]>,
}

/// What eating does to a snake, besides making it longer.
#[derive(Clone, Copy, Default)]
pub struct Meal {
    /// The phase it leads to.
    pub phase: u16,
    /// The slot the snake gets there, which until now was that of the last snake as
    /// long as it. The two change places, and all others keep theirs.
    pub slot: u8,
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
    /// The level's own flags: `FRUIT` wherever there is fruit at the start.
    flags: Vec<u8>,
    fruit_at: Vec<u8>,
    fruits: usize,
    /// `GONE` if the level has no goal.
    goal: u16,
    pub snakes: usize,
    pub objects: usize,
    /// Snakes by length, then the boxes.
    pub kinds: Vec<Kind>,
    /// Phase 0 is the start.
    pub phases: Vec<Phase>,
    /// Per slot of a box: the level's box that stands in it.
    source: [usize; MAX_OBJECTS],
    /// Made when first needed; the same for every goal. The first is for all snakes,
    /// as eating leads from one kind to the next, then there is one per kind of box.
    graphs: Vec<OnceLock<Graph>>,
}

/// Whether the compact search can take this level, and if not, why.
pub fn supports(lv: &Level) -> Result<(), String> {
    if lv.fruits.iter().any(|f| Some(f.cell) == lv.goal) {
        return Err("there is fruit on the goal".into());
    }
    if !lv.portals.is_empty() {
        return Err("the level has portals".into());
    }
    if lv.max_len > MAX_SNAKE {
        return Err(format!("a snake is longer than {MAX_SNAKE}, or can become so"));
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
            fruit_at: lv.fruit_at.clone(),
            fruits: lv.fruits.len(),
            goal: lv.goal.unwrap_or(GONE),
            snakes: lv.snakes.len(),
            objects: lv.n_objects(),
            kinds: Vec::new(),
            phases: Vec::new(),
            source: [0; MAX_OBJECTS],
            graphs: Vec::new(),
        };
        // Every phase that eating in any order could lead to: fruit left and lengths.
        let mut lengths: Vec<usize> = lv.snakes.iter().map(|s| s.body.len()).collect();
        lengths.sort_unstable();
        let mut phases = vec![(State::raw_start(lv).fruit, lengths)];
        let mut meals: Vec<Vec<[Meal; MAX_SNAKES]>> = Vec::new();
        while let Some((fruit, lengths)) = phases.get(meals.len()).cloned() {
            let mut eat = vec![[Meal::default(); MAX_SNAKES]; p.fruits];
            for (f, eat) in eat.iter_mut().enumerate().filter(|(f, _)| fruit >> f & 1 != 0) {
                for (snake, meal) in eat[..p.snakes].iter_mut().enumerate() {
                    let slot = lengths.iter().rposition(|&l| l == lengths[snake]).unwrap();
                    let mut longer = lengths.clone();
                    longer[slot] += 1;
                    let next = (fruit & !(1 << f), longer);
                    let phase = phases.iter().position(|q| *q == next).unwrap_or_else(|| {
                        phases.push(next);
                        phases.len() - 1
                    });
                    *meal = Meal { phase: phase as u16, slot: slot as u8 };
                }
            }
            meals.push(eat);
        }
        let mut lengths: Vec<usize> = phases.iter().flat_map(|q| q.1.iter().copied()).collect();
        lengths.sort_unstable();
        lengths.dedup();
        p.kinds.extend(lengths.iter().map(|&len| snake_kind(len, step)));
        p.graphs.push(OnceLock::new());

        // Identical means the same cells around the anchor, as in `key::Codec`.
        let shape = |i: usize| {
            let mut offsets = lv.boxes[i].offsets.clone();
            offsets.sort_unstable();
            (offsets, lv.boxes[i].pushable)
        };
        let mut order: Vec<usize> = (0..lv.boxes.len()).collect();
        order.sort_by_key(|&i| shape(i));
        let mut boxes: Vec<Group> = Vec::new();
        for (slot, &i) in (p.snakes..).zip(&order) {
            p.source[slot] = i;
            let (offsets, pushable) = shape(i);
            if slot > p.snakes && shape(order[slot - p.snakes - 1]) == (offsets.clone(), pushable) {
                boxes.last_mut().unwrap().count += 1;
                continue;
            }
            let mut row = [0i16; MAX_CELLS];
            for (r, &o) in row.iter_mut().zip(&offsets) {
                *r = o as i16;
            }
            boxes.push(Group { kind: p.kinds.len(), first: slot, count: 1 });
            p.kinds.push(Kind {
                snake: false,
                pushable,
                cells: offsets.len(),
                offsets: vec![row],
                shape_of: vec![0],
                shapes: 1,
                places: Vec::new(),
            });
            p.graphs.push(OnceLock::new());
        }

        for ((fruit, of_slot), eat) in phases.into_iter().zip(meals) {
            let mut groups: Vec<Group> = Vec::new();
            for (kind, len) in lengths.iter().enumerate() {
                let count = of_slot.iter().filter(|l| *l == len).count();
                if count > 0 {
                    groups.push(Group { kind, first: of_slot.iter().position(|l| l == len).unwrap(), count });
                }
            }
            groups.extend(&boxes);
            let mut kind_of = [0; MAX_OBJECTS];
            for g in &groups {
                kind_of[g.slots()].fill(g.kind);
            }
            let mut flags = lv.flags.clone();
            for (f, there) in lv.fruits.iter().enumerate() {
                if fruit >> f & 1 == 0 {
                    flags[there.cell as usize] &= !flag::FRUIT;
                }
            }
            p.phases.push(Phase { fruit, groups, kind_of, flags, goal: if fruit == 0 { p.goal } else { GONE }, eat });
        }
        let start = p.pos(start);
        p.find_rest_places(&start, &Support::new(lv));
        p
    }

    #[inline(always)]
    pub fn phase(&self, s: &Pos) -> &Phase {
        &self.phases[s.phase as usize]
    }

    #[inline(always)]
    pub fn kind(&self, s: &Pos, slot: usize) -> &Kind {
        &self.kinds[self.phase(s).kind_of[slot]]
    }

    #[inline(always)]
    pub fn place(&self, s: &Pos, slot: usize) -> Place {
        Place { cell: s.at[slot], links: if slot < self.snakes { s.links[slot] } else { 0 } }
    }

    /// What eating the fruit in `cell` does to the snake in `slot`.
    pub fn meal(&self, s: &Pos, slot: usize, cell: usize) -> Meal {
        self.phase(s).eat[self.fruit_at[cell] as usize][slot]
    }

    /// The phase for this fruit and snakes of these lengths, others having left: the
    /// first that has them all. How long the others were no longer matters, so states
    /// must not differ in it.
    fn phase_for(&self, fruit: u64, lengths: &[usize]) -> usize {
        let has = |ph: &Phase, len: usize| ph.groups.iter().find(|g| self.kinds[g.kind].snake && self.kinds[g.kind].cells == len).map_or(0, |g| g.count);
        let fits = |ph: &Phase| ph.fruit == fruit && lengths.iter().all(|&l| lengths.iter().filter(|&&m| m == l).count() <= has(ph, l));
        self.phases.iter().position(fits).expect("lengths that no eating leads to")
    }

    /// Puts snakes, given by length, place and a number, into the slots of their phase.
    /// Also says which number each slot got.
    fn seat(&self, fruit: u64, snakes: &[(usize, Place, usize)]) -> (Pos, [Option<usize>; MAX_SNAKES]) {
        let mut lengths = [0; MAX_SNAKES];
        for (l, s) in lengths.iter_mut().zip(snakes) {
            *l = s.0;
        }
        let phase = self.phase_for(fruit, &lengths[..snakes.len()]);
        let mut out = Pos { phase: phase as u16, ..Pos::EMPTY };
        let mut who = [None; MAX_SNAKES];
        for g in self.phases[phase].groups.iter().filter(|g| self.kinds[g.kind].snake) {
            let long = snakes.iter().filter(|s| s.0 == self.kinds[g.kind].cells);
            for (slot, &(_, place, number)) in g.slots().zip(long) {
                (out.at[slot], out.links[slot], who[slot]) = (place.cell, place.links, Some(number));
            }
        }
        (out, who)
    }

    /// The same state in the phase it belongs to, after snakes have left.
    pub fn reseat(&self, s: &Pos) -> Pos {
        if self.phases.len() == 1 {
            return *s;
        }
        let mut snakes = [(0, Place { cell: GONE, links: 0 }, 0); MAX_SNAKES];
        let mut n = 0;
        for slot in (0..self.snakes).filter(|&i| s.at[i] != GONE) {
            snakes[n] = (self.kind(s, slot).cells, self.place(s, slot), slot);
            n += 1;
        }
        let mut out = self.seat(self.phase(s).fruit, &snakes[..n]).0;
        out.at[self.snakes..].copy_from_slice(&s.at[self.snakes..]);
        out
    }

    /// A state of the reference physics, by slot.
    pub fn pos(&self, st: &State) -> Pos {
        self.pos_and_snakes(st).0
    }

    /// The same, and which of the level's snakes stands in each slot (`None`: gone).
    pub fn pos_and_snakes(&self, st: &State) -> (Pos, [Option<usize>; MAX_SNAKES]) {
        let place = |body: &Body| {
            let links = body.windows(2).enumerate().map(|(j, c)| {
                let d = self.step.iter().position(|&o| c[1] as i32 - c[0] as i32 == o).expect("a broken body");
                (d as u16) << (2 * j)
            });
            Place { cell: body[0], links: links.sum() }
        };
        let alive = st.snakes().iter().enumerate().filter(|(_, b)| !b.is_empty());
        let snakes: Vec<_> = alive.map(|(i, b)| (b.len(), place(b), i)).collect();
        let (mut s, who) = self.seat(st.fruit, &snakes);
        for slot in self.snakes..self.objects {
            s.at[slot] = st.boxes()[self.source[slot]].unwrap_or(GONE);
        }
        (s, who)
    }

    /// The same state with interchangeable objects in a fixed order.
    pub fn canonical(&self, s: &Pos) -> Pos {
        let mut out = *s;
        for g in &self.phase(s).groups {
            let mut places: Vec<(u16, u16)> = g.slots().map(|i| self.place(s, i)).map(|p| (p.cell, p.links)).collect();
            places.sort_unstable();
            for (slot, (cell, links)) in g.slots().zip(places) {
                out.at[slot] = cell;
                if slot < self.snakes {
                    out.links[slot] = links;
                }
            }
        }
        out
    }

    /// Calls `visit` with every place an object of kind `kind` could be in one move
    /// later, and with its kind then, its cells and the fruit eaten, if no other object
    /// were in the way and it could stop at any height of a fall. In a real move an
    /// object shifts by one cell at most and then only falls, so its next place is
    /// always among these. Fruit may be there or not.
    fn relaxed_moves(&self, kind: usize, p: Place, mut visit: impl FnMut(usize, Place, &[usize], Option<u8>)) {
        #[derive(Clone, Copy, PartialEq)]
        enum How {
            Eats,
            Steps,
            IsMoved,
        }
        let k = &self.kinds[kind];
        for d in 0..4 {
            for how in [How::Eats, How::Steps, How::IsMoved] {
                let cell = (p.cell as i32 + self.step[d]) as u16;
                if how != How::IsMoved && (!k.snake || k.cells_at(p).any(|c| c == cell as usize)) {
                    continue;
                }
                let links = (p.links << 2) | (d ^ 1) as u16;
                let (kind, links, fruit) = match how {
                    How::IsMoved => (kind, p.links, None),
                    How::Steps => (kind, links & (k.offsets.len() - 1) as u16, None),
                    How::Eats => {
                        let longer = self.kinds.get(kind + 1).is_some_and(|l| l.snake && l.cells == k.cells + 1);
                        if self.flags[cell as usize] & flag::FRUIT == 0 || !longer {
                            continue;
                        }
                        (kind + 1, links, Some(self.fruit_at[cell as usize]))
                    }
                };
                let k = &self.kinds[kind];
                let mut q = Place { cell, links };
                let mut cells = [0usize; MAX_CELLS];
                let cells = &mut cells[..k.cells];
                loop {
                    for (c, x) in cells.iter_mut().zip(k.cells_at(q)) {
                        *c = x;
                    }
                    if cells.iter().any(|&c| self.flags[c] & SOLID != 0) {
                        break;
                    }
                    visit(kind, q, cells, fruit);
                    // Below deathY a falling object is lost.
                    if cells.iter().any(|&c| self.flags[c] & flag::DEAD != 0) {
                        break;
                    }
                    q.cell = (q.cell as i32 - self.w) as u16;
                }
            }
        }
    }

    /// Every place an object of each kind can rest in: a flood fill from the start over
    /// `relaxed_moves`, keeping places that something could hold up.
    fn find_rest_places(&mut self, start: &Pos, support: &Support) {
        let mut seen: Vec<Vec<bool>> = self.kinds.iter().map(|k| vec![false; self.flags.len() * k.shapes]).collect();
        let mut places: Vec<Vec<Place>> = vec![Vec::new(); self.kinds.len()];
        let mut queue = VecDeque::new();
        for slot in 0..self.objects {
            let (kind, p) = (self.phase(start).kind_of[slot], self.place(start, slot));
            if p.cell != GONE && !std::mem::replace(&mut seen[kind][self.kinds[kind].index(p)], true) {
                places[kind].push(p);
                queue.push_back((kind, p));
            }
        }
        while let Some((kind, p)) = queue.pop_front() {
            self.relaxed_moves(kind, p, |kind, q, cells, _| {
                let k = &self.kinds[kind];
                if !seen[kind][k.index(q)] && support.can_hold(self, k, cells) {
                    seen[kind][k.index(q)] = true;
                    places[kind].push(q);
                    queue.push_back((kind, q));
                }
            });
        }
        for (k, places) in self.kinds.iter_mut().zip(places) {
            k.places = places;
        }
    }

    /// Lower bounds on the moves until `goal` is reached. They are admissible because
    /// `relaxed_moves` covers everything one real move can do to one object.
    pub fn distances(&self, goal: &Goal) -> Distances {
        let mut out = Distances::none(self);
        let snakes = self.kinds.iter().filter(|k| k.snake).count();
        for family in 0..self.graphs.len() {
            let kinds = if family == 0 { 0..snakes } else { snakes + family - 1..snakes + family };
            if family > 0 && matches!(goal, Goal::Exit) {
                continue;
            }
            let graph = self.graphs[family].get_or_init(|| self.relaxed_graph(kinds.clone()));
            let left = self.moves_to_goal(graph, goal);
            let split = |all: &[u8], out: &mut [Vec<u8>]| {
                for (n, kind) in kinds.clone().enumerate() {
                    out[kind] = all[graph.first[n]..graph.first[n] + self.kinds[kind].places.len()].to_vec();
                }
            };
            split(&left, &mut out.left);
            if matches!(goal, Goal::Exit) {
                for (f, out) in out.meals.iter_mut().enumerate() {
                    split(&graph.moves_with_meal(f, &left), out);
                }
            }
        }
        out
    }

    fn relaxed_graph(&self, kinds: std::ops::Range<usize>) -> Graph {
        let goes = |snake: bool, p: Place, cells: &[usize]| {
            if snake { p.cell == self.goal } else { cells.iter().any(|&c| self.flags[c] & flag::DEAD != 0) }
        };
        let mut g = Graph { kinds: kinds.clone(), first: Vec::new(), back: Vec::new(), can_go: Vec::new(), meals: vec![Vec::new(); self.fruits] };
        let mut size = 0;
        let mut number = Vec::new();
        for k in &self.kinds[kinds.clone()] {
            let mut of = vec![NOWHERE; self.flags.len() * k.shapes];
            for (i, &p) in k.places.iter().enumerate() {
                of[k.index(p)] = (size + i) as u32;
            }
            number.push(of);
            g.first.push(size);
            size += k.places.len();
        }
        g.back = vec![Vec::new(); size];
        for kind in kinds.clone() {
            let k = &self.kinds[kind];
            for &p in &k.places {
                let i = g.can_go.len() as u32;
                // A box held below deathY can be lost without moving.
                let mut leaves = !k.snake && goes(false, p, &k.cells_at(p).collect::<Vec<_>>());
                self.relaxed_moves(kind, p, |kind, q, cells, fruit| {
                    let gone = goes(k.snake, q, cells);
                    let j = number[kind - kinds.start][self.kinds[kind].index(q)];
                    leaves |= gone;
                    if j != NOWHERE {
                        g.back[j as usize].push(i);
                    }
                    if let Some(f) = fruit {
                        if gone {
                            g.meals[f as usize].push((i, NOWHERE));
                        }
                        if j != NOWHERE {
                            g.meals[f as usize].push((i, j));
                        }
                    }
                });
                g.can_go.push(leaves);
            }
        }
        g
    }

    /// By number in `graph`: the least moves until an object is where the goal wants one
    /// of its family to be.
    fn moves_to_goal(&self, graph: &Graph, goal: &Goal) -> Vec<u8> {
        let mut dist = vec![NEVER; graph.can_go.len()];
        for (n, kind) in graph.kinds.clone().enumerate() {
            // The places to reach, and whether an object of this kind may end up gone.
            let (targets, may_go): (Vec<Place>, bool) = match goal {
                Goal::Exit => (Vec::new(), true),
                Goal::State(t) => {
                    let ph = self.phase(t);
                    let own: Vec<Place> = (0..self.objects).filter(|&i| ph.kind_of[i] == kind).map(|i| self.place(t, i)).collect();
                    // With fruit the slot of a snake that left does not tell its length.
                    let any = self.kinds[kind].snake && self.phases.len() > 1;
                    let left = if any { t.at[..self.snakes].contains(&GONE) } else { own.iter().any(|p| p.cell == GONE) };
                    (own.into_iter().filter(|p| p.cell != GONE).collect(), left)
                }
            };
            for (i, p) in (graph.first[n]..).zip(&self.kinds[kind].places) {
                if targets.contains(p) {
                    dist[i] = 0;
                } else if may_go && graph.can_go[i] {
                    dist[i] = 1;
                }
            }
        }
        graph.spread(&mut dist);
        dist
    }
}

/// Lower bounds by kind and index in `Kind::places`; `NEVER`: it cannot get there.
/// Those of `left` hold for each object alone, so the largest over a state does too.
/// For each fruit still there, some snake has to eat it, so the smallest of `meals`
/// over the snakes does.
pub struct Distances {
    /// Moves until the object is where the goal wants it. Empty for kinds that the
    /// goal says nothing about.
    left: Vec<Vec<u8>>,
    /// By fruit, for snakes: moves to eat it and leave after that.
    meals: Vec<Vec<Vec<u8>>>,
}

impl Distances {
    /// Knows nothing.
    pub fn none(p: &Places) -> Distances {
        let nothing = vec![Vec::new(); p.kinds.len()];
        Distances { meals: vec![nothing.clone(); p.fruits], left: nothing }
    }
}

const NOWHERE: u32 = u32::MAX;

/// How single objects of some kinds could move. The places of all these kinds are
/// numbered in one row.
struct Graph {
    kinds: std::ops::Range<usize>,
    /// By kind: the number of its first place.
    first: Vec<usize>,
    /// The places from which each place is one relaxed move away.
    back: Vec<Vec<u32>>,
    /// Whether one move could take the object off the board: a snake into the goal,
    /// a box below the level.
    can_go: Vec<bool>,
    /// By fruit: the moves that eat it, from and to (`NOWHERE`: into the goal).
    meals: Vec<Vec<(u32, u32)>>,
}

impl Graph {
    /// Lowers every value to at most one more than that of any place one move away.
    fn spread(&self, dist: &mut [u8]) {
        let mut at: Vec<Vec<u32>> = vec![Vec::new(); NEVER as usize];
        for (i, &d) in dist.iter().enumerate().filter(|x| *x.1 != NEVER) {
            at[d as usize].push(i as u32);
        }
        for d in 0..NEVER {
            // The last value also stands for all higher ones.
            let next = (d + 1).min(NEVER - 1);
            while let Some(i) = at[d as usize].pop() {
                if dist[i as usize] != d {
                    continue;
                }
                for &j in &self.back[i as usize] {
                    if dist[j as usize] > next {
                        dist[j as usize] = next;
                        at[next as usize].push(j);
                    }
                }
            }
        }
    }

    /// The least moves in which a snake eats fruit `f` and leaves. `left`: just leaves.
    fn moves_with_meal(&self, f: usize, left: &[u8]) -> Vec<u8> {
        let mut dist = vec![NEVER; left.len()];
        for &(from, to) in &self.meals[f] {
            let after = if to == NOWHERE { 0 } else { left[to as usize] };
            if after != NEVER {
                let d = &mut dist[from as usize];
                *d = (*d).min((after + 1).min(NEVER - 1));
            }
        }
        self.spread(&mut dist);
        dist
    }
}

fn snake_kind(len: usize, step: [i32; 4]) -> Kind {
    let codes = 1usize << (2 * (len - 1));
    let mut k = Kind {
        snake: true,
        pushable: true,
        cells: len,
        offsets: vec![[0; MAX_CELLS]; codes],
        shape_of: vec![u32::MAX; codes],
        shapes: 0,
        places: Vec::new(),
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
/// chain has no more cells than those objects have together. Fruit holds things like a
/// wall while it is there, and the goal, once it opens, a head that is already in it.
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
        let total = lv.snakes.iter().map(|s| s.body.len()).sum::<usize>() + lv.boxes.iter().map(|b| length(&b.shape)).sum::<usize>()
            + lv.fruits.len();
        let (w, n) = (lv.w as usize, lv.flags.len());
        let is_static = |c: usize| lv.flags[c] & (flag::WALL | flag::SPIKE) != 0;
        let mut chain = vec![u32::MAX; n];
        let mut queue = VecDeque::new();
        for (below, length) in chain[w..].iter_mut().enumerate() {
            let head = !lv.fruits.is_empty() && lv.goal == Some((below + w) as u16);
            if head || (is_static(below) || lv.flags[below] & flag::FRUIT != 0) && !is_static(below + w) {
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
        if k.snake && p.fruits > 0 && cells[0] == p.goal as usize {
            return true;
        }
        cells.iter().any(|&c| {
            let below = c - p.w as usize;
            let f = p.flags[below];
            if cells.contains(&below) {
                return false;
            }
            // Spikes hold boxes but not snakes.
            if f & (flag::WALL | flag::FRUIT) != 0 || (f & flag::SPIKE != 0 && !k.snake) {
                return true;
            }
            f & (flag::SPIKE | flag::BORDER) == 0 && self.chain[below] <= others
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
/// numbers of one group give a rank among all such sets, and the ranks of all groups
/// together one integer. The states of each phase follow those of the last, and all
/// keys are below `space`.
pub struct Numbering {
    kinds: Vec<Numbers>,
    phases: Vec<Span>,
    pub space: u64,
    /// Bytes that hold a key.
    pub width: usize,
}

struct Numbers {
    /// By `Kind::index`: the place's number, 0 if it has none.
    number: Vec<u32>,
    /// The place with number i + 1, and its index in `Kind::places`.
    places: Vec<Place>,
    index: Vec<u32>,
    /// `sets[j][v]`: how many sorted sets of j + 1 numbers are all below v.
    sets: Vec<Vec<u64>>,
    /// By number: the lower bounds of `Distances` (0 for "gone").
    left: Vec<u8>,
    /// By fruit; `NEVER` for "gone".
    meals: Vec<Vec<u8>>,
}

/// The keys of one phase.
struct Span {
    first: u64,
    groups: Vec<GroupRank>,
    /// Fruits that some snake must still eat, if there are bounds for that.
    fruit: Vec<usize>,
}

struct GroupRank {
    group: Group,
    snake: bool,
    /// How many sets of places the group can have.
    size: u64,
}

/// How many sorted sets of `count` numbers there are with `n` places (and "gone").
fn sets_of(n: usize, count: usize) -> f64 {
    (0..count).map(|i| (n + 1 + i) as f64 / (i + 1) as f64).product()
}

impl Places {
    /// How many states could be told apart with `n[k]` places of each kind k.
    pub fn space(&self, n: &[usize]) -> f64 {
        self.phases.iter().map(|ph| ph.groups.iter().map(|g| sets_of(n[g.kind], g.count)).product::<f64>()).sum()
    }
}

impl Numbering {
    /// `keep` lists the places of each kind to number, in order (indices into
    /// `Kind::places`). `None` if the keys would not fit into 63 bits.
    pub fn new(p: &Places, keep: Vec<Vec<u32>>, distances: &Distances) -> Option<Numbering> {
        if p.space(&keep.iter().map(Vec::len).collect::<Vec<_>>()) >= (1u64 << 63) as f64 {
            return None;
        }
        let mut kinds = Vec::new();
        for (kind, index) in keep.into_iter().enumerate() {
            let k = &p.kinds[kind];
            let places: Vec<Place> = index.iter().map(|&i| k.places[i as usize]).collect();
            let mut number = vec![0; p.flags.len() * k.shapes];
            for (i, &q) in places.iter().enumerate() {
                number[k.index(q)] = i as u32 + 1;
            }
            let most = p.phases.iter().flat_map(|ph| &ph.groups).filter(|g| g.kind == kind).map(|g| g.count).max().unwrap_or(1);
            let n = places.len() + 1;
            let mut sets: Vec<Vec<u64>> = vec![(0..=n as u64).collect()];
            for j in 1..most {
                let mut row = vec![0u64; n + 1];
                for v in 1..=n {
                    // Only a set too large for any phase could overflow, and none is asked for.
                    row[v] = row[v - 1].saturating_add(sets[j - 1][v]);
                }
                sets.push(row);
            }
            let pick = |gone: u8, dist: &Vec<u8>| -> Vec<u8> {
                if dist.is_empty() { Vec::new() } else { std::iter::once(gone).chain(index.iter().map(|&i| dist[i as usize])).collect() }
            };
            let left = pick(0, &distances.left[kind]);
            let meals = distances.meals.iter().map(|m| pick(NEVER, &m[kind])).collect();
            kinds.push(Numbers { number, places, index, sets, left, meals });
        }
        let mut space = 0u64;
        let mut phases = Vec::new();
        for ph in &p.phases {
            let rank = |g: &Group| GroupRank { group: *g, snake: p.kinds[g.kind].snake, size: *kinds[g.kind].sets[g.count - 1].last().unwrap() };
            let groups: Vec<GroupRank> = ph.groups.iter().map(rank).collect();
            let size: u64 = groups.iter().map(|g| g.size).product();
            let known = |f: &usize| ph.fruit >> f & 1 != 0 && distances.meals[*f].iter().any(|m| !m.is_empty());
            phases.push(Span { first: space, groups, fruit: (0..p.fruits).filter(known).collect() });
            space += size;
        }
        let bits = 64 - space.leading_zeros() as usize;
        Some(Numbering { kinds, phases, space, width: bits.div_ceil(8) })
    }

    /// Every place, in the order of `Kind::places`.
    pub fn full(p: &Places, distances: &Distances) -> Option<Numbering> {
        Numbering::new(p, p.kinds.iter().map(|k| (0..k.places.len() as u32).collect()).collect(), distances)
    }

    /// `None` if some object stands in a place without a number.
    #[inline]
    pub fn ids(&self, p: &Places, s: &Pos) -> Option<Ids> {
        let mut ids = [0; MAX_OBJECTS];
        for g in &p.phase(s).groups {
            let (k, n) = (&p.kinds[g.kind], &self.kinds[g.kind]);
            for slot in g.slots() {
                let place = p.place(s, slot);
                if place.cell != GONE {
                    let id = n.number[k.index(place)];
                    if id == 0 {
                        return None;
                    }
                    ids[slot] = id;
                }
            }
            if g.count > 1 {
                sort(&mut ids[g.slots()]);
            }
        }
        Some(ids)
    }

    #[inline]
    pub fn key(&self, phase: u16, ids: &Ids) -> u64 {
        let span = &self.phases[phase as usize];
        let mut key = 0;
        for g in &span.groups {
            let sets = &self.kinds[g.group.kind].sets;
            let rank: u64 = sets.iter().zip(&ids[g.group.slots()]).map(|(row, &id)| row[id as usize]).sum();
            key = key * g.size + rank;
        }
        span.first + key
    }

    /// A lower bound on the moves this state needs, or `None` if it cannot get there.
    #[inline]
    pub fn moves_left(&self, phase: u16, ids: &Ids) -> Option<u32> {
        let span = &self.phases[phase as usize];
        let mut most = 0;
        for g in &span.groups {
            let left = &self.kinds[g.group.kind].left;
            if !left.is_empty() {
                for &id in &ids[g.group.slots()] {
                    most = most.max(left[id as usize]);
                }
            }
        }
        for &f in &span.fruit {
            let mut least = NEVER;
            for g in span.groups.iter().filter(|g| g.snake) {
                let meals = &self.kinds[g.group.kind].meals[f];
                for &id in &ids[g.group.slots()] {
                    least = least.min(meals[id as usize]);
                }
            }
            most = most.max(least);
        }
        if most == NEVER { None } else { Some(most as u32) }
    }

    /// The phase of a key, and the numbers of its objects' places.
    #[inline]
    pub fn ids_of_key(&self, key: u64) -> (u16, Ids) {
        let phase = if self.phases.len() == 1 { 0 } else { self.phases.partition_point(|s| s.first <= key) - 1 };
        let span = &self.phases[phase];
        let mut key = key - span.first;
        let mut ids = [0; MAX_OBJECTS];
        for g in span.groups.iter().rev() {
            let sets = &self.kinds[g.group.kind].sets;
            let mut rank = key % g.size;
            key /= g.size;
            for j in (0..g.group.count).rev() {
                let id = if j == 0 { rank as usize } else { sets[j].partition_point(|&x| x <= rank) - 1 };
                ids[g.group.first + j] = id as u32;
                rank -= sets[j][id];
            }
        }
        (phase as u16, ids)
    }

    #[inline]
    pub fn pos(&self, key: u64) -> Pos {
        let (phase, ids) = self.ids_of_key(key);
        let mut s = Pos { phase, ..Pos::EMPTY };
        for g in &self.phases[phase as usize].groups {
            for slot in g.group.slots() {
                if ids[slot] != 0 {
                    let place = self.kinds[g.group.kind].places[ids[slot] as usize - 1];
                    s.at[slot] = place.cell;
                    if g.snake {
                        s.links[slot] = place.links;
                    }
                }
            }
        }
        s
    }

    /// Counts, per kind and index in `Kind::places`, the places a state uses.
    pub fn count_places(&self, key: u64, counts: &mut [Vec<u64>]) {
        let (phase, ids) = self.ids_of_key(key);
        for g in &self.phases[phase as usize].groups {
            for &id in ids[g.group.slots()].iter().filter(|&&id| id != 0) {
                counts[g.group.kind][self.kinds[g.group.kind].index[id as usize - 1] as usize] += 1;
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
