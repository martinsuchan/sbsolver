# Solver log

Running record of the work on the solver for Snakebird and Snakebird Primer, one file per notable milestone,
following the convention of the Fish Fillets solver (`c:\git\ffwg\solver\docs`).

## Convention

`NNN-YYYY-MM-DD-short-slug.md`, numbered sequentially in the order the work
happened. The number gives a stable read order (several entries can share a
date); the date shows when it landed.

Add an entry whenever a bigger feature or decision lands (a rule change, a
search algorithm, a state encoding, a performance rework), not for every small
edit. Keep entries short: what changed, why, what is still open.

## Other files here

Per game, in `snakebird/` and `primer/` (entries 001 to 014 still give the paths from before
docs/015, without the game):

- `results.csv`: one row per level; written by `sbsolve solve` (unless `--no-record`).
- `results.md`, `results.xlsx`: the same as a table and a workbook, generated from the CSV on every
  save (and by `sbsolve results`). Do not edit them by hand. Columns: docs/009.
- `level-map.md`, `level-map.svg`: the game's level map with unlock links and our
  results (`tools/render_level_map.py`).

## Entries

- [001](001-2026-12-18-level-extraction-and-rules.md): where the levels are, how they are extracted, the game's rules
- [002](002-2026-12-18-physics-port-and-tests.md): the Rust physics port and its tests, the save-file oracle
- [003](003-2026-12-18-search-and-first-results.md): BFS and greedy search, notation, the results record, first results
- [004](004-2026-12-18-allocation-free-state-and-parallel-bfs.md): allocation-free state, parallel BFS, node-count baseline
- [005](005-2026-12-18-level-map-and-unlocks.md): level numbers, the level map and how levels unlock; WIP levels
- [006](006-2026-12-18-external-solvers-and-cross-check.md): other solvers on the web; our move counts checked against Snellman's
- [007](007-2026-12-18-cli-and-memory-limit.md): `solve` with ffwg-style options, memory limit (auto/max/GB), progress lines, store in blocks
- [008](008-2026-12-18-breadbox-archive-cross-check.md): Raiter's shortest-solution archive imported to `solutions/breadbox/`; all 53 replay, all 49 proven lengths agree
- [009](009-2026-12-18-results-columns-and-workbook.md): results.csv gets `best`/`bestSource` (any source), `our`, `bound` (how far BFS got); `results.xlsx` written on every save
- [010](010-2026-12-18-merging-interchangeable-objects.md): states that differ only by swapped snakes or identical boxes are stored once; level 29 proven at 45, level 62 bound 52
- [011](011-2026-12-18-game-data-stays-out-of-the-repository.md): levels and recorded saves are not in git; extraction defaults, tests skip without them
- [012](012-2026-12-18-performance-analysis-and-prototype.md): where time and memory go, what carries over from Fish Fillets, and a prototype at 3.5 bytes per state; levels 57 (75 moves) and 62 (84) solved with it
- [013](013-2026-12-18-compact-search.md): the prototype becomes `--method compact`, the old BFS stays as the reference; 57 proven at 75 and 62 at 84, so all 53 levels are proven
- [014](014-2026-12-20-readable-solution-files.md): solution files named by the number in the game and written as arrows and coloured squares, like Raiter's archive; snake colours
- [015](015-2026-12-24-snakebird-primer.md): Snakebird Primer has the same rules; one solver and a folder per game; 75 of 76 levels proven, 69 open
- [016](016-2026-12-25-fruit-in-the-compact-search.md): the compact search takes fruit and growing snakes; level 69 of Primer proven at 48, so all 76 levels are proven
