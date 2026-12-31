//! Merging interchangeable objects (docs/010) must change no answer.

use sbsolve::Game;
use sbsolve::key::Codec;
use sbsolve::level::Dir;
use sbsolve::moves;
use sbsolve::physics::{Outcome, Sim, State};
use sbsolve::search::{self, Limits};

/// The rules must not depend on how interchangeable objects are numbered: from
/// states on random walks, the canonical state (decoded from the key) must have
/// the same outcomes as the concrete one, slot for snake.
#[test]
fn the_rules_do_not_see_which_twin_is_which() {
    let corpora = sbsolve::all_with_levels();
    if corpora.is_empty() {
        return;
    }
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut random = move |n: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % n as u64) as usize
    };
    let (mut merged_levels, mut renumbered) = (0, 0u64);
    for (corpus, name) in corpora.iter().flat_map(|c| c.level_names().into_iter().map(move |n| (c, n))) {
        let lv = corpus.load(&name).unwrap();
        let codec = Codec::new(&lv, true);
        assert!(lv.portals.is_empty() || codec.symmetry() == 1, "{name}");
        if codec.symmetry() == 1 {
            continue;
        }
        merged_levels += 1;
        let key = |st: &State| {
            let mut k = vec![0u8; codec.stride];
            codec.encode(st, &mut k);
            k
        };
        let outcome = |o: Outcome| match o {
            Outcome::Invalid => (0, Vec::new()),
            Outcome::Dead => (1, Vec::new()),
            Outcome::Moved(s) => (2, key(&s)),
            Outcome::Won(s) => (3, key(&s)),
        };
        let mut sim = Sim::new(&lv);
        for _ in 0..20 {
            let mut st = sim.initial_state().unwrap();
            for _ in 0..200 {
                let canon = codec.decode(&key(&st));
                assert_eq!(key(&canon), key(&st), "{name}");
                renumbered += u64::from(canon != st);
                let snake = codec.slot_to_snake(&st);
                let mut next = Vec::new();
                for slot in 0..lv.snakes.len() {
                    assert_eq!(canon.snakes()[slot], st.snakes()[snake[slot]], "{name}");
                    for d in Dir::ALL {
                        let concrete = sim.step(&st, snake[slot], d);
                        let canonical = sim.step(&canon, slot, d);
                        if let Outcome::Moved(s) = &concrete {
                            next.push(*s);
                        }
                        assert_eq!(outcome(concrete), outcome(canonical), "{name}: slot {slot} {d:?}");
                    }
                }
                if next.is_empty() {
                    break;
                }
                st = next[random(next.len())];
            }
        }
    }
    assert!(merged_levels >= 20, "only {merged_levels} levels merge anything");
    assert!(renumbered > 10_000, "only {renumbered} states were renumbered");
}

/// Same shortest length with and without merging, and the reconstructed solution
/// wins. Where twins can trade places there are clearly fewer states. Elsewhere
/// (WIP_Box02) the counts are nearly equal, and either can be a little larger:
/// BFS stops at the first win, somewhere inside the last layer.
#[test]
fn merging_keeps_the_shortest_length() {
    let Some(corpus) = sbsolve::with_levels(Game::Snakebird) else { return };
    for name in ["Double07", "Adv_Food_01", "Adv_Food_02", "Adv_Food_Trap", "BoxTrap01", "WIP_Box02"] {
        let lv = corpus.load(name).unwrap();
        let on = search::bfs(&lv, &Limits::default()).unwrap();
        let off = search::bfs(&lv, &Limits { merge: false, ..Limits::default() }).unwrap();
        let (a, b) = (on.solution.unwrap(), off.solution.unwrap());
        assert_eq!(a.len(), b.len(), "{name}");
        if name.starts_with("Adv_") || name == "BoxTrap01" {
            assert!(on.states * 3 < off.states * 2, "{name}: {} vs {}", on.states, off.states);
        }
        assert!(moves::replay(&lv, &a).unwrap().won, "{name}");
    }
}
