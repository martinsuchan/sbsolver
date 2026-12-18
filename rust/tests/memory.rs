//! The memory guard (src/memory.rs, docs/007) and the search limits, with a fake
//! memory reading instead of the machine's.

use sbsolve::memory::{GB, MemoryGuard, MemorySample};
use sbsolve::search::{self, Limits};
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;

/// A machine with 32 GB RAM; `free` and `private` can be changed while a guard runs.
struct Fake {
    free: AtomicI64,
    private: AtomicI64,
    working: AtomicI64,
}

impl Fake {
    fn new(free_gb: i64) -> Arc<Fake> {
        Arc::new(Fake { free: AtomicI64::new(free_gb * GB), private: AtomicI64::new(GB), working: AtomicI64::new(GB) })
    }

    fn sampler(self: &Arc<Self>) -> Box<dyn Fn() -> MemorySample + Send + Sync> {
        let me = Arc::clone(self);
        Box::new(move || MemorySample {
            available_physical: me.free.load(Ordering::Relaxed),
            total_physical: 32 * GB,
            available_commit: me.free.load(Ordering::Relaxed) + 8 * GB,
            private_bytes: me.private.load(Ordering::Relaxed),
            working_set: me.working.load(Ordering::Relaxed),
        })
    }
}

#[test]
fn auto_sets_budget_and_floor_from_the_first_reading() {
    let fake = Fake::new(16);
    let g = MemoryGuard::auto_with(fake.sampler());
    // budget = private at start (1 GB) + 3/4 of 16 GB; floor = max(4 GB, 15 % of 32 GB) capped at 16/4.
    assert_eq!(g.budget(), GB + 12 * GB);
    assert_eq!(g.floor(), 4 * GB);
    assert_eq!(g.should_stop(), None);
}

#[test]
fn auto_stops_on_budget_and_on_free_ram() {
    let fake = Fake::new(16);
    let g = MemoryGuard::auto_with(fake.sampler());
    fake.private.store(14 * GB, Ordering::Relaxed);
    g.expire_reading();
    assert_eq!(g.should_stop(), Some("budget"));

    let fake = Fake::new(16);
    let g = MemoryGuard::auto_with(fake.sampler());
    fake.free.store(3 * GB, Ordering::Relaxed);
    g.expire_reading();
    assert_eq!(g.should_stop(), Some("free RAM"));
}

#[test]
fn a_reading_is_reused_for_a_short_while() {
    let fake = Fake::new(16);
    let g = MemoryGuard::auto_with(fake.sampler());
    fake.free.store(GB, Ordering::Relaxed);
    // No fresh reading yet: the guard still sees 16 GB free.
    assert_eq!(g.should_stop(), None);
    g.expire_reading();
    assert_eq!(g.should_stop(), Some("free RAM"));
}

#[test]
fn max_has_no_budget_and_stops_on_paging() {
    let fake = Fake::new(16);
    let g = MemoryGuard::max_with(fake.sampler());
    assert_eq!(g.budget(), i64::MAX);
    assert_eq!(g.floor(), GB.max(32 * GB / 100 * 3));
    fake.private.store(20 * GB, Ordering::Relaxed);
    fake.working.store(20 * GB, Ordering::Relaxed);
    g.expire_reading();
    assert_eq!(g.should_stop(), None, "big but resident is fine");
    // Private bytes run 2 GB ahead of the working set: pages are being trimmed.
    fake.working.store(18 * GB, Ordering::Relaxed);
    g.expire_reading();
    assert_eq!(g.should_stop(), None, "one reading is not enough");
    g.expire_reading();
    assert_eq!(g.should_stop(), Some("paging"));
}

#[test]
fn fixed_budget_and_can_grow() {
    let fake = Fake::new(16);
    let g = MemoryGuard::fixed_with(2 * GB, fake.sampler());
    assert!(g.can_grow(GB / 2));
    assert!(!g.can_grow(GB + 1), "1 GB held + more than 1 GB breaks the 2 GB budget");
}

#[test]
fn room_is_what_is_left_to_the_nearest_limit() {
    // Budget 1 + 12 GB with 1 GB held; floor 4 GB of 16 GB free.
    let fake = Fake::new(16);
    let g = MemoryGuard::auto_with(fake.sampler());
    assert_eq!(g.room(), 12 * GB);
    fake.private.store(11 * GB, Ordering::Relaxed);
    assert_eq!(g.room(), 2 * GB, "the budget is nearer");
    fake.free.store(5 * GB, Ordering::Relaxed);
    assert_eq!(g.room(), GB, "the floor is nearer");
    let g = MemoryGuard::max_with(fake.sampler());
    assert_eq!(g.room(), 5 * GB - g.floor(), "no budget");
}

#[test]
fn parse_accepts_auto_max_off_and_gigabytes() {
    assert!(MemoryGuard::parse("off").unwrap().is_none());
    assert_eq!(MemoryGuard::parse("auto").unwrap().unwrap().mode(), sbsolve::memory::MemoryMode::Auto);
    assert_eq!(MemoryGuard::parse("MAX").unwrap().unwrap().mode(), sbsolve::memory::MemoryMode::Max);
    assert_eq!(MemoryGuard::parse("1.5").unwrap().unwrap().budget(), GB + GB / 2);
    assert!(MemoryGuard::parse("lots").is_err());
    assert!(MemoryGuard::parse("0").is_err());
}

/// Two snakes on a long floor and no goal: never won, and far more states than
/// the limits below allow.
fn endless() -> sbsolve::level::Level {
    let floor = "#".repeat(24);
    sbsolve::level::Level::from_ascii(&["........................", "..Rrrr..........Gggg....", &floor], -1.0)
}

#[test]
fn bfs_stops_when_memory_runs_out_and_proves_nothing() {
    let fake = Fake::new(16);
    let guard = MemoryGuard::auto_with(fake.sampler());
    fake.free.store(GB, Ordering::Relaxed);
    guard.expire_reading();
    let limits = Limits { memory: Some(Arc::new(guard)), ..Limits::default() };
    let r = search::bfs(&endless(), &limits).unwrap();
    assert!(r.solution.is_none() && !r.proven);
    assert_eq!(r.stopped.as_deref(), Some("memory limit reached (free RAM)"));
}

#[test]
fn bfs_stops_when_the_store_may_not_grow() {
    // 1 GB held of a budget one byte bigger: the first growth of the store
    // (a new hash table or a new block) does not fit.
    let fake = Fake::new(16);
    let guard = MemoryGuard::fixed_with(GB + 1, fake.sampler());
    let limits = Limits { memory: Some(Arc::new(guard)), ..Limits::default() };
    let r = search::bfs(&endless(), &limits).unwrap();
    assert!(r.solution.is_none() && !r.proven);
    assert!(r.stopped.as_deref().unwrap().starts_with("memory limit reached (no room for"), "{:?}", r.stopped);
}

#[test]
fn state_and_time_limits_stop_both_searches() {
    let lv = endless();
    for limits in [
        Limits { max_states: Some(1000), ..Limits::default() },
        Limits { max_seconds: Some(0.0), ..Limits::default() },
    ] {
        let b = search::bfs(&lv, &limits).unwrap();
        let g = search::greedy(&lv, &limits).unwrap();
        for r in [b, g] {
            assert!(r.solution.is_none() && !r.proven, "{}: {:?}", r.method, r.stopped);
            let why = r.stopped.unwrap();
            assert!(why.starts_with("state limit") || why.starts_with("time limit"), "{why}");
        }
    }
}
