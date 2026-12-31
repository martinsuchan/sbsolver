//! The compact search (src/compact, docs/013) against the reference physics and
//! the reference BFS.

use sbsolve::{Corpus, Game};
use sbsolve::compact::board::{Board, Outcome as Fast};
use sbsolve::compact::places::{Distances, GONE, Goal, Numbering, Places, Pos, supports};
use sbsolve::compact::{solve, takes};
use sbsolve::level::{Dir, Level, flag};
use sbsolve::memory::{GB, MemoryGuard, MemorySample};
use sbsolve::moves;
use sbsolve::physics::{Outcome, Sim, State};
use sbsolve::search::{self, Limits};
use std::collections::HashMap;
use std::sync::Arc;

/// Supported levels that the reference BFS finishes in about a second.
const SMALL: &[&str] = &[
    "Double01", "Double02", "Double03", "Double04", "Double05", "Double06", "Double07", "Triple01", "TwoBirdBridge_easy",
    "WIP_BoxEasy01", "WIP_Box02", "WIP_Box03",
];

/// The same with fruit (docs/016).
const SMALL_FRUIT: &[&str] = &[
    "Tutorial", "Start_01", "Start_02", "Start_03", "Start_04", "Start_05", "Start_06", "Food01_hard", "Food03_hard", "Food06_hard_double",
    "WIP_Box01", "WIP_DoubleBoxes01", "WIP_DoubleBoxes02", "BoxTrap01", "Adv_Food_01", "Adv_Food_02", "Adv_Food_Trap",
];

/// The same for Primer.
const SMALL_PRIMER: &[&str] = &[
    "Tutorial", "Climbing_03", "Two_Birds_01", "Two_Birds_03", "Two_Birds_08", "Spikes_03", "Spikes_07", "Spikes_Two_Birds_01",
    "Spikes_Two_Birds_02", "Box_One_Bird_03", "Box_One_Bird_05", "Box_Two_Birds_02b", "Box_Two_Birds_04", "Desert_02", "Desert_03", "Desert_04",
    "Cloud_06",
];

const SMALL_FRUIT_PRIMER: &[&str] = &[
    "Beginning_02b", "Beginning_02c", "Beginning_03", "Beginning_04", "Beginning_05", "Beginning_08", "Beginning_10", "Beginning_10b",
    "Climbing_02", "Two_Birds_05", "Two_Birds_07", "Two_Birds_09", "Spikes_02", "Spikes_05", "ClimbingFruit_01", "ClimbingFruit_02",
    "ClimbingFruit_03", "ClimbingFruit_05", "ClimbingFruit_06", "ClimbingFruit_07", "Box_One_Bird_04", "Desert_01", "Desert_06", "Cloud_01",
    "Cloud_04",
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

/// The green snake can put its head into the closed goal; when the red one eats the last
/// fruit, the goal opens and holds that head without letting the snake in.
fn hanging_level() -> Level {
    Level::from_ascii(
        &[
            "...........", //
            ".gG.@......",
            ".rrRo......",
            ".#########.",
        ],
        -1.0,
    )
}

/// Tries every move of states on random walks in both physics.
fn compare_moves(lv: &Level, walks: usize, steps: usize) -> u64 {
    let mut sim = Sim::new(lv);
    let start = sim.initial_state().unwrap();
    let places = Places::new(lv, &start);
    let full = Numbering::full(&places, &Distances::none(&places)).unwrap();
    let mut board = Board::new(&places);
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = move |n: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % n as u64) as usize
    };
    let mut tried = 0;
    for _ in 0..walks {
        let mut st: State = start;
        for _ in 0..steps {
            let (pos, snake_of) = places.pos_and_snakes(&st);
            let ids = full.ids(&places, &pos).expect("a place outside the list");
            let key = full.key(pos.phase, &ids);
            assert_eq!(key, full.key(pos.phase, &full.ids(&places, &places.canonical(&pos)).unwrap()));
            assert_eq!(places.canonical(&full.pos(key)), places.canonical(&pos), "{}", lv.name);
            board.load(&pos);
            let mut next = Vec::new();
            for (slot, snake) in snake_of.iter().enumerate().take(lv.snakes.len()) {
                let Some(snake) = *snake else {
                    assert!(Dir::ALL.iter().all(|d| board.step(slot, d.index()) == Fast::Refused));
                    continue;
                };
                for d in Dir::ALL {
                    tried += 1;
                    let (fast, want) = (board.step(slot, d.index()), sim.step(&st, snake, d));
                    match want {
                        Outcome::Invalid => assert_eq!(fast, Fast::Refused, "{} {snake} {d:?} in {st:?}", lv.name),
                        Outcome::Dead => assert_eq!(fast, Fast::Dead, "{} {snake} {d:?} in {st:?}", lv.name),
                        Outcome::Won(_) => assert_eq!(fast, Fast::Won, "{} {snake} {d:?} in {st:?}", lv.name),
                        Outcome::Moved(s) => {
                            assert_eq!(fast, Fast::Moved, "{} {snake} {d:?} in {st:?}", lv.name);
                            assert_eq!(places.canonical(&board.next), places.canonical(&places.pos(&s)), "{} {snake} {d:?} in {st:?}", lv.name);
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

fn supported(corpus: &Corpus) -> Vec<Level> {
    let all = corpus.level_names().into_iter().map(|n| corpus.load(&n).unwrap());
    all.filter(|lv| takes(lv).is_ok()).collect()
}

#[test]
fn in_place_physics_agrees_with_the_reference() {
    compare_moves(&gap_level(), 200, 100);
    let Some(corpus) = sbsolve::with_levels(Game::Snakebird) else { return };
    agrees_on_every_supported_level(&corpus, 38, 3_000_000);
}

#[test]
fn in_place_physics_agrees_with_the_reference_primer() {
    let Some(corpus) = sbsolve::with_levels(Game::Primer) else { return };
    agrees_on_every_supported_level(&corpus, 60, 4_000_000);
}

fn agrees_on_every_supported_level(corpus: &Corpus, least_levels: usize, least_moves: u64) {
    let levels = supported(corpus);
    assert!(levels.len() >= least_levels, "only {} levels", levels.len());
    let tried: u64 = levels.iter().map(|lv| compare_moves(lv, 300, 300)).sum();
    assert!(tried > least_moves, "only {tried} moves tried");
}

/// The test that found states lost to a wrong list of places although every
/// solution had the right length (docs/012 §5).
#[test]
fn every_layer_is_as_large_as_the_reference_finds() {
    layers_match(Game::Snakebird, SMALL);
}

#[test]
fn every_layer_is_as_large_as_the_reference_finds_primer() {
    layers_match(Game::Primer, SMALL_PRIMER);
}

#[test]
fn every_layer_with_fruit_is_as_large_as_the_reference_finds() {
    layers_match(Game::Snakebird, SMALL_FRUIT);
}

#[test]
fn every_layer_with_fruit_is_as_large_as_the_reference_finds_primer() {
    layers_match(Game::Primer, SMALL_FRUIT_PRIMER);
}

#[test]
fn a_head_in_the_goal_hangs_there_once_it_opens() {
    let lv = hanging_level();
    // The case must really occur: at rest with nothing below it but its own body.
    let goal = lv.goal.unwrap();
    let mut sim = Sim::new(&lv);
    let start = sim.initial_state().unwrap();
    let (mut seen, mut states, mut hanging) = (std::collections::HashSet::from([start]), vec![start], 0);
    while let Some(st) = states.pop() {
        for (i, b) in st.snakes().iter().enumerate().filter(|(_, b)| st.fruit == 0 && b.first() == Some(&goal)) {
            let held = b.iter().map(|&c| c - lv.w as u16).any(|c| lv.flags[c as usize] & flag::WALL != 0 || st.snakes()[1 - i].contains(&c));
            hanging += u32::from(!held);
        }
        for k in 0..2 {
            for d in Dir::ALL {
                if let Outcome::Moved(s) = sim.step(&st, k, d) {
                    if seen.insert(s) {
                        states.push(s);
                    }
                }
            }
        }
    }
    assert!(hanging > 0);
    compare_moves(&lv, 300, 100);
    let (r, want) = (solve(&lv, &Limits::default()).unwrap(), search::bfs(&lv, &Limits::default()).unwrap());
    assert_eq!(r.layers, want.layers);
}

fn layers_match(game: Game, names: &[&str]) {
    let Some(corpus) = sbsolve::with_levels(game) else { return };
    for name in names {
        let lv = corpus.load(name).unwrap();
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
    let Some(corpus) = sbsolve::with_levels(Game::Snakebird) else { return };
    for name in ["Double01", "Double02", "WIP_Box02", "BoxTrap01", "WIP_DoubleBoxes01"] {
        let lv = corpus.load(name).unwrap();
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
    let names = ["Double04", "Double05", "Double06", "Double07", "WIP_BoxEasy01", "WIP_Box03"];
    bound_holds(Game::Snakebird, &names);
}

/// With fruit the bound also counts eating it.
#[test]
fn the_exit_bound_with_fruit_is_never_too_high() {
    let names: Vec<&str> = SMALL_FRUIT.iter().copied().filter(|n| *n != "BoxTrap01").collect();
    bound_holds(Game::Snakebird, &names);
}

#[test]
fn the_exit_bound_with_fruit_is_never_too_high_primer() {
    let names: Vec<&str> = SMALL_FRUIT_PRIMER.iter().copied().filter(|n| !["Two_Birds_07", "Cloud_01"].contains(n)).collect();
    bound_holds(Game::Primer, &names);
}

fn bound_holds(game: Game, names: &[&str]) {
    let Some(corpus) = sbsolve::with_levels(game) else { return };
    for name in names {
        let lv = corpus.load(name).unwrap();
        let start = Sim::new(&lv).initial_state().unwrap();
        let places = Places::new(&lv, &start);
        let numbering = Numbering::full(&places, &places.distances(&Goal::Exit)).unwrap();
        let mut board = Board::new(&places);
        let key = |s: &Pos| numbering.key(s.phase, &numbering.ids(&places, s).unwrap());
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
                let (phase, ids) = numbering.ids_of_key(states[i as usize]);
                let bound = numbering.moves_left(phase, &ids);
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
        assert!(checked > 10, "{name}: {checked}");
    }
}

#[test]
fn a_known_length_prunes_but_changes_no_answer() {
    bounds_change_no_answer(Game::Snakebird, SMALL);
}

#[test]
fn a_known_length_prunes_but_changes_no_answer_with_fruit() {
    bounds_change_no_answer(Game::Snakebird, SMALL_FRUIT);
}

#[test]
fn a_known_length_prunes_but_changes_no_answer_with_fruit_primer() {
    bounds_change_no_answer(Game::Primer, SMALL_FRUIT_PRIMER);
}

fn bounds_change_no_answer(game: Game, names: &[&str]) {
    let Some(corpus) = sbsolve::with_levels(game) else { return };
    for name in names {
        let lv = corpus.load(name).unwrap();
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
    for rows in [[".O...O", ".Rrr..", "######"], ["......", "Rrrrrrrrr", "#########"], ["o........", "Rrrrrrrr.", "#########"]] {
        let lv = Level::from_ascii(&rows, -1.0);
        assert!(solve(&lv, &Limits::default()).is_err(), "{rows:?}");
    }
}

/// Nine boxes do not fit in a 64-bit key. `solve --method auto` must then fall back to
/// the reference search instead of failing.
#[test]
fn a_level_with_too_many_places_is_left_to_the_reference() {
    let Some(corpus) = sbsolve::with_levels(Game::Primer) else { return };
    let lv = corpus.load("Box_One_Bird_05b").unwrap();
    assert!(supports(&lv).is_ok());
    assert!(takes(&lv).unwrap_err().contains("too many places"));
    assert!(solve(&lv, &Limits::default()).is_err());
    assert!(takes(&corpus.load("Box_One_Bird_05").unwrap()).is_ok());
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
    assert_eq!(full.pos(full.key(0, &ids)).at[0], GONE);
}
