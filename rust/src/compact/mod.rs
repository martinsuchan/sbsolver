//! Breadth-first search for big levels without portals (docs/013, fruit: docs/016).
//!
//! It answers the same question as `search::bfs`, in a fraction of the memory:
//!
//! - a state is one integer (`places`), and the visited set stores only the part of
//!   it that its position does not tell (`table`). The set is exact.
//! - moves are tried on the state in place (`board`).
//! - no state keeps its parent. The states of the current layer carry the number of
//!   their ancestor in one middle layer, and small searches then fill in the path.
//! - if a solution length is known, states that cannot win within it are dropped.
//!
//! The order of states inside a layer depends on the threads, so of several shortest
//! solutions any may come out. The set of states in each layer does not.
//! `tests/compact.rs` compares every layer with `search::bfs`.

pub mod board;
pub mod places;
pub mod table;

use crate::level::{Dir, Level};
use crate::memory;
use crate::moves::Move;
use crate::physics::{self, Sim, State};
use crate::search::{Limits, SearchResult, progress_line};
use board::{Board, Outcome};
use places::{Distances, Goal, Numbering, Places, Pos};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use table::{Home, Visited, keys_per_line, outside};

pub use places::supports;

const TOO_MANY_PLACES: &str = "too many places for a 64-bit key";

/// Whether [`solve`] can search the level: [`supports`] accepts it, and its states fit
/// in a 64-bit key. Nine boxes that can go anywhere do not (Box_One_Bird_05b, docs/015).
pub fn takes(lv: &Level) -> Result<(), String> {
    supports(lv)?;
    let places = Places::new(lv, &Sim::new(lv).initial_state()?);
    Numbering::full(&places, &Distances::none(&places)).map(|_| ()).ok_or(TOO_MANY_PLACES.into())
}

/// States per piece of a layer, the unit of work for a thread.
const PIECE: usize = 1 << 13;
/// Inserts a thread collects, so that their memory is on its way when they run.
const BATCH: usize = 64;
/// The middle layer, if no solution length is known.
const MIDDLE: u32 = 32;
const FIRST_TABLE: u64 = 4 << 20;
const GROWTH: u64 = 4;
/// The main table grows once it is this full, if it still may.
const CROWDED: f64 = 0.8;
/// Share of the free memory for the main table. The rest is for the layers and the
/// wide tables.
const MAIN_SHARE: f64 = 0.7;

/// Part of a layer: fixed-size records of a key and, after the middle layer, the
/// number of the state's ancestor there.
struct Piece {
    numbering: Arc<Numbering>,
    tagged: bool,
    len: usize,
    /// The records, then 8 spare bytes so that any key can be read as a u64.
    bytes: Vec<u8>,
    /// Counts the bytes of all pieces alive.
    gauge: Arc<AtomicU64>,
}

impl Piece {
    #[inline(always)]
    fn get(&self, i: usize) -> (u64, u32) {
        let width = self.numbering.width;
        let at = i * (width + if self.tagged { 4 } else { 0 });
        let word = u64::from_le_bytes(self.bytes[at..at + 8].try_into().unwrap());
        let key = word & (u64::MAX >> (64 - 8 * width));
        let tag = if self.tagged { u32::from_le_bytes(self.bytes[at + width..at + width + 4].try_into().unwrap()) } else { 0 };
        (key, tag)
    }
}

impl Drop for Piece {
    fn drop(&mut self) {
        self.gauge.fetch_sub(self.bytes.capacity() as u64, Relaxed);
    }
}

/// Collects records into pieces.
struct Sink {
    numbering: Arc<Numbering>,
    tagged: bool,
    record: usize,
    len: usize,
    bytes: Vec<u8>,
    done: Vec<Arc<Piece>>,
    gauge: Arc<AtomicU64>,
}

impl Sink {
    fn new(numbering: &Arc<Numbering>, tagged: bool, gauge: &Arc<AtomicU64>) -> Sink {
        let record = numbering.width + if tagged { 4 } else { 0 };
        Sink { numbering: numbering.clone(), tagged, record, len: 0, bytes: Vec::new(), done: Vec::new(), gauge: gauge.clone() }
    }

    #[inline(always)]
    fn push(&mut self, key: u64, tag: u32) {
        if self.len == PIECE || self.bytes.capacity() == 0 {
            self.cut();
            // The first piece starts small, so that small layers stay small.
            let records = if self.done.is_empty() { PIECE / 128 } else { PIECE };
            self.bytes.reserve_exact(records * self.record + 8);
        }
        self.bytes.extend_from_slice(&key.to_le_bytes()[..self.numbering.width]);
        if self.tagged {
            self.bytes.extend_from_slice(&tag.to_le_bytes());
        }
        self.len += 1;
    }

    fn cut(&mut self) {
        if self.len > 0 {
            let mut bytes = std::mem::take(&mut self.bytes);
            bytes.extend_from_slice(&[0; 8]);
            self.gauge.fetch_add(bytes.capacity() as u64, Relaxed);
            let (numbering, gauge) = (self.numbering.clone(), self.gauge.clone());
            self.done.push(Arc::new(Piece { numbering, tagged: self.tagged, len: self.len, bytes, gauge }));
            self.len = 0;
        }
    }

    fn finish(mut self) -> Vec<Arc<Piece>> {
        self.cut();
        self.done
    }
}

/// A layer being expanded.
struct Layer {
    pieces: Vec<Mutex<Option<Arc<Piece>>>>,
    /// Number of the first state of each piece within the layer.
    first: Vec<u64>,
    size: u64,
    /// The next piece to take.
    next: AtomicUsize,
    /// States expanded so far.
    done: AtomicU64,
    /// Set to send every thread home after its current piece.
    pause: AtomicBool,
    /// The tag of a state from which the goal was reached.
    found: Mutex<Option<u32>>,
    bounds_hits: AtomicU64,
}

impl Layer {
    fn new(pieces: Vec<Arc<Piece>>) -> Layer {
        let mut size = 0;
        let mut first = Vec::with_capacity(pieces.len());
        for p in &pieces {
            first.push(size);
            size += p.len as u64;
        }
        Layer {
            pieces: pieces.into_iter().map(|p| Mutex::new(Some(p))).collect(),
            first,
            size,
            next: AtomicUsize::new(0),
            done: AtomicU64::new(0),
            pause: AtomicBool::new(false),
            found: Mutex::new(None),
            bounds_hits: AtomicU64::new(0),
        }
    }

    /// Pieces no thread has taken yet.
    fn left(&self) -> usize {
        self.pieces.len().saturating_sub(self.next.load(Relaxed))
    }
}

/// The middle layer, kept so that a tag can be turned back into a state.
struct Middle {
    pieces: Vec<Arc<Piece>>,
    first: Vec<u64>,
}

impl Middle {
    fn state(&self, tag: u32) -> Pos {
        let i = self.first.partition_point(|&f| f <= tag as u64) - 1;
        let p = &self.pieces[i];
        p.numbering.pos(p.get((tag as u64 - self.first[i]) as usize).0)
    }
}

/// One search: from a state to a goal.
struct Job {
    start: Pos,
    goal: Goal,
    /// Look for paths of at most this many moves.
    bound: Option<u32>,
    /// Depth of the middle layer, at least 1.
    middle: u32,
}

enum End {
    /// The goal is this many moves away; the state of the middle layer on the way
    /// there, if the path is longer than that.
    Found(u32, Option<Pos>),
    /// There is no (other) state to look at.
    Exhausted,
    /// A limit was reached.
    Stopped(String),
}

struct Ran {
    end: End,
    /// Layers completely expanded.
    depth: u32,
    /// States of complete layers; for a stopped search, all that were stored.
    states: u64,
    expanded: u64,
    /// Most bytes held at once (tables and layers).
    peak: u64,
    bounds_hits: u64,
    /// Sizes of the complete layers.
    layers: Vec<u64>,
}

struct Search<'a> {
    places: &'a Places,
    limits: &'a Limits,
    clock: Instant,
    /// When the next progress line is due.
    next_report: f64,
    /// Put before the depth in progress lines.
    label: String,
}

/// Breadth-first search like `search::bfs`, for levels that [`supports`] accepts.
///
/// With `Limits::bound` = B a solution it returns is still a shortest one, as no
/// state that can win within B moves is dropped. If there is none, the result says
/// only that (`stopped`), with `depth` = B.
pub fn solve(lv: &Level, limits: &Limits) -> Result<SearchResult, String> {
    supports(lv).map_err(|why| format!("{}: the compact search cannot take it: {why}", lv.name))?;
    let mut sim = Sim::new(lv);
    let init = sim.initial_state()?;
    let places = Places::new(lv, &init);
    let mut search = Search {
        places: &places,
        limits,
        clock: Instant::now(),
        next_report: limits.progress.unwrap_or(f64::INFINITY),
        label: String::new(),
    };
    let mut result = SearchResult {
        method: "compact",
        solution: None,
        proven: false,
        stopped: None,
        bound: limits.bound,
        states: 1,
        expanded: 0,
        depth: 0,
        layers: vec![1],
        seconds: 0.0,
        bounds_hits: 0,
        quirks: 0,
        bytes_per_state: 0.0,
        bytes: 0,
    };
    if init.is_won() {
        (result.solution, result.proven) = (Some(Vec::new()), true);
        return Ok(result);
    }
    let start = places.pos(&init);
    let middle = limits.bound.map_or(MIDDLE, |b| b / 2).max(1);
    let ran = search.run(&Job { start, goal: Goal::Exit, bound: limits.bound, middle })?;
    match ran.end {
        End::Found(moves, ancestor) => {
            // The big tables are gone by now; these searches need far less.
            let quiet = Limits { max_states: None, max_seconds: None, ..limits.clone() };
            let mut search = Search { limits: &quiet, label: "path ".into(), ..search };
            let path = search.path(&start, &Goal::Exit, moves, ancestor.map(|a| (a, middle)))?;
            result.solution = Some(replay(&places, &mut sim, init, &path)?);
            result.proven = true;
        }
        End::Exhausted => match limits.bound {
            None => result.proven = true,
            Some(b) => result.stopped = Some(format!("no solution within {b} moves")),
        },
        End::Stopped(why) => result.stopped = Some(why),
    }
    result.depth = match (&result.stopped, limits.bound) {
        (Some(why), Some(b)) if why.starts_with("no solution") => b,
        _ => ran.depth,
    };
    result.layers = ran.layers;
    result.states = ran.states;
    result.expanded = ran.expanded;
    result.seconds = search.seconds();
    result.bounds_hits = ran.bounds_hits + sim.bounds_hits;
    result.quirks = sim.quirks;
    result.bytes = ran.peak;
    result.bytes_per_state = ran.peak as f64 / ran.states as f64;
    Ok(result)
}

/// Turns the states strictly between the start and the win into moves, by the
/// reference physics.
fn replay(places: &Places, sim: &mut Sim, mut st: State, path: &[Pos]) -> Result<Vec<Move>, String> {
    let mut moves = Vec::new();
    for j in 0..=path.len() {
        let wanted = path.get(j).map(|s| places.canonical(s));
        let mut found = None;
        'tries: for snake in 0..places.snakes {
            for dir in Dir::ALL {
                let next = match (sim.step(&st, snake, dir), wanted) {
                    (physics::Outcome::Moved(s), Some(w)) if places.canonical(&places.pos(&s)) == w => s,
                    (physics::Outcome::Won(s), None) => s,
                    _ => continue,
                };
                found = Some((Move { snake, dir }, next));
                break 'tries;
            }
        }
        let Some((m, next)) = found else { return Err(format!("internal error: no move {} leads along the solution found", j + 1)) };
        moves.push(m);
        st = next;
    }
    Ok(moves)
}

impl Search<'_> {
    fn seconds(&self) -> f64 {
        self.clock.elapsed().as_secs_f64()
    }

    /// The states strictly between `from` and the goal, which is `n` moves away.
    /// `middle` is one of them and its distance, if known. Each search halves the
    /// way, so they get small quickly and no layer has to be kept.
    fn path(&mut self, from: &Pos, goal: &Goal, n: u32, middle: Option<(Pos, u32)>) -> Result<Vec<Pos>, String> {
        if n <= 1 {
            return Ok(Vec::new());
        }
        let (mid, at) = match middle {
            Some(m) => m,
            None => match self.run(&Job { start: *from, goal: *goal, bound: Some(n), middle: n / 2 })?.end {
                End::Found(moves, Some(mid)) if moves == n => (mid, n / 2),
                End::Stopped(why) => return Err(format!("a solution exists, but not enough room to rebuild it: {why}")),
                _ => return Err(format!("internal error: lost a path of {n} moves")),
            },
        };
        let mut path = self.path(from, &Goal::State(mid), at, None)?;
        path.push(mid);
        path.extend(self.path(&mid, goal, n - at, None)?);
        Ok(path)
    }

    fn run(&mut self, job: &Job) -> Result<Ran, String> {
        let places = self.places;
        let distances = match job.bound {
            Some(_) => places.distances(&job.goal),
            None => Distances::none(places),
        };
        let full = Arc::new(Numbering::full(places, &distances).ok_or_else(|| format!("the compact search cannot take this level: {TOO_MANY_PLACES} (--method bfs can)"))?);
        let no_memory = || "memory limit reached (no room for the first table)".to_string();

        // Sizes of the main table: the largest this run may use, divided by GROWTH
        // until small. The last growth then needs little more than the final table.
        let (first, mut cap) = match self.limits.table_bytes {
            Some(sizes) => sizes,
            None => {
                let cap = self.limits.memory.as_ref().map_or(u64::MAX, |g| (g.room().max(0) as f64 * MAIN_SHARE) as u64);
                let mut first = cap;
                while first > FIRST_TABLE {
                    first /= GROWTH;
                }
                (first, cap)
            }
        };
        let mut visited = Visited::new(&full, &full, first, 0).ok_or_else(no_memory)?;
        visited.insert(places, &job.start);
        visited.len.store(1, Relaxed);
        set_growth(&mut visited, cap);

        let gauge = Arc::new(AtomicU64::new(0));
        let mut sink = Sink::new(&full, false, &gauge);
        sink.push(visited.full_key(places, &job.start), 0);
        let mut pieces = sink.finish();
        let mut middle: Option<Middle> = None;
        let mut ran = Ran { end: End::Exhausted, depth: 0, states: 0, expanded: 0, peak: 0, bounds_hits: 0, layers: Vec::new() };
        loop {
            let layer = Layer::new(std::mem::take(&mut pieces));
            if layer.size == 0 {
                return Ok(ran);
            }
            ran.states += layer.size;
            ran.layers.push(layer.size);
            if self.limits.verbose && self.label.is_empty() {
                self.print_depth(&ran, &layer, &visited);
            }
            if ran.depth == job.middle {
                if layer.size > u32::MAX as u64 {
                    return Err("the middle layer is too large to number".into());
                }
                let pieces = layer.pieces.iter().map(|p| p.lock().unwrap().clone().unwrap()).collect();
                middle = Some(Middle { pieces, first: layer.first.clone() });
            }
            while layer.left() > 0 {
                let mut stop = self.over_limit(visited.len());
                if stop.is_none() && visited.len() >= visited.grow_at {
                    self.grow(&mut visited, &distances, &mut cap);
                    set_growth(&mut visited, cap);
                }
                if stop.is_none() && visited.needs_wide() {
                    let bytes = visited.next_wide();
                    let room = self.limits.memory.as_ref().is_none_or(|g| g.can_grow(bytes as i64));
                    if !room || !visited.add_wide(bytes, self.limits.threads) {
                        stop = Some(format!("memory limit reached (no room for {} more)", memory::gb(bytes as i64)));
                    }
                }
                if stop.is_none() {
                    stop = self.expand(job, &layer, &visited, ran.depth, ran.expanded, &gauge, &mut pieces);
                }
                ran.peak = ran.peak.max(visited.bytes() + gauge.load(Relaxed));
                let found = *layer.found.lock().unwrap();
                if found.is_some() || stop.is_some() {
                    ran.expanded += layer.done.load(Relaxed);
                    ran.bounds_hits += layer.bounds_hits.load(Relaxed);
                    ran.end = match (found, stop) {
                        (Some(tag), _) => End::Found(ran.depth + 1, middle.map(|m| m.state(tag))),
                        (None, why) => {
                            ran.states = visited.len();
                            End::Stopped(why.unwrap())
                        }
                    };
                    return Ok(ran);
                }
            }
            ran.expanded += layer.size;
            ran.bounds_hits += layer.bounds_hits.load(Relaxed);
            ran.depth += 1;
        }
    }

    /// Expands pieces of a layer on all threads until none is left, a limit is
    /// reached (then it returns the reason), the goal is found, or the tables need
    /// attention. New states go to `out`.
    #[allow(clippy::too_many_arguments)]
    fn expand(
        &mut self,
        job: &Job,
        layer: &Layer,
        visited: &Visited,
        depth: u32,
        expanded: u64,
        gauge: &Arc<AtomicU64>,
        out: &mut Vec<Arc<Piece>>,
    ) -> Option<String> {
        layer.pause.store(false, Relaxed);
        let worker = Worker { places: self.places, job, layer, visited, depth, gauge };
        let threads = self.limits.threads.clamp(1, layer.left());
        if threads == 1 && layer.left() == 1 {
            out.extend(worker.work());
            self.report(layer, visited, depth, expanded, gauge);
            return None;
        }
        let mut stop = None;
        std::thread::scope(|scope| {
            // Every worker holds a sender; the channel closes when the last one is done.
            let (sender, done) = channel::<()>();
            let handles: Vec<_> = (0..threads)
                .map(|_| {
                    let (sender, worker) = (sender.clone(), &worker);
                    scope.spawn(move || {
                        let _sender = sender;
                        worker.work()
                    })
                })
                .collect();
            drop(sender);
            while done.recv_timeout(Duration::from_millis(50)) == Err(RecvTimeoutError::Timeout) {
                if stop.is_none() {
                    stop = self.over_limit(visited.len());
                    if stop.is_some() {
                        layer.pause.store(true, Relaxed);
                    }
                }
                self.report(layer, visited, depth, expanded, gauge);
            }
            for h in handles {
                out.extend(h.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic)));
            }
        });
        stop
    }

    /// Moves the states into a larger main table, numbering the places that are
    /// common by now.
    fn grow(&self, visited: &mut Visited, distances: &Distances, cap: &mut u64) {
        let old = visited.main.bytes();
        let mut main = old.saturating_mul(GROWTH).min(*cap);
        if let Some(guard) = &self.limits.memory {
            main = main.min((guard.room().max(0) as f64 * 0.9) as u64);
        }
        let threads = self.limits.threads;
        let new = if main < old / 2 * 3 {
            None
        } else {
            let common = choose_common(self.places, visited, distances, main, threads);
            Visited::new(&visited.full, &common, main, if main >= 64 << 20 { main / 16 } else { 0 })
        };
        let Some(new) = new else {
            // No room. The wide tables take what no longer fits.
            *cap = old;
            return;
        };
        new.take_over(self.places, visited, threads);
        if self.limits.verbose && self.label.is_empty() {
            println!(
                "{}  table {} -> {}: {} of {} places, {:.1} of {:.1} bits, {} keys a line, {} states outside, {:.1} s",
                self.limits.progress_prefix,
                size(old),
                size(new.main.bytes()),
                new.common.sizes().iter().sum::<usize>(),
                new.full.sizes().iter().sum::<usize>(),
                (new.common.space as f64).log2(),
                (new.full.space as f64).log2(),
                new.main.slots() / new.main.lines() as u64,
                memory::group(new.outside()),
                self.seconds()
            );
        }
        *visited = new;
    }

    fn over_limit(&self, states: u64) -> Option<String> {
        self.limits.reached(states, self.seconds())
    }

    fn report(&mut self, layer: &Layer, visited: &Visited, depth: u32, expanded: u64, gauge: &AtomicU64) {
        let t = self.seconds();
        if t < self.next_report {
            return;
        }
        self.next_report = t + self.limits.progress.unwrap_or(f64::INFINITY);
        let done = layer.done.load(Relaxed);
        let what = format!("{}depth {depth:<3} layer {:>13} of {:<13}", self.label, memory::group(done), memory::group(layer.size));
        progress_line(self.limits, t, &what, visited.len(), expanded + done, visited.bytes() + gauge.load(Relaxed));
    }

    fn print_depth(&self, ran: &Ran, layer: &Layer, visited: &Visited) {
        println!(
            "{}  depth {}: {} states in layer, {} total, {:.1} s, tables {} ({:.0} % full, {} outside)",
            self.limits.progress_prefix,
            ran.depth,
            memory::group(layer.size),
            memory::group(ran.states),
            self.seconds(),
            size(visited.bytes()),
            (visited.len() - visited.outside()) as f64 / visited.main.slots() as f64 * 100.0,
            memory::group(visited.outside())
        );
    }
}

/// When the main table should next grow; never if it may not.
fn set_growth(visited: &mut Visited, cap: u64) {
    visited.grow_at = if visited.main.bytes() < cap { (visited.main.slots() as f64 * CROWDED) as u64 } else { u64::MAX };
}

fn size(bytes: u64) -> String {
    if bytes < 1 << 30 { format!("{:.0} MB", bytes as f64 / (1u64 << 20) as f64) } else { memory::gb(bytes as i64) }
}

/// Picks the places worth numbering for a main table of `bytes`: the fewer there
/// are, the more keys fit into a line, but states with any other place cost several
/// times as much in the wide tables. The places are ranked by how many visited
/// states use them.
fn choose_common(places: &Places, visited: &Visited, distances: &Distances, bytes: u64, threads: usize) -> Arc<Numbering> {
    // A sample of some ten million states is plenty.
    let every = (visited.len() >> 24).max(1) as usize;
    let counts = visited.for_each(every, threads, |local: &mut (Vec<Vec<u64>>, u64), numbering, key| {
        if local.0.is_empty() {
            local.0 = places.kinds.iter().map(|k| vec![0; k.places.len()]).collect();
        }
        numbering.count_places(key, &mut local.0);
        local.1 += 1;
    });
    let states: u64 = counts.iter().map(|c| c.1).sum();
    let used: Vec<Vec<(u64, u32)>> = (0..places.kinds.len())
        .map(|k| {
            let total = |i: usize| counts.iter().filter(|c| !c.0.is_empty()).map(|c| c.0[k][i]).sum::<u64>();
            let mut v: Vec<(u64, u32)> = (0..places.kinds[k].places.len()).map(|i| (total(i), i as u32)).collect();
            v.sort_unstable_by_key(|&(n, i)| (std::cmp::Reverse(n), i));
            v
        })
        .collect();
    let wide_cost = 64.0 / keys_per_line(visited.full.space, bytes / 16) as f64;
    let most = used.iter().filter_map(|v| v.first()).map(|v| v.0).max().unwrap_or(0);
    let mut best = (f64::INFINITY, 0);
    let mut least = 0u64;
    while least <= most {
        // Keep places used at least `least` times.
        let kept: Vec<usize> = used.iter().map(|v| v.partition_point(|&(n, _)| n >= least)).collect();
        let dropped = used.iter().zip(&kept).map(|(v, &n)| v[n..].iter().map(|x| x.0).sum::<u64>()).sum::<u64>();
        let space = places.space(&kept);
        if space < visited.full.space as f64 * 1.5 {
            // Deeper states use the rare places more often than those seen so far.
            let outside = (4.0 * dropped as f64 / states as f64).min(1.0);
            let main_cost = 64.0 / keys_per_line(space as u64 + 1, bytes) as f64;
            let cost = main_cost * (1.0 - outside) + wide_cost * outside;
            if cost < best.0 {
                best = (cost, least);
            }
        }
        least += 1 + least / 16;
    }
    if best.1 == 0 {
        return visited.full.clone();
    }
    let keep = used.iter().map(|v| v.iter().take_while(|x| x.0 >= best.1).map(|x| x.1).collect()).collect();
    Numbering::new(places, keep, distances).map_or_else(|| visited.full.clone(), Arc::new)
}

/// What one thread needs to expand pieces of a layer.
struct Worker<'a> {
    places: &'a Places,
    job: &'a Job,
    layer: &'a Layer,
    visited: &'a Visited,
    depth: u32,
    gauge: &'a Arc<AtomicU64>,
}

/// A state waiting to be inserted: its home in the main table under the short key,
/// or only its full key.
struct Pending {
    home: Option<Home>,
    key: u64,
    tag: u32,
}

impl Worker<'_> {
    fn work(&self) -> Vec<Arc<Piece>> {
        let Worker { places, job, layer, visited, depth, gauge } = *self;
        let mut board = Board::new(places);
        let tagged = depth >= job.middle;
        let mut common = Sink::new(&visited.common, tagged, gauge);
        let mut rare = Sink::new(&visited.full, tagged, gauge);
        let mut pending: Vec<Pending> = Vec::with_capacity(BATCH);
        let mut new = 0u64;
        let mut flush = |pending: &mut Vec<Pending>, new: &mut u64| {
            for s in pending.drain(..) {
                let (sink, is_new) = match s.home {
                    Some(home) => (&mut common, visited.insert_common(places, s.key, home)),
                    None => (&mut rare, visited.insert_wide(s.key)),
                };
                if is_new {
                    sink.push(s.key, s.tag);
                    *new += 1;
                }
            }
        };
        // A path to a state ends in the last layer; there only that state counts.
        let target = match &job.goal {
            Goal::State(t) if job.bound == Some(depth + 1) => Some(places.canonical(t)),
            _ => None,
        };
        'pieces: while !layer.pause.load(Relaxed) {
            let i = layer.next.fetch_add(1, Relaxed);
            let Some(slot) = layer.pieces.get(i) else { break };
            let piece = slot.lock().unwrap().take().expect("a piece is taken once");
            for j in 0..piece.len {
                let (key, ancestor) = piece.get(j);
                let tag = if depth == job.middle { (layer.first[i] + j as u64) as u32 } else { ancestor };
                board.load(&piece.numbering.pos(key));
                for snake in 0..places.snakes {
                    for d in 0..4 {
                        match board.step(snake, d) {
                            Outcome::Refused | Outcome::Dead => continue,
                            Outcome::Won if matches!(job.goal, Goal::State(_)) => continue,
                            Outcome::Won => {
                                *layer.found.lock().unwrap() = Some(tag);
                                layer.pause.store(true, Relaxed);
                                break 'pieces;
                            }
                            Outcome::Moved => {}
                        }
                        let (numbering, ids) = match visited.common.ids(places, &board.next) {
                            Some(ids) => (&visited.common, ids),
                            None => (&visited.full, visited.full.ids(places, &board.next).unwrap_or_else(|| outside())),
                        };
                        if job.bound.is_some_and(|b| numbering.moves_left(board.next.phase, &ids).is_none_or(|left| depth + 1 + left > b)) {
                            continue;
                        }
                        if let Some(t) = &target {
                            if places.canonical(&board.next) == *t {
                                *layer.found.lock().unwrap() = Some(tag);
                                layer.pause.store(true, Relaxed);
                                break 'pieces;
                            }
                            continue;
                        }
                        let key = numbering.key(board.next.phase, &ids);
                        let home = if Arc::ptr_eq(numbering, &visited.common) {
                            let home = visited.main.home(key);
                            visited.main.prefetch(home);
                            Some(home)
                        } else {
                            None
                        };
                        pending.push(Pending { home, key, tag });
                        if pending.len() == BATCH {
                            flush(&mut pending, &mut new);
                        }
                    }
                }
            }
            flush(&mut pending, &mut new);
            visited.len.fetch_add(std::mem::take(&mut new), Relaxed);
            layer.done.fetch_add(piece.len as u64, Relaxed);
            if visited.len() >= visited.grow_at || visited.needs_wide() {
                layer.pause.store(true, Relaxed);
            }
        }
        layer.bounds_hits.fetch_add(board.bounds_hits, Relaxed);
        let mut out = common.finish();
        out.extend(rare.finish());
        out
    }
}
