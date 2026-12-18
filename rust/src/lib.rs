//! Snakebird solver: the game's grid rules (`physics`), level loading (`level`),
//! state encoding (`key`), solution notation (`moves`), searches (`search`, and
//! `compact` for the big levels) and the results record (`results`).

pub mod compact;
pub mod key;
pub mod level;
pub mod memory;
pub mod moves;
pub mod physics;
pub mod results;
pub mod search;
pub mod sheet;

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

/// The levels are the game's content and not part of the repository: everyone
/// extracts them from their own copy (README, "Getting the levels").
pub fn require_levels(root: &Path) -> Result<(), String> {
    if root.join("levels").join("index.json").is_file() {
        return Ok(());
    }
    Err(format!(
        "no levels in {}. They are not part of this repository. Install Snakebird from Steam \
         and run `python -I tools/extract_levels.py` (README, \"Getting the levels\").",
        root.join("levels").display()
    ))
}

/// For tests that need the game's levels: the repository root, or `None` (and a
/// note) if the levels have not been extracted, so that the test is skipped.
pub fn root_with_levels() -> Option<PathBuf> {
    let root = repo_root();
    match require_levels(&root) {
        Ok(()) => Some(root),
        Err(e) => {
            eprintln!("SKIPPED: {e}");
            None
        }
    }
}

/// Levels in game order (levels/index.json): scene name and the number shown on
/// the game's level map (Tutorial is 0).
pub fn level_index(root: &Path) -> Vec<(String, Option<i32>)> {
    #[derive(serde::Deserialize)]
    struct Entry {
        scene: String,
        #[serde(default)]
        number: Option<i32>,
    }
    let text = std::fs::read_to_string(root.join("levels").join("index.json")).unwrap_or_default();
    let entries: Vec<Entry> = serde_json::from_str(&text).unwrap_or_default();
    entries.into_iter().map(|e| (e.scene, e.number)).collect()
}

/// Level names in game order.
pub fn level_names(root: &Path) -> Vec<String> {
    level_index(root).into_iter().map(|e| e.0).collect()
}

/// Load a level by scene name (case-insensitive).
pub fn load_level(root: &Path, name: &str) -> Result<level::Level, String> {
    let names = level_names(root);
    let real = names.iter().find(|n| n.eq_ignore_ascii_case(name)).cloned().unwrap_or_else(|| name.to_string());
    level::Level::load(&root.join("levels").join(format!("{real}.json")))
}
