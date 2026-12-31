//! Solver for Snakebird and Snakebird Primer: the games' grid rules (`physics`), level loading (`level`),
//! the files of each game (`corpus`), state encoding (`key`), solution notation (`moves`), searches (`search`, and
//! `compact` for the big levels) and the results record (`results`).

pub mod compact;
pub mod corpus;
pub mod key;
pub mod level;
pub mod memory;
pub mod moves;
pub mod physics;
pub mod results;
pub mod search;
pub mod sheet;

pub use corpus::{Corpus, Game};
use std::path::{Path, PathBuf};

/// Repository root (the folder holding `rust/Cargo.toml`), found from the crate
/// location or the current directory.
pub fn repo_root() -> PathBuf {
    let is_root = |dir: &Path| dir.join("rust").join("Cargo.toml").is_file();
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    if let Some(root) = manifest.parent() {
        if is_root(root) {
            return root.to_path_buf();
        }
    }
    let mut dir = std::env::current_dir().unwrap_or_default();
    loop {
        if is_root(&dir) {
            return dir;
        }
        if !dir.pop() {
            return PathBuf::from(".");
        }
    }
}

/// For tests that need a game's levels: its corpus, or `None` (and a note) if the
/// levels have not been extracted, so that the test is skipped.
pub fn with_levels(game: Game) -> Option<Corpus> {
    let corpus = Corpus::open(&repo_root(), game).unwrap();
    match corpus.require_levels() {
        Ok(()) => Some(corpus),
        Err(e) => {
            eprintln!("SKIPPED: {e}");
            None
        }
    }
}

/// [`with_levels`] for every game.
pub fn all_with_levels() -> Vec<Corpus> {
    Game::ALL.into_iter().filter_map(with_levels).collect()
}
