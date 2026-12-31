//! The visited states: hash tables that store only the part of a key that its
//! position does not already tell (docs/013).
//!
//! A [`Table`] is made of 64-byte lines. `home` turns a key into a line number and
//! a rest, and `key` turns them back, so the rest alone identifies the key within
//! its line. The table is therefore exact: two keys are never taken for one.

use super::places::{Numbering, Places, Pos};
use hashbrown::HashSet;
use std::ops::Range;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Mutex};

const WORDS: usize = 8;
pub const LINE_BYTES: u64 = 64;
/// Each 16-bit lane of a word set to 1.
const LANES: u64 = 0x0001_0001_0001_0001;
/// In a line's first lane: the lock bit, and below it the number of keys.
const LOCK: u64 = 0x8000;
const COUNT: u64 = 0x7FFF;
/// Bits of a rest kept beside its 16-bit tag, at most.
const MAX_EXTRA: u32 = 32;

/// Lanes 1..=slots hold the low 16 bits of each rest (the tag), the bits after
/// them the remaining `extra` bits of each.
#[repr(align(64))]
struct Line([AtomicU64; WORDS]);

#[derive(Clone, Copy)]
pub struct Home {
    line: u64,
    rest: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Insert {
    New,
    Known,
    /// Not in the line, and no room for it there. A line never empties, so from
    /// then on the key belongs elsewhere.
    Full,
}

pub struct Table {
    lines: Box<[Line]>,
    /// Rests are below this.
    rests: u64,
    extra: u32,
    slots: usize,
}

/// Bits stored per key, and keys per line.
fn layout(space: u64, lines: u64) -> (u32, usize) {
    let rests = space.div_ceil(lines);
    let bits = (64 - (rests - 1).leading_zeros()).max(16);
    (bits, (496 / bits as usize).min(31))
}

/// Keys per line of a table of `bytes` over `space` keys.
pub fn keys_per_line(space: u64, bytes: u64) -> usize {
    layout(space, line_count(space, bytes)).1
}

fn line_count(space: u64, bytes: u64) -> u64 {
    // At most enough for every key there is, and not so few that rests get too long.
    (bytes / LINE_BYTES).min(space.div_ceil(16)).max(space.div_ceil(1 << (16 + MAX_EXTRA)))
}

impl Table {
    /// A table of about `bytes` for keys below `space`. `None` if there is no memory.
    pub fn new(space: u64, bytes: u64) -> Option<Table> {
        let lines = line_count(space, bytes);
        let (bits, slots) = layout(space, lines);
        Some(Table { lines: zeroed_lines(lines as usize)?, rests: space.div_ceil(lines), extra: bits - 16, slots })
    }

    pub fn bytes(&self) -> u64 {
        self.lines.len() as u64 * LINE_BYTES
    }

    /// Keys it can hold.
    pub fn slots(&self) -> u64 {
        self.lines.len() as u64 * self.slots as u64
    }

    pub fn lines(&self) -> usize {
        self.lines.len()
    }

    /// Writes to every page once, so that the memory is really there: the memory
    /// guard would take pages not yet touched for pages the system has taken away.
    pub fn touch(&self, lines: Range<usize>) {
        for line in lines.step_by(4096 / LINE_BYTES as usize) {
            self.lines[line].0[0].fetch_or(0, Relaxed);
        }
    }

    /// How far a rest moves its key from line `key / rests`.
    #[inline(always)]
    fn shift(&self, rest: u64) -> u64 {
        let mut h = (rest + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        h ^= h >> 32;
        h = h.wrapping_mul(0xD6E8_FEB8_6659_FD93);
        ((h as u128 * self.lines.len() as u128) >> 64) as u64
    }

    #[inline(always)]
    pub fn home(&self, key: u64) -> Home {
        let (first, rest) = (key / self.rests, key % self.rests);
        let line = first + self.shift(rest);
        let n = self.lines.len() as u64;
        Home { line: if line >= n { line - n } else { line }, rest }
    }

    /// The key that `home` sends here.
    fn key(&self, h: Home) -> u64 {
        let shift = self.shift(h.rest);
        let first = if h.line >= shift { h.line - shift } else { h.line + self.lines.len() as u64 - shift };
        first * self.rests + h.rest
    }

    /// Asks the processor to fetch the line an insert is about to need.
    #[inline(always)]
    pub fn prefetch(&self, h: Home) {
        let line: *const Line = &self.lines[h.line as usize];
        // SAFETY: a prefetch is a hint; it reads nothing into the program and cannot fault.
        #[cfg(target_arch = "aarch64")]
        unsafe {
            std::arch::asm!("prfm pstl1keep, [{}]", in(reg) line, options(nostack, preserves_flags));
        }
        // SAFETY: as above.
        #[cfg(target_arch = "x86_64")]
        unsafe {
            std::arch::x86_64::_mm_prefetch(line as *const i8, std::arch::x86_64::_MM_HINT_T0);
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86_64")))]
        let _ = line;
    }

    /// Any thread may insert at any time; each line has its own lock.
    #[inline]
    pub fn insert(&self, h: Home) -> Insert {
        let line = &self.lines[h.line as usize].0;
        let mut head = line[0].load(Relaxed);
        loop {
            if head & LOCK != 0 {
                std::hint::spin_loop();
                head = line[0].load(Relaxed);
                continue;
            }
            match line[0].compare_exchange_weak(head, head | LOCK, Acquire, Relaxed) {
                Ok(_) => break,
                Err(now) => head = now,
            }
        }
        let mut words = [head; WORDS];
        for (w, l) in words.iter_mut().zip(line).skip(1) {
            *w = l.load(Relaxed);
        }
        let n = (head & COUNT) as usize;
        let tag = h.rest & 0xFFFF;
        let extra = h.rest >> 16;

        // The lanes equal to the tag: a zero lane of w ^ tag. Lanes above a match can
        // show up wrongly, so each is looked at again below.
        let wanted = tag * LANES;
        let mut equal = [0u64; WORDS];
        let mut any = 0;
        for (e, w) in equal.iter_mut().zip(&words) {
            let x = w ^ wanted;
            *e = x.wrapping_sub(LANES) & !x & (LANES << 15);
            any |= *e;
        }
        if any != 0 {
            for (i, e) in equal.iter_mut().enumerate() {
                while *e != 0 {
                    let lane = i * 4 + e.trailing_zeros() as usize / 16;
                    *e &= *e - 1;
                    // Lane 0 is the head, and lanes past the last key hold other bits.
                    if (1..=n).contains(&lane) && self.rest(&words, lane - 1) == h.rest {
                        line[0].store(head, Release);
                        return Insert::Known;
                    }
                }
            }
        }
        if n == self.slots {
            line[0].store(head, Release);
            return Insert::Full;
        }
        let lane = n + 1;
        words[lane / 4] |= tag << (lane % 4 * 16);
        let mut changed = [lane / 4; 3];
        if self.extra != 0 {
            let at = self.extra_at(n);
            let (i, b) = (at / 64, at % 64);
            words[i] |= extra << b;
            changed[1] = i;
            if b + self.extra as usize > 64 {
                words[i + 1] |= extra >> (64 - b);
                changed[2] = i + 1;
            }
        }
        for i in changed {
            if i != 0 {
                line[i].store(words[i], Relaxed);
            }
        }
        line[0].store(words[0] + 1, Release);
        Insert::New
    }

    #[inline(always)]
    fn extra_at(&self, slot: usize) -> usize {
        (1 + self.slots) * 16 + slot * self.extra as usize
    }

    #[inline(always)]
    fn rest(&self, words: &[u64; WORDS], slot: usize) -> u64 {
        let lane = slot + 1;
        let tag = words[lane / 4] >> (lane % 4 * 16) & 0xFFFF;
        if self.extra == 0 {
            return tag;
        }
        let at = self.extra_at(slot);
        let (i, b) = (at / 64, at % 64);
        let mut v = words[i] >> b;
        if b + self.extra as usize > 64 {
            v |= words[i + 1] << (64 - b);
        }
        tag | (v & ((1 << self.extra) - 1)) << 16
    }

    /// The keys in some lines. Nothing may be inserting meanwhile.
    pub fn keys(&self, lines: Range<usize>) -> impl Iterator<Item = u64> + '_ {
        lines.flat_map(move |i| {
            let words: [u64; WORDS] = std::array::from_fn(|w| self.lines[i].0[w].load(Relaxed));
            (0..(words[0] & COUNT) as usize).map(move |slot| self.key(Home { line: i as u64, rest: self.rest(&words, slot) }))
        })
    }
}

fn zeroed_lines(n: usize) -> Option<Box<[Line]>> {
    let layout = std::alloc::Layout::array::<Line>(n).ok()?;
    assert!(n > 0);
    // SAFETY: the layout is that of `[Line; n]` and not empty, and a Line of zero
    // bytes is valid. The box frees the memory with the same layout.
    unsafe {
        let p = std::alloc::alloc_zeroed(layout) as *mut Line;
        if p.is_null() { None } else { Some(Box::from_raw(std::ptr::slice_from_raw_parts_mut(p, n))) }
    }
}

const STASHES: usize = 256;
/// States in ordinary hash sets before they get a wide table.
const MAX_STASHED: u64 = 1 << 17;

/// The set of visited states. `main` holds states whose objects all stand in
/// common places, under their short key. All others, and those that find their line
/// full, go under their full key to the `wide` tables, one after another, and in
/// the end to ordinary hash sets.
pub struct Visited {
    /// Numbers every place. It never changes during a search.
    pub full: Arc<Numbering>,
    /// Numbers the common places; may be `full` itself.
    pub common: Arc<Numbering>,
    pub main: Table,
    wide: Vec<Table>,
    stash: Vec<Mutex<HashSet<u64>>>,
    stashed: AtomicU64,
    /// States under their full key, in the wide tables and hash sets.
    outside: AtomicU64,
    /// States stored; whoever inserts adds to it.
    pub len: AtomicU64,
    /// The main table should grow once this many states are stored.
    pub grow_at: u64,
}

impl Visited {
    /// `None` if there is no memory. `wide` = bytes of a first wide table, or 0.
    pub fn new(full: &Arc<Numbering>, common: &Arc<Numbering>, main: u64, wide: u64) -> Option<Visited> {
        let wide = if wide > 0 { vec![Table::new(full.space, wide)?] } else { Vec::new() };
        Some(Visited {
            full: full.clone(),
            common: common.clone(),
            main: Table::new(common.space, main)?,
            wide,
            stash: (0..STASHES).map(|_| Mutex::new(HashSet::new())).collect(),
            stashed: AtomicU64::new(0),
            outside: AtomicU64::new(0),
            len: AtomicU64::new(0),
            grow_at: u64::MAX,
        })
    }

    pub fn bytes(&self) -> u64 {
        let stash = self.stash.iter().map(|s| s.lock().unwrap().allocation_size() as u64).sum::<u64>();
        self.main.bytes() + self.wide.iter().map(Table::bytes).sum::<u64>() + stash
    }

    pub fn len(&self) -> u64 {
        self.len.load(Relaxed)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// States that are not in the main table.
    pub fn outside(&self) -> u64 {
        self.outside.load(Relaxed)
    }

    /// The ordinary hash sets hold many states, at several times the bytes each.
    pub fn needs_wide(&self) -> bool {
        self.stashed.load(Relaxed) > MAX_STASHED
    }

    /// Bytes for the next wide table. Each is larger than the last, as a lookup
    /// may have to go through all of them.
    pub fn next_wide(&self) -> u64 {
        let have: u64 = self.wide.iter().map(Table::bytes).sum();
        (self.main.bytes() / 16).max(have / 2).max(1 << 20)
    }

    pub fn tables(&self) -> impl Iterator<Item = &Table> {
        std::iter::once(&self.main).chain(&self.wide)
    }

    /// True if this full key was new.
    pub fn insert_wide(&self, key: u64) -> bool {
        for t in &self.wide {
            match t.insert(t.home(key)) {
                Insert::New => {
                    self.outside.fetch_add(1, Relaxed);
                    return true;
                }
                Insert::Known => return false,
                Insert::Full => {}
            }
        }
        let new = self.stash[(key.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 56) as usize].lock().unwrap().insert(key);
        self.stashed.fetch_add(u64::from(new), Relaxed);
        self.outside.fetch_add(u64::from(new), Relaxed);
        new
    }

    /// True if this short key, with its home in `main`, was new.
    #[inline]
    pub fn insert_common(&self, p: &Places, key: u64, home: Home) -> bool {
        match self.main.insert(home) {
            Insert::New => true,
            Insert::Known => false,
            Insert::Full => self.insert_wide(self.full_key(p, &self.common.pos(key))),
        }
    }

    pub fn insert(&self, p: &Places, s: &Pos) -> bool {
        match self.common.ids(p, s) {
            Some(ids) => {
                let key = self.common.key(s.phase, &ids);
                self.insert_common(p, key, self.main.home(key))
            }
            None => self.insert_wide(self.full_key(p, s)),
        }
    }

    pub fn full_key(&self, p: &Places, s: &Pos) -> u64 {
        match self.full.ids(p, s) {
            Some(ids) => self.full.key(s.phase, &ids),
            None => outside(),
        }
    }

    /// Adds a wide table and moves the ordinary hash sets into it. False: no memory.
    pub fn add_wide(&mut self, bytes: u64, threads: usize) -> bool {
        let Some(t) = Table::new(self.full.space, bytes) else { return false };
        touch(&t, threads);
        self.wide.push(t);
        let old: Vec<HashSet<u64>> = self.stash.iter_mut().map(|s| std::mem::take(s.get_mut().unwrap())).collect();
        let moving = self.stashed.swap(0, Relaxed);
        self.outside.fetch_sub(moving, Relaxed);
        each(old.len(), threads, |i| {
            for &key in &old[i] {
                // Earlier wide tables have no room for it, or it would be there.
                self.insert_wide(key);
            }
        });
        true
    }

    /// Calls `f` with every state's key, its numbering and a thread-local value.
    pub fn for_each<T: Default + Send>(&self, every: usize, threads: usize, f: impl Fn(&mut T, &Arc<Numbering>, u64) + Sync) -> Vec<T> {
        const CHUNK: usize = 4096;
        let mut jobs: Vec<(&Table, &Arc<Numbering>, usize)> = Vec::new();
        for (i, t) in self.tables().enumerate() {
            let numbering = if i == 0 { &self.common } else { &self.full };
            jobs.extend((0..t.lines()).step_by(CHUNK * every).map(|l| (t, numbering, l)));
        }
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            let work = || {
                let mut local = T::default();
                loop {
                    let i = next.fetch_add(1, Relaxed);
                    if let Some(&(t, numbering, l)) = jobs.get(i) {
                        for key in t.keys(l..(l + CHUNK).min(t.lines())) {
                            f(&mut local, numbering, key);
                        }
                    } else if let Some(s) = self.stash.get(i - jobs.len()) {
                        for &key in s.lock().unwrap().iter() {
                            f(&mut local, &self.full, key);
                        }
                    } else {
                        return local;
                    }
                }
            };
            let handles: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
            handles.into_iter().map(|h| h.join().expect("table worker panicked")).collect()
        })
    }

    /// Copies every state of `old` into this empty set.
    pub fn take_over(&self, p: &Places, old: &Visited, threads: usize) {
        for t in self.tables() {
            touch(t, threads);
        }
        let same = Arc::ptr_eq(&self.common, &old.common);
        let counts = old.for_each(1, threads, |n: &mut u64, numbering, key| {
            *n += u64::from(if same && Arc::ptr_eq(numbering, &self.common) {
                self.insert_common(p, key, self.main.home(key))
            } else {
                self.insert(p, &numbering.pos(key))
            });
        });
        self.len.store(counts.iter().sum(), Relaxed);
    }
}

fn touch(t: &Table, threads: usize) {
    const CHUNK: usize = 1 << 16;
    each(t.lines().div_ceil(CHUNK), threads, |i| t.touch(i * CHUNK..((i + 1) * CHUNK).min(t.lines())));
}

/// Runs `f(0)`..`f(n - 1)` on several threads.
fn each(n: usize, threads: usize, f: impl Fn(usize) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..threads.min(n) {
            scope.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Relaxed);
                    if i >= n {
                        return;
                    }
                    f(i);
                }
            });
        }
    });
}

/// An object stands where `Places` says nothing can rest. Carrying on would lose
/// the state or merge it with another one, and with it the proof.
#[cold]
#[inline(never)]
pub fn outside() -> ! {
    panic!("compact search: an object rests outside the list of places (src/compact/places.rs)")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Deterministic pseudo-random keys below `space`.
    fn keys(space: u64, n: usize) -> Vec<u64> {
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        (0..n)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                x % space
            })
            .collect()
    }

    #[test]
    fn a_table_holds_exactly_what_was_inserted() {
        // From rests of 16 bits and nothing else to the longest ones.
        for (space, bytes) in [(5_000, 1 << 12), (1 << 22, 1 << 16), (1 << 40, 1 << 18), (1 << 47, 1 << 18), ((1 << 62) + 12345, 1 << 20)] {
            let t = Table::new(space, bytes).unwrap();
            let mut kept = HashSet::new();
            let (mut known, mut full) = (0, 0);
            for k in keys(space, t.slots() as usize) {
                let home = t.home(k);
                assert_eq!(t.key(home), k, "space {space}");
                match t.insert(home) {
                    Insert::New => assert!(kept.insert(k), "space {space}: {k} twice"),
                    Insert::Known => {
                        assert!(kept.contains(&k), "space {space}: {k} was never inserted");
                        known += 1;
                    }
                    Insert::Full => {
                        assert!(!kept.contains(&k));
                        full += 1;
                    }
                }
            }
            for &k in &kept {
                assert_eq!(t.insert(t.home(k)), Insert::Known);
            }
            let listed: HashSet<u64> = t.keys(0..t.lines()).collect();
            assert_eq!(listed, kept, "space {space}");
            assert!(known > 0 || space > 1 << 30);
            assert!(full > 0 || space < 1 << 30, "space {space}: no line filled up");
        }
    }

    #[test]
    fn threads_agree_on_who_came_first() {
        let t = Table::new(1 << 40, 1 << 20).unwrap();
        let all = keys(1 << 40, t.slots() as usize / 2);
        let new: usize = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8).map(|_| s.spawn(|| all.iter().filter(|&&k| t.insert(t.home(k)) == Insert::New).count())).collect();
            hs.into_iter().map(|h| h.join().unwrap()).sum()
        });
        assert_eq!(new, t.keys(0..t.lines()).count());
        assert_eq!(new, all.iter().filter(|&&k| t.insert(t.home(k)) == Insert::Known).collect::<HashSet<_>>().len());
    }
}
