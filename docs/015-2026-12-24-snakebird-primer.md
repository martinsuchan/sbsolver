# 015: Snakebird Primer, one solver for both games

2026-12-24

Snakebird Primer (Steam, 2019) is the easier sequel. This entry compares the two games,
and records how the solver and the repository now cover both.

---

## 1. The rules are the same

Both `Assembly-CSharp.dll` were decompiled and compared class by class. Primer is built from
the same code base (its internal name is "Snakebird Junior") with a newer Unity, 2018.2.20
instead of 4.6.5.

| Class | Difference in Primer |
|---|---|
| `GridLogic` (moves, pushes, gravity) | none in the rules; objects that must settle are kept in a list instead of being searched for |
| `Snake` | effects, achievements; how a death is undone, see below |
| `Portal`, `WormGoal`, `Spike`, `BoxLogic`, `Food` | effects only |
| `DynamicOccupier`, `IOccupier`, `StaticOccupier` and the win conditions | none |

New classes are animations, tutorials and credits. None of them touches the grid.

**Death.** In Snakebird a dead snake leaves the board at once, the game saves that board and
steps back. Primer keeps the snake until its effect ends and reloads the current state. For
the solver it is the same: a fatal move is not a move. A side effect, read from the code and not tried:
the reload does nothing while the level is still in its start state, so a snake that
dies on the first move seems to stay gone until the level is restarted.

## 2. The levels bring nothing new

76 levels: 1 to 69, ★1 to ★6 and the final one. They contain the same seven kinds of object: walls,
spikes, fruit, the goal, portals (one pair at most), boxes and snakes. No object
carries a component the extraction does not know.

What is new are two worlds that differ only in looks (Desert, Jungle), and:

- **A yellow snake**, `Snake05`. Its colour was read from the level data. `Level::colour`
  knows it now; before, it took the colour from the order of the snakes, which could have
  given two snakes the same one.
- **Nine boxes** in level 42. `MAX_BOXES` was 8 and is now 12. Its states do not fit in the
  64-bit key of the compact search either, so `--method auto` now asks `compact::takes`
  and gives such a level to the reference BFS.
- **Four snakes** in four levels (★2, ★4, 69, final). `MAX_SNAKES` was already 4.

So there is no second solver and no switch in the rules.

## 3. Layout: by kind, then by game

    levels/<game>/       extracted levels (not in git)
    solutions/<game>/    shortest solutions; snakebird/ also has breadbox/
    docs/<game>/         results.csv/.md/.xlsx and level-map.md/.svg
    tests-data/<game>/   BFS baseline, recorded saves (not in git)
    rust/, tools/        shared
    docs/NNN-...         one log for both

`<game>` is `snakebird` or `primer`. Paths in entries 001 to 014 are the old ones, without the
game. `rust/src/corpus.rs` is the only place that knows the folders.

- **Command line.** A level can be given by scene or by its name in the game (`11`, `star1`,
  `final`). If both games have it, the solver asks for the game: `primer/11`.
  `--game` limits `--all`, `info`, `verify all` and `results` to one game.
- **Extraction.** `tools/extract_levels.py <game>` replaces the two old scripts and writes the
  level map too. `tools/unity_data.py` holds what differs between the two Unity versions.
  `index.json` now carries the labels, so the solver no longer knows that 57 is ★1.
- `results.csv` of Snakebird has the same rows as before; only the final level moved to the end.

## 4. Checks

- The new extraction gives the same data for all 53 Snakebird levels as the old one.
- All solution files of both games replay to a win.
- `tests/compact.rs` compares both physics on random walks in every Primer level the compact
  search takes, and the size of every BFS layer in 17 of them. 14 levels are pinned in
  `tests-data/primer/bfs-baseline.csv`.
- [apocalyptech/snakebirdsolver](https://github.com/apocalyptech/snakebirdsolver) has maps of
  all 76 levels, transcribed by hand, and move counts for 73:
  - Snakes, boxes, fruit, portals and goals are in the same cells in all 76. The
    transcription draws the insides of the islands as walls and, in 20 and 22, as one more spike.
  - **72 of the 73 lengths agree.** In ★5 we have 20 moves and he has 22. Our solver finds 20 on his
    map as well, so the maps are not the reason. In our 10th move the red snake steps up out of a
    portal, falls back into it and is teleported again. The game's code allows it
    (`Portal.Left` clears the receiving snake, then `Entered` takes it as new), and `tests/rules.rs`
    pins it (`blocked_exit_holds_until_the_snake_has_left_the_portal`). His solver
    probably does not; we did not run it.

## 5. Results

`solve --all --game primer --seconds 300 --memory 13` on the notebook (12 threads):

- **75 of 76 levels are proven shortest.** 73 of them take less than a second each.
- The final level has 94 moves (4 s), the most of all.
- ★4 (`Cloud_05`, four snakes of length 4) has 37 moves: 1.17 billion states, 364 s,
  at most about 10 GB. The other solver ran out of memory on it.
- **69 (`Desert_05`) is unsolved.** It has four snakes too, but also a fruit, so only the
  reference BFS takes it. That reached depth 19 in 300 s with 373 million states and 10.4 GB:
  no solution has fewer than 20 moves.

## Open

- Level 69. The compact search would need to take fruit (snakes that grow); the reference BFS
  needs about 30 bytes per state and will run out of memory soon after depth 19.
  *Solved in docs/016: 48 moves.*
- **★5 should be played in the game**, because of the teleport above.
- No Primer save has been recorded for the oracle test (docs/002). Quit the game in the middle of a level,
  best one with boxes or portals, then run
  `python -I tools/decode_save.py "...\Snakebird Primer\SavesDir\main.sav" tests-data\primer\saves\<Level>-1.json`.
