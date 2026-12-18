//! One test per rule, on hand-written micro levels (notation: level.rs
//! `RawLevel::from_ascii`; the bottom row is y = 0). Each cites the game code
//! the rule comes from; docs/001 explains the rules.

use sbsolve::key::Codec;
use sbsolve::level::{Dir, Level};
use sbsolve::moves;
use sbsolve::physics::{NO_OBJ, Outcome, Sim, State};
use sbsolve::search::{self, Limits};

use Dir::{Down, Left, Right, Up};

fn level(rows: &[&str]) -> Level {
    Level::from_ascii(rows, -1.0)
}

fn start(lv: &Level) -> State {
    Sim::new(lv).initial_state().expect("level settles")
}

fn step(lv: &Level, st: &State, k: usize, d: Dir) -> Outcome {
    Sim::new(lv).step(st, k, d)
}

fn moved(lv: &Level, st: &State, k: usize, d: Dir) -> State {
    match step(lv, st, k, d) {
        Outcome::Moved(s) => s,
        other => panic!("expected a plain move, got {other:?}"),
    }
}

fn body(lv: &Level, st: &State, k: usize) -> Vec<(i32, i32)> {
    st.snakes()[k].iter().map(|&c| lv.xy(c)).collect()
}

fn box_at(lv: &Level, st: &State, i: usize) -> Option<(i32, i32)> {
    st.boxes()[i].map(|c| lv.xy(c))
}

// --- moving -----------------------------------------------------------------

#[test]
fn body_follows_the_head() {
    let lv = level(&["......", ".Rrr..", "######"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    assert_eq!(body(&lv, &st, 0), vec![(0, 1), (1, 1), (2, 1)]);
}

#[test]
fn head_may_not_enter_its_own_body_nor_its_tail() {
    // Snake.Move: refused when the head's target holds any part of the snake.
    let lv = level(&[".rr.", ".Rr.", "####"]);
    let st = start(&lv);
    assert_eq!(body(&lv, &st, 0), vec![(1, 1), (1, 2), (2, 2), (2, 1)]);
    assert_eq!(step(&lv, &st, 0, Right), Outcome::Invalid, "tail cell");
    assert_eq!(step(&lv, &st, 0, Up), Outcome::Invalid, "neck");
    assert!(matches!(step(&lv, &st, 0, Left), Outcome::Moved(_)));
}

#[test]
fn walls_and_spikes_stop_the_head() {
    // FindSupporting: anything static in a new cell refuses the move.
    let lv = level(&["....", "^Rr.", "####"]);
    assert_eq!(step(&lv, &start(&lv), 0, Left), Outcome::Invalid);
    let lv = level(&["....", "#Rr.", "####"]);
    assert_eq!(step(&lv, &start(&lv), 0, Left), Outcome::Invalid);
    assert_eq!(step(&lv, &start(&lv), 0, Down), Outcome::Invalid);
}

#[test]
fn head_may_not_move_to_or_below_the_death_line() {
    // TryMoveNewShape: (from + dir).Y <= m_DeathY is refused.
    let lv = Level::from_ascii(&[".Rr", "..#"], 0.0);
    assert_eq!(step(&lv, &start(&lv), 0, Down), Outcome::Invalid);
    // One row higher the move is allowed, but the snake then falls out: death.
    let lv = Level::from_ascii(&[".Rr", "..#"], -1.0);
    assert_eq!(step(&lv, &start(&lv), 0, Down), Outcome::Dead);
}

// --- gravity ----------------------------------------------------------------

#[test]
fn level_settles_on_load() {
    let lv = level(&["Rr...", ".....", ".....", "#####"]);
    assert_eq!(body(&lv, &start(&lv), 0), vec![(0, 1), (1, 1)]);
}

#[test]
fn one_supported_segment_holds_the_whole_snake() {
    let lv = level(&["..rR...", "..##...", "#######"]);
    let st = moved(&lv, &start(&lv), 0, Right);
    assert_eq!(body(&lv, &st, 0), vec![(4, 2), (3, 2)], "overhangs, held by (3,1)");
    let st = moved(&lv, &st, 0, Right);
    assert_eq!(body(&lv, &st, 0), vec![(5, 1), (4, 1)], "steps off the ledge and falls");
}

#[test]
fn snake_stands_on_fruit() {
    // Food is a StaticOccupier: it holds things up.
    let lv = level(&[".Rr.", "..o.", "...."]);
    assert_eq!(body(&lv, &start(&lv), 0), vec![(1, 2), (2, 2)]);
}

#[test]
fn snake_stands_on_another_snake() {
    // ApplyGravity: support propagates through dynamic objects.
    let lv = level(&[".Gg.", ".Rr.", "####"]);
    let st = start(&lv);
    assert_eq!(body(&lv, &st, 1), vec![(1, 2), (2, 2)]);
}

#[test]
fn falling_onto_spikes_kills() {
    // Spike.Blocks is false for snakes: they fall into it and Spike.Entered kills.
    let lv = level(&["rR..", "##..", "##^^"]);
    let st = moved(&lv, &start(&lv), 0, Right);
    assert_eq!(step(&lv, &st, 0, Right), Outcome::Dead);
}

#[test]
fn boxes_rest_on_spikes() {
    let lv = level(&["1Rr", "^##", "###"]);
    assert_eq!(box_at(&lv, &start(&lv), 0), Some((0, 2)));
}

#[test]
fn box_falling_off_the_level_is_removed() {
    // BoxLogic.Kill: the box disappears, the move stands.
    let lv = level(&[".1Rr", ".###"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    assert_eq!(box_at(&lv, &st, 0), None);
    assert_eq!(body(&lv, &st, 0), vec![(1, 1), (2, 1)]);
}

// --- pushing ----------------------------------------------------------------

#[test]
fn snake_pushes_a_chain_of_boxes() {
    let lv = level(&["..12Rr.", "#######"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    assert_eq!(box_at(&lv, &st, 0), Some((1, 1)));
    assert_eq!(box_at(&lv, &st, 1), Some((2, 1)));
    assert_eq!(body(&lv, &st, 0), vec![(3, 1), (4, 1)]);
}

#[test]
fn push_is_refused_by_a_wall_behind() {
    let lv = level(&["#12Rr.", "######"]);
    assert_eq!(step(&lv, &start(&lv), 0, Left), Outcome::Invalid);
}

#[test]
fn fruit_stops_pushed_objects() {
    // FindSupporting ignores Food only for the moving snake itself.
    let lv = level(&["o1Rr", "####"]);
    assert_eq!(step(&lv, &start(&lv), 0, Left), Outcome::Invalid);
    let lv = level(&["ogGRr", "#####"]);
    assert_eq!(step(&lv, &start(&lv), 0, Left), Outcome::Invalid);
}

#[test]
fn snake_pushes_another_snake_up() {
    let lv = level(&["....", ".Gg.", ".Rr.", "####"]);
    let st = moved(&lv, &start(&lv), 0, Up);
    assert_eq!(body(&lv, &st, 0), vec![(1, 2), (1, 1)]);
    assert_eq!(body(&lv, &st, 1), vec![(1, 3), (2, 3)]);
}

// --- fruit and the goal -----------------------------------------------------

#[test]
fn eating_grows_the_snake_where_its_tail_was() {
    // Snake.PerformMove eats; Snake.Grow adds the cell behind the old tail.
    let lv = level(&[".oRr.", "#####"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    assert_eq!(body(&lv, &st, 0), vec![(1, 1), (2, 1), (3, 1)]);
    assert_eq!(st.fruit, 0);
}

#[test]
fn closed_goal_is_empty_air() {
    let lv = level(&["o.@Rr", "#####"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    assert_eq!(body(&lv, &st, 0), vec![(2, 1), (3, 1)]);
}

#[test]
fn eat_the_last_fruit_then_leave() {
    let lv = level(&["@oRr", "####"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    assert!(matches!(step(&lv, &st, 0, Left), Outcome::Won(_)));
}

#[test]
fn falling_head_enters_the_goal() {
    // WormGoal.Entered on a vertical entry waits for the board to settle.
    let lv = level(&["rR..", "##..", "...@", "####"]);
    let st = moved(&lv, &start(&lv), 0, Right);
    assert!(matches!(step(&lv, &st, 0, Right), Outcome::Won(_)));
}

#[test]
fn a_snake_pushed_into_the_goal_leaves() {
    // WormGoal.Entered fires for any object whose position (a snake's head) moves
    // into the goal cell, so a pushed snake leaves too. The shortest solutions of
    // HoriHangerStack_hard, WIP_TowerBoxes01_hard and FinalLevel rely on it (docs/006).
    let lv = level(&["....", ".@..", ".Gg.", ".Rr.", "####"]);
    let st = moved(&lv, &start(&lv), 0, Up);
    assert!(st.snakes()[1].is_empty(), "green was pushed into the goal");
    assert_eq!(body(&lv, &st, 0), vec![(1, 2), (1, 1)]);
}

#[test]
fn every_snake_must_leave() {
    let lv = level(&["@Rr.Gg", "######"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    assert!(st.snakes()[0].is_empty());
    assert_eq!(st.alive_snakes(), 1);
}

// --- portals ----------------------------------------------------------------

#[test]
fn portal_moves_the_whole_snake_to_the_exit() {
    let lv = level(&["O.Rr.O..", "########"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    let st = moved(&lv, &st, 0, Left);
    assert_eq!(body(&lv, &st, 0), vec![(5, 1), (6, 1)]);
    assert_eq!(st.recv(), &[NO_OBJ, 0], "the exit is receiving the snake");
}

#[test]
fn blocked_exit_holds_until_the_snake_has_left_the_portal() {
    // Portal.Entered: a failed teleport marks the object as received, and
    // Portal.Left releases it only once no part of it covers the portal.
    let lv = level(&[".......", ".......", "O.Rr.O#", "#######"]);
    let st = moved(&lv, &start(&lv), 0, Left);
    let st = moved(&lv, &st, 0, Left);
    assert_eq!(body(&lv, &st, 0), vec![(0, 1), (1, 1)], "exit blocked by the wall at (6,1)");
    assert_eq!(st.recv()[0], 0);
    let st = moved(&lv, &st, 0, Up);
    assert_eq!(body(&lv, &st, 0), vec![(0, 2), (0, 1)], "still on the portal: no teleport");
    // Up again leaves the portal; the snake falls back onto it and is teleported
    // to the exit column, where it fits vertically.
    let st = moved(&lv, &st, 0, Up);
    assert_eq!(body(&lv, &st, 0), vec![(5, 2), (5, 1)]);
}

// --- encoding and search ----------------------------------------------------

#[test]
fn state_key_round_trips() {
    let lv = level(&["......", "o12.Rr", "######"]);
    let codec = Codec::new(&lv, false);
    let mut sim = Sim::new(&lv);
    let mut st = sim.initial_state().unwrap();
    let mut key = vec![0u8; codec.stride];
    for m in moves::parse("LUURR").unwrap() {
        codec.encode(&st, &mut key);
        assert_eq!(codec.decode(&key), st);
        if let Outcome::Moved(s) = sim.step(&st, m.snake, m.dir) {
            st = s;
        }
    }
}

// --- merging interchangeable objects (key.rs, docs/010) ---------------------

fn key(codec: &Codec, st: &State) -> Vec<u8> {
    let mut k = vec![0u8; codec.stride];
    codec.encode(st, &mut k);
    k
}

#[test]
fn swapped_twins_share_a_key_and_different_boxes_do_not() {
    let lv = level(&["1.2.33", "######", "Rrr.Gg", "######"]);
    let codec = Codec::new(&lv, true);
    assert_eq!(codec.symmetry(), 4, "two snakes of any length, two one-cell boxes");
    let st = start(&lv);
    let mut boxes = st;
    boxes.boxes_mut().swap(0, 1);
    let mut snakes = st;
    snakes.snakes_mut().swap(0, 1);
    assert_eq!(key(&codec, &st), key(&codec, &boxes));
    assert_eq!(key(&codec, &st), key(&codec, &snakes));
    let mut other = st;
    other.boxes_mut().swap(0, 2);
    assert_ne!(key(&codec, &st), key(&codec, &other), "boxes 1 and 3 differ in shape");
    let plain = Codec::new(&lv, false);
    assert_eq!(plain.symmetry(), 1);
    assert_ne!(key(&plain, &st), key(&plain, &snakes));
}

#[test]
fn levels_with_portals_are_not_merged() {
    let lv = level(&["O.Rr.Gg.O", "#########"]);
    assert_eq!(Codec::new(&lv, true).symmetry(), 1);
}

#[test]
fn bfs_finds_the_shortest_solution() {
    let lv = level(&["@oRr", "####"]);
    let r = search::bfs(&lv, &Limits::default()).unwrap();
    assert_eq!(r.solution.map(|s| moves::format(&s, 1)), Some("LL".into()));
    assert!(r.proven);
}

#[test]
fn bfs_proves_unsolvable() {
    // The fruit sits beyond a wall three cells high; a two-cell snake cannot climb it.
    let lv = level(&["...#.", "...#.", "@Rr#o", "#####"]);
    let r = search::bfs(&lv, &Limits::default()).unwrap();
    assert!(r.solution.is_none() && r.proven);
}

#[test]
fn greedy_and_bfs_agree_on_solvability() {
    let lv = level(&["..@...", "o.Rr.o", "######"]);
    let b = search::bfs(&lv, &Limits::default()).unwrap();
    let g = search::greedy(&lv, &Limits::default()).unwrap();
    let b = b.solution.expect("bfs solves it");
    let g = g.solution.expect("greedy solves it");
    assert!(g.len() >= b.len());
    for s in [&b, &g] {
        assert!(moves::replay(&lv, s).unwrap().won);
    }
}
