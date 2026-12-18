//! The compact search (src/compact, docs/013) against the reference physics and
//! the reference BFS.

use sbsolve::compact::board::{Board, Outcome as Fast};
use sbsolve::compact::places::{GONE, Goal, Numbering, Places, Pos, supports};
use sbsolve::compact::solve;
use sbsolve::level::{Dir, Level};
use sbsolve::memory::{GB, MemoryGuard, MemorySample};
use sbsolve::moves;
use sbsolve::physics::{Outcome, Sim, State};
use sbsolve::search::{self, Limits};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

/// Supported levels that the reference BFS finishes in about a second.
const SMALL: &[&str] = &[
    "Double01", "Double02", "Double03", "Double04", "Double05", "Double06", "Double07", "Triple01", "TwoBirdBridge_easy",
    "WIP_BoxEasy01", "WIP_Box02", "WIP_Box03",
];

/// Two snakes, a wall to climb and a box of two parts with a gap between them.
fn gap_level() -> Level {
    Level::from_ascii(
        &[
            "............", //
            "..........@.",
            ".....1.1....",
            ".Rr.Ggg...#.",
            ".#########..",
        ],
        -1.0,
    )
}

/// Tries every move of states on random walks in both physics.
fn compare_moves(lv: &Level, walks: usize, steps: usize) -> u64 {
    let mut sim = Sim::new(lv);
    let start = sim.initial_state().unwrap();
    let places = Places::new(lv, &start);
    let full = Numbering::full(&places, &vec![Vec::new(); places.kinds.len()]).unwrap();
    let mut board = Board::new(&places);
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = move |n: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % n as u64) as usize
    };
    // Slots are the snakes sorted by length.
    let mut snake_of: Vec<usize> = (0..lv.snakes.len()).collect();
    snake_of.sort_by_key(|&i| lv.snakes[i].body.len());
    let mut tried = 0;
    for _ in 0..walks {
        let mut st: State = start;
        for _ in 0..steps {
            let pos = places.pos(&st);
            let ids = full.ids(&places, &pos).expect("a place outside the list");
            assert_eq!(full.pos(full.key(&ids)), full.pos(full.key(&full.ids(&places, &places.canonical(&pos)).unwrap())));
            assert_eq!(places.canonical(&full.pos(full.key(&ids))), places.canonical(&pos), "{}", lv.name);
            board.load(&pos);
            let mut next = Vec::new();
            for (slot, &snake) in snake_of.iter().enumerate() {
                for d in Dir::ALL {
                    tried += 1;
                    let (fast, want) = (board.step(slot, d.index()), sim.step(&st, snake, d));
                    match want {
                        Outcome::Invalid => assert_eq!(fast, Fast::Refused, "{} {snake} {d:?} in {st:?}", lv.name),
                        Outcome::Dead => assert_eq!(fast, Fast::Dead, "{} {snake} {d:?} in {st:?}", lv.name),
                        Outcome::Won(_) => assert_eq!(fast, Fast::Won, "{} {snake} {d:?} in {st:?}", lv.name),
                        Outcome::Moved(s) => {
                            assert_eq!(fast, Fast::Moved, "{} {snake} {d:?} in {st:?}", lv.name);
                            assert_eq!(board.next, places.pos(&s), "{} {snake} {d:?} in {st:?}", lv.name);
                            next.push(s);
                        }
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            st = next[random(next.len())];
        }
    }
    assert_eq!((sim.bounds_hits, sim.quirks, board.bounds_hits), (0, 0, 0), "{}", lv.name);
    tried
}

fn supported(root: &Path) -> Vec<Level> {
    let all = sbsolve::level_names(root).into_iter().map(|n| sbsolve::load_level(root, &n).unwrap());
    all.filter(|lv| supports(lv).is_ok()).collect()
}

#[test]
fn in_place_physics_agrees_with_the_reference() {
    compare_moves(&gap_level(), 200, 100);
    let Some(root) = sbsolve::root_with_levels() else { return };
    let levels = supported(&root);
    assert!(levels.len() >= 16, "only {} levels", levels.len());
    let tried: u64 = levels.iter().map(|lv| compare_moves(lv, 300, 300)).sum();
    assert!(tried > 2_000_000, "only {tried} moves tried");
}

/// The test that found states lost to a wrong list of places although every
/// solution had the right length (docs/012 §5).
#[test]
fn every_layer_is_as_large_as_the_reference_finds() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    for name in SMALL {
        let lv = sbsolve::load_level(&root, name).unwrap();
        let r = solve(&lv, &Limits::default()).unwrap();
        let reference = search::bfs(&lv, &Limits::default()).unwrap();
        let sol = r.solution.as_ref().unwrap();
        assert!(r.proven && moves::replay(&lv, sol).unwrap().won, "{name}");
        assert_eq!(reference.solution.unwrap().len(), sol.len(), "{name}");
        assert_eq!(r.layers.len(), sol.len(), "{name}");
        assert_eq!(r.layers, reference.layers, "{name}");
        assert_eq!(r.states, r.layers.iter().sum::<u64>(), "{name}");
    }
}

/// Growing and overflowing tables, places that are no longer numbered, and the
/// number of threads must not change what is found.
#[test]
fn small_tables_and_threads_change_nothing() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    for name in ["Double01", "Double02", "WIP_Box02"] {
        let lv = sbsolve::load_level(&root, name).unwrap();
        let want = solve(&lv, &Limits::default()).unwrap();
        for (threads, table) in [(4, (1 << 14, 1 << 20)), (8, (1 << 16, 1 << 16)), (3, (1 << 16, u64::MAX))] {
            let limits = Limits { threads, table_bytes: Some(table), ..Limits::default() };
            let got = solve(&lv, &limits).unwrap();
            assert_eq!(got.layers, want.layers, "{name}: {threads} threads, tables {table:?}");
            assert_eq!(got.states, want.states);
            assert!(moves::replay(&lv, got.solution.as_ref().unwrap()).unwrap().won);
        }
    }
}

#[test]
fn a_box_with_a_gap_keeps_every_state() {
    let lv = gap_level();
    let (r, want) = (solve(&lv, &Limits::default()).unwrap(), search::bfs(&lv, &Limits::default()).unwrap());
    assert_eq!(r.layers, want.layers);
    assert_eq!(r.solution.map(|s| s.len()), want.solution.map(|s| s.len()));
    assert!(r.states > 10_000, "only {} states", r.states);
}

/// The lower bound must never exceed the true number of moves left. Checked on
/// whole state graphs, with true distances from a backward search.
#[test]
fn the_exit_bound_is_never_too_high() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    for name in ["Double04", "Double05", "Double06", "Double07", "WIP_BoxEasy01", "WIP_Box03"] {
        let lv = sbsolve::load_level(&root, name).unwrap();
        let start = Sim::new(&lv).initial_state().unwrap();
        let places = Places::new(&lv, &start);
        let numbering = Numbering::full(&places, &places.distances(&Goal::Exit)).unwrap();
        let mut board = Board::new(&places);
        let key = |s: &Pos| numbering.key(&numbering.ids(&places, s).unwrap());
        let mut index: HashMap<u64, u32> = HashMap::from([(key(&places.pos(&start)), 0)]);
        let mut states = vec![key(&places.pos(&start))];
        let mut back: Vec<Vec<u32>> = vec![Vec::new()];
        let mut layer = Vec::new();
        let mut i = 0;
        while i < states.len() {
            board.load(&numbering.pos(states[i]));
            let mut wins = false;
            for k in 0..places.snakes {
                for d in 0..4 {
                    match board.step(k, d) {
                        Fast::Won => wins = true,
                        Fast::Moved => {
                            let k = key(&board.next);
                            let j = *index.entry(k).or_insert_with(|| {
                                states.push(k);
                                back.push(Vec::new());
                                states.len() as u32 - 1
                            });
                            back[j as usize].push(i as u32);
                        }
                        Fast::Refused | Fast::Dead => {}
                    }
                }
            }
            if wins {
                layer.push(i as u32);
            }
            i += 1;
        }
        let mut left = vec![u32::MAX; states.len()];
        let (mut n, mut checked) = (1, 0);
        layer.iter().for_each(|&i| left[i as usize] = 1);
        while !layer.is_empty() {
            let mut next = Vec::new();
            for &i in &layer {
                let bound = numbering.moves_left(&numbering.ids_of_key(states[i as usize]));
                assert!(bound.is_some_and(|b| (1..=n).contains(&b)), "{name}: bound {bound:?}, {n} moves left");
                checked += 1;
                for &j in &back[i as usize] {
                    if left[j as usize] == u32::MAX {
                        left[j as usize] = n + 1;
                        next.push(j);
                    }
                }
            }
            layer = next;
            n += 1;
        }
        assert!(checked > 100, "{name}");
    }
}

#[test]
fn a_known_length_prunes_but_changes_no_answer() {
    let Some(root) = sbsolve::root_with_levels() else { return };
    for name in SMALL {
        let lv = sbsolve::load_level(&root, name).unwrap();
        let free = solve(&lv, &Limits::default()).unwrap();
        let n = free.solution.as_ref().unwrap().len() as u32;
        for bound in [n, n + 5] {
            let r = solve(&lv, &Limits { bound: Some(bound), ..Limits::default() }).unwrap();
            let sol = r.solution.unwrap();
            assert!(r.proven && sol.len() as u32 == n && moves::replay(&lv, &sol).unwrap().won, "{name}, bound {bound}");
            assert!(r.states <= free.states, "{name}");
        }
        // A bound that is too low must not pass for a proof that nothing exists.
        let r = solve(&lv, &Limits { bound: Some(n - 1), ..Limits::default() }).unwrap();
        assert!(r.solution.is_none() && !r.proven, "{name}");
        assert_eq!((r.depth, r.stopped.unwrap()), (n - 1, format!("no solution within {} moves", n - 1)), "{name}");
    }
}

/// Two snakes on a long floor and no goal.
fn endless() -> Level {
    let floor = "#".repeat(24);
    Level::from_ascii(&["........................", "..Rrrr..........Gggg....", &floor], -1.0)
}

#[test]
fn an_exhausted_search_proves_that_there_is_no_solution() {
    let lv = Level::from_ascii(&["......", ".Rrr..", "######"], -1.0);
    let r = solve(&lv, &Limits::default()).unwrap();
    assert!(r.solution.is_none() && r.proven && r.stopped.is_none());
    assert_eq!(r.layers, search::bfs(&lv, &Limits::default()).unwrap().layers);
}

#[test]
fn limits_stop_it_without_a_proof() {
    let lv = endless();
    let sample = |free: i64| MemorySample {
        available_physical: free,
        total_physical: 32 * GB,
        available_commit: free + 8 * GB,
        private_bytes: GB,
        working_set: GB,
    };
    let guard = |free: i64| Some(Arc::new(MemoryGuard::max_with(Box::new(move || sample(free)))));
    for (limits, why) in [
        (Limits { max_states: Some(1000), ..Limits::default() }, "state limit 1,000"),
        (Limits { max_seconds: Some(0.0), ..Limits::default() }, "time limit"),
        (Limits { memory: guard(GB / 2), ..Limits::default() }, "memory limit reached (free RAM)"),
    ] {
        let r = solve(&lv, &limits).unwrap();
        assert!(r.solution.is_none() && !r.proven);
        assert!(r.stopped.as_deref().unwrap().starts_with(why), "{:?}", r.stopped);
    }
}

#[test]
fn unsupported_levels_are_refused() {
    for rows in [[".o....", ".Rrr..", "######"], [".O...O", ".Rrr..", "######"], ["......", "Rrrrrrrrr", "#########"]] {
        let lv = Level::from_ascii(&rows, -1.0);
        assert!(solve(&lv, &Limits::default()).is_err(), "{rows:?}");
    }
}

/// `Pos` of a state in which a snake has left.
#[test]
fn gone_objects_have_number_zero() {
    let lv = Level::from_ascii(&["........", ".rR@.gG.", "########"], -1.0);
    let mut sim = Sim::new(&lv);
    let start = sim.initial_state().unwrap();
    let Outcome::Moved(st) = sim.step(&start, 0, Dir::Right) else { panic!("the snake leaves, the level goes on") };
    let places = Places::new(&lv, &start);
    let full = Numbering::full(&places, &places.distances(&Goal::Exit)).unwrap();
    let ids = full.ids(&places, &places.pos(&st)).unwrap();
    assert_eq!(ids[0], 0);
    assert_ne!(ids[1], 0);
    assert_eq!(full.pos(full.key(&ids)).at[0], GONE);
}
