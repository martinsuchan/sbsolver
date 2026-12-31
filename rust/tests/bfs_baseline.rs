//! BFS node counts and solution lengths, pinned (tests-data/<game>/bfs-baseline.csv).
//! The store grows in the same order whatever the thread count, so the counts
//! are exact; a change means the rules or the search changed. Accept a
//! deliberate change with UPDATE_BASELINE=1 and review the CSV diff.
//! `unmerged` is the count with merging off (docs/010): it changes only if the
//! rules do.

use sbsolve::Game;
use sbsolve::search::{self, Limits};

#[test]
fn bfs_counts_match_the_baseline_snakebird() {
    counts_match_the_baseline(Game::Snakebird);
}

#[test]
fn bfs_counts_match_the_baseline_primer() {
    counts_match_the_baseline(Game::Primer);
}

fn counts_match_the_baseline(game: Game) {
    let Some(corpus) = sbsolve::with_levels(game) else { return };
    let path = corpus.dir("tests-data").join("bfs-baseline.csv");
    let text = std::fs::read_to_string(&path).unwrap();
    let update = std::env::var("UPDATE_BASELINE").is_ok_and(|v| v == "1");
    let mut out = String::from("level;states;moves;unmerged\n");
    let mut diffs = Vec::new();
    for line in text.lines().skip(1).filter(|l| !l.trim().is_empty()) {
        let f: Vec<&str> = line.split(';').collect();
        let lv = corpus.load(f[0]).unwrap();
        for threads in [1, 4] {
            let limits = Limits { threads, ..Limits::default() };
            let r = search::bfs(&lv, &limits).unwrap();
            let moves = r.solution.as_ref().map_or(0, |s| s.len());
            let plain = search::bfs(&lv, &Limits { merge: false, ..limits }).unwrap();
            assert_eq!(plain.solution.map_or(0, |s| s.len()), moves, "{}: merging changed the shortest length", f[0]);
            let got = format!("{};{};{};{}", f[0], r.states, moves, plain.states);
            if got != line {
                diffs.push(format!("{line} -> {got} ({threads} threads)"));
            }
            if threads == 1 {
                out.push_str(&got);
                out.push('\n');
            }
        }
    }
    if update {
        std::fs::write(&path, out).unwrap();
    } else {
        assert!(diffs.is_empty(), "BFS baseline changed:\n{}", diffs.join("\n"));
    }
}

/// The store keeps states in fixed-size blocks. With tiny blocks a small search
/// crosses hundreds of block boundaries and must still match the baseline.
#[test]
fn bfs_counts_do_not_depend_on_the_block_size() {
    let Some(corpus) = sbsolve::with_levels(Game::Snakebird) else { return };
    let lv = corpus.load("Double07").unwrap();
    let small = search::bfs(&lv, &Limits { block_bytes: 512, ..Limits::default() }).unwrap();
    let big = search::bfs(&lv, &Limits::default()).unwrap();
    assert_eq!((small.states, small.solution.as_ref().map(|s| s.len())), (big.states, big.solution.as_ref().map(|s| s.len())));
    assert_eq!(small.solution, big.solution);
    assert!(small.proven);
}
