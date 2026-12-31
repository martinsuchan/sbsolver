//! The two games the solver knows, and where the files of each are.
//!
//! Snakebird and Snakebird Primer have the same rules (docs/015), so one solver takes
//! both. Only the levels and what we record about them are kept apart, in a folder
//! per game: `levels/<game>/`, `solutions/<game>/`, `docs/<game>/`, `tests-data/<game>/`.

use crate::level::Level;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    Snakebird,
    Primer,
}

impl Game {
    pub const ALL: [Game; 2] = [Game::Snakebird, Game::Primer];

    /// Name of the game's folders, and on the command line.
    pub fn key(self) -> &'static str {
        match self {
            Game::Snakebird => "snakebird",
            Game::Primer => "primer",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Game::Snakebird => "Snakebird",
            Game::Primer => "Snakebird Primer",
        }
    }

    pub fn from_key(key: &str) -> Option<Game> {
        Game::ALL.into_iter().find(|g| g.key().eq_ignore_ascii_case(key))
    }
}

/// A level in `levels/<game>/index.json`.
#[derive(Clone, Debug, serde::Deserialize)]
pub struct Entry {
    pub scene: String,
    /// What the game calls the level: "20", "★1" or "Final".
    pub label: String,
    /// The same for file names: "20", "star1", "final".
    pub prefix: String,
}

/// One game's levels, solutions and results.
#[derive(Clone, Debug)]
pub struct Corpus {
    pub game: Game,
    root: PathBuf,
    /// Levels in game order; empty if they have not been extracted.
    index: Vec<Entry>,
}

impl Corpus {
    /// The levels are the games' content and not part of the repository: everyone
    /// extracts them from their own copy (README, "Getting the levels"). Without them the
    /// corpus has no levels, see [`Corpus::require_levels`].
    pub fn open(root: &Path, game: Game) -> Result<Corpus, String> {
        let mut c = Corpus { game, root: root.to_path_buf(), index: Vec::new() };
        let path = c.dir("levels").join("index.json");
        if path.is_file() {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            c.index = serde_json::from_str(&text)
                .map_err(|e| format!("{}: {e}. Extract the levels again (README, \"Getting the levels\").", path.display()))?;
        }
        Ok(c)
    }

    /// The game's folder under a top folder of the repository, e.g. `solutions/primer`.
    pub fn dir(&self, top: &str) -> PathBuf {
        self.root.join(top).join(self.game.key())
    }

    pub fn has_levels(&self) -> bool {
        !self.index.is_empty()
    }

    pub fn require_levels(&self) -> Result<(), String> {
        if self.has_levels() {
            return Ok(());
        }
        Err(format!(
            "no levels in {}. They are not part of this repository. Install {} from Steam \
             and run `python -I tools/extract_levels.py {}` (README, \"Getting the levels\").",
            self.dir("levels").display(),
            self.game.title(),
            self.game.key()
        ))
    }

    /// Levels in game order.
    pub fn index(&self) -> &[Entry] {
        &self.index
    }

    /// Level names (scenes) in game order.
    pub fn level_names(&self) -> Vec<String> {
        self.index.iter().map(|e| e.scene.clone()).collect()
    }

    pub fn entry(&self, scene: &str) -> Option<&Entry> {
        self.index.iter().find(|e| e.scene == scene)
    }

    /// A level by scene name or by what the game calls it (`20`, `star1`, `★1`, `final`),
    /// case-insensitive.
    pub fn find(&self, name: &str) -> Option<&Entry> {
        let same = |a: &str| a.eq_ignore_ascii_case(name);
        self.index.iter().find(|e| same(&e.scene)).or_else(|| self.index.iter().find(|e| same(&e.label) || same(&e.prefix)))
    }

    /// Loads a level, named as in [`Corpus::find`].
    pub fn load(&self, name: &str) -> Result<Level, String> {
        self.require_levels()?;
        let entry = self.find(name).ok_or_else(|| format!("{} has no level {name}", self.game.title()))?;
        Level::load(&self.dir("levels").join(format!("{}.json", entry.scene)))
    }
}

/// Finds a level given on the command line: `primer/Two_Birds_01`, or just the name if
/// only one of the games in `corpora` has it. Returns the game's position in `corpora`
/// and the scene name.
pub fn resolve(corpora: &[Corpus], name: &str) -> Result<(usize, String), String> {
    let (only, name) = match name.split_once('/') {
        Some((key, rest)) => (Some(Game::from_key(key).ok_or_else(|| format!("unknown game {key}"))?), rest),
        None => (None, name),
    };
    let asked = || corpora.iter().enumerate().filter(|(_, c)| only.is_none_or(|g| g == c.game));
    let found: Vec<(usize, String)> = asked().filter_map(|(i, c)| c.find(name).map(|e| (i, e.scene.clone()))).collect();
    match found.as_slice() {
        [one] => Ok(one.clone()),
        [] => {
            // The level may be missing only because its game has not been extracted.
            if let Some((_, c)) = asked().find(|(_, c)| !c.has_levels()) {
                return Err(format!("no level {name}. {}", c.require_levels().unwrap_err()));
            }
            Err(format!("no level {name}"))
        }
        many => {
            let options: Vec<String> = many.iter().map(|(i, s)| format!("{}/{s}", corpora[*i].game.key())).collect();
            Err(format!("both games have a level {name}: say {}", options.join(" or ")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corpus(game: Game, levels: &[(&str, &str, &str)]) -> Corpus {
        let index = levels.iter().map(|l| Entry { scene: l.0.into(), label: l.1.into(), prefix: l.2.into() }).collect();
        Corpus { game, root: PathBuf::new(), index }
    }

    #[test]
    fn a_level_is_found_by_scene_or_by_its_name_in_the_game() {
        let both = [
            corpus(Game::Snakebird, &[("Tutorial", "0", "00"), ("Start_02", "1", "01"), ("WIP_Hook_hard", "★1", "star1")]),
            corpus(Game::Primer, &[("Tutorial", "1", "01"), ("Two_Birds_01", "11", "11")]),
        ];
        let ok = |name: &str| resolve(&both, name).unwrap();
        assert_eq!(ok("two_birds_01"), (1, "Two_Birds_01".into()));
        assert_eq!(ok("start_02"), (0, "Start_02".into()));
        assert_eq!(ok("primer/Tutorial"), (1, "Tutorial".into()));
        assert_eq!(ok("Snakebird/tutorial"), (0, "Tutorial".into()));
        assert_eq!(ok("primer/1"), (1, "Tutorial".into()));
        assert_eq!(ok("snakebird/01"), (0, "Start_02".into()));
        for name in ["star1", "★1"] {
            assert_eq!(ok(name), (0, "WIP_Hook_hard".into()));
        }
        let err = |c: &[Corpus], name: &str| resolve(c, name).unwrap_err();
        assert_eq!(err(&both, "Tutorial"), "both games have a level Tutorial: say snakebird/Tutorial or primer/Tutorial");
        assert_eq!(err(&both, "primer/Start_02"), "no level Start_02");
        assert_eq!(err(&both, "chess/1"), "unknown game chess");
        // With one game chosen there is nothing to confuse it with.
        assert_eq!(resolve(&both[1..], "Tutorial").unwrap(), (0, "Tutorial".into()));
        let without = [both[0].clone(), corpus(Game::Primer, &[])];
        assert!(err(&without, "Two_Birds_01").contains("extract_levels.py primer"));
    }
}
