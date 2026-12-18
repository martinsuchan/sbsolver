//! Searches over the move graph: breadth-first (proves the shortest solution)
//! and greedy best-first (finds some solution quickly). This breadth-first search
//! takes every level and is the reference for the one in `compact`.
//!
//! States live in a `Store`: fixed-length keys in one arena, a parent link and
//! the move that led there, and a hash table of indices into the arena.

use crate::key::Codec;
use crate::level::{Dir, Level};
use crate::memory::{self, MemoryGuard};
use crate::moves::Move;
use crate::physics::{Outcome, Sim, State};
use hashbrown::HashTable;
use rustc_hash::FxHasher;
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::hash::Hasher;
use std::sync::Arc;
use std::time::Instant;

/// When a search stops, and what it prints on the way.
#[derive(Clone)]
pub struct Limits {
    /// Stop after this many stored states (`None`: no limit).
    pub max_states: Option<u64>,
    /// Stop after this many seconds (`None`: no limit).
    pub max_seconds: Option<f64>,
    /// Stop when memory runs out (`None`: no memory check).
    pub memory: Option<Arc<MemoryGuard>>,
    /// Worker threads for BFS (greedy is serial).
    pub threads: usize,
    /// Seconds between progress lines on stdout (`None`: silent).
    pub progress: Option<f64>,
    /// Put before every progress line (the level name in batch runs).
    pub progress_prefix: String,
    /// BFS: one line per completed depth as well.
    pub verbose: bool,
    /// Size of one block of the state store. Tests make it small so that a
    /// small search crosses block boundaries.
    pub block_bytes: usize,
    /// Store states that differ only by swapped snakes or identical boxes once
    /// (docs/010). Changes no answer.
    pub merge: bool,
    /// The level is known to have a solution of this length. The compact search then
    /// drops states that cannot win within it; the other searches ignore it.
    pub bound: Option<u32>,
    /// First and largest size of the compact search's main table, in bytes (`None`:
    /// as `memory` allows). Tests make it small, so that it grows and overflows.
    pub table_bytes: Option<(u64, u64)>,
}

impl Limits {
    /// Why a search that holds `states` states after `seconds` must stop, if it must.
    pub(crate) fn reached(&self, states: u64, seconds: f64) -> Option<String> {
        if let Some(max) = self.max_states.filter(|&max| states >= max) {
            return Some(format!("state limit {} reached", memory::group(max)));
        }
        if let Some(max) = self.max_seconds.filter(|&max| seconds >= max) {
            return Some(format!("time limit {max} s reached"));
        }
        let why = self.memory.as_ref()?.should_stop()?;
        Some(format!("memory limit reached ({why})"))
    }
}

/// One progress line: elapsed, `what` the search is doing, states stored,
/// expansions per second, the search's memory and the free RAM.
pub(crate) fn progress_line(limits: &Limits, t: f64, what: &str, stored: u64, expanded: u64, bytes: u64) {
    let free = limits.memory.as_ref().map(|g| format!("  free {}", memory::gb(g.last_available()))).unwrap_or_default();
    println!(
        "{}{t:>7.0}s  {what}  stored {:>13}  {:>6.0}k/s  {:>7.0} MB{free}",
        limits.progress_prefix,
        memory::group(stored),
        expanded as f64 / t.max(0.001) / 1000.0,
        bytes as f64 / (1 << 20) as f64,
    );
}

impl Default for Limits {
    /// No limits, no output, all cores: for tests and small levels.
    fn default() -> Self {
        let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
        Limits {
            max_states: None,
            max_seconds: None,
            memory: None,
            threads,
            progress: None,
            progress_prefix: String::new(),
            verbose: false,
            block_bytes: 64 << 20,
            merge: true,
            bound: None,
            table_bytes: None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SearchResult {
    pub method: &'static str,
    pub solution: Option<Vec<Move>>,
    /// Breadth-first searches only: the solution is a shortest one, or (with no
    /// solution) none exists.
    pub proven: bool,
    /// Why the search stopped early (limit reached), if it did.
    pub stopped: Option<String>,
    /// The known length the search was bounded by (`Limits::bound`), if it was.
    pub bound: Option<u32>,
    pub states: u64,
    pub expanded: u64,
    /// Deepest BFS layer completed.
    pub depth: u32,
    /// Breadth-first searches: how many states each depth has, as far as all of them
    /// are known. Both searches must agree on it (tests/compact.rs).
    pub layers: Vec<u64>,
    pub seconds: f64,
    pub bounds_hits: u64,
    pub quirks: u64,
    pub bytes_per_state: f64,
    /// Bytes held by the search's data at the end (estimate).
    pub bytes: u64,
}

/// The visited states. Each record is the key, the parent index (u32 LE) and the
/// move that led there; records live in fixed-size blocks, so the store grows in
/// small steps instead of doubling one huge array. A hash table maps keys to
/// record indices.
struct Store {
    stride: usize,
    rec: usize,
    shift: u32,
    per_block: usize,
    blocks: Vec<Vec<u8>>,
    len: usize,
    table: HashTable<u32>,
}

fn hash_key(k: &[u8]) -> u64 {
    let mut h = FxHasher::default();
    h.write(k);
    h.finish()
}

/// Bytes per hash-table bucket: a u32 index and a control byte.
const BUCKET_BYTES: usize = 5;

impl Store {
    fn new(stride: usize, block_bytes: usize) -> Store {
        let rec = stride + 5;
        let shift = (block_bytes / rec).max(1).ilog2();
        Store { stride, rec, shift, per_block: 1 << shift, blocks: Vec::new(), len: 0, table: HashTable::new() }
    }

    fn len(&self) -> usize {
        self.len
    }

    #[inline]
    fn record(&self, i: u32) -> &[u8] {
        let i = i as usize;
        let o = (i & (self.per_block - 1)) * self.rec;
        &self.blocks[i >> self.shift][o..o + self.rec]
    }

    #[inline]
    fn key(&self, i: u32) -> &[u8] {
        &self.record(i)[..self.stride]
    }

    fn parent(&self, i: u32) -> u32 {
        let r = self.record(i);
        u32::from_le_bytes(r[self.stride..self.stride + 4].try_into().unwrap())
    }

    fn mv(&self, i: u32) -> u8 {
        self.record(i)[self.stride + 4]
    }

    fn contains(&self, k: &[u8]) -> bool {
        self.table.find(hash_key(k), |&i| self.key(i) == k).is_some()
    }

    /// Insert a key unless present; returns the new index.
    fn insert(&mut self, k: &[u8], parent: u32, mv: u8) -> Option<u32> {
        let h = hash_key(k);
        if self.table.find(h, |&i| self.key(i) == k).is_some() {
            return None;
        }
        let idx = self.len as u32;
        if self.len >> self.shift == self.blocks.len() {
            // Only the first block starts small, so tiny searches stay tiny.
            let first = if self.blocks.is_empty() { 4096 * self.rec } else { usize::MAX };
            self.blocks.push(Vec::with_capacity(first.min(self.per_block * self.rec)));
        }
        let (full, rec) = (self.per_block * self.rec, self.rec);
        let block = self.blocks.last_mut().unwrap();
        if block.len() + rec > block.capacity() {
            let want = (block.capacity() * 2).min(full);
            block.reserve_exact(want - block.len());
        }
        block.extend_from_slice(k);
        block.extend_from_slice(&parent.to_le_bytes());
        block.push(mv);
        self.len += 1;
        let (blocks, shift, per, rec, stride) = (&self.blocks, self.shift, self.per_block, self.rec, self.stride);
        self.table.insert_unique(h, idx, |&i| {
            let i = i as usize;
            let o = (i & (per - 1)) * rec;
            hash_key(&blocks[i >> shift][o..o + stride])
        });
        Some(idx)
    }

    /// Bytes that inserting `n` more states would allocate (new blocks, and a
    /// new hash table if it has to grow; the old table is held while the new
    /// one fills). 0 if everything fits.
    fn growth_bytes(&self, n: usize) -> usize {
        let blocks_needed = (self.len + n).div_ceil(self.per_block);
        let mut extra = blocks_needed.saturating_sub(self.blocks.len()) * self.per_block * self.rec;
        if self.table.len() + n > self.table.capacity() {
            extra += ((self.table.len() + n) * 8 / 7).next_power_of_two() * BUCKET_BYTES;
        }
        extra
    }

    fn path(&self, mut i: u32, last: u8) -> Vec<Move> {
        let mut out = vec![decode_move(last)];
        while i != 0 {
            out.push(decode_move(self.mv(i)));
            i = self.parent(i);
        }
        out.reverse();
        out
    }

    fn bytes(&self) -> usize {
        let buckets = if self.table.capacity() == 0 { 0 } else { (self.table.capacity() * 8 / 7).next_power_of_two() };
        self.blocks.iter().map(|b| b.capacity()).sum::<usize>() + buckets * BUCKET_BYTES
    }
}

fn encode_move(snake: usize, d: Dir) -> u8 {
    (snake * 4 + d.index()) as u8
}

fn decode_move(m: u8) -> Move {
    Move { snake: (m / 4) as usize, dir: Dir::ALL[(m % 4) as usize] }
}

struct Run<'a> {
    sim: Sim<'a>,
    codec: Codec,
    store: Store,
    start: Instant,
    limits: Limits,
    expanded: u64,
    extra_bounds_hits: u64,
    extra_quirks: u64,
    /// Bytes held outside the store (greedy's open list).
    other_bytes: usize,
    next_report: f64,
    layers: Vec<u64>,
}

impl<'a> Run<'a> {
    fn new(lv: &'a Level, limits: &Limits) -> Result<(Run<'a>, State), String> {
        let mut sim = Sim::new(lv);
        let init = sim.initial_state()?;
        let codec = Codec::new(lv, limits.merge);
        let mut store = Store::new(codec.stride, limits.block_bytes);
        let mut k = vec![0u8; codec.stride];
        codec.encode(&init, &mut k);
        store.insert(&k, 0, 0);
        let run = Run {
            sim,
            codec,
            store,
            start: Instant::now(),
            limits: limits.clone(),
            expanded: 0,
            extra_bounds_hits: 0,
            extra_quirks: 0,
            other_bytes: 0,
            next_report: limits.progress.unwrap_or(f64::INFINITY),
            layers: Vec::new(),
        };
        Ok((run, init))
    }

    /// The moves that lead to record `i`, then `last`, in the level's own snake
    /// numbers. The store names snakes by slot, so this replays the moves and maps
    /// each slot to the snake that stands in it.
    fn solution(&mut self, i: u32, last: u8) -> Result<Vec<Move>, String> {
        let mut path = self.store.path(i, last);
        let mut st = self.sim.initial_state()?;
        let n = path.len();
        for (j, m) in path.iter_mut().enumerate() {
            m.snake = self.codec.slot_to_snake(&st)[m.snake];
            match self.sim.step(&st, m.snake, m.dir) {
                Outcome::Moved(s) if j + 1 < n => st = s,
                Outcome::Won(_) if j + 1 == n => {}
                other => return Err(format!("internal error: the solution does not replay at move {}: {other:?}", j + 1)),
            }
        }
        Ok(path)
    }

    fn seconds(&self) -> f64 {
        self.start.elapsed().as_secs_f64()
    }

    fn bytes(&self) -> usize {
        self.store.bytes() + self.other_bytes
    }

    /// Why the search must stop now, if it must: states, time or memory.
    fn over_limit(&self) -> Option<String> {
        self.limits.reached(self.store.len() as u64, self.seconds())
    }

    /// Asks the memory guard before the store allocates for `n` more states.
    fn room_for(&self, n: usize) -> Option<String> {
        let guard = self.limits.memory.as_ref()?;
        let extra = self.store.growth_bytes(n);
        if extra == 0 || guard.can_grow(extra as i64) {
            return None;
        }
        Some(format!("memory limit reached (no room for {} more)", memory::gb(extra as i64)))
    }

    /// Prints a progress line if it is time; `what` is the search-specific part.
    fn report(&mut self, what: impl FnOnce() -> String) {
        let t = self.seconds();
        if t < self.next_report {
            return;
        }
        self.next_report = t + self.limits.progress.unwrap_or(f64::INFINITY);
        progress_line(&self.limits, t, &what(), self.store.len() as u64, self.expanded, self.bytes() as u64);
    }

    fn result(&self, method: &'static str, solution: Option<Vec<Move>>, proven: bool, stopped: Option<String>, depth: u32) -> SearchResult {
        SearchResult {
            method,
            solution,
            proven,
            stopped,
            bound: None,
            states: self.store.len() as u64,
            expanded: self.expanded,
            depth,
            layers: self.layers.clone(),
            seconds: self.seconds(),
            bounds_hits: self.sim.bounds_hits + self.extra_bounds_hits,
            quirks: self.sim.quirks + self.extra_quirks,
            bytes_per_state: self.store.bytes() as f64 / self.store.len().max(1) as f64,
            bytes: self.bytes() as u64,
        }
    }
}

/// One worker's output for a chunk of a BFS layer: successors not yet in the
/// store (parent, move, key), in expansion order, and a win if one was found.
#[derive(Default)]
struct ChunkOut {
    keys: Vec<u8>,
    entries: Vec<(u32, u8)>,
    won: Option<(usize, u32, u8)>,
    bounds_hits: u64,
    quirks: u64,
}

fn expand_chunk(lv: &Level, codec: &Codec, store: &Store, from: usize, to: usize) -> ChunkOut {
    let mut sim = Sim::new(lv);
    let mut out = ChunkOut::default();
    let mut key = vec![0u8; codec.stride];
    'parents: for i in from..to {
        let st = codec.decode(store.key(i as u32));
        for k in 0..lv.snakes.len() {
            if st.snakes()[k].is_empty() {
                continue;
            }
            for d in Dir::ALL {
                match sim.step(&st, k, d) {
                    Outcome::Moved(s) => {
                        codec.encode(&s, &mut key);
                        if !store.contains(&key) {
                            out.keys.extend_from_slice(&key);
                            out.entries.push((i as u32, encode_move(k, d)));
                        }
                    }
                    Outcome::Won(_) => {
                        // Entries before the win keep their order; nothing after it matters.
                        out.won = Some((out.entries.len(), i as u32, encode_move(k, d)));
                        break 'parents;
                    }
                    Outcome::Invalid | Outcome::Dead => {}
                }
            }
        }
    }
    out.bounds_hits = sim.bounds_hits;
    out.quirks = sim.quirks;
    out
}

/// Breadth-first search. A solution it returns is a shortest one; if it runs out
/// of states without one, the level has no solution (under these rules).
///
/// Each layer is expanded in batches: worker threads expand chunks and drop
/// successors already in the store, then the main thread inserts the rest in
/// chunk order. The store therefore grows in exactly the order of a serial
/// search, whatever the thread count (tests/bfs_baseline.rs).
pub fn bfs(lv: &Level, limits: &Limits) -> Result<SearchResult, String> {
    let (mut run, init) = Run::new(lv, limits)?;
    if init.is_won() {
        return Ok(run.result("bfs", Some(Vec::new()), true, None, 0));
    }
    const CHUNK: usize = 1024;
    let threads = run.limits.threads.max(1);
    let mut layer_start = 0usize;
    let mut depth = 0u32;
    while layer_start < run.store.len() {
        let layer_end = run.store.len();
        run.layers.push((layer_end - layer_start) as u64);
        if run.limits.verbose {
            println!(
                "{}  depth {depth}: {} states in layer, {} total, {:.1} s",
                run.limits.progress_prefix,
                memory::group((layer_end - layer_start) as u64),
                memory::group(layer_end as u64),
                run.seconds()
            );
        }
        let mut next = layer_start;
        while next < layer_end {
            if let Some(why) = run.over_limit() {
                return Ok(run.result("bfs", None, false, Some(why), depth));
            }
            let done = next - layer_start;
            run.report(|| {
                format!("depth {depth:<3} layer {:>12} of {:<12}", memory::group(done as u64), memory::group((layer_end - layer_start) as u64))
            });
            let batch_end = (next + CHUNK * threads * 8).min(layer_end);
            let chunks: Vec<(usize, usize)> = (next..batch_end).step_by(CHUNK).map(|s| (s, (s + CHUNK).min(batch_end))).collect();
            let outs: Vec<ChunkOut> = if threads == 1 {
                chunks.iter().map(|&(a, b)| expand_chunk(lv, &run.codec, &run.store, a, b)).collect()
            } else {
                let counter = std::sync::atomic::AtomicUsize::new(0);
                let (codec, store, chunks_ref) = (&run.codec, &run.store, &chunks);
                let mut slots: Vec<Option<ChunkOut>> = (0..chunks.len()).map(|_| None).collect();
                std::thread::scope(|scope| {
                    let handles: Vec<_> = (0..threads.min(chunks.len()))
                        .map(|_| {
                            let counter = &counter;
                            scope.spawn(move || {
                                let mut done = Vec::new();
                                loop {
                                    let c = counter.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                                    let Some(&(a, b)) = chunks_ref.get(c) else { break };
                                    done.push((c, expand_chunk(lv, codec, store, a, b)));
                                }
                                done
                            })
                        })
                        .collect();
                    for h in handles {
                        for (c, out) in h.join().expect("bfs worker panicked") {
                            slots[c] = Some(out);
                        }
                    }
                });
                slots.into_iter().map(|o| o.unwrap()).collect()
            };
            let stride = run.codec.stride;
            for (ci, out) in outs.iter().enumerate() {
                run.extra_bounds_hits += out.bounds_hits;
                run.extra_quirks += out.quirks;
                let n_keep = out.won.map_or(out.entries.len(), |w| w.0);
                if let Some(why) = run.room_for(n_keep) {
                    return Ok(run.result("bfs", None, false, Some(why), depth));
                }
                for (j, &(parent, mv)) in out.entries[..n_keep].iter().enumerate() {
                    run.store.insert(&out.keys[j * stride..(j + 1) * stride], parent, mv);
                }
                if let Some((_, parent, mv)) = out.won {
                    run.expanded += (parent as usize + 1 - chunks[ci].0) as u64;
                    let path = run.solution(parent, mv)?;
                    return Ok(run.result("bfs", Some(path), true, None, depth));
                }
                run.expanded += (chunks[ci].1 - chunks[ci].0) as u64;
            }
            next = batch_end;
        }
        layer_start = layer_end;
        depth += 1;
    }
    Ok(run.result("bfs", None, true, None, depth))
}

/// Estimate of the remaining work, for the greedy search only (not admissible).
fn heuristic(lv: &Level, st: &State) -> u32 {
    let fruits: Vec<(i32, i32)> = lv
        .fruits
        .iter()
        .enumerate()
        .filter(|(i, _)| st.fruit >> i & 1 != 0)
        .map(|(_, f)| lv.xy(f.cell))
        .collect();
    let targets: Vec<(i32, i32)> = if fruits.is_empty() { lv.goal.map(|g| lv.xy(g)).into_iter().collect() } else { fruits };
    let mut h = 6 * (st.fruit.count_ones() + st.alive_snakes() as u32);
    for body in st.snakes() {
        if body.is_empty() {
            continue;
        }
        let (hx, hy) = lv.xy(body[0]);
        h += targets.iter().map(|t| ((t.0 - hx).abs() + (t.1 - hy).abs()) as u32).min().unwrap_or(0);
    }
    h
}

/// Greedy best-first search: expands the state that looks closest to done.
/// Finds a solution fast on many levels; its length proves nothing.
pub fn greedy(lv: &Level, limits: &Limits) -> Result<SearchResult, String> {
    let (mut run, init) = Run::new(lv, limits)?;
    if init.is_won() {
        return Ok(run.result("greedy", Some(Vec::new()), false, None, 0));
    }
    let mut key = vec![0u8; run.codec.stride];
    let mut heap = BinaryHeap::new();
    heap.push((Reverse(heuristic(lv, &init)), Reverse(0u32), 0u32));
    while let Some((_, Reverse(g), i)) = heap.pop() {
        if run.expanded % 4096 == 0 {
            run.other_bytes = heap.capacity() * size_of::<(Reverse<u32>, Reverse<u32>, u32)>();
            if let Some(why) = run.over_limit() {
                return Ok(run.result("greedy", None, false, Some(why), 0));
            }
            let (open, expanded) = (heap.len() as u64, run.expanded);
            run.report(|| format!("expanded {:>13}  open {:>13}", memory::group(expanded), memory::group(open)));
        }
        if let Some(why) = run.room_for(4 * lv.snakes.len()) {
            return Ok(run.result("greedy", None, false, Some(why), 0));
        }
        run.expanded += 1;
        let st = run.codec.decode(run.store.key(i));
        for k in 0..lv.snakes.len() {
            if st.snakes()[k].is_empty() {
                continue;
            }
            for d in Dir::ALL {
                match run.sim.step(&st, k, d) {
                    Outcome::Moved(s) => {
                        run.codec.encode(&s, &mut key);
                        if let Some(j) = run.store.insert(&key, i, encode_move(k, d)) {
                            heap.push((Reverse(heuristic(lv, &s)), Reverse(g + 1), j));
                        }
                    }
                    Outcome::Won(_) => {
                        let path = run.solution(i, encode_move(k, d))?;
                        return Ok(run.result("greedy", Some(path), false, None, 0));
                    }
                    Outcome::Invalid | Outcome::Dead => {}
                }
            }
        }
    }
    // Exhausted: the whole reachable space holds no solution.
    Ok(run.result("greedy", None, true, None, 0))
}
