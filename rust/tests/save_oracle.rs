//! The games themselves as the oracle: when one is quit mid-level it stores every
//! board state of that level in SavesDir/main.sav (tools/decode_save.py turns
//! it into tests-data/<game>/saves/*.json). For each consecutive pair of recorded
//! states, some single move in our simulation must lead from the first to the
//! second; a state where a snake vanished without reaching the goal is the
//! game's record of a fatal move (it saves the board, then undoes the move).
//! The saves are the game's data and stay local, so without them this is skipped.

use sbsolve::{Corpus, Game};
use sbsolve::level::{Cell, Dir, Level};
use sbsolve::physics::{Outcome, Sim, State};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize)]
struct Save {
    level: String,
    states: Vec<Vec<Obj>>,
}

#[derive(Deserialize)]
struct Obj {
    name: String,
    x: i32,
    y: i32,
    #[serde(default)]
    body: Option<Vec<[i32; 2]>>,
}

type View = Vec<(String, i32, i32, Vec<(i32, i32)>)>;

fn game_view(objs: &[Obj]) -> View {
    let mut v: View = objs
        .iter()
        .map(|o| (o.name.clone(), o.x, o.y, o.body.as_ref().map(|b| b.iter().map(|p| (p[0], p[1])).collect()).unwrap_or_default()))
        .collect();
    v.sort();
    v
}

fn our_view(lv: &Level, st: &State) -> View {
    let mut v: View = Vec::new();
    for (i, body) in st.snakes().iter().enumerate() {
        if let Some(&h) = body.first() {
            let (hx, hy) = lv.xy(h);
            let rel = body.iter().map(|&c: &Cell| {
                let (x, y) = lv.xy(c);
                (x - hx, y - hy)
            });
            v.push((lv.snakes[i].name.clone(), hx, hy, rel.collect()));
        }
    }
    for (i, f) in lv.fruits.iter().enumerate() {
        if st.fruit >> i & 1 != 0 {
            let (x, y) = lv.xy(f.cell);
            v.push((f.name.clone(), x, y, Vec::new()));
        }
    }
    for (i, b) in st.boxes().iter().enumerate() {
        if let Some(a) = b {
            let (x, y) = lv.xy(*a);
            v.push((lv.boxes[i].name.clone(), x, y, Vec::new()));
        }
    }
    v.sort();
    v
}

fn saves(corpus: &Corpus) -> Vec<PathBuf> {
    let dir = corpus.dir("tests-data").join("saves");
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json")).collect())
        .unwrap_or_default();
    v.sort();
    v
}

#[test]
fn recorded_game_states_follow_from_single_moves_snakebird() {
    follow_from_single_moves(Game::Snakebird);
}

#[test]
fn recorded_game_states_follow_from_single_moves_primer() {
    follow_from_single_moves(Game::Primer);
}

fn follow_from_single_moves(game: Game) {
    let Some(corpus) = sbsolve::with_levels(game) else { return };
    let files = saves(&corpus);
    if files.is_empty() {
        eprintln!("SKIPPED: no recorded saves in tests-data/{}/saves (docs/002, Adding oracle fixtures)", game.key());
        return;
    }
    let mut checked = 0;
    for path in files {
        let save: Save = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        let lv = corpus.load(&save.level).unwrap();
        let mut sim = Sim::new(&lv);
        let init = sim.initial_state().unwrap();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        assert_eq!(our_view(&lv, &init), game_view(&save.states[0]), "{name}: start state differs");

        // Our state for each recorded state, found by following matching moves.
        let mut cur = init;
        for i in 0..save.states.len() - 1 {
            let want = game_view(&save.states[i + 1]);
            let snakes_before = save.states[i].iter().filter(|o| o.body.is_some()).count();
            let snakes_after = save.states[i + 1].iter().filter(|o| o.body.is_some()).count();
            let mut next: Option<State> = None;
            let mut death = false;
            for k in 0..lv.snakes.len() {
                for d in Dir::ALL {
                    match sim.step(&cur, k, d) {
                        Outcome::Moved(s) | Outcome::Won(s) => {
                            if our_view(&lv, &s) == want {
                                assert!(next.is_none() || next.as_ref() == Some(&s), "{name}: step {i} matches two different states");
                                next = Some(s);
                            }
                        }
                        Outcome::Dead => death = true,
                        Outcome::Invalid => {}
                    }
                }
            }
            match next {
                Some(s) => cur = s,
                None if death && snakes_after < snakes_before && i + 2 == save.states.len() => {
                    // The game's record of a fatal move, followed by its automatic undo.
                }
                None => panic!(
                    "{name}: no move leads from recorded state {i} to {}\nour state:\n{}\nwanted: {want:?}",
                    i + 1,
                    sbsolve::physics::render(&lv, &cur)
                ),
            }
            checked += 1;
        }
    }
    assert!(checked > 0);
}
